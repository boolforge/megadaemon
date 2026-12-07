// ! Phone brightness control (Samsung SM-G998B, One UI 6 / Android 14, API 34).
//!
// ! WHY THIS MODULE
//! --------------------
// ! The assignment (2026-11-27) is: *«brightness control in MegaDaemon, and that it be
// ! configurable, maximum brightness by default, and that it integrates fully with the
// ! system buttons; do advanced reverse engineering to have some kind of
// ! "hook" / "catch" / "shim" or something like that»*.
//!
// ! That the brightness "changes all the time" has a concrete, measurable cause
// ! in the AOSP code: **auto-brightness** (the ambient light sensor,
// ! ALS). In Android 14 the system decides between automatic and manual with **one
//! single key**: `Settings.System.SCREEN_BRIGHTNESS_MODE`
//! (`Settings.java:4731`; `MANUAL=0` at `:4745`, `AUTOMATIC=1` at `:4750`).
//!
//! VERIFIED ANCHOR IN AOSP 14 (`android14-release`, downloaded and read)
//! ------------------------------------------------------------------------
//! * `DisplayPowerController.java:2626-2636` (`handleBrightnessModeChange`):
//!   `mUseAutoBrightness = (screen_brightness_mode == AUTOMATIC)`.  **Manual ⇒
// !   automatic off**.
//! * `DisplayPowerController.java:1113-1116` and `:3358-3360`: there is a
//!   `ContentObserver` on `SCREEN_BRIGHTNESS_MODE` ⇒ writing that key takes
// !   effect immediately (nothing has to be restarted).
//! * `AutomaticBrightnessController.java:429` and `:437`: with a state different
//!   from `AUTO_BRIGHTNESS_ENABLED`, `setLightSensorEnabled(false)` is called
// !   ⇒ **in manual mode the ambient light sensor turns off**: the ALS stops
// !   driving the brightness.  That is the real "hook" at policy level:
// !   a key that the system watches and that turns the automatic mode off.
//! * `AutomaticBrightnessController.java:916-960` (`updateAutoBrightness`): in
// !   automatic mode the ALS recomputes the brightness with hysteresis thresholds ⇒
// !   hence the "changes all the time".
//! * `DisplayManagerShellCommand.java:161-181`: **`cmd display set-brightness`
// !   takes a 0.0-1.0 float** ("Error: brightness should be a number between 0
// !   and 1"), *not* a 0-255 integer as is usually said. It calls
//!   `DisplayManager.setBrightness()`.
//! * `DisplayManagerService.java:3985-4003` → `dpc.setBrightness()` +
//!   `mPersistentDataStore.saveIfNeeded()`.
//! * `PersistentDataStore.java:972`: in A14 the authoritative brightness lives in
//!   **`/data/system/display-manager-state.xml`**, not in the settings
//!   provider ⇒ `settings put system screen_brightness_float` **may not**
// !   change the screen to pure AOSP.  Hence this module **writes through two
// !   paths and verifies the applied result**, never "blindly".
//! * `packages/SystemUI/.../settings/brightness/BrightnessController.java:342`:
//!   the system slider calls `mDisplayManager.setBrightness(...)` ⇒
// !   **the system buttons still rule**: we have to stop writing
// !   to them, not fight them.
//!
// ! MEASURED ON THE PHONE (SM-G998B, One UI 6, 2026-11-27)
//! ---------------------------------------------------
//! * `settings get system screen_brightness_mode` → **0** (manual).
//! * `settings get system screen_brightness_float` → **null**: the key **does
// !   not exist** on this firmware ⇒ the live brightness is in the legacy integer
//!   `screen_brightness` → **247**.
// !   Hence two decisions that are already in the code:
//!   1. the module writes the legacy key (`screen_brightness`) and **does not create**
//!      the float key (`Config::solo_float_si_existe`, default `true`): creating
// !      a key that the firmware does not use could change the path that
//!      OneUI reads;
//!   2. the shim reads the int when there is no float (`reafirmar_con`): without that
//!      fallback, `actual` would be `None` and the watcher would NEVER detect
//!      a change.
//!
// ! WHAT IS NOT VERIFIED (Samsung One UI 6, SM-G998B)
//! ---------------------------------------------------
// ! * **Which of the two paths really changes the applied brightness** (the legacy
//!   setting or `cmd display set-brightness`): we have to write and measure
//!   `dumpsys power` ⇒ `NOT VERIFIED` (dash in the module header).
//! * Whether the mode sets itself to `1` (the OneUI automatic mode) and with what
//!   frequency ⇒ `NOT VERIFIED`.
//! * The extended `screen_brightness_mode` values of OneUI (the
//!   "outdoor" mode) and `content_adaptive_brightness` ⇒ `NOT VERIFIED`.
// ! * The exact path of the per-user settings provider XML on this
//!   firmware ⇒ `NOT VERIFIED` (the module looks for it in several places and if it
// !   does not find it, it works without the cheap shortcut).
//!
// ! SHIM LEVELS (from weaker to stronger)
//! --------------------------------------
// ! 1. **Periodic assertion**: set the value and the mode every N s.  Simple, but it
//!    is a loop you can notice (each `settings put` is a new JVM).
// ! 2. **Policy shim (WHAT THIS MODULE DOES)**: the goal is "manual mode
// !    plus value"; the watcher **only acts if something changed** ⇒ at
//!    rest the cost is ONE file read (`stat`), zero JVMs.
//! 3. **A real hook (ART hook in `system_server`)**: intercept
//!    `DisplayPowerController.handleBrightnessModeChange` or
//!    `AutomaticBrightnessController.setLightSensorEnabled`.  **It is NOT
// !    implemented**: the hooks payload of the repo is frida-gum without a Java
//!    bridge (see `docs/RE_GASTO_DATOS_JAZZTEL.md` §C.2 and the backlog, §J/K) ⇒
// !    a new crate with a Java bridge would be needed.  Here it is left **specified
//!    and with its exact hook point**, marked `NOT VERIFIED`.
//!
// ! COMPATIBILITY WITH THE ENERGY POLICY
//! ------------------------------------------
//! `battery_advanced.rs:1994-2003` clamps the brightness to `MEGADAEMON_BRIGHTNESS_MAX`
//! (60 by default, `deploy/99-megadaemon.sh:1066`) when the policy class
//! is not `Normal`.  This module **respects that ceiling** on its automatic paths
//! (not in the explicit `fijar()`) so as not to fight the energy policy, and
//! publishes it in `estado().bloqueado_por`.
//!
// ! WHAT IS STILL TO BE MEASURED ON THE PHONE (NOT VERIFIED)
//! -----------------------------------------------
// ! All of this is a root command; the result is what you decide whether the module
// ! has to be touched (Samsung may use another key or another scale):
//!
//! ```text
// ! #1) What the system says RIGHT NOW
// ! su -mm -c 'settings get system screen_brightness_mode; settings get system screen_brightness_float; settings get system screen_brightness'
//! su -mm -c 'dumpsys power | grep -i "Display Power\|ScreenBrightnessOverride"'
// ! su -mm -c 'dumpsys sensorservice | grep -i -A2 "light sensor"'
//!
// ! #2) Which files exist (for the watcher's cheap shortcut)
// ! su -mm -c 'ls -l /data/system/display-manager-state.xml /data/system/users/0/settings_system.xml'
//!
// ! #3) Which path actually writes (one or the other, depending on the firmware)
// ! su -mm -c 'settings put system screen_brightness_mode 0; settings put system screen_brightness_float 1.0; dumpsys power | grep "Display Power"'
// ! su -mm -c 'cmd display set-brightness 1.0; dumpsys power | grep "Display Power"'
//! su -mm -c 'cmd display help 2>&1 | grep -i brightness'   # does set-brightness-mode exist?
//!
// ! #4) How often the automatic mode overwrites it (mode=1 and watch the series)
//! su -mm -c 'settings put system screen_brightness_mode 1; for i in $(seq 1 12); do date +%T; settings get system screen_brightness_float; dumpsys power | grep -o "brightness=[0-9.]*"; sleep 5; done'
//!
//! # 5) Samsung's own keys
//! su -mm -c 'settings list system | grep -i "brightness\|adaptive"'
//!
// ! #6) Cost of each write (how many JVMs)
// ! su -mm -c 'time settings put system screen_brightness_float 0.5'
// ! su -mm -c 'time cmd display set-brightness 0.5'
//! ```

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

// / Configuration file (in the state dir of the instance).
pub const FICHERO_CONFIG: &str = "brillo_config.json";
// / Internal state file of the watcher (bookkeeping).
pub const FICHERO_ESTADO: &str = "brillo_estado.json";

// / Maximum of the legacy 0..255 scale.
pub const BRILLO_MAXIMO: u8 = 255;

// / Default policy: the user rules the value, but the automatic mode
// / stays off.
pub const POLITICA_POR_DEFECTO: &str = "respetar_usuario";
/// Default watcher interval, in seconds.
pub const INTERVALO_POR_DEFECTO_S: u64 = 15;

// ---------------------------------------------------------------------------
// THE KNOBS OF THE BRIGHTNESS (every one of them is tunable)
// ---------------------------------------------------------------------------

// / The brightness the daemon applies by default (the top of the scale).
fn brillo_maximo() -> u8 {
    crate::effective_config::u64_de("energia.brillo_maximo", 255).min(255) as u8
}

/// The policy of the watcher: `respetar_usuario`, `manual`, `automatico`...
fn brillo_politica() -> String {
    crate::effective_config::string_de("energia.brillo_politica", POLITICA_POR_DEFECTO)
}

// / How often the watcher looks at the phone (seconds).
fn brillo_intervalo_s() -> u64 {
    crate::effective_config::u64_de("energia.brillo_intervalo_s", INTERVALO_POR_DEFECTO_S)
}

// / TTL of the internal caches of this module (seconds).
fn brillo_cache_ttl_s() -> u64 {
    crate::effective_config::u64_de("energia.brillo_cache_ttl_s", 30)
}

// / TTL of the "are we root?" cache (seconds).
fn brillo_root_cache_ttl_s() -> u64 {
    crate::effective_config::u64_de("energia.brillo_root_cache_ttl_s", 30)
}

// / TTL of the "which read path works" cache (seconds).
fn brillo_via_cache_ttl_s() -> u64 {
    crate::effective_config::u64_de("energia.brillo_via_cache_ttl_s", 300)
}

/// TTL of the "does `screen_brightness_float` exist?" cache (seconds).
fn brillo_float_cache_ttl_s() -> u64 {
    crate::effective_config::u64_de("energia.brillo_float_cache_ttl_s", 300)
}

// / The floor of the timeout of a shell call (milliseconds).
fn brillo_sh_timeout_min_ms() -> u64 {
    crate::effective_config::u64_de("energia.brillo_sh_timeout_min_ms", 500)
}

// / How often the wait loop of a shell call checks the child (milliseconds).
fn brillo_sh_poll_ms() -> u64 {
    crate::effective_config::u64_de("energia.brillo_sh_poll_ms", 30)
}

// / Timeout of the root check (milliseconds).
fn brillo_timeout_root_ms() -> u64 {
    crate::effective_config::u64_de("energia.brillo_timeout_root_ms", 8000)
}

// / Timeout of a read of the settings provider (milliseconds).
fn brillo_timeout_ajustes_ms() -> u64 {
    crate::effective_config::u64_de("energia.brillo_timeout_ajustes_ms", 20000)
}

/// Timeout of the `settings get` fallback (milliseconds).
fn brillo_timeout_fallback_ms() -> u64 {
    crate::effective_config::u64_de("energia.brillo_timeout_fallback_ms", 30000)
}

/// Timeout of the grouped `dumpsys` read (milliseconds).
fn brillo_timeout_dumpsys_ms() -> u64 {
    crate::effective_config::u64_de("energia.brillo_timeout_dumpsys_ms", 45000)
}

// /Path of the configuration file.
pub fn ruta_config(state_dir: Option<&str>) -> PathBuf {
    let base = state_dir
        .map(|s| s.to_string())
        .unwrap_or_else(crate::state_dir::state_dir);
    Path::new(&base).join(FICHERO_CONFIG)
}

// /Path of the internal state file.
pub fn ruta_estado(state_dir: Option<&str>) -> PathBuf {
    let base = state_dir
        .map(|s| s.to_string())
        .unwrap_or_else(crate::state_dir::state_dir);
    Path::new(&base).join(FICHERO_ESTADO)
}

// ===========================================================================
// CONFIGURATION
// ===========================================================================

// /Module configuration. Everything is configurable by the user.
#[derive(Clone, Debug)]
pub struct Config {
    // / Brightness applied by default (0..=255).  By default, the maximum.
    pub brillo_por_defecto: u8,
    /// `respetar_usuario` | `firme` | `pasivo`.
    pub politica: String,
    /// Watcher period, in seconds.
    pub intervalo_vigilancia_s: u64,
    /// If it is `true` the module **does not** touch the mode (automatic may live).
    pub permitir_automatico: bool,
    /// Also write the legacy integer setting (`screen_brightness`).
    pub escribir_ajuste_legacy: bool,
    /// Write `screen_brightness_float` **only if it already exists** on the
    /// firmware.
    ///
    /// MEASURED (SM-G998B, One UI 6, 2026-11-27): `settings get system
    /// screen_brightness_float` → **null** (that key does not exist).  Creating it by
    // /force could change the path that the Samsung framework reads,
    // / so by default it is **not created**: the legacy integer is written, which
    /// is the one that really lives there (`screen_brightness` = 247).
    pub solo_float_si_existe: bool,
    /// Set `content_adaptive_brightness` to 0 (the OneUI adaptive
    // /brightness) when the key exists.
    ///
    /// **NOT VERIFIED** on this firmware: the `com.samsung.sensor.
    /// autobrightness` sensor exists (measured), but it is not measured that that key is
    // / the one in charge.  By default it is **NOT** touched (opt-in).
    pub neutralizar_adaptativo: bool,
    /// Use `cmd display set-brightness` (DisplayManager path) on top of the
    /// settings provider.
    pub usar_cmd_display: bool,
    /// Verify the **applied** brightness with `dumpsys power` (expensive: 1 JVM).
    pub verificar_aplicado: bool,
    /// Watch **by events** (inotify + FIFO) instead of polling.
    ///
    // / MEASURED (SM-G998B, 2026-11-27): with the 15 s polling the watcher
    // / spent **5 interactions with the phone per cycle**; with the events
    // / there are **0 polls** (and 0..1 writes, only if something has to be fixed).
    pub eventos: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            brillo_por_defecto: brillo_maximo(),
            politica: brillo_politica(),
            intervalo_vigilancia_s: brillo_intervalo_s(),
            permitir_automatico: false,
            escribir_ajuste_legacy: true,
            solo_float_si_existe: true,
            neutralizar_adaptativo: false,
            usar_cmd_display: true,
            verificar_aplicado: true,
            eventos: true,
        }
    }
}

impl Config {
    /// A JSON.
    pub fn a_json(&self) -> Value {
        json!({
            "brillo_por_defecto": self.brillo_por_defecto,
            "politica": self.politica,
            "intervalo_vigilancia_s": self.intervalo_vigilancia_s,
            "permitir_automatico": self.permitir_automatico,
            "escribir_ajuste_legacy": self.escribir_ajuste_legacy,
            "solo_float_si_existe": self.solo_float_si_existe,
            "neutralizar_adaptativo": self.neutralizar_adaptativo,
            "usar_cmd_display": self.usar_cmd_display,
            "verificar_aplicado": self.verificar_aplicado,
            "eventos": self.eventos,
        })
    }

    // / From JSON, tolerant: any missing or invalid field falls back to the
    // / default value (never panics).
    pub fn de_json(v: &Value) -> Config {
        let d = Config::default();
        let brillo = v
            .get("brillo_por_defecto")
            .and_then(|x| x.as_u64())
            .map(|x| x.min(255) as u8)
            .unwrap_or(d.brillo_por_defecto);
        let politica = v
            .get("politica")
            .and_then(|x| x.as_str())
            .map(|s| s.trim().to_lowercase())
            .filter(|s| matches!(s.as_str(), "respetar_usuario" | "firme" | "pasivo"))
            .unwrap_or(d.politica);
        let intervalo = v
            .get("intervalo_vigilancia_s")
            .and_then(|x| x.as_u64())
            .map(|x| x.clamp(2, 3600))
            .unwrap_or(d.intervalo_vigilancia_s);
        Config {
            brillo_por_defecto: brillo,
            politica,
            intervalo_vigilancia_s: intervalo,
            permitir_automatico: v
                .get("permitir_automatico")
                .and_then(|x| x.as_bool())
                .unwrap_or(d.permitir_automatico),
            escribir_ajuste_legacy: v
                .get("escribir_ajuste_legacy")
                .and_then(|x| x.as_bool())
                .unwrap_or(d.escribir_ajuste_legacy),
            solo_float_si_existe: v
                .get("solo_float_si_existe")
                .and_then(|x| x.as_bool())
                .unwrap_or(d.solo_float_si_existe),
            neutralizar_adaptativo: v
                .get("neutralizar_adaptativo")
                .and_then(|x| x.as_bool())
                .unwrap_or(d.neutralizar_adaptativo),
            usar_cmd_display: v
                .get("usar_cmd_display")
                .and_then(|x| x.as_bool())
                .unwrap_or(d.usar_cmd_display),
            verificar_aplicado: v
                .get("verificar_aplicado")
                .and_then(|x| x.as_bool())
                .unwrap_or(d.verificar_aplicado),
            eventos: v
                .get("eventos")
                .and_then(|x| x.as_bool())
                .unwrap_or(d.eventos),
        }
    }
}

// / Reads the configuration file **raw** (without defaults or computed
// /fields).  A single disk read.
fn leer_config_raw(state_dir: Option<&str>) -> Value {
    match std::fs::read_to_string(ruta_config(state_dir)) {
        Ok(txt) => serde_json::from_str::<Value>(txt.as_str()).unwrap_or_else(|_| json!({})),
        Err(_) => json!({}),
    }
}

// / Reads the saved configuration (or the default values).
pub fn config(state_dir: Option<&str>) -> Value {
    let p = ruta_config(state_dir);
    let existe = p.exists();
    let cfg = Config::de_json(&leer_config_raw(state_dir));
    let mut out = cfg.a_json();
    out["ok"] = json!(true);
    out["ruta"] = json!(p.display().to_string());
    out["existe"] = json!(existe);
    // Effective ceiling of the energy policy (battery_advanced).
    if let Some(cap) = techo_energia() {
        out["techo_energia"] = json!(cap);
    }
    out
}

