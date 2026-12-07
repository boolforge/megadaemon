//! STUB de `libloading` para el banco de tipos (NO es la librería real).
//!
//! POR QUÉ EXISTE
//! --------------
//! El banco de tipos (`md-gates tipos`) compila ficheros **reales** del
//! repo con `rustc --emit=metadata`, sin `cargo` y sin enlazar (protocolo §0:
//! el crate entero no compila aquí, son 3 GB).  Para eso necesita el `.rlib`
//! de las dependencias externas, y en este sandbox sólo hay el de `libc`:
//! `libloading` no está compilado en ninguna parte.
//!
//! This file is a **stub** with the SAME API that it uses
//! `rust-core/src/sys/ffi.rs`:
//!
//!   * `libloading::os::unix::Library` (el tipo)
//!   * `Library::open(Option<P>, flags) -> Result<Library, Error>`
//!   * `Library::get::<T>(&self, &[u8]) -> Result<Symbol<T>, Error>`
//!   * `Library::into_raw(self) -> *mut c_void`
//!   * `Symbol<T>: Deref<Target = T>`
//!
//! The stub DOES NOT do anything: it just checks that the TYPES fit.  That's why
//! `open` devuelve SIEMPRE error y `get` también: al compilar sólo se
//! They check the signatures, nothing is executed.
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
        // SAFETY: in stub the pointer is never truly dereferenced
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
            /// Open a library (stub: always fails).
            ///
            /// # Safety
            /// Same as in the real bookstore: the caller guarantees the route.
            pub unsafe fn open<P: AsRef<OsStr>>(
                _path: Option<P>,
                _flags: i32,
            ) -> Result<Library, Error> {
                Err(Error)
            }

            /// Resolves a symbol (stub: always fails).
            ///
            /// # Safety
            /// El nombre debe terminar en NUL y `T` debe medir lo mismo que
            /// un puntero.
            pub unsafe fn get<T: Copy>(&self, _symbol: &[u8]) -> Result<Symbol<T>, Error> {
                Err(Error)
            }

            /// Returns the handle without closing the library (stub).
            pub fn into_raw(self) -> *mut c_void {
                std::ptr::null_mut()
            }
        }
    }
}

/// Re-exports that the real API has in the root (just in case).
pub type Library = os::unix::Library;
