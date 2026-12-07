//! Deterministic divergence between the results of several objectives, calculated WITHOUT LLM.
//!
//! ORIGEN (puerto directo): kennykankush/constant, fichero src/ask.rs, tipo DivergenceReport.
//! Upstream license: MIT (LICENSE file in the root of the repo).
//! Modulo destino declarado: rust-core/src/delegate.rs (motor de delegacion).
//!
//! The idea carried: the divergence between two "minds" that attack the same
//! objetivo se mide comparando ARTEFACTOS (respuestas, referencias, ficheros
//! headdresses, patches and the result of the objective verification) and not
//! asking a model. If the calculation is done by a model it is an opinion;
//! If they do, the execution and comparison of artifacts is a measurement.
//!
//! Daemon conventions: names and documentation in Spanish, without panics,
//! y el tipo publico va acompanado de test unitario.

use std::collections::{BTreeMap, BTreeSet};

/// Objective verification executed on the work of an objective.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificacionObjetivo {
    /// Si la verificacion paso.
    pub pasa: bool,
    /// Comando de verificacion que se ejecuto, si lo hubo.
    pub comando: Option<String>,
}

/// Result of a target (a subagent) within a fan-out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResultadoObjetivo {
    /// Nombre del objetivo.
    pub objetivo: String,
    /// If the objective finished without error.
    pub ok: bool,
    /// Respuesta final del objetivo.
    pub respuesta: Option<String>,
    /// References (files or URLs) that the target cites.
    pub referencias: Vec<String>,
    /// Files that the target touched.
    pub ficheros_tocados: Vec<String>,
    /// Patch produced by the target, if any.
    pub parche: Option<String>,
    /// Verificacion objetiva del trabajo.
    pub verificacion: Option<VerificacionObjetivo>,
}

/// Deterministic summary of the divergence between the objectives of a fan-out.
///
/// It is the piece that is wired into the delegation engine: the consensus gate
/// It needs a number, not a discussion between models.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InformeDivergencia {
    /// Objetivos que terminaron bien.
    pub objetivos_ok: usize,
    /// Objetivos que fallaron.
    pub objetivos_fallidos: usize,
    /// If all responding targets gave the same answer.
    pub respuestas_identicas: bool,
    /// References cited by all objectives.
    pub referencias_compartidas: Vec<String>,
    /// Referencias quesolo cita un objetivo.
    pub referencias_unicas_por_objetivo: BTreeMap<String, Vec<String>>,
    /// Files touched by each target.
    pub ficheros_tocados_por_objetivo: BTreeMap<String, Vec<String>>,
    /// Objetivos que produjeron parche.
    pub parches_por_objetivo: Vec<String>,
    /// If the patches produced are different from each other.
    pub parches_difieren: bool,
    /// Objetivos cuya verificacion paso.
    pub verificacion_pasa_por: Vec<String>,
    /// Objetivos cuya verificacion fallo.
    pub verificacion_falla_por: Vec<String>,
    /// If the verification differs between objectives.
    pub verificacion_difiere: bool,
    /// Resumen legible y determinista (sin modelo).
    pub resumen: String,
}

