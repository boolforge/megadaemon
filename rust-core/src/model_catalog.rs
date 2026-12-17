//! Catalog **BY MODEL**: tools formatter and compaction threshold.
//!
//! MEASURED (2026-11-28, `docs/RE_DEVIN_CLI_RUST.md` §3): in the reference
//! CLI, **compaction thresholds** and **`tool_formatter_type`**
//! are **BY MODEL**, not global: the formatter decides how
//! tools are sent to that model and the threshold decides when its
//! conversation compacts.
//!
//! In MegaDaemon both were **hardcoded**:
//!
//! * the cascade budget was the same for all models
//!   (`providers::PROMPT_MAX_CHARS`), and
//! * the shape of the tools was decided inside `providers.rs`, looking at the
//!   endpoint (and Gemini's native path was written separately, with its
//!   own `if`).
//!
//! Here both are **DATA**: one table per model family, with the
//! API it speaks as source of truth and the threshold per model. Everything is
//! **pure** (no network, no global state) ⇒ tested offline.
//!
//! Repo pattern 5 (`docs/PATRONES_CLI_RUST_DEFINICION.md`, §b and §c):
//! "Per-model thresholds are read from the catalog, they are not hardcoded."

use serde::{Deserialize, Serialize};

/// How to send **tools** to a model.
///
/// Each API family speaks a different dialect: sending OpenAI's JSON
/// to Gemini is a 400, and giving tools to an engine that does not
/// understand them wastes tokens explaining them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolFormatter {
    /// OpenAI tool-calling JSON: `tools: [{type:"function", function:{…}}]`.
    OpenAiJson,
    /// Native Gemini: `tools: [{functionDeclarations:[…]}]`.
    GeminiNativo,
    /// Anthropic: `tools: [{name, description, input_schema}]`.
    AnthropicTools,
    /// The engine does not understand structured tools: they go as TEXT in the prompt.
    Texto,
}

impl ToolFormatter {
    /// Stable name (for logs, API, and tests).
    pub fn as_str(&self) -> &'static str {
        match self {
            ToolFormatter::OpenAiJson => "openai_json",
            ToolFormatter::GeminiNativo => "gemini_nativo",
            ToolFormatter::AnthropicTools => "anthropic_tools",
            ToolFormatter::Texto => "texto",
        }
    }
}

/// Profile of a model: the two pieces of information that pattern 5 says are
/// **per model** and not global.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerfilModelo {
    /// The model queried (as requested by the client).
    pub modelo: String,
    /// The family it belongs to (`gemini`, `claude`, `qwen`…).
    pub familia: String,
    /// How tools are sent to it.
    pub formatter: ToolFormatter,
    /// When its conversation compacts (in live-view characters).
    pub umbral_compactacion_chars: usize,
}

/// Default compaction threshold.
///
/// MEASURED (2026-11-27, phone): `pollinations-free` (classic API, no key)
/// accepts **16,000 characters** counting messages **and** tools, and the
/// cascade budget is 12,000 (`providers::PROMPT_MAX_CHARS`):
/// it is the number that fits the **strictest** provider ⇒ it is the threshold
/// that works for everyone as long as the catalog does not say otherwise.
pub const UMBRAL_POR_DEFECTO: usize = 12_000;

/// Table of thresholds by model family.
///
/// MEASURED: the default value is the one above (12,000). **Offline**
/// families use half because the local engine (SEERE, GBNF) works
/// with a much smaller window than a cloud model: sending 12,000
/// characters to the local engine wastes context without it understanding it.
const UMBRALES: &[(&str, usize)] = &[
    ("local", 6_000),
    ("qwen", 8_000),
    ("llama", 8_000),
    ("gemini", 12_000),
    ("claude", 12_000),
    ("openai", 12_000),
    ("grok", 12_000),
];

