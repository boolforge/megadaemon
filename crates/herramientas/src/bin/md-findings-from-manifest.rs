//! md-findings-from-manifest - turns the output of the external agent
//! (the Android RE) into findings.ndjson.
//!
//! WHAT IT IS
//! ----------
//! The native replacement of tools/findings_from_manifest.py (the script is
//! preserved in artifacts/preserved/tools/findings_from_manifest.py).  It
//! reads the directory of the external agent and writes one JSON line per
//! finding, with the CLOSED schema of v1.2 (19 fields, in the canonical
//! order).
//!
//! INPUT (the directory of the agent, e.g.
//! /data/local/tmp/megadaemon/incoming/<id>/):
//!   MANIFEST.ndjson   one JSON line per artifact:
//!                     {"id","name","path","origin","type","size_bytes",
//!                      "sha256","summary","ts"}
//!   REPORT.md         the report of the agent (prose and, optionally, JSON,
//!                     tables or "key: value" blocks)
//!
//! OUTPUT (one JSON line per finding, the closed schema of v1.2, 19 fields):
//!   {"ts","package","version","detector","class","method","signal",
//!    "java_class","java_method","original","decoded","kind","severity",
//!    "confidence","bypassable","offset","evidence_file","evidence_offset",
//!    "notes"}   # 19 fields, canonical order
//!
//! THE RULES (the ones of the coordination bus)
//!   * detector = the CLASS of the detection.  signal = the RAW value that
//!     was observed.  class = the TYPE of the evidence.  method = HOW it
//!     was obtained.
//!   * Closed enums: what is not known is "unknown".  A value is NEVER
//!     invented: the fields that the report does not declare get the neutral
//!     value of the schema and the reason is written in the notes.
//!   * bypassable means "we covered it" (not "it is easy").  By default it
//!     is false (no coverage is promised) and it is noted.
//!   * offset = the index in the pool of constants of the DEX (-1 when it
//!     does not apply).  evidence_offset = the byte offset INSIDE the
//!     artifact (-1 when it does not apply).
//!   * The historical collision between the schema of the DEX and the one
//!     of app_intel: the DEX used signal as the CLASS and app_intel as the
//!     VALUE.  It is solved here: when a field arrives with a value that
//!     belongs to the enum of the OTHER field and the destination is empty,
//!     the value is MOVED (and noted) instead of being duplicated.  That is
//!     the ADV-H-01 contract: the class takes the value and the signal goes
//!     back to "unknown".
//!
//! IDEMPOTENCE: the output is written from scratch and sorted with a
//! deterministic key, so running the converter again over the same directory
//! produces a byte for byte identical file.  The duplicated findings are
//! collapsed into one (and counted).
//!
//! USAGE
//! -----
//!     md-findings-from-manifest --incoming DIR [--out FILE] [--check]
//!                                  [--selftest]
//!
//!     --check   checks the idempotence: it compares the output that is on
//!               disk with the one that would be written.  It exits 0 when
//!               they are the same and 1 when they are not.  It NEVER writes.

use megadaemon_gates::json_lite::{self, Valor};
use megadaemon_herramientas::json::Json;
use megadaemon_herramientas::sha::sha256_hex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// / The closed schema of v1.2 (the canonical order).
const SCHEMA_FIELDS: [&str; 19] = [
    "ts",
    "package",
    "version",
    "detector",
    "class",
    "method",
    "signal",
    "java_class",
    "java_method",
    "original",
    "decoded",
    "kind",
    "severity",
    "confidence",
    "bypassable",
    "offset",
    "evidence_file",
    "evidence_offset",
    "notes",
];

// / The closed enums of the schema.
const DETECTORS: [&str; 12] = [
    "magisk",
    "su",
    "frida",
    "xposed",
    "safetynet",
    "playintegrity",
    "tamper",
    "emulator",
    "root_behavior",
    "obf_string",
    "crypto_api",
    "net_endpoint",
];

const CLASSES: [&str; 10] = [
    "fs_path",
    "property",
    "process",
    "maps",
    "ptrace",
    "keystore",
    "signature",
    "network",
    "behavior",
    "pool_string",
];

const METHODS: [&str; 10] = [
    "stat",
    "readlink",
    "grep_props",
    "proc_read",
    "package_manager",
    "signature_check",
    "runtime_probe",
    "dex_pool_scan",
    "manifest_parse",
    "static_scan",
];

const SEVERITIES: [&str; 4] = ["info", "low", "medium", "high"];

// / The accepted synonyms and their canonical value of the enum.
const DETECTOR_ALIASES: &[(&str, &str)] = &[
    ("magisk", "magisk"),
    ("magisk_", "magisk"),
    ("magisk-hide", "magisk"),
    ("su", "su"),
    ("superuser", "su"),
    ("supersu", "su"),
    ("root", "su"),
    ("rootcheck", "su"),
    ("frida", "frida"),
    ("xposed", "xposed"),
    ("lsposed", "xposed"),
    ("edxposed", "xposed"),
    ("safetynet", "safetynet"),
    ("safety_net", "safetynet"),
    ("attestation", "playintegrity"),
    ("playintegrity", "playintegrity"),
    ("play_integrity", "playintegrity"),
    ("play integrity", "playintegrity"),
    ("tamper", "tamper"),
    ("tampering", "tamper"),
    ("emulator", "emulator"),
    ("root_behavior", "root_behavior"),
    ("root-behavior", "root_behavior"),
    ("rootbehavior", "root_behavior"),
    ("obf_string", "obf_string"),
    ("obfuscated_string", "obf_string"),
    ("obfuscation", "obf_string"),
    ("crypto_api", "crypto_api"),
    ("crypto", "crypto_api"),
    ("net_endpoint", "net_endpoint"),
    ("netendpoint", "net_endpoint"),
    ("network_endpoint", "net_endpoint"),
];

const CLASS_ALIASES: &[(&str, &str)] = &[
    ("fs_path", "fs_path"),
    ("fspath", "fs_path"),
    ("path", "fs_path"),
    ("file", "fs_path"),
    ("fs", "fs_path"),
    ("property", "property"),
    ("prop", "property"),
    ("props", "property"),
    ("process", "process"),
    ("proc", "process"),
    ("maps", "maps"),
    ("proc_maps", "maps"),
    ("ptrace", "ptrace"),
    ("keystore", "keystore"),
    ("signature", "signature"),
    ("network", "network"),
    ("net", "network"),
    ("behavior", "behavior"),
    ("pool_string", "pool_string"),
    ("string_pool", "pool_string"),
    ("pool", "pool_string"),
    ("strings", "pool_string"),
    ("pool_strings", "pool_string"),
    ("fs_paths", "fs_path"),
];

