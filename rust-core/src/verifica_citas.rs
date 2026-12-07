//! MECHANICAL verification of appointments: it is verified by the code, not a model.
//!
//! ORIGIN (port due to reimplementation of the mechanical part): varun29ankuS/shodhRAG,
//! crates/shodh-rag/src/harness/grounding/verify.rs, trait EntailmentScorer.
//! Upstream license: Apache-2.0 (LICENSE file in the root of the repo).
//! Modulo destino declarado: rust-core/src/gates.rs.
//!
//! The idea that is carried: in a recovery system the serious failure is not a
//! wrong answer, is a correct answer with a fake quote.
//! Checking the quote mechanically (the passage supports the statement) is
//! cheap, local and deterministic; asking a model reintroduces the problem.
//! Lo que no se sostiene se marca en linea, no se oculta.
//!
//! Daemon conventions: names and documentation in Spanish, without panics,
//! y con test unitario.

use std::collections::BTreeSet;

/// Minimum overlap of tokens to consider an assertion supported.
pub const SOLAPE_MINIMO: f64 = 0.6;

/// Afirmacion que se quiere verificar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Afirmacion {
    /// Texto de la afirmacion.
    pub texto: String,
    /// Numbers that the statement supports (extracted from the text if omitted).
    pub numeros: Vec<String>,
}

/// Passage of origin against which the statement is verified.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pasaje {
    /// Ruta o URL del pasaje.
    pub ruta: String,
    /// Texto del pasaje.
    pub texto: String,
}

/// Mechanical verdict on an assertion.
#[derive(Clone, Debug, PartialEq)]
pub struct Veredicto {
    /// If the passage supports the claim.
    pub soportada: bool,
    /// Fraction of statement tokens present in the passage.
    pub solape: f64,
    /// Numbers in the statement that do not appear in the passage.
    pub numeros_faltantes: Vec<String>,
    /// Passage that best supports the statement, if any.
    pub pasaje_citado: Option<String>,
    /// Explicacion legible del veredicto.
    pub motivo: String,
}

/// Tokeniza el texto en palabras significativas (minusculas, alfanumericas,
/// de cuatro letras o mas).
pub fn tokens_significativos(texto: &str) -> BTreeSet<String> {
    texto
        .split(|c: char| !c.is_alphanumeric())
        .filter(|palabra| palabra.chars().count() >= 4)
        .map(|palabra| palabra.to_lowercase())
        .collect()
}

/// Extract the numbers that appear in the text (integers and decimals).
pub fn extrae_numeros(texto: &str) -> Vec<String> {
    let mut numeros: Vec<String> = Vec::new();
    let mut actual = String::new();
    let mut decimal = false;
    for caracter in texto.chars() {
        if caracter.is_ascii_digit() {
            actual.push(caracter);
        } else if caracter == '.' && !actual.is_empty() && !decimal {
            actual.push(caracter);
            decimal = true;
        } else {
            if !actual.is_empty() {
                let limpio = actual.trim_end_matches('.').to_string();
                if !limpio.is_empty() && !numeros.contains(&limpio) {
                    numeros.push(limpio);
                }
            }
            actual.clear();
            decimal = false;
        }
    }
    if !actual.is_empty() {
        let limpio = actual.trim_end_matches('.').to_string();
        if !limpio.is_empty() && !numeros.contains(&limpio) {
            numeros.push(limpio);
        }
    }
    numeros
}

