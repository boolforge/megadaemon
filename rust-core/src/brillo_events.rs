// ! Mobile brightness monitoring **by events** (SM-G998B, One UI 6).
//!
// ! WHY THIS MODULE
//! --------------------
// ! The shim of brilliance (v15) **probed**: the watchman read the brilliance every
// ! 15 s ⇒ 5 interactions with the mobile phone per cycle (MEASURED).  That's a
// ! constant cost and, in addition, it arrives late.
//!
// ! The good way on Android is for **the system itself to warn**. and notify by
// ! file: both the settings provider and the display manager
//! reescriben su estado con `AtomicFile` (escriben un temporal y lo
// ! rename), so **every brightness change leaves a mark on the disk**
// ! which can be monitored with **inotify** ⇒ notification in milliseconds,
// ! **zero probes, zero JVM, zero injections**.
//!
// ! WHAT IS WATCHED (measured on the SM-G998B)
//! ------------------------------------------
//! * `/data/system/users/0/settings_system.xml` — el proveedor de ajustes:
// !   here drop the system slider, daemon power policy
//!   (`settings put system screen_brightness`) y el modo
//!   (`screen_brightness_mode`).
//! * `/data/system/display-manager-state.xml` — el gestor de display: aquí
//!   cae `cmd display set-brightness` (AOSP 14: `PersistentDataStore.java:972`).
//!
//! `settings list system` **no funciona** en este firmware (MEASURED:
// ! returns empty) ⇒ XML is also the reliable reading path.
//!
// ! THE REAL SHIM (hook) AND ITS BRIDGE
//! -----------------------------------
//! Un hook ART sobre un método Java de `system_server` **no es viable hoy**
//! con este repo: el payload (`crates/hooks-payload`) es frida-gum puro, sin
//! puente Java (`docs/RE_GASTO_DATOS_JAZZTEL.md` §C.2; backlog J/K) ⇒ no
//! puede enganchar un `ArtMethod`.
//!
// ! That's why this module leaves **the bridge ready**: a **FIFO** in
//! `/data/local/tmp/megadaemon/brillo.fifo` donde un shim (hook o binario
// !helper) writes one line per event.  The daemon consumes it **blocking**
// ! (0 polls).  The day the Java bridge exists, the shim is a line of
// ! writing and **you don't have to touch the daemon**.
//!
// ! LINE FORMAT (one per event, NDJSON minimum)
//! --------------------------------------------------
//! ```text
//! {"ts":1795737000,"fuente":"fifo","clave":"screen_brightness","valor":"247"}
//! ```
//! Se acepta también la forma mínima `clave=valor` (una por línea).
//!
// ! (b) THE TECHNICAL PATH OF THE HOOK, WITH ITS MEASUREMENT
//! ----------------------------------------------
//! **Dónde enganchar** (AOSP 14, rama `android14-release`, leída):
//!
// ! | What do you want to notify | Exact class and method | Evidence |
//! |---|---|---|
//! | el **valor** de brillo cambió | `com.android.server.display.BrightnessSetting#setBrightness(float)` | `BrightnessSetting.java:103`; la llama `DisplayPowerController#setBrightness` (`:2673`) y el deslizador del sistema (`SystemUI/.../settings/brightness/BrightnessController.java:342` → `DisplayManagerService$LocalService#setBrightness` → `DisplayManagerService.java:3985`) |
//! | el **modo** (manual/auto) cambió | `com.android.server.display.DisplayPowerController#handleBrightnessModeChange()` | `DisplayPowerController.java:2626-2636` (lee `SCREEN_BRIGHTNESS_MODE` y decide `mUseAutoBrightness`) |
//! | el ALS quiso cambiar el brillo | `com.android.server.display.AutomaticBrightnessController#updateAutoBrightness(boolean, boolean)` | `AutomaticBrightnessController.java:916` |
//!
//! **Cómo se llega al `ArtMethod`** (el camino real, con su fragility):
//!
//! 1. `dlopen("libart.so")` → `dlsym("_ZN3art6Runtime9CurrentEP")` (exportado)
//!    → `Runtime::Current()->GetClassLinker()` (exportado);
//! 2. `ClassLinker` → la `Class` de `com.android.server.display.*`;
//! 3. `Class::GetMethod` → el puntero `ArtMethod*`;
// ! 4. **THERE IS THE FRAGILITY**: the compiled code (quick code) of the method
//!    está en un **offset interno del `ArtMethod` que cambia entre versiones
//!    de ART**.  `art::ArtMethod::Hook` y `GetCompiledCode()` **no están
// !    exported** ⇒ without Frida's Java bridge there is no *robust* way to
// !    get the address; you have to read the offset by hand for the version of
//!    ART del aparato (`getprop ro.build.version.sdk` + el fingerprint del
//!    framework).
//!
//! **Coste**: además del ptrace a `system_server` (root ✓, Magisk), el hook
//! necesita (i) resolver el offset del `ArtMethod` para **esa** versión de
// ! ART, (ii) a payload with a Java bridge, and (iii) a reliable channel to the
// ! daemon (the FIFO here).  With the current payload **it is not possible** ⇒ it is not
// ! a "it costs something" problem: **the Java bridge is missing**.
//!
// ! (c) THE SUBSTITUTE THAT **YES** WORKS TODAY, WITH ITS MEASUREMENT
//! -------------------------------------------------------
// ! The three methods above **end up writing a file**:
//!
//! * el del valor → `PersistentDataStore#setBrightness` → `saveIfNeeded()` →
//!   reescribe **`/data/system/display-manager-state.xml`** (`AtomicFile`:
//!   temporal + rename) ⇒ **`PersistentDataStore.java:972`**;
// ! * mode → settings provider rewrites
//!   **`/data/system/users/0/settings_system.xml`**;
//!
//! ⇒ **vigilando esos ficheros con `inotify` se observa el *efecto* del hook
//! sin tocar `system_server`**: 0 sondeos, 0 JVM, latencia de milisegundos y
// ! **without the Java bridge**.  This is what this module does by default.
//!
// ! And the **FIFO** remains as the place where the hook will write the day it
//! exista: [`escribir_evento`] (o `echo '{...}' > /data/local/tmp/megadaemon/
//! brillo.fifo` desde un shell) ⇒ el daemon lo consume bloqueando.
//! `brillo shim_probar` lo prueba end-to-end sin hook.

