//! **SYSTEM BOUNDARY**: **all** `unsafe` code in the crate lives here.
//!
//! WHY A BOUNDARY MODULE
//! ---------------------------
//! `unsafe` is checked by human eyes, not by the compiler: an
//! `unsafe` lost in a logic module is impossible to audit. That is why
//! this module is the **only** gateway to the system: **100% safe** API
//! above, **minimal and justified** `unsafe` below, and every block with its
//! `# Safety` comment next to it.
//!
//! RULES OF THIS MODULE
//! ----------------------
//! * Every `unsafe` goes inside an explicit `unsafe { }` block.
//! * Every block carries its `// Safety:` comment with the invariant.
//! * No `transmute`: pointers are converted by reading bytes
//! (`u32::from_ne_bytes`), never rewriting memory.
//! * No raw pointers in the API: the API uses `&Path`, `&str`,
//!   `&[u8]`, `RawFd`, and custom types.
//! * **No infinite waits**: `poll` always has a timeout.
//! * **Typed** errors (`Error`), never `unwrap()`.
//!
//! WHAT'S HERE (what the rest of the crate needs)
//! ---------------------------------------------------
//! * [`Inotify`]: event-driven file watching (0 polling).
//! * [`crear_fifo`] / [`abrir_fifo_rdwr`]: the shim bridge.
//! * [`esperar_legible`]: `poll` with timeout (never blocks forever).
//! * [`inet_pton`]: **library** IP conversion, not hand-rolled.
//! * [`c_str`]: `CStr::from_bytes_with_nul` + `Option` (no dangling
//!   raw pointers).
//! * [`enviar_senal`], [`proceso_vivo`], [`matar_grupo`]: signals.
//! * [`bloquear_exclusivo`], [`desbloquear`]: `flock`.
//! * [`espacio_libre`]: `statvfs`.
//! * [`ticks_por_segundo`], [`hora_local`], [`bajar_prioridad`]: system queries.
//! * [`ipv4_locales`]: `getifaddrs` (local network, no internet).
//! * [`ioctl`], [`ptrace`], [`esperar_hijo`]: the three that have no
//!   wrapper in `std`.

use std::ffi::CString;
use std::fmt;
use std::io;
use std::os::unix::io::{AsRawFd, FromRawFd, RawFd};
use std::path::Path;

// `inet_pton` from libc.
//
// MEASURED (2026-11-30): the `libc` 0.2.191 crate (pinned in `Cargo.lock`)
// **does not** expose `inet_pton` on any platform, so it is declared here
// with its exact POSIX signature. It is not a hand-rolled reimplementation:
// reference is still the system's `inet_pton`, which is what
// guarantees the "non-hand-rolled parsing" criterion of the module.
//
// MEASURED (2026-11-30, 2nd pass): this is a normal comment (`//`) and not
// a doc comment (`///`) because rustdoc generates nothing for an `extern`
// block => with `///` the compiler warns (`unused_doc_comments`) on EVERY
// crate build.
extern "C" {
    /// POSIX.1-2008 `inet_pton`: writes the binary IPv4 into `dst`.
    ///
    /// MEASURED (2026-11-30): named `inet_pton_c` (not `inet_pton`) because
    /// This module already has a PUBLIC function `inet_pton` (the one above) and
    /// in Rust the two names cannot coexist in the same scope.
    fn inet_pton_c(
        af: libc::c_int,
        src: *const libc::c_char,
        dst: *mut libc::c_void,
    ) -> libc::c_int;
}

/// Samsung NPU FFI (NNAPI).
///
/// It lives here because it is pure `unsafe` (pointers to the library
/// manufacturer): outside the border, the rest of the crate speaks with these
/// functions through its secure API.
pub mod nnapi;

// MEASURED (2026-11-30, root unification): loading libraries
// dynamic libraries (`dlopen`/`dlsym`) with `libloading` and CPU affinity. The
// function pointer `transmute` disappears from the crate: encapsulated by
// `libloading` with its invariant.
pub mod ffi;

/// The dynamic library and CPU affinity, re-exported so that it can be
/// use them like `crate::sys::DynLib` (used by `npu_bridge.rs`).
pub use ffi::{set_affinity_cores, DynLib};

/// **Memory and registers of another process** (`ptrace`).
///
/// Lives here because it is truly `unsafe` (pointers that the kernel validates
/// against the target process ABI). The API above is 100% safe.
pub mod proc;

/// **Zombie reaper** for the current process (only `waitpid` with a specific
/// pid and `WNOHANG`; never `waitpid(-1)`, which would steal the exit
/// status of an in-flight `wait`).
pub mod reaper;

/// **Memory reservation** for the daemon (`mlock`): N real, non-swappable
/// MB so that the API and channel post never run out
/// of memory.
pub mod memoria;

