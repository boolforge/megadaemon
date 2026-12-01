//! STUB de `libloading` para el banco de tipos (NO es la librería real).
//!
//! POR QUÉ EXISTE
//! --------------
//! El banco de tipos (`tools/banco-tipos.sh`) compila ficheros **reales** del
//! repo con `rustc --emit=metadata`, sin `cargo` y sin enlazar (protocolo §0:
//! el crate entero no compila aquí, son 3 GB).  Para eso necesita el `.rlib`
//! de las dependencias externas, y en este sandbox sólo hay el de `libc`:
//! `libloading` no está compilado en ninguna parte.
//!
//! Este fichero es un **stub** con la MISMA API que usa
//! `rust-core/src/sys/ffi.rs`:
//!
//!   * `libloading::os::unix::Library` (el tipo)
//!   * `Library::open(Option<P>, flags) -> Result<Library, Error>`
//!   * `Library::get::<T>(&self, &[u8]) -> Result<Symbol<T>, Error>`
//!   * `Library::into_raw(self) -> *mut c_void`
//!   * `Symbol<T>: Deref<Target = T>`
//!
//! El stub NO dlopen-ea nada: sólo comprueba que los TIPOS encajan.  Por eso
//! `open` devuelve SIEMPRE error y `get` también: al compilar sólo se
//! comprueban las firmas, no se ejecuta nada.
//!
//! ⚠️ Si algún día `libloading` cambia de API, este stub se queda obsoleto
//! en silencio: por eso el banco comprueba además que el `Cargo.lock` del
//! repo fija `libloading` 0.8.9 (la version para la que está escrito).

use std::ffi::OsStr;
use std::os::raw::c_void;

/// Error del stub (la API real es `libloading::Error`).
#[derive(Debug)]
pub struct Error;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "stub de libloading: no se puede cargar nada")
    }
}

impl std::error::Error for Error {}

/// Símbolo resuelto (stub).
pub struct Symbol<T> {
    puntero: *const T,
}

impl<T> std::ops::Deref for Symbol<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: en el stub el puntero nunca se desreferencia de verdad
        // (`get` siempre falla), pero la firma debe ser la real.
        unsafe { &*self.puntero }
    }
}

/// API del sistema (`libloading::os::unix`).
pub mod os {
    pub mod unix {
        use crate::{Error, Symbol};
        use std::ffi::OsStr;
        use std::os::raw::c_void;

        /// Librería cargada (stub).
        pub struct Library {
            _priv: (),
        }

        impl Library {
            /// Abre una librería (stub: siempre falla).
            ///
            /// # Safety
            /// Igual que en la librería real: el llamante garantiza la ruta.
            pub unsafe fn open<P: AsRef<OsStr>>(
                _path: Option<P>,
                _flags: i32,
            ) -> Result<Library, Error> {
                Err(Error)
            }

            /// Resuelve un símbolo (stub: siempre falla).
            ///
            /// # Safety
            /// El nombre debe terminar en NUL y `T` debe medir lo mismo que
            /// un puntero.
            pub unsafe fn get<T: Copy>(&self, _symbol: &[u8]) -> Result<Symbol<T>, Error> {
                Err(Error)
            }

            /// Devuelve el handle sin cerrar la librería (stub).
            pub fn into_raw(self) -> *mut c_void {
                std::ptr::null_mut()
            }
        }
    }
}

/// Reexportaciones que la API real tiene en la raiz (por si acaso).
pub type Library = os::unix::Library;
