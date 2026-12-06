//! The SCHEDULER of the local engine (pure, with no dependencies).
//!
//! MEASURED (2026-12-04, the phone SM-G998B): the local engine was running
//! with the battery at 28% and discharging, the thermal zones at 51-53 C, the
//! CPU governor on "powersave" and 1.9 GB of RAM available.  A local LLM
//! there drains the phone for nothing: the engine has to be told WHEN it may
//! run and WITH WHICH profile.
//!
//! The rules are the measured ones of the project (the energy classes of the
//! supervisor and the policy of the power module):
//!
//! * charging AND >= 80% AND cool  => the full profile (4 threads, ctx 4096);
//! * charging OR >= 50%             => the adjusted profile (3 threads, ctx 2048);
//! * anything else                  => the engine does not run.
//!
//! It is a pure function: the state comes measured (from sysfs and procfs)
//! and the decision is a value.  That way the rule can be tested with the
//! numbers of the phone, with no phone and no network.

/// The state of the phone, as measured.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Estado {
    /// The battery, in percent.
    pub bateria_pct: Option<u8>,
    /// Whether the phone is charging (AC or USB).
    pub cargando: bool,
    /// The temperature of the battery, in Celsius.
    pub temp_bat_c: Option<f32>,
    /// The hottest zone of the system, in Celsius.
    pub temp_cpu_c: Option<f32>,
    /// The RAM available, in kB.
    pub ram_disponible_kb: Option<i64>,
    /// The CPU load, in percent.
    pub carga_cpu_pct: Option<u8>,
}

/// The profile of the engine: how many threads and how much context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Perfil {
    /// The full profile: 4 threads and a context of 4096.
    Completo,
    /// The adjusted profile: 3 threads and a context of 2048.
    Ajustado,
    /// The engine does not run.
    Detenido,
}

impl Perfil {
    /// The stable name (for the logs and the API).
    pub fn nombre(&self) -> &'static str {
        match self {
            Perfil::Completo => "completo",
            Perfil::Ajustado => "ajustado",
            Perfil::Detenido => "detenido",
        }
    }

    /// The threads of the engine with this profile.
    pub fn hilos(&self) -> u32 {
        match self {
            Perfil::Completo => 4,
            Perfil::Ajustado => 3,
            Perfil::Detenido => 0,
        }
    }

    /// The context of the engine with this profile.
    pub fn contexto(&self) -> u32 {
        match self {
            Perfil::Completo => 4096,
            Perfil::Ajustado => 2048,
            Perfil::Detenido => 0,
        }
    }
}

/// The decision of the scheduler.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    /// May the local engine run right now?
    pub permitido: bool,
    /// The profile of the engine.
    pub perfil: Perfil,
    /// The reason, in one line (the user reads it).
    pub motivo: String,
}

/// The battery below which the engine does not run without a charger.
pub const BATERIA_MINIMA_PCT: u8 = 35;
/// The battery from which the full profile is allowed (with a charger).
pub const BATERIA_PLENA_PCT: u8 = 80;
/// The battery from which the adjusted profile is allowed.
pub const BATERIA_MEDIA_PCT: u8 = 50;
/// The temperature of the battery that stops the engine.
pub const TEMP_BAT_MAX_C: f32 = 45.0;
/// The temperature of the system that stops the engine.
pub const TEMP_CPU_MAX_C: f32 = 62.0;
/// The RAM below which the engine does not run (kB).
///
/// MEASURED (2026-12-05, the phone SM-G998B): the engine of Qwen3-0.6B peaks
/// at 515 MB of RSS (llama-bench) and its KV cache is about 115 MB in f16
/// and about 57 MB in q8_0.  With the cache quantized, 1 GB of free RAM is
/// enough to run the engine, and the phone has 4 GB of swap behind it.
pub const RAM_MINIMA_KB: i64 = 1_048_576;
/// The CPU load above which the engine does not run (percent).
pub const CARGA_MAX_PCT: u8 = 70;

