// ! The payload hooks, with **frida-gum** (official Frida bindings).
//!
// ! REAL API used (frida-gum 0.17.2, the one from crates.io):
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
//! (En el crate `frida` —el de cliente remoto— existen `Module::get` y
//! `Function::by_name`; aquí, en gum embebido, la búsqueda es por
// ! **module + export**, which is what Frida's own runtime does.)

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use frida_gum::interceptor::{Interceptor, InvocationContext, InvocationListener};
use frida_gum::{Gum, Module, NativePointer};

use crate::json;
use crate::redact;
use crate::sink;
use crate::sys;

// / How to call a hook in NDJSON.
#[derive(Debug, Clone)]
pub struct InformeGancho {
    /// Símbolo hookeado (`open`, `sqlite3_step`…).
    pub simbolo: String,
    /// Módulo donde se encontró (`libc.so`, `global`…).
    pub modulo: String,
    /// `instalado`, `ausente` o `error: …`.
    pub estado: String,
}

// / Result of installing the hooks.
#[derive(Debug, Clone)]
pub struct Informe {
    // / PID of the instrumented process.
    pub pid: i32,
    // / Path of the NDJSON where it is being written.
    pub ndjson: String,
    // / Status of each hook.
    pub ganchos: Vec<InformeGancho>,
}

impl Informe {
    /// Número de hooks instalados.
    pub fn instalados(&self) -> usize {
        self.ganchos
            .iter()
            .filter(|g| g.estado == "instalado")
            .count()
    }
}

/// Mapa `stmt de sqlite -> SQL` (para saber qué tabla toca cada `step`).
fn mapa_stmt() -> &'static Mutex<HashMap<usize, String>> {
    static MAPA: OnceLock<Mutex<HashMap<usize, String>>> = OnceLock::new();
    MAPA.get_or_init(|| Mutex::new(HashMap::new()))
}

/// SQL pendiente del `prepare` actual (por hilo: `prepare` y su `leave`
// / occur in the same thread, but can be interleaved with another thread).
thread_local! {
    static SQL_PENDIENTE: std::cell::RefCell<Option<String>> = std::cell::RefCell::new(None);
}