/// The family of a model (by name prefix).
///
/// MEASURED (provider catalog): the models used by MegaDaemon are
/// grouped by prefix (`gemini-*`, `claude-*`, `qwen*`, `llama*`…).
pub fn familia(modelo: &str) -> String {
    let m = modelo.trim().to_ascii_lowercase();
    let f = if m.starts_with("gemini") {
        "gemini"
    } else if m.starts_with("claude") {
        "claude"
    } else if m.starts_with("gpt") || m.starts_with("o1") || m.starts_with("o3") {
        "openai"
    } else if m.starts_with("qwen") {
        "qwen"
    } else if m.starts_with("llama") {
        "llama"
    } else if m.starts_with("grok") {
        "grok"
    } else if m.starts_with("local") || m.starts_with("seere") {
        "local"
    } else {
        "otro"
    };
    f.to_string()
}

/// The formatter that corresponds to an **endpoint**.
///
/// The API it speaks is the source of truth: even if the model is named
/// `gemini`, if the endpoint is Google's we must use the native
/// dialect, and if it is an OpenAI-compatible proxy we must use OpenAI
/// JSON.
pub fn formatter_de_endpoint(endpoint: &str) -> ToolFormatter {
    let e = endpoint.to_ascii_lowercase();
    let e = e.trim().trim_end_matches('/');
    // MEASURED (2026-12-17): the native Gemini API is recognized by its
    // host AND by the suffix of its base (`/v1beta`), so the dialect of a
    // local mirror of the API is the native one too.
    if e.contains("generativelanguage.googleapis.com") || e.ends_with("/v1beta") {
        ToolFormatter::GeminiNativo
    } else if e.contains("api.anthropic.com") {
        ToolFormatter::AnthropicTools
    } else {
        ToolFormatter::OpenAiJson
    }
}

/// The tool formatter of a model **on an endpoint**.
///
/// 1. If the endpoint is from an API with its own dialect (Gemini, Anthropic),
///    the API wins.
/// 2. Otherwise, the model family wins: **offline** engines (`local`,
///    `seere`) do not understand structured tools ⇒ they go as text.
pub fn tool_formatter(modelo: &str, endpoint: &str) -> ToolFormatter {
    let por_endpoint = formatter_de_endpoint(endpoint);
    if por_endpoint != ToolFormatter::OpenAiJson {
        return por_endpoint;
    }
    match familia(modelo).as_str() {
        "local" => ToolFormatter::Texto,
        _ => ToolFormatter::OpenAiJson,
    }
}

/// The EFFECTIVE default threshold of compaction (in characters).
///
/// MEASURED (2026-12-04): the default was a constant (12.000).  Now the
/// knob `modelos.umbral_compactacion_chars` decides it.
pub fn umbral_por_defecto() -> usize {
    crate::effective_config::u64_de(
        "modelos.umbral_compactacion_chars",
        UMBRAL_POR_DEFECTO as u64,
    ) as usize
}

/// The EFFECTIVE threshold of compaction of a family of models.
///
/// MEASURED (2026-12-04): the thresholds were the constant table above;
/// now every family has its own knob and the table is only the fallback
/// of the families without one.
fn umbral_de_familia(familia: &str) -> Option<usize> {
    let valor = match familia {
        "local" => crate::effective_config::u64_de("modelos.umbral_local_chars", 6_000) as usize,
        "qwen" => crate::effective_config::u64_de("modelos.umbral_qwen_chars", 8_000) as usize,
        "llama" => crate::effective_config::u64_de("modelos.umbral_llama_chars", 8_000) as usize,
        "gemini" => crate::effective_config::u64_de("modelos.umbral_gemini_chars", 12_000) as usize,
        "claude" => crate::effective_config::u64_de("modelos.umbral_claude_chars", 12_000) as usize,
        "openai" => crate::effective_config::u64_de("modelos.umbral_openai_chars", 12_000) as usize,
        "grok" => crate::effective_config::u64_de("modelos.umbral_grok_chars", 12_000) as usize,
        _ => return None,
    };
    Some(valor)
}

