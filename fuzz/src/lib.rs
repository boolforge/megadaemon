//! Mirror of the parsers of MegaDaemon for the fuzzing lane.
//!
//! The source files are the ONES OF THE DAEMON (rust-core/src/...), included
//! with #[path].  Only the modules that the parsers need are compiled, with
//! stubs for the ones that talk to the device (android, cockpit_server), for
//! the configuration (effective_config, which here returns the DEFAULTS, the
//! same as a fresh installation) and for the two modules that need SQLite
//! (csc_verify) or the catalog of the apps (app_intel).
#![allow(dead_code, unused_imports, unused_variables)]

/// The configuration of the daemon: here the DEFAULTS, because the real one
/// reads a file that does not exist in the sandbox.
pub mod effective_config {
    pub fn u64_de(_key: &str, default: u64) -> u64 {
        default
    }
    pub fn i64_de(_key: &str, default: i64) -> i64 {
        default
    }
    pub fn f64_de(_key: &str, default: f64) -> f64 {
        default
    }
    pub fn string_de(_key: &str, default: &str) -> String {
        default.to_string()
    }
    pub fn bool_de(_key: &str, default: bool) -> bool {
        default
    }
}

/// The bridge with the device: there is no device here, so the commands fail
/// exactly like they do when the phone is not rooted.
pub mod android {
    #[derive(Debug, Clone)]
    pub struct ExecResult {
        pub stdout: String,
        pub stderr: String,
        pub code: Option<i32>,
        pub timed_out: bool,
        pub duration_ms: u64,
        pub truncated: bool,
    }

    impl ExecResult {
        pub fn to_json(&self) -> serde_json::Value {
            serde_json::json!({ "stdout": self.stdout, "code": self.code })
        }
        pub fn combined(&self) -> String {
            self.stdout.clone()
        }
    }

    pub fn root_exec(_command: &str, _timeout_ms: u64, _max_chars: usize) -> ExecResult {
        ExecResult {
            stdout: String::new(),
            stderr: "sin dispositivo".to_string(),
            code: None,
            timed_out: false,
            duration_ms: 0,
            truncated: false,
        }
    }

    /// The audit trail: here it goes nowhere.
    pub fn audit(_event: &str, _detail: &serde_json::Value) {}

    pub fn sh_quote(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('\'');
        for c in s.chars() {
            if c == '\'' {
                out.push_str("'\\''");
            } else {
                out.push(c);
            }
        }
        out.push('\'');
        out
    }
}

/// The state directory of the daemon.
pub mod cockpit_server {
    pub fn state_dir() -> String {
        std::env::temp_dir()
            .join("megadaemon-fuzz")
            .to_string_lossy()
            .into_owned()
    }
}

/// The verifier of the CSC files: the real one needs SQLite, here only the
/// shape that the root occlusion uses.
pub mod csc_verify {
    pub const FEATURE: &str = "CscFeature_VoiceCall_ConfigRecording";
    pub const VARIANT_PLAIN: &str = "RecordingAllowed";
    pub const VARIANT_DISCLAIMER: &str = "RecordingAllowedWithDisclaimer";

    pub fn decode_csc_file(bytes: &[u8]) -> (Option<String>, &'static str, Option<String>) {
        if bytes.starts_with(b"<?xml") || bytes.starts_with(b"<SamsungMobileFeature") {
            return (
                Some(String::from_utf8_lossy(bytes).to_string()),
                "plain",
                None,
            );
        }
        (None, "none", None)
    }

    pub fn classify_variant(_text: &str) -> Option<&'static str> {
        None
    }
}

/// The catalog of the DDA files (the real one needs SQLite): here only the
/// shape that the format oracle uses.
pub mod daad {
    #[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
    pub struct DDBAnalysis {
        pub is_daad: bool,
        pub confidence: f64,
        pub confidence_label: String,
        pub version: Option<String>,
        pub platform: String,
        pub language: String,
        pub reason: String,
        pub payload_offset: usize,
        pub payload_size: usize,
        pub ddb_format: Option<String>,
    }

    pub struct DAADBytecodeParser;

