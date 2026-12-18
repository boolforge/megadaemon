//! The conformance of the ported bodies with the evidence of the original.
//!
//! MEASURED (2026-12-17): the port of the original is exact only if every
//! message that the machine code of the original builds is in the ported
//! body, VERBATIM.  This bank is the gate of that: it reads the evidence
//! (artifacts/re/evidence/tasks.json) and the sources of the port and
//! compares the message of every wired RPC with the message of the
//! original.
//!
//! The comparison is by SKELETON: the Go original builds its messages with
//! the verbs of `fmt.Sprintf` (`%d`, `%v`, `%s`) and Rust builds them with
//! `{}`; the shape of the message is what has to be the same, so the verbs
//! are normalized before the comparison.

use serde_json::Value;
use std::fs;
use std::path::PathBuf;

/// The root of the crate (the CI runs the tests from here).
fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every source of the port, sorted by name.
fn port_sources() -> Vec<(String, String)> {
    let dir = crate_root().join("src/antigravity_port");
    let mut out: Vec<(String, String)> = Vec::new();
    let entries = fs::read_dir(&dir).expect("the directory of the port of the original");
    for entry in entries {
        let path = entry.expect("an entry of the port").path();
        if path.extension().map(|e| e == "rs").unwrap_or(false) {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let text = fs::read_to_string(&path).expect("the source of the port");
            out.push((name, text));
        }
    }
    out.sort();
    out
}

/// The name of a method, without the underscores and in lower case: the
/// name of the original (`GetOAuthToken`) and the name of the port
/// (`get_o_auth_token`) are the same one.
fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| *c != '_')
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// The methods that the port wires: the ones that take a request.
fn wired_methods(sources: &[(String, String)]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (_, text) in sources {
        let mut rest = text.as_str();
        while let Some(pos) = rest.find("fn ") {
            rest = &rest[pos + 3..];
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            let name = &rest[..end];
            let after = &rest[end..];
            if !name.is_empty() && after.starts_with('(') && after.contains("&self") {
                if !names.iter().any(|n| n == name) {
                    names.push(name.to_string());
                }
            }
        }
    }
    names
}

/// Every string literal of a Rust source, unescaped.
fn string_literals(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let bytes: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == '"' {
            let mut value = String::new();
            i += 1;
            while i < bytes.len() {
                match bytes[i] {
                    '\\' if i + 1 < bytes.len() => {
                        let next = bytes[i + 1];
                        value.push(match next {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            other => other,
                        });
                        i += 2;
                    }
                    '"' => {
                        i += 1;
                        break;
                    }
                    other => {
                        value.push(other);
                        i += 1;
                    }
                }
            }
            out.push(value);
        } else {
            i += 1;
        }
    }
    out
}

/// The CODE of Connect at the head of a message ("unimplemented: ", ...).
///
/// MEASURED (the audit of the port, 2026-12-18): the original puts the code
/// of Connect at the head of the message that it puts on the wire
/// ("unimplemented: Cog is not supported on this platform") and the handler
/// of the original builds the message WITHOUT the code ("Cog is not
/// supported on this platform").  The comparison is by the SHAPE of the
/// message, so the code is not part of the shape.
fn strip_code(text: &str) -> String {
    const CODES: &[&str] = &[
        "invalid_argument",
        "unimplemented",
        "internal",
        "not_found",
        "already_exists",
        "failed_precondition",
        "permission_denied",
        "unavailable",
        "data_loss",
        "resource_exhausted",
        "aborted",
        "out_of_range",
        "canceled",
        "deadline_exceeded",
    ];
    for code in CODES {
        let prefix = format!("{code}: ");
        if text.starts_with(&prefix) {
            return text[prefix.len()..].to_string();
        }
    }
    text.to_string()
}

/// The shape of a message: the verbs of `fmt.Sprintf` become the `{}` of
/// Rust, so that the message of the original and the one of the port are
/// compared by their shape and not by their formatting.
fn skeleton(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '%' && i + 1 < chars.len() {
            if chars[i + 1] == '%' {
                out.push('%');
                i += 2;
                continue;
            }
            let mut j = i + 1;
            while j < chars.len() && "-+ #0".contains(chars[j]) {
                j += 1;
            }
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '*') {
                j += 1;
            }
            if j < chars.len() && chars[j] == '.' {
                j += 1;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
            }
            if j < chars.len() && chars[j].is_ascii_alphabetic() {
                out.push_str("{}");
                i = j + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The evidence of the original: one row per RPC, with the literals that
/// its machine code builds.
fn evidence_rows() -> Vec<Value> {
    let path = crate_root().join("../artifacts/re/evidence/tasks.json");
    let text = fs::read_to_string(&path).expect("the evidence of the original");
    let parsed: Value = serde_json::from_str(&text).expect("the evidence is JSON");
    parsed
        .get("rows")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default()
}

#[test]
fn every_message_of_the_original_is_in_the_ported_body() {
    let sources = port_sources();
    let wired = wired_methods(&sources);
    let skeletons: Vec<String> = sources
        .iter()
        .flat_map(|(_, text)| string_literals(text))
        .map(|lit| skeleton(&strip_code(&lit)))
        .collect();
    let mut checked = 0usize;
    let mut missing: Vec<String> = Vec::new();
    for row in evidence_rows() {
        let method = row.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let service = row.get("service").and_then(|s| s.as_str()).unwrap_or("");
        if !wired.iter().any(|w| normalize(w) == normalize(method)) {
            continue;
        }
        let literals = row
            .get("literals")
            .and_then(|l| l.as_array())
            .cloned()
            .unwrap_or_default();
        for lit in literals {
            let text = match lit.as_str() {
                Some(t) => t.to_string(),
                None => continue,
            };
            // The name of the RPC is a label of the original, not a
            // message that the port has to build.
            if text == method || text == service {
                continue;
            }
            checked += 1;
            let shape = skeleton(&text);
            if !skeletons.iter().any(|s| *s == shape) {
                missing.push(format!("{}.{}: {:?}", service, method, text));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "the ported bodies do NOT carry these messages of the original: {}",
        missing.join(" | ")
    );
    assert!(
        checked > 0,
        "the evidence of the original carries no message"
    );
}

#[test]
fn the_port_does_not_go_backwards() {
    let sources = port_sources();
    let wired = wired_methods(&sources);
    // MEASURED (2026-12-17): 12 RPC methods of the original are wired in
    // the port.  The ratchet only goes up.
    assert!(
        wired.len() >= 12,
        "the port of the original has {} wired methods: it went backwards",
        wired.len()
    );
}
