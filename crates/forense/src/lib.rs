//! `mddoctor_forense` — MegaDaemon's FORENSIC CORE, in Rust.
//!
//! WHAT IT IS
//! ----------
// ! A tiny, **self-contained** binary that:
// !   1. COLLECTS the real state of the system and daemon (battery, thermal,
// !      memory, disk, network, processes, MegaDaemon state, logs).
// !   2. CLASSIFIES each finding (OK / NOTICE / CRITICAL) with the reason.
// !   3. Proposes (or applies) a safe and concrete RECOVERY.
//!
//! WHY IT EXISTS (and why it does NOT depend on `rust-core`)
//! ---------------------------------------------------------
// ! This binary diagnoses the daemon **WHEN THE DAEMON IS BROKEN**: if
// ! it depended on the 242-module crate (160 MB binary), it could neither
// ! compile on mobile nor boot when the daemon fails, which is exactly
// ! when it is needed. Its purpose is to remain autonomous.
//!
//! WHY IT IS `no_std`
//! ------------------
// ! MEASURED (2026-11-30, this repo):
//!   * with `std` (opt-level=z, LTO, panic=abort, strip): **281,928 B**
//!   * with `no_std` + `alloc` (same flags):              **  5,464 B**
//!   * CI size gate is 100 KB (102,400 B) => `std` DOES NOT FIT.
//!
// ! HOW TO USE
//! -----------
//! ```text
// !   mddoctor scan # only collects and lists the facts
// !   mddoctor doctor # collect + classify + report what is wrong
// !   mddoctor doctor --json # same, in JSON (for other tools)
// !   mddoctor recover # applies SAFE recovery
// !   mddoctor recover --apply --yes
//! ```
//!
// ! EXIT CODES
//! -----------------
// !   0 = all OK · 1 = warnings present · 2 = critical findings · 3 = usage error

#![cfg_attr(not(test), no_std)]
// `unsafe_op_in_unsafe_fn` REQUIRED: inside an `unsafe fn` every unsafe
// operation must be wrapped in an explicit `unsafe {}` block.
// `missing_docs` REQUIRED: this crate defines the binary's CONTRACT
// (consumed by the `doctor` MCP tool, Web UI, and scripts), so every
// documented `pub fn` is part of the contract.
#![deny(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

extern crate alloc;

pub mod config;
pub mod disco;
pub mod entorno;
pub mod hallazgo;
pub mod net;
pub mod reparacion;
pub mod salud;
pub mod sha256;
pub mod sistema;
pub mod sys;
pub mod util;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

# [cfg(test)]
mod tests;

pub use config::Config;
pub use hallazgo::{Hallazgo, Informe, Veredicto};

/// Contract version (matching C's `MDDOCTOR_VERSION`).
pub const VERSION: &str = "1.2.0";

/// JSON schema identifier (matching C's `MDDOCTOR_SCHEMA`).
pub const SCHEMA: &str = "megadaemon.doctor/1";

// / Binary name (for messages).
pub const NOMBRE: &str = "mddoctor";

// ---------------------------------------------------------------------------
// THE THREE REPORTS
// ---------------------------------------------------------------------------

/// Collects facts and classifies them (C's `clasificar`).
///
// / The ORDER of findings is part of the contract (verified by the
// / test suite and Web UI).
pub fn clasificar(cfg: &Config) -> Informe {
    let mut informe = Informe::nuevo();
    entorno::permisos(&mut informe, &cfg.state_dir);
    sistema::hallazgos_sistema(&mut informe);
    sistema::hallazgos_estado(&mut informe, &cfg.state_dir);
    informe
}

