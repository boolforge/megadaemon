// ! **Rust instrumentation payload with frida-gum** (official bindings
// ! of Frida) to observe the target process: **SQLite**, **red** and
// ! **files**, without touching your data.
//!
//! # Qué es
//!
//! Una `cdylib` que se carga (`dlopen`) en el proceso que se quiere observar
//! (la app de Antigravity, `com.agy`, en el móvil).  Al cargarse, instala
// ! hooks with **frida-gum** and writes **one JSON line per event** (NDJSON)
// ! in a file that the daemon reads.
//!
// ! # frida-gum API used (0.17.2, the one published in crates.io)
//!
//! | Qué | Cómo |
//! |---|---|
//! | Runtime | `frida_gum::Gum::obtain()` |
//! | Motor de hooks | `frida_gum::interceptor::Interceptor::obtain(&gum)` |
//! | Buscar el módulo | `frida_gum::Process::obtain(&gum).find_module_by_name("libc.so")` |
//! | Buscar la función | `Module::find_export_by_name("open")` (o `Module::find_global_export_by_name`) |
//! | Hookear | `Interceptor::attach(ptr, &mut listener) -> Result<Listener>` |
//! | Leer argumentos | `InvocationContext::arg(n) -> usize`, `::thread_id() -> u32` |
//!
//! Docs: <https://docs.rs/frida-gum/0.17.2/frida_gum/> y
//! <https://docs.rs/frida-gum/0.17.2/frida_gum/interceptor/>.
//!
// ! # Rules
//!
// ! * **observe, do not modify**: hooks only read and record;
//! * **nada de credenciales**: todo pasa por [`redact`];
//! * **nunca panic**: cada hook va envuelto en `catch_unwind`;
// ! * **never deadlock**: the NDJSON writer has a re-entry watchdog;
//! * **sin `std::fs` en el camino caliente**: `libc::open` + `libc::write`.

pub mod hooks;
pub mod plan;
mod json;
// La politica de redaccion vive en `crates/redact` (fuente unica para el
// shim, the hooks payload and the injector payload).  Here I only know
// re-exports so as not to change calls.
pub use megadaemon_redact as redact;
mod sink;
mod sys;

use std::sync::{Mutex, MutexGuard, OnceLock};

use frida_gum::Gum;

// The ELF constructor only exists outside of tests (in the binary of
// test the payload should not auto-install).
# [cfg(not(test))]
use ctor::ctor;

// / Payload version (for the one who loads it).
pub const VERSION: u32 = 1;

// / Gum (only one in the entire process).
static GUM: OnceLock<Gum> = OnceLock::new();

/// El `Interceptor` (nunca se suelta: gum desengancha los hooks cuando se
// /releases the interceptor).
///
/// Va detrás de un `Mutex` y NO se expone como `&'static mut`: dos `&mut`
// / to the same object would be UB (aliasing).  The mutex gives exclusive access.
///
/// MEDIDO (2026-12-01): el tipo (y su `unsafe impl Send`) viven en la
/// FRONTERA ([`sys::InterceptorBloqueado`]): aquí no queda ningún `unsafe`.

static INTERCEPTOR: OnceLock<Mutex<sys::InterceptorBloqueado>> = OnceLock::new();

// / Installation report (so that the call is idempotent).
static INFORME: OnceLock<hooks::Informe> = OnceLock::new();

// / Serializes the installation (two threads at the same time should not hook twice).
static CERROJO: Mutex<()> = Mutex::new(());

/// El runtime de gum.
pub fn gum() -> &'static Gum {
    GUM.get_or_init(Gum::obtain)
}

// / The global interceptor (lives what the process does).
fn interceptor() -> &'static Mutex<sys::InterceptorBloqueado> {
    INTERCEPTOR.get_or_init(|| Mutex::new(sys::InterceptorBloqueado(frida_gum::interceptor::Interceptor::obtain(gum()))))
}

// / Exclusive access to the interceptor (without poisoning: a panic in a hook does not
// / can leave the mutex poisoned for the other threads).
fn interceptor_bloqueado() -> MutexGuard<'static, sys::InterceptorBloqueado> {
    match interceptor().lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    }
}

// / NDJSON candidate routes, **in order of preference**.
///
// / The first (the one in the contract) is
/// `/data/local/tmp/megadaemon/state/hooks.ndjson`; pero el payload se
// / executes in the process of an app, which normally **cannot** write
/// ahí (`/data/local/tmp` es de root), así que se prueban también rutas que
/// la app sí puede escribir (su `cache`).  La ruta que se acaba usando se
// / writes to the first event of the NDJSON.
pub fn candidatas_ndjson(gum: &Gum) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if let Ok(p) = std::env::var("MEGADAEMON_HOOKS_NDJSON") {
        if !p.trim().is_empty() {
            v.push(p.trim().to_string());
        }
    }
    let uid = sys::uid();
    v.push("/data/local/tmp/megadaemon/state/hooks.ndjson".to_string());
    v.push(format!(
        "/data/local/tmp/megadaemon/state/hooks-{uid}.ndjson"
    ));
    v.push(format!("/data/local/tmp/hooks-{uid}.ndjson"));
    if let Some(pkg) = sys::paquete_android() {
        v.push(format!("/data/user/0/{pkg}/cache/megadaemon-hooks.ndjson"));
        v.push(format!("/data/data/{pkg}/cache/megadaemon-hooks.ndjson"));
    }
    let tmp = frida_gum::Process::obtain(gum).tmp_dir();
    let tmp = tmp.trim().trim_end_matches('/');
    if !tmp.is_empty() {
        v.push(format!("{tmp}/megadaemon-hooks-{uid}.ndjson"));
    }
    // Last resort: the TMPDIR of the environment (on the host and in CI).
    if let Ok(t) = std::env::var("TMPDIR") {
        let t = t.trim().trim_end_matches('/');
        if !t.is_empty() {
            v.push(format!("{t}/megadaemon-hooks-{uid}.ndjson"));
        }
    }
    v
}