/// **Crate file semantics**: `O_EXCL`/`O_NOFOLLOW`/`O_CLOEXEC`,
/// mode 0600, atomic writes, and typed errors.
///
/// A single source of truth for the entire crate: no one opens a file
/// "their own way".
pub mod ficheros;

pub use ficheros::{
    abrir_para_escribir_sin_seguir, abrir_sin_seguir_enlaces, crear_directorio_privado,
    crear_exclusivo, crear_exclusivo_privado, eliminar_si_existe, endurecer_fichero,
    es_enlace_simbolico, escribir_atomico, escribir_atomico_con_modo, existe, leer_texto_con_tope,
    sincronizar,
};
/// Re-exported for use as `crate::sys::{Memoria, ViaMemoria, ...}`.
pub use proc::{
    escribir_registros, esperar_parado, leer_registros, Memoria, Registros, ViaMemoria,
};

// MEASURED (2026-11-30, root unification): the zstd wrapper NO longer lives
// here. The FFI (`dlopen`/`dlsym` of `libzstd`, 10 `unsafe` blocks) was
// removed: the `zstd` crate (0.13) is already a normal dependency of
// `megadaemon-core`, its `zstd-sys` compiles EMBEDDED zstd C and
// STATICALLY LINKS it (also on ARM64) => the `crate::zstd` module talks to
// the crate's SAFE API and has ZERO `unsafe` (and no `transmute`).
// Furthermore `zstd::bulk::decompress` is *streaming* capped, whereas the FFI
// allocated `max_salida` bytes UPFRONT (256 MiB per call with Swift).

/// Typed boundary error.
#[derive(Debug)]
pub enum Error {
    /// A system call failed.
    Sys {
        /// The call that failed (for the message).
        operacion: &'static str,
        /// The system error.
        causa: io::Error,
    },
    /// Path could not be converted to CString (interior NUL).
    Ruta {
        /// The path (or its name) that could not be converted.
        texto: String,
        /// The specific error.
        causa: std::ffi::NulError,
    },
    /// The text did not have the final NUL required by C.
    SinNul {
        /// The text that was passed.
        texto: String,
    },
    /// IP could not be converted.
    Ip {
        /// The IP that was passed.
        texto: String,
    },
    /// The path is a symbolic link: it is **never** followed.
    ///
    /// MEASURED (2026-11-30): the kernel reports this case in two ways
    /// depending on the call (`EEXIST` when creating with `O_EXCL`, `ELOOP` when
    /// opening with `O_NOFOLLOW`). Here it is **unified**: the caller always
    /// receives the same diagnosis, regardless of the syscall.
    Inseguro {
        /// Why is the route considered unsafe.
        motivo: String,
    },
    /// The read content is not valid UTF-8.
    NoUtf8 {
        /// The path of the read file.
        ruta: String,
    },
}

impl Error {
    /// Constructs the error from a system call.
    fn sys(operacion: &'static str) -> Error {
        Error::Sys {
            operacion,
            causa: io::Error::last_os_error(),
        }
    }

    /// The system cause, if the error came from a system call.
    ///
    /// Allows the caller to compose their own message without duplicating
    /// the name of the operation.
    pub fn causa(&self) -> Option<&io::Error> {
        match self {
            Error::Sys { causa, .. } => Some(causa),
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Sys { operacion, causa } => {
                write!(f, "{operacion}: {causa}")
            }
            Error::Ruta { texto, causa } => {
                write!(f, "no se pudo convertir la ruta {texto:?} para C: {causa}")
            }
            Error::SinNul { texto } => {
                write!(f, "falta el NUL final en {texto:?}")
            }
            Error::Ip { texto } => {
                write!(f, "IP invalida: {texto:?}")
            }
            Error::Inseguro { motivo } => {
                write!(f, "ruta insegura: {motivo}")
            }
            Error::NoUtf8 { ruta } => {
                write!(f, "{ruta}: el contenido no es UTF-8 valido")
            }
        }
    }
}

impl std::error::Error for Error {}

/// Boundary result type.
pub type Result<T> = std::result::Result<T, Error>;

/// Converts text to `CString` (with trailing NUL) without dangling pointers.
fn c_string(texto: &str) -> Result<CString> {
    CString::new(texto).map_err(|causa| Error::Ruta {
        texto: texto.to_string(),
        causa,
    })
}

/// Converts bytes to `&CStr` requiring a trailing NUL (`None` if missing).
///
/// Replaces raw pointers: the caller cannot read outside the
/// buffer or forget the NUL.
pub fn c_str(bytes: &[u8]) -> Option<&std::ffi::CStr> {
    std::ffi::CStr::from_bytes_with_nul(bytes).ok()
}

