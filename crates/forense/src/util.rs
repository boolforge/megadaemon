//! Utilidades de alto nivel del núcleo forense.
//!
//! POR QUÉ ESTE MÓDULO EXISTE
//! ---------------------------
//! El binario forense se compila con `no_std` (MEASURED: 5.464 B con
//! `no_std`+`alloc` frente a 281.928 B con `std`; el gate del CI es de
//! 100 KB).  Eso deja fuera `std::fs`, `std::io` y `std::time`.
//!
//! Este módulo es la capa **100 % SEGURA** sobre [`crate::sys`]: aquí no
//! hay ni un solo `unsafe`.  Toda la rudimentary de la libc vive en
//! `sys.rs`, que es el único sitio del crate donde se permite.
//!
//! El `trim` también vive aquí porque hay un FALLO REAL documentado en el
//! C: comparar `"up\n"` con `"up"` no casa, y sin `trim` **ninguna interfaz
//! de red contaba como arriba**.

extern crate alloc;

use crate::sys;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Quita el salto de línea y los espacios del final.
///
/// MEASURED (en el C, 2026-11-27): `read_file` deja el `"\n"` y comparar
/// `"up\n"` con `"up"` NO casa ⇒ ninguna interfaz de red contaba como
/// "arriba".  Esta función es la corrección.
pub fn trim(s: &str) -> &str {
    s.trim_end_matches(|c| c == '\n' || c == '\r' || c == ' ' || c == '\t')
}

/// Lee un fichero entero, con un tope de bytes.
///
/// Devuelve `None` si no se puede abrir.  Si el fichero es más largo que
/// `max`, se devuelve el **principio** (no un error): es lo que hace el
/// `head -c` del shell.
pub fn leer_acotado(ruta: &str, max: usize) -> Option<String> {
    sys::leer(ruta, max)
}

/// Lee un fichero entero (tope generoso: 1 MiB).
pub fn leer(ruta: &str) -> Option<String> {
    sys::leer(ruta, 1024 * 1024)
}

/// El **primer entero** que aparece en el fichero (`None` si no hay).
///
/// Es lo que usa el C (`first_int`): los ficheros de `/sys` traen
/// `45000\n` y hay que leer el número, no la cadena.
pub fn primer_entero(ruta: &str) -> Option<i64> {
    let b = sys::leer(ruta, 256)?;
    primer_entero_texto(&b)
}

/// El primer entero de un texto (el `first_int` del C, separado para poder
/// probarlo sin disco).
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

/// ¿Existe la ruta?
pub fn existe(ruta: &str) -> bool {
    sys::existe(ruta)
}

/// ¿Es esta URL un **túnel** válido?
///
/// MEASURED (2026-12-01, móvil del jefe): `state/tunnel.url` llegó a valer
/// `https://api.trycloudflare.com` (la URL de la **API** de Cloudflare, NO
/// un túnel) y el doctor lo daba por BUENO.  El criterio es el mismo que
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

/// Se puede escribir en este directorio?  **Lo intenta de verdad**
/// (crea un fichero y lo borra): es lo que hace el C, pero con un nombre
/// único por PID y sin seguir enlaces simbólicos (ver
/// [`sys::es_escribible`]).
pub fn escribible(dir: &str) -> bool {
    sys::es_escribible(dir)
}

/// Los nombres de las entradas de un directorio (sin `.` ni `..`).
pub fn listar(dir: &str) -> Vec<String> {
    sys::listar(dir)
}

/// Espacio libre en MiB de un punto de montaje (`None` si no se puede).
pub fn disco_libre_mb(ruta: &str) -> Option<i64> {
    sys::disco_libre_mb(ruta)
}

/// ¿Es sólo-lectura el punto de montaje?  (el flag `ST_RDONLY`).
pub fn montaje_solo_lectura(ruta: &str) -> Option<bool> {
    sys::montaje_ro(ruta)
}

/// El nombre del host (`"?"` si no se puede).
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

/// El `argv[0]` de un proceso: los bytes del `cmdline` **hasta el primer
/// NUL**.
///
/// POR QUÉ HASTA EL PRIMER NUL: el C leía el `cmdline` crudo y buscaba con
/// `strstr`, que en C trata el buffer como cadena ⇒ **sólo miraba el
/// primer argumento**.  Replicar eso es lo fiel; mirar el `argv` entero
/// cambiaría el comportamiento (mataría de más).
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
