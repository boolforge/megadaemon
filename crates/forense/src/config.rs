// ! The forensic configuration (where the daemon lives on the mobile).
//!
// ! The routes come from the ENVIRONMENT, as in C, but with a resolution that
// ! It is NOT invented: if the variable is not there, the first REAL site is searched.
//!
// ! | variable | default |
//! |---------------------|----------------------------------------------------|
//! | `MDDOCTOR_PREFIX`   | el prefijo que **exista** (el primero de la lista) |
//! | `MDDOCTOR_SERVICE_D`| `/data/adb/service.d`                              |
//! | `MEGADAEMON_STATE_DIR` | el estado que **exista** (el primero)          |
//!
// ! MEASURED (2026-11-30): this is what allows the test bench
//! (`tools/test-mddoctor.c`) trabaje en un directorio temporal y que un
// ! mobile with another layout DO NOT need to recompile the binary.
//!
// ! MEASURED (2026-12-01, boss mobile): previous defaults
//! eran `/data/local/tmp/megadaemon` (prefijo) y
//! `/data/user/0/com.agy/files/state` (estado).  Los dos están MAL en el
// ! real mobile:
//!
//! * el prefijo legacy `/data/local/tmp/...` **lo borra Android al
// !   reboot** ⇒ the forensics looked where the daemon is NOT;
//! * al estado le falta el componente `megadaemon/` (el canónico del
//!   daemon es `/data/user/0/com.agy/files/megadaemon/state`, y en este
//!   móvil `MEGADAEMON_STATE_DIR` apunta a `/data/adb/megadaemon/state`).
//!
// ! Result on mobile: "no binary", "no channel", "no tunnel.url",
// ! "forensic-status: 0 files" — all FALSE, with the cell phone healthy.

extern crate alloc;

use crate::sys;
use alloc::string::{String, ToString};

// / The candidate prefixes, in order of preference.
///
/// MEASURED: el primero es el PERSISTENTE (`/data/adb/megadaemon`, en Magisk)
/// y el segundo el legacy (`/data/local/tmp/megadaemon`, que Android borra
// / upon reboot).
pub const PREFIJOS: [&str; 2] = ["/data/adb/megadaemon", "/data/local/tmp/megadaemon"];

// / The candidate state directories, in order of preference.
///
// / The third is the canonical one of the Android app
/// (`rust-core/src/state_dir.rs`: `STATE_DIR`).
pub const ESTADOS: [&str; 3] = [
    "/data/adb/megadaemon/state",
    "/data/local/tmp/megadaemon/state",
    "/data/user/0/com.agy/files/megadaemon/state",
];

// / Forensic settings.
#[derive(Debug, Clone)]
pub struct Config {
    // / Where the daemon lives (installation prefix).
    pub prefijo: String,
    /// Dónde están los scripts de Magisk (`service.d`).
    pub service_d: String,
    // / Where is the state of the daemon.
    pub state_dir: String,
}

impl Config {
    // / The configuration read from the environment (with default values).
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

    // / An explicit configuration (for tests).
    pub fn nueva(prefijo: &str, service_d: &str, state_dir: &str) -> Config {
        Config {
            prefijo: prefijo.to_string(),
            service_d: service_d.to_string(),
            state_dir: state_dir.to_string(),
        }
    }
}

// / Resolves the installation prefix.
///
/// * `MDDOCTOR_PREFIX` si está puesta (y no vacía);
// /* if not, the FIRST candidate that **exists**;
// /* if none exists, the first one in the list (the persistent one), which is
// / where to create/install.
///
// / The function is **pure** with respect to the environment (the env var enters as
/// parámetro) y la existencia se decide con el parámetro `existe`, así que
// / can be tested without touching the disk or global variables.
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

// / Resolves the daemon state directory.
///
/// * `MEGADAEMON_STATE_DIR` si está puesta (y no vacía) — **manda siempre**,
// / exists or not (so the bank can point to a temporary directory that
// / the tool itself will create);
/// * si no, `<prefijo>/state`;
// /* if not, the FIRST existing candidate state;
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

// / Reads an environment variable (or the default value).
///
/// MEASURED: el C usaba `getenv` + un chequeo de "no vacío"; aquí igual
// / (an empty variable is treated as absent).
pub fn entorno(nombre: &str, defecto: &str) -> String {
    // `std::env` no existe en `no_std`: se usa `getenv` de la libc (a
    // través de la frontera segura `sys`), que es lo que usaba el C.
    sys::env(nombre).unwrap_or_else(|| defecto.to_string())
}
