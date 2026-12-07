//! Puente de la flota contra la **IDE agéntica Antigravity** (`com.agy`) del móvil.
//!
// ! WHAT IS THIS MODULE
//! ------------------
// ! Antigravity (the Google IDE/agent installed on the user's phone)
//! levanta su *language server* en `127.0.0.1:45157` (**HTTPS con
// ! self-signed certificate**).  That language server speaks **Connect RPC**
// ! (protobuf over JSON) with a single service:
//!
//! ```text
//! POST https://127.0.0.1:45157/exa.language_server_pb.LanguageServerService/<Metodo>
//! Content-Type: application/json
//! Connect-Protocol-Version: 1
//! x-codeium-csrf-token: <csrfToken del __APP_CONFIG__ del SPA>
//! ```
//!
//! El token sale de `GET /` (la SPA sirve `window.__APP_CONFIG__ = {...}`) y
// ! **it is never** written in the repo, in the log or in the chat: it is only
//! publica su `sha16` (identificador, no reversible).
//!
// ! ACTUAL MEASUREMENTS (user's Samsung S21 Ultra, 2026-11-22 14:0x)
//! -----------------------------------------------------------
// ! **Authentication (measured, not inferred)**: the language server **does not** request
// ! Google OAuth for your local API. Requests **a single CSRF token** that the
//! propio SPA publica en `window.__APP_CONFIG__.csrfToken`, y lo exige en la
//! cabecera **`x-codeium-csrf-token`** (nombre EXACTO: `X-CSRF-Token` o
//! `Authorization` **no** valen).
//!
// ! | petition | measured result |
//! |---|---|
//! | sin cabecera | **401** `{"code":"unauthenticated","message":"unauthenticated: missing CSRF token"}` |
//! | `x-codeium-csrf-token: <csrf del SPA>` | **200** + JSON del método |
//!
//! La sesión de Google **sí** existe y es otra cosa: `GetAuthStatus` → **200**
//! `{"authResult":{"hasValidAuth":true,…}}`, y el token OAuth vive en
//! `/data/user/0/com.agy/files/.gemini/jetski-standalone-oauth-token`
//! (1740 B, sha16 `1028cbc50fe6b8db`). Ese token **no** es lo que abre la API
// ! local language server.
//!
//! * `GetStatus` → **200** `{}`; `GetCapabilities` → **200**
//!   `{"supportsHookResultProtoBytes":true}`.
//! * `GetAvailableModels {}` → **200** con **36 modelos** reales (Claude Opus
// !   5.5, Claude Sonnet 5.5, Gemini 3.x/4.x, GPT-OSS 120B…) and its
//!   `defaultAgentModelId=gemini-4-neon-high`.
//! * `GetCascadeModelConfigData {}` → **200** con `clientModelConfigs`.
//! * `GetUserSettings {}` → **501** `unimplemented` (no existe en este build).
//! * `SetUserSettings {}` → **501** `unimplemented` (no se puede escribir el
// !   catalog by RPC).
//! * `SearchConversations {"query":"README","limit":3}` → **200** con
//!   `{"results":[{"cascadeId":…,"title":…,"workspaceName":…,"snippet":…}]}`.
//! * `GetAllCascadeTrajectories {"exclude_subtrajectories":true}` → **200**
//!   con `{"trajectorySummaries":{"<cascadeId>":{…}}}`.
//! * `GetCascadeTrajectory {"cascadeId":…}` → **200** con la trayectoria y
//!   sus `steps`.
//! * `GetMcpServerStates {}` → **200** con `{"states":[{"spec":{…},"status":…}]}`.
//! * `StartCascade {"source":"CORTEX_TRAJECTORY_SOURCE_CASCADE_CLIENT"}` →
//!   **200** `{"cascadeId":"…"}`.
//! * `SendUserCascadeMessage {"cascadeId":…,"items":[{"text":…}]}` → **200** `{}`.
//! * `GetConversationMetadata {}` → **400**
//!   `invalid_argument: conversation_id is required` (error Connect real).
//!
//! **Traducción de ids**: el catálogo trae el id real (`gemini-4-hydrogen-medium`)
//! y, dentro, el `model` ofuscado (`MODEL_PLACEHOLDER_M526`). El estado del
//! móvil guarda el **ofuscado** (`last_selected_agent_model`), así que este
// ! module solves both senses with the live catalog (see
//! [`model_catalog_from`]).
//!
// ! RULES
//! ------
//! * **Ningún secreto sale del módulo**: el CSRF sólo se expone como `sha16`.
//! * Todo el parseo es **puro y testeable**: las funciones `*_from_*` reciben
//!   el texto y no tocan la red; la red vive sólo en [`AntigravityBridge`].
// ! * Always limited times (no infinite waits) and errors that
// !   They say **exactly** what happened.

use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;
use std::time::Duration;

// / Default port of the Antigravity language server (MEASURED 2026-11-21).
pub const DEFAULT_PORT: u16 = 45157;
// / Default host: the language server only listens in loopback.
pub const DEFAULT_HOST: &str = "127.0.0.1";
/// Servicio Connect RPC con **331 métodos** (descubierto en `main.js`).
pub const SERVICE: &str = "exa.language_server_pb.LanguageServerService";
// / CSRF token header (accepted by the Antigravity language server).
pub const CSRF_HEADER: &str = "x-codeium-csrf-token";
// / Connect protocol version.
pub const CONNECT_VERSION: &str = "1";
/// Ruta del SPA que lleva el `__APP_CONFIG__` con el CSRF.
pub const SPA_PATH: &str = "/";
/// `source` de `StartCascade` para una cascada launched por el cliente.
pub const SOURCE_CASCADE_CLIENT: &str = "CORTEX_TRAJECTORY_SOURCE_CASCADE_CLIENT";
/// `trajectory_type` de `StartCascade` para una conversación de usuario.
pub const TRAJECTORY_USER_MAINLINE: &str = "CORTEX_TRAJECTORY_TYPE_USER_MAINLINE";
// / Default model if the device does not say anything (BYOM of Antigravity).
pub const DEFAULT_MODEL: &str = "MODEL_PLACEHOLDER_M319";
// / Antigravity status (from there the selected model is taken).
pub const AGY_STATE: &str =
    "/data/user/0/com.agy/files/.gemini/antigravity-app/antigravity_state.pbtxt";
