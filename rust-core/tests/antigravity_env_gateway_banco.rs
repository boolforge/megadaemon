//! DEEP BANK of the **environment** and the **gateway** of Antigravity
//! (`antigravity_env` and `antigravity_gateway`).
//!
//! The environment is the userland that Antigravity brings inside its
//! sandbox (git, python3, the NDK, node): MegaDaemon uses it instead of
//! reimplementing it. The gateway publishes the catalog of models in the
//! two dialects.
//!
//! Everything here is PURE or reads the state directory of the daemon: no
//! network, no device.

use megadaemon_core::antigravity_env as ae;
use megadaemon_core::antigravity_gateway as ag;
use serde_json::json;

// ---------------------------------------------------------------------------
// 1. The environment: the tools of the sandbox
// ---------------------------------------------------------------------------

#[test]
fn a_tool_that_does_not_exist_is_not_resolved() {
    assert!(ae::resolve("herramienta-que-no-existe-ni-de-broma").is_none());
    assert!(ae::resolve("").is_none());
    assert!(ae::resolve("../etc/passwd").is_none());
}

#[test]
fn the_catalog_of_the_runtime_does_not_break_without_a_device() {
    // On the host there is no runtime of Antigravity: the catalog is empty
    // or it has entries, but it NEVER breaks and every entry has a stub.
    for limit in [0usize, 1, 10, 400] {
        let c = ae::catalog(limit);
        assert!(
            c.iter().all(|t| !t.stub.is_empty()),
            "every tool must have its launcher"
        );
        assert!(c.len() <= limit.max(1), "the limit is respected");
    }
}

#[test]
fn the_key_tools_are_a_subset_of_the_ones_that_exist() {
    for t in ae::key_tools() {
        assert!(
            ae::KEY_TOOLS.contains(&t.name.as_str()),
            "{} is not a key tool",
            t.name
        );
    }
}

#[test]
fn a_tool_that_is_only_a_launcher_is_not_complete() {
    let t = ae::RuntimeTool {
        name: "git".to_string(),
        stub: "/data/user/0/com.agy/files/runtime/bin/git".to_string(),
        real: None,
        stub_bytes: 12,
        real_bytes: 0,
        ejecutable: false,
    };
    assert!(
        !t.completa(),
        "without the real binary the tool is not complete"
    );
    let json = t.to_json();
    assert_eq!(json["name"], "git");
    assert_eq!(json["stub_bytes"], 12);
    assert_eq!(json["completa"], false);
    assert_eq!(json["real"], serde_json::Value::Null);
}

#[test]
fn a_tool_with_its_real_binary_is_complete() {
    let t = ae::RuntimeTool {
        name: "git".to_string(),
        stub: "/data/user/0/com.agy/files/runtime/bin/git".to_string(),
        real: Some("/data/user/0/com.agy/files/usr/bin/git".to_string()),
        stub_bytes: 12,
        real_bytes: 4096,
        ejecutable: true,
    };
    assert!(t.completa());
    let json = t.to_json();
    assert_eq!(json["completa"], true);
    assert_eq!(json["real_bytes"], 4096);
    assert_eq!(json["ejecutable"], true);
}

#[test]
fn the_tool_declares_its_actions() {
    let defs = ae::tool_definitions();
    let d = &defs[0];
    assert_eq!(d["name"], "antigravity_env");
    let acciones = d["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .expect("the list of the actions");
    assert_eq!(acciones.len(), 3);
    for esperada in ["report", "tool", "catalog"] {
        assert!(
            acciones.iter().any(|a| a == esperada),
            "the action {esperada} is not declared"
        );
    }
}

#[test]
fn the_dispatch_only_answers_to_its_own_name() {
    assert_eq!(ae::dispatch("otro", &json!({})), None);
}

#[test]
fn the_dispatch_asks_for_the_name_of_the_tool() {
    let v = ae::dispatch("antigravity_env", &json!({ "action": "tool" }))
        .expect("the tool always answers");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"], "name is missing");
}

#[test]
fn the_dispatch_answers_with_a_catalog_even_without_a_device() {
    let v = ae::dispatch(
        "antigravity_env",
        &json!({ "action": "catalog", "limit": 5 }),
    )
    .expect("the tool always answers");
    assert_eq!(v["ok"], true);
    assert!(
        v["n"].as_u64().is_some(),
        "the number of tools must be there"
    );
    assert_eq!(v["runtime_bin"], ae::RUNTIME_BIN);
    assert_eq!(v["prefix_bin"], ae::PREFIX_BIN);
}

#[test]
fn the_paths_of_the_environment_are_the_ones_of_the_app() {
    assert_eq!(ae::RUNTIME_BIN, "/data/user/0/com.agy/files/runtime/bin");
    assert_eq!(ae::PREFIX_BIN, "/data/user/0/com.agy/files/usr/bin");
    assert_eq!(ae::CATALOG_LIMIT, 400);
    assert!(ae::KEY_TOOLS.contains(&"git"));
    assert!(ae::KEY_TOOLS.contains(&"python3"));
}

// ---------------------------------------------------------------------------
// 2. The gateway: the catalog of models in the two dialects
// ---------------------------------------------------------------------------

#[test]
fn the_catalog_of_the_openai_dialect_has_the_shape_of_the_api() {
    let v = ag::models_openai();
    assert_eq!(v["object"], "list");
    let data = v["data"].as_array().expect("the list of the models");
    for m in data {
        assert_eq!(m["object"], "model");
        assert!(
            !m["id"].as_str().unwrap_or("").is_empty(),
            "the id must be there"
        );
        assert!(m["owned_by"].is_string());
        assert!(m["display_name"].is_string());
        assert!(m["provider_id"].is_string());
    }
}

#[test]
fn the_catalog_of_the_gemini_dialect_names_the_models_as_the_sdk_does() {
    let v = ag::models_gemini();
    let models = v["models"].as_array().expect("the list of the models");
    for m in models {
        let n = m["name"].as_str().unwrap_or("");
        assert!(n.starts_with("models/"), "the name is {n}");
        assert!(m["displayName"].is_string());
        let metodos = m["supportedGenerationMethods"]
            .as_array()
            .expect("the methods");
        assert!(metodos.iter().any(|x| x == "generateContent"));
        assert!(metodos.iter().any(|x| x == "streamGenerateContent"));
    }
}

#[test]
fn the_two_catalogs_agree_on_the_models() {
    let oai = ag::models_openai();
    let gem = ag::models_gemini();
    let n_oai = oai["data"].as_array().map(|a| a.len()).unwrap_or(0);
    let n_gem = gem["models"].as_array().map(|a| a.len()).unwrap_or(0);
    assert_eq!(n_oai, n_gem, "the two dialects publish the same models");
}

#[test]
fn the_providers_of_the_gateway_are_the_ones_that_are_ready() {
    for p in ag::proveedores_gateway() {
        assert!(p["id"].is_string());
        assert!(
            !p["model"].as_str().unwrap_or("").is_empty(),
            "a provider without a model is not published"
        );
        assert!(p["vendor"].is_string());
        assert!(p["endpoint"].is_string());
    }
}

#[test]
fn the_paths_of_the_gateway_are_the_measured_ones() {
    assert_eq!(ag::MODELS_OPENAI_PATH, "/v1/models");
    assert_eq!(ag::MODELS_GEMINI_PATH, "/v1internal:listModels");
    let traza = ag::traza_path();
    assert!(traza
        .to_string_lossy()
        .ends_with("antigravity_gateway.ndjson"));
}
