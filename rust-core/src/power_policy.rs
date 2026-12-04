//! MegaDaemon v13.1 — POLÍTICA DE ENERGÍA ADAPTATIVA
//!
//! El daemon corre en un MÓVIL.  Lo que es razonable a 85 % de batería
//! enchufado no lo es al 12 % sin cargador, y lo que es razonable con el
//! móvil frío no lo es con la batería a 55 °C.
//!
//! Esta módulo lee el estado real del sistema (Linux/Android: `/sys/class/
//! power_supply`, `/sys/class/thermal`, `/sys/devices/system/cpu/cpufreq`)
//! y devuelve una POLÍTICA concreta que el resto del daemon debe respetar:
//!
//!   * `max_turns`      cuántos turnos puede gastar el agente local
//!   * `prefer_local`   si debe preferir el LLM local frente a la nube
//!   * `allow_heavy`    si puede lanzar trabajos pesados (NPU/CV, análisis
//!                       de binarios grandes, compilaciones)
//!   * `max_tokens`     techo de tokens por llamada
//!
//! Todo es lectura de sysfs: sin dependencias, sin root, coste ~0.

use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub struct PowerState {
    /// true = está cargando (AC o USB).
    pub charging: bool,
    /// % de batería, si se pudo leer.
    pub capacity_pct: Option<u8>,
    /// Temperatura de la batería en °C.
    pub battery_temp_c: Option<f32>,
    /// Temperatura de la CPU en °C.
    pub cpu_temp_c: Option<f32>,
    /// Modo ahorro de energía del sistema (Android lo pone a "1").
    pub system_power_save: bool,
    /// Governor actual de la CPU ("powersave" = ya está limitando).
    pub governor: Option<String>,
    /// TensiónThermal alta (el móvil se está recalentando).
    pub thermal_hot: bool,
    /// Hay un cargador USB conectado (más rápido que AC, pero también más calor).
    pub usb_plugged: bool,
}

#[derive(Debug, Clone)]
pub struct Policy {
    pub name: &'static str,
    pub max_turns: usize,
    pub prefer_local: bool,
    pub allow_heavy: bool,
    pub max_tokens: u32,
    pub reason: String,
}

fn read_trim(path: &str) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_i64(path: &str) -> Option<i64> {
    read_trim(path).and_then(|s| s.parse::<i64>().ok())
}

/// Lee el estado de energía del sistema.
pub fn read_power_state() -> PowerState {
    let mut st = PowerState::default();

    // --- alimentación: AC / USB ---
    let mut online = false;
    for ps in ["AC", "usb", "USB", "ac", "wireless"] {
        let p = format!("/sys/class/power_supply/{}/online", ps);
        if read_i64(&p) == Some(1) {
            online = true;
            if ps.eq_ignore_ascii_case("usb") {
                st.usb_plugged = true;
            }
        }
    }
    // --- estado de la batería ---
    for bat in ["battery", "BATP", "bms", "fuel-gauge"] {
        let base = format!("/sys/class/power_supply/{}", bat);
        if !Path::new(&base).exists() {
            continue;
        }
        match read_trim(&format!("{}/status", base)).as_deref() {
            Some("Charging") | Some("Full") => {
                st.charging = true;
                online = true;
            }
            Some("Not charging") => {}
            _ => {}
        }
        if let Some(c) =
            read_trim(&format!("{}/capacity", base)).and_then(|s| s.parse::<i64>().ok())
        {
            st.capacity_pct = Some(c.clamp(0, 100) as u8);
        }
        // temp va en deci-grados C en la mayoría de kernels Android
        if let Some(t) = read_i64(&format!("{}/temp", base)) {
            st.battery_temp_c = Some(t as f32 / 10.0);
        }
        break;
    }
    st.charging = st.charging || online;

    // --- temperatura de la CPU (thermal zones) ---
    let mut hottest: Option<f32> = None;
    if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
        for e in entries.flatten() {
            let p = e.path();
            let f = p.join("temp");
            if let Some(t) = read_i64(&f.to_string_lossy()) {
                let c = t as f32 / 1000.0;
                if c > 20.0 && c < 120.0 {
                    hottest = Some(hottest.map_or(c, |h: f32| if c > h { c } else { h }));
                }
            }
        }
    }
    if let Some(h) = hottest {
        st.cpu_temp_c = Some(h);
        st.thermal_hot = h >= 62.0;
    }

    // --- ahorro de energía del sistema ---
    if read_i64("/sys/devices/system/cpu/cpufreq/power_save") == Some(1) {
        st.system_power_save = true;
    }
    // --- governor de la CPU ---
    //
    // v13.2 (HW-15): antes se miraba `policy0` (el cluster PEQUEÑO, que en
    // Android SIEMPRE va en "powersave") con un `break`, de modo que
    // `system_power_save` era `true` en cualquier móvil -> la política era
    // casi siempre "saver" -> `allow_heavy=false` -> **la visión/NPU no se
    // ejecutaba nunca**.  Ahora sólo cuenta el cluster GRANDE (policy4/6/7)
    // o la señal explícita `cpufreq/power_save`.
    let mut big_ps = false;
    let mut big_gov: Option<String> = None;
    for pol in ["policy6", "policy7", "policy4"] {
        if let Some(g) = read_trim(&format!(
            "/sys/devices/system/cpu/cpufreq/{}/scaling_governor",
            pol
        )) {
            if big_gov.is_none() {
                big_gov = Some(g.clone());
            }
            if g == "powersave" {
                big_ps = true;
            }
        }
    }
    if let Some(g) = big_gov {
        st.governor = Some(g);
    }
    if big_ps {
        st.system_power_save = true;
    }

    st
}

