// ! What debate is allowed by level of importance, and how much it consumes.
//!
// ! # SOURCE (direct port, Apache-2.0)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `ugurboz/openchef` | `crates/openchef-core/src/debate.rs` | `Debate` / `DebateDepth` / `MAX_CRITICS` / `MAX_ROUNDS` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
// ! # THAT IS TRANSPLANT (the idea, not the file)
//!
// ! 1. The debate is NOT the same for everything: there is a depth CHART per
// !    importance (low: nothing; normal: one round of review; high: a
// !    critical + two rounds + audit; critical: two critical + three rounds +
//!    auditoria).
// ! 2. There is a CEILING: maximum 3 crits and 5 rounds.
// ! 3. The parameters are validated: critiques and advice rounds go together (or the
// !    two to zero, or both positive) and nothing happens beyond the ceilings.
// ! 4. There is one BUDGET per task (2 × steps + 4 by default), which can be
// !    set by hand.
// ! 5. Under quota pressure the depth GOES DOWN one level: it is discussed less, no
// !    job is lost.
//!
// ! # ADAPTATIONS (because it is not a copy)
//!
//! * `Importance` (del crate del upstream) -> `Importancia` propia: el daemon
// !   It does not have that type and this module cannot depend on another.
//! * Los nombres de campo van en ingles como en el upstream (`council_critics`,
//!   `council_rounds`, `review_rounds`, `audit`) porque el JSON de la
// !   daemon configuration already uses that way; COMMENTS and types
// !   public ones are in Spanish, like the rest of the daemon.
//! * Sin `unwrap` ni `panic`: los problemas se DEVUELVEN como lista.

// / Critics who may have at most one piece of advice.
pub const MAX_CRITICOS: u32 = 3;
// / Maximum rounds (advice or review).
pub const MAX_RONDAS: u32 = 5;

/// El techo de criticos de un consejo (el knob `agente.debate_max_criticos`).
///
// / MEASURED (2026-12-04): the ceiling was the constant above, so it could
// / not be adjusted; now the knob decides.
pub fn max_criticos() -> u32 {
    crate::effective_config::u64_de("agente.debate_max_criticos", 3) as u32
}

// / The ceiling of rounds (of advice or review) (the knob
/// `agente.debate_max_rondas`).
pub fn max_rondas() -> u32 {
    crate::effective_config::u64_de("agente.debate_max_rondas", 5) as u32
}

// / The turns the budget of the debate spends per step (the knob
/// `agente.debate_turnos_por_paso`).
pub fn turnos_por_paso() -> u32 {
    crate::effective_config::u64_de("agente.debate_turnos_por_paso", 2) as u32
}

// / The extra turns the budget of the debate spends per task (the knob
/// `agente.debate_turnos_extra`).
pub fn turnos_extra() -> u32 {
    crate::effective_config::u64_de("agente.debate_turnos_extra", 4) as u32
}

// / How much the task matters: decides the depth of the debate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Importancia {
    // / Mechanical task: not one round.
    Baja,
    // / Most tasks: a review.
    Normal,
    // / Important task: a critic, two rounds and audit.
    Alta,
    // / Critical task: two critics, three rounds and audit.
    Critica,
}

impl Importancia {
    // / All levels, from lowest to highest.
    pub const ALL: [Importancia; 4] = [
        Importancia::Baja,
        Importancia::Normal,
        Importancia::Alta,
        Importancia::Critica,
    ];

    // / The short name, for logs and configuration.
    # [must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Baja => "baja",
            Self::Normal => "normal",
            Self::Alta => "alta",
            Self::Critica => "critica",
        }
    }

    // / One level LESS (the lowest stays): depth with little fee.
    # [must_use]
    pub const fn bajada(self) -> Self {
        match self {
            Self::Baja | Self::Normal => Self::Baja,
            Self::Alta => Self::Normal,
            Self::Critica => Self::Alta,
        }
    }
}

// / The debate of a level of importance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfundidadDebate {
    // / Critics of the advice, each from another provider.
    pub council_critics: u32,
    // / Rounds of criticism from the council, at most.
    pub council_rounds: u32,
    // / Review-fix rounds of one step, maximum.
    pub review_rounds: u32,
    // / The pipeline is audited upon completion.
    pub audit: bool,
}

impl ProfundidadDebate {
    // / The depth chart by importance.
    # [must_use]
    pub const fn tabla(importancia: Importancia) -> Self {
        let (council_critics, council_rounds, review_rounds, audit) = match importancia {
            Importancia::Baja => (0, 0, 0, false),
            Importancia::Normal => (0, 0, 1, false),
            Importancia::Alta => (1, 2, 2, true),
            Importancia::Critica => (2, 3, 3, true),
        };
        Self {
            council_critics,
            council_rounds,
            review_rounds,
            audit,
        }
    }