// / Directory with the MCP tool definitions that Antigravity exposes.
pub const AGY_MCP_DIR: &str = "/data/user/0/com.agy/files/.gemini/antigravity-app/mcp";
// / Antigravity daemon task queue.
pub const AGY_TASKS: &str = "/data/user/0/com.agy/files/.gemini/antigravity-app/daemon/tasks.json";
// / Default timeout of an RPC call (seconds).
pub const DEFAULT_TIMEOUT_SECS: u64 = 25;

// / The port of the language server of Antigravity.
///
// / MEASURED (2026-12-04): the port, the host and the timeout of the
// / bridge were constants; now the configuration decides them.
pub fn puerto() -> u16 {
    crate::effective_config::u64_de("protocolos.agy_puerto", DEFAULT_PORT as u64).min(65535) as u16
}

// / The host of the language server (it only listens on loopback).
pub fn host() -> String {
    crate::effective_config::string_de("protocolos.agy_host", DEFAULT_HOST)
}

// / The timeout of one RPC call (seconds).
pub fn timeout_s() -> u64 {
    crate::effective_config::u64_de("protocolos.agy_timeout_s", DEFAULT_TIMEOUT_SECS)
}

// / The timeout of the connect of the agent (seconds).
pub fn connect_s() -> u64 {
    crate::effective_config::u64_de("protocolos.agy_connect_s", 5)
}

// / The Connect RPC service of the language server.
pub fn servicio() -> String {
    crate::effective_config::string_de("protocolos.agy_servicio", SERVICE)
}

// / The header that carries the CSRF token.
pub fn csrf_header() -> String {
    crate::effective_config::string_de("protocolos.agy_csrf_header", CSRF_HEADER)
}

// / The version of the Connect protocol.
pub fn connect_version() -> String {
    crate::effective_config::string_de("protocolos.agy_connect_version", CONNECT_VERSION)
}

// / The route of the SPA that carries the CSRF.
pub fn spa_path() -> String {
    crate::effective_config::string_de("protocolos.agy_spa_path", SPA_PATH)
}

// / The model used when the device does not say which one it wants.
pub fn modelo() -> String {
    crate::effective_config::string_de("protocolos.agy_modelo", DEFAULT_MODEL)
}

// / The characters of the message kept when a call fails.
pub fn error_chars() -> usize {
    crate::effective_config::u64_de("protocolos.agy_error_chars", 200) as usize
}

// / The characters of the body kept when the answer is not a JSON.
pub fn cuerpo_chars() -> usize {
    crate::effective_config::u64_de("protocolos.agy_cuerpo_chars", 400) as usize
}

// / The source of a cascade launched by the client.
pub fn source_cascade() -> String {
    crate::effective_config::string_de("protocolos.agy_source_cascade", SOURCE_CASCADE_CLIENT)
}

// / The trajectory type of a conversation of the user.
pub fn trajectory_mainline() -> String {
    crate::effective_config::string_de(
        "protocolos.agy_trajectory_mainline",
        TRAJECTORY_USER_MAINLINE,
    )
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

// / Bridge bug: always says **what** happened and **where**.
#[derive(Debug, Clone, PartialEq)]
pub enum BridgeError {
    // /The server responded with an HTTP code != 200.
    Http {
        status: u16,
        code: String,
        message: String,
    },
    // / Transport failure (timeout, TLS, connection refused).
    Transport(String),
    /// El SPA no trajo `__APP_CONFIG__.csrfToken`.
    NoCsrfToken,
    // /The body is not valid JSON.
    BadJson(String),
    // / The method exists but the response does not bring what was expected.
    Unexpected(String),
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BridgeError::Http {
                status,
                code,
                message,
            } => write!(f, "HTTP {status} [{code}]: {message}"),
            BridgeError::Transport(e) => write!(f, "transporte: {e}"),
            BridgeError::NoCsrfToken => write!(
                f,
                "el SPA no trae __APP_CONFIG__.csrfToken (¿el language server no está arrancado?)"
            ),
            BridgeError::BadJson(e) => write!(f, "JSON inválido: {e}"),
            BridgeError::Unexpected(e) => write!(f, "respuesta inesperada: {e}"),
        }
    }
}

impl std::error::Error for BridgeError {}

// / Bridge result.
pub type BridgeResult<T> = Result<T, BridgeError>;

// ---------------------------------------------------------------------------
// Configuración
// ---------------------------------------------------------------------------

// / Bridge configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeConfig {
    pub host: String,
    pub port: u16,
    // / Global timeout of each call.
    pub timeout_secs: u64,
    /// Modelo con el que se lanza el agente (`None` ⇒ [`DEFAULT_MODEL`]).
    pub model: Option<String>,
    // / Workspace prefix that is passed to the agent when enqueuing (optional).
    pub workspace_uris: Vec<String>,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            host: host(),
            port: puerto(),
            timeout_secs: timeout_s(),
            model: None,
            workspace_uris: Vec::new(),
        }
    }
}

impl BridgeConfig {
    // / HTTPS base of the language server.
    pub fn base(&self) -> String {
        format!("https://{}:{}", self.host, self.port)
    }
}

// ---------------------------------------------------------------------------
// Pure parsing (testable without network)
// ---------------------------------------------------------------------------

