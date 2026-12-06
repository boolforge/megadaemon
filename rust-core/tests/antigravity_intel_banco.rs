//! DEEP BANK of the Antigravity **intel** layer (`antigravity_intel`).
//!
//! What is exercised here (everything is PURE: no network, no device, no
//! file of the phone):
//!
//!   * the parsers of the client files (`mcp_config.json`, `config.json`,
//!     `daemon/tasks.json`, `custom_models.json`);
//!   * the redaction of the secrets and the fingerprints (sha16/sha256);
//!   * the map of the Antigravity providers to the ones MegaDaemon already
//!     has (the "do not duplicate" rule);
//!   * the projections to the mesh board and to the `service_bus`;
//!   * the inventory of a REAL installation built on a temporary tree (the
//!     scanner takes the root as an argument: it never looks for it).
//!
//! MEASURED (2026-11-20/22, the phone of the boss): the values of the
//! credentials NEVER travel: only the name of the field, its length and a
//! sha16. Every test below pins that.

use megadaemon_core::antigravity_intel as intel;
use serde_json::json;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn tmp_root(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("agy-intel-banco-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn write(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, body).unwrap();
}

// ---------------------------------------------------------------------------
// 1. The redaction and the fingerprints
// ---------------------------------------------------------------------------

#[test]
fn the_redaction_keeps_only_the_head_and_the_tail() {
    let s = intel::redact_secret("sk-or-v1-0123456789abcdef");
    // The first six and the last four characters travel; the middle NEVER.
    assert!(s.starts_with("sk-or-"), "the head travels: {s}");
    assert!(s.ends_with("(len=25)"), "the length travels: {s}");
    assert!(
        !s.contains("0123456789"),
        "the middle must not survive: {s}"
    );
}

#[test]
fn a_short_secret_is_hidden_completely() {
    assert_eq!(intel::redact_secret(""), "");
    assert_eq!(intel::redact_secret("corto"), "<oculto:5>");
    // The boundary: twelve characters is still hidden.
    assert_eq!(intel::redact_secret("012345678901"), "<oculto:12>");
}

#[test]
fn the_redaction_counts_characters_and_not_bytes() {
    // Twenty characters of multi-byte text: the length is twenty, not forty.
    // Twenty characters, each of them two bytes: the length is twenty.
    let s = intel::redact_secret(&"\u{00e1}".repeat(20));
    assert!(s.contains("(len=20)"), "characters, not bytes: {s}");
}

#[test]
fn the_fingerprint_is_the_head_of_the_sha256() {
    let full = intel::sha256_hex(b"abc");
    assert_eq!(full.len(), 64, "a sha256 is 64 hex digits");
    assert_eq!(
        full,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(intel::sha16(b"abc"), &full[..16]);
    assert_eq!(intel::sha16(b"abc").len(), 16);
}

#[test]
fn the_fingerprint_of_the_empty_input_is_stable() {
    assert_eq!(
        intel::sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(intel::sha16(b""), "e3b0c44298fc1c14");
    // The same input, the same fingerprint; a different one, a different one.
    assert_eq!(intel::sha16(b"lo mismo"), intel::sha16(b"lo mismo"));
    assert_ne!(intel::sha16(b"lo mismo"), intel::sha16(b"otra cosa"));
}

// ---------------------------------------------------------------------------
// 2. The parser of mcp_config.json
// ---------------------------------------------------------------------------

#[test]
fn the_mcp_config_is_parsed_with_both_transports() {
    let raw = r#"{"mcpServers":{
        "stdio":{"command":"/data/x/megadaemon-core","args":["mcp-server","--v"],
                 "env":{"MEGADAEMON_MCP":"1","MEGADAEMON_STATE_DIR":"/tmp/s"}},
        "http":{"url":"http://127.0.0.1:9090/mcp","headers":{"X-Seere-Auth-Token":"t"}}}}"#;
    let s = intel::parse_mcp_config(raw);
    assert_eq!(s.len(), 2);

    let stdio = s.iter().find(|x| x.name == "stdio").expect("the stdio one");
    assert_eq!(stdio.transport, intel::TRANSPORT_STDIO);
    assert_eq!(
        stdio.args,
        vec!["mcp-server".to_string(), "--v".to_string()]
    );
    assert!(stdio.env_names.contains(&"MEGADAEMON_MCP".to_string()));
    assert_eq!(stdio.url, None, "a stdio server has no url");
    // The scanner fills this one (it needs the disk); the parser cannot.
    assert!(!stdio.command_exists);

    let http = s.iter().find(|x| x.name == "http").expect("the http one");
    assert_eq!(http.transport, intel::TRANSPORT_HTTP);
    assert_eq!(http.url.as_deref(), Some("http://127.0.0.1:9090/mcp"));
    assert!(http
        .header_names
        .contains(&"X-Seere-Auth-Token".to_string()));
}

#[test]
fn a_broken_or_empty_mcp_config_is_not_an_error() {
    for raw in [
        "",
        "{",
        "[]",
        "null",
        "{}",
        r#"{"mcpServers":7}"#,
        r#"{"mcpServers":[]}"#,
    ] {
        assert!(
            intel::parse_mcp_config(raw).is_empty(),
            "the body {raw:?} must give an empty list"
        );
    }
}

#[test]
fn a_server_without_command_nor_url_is_unknown() {
    let s = intel::parse_mcp_config(r#"{"mcpServers":{"raro":{"description":"nothing"}}}"#);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].transport, "desconocido");
    assert_eq!(s[0].url, None);
}

#[test]
fn a_null_server_does_not_panic() {
    let s = intel::parse_mcp_config(r#"{"mcpServers":{"x":null}}"#);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].name, "x");
    assert_eq!(s[0].transport, "desconocido");
}

#[test]
fn the_url_wins_over_the_command() {
    let s = intel::parse_mcp_config(
        r#"{"mcpServers":{"x":{"command":"/bin/true","url":"http://127.0.0.1:9090/mcp"}}}"#,
    );
    assert_eq!(s[0].transport, intel::TRANSPORT_HTTP);
}

#[test]
fn the_wrong_types_of_the_arguments_are_ignored() {
    let s = intel::parse_mcp_config(
        r#"{"mcpServers":{"x":{"command":7,"args":"no-list","env":[1,2],"headers":"no-map"}}}"#,
    );
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].command, "", "a number is not a command");
    assert!(s[0].args.is_empty(), "a string is not a list of arguments");
    assert!(
        s[0].env_names.is_empty(),
        "a list is not a map of variables"
    );
    assert!(
        s[0].header_names.is_empty(),
        "a string is not a map of headers"
    );
    assert_eq!(s[0].transport, "desconocido");
}

#[test]
fn the_mcp_config_never_carries_the_values_of_the_secrets() {
    let raw = r#"{"mcpServers":{"x":{"url":"http://127.0.0.1:9090/mcp",
        "headers":{"X-Seere-Auth-Token":"VALOR-NUNCA-DEBE-APARECER"},
        "env":{"MEGADAEMON_API_KEY":"OTRO-VALOR-NUNCA"}}}}"#;
    let s = intel::parse_mcp_config(raw);
    let dumped = format!("{:?}", s);
    assert!(!dumped.contains("VALOR-NUNCA-DEBE-APARECER"), "{dumped}");
    assert!(!dumped.contains("OTRO-VALOR-NUNCA"), "{dumped}");
    assert!(dumped.contains("X-Seere-Auth-Token"), "the NAME travels");
}