/// Converts an IPv4 string to its 4 bytes **via the library** (`inet_pton`).
///
/// No hand-rolled parsing: `inet_pton` is the reference and has no weird
/// edge-case modes.
pub fn inet_pton(ip: &str) -> Result<[u8; 4]> {
    let c = c_string(ip)?;
    let mut out = [0u8; 4];
    // Safety: `c` is a valid CString (trailing NUL guaranteed) and `out` is 4
    // writable bytes, which is exactly what inet_pton(AF_INET) asks for.
    let rc = unsafe {
        inet_pton_c(
            libc::AF_INET,
            c.as_ptr(),
            out.as_mut_ptr() as *mut libc::c_void,
        )
    };
    if rc != 1 {
        return Err(Error::Ip {
            texto: ip.to_string(),
        });
    }
    Ok(out)
}

/// `poll` with **timeout**: never waits forever.
///
/// `true` if the descriptor has data (or closed), `false` if it timed
/// out.
pub fn esperar_legible(fd: RawFd, timeout_ms: i32) -> Result<bool> {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // Safety: `pfd` is a valid entry and `poll` only reads it; the fd belongs to the
    // caller and remains open during the call.
    let rc = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
    if rc < 0 {
        return Err(Error::sys("poll"));
    }
    Ok(rc > 0 && (pfd.revents & libc::POLLIN) != 0)
}

/// Creates a FIFO (named queue) on the given path.
///
/// `O_EXCL` does not apply here (`mkfifo` fails if it already exists => caller decides).
pub fn crear_fifo(ruta: &Path) -> Result<()> {
    let c = c_string(&ruta.to_string_lossy())?;
    // Safety: `c` is a CString (trailing NUL guaranteed) and 0o666 are the
    // requested permissions; mkfifo does not touch process memory.
    let rc = unsafe { libc::mkfifo(c.as_ptr(), 0o666) };
    if rc != 0 {
        return Err(Error::sys("mkfifo"));
    }
    Ok(())
}

/// Opens the FIFO for reading **and** writing.
///
/// Opening it on both sides avoids the classic blocking of opening a FIFO only
/// for reading when there is no writer, and prevents `read` from returning EOF when
/// the writer closes => the reader can stay blocked waiting for the
/// next event.
///
/// `O_CLOEXEC` (inherited by default from `std`) and `O_NOFOLLOW` (set by this
/// module): the FIFO cannot be a symbolic link.
pub fn abrir_fifo_rdwr(ruta: &Path) -> Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let fichero = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(ruta)
        .map_err(|causa| Error::Sys {
            operacion: "open",
            causa,
        })?;
    Ok(fichero)
}

/// inotify event mask used by the file watcher.
///
/// `IN_MOVED_TO` (file renamed inside the directory: the real event
/// from `AtomicFile`), `IN_CREATE`, `IN_CLOSE_WRITE`, and `IN_MODIFY`.
pub fn mascara_inotify() -> u32 {
    libc::IN_MOVED_TO | libc::IN_CREATE | libc::IN_CLOSE_WRITE | libc::IN_MODIFY
}

/// An inotify event (read from buffer **without** reinterpreting memory).
#[derive(Clone, Debug, PartialEq)]
pub struct Evento {
    /// The watch descriptor.
    pub watch: i32,
    /// The mask of the event.
    pub mask: u32,
    /// The name of the file (empty if the event does not have a name).
    pub nombre: String,
}

/// Event-driven file watcher.
///
/// Wraps an `inotify` descriptor and hides **all** its `unsafe` from the rest
/// of the crate.
#[derive(Debug)]
pub struct Inotify {
    fd: RawFd,
}

impl Inotify {
    /// Opens an inotify descriptor (`IN_CLOEXEC`).
    pub fn new() -> Result<Self> {
        // Safety: `inotify_init1` takes no pointers or process memory:
        // it just creates a fd (or returns -1).
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(Error::sys("inotify_init1"));
        }
        Ok(Inotify { fd })
    }

    /// Watches a **directory** (`AtomicFile` events arrive there: the
    /// file is renamed within the directory).
    pub fn add_watch(&self, directorio: &Path, mask: u32) -> Result<i32> {
        let c = c_string(&directorio.to_string_lossy())?;
        // Safety: `c` is a CString (trailing NUL) and `mask` are inotify
        // flags; `self.fd` is valid and remains open.
        let wd = unsafe { libc::inotify_add_watch(self.fd, c.as_ptr(), mask) };
        if wd < 0 {
            return Err(Error::sys("inotify_add_watch"));
        }
        Ok(wd)
    }

    /// Waits (with **timeout**) and returns pending events.
    ///
    /// With `timeout_ms <= 0` it returns immediately: the watcher loop
    /// calls with 500 ms to be able to stop quickly.
    pub fn read_events(&self, timeout_ms: i32) -> Result<Vec<Evento>> {
        if !esperar_legible(self.fd, timeout_ms)? {
            return Ok(Vec::new());
        }
        let mut buf = vec![0u8; 8192];
        // Safety: `buf` is 8192 bytes and the kernel writes at most
        // `buf.len()` bytes; the fd is valid. The cast cannot overflow because
        // `buf` is a live slice during the call.
        let n = unsafe { libc::read(self.fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if n < 0 {
            return Err(Error::sys("read(inotify)"));
        }
        if n == 0 {
            return Ok(Vec::new());
        }
        Ok(parse_eventos(&buf[..n as usize]))
    }
}

impl Drop for Inotify {
    fn drop(&mut self) {
        // Safety: `self.fd` is a valid descriptor that nobody else will
        // close (owned solely by this `Inotify`) and is not used after drop.
        unsafe {
            libc::close(self.fd);
        }
    }
}

/// Reads a native `u32` at the given offset.
///
/// MEASURED (2026-11-30): the previous code did
/// `u32::from_ne_bytes(buf[off..off + 4].try_into())`, which **does not compile**:
/// `try_into()` returns `Result<[u8; 4], _>` and `from_ne_bytes` expects
/// `[u8; 4]`. Here the `Result` is unwrapped explicitly.
fn leer_u32(buf: &[u8], off: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_ne_bytes(bytes))
}