/// Saca el objeto `__APP_CONFIG__` del HTML del SPA.
///
// / Returns the JSON of the object, not the entire text: so the caller can
/// pedir lo que quiera (p. ej. `csrfToken`) sin que el token se cuele en
// /logs by accident.
pub fn app_config_from_html(html: &str) -> Option<Value> {
    let start = html.find("__APP_CONFIG__")?;
    let obj_start = html[start..].find('{')? + start;
    // Scanning keys respecting quotes and escapes.
    let bytes: Vec<char> = html[obj_start..].chars().collect();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut end = None;
    for (i, c) in bytes.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if *c == '\\' {
                esc = true;
            } else if *c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(obj_start + i + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let end = end?;
    serde_json::from_str(&html[obj_start..end]).ok()
}

/// El token CSRF del SPA (`__APP_CONFIG__.csrfToken`).
pub fn csrf_from_html(html: &str) -> Option<String> {
    app_config_from_html(html)?
        .get("csrfToken")?
        .as_str()
        .map(|s| s.to_string())
}

/// Interpreta un error Connect (`{"code":…,"message":…}`).
pub fn parse_connect_error(body: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(body).ok()?;
    let code = v.get("code")?.as_str()?.to_string();
    let msg = v
        .get("message")
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    Some((code, msg))
}

/// Saca `last_selected_agent_model` del `antigravity_state.pbtxt`.
///
// / The state is a proto-text; The key that interests you is a loose line.
pub fn model_from_state(text: &str) -> Option<String> {
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("last_selected_agent_model:") {
            let v = rest.trim().trim_matches('"').to_string();
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

// / An MCP tool that Antigravity has exposed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct McpToolInfo {
    // / Name of the MCP server to which it belongs (folder).
    pub server: String,
    // / Name of the tool.
    pub name: String,
    // / Short description (the first line).
    pub description: String,
    /// Nº de parámetros declarados.
    pub params: usize,
}

/// Parsea una definición de tool MCP (`{"name","description","parameters"}`).
pub fn parse_tool_definition(server: &str, body: &str) -> Option<McpToolInfo> {
    let v: Value = serde_json::from_str(body).ok()?;
    let name = v.get("name")?.as_str()?.to_string();
    let description = v
        .get("description")
        .and_then(|d| d.as_str())
        .unwrap_or("")
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    let params = v
        .get("parameters")
        .and_then(|p| p.get("properties"))
        .and_then(|p| p.as_object())
        .map(|m| m.len())
        .unwrap_or(0);
    Some(McpToolInfo {
        server: server.to_string(),
        name,
        description,
        params,
    })
}

// / Read the catalog of MCP tools that Antigravity exposes from the disk.
///
/// Cada subdirectorio es un servidor MCP y cada `*.json` una tool.
pub fn tool_catalog_from_dir(dir: &Path) -> Vec<McpToolInfo> {
    let mut out = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return out,
    };
    for srv in entries.flatten() {
        if !srv.path().is_dir() {
            continue;
        }
        let server = srv.file_name().to_string_lossy().to_string();
        let files = match fs::read_dir(srv.path()) {
            Ok(f) => f,
            Err(_) => continue,
        };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(body) = fs::read_to_string(&p) {
                if let Some(mut t) = parse_tool_definition(&server, &body) {
                    if t.name.is_empty() {
                        t.name = p
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                    }
                    out.push(t);
                }
            }
        }
    }
    out.sort_by(|a, b| (&a.server, &a.name).cmp(&(&b.server, &b.name)));
    out
}

/// Resumen de una conversación (una entrada de `GetAllCascadeTrajectories`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ConversationSummary {
    pub cascade_id: String,
    pub title: String,
    pub trajectory_id: String,
    pub status: String,
    pub step_count: u64,
    pub last_modified: String,
    pub workspaces: Vec<String>,
}

/// Convierte la respuesta de `GetAllCascadeTrajectories` en resúmenes.
///
/// La respuesta real es un **mapa** `cascadeId → resumen`; se acepta
// / also a list in case the server changes its shape.
pub fn conversation_summaries_from(v: &Value) -> Vec<ConversationSummary> {
    let mut out = Vec::new();
    // UNION (2026-11-23) of two arrangements:
    //
    // (a) BUG MEASURED (CI `antigravity_bridge_smoke`): la cadena era
    //     `.get("trajectorySummaries").unwrap_or(v).get("trajectorySummaries").unwrap_or(v)`
    //     =>, cuando la respuesta SÍ trae "trajectorySummaries", el segundo
    //     `.get()` (sobre el mapa INTERIOR) devolvia None y el `.unwrap_or(v)`
    //     caia al objeto **EXTERIOR** => se iteraba una clave que se llama
    // "trajectorySummaries" as if it were a cascade_id:
    //         assertion `left == right` failed
    //           left: "trajectorySummaries"
    // right: "9dfa200c-b4cf-408f-9f67-d9bee2bd61a4"
    //
    // (b) MEASURED (peer `cc584b2`): el servidor también envuelve la
    //     respuesta en `{"response":{…}}` => hay que DESEMPAQUETAR
    //     `response` ANTES de mirar `trajectorySummaries`, porque si no
    // the map (or the "response" key) was taken for a conversation
    // whole.
    //
    // Now the keys are chosen IN ORDER and the value inside is dropped:
    //   1) doble envuelto  {"trajectorySummaries":{"trajectorySummaries":{…}}}
    //   2) forma real      {"trajectorySummaries":{…}}        (medido 2026-11-22)
    //   3) mapa suelto     {…}
    //   4) con `response`  {"response":{"trajectorySummaries":{…}}}
    // VERIFIED with a standalone program (rustc, free of charge): all 5
    // shapes (real, double, loose, empty and wrapped) choose the correct map.
    let resp = v.get("response").unwrap_or(v);
    let src = resp
        .get("trajectorySummaries")
        .and_then(|inner| inner.get("trajectorySummaries"))
        .or_else(|| resp.get("trajectorySummaries"))
        .unwrap_or(resp);
    match src {
        Value::Object(map) => {
            for (cid, s) in map {
                out.push(summary_from(cid, s));
            }
        }
        Value::Array(arr) => {
            for s in arr {
                let cid = s
                    .get("cascadeId")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                out.push(summary_from(&cid, s));
            }
        }
        _ => {}
    }
    out.sort_by(|a, b| b.last_modified.cmp(&a.last_modified));
    out
}

