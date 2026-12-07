// ! The gate of the KNOBS: how many of the documented knobs the code REALLY
// ! reads, whether the TYPE of the getter is the type of the value and whether
// ! the DEFAULT of the code is the default of the factory.
//!
// ! MEASURED (2026-12-04, the boss): "the knobs have to be useful and used
// ! by everybody". Measured on the repository: 70 knobs are documented in
//! `effective_config.rs` and only 28 are read by the code: 52 of them were
// ! DECORATION (the UI showed them and changing them did nothing).
//!
// ! The gate is a RATCHET: the number of knobs that nobody reads may not
// ! GROW.  Every knob that someone starts to read lowers the count, and the
// ! ceiling follows it down (that is how the other ratchets of this
//! repository work: the `unsafe`, the Python and the shell).
//!
// ! MEASURED (2026-12-04, the boss: "100 times more knobs"): a knob that is
// ! read is not enough: the getter has to match the TYPE of the value and the
// ! default of the code has to be the default of the factory (otherwise the
// ! code says one thing and the configuration another, and nobody notices
//! until the knob is missing).  Both are checked now, and `--catalogo` writes
// ! the audit of every knob.
//!
// ! A knob that nobody reads is a promise that the system does not keep.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// / The ceiling of knobs that nobody reads (the ratchet).
///
// / MEASURED (2026-12-04): 51, with 72 documented and 21 read by the code.
// / It only goes DOWN: every knob that gets wired lowers it, and the
// / ceiling follows it down.
pub const TECHO_HUERFANOS: usize = 0;

// / The ceiling of reads whose getter does not match the type of the value.
pub const TECHO_TIPOS: usize = 0;

// / The ceiling of reads whose default (a literal) is not the factory default.
pub const TECHO_DEFECTOS: usize = 0;

/// The ceiling of declared sections that are not in the registry of `knobs.rs`.
pub const TECHO_SIN_REGISTRAR: usize = 0;

// / The getters of the configuration that read a dotted path.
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
// / MEASURED (2026-12-04): the configuration is ONE function per section
/// (`fn seccion_<nombre>() -> Value`), assembled by `por_defecto()`: a single
// /json! with thousands of keys would blow the recursion limit of the
// / compiler.  The section of a key is the name of its function.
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

/// A knob declared with `seccion_knobs!`.
#[derive(Clone, Debug, Default)]
pub struct Hoja {
    // / The dotted path.
    pub ruta: String,
    // / The factory value, as it is written.
    pub valor: String,
    /// The declared type (`u64`, `f64`, `bool`, `str`, `lista`, `mapa`).
    pub tipo: String,
    // / The lowest value of the range.
    pub min: Option<f64>,
    // / The highest value of the range.
    pub max: Option<f64>,
    /// Who can write it (`usuario`, `motor`, `ambos`).
    pub autor: String,
    /// Its documentation.
    pub descripcion: String,
}

