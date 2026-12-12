//! The part of the border that **loads system libraries**.
//!
//! MEASURED (2026-11-30, unificacion del root): el modulo `npu_bridge.rs`
//! hacia `dlopen` + `dlsym` **a mano** y convertia el puntero devuelto en
//! un puntero a funcion con `std::mem::transmute` (4 bloques `unsafe` y 1
//! `transmute` outside the border).  That can be done well: the crate
//! [`libloading`] (0.8.9) already encapsulates the `dlopen`/`dlsym`/`dlclose` **and its
//! `transmute` interno**, asi que aqui queda CERO `transmute` y la
//! invariante queda escrita al lado.
//!
//! POR QUE ESTE FICHERO Y NO EN `sys.rs`
//! -------------------------------------
//! MEASURED: la rama que lo propuso traia ademas `flock`, `mmap`, `localtime`,
//! `getuid`, `clock_ticks` e `ioctl` DUPLICADOS (con nombres distintos) de
//! lo que la frontera ya tenia (`bloquear_exclusivo`, `hora_local`,
//! `uid_actual`, `ticks_por_segundo`, `ioctl`).  Aqui solo queda lo que la
//! frontera **no** tenia: la carga de librerias dinamicas y la afinidad de
//! CPU.  A single implementation of each primitive.
//!
//! REGLAS
//! ------
//! * Cada bloque `unsafe` lleva su invariante `SAFETY:` al lado.
//! * Ninguna espera infinita.
//! * Errores tipados (`std::io::Error`), nunca `abort()` ni `unwrap()`.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::c_void;
use std::io;

/// Libreria del sistema cargada en tiempo de ejecucion.
///
/// Envuelve [`libloading::os::unix::Library`], que ya se encarga del
/// `dlopen`/`dlsym`/`dlclose` y de sus invariantes.  Antes este crate hacia
/// `dlopen` + `dlsym` a mano y convertia el puntero devuelto en un puntero a
/// function with `std::mem::transmute`: here there is no longer a `transmute` in
/// este modulo.
pub struct DynLib {
    /// `None` only after the handle was leaked (see `into_persistida` and the
    /// `Drop` below).
    inner: Option<libloading::os::unix::Library>,
    path: String,
}

impl DynLib {
    /// Carga una libreria con `RTLD_NOW | RTLD_LOCAL`.
    ///
    /// `RTLD_NOW` is what the previous code used: it forces you to resolve
    /// **all** the symbols upon opening, so a library with the version
    /// equivocada falla al abrir y no a media ejecucion.
    pub fn open(path: &str) -> io::Result<Self> {
        if path.as_bytes().contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "la ruta de la libreria contiene un NUL",
            ));
        }
        // SAFETY: `path` no lleva NUL (comprobado arriba) y
        // F-01 (2026-12-08): On Android Bionic, calling dlclose() on any library
        // that transitively links libhwbinder.so (NNAPI/NPU/OpenCL/HAL) unmaps
        // libhwbinder.so while HwBinder:<pid>_ threads are still blocked in
        // ioctl(BINDER_WRITE_READ), causing deterministic SIGSEGV (SEGV_MAPERR).
        // RTLD_NODELETE keeps the mapping pinned for the lifetime of the process.
        let inner = unsafe {
            libloading::os::unix::Library::open(
                Some(path),
                libc::RTLD_NOW | libc::RTLD_LOCAL | libc::RTLD_NODELETE,
            )
        }
        .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e.to_string()))?;
        Ok(Self {
            inner: Some(inner),
            path: path.to_string(),
        })
    }

    /// Solve a symbol from the library.
    ///
    /// Returns `None` if the library does not expose it (same contract as the
    /// `dlsym` opcional que se usaba antes).
    ///
    /// **Invariante**: `T` tiene que ser el tipo *exacto* del simbolo (una
    /// firma `extern "C" fn(...)` que coincida con la de la libreria).  El
    /// tamano lo comprueba el propio `libloading`
    /// (`ensure_compatible_types`), que devuelve `SizeMismatch` si `T` no
    /// It measures the same as a pointer.
    pub fn get<T: Copy>(&self, name: &str) -> Option<T> {
        let simbolo = simbolo_nul(name);
        // SAFETY: `simbolo` es un `[u8]` valido terminado en NUL y `T` mide
        // lo mismo que un puntero (comprobado por `libloading`).
        let sym = unsafe { self.inner.as_ref()?.get::<T>(simbolo.as_slice()) }.ok()?;
        Some(*sym)
    }

    /// Route with which the bookstore opened.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// It consumes the library and leaves it **charged forever** (there is never
    /// `dlclose`).
    ///
    /// MEASURED (2026-11-30): it is the semantics that the modules that had
    /// made `dlopen` by hand (e.g. `sys/nnapi.rs`): the library
    /// NPU driver remains mapped because the objects it delivers (models,
    /// builds) can still be alive **after** the backend
    /// suelte su envoltorio; un `dlclose` en ese momento dejaria punteros
    /// colgando.
    pub fn into_persistida(mut self) -> String {
        // `into_raw` of the `Library` of `libloading`: returns the handle and does
        // NOT call `dlclose` on drop (controlled and documented leak).
        if let Some(inner) = self.inner.take() {
            let _handle = inner.into_raw();
        }
        self.path.clone()
    }

    /// Does the bookstore display this symbol?
    ///
    /// It is used for surveys that only want to know if the symbol exists
    /// (they don't call it), without having to invent a function signature.
    pub fn has_symbol(&self, name: &str) -> bool {
        self.simbolo_opaco(name).is_some()
    }

    /// Resolves a symbol and returns its **opaque address** (unconverted).
    ///
    /// MEASURED (2026-11-30): NNAPI backend does not call symbol with a
    /// generic signature, but with the **exact signature** of the Android driver.
    /// That is why the opaque pointer is returned here and the conversion is done by
    /// module that has the signature table (with a sealed trait, so that
    /// the compiler checks the size in the conversion).
    ///
    /// `None` if the library does not expose the symbol.
    pub fn get_opaco(&self, name: &str) -> Option<*mut c_void> {
        self.simbolo_opaco(name)
    }

    /// The address of the symbol, WITHOUT knowing its signature.
    ///
    /// It is the ONE place that resolves a symbol: `has_symbol` only asks
    /// whether it exists and `get_opaco` returns its address.
    fn simbolo_opaco(&self, name: &str) -> Option<*mut c_void> {
        let simbolo = simbolo_nul(name);
        // SAFETY: el puntero devuelto no se desreferencia aqui: lo
        // converts the module that knows the signature.
        // libloading 0.9: `AsSymbolName` is implemented for `&[u8]` (a
        // `&Vec<u8>` does not implement it any more).
        let sym = unsafe { self.inner.as_ref()?.get::<*mut c_void>(simbolo.as_slice()) }.ok()?;
        Some(*sym)
    }
}

