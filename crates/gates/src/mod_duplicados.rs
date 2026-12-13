//! The gate of the DUPLICATE `mod` declarations: the signature of E0428.
//!
//! MEASURED (2026-12-07, the integrated revision ba66dc78): a commit said that
//! it fixed 'the tests of the supervisor were DUPLICATED (the build did not
//! compile)' and its diff was 654 lines of comment and ZERO of code: the file
//! still had TWO `mod tests` at the same level, so the test target did not
//! compile (E0428) and the CI died with rc=101 without running a single test.
//!
//! The `higiene` gate does NOT see it: it scans `rust-core/src` and it checks
//! that every declaration RESOLVES, not that it is declared twice.
//!
//! The rule: in ONE file, the same module name may not be declared twice at
//! the same indentation.  Another file is another scope, and a nested `mod`
//! inside another one is a different level.
//!
//! This module used to be `tools/auditar-mod-duplicados.py` (56 lines).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The declaration of a module in a line: (indentation, name).
fn declaracion(linea: &str) -> Option<(usize, String)> {
    let sin = linea.trim_start();
    let sangria = linea.len() - sin.len();
    let resto = sin
        .strip_prefix("pub(crate) ")
        .or_else(|| sin.strip_prefix("pub(super) "))
        .or_else(|| sin.strip_prefix("pub "))
        .unwrap_or(sin);
    let resto = resto.strip_prefix("unsafe ").unwrap_or(resto);
    let resto = resto.strip_prefix("async ").unwrap_or(resto);
    let resto = resto.strip_prefix("mod ")?;
    let nombre: String = resto
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if nombre.is_empty() {
        return None;
    }
    let tras = resto[nombre.len()..].trim_start();
    if !(tras.starts_with('{') || tras.starts_with(';')) {
        return None;
    }
    Some((sangria, nombre))
}

/// Every .rs of the tree, WITHOUT the build and the preserved artifacts.
fn ficheros_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        let nombre = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if p.is_dir() {
            if matches!(nombre.as_str(), ".git" | "target" | "node_modules" | "artifacts") {
                continue;
            }
            ficheros_rs(&p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// The gate.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let base = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| raiz.to_path_buf());
    let mut ficheros = Vec::new();
    ficheros_rs(&base, &mut ficheros);
    ficheros.sort();
    let mut hallazgos = 0usize;
    for f in &ficheros {
        let Ok(texto) = fs::read_to_string(f) else {
            continue;
        };
        let mut vistos: BTreeMap<(usize, String), Vec<usize>> = BTreeMap::new();
        for (i, linea) in texto.lines().enumerate() {
            if let Some(clave) = declaracion(linea) {
                vistos.entry(clave).or_default().push(i + 1);
            }
        }
        for ((_, nombre), lineas) in &vistos {
            if lineas.len() > 1 {
                hallazgos += 1;
                println!(
                    "::error file={}::the module '{}' is declared {} times at the same level (E0428): lines {:?}",
                    f.display(),
                    nombre,
                    lineas.len(),
                    lineas
                );
            }
        }
    }
    if hallazgos == 0 {
        println!(
            "::notice::no module is declared twice at the same level in {} file(s)",
            ficheros.len()
        );
        ExitCode::SUCCESS
    } else {
        println!(
            "::error::{} duplicate declaration(s): the test target does not compile (E0428)",
            hallazgos
        );
        ExitCode::from(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_declaration_is_seen() {
        assert_eq!(declaracion("mod tests {"), Some((0, "tests".to_string())));
        assert_eq!(declaracion("    mod x;"), Some((4, "x".to_string())));
        assert_eq!(declaracion("pub mod z {"), Some((0, "z".to_string())));
        assert_eq!(declaracion("pub(crate) mod w;"), Some((0, "w".to_string())));
    }

    #[test]
    fn a_comment_is_not_a_declaration() {
        assert_eq!(declaracion("// mod tests {"), None);
        assert_eq!(declaracion("/// mod tests {"), None);
        assert_eq!(declaracion("let modular = 1;"), None);
    }
}