use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

// /FIFO where a shim writes the events (if it exists).
pub const RUTA_FIFO: &str = "/data/local/tmp/megadaemon/brillo.fifo";
// / File with the heartbeat of the watchdog (for cold start).
pub const RUTA_HEARTBEAT: &str = "/data/local/tmp/megadaemon/brillo.heartbeat";
// / Files whose change means "the brightness has changed".
pub const FICHEROS_VIGILADOS: &[&str] = &[
    "/data/system/users/0/settings_system.xml",
    "/data/system/display-manager-state.xml",
];

// / A glitter event.
#[derive(Clone, Debug, PartialEq)]
pub struct Evento {
    // / Epoch in seconds.
    pub ts: u64,
    /// De dónde sale: `inotify` (fichero del sistema) o `fifo` (shim).
    pub fuente: &'static str,
    // / What changed: the name of the file or the setting key.
    pub clave: String,
    // /The new value (if it could be read).
    pub valor: Option<String>,
}

impl Evento {
    /// A JSON.
    pub fn a_json(&self) -> serde_json::Value {
        serde_json::json!({
            "ts": self.ts,
            "fuente": self.fuente,
            "clave": self.clave,
            "valor": self.valor,
        })
    }
}

// /Watcher state (atomic counters: the thread is the one writing).
#[derive(Debug, Default)]
pub struct Contadores {
    // / Events received by inotify.
    pub inotify: AtomicU64,
    // / Events received by the shim's FIFO.
    pub fifo: AtomicU64,
    // / Heartbeats written.
    pub latidos: AtomicU64,
    // / Errors.
    pub errores: AtomicU64,
    // / Epoch of the last event.
    pub ultimo_ts: AtomicU64,
    // / Epoch of the start of the watchman.
    pub arranque_ts: AtomicU64,
    // / Is the event thread LIVE right now?
    ///
    // / The daemon supervisor looks at it: if the thread dies (inotify is
    // / falls), it starts again ⇒ the brightness does not remain unattended.
    pub vivo: AtomicBool,
}

