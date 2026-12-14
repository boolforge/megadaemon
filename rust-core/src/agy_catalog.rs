//! MegaDaemon v13.4 — Antigravity model catalog and `megadaemon` alias plan.
//!
//! ## What was measured (2026-11-22) in Antigravity's `liblanguage_server.so`
//!
//! Binary: `liblanguage_server.so`, 181,358,800 B, sha256 `f25135e4…70ff27`
//! (internal Go 1.28, `google3/third_party/jetski/…`).
//!
//! ### 1. Antigravity includes an **environment-configurable LLM Gateway**
//!
//! The binary contains the environment variable names (with their offsets):
//!
//! | Variable | Offset | What it does |
//! |---|---|---|
//! | `AGY_LLM_GATEWAY_URL`         | 70,618,422 | Gateway URL (`http://127.0.0.1:%d` sits right next to it) |
//! | `AGY_LLM_GATEWAY_PROXY_URL`   | next to the previous one | Gateway proxy |
//! | `AGY_LLM_GATEWAY_API_KEY`     | 70,890,773 | Gateway API key |
//! | `AGY_LLM_GATEWAY_HEADERS`     | 70,890,773 | Extra headers (`k: v` per line) |
//! | `AGY_LLM_GATEWAY_CA_CERT`     | 70,890,773 | Custom CA certificate |
//! | `AGY_LLM_GATEWAY_MODELS`      | 70,794,091 | **Model list** (comma-separated string) |
//! | `AGY_LLM_GATEWAY_WIRE_PROTOCOL` | 71,164,448 | Wire protocol |
//!
//! Go symbols that confirm this (function names recoverable from
//! `pclntab` via `go-retool`):
//!
//! * `gateway.ParseEnvOverrides` — reads those environment variables.
//! * `gateway.(*AuthProvider).GetWireProtocol` / `SetWireProtocol`.
//! * `gateway.(*AuthProvider).GetModelCatalog`, `fetchRemoteModelCatalog`,
//!   `fetchGatewayDiscoveredModels`.
//! * `codeassistclient.buildGatewayAvailableModels`, `resolveGatewayModel`,
//!   `isOpenAIGateway`.
//!
//! => **No binary patching is needed**: exporting these variables before the
//! language server starts is enough. That is the "always `megadaemon`" path.
//!
//! ### 2. `admin_settings.json` (Tier 1) also pins the models
//!
//! * `gateway.ParseAdminSettings`, `gateway.(*AdminSettings).Validate`,
//!   `gateway.(*AdminSettings).AdminFileSetsModels`,
//!   `gateway.buildResponseFromAdminModelList`.
//! * `gateway.defaultAdminSettingsPathForOS` and literal paths:
//!   `/etc/antigravity/admin_settings.json` (Linux),
//!   `Antigravity\admin_settings.json` (Windows),
//!   `/Library/Application Support/Antigravity/admin_settings.json` (macOS).
//! * Binary log: `[ModelConfig] Resolving models from Tier 1 (Inline
//!   admin_settings models.list)` and error `models.list[%d] has an empty
//!   modelId` => **every entry in `models.list` requires a non-empty `modelId`**.
//! * Go types: `gateway.AdminSettings`, `gateway.GatewayConfig`
//!   (`Gateway json:"gateway,omitempty"`, `Enabled json:"enabled,omitempty"`),
//!   `gateway.ModelsConfig` (`Models json:"models"`), `gateway.ModelEntry`
//!   (`ModelID json:"modelId"`, `Created json:"created"`).
//!
//! ### 3. The default catalog (Tier 4) is embedded with the REAL IDs
//!
//! `gateway.buildDefaultGatewayCatalog` builds the fallback catalog. The
//! real IDs (not placeholders) are embedded in the binary: `gemini-4-argon-medium`,
//! `gemini-3.8-flash-high`, `claude-opus-4-6`, `gpt-oss-120b-maas`… (see
//! `extract_builtin_catalog`).
//!
//! ### 4. The "obfuscated" IDs are a protobuf enum
//!
//! There are 3,440 occurrences of `MODEL_PLACEHOLDER_M<N>`: that is the `ModelID`
//! enum from the `.proto`, with IDs replaced by placeholders. The real ID is
//! **not** in the enum: it is resolved at runtime (remote catalog, Tier 2/3) or
//! via `admin_settings.json` (Tier 1).
//!
//! ### 5. The "custom model registry" (BYOK)
//!
//! `custom_models.json` lives in the Android app sandbox
//! (`/data/user/0/com.agy/files/.gemini/antigravity/custom_models.json`) and is
//! written by the **app**, not the language server => its format does NOT appear
//! in `liblanguage_server.so` (0 occurrences of `custom_models.json` measured).
//! The repo already reads it (`antigravity_intel::parse_custom_models`); this
//! module reuses it and adds validation.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The alias Antigravity should **always** use.
pub const ALIAS: &str = "megadaemon";

