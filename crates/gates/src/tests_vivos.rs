//! The gate of the LIVE tests: a crate whose tests are all commented
//! out is a crate that is not tested anymore, and nobody notices.
//!
//! MEASURED (2026-12-06): a copy of a crate of another lane landed on the
//! working tree with its test attributes COMMENTED OUT (~[test]): **318
//! tests in 49 files of 13 crates** were left dead, INCLUDING the
//! self-tests of this very gate.  Nothing complained: a commented attribute
//! is still valid Rust, so the crates compiled, the CI ran them... with no
//! tests at all.
//!
//! WHAT THIS GATE CHECKS
//! ---------------------
//! 1. **THE SIGNATURE**: a crate with ZERO live tests and at least one
//!    commented test.  That is exactly what a copy does.
//! 2. **THE BASELINE**: the number of live tests of a crate cannot go DOWN.
//!    The baseline lives in ~reference/tests-vivos.json~, OUTSIDE crates/,
//!    so that a copy of a crate cannot take it away.
//!
//! USAGE
//! -----
//!     md-gates tests-vivos            (the check)
//!     md-gates tests-vivos --fijar    (write the baseline of this tree)
//!
//! THE WHOLE DIFFERENCE
//! --------------------
//!     ~[test]~      <- the test RUNS
//!     # [test]~     <- the test does NOT run: the attribute is a comment
//!
//! A single space between the ~#~ and the ~[~ is the difference between a
//! crate that is tested and a crate that only LOOKS tested.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The count of the tests of a file (or of a crate).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Conteo {
    /// The tests that really run.
    pub vivos: usize,
    /// The tests that are commented out.
    pub comentados: usize,
}

/// Counts the live and the commented test attributes of a text.
///
/// The signature of the damage is a SPACE between the ~#~ and the ~[~:
/// ~#[test]~ runs, ~# [test]~ does not.
pub fn contar(texto: &str) -> Conteo {
    let mut c = Conteo::default();
    for linea in texto.lines() {
        let t = linea.trim_start();
        let Some(resto) = t.strip_prefix('#') else {
            continue;
        };
        if resto.starts_with("[test]") {
            c.vivos += 1;
        } else if resto.trim_start().starts_with("[test]") {
            // There WAS a space between the ~#~ and the ~[~: the attribute is
            // a comment and the test does NOT run.
            c.comentados += 1;
        }
    }
    c
}

/// The crates of the repo: the directories with a Cargo.toml.
pub fn crates_del_repo(raiz: &Path) -> Vec<(String, PathBuf)> {
    let mut cajas: Vec<PathBuf> = Vec::new();
    for base in ["crates", "go-retool/crates"] {
        // (a match and NOT a let-else with continue: the continue of the
        // else block takes the rest of the loop body out of the scope of
        // the bindings of the function).
        match fs::read_dir(raiz.join(base)) {
            Ok(entries) => {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.join("Cargo.toml").is_file() {
                        cajas.push(p);
                    }
                }
            }
            Err(_) => {}
        }
    }
    let solo = raiz.join("rust-core");
    if solo.join("Cargo.toml").is_file() {
        cajas.push(solo);
    }
    let mut out: Vec<(String, PathBuf)> = cajas
        .into_iter()
        .map(|d| {
            let nombre = d
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| d.to_string_lossy().to_string());
            (nombre, d)
        })
        .collect();
    out.sort();
    out
}

/// The live and the commented tests of every .rs of a tree (the ~target/~ is
/// not walked: it is a copy of the sources).
pub fn contar_arbol(dir: &Path) -> (Conteo, Vec<(String, Conteo)>) {
    let mut total = Conteo::default();
    let mut por_fichero: Vec<(String, Conteo)> = Vec::new();
    let mut pila = vec![dir.to_path_buf()];
    while let Some(d) = pila.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let nombre = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if nombre == "target" || nombre.starts_with('.') {
                    continue;
                }
                pila.push(p);
                continue;
            }
            if p.extension().and_then(|x| x.to_str()) != Some("rs") {
                continue;
            }
            let Ok(texto) = fs::read_to_string(&p) else {
                continue;
            };
            let c = contar(&texto);
            if c.vivos == 0 && c.comentados == 0 {
                continue;
            }
            total.vivos += c.vivos;
            total.comentados += c.comentados;
            por_fichero.push((p.to_string_lossy().to_string(), c));
        }
    }
    por_fichero.sort_by(|a, b| a.0.cmp(&b.0));
    (total, por_fichero)
}

