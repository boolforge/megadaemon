//! NETWORK: DNS and TCP without `curl`.
//!
// ! WHY
//! ---
//! MEASURED: the Android shell lacks `curl`, `wget`, and reliable `nc`.
//! Status scripts had to bundle `toybox wget` or skip checking `/health`.
//! Here the HTTP check uses POSIX sockets directly with zero external
// ! binaries.
//!
//! MEASURED: `tunnel.log` can contain `api.trycloudflare.com`, which is NOT
// ! a tunnel (it is Cloudflare's API) and is filtered out in code
//! ([`crate::salud::leer_tunel`]).
//!
//! This module is 100% SAFE: low-level socket primitives live in
//! [`crate::sys`], the crate's sole `unsafe` boundary.

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};

/// Connects via TCP to `host:port`.
///
/// `1` = connected, `0` = resolved but failed to connect, `-1` = DNS failure.
pub use crate::sys::{tcp_puerto, TCP_CONECTA, TCP_NO_RESUELVE, TCP_RESUELVE};

// / Raw HTTP GET to an IPv4 host.
///
/// Returns the HTTP status code (0 on failure) and writes the body into `out`.
///
/// NO TLS: strictly for local origin checks (`127.0.0.1`).
pub use crate::sys::http_get;

/// Extracts the host from a URL (`"https://host/path"` -> `"host"`).
pub fn url_host(url: &str) -> String {
    let p = match url.find("://") {
        Some(i) => &url[i + 3..],
        None => url,
    };
    let mut out = String::new();
    for c in p.chars() {
        if c == '/' || c == ':' || c == '?' {
            break;
        }
        out.push(c);
    }
    out
}

/// Extracts `"field":"value"` from JSON without a full parser.
///
/// Intentionally heuristic: `/health` is emitted by the daemon and is only
// / DISPLAYED here — no control decisions depend on it.
pub fn json_campo(json: &str, campo: &str) -> String {
    let patron = format!("\"{campo}\"");
    let mut p = match json.find(&patron) {
        Some(i) => i + patron.len(),
        None => return "?".to_string(),
    };
    let bytes = json.as_bytes();
    while p < bytes.len() && bytes[p] != b':' {
        p += 1;
    }
    if p >= bytes.len() {
        return "?".to_string();
    }
    p += 1;
    while p < bytes.len() && (bytes[p] == b' ' || bytes[p] == b':') {
        p += 1;
    }
    if p >= bytes.len() {
        return "?".to_string();
    }
    if bytes[p] != b'"' {
        let mut out = String::new();
        while p < bytes.len() {
            let c = bytes[p];
            if c == b',' || c == b'}' || c == b' ' {
                break;
            }
            out.push(c as char);
            p += 1;
        }
        return out;
    }
    p += 1;
    let mut out = String::new();
    while p < bytes.len() && bytes[p] != b'"' {
        out.push(bytes[p] as char);
        p += 1;
    }
    out
}
