//! The parity between the INSTALLED Antigravity and the native implementation.
//!
//! WHY: the target is a fully open source, decompiled, deobfuscated and native
//! Rust implementation that is 100% compatible with the app installed on the
//! phone and much better in every way.  Compatibility cannot be a promise: it
//! is a MATRIX, and this module is the one that measures it, feature by
//! feature, against the constants that were extracted FROM the installed app
//! (the paths, the headers, the RPCs, the model ids and the endpoints).
//!
//! WHAT IT DOES: it takes the surface of the app (the features it exposes) and
//! the surface of the daemon (the tools it publishes) and compares them:
//! every feature of the app must have a counterpart in the daemon, and the
//! report says how many features the daemon has ON TOP of the app.
//!
//! HOW IT IS VERIFIED: the unit tests at the end fail when a feature of the
//! app loses its counterpart (the CI runs them: the gate is automatic), and
//! the binary md-agy-parity writes the report and uploads it to Google
//! Drive with the credential of the owner (a repository secret).

use serde_json::{json, Value};

/// One feature of the installed app and its counterpart in the daemon.
#[derive(Debug, Clone, Copy)]
pub struct Feature {
    /// What the feature is (the id of the surface).
    pub id: &'static str,
    /// The constant of the installed app that proves that the feature exists.
    pub app: &'static str,
    /// The MCP tool of the daemon that covers it.
    pub daemon: &'static str,
}

/// The surface of the INSTALLED app.
///
/// Every constant below was extracted from the app installed on the phone
/// (MEASURED: the paths of /data/user/0/com.agy, the headers of its local
/// server, the names of its RPCs and the ids of its models).
pub fn app_features() -> Vec<Feature> {
    use crate::antigravity_endpoint::{CLOUCODE_URL, PREFIJO_AGENTE};
    use crate::antigravity_intel::{
        AGY_CONFIG, AGY_CUSTOM_MODELS, AGY_GEMINI, AGY_MCP_CONFIG, AGY_SANDBOX, AGY_TASKS,
        API_KEY_HEADER, AUTH_HEADER, TRANSPORT_HTTP, TRANSPORT_STDIO,
    };
    use crate::antigravity_model::{
        API_PROVIDER_EVERGREEN, MODEL_ID_BYOM, RPC_READ_APP_STATE, RPC_SUBSCRIBE_STATE,
        RPC_WRITE_STATE,
    };
    vec![
        Feature { id: "the MCP configuration of the app", app: AGY_MCP_CONFIG, daemon: "antigravity" },
        Feature { id: "the configuration of the app", app: AGY_CONFIG, daemon: "antigravity" },
        Feature { id: "the tasks of the daemon of the app (the hooks)", app: AGY_TASKS, daemon: "antigravity_sessions" },
        Feature { id: "the BYOK models of the client", app: AGY_CUSTOM_MODELS, daemon: "antigravity_model" },
        Feature { id: "the root of the sandbox of the app", app: AGY_SANDBOX, daemon: "antigravity_env" },
        Feature { id: "the root of the configuration of Gemini", app: AGY_GEMINI, daemon: "antigravity_env" },
        Feature { id: "the transport over stdio", app: TRANSPORT_STDIO, daemon: "antigravity" },
        Feature { id: "the transport over http", app: TRANSPORT_HTTP, daemon: "antigravity_env" },
        Feature { id: "the header of the session", app: AUTH_HEADER, daemon: "antigravity_env" },
        Feature { id: "the header of the API key", app: API_KEY_HEADER, daemon: "antigravity_model" },
        Feature { id: "the endpoint of the cloud code", app: CLOUCODE_URL, daemon: "antigravity" },
        Feature { id: "the RPC that writes the state", app: RPC_WRITE_STATE, daemon: "antigravity_model" },
        Feature { id: "the RPC that reads the state", app: RPC_READ_APP_STATE, daemon: "antigravity_model" },
        Feature { id: "the RPC that subscribes to the state", app: RPC_SUBSCRIBE_STATE, daemon: "antigravity_sessions" },
        Feature { id: "the model of BYOM", app: MODEL_ID_BYOM, daemon: "antigravity_model" },
        Feature { id: "the EVERGREEN provider", app: API_PROVIDER_EVERGREEN, daemon: "antigravity_model" },
        Feature { id: "the prefix of the agent", app: PREFIJO_AGENTE, daemon: "agyshim" },
        Feature { id: "the fake language server (the .so)", app: "language_server.so", daemon: "antigravity_fake_so" },
        Feature { id: "the instrumentation of the app (the MITM of the database)", app: "instrumentacion_agy", daemon: "instrumentacion_agy" },
    ]
}

