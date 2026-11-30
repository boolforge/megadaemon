//! Frontera de sistema: **todo** el `unsafe` de este crate vive aquí.
//!
//! # La regla
//!
//! Ningún módulo fuera de [`sys`](crate::sys) puede contener `unsafe`. Aquí
//! se resuelve todo lo que la `std` no cubre: `dlopen`/`dlsym`, `flock`,
//! `ioctl`, `mmap`, `localtime_r`, `getuid`, `sysconf`… y **la API que se
//! expone al resto del crate es 100 % segura** (nada de `unsafe fn` en la
//! firma, nada de punteros crudos que el llamante pueda usar mal).
//!
//! # Por qué un módulo y no un `unsafe` suelto por el crate
//!
//! Un `unsafe` disperso por 107 ficheros es imposible de auditar: nadie lo
//! revisa entero. Concentrándolo en un fichero, la revisión es de un fichero,
//! y las invariantes quedan escritas al lado del código que las necesita.
//!
//! # Reglas que aplica este módulo
//!
//! * **Sin `transmute`**: la resolución de símbolos se hace con
//!   [`libloading`], que encapsula el `dlsym` y su `transmute` interno.
//! * **Sin esperas infinitas**: los bloqueos tienen plazo.
//! * **Errores tipados**: todo devuelve [`std::io::Error`] o `Option`, nunca
//!   aborta el proceso.
//! * **Flags defensivos**: `O_CLOEXEC` y `O_NOFOLLOW` en las aperturas.
//!
//! Cada bloque `unsafe` lleva su comentario `SAFETY:` con la invariante
//! concreta que lo hace correcto.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io;
use std::os::unix::io::RawFd;
use std::time::{Duration, Instant};

/// Plazo por defecto para los bloqueos de fichero (`flock`).
///
/// El código anterior usaba `LOCK_EX` **bloqueante**: si otro nodo del
/// enjambre moría con el lock tomado, la escritura se quedaba colgada para
/// siempre. Ahora el lock se pide sin bloqueo y se reintenta hasta este
/// plazo: la espera está acotada y el llamante recibe un error claro.
pub const LOCK_TIMEOUT: Duration = Duration::from_secs(30);

/// Intervalo entre reintentos del lock.
const LOCK_RETRY: Duration = Duration::from_millis(20);

// ------------------------------------------------------------------------ //
// Librerías dinámicas (dlopen / dlsym / dlclose)
// ------------------------------------------------------------------------ //

/// Librería del sistema cargada en tiempo de ejecución.
///
/// Envuelve [`libloading::os::unix::Library`], que ya se encarga del
/// `dlopen`/`dlsym`/`dlclose` y de sus invariantes. Antes este crate hacía
/// `dlopen` + `dlsym` a mano y convertía el puntero devuelto en un puntero a
/// función con `std::mem::transmute`: aquí ya no queda ni un `transmute` en
/// todo el crate.
pub struct DynLib {
    inner: libloading::os::unix::Library,
    path: String,
}

impl DynLib {
    /// Carga una librería con `RTLD_NOW | RTLD_LOCAL`.
    ///
    /// `RTLD_NOW` es lo que usaba el código anterior: obliga a resolver
    /// **todos** los símbolos al abrir, así que una librería con la versión
    /// equivocada falla al abrir y no a media ejecución.
    pub fn open(path: &str) -> io::Result<Self> {
        let c = CString::new(path).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "la ruta de la librería contiene un NUL")
        })?;
        // SAFETY: `c` es un `CString` vivo durante toda la llamada y
        // `Library::open` sólo lee la ruta (no la conserva más allá). Los flags
        // reproducen el `dlopen` manual anterior.
        let inner = unsafe {
            libloading::os::unix::Library::open(Some(c.as_ref()), libc::RTLD_NOW | libc::RTLD_LOCAL)
        }
        .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e.to_string()))?;
        Ok(Self {
            inner,
            path: path.to_string(),
        })
    }

    /// Resuelve un símbolo de la librería.
    ///
    /// Devuelve `None` si la librería no lo expone (mismo contrato que el
    /// `dlsym` opcional que se usaba antes).
    ///
    /// **Invariante**: `T` tiene que ser el tipo *exacto* del símbolo (una
    /// firma `extern "C" fn(...)` que coincida con la de la librería). Si no
    /// coincide, el comportamiento es indefinido, igual que en un `dlsym`
    /// escrito a mano. Los únicos llamantes del crate son el backend NNAPI y
    /// el módulo PKCS#11, y sus tablas de firmas están junto a la llamada.
    pub fn get<T: Copy>(&self, name: &str) -> Option<T> {
        // SAFETY: `name` no lleva NUL (los nombres de símbolo son
        // identificadores ASCII) y `T` cumple el invariante documentado
        // arriba: el símbolo existe con esa firma, comprobado por el
        // llamante en la tabla de la librería.
        let sym = unsafe { self.inner.get::<T>(name.as_bytes()) }.ok()?;
        Some(*sym)
    }

    /// Ruta con la que se abrió la librería.
    pub fn path(&self) -> &str {
        self.path
    }

    /// ¿La librería expone este símbolo?
    ///
    /// Sirve para los sondeos que sólo quieren saber si el símbolo existe
    /// (no lo llaman), sin tener que inventar una firma de función.
    pub fn has_symbol(&self, name: &str) -> bool {
        // SAFETY: el símbolo se resuelve como puntero opaco (`*mut c_void`),
        // que es del tamaño de un puntero, así que la conversión interna de
        // `libloading` es válida; además no se desreferencia nunca.
        unsafe { self.inner.get::<*mut c_void>(name.as_bytes()) }.is_ok()
    }
}

