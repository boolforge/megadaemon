//! The gate of the KNOBS: how many of the documented knobs the code REALLY
//! reads, whether the TYPE of the getter is the type of the value and whether
//! the DEFAULT of the code is the default of the factory.
//!
//! MEASURED (2026-12-04, the boss): "the knobs have to be useful and used
//! by everybody".  Measured on the repository: 70 knobs are documented in
//! `effective_config.rs` and only 28 are read by the code: 52 of them were
//! DECORATION (the UI showed them and changing them did nothing).
//!
//! The gate is a RATCHET: the number of knobs that nobody reads may not
//! GROW.  Every knob that somebody starts to read lowers the count, and the
//! ceiling follows it down (that is how the other ratchets of this
//! repository work: the `unsafe`, the Python and the shell).
//!
//! MEASURED (2026-12-04, the boss: "100 times more knobs"): a knob that is
//! read is not enough: the getter has to match the TYPE of the value and the
//! default of the code has to be the default of the factory (otherwise the
//! code says one thing and the configuration another, and nobody notices
//! until the knob is missing).  Both are checked now, and `--catalogo` writes
//! the audit of every knob.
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
pub const TECHO_HUERFANOS: usize = 0;

/// The ceiling of reads whose getter does not match the type of the value.
pub const TECHO_TIPOS: usize = 0;

/// The ceiling of reads whose default (a literal) is not the factory default.
pub const TECHO_DEFECTOS: usize = 0;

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

/// The leaves of the sections of `effective_config.rs`: `(ruta, valor)`.
///
/// MEASURED (2026-12-04): the configuration is ONE function per section
/// (`fn seccion_<nombre>() -> Value`), assembled by `por_defecto()`: a single
/// json! with thousands of keys would blow the recursion limit of the
/// compiler.  The section of a key is the name of its function.
fn hojas(raiz: &Path) -> Vec<(String, String)> {
    let ruta = raiz.join("rust-core/src/effective_config.rs");
    let Ok(texto) = fs::read_to_string(&ruta) else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = Vec::new();
    let mut pila: Vec<String> = Vec::new();
    let mut seccion = String::new();
    let mut dentro = false;
    for linea in texto.lines() {
        let s = linea.trim();
        if !dentro {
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
        // A leaf: `"clave": value,` (the comment of the end of the line is
        // not part of the value).
        if let Some((clave, valor)) = s.split_once(':') {
            let clave = clave.trim().trim_matches('"');
            if clave.is_empty() || clave.starts_with("//") {
                continue;
            }
            let valor = valor.trim().trim_end_matches(',').trim();
            let valor = match valor.find("//") {
                Some(i) => valor[..i].trim(),
                None => valor,
            };
            let padre = pila.last().cloned().unwrap_or_else(|| seccion.clone());
            out.push((format!("{}.{}", padre, clave), valor.to_string()));
        }
    }
    out
}

/// The knobs that the configuration documents.
pub fn documentados(raiz: &Path) -> BTreeSet<String> {
    hojas(raiz).into_iter().map(|(k, _)| k).collect()
}

/// The factory value of every documented knob, as it is written.
pub fn fabrica(raiz: &Path) -> BTreeMap<String, String> {
    hojas(raiz).into_iter().collect()
}

/// The type of a value as it is written in the configuration.
fn tipo_de_valor(valor: &str) -> &'static str {
    if valor == "true" || valor == "false" {
        "bool"
    } else if valor.starts_with('"') {
        "str"
    } else if valor.starts_with('[') {
        "arr"
    } else if valor.starts_with('{') {
        "obj"
    } else if valor.parse::<f64>().is_ok() {
        "num"
    } else {
        "?"
    }
}

/// The type a getter expects.
fn tipo_del_getter(getter: &str) -> &'static str {
    match getter {
        "u64_de" | "f64_de" => "num",
        "bool_de" => "bool",
        "string_de" => "str",
        "vector_de" => "arr",
        "pares_de" => "obj",
        _ => "any",
    }
}

