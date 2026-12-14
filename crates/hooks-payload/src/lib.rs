// ! **Rust instrumentation payload with frida-gum** (official Frida
// ! bindings) to observe the target process: **SQLite**, **network**, and
// ! **files**, without modifying its data.
//!
//! # What it is
//!
//! A `cdylib` loaded (`dlopen`) into the process we want to observe
//! (the Antigravity app, `com.agy`, on mobile). When loaded, it installs
// ! hooks with **frida-gum** and writes **one JSON line per event** (NDJSON)
// ! to a file read by the daemon.
//!
// ! # frida-gum API used (0.17.2, published on crates.io)
//!
//! | What | How |
//! |---|---|
//! | Runtime | `frida_gum::Gum::obtain()` |
//! | Hook engine | `frida_gum::interceptor::Interceptor::obtain(&gum)` |
//! | Find module | `frida_gum::Process::obtain(&gum).find_module_by_name("libc.so")` |
//! | Find function | `Module::find_export_by_name("open")` (or `Module::find_global_export_by_name`) |
//! | Hook | `Interceptor::attach(ptr, &mut listener) -> Result<Listener>` |
//! | Read args | `InvocationContext::arg(n) -> usize`, `::thread_id() -> u32` |
//!
//! Docs: <https://docs.rs/frida-gum/0.17.2/frida_gum/> and
//! <https://docs.rs/frida-gum/0.17.2/frida_gum/interceptor/>.
//!
// ! # Rules
//!
// ! * **observe, do not modify**: hooks only read and record;
//! * **no credentials**: everything passes through [`redact`];
//! * **never panic**: every hook is wrapped in `catch_unwind`;
// ! * **never deadlock**: the NDJSON writer has a re-entry guard;
//! * **no `std::fs` on the hot path**: `libc::open` + `libc::write`.

pub mod hooks;
pub mod plan;
mod json;
// The redaction policy lives in `crates/redact` (single source for the
// shim, the hooks payload, and the injector payload). Re-exported here so
// callers do not need to change imports.
pub use megadaemon_redact as redact;
mod sink;
mod sys;

use std::sync::{Mutex, MutexGuard, OnceLock};

use frida_gum::Gum;

// The ELF constructor only exists outside tests (in the test binary
// the payload must not auto-install).
# [cfg(not(test))]
use ctor::ctor;

// / Payload version (for the loader).
pub const VERSION: u32 = 1;

// / Gum runtime (single instance per process).
static GUM: OnceLock<Gum> = OnceLock::new();

/// The `Interceptor` (never dropped: gum detaches hooks when
// / the interceptor is dropped).
///
/// Stored behind a `Mutex` and NEVER exposed as `&'static mut`: two `&mut`
// / references to the same object would be UB (aliasing). The mutex gives exclusive access.
///
/// MEASURED (2026-12-01): the type (and its `unsafe impl Send`) live in the
/// BOUNDARY ([`sys::InterceptorBloqueado`]): no `unsafe` remains here.

static INTERCEPTOR: OnceLock<Mutex<sys::InterceptorBloqueado>> = OnceLock::new();

// / Installation report (so the call is idempotent).
static INFORME: OnceLock<hooks::Informe> = OnceLock::new();

// / Serializes installation (two threads must not hook twice concurrently).
static CERROJO: Mutex<()> = Mutex::new(());

/// Returns the gum runtime.
pub fn gum() -> &'static Gum {
    GUM.get_or_init(Gum::obtain)
}

// / Global interceptor (lives for the lifetime of the process).
fn interceptor() -> &'static Mutex<sys::InterceptorBloqueado> {
    INTERCEPTOR.get_or_init(|| Mutex::new(sys::InterceptorBloqueado(frida_gum::interceptor::Interceptor::obtain(gum()))))
}

// / Exclusive access to the interceptor (without poisoning: a panic in a hook
// / must not leave the mutex poisoned for other threads).
fn interceptor_bloqueado() -> MutexGuard<'static, sys::InterceptorBloqueado> {
    match interceptor().lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    }
}

// / NDJSON candidate paths, **in priority order**.
///
// / The first (per contract) is
/// `/data/local/tmp/megadaemon/state/hooks.ndjson`; however, the payload
// / runs inside an app process that normally **cannot** write
/// there (`/data/local/tmp` is owned by root), so we also try paths that
/// the app can write to (its `cache` dir). The path actually opened is
// / written into the first NDJSON event.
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
    // Last resort: TMPDIR from the environment (on host and CI).
    if let Ok(t) = std::env::var("TMPDIR") {
        let t = t.trim().trim_end_matches('/');
        if !t.is_empty() {
            v.push(format!("{t}/megadaemon-hooks-{uid}.ndjson"));
        }
    }
    v
}

// / Installs hooks (idempotent).
pub fn instalar() -> Result<hooks::Informe, String> {
    if let Some(i) = INFORME.get() {
        return Ok(i.clone());
    }
    let _guard = CERROJO.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = INFORME.get() {
        return Ok(i.clone());
    }
    let g = gum();
    // 1) Open NDJSON FIRST: from here on, any `open` made by the process is
    // recorded (and the re-entry guard prevents recursion).
    let candidatas = candidatas_ndjson(g);
    let ruta = sink::Sink::global().abrir(&candidatas)?;
    // 2) Standard hooks.
    let mut inter = interceptor_bloqueado();
    let mut informe = hooks::instalar(&mut inter.0, g);
    // 2b) PLAN hooks: Go functions in `.so` by address (pclntab).
    // The binary on disk is never modified: gum intercepts in memory.
    hooks::instala_plan(&mut inter.0, g, &crate::plan::ruta(), &mut informe);
    informe.ndjson = ruta.clone();
    // 3) Startup event (with full installation report).
    //    NOTE: the writer already adds `ts`, `pid`, and `tid`, so do not repeat them.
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
    // The startup event CANNOT be dropped (it tells which NDJSON path is active
    // and which hooks were installed), so write while blocking on the mutex.
    sink::Sink::global().evento_bloqueante(0, &json::une(&campos));
    let _ = INFORME.set(informe.clone());
    Ok(informe)
}

// / **Exported entry point**: can be called by the loader (e.g.
/// `dlsym`) or the library constructor.
///
/// Returns `0` if hooks were installed, `-1` otherwise.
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

// / Returns whether hooks are installed (1 = yes, 0 = no).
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

// / Auto-installs when the shared library loads (ELF constructor).
///
/// Can be disabled with `MEGADAEMON_HOOKS_AUTOSTART=0` (useful for loading
// / the library first and activating it manually later).
///
/// MEASURED (2026-11-23, crate `ctor` 1.0.14): the attribute **requires**
/// `unsafe`: `src/parse.rs` emits `compile_error!("Missing unsafe keyword in
/// #[ctor] annotation. Use #[ctor(unsafe)]")` when the function is not
/// `unsafe fn` and the attribute omits `unsafe`. Plain `#[ctor]` failed to
/// compile (breaking `build-hooks-payload` in CI).
/// The `unsafe` on `#[ctor(unsafe)]` means "may run before the Rust runtime
// / is ready"; here it is safe because the payload is loaded via `dlopen`
/// inside a process whose runtime is already initialized.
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