/// A finding of the gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hallazgo {
    /// The crate where it was found.
    pub crate_: String,
    /// The file where it was found.
    pub ruta: String,
    /// The kind of the finding.
    pub clase: &'static str,
    /// The detail, for the human.
    pub detalle: String,
    /// Whether it blocks.
    pub grave: bool,
}

/// The path of the baseline (it lives OUTSIDE crates/).
pub fn ruta_base(raiz: &Path) -> PathBuf {
    raiz.join("reference").join("tests-vivos.json")
}

/// Reads the baseline: the live tests of every crate, by name.
pub fn leer_base(raiz: &Path) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    let Ok(texto) = fs::read_to_string(ruta_base(raiz)) else {
        return out;
    };
    let Ok(v) = crate::json_lite::parse(&texto) else {
        return out;
    };
    if let crate::json_lite::Valor::Obj(m) = v {
        for (k, val) in m {
            if let crate::json_lite::Valor::Num(n) = val {
                out.insert(k, n as usize);
            }
        }
    }
    out
}

/// The live tests of every crate of the tree (the baseline to write).
pub fn medir(raiz: &Path) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for (nombre, dir) in crates_del_repo(raiz) {
        let (total, _) = contar_arbol(&dir);
        // The baseline counts the tests the crate HAS (live + commented): a
        // commented test is a test that does NOT run, so it is still a test
        // the crate owns.  With this, a crate that loses tests is caught
        // even if the damage is not the "all commented" signature.
        out.insert(nombre, total.vivos + total.comentados);
    }
    out
}

/// Writes the baseline of the tree.
pub fn escribir_base(raiz: &Path, base: &BTreeMap<String, usize>) -> Result<(), String> {
    let ruta = ruta_base(raiz);
    if let Some(p) = ruta.parent() {
        fs::create_dir_all(p).map_err(|e| format!("mkdir {}: {e}", p.display()))?;
    }
    let mut texto = String::from("{\n");
    for (i, (nombre, n)) in base.iter().enumerate() {
        texto.push_str(&format!(
            "  \"{nombre}\": {n}{}\n",
            if i + 1 == base.len() { "" } else { "," }
        ));
    }
    texto.push_str("}\n");
    fs::write(&ruta, texto).map_err(|e| format!("write {}: {e}", ruta.display()))
}

/// The findings of the tree.
pub fn escanear(raiz: &Path, base: &BTreeMap<String, usize>) -> Vec<Hallazgo> {
    let mut out: Vec<Hallazgo> = Vec::new();
    for (nombre, dir) in crates_del_repo(raiz) {
        let (total, por_fichero) = contar_arbol(&dir);
        // 1) THE SIGNATURE: no live test and at least one commented one.
        if total.vivos == 0 && total.comentados > 0 {
            out.push(Hallazgo {
                crate_: nombre.clone(),
                ruta: dir.to_string_lossy().to_string(),
                clase: "tests-apagados",
                detalle: format!(
                    "el crate tiene {} test(s) comentado(s) y NINGUNO vivo: sus tests NO se ejecutan",
                    total.comentados
                ),
                grave: true,
            });
            for (ruta, c) in &por_fichero {
                if c.comentados > 0 {
                    out.push(Hallazgo {
                        crate_: nombre.clone(),
                        ruta: ruta.clone(),
                        clase: "tests-comentados",
                        detalle: format!("{} test(s) comentado(s) aqui", c.comentados),
                        grave: false,
                    });
                }
            }
        }
        // 2) THE BASELINE: the live tests of a crate cannot go down.
        if let Some(&prev) = base.get(&nombre) {
            if total.vivos < prev {
                out.push(Hallazgo {
                    crate_: nombre.clone(),
                    ruta: dir.to_string_lossy().to_string(),
                    clase: "tests-menos",
                    detalle: format!(
                        "el crate tiene {} test(s) vivo(s) y la linea base dice {}: han DESAPARECIDO",
                        total.vivos, prev
                    ),
                    grave: true,
                });
            }
        }
    }
    out
}

