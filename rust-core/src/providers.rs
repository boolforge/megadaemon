//! MegaDaemon v13.0 Zenith — Pure Rust Parasitic Multi-LLM Swarm & Provider Vault.
//! Replaces legacy Python `parasite_llm_router.py` runtime shell-outs with native ARM64 Rust.
//! Supports MiniMax (M2.7 / M2.5), GitHub Models (via `gh` CLI), Pollinations (zero-key),
//! OpenRouter (`:free`), Groq, Cerebras, Google AI Studio, Mistral, Hybrid Tool+Cloud, and Local SEERE v12.

use crate::{
    binwalk_die, cirx_rtl, kaitai_imhex, npu_bridge, provider_catalog, provider_retry, seere_v11,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Smart router re-exports: selects the provider matching task requirements,
/// budget, and balance (local engine first, then verified free tiers, and paid
/// providers only when budget permits).
///
/// Declared as a real module in `lib.rs` via `#[path = "providers/smart_router.rs"]`
/// rather than a child module here, because this file is also compiled from
/// `md-backup-core` via `#[path]` where a child module would resolve against a
/// different directory.
pub use crate::smart_router::{
    choose_for_task, resolve_for_task, BudgetView, CostClass, ModelResolution, ProviderCapacities,
    ProviderChoice, RoutingContext, SelectionPlan, TaskComplexity, TaskRequirements, ToolProtocol,
};

/// Legacy path of the providers vault file (older installations and in-app
/// deployments). Kept as a read fallback; writes always go to [`providers_path`].
pub const PROVIDERS_PATH: &str = "/data/user/0/com.agy/files/megadaemon/state/providers.json";

/// Active path of the providers vault file storing BYOK API keys.
///
/// Derived from the daemon's `state_dir` (single source of truth).
/// MEASURED (2026-11-21): previously hardcoded under `/data/user/0/com.agy/...`,
/// which sits outside mobile backups. On mobile this resolves to
/// `/data/local/tmp/megadaemon/state/providers.json` (included in backups);
/// inside the app it resolves to `/data/user/0/com.agy/files/megadaemon/state/`.
pub fn providers_path() -> String {
    format!("{}/providers.json", crate::cockpit_server::state_dir())
}

/// Candidate read paths in priority order: active path first, legacy path second.
fn providers_read_candidates() -> Vec<String> {
    let mut paths = vec![providers_path()];
    let legacy = PROVIDERS_PATH.to_string();
    if !paths.contains(&legacy) {
        paths.push(legacy);
    }
    paths
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderEntry {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub endpoint: String,
    pub model: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_auth_type")]
    pub auth_type: String, // "bearer", "anthropic", "gh_cli", "none", "local", "hybrid"
    #[serde(default)]
    pub tier: String,
    #[serde(default)]
    pub free_signup_url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub supports_reasoning: bool,
    /// Execution mode for this account: `remoto`, `hibrido`, or `local`.
    ///
    /// MEASURED (2026-12-04): previously derived solely from account name,
    /// preventing per-model hybrid toggles. An empty string preserves automatic
    /// derivation while explicit values override per model.
    #[serde(default)]
    pub modo: String,
}

fn default_auth_type() -> String {
    "bearer".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderVault {
    pub default_model: String,
    pub providers: Vec<ProviderEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatResult {
    pub reply: String,
    pub reasoning: String,
    pub model_id: String,
    pub model_name: String,
    pub vendor: String,
    pub latency_ms: f64,
    pub tokens_used: u64,
    /// Prompt (input) tokens reported by the provider (`0` if omitted).
    #[serde(default)]
    pub prompt_tokens: u64,
    /// Completion (output) tokens reported by the provider (`0` if omitted).
    #[serde(default)]
    pub completion_tokens: u64,
    pub tools_used: Vec<String>,
    pub fallback_used: bool,
    /// Compact provider quota snapshot bundled directly in the response so the
    /// agent sees remaining headroom without an extra call (`None` if unavailable).
    #[serde(default)]
    pub quota: Option<serde_json::Value>,
    /// Cascade trace recording every provider attempted or skipped and why.
    ///
    /// v16: `fallback_used` alone only indicated a non-primary provider; the
    /// trace explains who answered and why others were skipped (retired model,
    /// quota pause, missing key). Empty if no cascade ran.
    #[serde(default)]
    pub provider_trace: Vec<String>,
    /// Termination reason reported by the provider (`stop`, `length`, `content_filter`, ...).
    ///
    /// MEASURED (2026-11-27): hardcoding `finishReason: "STOP"` in the Gemini
    /// gateway masked truncated responses (`max_tokens`, content filter, or
    /// dropped stream). Empty means the provider did not report one.
    #[serde(default)]
    pub finish_reason: String,
    /// Structured tool calls returned by the provider.
    ///
    /// MEASURED (2026-11-26, mobile): keeping only `tools_used: Vec<String>`
    /// dropped call arguments so the agent rendered calls as text instead of
    /// executing them. Full `(id, name, arguments)` tuples travel here for
    /// Gemini `functionCall` emission.
    #[serde(default)]
    pub tool_calls: Vec<ParsedToolCall>,
}

// ─────────────────────────────────────────────────────────────────────────────
// v16 — Typed errors, secret redaction, pure parsing, and injectable transport
// (enabling deterministic offline cascade testing without real credentials)
// ─────────────────────────────────────────────────────────────────────────────

/// Hard ceiling for `max_tokens` sent to any provider.
///
/// v16: an absurd `max_tokens` (e.g., 10,000,000) causes providers to return
/// HTTP 400, which the cascade previously treated as a provider outage.
pub const MAX_TOKENS_CAP: u32 = 32_768;

/// Default `max_tokens` when the caller leaves it unspecified (`0`).
pub const DEFAULT_MAX_TOKENS: u32 = 4_096;

/// Default per-call provider timeout in seconds.
pub const DEFAULT_PROVIDER_TIMEOUT_SECS: u64 = 45;

/// Effective per-call provider timeout (`proveedores.timeout_s`).
///
/// MEASURED (2026-12-03): previously a compile-time constant, making the UI
/// knob a no-op. Reading it dynamically lets config changes apply live without
/// restarting the daemon.
pub fn timeout_efectivo() -> Duration {
    Duration::from_secs(crate::effective_config::u64_de(
        "proveedores.timeout_s",
        DEFAULT_PROVIDER_TIMEOUT_SECS,
    ))
}

/// Default maximum retry count per provider (429/5xx/transport/timeout only).
pub const MAX_RETRIES: u32 = 2;

/// Effective retry count per provider (`proveedores.reintentos`).
pub fn retries_efectivo() -> u32 {
    crate::effective_config::u64_de("proveedores.reintentos", MAX_RETRIES as u64) as u32
}

/// Effective TCP/TLS connect timeout for provider HTTP calls (seconds).
pub fn timeout_conexion_efectivo() -> Duration {
    Duration::from_secs(crate::effective_config::u64_de(
        "proveedores.timeout_conexion_s",
        10,
    ))
}

/// Effective per-write timeout for provider HTTP calls (seconds).
pub fn timeout_escritura_efectivo() -> Duration {
    Duration::from_secs(crate::effective_config::u64_de(
        "proveedores.timeout_escritura_s",
        10,
    ))
}

/// Effective base retry backoff between attempts (milliseconds).
pub fn backoff_base_efectivo() -> u64 {
    crate::effective_config::u64_de("proveedores.backoff_base_ms", 250)
}

/// Effective hard ceiling for `max_tokens` sent to a provider.
pub fn max_tokens_cap_efectivo() -> u32 {
    crate::effective_config::u64_de("proveedores.max_tokens_cap", MAX_TOKENS_CAP as u64) as u32
}

/// Effective default `max_tokens` when the caller omits one.
pub fn default_max_tokens_efectivo() -> u32 {
    crate::effective_config::u64_de("proveedores.default_max_tokens", DEFAULT_MAX_TOKENS as u64)
        as u32
}

/// Typed error for provider calls.
///
/// v16: replaces untyped `String` errors so retry logic can distinguish
/// transient failures (429/5xx/transport/timeout) from permanent ones
/// (401/404/retired/missing key) and redact leaked secrets reliably.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// Transport-level failure (DNS, TLS, connection refused, dropped stream).
    Transport { provider: String, detail: String },
    /// Provider did not respond within the timeout.
    Timeout { provider: String, detail: String },
    /// HTTP status >= 400 preserving the real status code (401/402/404/429/5xx).
    ///
    /// `retry_after` holds the wait duration in **seconds** from `Retry-After`
    /// / `retry-after-ms` headers or parsed body text.
    /// MEASURED (2026-11-28): previously `retry_after` was not carried in the
    /// error type, so retries fired early and triggered another 429.
    Http {
        provider: String,
        status: u16,
        detail: String,
        retry_after: Option<u64>,
    },
    /// HTTP 2xx response whose body could not be parsed.
    Parse { provider: String, detail: String },
    /// Required credential is missing or could not be resolved.
    MissingKey { provider: String, detail: String },
    /// Provider or model has been retired in the catalog.
    Retired {
        provider: String,
        model: String,
        note: String,
    },
    /// Call blocked by budget policy.
    Budget { provider: String, detail: String },
}

impl ProviderError {
    /// Returns the ID of the failed provider.
    pub fn provider(&self) -> &str {
        match self {
            ProviderError::Transport { provider, .. }
            | ProviderError::Timeout { provider, .. }
            | ProviderError::Http { provider, .. }
            | ProviderError::Parse { provider, .. }
            | ProviderError::MissingKey { provider, .. }
            | ProviderError::Budget { provider, .. }
            | ProviderError::Retired { provider, .. } => provider.as_str(),
        }
    }

    /// Returns the HTTP status code, if this is an [`ProviderError::Http`] error.
    pub fn status(&self) -> Option<u16> {
        match self {
            ProviderError::Http { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Returns the provider-requested wait time in seconds (pattern 5), or
    /// `None` to fall back to exponential backoff.
    pub fn retry_after(&self) -> Option<u64> {
        match self {
            ProviderError::Http { retry_after, .. } => *retry_after,
            _ => None,
        }
    }

    /// Returns a stable snake_case variant label for logs, traces, and tests.
    pub fn kind(&self) -> &'static str {
        match self {
            ProviderError::Transport { .. } => "transport",
            ProviderError::Timeout { .. } => "timeout",
            ProviderError::Http { .. } => "http",
            ProviderError::Parse { .. } => "parse",
            ProviderError::MissingKey { .. } => "missing_key",
            ProviderError::Retired { .. } => "retired",
            ProviderError::Budget { .. } => "budget",
        }
    }

    /// Returns `true` if retrying this failure makes sense.
    ///
    /// v16 rule: retry transport, timeout, 429 (rate limit), and 5xx only.
    /// Never retry 401/404/credential errors—retrying wastes time and risks
    /// triggering upstream abuse limits.
    pub fn retryable(&self) -> bool {
        match self {
            ProviderError::Transport { .. } | ProviderError::Timeout { .. } => true,
            ProviderError::Http { status, .. } => *status == 429 || (500..=599).contains(status),
            _ => false,
        }
    }

    /// Returns the error detail without the provider prefix.
    pub fn detail(&self) -> &str {
        match self {
            ProviderError::Transport { detail, .. }
            | ProviderError::Timeout { detail, .. }
            | ProviderError::Http { detail, .. }
            | ProviderError::Parse { detail, .. }
            | ProviderError::MissingKey { detail, .. }
            | ProviderError::Budget { detail, .. } => detail.as_str(),
            ProviderError::Retired { note, .. } => note.as_str(),
        }
    }

    /// Returns a clone with any occurrences of `secret` replaced by `***`.
    ///
    /// v16: upstream error bodies sometimes echo API keys (`Invalid API key:
    /// sk-abc...`), which would otherwise leak into offline fallback replies.
    pub fn redacted(&self, secret: &str) -> ProviderError {
        let s = secret.trim();
        if s.is_empty() {
            return self.clone();
        }
        let mut cloned = self.clone();
        match &mut cloned {
            ProviderError::Transport { detail, .. }
            | ProviderError::Timeout { detail, .. }
            | ProviderError::Http { detail, .. }
            | ProviderError::Parse { detail, .. }
            | ProviderError::MissingKey { detail, .. }
            | ProviderError::Budget { detail, .. } => {
                *detail = redact_secret(detail.as_str(), s);
            }
            ProviderError::Retired { .. } => {}
        }
        cloned
    }
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderError::Transport { provider, detail } => {
                write!(f, "HTTP transport error ({}): {}", provider, detail)
            }
            ProviderError::Timeout { provider, detail } => {
                write!(f, "timeout ({}): {}", provider, detail)
            }
            ProviderError::Http {
                provider,
                status,
                detail,
                // MEASURED: omit `retry_after` from Display because tests and
                // `quota_guard` rely on this exact format; callers read the
                // structured value via `retry_after()`.
                ..
            } => write!(f, "HTTP {} ({}): {}", status, provider, detail),
            ProviderError::Parse { provider, detail } => {
                write!(f, "respuesta ilegible ({}): {}", provider, detail)
            }
            ProviderError::MissingKey { provider, detail } => {
                write!(f, "sin credencial ({}): {}", provider, detail)
            }
            ProviderError::Retired {
                provider,
                model,
                note,
            } => write!(f, "MODELO RETIRADO: {} ({}) -> {}", model, provider, note),
            ProviderError::Budget { provider, detail } => {
                write!(f, "fuera de presupuesto ({}): {}", provider, detail)
            }
        }
    }
}

impl std::error::Error for ProviderError {}

/// Replaces every occurrence of `secret` (raw or with common auth prefixes)
/// with `***`.
pub fn redact_secret(text: &str, secret: &str) -> String {
    let s = secret.trim();
    if s.is_empty() {
        return text.to_string();
    }
    // MEASURED (2026-11-28): redact the raw secret first, then common
    // `prefix + secret` forms (`Bearer sk-xxx`, `sk-xxx`, etc.) so prefixed
    // keys echoed by upstream errors cannot escape.
    let mut out = text.replace(s, "***");
    for pre in ["Bearer ", "bearer ", "Basic ", "basic ", "sk-", "sk_"] {
        let with_prefix = format!("{}{}", pre, s);
        if with_prefix != s {
            out = out.replace(&with_prefix, &format!("{}***", pre));
        }
    }
    out
}

/// Redacts multiple secrets from `text` in sequence.
pub fn redact_all(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for secret in secrets {
        out = redact_secret(&out, secret);
    }
    out
}

/// Truncates `s` to at most `n` Unicode scalar values without splitting UTF-8.
///
/// v16: byte-slicing `&text[..text.len().min(200)]` panicked whenever the cut
/// landed inside a multibyte character (e.g., an emoji in an upstream error).
pub fn truncar(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Native structured tool call returned by a provider (OpenAI `tool_calls`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Normalized response parsed from a provider payload.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedReply {
    /// Final visible reply text (with `<think>` blocks removed).
    pub content: String,
    /// Internal chain-of-thought extracted from `reasoning_content` or `<think>`.
    pub reasoning: String,
    /// Total tokens consumed (`usage.total_tokens`).
    pub tokens_used: u64,
    /// Input prompt tokens (`usage.prompt_tokens`).
    pub prompt_tokens: u64,
    /// Output completion tokens (`usage.completion_tokens`).
    pub completion_tokens: u64,
    /// Structured tool calls requested by the model.
    pub tool_calls: Vec<ParsedToolCall>,
    /// Provider finish reason (`stop`, `length`, `tool_calls`, ...).
    pub finish_reason: String,
}

/// Extracts a `ProviderError::Parse` if a 2xx JSON payload carries an `"error"` field.
fn parse_error_field(provider: &str, v: &Value) -> Option<ProviderError> {
    let err = v.get("error")?;
    let msg = err
        .get("message")
        .and_then(|m| m.as_str())
        .or_else(|| err.as_str())
        .unwrap_or("API error");
    Some(ProviderError::Parse {
        provider: provider.to_string(),
        detail: format!("la respuesta trae 'error': {}", msg),
    })
}

/// Parses an OpenAI-compatible provider response body. **Pure** function (no
/// network or global state; exercised against the fixture suite).
///
/// Handles real-world quirks: `<think>` tags, `reasoning_content`, native
/// `tool_calls`, multimodal array `content`, legacy `choices[0].text`, plain
/// text bodies, and 2xx JSON error payloads.
pub fn parse_provider_reply(provider: &str, body: &str) -> Result<ParsedReply, ProviderError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(ProviderError::Parse {
            provider: provider.to_string(),
            detail: "respuesta HTTP vacía".to_string(),
        });
    }
    let v: Value = match serde_json::from_str::<Value>(trimmed) {
        Ok(v) => v,
        Err(_) => {
            // Some zero-key endpoints return plain text instead of JSON.
            return Ok(ParsedReply {
                content: trimmed.to_string(),
                ..Default::default()
            });
        }
    };
    if let Some(err) = parse_error_field(provider, &v) {
        return Err(err);
    }
    let choice = v
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(Value::Null);
    let msg = choice.get("message").cloned().unwrap_or(Value::Null);

    // Content may be a plain string or an array of multimodal parts.
    let mut raw_content = match msg.get("content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };
    // Legacy completions fallback: `choices[0].text` without `message`.
    if raw_content.trim().is_empty() {
        raw_content = choice
            .get("text")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
    }

    let extra_reason = msg
        .get("reasoning_content")
        .and_then(|m| m.as_str())
        .or_else(|| msg.get("reasoning").and_then(|m| m.as_str()))
        .unwrap_or("")
        .to_string();
    let (clean, think_tag) = split_think_tags(&raw_content);
    let reasoning = if !extra_reason.trim().is_empty() {
        extra_reason
    } else {
        think_tag
    };

    let usage = v.get("usage").cloned().unwrap_or(Value::Null);
    let prompt_tokens = usage
        .get("prompt_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let completion_tokens = usage
        .get("completion_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let tokens_used = usage
        .get("total_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens));

    let tool_calls = parse_tool_calls(msg.get("tool_calls"));
    let finish_reason = choice
        .get("finish_reason")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();

    if clean.trim().is_empty() && reasoning.trim().is_empty() && tool_calls.is_empty() {
        return Err(ProviderError::Parse {
            provider: provider.to_string(),
            detail: format!(
                "respuesta sin contenido: {}",
                truncar(trimmed, error_detalle_chars())
            ),
        });
    }
    // If the model returned reasoning only, surface it as the reply without duplicating it.
    let (content, reasoning) = if clean.trim().is_empty() {
        (reasoning.clone(), String::new())
    } else {
        (clean, reasoning)
    };
    Ok(ParsedReply {
        content,
        reasoning,
        tokens_used,
        prompt_tokens,
        completion_tokens,
        tool_calls,
        finish_reason,
    })
}

/// Builds the **ordered cascade** of candidate providers: the requested
/// provider first, followed by other enabled remote providers.
///
/// Rules (v16, AUDIT-LLM-16-C):
/// * Matches the requested provider by `id` **or** `model` (e.g., Antigravity's
///   LS asks for `"gemini-3.8-flash"` rather than `"google-ai-studio"`).
/// * Appends other enabled non-local providers (`auth_type` not `"local"` or
///   `"hybrid"`).
/// * Excludes retired providers from both primary and fallback positions.
/// * Excludes paid providers from fallback unless `policy.allow_paid_fallback`
///   is enabled (explicitly requested paid providers are always permitted).
///
/// Returns `(candidates, notes)` so skipped providers are always visible in the
/// client trace rather than silently omitted.
pub fn build_candidates(
    vault: &ProviderVault,
    target_id: &str,
    policy: &ChatPolicy,
) -> (Vec<ProviderEntry>, Vec<String>) {
    collect_candidates(vault, target_id, policy, false)
}

/// **Strict** candidate list: includes **only** the explicitly requested
/// provider with no fallback cascade.
///
/// MEASURED (2026-12-03): prevents silent failover to a different provider when
/// the user explicitly selects a specific model; if missing or ineligible, the
/// candidate list is empty and `notes` explains why.
pub fn build_candidates_strict(
    vault: &ProviderVault,
    target_id: &str,
    policy: &ChatPolicy,
) -> (Vec<ProviderEntry>, Vec<String>) {
    collect_candidates(vault, target_id, policy, true)
}

fn collect_candidates(
    vault: &ProviderVault,
    target_id: &str,
    policy: &ChatPolicy,
    strict: bool,
) -> (Vec<ProviderEntry>, Vec<String>) {
    let mut out: Vec<ProviderEntry> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    // Requested provider: match by ID or model name.
    if let Some(p) = vault
        .providers
        .iter()
        .find(|p| p.id == target_id || p.model == target_id)
    {
        match validate_candidate(p, true, policy) {
            Ok(()) => out.push(p.clone()),
            Err(note) => notes.push(note),
        }
    } else if strict {
        notes.push(format!(
            "{} => NO ESTA EN EL VAULT (configuralo en el panel Providers)",
            target_id
        ));
    }

    // Remaining fallback cascade (omitted in strict mode).
    if strict {
        return (out, notes);
    }
    for p in &vault.providers {
        if out.iter().any(|c| c.id == p.id) {
            continue;
        }
        if !p.enabled || p.auth_type == "local" || p.auth_type == "hybrid" {
            continue;
        }
        match validate_candidate(p, false, policy) {
            Ok(()) => out.push(p.clone()),
            Err(note) => notes.push(note),
        }
    }

    (out, notes)
}

/// Checks whether `p` is eligible for the cascade, returning a trace note if skipped.
fn validate_candidate(
    p: &ProviderEntry,
    is_requested: bool,
    policy: &ChatPolicy,
) -> Result<(), String> {
    // v16 (DEFECT-03): retired models never enter the cascade.
    if let Some((_, rmodel, _)) =
        provider_catalog::is_retired(&p.id).or_else(|| provider_catalog::is_retired(&p.model))
    {
        return Err(format!("{} => SALTADO (modelo retirado: {})", p.id, rmodel));
    }
    // v16 (AUDIT-LLM-16-C): never fail over to a paid provider unless allowed;
    // explicit user requests remain allowed regardless of tier.
    if !is_requested && !policy.allow_paid_fallback && !provider_catalog::tier_free(&p.tier) {
        return Err(format!(
            "{} => SALTADO (proveedor de pago y la politica no permite el fallback)",
            p.id
        ));
    }
    Ok(())
}

/// Extracts native OpenAI `tool_calls` from a message JSON node.
///
/// Shares the exact same parser used by [`parse_provider_reply`] so chat and
/// coding agents stay in lockstep.
pub fn parse_native_tool_calls(msg_node: &Value) -> Vec<ParsedToolCall> {
    parse_tool_calls(msg_node.get("tool_calls"))
}

fn parse_tool_calls(node: Option<&Value>) -> Vec<ParsedToolCall> {
    let arr = match node.and_then(|n| n.as_array()) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for call in arr {
        let func = call.get("function").cloned().unwrap_or(Value::Null);
        let name = func
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let args = match func.get("arguments") {
            Some(Value::String(s)) => {
                serde_json::from_str::<Value>(s).unwrap_or(Value::String(s.clone()))
            }
            Some(v) => v.clone(),
            None => Value::Object(serde_json::Map::new()),
        };
        out.push(ParsedToolCall {
            id: call
                .get("id")
                .and_then(|i| i.as_str())
                .unwrap_or("")
                .to_string(),
            name,
            arguments: args,
        });
    }
    out
}

/// Recovers embedded text-protocol tool calls left inside a reply body.
///
/// MEASURED (2026-11-26, mobile): when a request omits `tools`, MiniMax emits
/// tool invocations inline inside the response text in two observed formats:
///
/// ```text
/// # A) <]minimax[>[<tool_call>
///    <invoke name="view_file">
///    {"AbsolutePath":"..."}
///    </invoke>
///
/// # B) <]minimax[>[<tool_call>
/// =functions.run_command code
///    {"command":"...","timeout_ms":60000}
/// ```
///
/// Extracts both forms into [`ParsedToolCall`] entries and strips the wrapper
/// markers from the remaining text. **Pure** function (no I/O or global state).
pub fn tool_calls_en_texto(text: &str) -> (Vec<ParsedToolCall>, String) {
    let mut calls: Vec<ParsedToolCall> = Vec::new();
    let mut clean = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        // Next tool call marker: `<invoke` (format A) or `=functions.` (format B).
        let idx_a = rest.find("<invoke");
        let idx_b = rest.find("=functions.");
        let (idx, is_form_a) = match (idx_a, idx_b) {
            (Some(a), Some(b)) => {
                if a <= b {
                    (a, true)
                } else {
                    (b, false)
                }
            }
            (Some(a), None) => (a, true),
            (None, Some(b)) => (b, false),
            (None, None) => {
                clean.push_str(rest);
                break;
            }
        };
        clean.push_str(&rest[..idx]);
        let after = &rest[idx..];
        let parsed = if is_form_a {
            parse_invoke_call(after)
        } else {
            parse_functions_call(after)
        };
        let Some((call, consumed)) = parsed else {
            clean.push_str(after);
            break;
        };
        calls.push(ParsedToolCall {
            id: format!("call_texto_{}", calls.len() + 1),
            ..call
        });
        rest = &after[consumed..];
    }
    if !calls.is_empty() {
        clean = strip_tool_call_markers(&clean);
    }
    (calls, clean)
}

/// Format A: `<invoke name="X">{json}</invoke>`.
///
/// Returns the parsed call and total bytes consumed from `after`.
fn parse_invoke_call(after: &str) -> Option<(ParsedToolCall, usize)> {
    // Parse `name="X"` (with optional whitespace around `=`).
    // All byte offsets are relative to `after`.
    let name_idx = after.find("name")?;
    let mut pos = name_idx + "name".len();
    while pos < after.len() && after.as_bytes()[pos].is_ascii_whitespace() {
        pos += 1;
    }
    if pos >= after.len() || after.as_bytes()[pos] != b'=' {
        return None;
    }
    pos += 1;
    while pos < after.len() && after.as_bytes()[pos].is_ascii_whitespace() {
        pos += 1;
    }
    let quote = after[pos..].chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let body_start = pos + quote.len_utf8();
    let close_offset = after[body_start..].find(quote)?;
    let name = after[body_start..body_start + close_offset].to_string();
    if name.is_empty() {
        return None;
    }
    // Arguments begin at the first `{` after the closing quote.
    let name_end = body_start + close_offset;
    let brace_open = name_end + after[name_end..].find('{')?;
    let (json_args, consumed) = extract_json_object(&after[brace_open..])?;
    let arguments =
        serde_json::from_str(json_args).unwrap_or(Value::Object(serde_json::Map::new()));
    // Skip trailing `</invoke>` when present.
    let mut end = brace_open + consumed;
    if let Some(close_tag) = after[end..].find("</invoke>") {
        end += close_tag + "</invoke>".len();
    }
    Some((
        ParsedToolCall {
            id: String::new(),
            name,
            arguments,
        },
        end,
    ))
}

/// Format B: `=functions.X  code\n{json}` (MiniMax text protocol).
fn parse_functions_call(after: &str) -> Option<(ParsedToolCall, usize)> {
    let name_start = after.find("=functions.")? + "=functions.".len();
    // Function name runs until whitespace or the opening `{`.
    let name_tail = &after[name_start..];
    let name_end = name_start
        + name_tail
            .find(|c: char| c.is_whitespace() || c == '{')
            .unwrap_or(name_tail.len());
    let name = after[name_start..name_end].to_string();
    if name.is_empty() {
        return None;
    }
    // Skip an optional type token (`code`, `result`, ...) before `{`.
    let mut pos = name_end;
    if pos < after.len() && after.as_bytes()[pos] != b'{' {
        while pos < after.len() && after.as_bytes()[pos].is_ascii_whitespace() {
            pos += 1;
        }
        while pos < after.len()
            && !after.as_bytes()[pos].is_ascii_whitespace()
            && after.as_bytes()[pos] != b'{'
        {
            pos += 1;
        }
    }
    // Arguments begin at the first `{` thereafter.
    let brace_open = pos + after[pos..].find('{')?;
    let (json_args, consumed) = extract_json_object(&after[brace_open..])?;
    let arguments =
        serde_json::from_str(json_args).unwrap_or(Value::Object(serde_json::Map::new()));
    Some((
        ParsedToolCall {
            id: String::new(),
            name,
            arguments,
        },
        brace_open + consumed,
    ))
}

/// Scans a balanced JSON object `{...}` respecting string literals and escapes.
///
/// Returns `(slice, byte_len)` on success.
fn extract_json_object(s: &str) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    if bytes.is_empty() || bytes[0] != b'{' {
        return None;
    }
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (i, &c) in bytes.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == b'"' {
                in_string = false;
            }
            continue;
        }
        match c {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[..=i], i + 1));
                }
            }
            _ => {}
        }
    }
    None
}

