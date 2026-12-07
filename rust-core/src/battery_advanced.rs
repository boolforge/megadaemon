//! MegaDaemon v13.4 — ADVANCED energy manager (`battery_advanced`).
//!
// ! This module goes **one step further** than Xtreme Battery Saver (XBS) and than
// ! the rest of the "root + battery saving" stack that this device uses:
//! * it reads the **real** state of the cell (`/sys/class/power_supply/battery`),
//! * it computes the **real degradation** of the cell (`charge_full` vs
//!   `charge_full_design`) and estimates the **cycles that are left**,
// ! * it decides a **per-event policy** (charging / discharging / temperature)
// !   instead of only reacting to "when the charger is plugged in",
//! * it **audits** the real rest of the system by parsing `dumpsys power` and
//!   `dumpsys alarm` (wakelocks, alarms, Doze state),
// ! * and everything it proposes is a **pure plan** that can be reviewed, simulated
// !   and applied in a **reversible** way; the destructive actions require
//!   `confirm = true`.
//!
// ! Reference device: Galaxy S21 Ultra SM-G998B (Exynos 2100,
//! Android 14, Magisk Kitsune, root `su -mm -c`).
//!
//! ---------------------------------------------------------------------------
//! ---------------------------------------------------------------------------
// ! HONEST COMPARISON WITH THE EXISTING ECOSYSTEM (2026)
//!---------------------------------------------------------------------------
//! **Xtreme Battery Saver (XBS)** — <https://github.com/Magisk-Modules-Alt-Repo/Xtreme-Battery-Saver>
// ! * What it does: it applies its rules **per charging event**.  The real log of this
//!   device (`XtremeBS.log`) only contains two lines:
//!   `Performing actions for charging event` and `Actions for charging completed`;
// !   that is to say, **it acts when plugging/unplugging, not continuously**.
// ! * What it does NOT do (verified with that log): it does not measure the degradation of the
// !   cell, it does not know the thermal state, it does not decide based on the
// !   Doze / wakelocks / alarms state, and it leaves no audit of why it did what it did.
// ! * Details of its internals beyond that: **not verified**.
//!
//! **PowerBoost** — <https://github.com/Yusuf6411/PowerBoost>
// ! * What it does (according to its README): adaptive profiles (battery / balanced /
// !   performance / gaming), governor and frequency tuning, screen refresh
//!   rate, sensors, connectivity at rest, temperature monitoring
// !   and "charging optimization where the hardware allows it".
// ! * What it does NOT do: it does not handle Doze / GMS Doze, it does not measure the
// !   degradation of the cell nor estimate cycles, and it does not audit wakelocks/alarms.
// ! * Details of its exact implementation (which switches it touches, how it decides the
// !   moment to act): **not verified**.
//!
//! **Universal GMS Doze** — <https://github.com/Magisk-Modules-Alt-Repo/GMSDoze>
// ! * What it does: it **patches the Google Play Services application** (and its
// !   processes) so that Play Services *can* enter Doze (that is, it stops being
// !   exempt).  Real effect: fewer GMS wakelocks and alarms.
// ! * What it does NOT do: it does not touch the charging, nor the health of the cell, nor the
// !   thermal state, nor the rest of the apps; and patching the APK requires restarting GMS.
// ! * In this module the equivalent is done **without touching the APK**: GMS is removed
//!   from the Doze whitelist (`dumpsys deviceidle whitelist -<pkg>`) and the `rare` bucket is
//!   set on it (`am set-standby-bucket`), which is reversible with
// !   two commands.
//!
//! **ACC / Advanced Charging Controller** — <https://github.com/vr-25/acc>
//! * What it does: daemon (`accd`) that writes to `/sys/class/power_supply` to
// !   limit the charging **current, voltage and temperature**, with thresholds
//!   `pause_capacity`/`resume_capacity` (75/70 by default) and "idle mode"
// !   (the phone draws from the charger without charging the cell).
// ! * What it does NOT do: it does not handle Doze, nor GMS, nor the health of the cell, nor the
// !   CPU thermal state, nor audit anything.
// ! * In this module ACC is **reused** if it is installed and, if not, the
//!   kernel attribute `charge_control` is tried; if the device does not
// !   expose any writable switch (frequent on Samsung), it is clearly
// !   reported instead of pretending that the charging has been limited.
//!
//! **Naptime** — app/module widely cited on XDA.
// ! * What it does (public description): force the device to enter Doze
// !   before and with the screen on, and tune the "light doze".
// ! * What it does NOT do: it does not handle charging nor cell health.
// ! * Exact details of its implementation: **not verified**.
//!
// ! **Scourge** — Magisk "cleanup" module of the root ecosystem.
// ! * Its public documentation is scarce; exact behavior and scope:
// !   **not verified**.  No concrete capability is attributed to it here.
//!
//! **Don't Kill My App** — <https://dontkillmyapp.com>
// ! * **It is not an optimizer**: it is a site/documentation that explains, OEM by
// !   OEM and version by version, how to avoid the system killing apps in the
// !   background (for example Samsung's "Put apps to sleep" or Xiaomi's
// !   autostart).  It does not modify the device by itself.
//!
// ! **What this module contributes that the previous ones do not**
//!
// ! 1. **Per-event and per-real-state policy**: the decision is taken with the
// !    real reading of the cell (charge, current, temperature, health) instead of
// !    to "when plugged in, apply the list".
//! 2. **Cell degradation**: `health_pct()` measures the real wear
//!    (`charge_full / charge_full_design`) and `estimate_cycles_left()` estimates
// !    the remaining cycles; if the cell is worn, the charge limit is
// !    applied **even if the profile does not ask for it**.
// ! 3. **Thermal**: the policy gets harder with the temperature (the heat does
// !    not show up in the XBS log, which only talks about charging events).
//! 4. **Doze/wakelocks/alarms audit**: `audit_doze()` parses the real text of
//!    `dumpsys power`/`dumpsys alarm`, so that one can see *what*
// !    breaks the rest instead of killing processes blindly.
//! 5. **Reversibility and safety**: the plan is pure and reviewable; `apply()`
//!    simulates; the destructive actions require `confirm = true`.
// ! 6. **No third-party APK patching and no kernel recompilation**.
//!
//! ---------------------------------------------------------------------------
//! Note about "running in the kernel": see `crate::magisk_module`, which explains
// ! honestly why a userspace daemon cannot run *inside*
// ! the kernel and what real alternatives exist.
//! ---------------------------------------------------------------------------

use crate::android::sh_quote;
use serde_json::json;
use std::path::Path;

// / LEGACY state directory of the daemon on the phone (VOLATILE).
pub const STATE_DIR_LEGADO: &str = "/data/local/tmp/megadaemon/state";

// / State directory of the daemon (canonical state dir).
///
/// MEASURED (2026-11-23): it was `/data/local/tmp/megadaemon/state`, which on
// / Android is wiped on reboot ⇒ the energy policy (and everything the
// /daemon stores there) was lost.  Now it is the canonical state dir
/// (`MEGADAEMON_STATE_DIR`, and on the phone `/data/adb/megadaemon/state`).
pub fn state_dir() -> String {
    crate::state_dir::state_dir()
}

// / Battery temperature (°C) from which the policy gets harder.
pub const THERMAL_WARN_C: f32 = 42.0;

// / Critical battery temperature (°C): strong warning to unplug the charger.
pub const THERMAL_CRIT_C: f32 = 45.0;

// / Below this health percentage the cell is considered degraded.
pub const HEALTH_DEGRADED_PCT: f32 = 90.0;

/// "End of life" threshold of a Li-ion cell (80 % of the original capacity).
pub const EOL_HEALTH_PCT: f32 = 80.0;

/// Nominal cycles of a Li-ion cell down to 80 % of capacity.
/// 500 is an **industry conservative value** (phone cells usually
/// declare 500-1000 cycles at 80 %); it is **not** a measurement of this cell.
pub const NOMINAL_CYCLE_LIFE: f64 = 500.0;

// / Google Play Services package (the usual target of "GMS Doze").
pub const GMS_PACKAGE: &str = "com.google.android.gms";

// ---------------------------------------------------------------------------
// THE THRESHOLDS AS KNOBS (every one of them can be tuned)
// ---------------------------------------------------------------------------

// / Battery temperature (C) from which the policy gets harder.
fn thermal_warn_c() -> f32 {
    crate::effective_config::f64_de("energia.bateria_termica_aviso_c", 42.0) as f32
}

// / Critical battery temperature (C): strong warning to unplug the charger.
fn thermal_crit_c() -> f32 {
    crate::effective_config::f64_de("energia.bateria_termica_critica_adv_c", 45.0) as f32
}

// / Below this health percentage the cell is considered degraded.
fn salud_degradada_pct() -> f32 {
    crate::effective_config::f64_de("energia.salud_degradada_pct", 90.0) as f32
}

/// "End of life" threshold of a Li-ion cell (80 % of the original capacity).
fn salud_fin_vida_pct() -> f32 {
    crate::effective_config::f64_de("energia.salud_fin_vida_pct", 80.0) as f32
}

/// Nominal cycles of a Li-ion cell down to 80 % of capacity.
fn ciclos_nominales() -> f64 {
    crate::effective_config::f64_de("energia.ciclos_nominales", 500.0)
}

// / How many entries the wakelock/alarm audit keeps.
fn auditoria_max() -> usize {
    crate::effective_config::u64_de("energia.auditoria_max", 64) as usize
}

// / The packages that eat the RAM of the phone in the background.
fn paquetes_pesados() -> Vec<String> {
    crate::effective_config::vector_de("energia.paquetes_pesados").unwrap_or_else(|| {
        HEAVY_PACKAGES
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<String>>()
    })
}

// / The packages that must NEVER be touched (ours).
fn paquetes_protegidos() -> Vec<String> {
    crate::effective_config::vector_de("energia.paquetes_protegidos").unwrap_or_else(|| {
        PROTECTED_PACKAGES
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<String>>()
    })
}

// ---------------------------------------------------------------------------
// Battery state
// ---------------------------------------------------------------------------

// / Normalized reading of the battery state of the device.
///
// / The units are the ones sysfs publishes (typically µAh for
/// `charge_full`/`charge_full_design` and µV/µA for `voltage_now`/`current_now`);
// / the ratios computed from them are independent of the
// / unit, hence they are stored as they are.
#[derive(Debug, Clone, PartialEq)]
pub struct BatterySnapshot {
    /// Charge percentage (0-100) according to `capacity`.
    pub capacity_pct: i32,
    /// State: `Charging`, `Discharging`, `Full`, `Not charging`...
    pub status: String,
    /// Health declared by the firmware: `Good`, `Overheat`, `Cold`...
    pub health: String,
    /// Cell temperature in °C.
    pub temp_c: f32,
    /// Cell voltage in millivolts.
    pub voltage_mv: i32,
    // / Current in milliamperes (negative if the cell is discharging).
    pub current_ma: i32,
    /// Current charge capacity (µAh according to sysfs).
    pub charge_full: i64,
    /// Factory design capacity (µAh according to sysfs).
    pub charge_full_design: i64,
    // / Accumulated cycles, if the kernel exposes them.
    pub cycle_count: Option<i32>,
    /// Cell technology (`Li-ion`, ...).
    pub technology: String,
    // / true if the device is charging.
    pub charging: bool,
    // / Path the state was read from (for the audit).
    pub source: String,
}

