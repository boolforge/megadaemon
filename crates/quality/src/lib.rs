// ! The quality check of MegaDaemon, as a binary.
//!
// ! WHY A CRATE OF ITS OWN
//! -----------------------
//! The quality job of the CI was a SHELL orchestration: a `cargo fmt`, a
//! `cargo clippy`, two test banks, a shell script that ran the whole suite
//! (`tools/ci-suite.sh`) and four gates of the repository.  A shell
// ! orchestration is invisible to the editor, cannot be called by a tool and
// ! rots: the gate that said "the suite failed but the binary could not be
//! identified" (MEASURED 2026-11-22) was a bug of a `sed` and a `grep` in
// ! a script that only ran in the CI.
//!
// ! This crate is that orchestration, in Rust, with ONE verdict and ONE exit
// ! code.  It does NOT depend on the daemon, and the daemon does not depend
// ! on it either: it is a tool of the repository, not a part of the product.
//!
// ! WHAT IT RUNS (the same checks, the same order, the same blocking)
//! --------------------------------------------------------------
//! 1. `cargo fmt --check` (rust-core)             -> it does NOT block
//! 2. `cargo clippy --release --all-targets`       -> it does NOT block
//! 3. the tests of `crates/redact`                 -> it blocks
//! 4. the tests of `crates/webcdp`                 -> it blocks
//! 5. the tests of `crates/herramientas`           -> it blocks
//! 6. the bank of `crates/oneliner` (the phone)   -> it blocks
//! 7. the bank of `crates/megalint` (the linter)  -> it blocks
//! 8. the whole suite of `rust-core`               -> it blocks (the known reds do not)
//! 9. the authentication gate (`api_key::`)       -> it blocks
//! 10. the harness policy gate (`harness_policy`)  -> it blocks
//! 11. the gates: `higiene`, `yaml`, `lang`, `estado` -> they block
//!
// ! NO NETWORK AND NO DEPENDENCIES: the crate builds in seconds with the
// ! registry cache of the runner, and it works on a checkout where
//! `rust-core` has never been compiled.
//!
// ! THE GATES
//! ---------
// ! The gates are NOT a dependency of this crate and they are NOT copied
//! here: the binary `md-gates` is invoked exactly as the CI invokes it
// ! today.  One implementation, one set of checks, no second version to
// ! keep in sync.

pub mod cargo_log;
pub mod check;
pub mod gates;
pub mod known_red;
pub mod runner;
pub mod steps;
pub mod suite;
pub mod verdict;

use std::path::PathBuf;
use std::process::ExitCode;

// / What the binary was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comando {
    // / The whole quality check (the default).
    Todo,
    /// Only the suite of `rust-core` (what `tools/ci-suite.sh` runs).
    Suite,
    /// Everything EXCEPT the suite: the CI runs the suite in a job of its
    /// own, so neither job has to fit in one timeout.
    SinSuite,
    // / Print the steps and their commands, without running anything.
    Pasos,
}

// / The options of the run.
#[derive(Debug, Clone)]
pub struct Opciones {
    pub comando: Comando,
    // / The root of the repository (the default: the current directory, upwards).
    pub repo: Option<PathBuf>,
    // / Stop at the first blocking failure (the default: the shell stopped too).
    pub fail_fast: bool,
    // / The suite runs in the release profile (the default in the CI).
    pub release: bool,
    /// The directory of cargo of the suite (the default: `rust-core`).
    pub cargo_dir: Option<PathBuf>,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            comando: Comando::Todo,
            repo: None,
            fail_fast: true,
            release: true,
            cargo_dir: None,
        }
    }
}

/// The root of the repository: it walks up until it finds `.git`.
///
/// The same rule as the gates (`MEGADAEMON_REPO` first, then the parent
// / directories), so both tools agree about what the repository is.
pub fn raiz_repo() -> PathBuf {
    if let Ok(dir) = std::env::var("MEGADAEMON_REPO") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return p;
        }
    }
    let mut dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    loop {
        if dir.join(".git").exists() {
            return dir;
        }
        match dir.parent() {
            Some(p) => dir = p.to_path_buf(),
            None => break,
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

// / The entry point of the binary.
pub fn main_como_binario(args: &[String]) -> ExitCode {
    let mut opciones = Opciones::default();
    // CI_RELEASE=0 asks for the debug profile (the release profile takes
    // very long and in a box of 3 GB it can die of OOM).
    if std::env::var("CI_RELEASE").ok().as_deref() == Some("0") {
        opciones.release = false;
    }
    let mut posicionales: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "all" | "todo" => opciones.comando = Comando::Todo,
            "suite" => opciones.comando = Comando::Suite,
            "sin-suite" | "--sin-suite" => opciones.comando = Comando::SinSuite,
            "steps" | "pasos" => opciones.comando = Comando::Pasos,
            "help" | "--help" | "-h" | "ayuda" => {
                uso();
                return ExitCode::SUCCESS;
            }
            "--repo" => {
                i += 1;
                opciones.repo = args.get(i).map(PathBuf::from);
            }
            "--fail-fast" => opciones.fail_fast = true,
            "--no-fail-fast" => opciones.fail_fast = false,
            "--release" => opciones.release = true,
            "--debug" => opciones.release = false,
            other if other.starts_with('-') => {
                eprintln!("unknown option: {}", other);
                uso();
                return ExitCode::from(2);
            }
            other => posicionales.push(other.to_string()),
        }
        i += 1;
    }
    if posicionales.len() > 1 {
        eprintln!("too many arguments: {}", posicionales.join(" "));
        uso();
        return ExitCode::from(2);
    }
    if let Some(d) = posicionales.first() {
        match opciones.comando {
            Comando::Suite => opciones.cargo_dir = Some(PathBuf::from(d)),
            _ => {
                eprintln!("unknown argument: {}", d);
                uso();
                return ExitCode::from(2);
            }
        }
    }

    let raiz = match opciones.repo.clone() {
        Some(r) => r,
        None => raiz_repo(),
    };

    match opciones.comando {
        Comando::Todo | Comando::SinSuite => check::comando_todo(&raiz, &opciones),
        Comando::Suite => check::comando_suite(&raiz, &opciones),
        Comando::Pasos => check::comando_pasos(&raiz),
    }
}

fn uso() {
    println!("md-quality [all|suite|steps] [options]");
    println!();
    println!("  all      the whole quality check (the default)");
    println!("  suite    only the suite of rust-core (what tools/ci-suite.sh runs)");
    println!("  sin-suite everything EXCEPT the suite (the CI runs it in another job)");
    println!("  steps    print the steps and their commands, without running them");
    println!();
    println!("Options:");
    println!("  --repo <dir>    the root of the repository (default: upwards from here)");
    println!("  --fail-fast     stop at the first blocking failure (the default)");
    println!("  --no-fail-fast  run every step and report all the failures");
    println!("  --release       the suite runs in the release profile (the default)");
    println!("  --debug         the suite runs in the debug profile");
    println!();
    println!("Environment:");
    println!("  MEGADAEMON_REPO      the root of the repository");
    println!("  CI_RELEASE=0         the debug profile of the suite");
    println!("  MEGADAEMON_GATES_BIN the binary of the gates (default: crates/gates/target/release/md-gates)");
}