/// The knobs declared with `seccion_knobs!` (the declarative form).
///
// / MEASURED (2026-12-04): one declaration gives the section, the typed
// / accessor, the validation and the audit; the gate has to see it.
pub fn declarados(raiz: &Path) -> Vec<Hoja> {
    let ruta = raiz.join("rust-core/src/effective_config.rs");
    let Ok(texto) = fs::read_to_string(&ruta) else {
        return Vec::new();
    };
    let mut out: Vec<Hoja> = Vec::new();
    let mut seccion = String::new();
    let mut dentro = false;
    let mut docs: Vec<String> = Vec::new();
    for linea in texto.lines() {
        let s = linea.trim();
        if !dentro {
            if s.ends_with("seccion_knobs! {") {
                dentro = true;
                seccion.clear();
                docs.clear();
            }
            continue;
        }
        if seccion.is_empty() {
            // `seccion_proveedores, mod proveedores {`
            if let Some(pos) = s.find("mod ") {
                let resto = &s[pos + 4..];
                if let Some(nombre) = resto.split('{').next() {
                    seccion = nombre.trim().to_string();
                }
            }
            continue;
        }
        if s == "}" {
            dentro = false;
            continue;
        }
        if let Some(doc) = s.strip_prefix("///") {
            docs.push(doc.trim().to_string());
            continue;
        }
        if s.is_empty() || s.starts_with("//") {
            continue;
        }
        // `clave: tipo = valor[, rango a..=b][, por autor];`
        if let Some((clave, resto)) = s.split_once(':') {
            let clave = clave.trim();
            let resto = resto.trim();
            if let Some((tipo, resto2)) = resto.split_once('=') {
                let tipo = tipo.trim().to_string();
                let mut valor = resto2.trim().trim_end_matches(';').to_string();
                let mut min: Option<f64> = None;
                let mut max: Option<f64> = None;
                let mut autor = String::new();
                // Author first: comes after the rank in the statement.
                if let Some(pos) = valor.find(", por ") {
                    autor = valor[pos + 6..].trim().to_string();
                    valor = valor[..pos].trim().to_string();
                }
                if let Some(pos) = valor.find(", rango ") {
                    let rango = valor[pos + 8..].to_string();
                    valor = valor[..pos].trim().to_string();
                    let rango = rango.split(',').next().unwrap_or("").trim().to_string();
                    if let Some((a, b)) = rango.split_once("..=") {
                        min = a.trim().replace('_', "").parse::<f64>().ok();
                        max = b.trim().replace('_', "").parse::<f64>().ok();
                    }
                }
                out.push(Hoja {
                    ruta: format!("{}.{}", seccion, clave),
                    valor,
                    tipo,
                    min,
                    max,
                    autor,
                    descripcion: docs.join(" "),
                });
                docs.clear();
            }
        }
    }
    out
}

// / The knobs that the configuration documents.
pub fn documentados(raiz: &Path) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = hojas(raiz).into_iter().map(|(k, _)| k).collect();
    out.extend(declarados(raiz).into_iter().map(|h| h.ruta));
    out
}

// / The factory value of every documented knob, as it is written.
pub fn fabrica(raiz: &Path) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = hojas(raiz).into_iter().collect();
    for h in declarados(raiz) {
        out.insert(h.ruta, h.valor);
    }
    out
}

// / The type of a value as it is written in the configuration.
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

// / The type a getter expects.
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

// / Whether the default of the code (a literal) is the default of the factory.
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

// / Whether the text is a literal (a number, a boolean or a string).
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
    // The typed accessors of the declared knobs: `proveedores::timeout_s(`.
    let bytes = texto.as_bytes();
    let mut i = 0;
    while let Some(pos) = texto[i..].find("::") {
        let p = i + pos;
        let mut a = p;
        while a > 0 && (bytes[a - 1].is_ascii_alphanumeric() || bytes[a - 1] == b'_') {
            a -= 1;
        }
        let mut b = p + 2;
        while b < bytes.len() && (bytes[b].is_ascii_alphanumeric() || bytes[b] == b'_') {
            b += 1;
        }
        if a < p && b > p + 2 && b < bytes.len() && bytes[b] == b'(' {
            out.push((
                format!("{}.{}", &texto[a..p], &texto[p + 2..b]),
                "accesor".to_string(),
                String::new(),
            ));
        }
        i = p + 2;
    }
    out
}

// / The dotted paths that the code reads in a text.
pub fn leidos_en(texto: &str) -> Vec<String> {
    lecturas(texto).into_iter().map(|(ruta, _, _)| ruta).collect()
}

// / The knobs that the code reads (and the files that read them).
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

// / The knobs that the engine may write, with their safe range: the table of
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
    // The ranges of the declared knobs.
    for h in declarados(raiz) {
        if let (Some(a), Some(b)) = (h.min, h.max) {
            out.insert(h.ruta, (a as u64, b as u64));
        }
    }
    out
}