const METHOD_ALIASES: &[(&str, &str)] = &[
    ("stat", "stat"),
    ("readlink", "readlink"),
    ("grep_props", "grep_props"),
    ("getprop", "grep_props"),
    ("props", "grep_props"),
    ("proc_read", "proc_read"),
    ("cat_proc", "proc_read"),
    ("package_manager", "package_manager"),
    ("pm", "package_manager"),
    ("signature_check", "signature_check"),
    ("runtime_probe", "runtime_probe"),
    ("probe", "runtime_probe"),
    ("dex_pool_scan", "dex_pool_scan"),
    ("pool_scan", "dex_pool_scan"),
    ("manifest_parse", "manifest_parse"),
    ("apk_parse", "manifest_parse"),
    ("static_scan", "static_scan"),
    ("scan", "static_scan"),
];

const SEVERITY_ALIASES: &[(&str, &str)] = &[
    ("info", "info"),
    ("informational", "info"),
    ("none", "info"),
    ("ok", "info"),
    ("low", "low"),
    ("minor", "low"),
    ("medium", "medium"),
    ("moderate", "medium"),
    ("warn", "medium"),
    ("warning", "medium"),
    ("high", "high"),
    ("error", "high"),
    ("critical", "high"),
];

// / The alias of the name of a field and the canonical field.
const FIELD_ALIASES: &[(&str, &str)] = &[
    ("ts", "ts"),
    ("timestamp", "ts"),
    ("time", "ts"),
    ("package", "package"),
    ("pkg", "package"),
    ("package_name", "package"),
    ("app", "package"),
    ("version", "version"),
    ("version_name", "version"),
    ("ver", "version"),
    ("detector", "detector"),
    ("type", "detector"),
    ("category", "detector"),
    ("check", "detector"),
    ("kind_of_check", "detector"),
    ("detection", "detector"),
    ("class", "class"),
    ("evidence_class", "class"),
    ("cls", "class"),
    ("method", "method"),
    ("how", "method"),
    ("technique", "method"),
    ("signal", "signal"),
    ("value", "signal"),
    ("raw", "signal"),
    ("raw_value", "signal"),
    ("observed", "signal"),
    ("evidence_value", "signal"),
    ("java_class", "java_class"),
    ("target_class", "java_class"),
    ("class_name", "java_class"),
    ("java_method", "java_method"),
    ("target_method", "java_method"),
    ("method_name", "java_method"),
    ("original", "original"),
    ("orig", "original"),
    ("literal", "original"),
    ("decoded", "decoded"),
    ("plain", "decoded"),
    ("kind", "kind"),
    ("subtype", "kind"),
    ("severity", "severity"),
    ("sev", "severity"),
    ("level", "severity"),
    ("confidence", "confidence"),
    ("conf", "confidence"),
    ("bypassable", "bypassable"),
    ("coverable", "bypassable"),
    ("offset", "offset"),
    ("pool_offset", "offset"),
    ("string_index", "offset"),
    ("evidence_file", "evidence_file"),
    ("file", "evidence_file"),
    ("artifact", "evidence_file"),
    ("artefacto", "evidence_file"),
    ("path", "evidence_file"),
    ("evidence", "evidence_file"),
    ("evidence_offset", "evidence_offset"),
    ("byte_offset", "evidence_offset"),
    ("notes", "notes"),
    ("note", "notes"),
    ("comment", "notes"),
];

// / The keys that point to an artifact of the manifest.
const EVIDENCE_REF_KEYS: [&str; 9] = [
    "evidence_file",
    "evidence",
    "artifact",
    "artefacto",
    "file",
    "path",
    "sha256",
    "artifact_id",
    "id",
];

// / The neutral value of the enums.
const UNKNOWN: &str = "unknown";

/// The canonical name of a key of the report.
fn norm_key(k: &str) -> String {
    k.trim().to_lowercase().replace('-', "_").replace(' ', "_")
}

/// The canonical name of a value of an enum.
fn norm_enum_value(v: &str) -> String {
    v.trim().to_lowercase().replace('-', "_").replace(' ', "_")
}

/// The text of a parsed value (None when it is null or missing).
fn valor_texto(v: Option<&Valor>) -> Option<String> {
    match v {
        None | Some(Valor::Nulo) => None,
        Some(Valor::Texto(s)) => Some(s.clone()),
        Some(Valor::Num(n)) => Some(if n.fract() == 0.0 {
            format!("{}", *n as i64)
        } else {
            format!("{n}")
        }),
        Some(Valor::Bool(b)) => Some(b.to_string()),
        Some(Valor::Lista(_)) => Some("[...]".to_string()),
        Some(Valor::Obj(_)) => Some("{...}".to_string()),
    }
}

/// The text of a value that is used as a string of the schema.
///
/// The empty string, the zero and the false are the neutral value.
fn texto_o_neutro(v: Option<&Valor>, neutro: &str) -> String {
    match v {
        None | Some(Valor::Nulo) => neutro.to_string(),
        Some(Valor::Texto(s)) => {
            if s.is_empty() {
                neutro.to_string()
            } else {
                s.clone()
            }
        }
        Some(Valor::Num(n)) => {
            if *n == 0.0 {
                neutro.to_string()
            } else {
                valor_texto(v).unwrap_or_default()
            }
        }
        Some(Valor::Bool(b)) => {
            if *b {
                "true".to_string()
            } else {
                neutro.to_string()
            }
        }
        _ => valor_texto(v).unwrap_or_else(|| neutro.to_string()),
    }
}

/// Looks up a canonical enum value in the table of synonyms.
fn alias_de<'a>(tabla: &'a [(&str, &str)], low: &str) -> Option<&'a str> {
    tabla
        .iter()
        .find(|(k, _)| *k == low)
        .map(|(_, v)| *v)
}

