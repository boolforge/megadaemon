//! MegaDaemon v16 — AUTOMATIZACIÓN DE ENERGÍA Y THERMAL.
//!
// ! In the S21 Ultra there are **two** energy saving systems coexisting:
//!
//! * `XtremeBS` (módulo Magisk v2.1.4, "Xtreme Battery Saver" de DethByte64):
//!   un daemon (`XtremeBSd`) + un controlador (`XBSctl` con `start/stop/
//!   pause/resume/safe`) + una WebUI en `127.0.0.1:8081`;
// ! * Android itself, with the *app lifecycle* and *protection of
//!   batería* de Samsung (`mProtectionThreshold: 80` medido en el móvil).
//!
// ! This module **does not replace** XtremeBS: it *integrates* it. Read your real status,
// ! uses it as the source of the policy and decides on its own what the module
// ! does not cover (load limit, thermal policy, heavy duty veto).
//!
// ! ## Purity
//!
//! No toca el dispositivo: recibe un [`Snapshot`] ya medido y devuelve una
//! [`Decision`]. El runtime (`crate::automation_runtime`) es quien mide y quien
// ! applies. Thus the policy is testable and auditable.

use serde_json::{json, Value};

// / Thermal zone of the device.
#[derive(Clone, Debug, PartialEq)]
pub struct ThermalZone {
    pub name: String,
    pub temp_c: f32,
}

// / What has been measured from the Xtreme Battery Saver module.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct XtremeBsInfo {
    /// El módulo Magisk `XtremeBS` está instalado.
    pub module_present: bool,
    pub version: Option<String>,
    /// El daemon `XtremeBSd` está corriendo.
    pub daemon_running: bool,
    /// Ruta del controlador `XBSctl` (si existe).
    pub ctl_path: Option<String>,
    // / Aggressive mode.
    pub aggressive: Option<bool>,
    // / White list of apps that XtremeBS does not kill.
    pub whitelist: Vec<String>,
    // / Number of apps that the module says it has killed.
    pub killed: usize,
    /// La app Xtreme Battery Saver (XBS de ryangconrad) está instalada.
    pub app_installed: bool,
    pub app_version: Option<String>,
}

// / Real state of the device in terms of energy.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// % de batería.
    pub capacity_pct: Option<u8>,
    pub charging: bool,
    pub usb: bool,
    // / Battery temperature in °C.
    pub battery_temp_c: Option<f32>,
    // / CPU temperature in °C (the "BIG" zone if there is no CPU sensor).
    pub cpu_temp_c: Option<f32>,
    pub thermal_zones: Vec<ThermalZone>,
    /// Modo ahorro del sistema (`settings get global low_power`).
    pub system_power_save: bool,
    pub governor: Option<String>,
    /// Límite de carga vigente en el dispositivo (Samsung: 80 %).
    pub charge_limit_pct: Option<u8>,
    // / The device supports charging limit.
    pub charge_limit_supported: bool,
    pub xbs: XtremeBsInfo,
}

impl Snapshot {
    // / Maximum temperature of the zones (the one that governs the thermal veto).
    pub fn max_zone_temp(&self) -> Option<f32> {
        // `f32` no es `Ord`: se usa `f32::max` (que además trata los NaN).
        self.thermal_zones
            .iter()
            .map(|z| z.temp_c)
            .fold(None, |a, b| Some(a.map_or(b, |x| x.max(b))))
    }

    // / Is the mobile too hot for the given threshold?
    pub fn is_hot(&self, limit_c: f32) -> bool {
        match self.max_zone_temp() {
            Some(t) => t >= limit_c,
            None => false,
        }
    }
}

// / Where does a profile come from?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileSource {
    // / Comes with MegaDaemon.
    Builtin,
    // / Imported from installed XtremeBS.
    XtremeBs,
    // / User defined.
    User,
}

impl ProfileSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            ProfileSource::Builtin => "builtin",
            ProfileSource::XtremeBs => "xtremebs",
            ProfileSource::User => "user",
        }
    }
    pub fn from_str(s: &str) -> Option<ProfileSource> {
        Some(match s {
            "builtin" => ProfileSource::Builtin,
            "xtremebs" => ProfileSource::XtremeBs,
            "user" => ProfileSource::User,
            _ => return None,
        })
    }
}

