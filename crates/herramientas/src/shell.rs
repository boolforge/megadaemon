//! The WORD EXPANSION of the shell, in Rust.
//!
//! WHY
//! ---
//! A native twin of a shell script has to reproduce the behavior of the
//! shell when the script uses a variable WITHOUT quotes: the word splitting
//! and the expansion of the glob.  A script that writes `sha256sum $SRC`
//! passes to the program SEVERAL arguments when the path has a space, and
//! the files of the glob when the path has a star.  A twin that always
//! passes the variable as one argument is NOT the same program, and the
//! differential test (which compares the bytes) would catch it.
//!
//! The rules are the ones of POSIX (the default `IFS`: space, tab and
//! newline) and the sort of the shell is the byte order (the sandbox of the
//! differential test fixes `LC_ALL=C`).

use std::fs;
use std::path::Path;

/// The characters that make a word a glob.
fn tiene_glob(palabra: &str) -> bool {
    palabra.contains('*') || palabra.contains('?') || palabra.contains('[')
}

/// The expansion of an unquoted word of the shell: the word splitting and
/// the glob.
pub fn expandir(patron: &str) -> Vec<String> {
    let mut out = Vec::new();
    for palabra in patron.split([' ', '\t', '\n']) {
        if palabra.is_empty() {
            continue;
        }
        if tiene_glob(palabra) {
            let encontrados = expandir_glob(palabra);
            if encontrados.is_empty() {
                // The shell passes the pattern itself when nothing matches.
                out.push(palabra.to_string());
            } else {
                out.extend(encontrados);
            }
        } else {
            out.push(palabra.to_string());
        }
    }
    out
}

/// The files that match a glob (the absolute ones when the pattern has a
/// slash, the ones of the current directory when it does not).
fn expandir_glob(patron: &str) -> Vec<String> {
    let (directorio, nombre) = match patron.rfind('/') {
        Some(corte) => (&patron[..corte], &patron[corte + 1..]),
        None => (".", patron),
    };
    let base = if directorio.is_empty() { "/" } else { directorio };
    let Ok(entradas) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entrada in entradas.flatten() {
        let nombre_fichero = entrada.file_name().to_string_lossy().to_string();
        if nombre_fichero.starts_with('.') && !nombre.starts_with('.') {
            // The shell does not expand the hidden files with a star.
            continue;
        }
        if coincide(&nombre_fichero, nombre) {
            out.push(format!("{}/{}", base.trim_end_matches('/'), nombre_fichero));
        }
    }
    out.sort();
    out
}

/// Whether a name matches a glob (the `*`, the `?` and the `[set]`).
pub fn coincide(nombre: &str, patron: &str) -> bool {
    let n: Vec<char> = nombre.chars().collect();
    let p: Vec<char> = patron.chars().collect();
    coincide_desde(&n, 0, &p, 0)
}

/// The matcher, from the position of both.
fn coincide_desde(nombre: &[char], i: usize, patron: &[char], j: usize) -> bool {
    if j == patron.len() {
        return i == nombre.len();
    }
    match patron[j] {
        '*' => {
            // The star eats the rest of the name (and it can be empty).
            for k in i..=nombre.len() {
                if coincide_desde(nombre, k, patron, j + 1) {
                    return true;
                }
            }
            false
        }
        '?' => {
            if i < nombre.len() {
                coincide_desde(nombre, i + 1, patron, j + 1)
            } else {
                false
            }
        }
        '[' => {
            let Some(corte) = patron[j..].iter().position(|c| *c == ']') else {
                // A bracket without a close is a literal.
                return i < nombre.len() && nombre[i] == '[' && coincide_desde(nombre, i + 1, patron, j + 1);
            };
            let conjunto = &patron[j + 1..j + corte];
            if i >= nombre.len() {
                return false;
            }
            let c = nombre[i];
            let (negado, resto) = match conjunto.first() {
                Some('!') => (true, &conjunto[1..]),
                _ => (false, conjunto),
            };
            let mut dentro = false;
            let mut k = 0;
            let chars: Vec<char> = resto.to_vec();
            while k < chars.len() {
                if k + 2 < chars.len() && chars[k + 1] == '-' {
                    if c >= chars[k] && c <= chars[k + 2] {
                        dentro = true;
                    }
                    k += 3;
                } else {
                    if c == chars[k] {
                        dentro = true;
                    }
                    k += 1;
                }
            }
            if dentro != negado {
                coincide_desde(nombre, i + 1, patron, j + corte + 1)
            } else {
                false
            }
        }
        otro => {
            if i < nombre.len() && nombre[i] == otro {
                coincide_desde(nombre, i + 1, patron, j + 1)
            } else {
                false
            }
        }
    }
}

/// Whether the path is there and it is a regular file (the `[ -f ]`).
pub fn es_fichero(ruta: &str) -> bool {
    Path::new(ruta).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_glob_de_una_estrella_encuentra_los_ficheros() {
        assert!(coincide("cscfeature.xml", "*.xml"));
        assert!(!coincide("cscfeature.txt", "*.xml"));
        assert!(coincide("cscfeature.xml", "csc?eature.xml"));
        assert!(coincide("b.txt", "[ab].txt"));
        assert!(!coincide("c.txt", "[ab].txt"));
    }

    #[test]
    fn la_palabra_se_parte_como_lo_hace_el_shell() {
        let partes = expandir("uno dos");
        assert_eq!(partes, vec!["uno".to_string(), "dos".to_string()]);
    }

    #[test]
    fn un_patron_sin_ficheros_se_queda_como_esta() {
        let partes = expandir("/no/existe/*/fichero");
        assert_eq!(partes, vec!["/no/existe/*/fichero".to_string()]);
    }
}