/// Converts the inotify buffer into events.
///
/// Fields are read **as bytes** (`u32::from_ne_bytes`), without
/// `transmute` or `ptr::read`: the kernel writes a stable format
/// (`wd`, `mask`, `cookie`, `len`, name) and we only interpret bytes here.
fn parse_eventos(buf: &[u8]) -> Vec<Evento> {
    const CABECERA: usize = 16; // wd(4) + mask(4) + cookie(4) + len(4)
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + CABECERA <= buf.len() {
        let (Some(wd), Some(mask), Some(_cookie), Some(len)) = (
            leer_u32(buf, off),
            leer_u32(buf, off + 4),
            leer_u32(buf, off + 8),
            leer_u32(buf, off + 12),
        ) else {
            break;
        };
        let len = len as usize;
        let ini_nombre = off + CABECERA;
        let fin_nombre = ini_nombre.saturating_add(len).min(buf.len());
        let nombre = if ini_nombre < fin_nombre {
            let bruto = &buf[ini_nombre..fin_nombre];
            let corte = bruto.iter().position(|b| *b == 0).unwrap_or(bruto.len());
            String::from_utf8_lossy(&bruto[..corte]).into_owned()
        } else {
            String::new()
        };
        out.push(Evento {
            watch: wd as i32,
            mask,
            nombre,
        });
        off = ini_nombre + len;
        if len == 0 {
            // Unnamed Event: The next one starts right here.
            off = off.max(off);
        }
    }
    out
}

// ========================================================================= //
// PROCESSES AND SIGNALS
// ========================================================================= //

/// Send a signal to a process.
///
/// Same contract as raw `kill`: `false` if the process does not exist or
/// the system rejects the signal. The caller only needs to know if it arrived.
pub fn enviar_senal(pid: i32, senal: i32) -> bool {
    // Safety: `kill` takes no pointers or process memory: only a pid
    // and a signal number. An invalid pid causes the system to return an
    // error; it cannot touch this process's memory.
    unsafe { libc::kill(pid, senal) == 0 }
}

/// `true` if the process exists.
///
/// Fail-closed: if the kernel responds `EPERM` (exists but belongs to another
/// user) it counts as **alive**; it is only considered dead when the kernel
/// says it does not exist.
pub fn proceso_vivo(pid: i32) -> bool {
    // Safety: signal 0 only consults: it does not deliver any signal to the process.
    let rc = unsafe { libc::kill(pid, 0) };
    if rc == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Kills the process **group** and the leader process.
///
/// Killing the group avoids leaving orphan processes (javas, etc.).
pub fn matar_grupo(pid: i32) -> bool {
    // Safety: `kill` takes no pointers: a negative pid signals the process
    // group. If the group does not exist, the system returns an error and
    // nothing happens.
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
        libc::kill(pid, libc::SIGKILL) == 0
    }
}

/// Real UID of the process.
pub fn uid_actual() -> u32 {
    // Safety: `getuid` takes no arguments or pointers: returns an integer.
    unsafe { libc::getuid() }
}

/// Effective UID of the process.
pub fn euid_actual() -> u32 {
    // Safety: `geteuid` takes no arguments or pointers.
    unsafe { libc::geteuid() }
}

/// `true` if the process runs as root.
pub fn es_root() -> bool {
    // Safety: `geteuid` takes no arguments or pointers.
    unsafe { libc::geteuid() == 0 }
}

// ========================================================================= //
// FILES, LOCKS, AND SPACE
// ========================================================================= //

/// Exclusive lock (blocker) on the descriptor.
pub fn bloquear_exclusivo(f: &std::fs::File) -> Result<()> {
    // Safety: `flock` only changes the lock state of the descriptor; the
    // descriptor remains open and alive during the call (guaranteed by the
    // `&File`) and is unique.
    let rc = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };
    if rc != 0 {
        return Err(Error::sys("flock"));
    }
    Ok(())
}

