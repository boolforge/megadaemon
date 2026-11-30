//! La parte de la frontera que **carga librerías del sistema**.
//!
//! MEDIDO (2026-11-30, unificacion del root): el modulo `npu_bridge.rs`
//! hacia `dlopen` + `dlsym` **a mano** y convertia el puntero devuelto en
//! un puntero a funcion con `std::mem::transmute` (4 bloques `unsafe` y 1
//! `transmute` fuera de la frontera).  Eso se puede hacer bien: el crate
//! [`libloading`] (0.8.9) ya encapsula el `dlopen`/`dlsym`/`dlclose` **y su
//! `transmute` interno**, asi que aqui queda CERO `transmute` y la
//! invariante queda escrita al lado.
//!
//! POR QUE ESTE FICHERO Y NO EN `sys.rs`
//! -------------------------------------
//! MEDIDO: la rama que lo propuso traia ademas `flock`, `mmap`, `localtime`,
//! `getuid`, `clock_ticks` e `ioctl` DUPLICADOS (con nombres distintos) de
//! lo que la frontera ya tenia (`bloquear_exclusivo`, `hora_local`,
//! `uid_actual`, `ticks_por_segundo`, `ioctl`).  Aqui solo queda lo que la
//! frontera **no** tenia: la carga de librerias dinamicas y la afinidad de
//! CPU.  Una sola implementacion de cada primitiva.
//!
//! REGLAS
//! ------
//! * Cada bloque `unsafe` lleva su invariante `SAFETY:` al lado.
//! * Ninguna espera infinita.
//! * Errores tipados (`std::io::Error`), nunca `abort()` ni `unwrap()`.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::CString;
use std::io;

/// Libreria del sistema cargada en tiempo de ejecucion.
///
/// Envuelve [`libloading::os::unix::Library`], que ya se encarga del
/// `dlopen`/`dlsym`/`dlclose` y de sus invariantes.  Antes este crate hacia
/// `dlopen` + `dlsym` a mano y convertia el puntero devuelto en un puntero a
/// funcion con `std::mem::transmute`: aqui ya no queda ni un `transmute` en
/// este modulo.
pub struct DynLib {
    inner: libloading::os::unix::Library,
    path: String,
}

impl DynLib {
    /// Carga una libreria con `RTLD_NOW | RTLD_LOCAL`.
    ///
    /// `RTLD_NOW` es lo que usaba el codigo anterior: obliga a resolver
    /// **todos** los simbolos al abrir, asi que una libreria con la version
    /// equivocada falla al abrir y no a media ejecucion.
    pub fn open(path: &str) -> io::Result<Self> {
        let c = CString::new(path).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "la ruta de la libreria contiene un NUL",
            )
        })?;
        // SAFETY: `c` es un `CString` vivo durante toda la llamada y
        // `Library::open` solo lee la ruta (no la conserva mas alla).  Los
        // flags reproducen el `dlopen` manual anterior.
        let inner = unsafe {
            libloading::os::unix::Library::open(Some(c.as_ref()), libc::RTLD_NOW | libc::RTLD_LOCAL)
        }
        .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e.to_string()))?;
        Ok(Self {
            inner,
            path: path.to_string(),
        })
    }

    /// Resuelve un simbolo de la libreria.
    ///
    /// Devuelve `None` si la libreria no lo expone (mismo contrato que el
    /// `dlsym` opcional que se usaba antes).
    ///
    /// **Invariante**: `T` tiene que ser el tipo *exacto* del simbolo (una
    /// firma `extern "C" fn(...)` que coincida con la de la libreria).  Si no
    /// coincide, el comportamiento es indefinido, igual que en un `dlsym`
    /// escrito a mano.
    pub fn get<T: Copy>(&self, name: &str) -> Option<T> {
        // SAFETY: `name` no lleva NUL (los nombres de simbolo son
        // identificadores ASCII) y `T` cumple el invariante documentado
        // arriba: el simbolo existe con esa firma, comprobado por el
        // llamante en la tabla de la libreria.
        let sym = unsafe { self.inner.get::<T>(name.as_bytes()) }.ok()?;
        Some(*sym)
    }

    /// Ruta con la que se abrio la libreria.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// ¿La libreria expone este simbolo?
    ///
    /// Sirve para los sondeos que solo quieren saber si el simbolo existe
    /// (no lo llaman), sin tener que inventar una firma de funcion.
    pub fn has_symbol(&self, name: &str) -> bool {
        // SAFETY: el simbolo se resuelve como puntero opaco (`*mut c_void`),
        // que es del tamaño de un puntero, asi que la conversion interna de
        // `libloading` es valida; ademas no se desreferencia nunca.
        unsafe { self.inner.get::<*mut c_void>(name.as_bytes()) }.is_ok()
    }

    /// Resuelve un simbolo y devuelve su **direccion opaca** (sin convertir).
    ///
    /// MEDIDO (2026-11-30): el backend NNAPI no llama al simbolo con una
    /// firma generica, sino con la **firma exacta** del driver de Android.
    /// Por eso aqui se devuelve el puntero opaco y la conversion la hace el
    /// modulo que tiene la tabla de firmas (con un trait sellado, de modo que
    /// el compilador comprueba el tamaño en la conversion).
    ///
    /// `None` si la libreria no expone el simbolo.
    pub fn get_opaco(&self, name: &str) -> Option<*mut c_void> {
        // SAFETY: `name` no lleva NUL (los nombres de simbolo son
        // identificadores ASCII) y el puntero devuelto no se desreferencia
        // aqui: lo convierte el modulo que conoce la firma.
        unsafe { self.inner.get::<*mut c_void>(name.as_bytes()) }.ok()
    }
}

/// Fija la mascara de afinidad de un proceso a los nucleos indicados.
///
/// Devuelve `true` si el nucleo la aplico.  Los indices se acotan a
/// `CPU_SETSIZE`: `CPU_SET` con un indice mayor desbordaria el conjunto.
pub fn set_affinity_cores(pid: i32, cores: &[u32]) -> bool {
    // SAFETY: `set` es un `cpu_set_t` (struct POD de C) inicializado a cero;
    // `CPU_SET` solo escribe dentro de sus limites (indices acotados antes) y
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
