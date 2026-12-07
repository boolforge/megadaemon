//! RED: DNS y TCP sin `curl`.
//!
// ! BECAUSE
//! -------
//! MEASURED: The Android shell does NOT have `curl` or `wget` (nor reliable `nc`).
//! Los scripts de estado tenían que traer `toybox wget` o resignarse a no
//! look at `/health`.  Here the HTTP check goes with POSIX sockets: without
// ! external binary.
//!
//! MEASURED: `tunnel.log` can fetch `api.trycloudflare.com`, which is NOT
// ! a tunnel (it's the Cloudflare API).  That leaks into code.
//! ([`crate::salud::leer_tunel`]).
//!
//! Este módulo es 100 % SEGURO: la rudimentary de los sockets vive en
//! [`crate::sys`], the only `unsafe` border of the crate.

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};

/// Conecta por TCP al `host:puerto`.
///
/// `1` = conecta, `0` = resuelve pero no conecta, `-1` = no resuelve.
pub use crate::sys::{tcp_puerto, TCP_CONECTA, TCP_NO_RESUELVE, TCP_RESUELVE};

// / A raw HTTP GET to an IPv4 host.
///
/// Returns the HTTP code (0 if failed) and leaves the body at `out`.
///
/// SIN TLS: sólo para el ORIGEN local (`127.0.0.1`).
pub use crate::sys::http_get;

/// El host de una URL (`"https://host/path"` → `"host"`).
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

/// Extrae `"campo":"valor"` de un JSON sin parsearlo entero.
///
/// Heuristic on purpose: the `/health` body is produced by the daemon and
// / here it is only SHOWN, nothing is decided with it.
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