/// Decides whether the local engine may run, and with which profile.
pub fn decidir(estado: &Estado) -> Decision {
    let cap = estado.bateria_pct;
    let temp_bat = estado.temp_bat_c.unwrap_or(0.0);
    let temp_cpu = estado.temp_cpu_c.unwrap_or(0.0);

    // 1) The heat stops the engine, even with the charger plugged in.
    if temp_bat >= TEMP_BAT_MAX_C || temp_cpu >= TEMP_CPU_MAX_C {
        return Decision {
            permitido: false,
            perfil: Perfil::Detenido,
            motivo: format!(
                "the phone is hot (battery {:.1} C, system {:.1} C): the local engine does not run",
                temp_bat, temp_cpu
            ),
        };
    }

    // 2) The battery: without a charger the engine only runs with room.
    match cap {
        Some(c) if !estado.cargando && c < BATERIA_MINIMA_PCT => {
            return Decision {
                permitido: false,
                perfil: Perfil::Detenido,
                motivo: format!(
                    "the battery is at {}% and it is discharging: the local engine would drain the phone",
                    c
                ),
            };
        }
        Some(c) if !estado.cargando && c < BATERIA_MEDIA_PCT => {
            return Decision {
                permitido: false,
                perfil: Perfil::Detenido,
                motivo: format!(
                    "the battery is at {}% and it is discharging: the local engine waits for the charger",
                    c
                ),
            };
        }
        None => {
            return Decision {
                permitido: false,
                perfil: Perfil::Detenido,
                motivo: "the battery cannot be read: the local engine does not run without knowing"
                    .to_string(),
            };
        }
        _ => {}
    }

    // 3) The RAM: the model needs about 1 GB with a context of 4096.
    if let Some(ram) = estado.ram_disponible_kb {
        if ram < RAM_MINIMA_KB {
            return Decision {
                permitido: false,
                perfil: Perfil::Detenido,
                motivo: format!(
                    "there are only {} kB of RAM available: the local engine does not run",
                    ram
                ),
            };
        }
    }

    // 4) The load of the phone: it is busy with something else.
    if let Some(carga) = estado.carga_cpu_pct {
        if carga > CARGA_MAX_PCT {
            return Decision {
                permitido: false,
                perfil: Perfil::Detenido,
                motivo: format!(
                    "the CPU is at {}%: the phone is busy and the local engine does not run",
                    carga
                ),
            };
        }
    }

    // 5) The full profile: plugged in, with a full battery and cool.
    let cap = estado.bateria_pct.unwrap_or(0);
    if estado.cargando && cap >= BATERIA_PLENA_PCT && temp_bat < 35.0 && temp_cpu < 45.0 {
        return Decision {
            permitido: true,
            perfil: Perfil::Completo,
            motivo: format!(
                "the phone is charging at {}% and it is cool: the full profile",
                cap
            ),
        };
    }

    // 6) The adjusted profile: enough for the engine, without draining it.
    Decision {
        permitido: true,
        perfil: Perfil::Ajustado,
        motivo: format!(
            "battery {}% (charging={}): the adjusted profile",
            cap, estado.cargando
        ),
    }
}

// ---------------------------------------------------------------------------
// THE MEASUREMENT (sysfs and procfs, no forks)
// ---------------------------------------------------------------------------

use std::path::Path;

/// Reads the state of the phone.
///
/// The paths are relative to `base`, so the reader can be tested with a
/// FAKE sysfs (a directory tree in a temporary folder) and not only on a
/// phone.
pub fn medir_en(base: &Path) -> Estado {
    let mut e = Estado::default();
    if let Some(v) = leer_i64(&base.join("sys/class/power_supply/battery/capacity")) {
        e.bateria_pct = Some(v.clamp(0, 100) as u8);
    }
    if let Some(s) = leer_texto(&base.join("sys/class/power_supply/battery/status")) {
        e.cargando = s.eq_ignore_ascii_case("charging") || s.eq_ignore_ascii_case("full");
    }
    if let Some(v) = leer_i64(&base.join("sys/class/power_supply/battery/temp")) {
        e.temp_bat_c = Some(if v > 1000 {
            v as f32 / 1000.0
        } else {
            v as f32
        });
    }
    if let Ok(zonas) = std::fs::read_dir(base.join("sys/class/thermal")) {
        let mut max = f32::MIN;
        for z in zonas.flatten() {
            if let Some(v) = leer_i64(&z.path().join("temp")) {
                let c = v as f32 / 1000.0;
                if c > 20.0 && c < 120.0 && c > max {
                    max = c;
                }
            }
        }
        if max > f32::MIN {
            e.temp_cpu_c = Some(max);
        }
    }
    if let Some(kb) = leer_meminfo(&base.join("proc/meminfo")) {
        e.ram_disponible_kb = Some(kb);
    }
    if let Some(carga) = leer_carga_cpu(&base.join("proc/loadavg")) {
        e.carga_cpu_pct = Some(carga);
    }
    e
}

