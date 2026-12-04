//! Que debate se permite por nivel de importancia, y cuanto consume.
//!
//! # ORIGEN (puerto directo, Apache-2.0)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `ugurboz/openchef` | `crates/openchef-core/src/debate.rs` | `Debate` / `DebateDepth` / `MAX_CRITICS` / `MAX_ROUNDS` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # QUE SE TRASPLANTA (la idea, no el fichero)
//!
//! 1. El debate NO es igual para todo: hay una TABLA de profundidad por
//!    importancia (bajo: nada; normal: una ronda de revision; alto: un
//!    critico + dos rondas + auditoria; critico: dos criticos + tres rondas +
//!    auditoria).
//! 2. Hay un TECHO: como maximo 3 criticos y 5 rondas.
//! 3. Los parametros se validan: criticos y rondas de consejo van juntos (o los
//!    dos a cero, o los dos positivos) y nada pasa de los techos.
//! 4. Hay un PRESUPUESTO por tarea (2 × pasos + 4 por defecto), que se puede
//!    fijar a mano.
//! 5. Bajo presion de cuota la profundidad BAJA un nivel: se discute menos, no
//!    se pierde el trabajo.
//!
//! # ADAPTACIONES (por que no es una copia)
//!
//! * `Importance` (del crate del upstream) -> `Importancia` propia: el daemon
//!   no tiene ese tipo y este modulo no puede depender de otro.
//! * Los nombres de campo van en ingles como en el upstream (`council_critics`,
//!   `council_rounds`, `review_rounds`, `audit`) porque el JSON de la
//!   configuracion del daemon ya usa esa forma; los COMENTARIOS y los tipos
//!   publicos van en español, como el resto del daemon.
//! * Sin `unwrap` ni `panic`: los problemas se DEVUELVEN como lista.

/// Criticos que puede tener como maximo un consejo.
pub const MAX_CRITICOS: u32 = 3;
/// Rondas como maximo (de consejo o de revision).
pub const MAX_RONDAS: u32 = 5;

/// El techo de criticos de un consejo (el knob `agente.debate_max_criticos`).
///
/// MEASURED (2026-12-04): the ceiling was the constant above, so it could
/// not be adjusted; now the knob decides.
pub fn max_criticos() -> u32 {
    crate::effective_config::u64_de("agente.debate_max_criticos", 3) as u32
}

/// El techo de rondas (de consejo o de revision) (the knob
/// `agente.debate_max_rondas`).
pub fn max_rondas() -> u32 {
    crate::effective_config::u64_de("agente.debate_max_rondas", 5) as u32
}

/// Los turnos que el presupuesto del debate gasta por paso (the knob
/// `agente.debate_turnos_por_paso`).
pub fn turnos_por_paso() -> u32 {
    crate::effective_config::u64_de("agente.debate_turnos_por_paso", 2) as u32
}

/// Los turnos extra que el presupuesto del debate gasta por tarea (the knob
/// `agente.debate_turnos_extra`).
pub fn turnos_extra() -> u32 {
    crate::effective_config::u64_de("agente.debate_turnos_extra", 4) as u32
}

/// Cuanto importa la tarea: decide la profundidad del debate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Importancia {
    /// Tarea mecanica: ni una ronda.
    Baja,
    /// La mayoria de las tareas: una revision.
    Normal,
    /// Tarea importante: un critico, dos rondas y auditoria.
    Alta,
    /// Tarea critica: dos criticos, tres rondas y auditoria.
    Critica,
}

impl Importancia {
    /// Todos los niveles, de menor a mayor.
    pub const ALL: [Importancia; 4] = [
        Importancia::Baja,
        Importancia::Normal,
        Importancia::Alta,
        Importancia::Critica,
    ];

    /// El nombre corto, para logs y configuracion.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Baja => "baja",
            Self::Normal => "normal",
            Self::Alta => "alta",
            Self::Critica => "critica",
        }
    }

    /// Un nivel MENOS (el mas bajo se queda): la profundidad con poca cuota.
    #[must_use]
    pub const fn bajada(self) -> Self {
        match self {
            Self::Baja | Self::Normal => Self::Baja,
            Self::Alta => Self::Normal,
            Self::Critica => Self::Alta,
        }
    }
}

/// El debate de un nivel de importancia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfundidadDebate {
    /// Criticos del consejo, cada uno de otro proveedor.
    pub council_critics: u32,
    /// Rondas de critica del consejo, como maximo.
    pub council_rounds: u32,
    /// Rondas de revision-arreglo de un paso, como maximo.
    pub review_rounds: u32,
    /// Se audita el pipeline al terminar.
    pub audit: bool,
}

impl ProfundidadDebate {
    /// La tabla de profundidad por importancia.
    #[must_use]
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

    /// Que esta mal en esta profundidad, si algo: los techos y la coherencia
    /// entre criticos y rondas de consejo.
    #[must_use]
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

/// Los ajustes de debate de un daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Debate {
    /// Turnos de debate que una tarea puede gastar; `None` es 2 × pasos + 4.
    pub max_turnos_por_tarea: Option<u32>,
    /// La profundidad por importancia, de menor a mayor.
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
    /// La profundidad de una importancia.
    #[must_use]
    pub const fn profundidad(&self, importancia: Importancia) -> ProfundidadDebate {
        self.profundidad[ranura(importancia)]
    }

    /// Cambia la profundidad de una importancia.
    pub const fn fija_profundidad(
        &mut self,
        importancia: Importancia,
        profundidad: ProfundidadDebate,
    ) {
        self.profundidad[ranura(importancia)] = profundidad;
    }

    /// Los turnos de debate que una tarea de `pasos` pasos puede gastar.
    #[must_use]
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

    /// La profundidad BAJADA un nivel (presion de cuota): se discute menos.
    #[must_use]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_tabla_depende_de_la_importancia() {
        let d = Debate::default();
        assert_eq!(d.profundidad(Importancia::Normal).review_rounds, 1);
        assert!(!d.profundidad(Importancia::Normal).audit);
        assert!(d.profundidad(Importancia::Alta).audit);
        assert_eq!(d.profundidad(Importancia::Critica).council_critics, 2);
        assert_eq!(d.profundidad(Importancia::Baja).review_rounds, 0);
    }

    #[test]
    fn el_presupuesto_es_dos_por_paso_mas_cuatro() {
        let d = Debate::default();
        assert_eq!(d.presupuesto(3), 10);
        assert_eq!(d.presupuesto(0), 4);
        let mut custom = d.clone();
        custom.max_turnos_por_tarea = Some(7);
        assert_eq!(custom.presupuesto(3), 7);
    }

    #[test]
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

    #[test]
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

    #[test]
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