/// The self-test of the gate: it has to FIND the damage (a gate that always
/// passes is a broken gate).
pub fn self_test() -> bool {
    let dir = std::env::temp_dir().join(format!("md-selftest-testsvivos-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    // The crates live in <root>/crates/ (that is where the gate looks).
    let crates = dir.join("crates");
    let roto = crates.join("roto");
    let sano = crates.join("sano");
    let _ = fs::create_dir_all(roto.join("src"));
    let _ = fs::create_dir_all(sano.join("src"));
    let _ = fs::write(roto.join("Cargo.toml"), "[package]\nname = \"roto\"\n");
    let _ = fs::write(sano.join("Cargo.toml"), "[package]\nname = \"sano\"\n");
    // The damage: the attribute has a SPACE, so it is a comment.
    let _ = fs::write(
        roto.join("src/lib.rs"),
        "pub fn a() {}\n\n# [test]\nfn uno() {}\n\n# [test]\nfn dos() {}\n",
    );
    let _ = fs::write(
        sano.join("src/lib.rs"),
        "pub fn a() {}\n\n#[test]\nfn uno() {}\n\n#[test]\nfn dos() {}\n",
    );
    let base = BTreeMap::new();
    let hallazgos = escanear(&dir, &base);
    let apagados = hallazgos
        .iter()
        .filter(|h| h.clase == "tests-apagados" && h.crate_ == "roto")
        .count();
    let sanos = hallazgos
        .iter()
        .filter(|h| h.crate_ == "sano" && h.grave)
        .count();
    let _ = fs::remove_dir_all(&dir);
    apagados == 1 && sanos == 0
}

/// The command: ~md-gates tests-vivos~.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let fijar = args.iter().any(|a| a == "--fijar");
    let base = leer_base(raiz);
    if fijar {
        let medido = medir(raiz);
        if let Err(e) = escribir_base(raiz, &medido) {
            println!("::error::no se pudo escribir la linea base: {e}");
            return ExitCode::from(2);
        }
        println!(
            "OK: linea base escrita en {} ({} crates)",
            ruta_base(raiz).display(),
            medido.len()
        );
        return ExitCode::SUCCESS;
    }
    let hallazgos = escanear(raiz, &base);
    let graves = hallazgos.iter().filter(|h| h.grave).count();
    let total_vivos: usize = medir(raiz).values().sum();
    if hallazgos.is_empty() {
        println!("OK: todos los crates tienen sus tests vivos ({total_vivos} tests)");
        return ExitCode::SUCCESS;
    }
    println!(
        "::error::{} hallazgo(s) en los tests de los crates ({} tests vivos en total)",
        hallazgos.len(),
        total_vivos
    );
    for h in &hallazgos {
        let marca = if h.grave { "::error::" } else { "::notice::" };
        println!("{marca}{} [{}] {}", h.ruta, h.clase, h.detalle);
    }
    if base.is_empty() {
        println!(
            "::notice::no hay linea base en {}: se comprueba solo la firma del daño (md-gates tests-vivos --fijar la escribe)",
            ruta_base(raiz).display()
        );
    }
    if graves > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuenta_los_vivos_y_los_comentados() {
        let c = contar("#[test]\nfn a() {}\n\n# [test]\nfn b() {}\n");
        assert_eq!(c.vivos, 1);
        assert_eq!(c.comentados, 1);
    }

    #[test]
    fn un_comentario_normal_no_es_un_test() {
        let c = contar("// #[test]\n/// # [test]\nfn a() {}\n");
        assert_eq!(c, Conteo::default());
    }

    #[test]
    fn el_gate_encuentra_el_dano() {
        assert!(self_test());
    }
}
