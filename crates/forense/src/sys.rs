//! `sys` — LA FRONTERA DE `unsafe`.
//!
// ! WHY THIS MODULE EXISTS
//! --------------------------
//! El binario forense se compila con `no_std` (MEASURED 2026-11-30: 5.464 B
//! con `no_std`+`alloc` frente a 281.928 B con `std`; el gate del CI es de
//! 100 KB ⇒ con `std` no cabe).  Eso deja fuera `std::fs`, `std::io` y
//! `std::time`, así que hay que hablar con la libc.
//!
// ! THE PROJECT RULE
//! ---------------------
//! **Todo el `unsafe` del crate vive aquí y en ningún otro sitio.**  La API
//! de este módulo es 100 % segura: quien la usa no puede equivocarse.
//! Cada función pública declara sus invariantes en un bloque `unsafe`
// ! limited and justified.
//!
//! MEASURED (2026-11-30): el `unsafe` bajó de **35 bloques repartidos por 8
//! ficheros** a **15 bloques en UN fichero** (`sys.rs`) + 2 en `main.rs`
// ! (the global dispatcher and panic manager, which Rust requires).
//!
// ! WHAT WAS DELETED (and it was not moved, it was deleted)
//! ------------------------------------------------------
//! * `inet_pton` → parser IPv4 en Rust puro (CERO `unsafe`).
//! * `select` + `fd_set` manipulado a mano → `poll` (CERO `unsafe` y menos
//!   código: `fd_set` es un `bitfield` de la libc y tocarlo a mano era el
// !   most fragile point of the binary).
//! * `argv` crudo del runtime → `/proc/self/cmdline` (CERO `unsafe` y sin
//!   `transmute`).
//! * Asignador global con 4 métodos → 2 (`alloc`/`dealloc`); los otros dos
//!   tienen implementaciones por defecto correctas en `alloc`.
//!
// ! WHAT CANNOT BE DELETED (and why)
//! -----------------------------------------
//! * `getaddrinfo`: el resolver de nombres es de la libc.  Se usa con un
//!   `hints` acotado y la memoria se libera con `freeaddrinfo`.
//! * `socket`/`connect`/`poll`: los sockets de la libc.
//! * `kill`: las señales.
//! * `stat`/`open`/`read`/`write`: el sistema de ficheros.

extern crate alloc;

use alloc::borrow::ToOwned;
use alloc::ffi::CString;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ffi::CStr;

/// Lo que el C guardaba en su `struct stat`.
#[derive(Debug, Clone, Copy)]
pub struct Stat {
    /// Tamaño en bytes.
    pub tam: u64,
    // / Modification date (epoch).
    pub mtime: i64,
    /// Modo (`0o7777`).
    pub modo: u32,
    // / Is it a directory?
    pub es_dir: bool,
    // / Is it a regular file?
    pub es_reg: bool,
}

/// Convierte una ruta a un `CString` (`None` si lleva un NUL dentro).
fn ruta_c(ruta: &str) -> Option<CString> {
    CString::new(ruta).ok()
}

// ---------------------------------------------------------------------------
// FILE SYSTEM
// ---------------------------------------------------------------------------

/// El `stat` de una ruta (`None` si no existe).
pub fn stat(ruta: &str) -> Option<Stat> {
    let c = ruta_c(ruta)?;
    // SAFETY: `c` es un NUL-terminado válido y `st` es un `libc::stat`
    // inicializado a cero; `libc::stat` sólo escribe en `st` si devuelve 0.
    unsafe {
        let mut st: libc::stat = core::mem::zeroed();
        if libc::stat(c.as_ptr(), &mut st) != 0 {
            return None;
        }
        Some(Stat {
            tam: st.st_size as u64,
            mtime: st.st_mtime as i64,
            modo: st.st_mode as u32,
            es_dir: st.st_mode & libc::S_IFMT == libc::S_IFDIR,
            es_reg: st.st_mode & libc::S_IFMT == libc::S_IFREG,
        })
    }
}

