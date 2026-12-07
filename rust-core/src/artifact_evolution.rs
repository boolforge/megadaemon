// ! Evolution of an artifact: each version remains with its author, its note and its
// ! measured score, and **no one accepts a version without evidence**.
//!
// ! REAL PROBLEM: The daemon's self-improvement engine proposes changes to
// ! skills, prompts and rules. The classic failure is not that it proposes wrong: it is that
// ! **I can't say which of his proposals was better**. No history of
// ! versions with their score, each improvement is a bet and the engine does not
// ! learn: repeat the same mistake because no one saves the result.
//!
//! LA IDEA QUE SE TRASPLANTA (de `cayleb-james2008/ergon`,
//! `src/self_improve.rs` y `src/quality_bar.rs`):
//!
// ! 1. Each change to an artifact is a **version** with number, author, note,
// !    content and **replay score** (replay score).
// ! 2. Versions have **status**: active, passed, rejected or
// !    reversed. By adding a new version, the previous one is surpassed.
// ! 3. The **quality bar** is for **family of tasks**: what is learned
// !    with one family it is not spent with another.
// ! 4. A version is only accepted if its score **exceeds the bar**; without
// !    executions there is no bar, and without a bar there is no acceptance.
// ! 5. The **line** of versions is reproducible: you can repeat the
// !    entire evolution in the same order.
//!
// ! WHAT IS TRANSPLANT AND WHAT IS NOT
//!
//! - Se trasplantan los **tipos** (`ArtifactVersionEntry`, `ArtifactEvolution`,
//!   `QualityBar`, `QualityRunRecord`, `task_family_key`) con los nombres
//!   en espanol.
// ! - JSONL storage and enhancement queue are NOT transplanted: in the
//!   daemon eso vive en `agent_mejora.rs` y `recordings.rs`.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: cayleb-james2008/ergon `src/self_improve.rs` (`ArtifactVersionEntry`,
//! `ArtifactEvolution`) + `src/quality_bar.rs` (`QualityBar`,
//! `QualityRunRecord`, `task_family_key`) — MIT — 2026-12-04.

// / Status of a version of an artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EstadoVersion {
    // / It is the version that is used now.
    #[default]
    Activa,
    // / It has been replaced by a later one.
    Superada,
    /// Se midio y no mejoro.
    Rechazada,
    // / He turned back.
    Revertida,
}

// / A version of an artifact.
#[derive(Debug, Clone, PartialEq)]
pub struct VersionArtefacto {
    // / Version number, increasing from 1.
    pub version: u32,
    // / Version content.
    pub contenido: String,
    // / Parameters that the version declares.
    pub params: Vec<String>,
    // / Creation moment (milliseconds).
    pub creado_ms: u64,
    // / Who proposed it.
    pub autor: String,
    // / Because it was proposed.
    pub nota: String,
    // / Score measured by repeating it.
    pub puntuacion_replay: f64,
    // / Version status.
    pub estado: EstadoVersion,
}

// / The complete evolution of an artifact.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EvolucionArtefacto {
    // / Artifact identifier.
    pub id: String,
    // / Artifact class (skill, prompt, rule...).
    pub clase: String,
    // / Version that is active.
    pub version_activa: u32,
    // / Latest version that was considered stable.
    pub version_estable_anterior: Option<u32>,
    // / Starting score (the baseline).
    pub puntuacion_base: f64,
    // / All versions, in order.
    pub versiones: Vec<VersionArtefacto>,
}

impl EvolucionArtefacto {
    // / Empty evolution of an artifact.
    pub fn nueva(id: &str, clase: &str) -> Self {
        Self {
            id: id.to_string(),
            clase: clase.to_string(),
            version_activa: 0,
            version_estable_anterior: None,
            puntuacion_base: 0.0,
            versiones: Vec::new(),
        }
    }

    // / Register a new version and leave it active.
    ///
    // / The previous version is surpassed, not erased: history is what
    // / allows the evolution to be repeated.
    pub fn registrar_version(
        &mut self,
        contenido: &str,
        params: Vec<String>,
        autor: &str,
        nota: &str,
        creado_ms: u64,
        puntuacion_replay: f64,
    ) -> u32 {
        let version = self.versiones.len() as u32 + 1;
        if self.version_activa != 0 {
            self.version_estable_anterior = Some(self.version_activa);
            if let Some(prev) = self
                .versiones
                .iter_mut()
                .find(|v| v.version == self.version_activa)
            {
                prev.estado = EstadoVersion::Superada;
            }
        }
        self.versiones.push(VersionArtefacto {
            version,
            contenido: contenido.to_string(),
            params,
            creado_ms,
            autor: autor.to_string(),
            nota: nota.to_string(),
            puntuacion_replay,
            estado: EstadoVersion::Activa,
        });
        self.version_activa = version;
        version
    }