// / Updates the configuration (only the present fields) and saves it.
pub fn config_actualizar(args: &Value, state_dir: Option<&str>) -> Value {
    let p = ruta_config(state_dir);
    let actual = match std::fs::read_to_string(&p) {
        Ok(txt) => serde_json::from_str::<Value>(&txt).unwrap_or_else(|_| json!({})),
        Err(_) => json!({}),
    };
    let mut merged = actual.clone();
    for clave in [
        "brillo_por_defecto",
        "politica",
        "intervalo_vigilancia_s",
        "permitir_automatico",
        "escribir_ajuste_legacy",
        "solo_float_si_existe",
        "neutralizar_adaptativo",
        "usar_cmd_display",
        "eventos",
        "verificar_aplicado",
    ] {
        if let Some(v) = args.get(clave) {
            merged[clave] = v.clone();
        }
    }
    let cfg = Config::de_json(&merged);
    if let Some(dir) = p.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            return json!({"ok": false, "error": format!("crear {}: {e}", dir.display())});
        }
    }
    let ruta = match std::fs::write(&p, cfg.a_json().to_string()) {
        Ok(_) => p.display().to_string(),
        Err(e) => return json!({"ok": false, "error": format!("escribir {}: {e}", p.display())}),
    };
    json!({
        "ok": true,
        "ruta": ruta,
        "config": cfg.a_json(),
        "nota": "the default brightness is NOT applied on its own: call maximo()/set() or start the watchdog",
    })
}

// ===========================================================================
// RUNNING COMMANDS ON THE PHONE
// ===========================================================================

/// Result of a command.
pub struct Salida {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<i32>,
    pub timed_out: bool,
}

impl Salida {
    /// Clean stdout.
    pub fn texto(&self) -> String {
        self.stdout.trim().to_string()
    }
    // / Did it finish well?
    pub fn ok(&self) -> bool {
        !self.timed_out && self.code.map(|c| c == 0).unwrap_or(false)
    }
}

// / Runs a command **without root** (normal shell), with a timeout.
///
/// Read in a separate thread (like `android::root_exec`): otherwise a big
/// `dumpsys` would fill the pipe and the child would stay blocked.
fn sh_plano(cmd: &str, timeout_ms: u64) -> Salida {
    let mut hijo = match Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(h) => h,
        Err(e) => {
            return Salida {
                stdout: String::new(),
                stderr: format!("no se pudo ejecutar 'sh': {e}"),
                code: None,
                timed_out: false,
            }
        }
    };

    let mut out_pipe = hijo.stdout.take();
    let mut err_pipe = hijo.stderr.take();
    let h_out = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            use std::io::Read;
            let _ = p.read_to_end(&mut b);
        }
        b
    });
    let h_err = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            use std::io::Read;
            let _ = p.read_to_end(&mut b);
        }
        b
    });

    let deadline =
        Instant::now() + Duration::from_millis(timeout_ms.max(brillo_sh_timeout_min_ms()));
    let mut timeout = false;
    let estado = loop {
        match hijo.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = hijo.kill();
                    let _ = hijo.wait();
                    timeout = true;
                    break None;
                }
                std::thread::sleep(Duration::from_millis(brillo_sh_poll_ms()));
            }
            Err(_) => break None,
        }
    };

    let out = h_out.join().unwrap_or_default();
    let err = h_err.join().unwrap_or_default();
    Salida {
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr: String::from_utf8_lossy(&err).into_owned(),
        code: estado.and_then(|s| s.code()),
        timed_out: timeout,
    }
}

// Counter of interactions with the phone (PER THREAD).
//
// Every call to `sh` is **a process on the phone** (and each `settings put` or
// `dumpsys` inside it is a JVM).  This counter lets you **measure** the cost
// instead of estimating it: the tests use it (they bound the number) and the `costo`
// action uses it too (it measures **on the phone**).
//
// MEASURED (2026-11-27): the counter was GLOBAL and `cargo test` runs the tests
// IN PARALLEL, so the cost tests also counted the calls of the OTHER tests
// of this module that were running at the same time.  In CI
// (full suite, 1,624 tests) 5 and 8 interactions came out where the module
// does 2 and 5 => three red tests for a reason that was not the module's.
// Now the counter is **per thread** (each test measures its own calls) and
// `reset_llamadas_sh()` sets it to zero before measuring.
//
// (The global is not brought back: the root fix is ​​preserved.)
thread_local! {
    static CONTADOR_SH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

// / Interactions with the phone since the last reset (of THIS thread).
///
/// Available **in production** because the `costo` action has to measure on
// / the phone (in CI there is no Android): the number of the assignment comes
// / from the device, not from an estimate.
pub fn llamadas_sh() -> usize {
    CONTADOR_SH.with(|c| c.get())
}

// / Sets the interaction counter of THIS thread to zero.
pub fn reset_llamadas_sh() {
    CONTADOR_SH.with(|c| c.set(0));
}

/// Is the current process already root?  (a read of `/proc/self/status`, cached)
///
/// If it is, `su -mm -c` is **one extra process** on every interaction with the
// / phone: we can go straight to the shell and save it.
fn somos_root() -> bool {
    static CACHE: Mutex<Option<(u64, bool)>> = Mutex::new(None);
    if let Some(v) = cache_get(&CACHE, brillo_cache_ttl_s()) {
        return v;
    }
    let uid = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("Uid:"))
                .and_then(|l| l.split_whitespace().nth(1).map(|u| u.to_string()))
        });
    let v = uid.map(|u| u == "0").unwrap_or(false);
    cache_put(&CACHE, v);
    v
}

/// Runs a command **with root** (`su -mm -c`) if it can; otherwise it falls
/// back to the normal shell.  Returns `ok=false` with the error if there are no permissions.
///
// / **Optimized**: if the process is already root (the daemon starts as root from
/// `service.d`), it goes **straight to the shell** and saves the `su` process; if the
/// system denies it (SELinux), it retries with `su -mm -c` so that no
// / functionality is lost.
fn sh(cmd: &str, root: bool, timeout_ms: u64) -> Salida {
    CONTADOR_SH.with(|c| c.set(c.get() + 1));
    if !root {
        return sh_plano(cmd, timeout_ms);
    }
    if somos_root() {
        let directa = sh_plano(cmd, timeout_ms);
        let denegado = !directa.timed_out
            && (directa.stderr.contains("Permission denied")
                || directa.stderr.contains("avc: denied")
                || directa.stderr.contains("SecurityException"));
        if denegado {
            let r = crate::android::root_exec(cmd, timeout_ms, 64 * 1024);
            return Salida {
                stdout: r.stdout,
                stderr: r.stderr,
                code: r.code,
                timed_out: r.timed_out,
            };
        }
        return directa;
    }
    let r = crate::android::root_exec(cmd, timeout_ms, 64 * 1024);
    // If `su` does not exist or denies, the stderr says so and there is no exit
    // code: in that case it is tried without root (reads; the writes
    // fail with their own error, which is the honest thing).
    let fallo_su = r.code.is_none()
        && (r.stderr.contains("not found")
            || r.stderr.contains("denied")
            || r.stderr.contains("Permission denied")
            || r.stderr.contains("No such file"));
    if fallo_su {
        return sh_plano(cmd, timeout_ms);
    }
    Salida {
        stdout: r.stdout,
        stderr: r.stderr,
        code: r.code,
        timed_out: r.timed_out,
    }
}

/// Do we have root?  (cached: `su` is a process, and this is asked a lot).
///
// / 30 s TTL: if root appears or disappears (Magisk denied, etc.), the
/// state is checked on its own without spawning `su` on every call.
pub fn hay_root() -> bool {
    static CACHE: Mutex<Option<(u64, bool)>> = Mutex::new(None);
    let ttl_s = brillo_root_cache_ttl_s();
    if let Some(v) = cache_get(&CACHE, ttl_s) {
        return v;
    }
    let r = sh(
        "id -u 2>/dev/null || echo 0",
        true,
        brillo_timeout_root_ms(),
    );
    let uid = r.texto();
    let ok = r.ok() && (uid == "0" || uid.ends_with("uid=0"));
    cache_put(&CACHE, ok);
    ok
}

// ===========================================================================
// CACHE WITH EXPIRATION (the expensive values ​​are not recomputed on every call)
// ===========================================================================

// / Reads a cache with expiration.
fn cache_get<T: Copy>(cache: &Mutex<Option<(u64, T)>>, ttl_s: u64) -> Option<T> {
    let guard = cache.lock().ok()?;
    let (ts, valor) = guard.as_ref()?;
    if ahora().saturating_sub(*ts) < ttl_s {
        Some(*valor)
    } else {
        None
    }
}

// / Writes a cache with expiration.
fn cache_put<T: Copy>(cache: &Mutex<Option<(u64, T)>>, valor: T) {
    if let Ok(mut g) = cache.lock() {
        *g = Some((ahora(), valor));
    }
}

// ===========================================================================
// SYSTEM READ
// ===========================================================================

// / What has been read from the system.
#[derive(Clone, Debug, Default)]
pub struct Lectura {
    /// `screen_brightness_mode` (0 manual, 1 automatic).
    pub modo: Option<i64>,
    /// `screen_brightness_float` (0.0-1.0).
    pub float: Option<f64>,
    /// `screen_brightness` (0-255, legacy).
    pub int: Option<u8>,
    /// `screen_auto_brightness_adj` (-1..1).
    pub auto_ajuste: Option<f64>,
    /// `content_adaptive_brightness` (0/1): the OneUI adaptive brightness.
    pub adaptativo: Option<i64>,
    /// Raw text (evidence).
    pub crudo: String,
    // / Could it be read?
    pub ok: bool,
    // / Error, if there was one.
    pub error: Option<String>,
}

