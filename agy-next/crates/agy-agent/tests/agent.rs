//! The agent: the payload, the endpoint and the loop.
//!
//! The judge is independent: the payloads are validated with the strict
//! reader of the testkit (the parser of the workspace does not certify the
//! payloads of the workspace).

use agy_agent::{build_endpoint, build_request_body, run_agent, AgentConfig, Provider};
use agy_testkit::{check, json_valid};

/// A configuration of a provider (without touching the environment).
fn config(provider: Provider) -> AgentConfig {
    AgentConfig {
        provider,
        model: "model-x".to_string(),
        base_url: "https://example.invalid/v1/".to_string(),
        api_key: "secret-key-123".to_string(),
        max_turns: 2,
        dry_run: true,
    }
}

/// The payload of the Gemini is a valid JSON, whatever the prompt is.
#[test]
fn the_payload_of_the_gemini_is_a_valid_json() {
    check(1000, |rng, _| {
        let prompt = rng.string(64);
        let system = rng.string(32);
        let body = build_request_body(&config(Provider::Gemini), &system, &prompt);
        if !json_valid(&body) {
            return Err(format!("the payload is not valid JSON: {body}"));
        }
        Ok(())
    });
}

/// The payload of the OpenAI is a valid JSON, whatever the prompt is.
#[test]
fn the_payload_of_the_openai_is_a_valid_json() {
    check(1000, |rng, _| {
        let prompt = rng.string(64);
        let system = rng.string(32);
        let body = build_request_body(&config(Provider::OpenAi), &system, &prompt);
        if !json_valid(&body) {
            return Err(format!("the payload is not valid JSON: {body}"));
        }
        Ok(())
    });
}

/// The prompt cannot break the payload (a quote, a newline, a control
/// character).
#[test]
fn the_prompt_cannot_break_the_payload() {
    let nasty = "he said \"hello\"\n\tand left \\u{1}";
    let body = build_request_body(&config(Provider::OpenAi), nasty, nasty);
    assert!(json_valid(&body), "the payload is not valid JSON: {body}");
    assert!(
        body.contains("hello"),
        "the prompt is not in the payload: {body}"
    );
}

/// The endpoint NEVER carries the key: the key is a header, not a URL (the
/// URL is visible in the list of the processes).
#[test]
fn the_endpoint_does_not_carry_the_key() {
    let cfg = config(Provider::Gemini);
    let endpoint = build_endpoint(&cfg);
    assert!(
        !endpoint.contains(&cfg.api_key),
        "the key is in the endpoint (it is visible in the processes): {endpoint}"
    );
    assert!(endpoint.ends_with(":generateContent"), "{endpoint}");
    assert!(
        endpoint.starts_with("https://example.invalid/v1/models/"),
        "{endpoint}"
    );
}

/// The endpoint of the OpenAI is the chat completions.
#[test]
fn the_endpoint_of_the_openai() {
    let endpoint = build_endpoint(&config(Provider::OpenAi));
    assert!(endpoint.ends_with("/chat/completions"), "{endpoint}");
    assert!(!endpoint.contains("secret-key-123"), "{endpoint}");
}

/// The dry run of the two providers works (and it does not touch the
/// network).
#[test]
fn the_dry_run_of_the_two_providers() {
    let gemini = run_agent(&config(Provider::Gemini), "hello").expect("the dry run must work");
    assert!(
        json_valid(&gemini),
        "the dry run is not valid JSON: {gemini}"
    );
    assert!(gemini.contains("\"mcp_probe_ok\":true"), "{gemini}");
    let openai = run_agent(&config(Provider::OpenAi), "hello").expect("the dry run must work");
    assert!(openai.contains("\"provider\":\"OpenAi\""), "{openai}");
}

/// Without a key the agent says so (it does not fail in silence).
#[test]
fn without_a_key_the_agent_says_so() {
    let mut cfg = config(Provider::Gemini);
    cfg.dry_run = false;
    cfg.api_key = String::new();
    let error = run_agent(&cfg, "hello").expect_err("the agent must fail without a key");
    assert!(error.contains("API key"), "{error}");
}

/// The call of a tool is detected even when the model wraps it in a fence
/// (the models do that).
#[test]
fn the_call_of_a_tool_is_detected_inside_a_fence() {
    let text = "```json\n{\"tool\":\"sys_info\",\"arguments\":{}}\n```";
    assert!(
        agy_agent::looks_like_a_tool_call(text),
        "the call of the tool inside a fence was not detected"
    );
    assert!(agy_agent::looks_like_a_tool_call(
        r#"{"tool":"sys_info","arguments":{}}"#
    ));
    assert!(!agy_agent::looks_like_a_tool_call("the answer is 42"));
    assert!(!agy_agent::looks_like_a_tool_call(""));
}

/// The agent extracts the name of the tool and its arguments.
#[test]
fn the_agent_extracts_the_tool_and_its_arguments() {
    let text = r#"```json
{"tool":"read_file","arguments":{"path":"/tmp/x"}}
```"#;
    let (tool, args) = agy_agent::read_tool_call(text).expect("the call must be read");
    assert_eq!(tool, "read_file");
    assert!(args.contains("/tmp/x"), "{args}");
}