// ---------------------------------------------------------------------------
// 3. The parser of the credentials
// ---------------------------------------------------------------------------

#[test]
fn the_credentials_keep_the_structure_and_not_the_value() {
    let raw = r#"{"providers":{"minimax":{"api_key":"mdaemon_sk_live_VALOR",
        "base_url":"https://api.minimax.example"}}}"#;
    let c = intel::parse_provider_credentials(raw);
    assert_eq!(c.len(), 1);
    let p = &c[0];
    assert_eq!(p.provider, "minimax");
    assert!(p.fields.contains(&"api_key".to_string()));
    assert!(p.fields.contains(&"base_url".to_string()));
    assert_eq!(p.value_len, "mdaemon_sk_live_VALOR".len());
    assert!(p.has_credential);
    assert_eq!(p.value_sha16.len(), 1);
    assert_eq!(p.value_sha16[0].0, "api_key");
    assert_eq!(p.value_sha16[0].1.len(), 16);
    // The VALUE never travels.
    assert!(!format!("{:?}", p).contains("VALOR"), "the value leaked");
}

#[test]
fn a_broken_body_of_credentials_is_an_empty_list() {
    for raw in [
        "",
        "{",
        "[]",
        "{}",
        r#"{"providers":7}"#,
        r#"{"providers":[]}"#,
    ] {
        assert!(
            intel::parse_provider_credentials(raw).is_empty(),
            "the body {raw:?} must give an empty list"
        );
    }
}