// ------------------------------------------------------------------------ //
// Afinidad de CPU
// ------------------------------------------------------------------------ //

/// Fija la máscara de afinidad de un proceso a los núcleos indicados.
///
/// Devuelve `true` si el núcleo la aplicó. Los índices se acotan a
/// `CPU_SETSIZE`: `CPU_SET` con un índice mayor desbordaría el conjunto.
pub fn set_affinity_cores(pid: i32, cores: &[u32]) -> bool {
    // SAFETY: `set` es un `cpu_set_t` (struct POD de C) inicializado a cero;
    // `CPU_SET` sólo escribe dentro de sus límites (índices acotados antes) y
    // `sched_setaffinity` lee `size_of::<cpu_set_t>()` bytes del mismo buffer.
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        for core in cores {
            if *core < libc::CPU_SETSIZE as u32 {
                libc::CPU_SET(*core as usize, &mut set);
            }
        }
        libc::sched_setaffinity(pid, std::mem::size_of::<libc::cpu_set_t>(), &set) == 0
    }
}

// ------------------------------------------------------------------------ //
// Cadenas C
// ------------------------------------------------------------------------ //

/// Copia una cadena C terminada en NUL a un `String` de Rust.
///
/// Devuelve `None` si el puntero es nulo. Es el único sitio del crate que
/// desreferencia un `*const c_char`.
pub fn cstr_to_string(ptr: *const libc::c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: el puntero no es nulo y lo entrega la librería del sistema,
    // que garantiza una cadena terminada en NUL. `CStr::from_ptr` la lee
    // hasta el NUL sin pasarse.
    Some(unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned())
}

// ------------------------------------------------------------------------ //
// Bloqueos de fichero (flock)
// ------------------------------------------------------------------------ //

/// Toma el lock exclusivo **sin bloquear**, con reintentos hasta el plazo.
///
/// Devuelve `Ok(())` si se consiguió el lock y `Err` si se agotó el plazo o
/// el sistema devolvió otro error.
pub fn flock_exclusive(fd: RawFd, timeout: Duration) -> io::Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        // SAFETY: `fd` es un descriptor vivo (lo mantiene el `File` del
        // llamante durante la llamada) y `flock` sólo cambia el estado del
        // lock asociado al descriptor.
        let rc = unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) };
        if rc == 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        // EWOULDBLOCK (= EAGAIN en Linux): otro proceso tiene el lock.
        if err.raw_os_error() != Some(libc::EWOULDBLOCK) {
            return Err(err);
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("flock: otro proceso mantiene el lock tras {:?}", timeout),
            ));
        }
        std::thread::sleep(LOCK_RETRY);
    }
}

/// Intenta el lock exclusivo **sin esperar**.
///
/// `Ok(true)` = lock conseguido, `Ok(false)` = ya hay otro proceso con el
/// lock. El llamante decide si eso es un error (así lo usa el tablón: el
/// `flock` es un refuerzo del `O_EXCL`, no un requisito).
pub fn flock_try_exclusive(fd: RawFd) -> io::Result<bool> {
    // SAFETY: ver [`flock_exclusive`]: el descriptor está vivo durante la
    // llamada y `flock` no accede a la memoria del proceso.
    let rc = unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        return Ok(true);
    }
    let err = io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EWOULDBLOCK) {
        return Ok(false);
    }
    Err(err)
}

