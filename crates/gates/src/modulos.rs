// ! The module-resolution gate, in Rust.
//!
//! It used to be `tools/check-modulos.py` (134 lines).
//!
//! THE RULE OF RUSTC (measured on 2026-11-30 with a mirror crate, `rustc`
//! E0583):
//! * A file `dir/stem.rs` that is NOT `mod.rs` is the module `p::stem`;
//!   its children live in `dir/stem/` (NOT in `dir/`).
//! * A file `dir/stem/mod.rs` is the module `p::stem`; its children live
//!   in `dir/stem/`.
//! * An `#[path = "x.rs"]` is resolved against the DIRECTORY of the file
// !   that contains it.
//! * An inline `mod N { ... }` block: its children live in `<dir>/N/`.
//!
//! WHY IT EXISTS: `rustfmt` on a loose file treats that file as the root
//! and gives a FALSE verdict (MEASURED: `pc/base.rs` declared
//! `pub mod build;` and the real file is `pc/build.rs`, not
//! `pc/base/build.rs`; rustfmt only saw it when fixing `pc.rs`).
//!
// ! BUG FIXED IN THE PORT (2026-12-03): the Python version only counted the
// ! braces of a line when a block was ALREADY open, so the block that the
// ! line itself opened was closed again on the next line (its depth was
// ! never increased).  The children of an inline block were then looked up
// ! in the WRONG directory.  Here the depth is counted on every line and a
// ! block is closed when the depth goes BELOW the depth it was opened at.

use crate::lex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// A module declaration that does not resolve to a file.
#[derive(Clone, Debug)]
pub struct Problema {
    pub linea: usize,
    pub modulo: String,
    pub candidato: PathBuf,
}

/// Strips a trailing `//` comment from a single line.
pub fn fuera_de_comentario(linea: &str) -> &str {
    match linea.find("//") {
        Some(i) => &linea[..i],
        None => linea,
    }
}

/// Extracts a `mod` declaration from a line: `(name, is_inline_block)`.
pub fn mod_de_linea(linea: &str) -> Option<(String, bool)> {
    let mut t = linea.trim_start();
    if t.starts_with("pub") {
        let mut a = &t[3..];
        if a.starts_with('(') {
            let i = a.find(')')?;
            a = &a[i + 1..];
        }
        let recortado = a.trim_start();
        // `pub` must be followed by whitespace.
        if recortado.len() == a.len() {
            return None;
        }
        t = recortado;
    }
    let resto = t.strip_prefix("mod")?;
    let tras = resto.trim_start();
    if tras.len() == resto.len() {
        // `mod` must be followed by whitespace.
        return None;
    }
    let bytes = tras.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    if !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return None;
    }
    let mut fin = 1;
    while fin < bytes.len() && (bytes[fin].is_ascii_alphanumeric() || bytes[fin] == b'_') {
        fin += 1;
    }
    let nombre = tras[..fin].to_string();
    let despues = tras[fin..].trim_start();
    if despues.starts_with(';') {
        return Some((nombre, false));
    }
    if despues.starts_with('{') {
        return Some((nombre, true));
    }
    None
}

/// Extracts `#[path = "..."]` from a line.
pub fn path_attr(linea: &str) -> Option<String> {
    let i = linea.find("#[path")?;
    let resto = &linea[i + 6..];
    let j = resto.find('=')?;
    let tras = resto[j + 1..].trim_start();
    let tras = tras.strip_prefix('"')?;
    let k = tras.find('"')?;
    if !tras[k + 1..].trim_start().starts_with(']') {
        return None;
    }
    if k == 0 {
        return None;
    }
    Some(tras[..k].to_string())
}

/// Returns the child directory for the module defined by `ruta`.
pub fn hijos_dir(ruta: &Path) -> PathBuf {
    let dir = ruta.parent().unwrap_or(Path::new(""));
    let base = ruta
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if base == "mod.rs" || base == "lib.rs" || base == "main.rs" {
        return dir.to_path_buf();
    }
    if base.ends_with("_lib.rs") {
        return dir.to_path_buf();
    }
    dir.join(base.trim_end_matches(".rs"))
}

