//! `md-flash` — the native flash of a Samsung in download mode.
//!
//! The PROTOCOL is `samloader-odin` (Apache-2.0); this binary is the
//! MegaDaemon part: the knobs, the plan, the progress and the exit codes.
//!
//! THE RULE THAT MATTERS: **the dry-run is the default**.  Without
//! `--confirm` NOTHING is written to the phone: the plan is printed and
//! the tool exits with 0.  With `--confirm` the flash runs and a
//! failure exits with 2 (never 0: the lie of the shell).

use megadaemon_flash::{JsonProgress, Knobs};
use samloader_odin::{
    clear_progress, create_backend, set_progress, FlashManager, OdinConnection, RebootMode,
    UsbBackendOption,
};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("md-flash: the native flash of a Samsung in download mode");
        println!("uso: md-flash --packages A,B --partitions boot=boot.img [--pit P]");
        println!("     [--erase] [--sales-code CSC] [--reboot-mode none|normal|download]");
        println!("     [--auto-reboot] [--redownload] [--skip-size-check] [--skip-md5]");
        println!("     [--timeout S] [--mock] [--verbose] [--confirm]");
        println!("WITHOUT --confirm it is a DRY-RUN: nothing is written.");
        std::process::exit(0);
    }
    let knobs = match Knobs::from_args(&args) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("md-flash: {e}");
            std::process::exit(2);
        }
    };

    // --- the plan (the dry-run is the default) ------------------------------
    println!("=== md-flash: the plan ===");
    for linea in knobs.plan() {
        println!("  {linea}");
    }
    if !knobs.confirm {
        println!("=== DRY-RUN: nothing was written (add --confirm to flash) ===");
        std::process::exit(0);
    }

    // --- the progress (the JSON lines that the MCP tool and the UI read) ----
    set_progress(JsonProgress { humano: knobs.verbose });

    // --- the device ---------------------------------------------------------
    let backend = if knobs.mock {
        UsbBackendOption::Mock
    } else {
        UsbBackendOption::Nusb
    };
    let usb = match create_backend(backend, knobs.verbose, true) {
        Ok(u) => u,
        Err(e) => {
            eprintln!("md-flash: the device is NOT there: {e}");
            clear_progress();
            std::process::exit(2);
        }
    };
    let mut conexion = OdinConnection::new(usb);
    if let Err(e) = conexion.init() {
        eprintln!("md-flash: the handshake FAILED: {e}");
        clear_progress();
        std::process::exit(2);
    }
    let mut sesion = match conexion.begin_session() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("md-flash: the session could NOT start: {e}");
            clear_progress();
            std::process::exit(2);
        }
    };

    // --- the flash (the knobs) ----------------------------------------------
    let modo = match knobs.reboot_mode.as_str() {
        "normal" => RebootMode::Normal,
        "download" => RebootMode::Download,
        _ => RebootMode::None,
    };
    let mut manager = FlashManager::new(&mut sesion);
    manager = manager
        .erase(knobs.erase)
        .sales_code(knobs.sales_code.as_deref())
        .reboot_mode(modo)
        .auto_reboot(knobs.auto_reboot)
        .redownload(knobs.redownload)
        .skip_size_check(knobs.skip_size_check)
        .skip_md5(knobs.skip_md5);
    if let Some(pit) = &knobs.pit {
        manager = manager.pit(pit);
    }
    if !knobs.packages.is_empty() {
        manager = manager.packages(&knobs.packages);
    }
    if !knobs.partitions.is_empty() {
        manager = manager.partitions(&knobs.partitions);
    }
    if let Err(e) = manager.execute() {
        eprintln!("md-flash: the flash FAILED: {e}");
        clear_progress();
        std::process::exit(2);
    }
    let _ = sesion.end_session();
    clear_progress();
    println!("=== md-flash: the flash is done ===");
    std::process::exit(0);
}