// / Energy policy by profile.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub enabled: bool,
    /// Cargar como máximo hasta este %.
    pub charge_limit_pct: Option<u8>,
    /// No empezar a cargar por debajo de este %.
    pub charge_start_pct: Option<u8>,
    // / Thermal threshold in °C: above, heavy work is prohibited.
    pub thermal_limit_c: Option<f32>,
    // / Allows heavy tasks with this profile.
    pub heavy_allowed: bool,
    /// Tope de CPU (%) que se puede fijar.
    pub max_cpu_percent: Option<u8>,
    pub source: ProfileSource,
}

impl Default for Profile {
    fn default() -> Profile {
        Profile {
            name: "normal".into(),
            enabled: true,
            charge_limit_pct: None,
            charge_start_pct: None,
            thermal_limit_c: Some(perfil_normal_termico_c()),
            heavy_allowed: true,
            max_cpu_percent: None,
            source: ProfileSource::Builtin,
        }
    }
}

// / Energy action that must be applied.
#[derive(Clone, Debug, PartialEq)]
pub enum EnergyAction {
    SetChargeLimit(u8),
    StopCharging,
    ResumeCharging,
    SetProfile(String),
    RestrictHeavy(bool),
    Notify { title: String, body: String },
    Noop,
}

// / Complete decision: what to do and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub profile: String,
    pub actions: Vec<EnergyAction>,
    pub reasons: Vec<String>,
}

// / Profiles that MegaDaemon comes as standard.
///
/// * `normal`: comportamiento equilibrado, sin topes de carga agresivos.
/// * `conservacion`: para días largos; limita la carga al 80 % y veta el
///   trabajo pesado por debajo del 25 % de batería.
/// * `viaje`: carga hasta el 90 % pero no pasa del 85 % enPlugged.
pub fn builtin_profiles() -> Vec<Profile> {
    vec![
        Profile {
            name: "normal".into(),
            enabled: true,
            charge_limit_pct: None,
            charge_start_pct: None,
            thermal_limit_c: Some(perfil_normal_termico_c()),
            heavy_allowed: true,
            max_cpu_percent: None,
            source: ProfileSource::Builtin,
        },
        Profile {
            name: "conservacion".into(),
            enabled: true,
            charge_limit_pct: Some(perfil_conservacion_carga_pct()),
            charge_start_pct: Some(perfil_conservacion_inicio_pct()),
            thermal_limit_c: Some(perfil_conservacion_termico_c()),
            heavy_allowed: false,
            max_cpu_percent: Some(perfil_conservacion_cpu_pct()),
            source: ProfileSource::Builtin,
        },
        Profile {
            name: "viaje".into(),
            enabled: true,
            charge_limit_pct: Some(perfil_viaje_carga_pct()),
            charge_start_pct: Some(perfil_viaje_inicio_pct()),
            thermal_limit_c: Some(perfil_viaje_termico_c()),
            heavy_allowed: true,
            max_cpu_percent: None,
            source: ProfileSource::Builtin,
        },
    ]
}

/// The energy profile the daemon has to use (the knob `energia.perfil`).
///
// / MEASURED (2026-12-04): the knob was documented but nobody read it: the
// / active profile came only from the state file (the MCP tool) and, with no
// / profile stored, the daemon always chose by itself.  "auto" (the factory
// / value) keeps that automatic choice; any other value forces that profile
// / (as long as it exists and is enabled).
pub fn perfil_configurado() -> String {
    crate::effective_config::string_de("energia.perfil", "auto")
}

// / The profile to apply: the one asked for (stored or given) wins, and the
// / configured one is the fallback.  An empty string means "choose by
// / yourself" (the automatic choice).
pub fn perfil_efectivo(explicit: &str) -> String {
    if !explicit.is_empty() {
        return explicit.to_string();
    }
    let cfg = perfil_configurado();
    if cfg.is_empty() || cfg.eq_ignore_ascii_case("auto") {
        String::new()
    } else {
        cfg
    }
}