/// Returns all unresolved `mod` declarations in `ruta` with exact 1-based line
/// numbers.
pub fn comprobar(ruta: &Path) -> Vec<Problema> {
    let datos = fs::read(ruta).unwrap_or_default();
    let texto = String::from_utf8_lossy(&datos).to_string();
    let codigo = lex::sin_comentarios(&texto);
    let dir_fichero = ruta.parent().unwrap_or(Path::new("")).to_path_buf();

    let mut pila: Vec<PathBuf> = vec![hijos_dir(ruta)];
    let mut bloques: Vec<(String, i64)> = Vec::new();
    let mut profundidad: i64 = 0;
    let mut pendientes: Vec<String> = Vec::new();
    let mut problemas = Vec::new();

    for (i, (raw_line, masked_line)) in texto.split('\n').zip(codigo.split('\n')).enumerate() {
        let neto =
            (masked_line.matches('{').count() as i64) - (masked_line.matches('}').count() as i64);
        let nuevo_prof = profundidad + neto;

        // Close any inline `mod` blocks whose brace depth has ended.
        while let Some(apertura) = bloques.last().map(|(_, a)| *a) {
            if nuevo_prof < apertura {
                bloques.pop();
                pila.pop();
            } else {
                break;
            }
        }

        // Check `#[path = "..."]` only when `#[path` is real code (unmasked).
        if masked_line.contains("#[path") {
            if let Some(attr) = path_attr(fuera_de_comentario(raw_line)) {
                pendientes.push(attr);
                profundidad = nuevo_prof;
                continue;
            }
        }

        if let Some((nombre, es_inline)) = mod_de_linea(masked_line) {
            if es_inline {
                pendientes.clear();
                // Only push inline block scope if it stays open past this line.
                if nuevo_prof > profundidad {
                    bloques.push((nombre.clone(), nuevo_prof));
                    let padre = pila.last().cloned().unwrap_or_default();
                    pila.push(padre.join(&nombre));
                }
                profundidad = nuevo_prof;
                continue;
            }
            let candidato = if let Some(attr) = pendientes.pop() {
                let mut c = super::python_ratchet::normaliza(&dir_fichero.join(&attr));
                let s = c.to_string_lossy().to_string();
                if !s.ends_with(".rs") {
                    c = PathBuf::from(format!("{}.rs", s));
                }
                c
            } else {
                let padre = pila.last().cloned().unwrap_or_default();
                let c1 = padre.join(format!("{}.rs", nombre));
                if c1.exists() {
                    c1
                } else {
                    padre.join(&nombre).join("mod.rs")
                }
            };
            if !candidato.exists() {
                problemas.push(Problema {
                    linea: i + 1,
                    modulo: nombre,
                    candidato,
                });
            }
            pendientes.clear();
            profundidad = nuevo_prof;
            continue;
        }

        pendientes.clear();
        profundidad = nuevo_prof;
    }

    problemas
}

// / The gate.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    if args.iter().any(|a| a == "--self-test") {
        return self_test();
    }
    let sub = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(|s| s.as_str())
        .unwrap_or("rust-core/src");
    let base = if Path::new(sub).is_absolute() {
        PathBuf::from(sub)
    } else {
        raiz.join(sub)
    };

    let mut todos: Vec<PathBuf> = Vec::new();
    caminar(&base, &mut todos);
    todos.sort();

    let mut total = 0usize;
    for ruta in &todos {
        for p in comprobar(ruta) {
            println!(
                "UNRESOLVABLE MODULE {}:{}  mod {}  -> {}",
                ruta.display(),
                p.linea,
                p.modulo,
                p.candidato.display()
            );
            total += 1;
        }
    }
    println!(
        "files analyzed: {} · unresolvable declarations: {}",
        todos.len(),
        total
    );
    if total > 0 {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

fn caminar(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        if p.is_dir() {
            caminar(&p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

// / The self-test: the gate must still have teeth.
fn self_test() -> ExitCode {
    let base = std::env::temp_dir().join(format!("md-gates-modulos-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("hijo")).unwrap();
    fs::create_dir_all(base.join("bloque").join("en_linea")).unwrap();
    fs::write(base.join("lib.rs"), "mod hijo;\n").unwrap();
    fs::write(base.join("hijo.rs"), "pub mod nieto;\n").unwrap();
    fs::write(base.join("hijo").join("nieto.rs"), "// ok\n").unwrap();
    fs::write(base.join("nieto.rs"), "// ok\n").unwrap();
    fs::write(base.join("roto.rs"), "mod fantasma;\n").unwrap();
    fs::write(base.join("con_path.rs"), "#[path = \"nieto.rs\"]\nmod otro;\n").unwrap();
    fs::write(base.join("bloque.rs"), "mod en_linea {\n    mod hijo;\n}\n").unwrap();
    fs::write(base.join("bloque").join("en_linea").join("hijo.rs"), "// ok\n").unwrap();

    // The grammar.
    assert_eq!(mod_de_linea("mod a;"), Some(("a".to_string(), false)));
    assert_eq!(mod_de_linea("    pub mod b;"), Some(("b".to_string(), false)));
    assert_eq!(mod_de_linea("pub(crate) mod c;"), Some(("c".to_string(), false)));
    assert_eq!(mod_de_linea("pub(in x) mod d {"), Some(("d".to_string(), true)));
    assert_eq!(mod_de_linea("mod e {"), Some(("e".to_string(), true)));
    assert_eq!(mod_de_linea("let x = mod f;"), None);
    assert_eq!(mod_de_linea("pubmod g;"), None);
    assert_eq!(mod_de_linea("mod h"), None);
    assert_eq!(path_attr("#[path = \"x.rs\"]"), Some("x.rs".to_string()));
    assert_eq!(path_attr("#[path=\"y.rs\"]"), Some("y.rs".to_string()));
    assert_eq!(path_attr("#[cfg(test)]"), None);

    // The resolution.
    assert!(comprobar(&base.join("lib.rs")).is_empty());
    assert!(comprobar(&base.join("hijo.rs")).is_empty());
    assert!(comprobar(&base.join("con_path.rs")).is_empty());
    assert!(comprobar(&base.join("bloque.rs")).is_empty());
    let roto = comprobar(&base.join("roto.rs"));
    assert_eq!(roto.len(), 1);
    assert_eq!(roto[0].modulo, "fantasma");
    assert_eq!(roto[0].linea, 1);

    let _ = fs::remove_dir_all(&base);
    println!("[modulos] self-test OK: the gate finds an unresolvable module and accepts the real ones");
    ExitCode::SUCCESS
}
