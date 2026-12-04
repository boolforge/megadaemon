//! Evolucion de un artefacto: cada version queda con su autor, su nota y su
//! puntuacion medida, y **nadie da por buena una version sin evidencia**.
//!
//! PROBLEMA REAL: el motor de auto-mejora del daemon propone cambios en
//! skills, prompts y reglas. El fallo clasico no es que proponga mal: es que
//! **no sepa decir cual de sus propuestas era mejor**. Sin historial de
//! versiones con su puntuacion, cada mejora es una apuesta y el motor no
//! aprende: repite el mismo error porque nadie guarda el resultado.
//!
//! LA IDEA QUE SE TRASPLANTA (de `cayleb-james2008/ergon`,
//! `src/self_improve.rs` y `src/quality_bar.rs`):
//!
//! 1. Cada cambio de un artefacto es una **version** con numero, autor, nota,
//!    contenido y **puntuacion de repeticion** (replay score).
//! 2. Las versiones tienen **estado**: activa, superada, rechazada o
//!    revertida. Al meter una version nueva, la anterior queda superada.
//! 3. La **barra de calidad** es por **familia de tareas**: lo que se aprende
//!    con una familia no se gasta con otra.
//! 4. Una version solo se acepta si su puntuacion **supera la barra**; sin
//!    ejecuciones no hay barra, y sin barra no hay aceptacion.
//! 5. La **linea** de versiones es reproducible: se puede repetir la
//!    evolucion entera en el mismo orden.
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplantan los **tipos** (`ArtifactVersionEntry`, `ArtifactEvolution`,
//!   `QualityBar`, `QualityRunRecord`, `task_family_key`) con los nombres
//!   en espanol.
//! - NO se trasplanta el almacenamiento en JSONL ni la cola de mejora: en el
//!   daemon eso vive en `agent_mejora.rs` y `recordings.rs`.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: cayleb-james2008/ergon `src/self_improve.rs` (`ArtifactVersionEntry`,
//! `ArtifactEvolution`) + `src/quality_bar.rs` (`QualityBar`,
//! `QualityRunRecord`, `task_family_key`) — MIT — 2026-12-04.

/// Estado de una version de un artefacto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EstadoVersion {
    /// Es la version que se usa ahora.
    #[default]
    Activa,
    /// Ha sido sustituida por otra posterior.
    Superada,
    /// Se midio y no mejoro.
    Rechazada,
    /// Se volvio atras.
    Revertida,
}

/// Una version de un artefacto.
#[derive(Debug, Clone, PartialEq)]
pub struct VersionArtefacto {
    /// Numero de version, creciente desde 1.
    pub version: u32,
    /// Contenido de la version.
    pub contenido: String,
    /// Parametros que la version declara.
    pub params: Vec<String>,
    /// Momento de creacion (milisegundos).
    pub creado_ms: u64,
    /// Quien la propuso.
    pub autor: String,
    /// Por que se propuso.
    pub nota: String,
    /// Puntuacion medida al repetirla.
    pub puntuacion_replay: f64,
    /// Estado de la version.
    pub estado: EstadoVersion,
}

/// La evolucion completa de un artefacto.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EvolucionArtefacto {
    /// Identificador del artefacto.
    pub id: String,
    /// Clase de artefacto (skill, prompt, regla...).
    pub clase: String,
    /// Version que esta activa.
    pub version_activa: u32,
    /// Ultima version que se considero estable.
    pub version_estable_anterior: Option<u32>,
    /// Puntuacion de partida (la linea base).
    pub puntuacion_base: f64,
    /// Todas las versiones, en orden.
    pub versiones: Vec<VersionArtefacto>,
}

impl EvolucionArtefacto {
    /// Evolucion vacia de un artefacto.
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

    /// Registra una version nueva y la deja activa.
    ///
    /// La version anterior queda superada, no borrada: la historia es lo que
    /// permite repetir la evolucion.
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

    /// Una version concreta.
    pub fn version(&self, numero: u32) -> Option<&VersionArtefacto> {
        self.versiones.iter().find(|v| v.version == numero)
    }

    /// La linea de versiones, en orden: es lo que se repite para comprobar.
    pub fn linea(&self) -> Vec<u32> {
        self.versiones.iter().map(|v| v.version).collect()
    }