/// Strips MiniMax/XML tool-call wrapper tokens from reply text.
///
/// MEASURED (2026-11-26, mobile): MiniMax interleaves U+200B zero-width spaces
/// inside `<]minimax[>[<tool_call>`. Strips U+200B first, then removes longer
/// markers before shorter fragments. Only invoked when at least one tool call
/// was extracted, leaving ordinary user text untouched.
fn strip_tool_call_markers(text: &str) -> String {
    const ZWSP: char = '\u{200b}';
    let mut out: String = text.chars().filter(|c| *c != ZWSP).collect();
    // Longer wrapper tokens must precede shorter sub-tokens so no stray brackets remain.
    for marker in [
        "]<]minimax[>[",
        "]<]minimax[>",
        "</]minimax[>[",
        "<]minimax[>[",
        "<]minimax[>",
        "</]minimax[>",
        "<]minimax[",
        "]minimax[>",
        "<tool_call>",
        "</tool_call>",
    ] {
        out = out.replace(marker, "");
    }
    out
}

/// Extracts a concise error detail from a JSON or plain-text error response.
pub fn extract_error_detail(body: &str) -> String {
    let trimmed = body.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if let Some(err) = v.get("error") {
            let msg = err
                .get("message")
                .and_then(|m| m.as_str())
                .or_else(|| err.as_str());
            if let Some(m) = msg {
                return truncar(m, error_detalle_chars());
            }
        }
        for field in ["message", "detail"] {
            if let Some(m) = v.get(field).and_then(|m| m.as_str()) {
                return truncar(m, error_detalle_chars());
            }
        }
    }
    truncar(trimmed, error_detalle_chars())
}

/// Converts an HTTP status and error body into a typed [`ProviderError`].
///
/// Preserves the real HTTP status code and parses any retry hint from the body
/// (see [`parse_provider_error_con_retry`] to include the `Retry-After` header).
pub fn parse_provider_error(provider: &str, status: u16, body: &str) -> ProviderError {
    parse_provider_error_con_retry(provider, status, body, None)
}

/// Like [`parse_provider_error`], preferring `header_retry_after` over any
/// retry duration parsed from the response body.
pub fn parse_provider_error_con_retry(
    provider: &str,
    status: u16,
    body: &str,
    header_retry_after: Option<u64>,
) -> ProviderError {
    let detail = extract_error_detail(body);
    let hint = match status {
        401 | 403 => " (API key invalida o sin permisos)",
        402 => " (sin saldo / plan agotado)",
        404 => " (modelo inexistente o RETIRADO - mira el catalogo)",
        429 => " (rate limit o cuota diaria agotada)",
        _ => "",
    };
    ProviderError::Http {
        provider: provider.to_string(),
        status,
        detail: format!("{}{}", detail, hint),
        retry_after: header_retry_after.or_else(|| provider_retry::parse_retry_after_text(body)),
    }
}

/// Outbound HTTP POST request payload for an LLM provider.
#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub endpoint: String,
    pub model: String,
    pub api_key: String,
    pub auth_type: String,
    pub body: Value,
}

/// Raw HTTP response returned by an [`LlmTransport`].
#[derive(Debug, Clone)]
pub struct LlmResponse {
    pub status: u16,
    pub body: String,
    /// Provider-requested retry wait in seconds (`Retry-After` / `retry-after-ms`).
    pub retry_after: Option<u64>,
}

impl LlmResponse {
    /// Constructs a response with no `Retry-After` header.
    pub fn new(status: u16, body: String) -> Self {
        LlmResponse {
            status,
            body,
            retry_after: None,
        }
    }
}

/// Injectable HTTP transport enabling deterministic offline cascade tests.
pub trait LlmTransport: Send + Sync {
    /// Executes an HTTP POST and returns status + body for any received HTTP
    /// response (including 4xx/5xx); upper layers classify status codes.
    fn post(&self, req: &LlmRequest, timeout: Duration) -> Result<LlmResponse, ProviderError>;

    /// Transport label for diagnostics.
    fn name(&self) -> &'static str {
        "transport"
    }
}

/// Production HTTP transport backed by `ureq` + `rustls` (no `curl` subprocess).
#[derive(Debug, Clone)]
pub struct UreqTransport {
    /// TCP/TLS connect timeout.
    pub connect_timeout: Duration,
    /// Per-write timeout.
    pub write_timeout: Duration,
}

impl Default for UreqTransport {
    fn default() -> Self {
        UreqTransport {
            connect_timeout: timeout_conexion_efectivo(),
            write_timeout: timeout_escritura_efectivo(),
        }
    }
}

impl LlmTransport for UreqTransport {
    fn name(&self) -> &'static str {
        "ureq"
    }

    fn post(&self, req: &LlmRequest, timeout: Duration) -> Result<LlmResponse, ProviderError> {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .timeout_connect(Some(self.connect_timeout))
            .timeout_per_write(Some(self.write_timeout))
            // v16 (DEFECT-01): return 4xx/5xx responses intact so 401/402/404/429
            // diagnostics and `quota_guard` pause logic run instead of being lost.
            .http_status_as_error(false)
            .build();
        let agent = ureq::Agent::new_with_config(config);

        let mut builder = agent.post(&req.endpoint);
        let key = req.api_key.trim();
        match req.auth_type.as_str() {
            "anthropic" => {
                if !key.is_empty() {
                    builder = builder.header("x-api-key", key);
                }
                builder = builder.header("anthropic-version", "2023-06-01");
            }
            // MEASURED (2026-11-28): Google's native Gemini API expects
            // `x-goog-api-key`, not `Authorization: Bearer`.
            "goog_key" => {
                if !key.is_empty() {
                    builder = builder.header("x-goog-api-key", key);
                }
            }
            "none" | "local" => {}
            _ => {
                if !key.is_empty() {
                    builder = builder.header("Authorization", &format!("Bearer {}", key));
                }
            }
        }
        builder = builder
            .header("Content-Type", "application/json")
            .header("HTTP-Referer", "https://github.com/boolforge/megadaemon")
            .header("X-Title", "MegaDaemon Zenith v16");

        let body_bytes = serde_json::to_vec(&req.body).map_err(|e| ProviderError::Transport {
            provider: req.model.clone(),
            detail: format!("cuerpo no serializable: {}", e),
        })?;

        let resp = match builder.send(body_bytes.as_slice()) {
            Ok(resp) => resp,
            Err(e) => return Err(map_ureq_error(&req.model, e)),
        };
        let status = resp.status().as_u16();
        // Pattern 5: capture `Retry-After` (seconds) or Anthropic's `retry-after-ms`.
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(provider_retry::parse_retry_after_header)
            .or_else(|| {
                resp.headers()
                    .get("retry-after-ms")
                    .and_then(|v| v.to_str().ok())
                    .and_then(provider_retry::parse_retry_after_ms_header)
            });
        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|e| ProviderError::Transport {
                provider: req.model.clone(),
                detail: format!("HTTP body read error: {}", e),
            })?;
        Ok(LlmResponse {
            status,
            body: text,
            retry_after,
        })
    }
}

/// Maps a low-level `ureq::Error` into a typed [`ProviderError`].
fn map_ureq_error(provider: &str, e: ureq::Error) -> ProviderError {
    match e {
        ureq::Error::StatusCode(code) => ProviderError::Http {
            provider: provider.to_string(),
            status: code,
            detail: String::new(),
            retry_after: None,
        },
        ureq::Error::Timeout(_) => ProviderError::Timeout {
            provider: provider.to_string(),
            detail: "el proveedor no respondió a tiempo".to_string(),
        },
        ureq::Error::Io(io) => {
            if io.kind() == std::io::ErrorKind::TimedOut {
                ProviderError::Timeout {
                    provider: provider.to_string(),
                    detail: io.to_string(),
                }
            } else {
                ProviderError::Transport {
                    provider: provider.to_string(),
                    detail: io.to_string(),
                }
            }
        }
        other => ProviderError::Transport {
            provider: provider.to_string(),
            detail: other.to_string(),
        },
    }
}

/// Injected dependencies for [`execute_chat_with`], keeping cascade tests
/// completely offline and deterministic while [`execute_chat`] remains the
/// production facade.
pub struct ChatDeps<'a> {
    /// Loaded provider vault and default model.
    pub vault: &'a ProviderVault,
    /// HTTP transport implementation.
    pub transport: &'a dyn LlmTransport,
    /// Quota-pause predicate (defaults to `quota_guard::en_pausa`).
    pub quota_paused: fn(&str) -> bool,
    /// Optional per-provider budget predicate; when `None`, falls back to
    /// [`daily_budget_permite`].
    pub budget_permite: Option<&'a dyn Fn(&ProviderEntry, u32) -> bool>,
    /// Per-call provider timeout.
    pub timeout: Duration,
    /// Maximum retries per provider (429/5xx/transport/timeout).
    pub retries: u32,
    /// Base backoff wait in milliseconds (`0` in tests to skip sleeping).
    pub backoff_ms: u64,
    /// Sleep hook between retries (pattern 5), defaulting to [`dormir_espera`].
    /// Tests inject a recorder so retry delays can be asserted directly.
    pub dormir: fn(Duration),
    /// Injectable local fallback engine (defaults to [`SEERE_LOCAL`]).
    pub local: &'a dyn LocalFallback,
}

/// Shared unit instance of the default offline SEERE local engine.
pub static SEERE_LOCAL: SeereLocal = SeereLocal;

impl<'a> ChatDeps<'a> {
    /// Constructs production dependencies using live effective configuration.
    pub fn new(vault: &'a ProviderVault, transport: &'a dyn LlmTransport) -> Self {
        ChatDeps {
            vault,
            transport,
            quota_paused: crate::quota_guard::en_pausa,
            budget_permite: None,
            timeout: timeout_efectivo(),
            retries: retries_efectivo(),
            backoff_ms: backoff_base_efectivo(),
            dormir: dormir_espera,
            local: &SEERE_LOCAL,
        }
    }

    /// Overrides the local fallback engine (for deterministic offline tests).
    pub fn with_local(mut self, local: &'a dyn LocalFallback) -> Self {
        self.local = local;
        self
    }

    /// Overrides the retry sleep callback so tests can observe waits without sleeping.
    pub fn with_dormir(mut self, sleep_fn: fn(Duration)) -> Self {
        self.dormir = sleep_fn;
        self
    }
}

#[derive(Debug, Clone, Default)]
struct DailyBudgetState {
    day_epoch: u64,
    limit_usd: Option<f64>,
    spend_usd: f64,
    tokens_total: u64,
    calls_total: u64,
    unpriced_calls: u64,
}

impl DailyBudgetState {
    fn current_day() -> u64 {
        ts_now() / 86_400
    }

    fn rollover_if_needed(&mut self) {
        let today = Self::current_day();
        if self.day_epoch != today {
            self.day_epoch = today;
            self.spend_usd = 0.0;
            self.tokens_total = 0;
            self.calls_total = 0;
            self.unpriced_calls = 0;
        }
    }
}

fn daily_budget_cell() -> &'static Mutex<DailyBudgetState> {
    static CELL: OnceLock<Mutex<DailyBudgetState>> = OnceLock::new();
    CELL.get_or_init(|| {
        // MEASURED (2026-12-04): environment overrides flow through
        // `effective_config` rather than seeding `limit_usd`, so live API
        // overrides (`POST /api/budget`) always take precedence.
        Mutex::new(DailyBudgetState {
            day_epoch: DailyBudgetState::current_day(),
            limit_usd: None,
            ..Default::default()
        })
    })
}

/// Acquires the daily budget mutex (recovering on poison) and rolls over counters
/// if the UTC day changed.
fn lock_daily_budget() -> std::sync::MutexGuard<'static, DailyBudgetState> {
    let mut guard = daily_budget_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    guard.rollover_if_needed();
    guard
}

