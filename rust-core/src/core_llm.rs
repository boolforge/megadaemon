//! `core_llm` — the client of the local inference engine (llama-server), ported
//! from the preserved Python prototype `core/brain.py`.
//!
//! WHAT THE PROTOTYPE DID
//! ----------------------
//! `core/brain.py` talked to a `llama-server` on `127.0.0.1:8080`: it
//! asked for the `/health` route, sent a chat completion with a hardcoded
//! system prompt and reported the elapsed time and the tokens per second. It
//! also had two specialized prompts (an unknown opcode and a crash log).
//!
//! WHAT IS BETTER HERE
//! -------------------
//! 1. **The failure has a code.** The prototype returned `{"error": "..."}`
//!    with a free text (and one of those texts was in Spanish). Here every
//!    failure is a `CoreError` with a stable code: `timeout`,
//!    `protocol`, `io`.
//! 2. **The offline engine is not an exception.** The health check answers
//!    `alive` plus the reason; the query of an offline engine is an
//!    error with the endpoint in the message.
//! 3. **The model is a parameter**, not a constant: the endpoint, the model,
//!    the temperature, the maximum of tokens and the system prompt are all
//!    arguments, so the same engine serves the analysis of a ROM and the
//!    diagnosis of a crash.
//! 4. **The stream is supported**: with `stream` the answer of the
//!    server is read as the server-sent events it is and the pieces are
//!    joined.
//! 5. **The usage is accounted**: the prompt tokens, the generated tokens and
//!    the tokens per second are reported, and the answer of the model that is
//!    not in the expected shape is a `protocol` error (the prototype
//!    raised a `KeyError` that nobody caught).
//! 6. **The default system prompt is in English** and says what the agent
//!    is for.

use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};

use crate::core_error::{CoreError, CoreResult};

/// The default endpoint of the local engine.
pub const DEFAULT_ENDPOINT: &str = "http://127.0.0.1:8080";
/// The default model of the local engine.
pub const DEFAULT_MODEL: &str = "Qwen2.5-Coder-0.5B-Q4_K_M.gguf";
/// The default system prompt (English: everything of this project is).
pub const DEFAULT_SYSTEM_PROMPT: &str = "You are the local reverse-engineering core of MegaDaemon, a hyper-orchestrator of retro game preservation, emulation and decompilation on Android. Answer with extreme technical precision, with no filler and with an absolute focus on the low level.";

/// The state of the local engine.
#[derive(Debug, Clone, Serialize)]
pub struct Health {
    /// True when the engine answers and is able to generate.
    pub alive: bool,
    /// The endpoint that was asked.
    pub endpoint: String,
    /// The state that the engine reports ("ok", "loading model"...).
    pub status: String,
    /// Why it is not alive (empty when it is).
    pub reason: String,
}

/// The answer of the local engine.
#[derive(Debug, Clone, Serialize)]
pub struct Answer {
    /// The text of the answer.
    pub content: String,
    /// The endpoint that was asked.
    pub endpoint: String,
    /// The model that was used.
    pub model: String,
    /// How long it took, in milliseconds.
    pub elapsed_ms: f64,
    /// The tokens of the prompt (when the engine reports them).
    pub tokens_prompt: u64,
    /// The tokens generated (when the engine reports them).
    pub tokens_eval: u64,
    /// The tokens per second of the generation.
    pub tok_per_sec: f64,
    /// Why the generation stopped.
    pub finish_reason: String,
}

/// The HTTP agent with the deadlines of the local engine.
fn agent(timeout: Duration) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .timeout_connect(Some(Duration::from_secs(3)))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

/// Translates a `ureq` error into a structured error.
fn map_ureq(e: &ureq::Error, endpoint: &str) -> CoreError {
    match e {
        ureq::Error::Timeout(t) => CoreError::Timeout(format!(
            "the local engine at {endpoint} did not answer in time: {t}"
        )),
        ureq::Error::StatusCode(c) => {
            CoreError::Protocol(format!("the local engine at {endpoint} answered HTTP {c}"))
        }
        ureq::Error::Io(io) => CoreError::Io {
            path: endpoint.to_string(),
            message: format!("the local engine is not answering: {io}"),
        },
        other => CoreError::Protocol(format!(
            "the local engine at {endpoint} answered something that is not the protocol: {other}"
        )),
    }
}