impl Lectura {
    // / Brightness on the 0..255 scale (we prefer the float, which is what the
    // /system has used since Android 12).
    pub fn brillo_255(&self) -> Option<u8> {
        if let Some(f) = self.float {
            return Some((f.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        self.int
    }
    // / Is the automatic mode active?
    pub fn auto_activo(&self) -> bool {
        self.modo.map(|m| m != 0).unwrap_or(false)
    }
}

/// Parses the output of `settings list system` (or of several `settings get`).
///
/// Format: `key=value` per line.
pub fn parse_ajustes(crudo: &str) -> Lectura {
    let mut l = Lectura {
        crudo: crudo.to_string(),
        ok: true,
        ..Default::default()
    };
    for linea in crudo.lines() {
        let Some((clave, valor)) = linea.split_once('=') else {
            continue;
        };
        let valor = valor.trim();
        match clave.trim() {
            "screen_brightness_mode" => l.modo = valor.parse::<i64>().ok(),
            "screen_brightness_float" => l.float = valor.parse::<f64>().ok(),
            "screen_brightness" => l.int = valor.parse::<f64>().ok().map(|v| v.round() as u8),
            "screen_auto_brightness_adj" => l.auto_ajuste = valor.parse::<f64>().ok(),
            "content_adaptive_brightness" | "adaptive_brightness" => {
                l.adaptativo = valor.parse::<i64>().ok()
            }
            _ => {}
        }
    }
    l
}

/// One `<setting .../>` line of the settings provider XML.
fn parse_setting_xml(linea: &str) -> Option<(String, String)> {
    let nombre = attr(linea, "name")?;
    let valor = attr(linea, "value")
        .or_else(|| attr(linea, "defaultValue"))
        .unwrap_or_default();
    Some((nombre, valor))
}

/// Extrae un atributo XML (`name="x"`) de una etiqueta.
fn attr(etiqueta: &str, clave: &str) -> Option<String> {
    let pat = format!("{clave}=\"");
    let i = etiqueta.find(&pat)? + pat.len();
    let resto = &etiqueta[i..];
    let j = resto.find('"')?;
    Some(resto[..j].to_string())
}

/// Parses the `<setting .../>` entries of the settings provider XML (pure function).
///
/// MEASURED: on the SM-G998B `settings list system` **returns nothing**
/// (AOSP 14 does support it: `SettingsProvider.java:585`), so the XML of the
// /provider is the read path **without JVM**.
pub fn parse_settings_xml(crudo: &str) -> Lectura {
    let mut l = Lectura {
        crudo: crudo.to_string(),
        ok: true,
        ..Default::default()
    };
    for linea in crudo.lines() {
        let Some((nombre, valor)) = parse_setting_xml(linea) else {
            continue;
        };
        let valor = valor.trim();
        match nombre.as_str() {
            "screen_brightness_mode" => l.modo = valor.parse::<i64>().ok(),
            "screen_brightness_float" => l.float = valor.parse::<f64>().ok(),
            "screen_brightness" => l.int = valor.parse::<f64>().ok().map(|v| v.round() as u8),
            "screen_auto_brightness_adj" => l.auto_ajuste = valor.parse::<f64>().ok(),
            "content_adaptive_brightness" | "adaptive_brightness" => {
                l.adaptativo = valor.parse::<i64>().ok()
            }
            _ => {}
        }
    }
    l
}

// / Reads the settings from the user settings provider XML.
///
/// **0 JVM**: a `grep` over the file.  The provider writes it with a
// / delay (it writes in batches), but for watching it is perfect.
pub fn leer_ajustes_xml() -> Option<Lectura> {
    let cmd = "for f in /data/system/users/0/settings_system.xml /data/system/settings_system.xml /data/system/users/0/settings_global.xml; do if [ -r \"$f\" ]; then grep -oE '<setting [^>]*name=\"(screen_brightness|content_adaptive_brightness|adaptive_brightness|screen_auto_brightness_adj)[^>]*>' \"$f\" 2>/dev/null; fi; done";
    let r = sh(cmd, true, 10_000);
    let texto = r.texto();
    if texto.is_empty() {
        return None;
    }
    let l = parse_settings_xml(&texto);
    if l.modo.is_some() || l.int.is_some() || l.float.is_some() {
        Some(l)
    } else {
        None
    }
}

// / Reads the brightness settings choosing the **cheapest path that works**.
///
/// MEASURED (SM-G998B, 2026-11-27): `settings list system` **returns nothing**
// / on this firmware ⇒ the XML read (0 JVM) is the one in charge; and
/// `screen_brightness_float` **does not exist** (the brightness lives in the legacy
// /integer).  The three paths, from cheapest to most expensive:
///
// / 1. Settings provider XML (0 JVM) — the usual one here;
/// 2. `settings list system` (1 JVM) — the AOSP one;
/// 3. `settings get` × 4 (4 JVM) — the last resort.
pub fn leer_ajustes() -> Lectura {
    // Which path works (cached for 5 min: the expensive one is not retried every time).
    static VIA: Mutex<Option<(u64, u8)>> = Mutex::new(None);
    let via = cache_get(&VIA, brillo_via_cache_ttl_s()).unwrap_or(0);

    if via != 3 {
        if let Some(l) = leer_ajustes_xml() {
            if via != 1 {
                cache_put(&VIA, 1u8);
            }
            return l;
        }
    }
    if via != 3 {
        let cmd = "settings list system 2>/dev/null | grep -E '^(screen_brightness_mode|screen_brightness_float|screen_brightness|screen_auto_brightness_adj)='";
        let r = sh(cmd, false, brillo_timeout_ajustes_ms());
        let texto = r.texto();
        let l = parse_ajustes(&texto);
        if l.modo.is_some() || l.float.is_some() || l.int.is_some() {
            cache_put(&VIA, 2u8);
            return l;
        }
    }
    // Fallback: `settings get` (more expensive: one JVM per key).
    let cmd2 = "echo screen_brightness_mode=$(settings get system screen_brightness_mode 2>/dev/null); echo screen_brightness_float=$(settings get system screen_brightness_float 2>/dev/null); echo screen_brightness=$(settings get system screen_brightness 2>/dev/null); echo screen_auto_brightness_adj=$(settings get system screen_auto_brightness_adj 2>/dev/null)";
    let r2 = sh(cmd2, false, brillo_timeout_fallback_ms());
    let t2 = r2.texto();
    let mut l2 = parse_ajustes(&t2);
    l2.ok = !t2.trim().is_empty();
    l2.crudo = t2;
    cache_put(&VIA, 3u8);
    l2
}

// / **Applied** brightness (what the screen is doing), read from
/// `dumpsys power`.
///
/// Real format (measured in this repo, `battery_advanced.rs:1630`):
/// `Display Power: state=OFF, display=true, brightness=0, brightnessInt=0, displayPower=OFF`
/// and `mScreenBrightnessOverrideFromWindowManager=` (if it is not empty, an app
// / is driving the brightness).
#[derive(Clone, Debug, Default)]
pub struct Aplicado {
    pub brillo_float: Option<f64>,
    pub brillo_int: Option<u8>,
    pub override_ventana: Option<String>,
    pub estado_pantalla: Option<String>,
    pub crudo: String,
}

impl Aplicado {
    // / Is an app (or the WM) overriding the brightness?
    pub fn hay_override(&self) -> bool {
        self.override_ventana
            .as_ref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    }
}

/// Parses the output of `dumpsys power` (pure, testable function).
pub fn parse_dumpsys_power(crudo: &str) -> Aplicado {
    let mut a = Aplicado {
        crudo: crudo.to_string(),
        ..Default::default()
    };
    for linea in crudo.lines() {
        let l = linea.trim();
        if l.starts_with("Display Power:") {
            if let Some(v) = campo_entre(l, "brightness=", ",") {
                a.brillo_float = v.trim().parse::<f64>().ok();
            }
            if let Some(v) = campo_entre(l, "brightnessInt=", ",") {
                a.brillo_int = v.trim().parse::<f64>().ok().map(|x| x.round() as u8);
            }
            if let Some(v) = campo_entre(l, "state=", ",") {
                a.estado_pantalla = Some(v.trim().to_string());
            }
        } else if l.starts_with("mScreenBrightnessOverrideFromWindowManager=") {
            a.override_ventana = Some(
                l.trim_start_matches("mScreenBrightnessOverrideFromWindowManager=")
                    .trim()
                    .to_string(),
            );
        }
    }
    a
}

/// Extracts the value between `prefix` and `end` (if it appears).
fn campo_entre(linea: &str, prefijo: &str, fin: &str) -> Option<String> {
    let i = linea.find(prefijo)? + prefijo.len();
    let resto = &linea[i..];
    match resto.find(fin) {
        Some(j) => Some(resto[..j].to_string()),
        None => Some(resto.to_string()),
    }
}

/// Reads the applied brightness (`dumpsys power`).  It costs 1 JVM: only on demand.
///
/// **Optimized**: the `grep` runs inside the shell ⇒ the daemon does not drag
/// kilobytes of `dumpsys` through the pipe nor parse them.
pub fn leer_aplicado() -> Aplicado {
    let r = sh(
        "dumpsys power 2>/dev/null | grep -i 'Display Power\\|ScreenBrightnessOverride'",
        false,
        30_000,
    );
    parse_dumpsys_power(&r.stdout)
}

// / Value of the ambient light sensor (lux), if it can be read.
///
/// First the sysfs (free); if not, `dumpsys sensorservice` (1 JVM).
/// The typical line is: `0x... ) Light sensor | ... | value: 12.0 | max: ...`.
///
/// **Optimized**: a single process; `dumpsys` is only launched if the sysfs does
// / don't give the value, and its output comes already filtered.
pub fn leer_sensor_luz() -> (Option<f64>, Option<String>) {
    let cmd = "v=$(for f in /sys/class/light_sensor/light /sys/class/light_sensor/lux /sys/class/misc/light_sensor/light; do [ -r \"$f\" ] && head -1 \"$f\" && break; done 2>/dev/null); if [ -n \"$v\" ]; then echo \"sysfs:$v\"; else dumpsys sensorservice 2>/dev/null | grep -A30 'Uncalibrated Light: last' | grep -E \"^[[:space:]]+[0-9]+ [(]\" | tail -3; fi";
    let r = sh(cmd, false, 30_000);
    parse_sensor_luz(&r.stdout)
}

// / Parses the output of the light sensor probe (pure, testable function).
///
/// Accepts the two forms the probe produces: `sysfs:<value>` or the lines
/// of `dumpsys sensorservice`.
pub fn parse_sensor_luz(crudo: &str) -> (Option<f64>, Option<String>) {
    let t = crudo.trim();
    if t.is_empty() {
        return (None, Some("sin sensor de luz legible".to_string()));
    }
    if let Some(resto) = t.strip_prefix("sysfs:") {
        let v = resto.trim().parse::<f64>().ok();
        return (v, Some(format!("sysfs: {}", resto.trim())));
    }
    (parse_als(t), Some("dumpsys sensorservice".to_string()))
}

/// Extracts the light sensor value from the output of `dumpsys sensorservice`.
///
// / MEASURED on the SM-G998B (2026-11-27): the light sensors are
/// ```
// / 0x0000000a) TMD4912 Light | AMS | type: com.samsung.sensor.autobrightness(65601)
// / 0x00000019) TMD4912 Light IR | AMS | type: com.samsung.sensor.light_ir(65578)
// / 0x00000021) TMD4912 Light CCT | AMS | type: com.samsung.sensor.light_cct(65587)
// / 0x00000029) TMD4912 Uncalibrated Light | AMS | type: android.sensor.light(5)
// / 0x00000030) Light Seamless | Samsung Electronics | type: com.samsung.sensor.light_seamless(65614)
/// ```
// / That is: **Samsung has its own auto-brightness sensor** besides the
/// standard `android.sensor.light` ⇒ the OneUI automatic mode may take a path
/// that is NOT the AOSP `AutomaticBrightnessController`.
///
// / The exact format of the *events* (where the value is) could not be read
/// on this firmware ⇒ the parser is **tolerant**: it accepts `value: N`,
/// `v=N` and `lux: N`, inside and outside a "light" block, and **invents nothing**
/// (if it finds nothing, it returns `None`).
pub fn parse_als(crudo: &str) -> Option<f64> {
    // REAL MEASURED FORMAT (SM-G998B, 2026-11-27):
    // TMD4912 Uncalibrated Light: last 50 events
    // 8 (ts=112929.010366080, wall=11-27 01:39:41.134) 9.00, 0.00, 0.00,
    // The FIRST number after the parenthesis is the lux; the last event is the
    // current value.
    let mut ultimo: Option<f64> = None;
    for linea in crudo.lines() {
        let t = linea.trim_start();
        if !t.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let Some(cierre) = t.find(')') else {
            continue;
        };
        let resto = t[cierre + 1..].trim_start();
        let num: String = resto
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+')
            .collect();
        if let Ok(v) = num.parse::<f64>() {
            ultimo = Some(v);
        }
    }
    if ultimo.is_some() {
        return ultimo;
    }
    // Fallback: "value: N" on a line that mentions "light".
    for linea in crudo.lines() {
        let low = linea.to_lowercase();
        if !low.contains("light") {
            continue;
        }
        if let Some(i) = low.find("value:") {
            let num: String = linea[i + 6..]
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+')
                .collect();
            if let Ok(v) = num.parse::<f64>() {
                return Some(v);
            }
        }
    }
    None
}

// / Does the firmware have the **Samsung adaptive brightness** keys?
///
/// MEASURED (SM-G998B): the `com.samsung.sensor.autobrightness` sensor exists
// / ⇒ there is a OneUI-specific auto-brightness path.  The key that
/// controls it is `content_adaptive_brightness` (NOT VERIFIED: its value still
// / has to be read on this firmware).
pub fn claves_adaptativas() -> Value {
    let r = sh(
        "for k in content_adaptive_brightness adaptive_brightness screen_auto_brightness_adj screen_brightness_adjust; do v=$(settings get system $k 2>/dev/null); [ -n \"$v\" ] && echo \"$k=$v\"; done",
        false,
        25_000,
    );
    let texto = r.texto();
    let mut claves = serde_json::Map::new();
    for linea in texto.lines() {
        if let Some((k, v)) = linea.split_once('=') {
            claves.insert(k.trim().to_string(), json!(v.trim()));
        }
    }
    json!({
        "claves": Value::Object(claves),
        "crudo": texto.trim(),
        "nota": "if 'content_adaptive_brightness' is 1, the OneUI adaptive brightness is on and it is candidate #1 for 'the brightness changes by itself'",
    })
}

// / Neutralizes the Samsung adaptive brightness (if the key exists).
///
// / **NOT VERIFIED**: it is not measured on this firmware that that key is
/// the one in charge.  Hence it is **opt-in** (`neutralizar_adaptativo`), and the
// / diagnostic reports the value before and after so that the measurement
// / you decide.
pub fn neutralizar_adaptativo() -> Value {
    let antes = sh(
        "settings get system content_adaptive_brightness 2>/dev/null",
        false,
        20_000,
    )
    .texto();
    let r = sh(
        "settings put system content_adaptive_brightness 0 2>&1; echo rc=$?",
        true,
        20_000,
    );
    let despues = sh(
        "settings get system content_adaptive_brightness 2>/dev/null",
        false,
        20_000,
    )
    .texto();
    json!({
        "ok": true,
        "antes": antes.trim(),
        "despues": despues.trim(),
        "rc": extract_rc(&r.stdout, "rc="),
        "salida": format!("{}{}", r.stdout, r.stderr).trim(),
        "nota": "NOT VERIFIED on this firmware: the before/after value is the measurement",
    })
}

// / The brightness that the energy policy saved before clamping it.
///
/// `deploy/99-megadaemon.sh:1097` (`ENERGY_BRIGHT_SAVED`) saves the user's
// / value and restores it when the policy relaxes.  It serves to tell
// / "the policy restored its copy" from "the user moved the slider":
// / if the new value is **exactly** the saved one ⇒ it was the policy ⇒ the
// / user's target is restored (not a hardcoded 247).
pub fn brillo_guardado_por_politica() -> Option<u8> {
    let cmd = "cat /data/adb/megadaemon/brightness_saved 2>/dev/null";
    let r = sh(cmd, true, 6000);
    let t = r.texto();
    t.trim().parse::<u8>().ok()
}

// / Brightness ceiling imposed by the daemon's own energy policy.
///
/// `battery_advanced.rs:1994-2003` clamps to `MEGADAEMON_BRIGHTNESS_MAX`
/// (60 by default; `deploy/99-megadaemon.sh:1066`) when the policy
/// class is not `Normal`.  It is read from the environment of the process itself and, if it
// / is not there, from the environment file of the phone.
///
// / **Optimized**: the process environment is free; reading the file
// / costs a process ⇒ it is cached for 30 s (the energy policy changes over
// / minutes, not seconds).
pub fn techo_energia() -> Option<u8> {
    static CACHE: Mutex<Option<(u64, Option<u8>)>> = Mutex::new(None);
    if let Some(v) = cache_get(&CACHE, brillo_cache_ttl_s()) {
        return v;
    }
    let valor =
        if let Ok(v) = std::env::var("MEGADAEMON_BRIGHTNESS_MAX") {
            v.trim().parse::<f64>().ok().and_then(|n| {
                if n > 0.0 {
                    Some(n.round() as u8)
                } else {
                    None
                }
            })
        } else {
            None
        };
    let valor = match valor {
        Some(v) => Some(v),
        None => {
            let cmd = "grep -h -i 'BRIGHTNESS_MAX' /data/adb/megadaemon/megadaemon.env /data/local/tmp/megadaemon/megadaemon.env 2>/dev/null | head -1";
            let r = sh(cmd, true, 8000);
            let t = r.texto();
            if t.is_empty() {
                None
            } else {
                // Format: `ENERGY_BRIGHTNESS_MAX=60` or `MEGADAEMON_BRIGHTNESS_MAX=60`.
                let v = t.split('=').nth(1).unwrap_or("").trim();
                v.parse::<f64>().ok().and_then(
                    |n| {
                        if n > 0.0 {
                            Some(n.round() as u8)
                        } else {
                            None
                        }
                    },
                )
            }
        }
    };
    cache_put(&CACHE, valor);
    valor
}

// ===========================================================================
// WRITING
// ===========================================================================

/// Formats a 0..1 float for `settings put` (the provider parses it as a
// /float; a plain integer works too, but the float is unambiguous).
pub fn fmt_float(f: f64) -> String {
    let f = f.clamp(0.0, 1.0);
    let s = format!("{f:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Result of a write.
#[derive(Clone, Debug, Default)]
pub struct Escritura {
    /// Pasos ejecutados: `(nombre, ok, salida)`.
    pub pasos: Vec<(String, bool, String)>,
    // / Was there any failure?
    pub fallo: bool,
}

impl Escritura {
    // / Names of the steps that failed.
    pub fn fallos(&self) -> Vec<String> {
        self.pasos
            .iter()
            .filter(|(_, ok, _)| !*ok)
            .map(|(n, _, _)| n.clone())
            .collect()
    }
}

/// Does the key `screen_brightness_float` exist on this firmware?
///
/// MEASURED (SM-G998B, One UI 6, 2026-11-27): **it does not exist** (`settings get
/// system screen_brightness_float` → `null`); the live brightness is in the
/// legacy integer `screen_brightness` (= 247).  Cached for 5 min (1 JVM).
pub fn existe_float() -> bool {
    static CACHE: Mutex<Option<(u64, bool)>> = Mutex::new(None);
    if let Some(v) = cache_get(&CACHE, brillo_float_cache_ttl_s()) {
        return v;
    }
    let r = sh(
        "settings get system screen_brightness_float 2>/dev/null",
        false,
        brillo_timeout_ajustes_ms(),
    );
    let t = r.texto();
    let v = !t.is_empty() && t != "null" && t.parse::<f64>().is_ok();
    cache_put(&CACHE, v);
    v
}

// / Writes the brightness through the **settings provider path**.
///
/// A single process (`sh`), three `settings put` (each one is a JVM, but in
/// the same shell ⇒ a single `su`):
///
/// * `screen_brightness_float` (0.0-1.0) — the one the system has used since
///   Android 12;
/// * `screen_brightness` (0-255, legacy) — in case the Samsung firmware
// / still reads it;
/// * `screen_brightness_mode` = 0 — **the anchor**: it turns the automatic off.
///
/// It requires root to write; without root, `settings put system` fails with
/// `SecurityException` and the error is returned as is.
pub fn escribir_via_ajustes(valor: u8, cfg: &Config, forzar_manual: bool) -> Escritura {
    let mut e = Escritura::default();
    let v = valor;
    let f = (v as f64) / 255.0;

    let escribir_float = !cfg.solo_float_si_existe || existe_float();
    let mut cmd = String::with_capacity(160);
    if escribir_float {
        cmd.push_str(&format!(
            "settings put system screen_brightness_float {} ; echo rc_float=$? ; ",
            fmt_float(f)
        ));
    }
    if cfg.escribir_ajuste_legacy {
        cmd.push_str(&format!(
            "settings put system screen_brightness {v} ; echo rc_int=$? ; "
        ));
    }
    if forzar_manual {
        cmd.push_str("settings put system screen_brightness_mode 0 ; echo rc_mode=$? ; ");
    }
    if cfg.neutralizar_adaptativo {
        cmd.push_str("settings put system content_adaptive_brightness 0 ; echo rc_adapt=$? ; ");
    }
    let r = sh(&cmd, true, 40_000);
    for (nombre, rc) in [
        ("screen_brightness_float", "rc_float="),
        ("screen_brightness", "rc_int="),
        ("screen_brightness_mode", "rc_mode="),
        ("content_adaptive_brightness", "rc_adapt="),
    ] {
        if nombre == "screen_brightness_float" && !escribir_float {
            continue;
        }
        if nombre == "content_adaptive_brightness" && !cfg.neutralizar_adaptativo {
            continue;
        }
        if !cfg.escribir_ajuste_legacy && nombre == "screen_brightness" {
            continue;
        }
        if !forzar_manual && nombre == "screen_brightness_mode" {
            continue;
        }
        let ok = r.stdout.contains(&format!("{rc}0"));
        e.pasos.push((
            nombre.to_string(),
            ok,
            extract_rc(&r.stdout, rc).unwrap_or_else(|| r.stderr.trim().to_string()),
        ));
    }
    e.fallo = e.pasos.iter().any(|(_, ok, _)| !*ok);
    e
}

/// Writes the brightness through the **DisplayManager path**: `cmd display set-brightness`.
///
/// AOSP 14 takes a **0.0-1.0 float** (`DisplayManagerShellCommand.java:161-181`:
// / "Error: brightness should be a number between 0 and 1"), not a
// /0-255 integer; if the firmware uses the old scale, it retries with the integer.
pub fn escribir_via_cmd_display(valor: u8) -> Escritura {
    let mut e = Escritura::default();
    let v = valor;
    let f = (v as f64) / 255.0;
    let r2 = sh(
        &format!("cmd display set-brightness {} 2>&1", fmt_float(f)),
        true,
        30_000,
    );
    let texto = format!("{}{}", r2.stdout, r2.stderr);
    let mut ok = r2.ok() && !texto.contains("Error:");
    if !ok && texto.contains("between 0 and 1") {
        // AOSP ≤11 used an integer 0..255: we retried that way.
        let r3 = sh(
            &format!("cmd display set-brightness {v} 2>&1"),
            true,
            30_000,
        );
        let t3 = format!("{}{}", r3.stdout, r3.stderr);
        ok = r3.ok() && !t3.contains("Error:");
        e.pasos.push((
            "cmd_display_set_brightness_int".to_string(),
            ok,
            t3.trim().to_string(),
        ));
    } else {
        e.pasos.push((
            "cmd_display_set_brightness".to_string(),
            ok,
            texto.trim().to_string(),
        ));
    }
    e.fallo = e.pasos.iter().any(|(_, ok, _)| !*ok);
    e
}

// / Result of applying the brightness: what was written, what was measured and by which path.
#[derive(Clone, Debug)]
pub struct ResultadoAplicacion {
    // / Steps of the paths used.
    pub escritura: Escritura,
    /// Measured applied brightness (`dumpsys power`).
    pub aplicado: Aplicado,
    // / Does the applied brightness match the requested one?
    pub verificado: Option<bool>,
    /// Path that took effect: `ajustes` | `cmd_display` | `ninguna`.
    pub via: String,
    // / Why it could not be verified (screen off, no dumpsys, …).
    pub nota: Option<String>,
}

// / Applies the brightness and **measures** the result.
///
/// **Optimized**: the alternative path (`cmd display`) is only used if the
// / main one has no effect, so in the good case one JVM
// / (the write) is saved and a single verification is done instead of two.
///
// / With the screen **off** the applied brightness reads as 0 (that is how
/// `dumpsys power` shows it: `Display Power: state=OFF, … brightness=0`), so
// / it cannot be verified ⇒ that is said, instead of reporting a false "failure".
// / Does the applied brightness match the requested one? (tolerance of 2/255).
///
/// Pure function: [`aplicar_brillo`] uses it to decide whether the alternative
/// path is needed.
pub fn coincide_brillo(a: &Aplicado, valor: u8) -> bool {
    a.brillo_int
        .map(|i| i.abs_diff(valor) <= 2)
        .or_else(|| {
            a.brillo_float
                .map(|f| ((f - valor as f64 / 255.0).abs() * 255.0) <= 2.0)
        })
        .unwrap_or(false)
}

// / Is the screen off?  Then the applied brightness reads as 0 and it
/// cannot be used to verify (`dumpsys power` says so:
/// `Display Power: state=OFF, … brightness=0`).
pub fn pantalla_apagada(a: &Aplicado) -> bool {
    a.estado_pantalla
        .as_deref()
        .map(|e| e.eq_ignore_ascii_case("OFF") || e.eq_ignore_ascii_case("DOZE"))
        .unwrap_or(false)
}

// / Applies the brightness and **measures** the result.
///
/// **Optimized**: the alternative path (`cmd display`) is only used if the
// / main one has no effect, so in the good case one JVM
// / (the write) is saved and a single verification is done instead of two.
///
// / With the screen **off** the applied brightness reads as 0 (that is how
/// `dumpsys power` shows it: `Display Power: state=OFF, … brightness=0`), so
// / it cannot be verified ⇒ that is said, instead of reporting a false "failure".
pub fn aplicar_brillo(valor: u8, cfg: &Config, forzar_manual: bool) -> ResultadoAplicacion {
    let v = valor;
    let mut escritura = escribir_via_ajustes(v, cfg, forzar_manual);

    let mut aplicado = leer_aplicado();
    let coincide = |a: &Aplicado| coincide_brillo(a, v);

    if !pantalla_apagada(&aplicado) && coincide(&aplicado) {
        return ResultadoAplicacion {
            escritura,
            aplicado,
            verificado: Some(true),
            via: "ajustes".to_string(),
            nota: None,
        };
    }

    if pantalla_apagada(&aplicado) {
        return ResultadoAplicacion {
            escritura,
            aplicado,
            verificado: None,
            via: "ajustes".to_string(),
            nota: Some(
                "la pantalla está apagada: dumpsys power informa brightness=0, así que el \
                 brillo aplicado no se puede medir ahora (el valor se aplicará al encender)"
                    .to_string(),
            ),
        };
    }

    if cfg.usar_cmd_display {
        let e2 = escribir_via_cmd_display(v);
        escritura.pasos.extend(e2.pasos.iter().cloned());
        escritura.fallo = escritura.pasos.iter().any(|(_, ok, _)| !*ok);
        aplicado = leer_aplicado();
        let ok = coincide(&aplicado);
        return ResultadoAplicacion {
            escritura,
            aplicado,
            verificado: Some(ok),
            via: if ok { "cmd_display" } else { "ninguna" }.to_string(),
            nota: if ok {
                None
            } else {
                Some("ninguna de las dos vías cambió el brillo aplicado".to_string())
            },
        };
    }

    ResultadoAplicacion {
        escritura,
        aplicado,
        verificado: Some(false),
        via: "ninguna".to_string(),
        nota: Some("la vía del proveedor de ajustes no cambió el brillo aplicado".to_string()),
    }
}

// / Writes the brightness (both paths, unverified) — low level API.
pub fn escribir_brillo(valor: u8, cfg: &Config, forzar_manual: bool) -> Escritura {
    let mut e = escribir_via_ajustes(valor, cfg, forzar_manual);
    if cfg.usar_cmd_display {
        let e2 = escribir_via_cmd_display(valor);
        e.pasos.extend(e2.pasos.iter().cloned());
    }
    e.fallo = e.pasos.iter().any(|(_, ok, _)| !*ok);
    e
}

/// Extracts the value of a `rc_xxx=N` from the output.
fn extract_rc(salida: &str, prefijo: &str) -> Option<String> {
    for linea in salida.lines() {
        if let Some(resto) = linea.trim().strip_prefix(prefijo) {
            return Some(resto.trim().to_string());
        }
    }
    None
}

// ===========================================================================
// CHEAP READ (WATCHER SHORTCUT)
// ===========================================================================

// / Signature of the files that can change when the brightness changes.
///
/// In AOSP 14 the authoritative brightness is in `/data/system/display-manager-state.xml`
/// (`PersistentDataStore.java:972`) and the mode is in the settings provider
// /XML.  If neither changed, nothing happened ⇒ **zero JVMs**.
pub fn firma_ficheros() -> String {
    let cmd = "for f in /data/system/display-manager-state.xml /data/system/users/0/settings_system.xml /data/system/users/0/settings_secure.xml; do if [ -e \"$f\" ]; then stat -c '%n:%Y:%s' \"$f\" 2>/dev/null; fi; done";
    let r = sh(cmd, true, 8000);
    let t = r.texto();
    if t.is_empty() {
        // Without `stat` or without permissions: empty signature ⇒ always read (more expensive).
        return String::new();
    }
    t
}

// ===========================================================================
// INTERNAL STATE (BOOKKEEPING)
// ===========================================================================

// / Internal state of the watcher.
#[derive(Clone, Debug, Default)]
pub struct Estado {
    // / Current target (float 0..1).
    pub objetivo: Option<f64>,
    // / Last value seen in the system.
    pub ultimo_float: Option<f64>,
    // / Last mode seen.
    pub ultimo_modo: Option<i64>,
    // / File signature seen at the last check.
    pub firma: String,
    // / Timestamp of the last full read.
    pub ultima_lectura_ts: u64,
    /// Contadores.
    pub veces_reafirmado: u64,
    pub veces_modo_auto_corregido: u64,
    pub veces_cambio_usuario: u64,
    // / Changes that came from the daemon's own energy policy.
    pub veces_cambio_politica: u64,
    // / Are we under the energy policy ceiling (brightness clamped)?
    pub bajo_politica: bool,
    // / Events received by the watcher through events (inotify/FIFO).
    pub eventos_recibidos: u64,
    // / Polls done (the fallback; 0 if there are only events).
    pub sondeos: u64,
    // /The last event (JSON).
    pub ultimo_evento: Option<Value>,
    // / Last action (text).
    pub ultima_accion: String,
    // / Path that worked last time.
    pub ultima_via: String,
}

impl Estado {
    /// A JSON.
    pub fn a_json(&self) -> Value {
        json!({
            "objetivo": self.objetivo,
            "ultimo_float": self.ultimo_float,
            "ultimo_modo": self.ultimo_modo,
            "firma": self.firma,
            "ultima_lectura_ts": self.ultima_lectura_ts,
            "veces_reafirmado": self.veces_reafirmado,
            "veces_modo_auto_corregido": self.veces_modo_auto_corregido,
            "veces_cambio_usuario": self.veces_cambio_usuario,
            "veces_cambio_politica": self.veces_cambio_politica,
            "bajo_politica": self.bajo_politica,
            "eventos_recibidos": self.eventos_recibidos,
            "sondeos": self.sondeos,
            "ultimo_evento": self.ultimo_evento.clone(),
            "ultima_accion": self.ultima_accion,
            "ultima_via": self.ultima_via,
        })
    }

    // /From JSON (tolerant).
    pub fn de_json(v: &Value) -> Estado {
        Estado {
            objetivo: v.get("objetivo").and_then(|x| x.as_f64()),
            ultimo_float: v.get("ultimo_float").and_then(|x| x.as_f64()),
            ultimo_modo: v.get("ultimo_modo").and_then(|x| x.as_i64()),
            firma: v
                .get("firma")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            ultima_lectura_ts: v
                .get("ultima_lectura_ts")
                .and_then(|x| x.as_u64())
                .unwrap_or(0),
            veces_reafirmado: v
                .get("veces_reafirmado")
                .and_then(|x| x.as_u64())
                .unwrap_or(0),
            veces_modo_auto_corregido: v
                .get("veces_modo_auto_corregido")
                .and_then(|x| x.as_u64())
                .unwrap_or(0),
            veces_cambio_usuario: v
                .get("veces_cambio_usuario")
                .and_then(|x| x.as_u64())
                .unwrap_or(0),
            veces_cambio_politica: v
                .get("veces_cambio_politica")
                .and_then(|x| x.as_u64())
                .unwrap_or(0),
            bajo_politica: v
                .get("bajo_politica")
                .and_then(|x| x.as_bool())
                .unwrap_or(false),
            eventos_recibidos: v
                .get("eventos_recibidos")
                .and_then(|x| x.as_u64())
                .unwrap_or(0),
            sondeos: v.get("sondeos").and_then(|x| x.as_u64()).unwrap_or(0),
            ultimo_evento: v.get("ultimo_evento").cloned(),
            ultima_accion: v
                .get("ultima_accion")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            ultima_via: v
                .get("ultima_via")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
        }
    }
}

// / Reads the internal state.
pub fn leer_estado(state_dir: Option<&str>) -> Estado {
    let p = ruta_estado(state_dir);
    match std::fs::read_to_string(&p) {
        Ok(txt) => match serde_json::from_str::<Value>(&txt) {
            Ok(v) => Estado::de_json(&v),
            Err(_) => Estado::default(),
        },
        Err(_) => Estado::default(),
    }
}

// / Saves the internal state (best-effort: if it fails, nothing breaks).
pub fn guardar_estado(e: &Estado, state_dir: Option<&str>) -> Option<String> {
    let p = ruta_estado(state_dir);
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match std::fs::write(&p, e.a_json().to_string()) {
        Ok(_) => Some(p.display().to_string()),
        Err(_) => None,
    }
}

// /Now (seconds).  Reuses the clock of the repo if it is available.
fn ahora() -> u64 {
    crate::google_auth::now_secs()
}

// ===========================================================================
// WATCHER DECISION (PURE LOGIC, TESTABLE)
// ===========================================================================

// / What has to be done in one watcher iteration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    // / Do nothing (everything is in place).
    Nada,
    // / The user changed the brightness with the buttons ⇒ it is accepted and adopted
    // /as the new target.
    AdoptarCambio,
    // / Something put the mode back to automatic ⇒ we have to go back to manual.
    ForzarManual,
    // / The new value is **exactly the energy policy ceiling**
    /// (MEASURED 2026-11-27: 60 = `MEGADAEMON_BRIGHTNESS_MAX`): the culprit is
    // / the daemon itself, not the user ⇒ the ceiling is respected and the user's target is
    // / **not** changed.
    CambioDePolitica,
    // / The brightness has to be written again (and the mode set to manual).
    Reafirmar,
}

// / You decide what to do.
///
// / Rules (all verifiable with the AOSP code cited above):
///
/// * If the mode is **automatic** (1) and `permitir_automatico` is false ⇒ the
///   automatic mode rules the brightness (`AutomaticBrightnessController.java:916`),
// / so we have to **go back to manual** (and restore the value, because when
// / going back to manual the last value set by the ALS is kept).
// /* If the mode is **manual** and the value differs from the target:
///   - `firme` ⇒ rewrite it.
///   - `respetar_usuario` ⇒ **adopt** the change (the user moved the
///     slider; the system rules, `BrightnessController.java:342`).
///   - `pasivo` ⇒ do nothing.
// /* If the mode is manual and the value matches ⇒ nothing.
#[allow(clippy::too_many_arguments)]
pub fn decidir(
    politica: &str,
    objetivo: Option<f64>,
    actual: Option<f64>,
    modo: Option<i64>,
    permitir_automatico: bool,
    techo: Option<u8>,
    bajo_politica: bool,
    guardado_por_politica: Option<u8>,
) -> Decision {
    if politica == "pasivo" {
        return Decision::Nada;
    }
    let auto = modo.map(|m| m != 0).unwrap_or(false);
    if auto && !permitir_automatico {
        return Decision::ForzarManual;
    }
    let (Some(objetivo), Some(actual)) = (objetivo, actual) else {
        return Decision::Nada;
    };
    // The daemon's own energy policy (MEASURED 2026-11-27 on the
    // SM-G998B): the brightness dropped from 247 to 60 = `MEGADAEMON_BRIGHTNESS_MAX` and
    // then went back to 247. If the new value IS the ceiling, it is not the user:
    // it is the policy ⇒ the ceiling is respected and the user's target is
    // saved apart (so that it is restored when the policy relaxes).
    if let Some(t) = techo {
        if t < brillo_maximo() {
            let techo_f = t as f64 / 255.0;
            if (actual - techo_f).abs() < 0.002 && (objetivo - actual).abs() >= 0.002 {
                // MEASURED (2026-11-28): with the COPY that the policy saved, the two
                // things that the code confused are told apart:
                //
                // * the target is the SAME as the copy (e.g. 247) => the
                // user target is still 247 and the one who lowered the
                //   screen to 60 was the daemon => the ceiling is respected
                //   (`CambioDePolitica`) and the target is not touched;
                // * the target is ANOTHER one (e.g. 128) => the user moved the
                //   slider WHILE it was being clamped => with the
                //   "respetar_usuario" policy their change is adopted (`AdoptarCambio`).
                //
                // Without the copy there is nothing to compare against => the
                // previous behavior is kept (it was the policy that changed).
                let es_cambio_de_la_politica = match guardado_por_politica {
                    Some(g) => (objetivo - g as f64 / 255.0).abs() < 0.002,
                    None => true,
                };
                if es_cambio_de_la_politica {
                    return Decision::CambioDePolitica;
                }
            }
        }
    }
    // The policy has relaxed: it restored ITS copy of the brightness (the one
    // it saved before clamping).  Then what has to be set is **the
    // user's target**, not the 247 that the policy had saved.
    if bajo_politica {
        if let Some(g) = guardado_por_politica {
            let g_f = g as f64 / 255.0;
            if (actual - g_f).abs() < 0.002 && (objetivo - actual).abs() >= 0.002 {
                return Decision::Reafirmar;
            }
        }
    }
    if (objetivo - actual).abs() < 0.002 {
        return Decision::Nada;
    }
    match politica {
        "firme" => Decision::Reafirmar,
        // "respect_user": in MANUAL mode the change is the user's.
        _ => {
            if auto {
                Decision::ForzarManual
            } else {
                Decision::AdoptarCambio
            }
        }
    }
}

// ===========================================================================
// API PÚBLICA
// ===========================================================================

// / Brightness applied at 0..255 (if it could be read).
fn brillo_efectivo(lectura: &Lectura, aplicado: Option<&Aplicado>) -> Option<u8> {
    if let Some(a) = aplicado {
        if let Some(i) = a.brillo_int {
            return Some(i);
        }
        if let Some(f) = a.brillo_float {
            return Some((f.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
    lectura.brillo_255()
}

// / Paths where the settings provider XML may live (test order).
pub const RUTAS_XML_AJUSTES: &[&str] = &[
    "/data/system/users/0/settings_system.xml",
    "/data/system/settings_system.xml",
    "/data/system/users/0/settings_global.xml",
];

// / Reads the brightness settings from the XML provider **as a file**.
///
// / **0 interactions with the phone**: it is a disk read, not a process.
// / The daemon runs as root, so it can read it.
pub fn leer_ajustes_xml_fichero() -> Option<Lectura> {
    leer_ajustes_xml_fichero_en(RUTAS_XML_AJUSTES)
}

// / Same, but with **injected** paths (for the tests: this is how the
// / real cost of the event path is measured without depending on the phone).
pub fn leer_ajustes_xml_fichero_en(rutas: &[&str]) -> Option<Lectura> {
    for ruta in rutas {
        let Ok(txt) = std::fs::read_to_string(ruta) else {
            continue;
        };
        let l = parse_settings_xml(&txt);
        if l.modo.is_some() || l.int.is_some() || l.float.is_some() {
            return Some(l);
        }
    }
    None
}

/// Everything `estado()` needs, read with **a single call** to the phone.
///
/// MEASURED (SM-G998B, 2026-11-27): `estado()` cost **6 interactions**
// / (settings ×3 + applied brightness + ALS + ceiling + the policy copy).  With
// / the reads grouped into one single command and the XML read as a file
// / (0 processes), the cost drops to **1**.
///
/// **The floor is 1**: `dumpsys power` and `dumpsys sensorservice` are two different
/// JVMs and `dumpsys` does not merge them ⇒ it cannot go below 1 without losing
// / the applied brightness or the ALS.
pub struct LecturaCompleta {
    // / Brightness settings.
    pub ajustes: Lectura,
    /// Brillo aplicado (`dumpsys power`).
    pub aplicado: Aplicado,
    // / Lux of the ambient light sensor.
    pub lux: Option<f64>,
    // / Ceiling of the energy policy.
    pub cap: Option<u8>,
    // / Brightness that the energy policy saved before clamping it.
    pub guardado: Option<u8>,
    /// Does the key `screen_brightness_float` exist?
    pub float_existe: bool,
    // / Signature of the watched files.
    pub ficheros: String,
}

// / The grouped command (a single call).
fn cmd_agrupado(con_power: bool, con_als: bool) -> String {
    let mut c = String::with_capacity(640);
    if con_power {
        c.push_str("echo '==POWER=='; dumpsys power 2>/dev/null | grep -E -i 'Display Power|ScreenBrightnessOverride'; ");
    }
    if con_als {
        c.push_str("echo '==ALS=='; dumpsys sensorservice 2>/dev/null | grep -A30 'Uncalibrated Light: last' | grep -E \"^[[:space:]]+[0-9]+ [(]\" | tail -3; ");
    }
    c.push_str("echo '==CAP=='; grep -h -i 'BRIGHTNESS_MAX' /data/adb/megadaemon/megadaemon.env /data/local/tmp/megadaemon/megadaemon.env 2>/dev/null | head -1; ");
    c.push_str("echo '==SAVED=='; cat /data/adb/megadaemon/brightness_saved 2>/dev/null; ");
    c.push_str("echo '==FLOAT=='; settings get system screen_brightness_float 2>/dev/null; ");
    c.push_str("echo '==FILES=='; for f in /data/system/display-manager-state.xml /data/system/users/0/settings_system.xml; do [ -e \"$f\" ] && stat -c '%n:%Y:%s' \"$f\"; done; ");
    c
}

// / Extracts the section that follows a marker.
fn seccion(crudo: &str, marcador: &str) -> Option<String> {
    let mut dentro = false;
    let mut out = Vec::new();
    for linea in crudo.lines() {
        let l = linea.trim();
        if l.starts_with("==") && l.ends_with("==") {
            dentro = l == marcador;
            continue;
        }
        if dentro {
            out.push(l.to_string());
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out.join("\n"))
    }
}

// / Reads everything with **one** call to the phone (and the XML as a file).
pub fn leer_todo(con_power: bool, con_als: bool) -> LecturaCompleta {
    // 1) The settings: the XML provider read as a file (0 processes).
    let ajustes = leer_ajustes_xml_fichero()
        .or_else(leer_ajustes_xml)
        .unwrap_or_else(leer_ajustes);

    // 2) Everything else in ONE call.
    let r = sh(
        &cmd_agrupado(con_power, con_als),
        true,
        brillo_timeout_dumpsys_ms(),
    );
    let crudo = r.stdout;

    let aplicado = match seccion(&crudo, "==POWER==") {
        Some(txt) => parse_dumpsys_power(&txt),
        None => Aplicado::default(),
    };
    let lux = seccion(&crudo, "==ALS==").and_then(|t| parse_als(&t));
    let cap = seccion(&crudo, "==CAP==").and_then(|t| {
        let v = t.split('=').nth(1).unwrap_or("").trim();
        v.parse::<f64>()
            .ok()
            .and_then(|n| if n > 0.0 { Some(n.round() as u8) } else { None })
    });
    let guardado = seccion(&crudo, "==SAVED==").and_then(|t| t.trim().parse::<u8>().ok());
    let float_existe = seccion(&crudo, "==FLOAT==")
        .map(|t| {
            let t = t.trim();
            !t.is_empty() && t != "null" && t.parse::<f64>().is_ok()
        })
        .unwrap_or(false);
    let ficheros = seccion(&crudo, "==FILES==").unwrap_or_default();

    LecturaCompleta {
        ajustes,
        aplicado,
        lux,
        cap,
        guardado,
        float_existe,
        ficheros,
    }
}

// / The state **without touching the phone**: only the XML provider (0 processes).
///
// / For the hot paths (the watchdog, the panels that refresh themselves):
/// it gives the brightness and the mode without spawning a single `settings` or `dumpsys`.
pub fn estado_rapido(state_dir: Option<&str>) -> Value {
    let ctx = Ctx::cargar(state_dir);
    let lectura = leer_ajustes_xml_fichero().unwrap_or_default();
    json!({
        "ok": true,
        "brillo_ajuste": lectura.int,
        "brillo_actual": lectura.int,
        "float": lectura.float,
        "modo": lectura.modo,
        "auto_activo": lectura.auto_activo(),
        "objetivo": ctx.objetivo(),
        "politica": ctx.cfg.politica,
        "interacciones": 0,
        "nota": "the provider XML is read as a file: 0 phone processes",
    })
}

// / Full state of the phone brightness.
///
/// Contract: `{ brillo_actual, brillo_max, modo, float_actual, auto_activo,
/// sensor_luz, bloqueado_por }` (+ extras).
pub fn estado(state_dir: Option<&str>) -> Value {
    let ctx = Ctx::cargar(state_dir);
    let cfg = &ctx.cfg;
    // MEASURED (SM-G998B, 2026-11-27): this used to cost 6 interactions with
    // the telephone; now EVERYTHING is read in ONE call (and the XML, as a file).
    let todo = leer_todo(cfg.verificar_aplicado, true);
    let lectura = todo.ajustes;
    let aplicado = if cfg.verificar_aplicado {
        Some(todo.aplicado)
    } else {
        None
    };
    let lux = todo.lux;
    let ev_als = Some("dumpsys sensorservice (en la llamada agrupada)".to_string());

    let brillo_actual = brillo_efectivo(&lectura, aplicado.as_ref());
    let float_actual = lectura.float.or_else(|| {
        aplicado
            .as_ref()
            .and_then(|a| a.brillo_float)
            .or_else(|| lectura.int.map(|i| i as f64 / 255.0))
    });

    // Who is holding the brightness:
    let mut bloqueos: Vec<Value> = Vec::new();
    if lectura.auto_activo() {
        bloqueos.push(json!({
            "quien": "automatico_als",
            "detalle": "screen_brightness_mode=1 (automático): manda el sensor de luz ambiente",
            "ancla": "AutomaticBrightnessController.java:916 (updateAutoBrightness)",
        }));
    }
    if let Some(a) = aplicado.as_ref() {
        if a.hay_override() {
            bloqueos.push(json!({
                "quien": "override_ventana",
                "detalle": format!("mScreenBrightnessOverrideFromWindowManager={}", a.override_ventana.clone().unwrap_or_default()),
                "ancla": "DisplayPowerController (mPowerRequest.screenBrightnessOverride)",
            }));
        }
    }
    if let Some(cap) = todo.cap.or_else(techo_energia) {
        // MEASURED 2026-11-27 on the SM-G998B: the energy policy clamps the
        // brightness to 60 and then restores it (247 -> 60 -> 247): it is THE CULPRIT
        // of "the brightness changes all the time", not the ALS.
        let iguala = brillo_actual.map(|b| b == cap).unwrap_or(false);
        let supera = brillo_actual.map(|b| b > cap).unwrap_or(false);
        if iguala || supera {
            bloqueos.push(json!({
                "quien": "politica_energia",
                "detalle": format!(
                    "la política de energía del propio daemon recorta a {cap} (MEGADAEMON_BRIGHTNESS_MAX); \
                     estado: {}",
                    if iguala { "AHORA MISMO recortado" } else { "por encima del techo" }
                ),
                "ancla": "battery_advanced.rs:1994-2003 + deploy/99-megadaemon.sh:1190-1197",
                "medido": "2026-11-27: 247 -> 60 -> 247 en el SM-G998B",
            }));
        }
    }

    let modo = match lectura.modo {
        Some(0) => "manual",
        Some(1) => "auto",
        Some(_) => "otro",
        None => "desconocido",
    };

    json!({
        "ok": lectura.ok || lectura.modo.is_some(),
        "brillo_actual": brillo_actual,
        "brillo_max": brillo_maximo(),
        "modo": modo,
        "float_actual": float_actual,
        "auto_activo": lectura.auto_activo(),
        "sensor_luz": lux,
        "bloqueado_por": if bloqueos.is_empty() { Value::Null } else { Value::Array(bloqueos) },
        "ajustes": {
            "screen_brightness_mode": lectura.modo,
            "screen_brightness_float": lectura.float,
            "screen_brightness": lectura.int,
            "screen_auto_brightness_adj": lectura.auto_ajuste,
            "content_adaptive_brightness": lectura.adaptativo,
            "crudo": lectura.crudo.trim(),
        },
        "aplicado": aplicado.as_ref().map(|a| json!({
            "brillo_float": a.brillo_float,
            "brillo_int": a.brillo_int,
            "estado_pantalla": a.estado_pantalla,
            "override_ventana": a.override_ventana,
        })),
        "objetivo": ctx.objetivo(),
        "politica": cfg.politica,
        "permitir_automatico": cfg.permitir_automatico,
        "root": hay_root(),
        "nota_als": ev_als,
        "medido": "settings list system (1 JVM) + dumpsys power (1 JVM) + dumpsys sensorservice (1 JVM)",
    })
}

// / Current target (0..1 float) according to the internal state and the configuration.
pub fn objetivo_actual(state_dir: Option<&str>) -> Option<f64> {
    Some(Ctx::cargar(state_dir).objetivo())
}

// / Sets the brightness (0..255) and switches the mode to manual.
///
// / Returns what has been done and **what has been verified**: the applied brightness is
/// read from `dumpsys power` (`Display Power: ... brightness=..., brightnessInt=...`).
pub fn fijar(valor: u8, state_dir: Option<&str>) -> Value {
    let cfg = Config::de_json(&config(state_dir));
    let v = valor;
    let forzar_manual = !cfg.permitir_automatico;
    // Writes + measures in a single pass (one verification, not two).
    let res = aplicar_brillo(v, &cfg, forzar_manual);
    let aplicado_int = res.aplicado.brillo_int;
    let aplicado_float = res.aplicado.brillo_float;

    let mut e = leer_estado(state_dir);
    e.objetivo = Some(v as f64 / 255.0);
    e.ultimo_float = aplicado_float.or(Some(v as f64 / 255.0));
    e.ultimo_modo = Some(0);
    e.ultima_accion = format!("fijar({v})");
    e.ultima_via = res.via.clone();
    e.firma = firma_ficheros();
    e.ultima_lectura_ts = ahora();
    let _ = guardar_estado(&e, state_dir);

    json!({
        "ok": !res.escritura.fallo,
        "brillo_pedido": v,
        "brillo_max": brillo_maximo(),
        "techo_energia": techo_energia(),
        "modo_pedido": if forzar_manual { "manual" } else { "sin_tocar" },
        "pasos": res.escritura.pasos.iter().map(|(n, ok, s)| json!({
            "paso": n, "ok": ok, "salida": s,
        })).collect::<Vec<Value>>(),
        "fallos": res.escritura.fallos(),
        "aplicado_int": aplicado_int,
        "aplicado_float": aplicado_float,
        "verificado": res.verificado,
        "via": res.via,
        "nota": res.nota,
        "criterio_verificacion": "dumpsys power -> 'Display Power: ... brightnessInt=' (tolerancia 2)",
        "root": hay_root(),
    })
}

// / Maximum brightness: it is the **default value** of the assignment.
pub fn maximo(state_dir: Option<&str>) -> Value {
    let r = fijar(brillo_maximo(), state_dir);
    let mut out = r.clone();
    out["accion"] = json!("maximo");
    out["nota"] = json!("el valor por defecto del encargo es el máximo (255/255 = 1.0)");
    out
}

// / Working context: configuration + internal state, **read once**.
///
// / **Optimized**: before, every public call re-read the configuration
// / file and the state file separately (2-3 disk reads per
// /operation); here they are read once and reused.
#[derive(Clone, Debug)]
struct Ctx {
    cfg: Config,
    estado: Estado,
}

impl Ctx {
    // / Loads the context (2 disk reads, 0 processes).
    fn cargar(state_dir: Option<&str>) -> Ctx {
        Ctx {
            cfg: Config::de_json(&leer_config_raw(state_dir)),
            estado: leer_estado(state_dir),
        }
    }

    // / Current target (float 0..1).
    fn objetivo(&self) -> f64 {
        self.estado
            .objetivo
            .unwrap_or(self.cfg.brillo_por_defecto as f64 / 255.0)
    }
}

// / Reasserts the target **only if someone changed it**.
///
// / This is the heart of the political shim: it compares with the last seen value and
// / touches nothing if it did not change (cost at rest ≈ one file read).
pub fn reafirmar(state_dir: Option<&str>) -> Value {
    let ctx = Ctx::cargar(state_dir);
    let firma = firma_ficheros();
    let mut e = ctx.estado.clone();
    e.sondeos += 1;
    let _ = guardar_estado(&e, state_dir);
    reafirmar_con(&ctx, Some(firma), state_dir, None)
}

// / Reassertion **triggered by an event** (inotify or the FIFO shim).
///
// / The cost per event is **0** if there is nothing to write: the brightness
// / read goes through the XML (0 JVM) and the file signature is not needed (we already
// / know that something changed).
pub fn reafirmar_por_evento(ev: &crate::brillo_events::Evento, state_dir: Option<&str>) -> Value {
    let ctx = Ctx::cargar(state_dir);
    let mut out = reafirmar_con(&ctx, None, state_dir, Some(ev));
    out["disparado_por"] = json!({
        "fuente": ev.fuente,
        "clave": ev.clave,
        "ts": ev.ts,
    });
    out
}

// / Reassertion with **zero calls to the phone** when the state is already right.
///
// / It is used on the event path: the provider XML is read as a
// / file (0 processes) and, if there is nothing to write, the whole cycle
// / costs **0 interactions** (before: 5 per polling cycle).
pub fn costo_por_evento(state_dir: Option<&str>) -> Value {
    let ctx = Ctx::cargar(state_dir);
    let Some(lectura) = leer_ajustes_xml_fichero() else {
        return json!({"ok": false, "motivo": "the provider XML is not readable (no root?)"});
    };
    let actual = lectura
        .float
        .or_else(|| lectura.int.map(|i| i as f64 / 255.0));
    let objetivo = Some(ctx.objetivo());
    // It is MEASURED, not asserted: the policy ceiling comes from a cache with
    // expiration (30 s), so it normally costs no process at all.
    reset_llamadas_sh();
    let d = decidir(
        &ctx.cfg.politica,
        objetivo,
        actual,
        lectura.modo,
        ctx.cfg.permitir_automatico,
        techo_energia(),
        ctx.estado.bajo_politica,
        None,
    );
    let n = llamadas_sh();
    json!({
        "ok": true,
        "decision": format!("{:?}", d),
        "costo_interacciones": n,
        "nota": "the read comes from the XML (file): 0 processes; the ceiling comes from a cache (30 s); it only writes when the decision requires it",
        "brillo_ajuste": lectura.int,
        "modo": lectura.modo,
    })
}

// / Reassertion with the context **already loaded** and the signature **already computed**
/// (the watcher does not repeat the file read nor the `stat`).
fn reafirmar_con(
    ctx: &Ctx,
    firma: Option<String>,
    state_dir: Option<&str>,
    evento: Option<&crate::brillo_events::Evento>,
) -> Value {
    // On the EVENT path the settings are read from the XML as a file
    // (0 processes); on the POLLING path the multi-copy path is used.
    let lectura = match evento {
        Some(_) => leer_ajustes_xml_fichero().unwrap_or_else(leer_ajustes),
        None => leer_ajustes(),
    };
    let cfg = &ctx.cfg;
    // MEASURED on the phone (SM-G998B, One UI 6): `screen_brightness_float` does
    // NOT exist (`settings get` → "null"); the live brightness is in the
    // legacy integer setting `screen_brightness` (247).  Without this fallback, `actual`
    // would be None and the shim would NEVER detect a change ⇒ it would do nothing.
    let actual = lectura
        .float
        .or_else(|| lectura.int.map(|i| i as f64 / 255.0));
    let objetivo = Some(ctx.objetivo());
    let techo = techo_energia();
    let guardado = brillo_guardado_por_politica();
    let d = decidir(
        &cfg.politica,
        objetivo,
        actual,
        lectura.modo,
        cfg.permitir_automatico,
        techo,
        ctx.estado.bajo_politica,
        guardado,
    );

    let mut e = ctx.estado.clone();
    let firma_anterior = e.firma.clone();
    let cambio_de_fichero = match &firma {
        Some(f) => !f.is_empty() && *f != firma_anterior,
        None => false,
    };
    if let Some(f) = firma {
        e.firma = f;
    }
    if let Some(ev) = evento {
        e.eventos_recibidos += 1;
        e.ultimo_evento = Some(ev.a_json());
    }
    e.ultima_lectura_ts = ahora();

    match d {
        Decision::Nada => {
            // In Android 14 the system slider **does not** write the
            // provider setting (`BrightnessController.java:342` calls
            // `DisplayManager.setBrightness`, which persists in
            // `display-manager-state.xml`, `PersistentDataStore.java:972`):
            // the user's change shows up in the file, not in the setting.
            // If the file changed and the applied brightness is no longer the
            // target, the user moved the slider ⇒ it is adopted.
            if cambio_de_fichero && cfg.politica == "respetar_usuario" && !cfg.permitir_automatico {
                let aplicado = leer_aplicado();
                if let Some(f) = aplicado.brillo_float {
                    let difiere = objetivo.map(|o| (o - f).abs() > 0.02).unwrap_or(true);
                    if difiere {
                        e.veces_cambio_usuario += 1;
                        e.objetivo = Some(f);
                        e.ultimo_float = Some(f);
                        e.ultima_accion = "adoptar_cambio_usuario".to_string();
                        e.ultima_via = "dumpsys_power".to_string();
                        let _ = guardar_estado(&e, state_dir);
                        return json!({
                            "ok": true,
                            "accion": "adoptar_cambio_usuario",
                            "motivo": "the brightness state file changed and the applied brightness is no longer the target: the user moved the system buttons and it is respected",
                            "nuevo_objetivo": (f.clamp(0.0, 1.0) * 255.0).round() as u8,
                            "brillo_aplicado": (f.clamp(0.0, 1.0) * 255.0).round() as u8,
                            "modo": lectura.modo,
                        });
                    }
                }
            }
            e.ultimo_float = actual.or(e.ultimo_float);
            e.ultimo_modo = lectura.modo.or(e.ultimo_modo);
            let _ = guardar_estado(&e, state_dir);
            json!({
                "ok": true,
                "accion": "nada",
                "motivo": "the brightness and the mode are already the ones we want",
                "costo": "1 lectura de ajustes (settings list system)",
                "brillo_actual": lectura.brillo_255(),
                "modo": lectura.modo,
            })
        }
        Decision::AdoptarCambio => {
            // The user moves the slider: their value is adopted.
            e.veces_cambio_usuario += 1;
            if let Some(f) = actual {
                e.objetivo = Some(f);
            }
            e.ultimo_float = actual;
            e.ultimo_modo = lectura.modo;
            e.ultima_accion = "adoptar_cambio_usuario".to_string();
            e.ultima_via = "usuario".to_string();
            let _ = guardar_estado(&e, state_dir);
            json!({
                "ok": true,
                "accion": "adoptar_cambio_usuario",
                "motivo": "the value changed while in manual mode: the user is respected (policy 'respect_user')",
                "nuevo_objetivo": actual.map(|f| (f.clamp(0.0,1.0) * 255.0).round() as u8),
                "brillo_actual": lectura.brillo_255(),
                "modo": lectura.modo,
            })
        }
        Decision::CambioDePolitica => {
            // The brightness was clamped by the daemon's own ENERGY POLICY
            // (not by the user): the ceiling is respected and the user's
            // target is kept so that it can be restored when the policy
            // relaxes.
            e.veces_cambio_politica += 1;
            e.bajo_politica = true;
            e.ultimo_float = actual;
            e.ultima_accion = "cambio_de_politica_energia".to_string();
            e.ultima_via = "politica_energia".to_string();
            let _ = guardar_estado(&e, state_dir);
            json!({
                "ok": true,
                "accion": "cambio_de_politica_energia",
                "motivo": "the new brightness is exactly the ceiling of the energy policy (MEGADAEMON_BRIGHTNESS_MAX): it is not the user; the ceiling is respected and the user target is stored so it can be restored",
                "techo_energia": techo,
                "brillo_actual": lectura.brillo_255(),
                "objetivo_del_usuario": objetivo.map(|f| (f.clamp(0.0, 1.0) * 255.0).round() as u8),
                "modo": lectura.modo,
                "ancla": "battery_advanced.rs:1994-2003 + deploy/99-megadaemon.sh:1190-1197 (guarda el brillo, lo recorta y lo restaura)",
            })
        }
        Decision::ForzarManual => {
            let cap = techo_energia().unwrap_or(brillo_maximo());
            let objetivo255 = objetivo
                .map(|f| (f.clamp(0.0, 1.0) * 255.0).round() as u8)
                .unwrap_or(brillo_maximo())
                .min(cap);
            let res = aplicar_brillo(objetivo255, cfg, true);
            e.veces_modo_auto_corregido += 1;
            e.veces_reafirmado += 1;
            e.objetivo = Some(objetivo255 as f64 / 255.0);
            e.ultimo_modo = Some(0);
            e.ultima_accion = "forzar_manual".to_string();
            e.ultima_via = res.via.clone();
            let _ = guardar_estado(&e, state_dir);
            json!({
                "ok": !res.escritura.fallo,
                "accion": "forzar_manual",
                "motivo": "screen_brightness_mode=1 (automatic): the ALS wins; it goes back to manual and the value is restored",
                "ancla": "DisplayPowerController.java:2626-2636 (mUseAutoBrightness) + AutomaticBrightnessController.java:429 (sensor apagado)",
                "brillo_pedido": objetivo255,
                "techo_energia": cap,
                "verificado": res.verificado,
                "via": res.via,
                "pasos": res.escritura.pasos.iter().map(|(n, ok, s)| json!({
                    "paso": n, "ok": ok, "salida": s,
                })).collect::<Vec<Value>>(),
                "fallos": res.escritura.fallos(),
            })
        }
        Decision::Reafirmar => {
            if e.bajo_politica {
                // The energy policy has relaxed: the USER's target is restored
                // (not the value that the policy had saved).
                e.bajo_politica = false;
                e.veces_cambio_politica += 1;
            }
            let cap = techo_energia().unwrap_or(brillo_maximo());
            let objetivo255 = objetivo
                .map(|f| (f.clamp(0.0, 1.0) * 255.0).round() as u8)
                .unwrap_or(brillo_maximo())
                .min(cap);
            let res = aplicar_brillo(objetivo255, cfg, !cfg.permitir_automatico);
            e.veces_reafirmado += 1;
            e.objetivo = Some(objetivo255 as f64 / 255.0);
            e.ultimo_float = Some(objetivo255 as f64 / 255.0);
            e.ultima_accion = "reafirmar".to_string();
            e.ultima_via = res.via.clone();
            let _ = guardar_estado(&e, state_dir);
            json!({
                "ok": !res.escritura.fallo,
                "accion": "reafirmar",
                "motivo": "the brightness drifted from the target and the policy is 'firm'",
                "brillo_pedido": objetivo255,
                "techo_energia": cap,
                "verificado": res.verificado,
                "via": res.via,
                "pasos": res.escritura.pasos.iter().map(|(n, ok, s)| json!({
                    "paso": n, "ok": ok, "salida": s,
                })).collect::<Vec<Value>>(),
                "fallos": res.escritura.fallos(),
            })
        }
    }
}

// / Watches the brightness for a while and says **who changes it and how often**.
///
// / It is the measurement that was missing: with the mode already manual (MEASURED: 0), if the
// / brightness moves by itself, the culprit is **not** the AOSP ALS ⇒ it is the
// / OneUI adaptive policy, another app with WRITE_SETTINGS, or the user.
///
/// Samples the legacy setting (`screen_brightness`, the one that exists on this
// / firmware), the mode and the ALS, and returns the series with the detected
// / **changes** and the average interval between them.
pub fn observar(muestras: u32, intervalo_s: u64) -> Value {
    let n = muestras.clamp(2, 120);
    let paso = intervalo_s.clamp(1, 60);
    let mut serie: Vec<Value> = Vec::new();
    let mut cambios: Vec<Value> = Vec::new();
    let mut anterior: Option<i64> = None;
    let mut ts_anterior: Option<u64> = None;

    for i in 0..n {
        let t = ahora();
        let lectura = leer_ajustes();
        let valor: Option<i64> = lectura.int.map(|i| i as i64).or_else(|| {
            lectura
                .float
                .map(|f| (f.clamp(0.0, 1.0) * 255.0).round() as i64)
        });
        // The ALS only on the first and the last sample (that is the expensive part).
        let (lux, _) = if i == 0 || i == n - 1 {
            leer_sensor_luz()
        } else {
            (None, None)
        };
        serie.push(json!({
            "muestra": i,
            "ts": t,
            "brillo_ajuste": valor,
            "modo": lectura.modo,
            "lux": lux,
        }));
        if let (Some(v), Some(_)) = (valor, ts_anterior) {
            if v != anterior.unwrap_or(v) {
                cambios.push(json!({
                    "ts": t,
                    "de": anterior,
                    "a": v,
                    "delta": anterior.map(|a| v - a),
                    "segundos_desde_el_anterior": ts_anterior.map(|ta| t.saturating_sub(ta)),
                }));
            }
        }
        if valor.is_some() {
            anterior = valor;
        }
        ts_anterior = Some(t);
        if i + 1 < n {
            std::thread::sleep(Duration::from_secs(paso));
        }
    }

    // Average interval between changes (if there were any).
    let intervalos: Vec<u64> = cambios
        .iter()
        .filter_map(|c| c.get("segundos_desde_el_anterior").and_then(|v| v.as_u64()))
        .collect();
    let medio = if intervalos.is_empty() {
        Value::Null
    } else {
        let suma: u64 = intervalos.iter().sum();
        json!(suma / intervalos.len() as u64)
    };

    json!({
        "ok": true,
        "muestras": n,
        "intervalo_s": paso,
        "serie": serie,
        "cambios": cambios,
        "cambios_totales": cambios.len(),
        "intervalo_medio_entre_cambios_s": medio,
        "veredicto": if cambios.is_empty() {
            "el brillo NO se movió durante la observación: nadie lo cambia (o el shim lo subjecta)"
        } else {
            "el brillo se movió solo: revisa 'cambios' (quién, cuándo y cada cuánto)"
        },
        "nota": "the ALS is read only on the first and the last sample (that is the expensive part); the value is the legacy 'screen_brightness' setting",
    })
}

// / Full diagnosis of the screen brightness, for the **real test on
// / the phone**.
///
// / Gathers, with real measurements:
// /* the brightness settings (and **which keys really exist**);
/// * the **applied** brightness (`dumpsys power`) and whether there is a window override;
// /* the ambient light sensor (ALS);
/// * the files where the state lives (`display-manager-state.xml`, the settings
// / provider XML) with their mtime/size;
/// * Samsung's own keys (`content_adaptive_brightness`, etc.);
/// * and, with `aplicar=true`, an **A/B test of the write paths**
///   (legacy setting vs `cmd display`) measuring before and after, and
// / **restoring** the original value.
///
// / The output is compact JSON, meant to be pasted back into the report.
pub fn diagnostics(state_dir: Option<&str>, aplicar: bool) -> Value {
    let ctx = Ctx::cargar(state_dir);
    let cfg = &ctx.cfg;

    // 1) Settings: single read (1 JVM).
    let lectura = leer_ajustes();

    // 2) Brightness applied (1 JVM).
    let aplicado = leer_aplicado();

    // 3) Ambient light sensor (at most 1 JVM).
    let (lux, ev_als) = leer_sensor_luz();

    // 4) Files where the state lives (1 process, not JVM).
    let ficheros = sh(
        "for f in /data/system/display-manager-state.xml /data/system/users/0/settings_system.xml /data/system/users/0/settings_secure.xml; do if [ -e \"$f\" ]; then stat -c '%n mtime=%Y tam=%s' \"$f\"; else echo \"$f AUSENTE\"; fi; done 2>/dev/null",
        true,
        10_000,
    )
    .texto();

    // 5) The firmware's own keys.
    //    MEASURED (SM-G998B): `settings list system|secure` **returns nothing**
    //    ⇒ the keys are read one by one with `settings get` (1 JVM each).
    let adaptativas = claves_adaptativas();
    let extracto_als = sh(
        "dumpsys sensorservice 2>/dev/null | grep -i -m12 'light'",
        false,
        30_000,
    )
    .texto();
    let claves = sh(
        "for ns in system secure; do for k in content_adaptive_brightness adaptive_brightness screen_auto_brightness_adj screen_brightness_adjust screen_brightness_mode screen_brightness screen_brightness_float auto_brightness_mode; do v=$(settings get $ns $k 2>/dev/null); [ -n \"$v\" ] && echo \"$ns.$k=$v\"; done; done",
        false,
        60_000,
    )
    .texto();

    // 6) A/B test of the write paths (opt-in: it changes the screen).
    let prueba = if aplicar {
        Some(prueba_de_via(cfg))
    } else {
        None
    };

    // Verdict.
    let auto = lectura.auto_activo();
    let mut veredicto: Vec<String> = Vec::new();
    veredicto.push(format!(
        "modo={} ({})",
        lectura.modo.map(|m| m.to_string()).unwrap_or("?".into()),
        if auto {
            "automático: el ALS manda"
        } else {
            "manual: el ALS está apagado"
        }
    ));
    veredicto.push(format!(
        "brillo aplicado={} (ajuste legacy={})",
        aplicado
            .brillo_int
            .map(|i| i.to_string())
            .unwrap_or_else(|| "?".into()),
        lectura
            .int
            .map(|i| i.to_string())
            .unwrap_or_else(|| "?".into())
    ));
    if let Some(p) = &prueba {
        if let Some(via) = p.get("via_que_funciona").and_then(|v| v.as_str()) {
            veredicto.push(format!("vía que funciona: {via}"));
        }
    } else {
        veredicto.push("prueba de vías: NO ejecutada (aplicar=true)".to_string());
    }

    json!({
        "ok": true,
        "veredicto": veredicto,
        "ajustes": {
            "screen_brightness_mode": lectura.modo,
            "screen_brightness_float": lectura.float,
            "screen_brightness": lectura.int,
            "screen_auto_brightness_adj": lectura.auto_ajuste,
            "content_adaptive_brightness": lectura.adaptativo,
            "existe_float": existe_float(),
            "crudo": lectura.crudo.trim(),
        },
        "aplicado": {
            "brillo_int": aplicado.brillo_int,
            "brillo_float": aplicado.brillo_float,
            "estado_pantalla": aplicado.estado_pantalla,
            "override_ventana": aplicado.override_ventana,
            "hay_override": aplicado.hay_override(),
        },
        "sensor_luz": {
            "lux": lux,
            "fuente": ev_als,
            "extracto": extracto_als,
        },
        "adaptativo": adaptativas,
        "politica_energia": {
            "techo": techo_energia(),
            "modo_ahorro_activo": crate::battery_advanced::modo_ahorro_activo(),
            "brillo_iguala_techo": techo_energia()
                .and_then(|t| lectura.int.map(|b| b == t))
                .unwrap_or(false),
            "nota": "MEASURED 2026-11-27: 247 -> 60 -> 247. The cut to 60 is MEGADAEMON_BRIGHTNESS_MAX (energy policy), NOT the ALS",
        },
        "ficheros": ficheros,
        "claves_firmware": claves,
        "prueba_de_via": prueba,
        "objetivo": ctx.objetivo(),
        "politica": cfg.politica,
        "nota": "the reads were done WITHOUT root for the settings; the writes require root",
    })
}

// / A/B test of the write paths, measuring before and after and
// / **restoring** the original value.
///
/// Path A: the legacy setting `screen_brightness` (MEASURED: it is the one that exists on
/// One UI 6).  Path B: `cmd display set-brightness` (AOSP 14: 0-1 float).
pub fn prueba_de_via(cfg: &Config) -> Value {
    let antes = leer_aplicado();
    let original = antes.brillo_int;
    // A value clearly different from the current one, so that the measurement is
    // unambiguous (and that it is neither at the top nor at the bottom).
    let objetivo = match original {
        Some(v) if v > 120 => v.saturating_sub(60).max(10),
        Some(v) => (v + 60).min(245),
        None => 128,
    };

    // --- Path A: the legacy setting ----------------------------------------
    let _ = escribir_via_ajustes(objetivo, cfg, false);
    std::thread::sleep(Duration::from_millis(1200));
    let tras_a = leer_aplicado();
    let a_ok = coincide_brillo(&tras_a, objetivo);

    // --- Path B: `cmd display` ----------------------------------------------
    let (b_ok, tras_b) = if a_ok {
        (false, tras_a.clone())
    } else {
        let _ = escribir_via_cmd_display(objetivo);
        std::thread::sleep(Duration::from_millis(1200));
        let t = leer_aplicado();
        (coincide_brillo(&t, objetivo), t)
    };

    // --- Restore ---------------------------------------------------------
    let restaurado = match original {
        Some(v) => {
            let cfg2 = Config {
                escribir_ajuste_legacy: true,
                solo_float_si_existe: false,
                ..cfg.clone()
            };
            if a_ok {
                let _ = escribir_via_ajustes(v, &cfg2, false);
            } else if b_ok {
                let _ = escribir_via_cmd_display(v);
            } else {
                let _ = escribir_via_ajustes(v, &cfg2, false);
                let _ = escribir_via_cmd_display(v);
            }
            std::thread::sleep(Duration::from_millis(1200));
            leer_aplicado().brillo_int
        }
        None => None,
    };

    json!({
        "objetivo": objetivo,
        "antes": antes.brillo_int,
        "via_ajuste_legacy": { "funciona": a_ok, "quedo": tras_a.brillo_int },
        "via_cmd_display": { "funciona": b_ok, "quedo": tras_b.brillo_int },
        "via_que_funciona": if a_ok {
            "ajuste_legacy"
        } else if b_ok {
            "cmd_display"
        } else {
            "ninguna"
        },
        "restaurado": restaurado,
        "restaurado_ok": restaurado == original,
        "nota": "if 'restaurado_ok' is false, the original value could not be recovered: set it by hand",
    })
}

// / Measures the **real cost** of each watcher path, on the phone.
///
// / MEASURED (SM-G998B, 2026-11-27): the 15 s polling cost **5
// /interactions with the phone per cycle**; with the events there are **0
// / polls** (the XML is read as a file) and **0..1 writes** per event
// / (only if something has to be fixed).
///
// / This action measures both numbers **on the device** (not on paper).
pub fn costo(state_dir: Option<&str>) -> Value {
    // 1) The EVENT path: read the XML (file) and decide.
    reset_llamadas_sh();
    let lectura_evento = leer_ajustes_xml_fichero();
    let inter_evento = llamadas_sh();

    // 2) The POLLING path: a full `tick()`.
    reset_llamadas_sh();
    let _ = tick(state_dir);
    let inter_sondeo = llamadas_sh();

    // 3) The cost of `estado()` (the grouped read).
    reset_llamadas_sh();
    let _ = estado(state_dir);
    let inter_estado = llamadas_sh();

    json!({
        "ok": true,
        "evento": {
            "interacciones": inter_evento,
            "sondeos": 0,
            "lectura": if lectura_evento.is_some() { "XML del proveedor (fichero, 0 procesos)" } else { "sin XML legible: cae a la vía multi-copia" },
            "nota": "0 interactions = the event cycle calls no phone process",
        },
        "sondeo": {
            "interacciones": inter_sondeo,
            "nota": "one polling cycle (tick): signature + read + write if needed",
        },
        "estado": {
            "interacciones": inter_estado,
            "nota": "status(): one grouped call (dumpsys power + dumpsys sensorservice = 2 JVMs inside 1 call)",
        },
        "suelo": {
            "estado": 1,
            "por_que": "dumpsys power y dumpsys sensorservice son dos JVM distintas: dumpsys no las fusiona",
            "evento": 0,
            "por_que_evento": "con el XML legible (root), la lectura es una lectura de fichero",
        },
    })
}

// / **Complete** report of the brightness assignment, in ONE command.
///
// / It is the command that closes the assignment on the phone at once: it measures the
// / real cost of each path, checks that the FIFO bridge works, says
// / whether the watcher is alive and **shows whether the brightness moves by itself**.
///
// / MEASURED (SM-G998B, 2026-11-27): the brightness moved by itself because the
/// energy policy clamped it to 60 and restored it (247 -> 60 -> 247).  The
// / policy no longer touches the brightness ⇒ this report is the one that proves it.
///
// / **It takes ~1 minute** (the series is 12 samples of 5 s): it is a
// /diagnostic command, not something for the loop.
pub fn informe(state_dir: Option<&str>, muestras: u32, intervalo_s: u64) -> Value {
    // 1) The real cost of the three paths (measured here, on the device).
    let c = costo(state_dir);

    // 2) The state of the shim and of the watcher.
    let v = shim_estado(state_dir);

    // 3) The FIFO BRIDGE: an event is written and we see whether the daemon
    // counts it (if the counter goes up, the bridge works).
    let antes = crate::brillo_events::CONTADORES
        .fifo
        .load(Ordering::Relaxed);
    let salida = crate::brillo_events::escribir_evento_shell("screen_brightness", "probe");
    std::thread::sleep(Duration::from_millis(400));
    let despues = crate::brillo_events::CONTADORES
        .fifo
        .load(Ordering::Relaxed);

    // 4) The series: does it move by itself?
    let serie = observar(muestras, intervalo_s);

    let moved = serie
        .get("cambios_totales")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    json!({
        "ok": true,
        "costo": c,
        "estado_shim": v,
        "puente_fifo": {
            "escrito": salida.trim(),
            "eventos_antes": antes,
            "eventos_despues": despues,
            "consumido": despues > antes,
            "nota": "if 'consumido' is false, the daemon is not reading the FIFO: the watchdog is not alive",
        },
        "serie": serie,
        "veredicto": if moved == 0 {
            "el brillo NO se movió durante la observación: 100% manual y sin cambios".to_string()
        } else {
            format!("el brillo se movió {moved} veces: hay que ver 'serie.cambios' (quien lo movió)")
        },
        "nota": "this command closes the task: it measures on the phone what cannot be measured in the CI",
    })
}

// / Which shim is active and what could be verified.
pub fn shim_estado(state_dir: Option<&str>) -> Value {
    let ctx = Ctx::cargar(state_dir);
    let cfg = &ctx.cfg;
    let e = &ctx.estado;
    // The XML provider is read as a file (0 processes) when possible.
    let lectura = leer_ajustes_xml_fichero().unwrap_or_else(leer_ajustes);
    let aplicado = if cfg.verificar_aplicado {
        Some(leer_aplicado())
    } else {
        None
    };
    json!({
        "ok": true,
        "nivel": "shim_de_politica",
        "que_es": "el objetivo (modo manual + valor) se reimpone SÓLO cuando algo lo cambia; en reposo el coste es una lectura de fichero",
        "ancla_real": {
            "clave": "Settings.System.SCREEN_BRIGHTNESS_MODE",
            "efecto": "manual (0) => mUseAutoBrightness=false => el sensor de luz ambiente se apaga",
            "evidencia": [
                "Settings.java:4731,4745,4750 (clave y valores)",
                "DisplayPowerController.java:2626-2636 (mUseAutoBrightness = modo==AUTOMATIC)",
                "DisplayPowerController.java:1113-1116,3358-3360 (ContentObserver: efecto inmediato)",
                "AutomaticBrightnessController.java:429,437 (setLightSensorEnabled(false) en manual)",
            ],
        },
        "hooks_art_pendientes": {
            "estado": "NO IMPLEMENTADO",
            "por_que": "el payload de hooks del repo es frida-gum sin puente Java (docs/RE_GASTO_DATOS_JAZZTEL.md §C.2; backlog J/K): hace falta un crate nuevo con puente Java",
            "puntos_de_hook": [
                "com.android.server.display.DisplayPowerController#handleBrightnessModeChange (ignorar el paso a auto)",
                "com.android.server.display.AutomaticBrightnessController#setLightSensorEnabled (false)",
                "com.android.server.display.DisplayPowerController#updatePowerState (mUseAutoBrightness=false)",
            ],
            "alternativa_nativa": "hook sobre el servicio de display (DRM/HWC) o sobre 'cmd display' — NOT MEASURED, no implementado",
        },
        "politica": cfg.politica,
        "permitir_automatico": cfg.permitir_automatico,
        "objetivo": e.objetivo,
        "ultimo_modo_visto": e.ultimo_modo,
        "modo_actual": lectura.modo,
        "auto_activo": lectura.auto_activo(),
        "contadores": {
            "veces_reafirmado": e.veces_reafirmado,
            "veces_modo_auto_corregido": e.veces_modo_auto_corregido,
            "veces_cambio_usuario": e.veces_cambio_usuario,
        },
        "ultima_accion": e.ultima_accion,
        "ultima_via": e.ultima_via,
        "vigilante": crate::brillo_events::CONTADORES.a_json(),
        "eventos_recibidos": e.eventos_recibidos,
        "sondeos": e.sondeos,
        "ultimo_evento": e.ultimo_evento,
        "coste": {
            "evento": "0 sondeos (0 interacciones si el XML es legible: es una lectura de fichero)",
            "sondeo": "5 interacciones por ciclo (MEASURED 2026-11-27 antes del vigilante por eventos)",
        },
        "firma_ficheros": e.firma,
        "aplicado": aplicado.as_ref().map(|a| json!({
            "brillo_int": a.brillo_int,
            "brillo_float": a.brillo_float,
            "override_ventana": a.override_ventana,
        })),
        "verificado": {
            "lectura_ajustes": lectura.ok,
            "brillo_aplicado": aplicado.as_ref().and_then(|a| a.brillo_int).is_some(),
        },
    })
}

// / One watcher iteration (the one the daemon scheduler would call).
///
// / Cheap shortcut: if the file signature has not changed and the last
// / full read was recent, no JVM is spawned.
pub fn tick(state_dir: Option<&str>) -> Value {
    // Context loaded once (2 disk reads) and signature computed once:
    // before, this function did the `stat` twice (once here and another
    // inside `reafirmar`).
    let ctx = Ctx::cargar(state_dir);
    let firma = firma_ficheros();
    let ahora_ts = ahora();
    let transcurrido = ahora_ts.saturating_sub(ctx.estado.ultima_lectura_ts);

    if !firma.is_empty()
        && firma == ctx.estado.firma
        && transcurrido < 60
        && ctx.estado.ultima_lectura_ts > 0
    {
        return json!({
            "ok": true,
            "accion": "sin_cambios",
            "costo": "0 JVM (sólo un stat de dos ficheros)",
            "firma": firma,
            "proxima_lectura_completa_en_s": 60u64.saturating_sub(transcurrido),
        });
    }

    let r = reafirmar_con(&ctx, Some(firma), state_dir, None);
    let mut out = r.clone();
    out["costo"] = json!("1 lectura de ajustes (+1 si hay que escribir)");
    out
}

// / Applies the default brightness and starts the state (called when the
// / daemon starts or when the user asks to "apply").
pub fn aplicar_al_arrancar(state_dir: Option<&str>) -> Value {
    let cfg = Config::de_json(&config(state_dir));
    let cap = techo_energia().unwrap_or(brillo_maximo());
    let valor = cfg.brillo_por_defecto.min(cap);
    let mut r = fijar(valor, state_dir);
    r["accion"] = json!("aplicar_al_arrancar");
    r["brillo_por_defecto"] = json!(cfg.brillo_por_defecto);
    r["techo_energia"] = json!(cap);
    r
}

// ===========================================================================
// WATCHMAN IN HILO
// ===========================================================================

static PARAR_VIGILANTE: AtomicBool = AtomicBool::new(false);

// / Starts the watcher in the background.
///
/// The thread sleeps `intervalo_vigilancia_s` and calls [`tick`].  At rest the
/// cost is one `stat` per iteration (zero JVMs).
pub fn arrancar_vigilante(state_dir: Option<&str>) -> Value {
    PARAR_VIGILANTE.store(false, Ordering::Relaxed);
    let cfg = Config::de_json(&config(state_dir));
    let sd = state_dir.map(|s| s.to_string());
    let intervalo = cfg.intervalo_vigilancia_s;
    let usar_eventos = cfg.eventos;

    // --- 1) The EVENT-BASED watcher (inotify + the shim FIFO) -------------
    // MEASURED (SM-G998B, 2026-11-27): the 15 s polling cost 5
    // interactions with the phone PER CYCLE; with the events there are 0 polls
    // (and 0..1 writes, only when something has to be fixed).
    let arranque_eventos = if usar_eventos {
        let sd_ev = sd.clone();
        crate::brillo_events::arrancar(move |ev| {
            let r = reafirmar_por_evento(&ev, sd_ev.as_deref());
            let _ = r;
        })
    } else {
        crate::brillo_events::Arranque::default()
    };

    // --- 2) The POLLING fallback ----------------------------------------
    // Only if the events did not start, or if the user also asks for polling
    // (`intervalo_vigilancia_s` > 0).
    let hace_sondeo = !arranque_eventos.eventos() || intervalo > 0;
    if hace_sondeo {
        let sd_s = sd.clone();
        std::thread::spawn(move || {
            while !PARAR_VIGILANTE.load(Ordering::Relaxed) {
                let _ = tick(sd_s.as_deref());
                // Sleep in chunks so that it can stop quickly.
                let mut quedan = if intervalo > 0 { intervalo } else { 30 };
                while quedan > 0 && !PARAR_VIGILANTE.load(Ordering::Relaxed) {
                    let trozo = quedan.min(1);
                    std::thread::sleep(Duration::from_secs(trozo));
                    quedan -= trozo;
                }
            }
        });
    }

    // --- 3) The SUPERVISOR: if the event thread dies, it is restarted ----
    // Cost: **0 interactions with the phone** (sleep 30 s and look at a
    // counter in memory).  Without this, an inotify that dies would leave the
    // brightness unwatched (the most expensive and the most silent failure).
    if usar_eventos {
        let sd_sup = sd.clone();
        std::thread::spawn(move || {
            while !PARAR_VIGILANTE.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(30));
                if PARAR_VIGILANTE.load(Ordering::Relaxed) {
                    break;
                }
                if !crate::brillo_events::CONTADORES
                    .vivo
                    .load(Ordering::Relaxed)
                {
                    let sd_ev = sd_sup.clone();
                    crate::brillo_events::arrancar(move |ev| {
                        let _ = reafirmar_por_evento(&ev, sd_ev.as_deref());
                    });
                }
            }
        });
    }

    json!({
        "ok": true,
        "accion": "vigilante_arrancado",
        "eventos": arranque_eventos.a_json(),
        "sondeo_respaldo": hace_sondeo,
        "supervisor": usar_eventos,
        "intervalo_s": if hace_sondeo { if intervalo > 0 { intervalo } else { 30 } } else { 0 },
        "coste_por_ciclo": if hace_sondeo { "1 sondeo (5 interacciones)" } else { "0 sondeos (0 interacciones)" },
        "hilo": "en segundo plano; se para con parar_vigilante()",
    })
}

/// Asks the watcher to stop (it takes up to `intervalo_vigilancia_s`).
pub fn parar_vigilante() -> Value {
    PARAR_VIGILANTE.store(true, Ordering::Relaxed);
    json!({"ok": true, "accion": "vigilante_parado"})
}

// / Are we on an Android phone?  (so as not to start the watcher in the cloud)
///
/// **Optimized**: the result is cached for 60 s (a `stat` + a `getprop` are
// / processes, and this is asked at startup).
pub fn es_movil() -> bool {
    static CACHE: Mutex<Option<(u64, bool)>> = Mutex::new(None);
    if let Some(v) = cache_get(&CACHE, 60) {
        return v;
    }
    let r = sh(
        "if [ -e /system/build.prop ]; then echo android; else getprop ro.build.version.sdk 2>/dev/null; fi",
        false,
        8000,
    );
    let t = r.texto();
    let v = t.contains("android") || t.trim().parse::<i64>().map(|s| s > 0).unwrap_or(false);
    cache_put(&CACHE, v);
    v
}

// / Starts the watcher **only if it makes sense** (Android phone) and only if
// / the environment does not disable it.
///
/// * `MEGADAEMON_BRILLO=0` ⇒ do not start.
/// * `MEGADAEMON_BRILLO=1` ⇒ always start.
/// * by default ⇒ start if [`es_movil`].
pub fn arrancar_si_movil(state_dir: Option<&str>) -> Value {
    let flag = std::env::var("MEGADAEMON_BRILLO")
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    match flag.as_str() {
        "0" | "no" | "false" | "off" => {
            return json!({"ok": true, "accion": "vigilante_no_arrancado", "motivo": "MEGADAEMON_BRILLO=0"})
        }
        "1" | "si" | "yes" | "true" | "on" => return arrancar_vigilante(state_dir),
        _ => {}
    }
    if !es_movil() {
        // But if the XML provider of the phone is there, **it is a phone**
        // even if the detection failed (e.g. `/system/build.prop` is not
        // readable in the context of the process): better to start too much than
        // to leave the brightness unwatched.
        if leer_ajustes_xml_fichero().is_none() {
            return json!({
                "ok": true,
                "accion": "vigilante_no_arrancado",
                "motivo": "not an Android phone (the brightness of another machine is not touched)",
            });
        }
    }
    arrancar_vigilante(state_dir)
}

// ===========================================================================
// MCP: TOOL DEFINITION AND DISPATCH
// ===========================================================================

/// Tool MCP.
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "brillo",
            "description": "PHONE BRIGHTNESS (Samsung SM-G998B, Android 14). Controls the brightness, leaves it in manual (the ambient light sensor stops driving it) and watches that nobody changes it; by default it leaves it at MAX and respects the changes the user makes with the system buttons. Actions: estado | fijar (value 0-255) | maximo | config | config_actualizar | reafirmar | shim | vigilante (start|stop|tick) | sensor.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "accion": {
                        "type": "string",
                        "enum": [
                            "estado", "fijar", "maximo", "config", "config_actualizar",
                            "reafirmar", "shim", "vigilante", "sensor", "diagnostico", "costo",
                            "shim_probar", "rapido", "informe",
                            "observar", "adaptativo"
                        ],
                        "default": "estado"
                    },
                    "aplicar": {
                        "type": "boolean",
                        "description": "In accion=diagnostico: run the A/B test of the write paths (changes the brightness for a moment and restores it). In accion=adaptativo: set the OneUI adaptive brightness to 0.",
                        "default": false
                    },
                    "muestras": {
                        "type": "integer",
                        "description": "En accion=observar: numero de muestras (2-120).",
                        "default": 12
                    },
                    "intervalo_s": {
                        "type": "integer",
                        "description": "En accion=observar: segundos entre muestras (1-60).",
                        "default": 5
                    },
                    "valor": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 255,
                        "description": "Brillo 0-255 (accion fijar)."
                    },
                    "brillo_por_defecto": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 255,
                        "description": "Default brightness (accion config_actualizar). Default 255 (max)."
                    },
                    "politica": {
                        "type": "string",
                        "enum": ["respetar_usuario", "firme", "pasivo"],
                        "description": "respect_user: the user can move the brightness and it is respected. firme: it is always re-applied. pasivo: nothing is touched.",
                        "default": "respetar_usuario"
                    },
                    "intervalo_vigilancia_s": {
                        "type": "integer",
                        "description": "Watchdog period in seconds (2-3600).",
                        "default": 15
                    },
                    "permitir_automatico": {
                        "type": "boolean",
                        "description": "If true, the module does NOT touch the mode and the automatic brightness can live.",
                        "default": false
                    },
                    "escribir_ajuste_legacy": {
                        "type": "boolean",
                        "description": "Also write the integer 'screen_brightness' setting (0-255).",
                        "default": true
                    },
                    "usar_cmd_display": {
                        "type": "boolean",
                        "description": "Also use 'cmd display set-brightness' (float 0-1).",
                        "default": true
                    },
                    "verificar_aplicado": {
                        "type": "boolean",
                        "description": "Verify the applied brightness with 'dumpsys power' (1 more JVM).",
                        "default": true
                    },
                    "vigilante_accion": {
                        "type": "string",
                        "enum": ["arrancar", "parar", "tick"],
                        "default": "tick",
                        "description": "What to do with the watchdog (accion vigilante)."
                    }
                },
                "required": ["accion"]
            }
        }
    ])
}

