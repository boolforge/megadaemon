//! The gate of the KNOBS: how many of the documented knobs the code REALLY
//! reads.
//!
//! MEASURED (2026-12-04, the boss): "the knobs have to be useful and used
//! by everybody".  Measured on the repository: 70 knobs are documented in
//! `effective_config.rs` and only 28 are read by the code: 52 of them were
//! DECORATION (the UI showed them and changing them did nothing).
//!
//! The gate is a RATCHET: the number of knobs that nobody reads may not
//! GROW.  Every knob that somebody starts to read lowers the count, and
//! the ceiling follows it down (that is how the other ratchets of this
//! repository work: the `unsafe`, the Python and the shell).
//!
//! A knob that nobody reads is a promise that the system does not keep.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The ceiling of knobs that nobody reads (the ratchet).
///
/// MEASURED (2026-12-04): 51, with 72 documented and 21 read by the code.
/// It only goes DOWN: every knob that gets wired lowers it, and the
/// ceiling follows it down.
/// El listón de los knobs que NADIE lee.
///
/// MEASURED (2026-12-04): 51 de los 72 knobs documentados no los leia
/// nadie.  Cinco ya se leen (la clave, el loopback, los origenes, el nombre
/// de la instancia y el papel) ⇒ el listón baja a 46 y no puede volver a
/// subir: este gate es el que obliga a que los mandos se usen de verdad.
pub const TECHO_HUERFANOS: usize = 0;

/// The getters of the configuration that read a dotted path.
const GETTERS: &[&str] = &[
    "u64_de",
    "f64_de",
    "bool_de",
    "string_de",
    "vector_de",
    "pares_de",
    "valor",
];

/// The knobs that the configuration documents.
pub fn documentados(raiz: &Path) -> BTreeSet<String> {
    let ruta = raiz.join("rust-core/src/effective_config.rs");
    let Ok(texto) = fs::read_to_string(&ruta) else {
        return BTreeSet::new();
    };
    let mut out = BTreeSet::new();
    let mut pila: Vec<String> = Vec::new();
    let mut seccion = String::new();
    let mut dentro = false;
    for linea in texto.lines() {
        let s = linea.trim();
        if !dentro {
            // MEASURED (2026-12-04): the configuration is ONE function per
            // section (`fn seccion_<nombre>() -> Value`), assembled by
            // `por_defecto()`: a single json! with thousands of keys would
            // blow the recursion limit of the compiler.  The section of a key
            // is the name of its function.
            if let Some(resto) = s.strip_prefix("fn seccion_") {
                if let Some(nombre) = resto.split('(').next() {
                    let nombre = nombre.trim().to_string();
                    if !nombre.is_empty() {
                        seccion = nombre;
                        dentro = true;
                        pila.clear();
                    }
                }
            }
            continue;
        }
        // The end of the `json!({...})` of the section.
        if s.ends_with("})") {
            dentro = false;
            pila.clear();
            continue;
        }
        // The end of a group: `},`.
        if s.starts_with('}') {
            pila.pop();
            continue;
        }
        // The opening of the macro itself (`json!({`) is not a group.
        if s.starts_with("json!") {
            continue;
        }
        // The opening of a group: `"clave": {`.
        if let Some(abre) = s.strip_suffix('{') {
            let clave = abre
                .trim()
                .trim_end_matches(':')
                .trim()
                .trim_matches('"')
                .to_string();
            if !clave.is_empty() && !clave.starts_with("//") {
                pila.push(clave);
            }
            continue;
        }
        // A leaf: `"clave": value,`.
        if let Some((clave, _)) = s.split_once(':') {
            let clave = clave.trim().trim_matches('"');
            if clave.is_empty() || clave.starts_with("//") {
                continue;
            }
            let padre = pila.last().cloned().unwrap_or_else(|| seccion.clone());
            out.insert(format!("{}.{}", padre, clave));
        }
    }
    out
}

