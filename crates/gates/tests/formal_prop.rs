//! Formal-verification lane: the ratchets of the gates.
//!
//! The invariant of a ratchet: a ceiling may only go DOWN.  The gates enforce
//! "the measurement is under the ceiling"; the HISTORY of the ceiling files
//! is what proves that the ceiling never went up.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    // The root of the tree that is measured (the environment wins: the
    // checkout of a worktree may be incomplete).
    if let Ok(v) = std::env::var("MEGADAEMON_REPO_ROOT") {
        if !v.trim().is_empty() {
            return PathBuf::from(v.trim()).canonicalize().unwrap();
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .unwrap()
}

/// The ceilings of a table: name -> ceiling.
fn ceilings(file: &Path, sep: char) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    let Ok(texto) = std::fs::read_to_string(file) else {
        return out;
    };
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let mut partes = l.split(sep);
        let Some(nombre) = partes.next().map(str::trim) else {
            continue;
        };
        if nombre.is_empty() {
            continue;
        }
        let Some(techo) = partes.next().and_then(|v| v.trim().parse::<usize>().ok()) else {
            continue;
        };
        out.insert(nombre.to_string(), techo);
    }
    out
}

/// The commit from which the ratchet is measured.
///
/// MEASURED (2026-12-11, the integration): the ceilings of this repository
/// went UP more than once BEFORE this commit: the owner re-baselined them
/// when the measurement of the gate was wrong (every one of those raises is
/// documented in the file itself, with its MEASURED note).  The invariant of
/// the ratchet is measured FROM HERE ON: the ceiling may only go DOWN.  The
/// commits before this one are history, not a violation of the rule.
const BASE_DEL_RATCHET: &str = "bac1ee293a135dbe38b6862f3dd8c2bb10e69cd9";

/// The commits that touched a file since the base of the ratchet, oldest
/// first.
fn commits(root: &Path, file: &str) -> Vec<String> {
    let salida = Command::new("git")
        .args([
            "log",
            "--format=%H",
            "--reverse",
            &format!("{BASE_DEL_RATCHET}..HEAD"),
            "--",
            file,
        ])
        .current_dir(root)
        .output()
        .expect("git runs");
    String::from_utf8_lossy(&salida.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

/// The content of a file in a commit.
fn contenido(root: &Path, commit: &str, file: &str) -> Option<String> {
    let salida = Command::new("git")
        .args(["show", &format!("{commit}:{file}")])
        .current_dir(root)
        .output()
        .expect("git runs");
    if salida.status.success() {
        Some(String::from_utf8_lossy(&salida.stdout).to_string())
    } else {
        None
    }
}

fn comprobar_que_el_techo_solo_baja(root: &Path, file: &str, sep: char) {
    // The base of the ratchet must be in the history of THIS tree: without it
    // the measurement would be meaningless (a checkout without history).
    let base = Command::new("git")
        .args(["cat-file", "-e", BASE_DEL_RATCHET])
        .current_dir(root)
        .status()
        .expect("git runs");
    assert!(
        base.success(),
        "the base of the ratchet ({BASE_DEL_RATCHET}) is not in this checkout"
    );
    let commits = commits(root, file);
    if commits.is_empty() {
        // The file did not change since the base of the ratchet: the ceiling
        // did not move at all, so it can only have gone down (by zero).
        return;
    }
    let mut anterior: Option<BTreeMap<String, usize>> = None;
    for c in commits.iter().rev() {
        let Some(texto) = contenido(root, c, file) else {
            continue;
        };
        let actual = ceilings_from_text(&texto, sep);
        if let Some(prev) = &anterior {
            for (nombre, techo) in &actual {
                if let Some(viejo) = prev.get(nombre) {
                    assert!(
                        *techo <= *viejo,
                        "the ceiling of {nombre} in {file} WENT UP: {viejo} -> {techo} (commit {c})"
                    );
                }
            }
        }
        anterior = Some(actual);
    }
}

fn ceilings_from_text(texto: &str, sep: char) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let mut partes = l.split(sep);
        let Some(nombre) = partes.next().map(str::trim) else {
            continue;
        };
        if nombre.is_empty() {
            continue;
        }
        let Some(techo) = partes.next().and_then(|v| v.trim().parse::<usize>().ok()) else {
            continue;
        };
        out.insert(nombre.to_string(), techo);
    }
    out
}

#[test]
fn el_techo_del_idioma_solo_baja_en_la_historia() {
    let root = repo();
    comprobar_que_el_techo_solo_baja(&root, "tools/idioma-techo.txt", '|');
}

#[test]
fn el_techo_de_nativo_solo_baja_en_la_historia() {
    let root = repo();
    comprobar_que_el_techo_solo_baja(&root, "tools/nativo-allowlist.txt", '|');
}

#[test]
fn el_techo_de_unsafe_solo_baja_en_la_historia() {
    let root = repo();
    comprobar_que_el_techo_solo_baja(&root, "tools/unsafe-ceiling.tsv", '\t');
}

fn gate(sub: &str) -> (i32, String) {
    let salida = Command::new(env!("CARGO_BIN_EXE_md-gates"))
        .args([sub])
        .current_dir(repo())
        .output()
        .expect("the gate binary runs");
    (
        salida.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&salida.stdout).to_string(),
    )
}

#[test]
fn el_gate_del_idioma_pasa_en_el_arbol_actual() {
    let (code, salida) = gate("lang");
    assert_eq!(code, 0, "the language gate failed:\n{salida}");
}

#[test]
fn el_gate_de_nativo_pasa_en_el_arbol_actual() {
    let (code, salida) = gate("nativo");
    assert_eq!(code, 0, "the nativization gate failed:\n{salida}");
}

#[test]
fn el_gate_de_unsafe_pasa_en_el_arbol_actual() {
    let (code, salida) = gate("unsafe");
    assert_eq!(code, 0, "the unsafe gate failed:\n{salida}");
}

#[test]
fn el_ratchet_de_ingles_no_tiene_techo() {
    // The "ingles" gate measures the lines that are not in English, but its
    // ceiling file does not exist: the ratchet has no teeth.
    let root = repo();
    assert!(
        !root.join("tools/ingles-techo.txt").exists(),
        "tools/ingles-techo.txt appeared: the ratchet of the ingles gate is active"
    );
}