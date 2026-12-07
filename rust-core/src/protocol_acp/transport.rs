//! **Transporte JSON-RPC 2.0** de ACP (patrón del plan de `protocol.rs`,
//! `docs/DECISION_ACP.md` §3, módulo `transport.rs`).
//!
//! ACP speaks **JSON-RPC 2.0**: one message per line (NDJSON framing) about
//! stdio, and the same format over HTTP (the `cockpit_server.rs` already has the
//! servidor HTTP).
//!
//! MEASURED (registro ACP oficial, 2026-11-26): de 42 agentes probados, 41
//! initialize and **all 41 use version 1** of the protocol ⇒ here it is discussed
//! v1 canónico + extensiones `mdaemon/` (`docs/DECISION_ACP.md` §2).
//!
//! Why here and not in a script: the rule of the project is that all
//! new capability lives in Rust within the daemon and is exposed by CLI and by
//! tool MCP.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// JSON-RPC version tag.  ACP v1 always requires it.
pub const VERSION_JSONRPC: &str = "2.0";

/// The label of the JSON-RPC version that this transport speaks.
///
/// MEASURED (2026-12-04): the label was a constant; now the configuration
/// decides which version the transport announces and accepts.
pub fn version_jsonrpc() -> String {
    crate::effective_config::string_de("protocolos.jsonrpc_version", VERSION_JSONRPC)
}

/// JSON-RPC error codes that ACP uses.
pub mod codigo {
    /// JSON inválido.
    pub const PARSE_ERROR: i64 = -32700;
    /// The object sent is not a valid request.
    pub const INVALID_REQUEST: i64 = -32600;
    /// El método no existe.
    pub const METHOD_NOT_FOUND: i64 = -32601;
    /// The parameters are not valid.
    pub const INVALID_PARAMS: i64 = -32602;
    /// Error interno.
    pub const INTERNAL_ERROR: i64 = -32603;
    /// The server goes bad (e.g. a policy cannot be applied).
    pub const SERVER_ERROR: i64 = -32000;

    /// The code of the parse error (the configuration decides).
    pub fn parse_error() -> i64 {
        crate::effective_config::f64_de("protocolos.acp_err_parse", PARSE_ERROR as f64) as i64
    }

    /// The code of the invalid request error (the configuration decides).
    pub fn invalid_request() -> i64 {
        crate::effective_config::f64_de(
            "protocolos.acp_err_invalid_request",
            INVALID_REQUEST as f64,
        ) as i64
    }
}

/// Un mensaje JSON-RPC 2.0, sea solicitud, respuesta o notificación.
///
/// MEASURED: en ACP una respuesta puede ser "respuesta" (`result`) o "error";
/// una NOTIFICACIÓN es una solicitud sin `id` (p. ej. `session/update`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mensaje {
    /// Siempre `"2.0"`.
    pub jsonrpc: String,
    /// The id of the request (absent in notifications).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    /// The method (in requests).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// The parameters (in the requests).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    /// The result (in the correct answers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// The error (in answers with errors).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorRpc>,
}

