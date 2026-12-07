//! megalint: the linter of the workflows of MegaDaemon.
//!
//! It is the Truss engine (41 rules in Rust: script injection, concurrency,
//! needs, timeouts, expressions, runner labels, deprecated commands...) PLUS
//! the semantics of the repository, which the gates crate already implements:
//! a needs that does not resolve (every run dies at startup with zero jobs),
//! a workflow without on:, a job without runs-on.

use megadaemon_gates::yaml as gate_yaml;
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