// / The constants of the code that could become knobs:
/// `(fichero, linea, nombre, tipo, valor)`.
///
// / MEASURED (2026-12-04, the boss: "a generator of candidates that walks
// / the constants of the code and proposes knobs, so adding thousands is not
// /done by hand"): a constant of a number, a boolean or a text in the code
// / that is not the default of a knob is a candidate.  The tests are skipped
// / and the ones that are already the default of a knob too.
pub fn candidatos(raiz: &Path) -> Vec<(String, usize, String, String, String)> {
    let lecturas = lecturas_de_la_raiz(raiz);
    candidatos_con(raiz, &lecturas)
}

// / The same, with the reads already computed (the gate does not scan twice).
pub fn candidatos_con(
    raiz: &Path,
    lecturas: &[(String, String, String, String)],
) -> Vec<(String, usize, String, String, String)> {
    let tipos = [
        "u8", "u16", "u32", "u64", "usize", "i32", "i64", "f32", "f64", "bool", "&str",
    ];
    // The default values ​​​​are already a knob.
    let mut ya_son: BTreeSet<String> = BTreeSet::new();
    for (_, _, d, _) in lecturas {
        if !d.is_empty() {
            ya_son.insert(d.split(" as ").next().unwrap_or("").trim().to_string());
        }
    }
    let mut out: Vec<(String, usize, String, String, String)> = Vec::new();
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
                let Ok(texto) = fs::read_to_string(&p) else {
                    continue;
                };
                let rel = p.strip_prefix(raiz).unwrap_or(&p).to_string_lossy().to_string();
                let mut en_test = false;
                for (n, linea) in texto.lines().enumerate() {
                    let s = linea.trim();
                    if s == "#[cfg(test)]" {
                        en_test = true;
                    }
                    if en_test {
                        continue;
                    }
                    let resto = s
                        .strip_prefix("const ")
                        .or_else(|| s.strip_prefix("static "))
                        .or_else(|| s.strip_prefix("pub const "))
                        .or_else(|| s.strip_prefix("pub static "));
                    let Some(resto) = resto else {
                        continue;
                    };
                    let Some((nombre, resto)) = resto.split_once(':') else {
                        continue;
                    };
                    let Some((tipo, valor)) = resto.split_once('=') else {
                        continue;
                    };
                    let nombre = nombre.trim().to_string();
                    let tipo = tipo.trim().to_string();
                    let valor = valor.trim().trim_end_matches(';').trim().to_string();
                    if !tipos.contains(&tipo.as_str()) || !es_literal(&valor) {
                        continue;
                    }
                    if ya_son.contains(&nombre) {
                        continue;
                    }
                    out.push((rel.clone(), n + 1, nombre, tipo, valor));
                }
            }
        }
    }
    out.sort();
    out
}

// / The documented knobs that nobody reads.
pub fn huerfanos(raiz: &Path) -> Vec<String> {
    let doc = documentados(raiz);
    let lei = leidos(raiz);
    doc.into_iter().filter(|k| !lei.contains_key(k)).collect()
}