    // / A specific version.
    pub fn version(&self, numero: u32) -> Option<&VersionArtefacto> {
        self.versiones.iter().find(|v| v.version == numero)
    }

    // / The line of versions, in order: is what is repeated to check.
    pub fn linea(&self) -> Vec<u32> {
        self.versiones.iter().map(|v| v.version).collect()
    }

    // / The version with the best score; If they tie, the most recent.
    pub fn mejor_version(&self) -> Option<u32> {
        self.versiones
            .iter()
            .max_by(|a, b| {
                a.puntuacion_replay
                    .partial_cmp(&b.puntuacion_replay)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.version.cmp(&b.version))
            })
            .map(|v| v.version)
    }
}

// / A quality measurement of a proposal.
#[derive(Debug, Clone, PartialEq)]
pub struct EjecucionCalidad {
    /// Identificador de la ejecucion.
    pub id: String,
    /// Puntuacion obtenida.
    pub puntuacion: f64,
    // / Time of measurement (milliseconds).
    pub ts_ms: u64,
    // / Legible summary of the measurement.
    pub resumen: String,
}

// / Status of a quality bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EstadoBarra {
    // / Nothing is accepted yet: it continues to improve.
    #[default]
    Mejorando,
    // / There is an accepted execution.
    Aceptada,
}

// / The quality bar of a family of tasks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BarraCalidad {
    // / Family of tasks to which it applies.
    pub familia: String,
    // / Legible label.
    pub etiqueta: String,
    // / Criteria that are measured.
    pub criterios: Vec<String>,
    // / Measurements made.
    pub ejecuciones: Vec<EjecucionCalidad>,
    // / Identifier of the accepted execution.
    pub aceptada: Option<String>,
}

impl BarraCalidad {
    // / Empty bar of a family.
    pub fn nueva(familia: &str, etiqueta: &str, criterios: Vec<String>) -> Self {
        Self {
            familia: familia.to_string(),
            etiqueta: etiqueta.to_string(),
            criterios,
            ejecuciones: Vec::new(),
            aceptada: None,
        }
    }

    // / Records a measurement and returns if it is the best so far.
    pub fn registrar(&mut self, ejecucion: EjecucionCalidad) -> bool {
        let mejor = self
            .ejecuciones
            .iter()
            .map(|e| e.puntuacion)
            .fold(f64::NEG_INFINITY, f64::max);
        self.ejecuciones.push(ejecucion);
        self.ejecuciones
            .iter()
            .map(|e| e.puntuacion)
            .fold(f64::NEG_INFINITY, f64::max)
            > mejor
    }

    // / The best measured score, if there is any.
    pub fn mejor_puntuacion(&self) -> Option<f64> {
        self.ejecuciones
            .iter()
            .map(|e| e.puntuacion)
            .fold(None, |acc: Option<f64>, p| {
                Some(acc.map_or(p, |a| a.max(p)))
            })
    }

    // / If a score reaches the bar.
    ///
    // / Without measurements there is no bar: no one can say that they have overcome something
    // / that was never measured.
    pub fn cumple_barra(&self, puntuacion: f64) -> bool {
        match self.mejor_puntuacion() {
            Some(mejor) => puntuacion >= mejor,
            None => false,
        }
    }

    // / Bar status.
    pub fn estado(&self) -> EstadoBarra {
        if self.aceptada.is_some() {
            EstadoBarra::Aceptada
        } else {
            EstadoBarra::Mejorando
        }
    }
}