fn read_attr(dir: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(name))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_i64(dir: &Path, name: &str) -> Option<i64> {
    read_attr(dir, name).and_then(|s| s.parse::<i64>().ok())
}

// / Normalizes the sysfs temperature (Android publishes tenths of a degree).
fn normalize_temp(raw: i64) -> f32 {
    let v = raw.abs();
    if v > 1000 {
        // Some kernels publish milli-degrees.
        raw as f32 / 1000.0
    } else {
        raw as f32 / 10.0
    }
}

// / Normalizes the sysfs voltage (Android publishes microvolts).
fn normalize_voltage_mv(raw: i64) -> i32 {
    if raw.abs() > 100_000 {
        (raw / 1000) as i32
    } else {
        raw as i32
    }
}

// / Normalizes the sysfs current (Android publishes microamps, with sign).
fn normalize_current_ma(raw: i64) -> i32 {
    if raw.abs() > 100_000 {
        (raw / 1000) as i32
    } else {
        raw as i32
    }
}

// / Resolves the real battery directory from a parameterizable root.
///
/// It accepts both `/sys/class/power_supply` and `/sys/class/power_supply/battery`
// / (and, of course, a synthetic test tree).
fn resolve_battery_dir(root: &str) -> Result<std::path::PathBuf, String> {
    let p = Path::new(root);
    if !p.exists() {
        return Err(format!("no existe la ruta de batería: {}", root));
    }
    if p.join("capacity").exists() || p.join("status").exists() {
        return Ok(p.to_path_buf());
    }
    let sub = p.join("battery");
    if sub.join("capacity").exists() || sub.join("status").exists() {
        return Ok(sub);
    }
    Err(format!(
        "{} no parece un directorio de batería (faltan capacity/status)",
        root
    ))
}

// / Reads the real battery state from a parameterizable root.
///
/// `root` can be `/sys/class/power_supply`, `/sys/class/power_supply/battery`
// / or a synthetic tree with the same files (tests).
pub fn read_battery(root: &str) -> Result<BatterySnapshot, String> {
    let dir = resolve_battery_dir(root)?;

    let capacity_pct = read_i64(&dir, "capacity")
        .map(|v| v.clamp(0, 100) as i32)
        .unwrap_or(0);
    let status = read_attr(&dir, "status").unwrap_or_else(|| "Unknown".to_string());
    let health = read_attr(&dir, "health").unwrap_or_else(|| "Unknown".to_string());
    let temp_c = read_i64(&dir, "temp").map(normalize_temp).unwrap_or(0.0);
    let voltage_mv = read_i64(&dir, "voltage_now")
        .map(normalize_voltage_mv)
        .unwrap_or(0);
    let current_ma = read_i64(&dir, "current_now")
        .map(normalize_current_ma)
        .unwrap_or(0);
    let charge_full = read_i64(&dir, "charge_full").unwrap_or(0);
    let charge_full_design = read_i64(&dir, "charge_full_design").unwrap_or(0);
    let cycle_count = read_i64(&dir, "cycle_count").map(|v| v as i32);
    let technology = read_attr(&dir, "technology").unwrap_or_else(|| "unknown".to_string());

    let charging = match status.as_str() {
        "Charging" | "Full" => true,
        "Discharging" | "Not charging" => false,
        _ => current_ma > 0,
    };

    Ok(BatterySnapshot {
        capacity_pct,
        status,
        health,
        temp_c,
        voltage_mv,
        current_ma,
        charge_full,
        charge_full_design,
        cycle_count,
        technology,
        charging,
        source: dir.to_string_lossy().to_string(),
    })
}

/// Real health of the cell in percentage: `charge_full / charge_full_design * 100`.
///
/// It is the objective wear measurement: below 100 % the cell has lost
// / part of its original capacity.  It returns 0.0 if the firmware does not expose
/// `charge_full_design` (then nothing can be asserted).
pub fn health_pct(s: &BatterySnapshot) -> f32 {
    if s.charge_full_design <= 0 {
        return 0.0;
    }
    ((s.charge_full as f64 / s.charge_full_design as f64) * 100.0) as f32
}

// / The cycles that are left to the cell (estimate).
///
// / Two models are combined and the **most conservative** one is returned:
///
/// * **Model A (nominal)**: linear degradation from 100 % to 80 % in
///   [`NOMINAL_CYCLE_LIFE`] cycles.
/// * **Model B (observed)**: if the kernel exposes `cycle_count`, the
// / *real* per-cycle degradation measured on this device is extrapolated.
///
/// It returns `None` if there is not enough data (without `charge_full_design` or without
// / measurable degradation: then nothing can be asserted and nothing is invented).
pub fn estimate_cycles_left(s: &BatterySnapshot) -> Option<f64> {
    if s.charge_full_design <= 0 || s.charge_full <= 0 {
        return None;
    }
    let health = health_pct(s) as f64;
    if health >= 99.5 {
        // Without measurable degradation: there is nothing to estimate.
        return None;
    }
    if health <= salud_fin_vida_pct() as f64 {
        return Some(0.0);
    }

    // Model A: linear degradation 100 % -> 80 % in NOMINAL_CYCLE_LIFE cycles.
    let per_cycle_nominal = (100.0 - salud_fin_vida_pct() as f64) / ciclos_nominales();
    let mut remaining = (health - salud_fin_vida_pct() as f64) / per_cycle_nominal;

    // Model B: projection from the really accumulated cycles.
    if let Some(cc) = s.cycle_count {
        if cc > 0 {
            let per_cycle_observed = (100.0 - health) / cc as f64;
            if per_cycle_observed > 0.0 {
                let projected = (health - salud_fin_vida_pct() as f64) / per_cycle_observed;
                remaining = remaining.min(projected);
            }
        }
    }
    Some(remaining.max(0.0))
}

// / Highest temperature of the SoC thermal zones (°C).
///
/// It reads `/sys/class/thermal/thermal_zone*/temp` (milli-degrees on Android) from
/// a parameterizable root (`/sys/class/thermal` by default).  It returns
/// `None` if there is no readable zone.
///
/// Note: `plan()` is pure and only receives the [`BatterySnapshot`], so the
// / thermal escalation it applies uses the battery temperature **.  This
// / function serves the caller to report the SoC state (and to choose a
// / profile before planning).
pub fn read_hottest_thermal_c(root: &str) -> Option<f32> {
    let entries = std::fs::read_dir(Path::new(root)).ok()?;
    let mut hottest: Option<f32> = None;
    for e in entries.flatten() {
        let p = e.path();
        let raw = match read_i64(&p, "temp") {
            Some(v) => v,
            None => continue,
        };
        let c = if raw.abs() > 1000 {
            raw as f32 / 1000.0
        } else {
            raw as f32 / 10.0
        };
        if c > 0.0 && c < 120.0 {
            hottest = Some(hottest.map_or(c, |h: f32| if c > h { c } else { h }));
        }
    }
    hottest
}

// ---------------------------------------------------------------------------
// Energy profiles
// ---------------------------------------------------------------------------

// / Applicable energy policy: what is restricted and up to where.
#[derive(Debug, Clone, PartialEq)]
pub struct PowerProfile {
    /// Name of the profile (`balanced`, `endurance`, ...).
    pub name: String,
    // / Force/allow the system Doze.
    pub doze_enabled: bool,
    // / Force Google Play Services into Doze (Universal GMS Doze style).
    pub gms_doze: bool,
    /// Bucket de App Standby objetivo (`active`, `working_set`, `frequent`,
    /// `rare`, `restricted`).
    pub app_standby_bucket: String,
    // / Restrict the background execution of the managed apps.
    pub restrict_bg: bool,
    // / Maximum time (s) that the daemon holds a partial wakelock.
    pub wakelock_timeout_s: u32,
    /// Charge limit in % (it only has effect while charging).
    pub charge_limit_pct: Option<u8>,
    // / Make the policy harder when the temperature is high.
    pub enforce_on_thermal: bool,
    // / Readable notes for the UI and the audit.
    pub notes: String,
}

// / Catalog of real profiles.
///
/// `endurance` is **the most restrictive**: Doze + GMS Doze + `rare` bucket +
/// background restriction + short wakelock + charge limit at 80 %.
pub fn profiles() -> Vec<PowerProfile> {
    vec![
        PowerProfile {
            name: "balanced".to_string(),
            doze_enabled: true,
            gms_doze: false,
            app_standby_bucket: "working_set".to_string(),
            restrict_bg: false,
            wakelock_timeout_s: 300,
            charge_limit_pct: None,
            enforce_on_thermal: true,
            notes: "Equilibrio: Doze activo, sin tocar GMS ni la carga.".to_string(),
        },
        PowerProfile {
            name: "endurance".to_string(),
            doze_enabled: true,
            gms_doze: true,
            app_standby_bucket: "rare".to_string(),
            restrict_bg: true,
            wakelock_timeout_s: 60,
            charge_limit_pct: Some(80),
            enforce_on_thermal: true,
            notes: "Máxima autonomía: el más restrictivo de todos los perfiles.".to_string(),
        },
        PowerProfile {
            name: "performance".to_string(),
            doze_enabled: false,
            gms_doze: false,
            app_standby_bucket: "active".to_string(),
            restrict_bg: false,
            wakelock_timeout_s: 1800,
            charge_limit_pct: None,
            enforce_on_thermal: true,
            notes: "Rendimiento: Doze desactivado, wakelocks largos.".to_string(),
        },
        PowerProfile {
            name: "travel".to_string(),
            doze_enabled: true,
            gms_doze: false,
            app_standby_bucket: "working_set".to_string(),
            restrict_bg: false,
            wakelock_timeout_s: 600,
            charge_limit_pct: Some(90),
            enforce_on_thermal: true,
            notes: "Viaje: aguanta la navegación, tope de carga al 90 %.".to_string(),
        },
        PowerProfile {
            name: "gms_doze".to_string(),
            doze_enabled: true,
            gms_doze: true,
            app_standby_bucket: "working_set".to_string(),
            restrict_bg: false,
            wakelock_timeout_s: 300,
            charge_limit_pct: None,
            enforce_on_thermal: false,
            notes: "Doze para Google Play Services sin tocar la carga (equivalente \
                    userland a Universal GMS Doze, sin parchear la APK)."
                .to_string(),
        },
        PowerProfile {
            name: "charge_80".to_string(),
            doze_enabled: true,
            gms_doze: false,
            app_standby_bucket: "working_set".to_string(),
            restrict_bg: false,
            wakelock_timeout_s: 600,
            charge_limit_pct: Some(80),
            enforce_on_thermal: true,
            notes: "Carga limitada al 80 % mientras esté enchufado.".to_string(),
        },
    ]
}

/// Devuelve un perfil por su nombre (`None` si no existe).
pub fn profile(name: &str) -> Option<PowerProfile> {
    profiles().into_iter().find(|p| p.name == name)
}

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------