    impl DAADBytecodeParser {
        pub fn parse_ddb(_data: &[u8], _filename: &str) -> DDBAnalysis {
            DDBAnalysis::default()
        }
    }
}

/// The catalog of the apps: here only the three functions that the
/// inventory of the APKs uses.
pub mod app_intel {
    pub fn extract_endpoints(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        for piece in text.split(|c: char| c.is_whitespace() || c == '"') {
            if piece.starts_with("http://") || piece.starts_with("https://") {
                out.push(piece.to_string());
            }
        }
        out
    }

    pub fn detect_patcher_toolkit_detail(_text: &str) -> Vec<serde_json::Value> {
        Vec::new()
    }

    pub fn verdict_for(_record: &serde_json::Value) -> serde_json::Value {
        serde_json::json!({ "verdict": "unknown" })
    }
}

#[path = "../../rust-core/src/util_text.rs"]
pub mod util_text;
#[path = "../../rust-core/src/rom_migration.rs"]
pub mod rom_migration;
#[path = "../../rust-core/src/format_oracle.rs"]
pub mod format_oracle;
#[path = "../../rust-core/src/apk_inventory.rs"]
pub mod apk_inventory;
#[path = "../../rust-core/src/root_occlusion.rs"]
pub mod root_occlusion;
#[path = "../../rust-core/src/magisk_module.rs"]
pub mod magisk_module;
#[path = "../../rust-core/src/dex_decompile.rs"]
pub mod dex_decompile;
#[path = "../../rust-core/src/apk_deobfuscator.rs"]
pub mod apk_deobfuscator;
#[path = "../../rust-core/src/daad_unpack.rs"]
pub mod daad_unpack;
#[path = "../../rust-core/src/store_manager.rs"]
pub mod store_manager;
#[path = "../../rust-core/src/adb_client.rs"]
pub mod adb_client;
#[path = "../../rust-core/src/entropy.rs"]
pub mod entropy;
#[path = "../../rust-core/src/kaitai_imhex.rs"]
pub mod kaitai_imhex;
#[path = "../../rust-core/src/pattern.rs"]
pub mod pattern;
#[path = "../../rust-core/src/pointers.rs"]
pub mod pointers;
#[path = "../../rust-core/src/snapshot.rs"]
pub mod snapshot;
#[path = "../../rust-core/src/http_transfer.rs"]
pub mod http_transfer;
#[path = "../../rust-core/src/channel.rs"]
pub mod channel;
/// MEASURED (2026-12-11, the integration): the channel of the daemon calls
/// the read-back of the publications and the reason of a dead tunnel.  The
/// read-back is PURE (the HTTP is injected), so the mirror includes it like
/// the other pure modules of the daemon.
#[path = "../../rust-core/src/verificacion.rs"]
pub mod verificacion;
/// MEASURED (2026-12-11, the integration): the channel of the daemon asks
/// `self_repair` why a URL of the tunnel is not valid.  That module is the
/// repair of the DEVICE, so the mirror stubs it with the two functions that
/// are PURE (the URL is checked here, the device is not there).
pub mod self_repair {
    /// Why the URL is NOT valid (empty = valid).
    pub fn motivo_url_tunel(url: &str) -> String {
        let u = url.trim();
        if u.is_empty() {
            return "the URL is empty".to_string();
        }
        let Some((scheme, resto)) = u.split_once("://") else {
            return format!("{u} is not an http(s) URL");
        };
        if scheme != "http" && scheme != "https" {
            return format!("{u} is not an http(s) URL");
        }
        let host = resto.split(['/', ':']).next().unwrap_or("");
        if !host.ends_with(".trycloudflare.com") {
            return format!("{host} is not a quick tunnel host (*.trycloudflare.com)");
        }
        let primero = host.split('.').next().unwrap_or("");
        if primero == "api" {
            return format!("{host} is the URL of the API, not a tunnel");
        }
        if primero == "developers" {
            return format!("{host} is the URL of developers, not a tunnel");
        }
        String::new()
    }

    /// Is the URL valid?
    pub fn url_tunel_valida(url: &str) -> bool {
        motivo_url_tunel(url).is_empty()
    }
}