fn summary_from(cid: &str, s: &Value) -> ConversationSummary {
    let workspaces = s
        .get("workspaces")
        .and_then(|w| w.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|w| {
                    w.get("workspaceFolderAbsoluteUri")
                        .and_then(|u| u.as_str())
                        .map(|u| u.to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    ConversationSummary {
        cascade_id: cid.to_string(),
        title: s
            .get("summary")
            .or_else(|| s.get("title"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        trajectory_id: s
            .get("trajectoryId")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        status: s
            .get("status")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        step_count: s.get("stepCount").and_then(|x| x.as_u64()).unwrap_or(0),
        last_modified: s
            .get("lastModifiedTime")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        workspaces,
    }
}

/// Un modelo del catálogo **real** de Antigravity (`GetAvailableModels`).
///
/// El servidor manda dos identificadores: la **clave** del mapa `models`
/// (el id real, `gemini-4-hydrogen-medium`) y dentro el campo `model`
/// (el id **ofuscado** por Google, `MODEL_PLACEHOLDER_M526`). El estado del
// / mobile saves the obfuscated ⇒ it is necessary to translate in both directions.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModelEntry {
    /// Id real (clave del mapa `models`).
    pub id: String,
    // / Name shown by the UI.
    pub display_name: String,
    /// Id ofuscado (`MODEL_PLACEHOLDER_M526`).
    pub placeholder: String,
    /// `MODEL_PROVIDER_GOOGLE`, `MODEL_PROVIDER_ANTHROPIC`…
    pub provider: String,
    /// `apiProvider` del catálogo (a veces distinto de `provider`).
    pub api_provider: String,
    /// Id del modelo en Vertex (`claude-opus-5-5@default`).
    pub vertex_model_id: String,
    // / The catalog marks it as recommended.
    pub recommended: bool,
    pub supports_images: bool,
    pub supports_thinking: bool,
    pub max_tokens: u64,
    pub max_output_tokens: u64,
    // / Fraction of remaining fee (0..1) if the server sends it.
    pub quota_remaining_fraction: Option<f64>,
    // / When the quota is renewed (RFC 3339), if it comes.
    pub quota_reset_time: String,
}

/// Convierte la respuesta de `GetAvailableModels` en la lista de modelos.
///
/// Acepta las dos envolturas que usa el servidor (`{"response":{…}}` y el
// / flat object) so as not to depend on a specific shape.
pub fn model_catalog_from(v: &Value) -> Vec<ModelEntry> {
    let resp = v.get("response").unwrap_or(v);
    let models = resp.get("models").and_then(|m| m.as_object());
    let mut out = Vec::new();
    if let Some(map) = models {
        for (id, m) in map {
            let quota = m.get("quotaInfo");
            out.push(ModelEntry {
                id: id.clone(),
                display_name: m
                    .get("displayName")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                placeholder: m
                    .get("model")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                provider: m
                    .get("modelProvider")
                    .and_then(|x| x.as_str())
                    .or_else(|| m.get("apiProvider").and_then(|x| x.as_str()))
                    .unwrap_or("")
                    .to_string(),
                api_provider: m
                    .get("apiProvider")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                vertex_model_id: m
                    .get("vertexModelId")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                recommended: m
                    .get("recommended")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false),
                supports_images: m
                    .get("supportsImages")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false),
                supports_thinking: m
                    .get("supportsThinking")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false),
                max_tokens: m.get("maxTokens").and_then(|x| x.as_u64()).unwrap_or(0),
                max_output_tokens: m
                    .get("maxOutputTokens")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0),
                quota_remaining_fraction: quota
                    .and_then(|q| q.get("remainingFraction"))
                    .and_then(|x| x.as_f64()),
                quota_reset_time: quota
                    .and_then(|q| q.get("resetTime"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }
    out.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    out
}

/// El modelo por defecto que declara el catálogo (`defaultAgentModelId`).
pub fn default_model_from(v: &Value) -> Option<String> {
    let resp = v.get("response").unwrap_or(v);
    resp.get("defaultAgentModelId")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
}

/// Traduce un id **ofuscado** (`MODEL_PLACEHOLDER_M526`) al id **real**
/// (`gemini-4-hydrogen-medium`) usando el catálogo vivo.
pub fn real_id_for_placeholder(catalog: &[ModelEntry], placeholder: &str) -> Option<String> {
    catalog
        .iter()
        .find(|m| m.placeholder == placeholder && !m.placeholder.is_empty())
        .map(|m| m.id.clone())
}

/// Traduce un id **real** al **ofuscado** (lo que entiende `StartCascade`).
pub fn placeholder_for_real_id(catalog: &[ModelEntry], real_id: &str) -> Option<String> {
    catalog
        .iter()
        .find(|m| m.id == real_id)
        .map(|m| m.placeholder.clone())
        .filter(|p| !p.is_empty())
}

// / A step of a trajectory.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StepSummary {
    pub kind: String,
    pub status: String,
    // / Text of the step (the one that can be extracted without inventing anything).
    pub text: String,
    // / Error message, if the step failed.
    pub error: String,
}

/// Resume los pasos de `GetCascadeTrajectory`.
pub fn step_summaries_from(v: &Value) -> Vec<StepSummary> {
    let mut out = Vec::new();
    let steps = v
        .get("trajectory")
        .and_then(|t| t.get("steps"))
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();
    for s in steps {
        let kind = s
            .get("type")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let status = s
            .get("metadata")
            .and_then(|m| m.get("status"))
            .or_else(|| s.get("status"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let mut text = String::new();
        for key in [
            "plannerResponse",
            "agentMessage",
            "userInput",
            "ephemeralMessage",
            "viewFile",
            "runCommand",
            "modelResponse",
        ] {
            if let Some(v) = s.get(key) {
                if let Some(t) = extract_text(v) {
                    if !t.is_empty() {
                        text = t;
                        break;
                    }
                }
            }
        }
        let error = s
            .get("errorMessage")
            .and_then(|e| e.get("error"))
            .and_then(|e| e.get("shortError"))
            .or_else(|| s.get("errorMessage").and_then(|e| e.get("shortError")))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        out.push(StepSummary {
            kind,
            status,
            text,
            error,
        });
    }
    out
}

// / Extracts a readable text from a step field (without inventing anything).
fn extract_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Object(_) => {
            for key in ["text", "response", "message", "userResponse", "content"] {
                if let Some(Value::String(s)) = v.get(key) {
                    return Some(s.clone());
                }
            }
            // Un item de `TextOrScopeItem` trae `{"text": "..."}`.
            if let Some(Value::String(s)) = v.get("text") {
                return Some(s.clone());
            }
            None
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Customer
// ---------------------------------------------------------------------------

// / Antigravity language server client.
///
// / The certificate is **self-signed** ⇒ TLS verification is disabled
/// (el canal es loopback: `127.0.0.1`, el mismo proceso del usuario).
#[derive(Debug)]
pub struct AntigravityBridge {
    base: String,
    csrf: String,
    model: String,
    agent: ureq::Agent,
}

impl AntigravityBridge {
    // / Creates the client **discovering** the CSRF token in the SPA.
    pub fn new(cfg: &BridgeConfig) -> BridgeResult<Self> {
        let agent = build_agent(cfg.timeout_secs);
        let html = fetch_text(&agent, &format!("{}{}", cfg.base(), spa_path()))?;
        let csrf = csrf_from_html(&html).ok_or(BridgeError::NoCsrfToken)?;
        let model = cfg
            .model
            .clone()
            .or_else(|| model_from_state(&std::fs::read_to_string(AGY_STATE).unwrap_or_default()))
            .unwrap_or_else(modelo);
        Ok(Self {
            base: cfg.base(),
            csrf,
            model,
            agent,
        })
    }

    // / Create the client with an already known CSRF token.
    pub fn with_csrf(cfg: &BridgeConfig, csrf: &str) -> BridgeResult<Self> {
        Ok(Self {
            base: cfg.base(),
            csrf: csrf.to_string(),
            model: cfg.model.clone().unwrap_or_else(modelo),
            agent: build_agent(cfg.timeout_secs),
        })
    }

    /// `sha16` del token CSRF (identificador; **nunca** el token).
    pub fn csrf_sha16(&self) -> String {
        crate::antigravity_intel::sha16(self.csrf.as_bytes())
    }

    // / Model with which the agent is launched.
    pub fn model(&self) -> &str {
        &self.model
    }

    // / Full URL of a Connect method.
    pub fn method_url(&self, method: &str) -> String {
        format!("{}/{}/{}", self.base, servicio(), method)
    }

    // / Calls a Connect RPC method and returns the JSON of the response.
    ///
    /// Un 4xx/5xx con cuerpo Connect (`{"code":…,"message":…}`) se
    /// convierte en [`BridgeError::Http`] con el **código y el mensaje
    // / server literals**.
    pub fn rpc(&self, method: &str, body: &Value) -> BridgeResult<Value> {
        let url = self.method_url(method);
        let payload =
            serde_json::to_string(body).map_err(|e| BridgeError::BadJson(e.to_string()))?;
        let resp = self
            .agent
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Connect-Protocol-Version", connect_version())
            .header(csrf_header(), &self.csrf)
            .header("User-Agent", "MegaDaemon-antigravity-bridge")
            .send(payload.as_str())
            .map_err(|e| BridgeError::Transport(describe_ureq(&e)))?;
        let status = resp.status().as_u16();
        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|e| BridgeError::Transport(format!("lectura del cuerpo: {e}")))?;
        if status != 200 {
            let (code, message) = parse_connect_error(&text).unwrap_or_else(|| {
                (
                    "http_error".to_string(),
                    text.chars().take(cuerpo_chars()).collect(),
                )
            });
            return Err(BridgeError::Http {
                status,
                code,
                message,
            });
        }
        if text.trim().is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        serde_json::from_str(&text).map_err(|e| {
            BridgeError::BadJson(format!(
                "{e}: {}",
                text.chars().take(error_chars()).collect::<String>()
            ))
        })
    }

    /// `GetStatus`: el language server está vivo.
    pub fn status(&self) -> BridgeResult<Value> {
        self.rpc("GetStatus", &json!({}))
    }

    /// `GetCapabilities`.
    pub fn capabilities(&self) -> BridgeResult<Value> {
        self.rpc("GetCapabilities", &json!({}))
    }

    /// `GetAvailableModels`: el catálogo **real** de modelos (medido: 36).
    ///
    // / It is the only way to know what models exist and with what real ids:
    // / the rest of the app only saves the **obfuscated** id.
    pub fn model_catalog(&self) -> BridgeResult<Value> {
        self.rpc("GetAvailableModels", &json!({}))
    }

    /// El catálogo ya parseado en [`ModelEntry`].
    pub fn models(&self) -> BridgeResult<Vec<ModelEntry>> {
        Ok(model_catalog_from(&self.model_catalog()?))
    }

    // / The default model declared by the catalog.
    pub fn default_model(&self) -> BridgeResult<Option<String>> {
        Ok(default_model_from(&self.model_catalog()?))
    }

    /// `GetCascadeModelConfigData`: la configuración de modelo por cascada
    // / (label, model, allowed tiers and quota).
    pub fn cascade_model_configs(&self) -> BridgeResult<Value> {
        self.rpc("GetCascadeModelConfigData", &json!({}))
    }

    /// `GetAuthStatus`: si la sesión de Google del móvil es válida.
    pub fn auth_status(&self) -> BridgeResult<Value> {
        self.rpc("GetAuthStatus", &json!({}))
    }

    /// `GetMcpServerStates`: los servidores MCP que Antigravity tiene
    // / loaded, with their live status and their error (if they have one).
    pub fn catalog(&self) -> BridgeResult<Value> {
        self.rpc("GetMcpServerStates", &json!({}))
    }

    /// `GetAllCascadeTrajectories`: todas las conversaciones/agentes.
    pub fn conversations(&self) -> BridgeResult<Vec<ConversationSummary>> {
        let v = self.rpc(
            "GetAllCascadeTrajectories",
            &json!({ "exclude_subtrajectories": true }),
        )?;
        Ok(conversation_summaries_from(&v))
    }

    /// `SearchConversations`: busca en el historial por texto.
    pub fn search(&self, query: &str, limit: u32) -> BridgeResult<Value> {
        self.rpc(
            "SearchConversations",
            &json!({ "query": query, "limit": limit }),
        )
    }

    /// `GetCascadeTrajectory`: lee una conversación entera.
    pub fn conversation(&self, cascade_id: &str) -> BridgeResult<Value> {
        self.rpc("GetCascadeTrajectory", &json!({ "cascadeId": cascade_id }))
    }

    /// `GetUserTrajectory`: lee una trayectoria por su `trajectoryId`.
    pub fn user_trajectory(&self, trajectory_id: &str) -> BridgeResult<Value> {
        self.rpc(
            "GetUserTrajectory",
            &json!({ "trajectoryId": trajectory_id }),
        )
    }

    // / Queue work in the Antigravity agent.
    ///
    // / Makes **two** calls (measurements):
    ///   1. `StartCascade` ⇒ devuelve el `cascadeId` de la conversación;
    ///   2. `SendUserCascadeMessage` ⇒ mete el texto como paso de usuario.
    ///
    /// El `cascadeConfig` lleva el modelo: sin él el agente responde
    /// `failed to construct executor: plan model not specified`.
    pub fn enqueue(&self, prompt: &str, workspace_uris: &[String]) -> BridgeResult<String> {
        let mut start = json!({
            "source": source_cascade(),
            "trajectoryType": trajectory_mainline(),
        });
        if !workspace_uris.is_empty() {
            start
                .as_object_mut()
                .expect("json! siempre es objeto")
                .insert(
                    "workspaceUris".to_string(),
                    Value::Array(
                        workspace_uris
                            .iter()
                            .map(|u| Value::String(u.clone()))
                            .collect(),
                    ),
                );
        }
        let started = self.rpc("StartCascade", &start)?;
        let cascade_id = started
            .get("cascadeId")
            .and_then(|x| x.as_str())
            .ok_or_else(|| {
                BridgeError::Unexpected(format!(
                    "StartCascade sin cascadeId: {}",
                    started
                        .to_string()
                        .chars()
                        .take(error_chars())
                        .collect::<String>()
                ))
            })?
            .to_string();
        self.send_message(&cascade_id, prompt)?;
        Ok(cascade_id)
    }

    // / Send a user message to an already open waterfall.
    pub fn send_message(&self, cascade_id: &str, prompt: &str) -> BridgeResult<Value> {
        self.rpc(
            "SendUserCascadeMessage",
            &json!({
                "cascadeId": cascade_id,
                "items": [ { "text": prompt } ],
                "cascadeConfig": {
                    "plannerConfig": {
                        "planModel": self.model,
                        "requestedModel": { "model": self.model },
                    }
                }
            }),
        )
    }

    /// Estado del agente: `GetStatus` + `GetUserStatus` + nº de
    // / conversations (everything measured, nothing invented).
    pub fn agent_status(&self) -> BridgeResult<Value> {
        let status = self.status()?;
        let user = self.rpc("GetUserStatus", &json!({})).unwrap_or(Value::Null);
        let convs = self.conversations().map(|c| c.len()).unwrap_or(0);
        let auth = self.auth_status().unwrap_or(Value::Null);
        let models = self.models().unwrap_or_default();
        let default_model = self.default_model().unwrap_or(None);
        Ok(json!({
            "language_server": status,
            "user": user,
            "auth": auth,
            "conversations": convs,
            "model": self.model,
            "model_real_id": real_id_for_placeholder(&models, &self.model),
            "default_model": default_model,
            "model_count": models.len(),
            "csrf_sha16": self.csrf_sha16(),
            "base": self.base,
        }))
    }

    /// La cola de tareas del daemon de Antigravity (`daemon/tasks.json`).
    ///
    // / It's **disk**, not API: the scheduler daemon stores its hooks there.
    // / The fields come from the same parsing that the inventory uses
    /// (`antigravity_intel::parse_daemon_tasks`).
    pub fn tasks(&self) -> BridgeResult<Vec<crate::antigravity_intel::HookInfo>> {
        let raw = std::fs::read_to_string(AGY_TASKS)
            .map_err(|e| BridgeError::Transport(format!("no se pudo leer {AGY_TASKS}: {e}")))?;
        Ok(crate::antigravity_intel::parse_daemon_tasks(&raw))
    }

    // / MCP tools catalog: live status (via API) + definitions
    // / what's on disk.
    pub fn tool_catalog(&self) -> BridgeResult<Value> {
        let states = self.catalog().unwrap_or(Value::Null);
        let servers: Vec<Value> = states
            .get("states")
            .and_then(|s| s.as_array())
            .map(|a| {
                a.iter()
                    .map(|s| {
                        json!({
                            "server": s.pointer("/spec/serverName").and_then(|x| x.as_str()).unwrap_or(""),
                            "status": s.get("status").and_then(|x| x.as_str()).unwrap_or(""),
                            "error": s.get("error").and_then(|x| x.as_str()).unwrap_or(""),
                            "transport": if s.pointer("/spec/url").is_some() { "http" } else { "stdio" },
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let tools: Vec<Value> = tool_catalog_from_dir(Path::new(AGY_MCP_DIR))
            .into_iter()
            .map(|t| {
                json!({
                    "server": t.server,
                    "name": t.name,
                    "params": t.params,
                    "description": t.description,
                })
            })
            .collect();
        Ok(json!({
            "servers": servers,
            "tools": tools,
            "tool_count": tools.len(),
            "server_count": servers.len(),
        }))
    }
}

// ---------------------------------------------------------------------------
// Internal utilities
// ---------------------------------------------------------------------------

// / HTTP agent with TLS without verification (self-signed cert) and timeout.
fn build_agent(timeout_secs: u64) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .disable_verification(true)
        .build();
    let cfg = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .timeout_connect(Some(Duration::from_secs(connect_s())))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

// /simple GET (used for the SPA).
fn fetch_text(agent: &ureq::Agent, url: &str) -> BridgeResult<String> {
    let resp = agent
        .get(url)
        .header("User-Agent", "MegaDaemon-antigravity-bridge")
        .call()
        .map_err(|e| BridgeError::Transport(describe_ureq(&e)))?;
    let status = resp.status().as_u16();
    let text = resp
        .into_body()
        .read_to_string()
        .map_err(|e| BridgeError::Transport(format!("lectura del cuerpo: {e}")))?;
    if status != 200 {
        return Err(BridgeError::Http {
            status,
            code: "http_error".to_string(),
            message: text.chars().take(error_chars()).collect(),
        });
    }
    Ok(text)
}

/// Traduce el error de `ureq` a un mensaje entendible.
///
/// `ureq` 3.x no tiene variante `Transport`: el transporte se descompone en
/// `Io`, `Protocol`, `Timeout`, `Tls`… (medido al compilar contra 3.5.2).
fn describe_ureq(e: &ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(c) => format!("código HTTP {c}"),
        ureq::Error::Io(io) => format!("E/S: {io}"),
        ureq::Error::Protocol(p) => format!("protocolo: {p}"),
        ureq::Error::Timeout(t) => format!("timeout: {t}"),
        ureq::Error::Tls(t) => format!("TLS: {t}"),
        ureq::Error::BadUri(u) => format!("URL inválida: {u}"),
        ureq::Error::HostNotFound => "no se resuelve el host".to_string(),
        ureq::Error::ConnectionFailed => "fallo de conexión".to_string(),
        ureq::Error::Http(h) => format!("HTTP: {h}"),
        ureq::Error::RedirectFailed => "redirección fallida".to_string(),
        ureq::Error::InvalidProxyUrl => "URL de proxy inválida".to_string(),
        ureq::Error::TooManyRedirects => "demasiadas redirecciones".to_string(),
        ureq::Error::BodyExceedsLimit(n) => format!("cuerpo demasiado grande: {n}"),
        other => format!("{other}"),
    }
}

// ---------------------------------------------------------------------------
// Tests (all parsing is pure: without network, without mobile)
// ---------------------------------------------------------------------------

# [cfg(test)]
mod tests {
    use super::*;

    // / The actual Antigravity SPA (measured): the token leaves
    /// `window.__APP_CONFIG__`.
    const SPA: &str = r#"<!doctype html>
<html><head>
<script>window.__APP_CONFIG__ = {"productName":"antigravity-app","csrfToken":"TOKEN-DE-PRUEBA","appVersion":"2.11.0","releaseChannel":"stable","devMode":false};</script>
</head><body>hola</body></html>"#;

    # [test]
    fn extrae_el_csrf_del_spa() {
        assert_eq!(csrf_from_html(SPA).as_deref(), Some("TOKEN-DE-PRUEBA"));
    }

    # [test]
    fn el_csrf_va_en_la_cabecera_correcta() {
        // MEASURED: `X-CSRF-Token` NO vale; `x-codeium-csrf-token` SÍ.
        assert_eq!(CSRF_HEADER, "x-codeium-csrf-token");
    }

    # [test]
    fn spa_sin_config_no_inventa_token() {
        assert!(csrf_from_html("<html><body>sin config</body></html>").is_none());
    }

    # [test]
    fn parsea_el_error_connect_real() {
        // MEASURED: `unauthenticated: missing CSRF token`.
        let (code, msg) = parse_connect_error(
            r#"{"code":"unauthenticated","message":"unauthenticated: missing CSRF token"}"#,
        )
        .expect("debe parsear");
        assert_eq!(code, "unauthenticated");
        assert_eq!(msg, "unauthenticated: missing CSRF token");
    }

    # [test]
    fn lee_el_modelo_del_estado() {
        // MEASURED: `last_selected_agent_model: MODEL_PLACEHOLDER_M526`.
        let txt = "post_onboarding: {}\nlast_selected_agent_model: MODEL_PLACEHOLDER_M526\n";
        assert_eq!(
            model_from_state(txt).as_deref(),
            Some("MODEL_PLACEHOLDER_M526")
        );
    }

    /// Catálogo con la forma REAL medida (`GetAvailableModels`).
    const CATALOG: &str = r#"{"response":{"models":{
        "gemini-4-hydrogen-medium":{"displayName":"Gemini 4 Hydrogen (Medium)","model":"MODEL_PLACEHOLDER_M526","modelProvider":"MODEL_PROVIDER_GOOGLE","apiProvider":"MODEL_PROVIDER_GOOGLE","recommended":true,"supportsImages":true,"supportsThinking":true,"maxTokens":1048576,"maxOutputTokens":65536,"quotaInfo":{"remainingFraction":0.6177,"resetTime":"2026-11-22T15:37:22Z"}},
        "claude-opus-5-5-high":{"displayName":"Claude Opus 5.5 (High)","model":"MODEL_PLACEHOLDER_M402","modelProvider":"MODEL_PROVIDER_ANTHROPIC","apiProvider":"MODEL_PROVIDER_ANTHROPIC","vertexModelId":"claude-opus-5-5@default","maxTokens":1000000,"maxOutputTokens":128000}
        },"defaultAgentModelId":"gemini-4-neon-high"}}"#;

    # [test]
    fn parsea_el_catalogo_real() {
        let v: Value = serde_json::from_str(CATALOG).expect("json válido");
        let cat = model_catalog_from(&v);
        assert_eq!(cat.len(), 2);
        let h = cat
            .iter()
            .find(|m| m.id == "gemini-4-hydrogen-medium")
            .unwrap();
        assert_eq!(h.placeholder, "MODEL_PLACEHOLDER_M526");
        assert_eq!(h.display_name, "Gemini 4 Hydrogen (Medium)");
        assert!(h.recommended);
        assert_eq!(h.max_tokens, 1_048_576);
        assert_eq!(h.quota_remaining_fraction, Some(0.6177));
        let c = cat.iter().find(|m| m.id == "claude-opus-5-5-high").unwrap();
        assert_eq!(c.vertex_model_id, "claude-opus-5-5@default");
        assert_eq!(
            default_model_from(&v).as_deref(),
            Some("gemini-4-neon-high")
        );
    }

    # [test]
    fn traduce_placeholders_en_los_dos_sentidos() {
        let v: Value = serde_json::from_str(CATALOG).expect("json válido");
        let cat = model_catalog_from(&v);
        // The state saves the obfuscation; the UI uses the real one.
        assert_eq!(
            real_id_for_placeholder(&cat, "MODEL_PLACEHOLDER_M526").as_deref(),
            Some("gemini-4-hydrogen-medium")
        );
        assert_eq!(
            placeholder_for_real_id(&cat, "claude-opus-5-5-high").as_deref(),
            Some("MODEL_PLACEHOLDER_M402")
        );
        assert!(real_id_for_placeholder(&cat, "MODEL_PLACEHOLDER_M999").is_none());
    }

    # [test]
    fn parsea_las_conversaciones() {
        let v = json!({"trajectorySummaries":{
            "cascade-1":{"summary":"Hola","trajectoryId":"t-1","status":"CASCADE_STATUS_COMPLETED","stepCount":7,"lastModifiedTime":"2026-11-22T10:00:00Z","workspaces":[{"workspaceFolderAbsoluteUri":"file:///data/user/0/com.agy/files"}]},
            "cascade-2":{"summary":"Adios","trajectoryId":"t-2","status":"CASCADE_STATUS_RUNNING","stepCount":1,"lastModifiedTime":"2026-11-23T10:00:00Z"}
        }});
        let convs = conversation_summaries_from(&v);
        assert_eq!(convs.len(), 2);
        // Sorted by last modified (newest first).
        assert_eq!(convs[0].cascade_id, "cascade-2");
        let c1 = convs.iter().find(|c| c.cascade_id == "cascade-1").unwrap();
        assert_eq!(c1.step_count, 7);
        assert_eq!(c1.workspaces.len(), 1);
    }

    # [test]
    fn el_mapa_de_conversaciones_se_elige_bien() {
        // MEASURED (2026-11-22): the actual shape is
        // {"trajectorySummaries": {"<uuid>": {…}}}  (un MAPA, no una lista).
        // BUG MEASURED (2026-11-23): with the previous key chain,
        // took the OUTER key ("trajectorySummaries") as cascade_id.
        let v = json!({"trajectorySummaries": {
            "9dfa200c-b4cf-408f-9f67-d9bee2bd61a4": {
                "summary": "ScummVM Porting",
                "stepCount": 20560,
                "status": "CASCADE_RUN_STATUS_IDLE",
                "lastModifiedTime": "2026-11-21T20:50:44.139186689Z",
                "workspaces": [{"workspaceFolderAbsoluteUri": "file:///d"}]
            }
        }});
        let cs = conversation_summaries_from(&v);
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].cascade_id, "9dfa200c-b4cf-408f-9f67-d9bee2bd61a4");
        assert_eq!(cs[0].step_count, 20560);
        assert_eq!(cs[0].workspaces.len(), 1);
        // Double wrapped: also okay.
        let d = json!({"trajectorySummaries": {"trajectorySummaries": v.get("trajectorySummaries").cloned().unwrap_or_default()}});
        assert_eq!(conversation_summaries_from(&d).len(), 1);
        // Loose map (without packaging): also fine.
        let s = json!({"9dfa200c-b4cf-408f-9f67-d9bee2bd61a4": {"stepCount": 1}});
        assert_eq!(conversation_summaries_from(&s).len(), 1);
        // Empty: no conversation.
        assert!(conversation_summaries_from(&json!({})).is_empty());
        // MEASURED (peer `cc584b2`, 2026-11-23): el servidor tambien
        // envuelve la respuesta en {"response":{…}} => hay que
        // desenvolver `response` antes de mirar `trajectorySummaries`.
        let envuelto = json!({"response": v});
        let ce = conversation_summaries_from(&envuelto);
        assert_eq!(ce.len(), 1);
        assert_eq!(ce[0].cascade_id, "9dfa200c-b4cf-408f-9f67-d9bee2bd61a4");
        assert_eq!(ce[0].step_count, 20560);
    }

    # [test]
    fn resumen_de_pasos_no_inventa_texto() {
        let v = json!({"trajectory":{"steps":[
            {"type":"user_input","metadata":{"status":"DONE"},"userInput":{"text":"hola"}},
            {"type":"agent_message","metadata":{"status":"ERROR"},"errorMessage":{"shortError":"boom"}}
        ]}});
        let steps = step_summaries_from(&v);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].text, "hola");
        assert_eq!(steps[1].error, "boom");
    }

    # [test]
    fn url_de_metodo_bien_formada() {
        let cfg = BridgeConfig::default();
        assert_eq!(
            cfg.base(),
            "https://127.0.0.1:45157",
            "el language server vive en el loopback del móvil"
        );
    }
}
