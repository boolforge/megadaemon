// ! **Antigravity as a MegaDaemon client**: the daemon acts as a *gateway*
// ! of models for the Antigravity language server (the agentic IDE of
// ! Google that runs on mobile).
//!
// ! WHY IT EXISTS
//! -------------
// ! MEASURED (2026-11-22/23, S21 Ultra):
//!
// ! * Antigravity catalog is from Google/Anthropic/OpenAI and its binary
//!   **no contiene** la cadena `minimax` ⇒ para usar otros modelos hay que
// !   put a gateway in between.
// ! * The LS binary brings the exact lever:
//!   `[ModelConfig] Resolving models from Tier 3 (Gateway discovery at %s,
//!   wireProtocol: %s)` y las variables
//!   `AGY_LLM_GATEWAY_{URL,API_KEY,HEADERS,MODELS,PROXY_URL,CA_CERT,WIRE_PROTOCOL}`.
// ! * The dialect that Antigravity speaks (and that our gateway already speaks) is
//!   el **Gemini**: `/v1internal:generateContent`, `/v1internal:streamGenerateContent`
//!   y `/v1beta/models/{model}:generateContent`
//!   (ver `llm_gateway::gemini_route`).
//!
// ! ⇒ MegaDaemon's **cockpit server can be that gateway**: already speaking
// ! OpenAI *and* Gemini, already has the supplier vault, the budget and the
//! bus.  Sólo faltaba el **descubrimiento de modelos** (`GET /v1/models`),
// ! which is what the app reads to paint the selector, and the **instrumentation**
// ! of each call (which is the goal: to see everything).
//!
// ! WHAT THIS MODULE DOES
//! -------------------
//! 1. [`models_openai`] / [`models_gemini`]: el catálogo que Antigravity ve.
// !    By default they are the **ready** providers of the vault (e.g. MiniMax),
// !    which is exactly what we want to appear in the selector.
//! 2. [`instrumentar`]: cada llamada que pasa por el gateway se anexa a un
//!    NDJSON (`state/antigravity_gateway.ndjson`) con modelo, prompt, lo que
// !    was asked and what was answered — no secrets.
//!
// ! WHAT REMAINS UNVERIFIED
//! --------------------------
//! Que el LS acepte de verdad `AGY_LLM_GATEWAY_URL` y pinte el catálogo del
// ! gateway: **NOT VERIFIED** (the mobile was without daemon when it was written
// ! this).  The architecture is prepared and reversible.

use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;

// / Model discovery path in OpenAI dialect.
pub const MODELS_OPENAI_PATH: &str = "/v1/models";
// / Route of discovery of models in Gemini dialect.
pub const MODELS_GEMINI_PATH: &str = "/v1internal:listModels";

// / Where gateway traffic is logged (NDJSON, one event per line).
pub fn traza_path() -> PathBuf {
    let dir = crate::mesh::default_state_dir();
    PathBuf::from(dir).join(crate::effective_config::string_de(
        "protocolos.gateway_fichero_traza",
        "antigravity_gateway.ndjson",
    ))
}

// / The characters of the prompt kept in the trace of the gateway.
pub fn prompt_chars() -> usize {
    crate::effective_config::u64_de("protocolos.gateway_prompt_chars", 400) as usize
}

// / The version that the catalog of the gateway announces.
pub fn version_modelo() -> String {
    crate::effective_config::string_de("protocolos.gateway_version_modelo", "001")
}

// / The owner that the catalog of the gateway announces.
pub fn propietario() -> String {
    crate::effective_config::string_de("protocolos.gateway_propietario", "megadaemon")
}

// / Providers that the gateway offers to Antigravity.
///
// / Filter those that are **ready** (with credentials) and have a model.  If he
// /vault is empty, returns an empty list (doesn't invent anything).
pub fn proveedores_gateway() -> Vec<Value> {
    let vault = crate::providers::load_vault();
    let mut out = Vec::new();
    for p in &vault.providers {
        // "Ready" = enabled and with credential (or without needing one).
        let listo = p.enabled && (!p.api_key.is_empty() || p.auth_type == "none");
        if !listo || p.model.is_empty() {
            continue;
        }
        out.push(json!({
            "id": p.id,
            "name": p.name,
            "vendor": p.vendor,
            "endpoint": p.endpoint,
            "model": p.model,
            "tier": p.tier,
        }));
    }
    out
}

