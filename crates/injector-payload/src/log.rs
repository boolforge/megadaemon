// ! **NDJSON** payload writer: one line per observed event.
//!
//! Why NDJSON instead of JSON: entries are **appended** (`O_APPEND`) line by
//! line, so the daemon can read it with `tail` while the process is live, and a
// ! partial line does not invalidate earlier entries.
//!
// ! Why there are **several** candidate paths: the payload runs **inside** a
//! third-party app with that app's UID. `/data/local/tmp` carries the
//! `shell_data_file` label and `untrusted_app` **cannot write** there =>
//! `open()` fails with `EACCES`, so we fall back to the app's private directory
//! (`/data/data/<package>/files`), which is `app_data_file`. The root daemon
// ! reads both.
//!
// ! The path that actually **succeeded** is written in the first NDJSON line
//! (field `"f"`), so the operator never has to guess.

use megadaemon_redact::redactar;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;

/// NDJSON descriptor: `0` = unopened, `-1` = could not be opened, `>0` = fd.
static FD: AtomicI32 = AtomicI32::new(0);

// / Active path (recorded in each line).
static RUTA: Mutex<Option<String>> = Mutex::new(None);

// / Reference directory and file (used by the daemon).
pub const DIR_REFERENCIA: &str = "/data/local/tmp/megadaemon/state";
pub const FICHERO_REFERENCIA: &str = "/data/local/tmp/megadaemon/state/hooks.ndjson";

// / Returns the list of candidate paths in priority order.
pub fn rutas_candidatas() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // 1) Environment override (used by the daemon when desired).
    if let Ok(p) = std::env::var("MEGADAEMON_HOOKS_PATH") {
        if !p.trim().is_empty() {
            out.push(p.trim().to_string());
        }
    }
    // 2) Reference path (works if the process runs as root/shell).
    out.push(FICHERO_REFERENCIA.to_string());
    // 3) The app's private directory (the path that works inside
    // a third-party app).
    if let Some(paquete) = paquete_actual() {
        out.push(format!("/data/data/{}/files/megadaemon/hooks.ndjson", paquete));
        out.push(format!("/data/user/0/{}/files/megadaemon/hooks.ndjson", paquete));
    }
    out
}

/// Current package/process name (read from `/proc/self/cmdline`).
pub fn paquete_actual() -> Option<String> {
    let b = std::fs::read("/proc/self/cmdline").ok()?;
    let fin = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    if fin == 0 {
        return None;
    }
    let s = String::from_utf8_lossy(&b[..fin]).to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

// / Creates the NDJSON directory (`mkdir -p`, ignoring "already exists").
///
/// MEASURED (2026-12-01): the `mkdir` call lives in the BOUNDARY
/// ([`crate::sys::mkdir_p`]): no `unsafe` remains here.
fn mkdir_p(ruta: &str) -> bool {
    crate::sys::mkdir_p(ruta)
}

// / Opens the NDJSON file in append mode.
///
/// MEASURED (2026-12-01): the raw `openat` syscall lives in the BOUNDARY
/// ([`crate::sys::abrir_ndjson`]): no `unsafe` remains here.
fn abrir(ruta: &str) -> Option<i32> {
    let dir = match ruta.rfind('/') {
        Some(i) => &ruta[..i],
        None => return None,
    };
    if !mkdir_p(dir) {
        return None;
    }
    crate::sys::abrir_ndjson(ruta)
}

// / Returns the NDJSON descriptor (opens the first writable path).
fn descriptor() -> i32 {
    let actual = FD.load(Ordering::Acquire);
    if actual != 0 {
        return actual;
    }
    for ruta in rutas_candidatas() {
        if let Some(f) = abrir(&ruta) {
            match FD.compare_exchange(0, f, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    if let Ok(mut g) = RUTA.lock() {
                        *g = Some(ruta);
                    }
                    return f;
                }
                Err(v) => {
                    crate::sys::cerrar(f);
                    return v;
                }
            }
        }
    }
    FD.store(-1, Ordering::Release);
    -1
}

// / Active NDJSON path (or the reference path if not opened yet).
pub fn ruta_actual() -> String {
    if let Ok(g) = RUTA.lock() {
        if let Some(r) = g.as_ref() {
            return r.clone();
        }
    }
    FICHERO_REFERENCIA.to_string()
}

// / Escapes a string for JSON.
pub fn escapar(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

// / Timestamp in milliseconds (wall clock).
///
/// MEASURED (2026-12-01): `clock_gettime` lives in the BOUNDARY
/// ([`crate::sys::ahora_ms`]).
fn ahora_ms() -> u64 {
    crate::sys::ahora_ms()
}

// / Thread ID (to distinguish threads in the NDJSON).
///
/// MEASURED (2026-12-01): `gettid` lives in the BOUNDARY
/// ([`crate::sys::tid`]).
fn tid() -> i64 {
    crate::sys::tid()
}

// / Writes an event to the NDJSON log.
///
/// `detalle` is **redacted** using the same policy as the daemon shim
/// (`megadaemon-redact`): no credential can leak onto the bus.
pub fn evento(hook: &str, tipo: &str, detalle: Option<&str>) {
    let fd = descriptor();
    if fd <= 0 {
        return;
    }
    let det = match detalle {
        Some(d) => {
            let r = redactar(d);
            escapar(&r)
        }
        None => String::new(),
    };
    let linea = format!(
        "{{\"ts\":{},\"pid\":{},\"tid\":{},\"hook\":\"{}\",\"tipo\":\"{}\",\"detalle\":\"{}\",\"f\":\"{}\"}}\n",
        ahora_ms(),
        std::process::id(),
        tid(),
        escapar(hook),
        escapar(tipo),
        det,
        escapar(&ruta_actual()),
    );
    // A single call to `write`: with O_APPEND the entire line enters (not
    // part in two writings of another process).
    //
    // MEASURED (2026-12-01): writing lives on the BORDER
    // ([`crate::sys::escribir`]).
    crate::sys::escribir(fd, linea.as_bytes());
}

# [cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn escapa_el_json() {
        assert_eq!(escapar("a\"b"), "a\\\"b");
        assert_eq!(escapar("a\nb"), "a\\nb");
        assert_eq!(escapar("a\\b"), "a\\\\b");
    }

    #[test]
    fn las_rutas_candidatas_empiezan_por_la_de_referencia() {
        let r = rutas_candidatas();
        assert!(!r.is_empty());
        assert_eq!(r[0], FICHERO_REFERENCIA);
    }
}