// / Action proposed by the planner.
///
// / All the actions are **reversible** except the ones marked as such, and the
/// destructive ones require `confirm = true` to run.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Sets a system property (`resetprop <key> <value>`).
    SetProp {
        // /Key of the property.
        key: String,
        // / Value to set.
        value: String,
    },
    // /Execute a shell command.
    Shell {
        // /Command (sh).
        cmd: String,
        // / true if the command has a known way back.
        reversible: bool,
    },
    /// Writes a file.
    File {
        // / Absolute path.
        path: String,
        // / Content.
        content: String,
    },
    // / Warning for the user/audit (it touches nothing).
    Notice {
        // / Text of the warning.
        text: String,
    },
}

impl Action {
    // / An action is **destructive** if it cannot be undone with a known
    // / command or if it writes outside the state directory of the daemon.
    pub fn is_destructive(&self) -> bool {
        match self {
            Action::Shell { reversible, .. } => !reversible,
            Action::File { path, .. } => !path.starts_with(state_dir().as_str()),
            Action::SetProp { .. } => false,
            Action::Notice { .. } => false,
        }
    }

    // / Short description for logs and audits.
    pub fn describe(&self) -> String {
        match self {
            Action::SetProp { key, value } => format!("setprop {}={}", key, value),
            Action::Shell { cmd, reversible } => {
                format!(
                    "shell {}{}",
                    cmd,
                    if *reversible {
                        " [rev]"
                    } else {
                        " [DESTRUCTIVA]"
                    }
                )
            }
            Action::File { path, .. } => format!("file {}", path),
            Action::Notice { text } => format!("notice: {}", text),
        }
    }
}

/// Result of applying an action.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionResult {
    // / The executed (or simulated) action.
    pub action: Action,
    // / true if it was applied correctly.
    pub ok: bool,
    // / Output of the command or reason of the failure.
    pub output: String,
}

// ---------------------------------------------------------------------------
// Ejecutores
// ---------------------------------------------------------------------------

// / Action executor: allows you to simulate or actually execute.
pub trait Executor {
    // /Executes a shell command and returns its output.
    fn run(&mut self, cmd: &str) -> Result<String, String>;

    // / true if the executor **must not** touch the system (simulation).
    fn is_dry_run(&self) -> bool {
        false
    }
}

/// Real executor: it runs `sh -c` on the system.
///
/// **It must only be used with `confirm = true`**: the daemon runs as root
// / on the phone (Magisk), so the commands run with full
/// permissions.  On a PC without root, prepend `su -mm -c` to the command.
pub struct ShellExecutor;

impl Executor for ShellExecutor {
    fn run(&mut self, cmd: &str) -> Result<String, String> {
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(cmd)
            .output()
            .map_err(|e| format!("no se pudo ejecutar sh: {}", e))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                format!("exit status {}", out.status)
            } else {
                err
            });
        }
        let mut s = String::from_utf8_lossy(&out.stdout).to_string();
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if !err.is_empty() {
            s.push('\n');
            s.push_str(&err);
        }
        Ok(s.trim().to_string())
    }
}

// / Simulation executor: it **runs nothing**, it only describes what would be done.
pub struct DryRunExecutor;

impl Executor for DryRunExecutor {
    fn run(&mut self, cmd: &str) -> Result<String, String> {
        Ok(format!("[dry-run] {}", cmd))
    }

    fn is_dry_run(&self) -> bool {
        true
    }
}

// / Test executor: it records the calls and can fail on purpose.
pub struct FakeExecutor {
    // / Commands received, in order.
    pub calls: Vec<String>,
    // / If it contains this text, the command fails.
    pub fail_on: Option<String>,
}

impl FakeExecutor {
    // / Executor that never fails.
    pub fn new() -> Self {
        FakeExecutor {
            calls: Vec::new(),
            fail_on: None,
        }
    }

    /// Executor that fails when the command contains `pattern`.
    pub fn failing(pattern: &str) -> Self {
        FakeExecutor {
            calls: Vec::new(),
            fail_on: Some(pattern.to_string()),
        }
    }
}

impl Default for FakeExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl Executor for FakeExecutor {
    fn run(&mut self, cmd: &str) -> Result<String, String> {
        self.calls.push(cmd.to_string());
        if let Some(p) = &self.fail_on {
            if cmd.contains(p.as_str()) {
                return Err(format!("fallo simulado (patrón: {})", p));
            }
        }
        Ok(format!("ok: {}", cmd))
    }
}

// ---------------------------------------------------------------------------
// Planificador
// ---------------------------------------------------------------------------

// / Policy resolved after applying the profile, the real state and the
/// degradation/thermal rules.
#[derive(Debug, Clone)]
struct Resolved {
    doze_enabled: bool,
    gms_doze: bool,
    bucket: String,
    restrict_bg: bool,
    wakelock_timeout_s: u32,
    charge_limit_pct: Option<u8>,
    thermal_escalated: bool,
    reasons: Vec<String>,
}

// / Resolves the effective profile: profile + temperature + health of the cell.
fn resolve(profile: &PowerProfile, snap: &BatterySnapshot) -> Resolved {
    let mut r = Resolved {
        doze_enabled: profile.doze_enabled,
        gms_doze: profile.gms_doze,
        bucket: profile.app_standby_bucket.clone(),
        restrict_bg: profile.restrict_bg,
        wakelock_timeout_s: profile.wakelock_timeout_s,
        charge_limit_pct: profile.charge_limit_pct,
        thermal_escalated: false,
        reasons: Vec::new(),
    };

    // 1) Thermal: the heat does not show up in the XBS log (only charging events).
    if profile.enforce_on_thermal && snap.temp_c >= thermal_warn_c() {
        r.thermal_escalated = true;
        r.doze_enabled = true;
        r.restrict_bg = true;
        r.wakelock_timeout_s = r.wakelock_timeout_s.min(60);
        if r.bucket == "active" {
            r.bucket = "working_set".to_string();
        }
        r.reasons.push(format!(
            "térmica: {:.1} °C >= {:.0} °C -> política restrictiva (Doze + \
             segundo plano restringido + wakelock <= 60 s)",
            snap.temp_c,
            thermal_warn_c()
        ));
        if snap.temp_c >= thermal_crit_c() {
            r.reasons.push(format!(
                "temperatura crítica ({:.1} °C >= {:.0} °C): desconecta el cargador \
                 si puedes; el límite de carga se mantiene",
                snap.temp_c,
                thermal_crit_c()
            ));
        }
    }

    // 2) Cell degradation: if it is worn, the charging is limited even if the
    // profile does not ask for it.
    let health = health_pct(snap);
    if health > 0.0 && health < salud_degradada_pct() {
        if r.charge_limit_pct.is_none() {
            r.charge_limit_pct = Some(80);
        }
        r.reasons.push(format!(
            "celda degradada: {:.1} % de salud ({}/{} µAh) -> límite de carga al 80 %",
            health, snap.charge_full, snap.charge_full_design
        ));
    }

    r
}

/// Charge limit command.
///
// / It prioritizes ACC (the de facto standard) and, if it is not there, it tries the
/// kernel attribute `charge_control`.  If the device does not expose any writable
// / switch, the command does nothing: the absence is reported apart (it does not
// / pretend that the charging is limited).
fn charge_limit_cmd(limit: u8) -> String {
    let resume = limit.saturating_sub(5).max(40);
    format!(
        "if command -v acc >/dev/null 2>&1; then acc {limit} {resume}; \
         else for f in /sys/class/power_supply/*/charge_control; do \
         [ -w \"$f\" ] && echo {limit} > \"$f\" 2>/dev/null; done; fi",
        limit = limit,
        resume = resume
    )
}