/// Whether the default of the code (a literal) is the default of the factory.
fn default_coincide(getter: &str, defecto: &str, fabrica: &str) -> bool {
    if !es_literal(defecto) {
        // A constant or a variable: the gate cannot evaluate it.
        return true;
    }
    match (getter, tipo_de_valor(fabrica)) {
        ("bool_de", "bool") => defecto == fabrica,
        ("string_de", "str") => defecto == fabrica,
        ("u64_de", "num") => match (defecto.parse::<f64>(), fabrica.parse::<f64>()) {
            (Ok(a), Ok(b)) => (a - b).abs() < 1e-9 || (a as i64) == (b as i64),
            _ => true,
        },
        ("f64_de", "num") => match (defecto.parse::<f64>(), fabrica.parse::<f64>()) {
            (Ok(a), Ok(b)) => (a - b).abs() < 1e-9,
            _ => true,
        },
        _ => true,
    }
}

/// Whether the text is a literal (a number, a boolean or a string).
fn es_literal(texto: &str) -> bool {
    if texto == "true" || texto == "false" {
        return true;
    }
    if texto.len() >= 2 && texto.starts_with('"') && texto.ends_with('"') {
        return !texto[1..texto.len() - 1].contains('"');
    }
    texto.parse::<f64>().is_ok()
}

/// The reads of a text: `(ruta, getter, default)`.
pub fn lecturas(texto: &str) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for g in GETTERS {
        // MEASURED (2026-12-04): the gate looked for `u64_de("` and missed
        // every call that `rustfmt` breaks in two lines (the path on the next
        // one): `proveedores.timeout_s` was read by `providers.rs` and the
        // gate did not see it.  The path may come after any whitespace now.
        let patron = format!("effective_config::{}(", g);
        let mut resto = texto;
        while let Some(i) = resto.find(&patron) {
            let tras = &resto[i + patron.len()..];
            let tras = tras.trim_start();
            let Some(tras) = tras.strip_prefix('"') else {
                resto = &resto[i + patron.len()..];
                continue;
            };
            if let Some(fin) = tras.find('"') {
                let ruta = tras[..fin].to_string();
                let d = tras[fin + 1..].trim_start();
                let defecto = if let Some(d2) = d.strip_prefix(',') {
                    let d2 = d2.trim_start();
                    match d2.find(')') {
                        Some(p) => d2[..p].trim().to_string(),
                        None => String::new(),
                    }
                } else {
                    String::new()
                };
                out.push((ruta, g.to_string(), defecto));
            }
            resto = &resto[i + patron.len()..];
        }
    }
    out
}

/// The dotted paths that the code reads in a text.
pub fn leidos_en(texto: &str) -> Vec<String> {
    lecturas(texto).into_iter().map(|(ruta, _, _)| ruta).collect()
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

/// The reads of every file: `(ruta, getter, default, fichero)`.
fn lecturas_de_la_raiz(raiz: &Path) -> Vec<(String, String, String, String)> {
    let mut out: Vec<(String, String, String, String)> = Vec::new();
    let base = raiz.join("rust-core/src");
    let mut pila = vec![base.clone()];
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for e in entradas.flatten() {
            let p = e.path();
            if p.is_dir() {
                if e.file_name().to_string_lossy() != "target" {
                    pila.push(p);
                }
            } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                if let Ok(texto) = fs::read_to_string(&p) {
                    let rel = p
                        .strip_prefix(raiz)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .to_string();
                    for (ruta, g, d) in lecturas(&texto) {
                        out.push((ruta, g, d, rel.clone()));
                    }
                }
            }
        }
    }
    out
}

/// The knobs that the engine may write, with their safe range: the table of
/// `validar()` of `effective_config.rs` (`("ruta", min, max)`).
pub fn rangos(raiz: &Path) -> BTreeMap<String, (u64, u64)> {
    let ruta = raiz.join("rust-core/src/effective_config.rs");
    let Ok(texto) = fs::read_to_string(&ruta) else {
        return BTreeMap::new();
    };
    let mut out: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut resto = texto.as_str();
    while let Some(i) = resto.find("(\"") {
        let trozo = &resto[i..];
        let Some(fin) = trozo.find(')') else {
            break;
        };
        let brazo = &trozo[..fin + 1];
        let partes: Vec<&str> = brazo.split('"').collect();
        if partes.len() >= 2 && partes[1].contains('.') {
            let nums: Vec<u64> = brazo
                .split(',')
                .skip(1)
                .filter_map(|x| {
                    x.trim()
                        .trim_end_matches("u64")
                        .replace('_', "")
                        .parse::<u64>()
                        .ok()
                })
                .collect();
            if nums.len() == 2 {
                out.insert(partes[1].to_string(), (nums[0], nums[1]));
            }
        }
        resto = &trozo[fin + 1..];
    }
    out
}