/// El catálogo en dialecto OpenAI (`GET /v1/models`).
///
// / This is the format that an OpenAI-compatible gateway returns and, therefore,
// / the one Antigravity reads to know which models it can use.
pub fn models_openai() -> Value {
    let data: Vec<Value> = proveedores_gateway()
        .iter()
        .map(|p| {
            let id = p.get("model").and_then(|m| m.as_str()).unwrap_or("");
            let owner = propietario();
            let owned = p.get("vendor").and_then(|v| v.as_str()).unwrap_or(&owner);
            json!({
                "id": id,
                "object": "model",
                "owned_by": owned,
                "display_name": p.get("name").and_then(|n| n.as_str()).unwrap_or(id),
                "provider_id": p.get("id").and_then(|i| i.as_str()).unwrap_or(""),
            })
        })
        .collect();
    json!({ "object": "list", "data": data })
}

/// El catálogo en dialecto Gemini (`GET /v1internal:listModels`).
///
/// Gemini nombra los modelos `models/<id>`; el `displayName` es lo que la
/// UI enseña.
pub fn models_gemini() -> Value {
    let models: Vec<Value> = proveedores_gateway()
        .iter()
        .map(|p| {
            let id = p.get("model").and_then(|m| m.as_str()).unwrap_or("");
            json!({
                "name": format!("models/{id}"),
                "displayName": p.get("name").and_then(|n| n.as_str()).unwrap_or(id),
                "supportedGenerationMethods": ["generateContent", "streamGenerateContent"],
                "version": version_modelo(),
            })
        })
        .collect();
    json!({ "models": models })
}

// / Notes a call that has passed through the gateway.
///
// / **A credential is never** saved: only metadata, lengths, and a
// / trim the prompt (the first 400 characters) so we can see what
// /requested Antigravity without dumping the entire user context.
pub fn instrumentar(event: &str, modelo: &str, prompt: &str, extra: Value) {
    let linea = json!({
        "ts": crate::mesh::now_iso(),
        "event": event,
        "modelo": modelo,
        "prompt_len": prompt.chars().count(),
        "prompt_head": prompt.chars().take(prompt_chars()).collect::<String>(),
        "extra": extra,
    });
    let p = traza_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&p)
    {
        let _ = writeln!(f, "{linea}");
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn los_modelos_openai_tienen_forma_de_modelo() {
        let v = models_openai();
        assert_eq!(v.get("object").and_then(|o| o.as_str()), Some("list"));
        let arr = v.get("data").and_then(|d| d.as_array()).expect("data");
        for m in arr {
            assert_eq!(m.get("object").and_then(|o| o.as_str()), Some("model"));
            assert!(!m
                .get("id")
                .and_then(|i| i.as_str())
                .unwrap_or("")
                .is_empty());
        }
    }

    # [test]
    fn los_modelos_gemini_se_llaman_models_mas_id() {
        let v = models_gemini();
        let arr = v.get("models").and_then(|m| m.as_array()).expect("models");
        for m in arr {
            let n = m.get("name").and_then(|x| x.as_str()).unwrap_or("");
            assert!(n.starts_with("models/"), "nombre: {n}");
        }
    }

    # [test]
    fn la_instrumentacion_no_guarda_secretos() {
        // The prompt is cut; there are no credential fields in the event.
        let largo = "secreto ".repeat(200);
        instrumentar("test", "minimax", &largo, json!({"ok": true}));
        let p = traza_path();
        if let Ok(txt) = std::fs::read_to_string(&p) {
            let ultima = txt.lines().last().unwrap_or("");
            assert!(ultima.contains("\"prompt_len\""));
            assert!(!ultima.contains("api_key"));
        }
    }
}
