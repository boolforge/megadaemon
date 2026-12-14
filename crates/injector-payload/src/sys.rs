//! **BOUNDARY** of the payload: ALL `unsafe` lives here.
//!
// ! Why a boundary
//! -------------------
// ! The payload is injected **inside a third-party app process**: its
// ! hooks must call the original functions (resolved via
//! `dlsym`), read pointers passed by the app, and write to the GOT slot of
//! each module. All of that is genuinely `unsafe`.
//!
//! Still, `unsafe` **does not need to be scattered**: with a boundary,
// ! auditing is scoped to one place, and above the boundary the API is
//! 100% safe.
//!
// ! What lives here (and only here)
//! ---------------------------
//! * symbol resolution (`dlsym`) and "opaque pointer" conversion
// !   to "function pointer" (with compile-time SIZE check);
//! * reading app memory (`leer_cstr`, `puerto_be`,
//!   `describir_sockaddr`);
//! * patching the GOT slot (`mprotect` + volatile write);
//! * NDJSON writer syscalls (`mkdir`, `openat` via raw
//!   syscall, `write`, `close`, `clock_gettime`, `gettid`).
//!
//! MEASURED (2026-12-01): before this boundary, `crates/injector-payload`
//! **did not compile**: `resolver<T>` did `std::mem::transmute(p)` from a
//! `*mut c_void` to a **generic** `T` => E0512 ("dependently-sized types").
//! Generic `transmute` was also the exact antipattern forbidden by project
//! policy: callers could ask for a `T` of a different size without the compiler
// ! stopping it (silent UB). Here conversion is implemented per concrete
//! signature (via the sealed trait [`Simbolo`]), and the
// ! compiler verifies the size on every single one.
//!
// ! Why signature aliases are **safe**
//! ----------------------------------------
//! `type FnSqliteOpenV2 = extern "C" fn(...)` (not `unsafe extern "C" fn`):
//! the C ABI is **identical** (`unsafe` is not part of the ABI), while the
//! call no longer needs an `unsafe {}` block => hooks stay clean and
// ! pointer responsibility stays right here at the boundary.

use libc::{c_char, c_int, c_void, size_t, sockaddr, socklen_t};

// ========================================================================= //
// Signature aliases (the original functions we intercept)
// ========================================================================= //

/// `sqlite3_open_v2`.
pub type FnSqliteOpenV2 =
    extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
/// `sqlite3_prepare_v2`.
pub type FnSqlitePrepareV2 = extern "C" fn(
    *mut c_void,
    *const c_char,
    c_int,
    *mut *mut c_void,
    *mut *const c_char,
) -> c_int;
/// `sqlite3_step`.
pub type FnSqliteStep = extern "C" fn(*mut c_void) -> c_int;
/// `connect`.
pub type FnConnect = extern "C" fn(c_int, *const sockaddr, socklen_t) -> c_int;
/// `sendto`.
pub type FnSendto =
    extern "C" fn(c_int, *const c_void, size_t, c_int, *const sockaddr, socklen_t) -> isize;
/// `getaddrinfo`.
pub type FnGetaddrinfo = extern "C" fn(
    *const c_char,
    *const c_char,
    *const libc::addrinfo,
    *mut *mut libc::addrinfo,
) -> c_int;
/// `open`.
pub type FnOpen = extern "C" fn(*const c_char, c_int, libc::c_uint) -> c_int;
/// `openat`.
pub type FnOpenat = extern "C" fn(c_int, *const c_char, c_int, libc::c_uint) -> c_int;
/// `unlink`.
pub type FnUnlink = extern "C" fn(*const c_char) -> c_int;

// ========================================================================= //
// Symbols: opaque pointer -> function pointer (with size checked)
// ========================================================================= //

mod sellado {
    /// Empty trait: seals [`super::Simbolo`] so no external code outside this
    // / module can add conversions.
    pub trait Sellado {}
}

