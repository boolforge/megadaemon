//! Blocking measured by sections: when something falls, it is said **which section** is
//! cayo, se bloquea ese tramo (no se sale en claro a reintentar) y no se
//! launches a probe for each failure.
//!
//! REAL PROBLEM: An output that is cut off generates a **streak** of failures, not
//! one. If each failure triggers its own probe and its own retry, the
//! daemon punishes the output that is already down, exhausts the quota that is still
//! would work and on top of that he doesn't know **which** of the sections failed: he only sees "no
//! funciona" y reintenta a ciegas.
//!
//! LA IDEA QUE SE TRASPLANTA (de `JiachengWu591/anchor`,
//! `crates/agent/src/disconnects.rs`):
//!
//! 1. **A failure brings a streak**: there is a minimum interval between probes, so
//! that a streak of cuts does not trigger a streak of probes.
//! 2. **It is attributed by evidence**: the cut is blamed on the last section that
//! error in the attribution window, not the first one seen.
//! 3. **It blocks, it is not retried in clear**: while a leg is
//! cut off, traffic does **not** come out on the open road waiting for
//! square; He leaves by the alternative path or stays still.
//! 4. **Unlocks with good probe**: The lock is lifted when the
//! stretch responds, not when time passes.
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - The **burst interval**, **attribution window** and
//! the block/unlock mechanics, with the names in Spanish.
//! - NO se trasplanta ellector de `sing-box.log` ni la API de Clash: en el
//!   daemon las sondas las hace `provider_retry.rs` y el estado vive en
//!   `quota_guard.rs`.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: JiachengWu591/anchor `crates/agent/src/disconnects.rs`
//! (`BURST_EVERY`, `settle`, `burst`) — MIT — 2026-12-04.

/// Intervalo minimo entre dos rafagas de sonda (milisegundos).
///
/// A network failure brings a streak of outages: probing each one is punishing
/// an exit that is already down.
pub const INTERVALO_RAFAGA_MS: i64 = 10_000;

/// Attribution window: how old the probe may be that blames the
/// corte (milisegundos).
pub const VENTANA_ATRIBUCION_MS: i64 = 15_000;

/// State of a section of the chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EstadoTramo {
    /// El tramo responde.
    #[default]
    Sano,
    /// The section failed, but it has not yet been blocked.
    Degradado,
    /// The section is closed: traffic does not exit through it.
    Cortado,
}

/// One probe: one section has been tested at one time.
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
    /// Section where the cut has been seen.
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

    /// It registers a cut and says if it is time to launch a burst of probes.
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

    /// Register a probe and update the status of the section.
    pub fn registrar_sonda(&mut self, sonda: &Sonda) {
        self.sondas.push(sonda.clone());
        if sonda.ok {
            // A good probe lifts the blockage: the section responds.
            self.marcar(&sonda.tramo, EstadoTramo::Sano);
        } else {
            let ya_estaba_cortado = self.estado_de(&sonda.tramo) == Some(EstadoTramo::Cortado);
            if !ya_estaba_cortado {
                self.marcar(&sonda.tramo, EstadoTramo::Degradado);
            }
        }
    }

    /// Which section is blamed for an outage?
    ///
    /// Only with evidence: the last failed probe within the window of
    /// attribution. Without probes, no one is blamed: inventing a culprit is
    /// peor que no tener ninguno.
    pub fn atribuir(&self, corte: &Corte) -> Option<String> {
        let limite = corte.momento.saturating_sub(VENTANA_ATRIBUCION_MS);
        self.sondas
            .iter()
            .filter(|s| !s.ok && s.momento <= corte.momento && s.momento >= limite)
            .max_by_key(|s| s.momento)
            .map(|s| s.tramo.clone())
    }

    /// If a section is blocked.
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

    /// Sets the status of a section.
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

    /// After the interval, the probe is probed again.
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

    /// The cut is blamed on the last section that failed, not the first one that was seen.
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

    /// Without probes there is no attribution: no one is accused without evidence.
    #[test]
    fn sin_sondas_no_hay_atribucion() {
        let r = RegistradorCortes::nueva();
        let corte = Corte {
            tramo: "salida".to_string(),
            momento: 2_000,
        };
        assert_eq!(r.atribuir(&corte), None);
    }

    /// A failed probe that is too old does not blame a later cut.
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

    /// A cut section blocks, and is unblocked with a good probe (not with
    /// the passage of time).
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

    /// A section that has only failed is degraded, not cut: it is still
    /// can use.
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
