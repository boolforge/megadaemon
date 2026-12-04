//! Sesiones aparcadas: reutilizar la sesion de un subagente sin perder la
//! llamada a la que se quedo esperando.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3): `vstaln/gray-codex-sub`,
//! `src/session.rs` — `Claim`, `take`, `give_back`, `ParkedCall`,
//! `LiveSession`.
//! DESTINO: `rust-core/src/subagentes.rs`.
//!
//! LA IDEA (lo que se trasplanta): una sesion viva se puede reclamar para un
//! turno nuevo SOLO si encaja de forma ESTRICTA: misma cuenta, misma
//! superficie, mismo modelo y mismo esfuerzo. Si el turno anterior quedo
//! congelado esperando la respuesta de una herramienta, la sesion queda
//! APARCADA: el turno nuevo solo puede tomarla si trae la respuesta PURA de
//! esa llamada; si trae de mas, no encaja. Y al devolver la sesion al
//! conjunto se acota el tamano evictando la menos usada recientemente.
//!
//! Por que importa en el daemon: el enjambre de subagentes (
//! `rust-core/src/subagentes.rs`) reutiliza sesiones de agente y de terminal.
//! Sin este contrato, un turno puede heredar la sesion de OTRO (cuenta
//! equivocada: fuga de credenciales) o puede tomar una sesion a medio camino
//! y dejar la llamada huérfana.
//!
//! ESTE MODULO NO EDITA `subagentes.rs`: es pieza propia; el modulo
//! compartido la llama.

/// Una llamada a herramienta que dejo la sesion esperando respuesta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlamadaAparcada {
    /// Identificador de la llamada (el que el modelo espera en la respuesta).
    pub id_llamada: String,
    /// Identificador de la peticion original, para trazar de donde salio.
    pub id_peticion: String,
}

/// Una sesion viva que se puede reutilizar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sesion {
    /// Identificador de la sesion.
    pub id: String,
    /// Cuenta bajo la que se arranco (una sesion NUNCA sirve a otra cuenta).
    pub cuenta: String,
    /// Modelo con el que se arranco.
    pub modelo: String,
    /// Esfuerzo pedido, si el arnes lo pide.
    pub esfuerzo: Option<String>,
    /// Superficie (prompt de sistema + herramientas) con la que se arranco.
    pub superficie: String,
    /// Llamada a la que se quedo esperando, si esta aparcada.
    pub llamada_abierta: Option<LlamadaAparcada>,
    /// Reloj monotonico del ultimo uso (para evictar la mas vieja).
    pub ultimo_uso: u64,
}

/// El turno que pide una sesion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turno {
    /// Cuenta que va a servir este turno.
    pub cuenta: String,
    /// Modelo pedido.
    pub modelo: String,
    /// Esfuerzo pedido.
    pub esfuerzo: Option<String>,
    /// Superficie pedida.
    pub superficie: String,
    /// Respuestas PURAS a llamadas aparcadas (id de llamada -> contenido).
    pub respuestas: Vec<(String, String)>,
}

/// Por que NO se ha podido reclamar una sesion (o por que se ha ninguna).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// No hay ninguna sesion: se arranca una nueva.
    Nueva,
    /// La sesion es de otra cuenta.
    Cuenta,
    /// La sesion se arranco con otra superficie (prompt o herramientas).
    Superficie,
    /// La sesion se arranco con otro modelo.
    Modelo,
    /// La sesion se arranco con otro esfuerzo.
    Esfuerzo,
    /// La sesion estaba ocupada (turno en curso, no aparcada).
    Ocupada,
    /// La sesion esta aparcada y el turno no trae la respuesta de su llamada.
    AparcadaSinRespuesta,
    /// La sesion esta aparcada y el turno trae mas de la respuesta: no encaja.
    AparcadaConCola,
}

/// Como se ha reclamado la sesion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reclamo {
    /// La sesion continua: el turno aporta contenido nuevo.
    Delta,
    /// La sesion estaba aparcada y el turno trae la respuesta de su llamada.
    Reanudar {
        /// Respuestas que el turno entrega para las llamadas aparcadas.
        salidas: Vec<String>,
    },
}

