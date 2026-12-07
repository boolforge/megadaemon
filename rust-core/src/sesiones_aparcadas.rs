//! Parked sessions: reuse a subagent's session without losing the
//! call for which he was waiting.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3): `vstaln/gray-codex-sub`,
//! `src/session.rs` — `Claim`, `take`, `give_back`, `ParkedCall`,
//! `LiveSession`.
//! DESTINO: `rust-core/src/subagentes.rs`.
//!
//! THE IDEA (what is transplanted): a live session can be claimed for a
//! turno nuevo SOLO si encaja de forma ESTRICTA: misma cuenta, misma
//! surface, same model and same effort. If the previous turn was
//! frozen waiting for a response from a tool, the session remains
//! PARKED: the new turn can only take it if it brings the PURE response of
//! esa llamada; si trae de mas, no encaja. Y al devolver la sesion al
//! As a whole, the size is limited, avoiding the least recently used one.
//!
//! Why it matters in the daemon: the subagent swarm (
//! `rust-core/src/subagentes.rs`) reutiliza sesiones de agente y de terminal.
//! Without this contract, one shift can inherit the session of ANOTHER (account
//! wrong: credential leak) or you can take a session halfway
//! y dejar la llamada huérfana.
//!
//! ESTE MODULO NO EDITA `subagentes.rs`: es pieza propia; el modulo
//! compartido la llama.

/// A tool call that left the session waiting for a response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlamadaAparcada {
    /// Call ID (the one the model expects in the response).
    pub id_llamada: String,
    /// Identifier of the original request, to trace where it came from.
    pub id_peticion: String,
}

/// A live session that can be reused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sesion {
    /// Identificador de la sesion.
    pub id: String,
    /// Account under which it was started (a session NEVER serves another account).
    pub cuenta: String,
    /// Model with which it started.
    pub modelo: String,
    /// Requested effort, if the harness asks for it.
    pub esfuerzo: Option<String>,
    /// Surface (system prompt + tools) with which it was booted.
    pub superficie: String,
    /// Call for which I was waiting, if it is parked.
    pub llamada_abierta: Option<LlamadaAparcada>,
    /// Monotonic clock of the last use (to avoid the oldest one).
    pub ultimo_uso: u64,
}

/// The turn that requests a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turno {
    /// Tell him that he is going to serve this shift.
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

/// Because it has NOT been possible to claim a session (or because none has been claimed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// There is no session: a new one is started.
    Nueva,
    /// The session is from another account.
    Cuenta,
    /// The session was started with another surface (prompt or tools).
    Superficie,
    /// The session started with another model.
    Modelo,
    /// The session started with another effort.
    Esfuerzo,
    /// La sesion estaba ocupada (turno en curso, no aparcada).
    Ocupada,
    /// The session is parked and the shift does not bring a response to your call.
    AparcadaSinRespuesta,
    /// The session is parked and the turn brings more of the answer: it doesn't fit.
    AparcadaConCola,
}

/// How the session has been claimed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reclamo {
    /// The session continues: the turn provides new content.
    Delta,
    /// The session was parked and the turn brings the response to your call.
    Reanudar {
        /// Responses that the shift delivers for parked calls.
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

    /// How many sessions are parked right now?
    pub fn len(&self) -> usize {
        self.sesiones.len()
    }

    /// If the set is empty.
    pub fn esta_vacio(&self) -> bool {
        self.sesiones.is_empty()
    }

    /// Claim a session for the shift, if one fits.
    ///
    /// Returns the session claimed and HOW it was claimed, plus the reason
    /// for which none has been found (for the trace).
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

    /// Returns the session to the set (bounded: if it is full, it is ejected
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

    /// Sessions that are there right now (for the trace).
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