/// Normalizes a value to a closed enum; when it is not possible it is
/// "unknown" and the reason is noted.
fn norm_enum(
    value: Option<&Valor>,
    tabla: &[(&str, &str)],
    canonico: &[&str],
    campo: &str,
    notas: &mut Vec<String>,
) -> String {
    let Some(raw) = valor_texto(value) else {
        return UNKNOWN.to_string();
    };
    let raw = raw.trim().to_string();
    if raw.is_empty() {
        return UNKNOWN.to_string();
    }
    let low = norm_enum_value(&raw);
    if low == UNKNOWN {
        // The report already says "I do not know": it is not a fact, there
        // is no need to note it.
        return UNKNOWN.to_string();
    }
    if canonico.contains(&low.as_str()) {
        return low;
    }
    if let Some(canon) = alias_de(tabla, &low) {
        if canon != low {
            notas.push(format!("{campo}:{low}->{canon}"));
        }
        return canon.to_string();
    }
    notas.push(format!("{campo}:unknown({raw})"));
    UNKNOWN.to_string()
}

/// The severity is a closed enum WITHOUT "unknown": when it cannot be
/// determined it is "info" (the lowest one, which does not alarm) and the
/// reason is noted.
fn severity(value: Option<&Valor>, notas: &mut Vec<String>) -> String {
    let Some(raw) = valor_texto(value) else {
        notas.push("severity:not_declared->info".to_string());
        return "info".to_string();
    };
    let raw = raw.trim().to_string();
    if raw.is_empty() {
        notas.push("severity:not_declared->info".to_string());
        return "info".to_string();
    }
    let low = norm_enum_value(&raw);
    if SEVERITIES.contains(&low.as_str()) {
        return low;
    }
    if let Some(canon) = alias_de(SEVERITY_ALIASES, &low) {
        notas.push(format!("severity:{low}->{canon}"));
        return canon.to_string();
    }
    notas.push(format!("severity:unknown({raw})->info"));
    "info".to_string()
}

/// The "bypassable" flag ("we covered it", not "it is easy").
fn as_bool(value: Option<&Valor>, notas: &mut Vec<String>) -> bool {
    match value {
        Some(Valor::Bool(b)) => *b,
        None | Some(Valor::Nulo) => {
            notas.push("bypassable:not_declared".to_string());
            false
        }
        Some(Valor::Num(n)) => {
            if *n != 0.0 {
                true
            } else {
                false
            }
        }
        _ => {
            let raw = valor_texto(value).unwrap_or_default();
            let low = raw.trim().to_lowercase();
            if low == "true" || low == "yes" || low == "1" || low == "si" || low == "sí" || low == "y"
            {
                true
            } else if low == "false" || low == "no" || low == "0" || low == "n" {
                false
            } else {
                notas.push(format!("bypassable:unknown({raw})"));
                false
            }
        }
    }
}

/// A whole number of the schema.
fn as_int(
    value: Option<&Valor>,
    defecto: i64,
    notas: &mut Vec<String>,
    campo: &str,
) -> i64 {
    match value {
        None | Some(Valor::Nulo) => {
            notas.push(format!("{campo}:not_declared"));
            defecto
        }
        Some(Valor::Num(n)) => *n as i64,
        Some(Valor::Texto(s)) => {
            let t = s.trim();
            if t.is_empty() {
                notas.push(format!("{campo}:not_declared"));
                defecto
            } else {
                match t.parse::<i64>() {
                    Ok(n) => n,
                    Err(_) => match t.parse::<f64>() {
                        Ok(n) => n as i64,
                        Err(_) => {
                            notas.push(format!("{campo}:not_numeric({t})"));
                            defecto
                        }
                    },
                }
            }
        }
        Some(Valor::Bool(_)) => {
            notas.push(format!("{campo}:not_numeric"));
            defecto
        }
        _ => {
            notas.push(format!("{campo}:not_numeric"));
            defecto
        }
    }
}

/// Whether the value looks like a Java class (it has a package).
fn looks_java_class(v: &str) -> bool {
    let v = v.trim();
    if v.is_empty() {
        return false;
    }
    let partes: Vec<&str> = v.split('.').collect();
    if partes.len() < 2 {
        return false;
    }
    partes.iter().all(|p| {
        let mut cs = p.chars();
        match cs.next() {
            Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
            _ => return false,
        }
        cs.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
    })
}

/// Whether the value looks like a Java method (it has a signature).
fn looks_java_method(v: &str) -> bool {
    v.contains('(') || v.contains('.')
}

// ---------------------------------------------------------------------------
// The candidates of the report
// ---------------------------------------------------------------------------

/// The raw fields of a candidate (the canonical names of the schema).
type Campos = BTreeMap<String, Valor>;

/// Parses a JSON object.
fn parse_obj(texto: &str) -> Option<Campos> {
    match json_lite::parse(texto) {
        Ok(Valor::Obj(o)) => Some(o),
        _ => None,
    }
}

/// The JSON objects embedded in free text (the braces are balanced).
fn scan_json_objects(text: &str) -> Vec<Campos> {
    let cs: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    let n = cs.len();
    while i < n {
        if cs[i] != '{' {
            i += 1;
            continue;
        }
        let mut depth = 0usize;
        let mut j = i;
        let mut in_str = false;
        let mut esc = false;
        while j < n {
            let ch = cs[j];
            if in_str {
                if esc {
                    esc = false;
                } else if ch == '\\' {
                    esc = true;
                } else if ch == '"' {
                    in_str = false;
                }
            } else if ch == '"' {
                in_str = true;
            } else if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            j += 1;
        }
        if j < n {
            let sub: String = cs[i..=j].iter().collect();
            if let Some(o) = parse_obj(&sub) {
                out.push(o);
            }
        }
        i = j + 1;
    }
    out
}

/// The candidate of a "key: value" line.
fn kv_match(linea: &str) -> Option<(String, String)> {
    let s: Vec<char> = linea.chars().collect();
    let mut i = 0usize;
    while i < s.len() && s[i].is_whitespace() {
        i += 1;
    }
    if i < s.len() && (s[i] == '-' || s[i] == '*') {
        i += 1;
    }
    while i < s.len() && s[i].is_whitespace() {
        i += 1;
    }
    if i >= s.len() || !(s[i].is_ascii_alphabetic() || s[i] == '_') {
        return None;
    }
    let ini = i;
    i += 1;
    let mut n = 0usize;
    while i < s.len() && n < 40 && (s[i].is_ascii_alphanumeric() || s[i] == ' ' || s[i] == '_' || s[i] == '-') {
        i += 1;
        n += 1;
    }
    let key: String = s[ini..i].iter().collect();
    let mut j = i;
    while j < s.len() && s[j].is_whitespace() {
        j += 1;
    }
    if j >= s.len() || (s[j] != ':' && s[j] != '=') {
        return None;
    }
    j += 1;
    while j < s.len() && s[j].is_whitespace() {
        j += 1;
    }
    let value: String = s[j..].iter().collect();
    let value = value.trim_end().to_string();
    if value.is_empty() {
        return None;
    }
    Some((key, value))
}

