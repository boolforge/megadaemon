//! Forensic configuration (where the daemon lives on the phone).
//!
//! Paths come from environment variables (matching C) with grounded fallback
//! resolution: when an environment variable is unset, we probe for the first
//! location that actually exists on disk.
//!
//! | Variable               | Default                              |
//! |------------------------|--------------------------------------|
//! | `MDDOCTOR_PREFIX`      | First prefix that **exists**         |
//! | `MDDOCTOR_SERVICE_D`   | `/data/adb/service.d`                |
//! | `MEGADAEMON_STATE_DIR` | First state directory that **exists**|
//!
//! MEASURED (2026-11-30): this allows the test harness (`tools/test-mddoctor.c`)
//! to run inside a temporary directory and allows phones with custom layouts to
//! run without recompiling the binary.
//!
//! MEASURED (2026-12-01, phone): previous defaults were
//! `/data/local/tmp/megadaemon` (prefix) and
//! `/data/user/0/com.agy/files/state` (state). Both are wrong on a real phone:
//!
//! * Android **wipes `/data/local/tmp/...` on reboot**, so the forensic tool
//!   looked where the daemon does not live;
//! * the state path missed the `megadaemon/` segment (the canonical app path is
//!   `/data/user/0/com.agy/files/megadaemon/state`, and on rooted phones
//!   `MEGADAEMON_STATE_DIR` points to `/data/adb/megadaemon/state`).
//!
//! Symptom on phone: "no binary", "no channel", "no tunnel.url",
//! "forensic-status: 0 files" — all false negatives on a healthy device.

extern crate alloc;

use crate::sys;
use alloc::format;
use alloc::string::{String, ToString};

/// Candidate installation prefixes in priority order.
///
/// MEASURED: the first is persistent (`/data/adb/megadaemon`, under Magisk)
/// and the second is legacy (`/data/local/tmp/megadaemon`, wiped by Android
/// on reboot).
pub const PREFIJOS: [&str; 2] = ["/data/adb/megadaemon", "/data/local/tmp/megadaemon"];

/// Candidate state directories in priority order.
///
/// The third is the canonical Android app path (`rust-core/src/state_dir.rs`:
/// `STATE_DIR`).
pub const ESTADOS: [&str; 3] = [
    "/data/adb/megadaemon/state",
    "/data/local/tmp/megadaemon/state",
    "/data/user/0/com.agy/files/megadaemon/state",
];

/// Forensic path configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// Daemon installation prefix.
    pub prefijo: String,
    /// Magisk boot scripts directory (`service.d`).
    pub service_d: String,
    /// Daemon state directory.
    pub state_dir: String,
}

impl Config {
    /// Loads configuration from environment variables, falling back to probed defaults.
    pub fn del_entorno() -> Config {
        let prefix = resolver_prefijo(sys::env("MDDOCTOR_PREFIX").as_deref(), &crate::util::existe);
        let state_dir = resolver_estado(
            sys::env("MEGADAEMON_STATE_DIR").as_deref(),
            &prefix,
            &crate::util::existe,
        );
        Config {
            prefijo: prefix,
            service_d: entorno("MDDOCTOR_SERVICE_D", "/data/adb/service.d"),
            state_dir,
        }
    }

    /// Creates a configuration with explicit paths (primarily for tests).
    pub fn nueva(prefix: &str, service_d: &str, state_dir: &str) -> Config {
        Config {
            prefijo: prefix.to_string(),
            service_d: service_d.to_string(),
            state_dir: state_dir.to_string(),
        }
    }
}

/// Resolves the installation prefix.
///
/// * `MDDOCTOR_PREFIX` if set and non-empty;
/// * otherwise, the first candidate that exists;
/// * if none exists, the first entry in [`PREFIJOS`] (the persistent path),
///   which is where installations should land.
///
/// Pure with respect to the host environment (env value and existence probe are
/// injected) so unit tests run without touching disk or global env state.
pub fn resolver_prefijo(env: Option<&str>, exists: &dyn Fn(&str) -> bool) -> String {
    if let Some(path) = env.map(str::trim).filter(|s| !s.is_empty()) {
        return path.to_string();
    }
    PREFIJOS
        .into_iter()
        .find(|candidate| exists(candidate))
        .unwrap_or(PREFIJOS[0])
        .to_string()
}

/// Resolves the daemon state directory.
///
/// * `MEGADAEMON_STATE_DIR` if set and non-empty — always takes precedence,
///   whether it exists or not (so tests can point to a temporary directory that
///   the tool will create);
/// * otherwise, `<prefix>/state` if it exists;
/// * otherwise, the first existing candidate in [`ESTADOS`];
/// * if none exists, `<prefix>/state` so repair can create it.
pub fn resolver_estado(env: Option<&str>, prefix: &str, exists: &dyn Fn(&str) -> bool) -> String {
    if let Some(dir) = env.map(str::trim).filter(|s| !s.is_empty()) {
        return dir.to_string();
    }
    let prefix_state = format!("{prefix}/state");
    if exists(&prefix_state) {
        return prefix_state;
    }
    ESTADOS
        .into_iter()
        .find(|candidate| exists(candidate))
        .map(ToString::to_string)
        .unwrap_or(prefix_state)
}

/// Reads an environment variable or returns `default` when absent/empty.
///
/// MEASURED: C used `getenv` plus a non-empty check; we preserve the same
/// behavior (an empty variable is treated as absent).
pub fn entorno(name: &str, default: &str) -> String {
    // `std::env` is unavailable in `no_std`: delegate to libc `getenv` through
    // the safe `sys` boundary, matching C.
    sys::env(name).unwrap_or_else(|| default.to_string())
}