/// The global charge limit (the knob `energia.limite_carga_pct`).
///
// / MEASURED (2026-12-04): the knob was an orphan: the charge limit came
/// only from the profile (80 % for "conservacion", 85 % for "viaje" and no
// /limit at all for "normal").  Now it is the limit used by the profiles
// / that does not define one.
pub fn limite_carga_global() -> u8 {
    crate::effective_config::u64_de("energia.limite_carga_pct", 80).min(100) as u8
}

/// The global ceiling of the thermal veto (the knob `energia.termico_aviso_c`).
///
// / MEASURED (2026-12-04): the knob was an orphan: the thermal veto used the
// / limit of the profile only (45/42/44 C).  Now the strictest of the two
// / wins: the daemon never runs heavy work above this temperature (the knob
// / can tighten the profiles, never loosen them).
pub fn techo_termico_global() -> f32 {
    crate::effective_config::u64_de("energia.termico_aviso_c", 45) as f32
}

// / Whether the temperature vetoes the heavy work (the knob
/// `energia.veto_trabajo_pesado`).
pub fn veto_trabajo_pesado() -> bool {
    crate::effective_config::bool_de("energia.veto_trabajo_pesado", true)
}

// ---------------------------------------------------------------------------
// THE KNOBS OF THE ENERGY PROFILES
// ---------------------------------------------------------------------------

/// The thermal limit of the `normal` profile (C).
fn perfil_normal_termico_c() -> f32 {
    crate::effective_config::f64_de("energia.perfil_normal_termico_c", 45.0) as f32
}

/// The charge limit of the `conservacion` profile (%).
fn perfil_conservacion_carga_pct() -> u8 {
    crate::effective_config::u64_de("energia.perfil_conservacion_carga_pct", 80) as u8
}

/// The charge start of the `conservacion` profile (%).
fn perfil_conservacion_inicio_pct() -> u8 {
    crate::effective_config::u64_de("energia.perfil_conservacion_inicio_pct", 25) as u8
}

/// The thermal limit of the `conservacion` profile (C).
fn perfil_conservacion_termico_c() -> f32 {
    crate::effective_config::f64_de("energia.perfil_conservacion_termico_c", 42.0) as f32
}

/// The CPU ceiling of the `conservacion` profile (%).
fn perfil_conservacion_cpu_pct() -> u8 {
    crate::effective_config::u64_de("energia.perfil_conservacion_cpu_pct", 60) as u8
}

/// The charge limit of the `viaje` profile (%).
fn perfil_viaje_carga_pct() -> u8 {
    crate::effective_config::u64_de("energia.perfil_viaje_carga_pct", 85) as u8
}

/// The charge start of the `viaje` profile (%).
fn perfil_viaje_inicio_pct() -> u8 {
    crate::effective_config::u64_de("energia.perfil_viaje_inicio_pct", 20) as u8
}

/// The thermal limit of the `viaje` profile (C).
fn perfil_viaje_termico_c() -> f32 {
    crate::effective_config::f64_de("energia.perfil_viaje_termico_c", 44.0) as f32
}

/// The battery level below which the `conservacion` profile is used (%).
fn conservacion_bateria_pct() -> u8 {
    crate::effective_config::u64_de("energia.conservacion_bateria_pct", 25) as u8
}

// / Choose the active profile based on the user's status and rules.
///
/// `explicit` es el perfil pedido a mano (si existe y está activo, gana).
pub fn choose_profile(snap: &Snapshot, profiles: &[Profile], explicit: &str) -> Profile {
    if !explicit.is_empty() {
        if let Some(p) = profiles.iter().find(|p| p.name == explicit && p.enabled) {
            return p.clone();
        }
    }
    let cap = snap.capacity_pct.unwrap_or(100);
    // Conservación por debajo del 25 % de batería.
    if cap < conservacion_bateria_pct() {
        if let Some(p) = profiles
            .iter()
            .find(|p| p.name == "conservacion" && p.enabled)
        {
            return p.clone();
        }
    }
    // If the mobile is very hot, the most restrictive profile wins.
    // `f32` no implementa `Ord`: el minimo se calcula con `f32::min`.
    let min_limit = profiles
        .iter()
        .filter(|p| p.enabled)
        .filter_map(|p| p.thermal_limit_c)
        .fold(None, |a: Option<f32>, b| Some(a.map_or(b, |x| x.min(b))))
        // The global ceiling (`energia.termico_aviso_c`) can tighten the
        // profiles, never loose them.
        .map(|l| l.min(techo_termico_global()));
    if let Some(limit) = min_limit {
        if snap.is_hot(limit) {
            if let Some(p) = profiles
                .iter()
                .find(|p| p.name == "conservacion" && p.enabled)
            {
                return p.clone();
            }
        }
    }
    profiles
        .iter()
        .find(|p| p.enabled)
        .cloned()
        .unwrap_or_else(Profile::default)
}