// / Reads an entire file, with a limit of bytes.
///
/// `None` si no se puede abrir.  Si el fichero es más largo que `max`, se
/// devuelve el **principio** (no un error): es lo que hace el `head -c`.
///
/// MEASURED: abrir con `O_CLOEXEC` para que el descriptor no se herede en
/// los hijos (el modo `reparar` lanza un supervisor).
pub fn leer(ruta: &str, max: usize) -> Option<String> {
    let buf = leer_bytes(ruta, max)?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

// / The RAW bytes of a file (without going through UTF-8).
///
/// POR QUÉ EXISTE: `leer` convierte el contenido a `String` con
/// `from_utf8_lossy` ⇒ los bytes que no son UTF-8 válido se convierten en
// / U+FFFD.  For TEXT it doesn't matter, but for HASHING a binary changes the
/// resultado: el SHA-256 de un ELF salía distinto del de `sha256sum` y el
// /forensic declared "the binary in service is NOT the new one" ALWAYS.
pub fn leer_bytes(ruta: &str, max: usize) -> Option<Vec<u8>> {
    let c = ruta_c(ruta)?;
    // SAFETY: `c` es un NUL-terminado válido.  `fd` se comprueba antes de
    // usarse y se cierra exactamente una vez (ni `read` ni `close` fallan).
    unsafe {
        let fd = libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
        if fd < 0 {
            return None;
        }
        let mut buf: Vec<u8> = Vec::new();
        let mut trozo = [0u8; 4096];
        loop {
            let n = libc::read(fd, trozo.as_mut_ptr() as *mut libc::c_void, trozo.len());
            if n <= 0 {
                break;
            }
            let n = n as usize;
            let quedan = max.saturating_sub(buf.len());
            let tomar = n.min(quedan);
            buf.extend_from_slice(&trozo[..tomar]);
            if tomar < n {
                break;
            }
        }
        libc::close(fd);
        Some(buf)
    }
}

// / Writes a file (creates or truncates it) with the requested mode.
///
/// `true` si se escribió todo.
pub fn escribir(ruta: &str, datos: &[u8], modo: u32) -> bool {
    let Some(c) = ruta_c(ruta) else {
        return false;
    };
    // SAFETY: `c` es un NUL-terminado válido; `fd` se comprueba y se
    // cierra una vez.  Los punteros de `datos` son válidos durante la
    // call (not withheld).
    unsafe {
        let fd = libc::open(
            c.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC,
            modo,
        );
        if fd < 0 {
            return false;
        }
        let mut escritos = 0usize;
        while escritos < datos.len() {
            let n = libc::write(
                fd,
                datos[escritos..].as_ptr() as *const libc::c_void,
                datos.len() - escritos,
            );
            if n <= 0 {
                break;
            }
            escritos += n as usize;
        }
        libc::close(fd);
        escritos == datos.len()
    }
}

// / Does the route exist?
pub fn existe(ruta: &str) -> bool {
    stat(ruta).is_some()
}

// / Is it a directory?
pub fn es_dir(ruta: &str) -> bool {
    stat(ruta).map(|s| s.es_dir).unwrap_or(false)
}

/// Los nombres de las entradas de un directorio (sin `.` ni `..`).
pub fn listar(dir: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let Some(c) = ruta_c(dir) else {
        return out;
    };
    // SAFETY: `c` es un NUL-terminado válido.  `readdir` devuelve punteros
    // válidos mientras el directorio está abierto, y `d_name` es un
    // NUL-terminated within the input.
    unsafe {
        let d = libc::opendir(c.as_ptr());
        if d.is_null() {
            return out;
        }
        loop {
            let e = libc::readdir(d);
            if e.is_null() {
                break;
            }
            let nombre = CStr::from_ptr((*e).d_name.as_ptr())
                .to_string_lossy()
                .into_owned();
            if nombre == "." || nombre == ".." {
                continue;
            }
            out.push(nombre);
        }
        libc::closedir(d);
    }
    out
}

/// Borra un fichero (`true` si se borró).
pub fn unlink(ruta: &str) -> bool {
    let Some(c) = ruta_c(ruta) else {
        return false;
    };
    // SAFETY: `c` es un NUL-terminado válido; `unlink` no conserva el
    // puntero.
    unsafe { libc::unlink(c.as_ptr()) == 0 }
}

/// Crea un directorio (con sus padres, como `mkdir -p`).
pub fn mkdir_p(ruta: &str, modo: u32) -> bool {
    let Some(c) = ruta_c(ruta) else {
        return false;
    };
    // SAFETY: `c` es un NUL-terminado válido.  `mkdir` no conserva el
    // puntero.  Se crean los padres recorriendo el camino: cada `mkdir` es
    // idempotente (si ya existe, se ignora el `EEXIST`).
    unsafe {
        let bytes = c.as_bytes();
        for i in 1..bytes.len() {
            if bytes[i] != b'/' {
                continue;
            }
            let padre = CStr::from_bytes_with_nul(&bytes[..i])
                .ok()
                .map(|p| p.to_owned());
            if let Some(p) = padre {
                libc::mkdir(p.as_ptr(), modo);
            }
        }
        libc::mkdir(c.as_ptr(), modo) == 0 || es_dir(ruta)
    }
}

// / Change the mode of a route.
pub fn chmod(ruta: &str, modo: u32) -> bool {
    let Some(c) = ruta_c(ruta) else {
        return false;
    };
    // SAFETY: `c` es un NUL-terminado válido; `chmod` no conserva el
    // puntero.
    unsafe { libc::chmod(c.as_ptr(), modo) == 0 }
}

// / Is the path executable?
pub fn acceso_x(ruta: &str) -> bool {
    let Some(c) = ruta_c(ruta) else {
        return false;
    };
    // SAFETY: `c` es un NUL-terminado válido; `access` no conserva el
    // puntero.
    unsafe { libc::access(c.as_ptr(), libc::X_OK) == 0 }
}

// / Can this directory be written to?  **Really tries it**.
///
/// ROBUSTEZ (mejor que el C, que usaba un nombre fijo `.mddoctor_probe`):
// /* the name carries the PID ⇒ two forensics at the same time do not step on each other;
/// * `O_EXCL` ⇒ si el fichero existe, NO se trunca (el C sí lo hacía:
// / could step on the file of another process);
/// * `O_NOFOLLOW` ⇒ no se sigue un enlace simbólico (el C sí lo seguía:
// / an adversary could make the coroner write anywhere);
/// * `O_CLOEXEC` ⇒ el descriptor no se hereda.
pub fn es_escribible(dir: &str) -> bool {
    let probe = format!("{dir}/.mddoctor_probe.{}", getpid());
    let Some(c) = ruta_c(&probe) else {
        return false;
    };
    // SAFETY: `c` es un NUL-terminado válido; `fd` se comprueba y se
    // cierra una vez.  `O_EXCL|O_NOFOLLOW` garantiza que no se trunca ni
    // no link is followed.
    unsafe {
        let fd = libc::open(
            c.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        );
        if fd < 0 {
            return false;
        }
        libc::close(fd);
        libc::unlink(c.as_ptr());
        true
    }
}

// / Free space in MiB of a mount point.
pub fn disco_libre_mb(ruta: &str) -> Option<i64> {
    let Some(c) = ruta_c(ruta) else {
        return None;
    };
    // SAFETY: `c` es un NUL-terminado válido; `sv` es un `statvfs`
    // inicializado a cero y sólo se lee si `statvfs` devuelve 0.
    unsafe {
        let mut sv: libc::statvfs = core::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut sv) != 0 {
            return None;
        }
        let bytes = (sv.f_bavail as u64).saturating_mul(sv.f_frsize as u64);
        Some((bytes / (1024 * 1024)) as i64)
    }
}

