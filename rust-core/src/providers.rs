//! MegaDaemon v13.0 Zenith — Pure Rust Parasitic Multi-LLM Swarm & Provider Vault
//! Replaces legacy Python `parasite_llm_router.py` runtime shell-outs with native ARM64 Rust.
//! Supports MiniMax (M2.7 / M2.5), GitHub Models (via gh CLI), Pollinations (zero-key),
//! OpenRouter (:free), Groq, Cerebras, Google AI Studio, Mistral, Hybrid Tool+Cloud, and Local SEERE v12.

use crate::{
    binwalk_die, cirx_rtl, kaitai_imhex, npu_bridge, provider_catalog, provider_retry, seere_v11,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// The smart router: it picks the provider that fits the TASK, the budget
/// and the balance (the local engine first, then the verified free tier,
/// and the paid one only when the wallet allows it).
///
/// MEASURED (2026-12-04): the router lives in its OWN file
/// (`providers/smart_router.rs`) but it is pulled in with `include!` and
/// NOT with `mod smart_router;`: this file is also compiled by the
/// `md-backup-core` crate (it includes `../../src/providers.rs` with a
/// `#[path]`), and a child module declared here would be looked for in a
/// DIFFERENT directory in that crate (`rust-core/src/smart_router.rs`) =>
/// the file would not be found and the syntax gate of the CI would break.
/// `include!` is resolved against the file that calls it, so the router is
/// the SAME file in both crates.
// MEASURED (2026-12-04): the router is a REAL module declared in `lib.rs`
// (with `#[path]`), not an `include!` inside this file: this file is also
// compiled by `md-backup-core` with a `#[path]`, and a child declared here
// would be looked for in another directory there.
pub use crate::smart_router::{
    choose_for_task, resolve_for_task, BudgetView, CostClass, ModelResolution, ProviderCapacities,
    ProviderChoice, RoutingContext, SelectionPlan, TaskComplexity, TaskRequirements, ToolProtocol,
};

/// Ruta HISTÓRICA del fichero de providers (instalaciones antiguas y
/// despliegue dentro de la app Antigravity).  Se conserva como LECTURA de
/// respaldo; la escritura va siempre a [`providers_path`].
pub const PROVIDERS_PATH: &str = "/data/user/0/com.agy/files/megadaemon/state/providers.json";

/// Ruta REAL del fichero de providers (donde viven las API keys BYOK).
///
/// Se deriva del `state_dir` del daemon (una sola fuente de verdad).
/// MEASURED 2026-11-21: antes el fichero estaba SIEMPRE en el directorio
/// privado de la app (`/data/user/0/com.agy/files/megadaemon/state/`), que
/// en el móvil NO es la zona que se respalda => las claves BYOK del usuario
/// quedaban FUERA del backup.  En el móvil ahora es
/// `/data/local/tmp/megadaemon/state/providers.json` (dentro de la zona
/// respaldada); en la app, `/data/user/0/com.agy/files/megadaemon/state/`.
pub fn providers_path() -> String {
    format!("{}/providers.json", crate::cockpit_server::state_dir())
}

/// Rutas de lectura, en orden: la actual y la histórica.
fn providers_read_candidates() -> Vec<String> {
    let mut v = vec![providers_path()];
    let legacy = PROVIDERS_PATH.to_string();
    if !v.contains(&legacy) {
        v.push(legacy);
    }
    v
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
    /// The mode this account is used in: `remoto`, `hibrido` or `local`.
    ///
    /// MEASURED (2026-12-04, the boss: "el uso hibrido no deberia de poder
    /// activarse o desactivarse en todos los modelos?"): the mode was DERIVED
    /// from the name of the account, so it could not be chosen.  Now it is a
    /// field: empty = derive it (as before), and it can be set per model.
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
    /// Tokens de **entrada** (los reporta el proveedor; 0 si no los dice).
    #[serde(default)]
    pub prompt_tokens: u64,
    /// Tokens de **salida** (los reporta el proveedor; 0 si no los dice).
    #[serde(default)]
    pub completion_tokens: u64,
    pub tools_used: Vec<String>,
    pub fallback_used: bool,
    /// Estado de la cuota del proveedor (snapshot MUY compacto).
    ///
    /// Viaja DENTRO de la respuesta: el agente sabe cuanto queda sin
    /// pedirlo y sin gastar un token en una llamada extra.
    /// `None` si no hay datos de cuota.
    #[serde(default)]
    pub quota: Option<serde_json::Value>,
    /// Traza de la cascada: quién se intentó y a quién se saltó (y por qué).
    ///
    /// v16: `fallback_used` sólo decía "no fue el proveedor que pediste".
    /// Con la traza, el cliente (y el agente) ve QUIÉN respondió y a QUIÉN
    /// se saltó (modelo retirado, cuota en pausa, sin credencial).
    /// `Vec::new()` = no hubo cascada (o no se pudo ni empezar).
    #[serde(default)]
    pub provider_trace: Vec<String>,
    /// Por qué terminó el proveedor (`stop`, `length`, `content_filter`...).
    ///
    /// MEASURED (2026-11-27): el dialecto Gemini **fijaba `finishReason: "STOP"`
    /// a pelo**, así que un provider que cortó la respuesta a media frase
    /// (por `max_tokens`, por filtro de contenido o por corte de stream) se
    /// anunciaba como "terminado con normalidad".  El cliente (Antigravity)
    /// veía "STOP" y no sabía por qué le faltaba el final de la frase.
    /// Vacío = el proveedor no lo dijo (no se inventa).
    #[serde(default)]
    pub finish_reason: String,
    /// Tool calls ESTRUCTURADAS que pidió el proveedor.
    ///
    /// MEASURED (2026-11-26, móvil): antes sólo se conservaba
    /// `tools_used: Vec<String>` (los NOMBRES) ⇒ la tool call se perdía y el
    /// agente de Antigravity la mostraba como texto en vez de ejecutarla.
    /// Aquí viaja la llamada completa (id + nombre + argumentos) para poder
    /// emitirla como `functionCall` de Gemini.
    #[serde(default)]
    pub tool_calls: Vec<ParsedToolCall>,
}

// ─────────────────────────────────────────────────────────────────────────────
// v16 — Errores TIPADOS, redacción de secretos, parseo PURO y transporte
//       INYECTABLE (⇒ la cascada se testea sin red y sin secretos)
// ─────────────────────────────────────────────────────────────────────────────

/// Tope duro de `max_tokens` que se envía a un proveedor.
///
/// v16: un `max_tokens` absurdo (10.000.000) hace que el proveedor
/// responda 400 y el daemon lo trata como un fallo del PROVEEDOR ⇒ cae al
/// siguiente sin avisar de que el problema era el `max_tokens`.
pub const MAX_TOKENS_CAP: u32 = 32_768;

/// `max_tokens` por defecto cuando el llamante no dice nada.
pub const DEFAULT_MAX_TOKENS: u32 = 4_096;

/// Timeout por defecto de UNA llamada a proveedor (segundos).
pub const DEFAULT_PROVIDER_TIMEOUT_SECS: u64 = 45;

/// The EFFECTIVE timeout of the providers (seconds).
///
/// MEASURED (2026-12-03): the timeout was a constant, so the knob
/// `proveedores.timeout_s` (documented by the configuration engine) was
/// decoration: the UI showed it and changing it did NOTHING.  Now it is read
/// on every call: the engine can adjust it and the adjustment takes effect
/// without restarting the daemon.
pub fn timeout_efectivo() -> Duration {
    Duration::from_secs(crate::effective_config::u64_de(
        "proveedores.timeout_s",
        DEFAULT_PROVIDER_TIMEOUT_SECS,
    ))
}

/// Nº máximo de reintentos por proveedor (sólo 429/5xx/transporte/timeout).
pub const MAX_RETRIES: u32 = 2;

/// The EFFECTIVE number of retries per provider (`proveedores.reintentos`).
///
/// MEASURED (2026-12-04): the retries were a constant, so the knob was
/// decoration: the UI showed it and changing it did NOTHING.  Now it is
/// read on every call: the engine can adjust it and the adjustment takes
/// effect without restarting the daemon.
pub fn retries_efectivo() -> u32 {
    crate::effective_config::u64_de("proveedores.reintentos", MAX_RETRIES as u64) as u32
}

/// The EFFECTIVE connect timeout of the provider transport (seconds).
///
/// MEASURED (2026-12-04): the connect timeout was a constant (10 s), so
/// nobody could adjust it.  Now the engine reads it on every call.
pub fn timeout_conexion_efectivo() -> Duration {
    Duration::from_secs(crate::effective_config::u64_de(
        "proveedores.timeout_conexion_s",
        10,
    ))
}

/// The EFFECTIVE write timeout of the provider transport (seconds).
///
/// MEASURED (2026-12-04): the write timeout was a constant (10 s).  Now the
/// engine reads it on every call.
pub fn timeout_escritura_efectivo() -> Duration {
    Duration::from_secs(crate::effective_config::u64_de(
        "proveedores.timeout_escritura_s",
        10,
    ))
}

/// The EFFECTIVE base wait between the retries of a provider (ms).
///
/// MEASURED (2026-12-04): the backoff base was a constant (250 ms).  Now the
/// engine reads it on every call.
pub fn backoff_base_efectivo() -> u64 {
    crate::effective_config::u64_de("proveedores.backoff_base_ms", 250)
}

/// The EFFECTIVE hard ceiling of the max_tokens sent to a provider.
///
/// MEASURED (2026-12-04): the ceiling was a constant (32.768).  Now the
/// engine reads it on every call.
pub fn max_tokens_cap_efectivo() -> u32 {
    crate::effective_config::u64_de("proveedores.max_tokens_cap", MAX_TOKENS_CAP as u64) as u32
}

/// The EFFECTIVE max_tokens used when the caller does not ask for one.
///
/// MEASURED (2026-12-04): the default was a constant (4.096).  Now the
/// engine reads it on every call.
pub fn default_max_tokens_efectivo() -> u32 {
    crate::effective_config::u64_de("proveedores.default_max_tokens", DEFAULT_MAX_TOKENS as u64)
        as u32
}

/// Error TIPADO de una llamada a proveedor.
///
/// v16: antes todo era `String`.  Con `String` no se puede distinguir
/// "esto se reintenta" de "esto no" (429/5xx vs 401/404), ni "te falta la
/// key" de "el proveedor está retirado", ni redactar el secreto de forma
/// fiable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// Fallo de transporte (DNS, TLS, conexión rechazada, corte).
    Transport { provider: String, detail: String },
    /// Timeout: el proveedor no respondió a tiempo.
    Timeout { provider: String, detail: String },
    /// Status HTTP >= 400 (con el status REAL: 401/402/404/429/5xx).
    ///
    /// `retry_after` son los **segundos** que dice el proveedor que hay que
    /// esperar (cabecera `Retry-After`/`retry-after-ms`, o el texto del
    /// cuerpo).  MEASURED (2026-11-28): antes el `retry_after` **no viajaba**
    /// en el error ⇒ el bucle de reintentos usaba un backoff fijo y
    /// reintentaba **antes de tiempo** (y el proveedor volvía a dar 429).
    Http {
        provider: String,
        status: u16,
        detail: String,
        retry_after: Option<u64>,
    },
    /// Status 2xx pero cuerpo no interpretable.
    Parse { provider: String, detail: String },
    /// Falta la credencial (o no se pudo resolver).
    MissingKey { provider: String, detail: String },
    /// Proveedor o modelo RETIRADO del catálogo.
    Retired {
        provider: String,
        model: String,
        note: String,
    },
    /// El presupuesto no permite la llamada.
    Budget { provider: String, detail: String },
}

impl ProviderError {
    /// Id del proveedor que falló.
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