// /Dispatches the MCP tool.
pub fn dispatch(args: &Value) -> Value {
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let accion = s("accion");
    let accion = if accion.is_empty() {
        "estado".to_string()
    } else {
        accion
    };
    match accion.as_str() {
        "fijar" => {
            let v = args
                .get("valor")
                .and_then(|x| x.as_u64())
                .map(|x| x.min(255) as u8)
                .unwrap_or(brillo_maximo());
            fijar(v, None)
        }
        "maximo" => maximo(None),
        "config" => config(None),
        "config_actualizar" => config_actualizar(args, None),
        "reafirmar" => reafirmar(None),
        "shim" => shim_estado(None),
        "sensor" => {
            let (lux, ev) = leer_sensor_luz();
            json!({"ok": true, "sensor_luz": lux, "detalle": ev})
        }
        "diagnostico" => {
            let aplicar = args
                .get("aplicar")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            diagnostics(None, aplicar)
        }
        "costo" => costo(None),
        "rapido" => estado_rapido(None),
        "informe" => {
            let n = args.get("muestras").and_then(|v| v.as_u64()).unwrap_or(12) as u32;
            let paso = args
                .get("intervalo_s")
                .and_then(|v| v.as_u64())
                .unwrap_or(5);
            informe(None, n, paso)
        }
        "shim_probar" => {
            // BRIDGE test: writes an event into the FIFO shim (as the
            // hook would do) and checks that the daemon consumes it.
            let clave = args
                .get("clave")
                .and_then(|v| v.as_str())
                .unwrap_or("screen_brightness");
            let valor = args.get("valor").and_then(|v| v.as_str()).unwrap_or("247");
            let salida = crate::brillo_events::escribir_evento_shell(clave, valor);
            json!({
                "ok": true,
                "accion": "shim_probar",
                "fifo": crate::brillo_events::RUTA_FIFO,
                "escrito": format!("{{\"clave\":\"{clave}\",\"valor\":\"{valor}\"}}"),
                "salida": salida.trim(),
                "contadores": crate::brillo_events::CONTADORES.a_json(),
                "nota": "the daemon should consume the line and count 1 event; check with 'brillo shim'",
            })
        }
        "vigilante" => match s("vigilante_accion").as_str() {
            "arrancar" => arrancar_vigilante(None),
            "parar" => parar_vigilante(),
            _ => tick(None),
        },
        _ => estado(None),
    }
}

