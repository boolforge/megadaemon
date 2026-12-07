// ! Memory reads of the hooked process (argument pointers).
//!
// ! Everything you read here comes from the arguments of a hooked function:
// ! are valid pointers *in the normal case*, but a hook cannot
// ! check it at no cost.  Applied mitigations:
//!
// ! * **length cap**: never read more than N bytes (a non-NUL string
// !   does not exit the buffer);
// ! * **minimum pointer**: obviously invalid pointers are discarded
//!   (`< 0x1000`);
//! * **all access goes with `unsafe` and is bounded**: no iterations
// !   infinite.
//!
// ! THE BORDER (MEASUREMENT 2026-12-01)
//! -------------------------------
//! Este módulo es **la única** parte del crate con `unsafe`: la lectura de
//! punteros, el `open`/`write`/`mkdir` del NDJSON y el `mmap` del propio
//! proceso.  Los módulos de arriba (`hooks.rs`, `sink.rs`, `lib.rs`) llaman a
// ! these functions and do not touch a single raw pointer.

use std::ptr;

// / Address families that we know how to interpret.
const AF_UNIX: u16 = 1;
const AF_INET: u16 = 2;
const AF_INET6: u16 = 10;

/// Lee una cadena C terminada en NUL (como mucho `max` bytes).
pub fn lee_cstr(ptr: usize, max: usize) -> Option<String> {
    if ptr < 0x1000 {
        return None;
    }
    let mut buf: Vec<u8> = Vec::with_capacity(64);
    let mut i = 0usize;
    while i < max {
        // SAFETY: read one byte at a time within the `max` range; if he
        // pointer is invalid, the application was already broken before
        // hook it (same risk as the `readCString()` of JS scripts).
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

/// Lee un `u16` nativo en el puntero.
fn lee_u16(ptr: usize, offset: usize) -> Option<u16> {
    if ptr < 0x1000 {
        return None;
    }
    // SAFETY: reading 2 bytes inside the `sockaddr` that the app gave us.
    let v = unsafe { ptr::read_unaligned((ptr + offset) as *const u16) };
    Some(v)
}

/// Lee `n` bytes como vector.
fn lee_bytes(ptr: usize, offset: usize, n: usize) -> Option<Vec<u8>> {
    if ptr < 0x1000 {
        return None;
    }
    // SAFETY: `n` bytes within the structure that the app passed to us.
    let v = unsafe { std::slice::from_raw_parts((ptr + offset) as *const u8, n).to_vec() };
    Some(v)
}

/// Interpreta un `struct sockaddr` → `(host, puerto)`.
///
/// * `AF_INET`  → IPv4 y puerto (orden de red).
/// * `AF_INET6` → IPv6 y puerto (orden de red).
/// * `AF_UNIX` → the socket path (port is 0).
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

/// `1.2.3.4` a partir de 4 bytes.
fn formatea_ipv4(b: &[u8]) -> String {
    if b.len() != 4 {
        return String::new();
    }
    format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
}

/// IPv6 en forma completa (`2001:db8:0:0:0:0:0:1`).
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

// / UID of the process (for the file name when the NDJSON goes to
// /process directory).
pub fn uid() -> u32 {
    unsafe { libc::getuid() }
}

// / PID of the process.
pub fn pid() -> i32 {
    unsafe { libc::getpid() }
}

/// Process name (from `/proc/self/cmdline`).  In an Android app it is the
/// nombre del paquete (`com.agy`).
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

// / Deduce the package of an Android app from the process name.
///
/// Se acepta sólo lo que parece un paquete (`com.agy`, `com.google.android.…`):
// / a dotted process name is almost always a package.
pub fn paquete_android() -> Option<String> {
    let n = nombre_proceso()?;
    if n.contains('.') && !n.contains(' ') && n.len() > 4 {
        Some(n)
    } else {
        None
    }
}

/// El `Interceptor` de gum, protegido por un mutex en `lib.rs`.
///
/// MEDIDO (2026-12-01): el tipo y su `unsafe impl Send` viven en la FRONTERA
/// (aquí está todo el `unsafe` del crate).  El `Interceptor` de gum contiene
/// a raw pointer and is NOT `Send`; here it is only used under the mutex of
/// `lib.rs` (`instalar` es la única vía) y gum no exige que el hilo que
// /attached and the caller are the same.
pub struct InterceptorBloqueado(pub frida_gum::interceptor::Interceptor);

// SAFETY: el `Interceptor` de gum contiene un puntero crudo y NO es `Send`.
// Aquí sólo se usa bajo el mutex de `lib.rs` (`instalar` es la única vía) y
// gum does not require that the attaching thread and the calling thread be the same.
unsafe impl Send for InterceptorBloqueado {}

/// Lee un `usize` (8 bytes) en un puntero.
///
/// It is the `sqlite3_stmt**` that the app returns in `prepare`: a pointer to a
/// puntero.
pub fn lee_usize(ptr: usize) -> Option<usize> {
    if ptr < 0x1000 {
        return None;
    }
    // SAFETY: reading 8 bytes into a pointer that SQLite itself wrote
    // (`ppStmt`); If it was not valid, the app was already broken.
    let v = unsafe { ptr::read_unaligned(ptr as *const usize) };
    Some(v)
}

/// Lee de un descriptor en una posición (`pread`).
///
// / Used to read the process memory **without** touching the signal: if the
/// address is not mapped, `pread` returns -1 (EIO) instead of proposing
/// un SIGSEGV.
pub fn pread(fd: i32, buf: &mut [u8], offset: i64) -> isize {
    // SAFETY: `buf` es un slice vivo de `buf.len()` bytes y `fd` es un
    // valid descriptor; `pread` does not write more than `buf.len()` bytes.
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
// / Returns the descriptor (or -1).
pub fn abrir_lectura(ruta: &str) -> i32 {
    let c = match std::ffi::CString::new(ruta) {
        Ok(c) => c,
        Err(_) => return -1,
    };
    // SAFETY: `c` es un `CString` válido (con su NUL final).
    unsafe {
        libc::open(
            c.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC,
        )
    }
}

/// Reserves memory in the process (anonymous `mmap`) and returns the address.
pub fn mmap_anon(largo: usize) -> Option<usize> {
    // SAFETY: `mmap` anónimo con `PROT_READ|PROT_WRITE` sobre una longitud
    // no nula devuelve una página nueva del proceso (o `MAP_FAILED`).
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

// /Copies bytes into process memory (on a reserved page with
/// [`mmap_anon`]).
pub fn copiar_en_proceso(destino: usize, bytes: &[u8]) {
    // SAFETY: `destino` es una página reservada por nosotros (`mmap_anon`) y
    // `bytes` cabe en ella (quien llamaEnsure reserva `bytes.len()`).
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), destino as *mut u8, bytes.len());
    }
}

/// Abre un fichero en modo `O_APPEND|O_CREAT|O_WRONLY|O_CLOEXEC` (0600).
pub fn abrir_append(ruta: &str) -> Result<i32, String> {
    let c = std::ffi::CString::new(ruta).map_err(|_| "ruta con NUL".to_string())?;
    // SAFETY: `c` es un `CString` válido (con su NUL final).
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

/// Writes the entire buffer (retrying before `EINTR`).
pub fn write_all(fd: i32, buf: &[u8]) -> bool {
    let mut off = 0usize;
    while off < buf.len() {
        // SAFETY: `buf[off..]` es un slice vivo y `fd` es un descriptor
        // valid; `write` does not write more than what is passed to it.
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

// / Create the directory (and its parents) with mode 0700.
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
        // SAFETY: `c` es un `CString` válido (con su NUL final).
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

    # [test]
    fn un_puntero_pequeno_se_rechaza() {
        assert!(lee_cstr(0, 16).is_none());
        assert!(lee_cstr(0x10, 16).is_none());
    }

    # [test]
    fn formatea_las_direcciones() {
        assert_eq!(formatea_ipv4(&[1, 2, 3, 4]), "1.2.3.4");
        assert_eq!(
            formatea_ipv6(&[0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]),
            "2001:db8:0:0:0:0:0:1"
        );
    }
}
