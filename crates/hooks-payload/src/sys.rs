// ! Memory reads of the hooked process (argument pointers).
//!
// ! Everything read here comes from arguments of a hooked function:
// ! pointers are valid *in the normal case*, though a hook cannot verify
// ! them for free. Applied mitigations:
//!
// ! * **length cap**: never read more than N bytes (an unterminated string
// !   will not scan forever);
// ! * **minimum pointer**: obviously invalid pointers are rejected
//!   (`< 0x1000`);
//! * **all access is `unsafe` and bounded**: no unbounded loops.
//!
// ! THE BOUNDARY (MEASURED 2026-12-01)
//! -------------------------------
//! This module is **the only** part of the crate with `unsafe`: pointer reads,
//! NDJSON `open`/`write`/`mkdir`, and anonymous `mmap` in the target process.
//! Upper modules (`hooks.rs`, `sink.rs`, `lib.rs`) call these helpers and never
// ! touch a raw pointer directly.

use std::ptr;

// / Address families we know how to decode.
const AF_UNIX: u16 = 1;
const AF_INET: u16 = 2;
const AF_INET6: u16 = 10;

/// Reads a NUL-terminated C string (at most `max` bytes).
pub fn lee_cstr(ptr: usize, max: usize) -> Option<String> {
    if ptr < 0x1000 {
        return None;
    }
    let mut buf: Vec<u8> = Vec::with_capacity(64);
    let mut i = 0usize;
    while i < max {
        // SAFETY: reads one byte at a time within `max`; if the pointer is
        // invalid, the app was already broken before hooking (same risk as
        // Frida JS `readCString()`).
        let b = unsafe { *(ptr.wrapping_add(i) as *const u8) };
        if b == 0 {
            break;
        }
        buf.push(b);
        i += 1;
    }
    if buf.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Reads a native `u16` at `ptr + offset`.
fn lee_u16(ptr: usize, offset: usize) -> Option<u16> {
    if ptr < 0x1000 {
        return None;
    }
    // SAFETY: reads 2 bytes inside the `sockaddr` passed by the app.
    let v = unsafe { ptr::read_unaligned((ptr + offset) as *const u16) };
    Some(v)
}

/// Reads `n` bytes as a vector.
fn lee_bytes(ptr: usize, offset: usize, n: usize) -> Option<Vec<u8>> {
    if ptr < 0x1000 {
        return None;
    }
    // SAFETY: reads `n` bytes inside the structure passed by the app.
    let v = unsafe { std::slice::from_raw_parts((ptr + offset) as *const u8, n).to_vec() };
    Some(v)
}

/// Decodes a `struct sockaddr` into `(host, port)`.
///
/// * `AF_INET`  -> IPv4 address and port (network byte order).
/// * `AF_INET6` -> IPv6 address and port (network byte order).
/// * `AF_UNIX`  -> socket path (port is 0).
pub fn sockaddr_destino(ptr: usize) -> Option<(String, u16)> {
    let familia = lee_u16(ptr, 0)?;
    match familia {
        AF_INET => {
            let puerto = u16::from_be(lee_u16(ptr, 2)?);
            let ip = lee_bytes(ptr, 4, 4)?;
            Some((formatea_ipv4(&ip), puerto))
        }
        AF_INET6 => {
            let puerto = u16::from_be(lee_u16(ptr, 2)?);
            let ip = lee_bytes(ptr, 8, 16)?;
            Some((formatea_ipv6(&ip), puerto))
        }
        AF_UNIX => {
            let ruta = lee_cstr(ptr + 2, 108)?;
            Some((ruta, 0))
        }
        _ => None,
    }
}

/// Formats 4 bytes as dotted IPv4 (`1.2.3.4`).
fn formatea_ipv4(b: &[u8]) -> String {
    if b.len() != 4 {
        return String::new();
    }
    format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
}

/// Formats 16 bytes as full IPv6 (`2001:db8:0:0:0:0:0:1`).
fn formatea_ipv6(b: &[u8]) -> String {
    if b.len() != 16 {
        return String::new();
    }
    let mut partes: Vec<String> = Vec::with_capacity(8);
    for i in 0..8 {
        let v = u16::from_be_bytes([b[i * 2], b[i * 2 + 1]]);
        partes.push(format!("{v:x}"));
    }
    partes.join(":")
}

// / Process UID (used when naming per-process NDJSON logs).
pub fn uid() -> u32 {
    unsafe { libc::getuid() }
}

// / Process PID.
pub fn pid() -> i32 {
    unsafe { libc::getpid() }
}

/// Process name (from `/proc/self/cmdline`). On Android apps this is the
/// package name (`com.agy`).
pub fn nombre_proceso() -> Option<String> {
    let datos = std::fs::read("/proc/self/cmdline").ok()?;
    let s = String::from_utf8_lossy(&datos);
    let nombre = s.split('\0').next().unwrap_or("").trim().to_string();
    if nombre.is_empty() {
        None
    } else {
        Some(nombre)
    }
}

// / Infers an Android app package name from the process name.
///
/// Only accepts package-like names (`com.agy`, `com.google.android.…`):
// / a dotted process name is almost always an Android package.
pub fn paquete_android() -> Option<String> {
    let n = nombre_proceso()?;
    if n.contains('.') && !n.contains(' ') && n.len() > 4 {
        Some(n)
    } else {
        None
    }
}

/// Gum `Interceptor` guarded by a mutex in `lib.rs`.
///
/// MEASURED (2026-12-01): the wrapper type and its `unsafe impl Send` live in
/// the BOUNDARY (all `unsafe` in this crate stays here). Gum's `Interceptor`
/// holds a raw pointer and is NOT `Send`; here it is accessed exclusively under
/// `lib.rs`'s mutex (`instalar` is the sole entry point), and gum does not
// / require the attaching and calling threads to match.
pub struct InterceptorBloqueado(pub frida_gum::interceptor::Interceptor);

// SAFETY: gum's `Interceptor` contains a raw pointer and is NOT `Send`.
// Here it is used strictly under `lib.rs`'s mutex (`instalar` is the only path)
// and gum does not require the attaching thread and calling thread to be the same.
unsafe impl Send for InterceptorBloqueado {}

/// Reads a `usize` (8 bytes) from a pointer.
///
/// Used for `sqlite3_stmt**` returned by `prepare`: a pointer to a pointer.
pub fn lee_usize(ptr: usize) -> Option<usize> {
    if ptr < 0x1000 {
        return None;
    }
    // SAFETY: reads 8 bytes from a pointer written by SQLite itself
    // (`ppStmt`); if invalid, the app was already broken.
    let v = unsafe { ptr::read_unaligned(ptr as *const usize) };
    Some(v)
}

/// Reads from a file descriptor at a given offset (`pread`).
///
// / Used to read process memory **without** risking a signal: if the
/// address is unmapped, `pread` returns -1 (`EIO`) instead of raising
/// a `SIGSEGV`.
pub fn pread(fd: i32, buf: &mut [u8], offset: i64) -> isize {
    // SAFETY: `buf` is a live slice of `buf.len()` bytes and `fd` is a
    // valid descriptor; `pread` never writes past `buf.len()`.
    unsafe {
        libc::pread(
            fd,
            buf.as_mut_ptr() as *mut libc::c_void,
            buf.len(),
            offset as libc::off_t,
        )
    }
}

/// Opens a file read-only (`O_RDONLY|O_CLOEXEC`).
///
// / Returns the file descriptor (or -1).
pub fn abrir_lectura(ruta: &str) -> i32 {
    let c = match std::ffi::CString::new(ruta) {
        Ok(c) => c,
        Err(_) => return -1,
    };
    // SAFETY: `c` is a valid NUL-terminated `CString`.
    unsafe {
        libc::open(
            c.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC,
        )
    }
}

/// Allocates memory in the process (anonymous `mmap`) and returns its address.
pub fn mmap_anon(largo: usize) -> Option<usize> {
    // SAFETY: anonymous `mmap` with `PROT_READ|PROT_WRITE` and non-zero length
    // returns a fresh process mapping (or `MAP_FAILED`).
    let p = unsafe {
        libc::mmap(
            ptr::null_mut(),
            largo,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    if p == libc::MAP_FAILED || p.is_null() {
        return None;
    }
    Some(p as usize)
}

// / Copies bytes into process memory (into a page allocated via [`mmap_anon`]).
pub fn copiar_en_proceso(destino: usize, bytes: &[u8]) {
    // SAFETY: `destino` is a page allocated by us (`mmap_anon`) large enough
    // to hold `bytes` (the caller reserves at least `bytes.len()`).
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), destino as *mut u8, bytes.len());
    }
}

