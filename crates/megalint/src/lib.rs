//! megalint: the linter of the workflows of MegaDaemon.
//!
//! It is the Truss engine (41 rules in Rust: script injection, concurrency,
//! needs, timeouts, expressions, runner labels, deprecated commands...) PLUS
//! the semantics of the repository, which the gates crate already implements:
//! a needs that does not resolve (every run dies at startup with zero jobs),
//! a workflow without on:, a job without runs-on.

use megadaemon_gates::yaml as gate_yaml;
use std::fs;
use std::path::{Path, PathBuf};
use truss_core::{Severity, TrussEngine};

/// One finding of megalint.
#[derive(Debug, Clone)]
pub struct Hallazgo {
    /// The file.
    pub fichero: String,
    /// The line (1-based) when it is known.
    pub linea: usize,
    /// The rule that produced it.
    pub regla: String,
    /// The severity: "error", "warning" or "info".
    pub severidad: String,
    /// The message.
    pub mensaje: String,
}

/// Lints one workflow: the engine first, the semantics of the repository after.
pub fn lintar(fichero: &str, texto: &str) -> Vec<Hallazgo> {
    let mut salida = Vec::new();
    let mut motor = TrussEngine::new();
    let resultado = motor.analyze(texto);
    for d in &resultado.diagnostics {
        let linea = texto[..d.span.start.min(texto.len())].lines().count();
        salida.push(Hallazgo {
            fichero: fichero.to_string(),
            linea,
            regla: if d.rule_id.is_empty() {
                "truss".to_string()
            } else {
                d.rule_id.clone()
            },
            severidad: match d.severity {
                Severity::Error => "error".to_string(),
                Severity::Warning => "warning".to_string(),
                Severity::Info => "info".to_string(),
            },
            mensaje: d.message.clone(),
        });
    }
    for (linea, mensaje) in gate_yaml::semantica(texto) {
        salida.push(Hallazgo {
            fichero: fichero.to_string(),
            linea,
            regla: "megalint/semantics".to_string(),
            severidad: "error".to_string(),
            mensaje,
        });
    }
    salida
}

/// Whether any finding is an error.
pub fn tiene_errores(hallazgos: &[Hallazgo]) -> bool {
    hallazgos.iter().any(|h| h.severidad == "error")
}

/// The workflows to lint: the arguments, with the DIRECTORIES expanded.
///
/// MEASURED (2026-12-07): the CI runs `md-megalint .github/workflows/` and
/// the daemon runs it the same way.  Before this, a directory was read as if
/// it were a file: the read failed, the error went to the log and the
/// linter finished with "0 finding(s), 0 error(s)" and exit code 0.  A gate
/// that ALWAYS passes is a broken gate.  Now a directory brings its `.yml`
/// and `.yaml` files, sorted, so the report is stable.
pub fn rutas(args: &[String]) -> Vec<PathBuf> {
    let mut salida: Vec<PathBuf> = Vec::new();
    for arg in args {
        let ruta = PathBuf::from(arg);
        if ruta.is_dir() {
            salida.extend(ficheros_de(&ruta));
        } else {
            salida.push(ruta);
        }
    }
    salida
}

/// The workflows of a directory: the `.yml` and the `.yaml` files, sorted.
fn ficheros_de(dir: &Path) -> Vec<PathBuf> {
    let mut dentro: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(entradas) => entradas
            .flatten()
            .map(|e| e.path())
            .filter(|f| es_workflow(f))
            .collect(),
        Err(_) => Vec::new(),
    };
    dentro.sort();
    dentro
}

/// Whether a file is a workflow (by its extension).
fn es_workflow(fichero: &Path) -> bool {
    matches!(
        fichero.extension().and_then(|x| x.to_str()),
        Some("yml") | Some("yaml")
    )
}
