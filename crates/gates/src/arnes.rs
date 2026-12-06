// ! The harness gate: a test harness may not COPY a module of the library.
//!
//! MEASURED (2026-11-28, CI runs 46080915315 and 46103456920): `main` was
// ! RED since 2026-11-21 because of this:
//!
//!     error[E0433]: cannot find `apk_inventory` in the crate root
//!       --> src/app_intel.rs:2738
//!
//! `tests/root_hide_app_intel.rs` copied `src/app_intel.rs` with
//! `#[path = "../src/app_intel.rs"]` because `src/lib.rs` did NOT declare that
//! module.  Inside a harness, `crate::` is the root of the HARNESS, not the
//! library ⇒ a copied module that uses `crate::` does not resolve and **the
//! test target does not compile** ⇒ `cargo test` dies with rc=101 without
// ! running a single test.
//!
//! The repository has the guard (`tests/declared_modules.rs`), but it could
// ! not be RUN: the target that contained it was exactly the one that did not
// ! compile.  This gate does the same check in SECONDS, without compiling, so
// ! the error is seen before spending 15-20 min of CI.
//!
//! The rule: a harness (a file of `rust-core/tests/`) may not include with
//! `#[path = "../src/x.rs"]` a module that uses `crate::`.  The right way is
//! `use megadaemon_core::<modulo>;` (the module lives in the library and its
// ! tests run in the suite of the library).
//!
//! This module used to be `tools/check-arnes.py` (92 lines).

use std::fs;
use std::path::Path;
use std::process::ExitCode;

// /The prefix of a copied module.
const PRE: &str = "#[path = \"../src/";

// / The gate.
pub fn cmd(_args: &[String], raiz: &Path) -> ExitCode {
    let tests = raiz.join("rust-core").join("tests");
    let src = raiz.join("rust-core").join("src");
    if !tests.is_dir() {
        println!("::notice::{} no existe: gate omitido", tests.display());
        return ExitCode::SUCCESS;
    }
    let Ok(mut fichas) = fs::read_dir(&tests) else {
        println!(
            "::notice::{} no se puede leer: gate omitido",
            tests.display()
        );
        return ExitCode::SUCCESS;
    };
    let mut rutas: Vec<std::path::PathBuf> = fichas.by_ref().flatten().map(|e| e.path()).collect();
    rutas.retain(|p| p.extension().and_then(|x| x.to_str()) == Some("rs"));
    rutas.sort();

    let mut fallos: Vec<String> = Vec::new();
    let mut incluidos = 0usize;
    for f in &rutas {
        let Ok(txt) = fs::read_to_string(f) else {
            continue;
        };
        for (num, linea) in txt.lines().enumerate() {
            let l = linea.trim();
            if l.starts_with("//") {
                continue;
            }
            let Some(i) = l.find(PRE) else {
                continue;
            };
            incluidos += 1;
            let resto = &l[i + PRE.len()..];
            let Some(j) = resto.find('"') else {
                continue;
            };
            let mut rel = &resto[..j];
            if let Some(cortado) = rel.strip_suffix(".rs") {
                rel = cortado;
            }
            let modulo = src.join(format!("{}.rs", rel));
            if !modulo.is_file() {
                fallos.push(format!(
                    "{}:{} incluye {}.rs, que NO EXISTE",
                    f.strip_prefix(raiz).unwrap_or(f).to_string_lossy(),
                    num + 1,
                    rel
                ));
                continue;
            }
            let Ok(cuerpo) = fs::read_to_string(&modulo) else {
                continue;
            };
            if cuerpo.contains("crate::") {
                fallos.push(format!(
                    "{}:{} copia src/{}.rs y ese módulo usa `crate::` (no compila en un arnés): usa `use megadaemon_core::{};`",
                    f.strip_prefix(raiz).unwrap_or(f).to_string_lossy(),
                    num + 1,
                    rel,
                    rel
                ));
            }
        }
    }
    println!(
        "::notice::arnes revisados: {} include(s) de `src/`",
        incluidos
    );
    if !fallos.is_empty() {
        println!("::error::arnes que copian módulos de la librería:");
        for x in &fallos {
            println!("  - {}", x);
        }
        return ExitCode::from(1);
    }
    println!("arnes OK: ninguno copia un módulo de la librería");
    ExitCode::SUCCESS
}