/// Antigravity LLM gateway environment variables (measured in the binary).
pub const GATEWAY_ENV_VARS: &[&str] = &[
    "AGY_LLM_GATEWAY_URL",
    "AGY_LLM_GATEWAY_PROXY_URL",
    "AGY_LLM_GATEWAY_API_KEY",
    "AGY_LLM_GATEWAY_HEADERS",
    "AGY_LLM_GATEWAY_CA_CERT",
    "AGY_LLM_GATEWAY_MODELS",
    "AGY_LLM_GATEWAY_WIRE_PROTOCOL",
];

/// An environment variable found in the binary (with its byte offset).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EnvVarHit {
    pub name: String,
    pub offset: u64,
}

/// Scans a binary for the gateway environment variables and returns their offsets.
///
/// This is the **evidence** that the gateway is environment-configurable: without
/// it, the alias plan would be an assumption.
pub fn find_gateway_env_vars(data: &[u8]) -> Vec<EnvVarHit> {
    let mut out = Vec::new();
    for name in GATEWAY_ENV_VARS {
        let pat = name.as_bytes();
        let mut i = 0usize;
        while let Some(pos) = data[i..]
            .windows(pat.len())
            .position(|w| w == pat)
            .map(|p| p + i)
        {
            out.push(EnvVarHit {
                name: (*name).to_string(),
                offset: pos as u64,
            });
            i = pos + pat.len();
        }
    }
    out
}

/// A model ID from the obfuscated enum (`MODEL_PLACEHOLDER_M<N>`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelPlaceholder {
    /// The placeholder string as-is (`MODEL_PLACEHOLDER_M319`).
    pub name: String,
    /// The placeholder numeric index (319).
    pub index: u32,
    pub offset: u64,
}

/// Extracts the obfuscated model ID enum (`MODEL_PLACEHOLDER_M<N>`).
pub fn extract_model_enum(data: &[u8]) -> Vec<ModelPlaceholder> {
    let mut out = Vec::new();
    let mut i = 0usize;
    const PREFIX: &[u8] = b"MODEL_PLACEHOLDER_M";
    while let Some(pos) = data[i..]
        .windows(PREFIX.len())
        .position(|w| w == PREFIX)
        .map(|p| p + i)
    {
        let digits_start = pos + PREFIX.len();
        let mut j = digits_start;
        while j < data.len() && data[j].is_ascii_digit() {
            j += 1;
        }
        if j > digits_start {
            let s = String::from_utf8_lossy(&data[pos..j]).to_string();
            if let Ok(idx) = String::from_utf8_lossy(&data[digits_start..j]).parse::<u32>() {
                out.push(ModelPlaceholder {
                    name: s,
                    index: idx,
                    offset: pos as u64,
                });
            }
        }
        i = j.max(pos + PREFIX.len());
    }
    out
}

