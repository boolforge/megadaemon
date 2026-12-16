//! Clean-room native MCP (Model Context Protocol) JSON-RPC 2.0 server over stdio.

use agy_core::{json_escape, json_get_raw, run_shell, HostTelemetry, RepoAudit};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;

pub fn handle_request(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let id = json_get_raw(trimmed, "id").unwrap_or("null");
    let method = json_get_raw(trimmed, "method").unwrap_or("");

    let result = match method {
        "initialize" => {
            r#"{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"agy-next-mcp","version":"0.1.0"}}"#.to_string()
        }
        "notifications/initialized" => return None,
        "tools/list" => {
            r#"{"tools":[{"name":"sys_info","description":"Return Android/Linux ARM64 host telemetry"},{"name":"read_file","description":"Read a UTF-8 file from disk"},{"name":"run_cmd","description":"Execute a shell command natively"},{"name":"audit_dir","description":"Audit a repository or runtime directory"}]}"#.to_string()
        }
        "tools/call" => {
            let params = json_get_raw(trimmed, "params").unwrap_or("{}");
            let tool_name = json_get_raw(params, "name").unwrap_or("");
            let args = json_get_raw(params, "arguments").unwrap_or("{}");
            dispatch_tool(tool_name, args)
        }
        _ => {
            return Some(format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32601,\"message\":{}}}}}",
                id,
                json_escape(&format!("Method not found: {}", method))
            ));
        }
    };

    Some(format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
        id, result
    ))
}

fn dispatch_tool(name: &str, args: &str) -> String {
    let text = match name {
        "sys_info" => HostTelemetry::collect().to_json(),
        "read_file" => {
            let path = json_get_raw(args, "path").unwrap_or("");
            fs::read_to_string(path).unwrap_or_else(|e| format!("error: {}", e))
        }
        "run_cmd" => {
            let cmd = json_get_raw(args, "cmd").unwrap_or("");
            match run_shell(cmd, None) {
                Ok(r) => format!(
                    "{{\"exit_code\":{},\"duration_ms\":{},\"stdout\":{},\"stderr\":{}}}",
                    r.exit_code,
                    r.duration_ms,
                    json_escape(&r.stdout),
                    json_escape(&r.stderr)
                ),
                Err(e) => format!("error: {}", e),
            }
        }
        "audit_dir" => {
            let path = json_get_raw(args, "path").unwrap_or(".");
            RepoAudit::scan(path, Path::new(path)).to_json()
        }
        _ => format!("unknown tool: {}", name),
    };

    format!(
        "{{\"content\":[{{\"type\":\"text\",\"text\":{}}}]}}",
        json_escape(&text)
    )
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mcp_initialize_and_tools() {
        let init = handle_request(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
            .expect("response");
        assert!(init.contains("agy-next-mcp"));

        let list = handle_request(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .expect("response");
        assert!(list.contains("sys_info"));

        let call = handle_request(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"sys_info","arguments":{}}}"#,
        )
        .expect("response");
        assert!(call.contains("arch"));
    }
}