/// Returns the JSON of the effective policy (without a timestamp: `plan` is pure).
fn policy_json(
    r: &Resolved,
    profile: &PowerProfile,
    snap: &BatterySnapshot,
    charging: bool,
) -> String {
    let v = json!({
        "profile": profile.name,
        "resolved": {
            "doze_enabled": r.doze_enabled,
            "gms_doze": r.gms_doze,
            "app_standby_bucket": r.bucket,
            "restrict_bg": r.restrict_bg,
            "wakelock_timeout_s": r.wakelock_timeout_s,
            "charge_limit_pct": r.charge_limit_pct,
            "thermal_escalated": r.thermal_escalated,
        },
        "battery": {
            "capacity_pct": snap.capacity_pct,
            "status": snap.status,
            "health": snap.health,
            "temp_c": snap.temp_c,
            "voltage_mv": snap.voltage_mv,
            "current_ma": snap.current_ma,
            "health_pct": health_pct(snap),
            "cycles_left_estimate": estimate_cycles_left(snap),
            "technology": snap.technology,
        },
        "charging": charging,
        "reasons": r.reasons,
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

// / Builds the **plan** of actions for a profile and a real state.
///
// / It is a **pure** function: it does not read the disk, it runs nothing and it does not depend on
// / the clock; the same profile with the same battery snapshot always produces the
// / same plan (easy to test and to audit).
///
/// Rules applied:
// /* Doze enabled/disabled according to the profile;
/// * GMS Doze: GMS is removed from the Doze whitelist and the `rare` bucket is
// / set on it (the userland equivalent of Universal GMS Doze, without patching the APK);
// /* App Standby bucket for the managed apps;
/// * background restriction (`cmd appops ... RUN_ANY_IN_BACKGROUND`);
// /* **charge limit only while charging**;
// /* hardening by temperature and by cell degradation.
pub fn plan(profile: &PowerProfile, snap: &BatterySnapshot, charging: bool) -> Vec<Action> {
    let r = resolve(profile, snap);
    let mut out: Vec<Action> = Vec::new();

    // 1) System Doze.
    out.push(Action::Shell {
        cmd: if r.doze_enabled {
            "dumpsys deviceidle enable".to_string()
        } else {
            "dumpsys deviceidle disable".to_string()
        },
        reversible: true,
    });

    // 2) GMS Doze (reversible: whitelist + and bucket active).
    if r.gms_doze {
        out.push(Action::Shell {
            cmd: format!("dumpsys deviceidle whitelist -{}", GMS_PACKAGE),
            reversible: true,
        });
        out.push(Action::Shell {
            cmd: format!("am set-standby-bucket {} rare", GMS_PACKAGE),
            reversible: true,
        });
    }

    // 3) App Standby bucket for the apps the daemon manages.
    if r.bucket != "active" {
        out.push(Action::Shell {
            cmd: format!(
                "for p in $(cat {}/standby_targets.txt 2>/dev/null); do \
                 am set-standby-bucket \"$p\" {} 2>/dev/null; done",
                state_dir(),
                r.bucket
            ),
            reversible: true,
        });
    }

    // 4) Background restriction of the managed apps.
    if r.restrict_bg {
        out.push(Action::Shell {
            cmd: format!(
                "for p in $(cat {}/bg_targets.txt 2>/dev/null); do \
                 cmd appops set \"$p\" RUN_ANY_IN_BACKGROUND ignore 2>/dev/null; done; \
                 cmd appops write-settings",
                state_dir()
            ),
            reversible: true,
        });
    }

    // 5) Charge limit: it only makes sense while charging.
    if charging {
        if let Some(limit) = r.charge_limit_pct {
            out.push(Action::Shell {
                cmd: charge_limit_cmd(limit),
                reversible: true,
            });
            out.push(Action::Notice {
                text: format!("límite de carga al {} % mientras esté enchufado", limit),
            });
        } else {
            out.push(Action::Notice {
                text: "cargando y sin límite de carga definido en el perfil".to_string(),
            });
        }
    }

    // 6) Propiedades informativas (reversibles con `resetprop --delete`).
    out.push(Action::SetProp {
        key: "persist.megadaemon.profile".to_string(),
        value: profile.name.clone(),
    });
    if let Some(limit) = r.charge_limit_pct {
        out.push(Action::SetProp {
            key: "persist.megadaemon.charge_limit".to_string(),
            value: limit.to_string(),
        });
    }

    // 7) Effective policy inside the state directory (not destructive).
    out.push(Action::File {
        path: format!("{}/power_policy.json", state_dir()),
        content: policy_json(&r, profile, snap, charging),
    });

    // 8) Marker for the Magisk module (OUTSIDE the state -> destructive ->
    // it requires confirmation).  The service.sh reads it at boot.
    out.push(Action::File {
        path: "/data/adb/megadaemon/profile.json".to_string(),
        content: policy_json(&r, profile, snap, charging),
    });

    // 9) Warnings (reasons of the decision).
    for reason in &r.reasons {
        out.push(Action::Notice {
            text: reason.clone(),
        });
    }
    out.push(Action::Notice {
        text: format!(
            "plan perfil={} | carga={} | {}% | {:.1} °C | salud {:.1}% | {} acciones",
            profile.name,
            charging,
            snap.capacity_pct,
            snap.temp_c,
            health_pct(snap),
            out.len() + 1
        ),
    });

    out
}

// ---------------------------------------------------------------------------
// Application
// ---------------------------------------------------------------------------

fn write_file(path: &str, content: &str) -> Result<(), String> {
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("no se pudo crear {}: {}", parent.display(), e))?;
    }
    std::fs::write(path, content).map_err(|e| format!("no se pudo escribir {}: {}", path, e))
}

fn set_prop_cmd(key: &str, value: &str) -> String {
    format!(
        "if command -v resetprop >/dev/null 2>&1; then resetprop {k} {v}; \
         elif [ -x /data/adb/magisk/resetprop ]; then /data/adb/magisk/resetprop {k} {v}; \
         else echo 'resetprop no disponible' >&2; exit 127; fi",
        k = key,
        v = value
    )
}

// / Applies a plan with an injected executor.
///
/// * The **destructive** actions (`Action::is_destructive`) only run
///   if `confirm = true`; otherwise they are recorded as skipped.
// /* An executor in *dry-run* mode writes no files nor runs anything.
pub fn apply_with(actions: &[Action], ex: &mut dyn Executor, confirm: bool) -> Vec<ActionResult> {
    let mut out = Vec::with_capacity(actions.len());
    for a in actions {
        let (ok, output) = match a {
            Action::Notice { text } => (true, format!("aviso: {}", text)),
            Action::SetProp { key, value } => match ex.run(&set_prop_cmd(key, value)) {
                Ok(o) => (true, o),
                Err(e) => (false, e),
            },
            Action::Shell { cmd, reversible } => {
                if !*reversible && !confirm {
                    (
                        false,
                        "omitida: acción destructiva, exige confirm=true".to_string(),
                    )
                } else {
                    match ex.run(cmd) {
                        Ok(o) => (true, o),
                        Err(e) => (false, e),
                    }
                }
            }
            Action::File { path, content } => {
                if !path.starts_with(state_dir().as_str()) && !confirm {
                    (
                        false,
                        format!(
                            "omitida: escribir fuera del directorio de estado ({}) exige confirm=true",
                            path
                        ),
                    )
                } else if ex.is_dry_run() {
                    (
                        true,
                        format!("[dry-run] escribir {} ({} bytes)", path, content.len()),
                    )
                } else {
                    match write_file(path, content) {
                        Ok(()) => (true, format!("escrito: {}", path)),
                        Err(e) => (false, e),
                    }
                }
            }
        };
        out.push(ActionResult {
            action: a.clone(),
            ok,
            output,
        });
    }
    out
}

// / Applies a plan **in simulation mode**: it touches nothing.
///
// / It is the default function; to really run it you have to use
/// [`apply_confirmed`] with `confirm = true` (or [`apply_with`] with a
/// [`ShellExecutor`]).
pub fn apply(actions: &[Action]) -> Vec<ActionResult> {
    apply_with(actions, &mut DryRunExecutor, false)
}

// / Applies a plan against the real system.
///
/// With `confirm = false` **no destructive action runs** and the
/// rest is simulated (same criterion as [`apply`]).  With `confirm = true` they
/// really run through [`ShellExecutor`] (the daemon runs as root).
pub fn apply_confirmed(actions: &[Action], confirm: bool) -> Vec<ActionResult> {
    if !confirm {
        return apply(actions);
    }
    apply_with(actions, &mut ShellExecutor, true)
}

// ---------------------------------------------------------------------------
// Doze / wakelocks / alarms audit
// ---------------------------------------------------------------------------

// / Snapshot of the rest of the system as the system counts it.
#[derive(Debug, Clone, PartialEq)]
pub struct DozeAudit {
    /// Doze state (`IDLE`, `MAINTENANCE`, `LIGHT_IDLE`, `DOZING`,
    /// `AWAKE`, `ASLEEP`, `UNKNOWN`).
    pub doze_state: String,
    // / true if Google Play Services is **not** in the Doze whitelist
    // / (that is, it is subject to Doze).  It is only conclusive if the text
    /// includes the whitelist section of `dumpsys deviceidle`.
    pub gms_doze: bool,
    // /Active wakelocks (tags).
    pub wakelocks: Vec<String>,
    // / Pending alarms (packets).
    pub alarms: Vec<String>,
    // / true if the system is restricting background work.
    pub bg_restricted: bool,
}

/// Limit of saved entries (it protects against huge dumps).
const AUDIT_MAX: usize = 64;

/// Doze state from the text of `dumpsys`.
///
/// It looks, in this order: `mState=` (deviceidle), `mLightState=` (deviceidle) and
/// `mWakefulness=` (power manager).
fn parse_doze_state(text: &str) -> String {
    for line in text.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("mState=") {
            let v = v.split_whitespace().next().unwrap_or("");
            return match v {
                "IDLE_MAINTENANCE" => "MAINTENANCE".to_string(),
                "IDLE" | "STATE_IDLE" => "IDLE".to_string(),
                "ACTIVE" | "STATE_ACTIVE" => "ACTIVE".to_string(),
                other => other.trim_start_matches("STATE_").to_string(),
            };
        }
    }
    for line in text.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("mLightState=") {
            let v = v.split_whitespace().next().unwrap_or("");
            return match v {
                "STATE_LIGHT_IDLE" => "LIGHT_IDLE".to_string(),
                other => other.trim_start_matches("STATE_").to_string(),
            };
        }
    }
    for line in text.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("mWakefulness=") {
            return match v.split_whitespace().next().unwrap_or("") {
                "Awake" => "AWAKE".to_string(),
                "Asleep" => "ASLEEP".to_string(),
                "Dozing" => "DOZING".to_string(),
                other => other.to_string(),
            };
        }
    }
    "UNKNOWN".to_string()
}

/// Extracts the wakelock tags from `dumpsys power`.
///
// / Supported formats (all real in different Android versions):
/// ```text
/// Wakelocks:
///   +1 Partially Suspended:  PowerManagerService
/// Kernel Wake Locks:
///   [0] "knxt.queue" count:1 timeout:2000000000
/// ```
fn parse_wakelocks(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut in_section = false;
    for line in text.lines() {
        let trimmed = line.trim();
        // Section header (column 0 and ends in ':').
        if !line.starts_with(char::is_whitespace) && trimmed.ends_with(':') {
            in_section = trimmed == "Wakelocks:" || trimmed == "Kernel Wake Locks:";
            continue;
        }
        if !in_section {
            continue;
        }
        if trimmed.is_empty() {
            in_section = false;
            continue;
        }
        let quoted = || -> Option<String> {
            let start = trimmed.find('"')? + 1;
            let end = trimmed[start..].find('"')? + start;
            Some(trimmed[start..end].to_string())
        };
        let tag = if let Some(rest) = trimmed.split_once("Partially Suspended:") {
            Some(rest.1.trim().to_string())
        } else if trimmed.contains('"') {
            quoted()
        } else if let Some((head, _)) = trimmed.split_once(':') {
            let head = head.trim();
            if head.is_empty() || head.contains(' ') {
                None
            } else {
                Some(head.to_string())
            }
        } else {
            None
        };
        if let Some(t) = tag {
            if !t.is_empty() && !out.contains(&t) {
                out.push(t);
            }
            if out.len() >= auditoria_max() {
                break;
            }
        }
    }
    out
}

/// Extracts the packages with pending alarms from `dumpsys alarm`.
///
// / Supported formats (real):
/// ```text
// /u0a123:com.google.android.gms +1m3s last -2m:
// / com.android.systemui +3m20s 1 wakes 1 alarms:
/// ```
fn parse_alarms(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        if !line.starts_with(char::is_whitespace) {
            continue;
        }
        if !(line.contains('+') || line.contains("wakes") || line.contains("alarms")) {
            continue;
        }
        for tok in line.split_whitespace() {
            // Removes the "u0a123:" prefix (uid:package).
            let tok = tok.trim_end_matches(',');
            let tok = match tok.split_once(':') {
                Some((head, rest))
                    if !head.is_empty() && head.chars().all(|c| c.is_ascii_alphanumeric()) =>
                {
                    rest
                }
                _ => tok,
            };
            let ok = tok.contains('.')
                && !tok.starts_with('-')
                && !tok.starts_with('+')
                && tok
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
                && !tok.chars().next().unwrap_or('x').is_ascii_digit();
            if ok {
                if !out.contains(&tok.to_string()) {
                    out.push(tok.to_string());
                }
                break;
            }
        }
        if out.len() >= auditoria_max() {
            break;
        }
    }
    out
}

// / Is Google Play Services subject to Doze?
///
/// It is only conclusive if the text includes the `dumpsys deviceidle` whitelist
/// (section `Whitelist system apps:` / `Whitelist user apps:`):
/// * GMS in the whitelist -> it **cannot** be in Doze -> false;
/// * whitelist present and GMS absent -> true;
/// * without whitelist information -> **nothing is asserted** -> false.
fn parse_gms_doze(text: &str) -> bool {
    let gms = GMS_PACKAGE;
    let mut in_whitelist = false;
    let mut has_whitelist = false;
    for line in text.lines() {
        let t = line.trim();
        if !line.starts_with(char::is_whitespace) && t.ends_with(':') {
            in_whitelist = t.to_lowercase().contains("whitelist");
            if in_whitelist {
                has_whitelist = true;
            }
            continue;
        }
        if in_whitelist && t.starts_with(gms) {
            return false;
        }
    }
    has_whitelist
}