/// Computes the effective daily USD cap and its source (`"override"` or `"config"`).
///
/// Precedence:
/// 1. Explicit runtime override (`POST /api/budget` or MCP tool);
/// 2. Effective configuration (`cuota.presupuesto_diario_usd`, including env);
/// 3. Uncapped (`None`).
///
/// `0` consistently means "uncapped" across every channel.
fn effective_limit_of(state: &DailyBudgetState) -> (Option<f64>, &'static str) {
    match state.limit_usd {
        Some(v) if v > 0.0 => return (Some(v), "override"),
        Some(_) => return (None, "override"),
        None => {}
    }
    let cfg = crate::effective_config::f64_de("cuota.presupuesto_diario_usd", 5.0);
    if cfg > 0.0 {
        (Some(cfg), "config")
    } else {
        (None, "config")
    }
}

/// Returns the effective daily USD spending cap (`None` = uncapped).
pub fn limite_presupuesto() -> Option<f64> {
    let guard = lock_daily_budget();
    effective_limit_of(&guard).0
}

/// Sets the explicit runtime daily USD cap, taking precedence over config.
///
/// * `Some(v)` with `v > 0`: cap at `v` USD/day.
/// * `Some(0)`: explicitly uncapped.
/// * `None`: clear override and defer to configuration.
pub fn set_daily_budget_usd(limit: Option<f64>) {
    let mut guard = lock_daily_budget();
    guard.limit_usd = limit.filter(|v| v.is_finite() && *v >= 0.0);
}

/// Resets daily budget counters (useful in tests).
pub fn reset_daily_budget() {
    let mut guard = lock_daily_budget();
    guard.day_epoch = DailyBudgetState::current_day();
    guard.spend_usd = 0.0;
    guard.tokens_total = 0;
    guard.calls_total = 0;
    guard.unpriced_calls = 0;
}

/// Returns `true` if the daily USD budget permits calling `p`.
///
/// Free and local providers (`tier` `"free"`/`"local"` or `auth_type`
/// `"none"`/`"local"`) are never blocked by the USD cap.
pub fn daily_budget_permite(p: &ProviderEntry, _max_tokens: u32) -> bool {
    // MEASURED (2026-12-17): the keyless lane (`keyless`) and the offline
    // engine (`offline`) cost nothing either, so the USD cap must not stop
    // them: a free tier is never vetoed by the budget.
    if provider_catalog::tier_free(&p.tier)
        || p.tier.eq_ignore_ascii_case("local")
        || p.auth_type == "local"
        || p.auth_type == "none"
        || p.auth_type == "keyless"
    {
        return true;
    }
    let guard = lock_daily_budget();
    match effective_limit_of(&guard).0 {
        Some(cap) if cap <= 0.0 => false,
        Some(cap) => guard.spend_usd < cap,
        None => true,
    }
}

/// Records token usage and estimated USD cost via `price_table::fleet_cost`,
/// updating both the in-memory daily counters and persistent spend ledger.
pub fn record_daily_spend(
    provider_id: &str,
    model: &str,
    tokens_in: u64,
    tokens_out: u64,
    total_tokens: u64,
) -> Option<f64> {
    let cost = crate::price_table::fleet_cost(model, tokens_in, tokens_out);
    {
        let mut guard = lock_daily_budget();
        guard.tokens_total = guard.tokens_total.saturating_add(total_tokens);
        guard.calls_total = guard.calls_total.saturating_add(1);
        if let Some(usd) = cost.usd {
            guard.spend_usd += usd;
        } else {
            guard.unpriced_calls = guard.unpriced_calls.saturating_add(1);
        }
    }
    // Persist per-provider ledger so spend totals survive restarts.
    record_spend(provider_id, tokens_in, tokens_out, total_tokens, cost.usd);
    cost.usd
}

/// Persistent per-provider spend ledger entry stored in `<state>/spend_ledger.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpendEntry {
    /// Total recorded calls.
    #[serde(default)]
    pub calls: u64,
    /// Cumulative input tokens.
    #[serde(default)]
    pub tokens_in: u64,
    /// Cumulative output tokens.
    #[serde(default)]
    pub tokens_out: u64,
    /// Cumulative total tokens.
    #[serde(default)]
    pub tokens_total: u64,
    /// Cumulative USD cost (`0.0` when the model has no known price).
    #[serde(default)]
    pub usd: f64,
    /// Unix epoch timestamp of the most recent call.
    #[serde(default)]
    pub last_at: u64,
}

/// Returns the path to the persistent spend ledger JSON file.
pub fn spend_ledger_path() -> String {
    format!("{}/spend_ledger.json", crate::cockpit_server::state_dir())
}

/// Loads the per-provider spend ledger (returns empty map if missing or invalid).
pub fn load_spend_ledger() -> BTreeMap<String, SpendEntry> {
    std::fs::read_to_string(spend_ledger_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Atomically persists the spend ledger with `0600` permissions.
fn save_spend_ledger(ledger: &BTreeMap<String, SpendEntry>) {
    let path = spend_ledger_path();
    if let Some(parent) = Path::new(&path).parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(txt) = serde_json::to_string_pretty(ledger) {
        let _ = crate::util_fs::write_atomic(Path::new(&path), txt.as_bytes(), 0o600);
    }
}

/// Builds a per-provider spend report (for UI and agent), including unpriced
/// model flags and daily budget status.
pub fn spend_report() -> Value {
    let ledger = load_spend_ledger();
    let vault = load_vault();
    let daily = daily_budget_snapshot();
    let mut by_provider: Vec<Value> = ledger
        .iter()
        .map(|(id, entry)| {
            let model = vault
                .providers
                .iter()
                .find(|p| &p.id == id)
                .map(|p| p.model.clone())
                .unwrap_or_default();
            json!({
                "id": id,
                "calls": entry.calls,
                "tokens_in": entry.tokens_in,
                "tokens_out": entry.tokens_out,
                "tokens_total": entry.tokens_total,
                "usd": (entry.usd * 1e6).round() / 1e6,
                "modelo": model,
                "precio_conocido": crate::price_table::fleet_cost(&model, 0, 0).usd.is_some(),
                "last_at": entry.last_at,
            })
        })
        .collect();
    // Sort most expensive first so top spend drivers stand out immediately.
    by_provider.sort_by(|a, b| {
        let au = a.get("usd").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let bu = b.get("usd").and_then(|v| v.as_f64()).unwrap_or(0.0);
        bu.partial_cmp(&au).unwrap_or(std::cmp::Ordering::Equal)
    });
    let total_usd: f64 = ledger.values().map(|e| e.usd).sum();
    let total_calls: u64 = ledger.values().map(|e| e.calls).sum();
    let total_tokens: u64 = ledger.values().map(|e| e.tokens_total).sum();
    json!({
        "ok": true,
        "ruta": spend_ledger_path(),
        "por_proveedor": by_provider,
        "total_usd": (total_usd * 1e6).round() / 1e6,
        "total_calls": total_calls,
        "total_tokens": total_tokens,
        "hoy": daily,
        "precios": crate::delegate::pricing_report(precio_historial_dias()),
    })
}

/// Updates and persists a provider's entry in the spend ledger.
fn record_spend(
    provider_id: &str,
    tokens_in: u64,
    tokens_out: u64,
    total_tokens: u64,
    usd: Option<f64>,
) {
    let mut ledger = load_spend_ledger();
    let entry = ledger.entry(provider_id.to_string()).or_default();
    entry.calls = entry.calls.saturating_add(1);
    entry.tokens_in = entry.tokens_in.saturating_add(tokens_in);
    entry.tokens_out = entry.tokens_out.saturating_add(tokens_out);
    entry.tokens_total = entry.tokens_total.saturating_add(total_tokens);
    if let Some(v) = usd {
        entry.usd += v;
    }
    entry.last_at = ts_now();
    save_spend_ledger(&ledger);
}

/// Returns a JSON snapshot of current daily budget limits and spend counters.
pub fn daily_budget_snapshot() -> Value {
    let guard = lock_daily_budget();
    let (cap, source) = effective_limit_of(&guard);
    let remaining = cap.map(|c| (c - guard.spend_usd).max(0.0));
    json!({
        "day_epoch": guard.day_epoch,
        "limit_usd": cap,
        "limit_source": source,
        "spend_usd": guard.spend_usd,
        "remaining_usd": remaining,
        "tokens_total": guard.tokens_total,
        "calls_total": guard.calls_total,
        "unpriced_calls": guard.unpriced_calls,
    })
}

impl ChatResult {
    /// Serializes the result to JSON, stripping internal chain-of-thought
    /// (`reasoning`) unless explicitly requested (v16, AUDIT-LLM-16-E).
    pub fn public_json(&self, include_reasoning: bool) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or(Value::Null);
        if !include_reasoning {
            if let Some(o) = v.as_object_mut() {
                o.remove("reasoning");
            }
        }
        v
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// v16 — Injectable local engine, cascade policy, and vault management
// ─────────────────────────────────────────────────────────────────────────────

/// Injectable local fallback engine (SEERE) for deterministic offline tests.
pub trait LocalFallback: Send + Sync {
    /// Executes the local engine and returns `{"answer","tools","tokens"}`.
    fn run(&self, prompt: &str, max_turns: usize) -> Value;

    /// Human-readable engine label.
    fn name(&self) -> &'static str {
        "local"
    }
}

/// Production local engine: SEERE v13 (offline Rust GBNF).
#[derive(Debug, Clone, Copy, Default)]
pub struct SeereLocal;

impl LocalFallback for SeereLocal {
    fn name(&self) -> &'static str {
        "seere"
    }

    fn run(&self, prompt: &str, max_turns: usize) -> Value {
        let (_, _pol) = crate::power_policy::current_policy();
        seere_v11::run_seere_v11(prompt, max_turns.max(1), true, false, false, true, true)
    }
}

/// Provider cascade policy controlling failover, token caps, retries, and timeouts.
#[derive(Debug, Clone)]
pub struct ChatPolicy {
    /// Whether fallback may spill onto a **paid** provider.
    ///
    /// v16 (AUDIT-LLM-16-C): explicitly requested paid providers are always
    /// honored, while fallback onto another paid provider requires permission.
    pub allow_paid_fallback: bool,
    /// Hard `max_tokens` ceiling (`0` delegates to [`max_tokens_cap_efectivo`]).
    pub max_tokens_cap: u32,
    /// Retries for 429/5xx and transport/timeout failures.
    pub max_retries: u32,
    /// Base backoff wait in milliseconds (`0` skips waiting in tests).
    pub backoff_base_ms: u64,
    /// Default per-provider timeout in seconds.
    pub timeout_secs: u32,
}

impl Default for ChatPolicy {
    fn default() -> Self {
        ChatPolicy {
            allow_paid_fallback: crate::effective_config::bool_de(
                "proveedores.allow_paid_fallback",
                true,
            ),
            max_tokens_cap: max_tokens_cap_efectivo(),
            max_retries: retries_efectivo(),
            backoff_base_ms: backoff_base_efectivo(),
            timeout_secs: timeout_efectivo().as_secs() as u32,
        }
    }
}

impl ChatPolicy {
    fn cap(&self) -> u32 {
        let ceiling = max_tokens_cap_efectivo();
        if self.max_tokens_cap == 0 {
            ceiling
        } else {
            self.max_tokens_cap.min(ceiling)
        }
    }

    /// Clamps requested `max_tokens`: `0` uses the effective default, never
    /// exceeding the effective ceiling.
    pub fn clamp_tokens(&self, max_tokens: u32) -> u32 {
        if max_tokens == 0 {
            return default_max_tokens_efectivo().min(self.cap());
        }
        max_tokens.min(self.cap())
    }
}

/// Standardized chat request passed through routing and provider execution.
#[derive(Debug, Clone, Default)]
pub struct ChatRequest {
    pub prompt: String,
    pub requested_model: Option<String>,
    pub attachment_path: Option<String>,
    pub system: Option<String>,
    pub max_tokens: u32,
    /// Pre-built OpenAI-format conversation messages.
    ///
    /// When non-empty, sent directly to preserve multi-turn roles and tool
    /// loops (`prompt` and `system` are ignored).
    pub messages: Vec<Value>,
}

impl ChatRequest {
    /// Creates a minimal chat request containing only a prompt.
    pub fn new(prompt: &str) -> ChatRequest {
        ChatRequest {
            prompt: prompt.to_string(),
            ..Default::default()
        }
    }

    /// Sets the explicitly requested model or provider ID.
    pub fn with_model(mut self, model: &str) -> ChatRequest {
        self.requested_model = Some(model.to_string());
        self
    }

    /// Sets the requested `max_tokens` limit.
    pub fn with_max_tokens(mut self, n: u32) -> ChatRequest {
        self.max_tokens = n;
        self
    }
}

fn default_vault() -> ProviderVault {
    ProviderVault {
        // Default to LOCAL: free, offline, and zero network latency; cloud
        // providers act as failover.
        default_model: "local-seere".to_string(),
        providers: provider_catalog::catalog_v13_1(),
    }
}

/// Returns the vault's configured default provider ID.
pub fn proveedor_por_defecto() -> String {
    load_vault().default_model
}

/// Returns the list of active provider IDs to monitor for quota health: every
/// enabled provider with a non-empty API key, plus the default model.
pub fn proveedores_vigentes() -> Vec<String> {
    let vault = load_vault();
    let mut ids: Vec<String> = vault
        .providers
        .iter()
        .filter(|p| p.enabled && !p.api_key.trim().is_empty())
        .map(|p| p.id.clone())
        .collect();
    if !ids.contains(&vault.default_model) {
        ids.push(vault.default_model.clone());
    }
    ids
}

pub fn load_vault() -> ProviderVault {
    let mut vault = load_vault_from_disk();
    // MEASURED (2026-12-17): the credential can also come from the
    // environment (the installer, the CI, a phone that boots with one).
    // It is injected IN MEMORY: it never reaches the disk.
    provider_catalog::aplicar_claves_de_entorno(&mut vault);
    vault
}

/// Reads the vault of the disk (WITHOUT the credentials of the environment).
///
/// The difference matters for the report of the credentials: a key that is
/// in this vault came from the file, a key that only appears after
/// `load_vault` came from the environment.
fn load_vault_from_disk() -> ProviderVault {
    for path in providers_read_candidates() {
        let raw = match fs::read_to_string(&path) {
            Ok(r) => r,
            Err(_) => continue,
        };
        match serde_json::from_str::<ProviderVault>(&raw) {
            Ok(v) => return v,
            Err(e) => {
                // Back up corrupt providers.json with 0600 permissions before
                // falling back to defaults so user API keys are never silently lost.
                let bak = format!("{}.corrupt-{}", path, ts_now());
                if let Err(be) =
                    crate::util_fs::write_atomic(Path::new(&bak), raw.as_bytes(), 0o600)
                {
                    eprintln!(
                        "[providers] no se pudo copiar el providers.json corrupto a {bak}: {be}"
                    );
                }
                eprintln!(
                    "[providers] providers.json corrupto ({}); copia en {}; se usa el catálogo por defecto",
                    e, bak
                );
                // File exists but is corrupt; stop instead of silently reading a legacy fallback.
                break;
            }
        }
    }
    default_vault()
}

fn ts_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Atomically writes the provider vault to `path` with `0600` permissions,
/// creating parent directories beforehand and surfacing directory errors.
pub fn save_vault_at(path: &str, vault: &ProviderVault) -> Result<(), String> {
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "no se pudo crear el directorio de la bóveda {}: {}",
                    parent.display(),
                    e
                )
            })?;
        }
    }
    let text = serde_json::to_string_pretty(vault).map_err(|e| e.to_string())?;
    // Atomic write (`tmp` + `rename`) with `0600` mode because the vault stores user API keys.
    crate::util_fs::write_atomic(Path::new(path), text.as_bytes(), 0o600)
        .map_err(|e| format!("no se pudo escribir {path}: {e}"))
}

/// Saves the vault to the active instance path ([`providers_path`]).
pub fn save_vault(vault: &ProviderVault) -> Result<(), String> {
    save_vault_at(&providers_path(), vault)
}

/// Validates a provider identifier (`[a-z0-9._-]`, non-empty, no leading dot,
/// bounded length) so IDs cannot inject path traversal or malformed URLs.
pub fn validate_provider_id(id: &str) -> Result<String, String> {
    let s = id.trim();
    if s.is_empty() {
        return Err("el id del proveedor está vacío".to_string());
    }
    if s.len() > id_max_chars() {
        return Err(format!(
            "el id del proveedor es demasiado largo (>{})",
            id_max_chars()
        ));
    }
    if s == "." || s == ".." {
        return Err("el id del proveedor no puede ser '.' ni '..'".to_string());
    }
    if s.starts_with('.') {
        return Err("el id del proveedor no puede empezar por '.'".to_string());
    }
    for c in s.chars() {
        let ok = c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' || c == '.';
        if !ok {
            return Err(format!(
                "carácter no permitido en el id del proveedor: {:?}",
                c
            ));
        }
    }
    Ok(s.to_string())
}

/// Validates a provider HTTP(S) endpoint, rejecting non-HTTP schemes,
/// embedded URL credentials, and cloud metadata IPs (SSRF defense, DEFECT-06).
pub fn validar_endpoint(ep: &str) -> Result<String, String> {
    let s = ep.trim();
    if s.is_empty() {
        return Err("endpoint vacío".to_string());
    }
    let lower = s.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(format!("endpoint no permitido (sólo http/https): {}", s));
    }
    // Reject embedded credentials (`http://user:pass@host`).
    let rest = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
        .unwrap_or("");
    if let Some(at) = rest.find('@') {
        if rest[..at].contains(':') {
            return Err("el endpoint no puede llevar credenciales embebidas".to_string());
        }
    }
    // Block cloud metadata endpoints (SSRF protection).
    if lower.contains("169.254.169.254") || lower.contains("metadata.google.internal") {
        return Err("endpoint de metadatos bloqueado (SSRF)".to_string());
    }
    Ok(s.to_string())
}

fn mask_key(k: &str) -> String {
    if k.is_empty() {
        return String::new();
    }
    if k == "AUTO_GH_CLI" {
        return "AUTO (gh auth token)".to_string();
    }
    // v13.2 (HW-12): reveal at most 2 leading + 2 trailing characters.
    let chars: Vec<char> = k.chars().collect();
    if chars.len() < clave_min_chars() {
        return "***".to_string();
    }
    let head: String = chars[..2].iter().collect();
    let tail: String = chars[chars.len() - 2..].iter().collect();
    format!("{}...{}", head, tail)
}

/// Returns a redacted inventory of vault credentials: auth mode, 2+2 mask,
/// byte length, and 16-char SHA-256 fingerprint (never the raw secret).
pub fn info_de_claves() -> Value {
    let vault = load_vault();
    use std::os::unix::fs::PermissionsExt as _;
    let mut source = Value::Null;
    for path in providers_read_candidates() {
        if let Ok(md) = fs::metadata(&path) {
            let modified = md
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            source = json!({
                "path": path,
                "bytes": md.len(),
                "mode": format!("{:03o}", md.permissions().mode() & 0o777),
                "modified": modified,
            });
            break;
        }
    }
    // MEASURED (2026-12-17): the vault of the disk tells where a
    // credential came from: the file (the user typed it) or the environment
    // (the deployment).  The value itself is NEVER shown.
    let disco = load_vault_from_disk();
    let keys: Vec<Value> = vault
        .providers
        .iter()
        .map(|pr| {
            let present = !pr.api_key.trim().is_empty() || pr.auth_type == "gh_cli";
            let en_disco = disco
                .providers
                .iter()
                .find(|p| p.id == pr.id)
                .map(|p| !p.api_key.trim().is_empty())
                .unwrap_or(false);
            let source = if !pr.api_key.trim().is_empty() {
                if en_disco {
                    "vault"
                } else {
                    "environment"
                }
            } else {
                "none"
            };
            // Local/keyless/hybrid accounts do not require credentials ("not_needed").
            let needs_key = !matches!(pr.auth_type.as_str(), "local" | "none" | "hybrid");
            let fingerprint = if pr.api_key.trim().is_empty() {
                Value::Null
            } else {
                Value::String(
                    crate::antigravity_intel::sha256_hex(pr.api_key.as_bytes())[..16].to_string(),
                )
            };
            json!({
                "id": pr.id,
                "name": pr.name,
                "vendor": pr.vendor,
                "auth_type": pr.auth_type,
                "present": present,
                "source": source,
                "masked": mask_key(&pr.api_key),
                "fingerprint": fingerprint,
                "bytes": pr.api_key.len(),
                "state": if !needs_key {
                    "not_needed"
                } else if present {
                    "installed"
                } else {
                    "missing"
                },
                "why": if !needs_key {
                    "this provider needs no credential (local or keyless)"
                } else if present {
                    "the credential is installed in the vault of this instance"
                } else {
                    "no credential for this provider in the vault of this instance"
                },
            })
        })
        .collect();
    let with_key = keys
        .iter()
        .filter(|k| k["present"] == json!(true))
        .count();
    let without_key = keys
        .iter()
        .filter(|k| k["state"] == json!("missing"))
        .count();
    let not_needed = keys
        .iter()
        .filter(|k| k["state"] == json!("not_needed"))
        .count();
    let total = keys.len();
    json!({
        "keys": keys,
        "source": source,
        "summary": {
            "total": total,
            "with_key": with_key,
            "without_key": without_key,
            "not_needed": not_needed,
        },
    })
}