impl Contadores {
    /// Snapshot a JSON.
    pub fn a_json(&self) -> serde_json::Value {
        serde_json::json!({
            "eventos_inotify": self.inotify.load(Ordering::Relaxed),
            "eventos_fifo": self.fifo.load(Ordering::Relaxed),
            "latidos": self.latidos.load(Ordering::Relaxed),
            "errores": self.errores.load(Ordering::Relaxed),
            "ultimo_evento_ts": self.ultimo_ts.load(Ordering::Relaxed),
            "arranque_ts": self.arranque_ts.load(Ordering::Relaxed),
            "vivo": self.vivo.load(Ordering::Relaxed),
        })
    }
}

// / Global watchdog counters.
pub static CONTADORES: Contadores = Contadores {
    inotify: AtomicU64::new(0),
    fifo: AtomicU64::new(0),
    latidos: AtomicU64::new(0),
    errores: AtomicU64::new(0),
    ultimo_ts: AtomicU64::new(0),
    arranque_ts: AtomicU64::new(0),
    vivo: AtomicBool::new(false),
};

// / Flag to stop the guard.
static PARAR: AtomicBool = AtomicBool::new(false);

// / Now (epoch in seconds).
fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// / Parse a FIFO event line.
///
/// Acepta el NDJSON mínimo (`{"clave":"x","valor":"y"}`) y la forma
/// `clave=valor`.
pub fn parse_linea(linea: &str) -> Option<Evento> {
    let l = linea.trim();
    if l.is_empty() {
        return None;
    }
    if l.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(l) {
            let clave = v
                .get("clave")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if clave.is_empty() {
                return None;
            }
            return Some(Evento {
                ts: v.get("ts").and_then(|x| x.as_u64()).unwrap_or_else(ahora),
                fuente: "fifo",
                clave,
                valor: v
                    .get("valor")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string()),
            });
        }
        return None;
    }
    let (clave, valor) = l.split_once('=')?;
    Some(Evento {
        ts: ahora(),
        fuente: "fifo",
        clave: clave.trim().to_string(),
        valor: Some(valor.trim().to_string()),
    })
}

// / Create the FIFO if it does not exist (best-effort).
pub fn asegurar_fifo() -> bool {
    let p = std::path::Path::new(RUTA_FIFO);
    if p.exists() {
        return true;
    }
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // El FIFO lo crea la frontera común del crate (`crate::sys`): allí vive
    // el único `unsafe`.  0o666: el shim puede ser otro usuario; el
    // content does not carry secrets.
    crate::sys::crear_fifo(p).is_ok()
}

// / Write heartbeat (for cold start diagnosis).
pub fn escribir_latido(estado: &str) {
    let ts = ahora();
    CONTADORES.latidos.fetch_add(1, Ordering::Relaxed);
    let linea = format!("ts={ts} estado={estado}\n");
    let _ = std::fs::write(RUTA_HEARTBEAT, linea);
}

// / Writes an event to the shim's FIFO.
///
// / **This is the interface that the hook would use**: a shim inside
/// `system_server` (o un binario helper) escribe una línea por cambio y el
// /daemon consumes it blocking (0 probes, 0 JVM).
///
/// La línea es NDJSON mínimo:
/// `{"ts":1795737000,"fuente":"fifo","clave":"screen_brightness","valor":"247"}`
///
// / You can write **from a shell** (the simplest possible shim):
/// ```sh
/// echo '{"clave":"screen_brightness","valor":"247"}' > /data/local/tmp/megadaemon/brillo.fifo
/// ```
pub fn escribir_evento(clave: &str, valor: &str) -> std::io::Result<()> {
    let _ = asegurar_fifo();
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().write(true).open(RUTA_FIFO)?;
    writeln!(
        f,
        "{{\"ts\":{},\"fuente\":\"fifo\",\"clave\":\"{}\",\"valor\":\"{}\"}}",
        ahora(),
        clave.replace('"', ""),
        valor.replace('"', "")
    )?;
    f.flush()
}

