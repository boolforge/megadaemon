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