/// Conjunto de sesiones reutilizables.
#[derive(Debug, Default)]
pub struct Conjunto {
    sesiones: Vec<Sesion>,
    reloj: u64,
}

#[allow(clippy::len_without_is_empty)]
impl Conjunto {
    /// Conjunto vacio.
    pub fn nuevo() -> Self {
        Self {
            sesiones: Vec::new(),
            reloj: 0,
        }
    }

    /// Cuantas sesiones hay aparcadas ahora mismo.
    pub fn len(&self) -> usize {
        self.sesiones.len()
    }

    /// Si el conjunto esta vacio.
    pub fn esta_vacio(&self) -> bool {
        self.sesiones.is_empty()
    }

    /// Reclama una sesion para el turno, si alguna encaja.
    ///
    /// Devuelve la sesion reclamada y COMO se ha reclamado, mas el motivo
    /// por el que no se ha encontrado ninguna (para la traza).
    pub fn tomar(&mut self, turno: &Turno) -> (Option<(Sesion, Reclamo)>, Motivo) {
        self.reloj = self.reloj.wrapping_add(1);
        let mut motivo = Motivo::Nueva;
        let mut elegido: Option<usize> = None;
        let mut reclamo: Option<Reclamo> = None;
        for (indice, sesion) in self.sesiones.iter().enumerate() {
            if sesion.cuenta != turno.cuenta {
                motivo = Motivo::Cuenta;
                continue;
            }
            if sesion.superficie != turno.superficie {
                motivo = Motivo::Superficie;
                continue;
            }
            if sesion.modelo != turno.modelo {
                motivo = Motivo::Modelo;
                continue;
            }
            if sesion.esfuerzo != turno.esfuerzo {
                motivo = Motivo::Esfuerzo;
                continue;
            }
            match &sesion.llamada_abierta {
                None => {
                    elegido = Some(indice);
                    reclamo = Some(Reclamo::Delta);
                    break;
                }
                Some(aparada) => {
                    let respuesta = turno
                        .respuestas
                        .iter()
                        .find(|(id, _)| *id == aparada.id_llamada);
                    let Some((_, contenido)) = respuesta else {
                        motivo = Motivo::AparcadaSinRespuesta;
                        continue;
                    };
                    if turno.respuestas.len() > 1 {
                        motivo = Motivo::AparcadaConCola;
                        continue;
                    }
                    elegido = Some(indice);
                    reclamo = Some(Reclamo::Reanudar {
                        salidas: vec![contenido.clone()],
                    });
                    break;
                }
            }
        }
        match (elegido, reclamo) {
            (Some(indice), Some(reclamo)) => {
                let mut sesion = self.sesiones.remove(indice);
                sesion.ultimo_uso = self.reloj;
                (Some((sesion, reclamo)), motivo)
            }
            _ => (None, motivo),
        }
    }

    /// Devuelve la sesion al conjunto (acotado: si esta lleno, se expulsa
    /// la menos usada recientemente).
    pub fn devolver(&mut self, mut sesion: Sesion, maximo: usize) {
        self.reloj = self.reloj.wrapping_add(1);
        sesion.ultimo_uso = self.reloj;
        if self.sesiones.len() >= maximo {
            if let Some(indice) = self
                .sesiones
                .iter()
                .enumerate()
                .min_by_key(|(_, sesion)| sesion.ultimo_uso)
                .map(|(indice, _)| indice)
            {
                self.sesiones.remove(indice);
            }
        }
        self.sesiones.push(sesion);
    }

