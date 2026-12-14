// ! Payload hooks using **frida-gum** (official Frida bindings).
//!
// ! Actual API used (frida-gum 0.17.2 from crates.io):
//!
//! ```text
//! frida_gum::Gum::obtain()                       -> Gum
//! frida_gum::interceptor::Interceptor::obtain(&gum)
//! frida_gum::Process::obtain(&gum).find_module_by_name("libc.so")
//! Module::find_export_by_name("open")            -> Option<NativePointer>
//! Module::find_global_export_by_name("sqlite3_step")
//! Interceptor::attach(ptr, &mut listener)         -> Result<Listener>
//! InvocationContext::arg(n) / ::thread_id()       -> usize / u32
//! ```
//!
//! (In the remote-client `frida` crate there are `Module::get` and
//! `Function::by_name`; here in embedded gum, lookup is by
// ! **module + export**, matching Frida's own runtime.)

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use frida_gum::interceptor::{Interceptor, InvocationContext, InvocationListener};
use frida_gum::{Gum, Module, NativePointer};

use crate::json;
use crate::redact;
use crate::sink;
use crate::sys;

// / Single hook status entry for NDJSON reporting.
#[derive(Debug, Clone)]
pub struct InformeGancho {
    /// Hooked symbol (`open`, `sqlite3_step`, etc.).
    pub simbolo: String,
    /// Module where it was found (`libc.so`, `global`, etc.).
    pub modulo: String,
    /// Status (`instalado`, `ausente`, or `error: ...`).
    pub estado: String,
}

// / Result of installing hooks.
#[derive(Debug, Clone)]
pub struct Informe {
    // / PID of the instrumented process.
    pub pid: i32,
    // / Path of the active NDJSON file.
    pub ndjson: String,
    // / Status of each hook.
    pub ganchos: Vec<InformeGancho>,
}

impl Informe {
    /// Number of installed hooks.
    pub fn instalados(&self) -> usize {
        self.ganchos
            .iter()
            .filter(|g| g.estado == "instalado")
            .count()
    }
}