#[test]
fn a_provider_that_is_not_an_object_is_skipped() {
    let c = intel::parse_provider_credentials(r#"{"providers":{"a":"x","b":{"api_key":"k"}}}"#);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].provider, "b");
}

#[test]
fn the_length_of_the_credential_is_the_longest_one() {
    let c = intel::parse_provider_credentials(
        r#"{"providers":{"a":{"api_key":"1234567890","token":"12345678901234567890"}}}"#,
    );
    assert_eq!(c[0].value_len, 20, "the longest, not the sum");
    assert_eq!(
        c[0].value_sha16.len(),
        2,
        "one fingerprint per sensitive field"
    );
}

#[test]
fn the_empty_and_the_non_string_values_are_not_credentials() {
    let c = intel::parse_provider_credentials(
        r#"{"providers":{"a":{"api_key":"","token":12345,"secret":null,"base_url":"https://x"}}}"#,
    );
    assert!(!c[0].has_credential, "no usable credential");
    assert_eq!(c[0].value_len, 0);
    assert!(c[0].value_sha16.is_empty());
    assert!(c[0].fields.contains(&"base_url".to_string()));
}

#[test]
fn only_the_names_of_the_sensitive_fields_are_fingerprinted() {
    let c = intel::parse_provider_credentials(
        r#"{"providers":{"a":{"api_key":"k1","API_KEY":"k2","apiKey":"k3","password":"k4",
            "passwd":"k5","credential":"k6","token":"k7","secret":"k8","key":"k9",
            "base_url":"https://x","model":"m"}}}"#,
    );
    let names: Vec<&str> = c[0].value_sha16.iter().map(|(n, _)| n.as_str()).collect();
    for esperado in [
        "api_key",
        "API_KEY",
        "apiKey",
        "password",
        "passwd",
        "credential",
        "token",
        "secret",
        "key",
    ] {
        assert!(
            names.contains(&esperado),
            "{esperado} is not a secret field: {names:?}"
        );
    }
    // "model" and "base_url" are not credentials.
    assert!(!names.contains(&"model"));
    assert!(!names.contains(&"base_url"));
    // A field that merely CONTAINS "key" is not one either.
    let c2 = intel::parse_provider_credentials(r#"{"providers":{"a":{"monkey":"x"}}}"#);
    assert!(!c2[0].has_credential);
}

// ---------------------------------------------------------------------------
// 4. The parser of the daemon tasks (the hooks)
// ---------------------------------------------------------------------------

#[test]
fn the_tasks_are_read_from_the_array_and_from_the_object() {
    let raw = r#"[{"id":"t1","name":"L","command":"python3 x.py","enabled":true,
                   "trigger":{"type":"interval","interval_sec":300}}]"#;
    let t = intel::parse_daemon_tasks(raw);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].id, "t1");
    assert_eq!(t[0].trigger_type, "interval");
    assert_eq!(t[0].interval_sec, Some(300));
    assert!(t[0].enabled);
    assert_eq!(t[0].command_len, "python3 x.py".len());

    let envuelto = r#"{"tasks":[{"id":"t2","name":"M","command":"bash y.sh",
        "trigger":{"type":"cron"},"enabled":false}]}"#;
    let t2 = intel::parse_daemon_tasks(envuelto);
    assert_eq!(t2.len(), 1);
    assert_eq!(t2[0].id, "t2");
    assert_eq!(t2[0].trigger_type, "cron");
    assert_eq!(t2[0].interval_sec, None);
    assert!(!t2[0].enabled);
}

#[test]
fn a_broken_body_of_tasks_is_an_empty_list() {
    for raw in [
        "",
        "{",
        "[]",
        "null",
        "{}",
        r#"{"tasks":7}"#,
        r#"{"tasks":{}}"#,
    ] {
        assert!(
            intel::parse_daemon_tasks(raw).is_empty(),
            "the body {raw:?} must give an empty list"
        );
    }
}

