//! MegaDaemon v16 — "app-server" PROTOCOL (JSON-RPC 2.0).
//!
//! ## Why this module
//!
//! MegaDaemon already exposes ad-hoc HTTP endpoints (`/v1/chat/completions`,
//! `/api/chat`, `/api/providers`, Gemini dialect `/v1internal:*`). However,
//! a client (the cockpit web GUI, the Antigravity client, an IDE, a
//! mobile device) does not have a stable CONTRACT: each endpoint has a different JSON shape and
//! none declares its version. In `openai/codex` that problem is solved
//! with an `app-server` and its typed protocol
//! (`app-server-protocol`, `app-server-transport`, `app-server-client`,
//! `app-server-daemon`, `app-server-remote-client`).
//!
//! This module is the contract: **types + version + method names**, without
//! business logic. The transport (HTTP or stdio) and the dispatcher live
//! elsewhere; here is only what the client and server must
//! SHARE in order to evolve without breaking.
//!
//! ## Protocol rules
//!
//! * Every message is a JSON object with `jsonrpc: "2.0"`.
//! * `id` is `null` in notifications (no response) and any value
//!   in requests.
//! * Errors go in `error` (object with `code`, `message`, and optional
//!   `data`) and NEVER alongside `result`.
//! * `protocol_version` is negotiated in the handshake (`initialize`) and both
//!   sides must agree; otherwise, the server responds with an error
//!   and closes the session.
//!
//! ## Methods (v1)
//!
//! | method | purpose |
//! |---|---|
//! | `initialize` | handshake: protocol version, capabilities, and method list |
//! | `session/create` | opens a chat session (model, system prompt) |
//! | `session/list` | lists open sessions |
//! | `session/message` | sends messages to a session and receives the response |
//! | `session/abort` | aborts an in-progress session |
//! | `tool/list` | MCP tools exposed by the daemon |
//! | `tool/call` | executes an MCP tool |
//! | `shutdown` | protocol shutdown |

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Protocol version.  Change only with an incompatible change.
pub const PROTOCOL_VERSION: &str = "1.0";

/// Protocol name (for the handshake).
pub const PROTOCOL_NAME: &str = "megadaemon.app-server";

/// The version of the protocol that the daemon announces.
///
/// MEASURED (2026-12-04): the version was a constant; now the
/// configuration decides which version the handshake announces.
pub fn version() -> String {
    crate::effective_config::string_de("protocolos.version", PROTOCOL_VERSION)
}

/// The name of the protocol (the handshake).
pub fn nombre() -> String {
    crate::effective_config::string_de("protocolos.nombre", PROTOCOL_NAME)
}

/// The methods that the daemon implements (the handshake announces them).
pub fn metodos() -> Vec<String> {
    let v = crate::effective_config::vector_de("protocolos.metodos").unwrap_or_default();
    if v.is_empty() {
        METHODS.iter().map(|m| m.to_string()).collect()
    } else {
        v
    }
}

/// Protocol error codes (JSON-RPC + MegaDaemon's own).
pub mod error_code {
    /// Invalid JSON.
    pub const PARSE_ERROR: i64 = -32700;
    /// The envelope is not a valid JSON-RPC object.
    pub const INVALID_REQUEST: i64 = -32600;
    /// Method does not exist.
    pub const METHOD_NOT_FOUND: i64 = -32601;
    /// The parameters are not valid.
    pub const INVALID_PARAMS: i64 = -32602;
    /// Internal daemon error.
    pub const INTERNAL: i64 = -32000;

    /// The code of the invalid request error (the configuration decides).
    pub fn invalid_request() -> i64 {
        crate::effective_config::f64_de("protocolos.err_invalid_request", INVALID_REQUEST as f64)
            as i64
    }
}

/// A request (JSON-RPC 2.0).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    /// `jsonrpc` is always "2.0".
    #[serde(default = "jsonrpc_version")]
    pub jsonrpc: String,
    /// Request identifier; `null` = notification (no response).
    ///
    /// NOTE: if serialized as `null`, the client reads it as "has id".
    /// In notifications the field is OMITTED (`skip_serializing_if`), which
    /// is what distinguishes a notification from a request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    /// Method name.
    pub method: String,
    /// Method parameters.
    #[serde(default)]
    pub params: Value,
}

fn jsonrpc_version() -> String {
    "2.0".to_string()
}

impl Request {
    /// Normal request (with `id`).
    pub fn new(id: Value, method: &str, params: Value) -> Self {
        Request {
            jsonrpc: jsonrpc_version(),
            id: Some(id),
            method: method.to_string(),
            params,
        }
    }

    /// Notification (without `id` ⇒ no response).
    pub fn notification(method: &str, params: Value) -> Self {
        Request {
            jsonrpc: jsonrpc_version(),
            id: None,
            method: method.to_string(),
            params,
        }
    }

    /// Is it a notification (no response expected)?
    pub fn is_notification(&self) -> bool {
        self.id.is_none()
    }
}

/// A response (JSON-RPC 2.0): `result` or `error`, never both.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    #[serde(default = "jsonrpc_version")]
    pub jsonrpc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Error>,
}

/// A protocol error.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Error {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl Error {
    pub fn new(code: i64, message: &str) -> Self {
        Error {
            code,
            message: message.to_string(),
            data: None,
        }
    }

    pub fn with_data(code: i64, message: &str, data: Value) -> Self {
        Error {
            code,
            message: message.to_string(),
            data: Some(data),
        }
    }
}