impl InformeDivergencia {
    /// Calculate the report by comparing the results. Does not use any model:
    /// It only compares the artifacts left by each objective.
    pub fn calcula(resultados: &[ResultadoObjetivo]) -> Self {
        let objetivos_ok = resultados.iter().filter(|r| r.ok).count();
        let objetivos_fallidos = resultados.len() - objetivos_ok;

        let respuestas: Vec<&String> = resultados
            .iter()
            .filter(|r| r.ok)
            .filter_map(|r| r.respuesta.as_ref())
            .collect();
        let respuestas_identicas = respuestas
            .first()
            .map(|primero| respuestas.iter().all(|r| *r == *primero))
            .unwrap_or(true);

        let conjuntos: Vec<BTreeSet<&String>> = resultados
            .iter()
            .map(|r| r.referencias.iter().collect())
            .collect();
        let compartidas: BTreeSet<String> = conjuntos
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if i == 0 {
                    c.iter().map(|s| (*s).clone()).collect()
                } else {
                    c.iter()
                        .filter(|s| conjuntos[0].contains(*s))
                        .map(|s| (*s).clone())
                        .collect()
                }
            })
            .next()
            .unwrap_or_default();
        let compartidas: BTreeSet<String> = compartidas
            .into_iter()
            .filter(|s| conjuntos.iter().all(|c| c.contains(s)))
            .collect();

        let mut referencias_unicas_por_objetivo: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut ficheros_tocados_por_objetivo: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for resultado in resultados {
            let mut unicas: Vec<String> = resultado
                .referencias
                .iter()
                .filter(|r| !compartidas.contains(*r))
                .cloned()
                .collect();
            unicas.sort();
            unicas.dedup();
            referencias_unicas_por_objetivo.insert(resultado.objetivo.clone(), unicas);

            let mut ficheros = resultado.ficheros_tocados.clone();
            ficheros.sort();
            ficheros.dedup();
            ficheros_tocados_por_objetivo.insert(resultado.objetivo.clone(), ficheros);
        }

        let mut parches_por_objetivo: Vec<String> = Vec::new();
        let mut parches_distintos: BTreeSet<&String> = BTreeSet::new();
        for resultado in resultados {
            if let Some(parche) = resultado.parche.as_ref() {
                parches_por_objetivo.push(resultado.objetivo.clone());
                parches_distintos.insert(parche);
            }
        }
        let parches_difieren = parches_distintos.len() > 1;

        let mut verificacion_pasa_por: Vec<String> = Vec::new();
        let mut verificacion_falla_por: Vec<String> = Vec::new();
        for resultado in resultados {
            if let Some(verificacion) = resultado.verificacion.as_ref() {
                if verificacion.pasa {
                    verificacion_pasa_por.push(resultado.objetivo.clone());
                } else {
                    verificacion_falla_por.push(resultado.objetivo.clone());
                }
            }
        }
        let verificacion_difiere =
            !verificacion_pasa_por.is_empty() && !verificacion_falla_por.is_empty();

        let resumen = format!(
            "ok={}/{} respuestas_identicas={} parches_difieren={} verificacion_difiere={}",
            objetivos_ok,
            resultados.len(),
            respuestas_identicas,
            parches_difieren,
            verificacion_difiere
        );

        InformeDivergencia {
            objetivos_ok,
            objetivos_fallidos,
            respuestas_identicas,
            referencias_compartidas: compartidas.into_iter().collect(),
            referencias_unicas_por_objetivo,
            ficheros_tocados_por_objetivo,
            parches_por_objetivo,
            parches_difieren,
            verificacion_pasa_por,
            verificacion_falla_por,
            verificacion_difiere,
            resumen,
        }
    }

    /// If the objectives can be considered in agreement: same result,
    /// mismos parches y verificacion sin discrepancias.
    pub fn hay_consenso(&self) -> bool {
        self.respuestas_identicas
            && !self.parches_difieren
            && !self.verificacion_difiere
            && self.objetivos_fallidos == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn objetivo(nombre: &str) -> ResultadoObjetivo {
        ResultadoObjetivo {
            objetivo: nombre.to_string(),
            ok: true,
            respuesta: Some("misma respuesta".to_string()),
            referencias: vec!["src/lib.rs".to_string()],
            ficheros_tocados: vec!["src/lib.rs".to_string()],
            parche: Some("parche-1".to_string()),
            verificacion: Some(VerificacionObjetivo {
                pasa: true,
                comando: Some("cargo test --offline".to_string()),
            }),
        }
    }

    #[test]
    fn dos_objetivos_identicos_no_divergen() {
        let informe = InformeDivergencia::calcula(&[objetivo("uno"), objetivo("dos")]);
        assert_eq!(informe.objetivos_ok, 2);
        assert_eq!(informe.objetivos_fallidos, 0);
        assert!(informe.respuestas_identicas);
        assert!(!informe.parches_difieren);
        assert!(!informe.verificacion_difiere);
        assert!(informe.hay_consenso());
    }

    #[test]
    fn respuestas_distintas_se_miden() {
        let mut segundo = objetivo("dos");
        segundo.respuesta = Some("otra respuesta".to_string());
        let informe = InformeDivergencia::calcula(&[objetivo("uno"), segundo]);
        assert!(!informe.respuestas_identicas);
        assert!(!informe.hay_consenso());
    }

    #[test]
    fn referencias_compartidas_y_unicas() {
        let mut segundo = objetivo("dos");
        segundo.referencias = vec!["src/lib.rs".to_string(), "docs/otro.md".to_string()];
        // El tercero NO cita src/lib.rs: solo lo comparten el primero y el segundo.
        let mut tercero = objetivo("tres");
        tercero.referencias = vec!["docs/otro.md".to_string()];
        let informe = InformeDivergencia::calcula(&[objetivo("uno"), segundo, tercero]);
        // No reference is cited by the THREE: the shared one is the intersection.
        assert!(informe.referencias_compartidas.is_empty());
        assert_eq!(
            informe.referencias_unicas_por_objetivo.get("uno"),
            Some(&vec!["src/lib.rs".to_string()])
        );
        assert_eq!(
            informe.referencias_unicas_por_objetivo.get("dos"),
            Some(&vec!["docs/otro.md".to_string(), "src/lib.rs".to_string()])
        );
        assert_eq!(
            informe.referencias_unicas_por_objetivo.get("tres"),
            Some(&vec!["docs/otro.md".to_string()])
        );
    }

    #[test]
    fn la_verificacion_que_discrepa_se_marca() {
        let mut segundo = objetivo("dos");
        segundo.verificacion = Some(VerificacionObjetivo {
            pasa: false,
            comando: Some("cargo test --offline".to_string()),
        });
        let informe = InformeDivergencia::calcula(&[objetivo("uno"), segundo]);
        assert!(informe.verificacion_difiere);
        assert_eq!(informe.verificacion_pasa_por, vec!["uno".to_string()]);
        assert_eq!(informe.verificacion_falla_por, vec!["dos".to_string()]);
        assert!(!informe.hay_consenso());
    }

    #[test]
    fn un_objetivo_fallido_cuenta_como_fallo() {
        let mut fallido = objetivo("tres");
        fallido.ok = false;
        let informe = InformeDivergencia::calcula(&[objetivo("uno"), fallido]);
        assert_eq!(informe.objetivos_ok, 1);
        assert_eq!(informe.objetivos_fallidos, 1);
        assert!(!informe.hay_consenso());
    }
}
