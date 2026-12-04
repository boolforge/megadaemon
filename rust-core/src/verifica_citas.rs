//! Verificacion MECANICA de citas: la comprueba el codigo, no un modelo.
//!
//! ORIGEN (puerto por reimplementacion de la parte mecanica): varun29ankuS/shodhRAG,
//! crates/shodh-rag/src/harness/grounding/verify.rs, trait EntailmentScorer.
//! Licencia del upstream: Apache-2.0 (fichero LICENSE en la raiz del repo).
//! Modulo destino declarado: rust-core/src/gates.rs.
//!
//! La idea que se porta: en un sistema de recuperacion el fallo grave no es una
//! respuesta incorrecta, es una respuesta correcta con una cita falsa.
//! Comprobar la cita de forma mecanica (el pasaje soporta la afirmacion) es
//! barato, local y determinista; preguntarle a un modelo reintroduce el problema.
//! Lo que no se sostiene se marca en linea, no se oculta.
//!
//! Convenciones del daemon: nombres y documentacion en espanol, sin panics,
//! y con test unitario.

use std::collections::BTreeSet;

/// Solape minimo de tokens para dar una afirmacion por soportada.
pub const SOLAPE_MINIMO: f64 = 0.6;

/// Afirmacion que se quiere verificar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Afirmacion {
    /// Texto de la afirmacion.
    pub texto: String,
    /// Numeros que la afirmacion sostiene (extraidos del texto si se omiten).
    pub numeros: Vec<String>,
}

/// Pasaje de origen contra el que se comprueba la afirmacion.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pasaje {
    /// Ruta o URL del pasaje.
    pub ruta: String,
    /// Texto del pasaje.
    pub texto: String,
}

/// Veredicto mecanico sobre una afirmacion.
#[derive(Clone, Debug, PartialEq)]
pub struct Veredicto {
    /// Si el pasaje sostiene la afirmacion.
    pub soportada: bool,
    /// Fraccion de tokens de la afirmacion presentes en el pasaje.
    pub solape: f64,
    /// Numeros de la afirmacion que no aparecen en el pasaje.
    pub numeros_faltantes: Vec<String>,
    /// Pasaje que mejor sostiene la afirmacion, si alguno.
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

/// Extrae los numeros que aparecen en el texto (enteros y decimales).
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

/// Verifica una afirmacion contra una lista de pasajes.
///
/// El veredicto es determinista: mismo texto, mismo resultado, sin gastar una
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
                if solape > *solape_actual
                    || (solape == *solape_actual && faltantes.len() < faltantes_actual.len())
                {
                    true
                } else {
                    false
                }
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
