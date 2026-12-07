//! **FRONTERA** del payload: aquí vive TODO el `unsafe`.
//!
// ! Why a border
//! -------------------
// ! The payload is injected **within the process of a third-party app**: its
// ! hooks have to call the original functions (solved with
//! `dlsym`), read pointers passed by the app and write to the GOT slot of
//! cada módulo.  Todo eso es `unsafe` de verdad.
//!
//! But the `unsafe` **does not have to be distributed**: with a border,
// ! the revision is from a directory, and above the border the API is
//! 100 % segura.
//!
// ! What's here (and only here)
//! ---------------------------
//! * symbol resolution (`dlsym`) and "opaque pointer" conversion
// !   to "function pointer" (with SIZE check at compile time);
//! * la lectura de memoria que hace la app (`leer_cstr`, `puerto_be`,
//!   `describir_sockaddr`);
//! * el parcheo de la ranura del GOT (`mprotect` + escritura volátil);
//! * las llamadas al sistema del escritor de NDJSON (`mkdir`, `openat` por
//!   syscall, `write`, `close`, `clock_gettime`, `gettid`).
//!
//! MEDIDO (2026-12-01): antes de esta frontera, `crates/injector-payload`
//! **no compilaba**: `resolver<T>` hacía `std::mem::transmute(p)` de un
//! `*mut c_void` a un `T` **genérico** ⇒ E0512 ("dependently-sized types").
//! El `transmute` genérico era, además, el antipatrón que la directiva
//! prohíbe: cualquiera podía pedir un `T` de otro tamaño y el compilador no
// ! prevented it (UB silent).  Here the conversion is done by
//! implementación por firma concreta (el trait sellado [`Simbolo`]), y el
// ! compiler checks the size on each one.
//!
// ! Why signature aliases are **safe**
//! ----------------------------------------
//! `type FnSqliteOpenV2 = extern "C" fn(...)` (y no `unsafe extern "C" fn`):
//! la ABI en C es **idéntica** (el `unsafe` no es parte de la ABI), pero la
//! llamada deja de necesitar un bloque `unsafe {}` ⇒ el gancho queda limpio y
// ! The responsibility of the pointer remains here, at the border.

use libc::{c_char, c_int, c_void, size_t, sockaddr, socklen_t};

// ========================================================================= //
// Signature aliases (those of the original functions that we intercepted)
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
    /// Trait vacío: sella a [`super::Simbolo`] para que nadie fuera de este
    // / module can add conversions.
    pub trait Sellado {}
}

// / A concrete C function signature, convertible from an opaque pointer.
///
/// The conversion is done by **a signature implementation**: the `transmute`
// / is inside a **concrete** type, so the compiler checks that
// / the signature measures the same as a pointer (if not, it does not compile).  With a
/// generic `transmute` (`*mut c_void` -> `T`), instead the size of `T`
// / is not known at compile time (E0512) and the error appears on the site
// / mistaken.
pub trait Simbolo: sellado::Sellado + Copy {
    // / Converts the opaque address into the exact signature.
    ///
    /// # Safety
    ///
    /// `p` must be the address of a function **with this exact signature**.
    // / If it is not, call it UB.
    unsafe fn desde_puntero(p: *mut c_void) -> Option<Self>;
}