/// Opens a file in `O_APPEND|O_CREAT|O_WRONLY|O_CLOEXEC` mode (0600).
pub fn abrir_append(ruta: &str) -> Result<i32, String> {
    let c = std::ffi::CString::new(ruta).map_err(|_| "ruta con NUL".to_string())?;
    // SAFETY: `c` is a valid NUL-terminated `CString`.
    let fd = unsafe {
        libc::open(
            c.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        return Err(e.to_string());
    }
    Ok(fd)
}

/// Writes the entire buffer (retrying on `EINTR`).
pub fn write_all(fd: i32, buf: &[u8]) -> bool {
    let mut off = 0usize;
    while off < buf.len() {
        // SAFETY: `buf[off..]` is a live slice and `fd` is a valid
        // descriptor; `write` never reads past the provided slice length.
        let n = unsafe {
            libc::write(
                fd,
                buf[off..].as_ptr() as *const libc::c_void,
                buf.len() - off,
            )
        };
        if n < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return false;
        }
        if n == 0 {
            return false;
        }
        off += n as usize;
    }
    true
}

// / Creates the directory (and its parents) with mode 0700.
pub fn mkdir_p(ruta: &str) -> bool {
    let mut acumulado = String::new();
    for parte in ruta.split('/') {
        if parte.is_empty() {
            acumulado.push('/');
            continue;
        }
        if !acumulado.is_empty() && !acumulado.ends_with('/') {
            acumulado.push('/');
        }
        acumulado.push_str(parte);
        let c = match std::ffi::CString::new(acumulado.clone()) {
            Ok(c) => c,
            Err(_) => return false,
        };
        // 0700: NDJSON may contain query fragments.
        // SAFETY: `c` is a valid NUL-terminated `CString`.
        if unsafe { libc::mkdir(c.as_ptr(), 0o700) } != 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::EEXIST) {
                return false;
            }
        }
    }
    true
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_puntero_pequeno_se_rechaza() {
        assert!(lee_cstr(0, 16).is_none());
        assert!(lee_cstr(0x10, 16).is_none());
    }

    #[test]
    fn formatea_las_direcciones() {
        assert_eq!(formatea_ipv4(&[1, 2, 3, 4]), "1.2.3.4");
        assert_eq!(
            formatea_ipv6(&[0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]),
            "2001:db8:0:0:0:0:0:1"
        );
    }
}