/// Audits the rest of the system from real `dumpsys` text.
///
/// `dumpsys_power` and `dumpsys_alarm` are text dumps; for
/// `gms_doze` to be conclusive, the first one must also include the output of
/// `dumpsys deviceidle` (it is usual to concatenate the three).
pub fn audit_doze(dumpsys_power: &str, dumpsys_alarm: &str) -> DozeAudit {
    let combined = format!("{}\n{}", dumpsys_power, dumpsys_alarm);
    let doze_state = parse_doze_state(&combined);
    let wakelocks = parse_wakelocks(dumpsys_power);
    let alarms = parse_alarms(dumpsys_alarm);

    let lower = combined.to_lowercase();
    let bg_restricted = lower.contains("mbackgroundrestricted=true")
        || lower.contains("background restricted: true")
        || matches!(
            doze_state.as_str(),
            "IDLE" | "MAINTENANCE" | "LIGHT_IDLE" | "DOZING"
        );

    DozeAudit {
        gms_doze: parse_gms_doze(&combined),
        doze_state,
        wakelocks,
        alarms,
        bg_restricted,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

# [cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    // / Creates a unique temporary directory for the test.
    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p =
            std::env::temp_dir().join(format!("md-batt-{}-{}-{}", tag, std::process::id(), nanos));
        fs::create_dir_all(&p).unwrap();
        p
    }

    /// Writes a synthetic tree of `/sys/class/power_supply/battery`.
    fn synth_battery(dir: &Path, status: &str, current: &str, temp: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("capacity"), "87").unwrap();
        fs::write(dir.join("status"), status).unwrap();
        fs::write(dir.join("health"), "Good").unwrap();
        fs::write(dir.join("temp"), temp).unwrap();
        fs::write(dir.join("voltage_now"), "4250000").unwrap();
        fs::write(dir.join("current_now"), current).unwrap();
        fs::write(dir.join("charge_full"), "3520000").unwrap();
        fs::write(dir.join("charge_full_design"), "4000000").unwrap();
        fs::write(dir.join("cycle_count"), "412").unwrap();
        fs::write(dir.join("technology"), "Li-ion").unwrap();
    }

    fn snapshot(status: &str, current: &str, temp: &str) -> BatterySnapshot {
        BatterySnapshot {
            capacity_pct: 87,
            status: status.to_string(),
            health: "Good".to_string(),
            temp_c: temp.parse::<f32>().unwrap(),
            voltage_mv: 4250,
            current_ma: current.parse::<i32>().unwrap(),
            charge_full: 3_520_000,
            charge_full_design: 4_000_000,
            cycle_count: Some(412),
            technology: "Li-ion".to_string(),
            charging: status == "Charging" || status == "Full",
            source: "/sys/class/power_supply/battery".to_string(),
        }
    }

    fn has_shell(actions: &[Action], needle: &str) -> bool {
        actions.iter().any(|a| match a {
            Action::Shell { cmd, .. } => cmd.contains(needle),
            _ => false,
        })
    }

    fn notices(actions: &[Action]) -> Vec<String> {
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Notice { text } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    // --- reading sysfs -------------------------------------------------

    # [test]
    fn lee_el_arbol_sintetico_de_la_bateria() {
        let d = temp_dir("read");
        let batt = d.join("battery");
        synth_battery(&batt, "Charging", "450000", "315");
        let s = read_battery(batt.to_str().unwrap()).unwrap();
        assert_eq!(s.capacity_pct, 87);
        assert_eq!(s.status, "Charging");
        assert_eq!(s.health, "Good");
        assert!((s.temp_c - 31.5).abs() < 0.01, "temp = {}", s.temp_c);
        assert_eq!(s.voltage_mv, 4250);
        assert_eq!(s.current_ma, 450);
        assert_eq!(s.charge_full, 3_520_000);
        assert_eq!(s.charge_full_design, 4_000_000);
        assert_eq!(s.cycle_count, Some(412));
        assert_eq!(s.technology, "Li-ion");
        assert!(s.charging);
        assert!(s.source.ends_with("battery"));
        fs::remove_dir_all(&d).ok();
    }

    # [test]
    fn acepta_la_raiz_de_power_supply_y_detecta_descarga() {
        let d = temp_dir("read2");
        let batt = d.join("battery");
        synth_battery(&batt, "Discharging", "-450000", "300");
        let s = read_battery(d.to_str().unwrap()).unwrap();
        assert!(!s.charging, "descargando no debe marcar charging");
        assert_eq!(s.current_ma, -450);
        assert!((s.temp_c - 30.0).abs() < 0.01);
        fs::remove_dir_all(&d).ok();
    }

    # [test]
    fn una_raiz_inexistente_es_error() {
        let r = read_battery("/no/existe/de/ningun/sitio");
        assert!(r.is_err());
        assert!(r.unwrap_err().contains("no existe"));
    }

    # [test]
    fn lee_la_zona_termica_mas_caliente() {
        let d = temp_dir("thermal");
        fs::create_dir_all(d.join("thermal_zone0")).unwrap();
        fs::create_dir_all(d.join("thermal_zone1")).unwrap();
        fs::write(d.join("thermal_zone0/temp"), "45000").unwrap();
        fs::write(d.join("thermal_zone1/temp"), "52000").unwrap();
        let t = read_hottest_thermal_c(d.to_str().unwrap()).expect("debe leer zonas");
        assert!((t - 52.0).abs() < 0.01, "temp = {}", t);
        assert_eq!(read_hottest_thermal_c("/no/existe/thermal"), None);
        fs::remove_dir_all(&d).ok();
    }

    // --- health and cycles ------------------------------------------------------------------

    # [test]
    fn la_salud_de_la_celda_es_el_ratio_real() {
        let s = snapshot("Charging", "450000", "31.5");
        assert!(
            (health_pct(&s) - 88.0).abs() < 0.01,
            "salud = {}",
            health_pct(&s)
        );
        // Without charge_full_design nothing can be asserted.
        let mut roto = s.clone();
        roto.charge_full_design = 0;
        assert_eq!(health_pct(&roto), 0.0);
    }

    # [test]
    fn estima_los_ciclos_restantes_con_dos_modelos() {
        let s = snapshot("Charging", "450000", "31.5");
        let est = estimate_cycles_left(&s).expect("debe estimar");
        // Nominal model: (88-80)/((100-80)/500) = 200; the observed one gives ~275.
        assert!((est - 200.0).abs() < 1.0, "estimación = {}", est);

        // Without cycle_count only the nominal model is used.
        let mut s2 = s.clone();
        s2.cycle_count = None;
        let est2 = estimate_cycles_left(&s2).unwrap();
        assert!((est2 - 200.0).abs() < 1.0, "estimación = {}", est2);

        // Cell without measurable degradation -> no estimate is invented.
        let mut s3 = s.clone();
        s3.charge_full = s3.charge_full_design;
        assert_eq!(estimate_cycles_left(&s3), None);

        // Cell already below 80 % -> 0 cycles.
        let mut s4 = s.clone();
        s4.charge_full = 3_000_000; // 75 %
        assert_eq!(estimate_cycles_left(&s4), Some(0.0));
    }

    // --- profiles ----------------------------------------------------------

    # [test]
    fn el_catalogo_tiene_los_seis_perfiles_realistas() {
        let p = profiles();
        assert_eq!(p.len(), 6);
        for n in [
            "balanced",
            "endurance",
            "performance",
            "travel",
            "gms_doze",
            "charge_80",
        ] {
            assert!(profile(n).is_some(), "falta el perfil {}", n);
        }
        assert!(profile("no_existe").is_none());
    }

    # [test]
    fn endurance_es_el_perfil_mas_restrictivo() {
        let e = profile("endurance").unwrap();
        let b = profile("balanced").unwrap();
        let perf = profile("performance").unwrap();
        assert!(e.restrict_bg && b.restrict_bg == false);
        assert!(e.gms_doze && !b.gms_doze);
        assert!(e.wakelock_timeout_s < b.wakelock_timeout_s);
        assert!(e.wakelock_timeout_s < perf.wakelock_timeout_s);
        assert_eq!(e.charge_limit_pct, Some(80));
        assert_eq!(e.app_standby_bucket, "rare");
    }

    // --- plan --------------------------------------------------------------

    # [test]
    fn el_plan_es_puro_y_reproducible() {
        let p = profile("balanced").unwrap();
        let s = snapshot("Discharging", "-450000", "31.5");
        let a = plan(&p, &s, false);
        let b = plan(&p, &s, false);
        assert_eq!(a, b, "plan() debe ser determinista");
    }

    # [test]
    fn el_plan_activa_doze_pero_no_toca_la_carga_si_no_se_carga() {
        let p = profile("balanced").unwrap();
        let s = snapshot("Discharging", "-450000", "31.5");
        let acts = plan(&p, &s, false);
        assert!(has_shell(&acts, "dumpsys deviceidle enable"));
        assert!(
            !has_shell(&acts, "charge_control") && !has_shell(&acts, "acc "),
            "sin carga no debe haber límite de carga"
        );
    }

    # [test]
    fn cargando_con_perfil_de_carga_se_aplica_el_limite() {
        let p = profile("charge_80").unwrap();
        let s = snapshot("Charging", "450000", "31.5");
        let acts = plan(&p, &s, true);
        assert!(has_shell(&acts, "charge_control"));
        assert!(has_shell(&acts, "acc 80 75"));
        assert!(notices(&acts).iter().any(|n| n.contains("80 %")));
    }

    # [test]
    fn el_perfil_de_rendimiento_desactiva_doze() {
        let p = profile("performance").unwrap();
        let s = snapshot("Discharging", "-450000", "31.5");
        let acts = plan(&p, &s, false);
        assert!(has_shell(&acts, "dumpsys deviceidle disable"));
    }

    # [test]
    fn el_perfil_gms_doze_saca_gms_de_la_whitelist() {
        let p = profile("gms_doze").unwrap();
        let s = snapshot("Discharging", "-450000", "31.5");
        let acts = plan(&p, &s, false);
        assert!(has_shell(
            &acts,
            "dumpsys deviceidle whitelist -com.google.android.gms"
        ));
        assert!(has_shell(
            &acts,
            "am set-standby-bucket com.google.android.gms rare"
        ));
    }

    # [test]
    fn la_temperatura_alta_endurece_la_politica() {
        let p = profile("balanced").unwrap();
        let s = snapshot("Charging", "450000", "47.5");
        let acts = plan(&p, &s, true);
        assert!(
            has_shell(&acts, "RUN_ANY_IN_BACKGROUND"),
            "con calor debe restringirse el segundo plano"
        );
        assert!(notices(&acts).iter().any(|n| n.contains("térmica")));
    }

    # [test]
    fn una_celda_degradada_limita_la_carga_aunque_el_perfil_no_lo_pida() {
        let p = profile("balanced").unwrap();
        let mut s = snapshot("Charging", "450000", "31.5");
        s.charge_full = 3_300_000; // 82.5 % de salud
        s.charge_full_design = 4_000_000;
        let acts = plan(&p, &s, true);
        assert!(has_shell(&acts, "charge_control"), "debe limitar la carga");
        assert!(notices(&acts).iter().any(|n| n.contains("degradada")));
    }

    # [test]
    fn el_plan_marca_el_fichero_fuera_del_estado_como_destructivo() {
        let p = profile("balanced").unwrap();
        let s = snapshot("Discharging", "-450000", "31.5");
        let acts = plan(&p, &s, false);
        let fuera = acts
            .iter()
            .find(|a| matches!(a, Action::File { path, .. } if path.starts_with("/data/adb/")))
            .expect("debe haber un marcador fuera del estado");
        assert!(fuera.is_destructive());
        // And the policy file inside the state is NOT destructive.
        let dentro = acts
            .iter()
            .find(|a| matches!(a, Action::File { path, .. } if path.starts_with(state_dir().as_str())))
            .expect("debe haber la política en el estado");
        assert!(!dentro.is_destructive());
    }

    // --- application --------------------------------------------------------

    # [test]
    fn apply_es_simulado_y_no_toca_nada() {
        let d = temp_dir("dry");
        // A file OUTSIDE the state directory is a destructive action:
        // without `confirm` it is skipped and, in any case, it is not written.
        let fuera = d.join("no-debe-existir.json");
        let acts = vec![Action::File {
            path: fuera.to_string_lossy().to_string(),
            content: "{}".to_string(),
        }];
        let res = apply(&acts);
        assert!(!res[0].ok, "fuera del estado exige confirm");
        assert!(res[0].output.contains("confirm"));
        assert!(!fuera.exists(), "la simulación no puede escribir ficheros");

        // A file INSIDE the state directory is simulated (it is not written).
        let dentro = format!("{}/power_policy.json", state_dir());
        let res2 = apply(&[Action::File {
            path: dentro.clone(),
            content: "{}".to_string(),
        }]);
        assert!(res2[0].ok);
        assert!(res2[0].output.contains("dry-run"));
        assert!(
            !Path::new(&dentro).exists(),
            "la simulación no puede escribir ficheros"
        );
        fs::remove_dir_all(&d).ok();
    }

    # [test]
    fn las_acciones_destructivas_exigen_confirm() {
        let d = temp_dir("confirm");
        let target = d.join("destructivo.json");
        let acts = vec![Action::File {
            path: target.to_string_lossy().to_string(),
            content: "{}".to_string(),
        }];
        let mut ex = FakeExecutor::new();
        let sin = apply_with(&acts, &mut ex, false);
        assert!(!sin[0].ok);
        assert!(sin[0].output.contains("confirm"));
        assert!(!target.exists());

        let mut ex2 = FakeExecutor::new();
        let con = apply_with(&acts, &mut ex2, true);
        assert!(con[0].ok, "con confirm debe ejecutarse: {}", con[0].output);
        assert!(target.exists());
        fs::remove_dir_all(&d).ok();
    }

    # [test]
    fn el_ejecutor_de_shell_real_propaga_los_errores() {
        let mut ex = ShellExecutor;
        let ok = ex.run("echo hola").unwrap();
        assert!(ok.contains("hola"));
        let err = ex.run("exit 3").unwrap_err();
        assert!(err.contains("3") || err.contains("status"));
    }

    # [test]
    fn el_ejecutor_falso_registra_las_llamadas() {
        let mut ex = FakeExecutor::failing("charge_control");
        let acts = vec![
            Action::Shell {
                cmd: "dumpsys deviceidle enable".to_string(),
                reversible: true,
            },
            Action::Shell {
                cmd: "echo 80 > /sys/class/power_supply/battery/charge_control".to_string(),
                reversible: true,
            },
        ];
        let res = apply_with(&acts, &mut ex, true);
        assert_eq!(ex.calls.len(), 2);
        assert!(res[0].ok);
        assert!(!res[1].ok);
        assert!(res[1].output.contains("fallo simulado"));
    }

    // --- audit -------------------------------------------------------------

    const DUMPSYS_POWER: &str = "\
POWER MANAGER (dumpsys power)

Display Power: state=OFF, display=true, brightness=0, brightnessInt=0, displayPower=OFF
mScreenBrightnessOverrideFromWindowManager=
mWakefulness=Dozing
mWakefulnessChanging=false
mWakefulnessSummary=Dozing
mUserActivityTimeout=in 25h 12m 3s
mIsPowered=true
mStayOn=false
mScreenOn=false
Wakelocks:
  +1 Partially Suspended:  PowerManagerService
  +1 Partially Suspended:  ActivityManager
  +1 Partially Suspended:  NetworkManagement
";

    const DUMPSYS_ALARM: &str = "\
Alarm Stats:
  u0a123:com.google.android.gms +1m3s last -2m:
    +1m3s running, 0 wakeups:
  u0a45:com.whatsapp +2h 3m 0 wakes 2 alarms:
";

    # [test]
    fn audita_doze_wakelocks_y_alarmas_de_texto_real() {
        let a = audit_doze(DUMPSYS_POWER, DUMPSYS_ALARM);
        assert_eq!(a.doze_state, "DOZING");
        assert_eq!(
            a.wakelocks,
            vec![
                "PowerManagerService".to_string(),
                "ActivityManager".to_string(),
                "NetworkManagement".to_string()
            ]
        );
        assert_eq!(
            a.alarms,
            vec![
                "com.google.android.gms".to_string(),
                "com.whatsapp".to_string()
            ]
        );
        assert!(a.bg_restricted, "en Doze el segundo plano está restringido");
    }

    # [test]
    fn gms_doze_necesita_la_whitelist_para_ser_concluyente() {
        // Without whitelist section: nothing is asserted.
        let a = audit_doze(DUMPSYS_POWER, DUMPSYS_ALARM);
        assert!(!a.gms_doze);

        // With whitelist and GMS absent -> GMS is subject to Doze.
        let power_con_whitelist = format!(
            "{}\nWhitelist system apps:\n  com.android.phone\nWhitelist user apps:\n  com.termux\n",
            DUMPSYS_POWER
        );
        let b = audit_doze(&power_con_whitelist, DUMPSYS_ALARM);
        assert!(b.gms_doze);

        // With whitelist and GMS present -> it is NOT subject to Doze.
        let power_gms_whitelisted = format!(
            "{}\nWhitelist user apps:\n  com.google.android.gms\n",
            DUMPSYS_POWER
        );
        let c = audit_doze(&power_gms_whitelisted, DUMPSYS_ALARM);
        assert!(!c.gms_doze);
    }

    # [test]
    fn detecta_el_estado_idle_de_deviceidle() {
        let power = "mState=IDLE\nmLightState=STATE_LIGHT_IDLE\n";
        let a = audit_doze(power, "");
        assert_eq!(a.doze_state, "IDLE");
        assert!(a.bg_restricted);
    }
}