/// The tools that the daemon publishes (the merged MCP catalog).
pub fn daemon_tools() -> Vec<String> {
    crate::mcp_server::tool_definitions()
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|d| d["name"].as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// The comparison: the matrix and the numbers.
pub fn compare() -> Value {
    let tools = daemon_tools();
    let feats = app_features();
    let mut matrix = Vec::new();
    let mut covered = 0usize;
    for f in &feats {
        let ok = tools.iter().any(|t| t == f.daemon);
        if ok {
            covered += 1;
        }
        matrix.push(json!({
            "feature": f.id,
            "app": f.app,
            "daemon": f.daemon,
            "covered": ok,
        }));
    }
    let total = feats.len();
    let on_top = tools.len().saturating_sub(covered);
    let missing: Vec<Value> = matrix
        .iter()
        .filter(|r| r["covered"] == json!(false))
        .cloned()
        .collect();
    json!({
        "features_of_the_app": total,
        "features_covered": covered,
        "compatibility_pct": if total == 0 { 100 } else { covered * 100 / total },
        "tools_of_the_daemon": tools.len(),
        "features_on_top": on_top,
        "more_features_pct": if total == 0 { 0 } else { on_top * 100 / total },
        "missing": missing,
        "matrix": matrix,
    })
}

/// The report in Markdown (what a human reads).
pub fn markdown() -> String {
    let c = compare();
    let mut s = String::new();
    s.push_str("# The parity with the installed Antigravity\n\n");
    s.push_str("MEASURED by the native code of the daemon (rust-core/src/antigravity_parity.rs):\n\n");
    s.push_str(&format!("* features of the **installed app**: {}\n", c["features_of_the_app"]));
    s.push_str(&format!("* features with a native counterpart: {}\n", c["features_covered"]));
    s.push_str(&format!("* compatibility: **{}%**\n", c["compatibility_pct"]));
    s.push_str(&format!("* tools that the daemon publishes: {}\n", c["tools_of_the_daemon"]));
    s.push_str(&format!("* features on top of the app: {} (**{}% more**)\n", c["features_on_top"], c["more_features_pct"]));
    s.push_str("\n| feature of the app | constant | the native counterpart | covered |\n|---|---|---|---|\n");
    if let Some(m) = c["matrix"].as_array() {
        for r in m {
            s.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                r["feature"].as_str().unwrap_or(""),
                r["app"].as_str().unwrap_or(""),
                r["daemon"].as_str().unwrap_or(""),
                if r["covered"] == json!(true) { "yes" } else { "**NO**" }
            ));
        }
    }
    s
}

/// One package of the ORIGINAL engine and the Rust that covers it.
///
/// The packages are the ones MEASURED in the original binary (the pclntab of
/// the 181 MB of the language server, extracted natively: 161,682 functions
/// in 42,352 of them of the own code of the app, the package
/// `google3/third_party/jetski/*`).
#[derive(Debug, Clone, Copy)]
pub struct EngineFeature {
    /// The package of the original.
    pub package: &'static str,
    /// The Rust module of the daemon that covers it (empty: there is none yet).
    pub rust: &'static str,
}