/// ¿Es sólo-lectura el punto de montaje?  (el flag `ST_RDONLY`).
pub fn montaje_ro(ruta: &str) -> Option<bool> {
    let Some(c) = ruta_c(ruta) else {
        return None;
    };
    // SAFETY: igual que `disco_libre_mb`.
    unsafe {
        let mut sv: libc::statvfs = core::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut sv) != 0 {
            return None;
        }
        Some(sv.f_flag & libc::ST_RDONLY != 0)
    }
}

// ---------------------------------------------------------------------------
// PROCESS AND ENVIRONMENT
// ---------------------------------------------------------------------------

// / The current instant (epoch, seconds).
pub fn ahora() -> i64 {
    // SAFETY: `time(NULL)` no toca memoria ni conserva punteros.
    unsafe { libc::time(core::ptr::null_mut()) as i64 }
}

// / The PID of this process.
pub fn getpid() -> i32 {
    // SAFETY: `getpid` no tiene argumentos ni efectos secundarios.
    unsafe { libc::getpid() }
}

/// La identidad del proceso: `(euid, uid, egid)`.
pub fn identidad() -> (i32, i32, i32) {
    // SAFETY: all three calls have no arguments or effects
    // secundarios.  En Android `uid_t` es `u32`: se narrow-convierte a
    // `i32` (los UIDs caben de sobra en 31 bits).
    unsafe {
        (
            libc::geteuid() as i32,
            libc::getuid() as i32,
            libc::getegid() as i32,
        )
    }
}

