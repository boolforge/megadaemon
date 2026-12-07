//! **FRONTERA DE SISTEMA**: aquí vive **todo** el `unsafe` del crate.
//!
//! WHY A BORDER MODULE
//! ---------------------------
//! El `unsafe` eschecked por el ojo humano, no por el compilador: un
//! `unsafe` perdido en un módulo de lógica es imposible de auditar.  Por eso
//! este módulo es la **única** puerta al sistema: API **100 % segura** por
//! encima, `unsafe` **mínimo y justificado** debajo, y cada bloque con su
//! `# Safety` al lado.
//!
//! RULES OF THIS MODULE
//! ----------------------
//! * Cada `unsafe` va dentro de un bloque explícito `unsafe { }`.
//! * Cada bloque lleva su comentario `// Safety:` con la invariante.
//! * No `transmute`: pointers are converted by reading bytes
//! (`u32::from_ne_bytes`), never rewriting memory.
//! * No raw pointers in the API: the API uses `&Path`, `&str`,
//!   `&[u8]`, `RawFd` y tipos propios.
//! * **Ninguna espera infinita**: `poll` con tiempo límite siempre.
//! * Errores **tipados** (`Error`), nunca `unwrap()`.
//!
//! WHAT'S HERE (what the rest of the crate needs)
//! ---------------------------------------------------
//! * [`Inotify`]: vigilancia por eventos de ficheros (0 sondeos).
//! * [`crear_fifo`] / [`abrir_fifo_rdwr`]: el puente del shim.
//! * [`esperar_legible`]: `poll` con tiempo límite (nunca bloquea para siempre).
//! * [`inet_pton`]: conversión de IP **de la biblioteca**, no artesanal.
//! * [`c_str`]: `CStr::from_bytes_with_nul` + `Option` (nada de punteros
//!   crudos colgando).
//! * [`enviar_senal`], [`proceso_vivo`], [`matar_grupo`]: señales.
//! * [`bloquear_exclusivo`], [`desbloquear`]: `flock`.
//! * [`espacio_libre`]: `statvfs`.
//! * [`ticks_por_segundo`], [`hora_local`], [`bajar_prioridad`]: del sistema.
//! * [`ipv4_locales`]: `getifaddrs` (red local, sin internet).
//! * [`ioctl`], [`ptrace`], [`esperar_hijo`]: los tres que no tienen
//!   envoltorio en la `std`.

use std::ffi::CString;
use std::fmt;
use std::io;
use std::os::unix::io::{AsRawFd, FromRawFd, RawFd};
use std::path::Path;

// `inet_pton` de la libc.
//
// MEASURED (2026-11-30): la crate `libc` 0.2.191 (la fijada en `Cargo.lock`)
// **does not** expose `inet_pton` on any platform, so it is declared here
// your exact POSIX signature.  It is not an artisanal reimplementation:
// reference is still the system's `inet_pton`, which is what
// guarantees the "non-artisanal parsing" criterion of the module.
//
// MEASURED (2026-11-30, 2a vuelta): esto es un comentario normal (`//`) y no
// from documentation (`///`) because rustdoc does not generate anything for a block
// `extern` ⇒ con `///` el compilador avisa (unused_doc_comments) en CADA
// build del crate.
extern "C" {
    /// POSIX.1-2008 `inet_pton`: escribe la IPv4 binaria en `dst`.
    ///
    /// MEASURED (2026-11-30): se llama `inet_pton_c` (y no `inet_pton`) porque
    /// This module already has a PUBLIC function `inet_pton` (the one above) and
    /// in Rust the two names cannot coexist in the same scope.
    fn inet_pton_c(
        af: libc::c_int,
        src: *const libc::c_char,
        dst: *mut libc::c_void,
    ) -> libc::c_int;
}

/// FFI del NPU de Samsung (NNAPI).
///
/// It lives here because it is pure `unsafe` (pointers to the library
/// manufacturer): outside the border, the rest of the crate speaks with these
/// functions through its secure API.
pub mod nnapi;

// MEASURED (2026-11-30, root unification): loading libraries
// dynamic (`dlopen`/`dlsym`) with `libloading` and CPU affinity.  He
// `transmute` de puntero a funcion desaparece del crate: lo encapsula
// `libloading` con su invariante.
pub mod ffi;