/// Exclusive lock **without** blocking: `Ok(false)` if another process has it.
pub fn bloquear_exclusivo_no_bloqueante(f: &std::fs::File) -> Result<bool> {
    // Safety: same as `bloquear_exclusivo`: `flock` only touches the descriptor's
    // descriptor, which remains alive during the call.
    let rc = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let err = io::Error::last_os_error();
        // EWOULDBLOCK: the lock is held by another process ⇒ it is not a failure.
        if err.raw_os_error() == Some(libc::EWOULDBLOCK) {
            return Ok(false);
        }
        return Err(Error::Sys {
            operacion: "flock",
            causa: err,
        });
    }
    Ok(true)
}

/// Releases the lock.
///
/// Errors are ignored on purpose: called from `Drop`, where there is no
/// site to return them and the closure of the descriptor resolves them the same.
pub fn desbloquear(f: &std::fs::File) {
    // Safety: `flock` only changes the lock state of the descriptor, which
    // remains alive during the call.
    unsafe {
        libc::flock(f.as_raw_fd(), libc::LOCK_UN);
    }
}

/// Free space in path (bytes), such as `statvfs`.
///
/// On mobile `/` is the system partition (read-only): for the raw
/// dump what matters is where `/data` lives.
pub fn espacio_libre(ruta: &Path) -> Result<u64> {
    let c = c_string(&ruta.to_string_lossy())?;
    // Safety: `st` is a `statvfs` (all fields set to zero is a value
    // representable) and `statvfs` only writes to it; `c` is a CString with
    // trailing NUL.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if rc != 0 {
        return Err(Error::sys("statvfs"));
    }
    Ok((st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
}

/// Clock ticks per second (`sysconf`).
pub fn ticks_por_segundo() -> Result<f64> {
    // Safety: `sysconf` takes no pointers: returns an integer (or -1).
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if hz <= 0 {
        return Err(Error::sys("sysconf(_SC_CLK_TCK)"));
    }
    Ok(hz as f64)
}

/// Broken-down local time of a Unix instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoraLocal {
    /// Year (e.g. 2026).
    pub anio: i32,
    /// Month (1..=12).
    pub mes: u32,
    /// Day of month (1..=31).
    pub dia: u32,
    /// Hour (0..=23).
    pub hora: u32,
    /// Minute (0..=59).
    pub minuto: u32,
    /// Second (0..=59).
    pub segundo: u32,
    /// Day of week (0 = Sunday).
    pub dia_semana: u32,
}

/// Local time (`localtime_r`) of a Unix instant.
///
/// `localtime_r` (and not `localtime`) because it fills a caller buffer: it is
/// the thread-safe variant.
pub fn hora_local(epoch: i64) -> Result<HoraLocal> {
    let t: libc::time_t = epoch as libc::time_t;
    // Safety: `tm` is a `tm` (all fields set to zero is a value
    // representable) and `localtime_r` writes into it and returns that same
    // buffer (or null on failure).
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let p = unsafe { libc::localtime_r(&t, &mut tm) };
    if p.is_null() {
        return Err(Error::sys("localtime_r"));
    }
    Ok(HoraLocal {
        anio: tm.tm_year as i32 + 1900,
        mes: tm.tm_mon as u32 + 1,
        dia: tm.tm_mday as u32,
        hora: tm.tm_hour as u32,
        minuto: tm.tm_min as u32,
        segundo: tm.tm_sec as u32,
        dia_semana: tm.tm_wday as u32,
    })
}

/// Result of lowering the priority of the process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prioridad {
    /// CPU priority (`nice`) was applied.
    pub nice_ok: bool,
    /// I/O priority (`ioprio_set`) was applied.
    pub ionice_ok: bool,
    /// This architecture has `ioprio_set` (where it does not, it is not attempted).
    pub ionice_soportado: bool,
}

/// Lowers the priority of the current process: CPU (`nice`) and I/O (`ioprio_set`).
///
/// MEASURED (2026-11-22, on mobile): the syscall number of `ioprio_set`
/// changes with architecture (AArch64:28; x86_64:251).  with the number
/// wrong the syscall failed and the I/O priority was **never** lowered.
pub fn bajar_prioridad(nice: i32, clase_ionice: u8) -> Result<Prioridad> {
    // Safety: `setpriority` takes no pointers: only a priority and an id.
    let nice_ok = unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, nice) } == 0;

    #[cfg(target_arch = "aarch64")]
    const SYS_IOPRIO_SET: libc::c_long = 28;
    #[cfg(target_arch = "x86_64")]
    const SYS_IOPRIO_SET: libc::c_long = 251;
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    const SYS_IOPRIO_SET: libc::c_long = -1;

    let mut ionice_ok = false;
    if SYS_IOPRIO_SET > 0 {
        let clase = (clase_ionice as i32).clamp(0, 3);
        // `data=4`: low priority within the class.
        let prio = (clase << 13) | 4;
        // Safety: `syscall` with scalar arguments: no pointers or
        // process memory involved.
        ionice_ok = unsafe { libc::syscall(SYS_IOPRIO_SET, 1i32, 0i32, prio) } == 0;
    }
    Ok(Prioridad {
        nice_ok,
        ionice_ok,
        ionice_soportado: SYS_IOPRIO_SET > 0,
    })
}