// / Write an event from a shell (to test the hookless bridge).
///
// / Returns the output of the command (the hypothetical shim).
pub fn escribir_evento_shell(clave: &str, valor: &str) -> String {
    let _ = asegurar_fifo();
    let linea = format!(
        "{{\"ts\":{},\"fuente\":\"fifo\",\"clave\":\"{}\",\"valor\":\"{}\"}}",
        ahora(),
        clave,
        valor
    );
    let cmd = format!(
        "printf '%s\\n' '{}' > {} 2>&1",
        linea.replace('\'', "'\\''"),
        RUTA_FIFO
    );
    let r = crate::android::root_exec(&cmd, 10_000, 8 * 1024);
    let mut out = r.stdout.clone();
    out.push_str(&r.stderr);
    out
}

// / Starts the event watcher.
///
/// * `inotify` sobre los **directorios** de los ficheros vigilados (con
///   filtro por nombre, porque `AtomicFile` renombra: el evento real es
///   `IN_MOVED_TO` en el directorio).
// /* the **FIFO** of the shim, read in bulk (0 polls).
///
/// Devuelve `true` si el hilo arrancó.
pub fn arrancar<F>(on_event: F) -> Arranque
where
    F: Fn(Evento) + Send + 'static + Clone,
{
    PARAR.store(false, Ordering::Relaxed);
    CONTADORES.arranque_ts.store(ahora(), Ordering::Relaxed);

    // The fd is opened HERE (not in the thread) to be able to tell if inotify works:
    // If not, the caller falls to the poll and the brightness is not left unwatched.
    // La apertura la hace la frontera común del crate (`crate::sys`): allí
    // vive el único `unsafe` del crate.
    let inotify = crate::sys::Inotify::new().ok();
    let inotify_ok = match &inotify {
        Some(i) => registrar_watches(i),
        None => false,
    };
    if !inotify_ok {
        CONTADORES.errores.fetch_add(1, Ordering::Relaxed);
    }

    let manejador_inotify = on_event.clone();
    // MEASURED (2026-11-30): el `let...else` anterior (`else { false }`) no
    // compilaba: la rama `else` de un `let...else` tiene que **diverger**,
    // y esta función devuelve `Arranque`, no `bool`.  Con el `match` se
    // conserva EXACTAMENTE la misma semántica: si no hay `inotify` viable,
    // the thread does not start.
    let hilo_inotify = match (inotify_ok, inotify) {
        (true, Some(inotify)) => std::thread::Builder::new()
            .name("brillo-inotify".into())
            .spawn(move || bucle_inotify(inotify, manejador_inotify))
            .is_ok(),
        _ => false,
    };

    let manejador_fifo = on_event.clone();
    let hilo_fifo = std::thread::Builder::new()
        .name("brillo-fifo".into())
        .spawn(move || bucle_fifo(manejador_fifo))
        .is_ok();

    escribir_latido(if hilo_inotify {
        "arrancado:eventos"
    } else {
        "arrancado:sin-inotify"
    });
    Arranque {
        inotify: hilo_inotify,
        fifo: hilo_fifo,
    }
}

// / What parts of the watchman were torn off.
#[derive(Clone, Copy, Debug, Default)]
pub struct Arranque {
    // / The inotify thread (system files).
    pub inotify: bool,
    // / The FIFO thread (the shim).
    pub fifo: bool,
}

impl Arranque {
    // / Is there event surveillance?
    pub fn eventos(&self) -> bool {
        self.inotify || self.fifo
    }
    /// A JSON.
    pub fn a_json(&self) -> serde_json::Value {
        serde_json::json!({ "inotify": self.inotify, "fifo": self.fifo, "eventos": self.eventos() })
    }
}

// / Registers the inotify watches (the directories of the watched files).
fn registrar_watches(inotify: &crate::sys::Inotify) -> bool {
    let mut alguno = false;
    for f in FICHEROS_VIGILADOS {
        let p = std::path::Path::new(f);
        let Some(dir) = p.parent() else {
            continue;
        };
        // MEASURED (2026-11-30): `add_watch` devuelve `Result<i32, sys::Error>`
        // (no un `i32` pelado): el código comparaba el `Result` con `>= 0`,
        // que no compila.  `matches!` con guarda conserva la condición
        // original (el watch se registró y su descriptor es >= 0).
        if matches!(
            inotify.add_watch(dir, crate::sys::mascara_inotify()),
            Ok(wd) if wd >= 0
        ) {
            alguno = true;
        }
    }
    alguno
}