// ===========================================================================
// v15 — REAL DEVICE POLICY (SM-G998B) + RESPONSE WATCHDOG
// ===========================================================================
//
// MEASUREMENTS of this SM-G998B (2026-11-20, 03:29 CET, real phone):
// Total RAM 10,829,476 kB / free 336,380 kB / available 3,649,892 kB
//   swap total 4,194,300 kB / free 535,348 kB   <- 87 % of the swap in use
//   disk /storage/emulated: 225 G total, 5.1 G free (98 %)
// our footprint: /data/local/tmp/megadaemon = 178,340 kB (sync_snap 59,860,
// state/sync 15,479, state/inventory 11,170 with snapshots of 9,104 kB)
// thermal: NPU 55, ISP 56, CP 58, MID 58, BIG 59, LITTLE 60 (°C)
//   battery: 47 %, charging, 38.1 °C, 3955 mV
// brightness: 68 (manual) governor: energy_step
// Doze: mEnabled=true mDeepEnabled=true but mState=ACTIVE (screen ON)
//
// The phone does NOT expose `charge_control_end_threshold`: this kernel does not allow
// forcing the charge limit through sysfs, so the plan TRIES it, VERIFIES
// it and, if it does not exist, it SAYS SO (a number, not an adjective).

use std::collections::BTreeMap;

// / Thresholds of the device policy.
///
// / All of them are configurable by environment (so as not to have to recompile the
// / daemon on the phone).  The default values ​​are the ones MEASURED on this
// / SM-G998B, not the ones of another phone.
#[derive(Debug, Clone, PartialEq)]
pub struct Thresholds {
    /// Cell charge limit in % (the "charge to 80" of the assignment).
    pub charge_limit_pct: u8,
    // / Temperature (°C) from which the brightness and the work are trimmed.
    pub thermal_warn_c: f32,
    // / Temperature (°C) from which the heavy work is limited.
    pub thermal_crit_c: f32,
    // / Temperature (°C) absolute ceiling: above it the device is sealed.
    pub thermal_hard_c: f32,
    /// Battery (%) below which the device is "sealed".
    pub seal_below_pct: u8,
    // / Maximum brightness imposed in conservation mode.
    pub brightness_max: i32,
    // / Available RAM (kB) below which no extra work is done.
    pub ram_floor_kb: u64,
    // / Free disk (kB) below which the state is pruned.
    pub disk_floor_kb: u64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            charge_limit_pct: 80,
            thermal_warn_c: 45.0,
            thermal_crit_c: 55.0,
            thermal_hard_c: 80.0,
            seal_below_pct: 20,
            brightness_max: 60,
            ram_floor_kb: 512 * 1024,
            disk_floor_kb: 1024 * 1024,
        }
    }
}

fn env_u8(key: &str, default: u8) -> u8 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<u8>().ok())
        .unwrap_or(default)
}

fn env_f32(key: &str, default: f32) -> f32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

fn env_i32(key: &str, default: i32) -> i32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<i32>().ok())
        .unwrap_or(default)
}

fn env_u64(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
}

impl Thresholds {
    // / Thresholds with the environment overrides applied.
    pub fn from_env() -> Self {
        let d = Thresholds::default();
        Thresholds {
            charge_limit_pct: env_u8("MEGADAEMON_CHARGE_LIMIT_PCT", d.charge_limit_pct),
            thermal_warn_c: env_f32("MEGADAEMON_THERMAL_WARN_C", d.thermal_warn_c),
            thermal_crit_c: env_f32("MEGADAEMON_THERMAL_CRIT_C", d.thermal_crit_c),
            thermal_hard_c: env_f32("MEGADAEMON_THERMAL_HARD_C", d.thermal_hard_c),
            seal_below_pct: env_u8("MEGADAEMON_SEAL_BELOW_PCT", d.seal_below_pct),
            brightness_max: env_i32("MEGADAEMON_BRIGHTNESS_MAX", d.brightness_max),
            ram_floor_kb: env_u64("MEGADAEMON_RAM_FLOOR_KB", d.ram_floor_kb),
            disk_floor_kb: env_u64("MEGADAEMON_DISK_FLOOR_KB", d.disk_floor_kb),
        }
    }
}

// / Real state of the device as the daemon sees it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeviceState {
    /// Battery %.
    pub battery_pct: Option<u8>,
    /// Is it charging?
    pub charging: bool,
    /// Battery temperature (°C).
    pub battery_temp_c: Option<f32>,
    /// Highest system temperature (°C).
    pub max_temp_c: Option<f32>,
    // / Is the screen on?
    pub screen_on: bool,
    // / Available RAM (kB).
    pub ram_available_kb: u64,
    // / Free disk (kB).
    pub disk_free_kb: u64,
}

// / Policy class according to the measured state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyClass {
    // / All normal: the device is left as it is.
    Normal,
    // / Saving: the discretionary consumption is trimmed.
    Conserve,
    // / Thermal: the heavy work is limited.
    Thermal,
    // / Sealed: survival only (watchdog, tunnel and nothing else).
    Seal,
}