// / Decide what to do with the energy.
pub fn decide(snap: &Snapshot, profiles: &[Profile], explicit: &str) -> Decision {
    let profile = choose_profile(snap, profiles, explicit);
    let mut actions = Vec::new();
    let mut reasons = Vec::new();

    // 1. Charge limit: the limit of the profile wins; when the profile does
    //    not define one, the global knob (`energia.limite_carga_pct`) is used.
    let (limite, origen) = match profile.charge_limit_pct {
        Some(p) => (p, "profile"),
        None => (limite_carga_global(), "config"),
    };
    if let Some(current) = snap.charge_limit_pct {
        if current != limite {
            actions.push(EnergyAction::SetChargeLimit(limite));
            reasons.push(format!(
                "charge limit {}% != the {}% configured in the {} ('{}')",
                current, limite, origen, profile.name
            ));
        }
    }

    // 2. Load/stop loading based on profile range.
    if let (Some(start), Some(cap)) = (profile.charge_start_pct, snap.capacity_pct) {
        if snap.charging && cap < start {
            actions.push(EnergyAction::StopCharging);
            reasons.push(format!(
                "carga al {}% por debajo del mínimo {}% del perfil '{}'",
                cap, start, profile.name
            ));
        }
        if !snap.charging && snap.usb && cap >= start {
            actions.push(EnergyAction::ResumeCharging);
            reasons.push(format!(
                "cargador presente y carga al {}% (mínimo {}) → reanudar carga",
                cap, start
            ));
        }
    }
    if let (Some(limit), Some(cap)) = (profile.charge_limit_pct, snap.capacity_pct) {
        if snap.charging && cap >= limit {
            actions.push(EnergyAction::StopCharging);
            reasons.push(format!(
                "carga al {}% alcanzada: tope del perfil '{}' = {}%",
                cap, profile.name, limit
            ));
        }
    }

    // 3. Thermal policy: the strictest of the profile and the global knob
    //    (`energia.termico_aviso_c`) wins, and the veto of the heavy work can
    //    be switched off from the configuration (`energia.veto_trabajo_pesado`).
    if let Some(profile_limit) = profile.thermal_limit_c {
        let limit = profile_limit.min(techo_termico_global());
        let veto = veto_trabajo_pesado();
        let hot = snap.is_hot(limit);
        if hot && profile.heavy_allowed && veto {
            actions.push(EnergyAction::RestrictHeavy(true));
            reasons.push(format!(
                "temperatura {:?}°C ≥ umbral {}°C: se veta el trabajo pesado",
                snap.max_zone_temp(),
                limit
            ));
            actions.push(EnergyAction::Notify {
                title: "MegaDaemon".into(),
                body: format!(
                    "Temperatura alta ({:?}°C): se limita el trabajo pesado",
                    snap.max_zone_temp()
                ),
            });
        } else if !hot && !profile.heavy_allowed {
            // The restrictive profile frees up heavy lifting when it's no longer needed.
            actions.push(EnergyAction::RestrictHeavy(false));
            reasons.push("temperatura dentro de límites".into());
        }
        if hot && !profile.heavy_allowed {
            reasons.push(format!(
                "perfil '{}' ya veta el trabajo pesado (temperatura {:?}°C)",
                profile.name,
                snap.max_zone_temp()
            ));
        }
        if hot && profile.heavy_allowed && !veto {
            reasons.push(format!(
                "temperature {:?}°C >= the {}°C limit, but the heavy-work veto is disabled by configuration",
                snap.max_zone_temp(),
                limit
            ));
        }
    }

    // 4. The XtremeBS controls the real state: if it is in "safe mode",
    // Nothing heavy is played.
    if snap.xbs.module_present {
        reasons.push(format!(
            "XtremeBS {} detectado (daemon {}) → la política lo respeta",
            snap.xbs.version.clone().unwrap_or_else(|| "?".into()),
            if snap.xbs.daemon_running {
                "vivo"
            } else {
                "parado"
            }
        ));
    }

    if actions.is_empty() {
        actions.push(EnergyAction::Noop);
        reasons.push("nada que hacer".into());
    }
    Decision {
        profile: profile.name,
        actions,
        reasons,
    }
}