/// Whether the TEMPERATURE has to veto the heavy work.
///
/// MEASURED (2026-12-04): the knob `energia.veto_trabajo_pesado` was
/// documented but nobody read it: the veto of the heavy work was hardcoded
/// in the thermal policies.  With the knob off, the temperature alone does
/// NOT stop the heavy work (the user takes that risk: e.g. a phone with an
/// active cooler).  The BATTERY vetoes (empty battery, low battery without
/// a charger) are NOT affected: those are about the battery, not about the
/// temperature.
fn veto_trabajo_pesado() -> bool {
    crate::effective_config::bool_de("energia.veto_trabajo_pesado", true)
}

/// Deriva la política operativa del estado de energía.
pub fn policy_for(st: &PowerState) -> Policy {
    let cap = st.capacity_pct.unwrap_or(100);
    let batt_t = st.battery_temp_c.unwrap_or(0.0);
    let cpu_t = st.cpu_temp_c.unwrap_or(0.0);
    let veto = veto_trabajo_pesado();

    // 1) CRÍTICO: batería casi vacía y sin cargador, o calor extremo.
    let bateria_critica = !st.charging && cap <= 15;
    let calor_critico = batt_t >= 50.0 || cpu_t >= 75.0;
    if bateria_critica || calor_critico {
        return Policy {
            name: "critical",
            max_turns: 1,
            prefer_local: true,
            // The empty battery always stops the heavy work; the heat only
            // stops it when the veto is enabled.
            allow_heavy: !(calor_critico && !veto),
            max_tokens: 256,
            reason: format!(
                "bateria {}% cargando={} batt={:.1}C cpu={:.1}C -> modo critico: solo local, sin trabajo pesado{}",
                cap,
                st.charging,
                batt_t,
                cpu_t,
                if veto {
                    ""
                } else {
                    " (heavy-work veto disabled by configuration)"
                }
            ),
        };
    }

    // 2) TÉRMICO: el móvil se recalienta aunque esté cargando.  Va ANTES del
    //    modo ahorro porque el "ahorro" por governor (policy powersave en el
    //    cluster grande) es un estado normal de Android y no puede tapar una
    //    temperatura dangerousa (HW-15).
    if st.thermal_hot || cpu_t >= 62.0 {
        let reason = if veto {
            format!(
                "cpu {:.1}C (thermal_hot={}) -> limitacion termica: sin trabajos pesados",
                cpu_t, st.thermal_hot
            )
        } else {
            format!(
                "cpu {:.1}C (thermal_hot={}) -> thermal limit reached, but the heavy-work veto is disabled by configuration",
                cpu_t, st.thermal_hot
            )
        };
        return Policy {
            name: "thermal",
            max_turns: 2,
            prefer_local: false,
            allow_heavy: !veto,
            max_tokens: 384,
            reason,
        };
    }

    // 3) AHORRO: sin cargador por debajo del 35 %, o modo ahorro del sistema.
    if (!st.charging && cap <= 35) || st.system_power_save {
        return Policy {
            name: "saver",
            max_turns: 2,
            prefer_local: true,
            allow_heavy: false,
            max_tokens: 320,
            reason: format!(
                "bateria {}% cargando={} powersave={} -> modo ahorro: local primero, sin CV/NPU pesado",
                cap, st.charging, st.system_power_save
            ),
        };
    }

    // 4) NORMAL con cargador: todo disponible.
    Policy {
        name: "performance",
        max_turns: 4,
        prefer_local: false,
        allow_heavy: true,
        max_tokens: 448,
        reason: format!(
            "bateria {}% cargando={} -> operacion completa",
            cap, st.charging
        ),
    }
}

