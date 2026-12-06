//! The answer of `/health` and the SHA-256 that the daemon publishes.
//!
//! The daemon answers with a JSON like:
//!
//! `{"status":"ok","version":"13.4.0","build":{"sha256":"...","commit":"..."}}`
//!
//! The `sha256` of `build` is the hash of the binary **that is running**
//! (the picture of the boot), so it is the fingerprint that proves that the
//! daemon in service is the build that was installed.

use serde_json::Value;

/// What the daemon says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HealthInfo {
    /// The `status` field (`ok` when everything is fine).
    pub status: Option<String>,
    /// The version of the package.
    pub version: Option<String>,
    /// The SHA-256 of the binary in service.
    pub build_sha256: Option<String>,
    /// The commit of the build.
    pub commit: Option<String>,
}

/// Reads the JSON of `/health`.
pub fn parse_health(body: &str) -> Result<HealthInfo, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|e| format!("/health did not answer a JSON: {e}"))?;
    let build = value.get("build");
    Ok(HealthInfo {
        status: value
            .get("status")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        version: value
            .get("version")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        build_sha256: build
            .and_then(|b| b.get("sha256"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_lowercase()),
        commit: build
            .and_then(|b| b.get("commit"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
    })
}

/// Whether the SHA-256 that the daemon publishes is the expected one.
///
/// An answer that does not carry a hash (or a hash that is not one) NEVER
/// matches: the rule of the repo is that an inconclusive answer is not a
/// positive one.
pub fn sha_matches(expected: &str, reported: &str) -> bool {
    let expected = expected.trim().to_lowercase();
    let reported = reported.trim().to_lowercase();
    if expected.is_empty() || reported.is_empty() {
        return false;
    }
    expected == reported
}
