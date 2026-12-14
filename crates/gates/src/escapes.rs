//! The ratchet of the ESCAPES: the attributes that hide the dead code and
//! silence the compiler.
//!
//! WHAT IT FORBIDS
//! ---------------
//! `#[allow(dead_code)]` (and its `#[expect(dead_code)]` twin) tells the
//! compiler "do not tell me that this is dead".  That is exactly how dead
//! code grows: the warning is silenced and nobody wires the function.
//!
//! MEASURED (2026-12-08): the tree had **27** of them in 18 files (10 of them
//! in `signing.rs`) and NOT ONE of the other escape families.  They are the
//! FROZEN debt of the migration, and this gate is the ratchet that keeps
//! them from growing: the ceiling of every file is in
//! `tools/escapes-ceiling.tsv` and it can only go DOWN.
//!
//! The rule of the house: **there is no dead code: it is RESURRECTED** (wired
//! into the catalog, the dispatch, the knobs or the tool) **or it is DELETED**
//! after checking that nothing uses it.  The escape is not an option.
//!
//! NOT forbidden: `#[allow(clippy::...)]` (the clippy lints are style, not
//! dead code) and `#[allow(missing_docs)]` (the debt of the documentation is
//! measured by its own gate).

use crate::lex;
use crate::walk::{self, WalkOptions};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The roots of the Rust code that are scanned.
const RAICES: [&str; 2] = ["rust-core/src", "crates"];

/// The file with the ceilings (one line per file: path TAB count).
const TECHO: &str = "tools/escapes-ceiling.tsv";

/// The escapes that are FORBIDDEN (the lint and the reason).
///
/// The `dead_code` family hides the code that nobody calls; the `unused`
/// family hides the assignments and the variables that are written and never
/// read; `unreachable_patterns` hides a match arm that can never run (a real
/// bug, like a duplicated arm).
const PROHIBIDOS: &[(&str, &str)] = &[
    ("dead_code", "the code that nobody calls is resurrected or deleted"),
    ("unused", "the variables and the imports that are not used are removed"),
    ("unused_variables", "an unused variable is a bug or a leftover"),
    ("unused_assignments", "an assignment that is never read is dead code"),
    ("unused_imports", "an unused import is removed"),
    ("unused_mut", "a `mut` that is not needed is removed"),
    ("unused_parens", "the parentheses that are not needed are removed"),
    ("unreachable_patterns", "an arm that can never run is a bug"),
    ("unreachable_code", "the code after a return is dead code"),
];

/// An escape found in a file.
struct Escape {
    /// The silenced lint.
    lint: &'static str,
    /// 1-based line number.
    linea: usize,
}

/// Extracts forbidden lint escapes from a masked Rust code line.
///
/// Handles comma-separated lint lists (`#[allow(dead_code, unused_imports)]`)
/// and requires a word boundary before `allow(` / `expect(`.
fn escapes_de_linea(linea: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    let bytes = linea.as_bytes();
    for forma in ["allow(", "expect("] {
        let mut desde = 0usize;
        while let Some(i) = linea[desde..].find(forma) {
            let start = desde + i;
            let boundary_ok = start == 0 || !lex::es_palabra(bytes[start - 1]);
            let ini = start + forma.len();
            if boundary_ok {
                let fin = linea[ini..].find(')').map(|p| ini + p).unwrap_or(linea.len());
                for item in linea[ini..fin].split(',') {
                    let nombre = item.trim();
                    if let Some((prohibido, _)) = PROHIBIDOS.iter().find(|(l, _)| *l == nombre) {
                        out.push(*prohibido);
                    }
                }
            }
            desde = ini;
            if desde >= linea.len() {
                break;
            }
        }
    }
    out
}

/// Discovers Rust files under `raiz/base` (git-tracked with fallback).
fn ficheros_rust(raiz: &Path, base: &str) -> Vec<PathBuf> {
    let dir = raiz.join(base);
    let opts = WalkOptions {
        extensions: &["rs"],
        excluded_dirs: &["target", "target-test", ".git"],
        ..WalkOptions::default()
    };
    walk::discover_files(&dir, &opts)
}