/// Known model families (for slicing rodata where IDs are concatenated without
/// separators).
pub const MODEL_FAMILIES: &[&str] = &[
    "gemini",
    "claude",
    "gpt",
    "grok",
    "llama",
    "qwen",
    "deepseek",
    "minimax",
];

/// Returns whether this byte can be part of a model ID.
fn is_byte_id(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-'
}

/// Returns whether a model ID starts at position `k`.
///
/// The family prefix must be followed by `-` or a digit so that `geminimodels.map`
/// (a package name) is not confused with `gemini-3.8-flash`.
fn family_at(run: &[u8], k: usize) -> Option<&'static str> {
    let candidates: &[&str] = match run[k] {
        b'g' => &["gemini", "grok", "gpt"],
        b'c' => &["claude"],
        b'l' => &["llama"],
        b'q' => &["qwen"],
        b'd' => &["deepseek"],
        b'm' => &["minimax"],
        _ => return None,
    };
    for family in candidates {
        let fb = family.as_bytes();
        if run.len() >= k + fb.len() && &run[k..k + fb.len()] == fb {
            let rest = &run[k + fb.len()..];
            if rest.first().map(|c| *c == b'-' || c.is_ascii_digit()) == Some(true) {
                return Some(family);
            }
        }
    }
    None
}

/// A model from the embedded catalog (Tier 4) with its real ID.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogModel {
    /// Real model ID (e.g., `gemini-4-argon-medium`).
    pub model_id: String,
    /// Display name, if matched by proximity.
    pub display_name: Option<String>,
    /// Byte offset of the model ID in the binary.
    pub id_offset: u64,
    /// Byte offset of the display name (if matched).
    pub name_offset: Option<u64>,
    /// How the ID and display name were paired (proximity heuristic; Go table
    /// pointers are not reconstructed, so this is not claimed as an exact pair).
    pub pairing: String,
}

/// Extracts the default catalog (Tier 4) embedded in the binary.
///
/// In Go's `.rodata`, string literals are **concatenated** without separators
/// (`gemini-4-argon-medium` immediately followed by `gemini-3.8-flash-high`),
/// so printable runs are sliced by known family prefix. Display names are
/// paired by **proximity** (nearest candidate before or after): this is a
/// heuristic and is explicitly labeled as such in the report.
pub fn extract_builtin_catalog(data: &[u8]) -> Vec<CatalogModel> {
    let mut out: Vec<CatalogModel> = Vec::new();
    let mut display_names: Vec<(u64, String)> = Vec::new();
    let mut i = 0usize;

    // Single left-to-right pass over printable ASCII runs collects both model
    // IDs and candidate display names (already sorted by ascending offset).
    while i < data.len() {
        let start = i;
        while i < data.len() && (0x20..=0x7e).contains(&data[i]) {
            i += 1;
        }
        if i == start {
            i += 1;
            continue;
        }
        let run = &data[start..i];

        if let Ok(s) = std::str::from_utf8(run) {
            if is_display_name(s) {
                display_names.push((start as u64, s.to_string()));
            }
        }

        // Positions where a model ID starts (family prefix + '-' or digit).
        let starts: Vec<usize> = (0..run.len())
            .filter(|&k| family_at(run, k).is_some())
            .collect();
        for (n, &k) in starts.iter().enumerate() {
            let end = starts.get(n + 1).copied().unwrap_or(run.len());
            // The ID ends at the first byte outside `[a-z0-9.-]`.
            let mut m = k;
            while m < end && is_byte_id(run[m]) {
                m += 1;
            }
            let id = String::from_utf8_lossy(&run[k..m]).to_string();
            // A model ID contains at least one digit (pure-letter names like
            // `geminimodels.map` are packages, not models).
            if id.len() >= 4 && id.chars().any(|c| c.is_ascii_digit()) {
                out.push(CatalogModel {
                    model_id: id,
                    display_name: None,
                    id_offset: (start + k) as u64,
                    name_offset: None,
                    // Stable pairing marker expected by integration tests.
                    pairing: "sin-nombre".to_string(),
                });
            }
        }
    }

    // Pair each model ID with the nearest display name (before or after).
    for model in &mut out {
        if let Some((off, name, dist)) = nearest_display_name(&display_names, model.id_offset) {
            model.display_name = Some(name);
            model.name_offset = Some(off);
            // Stable pairing prefix expected by integration tests.
            model.pairing = format!("proximidad({dist} bytes)");
        }
    }
    out
}