/// The canonical field of an alias of the name of a field.
fn campo_canonico(nombre: &str) -> Option<&'static str> {
    let nk = norm_key(nombre);
    FIELD_ALIASES
        .iter()
        .find(|(a, _)| *a == nk)
        .map(|(_, c)| *c)
}

/// The blocks of "key: value" (one finding per block).
fn iter_kv_candidates(text: &str) -> Vec<Campos> {
    let mut out = Vec::new();
    let mut block: Campos = BTreeMap::new();
    for raw in text.lines() {
        let linea = raw.trim_end();
        if linea.trim().is_empty() {
            if !block.is_empty() {
                out.push(std::mem::take(&mut block));
            }
            continue;
        }
        match kv_match(linea).and_then(|(k, v)| campo_canonico(&k).map(|c| (c.to_string(), v))) {
            Some((canon, valor)) => {
                block.insert(canon, Valor::Texto(valor));
            }
            None => {
                if !block.is_empty() {
                    out.push(std::mem::take(&mut block));
                }
            }
        }
    }
    if !block.is_empty() {
        out.push(block);
    }
    out
}

/// Whether a cell of a markdown table is the separator of the header.
fn es_separador(c: &str) -> bool {
    let s = if c.is_empty() { "-" } else { c };
    let b = s.as_bytes();
    let mut i = 0usize;
    if i < b.len() && b[i] == b':' {
        i += 1;
    }
    let ini = i;
    while i < b.len() && b[i] == b'-' {
        i += 1;
    }
    if i - ini < 2 {
        return false;
    }
    if i < b.len() && b[i] == b':' {
        i += 1;
    }
    i == b.len()
}

/// The rows of the markdown tables (one finding per row).
fn iter_table_candidates(text: &str) -> Vec<Campos> {
    let mut out = Vec::new();
    let mut header: Option<Vec<String>> = None;
    for raw in text.lines() {
        let linea = raw.trim();
        if !linea.starts_with('|') {
            header = None;
            continue;
        }
        let celdas: Vec<String> = linea
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().to_string())
            .collect();
        if celdas.iter().all(|c| es_separador(c)) {
            continue;
        }
        match header.clone() {
            None => {
                if celdas.iter().any(|c| campo_canonico(c).is_some()) {
                    header = Some(celdas.iter().map(|c| norm_key(c)).collect());
                }
            }
            Some(h) => {
                if celdas.len() != h.len() {
                    continue;
                }
                let mut obj: Campos = BTreeMap::new();
                for (k, v) in h.iter().zip(celdas.iter()) {
                    if campo_canonico(k).is_some() && !v.is_empty() {
                        obj.insert(k.clone(), Valor::Texto(v.clone()));
                    }
                }
                if !obj.is_empty() {
                    out.push(obj);
                }
            }
        }
    }
    out
}