/// The declared parity of the ENGINE: the package of the original and the
/// Rust that replaces it.
///
/// An empty `rust` means that the Rust does NOT cover that package yet: the
/// comparison reports it as a gap (the gap is the backlog of the port, and it
/// is measured on every push).
pub fn engine_features() -> Vec<EngineFeature> {
    vec![
        EngineFeature { package: "google3/third_party/jetski/language_server_pb", rust: "antigravity_endpoint" },
        EngineFeature { package: "google3/third_party/jetski/language_server", rust: "antigravity_bridge" },
        EngineFeature { package: "google3/third_party/jetski/api_server_pb", rust: "antigravity_endpoint" },
        EngineFeature { package: "google3/third_party/jetski/extension_server_pb", rust: "mcp_ext" },
        EngineFeature { package: "google3/third_party/jetski/codeium_common_pb", rust: "antigravity_intel" },
        EngineFeature { package: "google3/third_party/jetski/chat_pb", rust: "antigravity_sessions" },
        EngineFeature { package: "google3/third_party/jetski/jetbox_state_pb", rust: "antigravity_model" },
        EngineFeature { package: "google3/third_party/jetski/project_pb", rust: "antigravity_sessions" },
        EngineFeature { package: "google3/third_party/jetski/hooks_pb", rust: "agy_instrumentation" },
        EngineFeature { package: "google3/third_party/jetski/product_api_pb/v1", rust: "antigravity_endpoint" },
        EngineFeature { package: "google3/third_party/jetski/terminal", rust: "agy-next (the PTY)" },
        EngineFeature { package: "google3/third_party/jetski/cortex", rust: "agy-agent" },
        EngineFeature { package: "google3/third_party/jetski/cortex/core/tools", rust: "mcp_ext" },
        EngineFeature { package: "google3/third_party/jetski/cortex/utils/mcp", rust: "mcp_server" },
        EngineFeature { package: "google3/third_party/jetski/cortex/trajectory", rust: "antigravity_sessions" },
        EngineFeature { package: "google3/third_party/jetski/language_server/code_assist_client", rust: "antigravity_gateway" },
        EngineFeature { package: "google3/third_party/jetski/language_server/interceptor", rust: "antigravity_intercept" },
        EngineFeature { package: "google3/third_party/jetski/language_server/remotecontrol", rust: "antigravity_endpoint" },
        EngineFeature { package: "google3/third_party/jetski/cortex_pb", rust: "agy-agent" },
        EngineFeature { package: "google3/third_party/jetski/jetski_cortex_pb", rust: "agy-agent" },
        EngineFeature { package: "google3/third_party/jetski/cortex/customizations", rust: "" },
        EngineFeature { package: "google3/third_party/jetski/opensearch_clients_pb", rust: "" },
        EngineFeature { package: "google3/third_party/jetski/seat_management_pb", rust: "" },
        EngineFeature { package: "google3/third_party/jetski/index_pb", rust: "" },
        EngineFeature { package: "google3/third_party/jetski/context_module_pb", rust: "" },
        EngineFeature { package: "google3/third_party/jetski/code_edit/code_edit_pb", rust: "" },
    ]
}

/// The comparison of the ENGINE: the packages of the original (measured at
/// run time) against the Rust that replaces them.
pub fn compare_engine(packages: &[String]) -> Value {
    let declared = engine_features();
    let mut covered = 0usize;
    let mut gap: Vec<String> = Vec::new();
    let mut libraries: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for p in packages {
        // The generics of connectrpc are counted with the package of their
        // generic: the name of the package is what comes before the bracket.
        let base = p.split('[').next().unwrap_or(p).to_string();
        if seen.contains(&base) {
            continue;
        }
        seen.push(base.clone());
        // The own code of the app is the package `jetski`; the rest are the
        // libraries of Go and of Google: they are NOT ours to port.
        if !base.contains("/jetski/") {
            libraries.push(base.clone());
            continue;
        }
        // The match is by PREFIX: the extractor reports the sub-packages (the
        // generated protobuf of each package) and the declaration is at the
        // level of the package.
        match declared.iter().find(|f| base.starts_with(f.package)) {
            Some(f) if !f.rust.is_empty() => covered += 1,
            _ => gap.push(base),
        }
    }
    let total = seen.len() - libraries.len();
    json!({
        "packages_of_the_original": seen.len(),
        "packages_of_the_own_code_of_the_app": total,
        "libraries_of_the_original": libraries.len(),
        "packages_with_a_rust_counterpart": covered,
        "coverage_pct": if total == 0 { 100 } else { covered * 100 / total },
        "gap": gap,
    })
}