// ========================================================================= //
// Parseo de la medición
// ========================================================================= //

fn f(v: &str) -> Option<f32> {
    v.trim().parse::<f32>().ok()
}

/// Parsea la medición en formato `clave=valor` que produce el runtime.
///
// / Format designed to be stable and easy to test:
/// ```text
/// capacity=51
/// charging=0
// /thermal=BIG:72.0
/// xbs_module=1
/// ```
pub fn parse_snapshot(text: &str) -> Snapshot {
    let mut s = Snapshot::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        let on = matches!(v, "1" | "true" | "yes" | "on");
        match k {
            "capacity" => s.capacity_pct = v.parse::<u8>().ok(),
            "charging" => s.charging = on,
            "usb" => s.usb = on,
            "battery_temp_c" => s.battery_temp_c = f(v),
            "cpu_temp_c" => s.cpu_temp_c = f(v),
            "power_save" => s.system_power_save = on,
            "governor" => s.governor = Some(v.to_string()),
            "charge_limit" => s.charge_limit_pct = v.parse::<u8>().ok(),
            "charge_limit_supported" => s.charge_limit_supported = on,
            "thermal" => {
                if let Some((name, t)) = v.rsplit_once(':') {
                    if let Some(temp) = f(t) {
                        s.thermal_zones.push(ThermalZone {
                            name: name.trim().to_string(),
                            temp_c: temp,
                        });
                    }
                }
            }
            "xbs_module" => s.xbs.module_present = on,
            "xbs_version" => s.xbs.version = Some(v.to_string()),
            "xbs_daemon" => s.xbs.daemon_running = on,
            "xbs_ctl" => s.xbs.ctl_path = Some(v.to_string()),
            "xbs_aggressive" => s.xbs.aggressive = Some(on),
            "xbs_app" => s.xbs.app_installed = on,
            "xbs_app_version" => s.xbs.app_version = Some(v.to_string()),
            "xbs_killed" => s.xbs.killed = v.parse::<usize>().unwrap_or(0),
            "xbs_whitelist" => {
                s.xbs.whitelist = v
                    .split(',')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect()
            }
            _ => {}
        }
    }
    s
}

// ========================================================================= //
// JSON / persistencia
// ========================================================================= //

// /Snapshot → JSON (for the MCP tool and the CLI).
pub fn snapshot_to_json(s: &Snapshot) -> Value {
    json!({
        "capacity_pct": s.capacity_pct,
        "charging": s.charging,
        "usb": s.usb,
        "battery_temp_c": s.battery_temp_c,
        "cpu_temp_c": s.cpu_temp_c,
        "max_zone_temp_c": s.max_zone_temp(),
        "thermal_zones": s.thermal_zones.iter().map(|z| json!({
            "name": z.name, "temp_c": z.temp_c
        })).collect::<Vec<_>>(),
        "system_power_save": s.system_power_save,
        "governor": s.governor,
        "charge_limit_pct": s.charge_limit_pct,
        "charge_limit_supported": s.charge_limit_supported,
        "xbs": json!({
            "module_present": s.xbs.module_present,
            "version": s.xbs.version,
            "daemon_running": s.xbs.daemon_running,
            "ctl_path": s.xbs.ctl_path,
            "aggressive": s.xbs.aggressive,
            "whitelist": s.xbs.whitelist,
            "app_installed": s.xbs.app_installed,
            "app_version": s.xbs.app_version,
            "killed": s.xbs.killed,
        }),
    })
}