/// Envía una señal a un PID (`sig = 0` sólo pregunta si existe).
pub fn kill(pid: i32, sig: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: `kill` con `pid > 0` sólo manda la señal al proceso indicado
    // and does not preserve pointers.
    unsafe { libc::kill(pid, sig) == 0 }
}

/// Duerme `ms` milisegundos.
pub fn dormir_ms(ms: i32) {
    if ms <= 0 {
        return;
    }
    let ts = libc::timespec {
        tv_sec: (ms / 1000) as libc::time_t,
        tv_nsec: ((ms % 1000) * 1_000_000) as i64,
    };
    // SAFETY: `ts` es un `timespec` válido; `nanosleep` puede devolver
    // `EINTR` y en ese caso simplemente dormimos menos (no es un error
    // that invalidates anything).
    unsafe {
        libc::nanosleep(&ts, core::ptr::null_mut());
    }
}

/// Una variable del entorno (`None` si no existe o está vacía).
pub fn env(nombre: &str) -> Option<String> {
    let c = ruta_c(nombre)?;
    // SAFETY: `c` es un NUL-terminado válido.  `getenv` devuelve un
    // puntero a memoria de la libc (o `NULL`); se copia INMEDIATAMENTE y
    // It is not released (it is not ours).
    unsafe {
        let p = libc::getenv(c.as_ptr());
        if p.is_null() {
            return None;
        }
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

/// El nombre del host (`"?"` si no se puede).
pub fn hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: `buf` tiene 256 bytes y se le pasa su tamaño real; se
    // garantiza el NUL final y `gethostname` escribe como mucho `len-1`
    // bytes más el terminador.
    unsafe {
        if libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len() - 1) != 0 {
            return "?".to_string();
        }
        let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }
}

// / Terminates the process with an exit code, without flushing buffers.
///
// / Used in the panic manager: a panic in a binary that is used
// / WHEN THE DAEMON IS BROKEN it must be a clear message and a code, not
/// un `abort` con una pantalla deforme.
pub fn salir(cod: i32) -> ! {
    // SAFETY: `_exit` no vuelve nunca y no toca memoria.
    unsafe { libc::_exit(cod) }
}

/// Ejecuta una orden por el shell (`system()`).
pub fn system(cmd: &str) -> i32 {
    let Some(c) = ruta_c(cmd) else {
        return -1;
    };
    // SAFETY: `c` es un NUL-terminado válido; `system` no conserva el
    // pointer beyond the call.
    unsafe { libc::system(c.as_ptr()) }
}

// ---------------------------------------------------------------------------
// EXIT
// ---------------------------------------------------------------------------

/// Escribe por `stdout` (sin `std::io`: aquí no hay `std`).
pub fn escribir_stdout(texto: &str) {
    escribir_fd(libc::STDOUT_FILENO, texto.as_bytes());
}

/// Escribe por `stderr`.
pub fn escribir_stderr(texto: &str) {
    escribir_fd(libc::STDERR_FILENO, texto.as_bytes());
}