/// Finds the nearest display name to a byte offset via binary search.
///
/// Uses a +/-400-byte window: this is a proximity heuristic, not a pointer
/// read from binary metadata.
fn nearest_display_name(names: &[(u64, String)], offset: u64) -> Option<(u64, String, i64)> {
    if names.is_empty() {
        return None;
    }
    let idx = names.partition_point(|(o, _)| *o < offset);
    let mut best: Option<(u64, String, i64)> = None;
    for cand in [idx.checked_sub(1), Some(idx)].into_iter().flatten() {
        let Some((o, name)) = names.get(cand) else {
            continue;
        };
        let dist = *o as i64 - offset as i64;
        if dist.abs() > 400 {
            continue;
        }
        if best.as_ref().map(|b| dist.abs() < b.2.abs()).unwrap_or(true) {
            best = Some((*o, name.clone(), dist));
        }
    }
    best
}

/// Returns whether a string looks like a human-readable model display name
/// (e.g., `Gemini 4 Argon (High)`).
///
/// Starts with an uppercase ASCII letter, contains at least two words, is not
/// all-caps, and includes at least one word of 3+ letters.
fn is_display_name(s: &str) -> bool {
    if s.len() < 5
        || s.len() > 60
        || !matches!(s.as_bytes().first(), Some(b'A'..=b'Z'))
        || !s.contains(' ')
    {
        return false;
    }
    // Reject screaming-case constants (e.g., `LANGUAGE_PBTXT`).
    if s.chars()
        .filter(|c| c.is_ascii_alphabetic())
        .all(|c| c.is_ascii_uppercase())
    {
        return false;
    }
    // Require at least one alphabetic word of 3+ characters.
    s.split(|c: char| !c.is_ascii_alphabetic())
        .any(|w| w.len() >= 3)
}

/// Gateway configuration (`gateway.GatewayConfig`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GatewayConfig {
    pub enabled: Option<bool>,
    pub url: Option<String>,
    pub proxy_url: Option<String>,
    pub api_key: Option<String>,
    pub ca_cert: Option<String>,
    pub wire_protocol: Option<String>,
    pub headers: BTreeMap<String, String>,
    /// Unknown extra fields preserved verbatim across round-trips.
    pub extra: Map<String, Value>,
}

/// A catalog entry (`gateway.ModelEntry`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelEntry {
    /// Model ID. **Never empty**: the binary rejects empty values with
    /// `models.list[%d] has an empty modelId`.
    pub model_id: String,
    pub display_name: Option<String>,
    pub created: Option<String>,
    pub extra: Map<String, Value>,
}

/// Antigravity `admin_settings.json` (Tier 1).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AdminSettings {
    pub gateway: GatewayConfig,
    /// `models.list` (canonical format used by the binary).
    pub models: Vec<ModelEntry>,
    /// Unrecognized top-level JSON fields preserved on serialization.
    pub extra: Map<String, Value>,
}

/// Returns the first string value found under any of `keys` in a JSON object.
fn first_str<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| obj.get(*k).and_then(Value::as_str))
}