// / Ask the guard to stop.
pub fn parar() {
    PARAR.store(true, Ordering::Relaxed);
    CONTADORES.vivo.store(false, Ordering::Relaxed);
    escribir_latido("parado");
}

/// Bucle de inotify: bloquea en `read()` hasta que hay un evento.
fn bucle_inotify<F>(inotify: crate::sys::Inotify, on_event: F)
where
    F: Fn(Evento) + Send + 'static,
{
    // Directories to monitor with the filter by name.
    let mut dirs: Vec<(String, Vec<String>)> = Vec::new();
    for f in FICHEROS_VIGILADOS {
        let p = std::path::Path::new(f);
        let Some(dir) = p.parent() else {
            continue;
        };
        let Some(nombre) = p.file_name() else {
            continue;
        };
        let dir_s = dir.to_string_lossy().to_string();
        let nombre_s = nombre.to_string_lossy().to_string();
        if !dirs.iter().any(|(d, _)| *d == dir_s) {
            dirs.push((dir_s.clone(), Vec::new()));
        }
        if let Some(e) = dirs.iter_mut().find(|(d, _)| *d == dir_s) {
            e.1.push(nombre_s);
        }
    }
    CONTADORES.vivo.store(true, Ordering::Relaxed);
    loop {
        if PARAR.load(Ordering::Relaxed) {
            break;
        }
        // The wait has a TIME LIMIT (500 ms): the thread can stop quickly
        // y nunca se queda bloqueado para siempre.  Antes era un `read`
        // unlimited blocker.
        let eventos = match inotify.read_events(500) {
            Ok(evs) => evs,
            Err(_) => {
                CONTADORES.errores.fetch_add(1, Ordering::Relaxed);
                break;
            }
        };
        for ev in eventos {
            let nombre = ev.nombre.trim_end_matches('\0').trim().to_string();
            if !nombre.is_empty() && dirs.iter().any(|(_, n)| n.contains(&nombre)) {
                let clave = FICHEROS_VIGILADOS
                    .iter()
                    .find(|f| f.ends_with(&nombre))
                    .map(|f| f.to_string())
                    .unwrap_or(nombre);
                CONTADORES.inotify.fetch_add(1, Ordering::Relaxed);
                CONTADORES.ultimo_ts.store(ahora(), Ordering::Relaxed);
                on_event(Evento {
                    ts: ahora(),
                    fuente: "inotify",
                    clave,
                    valor: None,
                });
            }
        }
    }
    // Si el hilo muere, `vivo` queda a false y el supervisor lo rearranca.
    // (El fd lo cierra el `Drop` de la frontera.)
    CONTADORES.vivo.store(false, Ordering::Relaxed);
}

// / Shim FIFO loop: read lines in bulk.
fn bucle_fifo<F>(on_event: F)
where
    F: Fn(Evento) + Send + 'static,
{
    let _ = asegurar_fifo();
    // O_RDWR: By keeping the write end, the FIFO does not give
    // EOF cuando el shim cierra ⇒ `read` bloquea sin perder eventos.  La
    // apertura la hace la frontera común del crate (`crate::sys`).
    let mut fichero = match crate::sys::abrir_fifo_bloqueante(std::path::Path::new(RUTA_FIFO)) {
        Ok(f) => f,
        Err(_) => {
            CONTADORES.errores.fetch_add(1, Ordering::Relaxed);
            return;
        }
    };
    let mut resto = String::new();
    loop {
        if PARAR.load(Ordering::Relaxed) {
            break;
        }
        let mut trozo = [0u8; 512];
        let n = match fichero.read(&mut trozo) {
            Ok(n) => n,
            Err(_) => {
                CONTADORES.errores.fetch_add(1, Ordering::Relaxed);
                break;
            }
        };
        if n == 0 {
            break;
        }
        resto.push_str(&String::from_utf8_lossy(&trozo[..n]));
        while let Some(pos) = resto.find('\n') {
            let linea = resto[..pos].to_string();
            resto.drain(..=pos);
            if let Some(ev) = parse_linea(&linea) {
                CONTADORES.fifo.fetch_add(1, Ordering::Relaxed);
                CONTADORES.ultimo_ts.store(ahora(), Ordering::Relaxed);
                on_event(ev);
            }
        }
    }
}
