//! `md-backup-core`: el **mismo** motor de backup, compilado **sólido**.
//!
// ! WHAT IS THIS
//! -----------
//! El crate `megadaemon-core` tiene 200+ módulos (DEX, capstone, tree-sitter,
//! SQLite, kiosk…). El motor de backup (`backup_apps`) necesita de él un
//! puñado: `backup_crypto`, `backup_formats`, `backup_vault`, `aegis`,
//! `drive_native`, `drive_client`, `google_auth`, `backup_plan`, `llm_gateway`
//! y `providers`.
//!
// ! MEASURED 2026-11-22: compiling the entire crate for ARM64 requested **~2.2 GB**
// ! to rustc ⇒ the OOM killer killed it (6 SIGKILL) in this 3 GB sandbox,
// ! where other agents also compile at the same time. With this crate, the peak goes down
//! a ~400 MB y el binario `md-backup` **entra**.
//!
//! CÓMO
//! ---
//! * **Los ficheros fuente son los MISMOS** del crate principal (`#[path]`),
// !   so no two implementations can diverge.
//! * El CLI es **el mismo fichero**: `src/main.rs` hace `include!` de
//!   `rust-core/src/bin/md-backup.rs`.
// ! * The three modules that were extracted from the large crate to be able to isolate
//!   el motor (`backup_io`, `backup_glob`, `state_dir`) **viven en el crate
// !   main** and here they are included equally ⇒ a single source of truth.
//!
// ! What DOES NOT fit here (and why nothing happens):
//!
//! * `cockpit_server`: el motor sólo usa `state_dir()` ⇒ aquí se provee un
//!   *shim* que delega en `crate::state_dir` (la MISMA función).
// ! * The rest of the daemon (adb, DEX, kiosk...): they are not necessary to backup.

#![allow(clippy::too_many_arguments)]

// --- The backup engine -------------------------------------------------- //
#[path = "../../src/backup_io.rs"]
pub mod backup_io;
#[path = "../../src/backup_glob.rs"]
pub mod backup_glob;
# [path="../../src/state_dir.rs"]
pub mod state_dir;
#[path = "../../src/util_fs.rs"]
pub mod util_fs;
#[path = "../../src/backup_vault.rs"]
pub mod backup_vault;
#[path = "../../src/aegis.rs"]
pub mod aegis;
#[path = "../../src/backup_crypto.rs"]
pub mod backup_crypto;
#[path = "../../src/backup_formats.rs"]
pub mod backup_formats;
#[path = "../../src/backup_apps.rs"]
pub mod backup_apps;
# [path="../../src/backup_plan.rs"]
pub mod backup_plan;

// --- Native Drive -------------------------------------------------------- //
# [path="../../src/drive_client.rs"]
pub mod drive_client;
# [path="../../src/google_auth.rs"]
pub mod google_auth;
# [path="../../src/drive_native.rs"]
pub mod drive_native;


// --- Gateway array (real modules, no dependencies) --------------- //
#[path = "../../src/accelerator_policy.rs"]
pub mod accelerator_policy;
#[path = "../../src/npu_nnapi.rs"]
pub mod npu_nnapi;
# [path="../../src/npu_bridge.rs"]
pub mod npu_bridge;
# [path="../../src/binwalk_die.rs"]
pub mod binwalk_die;
#[path = "../../src/cirx_rtl.rs"]
pub mod cirx_rtl;
#[path = "../../src/kaitai_imhex.rs"]
pub mod kaitai_imhex;

// --- The LLM gateway (for the validated plan) ------------------------------ //
# [path="../../src/power_policy.rs"]
pub mod power_policy;
#[path = "../../src/provider_catalog.rs"]
pub mod provider_catalog;
#[path = "../../src/providers.rs"]
pub mod providers;
#[path = "../../src/llm_gateway.rs"]
pub mod llm_gateway;

/// Shim de `seere_v11`: el motor de backup sólo lo usa como **fallback local**
// / when all cloud providers fail (and for the root arsenal of the
// / hybrid mode), which is an optional path.
///
/// MEASURED 2026-11-22: `seere_v11` arrastra `bindiff`, `cfg_lifter`,
/// `freezer`, `rea_assistant` y `rom_locator` (92 KB + 5 módulos) ⇒ incluirlo
// / here I would drag half a crate to the backup binary. This shim **says it
// / clearly** instead of pretending: the cloud path (the one used) is not
// / needs.
pub mod seere_v11 {
    // / Local Arsenal: there is no root execution here (the backup engine does not
    // / needs); He says it without embellishment.
    pub struct Arsenal;

    impl Arsenal {
        // / Create the arsenal (without execution: see module note).
        pub fn new(_dry: bool, _allow_exec: bool, _allow_external: bool) -> Arsenal {
            Arsenal
        }

        // / Execute a command as root: **not available** in this binary.
        pub fn exec_root(&self, cmd: &str) -> String {
            format!(
                "ERR:el binario de backup no incluye el arsenal local (orden ignorada: {cmd})"
            )
        }
    }

    // / Local fallback: **not available** in this binary (see note).
    pub fn run_seere_v11(
        _prompt: &str,
        _max_turns: usize,
        _allow_tools: bool,
        _bin_mode: bool,
        _plan_mode: bool,
        _allow_exec: bool,
        _allow_external: bool,
    ) -> serde_json::Value {
        serde_json::json!({
            "answer": "ERR:el binario de backup no incluye el motor local SEERE \
                       (usa un proveedor cloud: el gateway LLM de MegaDaemon).",
            "tools": [],
            "tokens": 0,
        })
    }
}

/// Shim de `cockpit_server`: el motor sólo usa `state_dir()`.
pub mod cockpit_server {
    // / State directory (delegates to the canonical module).
    pub fn state_dir() -> String {
        crate::state_dir::state_dir()
    }
}