/// The documented knobs that nobody reads.
pub fn huerfanos(raiz: &Path) -> Vec<String> {
    let doc = documentados(raiz);
    let lei = leidos(raiz);
    doc.into_iter().filter(|k| !lei.contains_key(k)).collect()
}

/// A text for JSON.
fn json_texto(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The command: `md-gates knobs [--medir] [--catalogo]`.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let solo_medir = args.iter().any(|a| a == "--medir");
    let catalogo = args.iter().any(|a| a == "--catalogo");
    let doc = documentados(raiz);
    let fab = fabrica(raiz);
    let lei = leidos(raiz);
    let huerfanos: Vec<String> = doc
        .iter()
        .filter(|k| !lei.contains_key(*k))
        .cloned()
        .collect();
    let leidos_de_doc = doc.len() - huerfanos.len();
    let rangos = rangos(raiz);
    let lecturas = lecturas_de_la_raiz(raiz);
    let mut tipos: Vec<(String, String, String, String)> = Vec::new();
    let mut defectos: Vec<(String, String, String, String, String)> = Vec::new();
    for (ruta, g, d, fichero) in &lecturas {
        let Some(valor) = fab.get(ruta) else {
            continue;
        };
        let t = tipo_de_valor(valor);
        if t != "?" && tipo_del_getter(g) != "any" && tipo_del_getter(g) != t {
            tipos.push((ruta.clone(), g.clone(), valor.clone(), fichero.clone()));
        }
        if !d.is_empty() && !default_coincide(g, d, valor) {
            defectos.push((ruta.clone(), g.clone(), d.clone(), valor.clone(), fichero.clone()));
        }
    }
    if !catalogo {
        println!(
            "knobs: {} documentados · {} leidos · {} sin leer (techo {}) · {} con el tipo distinto (techo {}) · {} con el default distinto (techo {})",
            doc.len(),
            leidos_de_doc,
            huerfanos.len(),
            TECHO_HUERFANOS,
            tipos.len(),
            TECHO_TIPOS,
            defectos.len(),
            TECHO_DEFECTOS
        );
    }
    if catalogo {
        let mut por_ruta: BTreeMap<String, Vec<(String, String, String)>> = BTreeMap::new();
        for (ruta, g, d, fichero) in &lecturas {
            por_ruta
                .entry(ruta.clone())
                .or_default()
                .push((g.clone(), d.clone(), fichero.clone()));
        }
        let mut out = String::from("{\"knobs\":[");
        let mut primero = true;
        for (ruta, valor) in &fab {
            if !primero {
                out.push(',');
            }
            primero = false;
            let (seccion, clave) = match ruta.split_once('.') {
                Some((s, c)) => (s, c),
                None => (ruta.as_str(), ""),
            };
            let lecturas = por_ruta.get(ruta).cloned().unwrap_or_default();
            let getters: BTreeSet<String> = lecturas.iter().map(|(g, _, _)| g.clone()).collect();
            let ficheros: BTreeSet<String> = lecturas.iter().map(|(_, _, f)| f.clone()).collect();
            let defectos: BTreeSet<String> = lecturas
                .iter()
                .map(|(_, d, _)| d.clone())
                .filter(|d| !d.is_empty())
                .collect();
            let rango = rangos.get(ruta).copied();
            out.push_str(&format!(
                "{{\"ruta\":{},\"seccion\":{},\"clave\":{},\"tipo\":{},\"por_defecto\":{},\"getters\":[{}],\"defecto_en_codigo\":[{}],\"leido_en\":[{}],\"editable_por_motor\":{},\"rango\":{}}}",
                json_texto(ruta),
                json_texto(seccion),
                json_texto(clave),
                json_texto(tipo_de_valor(valor)),
                json_texto(valor),
                getters.iter().map(|g| json_texto(g)).collect::<Vec<_>>().join(","),
                defectos.iter().map(|d| json_texto(d)).collect::<Vec<_>>().join(","),
                ficheros.iter().map(|f| json_texto(f)).collect::<Vec<_>>().join(","),
                rango.is_some(),
                match rango {
                    Some((a, b)) => format!("[{},{}]", a, b),
                    None => "null".to_string(),
                }
            ));
        }
        out.push_str("]}");
        println!("{}", out);
        return ExitCode::SUCCESS;
    }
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
    if tipos.len() > TECHO_TIPOS {
        eprintln!(
            "KNOBS GATE BROKEN: {} reads with a getter that does not match the type of the value (the ceiling is {})",
            tipos.len(),
            TECHO_TIPOS
        );
        for (ruta, g, valor, fichero) in tipos.iter().take(40) {
            eprintln!("  - {}: {} on the value {} ({})", ruta, g, valor, fichero);
        }
        return ExitCode::from(1);
    }
    if defectos.len() > TECHO_DEFECTOS {
        eprintln!(
            "KNOBS GATE BROKEN: {} reads whose default is not the factory default (the ceiling is {}): the code and the configuration say different things",
            defectos.len(),
            TECHO_DEFECTOS
        );
        for (ruta, g, d, valor, fichero) in defectos.iter().take(40) {
            eprintln!("  - {}: {} with the default {} and the factory {} ({})", ruta, g, d, valor, fichero);
        }
        return ExitCode::from(1);
    }
    println!(
        "knobs OK: {} of {} documented knobs are really read ({} without a reader), every getter matches the type and every default is the factory one",
        leidos_de_doc,
        doc.len(),
        huerfanos.len()
    );
    ExitCode::SUCCESS
}