impl PolicyClass {
    // / Stable name (for logs and for the bus).
    pub fn as_str(self) -> &'static str {
        match self {
            PolicyClass::Normal => "normal",
            PolicyClass::Conserve => "conserve",
            PolicyClass::Thermal => "thermal",
            PolicyClass::Seal => "seal",
        }
    }
}

// / Classifies the state with the given thresholds.
///
// / Order of decision (and why):
/// 1. `Seal` si la batería está por debajo del umbral (20 % por defecto) o la
///    temperatura pasa del techo duro (80 °C): el encargo pide "batería < 20 %
// / ⇒ seal" and a seal never damages anything (it only takes away discretionary work).
/// 2. `Thermal` si la temperatura pasa del umbral de aviso (45 °C) o del
///    crítico (55 °C).
/// 3. `Conserve` si la batería baja del 35 % sin cargador, o si la RAM
// / available falls below the ground.
/// 4. `Normal` en caso contrario.
// / Is the mobile phone in SAVING mode (low battery or high temperature)?
///
/// MEASURED (2026-11-25, móvil): la batería bajó al 14 % con el móvil
// / unloading while the daemon did an instrumentation cycle every
// / 60s.  Discretionary work is the first thing to go, so the
// /daemon consults this to lengthen its cycles.
///
/// Lectura mínima: sysfs (2 ficheros) — sin `dumpsys`, sin root.
pub fn modo_ahorro_activo() -> bool {
    let pct = std::fs::read_to_string("/sys/class/power_supply/battery/capacity")
        .ok()
        .and_then(|s| s.trim().parse::<u8>().ok());
    let Some(pct) = pct else {
        return false;
    };
    let cargando = std::fs::read_to_string("/sys/class/power_supply/battery/status")
        .ok()
        .map(|s| {
            let s = s.trim().to_ascii_lowercase();
            s.contains("charging") || s.contains("full")
        })
        .unwrap_or(false);
    // Baja y sin cargador => ahorro.  Con cargador no se recorta: el
    // Discretionary work is paid with the load.
    pct < 20 && !cargando
}

pub fn classify(st: &DeviceState, th: &Thresholds) -> PolicyClass {
    let pct = st.battery_pct.unwrap_or(100);
    let temp = st
        .max_temp_c
        .unwrap_or(0.0)
        .max(st.battery_temp_c.unwrap_or(0.0));

    if pct < th.seal_below_pct {
        return PolicyClass::Seal;
    }
    if temp >= th.thermal_hard_c {
        return PolicyClass::Seal;
    }
    if temp >= th.thermal_crit_c {
        return PolicyClass::Thermal;
    }
    if temp >= th.thermal_warn_c {
        return PolicyClass::Thermal;
    }
    if !st.charging && pct < 35 {
        return PolicyClass::Conserve;
    }
    if st.ram_available_kb > 0 && st.ram_available_kb < th.ram_floor_kb {
        return PolicyClass::Conserve;
    }
    PolicyClass::Normal
}

// / A policy action with its VERIFICATION: each action says how it is
// / verifies that it took effect.  Without verification, a policy is a promise.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceAction {
    // / Short label (for logs).
    pub label: String,
    // / Command to execute (sh).
    pub cmd: String,
    // /Check command (executed after; its output is the number).
    pub verify: String,
    // / Can it be undone with a known command?
    pub reversible: bool,
}

impl DeviceAction {
    fn new(label: &str, cmd: &str, verify: &str, reversible: bool) -> Self {
        DeviceAction {
            label: label.to_string(),
            cmd: cmd.to_string(),
            verify: verify.to_string(),
            reversible,
        }
    }
}

// / Packages that can be restricted in the background (those that eat up the
// / mobile RAM).  Measured 2026-11-20: Chrome 557 MB RSS, YouTube 412 MB.
const HEAVY_PACKAGES: [&str; 2] = ["com.google.android.youtube", "com.android.chrome"];

// / Packages that should NEVER be touched: ours.
const PROTECTED_PACKAGES: [&str; 3] = ["com.termux", "com.termux.api", "com.agy"];

// / Build the action plan for the given state.
///
// / All actions are REVERSIBLE and have verification.  None touches
// / protected packets (Termux = our channel) nor delete data from the
/// usuario: `appops` sólo recorta ejecución en segundo plano.
pub fn device_plan(st: &DeviceState, th: &Thresholds) -> Vec<DeviceAction> {
    let mut out = Vec::new();
    let class = classify(st, th);

    // 1) Load limit: only if the kernel exposes it.
    out.push(DeviceAction::new(
        "charge_limit",
        &format!(
            "set_threshold {} {}",
            "/sys/class/power_supply/battery/charge_control_end_threshold",
            th.charge_limit_pct
        ),
        "cat /sys/class/power_supply/battery/charge_control_end_threshold 2>/dev/null || echo UNSUPPORTED",
        true,
    ));

    // 2) Background of apps that eat up RAM (only in conserve/thermal/seal).
    if class != PolicyClass::Normal {
        let pesados = paquetes_pesados();
        let protegidos = paquetes_protegidos();
        for pkg in pesados {
            if protegidos.iter().any(|p| p == &pkg) {
                continue;
            }
            out.push(DeviceAction::new(
                "appops_bg",
                &format!("cmd appops set {} RUN_ANY_IN_BACKGROUND ignore", pkg),
                &format!(
                    "cmd appops get {} RUN_ANY_IN_BACKGROUND 2>/dev/null | tail -1",
                    pkg
                ),
                true,
            ));
        }
    }

    // 3) Brightness: **energy policy DOES NOT touch it**.
    //
    // MEASURED (2026-11-27, SM-G998B): trim to 60 then restore producia
    // el serrucho 247 -> 60 -> 247 cada ~75 s, que es exactamente el "el
    // brightness is changed to random" as reported by the user. Brightness is a
    // USABILITY decision, not energy: it is governed by the brightness module
    // (`rust-core/src/brightness.rs`), que lo deja 100% manual y respeta al
    // user.  Here we only INFORM about the roof, without writing anything.
    if class != PolicyClass::Normal {
        let max = match class {
            PolicyClass::Seal => th.brightness_max - 20,
            _ => th.brightness_max,
        };
        out.push(DeviceAction::new(
            "brightness_informativo",
            &format!(
                "echo cap={} > /data/adb/megadaemon/brightness_cap 2>/dev/null; settings get system screen_brightness 2>/dev/null",
                max.max(1)
            ),
            "cat /data/adb/megadaemon/brightness_cap 2>/dev/null",
            true,
        ));
    }

    // 4) Governor: only when you press (thermal/seal).
    if class == PolicyClass::Thermal || class == PolicyClass::Seal {
        out.push(DeviceAction::new(
            "governor",
            "set_governor powersave",
            "cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor",
            true,
        ));
    }

    // 5) System power saving: thermal/seal.
    if class == PolicyClass::Thermal || class == PolicyClass::Seal {
        out.push(DeviceAction::new(
            "low_power",
            "settings put global low_power 1",
            "settings get global low_power",
            true,
        ));
    }

    // 6) Deep Doze: only if the screen is off (if not, it is left on
    // user: the screen does not turn off under his feet).
    if (class == PolicyClass::Thermal || class == PolicyClass::Seal) && !st.screen_on {
        out.push(DeviceAction::new(
            "doze_deep",
            "cmd deviceidle force-idle",
            "dumpsys deviceidle | grep -m1 'mState='",
            true,
        ));
    }

    // 7) Disc: If the disc is below the ground, prune the state.
    if st.disk_free_kb > 0 && st.disk_free_kb < th.disk_floor_kb {
        out.push(DeviceAction::new(
            "prune_state",
            "prune_state_keep 2",
            &format!("du -sk {d} 2>/dev/null", d = sh_quote(&state_dir())),
            true,
        ));
    }

    out
}

/// Lee el estado del dispositivo desde sysfs (`root` permite pruebas con un
/// árbol falso).  Devuelve lo que pudo leer y `None` en lo que no.
pub fn read_device_state(root: &str) -> DeviceState {
    let mut st = DeviceState::default();
    let bat = format!("{}/sys/class/power_supply/battery", root);

    if let Some(v) = read_trim_file(&format!("{}/capacity", bat)).and_then(|s| s.parse::<u8>().ok())
    {
        st.battery_pct = Some(v);
    }
    if let Some(s) = read_trim_file(&format!("{}/status", bat)) {
        st.charging = s.eq_ignore_ascii_case("charging")
            || s.eq_ignore_ascii_case("full")
            || s.eq_ignore_ascii_case("unknown");
    }
    if let Some(v) =
        read_trim_file(&format!("{}/temp", bat)).and_then(|s| s.trim().parse::<f64>().ok())
    {
        // Units of /sys/class/power_supply/*/temp on Android:
        //   * >= 10000 -> milikelvin  (38100 = 38.1 C)
        //   * >= 100   -> decigrados  (381   = 38.1 C)  <-- el de este S21
        //   * <  100   -> centigrados (38    = 38 C)
        // MEASURED on this SM-G998B: battery/temp = 381 with the battery at 38.1 C.
        st.battery_temp_c = Some(if v >= 10_000.0 {
            (v / 1000.0) as f32
        } else if v >= 100.0 {
            (v / 10.0) as f32
        } else {
            v as f32
        });
    }
    st.max_temp_c = read_hottest_thermal_c(root);

    // Available RAM.
    if let Ok(mem) = std::fs::read_to_string("/proc/meminfo") {
        for line in mem.lines() {
            if let Some(rest) = line.strip_prefix("MemAvailable:") {
                st.ram_available_kb = rest
                    .trim()
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0);
                break;
            }
        }
    }
    st
}

fn read_trim_file(path: &str) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------------------
// WATCHDOG RESPONSE (not pgrep)
// ---------------------------------------------------------------------------

// / Result of a real-life probe (a real HTTP request).
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeOutcome {
    // / HTTP code returned.
    pub code: u16,
    // / Milliseconds it took.
    pub elapsed_ms: u64,
    // / Is the daemon considered healthy?
    pub healthy: bool,
    // / Reason (for the log).
    pub reason: &'static str,
}

/// Parses the output of `curl -w '%{http_code} %{time_total}'`.
///
/// It returns `None` if the output does not have that format (curl failed, timeout or
/// the response did not arrive): which is EXACTLY the case that `pgrep` does not detect.
pub fn parse_curl_probe(out: &str) -> Option<(u16, u64)> {
    let line = out.trim().lines().last()?.trim();
    let mut parts = line.split_whitespace();
    let code = parts.next()?.parse::<u16>().ok()?;
    let secs = parts.next().unwrap_or("0").parse::<f64>().ok()?;
    Some((code, (secs * 1000.0).round() as u64))
}

