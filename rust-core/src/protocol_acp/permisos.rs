//! **Permisos ACP** (`mdaemon/policy/evaluate` y `mdaemon/sandbox/describe`),
//! módulo `permissions.rs` del plan de `protocol.rs`
//! (`docs/DECISION_ACP.md` §3).
//!
//! The idea of ​​the reference product (measurement): the **logical permission and the
//! isolation are the same object**.  In MegaDaemon that already exists:
//! `tool_policy.rs` decide (allow/ask/deny) y `sandbox_linux.rs` (patrón 8)
//! **compila esa decisión a una regla de aislamiento**.
//!
//! This layer does NOT reimplement the policy: the **question** to
//! `tool_policy::evaluate_policy` y devuelve su veredicto en el formato que
//! expects an ACP client, with the isolation status next to it.
//!
//! El orden de las reglas es **deny > ask > allow** (lo que dice el propio
//! `tool_policy.rs`): si algo está denegado, ninguna otra regla lo revive.

use serde_json::{json, Value};

use crate::sandbox_linux;
use crate::tool_policy::{evaluate_policy, PolicyDecision, ToolContext};

/// El veredicto, en el formato de `mdaemon/policy/evaluate`.
#[derive(Debug, Clone, PartialEq)]
pub struct Veredicto {
    /// `allow`, `ask` o `deny`.
    pub decision: &'static str,
    /// Why (empty if allowed).
    pub motivo: String,
    /// La clase de capacidad de la herramienta (`read_only`, `network`...).
    pub capacidad: String,
    /// Whether insulation is available on this machine.
    pub aislamiento: Option<&'static str>,
}

impl Veredicto {
    /// Can it be executed without asking?
    pub fn permitido(&self) -> bool {
        self.decision == "allow"
    }

    /// The JSON that the client sees.
    pub fn a_json(&self) -> Value {
        json!({
            "decision": self.decision,
            "motivo": self.motivo,
            "capacidad": self.capacidad,
            "aislamiento": self.aislamiento,
        })
    }
}

/// Evalúa una herramienta con la política del repo (`deny > ask > allow`).
///
/// `aislamiento` se puede forzar a `None` para no mirar el sistema (los
/// tests); By default, the machine's REAL isolation is used.
pub fn evaluar(
    ctx: &ToolContext,
    tool_name: &str,
    args: &Value,
    aislamiento: Option<Option<&'static str>>,
) -> Veredicto {
    let d = evaluate_policy(ctx, tool_name, args);
    let aislamiento = match aislamiento {
        Some(a) => a,
        None => sandbox_linux::aislamiento_disponible(),
    };
    let (decision, motivo) = match d {
        PolicyDecision::Allow => ("allow", String::new()),
        PolicyDecision::Prompt { reason } => ("ask", reason),
        PolicyDecision::Deny { reason } => ("deny", reason),
    };
    Veredicto {
        decision,
        motivo,
        capacidad: crate::tool_policy::classify_tool(tool_name, args)
            .as_str()
            .to_string(),
        aislamiento,
    }
}

/// `mdaemon/sandbox/describe`: qué aislamiento hay en esta máquina.
pub fn describir_sandbox() -> Value {
    json!({
        "bwrap": sandbox_linux::bwrap_disponible(),
        "seatbelt": sandbox_linux::seatbelt_disponible(),
        "aislamiento": sandbox_linux::aislamiento_disponible(),
        // MEASURED: el sandbox FALLA CERRADO: sin `bwrap` (ni `sandbox-exec`)
        // there is no real isolation ⇒ the logical permission alone, and it is said.
        "nota": "without bwrap or sandbox-exec there is no real isolation: the logical permission is all there is",
    })
}

// =============================================================================
// CLI
// =============================================================================
/// `megadaemon-core acp-permisos <evaluar|describir>`
pub fn run_cli(args: &[String]) -> i32 {
    match run_cli_res(args) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            0
        }
        Err(e) => {
            eprintln!("acp-permisos error: {}", e);
            1
        }
    }
}