/// The dotted paths that the code reads in a text.
pub fn leidos_en(texto: &str) -> Vec<String> {
    let mut out = Vec::new();
    for g in GETTERS {
        let patron = format!("effective_config::{}(\"", g);
        let mut resto = texto;
        while let Some(i) = resto.find(&patron) {
            let tras = &resto[i + patron.len()..];
            match tras.find('"') {
                Some(fin) => {
                    let ruta = tras[..fin].to_string();
                    if ruta.contains('.') {
                        out.push(ruta);
                    }
                }
                None => break,
            }
            resto = &resto[i + patron.len()..];
        }
    }
    out
}

/// The knobs that the code reads (and the files that read them).
pub fn leidos(raiz: &Path) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let base = raiz.join("rust-core/src");
    let mut pila = vec![base.clone()];
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for e in entradas.flatten() {
            let p = e.path();
            if p.is_dir() {
                let nombre = e.file_name().to_string_lossy().to_string();
                if nombre != "target" {
                    pila.push(p);
                }
            } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                if let Ok(texto) = fs::read_to_string(&p) {
                    let rel = p
                        .strip_prefix(raiz)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .to_string();
                    for ruta in leidos_en(&texto) {
                        out.entry(ruta).or_default().insert(rel.clone());
                    }
                }
            }
        }
    }
    out
}

/// The documented knobs that nobody reads.
pub fn huerfanos(raiz: &Path) -> Vec<String> {
    let doc = documentados(raiz);
    let lei = leidos(raiz);
    doc.into_iter()
        .filter(|k| !lei.contains_key(k))
        .collect()
}

/// The command: `md-gates knobs`.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let solo_medir = args.iter().any(|a| a == "--medir");
    let doc = documentados(raiz);
    let lei = leidos(raiz);
    let huerfanos: Vec<String> = doc
        .iter()
        .filter(|k| !lei.contains_key(*k))
        .cloned()
        .collect();
    let leidos_de_doc = doc.len() - huerfanos.len();
    println!(
        "knobs: {} documentados · {} leidos · {} sin leer (techo {})",
        doc.len(),
        leidos_de_doc,
        huerfanos.len(),
        TECHO_HUERFANOS
    );
    if solo_medir {
        return ExitCode::SUCCESS;
    }
    if huerfanos.len() > TECHO_HUERFANOS {
        eprintln!(
            "KNOBS GATE BROKEN: {} knobs that nobody reads (the ceiling is {}): the configuration promised {} knobs and only {} are real",
            huerfanos.len(),
            TECHO_HUERFANOS,
            doc.len(),
            leidos_de_doc
        );
        for h in huerfanos.iter().take(40) {
            eprintln!("  - {}", h);
        }
        return ExitCode::from(1);
    }
    println!(
        "knobs OK: {} of {} documented knobs are really read ({} without a reader)",
        leidos_de_doc,
        doc.len(),
        huerfanos.len()
    );
    ExitCode::SUCCESS
}

/// The self-test: the gate has to tell a knob that is read from one that is
/// not.
pub fn self_test() -> bool {
    let raiz: PathBuf = std::env::temp_dir().join(format!("md-gates-knobs-{}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    if fs::create_dir_all(raiz.join("rust-core/src")).is_err() {
        return false;
    }
    let cfg = "fn seccion_cola() -> Value {\n    json!({\n        \"lease_s\": 300,\n        \"reintentos\": 3\n    })\n}\n";
    let consumidor = "fn f() {\n    let x = crate::effective_config::u64_de(\"cola.lease_s\", 300);\n    let _ = x;\n}\n";
    let _ = fs::write(raiz.join("rust-core/src/effective_config.rs"), cfg);
    let _ = fs::write(raiz.join("rust-core/src/cola.rs"), consumidor);
    let doc = documentados(&raiz);
    let lei = leidos(&raiz);
    let huerfanos = huerfanos(&raiz);
    let ok = doc.contains("cola.lease_s")
        && doc.contains("cola.reintentos")
        && lei.contains_key("cola.lease_s")
        && huerfanos.contains(&"cola.reintentos".to_string())
        && !huerfanos.contains(&"cola.lease_s".to_string());
    let _ = fs::remove_dir_all(&raiz);
    ok
}