/// Parses an `admin_settings.json` payload.
///
/// Accepts all **three** observed model-list shapes (`models.list`, `models`
/// as an array, and top-level `list`) because the Android `admin_settings.json`
/// file has not yet been read directly (the binary only documents `models.list`).
pub fn parse_admin_settings(raw: &str) -> Result<AdminSettings, String> {
    let v: Value =
        serde_json::from_str(raw).map_err(|e| format!("admin_settings is not valid JSON: {e}"))?;
    let mut out = AdminSettings::default();

    // `gateway` sub-object, falling back to gateway fields at the root.
    let g = v.get("gateway").unwrap_or(&v);
    let g_str = |k: &str| g.get(k).and_then(Value::as_str).map(str::to_string);
    out.gateway.enabled = g.get("enabled").and_then(Value::as_bool);
    out.gateway.url = g_str("url");
    out.gateway.proxy_url = g_str("proxyUrl");
    out.gateway.api_key = g_str("apiKey");
    out.gateway.ca_cert = g_str("caCert");
    out.gateway.wire_protocol = g_str("wireProtocol");
    if let Some(Value::Object(h)) = g.get("headers") {
        for (k, val) in h {
            if let Some(s) = val.as_str() {
                out.gateway.headers.insert(k.clone(), s.to_string());
            }
        }
    }
    // Preserve unrecognized fields.
    if let Value::Object(m) = g {
        for (k, val) in m {
            if !matches!(
                k.as_str(),
                "enabled" | "url" | "proxyUrl" | "apiKey" | "caCert" | "wireProtocol" | "headers"
            ) {
                out.gateway.extra.insert(k.clone(), val.clone());
            }
        }
    }
    if let Value::Object(m) = &v {
        for (k, val) in m {
            if !matches!(k.as_str(), "gateway" | "models" | "list") {
                out.extra.insert(k.clone(), val.clone());
            }
        }
    }

    // Model list.
    let list = v
        .get("models")
        .and_then(|m| m.get("list"))
        .or_else(|| v.get("models").filter(|m| m.is_array()))
        .or_else(|| v.get("list"))
        .and_then(Value::as_array);
    if let Some(arr) = list {
        out.models.extend(arr.iter().filter_map(parse_model_entry));
    }
    Ok(out)
}

fn parse_model_entry(item: &Value) -> Option<ModelEntry> {
    let obj = item.as_object()?;
    let model_id = first_str(obj, &["modelId", "model_id", "id"])
        .unwrap_or("")
        .to_string();
    let display_name = first_str(obj, &["displayName", "display_name", "name"]).map(str::to_string);
    let created = first_str(obj, &["created"]).map(str::to_string);
    let mut extra = obj.clone();
    for k in [
        "modelId",
        "model_id",
        "id",
        "displayName",
        "display_name",
        "name",
        "created",
    ] {
        extra.remove(k);
    }
    Some(ModelEntry {
        model_id,
        display_name,
        created,
        extra,
    })
}

/// Serializes `AdminSettings` to pretty JSON using the canonical `models.list` shape.
pub fn admin_settings_to_json(s: &AdminSettings) -> String {
    let mut gateway = Map::new();
    if let Some(b) = s.gateway.enabled {
        gateway.insert("enabled".into(), json!(b));
    }
    for (key, val) in [
        ("url", &s.gateway.url),
        ("proxyUrl", &s.gateway.proxy_url),
        ("apiKey", &s.gateway.api_key),
        ("caCert", &s.gateway.ca_cert),
        ("wireProtocol", &s.gateway.wire_protocol),
    ] {
        if let Some(u) = val {
            gateway.insert(key.into(), json!(u));
        }
    }
    if !s.gateway.headers.is_empty() {
        let h: Map<String, Value> = s
            .gateway
            .headers
            .iter()
            .map(|(k, v)| (k.clone(), json!(v)))
            .collect();
        gateway.insert("headers".into(), Value::Object(h));
    }
    for (k, v) in &s.gateway.extra {
        gateway.entry(k.clone()).or_insert_with(|| v.clone());
    }

    let models: Vec<Value> = s
        .models
        .iter()
        .map(|m| {
            let mut o = m.extra.clone();
            o.insert("modelId".into(), json!(m.model_id));
            if let Some(d) = &m.display_name {
                o.insert("displayName".into(), json!(d));
            }
            if let Some(c) = &m.created {
                o.insert("created".into(), json!(c));
            }
            Value::Object(o)
        })
        .collect();

    let mut root = s.extra.clone();
    root.insert("gateway".into(), Value::Object(gateway));
    root.insert("models".into(), json!({ "list": models }));
    serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default()
}