// /A text for JSON.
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
    let pide_candidatos = args.iter().any(|a| a == "--candidatos");
    if pide_candidatos {
        let lista = candidatos(raiz);
        println!(
            "candidatos a knob: {} constantes del codigo que todavia no son un knob",
            lista.len()
        );
        for (f, l, n, t, v) in lista.iter().take(400) {
            println!("  {}:{}  {}: {} = {}", f, l, n, t, v);
        }
        return ExitCode::SUCCESS;
    }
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
    let declarados_lista = declarados(raiz);
    let mut declarados_por_ruta: BTreeMap<String, Hoja> = BTreeMap::new();
    for h in &declarados_lista {
        declarados_por_ruta.insert(h.ruta.clone(), h.clone());
    }
    // Every declared section has to be in the registry (`knobs::todas()`): a
    // section out of it is neither validated nor in the catalog.
    let registro = fs::read_to_string(raiz.join("rust-core/src/knobs.rs")).unwrap_or_default();
    let mut sin_registrar: Vec<String> = Vec::new();
    for h in &declarados_lista {
        let seccion = h.ruta.split('.').next().unwrap_or("").to_string();
        if !registro.contains(&format!("effective_config::{}::KNOBS", seccion))
            && !sin_registrar.contains(&seccion)
        {
            sin_registrar.push(seccion);
        }
    }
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
        let n_candidatos = candidatos_con(raiz, &lecturas).len();
        println!(
            "knobs: {} documentados ({} declarados) · {} leidos · {} sin leer (techo {}) · {} con el tipo distinto (techo {}) · {} con el default distinto (techo {}) · {} secciones sin registrar (techo {}) · {} candidatos a knob (medidor, no bloquea)",
            doc.len(),
            declarados_lista.len(),
            leidos_de_doc,
            huerfanos.len(),
            TECHO_HUERFANOS,
            tipos.len(),
            TECHO_TIPOS,
            defectos.len(),
            TECHO_DEFECTOS,
            sin_registrar.len(),
            TECHO_SIN_REGISTRAR,
            n_candidatos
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
            let decl = declarados_por_ruta.get(ruta);
            out.push_str(&format!(
                "{{\"ruta\":{},\"seccion\":{},\"clave\":{},\"tipo\":{},\"por_defecto\":{},\"declarado\":{},\"descripcion\":{},\"autor\":{},\"getters\":[{}],\"defecto_en_codigo\":[{}],\"leido_en\":[{}],\"editable_por_motor\":{},\"rango\":{}}}",
                json_texto(ruta),
                json_texto(seccion),
                json_texto(clave),
                json_texto(tipo_de_valor(valor)),
                json_texto(valor),
                decl.is_some(),
                json_texto(decl.map(|d| d.descripcion.as_str()).unwrap_or("")),
                json_texto(decl.map(|d| d.autor.as_str()).unwrap_or("")),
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
    if sin_registrar.len() > TECHO_SIN_REGISTRAR {
        eprintln!(
            "KNOBS GATE BROKEN: {} declared sections are not in the registry of knobs.rs (the ceiling is {}): they are neither validated nor in the catalog",
            sin_registrar.len(),
            TECHO_SIN_REGISTRAR
        );
        for s in sin_registrar.iter().take(20) {
            eprintln!("  - {}", s);
        }
        return ExitCode::from(1);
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

// / The self-test: the gate has to tell a knob that is read from one that is
// / not, a getter that does not match the type and a default that is not the
// /one of the factory.
pub fn self_test() -> bool {
    let raiz: PathBuf = std::env::temp_dir().join(format!("md-gates-knobs-{}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    if fs::create_dir_all(raiz.join("rust-core/src")).is_err() {
        return false;
    }
    let cfg = "fn seccion_cola() -> Value {\n    json!({\n        \"lease_s\": 300,\n        \"reintentos\": 3,\n        \"activo\": true,\n        \"sin_leer\": 7\n    })\n}\n\ncrate::seccion_knobs! {\n    seccion_proveedores, mod proveedores {\n        /// Timeout of ONE call to a provider, in seconds.\n        timeout_s: u64 = 45, rango 5..=600, por motor;\n    }\n}\n";
    let consumidor = "fn f() {\n    let x = crate::effective_config::u64_de(\"cola.lease_s\", 300);\n    let y = crate::effective_config::u64_de(\"cola.reintentos\", 9);\n    let z = crate::effective_config::string_de(\"cola.activo\", \"\");\n    let w = crate::effective_config::proveedores::timeout_s();\n    let _ = (x, y, z, w);\n}\n";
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
        && defecto_malo == 1
        // The declarative form: the knob is documented with its range, its
        // author and its description, and the typed accessor counts as a read.
        && doc.contains("proveedores.timeout_s")
        && lei.contains_key("proveedores.timeout_s")
        && {
            let d = declarados(&raiz);
            d.len() == 1
                && d[0].ruta == "proveedores.timeout_s"
                && d[0].valor == "45"
                && d[0].tipo == "u64"
                && d[0].min == Some(5.0)
                && d[0].max == Some(600.0)
                && d[0].autor == "motor"
                && d[0].descripcion.contains("Timeout")
        };
    let _ = fs::remove_dir_all(&raiz);
    ok
}