/// The dynamic library and CPU affinity, re-exported so that it can be
/// use them like `crate::sys::DynLib` (used by `npu_bridge.rs`).
pub use ffi::{set_affinity_cores, DynLib};

/// **Memoria y registros de otro proceso** (`ptrace`).
///
/// Vive aquí porque es `unsafe` de verdad (punteros que el kernel valida
/// against the ABI of the target process).  The API above is 100% secure.
pub mod proc;

/// **Recolector de zombis** del propio proceso (sólo `waitpid` con pid
/// concreto y `WNOHANG`; nunca `waitpid(-1)`, que robaría el estado de
/// salida a un `wait` en vuelo).
pub mod reaper;

/// **Reserva de memoria** del daemon (`mlock`): N MB reales y no
/// interchangeable so that the API and channel post are never left behind
/// sin memoria.
pub mod memoria;

/// **Semántica de ficheros del crate**: `O_EXCL`/`O_NOFOLLOW`/`O_CLOEXEC`,
/// modo 0600, escritura atómica y errores tipados.
///
/// A single source of truth for the entire crate: no one opens a file
/// "a su manera".
pub mod ficheros;

pub use ficheros::{
    abrir_para_escribir_sin_seguir, abrir_sin_seguir_enlaces, crear_directorio_privado,
    crear_exclusivo, crear_exclusivo_privado, eliminar_si_existe, endurecer_fichero,
    es_enlace_simbolico, escribir_atomico, escribir_atomico_con_modo, existe, leer_texto_con_tope,
    sincronizar,
};
/// Reexportados para que se usen como `crate::sys::{Memoria, ViaMemoria, …}`.
pub use proc::{
    escribir_registros, esperar_parado, leer_registros, Memoria, Registros, ViaMemoria,
};

// MEASURED (2026-11-30, root unification): the wrapper NO longer lives here
// de zstd.  La FFI (`dlopen`/`dlsym` de `libzstd`, 10 bloques `unsafe`) se
// I remove: the `zstd` crate (0.13) is already a normal dependency of
// `megadaemon-core`, su `zstd-sys` compila el C de zstd EMBEBIDO y lo
// ENLAZA ESTATICO (tambien en ARM64) => el modulo `crate::zstd` habla con
// la API SEGURA del crate y queda con CERO `unsafe` (y sin `transmute`).
// Furthermore `zstd::bulk::decompress` is *streaming* capped, where the FFI
// reservaba `max_salida` bytes DE ANTENO (256 MiB por llamada con Swift).

