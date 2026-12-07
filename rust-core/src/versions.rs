//! The history of the versions of MegaDaemon: what is installed, when, from
//! where and by what, and which binary is really running.
//!
//! WHY (the boss, 2026-12-07): MegaDaemon was totally stupid at the history of
//! the versions: the Web UI had a panel that NOTHING fed and there was no
//! ledger at all.  This module is the ledger: one JSON line per install,
//! written by the three things that install (the updater, the one-liner and
//! the rescue), plus the state of now.

use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;

/// The file of the ledger: one JSON line per install.
pub fn ledger_path() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("versions.ndjson")
}

/// Appends one install to the ledger.  It never fails the caller: the history
/// matters less than the install itself.
pub fn record(source: &str, version: &str, sha256: &str) {
    let entry = json!({
        "ts": crate::backup_crypto::now_epoch(),
        "source": source,
        "version": version,
        "sha256": sha256,
    });
    let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ledger_path())
    else {
        return;
    };
    let _ = writeln!(f, "{entry}");
}

/// The installs of the ledger, the newest first (at most max).
pub fn installs(max: usize) -> Vec<Value> {
    let Ok(texto) = std::fs::read_to_string(ledger_path()) else {
        return Vec::new();
    };
    let mut lineas: Vec<Value> = texto
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    lineas.reverse();
    lineas.truncate(max);
    lineas
}

/// The versions that are on disk, with their sha256.
fn on_disk() -> Vec<Value> {
    let dir = PathBuf::from(crate::cockpit_server::state_dir())
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("/data/adb/megadaemon"));
    let mut out = Vec::new();
    for nombre in ["megadaemon-core", "megadaemon-core.prev", "megadaemon-core.new"] {
        let ruta = dir.join(nombre);
        if !ruta.is_file() {
            continue;
        }
        let sha = crate::backup_crypto::sha256_file(&ruta).unwrap_or_default();
        out.push(json!({ "file": nombre, "sha256": sha }));
    }
    out
}

/// The trace of the updater (the last lines).
fn updater_trace() -> String {
    let ruta = PathBuf::from(crate::cockpit_server::state_dir()).join("auto_update.log");
    let Ok(texto) = std::fs::read_to_string(ruta) else {
        return String::new();
    };
    texto
        .lines()
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n")
}

/// The whole history plus the state of now: what /api/versions returns.
pub fn history() -> Value {
    let build = crate::self_update::build_info();
    let corriendo = build.get("sha256").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let en_disco = build
        .get("sha256_en_disco")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let corto = build.get("short").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let instalados = installs(50);
    let instalado_en = instalados
        .first()
        .and_then(|v| v.get("ts"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    json!({
        "running_sha256": corriendo,
        "disk_sha256": en_disco,
        "running_is_disk": !corriendo.is_empty() && corriendo == en_disco,
        "version": corto,
        "installed_at": instalado_en,
        "installs": instalados,
        "on_disk": on_disk(),
        "updater_trace": updater_trace(),
    })
}