/// Detailed environment introspection (C's `entorno`).
pub fn entorno_informe(cfg: &Config) -> Informe {
    let mut informe = Informe::nuevo();
    let (euid, uid, egid) = entorno::identidad();
    let v = format!("euid={euid} uid={uid} egid={egid}");
    informe.add(
        "identidad",
        &v,
        Veredicto::Ok,
        "con quien se ejecuta este binario",
    );

    if let Some(cap) = entorno::status_hex("CapEff") {
        let caps = entorno::capacidades(cap);
        let es_root = entorno::es_root_efectivo(cap);
        informe.add(
            "capacidades",
            &caps,
            if es_root {
                Veredicto::Ok
            } else {
                Veredicto::Aviso
            },
            if es_root {
                "capacidades casi de root"
            } else {
                "capacidades limitadas"
            },
        );
    }
    let seccomp = entorno::status_txt("Seccomp");
    let nnp = entorno::status_txt("NoNewPrivs");
    let umask = entorno::status_txt("Umask");
    let v = format!("seccomp={seccomp} no_new_privs={nnp} umask={umask}");
    informe.add(
        "aislamiento",
        &v,
        Veredicto::Ok,
        "lo que el kernel permite a este proceso",
    );
    let mont = entorno::montajes();
    informe.add(
        "montajes",
        &mont,
        Veredicto::Ok,
        "particiones y si son escribibles",
    );
    let lim = entorno::limites();
    informe.add("limites", &lim, Veredicto::Ok, "limites del proceso");

    let hay_selinux = util::leer("/sys/fs/selinux/enforce").is_some();
    let enf = util::trim(&util::leer("/sys/fs/selinux/enforce").unwrap_or_default()).to_string();
    informe.add(
        "selinux",
        if hay_selinux { &enf } else { "no hay SELinux" },
        Veredicto::Ok,
        "enforcement de SELinux",
    );
    let hay_linker = entorno::hay_linker_android();
    informe.add(
        "linker-android",
        if hay_linker { "presente" } else { "AUSENTE" },
        if hay_linker {
            Veredicto::Ok
        } else {
            Veredicto::Critico
        },
        if hay_linker {
            "los binarios ARM64 arrancan"
        } else {
            "sin linker64 los binarios ARM64 no arrancan"
        },
    );
    let herr = entorno::herramientas_sistema();
    informe.add(
        "herramientas",
        &herr,
        Veredicto::Ok,
        "herramientas del sistema (este binario no las necesita)",
    );
    let _ = cfg;
    informe
}

/// Phone health status (C's `salud`).
pub fn salud_informe(cfg: &Config, espera: i32) -> Informe {
    let mut informe = Informe::nuevo();
    salud::salud(cfg, &mut informe, espera);
    informe
}

/// Memory footprint of this binary (`VmHWM` = peak RSS).
///
// / Published in the JSON output so consumers can see the real overhead.
pub fn memoria_kb() -> i64 {
    let b = entorno::status_txt("VmHWM");
    util::primer_entero_texto(&b).unwrap_or(0)
}

// / SELF-TEST: the diagnostic tool tests its own probes.
///
/// Returns `(ok, total, failures)`.
pub fn selftest() -> (usize, usize, usize) {
    salud::autotest()
}

// ---------------------------------------------------------------------------
// THE CLI
// ---------------------------------------------------------------------------

// / Result of parsing CLI arguments.
#[derive(Debug, Clone, Default)]
pub struct Opciones {
    // / Requested subcommand mode.
    pub modo: String,
    // / Emit JSON output?
    pub json: bool,
    // / Apply remediation changes?
    pub aplicar: bool,
    // / Also run the self-test at the end?
    pub todo: bool,
    /// Seconds to wait for `/health`.
    pub espera: i32,
}

/// Parses CLI arguments (matching the C `main` loop).
///
/// Returns `None` on invalid usage (C exited with 3).
pub fn parsear(argv: &[String]) -> Option<Opciones> {
    let mut o = Opciones {
        modo: "doctor".to_string(),
        ..Default::default()
    };
    let mut i = 1usize;
    while i < argv.len() {
        match argv[i].as_str() {
            a if a == "scan" => o.modo = "scan".to_string(),
            a if a == "doctor" => o.modo = "doctor".to_string(),
            a if a == "recover" => o.modo = "recover".to_string(),
            a if a == "salud" => o.modo = "salud".to_string(),
            a if a == "entorno" => o.modo = "entorno".to_string(),
            a if a == "repair" => o.modo = "repair".to_string(),
            a if a == "reconectar" => o.modo = "reconectar".to_string(),
            a if a == "todo" => o.modo = "todo".to_string(),
            a if a == "selftest" => o.modo = "selftest".to_string(),
            a if a == "--json" => o.json = true,
            a if a == "--apply" => o.aplicar = true,
            a if a == "--yes" => {}
            a if a == "--todo" => o.todo = true,
            a if a == "--espera" && i + 1 < argv.len() => {
                i += 1;
                o.espera = argv[i].parse::<i32>().unwrap_or(0);
            }
            a if a == "--version" => {
                util::escribir_stdout(&format!("{NOMBRE} {VERSION} (schema {SCHEMA})\n"));
                return None;
            }
            _ => return None,
        }
        i += 1;
    }
    Some(o)
}

