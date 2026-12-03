//! The nativization meter and gate, in Rust.
//!
//! WHAT IT MEASURES
//! -----------------
//! The goal (2026-11-30) is "maximize the nativization as much as possible,
//! to 100 %".  This module turns that into something VERIFIABLE in the CI:
//!
//!   * **CLOSED ALLOWLIST**: every `.sh` of `deploy/` and `tools/` has to be
//!     in `tools/nativo-allowlist.txt`.  A new one that is not declared fails
//!     the CI: shell cannot sneak in.
//!   * **RATCHET**: a file marked `pendiente` (product that has to become
//!     native) may not GROW.  Every phase that nativizes it lowers its
//!     ceiling and the meter goes up.  The shell does not come back.
//!   * **METER**: it prints how many lines of shell are left to nativize.
//!
//! WHY SOME SHELL STAYS
//! --------------------
//!   * `deploy/megadaemon-oneliner.sh` — the GATEWAY: it is the FIRST thing
//!     that runs on the phone, when there is no binary to install yet.
//!   * the TEST BANKS (`tools/test-oneliner*.sh`) — they fake the phone (their
//!     `grep` and their `kill` are fake): a bank in Rust could not mount the
//!     same scenario.
//!   * the INFRASTRUCTURE of the CI — it is installed neither in the phone
//!     nor in the server.
//!
//! What is INSTALLED and RUN (the phone, the server, the PC) has to be
//! 100 % native: that is the goal, and this gate keeps it that way.
//!
//! This module used to be `tools/check-nativo.sh` (114 lines).

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

/// The allowlist of the shell.
const LISTA: &str = "tools/nativo-allowlist.txt";

/// An entry of the allowlist.
struct Entrada {
    rel: String,
    max: usize,
    queda: bool,
}

/// Reads the allowlist.
fn cargar_lista(raiz: &Path) -> Vec<Entrada> {
    let mut out = Vec::new();
    let Ok(texto) = fs::read_to_string(raiz.join(LISTA)) else {
        return out;
    };
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let mut partes = l.split('|');
        let Some(rel) = partes.next().map(str::trim) else {
            continue;
        };
        if rel.is_empty() {
            continue;
        }
        let max = partes
            .next()
            .and_then(|m| m.trim().parse::<usize>().ok())
            .unwrap_or(usize::MAX);
        let estado = partes.next().unwrap_or("").trim();
        out.push(Entrada {
            rel: rel.to_string(),
            max,
            queda: estado == "queda",
        });
    }
    out
}

/// The versioned shell files (`git ls-files`): the gate measures the
/// REPOSITORY, not the worktree (which may have files of another agent).
fn ficheros_sh(raiz: &Path) -> Vec<String> {
    let salida = Command::new("git")
        .args(["ls-files", "deploy/*.sh", "tools/*.sh"])
        .current_dir(raiz)
        .output();
    if let Ok(o) = salida {
        if o.status.success() {
            let texto = String::from_utf8_lossy(&o.stdout).to_string();
            return texto
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect();
        }
    }
    // No git (a tarball, a copy): the shell of the tree.
    let mut out = Vec::new();
    for dir in ["deploy", "tools"] {
        let Ok(entradas) = fs::read_dir(raiz.join(dir)) else {
            continue;
        };
        for e in entradas.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("sh") {
                let rel = p
                    .strip_prefix(raiz)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .to_string();
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}

/// The number of lines of a file (`wc -l`: the newlines).
fn lineas(datos: &[u8]) -> usize {
    datos.iter().filter(|b| **b == b'\n').count()
}

/// The gate.
pub fn cmd(_args: &[String], raiz: &Path) -> ExitCode {
    let lista = cargar_lista(raiz);
    if lista.is_empty() && !raiz.join(LISTA).exists() {
        println!("ERROR: no existe {}", LISTA);
        return ExitCode::from(1);
    }

    let mut errores = 0usize;
    let mut avisos = 0usize;

    // --- 1) every .sh has to be declared ----------------------------------
    let declarados: BTreeSet<&str> = lista.iter().map(|e| e.rel.as_str()).collect();
    for rel in ficheros_sh(raiz) {
        if !declarados.contains(rel.as_str()) {
            println!("ERROR: {} NO está en la lista blanca de shell", rel);
            println!("       si es arnés o infra, decláralo en {};", LISTA);
            println!("       si es producto, pásalo a nativo (no hay excepción).");
            errores += 1;
        }
    }

    // --- 2) the ratchet and the inventory ----------------------------------
    let mut total = 0usize;
    let mut queda = 0usize;
    let mut pendiente = 0usize;
    let mut fich_queda = 0usize;
    let mut fich_pend = 0usize;

    for e in &lista {
        let ruta = raiz.join(&e.rel);
        let Ok(datos) = fs::read(&ruta) else {
            println!(
                "AVISO: {} ya no existe (¿nativizado?): quítalo de la lista",
                e.rel
            );
            avisos += 1;
            continue;
        };
        let n = lineas(&datos);
        if n > e.max {
            println!(
                "ERROR: {} tiene {} líneas y su techo es {}",
                e.rel, n, e.max
            );
            println!("       el shell no puede CRECER: nativiza en vez de crecer.");
            errores += 1;
        }
        total += n;
        if e.queda {
            queda += n;
            fich_queda += 1;
        } else {
            pendiente += n;
            fich_pend += 1;
        }
    }

    // --- 3) the meter --------------------------------------------------------
    let pct = if total > 0 {
        (total - pendiente) * 100 / total
    } else {
        100
    };
    println!(
        "nativización: {}% · shell por nativizar: {} de {} líneas ({} ficheros)",
        pct, pendiente, total, fich_pend
    );
    println!(
        "  irreducible (portón + banco + infra): {} líneas ({} ficheros)",
        queda, fich_queda
    );

    if errores > 0 {
        println!("NATIVIZACIÓN ROTA: {} error(es)", errores);
        return ExitCode::from(1);
    }
    println!("nativización OK ({} aviso(s))", avisos);
    ExitCode::SUCCESS
}