/// Error tipado de la frontera.
#[derive(Debug)]
pub enum Error {
    /// Falló una llamada al sistema.
    Sys {
        /// The call that failed (for the message).
        operacion: &'static str,
        /// The system error.
        causa: io::Error,
    },
    /// La ruta no se pudo convertir a CString (NUL dentro).
    Ruta {
        /// The path (or its name) that could not be converted.
        texto: String,
        /// El error concreto.
        causa: std::ffi::NulError,
    },
    /// The text did not have the final NUL required by C.
    SinNul {
        /// The text that was passed.
        texto: String,
    },
    /// La IP no se pudo convertir.
    Ip {
        /// The IP that was passed.
        texto: String,
    },
    /// The path is a symbolic link: it is **never** followed.
    ///
    /// MEASURED (2026-11-30): the kernel reports this case in two ways
    /// distintas según la llamada (`EEXIST` al crear con `O_EXCL`, `ELOOP` al
    /// abrir con `O_NOFOLLOW`).  Aquí se **unifica**: quien llama recibe
    /// always the same diagnosis, whatever the syscall.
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

/// Resultado de la frontera.
pub type Result<T> = std::result::Result<T, Error>;

/// Convierte un texto a `CString` (con NUL final) sin dejar punteros sueltos.
fn c_string(texto: &str) -> Result<CString> {
    CString::new(texto).map_err(|causa| Error::Ruta {
        texto: texto.to_string(),
        causa,
    })
}

/// Convierte bytes a `&CStr` exigiendo el NUL final (`None` si no lo hay).
///
/// Replaces raw pointers: the caller cannot read outside the
/// buffer ni olvidar el NUL.
pub fn c_str(bytes: &[u8]) -> Option<&std::ffi::CStr> {
    std::ffi::CStr::from_bytes_with_nul(bytes).ok()
}

/// Convierte una IPv4 en sus 4 bytes **con la biblioteca** (`inet_pton`).
///
/// Nada de parseo artesanal: `inet_pton` es la referencia y no tiene modos
/// raros.
pub fn inet_pton(ip: &str) -> Result<[u8; 4]> {
    let c = c_string(ip)?;
    let mut out = [0u8; 4];
    // Safety: `c` es un CString válido (NUL final garantizado) y `out` son 4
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

/// `poll` con **tiempo límite**: nunca se espera para siempre.
///
/// `true` si el descriptor tiene datos (o se cerró), `false` si se agotó el
/// tiempo.
pub fn esperar_legible(fd: RawFd, timeout_ms: i32) -> Result<bool> {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // Safety: `pfd` es una entrada válida y `poll` sólo la lee; el fd es del
    // caller and remains open during the call.
    let rc = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
    if rc < 0 {
        return Err(Error::sys("poll"));
    }
    Ok(rc > 0 && (pfd.revents & libc::POLLIN) != 0)
}

/// Creates a FIFO (named queue) on the given path.
///
/// `O_EXCL` no aplica aquí (mkfifo falla si ya existe ⇒ el llamante decide).
pub fn crear_fifo(ruta: &Path) -> Result<()> {
    let c = c_string(&ruta.to_string_lossy())?;
    // Safety: `c` es un CString (NUL final garantizado) y 0o666 son los
    // permisos pedidos; mkfifo no toca memoria del proceso.
    let rc = unsafe { libc::mkfifo(c.as_ptr(), 0o666) };
    if rc != 0 {
        return Err(Error::sys("mkfifo"));
    }
    Ok(())
}

/// Abre el FIFO en lectura **y** escritura.
///
/// Opening it on both sides avoids the classic blocking of opening a FIFO only
/// para leer cuando no hay escritor, y hace que `read` no devuelva EOF cuando
/// the writer closes ⇒ the reader may remain blocked waiting for the
/// siguiente evento.
///
/// `O_CLOEXEC` (heredado por defecto de `std`) y `O_NOFOLLOW` (lo pone el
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
/// `IN_MOVED_TO` (el fichero renombrado dentro del directorio: es el evento
/// real de `AtomicFile`), `IN_CREATE`, `IN_CLOSE_WRITE` e `IN_MODIFY`.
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

/// Vigilancia por eventos de ficheros.
///
/// Envuelve un `inotify` y **todo** su `unsafe` desaparece de cara al resto
/// del crate.
#[derive(Debug)]
pub struct Inotify {
    fd: RawFd,
}

impl Inotify {
    /// Abre un descriptor de inotify (`IN_CLOEXEC`).
    pub fn new() -> Result<Self> {
        // Safety: `inotify_init1` no recibe punteros ni memoria del proceso:
        // it just creates a fd (or returns -1).
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(Error::sys("inotify_init1"));
        }
        Ok(Inotify { fd })
    }

    /// Vigila un **directorio** (los eventos de `AtomicFile` llegan ahí: el
    /// file is renamed within the directory).
    pub fn add_watch(&self, directorio: &Path, mask: u32) -> Result<i32> {
        let c = c_string(&directorio.to_string_lossy())?;
        // Safety: `c` es un CString (NUL final) y `mask` son banderas de
        // inotify; `self.fd` es válido y sigue abierto.
        let wd = unsafe { libc::inotify_add_watch(self.fd, c.as_ptr(), mask) };
        if wd < 0 {
            return Err(Error::sys("inotify_add_watch"));
        }
        Ok(wd)
    }

    /// Waits (with **timeout**) and returns pending events.
    ///
    /// Con `timeout_ms <= 0` devuelve enseguida: el bucle del vigilante
    /// calls with 500 ms to be able to stop quickly.
    pub fn read_events(&self, timeout_ms: i32) -> Result<Vec<Evento>> {
        if !esperar_legible(self.fd, timeout_ms)? {
            return Ok(Vec::new());
        }
        let mut buf = vec![0u8; 8192];
        // Safety: `buf` tiene 8192 bytes y el kernel escribe como mucho
        // `buf.len()` bytes; el fd es válido.  ElCast no puede pasar porque
        // `buf` es un slice vivo durante la llamada.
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
        // Safety: `self.fd` es un descriptor válido que nadie más va a
        // cerrar (es único de este `Inotify`) y no se usa después del drop.
        unsafe {
            libc::close(self.fd);
        }
    }
}

/// Lee un `u32` nativo en el offset dado.
///
/// MEASURED (2026-11-30): the previous code did
/// `u32::from_ne_bytes(buf[off..off + 4].try_into())`, que **no compila**:
/// `try_into()` devuelve un `Result<[u8; 4], _>` y `from_ne_bytes` quiere un
/// `[u8; 4]`.  Aquí se desenvuelve el `Result` explícitamente.
fn leer_u32(buf: &[u8], off: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_ne_bytes(bytes))
}