// / Full CLI entry point: returns the process exit code.
///
/// `argv[0]` is the program name (matching C).
pub fn main(argv: &[String]) -> i32 {
    let cfg = Config::del_entorno();
    let Some(o) = parsear(argv) else {
        // `--version` has already been written to stdout; anything else is usage error.
        if argv.iter().any(|a| a == "--version") {
            return 0;
        }
        util::escribir_stderr(&reparacion::uso(VERSION, SCHEMA));
        return 3;
    };

    match o.modo.as_str() {
        "selftest" => {
            let (ok, total, fallos) = selftest();
            util::escribir_stdout("== AUTOTEST (las sondas que usa este binario) ==\n");
            util::escribir_stdout(&format!("autotest: {ok}/{total} sondas responden\n"));
            return if fallos > 0 { 1 } else { 0 };
        }
        "repair" => {
            let mut out = String::new();
            let rc = reparacion::reparar(&cfg, o.aplicar, &mut out);
            util::escribir_stdout(&out);
            return rc;
        }
        "reconectar" => {
            let mut out = String::new();
            let rc = reparacion::reconectar(&cfg, o.aplicar, o.espera, &mut out);
            util::escribir_stdout(&out);
            return rc;
        }
        "recover" => {
            let mut out = String::new();
            let a = reparacion::recuperar(&cfg, o.aplicar, &mut out);
            util::escribir_stdout(&out);
            return if a > 0 { 1 } else { 0 };
        }
        "entorno" => {
            let informe = entorno_informe(&cfg);
            imprimir(&informe, o.json);
            return informe.peor.codigo();
        }
        "salud" => {
            let informe = salud_informe(&cfg, o.espera);
            if o.json {
                imprimir(&informe, o.json);
            } else {
                util::escribir_stdout(&informe.tabla());
                util::escribir_stdout(&salud::salud_tails(&cfg));
            }
            return informe.peor.codigo();
        }
        "todo" => {
            let mut informe = clasificar(&cfg);
            salud::salud(&cfg, &mut informe, o.espera);
            // MEASURED (2026-12-01): `todo` used to be READ-ONLY. With
            // `--apply` it is now the single command that repairs what can be
            // repaired, runs the recovery plan, and RE-AUDITS so the final
            // report reflects the AFTER state.
            if o.aplicar {
                let mut acc = String::new();
                reparacion::reparar(&cfg, true, &mut acc);
                reparacion::recuperar(&cfg, true, &mut acc);
                util::escribir_stdout(&acc);
                let mut despues = clasificar(&cfg);
                salud::salud(&cfg, &mut despues, o.espera);
                informe = despues;
            }
            if o.json {
                imprimir(&informe, o.json);
            } else {
                util::escribir_stdout(&informe.tabla());
                util::escribir_stdout(&salud::salud_tails(&cfg));
            }
            return informe.peor.codigo();
        }
        _ => {}
    }

    let informe = clasificar(&cfg);
    if o.modo == "scan" {
        for h in &informe.hallazgos {
            util::escribir_stdout(&format!("{:<16} {}\n", h.clave, h.valor));
        }
    } else if o.json {
        imprimir(&informe, o.json);
    } else {
        util::escribir_stdout(&informe.tabla());
    }
    if o.todo {
        util::escribir_stdout("\n");
        let (ok, total, _) = selftest();
        util::escribir_stdout(&format!("autotest: {ok}/{total} sondas responden\n"));
    }
    informe.peor.codigo()
}

// / Print the report (JSON or table).
pub fn imprimir(informe: &Informe, json: bool) {
    if json {
        let host = util::hostname();
        util::escribir_stdout(&informe.json(VERSION, SCHEMA, &host, memoria_kb()));
    } else {
        util::escribir_stdout(&informe.tabla());
    }
}

/// The keys to the findings (for `scan` mode).
pub fn claves(informe: &Informe) -> Vec<String> {
    reparacion::claves(informe)
}
