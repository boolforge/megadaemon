//! Bloqueo medido por tramos: cuando algo se cae, se dice **que tramo** se
//! cayo, se bloquea ese tramo (no se sale en claro a reintentar) y no se
//! lanza una sonda por cada fallo.
//!
//! PROBLEMA REAL: una salida que se corta genera una **racha** de fallos, no
//! uno. Si cada fallo dispara su propia sonda y su propio reintento, el
//! daemon castiga la salida que ya esta caida, agota la cuota que todavia
//! serviria y encima no sabe **cual** de los tramos fallo: solo ve "no
//! funciona" y reintenta a ciegas.
//!
//! LA IDEA QUE SE TRASPLANTA (de `JiachengWu591/anchor`,
//! `crates/agent/src/disconnects.rs`):
//!
//! 1. **Una falla trae una racha**: entre sondas hay un intervalo minimo, asi
//!    que una racha de cortes no dispara una racha de sondas.
//! 2. **Se atribuye por evidencia**: el corte se culpa al ultimo tramo que
//!    fallo en la ventana de atribucion, no al primero que se vio.
//! 3. **Se bloquea, no se reintenta en claro**: mientras un tramo esta
//!    cortado, el trafico **no** sale por el camino abierto esperando a que
//!    cuadre; sale por el camino alternativo o se queda quieto.
//! 4. **Se desbloquea con una sonda buena**: el bloqueo se levanta cuando el
//!    tramo responde, no cuando pasa el tiempo.
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplantan el **intervalo de rafaga**, la **ventana de atribucion** y
//!   la mecanica de bloque/desbloqueo, con los nombres en espanol.
//! - NO se trasplanta ellector de `sing-box.log` ni la API de Clash: en el
//!   daemon las sondas las hace `provider_retry.rs` y el estado vive en
//!   `quota_guard.rs`.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: JiachengWu591/anchor `crates/agent/src/disconnects.rs`
//! (`BURST_EVERY`, `settle`, `burst`) — MIT — 2026-12-04.

/// Intervalo minimo entre dos rafagas de sonda (milisegundos).
///
/// Una falla de red trae una racha de cortes: sondear en cada uno es castigar
/// una salida que ya esta caida.
pub const INTERVALO_RAFAGA_MS: i64 = 10_000;

/// Ventana de atribucion: que antiquity puede tener la sonda que culpa al
/// corte (milisegundos).
pub const VENTANA_ATRIBUCION_MS: i64 = 15_000;

/// Estado de un tramo de la cadena.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EstadoTramo {
    /// El tramo responde.
    #[default]
    Sano,
    /// El tramo fallo, pero todavia no se ha bloqueado.
    Degradado,
    /// El tramo esta cortado: el trafico no sale por el.
    Cortado,
}

/// Una sonda: se ha probado un tramo en un momento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sonda {
    /// Tramo probado.
    pub tramo: String,
    /// Momento de la sonda (milisegundos).
    pub momento: i64,
    /// Si el tramo respondio.
    pub ok: bool,
}

/// Un corte observado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Corte {
    /// Tramo donde se ha visto el corte.
    pub tramo: String,
    /// Momento del corte (milisegundos).
    pub momento: i64,
}

/// Registro de cortes, sondas y bloqueos por tramo.
#[derive(Debug, Clone, Default)]
pub struct RegistradorCortes {
    estado: Vec<(String, EstadoTramo)>,
    sondas: Vec<Sonda>,
    ultima_rafaga: Option<i64>,
}

impl RegistradorCortes {
    /// Registro vacio.
    pub fn nueva() -> Self {
        Self::default()
    }

    /// Registra un corte y dice si toca lanzar una rafaga de sondas.
    ///
    /// Devuelve `false` si la ultima rafaga fue hace menos de
    /// [`INTERVALO_RAFAGA_MS`]: la racha de cortes no se convierte en una
    /// racha de sondas.
    pub fn registrar_corte(&mut self, corte: &Corte) -> bool {
        self.marcar(&corte.tramo, EstadoTramo::Cortado);
        match self.ultima_rafaga {
            Some(ultima) if corte.momento.saturating_sub(ultima) < INTERVALO_RAFAGA_MS => false,
            _ => {
                self.ultima_rafaga = Some(corte.momento);
                true
            }
        }
    }

    /// Registra una sonda y actualiza el estado del tramo.
    pub fn registrar_sonda(&mut self, sonda: &Sonda) {
        self.sondas.push(sonda.clone());
        if sonda.ok {
            // Una sonda buena levanta el bloqueo: el tramo responde.
            self.marcar(&sonda.tramo, EstadoTramo::Sano);
        } else {
            let ya_estaba_cortado = self.estado_de(&sonda.tramo) == Some(EstadoTramo::Cortado);
            if !ya_estaba_cortado {
                self.marcar(&sonda.tramo, EstadoTramo::Degradado);
            }
        }
    }

    /// A que tramo se culpa un corte.
    ///
    /// Solo con evidencia: la ultima sonda fallida dentro de la ventana de
    /// atribucion. Sin sondas no se culpa a nadie: inventar un culpable es
    /// peor que no tener ninguno.
    pub fn atribuir(&self, corte: &Corte) -> Option<String> {
        let limite = corte.momento.saturating_sub(VENTANA_ATRIBUCION_MS);
        self.sondas
            .iter()
            .filter(|s| !s.ok && s.momento <= corte.momento && s.momento >= limite)
            .max_by_key(|s| s.momento)
            .map(|s| s.tramo.clone())
    }