/// The library is NEVER unloaded (`dlclose` is never called).
///
/// MEASURED (2026-12-11, the phone): on Android/Bionic, unloading a library
/// that transitively links `libhwbinder.so` (NNAPI, the Exynos NPU HAL, the
/// Mali OpenCL/Vulkan drivers) unmaps `libhwbinder.so` while its resident
/// `HwBinder:<pid>_` threads are still blocked in
/// `ioctl(BINDER_WRITE_READ)`.  When one of those threads wakes up it
/// returns into unmapped memory and the process dies with
/// `SIGSEGV (SEGV_MAPERR)`, `pc == lr == fault_addr` in `<unknown>`.  That is
/// the crash that made the phone unusable (`megadaemon-core cockpit 9090`
/// died every ~25 s).
///
/// The rule of this border: a system library that is opened here stays mapped
/// for the whole life of the process.  `RTLD_NODELETE` (see [`DynLib::open`])
/// pins the mapping, and this `Drop` leaks the handle so `dlclose` is never
/// even called.
impl Drop for DynLib {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            // `into_raw` returns the handle WITHOUT closing it: the library
            // stays mapped (that is the whole point of this `Drop`).
            let _handle = inner.into_raw();
        }
    }
}

/// The name of a symbol as `libloading` wants it: the bytes of the name and a
/// NUL at the end.
///
/// MEASURED (2026-12-08): `libloading` 0.9 reads the buffer as it is when it
/// ends in a NUL (`util.rs:16`) and rejects an interior NUL, so the NUL is
/// appended here ONCE for the three resolvers of the library.
fn simbolo_nul(name: &str) -> Vec<u8> {
    let mut simbolo = name.as_bytes().to_vec();
    simbolo.push(0);
    simbolo
}

/// Sets the affinity mask of a process to the indicated nuclei.
///
/// Returns `true` if the kernel applied it.  The indices are limited to
/// `CPU_SETSIZE`: `CPU_SET` con un indice mayor desbordaria el conjunto.
pub fn set_affinity_cores(pid: i32, cores: &[u32]) -> bool {
    // SAFETY: `set` es un `cpu_set_t` (struct POD de C) inicializado a cero;
    // `CPU_SET` solo escribe dentro de sus limites (indices acotados antes) y
    // `sched_setaffinity` reads `size_of::<cpu_set_t>()` bytes from the same buffer.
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
