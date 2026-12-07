// ! High-level forensic core utilities.
//!
// ! WHY THIS MODULE EXISTS
//! ---------------------------
//! El binario forense se compila con `no_std` (MEASURED: 5.464 B con
//! `no_std`+`alloc` frente a 281.928 B con `std`; el gate del CI es de
//! 100 KB).  Eso deja fuera `std::fs`, `std::io` y `std::time`.
//!
//! Este módulo es la capa **100 % SEGURA** sobre [`crate::sys`]: aquí no
//! there is not a single `unsafe`.  The entire rudimentary of the libc lives in
//! `sys.rs`, which is the only place in the crate where it is allowed.
//!
//! El `trim` también vive aquí porque hay un FALLO REAL documentado en el
//! C: comparar `"up\n"` con `"up"` no casa, y sin `trim` **ninguna interfaz
// ! network counted as above**.

extern crate alloc;

use crate::sys;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

// / Removes line breaks and trailing spaces.
///
/// MEASURED (in C, 2026-11-27): `read_file` leave the `"\n"` and compare
/// `"up\n"` con `"up"` NO casa ⇒ ninguna interfaz de red contaba como
// / "above".  This function is the correction.
pub fn trim(s: &str) -> &str {
    s.trim_end_matches(|c| c == '\n' || c == '\r' || c == ' ' || c == '\t')
}

// / Reads an entire file, with a limit of bytes.
///
/// Devuelve `None` si no se puede abrir.  Si el fichero es más largo que
/// `max`, se devuelve el **principio** (no un error): es lo que hace el
/// `head -c` del shell.
pub fn leer_acotado(ruta: &str, max: usize) -> Option<String> {
    sys::leer(ruta, max)
}

// / Reads an entire file (generous limit: 1 MiB).
pub fn leer(ruta: &str) -> Option<String> {
    sys::leer(ruta, 1024 * 1024)
}

/// The **first integer** that appears in the file (`None` if there is none).
///
/// Es lo que usa el C (`first_int`): los ficheros de `/sys` traen
/// `45000\n` y hay que leer el número, no la cadena.
pub fn primer_entero(ruta: &str) -> Option<i64> {
    let b = sys::leer(ruta, 256)?;
    primer_entero_texto(&b)
}

/// The first integer of a text (the C `first_int`, separated so that
// / try it without disk).
pub fn primer_entero_texto(texto: &str) -> Option<i64> {
    let mut acc: i64 = 0;
    let mut visto = false;
    for ch in texto.chars() {
        if let Some(d) = ch.to_digit(10) {
            acc = acc.saturating_mul(10).saturating_add(d as i64);
            visto = true;
        } else if visto {
            break;
        }
    }
    if visto {
        Some(acc)
    } else {
        None
    }
}

/// Valor de una clave `"clave: valor"` de `/proc/meminfo` (en KiB).
///
/// `None` si la clave no existe.  El C comparaba con `strncmp(linea, clave)`
/// y luego `strtol(linea + kl)`: el `strtol` salta los espacios, así que
/// `"MemTotal:   1234 kB"` da 1234.
pub fn meminfo_kb(clave: &str) -> Option<i64> {
    let texto = sys::leer("/proc/meminfo", 64 * 1024)?;
    for linea in texto.lines() {
        if let Some(resto) = linea.strip_prefix(clave) {
            return primer_entero_texto(resto);
        }
    }
    None
}

// / Does the route exist?
pub fn existe(ruta: &str) -> bool {
    sys::existe(ruta)
}

// / Is this URL a valid **tunnel**?
///
/// MEASURED (2026-12-01, boss mobile): `state/tunnel.url` became valid
/// `https://api.trycloudflare.com` (la URL de la **API** de Cloudflare, NO
// / a tunnel) and the doctor thought it was GOOD.  The criterion is the same as
/// usa el daemon (`autorreparacion::url_tunel_valida`): host
/// `*.trycloudflare.com` que no sea `api.` ni `developers.`.
pub fn url_tunel_valida(url: &str) -> bool {
    let u = url.trim();
    let Some((_, resto)) = u.split_once("://") else {
        return false;
    };
    let host = resto.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.split('@').next_back().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    if !host.ends_with(".trycloudflare.com") {
        return false;
    }
    let primero = host.split('.').next().unwrap_or("");
    primero != "api" && primero != "developers"
}

/// Lo que el C guardaba en su `struct stat`.
pub use crate::sys::Stat;

/// El `stat`/`lstat` de una ruta (`None` si no existe).
pub fn stat(ruta: &str) -> Option<Stat> {
    sys::stat(ruta)
}

// / Can this directory be written to?  **Really tries it**
// / (creates a file and deletes it): this is what C does, but with a name
// / unique per PID and without following symbolic links (see
/// [`sys::es_escribible`]).
pub fn escribible(dir: &str) -> bool {
    sys::es_escribible(dir)
}

/// The names of entries in a directory (without `.` or `..`).
pub fn listar(dir: &str) -> Vec<String> {
    sys::listar(dir)
}

/// Espacio libre en MiB de un punto de montaje (`None` si no se puede).
pub fn disco_libre_mb(ruta: &str) -> Option<i64> {
    sys::disco_libre_mb(ruta)
}

/// Is the mount point read-only?  (the `ST_RDONLY` flag).
pub fn montaje_solo_lectura(ruta: &str) -> Option<bool> {
    sys::montaje_ro(ruta)
}

/// The host name (`"?"` if not possible).
pub fn hostname() -> String {
    sys::hostname()
}

/// Escribe por `stdout` (bufferizado a mano: no hay `std::io`).
pub fn escribir_stdout(texto: &str) {
    sys::escribir_stdout(texto);
}

/// Escribe por `stderr`.
pub fn escribir_stderr(texto: &str) {
    sys::escribir_stderr(texto);
}

/// Escribe una línea por `stdout`.
pub fn linea_stdout(texto: &str) {
    sys::escribir_stdout(texto);
    sys::escribir_stdout("\n");
}

/// The `argv[0]` of a process: the bytes of the `cmdline` **up to the first
/// NUL**.
///
/// POR QUÉ HASTA EL PRIMER NUL: el C leía el `cmdline` crudo y buscaba con
/// `strstr`, which in C treats the buffer as a string ⇒ **I was only looking at the
/// primer argumento**.  Replicar eso es lo fiel; mirar el `argv` entero
// / would change behavior (kill more).
pub fn cmdline_primero(pid: i32) -> Option<String> {
    let bytes = sys::leer(&format!("/proc/{pid}/cmdline"), 4096)?;
    let corte = bytes
        .as_bytes()
        .iter()
        .position(|c| *c == 0)
        .unwrap_or(bytes.len());
    Some(bytes[..corte].to_string())
}

/// Los PIDs que hay en `/proc` (los nombres que son números).
pub fn pids() -> Vec<i32> {
    let mut out: Vec<i32> = Vec::new();
    for nombre in sys::listar("/proc") {
        if let Some(pid) = nombre.parse::<i32>().ok() {
            if pid > 0 {
                out.push(pid);
            }
        }
    }
    out
}