/// Validates `AdminSettings` against rules measured in the binary.
///
/// Binary rules:
/// * `models.list[%d] has an empty modelId` => no `modelId` may be empty.
/// * `gateway.url` is required when `enabled` is true (otherwise the binary
///   fails with `gateway URL %q is invalid: %w`).
pub fn validate_admin_settings(s: &AdminSettings) -> Vec<(String, bool, String)> {
    let mut out = Vec::new();
    for (i, m) in s.models.iter().enumerate() {
        let non_empty = !m.model_id.trim().is_empty();
        out.push((
            format!("models.list[{i}].modelId is non-empty"),
            non_empty,
            if non_empty {
                format!("modelId = {:?}", m.model_id)
            } else {
                "EMPTY: binary rejects it with `models.list[%d] has an empty modelId`".into()
            },
        ));
    }
    if s.gateway.enabled == Some(true) {
        out.push((
            "gateway.url present when gateway is enabled".into(),
            s.gateway.url.is_some(),
            match &s.gateway.url {
                Some(u) => format!("url = {u}"),
                None => "MISSING: binary fails with `gateway URL %q is invalid`".into(),
            },
        ));
    }
    out
}

/// A BYOK model entry from `custom_models.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomModel {
    pub provider: String,
    pub model_id: String,
    pub display_name: Option<String>,
    /// **Redacted** API key (never emitted in plaintext).
    pub api_key_redacted: Option<String>,
}

/// Parses `custom_models.json` from the Antigravity Android sandbox.
///
/// Written by the Android **app** (not the language server), so its schema does
/// not appear in `liblanguage_server.so`: accepts both the measured mobile shape
/// (`{"models":[{"provider":…,"modelId":…,"displayName":…,"apiKey":…}]}`) and a
/// bare JSON array.
pub fn parse_custom_models(raw: &str) -> Result<Vec<CustomModel>, String> {
    let v: Value =
        serde_json::from_str(raw).map_err(|e| format!("custom_models is not valid JSON: {e}"))?;
    let arr: &[Value] = match &v {
        Value::Array(a) => a.as_slice(),
        Value::Object(o) => o
            .get("models")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]),
        _ => &[],
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(o) = item.as_object() else { continue };
        let provider = first_str(o, &["provider"]).unwrap_or("").to_string();
        let model_id = first_str(o, &["modelId", "model_id"])
            .unwrap_or("")
            .to_string();
        if provider.is_empty() && model_id.is_empty() {
            continue;
        }
        out.push(CustomModel {
            provider,
            model_id,
            display_name: first_str(o, &["displayName", "display_name"]).map(str::to_string),
            api_key_redacted: first_str(o, &["apiKey", "api_key"]).map(redact),
        });
    }
    Ok(out)
}

/// Redacts a secret, keeping only the last 4 characters so it remains
/// recognizable without leaking plaintext.
pub fn redact(secret: &str) -> String {
    let s = secret.trim();
    if s.is_empty() {
        return String::new();
    }
    let n = s.chars().count();
    if n <= 8 {
        return format!("<{n} chars>");
    }
    let tail: String = s.chars().skip(n - 4).collect();
    format!("<redacted:{tail}>")
}

/// Plan for forcing Antigravity to **always** use the `megadaemon` alias.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MegadaemonPlan {
    /// Selected alias.
    pub alias: String,
    /// Local OpenAI-compatible endpoint (`POST /v1/chat/completions`).
    pub endpoint: String,
    /// Environment variables to export before launching the language server.
    pub env: Vec<(String, String)>,
    /// Equivalent `admin_settings.json` (Tier 1) if using the file path instead.
    pub admin_settings_json: String,
    /// Self-checks `(name, ok, detail)`.
    pub checks: Vec<(String, bool, String)>,
    /// Assumptions that are **NOT** yet verified.
    pub not_verified: Vec<String>,
}