/// Opens the FIFO for reading **and** writing, in **blocking** mode.
///
/// Opened with `O_NONBLOCK` and cleared afterward (as the original code
/// did): without that flag, opening a read-only FIFO blocks waiting
/// for a writer. `O_CLOEXEC` and `O_NOFOLLOW` prevent fd inheritance
/// by children and ensure the path is not a symbolic link.
pub fn abrir_fifo_bloqueante(ruta: &Path) -> Result<std::fs::File> {
    let c = c_string(&ruta.to_string_lossy())?;
    // Safety: `c` is a CString (trailing NUL guaranteed) and the flags are the
    // requested ones; `open` returns an fd or -1.
    let fd = unsafe {
        libc::open(
            c.as_ptr(),
            libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC | libc::O_NOFOLLOW,
        )
    };
    if fd < 0 {
        return Err(Error::sys("open"));
    }
    // The O_NONBLOCK is removed: from here on the `read` blocks (the same as
    // before this refactor).
    // Safety: `fcntl` only changes the flags of the descriptor, which is still alive.
    unsafe {
        libc::fcntl(fd, libc::F_SETFL, 0);
    }
    // Safety: `fd` is a valid, freshly opened, unique descriptor; `File`
    // becomes its owner (there is no double closure).
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

// ========================================================================= //
// NETWORK
// ========================================================================= //

/// IPv4 addresses of local interfaces (without internet).
///
/// `getifaddrs` is used to not depend on the network: the mobile may have
/// `wlan0` (home network), `rmnet_data0` (mobile data), and `ap0` (hotspot) at
/// at the same time, and each one is a different entry route.
pub fn ipv4_locales() -> Result<Vec<String>> {
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
    // Safety: `getifaddrs` populates a list that must be freed with
    // `freeifaddrs`; here it is ALWAYS freed, even on error exit.
    let rc = unsafe { libc::getifaddrs(&mut ifap) };
    if rc != 0 {
        return Err(Error::sys("getifaddrs"));
    }
    let mut out: Vec<String> = Vec::new();
    let mut cur = ifap;
    while !cur.is_null() {
        // Safety: `cur` points to a valid `ifaddrs` in the list (the
        // library guarantees that the list ends in a null node) and its
        // `ifa_addr`/`ifa_next` pointers are valid as long as the list lives.
        let ifa = unsafe { &*cur };
        if !ifa.ifa_addr.is_null() {
            // Safety: `ifa_addr` points to a valid `sockaddr`; are only read
            // the first bytes to know the family.
            let sa = unsafe { &*ifa.ifa_addr };
            if sa.sa_family as i32 == libc::AF_INET {
                let flags = ifa.ifa_flags as i32;
                let up = flags & libc::IFF_UP != 0;
                let loopback = flags & libc::IFF_LOOPBACK != 0;
                if up && !loopback {
                    // Safety: the family is AF_INET, so the `sockaddr` is a
                    // `sockaddr_in` and its address can be read.
                    let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
                    // `s_addr` is in network byte order in memory.
                    let ip = std::net::Ipv4Addr::from(sin.sin_addr.s_addr.to_ne_bytes());
                    let s = ip.to_string();
                    if !out.contains(&s) {
                        out.push(s);
                    }
                }
            }
        }
        cur = ifa.ifa_next;
    }
    // Safety: `ifap` is the list returned by `getifaddrs` and is freed
    // exactly once.
    unsafe {
        libc::freeifaddrs(ifap);
    }
    Ok(out)
}

// ========================================================================= //
// IOCTL / PTRACE / WAIT
// ========================================================================= //

/// `ioctl` with buffer as bytes: There are **no** raw pointers in the API.
///
/// `datos = None` for ioctls that take no arguments.
pub fn ioctl(fd: RawFd, codigo: u32, datos: Option<&mut [u8]>) -> Result<i32> {
    ioctl_errno(fd, codigo, datos).map_err(|errno| Error::Sys {
        operacion: "ioctl",
        causa: io::Error::from_raw_os_error(errno),
    })
}

/// Raw `ioctl`: `Ok(value)` or `Err(errno)`.
///
/// For probes that need to distinguish "the driver does not exist" from "the
/// driver is alive but not responding".
pub fn ioctl_errno(
    fd: RawFd,
    codigo: u32,
    datos: Option<&mut [u8]>,
) -> std::result::Result<i32, i32> {
    let puntero = match datos {
        Some(d) => d.as_mut_ptr() as *mut libc::c_void,
        None => std::ptr::null_mut(),
    };
    // MEASURED (2026-11-30): `libc::Ioctl` is NOT the same type in all
    // platforms: on glibc it is `c_ulong` (u64) and on bionic (Android) and
    // musl it is `c_int` (i32) => passing `codigo as libc::c_ulong` compiled
    // on Linux and BROKE the ARM64/Android build (E0308: "expected `i32`,
    // found `u64`"). `libc::Ioctl` is the alias that works for all of them.
    let codigo_ioctl = codigo as libc::Ioctl;
    // Safety: the buffer (if any) is a live slice of `len()` bytes and the
    // kernel writes at most that size; the fd is from the caller and continues
    // open during the call.
    let rc = unsafe { libc::ioctl(fd, codigo_ioctl, puntero) };
    if rc < 0 {
        return Err(io::Error::last_os_error().raw_os_error().unwrap_or(0));
    }
    Ok(rc)
}

/// Opens a kernel device node (e.g. `/dev/vertex10`) for read/write.
///
/// `O_CLOEXEC` (the fd is not inherited) and `O_NOFOLLOW` (the path is not a link).
pub fn abrir_nodo(ruta: &Path, escritura: bool) -> Result<std::fs::File> {
    let c = c_string(&ruta.to_string_lossy())?;
    let modo = if escritura {
        libc::O_RDWR
    } else {
        libc::O_RDONLY
    };
    // Safety: `c` is a CString (trailing NUL guaranteed) and the flags are the
    // requested ones; `open` returns an fd or -1.
    let fd = unsafe { libc::open(c.as_ptr(), modo | libc::O_CLOEXEC | libc::O_NOFOLLOW) };
    if fd < 0 {
        return Err(Error::sys("open"));
    }
    // Safety: `fd` is a valid, freshly opened, unique descriptor; `File`
    // becomes its owner (there is no double closure).
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

/// `ptrace` with addresses and data as integers (no pointers).
pub fn ptrace(peticion: i32, pid: i32, direccion: u64, datos: u64) -> Result<i64> {
    // MEASURED (2026-11-30, libc 0.2.191): the first parameter of `ptrace` is
    // `c_uint` on **glibc** and `c_int` on **musl/Android** => with the wrong
    // wrong, the crate DOES NOT COMPILE neither on the CI (x86_64-glibc) nor on the mobile
    // (bionic).  The call is variadic: the following arguments travel
    // as pointers, which is what the ABI expects.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    let rc = unsafe {
        libc::ptrace(
            peticion as libc::c_uint,
            pid as libc::pid_t,
            direccion as *mut libc::c_void,
            datos as *mut libc::c_void,
        )
    };
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    let rc = unsafe {
        libc::ptrace(
            peticion as libc::c_int,
            pid as libc::pid_t,
            direccion as *mut libc::c_void,
            datos as *mut libc::c_void,
        )
    };
    if rc < 0 {
        return Err(Error::sys("ptrace"));
    }
    Ok(rc as i64)
}

/// Pointer to the thread's `errno`.
///
/// MEASURED (2026-11-30): Android (bionic) exposes `__errno`; glibc and musl,
/// `__errno_location`.  Using the wrong one breaks the build on mobile
/// (the CI compiles for glibc, the mobile runs with bionic).
fn errno_del_hilo() -> *mut libc::c_int {
    #[cfg(target_os = "android")]
    {
        // Safety: `__errno` returns a valid, aligned pointer to the thread's
        // `errno` (always true on Linux/Android).
        unsafe { libc::__errno() }
    }
    #[cfg(not(target_os = "android"))]
    {
        // Safety: `__errno_location` returns a valid, aligned pointer to the
        // thread's `errno` (always true on Linux/Android).
        unsafe { libc::__errno_location() }
    }
}

/// Current thread `errno`.
///
/// MEASURED (2026-11-30): the `errno` pointer is **per-thread**, and Android
/// (bionic) calls it `__errno` while glibc and musl call it
/// `__errno_location` => the difference lives HERE, at the boundary, not in every
/// module that needs to look at the error.
pub fn errno_actual() -> i32 {
    // Safety: reads the thread's `errno` (same pointer as `errno_del_hilo`).
    unsafe { *errno_del_hilo() }
}

/// Address of a symbol already loaded in the process (`dlsym` with
/// `RTLD_DEFAULT`).
///
/// MEASURED (2026-11-30, libc 0.2.191): `RTLD_DEFAULT` exists on glibc,
/// musl and on Android (b32 and b64) ⇒ the same code compiles in the CI and in the
/// mobile.  Returns `None` if the symbol is not present.
pub fn dlsym_por_defecto(nombre: &str) -> Option<u64> {
    let c = CString::new(nombre).ok()?;
    // Safety: `c` is a valid `CString` (with its trailing NUL) and `dlsym` only
    // READS the name; `RTLD_DEFAULT` is the handle of the current process.
    let p = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr()) };
    if p.is_null() {
        None
    } else {
        Some(p as u64)
    }
}