// / Evaluates a probe: it is only healthy if it answers 200 AND fast AND with a body.
pub fn evaluate_probe(
    code: u16,
    elapsed_ms: u64,
    timeout_ms: u64,
    body_len: usize,
) -> ProbeOutcome {
    if code == 0 {
        return ProbeOutcome {
            code,
            elapsed_ms,
            healthy: false,
            reason: "sin respuesta (conexion rechazada o timeout)",
        };
    }
    if code >= 500 {
        return ProbeOutcome {
            code,
            elapsed_ms,
            healthy: false,
            reason: "error del servidor (>=500): el proceso vive pero no responde",
        };
    }
    if code != 200 {
        return ProbeOutcome {
            code,
            elapsed_ms,
            healthy: false,
            reason: "codigo HTTP no sano",
        };
    }
    if timeout_ms > 0 && elapsed_ms > timeout_ms {
        return ProbeOutcome {
            code,
            elapsed_ms,
            healthy: false,
            reason: "respuesta demasiado lenta",
        };
    }
    if body_len == 0 {
        return ProbeOutcome {
            code,
            elapsed_ms,
            healthy: false,
            reason: "respuesta vacia",
        };
    }
    ProbeOutcome {
        code,
        elapsed_ms,
        healthy: true,
        reason: "ok",
    }
}

// / Watchdog decision: it counts CONSECUTIVE failures and decides when the
// / daemon has to be restarted.
///
// / A single failure does not restart anything (phones stutter: a one-off 502
// / while the system is busy means nothing).  Three in a row do.
#[derive(Debug, Clone, PartialEq)]
pub struct Watchdog {
    // / Current consecutive failures.
    pub consecutive_failures: u32,
    // / Failures required to restart.
    pub threshold: u32,
    // / Restarts done by this watchdog.
    pub restarts: u32,
}

impl Default for Watchdog {
    fn default() -> Self {
        Watchdog {
            consecutive_failures: 0,
            threshold: 3,
            restarts: 0,
        }
    }
}

impl Watchdog {
    /// Records a probe and returns `true` if the daemon has to be RESTARTED.
    pub fn observe(&mut self, healthy: bool) -> bool {
        if healthy {
            self.consecutive_failures = 0;
            return false;
        }
        self.consecutive_failures += 1;
        if self.consecutive_failures >= self.threshold {
            self.consecutive_failures = 0;
            self.restarts += 1;
            return true;
        }
        false
    }
}

// ---------------------------------------------------------------------------
// DISK GUARD: the daemon cannot grow without a limit
// ---------------------------------------------------------------------------

// / You decide which entries of a directory can be deleted.
///
/// `names` are the file names (by convention, timestamps in the
/// name).  They are sorted and the `keep` most recent ones are preserved; the rest is
// /returned to be deleted.  The names that do NOT look like timestamps (they are not
// / digits) are always preserved: nothing that is not understood is deleted.
pub fn prune_candidates(names: &[String], keep: usize) -> Vec<String> {
    let mut stamped: Vec<(&String, i64)> = names
        .iter()
        .filter_map(|n| {
            let digits: String = n.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                None
            } else {
                digits.parse::<i64>().ok().map(|v| (n, v))
            }
        })
        .collect();
    stamped.sort_by(|a, b| a.1.cmp(&b.1));
    let excess = stamped.len().saturating_sub(keep);
    stamped
        .into_iter()
        .take(excess)
        .map(|(n, _)| n.clone())
        .collect()
}

// / Sums the sizes (kB) of the entries that are going to be deleted: the number that
// / is published on the bus.
pub fn prune_reclaim_kb(sizes_kb: &BTreeMap<String, u64>, victims: &[String]) -> u64 {
    victims
        .iter()
        .filter_map(|v| sizes_kb.get(v))
        .copied()
        .sum()
}

# [cfg(test)]
mod device_tests {
    use super::*;
    use std::fs;

    fn st(pct: u8, charging: bool, temp: f32, ram: u64) -> DeviceState {
        DeviceState {
            battery_pct: Some(pct),
            charging,
            battery_temp_c: Some(temp),
            max_temp_c: Some(temp),
            screen_on: false,
            ram_available_kb: ram,
            disk_free_kb: 5_000_000,
        }
    }

    # [test]
    fn umbrales_por_defecto_son_los_del_s21() {
        let t = Thresholds::default();
        assert_eq!(t.charge_limit_pct, 80);
        assert_eq!(t.seal_below_pct, 20);
        assert_eq!(t.thermal_hard_c, 80.0);
        assert_eq!(t.brightness_max, 60);
    }

    # [test]
    fn bateria_baja_sella_el_dispositivo() {
        let t = Thresholds::default();
        assert_eq!(
            classify(&st(19, false, 30.0, 3_000_000), &t),
            PolicyClass::Seal
        );
        assert_eq!(
            classify(&st(19, true, 30.0, 3_000_000), &t),
            PolicyClass::Seal
        );
        // at exactly 20 % it is NOT sealed anymore; without a charger it is "conserve"
        assert_eq!(
            classify(&st(20, false, 30.0, 3_000_000), &t),
            PolicyClass::Conserve
        );
        assert_eq!(
            classify(&st(20, true, 30.0, 3_000_000), &t),
            PolicyClass::Normal
        );
    }

    # [test]
    fn temperatura_alta_es_termica_y_extrema_sella() {
        let t = Thresholds::default();
        assert_eq!(
            classify(&st(80, true, 46.0, 3_000_000), &t),
            PolicyClass::Thermal
        );
        assert_eq!(
            classify(&st(80, true, 81.0, 3_000_000), &t),
            PolicyClass::Seal
        );
    }

    # [test]
    fn ram_baja_fuerza_conservacion() {
        let t = Thresholds::default();
        assert_eq!(
            classify(&st(90, true, 25.0, 100_000), &t),
            PolicyClass::Conserve
        );
    }

    # [test]
    fn plan_normal_solo_intenta_el_limite_de_carga() {
        let t = Thresholds::default();
        let plan = device_plan(&st(90, true, 25.0, 3_000_000), &t);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].label, "charge_limit");
        assert!(plan[0].cmd.contains("80"));
    }

    # [test]
    fn plan_conservacion_no_toca_el_brillo_y_no_toca_termux() {
        let t = Thresholds::default();
        let plan = device_plan(&st(30, false, 25.0, 3_000_000), &t);
        let cmds: Vec<&str> = plan.iter().map(|a| a.cmd.as_str()).collect();
        assert!(cmds
            .iter()
            .any(|c| c.contains("RUN_ANY_IN_BACKGROUND ignore")));
        // MEASURED 2026-11-27 (SM-G998B): the energy policy trimmed the
        // brightness to 60 and restored it (247 -> 60 -> 247 every ~75 s).  Now
        // it ONLY reports: the brightness belongs to the brightness module, which leaves it
        // 100% manual.
        assert!(!cmds
            .iter()
            .any(|c| c.contains("settings put system screen_brightness")));
        assert!(cmds.iter().any(|c| c.contains("screen_brightness")));
        assert!(!cmds.iter().any(|c| c.contains("com.termux")));
        assert!(!cmds.iter().any(|c| c.contains("com.agy")));
        assert!(plan.iter().all(|a| a.reversible));
    }

    # [test]
    fn plan_terminal_pone_governor_y_low_power() {
        let t = Thresholds::default();
        let plan = device_plan(&st(80, true, 56.0, 3_000_000), &t);
        let cmds: Vec<&str> = plan.iter().map(|a| a.cmd.as_str()).collect();
        assert!(cmds.iter().any(|c| c.contains("powersave")));
        assert!(cmds.iter().any(|c| c.contains("low_power 1")));
    }

    # [test]
    fn cada_accion_lleva_su_verificacion() {
        let t = Thresholds::default();
        for a in device_plan(&st(19, false, 30.0, 3_000_000), &t) {
            assert!(
                !a.verify.trim().is_empty(),
                "acción sin verificar: {}",
                a.label
            );
        }
    }

    # [test]
    fn sonda_curl_se_parsea() {
        assert_eq!(parse_curl_probe("200 0.012"), Some((200, 12)));
        assert_eq!(parse_curl_probe("503 1.500"), Some((503, 1500)));
        // curl failed: there is NO code -> the daemon does not answer (pgrep does not see it).
        assert_eq!(parse_curl_probe(""), None);
        assert_eq!(parse_curl_probe("curl: (7) Failed to connect"), None);
    }

    # [test]
    fn sonda_200_lenta_o_vacia_no_es_sana() {
        assert!(evaluate_probe(200, 10, 5000, 120).healthy);
        assert!(!evaluate_probe(200, 9000, 5000, 120).healthy);
        assert!(!evaluate_probe(200, 10, 5000, 0).healthy);
        assert!(!evaluate_probe(502, 10, 5000, 120).healthy);
        assert!(!evaluate_probe(0, 0, 5000, 0).healthy);
    }

    # [test]
    fn watchdog_reinicia_tras_tres_fallos_consecutivos() {
        let mut w = Watchdog::default();
        assert!(!w.observe(false));
        assert!(!w.observe(false));
        assert!(w.observe(false));
        assert_eq!(w.restarts, 1);
        // a hit resets the count
        assert!(!w.observe(true));
        assert_eq!(w.consecutive_failures, 0);
        assert!(!w.observe(false));
        assert!(!w.observe(false));
        assert!(w.observe(false));
        assert_eq!(w.restarts, 2);
    }

    # [test]
    fn watchdog_no_reinicia_por_un_fallo_suelto() {
        let mut w = Watchdog::default();
        assert!(!w.observe(false));
        assert!(!w.observe(true)); // a hit resets the count
        assert!(!w.observe(false));
        assert!(!w.observe(true)); // and another one: it still does not restart
        assert_eq!(w.restarts, 0);
        // but THREE IN A ROW do: the threshold is of consecutive failures
        assert!(!w.observe(false));
        assert!(!w.observe(false));
        assert!(w.observe(false));
        assert_eq!(w.restarts, 1);
    }

    # [test]
    fn poda_conserva_los_mas_recientes_y_no_toca_nombres_raros() {
        let names = vec![
            "1795136951".to_string(),
            "1795137099".to_string(),
            "1795137346".to_string(),
            "1795137714".to_string(),
            "estado_actual.json".to_string(),
        ];
        let victims = prune_candidates(&names, 2);
        assert_eq!(
            victims,
            vec!["1795136951".to_string(), "1795137099".to_string()]
        );
        assert!(!victims.iter().any(|v| v.contains("estado_actual")));
    }

    # [test]
    fn lectura_de_estado_desde_arbol_falso() {
        let dir = std::env::temp_dir().join("md_batt_fake_root");
        let bat = dir.join("sys/class/power_supply/battery");
        fs::create_dir_all(&bat).unwrap();
        fs::write(bat.join("capacity"), "37\n").unwrap();
        fs::write(bat.join("status"), "Discharging\n").unwrap();
        fs::write(bat.join("temp"), "38500\n").unwrap(); // milikelvin -> 38.5 C
        let st = read_device_state(dir.to_str().unwrap());
        assert_eq!(st.battery_pct, Some(37));
        assert!(!st.charging);
        assert_eq!(st.battery_temp_c, Some(38.5));
        // and in tenths of a degree, as this kernel gives it (381 = 38.1 C)
        fs::write(bat.join("temp"), "381\n").unwrap();
        let st2 = read_device_state(dir.to_str().unwrap());
        assert_eq!(st2.battery_temp_c, Some(38.1));
        let _ = fs::remove_dir_all(&dir);
    }
}
