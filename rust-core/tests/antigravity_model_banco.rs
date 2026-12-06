//! DEEP BANK of the **BYOM** of Antigravity (`antigravity_model`).
//!
//! The custom model of Antigravity is the ONLY model that points to the
//! canonical gateway of MegaDaemon. This bank pins:
//!
//!   * the exact shape of the `ModelInfo`: the SAME fields the GUI of
//!     Antigravity writes, because the reader and the writer are the same
//!     proto;
//!   * the round trip of the state (`app_state_payload` ⇄
//!     `custom_models_from_app_state`), in the FOUR spellings the server
//!     uses (camelCase / snake_case, with and without the `appState`
//!     envelope);
//!   * that the credential of the provider is written WITHOUT breaking the
//!     rest of the `mcp_config.json`.

use megadaemon_core::antigravity_model as am;
use serde_json::json;

// ---------------------------------------------------------------------------
// 1. The ModelInfo: the same fields as the GUI
// ---------------------------------------------------------------------------

#[test]
fn the_model_info_has_the_exact_fields_of_the_gui() {
    // MEASURED (2026-11-22): these are the names the GUI uses, because it
    // is the same proto that reads and writes.
    let info = am::model_info(&am::ModelSpec::default());
    for campo in [
        "modelId",
        "apiProvider",
        "chatModelName",
        "modelName",
        "maxTokens",
        "modelFeatures",
    ] {
        assert!(info.get(campo).is_some(), "the field {campo} is missing");
    }
    assert_eq!(info["modelId"], am::MODEL_ID_BYOM);
    assert_eq!(info["apiProvider"], am::API_PROVIDER_EVERGREEN);
    assert_eq!(info["chatModelName"], "megadaemon");
    assert_eq!(info["modelName"], "http://127.0.0.1:9090");
    assert_eq!(info["maxTokens"], 32_768);
    assert_eq!(info["modelFeatures"]["supportsToolCalls"], true);
    assert_eq!(info["modelFeatures"]["supportsImages"], false);
    assert_eq!(info["modelFeatures"]["supportsThinking"], false);
    assert_eq!(info["modelFeatures"]["zeroShotCapable"], true);
}

#[test]
fn the_spec_of_the_model_carries_what_it_is_given() {
    let spec = am::ModelSpec::new("otro", "http://127.0.0.1:9091");
    assert_eq!(spec.label, "otro");
    assert_eq!(spec.base_url, "http://127.0.0.1:9091");
    // The rest comes from the default.
    assert_eq!(spec.max_tokens, am::DEFAULT_MAX_TOKENS);
    assert!(spec.supports_tool_calls);
    assert!(!spec.supports_images);
    assert!(!spec.supports_thinking);

    let info = am::model_info(&spec);
    assert_eq!(info["chatModelName"], "otro");
    assert_eq!(info["modelName"], "http://127.0.0.1:9091");
}

// ---------------------------------------------------------------------------
// 2. The state of the IDE: the round trip in its four spellings
// ---------------------------------------------------------------------------

#[test]
fn the_state_is_written_under_the_custom_models_config() {
    let modelos = vec![(
        "megadaemon".to_string(),
        am::model_info(&am::ModelSpec::default()),
    )];
    let p = am::app_state_payload(&modelos);
    assert!(p["appState"]["customModelsConfig"]["customModels"]["megadaemon"].is_object());
    // The map is REPLACED as a whole: no half-updated state.
    let v = am::app_state_payload(&[]);
    assert_eq!(
        v["appState"]["customModelsConfig"]["customModels"]
            .as_object()
            .map(|m| m.len()),
        Some(0)
    );
}