/// `ptrace` that does **not** confuse a legitimate `-1` with an error.
///
/// `PTRACE_PEEKDATA` returns the read value, which **can be `-1`**
/// => the only real error indicator is `errno`. This function sets `errno`
/// to 0 before the call and returns it afterward.
///
/// Returns `(value, errno)`: `errno == 0` => the call succeeded.
pub fn ptrace_con_errno(peticion: i32, pid: i32, direccion: u64, datos: u64) -> Result<(i64, i32)> {
    // Sets `errno` to 0 to distinguish "value was -1" from "failed".
    // Safety: `errno_del_hilo` returns a valid, aligned pointer.
    unsafe { *errno_del_hilo() = 0 };
    // MEASURED (2026-11-30, libc 0.2.191): the first parameter of `ptrace` is
    // `c_uint` on **glibc** and `c_int` on **musl/Android** => with the wrong
    // wrong, the crate DOES NOT COMPILE neither on the CI (x86_64-glibc) nor on the mobile
    // (bionic).  The call is variadic: the following arguments travel
    // as pointers, which is what the ABI expects.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    let rc = unsafe {
        libc::ptrace(
            peticion as libc::c_uint,
            pid as libc::pid_t,
            direccion as *mut libc::c_void,
            datos as *mut libc::c_void,
        )
    };
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    let rc = unsafe {
        libc::ptrace(
            peticion as libc::c_int,
            pid as libc::pid_t,
            direccion as *mut libc::c_void,
            datos as *mut libc::c_void,
        )
    };
    // Safety: read the thread's `errno` (same pointer as above).
    let errno = unsafe { *errno_del_hilo() };
    Ok((rc as i64, errno))
}