    /// Sesiones que hay ahora mismo (para la traza).
    pub fn sesiones(&self) -> &[Sesion] {
        &self.sesiones
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sesion(cuenta: &str, llamada: Option<&str>) -> Sesion {
        Sesion {
            id: "s1".to_string(),
            cuenta: cuenta.to_string(),
            modelo: "modelo".to_string(),
            esfuerzo: Some("alto".to_string()),
            superficie: "superficie".to_string(),
            llamada_abierta: llamada.map(|id| LlamadaAparcada {
                id_llamada: id.to_string(),
                id_peticion: "p1".to_string(),
            }),
            ultimo_uso: 0,
        }
    }

    fn turno(cuenta: &str) -> Turno {
        Turno {
            cuenta: cuenta.to_string(),
            modelo: "modelo".to_string(),
            esfuerzo: Some("alto".to_string()),
            superficie: "superficie".to_string(),
            respuestas: Vec::new(),
        }
    }

    #[test]
    fn una_sesion_aparcada_se_reclama_como_delta() {
        let mut conjunto = Conjunto::nuevo();
        conjunto.devolver(sesion("cuenta-a", None), 4);
        let (reclamo, _motivo) = conjunto.tomar(&turno("cuenta-a"));
        let (sesion, reclamo) = reclamo.expect("hay sesion");
        assert_eq!(sesion.cuenta, "cuenta-a");
        assert_eq!(reclamo, Reclamo::Delta);
    }

    #[test]
    fn una_sesion_de_otra_cuenta_no_se_reclama() {
        let mut conjunto = Conjunto::nuevo();
        conjunto.devolver(sesion("cuenta-a", None), 4);
        let (reclamo, motivo) = conjunto.tomar(&turno("cuenta-b"));
        assert!(reclamo.is_none());
        assert_eq!(motivo, Motivo::Cuenta);
    }

    #[test]
    fn otra_superficie_no_encaja() {
        let mut conjunto = Conjunto::nuevo();
        conjunto.devolver(sesion("cuenta-a", None), 4);
        let mut turno = turno("cuenta-a");
        turno.superficie = "otra".to_string();
        let (reclamo, motivo) = conjunto.tomar(&turno);
        assert!(reclamo.is_none());
        assert_eq!(motivo, Motivo::Superficie);
    }

    #[test]
    fn la_sesion_aparcada_solo_se_toma_con_la_respuesta_de_su_llamada() {
        let mut conjunto = Conjunto::nuevo();
        conjunto.devolver(sesion("cuenta-a", Some("llamada-1")), 4);
        let (reclamo, motivo) = conjunto.tomar(&turno("cuenta-a"));
        assert!(reclamo.is_none());
        assert_eq!(motivo, Motivo::AparcadaSinRespuesta);

        let mut turno = turno("cuenta-a");
        turno.respuestas = vec![("llamada-1".to_string(), "resultado".to_string())];
        let (reclamo, _motivo) = conjunto.tomar(&turno);
        let (_sesion, reclamo) = reclamo.expect("hay sesion");
        assert_eq!(
            reclamo,
            Reclamo::Reanudar {
                salidas: vec!["resultado".to_string()]
            }
        );
    }

    #[test]
    fn una_sesion_aparcada_con_cola_no_encaja() {
        let mut conjunto = Conjunto::nuevo();
        conjunto.devolver(sesion("cuenta-a", Some("llamada-1")), 4);
        let mut turno = turno("cuenta-a");
        turno.respuestas = vec![
            ("llamada-1".to_string(), "resultado".to_string()),
            ("llamada-2".to_string(), "otro".to_string()),
        ];
        let (reclamo, motivo) = conjunto.tomar(&turno);
        assert!(reclamo.is_none());
        assert_eq!(motivo, Motivo::AparcadaConCola);
    }

    #[test]
    fn el_conjunto_esta_acotado_y_expulsa_la_mas_vieja() {
        let mut conjunto = Conjunto::nuevo();
        conjunto.devolver(sesion("cuenta-a", None), 2);
        let mut segunda = sesion("cuenta-a", None);
        segunda.id = "s2".to_string();
        conjunto.devolver(segunda, 2);
        let mut tercera = sesion("cuenta-a", None);
        tercera.id = "s3".to_string();
        conjunto.devolver(tercera, 2);
        assert_eq!(conjunto.len(), 2);
        let ids: Vec<&str> = conjunto.sesiones().iter().map(|s| s.id.as_str()).collect();
        assert!(ids.contains(&"s3"));
        assert!(!ids.contains(&"s1"));
    }
}