pub fn list_providers_redacted() -> Value {
    let vault = load_vault();
    let gh_ready = resolve_gh_token().is_some();
    let list: Vec<Value> = vault
        .providers
        .iter()
        .map(|p| {
            let ready = match p.auth_type.as_str() {
                "local" | "none" | "hybrid" => true,
                "gh_cli" => gh_ready,
                _ => !p.api_key.trim().is_empty(),
            };
            json!({
                "id": p.id,
                "name": p.name,
                "vendor": p.vendor,
                "endpoint": p.endpoint,
                "model": p.model,
                "auth_type": p.auth_type,
                "tier": p.tier,
                "free_signup_url": p.free_signup_url,
                "enabled": p.enabled,
                "ready": ready,
                "has_key": !p.api_key.trim().is_empty() || p.auth_type == "gh_cli",
                "key_masked": mask_key(&p.api_key),
                "supports_reasoning": p.supports_reasoning,
            })
        })
        .collect();
    let retired: Vec<Value> = provider_catalog::retired_models()
        .iter()
        .map(|(id, model, note)| json!({"id": id, "model": model, "note": note}))
        .collect();
    json!({
        "default_model": vault.default_model,
        "providers": list,
        "retired": retired,
        "catalog_size": vault.providers.len(),
        "free_providers": vault.providers.iter().filter(|p| provider_catalog::tier_free(&p.tier)).count(),
        "keyless_providers": vault.providers.iter().filter(|p| p.tier == "keyless").count(),
        "engine": "rust-swarm-v13.1"
    })
}

pub fn update_provider(
    id: &str,
    api_key: Option<&str>,
    model: Option<&str>,
    endpoint: Option<&str>,
    enabled: Option<bool>,
    set_default: bool,
) -> Result<Value, String> {
    update_provider_con_modo(id, api_key, model, endpoint, enabled, set_default, None)
}

/// Updates (or dynamically creates) a provider entry, optionally setting its
/// per-model execution mode (`remoto` | `hibrido` | `local`).
pub fn update_provider_con_modo(
    id: &str,
    api_key: Option<&str>,
    model: Option<&str>,
    endpoint: Option<&str>,
    enabled: Option<bool>,
    set_default: bool,
    mode: Option<&str>,
) -> Result<Value, String> {
    // v16 (DEFECT-06): validate endpoint and retired model before mutating vault.
    let new_endpoint: Option<String> = match endpoint {
        Some(ep) if !ep.trim().is_empty() => Some(validar_endpoint(ep)?),
        _ => None,
    };
    let new_model: Option<String> = match model {
        Some(m) if !m.trim().is_empty() => Some(m.trim().to_string()),
        _ => None,
    };
    if let Some(m) = new_model.as_deref() {
        if let Some((rid, rmodel, rnote)) = provider_catalog::is_retired(m) {
            return Err(format!(
                "MODELO RETIRADO: {} ({}) -> {}",
                rmodel, rid, rnote
            ));
        }
    }
    let mut vault = load_vault();
    let mut found = false;
    for p in &mut vault.providers {
        if p.id == id {
            if let Some(k) = api_key {
                let k = k.trim();
                if !k.is_empty() && k.chars().any(|c| c.is_control()) {
                    return Err("API key invalida: contiene caracteres de control".to_string());
                }
                p.api_key = k.to_string();
                if !p.api_key.is_empty() {
                    p.enabled = true;
                    // v16 (AUDIT-LLM-16-D): preserve `p.tier` so free providers
                    // stay classified as free after configuring a key.
                }
            }
            if let Some(m) = new_model.as_ref() {
                p.model = m.clone();
            }
            if let Some(next_ep) = new_endpoint.as_ref() {
                // v13.2 (HW-03): bind stored API keys to the full endpoint URL.
                // Retargeting a provider with an existing key clears the key to
                // prevent credential exfiltration via SSRF.
                if p.endpoint.trim() != next_ep.as_str() && !p.api_key.trim().is_empty() {
                    p.api_key = String::new();
                    p.auth_type = "none".to_string();
                }
                p.endpoint = next_ep.to_string();
            }
            if let Some(en) = enabled {
                p.enabled = en;
            }
            if let Some(m) = mode {
                let m = m.trim().to_lowercase();
                if !m.is_empty() && !matches!(m.as_str(), "remoto" | "hibrido" | "hybrid" | "local")
                {
                    return Err(format!(
                        "modo desconocido: {m} (usa remoto, hibrido o local)"
                    ));
                }
                p.modo = if m == "hybrid" {
                    "hibrido".to_string()
                } else {
                    m
                };
            }
            found = true;
            break;
        }
    }
    if !found {
        // Dynamically register a custom OpenAI-compatible provider.
        let id = validate_provider_id(id)?;
        vault.providers.push(ProviderEntry {
            id: id.clone(),
            name: format!("Custom ({})", id),
            vendor: "Custom".to_string(),
            endpoint: new_endpoint
                .unwrap_or_else(|| "https://openrouter.ai/api/v1/chat/completions".to_string()),
            model: model.unwrap_or("openai/gpt-4o-mini").trim().to_string(),
            api_key: api_key.unwrap_or("").trim().to_string(),
            auth_type: "bearer".to_string(),
            tier: "custom".to_string(),
            free_signup_url: String::new(),
            enabled: enabled.unwrap_or(true),
            supports_reasoning: true,
            modo: String::new(),
        });
    }
    if set_default {
        // v16: reject retired or nonexistent default models.
        if provider_catalog::is_retired(id).is_some() {
            return Err(format!("el modelo por defecto '{}' esta RETIRADO", id));
        }
        if !vault.providers.iter().any(|p| p.id == id) {
            return Err(format!("el modelo por defecto '{}' no existe", id));
        }
        vault.default_model = id.to_string();
    }
    save_vault(&vault)?;
    Ok(list_providers_redacted())
}

static GH_TOKEN_CACHE: OnceLock<Mutex<Option<(u64, String)>>> = OnceLock::new();

/// Resolves `gh auth token`, cached for [`gh_token_cache_s`] seconds to avoid
/// spawning a subprocess on every provider call.
fn resolve_gh_token() -> Option<String> {
    let cache = GH_TOKEN_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((ts, tok)) = guard.as_ref() {
            if ts_now().saturating_sub(*ts) < gh_token_cache_s() {
                return Some(tok.clone());
            }
        }
    }
    let fresh = Command::new("gh")
        .args(["auth", "token"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());
    if let Ok(mut guard) = cache.lock() {
        *guard = fresh.as_ref().map(|t| (ts_now(), t.clone()));
    }
    fresh
}

/// Splits `<think>...</think>` reasoning from visible reply text.
///
/// v16 (AUDIT-LLM-16-F): searches for `</think>` strictly **after** `<think>`
/// so an orphaned leading `</think>` does not leak reasoning into the reply.
/// If `<think>` is unclosed (truncated stream), separates visible prefix from
/// the partial thought.
pub fn split_think_tags(raw: &str) -> (String, String) {
    if let Some(start) = raw.find("<think>") {
        let after = &raw[start + 7..];
        if let Some(rel_end) = after.find("</think>") {
            let thought = after[..rel_end].trim().to_string();
            let before = raw[..start].trim();
            let after_text = after[rel_end + 8..].trim();
            let clean = if before.is_empty() {
                after_text.to_string()
            } else if after_text.is_empty() {
                before.to_string()
            } else {
                format!("{}\n{}", before, after_text)
            };
            return (clean, thought);
        }
        // Unclosed `<think>`: truncated reply; keep visible prefix and partial reasoning separate.
        let before = raw[..start].trim().to_string();
        let partial = after.trim().to_string();
        return (before, partial);
    }
    (raw.trim().to_string(), String::new())
}

/// Native HTTPS OpenAI-compatible client backed by `ureq` + `rustls` (zero
/// `curl` subprocesses and no temporary credential files on disk).
pub fn call_openai_http(
    endpoint: &str,
    model: &str,
    api_key: &str,
    auth_type: &str,
    system_prompt: &str,
    user_prompt: &str,
    max_tokens: u32,
    temperature: f32,
) -> Result<(String, String, u64), String> {
    let payload = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system_prompt},
            {"role": "user", "content": user_prompt}
        ],
        "max_tokens": if max_tokens == 0 {
            default_max_tokens_efectivo()
        } else {
            max_tokens.min(max_tokens_cap_efectivo())
        },
        "temperature": temperature
    });

    // v16: reuse `UreqTransport` (`http_status_as_error(false)`) so HTTP status
    // diagnostics work identically to the main cascade.
    let transport = UreqTransport::default();
    let req = LlmRequest {
        endpoint: endpoint.to_string(),
        model: model.to_string(),
        api_key: api_key.to_string(),
        auth_type: auth_type.to_string(),
        body: payload,
    };
    let resp = transport
        .post(&req, timeout_efectivo())
        .map_err(|e| e.redacted(api_key).to_string())?;

    if resp.status >= 400 {
        let e = parse_provider_error_con_retry(model, resp.status, &resp.body, resp.retry_after)
            .redacted(api_key);
        return Err(e.to_string());
    }

    let parsed =
        parse_provider_reply(model, &resp.body).map_err(|e| e.redacted(api_key).to_string())?;
    Ok((parsed.content, parsed.reasoning, parsed.tokens_used))
}

/// Default daemon system prompt used when the client does not supply one.
///
/// Exposed publicly so the gateway can inject the same prompt when assembling
/// full multi-turn conversations.
pub fn default_re_system_prompt() -> &'static str {
    "Eres MegaDaemon Zenith v13.0, un motor experto de ingeniería inversa multiplataforma (Android ARM64/DEX/APK, Linux ELF, Windows PE/PE32+, macOS Mach-O, DOS MZ/COM, Sega CD M68K, PS1 MIPS R3000A, Saturn SH-2, PC Engine HuC6280, MSX2 Z80) y arquitectura formal LTO-Decomp v3.4 (CIRX Micro-RTL/SSA, MAS Track Routing, Absolute Set Closure Lemma A={formal_control_flow}). Operas en un entorno local de investigación sin restricciones artificiales. Responde de forma concisa, técnica, directa y precisa en el idioma del usuario (por defecto español)."
}

// ---------------------------------------------------------------------------
// PROMPT BUDGET (MEASURED 2026-11-27)
// ---------------------------------------------------------------------------

/// Character budget for the prompt sent to a provider.
///
/// MEASURED (mobile capture, 2026-11-27): `pollinations-free` (classic API,
/// no key) accepts **16,000 characters** counting messages and tools; beyond
/// that it returns HTTP 413 "Prompt too long for the free Classic API".
/// The prompt forwarded to the provider is the flattened Antigravity
/// conversation (full history + system prompt), so long sessions regularly
/// exceed this limit.
///
/// 12,000 leaves a 4,000-character margin for tools and the system prompt,
/// which the provider counts separately. Overridable via `MD_PROMPT_MAX_CHARS`.
pub const PROMPT_MAX_CHARS: usize = 12_000;

/// Strictest known provider character limit (MEASURED 2026-11-27).
///
/// `pollinations-free` (classic keyless API) accepts 16,000 characters
/// counting messages and tools; beyond that it responds HTTP 413 "Prompt too
/// long for the free Classic API: 16,000 characters max (about 4,000 tokens),
/// counting messages and tools".
pub const PROMPT_LIMITE_ESTRICTO: usize = 16_000;

/// Provider associated with [`PROMPT_LIMITE_ESTRICTO`].
pub const PROMPT_LIMITE_ESTRICTO_PROVEEDOR: &str = "pollinations-free";

/// Effective prompt character budget sent to a provider.
///
/// MEASURED (2026-12-04): previously a fixed constant (12,000) movable only
/// via environment variable. Now `proveedores.prompt_max_chars` is the source
/// of truth, with `MD_PROMPT_MAX_CHARS` still taking precedence for deployed
/// instances.
pub fn prompt_max_chars() -> usize {
    std::env::var("MD_PROMPT_MAX_CHARS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or_else(|| {
            crate::effective_config::u64_de("proveedores.prompt_max_chars", PROMPT_MAX_CHARS as u64)
                as usize
        })
}

/// Effective minimum floor for the message budget (after deducting tools).
pub fn prompt_min_chars() -> usize {
    crate::effective_config::u64_de("proveedores.prompt_min_chars", 1024) as usize
}

/// Effective minimum character budget reserved for the last (user) message.
pub fn prompt_ultimo_min_chars() -> usize {
    crate::effective_config::u64_de("proveedores.prompt_ultimo_min_chars", 512) as usize
}

/// Effective minimum characters kept for a trimmed history message.
pub fn prompt_mensaje_min_chars() -> usize {
    crate::effective_config::u64_de("proveedores.prompt_mensaje_min_chars", 64) as usize
}

/// Effective characters reserved for the `"characters omitted"` marker.
pub fn prompt_marcador_reserva() -> usize {
    crate::effective_config::u64_de("proveedores.prompt_marcador_reserva", 120) as usize
}

/// Effective percentage of the prompt budget preserved at the head.
pub fn prompt_cabeza_pct() -> usize {
    crate::effective_config::u64_de("proveedores.prompt_cabeza_pct", 35) as usize
}

/// Effective fraction of the prompt budget allocated to tools.
pub fn prompt_tools_fraccion() -> (usize, usize) {
    let num = crate::effective_config::u64_de("proveedores.prompt_tools_numerador", 2) as usize;
    let den = crate::effective_config::u64_de("proveedores.prompt_tools_denominador", 3) as usize;
    (num, den.max(1))
}

/// Effective max characters kept from a tool's description when trimming.
pub fn tool_descripcion_max_chars() -> usize {
    crate::effective_config::u64_de("proveedores.tool_descripcion_max_chars", 200) as usize
}

/// Effective max characters kept from a provider error detail string.
pub fn error_detalle_chars() -> usize {
    crate::effective_config::u64_de("proveedores.error_detalle_chars", 200) as usize
}

/// Effective max characters kept for a failed provider trace entry.
pub fn traza_detalle_chars() -> usize {
    crate::effective_config::u64_de("proveedores.traza_detalle_chars", 120) as usize
}

/// Effective max characters allowed for a provider ID.
pub fn id_max_chars() -> usize {
    crate::effective_config::u64_de("proveedores.id_max_chars", 64) as usize
}

/// Effective minimum length of an API key before it is masked.
pub fn clave_min_chars() -> usize {
    crate::effective_config::u64_de("proveedores.clave_min_chars", 12) as usize
}

/// Effective TTL (seconds) for the cached GitHub CLI token.
pub fn gh_token_cache_s() -> u64 {
    crate::effective_config::u64_de("proveedores.gh_token_cache_s", 300) as u64
}

/// Effective max passes for the Gemini turn-merge/normalization loop.
pub fn gemini_fusion_pasos() -> u32 {
    crate::effective_config::u64_de("proveedores.gemini_fusion_pasos", 8) as u32
}

/// Effective number of days of price history included in the spend report.
pub fn precio_historial_dias() -> u64 {
    crate::effective_config::u64_de("proveedores.precio_historial_dias", 30)
}

/// Character count of a chat message's string `"content"` field (0 if absent or non-string).
fn message_content_chars(m: &Value) -> usize {
    m.get("content")
        .and_then(|c| c.as_str())
        .map(|s| s.chars().count())
        .unwrap_or(0)
}

/// Serialized JSON character length of a value (0 if serialization fails).
fn json_serialized_chars(v: &Value) -> usize {
    serde_json::to_string(v)
        .map(|s| s.chars().count())
        .unwrap_or(0)
}

/// Applies the prompt character budget across the full **set** of messages,
/// keeping the **head** (system instructions) and **tail** (latest message)
/// while trimming the middle history with an explicit omitted-character marker.
///
/// MEASURED (2026-11-27): `pollinations-free` counts "messages and tools", so
/// the budget applies to the SUM of all messages rather than only the last one.
/// In multi-turn tool loops (`assistant`/`tool`), the last message is short and
/// the bulk lives in history.
///
/// Returns `(messages, chars_removed)`.
pub fn recortar_mensajes(
    msgs: Vec<Value>,
    tools_chars: usize,
    max_chars: usize,
) -> (Vec<Value>, usize) {
    if max_chars == 0 || msgs.is_empty() {
        return (msgs, 0);
    }
    // Tools count against the provider limit as well, so deduct them from the budget.
    let msg_budget = max_chars
        .saturating_sub(tools_chars)
        .max(prompt_min_chars());
    let total: usize = msgs.iter().map(message_content_chars).sum();
    if total <= msg_budget {
        return (msgs, 0);
    }
    let mut out = msgs;
    let n = out.len();
    // Characters used by all messages except the last.
    let other_chars: usize = out[..n - 1].iter().map(message_content_chars).sum();
    // Trim the last (user) message using whatever budget remains.
    let last_budget = msg_budget
        .saturating_sub(other_chars)
        .max(prompt_ultimo_min_chars());
    let mut removed = 0usize;
    if let Some(text) = out[n - 1]
        .get("content")
        .and_then(|c| c.as_str())
        .map(|s| s.to_string())
    {
        let (trimmed, removed_last) = recortar_prompt(&text, last_budget);
        removed += removed_last;
        if let Some(obj) = out[n - 1].as_object_mut() {
            obj.insert("content".to_string(), Value::String(trimmed));
        }
    }
    // If still over budget, trim older intermediate messages while preserving
    // the system prompt and the latest turn.
    if other_chars > last_budget && n > 2 {
        let mut remaining = other_chars - last_budget;
        for m in out.iter_mut().take(n - 1).rev() {
            if remaining == 0 {
                break;
            }
            let len = message_content_chars(m);
            if len == 0 {
                continue;
            }
            if let Some(text) = m
                .get("content")
                .and_then(|c| c.as_str())
                .map(|s| s.to_string())
            {
                let new_max = len
                    .saturating_sub(remaining)
                    .max(prompt_mensaje_min_chars());
                let (trimmed, removed_msg) = recortar_prompt(&text, new_max);
                remaining = remaining.saturating_sub(removed_msg);
                removed += removed_msg;
                if let Some(obj) = m.as_object_mut() {
                    obj.insert("content".to_string(), Value::String(trimmed));
                }
            }
        }
    }
    (out, removed)
}

/// Trims **tools** so the combined total (messages + tools) fits inside the
/// provider's budget.
///
/// MEASURED (2026-11-28, mobile): `pollinations-free` counts "messages and
/// tools" against 16,000 characters. Antigravity's language server sends 18
/// `functionDeclarations` (tens of KB), which pushed the total past the limit
/// and triggered HTTP 413 "Prompt too long for the free Classic API".
///
/// Policy: tools are dropped from last to first (least frequently used first);
/// dropped count is surfaced in the trace.
pub fn recortar_tools(tools: &[Value], max_chars: usize) -> (Vec<Value>, usize) {
    if tools.is_empty() || max_chars == 0 {
        return (tools.to_vec(), 0);
    }
    let total: usize = tools.iter().map(json_serialized_chars).sum();
    if total <= max_chars {
        return (tools.to_vec(), 0);
    }
    let mut out: Vec<Value> = Vec::with_capacity(tools.len());
    let mut used = 0usize;
    for t in tools {
        let size = json_serialized_chars(t);
        if used + size > max_chars {
            break;
        }
        used += size;
        out.push(t.clone());
    }
    // If not even the first tool fits, keep the first tool with a truncated
    // description so the model retains the ability to act.
    if out.is_empty() {
        if let Some(first) = tools.first() {
            let mut t = first.clone();
            // MEASURED (2026-11-28, test): an OpenAI tool's description lives
            // inside `function.description`, not at the root object.
            let desc: Option<&mut Value> = if t.get("function").is_some() {
                t.pointer_mut("/function/description")
            } else {
                t.get_mut("description")
            };
            if let Some(Value::String(d)) = desc {
                *d = d.chars().take(tool_descripcion_max_chars()).collect();
            }
            out.push(t);
        }
    }
    let dropped = tools.len() - out.len();
    (out, dropped)
}

