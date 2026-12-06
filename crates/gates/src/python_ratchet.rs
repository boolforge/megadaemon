// ! The Python ratchet, in Rust.
//!
// ! WHY HERE (and not in Python)
//! ----------------------------
//! MEASURED (2026-11-30): the nativization meter (`md-gates nativo`)
// ! counted **only the shell**.  The Python of the repository was 82.204
// ! lines (468 files) and **had no ceiling at all**: it could grow without
// ! anybody noticing.  This module IS that ceiling.
//!
// ! The boss asked for the gates in Rust ("Rewrite? Yes, in Rust") and the
// ! Python ratchet says the same: the Python may only shrink.  This module
//! used to be `tools/check-python.py` (149 lines).
//!
// ! WHAT IT MEASURES
//! ----------------
// ! * By **family** of Python files (the first directory): the number of
//!   lines may not GROW.  The ceilings live in `tools/python-allowlist.txt`.
// ! * The **total** of the repository: it may not grow either.
//!
//! The files it measures are the VERSIONED ones (`git ls-files '*.py'`):
// ! the gate measures the repository, not the worktree of whoever is
//! working on it.
//!
//! A gate that always passes is a broken gate: `--self-test` proves that
// ! the detector still finds a family over its ceiling and still accepts a
// ! family under it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode};

// / A family of Python files with its ceiling.
#[derive(Clone, Debug)]
pub struct Familia {
    pub nombre: String,
    pub lineas: usize,
    pub techo: Option<u64>,
}

// / The families that are NOT measured: material of THIRD PARTIES.
///
/// MEASURED (2026-12-04): `artifacts/` holds the material of the RE
// / campaign (the dossiers of other repositories and the scripts that
// /harvest them).  It is DOCUMENTATION, not product code: it never reaches
// / the phone and it is not part of the daemon.  The gate of syntax already
// / excludes it (same reason, same list) and the gate of language excludes
// / it too: leaving it out of the Python ratchet is the same criterion.
///
// / Before this exclusion, every script of a campaign wave made the gate
/// fail with "NO CEILING" (the family `artifacts` has no ceiling on
// / purpose), and the CI went red for something that is not product code.
// / The families of the PRODUCT keep their ceilings and keep shrinking.
pub const EXCLUIDOS: [&str; 1] = ["artifacts"];

// / Whether a file belongs to an excluded family.
pub fn excluido(rel: &str) -> bool {
    EXCLUIDOS.contains(&familia(rel))
}

// / The family of a file: its first directory ("(root)" at the top).
pub fn familia(rel: &str) -> &str {
    match rel.split_once('/') {
        Some((primero, _)) => primero,
        None => "(raiz)",
    }
}

// / The number of lines of a file.
///
/// The bytes are enough: a line is a '\n'.  A file that does not end in a
// /newline still has its last line counted (like Python's file iteration).
pub fn lineas(datos: &[u8]) -> usize {
    if datos.is_empty() {
        return 0;
    }
    let n = datos.iter().filter(|b| **b == b'\n').count();
    if datos[datos.len() - 1] == b'\n' {
        n
    } else {
        n + 1
    }
}

/// Reads the ceilings: `family|ceiling|reason` per line.
pub fn parse_allowlist(texto: &str) -> BTreeMap<String, u64> {
    let mut salida = BTreeMap::new();
    for linea in texto.lines() {
        if linea.trim().is_empty() || linea.trim_start().starts_with('#') {
            continue;
        }
        let partes: Vec<&str> = linea.split('|').collect();
        if partes.len() < 3 {
            continue;
        }
        let fam = partes[0].trim().to_string();
        let techo = partes[1].trim().parse::<u64>().unwrap_or(0);
        salida.insert(fam, techo);
    }
    salida
}

// / Evaluates the families against the ceilings.
/// Returns (errors, warnings).
pub fn evalua(familias: &[Familia]) -> (usize, usize) {
    let mut errores = 0;
    let mut avisos = 0;
    for f in familias {
        match f.techo {
            None => errores += 1,
            Some(t) => {
                if f.lineas as u64 > t {
                    errores += 1;
                } else if (f.lineas as u64) < t {
                    avisos += 1;
                }
            }
        }
    }
    (errores, avisos)
}

/// The versioned Python files (`git ls-files '*.py'`).
pub fn ficheros_py(raiz: &Path) -> Vec<String> {
    let salida = Command::new("git")
        .arg("-C")
        .arg(raiz)
        .args(["ls-files", "*.py"])
        .output();
    match salida {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| l.trim_end().ends_with(".py"))
            .filter(|l| !excluido(l))
            .map(|l| l.to_string())
            .collect(),
        _ => {
            // No git (or it failed): the filesystem, without .git and target.
            let mut out = Vec::new();
            caminar(raiz, raiz, &mut out);
            out.sort();
            out
        }
    }
}

fn caminar(dir: &Path, raiz: &Path, out: &mut Vec<String>) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        let nombre = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if nombre == ".git" || nombre == "target" || EXCLUIDOS.contains(&nombre.as_str()) {
                continue;
            }
            caminar(&p, raiz, out);
        } else if nombre.ends_with(".py") {
            if let Ok(rel) = p.strip_prefix(raiz) {
                let rel = rel.to_string_lossy().to_string();
                if !excluido(&rel) {
                    out.push(rel);
                }
            }
        }
    }
}

