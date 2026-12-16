//! Clean-room native MCP (Model Context Protocol) JSON-RPC 2.0 server over stdio.
//!
//! WHAT IT IS: the four tools of the native host (`sys_info`, `read_file`,
//! `run_cmd`, `audit_dir`) served with the JSON-RPC 2.0 of the protocol:
//! the ids come back the way they came, the notifications get no answer, the
//! malformed lines get a parse error and the tools that touch the machine
//! respect the policy of the daemon (the sandbox and the confirmation).

use agy_core::{
    json_escape, json_get_raw, json_get_value_raw, json_has_key, run_shell, HostTelemetry,
    RepoAudit,
};
use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

/// The answer to a request that is not a request (the id is null).
fn error_response(id: &str, code: i32, message: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{},\"message\":{}}}}}",
        id,
        code,
        json_escape(message)
    )
}

/// The id of the request, written back the way it came.
///
/// MEASURED (2026-12-16): the id used to be copied RAW, and an id that is a
/// STRING produced an answer that was not JSON at all (`"id":abc`).  The raw
/// value is used now: a string keeps its quotes (and its escapes), a number
/// and null are copied.
fn id_of(request: &str) -> String {
    match json_get_value_raw(request, "id") {
        None => "null".to_string(),
        Some(raw) => {
            let text = raw.trim();
            if text.starts_with('"') || text.parse::<f64>().is_ok() {
                text.to_string()
            } else {
                json_escape(text)
            }
        }
    }
}

/// The root of the sandbox: a path outside it is not read.
///
/// MEASURED (2026-12-16): `read_file` read ANY file of the machine (the
/// shadow of the phone included).  The policy of the daemon is the same one
/// that the main repository applies to its own endpoints: the paths that are
/// outside the sandbox are refused.
fn sandbox_root() -> PathBuf {
    env::var("AGY_SANDBOX")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from("/")))
}

/// Whether a path is inside the sandbox.
fn inside_sandbox(path: &Path) -> bool {
    let root = sandbox_root();
    let root = root.canonicalize().unwrap_or(root);
    let target = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    target.starts_with(&root)
}

/// Answers one line of the protocol.
///
/// It returns `None` when the line does not deserve an answer: an empty
/// line and a NOTIFICATION (a request without an id).
pub fn handle_request(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        // It is not even a JSON object (or it is broken): the protocol says
        // parse error.
        return Some(error_response(
            "null",
            -32700,
            "Parse error: the line is not a JSON object",
        ));
    }

    let id = id_of(trimmed);
    let method = json_get_raw(trimmed, "method").unwrap_or("").to_string();
    if method.is_empty() {
        return Some(error_response(
            &id,
            -32600,
            "Invalid Request: the method is missing",
        ));
    }
    if !json_has_key(trimmed, "id") {
        // A NOTIFICATION: the protocol says that it never gets an answer.
        return None;
    }

    let result = match method.as_str() {
        "initialize" => {
            r#"{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"agy-next-mcp","version":"0.1.0"}}"#.to_string()
        }
        "tools/list" => {
            r#"{"tools":[{"name":"sys_info","description":"Return Android/Linux ARM64 host telemetry"},{"name":"read_file","description":"Read a UTF-8 file from disk (inside the sandbox)"},{"name":"run_cmd","description":"Execute a shell command natively (it needs confirm=true)"},{"name":"audit_dir","description":"Audit a repository or runtime directory"}]}"#.to_string()
        }
        "tools/call" => {
            let params = json_get_raw(trimmed, "params").unwrap_or("{}");
            let tool_name = json_get_raw(params, "name").unwrap_or("").to_string();
            let args = json_get_raw(params, "arguments").unwrap_or("{}");
            if tool_name.is_empty() {
                return Some(error_response(&id, -32602, "Invalid params: the name of the tool is missing"));
            }
            match dispatch_tool(&tool_name, args) {
                Some(text) => {
                    format!(
                        "{{\"content\":[{{\"type\":\"text\",\"text\":{}}}]}}",
                        json_escape(&text)
                    )
                }
                None => {
                    return Some(error_response(
                        &id,
                        -32602,
                        &format!("Invalid params: unknown tool: {tool_name}"),
                    ));
                }
            }
        }
        other => {
            return Some(error_response(
                &id,
                -32601,
                &format!("Method not found: {other}"),
            ));
        }
    };

    Some(format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
        id, result
    ))
}

/// Runs a tool. `None` means that the tool does not exist.
fn dispatch_tool(name: &str, args: &str) -> Option<String> {
    let text = match name {
        "sys_info" => HostTelemetry::collect().to_json(),
        "read_file" => {
            let path = json_get_raw(args, "path").unwrap_or("");
            if path.is_empty() {
                return Some("error: the path is missing".to_string());
            }
            let candidate = Path::new(path);
            if !inside_sandbox(candidate) {
                return Some(format!(
                    "error: the path is outside the sandbox ({}): {}",
                    sandbox_root().display(),
                    path
                ));
            }
            fs::read_to_string(candidate).unwrap_or_else(|e| format!("error: {e}"))
        }
        "run_cmd" => {
            let cmd = json_get_raw(args, "cmd").unwrap_or("");
            let confirmed = json_get_raw(args, "confirm")
                .map(|v| v.trim() == "true")
                .unwrap_or(false);
            if !confirmed {
                // The policy of the daemon: a command that touches the machine
                // needs the explicit confirmation of the caller.
                return Some("error: needs_confirm: the command needs confirm=true".to_string());
            }
            match run_shell(cmd, None) {
                Ok(r) => format!(
                    "{{\"exit_code\":{},\"duration_ms\":{},\"stdout\":{},\"stderr\":{}}}",
                    r.exit_code,
                    r.duration_ms,
                    json_escape(&r.stdout),
                    json_escape(&r.stderr)
                ),
                Err(e) => format!("error: {e}"),
            }
        }
        "audit_dir" => {
            let path = json_get_raw(args, "path").unwrap_or(".");
            RepoAudit::scan(path, Path::new(path)).to_json()
        }
        _ => return None,
    };
    Some(text)
}

/// The server of stdio: one line in, one line out.
pub fn serve_stdio() -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if let Some(resp) = handle_request(&line) {
            writeln!(stdout, "{}", resp)?;
            stdout.flush()?;
        }
    }
    Ok(())
}