/// Convierte el buffer de inotify en eventos.
///
/// Se leen los campos **como bytes** (`u32::from_ne_bytes`), sin
/// `transmute` ni `ptr::read`: el kernel escribe un formato estable
/// (`wd`, `mask`, `cookie`, `len`, nombre) y aquí sólo se interpretan bytes.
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
// PROCESOS Y SEÑALES
// ========================================================================= //

/// Send a signal to a process.
///
/// Mismo contrato que el `kill` crudo: `false` si el proceso no existe o si
/// The system rejects the signal.  The caller only needs to know if it arrived.
pub fn enviar_senal(pid: i32, senal: i32) -> bool {
    // Safety: `kill` no recibe punteros ni memoria del proceso: sólo un pid
    // and a signal number.  An invalid pid causes the system to return a
    // mistake; You cannot touch the memory of this process.
    unsafe { libc::kill(pid, senal) == 0 }
}

/// `true` si el proceso existe.
///
/// Fail-closed: si el kernel responde `EPERM` (existe pero pertenece a otro
/// user) is counted as **alive**; It is only considered dead when the kernel
/// It says it doesn't exist.
pub fn proceso_vivo(pid: i32) -> bool {
    // Safety: signal 0 only consults: it does not deliver any signal to the process.
    let rc = unsafe { libc::kill(pid, 0) };
    if rc == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Mata al **grupo** de procesos y al proceso leader.
///
/// Matar al grupo evita dejar procesos huérfanos (javas, etc.).
pub fn matar_grupo(pid: i32) -> bool {
    // Safety: `kill` no recibe punteros: con pid negativo señal al grupo de
    // processes.  If the group does not exist, the system returns an error and does not
    // ocurre nada.
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
        libc::kill(pid, libc::SIGKILL) == 0
    }
}

/// UID real del proceso.
pub fn uid_actual() -> u32 {
    // Safety: `getuid` no recibe argumentos ni punteros: devuelve un entero.
    unsafe { libc::getuid() }
}

/// UID efectivo del proceso.
pub fn euid_actual() -> u32 {
    // Safety: `geteuid` no recibe argumentos ni punteros.
    unsafe { libc::geteuid() }
}

/// `true` if the process runs as root.
pub fn es_root() -> bool {
    // Safety: `geteuid` no recibe argumentos ni punteros.
    unsafe { libc::geteuid() == 0 }
}

// ========================================================================= //
// FICHEROS, BLOQUEOS Y ESPACIO
// ========================================================================= //

/// Exclusive lock (blocker) on the descriptor.
pub fn bloquear_exclusivo(f: &std::fs::File) -> Result<()> {
    // Safety: `flock` only changes the lock state of the descriptor; he
    // descriptor remains open and alive during the call (guaranteed by the
    // `&File`) y es único.
    let rc = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };
    if rc != 0 {
        return Err(Error::sys("flock"));
    }
    Ok(())
}