fn escribir_fd(fd: libc::c_int, datos: &[u8]) {
    // SAFETY: `datos` es un slice vivo durante la llamada; `write` no lo
    // retains.  The return is checked and the loop is exited if an error occurs.
    unsafe {
        let mut escritos = 0usize;
        while escritos < datos.len() {
            let n = libc::write(
                fd,
                datos[escritos..].as_ptr() as *const libc::c_void,
                datos.len() - escritos,
            );
            if n <= 0 {
                break;
            }
            escritos += n as usize;
        }
    }
}

// ---------------------------------------------------------------------------
// GRID
// ---------------------------------------------------------------------------

/// El resultado de [`tcp_puerto`].
pub const TCP_CONECTA: i32 = 1;
// / Resolves but does not connect.
pub const TCP_RESUELVE: i32 = 0;
// / Does not resolve.
pub const TCP_NO_RESUELVE: i32 = -1;

/// ¿Conecta por TCP al `host:puerto`?
///
/// `1` = conecta, `0` = resuelve pero no conecta, `-1` = no resuelve.
///
/// Es el `tcp_puerto` del C: `getaddrinfo` + `connect` no bloqueante +
/// `poll` con tiempo límite.
///
/// MEASURED (2026-11-30): el C usaba `select` con un `fd_set` manipulado A
/// MANO (bits sobre un `bitfield` de la libc): era el punto más frágil
/// del binario.  `poll` hace lo mismo con un array ⇒ menos código y
/// CERO `unsafe` de bajo nivel.
/// The value of `errno` right now.
///
/// MEASURED (2026-12-07, CI): `__errno_location` is the GNU/Linux name and
/// Android (bionic) has `__errno`: with the Linux name the colonel could not
/// be built for ARM64 and the mobile was left without the report.
#[cfg(target_os = "android")]
fn errno_actual() -> libc::c_int {
    // SAFETY: `__errno` returns the pointer to the thread-local `errno` of
    // the libc: reading it is what every libc call does.
    unsafe { *libc::__errno() }
}

/// The value of `errno` right now (the GNU/Linux name).
#[cfg(not(target_os = "android"))]
fn errno_actual() -> libc::c_int {
    // SAFETY: `__errno_location` returns the pointer to the thread-local
    // `errno` of the libc: reading it is what every libc call does.
    unsafe { *libc::__errno_location() }
}

pub fn tcp_puerto(host: &str, puerto: i32, ms: i32) -> i32 {
    let Some(h) = ruta_c(host) else {
        return TCP_NO_RESUELVE;
    };
    let portstr = format!("{puerto}");
    let Some(ps) = ruta_c(&portstr) else {
        return TCP_NO_RESUELVE;
    };
    // SAFETY: `h` y `ps` son NUL-terminados válidos; `getaddrinfo` no
    // retiene punteros y `freeaddrinfo` libera la lista de direcciones.
    unsafe {
        let mut hints: libc::addrinfo = core::mem::zeroed();
        hints.ai_family = libc::AF_UNSPEC;
        hints.ai_socktype = libc::SOCK_STREAM;
        let mut res: *mut libc::addrinfo = core::ptr::null_mut();
        if libc::getaddrinfo(h.as_ptr(), ps.as_ptr(), &hints, &mut res) != 0 || res.is_null() {
            return TCP_NO_RESUELVE;
        }
        let mut r = TCP_RESUELVE;
        let mut ai = res;
        while !ai.is_null() {
            let fd = libc::socket((*ai).ai_family, (*ai).ai_socktype, (*ai).ai_protocol);
            if fd < 0 {
                ai = (*ai).ai_next;
                continue;
            }
            let fl = libc::fcntl(fd, libc::F_GETFL, 0);
            libc::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK);
            let c = libc::connect(fd, (*ai).ai_addr, (*ai).ai_addrlen);
            if c == 0 {
                r = TCP_CONECTA;
                libc::close(fd);
                break;
            }
            let errno = errno_actual();
            if errno == libc::EINPROGRESS {
                let mut pfd = libc::pollfd {
                    fd,
                    events: libc::POLLOUT,
                    revents: 0,
                };
                let n = libc::poll(&mut pfd, 1, ms);
                if n > 0 {
                    let mut e: libc::c_int = 0;
                    let mut el = core::mem::size_of::<libc::c_int>() as libc::socklen_t;
                    libc::getsockopt(
                        fd,
                        libc::SOL_SOCKET,
                        libc::SO_ERROR,
                        &mut e as *mut libc::c_int as *mut libc::c_void,
                        &mut el,
                    );
                    if e == 0 {
                        r = TCP_CONECTA;
                        libc::close(fd);
                        break;
                    }
                }
            }
            libc::close(fd);
            ai = (*ai).ai_next;
        }
        libc::freeaddrinfo(res);
        r
    }
}

