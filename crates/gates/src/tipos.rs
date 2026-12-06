// ! The TYPE bank of the frontier (without charge, without linking).
//!
// ! WHAT IT IS
//! ----------
// ! A static check of TYPES: it compiles REAL files of the repository with
//! `rustc --emit=metadata` (no `cargo`, no linking, not the 3 GB of the
//! crate).
//!
// ! WHY IT EXISTS
//! -------------
//! `tools/verificar-commit.sh` checks the FORMAT and the GEOMETRY of the
//! modules, but NOT the types: a type error (a `transmute` with the wrong
//! type, a `libc::WALL` that does not exist, a signature that no longer
// ! fits) is only seen by the compiler of the whole crate, which takes
// ! 10-15 min and kills the process with OOM.
//!
//! MEASURED (2026-11-30): this bank caught 3 errors that `main` had
//! (`libc::ptrace` with `c_int` where glibc wants `c_uint`, `libc::WALL` that
//! does not exist in libc 0.2.191, and a `clasificar`/`clasificar` of mine).
//!
// ! THERE ARE TWO BANKS
//! -------------------
//! 1. `tools/banco-tipos/banco.rs`: it replicates the API of
//!    `rust-core/src/sys.rs` and compiles `sys/proc.rs` + `sys/ficheros.rs`
//!    against it.
//! 2. (generated in a temporary tree) it compiles the REAL `rust-core/src/sys.rs`
//!    —with its `sys/` submodules— and the REAL `rust-core/src/inject.rs`.
//!
// ! The second one uses STUBS for the external dependencies that are not
//! compiled here (`libloading`, `serde`): only TYPES are checked, nothing
//! runs.
//!
//! It needs a `.rlib` of `libc` already compiled (any `cargo` of the
// ! repository produces one).  If it does not find it, it does NOT fail: it
// ! warns and exits 0 (the CI is the real validator; this is the quick filet).
//!
//! This module used to be `tools/banco-tipos.py` (173 lines) + its shell
//! wrapper `tools/banco-tipos.sh` (16 lines).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

// /The directory of the stubs.
const BANCO: &str = "tools/banco-tipos";

/// The `.rlib` of libc already compiled.
fn rlib_libc(raiz: &Path) -> Option<PathBuf> {
    if let Ok(env) = std::env::var("MD_LIBC_RLIB") {
        let p = PathBuf::from(env);
        if p.exists() {
            return Some(p);
        }
    }
    let mut patrones: Vec<String> = vec!["rust-core/target".into(), "target".into()];
    if let Some(padre) = raiz.parent() {
        if let Ok(entradas) = fs::read_dir(padre) {
            for e in entradas.flatten() {
                patrones.push(format!("{}/target", e.file_name().to_string_lossy()));
            }
        }
    }
    for patron in patrones {
        let dir = raiz.join(&patron);
        if !dir.is_dir() {
            continue;
        }
        if let Some(r) = busca_rlib(&dir, 0) {
            return Some(r);
        }
    }
    None
}

/// The first `liblibc-*.rlib` under a directory (sorted, as the Python did).
fn busca_rlib(dir: &Path, profundidad: usize) -> Option<PathBuf> {
    // The rlib of libc lives in target/debug/build/libc/<hash>/out/: five
    // levels down.
    if profundidad > 6 {
        return None;
    }
    let mut candidatos: Vec<PathBuf> = Vec::new();
    let Ok(entradas) = fs::read_dir(dir) else {
        return None;
    };
    for e in entradas.flatten() {
        let p = e.path();
        let nombre = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if nombre == "incremental" {
                continue;
            }
            if let Some(r) = busca_rlib(&p, profundidad + 1) {
                candidatos.push(r);
            }
        } else if nombre.starts_with("liblibc-") && nombre.ends_with(".rlib") {
            candidatos.push(p);
        }
    }
    candidatos.sort();
    candidatos.into_iter().next()
}

/// Runs `rustc` with these arguments.
fn rustc(args: &[String]) -> (bool, String) {
    let mut full: Vec<String> = vec!["--edition".into(), "2021".into()];
    full.extend(args.iter().cloned());
    match Command::new("rustc").args(&full).output() {
        Ok(o) => {
            let mut texto = String::from_utf8_lossy(&o.stdout).to_string();
            texto.push_str(&String::from_utf8_lossy(&o.stderr));
            (o.status.success(), texto)
        }
        Err(e) => (false, e.to_string()),
    }
}

// / A temporary directory of this process.
fn tmp_dir() -> PathBuf {
    let base = std::env::temp_dir().join(format!("md-tipos-{}", std::process::id()));
    let _ = fs::create_dir_all(&base);
    base
}