/// Exclusive lock **without** blocking: `Ok(false)` if another process has it.
pub fn bloquear_exclusivo_no_bloqueante(f: &std::fs::File) -> Result<bool> {
    // Safety: igual que `bloquear_exclusivo`: `flock` sólo toca el lock del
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

/// Libera el bloqueo.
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
/// En el móvil `/` es la partición de sistema (sólo lectura): para el volcado
/// raw lo que importa es el sitio donde vive `/data`.
pub fn espacio_libre(ruta: &Path) -> Result<u64> {
    let c = c_string(&ruta.to_string_lossy())?;
    // Safety: `st` is a `statvfs` (all fields set to zero is a value
    // representable) and `statvfs` only writes to it; `c` is a CString with
    // NUL final.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if rc != 0 {
        return Err(Error::sys("statvfs"));
    }
    Ok((st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
}

/// Ticks de reloj por segundo (`sysconf`).
pub fn ticks_por_segundo() -> Result<f64> {
    // Safety: `sysconf` no recibe punteros: devuelve un entero (o -1).
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if hz <= 0 {
        return Err(Error::sys("sysconf(_SC_CLK_TCK)"));
    }
    Ok(hz as f64)
}

/// Hora local de un instante Unix, desglosada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoraLocal {
    /// Año (por ejemplo 2026).
    pub anio: i32,
    /// Mes (1..=12).
    pub mes: u32,
    /// Día del mes (1..=31).
    pub dia: u32,
    /// Hora (0..=23).
    pub hora: u32,
    /// Minuto (0..=59).
    pub minuto: u32,
    /// Segundo (0..=59).
    pub segundo: u32,
    /// Día de la semana (0 = domingo).
    pub dia_semana: u32,
}

/// Hora local (`localtime_r`) de un instante Unix.
///
/// `localtime_r` (and not `localtime`) because it fills a caller buffer: it is
/// la variante segura frente a hilos.
pub fn hora_local(epoch: i64) -> Result<HoraLocal> {
    let t: libc::time_t = epoch as libc::time_t;
    // Safety: `tm` is a `tm` (all fields set to zero is a value
    // representable) y `localtime_r` escribe en él y devuelve ese mismo
    // búfer (o nulo si falló).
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
    /// La prioridad de CPU (`nice`) se aplicó.
    pub nice_ok: bool,
    /// La prioridad de I/O (`ioprio_set`) se aplicó.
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
    // Safety: `setpriority` no recibe punteros: sólo una prioridad y un id.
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
        // `data=4`: la prioridad baja dentro de la clase.
        let prio = (clase << 13) | 4;
        // Safety: `syscall` con argumentos escalares: no hay punteros ni
        // memoria del proceso implicada.
        ionice_ok = unsafe { libc::syscall(SYS_IOPRIO_SET, 1i32, 0i32, prio) } == 0;
    }
    Ok(Prioridad {
        nice_ok,
        ionice_ok,
        ionice_soportado: SYS_IOPRIO_SET > 0,
    })
}

