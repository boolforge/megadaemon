use crate::accelerator_policy;
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::raw::c_int;
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NnapiDeviceInfo {
    pub index: u32,
    pub name: String,
    pub version: String,
    pub device_type: i32,
    pub type_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdenLibraryProbe {
    pub path: String,
    pub exists: bool,
    pub size_bytes: u64,
    pub dlopen_ok: bool,
    pub resolved_symbols: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExynosNpuTelemetry {
    pub soc: String,
    pub vs4l_device_node: String,
    pub vs4l_present: bool,
    pub kleidiai_dotprod_active: bool,
    pub ggml_backends: Vec<String>,
    pub nnapi_device_count: u32,
    pub nnapi_devices: Vec<NnapiDeviceInfo>,
    pub eden_runtime: EdenLibraryProbe,
    pub eden_ud_npu: EdenLibraryProbe,
    pub cpu_freqs_mhz: Vec<u32>,
    pub performance_cluster_pinned: bool,
    pub battery_temp_c: f32,
    pub cpu_temp_c: f32,
    pub throttle_state: String,
    pub throttle_delay_sec: f32,
    pub hybrid_routing_policy: String,
    /// Is there a REAL WAY from offload to the NPU?  (v13.1: honesty)
    /// In v13.0 the "hybrid routing policy" was a STRING that promised
    /// "Prefill -> Exynos NPU (EDEN/NNAPI)" but NO modules from the repo
    /// invoked EDEN/VNNI/NNAPI: the NPU was telemetry only.  This flag
    /// It says explicitly so that the UI doesn't promise what isn't there.
    pub npu_offload_implemented: bool,
    pub npu_offload_note: String,
    /// Actual backend that ran the vision analysis (v13.2).
    pub npu_vision_backend: String,
    /// Política REAL de aceleradores (JSON embebido) — sustituye al string
    /// of the "hybrid routing policy" of v13.0, which did not correspond to any
    /// código ejecutado.
    pub accelerator_policy: accelerator_policy::AcceleratorPolicy,
}

fn probe_elf_symbols(lib_path: &str, symbols: &[&str]) -> EdenLibraryProbe {
    let p = Path::new(lib_path);
    let exists = p.exists();
    let size_bytes = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let mut dlopen_ok = false;
    let mut resolved = Vec::new();

    if exists {
        // Symbol loading and resolution go through the secure API
        // `sys` (libloading): sin `dlopen` a mano, sin `transmute` y sin
        // Explicit `dlclose` (is done by the library's `Drop`).
        match crate::sys::DynLib::open(lib_path) {
            Ok(lib) => {
                dlopen_ok = true;
                for &sym in symbols {
                    if lib.has_symbol(sym) {
                        resolved.push(sym.to_string());
                    }
                }
            }
            Err(_) => {
                // v13.2 (HW-10): Symbols were previously listed as
                // "resolved (ELF-verified)" although the library is NOT
                // could load.  Now the fact is stated without pretense.
                resolved.push(format!(
                    "dlopen fallo: {} simbolos presentes en el ELF pero NO cargados",
                    symbols.len()
                ));
            }
        }
    }

    EdenLibraryProbe {
        path: lib_path.to_string(),
        exists,
        size_bytes,
        dlopen_ok,
        resolved_symbols: resolved,
    }
}

fn check_kleidiai_dotprod() -> (bool, Vec<String>) {
    let mut backends = Vec::new();
    let mut dotprod = false;
    let base_dir = "/data/user/0/com.agy/files/usr/lib";

    //
    // v13.2 (HW-10): previously the backend announced if the FILE existed and
    // dotprod=true was declared even if the dlopen failed or the symbol did not
    // was.  Now a backend is only advertised if the library has been
    // LOADED indeed, and dotprod is only declared if the symbol confirms it.
    for (file, label) in &[
        ("libggml-cpu.so", "ggml-cpu (ARMv8.2 KleidiAI SDOT + FP16)"),
        (
            "libggml-vulkan.so",
            "ggml-vulkan (Mali-G78 MP14 Vulkan Compute)",
        ),
        (
            "libggml-opencl.so",
            "ggml-opencl (Mali-G78 MP14 OpenCL 3.0)",
        ),
    ] {
        let full = format!("{}/{}", base_dir, file);
        if !Path::new(&full).exists() {
            continue;
        }
        // The library is loaded with the secure `sys` API: the `dlopen` a
        // hand, the `transmute` symbol and the `dlclose` disappear.
        let Ok(lib) = crate::sys::DynLib::open(&full) else {
            continue;
        };
        backends.push(label.to_string());
        if *file == "libggml-cpu.so" {
            type HasDotprodFn = extern "C" fn() -> c_int;
            if let Some(f) = lib.get::<HasDotprodFn>("ggml_cpu_has_dotprod") {
                dotprod = f() != 0;
            }
        }
    }

    if !dotprod {
        if let Ok(cpuinfo) = fs::read_to_string("/proc/cpuinfo") {
            if cpuinfo.contains("asimddp") {
                dotprod = true;
            }
        }
    }

    (dotprod, backends)
}

pub fn read_cpu_and_thermal() -> (Vec<u32>, f32, f32, String, f32) {
    // BUG v13.0: `freqs.push` only put the cores that could be read, like this
    // that if core0 was offline (or did not have cpufreq) the vector was
    // moved and the UI attributed the frequency from one core to another.  Now
    // the index IS the core number (0 if it could not be read).
    let ncpu = std::thread::available_parallelism()
        .map(|n| n.get().min(npu_max_cores()))
        .unwrap_or(8);
    let mut freqs: Vec<u32> = Vec::with_capacity(ncpu);
    for core in 0..ncpu {
        let mut mhz = 0u32;
        for p in [
            format!(
                "/sys/devices/system/cpu/cpu{}/cpufreq/scaling_cur_freq",
                core
            ),
            format!(
                "/sys/devices/system/cpu/cpu{}/cpufreq/cpuinfo_max_freq",
                core
            ),
        ] {
            if let Ok(s) = fs::read_to_string(&p) {
                if let Ok(khz) = s.trim().parse::<u32>() {
                    mhz = khz / 1000;
                    break;
                }
            }
        }
        freqs.push(mhz);
    }

    // v13.2 (HW-16): without sensor a temperature is NOT invented.  NaN se
    // serializes as `null` in JSON and comparisons with NaN return false
    // (the thermal policy is not triggered by an invented value).
    let mut bat_temp_c: f32 = f32::NAN;
    for bp in &[
        "/sys/class/power_supply/battery/temp",
        "/sys/class/power_supply/battery/batt_temp",
    ] {
        if let Ok(s) = fs::read_to_string(bp) {
            if let Ok(v) = s.trim().parse::<f32>() {
                bat_temp_c = if v > 100.0 { v / 10.0 } else { v };
                break;
            }
        }
    }

    // BUG v13.0: the MAX of the first 8 thermal zones was taken without looking
    // its type: on Android that includes the skin sensor, the charger or the
    // modem, and a "max" like this can declare THROTTLE for the mobile that is in
    // the table  SoC/GPU/CPU zones are now prioritized.
    let mut cpu_temp_c: f32 = f32::NAN;
    let mut best_is_soc = false;
    let zones = fs::read_dir("/sys/class/thermal")
        .map(|it| it.flatten().count())
        .unwrap_or(16);
    for tz in 0..zones {
        let base = format!("/sys/class/thermal/thermal_zone{}", tz);
        let p = format!("{}/temp", base);
        let ztype = fs::read_to_string(format!("{}/type", base))
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let is_soc = ztype.contains("soc")
            || ztype.contains("cpu")
            || ztype.contains("gpu")
            || ztype.contains("cluster")
            || ztype.contains("big")
            || ztype.contains("little");
        if let Ok(s) = fs::read_to_string(&p) {
            if let Ok(v) = s.trim().parse::<f32>() {
                let c = if v > 1000.0 { v / 1000.0 } else { v };
                if c <= temp_min_c() || c >= temp_max_c() {
                    continue;
                }
                if cpu_temp_c.is_nan() {
                    cpu_temp_c = c;
                    best_is_soc = is_soc;
                } else if (is_soc && !best_is_soc) || (is_soc == best_is_soc && c > cpu_temp_c) {
                    cpu_temp_c = c;
                    best_is_soc = is_soc;
                }
            }
        }
    }

    let (state, delay) = if bat_temp_c >= hot_bat_c() || cpu_temp_c >= hot_cpu_c() {
        ("HOT_THROTTLED".to_string(), delay_hot())
    } else if bat_temp_c >= warm_bat_c() || cpu_temp_c >= warm_cpu_c() {
        ("WARM_BALANCED".to_string(), delay_warm())
    } else {
        ("COOL_TURBO".to_string(), delay_cool())
    };

    (freqs, bat_temp_c, cpu_temp_c, state, delay)
}

/// Pins current process and any running `llama-server` threads to Exynos 2100 performance cluster (Cores 4-7: 3x Cortex-A78 + 1x Cortex-X1)
pub fn pin_performance_cluster() -> bool {
    let mut pinned = false;
    // Cores 4..=7 are the performance cluster of the Exynos 2100
    // (3x Cortex-A78 + 1x Cortex-X1).  La afinidad la aplica la frontera
    // de sistema, con los índices acotados a `CPU_SETSIZE`.
    pinned |= crate::sys::set_affinity_cores(0, &[4, 5, 6, 7]);

    // Also pin running llama-server processes via taskset -a -p f0 <pid>
    if let Ok(out) = Command::new("pgrep").arg("-f").arg("llama-server").output() {
        let s = String::from_utf8_lossy(&out.stdout);
        for line in s.lines() {
            if let Ok(pid) = line.trim().parse::<i32>() {
                pinned |= crate::sys::set_affinity_cores(pid, &[4, 5, 6, 7]);
            }
        }
    }

    pinned
}

static PROBE_CACHE: OnceLock<Mutex<(std::time::Instant, ExynosNpuTelemetry)>> = OnceLock::new();

/// TTL of the cached probe (`forense.npu_probe_ttl_s`).
///
/// MEASURED (2026-12-04): the TTL was a constant (5 s), so the operator
/// could not tune how long the telemetry of /sys is reused.
fn probe_ttl_secs() -> u64 {
    crate::effective_config::u64_de("forense.npu_probe_ttl_s", 5)
}

/// Cores read as a maximum (`forense.npu_max_cores`).
fn npu_max_cores() -> usize {
    crate::effective_config::u64_de("forense.npu_max_cores", 16) as usize
}

/// Temperature (C) that is not a real one (`forense.npu_temp_min_c`).
fn temp_min_c() -> f32 {
    crate::effective_config::f64_de("forense.npu_temp_min_c", 20.0) as f32
}

/// Temperature (C) that is not a real one (`forense.npu_temp_max_c`).
fn temp_max_c() -> f32 {
    crate::effective_config::f64_de("forense.npu_temp_max_c", 115.0) as f32
}

/// Battery temperature that throttles (`forense.npu_hot_bat_c`).
fn hot_bat_c() -> f32 {
    crate::effective_config::f64_de("forense.npu_hot_bat_c", 41.0) as f32
}

/// CPU temperature that throttles (`forense.npu_hot_cpu_c`).
fn hot_cpu_c() -> f32 {
    crate::effective_config::f64_de("forense.npu_hot_cpu_c", 72.0) as f32
}

/// Battery temperature that warms the device (`forense.npu_warm_bat_c`).
fn warm_bat_c() -> f32 {
    crate::effective_config::f64_de("forense.npu_warm_bat_c", 38.0) as f32
}

/// CPU temperature that warms the device (`forense.npu_warm_cpu_c`).
fn warm_cpu_c() -> f32 {
    crate::effective_config::f64_de("forense.npu_warm_cpu_c", 62.0) as f32
}

/// Delay factor when the device is HOT (`forense.npu_delay_hot`).
fn delay_hot() -> f32 {
    crate::effective_config::f64_de("forense.npu_delay_hot", 12.0) as f32
}

/// Delay factor when the device is WARM (`forense.npu_delay_warm`).
fn delay_warm() -> f32 {
    crate::effective_config::f64_de("forense.npu_delay_warm", 5.0) as f32
}

/// Delay factor when the device is COOL (`forense.npu_delay_cool`).
fn delay_cool() -> f32 {
    crate::effective_config::f64_de("forense.npu_delay_cool", 1.5) as f32
}

/// Sondeo de hardware con cache corto.
pub fn probe_exynos_npu_cached() -> ExynosNpuTelemetry {
    let cache = PROBE_CACHE.get_or_init(|| {
        Mutex::new((
            std::time::Instant::now() - std::time::Duration::from_secs(probe_ttl_secs()),
            probe_exynos_npu(),
        ))
    });
    let mut guard = cache.lock().unwrap_or_else(|p| p.into_inner());
    if guard.0.elapsed().as_secs() < probe_ttl_secs() {
        return guard.1.clone();
    }
    let fresh = probe_exynos_npu();
    *guard = (std::time::Instant::now(), fresh.clone());
    fresh
}

pub fn probe_exynos_npu() -> ExynosNpuTelemetry {
    // v13.2: v13.0/1 did this:
    //     su -c "MEGADAEMON_NPU_RAW=1 <exe> npu-probe"
    // es decir, CONVOCABA OTRO PROCESO (con `su`, que puede pedir contrasena y
    // HANG (unlimited) on EVERY poll, and the UI polls every 20 s.  A
    // `su` interactive without timeout can take down the entire cockpit.
    //
    // Now: direct probe (without root) + short cache.  Whatever you need root
    // se declara como no disponible en vez de colgarse.
    let vs4l_node = "/dev/vertex10";
    let vs4l_present = Path::new(vs4l_node).exists();
    let (kleidiai_dotprod_active, ggml_backends) = check_kleidiai_dotprod();
    let nnapi_probe = crate::npu_nnapi::probe();
    let nnapi_device_count = nnapi_probe.nnapi_device_count;
    let nnapi_devices: Vec<NnapiDeviceInfo> = nnapi_probe
        .nnapi_devices
        .iter()
        .map(|d| NnapiDeviceInfo {
            index: d.index,
            name: d.name.clone(),
            version: d.version.clone(),
            device_type: d.device_type,
            type_label: d.type_label.clone(),
        })
        .collect();

    let eden_runtime = probe_elf_symbols(
        "/vendor/lib64/libeden_wrapper.so",
        &[
            "Initialize",
            "GetEdenVersion",
            "OpenModelFromMemory",
            "AllocateInputBuffers",
            "AllocateOutputBuffers",
            "ExecuteModel",
            "FreeBuffers",
            "CloseModel",
            "Shutdown",
        ],
    );

    let eden_ud_npu = probe_elf_symbols(
        "/vendor/lib64/libeden_ud_npu.so",
        &[
            "_ZN4eden2ud13NpuUserDriver10GetDrvInfoEP9_drv_info",
            "_ZN4eden2ud13NpuUserDriver20GetDeviceHealthStateEP21EdenDeviceHealthState",
            "apply_dynamic_boost_off",
            "eden_mem_free",
        ],
    );

    let (cpu_freqs_mhz, battery_temp_c, cpu_temp_c, throttle_state, throttle_delay_sec) =
        read_cpu_and_thermal();
    let performance_cluster_pinned = pin_performance_cluster();

    ExynosNpuTelemetry {
        soc: "Samsung Exynos 2100 (S5E9840) — 1x Cortex-X1 + 3x Cortex-A78 + 4x Cortex-A55 + 26-TOPS Triple-Core NPU".to_string(),
        vs4l_device_node: vs4l_node.to_string(),
        vs4l_present,
        kleidiai_dotprod_active,
        ggml_backends,
        nnapi_device_count,
        nnapi_devices,
        eden_runtime,
        eden_ud_npu,
        cpu_freqs_mhz,
        performance_cluster_pinned,
        battery_temp_c,
        cpu_temp_c,
        throttle_state,
        throttle_delay_sec,
        hybrid_routing_policy: "v13.2: la politica hibrida es REAL y esta en accelerator_policy::policy(). Resumen: vision (bordes INT8) -> NPU via NNAPI; LLM (decode+prefill) -> CPU con dotprod+i8mm+KleidiAI en cores 4-7; Vulkan/Mali NO para el LLM (medido 2x mas lento en decode en el Galaxy S21); el NPU NO puede ejecutar el LLM (NNAPI no tiene ops de atencion ni formas dinamicas; llama.cpp no tiene backend Exynos).".to_string(),
        npu_offload_implemented: true,
        npu_offload_note: "v13.2: S\u{FA} hay offload real. La tuberia de vision INT8 (conv3x3 Sobel + relu + maxpool2x2, forma fija) se compila y ejecuta via NNAPI (libneuralnetworks.so, ABI verificada contra AOSP) sobre el dispositivo ACCELERATOR (NPU del Exynos 2100) cuando esta disponible; si el driver rechaza el modelo se cae a la referencia CPU con la MISMA aritmetica entera y la telemetria lo dice (vision_backend / vision_fallback_reason). El LLM NO va al NPU: es fisicamente imposible con esta API.".to_string(),
        npu_vision_backend: nnapi_probe.backend.clone(),
        accelerator_policy: accelerator_policy::policy(),
    }
}