#[test]
fn a_task_without_trigger_or_enabled_uses_the_defaults() {
    let t = intel::parse_daemon_tasks(r#"[{"id":"t","name":"N"}]"#);
    assert_eq!(t[0].trigger_type, "manual", "manual is the default trigger");
    assert!(t[0].enabled, "a task without \"enabled\" is enabled");
    assert_eq!(t[0].command_len, 0);
    assert_eq!(t[0].command_preview, "");
}

#[test]
fn an_enabled_of_the_wrong_type_is_not_enabled() {
    let t = intel::parse_daemon_tasks(r#"[{"id":"t","enabled":"yes"}]"#);
    assert!(!t[0].enabled, "a string is not a boolean");
}

#[test]
fn the_command_preview_is_truncated_but_the_length_is_not() {
    let largo = "a".repeat(500);
    let t = intel::parse_daemon_tasks(&format!(r#"[{{"id":"t","command":"{}"}}]"#, largo));
    assert_eq!(
        t[0].command_preview.chars().count(),
        120,
        "the preview is cut"
    );
    assert_eq!(t[0].command_len, 500, "the length is the real one");
}

#[test]
fn the_length_of_the_command_counts_characters() {
    // Ten multi-byte characters: ten characters, thirty bytes.
    let t = intel::parse_daemon_tasks(&format!(
        r#"[{{"id":"t","command":"{}"}}]"#,
        "\u{00e1}".repeat(10)
    ));
    assert_eq!(t[0].command_len, 10);
    assert_eq!(t[0].command_preview.chars().count(), 10);
}

#[test]
fn the_interval_accepts_a_fraction_and_the_status_is_optional() {
    let t = intel::parse_daemon_tasks(
        r#"[{"id":"t","trigger":{"type":"interval","interval_sec":300.9},
            "last_run_status":"ok","last_run_duration":42}]"#,
    );
    assert_eq!(t[0].interval_sec, Some(300), "the fraction is truncated");
    assert_eq!(t[0].last_run_status.as_deref(), Some("ok"));
    assert_eq!(t[0].last_run_duration, Some(42));

    let sin = intel::parse_daemon_tasks(r#"[{"id":"t"}]"#);
    assert_eq!(
        sin[0].last_run_status, None,
        "absent is not an empty string"
    );
    let raro = intel::parse_daemon_tasks(r#"[{"id":"t","last_run_status":7}]"#);
    assert_eq!(
        raro[0].last_run_status.as_deref(),
        Some(""),
        "a number is an empty string, not an absent value"
    );
}

// ---------------------------------------------------------------------------
// 5. The parser of the custom models
// ---------------------------------------------------------------------------

#[test]
fn the_custom_models_are_read_from_the_array() {
    let raw = r#"{"models":[
        {"provider":"minimax","modelId":"MiniMax-M3.1-Flash","displayName":"Mini","apiKey":"sk-x"},
        {"provider":"anthropic","model":"claude-3","api_key":"k2"},
        {"provider":"openai","modelId":"gpt-4o-mini"}]}"#;
    let m = intel::parse_custom_models(raw);
    assert_eq!(m.len(), 3);
    assert!(m.iter().any(|x| x.provider == "minimax"
        && x.model_id == "MiniMax-M3.1-Flash"
        && x.display_name == "Mini"
        && x.has_api_key));
    assert!(m
        .iter()
        .any(|x| x.provider == "anthropic" && x.model_id == "claude-3" && x.has_api_key));
    assert!(m
        .iter()
        .any(|x| x.provider == "openai" && x.model_id == "gpt-4o-mini" && !x.has_api_key));
}

#[test]
fn the_custom_models_are_also_read_from_a_map() {
    let raw = r#"{"models":{"minimax":{"modelId":"MiniMax-M3.1-Flash","apiKey":"k"},
        "sin-modelo":{}}}"#;
    let m = intel::parse_custom_models(raw);
    assert_eq!(m.len(), 2);
    // In the map form the KEY is the provider.
    assert!(m.iter().any(|x| x.provider == "minimax" && x.has_api_key));
    assert!(m
        .iter()
        .any(|x| x.provider == "sin-modelo" && x.model_id.is_empty() && !x.has_api_key));
}