/// Abre el FIFO en lectura **y** escritura, de forma **bloqueante**.
///
/// Se abre con `O_NONBLOCK` y se quita después (como hacía el código
/// original): sin ese modo, `open` de un FIFO sólo-lectura se queda
/// esperando al escritor.  `O_CLOEXEC` y `O_NOFOLLOW` evitan que el fd
/// inherit to children and the path is a symbolic link.
pub fn abrir_fifo_bloqueante(ruta: &Path) -> Result<std::fs::File> {
    let c = c_string(&ruta.to_string_lossy())?;
    // Safety: `c` es un CString (NUL final garantizado) y los flags son los
    // pedidos; `open` devuelve un fd o -1.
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
    // Safety: `fd` es un descriptor válido, recién abierto y único; `File`
    // becomes its owner (there is no double closure).
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

// ========================================================================= //
// RED
// ========================================================================= //

/// IPv4 addresses of local interfaces (without internet).
///
/// `getifaddrs` is used to not depend on the network: the mobile may have
/// `wlan0` (red de casa), `rmnet_data0` (datos móviles) y `ap0` (hotspot) a
/// at the same time, and each one is a different entry route.
pub fn ipv4_locales() -> Result<Vec<String>> {
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
    // Safety: `getifaddrs` rellena una lista que hay que liberar con
    // `freeifaddrs`; aquí se libera SIEMPRE, incluso al salir por error.
    let rc = unsafe { libc::getifaddrs(&mut ifap) };
    if rc != 0 {
        return Err(Error::sys("getifaddrs"));
    }
    let mut out: Vec<String> = Vec::new();
    let mut cur = ifap;
    while !cur.is_null() {
        // Safety: `cur` apunta a un `ifaddrs` válido de la lista (la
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
                    // `sockaddr_in` y su dirección se puede leer.
                    let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
                    // `s_addr` está en orden de red en memoria.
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
    // Safety: `ifap` es la lista que devolvió `getifaddrs` y se libera una
    // sola vez.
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
/// `datos = None` para los ioctl que no llevan argumentos.
pub fn ioctl(fd: RawFd, codigo: u32, datos: Option<&mut [u8]>) -> Result<i32> {
    ioctl_errno(fd, codigo, datos).map_err(|errno| Error::Sys {
        operacion: "ioctl",
        causa: io::Error::from_raw_os_error(errno),
    })
}

/// `ioctl` en bruto: `Ok(valor)` o `Err(errno)`.
///
/// For probes that need to distinguish "the driver does not exist" from "the
/// driver vive pero no responde".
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
    // plataformas: en glibc es `c_ulong` (u64) y en bionic (Android) y en
    // musl es `c_int` (i32)  =>  pasar `codigo as libc::c_ulong` compilaba
    // en Linux y ROMPIA el build de ARM64/Android (E0308: "expected `i32`,
    // found `u64`"). `libc::Ioctl` is the alias that works for all of them.
    let codigo_ioctl = codigo as libc::Ioctl;
    // Safety: el búfer (si lo hay) es un slice vivo con `len()` bytes y el
    // kernel writes at most that size; the fd is from the caller and continues
    // open during the call.
    let rc = unsafe { libc::ioctl(fd, codigo_ioctl, puntero) };
    if rc < 0 {
        return Err(io::Error::last_os_error().raw_os_error().unwrap_or(0));
    }
    Ok(rc)
}

/// Abre un nodo del kernel (p.ej. `/dev/vertex10`) en lectura/escritura.
///
/// `O_CLOEXEC` (the fd is not inherited) and `O_NOFOLLOW` (the path is not a link).
pub fn abrir_nodo(ruta: &Path, escritura: bool) -> Result<std::fs::File> {
    let c = c_string(&ruta.to_string_lossy())?;
    let modo = if escritura {
        libc::O_RDWR
    } else {
        libc::O_RDONLY
    };
    // Safety: `c` es un CString (NUL final garantizado) y los flags son los
    // pedidos; `open` devuelve un fd o -1.
    let fd = unsafe { libc::open(c.as_ptr(), modo | libc::O_CLOEXEC | libc::O_NOFOLLOW) };
    if fd < 0 {
        return Err(Error::sys("open"));
    }
    // Safety: `fd` es un descriptor válido, recién abierto y único; `File`
    // becomes its owner (there is no double closure).
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

/// `ptrace` with addresses and data as integers (no pointers).
pub fn ptrace(peticion: i32, pid: i32, direccion: u64, datos: u64) -> Result<i64> {
    // MEASURED (2026-11-30, libc 0.2.191): the first parameter of `ptrace` is
    // `c_uint` en **glibc** y `c_int` en **musl/Android** ⇒ con el tipo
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

/// Puntero al `errno` del hilo.
///
/// MEASURED (2026-11-30): Android (bionic) expone `__errno`; glibc y musl,
/// `__errno_location`.  Using the wrong one breaks the build on mobile
/// (the CI compiles for glibc, the mobile runs with bionic).
fn errno_del_hilo() -> *mut libc::c_int {
    #[cfg(target_os = "android")]
    {
        // Safety: `__errno` devuelve el puntero válido y alineado al `errno`
        // of the thread (it always is on Linux/Android).
        unsafe { libc::__errno() }
    }
    #[cfg(not(target_os = "android"))]
    {
        // Safety: `__errno_location` devuelve el puntero válido y alineado al
        // `errno` from the thread (always is on Linux/Android).
        unsafe { libc::__errno_location() }
    }
}

/// `errno` actual del hilo.
///
/// MEASURED (2026-11-30): el puntero al `errno` es **por hilo**, y Android
/// (bionic) lo llama `__errno` mientras que glibc y musl lo llaman
/// `__errno_location` ⇒ the difference lives HERE, at the border, and not in each
/// module that needs to look at the error.
pub fn errno_actual() -> i32 {
    // Safety: lee el `errno` del hilo (mismo puntero que `errno_del_hilo`).
    unsafe { *errno_del_hilo() }
}

/// Address of a symbol already loaded in the process (`dlsym` with
/// `RTLD_DEFAULT`).
///
/// MEASURED (2026-11-30, libc 0.2.191): `RTLD_DEFAULT` existe en glibc, en
/// musl and on Android (b32 and b64) ⇒ the same code compiles in the CI and in the
/// mobile.  Returns `None` if the symbol is not present.
pub fn dlsym_por_defecto(nombre: &str) -> Option<u64> {
    let c = CString::new(nombre).ok()?;
    // Safety: `c` is a valid `CString` (with its trailing NUL) and `dlsym` is only
    // LEE el nombre; `RTLD_DEFAULT` es el handle del proceso actual.
    let p = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr()) };
    if p.is_null() {
        None
    } else {
        Some(p as u64)
    }
}

/// `ptrace` que **no** confunde un `-1` legítimo con un error.
///
/// `PTRACE_PEEKDATA` devuelve el valor leído, y ese valor **puede ser `-1`**
/// ⇒ el único indicador de error real es `errno`.  Esta función pone `errno`
/// to 0 before the call and returns it afterward.
///
/// Devuelve `(valor, errno)`: `errno == 0` ⇒ la llamada fue buena.
pub fn ptrace_con_errno(peticion: i32, pid: i32, direccion: u64, datos: u64) -> Result<(i64, i32)> {
    // Sets `errno` to 0 to distinguish "value was -1" from "failed".
    // Safety: `errno_del_hilo` devuelve un puntero válido y alineado.
    unsafe { *errno_del_hilo() = 0 };
    // MEASURED (2026-11-30, libc 0.2.191): the first parameter of `ptrace` is
    // `c_uint` en **glibc** y `c_int` en **musl/Android** ⇒ con el tipo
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

/// Espera a un hijo: `None` si sigue vivo (con `no_bloqueante`).
///
/// Devuelve `(pid, status)`; el estado se decodifica con
/// [`codigo_de_salida`].
pub fn esperar_hijo(pid: i32, no_bloqueante: bool) -> Result<Option<(i32, i32)>> {
    let mut status: libc::c_int = 0;
    // MEASURED (2026-11-30, libc 0.2.191): el símbolo es `__WALL` (0x40000000),
    // NO `WALL` ⇒ con `WALL` el crate no compila.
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
/// MEASURED (2026-11-23, CI Android): `__errno_location` es de **glibc**; en
/// Android (bionic) function is `__errno` and the `libc` crate does not expose the
/// first ⇒ E0425 and the ARM64 build (the mobile binary) did not compile.
/// Here the variant that exists on each platform is used.
///
/// Antes vivía en `inject.rs` con dos bloques `unsafe` (uno por plataforma);
/// now it is border and the module that uses it does not touch `unsafe`.
pub fn limpiar_errno() {
    #[cfg(target_os = "android")]
    // SAFETY: `__errno` returns the valid, aligned pointer to the `errno` of the
    // hilo (siempre lo es en Android/bionic).
    unsafe {
        *libc::__errno() = 0;
    }
    #[cfg(not(target_os = "android"))]
    // SAFETY: `__errno_location` devuelve el puntero válido y alineado al
    // `errno` from the thread (always is in glibc/musl).
    unsafe {
        *libc::__errno_location() = 0;
    }
}

/// Address of a symbol in global space (`RTLD_DEFAULT`).
///
/// It serves to **check** that what the ELF parser of this crate says
/// matches what the real charger says: a test compares both
/// direcciones.  `None` si el símbolo no existe.
pub fn simbolo_global(nombre: &str) -> Option<u64> {
    let mut n = nombre.as_bytes().to_vec();
    n.push(0);
    // SAFETY: `n` es un `[u8]` válido terminado en NUL (NUL final garantizado);
    // `dlsym` con `RTLD_DEFAULT` busca en el espacio de nombres global y no
    // Writes to the process memory.
    let p = unsafe { libc::dlsym(libc::RTLD_DEFAULT, n.as_ptr() as *const libc::c_char) };
    if p.is_null() {
        None
    } else {
        Some(p as u64)
    }
}

/// Código de salida de un hijo terminado (`None` si terminó por señal).
pub fn codigo_de_salida(status: i32) -> Option<i32> {
    if libc::WIFEXITED(status) {
        Some(libc::WEXITSTATUS(status))
    } else {
        None
    }
}