    /// Si un tramo esta bloqueado.
    pub fn bloqueado(&self, tramo: &str) -> bool {
        self.estado_de(tramo) == Some(EstadoTramo::Cortado)
    }

    /// Estado de un tramo.
    pub fn estado_de(&self, tramo: &str) -> Option<EstadoTramo> {
        self.estado
            .iter()
            .find(|(t, _)| t == tramo)
            .map(|(_, e)| *e)
    }

    /// Estado de un tramo, o `Sano` si no se conoce.
    pub fn estado_o_sano(&self, tramo: &str) -> EstadoTramo {
        self.estado_de(tramo).unwrap_or_default()
    }

    /// Las sondas registradas.
    pub fn sondas(&self) -> &[Sonda] {
        &self.sondas
    }

    /// Fija el estado de un tramo.
    fn marcar(&mut self, tramo: &str, estado: EstadoTramo) {
        match self.estado.iter_mut().find(|(t, _)| t == tramo) {
            Some((_, e)) => *e = estado,
            None => self.estado.push((tramo.to_string(), estado)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una racha de cortes no dispara una racha de sondas.
    #[test]
    fn una_racha_de_cortes_no_dispara_una_racha_de_sondas() {
        let mut r = RegistradorCortes::nueva();
        let primero = r.registrar_corte(&Corte {
            tramo: "salida".to_string(),
            momento: 1_000,
        });
        let segundo = r.registrar_corte(&Corte {
            tramo: "salida".to_string(),
            momento: 2_000,
        });
        assert!(primero, "el primer corte lanza rafaga");
        assert!(
            !segundo,
            "un corte milisegundos despues NO lanza otra rafaga"
        );
    }

    /// Pasado el intervalo, se vuelve a sondar.
    #[test]
    fn pasado_el_intervalo_se_vuelve_a_sondar() {
        let mut r = RegistradorCortes::nueva();
        r.registrar_corte(&Corte {
            tramo: "salida".to_string(),
            momento: 1_000,
        });
        let despues = r.registrar_corte(&Corte {
            tramo: "salida".to_string(),
            momento: 1_000 + INTERVALO_RAFAGA_MS,
        });
        assert!(despues, "pasado el intervalo toca volver a sondar");
    }

    /// El corte se culpa al ultimo tramo que fallo, no al primero que se vio.
    #[test]
    fn el_corte_se_atribuye_al_ultimo_tramo_fallido() {
        let mut r = RegistradorCortes::nueva();
        r.registrar_sonda(&Sonda {
            tramo: "salida".to_string(),
            momento: 1_000,
            ok: false,
        });
        r.registrar_sonda(&Sonda {
            tramo: "intermedio".to_string(),
            momento: 1_500,
            ok: false,
        });
        let corte = Corte {
            tramo: "salida".to_string(),
            momento: 2_000,
        };
        assert_eq!(r.atribuir(&corte).as_deref(), Some("intermedio"));
    }

    /// Sin sondas no hay atribucion: no se acusa a nadie sin evidencia.
    #[test]
    fn sin_sondas_no_hay_atribucion() {
        let r = RegistradorCortes::nueva();
        let corte = Corte {
            tramo: "salida".to_string(),
            momento: 2_000,
        };
        assert_eq!(r.atribuir(&corte), None);
    }

    /// Una sonda fallida demasiado vieja no culpa a un corte posterior.
    #[test]
    fn una_sonda_fuera_de_la_ventana_no_atribuye() {
        let mut r = RegistradorCortes::nueva();
        r.registrar_sonda(&Sonda {
            tramo: "salida".to_string(),
            momento: 1_000,
            ok: false,
        });
        let corte = Corte {
            tramo: "salida".to_string(),
            momento: 1_000 + VENTANA_ATRIBUCION_MS + 1_000,
        };
        assert_eq!(r.atribuir(&corte), None);
    }

    /// Un tramo cortado bloquea, y se desbloquea con una sonda buena (no con
    /// el paso del tiempo).
    #[test]
    fn un_tramo_cortado_bloquea_hasta_que_la_sonda_pasa() {
        let mut r = RegistradorCortes::nueva();
        r.registrar_corte(&Corte {
            tramo: "salida".to_string(),
            momento: 1_000,
        });
        assert!(r.bloqueado("salida"), "el corte bloquea el tramo");
        r.registrar_sonda(&Sonda {
            tramo: "salida".to_string(),
            momento: 2_000,
            ok: false,
        });
        assert!(
            r.bloqueado("salida"),
            "una sonda mala no levanta el bloqueo"
        );
        r.registrar_sonda(&Sonda {
            tramo: "salida".to_string(),
            momento: 3_000,
            ok: true,
        });
        assert!(!r.bloqueado("salida"), "una sonda buena levanta el bloqueo");
        assert_eq!(r.estado_o_sano("salida"), EstadoTramo::Sano);
    }

    /// Un tramo que solo ha fallado queda degradado, no cortado: todavia se
    /// puede usar.
    #[test]
    fn un_tramo_que_solo_falla_queda_degradado() {
        let mut r = RegistradorCortes::nueva();
        r.registrar_sonda(&Sonda {
            tramo: "intermedio".to_string(),
            momento: 1_000,
            ok: false,
        });
        assert_eq!(r.estado_o_sano("intermedio"), EstadoTramo::Degradado);
        assert!(!r.bloqueado("intermedio"));
    }
}