/// The self-test: the gate has to tell a knob that is read from one that is
/// not, a getter that does not match the type and a default that is not the
/// one of the factory.
pub fn self_test() -> bool {
    let raiz: PathBuf = std::env::temp_dir().join(format!("md-gates-knobs-{}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    if fs::create_dir_all(raiz.join("rust-core/src")).is_err() {
        return false;
    }
    let cfg = "fn seccion_cola() -> Value {\n    json!({\n        \"lease_s\": 300,\n        \"reintentos\": 3,\n        \"activo\": true,\n        \"sin_leer\": 7\n    })\n}\n";
    let consumidor = "fn f() {\n    let x = crate::effective_config::u64_de(\"cola.lease_s\", 300);\n    let y = crate::effective_config::u64_de(\"cola.reintentos\", 9);\n    let z = crate::effective_config::string_de(\"cola.activo\", \"\");\n    let _ = (x, y, z);\n}\n";
    let _ = fs::write(raiz.join("rust-core/src/effective_config.rs"), cfg);
    let _ = fs::write(raiz.join("rust-core/src/cola.rs"), consumidor);
    let doc = documentados(&raiz);
    let lei = leidos(&raiz);
    let huerfanos = huerfanos(&raiz);
    let fab = fabrica(&raiz);
    let lecs = lecturas(consumidor);
    let mut tipo_malo = 0;
    let mut defecto_malo = 0;
    for (ruta, g, d) in &lecs {
        let Some(valor) = fab.get(ruta) else {
            continue;
        };
        let t = tipo_de_valor(valor);
        if t != "?" && tipo_del_getter(g) != "any" && tipo_del_getter(g) != t {
            tipo_malo += 1;
        }
        if !d.is_empty() && !default_coincide(g, d, valor) {
            defecto_malo += 1;
        }
    }
    let ok = doc.contains("cola.lease_s")
        && doc.contains("cola.reintentos")
        && doc.contains("cola.activo")
        && doc.contains("cola.sin_leer")
        && lei.contains_key("cola.lease_s")
        && huerfanos.contains(&"cola.sin_leer".to_string())
        && !huerfanos.contains(&"cola.lease_s".to_string())
        && fab.get("cola.lease_s").map(|v| v == "300").unwrap_or(false)
        && tipo_malo == 1
        && defecto_malo == 1;
    let _ = fs::remove_dir_all(&raiz);
    ok
}
