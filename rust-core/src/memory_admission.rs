//! La admision de memoria es un gate explicito con motivo, no un filtro silencioso.
//!
//! ORIGEN (puerto directo): agentmemoir/clio,
//! crates/clio-admission/src/decision.rs, simbolos Candidate,
//! EXACT_DUPLICATE_REASON, is_exact_duplicate_reason y FactorBreakdown.
//! Licencia del upstream: Apache-2.0 (fichero LICENSE en la raiz del repo).
//! Modulo destino declarado: rust-core/src/agent_core.rs.
//!
//! La idea que se porta: cuando algo entra en la memoria hay que poder decir
//! POR QUE se guardo y POR QUE se rechazo. El rechazo por duplicado exacto es
//! incondicional (no lo apaga ningun ajuste), mientras que el rechazo por
//! falta de novedad si se puede mover. Esa distincion es la que permite al
//! host no confundir una cosa con la otra, y es justo el tipo de razon que el
//! board de MegaDaemon necesita guardar.
//!
//! Convenciones del daemon: nombres y documentacion en espanol, sin panics,
//! y con test unitario.

use std::collections::BTreeSet;

/// Motivo del rechazo por duplicado exacto (incondicional).
pub const MOTIVO_DUPLICADO_EXACTO: &str = "duplicado_exacto";

/// Umbral de puntuacion para admitir una pieza.
pub const UMBRAL_ADMISION: f64 = 0.5;

/// Novedad minima: por debajo se considera que la pieza ya estaba guardada.
pub const UMBRAL_NOVEDAD: f64 = 0.15;

/// Ponderacion de los cuatro factores (utilidad, confianza, novedad, prior).
pub const PESOS: [f64; 4] = [0.35, 0.3, 0.25, 0.1];

/// Si el motivo es el rechazo incondicional por duplicado exacto.
pub fn es_duplicado_exacto(motivo: &str) -> bool {
    motivo.starts_with(MOTIVO_DUPLICADO_EXACTO)
}

/// Clase de la pieza que se quiere guardar.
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

/// Los cuatro factores puntuados de una admision.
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

/// Decision de admision con su motivo.
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    /// Si la pieza se admite.
    pub admitida: bool,
    /// Motivo de la admision o del rechazo.
    pub motivo: String,
    /// Puntuacion ponderada.
    pub puntuacion: f64,
    /// Factores que la componen.
    pub factores: Factores,
}

/// Normaliza un valor al intervalo 0..1 (un NaN se queda en 0).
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

/// Novedad de un texto frente a lo ya guardado (0 = repetido, 1 = nuevo).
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

/// Decide si una pieza entra en la memoria.
///
/// El duplicado exacto (mismo texto normalizado que ya esta guardado) es un
/// rechazo INCONDICIONAL con el motivo `duplicado_exacto`; en caso contrario
/// decide la puntuacion ponderada y el motivo dice si falto novedad o si la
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
        // Casi el mismo texto: no es duplicado EXACTO, pero tampoco aporta nada.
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