// / Family key of a task.
///
// / What is learned with one family is not spent with another: the family
// / deduces from the task, not from the person who asks for it.
pub fn clave_familia(tarea: &str) -> String {
    let cruda = tarea.trim().to_lowercase();
    let palabras: Vec<&str> = cruda
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    if palabras.is_empty() {
        return "general".to_string();
    }
    let relleno: [&str; 12] = [
        "el", "la", "los", "las", "un", "una", "de", "del", "en", "con", "por", "para",
    ];
    let utiles: Vec<&str> = palabras
        .into_iter()
        .filter(|p| !relleno.contains(p))
        .collect();
    if utiles.is_empty() {
        "general".to_string()
    } else {
        utiles.join("-")
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    fn version(contenido: &str, puntuacion: f64) -> VersionArtefacto {
        VersionArtefacto {
            version: 0,
            contenido: contenido.to_string(),
            params: Vec::new(),
            creado_ms: 0,
            autor: "motor".to_string(),
            nota: String::new(),
            puntuacion_replay: puntuacion,
            estado: EstadoVersion::Activa,
        }
    }

    // / The new version surpasses the previous one, not deleted.
    # [test]
    fn la_version_nueva_supersede_a_la_anterior() {
        let mut e = EvolucionArtefacto::nueva("skill-x", "skill");
        let v1 = e.registrar_version("uno", vec![], "motor", "primera", 0, 0.5);
        let v2 = e.registrar_version("dos", vec![], "motor", "segunda", 1, 0.9);
        assert_eq!(v1, 1);
        assert_eq!(v2, 2);
        assert_eq!(e.version_activa, 2);
        assert_eq!(
            e.version(1).map(|v| v.estado),
            Some(EstadoVersion::Superada)
        );
        assert_eq!(e.version(2).map(|v| v.estado), Some(EstadoVersion::Activa));
        assert_eq!(e.version_estable_anterior, Some(1));
    }

    // / The line of versions is what is repeated: evolution is
    /// reproducible.
    # [test]
    fn la_linea_de_versiones_permite_repetir_la_evolucion() {
        let mut e = EvolucionArtefacto::nueva("skill-x", "skill");
        e.registrar_version("uno", vec![], "motor", "", 0, 0.5);
        e.registrar_version("dos", vec![], "motor", "", 1, 0.9);
        e.registrar_version("tres", vec![], "motor", "", 2, 0.7);
        assert_eq!(e.linea(), vec![1, 2, 3]);
    }

    // / The best version is the one with the highest score.
    # [test]
    fn la_mejor_version_es_la_de_mayor_puntuacion() {
        let mut e = EvolucionArtefacto::nueva("skill-x", "skill");
        e.registrar_version("uno", vec![], "motor", "", 0, 0.4);
        e.registrar_version("dos", vec![], "motor", "", 1, 0.9);
        e.registrar_version("tres", vec![], "motor", "", 2, 0.7);
        assert_eq!(e.mejor_version(), Some(2));
    }

    // / Without measurements there is no bar: you cannot overcome what was never measured.
    # [test]
    fn sin_ejecuciones_no_se_declara_la_barra_cumplida() {
        let b = BarraCalidad::nueva("correccion", "correcciones", vec!["pasa el test".into()]);
        assert!(!b.cumple_barra(1.0));
        assert_eq!(b.estado(), EstadoBarra::Mejorando);
    }

    // / The bar is only met with a score equal to or better than the best
    // / extent.
    # [test]
    fn la_barra_solo_se_cumple_con_la_mejor_puntuacion() {
        let mut b = BarraCalidad::nueva("correccion", "correcciones", vec!["pasa el test".into()]);
        b.registrar(EjecucionCalidad {
            id: "r1".into(),
            puntuacion: 0.7,
            ts_ms: 0,
            resumen: "pasa 7 de 10".into(),
        });
        assert!(!b.cumple_barra(0.6), "por debajo de la barra no se acepta");
        assert!(b.cumple_barra(0.7), "igual a la barra se acepta");
        assert!(b.cumple_barra(0.8), "por encima de la barra se acepta");
    }

    // / Register leaves a record of the best execution.
    # [test]
    fn registrar_avisa_cuando_hay_mejoria() {
        let mut b = BarraCalidad::nueva("correccion", "correcciones", vec![]);
        let primera = b.registrar(EjecucionCalidad {
            id: "r1".into(),
            puntuacion: 0.5,
            ts_ms: 0,
            resumen: String::new(),
        });
        let segunda = b.registrar(EjecucionCalidad {
            id: "r2".into(),
            puntuacion: 0.5,
            ts_ms: 1,
            resumen: String::new(),
        });
        let tercera = b.registrar(EjecucionCalidad {
            id: "r3".into(),
            puntuacion: 0.9,
            ts_ms: 2,
            resumen: String::new(),
        });
        assert!(primera, "la primera es mejor por definicion");
        assert!(!segunda, "igual no es mejor");
        assert!(tercera, "subir la puntuacion es mejor");
        assert_eq!(b.mejor_puntuacion(), Some(0.9));
    }

    // / Task families are not mixed.
    # [test]
    fn las_familias_de_tarea_no_se_mezclan() {
        assert_eq!(
            clave_familia("Arreglar el test del modulo de permisos"),
            "arreglar-test-modulo-permisos"
        );
        assert_eq!(clave_familia("  ARREGLAR   el test  "), "arreglar-test");
        assert_ne!(
            clave_familia("arreglar el test"),
            clave_familia("escribir el informe")
        );
        assert_eq!(clave_familia("   "), "general");
    }

    // / A version with a rejected status can be marked and remains in history.
    # [test]
    fn una_version_rechazada_queda_en_la_historia() {
        let mut e = EvolucionArtefacto::nueva("skill-x", "skill");
        e.registrar_version("uno", vec![], "motor", "", 0, 0.5);
        let mut v = version("dos", 0.1);
        v.version = 2;
        v.estado = EstadoVersion::Rechazada;
        e.versiones.push(v);
        assert_eq!(e.versiones.len(), 2);
        assert_eq!(
            e.version(2).map(|v| v.estado),
            Some(EstadoVersion::Rechazada)
        );
    }
}