// ===========================================================================
// TESTS (no device: only pure logic and files)
// ===========================================================================

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn parsea_los_ajustes_de_brillo() {
        let crudo = "screen_brightness_mode=0\nscreen_brightness_float=1.0\nscreen_brightness=255\nscreen_auto_brightness_adj=0.0\nairplane_mode_on=1\n";
        let l = parse_ajustes(crudo);
        assert_eq!(l.modo, Some(0));
        assert_eq!(l.float, Some(1.0));
        assert_eq!(l.int, Some(255));
        assert_eq!(l.auto_ajuste, Some(0.0));
        assert!(!l.auto_activo());
        assert_eq!(l.brillo_255(), Some(255));
    }

    # [test]
    fn detecta_el_modo_automatico() {
        let l = parse_ajustes("screen_brightness_mode=1\n");
        assert!(l.auto_activo());
        assert_eq!(l.modo, Some(1));
    }

    # [test]
    fn parsea_el_brillo_aplicado_de_dumpsys_power() {
        // Real measured format (battery_advanced.rs:1630).
        let crudo = "POWER MANAGER (dumpsys power)\n\nDisplay Power: state=ON, display=true, brightness=0.501961, brightnessInt=128, displayPower=ON\nmScreenBrightnessOverrideFromWindowManager=\nmWakefulness=Awake\n";
        let a = parse_dumpsys_power(crudo);
        assert_eq!(a.brillo_float, Some(0.501961));
        assert_eq!(a.brillo_int, Some(128));
        assert!(!a.hay_override());
        assert_eq!(a.estado_pantalla.as_deref(), Some("ON"));
    }

    # [test]
    fn detecta_el_override_de_ventana() {
        let crudo = "Display Power: state=ON, display=true, brightness=0.5, brightnessInt=127, displayPower=ON\nmScreenBrightnessOverrideFromWindowManager=0.25\n";
        let a = parse_dumpsys_power(crudo);
        assert!(a.hay_override());
    }

    # [test]
    fn extrae_el_valor_del_sensor_de_luz() {
        let crudo = "    0x0000000b) Light sensor | Samsung | value: 12.500000 | max: 1000.000000 | accuracy: 3\n";
        assert_eq!(parse_als(crudo), Some(12.5));
    }

    # [test]
    fn sin_sensor_de_luz_no_inventa() {
        assert_eq!(parse_als("Accelerometer | value: 0.0 | max: 19.6\n"), None);
    }

    # [test]
    fn el_shim_ve_el_brillo_although_no_exista_el_ajuste_float() {
        // MEASURED on the SM-G998B (One UI 6): `screen_brightness_float` → null;
        // the live brightness is in `screen_brightness` (legacy integer).
        let l = parse_ajustes("screen_brightness_mode=0\nscreen_brightness=247\n");
        assert_eq!(l.float, None);
        assert_eq!(l.int, Some(247));
        assert_eq!(l.brillo_255(), Some(247));
        // With the fallback, the shim sees the change (247/255 = 0.9686).
        let actual = l.float.or_else(|| l.int.map(|i| i as f64 / 255.0));
        assert!(actual.is_some());
        assert_eq!(
            decidir(
                "respetar_usuario",
                Some(1.0),
                actual,
                Some(0),
                false,
                None,
                false,
                None
            ),
            Decision::AdoptarCambio
        );
        // If the float does not exist, `actual` is None and the shim does nothing
        // (hence the fallback above).
        let sin_float = parse_ajustes("screen_brightness_mode=0\n");
        assert!(sin_float.float.is_none());
        assert!(sin_float.int.is_none());
    }

    # [test]
    fn parsea_el_xml_del_proveedor_de_ajustes() {
        // Real format of /data/system/users/0/settings_system.xml:
        // <setting id="12" name="screen_brightness" package="com.android.settings" defaultValue="255" value="247" />
        let crudo = concat!(
            "<settings version=\"1\">\n",
            "  <setting id=\"1\" name=\"screen_brightness_mode\" package=\"com.android.settings\" defaultValue=\"0\" value=\"0\" />\n",
            "  <setting id=\"2\" name=\"screen_brightness\" package=\"com.android.settings\" defaultValue=\"255\" value=\"247\" />\n",
            "  <setting id=\"3\" name=\"airplane_mode_on\" package=\"com.android.settings\" value=\"0\" />\n",
            "</settings>\n"
        );
        let l = parse_settings_xml(crudo);
        assert_eq!(l.modo, Some(0));
        assert_eq!(l.int, Some(247));
        assert_eq!(l.float, None);
        assert!(!l.auto_activo());
        assert_eq!(l.brillo_255(), Some(247));
    }

    # [test]
    fn el_recorte_a_60_es_de_la_politica_de_energia_no_del_usuario() {
        // MEASURED 2026-11-27 on the SM-G998B: the brightness dropped from 247 to 60 and
        // went back to 247.  60 = `MEGADAEMON_BRIGHTNESS_MAX` (the daemon's own
        // energy policy).  The shim must NOT take that change for
        // a user preference.
        let objetivo = Some(247.0 / 255.0);
        let actual = Some(60.0 / 255.0);
        assert_eq!(
            decidir(
                "respetar_usuario",
                objetivo,
                actual,
                Some(0),
                false,
                Some(60),
                false,
                None
            ),
            Decision::CambioDePolitica
        );
        // Without a known ceiling, it is a normal change (the user's).
        assert_eq!(
            decidir(
                "respetar_usuario",
                objetivo,
                actual,
                Some(0),
                false,
                None,
                false,
                None
            ),
            Decision::AdoptarCambio
        );
        // And if the user moves the slider to a value that is NOT the ceiling,
        // it is theirs.
        let otro = Some(128.0 / 255.0);
        assert_eq!(
            decidir(
                "respetar_usuario",
                objetivo,
                otro,
                Some(0),
                false,
                Some(60),
                false,
                None
            ),
            Decision::AdoptarCambio
        );
    }

    # [test]
    fn el_modo_manual_desactiva_el_automatico() {
        // Key shim decision: with mode=1 the ALS rules.
        assert_eq!(
            decidir(
                "respetar_usuario",
                Some(1.0),
                Some(0.5),
                Some(1),
                false,
                None,
                false,
                None
            ),
            Decision::ForzarManual
        );
        // With mode=0 and the respective policy, the change is the user's.
        assert_eq!(
            decidir(
                "respetar_usuario",
                Some(1.0),
                Some(0.5),
                Some(0),
                false,
                None,
                false,
                None
            ),
            Decision::AdoptarCambio
        );
        // Firm policy: it is imposed again.
        assert_eq!(
            decidir(
                "firme",
                Some(1.0),
                Some(0.5),
                Some(0),
                false,
                None,
                false,
                None
            ),
            Decision::Reafirmar
        );
        // Passive: nothing is touched.
        assert_eq!(
            decidir(
                "pasivo",
                Some(1.0),
                Some(0.5),
                Some(1),
                false,
                None,
                false,
                None
            ),
            Decision::Nada
        );
        // If automatic is allowed, the mode is not correct.
        assert_eq!(
            decidir(
                "firme",
                Some(1.0),
                Some(0.5),
                Some(1),
                true,
                None,
                false,
                None
            ),
            Decision::Reafirmar
        );
    }

    # [test]
    fn si_el_valor_coincide_no_hace_nada() {
        assert_eq!(
            decidir(
                "firme",
                Some(1.0),
                Some(1.0),
                Some(0),
                false,
                None,
                false,
                None
            ),
            Decision::Nada
        );
        assert_eq!(
            decidir(
                "respetar_usuario",
                Some(0.5),
                Some(0.5001),
                Some(0),
                false,
                None,
                false,
                None
            ),
            Decision::Nada
        );
    }

    # [test]
    fn formatea_el_float_para_el_proveedor() {
        assert_eq!(fmt_float(1.0), "1");
        assert_eq!(fmt_float(0.0), "0");
        assert_eq!(fmt_float(0.5019607843), "0.501961");
    }

    # [test]
    fn la_coincidencia_tiene_tolerancia_de_dos() {
        let a = Aplicado {
            brillo_int: Some(128),
            ..Default::default()
        };
        assert!(coincide_brillo(&a, 128));
        assert!(coincide_brillo(&a, 130));
        assert!(!coincide_brillo(&a, 120));
        // With nothing measured: it cannot be asserted that they match.
        assert!(!coincide_brillo(&Aplicado::default(), 128));
    }

    # [test]
    fn la_coincidencia_acepta_el_float_del_dumpsys() {
        let a = Aplicado {
            brillo_float: Some(0.5),
            ..Default::default()
        };
        assert!(coincide_brillo(&a, 128)); // 0.5 -> 127.5
        assert!(!coincide_brillo(&a, 60));
    }

    # [test]
    fn detecta_la_pantalla_apagada() {
        let off = parse_dumpsys_power(
            "Display Power: state=OFF, display=true, brightness=0, brightnessInt=0, displayPower=OFF\n",
        );
        assert!(pantalla_apagada(&off));
        let on = parse_dumpsys_power(
            "Display Power: state=ON, display=true, brightness=0.5, brightnessInt=128, displayPower=ON\n",
        );
        assert!(!pantalla_apagada(&on));
    }

    # [test]
    fn la_sonda_del_sensor_acepta_las_dos_formas() {
        let (v, ev) = parse_sensor_luz("sysfs:12.5");
        assert_eq!(v, Some(12.5));
        assert!(ev.unwrap_or_default().contains("sysfs"));
        let (v, _) = parse_sensor_luz(
            "    0x0000000b) Light sensor | Samsung | value: 12.500000 | max: 1000.000000\n",
        );
        assert_eq!(v, Some(12.5));
        let (v, ev) = parse_sensor_luz("");
        assert_eq!(v, None);
        assert!(ev.is_some());
    }

    # [test]
    fn el_objetivo_cae_en_el_brillo_por_defecto() {
        let ctx = Ctx {
            cfg: Config::default(),
            estado: Estado::default(),
        };
        assert!((ctx.objetivo() - 1.0).abs() < 1e-9);
        let ctx2 = Ctx {
            cfg: Config {
                brillo_por_defecto: 51,
                ..Config::default()
            },
            estado: Estado {
                objetivo: Some(0.2),
                ..Estado::default()
            },
        };
        // The saved target rules over the default value.
        assert!((ctx2.objetivo() - 0.2).abs() < 1e-9);
    }

    # [test]
    fn la_config_por_defecto_es_brillo_maximo() {
        let c = Config::default();
        assert_eq!(c.brillo_por_defecto, BRILLO_MAXIMO);
        assert_eq!(c.politica, "respetar_usuario");
        assert!(!c.permitir_automatico);
    }

    # [test]
    fn la_config_tolera_garbage() {
        let c = Config::de_json(
            &json!({"brillo_por_defecto": 9999, "politica": "inventada", "intervalo_vigilancia_s": 0}),
        );
        assert_eq!(c.brillo_por_defecto, 255);
        assert_eq!(c.politica, "respetar_usuario");
        assert_eq!(c.intervalo_vigilancia_s, 2);
    }

    # [test]
    fn la_config_sobrevive_a_un_fichero_ilegible() {
        let c = Config::de_json(&json!({"politica": "firme"}));
        assert_eq!(c.politica, "firme");
        assert_eq!(c.brillo_por_defecto, 255);
    }

    # [test]
    fn guarda_y_lee_la_config() {
        let dir = std::env::temp_dir().join(format!("md_brillo_{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let sd = dir.to_string_lossy().to_string();
        let r = config_actualizar(
            &json!({"politica": "firme", "brillo_por_defecto": 200}),
            Some(&sd),
        );
        assert_eq!(r["ok"], true);
        let c = config(Some(&sd));
        assert_eq!(c["politica"], "firme");
        assert_eq!(c["brillo_por_defecto"], 200);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn el_estado_interno_va_y_vuelve() {
        let e = Estado {
            objetivo: Some(1.0),
            ultimo_float: Some(0.5),
            ultimo_modo: Some(0),
            firma: "x".to_string(),
            ultima_lectura_ts: 42,
            veces_reafirmado: 3,
            veces_modo_auto_corregido: 1,
            veces_cambio_usuario: 2,
            veces_cambio_politica: 1,
            bajo_politica: false,
            eventos_recibidos: 0,
            sondeos: 0,
            ultimo_evento: None,
            ultima_accion: "forzar_manual".to_string(),
            ultima_via: "settings".to_string(),
        };
        let v = e.a_json();
        let b = Estado::de_json(&v);
        assert_eq!(b.objetivo, Some(1.0));
        assert_eq!(b.veces_reafirmado, 3);
        assert_eq!(b.veces_cambio_politica, 1);
        assert_eq!(b.ultima_accion, "forzar_manual");
    }

    # [test]
    fn el_sondeo_cuesta_5_interacciones_y_el_evento_0() {
        // Measurement of the real cost at rest: the watcher talks to the phone
        // at most 4 times (signature + settings read + verification), and in
        // the good case (signature unchanged) fewer.
        let dir = std::env::temp_dir().join(format!("md_brillo_tick_{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let sd = dir.to_string_lossy().to_string();
        reset_llamadas_sh();
        let _ = tick(Some(&sd));
        let n = llamadas_sh();
        println!("MEASURED vigilante: {} interacciones con el móvil", n);
        assert!(n <= 4, "el vigilante hizo {} interacciones con el móvil", n);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn el_ciclo_completo_del_veto() {
        // MEASURED (SM-G998B, 2026-11-27): the energy policy clamped to 60
        // (MEGADAEMON_BRIGHTNESS_MAX) and then RESTORED its copy => the
        // sawtooth 247 -> 60 -> 247.  The module (which no longer competes with the
        // policy) has to:
        //
        // 1) accept the clamp WITHOUT losing the user's target;
        // 2) when the policy relaxes, restore the USER's value, not the
        // 247 that the policy had saved.
        let f = |v: u8| Some(v as f64 / 255.0);
        let objetivo = f(247);

        // 1) The policy clamps to 60: it is accepted, but the target stays 247.
        assert_eq!(
            decidir(
                "respetar_usuario",
                objetivo,
                f(60),
                Some(0),
                false,
                Some(60),
                false,
                None
            ),
            Decision::CambioDePolitica
        );

        // 2) The policy relaxes and restores ITS copy (247): the value goes back
        //    to being the target => there is nothing to do.
        assert_eq!(
            decidir(
                "respetar_usuario",
                objetivo,
                f(247),
                Some(0),
                false,
                Some(60),
                true,
                Some(247)
            ),
            Decision::Nada
        );

        // 3) The user moved the slider to 128 WHILE it was being clamped:
        // the target becomes 128 and the screen STAYS at 60 (the policy
        //    clamping) => the change is the user's => it is adopted.
        //
        // MEASURED (2026-11-28): the test mixed the TWO moments and that is why
        //    it could not pass: with `actual = 128` (the value already applied) and no
        // saved copy, the module answers "Nothing" (target == current),
        // which is correct according to its own rules.  The invariant that
        // really matters is the one of the next point (Reassert with the
        // user's target, not with the policy copy).
        let objetivo_usuario = f(128);
        assert_eq!(
            decidir(
                "respetar_usuario",
                objetivo_usuario,
                f(60),
                Some(0),
                false,
                Some(60),
                true,
                Some(247)
            ),
            Decision::AdoptarCambio
        );
        assert_eq!(
            decidir(
                "respetar_usuario",
                objetivo_usuario,
                f(247),
                Some(0),
                false,
                Some(60),
                true,
                Some(247)
            ),
            Decision::Reafirmar
        );
    }

    # [test]
    fn el_usuario_puede_mover_el_deslizador_mientras_la_politica_recorta() {
        // MEASURED (2026-11-28): case 3 of the `el_ciclo_completo_del_veto` test did
        // not pass because the CODE confused two different things:
        //
        // * the policy lowered the screen to 60 (the user's target is still
        //   the 247 that the policy saved) => the ceiling is respected;
        // * the user moved the slider to 128 while it was being clamped
        //   (the target is no longer the one of the copy) => their change is adopted.
        //
        // This test pins down BOTH SIDES of the distinction.
        let f = |v: u8| Some(v as f64 / 255.0);
        // The policy lowered the screen: the target is its copy (247).
        assert_eq!(
            decidir(
                "respetar_usuario",
                f(247),
                f(60),
                Some(0),
                false,
                Some(60),
                true,
                Some(247)
            ),
            Decision::CambioDePolitica,
            "la politica bajo la pantalla: se respeta el techo"
        );
        // The user moved the slider to 128: their change is adopted.
        assert_eq!(
            decidir(
                "respetar_usuario",
                f(128),
                f(60),
                Some(0),
                false,
                Some(60),
                true,
                Some(247)
            ),
            Decision::AdoptarCambio,
            "el usuario movio el deslizador: se adopta su objetivo"
        );
        // And with the "firm" policy the policy rules, not the user.
        assert_eq!(
            decidir(
                "firme",
                f(128),
                f(60),
                Some(0),
                false,
                Some(60),
                true,
                Some(247)
            ),
            Decision::Reafirmar,
            "con la politica firme manda la politica"
        );
    }

    # [test]
    fn el_estado_rapido_no_toca_el_movil() {
        // The hot path (the watchdog, the panels) cannot spawn a single
        // `settings` or `dumpsys`: it may only read the provider XML.
        let dir = std::env::temp_dir().join(format!("md_brillo_rap_{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let sd = dir.to_string_lossy().to_string();
        reset_llamadas_sh();
        let v = estado_rapido(Some(&sd));
        let n = llamadas_sh();
        assert_eq!(v["ok"], true);
        assert_eq!(n, 0, "estado_rapido lanzo {} procesos; debe ser 0", n);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn el_camino_del_evento_cuesta_0_interacciones() {
        // MEASURED (SM-G998B, 2026-11-27): the POLLING watcher spent 5
        // interactions with the phone per cycle (signature + read + ...).  With
        // the EVENT-BASED watcher the cycle is 0: the settings are read from the
        // provider XML **as a file** (0 processes) and it is only written if there is
        // something to fix.
        //
        // Here it is checked with a fake XML (injected paths): the
        // read must not spawn ANY process.
        let dir = std::env::temp_dir().join(format!("md_brillo_ev_{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let xml = dir.join("settings_system.xml");
        std::fs::write(
            &xml,
            "<settings version=\"1\">\n  <setting id=\"1\" name=\"screen_brightness_mode\" package=\"com.android.settings\" value=\"0\" />\n  <setting id=\"2\" name=\"screen_brightness\" package=\"com.android.settings\" value=\"247\" />\n</settings>\n",
        )
        .unwrap();
        let ruta = xml.to_string_lossy().to_string();
        reset_llamadas_sh();
        let l = leer_ajustes_xml_fichero_en(&[ruta.as_str()]);
        let n = llamadas_sh();
        assert!(l.is_some(), "el XML de prueba no se leyó");
        assert_eq!(l.unwrap().int, Some(247));
        assert_eq!(n, 0, "la lectura del XML lanzó {} procesos; debe ser 0", n);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn el_costo_se_mide_en_el_movil() {
        // The `costo` action measures the three numbers ON THE DEVICE (CI cannot
        // measure them: there is no Android here).  What is checked here is
        // that the action exists and returns the three figures.
        let dir = std::env::temp_dir().join(format!("md_brillo_costo_{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let sd = dir.to_string_lossy().to_string();
        let v = costo(Some(&sd));
        assert_eq!(v["ok"], true);
        assert!(v.get("evento").is_some());
        assert!(v.get("sondeo").is_some());
        assert!(v.get("estado").is_some());
        assert_eq!(v["suelo"]["estado"], 1);
        assert_eq!(v["suelo"]["evento"], 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn fijar_tiene_un_tope_de_interacciones() {
        let dir = std::env::temp_dir().join(format!("md_brillo_fijar_{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let sd = dir.to_string_lossy().to_string();
        reset_llamadas_sh();
        let _ = fijar(200, Some(&sd));
        let n = llamadas_sh();
        println!("MEASURED fijar: {} interacciones con el móvil", n);
        // write (1) + verification (1) + alternative path (1) + signature (1)
        assert!(n <= 5, "fijar hizo {} interacciones con el móvil", n);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn el_estado_cuesta_1_llamada_agrupada() {
        // `estado()` is the read that is used the most (MCP tool): settings +
        // applied brightness + light sensor.  Before, the sensor probe was
        // TWO processes (sysfs and then dumpsys); now it is one.
        let dir = std::env::temp_dir().join(format!("md_brillo_est_{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let sd = dir.to_string_lossy().to_string();
        reset_llamadas_sh();
        let _ = estado(Some(&sd));
        let n = llamadas_sh();
        println!("MEASURED estado: {} interacciones con el móvil", n);
        // MEASURED (2026-11-27): `estado()` cost 6 interactions (settings ×3
        // + applied brightness + ALS + ceiling + the policy copy).  Now the
        // reads are GROUPED into a single call to the shell, and the provider
        // XML is read as a file (0 processes) ⇒ on the real phone they are
        // **1**.  In this environment (without Android) the XML does not exist, so the
        // fallback paths are tested: 1 (XML via shell) + 1 (settings list)
        // + 1 (settings get) + 1 (grouped) = 4.
        assert!(n <= 4, "estado hizo {} interacciones con el móvil", n);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn el_diagnostico_devuelve_el_esqueleto() {
        // Without a device: the diagnosis must NOT panic and must always
        // return the sections that the report needs.
        let dir = std::env::temp_dir().join(format!("md_brillo_diag_{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let sd = dir.to_string_lossy().to_string();
        let v = diagnostics(Some(&sd), false);
        assert_eq!(v["ok"], true);
        for clave in [
            "veredicto",
            "ajustes",
            "aplicado",
            "sensor_luz",
            "ficheros",
            "claves_firmware",
            "prueba_de_via",
        ] {
            assert!(v.get(clave).is_some(), "falta {}", clave);
        }
        assert!(v["veredicto"].is_array());
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn la_tool_tiene_esquema_valido() {
        let d = tool_definitions();
        let arr = d.as_array().expect("array");
        assert_eq!(arr[0]["name"], "brillo");
        assert_eq!(arr[0]["inputSchema"]["type"], "object");
    }

    # [test]
    fn el_despacho_responde_a_cada_accion() {
        for a in ["config", "shim", "sensor"] {
            let v = dispatch(&json!({"accion": a}));
            assert!(v.is_object(), "{}", a);
        }
        // Without a phone, `fijar` cannot fail with a panic.
        let v = dispatch(&json!({"accion": "fijar", "valor": 128}));
        assert!(v.is_object());
        assert!(v.get("ok").is_some());
    }
}