/// Map `sqlite stmt -> SQL` (to know which table each `step` touches).
fn mapa_stmt() -> &'static Mutex<HashMap<usize, String>> {
    static MAPA: OnceLock<Mutex<HashMap<usize, String>>> = OnceLock::new();
    MAPA.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Pending SQL for the current `prepare` (thread-local: `prepare` and its
// / `leave` run on the same thread, though interleaved with other threads).
thread_local! {
    static SQL_PENDIENTE: std::cell::RefCell<Option<String>> = std::cell::RefCell::new(None);
}

// / Installs all hooks and returns a report (what was installed and what
// / was absent in the process).
pub fn instalar(interceptor: &mut Interceptor, gum: &Gum) -> Informe {
    let mut informe = Informe {
        pid: sys::pid(),
        ndjson: String::new(),
        ganchos: Vec::new(),
    };

    // --- FILES (libc.so) ---------------------------------------------------
    adjunta(
        interceptor,
        gum,
        "open",
        &["libc.so"],
        FileListener {
            simbolo: "open",
            indice: 0,
        },
        &mut informe,
    );
    adjunta(
        interceptor,
        gum,
        "openat",
        &["libc.so"],
        FileListener {
            simbolo: "openat",
            indice: 1,
        },
        &mut informe,
    );
    adjunta(
        interceptor,
        gum,
        "unlink",
        &["libc.so"],
        FileListener {
            simbolo: "unlink",
            indice: 0,
        },
        &mut informe,
    );

    // --- NETWORK (libc.so) -------------------------------------------------
    adjunta(
        interceptor,
        gum,
        "connect",
        &["libc.so"],
        ConnectListener,
        &mut informe,
    );
    adjunta(
        interceptor,
        gum,
        "sendto",
        &["libc.so"],
        SendToListener,
        &mut informe,
    );
    adjunta(
        interceptor,
        gum,
        "getaddrinfo",
        &["libc.so"],
        GetAddrInfoListener,
        &mut informe,
    );

    // --- SQLITE (libsqlite3.so) --------------------------------------------
    adjunta(
        interceptor,
        gum,
        "sqlite3_open_v2",
        &["libsqlite3.so", "libsqlite.so"],
        SqliteOpenListener,
        &mut informe,
    );
    adjunta(
        interceptor,
        gum,
        "sqlite3_prepare_v2",
        &["libsqlite3.so", "libsqlite.so"],
        SqlitePrepareListener,
        &mut informe,
    );
    adjunta(
        interceptor,
        gum,
        "sqlite3_step",
        &["libsqlite3.so", "libsqlite.so"],
        SqliteStepListener,
        &mut informe,
    );
    adjunta(
        interceptor,
        gum,
        "sqlite3_finalize",
        &["libsqlite3.so", "libsqlite.so"],
        SqliteFinalizeListener,
        &mut informe,
    );

    informe
}

// / Locates the symbol: first in the listed modules, then in global
// / exports, and finally in the main binary's symbol table
// / (statically linked SQLite exports nothing).
fn localiza(gum: &Gum, simbolo: &str, mods: &[&str]) -> Option<(NativePointer, String)> {
    let process = frida_gum::Process::obtain(gum);
    for m in mods {
        if let Some(module) = process.find_module_by_name(m) {
            if let Some(p) = module.find_export_by_name(simbolo) {
                return Some((p, (*m).to_string()));
            }
        }
    }
    if let Some(p) = Module::find_global_export_by_name(simbolo) {
        return Some((p, "global".to_string()));
    }
    let main = process.main_module();
    if let Some(p) = main.find_symbol_by_name(simbolo) {
        return Some((p, "main".to_string()));
    }
    None
}

/// Attaches a listener. Both the listener and the gum `Listener` handle are
/// **leaked** (`Box::leak` / `mem::forget`): gum stores the listener pointer
// / in its vtable and the interceptor must live as long as the process (dropping
/// `Interceptor` detaches hooks).
fn adjunta<I: InvocationListener>(
    interceptor: &mut Interceptor,
    gum: &Gum,
    simbolo: &str,
    mods: &[&str],
    listener: I,
    informe: &mut Informe,
) {
    let Some((ptr, modulo)) = localiza(gum, simbolo, mods) else {
        informe.ganchos.push(InformeGancho {
            simbolo: simbolo.to_string(),
            modulo: String::new(),
            estado: "ausente".to_string(),
        });
        return;
    };
    // Allocate the `Box` BEFORE attaching: gum's vtable stores the pointer
    // to the listener, so its address must never move afterward.
    let mut boxed: Box<I> = Box::new(listener);
    match interceptor.attach(ptr, &mut *boxed) {
        Ok(handle) => {
            let _ = Box::leak(boxed);
            // MEASURED (2026-11-23, CI): frida-gum's `Listener` is NOT a
            // Box (it is a plain handle) => `Box::leak(handle)` does not
            // compile (E0308). Keep the hook alive with `mem::forget`.
            std::mem::forget(handle);
            informe.ganchos.push(InformeGancho {
                simbolo: simbolo.to_string(),
                modulo,
                estado: "instalado".to_string(),
            });
        }
        Err(e) => {
            informe.ganchos.push(InformeGancho {
                simbolo: simbolo.to_string(),
                modulo,
                estado: format!("error: {e}"),
            });
        }
    }
}

// / Wraps a hook body so panics **never** unwind across gum C frames
// / (unwinding across FFI is UB).
fn protegido(f: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

// / Emits an event to NDJSON (if the writer is active).
fn evento(tid: u32, hook: &str, evento: &str, extra: &[String]) {
    if sink::en_escritura() {
        return;
    }
    let mut campos = vec![json::campo("hook", hook), json::campo("event", evento)];
    campos.extend_from_slice(extra);
    sink::Sink::global().evento(tid, &json::une(&campos));
}

// ---------------------------------------------------------------------------
// FILES
// ---------------------------------------------------------------------------

/// Hook for `open` / `openat` / `unlink`: logs the path and action.
struct FileListener {
    simbolo: &'static str,
    /// Argument index holding the path (0 = `open`, 1 = `openat`).
    indice: u32,
}

impl InvocationListener for FileListener {
    fn on_enter(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        protegido(|| {
            let Some(ruta) = sys::lee_cstr(ctx.arg(self.indice), 4096) else {
                return;
            };
            let extra = vec![json::campo("ruta", &redact::redacta_corto(&ruta))];
            evento(ctx.thread_id(), "ficheros", self.simbolo, &extra);
        });
    }

    fn on_leave(&mut self, _ctx: InvocationContext) {}
}

// ---------------------------------------------------------------------------
// NETWORK
// ---------------------------------------------------------------------------

/// Hook for `connect`: records `host:port` (used to VERIFY endpoint
// / patching).
struct ConnectListener;

impl InvocationListener for ConnectListener {
    fn on_enter(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        protegido(|| {
            let Some((host, puerto)) = sys::sockaddr_destino(ctx.arg(1)) else {
                return;
            };
            let extra = vec![
                json::campo("host", &redact::redacta_corto(&host)),
                json::campo_num("puerto", puerto as u64),
            ];
            evento(ctx.thread_id(), "red", "connect", &extra);
        });
    }

    fn on_leave(&mut self, _ctx: InvocationContext) {}
}

/// Hook for `sendto`: records datagram destinations.
struct SendToListener;

impl InvocationListener for SendToListener {
    fn on_enter(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        protegido(|| {
            let sa = ctx.arg(4);
            if sa == 0 {
                return;
            }
            let Some((host, puerto)) = sys::sockaddr_destino(sa) else {
                return;
            };
            let extra = vec![
                json::campo("host", &redact::redacta_corto(&host)),
                json::campo_num("puerto", puerto as u64),
            ];
            evento(ctx.thread_id(), "red", "sendto", &extra);
        });
    }

    fn on_leave(&mut self, _ctx: InvocationContext) {}
}

/// Hook for `getaddrinfo`: records DNS lookups (host + service).
struct GetAddrInfoListener;

impl InvocationListener for GetAddrInfoListener {
    fn on_enter(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        protegido(|| {
            let nodo = sys::lee_cstr(ctx.arg(0), 1024).unwrap_or_default();
            let servicio = sys::lee_cstr(ctx.arg(1), 64).unwrap_or_default();
            if nodo.is_empty() && servicio.is_empty() {
                return;
            }
            let extra = vec![
                json::campo("host", &redact::redacta_corto(&nodo)),
                json::campo("servicio", &redact::redacta_corto(&servicio)),
            ];
            evento(ctx.thread_id(), "red", "getaddrinfo", &extra);
        });
    }

    fn on_leave(&mut self, _ctx: InvocationContext) {}
}

// ---------------------------------------------------------------------------
// SQLITE
// ---------------------------------------------------------------------------

/// Hook for `sqlite3_open_v2`: records the opened database file.
struct SqliteOpenListener;

impl InvocationListener for SqliteOpenListener {
    fn on_enter(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        protegido(|| {
            let Some(fichero) = sys::lee_cstr(ctx.arg(0), 4096) else {
                return;
            };
            let extra = vec![json::campo("fichero", &redact::redacta_corto(&fichero))];
            evento(ctx.thread_id(), "sqlite", "open", &extra);
        });
    }

    fn on_leave(&mut self, _ctx: InvocationContext) {}
}

/// Hook for `sqlite3_prepare_v2`: records the REDACTED query and maps it to
/// the returned `sqlite3_stmt*`.
struct SqlitePrepareListener;

impl InvocationListener for SqlitePrepareListener {
    fn on_enter(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        protegido(|| {
            let sql = sys::lee_cstr(ctx.arg(1), 8192);
            SQL_PENDIENTE.with(|c| *c.borrow_mut() = sql);
        });
    }

    fn on_leave(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        protegido(|| {
            let sql = SQL_PENDIENTE.with(|c| c.borrow_mut().take());
            let Some(sql) = sql else {
                return;
            };
            let limpia = redact::redacta_sql(&sql);
            // `ppStmt` (argument 3) is populated when leaving `prepare`.
            let stmt = leer_puntero(ctx.arg(3));
            if stmt != 0 {
                let mut mapa = match mapa_stmt().lock() {
                    Ok(g) => g,
                    Err(e) => e.into_inner(),
                };
                if mapa.len() > 1024 {
                    mapa.clear();
                }
                mapa.insert(stmt, limpia.clone());
            }
            let mut extra = vec![json::campo("sql", &limpia)];
            if let Some(tabla) = tabla_de(&limpia) {
                extra.push(json::campo("tabla", &tabla));
            }
            evento(ctx.thread_id(), "sqlite", "prepare", &extra);
        });
    }
}

/// Hook for `sqlite3_step`: records which table is touched.
struct SqliteStepListener;

impl InvocationListener for SqliteStepListener {
    fn on_enter(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        protegido(|| {
            let stmt = ctx.arg(0);
            let sql = {
                let mapa = match mapa_stmt().lock() {
                    Ok(g) => g,
                    Err(e) => e.into_inner(),
                };
                mapa.get(&stmt).cloned()
            };
            let mut extra: Vec<String> = Vec::new();
            if let Some(sql) = sql {
                if let Some(tabla) = tabla_de(&sql) {
                    extra.push(json::campo("tabla", &tabla));
                }
            }
            evento(ctx.thread_id(), "sqlite", "step", &extra);
        });
    }

    fn on_leave(&mut self, _ctx: InvocationContext) {}
}

/// Hook for `sqlite3_finalize`: cleans up the statement map.
struct SqliteFinalizeListener;

impl InvocationListener for SqliteFinalizeListener {
    fn on_enter(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        protegido(|| {
            let stmt = ctx.arg(0);
            let mut mapa = match mapa_stmt().lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            mapa.remove(&stmt);
        });
    }

    fn on_leave(&mut self, _ctx: InvocationContext) {}
}

/// Reads a pointer (a `sqlite3_stmt**` during `prepare`).
fn leer_puntero(ptr: usize) -> usize {
    // MEASURED (2026-12-01): pointer reading lives in the BOUNDARY
    // ([`crate::sys::lee_usize`]): no `unsafe` remains here.
    crate::sys::lee_usize(ptr).unwrap_or(0)
}

/// Extracts the table referenced by a query (`from`/`into`/`update`/`join`).
fn tabla_de(sql: &str) -> Option<String> {
    let bajo = sql.to_ascii_lowercase();
    for clave in ["from ", "into ", "update ", "join "] {
        if let Some(i) = bajo.find(clave) {
            let resto = &sql[i + clave.len()..];
            let ident: String = resto
                .trim_start()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
                .collect();
            if !ident.is_empty() {
                return Some(ident);
            }
        }
    }
    None
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extrae_la_tabla_de_la_consulta() {
        assert_eq!(
            tabla_de("SELECT * FROM conversations WHERE id=?").as_deref(),
            Some("conversations")
        );
        assert_eq!(
            tabla_de("insert into blobs (a) values (1)").as_deref(),
            Some("blobs")
        );
        assert_eq!(tabla_de("SELECT 1").as_deref(), None);
    }

    // ---------------------------------------------------------------------
    // DOES GUM FIRE `on_leave`?
    //
    // MEASURED (2026-11-26, mobile, Antigravity LS): the hooks NDJSON had
    // 473 lines and **ZERO** with the `ret` field (written by
    // `PlanListener::on_leave`) => only function ENTRY was recorded and
    // never the return value (e.g. the endpoint URL).
    //
    // This test verifies gum's behavior on the host: if `on_leave` does not
    // fire, the problem is in gum rather than the payload.
    // ---------------------------------------------------------------------

    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU64, Ordering};

    // MEASURED (2026-11-26, CI): shared GLOBAL counters polluted parallel
    // tests (one reset the counter while another read it), failing in CI
    // even when passing locally. Each test gets its own counters.
    static ENTER_A: AtomicU64 = AtomicU64::new(0);
    static LEAVE_A: AtomicU64 = AtomicU64::new(0);
    static ENTER_B: AtomicU64 = AtomicU64::new(0);
    static LEAVE_B: AtomicU64 = AtomicU64::new(0);

    /// Target function to hook: `#[inline(never)]` so gum can attach to it.
    ///
    /// `black_box`: MEASURED (2026-11-26, host) — without it, LLVM **elides
    // / the call** (internal pure function with constant result) so the hook
    // / never fired and the test produced a false negative.
    # [inline(never)]
    extern "C" fn objetivo(x: u64) -> u64 {
        std::hint::black_box(x) + 7
    }

    // / SECOND hook target: each test uses a distinct function because hooking
    // / the same function twice in one process breaks gum's trampoline
    // / (measured: SIGABRT with a huge allocation).
    # [inline(never)]
    extern "C" fn objetivo2(x: u64) -> u64 {
        std::hint::black_box(x) + 9
    }

    /// THIRD function: returns `&str` (Rust's ABI returns `(pointer, length)`,
    /// identical to a Go `string`, allowing us to test return-value reads).
    ///
    /// `black_box` on the argument: without it, LLVM **elides the call**
    // / (internal function, no side effects, constant result) so the hook
    // / never fired (measured: ENTER=0).
    # [inline(never)]
    #[no_mangle]
    pub extern "C" fn objetivo3(x: u64) -> &'static str {
        if std::hint::black_box(x) == 7 {
            "https://endpoint.de.prueba/v1/x"
        } else {
            "https://otro.de.prueba/"
        }
    }

    /// FOURTH function (another `&str`): each test hooks a DISTINCT function
    // / because hooking the same symbol twice in one process breaks gum's
    // / trampoline (measured: SIGABRT) and CI tests run in PARALLEL.
    # [inline(never)]
    #[no_mangle]
    pub extern "C" fn objetivo4(x: u64) -> &'static str {
        if std::hint::black_box(x) == 7 {
            "https://otro.de.prueba/v1/x"
        } else {
            "https://cuarto.de.prueba/"
        }
    }

    // / Entry/exit counter backed by per-test atomic counters.
    struct Contador {
        enter: &'static AtomicU64,
        leave: &'static AtomicU64,
    }

    impl Contador {
        fn nuevo(enter: &'static AtomicU64, leave: &'static AtomicU64) -> Self {
            Self { enter, leave }
        }
    }

    impl InvocationListener for Contador {
        fn on_enter(&mut self, _ctx: InvocationContext) {
            self.enter.fetch_add(1, Ordering::SeqCst);
        }
        fn on_leave(&mut self, _ctx: InvocationContext) {
            self.leave.fetch_add(1, Ordering::SeqCst);
        }
    }

    // / The NDJSON writer is a global SINGLETON => two tests opening it with
    /// different paths overwrite each other (the last `abrir` swaps `fd`).
    // / MEASURED (2026-11-26, CI): this lock serializes tests that use it.
    static CERROJO_SINK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn cerrojo_sink() -> std::sync::MutexGuard<'static, ()> {
        match CERROJO_SINK.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        }
    }

    #[test]
    fn gum_llama_a_on_leave_al_salir_de_la_funcion() {
        let mut inter = crate::interceptor_bloqueado();
        let addr = objetivo as extern "C" fn(u64) -> u64;
        let ptr = frida_gum::NativePointer(addr as *mut c_void);
        let mut l = Contador::nuevo(&ENTER_A, &LEAVE_A);
        let handle = inter
            .0
            .attach(ptr, &mut l)
            .expect("gum no pudo enganchar la función de prueba");
        let r = objetivo(35);
        assert_eq!(r, 42, "la función hookeada no se puede llamar");
        assert_eq!(ENTER_A.load(Ordering::SeqCst), 1, "on_enter no se disparó");
        assert_eq!(
            LEAVE_A.load(Ordering::SeqCst),
            1,
            "on_leave NO se disparó (gum no llama al callback de salida)"
        );
        drop(handle);
    }

    /// Exercises the payload's real `PlanListener` against a temporary NDJSON:
    /// it must emit both an ENTRY line (`args`) and an EXIT line (`ret`).
    ///
    /// MEASURED (2026-11-26, mobile, Antigravity LS): inside the LS only
    // / entry was logged, so return values (e.g. endpoint URL) were invisible.
    #[test]
    fn el_plan_listener_escribe_el_retorno_de_la_llamada() {
        let _cerrojo = cerrojo_sink();
        let mut inter = crate::interceptor_bloqueado();
        let dir = std::env::temp_dir().join(format!("md_plan_listener_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("eventos.ndjson");
        let _ = std::fs::remove_file(&ruta);
        let cand = vec![ruta.to_string_lossy().to_string()];
        let abierta = sink::Sink::global().abrir(&cand).expect("no se pudo abrir el NDJSON");
        assert_eq!(abierta, cand[0]);

        let addr = objetivo2 as extern "C" fn(u64) -> u64;
        let ptr = frida_gum::NativePointer(addr as *mut c_void);
        let mut l = PlanListener {
            id: "objetivo".to_string(),
            tarea: "observar".to_string(),
            valor: None,
        };
        let handle = inter
            .0
            .attach(ptr, &mut l)
            .expect("gum no pudo enganchar la función de prueba");
        let r = objetivo2(33);
        assert_eq!(r, 42);
        drop(handle);

        let txt = std::fs::read_to_string(&ruta).unwrap_or_default();
        let lineas: Vec<&str> = txt.lines().filter(|l| !l.trim().is_empty()).collect();
        assert!(
            lineas.iter().any(|l| l.contains("\"args\"")),
            "no se escribió la línea de ENTRADA: {txt}"
        );
        assert!(
            lineas.iter().any(|l| l.contains("\"ret\"")),
            "no se escribió la línea de SALIDA (ret): {txt}"
        );
        let _ = std::fs::remove_file(&ruta);
    }

    /// A function returning a `string` (ptr+len) must also trigger `on_leave`
    /// (measured: `ret` capture depends on it).
    #[test]
    fn una_funcion_que_devuelve_una_string_tambien_dispara_on_leave() {
        let mut inter = crate::interceptor_bloqueado();
        let addr = objetivo3 as extern "C" fn(u64) -> &'static str;
        let ptr = frida_gum::NativePointer(addr as *mut c_void);
        let mut l = Contador::nuevo(&ENTER_B, &LEAVE_B);
        let h = inter.0.attach(ptr, &mut l).expect("attach");
        let r = objetivo3(7);
        assert_eq!(r, "https://endpoint.de.prueba/v1/x");
        assert_eq!(ENTER_B.load(Ordering::SeqCst), 1, "on_enter no se disparó");
        assert_eq!(LEAVE_B.load(Ordering::SeqCst), 1, "on_leave no se dispara");
        drop(h);
    }

    /// The `string` returned by the function (ptr+len, matching Go) must be
    /// read from memory and written to NDJSON.
    ///
    /// MEASURED (2026-11-26, mobile): `GetEndpointURL` returns the endpoint
    // / URL; without this we cannot observe WHICH URL the LS uses.
    #[test]
    fn el_plan_listener_lee_la_string_que_devuelve_la_funcion() {
        // The NDJSON writer is global: this lock serializes tests that use it
        // (MEASURED 2026-11-26 in CI: without it, concurrent tests clobber
        // `fd` and the loser fails).
        let _cerrojo = cerrojo_sink();
        // The interceptor is also global: lock it BEFORE opening NDJSON so no
        // other test swaps `fd` mid-test.
        let mut inter = crate::interceptor_bloqueado();
        let dir = std::env::temp_dir().join(format!("md_plan_str_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("eventos.ndjson");
        let _ = std::fs::remove_file(&ruta);
        let cand = vec![ruta.to_string_lossy().to_string()];
        sink::Sink::global()
            .abrir(&cand)
            .expect("no se pudo abrir el NDJSON");

        let addr = objetivo4 as extern "C" fn(u64) -> &'static str;
        let ptr = frida_gum::NativePointer(addr as *mut c_void);
        let mut l = PlanListener {
            id: "endpoint".to_string(),
            tarea: "observar".to_string(),
            valor: None,
        };
        let handle = inter
            .0
            .attach(ptr, &mut l)
            .expect("gum no pudo enganchar la función de prueba");
        let r = objetivo4(7);
        assert_eq!(r, "https://otro.de.prueba/v1/x");
        drop(handle);
        let txt = std::fs::read_to_string(&ruta).unwrap_or_default();
        assert!(
            txt.contains("\"ret_str\""),
            "no se escribió el retorno como texto: {txt}"
        );
        assert!(
            txt.contains("otro.de.prueba"),
            "el texto del retorno no es el esperado: {txt}"
        );
        let _ = std::fs::remove_file(&ruta);
    }
}


// ---------------------------------------------------------------------------
// GO PLAN HOOKS (pclntab addresses)
// ---------------------------------------------------------------------------

// / Listener for a plan hook: records arguments and return value into NDJSON.
/// **Does not alter control flow** when observing: the target `.so` keeps
// / running normally.
pub struct PlanListener {
    // / Short hook name (appears in NDJSON).
    pub id: String,
    /// Action taken on call (`observar`, `sustituir_url`).
    pub tarea: String,
    // / Replacement return bytes (hex) when overriding.
    pub valor: Option<Vec<u8>>,
}

impl InvocationListener for PlanListener {
    fn on_enter(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        let tid = ctx.thread_id();
        let id = self.id.clone();
        let tarea = self.tarea.clone();
        protegido(|| {
            let args: Vec<String> = (0..6).map(|i| format!("0x{:x}", ctx.arg(i))).collect();
            let extra = vec![
                json::campo("id", &id),
                json::campo("tarea", &tarea),
                json::campo("args", &args.join(" ")),
            ];
            evento(tid, "plan", &id, &extra);
        });
    }

    fn on_leave(&mut self, ctx: InvocationContext) {
        if sink::en_escritura() {
            return;
        }
        let tid = ctx.thread_id();
        let id = self.id.clone();
        let tarea = self.tarea.clone();
        let valor = self.valor.clone();
        protegido(|| {
            // MEASURED (2026-11-26, mobile, Antigravity LS): NDJSON had
            // 473 lines and NONE with `ret` => function return values were
            // invisible. Write a minimal `leave` marker FIRST so we can
            // distinguish "`on_leave` did not fire" from "return unreadable".
            let marca = vec![
                json::campo("id", &id),
                json::campo("tarea", &tarea),
                json::campo("leave", "1"),
            ];
            evento(tid, "plan_leave", &id, &marca);

            let rv = ctx.return_value();
            // MEASURED (2026-11-26, host): `ctx.arg(n)` returns ENTRY
            // registers even inside `on_leave` => Go `string` returns
            // (ptr + len) could not be read through it. Read CPU CONTEXT
            // directly: x0/x1 on AArch64, rax/rdx on x86_64.
            let (ptr, len) = registros_retorno(&ctx);
            let mut extra = vec![
                json::campo("id", &id),
                json::campo("tarea", &tarea),
                json::campo("ret", &format!("0x{:x}", rv)),
                json::campo("ret_len", &format!("{len}")),
            ];
            // A Go `string` return occupies TWO registers: pointer (x0) and
            // length (x1). Because the payload runs INSIDE the target process,
            // it can read those bytes directly.
            // MEASURED (2026-11-26): this yields the endpoint URL.
            if let Some(s) = lee_string_go(ptr, len) {
                extra.push(json::campo("ret_str", &redact::redacta_corto(&s)));
            }
            if let Some(v) = valor {
                // A Go `string` return occupies TWO registers: pointer (x0)
                // and length (x1). Write the replacement bytes into process
                // memory and update both registers.
                let largo_viejo = len;
                match escribir_en_el_proceso(&v) {
                    Some(p) => {
                        ctx.set_return_value(p);
                        // The second register (length) applies to the Go
                        // AArch64 ABI; x86_64 C ABI does not use it here.
                        // MEASURED (2026-11-26): update register x1 directly,
                        // NOT `arg(1)` (which is the ENTRY register).
                        #[cfg(target_arch = "aarch64")]
                        {
                            let mut cc = ctx.cpu_context();
                            let _ = cc.set_reg(1, v.len() as u64);
                        }
                        extra.push(json::campo("sustituto", &format!("0x{:x}", p)));
                        extra.push(json::campo("len_viejo", &format!("{largo_viejo}")));
                        extra.push(json::campo("len_nuevo", &format!("{}", v.len())));
                    }
                    None => {
                        extra.push(json::campo("sustitucion", "no se pudo escribir en memoria"));
                    }
                }
            }
            evento(tid, "plan", &id, &extra);
        });
    }
}

// / Returns the TWO RETURN registers: `(pointer, length)` in the Go ABI.
///
/// MEASURED (2026-11-26, host): `ctx.arg(n)` reads ENTRY registers even inside
/// `on_leave` => `arg(0)/arg(1)` returned arguments instead of return values
/// (causing `ret_str` to stay empty). The CPU context holds actual return
// / registers: `x0/x1` on AArch64 and `rax/rdx` on x86_64.
fn registros_retorno(ctx: &InvocationContext) -> (usize, usize) {
    let cc = ctx.cpu_context();
    #[cfg(target_arch = "aarch64")]
    {
        (cc.reg(0) as usize, cc.reg(1) as usize)
    }
    #[cfg(target_arch = "x86_64")]
    {
        (cc.rax() as usize, cc.rdx() as usize)
    }
    # [cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        let _ = cc;
        (ctx.return_value(), 0)
    }
}

/// Reads a Go `string` (pointer + length) from target process memory.
///
/// MEASURED (2026-11-26, mobile): `GetEndpointURL` returns the endpoint URL as
/// a Go `string` (`x0` = pointer, `x1` = length). Because the payload executes
// / INSIDE the instrumented process, it reads the bytes without ptrace.
///
// / **Safety**: return registers of non-string functions hold garbage (on host
/// tests `rdx` held arbitrary values) => raw dereferencing causes SIGSEGV
// / (measured). Reading via `pread` on `/proc/self/mem` safely returns -1
/// (`EIO`) on unmapped addresses without raising a signal.
fn lee_string_go(ptr: usize, len: usize) -> Option<String> {
    if ptr == 0 || len == 0 || len > 8192 {
        return None;
    }
    let fd = fd_memoria()?;
    let mut buf = vec![0u8; len];
    // MEASURED (2026-12-01): `pread` lives in the BOUNDARY
    // ([`crate::sys::pread`]).
    let n = crate::sys::pread(fd, &mut buf, ptr as i64);
    if n != len as isize {
        return None;
    }
    std::str::from_utf8(&buf).ok().map(|s| s.to_string())
}

/// Cached descriptor for `/proc/self/mem` (opened once and reused).
fn fd_memoria() -> Option<i32> {
    static FD: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    // MEASURED (2026-12-01): `open` lives in the BOUNDARY
    // ([`crate::sys::abrir_lectura`]).
    let fd = *FD.get_or_init(|| crate::sys::abrir_lectura("/proc/self/mem"));
    if fd < 0 {
        None
    } else {
        Some(fd)
    }
}

// / Writes bytes into process memory and returns the mapped address.
///
/// Uses an anonymous `mmap` in the current process: the Go runtime reads it
/// like any normal `string`, and Go's GC never frees it because it is outside
// / the Go heap.
fn escribir_en_el_proceso(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() {
        return None;
    }
    let largo = bytes.len().max(16);
    // MEASURED (2026-12-01): `mmap` lives in the BOUNDARY
    // ([`crate::sys::mmap_anon`]).
    let p = match crate::sys::mmap_anon(largo) {
        Some(p) => p,
        None => return None,
    };
    // MEASURED (2026-12-01): in-process memory copy lives in the BOUNDARY
    // ([`crate::sys::copiar_en_proceso`]).
    crate::sys::copiar_en_proceso(p, bytes);
    Some(p)
}

// / Installs plan hooks: each line specifies the module and ELF virtual address;
// / we add the module's runtime load base in the live process and attach gum.
///
/// The `.so` on disk is **never modified**: gum patches in memory only, so
// / the app keeps running its intact binary.
pub fn instala_plan(
    interceptor: &mut Interceptor,
    gum: &Gum,
    ruta_plan: &str,
    informe: &mut Informe,
) {
    let objetivos = crate::plan::lee(ruta_plan);
    if objetivos.is_empty() {
        return;
    }
    let process = frida_gum::Process::obtain(gum);
    let mods = process.enumerate_modules();
    for o in objetivos {
        let base_nombre = o.modulo.rsplit('/').next().unwrap_or(&o.modulo).to_string();
        let Some(m) = mods
            .iter()
            .find(|m| m.path() == o.modulo)
            .or_else(|| mods.iter().find(|m| m.name() == base_nombre))
        else {
            informe.ganchos.push(InformeGancho {
                simbolo: o.id.clone(),
                modulo: o.modulo.clone(),
                estado: "modulo ausente".to_string(),
            });
            continue;
        };
        // frida-gum 0.17: `NativePointer` has no `.add()`; it is a newtype
        // over `*mut c_void`, so compute the offset with 64-bit arithmetic.
        let base = m.range().base_address().0 as u64;
        let addr = frida_gum::NativePointer((base + o.va_elf) as *mut libc::c_void);
        let mut boxed: Box<PlanListener> = Box::new(PlanListener {
            id: o.id.clone(),
            tarea: o.tarea.clone(),
            valor: o.valor.clone(),
        });
        match interceptor.attach(addr, &mut *boxed) {
            Ok(handle) => {
                std::mem::forget(handle);
                let _ = Box::leak(boxed);
                informe.ganchos.push(InformeGancho {
                    simbolo: o.id.clone(),
                    modulo: m.path(),
                    estado: format!("instalado en 0x{:x}", addr),
                });
            }
            Err(e) => {
                informe.ganchos.push(InformeGancho {
                    simbolo: o.id.clone(),
                    modulo: m.path(),
                    estado: format!("error: {e}"),
                });
            }
        }
    }
}