/// The candidates of the report: the JSON objects, the blocks of "key: value"
/// and the rows of the tables.
fn iter_json_candidates(text: &str) -> Vec<Campos> {
    let mut out = scan_json_objects(text);
    // The fenced blocks.
    let mut pos = 0usize;
    while let Some(rel) = text[pos..].find("```") {
        let ini = pos + rel;
        let tras = ini + 3;
        let Some(nl) = text[tras..].find('\n') else {
            break;
        };
        let tag = text[tras..tras + nl].trim().to_string();
        let body_start = tras + nl + 1;
        let Some(cierre) = text[body_start..].find("```") else {
            break;
        };
        let fin = body_start + cierre;
        if tag.is_empty() || tag == "json" || tag == "jsonc" {
            let bloque = text[body_start..fin].trim().to_string();
            match json_lite::parse(&bloque) {
                Ok(Valor::Obj(o)) => out.push(o),
                Ok(Valor::Lista(l)) => {
                    for e in l {
                        if let Valor::Obj(o) = e {
                            out.push(o);
                        }
                    }
                }
                Ok(_) => {}
                Err(_) => {
                    for linea in bloque.lines() {
                        let l = linea.trim().trim_end_matches(',').trim().to_string();
                        if l.starts_with('{') {
                            if let Some(o) = parse_obj(&l) {
                                out.push(o);
                            }
                        }
                    }
                }
            }
        }
        pos = fin + 3;
    }
    // The JSON objects in the loose lines.
    for linea in text.lines() {
        let s = linea.trim();
        if s.starts_with('{') && s.ends_with('}') {
            if let Some(o) = parse_obj(s) {
                out.push(o);
            }
        }
    }
    // The whole text as an array.
    let recortado = text.trim();
    if recortado.starts_with('[') && recortado.ends_with(']') {
        if let Ok(Valor::Lista(l)) = json_lite::parse(recortado) {
            for e in l {
                if let Valor::Obj(o) = e {
                    out.push(o);
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The manifest
// ---------------------------------------------------------------------------

/// The artifacts of the manifest and the index that resolves the references.
fn load_manifest(path: &Path) -> (Vec<Campos>, BTreeMap<String, Campos>, usize) {
    let mut artifacts = Vec::new();
    let mut broken = 0usize;
    let Ok(texto) = fs::read_to_string(path) else {
        return (artifacts, BTreeMap::new(), broken);
    };
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() {
            continue;
        }
        match json_lite::parse(l) {
            Ok(Valor::Obj(o)) => artifacts.push(o),
            _ => broken += 1,
        }
    }
    let mut index: BTreeMap<String, Campos> = BTreeMap::new();
    for art in &artifacts {
        for key in ["id", "name", "path", "sha256"] {
            if let Some(v) = art.get(key) {
                let t = valor_texto(Some(v)).unwrap_or_default();
                if !t.is_empty() {
                    index.entry(t.trim().to_lowercase()).or_insert_with(|| art.clone());
                }
            }
        }
        if let Some(v) = art.get("sha256") {
            let t = valor_texto(Some(v)).unwrap_or_default();
            if !t.is_empty() {
                let corto: String = t.trim().to_lowercase().chars().take(16).collect();
                index.entry(corto).or_insert_with(|| art.clone());
            }
        }
    }
    (artifacts, index, broken)
}

// ---------------------------------------------------------------------------
// The finding of the closed schema
// ---------------------------------------------------------------------------

/// A finding of the closed schema of v1.2.
struct Hallazgo {
    ts: i64,
    package: String,
    version: String,
    detector: String,
    class: String,
    method: String,
    signal: String,
    java_class: String,
    java_method: String,
    original: String,
    decoded: String,
    kind: String,
    severity: String,
    confidence: i64,
    bypassable: bool,
    offset: i64,
    evidence_file: String,
    evidence_offset: i64,
    notes: String,
    /// The number of duplicates that were collapsed into this finding (it is
    /// NOT part of the schema of v1.2).
    dups: usize,
}

/// A part of the key of the order of the findings.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ParteClave {
    Texto(String),
    Num(i64),
}

/// The key of the order of the findings (the one of the script).
fn clave_de(h: &Hallazgo) -> Vec<ParteClave> {
    vec![
        ParteClave::Texto(h.package.clone()),
        ParteClave::Texto(h.detector.clone()),
        ParteClave::Texto(h.class.clone()),
        ParteClave::Texto(h.method.clone()),
        ParteClave::Texto(h.signal.clone()),
        ParteClave::Texto(h.evidence_file.clone()),
        ParteClave::Num(h.evidence_offset),
        ParteClave::Texto(h.original.clone()),
        ParteClave::Texto(h.decoded.clone()),
    ]
}

/// The JSON line of a finding (the canonical order of the 19 fields).
fn linea_json(h: &Hallazgo) -> String {
    Json::Obj(vec![
        ("ts".to_string(), Json::Int(h.ts)),
        ("package".to_string(), Json::s(&h.package)),
        ("version".to_string(), Json::s(&h.version)),
        ("detector".to_string(), Json::s(&h.detector)),
        ("class".to_string(), Json::s(&h.class)),
        ("method".to_string(), Json::s(&h.method)),
        ("signal".to_string(), Json::s(&h.signal)),
        ("java_class".to_string(), Json::s(&h.java_class)),
        ("java_method".to_string(), Json::s(&h.java_method)),
        ("original".to_string(), Json::s(&h.original)),
        ("decoded".to_string(), Json::s(&h.decoded)),
        ("kind".to_string(), Json::s(&h.kind)),
        ("severity".to_string(), Json::s(&h.severity)),
        ("confidence".to_string(), Json::Int(h.confidence)),
        ("bypassable".to_string(), Json::Bool(h.bypassable)),
        ("offset".to_string(), Json::Int(h.offset)),
        ("evidence_file".to_string(), Json::s(&h.evidence_file)),
        ("evidence_offset".to_string(), Json::Int(h.evidence_offset)),
        ("notes".to_string(), Json::s(&h.notes)),
    ])
    .compacto()
}

/// Normalizes a candidate to the closed schema.  A value is never invented.
fn normalize(raw: &Campos, index: &BTreeMap<String, Campos>, notas_in: Vec<String>) -> Hallazgo {
    // The canonical fields of the candidate (the first alias wins).
    let mut src: Campos = BTreeMap::new();
    for (k, v) in raw {
        if let Some(canon) = campo_canonico(k) {
            src.entry(canon.to_string()).or_insert_with(|| v.clone());
        }
    }

    let mut detector = src.get("detector").cloned();
    let mut klass = src.get("class").cloned();
    let mut signal = src.get("signal").cloned();
    let mut java_class = src.get("java_class").cloned();
    let mut java_method = src.get("java_method").cloned();
    let mut method = src.get("method").cloned();
    let mut notas = notas_in;

    // The historical collision: a value that belongs to the enum of the
    // OTHER field is MOVED instead of being duplicated.
    if let Some(k) = klass.clone() {
        let txt = valor_texto(Some(&k)).unwrap_or_default();
        let low_k = norm_enum_value(&txt);
        let det_txt = valor_texto(detector.as_ref()).unwrap_or_default();
        let det_vacio = det_txt.is_empty() || norm_enum_value(&det_txt) == UNKNOWN;
        if DETECTOR_ALIASES.iter().any(|(a, _)| *a == low_k) && det_vacio {
            // The old format of the DEX: the class of the detection came
            // in the field class.
            notas.push(format!("class->detector:{low_k}"));
            detector = Some(k);
            klass = None;
        } else if !CLASSES.contains(&low_k.as_str())
            && looks_java_class(&txt)
            && java_class
                .as_ref()
                .map(|v| valor_texto(Some(v)).unwrap_or_default().is_empty())
                .unwrap_or(true)
        {
            // A JAVA class (not an enum of evidence): it goes to its field.
            notas.push("class->java_class".to_string());
            java_class = Some(k);
            klass = None;
        }
    }
    if let Some(s) = signal.clone() {
        let txt = valor_texto(Some(&s)).unwrap_or_default();
        let low = norm_enum_value(&txt);
        let klass_txt = valor_texto(klass.as_ref()).unwrap_or_default();
        let klass_vacio = klass_txt.is_empty() || norm_enum_value(&klass_txt) == UNKNOWN;
        if CLASS_ALIASES.iter().any(|(a, _)| *a == low) && klass_vacio {
            // ADV-H-01: the value is MOVED to the class and the signal goes
            // back to "unknown" (it is NOT duplicated).
            notas.push(format!("signal->class:{low}"));
            klass = Some(s);
            signal = None;
        }
    }
    if let Some(m) = method.clone() {
        let txt = valor_texto(Some(&m)).unwrap_or_default();
        let low_m = norm_enum_value(&txt);
        let jm_vacio = java_method
            .as_ref()
            .map(|v| valor_texto(Some(v)).unwrap_or_default().is_empty())
            .unwrap_or(true);
        if !METHODS.contains(&low_m.as_str()) && looks_java_method(&txt) && jm_vacio {
            notas.push("method->java_method".to_string());
            java_method = Some(m);
            method = None;
        }
    }

    // The evidence: it is resolved against the manifest.
    let mut evidence_file = src.get("evidence_file").cloned();
    let evidence_offset = src.get("evidence_offset").cloned();
    let mut resolved: Option<Campos> = None;
    for key in EVIDENCE_REF_KEYS {
        let Some(val) = src.get(key) else {
            continue;
        };
        let txt = valor_texto(Some(val)).unwrap_or_default();
        if txt.is_empty() {
            continue;
        }
        let key_low = txt.trim().to_lowercase();
        let mut art = index.get(&key_low).cloned();
        if art.is_none() && key_low.chars().count() >= 8 {
            let corto: String = key_low.chars().take(16).collect();
            art = index.get(&corto).cloned();
        }
        let Some(art) = art else {
            continue;
        };
        resolved = Some(art.clone());
        // The manifest wins: the evidence is anchored to the ABSOLUTE path
        // of the artifact on the device.
        let path = art.get("path").map(|v| valor_texto(Some(v)).unwrap_or_default());
        if let Some(p) = path {
            if !p.is_empty() {
                if txt.trim() != p.trim() {
                    notas.push(format!("evidence:resolved_by_{key}"));
                }
                evidence_file = Some(Valor::Texto(p.trim().to_string()));
            }
        }
        break;
    }
    let evidence_file = match evidence_file {
        None => {
            notas.push("evidence_file:not_declared".to_string());
            String::new()
        }
        Some(v) => valor_texto(Some(&v)).unwrap_or_default().trim().to_string(),
    };
    if let Some(art) = &resolved {
        if let Some(v) = art.get("sha256") {
            let t = valor_texto(Some(v)).unwrap_or_default();
            if !t.is_empty() {
                let corto: String = t.chars().take(16).collect();
                notas.push(format!("sha256:{corto}"));
            }
        }
    }

    let ts = as_int(src.get("ts"), 0, &mut notas, "ts");
    let package = texto_o_neutro(src.get("package"), UNKNOWN);
    let version = texto_o_neutro(src.get("version"), UNKNOWN);
    let detector_txt = norm_enum(
        detector.as_ref(),
        DETECTOR_ALIASES,
        &DETECTORS,
        "detector",
        &mut notas,
    );
    let class_txt = norm_enum(klass.as_ref(), &CLASS_ALIASES, &CLASSES, "class", &mut notas);
    let method_txt = norm_enum(method.as_ref(), &METHOD_ALIASES, &METHODS, "method", &mut notas);
    let signal_txt = match &signal {
        Some(v) => texto_o_neutro(Some(v), UNKNOWN),
        None => UNKNOWN.to_string(),
    };
    let java_class_txt = texto_o_neutro(java_class.as_ref(), "");
    let java_method_txt = texto_o_neutro(java_method.as_ref(), "");
    let original = texto_o_neutro(src.get("original"), "");
    let decoded = texto_o_neutro(src.get("decoded"), "");
    let kind = texto_o_neutro(src.get("kind"), "");
    let severity_txt = severity(src.get("severity"), &mut notas);
    let confidence = as_int(src.get("confidence"), -1, &mut notas, "confidence");
    let bypassable = as_bool(src.get("bypassable"), &mut notas);
    let offset = as_int(src.get("offset"), -1, &mut notas, "offset");
    let evidence_offset_val = as_int(evidence_offset.as_ref(), -1, &mut notas, "evidence_offset");

    Hallazgo {
        ts,
        package,
        version,
        detector: detector_txt,
        class: class_txt,
        method: method_txt,
        signal: signal_txt,
        java_class: java_class_txt,
        java_method: java_method_txt,
        original,
        decoded,
        kind,
        severity: severity_txt,
        confidence,
        bypassable,
        offset,
        evidence_file,
        evidence_offset: evidence_offset_val,
        notes: notas.join("; "),
        dups: 0,
    }
}

/// The summary of a conversion.
struct Resumen {
    findings: usize,
    duplicates_collapsed: usize,
    candidates: usize,
    manifest_artifacts: usize,
    manifest_broken_lines: usize,
    report_present: bool,
}

/// Converts the directory of the agent into the findings.
///
/// The content is returned (it is NOT written): the caller decides whether
/// it writes it or compares it with the file that is on disk.
fn convert(incoming: &Path) -> Result<(Vec<Hallazgo>, String, Resumen), (u16, String)> {
    let manifest_path = incoming.join("MANIFEST.ndjson");
    let report_path = incoming.join("REPORT.md");
    let (artifacts, index, broken) = load_manifest(&manifest_path);

    let mut candidates: Vec<Campos> = Vec::new();
    let report_present = report_path.is_file();
    if report_present {
        let Ok(text) = fs::read_to_string(&report_path) else {
            return Err((1, format!("cannot read {}", report_path.display())));
        };
        candidates.extend(iter_json_candidates(&text));
        candidates.extend(iter_kv_candidates(&text));
        candidates.extend(iter_table_candidates(&text));
    }
    // The manifest itself can bring findings that are already a finding.
    for art in &artifacts {
        if art.contains_key("detector") || art.contains_key("signal") || art.contains_key("class") {
            candidates.push(art.clone());
        }
    }

    let mut findings: Vec<Hallazgo> = Vec::new();
    let mut seen: BTreeMap<Vec<ParteClave>, usize> = BTreeMap::new();
    let mut dups = 0usize;
    for cand in &candidates {
        let f = normalize(cand, &index, Vec::new());
        let key = clave_de(&f);
        if let Some(pos) = seen.get(&key).copied() {
            dups += 1;
            findings[pos].dups += 1;
            let n = findings[pos].dups + 1;
            let notas = &mut findings[pos].notes;
            let limpio = notas.replace("; duplicado", "");
            *notas = format!("{limpio}; duplicado:{n}").trim_matches(|c| c == ';' || c == ' ').to_string();
            continue;
        }
        seen.insert(key, findings.len());
        findings.push(f);
    }

    findings.sort_by(|a, b| clave_de(a).cmp(&clave_de(b)));
    let mut texto = String::new();
    for f in &findings {
        texto.push_str(&linea_json(f));
        texto.push('\n');
    }
    let resumen = Resumen {
        findings: findings.len(),
        duplicates_collapsed: dups,
        candidates: candidates.len(),
        manifest_artifacts: artifacts.len(),
        manifest_broken_lines: broken,
        report_present,
    };
    Ok((findings, texto, resumen))
}

/// Writes a file with an ATOMIC write: a failure leaves the previous target
/// intact.
fn escribir_atomico(destino: &Path, contenido: &str) -> Result<(), String> {
    let padre = destino
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    fs::create_dir_all(&padre).map_err(|e| format!("cannot create {}: {e}", padre.display()))?;
    let tmp = padre.join(format!(
        ".{}.tmp-{}",
        destino
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "out".to_string()),
        std::process::id()
    ));
    fs::write(&tmp, contenido).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    if let Err(e) = fs::rename(&tmp, destino) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot rename into {}: {e}", destino.display()));
    }
    Ok(())
}


// ---------------------------------------------------------------------------
// The command line and the self-test
// ---------------------------------------------------------------------------

/// The usage of the tool.
const USO: &str = "\
usage: md-findings-from-manifest --incoming DIR [--out FILE] [--check]
                                [--selftest]";

/// The options of the tool.
struct Opciones {
    incoming: Option<PathBuf>,
    out: Option<PathBuf>,
    check: bool,
    selftest: bool,
}

/// Parses the command line.
fn parsear_opciones(args: &[String]) -> Result<Opciones, String> {
    let mut o = Opciones {
        incoming: None,
        out: None,
        check: false,
        selftest: false,
    };
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--incoming" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "the option --incoming needs a value".to_string())?;
                o.incoming = Some(PathBuf::from(v));
            }
            "--out" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "the option --out needs a value".to_string())?;
                o.out = Some(PathBuf::from(v));
            }
            "--check" => o.check = true,
            "--selftest" => o.selftest = true,
            "--help" | "-h" => {
                println!("{USO}");
                std::process::exit(0);
            }
            otro => return Err(format!("unknown option: {otro}")),
        }
        i += 1;
    }
    Ok(o)
}

