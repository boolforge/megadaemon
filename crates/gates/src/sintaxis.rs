//! The SYNTAX gate: every `.rs` is parsed with rustfmt BEFORE compiling.
//!
//! MEASURED (2026-11-22): `main` broke TWICE because a merge concatenated
//! text:
//!   * `rust-core/src/backup_catalog.rs` -> `"ResumenInventario {"` DUPLICATED
//!     => "unclosed delimiter" => it brought down the 3 build jobs and the
//!     release;
//!   * `rust-core/tests/llm_routing.rs` -> a '<' in the NAME of a test
//!     => the test binary did not compile => the quality job died.
// ! Compiling the whole crate takes 10 min and eats the RAM of the runner;
// ! rustfmt sees this in SECONDS and without RAM.
//!
// ! It is not a FORMAT gate: rustfmt only fails here if the file does NOT
//! PARSE.
//!
//! The files of THIRD PARTIES are not analyzed: `artifacts/` holds material
// ! downloaded for analysis (ACPira, acpschema, mcode, goose, Codewhale) plus
//! the decompiled code of other products: 6.206 foreign `.rs` files, 169 of
// ! them do not parse (they are Rust of other versions): the gate reported 169
// ! errors that were NOT of the repository.
//!
//! This module used to be `tools/check-sintaxis.sh` (65 lines).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Mutex;

// / The directories that never hold the code of the crate.
const EXCLUIDOS: [&str; 3] = ["target", "artifacts", "vendor"];

// /The files of Rust of the repository.
fn ficheros_rust(raiz: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut pila = vec![raiz.to_path_buf()];
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for e in entradas.flatten() {
            let p = e.path();
            let nombre = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if EXCLUIDOS.contains(&nombre.as_str()) || nombre.starts_with('.') {
                    continue;
                }
                pila.push(p);
            } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

// / The gate.
pub fn cmd(_args: &[String], raiz: &Path) -> ExitCode {
    let ficheros = ficheros_rust(raiz);
    let total = ficheros.len();
    if total == 0 {
        println!("::notice::no hay ficheros .rs que analizar");
        return ExitCode::SUCCESS;
    }

    // The parse of each file is INDEPENDENT: they run at the same time (the
    // shell did them one by one: 20 s that are now 3 s).
    let hilos = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 16);
    let trozos: Vec<Vec<PathBuf>> = (0..hilos)
        .map(|h| {
            ficheros
                .iter()
                .enumerate()
                .filter(|(i, _)| i % hilos == h)
                .map(|(_, p)| p.clone())
                .collect()
        })
        .collect();
    let fallos: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());
    let analizados = Mutex::new(0usize);
    std::thread::scope(|s| {
        let mut handle = Vec::new();
        for trozo in &trozos {
            let fallos = &fallos;
            let analizados = &analizados;
            handle.push(s.spawn(move || {
                for f in trozo {
                    let salida = Command::new("rustfmt")
                        .args(["--edition", "2021", "--emit", "stdout", "--quiet"])
                        .arg(f)
                        .output();
                    match salida {
                        Ok(o) if !o.status.success() => {
                            let mut texto = String::from_utf8_lossy(&o.stderr).to_string();
                            let sal = String::from_utf8_lossy(&o.stdout).to_string();
                            texto.push_str(&sal);
                            let lineas: Vec<&str> = texto.lines().take(6).collect();
                            fallos.lock().unwrap().push((f.clone(), lineas.join("\n")));
                        }
                        Ok(_) => {
                            *analizados.lock().unwrap() += 1;
                        }
                        Err(e) => {
                            fallos.lock().unwrap().push((f.clone(), e.to_string()));
                        }
                    }
                }
            }));
        }
        for h in handle {
            let _ = h.join();
        }
    });

    let mut lista = fallos.into_inner().unwrap();
    lista.sort();
    println!(
        "::notice::ficheros rust analizados: {} · con error de sintaxis: {}",
        total,
        lista.len()
    );
    if !lista.is_empty() {
        for (f, texto) in &lista {
            println!(
                "::error file={}::no parsea (sintaxis):",
                f.strip_prefix(raiz).unwrap_or(f).to_string_lossy()
            );
            for l in texto.lines().take(6) {
                println!("{}", l);
            }
        }
        println!(
            "SINTASIS ROTA en {} fichero(s) - no compiles todavia",
            lista.len()
        );
        return ExitCode::from(1);
    }
    println!("sintaxis OK en los {} ficheros", total);
    ExitCode::SUCCESS
}
