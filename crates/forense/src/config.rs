//! La configuración del forense (de dónde vive el daemon en el móvil).
//!
//! Las rutas vienen del ENTORNO, como en el C, pero con una resolución que
//! NO se inventa: si la variable no está, se busca el primer sitio REAL.
//!
//! | variable            | por defecto                                        |
//! |---------------------|----------------------------------------------------|
//! | `MDDOCTOR_PREFIX`   | el prefijo que **exista** (el primero de la lista) |
//! | `MDDOCTOR_SERVICE_D`| `/data/adb/service.d`                              |
//! | `MEGADAEMON_STATE_DIR` | el estado que **exista** (el primero)          |
//!
//! MEASURED (2026-11-30): esto es lo que permite que el banco de pruebas
//! (`tools/test-mddoctor.c`) trabaje en un directorio temporal y que un
//! móvil con otro layout NO necesite recompilar el binario.
//!
//! MEASURED (2026-12-01, móvil del jefe): los valores por defecto anteriores
//! eran `/data/local/tmp/megadaemon` (prefijo) y
//! `/data/user/0/com.agy/files/state` (estado).  Los dos están MAL en el
//! móvil real:
//!
//! * el prefijo legacy `/data/local/tmp/...` **lo borra Android al
//!   reiniciar** ⇒ el forense miraba donde el daemon NO está;
//! * al estado le falta el componente `megadaemon/` (el canónico del
//!   daemon es `/data/user/0/com.agy/files/megadaemon/state`, y en este
//!   móvil `MEGADAEMON_STATE_DIR` apunta a `/data/adb/megadaemon/state`).
//!
//! Resultado en el móvil: "no hay binario", "sin canal", "sin tunnel.url",
//! "forense-estado: 0 ficheros" — todo FALSO, con el móvil sano.

extern crate alloc;

use crate::sys;
use alloc::string::{String, ToString};

/// Los prefijos candidatos, en orden de preferencia.
///
/// MEASURED: el primero es el PERSISTENTE (`/data/adb/megadaemon`, en Magisk)
/// y el segundo el legacy (`/data/local/tmp/megadaemon`, que Android borra
/// al reiniciar).
pub const PREFIJOS: [&str; 2] = ["/data/adb/megadaemon", "/data/local/tmp/megadaemon"];

/// Los directorios de estado candidatos, en orden de preferencia.
///
/// El tercero es el canónico de la app Android
/// (`rust-core/src/state_dir.rs`: `STATE_DIR`).
pub const ESTADOS: [&str; 3] = [
    "/data/adb/megadaemon/state",
    "/data/local/tmp/megadaemon/state",
    "/data/user/0/com.agy/files/megadaemon/state",
];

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
        let prefijo = resolver_prefijo(sys::env("MDDOCTOR_PREFIX").as_deref(), &crate::util::existe);
        let state_dir = resolver_estado(
            sys::env("MEGADAEMON_STATE_DIR").as_deref(),
            &prefijo,
            &crate::util::existe,
        );
        Config {
            prefijo,
            service_d: entorno("MDDOCTOR_SERVICE_D", "/data/adb/service.d"),
            state_dir,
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

/// Resuelve el prefijo de la instalación.
///
/// * `MDDOCTOR_PREFIX` si está puesta (y no vacía);
/// * si no, el PRIMER candidato que **exista**;
/// * si ninguno existe, el primero de la lista (el persistente), que es
///   donde hay que crear/instalar.
///
/// La función es **pura** respecto del entorno (la env var entra como
/// parámetro) y la existencia se decide con el parámetro `existe`, así que
/// se puede probar sin tocar el disco ni variables globales.
pub fn resolver_prefijo(env: Option<&str>, existe: &dyn Fn(&str) -> bool) -> String {
    if let Some(p) = env {
        let p = p.trim();
        if !p.is_empty() {
            return p.to_string();
        }
    }
    for c in PREFIJOS {
        if existe(c) {
            return c.to_string();
        }
    }
    PREFIJOS[0].to_string()
}

/// Resuelve el directorio de estado del daemon.
///
/// * `MEGADAEMON_STATE_DIR` si está puesta (y no vacía) — **manda siempre**,
///   exista o no (así el banco puede apuntar a un directorio temporal que
///   la propia herramienta va a crear);
/// * si no, `<prefijo>/state`;
/// * si no, el PRIMER estado candidato que exista;
/// * si ninguno existe, `<prefijo>/state` (para poder crearlo).
pub fn resolver_estado(env: Option<&str>, prefijo: &str, existe: &dyn Fn(&str) -> bool) -> String {
    if let Some(d) = env {
        let d = d.trim();
        if !d.is_empty() {
            return d.to_string();
        }
    }
    let propio = alloc::format!("{prefijo}/state");
    if existe(&propio) {
        return propio;
    }
    for c in ESTADOS {
        if existe(c) {
            return c.to_string();
        }
    }
    propio
}

/// Lee una variable del entorno (o el valor por defecto).
///
/// MEASURED: el C usaba `getenv` + un chequeo de "no vacío"; aquí igual
/// (una variable vacía se trata como ausente).
pub fn entorno(nombre: &str, defecto: &str) -> String {
    // `std::env` no existe en `no_std`: se usa `getenv` de la libc (a
    // través de la frontera segura `sys`), que es lo que usaba el C.
    sys::env(nombre).unwrap_or_else(|| defecto.to_string())
}