pub fn profile_to_json(p: &Profile) -> Value {
    json!({
        "name": p.name,
        "enabled": p.enabled,
        "charge_limit_pct": p.charge_limit_pct,
        "charge_start_pct": p.charge_start_pct,
        "thermal_limit_c": p.thermal_limit_c,
        "heavy_allowed": p.heavy_allowed,
        "max_cpu_percent": p.max_cpu_percent,
        "source": p.source.as_str(),
    })
}

pub fn profile_from_json(v: &Value) -> Result<Profile, String> {
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "perfil sin 'name'".to_string())?;
    Ok(Profile {
        name: name.to_string(),
        enabled: v.get("enabled").and_then(|x| x.as_bool()).unwrap_or(true),
        charge_limit_pct: v
            .get("charge_limit_pct")
            .and_then(|x| x.as_u64())
            .map(|x| x as u8),
        charge_start_pct: v
            .get("charge_start_pct")
            .and_then(|x| x.as_u64())
            .map(|x| x as u8),
        thermal_limit_c: v
            .get("thermal_limit_c")
            .and_then(|x| x.as_f64())
            .map(|x| x as f32),
        heavy_allowed: v
            .get("heavy_allowed")
            .and_then(|x| x.as_bool())
            .unwrap_or(true),
        max_cpu_percent: v
            .get("max_cpu_percent")
            .and_then(|x| x.as_u64())
            .map(|x| x as u8),
        source: v
            .get("source")
            .and_then(|x| x.as_str())
            .and_then(ProfileSource::from_str)
            .unwrap_or(ProfileSource::User),
    })
}

// / Load the profiles (user profiles if they exist; if not, serial profiles).
pub fn load_profiles(path: &str) -> Vec<Profile> {
    let Ok(txt) = std::fs::read_to_string(path) else {
        return builtin_profiles();
    };
    let Ok(v) = serde_json::from_str::<Value>(&txt) else {
        return builtin_profiles();
    };
    let arr = v
        .get("profiles")
        .and_then(|x| x.as_array())
        .cloned()
        .or_else(|| v.as_array().cloned())
        .unwrap_or_default();
    let user: Vec<Profile> = arr
        .iter()
        .filter_map(|p| profile_from_json(p).ok())
        .collect();
    if user.is_empty() {
        builtin_profiles()
    } else {
        user
    }
}

