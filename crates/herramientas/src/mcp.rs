// ! The MCP client of the phone, over HTTP.
//!
//! WHY IT IS HERE
//! --------------
//! The phone has NO `curl` and NO `wget`: the only way to run a command on
//! it is the MCP of the daemon (`tools/call` with `root_exec`).  The shell
//! scripts did it with three inline `python3` heredocs; here it is native
//! (the JSON is built and read with the JSON of the crate).
//!
//! THE BODY OF THE REQUEST
//! -----------------------
//! MEASURED (2026-11-22): Linux caps every ARGUMENT at 128 KB, so a command
//! of ~110 KB (the base64 of a chunk of a binary) CANNOT travel in the argv
//! of `curl`: it goes in a FILE and `curl` reads it with `--data-binary
//! @file`.  The HTTP body itself has no such limit.
//!
//! THE SECRETS
//! ------------
//! The API key and the session token travel in the BODY or in a header of
//! the 0600 config file of `curl`: never in the argv of a process (it would
//! be visible in `ps`).

use crate::json::Json;
use crate::net::{self, Reply};

/// The timeout of the exchange of the session (the same as the shell).
pub const TIMEOUT_SESION: u64 = 25;

/// The timeout of a call of a tool (the shell used 180 s for `root_exec`).
pub const TIMEOUT_TOOL: u64 = 180;

/// Redeems the API key for a session token.
///
/// The daemon answers with `auth_token` or with `token` (the two scripts of
/// the shell used one each): this returns the first one that is not empty.
pub fn canjear_sesion(url_base: &str, api_key: &str, timeout_s: u64) -> Result<String, String> {
    canjear(url_base, api_key, timeout_s, true)
}

/// Redeems the API key for a session token that answers in `token`.
///
/// The script `swift_extract.sh` read ONLY the field `token`: this keeps
/// that behavior (and not the tolerant one of the other scripts).
pub fn canjear_sesion_token(url_base: &str, api_key: &str, timeout_s: u64) -> Result<String, String> {
    canjear(url_base, api_key, timeout_s, false)
}

/// The exchange of the session.
fn canjear(
    url_base: &str,
    api_key: &str,
    timeout_s: u64,
    tolerante: bool,
) -> Result<String, String> {
    let url = format!("{}/api/session/exchange", url_base.trim_end_matches('/'));
    let cuerpo = Json::Obj(vec![("api_key".to_string(), Json::s(api_key))]).compacto();
    let cabeceras = vec![("Content-Type".to_string(), "application/json".to_string())];
    let r: Reply = net::post_completo(&url, &cuerpo, &cabeceras, timeout_s);
    if r.code == 0 {
        return Err("no hay conexión con el móvil".to_string());
    }
    let v = crate::json::leer(&r.body).ok_or("respuesta no JSON".to_string())?;
    let campos: &[&str] = if tolerante {
        &["auth_token", "token"]
    } else {
        &["token"]
    };
    for campo in campos {
        if let Some(t) = crate::json::texto_de_valor(&v, campo) {
            if !t.is_empty() {
                return Ok(t);
            }
        }
    }
    Err("el móvil no devolvió token de sesión".to_string())
}

/// Calls a tool of the MCP and returns the RAW answer.
///
/// The `arguments` are a JSON VALUE (an object): the daemon expects the
/// object itself in `params.arguments`, not its text.
pub fn tools_call(
    url_base: &str,
    token: &str,
    api_key: Option<&str>,
    herramienta: &str,
    argumentos: &Json,
    timeout_s: u64,
) -> Result<String, String> {
    let url = format!("{}/mcp", url_base.trim_end_matches('/'));
    let params = Json::Obj(vec![
        ("name".to_string(), Json::s(herramienta)),
        ("arguments".to_string(), argumentos.clone()),
    ]);
    let rpc = Json::Obj(vec![
        ("jsonrpc".to_string(), Json::s("2.0")),
        ("id".to_string(), Json::Int(1)),
        ("method".to_string(), Json::s("tools/call")),
        ("params".to_string(), params),
    ])
    .compacto();
    let mut cabeceras = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    if let Some(k) = api_key {
        cabeceras.push(("X-API-Key".to_string(), k.to_string()));
        cabeceras.push(("X-Seere-Auth-Token".to_string(), token.to_string()));
    }
    let r = net::post_completo(&url, &rpc, &cabeceras, timeout_s);
    if r.code == 0 {
        return Err("no hay conexión con el móvil".to_string());
    }
    if r.code != 200 {
        return Err(format!("la llamada devolvió HTTP {}", r.code));
    }
    Ok(r.body)
}

