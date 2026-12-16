//! Clean-room Gemini API & OpenAI-compatible multi-turn Rust agent loop.
//! Zero external crates — uses native TLS via `curl` and dispatches tools via `agy-mcp`.

use agy_core::{json_escape, json_get_raw};
use std::env;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Gemini,
    OpenAi,
}

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub provider: Provider,
    pub model: String,
    pub base_url: String,
    pub api_key: String,
    pub max_turns: usize,
    pub dry_run: bool,
}

impl AgentConfig {
    pub fn for_provider(provider: Provider) -> Self {
        match provider {
            Provider::Gemini => Self {
                provider,
                model: env::var("AGY_MODEL").unwrap_or_else(|_| "gemini-2.5-flash".into()),
                base_url: env::var("GEMINI_BASE_URL")
                    .unwrap_or_else(|_| "https://generativelanguage.googleapis.com/v1beta".into()),
                api_key: env::var("GEMINI_API_KEY").unwrap_or_default(),
                max_turns: 6,
                dry_run: false,
            },
            Provider::OpenAi => Self {
                provider,
                model: env::var("AGY_MODEL").unwrap_or_else(|_| "gpt-4o-mini".into()),
                base_url: env::var("OPENAI_BASE_URL")
                    .unwrap_or_else(|_| "https://api.openai.com/v1".into()),
                api_key: env::var("OPENAI_API_KEY").unwrap_or_default(),
                max_turns: 6,
                dry_run: false,
            },
        }
    }
}

pub fn build_request_body(cfg: &AgentConfig, system_prompt: &str, user_prompt: &str) -> String {
    match cfg.provider {
        Provider::Gemini => format!(
            "{{\"systemInstruction\":{{\"parts\":[{{\"text\":{}}}]}},\"contents\":[{{\"role\":\"user\",\"parts\":[{{\"text\":{}}}]}}]}}",
            json_escape(system_prompt),
            json_escape(user_prompt)
        ),
        Provider::OpenAi => format!(
            "{{\"model\":{},\"messages\":[{{\"role\":\"system\",\"content\":{}}},{{\"role\":\"user\",\"content\":{}}}]}}",
            json_escape(&cfg.model),
            json_escape(system_prompt),
            json_escape(user_prompt)
        ),
    }
}

/// The endpoint of the provider.
///
/// MEASURED (2026-12-16): the key used to travel IN THE URL, and the URL is
/// visible in the list of the processes of the machine.  The key is a header
/// now (`x-goog-api-key`), and the endpoint never carries it.
pub fn build_endpoint(cfg: &AgentConfig) -> String {
    match cfg.provider {
        Provider::Gemini => format!(
            "{}/models/{}:generateContent",
            cfg.base_url.trim_end_matches('/'),
            cfg.model
        ),
        Provider::OpenAi => format!("{}/chat/completions", cfg.base_url.trim_end_matches('/')),
    }
}

/// Whether the text of the model is a call of a local tool.
///
/// The models wrap the call in a fence ("```json ... ```"), and the call was
/// not detected there (MEASURED: the agent returned the fence to the user
/// instead of running the tool).
pub fn looks_like_a_tool_call(text: &str) -> bool {
    match first_object(text) {
        Some(object) => json_get_raw(object, "tool").is_some(),
        None => false,
    }
}

/// The name of the tool and its arguments, when the text of the model is a
/// call of a tool.
pub fn read_tool_call(text: &str) -> Option<(String, String)> {
    let object = first_object(text)?;
    let tool = json_get_raw(object, "tool")?.to_string();
    let args = json_get_raw(object, "arguments")
        .unwrap_or("{}")
        .to_string();
    Some((tool, args))
}

/// The first JSON object of the text (it skips the fence and the prose).
fn first_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    Some(&text[start..])
}

/// Runs the clean-room agent loop. If `cfg.dry_run` is true, validates payload
/// construction and local MCP tool dispatch without making network calls.
pub fn run_agent(cfg: &AgentConfig, prompt: &str) -> Result<String, String> {
    let system_prompt = "You are agy-next, a fast native ARM64 Rust coding agent. \
        If you need a local tool, reply with a single JSON line: \
        {\"tool\":\"sys_info|read_file|run_cmd|audit_dir\",\"arguments\":{...}}";

    let mut current_prompt = prompt.to_string();

    for turn in 1..=cfg.max_turns {
        let body = build_request_body(cfg, system_prompt, &current_prompt);
        let endpoint = build_endpoint(cfg);

        if cfg.dry_run {
            let mcp_probe = agy_mcp::handle_request(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"sys_info","arguments":{}}}"#,
            )
            .unwrap_or_default();
            return Ok(format!(
                "{{\"mode\":\"dry_run\",\"provider\":\"{:?}\",\"model\":{},\"turn\":{},\"payload_bytes\":{},\"mcp_probe_ok\":{}}}",
                cfg.provider,
                json_escape(&cfg.model),
                turn,
                body.len(),
                mcp_probe.contains("aarch64") || mcp_probe.contains("arch")
            ));
        }

        if cfg.api_key.is_empty() {
            return Err(
                "Missing API key (set GEMINI_API_KEY or OPENAI_API_KEY, or pass --dry-run)".into(),
            );
        }

        let mut cmd = Command::new("curl");
        cmd.arg("-fsSL")
            .arg("-X")
            .arg("POST")
            .arg("-H")
            .arg("Content-Type: application/json");
        if cfg.provider == Provider::OpenAi {
            cmd.arg("-H")
                .arg(format!("Authorization: Bearer {}", cfg.api_key));
        } else {
            // The key is a HEADER: the URL is visible in the processes.
            cmd.arg("-H")
                .arg(format!("x-goog-api-key: {}", cfg.api_key));
        }
        cmd.arg("-d").arg(&body).arg(&endpoint);

        let out = cmd
            .output()
            .map_err(|e| format!("failed to invoke curl: {}", e))?;
        if !out.status.success() {
            return Err(format!(
                "API HTTP error: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let resp = String::from_utf8_lossy(&out.stdout).into_owned();
        let text = match cfg.provider {
            Provider::Gemini => json_get_raw(&resp, "text").unwrap_or(&resp).to_string(),
            Provider::OpenAi => json_get_raw(&resp, "content").unwrap_or(&resp).to_string(),
        };

        // Check if the model requested a local MCP tool call (the models
        // wrap it in a fence).
        if let Some((tool, args)) = read_tool_call(&text) {
            let rpc = format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"tools/call\",\"params\":{{\"name\":{},\"arguments\":{}}}}}",
                turn,
                json_escape(&tool),
                args
            );
            let tool_out = agy_mcp::handle_request(&rpc).unwrap_or_default();
            current_prompt = format!(
                "Previous request: {}\nTool '{}' returned: {}\nProvide the final answer.",
                prompt, tool, tool_out
            );
            continue;
        }

        return Ok(text);
    }

    Err("Agent reached max_turns without a final response".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gemini_and_openai_dry_run() {
        let mut g = AgentConfig::for_provider(Provider::Gemini);
        g.dry_run = true;
        let out_g = run_agent(&g, "hello").expect("gemini dry run");
        assert!(out_g.contains("\"mcp_probe_ok\":true"));

        let mut o = AgentConfig::for_provider(Provider::OpenAi);
        o.dry_run = true;
        let out_o = run_agent(&o, "hello").expect("openai dry run");
        assert!(out_o.contains("\"provider\":\"OpenAi\""));
    }
}