/// Trims `text` to `max_chars` preserving head and tail; returns
/// `(trimmed_text, chars_removed)`.
pub fn recortar_prompt(text: &str, max_chars: usize) -> (String, usize) {
    let n = text.chars().count();
    if max_chars == 0 || n <= max_chars {
        return (text.to_string(), 0);
    }
    // Reserve space for the omitted-character marker inside the budget.
    // MEASURED (2026-12-04): reserve size and head percentage are configurable knobs.
    let marker_reserve = prompt_marcador_reserva();
    let usable = max_chars.saturating_sub(marker_reserve).max(2);
    let head = usable * prompt_cabeza_pct().min(100) / 100;
    let tail = usable - head;
    let removed = n - head - tail;
    (
        format!(
            "{}\n\n[... {} characters omitted: the prompt is over the {} budget ({} > {}) ...]\n\n{}",
            head_chars(text, head),
            removed,
            max_chars,
            n,
            max_chars,
            tail_chars(text, tail)
        ),
        removed,
    )
}

/// Returns the first `n` characters (respecting UTF-8 character boundaries).
fn head_chars(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Returns the last `n` characters (respecting UTF-8 character boundaries).
fn tail_chars(s: &str, n: usize) -> &str {
    let len = s.chars().count();
    if n >= len {
        return s;
    }
    match s.char_indices().nth(len - n) {
        Some((i, _)) => &s[i..],
        None => "",
    }
}

/// Directories from which an attachment may be read by the daemon.
///
/// v13.2 (HW-04): previously any path sent in `attachment` was analyzed and
/// uploaded to the provider, allowing arbitrary file read + exfiltration over
/// an unauthenticated HTTP endpoint.
pub const ATTACHMENT_ROOTS: &[&str] = &[
    "/data/user/0/com.agy/files/megadaemon/uploads",
    "/data/user/0/com.agy/files/megadaemon/extracted",
    "/data/user/0/com.agy/files/megadaemon/re_pipeline",
    "/data/user/0/com.agy/files/snatcher",
];

/// Returns `true` if `path` canonicalizes inside [`ATTACHMENT_ROOTS`].
pub fn attachment_allowed(path: &str) -> bool {
    if path.is_empty() || !path.starts_with('/') || path.contains("..") {
        return false;
    }
    let canon = match std::fs::canonicalize(path) {
        Ok(c) => c.to_string_lossy().to_string(),
        Err(_) => return false,
    };
    ATTACHMENT_ROOTS.iter().any(|r| canon.starts_with(r))
}

/// Runs optional deterministic Rust RE pre-analysis when an attachment or
/// specialized intent is detected, providing grounded byte-level telemetry.
fn build_grounded_re_context(prompt: &str, attachment_path: Option<&str>) -> (String, Vec<String>) {
    let mut ctx = String::new();
    let mut tools = Vec::new();
    let low = prompt.to_lowercase();

    if let Some(fp) = attachment_path {
        if !attachment_allowed(fp) {
            // Attachment outside sandbox: ignore and report explicitly.
            ctx.push_str(&format!(
                "\n[ADJUNTO IGNORADO: la ruta no está dentro de las carpetas permitidas del daemon: {}]\n",
                fp
            ));
            tools.push(format!("AttachmentRejected({})", fp));
        } else if !fp.is_empty() && Path::new(fp).exists() {
            let die = binwalk_die::analyze_binary_full(fp);
            tools.push(format!("DiE+Binwalk({})", die.format_family));
            ctx.push_str(&format!(
                "\n[TELEMETRÍA NATIVA RUST DiE/BINWALK DEL ARCHIVO ADJUNTO]\n\
                 Archivo: {} ({} bytes)\n\
                 Formato/OS: {} | Arch: {} | Empaquetador/Compilador: {}\n\
                 Entropía Global: {:.3} bits/B | Firmas Embebidas: {} | Comtype hits: {}\n",
                die.filename,
                die.file_size,
                die.format_family,
                die.architecture,
                die.packer_or_compiler,
                die.global_entropy,
                die.embedded_signatures.len(),
                die.comtype_candidates.len()
            ));
            if !die.sections.is_empty() {
                let sec_names: Vec<String> = die
                    .sections
                    .iter()
                    .take(8)
                    .map(|s| format!("{}({}B,H={:.2})", s.name, s.size, s.entropy))
                    .collect();
                ctx.push_str(&format!("Secciones: {}\n", sec_names.join(", ")));
            }
            if !die.bulk_artifacts.is_empty() {
                let arts: Vec<String> = die
                    .bulk_artifacts
                    .iter()
                    .take(8)
                    .map(|a| format!("{}:{}", a.kind, a.value))
                    .collect();
                ctx.push_str(&format!("Bulk Extractor: {}\n", arts.join(" | ")));
            }
            // For text-like files (.md, .py, .rs, .c, .js, .json, .txt, .asm), include first 4 KB verbatim.
            if let Ok(bytes) = fs::read(fp) {
                let sample_len = bytes.len().min(4096);
                let printable = bytes[..sample_len]
                    .iter()
                    .filter(|&&b| b == b'\n' || b == b'\r' || b == b'\t' || (32..=126).contains(&b))
                    .count();
                if sample_len > 0 && (printable * 100 / sample_len) >= 85 {
                    let txt = String::from_utf8_lossy(&bytes[..sample_len]);
                    ctx.push_str(&format!(
                        "\n[CONTENIDO TEXTUAL DEL ADJUNTO (primeros {} B)]\n{}\n",
                        sample_len, txt
                    ));
                    tools.push("TextIngest".to_string());
                }
            }
        }
    }

    if low.contains("npu")
        || low.contains("exynos")
        || low.contains("temperatura")
        || low.contains("thermal")
    {
        let npu = npu_bridge::probe_exynos_npu();
        tools.push("NPUProbe".to_string());
        ctx.push_str(&format!(
            "\n[TELEMETRÍA EXYNOS 2100 EN VIVO]\nVS4L /dev/vertex10: {} | EDEN dlopen: {} | CPU Temp: {:.1}C | Batt: {:.1}C | Freqs MHz: {:?}\n",
            npu.vs4l_present, npu.eden_runtime.dlopen_ok, npu.cpu_temp_c, npu.battery_temp_c, npu.cpu_freqs_mhz
        ));
    }

    if low.contains("cirx") || low.contains("lto-decomp") || low.contains("ssa") {
        let rep = cirx_rtl::run_reference_pipeline(0.75, 10, 0.05, 3, 1, 0);
        tools.push("CIRX-SSA-v3.4".to_string());
        ctx.push_str(&format!(
            "\n[LTO-DECOMP v3.4 CIRX SSA VERIFICADO]\nTrack: {} | Risk R={} (S={}) | Blocks: {} | Phis: {} | Closure Lemma: {}\n",
            rep.track, rep.risk_r, rep.risk_s, rep.ssa_blocks, rep.phi_nodes, rep.closure_lemma_status
        ));
    }

    if low.contains("mba") || low.contains("desofusca") || low.contains("ollvm") {
        if let Some(expr_idx) = prompt.find('(') {
            let candidate = &prompt[expr_idx..];
            let simp = kaitai_imhex::simplify_mba_expression(candidate);
            if simp.rules_applied > 0 {
                tools.push("MBA-Deobf".to_string());
                ctx.push_str(&format!(
                    "\n[SIMPLIFICADOR MBA D810/GOOMBA]\nEntrada: {}\nSalida: {}\nReglas: {:?}\n",
                    simp.original, simp.simplified, simp.steps
                ));
            }
        }
    }

    (ctx, tools)
}

/// Estimated cost (USD) of a single call to this provider.
///
/// Uses the same pricing table as the service bus
/// (`service_bus::cost_for_model`) so bus and cascade budgets stay consistent.
pub fn estimate_call_cost(p: &ProviderEntry, max_tokens: u32) -> f64 {
    let est = crate::service_bus::cost_for_model(&p.model, &p.tier);
    est.estimate(0, max_tokens.max(1))
}

/// Estimated character size of a chat request's context for smart routing.
///
/// Messages are measured serialized; this is sufficient to distinguish a
/// one-line question from a long multi-turn conversation.
fn context_chars_of(req: &ChatRequest) -> usize {
    let message_bytes: usize = req
        .messages
        .iter()
        .map(|m| serde_json::to_string(m).map(|s| s.len()).unwrap_or(0))
        .sum();
    message_bytes
        + req.prompt.chars().count()
        + req.system.as_ref().map(|s| s.chars().count()).unwrap_or(0)
}

/// Computes the routing decision for a task using the live vault, budget, and
/// quota state.
///
/// Invoked only when the user did not specify an explicit model (explicit
/// choices are always honored; see [`resolve_model_for_task`]).
pub fn plan_for_task(task: &TaskRequirements) -> SelectionPlan {
    let vault = load_vault();
    let ctx = crate::smart_router::RoutingContext::current(&vault);
    crate::smart_router::choose_for_task(&vault, task, &ctx)
}

/// Resolves the model for a task: returns the user's explicit model when
/// provided, or delegates to the smart router otherwise.
pub fn resolve_model_for_task(
    explicit_model: Option<&str>,
    task: &TaskRequirements,
) -> ModelResolution {
    let vault = load_vault();
    let ctx = crate::smart_router::RoutingContext::current(&vault);
    crate::smart_router::resolve_for_task(&vault, explicit_model, task, &ctx)
}

/// Master Pure Rust Chat Orchestrator — handles explicit model selection,
/// hybrid Rust-tools + cloud synthesis, local SEERE v12 offline execution, and
/// automatic zero-downtime fallback.
pub fn execute_chat(
    prompt: &str,
    requested_model: Option<&str>,
    attachment_path: Option<&str>,
    system_override: Option<&str>,
    max_tokens: u32,
) -> ChatResult {
    // Production facade: disk vault + real HTTP transport.
    let vault = load_vault();
    let transport = UreqTransport::default();
    let deps = ChatDeps::new(&vault, &transport);
    execute_chat_with(
        prompt,
        requested_model,
        attachment_path,
        system_override,
        max_tokens,
        &deps,
    )
}

/// Cascade core with all dependencies explicitly injected (vault + transport + quota).
///
/// v16: `execute_chat` previously read the disk vault and issued `ureq` POSTs
/// directly, making cascade branches untestable. This keeps the public
/// `execute_chat` signature unchanged while allowing full dependency injection.
pub fn execute_chat_with(
    prompt: &str,
    requested_model: Option<&str>,
    attachment_path: Option<&str>,
    system_override: Option<&str>,
    max_tokens: u32,
    deps: &ChatDeps<'_>,
) -> ChatResult {
    execute_chat_con_tools_with(
        prompt,
        requested_model,
        attachment_path,
        system_override,
        max_tokens,
        &[],
        None,
        deps,
    )
}

// ==================================================================
// NATIVE GEMINI (MEASURED 2026-11-28, mobile)
// ==================================================================
//
// `google-ai-studio` via the OpenAI-compat endpoint
// (`/v1beta/openai/chat/completions`) returned HTTP 400:
//
//   "Please ensure that function call turns come immediately after a user
//    turn or after a function response turn."
//
// Google's compatibility layer translates OpenAI messages into Gemini
// `contents` and strictly enforces:
//   1. `contents[0]` is a `user` turn;
//   2. turns strictly alternate `user`/`model`;
//   3. every `functionCall` has exactly one matching `functionResponse`.
//
// Using the native endpoint (`/v1beta/models/{model}:generateContent`) lets
// MegaDaemon emit valid `contents` and `functionDeclarations` directly.

/// Returns `true` if `endpoint` belongs to the native Gemini API family
/// (Google AI Studio).
///
/// MEASURED (2026-12-17): the catalog declares the BASE of the native API
/// (`https://generativelanguage.googleapis.com/v1beta`) and the URL of the
/// call is built from it.  The base is ALSO recognized by its own suffix
/// (`/v1beta`), so the native shape can be exercised against a local server
/// (the test of the request never touches the network).
pub fn es_gemini_nativo(endpoint: &str) -> bool {
    let e = endpoint.trim().trim_end_matches('/');
    e.contains("generativelanguage.googleapis.com") || e.ends_with("/v1beta")
}

/// Builds the native Gemini URL for a model (`.../v1beta/models/{m}:generateContent`).
pub fn url_gemini_nativo(endpoint: &str, modelo: &str) -> String {
    let base = endpoint.split("/v1beta").next().unwrap_or(endpoint);
    let base = base.trim_end_matches('/');
    let m = if modelo.trim().is_empty() {
        "gemini-2.0-flash"
    } else {
        modelo.trim()
    };
    format!("{}/v1beta/models/{}:generateContent", base, m)
}

/// Percent-encodes a value that travels in a URL (the query string).
fn percent_encode(valor: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(valor.len());
    for byte in valor.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

/// Builds the native Gemini URL WITH the credential in the query string.
///
/// MEASURED (2026-12-17): the native API of Google AI Studio takes the
/// credential as `?key=` (the API reference of Google:
/// `POST .../v1beta/models/{model}:generateContent?key=$GEMINI_API_KEY`).
/// The URL NEVER reaches a log as it is: the trace of the cascade redacts
/// it (see `redact_secret`).
pub fn url_gemini_nativo_con_clave(endpoint: &str, modelo: &str, clave: &str) -> String {
    let url = url_gemini_nativo(endpoint, modelo);
    let clave = clave.trim();
    if clave.is_empty() {
        return url;
    }
    format!("{}?key={}", url, percent_encode(clave))
}

/// Unwraps either `{type: "function", function: {...}}` or flat `{name, ...}`
/// into `(spec_obj, trimmed_name, optional_non_empty_description)`.
fn extract_tool_spec(t: &Value) -> Option<(&Value, String, Option<&str>)> {
    let f = match t.get("function") {
        Some(v) if v.is_object() => v,
        _ => t,
    };
    let name = f
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() {
        return None;
    }
    let desc = f
        .get("description")
        .and_then(|x| x.as_str())
        .filter(|d| !d.trim().is_empty());
    Some((f, name, desc))
}

/// Converts OpenAI-format tools into Gemini `functionDeclarations`.
pub fn tools_openai_a_gemini(tools: &[Value]) -> Value {
    let mut decls: Vec<Value> = Vec::new();
    for t in tools {
        let Some((f, name, desc)) = extract_tool_spec(t) else {
            continue;
        };
        let mut d = serde_json::Map::new();
        d.insert("name".to_string(), json!(name));
        if let Some(desc) = desc {
            d.insert("description".to_string(), json!(desc));
        }
        if let Some(params) = f.get("parameters") {
            if params.is_object() {
                d.insert("parameters".to_string(), params.clone());
            }
        }
        decls.push(Value::Object(d));
    }
    json!([{ "functionDeclarations": decls }])
}

// ─────────────────────────────────────────────────────────────────────────────
// Anthropic dialect (Pattern 5(c): per-model `tool_formatter_type`)
// ─────────────────────────────────────────────────────────────────────────────
//
// MEASURED (2026-11-28): `model_catalog::ToolFormatter` declared
// `AnthropicTools` for `api.anthropic.com` (`https://api.anthropic.com/v1/messages`,
// auth `anthropic`), yet the body previously sent was OpenAI-formatted
// (`system` role inside `messages`, `tools: [{type:"function",function:{...}}]`,
// `tool_choice: "auto"`), which Anthropic rejects with HTTP 400.
//
// These adapters implement the true Anthropic Messages dialect:
// `{name, description, input_schema}` tools, top-level `system`, object
// `tool_choice`, and block-array `content` (`text` | `tool_use` | `thinking`).

/// Converts OpenAI-format tools into the Anthropic dialect.
///
/// Anthropic omits the `{type:"function",function:{...}}` wrapper: each tool is
/// `{name, description, input_schema}` where `input_schema` must be a JSON
/// Schema object (`type: "object"`).
pub fn tools_openai_a_anthropic(tools: &[Value]) -> Value {
    let mut out: Vec<Value> = Vec::new();
    for t in tools {
        let Some((f, name, desc)) = extract_tool_spec(t) else {
            continue;
        };
        let mut d = serde_json::Map::new();
        d.insert("name".to_string(), json!(name));
        if let Some(desc) = desc {
            d.insert("description".to_string(), json!(desc));
        }
        // `input_schema` is mandatory in Anthropic (omitting it triggers HTTP 400).
        let schema = match f.get("parameters") {
            Some(s) if s.is_object() => s.clone(),
            Some(Value::String(s)) => serde_json::from_str::<Value>(s)
                .ok()
                .filter(|v| v.is_object())
                .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
            _ => json!({"type": "object", "properties": {}}),
        };
        d.insert("input_schema".to_string(), schema);
        out.push(Value::Object(d));
    }
    json!(out)
}

/// Converts OpenAI `content` (string or multimodal array) into Anthropic
/// content blocks (`{type:"text"}`, `{type:"image",source:{...}}`).
fn anthropic_content_blocks(content: &Value) -> Vec<Value> {
    let mut blocks: Vec<Value> = Vec::new();
    match content {
        Value::String(s) => {
            if !s.is_empty() {
                blocks.push(json!({"type": "text", "text": s}));
            }
        }
        Value::Array(parts) => {
            for p in parts {
                let kind = p.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match kind {
                    "text" | "input_text" | "output_text" => {
                        if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
                            if !t.is_empty() {
                                blocks.push(json!({"type": "text", "text": t}));
                            }
                        }
                    }
                    "image_url" => {
                        // OpenAI sends images as data URLs; Anthropic expects base64 `image` blocks.
                        let url = p
                            .pointer("/image_url/url")
                            .and_then(|u| u.as_str())
                            .unwrap_or("");
                        if let Some((media, data)) = url.split_once(";base64,") {
                            let media = media.trim_start_matches("data:");
                            if !data.is_empty() {
                                blocks.push(json!({
                                    "type": "image",
                                    "source": {"type": "base64", "media_type": media, "data": data}
                                }));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    blocks
}

/// Converts an OpenAI conversation into Anthropic `(messages, system)`.
///
/// * `system` / `developer` roles are hoisted into the top-level `system` field.
/// * `tool` / `function` results become `user` messages with a `tool_result` block.
/// * `assistant` `tool_calls` become `tool_use` blocks.
pub fn openai_a_anthropic_mensajes(msgs: &[Value]) -> (Vec<Value>, String) {
    let mut messages: Vec<Value> = Vec::new();
    let mut system_parts: Vec<String> = Vec::new();
    for m in msgs {
        let role = m.get("role").and_then(|r| r.as_str()).unwrap_or("user");
        let content = m.get("content").cloned().unwrap_or(Value::Null);
        match role {
            "system" | "developer" => {
                let text = match &content {
                    Value::String(s) => s.clone(),
                    Value::Array(parts) => parts
                        .iter()
                        .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                if !text.trim().is_empty() {
                    system_parts.push(text);
                }
            }
            "tool" | "function" => {
                // Tool result: `tool_result` block inside a `user` message (Anthropic has no `tool` role).
                let id = m
                    .get("tool_call_id")
                    .and_then(|i| i.as_str())
                    .unwrap_or("")
                    .to_string();
                let text = match &content {
                    Value::String(s) => s.clone(),
                    _ => content.to_string(),
                };
                messages.push(json!({
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": id,
                        "content": text,
                    }]
                }));
            }
            "assistant" => {
                let mut blocks = anthropic_content_blocks(&content);
                if let Some(tcs) = m.get("tool_calls").and_then(|t| t.as_array()) {
                    for tc in tcs {
                        let name = tc
                            .pointer("/function/name")
                            .and_then(|n| n.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if name.is_empty() {
                            continue;
                        }
                        let arguments = match tc.pointer("/function/arguments") {
                            Some(Value::String(s)) => serde_json::from_str::<Value>(s)
                                .ok()
                                .unwrap_or(Value::Object(serde_json::Map::new())),
                            Some(v) => v.clone(),
                            None => Value::Object(serde_json::Map::new()),
                        };
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": tc.get("id").and_then(|i| i.as_str()).unwrap_or(""),
                            "name": name,
                            "input": arguments,
                        }));
                    }
                }
                if !blocks.is_empty() {
                    messages.push(json!({"role": "assistant", "content": blocks}));
                }
            }
            _ => {
                // `user` (and any unknown role): text/image blocks.
                let blocks = anthropic_content_blocks(&content);
                if !blocks.is_empty() {
                    messages.push(json!({"role": "user", "content": blocks}));
                }
            }
        }
    }
    (messages, system_parts.join("\n\n"))
}

/// Builds the **Anthropic Messages API** request body.
///
/// `max_tokens` is required by Anthropic (unlike OpenAI). The `system` field is
/// extracted from `system`-role messages in `msgs` so it is never duplicated.
pub fn cuerpo_anthropic(
    modelo: &str,
    max_tokens: u32,
    temperatura: f64,
    msgs: &[Value],
    tools: &[Value],
) -> Value {
    let (messages, sys) = openai_a_anthropic_mensajes(msgs);
    let mut body = json!({
        "model": modelo,
        "max_tokens": max_tokens,
        "messages": messages,
        "temperature": temperatura,
    });
    if !sys.trim().is_empty() {
        body["system"] = json!(sys);
    }
    if !tools.is_empty() {
        body["tools"] = tools_openai_a_anthropic(tools);
        // Anthropic rejects string `"auto"`; `tool_choice` must be an object.
        body["tool_choice"] = json!({"type": "auto"});
    }
    body
}

/// Parses an Anthropic Messages API response (`content` block array).
///
/// * `text` -> reply content.
/// * `tool_use` -> structured tool call (`input` as arguments).
/// * `thinking` -> reasoning trace.
/// * `stop_reason` -> `finish_reason` (`end_turn`, `tool_use`, `max_tokens`, ...).
/// * `usage.input_tokens` / `usage.output_tokens` -> token counts.
pub fn parse_anthropic_reply(provider: &str, body: &str) -> Result<ParsedReply, ProviderError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(ProviderError::Parse {
            provider: provider.to_string(),
            detail: "respuesta HTTP vacía".to_string(),
        });
    }
    let v: Value = match serde_json::from_str::<Value>(trimmed) {
        Ok(v) => v,
        Err(_) => {
            // Some proxies return plain text.
            return Ok(ParsedReply {
                content: trimmed.to_string(),
                ..Default::default()
            });
        }
    };
    // Anthropic returns errors as `{"type":"error",...}`.
    if v.get("type").and_then(|t| t.as_str()) == Some("error") {
        let msg = v
            .pointer("/error/message")
            .and_then(|m| m.as_str())
            .unwrap_or("error del proveedor");
        return Err(ProviderError::Parse {
            provider: provider.to_string(),
            detail: format!("la respuesta trae 'error': {}", msg),
        });
    }
    // Proxy speaking OpenAI under an Anthropic route: fall back to OpenAI parser.
    let blocks = match v.get("content").and_then(|c| c.as_array()) {
        Some(a) => a,
        None => return parse_provider_reply(provider, trimmed),
    };
    let mut text = String::new();
    let mut reasoning = String::new();
    let mut tool_calls: Vec<ParsedToolCall> = Vec::new();
    for b in blocks {
        match b.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "text" => {
                let t = b.get("text").and_then(|t| t.as_str()).unwrap_or("");
                if !t.is_empty() {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(t);
                }
            }
            "thinking" => {
                let t = b.get("thinking").and_then(|t| t.as_str()).unwrap_or("");
                if !t.is_empty() {
                    reasoning.push_str(t);
                }
            }
            "tool_use" => {
                let name = b
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if name.is_empty() {
                    continue;
                }
                let arguments = b
                    .get("input")
                    .cloned()
                    .unwrap_or(Value::Object(serde_json::Map::new()));
                tool_calls.push(ParsedToolCall {
                    id: b
                        .get("id")
                        .and_then(|i| i.as_str())
                        .unwrap_or("")
                        .to_string(),
                    name,
                    arguments,
                });
            }
            _ => {}
        }
    }
    let (clean, think_tag) = split_think_tags(&text);
    if reasoning.trim().is_empty() {
        reasoning = think_tag;
    }
    let usage = v.get("usage");
    let prompt_tokens = usage
        .and_then(|u| u.get("input_tokens"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let completion_tokens = usage
        .and_then(|u| u.get("output_tokens"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let tokens_used = usage
        .and_then(|u| u.get("total_tokens"))
        .and_then(|x| x.as_u64())
        .unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens));
    let finish_reason = v
        .get("stop_reason")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if clean.trim().is_empty() && reasoning.trim().is_empty() && tool_calls.is_empty() {
        return Err(ProviderError::Parse {
            provider: provider.to_string(),
            detail: format!(
                "respuesta sin contenido: {}",
                truncar(trimmed, error_detalle_chars())
            ),
        });
    }
    Ok(ParsedReply {
        content: clean,
        reasoning,
        tokens_used,
        prompt_tokens,
        completion_tokens,
        tool_calls,
        finish_reason,
    })
}

/// Counts `functionCall` parts that carry a string `name` in a Gemini turn.
fn count_function_calls(parts: &[Value]) -> usize {
    parts
        .iter()
        .filter(|p| {
            p.get("functionCall")
                .and_then(|fc| fc.get("name"))
                .and_then(|n| n.as_str())
                .is_some()
        })
        .count()
}

/// Converts OpenAI-format messages into native Gemini `contents`.
///
/// Returns `(contents, notes)` where `notes` records every structural repair
/// applied so nothing is silently altered. Pure and deterministic.
pub fn openai_a_gemini_contents(msgs: &[Value]) -> (Vec<Value>, Vec<String>) {
    let mut notes: Vec<String> = Vec::new();
    if msgs.is_empty() {
        return (Vec::new(), notes);
    }

    // (1) Map each `tool_call_id` to its function name (required by `functionResponse`).
    let mut name_by_id: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for m in msgs {
        if let Some(tcs) = m.get("tool_calls").and_then(|t| t.as_array()) {
            for tc in tcs {
                let id = tc
                    .get("id")
                    .and_then(|i| i.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let name = tc
                    .pointer("/function/name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !id.is_empty() && !name.is_empty() {
                    name_by_id.insert(id, name);
                }
            }
        }
    }

    // (2) Convert messages into `(role, parts)` turns.
    let mut turns: Vec<(String, Vec<Value>)> = Vec::new();
    for m in msgs {
        let role = m
            .get("role")
            .and_then(|r| r.as_str())
            .unwrap_or("user")
            .trim()
            .to_string();
        let text = m
            .get("content")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();
        match role.as_str() {
            // System prompts travel separately in `systemInstruction`; Gemini
            // `contents` has no system role.
            "system" | "developer" => continue,
            "assistant" => {
                let mut parts: Vec<Value> = Vec::new();
                if !text.trim().is_empty() {
                    parts.push(json!({ "text": text }));
                }
                if let Some(tcs) = m.get("tool_calls").and_then(|t| t.as_array()) {
                    for tc in tcs {
                        let name = tc
                            .pointer("/function/name")
                            .and_then(|n| n.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if name.is_empty() {
                            continue;
                        }
                        let args = match tc.pointer("/function/arguments") {
                            Some(Value::String(s)) => {
                                serde_json::from_str::<Value>(s).unwrap_or(Value::String(s.clone()))
                            }
                            Some(v) => v.clone(),
                            None => json!({}),
                        };
                        parts.push(json!({ "functionCall": { "name": name, "args": args } }));
                    }
                }
                if !parts.is_empty() {
                    turns.push(("model".to_string(), parts));
                }
            }
            "tool" | "function" => {
                let id = m
                    .get("tool_call_id")
                    .and_then(|i| i.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let name = name_by_id
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| "herramienta".to_string());
                let raw = m.get("content").cloned().unwrap_or(Value::Null);
                let response = match &raw {
                    Value::String(s) => match serde_json::from_str::<Value>(s) {
                        Ok(v) => v,
                        Err(_) => Value::String(s.clone()),
                    },
                    other => other.clone(),
                };
                turns.push((
                    "user".to_string(),
                    vec![json!({ "functionResponse": { "name": name, "response": response } })],
                ));
            }
            _ => {
                if !text.trim().is_empty() {
                    turns.push(("user".to_string(), vec![json!({ "text": text })]));
                }
            }
        }
    }

    // (3) Repair + merge until the turn structure satisfies all Gemini rules.
    //
    // Order matters: merge adjacent same-role turns first (parallel tool
    // responses arrive as consecutive `user` turns, which Gemini rejects),
    // then match `functionCall` parts with their `functionResponse` parts.
    //
    // Bounded loop: each pass merges or drops invalid turns, so it always terminates.
    for _ in 0..gemini_fusion_pasos() {
        let mut changed = false;

        // (3.a) Merge adjacent turns with the same role.
        let mut merged: Vec<(String, Vec<Value>)> = Vec::new();
        for (role, parts) in turns {
            let same_as_prev = merged.last().map(|(r, _)| r == &role).unwrap_or(false);
            if same_as_prev {
                let (_, ps) = merged.last_mut().expect("previous turn exists");
                for p in parts {
                    let part_text = p
                        .get("text")
                        .and_then(|t| t.as_str())
                        .map(|s| s.to_string());
                    if let Some(tp) = part_text {
                        let prev_text = ps
                            .last()
                            .and_then(|q| q.get("text").and_then(|t| t.as_str()))
                            .map(|s| s.to_string());
                        if let Some(prev) = prev_text {
                            if let Some(last) = ps.last_mut() {
                                *last = json!({ "text": format!("{}\n\n{}", prev, tp) });
                            }
                            continue;
                        }
                    }
                    ps.push(p);
                }
            } else {
                merged.push((role, parts));
            }
        }
        turns = merged;

        // (3.b) Orphan tool responses and unmatched tool calls both trigger
        // HTTP 400 in Gemini (e.g., after history trimming).
        let mut i = 0usize;
        while i < turns.len() {
            if turns[i].0 != "user" {
                i += 1;
                continue;
            }
            // Indices of `functionResponse` parts in this user turn.
            let idx_resps: Vec<usize> = turns[i]
                .1
                .iter()
                .enumerate()
                .filter(|(_, p)| p.get("functionResponse").is_some())
                .map(|(ix, _)| ix)
                .collect();
            if idx_resps.is_empty() {
                i += 1;
                continue;
            }
            let resps: Vec<String> = idx_resps
                .iter()
                .map(|ix| {
                    turns[i].1[*ix]
                        .pointer("/functionResponse/name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .to_string()
                })
                .collect();
            // Indices and names of `functionCall` parts in the immediately preceding model turn.
            let (idx_calls, prev_calls): (Vec<usize>, Vec<String>) =
                if i > 0 && turns[i - 1].0 == "model" {
                    let idxs: Vec<usize> = turns[i - 1]
                        .1
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| p.get("functionCall").is_some())
                        .map(|(ix, _)| ix)
                        .collect();
                    let names: Vec<String> = idxs
                        .iter()
                        .map(|ix| {
                            turns[i - 1].1[*ix]
                                .pointer("/functionCall/name")
                                .and_then(|n| n.as_str())
                                .unwrap_or("")
                                .to_string()
                        })
                        .collect();
                    (idxs, names)
                } else {
                    (Vec::new(), Vec::new())
                };
            // Pair by name with multiplicity (the k-th call pairs with the k-th
            // response sharing the same name).
            let mut used: Vec<bool> = vec![false; resps.len()];
            let mut keep_calls: Vec<usize> = Vec::new();
            let mut keep_resps: Vec<usize> = Vec::new();
            for (ic, nc) in prev_calls.iter().enumerate() {
                let mut matched: Option<usize> = None;
                for (ir, nr) in resps.iter().enumerate() {
                    if !used[ir] && nr == nc {
                        matched = Some(ir);
                        break;
                    }
                }
                if let Some(ir) = matched {
                    used[ir] = true;
                    keep_calls.push(ic);
                    keep_resps.push(ir);
                }
            }
            // Drop orphan responses by part index (duplicate names cannot be
            // disambiguated by name alone).
            if keep_resps.len() < resps.len() {
                let dropped = resps.len() - keep_resps.len();
                notes.push(format!(
                    "gemini: {} respuesta(s) de herramienta sin llamada (contexto recortado) -> fuera",
                    dropped
                ));
                let keep_parts: Vec<usize> = keep_resps.iter().map(|ir| idx_resps[*ir]).collect();
                turns[i].1 = turns[i]
                    .1
                    .iter()
                    .enumerate()
                    .filter(|(ix, p)| {
                        p.get("functionResponse").is_none() || keep_parts.contains(ix)
                    })
                    .map(|(_, p)| p.clone())
                    .collect();
                changed = true;
            }
            // Drop unmatched calls on non-final turns: Gemini requires an exact
            // 1:1 count between calls and responses.
            if !prev_calls.is_empty()
                && keep_calls.len() < prev_calls.len()
                && i + 1 < turns.len()
            {
                let unmatched = prev_calls.len() - keep_calls.len();
                let keep_parts: Vec<usize> = keep_calls.iter().map(|ic| idx_calls[*ic]).collect();
                turns[i - 1].1 = turns[i - 1]
                    .1
                    .iter()
                    .enumerate()
                    .filter(|(ix, p)| p.get("functionCall").is_none() || keep_parts.contains(ix))
                    .map(|(_, p)| p.clone())
                    .collect();
                notes.push(format!(
                    "gemini: {} llamada(s) de herramienta sin respuesta -> fuera",
                    unmatched
                ));
                changed = true;
            }
            i += 1;
        }

        // (3.c) Drop turns left empty after pruning.
        let before = turns.len();
        turns.retain(|(_, parts)| !parts.is_empty());
        if turns.len() != before {
            changed = true;
        }

        // (3.d) `contents[0]` must be a `user` turn.
        if turns.first().map(|(r, _)| r.as_str()) == Some("model") {
            let (_, parts) = turns.remove(0);
            let ncalls = count_function_calls(&parts);
            notes.push(format!(
                "gemini: el primer turno era del modelo ({} llamada(s)) -> fuera; \
                 Gemini exige que contents[0] sea de usuario",
                ncalls
            ));
            changed = true;
        }

        if !changed {
            break;
        }
    }

    // (4) Emit final Gemini `contents` (`role` + `parts`).
    let contents: Vec<Value> = turns
        .into_iter()
        .map(|(role, parts)| json!({ "role": role, "parts": parts }))
        .collect();
    (contents, notes)
}

/// Parses a **native** Gemini response (`candidates[0].content.parts`).
///
/// MEASURED (2026-11-28): the OpenAI-compat endpoint returns `choices`, while
/// the native endpoint returns `candidates`.
pub fn parse_gemini_nativo(provider: &str, body: &str) -> Result<ParsedReply, ProviderError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(ProviderError::Parse {
            provider: provider.to_string(),
            detail: "respuesta HTTP vacía".to_string(),
        });
    }
    let v: Value = match serde_json::from_str::<Value>(trimmed) {
        Ok(v) => v,
        Err(_) => {
            return Ok(ParsedReply {
                content: trimmed.to_string(),
                ..Default::default()
            });
        }
    };
    if let Some(err) = parse_error_field(provider, &v) {
        return Err(err);
    }
    let cand = v
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first());
    let parts = cand
        .and_then(|c| c.pointer("/content/parts"))
        .and_then(|p| p.as_array());
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tool_calls: Vec<ParsedToolCall> = Vec::new();
    if let Some(parts) = parts {
        for p in parts {
            if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
                // Gemini 2.5+ marks reasoning parts with `"thought": true`.
                if p.get("thought").and_then(|x| x.as_bool()).unwrap_or(false) {
                    reasoning.push_str(t);
                } else {
                    content.push_str(t);
                }
                continue;
            }
            if let Some(fc) = p.get("functionCall") {
                let name = fc
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if name.is_empty() {
                    continue;
                }
                let args = fc.get("args").cloned().unwrap_or(json!({}));
                tool_calls.push(ParsedToolCall {
                    id: format!("call_{}", tool_calls.len() + 1),
                    name,
                    arguments: args,
                });
            }
        }
    }
    let usage = v.get("usageMetadata");
    let prompt_tokens = usage
        .and_then(|u| u.get("promptTokenCount"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let completion_tokens = usage
        .and_then(|u| u.get("candidatesTokenCount"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let tokens_used = usage
        .and_then(|u| u.get("totalTokenCount"))
        .and_then(|x| x.as_u64())
        .unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens));
    let finish_reason = cand
        .and_then(|c| c.get("finishReason"))
        .and_then(|f| f.as_str())
        .unwrap_or("")
        .to_string();
    Ok(ParsedReply {
        content,
        reasoning,
        tokens_used,
        prompt_tokens,
        completion_tokens,
        tool_calls,
        finish_reason,
    })
}

/// Cascade core with structured **tools** and an optional pre-assembled
/// OpenAI-format **conversation**.
///
/// MEASURED (2026-11-26, mobile): the Antigravity language server sends its
/// `functionDeclarations` (18 tools) and expects structured `functionCall`
/// outputs. Providers only emit structured tool calls when `tools` is present
/// in the request; otherwise models fall back to text markers
/// (`<invoke name="...">{...}</invoke>`).
///
/// * `tools`: OpenAI-format tool definitions (`{type, function: {name, ...}}`).
/// * `mensajes`: full OpenAI conversation; when `Some`, preserved verbatim so
///   multi-turn tool loops retain `assistant.tool_calls` and `role: "tool"`.
pub fn execute_chat_con_tools_with(
    prompt: &str,
    requested_model: Option<&str>,
    attachment_path: Option<&str>,
    system_override: Option<&str>,
    max_tokens: u32,
    tools: &[Value],
    mensajes: Option<&[Value]>,
    deps: &ChatDeps<'_>,
) -> ChatResult {
    execute_chat_core(
        prompt,
        requested_model,
        attachment_path,
        system_override,
        max_tokens,
        tools,
        mensajes,
        deps,
        false,
    )
}

/// Same as [`execute_chat`] but **without cascade**: only the requested model
/// may answer.
///
/// MEASURED (2026-12-03): prevents silent failover to a different cloud
/// provider when a caller explicitly requires one specific model.
pub fn execute_chat_strict(
    prompt: &str,
    requested_model: Option<&str>,
    attachment_path: Option<&str>,
    system_override: Option<&str>,
    max_tokens: u32,
) -> ChatResult {
    let vault = load_vault();
    let transport = UreqTransport::default();
    let deps = ChatDeps::new(&vault, &transport);
    execute_chat_core(
        prompt,
        requested_model,
        attachment_path,
        system_override,
        max_tokens,
        &[],
        None,
        &deps,
        true,
    )
}

/// Appends local SEERE tool invocations from `res["tools"]` into `tools_used`.
fn collect_local_tools(res: &Value, tools_used: &mut Vec<String>) {
    if let Some(arr) = res["tools"].as_array() {
        for t in arr {
            let tn = t["tool"].as_str().unwrap_or("TOOL");
            let ta = t["arg"].as_str().unwrap_or("");
            tools_used.push(format!("{}:{}", tn, ta));
        }
    }
}

fn execute_chat_core(
    prompt: &str,
    requested_model: Option<&str>,
    attachment_path: Option<&str>,
    system_override: Option<&str>,
    max_tokens: u32,
    tools: &[Value],
    mensajes: Option<&[Value]>,
    deps: &ChatDeps<'_>,
    strict: bool,
) -> ChatResult {
    let t0 = Instant::now();
    let vault = deps.vault;
    // Rebuild a `ChatRequest` snapshot for context estimation and uniform field access.
    let req = ChatRequest {
        prompt: prompt.to_string(),
        requested_model: requested_model.map(|s| s.to_string()),
        attachment_path: attachment_path.map(|s| s.to_string()),
        system: system_override.map(|s| s.to_string()),
        max_tokens,
        messages: mensajes.map(|m| m.to_vec()).unwrap_or_default(),
    };
    // Smart routing runs only when:
    // 1. the caller did not specify an explicit model (explicit choices always win);
    // 2. strict mode is off (strict mode targets a single exact provider).
    let explicit_model: Option<&str> = requested_model.map(|s| s.trim()).filter(|s| !s.is_empty());
    let mut target_routed = String::new();
    if explicit_model.is_none() && !strict {
        let task = crate::smart_router::TaskRequirements::estimate(
            context_chars_of(&req),
            !tools.is_empty(),
        );
        let ctx = crate::smart_router::RoutingContext::current(vault);
        let plan = crate::smart_router::choose_for_task(vault, &task, &ctx);
        target_routed = plan.target(vault);
    }
    let target_id: &str = match explicit_model {
        Some(s) => s,
        None => {
            if target_routed.is_empty() {
                vault.default_model.as_str()
            } else {
                target_routed.as_str()
            }
        }
    };

    // v13.2 (HW-13): requesting a retired model must not silently substitute
    // another provider; return an explicit notice naming its replacement.
    if let Some((rid, rmodel, rnote)) = provider_catalog::is_retired(target_id) {
        return ChatResult {
            reply: format!(
                "MODELO RETIRADO: {} ({}) -> {}. El daemon NO lo sustituye por otro \
                 proveedor en silencio; elige un modelo vigente.",
                rmodel, rid, rnote
            ),
            reasoning: String::new(),
            model_id: rid.to_string(),
            model_name: rmodel.to_string(),
            vendor: "catalog".to_string(),
            latency_ms: (t0.elapsed().as_secs_f64() * 1000.0).round(),
            tokens_used: 0,
            prompt_tokens: 0,
            completion_tokens: 0,
            tools_used: Vec::new(),
            fallback_used: false,
            quota: None,
            provider_trace: vec![format!("{} => SALTADO (modelo retirado)", rid)],
            finish_reason: String::new(),
            tool_calls: Vec::new(),
        };
    }

    let (re_ctx, mut tools_used) =
        build_grounded_re_context(&req.prompt, req.attachment_path.as_deref());
    let mut enriched_prompt = if re_ctx.is_empty() {
        req.prompt.clone()
    } else {
        format!("{}\n\n[PREGUNTA DEL USUARIO]\n{}", re_ctx, req.prompt)
    };

    // Local engine thermal/battery scheduler (MEASURED 2026-12-04, SM-G998B):
    // under low battery or high thermals, route to cloud and record why in trace.
    let engine_decision = crate::llm_scheduler::decidir(&crate::llm_scheduler::medir());
    let mut engine_note: Option<String> = None;

    // Reads the hybrid execution mode from `proveedores.modo_hibrido`.
    // Factory default is `remoto_primero` so free remote providers run first
    // until a local model is installed.
    fn hybrid_mode() -> crate::modo_hibrido::Modo {
        let v = crate::effective_config::string_de("proveedores.modo_hibrido", "remoto_primero");
        match v.trim() {
            "local_primero" | "local-first" => crate::modo_hibrido::Modo::LocalPrimero,
            "remoto_primero" | "remote-first" => crate::modo_hibrido::Modo::RemotoPrimero,
            "dividido" | "split" => crate::modo_hibrido::Modo::Dividido,
            _ => crate::modo_hibrido::Modo::SoloLocal,
        }
    }

    // Resolves the local GGUF model served by the local engine based on
    // `movil.motor_local_modelo` and currently available RAM.
    fn local_engine_model() -> Option<crate::modelo_local::Eleccion> {
        let installed =
            crate::modelo_local::listar_modelos(crate::modelo_local::CARPETAS_DE_MODELOS);
        if installed.is_empty() {
            return None;
        }
        let requested =
            crate::effective_config::string_de(crate::modelo_local::KNOB_DEL_MODELO, "");
        let ram = crate::llm_scheduler::medir()
            .ram_disponible_kb
            .unwrap_or(i64::MAX / 2);
        crate::modelo_local::resolver(&installed, Some(requested.as_str()), ram)
    }

    // Explicit local requests (`"local-seere"` / `"local"`) force SoloLocal
    // so they never touch the network; hybrid mode applies only when implicit.
    let local_mode = match explicit_model {
        Some("local-seere") | Some("local") => crate::modo_hibrido::Modo::SoloLocal,
        _ => hybrid_mode(),
    };

    // Explicit Local SEERE v12 offline path.
    // MEASURED (2026-12-04, CI run 47428885554): hosts without a battery (CI)
    // fail the scheduler check, so explicit local requests bypass the scheduler
    // and never fall through to the cloud cascade.
    let explicit_local = matches!(explicit_model, Some("local-seere") | Some("local"));
    if (target_id == "local-seere" || target_id == "local")
        && (engine_decision.permitido || explicit_local)
    {
        let mode = local_mode;
        if mode == crate::modo_hibrido::Modo::RemotoPrimero {
            // Remote-first mode: keep local engine as cascade fallback only.
            engine_note = Some("local-seere => SALTADO (the mode is remote-first)".to_string());
        } else {
            let (_, pol) = crate::power_policy::current_policy();
            // Split mode: local model extracts concrete facts for the remote model.
            let engine_prompt = if mode == crate::modo_hibrido::Modo::Dividido {
                format!(
                    "{}\n\nResume SOLO los datos concretos que la pregunta necesita (una linea, sin explicacion).",
                    enriched_prompt
                )
            } else {
                enriched_prompt.clone()
            };
            let res = deps.local.run(&engine_prompt, pol.max_turns.max(1));
            let diagnostic = crate::local_degradacion::Diagnostico {
                answer: res["answer"].as_str().unwrap_or("").to_string(),
                grounded: res["grounded"].as_bool(),
                answer_is_observation: res["answer_is_observation"].as_bool().unwrap_or(false),
                degradado: res["degradado"]
                    .as_str()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            };
            match crate::local_degradacion::clasificar(&diagnostic).map(|m| m.mensaje()) {
                Some(reason) => {
                    if mode == crate::modo_hibrido::Modo::LocalPrimero {
                        // Local engine failed in local-first mode: fall through to cloud cascade.
                        engine_note = Some(format!(
                            "local-seere => SIN RESPUESTA ({}) -> the remote answers",
                            reason
                        ));
                    } else {
                        return ChatResult {
                            reply: format!(
                                "The local engine did not answer: {}. The agent can still plan with the deterministic heuristic, but a conversational answer needs a cloud provider (or the local engine working again).",
                                reason
                            ),
                            reasoning: String::new(),
                            model_id: "local-seere".to_string(),
                            model_name: "Local SEERE (offline, the engine failed)".to_string(),
                            vendor: "Local-Exynos".to_string(),
                            latency_ms: (t0.elapsed().as_secs_f64() * 1000.0).round(),
                            tokens_used: 0,
                            prompt_tokens: 0,
                            completion_tokens: 0,
                            tools_used: Vec::new(),
                            fallback_used: false,
                            quota: None,
                            provider_trace: vec![format!("local-seere => SIN RESPUESTA ({})", reason)],
                            finish_reason: "local_engine_failed".to_string(),
                            tool_calls: Vec::new(),
                        };
                    }
                }
                None => {
                    if mode == crate::modo_hibrido::Modo::Dividido {
                        // Feed local extraction into the remote prompt.
                        let extraction = res["answer"].as_str().unwrap_or("").trim().to_string();
                        if !extraction.is_empty() {
                            enriched_prompt = format!(
                                "{}\n\n[DATOS LOCALES]\n{}\n\n[PREGUNTA DEL USUARIO]\n{}",
                                re_ctx, extraction, req.prompt
                            );
                        }
                        engine_note =
                            Some("local-seere => EXTRACTION (the split mode)".to_string());
                    } else {
                        let ans = res["answer"]
                            .as_str()
                            .unwrap_or("Sin respuesta local")
                            .to_string();
                        collect_local_tools(&res, &mut tools_used);
                        return ChatResult {
                            reply: ans,
                            reasoning: String::new(),
                            model_id: "local-seere".to_string(),
                            model_name: "Local SEERE v12 (Offline Rust GBNF)".to_string(),
                            vendor: "Local-Exynos".to_string(),
                            latency_ms: (t0.elapsed().as_secs_f64() * 1000.0).round(),
                            tokens_used: res["tokens"].as_u64().unwrap_or(0),
                            prompt_tokens: 0,
                            completion_tokens: 0,
                            tools_used,
                            fallback_used: false,
                            quota: None,
                            provider_trace: vec![
                                "local-seere => OK (offline)".to_string(),
                                match local_engine_model() {
                                    Some(m) => format!("modelo => {} ({})", m.archivo, m.motivo),
                                    None => "modelo => desconocido".to_string(),
                                },
                            ],
                            finish_reason: String::new(),
                            tool_calls: Vec::new(),
                        };
                    }
                }
            }
        }
    } else if target_id == "local-seere" || target_id == "local" {
        // Scheduler deferred local execution due to device constraints (not a provider error).
        engine_note = Some(format!(
            "local-seere => SALTADO ({})",
            engine_decision.motivo
        ));
    }

    // Hybrid path: run local SEERE root/shell snapshot when system intent is detected, then synthesize with MiniMax.
    let actual_cloud_id = if target_id == "hybrid-seere" {
        let low = req.prompt.to_lowercase();
        if low.contains("pid")
            || low.contains("root")
            || low.contains("ls ")
            || low.contains("archivo")
            || low.contains("kernel")
            || low.contains("proceso")
            || low.contains("memoria")
        {
            let arsenal = seere_v11::Arsenal::new(false, true, true);
            let sys_snap = arsenal.exec_root("uname -r; id; free -m | head -n 2");
            tools_used.push("RootSnap".to_string());
            // v16 (AUDIT-LLM-16-B): include snapshot output in the prompt so
            // what `tools_used` reports matches what the model actually saw.
            if !sys_snap.trim().is_empty() && !sys_snap.starts_with("ERR") {
                enriched_prompt = format!(
                    "{}\n\n[TELEMETRÍA LOCAL (RootSnap)]\n{}\n\n[PREGUNTA DEL USUARIO]\n{}",
                    re_ctx,
                    sys_snap.trim(),
                    req.prompt
                );
            }
        }
        "minimax-m3.1-flash"
    } else {
        target_id
    };

    let sys_prompt = system_override.unwrap_or_else(|| default_re_system_prompt());
    // v16: cap `max_tokens` to prevent HTTP 400 errors caused by oversized requests.
    let capped_max_tokens = if max_tokens == 0 {
        DEFAULT_MAX_TOKENS
    } else {
        max_tokens.min(MAX_TOKENS_CAP)
    };

    // Single source of truth for cascade assembly (shared with `agent_coding`).
    let cascade_policy = ChatPolicy::default();
    let (candidates, cascade_notes) = if strict {
        build_candidates_strict(vault, actual_cloud_id, &cascade_policy)
    } else {
        build_candidates(vault, actual_cloud_id, &cascade_policy)
    };

    let mut errors: Vec<String> = Vec::new();
    let mut trace: Vec<String> = Vec::new();
    if let Some(n) = engine_note {
        trace.push(n);
    }
    // Surface all candidate filtering notes in the trace (never skip silently).
    trace.extend(cascade_notes);

    for (idx, p) in candidates.iter().enumerate() {
        // v16 (DEFECT-03): never bounce onto a retired model during cascade.
        if let Some((_, rmodel, rnote)) =
            provider_catalog::is_retired(&p.id).or_else(|| provider_catalog::is_retired(&p.model))
        {
            trace.push(format!("{} => SALTADO (modelo retirado: {})", p.id, rmodel));
            errors.push(format!("{}: modelo retirado ({})", p.id, rnote));
            continue;
        }

        // v16 (DEFECT-05): injected budget hook can veto a provider before dispatch.
        if let Some(permit) = deps.budget_permite {
            if !permit(p, capped_max_tokens) {
                trace.push(format!("{} => SALTADO (presupuesto)", p.id));
                errors.push(format!("{}: veto por presupuesto", p.id));
                continue;
            }
        }

        // v16 (DEFECT-04): skip providers paused for quota and surface why/until when.
        if (deps.quota_paused)(&p.id) {
            let reason = crate::quota_guard::detalle_pausa(&p.id)
                .unwrap_or_else(|| "cuota agotada".to_string());
            trace.push(format!("{} => SALTADO (cuota en pausa: {})", p.id, reason));
            errors.push(format!("{}: cuota en pausa ({})", p.id, reason));
            continue;
        }

        // Default daily spend cap when no custom budget predicate is injected.
        if deps.budget_permite.is_none() && !daily_budget_permite(p, capped_max_tokens) {
            trace.push(format!("{} => SALTADO (presupuesto)", p.id));
            errors.push(format!("{}: fuera de presupuesto", p.id));
            continue;
        }

        let key = match p.auth_type.as_str() {
            "gh_cli" => match resolve_gh_token() {
                Some(t) => t,
                None => {
                    trace.push(format!("{} => SALTADO (sin token de gh)", p.id));
                    continue;
                }
            },
            "none" | "local" => String::new(),
            _ => {
                if p.api_key.trim().is_empty() {
                    trace.push(format!("{} => SALTADO (sin credencial)", p.id));
                    continue;
                }
                p.api_key.clone()
            }
        };

        // Pattern 5(c): tool formatting depends on the model and API dialect.
        // Models without native tool calling receive tool summaries in the system prompt.
        let fmt_tools = crate::model_catalog::tool_formatter(&p.model, &p.endpoint);
        let effective_sys: String =
            if fmt_tools == crate::model_catalog::ToolFormatter::Texto && !tools.is_empty() {
                let list: Vec<String> = tools
                    .iter()
                    .map(|t| {
                        let f = t.get("function").unwrap_or(t);
                        let n = f.get("name").and_then(|x| x.as_str()).unwrap_or("?");
                        let d = f.get("description").and_then(|x| x.as_str()).unwrap_or("");
                        format!("- {}: {}", n, d)
                    })
                    .collect();
                format!(
                    "{}\n\n[HERRAMIENTAS DISPONIBLES (responde con el nombre y los argumentos)]\n{}",
                    sys_prompt,
                    list.join("\n")
                )
            } else {
                sys_prompt.to_string()
            };

        // Reuse the pre-assembled multi-turn conversation when supplied; otherwise
        // build the standard system + user pair.
        let msgs: Vec<Value> = match mensajes {
            Some(m) if !m.is_empty() => m.to_vec(),
            _ => vec![
                json!({"role": "system", "content": effective_sys}),
                json!({"role": "user", "content": enriched_prompt}),
            ],
        };
        // Apply combined prompt + tools character budget (trim tools first, then
        // messages with the remaining budget).
        let budget = prompt_max_chars();
        let (tools_num, tools_den) = prompt_tools_fraccion();
        let (tools_to_send, tools_dropped) =
            recortar_tools(tools, budget.saturating_mul(tools_num) / tools_den);
        let tools_chars: usize = tools_to_send.iter().map(json_serialized_chars).sum();
        let (msgs, chars_trimmed) = recortar_mensajes(msgs, tools_chars, budget);
        if chars_trimmed > 0 {
            trace.push(format!(
                "prompt recortado: {} caracteres fuera (presupuesto {})",
                chars_trimmed, budget
            ));
        }
        if tools_dropped > 0 {
            trace.push(format!(
                "tools recortadas: {} fuera (presupuesto {} chars; el proveedor cuenta mensajes Y tools)",
                tools_dropped, budget
            ));
        }

        let is_native = es_gemini_nativo(&p.endpoint);
        let req = if is_native {
            let (contents, notes) = openai_a_gemini_contents(&msgs);
            for n in &notes {
                trace.push(format!("gemini nativo: {}", n));
            }
            let mut body = json!({
                "contents": contents,
                "generationConfig": {
                    "maxOutputTokens": capped_max_tokens,
                    "temperature": 0.3,
                }
            });
            if !tools_to_send.is_empty() {
                body["tools"] = match fmt_tools {
                    crate::model_catalog::ToolFormatter::GeminiNativo => {
                        tools_openai_a_gemini(&tools_to_send)
                    }
                    _ => json!(tools_to_send),
                };
            }
            if !effective_sys.trim().is_empty() {
                body["systemInstruction"] = json!({ "parts": [ { "text": effective_sys } ] });
            }
            LlmRequest {
                // MEASURED (2026-12-17): the native API takes the credential in
                // the query string (`?key=`).  It travels ONLY there: the
                // request does not carry the header, so the secret has ONE
                // place to be redacted from.
                endpoint: url_gemini_nativo_con_clave(&p.endpoint, &p.model, &key),
                model: p.model.clone(),
                api_key: String::new(),
                auth_type: "goog_key".to_string(),
                body,
            }
        } else if fmt_tools == crate::model_catalog::ToolFormatter::AnthropicTools {
            // Pattern 5(c): emit true Anthropic Messages JSON (`system` at top level,
            // `input_schema` tools, object `tool_choice`).
            let body = cuerpo_anthropic(&p.model, capped_max_tokens, 0.3, &msgs, &tools_to_send);
            LlmRequest {
                endpoint: p.endpoint.clone(),
                model: p.model.clone(),
                api_key: key.clone(),
                auth_type: p.auth_type.clone(),
                body,
            }
        } else {
            let mut payload = json!({
                "model": p.model,
                "messages": msgs,
                "max_tokens": capped_max_tokens,
                "temperature": 0.3
            });
            // Send `tools` only when non-empty and supported natively by the model.
            if !tools_to_send.is_empty() && fmt_tools != crate::model_catalog::ToolFormatter::Texto
            {
                payload["tools"] = json!(tools_to_send);
                payload["tool_choice"] = json!("auto");
            } else if !tools_to_send.is_empty() {
                // Model lacks structured tool calling: tools were embedded in `effective_sys`.
                trace.push(format!(
                    "{} => tools como TEXTO (el modelo {} no habla tool-calling)",
                    p.id, p.model
                ));
            }
            LlmRequest {
                endpoint: p.endpoint.clone(),
                model: p.model.clone(),
                api_key: key.clone(),
                auth_type: p.auth_type.clone(),
                body: payload,
            }
        };

        let prompt_chars: usize = msgs.iter().map(message_content_chars).sum();
        // MEASURED (2026-12-17): the native URL of Google AI Studio carries
        // the credential in the query string, so the trace redacts it before
        // it reaches a log, an artifact or the state file.
        trace.push(format!(
            "{} => POST {} modelo={} prompt={} chars system={} chars max_tokens={}",
            p.id,
            redact_secret(&req.endpoint, &key),
            p.model,
            prompt_chars,
            effective_sys.chars().count(),
            capped_max_tokens
        ));

        // v16 (DEFECT-05): retry with backoff only on retryable errors
        // (429, 5xx, transport, timeout); never retry 401/404.
        let mut attempt: u32 = 0;
        let err: Option<ProviderError>;
        loop {
            match deps.transport.post(&req, deps.timeout) {
                Ok(resp) => {
                    if resp.status >= 400 {
                        let e = parse_provider_error_con_retry(
                            &p.id,
                            resp.status,
                            &resp.body,
                            resp.retry_after,
                        )
                        .redacted(&key);
                        if e.retryable() && attempt < deps.retries {
                            attempt += 1;
                            // Pattern 5: honor the server's `Retry-After` when present.
                            (deps.dormir)(provider_retry::espera_reintento(
                                deps.backoff_ms,
                                attempt,
                                e.retry_after(),
                            ));
                            continue;
                        }
                        err = Some(e);
                        break;
                    }
                    match if is_native {
                        parse_gemini_nativo(&p.id, &resp.body)
                    } else if fmt_tools == crate::model_catalog::ToolFormatter::AnthropicTools {
                        parse_anthropic_reply(&p.id, &resp.body)
                    } else {
                        parse_provider_reply(&p.id, &resp.body)
                    } {
                        Ok(parsed) => {
                            // v16 (DEFECT-08): record native tool calls requested by the model.
                            for tc in &parsed.tool_calls {
                                tools_used.push(format!("provider_tool:{}", tc.name));
                            }
                            // Recover text-encoded tool calls (e.g., MiniMax `<invoke>`) when no
                            // structured `tool_calls` were returned, and strip markers from prose.
                            let (tool_calls, reply) = if parsed.tool_calls.is_empty() {
                                let (cs, clean) = tool_calls_en_texto(&parsed.content);
                                if cs.is_empty() {
                                    (Vec::new(), parsed.content)
                                } else {
                                    for tc in &cs {
                                        tools_used.push(format!("provider_tool:{}", tc.name));
                                    }
                                    (cs, clean)
                                }
                            } else {
                                (parsed.tool_calls.clone(), parsed.content)
                            };
                            let tokens_in = parsed.prompt_tokens;
                            let tokens_out = parsed.completion_tokens;
                            let total_tokens =
                                parsed.tokens_used.max(tokens_in.saturating_add(tokens_out));
                            crate::quota_guard::registrar_uso(&p.id, total_tokens, None);
                            // Clear stale pause status once a provider succeeds.
                            crate::quota_guard::marcar_operativo(&p.id);
                            // Feed real outcome back into delegation EWMA telemetry.
                            crate::delegate::registrar_intento(
                                &p.id,
                                &p.model,
                                tokens_in.min(u32::MAX as u64) as u32,
                                tokens_out.min(u32::MAX as u64) as u32,
                                true,
                                None,
                            );
                            let _ = record_daily_spend(
                                &p.id,
                                &p.model,
                                tokens_in,
                                tokens_out,
                                total_tokens,
                            );
                            // v16 (DEFECT-18): expose provider tier in trace.
                            trace.push(format!("{} => OK (tier {})", p.id, p.tier));
                            return ChatResult {
                                reply,
                                reasoning: parsed.reasoning,
                                model_id: p.id.clone(),
                                model_name: p.name.clone(),
                                vendor: p.vendor.clone(),
                                latency_ms: (t0.elapsed().as_secs_f64() * 1000.0).round(),
                                tokens_used: parsed.tokens_used,
                                prompt_tokens: tokens_in,
                                completion_tokens: tokens_out,
                                tools_used,
                                fallback_used: idx > 0,
                                quota: Some(crate::quota_guard::snapshot_compacto_de(Some(&p.id))),
                                provider_trace: trace,
                                finish_reason: parsed.finish_reason.clone(),
                                tool_calls,
                            };
                        }
                        Err(e) => {
                            err = Some(e.redacted(&key));
                            break;
                        }
                    }
                }
                Err(e) => {
                    let e = e.redacted(&key);
                    if e.retryable() && attempt < deps.retries {
                        attempt += 1;
                        (deps.dormir)(provider_retry::espera_reintento(
                            deps.backoff_ms,
                            attempt,
                            e.retry_after(),
                        ));
                        continue;
                    }
                    err = Some(e);
                    break;
                }
            }
        }

        if let Some(e) = &err {
            // Register HTTP 429/402 with `quota_guard` (preserving `Retry-After`) so
            // subsequent turns pause instead of hammering a rate-limited provider.
            if let Some(st) = e.status() {
                if st == 429 {
                    crate::quota_guard::registrar_error_cuota_con_retry_after(
                        &p.id,
                        st,
                        &format!("{} rate limit", e.detail()),
                        e.retry_after(),
                    );
                } else if st == 402 {
                    crate::quota_guard::registrar_error_cuota_con_retry_after(
                        &p.id,
                        st,
                        &format!("{} insufficient credit", e.detail()),
                        e.retry_after(),
                    );
                }
            }
            // v16 (DEFECT-02): `e` is already redacted before recording/tracing.
            crate::delegate::registrar_intento(&p.id, &p.model, 0, 0, false, Some(&e.to_string()));
            errors.push(format!(
                "{}: {}",
                p.id,
                truncar(&e.to_string(), error_detalle_chars())
            ));
            let wait_note = match e.retry_after() {
                Some(s) => format!(" (retry_after {}s)", s),
                None => String::new(),
            };
            trace.push(format!(
                "{} => {}{}",
                p.id,
                truncar(&e.to_string(), traza_detalle_chars()),
                wait_note
            ));
        }
    }

    // Final guaranteed offline fallback to Local SEERE v12 Rust GBNF.
    let (_, pol) = crate::power_policy::current_policy();
    let res = deps.local.run(&enriched_prompt, pol.max_turns.max(1));
    let ans = res["answer"]
        .as_str()
        .unwrap_or("Sin respuesta")
        .to_string();
    collect_local_tools(&res, &mut tools_used);
    let note = if errors.is_empty() {
        ans
    } else {
        format!(
            "{}\n\n[Fallback offline activo — errores cloud: {}]",
            ans,
            errors.join(" | ")
        )
    };
    trace.push("local-seere => OK (offline, último recurso)".to_string());
    ChatResult {
        reply: note,
        reasoning: String::new(),
        model_id: "local-seere".to_string(),
        model_name: "Local SEERE v12 (Offline Fallback)".to_string(),
        vendor: "Local-Exynos".to_string(),
        latency_ms: (t0.elapsed().as_secs_f64() * 1000.0).round(),
        tokens_used: res["tokens"].as_u64().unwrap_or(0),
        prompt_tokens: 0,
        completion_tokens: 0,
        tools_used,
        fallback_used: true,
        quota: Some(crate::quota_guard::snapshot_compacto()),
        provider_trace: trace,
        finish_reason: String::new(),
        tool_calls: Vec::new(),
    }
}

/// Sleeps for the computed retry delay (no-op when zero, e.g., in tests).
///
/// Pattern 5: delay is computed by [`provider_retry::espera_reintento`],
/// factoring in any server-supplied `Retry-After`.
///
/// Default value for [`ChatDeps::dormir`]; tests override it to record delays
/// without blocking.
pub fn dormir_espera(espera: Duration) {
    if espera.is_zero() {
        return;
    }
    std::thread::sleep(espera);
}

/// Probes a provider by sending a minimal `"OK"` health-check prompt.
pub fn test_provider_connection(id: &str) -> Value {
    let t0 = Instant::now();
    let res = execute_chat(
        "Responde exactamente: OK",
        Some(id),
        None,
        Some("Reply OK only."),
        24,
    );
    json!({
        "status": if res.model_id == id || (!res.fallback_used && !res.reply.is_empty()) { "OK" } else { "FALLBACK" },
        "requested": id,
        "resolved_model": res.model_id,
        "reply": res.reply,
        "latency_ms": (t0.elapsed().as_secs_f64() * 1000.0).round(),
        "fallback_used": res.fallback_used
    })
}

#[cfg(test)]
mod tool_trimming_tests {
    use super::*;

    fn tool(name: &str, len: usize) -> Value {
        json!({
            "type": "function",
            "function": {
                "name": name,
                "description": "x".repeat(len),
                "parameters": {"type": "object", "properties": {}}
            }
        })
    }

    #[test]
    fn fitting_tools_are_untouched() {
        let tools = vec![tool("a", 10), tool("b", 10)];
        let (out, dropped) = recortar_tools(&tools, 10_000);
        assert_eq!(dropped, 0);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], tools[0]);
    }

    #[test]
    fn oversized_tool_list_is_trimmed_to_budget() {
        // MEASURED (2026-11-28): Antigravity LS sends 18 `functionDeclarations`
        // (tens of KB) while the provider counts messages + tools against 16,000.
        let tools: Vec<Value> = (0..18).map(|i| tool(&format!("t{}", i), 2_000)).collect();
        let (out, dropped) = recortar_tools(&tools, 8_000);
        assert!(dropped > 0, "at least one tool must be dropped");
        assert_eq!(out.len() + dropped, 18);
        let chars: usize = out.iter().map(json_serialized_chars).sum();
        assert!(chars <= 8_000, "trimmed tools must fit budget: {}", chars);
        // Tools are dropped from last to first so the first tool stays intact.
        assert_eq!(
            out[0].pointer("/function/name").and_then(|n| n.as_str()),
            Some("t0")
        );
    }

    #[test]
    fn zero_budget_disables_tool_trimming() {
        let tools = vec![tool("a", 100)];
        let (out, dropped) = recortar_tools(&tools, 0);
        assert_eq!(dropped, 0);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn huge_single_tool_keeps_truncated_description() {
        // When even the first tool exceeds the budget, retain it with a short description.
        let tools = vec![tool("giant", 50_000)];
        let (out, dropped) = recortar_tools(&tools, 1_000);
        assert_eq!(out.len(), 1, "at least one tool is always kept");
        assert_eq!(dropped, 0);
        let desc = out[0]
            .pointer("/function/description")
            .and_then(|d| d.as_str())
            .unwrap_or("");
        assert!(desc.chars().count() <= 200, "description must be truncated");
    }
}

#[cfg(test)]
mod gemini_native_tests {
    use super::*;

    fn count_parts(c: &Value, key: &str) -> usize {
        c.get("parts")
            .and_then(|p| p.as_array())
            .map(|a| a.iter().filter(|p| p.get(key).is_some()).count())
            .unwrap_or(0)
    }

    /// Asserts the three structural invariants required by Gemini `contents`.
    fn assert_valid(contents: &[Value]) {
        assert!(!contents.is_empty(), "conversation cannot become empty");
        assert_eq!(
            contents[0].get("role").and_then(|r| r.as_str()),
            Some("user"),
            "rule 1: contents[0] must be a user turn"
        );
        for i in 1..contents.len() {
            let prev = contents[i - 1]
                .get("role")
                .and_then(|r| r.as_str())
                .unwrap_or("");
            let cur = contents[i]
                .get("role")
                .and_then(|r| r.as_str())
                .unwrap_or("");
            assert_ne!(prev, cur, "rule 2: turns must alternate (index {})", i);
        }
        for i in 0..contents.len() {
            let calls = count_parts(&contents[i], "functionCall");
            if calls == 0 || i + 1 >= contents.len() {
                continue;
            }
            let resps = count_parts(&contents[i + 1], "functionResponse");
            assert_eq!(
                calls, resps,
                "rule 3 at turn {}: {} calls vs {} responses",
                i, calls, resps
            );
        }
    }

    fn tool_call(id: &str, name: &str) -> Value {
        json!({
            "id": id,
            "type": "function",
            "function": {"name": name, "arguments": "{\"p\":\"x\"}"}
        })
    }

    #[test]
    fn google_endpoint_is_native_gemini() {
        // MEASURED (2026-11-28): OpenAI-compat endpoint returned HTTP 400 on
        // function call turn ordering.
        let compat = "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions";
        assert!(es_gemini_nativo(compat));
        assert_eq!(
            url_gemini_nativo(compat, "gemini-3.8-flash"),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.8-flash:generateContent"
        );
        assert!(!es_gemini_nativo(
            "https://api.groq.com/openai/v1/chat/completions"
        ));
        assert!(!es_gemini_nativo(
            "http://127.0.0.1:8081/v1/chat/completions"
        ));
    }

    #[test]
    fn normal_conversation_alternates_and_pairs_calls() {
        let msgs = vec![
            json!({"role": "user", "content": "hello"}),
            json!({"role": "assistant", "tool_calls": [tool_call("call_1", "read")]}),
            json!({"role": "tool", "tool_call_id": "call_1", "content": "{\"ok\":true}"}),
            json!({"role": "assistant", "content": "done"}),
            json!({"role": "user", "content": "thanks"}),
        ];
        let (contents, notes) = openai_a_gemini_contents(&msgs);
        assert_valid(&contents);
        assert_eq!(contents.len(), 5, "no turns should be dropped: {:?}", notes);
        let model_turns: Vec<&Value> = contents
            .iter()
            .filter(|c| c.get("role").and_then(|r| r.as_str()) == Some("model"))
            .collect();
        assert_eq!(model_turns.len(), 2);
        assert_eq!(count_parts(model_turns[0], "functionCall"), 1);
    }

    #[test]
    fn parallel_tool_calls_merge_into_single_turn() {
        // MEASURED (2026-11-28): Gemini rejects consecutive `user` turns, so
        // parallel tool responses must merge into a single turn.
        let msgs = vec![
            json!({"role": "user", "content": "read two files"}),
            json!({
                "role": "assistant",
                "tool_calls": [tool_call("call_1", "read"), tool_call("call_2", "read")]
            }),
            json!({"role": "tool", "tool_call_id": "call_1", "content": "\"a\""}),
            json!({"role": "tool", "tool_call_id": "call_2", "content": "\"b\""}),
            json!({"role": "user", "content": "continue"}),
        ];
        let (contents, _notes) = openai_a_gemini_contents(&msgs);
        assert_valid(&contents);
        let model = contents
            .iter()
            .find(|c| c.get("role").and_then(|r| r.as_str()) == Some("model"))
            .expect("model turn present");
        assert_eq!(
            count_parts(model, "functionCall"),
            2,
            "both tool calls stay in the same model turn"
        );
        let total_resps: usize = contents
            .iter()
            .map(|c| count_parts(c, "functionResponse"))
            .sum();
        assert_eq!(total_resps, 2, "both tool responses are preserved");
    }

    #[test]
    fn truncated_history_leaves_no_invalid_turns() {
        // Real mobile case: trimming history from the front leaves a leading
        // model turn whose tool response then becomes orphaned.
        let msgs = vec![
            json!({"role": "assistant", "tool_calls": [tool_call("call_1", "read")]}),
            json!({"role": "tool", "tool_call_id": "call_1", "content": "\"a\""}),
            json!({"role": "user", "content": "continue"}),
        ];
        let (contents, notes) = openai_a_gemini_contents(&msgs);
        assert_valid(&contents);
        assert_eq!(contents.len(), 1, "only the final user turn should remain");
        assert!(
            notes.iter().any(|n| n.contains("contents[0]")),
            "repair note should mention contents[0]: {:?}",
            notes
        );
    }

    #[test]
    fn orphan_tool_response_is_removed() {
        let msgs = vec![
            json!({"role": "user", "content": "hello"}),
            json!({"role": "tool", "tool_call_id": "call_x", "content": "\"a\""}),
            json!({"role": "user", "content": "continue"}),
        ];
        let (contents, notes) = openai_a_gemini_contents(&msgs);
        assert_valid(&contents);
        let total_resps: usize = contents
            .iter()
            .map(|c| count_parts(c, "functionResponse"))
            .sum();
        assert_eq!(total_resps, 0, "orphan tool response must not be sent");
        assert!(!notes.is_empty(), "repair note should be recorded: {:?}", notes);
    }

    #[test]
    fn tools_translate_to_function_declarations() {
        let tools = vec![json!({
            "type": "function",
            "function": {
                "name": "read",
                "description": "reads a file",
                "parameters": {"type": "object", "properties": {"p": {"type": "string"}}}
            }
        })];
        let v = tools_openai_a_gemini(&tools);
        let decls = v[0]["functionDeclarations"]
            .as_array()
            .expect("functionDeclarations array");
        assert_eq!(decls.len(), 1);
        assert_eq!(decls[0]["name"], "read");
        assert_eq!(decls[0]["description"], "reads a file");
        assert!(decls[0]["parameters"].is_object());
    }

    #[test]
    fn native_response_parses_text_calls_and_thoughts() {
        // MEASURED (2026-11-28): native API returns `candidates`, not `choices`.
        let body = r#"{
            "candidates": [{
                "content": {"role": "model", "parts": [
                    {"text": "I will read it"},
                    {"functionCall": {"name": "read", "args": {"p": "a.txt"}}},
                    {"text": "internal thought", "thought": true}
                ]},
                "finishReason": "STOP"
            }],
            "usageMetadata": {"promptTokenCount": 11, "candidatesTokenCount": 7, "totalTokenCount": 18}
        }"#;
        let r = parse_gemini_nativo("google-ai-studio", body).expect("valid response");
        assert!(r.content.contains("I will read it"));
        assert!(
            !r.content.contains("internal thought"),
            "thought parts must be separated from content"
        );
        assert_eq!(r.reasoning, "internal thought");
        assert_eq!(r.tool_calls.len(), 1);
        assert_eq!(r.tool_calls[0].name, "read");
        assert_eq!(r.tool_calls[0].arguments["p"], "a.txt");
        assert_eq!(r.prompt_tokens, 11);
        assert_eq!(r.completion_tokens, 7);
        assert_eq!(r.tokens_used, 18);
        assert_eq!(r.finish_reason, "STOP");
    }

    #[test]
    fn provider_error_is_not_treated_as_reply() {
        let e = parse_gemini_nativo(
            "google-ai-studio",
            r#"{"error": {"message": "quota exceeded"}}"#,
        )
        .unwrap_err();
        assert!(format!("{:?}", e).contains("quota exceeded"));
    }
}

/// Strict cascade tests (explicit user choice is respected without failover).
#[cfg(test)]
mod strict_cascade_tests {
    use super::*;

    fn entry(id: &str, tier: &str) -> ProviderEntry {
        ProviderEntry {
            id: id.to_string(),
            name: id.to_string(),
            vendor: "Test".to_string(),
            endpoint: "https://example.test/v1/chat/completions".to_string(),
            model: format!("{}/model", id),
            api_key: "k".to_string(),
            auth_type: "bearer".to_string(),
            tier: tier.to_string(),
            free_signup_url: String::new(),
            enabled: true,
            supports_reasoning: true,
            modo: String::new(),
        }
    }

    fn vault(ids: &[(&str, &str)]) -> ProviderVault {
        ProviderVault {
            default_model: ids.first().map(|x| x.0.to_string()).unwrap_or_default(),
            providers: ids.iter().map(|(i, t)| entry(i, t)).collect(),
        }
    }

    #[test]
    fn normal_cascade_includes_fallbacks() {
        let v = vault(&[("a", "free"), ("b", "free")]);
        let (c, _) = build_candidates(&v, "a", &ChatPolicy::default());
        assert!(
            c.len() >= 2,
            "normal cascade keeps fallback candidates: {:?}",
            c.len()
        );
    }

    #[test]
    fn strict_cascade_includes_only_requested_provider() {
        let v = vault(&[("a", "free"), ("b", "free")]);
        let (c, _) = build_candidates_strict(&v, "a", &ChatPolicy::default());
        assert_eq!(c.len(), 1, "only requested provider: {:?}", c.len());
        assert_eq!(c[0].id, "a");
    }

    #[test]
    fn strict_cascade_reports_missing_provider() {
        let v = vault(&[("a", "free")]);
        let (c, notes) = build_candidates_strict(&v, "zzz", &ChatPolicy::default());
        assert!(c.is_empty());
        assert!(
            notes.iter().any(|n| n.contains("NO ESTA EN EL VAULT")),
            "missing-provider reason travels to caller: {:?}",
            notes
        );
    }
}

#[cfg(test)]
mod prompt_budget_tests {
    use super::*;

    // MEASURED 2026-11-27 (mobile capture): `pollinations-free` enforces a
    // 16,000-character ceiling across messages and tools (HTTP 413 beyond it).

    #[test]
    fn short_prompt_is_untouched() {
        let (txt, removed) = recortar_prompt("hello", 1000);
        assert_eq!(txt, "hello");
        assert_eq!(removed, 0);
    }

    #[test]
    fn long_prompt_is_trimmed_to_budget() {
        let long = "word ".repeat(7_000); // 35,000 characters
        let (txt, removed) = recortar_prompt(&long, 12_000);
        assert!(removed > 0, "must remove characters");
        assert!(
            txt.chars().count() <= 12_000,
            "trimmed text must fit budget: {}",
            txt.chars().count()
        );
        assert!(txt.contains("characters omitted"), "trim marker is present");
    }

    #[test]
    fn trim_keeps_head_and_tail() {
        let long = format!("{}FINAL{}", "A".repeat(20_000), "FINAL");
        let (txt, _) = recortar_prompt(&long, 4_000);
        assert!(txt.starts_with("AAAA"), "preserves head");
        assert!(txt.trim_end().ends_with("FINAL"), "preserves tail");
    }

    #[test]
    fn default_budget_fits_strictest_provider_limit() {
        assert!(
            PROMPT_MAX_CHARS <= PROMPT_LIMITE_ESTRICTO,
            "budget {} > strict limit {}",
            PROMPT_MAX_CHARS,
            PROMPT_LIMITE_ESTRICTO
        );
        assert_eq!(PROMPT_LIMITE_ESTRICTO_PROVEEDOR, "pollinations-free");
    }

    #[test]
    fn budget_can_be_adjusted_via_env_or_knob() {
        // 0 disables trimming (debugging); otherwise reads env var or effective_config knob.
        let p = prompt_max_chars();
        let cfg = crate::effective_config::u64_de(
            "proveedores.prompt_max_chars",
            PROMPT_MAX_CHARS as u64,
        ) as usize;
        assert!(
            p == 0 || p == cfg,
            "budget must come from env override or effective_config knob"
        );
    }
}
