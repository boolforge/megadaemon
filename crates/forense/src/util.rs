//! High-level forensic core utilities.
//!
//! WHY THIS MODULE EXISTS
//! ----------------------
//! The forensic binary builds with `no_std` (MEASURED: 5,464 B with
//! `no_std`+`alloc` vs. 281,928 B with `std`; CI size gate is 100 KB). That
//! rules out `std::fs`, `std::io`, and `std::time`.
//!
//! This module is the **100% safe** layer above [`crate::sys`]: it contains
//! zero `unsafe` blocks. All low-level libc FFI lives exclusively in `sys.rs`.
//!
//! [`trim`] also lives here because of a documented bug in the C version:
//! comparing `"up\n"` against `"up"` failed, causing zero network interfaces to
//! be counted as up.

extern crate alloc;

use crate::sys;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Strips trailing line breaks and ASCII whitespace.
///
/// MEASURED (in C, 2026-11-27): `read_file` retained the trailing `"\n"`, so
/// comparing `"up\n"` to `"up"` failed and no network interface counted as up.
pub fn trim(s: &str) -> &str {
    s.trim_end_matches(['\n', '\r', ' ', '\t'])
}

/// Reads up to `max` bytes from a file as lossy UTF-8 text.
///
/// Returns `None` if the file cannot be opened. If the file exceeds `max`
/// bytes, returns the leading prefix (matching `head -c`) rather than failing.
pub fn leer_acotado(path: &str, max: usize) -> Option<String> {
    sys::leer(path, max)
}

/// Reads an entire file up to a generous 1 MiB limit.
pub fn leer(path: &str) -> Option<String> {
    sys::leer(path, 1024 * 1024)
}

/// Reads a file and strips trailing line breaks and whitespace.
pub(crate) fn read_trimmed(path: &str) -> Option<String> {
    leer(path).map(|text| trim(&text).to_string())
}

/// Returns the first non-negative integer found in a file (`None` if missing).
///
/// Matches C's `first_int`: sysfs files such as `/sys/class/thermal/*/temp`
/// contain values like `45000\n` that must be parsed as integers.
pub fn primer_entero(path: &str) -> Option<i64> {
    let text = sys::leer(path, 256)?;
    primer_entero_texto(&text)
}

/// Parses the first non-negative integer from a string (pure helper for tests).
pub fn primer_entero_texto(text: &str) -> Option<i64> {
    let mut acc: i64 = 0;
    let mut seen = false;
    for ch in text.chars() {
        if let Some(digit) = ch.to_digit(10) {
            acc = acc.saturating_mul(10).saturating_add(digit as i64);
            seen = true;
        } else if seen {
            break;
        }
    }
    seen.then_some(acc)
}

/// Reads the numeric KiB value for a `"Key: value"` entry in `/proc/meminfo`.
///
/// Returns `None` if the key is absent. Matches C's `strncmp` + `strtol`
/// behavior (skipping intervening whitespace so `"MemTotal:   1234 kB"` yields
/// `Some(1234)`).
pub fn meminfo_kb(key: &str) -> Option<i64> {
    let text = sys::leer("/proc/meminfo", 64 * 1024)?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            return primer_entero_texto(rest);
        }
    }
    None
}

/// Returns whether a filesystem path exists.
pub fn existe(path: &str) -> bool {
    sys::existe(path)
}

/// Returns whether `url` is a valid Cloudflare quick-tunnel URL.
///
/// MEASURED (2026-12-01, phone): `state/tunnel.url` once contained
/// `https://api.trycloudflare.com` (Cloudflare's API endpoint, not a tunnel)
/// and the doctor treated it as healthy. Uses the same criterion as the daemon
/// (`*.trycloudflare.com` excluding `api.` and `developers.`).
pub fn url_tunel_valida(url: &str) -> bool {
    let trimmed = url.trim();
    let Some((_, rest)) = trimmed.split_once("://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.split('@').next_back().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    if !host.ends_with(".trycloudflare.com") {
        return false;
    }
    let first_label = host.split('.').next().unwrap_or("");
    first_label != "api" && first_label != "developers"
}

/// File metadata corresponding to C's `struct stat`.
pub use crate::sys::Stat;

/// Queries `stat` metadata for a path (`None` if missing or inaccessible).
pub fn stat(path: &str) -> Option<Stat> {
    sys::stat(path)
}

/// Tests whether a directory is writable by creating and removing a probe file.
///
/// Uses a per-PID filename with `O_EXCL | O_NOFOLLOW` to avoid race conditions
/// and symlink attacks (see [`sys::es_escribible`]).
pub fn escribible(dir: &str) -> bool {
    sys::es_escribible(dir)
}

/// Lists entry names in a directory (excluding `.` and `..`).
pub fn listar(dir: &str) -> Vec<String> {
    sys::listar(dir)
}

/// Returns available space in MiB on the filesystem containing `path`.
pub fn disco_libre_mb(path: &str) -> Option<i64> {
    sys::disco_libre_mb(path)
}

/// Returns whether the mount containing `path` has `ST_RDONLY` set.
pub fn montaje_solo_lectura(path: &str) -> Option<bool> {
    sys::montaje_ro(path)
}

/// Returns the system hostname (`"?"` on failure).
pub fn hostname() -> String {
    sys::hostname()
}

/// Writes UTF-8 text to `stdout` (without `std::io`).
pub fn escribir_stdout(text: &str) {
    sys::escribir_stdout(text);
}

/// Writes UTF-8 text to `stderr`.
pub fn escribir_stderr(text: &str) {
    sys::escribir_stderr(text);
}

/// Writes a single line followed by `'\n'` to `stdout`.
pub fn linea_stdout(text: &str) {
    sys::escribir_stdout(text);
    sys::escribir_stdout("\n");
}

/// Returns a process's `argv[0]`: `/proc/<pid>/cmdline` up to the first NUL.
///
/// WHY ONLY UP TO THE FIRST NUL: the C version read raw `cmdline` and searched
/// with `strstr`, which stops at the first NUL byte and therefore inspected
/// only `argv[0]`. Preserving that behavior avoids accidentally matching extra
/// processes when signaling.
pub fn cmdline_primero(pid: i32) -> Option<String> {
    let text = sys::leer(&format!("/proc/{pid}/cmdline"), 4096)?;
    let end = text.find('\0').unwrap_or(text.len());
    Some(text[..end].to_string())
}

/// Returns all numeric process IDs currently visible under `/proc`.
pub fn pids() -> Vec<i32> {
    sys::listar("/proc")
        .into_iter()
        .filter_map(|name| name.parse::<i32>().ok().filter(|&pid| pid > 0))
        .collect()
}