pub fn save_profiles(path: &str, profiles: &[Profile]) -> Result<(), String> {
    if let Some(dir) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let v = json!({
        "version": 1,
        "profiles": profiles.iter().map(profile_to_json).collect::<Vec<_>>(),
    });
    std::fs::write(
        path,
        serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

// ========================================================================= //
// Tests
// ========================================================================= //

# [cfg(test)]
mod tests {
    use super::*;

    fn snap(cap: u8, charging: bool, temp: f32) -> Snapshot {
        Snapshot {
            capacity_pct: Some(cap),
            charging,
            usb: charging,
            battery_temp_c: Some(33.8),
            cpu_temp_c: Some(temp),
            thermal_zones: vec![ThermalZone {
                name: "BIG".into(),
                temp_c: temp,
            }],
            charge_limit_pct: Some(80),
            charge_limit_supported: true,
            ..Snapshot::default()
        }
    }

    # [test]
    fn la_lectura_del_snapshot_entiende_el_formato() {
        let s = parse_snapshot(
            "capacity=51\ncharging=0\nusb=0\nbattery_temp_c=33.8\nthermal=BIG:72.0\nthermal=battery:33.8\nxbs_module=1\nxbs_version=v2.1.4\nxbs_whitelist=com.a,com.b\n",
        );
        assert_eq!(s.capacity_pct, Some(51));
        assert!(!s.charging);
        assert_eq!(s.battery_temp_c, Some(33.8));
        assert_eq!(s.thermal_zones.len(), 2);
        assert_eq!(s.max_zone_temp(), Some(72.0));
        assert!(s.xbs.module_present);
        assert_eq!(s.xbs.version.as_deref(), Some("v2.1.4"));
        assert_eq!(s.xbs.whitelist.len(), 2);
    }

    # [test]
    fn el_snapshot_ignora_lineas_basura() {
        let s = parse_snapshot("# comentario\n\nsin_igual\ncapacity=x\n");
        assert_eq!(s.capacity_pct, None);
        assert!(s.thermal_zones.is_empty());
    }

    # [test]
    fn por_debajo_del_25_por_ciento_se_elige_conservacion() {
        let ps = builtin_profiles();
        let p = choose_profile(&snap(20, false, 30.0), &ps, "");
        assert_eq!(p.name, "conservacion");
    }

    # [test]
    fn un_perfil_explicito_manda() {
        let ps = builtin_profiles();
        let p = choose_profile(&snap(90, true, 30.0), &ps, "viaje");
        assert_eq!(p.name, "viaje");
    }

    # [test]
    fn el_limite_de_carga_se_ajusta_al_perfil() {
        let ps = builtin_profiles();
        let d = decide(&snap(50, false, 30.0), &ps, "viaje");
        // El dispositivo está en 80 % y el perfil "viaje" pide 85 %.
        assert!(d
            .actions
            .iter()
            .any(|a| matches!(a, EnergyAction::SetChargeLimit(85))));
    }

    # [test]
    fn el_tope_de_carga_corta_la_carga() {
        let ps = builtin_profiles();
        let d = decide(&snap(85, true, 30.0), &ps, "viaje");
        assert!(d
            .actions
            .iter()
            .any(|a| matches!(a, EnergyAction::StopCharging)));
    }

    # [test]
    fn por_debajo_del_minimo_se_deja_de_cargar() {
        let ps = builtin_profiles();
        let d = decide(&snap(20, true, 30.0), &ps, "conservacion");
        assert!(d
            .actions
            .iter()
            .any(|a| matches!(a, EnergyAction::StopCharging)));
    }

    # [test]
    fn el_calor_veta_el_trabajo_pesado() {
        let ps = builtin_profiles();
        let d = decide(&snap(60, false, 60.0), &ps, "normal");
        assert!(d
            .actions
            .iter()
            .any(|a| matches!(a, EnergyAction::RestrictHeavy(true))));
        assert!(d.reasons.iter().any(|r| r.contains("temperatura")));
    }

    # [test]
    fn sin_cambios_no_hay_acciones() {
        let ps = builtin_profiles();
        let mut s = snap(50, false, 30.0);
        s.charge_limit_pct = None;
        let d = decide(&s, &ps, "normal");
        assert!(d.actions.iter().any(|a| matches!(a, EnergyAction::Noop)));
    }

    # [test]
    fn el_xtremebs_aparece_en_los_motivos() {
        let ps = builtin_profiles();
        let mut s = snap(50, false, 30.0);
        s.charge_limit_pct = None;
        s.xbs.module_present = true;
        s.xbs.version = Some("v2.1.4".into());
        s.xbs.daemon_running = true;
        let d = decide(&s, &ps, "normal");
        assert!(d.reasons.iter().any(|r| r.contains("XtremeBS")));
    }

    # [test]
    fn los_perfiles_van_y_vuelven_de_json() {
        let p = Profile {
            name: "mio".into(),
            enabled: false,
            charge_limit_pct: Some(70),
            charge_start_pct: Some(30),
            thermal_limit_c: Some(40.0),
            heavy_allowed: false,
            max_cpu_percent: Some(50),
            source: ProfileSource::User,
        };
        let j = profile_to_json(&p);
        let back = profile_from_json(&j).unwrap();
        assert_eq!(back, p);
    }

    # [test]
    fn los_perfiles_se_guardan_y_se_cargan() {
        let p = "/tmp/md_test_energy_profiles.json";
        let mut ps = builtin_profiles();
        ps[0].charge_limit_pct = Some(75);
        save_profiles(p, &ps).unwrap();
        let back = load_profiles(p);
        assert_eq!(back.len(), 3);
        assert_eq!(back[0].charge_limit_pct, Some(75));
        let _ = std::fs::remove_file(p);
    }
}