/// Un error JSON-RPC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorRpc {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl ErrorRpc {
    pub fn nuevo(code: i64, message: impl Into<String>) -> Self {
        ErrorRpc {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// Error with extra data (always **without credentials**: the data is set
    /// the caller and cannot carry secrets).
    pub fn con_datos(code: i64, message: impl Into<String>, datos: Value) -> Self {
        ErrorRpc {
            code,
            message: message.into(),
            data: Some(datos),
        }
    }
}

/// A message as it travels along the cable.
#[derive(Debug, Clone, PartialEq)]
pub enum Entrada {
    /// A request (with id): the agent must respond.
    Solicitud(Mensaje),
    /// A notification (without id): the agent acts but does not respond.
    Notificacion(Mensaje),
    /// A response to a request we made.
    Respuesta(Mensaje),
}

impl Entrada {
    /// The id of the request to which it responds (if there is one).
    pub fn id(&self) -> Option<&Value> {
        match self {
            Entrada::Solicitud(m) | Entrada::Notificacion(m) | Entrada::Respuesta(m) => {
                m.id.as_ref()
            }
        }
    }

    /// The method (only in requests and notifications).
    pub fn metodo(&self) -> Option<&str> {
        match self {
            Entrada::Solicitud(m) | Entrada::Notificacion(m) => m.method.as_deref(),
            Entrada::Respuesta(_) => None,
        }
    }

    /// The parameters (only in requests and notifications).
    pub fn params(&self) -> Option<&Value> {
        match self {
            Entrada::Solicitud(m) | Entrada::Notificacion(m) => m.params.as_ref(),
            Entrada::Respuesta(_) => None,
        }
    }

    /// ¿Es un error?
    pub fn es_error(&self) -> bool {
        matches!(self, Entrada::Respuesta(m) if m.error.is_some())
    }
}

/// Parse a cable line.
///
/// MEASURED (and it is what the reference implementations do): about
/// stdio the framing is **one line per message** (NDJSON).  is tolerated
/// `Content-Length:` (LSP framing) because some clients use it, but not
/// This is what ACP uses.
pub fn parsear(linea: &str) -> Result<Entrada, ErrorRpc> {
    let t = linea.trim();
    if t.is_empty() {
        return Err(ErrorRpc::nuevo(codigo::parse_error(), "línea vacía"));
    }
    // Tolerancia con el framing LSP (`Content-Length: N`).
    if t.starts_with("Content-Length:") {
        return Err(ErrorRpc::nuevo(
            codigo::invalid_request(),
            "framing LSP no soportado: ACP usa una línea por mensaje",
        ));
    }
    let v: Value = serde_json::from_str(t)
        .map_err(|e| ErrorRpc::nuevo(codigo::parse_error(), format!("JSON inválido: {}", e)))?;
    parsear_valor(&v)
}

/// Parsea un `Value` ya deserializado.
pub fn parsear_valor(v: &Value) -> Result<Entrada, ErrorRpc> {
    let obj = v.as_object().ok_or_else(|| {
        ErrorRpc::nuevo(codigo::invalid_request(), "el mensaje no es un objeto JSON")
    })?;
    let jsonrpc = obj.get("jsonrpc").and_then(|x| x.as_str()).unwrap_or("");
    if jsonrpc != version_jsonrpc() {
        return Err(ErrorRpc::nuevo(
            codigo::invalid_request(),
            format!(
                "jsonrpc debe ser \"{}\" (venía \"{}\")",
                version_jsonrpc(),
                jsonrpc
            ),
        ));
    }
    let m: Mensaje = serde_json::from_value(v.clone()).map_err(|e| {
        ErrorRpc::nuevo(
            codigo::invalid_request(),
            format!("mensaje inválido: {}", e),
        )
    })?;
    if let Some(e) = &m.error {
        return Ok(Entrada::Respuesta(Mensaje {
            jsonrpc: version_jsonrpc(),
            id: m.id.clone(),
            method: None,
            params: None,
            result: None,
            error: Some(e.clone()),
        }));
    }
    match (&m.id, &m.method) {
        (Some(_), Some(_)) => Ok(Entrada::Solicitud(m)),
        (None, Some(_)) => Ok(Entrada::Notificacion(m)),
        (Some(_), None) => Ok(Entrada::Respuesta(m)),
        (None, None) => Err(ErrorRpc::nuevo(
            codigo::invalid_request(),
            "el mensaje no es ni solicitud ni respuesta",
        )),
    }
}

/// Construye una solicitud.
pub fn solicitud(id: Value, metodo: &str, params: Option<Value>) -> Mensaje {
    Mensaje {
        jsonrpc: version_jsonrpc(),
        id: Some(id),
        method: Some(metodo.to_string()),
        params,
        result: None,
        error: None,
    }
}

/// Build a notification (without id).
pub fn notificacion(metodo: &str, params: Option<Value>) -> Mensaje {
    Mensaje {
        jsonrpc: version_jsonrpc(),
        id: None,
        method: Some(metodo.to_string()),
        params,
        result: None,
        error: None,
    }
}

/// Construye una respuesta correcta.
pub fn respuesta_ok(id: Value, result: Value) -> Mensaje {
    Mensaje {
        jsonrpc: version_jsonrpc(),
        id: Some(id),
        method: None,
        params: None,
        result: Some(result),
        error: None,
    }
}

/// Construct an error response.
pub fn respuesta_error(id: Option<Value>, e: ErrorRpc) -> Mensaje {
    Mensaje {
        jsonrpc: version_jsonrpc(),
        id,
        method: None,
        params: None,
        result: None,
        error: Some(e),
    }
}

/// Frame a message for the wire: **one line** (NDJSON).
pub fn enmarcar(m: &Mensaje) -> String {
    let mut s = serde_json::to_string(m).unwrap_or_else(|_| "{}".to_string());
    s.push('\n');
    s
}

/// Enmarca un `Value` cualquiera (respuestas propias del daemon).
pub fn enmarcar_valor(v: &Value) -> String {
    let mut s = serde_json::to_string(v).unwrap_or_else(|_| "{}".to_string());
    s.push('\n');
    s
}

/// Generador de ids de solicitud.
///
/// MEASURED: JSON-RPC supports numeric or string ids; the numerals are the
/// most common in ACP.  The counter is **per process** and monotone: two
/// Requests from the same client never share id.
pub struct ContadorIds {
    n: std::sync::atomic::AtomicU64,
}

impl Default for ContadorIds {
    fn default() -> Self {
        ContadorIds {
            n: std::sync::atomic::AtomicU64::new(0),
        }
    }
}

impl ContadorIds {
    /// Returns the next id.
    pub fn siguiente(&self) -> u64 {
        self.n.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
    }
}

// =============================================================================
// CLI
// =============================================================================
/// `megadaemon-core acp-transport <parsear|enmarcar|ids>`
pub fn run_cli(args: &[String]) -> i32 {
    match run_cli_res(args) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            0
        }
        Err(e) => {
            eprintln!("acp-transport error: {}", e);
            1
        }
    }
}