/// The fixture of the self-test.
fn fixture_selftest() -> Vec<(&'static str, String)> {
    let manifiesto = vec![
        "{\"id\": \"a1\", \"name\": \"app.apk\", \"type\": \"apk\", \"path\": \"/data/local/tmp/megadaemon/incoming/re/app.apk\", \"sha256\": \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\", \"size_bytes\": 1234, \"ts\": 1753000000}",
        "{\"id\": \"a2\", \"name\": \"dump.txt\", \"type\": \"report\", \"path\": \"/data/local/tmp/megadaemon/incoming/re/dump.txt\", \"sha256\": \"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\"}",
    ]
    .join("\n");
    let informe = r####"
# Report

```json
{"package":"com.bbva.bbvacontigo","version":"5.4.1","detector":"magisk",
 "class":"fs_path","method":"stat","signal":"/sbin/.magisk",
 "severity":"high","confidence":90,"bypassable":true,"evidence":"app.apk",
 "evidence_offset":1234,"offset":-1,"original":"/sbin/.magisk","kind":"fs",
 "java_class":"de.robv.android.xposed.XposedBridge","java_method":"isActive()"}
```

| package | detector | class | signal | severity |
|---|---|---|---|---|
| com.mcdonalds.app | frida | maps | /proc/self/maps | high |

- detector: xposed
  signal: de.robv.android.xposed.installer
  package: com.bank.app
  severity: medium

Old collision of the DEX: {"class":"frida","signal":"TracerPid=1234",
 "package":"com.x.y","detector":"unknown"}

JAVA class in the field "class": {"class":"com.tencent.mm.opensdk.utils.Util",
 "method":"getSign()","package":"com.tencent.mm","detector":"unknown",
 "signal":"wx6893"}
"####;
    vec![
        ("MANIFEST.ndjson", manifiesto),
        ("REPORT.md", informe.to_string()),
    ]
}

