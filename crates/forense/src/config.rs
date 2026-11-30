//! La configuración del forense (de dónde vive el daemon en el móvil).
//!
//! Las rutas vienen del ENTORNO, como en el C:
//!
//! | variable            | por defecto                            |
//! |---------------------|----------------------------------------|
//! | `MDDOCTOR_PREFIX`   | `/data/local/tmp/megadaemon`           |
//! | `MDDOCTOR_SERVICE_D`| `/data/adb/service.d`                  |
//! | `MEGADAEMON_STATE_DIR` | `/data/user/0/com.agy/files/state`  |
//!
//! MEDIDO (2026-11-30): esto es lo que permite que el banco de pruebas
//! (`tools/test-mddoctor.c`) trabaje en un directorio temporal y que un
//! móvil con otro layout NO necesite recompilar el binario.

extern crate alloc;

use alloc::ffi::CString;
use core::ffi::CStr;
use alloc::string::{String, ToString};

/// La configuración del forense.
#[derive(Debug, Clone)]
pub struct Config {
    /// Dónde vive el daemon (prefijo de la instalación).
    pub prefijo: String,
    /// Dónde están los scripts de Magisk (`service.d`).
    pub service_d: String,
    /// Dónde está el estado del daemon.
    pub state_dir: String,
}

impl Config {
    /// La configuración leída del entorno (con los valores por defecto).
    pub fn del_entorno() -> Config {
        Config {
            prefijo: entorno("MDDOCTOR_PREFIX", "/data/local/tmp/megadaemon"),
            service_d: entorno("MDDOCTOR_SERVICE_D", "/data/adb/service.d"),
            state_dir: entorno(
                "MEGADAEMON_STATE_DIR",
                "/data/user/0/com.agy/files/state",
            ),
        }
    }

    /// Una configuración explícita (para los tests).
    pub fn nueva(prefijo: &str, service_d: &str, state_dir: &str) -> Config {
        Config {
            prefijo: prefijo.to_string(),
            service_d: service_d.to_string(),
            state_dir: state_dir.to_string(),
        }
    }
}

/// Lee una variable del entorno (o el valor por defecto).
///
/// MEDIDO: el C usaba `getenv` + un chequeo de "no vacío"; aquí igual
/// (una variable vacía se trata como ausente).
pub fn entorno(nombre: &str, defecto: &str) -> String {
    // `std::env` no existe en `no_std`: se usa `getenv` de la libc (a
    // través de la frontera segura `sys`), que es lo que usaba el C.
    sys::env(nombre).unwrap_or_else(|| defecto.to_string())
}