#[test]
fn a_broken_body_of_models_is_an_empty_list() {
    for raw in ["", "{", "[]", "{}", r#"{"models":7}"#, r#"{"models":"x"}"#] {
        assert!(
            intel::parse_custom_models(raw).is_empty(),
            "the body {raw:?} must give an empty list"
        );
    }
}

// ---------------------------------------------------------------------------
// 6. The map of the providers (the "do not duplicate" rule)
// ---------------------------------------------------------------------------

#[test]
fn the_known_providers_are_mapped_to_the_ones_we_already_have() {
    // MEASURED: the real table of `map_provider`. Gemini maps to
    // `google-ai-studio` and OpenAI to `groq-free`.
    for (agy, modelo, esperado) in [
        ("minimax", "MiniMax-M3.1-Flash", "minimax-m3.1-flash"),
        ("minimax", "MiniMax-M3", "minimax-m3"),
        ("gemini", "x", "google-ai-studio"),
        ("google", "x", "google-ai-studio"),
        ("google-ai-studio", "x", "google-ai-studio"),
        ("glm", "x", "zai-glm-free"),
        ("zai", "x", "zai-glm-free"),
        ("z.ai", "x", "zai-glm-free"),
        ("openrouter", "x", "openrouter-free"),
        ("groq", "x", "groq-free"),
        ("pollinations", "x", "pollinations-free"),
        ("ovhcloud", "x", "ovhcloud-free"),
        ("ovh", "x", "ovhcloud-free"),
        ("cerebras", "x", "cerebras"),
        ("mistral", "x", "mistral-free"),
        ("cohere", "x", "cohere-trial"),
        ("nvidia", "x", "nvidia-nim"),
        ("nim", "x", "nvidia-nim"),
        ("sambanova", "x", "sambanova-free"),
        ("deepseek", "x", "deepseek"),
        ("anthropic", "x", "anthropic"),
        ("claude", "x", "anthropic"),
        ("openai", "x", "groq-free"),
        ("gpt", "x", "groq-free"),
        ("gpt-oss", "x", "groq-free"),
        ("cloudflare", "x", "cloudflare-workers-ai"),
        ("seere", "x", "local-seere"),
        ("local", "x", "local-seere"),
        ("local-seere", "x", "local-seere"),
        ("hybrid-seere", "x", "local-seere"),
    ] {
        assert_eq!(
            intel::map_provider(agy, modelo),
            Some(esperado),
            "{agy}/{modelo} must map to {esperado}"
        );
    }
}

#[test]
fn the_map_of_the_providers_does_not_invent_one() {
    assert_eq!(intel::map_provider("inventado", "x"), None);
    assert_eq!(intel::map_provider("", ""), None);
    assert_eq!(intel::map_provider("openai2", "x"), None);
}

#[test]
fn the_map_of_the_providers_ignores_the_case() {
    assert_eq!(
        intel::map_provider("MINIMAX", "M3.1-FLASH"),
        Some("minimax-m3.1-flash")
    );
    assert_eq!(
        intel::map_provider("OpenRouter", "X"),
        Some("openrouter-free")
    );
}

#[test]
fn an_unknown_model_of_minimax_falls_back_to_the_flash() {
    // MEASURED: the client sends the models it knows; a MiniMax that is not
    // recognized goes to the flash, the safest of the two.
    assert_eq!(
        intel::map_provider("minimax", "MiniMax-M2"),
        Some("minimax-m3.1-flash")
    );
    assert_eq!(
        intel::map_provider("minimax", ""),
        Some("minimax-m3.1-flash")
    );
    assert_eq!(
        intel::map_provider("minimax", "MiniMax-M31Flash"),
        Some("minimax-m3.1-flash")
    );
}

#[test]
fn every_provider_of_the_table_has_a_default_model() {
    for (agy, modelo, id) in intel::provider_map_table() {
        let m = intel::provider_model(id);
        assert!(m.is_some(), "the provider {id} has no default model");
        assert_eq!(
            intel::map_provider(agy, modelo),
            Some(id),
            "the row ({agy}, {modelo}) does not map to {id}"
        );
    }
}