/// Verify a statement against a list of passages.
///
/// The verdict is deterministic: same text, same result, without spending a
/// llamada de modelo.
pub fn verifica(afirmacion: &Afirmacion, pasajes: &[Pasaje]) -> Veredicto {
    let tokens = tokens_significativos(&afirmacion.texto);
    let numeros = if afirmacion.numeros.is_empty() {
        extrae_numeros(&afirmacion.texto)
    } else {
        afirmacion.numeros.clone()
    };

    let mut mejor: Option<(f64, Vec<String>, String)> = None;
    for pasaje in pasajes {
        if pasaje.texto.trim().is_empty() {
            continue;
        }
        let tokens_pasaje = tokens_significativos(&pasaje.texto);
        let comunes = tokens.intersection(&tokens_pasaje).count();
        let solape = if tokens.is_empty() {
            0.0
        } else {
            comunes as f64 / tokens.len() as f64
        };
        let faltantes: Vec<String> = numeros
            .iter()
            .filter(|numero| !pasaje.texto.contains(numero.as_str()))
            .cloned()
            .collect();
        let mejor_palabra = match &mejor {
            Some((solape_actual, faltantes_actual, _)) => {
                solape > *solape_actual
                    || (solape == *solape_actual && faltantes.len() < faltantes_actual.len())
            }
            None => true,
        };
        if mejor_palabra {
            mejor = Some((solape, faltantes, pasaje.ruta.clone()));
        }
    }

    match mejor {
        None => Veredicto {
            soportada: false,
            solape: 0.0,
            numeros_faltantes: numeros,
            pasaje_citado: None,
            motivo: "no hay ningun pasaje que compruebe la afirmacion".to_string(),
        },
        Some((solape, faltantes, ruta)) => {
            let soportada = solape >= SOLAPE_MINIMO && faltantes.is_empty();
            let motivo = if !faltantes.is_empty() {
                format!(
                    "el pasaje no contiene los numeros: {}",
                    faltantes.join(", ")
                )
            } else if soportada {
                format!("el pasaje sostiene la afirmacion (solape {:.2})", solape)
            } else {
                format!(
                    "el pasaje solo sostiene parte de la afirmacion (solape {:.2})",
                    solape
                )
            };
            Veredicto {
                soportada,
                solape,
                numeros_faltantes: faltantes,
                pasaje_citado: Some(ruta),
                motivo,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_afirmacion_sostenida_pasa() {
        let afirmacion = Afirmacion {
            texto: "el daemon arranca el motor de delegacion".to_string(),
            numeros: vec![],
        };
        let pasajes = vec![Pasaje {
            ruta: "src/lib.rs".to_string(),
            texto: "el daemon arranca el motor de delegacion al inicializar".to_string(),
        }];
        let veredicto = verifica(&afirmacion, &pasajes);
        assert!(veredicto.soportada);
        assert_eq!(veredicto.pasaje_citado, Some("src/lib.rs".to_string()));
        assert!(veredicto.numeros_faltantes.is_empty());
    }

    #[test]
    fn una_afirmacion_sin_respaldo_no_pasa() {
        let afirmacion = Afirmacion {
            texto: "el daemon arranca el motor de delegacion".to_string(),
            numeros: vec![],
        };
        let pasajes = vec![Pasaje {
            ruta: "docs/otro.md".to_string(),
            texto: "documentacion sobre el modo de instalacion en movil".to_string(),
        }];
        let veredicto = verifica(&afirmacion, &pasajes);
        assert!(!veredicto.soportada);
        assert!(veredicto.solape < SOLAPE_MINIMO);
    }

    #[test]
    fn los_numeros_que_faltan_se_marcan() {
        let afirmacion = Afirmacion {
            texto: "la suite ejecuta 42 pruebas".to_string(),
            numeros: vec![],
        };
        let pasajes = vec![Pasaje {
            ruta: "src/tests.rs".to_string(),
            texto: "la suite ejecuta algunas pruebas del daemon".to_string(),
        }];
        let veredicto = verifica(&afirmacion, &pasajes);
        assert!(!veredicto.soportada);
        assert_eq!(veredicto.numeros_faltantes, vec!["42".to_string()]);
    }

    #[test]
    fn sin_pasajes_el_veredicto_es_negativo() {
        let afirmacion = Afirmacion {
            texto: "algo que nadie sostiene".to_string(),
            numeros: vec![],
        };
        let veredicto = verifica(&afirmacion, &[]);
        assert!(!veredicto.soportada);
        assert_eq!(veredicto.pasaje_citado, None);
    }

    #[test]
    fn los_numeros_se_extraen_del_texto() {
        let numeros = extrae_numeros("gasto 12.5 USD en 3 horas");
        assert_eq!(numeros, vec!["12.5".to_string(), "3".to_string()]);
    }
}