/// Frescura de la cache de energia: bateria y temperaturas cambian muy
/// despacio, pero la UI hace polling frecuente de /api/power y cada lectura
/// cruda abre ~15 ficheros de sysfs y recorre /sys/class/thermal (con sus
/// `format!` y asignaciones).  Con 1,5 s de ventana el coste por consulta
/// cae a cero sin perder resolucion de datos: el estado se refresca solo.
const POWER_CACHE_TTL: Duration = Duration::from_millis(1500);

static POWER_CACHE: OnceLock<Mutex<Option<(Instant, PowerState)>>> = OnceLock::new();

/// Estado de energia con cache de corta ventana.
///
/// `read_power_state()` sigue siendo la lectura cruda (tests y sondeos
/// puntuales); esta es la que deben usar los caminos calientes (cockpit,
/// bucle de inferencia, resumen de politica).
pub fn read_power_state_cached() -> PowerState {
    let cell = POWER_CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = match cell.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some((ts, st)) = guard.as_ref() {
        if ts.elapsed() < POWER_CACHE_TTL {
            return st.clone();
        }
    }
    let st = read_power_state();
    *guard = Some((Instant::now(), st.clone()));
    st
}

/// Estado + política en una llamada.
pub fn current_policy() -> (PowerState, Policy) {
    let st = read_power_state_cached();
    let pol = policy_for(&st);
    (st, pol)
}

/// Summary legible para la UI y para el system prompt del agente.
pub fn policy_summary() -> String {
    let (st, pol) = current_policy();
    format!(
        "[POWER] policy={} max_turns={} local={} heavy={} | batt={}% charging={} batt_t={:?} cpu_t={:?} gov={:?} | {}",
        pol.name,
        pol.max_turns,
        pol.prefer_local,
        pol.allow_heavy,
        st.capacity_pct.unwrap_or(0),
        st.charging,
        st.battery_temp_c,
        st.cpu_temp_c,
        st.governor,
        pol.reason
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// La cache debe ser mucho mas rapida que la lectura cruda (que abre
    /// ~15 ficheros de sysfs y lista un directorio en cada llamada).
    #[test]
    fn cache_energia_es_mas_rapida_que_lectura_cruda() {
        let _ = read_power_state_cached();
        let t0 = Instant::now();
        for _ in 0..200 {
            let _ = read_power_state_cached();
        }
        let cached = t0.elapsed();
        let t1 = Instant::now();
        for _ in 0..200 {
            let _ = read_power_state();
        }
        let raw = t1.elapsed();
        assert!(cached <= raw, "cache={:?} raw={:?}", cached, raw);
        if raw > std::time::Duration::from_millis(1) {
            assert!(
                cached * 10 < raw,
                "esperado >=10x: cache={:?} raw={:?}",
                cached,
                raw
            );
        }
    }

    #[test]
    fn cache_tiene_ttl_acotado() {
        assert!(POWER_CACHE_TTL <= Duration::from_secs(5));
        assert!(POWER_CACHE_TTL >= Duration::from_millis(100));
    }
}