#[test]
fn the_table_and_the_default_models_are_the_same_set() {
    let de_la_tabla: std::collections::BTreeSet<&str> = intel::provider_map_table()
        .into_iter()
        .map(|(_, _, id)| id)
        .collect();
    let de_los_modelos: std::collections::BTreeSet<&str> = [
        "minimax-m3.1-flash",
        "minimax-m3",
        "google-ai-studio",
        "zai-glm-free",
        "openrouter-free",
        "groq-free",
        "pollinations-free",
        "local-seere",
        "anthropic",
        "deepseek",
        "cerebras",
        "mistral-free",
        "cohere-trial",
        "nvidia-nim",
        "sambanova-free",
        "cloudflare-workers-ai",
        "ovhcloud-free",
    ]
    .into_iter()
    .collect();
    assert_eq!(de_la_tabla, de_los_modelos);
    assert_eq!(intel::provider_model("inventado"), None);
}

// ---------------------------------------------------------------------------
// 7. The bridge: the entry that is written in the client
// ---------------------------------------------------------------------------

#[test]
fn the_http_entry_carries_the_session_header() {
    let e = intel::build_http_mcp_entry("megadaemon", "http://127.0.0.1:9090/mcp", "TOKEN");
    assert_eq!(
        e["mcpServers"]["megadaemon"]["url"],
        "http://127.0.0.1:9090/mcp"
    );
    assert_eq!(
        e["mcpServers"]["megadaemon"]["headers"][intel::AUTH_HEADER],
        "TOKEN"
    );
    // The module knows no secret: the value is injected by the caller.
    assert_eq!(intel::AUTH_HEADER, "X-Seere-Auth-Token");
}

#[test]
fn merging_an_entry_keeps_the_rest_of_the_config() {
    let raw = r#"{"mcpServers":{"viejo":{"command":"x"}},
                   "providers":{"minimax":{"api_key":"k"}}}"#;
    let entry = intel::build_http_mcp_entry("megadaemon", "http://127.0.0.1:9090/mcp", "T");
    let out = intel::merge_server_entry(raw, &entry).expect("the merge must work");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(
        v["mcpServers"]["viejo"].is_object(),
        "the old server survives"
    );
    assert!(
        v["mcpServers"]["megadaemon"].is_object(),
        "the new one arrives"
    );
    assert!(
        v["providers"]["minimax"].is_object(),
        "the providers survive"
    );
}

#[test]
fn merging_into_a_broken_config_fails_with_a_reason() {
    let entry = intel::build_http_mcp_entry("megadaemon", "http://127.0.0.1:9090/mcp", "T");
    let e = intel::merge_server_entry("{not json", &entry).unwrap_err();
    assert!(e.contains("JSON"), "the reason must say what failed: {e}");
    let e2 = intel::merge_server_entry("[1,2]", &entry).unwrap_err();
    assert!(
        e2.contains("objeto"),
        "the reason must say what failed: {e2}"
    );
    let e3 = intel::merge_server_entry(r#"{"mcpServers":7}"#, &entry).unwrap_err();
    assert!(
        e3.contains("mcpServers"),
        "the reason must say what failed: {e3}"
    );
}

#[test]
fn merging_an_entry_without_servers_does_not_invent_one() {
    let out = intel::merge_server_entry("{}", &json!({})).expect("the merge must work");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["mcpServers"].is_object(), "the map is created, empty");
    assert_eq!(v["mcpServers"].as_object().unwrap().len(), 0);
}

// ---------------------------------------------------------------------------
// 8. The projections (the board and the bus)
// ---------------------------------------------------------------------------

#[test]
fn the_hooks_are_projected_to_the_board() {
    let raw = r#"[{"id":"task_9","name":"Loop","command":"python3 /x.py","enabled":true,
                   "trigger":{"type":"webhook"},"project":"/p","conversation_id":"c1"}]"#;
    let board = intel::tasks_to_board_tasks(&intel::parse_daemon_tasks(raw));
    assert_eq!(board.len(), 1);
    assert_eq!(board[0]["task_id"], "antigravity-task_9");
    assert_eq!(board[0]["owner"], "antigravity");
    assert_eq!(board[0]["capability"], "antigravity");
    assert_eq!(board[0]["payload"]["trigger"], "webhook");
    assert_eq!(board[0]["payload"]["project"], "/p");
    assert_eq!(board[0]["payload"]["conversation_id"], "c1");
    assert_eq!(board[0]["priority"], 5);
}

