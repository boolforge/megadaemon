//! DEEP BANK of the **bridge** to the Antigravity language server
//! (`antigravity_bridge`).
//!
//! Everything here is the parsing of what the IDE answers, with NO network:
//! the HTML of the SPA, the Connect errors, the proto-text state, the
//! catalogs of tools, models, conversations and steps.
//!
//! MEASURED (2026-11-22/23): the answers of the language server come in
//! several shapes (the map, the map wrapped in `response`, the map wrapped
//! twice) and the parser has to accept ALL of them: the bug that cost a day
//! was taking the key `trajectorySummaries` for a conversation id.

use megadaemon_core::antigravity_bridge as ab;
use serde_json::json;

/// The real HTML of the SPA of the phone (MEASURED 2026-11-22).
const SPA: &str = r#"<!doctype html>
<html lang="en"><head><title>Jetski Web</title></head><body>
<script>window.__APP_CONFIG__ = {"productName":"antigravity-app","csrfToken":"f29b6cc2-d1c5-4627-bcb1-18c7537f2f5e","appVersion":"2.11.0","releaseChannel":"stable","devMode":false};</script>
</body></html>"#;

// ---------------------------------------------------------------------------
// 1. The config of the SPA and the CSRF token
// ---------------------------------------------------------------------------

#[test]
fn the_config_of_the_spa_is_parsed() {
    let cfg = ab::app_config_from_html(SPA).expect("the config must be there");
    assert_eq!(cfg["productName"], "antigravity-app");
    assert_eq!(cfg["appVersion"], "2.11.0");
    assert_eq!(cfg["devMode"], false);
    let tok = ab::csrf_from_html(SPA).expect("the token must be there");
    assert_eq!(tok.len(), 36, "a uuid");
}

#[test]
fn the_braces_inside_a_string_do_not_close_the_object() {
    let html = r#"<script>window.__APP_CONFIG__ = {"csrfToken":"abc","nota":"un } y una { dentro","x":1};</script>"#;
    let cfg = ab::app_config_from_html(html).expect("the config must be there");
    assert_eq!(cfg["csrfToken"], "abc");
    assert_eq!(cfg["x"], 1);
    assert_eq!(cfg["nota"], "un } y una { dentro");
}

#[test]
fn an_escaped_quote_does_not_break_the_scanner() {
    let html = r#"<script>window.__APP_CONFIG__ = {"csrfToken":"a\"b","n":2};</script>"#;
    let cfg = ab::app_config_from_html(html).expect("the config must be there");
    assert_eq!(cfg["n"], 2);
}

#[test]
fn an_html_without_the_config_is_none() {
    for html in [
        "",
        "<html><body>nothing here</body></html>",
        "window.__APP_CONFIG__ = ",
        "window.__APP_CONFIG__ = {\"csrfToken\": \"abc\"",
    ] {
        assert!(
            ab::app_config_from_html(html).is_none(),
            "the html {html:?} has no config"
        );
    }
}

#[test]
fn a_config_that_is_not_json_is_none() {
    // The braces are found but the content is not JSON: nothing is invented.
    let html = "<script>window.__APP_CONFIG__ = {not json at all};</script>";
    assert!(ab::app_config_from_html(html).is_none());
}