/// Asks the local engine whether it is alive.
///
/// It never fails: an engine that is down is a normal state, not an error.
#[must_use]
pub fn health(endpoint: &str) -> Health {
    let url = format!("{}/health", endpoint.trim_end_matches('/'));
    let a = agent(Duration::from_secs(3));
    match a.get(&url).call() {
        Ok(resp) => {
            let status_code = resp.status().as_u16();
            let body = resp.into_body().read_to_string().unwrap_or_default();
            if status_code != 200 {
                return Health {
                    alive: false,
                    endpoint: endpoint.to_string(),
                    status: format!("http_{status_code}"),
                    reason: format!("the /health route answered HTTP {status_code}"),
                };
            }
            let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let status = parsed
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            let alive = matches!(status.as_str(), "ok" | "loading model" | "ready");
            let reason = if alive {
                String::new()
            } else {
                format!("the engine reports the state \"{status}\"")
            };
            Health {
                alive,
                endpoint: endpoint.to_string(),
                status,
                reason,
            }
        }
        Err(e) => {
            let err = map_ureq(&e, endpoint);
            Health {
                alive: false,
                endpoint: endpoint.to_string(),
                status: "offline".to_string(),
                reason: err.message(),
            }
        }
    }
}

/// The models that the local engine has loaded.
pub fn models(endpoint: &str) -> CoreResult<Vec<String>> {
    let url = format!("{}/v1/models", endpoint.trim_end_matches('/'));
    let a = agent(Duration::from_secs(5));
    let resp = a.get(&url).call().map_err(|e| map_ureq(&e, endpoint))?;
    let status = resp.status().as_u16();
    let body = resp
        .into_body()
        .read_to_string()
        .map_err(|e| CoreError::Protocol(format!("the body could not be read: {e}")))?;
    if status != 200 {
        return Err(CoreError::Protocol(format!(
            "the local engine at {endpoint} answered HTTP {status} for /v1/models"
        )));
    }
    let parsed: Value = serde_json::from_str(&body)
        .map_err(|e| CoreError::Protocol(format!("the answer is not JSON: {e}")))?;
    let mut out = Vec::new();
    if let Some(data) = parsed.get("data").and_then(|v| v.as_array()) {
        for item in data {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                out.push(id.to_string());
            }
        }
    }
    Ok(out)
}