/// Reads the ceilings: file -> count.
fn cargar_techo(raiz: &Path) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    let Ok(texto) = fs::read_to_string(raiz.join(TECHO)) else {
        return out;
    };
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let mut partes = l.split('\t');
        let Some(ruta) = partes.next() else {
            continue;
        };
        let Some(puntos) = partes.next().and_then(|p| p.trim().parse::<usize>().ok()) else {
            continue;
        };
        out.insert(ruta.to_string(), puntos);
    }
    out
}

/// The gate.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let actualizar = args.iter().any(|a| a == "--update");

    // --- the inventory ---------------------------------------------------
    let mut found: BTreeMap<String, Vec<Escape>> = BTreeMap::new();
    for base in RAICES {
        for f in ficheros_rust(raiz, base) {
            let Ok(crudo) = fs::read_to_string(&f) else {
                continue;
            };
            let codigo = lex::sin_comentarios(&crudo);
            let mut escapes = Vec::new();
            for (n, linea) in codigo.split('\n').enumerate() {
                for lint in escapes_de_linea(linea) {
                    escapes.push(Escape { lint, linea: n + 1 });
                }
            }
            if escapes.is_empty() {
                continue;
            }
            let rel = f
                .strip_prefix(raiz)
                .unwrap_or(&f)
                .to_string_lossy()
                .to_string();
            found.insert(rel, escapes);
        }
    }

    // --- the comparison with the ceiling ----------------------------------
    let techo = cargar_techo(raiz);
    let mut fallos: Vec<String> = Vec::new();
    let mut bajas: Vec<(String, usize)> = Vec::new();
    for (rel, escapes) in &found {
        let n = escapes.len();
        match techo.get(rel) {
            None => fallos.push(format!(
                "{rel}: {n} escape(s) NUEVO(S): {} (no esta en {TECHO})",
                escapes
                    .iter()
                    .map(|e| format!("{} (linea {})", e.lint, e.linea))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
            Some(techo_n) if n > *techo_n => fallos.push(format!(
                "{rel}: {n} escapes y el techo es {techo_n}: el techo NO puede subir"
            )),
            Some(techo_n) if n < *techo_n => bajas.push((rel.clone(), n)),
            _ => {}
        }
    }

    // --- the report ------------------------------------------------------
    let total: usize = found.values().map(|v| v.len()).sum();
    println!("escapes: {total} en {} archivo(s)", found.len());
    for (rel, escapes) in &found {
        println!("  {rel}: {}", escapes.len());
        for e in escapes {
            println!("    {} (linea {})", e.lint, e.linea);
        }
    }
    if !bajas.is_empty() {
        println!("el techo puede BAJAR:");
        for (rel, n) in &bajas {
            println!("  {rel}: {n}");
        }
    }

    if actualizar {
        let mut texto = String::new();
        texto.push_str("# The ceiling of the escapes of every file (the gate escapes).\n");
        texto.push_str("# The number may only go DOWN: the dead code is resurrected or deleted.\n");
        texto.push_str("# path TAB count\n");
        for (rel, escapes) in &found {
            texto.push_str(&format!("{rel}\t{}\n", escapes.len()));
        }
        let ruta = raiz.join(TECHO);
        if let Some(dir) = ruta.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Err(e) = fs::write(&ruta, texto) {
            eprintln!("no se pudo escribir {}: {e}", ruta.display());
            return ExitCode::from(1);
        }
        println!("techo escrito: {}", ruta.display());
        return ExitCode::SUCCESS;
    }

    if !fallos.is_empty() {
        eprintln!("::error::los escapes del codigo esconden el codigo muerto:");
        for f in &fallos {
            eprintln!("  {f}");
        }
        eprintln!("::error::resucita el codigo (catalogo, dispatch, knobs o tool) o BORRALO");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_multi_lint_allow_and_respects_word_boundaries() {
        assert_eq!(
            escapes_de_linea("#[allow(dead_code, unused_imports)]"),
            vec!["dead_code", "unused_imports"]
        );
        assert!(escapes_de_linea("fn my_allow(dead_code: u8) {}").is_empty());
        assert!(escapes_de_linea("#[allow(clippy::too_many_arguments)]").is_empty());
    }
}