    // / What's wrong with this depth, if anything: ceilings and coherence
    // / between critics and rounds of advice.
    # [must_use]
    pub fn problemas(&self) -> Vec<String> {
        let mut out = Vec::new();
        let techo_criticos = max_criticos();
        let techo_rondas = max_rondas();
        if self.council_critics > techo_criticos {
            out.push(format!(
                "council_critics: como maximo {techo_criticos}, {}",
                self.council_critics
            ));
        }
        if self.council_rounds > techo_rondas {
            out.push(format!(
                "council_rounds: como maximo {techo_rondas}, {}",
                self.council_rounds
            ));
        }
        if self.review_rounds > techo_rondas {
            out.push(format!(
                "review_rounds: como maximo {techo_rondas}, {}",
                self.review_rounds
            ));
        }
        if (self.council_critics == 0) != (self.council_rounds == 0) {
            out.push(
                "council_critics y council_rounds: los dos a cero o los dos positivos".to_string(),
            );
        }
        out
    }
}

// / The discussion settings of a daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Debate {
    /// Turnos de debate que una tarea puede gastar; `None` es 2 × pasos + 4.
    pub max_turnos_por_tarea: Option<u32>,
    // / Depth by importance, from lowest to highest.
    profundidad: [ProfundidadDebate; 4],
}

impl Default for Debate {
    fn default() -> Self {
        Self {
            max_turnos_por_tarea: None,
            profundidad: [
                Importancia::Baja,
                Importancia::Normal,
                Importancia::Alta,
                Importancia::Critica,
            ]
            .map(ProfundidadDebate::tabla),
        }
    }
}

impl Debate {
    // / The depth of an importance.
    # [must_use]
    pub const fn profundidad(&self, importancia: Importancia) -> ProfundidadDebate {
        self.profundidad[ranura(importancia)]
    }

    // / Change the depth of an importance.
    pub const fn fija_profundidad(
        &mut self,
        importancia: Importancia,
        profundidad: ProfundidadDebate,
    ) {
        self.profundidad[ranura(importancia)] = profundidad;
    }

    /// Los turnos de debate que una tarea de `pasos` pasos puede gastar.
    # [must_use]
    pub fn presupuesto(&self, pasos: usize) -> u32 {
        match self.max_turnos_por_tarea {
            Some(n) => n,
            None => {
                let pasos = u32::try_from(pasos).unwrap_or(u32::MAX);
                pasos
                    .saturating_mul(turnos_por_paso())
                    .saturating_add(turnos_extra())
            }
        }
    }

    // / Depth LOWER one level (quota pressure): less discussed.
    # [must_use]
    pub fn profundidad_bajada(&self, importancia: Importancia) -> ProfundidadDebate {
        self.profundidad(importancia.bajada())
    }
}

const fn ranura(importancia: Importancia) -> usize {
    match importancia {
        Importancia::Baja => 0,
        Importancia::Normal => 1,
        Importancia::Alta => 2,
        Importancia::Critica => 3,
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn la_tabla_depende_de_la_importancia() {
        let d = Debate::default();
        assert_eq!(d.profundidad(Importancia::Normal).review_rounds, 1);
        assert!(!d.profundidad(Importancia::Normal).audit);
        assert!(d.profundidad(Importancia::Alta).audit);
        assert_eq!(d.profundidad(Importancia::Critica).council_critics, 2);
        assert_eq!(d.profundidad(Importancia::Baja).review_rounds, 0);
    }

    # [test]
    fn el_presupuesto_es_dos_por_paso_mas_cuatro() {
        let d = Debate::default();
        assert_eq!(d.presupuesto(3), 10);
        assert_eq!(d.presupuesto(0), 4);
        let mut custom = d.clone();
        custom.max_turnos_por_tarea = Some(7);
        assert_eq!(custom.presupuesto(3), 7);
    }

    # [test]
    fn bajo_presion_de_cuota_la_profundidad_baja_un_nivel() {
        let d = Debate::default();
        assert_eq!(
            d.profundidad_bajada(Importancia::Critica),
            d.profundidad(Importancia::Alta)
        );
        assert_eq!(Importancia::Critica.bajada(), Importancia::Alta);
        assert_eq!(Importancia::Baja.bajada(), Importancia::Baja);
        assert_eq!(Importancia::Normal.bajada(), Importancia::Baja);
    }

    # [test]
    fn la_profundidad_se_valida_y_se_avisa() {
        for i in Importancia::ALL {
            assert!(
                ProfundidadDebate::tabla(i).problemas().is_empty(),
                "{:?} deberia ser valida",
                i
            );
        }
        let mala = ProfundidadDebate {
            council_critics: 4,
            council_rounds: 0,
            review_rounds: 6,
            audit: false,
        };
        let problemas = mala.problemas();
        assert_eq!(problemas.len(), 3, "{:?}", problemas);
    }

    # [test]
    fn la_profundidad_se_puede_cambiar_por_importancia() {
        let mut d = Debate::default();
        let nueva = ProfundidadDebate {
            council_critics: 1,
            council_rounds: 1,
            review_rounds: 1,
            audit: true,
        };
        d.fija_profundidad(Importancia::Baja, nueva);
        assert_eq!(d.profundidad(Importancia::Baja), nueva);
        assert_eq!(d.profundidad(Importancia::Normal).review_rounds, 1);
    }
}
