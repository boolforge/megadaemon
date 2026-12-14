// ! The HYGIENE gate, in Rust: the modules declared twice and the files that
//! nobody declared.
//!
// ! MEASURED (2026-12-03): the CI ran this with a SHELL block (grep + sed +
//! a for loop) inside the `quality` job: a script that only runs in the
// ! CI, that the editor cannot check and that nobody can call from a tool.
// ! Now it is a gate of the repository, in Rust, with a self-test.
//!
// ! MEASURED (2026-11-21, three times): a merge of fleet left
//! `pub mod peers;` and `pub mod backup_ab;` DECLARED TWICE (E0428) and
//! `store_manager` without declaration (E0433) => the lib did not compile
//! => the four jobs of the CI went red => NO ARM64 was published (10 h
//! without a binary).

use crate::lex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Extracts top-level module declarations (`pub mod x;`, `pub(crate) mod x;`,
/// `mod x;`) with exact 1-based line numbers, ignoring comments and strings.
fn declaraciones(texto: &str) -> Vec<(String, usize)> {
    let codigo = lex::sin_comentarios(texto);
    let mut out = Vec::new();
    for (i, linea) in codigo.split('\n').enumerate() {
        let s = linea.trim();
        let resto = s
            .strip_prefix("pub(crate) mod ")
            .or_else(|| s.strip_prefix("pub(super) mod "))
            .or_else(|| s.strip_prefix("pub mod "))
            .or_else(|| s.strip_prefix("mod "))
            .unwrap_or("");
        let Some(nombre) = resto.strip_suffix(';') else {
            continue;
        };
        let nombre = nombre.trim();
        // Only plain external declarations; inline `mod x { .. }` has no `;`.
        if nombre.is_empty()
            || !nombre
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            continue;
        }
        out.push((nombre.to_string(), i + 1));
    }
    out
}

// / The modules declared more than once.
pub fn duplicados(texto: &str) -> Vec<(String, Vec<usize>)> {
    let mut cuenta: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (nombre, linea) in declaraciones(texto) {
        cuenta.entry(nombre).or_default().push(linea);
    }
    cuenta
        .into_iter()
        .filter(|(_, lineas)| lineas.len() > 1)
        .collect()
}

/// The files of `dir` that nobody declared.
pub fn sin_declarar(dir: &Path, texto_lib: &str) -> Vec<String> {
    let declarados: Vec<String> = declaraciones(texto_lib).into_iter().map(|(n, _)| n).collect();
    let mut out = Vec::new();
    let Ok(entradas) = fs::read_dir(dir) else {
        return out;
    };
    let mut nombres: Vec<String> = entradas
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".rs"))
        .collect();
    nombres.sort();
    for nombre in nombres {
        let base = nombre.trim_end_matches(".rs");
        if base == "lib" || base == "main" {
            continue;
        }
        if !declarados.iter().any(|d| d == base) {
            out.push(nombre);
        }
    }
    out
}

/// The gate: `md-gates higiene [dir]`.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let dir = args
        .first()
        .map(|s| {
            let p = PathBuf::from(s);
            if p.is_absolute() {
                p
            } else {
                raiz.join(p)
            }
        })
        .unwrap_or_else(|| raiz.join("rust-core").join("src"));
    let lib = dir.join("lib.rs");
    let Ok(texto) = fs::read_to_string(&lib) else {
        println!("::error::no se pudo leer {}", lib.display());
        return ExitCode::from(2);
    };
    let mut errores = 0usize;

    let dups = duplicados(&texto);
    if !dups.is_empty() {
        errores += 1;
        println!("::error::modulos declarados mas de una vez en {}", lib.display());
        for (nombre, lineas) in &dups {
            println!("    {} (lineas {:?})", nombre, lineas);
        }
    } else {
        println!("OK: ninguna declaracion duplicada");
    }

    let huerfanos = sin_declarar(&dir, &texto);
    if !huerfanos.is_empty() {
        errores += 1;
        println!("::error::modulos sin declarar en {}", lib.display());
        for h in &huerfanos {
            println!("    {}", h);
        }
    } else {
        println!("OK: todos los modulos estan declarados");
    }

    if errores > 0 {
        println!("HIGIENE: {} problema(s)", errores);
        return ExitCode::from(1);
    }
    println!("HIGIENE: OK (la lib compila: nada declarado dos veces, nada sin declarar)");
    ExitCode::SUCCESS
}

// / The self-test: the gate sees its own problems.
pub fn self_test() -> bool {
    let dir = std::env::temp_dir().join(format!("md-selftest-higiene-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let lib = "pub mod peers;\npub mod peers;\npub mod backup_ab;\n";
    let _ = fs::write(dir.join("lib.rs"), lib);
    let _ = fs::write(dir.join("peers.rs"), "");
    let _ = fs::write(dir.join("store_manager.rs"), "");
    let d = duplicados(lib);
    let h = sin_declarar(&dir, lib);
    let ok = d.len() == 1 && d[0].0 == "peers" && h.len() == 1 && h[0] == "store_manager.rs";
    let _ = fs::remove_dir_all(&dir);
    ok
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ve_los_duplicados_y_los_huerfanos() {
        assert!(self_test());
    }

    #[test]
    fn los_bloques_en_linea_no_son_declaraciones() {
        let d = declaraciones("mod a {\n}\npub mod b;\n");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].0, "b");
    }
}