#[test]
fn the_projection_of_nothing_is_nothing() {
    assert!(intel::tasks_to_board_tasks(&[]).is_empty());
}

#[test]
fn the_service_bus_entry_carries_the_measured_health() {
    let e = intel::service_bus_entry(
        "http://127.0.0.1:9090/mcp",
        intel::TRANSPORT_HTTP,
        45,
        "ok",
        true,
    );
    assert_eq!(e["id"], "antigravity");
    assert_eq!(e["kind"], "agent_client");
    assert_eq!(e["vendor"], "Google");
    assert_eq!(e["auth_kind"], "session_token_file");
    assert_eq!(e["health"], "ok");
    assert_eq!(e["healthy"], true);
    assert_eq!(e["tools_count"], 45);
    // The latency is NOT invented: it is null until it is measured.
    assert_eq!(e["latency_ms"], serde_json::Value::Null);
}

// ---------------------------------------------------------------------------
// 9. The inventory of a real installation (on a temporary tree)
// ---------------------------------------------------------------------------

#[test]
fn a_missing_root_is_an_error_with_the_path() {
    let e = intel::scan_gemini_root(Path::new("/does/not/exist/at/all")).unwrap_err();
    assert!(e.contains("no existe"), "the reason must be clear: {e}");
}

#[test]
fn an_empty_root_gives_an_empty_inventory() {
    let root = tmp_root("vacio");
    let inv = intel::scan_gemini_root(&root).expect("an empty root is a valid installation");
    assert!(inv.servers.is_empty());
    assert!(inv.providers.is_empty());
    assert!(inv.hooks.is_empty());
    assert!(inv.custom_models.is_empty());
    assert!(inv.plugins.is_empty());
    assert!(inv.skills.is_empty());
    assert_eq!(inv.conversations, 0);
    assert_eq!(inv.mcp_config_sha256, None);
    assert!(!inv.stdio_binary_present);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_inventory_reads_the_whole_installation() {
    let root = tmp_root("escaneo");
    write(
        &root.join("config").join("mcp_config.json"),
        r#"{"mcpServers":{
            "stdio":{"command":"/no/existe/megadaemon-core","args":["mcp-server"],
                     "env":{"MEGADAEMON_MCP":"1"}},
            "http":{"url":"http://127.0.0.1:9090/mcp",
                    "headers":{"X-Seere-Auth-Token":"SECRETO-NUNCA"}}}}"#,
    );
    write(
        &root.join("config").join("config.json"),
        r#"{"providers":{"minimax":{"api_key":"mdaemon_sk_live_VALOR"}}}"#,
    );
    write(
        &root
            .join("antigravity-app")
            .join("daemon")
            .join("tasks.json"),
        r#"[{"id":"t1","name":"Loop","command":"python3 x.py","enabled":true,
             "trigger":{"type":"interval","interval_sec":300}}]"#,
    );
    write(
        &root.join("antigravity").join("custom_models.json"),
        r#"{"models":[{"provider":"minimax","modelId":"MiniMax-M3.1-Flash","apiKey":"sk-x"}]}"#,
    );
    std::fs::create_dir_all(root.join("config").join("plugins").join("gemini-api")).unwrap();
    std::fs::create_dir_all(
        root.join("config")
            .join("skills")
            .join("minimax-megadaemon"),
    )
    .unwrap();
    std::fs::create_dir_all(root.join("antigravity-app").join("brain").join("conv-1")).unwrap();
    write(&root.join("jetski-standalone-oauth-token"), "oauth-opaque");

    let inv = intel::scan_gemini_root(&root).expect("the scan must work");
    assert_eq!(inv.plugins, vec!["gemini-api".to_string()]);
    assert_eq!(inv.skills, vec!["minimax-megadaemon".to_string()]);
    assert_eq!(inv.conversations, 1);
    assert!(inv.mcp_config_sha256.is_some());
    assert!(inv.config_sha256.is_some());
    assert!(inv.tasks_sha256.is_some());

    // The broken stdio server (its binary does not exist) is detected.
    let stdio = inv.servers.iter().find(|s| s.name == "stdio").unwrap();
    assert!(!stdio.command_exists, "the binary does not exist");
    assert!(!inv.stdio_binary_present);

    // The credentials are the STRUCTURE, never the value.
    let p = inv
        .providers
        .iter()
        .find(|p| p.provider == "minimax")
        .unwrap();
    assert!(p.has_credential);
    assert_eq!(p.value_len, "mdaemon_sk_live_VALOR".len());
    assert!(!format!("{:?}", inv).contains("VALOR"), "the value leaked");

    // The custom model is mapped to the provider we already have.
    assert_eq!(inv.custom_models.len(), 1);
    assert_eq!(
        intel::map_provider(
            &inv.custom_models[0].provider,
            &inv.custom_models[0].model_id
        ),
        Some("minimax-m3.1-flash")
    );

    // Only the PATHS of the credentials are inventoried.
    assert!(inv
        .credential_paths
        .iter()
        .any(|p| p.ends_with("jetski-standalone-oauth-token")));
    assert!(
        !format!("{:?}", inv).contains("oauth-opaque"),
        "the value leaked"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_plugins_fall_back_to_the_config_when_there_is_no_directory() {
    let root = tmp_root("plugins");
    write(
        &root.join("config").join("config.json"),
        r#"{"plugins":{"gemini-api":{},"otro":{}}}"#,
    );
    let inv = intel::scan_gemini_root(&root).unwrap();
    assert_eq!(
        inv.plugins,
        vec!["gemini-api".to_string(), "otro".to_string()]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_inventory_is_serialized_without_any_credential() {
    let root = tmp_root("json");
    write(
        &root.join("config").join("config.json"),
        r#"{"providers":{"minimax":{"api_key":"VALOR-SECRETO-DE-VERDAD"}}}"#,
    );
    let inv = intel::scan_gemini_root(&root).unwrap();
    let dumped = intel::inventory_to_json(&inv);
    assert!(!dumped.contains("VALOR-SECRETO-DE-VERDAD"), "{dumped}");
    assert!(dumped.contains("\"schema\": 1"), "{dumped}");
    // The fingerprint travels, the value does not.
    assert!(dumped.contains("sha16"), "{dumped}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_recipe_of_the_bridge_lists_the_broken_servers_and_no_secret() {
    let root = tmp_root("receta");
    write(
        &root.join("config").join("mcp_config.json"),
        r#"{"mcpServers":{"megadaemon-minimax":{"command":"/no/existe/megadaemon-core"}}}"#,
    );
    write(
        &root.join("config").join("config.json"),
        r#"{"providers":{"minimax":{"api_key":"VALOR-SECRETO-DE-VERDAD"}}}"#,
    );
    let inv = intel::scan_gemini_root(&root).unwrap();
    let receta = intel::bridge_recommendation(&inv, "http://127.0.0.1:9090/mcp");
    assert!(receta.contains("mcpServers.megadaemon.url = http://127.0.0.1:9090/mcp"));
    assert!(
        receta.contains("ROTO"),
        "the broken server must be pointed out: {receta}"
    );
    assert!(receta.contains("/no/existe/megadaemon-core"), "{receta}");
    assert!(
        receta.contains("no hay NINGUN servidor stdio operativo"),
        "{receta}"
    );
    // The recipe NEVER carries a value.
    assert!(!receta.contains("VALOR-SECRETO-DE-VERDAD"), "{receta}");
    // It says that the api key does not open the MCP by itself.
    assert!(receta.contains("/mcp NO la acepta sola"), "{receta}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_recipe_of_a_healthy_installation_says_so() {
    let inv = intel::Inventory {
        stdio_binary_present: true,
        ..Default::default()
    };
    let receta = intel::bridge_recommendation(&inv, "http://127.0.0.1:9090/mcp");
    assert!(receta.contains("todos tienen binario"), "{receta}");
    assert!(!receta.contains("ROTO"), "{receta}");
}

#[test]
fn the_default_root_is_the_gemini_directory() {
    assert_eq!(
        intel::default_gemini_root(),
        PathBuf::from(intel::AGY_GEMINI)
    );
    assert_eq!(intel::AGY_GEMINI, "/data/user/0/com.agy/files/.gemini");
    assert!(intel::AGY_MCP_CONFIG.ends_with("config/mcp_config.json"));
    assert!(intel::AGY_TASKS.ends_with("daemon/tasks.json"));
    assert!(intel::AGY_CUSTOM_MODELS.ends_with("custom_models.json"));
}
