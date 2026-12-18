// md-compilar-demangle-rust -- compile the canonical Rust demangler
// (rustc-demangle) WITHOUT cargo.
//
// WHY (measured 2026-11-27): the sandbox has no rustfilt and no
// rustc-demangle installed and PyPI is blocked (pip install rust-demangle ->
// ProtocolError: Connection reset).  But the local cache of cargo has the
// crate rustc-demangle-0.1.28 (MIT OR Apache-2.0) and there is
// rustc 1.100.0.
//
// WHY WITHOUT CARGO: the root forbade cargo locally (2 CPU, 3 GB without
// swap => OOM at the link).  Nothing is linked here: ONE rlib without
// dependencies is compiled with rustc and a binary of 4.5 MB is linked.
// Measured: 33 s and ~400 MB of RAM.
//
// NOTE: the demangler must be STREAMING (line by line, with flush).  With a
// binary that reads the entire stdin before processing, writing line by line
// from Python stays in deadlock (measured).
//
// USAGE: md-compilar-demangle-rust [OUT_DIR]   (default: /tmp/demang)
// EXIT: 0 = the binary was built; 1 = the crate is not in the cache.

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// Where the cache of cargo lives when the caller does not say.
const CARGO_HOME_POR_DEFECTO: &str = "/workspace/.home/.cargo";
/// Where the binary goes when the caller does not say.
const OUT_POR_DEFECTO: &str = "/tmp/demang";

/// The main of the demangler (the same file the shell wrote).
const MAIN_RS: &str = r##"use std::io::{BufRead, BufWriter, Write};
fn main() {
    let stdin = std::io::stdin();
    let out = std::io::stdout();
    let mut w = BufWriter::new(out.lock());
    for line in stdin.lock().lines() {
        let l = match line { Ok(s) => s, Err(_) => break };
        let t = l.trim_end_matches('\r');
        if t.is_empty() { continue; }
        writeln!(w, "{}\t{}", t, rustc_demangle::demangle(t)).unwrap();
        w.flush().unwrap();
    }
}
"##;

/// The symbol of the self test.
const SIMBOLO: &str =
    "_RNvNCNKNvNtCscKrEppzIDTR_12codex_config12path_context12PATH_CONTEXT0023___RUST_STD_INTERNAL_VAL";

fn main() {
    process::exit(real_main());
}

fn real_main() -> i32 {
    let cargo_home = match env::var("CARGO_HOME") {
        Ok(v) if !v.is_empty() => v,
        _ => CARGO_HOME_POR_DEFECTO.to_string(),
    };
    let args: Vec<String> = env::args().skip(1).collect();
    let out = args
        .first()
        .cloned()
        .unwrap_or_else(|| OUT_POR_DEFECTO.to_string());

    let src = match fuente(&cargo_home) {
        Some(s) => s,
        None => {
            eprintln!(
                "no encuentro rustc-demangle en la cache de cargo ({cargo_home}/registry/src)"
            );
            return 1;
        }
    };

    if fs::create_dir_all(&out).is_err() {
        eprintln!("md-compilar-demangle-rust: no puedo crear {out}");
        return 1;
    }
    let tmp = match temporal() {
        Some(t) => t,
        None => {
            eprintln!("md-compilar-demangle-rust: no puedo crear el temporal");
            return 1;
        }
    };

    println!("[demangle] crate: {}", src.display());

    let path = format!("{cargo_home}/bin");
    let path_actual = env::var("PATH").unwrap_or_default();
    let path_completo = format!("{path}:{path_actual}");

    let rlib = tmp.join("librustc_demangle.rlib");
    let mut cmd = Command::new("rustc");
    cmd.arg("--edition")
        .arg("2021")
        .arg("-O")
        .arg("--crate-type=rlib")
        .arg("--crate-name")
        .arg("rustc_demangle")
        .arg(src.join("src/lib.rs"))
        .arg("-o")
        .arg(&rlib);
    cmd.env("PATH", &path_completo);
    match cmd.status() {
        Ok(st) if !st.success() => {
            let _ = fs::remove_dir_all(&tmp);
            return st.code().unwrap_or(1);
        }
        Ok(_) => {}
        Err(e) => {
            eprintln!("md-compilar-demangle-rust: rustc: {e}");
            let _ = fs::remove_dir_all(&tmp);
            return 127;
        }
    }

    let main_rs = tmp.join("main.rs");
    if fs::write(&main_rs, MAIN_RS).is_err() {
        eprintln!(
            "md-compilar-demangle-rust: no puedo escribir {}",
            main_rs.display()
        );
        let _ = fs::remove_dir_all(&tmp);
        return 1;
    }

    let binario = PathBuf::from(&out).join("rustdemangle");
    let mut cmd = Command::new("rustc");
    cmd.arg("--edition")
        .arg("2021")
        .arg("-O")
        .arg(&main_rs)
        .arg("--extern")
        .arg(format!("rustc_demangle={}", rlib.display()))
        .arg("-o")
        .arg(&binario);
    cmd.env("PATH", &path_completo);
    match cmd.status() {
        Ok(st) if !st.success() => {
            let _ = fs::remove_dir_all(&tmp);
            return st.code().unwrap_or(1);
        }
        Ok(_) => {}
        Err(e) => {
            eprintln!("md-compilar-demangle-rust: rustc: {e}");
            let _ = fs::remove_dir_all(&tmp);
            return 127;
        }
    }

    let _ = fs::remove_dir_all(&tmp);
    println!("[demangle] binario: {}", binario.display());

    // The self test: one symbol through the demangler.
    let mut cmd = Command::new(&binario);
    cmd.stdin(Stdio::piped());
    if let Ok(mut hijo) = cmd.spawn() {
        if let Some(stdin) = hijo.stdin.as_mut() {
            let _ = stdin.write_all(format!("{SIMBOLO}\n").as_bytes());
        }
        let _ = hijo.wait();
    }
    0
}

/// The crate of the cache (registry/src/*/rustc-demangle-*, the first one).
///
/// The registry of cargo has ONE DIRECTORY PER REGISTRY (index.crates.io-...)
/// and the crates live inside it: the glob of the shell was
/// `registry/src/*/rustc-demangle-*`.
fn fuente(cargo_home: &str) -> Option<PathBuf> {
    let src_dir = Path::new(cargo_home).join("registry/src");
    let mut registros: Vec<PathBuf> = Vec::new();
    for entrada in fs::read_dir(&src_dir).ok()? {
        let entrada = entrada.ok()?;
        if entrada.path().is_dir() {
            registros.push(entrada.path());
        }
    }
    registros.sort();
    for registro in registros {
        let mut nombres: Vec<String> = Vec::new();
        if let Ok(d) = fs::read_dir(&registro) {
            for entrada in d.flatten() {
                let nombre = entrada.file_name().to_string_lossy().to_string();
                if nombre.starts_with("rustc-demangle-") && entrada.path().is_dir() {
                    nombres.push(nombre);
                }
            }
        }
        nombres.sort();
        if let Some(n) = nombres.first() {
            return Some(registro.join(n));
        }
    }
    None
}

/// A temporary directory (the mktemp -d of the shell).
fn temporal() -> Option<PathBuf> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = env::temp_dir().join(format!(
        "md-demangle-{}-{}-{}",
        std::process::id(),
        nanos,
        nanos.rotate_left(17)
    ));
    fs::create_dir(&dir).ok()?;
    Some(dir)
}