// / Install hooks (idempotent).
pub fn instalar() -> Result<hooks::Informe, String> {
    if let Some(i) = INFORME.get() {
        return Ok(i.clone());
    }
    let _guard = CERROJO.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = INFORME.get() {
        return Ok(i.clone());
    }
    let g = gum();
    // 1) El NDJSON PRIMEERO: a partir de aquí, cualquier `open` del propio
    // process is already registered (and the re-entry watchdog prevents the loop).
    let candidatas = candidatas_ndjson(g);
    let ruta = sink::Sink::global().abrir(&candidatas)?;
    // 2) The hooks.
    let mut inter = interceptor_bloqueado();
    let mut informe = hooks::instalar(&mut inter.0, g);
    // 2b) The PLAN hooks: .so Go functions by address (pclntab).
    // The real .so is not touched: gum intercepts in memory.
    hooks::instala_plan(&mut inter.0, g, &crate::plan::ruta(), &mut informe);
    informe.ndjson = ruta.clone();
    // 3) The boot event (with full report).
    //    OJO: el escritor ya pone `ts`, `pid` y `tid` ⇒ aquí no se repiten.
    let mut campos = vec![
        json::campo("hook", "payload"),
        json::campo("event", "iniciado"),
        json::campo_num("version", VERSION as u64),
        json::campo("ndjson", &ruta),
    ];
    let ganchos: Vec<String> = informe
        .ganchos
        .iter()
        .map(|g| {
            format!(
                "{{{},{},{}}}",
                json::campo("simbolo", &g.simbolo),
                json::campo("modulo", &g.modulo),
                json::campo("estado", &g.estado)
            )
        })
        .collect();
    campos.push(format!("\"ganchos\":[{}]", ganchos.join(",")));
    // The boot event CANNOT be lost (it tells which NDJSON path is
    // is using and what hooks were installed) ⇒ it is written waiting
    // el mutex, no descartándolo.
    sink::Sink::global().evento_bloqueante(0, &json::une(&campos));
    let _ = INFORME.set(informe.clone());
    Ok(informe)
}

// /**Exported entry point**: Can be called by the loader (e.g.
/// `dlsym`) o el constructor de la librería.
///
/// Devuelve `0` si los hooks quedaron instalados, `-1` si no.
#[no_mangle]
pub extern "C" fn megadaemon_hooks_start() -> i32 {
    match instalar() {
        Ok(informe) => {
            if informe.instalados() == 0 {
                -1
            } else {
                0
            }
        }
        Err(_) => -1,
    }
}

// / Are the hooks installed? (1 = yes, 0 = no).
#[no_mangle]
pub extern "C" fn megadaemon_hooks_installed() -> i32 {
    match INFORME.get() {
        Some(i) if i.instalados() > 0 => 1,
        _ => 0,
    }
}

// / Payload version.
#[no_mangle]
pub extern "C" fn megadaemon_hooks_version() -> u32 {
    VERSION
}

// / It is self-installed when loading the library (ELF builder).
///
/// Se puede desactivar con `MEGADAEMON_HOOKS_AUTOSTART=0` (útil para
// / load the library and activate it later by hand).
///
/// MEASURED (2026-11-23, crate `ctor` 1.0.14 leído del `.crate`): el
/// atributo **exige** `unsafe`:
/// `src/parse.rs` tiene un `compile_error!("Missing unsafe keyword in
/// #[ctor] annotation. Use #[ctor(unsafe)]")` que salta cuando la función
/// NO es `unsafe fn` y el atributo no lleva `unsafe`.  Con `#[ctor]` a secas
/// el crate NO COMPILABA (y el CI `build-hooks-payload` se caía).
/// El `unsafe` de `#[ctor(unsafe)]` significa "puede correr antes de que el
// /Rust runtime is ready": here it is safe because the payload is loaded with
/// `dlopen` dentro de un proceso que ya tiene el runtime.
# [cfg(not(test))]
#[ctor(unsafe)]
fn autostart() {
    if std::env::var("MEGADAEMON_HOOKS_AUTOSTART")
        .map(|v| v == "0")
        .unwrap_or(false)
    {
        return;
    }
    let _ = megadaemon_hooks_start();
}