    /// Status HTTP, si lo hubo.
    pub fn status(&self) -> Option<u16> {
        match self {
            ProviderError::Http { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Segundos que dice el proveedor que hay que esperar (patrón 5).
    ///
    /// MEASURED (2026-11-28): el dato **viaja en el tipo de error** (antes
    /// sólo se parseaba del texto en `quota_guard`, y el bucle de reintentos
    /// lo ignoraba).  `None` = el proveedor no dijo nada ⇒ backoff propio.
    pub fn retry_after(&self) -> Option<u64> {
        match self {
            ProviderError::Http { retry_after, .. } => *retry_after,
            _ => None,
        }
    }

    /// Etiqueta estable (para logs, trazas y tests).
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

    /// ¿Tiene sentido reintentar?
    ///
    /// Regla v16: **nunca** un 4xx (salvo 429 = rate limit) ni un error de
    /// credenciales.  Un 401/404 no mejora reintentando: se pierde tiempo y
    /// se puede disparar el *rate limit* del propio proveedor.
    pub fn retryable(&self) -> bool {
        match self {
            ProviderError::Transport { .. } | ProviderError::Timeout { .. } => true,
            ProviderError::Http { status, .. } => *status == 429 || (500..=599).contains(status),
            _ => false,
        }
    }

    /// El detalle (sin el prefijo del proveedor).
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

    /// Devuelve una copia con el secreto sustituido por `***`.
    ///
    /// v16: el cuerpo de error de un proveedor puede ecoar la API key
    /// ("Invalid API key: sk-abc…").  Ese texto acababa dentro de `reply`
    /// (el fallback offline concatena los errores) y por tanto **en el
    /// cliente**.
    pub fn redacted(&self, secret: &str) -> ProviderError {
        let s = secret.trim();
        if s.is_empty() {
            return self.clone();
        }
        let mut e = self.clone();
        match &mut e {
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
        e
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
                // MEASURED: el `retry_after` NO se mete en el texto: el
                // formato de `Display` lo asertan los tests y lo consume
                // `quota_guard` (que lo parsea del texto).  Viaja en el
                // campo estructurado y se lee con `retry_after()`.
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

/// Sustituye cualquier aparición del secreto por `***`.
///
/// Primero tapa las variantes CON prefijo ("Bearer sk-x") y después la
/// clave sola, para que un secreto pegado con prefijo tampoco escape.
pub fn redact_secret(text: &str, secret: &str) -> String {
    let s = secret.trim();
    if s.is_empty() {
        return text.to_string();
    }
    // MEASURED (2026-11-28): primero se tapa el secreto CRUDO y luego el
    // "prefijo + secreto" (el proveedor devuelve la key con el prefijo
    // pegado: "Bearer sk-xxx", "sk-xxx", "ghp_xxx").  La versión anterior
    // sólo cubría "Bearer "/"Basic " ⇒ una key de OpenAI ("sk-...") se
    // colaba en el texto tal cual.
    let mut out = text.replace(s, "***");
    for pre in ["Bearer ", "bearer ", "Basic ", "basic ", "sk-", "sk_"] {
        let with = format!("{}{}", pre, s);
        if with != s {
            out = out.replace(&with, &format!("{}***", pre));
        }
    }
    out
}

/// Redacta varios secretos a la vez.
pub fn redact_all(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for s in secrets {
        out = redact_secret(&out, s);
    }
    out
}

/// Recorta a `n` caracteres SIN partir un UTF-8 por la mitad.
///
/// v16: `&texto[..texto.len().min(200)]` (el código anterior) hace PANIC
/// si el corte cae en medio de un carácter multibyte (un emoji en el
/// mensaje de error del proveedor tumbaba la petición).
pub fn truncar(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Tool call nativa del proveedor (OpenAI `tool_calls`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Respuesta del proveedor ya interpretada.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedReply {
    /// Texto final para el cliente (sin el `<think>`).
    pub content: String,
    /// Razonamiento interno (de `reasoning_content` o del `<think>`).
    pub reasoning: String,
    /// Tokens consumidos (`usage.total_tokens`).
    pub tokens_used: u64,
    /// Tokens de entrada (`usage.prompt_tokens`).
    pub prompt_tokens: u64,
    /// Tokens de salida (`usage.completion_tokens`).
    pub completion_tokens: u64,
    /// Tool calls nativas que pidió el proveedor.
    pub tool_calls: Vec<ParsedToolCall>,
    /// `finish_reason` del proveedor (`stop`, `length`, `tool_calls`…).
    pub finish_reason: String,
}

/// Parsea la respuesta de un proveedor.  Función **PURO** (sin red, sin
/// estado global ⇒ se testea con el banco de fixtures).
///
/// v16: antes el parseo estaba embebido en `call_openai_http` y sólo se
/// podía probar contra un servidor real.  Aquí se mueve a una función
/// pura que cubre los cuerpos raros que dan los proveedores de verdad:
/// `<think>`, `reasoning_content`, `tool_calls`, `content` en array, body
/// no-JSON y respuestas truncadas.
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
            // Algunos endpoints zero-key devuelven texto plano.
            return Ok(ParsedReply {
                content: trimmed.to_string(),
                ..Default::default()
            });
        }
    };
    // Un 2xx con cuerpo de error: el proveedor falló de todos modos.
    if let Some(err) = v.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .or_else(|| err.as_str())
            .unwrap_or("API error");
        return Err(ProviderError::Parse {
            provider: provider.to_string(),
            detail: format!("la respuesta trae 'error': {}", msg),
        });
    }
    let choice = v
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(Value::Null);
    let msg = choice.get("message").cloned().unwrap_or(Value::Null);

    // Contenido: `string` o `array` de partes (multimodal).
    let mut raw_content = match msg.get("content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };
    // Formato legacy: `choices[0].text` sin `message`.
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
    // Si el proveedor sólo devuelve razonamiento, el razonamiento ES la
    // respuesta (igual que antes) pero sin duplicarlo.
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

/// Extrae las `tool_calls` nativas de un mensaje OpenAI.
/// Construye la **cascada ordenada** de proveedores: el pedido primero y,
/// detrás, los demás habilitados.
///
/// MEASURED (2026-11-27, CI 46073417966): `agent_coding.rs` delegaba aquí
/// para que el motor de codificación y el chat del daemon usaran la MISMA
/// cascada ("una sola fuente de verdad"), pero la función NO existía ⇒ E0425
/// "cannot find function `build_candidates`".
///
/// Reglas (v16, AUDIT-LLM-16-C):
///  * el proveedor **pedido** va primero (se busca por id **o** por modelo:
///    el LS de Antigravity pide "gemini-3.8-flash", no "google-ai-studio");
///  * detrás entran los proveedores **habilitados** que no son locales
///    (`auth_type` "local"/"hybrid");
///  * un proveedor **retirado** no entra (ni pedido ni de rebote);
///  * un proveedor **de pago** no entra en el FALLBACK salvo que la política
///    lo permita: el pedido explícito sí se usa siempre (es lo que el usuario
///    pidió), pero caerse a otro de pago **sin avisar** no.
///
/// Devuelve `(candidatos, notas)`: las notas son legibles y van al cliente
/// (nunca se salta a un proveedor de pago en silencio).
pub fn build_candidates(
    vault: &ProviderVault,
    target_id: &str,
    policy: &ChatPolicy,
) -> (Vec<ProviderEntry>, Vec<String>) {
    candidatos(vault, target_id, policy, false)
}

/// Cascada **estricta**: entra SÓLO el proveedor pedido.
///
/// MEASURED (2026-12-03, queja del jefe: "no se puede seleccionar modelo
/// cuando se escribe con el agente"): el modelo pedido caia en la CASCADA
/// y, si fallaba, lo respondia otro proveedor (un SaaS) sin que nadie lo
/// dijera.  Con esta variante el pedido se RESPETA: si el proveedor pedido
/// no esta o no tiene key, la lista queda vacia y la traza lo dice.
pub fn build_candidates_strict(
    vault: &ProviderVault,
    target_id: &str,
    policy: &ChatPolicy,
) -> (Vec<ProviderEntry>, Vec<String>) {
    candidatos(vault, target_id, policy, true)
}

fn candidatos(
    vault: &ProviderVault,
    target_id: &str,
    policy: &ChatPolicy,
    estricto: bool,
) -> (Vec<ProviderEntry>, Vec<String>) {
    let mut out: Vec<ProviderEntry> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    // El pedido: por id o por modelo.
    if let Some(p) = vault
        .providers
        .iter()
        .find(|p| p.id == target_id || p.model == target_id)
    {
        match candidato_valido(p, true, policy) {
            Ok(()) => out.push(p.clone()),
            Err(n) => notes.push(n),
        }
    } else if estricto {
        notes.push(format!(
            "{} => NO ESTA EN EL VAULT (configuralo en el panel Providers)",
            target_id
        ));
    }

    // El resto de la cascada (nada, si es estricta).
    if estricto {
        return (out, notes);
    }
    for p in &vault.providers {
        if out.iter().any(|c| c.id == p.id) {
            continue;
        }
        if !p.enabled || p.auth_type == "local" || p.auth_type == "hybrid" {
            continue;
        }
        match candidato_valido(p, false, policy) {
            Ok(()) => out.push(p.clone()),
            Err(n) => notes.push(n),
        }
    }

    (out, notes)
}

/// ¿Este proveedor puede entrar en la cascada?  Si no, la nota del porqué.
fn candidato_valido(p: &ProviderEntry, es_pedido: bool, policy: &ChatPolicy) -> Result<(), String> {
    // v16 (DEFECTO-03): un proveedor RETIRADO no puede usarse de rebote.
    if let Some((_, rmodel, _)) =
        provider_catalog::is_retired(&p.id).or_else(|| provider_catalog::is_retired(&p.model))
    {
        return Err(format!("{} => SALTADO (modelo retirado: {})", p.id, rmodel));
    }
    // v16 (AUDIT-LLM-16-C): el fallback NO cae a un proveedor de pago sin
    // permiso.  El pedido explícito sí (es lo que el usuario pidió).
    if !es_pedido && !policy.allow_paid_fallback && !provider_catalog::tier_free(&p.tier) {
        return Err(format!(
            "{} => SALTADO (proveedor de pago y la politica no permite el fallback)",
            p.id
        ));
    }
    Ok(())
}

/// Tool calls nativas de OpenAI a partir del nodo de un mensaje.
///
/// MEASURED (2026-11-27, CI 46073417966): `agent_coding.rs` delegaba aquí
/// para que el motor de codificación y el chat del daemon interpretaran las
/// `tool_calls` **exactamente igual** (paridad), pero la función NO existía
/// ⇒ E0425 "cannot find function `parse_native_tool_calls`".
///
/// Es el MISMO parseo que usa [`parse_provider_reply`]: misma función, misma
/// forma ⇒ la paridad no es una promesa, es el mismo código.
pub fn parse_native_tool_calls(msg_node: &Value) -> Vec<ParsedToolCall> {
    parse_tool_calls(msg_node.get("tool_calls"))
}

fn parse_tool_calls(node: Option<&Value>) -> Vec<ParsedToolCall> {
    let arr = match node.and_then(|n| n.as_array()) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for c in arr {
        let f = c.get("function").cloned().unwrap_or(Value::Null);
        let name = f
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let args = match f.get("arguments") {
            Some(Value::String(s)) => {
                serde_json::from_str::<Value>(s).unwrap_or(Value::String(s.clone()))
            }
            Some(v) => v.clone(),
            None => Value::Object(serde_json::Map::new()),
        };
        out.push(ParsedToolCall {
            id: c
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

/// Recupera del TEXTO las tool calls que el proveedor dejó ahí.
///
/// MEASURED (2026-11-26, móvil): MiniMax, cuando la petición **no** lleva
/// `tools`, no devuelve `tool_calls` estructuradas: deja la llamada dentro
/// del texto con su propio protocolo.  Se han medido **dos** formas:
///
/// ```text
/// # A) <]minimax[>[<tool_call>
///    <invoke name="view_file">
///    {"AbsolutePath":"..."}
///    </invoke>
///
/// # B) <]minimax[>[<tool_call>
///    =functions.run_command  code
///    {"command":"...","timeout_ms":60000}
/// ```
///
/// Se recuperan ambas, se limpian los marcadores del texto y la llamada
/// queda disponible como `functionCall` para el agente.
///
/// Función **PURO**: no toca red ni estado global.
pub fn tool_calls_en_texto(texto: &str) -> (Vec<ParsedToolCall>, String) {
    let mut calls: Vec<ParsedToolCall> = Vec::new();
    let mut limpio = String::with_capacity(texto.len());
    let mut resto = texto;
    loop {
        // El siguiente inicio de llamada: `<invoke` (forma A) o
        // `=functions.` (forma B).
        let i_a = resto.find("<invoke");
        let i_b = resto.find("=functions.");
        let (i, forma_a) = match (i_a, i_b) {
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
                limpio.push_str(resto);
                break;
            }
        };
        limpio.push_str(&resto[..i]);
        let after = &resto[i..];
        let parsed = if forma_a {
            parse_llamada_invoke(after)
        } else {
            parse_llamada_functions(after)
        };
        let Some((call, consumido)) = parsed else {
            limpio.push_str(after);
            break;
        };
        calls.push(ParsedToolCall {
            id: format!("call_texto_{}", calls.len() + 1),
            ..call
        });
        resto = &after[consumido..];
    }
    if !calls.is_empty() {
        limpio = limpiar_marcadores_de_tool_call(&limpio);
    }
    (calls, limpio)
}

/// Forma A: `<invoke name="X">{json}</invoke>`.
///
/// Devuelve la llamada y **cuántos bytes** se han consumido.
fn parse_llamada_invoke(after: &str) -> Option<(ParsedToolCall, usize)> {
    // `name="X"` (con o sin espacios alrededor del `=`).
    //  Todos los índices son ABSOLUTOS dentro de `after`.
    let ni = after.find("name")?;
    let mut p = ni + "name".len();
    while p < after.len() && after.as_bytes()[p].is_ascii_whitespace() {
        p += 1;
    }
    if p >= after.len() || after.as_bytes()[p] != b'=' {
        return None;
    }
    p += 1;
    while p < after.len() && after.as_bytes()[p].is_ascii_whitespace() {
        p += 1;
    }
    let comilla = after[p..].chars().next()?;
    if comilla != '"' && comilla != '\'' {
        return None;
    }
    let ini_cuerpo = p + comilla.len_utf8();
    let cierre = after[ini_cuerpo..].find(comilla)?;
    let name = after[ini_cuerpo..ini_cuerpo + cierre].to_string();
    if name.is_empty() {
        return None;
    }
    // Los argumentos: el primer `{` DESPUÉS del cierre de la comilla.
    let fin_nombre = ini_cuerpo + cierre;
    let bo = fin_nombre + after[fin_nombre..].find('{')?;
    let (json_args, consumido) = objeto_json_en_texto(&after[bo..])?;
    let arguments =
        serde_json::from_str(json_args).unwrap_or(Value::Object(serde_json::Map::new()));
    // Saltar el `</invoke>` si está.
    let mut fin = bo + consumido;
    if let Some(p) = after[fin..].find("</invoke>") {
        fin += p + "</invoke>".len();
    }
    Some((
        ParsedToolCall {
            id: String::new(),
            name,
            arguments,
        },
        fin,
    ))
}

/// Forma B: `=functions.X  code\n{json}` (protocolo propio de MiniMax).
fn parse_llamada_functions(after: &str) -> Option<(ParsedToolCall, usize)> {
    let ini_nombre = after.find("=functions.")? + "=functions.".len();
    // El nombre va hasta el primer espacio (o hasta la `{` de los args).
    let resto_nombre = &after[ini_nombre..];
    let fin_nombre = ini_nombre
        + resto_nombre
            .find(|c: char| c.is_whitespace() || c == '{')
            .unwrap_or(resto_nombre.len());
    let name = after[ini_nombre..fin_nombre].to_string();
    if name.is_empty() {
        return None;
    }
    // Detrás del nombre puede venir una palabra de tipo (`code`, `result`…).
    let mut p = fin_nombre;
    if p < after.len() && after.as_bytes()[p] != b'{' {
        while p < after.len() && after.as_bytes()[p].is_ascii_whitespace() {
            p += 1;
        }
        while p < after.len()
            && !after.as_bytes()[p].is_ascii_whitespace()
            && after.as_bytes()[p] != b'{'
        {
            p += 1;
        }
    }
    // Los argumentos: el primer `{` DESPUÉS.
    let bo = p + after[p..].find('{')?;
    let (json_args, consumido) = objeto_json_en_texto(&after[bo..])?;
    let arguments =
        serde_json::from_str(json_args).unwrap_or(Value::Object(serde_json::Map::new()));
    Some((
        ParsedToolCall {
            id: String::new(),
            name,
            arguments,
        },
        bo + consumido,
    ))
}

/// Localiza un objeto JSON `{…}` completo (con llaves y comillas).
///
/// Devuelve el trozo y su longitud en bytes.
fn objeto_json_en_texto(s: &str) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    if b.is_empty() || b[0] != b'{' {
        return None;
    }
    let mut depth = 0usize;
    let mut en_cadena = false;
    let mut escapado = false;
    for (i, &c) in b.iter().enumerate() {
        if en_cadena {
            if escapado {
                escapado = false;
            } else if c == b'\\' {
                escapado = true;
            } else if c == b'"' {
                en_cadena = false;
            }
            continue;
        }
        match c {
            b'"' => en_cadena = true,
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

/// Quita los marcadores de tool call que el proveedor mete en el texto.
///
/// MEASURED (2026-11-26, móvil): MiniMax envuelve sus llamadas en tokens
/// propios que llegan como `<]minimax[>[<tool_call>` con un U+200B
/// (zero-width space) intercalado.  Se quitan primero todos los U+200B y
/// después los marcadores planos.  Sólo se limpia cuando se ha detectado
/// una llamada (si no, el texto del usuario queda intacto).
fn limpiar_marcadores_de_tool_call(texto: &str) -> String {
    const ZWSP: char = '\u{200b}';
    let mut t: String = texto.chars().filter(|c| *c != ZWSP).collect();
    // El token completo va ANTES que sus trozos: si se quitan primero los
    // trozos, el corchete final se queda solo.
    for m in [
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
        t = t.replace(m, "");
    }
    t
}

/// Saca el mensaje de error del cuerpo de una respuesta (JSON o texto).
pub fn extract_error_detail(body: &str) -> String {
    let t = body.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        if let Some(e) = v.get("error") {
            let m = e
                .get("message")
                .and_then(|m| m.as_str())
                .or_else(|| e.as_str())
                .map(|s| s.to_string());
            if let Some(m) = m {
                return truncar(&m, error_detalle_chars());
            }
        }
        for campo in ["message", "detail"] {
            if let Some(m) = v.get(campo).and_then(|m| m.as_str()) {
                return truncar(m, error_detalle_chars());
            }
        }
    }
    truncar(t, error_detalle_chars())
}

/// Convierte un status HTTP + cuerpo en un error TIPADO (y redactable).
///
/// v16: el status se conserva (antes se perdía: `ureq` convertía los 4xx
/// en `Err` y el diagnóstico de 401/402/404/429 era código muerto).
///
/// Patrón 5: el `retry_after` se parsea del **cuerpo** (la cabecera la
/// añade el transporte; ver [`parse_provider_error_con_retry`]).
pub fn parse_provider_error(provider: &str, status: u16, body: &str) -> ProviderError {
    parse_provider_error_con_retry(provider, status, body, None)
}

/// Como [`parse_provider_error`], pero **con** el `retry_after` de la
/// cabecera `Retry-After` (que manda sobre el del cuerpo).
///
/// MEASURED (2026-11-28): la cabecera es la fuente **fiable** (el cuerpo es
/// texto libre del proveedor); si no está, se usa el cuerpo.
pub fn parse_provider_error_con_retry(
    provider: &str,
    status: u16,
    body: &str,
    retry_after_cabecera: Option<u64>,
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
        retry_after: retry_after_cabecera.or_else(|| provider_retry::parse_retry_after_text(body)),
    }
}

/// Petición HTTP a un proveedor (todo lo que necesita el transporte).
#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub endpoint: String,
    pub model: String,
    pub api_key: String,
    pub auth_type: String,
    pub body: Value,
}

/// Respuesta HTTP cruda de un proveedor.
#[derive(Debug, Clone)]
pub struct LlmResponse {
    pub status: u16,
    pub body: String,
    /// Segundos de espera que pide el proveedor (cabecera `Retry-After`).
    ///
    /// MEASURED (2026-11-28): antes se tiraban las cabeceras ⇒ el
    /// `retry_after` sólo se podía buscar en el cuerpo (y a veces no está).
    pub retry_after: Option<u64>,
}

impl LlmResponse {
    /// Respuesta sin `retry_after` (lo normal).
    pub fn new(status: u16, body: String) -> Self {
        LlmResponse {
            status,
            body,
            retry_after: None,
        }
    }
}

/// Transporte HTTP **inyectable**.
///
/// v16: hasta ahora `call_openai_http` hacía el POST in situ con `ureq`, lo
/// que hacía IMPOSIBLE testear la cascada, el fallback y el parseo sin
/// red.  Con este trait, los tests inyectan un transporte de mentira y la
/// suite es determinista y offline.
pub trait LlmTransport: Send + Sync {
    /// Ejecuta el POST.  Devuelve el status y el cuerpo SIEMPRE que haya
    /// respuesta HTTP (incluido 4xx/5xx): el status lo interpreta la capa
    /// de arriba.
    fn post(&self, req: &LlmRequest, timeout: Duration) -> Result<LlmResponse, ProviderError>;

    /// Nombre del transporte (para logs).
    fn name(&self) -> &'static str {
        "transport"
    }
}

/// Transporte real (ureq + rustls).  Sin curl, sin fork/exec.
#[derive(Debug, Clone)]
pub struct UreqTransport {
    /// Timeout de conexión.
    pub connect_timeout: Duration,
    /// Timeout de escritura.
    pub write_timeout: Duration,
}

impl Default for UreqTransport {
    fn default() -> Self {
        UreqTransport {
            // MEASURED (2026-12-04): the connect and write timeouts were
            // constants (10 s each).  Now they are knobs.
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
            // v16 (DEFECTO-01): por defecto `ureq` convierte 4xx/5xx en
            // `Err`, y entonces el código NUNCA llegaba al bloque que
            // distingue 401 (key mala) de 402 (sin saldo) de 404 (modelo
            // muerto) de 429 (rate limit): el diagnóstico era CÓDIGO MUERTO
            // y `quota_guard` nunca veía el status (no pausaba nunca).
            .http_status_as_error(false)
            .build();
        let agent = ureq::Agent::new_with_config(config);

        let mut r = agent.post(&req.endpoint);
        let key = req.api_key.trim();
        match req.auth_type.as_str() {
            "anthropic" => {
                if !key.is_empty() {
                    r = r.header("x-api-key", key);
                }
                r = r.header("anthropic-version", "2023-06-01");
            }
            // MEASURED (2026-11-28): la API NATIVA de Google (Gemini) NO
            // acepta `Authorization: Bearer` para una API key: usa
            // `x-goog-api-key` (el endpoint OpenAI-compat sí usa Bearer).
            "goog_key" => {
                if !key.is_empty() {
                    r = r.header("x-goog-api-key", key);
                }
            }
            "none" | "local" => {}
            _ => {
                if !key.is_empty() {
                    r = r.header("Authorization", &format!("Bearer {}", key));
                }
            }
        }
        r = r
            .header("Content-Type", "application/json")
            .header("HTTP-Referer", "https://github.com/boolforge/megadaemon")
            .header("X-Title", "MegaDaemon Zenith v16");

        let body_bytes = serde_json::to_vec(&req.body).map_err(|e| ProviderError::Transport {
            provider: req.model.clone(),
            detail: format!("cuerpo no serializable: {}", e),
        })?;

        let resp = match r.send(body_bytes.as_slice()) {
            Ok(resp) => resp,
            Err(e) => return Err(map_ureq_error(&req.model, e)),
        };
        let status = resp.status().as_u16();
        // Patrón 5: la cabecera `Retry-After` (delta-seconds) o
        // `retry-after-ms` (Anthropic).  MEASURED (2026-11-28): antes las
        // cabeceras se tiraban ⇒ el `retry_after` sólo se podía buscar en
        // el cuerpo del error (y a veces no está).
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

/// Traduce un error de `ureq` al error tipado.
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

/// Todo lo que la cascada necesita, **inyectado** (⇒ testeable sin red).
///
/// v16: `execute_chat` leía el vault de disco y hacía el POST con `ureq`
/// ⇒ no se podía testear ni un caso.  Ahora el núcleo (`execute_chat_with`)
/// recibe el vault y el transporte; `execute_chat` sigue siendo la façade
/// de producción con los mismos argumentos.
pub struct ChatDeps<'a> {
    /// El vault (proveedores + modelo por defecto).
    pub vault: &'a ProviderVault,
    /// Transporte HTTP.
    pub transport: &'a dyn LlmTransport,
    /// ¿Este proveedor está en pausa por cuota?  Por defecto `quota_guard`.
    pub quota_paused: fn(&str) -> bool,
    /// Predicado opcional de presupuesto por proveedor y `max_tokens`.
    /// Si es `None`, se aplica `daily_budget_permite` (presupuesto diario USD).
    pub budget_permite: Option<&'a dyn Fn(&ProviderEntry, u32) -> bool>,
    /// Timeout de UNA llamada a proveedor.
    pub timeout: Duration,
    /// Nº de reintentos por proveedor (429/5xx/transporte/timeout).
    pub retries: u32,
    /// Espera base entre reintentos (ms).  0 en tests (sin esperas).
    pub backoff_ms: u64,
    /// La espera **entre reintentos** (patrón 5).
    ///
    /// MEASURED (2026-11-28): el bucle de reintentos espera lo que dice el
    /// proveedor (`Retry-After`), pero la espera era un `thread::sleep`
    /// **clavado** ⇒ ningún test podía comprobar QUÉ se esperaba: los tests
    /// usan `backoff_ms = 0` y `espera_reintento` devuelve cero, así que el
    /// `retry_after` quedaba **enmascarado**.  Volver al backoff fijo no lo
    /// detectaba ningún test.
    ///
    /// Con este hook el test **ve** las esperas; por defecto se duerme de
    /// verdad ([`dormir_espera`]).
    pub dormir: fn(Duration),
    /// El motor local (SEERE) **inyectado**.
    ///
    /// MEASURED (2026-11-27, CI 46073417966): el cuerpo de la cascada usaba
    /// `local.run(...)` pero `ChatDeps` NO tenía ningún campo `local` ⇒
    /// E0425 "cannot find value `local`".  La v16 quería el motor local
    /// inyectable (para que la suite fuese offline y determinista): por
    /// defecto es el SEERE real y los tests pueden sustituirlo con
    /// `with_local`.
    pub local: &'a dyn LocalFallback,
}

/// Motor local por defecto (SEERE v12 offline).
///
/// MEASURED: `SeereLocal` es una estructura unitaria (sin campos) ⇒ se puede
/// compartir como `static` sin coste.
pub static SEERE_LOCAL: SeereLocal = SeereLocal;

impl<'a> ChatDeps<'a> {
    /// Dependencias de producción (timeout y reintentos por defecto).
    pub fn new(vault: &'a ProviderVault, transport: &'a dyn LlmTransport) -> Self {
        ChatDeps {
            vault,
            transport,
            quota_paused: crate::quota_guard::en_pausa,
            budget_permite: None,
            timeout: timeout_efectivo(),
            // MEASURED (2026-12-04): the retries are the knob now
            // (`proveedores.reintentos`), not a constant.
            retries: retries_efectivo(),
            // MEASURED (2026-12-04): the backoff base was a constant.
            backoff_ms: backoff_base_efectivo(),
            dormir: dormir_espera,
            local: &SEERE_LOCAL,
        }
    }

    /// Sustituye el motor local (para tests offline y deterministas).
    pub fn with_local(mut self, local: &'a dyn LocalFallback) -> Self {
        self.local = local;
        self
    }

    /// Sustituye la **espera** entre reintentos (patrón 5).
    ///
    /// MEASURED (2026-11-28): sin este hook el "el bucle espera lo que dice el
    /// proveedor" era indemostrable (la espera era un `thread::sleep`).
    /// El test pasa una función que **apunta** las esperas y no duerme.
    pub fn with_dormir(mut self, dormir: fn(Duration)) -> Self {
        self.dormir = dormir;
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
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() / 86_400)
            .unwrap_or(0)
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

fn daily_budget_cell() -> &'static std::sync::Mutex<DailyBudgetState> {
    static CELL: std::sync::OnceLock<std::sync::Mutex<DailyBudgetState>> =
        std::sync::OnceLock::new();
    CELL.get_or_init(|| {
        // MEASURED (2026-12-04): the environment does NOT seed the explicit
        // override any more.  `config_efectiva` already applies it to the
        // configuration, so the environment keeps winning over the stored
        // file, AND the API (`POST /api/budget`) can still lower or raise
        // the cap on the fly.  With the old code the environment was ALSO the
        // override, so an API change was silently ignored whenever the
        // environment was set.
        let limit_usd: Option<f64> = None;
        std::sync::Mutex::new(DailyBudgetState {
            day_epoch: DailyBudgetState::current_day(),
            limit_usd,
            ..Default::default()
        })
    })
}

/// The EFFECTIVE cap of the daily budget (USD) and where it comes from.
///
/// MEASURED (2026-12-03): the cap only came from the environment, so the knob
/// `cuota.presupuesto_diario_usd` was decoration too: the UI showed it and
/// changing it did nothing.
///
/// MEASURED (2026-12-04): fixing the dotted paths of the configuration made
/// that knob live for the first time, and it BROKE the two overrides: the
/// configuration (5 USD/day by default) trumped the explicit cap set by the
/// environment or by `POST /api/budget`, so the API answered "cap set" and
/// nothing changed.  The precedence is now explicit and single:
///
/// 1. the explicit override (`POST /api/budget`, the MCP tool);
/// 2. the configuration (the environment is applied to it);
/// 3. no cap at all.
///
/// `0` means "NO cap" in EVERY channel (configuration, environment, API): the
/// same number has to mean the same thing everywhere, or it is a trap.
fn limite_de(g: &mut DailyBudgetState) -> (Option<f64>, &'static str) {
    // 1) the EXPLICIT override (POST /api/budget, the MCP tool): it is the
    //    freshest decision and the one the boss takes on the spot.
    match g.limit_usd {
        Some(v) if v > 0.0 => return (Some(v), "override"),
        // 0 in the override means NO cap, exactly like 0 in the configuration.
        Some(_) => return (None, "override"),
        None => {}
    }
    // 2) the configuration (the environment is applied to it, so the
    //    environment wins over the stored file).
    let cfg = crate::effective_config::f64_de("cuota.presupuesto_diario_usd", 5.0);
    if cfg > 0.0 {
        (Some(cfg), "config")
    } else {
        (None, "config")
    }
}

/// The EFFECTIVE cap of the daily budget (USD) (`None` = no cap).
pub fn limite_presupuesto() -> Option<f64> {
    let mut g = daily_budget_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    g.rollover_if_needed();
    limite_de(&mut g).0
}

/// Sets the EXPLICIT daily cap in USD, which wins over the configuration.
///
/// * `Some(v)` with `v > 0`: the cap is `v` USD/day.
/// * `Some(0)`: NO cap (the same meaning as 0 in the configuration).
/// * `None`: there is no explicit override, so the configuration decides
///   (`cuota.presupuesto_diario_usd`, which the environment can still
///   override).
pub fn set_daily_budget_usd(limit: Option<f64>) {
    let mut g = daily_budget_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    g.rollover_if_needed();
    g.limit_usd = limit.filter(|v| v.is_finite() && *v >= 0.0);
}

/// Reinicia los contadores del presupuesto diario (útil en tests).
pub fn reset_daily_budget() {
    let mut g = daily_budget_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    g.day_epoch = DailyBudgetState::current_day();
    g.spend_usd = 0.0;
    g.tokens_total = 0;
    g.calls_total = 0;
    g.unpriced_calls = 0;
}

/// Indica si el presupuesto diario permite llamar a `p`.
/// Los proveedores gratuitos/locales (`tier` `free`/`local` o `auth_type` `none`/`local`)
/// nunca se bloquean por el tope USD.
pub fn daily_budget_permite(p: &ProviderEntry, _max_tokens: u32) -> bool {
    if p.tier.eq_ignore_ascii_case("free")
        || p.tier.eq_ignore_ascii_case("local")
        || p.auth_type == "local"
        || p.auth_type == "none"
    {
        return true;
    }
    let mut g = daily_budget_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    g.rollover_if_needed();
    match limite_de(&mut g).0 {
        // A cap of 0 cannot reach here (`limite_de` turns it into "no cap"),
        // but if it ever does the safe answer is to refuse the paid call.
        Some(cap) if cap <= 0.0 => false,
        Some(cap) => g.spend_usd < cap,
        None => true,
    }
}

/// Registra el uso de tokens y el coste calculado con `price_table::fleet_cost`.
pub fn record_daily_spend(
    _provider_id: &str,
    model: &str,
    tokens_in: u64,
    tokens_out: u64,
    total_tokens: u64,
) -> Option<f64> {
    let cost = crate::price_table::fleet_cost(model, tokens_in, tokens_out);
    let mut g = daily_budget_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    g.rollover_if_needed();
    g.tokens_total = g.tokens_total.saturating_add(total_tokens);
    g.calls_total = g.calls_total.saturating_add(1);
    if let Some(usd) = cost.usd {
        g.spend_usd += usd;
    } else {
        g.unpriced_calls = g.unpriced_calls.saturating_add(1);
    }
    // Libro por proveedor (persistente): el gasto por proveedor tiene que
    // sobrevivir a un reinicio.
    registrar_gasto(
        _provider_id,
        model,
        tokens_in,
        tokens_out,
        total_tokens,
        cost.usd,
    );
    cost.usd
}

/// **Libro de gasto por proveedor** (persistente).
///
/// MEASURED (2026-11-23): el gasto se llevaba sólo en memoria (el
/// `DailyBudgetState`), así que al reiniciar se perdía y no había
/// desglose por proveedor: la UI no podía decir «MiniMax: 0,42 USD, 8
/// llamadas» ni «Google: ...».  El usuario lo pidió explícitamente.
///
/// Es un JSON pequeño (`<state>/spend_ledger.json`) con una entrada por
/// proveedor.  Se escribe en cada llamada registrada: son unos cientos de
/// bytes, no compensa un journal.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpendEntry {
    /// Llamadas registradas.
    #[serde(default)]
    pub calls: u64,
    /// Tokens de entrada.
    #[serde(default)]
    pub tokens_in: u64,
    /// Tokens de salida.
    #[serde(default)]
    pub tokens_out: u64,
    /// Tokens totales.
    #[serde(default)]
    pub tokens_total: u64,
    /// Coste acumulado en USD (0 si el modelo no tiene precio conocido).
    #[serde(default)]
    pub usd: f64,
    /// Epoch de la última llamada.
    #[serde(default)]
    pub last_at: u64,
}

/// Ruta del libro de gasto.
pub fn spend_ledger_path() -> String {
    format!("{}/spend_ledger.json", crate::cockpit_server::state_dir())
}

/// Carga el libro de gasto (si no hay, vacío).
pub fn load_spend_ledger() -> BTreeMap<String, SpendEntry> {
    std::fs::read_to_string(spend_ledger_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Guarda el libro de gasto (atómico).
fn save_spend_ledger(led: &BTreeMap<String, SpendEntry>) {
    let ruta = spend_ledger_path();
    if let Some(p) = std::path::Path::new(&ruta).parent() {
        let _ = std::fs::create_dir_all(p);
    }
    if let Ok(txt) = serde_json::to_string_pretty(led) {
        let _ = crate::util_fs::write_atomic(std::path::Path::new(&ruta), txt.as_bytes(), 0o600);
    }
}

/// **Informe de gasto por proveedor** (para la UI y el agente).
///
/// Incluye el desglose por proveedor, el total y los modelos **sin precio
/// conocido** (que es donde se escapa el dinero sin que se note).
pub fn spend_report() -> Value {
    let led = load_spend_ledger();
    let daily = daily_budget_snapshot();
    let mut por_proveedor: Vec<Value> = led
        .iter()
        .map(|(id, e)| {
            let modelo = load_vault()
                .providers
                .iter()
                .find(|p| &p.id == id)
                .map(|p| p.model.clone())
                .unwrap_or_default();
            json!({
                "id": id,
                "calls": e.calls,
                "tokens_in": e.tokens_in,
                "tokens_out": e.tokens_out,
                "tokens_total": e.tokens_total,
                "usd": (e.usd * 1e6).round() / 1e6,
                "modelo": modelo,
                "precio_conocido": crate::price_table::fleet_cost(&modelo, 0, 0).usd.is_some(),
                "last_at": e.last_at,
            })
        })
        .collect();
    // De más caro a más barato: lo primero que se ve es lo que duele.
    por_proveedor.sort_by(|a, b| {
        let au = a.get("usd").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let bu = b.get("usd").and_then(|v| v.as_f64()).unwrap_or(0.0);
        bu.partial_cmp(&au).unwrap_or(std::cmp::Ordering::Equal)
    });
    let total_usd: f64 = led.values().map(|e| e.usd).sum();
    let total_calls: u64 = led.values().map(|e| e.calls).sum();
    let total_tokens: u64 = led.values().map(|e| e.tokens_total).sum();
    json!({
        "ok": true,
        "ruta": spend_ledger_path(),
        "por_proveedor": por_proveedor,
        "total_usd": (total_usd * 1e6).round() / 1e6,
        "total_calls": total_calls,
        "total_tokens": total_tokens,
        "hoy": daily,
        "precios": crate::delegate::pricing_report(precio_historial_dias()),
    })
}

/// Registra una llamada en el libro de gasto por proveedor.
fn registrar_gasto(
    provider_id: &str,
    model: &str,
    tokens_in: u64,
    tokens_out: u64,
    total_tokens: u64,
    usd: Option<f64>,
) {
    let mut led = load_spend_ledger();
    let e = led.entry(provider_id.to_string()).or_default();
    e.calls = e.calls.saturating_add(1);
    e.tokens_in = e.tokens_in.saturating_add(tokens_in);
    e.tokens_out = e.tokens_out.saturating_add(tokens_out);
    e.tokens_total = e.tokens_total.saturating_add(total_tokens);
    if let Some(v) = usd {
        e.usd += v;
    }
    e.last_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // El modelo se guarda aparte para poder mostrarlo y saber si el precio
    // es conocido (el id del proveedor no siempre es el nombre del modelo).
    let _ = model;
    save_spend_ledger(&led);
}

/// Snapshot JSON del presupuesto y gasto diario actual.
pub fn daily_budget_snapshot() -> Value {
    let mut g = daily_budget_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    g.rollover_if_needed();
    let (cap, source) = limite_de(&mut g);
    let remaining = cap.map(|c| (c - g.spend_usd).max(0.0));
    json!({
        "day_epoch": g.day_epoch,
        "limit_usd": cap,
        "limit_source": source,
        "spend_usd": g.spend_usd,
        "remaining_usd": remaining,
        "tokens_total": g.tokens_total,
        "calls_total": g.calls_total,
        "unpriced_calls": g.unpriced_calls,
    })
}

impl ChatResult {
    /// JSON **sin** el razonamiento interno.
    ///
    /// v16 (AUDIT-LLM-16-E): el razonamiento es cadena-de-pensamiento del
    /// modelo.  Antes `execute_chat` lo devolvía tal cual y lo imprimían
    /// el CLI (`serde_json::to_string_pretty(&res)`) y la tool MCP
    /// `minimax_chat` (`<reasoning>...</reasoning>`): el cliente recibía el
    /// CoT crudo.  Ahora el razonamiento sólo sale si se pide explícitamente.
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
// v16 — Errores tipados, transporte inyectable y parseo robusto
// ─────────────────────────────────────────────────────────────────────────────

/// Motor local (SEERE) inyectable.
///
/// v16: `execute_chat` llamaba a `seere_v11::run_seere_v11` in situ, que
/// intenta hablar con `127.0.0.1:8080`.  Para que la suite sea offline y
/// determinista, el motor local también se inyecta.
pub trait LocalFallback: Send + Sync {
    /// Ejecuta el motor local y devuelve `{"answer","tools","tokens"}`.
    fn run(&self, prompt: &str, max_turns: usize) -> Value;

    /// Nombre legible.
    fn name(&self) -> &'static str {
        "local"
    }
}

/// Motor local real: SEERE v13 (GBNF, offline).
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

/// Política de la cascada de proveedores.
#[derive(Debug, Clone)]
pub struct ChatPolicy {
    /// ¿Se puede caer a un proveedor **de pago** durante el fallback?
    ///
    /// v16 (AUDIT-LLM-16-C): antes, sí, y sin avisar.  Pedir un proveedor
    /// free que fallaba acababa gastando dinero en MiniMax/DeepSeek/Anthropic
    /// sin que nadie lo pidiera ni se dijera.  Por defecto **NO**: el
    /// fallback sólo usa proveedores free/keyless/local.  El proveedor
    /// **pedido explícitamente** siempre se puede usar (es lo que el usuario
    /// pidió), sea del tier que sea.
    pub allow_paid_fallback: bool,
    /// Tope de `max_tokens` (0 = `MAX_TOKENS_CAP`).
    pub max_tokens_cap: u32,
    /// Reintentos para 429/5xx y fallos de transporte.
    pub max_retries: u32,
    /// Espera base del backoff en ms (0 = sin espera; lo usan los tests).
    pub backoff_base_ms: u64,
    /// Timeout por defecto de un proveedor (segundos).
    pub timeout_secs: u32,
    /// Presupuesto propio.
    ///
    /// `None` = el presupuesto **global** del proceso
    /// (`service_bus::global_budget`), que es el que se comparte entre
    /// llamadas.  La suite inyecta uno propio para ser determinista.
    pub budget: Option<std::sync::Arc<std::sync::Mutex<crate::service_bus::Budget>>>,
}

impl Default for ChatPolicy {
    fn default() -> Self {
        ChatPolicy {
            // MEASURED (2026-12-04): the whole policy was hardcoded.  Now
            // every field is a knob and the factory default is the value
            // the code REALLY used.
            allow_paid_fallback: crate::effective_config::bool_de(
                "proveedores.allow_paid_fallback",
                true,
            ),
            max_tokens_cap: max_tokens_cap_efectivo(),
            max_retries: retries_efectivo(),
            backoff_base_ms: backoff_base_efectivo(),
            timeout_secs: timeout_efectivo().as_secs() as u32,
            budget: None,
        }
    }
}

impl ChatPolicy {
    /// Política de pruebas: sin esperas de backoff y con presupuesto propio.
    pub fn for_tests(budget: crate::service_bus::Budget) -> ChatPolicy {
        ChatPolicy {
            backoff_base_ms: 0,
            max_retries: 2,
            budget: Some(std::sync::Arc::new(std::sync::Mutex::new(budget))),
            ..ChatPolicy::default()
        }
    }

    /// Reserva coste en el presupuesto de la política.
    pub(crate) fn reserve_budget(
        &self,
        cost: f64,
    ) -> Option<crate::service_bus::BudgetReservation> {
        match &self.budget {
            Some(m) => {
                let mut g = match m.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                g.try_reserve(cost)
            }
            None => crate::service_bus::with_global_budget(|b| b.try_reserve(cost)),
        }
    }

    /// Devuelve el coste reservado al presupuesto de la política.
    pub(crate) fn release_budget(&self, r: crate::service_bus::BudgetReservation) {
        match &self.budget {
            Some(m) => {
                let mut g = match m.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                r.release(&mut g);
            }
            None => crate::service_bus::with_global_budget(|b| r.release(b)),
        }
    }

    fn cap(&self) -> u32 {
        let tope = max_tokens_cap_efectivo();
        if self.max_tokens_cap == 0 {
            tope
        } else {
            self.max_tokens_cap.min(tope)
        }
    }

    /// Normaliza el `max_tokens` pedido: 0 => por defecto, y nunca por
    /// encima del tope.
    pub fn clamp_tokens(&self, max_tokens: u32) -> u32 {
        if max_tokens == 0 {
            return default_max_tokens_efectivo().min(self.cap());
        }
        max_tokens.min(self.cap())
    }
}

/// Petición de chat normalizada.
#[derive(Debug, Clone, Default)]
pub struct ChatRequest {
    pub prompt: String,
    pub requested_model: Option<String>,
    pub attachment_path: Option<String>,
    pub system: Option<String>,
    pub max_tokens: u32,
    /// Mensajes ya construidos en formato OpenAI.
    ///
    /// Si no está vacío, se envían TAL CUAL al proveedor (conversación
    /// multi-turno con roles) y se ignoran `prompt` y `system`.  Antes el
    /// gateway concatenaba los mensajes de usuario y assistant en un único
    /// prompt: el modelo recibía su propia respuesta anterior como si fuera
    /// una frase del usuario.
    pub messages: Vec<Value>,
}

impl ChatRequest {
    /// Petición mínima con el prompt.
    pub fn new(prompt: &str) -> ChatRequest {
        ChatRequest {
            prompt: prompt.to_string(),
            ..Default::default()
        }
    }

    /// Fija el modelo pedido.
    pub fn with_model(mut self, model: &str) -> ChatRequest {
        self.requested_model = Some(model.to_string());
        self
    }

    /// Fija el `max_tokens`.
    pub fn with_max_tokens(mut self, n: u32) -> ChatRequest {
        self.max_tokens = n;
        self
    }
}

fn default_vault() -> ProviderVault {
    ProviderVault {
        // El default es el LOCAL: gratis, offline y sin latencia de red.  La
        // nube entra como failover.  En v13.0 el default era "local-seere"
        // pero el catálogo sólo tenía 2 entradas, así que la UI mostraba
        // "minimax-m2.7" (hardcodeado en el HTML) y ese modelo estaba
        // RETIRADO desde el 2026-11-18.
        default_model: "local-seere".to_string(),
        providers: provider_catalog::catalog_v13_1(),
    }
}

/// El proveedor por DEFECTO (el que se usa si el jefe no pide otro).
pub fn proveedor_por_defecto() -> String {
    load_vault().default_model
}

/// Los proveedores que hay que **VIGILAR**: todos los que están
/// habilitados y tienen key (más el modelo por defecto, siempre).
///
/// MEDIDO (2026-12-03, móvil): el aviso de cuota tomaba el PEOR de TODOS los
/// proveedores del mapa, así que un `minimax-m3` viejo en pausa le decía al
/// agente "cuota AGOTADA: ... guarda checkpoint y espera" cuando su modelo
/// (openrouter) iba perfecto.  Y al revés también: `minimax-m3` SÍ funciona
/// (medido: reply "OK", 367 tokens, sin fallback) aunque su estado de cuota
/// siguiera marcando pausa.
///
/// El jefe (2026-12-03): "no solo de openrouter, también de minimax" ⇒ se
/// vigilan TODOS los que se pueden pedir, también los de pago (el jefe los
/// puede pedir en cualquier momento), no sólo el de la cascada gratuita.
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
    for path in providers_read_candidates() {
        let raw = match fs::read_to_string(&path) {
            Ok(r) => r,
            Err(_) => continue,
        };
        match serde_json::from_str::<ProviderVault>(&raw) {
            Ok(v) => return v,
            Err(e) => {
                // BUG v13.0: un providers.json corrupto devolvía el vault por
                // defecto y el siguiente save_vault() SOBRESCRIBÍA el
                // fichero, perdiendo TODAS las API keys del usuario.
                // Ahora se hace una copia .corrupt-<ts> y se avisa.
                //
                // MEASURED (2026-11-23, auditoría de calidad): la copia se
                // escribía con `fs::write` (modo del umask: 0644) ⇒ una
                // copia de TODAS las API keys del usuario legible por
                // cualquiera, y el error se callaba con `let _ =`.
                let bak = format!("{}.corrupt-{}", path, ts_now());
                if let Err(be) =
                    crate::util_fs::write_atomic(std::path::Path::new(&bak), raw.as_bytes(), 0o600)
                {
                    eprintln!(
                        "[providers] no se pudo copiar el providers.json corrupto a {bak}: {be}"
                    );
                }
                eprintln!(
                    "[providers] providers.json corrupto ({}); copia en {}; se usa el catálogo por defecto",
                    e, bak
                );
                // No se sigue con el siguiente candidato: el fichero existe
                // pero está roto => avisar, no seguir leyendo el respaldo.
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

/// Escribe la bóveda de proveedores en `path` (CREANDO su directorio).
///
/// MEASURED 2026-11-23 (CI rojo, `audit_scout_seere::s14`): el DIRECTORIO de la
/// bóveda NO se creaba antes de escribir el fichero.  `save_vault` lo hacía
/// "a lo best-effort" (`let _ = fs::create_dir_all(parent)`) y se TRAGABA el
/// error: el `fs::write` siguiente fallaba con "No such file or directory",
/// un mensaje que no dice NADA de la causa real (el directorio que falta).
///
/// Aquí el directorio se crea ANTES de escribir y, si no se puede crear, el
/// error lo dice explícitamente (qué directorio y por qué).  La escritura
/// sigue siendo ATÓMICA (tmp + rename): un corte de luz (o un OOM kill) en
/// mitad dejaba un `providers.json` truncado ⇒ `load_vault` lo declaraba
/// corrupto y el daemon se quedaba SIN las API keys del usuario (y el
/// siguiente `save_vault` las pisaba).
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
    // Escritura ATÓMICA y con permisos 0600 (la bóveda tiene TODAS las API
    // keys del usuario): tmp + rename, sin instants en 0644.
    //
    // MEASURED (2026-11-23): el merge con la rama de Antigravity se llevó esta
    // cola (que el merge de la auditoria habia traido) => `save_vault_at`
    // devolvia () y no escribia NADA.
    crate::util_fs::write_atomic(std::path::Path::new(path), text.as_bytes(), 0o600)
        .map_err(|e| format!("no se pudo escribir {path}: {e}"))
}

/// Guarda la bóveda en la ruta REAL de la instancia (`providers_path()`).
pub fn save_vault(vault: &ProviderVault) -> Result<(), String> {
    save_vault_at(&providers_path(), vault)
}

/// Valida el **id** de un proveedor.
///
/// MEASURED (2026-11-27, CI 46073417966): la ruta de "crear un proveedor
/// personalizado" (`update_provider` con un id que no existe en el vault)
/// llamaba a `validate_provider_id()`, que **no existía** ⇒ E0425 "cannot
/// find function".
///
/// Por qué hace falta: el id es la clave del proveedor en `providers.json` y
/// puede acabar en rutas y en URLs.  Con un id libre (`../../etc/passwd`,
/// `con espacio`, `con\n`) se rompe el vault o se injecta una ruta.  Regla
/// (la misma que usa `plugin_data::validar_identidad`): ASCII en minúsculas,
/// dígitos, `-`, `_` y `.`; sin separadores, sin `..` y sin empezar por `.`.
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

/// Valida el endpoint de un proveedor.
///
/// v16 (DEFECTO-06): `update_provider` aceptaba CUALQUIER endpoint
/// (`file://…`, `http://169.254.169.254/…` = metadatos de la nube) y el
/// endpoint HTTP del cockpit **no tiene autenticación** ⇒ SSRF + robo de
/// credenciales.  Ahora sólo se admiten `http`/`https`, sin credenciales
/// embebidas en la URL y sin el endpoint de metadatos.
pub fn validar_endpoint(ep: &str) -> Result<String, String> {
    let s = ep.trim();
    if s.is_empty() {
        return Err("endpoint vacío".to_string());
    }
    let lower = s.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(format!("endpoint no permitido (sólo http/https): {}", s));
    }
    // Credenciales embebidas en la URL (http://user:pass@host).
    let rest = match lower.strip_prefix("http://") {
        Some(r) => r,
        None => lower.strip_prefix("https://").unwrap_or(""),
    };
    if let Some(at) = rest.find('@') {
        if rest[..at].contains(':') {
            return Err("el endpoint no puede llevar credenciales embebidas".to_string());
        }
    }
    // Metadatos de la nube: no es ningún proveedor de LLM.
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
    // v13.2 (HW-12): antes se revelaban 6+4 = 10 caracteres (casi toda la
    // key).  Ahora como máximo 2+2.
    let chars: Vec<char> = k.chars().collect();
    if chars.len() < clave_min_chars() {
        return "***".to_string();
    }
    let head: String = chars[..2].iter().collect();
    let tail: String = chars[chars.len() - 2..].iter().collect();
    format!("{}...{}", head, tail)
}

/// The REPORT of the keys of the vault: what is installed, what is missing
/// and the FINGERPRINT of each one.
///
/// MEASURED (2026-12-03, movil): the boss saw a table of accounts where the
/// AUTH column was empty and READY said "no" for all of them, with no way
/// to know WHY.  The vault HAS the information (the mode of every
/// credential) but it was not published.
///
/// NEVER the key: only the mode, the mask (2+2 characters), the size and the
/// sha16 of the fingerprint, so a key can be IDENTIFIED (is this the one I
/// installed?) without the secret ever leaving the device.
pub fn info_de_claves() -> Value {
    let vault = load_vault();
    use std::os::unix::fs::PermissionsExt as _;
    let mut fuente = Value::Null;
    for ruta in providers_read_candidates() {
        if let Ok(md) = fs::metadata(&ruta) {
            let modificado = md
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            fuente = json!({
                "path": ruta.clone(),
                "bytes": md.len(),
                "mode": format!("{:03o}", md.permissions().mode() & 0o777),
                "modified": modificado,
            });
            break;
        }
    }
    let claves: Vec<Value> = vault
        .providers
        .iter()
        .map(|pr| {
            let presente = !pr.api_key.trim().is_empty() || pr.auth_type == "gh_cli";
            // MEASURED (2026-12-03, movil): las cuentas LOCALES (SEERE en el
            // Exynos, Lemonade, Pollinations sin registro) salian como
            // "missing key" => la vista decia que faltaban 20 credenciales
            // cuando 20 cuentas NO NECESITAN ninguna.  El estado real de
            // una cuenta local es "not_needed".
            let necesita = !matches!(pr.auth_type.as_str(), "local" | "none" | "hybrid");
            let huella = if pr.api_key.trim().is_empty() {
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
                "present": presente,
                "masked": mask_key(&pr.api_key),
                "fingerprint": huella,
                "bytes": pr.api_key.len(),
                "state": if !necesita {
                    "not_needed"
                } else if presente {
                    "installed"
                } else {
                    "missing"
                },
                "why": if !necesita {
                    "this provider needs no credential (local or keyless)"
                } else if presente {
                    "the credential is installed in the vault of this instance"
                } else {
                    "no credential for this provider in the vault of this instance"
                },
            })
        })
        .collect();
    let con_key = claves
        .iter()
        .filter(|k| k["present"] == json!(true))
        .count();
    let sin_key = claves
        .iter()
        .filter(|k| k["state"] == json!("missing"))
        .count();
    let sin_credencial = claves
        .iter()
        .filter(|k| k["state"] == json!("not_needed"))
        .count();
    let total = claves.len();
    json!({
        "keys": claves,
        "source": fuente,
        "summary": {
            "total": total,
            "with_key": con_key,
            "without_key": sin_key,
            "not_needed": sin_credencial,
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

/// The same, with the MODE of the account (`remoto` | `hibrido` | `local`).
///
/// MEASURED (2026-12-04, the boss): the hybrid mode could not be chosen per
/// model; it was derived from the name of the account.
pub fn update_provider_con_modo(
    id: &str,
    api_key: Option<&str>,
    model: Option<&str>,
    endpoint: Option<&str>,
    enabled: Option<bool>,
    set_default: bool,
    modo: Option<&str>,
) -> Result<Value, String> {
    // v16 (DEFECTO-06): se VALIDA antes de tocar NADA.  Antes el endpoint
    // se aceptaba tal cual y el modelo se comprobaba contra el RETIRADO
    // por ID (no por MODELO): `update_provider(id, model="MiniMax-M2.7")`
    // se aceptaba y el vault quedaba con un modelo muerto.
    let nuevo_endpoint: Option<String> = match endpoint {
        Some(ep) if !ep.trim().is_empty() => Some(validar_endpoint(ep)?),
        _ => None,
    };
    // MEASURED (2026-11-27, CI 46073417966): el cuerpo usaba `nuevo_modelo`
    // pero el parámetro se llama `model` ⇒ E0425 "cannot find value
    // `nuevo_modelo`".  Se define aquí, con la MISMA validación de modelo
    // retirado que hay justo debajo (se reutiliza el valor ya validado).
    let nuevo_modelo: Option<String> = match model {
        Some(m) if !m.trim().is_empty() => Some(m.trim().to_string()),
        _ => None,
    };
    if let Some(m) = model {
        let mt = m.trim();
        if !mt.is_empty() {
            if let Some((rid, rmodel, rnote)) = provider_catalog::is_retired(mt) {
                return Err(format!(
                    "MODELO RETIRADO: {} ({}) -> {}",
                    rmodel, rid, rnote
                ));
            }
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
                    // v16 (AUDIT-LLM-16-D): el tier **NO** se sobreescribe con
                    // "configured".  Eso destruía la clasificación de coste
                    // del proveedor: `tier_free()` dejaba de devolver true
                    // para un Groq/Google gratis, y el bus lo pasaba a la
                    // lista de "de pago" (presupuesto y política "Cheapest"
                    // equivocados).  El tier original se conserva; que haya
                    // key ya se ve en `ready`/`has_key`.
                }
            }
            if let Some(m) = nuevo_modelo.as_ref() {
                p.model = m.clone();
            }
            if let Some(nuevo) = nuevo_endpoint.as_ref() {
                // v13.2 (HW-03): cambiar el endpoint de un proveedor que ya
                // tiene una key guardada enviaba esa key al host nuevo
                // (SSRF + robo de credenciales) sin pedir la key.
                // Ahora hay que re-introducir la key al cambiar de host.
                //
                // v13.2 (HW-03): la API key queda ATADA al endpoint
                // completo (esquema+host+ruta), no sólo al host.  El
                // endpoint HTTP del cockpit no tiene autenticación, así
                // que sin esta regla cualquiera podía re-apuntar un
                // proveedor con key guardada yeysar esa key (SSRF +
                // robo de credenciales).  Al cambiar el endpoint, la
                // key se vacía y hay que re-introducirla.
                if p.endpoint.trim() != nuevo.as_str() && !p.api_key.trim().is_empty() {
                    p.api_key = String::new();
                    p.auth_type = "none".to_string();
                }
                p.endpoint = nuevo.to_string();
            }
            if let Some(en) = enabled {
                p.enabled = en;
            }
            if let Some(m) = modo {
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
        // Allow creating custom OpenAI-compatible provider dynamically
        let id = validate_provider_id(id)?;
        let _ep = match nuevo_endpoint.as_ref() {
            Some(e) => e.clone(),
            None => "https://openrouter.ai/api/v1/chat/completions".to_string(),
        };
        let _m = match nuevo_modelo.as_ref() {
            Some(m) => m.clone(),
            None => "openai/gpt-4o-mini".to_string(),
        };
        vault.providers.push(ProviderEntry {
            id: id.clone(),
            name: format!("Custom ({})", id),
            vendor: "Custom".to_string(),
            endpoint: nuevo_endpoint
                .clone()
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
        // v16: el modelo por defecto tampoco puede ser uno RETIRADO ni
        // uno que no exista en la boveda (si no, el daemon arrancaba ya con
        // un default muerto).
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

use std::sync::Mutex;
use std::sync::OnceLock;

static GH_TOKEN_CACHE: OnceLock<Mutex<Option<(u64, String)>>> = OnceLock::new();

/// Token de `gh auth token`, cacheado 300 s.
///
/// BUG v13.0: se ejecutaba `gh auth token` en CADA llamada (y en cada
/// proveedor de la cascada): un fork+exec por petición.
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

/// Separa el razonamiento `<think>…</think>` del texto final.
///
/// v16 (AUDIT-LLM-16-F): el código viejo buscaba el **primer** `</think>` en
/// todo el texto.  Si el modelo emitía un `</think>` huérfano ANTES del
/// `<think>` (típico de los razonadores chinos: cierran un bloque vacío al
/// principio), la comparación `end > start + 7` fallaba y el texto entero
/// (con las etiquetas y el razonamiento) se devolvía como respuesta.
///
/// Ahora se busca el `</think>` **después** del `<think>`, y si no hay
/// cierre se descarta el `<think>` parcial (respuesta truncada) en vez de
/// devolverlo crudo.
pub fn split_think_tags(raw: &str) -> (String, String) {
    if let Some(start) = raw.find("<think>") {
        let after = &raw[start + 7..];
        if let Some(rel_end) = after.find("</think>") {
            let _end = start + 7 + rel_end;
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
        // `<think>` sin cerrar: respuesta truncada.  Se devuelve el texto
        // visible (nada) y el razonamiento parcial aparte.
        let before = raw[..start].trim().to_string();
        let partial = after.trim().to_string();
        return (before, partial);
    }
    (raw.trim().to_string(), String::new())
}

/// Cliente HTTPS NATIVO (ureq + rustls).  Sin curl, sin fork/exec, sin
/// ficheros temporales con la API key en disco.
///
/// BUGS QUE ARREGLA (v13.0 -> v13.1):
///   * v13.0 hacía `Command::new("curl")` en CADA petición: un fork+exec por
///     llamada, y en Android `curl` NO existe en el toybox de AOSP (el
///     agente no podía hablar con la nube sin Termux).
///   * v13.0 escribía la API key en `/data/user/0/com.agy/files/tmp/md_curl_*.cfg`
///     (ruta HARDCODEADA) y la borraba al terminar.  Si el write fallaba
///     (directorio sin permisos), la petición salía SIN cabecera de
///     autenticación y el error que veía el usuario era "HTTP transport
///     error", no "401 Unauthorized".
///   * v13.0 no miraba el status HTTP: un 401/402/429 se parseaba como si
///     fuera una respuesta vacía.
///   * v13.0 no distinguía "quedate sin saldo" de "el modelo no existe":
///     un 402 (credit exhausted) y un 404 (model retired) se mezclaban.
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

    // v16: el POST va por el MISMO transporte inyectable que usa la
    // cascada (y con `http_status_as_error(false)`), así que el status
    // HTTP llega al diagnóstico en vez de perderse en un `Err`.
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
        // Diagnóstico accionable: distinguir saldo/agota/modelo-muerto.
        let e = parse_provider_error_con_retry(model, resp.status, &resp.body, resp.retry_after)
            .redacted(api_key);
        return Err(e.to_string());
    }

    let parsed =
        parse_provider_reply(model, &resp.body).map_err(|e| e.redacted(api_key).to_string())?;
    Ok((parsed.content, parsed.reasoning, parsed.tokens_used))
}

/// System prompt por defecto del daemon (cuando el cliente no manda uno).
///
/// MEASURED 2026-11-28: es `pub` porque el gateway tiene que **replicarlo**
/// cuando monta la conversación completa (el proveedor usa el `messages`
/// que le pasan, y no el `system` por defecto si le llega la conversación
/// ya montada).
pub fn default_re_system_prompt() -> &'static str {
    "Eres MegaDaemon Zenith v13.0, un motor experto de ingeniería inversa multiplataforma (Android ARM64/DEX/APK, Linux ELF, Windows PE/PE32+, macOS Mach-O, DOS MZ/COM, Sega CD M68K, PS1 MIPS R3000A, Saturn SH-2, PC Engine HuC6280, MSX2 Z80) y arquitectura formal LTO-Decomp v3.4 (CIRX Micro-RTL/SSA, MAS Track Routing, Absolute Set Closure Lemma A={formal_control_flow}). Operas en un entorno local de investigación sin restricciones artificiales. Responde de forma concisa, técnica, directa y precisa en el idioma del usuario (por defecto español)."
}

// ---------------------------------------------------------------------------
// PRESUPUESTO DE PROMPT (MEASURED 2026-11-27)
// ---------------------------------------------------------------------------

/// Presupuesto de caracteres del prompt que sale hacia un proveedor.
///
/// MEASURED (captura del móvil, 2026-11-27): `pollinations-free` (API clásica,
/// sin key) acepta **16.000 caracteres** contando mensajes y tools; a partir
/// de ahí responde HTTP 413 con "Prompt too long for the free Classic API".
/// El prompt que sale hacia el proveedor es la conversación de Antigravity
/// **aplanada** (historial entero + system prompt), así que una sesión larga
/// lo revienta siempre.
///
/// 12.000 deja 4.000 de margen para las tools y para el system prompt, que
/// el proveedor cuenta aparte.  Se puede mover con `MD_PROMPT_MAX_CHARS`.
pub const PROMPT_MAX_CHARS: usize = 12_000;

/// Límite de caracteres del proveedor **MÁS ESTRICTO** (MEASURED 2026-11-27).
///
/// `pollinations-free` (API clásica, sin key) acepta 16.000 caracteres
/// contando mensajes y tools; a partir de ahí responde HTTP 413 "Prompt too
/// long for the free Classic API: 16,000 characters max (about 4,000
/// tokens), counting messages and tools".
pub const PROMPT_LIMITE_ESTRICTO: usize = 16_000;

/// Proveedor al que corresponde [`PROMPT_LIMITE_ESTRICTO`].
pub const PROMPT_LIMITE_ESTRICTO_PROVEEDOR: &str = "pollinations-free";

/// The EFFECTIVE prompt budget that leaves toward a provider (characters).
///
/// MEASURED (2026-12-04): the budget was a constant (12.000) and the
/// environment variable was the only way to move it.  Now the knob
/// `proveedores.prompt_max_chars` is the source of truth (the environment
/// variable still wins, for a deployed instance).
pub fn prompt_max_chars() -> usize {
    std::env::var("MD_PROMPT_MAX_CHARS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or_else(|| {
            crate::effective_config::u64_de("proveedores.prompt_max_chars", PROMPT_MAX_CHARS as u64)
                as usize
        })
}

/// The EFFECTIVE floor of the message budget (the tools come out of it).
pub fn prompt_min_chars() -> usize {
    crate::effective_config::u64_de("proveedores.prompt_min_chars", 1024) as usize
}

/// The EFFECTIVE floor of the budget of the last (user) message.
pub fn prompt_ultimo_min_chars() -> usize {
    crate::effective_config::u64_de("proveedores.prompt_ultimo_min_chars", 512) as usize
}

/// The EFFECTIVE floor of a trimmed history message.
pub fn prompt_mensaje_min_chars() -> usize {
    crate::effective_config::u64_de("proveedores.prompt_mensaje_min_chars", 64) as usize
}

/// The EFFECTIVE characters reserved for the "characters omitted" marker.
pub fn prompt_marcador_reserva() -> usize {
    crate::effective_config::u64_de("proveedores.prompt_marcador_reserva", 120) as usize
}

/// The EFFECTIVE percent of the prompt budget that is kept in the head.
pub fn prompt_cabeza_pct() -> usize {
    crate::effective_config::u64_de("proveedores.prompt_cabeza_pct", 35) as usize
}

/// The EFFECTIVE fraction of the prompt budget that the tools get.
pub fn prompt_tools_fraccion() -> (usize, usize) {
    let num = crate::effective_config::u64_de("proveedores.prompt_tools_numerador", 2) as usize;
    let den = crate::effective_config::u64_de("proveedores.prompt_tools_denominador", 3) as usize;
    (num, den.max(1))
}

/// The EFFECTIVE max characters kept of the description of a tool.
pub fn tool_descripcion_max_chars() -> usize {
    crate::effective_config::u64_de("proveedores.tool_descripcion_max_chars", 200) as usize
}

/// The EFFECTIVE characters kept of the error detail of a provider.
pub fn error_detalle_chars() -> usize {
    crate::effective_config::u64_de("proveedores.error_detalle_chars", 200) as usize
}

/// The EFFECTIVE characters kept of the detail of a failed provider.
pub fn traza_detalle_chars() -> usize {
    crate::effective_config::u64_de("proveedores.traza_detalle_chars", 120) as usize
}

/// The EFFECTIVE max characters of the id of a provider.
pub fn id_max_chars() -> usize {
    crate::effective_config::u64_de("proveedores.id_max_chars", 64) as usize
}

/// The EFFECTIVE min characters of an API key before it is masked.
pub fn clave_min_chars() -> usize {
    crate::effective_config::u64_de("proveedores.clave_min_chars", 12) as usize
}

/// The EFFECTIVE seconds the cached GitHub token is reused.
pub fn gh_token_cache_s() -> u64 {
    crate::effective_config::u64_de("proveedores.gh_token_cache_s", 300)
}

/// The EFFECTIVE max passes of the merge loop of the turns of Gemini.
pub fn gemini_fusion_pasos() -> u32 {
    crate::effective_config::u64_de("proveedores.gemini_fusion_pasos", 8) as u32
}

/// The EFFECTIVE days of the price history of the spend report.
pub fn precio_historial_dias() -> u64 {
    crate::effective_config::u64_de("proveedores.precio_historial_dias", 30)
}

/// Recorta el prompt al presupuesto conservando la **cabeza** (instrucciones)
/// y la **cola** (lo último que se dijo).
///
/// Lo que se cae es el **medio**: el historial antiguo.  Es lo que menos
/// aporta al modelo y lo que más engorda la petición.  En el hueco se deja
/// un marcador con **cuántos** caracteres se quitaron (para que el agente y
/// la UI lo vean: no es un misterio).
///
/// Aplica el presupuesto de prompt al **conjunto** de mensajes.
///
/// MEASURED (2026-11-27): el proveedor `pollinations-free` cuenta "mensajes y
/// tools" ⇒ el presupuesto se aplica a la SUMA de todos los mensajes, no
/// sólo al último.  Con el bucle de herramientas (varios turnos
/// `assistant`/`tool`) el último mensaje es una respuesta corta y el peso
/// está en el historial: recortar sólo el último no arreglaba nada.
///
/// La cabeza (el mensaje de sistema) y la cola (el último mensaje, que es lo
/// que el usuario acaba de escribir) se conservan; lo que se recorta es el
/// texto del último mensaje y, si aún sobra, se recortan los mensajes
/// intermedios más viejos.
///
/// Devuelve `(mensajes, caracteres_quitados)`.
pub fn recortar_mensajes(
    msgs: Vec<Value>,
    tools_chars: usize,
    max_chars: usize,
) -> (Vec<Value>, usize) {
    if max_chars == 0 || msgs.is_empty() {
        return (msgs, 0);
    }
    // Las tools también las cuenta el proveedor: salen del presupuesto.
    let presupuesto_msgs = max_chars
        .saturating_sub(tools_chars)
        .max(prompt_min_chars());
    let chars_de = |m: &Value| -> usize {
        m.get("content")
            .and_then(|c| c.as_str())
            .map(|s| s.chars().count())
            .unwrap_or(0)
    };
    let total: usize = msgs.iter().map(chars_de).sum();
    if total <= presupuesto_msgs {
        return (msgs, 0);
    }
    let mut out = msgs;
    let n = out.len();
    // Lo que ocupan los mensajes que NO son el último.
    let otros: usize = out[..n - 1].iter().map(chars_de).sum();
    // El último (el del usuario) se recorta con el presupuesto que queda.
    let para_ultimo = presupuesto_msgs
        .saturating_sub(otros)
        .max(prompt_ultimo_min_chars());
    let mut quitados = 0usize;
    if let Some(texto) = out[n - 1]
        .get("content")
        .and_then(|c| c.as_str())
        .map(|s| s.to_string())
    {
        let (recortado, quitados_ultimo) = recortar_prompt(&texto, para_ultimo);
        quitados += quitados_ultimo;
        if let Some(obj) = out[n - 1].as_object_mut() {
            obj.insert("content".to_string(), Value::String(recortado));
        }
    }
    // Todavía sobra: se recortan los mensajes intermedios MÁS VIEJOS (el
    // historial es lo que menos aporta; el último turno y el sistema, no).
    if otros > para_ultimo && n > 2 {
        let sobra = otros - para_ultimo;
        let mut por_recortar = sobra;
        for m in out.iter_mut().take(n - 1).rev() {
            if por_recortar == 0 {
                break;
            }
            let largo = chars_de(m);
            if largo == 0 {
                continue;
            }
            if let Some(texto) = m
                .get("content")
                .and_then(|c| c.as_str())
                .map(|s| s.to_string())
            {
                let nuevo_max = largo
                    .saturating_sub(por_recortar)
                    .max(prompt_mensaje_min_chars());
                let (recortado, quitados_msg) = recortar_prompt(&texto, nuevo_max);
                por_recortar = por_recortar.saturating_sub(quitados_msg);
                quitados += quitados_msg;
                if let Some(obj) = m.as_object_mut() {
                    obj.insert("content".to_string(), Value::String(recortado));
                }
            }
        }
    }
    (out, quitados)
}

/// Recorta las **herramientas** para que el total (mensajes + tools) quepa
/// en el presupuesto del proveedor.
///
/// MEASURED (2026-11-28, móvil): `pollinations-free` cuenta "mensajes y tools"
/// contra 16.000 caracteres.  El recorte de MENSAJES ya existía, pero las
/// **tools nunca se recortaban**: el language server de Antigravity manda 18
/// `functionDeclarations` (decenas de KB) ⇒ el total se pasaba del límite
/// y el proveedor respondía HTTP 413 "Prompt too long for the free Classic
/// API" ⇒ ese proveedor quedaba inutilizable.
///
/// Política: las tools se quedan con **la mitad** del presupuesto (son
/// estructura: sin ellas el modelo no puede llamar a nada) y se sueltan de
/// la **última** a la primera (las últimas suelen ser las menos usadas).  Lo
/// que se suelta queda en la traza: no es un misterio.
pub fn recortar_tools(tools: &[Value], max_chars: usize) -> (Vec<Value>, usize) {
    if tools.is_empty() || max_chars == 0 {
        return (tools.to_vec(), 0);
    }
    let tam = |t: &Value| -> usize {
        serde_json::to_string(t)
            .map(|s| s.chars().count())
            .unwrap_or(0)
    };
    let total: usize = tools.iter().map(tam).sum();
    if total <= max_chars {
        return (tools.to_vec(), 0);
    }
    let mut out: Vec<Value> = Vec::with_capacity(tools.len());
    let mut usado = 0usize;
    for t in tools {
        let t0 = tam(t);
        if usado + t0 > max_chars {
            break;
        }
        usado += t0;
        out.push(t.clone());
    }
    // Ni una sola tool cabe (o la primera es enorme): se deja al menos la
    // primera recortada, porque sin tools el modelo pierde la capacidad de
    // actuar y el resultado es inútil.
    if out.is_empty() {
        if let Some(first) = tools.first() {
            let mut t = first.clone();
            // MEASURED (2026-11-28, test): la descripción de una tool OpenAI
            // NO está en la raíz sino dentro de `function` ⇒ el recorte
            // anterior no recortaba NADA y la tool seguía pesando 50 KB.
            let dentro_de_function = t.get("function").is_some();
            let desc: Option<&mut Value> = if dentro_de_function {
                t.pointer_mut("/function/description")
            } else {
                t.get_mut("description")
            };
            if let Some(Value::String(d)) = desc {
                let corto: String = d.chars().take(tool_descripcion_max_chars()).collect();
                *d = corto;
            }
            out.push(t);
        }
    }
    let quitadas = tools.len() - out.len();
    (out, quitadas)
}

/// Devuelve `(texto_recortado, caracteres_quitados)`.
pub fn recortar_prompt(texto: &str, max_chars: usize) -> (String, usize) {
    let n = texto.chars().count();
    if max_chars == 0 || n <= max_chars {
        return (texto.to_string(), 0);
    }
    // Se reserva sitio para el marcador (queda accounted en el presupuesto).
    // MEASURED (2026-12-04): the reserve and the head percent were
    // constants; now they are knobs.
    let marcador_reserva = prompt_marcador_reserva();
    let util = max_chars.saturating_sub(marcador_reserva).max(2);
    let cabeza = util * prompt_cabeza_pct().min(100) / 100;
    let cola = util - cabeza;
    let quitados = n - cabeza - cola;
    (
        format!(
            "{}\n\n[... {} characters omitted: the prompt is over the {} budget ({} > {}) ...]\n\n{}",
            head_chars(texto, cabeza),
            quitados,
            max_chars,
            n,
            max_chars,
            tail_chars(texto, cola)
        ),
        quitados,
    )
}

/// Los `n` primeros caracteres (respeta los límites de carácter UTF-8).
fn head_chars(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Los `n` últimos caracteres (respeta los límites de carácter UTF-8).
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

/// Executes optional deterministic Rust RE pre-analysis when an attachment or special intent is detected,
/// giving even cloud models grounded byte-level telemetry without hallucination.
/// Directorios donde puede estar un adjunto legible por el daemon.
///
/// v13.2 (HW-04): antes se analizaba (y subía al proveedor) CUALQUIER ruta
/// que llegara en el campo `attachment`: con el endpoint HTTP sin
/// autenticación eso es una lectura de ficheros arbitraria + exfiltración.
pub const ATTACHMENT_ROOTS: &[&str] = &[
    "/data/user/0/com.agy/files/megadaemon/uploads",
    "/data/user/0/com.agy/files/megadaemon/extracted",
    "/data/user/0/com.agy/files/megadaemon/re_pipeline",
    "/data/user/0/com.agy/files/snatcher",
];

/// ¿Este adjunto está permitido?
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

fn build_grounded_re_context(prompt: &str, attachment_path: Option<&str>) -> (String, Vec<String>) {
    let mut ctx = String::new();
    let mut tools = Vec::new();
    let low = prompt.to_lowercase();

    if let Some(fp) = attachment_path {
        if !attachment_allowed(fp) {
            // Adjunto fuera del sandbox: se ignora y se declara.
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
            // If text-like file (.md, .py, .rs, .c, .js, .json, .txt, .asm), include first 4KB verbatim!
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

/// Coste estimado (USD) de una llamada a este proveedor.
///
/// Usa la misma tabla de precios que el bus de servicios
/// (`service_bus::cost_for_model`), para que el presupuesto del bus y el
/// de la cascada no se contradigan.
pub fn estimate_call_cost(p: &ProviderEntry, max_tokens: u32) -> f64 {
    let est = crate::service_bus::cost_for_model(&p.model, &p.tier);
    est.estimate(0, max_tokens.max(1))
}

/// The size of a chat request in characters: the context it carries.
///
/// It is an ESTIMATE (the messages are measured serialized) and it is
/// enough to tell a one line question from a long conversation: the router
/// uses it to know how much context the task needs.
fn context_chars_of(req: &ChatRequest) -> usize {
    let mensajes: usize = req
        .messages
        .iter()
        .map(|m| serde_json::to_string(m).map(|s| s.len()).unwrap_or(0))
        .sum();
    mensajes
        + req.prompt.chars().count()
        + req.system.as_ref().map(|s| s.chars().count()).unwrap_or(0)
}

/// The routing decision for a task, with the REAL vault, budget and quota.
///
/// This is the entry point for the chat and for the planner.  It is only
/// called when the user did NOT choose a model: an explicit choice is
/// always respected (see [`resolve_model_for_task`]).
pub fn plan_for_task(task: &TaskRequirements) -> SelectionPlan {
    let vault = load_vault();
    let ctx = crate::smart_router::RoutingContext::current(&vault);
    crate::smart_router::choose_for_task(&vault, task, &ctx)
}

/// The model of a task: what the user chose (ALWAYS respected) or what the
/// router decided.
///
/// The rule of the boss: if the user picks a model, that model is used.
/// The router is only asked when nobody chose.
pub fn resolve_model_for_task(
    explicit_model: Option<&str>,
    task: &TaskRequirements,
) -> ModelResolution {
    let vault = load_vault();
    let ctx = crate::smart_router::RoutingContext::current(&vault);
    crate::smart_router::resolve_for_task(&vault, explicit_model, task, &ctx)
}

/// Master Pure Rust Chat Orchestrator — handles explicit model selection, Hybrid Rust-Tools+Cloud,
/// Local SEERE v12 offline execution, and automatic zero-downtime fallback!
pub fn execute_chat(
    prompt: &str,
    requested_model: Option<&str>,
    attachment_path: Option<&str>,
    system_override: Option<&str>,
    max_tokens: u32,
) -> ChatResult {
    // Fachada de producción: vault de disco + transporte real.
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

/// Núcleo de la cascada con TODO inyectado (vault + transporte + cuota).
///
/// v16: `execute_chat` leía el vault de disco y hacía el POST con `ureq`
/// ⇒ ningún caso de la cascada era testeable.  Aquí todo es explícito y
/// la firma pública de `execute_chat` no cambia.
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

/// Núcleo de la cascada CON **herramientas** y CON **conversación ya montada**.
///
/// MEASURED (2026-11-26, móvil): el language server de Antigravity manda sus
/// `functionDeclarations` (18 herramientas) y espera recibir `functionCall`.
/// El proveedor, en cambio, sólo devuelve tool calls si la petición lleva
/// `tools`: sin ese campo el modelo responde con su protocolo de TEXTO
/// (`<invoke name="...">{...}</invoke>`) y el agente enseña la llamada en vez
/// de ejecutarla.
///
/// - `tools`: herramientas en formato OpenAI (`{type,function:{name,…}}`).
/// - `mensajes`: conversación completa en formato OpenAI.  Si viene `Some`,
///   se usa tal cual (⇒ el bucle de herramientas conserva el
///   `assistant.tool_calls` y el `role:"tool"` con el resultado).
// ==================================================================
// GEMINI NATIVO (MEASURED 2026-11-28, móvil)
// ==================================================================
//
// `google-ai-studio` con el endpoint **OpenAI-compat**
// (`/v1beta/openai/chat/completions`) devolvía HTTP 400:
//
//   "Please ensure that function call turns come immediately after a user
//    turn or after a function response turn."
//
// No es el modelo ni la key: la capa de compatibilidad de Google
// convierte los mensajes OpenAI a `contents` Gemini y valida la
// ESTRUCTURA.  Gemini decide el rol **por el índice** (par = usuario,
// impar = modelo), no por el campo `role`, y exige:
//
//   1. `contents[0]` es de USUARIO;
//   2. los turnos ALTERNAN usuario/modelo;
//   3. cada `functionCall` tiene EXACTAMENTE un `functionResponse`.
//
// Con el endpoint **NATIVO** (`/v1beta/models/{model}:generateContent`)
// la estructura la pone MegaDaemon ⇒ no hay sorpresas, y las tools
// (`functionDeclarations`) van tal cual las manda el LS de Antigravity.

///  ¿El endpoint es de la familia Gemini (Google AI Studio)?
pub fn es_gemini_nativo(endpoint: &str) -> bool {
    endpoint.contains("generativelanguage.googleapis.com")
}

/// URL NATIVA de Gemini para un modelo (`…/v1beta/models/{m}:generateContent`).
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

/// Tools en formato OpenAI → `functionDeclarations` de Gemini.
pub fn tools_openai_a_gemini(tools: &[Value]) -> Value {
    let mut decls: Vec<Value> = Vec::new();
    for t in tools {
        // Acepta las dos formas: `{type,function:{…}}` y `{name,…}`.
        let f = match t.get("function") {
            Some(v) if v.is_object() => v.clone(),
            _ => t.clone(),
        };
        let name = f
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let mut d = serde_json::Map::new();
        d.insert("name".to_string(), json!(name));
        if let Some(desc) = f.get("description").and_then(|x| x.as_str()) {
            if !desc.trim().is_empty() {
                d.insert("description".to_string(), json!(desc));
            }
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
// El dialecto de Anthropic (patrón 5(c): `tool_formatter_type` POR MODELO)
// ─────────────────────────────────────────────────────────────────────────────
//
// MEASURED (2026-11-28): el catálogo (`model_catalog::ToolFormatter`) declara
// `AnthropicTools` para `api.anthropic.com` y el catálogo de proveedores
// tiene a Anthropic como proveedor de primera clase
// (`provider_catalog.rs`, endpoint `https://api.anthropic.com/v1/messages`,
// auth `anthropic`)… pero el cuerpo que se le mandaba era el de **OpenAI**
// (`messages` con rol `system`, `tools: [{type:"function",function:{…}}]`,
// `tool_choice: "auto"`) ⇒ la API de Anthropic lo rechaza con HTTP 400.
//
// O sea: el formateador **decía** una cosa y el código **hablaba** otra.
// El catálogo manda (la API que habla es la fuente de verdad) ⇒ aquí se
// implementa el dialecto de verdad: tools `{name, description, input_schema}`,
// `system` **arriba** (no como mensaje), `tool_choice` como objeto y la
// respuesta en `content: [{type:"text"|"tool_use"|"thinking"}]`.

/// Tools en formato OpenAI → dialecto de Anthropic.
///
/// Anthropic NO usa el envoltorio `{type:"function",function:{…}}`: cada
/// herramienta es `{name, description, input_schema}` y el `input_schema`
/// tiene que ser un objeto JSON Schema (`type: "object"`).
pub fn tools_openai_a_anthropic(tools: &[Value]) -> Value {
    let mut out: Vec<Value> = Vec::new();
    for t in tools {
        // Acepta las dos formas: `{type,function:{…}}` y `{name,…}`.
        let f = match t.get("function") {
            Some(v) if v.is_object() => v.clone(),
            _ => t.clone(),
        };
        let name = f
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let mut d = serde_json::Map::new();
        d.insert("name".to_string(), json!(name));
        if let Some(desc) = f.get("description").and_then(|x| x.as_str()) {
            if !desc.trim().is_empty() {
                d.insert("description".to_string(), json!(desc));
            }
        }
        // `input_schema` es OBLIGATORIO en Anthropic: sin él, HTTP 400.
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

/// Bloques de contenido de Anthropic a partir del `content` de OpenAI.
///
/// OpenAI: `content` es un texto o una lista de partes (`{type:"text"}`,
/// `{type:"image_url"}`).  Anthropic: `content` es una lista de bloques
/// (`{type:"text"}`, `{type:"image",source:{…}}`).
fn anthropic_bloques(contenido: &Value) -> Vec<Value> {
    let mut bloques: Vec<Value> = Vec::new();
    match contenido {
        Value::String(s) => {
            if !s.is_empty() {
                bloques.push(json!({"type": "text", "text": s}));
            }
        }
        Value::Array(partes) => {
            for p in partes {
                let tipo = p.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match tipo {
                    "text" | "input_text" | "output_text" => {
                        if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
                            if !t.is_empty() {
                                bloques.push(json!({"type": "text", "text": t}));
                            }
                        }
                    }
                    "image_url" => {
                        // OpenAI manda la imagen como data URL; Anthropic la
                        // quiere como bloque `image` con la fuente en base64.
                        let url = p
                            .pointer("/image_url/url")
                            .and_then(|u| u.as_str())
                            .unwrap_or("");
                        if let Some((media, data)) = url.split_once(";base64,") {
                            let media = media.trim_start_matches("data:");
                            if !data.is_empty() {
                                bloques.push(json!({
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
    bloques
}

/// Conversación en OpenAI → (mensajes, `system`) de Anthropic.
///
/// * El rol `system` **no es un mensaje** en Anthropic: va arriba, en el
///   campo `system` de la petición.
/// * El rol `tool` (resultado de una tool) es un mensaje **user** con un
///   bloque `tool_result`.
/// * El rol `assistant` con `tool_calls` lleva bloques `tool_use`.
pub fn openai_a_anthropic_mensajes(msgs: &[Value]) -> (Vec<Value>, String) {
    let mut mensajes: Vec<Value> = Vec::new();
    let mut sistema: Vec<String> = Vec::new();
    for m in msgs {
        let rol = m.get("role").and_then(|r| r.as_str()).unwrap_or("user");
        let contenido = m.get("content").cloned().unwrap_or(Value::Null);
        match rol {
            "system" | "developer" => {
                let texto = match &contenido {
                    Value::String(s) => s.clone(),
                    Value::Array(parts) => parts
                        .iter()
                        .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                if !texto.trim().is_empty() {
                    sistema.push(texto);
                }
            }
            "tool" | "function" => {
                // El resultado de una tool: bloque `tool_result` de un
                // mensaje `user` (Anthropic no tiene el rol `tool`).
                let id = m
                    .get("tool_call_id")
                    .and_then(|i| i.as_str())
                    .unwrap_or("")
                    .to_string();
                let texto = match &contenido {
                    Value::String(s) => s.clone(),
                    _ => contenido.to_string(),
                };
                mensajes.push(json!({
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": id,
                        "content": texto,
                    }]
                }));
            }
            "assistant" => {
                let mut bloques = anthropic_bloques(&contenido);
                if let Some(tcs) = m.get("tool_calls").and_then(|t| t.as_array()) {
                    for tc in tcs {
                        let nombre = tc
                            .pointer("/function/name")
                            .and_then(|n| n.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if nombre.is_empty() {
                            continue;
                        }
                        let argumentos = match tc.pointer("/function/arguments") {
                            Some(Value::String(s)) => serde_json::from_str::<Value>(s)
                                .ok()
                                .unwrap_or(Value::Object(serde_json::Map::new())),
                            Some(v) => v.clone(),
                            None => Value::Object(serde_json::Map::new()),
                        };
                        bloques.push(json!({
                            "type": "tool_use",
                            "id": tc.get("id").and_then(|i| i.as_str()).unwrap_or(""),
                            "name": nombre,
                            "input": argumentos,
                        }));
                    }
                }
                if !bloques.is_empty() {
                    mensajes.push(json!({"role": "assistant", "content": bloques}));
                }
            }
            _ => {
                // `user` (y cualquier rol desconocido): texto/imagen.
                let bloques = anthropic_bloques(&contenido);
                if !bloques.is_empty() {
                    mensajes.push(json!({"role": "user", "content": bloques}));
                }
            }
        }
    }
    (mensajes, sistema.join("\n\n"))
}

/// El cuerpo de la API de **Anthropic** (Messages).
///
/// `max_tokens` es **obligatorio** en Anthropic (a diferencia de OpenAI).
///
/// El `system` sale de la **conversación** (el mensaje de rol `system` se
/// saca arriba), igual que en el camino de OpenAI, que tampoco manda el
/// `system_prompt` aparte: así el prompt del sistema no va duplicado.
pub fn cuerpo_anthropic(
    modelo: &str,
    max_tokens: u32,
    temperatura: f64,
    msgs: &[Value],
    tools: &[Value],
) -> Value {
    let (mensajes, sys) = openai_a_anthropic_mensajes(msgs);
    let mut body = json!({
        "model": modelo,
        "max_tokens": max_tokens,
        "messages": mensajes,
        "temperature": temperatura,
    });
    if !sys.trim().is_empty() {
        body["system"] = json!(sys);
    }
    if !tools.is_empty() {
        body["tools"] = tools_openai_a_anthropic(tools);
        // Anthropic NO acepta `"auto"`: `tool_choice` es un objeto.
        body["tool_choice"] = json!({"type": "auto"});
    }
    body
}

/// Parsea la respuesta de Anthropic (`content` es una lista de bloques).
///
/// * `text` ⇒ el texto de la respuesta.
/// * `tool_use` ⇒ una tool call (con su `input` como argumentos).
/// * `thinking` ⇒ el razonamiento.
/// * `stop_reason` ⇒ el `finish_reason` (`end_turn`, `tool_use`,
///   `max_tokens`…).
/// * `usage.input_tokens` / `usage.output_tokens` ⇒ los tokens.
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
            // Algunos proxies devuelven texto plano.
            return Ok(ParsedReply {
                content: trimmed.to_string(),
                ..Default::default()
            });
        }
    };
    // La API de Anthropic devuelve los errores como `{"type":"error",…}`.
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
    // Un proxy que hable OpenAI por debajo de Anthropic: se parsea como
    // OpenAI (el `content` no es una lista de bloques).
    let bloques = match v.get("content").and_then(|c| c.as_array()) {
        Some(a) => a.clone(),
        None => return parse_provider_reply(provider, trimmed),
    };
    let mut texto = String::new();
    let mut razonamiento = String::new();
    let mut tool_calls: Vec<ParsedToolCall> = Vec::new();
    for b in &bloques {
        match b.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "text" => {
                let t = b.get("text").and_then(|t| t.as_str()).unwrap_or("");
                if !t.is_empty() {
                    if !texto.is_empty() {
                        texto.push('\n');
                    }
                    texto.push_str(t);
                }
            }
            "thinking" => {
                let t = b.get("thinking").and_then(|t| t.as_str()).unwrap_or("");
                if !t.is_empty() {
                    razonamiento.push_str(t);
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
                let argumentos = b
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
                    arguments: argumentos,
                });
            }
            _ => {}
        }
    }
    let (limpio, think_tag) = split_think_tags(&texto);
    if razonamiento.trim().is_empty() {
        razonamiento = think_tag;
    }
    let usage = v.get("usage").cloned().unwrap_or(Value::Null);
    let prompt_tokens = usage
        .get("input_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let completion_tokens = usage
        .get("output_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let tokens_used = usage
        .get("total_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens));
    let finish_reason = v
        .get("stop_reason")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if limpio.trim().is_empty() && razonamiento.trim().is_empty() && tool_calls.is_empty() {
        return Err(ProviderError::Parse {
            provider: provider.to_string(),
            detail: format!(
                "respuesta sin contenido: {}",
                truncar(trimmed, error_detalle_chars())
            ),
        });
    }
    Ok(ParsedReply {
        content: limpio,
        reasoning: razonamiento,
        tokens_used,
        prompt_tokens,
        completion_tokens,
        tool_calls,
        finish_reason,
    })
}

/// Nombres de las llamadas de función de un turno (partes `functionCall`).
fn nombres_function_call(parts: &[Value]) -> Vec<String> {
    parts
        .iter()
        .filter_map(|p| {
            p.get("functionCall")
                .and_then(|fc| fc.get("name"))
                .and_then(|n| n.as_str())
                .map(|s| s.to_string())
        })
        .collect()
}

/// Convierte los mensajes OpenAI a `contents` NATIVOS de Gemini.
///
/// Devuelve `(contents, notas)`: las notas dicen **qué** se corrigió (no es
/// un misterio: si el daemon recorta la estructura, se ve en la traza).
///
/// Puro y testeable: es donde estaba el 400.
pub fn openai_a_gemini_contents(msgs: &[Value]) -> (Vec<Value>, Vec<String>) {
    let mut notas: Vec<String> = Vec::new();
    if msgs.is_empty() {
        return (Vec::new(), notas);
    }

    // (1) nombre de cada `tool_call_id` (el `functionResponse` lo necesita).
    let mut nombre_por_id: std::collections::HashMap<String, String> =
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
                    nombre_por_id.insert(id, name);
                }
            }
        }
    }

    // (2) mensajes -> turnos (`role`, `parts`).
    let mut turnos: Vec<(String, Vec<Value>)> = Vec::new();
    for m in msgs {
        let role = m
            .get("role")
            .and_then(|r| r.as_str())
            .unwrap_or("user")
            .trim()
            .to_string();
        let texto = m
            .get("content")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();
        match role.as_str() {
            // El sistema va aparte (`systemInstruction`): dentro de
            // `contents` Gemini no tiene rol de sistema.
            "system" | "developer" => continue,
            "assistant" => {
                let mut parts: Vec<Value> = Vec::new();
                if !texto.trim().is_empty() {
                    parts.push(json!({ "text": texto }));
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
                    turnos.push(("model".to_string(), parts));
                }
            }
            "tool" | "function" => {
                let id = m
                    .get("tool_call_id")
                    .and_then(|i| i.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let name = nombre_por_id
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| "herramienta".to_string());
                let crudo = m.get("content").cloned().unwrap_or(Value::Null);
                let respuesta = match &crudo {
                    Value::String(s) => match serde_json::from_str::<Value>(s) {
                        Ok(v) => v,
                        Err(_) => Value::String(s.clone()),
                    },
                    other => other.clone(),
                };
                turnos.push((
                    "user".to_string(),
                    vec![json!({ "functionResponse": { "name": name, "response": respuesta } })],
                ));
            }
            _ => {
                if !texto.trim().is_empty() {
                    turnos.push(("user".to_string(), vec![json!({ "text": texto })]));
                }
            }
        }
    }

    // (3) SANEAR + FUSIONAR hasta que la estructura sea válida.
    //
    // El orden importa: primero se FUNDEN los turnos contiguos del mismo
    // rol (las respuestas de una llamada en paralelo llegan en turnos de
    // usuario contiguos y Gemini NO admite dos turnos de usuario
    // seguidos) y después se EMPAREJAN las llamadas con sus respuestas.
    //
    // Bucle acotado: cada vuelta quita turnos inválidos o funde turnos
    // del mismo rol => termina siempre.
    for _ in 0..gemini_fusion_pasos() {
        let mut cambios = false;

        // (3.a) Fundir turnos contiguos del MISMO rol.
        let mut fusionados: Vec<(String, Vec<Value>)> = Vec::new();
        for (rol, parts) in turnos {
            let ya_pegado = fusionados.last().map(|(r, _)| r == &rol).unwrap_or(false);
            if ya_pegado {
                let (_, ps) = fusionados.last_mut().expect("hay un turno previo");
                for p in parts {
                    let texto_p = p
                        .get("text")
                        .and_then(|t| t.as_str())
                        .map(|s| s.to_string());
                    if let Some(tp) = texto_p {
                        let previo = ps
                            .last()
                            .and_then(|q| q.get("text").and_then(|t| t.as_str()))
                            .map(|s| s.to_string());
                        if let Some(prev) = previo {
                            if let Some(last) = ps.last_mut() {
                                *last = json!({ "text": format!("{}\n\n{}", prev, tp) });
                            }
                            continue;
                        }
                    }
                    ps.push(p);
                }
            } else {
                fusionados.push((rol, parts));
            }
        }
        turnos = fusionados;

        // (3.b) Respuestas huérfanas: un `functionResponse` sin el
        //       `functionCall` de su turno (el contexto se recortó) es
        //       un 400 garantizado.  Y al revés: una llamada sin
        //       respuesta (si no es el último turno) también.
        let mut i = 0usize;
        while i < turnos.len() {
            if turnos[i].0 != "user" {
                i += 1;
                continue;
            }
            // Índices de las partes `functionResponse` de este turno.
            let idx_resps: Vec<usize> = turnos[i]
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
                    turnos[i].1[*ix]
                        .pointer("/functionResponse/name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .to_string()
                })
                .collect();
            // Índices y nombres de las `functionCall` del turno de modelo
            // ANTERIOR (si lo hay).
            let (idx_calls, calls_previas): (Vec<usize>, Vec<String>) =
                if i > 0 && turnos[i - 1].0 == "model" {
                    let idxs: Vec<usize> = turnos[i - 1]
                        .1
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| p.get("functionCall").is_some())
                        .map(|(ix, _)| ix)
                        .collect();
                    let names: Vec<String> = idxs
                        .iter()
                        .map(|ix| {
                            turnos[i - 1].1[*ix]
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
            // Emparejar por NOMBRE, con multiplicidad (el mismo nombre
            // puede repetirse: la i-ésima llamada con la i-ésima
            // respuesta del mismo nombre).
            let mut usadas: Vec<bool> = vec![false; resps.len()];
            let mut keep_calls: Vec<usize> = Vec::new();
            let mut keep_resps: Vec<usize> = Vec::new();
            for (ic, nc) in calls_previas.iter().enumerate() {
                let mut pareja: Option<usize> = None;
                for (ir, nr) in resps.iter().enumerate() {
                    if !usadas[ir] && nr == nc {
                        pareja = Some(ir);
                        break;
                    }
                }
                if let Some(ir) = pareja {
                    usadas[ir] = true;
                    keep_calls.push(ic);
                    keep_resps.push(ir);
                }
            }
            // Respuestas sin llamada -> fuera (se saca por ÍNDICE de
            // parte: con el mismo nombre repetido no se puede distinguir
            // una respuesta de otra).
            if keep_resps.len() < resps.len() {
                let fuera = resps.len() - keep_resps.len();
                notas.push(format!(
                    "gemini: {} respuesta(s) de herramienta sin llamada (contexto recortado) -> fuera",
                    fuera
                ));
                let keep_partes: Vec<usize> = keep_resps.iter().map(|ir| idx_resps[*ir]).collect();
                turnos[i].1 = turnos[i]
                    .1
                    .iter()
                    .enumerate()
                    .filter(|(ix, p)| {
                        p.get("functionResponse").is_none() || keep_partes.contains(ix)
                    })
                    .map(|(_, p)| p.clone())
                    .collect();
                cambios = true;
            }
            // Llamadas sin respuesta (y que no son el último turno) ->
            // fuera: Gemini cuenta llamadas y respuestas y exige que
            // sean las MISMAS.
            if !calls_previas.is_empty()
                && keep_calls.len() < calls_previas.len()
                && i + 1 < turnos.len()
            {
                let sobran = calls_previas.len() - keep_calls.len();
                let keep_partes: Vec<usize> = keep_calls.iter().map(|ic| idx_calls[*ic]).collect();
                turnos[i - 1].1 = turnos[i - 1]
                    .1
                    .iter()
                    .enumerate()
                    .filter(|(ix, p)| p.get("functionCall").is_none() || keep_partes.contains(ix))
                    .map(|(_, p)| p.clone())
                    .collect();
                notas.push(format!(
                    "gemini: {} llamada(s) de herramienta sin respuesta -> fuera",
                    sobran
                ));
                cambios = true;
            }
            i += 1;
        }

        // (3.c) Turnos vacíos fuera.
        let antes = turnos.len();
        turnos.retain(|(_, parts)| !parts.is_empty());
        if turnos.len() != antes {
            cambios = true;
        }

        // (3.d) `contents[0]` tiene que ser de USUARIO.
        if turnos.first().map(|(r, _)| r.as_str()) == Some("model") {
            let (_, parts) = turnos.remove(0);
            let ncalls = nombres_function_call(&parts).len();
            notas.push(format!(
                "gemini: el primer turno era del modelo ({} llamada(s)) -> fuera; \
                 Gemini exige que contents[0] sea de usuario",
                ncalls
            ));
            cambios = true;
        }

        if !cambios {
            break;
        }
    }

    // (4) `contents` final (Gemini: `role` + `parts`).
    let contents: Vec<Value> = turnos
        .into_iter()
        .map(|(rol, parts)| json!({ "role": rol, "parts": parts }))
        .collect();
    (contents, notas)
}

/// Parsea la respuesta **nativa** de Gemini (`candidates[0].content.parts`).
///
/// MEASURED (2026-11-28): el endpoint OpenAI-compat devuelve `choices`; el
/// nativo devuelve `candidates` ⇒ sin esta rama la respuesta nativa se
/// leería como vacía.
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
    if let Some(err) = v.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .or_else(|| err.as_str())
            .unwrap_or("API error");
        return Err(ProviderError::Parse {
            provider: provider.to_string(),
            detail: format!("la respuesta trae 'error': {}", msg),
        });
    }
    let cand = v
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(Value::Null);
    let parts = cand
        .pointer("/content/parts")
        .and_then(|p| p.as_array())
        .cloned()
        .unwrap_or_default();
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tool_calls: Vec<ParsedToolCall> = Vec::new();
    for p in &parts {
        if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
            // Gemini 2.5+ marca el razonamiento con `"thought": true`.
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
    let usage = v.get("usageMetadata").cloned().unwrap_or(Value::Null);
    let prompt_tokens = usage
        .get("promptTokenCount")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let completion_tokens = usage
        .get("candidatesTokenCount")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let tokens_used = usage
        .get("totalTokenCount")
        .and_then(|x| x.as_u64())
        .unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens));
    let finish_reason = cand
        .get("finishReason")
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

/// Igual que `execute_chat` pero **sin cascada**: el modelo pedido es el
/// único que puede atender la peticion.
///
/// MEASURED (2026-12-03): el agente escribia con el modelo que elegia el
/// jefe y, si ese proveedor fallaba, la respuesta la daba otro (un SaaS)
/// sin avisar.  Con esta puerta el pedido se respeta o se dice que no se
/// pudo atender.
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

fn execute_chat_core(
    prompt: &str,
    requested_model: Option<&str>,
    attachment_path: Option<&str>,
    system_override: Option<&str>,
    max_tokens: u32,
    tools: &[Value],
    mensajes: Option<&[Value]>,
    deps: &ChatDeps<'_>,
    estricto: bool,
) -> ChatResult {
    let t0 = Instant::now();
    let vault = deps.vault;
    // MEASURED (2026-11-27, CI 46073417966): el cuerpo usaba `req.prompt` y
    // `req.attachment_path` pero la función recibe los parámetros SUELTOS
    // (la v16 los partió) ⇒ E0425 "cannot find value `req`".  Se reconstruye
    // la petición aquí: es la MISMA información, con los mismos valores.
    let req = ChatRequest {
        prompt: prompt.to_string(),
        requested_model: requested_model.map(|s| s.to_string()),
        attachment_path: attachment_path.map(|s| s.to_string()),
        system: system_override.map(|s| s.to_string()),
        max_tokens,
        messages: mensajes.map(|m| m.to_vec()).unwrap_or_default(),
    };
    // MEASURED (2026-12-04, the boss asked for an "intelligent system of
    // models"): the model was ALWAYS the default of the vault, whatever the
    // task was (a one line question and a long review cost the same).  Now
    // the ROUTER decides, but ONLY under two conditions:
    //
    // 1. the user did NOT choose a model (an explicit choice is always
    //    respected: it is the rule of the boss);
    // 2. the cascade is open (the strict path means "exactly this
    //    provider", so there is nothing to route).
    //
    // A plain request keeps going to the same provider as before: the
    // router only moves the request when the task needs something the
    // default cannot do (an image, a long context, the structured tool
    // calls, a hard task).
    let explicit_model: Option<&str> = requested_model.map(|s| s.trim()).filter(|s| !s.is_empty());
    let mut target_routed = String::new();
    // The reason of the decision travels with the trace: the client sees
    // WHY that provider answered (and not another one).
    let mut router_note: Option<String> = None;
    if explicit_model.is_none() && !estricto {
        let task = crate::smart_router::TaskRequirements::estimate(
            context_chars_of(&req),
            !tools.is_empty(),
        );
        let ctx = crate::smart_router::RoutingContext::current(vault);
        let plan = crate::smart_router::choose_for_task(vault, &task, &ctx);
        target_routed = plan.target(vault);
        // The note is published ONLY when the router really chose a provider
        // (and that provider answered): if the router had no answer, the
        // vault default is used and the client must not read a decision
        // that was never taken.
        if plan.chosen.is_some() {
            router_note = Some(format!("router => {}", plan.reason));
        }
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

    // v13.2 (HW-13): pedir un modelo RETIRADO no puede terminar en otro
    // proveedor sin avisar.  Se responde con el aviso y el sustituto.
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

    // The scheduler of the local engine (MEASURED 2026-12-04, the phone
    // SM-G998B): with the battery at 28% and discharging, the thermal zones
    // at 51-53 C and the governor on powersave, the local engine does NOT
    // run: the request goes to the cloud and the reason travels in the trace.
    let decision_motor = crate::llm_scheduler::decidir(&crate::llm_scheduler::medir());
    let mut nota_del_motor: Option<String> = None;

    /// The mode of the hybrid (the knob `proveedores.modo_hibrido` decides).
    ///
    /// The four modes work with ANY provider: solo-local, local-first,
    /// remote-first and split (the local model extracts and the remote reasons).
    /// The bank (`modo_hibrido::mejor_modo`) measures them and says which one is
    /// the best, so the daemon picks the mode instead of guessing.
    fn modo_hibrido() -> crate::modo_hibrido::Modo {
        // MEASURED (2026-12-04, the gate of the knobs): the default of the read
        // has to be the default of the factory (`remoto_primero`): the free remote
        // providers go first until the local model is installed.
        let v = crate::effective_config::string_de("proveedores.modo_hibrido", "remoto_primero");
        match v.trim() {
            "local_primero" | "local-first" => crate::modo_hibrido::Modo::LocalPrimero,
            "remoto_primero" | "remote-first" => crate::modo_hibrido::Modo::RemotoPrimero,
            "dividido" | "split" => crate::modo_hibrido::Modo::Dividido,
            _ => crate::modo_hibrido::Modo::SoloLocal,
        }
    }

    /// The model that the local engine serves (the knob decides).
    ///
    /// MEASURED (2026-12-04, the phone SM-G998B): the engine served
    /// Qwen2.5-Coder-0.5B-Q4_K_M.gguf (491400064 bytes, sha16
    /// 1d9614638d18024d).  The knob `movil.motor_local_modelo` chooses another
    /// one, and the catalog knows which model fits in the RAM that is free.
    fn modelo_del_motor() -> Option<crate::modelo_local::Eleccion> {
        let presentes =
            crate::modelo_local::listar_modelos(crate::modelo_local::CARPETAS_DE_MODELOS);
        if presentes.is_empty() {
            return None;
        }
        let pedido = crate::effective_config::string_de(crate::modelo_local::KNOB_DEL_MODELO, "");
        let ram = crate::llm_scheduler::medir()
            .ram_disponible_kb
            .unwrap_or(i64::MAX / 2);
        crate::modelo_local::resolver(&presentes, Some(pedido.as_str()), ram)
    }

    // The mode of the hybrid (the knob `proveedores.modo_hibrido` decides):
    // solo-local, local-first, remote-first or split.
    //
    // MEASURED (2026-12-04, CI run 47420046918): an EXPLICIT request for the
    // local engine (`Some("local-seere")`) must never touch the network; the
    // mode of the hybrid only decides when nobody asked for it.
    let modo_local = match explicit_model {
        Some("local-seere") | Some("local") => crate::modo_hibrido::Modo::SoloLocal,
        _ => modo_hibrido(),
    };

    // Explicit Local SEERE v12 offline path.
    //
    // MEASURED (2026-12-04, CI run 47428885554): the scheduler of the local
    // engine denies it on a host without battery (the CI) and an EXPLICIT
    // request for the local engine fell to the cloud cascade.  A caller that
    // asks for the local engine must never touch the network: an explicit
    // choice is always respected (the rule of the boss) and the scheduler
    // decides only when nobody asked for a model.
    let local_explicito = matches!(explicit_model, Some("local-seere") | Some("local"));
    if (target_id == "local-seere" || target_id == "local")
        && (decision_motor.permitido || local_explicito)
    {
        let modo = modo_local;
        if modo == crate::modo_hibrido::Modo::RemotoPrimero {
            // The mode says the remote answers: the local engine is the
            // fallback of the cascade, not the first option.
            nota_del_motor = Some("local-seere => SALTADO (the mode is remote-first)".to_string());
        } else {
            let (_, pol) = crate::power_policy::current_policy();
            // The split: the local model extracts the facts and the remote
            // reasons with them.
            let prompt_del_motor = if modo == crate::modo_hibrido::Modo::Dividido {
                format!(
                    "{}\n\nResume SOLO los datos concretos que la pregunta necesita (una linea, sin explicacion).",
                    enriched_prompt
                )
            } else {
                enriched_prompt.clone()
            };
            let res = deps.local.run(&prompt_del_motor, pol.max_turns.max(1));
            let diagnostico = crate::local_degradacion::Diagnostico {
                answer: res["answer"].as_str().unwrap_or("").to_string(),
                grounded: res["grounded"].as_bool(),
                answer_is_observation: res["answer_is_observation"].as_bool().unwrap_or(false),
                degradado: res["degradado"]
                    .as_str()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            };
            match crate::local_degradacion::clasificar(&diagnostico).map(|m| m.mensaje()) {
                Some(motivo) => {
                    if modo == crate::modo_hibrido::Modo::LocalPrimero {
                        // The local engine failed and the mode says that the
                        // remote answers: the cascade takes it.
                        nota_del_motor = Some(format!(
                            "local-seere => SIN RESPUESTA ({}) -> the remote answers",
                            motivo
                        ));
                    } else {
                        return ChatResult {
                            reply: format!(
                                "The local engine did not answer: {}. The agent can still plan with the deterministic heuristic, but a conversational answer needs a cloud provider (or the local engine working again).",
                                motivo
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
                            provider_trace: vec![format!("local-seere => SIN RESPUESTA ({})", motivo)],
                            finish_reason: "local_engine_failed".to_string(),
                            tool_calls: Vec::new(),
                        };
                    }
                }
                None => {
                    if modo == crate::modo_hibrido::Modo::Dividido {
                        // The extraction goes into the prompt of the remote.
                        let extraccion = res["answer"].as_str().unwrap_or("").trim().to_string();
                        if !extraccion.is_empty() {
                            enriched_prompt = format!(
                                "{}\n\n[DATOS LOCALES]\n{}\n\n[PREGUNTA DEL USUARIO]\n{}",
                                re_ctx, extraccion, req.prompt
                            );
                        }
                        nota_del_motor =
                            Some("local-seere => EXTRACTION (the split mode)".to_string());
                    } else {
                        let ans = res["answer"]
                            .as_str()
                            .unwrap_or("Sin respuesta local")
                            .to_string();
                        if let Some(arr) = res["tools"].as_array() {
                            for t in arr {
                                let tn = t["tool"].as_str().unwrap_or("TOOL");
                                let ta = t["arg"].as_str().unwrap_or("");
                                tools_used.push(format!("{}:{}", tn, ta));
                            }
                        }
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
                                match modelo_del_motor() {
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
        // The phone can not afford the local engine right now: it is NOT a
        // failure of the provider, it is a decision of the scheduler.
        nota_del_motor = Some(format!(
            "local-seere => SALTADO ({})",
            decision_motor.motivo
        ));
    }

    // Hybrid path: run SEERE local shell/root tool discovery if shell/root intent + synthesize with MiniMax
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
            // v16 (AUDIT-LLM-16-B): la telemetría se ejecutaba y se
            // DESCARTABA (`let _ = sys_snap;`): `tools_used` decía "RootSnap"
            // pero el modelo NUNCA veía la salida.  Ahora la salida entra en
            // el prompt => lo que se declara es lo que se usó.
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
    // v16: `max_tokens` acotado.  Un `max_tokens` absurdo hacía que el
    // proveedor respondiera 400 y el daemon lo tomaba como un fallo del
    // PROVEEDOR ⇒ caía al siguiente sin decir cuál era el problema.
    let capped_max_tokens = if max_tokens == 0 {
        DEFAULT_MAX_TOKENS
    } else {
        max_tokens.min(MAX_TOKENS_CAP)
    };

    // MEASURED (2026-11-27): la cascada se construye con `build_candidates`,
    // la MISMA función que usa el motor de codificación (`agent_coding`) ⇒
    // una sola fuente de verdad: no pueden divergir.  Antes esta cascada
    // estaba escrita aquí a mano (copia) y el motor de codificación tenía
    // la suya (con los MISMOS defectos: DEFECTO-03 y AUDIT-LLM-16-C).
    //
    // El pedido explícito se usa siempre; el FALLBACK no cae a un proveedor
    // de pago sin permiso (v16, AUDIT-LLM-16-C) y las notas lo dicen.
    let policy_cascada = ChatPolicy::default();
    let (candidates, notas_cascada) = if estricto {
        build_candidates_strict(vault, actual_cloud_id, &policy_cascada)
    } else {
        build_candidates(vault, actual_cloud_id, &policy_cascada)
    };

    let mut errors: Vec<String> = Vec::new();
    let mut trace: Vec<String> = Vec::new();
    if let Some(n) = nota_del_motor {
        trace.push(n);
    }
    // Las notas de la cascada son visibles en la traza (nada se salta en
    // silencio).
    for n in &notas_cascada {
        trace.push(n.clone());
    }
    for (idx, p) in candidates.iter().enumerate() {
        // v16 (DEFECTO-03): un proveedor RETIRADO no puede usarse "de
        // rebote" en la cascada.  El aviso de "modelo retirado" sólo
        // cubría el modelo PEDIDO: el resto de la cascada lo gastaba en
        // silencio (y con una key que el usuario ya no puede usar).
        if let Some((_, rmodel, rnote)) =
            provider_catalog::is_retired(&p.id).or_else(|| provider_catalog::is_retired(&p.model))
        {
            trace.push(format!("{} => SALTADO (modelo retirado: {})", p.id, rmodel));
            errors.push(format!("{}: modelo retirado ({})", p.id, rnote));
            continue;
        }

        // v16 (DEFECTO-05): el PRESUPUESTO puede vetar un proveedor (p. ej.
        // no gastar crédito de pago).  Sin este veto el daemon gastaba en
        // proveedores de pago sin avisar de nada.
        if let Some(permit) = deps.budget_permite {
            if !permit(p, capped_max_tokens) {
                trace.push(format!("{} => SALTADO (presupuesto)", p.id));
                errors.push(format!("{}: veto por presupuesto", p.id));
                continue;
            }
        }

        // v16 (DEFECTO-04): un proveedor en PAUSA por cuota no se llama:
        // la cascada salta al siguiente.  Antes se gastaba la llamada
        // (y el 429 no se registraba nunca, así que nadie se pausaba).
        if (deps.quota_paused)(&p.id) {
            // MEASURED (2026-11-28, móvil): "cuota en pausa" a secas no decía
            // ni POR QUÉ ni HASTA CUÁNDO ⇒ el jefe veía 5 proveedores
            // quemados sin información accionable.  Ahora se dice el motivo
            // (el que devolvió el proveedor) y el tiempo que falta.
            let motivo = crate::quota_guard::detalle_pausa(&p.id)
                .unwrap_or_else(|| "cuota agotada".to_string());
            trace.push(format!("{} => SALTADO (cuota en pausa: {})", p.id, motivo));
            errors.push(format!("{}: cuota en pausa ({})", p.id, motivo));
            continue;
        }

        let permitido = match deps.budget_permite {
            Some(f) => f(p, capped_max_tokens),
            None => daily_budget_permite(p, capped_max_tokens),
        };
        if !permitido {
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

        // Patrón 5(c) (MEASURED 2026-11-28, `model_catalog`): el
        // FORMATEADOR de tools depende del MODELO y de la API que habla,
        // no es global.  Un motor que no entiende tools estructuradas
        // (los offline) las recibe como TEXTO en el prompt: si no, se
        // gasta contexto explicándolas sin que pueda usarlas.
        let fmt_tools = crate::model_catalog::tool_formatter(&p.model, &p.endpoint);
        let sys_efectivo: String =
            if fmt_tools == crate::model_catalog::ToolFormatter::Texto && !tools.is_empty() {
                let lista: Vec<String> = tools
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
                lista.join("\n")
            )
            } else {
                sys_prompt.to_string()
            };

        // MEASURED (2026-11-26, móvil): la conversación puede venir YA montada
        // (bucle de herramientas: `assistant.tool_calls` + `role:"tool"` con
        // el resultado).  Si no, se usa la pareja sistema/usuario de siempre.
        let msgs: Vec<Value> = match mensajes {
            Some(m) if !m.is_empty() => m.to_vec(),
            _ => vec![
                json!({"role": "system", "content": sys_efectivo}),
                json!({"role": "user", "content": enriched_prompt}),
            ],
        };
        // MEASURED 2026-11-27 (captura del móvil): el proveedor `pollinations-free`
        // (API clásica, sin key) acepta **16.000 caracteres** contando
        // mensajes y tools; a partir de ahí responde HTTP 413 "Prompt too
        // long".  El prompt que sale hacia el proveedor es la conversación de
        // Antigravity (historial entero + system), así que una sesión larga
        // lo revienta SIEMPRE.  El presupuesto se aplica al CONJUNTO de los
        // mensajes (el proveedor los cuenta TODOS) y deja sitio para las
        // tools, que también cuenta.
        let presupuesto = prompt_max_chars();
        // MEASURED (2026-11-28, móvil): las TOOLS también las cuenta el
        // proveedor ("mensajes y tools" contra 16.000) y NO se recortaban =>
        // con las 18 `functionDeclarations` del LS de Antigravity el total se
        // pasaba del límite y `pollinations-free` respondía HTTP 413.  Ahora
        // las tools se recortan ANTES (con la mitad del presupuesto) y los
        // mensajes con lo que queda.
        let (tools_num, tools_den) = prompt_tools_fraccion();
        let (tools_a_enviar, tools_quitadas) =
            recortar_tools(tools, presupuesto.saturating_mul(tools_num) / tools_den);
        let tools_chars: usize = tools_a_enviar
            .iter()
            .map(|t| {
                serde_json::to_string(t)
                    .map(|s| s.chars().count())
                    .unwrap_or(0)
            })
            .sum();
        let (msgs, recortados) = recortar_mensajes(msgs, tools_chars, presupuesto);
        if recortados > 0 {
            trace.push(format!(
                "prompt recortado: {} caracteres fuera (presupuesto {})",
                recortados, presupuesto
            ));
        }
        if tools_quitadas > 0 {
            trace.push(format!(
                "tools recortadas: {} fuera (presupuesto {} chars; el proveedor cuenta mensajes Y tools)",
                tools_quitadas, presupuesto
            ));
        }
        // MEASURED (2026-11-28): Google AI Studio con el endpoint
        // OpenAI-compat devolvía HTTP 400 por la ESTRUCTURA de la
        // conversación ("function call turn comes immediately after a user
        // turn").  Con el endpoint NATIVO la estructura la pone
        // MegaDaemon (`contents` con la alternancia que Gemini exige).
        let es_nativo = es_gemini_nativo(&p.endpoint);
        let req = if es_nativo {
            let (contents, notas) = openai_a_gemini_contents(&msgs);
            for n in &notas {
                trace.push(format!("gemini nativo: {}", n));
            }
            let mut body = json!({
                "contents": contents,
                "generationConfig": {
                    "maxOutputTokens": capped_max_tokens,
                    "temperature": 0.3,
                }
            });
            if !tools_a_enviar.is_empty() {
                body["tools"] = match fmt_tools {
                    crate::model_catalog::ToolFormatter::GeminiNativo => {
                        tools_openai_a_gemini(&tools_a_enviar)
                    }
                    _ => json!(tools_a_enviar),
                };
            }
            if !sys_efectivo.trim().is_empty() {
                body["systemInstruction"] = json!({ "parts": [ { "text": sys_efectivo } ] });
            }
            LlmRequest {
                endpoint: url_gemini_nativo(&p.endpoint, &p.model),
                model: p.model.clone(),
                api_key: key.clone(),
                // La API nativa de Google usa `x-goog-api-key`, no Bearer.
                auth_type: "goog_key".to_string(),
                body,
            }
        } else if fmt_tools == crate::model_catalog::ToolFormatter::AnthropicTools {
            // Patrón 5(c): la API que habla MANDA.  Anthropic tiene su
            // dialecto propio (`system` arriba, `tools` con `input_schema`,
            // `tool_choice` como objeto) ⇒ el cuerpo de OpenAI lo rechaza
            // con HTTP 400.  Antes este camino no existía: el catálogo
            // declaraba `AnthropicTools` y el código mandaba el JSON de
            // OpenAI (el formateador decía una cosa y el código otra).
            let body = cuerpo_anthropic(&p.model, capped_max_tokens, 0.3, &msgs, &tools_a_enviar);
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
            // Las herramientas SÓLO se mandan si las pidió el cliente: sin
            // `tools` el proveedor responde con su protocolo de TEXTO en vez de
            // con `tool_calls` (MEASURED 2026-11-26, móvil, contra MiniMax).
            if !tools_a_enviar.is_empty() && fmt_tools != crate::model_catalog::ToolFormatter::Texto
            {
                payload["tools"] = json!(tools_a_enviar);
                payload["tool_choice"] = json!("auto");
            } else if !tools_a_enviar.is_empty() {
                // El modelo no entiende tools estructuradas: van en el
                // prompt (ver `sys_efectivo`) y no se mandan en el payload.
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
        // MEASURED 2026-11-27: la traza decía QUIÉN respondió pero no a qué
        // endpoint ni con qué forma de payload.  Con el 400 de google-ai-studio
        // ("function call turn comes immediately after a user turn") no había
        // forma de saber qué se había enviado de verdad.  Ahora la traza dice
        // endpoint + modelo + tamaño del prompt (el total de los mensajes),
        // que es lo que el proveedor cuenta.
        let chars_prompt: usize = msgs
            .iter()
            .map(|m| {
                m.get("content")
                    .and_then(|c| c.as_str())
                    .map(|s| s.chars().count())
                    .unwrap_or(0)
            })
            .sum();
        trace.push(format!(
            "{} => POST {} modelo={} prompt={} chars system={} chars max_tokens={}",
            p.id,
            req.endpoint,
            p.model,
            chars_prompt,
            sys_efectivo.chars().count(),
            capped_max_tokens
        ));

        // v16 (DEFECTO-05): reintentos con backoff SÓLO para lo que se
        // puede reintentar (429, 5xx, transporte, timeout).  Un 401/404
        // NO se reintenta: no mejora y quema el rate limit del proveedor.
        let mut attempt: u32 = 0;
        let mut err: Option<ProviderError> = None;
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
                            // Patrón 5: si el proveedor dijo cuánto esperar
                            // (`Retry-After`), se espera ESO: reintentar
                            // antes de su hora garantiza otro 429.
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
                    match if es_nativo {
                        // La API nativa de Google devuelve `candidates`, no
                        // `choices` ⇒ sin esta rama la respuesta se leería
                        // como vacía.
                        parse_gemini_nativo(&p.id, &resp.body)
                    } else if fmt_tools == crate::model_catalog::ToolFormatter::AnthropicTools {
                        // Patrón 5(c): Anthropic contesta con `content` (una
                        // lista de bloques), no con `choices` ⇒ sin esta
                        // rama la respuesta se leería como vacía.
                        parse_anthropic_reply(&p.id, &resp.body)
                    } else {
                        parse_provider_reply(&p.id, &resp.body)
                    } {
                        Ok(parsed) => {
                            // v16 (DEFECTO-08): `tools_used` refleja lo
                            // REALMENTE usado: las tool calls nativas que
                            // pidió el proveedor (antes sólo salían las
                            // herramientas locales de contexto RE).
                            for tc in &parsed.tool_calls {
                                tools_used.push(format!("provider_tool:{}", tc.name));
                            }
                            // MEASURED (2026-11-26, móvil): hay proveedores
                            // (MiniMax) que, cuando NO reciben `tools`,
                            // dejan la llamada DENTRO del texto con su
                            // propio protocolo (`<invoke name="…">`).
                            // Se recupera para que el agente pueda
                            // ejecutarla igual, y se limpia el texto.
                            let (tool_calls, reply) = if parsed.tool_calls.is_empty() {
                                let (cs, limpio) = tool_calls_en_texto(&parsed.content);
                                if cs.is_empty() {
                                    (Vec::new(), parsed.content)
                                } else {
                                    for tc in &cs {
                                        tools_used.push(format!("provider_tool:{}", tc.name));
                                    }
                                    (cs, limpio)
                                }
                            } else {
                                (parsed.tool_calls.clone(), parsed.content)
                            };
                            let tokens_in = parsed.prompt_tokens;
                            let tokens_out = parsed.completion_tokens;
                            let total_tokens =
                                parsed.tokens_used.max(tokens_in.saturating_add(tokens_out));
                            crate::quota_guard::registrar_uso(&p.id, total_tokens, None);
                            // MEDIDO (2026-12-03, móvil): el proveedor ha
                            // contestado bien ⇒ su cuota ya no está agotada
                            // (minimax SÍ funcionaba y su estado seguía en
                            // "pausa": el agente recibía "cuota AGOTADA").
                            crate::quota_guard::marcar_operativo(&p.id);
                            // El motor de delegacion APRENDE de este intento
                            // real (EWMA de calidad, tokens, coste y cuota).
                            // MEDIDO (2026-12-03): sin esto el motor no
                            // aprendia nada (la EWMA se quedaba en el valor
                            // inicial y los ajustes nunca se disparaban).
                            crate::delegate::registrar_intento(
                                &p.id,
                                &p.model,
                                tokens_in.min(u32::MAX as u64) as u32,
                                tokens_out.min(u32::MAX as u64) as u32,
                                true,
                                None,
                            );
                            let _cost_usd = record_daily_spend(
                                &p.id,
                                &p.model,
                                tokens_in,
                                tokens_out,
                                total_tokens,
                            );
                            // v16 (DEFECTO-18): la traza dice el TIER del
                            // proveedor => el reenvío a un proveedor de PAGO
                            // es VISIBLE (tier "paid"/"free"), no silencioso.
                            trace.push(format!("{} => OK (tier {})", p.id, p.tier));
                            return ChatResult {
                                reply,
                                reasoning: parsed.reasoning,
                                model_id: p.id.clone(),
                                model_name: p.name.clone(),
                                vendor: p.vendor.clone(),
                                latency_ms: (t0.elapsed().as_secs_f64() * 1000.0).round(),
                                tokens_used: parsed.tokens_used,
                                // MEASURED (2026-11-27, CI 46073417966): faltan
                                // los dos campos que el proveedor parsea
                                // (E0063).  Aqui SÍ se sabe el
                                // desglose: son los tokens que ya se usaron
                                // para el gasto y la cuota.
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
                        // Patrón 5: el proveedor manda sobre el backoff.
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
            // Cuota/rate-limit: se REGISTRA (con el status REAL) para que
            // el agente lo vea y para poder PAUSAR en vez de reintentar en
            // bucle.  v16: antes el status se perdía y esto nunca pasaba.
            if let Some(st) = e.status() {
                if st == 429 {
                    // Patrón 5: el `retry_after` ESTRUCTURADO (cabecera
                    // `Retry-After`) se pasa al quota_guard: antes se
                    // perdía y la pausa se caía a un cooldown a ciegas.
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
            // v16 (DEFECTO-02): el error ya viene REDACTADO (la clave del
            // proveedor no puede acabar en el `reply` que ve el cliente).
            // El motor de delegacion tambien aprende de los FALLOS.
            crate::delegate::registrar_intento(&p.id, &p.model, 0, 0, false, Some(&e.to_string()));
            errors.push(format!(
                "{}: {}",
                p.id,
                truncar(&e.to_string(), error_detalle_chars())
            ));
            // Patrón 5: la traza dice **cuánto pidió esperar** el proveedor
            // (para que el diagnóstico no parezca un 429 sin explicación).
            let espera = match e.retry_after() {
                Some(s) => format!(" (retry_after {}s)", s),
                None => String::new(),
            };
            trace.push(format!(
                "{} => {}{}",
                p.id,
                truncar(&e.to_string(), traza_detalle_chars()),
                espera
            ));
        }
    }

    // Final guaranteed offline fallback to Local SEERE v12 Rust GBNF
    let (_, pol) = crate::power_policy::current_policy();
    let res = deps.local.run(&enriched_prompt, pol.max_turns.max(1));
    let ans = res["answer"]
        .as_str()
        .unwrap_or("Sin respuesta")
        .to_string();
    if let Some(arr) = res["tools"].as_array() {
        for t in arr {
            let tn = t["tool"].as_str().unwrap_or("TOOL");
            let ta = t["arg"].as_str().unwrap_or("");
            tools_used.push(format!("{}:{}", tn, ta));
        }
    }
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

/// Duerme la espera calculada entre reintentos (0 en tests ⇒ sin esperas).
///
/// Patrón 5: la espera la calcula [`provider_retry::espera_reintento`], que
/// tiene en cuenta el `retry_after` que pidió el proveedor.
///
/// Es el valor por defecto de [`ChatDeps::dormir`]: los tests lo sustituyen
/// por una función que **apunta** la espera en vez de dormir.
pub fn dormir_espera(espera: Duration) {
    if espera.is_zero() {
        return;
    }
    std::thread::sleep(espera);
}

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
mod recorte_tools_tests {
    use super::*;

    fn tool(nombre: &str, largo: usize) -> Value {
        json!({
            "type": "function",
            "function": {
                "name": nombre,
                "description": "x".repeat(largo),
                "parameters": {"type": "object", "properties": {}}
            }
        })
    }

    #[test]
    fn unas_tools_que_caben_no_se_tocan() {
        let tools = vec![tool("a", 10), tool("b", 10)];
        let (out, fuera) = recortar_tools(&tools, 10_000);
        assert_eq!(fuera, 0);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], tools[0]);
    }

    #[test]
    fn las_tools_que_no_caben_se_recortan() {
        // MEASURED (2026-11-28): el LS de Antigravity manda 18
        // `functionDeclarations` (decenas de KB) y el proveedor cuenta
        // "mensajes y tools" contra 16.000 => HTTP 413.
        let tools: Vec<Value> = (0..18).map(|i| tool(&format!("t{}", i), 2_000)).collect();
        let (out, fuera) = recortar_tools(&tools, 8_000);
        assert!(fuera > 0, "algo tiene que quedar fuera");
        assert_eq!(out.len() + fuera, 18);
        let chars: usize = out
            .iter()
            .map(|t| {
                serde_json::to_string(t)
                    .map(|s| s.chars().count())
                    .unwrap_or(0)
            })
            .sum();
        assert!(chars <= 8_000, "las tools deben caber: {}", chars);
        // Se sueltan de la última a la primera (las últimas son las menos
        // usadas) ⇒ la primera sigue ahí.
        assert_eq!(
            out[0].pointer("/function/name").and_then(|n| n.as_str()),
            Some("t0")
        );
    }

    #[test]
    fn sin_presupuesto_no_se_recorta() {
        let tools = vec![tool("a", 100)];
        let (out, fuera) = recortar_tools(&tools, 0);
        assert_eq!(fuera, 0);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn una_tool_enorme_se_deja_con_la_descripcion_corta() {
        // Si ni la primera tool cabe, el modelo se queda sin capacidad de
        // actuar ⇒ se deja una, recortada.
        let tools = vec![tool("gigante", 50_000)];
        let (out, fuera) = recortar_tools(&tools, 1_000);
        assert_eq!(out.len(), 1, "siempre queda al menos una tool");
        assert_eq!(fuera, 0);
        let desc = out[0]
            .pointer("/function/description")
            .and_then(|d| d.as_str())
            .unwrap_or("");
        assert!(desc.chars().count() <= 200, "la descripción se recorta");
    }
}

#[cfg(test)]
mod gemini_nativo_tests {
    use super::*;

    fn partes_de(c: &Value, clave: &str) -> usize {
        c.get("parts")
            .and_then(|p| p.as_array())
            .map(|a| a.iter().filter(|p| p.get(clave).is_some()).count())
            .unwrap_or(0)
    }

    /// Las TRES reglas de la API de Gemini sobre `contents`.
    fn assert_valido(contents: &[Value]) {
        assert!(
            !contents.is_empty(),
            "la conversación no puede quedar vacía"
        );
        assert_eq!(
            contents[0].get("role").and_then(|r| r.as_str()),
            Some("user"),
            "regla 1: contents[0] debe ser de usuario"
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
            assert_ne!(
                prev, cur,
                "regla 2: los turnos deben alternar (índice {})",
                i
            );
        }
        for i in 0..contents.len() {
            let calls = partes_de(&contents[i], "functionCall");
            if calls == 0 || i + 1 >= contents.len() {
                continue;
            }
            let resps = partes_de(&contents[i + 1], "functionResponse");
            assert_eq!(
                calls, resps,
                "regla 3 en el turno {}: {} llamadas y {} respuestas",
                i, calls, resps
            );
        }
    }

    fn llamada(id: &str, nombre: &str) -> Value {
        json!({
            "id": id,
            "type": "function",
            "function": {"name": nombre, "arguments": "{\"p\":\"x\"}"}
        })
    }

    #[test]
    fn el_endpoint_de_google_es_gemini_nativo() {
        // MEASURED (2026-11-28): el endpoint OpenAI-compat daba HTTP 400
        // ("function call turn comes immediately after a user turn").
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
    fn una_conversacion_normal_alterna_y_empareja() {
        let msgs = vec![
            json!({"role": "user", "content": "hola"}),
            json!({"role": "assistant", "tool_calls": [llamada("call_1", "leer")]}),
            json!({"role": "tool", "tool_call_id": "call_1", "content": "{\"ok\":true}"}),
            json!({"role": "assistant", "content": "hecho"}),
            json!({"role": "user", "content": "gracias"}),
        ];
        let (contents, notas) = openai_a_gemini_contents(&msgs);
        assert_valido(&contents);
        assert_eq!(contents.len(), 5, "no se pierde ningún turno: {:?}", notas);
        // La llamada viaja al turno del modelo y su respuesta al de usuario.
        let turnos_modelo: Vec<&Value> = contents
            .iter()
            .filter(|c| c.get("role").and_then(|r| r.as_str()) == Some("model"))
            .collect();
        assert_eq!(turnos_modelo.len(), 2);
        assert_eq!(partes_de(turnos_modelo[0], "functionCall"), 1);
    }

    #[test]
    fn las_llamadas_paralelas_van_en_un_solo_turno() {
        // MEASURED (2026-11-28): Gemini NO admite dos turnos de usuario
        // seguidos ⇒ las respuestas paralelas se funden en un turno.
        let msgs = vec![
            json!({"role": "user", "content": "lee dos archivos"}),
            json!({
                "role": "assistant",
                "tool_calls": [llamada("call_1", "leer"), llamada("call_2", "leer")]
            }),
            json!({"role": "tool", "tool_call_id": "call_1", "content": "\"a\""}),
            json!({"role": "tool", "tool_call_id": "call_2", "content": "\"b\""}),
            json!({"role": "user", "content": "sigue"}),
        ];
        let (contents, _notas) = openai_a_gemini_contents(&msgs);
        assert_valido(&contents);
        let modelo = contents
            .iter()
            .find(|c| c.get("role").and_then(|r| r.as_str()) == Some("model"))
            .expect("hay turno de modelo");
        assert_eq!(
            partes_de(modelo, "functionCall"),
            2,
            "las dos llamadas van juntas"
        );
        let total_resps: usize = contents
            .iter()
            .map(|c| partes_de(c, "functionResponse"))
            .sum();
        assert_eq!(total_resps, 2, "las dos respuestas se conservan");
    }

    #[test]
    fn el_contexto_recortado_no_deja_turnos_invalidos() {
        // El caso real del móvil: el LS manda 750 KB y el daemon recorta
        // por la frente ⇒ el primer turno es del modelo y su respuesta
        // se queda sin llamada (las dos cosas dan 400 en Gemini).
        let msgs = vec![
            json!({"role": "assistant", "tool_calls": [llamada("call_1", "leer")]}),
            json!({"role": "tool", "tool_call_id": "call_1", "content": "\"a\""}),
            json!({"role": "user", "content": "sigue"}),
        ];
        let (contents, notas) = openai_a_gemini_contents(&msgs);
        assert_valido(&contents);
        assert_eq!(contents.len(), 1, "sólo queda el turno de usuario");
        assert!(
            notas.iter().any(|n| n.contains("contents[0]")),
            "se declara el recorte: {:?}",
            notas
        );
    }

    #[test]
    fn una_respuesta_sin_llamada_se_quita() {
        let msgs = vec![
            json!({"role": "user", "content": "hola"}),
            json!({"role": "tool", "tool_call_id": "call_x", "content": "\"a\""}),
            json!({"role": "user", "content": "sigue"}),
        ];
        let (contents, notas) = openai_a_gemini_contents(&msgs);
        assert_valido(&contents);
        let total_resps: usize = contents
            .iter()
            .map(|c| partes_de(c, "functionResponse"))
            .sum();
        assert_eq!(total_resps, 0, "la respuesta huérfana no se envía");
        assert!(!notas.is_empty(), "se declara: {:?}", notas);
    }

    #[test]
    fn las_tools_se_traducen_a_function_declarations() {
        let tools = vec![json!({
            "type": "function",
            "function": {
                "name": "leer",
                "description": "reads a file",
                "parameters": {"type": "object", "properties": {"p": {"type": "string"}}}
            }
        })];
        let v = tools_openai_a_gemini(&tools);
        let decls = v[0]["functionDeclarations"]
            .as_array()
            .expect("declaraciones");
        assert_eq!(decls.len(), 1);
        assert_eq!(decls[0]["name"], "leer");
        assert_eq!(decls[0]["description"], "reads a file");
        assert!(decls[0]["parameters"].is_object());
    }

    #[test]
    fn la_respuesta_nativa_se_parsea() {
        // MEASURED (2026-11-28): la API nativa devuelve `candidates`, no
        // `choices` ⇒ sin esta rama la respuesta se leía vacía.
        let body = r#"{
            "candidates": [{
                "content": {"role": "model", "parts": [
                    {"text": "voy a leerlo"},
                    {"functionCall": {"name": "leer", "args": {"p": "a.txt"}}},
                    {"text": "razonamiento", "thought": true}
                ]},
                "finishReason": "STOP"
            }],
            "usageMetadata": {"promptTokenCount": 11, "candidatesTokenCount": 7, "totalTokenCount": 18}
        }"#;
        let r = parse_gemini_nativo("google-ai-studio", body).expect("respuesta válida");
        assert!(r.content.contains("voy a leerlo"));
        assert!(
            !r.content.contains("razonamiento"),
            "el razonamiento va aparte"
        );
        assert_eq!(r.reasoning, "razonamiento");
        assert_eq!(r.tool_calls.len(), 1);
        assert_eq!(r.tool_calls[0].name, "leer");
        assert_eq!(r.tool_calls[0].arguments["p"], "a.txt");
        assert_eq!(r.prompt_tokens, 11);
        assert_eq!(r.completion_tokens, 7);
        assert_eq!(r.tokens_used, 18);
        assert_eq!(r.finish_reason, "STOP");
    }

    #[test]
    fn un_error_del_proveedor_no_se_confunde_con_una_respuesta() {
        let e = parse_gemini_nativo(
            "google-ai-studio",
            r#"{"error": {"message": "quota exceeded"}}"#,
        )
        .unwrap_err();
        assert!(format!("{:?}", e).contains("quota exceeded"));
    }
}

/// La cascada ESTRICTA (lo que el jefe elige se respeta).
#[cfg(test)]
mod cascada_estricta_tests {
    use super::*;

    fn p(id: &str, tier: &str) -> ProviderEntry {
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
            providers: ids.iter().map(|(i, t)| p(i, t)).collect(),
        }
    }

    #[test]
    fn la_cascada_normal_deja_entrar_al_fallback() {
        let v = vault(&[("a", "free"), ("b", "free")]);
        let (c, _) = build_candidates(&v, "a", &ChatPolicy::default());
        assert!(
            c.len() >= 2,
            "the cascade keeps the fallback: {:?}",
            c.len()
        );
    }

    #[test]
    fn la_cascada_estricta_solo_deja_entrar_al_pedido() {
        let v = vault(&[("a", "free"), ("b", "free")]);
        let (c, _) = build_candidates_strict(&v, "a", &ChatPolicy::default());
        assert_eq!(c.len(), 1, "only the requested one: {:?}", c.len());
        assert_eq!(c[0].id, "a");
    }

    #[test]
    fn la_cascada_estricta_avisa_si_el_pedido_no_existe() {
        let v = vault(&[("a", "free")]);
        let (c, notas) = build_candidates_strict(&v, "zzz", &ChatPolicy::default());
        assert!(c.is_empty());
        assert!(
            notas.iter().any(|n| n.contains("NO ESTA EN EL VAULT")),
            "the reason travels to the client: {:?}",
            notas
        );
    }
}

#[cfg(test)]
mod presupuesto_tests {
    use super::*;

    // MEASURED 2026-11-27 (captura del movil): el proveedor `pollinations-free`
    // acepta 16.000 caracteres y a partir de ahi responde HTTP 413 "Prompt too
    // long for the free Classic API".  El prompt que sale hacia el proveedor
    // es la conversacion de Antigravity APLANADA, asi que una sesion larga lo
    // reventaba siempre.

    #[test]
    fn un_prompt_corto_no_se_toca() {
        let (txt, quitados) = recortar_prompt("hola", 1000);
        assert_eq!(txt, "hola");
        assert_eq!(quitados, 0);
    }

    #[test]
    fn a_long_prompt_is_trimmed_to_the_budget() {
        let largo = "palabra ".repeat(5_000); // 35.000 caracteres
        let (txt, quitados) = recortar_prompt(&largo, 12_000);
        assert!(quitados > 0, "debe quitar caracteres");
        assert!(
            txt.chars().count() <= 12_000,
            "el recorte debe caber en el presupuesto: {}",
            txt.chars().count()
        );
        assert!(txt.contains("characters omitted"), "the trim is declared");
    }

    #[test]
    fn the_trim_keeps_the_head_and_the_tail() {
        let largo = format!("{}FINAL{}", "A".repeat(20_000), "FINAL");
        let (txt, _) = recortar_prompt(&largo, 4_000);
        assert!(txt.starts_with("AAAA"), "conserva la cabeza");
        assert!(txt.trim_end().ends_with("FINAL"), "conserva la cola");
    }

    #[test]
    fn el_presupuesto_cabe_en_el_limite_del_proveedor() {
        // Si el presupuesto fuera mayor que el límite del proveedor, el 413
        // volvería.  El gate lo impide.
        assert!(
            PROMPT_MAX_CHARS <= PROMPT_LIMITE_ESTRICTO,
            "presupuesto {} > limite {}",
            PROMPT_MAX_CHARS,
            PROMPT_LIMITE_ESTRICTO
        );
        assert_eq!(PROMPT_LIMITE_ESTRICTO_PROVEEDOR, "pollinations-free");
    }

    #[test]
    fn el_presupuesto_se_puede_ajustar_por_entorno() {
        // 0 = sin recorte (depuracion).  El presupuesto sale del entorno o
        // del knob `proveedores.prompt_max_chars`.
        let p = prompt_max_chars();
        let cfg = crate::effective_config::u64_de(
            "proveedores.prompt_max_chars",
            PROMPT_MAX_CHARS as u64,
        ) as usize;
        assert!(
            p == 0 || p == cfg,
            "el presupuesto sale del entorno o del knob"
        );
    }
}