#[test]
fn the_state_is_read_back_in_every_spelling() {
    // MEASURED (2026-11-23): the server answers with the names in
    // SNAKE_CASE and the reader looked for camelCase => it always read
    // ZERO models while the model was really registered.
    for state in [
        json!({"customModelsConfig": {"customModels": {"megadaemon": {"chatModelName": "megadaemon"}}}}),
        json!({"custom_models_config": {"custom_models": {"megadaemon": {"chatModelName": "megadaemon"}}}}),
        json!({"appState": {"customModelsConfig": {"customModels": {"megadaemon": {"chatModelName": "megadaemon"}}}}}),
        json!({"appState": {"custom_models_config": {"custom_models": {"megadaemon": {"chatModelName": "megadaemon"}}}}}),
    ] {
        let leidos = am::custom_models_from_app_state(&state);
        assert_eq!(leidos.len(), 1, "the state {state} was not read");
        assert_eq!(leidos[0].0, "megadaemon");
        assert_eq!(leidos[0].1["chatModelName"], "megadaemon");
    }
}

#[test]
fn the_models_that_are_read_come_sorted() {
    let state = json!({"customModelsConfig": {"customModels": {
        "zeta": {}, "alfa": {}, "medio": {}
    }}});
    let leidos = am::custom_models_from_app_state(&state);
    let nombres: Vec<&str> = leidos.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(nombres, vec!["alfa", "medio", "zeta"]);
}

#[test]
fn a_state_without_models_is_empty_and_not_an_error() {
    for state in [
        json!({}),
        json!({"customModelsConfig": {}}),
        json!({"customModelsConfig": {"customModels": []}}),
        json!({"customModelsConfig": {"customModels": "x"}}),
    ] {
        assert!(
            am::custom_models_from_app_state(&state).is_empty(),
            "the state {state} must give no models"
        );
    }
}

// ---------------------------------------------------------------------------
// 3. The summary (no secrets)
// ---------------------------------------------------------------------------

#[test]
fn the_summary_carries_the_readable_fields() {
    let s = am::summary(&am::model_info(&am::ModelSpec::default()));
    assert_eq!(s["label"], "megadaemon");
    assert_eq!(s["model_id"], am::MODEL_ID_BYOM);
    assert_eq!(s["api_provider"], am::API_PROVIDER_EVERGREEN);
    assert_eq!(s["base_url"], "http://127.0.0.1:9090");
    assert_eq!(s["max_tokens"], 32_768);
    assert_eq!(s["supports_tool_calls"], true);
    assert_eq!(s["supports_images"], false);
}

#[test]
fn the_summary_of_an_empty_info_is_empty_and_not_an_error() {
    let s = am::summary(&json!({}));
    assert_eq!(s["label"], "");
    assert_eq!(s["model_id"], "");
    assert_eq!(s["max_tokens"], 0);
    assert_eq!(s["supports_tool_calls"], false);
}

#[test]
fn the_summary_never_carries_the_credential() {
    let mut info = am::model_info(&am::ModelSpec::default());
    info["apiKey"] = json!("VALOR-SECRETO");
    let s = am::summary(&info);
    assert!(!s.to_string().contains("VALOR-SECRETO"), "{s}");
    assert!(!s.to_string().contains("apiKey"), "{s}");
}

// ---------------------------------------------------------------------------
// 4. The credential of the provider
// ---------------------------------------------------------------------------

#[test]
fn the_key_of_the_provider_is_read_from_the_config() {
    let raw = r#"{"providers":{"minimax":{"api_key":"CLAVE"},"otro":{"apiKey":"CLAVE2"}}}"#;
    assert_eq!(am::provider_key(raw, "minimax").as_deref(), Some("CLAVE"));
    assert_eq!(am::provider_key(raw, "otro").as_deref(), Some("CLAVE2"));
    assert_eq!(am::provider_key(raw, "no-existe"), None);
}