    /// La version con mejor puntuacion; si empatan, la mas reciente.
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

/// Una medicion de calidad de una propuesta.
#[derive(Debug, Clone, PartialEq)]
pub struct EjecucionCalidad {
    /// Identificador de la ejecucion.
    pub id: String,
    /// Puntuacion obtenida.
    pub puntuacion: f64,
    /// Momento de la medicion (milisegundos).
    pub ts_ms: u64,
    /// Resumen legible de la medicion.
    pub resumen: String,
}

/// Estado de una barra de calidad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EstadoBarra {
    /// Todavia no hay nada aceptado: se sigue mejorando.
    #[default]
    Mejorando,
    /// Hay una ejecucion aceptada.
    Aceptada,
}

/// La barra de calidad de una familia de tareas.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BarraCalidad {
    /// Familia de tareas a la que aplica.
    pub familia: String,
    /// Etiqueta legible.
    pub etiqueta: String,
    /// Criterios que se miden.
    pub criterios: Vec<String>,
    /// Mediciones hechas.
    pub ejecuciones: Vec<EjecucionCalidad>,
    /// Identificador de la ejecucion aceptada.
    pub aceptada: Option<String>,
}

impl BarraCalidad {
    /// Barra vacia de una familia.
    pub fn nueva(familia: &str, etiqueta: &str, criterios: Vec<String>) -> Self {
        Self {
            familia: familia.to_string(),
            etiqueta: etiqueta.to_string(),
            criterios,
            ejecuciones: Vec::new(),
            aceptada: None,
        }
    }

    /// Registra una medicion y devuelve si es la mejor hasta ahora.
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

    /// La mejor puntuacion medida, si hay alguna.
    pub fn mejor_puntuacion(&self) -> Option<f64> {
        self.ejecuciones
            .iter()
            .map(|e| e.puntuacion)
            .fold(None, |acc: Option<f64>, p| {
                Some(acc.map_or(p, |a| a.max(p)))
            })
    }

    /// Si una puntuacion llega a la barra.
    ///
    /// Sin mediciones no hay barra: nadie puede decir que ha superado algo
    /// que nunca se midio.
    pub fn cumple_barra(&self, puntuacion: f64) -> bool {
        match self.mejor_puntuacion() {
            Some(mejor) => puntuacion >= mejor,
            None => false,
        }
    }

    /// Estado de la barra.
    pub fn estado(&self) -> EstadoBarra {
        if self.aceptada.is_some() {
            EstadoBarra::Aceptada
        } else {
            EstadoBarra::Mejorando
        }
    }
}

/// Clave de familia de una tarea.
///
/// Lo que se aprende con una familia no se gasta con otra: la familia se
/// deduce de la tarea, no de quien la pide.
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

#[cfg(test)]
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

    /// La version nueva deja superada la anterior, no borrada.
    #[test]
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

    /// La linea de versiones es lo que se repite: la evolucion es
    /// reproducible.
    #[test]
    fn la_linea_de_versiones_permite_repetir_la_evolucion() {
        let mut e = EvolucionArtefacto::nueva("skill-x", "skill");
        e.registrar_version("uno", vec![], "motor", "", 0, 0.5);
        e.registrar_version("dos", vec![], "motor", "", 1, 0.9);
        e.registrar_version("tres", vec![], "motor", "", 2, 0.7);
        assert_eq!(e.linea(), vec![1, 2, 3]);
    }

    /// La mejor version es la de mayor puntuacion.
    #[test]
    fn la_mejor_version_es_la_de_mayor_puntuacion() {
        let mut e = EvolucionArtefacto::nueva("skill-x", "skill");
        e.registrar_version("uno", vec![], "motor", "", 0, 0.4);
        e.registrar_version("dos", vec![], "motor", "", 1, 0.9);
        e.registrar_version("tres", vec![], "motor", "", 2, 0.7);
        assert_eq!(e.mejor_version(), Some(2));
    }

    /// Sin mediciones no hay barra: no se puede superar lo que nunca se midio.
    #[test]
    fn sin_ejecuciones_no_se_declara_la_barra_cumplida() {
        let b = BarraCalidad::nueva("correccion", "correcciones", vec!["pasa el test".into()]);
        assert!(!b.cumple_barra(1.0));
        assert_eq!(b.estado(), EstadoBarra::Mejorando);
    }

    /// La barra solo se cumple con puntuacion igual o mejor que la mejor
    /// medida.
    #[test]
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

    /// Registrar deja constancia de la mejor ejecucion.
    #[test]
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

    /// Las familias de tarea no se mezclan.
    #[test]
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

    /// Una version con estado rejected se puede marcar y queda en la historia.
    #[test]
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