// / A concrete C function signature, convertible from an opaque pointer.
///
/// Conversion is implemented per **concrete signature**: `transmute` sits
// / inside a **concrete** type, so the compiler verifies that
// / the signature has the exact size of a pointer (otherwise it fails to compile). With a
/// generic `transmute` (`*mut c_void` -> `T`), the size of `T`
// / is unknown at compile time (E0512) and the error shows up in the wrong
// / place.
pub trait Simbolo: sellado::Sellado + Copy {
    // / Converts the opaque address into the exact signature.
    ///
    /// # Safety
    ///
    /// `p` must be the address of a function **with this exact signature**.
    // / Otherwise calling it is UB.
    unsafe fn desde_puntero(p: *mut c_void) -> Option<Self>;
}

/// Implements [`Simbolo`] for a concrete signature (size checking is
/// performed by the compiler when expanding `transmute`).
macro_rules! simbolo {
    ($tipo:ty) => {
        impl $crate::sys::sellado::Sellado for $tipo {}

        impl $crate::sys::Simbolo for $tipo {
            unsafe fn desde_puntero(p: *mut c_void) -> Option<Self> {
                // SAFETY: the caller guarantees that `p` is a function with
                // this exact signature, and `transmute` with a CONCRETE type
                // makes the compiler verify the size.
                Some(std::mem::transmute(p))
            }
        }
    };
}

simbolo!(FnSqliteOpenV2);
simbolo!(FnSqlitePrepareV2);
simbolo!(FnSqliteStep);
simbolo!(FnConnect);
simbolo!(FnSendto);
simbolo!(FnGetaddrinfo);
simbolo!(FnOpen);
simbolo!(FnOpenat);
simbolo!(FnUnlink);

// / Resolves an **original** symbol.
///
/// Tries `RTLD_NEXT` (the "next" entry in symbol lookup order, which applies
// / when our library sits in the global namespace) and, if missing,
/// `RTLD_DEFAULT`. If the returned pointer is **ours**
// / (our own definition won symbol lookup), it is discarded because calling
// / ourselves would cause infinite recursion.
///
/// `evitar` is the address of our own hook (null if none).
pub fn resolver<T: Simbolo>(nombre: &str, evitar: *const c_void) -> Option<T> {
    let c = std::ffi::CString::new(nombre).ok()?;
    // SAFETY: `c` is a valid `CString` (with trailing NUL) and `dlsym` only
    // reads the name. `RTLD_NEXT`/`RTLD_DEFAULT` are valid handles.
    unsafe {
        let mut p = libc::dlsym(libc::RTLD_NEXT, c.as_ptr());
        if p.is_null() {
            p = libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr());
        }
        if p.is_null() {
            return None;
        }
        if p as *const c_void == evitar {
            return None;
        }
        T::desde_puntero(p)
    }
}

// ========================================================================= //
// Reading app memory
// ========================================================================= //

/// Reads a bounded C string: returns `None` if the pointer is null or the
// / string is empty.
pub fn leer_cstr(p: *const c_char, max: usize) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < max {
        // SAFETY: `p` is non-null (checked above) and `i < max` => reads
        // at most `max` bytes from a valid pointer, stopping at the first NUL.
        let b = unsafe { *p.add(i) } as u8;
        if b == 0 {
            break;
        }
        out.push(b);
        i += 1;
    }
    if out.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&out).to_string())
}

// / Reads a big-endian port without unaligned memory access.
fn puerto_be(addr: *const sockaddr, off: usize) -> u16 {
    // SAFETY: `addr` is a valid `sockaddr` (verified by caller) and
    // `off`/`off+1` are within the port field (first 4 bytes).
    unsafe {
        let b = addr as *const u8;
        let hi = *b.add(off) as u16;
        let lo = *b.add(off + 1) as u16;
        (hi << 8) | lo
    }
}

/// Formats a `sockaddr` as `host:port` (or `unix`).
pub fn describir_sockaddr(addr: *const sockaddr, len: socklen_t) -> String {
    if addr.is_null() || (len as usize) < 8 {
        return "?".to_string();
    }
    // SAFETY: `addr` is non-null and `len >= 8` => at least 8 bytes are
    // readable; the address family determines how many bytes are read (4 for
    // IPv4, 16 for IPv6).
    unsafe {
        let sa = &*addr;
        match sa.sa_family as i32 {
            libc::AF_INET => {
                let p = puerto_be(addr, 2);
                let ip = *((addr as *const u8).add(4).cast::<[u8; 4]>());
                format!("{}:{}", std::net::Ipv4Addr::from(ip), p)
            }
            libc::AF_INET6 => {
                let p = puerto_be(addr, 2);
                let ip = *((addr as *const u8).add(8).cast::<[u8; 16]>());
                format!("[{}]:{}", std::net::Ipv6Addr::from(ip), p)
            }
            libc::AF_UNIX => "unix".to_string(),
            _ => format!("familia-{}", sa.sa_family),
        }
    }
}