/// The self-test: the tool with a fixture of its own.
fn selftest() -> ExitCode {
    let raiz = std::env::temp_dir().join(format!("md-findings-selftest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    if let Err(e) = fs::create_dir_all(&raiz) {
        eprintln!("[md-findings-from-manifest] SELFTEST FAILED: cannot create the sandbox: {e}");
        return ExitCode::from(1);
    }
    for (nombre, contenido) in fixture_selftest() {
        if let Err(e) = fs::write(raiz.join(nombre), contenido) {
            eprintln!("[md-findings-from-manifest] SELFTEST FAILED: cannot write {nombre}: {e}");
            return ExitCode::from(1);
        }
    }
    let salida = raiz.join("findings.ndjson");
    let (findings, primero, _resumen) = match convert(&raiz) {
        Ok(v) => v,
        Err((code, msg)) => {
            eprintln!("[md-findings-from-manifest] SELFTEST FAILED: {msg}");
            return ExitCode::from(code as u8);
        }
    };
    // The file that is written is the same as the conversion.
    if let Err(e) = escribir_atomico(&salida, &primero) {
        eprintln!("[md-findings-from-manifest] SELFTEST FAILED: cannot write the output: {e}");
        return ExitCode::from(1);
    }
    let escrito = fs::read_to_string(&salida).unwrap_or_default();
    if escrito != primero {
        eprintln!("[md-findings-from-manifest] SELFTEST FAILED: the file is not the conversion");
        return ExitCode::from(1);
    }
    // The idempotence: the second pass gives the same bytes.
    let (_, segundo, _) = match convert(&raiz) {
        Ok(v) => v,
        Err((code, msg)) => {
            eprintln!("[md-findings-from-manifest] SELFTEST FAILED: {msg}");
            return ExitCode::from(code as u8);
        }
    };
    if primero != segundo {
        eprintln!("[md-findings-from-manifest] SELFTEST FAILED: it is not idempotent");
        return ExitCode::from(1);
    }
    if findings.len() != 5 {
        eprintln!(
            "[md-findings-from-manifest] SELFTEST FAILED: {} findings (5 expected)",
            findings.len()
        );
        return ExitCode::from(1);
    }
    // v1.2: exactly 19 fields and in the canonical order.
    for linea in primero.lines() {
        let Some(Valor::Obj(obj)) = json_lite::parse(linea).ok() else {
            eprintln!("[md-findings-from-manifest] SELFTEST FAILED: the line is not JSON");
            return ExitCode::from(1);
        };
        if obj.len() != 19 {
            eprintln!(
                "[md-findings-from-manifest] SELFTEST FAILED: {} fields (19 expected)",
                obj.len()
            );
            return ExitCode::from(1);
        }
        for f in SCHEMA_FIELDS {
            if !obj.contains_key(f) {
                eprintln!("[md-findings-from-manifest] SELFTEST FAILED: the field {f} is missing");
                return ExitCode::from(1);
            }
        }
    }
    let by_pkg: BTreeMap<String, &Hallazgo> =
        findings.iter().map(|f| (f.package.clone(), f)).collect();
    let fallo = |msg: &str| -> ExitCode {
        eprintln!("[md-findings-from-manifest] SELFTEST FAILED: {msg}");
        ExitCode::from(1)
    };
    let Some(bbva) = by_pkg.get("com.bbva.bbvacontigo") else {
        return fallo("the finding of com.bbva.bbvacontigo is missing");
    };
    if bbva.detector != "magisk"
        || bbva.class != "fs_path"
        || bbva.signal != "/sbin/.magisk"
        || bbva.severity != "high"
        || bbva.confidence != 90
        || !bbva.bypassable
        || !bbva.evidence_file.ends_with("/app.apk")
        || bbva.evidence_offset != 1234
        || bbva.java_class != "de.robv.android.xposed.XposedBridge"
        || bbva.java_method != "isActive()"
    {
        return fallo("the finding of com.bbva.bbvacontigo is not the expected one");
    }
    let Some(mcd) = by_pkg.get("com.mcdonalds.app") else {
        return fallo("the finding of com.mcdonalds.app is missing");
    };
    if mcd.detector != "frida" || mcd.class != "maps" || mcd.evidence_offset != -1 {
        return fallo("the finding of com.mcdonalds.app is not the expected one");
    }
    // java_class/java_method absent => "" (empty), never "unknown".
    if !mcd.java_class.is_empty() || !mcd.java_method.is_empty() {
        return fallo("the finding of com.mcdonalds.app has a java class");
    }
    let Some(bank) = by_pkg.get("com.bank.app") else {
        return fallo("the finding of com.bank.app is missing");
    };
    if bank.detector != "xposed" || bank.severity != "medium" {
        return fallo("the finding of com.bank.app is not the expected one");
    }
    // The collision: the class "frida" has to go to the detector.
    let Some(col) = by_pkg.get("com.x.y") else {
        return fallo("the finding of com.x.y is missing");
    };
    if col.detector != "frida" || col.signal != "TracerPid=1234" {
        return fallo("the collision was not solved");
    }
    // A JAVA class in "class" -> java_class (and "class" stays unknown).
    let Some(tencent) = by_pkg.get("com.tencent.mm") else {
        return fallo("the finding of com.tencent.mm is missing");
    };
    if tencent.java_class != "com.tencent.mm.opensdk.utils.Util"
        || tencent.java_method != "getSign()"
        || tencent.class != UNKNOWN
    {
        return fallo("the JAVA class was not moved to its field");
    }
    // The closed enums: not one value outside of the enum.
    for f in &findings {
        if !DETECTORS.contains(&f.detector.as_str()) && f.detector != UNKNOWN {
            return fallo("the detector is outside of the enum");
        }
        if !CLASSES.contains(&f.class.as_str()) && f.class != UNKNOWN {
            return fallo("the class is outside of the enum");
        }
        if !METHODS.contains(&f.method.as_str()) && f.method != UNKNOWN {
            return fallo("the method is outside of the enum");
        }
        if !SEVERITIES.contains(&f.severity.as_str()) {
            return fallo("the severity is outside of the enum");
        }
    }
    let _ = fs::remove_dir_all(&raiz);
    println!("SELFTEST OK: {} findings, idempotent", findings.len());
    for linea in primero.lines() {
        println!("  {linea}");
    }
    ExitCode::SUCCESS
}

/// The entry point.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let o = match parsear_opciones(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("md-findings-from-manifest: {e}");
            eprintln!("{USO}");
            return ExitCode::from(2);
        }
    };
    if o.selftest {
        return selftest();
    }
    let Some(incoming) = o.incoming else {
        eprintln!("md-findings-from-manifest: --incoming is required (or use --selftest)");
        eprintln!("{USO}");
        return ExitCode::from(2);
    };
    if !incoming.is_dir() {
        eprintln!(
            "md-findings-from-manifest: the directory does not exist: {}",
            incoming.display()
        );
        return ExitCode::from(2);
    }
    let out = o
        .out
        .unwrap_or_else(|| incoming.join("findings.ndjson"));
    let (findings, contenido, resumen) = match convert(&incoming) {
        Ok(v) => v,
        Err((code, msg)) => {
            eprintln!("md-findings-from-manifest: {msg}");
            return ExitCode::from(code as u8);
        }
    };
    if o.check {
        // The check NEVER writes: it compares the file that is on disk with
        // the one that would be written.
        let actual = fs::read(&out).unwrap_or_default();
        let esperado = contenido.as_bytes();
        let ok = actual == esperado;
        let digest = sha256_hex(esperado);
        let linea = Json::Obj(vec![
            (
                "check".to_string(),
                Json::s(if ok { "ok" } else { "difiere" }),
            ),
            ("sha256_16".to_string(), Json::s(&digest[..16])),
            ("findings".to_string(), Json::Int(findings.len() as i64)),
        ]);
        println!("{}", linea.compacto());
        return if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }
    if let Err(e) = escribir_atomico(&out, &contenido) {
        eprintln!("md-findings-from-manifest: {e}");
        return ExitCode::from(1);
    }
    let linea = Json::Obj(vec![
        ("out".to_string(), Json::s(&out.to_string_lossy())),
        ("findings".to_string(), Json::Int(resumen.findings as i64)),
        (
            "duplicates_collapsed".to_string(),
            Json::Int(resumen.duplicates_collapsed as i64),
        ),
        ("candidates".to_string(), Json::Int(resumen.candidates as i64)),
        (
            "manifest_artifacts".to_string(),
            Json::Int(resumen.manifest_artifacts as i64),
        ),
        (
            "manifest_broken_lines".to_string(),
            Json::Int(resumen.manifest_broken_lines as i64),
        ),
        ("report_present".to_string(), Json::Bool(resumen.report_present)),
    ]);
    println!("{}", linea.pretty_indent(2));
    ExitCode::SUCCESS
}