/// Waits for a child: `None` if still alive (with `no_bloqueante`).
///
/// Returns `(pid, status)`; status is decoded with
/// [`codigo_de_salida`].
pub fn esperar_hijo(pid: i32, no_bloqueante: bool) -> Result<Option<(i32, i32)>> {
    let mut status: libc::c_int = 0;
    // MEASURED (2026-11-30, libc 0.2.191): the symbol is `__WALL` (0x40000000),
    // NOT `WALL` => with `WALL` the crate does not compile.
    let flags = if no_bloqueante {
        libc::WNOHANG | libc::__WALL
    } else {
        libc::__WALL
    };
    // Safety: `status` is a valid `c_int` and `waitpid` only writes to it.
    let rc = unsafe { libc::waitpid(pid, &mut status, flags) };
    if rc < 0 {
        return Err(Error::sys("waitpid"));
    }
    if rc == 0 {
        return Ok(None);
    }
    Ok(Some((rc, status)))
}

/// Sets `errno` to 0 (to distinguish "peek returned -1" from "failed").
///
/// MEASURED (2026-11-23, CI Android): `__errno_location` is from **glibc**; on
/// Android (bionic) function is `__errno` and the `libc` crate does not expose the
/// first ⇒ E0425 and the ARM64 build (the mobile binary) did not compile.
/// Here the variant that exists on each platform is used.
///
/// Previously lived in `inject.rs` with two `unsafe` blocks (one per platform);
/// now it is at the boundary and the module using it does not touch `unsafe`.
pub fn limpiar_errno() {
    #[cfg(target_os = "android")]
    // SAFETY: `__errno` returns the valid, aligned pointer to the `errno` of the
    // thread (always true on Android/bionic).
    unsafe {
        *libc::__errno() = 0;
    }
    #[cfg(not(target_os = "android"))]
    // SAFETY: `__errno_location` returns a valid, aligned pointer to the
    // `errno` from the thread (always is in glibc/musl).
    unsafe {
        *libc::__errno_location() = 0;
    }
}

/// Address of a symbol in global space (`RTLD_DEFAULT`).
///
/// It serves to **check** that what the ELF parser of this crate says
/// matches what the real loader says: a test compares both
/// addresses. `None` if the symbol does not exist.
pub fn simbolo_global(nombre: &str) -> Option<u64> {
    let mut n = nombre.as_bytes().to_vec();
    n.push(0);
    // SAFETY: `n` is a valid NUL-terminated `[u8]` (trailing NUL guaranteed);
    // `dlsym` with `RTLD_DEFAULT` searches the global namespace and does not
    // write to process memory.
    let p = unsafe { libc::dlsym(libc::RTLD_DEFAULT, n.as_ptr() as *const libc::c_char) };
    if p.is_null() {
        None
    } else {
        Some(p as u64)
    }
}

/// Exit code of a terminated child (`None` if terminated by signal).
pub fn codigo_de_salida(status: i32) -> Option<i32> {
    if libc::WIFEXITED(status) {
        Some(libc::WEXITSTATUS(status))
    } else {
        None
    }
}
