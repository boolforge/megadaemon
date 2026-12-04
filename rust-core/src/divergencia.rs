//! Divergencia determinista entre los resultados de varios objetivos, calculada SIN LLM.
//!
//! ORIGEN (puerto directo): kennykankush/constant, fichero src/ask.rs, tipo DivergenceReport.
//! Licencia del upstream: MIT (fichero LICENSE en la raiz del repo).
//! Modulo destino declarado: rust-core/src/delegate.rs (motor de delegacion).
//!
//! La idea que se porta: la divergencia entre dos "mentes" que atacan el mismo
//! objetivo se mide comparando ARTEFACTOS (respuestas, referencias, ficheros
//! tocados, parches y el resultado de la verificacion objetiva) y no
//! preguntando a un modelo. Si el calculo lo hace un modelo es una opinion;
//! si lo hacen la ejecucion y la comparacion de artefactos es una medicion.
//!
//! Convenciones del daemon: nombres y documentacion en espanol, sin panics,
//! y el tipo publico va acompanado de test unitario.

use std::collections::{BTreeMap, BTreeSet};

/// Verificacion objetiva ejecutada sobre el trabajo de un objetivo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificacionObjetivo {
    /// Si la verificacion paso.
    pub pasa: bool,
    /// Comando de verificacion que se ejecuto, si lo hubo.
    pub comando: Option<String>,
}

/// Resultado de un objetivo (un subagente) dentro de una fan-out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResultadoObjetivo {
    /// Nombre del objetivo.
    pub objetivo: String,
    /// Si el objetivo termino sin error.
    pub ok: bool,
    /// Respuesta final del objetivo.
    pub respuesta: Option<String>,
    /// Referencias (ficheros o URLs) que el objetivo cita.
    pub referencias: Vec<String>,
    /// Ficheros que el objetivo toco.
    pub ficheros_tocados: Vec<String>,
    /// Parche producido por el objetivo, si lo hubo.
    pub parche: Option<String>,
    /// Verificacion objetiva del trabajo.
    pub verificacion: Option<VerificacionObjetivo>,
}

/// Resumen determinista de la divergencia entre los objetivos de una fan-out.
///
/// Es la pieza que se cablea en el motor de delegacion: el gate de consenso
/// necesita un numero, no una discusion entre modelos.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InformeDivergencia {
    /// Objetivos que terminaron bien.
    pub objetivos_ok: usize,
    /// Objetivos que fallaron.
    pub objetivos_fallidos: usize,
    /// Si todos los objetivos que respondieron dieron la misma respuesta.
    pub respuestas_identicas: bool,
    /// Referencias citadas por todos los objetivos.
    pub referencias_compartidas: Vec<String>,
    /// Referencias quesolo cita un objetivo.
    pub referencias_unicas_por_objetivo: BTreeMap<String, Vec<String>>,
    /// Ficheros tocados por cada objetivo.
    pub ficheros_tocados_por_objetivo: BTreeMap<String, Vec<String>>,
    /// Objetivos que produjeron parche.
    pub parches_por_objetivo: Vec<String>,
    /// Si los parches producidos son distintos entre si.
    pub parches_difieren: bool,
    /// Objetivos cuya verificacion paso.
    pub verificacion_pasa_por: Vec<String>,
    /// Objetivos cuya verificacion fallo.
    pub verificacion_falla_por: Vec<String>,
    /// Si la verificacion discrepa entre objetivos.
    pub verificacion_difiere: bool,
    /// Resumen legible y determinista (sin modelo).
    pub resumen: String,
}

impl InformeDivergencia {
    /// Calcula el informe comparando los resultados. No usa ningun modelo:
    /// solo compara los artefactos que dejo cada objetivo.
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
            .filter_map(|(i, c)| {
                if i == 0 {
                    Some(c.iter().map(|s| (*s).clone()).collect())
                } else {
                    Some(
                        c.iter()
                            .filter(|s| conjuntos[0].contains(*s))
                            .map(|s| (*s).clone())
                            .collect(),
                    )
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

    /// Si los objetivos se pueden considerar de acuerdo: mismo resultado,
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
        // Ninguna referencia la citan los TRES: la compartida es la interseccion.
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