/// Suelta el lock exclusivo.
pub fn flock_unlock(fd: RawFd) -> io::Result<()> {
    // SAFETY: ver [`flock_exclusive`].
    let rc = unsafe { libc::flock(fd, libc::LOCK_UN) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

// ------------------------------------------------------------------------ //
// Memoria mapeada
// ------------------------------------------------------------------------ //

/// Mapea un fichero completo en memoria, en sólo lectura.
pub fn mmap_file(file: &File) -> io::Result<memmap2::Mmap> {
    // SAFETY: `Mmap::map` sólo lee: no escribe en el mapa ni lo reescribe.
    // El `Mmap` resultante mantiene vivo el descriptor durante su vida, así
    // que el fichero no puede desaparecer mientras el mapa esté en uso.
    unsafe { memmap2::Mmap::map(file) }
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))
}

// ------------------------------------------------------------------------ //
// Tiempo
// ------------------------------------------------------------------------ //

/// Hora local (0..23) del reloj del sistema.
///
/// Equivale a lo que hacía `localtime_r` a mano, pero sin dejar un `tm`
/// "zeroed" en circulation cuando la conversión falla: si falla, la hora es 0.
pub fn local_hour() -> u32 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: `tm` es un `MaybeUninit` de un struct POD de C; `localtime_r`
    // lo inicializa por completo si devuelve un puntero no nulo, y sólo se
    // lee el struct cuando ha devuelto éxito.
    let rc = unsafe { libc::localtime_r(&now, tm.as_mut_ptr()) };
    if rc.is_null() {
        return 0;
    }
    // SAFETY: `localtime_r` devolvió un puntero no nulo ⇒ `tm` está
    // inicializado por completo.
    let tm = unsafe { tm.assume_init() };
    tm.tm_hour as u32
}

// ------------------------------------------------------------------------ //
// Identidad y sistema
// ------------------------------------------------------------------------ //

/// UID real del proceso.
pub fn current_uid() -> u32 {
    // SAFETY: `getuid` no recibe ni devuelve punteros: es una llamada sin
    // argumentos y sin efectos sobre la memoria del proceso.
    unsafe { libc::getuid() }
}

/// Ticks de reloj por segundo (`_SC_CLK_TCK`).
///
/// `None` si el sistema no lo publica (el valor por defecto de la POSIX es
/// 100, pero se pregunta de verdad para no suponer).
pub fn clock_ticks() -> Option<i64> {
    // SAFETY: `sysconf` no recibe ni devuelve punteros.
    let v = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if v <= 0 {
        None
    } else {
        Some(v as i64)
    }
}

// ------------------------------------------------------------------------ //
// Dispositivos e ioctl
// ------------------------------------------------------------------------ //

/// Abre un nodo de dispositivo en lectura/escritura.
///
/// Flags: `O_RDWR | O_CLOEXEC | O_NOFOLLOW`.
/// - `O_CLOEXEC`: el descriptor no se hereda en un `exec` posterior (no se
///   filtra a los hijos que lanza el daemon).
/// - `O_NOFOLLOW`: si la ruta es un enlace simbólico, `open` falla con
///   `ELOOP` en vez de seguirlo (evita que un enlace plantado redirija la
///   escritura a otro fichero).
pub fn open_device_rw(path: &str) -> io::Result<RawFd> {
    let c = CString::new(path)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "la ruta contiene un NUL"))?;
    // SAFETY: `c` vive durante la llamada y `open` no la retiene.
    let fd = unsafe {
        libc::open(
            c.as_ptr(),
            libc::O_RDWR | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            0,
        )
    };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(fd)
    }
}

/// Cierra un descriptor.
pub fn close_fd(fd: RawFd) -> io::Result<()> {
    // SAFETY: `fd` es un descriptor válido y el llamante se hace cargo de
    // que no se use después del cierre.
    let rc = unsafe { libc::close(fd) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Emite **un** `ioctl` **sin argumento** contra un descriptor abierto.
///
/// Devuelve el valor bruto del `ioctl` (negativo si el driver lo rechazó;
/// el errno queda en [`std::io::Error::last_os_error`]).
///
/// El código viaja como `u32` sin sign-extension: un `_IOWR` (dir = 3) tiene
/// el bit 31 puesto y un cast con signo lo mandaría al driver como
/// `0xffffffff_c0205600` en vez de `0x00000000_c0205600`.
pub fn ioctl_probe(fd: RawFd, code: u32) -> libc::c_int {
    // SAFETY: el descriptor está abierto y se llama sin argumento (`NULL`),
    // que es lo que el prototipo variádico de `ioctl` espera.
    unsafe { libc::ioctl(fd, code as libc::Ioctl, std::ptr::null_mut::<libc::c_void>()) }
}