/// Normalises a path (resolves "." and ".."), like `os.path.normpath`.
pub fn normaliza(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

// / The gate.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    if args.iter().any(|a| a == "--self-test") {
        return self_test();
    }
    let medir = args.iter().any(|a| a == "--medir");

    let lista = fs::read_to_string(raiz.join("tools").join("python-allowlist.txt")).unwrap_or_default();
    let techos = parse_allowlist(&lista);
    let ficheros = ficheros_py(raiz);
    if ficheros.is_empty() {
        println!("ERROR: no Python files were found");
        return ExitCode::from(1);
    }

    let mut por_familia: Vec<(String, usize)> = Vec::new();
    let mut por_fichero: Vec<(String, usize)> = Vec::new();
    let mut total = 0usize;
    for rel in &ficheros {
        let datos = fs::read(raiz.join(rel)).unwrap_or_default();
        let n = lineas(&datos);
        total += n;
        match por_familia.iter_mut().find(|(f, _)| f == familia(rel)) {
            Some((_, c)) => *c += n,
            None => por_familia.push((familia(rel).to_string(), n)),
        }
        por_fichero.push((rel.clone(), n));
    }
    // The biggest families first (a stable sort, like the Python one).
    por_familia.sort_by(|a, b| b.1.cmp(&a.1));

    let familias: Vec<Familia> = por_familia
        .iter()
        .map(|(nombre, n)| Familia {
            nombre: nombre.clone(),
            lineas: *n,
            techo: techos.get(nombre).copied(),
        })
        .collect();
    let (errores, avisos) = evalua(&familias);

    println!("python: {} files · {} lines", ficheros.len(), total);
    for f in &familias {
        let marca = match f.techo {
            None => "  (NO CEILING: declare it in tools/python-allowlist.txt)".to_string(),
            Some(t) => {
                if f.lineas as u64 > t {
                    format!("  ERROR: over its ceiling ({})", t)
                } else if (f.lineas as u64) < t {
                    format!("  WARNING: lower the ceiling (from {} to {})", t, f.lineas)
                } else {
                    String::new()
                }
            }
        };
        println!("  {:<14} {:>7} lines{}", f.nombre, f.lineas, marca);
    }

    if medir {
        println!();
        println!("product files (tools/) with the most lines:");
        por_fichero.sort_by(|a, b| b.1.cmp(&a.1));
        for (rel, n) in &por_fichero {
            if rel.starts_with("tools/") && *n > 0 {
                println!("  {:>6}  {}", n, rel);
            }
        }
    }

    if errores > 0 {
        println!("PYTHON GATE BROKEN: {} error(s)", errores);
        return ExitCode::from(1);
    }
    if avisos > 0 {
        println!("python OK ({} warning(s))", avisos);
    } else {
        println!("python OK");
    }
    ExitCode::SUCCESS
}

// / The self-test: the gate must still have teeth.
fn self_test() -> ExitCode {
    assert_eq!(familia("tools/check-python.py"), "tools");
    assert_eq!(familia("main.py"), "(raiz)");
    assert_eq!(familia("a/b/c.py"), "a");
    // MEASURED (2026-12-04): the material of THIRD PARTIES is not product
    // code and is not measured (the same criterion as the syntax gate).
    assert!(excluido("artifacts/re/campaign/_x.py"));
    assert!(!excluido("tools/check-python.py"));
    assert!(!excluido("daad/harvest.py"));

    assert_eq!(lineas(b""), 0);
    assert_eq!(lineas(b"a"), 1);
    assert_eq!(lineas(b"a\n"), 1);
    assert_eq!(lineas(b"a\nb"), 2);
    assert_eq!(lineas(b"a\nb\n"), 2);

    let lista = parse_allowlist("# a comment\n\na|10|why\nb|20|other\nc|30|x|y\nbad\n");
    assert_eq!(lista.get("a").copied(), Some(10));
    assert_eq!(lista.get("b").copied(), Some(20));
    assert_eq!(lista.get("c").copied(), Some(30));
    assert!(!lista.contains_key("bad"));
    assert!(!lista.contains_key("# a comment"));

    let fam = vec![
        Familia { nombre: "a".into(), lineas: 11, techo: Some(10) },
        Familia { nombre: "b".into(), lineas: 9, techo: Some(10) },
        Familia { nombre: "c".into(), lineas: 5, techo: None },
    ];
    assert_eq!(evalua(&fam), (2, 1));
    let ok = vec![Familia { nombre: "a".into(), lineas: 10, techo: Some(10) }];
    assert_eq!(evalua(&ok), (0, 0));

    assert_eq!(normaliza(Path::new("a/b/../c.rs")), PathBuf::from("a/c.rs"));
    assert_eq!(normaliza(Path::new("./a/./b.rs")), PathBuf::from("a/b.rs"));

    println!("[python] self-test OK: the ratchet finds a family over its ceiling");
    ExitCode::SUCCESS
}
