//! Memory admission is an explicit gate with reason, not a silent filter.
//!
//! ORIGEN (puerto directo): agentmemoir/clio,
//! crates/clio-admission/src/decision.rs, simbolos Candidate,
//! EXACT_DUPLICATE_REASON, is_exact_duplicate_reason y FactorBreakdown.
//! Upstream license: Apache-2.0 (LICENSE file in the root of the repo).
//! Modulo destino declarado: rust-core/src/agent_core.rs.
//!
//! The idea that is carried: when something enters memory you have to be able to say
//! WHY it was kept and WHY it was rejected. Exact duplicate rejection is
//! unconditional (no setting turns it off), while rejection by
//! lack of novelty if it can be moved. That distinction is what allows the
//! host doesn't confuse one thing with the other, and that's just the kind of reason the
//! board de MegaDaemon necesita guardar.
//!
//! Daemon conventions: names and documentation in Spanish, without panics,
//! y con test unitario.

use std::collections::BTreeSet;

/// Reason for rejection due to exact duplicate (unconditional).
pub const MOTIVO_DUPLICADO_EXACTO: &str = "duplicado_exacto";

/// Score threshold to admit a piece.
pub const UMBRAL_ADMISION: f64 = 0.5;

/// Minimum novelty: below it is considered that the piece was already saved.
pub const UMBRAL_NOVEDAD: f64 = 0.15;

/// Ponderacion de los cuatro factores (utilidad, confianza, novedad, prior).
pub const PESOS: [f64; 4] = [0.35, 0.3, 0.25, 0.1];

/// If the reason is unconditional rejection for exact duplicate.
pub fn es_duplicado_exacto(motivo: &str) -> bool {
    motivo.starts_with(MOTIVO_DUPLICADO_EXACTO)
}

/// Class of the piece that you want to save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClasePieza {
    /// Hecho semantico (categoria permitida).
    Semantica,
    /// Recuerdo episodico (tipo permitido).
    Episodica,
}

impl ClasePieza {
    /// Nombre estable de la clase.
    pub fn as_str(&self) -> &'static str {
        match self {
            ClasePieza::Semantica => "semantica",
            ClasePieza::Episodica => "episodica",
        }
    }
}

/// The four rated factors of an admission.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Factores {
    /// Utilidad futura.
    pub utilidad: f64,
    /// Confianza factual.
    pub confianza: f64,
    /// Novedad frente a lo ya guardado.
    pub novedad: f64,
    /// Prior por tipo de pieza.
    pub prior_tipo: f64,
}

/// Admission decision with its reason.
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    /// Si la pieza se admite.
    pub admitida: bool,
    /// Reason for admission or rejection.
    pub motivo: String,
    /// Puntuacion ponderada.
    pub puntuacion: f64,
    /// Factors that compose it.
    pub factores: Factores,
}

/// Normalizes a value to the interval 0..1 (a NaN stays at 0).
pub fn limita01(valor: f64) -> f64 {
    if valor.is_nan() {
        return 0.0;
    }
    valor.clamp(0.0, 1.0)
}

/// Palabras normalizadas de un texto (minusculas, de cuatro letras o mas).
pub fn palabras(texto: &str) -> BTreeSet<String> {
    texto
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| p.chars().count() >= 4)
        .map(|p| p.to_lowercase())
        .collect()
}

/// Similitud de Jaccard entre dos conjuntos de palabras.
pub fn jaccard(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let interseccion = a.intersection(b).count() as f64;
    let union = a.union(b).count() as f64;
    if union == 0.0 {
        0.0
    } else {
        interseccion / union
    }
}

/// Newness of a text compared to what has already been saved (0 = repeated, 1 = new).
pub fn novedad_contra(texto: &str, guardados: &[String]) -> f64 {
    if guardados.is_empty() {
        return 1.0;
    }
    let piezas = palabras(texto);
    let maximo = guardados
        .iter()
        .map(|guardado| jaccard(&piezas, &palabras(guardado)))
        .fold(0.0_f64, |acc, v| if v > acc { v } else { acc });
    limita01(1.0 - maximo)
}

