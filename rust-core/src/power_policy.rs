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
//!     de binarios grandes, compilaciones)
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
                if c > termica_min_lectura_c() && c < termica_max_lectura_c() {
                    hottest = Some(hottest.map_or(c, |h: f32| if c > h { c } else { h }));
                }
            }
        }
    }
    if let Some(h) = hottest {
        st.cpu_temp_c = Some(h);
        st.thermal_hot = h >= termica_caliente_c();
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

// ---------------------------------------------------------------------------
// THE THRESHOLDS OF THE POLICY (every one of them is a knob)
// ---------------------------------------------------------------------------

/// CPU temperature (C) that marks the phone as THERMALLY HOT.
fn termica_caliente_c() -> f32 {
    crate::effective_config::f64_de("energia.termica_caliente_c", 62.0) as f32
}

/// Lowest CPU temperature (C) that is read from the thermal zones.
///
/// Below it the reading is noise (the zone is idle), so it is ignored.
fn termica_min_lectura_c() -> f32 {
    crate::effective_config::f64_de("energia.termica_min_lectura_c", 20.0) as f32
}

/// Highest CPU temperature (C) that is read from the thermal zones.
///
/// Above it the reading is broken (a zone of another kind), so it is
/// ignored instead of poisoning the policy.
fn termica_max_lectura_c() -> f32 {
    crate::effective_config::f64_de("energia.termica_max_lectura_c", 120.0) as f32
}

/// Battery percentage that is CRITICAL when the phone is not charging.
fn bateria_critica_pct() -> u64 {
    crate::effective_config::u64_de("energia.bateria_critica_pct", 15)
}

/// Battery percentage that turns the SAVER policy on when not charging.
fn bateria_ahorro_pct() -> u64 {
    crate::effective_config::u64_de("energia.bateria_ahorro_pct", 35)
}

/// Battery temperature (C) that is CRITICAL (the phone must be unplugged).
fn bateria_termica_critica_c() -> f32 {
    crate::effective_config::f64_de("energia.bateria_termica_critica_c", 50.0) as f32
}

/// CPU temperature (C) that is CRITICAL (the phone must be unplugged).
fn cpu_termica_critica_c() -> f32 {
    crate::effective_config::f64_de("energia.cpu_termica_critica_c", 75.0) as f32
}

/// How many turns the agent may spend in the CRITICAL policy.
fn turnos_critico() -> usize {
    crate::effective_config::u64_de("energia.turnos_critico", 1) as usize
}

/// How many turns the agent may spend in the THERMAL policy.
fn turnos_termico() -> usize {
    crate::effective_config::u64_de("energia.turnos_termico", 2) as usize
}

/// How many turns the agent may spend in the SAVER policy.
fn turnos_ahorro() -> usize {
    crate::effective_config::u64_de("energia.turnos_ahorro", 2) as usize
}

/// How many turns the agent may spend in the NORMAL policy.
fn turnos_normal() -> usize {
    crate::effective_config::u64_de("energia.turnos_normal", 4) as usize
}

/// Token ceiling of one call in the CRITICAL policy.
fn tokens_critico() -> u32 {
    crate::effective_config::u64_de("energia.tokens_critico", 256) as u32
}

/// Token ceiling of one call in the THERMAL policy.
fn tokens_termico() -> u32 {
    crate::effective_config::u64_de("energia.tokens_termico", 384) as u32
}

/// Token ceiling of one call in the SAVER policy.
fn tokens_ahorro() -> u32 {
    crate::effective_config::u64_de("energia.tokens_ahorro", 320) as u32
}

/// Token ceiling of one call in the NORMAL policy.
fn tokens_normal() -> u32 {
    crate::effective_config::u64_de("energia.tokens_normal", 448) as u32
}

/// Deriva la política operativa del estado de energía.
pub fn policy_for(st: &PowerState) -> Policy {
    let cap = st.capacity_pct.unwrap_or(100);
    let batt_t = st.battery_temp_c.unwrap_or(0.0);
    let cpu_t = st.cpu_temp_c.unwrap_or(0.0);
    let veto = veto_trabajo_pesado();

    // 1) CRÍTICO: batería casi vacía y sin cargador, o calor extremo.
    let bateria_critica = !st.charging && cap as u64 <= bateria_critica_pct();
    let calor_critico = batt_t >= bateria_termica_critica_c() || cpu_t >= cpu_termica_critica_c();
    if bateria_critica || calor_critico {
        return Policy {
            name: "critical",
            max_turns: turnos_critico(),
            prefer_local: true,
            // MEASURED (2026-12-04, CI): the expression was
            // `!(calor_critico && !veto)`, which ALLOWS the heavy work when
            // the battery is critical and there is no heat (the test
            // `la_politica_de_energia_prohibe_el_trabajo_pesado_cuando_toca`
            // caught it).  The empty battery ALWAYS stops the heavy work; the
            // heat only stops it when the veto is enabled.
            allow_heavy: !bateria_critica && !(calor_critico && veto),
            max_tokens: tokens_critico(),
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
    if st.thermal_hot || cpu_t >= termica_caliente_c() {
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
            max_turns: turnos_termico(),
            prefer_local: false,
            allow_heavy: !veto,
            max_tokens: tokens_termico(),
            reason,
        };
    }

    // 3) AHORRO: sin cargador por debajo del 35 %, o modo ahorro del sistema.
    if (!st.charging && cap as u64 <= bateria_ahorro_pct()) || st.system_power_save {
        return Policy {
            name: "saver",
            max_turns: turnos_ahorro(),
            prefer_local: true,
            allow_heavy: false,
            max_tokens: tokens_ahorro(),
            reason: format!(
                "bateria {}% cargando={} powersave={} -> modo ahorro: local primero, sin CV/NPU pesado",
                cap, st.charging, st.system_power_save
            ),
        };
    }

    // 4) NORMAL con cargador: todo disponible.
    Policy {
        name: "performance",
        max_turns: turnos_normal(),
        prefer_local: false,
        allow_heavy: true,
        max_tokens: tokens_normal(),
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
///
/// MEASURED (2026-12-04): the window was a constant (1.5 s), so it could not
/// be tuned.  Now the knob `energia.cache_ttl_ms` decides it.
fn power_cache_ttl() -> Duration {
    // MEASURED (2026-12-04, CI): the knob was read on EVERY cached call and a
    // knob read rebuilds the whole configuration, so the cache (4.3 ms for
    // 200 calls) ended up SLOWER than the raw reading (3.2 ms) on a host
    // without sysfs and the test that compares them went red.  The hot path
    // reads the knob at most once per second: it stays live (a change applies
    // within a second) and the cache is cheap again.
    static TTL: OnceLock<Mutex<Option<(Instant, Duration)>>> = OnceLock::new();
    let cell = TTL.get_or_init(|| Mutex::new(None));
    let mut guard = match cell.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some((ts, d)) = guard.as_ref() {
        if ts.elapsed() < Duration::from_secs(1) {
            return *d;
        }
    }
    let d = Duration::from_millis(crate::effective_config::u64_de(
        "energia.cache_ttl_ms",
        1500,
    ));
    *guard = Some((Instant::now(), d));
    d
}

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
        if ts.elapsed() < power_cache_ttl() {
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
        let ttl = power_cache_ttl();
        assert!(ttl <= Duration::from_secs(5));
        assert!(ttl >= Duration::from_millis(100));
    }
}