#[test]
fn the_token_is_only_returned_when_it_is_a_string() {
    assert!(ab::csrf_from_html(r#"{"__APP_CONFIG__":{"csrfToken":42}}"#).is_none());
    assert!(ab::csrf_from_html(r#"{"__APP_CONFIG__":{"other":"x"}}"#).is_none());
    assert_eq!(
        ab::csrf_from_html(r#"{"__APP_CONFIG__":{"csrfToken":"tok"}}"#).as_deref(),
        Some("tok")
    );
}

#[test]
fn the_first_config_of_the_page_is_the_one_that_is_read() {
    let html = r#"<script>__APP_CONFIG__ = {"csrfToken":"primero"};</script>
                  <script>__APP_CONFIG__ = {"csrfToken":"segundo"};</script>"#;
    assert_eq!(
        ab::csrf_from_html(html).as_deref(),
        Some("primero"),
        "the first one wins"
    );
}

// ---------------------------------------------------------------------------
// 2. The errors of Connect
// ---------------------------------------------------------------------------

#[test]
fn the_error_of_connect_carries_the_code_and_the_message() {
    let (code, msg) = ab::parse_connect_error(
        r#"{"code":"invalid_argument","message":"the model is not known"}"#,
    )
    .expect("the error must be parsed");
    assert_eq!(code, "invalid_argument");
    assert_eq!(msg, "the model is not known");
}

#[test]
fn an_error_without_a_message_has_an_empty_one() {
    let (code, msg) = ab::parse_connect_error(r#"{"code":"unavailable"}"#).expect("the code");
    assert_eq!(code, "unavailable");
    assert_eq!(msg, "");
}

#[test]
fn a_body_that_is_not_an_error_is_none() {
    for body in [
        "",
        "not json",
        "{}",
        r#"{"message":"no code"}"#,
        r#"{"code":42}"#,
        r#"[]"#,
    ] {
        assert!(
            ab::parse_connect_error(body).is_none(),
            "the body {body:?} is not an error"
        );
    }
}

// ---------------------------------------------------------------------------
// 3. The state of the IDE (the proto-text)
// ---------------------------------------------------------------------------

#[test]
fn the_selected_model_is_read_from_the_state() {
    let state = "field: 1\nlast_selected_agent_model: \"gemini-4-hydrogen-medium\"\nother: 2";
    assert_eq!(
        ab::model_from_state(state).as_deref(),
        Some("gemini-4-hydrogen-medium")
    );
}

#[test]
fn the_state_without_a_model_is_none() {
    for state in [
        "",
        "field: 1\nother: 2",
        "last_selected_agent_model: \"\"",
        "last_selected_agent_model:",
    ] {
        assert!(
            ab::model_from_state(state).is_none(),
            "the state {state:?} has no model"
        );
    }
}

#[test]
fn the_model_of_the_state_is_read_without_the_quotes_too() {
    assert_eq!(
        ab::model_from_state("last_selected_agent_model: MODEL_PLACEHOLDER_M319").as_deref(),
        Some("MODEL_PLACEHOLDER_M319")
    );
}

// ---------------------------------------------------------------------------
// 4. The definitions of the tools
// ---------------------------------------------------------------------------

#[test]
fn a_tool_definition_is_parsed() {
    let body = r#"{"name":"view_file","description":"Reads a file\nand more",
                   "parameters":{"type":"object","properties":{"path":{"type":"string"},
                   "line":{"type":"number"}}}}"#;
    let t = ab::parse_tool_definition("mcp-local", body).expect("the tool must be parsed");
    assert_eq!(t.server, "mcp-local");
    assert_eq!(t.name, "view_file");
    assert_eq!(t.description, "Reads a file", "only the first line");
    assert_eq!(t.params, 2);
}

#[test]
fn a_tool_without_a_name_is_none() {
    assert!(ab::parse_tool_definition("s", r#"{"description":"x"}"#).is_none());
    assert!(ab::parse_tool_definition("s", "not json").is_none());
    assert!(ab::parse_tool_definition("s", r#"{"name":42}"#).is_none());
}

#[test]
fn a_tool_without_parameters_has_none() {
    let t = ab::parse_tool_definition("s", r#"{"name":"n"}"#).expect("the tool");
    assert_eq!(t.params, 0);
    assert_eq!(t.description, "");
}

#[test]
fn the_catalog_of_tools_of_a_directory_is_sorted() {
    let dir = std::env::temp_dir().join(format!("agy-bridge-tools-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("b-server")).unwrap();
    std::fs::create_dir_all(dir.join("a-server")).unwrap();
    std::fs::write(
        dir.join("a-server").join("zebra.json"),
        r#"{"name":"zebra","description":"z"}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("a-server").join("alpha.json"),
        r#"{"name":"alpha","description":"a"}"#,
    )
    .unwrap();
    // A file that is not JSON is ignored.
    std::fs::write(dir.join("a-server").join("roto.json"), "{not json").unwrap();
    // And a file that is not JSON either.
    std::fs::write(dir.join("a-server").join("nota.json.txt"), "{}").unwrap();

    let cat = ab::tool_catalog_from_dir(&dir);
    assert_eq!(cat.len(), 2, "only the two valid ones");
    assert_eq!(cat[0].server, "a-server");
    assert_eq!(cat[0].name, "alpha");
    assert_eq!(cat[1].name, "zebra");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_catalog_of_a_directory_that_does_not_exist_is_empty() {
    assert!(ab::tool_catalog_from_dir(std::path::Path::new("/does/not/exist")).is_empty());
}

// ---------------------------------------------------------------------------
// 5. The conversations (the UNION of the shapes)
// ---------------------------------------------------------------------------

/// MEASURED (2026-11-22/23): the server answers in several shapes and the
/// parser has to accept ALL of them.
#[test]
fn the_conversations_are_read_from_every_shape() {
    let resumen = json!({
        "cascadeId": "c1",
        "summary": "The first one",
        "trajectoryId": "t1",
        "status": "CASCADE_STATUS_FINISHED",
        "stepCount": 12,
        "lastModifiedTime": "2026-11-22T10:00:00Z",
        "workspaces": [{"workspaceFolderAbsoluteUri": "/data/user/0/com.agy/files"}]
    });

    // (1) The real shape: a map of summaries.
    let real = json!({ "trajectorySummaries": { "c1": resumen } });
    // (2) The double wrapping.
    let doble = json!({ "trajectorySummaries": { "trajectorySummaries": { "c1": resumen } } });
    // (3) The loose map.
    let suelto = json!({ "c1": resumen });
    // (4) The empty one.
    let vacio = json!({});
    // (5) Wrapped in "response".
    let envuelto = json!({ "response": { "trajectorySummaries": { "c1": resumen } } });

    for (nombre, v) in [
        ("real", real),
        ("doble", doble),
        ("suelto", suelto),
        ("vacio", vacio),
        ("envuelto", envuelto),
    ] {
        let c = ab::conversation_summaries_from(&v);
        if nombre == "vacio" {
            assert!(c.is_empty(), "the empty shape gives nothing");
            continue;
        }
        assert_eq!(c.len(), 1, "the shape {nombre} must give one conversation");
        assert_eq!(c[0].cascade_id, "c1", "the shape {nombre} must give the id");
        assert_eq!(c[0].title, "The first one");
        assert_eq!(c[0].trajectory_id, "t1");
        assert_eq!(c[0].status, "CASCADE_STATUS_FINISHED");
        assert_eq!(c[0].step_count, 12);
        assert_eq!(
            c[0].workspaces,
            vec!["/data/user/0/com.agy/files".to_string()]
        );
    }
}

#[test]
fn the_conversations_are_also_read_from_a_list() {
    let lista = json!([{
        "cascadeId": "c2",
        "title": "The second one",
        "stepCount": 3,
        "lastModifiedTime": "2026-11-23T10:00:00Z"
    }]);
    let c = ab::conversation_summaries_from(&lista);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].cascade_id, "c2");
    assert_eq!(c[0].title, "The second one");
    assert_eq!(c[0].step_count, 3);
}

#[test]
fn the_conversations_are_sorted_by_the_last_modification() {
    let v = json!({
        "trajectorySummaries": {
            "viejo": {"cascadeId": "viejo", "lastModifiedTime": "2020-01-01T00:00:00Z"},
            "nuevo": {"cascadeId": "nuevo", "lastModifiedTime": "2026-11-23T10:00:00Z"}
        }
    });
    let c = ab::conversation_summaries_from(&v);
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].cascade_id, "nuevo", "the newest one comes first");
    assert_eq!(c[1].cascade_id, "viejo");
}

#[test]
fn a_conversation_without_fields_gets_the_defaults() {
    let v = json!({ "trajectorySummaries": { "c": {} } });
    let c = ab::conversation_summaries_from(&v);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].title, "");
    assert_eq!(c[0].step_count, 0);
    assert!(c[0].workspaces.is_empty());
}

// ---------------------------------------------------------------------------
// 6. The catalog of models
// ---------------------------------------------------------------------------

#[test]
fn the_catalog_of_models_is_read_and_sorted() {
    let v = json!({
        "response": {
            "models": {
                "zeta-model": {"displayName": "Zeta", "model": "MODEL_PLACEHOLDER_M1",
                               "modelProvider": "MODEL_PROVIDER_GOOGLE",
                               "apiProvider": "API_PROVIDER_GOOGLE",
                               "vertexModelId": "zeta@default", "recommended": true,
                               "supportsImages": true, "supportsThinking": false,
                               "maxTokens": 100, "maxOutputTokens": 50,
                               "quotaInfo": {"remainingFraction": 0.25, "resetTime": "2026-11-24T00:00:00Z"}},
                "alpha-model": {"displayName": "Alpha", "model": "MODEL_PLACEHOLDER_M2"}
            }
        }
    });
    let m = ab::model_catalog_from(&v);
    assert_eq!(m.len(), 2);
    assert_eq!(
        m[0].display_name, "Alpha",
        "sorted by the name that is shown"
    );
    assert_eq!(m[1].id, "zeta-model");
    assert_eq!(m[1].placeholder, "MODEL_PLACEHOLDER_M1");
    assert_eq!(m[1].provider, "MODEL_PROVIDER_GOOGLE");
    assert_eq!(m[1].api_provider, "API_PROVIDER_GOOGLE");
    assert_eq!(m[1].vertex_model_id, "zeta@default");
    assert!(m[1].recommended);
    assert!(m[1].supports_images);
    assert!(!m[1].supports_thinking);
    assert_eq!(m[1].max_tokens, 100);
    assert_eq!(m[1].max_output_tokens, 50);
    assert_eq!(m[1].quota_remaining_fraction, Some(0.25));
    assert_eq!(m[1].quota_reset_time, "2026-11-24T00:00:00Z");
}

#[test]
fn a_model_without_fields_gets_the_defaults() {
    let v = json!({ "models": { "x": {} } });
    let m = ab::model_catalog_from(&v);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].display_name, "");
    assert_eq!(m[0].placeholder, "");
    assert!(!m[0].recommended);
    assert_eq!(m[0].max_tokens, 0);
    assert_eq!(m[0].quota_remaining_fraction, None);
}

#[test]
fn the_default_model_is_read_from_the_catalog() {
    assert_eq!(
        ab::default_model_from(&json!({"response": {"defaultAgentModelId": "m1"}})).as_deref(),
        Some("m1")
    );
    assert_eq!(
        ab::default_model_from(&json!({"defaultAgentModelId": "m2"})).as_deref(),
        Some("m2")
    );
    assert_eq!(ab::default_model_from(&json!({})), None);
    assert_eq!(
        ab::default_model_from(&json!({"defaultAgentModelId": 7})),
        None
    );
}

#[test]
fn the_obfuscated_id_and_the_real_one_are_translated() {
    let v = json!({ "models": {
        "gemini-4-hydrogen-medium": {"model": "MODEL_PLACEHOLDER_M526"},
        "otro": {"model": "MODEL_PLACEHOLDER_M527"}
    }});
    let cat = ab::model_catalog_from(&v);
    assert_eq!(
        ab::real_id_for_placeholder(&cat, "MODEL_PLACEHOLDER_M526").as_deref(),
        Some("gemini-4-hydrogen-medium")
    );
    assert_eq!(
        ab::placeholder_for_real_id(&cat, "otro").as_deref(),
        Some("MODEL_PLACEHOLDER_M527")
    );
    assert_eq!(
        ab::real_id_for_placeholder(&cat, "MODEL_PLACEHOLDER_NOPE"),
        None
    );
    assert_eq!(ab::placeholder_for_real_id(&cat, "nope"), None);
}

#[test]
fn a_model_without_a_placeholder_is_not_translated() {
    let v = json!({ "models": { "x": {} } });
    let cat = ab::model_catalog_from(&v);
    assert_eq!(ab::real_id_for_placeholder(&cat, ""), None);
    assert_eq!(ab::placeholder_for_real_id(&cat, "x"), None);
}

// ---------------------------------------------------------------------------
// 7. The steps of a trajectory
// ---------------------------------------------------------------------------

#[test]
fn the_steps_of_a_trajectory_are_summarized() {
    let v = json!({
        "trajectory": {"steps": [
            {"type": "PLANNER_RESPONSE",
             "metadata": {"status": "DONE"},
             "plannerResponse": {"text": "the plan"}},
            {"type": "AGENT_MESSAGE",
             "metadata": {"status": "ERROR"},
             "errorMessage": {"error": {"shortError": "the file is missing"}},
             "agentMessage": {"text": "the answer"}},
            {"type": "USER_INPUT", "userInput": {"text": "the question"}}
        ]}
    });
    let s = ab::step_summaries_from(&v);
    assert_eq!(s.len(), 3);
    assert_eq!(s[0].kind, "PLANNER_RESPONSE");
    assert_eq!(s[0].status, "DONE");
    assert_eq!(s[0].text, "the plan");
    assert_eq!(s[1].status, "ERROR");
    assert_eq!(s[1].error, "the file is missing");
    assert_eq!(s[2].text, "the question");
}

#[test]
fn a_trajectory_without_steps_is_empty() {
    assert!(ab::step_summaries_from(&json!({})).is_empty());
    assert!(ab::step_summaries_from(&json!({"trajectory": {}})).is_empty());
    assert!(ab::step_summaries_from(&json!({"trajectory": {"steps": {}}})).is_empty());
}

#[test]
fn a_step_without_text_is_not_invented() {
    let v = json!({"trajectory": {"steps": [{"type": "X", "metadata": {"status": "OK"}}]}});
    let s = ab::step_summaries_from(&v);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].text, "");
    assert_eq!(s[0].error, "");
}

#[test]
fn the_status_is_read_from_the_metadata_or_from_the_step() {
    let v = json!({"trajectory": {"steps": [
        {"type": "A", "status": "DIRECT_STATUS"},
        {"type": "B", "metadata": {"status": "META_STATUS"}}
    ]}});
    let s = ab::step_summaries_from(&v);
    assert_eq!(s[0].status, "DIRECT_STATUS");
    assert_eq!(s[1].status, "META_STATUS");
}

// ---------------------------------------------------------------------------
// 8. The configuration of the bridge
// ---------------------------------------------------------------------------

#[test]
fn the_base_of_the_bridge_is_https_with_the_host_and_the_port() {
    let cfg = ab::BridgeConfig::default();
    assert_eq!(cfg.host, "127.0.0.1");
    assert_eq!(cfg.port, 45157);
    assert_eq!(cfg.timeout_secs, 25);
    assert_eq!(cfg.model, None);
    assert!(cfg.workspace_uris.is_empty());
    assert_eq!(cfg.base(), "https://127.0.0.1:45157");

    let otra = ab::BridgeConfig {
        host: "10.0.0.2".to_string(),
        port: 1234,
        ..Default::default()
    };
    assert_eq!(otra.base(), "https://10.0.0.2:1234");
}

#[test]
fn the_client_with_a_csrf_never_prints_the_token() {
    // The client with a KNOWN token does not touch the network: it is built
    // with the token in hand.
    let cfg = ab::BridgeConfig::default();
    let b = ab::AntigravityBridge::with_csrf(&cfg, "f29b6cc2-d1c5-4627-bcb1-18c7537f2f5e")
        .expect("the client must be built");
    // What it exposes is the FINGERPRINT of the token, never the token.
    assert_eq!(b.csrf_sha16().len(), 16);
    assert_ne!(b.csrf_sha16(), "f29b6cc2-d1c5-4627-bcb1-18c7537f2f5e");
    // Without a model in the configuration, the default one is used.
    assert_eq!(b.model(), ab::DEFAULT_MODEL);
    let url = b.method_url("GetAllCascadeTrajectories");
    assert!(url.starts_with("https://127.0.0.1:45157/"));
    assert!(url.contains(ab::SERVICE));
    assert!(url.ends_with("GetAllCascadeTrajectories"));
}

#[test]
fn the_model_of_the_configuration_wins_over_the_default() {
    let cfg = ab::BridgeConfig {
        model: Some("gemini-4-hydrogen-medium".to_string()),
        ..Default::default()
    };
    let b = ab::AntigravityBridge::with_csrf(&cfg, "tok").expect("the client");
    assert_eq!(b.model(), "gemini-4-hydrogen-medium");
}

#[test]
fn the_errors_of_the_bridge_explain_what_happened() {
    use ab::BridgeError::*;
    let http = Http {
        status: 404,
        code: "not_found".to_string(),
        message: "the method does not exist".to_string(),
    };
    let texto = format!("{http}");
    assert!(texto.contains("404"), "{texto}");
    assert!(texto.contains("not_found"), "{texto}");
    assert!(texto.contains("the method does not exist"), "{texto}");

    let texto = format!("{}", Transport("connection refused".to_string()));
    assert!(texto.contains("connection refused"), "{texto}");

    let texto = format!("{}", NoCsrfToken);
    assert!(texto.contains("csrfToken"), "{texto}");

    let texto = format!("{}", BadJson("expected value".to_string()));
    assert!(texto.contains("JSON"), "{texto}");

    let texto = format!("{}", Unexpected("no models".to_string()));
    assert!(texto.contains("no models"), "{texto}");
}