/// Decide if a piece enters memory.
///
/// The exact duplicate (same normalized text that is already saved) is a
/// rechazo INCONDICIONAL con el motivo `duplicado_exacto`; en caso contrario
/// decides the weighted score and the reason says if there was a lack of novelty or if the
/// puntuacion se quedo corta.
pub fn decide(
    clase: ClasePieza,
    texto: &str,
    guardados: &[String],
    utilidad: f64,
    confianza: f64,
) -> Decision {
    let piezas = palabras(texto);
    for guardado in guardados {
        if piezas == palabras(guardado) {
            return Decision {
                admitida: false,
                motivo: format!("{}: {}", MOTIVO_DUPLICADO_EXACTO, guardado),
                puntuacion: 0.0,
                factores: Factores {
                    utilidad,
                    confianza,
                    novedad: 0.0,
                    prior_tipo: 0.0,
                },
            };
        }
    }

    let novedad = novedad_contra(texto, guardados);
    let factores = Factores {
        utilidad: limita01(utilidad),
        confianza: limita01(confianza),
        novedad,
        prior_tipo: if clase == ClasePieza::Semantica {
            1.0
        } else {
            0.6
        },
    };
    let puntuacion = limita01(
        factores.utilidad * PESOS[0]
            + factores.confianza * PESOS[1]
            + factores.novedad * PESOS[2]
            + factores.prior_tipo * PESOS[3],
    );

    let (admitida, motivo) = if factores.novedad <= UMBRAL_NOVEDAD {
        (false, format!("sin novedad: {}", clase.as_str()))
    } else if puntuacion >= UMBRAL_ADMISION {
        (true, format!("admitida: {}", clase.as_str()))
    } else {
        (false, format!("puntuacion corta: {:.2}", puntuacion))
    };

    Decision {
        admitida,
        motivo,
        puntuacion,
        factores,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_duplicado_exacto_se_rechaza_sin_mirar_los_umbrales() {
        let guardados = vec!["el daemon arranca el motor de delegacion".to_string()];
        let decision = decide(
            ClasePieza::Semantica,
            "el daemon arranca el motor de delegacion",
            &guardados,
            1.0,
            1.0,
        );
        assert!(!decision.admitida);
        assert!(es_duplicado_exacto(&decision.motivo));
        assert_eq!(decision.puntuacion, 0.0);
    }

    #[test]
    fn una_pieza_nueva_y_util_se_admite() {
        let decision = decide(
            ClasePieza::Semantica,
            "el motor de delegacion mide la divergencia entre objetivos",
            &[],
            0.9,
            0.9,
        );
        assert!(decision.admitida);
        assert!(decision.motivo.starts_with("admitida"));
        assert!(decision.puntuacion >= UMBRAL_ADMISION);
    }

    #[test]
    fn lo_que_no_aporta_nada_se_rechaza_por_puntuacion() {
        let decision = decide(
            ClasePieza::Episodica,
            "una observacion sin utilidad ni confianza",
            &[],
            0.1,
            0.1,
        );
        assert!(!decision.admitida);
        assert!(decision.motivo.starts_with("puntuacion corta"));
    }

    #[test]
    fn lo_que_no_es_nuevo_se_rechaza_por_noveldad() {
        let guardados =
            vec!["el motor de delegacion mide la divergencia entre los objetivos".to_string()];
        // Almost the same text: it is not an EXACT duplicate, but it does not contribute anything either.
        let decision = decide(
            ClasePieza::Semantica,
            "el motor de delegacion mide la divergencia entre los objetivos finales",
            &guardados,
            1.0,
            1.0,
        );
        assert!(!decision.admitida);
        assert!(decision.motivo.starts_with("sin novedad"));
    }

    #[test]
    fn la_noveldad_se_mide_por_semejanza_de_palabras() {
        let guardados = vec!["el daemon arranca el motor de delegacion".to_string()];
        let novedad = novedad_contra(
            "el daemon arranca el motor de delegacion con dos agentes",
            &guardados,
        );
        assert!(novedad > 0.0 && novedad < 1.0);
        assert_eq!(novedad_contra("texto nuevo", &[]), 1.0);
    }

    #[test]
    fn los_factores_se_puntuan_dentro_de_rango() {
        assert_eq!(limita01(2.0), 1.0);
        assert_eq!(limita01(-1.0), 0.0);
        assert_eq!(limita01(f64::NAN), 0.0);
    }
}