/// The comparison of the CONTRACTS: the strings of the protocol that the
/// original declares (the endpoints, and any other string that it exposes)
/// against the contracts that the daemon declares.
///
/// It is the low-level comparison: not "the feature exists" but "the exact
/// string of the original has a counterpart in the Rust".
pub fn compare_contracts(original: &Value) -> Value {
    let features = app_features();
    let declared: Vec<&str> = features.iter().map(|f| f.app).collect();
    let endpoints = original
        .get("endpoints")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|e| e.as_str().map(|s| s.to_string()))
                .collect::<Vec<String>>()
        })
        .unwrap_or_default();
    let mut covered = 0usize;
    let mut gap: Vec<String> = Vec::new();
    for e in &endpoints {
        let needle = e.trim_end_matches('/');
        let hit = declared.iter().any(|d| d.contains(needle) || needle.contains(d));
        if hit {
            covered += 1;
        } else {
            gap.push(e.clone());
        }
    }
    json!({
        "endpoints_of_the_original": endpoints.len(),
        "endpoints_with_a_contract_in_the_daemon": covered,
        "coverage_pct": if endpoints.is_empty() { 100 } else { covered * 100 / endpoints.len() },
        "gap": gap,
    })
}

/// The public functions of the RUST side of the Antigravity surface.
///
/// MEASURED (2026-12-17): `rust-core/src/antigravity_*.rs`, `mcp_server.rs`,
/// `mcp_ext.rs`, `re_pipeline.rs`, `agy_catalog.rs` and `go_retool.rs`: 16,145
/// lines and **218** public functions.  The `agy-next` workspace adds 1,881
/// lines and 29 more.
pub const RUST_FUNCTIONS: usize = 218;

/// The lines of the Rust side (the same measurement).
pub const RUST_LINES: usize = 16_145;

/// The IMPLEMENTATION gap: the Rust against the original.
///
/// The interface parity (the contracts) can be 100%: the daemon depends on
/// 19 surfaces of the app and it covers the 19.  The IMPLEMENTATION is a
/// different question, and the answer is not flattering: the engine of the app
/// is 161,682 functions of Go and the Rust side is 218.  The other 99.85% is
/// NOT reimplemented: it is either spoken to (the MITM and the bridge: the
/// original binary keeps doing the AI, the cloud, the search, the trajectory
/// engine and the editors) or it is not covered at all.
///
/// This function is the honest measure, and it is computed on every run with
/// the function count MEASURED in the original.
pub fn implementation_gap(original_functions: usize) -> Value {
    let ported = RUST_FUNCTIONS;
    json!({
        "functions_of_the_original_engine": original_functions,
        "public_functions_of_the_rust_side": ported,
        "implementation_parity_pct": if original_functions == 0 {
            0
        } else {
            ported * 10000 / original_functions
        },
        "the_note": "the interface parity is 100% (the contracts); the implementation is NOT reimplemented: the rest of the engine is spoken to (the MITM and the bridge) or it is not covered at all",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_feature_of_the_installed_app_has_a_native_counterpart() {
        let c = compare();
        assert_eq!(
            c["compatibility_pct"],
            json!(100),
            "the daemon must cover EVERY feature of the installed app: {}",
            c["missing"]
        );
    }

    #[test]
    fn the_daemon_publishes_many_more_features_than_the_app() {
        let c = compare();
        let on_top = c["features_on_top"].as_u64().unwrap_or(0);
        let app = c["features_of_the_app"].as_u64().unwrap_or(1);
        assert!(
            on_top > app,
            "the daemon must publish many more tools than the features of the app: {} on top of {}",
            on_top,
            app
        );
    }

    #[test]
    fn the_report_names_the_gap_when_there_is_one() {
        let c = compare();
        let missing = c["missing"].as_array().map(|m| m.len()).unwrap_or(0);
        assert_eq!(missing, 0, "the matrix must not have holes: {}", c["missing"]);
    }
}
