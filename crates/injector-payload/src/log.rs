// ! **NDJSON** payload writer: one line per observed event.
//!
//! Por qué NDJSON y no JSON: se **añade** (`O_APPEND`) línea a línea, así que
//! el daemon puede leerlo con `tail` mientras el proceso sigue vivo, y una
// ! broken line does not invalidate the above.
//!
// ! Why are there **several** candidate routes: the payload runs **within** one
//! app de terceros, con el uid de esa app.  `/data/local/tmp` tiene etiqueta
//! `shell_data_file` y `untrusted_app` **no puede escribir** ahí ⇒ el
//! `open()` falla con `EACCES` y hay que caer al directorio privado de la app
//! (`/data/data/<paquete>/files`), que sí es `app_data_file`.  El daemon (root)
// ! read both.
//!
// ! The route that **could** be opened is written in the first line of the NDJSON
//! (campo `"f"`), así que el operador no tiene que adivinarla.

use megadaemon_redact::redactar;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;

/// Descriptor del NDJSON: `0` = sin abrir, `-1` = no se pudo abrir, `>0` = fd.
static FD: AtomicI32 = AtomicI32::new(0);

// / Path in use (to put it on each line).
static RUTA: Mutex<Option<String>> = Mutex::new(None);

// / Directory and "reference" file (those used by the daemon).
pub const DIR_REFERENCIA: &str = "/data/local/tmp/megadaemon/state";
pub const FICHERO_REFERENCIA: &str = "/data/local/tmp/megadaemon/state/hooks.ndjson";

// / Returns the list of candidate routes, in order of preference.
pub fn rutas_candidatas() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // 1) Override by environment (used by the daemon if it wants it).
    if let Ok(p) = std::env::var("MEGADAEMON_HOOKS_PATH") {
        if !p.trim().is_empty() {
            out.push(p.trim().to_string());
        }
    }
    // 2) The reference path (works if the process is root/shell).
    out.push(FICHERO_REFERENCIA.to_string());
    // 3) The private directory of the app (the one that really works inside
    // from a third-party app).
    if let Some(paquete) = paquete_actual() {
        out.push(format!("/data/data/{}/files/megadaemon/hooks.ndjson", paquete));
        out.push(format!("/data/user/0/{}/files/megadaemon/hooks.ndjson", paquete));
    }
    out
}

/// Nombre del paquete/proceso actual (lo que hay en `/proc/self/cmdline`).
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

// / Create the NDJSON directory (mkdir -p, ignoring "already exists").
///
/// MEDIDO (2026-12-01): la llamada a `mkdir` vive en la FRONTERA
/// ([`crate::sys::mkdir_p`]): aquí no queda ningún `unsafe`.
fn mkdir_p(ruta: &str) -> bool {
    crate::sys::mkdir_p(ruta)
}

// / Open the NDJSON in "add" mode.
///
/// MEDIDO (2026-12-01): el `openat` por syscall directo vive en la FRONTERA
/// ([`crate::sys::abrir_ndjson`]): aquí no queda ningún `unsafe`.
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

// / The NDJSON descriptor (opens the first working route).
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

// / Path of the NDJSON in use (or the reference one if it has not been opened yet).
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
/// MEDIDO (2026-12-01): el `clock_gettime` vive en la FRONTERA
/// ([`crate::sys::ahora_ms`]).
fn ahora_ms() -> u64 {
    crate::sys::ahora_ms()
}

// /Thread ID (to distinguish threads in the NDJSON).
///
/// MEDIDO (2026-12-01): el `gettid` vive en la FRONTERA
/// ([`crate::sys::tid`]).
fn tid() -> i64 {
    crate::sys::tid()
}

// / Write an event to the NDJSON.
///
/// El `detalle` se **redacta** con la misma política que el shim del daemon
/// (`megadaemon-redact`): una credencial no puede salir al bus.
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
    // Una sola llamada a `write`: con O_APPEND la línea entra entera (no se
    // part in two writings of another process).
    //
    // MEASURED (2026-12-01): writing lives on the BORDER
    // ([`crate::sys::escribir`]).
    crate::sys::escribir(fd, linea.as_bytes());
}

# [cfg(test)]
mod pruebas {
    use super::*;

    # [test]
    fn escapa_el_json() {
        assert_eq!(escapar("a\"b"), "a\\\"b");
        assert_eq!(escapar("a\nb"), "a\\nb");
        assert_eq!(escapar("a\\b"), "a\\\\b");
    }

    # [test]
    fn las_rutas_candidatas_empiezan_por_la_de_referencia() {
        let r = rutas_candidatas();
        assert!(!r.is_empty());
        assert_eq!(r[0], FICHERO_REFERENCIA);
    }
}