#[test]
fn a_broken_config_has_no_key() {
    for raw in [
        "",
        "{",
        "null",
        "{}",
        r#"{"providers":7}"#,
        r#"{"providers":{}}"#,
    ] {
        assert!(
            am::provider_key(raw, "minimax").is_none(),
            "the config {raw:?} has no key"
        );
    }
    // An EMPTY key is no key.
    assert_eq!(
        am::provider_key(r#"{"providers":{"a":{"api_key":""}}}"#, "a"),
        None
    );
}

#[test]
fn the_key_is_written_without_breaking_the_rest_of_the_config() {
    let original = json!({
        "mcpServers": {"megadaemon": {"url": "http://127.0.0.1:9090/mcp"}},
        "providers": {"minimax": {"api_key": "VIEJA"}},
        "theme": "dark"
    })
    .to_string();

    let nuevo = am::patch_provider_key(&original, "minimax", "NUEVA").expect("the patch must work");
    assert_eq!(
        am::provider_key(&nuevo, "minimax").as_deref(),
        Some("NUEVA")
    );

    let v: serde_json::Value = serde_json::from_str(&nuevo).unwrap();
    assert!(
        v["mcpServers"]["megadaemon"].is_object(),
        "the servers survive"
    );
    assert_eq!(v["theme"], "dark", "the rest of the config survives");
}

#[test]
fn the_key_is_written_even_when_there_was_no_provider_before() {
    let nuevo = am::patch_provider_key("{}", "minimax", "NUEVA").expect("the patch must work");
    assert_eq!(
        am::provider_key(&nuevo, "minimax").as_deref(),
        Some("NUEVA")
    );
}

#[test]
fn a_broken_config_is_not_patched() {
    let e = am::patch_provider_key("{not json", "minimax", "NUEVA").unwrap_err();
    assert!(e.contains("JSON"), "the reason must be clear: {e}");
    let e2 = am::patch_provider_key("[1,2]", "minimax", "NUEVA").unwrap_err();
    assert!(e2.contains("object"), "the reason must be clear: {e2}");
}

// ---------------------------------------------------------------------------
// 5. The tool MCP
// ---------------------------------------------------------------------------

#[test]
fn the_tool_declares_its_actions() {
    let defs = am::tool_definitions();
    let d = &defs[0];
    assert_eq!(d["name"], "antigravity_model");
    let acciones = d["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .expect("the list of the actions");
    for esperada in [
        "list",
        "register",
        "remove",
        "provider_key",
        "integrar",
        "integracion_estado",
    ] {
        assert!(
            acciones.iter().any(|a| a == esperada),
            "the action {esperada} is not declared"
        );
    }
}

#[test]
fn the_dispatch_only_answers_to_its_own_name() {
    assert_eq!(am::dispatch("otro", &json!({})), None);
}

#[test]
fn the_writing_actions_ask_for_the_confirmation() {
    // The writes modify the state of the IDE: without confirm they must
    // answer with an error and NOT touch anything.
    for accion in ["register", "remove", "provider_key", "integrar"] {
        let v = am::dispatch("antigravity_model", &json!({ "action": accion }))
            .expect("the tool always answers");
        assert_eq!(
            v["ok"], false,
            "the action {accion} must ask for confirmation"
        );
        assert_eq!(v["error"], "confirm_required");
    }
}

#[test]
fn the_audit_of_the_integration_answers_even_without_the_ide() {
    // Without the language server the audit says that it could not open
    // the bridge, but it still answers with the four points.
    let v = am::dispatch(
        "antigravity_model",
        &json!({ "action": "integracion_estado" }),
    )
    .expect("the tool always answers");
    assert!(v.get("ok").is_some(), "the audit must answer");
    assert!(v["resumen"].is_object(), "with its summary");
    assert!(v["endpoint_ls"].is_object(), "with the endpoint");
    assert!(v["gate_gui"].is_object(), "with the gate");
}

#[test]
fn the_constants_of_the_byom_are_the_measured_ones() {
    assert_eq!(am::MODEL_ID_BYOM, "GOOGLE_GEMINI_INTERNAL_BYOM");
    assert_eq!(am::API_PROVIDER_EVERGREEN, "API_PROVIDER_GOOGLE_EVERGREEN");
    assert_eq!(am::DEFAULT_LABEL, "megadaemon");
    assert_eq!(am::DEFAULT_BASE_URL, "http://127.0.0.1:9090");
    assert_eq!(am::DEFAULT_MAX_TOKENS, 32_768);
    assert_eq!(am::RPC_WRITE_STATE, "JetboxWriteState");
    assert_eq!(am::RPC_READ_APP_STATE, "JetboxReadAppState");
    assert_eq!(am::RPC_SUBSCRIBE_STATE, "JetboxSubscribeToState");
}