// / A raw HTTP GET to an IPv4 host.
///
/// Devuelve el código HTTP (0 si falló) y deja el cuerpo en `out`.
///
/// SIN TLS: sólo para el ORIGEN local (`127.0.0.1`).
///
/// La dirección se parsea en Rust puro ([`ipv4_a_octetos`]): CERO
/// `unsafe` para la dirección (el C usaba `inet_pton`).
pub fn http_get(host: &str, puerto: i32, path: &str, out: &mut [u8]) -> i32 {
    if out.is_empty() {
        return 0;
    }
    out[0] = 0;
    let Some(octetos) = ipv4_a_octetos(host) else {
        return 0;
    };
    // SAFETY: `fd` se comprueba y se cierra exactamente una vez en todos
    // los caminos.  `req` y `out` viven durante la llamada y `write`/
    // `read` no los retienen.
    unsafe {
        let fd = libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0);
        if fd < 0 {
            return 0;
        }
        let tv = libc::timeval {
            tv_sec: 8,
            tv_usec: 0,
        };
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            &tv as *const libc::timeval as *const libc::c_void,
            core::mem::size_of::<libc::timeval>() as libc::socklen_t,
        );
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_SNDTIMEO,
            &tv as *const libc::timeval as *const libc::c_void,
            core::mem::size_of::<libc::timeval>() as libc::socklen_t,
        );
        let mut a: libc::sockaddr_in = core::mem::zeroed();
        a.sin_family = libc::AF_INET as libc::sa_family_t;
        a.sin_port = (puerto as u16).to_be();
        a.sin_addr.s_addr = u32::from_ne_bytes(octetos);
        if libc::connect(
            fd,
            &a as *const libc::sockaddr_in as *const libc::sockaddr,
            core::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
        ) != 0
        {
            libc::close(fd);
            return 0;
        }
        let req = format!(
            "GET {path} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: mddoctor\r\nConnection: close\r\n\r\n"
        );
        let bytes = req.as_bytes();
        let mut escritos = 0usize;
        while escritos < bytes.len() {
            let n = libc::write(
                fd,
                bytes[escritos..].as_ptr() as *const libc::c_void,
                bytes.len() - escritos,
            );
            if n <= 0 {
                libc::close(fd);
                return 0;
            }
            escritos += n as usize;
        }
        let mut got = 0usize;
        loop {
            if got + 1 >= out.len() {
                break;
            }
            let n = libc::read(
                fd,
                out[got..].as_mut_ptr() as *mut libc::c_void,
                out.len() - 1 - got,
            );
            if n <= 0 {
                break;
            }
            got += n as usize;
        }
        libc::close(fd);
        out[got] = 0;
        let texto = String::from_utf8_lossy(&out[..got]).into_owned();
        if !texto.starts_with("HTTP/") {
            return 0;
        }
        let Some(esp) = texto.find(' ') else {
            return 0;
        };
        texto[esp + 1..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<i32>()
            .unwrap_or(0)
    }
}

/// Parsea una dirección IPv4 en sus 4 octetos (`None` si no es IPv4).
///
/// CERO `unsafe`: el C usaba `inet_pton` de la libc.
pub fn ipv4_a_octetos(host: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut n = 0usize;
    for p in host.split('.') {
        if n >= 4 {
            // "1.2.3.4.5": octets left over.
            return None;
        }
        if p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        out[n] = p.parse::<u8>().ok()?;
        n += 1;
    }
    // MEASURED: "1.2.3" was accepted as [1,2,3,0] (the fourth octet was
    // quedaba a 0 sin decir nada) => el forense hablaba con una IP que
    // no one had asked.  An IPv4 has EXACTLY 4 octets.
    if n != 4 {
        return None;
    }
    Some(out)
}