/// Reads the state of the phone (the real one).
pub fn medir() -> Estado {
    medir_en(Path::new("/"))
}

fn leer_texto(p: &Path) -> Option<String> {
    std::fs::read_to_string(p)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn leer_i64(p: &Path) -> Option<i64> {
    let texto = leer_texto(p)?;
    let digitos: String = texto.chars().filter(|c| c.is_ascii_digit()).collect();
    if digitos.is_empty() {
        return None;
    }
    digitos.parse::<i64>().ok()
}

fn leer_meminfo(p: &Path) -> Option<i64> {
    let texto = std::fs::read_to_string(p).ok()?;
    for linea in texto.lines() {
        if let Some(resto) = linea.strip_prefix("MemAvailable:") {
            return resto.split_whitespace().next()?.parse::<i64>().ok();
        }
    }
    None
}

fn leer_carga_cpu(p: &Path) -> Option<u8> {
    let texto = leer_texto(p)?;
    let primero = texto.split_whitespace().next()?;
    let carga: f64 = primero.parse::<f64>().ok()?;
    let nucleos = std::thread::available_parallelism()
        .map(|n| n.get() as f64)
        .unwrap_or(4.0)
        .max(1.0);
    Some(((carga / nucleos) * 100.0).clamp(0.0, 100.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The state MEASURED on the phone (2026-12-04): 28% and discharging,
    /// the thermal zones at 51-53 C, the governor on powersave.
    fn estado_del_movil() -> Estado {
        Estado {
            bateria_pct: Some(28),
            cargando: false,
            temp_bat_c: Some(38.9),
            temp_cpu_c: Some(53.0),
            ram_disponible_kb: Some(1_923_436),
            carga_cpu_pct: None,
        }
    }

    #[test]
    fn con_el_movil_del_ayer_el_motor_no_arranca() {
        // MEASURED (2026-12-04, the phone): this is the state of the phone
        // that day: 28% and discharging.  The local engine must NOT run.
        let d = decidir(&estado_del_movil());
        assert!(!d.permitido, "the engine must not run: {}", d.motivo);
        assert_eq!(d.perfil, Perfil::Detenido);
        assert!(d.motivo.contains("battery"), "{}", d.motivo);
    }

    #[test]
    fn el_calor_detiene_el_motor_aunque_este_cargando() {
        let d = decidir(&Estado {
            bateria_pct: Some(95),
            cargando: true,
            temp_bat_c: Some(51.0),
            temp_cpu_c: Some(52.0),
            ram_disponible_kb: Some(4_000_000),
            carga_cpu_pct: Some(5),
        });
        assert!(!d.permitido);
        assert!(d.motivo.contains("hot"), "{}", d.motivo);
    }

    #[test]
    fn sin_ram_no_arranca() {
        let d = decidir(&Estado {
            bateria_pct: Some(90),
            cargando: true,
            temp_bat_c: Some(30.0),
            temp_cpu_c: Some(40.0),
            ram_disponible_kb: Some(200_000),
            carga_cpu_pct: Some(5),
        });
        assert!(!d.permitido);
        assert!(d.motivo.contains("RAM"), "{}", d.motivo);
    }

    #[test]
    fn con_el_movil_ocupado_no_arranca() {
        let d = decidir(&Estado {
            bateria_pct: Some(90),
            cargando: true,
            temp_bat_c: Some(30.0),
            temp_cpu_c: Some(40.0),
            ram_disponible_kb: Some(4_000_000),
            carga_cpu_pct: Some(95),
        });
        assert!(!d.permitido);
        assert!(d.motivo.contains("busy"), "{}", d.motivo);
    }

    #[test]
    fn cargando_y_con_bateria_llena_el_perfil_es_el_completo() {
        let d = decidir(&Estado {
            bateria_pct: Some(90),
            cargando: true,
            temp_bat_c: Some(30.0),
            temp_cpu_c: Some(40.0),
            ram_disponible_kb: Some(4_000_000),
            carga_cpu_pct: Some(10),
        });
        assert!(d.permitido);
        assert_eq!(d.perfil, Perfil::Completo);
        assert_eq!(d.perfil.hilos(), 4);
        assert_eq!(d.perfil.contexto(), 4096);
    }

    #[test]
    fn con_bateria_media_sin_cargador_el_motor_espera() {
        let d = decidir(&Estado {
            bateria_pct: Some(42),
            cargando: false,
            temp_bat_c: Some(30.0),
            temp_cpu_c: Some(40.0),
            ram_disponible_kb: Some(4_000_000),
            carga_cpu_pct: Some(10),
        });
        assert!(!d.permitido, "{}", d.motivo);
    }

    #[test]
    fn sin_bateria_no_arranca() {
        let d = decidir(&Estado::default());
        assert!(!d.permitido);
    }

    #[test]
    fn el_perfil_ajustado_es_mas_pequeno_que_el_completo() {
        assert!(Perfil::Ajustado.hilos() < Perfil::Completo.hilos());
        assert!(Perfil::Ajustado.contexto() < Perfil::Completo.contexto());
        assert_eq!(Perfil::Detenido.hilos(), 0);
    }

    #[test]
    fn la_medicion_se_prueba_con_un_sysfs_falso() {
        // The reader is tested with a FAKE sysfs: the numbers of the phone
        // (28% discharging, 1.9 GB of RAM) are the ones that stop the engine.
        let d = std::env::temp_dir().join(format!("md-sched-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sys/class/power_supply/battery")).unwrap();
        std::fs::create_dir_all(d.join("sys/class/thermal/thermal_zone0")).unwrap();
        std::fs::create_dir_all(d.join("proc")).unwrap();
        std::fs::write(d.join("sys/class/power_supply/battery/capacity"), "28\n").unwrap();
        std::fs::write(
            d.join("sys/class/power_supply/battery/status"),
            "Discharging\n",
        )
        .unwrap();
        std::fs::write(d.join("sys/class/power_supply/battery/temp"), "38900\n").unwrap();
        std::fs::write(d.join("sys/class/thermal/thermal_zone0/temp"), "53000\n").unwrap();
        std::fs::write(
            d.join("proc/meminfo"),
            "MemTotal: 10829476 kB\nMemAvailable: 1923436 kB\n",
        )
        .unwrap();
        std::fs::write(d.join("proc/loadavg"), "0.52 0.40 0.30 1/100 1234\n").unwrap();
        let e = medir_en(&d);
        assert_eq!(e.bateria_pct, Some(28));
        assert!(!e.cargando);
        assert_eq!(e.temp_bat_c, Some(38.9));
        assert_eq!(e.temp_cpu_c, Some(53.0));
        assert_eq!(e.ram_disponible_kb, Some(1_923_436));
        // With those numbers the engine does NOT run.
        assert!(!decidir(&e).permitido);
        let _ = std::fs::remove_dir_all(&d);
    }
}

// ---------------------------------------------------------------------------
// THE PLAN OF THE ENGINE: the scheduler decides WHETHER, the policy decides HOW
// ---------------------------------------------------------------------------

/// The plan of the engine for the state of the phone (None = it does not run).
///
/// MEASURED (2026-12-05, the phone SM-G998B): the three accelerators were
/// measured on the device.  The GPU has NO ICD registered, so llama.cpp
/// cannot offload a single layer; the NPU has no NNAPI NDK library on the
/// device and no llama.cpp backend.  The plan is therefore the CPU, with the
/// threads, the context and the KV cache decided by the state of the phone.
///
/// The policy lives in crate::accelerator_policy; this function only joins
/// the state of the phone with it, so that the decision is ONE value and it
/// can be tested with the numbers of the phone, with no phone.
pub fn plan(
    estado: &Estado,
    aceleradores: &crate::accelerator_policy::Aceleradores,
    capas_totales: u32,
    modelo_bytes: u64,
    prompt_tokens: u32,
    output_tokens: u32,
) -> Option<crate::accelerator_policy::Plan> {
    let d = decidir(estado);
    if !d.permitido {
        return None;
    }
    let ram_libre_mb = estado.ram_disponible_kb.map(|kb| (kb / 1024) as u32);
    Some(crate::accelerator_policy::plan_llm(
        &crate::accelerator_policy::EstadoPlan {
            aceleradores: aceleradores.clone(),
            capas_totales,
            modelo_bytes,
            prompt_tokens,
            output_tokens,
            temp_cpu_c: estado.temp_cpu_c,
            temp_bat_c: estado.temp_bat_c,
            bateria_pct: estado.bateria_pct,
            cargando: estado.cargando,
            ram_libre_mb,
        },
    ))
}

#[cfg(test)]
mod tests_del_plan {
    use super::*;
    use crate::accelerator_policy::Aceleradores;

    /// The accelerators of the phone MEASURED on 2026-12-05: no ICD, so no
    /// GPU for llama.cpp; the Eden NPU is there but it cannot run a decoder.
    fn accelerators_del_movil() -> Aceleradores {
        Aceleradores {
            cpu: true,
            gpu: false,
            gpu_backend: String::new(),
            npu: true,
            npu_para_llm: false,
        }
    }

    fn estado_bien() -> Estado {
        Estado {
            bateria_pct: Some(90),
            cargando: true,
            temp_bat_c: Some(30.0),
            temp_cpu_c: Some(42.0),
            ram_disponible_kb: Some(2_200_000),
            carga_cpu_pct: Some(10),
        }
    }

    #[test]
    fn con_el_movil_en_buen_estado_hay_plan() {
        let p = plan(
            &estado_bien(),
            &accelerators_del_movil(),
            28,
            396_705_472,
            200,
            48,
        )
        .expect("the phone is charging, cool and with RAM: the engine runs");
        assert_eq!(p.backend, "cpu");
        assert_eq!(p.capas_gpu, 0, "this device has no GPU for llama.cpp");
        assert_eq!(p.hilos, 4);
        assert_eq!(p.contexto, 4096);
    }

    #[test]
    fn con_el_movil_del_ayer_no_hay_plan() {
        // MEASURED (2026-12-04): 28% and discharging: the engine does not run.
        let e = Estado {
            bateria_pct: Some(28),
            cargando: false,
            temp_bat_c: Some(38.9),
            temp_cpu_c: Some(53.0),
            ram_disponible_kb: Some(1_923_436),
            carga_cpu_pct: None,
        };
        assert!(plan(&e, &accelerators_del_movil(), 28, 396_705_472, 200, 48).is_none());
    }

    #[test]
    fn con_calor_el_plan_reduce_los_hilos() {
        let mut e = estado_bien();
        e.temp_cpu_c = Some(59.0);
        let p = plan(&e, &accelerators_del_movil(), 28, 396_705_472, 200, 48).unwrap();
        assert_eq!(p.hilos, 2);
        assert_eq!(p.contexto, 1024);
    }

    #[test]
    fn con_poca_ram_el_cache_se_cuantiza() {
        let mut e = estado_bien();
        e.ram_disponible_kb = Some(1_200_000);
        let p = plan(&e, &accelerators_del_movil(), 28, 396_705_472, 200, 48).unwrap();
        assert_eq!(p.cache_k, "q8_0");
        assert_eq!(p.contexto, 2048);
    }
}