// / The gate.
pub fn cmd(_args: &[String], raiz: &Path) -> ExitCode {
    let Some(rlib) = rlib_libc(raiz) else {
        println!("banco-tipos: no hay rlib de libc; se omite (el CI valida de verdad)");
        return ExitCode::SUCCESS;
    };
    let banco = raiz.join(BANCO);
    let tmp = tmp_dir();
    let mut fallos = 0usize;

    // --- the stubs ---------------------------------------------------------
    let pasos: [(&str, &str, &str, Vec<String>); 3] = [
        ("lib", "libloading", "libloading_stub.rs", vec![]),
        (
            "proc-macro",
            "serde_derive_stub",
            "serde_derive_stub.rs",
            vec![],
        ),
        (
            "lib",
            "serde",
            "serde_stub.rs",
            vec![
                "--extern".to_string(),
                format!(
                    "serde_derive_stub={}",
                    tmp.join("libserde_derive_stub.so").display()
                ),
            ],
        ),
    ];
    for (tipo, nombre, fichero, extra) in pasos {
        let mut args: Vec<String> = vec![
            "--crate-type".into(),
            tipo.into(),
            "--crate-name".into(),
            nombre.into(),
            "--emit".into(),
            "metadata,link".into(),
            "--out-dir".into(),
            tmp.display().to_string(),
        ];
        args.extend(extra);
        args.push(banco.join(fichero).display().to_string());
        let (ok, texto) = rustc(&args);
        if !ok {
            println!("banco-tipos: el stub de {} no compila", nombre);
            println!("{}", texto);
            fallos += 1;
        }
    }

    // --- the bank that replicates the API ---------------------------------
    let (ok, texto) = rustc(&[
        "--crate-type".into(),
        "lib".into(),
        "--emit".into(),
        "metadata".into(),
        "--extern".into(),
        format!("libc={}", rlib.display()),
        banco.join("banco.rs").display().to_string(),
        "-o".into(),
        "/dev/null".into(),
    ]);
    if ok {
        println!("banco-tipos: OK (sys/proc.rs + sys/ficheros.rs, 0 errores de tipo)");
    } else {
        println!("banco-tipos (sys/proc.rs + sys/ficheros.rs): ERRORES DE TIPO");
        println!("{}", texto);
        fallos += 1;
    }

    // --- the REAL frontier -------------------------------------------------
    //
    // Rust puts the children of `sys.rs` in `sys/`; with `#[path]` it does
    // not, so the tree is copied to the shape of the crate and compiled from
    // there.
    let arbol = tmp.join("arbol");
    let _ = fs::create_dir_all(arbol.join("sys"));
    let _ = fs::copy(
        raiz.join("rust-core").join("src").join("sys.rs"),
        arbol.join("sys.rs"),
    );
    if let Ok(entradas) = fs::read_dir(raiz.join("rust-core").join("src").join("sys")) {
        for e in entradas.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                let _ = fs::copy(&p, arbol.join("sys").join(p.file_name().unwrap()));
            }
        }
    }
    let _ = fs::copy(
        raiz.join("rust-core").join("src").join("inject.rs"),
        arbol.join("inject.rs"),
    );
    let banco_real = "//! Banco generado: el `sys.rs` y el `inject.rs` REALES.\n\
                      pub mod sys;\n\
                      pub mod inject;\n\
                      \n\
                      /// La frontera debe seguir exponiendo esto (lo usa `inject.rs`).\n\
                      pub fn comprobacion_de_api() {\n\
                      \x20   let _ = sys::errno_actual();\n\
                      \x20   sys::limpiar_errno();\n\
                      \x20   let _ = sys::dlsym_por_defecto(\"dlopen\");\n\
                      \x20   let _ = sys::esperar_hijo(0, true);\n\
                      \x20   let _ = sys::ptrace_con_errno(0, 0, 0, 0);\n\
                      }\n\
                      \n\
                      /// Stub of the configuration the frontier reads (`inject.rs`):\n\
                      /// the bank checks TYPES, nothing runs.\n\
                      pub mod effective_config {\n\
                      \x20   pub fn bool_de(_key: &str, fallback: bool) -> bool { fallback }\n\
                      \x20   pub fn u64_de(_key: &str, fallback: u64) -> u64 { fallback }\n\
                      \x20   pub fn f64_de(_key: &str, fallback: f64) -> f64 { fallback }\n\
                      \x20   pub fn string_de(_key: &str, fallback: &str) -> String { fallback.to_string() }\n\
                      }\n";
    let _ = fs::write(arbol.join("banco.rs"), banco_real);
    let (ok, texto) = rustc(&[
        "--crate-type".into(),
        "lib".into(),
        "--emit".into(),
        "metadata".into(),
        "--extern".into(),
        format!("libc={}", rlib.display()),
        "-L".into(),
        tmp.display().to_string(),
        "--extern".into(),
        "libloading".into(),
        "--extern".into(),
        "serde".into(),
        arbol.join("banco.rs").display().to_string(),
        "-o".into(),
        "/dev/null".into(),
    ]);
    if ok {
        println!("banco-tipos: OK (sys.rs + sys/ + inject.rs reales, 0 errores de tipo)");
        for linea in texto.lines() {
            if linea.starts_with("warning") {
                println!("  {}", linea);
            }
        }
    } else {
        println!("banco-tipos (sys.rs + inject.rs REALES): ERRORES DE TIPO");
        println!("{}", texto);
        fallos += 1;
    }

    let _ = fs::remove_dir_all(&tmp);
    if fallos > 0 {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
