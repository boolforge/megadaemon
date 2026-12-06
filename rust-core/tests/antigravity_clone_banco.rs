//! DEEP BANK of the **clone** of Antigravity (`antigravity_clone`).
//!
//! The clone is the code of MegaDaemon inside the sandbox of the app, and
//! the runtime is the userland that Antigravity unpacks at every start.
//!
//! What is exercised here is what can be READ on any host (the paths, the
//! constants and the state readers) plus the SANITIZER of the permission
//! grants, which is the piece that protects the app from a flood of logs.
//!
//! MEASURED (2026-11-23/24):
//!   * the daemon writes as ROOT inside the private directory of the app
//!     => the app cannot rewrite nor delete what it wrote;
//!   * a file of ours left in `runtime/bin/` makes the app UNPACK FAIL
//!     ("cannot delete"): the core does not start;
//!   * the language server only accepts two forms of grant
//!     (`command(<cmd>)` and `n(<cmd>)`) and the exact wildcard
//!     `unsandboxed(*)`: anything else floods the log and the UI.

use megadaemon_core::antigravity_clone as cl;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// 1. The paths of the clone and of the runtime
// ---------------------------------------------------------------------------

#[test]
fn the_paths_of_the_clone_are_the_ones_of_the_app() {
    assert_eq!(cl::CLON, "/data/user/0/com.agy/files/megadaemon");
    assert_eq!(cl::RUNTIME, "/data/user/0/com.agy/files/runtime/bin");
    assert_eq!(
        cl::BIN_CLON,
        "/data/user/0/com.agy/files/megadaemon/bin/megadaemon-core"
    );
    assert_eq!(cl::BIN_CANONICO, "/data/adb/megadaemon/megadaemon-core");
    assert_eq!(
        cl::MCP_CONFIG,
        "/data/user/0/com.agy/files/.gemini/config/mcp_config.json"
    );
}

#[test]
fn the_unified_binary_is_NOT_inside_the_runtime() {
    // MEASURED (2026-11-23): the binary of the daemon inside the runtime
    // broke the unpack of the app ("cannot unpack assets/runtime ...
    // cannot delete") and the CORE DID NOT START.
    assert!(
        !cl::BIN_UNIFICADO.starts_with(cl::RUNTIME),
        "the unified binary is inside the runtime: {}",
        cl::BIN_UNIFICADO
    );
    assert!(
        cl::BIN_UNIFICADO.contains("/megadaemon/bin/"),
        "the unified binary is at {}",
        cl::BIN_UNIFICADO
    );
    // And it is the same path as the clone's binary.
    assert_eq!(cl::BIN_UNIFICADO, cl::BIN_CLON);
}

#[test]
fn the_intruders_that_break_the_app_are_known() {
    assert_eq!(
        cl::INTRUSOS_RUNTIME,
        &["megadaemon-core", "megadaemon-core.prev"]
    );
}

#[test]
fn the_uid_of_the_app_is_the_measured_one() {
    // u0_a1573 => 100000 + 1573.
    assert_eq!(cl::UID_ANTIGRAVITY, 101_573);
    assert_eq!(cl::REPO, "boolforge/megadaemon");
}

#[test]
fn the_server_of_the_mcp_is_the_measured_one() {
    assert_eq!(cl::SERVIDOR_MCP, "megadaemon-minimax");
    assert_eq!(cl::PUERTO_DAEMON, 9090);
    assert_eq!(
        cl::AGY_MCP_CONFIG,
        "/data/user/0/com.agy/files/.gemini/config/mcp_config.json"
    );
}

// ---------------------------------------------------------------------------
// 2. The sanitizer of the permission grants
// ---------------------------------------------------------------------------

#[test]
fn a_config_that_is_not_there_leaves_nothing_to_do() {
    // There is no config of the app on the host: the sanitizer says that
    // there was nothing to fix (and it does NOT create the file).
    assert_eq!(cl::sanear_grants_permisos().unwrap(), 0);
    assert!(
        !PathBuf::from(cl::CONFIG_PERMISOS).exists(),
        "the sanitizer must not create the file of the app"
    );
}

// ---------------------------------------------------------------------------
// 3. The state of the clone (read only, on any host)
// ---------------------------------------------------------------------------

#[test]
fn the_state_of_the_clone_is_read_without_a_device() {
    let e = cl::estado_clon();
    // Without the phone the clone does not exist: the state says so
    // instead of failing.
    assert!(!e.existe, "there is no clone on this host");
    assert_eq!(e.commit, None);
    assert_eq!(e.rama, None);
    assert_eq!(e.remoto, None);
    assert_eq!(e.ficheros, 0);
    assert_eq!(e.bytes, 0);
    assert!(e.head_path.ends_with(".git/HEAD"));
}

#[test]
fn the_state_of_the_runtime_is_read_without_a_device() {
    let e = cl::estado_runtime();
    assert!(!e.tiene_megadaemon, "there is no binary on this host");
    assert_eq!(e.sha256, None);
    assert!(e.ruta.ends_with("megadaemon-core"));
}

#[test]
fn there_are_no_intruders_in_the_runtime_of_this_host() {
    assert!(!cl::intrusos_presentes());
}

#[test]
fn the_global_state_joins_the_three_parts() {
    let e = cl::estado();
    // The clone and the runtime are read as they are.
    assert_eq!(e.clon.existe, cl::estado_clon().existe);
    assert_eq!(
        e.runtime.tiene_megadaemon,
        cl::estado_runtime().tiene_megadaemon
    );
    // Without an expected commit there is nothing to compare with.
    assert_eq!(e.commit_esperado, None);
    assert!(!e.desfasado, "without an expected commit there is no drift");
}