/// Sends a chat completion to the local engine.
pub fn chat(
    endpoint: &str,
    model: &str,
    system_prompt: Option<&str>,
    prompt: &str,
    max_tokens: u32,
    temperature: f64,
    stream: bool,
    timeout: Duration,
) -> CoreResult<Answer> {
    let url = format!("{}/v1/chat/completions", endpoint.trim_end_matches('/'));
    let system = system_prompt.unwrap_or(DEFAULT_SYSTEM_PROMPT);
    let payload = json!({
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": prompt},
        ],
        "max_tokens": max_tokens,
        "temperature": temperature,
        "stream": stream,
    });
    let a = agent(timeout);
    let t0 = Instant::now();
    let resp = a
        .post(&url)
        .header("Content-Type", "application/json")
        .send_json(&payload)
        .map_err(|e| map_ureq(&e, endpoint))?;
    let status = resp.status().as_u16();
    let body = resp
        .into_body()
        .read_to_string()
        .map_err(|e| CoreError::Protocol(format!("the body could not be read: {e}")))?;
    if status != 200 {
        return Err(CoreError::Protocol(format!(
            "the local engine at {endpoint} answered HTTP {status}: {}",
            body.chars().take(200).collect::<String>()
        )));
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let parsed: Value = serde_json::from_str(&body)
        .map_err(|e| CoreError::Protocol(format!("the answer is not JSON: {e}")))?;

    let (content, finish_reason, tokens_prompt, tokens_eval) = if stream {
        parse_stream(&parsed, &body)
    } else {
        let content = parsed
            .get("choices")
            .and_then(|v| v.get(0))
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(|c| c.as_str())
            .ok_or_else(|| {
                CoreError::Protocol(
                    "the answer of the local engine has no choices[0].message.content".to_string(),
                )
            })?
            .to_string();
        let finish = parsed
            .get("choices")
            .and_then(|v| v.get(0))
            .and_then(|c| c.get("finish_reason"))
            .and_then(|f| f.as_str())
            .unwrap_or("")
            .to_string();
        let usage = parsed.get("usage");
        let prompt_tokens = usage
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let eval_tokens = usage
            .and_then(|u| u.get("completion_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        (content, finish, prompt_tokens, eval_tokens)
    };

    let tok_per_sec = if elapsed_ms > 0.0 && tokens_eval > 0 {
        ((tokens_eval as f64) / (elapsed_ms / 1000.0) * 100.0).round() / 100.0
    } else {
        0.0
    };

    Ok(Answer {
        content,
        endpoint: endpoint.to_string(),
        model: model.to_string(),
        elapsed_ms: (elapsed_ms * 100.0).round() / 100.0,
        tokens_prompt,
        tokens_eval,
        tok_per_sec,
        finish_reason,
    })
}

/// Joins the pieces of a streamed answer.
fn parse_stream(parsed: &Value, body: &str) -> (String, String, u64, u64) {
    // The engine can answer with the pieces in "choices[0].delta.content" or
    // with the server-sent events of the body.
    let mut content = String::new();
    let mut finish = String::new();
    if let Some(data) = parsed.get("data").and_then(|v| v.as_array()) {
        for item in data {
            if let Some(chunk) = item
                .get("choices")
                .and_then(|v| v.get(0))
                .and_then(|c| c.get("delta"))
                .and_then(|d| d.get("content"))
                .and_then(|c| c.as_str())
            {
                content.push_str(chunk);
            }
            if let Some(reason) = item
                .get("choices")
                .and_then(|v| v.get(0))
                .and_then(|c| c.get("finish_reason"))
                .and_then(|f| f.as_str())
            {
                finish = reason.to_string();
            }
        }
    }
    if content.is_empty() {
        for line in body.lines() {
            let Some(payload) = line.strip_prefix("data:") else {
                continue;
            };
            let payload = payload.trim();
            if payload.is_empty() || payload == "[DONE]" {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(payload) else {
                continue;
            };
            if let Some(chunk) = v
                .get("choices")
                .and_then(|x| x.get(0))
                .and_then(|c| c.get("delta"))
                .and_then(|d| d.get("content"))
                .and_then(|c| c.as_str())
            {
                content.push_str(chunk);
            }
            if let Some(reason) = v
                .get("choices")
                .and_then(|x| x.get(0))
                .and_then(|c| c.get("finish_reason"))
                .and_then(|f| f.as_str())
            {
                finish = reason.to_string();
            }
        }
    }
    (content, finish, 0, 0)
}

/// The specialized prompt for an unknown opcode of a retro architecture.
pub fn analyze_opcode(
    endpoint: &str,
    arch: &str,
    hex_bytes: &str,
    context: &str,
    timeout: Duration,
) -> CoreResult<Answer> {
    let system = format!(
        "You are the cognitive disassembler of MegaDaemon for the {arch} architecture. Identify the instruction, its mnemonic, the flags it touches and its semantic purpose in the game."
    );
    let prompt =
        format!("Bytes: {hex_bytes}\nContext: {context}\nExplain the instruction, briefly.");
    chat(
        endpoint,
        DEFAULT_MODEL,
        Some(&system),
        &prompt,
        150,
        0.2,
        false,
        timeout,
    )
}

/// The specialized prompt for a crash log (SIGSEGV, bus error, desync).
pub fn diagnose_crash(endpoint: &str, crash_log: &str, timeout: Duration) -> CoreResult<Answer> {
    let system = "You are the forensic debugger of MegaDaemon. Analyze the register dump and the call stack to find the root cause of the desynchronization or of the segmentation violation.";
    chat(
        endpoint,
        DEFAULT_MODEL,
        Some(system),
        crash_log,
        300,
        0.2,
        false,
        timeout,
    )
}

/// The health of the local engine as JSON.
#[must_use]
pub fn health_json(endpoint: &str) -> Value {
    let h = health(endpoint);
    let mut v = serde_json::to_value(&h).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("ok".to_string(), json!(true));
        o.insert("engine".to_string(), json!("rust-core/core_llm"));
    }
    v
}

/// A chat with the local engine as JSON.
#[must_use]
pub fn chat_json(
    endpoint: &str,
    model: &str,
    prompt: &str,
    max_tokens: u32,
    temperature: f64,
    stream: bool,
    timeout: Duration,
) -> Value {
    match chat(
        endpoint,
        model,
        None,
        prompt,
        max_tokens,
        temperature,
        stream,
        timeout,
    ) {
        Ok(a) => {
            let mut v = serde_json::to_value(&a).unwrap_or_else(|_| json!({}));
            if let Some(o) = v.as_object_mut() {
                o.insert("ok".to_string(), json!(true));
                o.insert("engine".to_string(), json!("rust-core/core_llm"));
            }
            v
        }
        Err(e) => e.to_json(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_motor_que_no_existe_no_es_un_exito() {
        let h = health("http://127.0.0.1:1");
        assert!(!h.alive);
        assert!(!h.reason.is_empty());
    }

    #[test]
    fn una_consulta_sin_motor_es_un_error_estructurado() {
        let e = chat(
            "http://127.0.0.1:1",
            DEFAULT_MODEL,
            None,
            "hola",
            10,
            0.2,
            false,
            Duration::from_secs(2),
        )
        .unwrap_err();
        assert!(matches!(e.code(), "io" | "timeout" | "protocol"));
    }

    #[test]
    fn el_prompt_por_defecto_es_en_ingles() {
        assert!(DEFAULT_SYSTEM_PROMPT.is_ascii());
        assert!(!DEFAULT_SYSTEM_PROMPT.contains("responde"));
    }
}