/// Calls a tool of the MCP with a body that is TOO BIG for the argv.
///
/// The body travels in a file (0600) that `curl` reads with `--data-binary
/// @file`: this is the path of the upload of a binary to the phone.
pub fn tools_call_fichero(
    url_base: &str,
    token: &str,
    api_key: Option<&str>,
    cuerpo_fichero: &std::path::Path,
    timeout_s: u64,
) -> Result<String, String> {
    let url = format!("{}/mcp", url_base.trim_end_matches('/'));
    let mut cabeceras = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    if let Some(k) = api_key {
        cabeceras.push(("X-API-Key".to_string(), k.to_string()));
        cabeceras.push(("X-Seere-Auth-Token".to_string(), token.to_string()));
    }
    let r = net::post_fichero(&url, cuerpo_fichero, &cabeceras, timeout_s);
    if r.code == 0 {
        return Err("no hay conexión con el móvil".to_string());
    }
    if r.code != 200 {
        return Err(format!("la llamada devolvió HTTP {}", r.code));
    }
    Ok(r.body)
}

/// The `stdout` of the answer of an MCP tool.
///
/// The daemon answers in three shapes and the native code accepts all of
/// them (the shell of `swift_extract.sh` only read one of them):
///
/// 1. `result.structuredContent.result.stdout`;
/// 2. `result.result.stdout`;
/// 3. `result.stdout`;
/// 4. `result.content[0].text`: the JSON of the answer, serialized inside.
pub fn stdout_de(respuesta: &str) -> Option<String> {
    let v = crate::json::leer(respuesta)?;
    stdout_de_valor(&v)
}

/// The `stdout` of a parsed answer.
fn stdout_de_valor(v: &crate::json::Valor) -> Option<String> {
    use crate::json::Valor;
    match v {
        Valor::Obj(_m) => {
            let r = crate::json::valor_de(v, "result")?;
            // 1) structuredContent.result.stdout
            if let Some(sc) = crate::json::valor_de(r, "structuredContent") {
                let inner = crate::json::valor_de(sc, "result").unwrap_or(sc);
                if let Some(s) = crate::json::texto_de_valor(inner, "stdout") {
                    return Some(s);
                }
            }
            // 2) result.result.stdout
            if let Some(inner) = crate::json::valor_de(r, "result") {
                if let Some(s) = crate::json::texto_de_valor(inner, "stdout") {
                    return Some(s);
                }
            }
            // 3) result.stdout
            if let Some(s) = crate::json::texto_de_valor(r, "stdout") {
                return Some(s);
            }
            // 4) result.content[0].text (the JSON of the answer, inside)
            if let Some(Valor::Lista(cont)) = crate::json::valor_de(r, "content") {
                for c in cont {
                    let Some(txt) = crate::json::texto_de_valor(&c, "text") else {
                        continue;
                    };
                    if let Some(inner) = crate::json::leer(&txt) {
                        if let Some(s) = stdout_de_valor(&inner) {
                            return Some(s);
                        }
                        if let Some(s) = crate::json::texto_de_valor(&inner, "stdout") {
                            return Some(s);
                        }
                    }
                }
            }
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_stdout_de_la_forma_directa() {
        let r = "{\"result\":{\"stdout\":\"hola\"}}";
        assert_eq!(stdout_de(r).as_deref(), Some("hola"));
    }

    #[test]
    fn el_stdout_de_la_forma_anidada() {
        let r = "{\"result\":{\"result\":{\"stdout\":\"hola\"}}}";
        assert_eq!(stdout_de(r).as_deref(), Some("hola"));
    }

    #[test]
    fn el_stdout_de_la_forma_serializada() {
        let r = "{\"result\":{\"content\":[{\"text\":\"{\\\"result\\\":{\\\"stdout\\\":\\\"hola\\\"}}\"}]}}";
        assert_eq!(stdout_de(r).as_deref(), Some("hola"));
    }

    #[test]
    fn una_respuesta_que_no_es_json_no_tiene_stdout() {
        assert_eq!(stdout_de("not json"), None);
    }
}