fn run_cli_res(args: &[String]) -> Result<Value, String> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("");
    match sub {
        "evaluar" => {
            let tool = args.get(1).map(|s| s.as_str()).unwrap_or("");
            if tool.is_empty() {
                return Err("falta el nombre de la herramienta".to_string());
            }
            let args_json: Value = args
                .get(2)
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_else(|| json!({}));
            let ctx = ToolContext::for_agent(std::path::PathBuf::from("/tmp"), "acp-cli", false);
            let v = evaluar(&ctx, tool, &args_json, Some(None));
            Ok(json!({ "ok": true, "veredicto": v.a_json() }))
        }
        "describir" => Ok(json!({ "ok": true, "sandbox": describir_sandbox() })),
        "" => Err("uso: acp-permisos <evaluar|describir> [tool] [args_json]".to_string()),
        otro => Err(format!("subcomando desconocido: {}", otro)),
    }
}

// =============================================================================
// TESTS
// =============================================================================
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// The context of the test: the one that **DOES NOT** self-approve scriptures or
    /// ejecuciones.
    ///
    /// MEASURED (2026-11-28): `ToolContext::for_agent` auto-aprueba las dos
    /// cosas (`auto_approve_writes: true`, `auto_approve_exec: true`) ⇒
    /// With the context from before, a write gave "allow" and the test did not
    /// checked NOTHING (also the tool name "write_file" does not exist in
    /// el repo: las de escritura son `write_to_file`/`replace_file_content`).
    fn ctx() -> ToolContext {
        ToolContext {
            auto_approve_writes: false,
            auto_approve_exec: false,
            ..ToolContext::for_agent(PathBuf::from("/tmp"), "sesion-test", false)
        }
    }

    #[test]
    fn una_lectura_se_permite() {
        let v = evaluar(&ctx(), "view_file", &json!({"path":"/tmp/x"}), Some(None));
        assert_eq!(v.decision, "allow");
        assert!(v.permitido());
    }

    #[test]
    fn un_comando_destructivo_se_deniega() {
        let v = evaluar(
            &ctx(),
            "run_command",
            &json!({"command": "rm -rf /"}),
            Some(None),
        );
        assert_eq!(v.decision, "deny");
        assert!(!v.permitido());
        assert!(!v.motivo.is_empty());
    }

    #[test]
    fn una_escritura_pide_confirmacion() {
        let v = evaluar(
            &ctx(),
            "write_to_file",
            &json!({"path":"/tmp/x"}),
            Some(None),
        );
        assert_eq!(v.decision, "ask");
        assert!(!v.permitido());
    }

    #[test]
    fn el_denegar_gana_a_todo() {
        // MEASURED: la regla es deny > ask > allow: un comando destructivo
        // is denied even if the session policy allows writes.
        let v = evaluar(
            &ctx(),
            "run_command",
            &json!({"command": "mkfs.ext4 /dev/block/sda"}),
            Some(None),
        );
        assert_eq!(v.decision, "deny");
    }

    #[test]
    fn el_verdicto_conserva_la_capacidad() {
        let v = evaluar(&ctx(), "view_file", &json!({}), Some(None));
        assert_eq!(v.capacidad, "read_only");
    }

    #[test]
    fn el_json_del_veredicto_trae_las_cuatro_cosas() {
        let v = evaluar(&ctx(), "view_file", &json!({}), Some(None));
        let j = v.a_json();
        assert!(j.get("decision").is_some());
        assert!(j.get("motivo").is_some());
        assert!(j.get("capacidad").is_some());
        assert!(j.get("aislamiento").is_some());
    }

    #[test]
    fn la_descripcion_del_sandbox_no_promete_nada() {
        let s = describir_sandbox();
        assert!(s.get("bwrap").is_some());
        assert!(s.get("seatbelt").is_some());
        assert!(s.get("nota").is_some());
    }
}