// / Install all hooks.  Returns the report (what was installed and what
// / was not found in the process).
pub fn instalar(interceptor: &mut Interceptor, gum: &Gum) -> Informe {
    let mut informe = Informe {
        pid: sys::pid(),
        ndjson: String::new(),
        ganchos: Vec::new(),
    };

    // --- FICHEROS (libc.so) ------------------------------------------------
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

    // --- NETWORK (libc.so) -----------------------------------------------------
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

// / Look for the symbol: first in the indicated modules, then in the
// /global exports and finally in the binary symbol table
// /main (statically linked SQLite does not export anything).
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

/// Adjunta un listener.  El listener y el `Listener` que devuelve gum se
/// **fugan** (`Box::leak`): gum guarda el puntero al listener en su vtable y
// / the interceptor must live as long as the process lives (if not, upon releasing the
/// `Interceptor` se desenganchan los hooks).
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
    // El `Box` se crea ANTES de adjuntar: la vtable de gum guarda el
    // pointer to the listener, so its address cannot change later.
    let mut boxed: Box<I> = Box::new(listener);
    match interceptor.attach(ptr, &mut *boxed) {
        Ok(handle) => {
            let _ = Box::leak(boxed);
            // MEASURED (2026-11-23, CI): el `Listener` de frida-gum NO es un
            // Box (es un handle plano) => `Box::leak(handle)` no compila
            // (E0308).  For the hook to stay alive you have to FORGET IT
            // (`mem::forget`), no filtrarlo.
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

// / Wraps the body of a hook: **never** lets a panic pass through the
// / gum C frames (a panic unwinding for C is UB).
fn protegido(f: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

// / Emit an event to the NDJSON (if the writer is active).
fn evento(tid: u32, hook: &str, evento: &str, extra: &[String]) {
    if sink::en_escritura() {
        return;
    }
    let mut campos = vec![json::campo("hook", hook), json::campo("event", evento)];
    campos.extend_from_slice(extra);
    sink::Sink::global().evento(tid, &json::une(&campos));
}

// ---------------------------------------------------------------------------
// FICHEROS
// ---------------------------------------------------------------------------

/// Hook de `open` / `openat` / `unlink`: registra la ruta y la acción.
struct FileListener {
    simbolo: &'static str,
    /// Índice del argumento que contiene la ruta (0 = `open`, 1 = `openat`).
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
// GRID
// ---------------------------------------------------------------------------

/// Hook de `connect`: registra `host:puerto` (sirve para VERIFICAR el parche
// / of the endpoint).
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

/// Hook de `sendto`: registra el destino del datagrama.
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

/// Hook de `getaddrinfo`: registra la resolución de nombre (host + servicio).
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

/// Hook de `sqlite3_open_v2`: registra el fichero de base de datos.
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

/// Hook de `sqlite3_prepare_v2`: registra la consulta (REDACTADA) y la
/// asocia al `sqlite3_stmt*` que devuelve.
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
            // `ppStmt` (argumento 3) ya está escrito al salir de `prepare`.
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

/// Hook de `sqlite3_step`: registra la tabla que se está tocando.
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

/// Hook de `sqlite3_finalize`: limpia el mapa de sentencias.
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

/// Lee un puntero (un `sqlite3_stmt**` en `prepare`).
fn leer_puntero(ptr: usize) -> usize {
    // MEASURED (2026-12-01): pointer reading lives on the FRONTIER
    // ([`crate::sys::lee_usize`]): aquí no queda ningún `unsafe`.
    crate::sys::lee_usize(ptr).unwrap_or(0)
}

/// Tabla que toca una consulta (`from`/`into`/`update`/`join`).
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

    # [test]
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
    // ¿DISPARA GUM `on_leave`?
    //
    // MEASURED (2026-11-26, móvil, LS de Antigravity): el NDJSON de hooks
    // tenía 473 líneas y **CERO** con el campo `ret` (el que escribe
    // `PlanListener::on_leave`) ⇒ sólo se registraba la ENTRADA de cada
    // call and never return.  Without the return you cannot read the
    // value returned by the function (e.g. the endpoint URL).
    //
    // Este test mide el comportamiento de gum en el host: si `on_leave` no
    // is triggered, the problem is NOT with the payload but with the hook.
    // ---------------------------------------------------------------------

    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU64, Ordering};

    // MEASURED (2026-11-26, CI): with GLOBAL counters the tests are
    // contaminated (one reset the counter while another read it) ⇒
    // failure in the IC and not locally.  Each test has its own.
    static ENTER_A: AtomicU64 = AtomicU64::new(0);
    static LEAVE_A: AtomicU64 = AtomicU64::new(0);
    static ENTER_B: AtomicU64 = AtomicU64::new(0);
    static LEAVE_B: AtomicU64 = AtomicU64::new(0);

    /// Función a hookear: `#[inline(never)]` para que gum la pueda enganchar.
    ///
    /// `black_box`: MEASURED (2026-11-26, host) — sin él, LLVM **elimina la
    // / call** (the function is internal, without effects and its result is
    // / constant) ⇒ the hook was never fired and the test was false.
    # [inline(never)]
    extern "C" fn objetivo(x: u64) -> u64 {
        std::hint::black_box(x) + 7
    }

    // / SECOND function to hook: each test uses a different one because hooking
    // / twice the SAME one breaks the gum trampoline in the same process
    // / (measured: SIGABRT with a giant reserve).
    # [inline(never)]
    extern "C" fn objetivo2(x: u64) -> u64 {
        std::hint::black_box(x) + 9
    }

    /// TERCERA función: devuelve una `&str` (en Rust el ABI devuelve
    /// (puntero, longitud) IGUAL que una `string` de Go ⇒ sirve para probar
    // / the reading of the return).
    ///
    /// `black_box` en el argumento: sin él, LLVM **elimina la llamada**
    // / (internal function, no effects, constant result) ⇒ the hook is not
    // / never fired and the test was false (measured: ENTER=0).
    # [inline(never)]
    #[no_mangle]
    pub extern "C" fn objetivo3(x: u64) -> &'static str {
        if std::hint::black_box(x) == 7 {
            "https://endpoint.de.prueba/v1/x"
        } else {
            "https://otro.de.prueba/"
        }
    }

    /// CUARTA función (otra `&str`): cada test hookea una DISTINTA porque
    // / hooking the same thing twice in the same process breaks the trampoline
    // / of gum (measured: SIGABRT with a giant reserve) and IQ tests
    // / run in PARALLEL.
    # [inline(never)]
    #[no_mangle]
    pub extern "C" fn objetivo4(x: u64) -> &'static str {
        if std::hint::black_box(x) == 7 {
            "https://otro.de.prueba/v1/x"
        } else {
            "https://cuarto.de.prueba/"
        }
    }

    // / Input/output counter, with its OWN counters.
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

    // / The NDJSON writer is a global SINGLTON ⇒ two tests to open it
    /// con rutas distintas se pisan (el último `abrir` cambia el `fd`).
    // / MEASURED (2026-11-26, CI): that is why the tests that use it are serialized
    // / with this lock.
    static CERROJO_SINK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn cerrojo_sink() -> std::sync::MutexGuard<'static, ()> {
        match CERROJO_SINK.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        }
    }

    # [test]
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

    /// El MISMO `PlanListener` del payload, contra un NDJSON temporal: tiene
    /// que escribir una línea de ENTRADA (`args`) y otra de SALIDA (`ret`).
    ///
    /// MEASURED (2026-11-26, móvil, LS de Antigravity): en el LS sólo se
    // / wrote the input ⇒ the return of the function (e.g. the URL of the
    // /endpoint) was never seen.
    # [test]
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

    /// Una función que devuelve una `string` (ptr+len) también dispara el
    /// `on_leave` (medido: el `ret` depende de él).
    # [test]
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

    /// La `string` que devuelve la función (ptr+len, como en Go) tiene que
    /// leerse y escribirse en el NDJSON.
    ///
    /// MEASURED (2026-11-26, móvil): `GetEndpointURL` devuelve la URL del
    // /endpoint; Without this you cannot see WHAT URL the LS uses.
    # [test]
    fn el_plan_listener_lee_la_string_que_devuelve_la_funcion() {
        // The NDJSON writer is global: this lock serializes the tests that
        // they use it (MEASURED 2026-11-26 in CI: without it, the two tests overlap
        // el `fd` y el que pierde falla).
        let _cerrojo = cerrojo_sink();
        // The interceptor is also global: it is taken BEFORE opening the NDJSON
        // para que el `fd` no lo cambie otro test mientras éste corre.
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
// HOOKS GO PLAN (pclntab directions)
// ---------------------------------------------------------------------------

// / Listener of a plan hook: records the call (arguments and return)
/// en el NDJSON.  **No toca el flujo**: el `.so` real sigue ejecutándose
// / equal (this is "letting go" of the original).
pub struct PlanListener {
    // / Short name of the hook (appears in NDJSON).
    pub id: String,
    /// Qué se hace con la llamada (`observar`, `sustituir_url`).
    pub tarea: String,
    // / Value to return (hex) if the task replaces.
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
            // MEASURED (2026-11-26, móvil, LS de Antigravity): el NDJSON tenía
            // 473 líneas y NINGUNA con `ret` ⇒ no se veía el retorno de
            // no function.  Here a minimum line is written FIRST
            // (marcador `leave`) para poder distinguir "on_leave no se
            // fires" from "return could not be read".
            let marca = vec![
                json::campo("id", &id),
                json::campo("tarea", &tarea),
                json::campo("leave", "1"),
            ];
            evento(tid, "plan_leave", &id, &marca);

            let rv = ctx.return_value();
            // MEASURED (2026-11-26, host): `ctx.arg(n)` devuelve los registros
            // ENTRANCE even at the EXIT point ⇒ the return of a
            // `string` (puntero + longitud) NO se podía leer con él.  Hay que
            // read CPU CONTEXT: x0/x1 on AArch64, rax/rdx on x86_64.
            let (ptr, len) = registros_retorno(&ctx);
            let mut extra = vec![
                json::campo("id", &id),
                json::campo("tarea", &tarea),
                json::campo("ret", &format!("0x{:x}", rv)),
                json::campo("ret_len", &format!("{len}")),
            ];
            // El retorno de una `string` de Go son DOS registros: el puntero
            // (x0) and the length (x1).  The payload lives INSIDE the process
            // instrumented ⇒ can read those bytes directly.
            // MEASURED (2026-11-26): This is what returns the endpoint URL.
            if let Some(s) = lee_string_go(ptr, len) {
                extra.push(json::campo("ret_str", &redact::redacta_corto(&s)));
            }
            if let Some(v) = valor {
                // El retorno de una `string` de Go son DOS registros:
                // the pointer (x0) and the length (x1).  We write the bytes
                // new ones in process memory and we change both.
                let largo_viejo = len;
                match escribir_en_el_proceso(&v) {
                    Some(p) => {
                        ctx.set_return_value(p);
                        // The second record (length) only exists in the
                        // Go ABI (AArch64).  On x86_64 the C ABI does not use it.
                        // MEASURED (2026-11-26): you have to touch the REGISTRATION (x1),
                        // no `arg(1)` (que es el registro de ENTRADA).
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

// / The TWO RETURN registers: (pointer, length) in the Go ABI.
///
/// MEASURED (2026-11-26, host): `ctx.arg(n)` lee los registros de ENTRADA
/// incluso en el punto de SALIDA ⇒ con `arg(0)/arg(1)` se leía el
/// ARGUMENTO y no el retorno (y por eso no aparecía ningún `ret_str`).
// / The CPU context does have the return value: x0/x1 in AArch64 and
/// rax/rdx en x86_64.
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

/// Lee una `string` de Go (puntero + longitud) de la memoria del proceso.
///
/// MEASURED (2026-11-26, móvil): `GetEndpointURL` devuelve la URL del endpoint
/// como `string` (x0=puntero, x1=longitud).  El payload se ejecuta DENTRO del
// /instrumented process, so it can read the bytes without ptrace.
///
// / **Security**: The return records of a function that does NOT return a
/// string son basura (en el test de host, `rdx` valía cualquier cosa) ⇒
// / reading them bareback causes a SIGSEGV (measured).  That is why it is read from
/// `/proc/self/mem` con `pread`: si la dirección no está mapeada, `pread`
// / returns -1 (EIO) and no signal.
fn lee_string_go(ptr: usize, len: usize) -> Option<String> {
    if ptr == 0 || len == 0 || len > 8192 {
        return None;
    }
    let fd = fd_memoria()?;
    let mut buf = vec![0u8; len];
    // MEDIDO (2026-12-01): el `pread` vive en la FRONTERA
    // ([`crate::sys::pread`]).
    let n = crate::sys::pread(fd, &mut buf, ptr as i64);
    if n != len as isize {
        return None;
    }
    std::str::from_utf8(&buf).ok().map(|s| s.to_string())
}

/// El descriptor de `/proc/self/mem` (se abre una vez y se reutiliza).
fn fd_memoria() -> Option<i32> {
    static FD: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    // MEDIDO (2026-12-01): el `open` vive en la FRONTERA
    // ([`crate::sys::abrir_lectura`]).
    let fd = *FD.get_or_init(|| crate::sys::abrir_lectura("/proc/self/mem"));
    if fd < 0 {
        None
    } else {
        Some(fd)
    }
}

// / Writes bytes to process memory and returns the address.
///
/// `mmap` del propio proceso: la memoria es real para el binario objetivo
/// (el Go runtime la lee como un `string` normal), y no la recicla el GC
// / because it is not memory managed by Go.
fn escribir_en_el_proceso(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() {
        return None;
    }
    let largo = bytes.len().max(16);
    // MEDIDO (2026-12-01): el `mmap` vive en la FRONTERA
    // ([`crate::sys::mmap_anon`]).
    let p = match crate::sys::mmap_anon(largo) {
        Some(p) => p,
        None => return None,
    };
    // MEASURED (2026-12-01): The in-memory copy of the process lives in the
    // FRONTERA ([`crate::sys::copiar_en_proceso`]).
    crate::sys::copiar_en_proceso(p, bytes);
    Some(p)
}

// / Install the plan hooks: each line says which module the program is in
// / function and its VA in the ELF; here the base of the module is added **in the
// / live process** (the load bias) and is hooked with gum.
///
/// El `.so` original **no se modifica**: gum intercepta en memoria, así que
// / the app continues using its intact binary.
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
        // frida-gum 0.17: `NativePointer` no tiene `add`; es un newtype
        // sobre `*mut c_void` => se desplaza en aritmética de 64 bits.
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