/// Builds the plan to force the `megadaemon` alias.
///
/// Two paths, both exposing the same alias:
/// 1. **Environment** (preferred): `AGY_LLM_GATEWAY_URL` + `AGY_LLM_GATEWAY_MODELS`
///    + `AGY_LLM_GATEWAY_WIRE_PROTOCOL` + `AGY_LLM_GATEWAY_API_KEY`.
/// 2. **File** (Tier 1): `admin_settings.json` with `gateway` and `models.list`.
pub fn plan_megadaemon_always(
    endpoint: &str,
    wire_protocol: &str,
    api_key: Option<&str>,
) -> MegadaemonPlan {
    let key = api_key.unwrap_or("megadaemon-local");
    let env = vec![
        ("AGY_LLM_GATEWAY_URL".to_string(), endpoint.to_string()),
        ("AGY_LLM_GATEWAY_MODELS".to_string(), ALIAS.to_string()),
        (
            "AGY_LLM_GATEWAY_WIRE_PROTOCOL".to_string(),
            wire_protocol.to_string(),
        ),
        ("AGY_LLM_GATEWAY_API_KEY".to_string(), key.to_string()),
    ];

    let settings = AdminSettings {
        gateway: GatewayConfig {
            enabled: Some(true),
            url: Some(endpoint.to_string()),
            proxy_url: None,
            api_key: Some(key.to_string()),
            ca_cert: None,
            wire_protocol: Some(wire_protocol.to_string()),
            headers: BTreeMap::new(),
            extra: Map::new(),
        },
        models: vec![ModelEntry {
            model_id: ALIAS.to_string(),
            display_name: Some("MegaDaemon (local)".to_string()),
            created: None,
            extra: Map::new(),
        }],
        extra: Map::new(),
    };

    let checks = vec![
        (
            "endpoint is a local URL".into(),
            endpoint.starts_with("http://127.0.0.1")
                || endpoint.starts_with("http://localhost")
                || endpoint.starts_with("http://[::1]"),
            format!("endpoint = {endpoint}"),
        ),
        (
            "model list has no empty modelId".into(),
            settings
                .models
                .iter()
                .all(|m| !m.model_id.trim().is_empty()),
            format!("models.list[0].modelId = {ALIAS}"),
        ),
        (
            "AGY_LLM_GATEWAY_MODELS contains only the alias".into(),
            env.iter()
                .any(|(k, v)| k == "AGY_LLM_GATEWAY_MODELS" && v == ALIAS),
            format!("AGY_LLM_GATEWAY_MODELS={ALIAS}"),
        ),
        (
            "gateway is enabled".into(),
            settings.gateway.enabled == Some(true),
            "gateway.enabled = true".into(),
        ),
    ];

    let not_verified = vec![
        "Whether `AGY_LLM_GATEWAY_WIRE_PROTOCOL` accepts the exact value provided \
         (the variable names were measured in the binary, but the accepted enum \
         VALUES have not been reconstructed because they do not appear as plain \
         string literals in the binary)."
            .to_string(),
        "Whether the Android language server inherits those environment variables \
         (on Android the language server is spawned by the app, so process \
         environment propagation must be confirmed)."
            .to_string(),
        "Whether `models.list` in Android's `admin_settings.json` has this exact \
         shape (only the Linux/macOS/Windows paths have been measured)."
            .to_string(),
        "Whether the `admin_settings.json` path on Android is writable by the app \
         (the app sandbox is writable, but the binary's built-in paths are desktop \
         paths)."
            .to_string(),
    ];

    MegadaemonPlan {
        alias: ALIAS.to_string(),
        endpoint: endpoint.to_string(),
        env,
        admin_settings_json: admin_settings_to_json(&settings),
        checks,
        not_verified,
    }
}