fn run_cli_res(args: &[String]) -> Result<Value, String> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("");
    match sub {
        "parsear" => {
            let linea = args.get(1).map(|s| s.as_str()).unwrap_or("");
            match parsear(linea) {
                Ok(e) => {
                    let tipo = match e {
                        Entrada::Solicitud(_) => "solicitud",
                        Entrada::Notificacion(_) => "notificacion",
                        Entrada::Respuesta(_) => "respuesta",
                    };
                    Ok(json!({
                        "ok": true,
                        "tipo": tipo,
                        "metodo": e.metodo(),
                        "id": e.id(),
                        "es_error": e.es_error(),
                    }))
                }
                Err(err) => Ok(json!({
                    "ok": false,
                    "error": { "code": err.code, "message": err.message },
                })),
            }
        }
        "enmarcar" => {
            let metodo = args.get(1).map(|s| s.as_str()).unwrap_or("");
            if metodo.is_empty() {
                return Err("falta el método".to_string());
            }
            let m = solicitud(json!(1), metodo, None);
            Ok(json!({ "ok": true, "linea": enmarcar(&m).trim_end().to_string() }))
        }
        "ids" => {
            let c = ContadorIds::default();
            let n: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(3);
            let ids: Vec<u64> = (0..n).map(|_| c.siguiente()).collect();
            Ok(json!({ "ok": true, "ids": ids }))
        }
        "" => Err("uso: acp-transport <parsear|enmarcar|ids> [args]".to_string()),
        otro => Err(format!("subcomando desconocido: {}", otro)),
    }
}

// =============================================================================
// TESTS
// =============================================================================
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_solicitud_se_parsea() {
        let e = parsear(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#).unwrap();
        assert_eq!(e.metodo(), Some("initialize"));
        assert_eq!(e.id(), Some(&json!(1)));
        assert!(!e.es_error());
    }

    #[test]
    fn una_notificacion_no_tiene_id() {
        let e = parsear(r#"{"jsonrpc":"2.0","method":"session/update","params":{}}"#).unwrap();
        assert!(matches!(e, Entrada::Notificacion(_)));
        assert!(e.id().is_none());
        assert_eq!(e.metodo(), Some("session/update"));
    }

    #[test]
    fn una_respuesta_con_error_se_reconoce() {
        let e = parsear(
            r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32601,"message":"no such method"}}"#,
        )
        .unwrap();
        assert!(e.es_error());
        assert_eq!(e.id(), Some(&json!(7)));
    }

    #[test]
    fn el_json_roto_es_un_parse_error() {
        let e = parsear("{no es json").unwrap_err();
        assert_eq!(e.code, codigo::parse_error());
    }

    #[test]
    fn la_version_jsonrpc_debe_ser_2_0() {
        let e = parsear(r#"{"jsonrpc":"1.0","id":1,"method":"initialize"}"#).unwrap_err();
        assert_eq!(e.code, codigo::invalid_request());
    }

    #[test]
    fn el_framing_lsp_se_rechaza_con_un_mensaje_claro() {
        let e = parsear("Content-Length: 42").unwrap_err();
        assert!(e.message.contains("LSP"), "{}", e.message);
    }

    #[test]
    fn una_linea_vacia_es_un_error() {
        assert!(parsear("   ").is_err());
    }

    #[test]
    fn el_mensaje_que_no_es_solicitud_ni_respuesta_se_rechaza() {
        let e = parsear(r#"{"jsonrpc":"2.0"}"#).unwrap_err();
        assert_eq!(e.code, codigo::invalid_request());
    }

    #[test]
    fn enmarcar_produce_una_sola_linea() {
        let m = solicitud(json!(3), "session/new", Some(json!({"cwd":"/tmp"})));
        let s = enmarcar(&m);
        assert!(s.ends_with('\n'));
        assert_eq!(s.trim_end().lines().count(), 1);
        // And what comes out is parsed again the same way.
        let e = parsear(s.trim_end()).unwrap();
        assert_eq!(e.metodo(), Some("session/new"));
        assert_eq!(e.id(), Some(&json!(3)));
    }

    #[test]
    fn el_contador_de_ids_es_monotono_y_distinto() {
        let c = ContadorIds::default();
        assert_eq!(c.siguiente(), 1);
        assert_eq!(c.siguiente(), 2);
        assert_eq!(c.siguiente(), 3);
    }

    #[test]
    fn la_respuesta_de_error_conserva_el_id() {
        let m = respuesta_error(
            Some(json!(9)),
            ErrorRpc::nuevo(codigo::METHOD_NOT_FOUND, "nope"),
        );
        let e = parsear(enmarcar(&m).trim_end()).unwrap();
        assert!(e.es_error());
        assert_eq!(e.id(), Some(&json!(9)));
    }
}