impl Response {
    /// Success response.
    pub fn ok(id: Option<Value>, result: Value) -> Self {
        Response {
            jsonrpc: jsonrpc_version(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Error response.
    pub fn err(id: Option<Value>, code: i64, message: &str) -> Self {
        Response {
            jsonrpc: jsonrpc_version(),
            id,
            result: None,
            error: Some(Error::new(code, message)),
        }
    }
}

/// `initialize` handshake parameters.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InitializeParams {
    /// Version that the client speaks.
    #[serde(default)]
    pub protocol_version: String,
    /// Client name (for logging).
    #[serde(default)]
    pub client: String,
    /// Client capabilities (free-form: `Value`).
    #[serde(default)]
    pub capabilities: Value,
}

/// Response to the `initialize` handshake.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitializeResult {
    pub protocol_version: String,
    pub server: ServerInfo,
    /// Methods that this daemon implements.
    pub methods: Vec<String>,
}

/// Server identity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
}

/// Parameters for `session/create`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionCreateParams {
    /// Requested model (`None` = the default one in the vault).
    #[serde(default)]
    pub model: Option<String>,
    /// System prompt for the session.
    #[serde(default)]
    pub system: Option<String>,
}

/// A chat session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Creation timestamp (epoch, seconds).
    pub created_at: i64,
}

/// A message from the session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: String,
}

/// Parameters for `session/message`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionMessageParams {
    pub session_id: String,
    #[serde(default)]
    pub messages: Vec<Message>,
}

/// Parameters for `tool/call`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCallParams {
    /// Name of the MCP tool.
    pub name: String,
    /// Call arguments.
    #[serde(default)]
    pub arguments: Value,
}

/// Result of a tool call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallResult {
    /// `true` if the tool succeeded.
    pub ok: bool,
    /// Tool output.
    #[serde(default)]
    pub content: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The v1 protocol methods (single source of truth).
pub const METHODS: &[&str] = &[
    "initialize",
    "session/create",
    "session/list",
    "session/message",
    "session/abort",
    "tool/list",
    "tool/call",
    "shutdown",
];

/// Does the daemon implement this method?
pub fn tiene_metodo(m: &str) -> bool {
    metodos().iter().any(|x| x.as_str() == m)
}

/// Handshake check: client and server must speak the same
/// version.  If not, it returns the error that needs to be returned.
pub fn comprobar_handshake(params: &InitializeParams) -> Result<(), Error> {
    let pedida = params.protocol_version.trim();
    if pedida.is_empty() {
        // The client does not say version: it is accepted (simple clients), but it is
        // responds with that of the daemon.
        return Ok(());
    }
    if pedida == version() {
        return Ok(());
    }
    Err(Error::with_data(
        error_code::invalid_request(),
        "versión de protocolo no soportada",
        json!({
            "soportada": version(),
            "pedida": pedida,
        }),
    ))
}

/// Handshake response with daemon data.
pub fn initialize_result(version_daemon: &str) -> InitializeResult {
    InitializeResult {
        protocol_version: version(),
        server: ServerInfo {
            name: nombre(),
            version: version_daemon.to_string(),
        },
        methods: metodos(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_peticion_va_y_vuelve_en_json() {
        let r = Request::new(json!(7), "tool/call", json!({"name": "fs_read"}));
        let texto = serde_json::to_string(&r).unwrap();
        assert!(texto.contains("\"jsonrpc\":\"2.0\""));
        assert!(texto.contains("\"method\":\"tool/call\""));
        let vuelta: Request = serde_json::from_str(&texto).unwrap();
        assert_eq!(vuelta.method, "tool/call");
        assert_eq!(vuelta.id, Some(json!(7)));
        assert!(!vuelta.is_notification());
    }

    #[test]
    fn una_notificacion_no_tiene_id() {
        let r = Request::notification("shutdown", Value::Null);
        assert!(r.is_notification());
        let v = serde_json::to_value(&r).unwrap();
        assert!(v.get("id").is_none());
    }

    #[test]
    fn una_respuesta_de_error_no_trae_result() {
        let r = Response::err(Some(json!(1)), error_code::METHOD_NOT_FOUND, "no existe");
        let v = serde_json::to_value(&r).unwrap();
        assert!(
            v.get("result").is_none(),
            "error y result no pueden ir juntos"
        );
        assert_eq!(v["error"]["code"], error_code::METHOD_NOT_FOUND);
        assert_eq!(v["error"]["message"], "no existe");
    }

    #[test]
    fn los_metodos_conocidos_estan_declarados() {
        assert!(tiene_metodo("initialize"));
        assert!(tiene_metodo("tool/call"));
        assert!(!tiene_metodo("metodo_inventado"));
    }

    #[test]
    fn el_handshake_acepta_la_version_del_daemon() {
        let p = InitializeParams {
            protocol_version: PROTOCOL_VERSION.to_string(),
            client: "prueba".to_string(),
            capabilities: Value::Null,
        };
        assert!(comprobar_handshake(&p).is_ok());
    }

    #[test]
    fn el_handshake_rechaza_una_version_ajena() {
        let p = InitializeParams {
            protocol_version: "99.0".to_string(),
            client: "prueba".to_string(),
            capabilities: Value::Null,
        };
        let e = comprobar_handshake(&p).unwrap_err();
        assert_eq!(e.code, error_code::INVALID_REQUEST);
        assert_eq!(e.data.unwrap()["soportada"], version());
    }

    #[test]
    fn la_lista_de_metodos_del_handshake_coincide() {
        let r = initialize_result("16.0");
        assert_eq!(r.protocol_version, version());
        assert_eq!(r.methods.len(), METHODS.len());
        assert!(r.methods.iter().any(|m| m == "session/message"));
    }
}