/// The compaction threshold of a model (in characters).
///
/// It comes from the catalog, not from a hardcoded constant in the caller.
pub fn umbral_compactacion(modelo: &str) -> usize {
    let f = familia(modelo);
    if let Some(v) = umbral_de_familia(&f) {
        return v;
    }
    UMBRALES
        .iter()
        .find(|(nombre, _)| *nombre == f)
        .map(|(_, v)| *v)
        .unwrap_or_else(umbral_por_defecto)
}

/// The complete profile of a model on an endpoint.
pub fn perfil(modelo: &str, endpoint: &str) -> PerfilModelo {
    PerfilModelo {
        modelo: modelo.to_string(),
        familia: familia(modelo),
        formatter: tool_formatter(modelo, endpoint),
        umbral_compactacion_chars: umbral_compactacion(modelo),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_familia_se_saca_del_prefijo_del_modelo() {
        assert_eq!(familia("gemini-3.8-flash"), "gemini");
        assert_eq!(familia("claude-sonnet-4"), "claude");
        assert_eq!(familia("gpt-oss-120b"), "openai");
        assert_eq!(familia("qwen3.6-35b-a3b"), "qwen");
        assert_eq!(familia("llama-3.1-8b"), "llama");
        assert_eq!(familia("local-seere"), "local");
        assert_eq!(familia("  GEMINI-2.5-PRO "), "gemini");
        assert_eq!(familia("modelo-raro"), "otro");
    }

    #[test]
    fn la_api_manda_en_el_formateador() {
        // MEASURED (2026-11-28): with the OpenAI-compat endpoint, Google
        // returned HTTP 400 due to STRUCTURE => the native dialect is not
        // negotiable.
        assert_eq!(
            formatter_de_endpoint(
                "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
            ),
            ToolFormatter::GeminiNativo
        );
        assert_eq!(
            formatter_de_endpoint("https://api.anthropic.com/v1/messages"),
            ToolFormatter::AnthropicTools
        );
        assert_eq!(
            formatter_de_endpoint("https://api.groq.com/openai/v1/chat/completions"),
            ToolFormatter::OpenAiJson
        );
    }

    #[test]
    fn el_formateador_depende_del_modelo_cuando_el_endpoint_es_generico() {
        // The local engine does not understand structured tools.
        assert_eq!(
            tool_formatter("local-seere", "http://127.0.0.1:8081/v1/chat/completions"),
            ToolFormatter::Texto
        );
        assert_eq!(
            tool_formatter(
                "gpt-oss-120b",
                "https://api.groq.com/openai/v1/chat/completions"
            ),
            ToolFormatter::OpenAiJson
        );
        // But if the endpoint is from Gemini, the API wins.
        assert_eq!(
            tool_formatter(
                "gpt-oss-120b",
                "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
            ),
            ToolFormatter::GeminiNativo
        );
    }

    #[test]
    fn el_umbral_de_compactacion_sale_del_catalogo() {
        // MEASURED: the default is the budget that fits in the strictest
        // provider (16,000 with margin => 12,000).
        assert_eq!(
            umbral_compactacion("gemini-3.8-flash"),
            umbral_de_familia("gemini").unwrap()
        );
        assert_eq!(
            umbral_compactacion("claude-sonnet-4"),
            umbral_de_familia("claude").unwrap()
        );
        assert_eq!(umbral_compactacion("modelo-raro"), umbral_por_defecto());
        // Offline/local engines have a smaller window.
        assert!(umbral_compactacion("local-seere") < umbral_por_defecto());
    }

    #[test]
    fn el_umbral_por_defecto_cabe_en_el_proveedor_mas_estricto() {
        // If the default threshold exceeds the strictest provider's limit,
        // compaction would arrive too late.
        assert!(UMBRAL_POR_DEFECTO <= crate::providers::PROMPT_LIMITE_ESTRICTO);
    }

    #[test]
    fn el_perfil_reune_los_dos_datos_por_modelo() {
        let p = perfil(
            "gemini-3.8-flash",
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        );
        assert_eq!(p.familia, "gemini");
        assert_eq!(p.formatter, ToolFormatter::GeminiNativo);
        assert_eq!(p.umbral_compactacion_chars, 12_000);
        assert_eq!(p.formatter.as_str(), "gemini_nativo");
    }

    #[test]
    fn el_proveedor_anthropic_del_catalogo_habla_el_dialecto_de_anthropic() {
        // MEASURED (2026-11-28): the provider catalog has Anthropic
        // as a first-class provider (endpoint `api.anthropic.com`),
        // so the catalog formatter must assign ITS
        // dialect. If this is broken, the catalog and code stop
        // speaking the same language (and the provider responds HTTP 400).
        let anthropic = crate::provider_catalog::catalog_v13_1()
            .into_iter()
            .find(|p| p.id == "anthropic")
            .expect("el catálogo tiene a anthropic");
        assert_eq!(
            formatter_de_endpoint(&anthropic.endpoint),
            ToolFormatter::AnthropicTools,
            "el endpoint de Anthropic habla su dialecto"
        );
        assert_eq!(
            tool_formatter(&anthropic.model, &anthropic.endpoint),
            ToolFormatter::AnthropicTools
        );
    }

    /// Strips comments from code (same criterion as `contexto.rs`).
    ///
    /// Without this, the module documentation itself would give false positives
    /// when searching for a call in the code.
    fn sin_comentarios(src: &str) -> String {
        let c: Vec<char> = src.chars().collect();
        let mut out = String::with_capacity(src.len());
        let mut i = 0usize;
        while i < c.len() {
            let ch = c[i];
            // Line comment.
            if ch == '/' && i + 1 < c.len() && c[i + 1] == '/' {
                i += 2;
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            // Block comment (nested).
            if ch == '/' && i + 1 < c.len() && c[i + 1] == '*' {
                let mut nivel = 1usize;
                i += 2;
                while i < c.len() && nivel > 0 {
                    if c[i] == '/' && i + 1 < c.len() && c[i + 1] == '*' {
                        nivel += 1;
                        i += 2;
                        continue;
                    }
                    if c[i] == '*' && i + 1 < c.len() && c[i + 1] == '/' {
                        nivel -= 1;
                        i += 2;
                        continue;
                    }
                    if c[i] == '\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
                continue;
            }
            // String or char literal: copy verbatim.
            if ch == '"' || ch == '\'' {
                let delim = ch;
                out.push(ch);
                i += 1;
                while i < c.len() {
                    let d = c[i];
                    out.push(d);
                    i += 1;
                    if d == '\\' && i < c.len() {
                        out.push(c[i]);
                        i += 1;
                        continue;
                    }
                    if d == delim {
                        break;
                    }
                }
                continue;
            }
            out.push(ch);
            i += 1;
        }
        out
    }

    #[test]
    fn la_tool_de_compactacion_toma_el_umbral_del_catalogo() {
        // The per-model threshold reaches the caller through the MCP tool
        // `compaction_epoch` (`mcp_ext.rs`). This module cannot be isolated
        // (it pulls in half a crate), so the **wiring** is checked on
        // the code, as `contexto.rs` does with its own.
        //
        // The words are constructed at runtime so that this test does not
        // have them written in the file (otherwise, grep would find itself).
        let llamadas: Vec<String> = vec![["model_catalog::umbral_", "compactacion"].concat()];
        let codigo = sin_comentarios(include_str!("mcp_ext.rs"));
        for llamada in &llamadas {
            assert!(
                codigo.contains(llamada.as_str()),
                "la tool de compactación debe leer el umbral del CATÁLOGO (\'{}\' no aparece en el código de mcp_ext.rs)",
                llamada
            );
        }
    }

    #[test]
    fn el_formatter_tiene_nombre_estable() {
        assert_eq!(ToolFormatter::OpenAiJson.as_str(), "openai_json");
        assert_eq!(ToolFormatter::AnthropicTools.as_str(), "anthropic_tools");
        assert_eq!(ToolFormatter::Texto.as_str(), "texto");
    }
}