// ========================================================================= //
// GOT slot patch
// ========================================================================= //

// / Writes a pointer into a GOT slot.
///
/// If the page is not writable, temporarily switches it to `PROT_READ|PROT_WRITE`
/// (`restaurar` = `Some(prot_final)`) and restores the original protection afterward.
///
/// Returns `false` on failure (without writing).
pub fn escribir_ranura(pagina: u64, direccion: u64, valor: u64, restaurar: Option<i32>) -> bool {
    if let Some(_prot) = restaurar {
        // SAFETY: `pagina` is an aligned page in this process (computed by the
        // caller from `/proc/self/maps` GOT ranges).
        let r = unsafe {
            libc::mprotect(
                pagina as *mut c_void,
                4096,
                libc::PROT_READ | libc::PROT_WRITE,
            )
        };
        if r != 0 {
            return false;
        }
    }
    // SAFETY: `direccion` is an 8-byte aligned GOT slot written via
    // `write_volatile` so the compiler does not optimize the store away.
    unsafe {
        let p = direccion as *mut u64;
        std::ptr::write_volatile(p, valor);
    }
    if let Some(prot) = restaurar {
        // SAFETY: same page as above, restoring its original protection.
        unsafe {
            libc::mprotect(pagina as *mut c_void, 4096, prot);
        }
    }
    true
}

// ========================================================================= //
// NDJSON writer (used by `log.rs`)
// ========================================================================= //

/// Creates the NDJSON directory (`mkdir -p`, ignoring "already exists").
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
        let r = unsafe { libc::mkdir(c.as_ptr(), 0o700) };
        if r != 0 {
            let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if e != libc::EEXIST {
                return false;
            }
        }
    }
    true
}

/// Opens the NDJSON log in append mode (returns the file descriptor, or `None`).
///
/// Uses `openat` via **raw syscall**: calling `open()` would re-enter our own
// / hook and trigger an infinite logging loop.
pub fn abrir_ndjson(ruta: &str) -> Option<i32> {
    let c = match std::ffi::CString::new(ruta) {
        Ok(c) => c,
        Err(_) => return None,
    };
    let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND | libc::O_CLOEXEC;
    // SAFETY: `c` is a valid `CString`; `syscall` is variadic and the
    // forwarded arguments (flags and mode) are `c_int`/`c_uint`.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat,
            libc::AT_FDCWD,
            c.as_ptr(),
            flags,
            0o600 as libc::c_uint,
        )
    };
    if fd < 0 {
        return None;
    }
    Some(fd as i32)
}

// / Closes a file descriptor.
pub fn cerrar(fd: i32) {
    // SAFETY: `fd` is a valid descriptor opened by `abrir_ndjson`.
    unsafe {
        libc::close(fd);
    }
}

// / Timestamp in milliseconds (wall clock).
pub fn ahora_ms() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid `timespec` populated by `clock_gettime`.
    unsafe {
        libc::clock_gettime(libc::CLOCK_REALTIME, &mut ts);
    }
    (ts.tv_sec as u64) * 1000 + (ts.tv_nsec as u64) / 1_000_000
}

// / Thread ID (to distinguish threads in the NDJSON).
pub fn tid() -> i64 {
    // SAFETY: `gettid` takes no arguments and returns no pointers.
    unsafe { libc::syscall(libc::SYS_gettid) as i64 }
}

// / Writes bytes to a file descriptor.
///
/// Uses a single `write` call so with `O_APPEND` the entire line lands
// / atomically without interleaving with another process.
pub fn escribir(fd: i32, bytes: &[u8]) {
    // SAFETY: `bytes` es un slice vivo y `fd` es un descriptor válido.
    unsafe {
        libc::write(fd, bytes.as_ptr() as *const c_void, bytes.len());
    }
}