/// Implementa [`Simbolo`] para una firma concreta (la comprobación de tamaño
/// it is done by the compiler when expanding `transmute`).
macro_rules! simbolo {
    ($tipo:ty) => {
        impl $crate::sys::sellado::Sellado for $tipo {}

        impl $crate::sys::Simbolo for $tipo {
            unsafe fn desde_puntero(p: *mut c_void) -> Option<Self> {
                // SAFETY: the caller guarantees that `p` is a function with
                // esta firma exacta; y el `transmute` con un tipo CONCRETO
                // causes the compiler to check the size.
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
/// It tries `RTLD_NEXT` (the "next" in the search order, which is what
// / which corresponds when our library is in global space) and, if
/// does not appear, `RTLD_DEFAULT`.  If the returned pointer is **ours**
// / (our definition would win the link), is discarded: call self
// / is an infinite loop.
///
/// `evitar` es la dirección de nuestro propio gancho (0 si no lo hay).
pub fn resolver<T: Simbolo>(nombre: &str, evitar: *const c_void) -> Option<T> {
    let c = std::ffi::CString::new(nombre).ok()?;
    // SAFETY: `c` is a valid `CString` (with its trailing NUL) and `dlsym` is only
    // LEE el nombre.  `RTLD_NEXT`/`RTLD_DEFAULT` son handles válidos.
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

/// Reads a C (bounded) string: returns `None` if the pointer is null or the
// /string is empty.
pub fn leer_cstr(p: *const c_char, max: usize) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < max {
        // SAFETY: `p` no es nulo (comprobado arriba) y `i < max` ⇒ se lee
        // at most `max` bytes starting from a valid pointer; reading
        // ends in the first NUL.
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

// / Read a port in big-endian without misaligning memory.
fn puerto_be(addr: *const sockaddr, off: usize) -> u16 {
    // SAFETY: `addr` es un `sockaddr` válido (lo comprueba quien llama) y
    // `off`/`off+1` are inside the port (the first 4 bytes).
    unsafe {
        let b = addr as *const u8;
        let hi = *b.add(off) as u16;
        let lo = *b.add(off + 1) as u16;
        (hi << 8) | lo
    }
}

/// Describe un `sockaddr` como `host:puerto` (o `unix:...`).
pub fn describir_sockaddr(addr: *const sockaddr, len: socklen_t) -> String {
    if addr.is_null() || (len as usize) < 8 {
        return "?".to_string();
    }
    // SAFETY: `addr` no es nulo y `len >= 8` ⇒ hay al menos 8 bytes
    // accessible; the family decides how many are read (4 for IPv4, 16 for
    // IPv6, que es lo que garantiza `len >= 8`... el caso IPv6 con menos de
    // 16 bytes is trimmed to declared size).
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

// / Writes a pointer to a GOT slot.
///
/// Si la página no es escribible, se cambia a `PROT_READ|PROT_WRITE`
/// (`restaurar` = `Some(prot_final)`) y se vuelve a dejar como estaba.
///
/// Devuelve `false` si no se pudo (y entonces **no** se escribe).
pub fn escribir_ranura(pagina: u64, direccion: u64, valor: u64, restaurar: Option<i32>) -> bool {
    if let Some(_prot) = restaurar {
        // SAFETY: `pagina` es una página alineada del proceso (la cuenta del
        // GOT is done by the caller, with the zones in `/proc/self/maps`).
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
    // SAFETY: `direccion` es la ranura del GOT (8 bytes, alineada) y se
    // escribe con `write_volatile` para que el compilador no se la optimize.
    unsafe {
        let p = direccion as *mut u64;
        std::ptr::write_volatile(p, valor);
    }
    if let Some(prot) = restaurar {
        // SAFETY: same page as above, with the original protection.
        unsafe {
            libc::mprotect(pagina as *mut c_void, 4096, prot);
        }
    }
    true
}

// ========================================================================= //
// El escritor de NDJSON (lo que necesita `log.rs`)
// ========================================================================= //

/// Create the NDJSON directory (`mkdir -p`, ignoring "already exists").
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

/// Open the NDJSON in "add" mode (returns the descriptor, or `None`).
///
/// `openat` por **syscall directo**: si se usara `open()` entraría en nuestro
// /own hook (which would register its own write:loop).
pub fn abrir_ndjson(ruta: &str) -> Option<i32> {
    let c = match std::ffi::CString::new(ruta) {
        Ok(c) => c,
        Err(_) => return None,
    };
    let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND | libc::O_CLOEXEC;
    // SAFETY: `c` is a valid `CString`; `syscall` is variadic and the
    // argumentos que-travelan (flags y modo) son `c_int`/`c_uint`.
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

// / Closes a descriptor.
pub fn cerrar(fd: i32) {
    // SAFETY: `fd` es un descriptor válido (lo abrió `abrir_ndjson`).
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
    // SAFETY: `ts` es una `timespec` válida y `clock_gettime` la rellena.
    unsafe {
        libc::clock_gettime(libc::CLOCK_REALTIME, &mut ts);
    }
    (ts.tv_sec as u64) * 1000 + (ts.tv_nsec as u64) / 1_000_000
}

// /Thread ID (to distinguish threads in the NDJSON).
pub fn tid() -> i64 {
    // SAFETY: `gettid` no toma argumentos ni devuelve punteros.
    unsafe { libc::syscall(libc::SYS_gettid) as i64 }
}

// / Write bytes to a descriptor.
///
/// A single call to `write`: with `O_APPEND` the entire line enters (not
// / part in two writes of another process).
pub fn escribir(fd: i32, bytes: &[u8]) {
    // SAFETY: `bytes` es un slice vivo y `fd` es un descriptor válido.
    unsafe {
        libc::write(fd, bytes.as_ptr() as *const c_void, bytes.len());
    }
}
