// ! MegaDaemon v13.2 — REAL accelerator policy.
//!
//! Sustituye al string de la v13.0 ("Prefill Batch (N>=32): Exynos NPU
// ! (EDEN/NNAPI) + Mali-G78 Vulkan | Decode (N=1): KleidiAI SDOT..."), which
// ! described a policy that NO module executed.
//!
// ! # What really accelerated, and with what evidence
//!
// ! | Load | Device | Evidence |
//! |---|---|---|
// ! | LLM decode (Qwen2.5-0.5B Q4_K_M) | **CPU** (Cortex-X1 + A78, dotprod) | Galaxy S21 (Exynos 2100 / Mali-G78 MP14): CPU 46-47 tok/s vs GPU Vulkan 22.8-23.1 tok/s → GPU is **2x slower** (ameva-runtime, physical measurement 2026-10-04) |
// ! | LLM prefill | **CPU** (same 4 big cores) | same study: CPU 115-119 tok/s vs GPU 227 tok/s (GPU wins prefill, but.decode loses twice as much) |
//! | Visión (bordes/estructura UI) | **NPU** (NNAPI INT8) | implementado en `npu_nnapi`; el NPU del Exynos 2100 es INT8-only (ETH Zürich AIM'21) |
// ! | Heavy Vision (YOLO/OCR/CLIP) | NPU possible, **NOT implemented** | the quantized model and the NMS are missing |
//!
// ! # Hard rules
//!
// ! * The **NPU does not execute the LLM**: NNAPI does not have service operations or
// !   supports dynamic shapes; llama.cpp has no Exynos backend.  He
//!   precedente más cercano (RK3588, NPU con `MUL_MAT` nativo) midió decode
// !   **slower** on NPU than on CPU due to tensor ping-pong.
// ! * **Vulkan/Mali NOT for LLM**: measured 2x slower in decode on the
// !   own Galaxy S21, and 8-22x slower on other Mali (llama.cpp#22682,
// !   rk-llama.cpp benchmarks).
//! * El LLM va a la CPU con **dotprod + i8mm** (`armv8.2-a+dotprod+i8mm`) y
//!   **KleidiAI** (`GGML_CPU_KLEIDIAI=ON`, kernels ARM para SDOT/INT8), y
// !   fixed to the large cores (4-7 = 1x X1 + 3x A78).
// ! * The vision remains in the NPU (INT8) so as not to compete with the LLM for the
// !   large nuclei.

use serde::{Deserialize, Serialize};

// / An acceleration rule with its verdict and its reason.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccelRule {
    /// "llm-decode", "llm-prefill", "vision", ...
    pub workload: String,
    /// "cpu", "npu", "gpu", "none"
    pub device: String,
    /// `true` si el repo implementa realmente este camino.
    pub implemented: bool,
    // / Reason (with measurement or technical reason).
    pub reason: String,
    // / Measured figure that supports the decision (if it exists).
    pub measured: String,
}

// / Complete accelerator policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceleratorPolicy {
    pub soc: String,
    pub rules: Vec<AccelRule>,
    // / Llama.cpp compilation flags recommended on this SoC.
    pub llama_build_flags: Vec<String>,
    // / Llama-server execution flags.
    pub llama_server_flags: Vec<String>,
    // / Nuclei where the LLM lives (big cluster).
    pub llm_cores: Vec<u32>,
    pub llm_threads: u32,
    // / Nuclei where the vision lives (little cluster: does not compete with the LLM).
    pub vision_cores: Vec<u32>,
    // / Version of the evidence document.
    pub evidence_version: String,
}

// / Returns the accelerator policy with justified verdicts.
pub fn policy() -> AcceleratorPolicy {
    AcceleratorPolicy {
        soc: "Samsung Exynos 2100 (S5E9840) — 1x Cortex-X1 + 3x Cortex-A78 + 4x Cortex-A55 + NPU INT8 (26 TOPS)".into(),
        rules: vec![
            AccelRule {
                workload: "llm-decode".into(),
                device: "cpu".into(),
                implemented: true,
                reason: "El NPU del Exynos 2100 es INT8-only y no tiene ops de atención; llama.cpp no tiene backend Exynos. En el Galaxy S21 (Exynos 2100) la CPU rinde 46-47 tok/s de decode frente a 22,8-23,1 tok/s de Vulkan/Mali: la GPU duplica la latencia.".into(),
                measured: "S21 Exynos2100 Qwen2.5-0.5B Q4_K_M: CPU 46-47 tok/s vs GPU 22,8-23,1 tok/s (ameva-runtime, 2026-10-04)".into(),
            },
            AccelRule {
                workload: "llm-prefill".into(),
                device: "cpu".into(),
                implemented: true,
                reason: "Vulkan/Mali gana prefill (227 vs 115-119 tok/s) pero pierde el doble en decode; el prompt del SEERE es de 187-207 tokens, así que el prefill no domina el episodio.".into(),
                measured: "S21: CPU 115-119 tok/s prompt vs GPU 227 tok/s".into(),
            },
            AccelRule {
                workload: "vision-edge-detection".into(),
                device: "npu".into(),
                implemented: true,
                reason: "Grafo NNAPI INT8 de forma fija (conv3x3 Sobel + relu + maxpool2x2) ejecutado sobre el frame de la SHM; el NPU del Exynos 2100 sólo acepta INT8, por eso todo el grafo es cuANT8_ASYMM.".into(),
                measured: "Implementado en rust-core/src/npu_nnapi.rs (verificado por contrato de ABI; requiere hardware Exynos para la ejecución real)".into(),
            },
            AccelRule {
                workload: "vision-heavy-detector".into(),
                device: "none".into(),
                implemented: false,
                reason: "YOLO/SSD/OCR/CLIP INT8 por NNAPI requeriría un modelo cuantizado por tensor y NMS en CPU. No hay modelo en el repo: no se promete.".into(),
                measured: String::new(),
            },
            AccelRule {
                workload: "llm-on-npu".into(),
                device: "none".into(),
                implemented: false,
                reason: "Imposible con esta API: NNAPI no define operaciones de atención ni formas dinámicas, y llama.cpp no incluye backend NPU para Exynos. El precedente real (RK3588 con MUL_MAT nativo) midió decode MÁS LENTO en NPU que en CPU.".into(),
                measured: "rk-llama.cpp RK3588: NPU 5,3 tok/s vs CPU 7,4 tok/s en decode".into(),
            },
            AccelRule {
                workload: "gpu-vulkan-for-llm".into(),
                device: "none".into(),
                implemented: false,
                reason: "En Mali el backend Vulkan es más lento que la CPU (8x-22x medidos en otros SoCs Mali; 2x en el propio S21). No se habilita para el LLM.".into(),
                measured: "llama.cpp#22682 (Mali): CPU 35,9/25,7 tok/s vs Vulkan 3,3/5,7 tok/s; rk-llama.cpp (Mali-G610) 22x más lento".into(),
            },
        ],
        llama_build_flags: vec![
            "-DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+i8mm".into(),
            "-DGGML_CPU_KLEIDIAI=ON".into(),
            "-DGGML_OPENMP=OFF".into(),
        ],
        llama_server_flags: vec![
            "-t 4".into(),
            "--cache-type-k q8_0".into(),
            "--cache-type-v q8_0".into(),
            "--cont-batching".into(),
            "--flash-attn".into(),
        ],
        llm_cores: vec![4, 5, 6, 7],
        llm_threads: 4,
        vision_cores: vec![0, 1, 2, 3],
        evidence_version: "v13.2-2026-11".into(),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// CPU/GPU routing decision for LLM, based on Galaxy S21 MEASUREMENTS
// ─────────────────────────────────────────────────────────────────────────────

// / Performances measured on the Galaxy S21 (Exynos 2100 / Mali-G78 MP14) with
// /Qwen2.5-0.5B-Instruct Q4_K_M, 4 threads (ameva-runtime, 2026-10-04).
// / Tokens per second.
pub const S21_CPU_PREFILL_TPS: f64 = 117.0;
pub const S21_CPU_DECODE_TPS: f64 = 46.5;
pub const S21_GPU_PREFILL_TPS: f64 = 227.0;
pub const S21_GPU_DECODE_TPS: f64 = 23.1;

// / Route verdict for local LLM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteDecision {
    /// "cpu" | "gpu"
    pub device: String,
    pub prompt_tokens: u32,
    pub output_tokens: u32,
    pub est_cpu_ms: f64,
    pub est_gpu_ms: f64,
    /// `true` si conviene GPU (y se puede: `--n-gpu-layers`).
    pub gpu_preferred: bool,
    // / Minimum prompt (for the given output) from which the GPU wins.
    pub gpu_threshold_prompt_tokens: u32,
    // / Threshold as prompt/output ratio (5.26x with S21 figures).
    pub gpu_threshold_ratio: f64,
    pub reason: String,
}

// / Decide CPU vs GPU for the local LLM with the measured figures.
///
/// El modelo de coste es `t = prompt/prefill_tps + output/decode_tps`.
// / With the S21 figures, the GPU wins when the prompt is more than
/// `5.26x` la salida (prefill 2x más rápido, decode 2x más lento).
// / In the SEERE episodes (prompt ~200 tok, exit ~40 tok) **wins the
// /CPU**, which is why the default path is CPU.
pub fn llm_route_decision(prompt_tokens: u32, output_tokens: u32) -> RouteDecision {
    let p = prompt_tokens as f64;
    let o = output_tokens as f64;
    let est_cpu = (p / S21_CPU_PREFILL_TPS + o / S21_CPU_DECODE_TPS) * 1000.0;
    let est_gpu = (p / S21_GPU_PREFILL_TPS + o / S21_GPU_DECODE_TPS) * 1000.0;

    // Analytical threshold: GPU wins when
    //   p*(1/pp_gpu - 1/pp_cpu) > o*(1/dec_cpu - 1/dec_gpu)
    // es decir, cuando el prompt es más de `ratio` veces la salida.
    let a = (1.0 / S21_GPU_PREFILL_TPS - 1.0 / S21_CPU_PREFILL_TPS).abs();
    let b = (1.0 / S21_CPU_DECODE_TPS - 1.0 / S21_GPU_DECODE_TPS).abs();
    let ratio = if a > 0.0 { b / a } else { f64::MAX };
    // Minimum prompt for the given output (rounded up).
    let threshold = (ratio * output_tokens as f64).ceil().max(1.0) as u32;

    let gpu_preferred = (prompt_tokens as f64) > ratio * output_tokens as f64;
    RouteDecision {
        device: if gpu_preferred { "gpu".into() } else { "cpu".into() },
        prompt_tokens,
        output_tokens,
        est_cpu_ms: (est_cpu * 10.0).round() / 10.0,
        est_gpu_ms: (est_gpu * 10.0).round() / 10.0,
        gpu_preferred,
        gpu_threshold_prompt_tokens: threshold,
        gpu_threshold_ratio: (ratio * 100.0).round() / 100.0,
        reason: format!(
            "medido en Galaxy S21 (Exynos 2100): CPU {:.0} tok/s prefill / {:.1} decode;              GPU Vulkan {:.0} / {:.1}. La GPU gana cuando el prompt supera {:.1}x la salida              (umbral {} tok). Episodio SEERE típico: 200 tok de prompt y 40 de salida -> CPU.",
            S21_CPU_PREFILL_TPS,
            S21_CPU_DECODE_TPS,
            S21_GPU_PREFILL_TPS,
            S21_GPU_DECODE_TPS,
            b / a,
            threshold
        ),
    }
}

# [cfg(test)]
mod unit {
    use super::*;

    # [test]
    fn ninguna_regla_promete_npu_para_llm() {
        let p = policy();
        let llm_npu = p
            .rules
            .iter()
            .find(|r| r.workload == "llm-on-npu")
            .expect("debe existir la regla llm-on-npu");
        assert_eq!(llm_npu.device, "none");
        assert!(!llm_npu.implemented);
    }

    # [test]
    fn la_ruta_por_defecto_es_cpu_para_episodios_cortos() {
        // Typical SEERE episode (207 prompt tok, 40 output): CPU wins,
        // but by LITTLE (≈2.63 s vs ≈2.64 s: technical tie).  The defect
        // It's always the CPU because the decoding in Mali is twice as slow.
        let d = llm_route_decision(207, 40);
        assert_eq!(d.device, "cpu");
        assert!(!d.gpu_preferred);
        assert!(d.est_cpu_ms <= d.est_gpu_ms * 1.02, "la CPU no debe perder");
        assert!(
            (d.est_cpu_ms - d.est_gpu_ms).abs() < 100.0,
            "con prompt corto la diferencia CPU/GPU es un empate técnico"
        );
    }

    # [test]
    fn la_gpu_gana_con_contexto_largo() {
        // Long context and short output: GPU (prefill) wins.
        let d = llm_route_decision(2000, 40);
        assert!(d.gpu_preferred);
        assert_eq!(d.device, "gpu");
        assert!(d.est_gpu_ms < d.est_cpu_ms);
    }

    # [test]
    fn el_umbral_es_coherente_con_las_medidas() {
        // prompt == salida -> claramente CPU (el decode es 2x mas lento en GPU).
        let d = llm_route_decision(100, 100);
        assert!(!d.gpu_preferred);
        // The threshold is a prompt/output RATIO (5.26x), not an absolute number.
        assert!(
            (d.gpu_threshold_ratio - 5.26).abs() < 0.2,
            "ratio={}",
            d.gpu_threshold_ratio
        );
        assert_eq!(d.gpu_threshold_prompt_tokens, 526);
        // With the long output, the GPU does win.
        let g = llm_route_decision(2000, 100);
        assert!(g.gpu_preferred);
    }

    # [test]
    fn vision_si_declara_npu_implementado() {
        let p = policy();
        let v = p
            .rules
            .iter()
            .find(|r| r.workload == "vision-edge-detection")
            .unwrap();
        assert_eq!(v.device, "npu");
        assert!(v.implemented);
    }
}

// ============================================================================
// MEASURED (2026-12-05, the phone SM-G998B): what this device REALLY has
// ============================================================================
//
// The three accelerators, measured on the phone (the commands are in REPORT.md):
//
// * CPU - the only one that works: llama.cpp with KleidiAI and dotprod.
// * GPU - llama.cpp DOES load its Vulkan and OpenCL backends, but the Vulkan
// one prints "No devices found" and the OpenCL one "platform IDs not
// available": this device has NO ICD registered (/etc/vulkan/icd.d and
// /etc/OpenCL/vendors do not exist), so NOT ONE layer can be offloaded.
// The flag "-ngl N" is a no-op here; the GPU is reachable only through GLES.
// * NPU - alive (the Eden HAL service runs, /dev/vertex10 is there, NCP
// version 24) but UNREACHABLE for the LLM: the NNAPI NDK library
// (/system/lib64/libneuralnetworks.so) is NOT on this device, llama.cpp
// has no Exynos backend, and the Eden operator board gives the NPU bit
// only to SOFTMAX, TRANSPOSE and LAYER_NORM_LSTM - NOT to
// FULLY_CONNECTED (the matrix of the weights), ADD or MUL.
//
// So the hybrid that is REAL today is the CPU (the LLM) plus the NPU (the
// vision, so it does not compete for the big cores).  The GPU joins the day
// the device has a Vulkan ICD; the policy below already knows how to use it.

use std::path::Path;

// / The accelerators that the engine found at runtime, and what they can do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Aceleradores {
    // / The CPU: always there, it is the engine.
    pub cpu: bool,
    // / A GPU backend that llama.cpp can REALLY use.
    pub gpu: bool,
    /// Which GPU backend: "vulkan", "opencl" or "" (none).
    pub gpu_backend: String,
    // / The NPU is reachable (NNAPI with the library, or the Eden runtime).
    pub npu: bool,
    // / The NPU can run the LLM. Today: never (measured).
    pub npu_para_llm: bool,
}

// / The path of the NNAPI NDK library (the public Android API).
pub const NNAPI_LIB: &str = "system/lib64/libneuralnetworks.so";
// / The path of the Eden NPU user driver (the vendor route to /dev/vertex10).
pub const EDEN_NPU_LIB: &str = "vendor/lib64/libeden_ud_npu.so";

// / Is there an ICD (a driver manifest) in this folder?
fn hay_icd(p: &Path) -> bool {
    let Ok(entradas) = std::fs::read_dir(p) else {
        return false;
    };
    entradas.flatten().any(|e| e.path().is_file())
}

// / The accelerators of this device, as measured (the paths are relative to
// / "base", so the reader can be tested with a FAKE tree).
pub fn detectar_en(base: &Path) -> Aceleradores {
    let vulkan =
        hay_icd(&base.join("etc/vulkan/icd.d")) || hay_icd(&base.join("vendor/etc/vulkan/icd.d"));
    let opencl = hay_icd(&base.join("etc/OpenCL/vendors"))
        || hay_icd(&base.join("vendor/etc/OpenCL/vendors"));
    let nnapi = base.join(NNAPI_LIB).is_file();
    let eden = base.join(EDEN_NPU_LIB).is_file();

    let (gpu, gpu_backend) = if vulkan {
        (true, "vulkan".to_string())
    } else if opencl {
        (true, "opencl".to_string())
    } else {
        (false, String::new())
    };

    Aceleradores {
        cpu: true,
        gpu,
        gpu_backend,
        // The NPU is reachable if the NNAPI library is there OR the Eden
        // driver is: the HAL service compiles the model on the device.
        npu: nnapi || eden,
        // Measured (2026-12-05): the Eden board does NOT give the NPU bit to
        // FULLY_CONNECTED, there is no attention op and there are no dynamic
        // shapes: a decoder cannot run on this NPU.
        npu_para_llm: false,
    }
}

// / The accelerators of this device (the real one).
pub fn detectar() -> Aceleradores {
    detectar_en(Path::new("/"))
}

// / The state that decides the plan of the engine.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EstadoPlan {
    // / What the device has.
    pub aceleradores: Aceleradores,
    // / The layers of the model (0 = unknown).
    pub capas_totales: u32,
    // / The size of the model in bytes (0 = unknown).
    pub modelo_bytes: u64,
    // / The tokens of the prompt of the episode.
    pub prompt_tokens: u32,
    // / The tokens of the answer.
    pub output_tokens: u32,
    // / The hottest zone of the system, in Celsius.
    pub temp_cpu_c: Option<f32>,
    // / The temperature of the battery, in Celsius.
    pub temp_bat_c: Option<f32>,
    // / The battery, in percent.
    pub bateria_pct: Option<u8>,
    // / Whether the phone is charging.
    pub cargando: bool,
    // / The free RAM, in MB.
    pub ram_libre_mb: Option<u32>,
}

// / The plan of the engine: which backend, how many layers, how many threads.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// "cpu", "vulkan" or "opencl".
    pub backend: String,
    // / The layers that go to the GPU (the flag "-ngl").
    pub capas_gpu: u32,
    // /The threads (the flag "-t").
    pub hilos: u32,
    // / The context (the flag "-c").
    pub contexto: u32,
    // / The type of the K cache (the flag "--cache-type-k").
    pub cache_k: String,
    // / The type of the V cache (the flag "--cache-type-v").
    pub cache_v: String,
    // / the flash attention is asked for (the flag "--whetherflash-attn").
    pub flash_attn: bool,
    // / The reason, in one line (the user reads it).
    pub motivo: String,
}

// / The temperature of the system at which the GPU is NOT used.
///
// / MEASURED (2026-12-05, the phone): the big cluster was at 66 C with the
// / engine busy and the G3D zone at 62 C. A GPU that is already hot costs
// / more heat than it saves.
pub const TEMP_GPU_MAX_C: f32 = 55.0;
// / The free RAM that the engine keeps for the KV cache, the compute buffers
// / and the OS (in MB).
pub const RAM_RESERVA_MB: u32 = 512;
// / The layers below which the GPU is not worth it: the transfer of the
// / tensors between the two accelerators costs more than it saves.
pub const CAPAS_GPU_MINIMAS: u32 = 4;
// / The temperature above which the engine uses fewer threads.
pub const TEMP_HILOS_C: f32 = 50.0;
// / The free RAM below which the KV cache is quantized to 8 bits.
pub const RAM_CUANTIZABLE_MB: u32 = 1400;
// / The free RAM below which the context is halved.
pub const RAM_CONTEXTO_MB: u32 = 1000;
// / The temperature of the battery at which the GPU is NOT used.
pub const TEMP_BAT_MAX_C: f32 = 45.0;

// / The threads of the engine for this state of the phone.
///
// / MEASURED (2026-12-05, the phone): 4 threads (the big cluster: 1 Cortex-X1
// / plus 3 Cortex-A78) is the fastest; more threads than big cores are
// / slower because of the big.LITTLE barrier.
fn hilos_para(e: &EstadoPlan) -> u32 {
    match e.temp_cpu_c {
        Some(t) if t >= 58.0 => 2,
        Some(t) if t >= TEMP_HILOS_C => 3,
        _ => 4,
    }
}

// / The context of the engine for this state of the phone.
fn contexto_para(e: &EstadoPlan) -> u32 {
    let ram = e.ram_libre_mb.unwrap_or(0);
    match e.temp_cpu_c {
        Some(t) if t >= 58.0 => 1024,
        _ => {
            if ram >= 1800 {
                4096
            } else if ram >= RAM_CONTEXTO_MB {
                2048
            } else {
                1024
            }
        }
    }
}

// / The type of the KV cache for this state of the phone.
///
// / MEASURED: the KV cache of Qwen3-0.6B at a context of 4096 is about 115 MB
// / in f16 and about 57 MB in q8_0.  When the RAM is tight, half of it is
// / half of the phone.
fn cache_para(e: &EstadoPlan) -> String {
    if e.ram_libre_mb.unwrap_or(0) < RAM_CUANTIZABLE_MB {
        "q8_0".to_string()
    } else {
        "f16".to_string()
    }
}

// / You decide the plan of the engine: the backend, the layers of the GPU, the
// /threads, the context and the KV cache.
///
// / The rules, in order:
///
// / 1. Without a GPU backend that llama.cpp can use, everything is CPU.
// / 2. With a GPU, it is only worth it when the episode is PREFILL-heavy:
// / the GPU doubles the prefill and halves the decode (measured on this
// / Galaxy S21), so it wins only when the prompt is much longer than the
///    answer.
// / 3. The GPU is not used when the phone is hot or the battery is low and
// / discharging: the GPU costs heat and RAM, and the decode is what it pays.
// / 4. The layers that go to the GPU are the ones that fit in the RAM that is
// / left, minus one: the output layer and the samples stay on the CPU.
pub fn plan_llm(e: &EstadoPlan) -> Plan {
    let base = Plan {
        backend: "cpu".to_string(),
        capas_gpu: 0,
        hilos: hilos_para(e),
        contexto: contexto_para(e),
        cache_k: cache_para(e),
        cache_v: cache_para(e),
        flash_attn: true,
        motivo: String::new(),
    };

    if !e.aceleradores.gpu {
        let mut p = base;
        p.motivo = format!(
            "no GPU backend that llama.cpp can use (measured on this device: the Vulkan backend finds no device and the OpenCL one has no platform): the LLM runs on the CPU with {} threads and a context of {}",
            p.hilos, p.contexto
        );
        return p;
    }

    // 2) The GPU only pays on a prefill-heavy episode.
    let ratio = s21_gpu_threshold_ratio();
    let prefill_dominante = (e.prompt_tokens as f64) > ratio * (e.output_tokens as f64);
    if !prefill_dominante {
        let mut p = base;
        p.motivo = format!(
            "the episode is decode-bound ({} tokens of prompt, {} of answer): on this GPU the decode is half as fast, so the CPU keeps the model",
            e.prompt_tokens, e.output_tokens
        );
        return p;
    }

    // 3) Not when the phone is hot or about to die.
    if let Some(t) = e.temp_cpu_c {
        if t >= TEMP_GPU_MAX_C {
            let mut p = base;
            p.motivo = format!(
                "the system is at {:.0} C: the GPU would add heat to a phone that is already hot",
                t
            );
            return p;
        }
    }
    if let Some(t) = e.temp_bat_c {
        if t >= TEMP_BAT_MAX_C {
            let mut p = base;
            p.motivo = format!(
                "the battery is at {:.0} C: the GPU would add heat to a phone that is already hot",
                t
            );
            return p;
        }
    }
    if !e.cargando && e.bateria_pct.unwrap_or(100) < 35 {
        let mut p = base;
        p.motivo = format!(
            "the battery is at {}% and it is discharging: the GPU would drain the phone",
            e.bateria_pct.unwrap_or(0)
        );
        return p;
    }

    // 4) How many layers fit in the RAM that is left.
    let capas_max = e.capas_totales.saturating_sub(1);
    let presupuesto = e.ram_libre_mb.unwrap_or(0).saturating_sub(RAM_RESERVA_MB);
    let bytes_por_capa = if e.capas_totales > 0 {
        e.modelo_bytes / e.capas_totales as u64
    } else {
        0
    };
    let capas_por_ram = if bytes_por_capa > 0 {
        ((presupuesto as u64) * 1024 * 1024) / bytes_por_capa
    } else {
        0
    };
    let capas = capas_max.min(capas_por_ram as u32).min(e.capas_totales);
    if capas < CAPAS_GPU_MINIMAS || e.capas_totales == 0 {
        let mut p = base;
        p.motivo = format!(
            "only {} of the {} layers of the model fit in the {} MB of RAM that are left: the transfer of the tensors would cost more than it saves",
            capas, e.capas_totales, presupuesto
        );
        return p;
    }

    Plan {
        backend: e.aceleradores.gpu_backend.clone(),
        capas_gpu: capas,
        hilos: hilos_para(e),
        contexto: contexto_para(e),
        cache_k: cache_para(e),
        cache_v: cache_para(e),
        flash_attn: true,
        motivo: format!(
            "prefill-heavy episode ({} tokens of prompt, {} of answer): {} of the {} layers go to the {} GPU and the rest, with the sampling, stay on the CPU",
            e.prompt_tokens, e.output_tokens, capas, e.capas_totales, e.aceleradores.gpu_backend
        ),
    }
}

// / The tokens of the prompt of a typical episode of the agent.
///
// / MEASURED (2026-12-04, the phone): the prompt of SEERE is 187-207 tokens
// / and the answer 40-64.  This is the shape that the engine is started for
// / (the supervisor does not know the episode before the engine is up).
pub const PROMPT_TIPICO: u32 = 200;
// / The tokens of the answer of a typical episode of the agent.
pub const OUTPUT_TIPICO: u32 = 48;

// / The ratio of prompt to answer above which the GPU wins (with the measured
// / numbers of the Galaxy S21).
pub fn s21_gpu_threshold_ratio() -> f64 {
    let a = (1.0 / S21_GPU_PREFILL_TPS - 1.0 / S21_CPU_PREFILL_TPS).abs();
    let b = (1.0 / S21_CPU_DECODE_TPS - 1.0 / S21_GPU_DECODE_TPS).abs();
    if a > 0.0 {
        b / a
    } else {
        f64::MAX
    }
}

// ============================================================================
// The GGUF: how many layers the model has (the policy needs it for the RAM)
// ============================================================================

// / The metadata of a GGUF that the policy needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GgufInfo {
    // / The architecture ("qwen3", "llama", ...).
    pub arquitectura: String,
    // / The number of layers of the model.
    pub capas: u32,
}

// / A reader of the bytes of a GGUF header.
struct Lector<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Lector<'a> {
    fn nuevo(b: &'a [u8]) -> Self {
        Lector { b, i: 0 }
    }
    fn u32(&mut self) -> Option<u32> {
        let r = self.b.get(self.i..self.i + 4)?;
        self.i += 4;
        Some(u32::from_le_bytes([r[0], r[1], r[2], r[3]]))
    }
    fn u64(&mut self) -> Option<u64> {
        let r = self.b.get(self.i..self.i + 8)?;
        self.i += 8;
        Some(u64::from_le_bytes([
            r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7],
        ]))
    }
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let r = self.b.get(self.i..self.i + n)?;
        self.i += n;
        Some(r)
    }
    fn cadena(&mut self) -> Option<String> {
        let n = self.u64()? as usize;
        let b = self.bytes(n)?;
        Some(String::from_utf8_lossy(b).to_string())
    }
    // / Skips a value of this type (None when the type is unknown).
    fn valor_omitir(&mut self, tipo: u32) -> Option<()> {
        match tipo {
            0 | 1 => {
                self.bytes(1)?;
            }
            2 | 3 => {
                self.bytes(2)?;
            }
            4 | 5 | 7 => {
                self.bytes(4)?;
            }
            6 => {
                self.bytes(4)?;
            }
            8 => {
                self.cadena()?;
            }
            9 => {
                // An array: the type of the elements and the count.
                let et = self.u32()?;
                let n = self.u64()? as usize;
                for _ in 0..n {
                    self.valor_omitir(et)?;
                }
            }
            10 | 11 | 12 => {
                self.bytes(8)?;
            }
            _ => return None,
        }
        Some(())
    }
}

// / The value of a GGUF metadata key, when it is an integer.
fn valor_entero(cuerpo: &[u8], tipo: u32) -> Option<u64> {
    let mut l = Lector::nuevo(cuerpo);
    match tipo {
        0 | 1 => Some(l.bytes(1)?[0] as u64),
        2 | 3 => {
            let r = l.bytes(2)?;
            Some(u16::from_le_bytes([r[0], r[1]]) as u64)
        }
        4 | 5 => Some(l.u32()? as u64),
        10 | 11 => l.u64(),
        _ => None,
    }
}

// / Reads the architecture and the number of layers of a GGUF file.
///
// / The GGUF header is: the magic, the version, the number of tensors, the
// / number of metadata pairs and the pairs themselves.
pub fn leer_gguf(p: &Path) -> Option<GgufInfo> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).ok()?;
    let mut buf = Vec::with_capacity(4 * 1024 * 1024);
    f.read_to_end(&mut buf).ok()?;
    let cab = &buf[..];
    let mut l = Lector::nuevo(cab);
    if l.u32()? != 0x4655_4747 {
        return None; // not a GGUF
    }
    let _version = l.u32()?;
    let _tensores = l.u64()?;
    let claves = l.u64()? as usize;
    let mut arquitectura = String::new();
    let mut capas = 0u32;
    for _ in 0..claves {
        let key = l.cadena()?;
        let tipo = l.u32()?;
        let inicio = l.i;
        if key == "general.architecture" && tipo == 8 {
            arquitectura = l.cadena()?;
            continue;
        }
        // The number of layers is "<architecture>.block_count".
        if key == format!("{}.block_count", arquitectura) && tipo != 8 {
            if let Some(cuerpo) = cab.get(inicio..) {
                if let Some(v) = valor_entero(cuerpo, tipo) {
                    capas = v as u32;
                }
            }
        }
        // Skip the value to read the next pair.
        l.i = inicio;
        l.valor_omitir(tipo)?;
    }
    if arquitectura.is_empty() {
        return None;
    }
    Some(GgufInfo {
        arquitectura,
        capas,
    })
}

// / The size of a file in bytes (0 when it cannot be read).
pub fn tamano(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

# [cfg(test)]
mod plan_tests {
    use super::*;

    // / A fake tree of the device (the reader is tested with it).
    fn arbol(base: &Path, vulkan: bool, opencl: bool, nnapi: bool, eden: bool) {
        let _ = std::fs::remove_dir_all(base);
        if vulkan {
            std::fs::create_dir_all(base.join("etc/vulkan/icd.d")).unwrap();
            std::fs::write(base.join("etc/vulkan/icd.d/mali.json"), "{}").unwrap();
        }
        if opencl {
            std::fs::create_dir_all(base.join("etc/OpenCL/vendors")).unwrap();
            std::fs::write(
                base.join("etc/OpenCL/vendors/samsung.icd"),
                "libOpenCL.so.1",
            )
            .unwrap();
        }
        if nnapi {
            std::fs::create_dir_all(base.join("system/lib64")).unwrap();
            std::fs::write(base.join("system/lib64/libneuralnetworks.so"), "x").unwrap();
        }
        if eden {
            std::fs::create_dir_all(base.join("vendor/lib64")).unwrap();
            std::fs::write(base.join("vendor/lib64/libeden_ud_npu.so"), "x").unwrap();
        }
    }

    fn tmp(nombre: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("md-plan-{}-{}", nombre, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    # [test]
    fn sin_icd_no_hay_gpu_que_llama_cpp_pueda_usar() {
        // MEASURED (2026-12-05, the phone SM-G998B): this device has NO ICD
        // registered, so the Vulkan backend finds no device and the OpenCL
        // one has no platform.
        let d = tmp("nogpu");
        arbol(&d, false, false, false, true);
        let a = detectar_en(&d);
        assert!(!a.gpu, "without an ICD there is no GPU for llama.cpp");
        assert_eq!(a.gpu_backend, "");
        // The NPU IS there (the Eden driver), but it cannot run the LLM.
        assert!(a.npu, "the Eden NPU driver is there");
        assert!(!a.npu_para_llm, "the NPU cannot run a decoder");
        let _ = std::fs::remove_dir_all(&d);
    }

    # [test]
    fn con_un_icd_de_vulkan_la_gpu_aparece() {
        let d = tmp("vulkan");
        arbol(&d, true, false, false, false);
        let a = detectar_en(&d);
        assert!(a.gpu);
        assert_eq!(a.gpu_backend, "vulkan");
        let _ = std::fs::remove_dir_all(&d);
    }

    # [test]
    fn con_un_icd_de_opencl_la_gpu_aparece_como_opencl() {
        let d = tmp("opencl");
        arbol(&d, false, true, false, false);
        let a = detectar_en(&d);
        assert!(a.gpu);
        assert_eq!(a.gpu_backend, "opencl");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn estado(gpu: bool) -> EstadoPlan {
        EstadoPlan {
            aceleradores: Aceleradores {
                cpu: true,
                gpu,
                gpu_backend: if gpu { "vulkan".into() } else { String::new() },
                npu: true,
                npu_para_llm: false,
            },
            capas_totales: 28,
            modelo_bytes: 396_705_472,
            prompt_tokens: 200,
            output_tokens: 48,
            temp_cpu_c: Some(42.0),
            temp_bat_c: Some(30.0),
            bateria_pct: Some(80),
            cargando: true,
            ram_libre_mb: Some(2_176),
        }
    }

    # [test]
    fn sin_gpu_el_plano_es_la_cpu_y_lo_dice() {
        let p = plan_llm(&estado(false));
        assert_eq!(p.backend, "cpu");
        assert_eq!(p.capas_gpu, 0);
        assert_eq!(p.hilos, 4);
        assert_eq!(p.contexto, 4096);
        assert!(p.motivo.contains("no GPU backend"), "{}", p.motivo);
    }

    # [test]
    fn con_gpu_y_un_episodio_de_decode_el_plano_es_la_cpu() {
        // MEASURED (S21): the GPU halves the decode, so a decode-bound
        // episode (200 tokens of prompt, 48 of answer) stays on the CPU.
        let mut e = estado(true);
        e.prompt_tokens = 200;
        e.output_tokens = 48;
        let p = plan_llm(&e);
        assert_eq!(p.backend, "cpu", "{}", p.motivo);
        assert_eq!(p.capas_gpu, 0);
        assert!(p.motivo.contains("decode-bound"), "{}", p.motivo);
    }

    # [test]
    fn con_gpu_y_un_episodio_de_prefill_el_plano_manda_capas_a_la_gpu() {
        // A long prompt and a short answer: the prefill is what pays.
        let mut e = estado(true);
        e.prompt_tokens = 4_000;
        e.output_tokens = 48;
        let p = plan_llm(&e);
        assert_eq!(p.backend, "vulkan", "{}", p.motivo);
        assert!(p.capas_gpu > 0, "{}", p.motivo);
        // The output layer and the samples stay on the CPU.
        assert!(p.capas_gpu <= e.capas_totales - 1);
        assert!(p.motivo.contains("GPU"), "{}", p.motivo);
    }

    # [test]
    fn la_gpu_no_se_usa_con_el_movil_caliente() {
        // MEASURED (2026-12-05): the big cluster was at 66 C.
        let mut e = estado(true);
        e.prompt_tokens = 4_000;
        e.temp_cpu_c = Some(66.0);
        let p = plan_llm(&e);
        assert_eq!(p.backend, "cpu", "{}", p.motivo);
        assert!(p.motivo.contains("C"), "{}", p.motivo);
    }

    # [test]
    fn la_gpu_no_se_usa_con_la_bateria_baja_sin_cargador() {
        let mut e = estado(true);
        e.prompt_tokens = 4_000;
        e.cargando = false;
        e.bateria_pct = Some(28);
        let p = plan_llm(&e);
        assert_eq!(p.backend, "cpu", "{}", p.motivo);
        assert!(p.motivo.contains("battery"), "{}", p.motivo);
    }

    # [test]
    fn las_capas_de_la_gpu_caben_en_la_ram_que_queda() {
        // 2 GB of free RAM and a 397 MB model: the budget is 2 GB - 512 MB.
        let mut e = estado(true);
        e.prompt_tokens = 4_000;
        e.ram_libre_mb = Some(2_000);
        let p = plan_llm(&e);
        let bytes_por_capa = e.modelo_bytes / e.capas_totales as u64;
        let presupuesto = ((2_000u64 - RAM_RESERVA_MB as u64) * 1024 * 1024) / bytes_por_capa;
        assert!(
            p.capas_gpu as u64 <= presupuesto,
            "{} capas > {} que caben",
            p.capas_gpu,
            presupuesto
        );
    }

    # [test]
    fn con_poca_ram_la_gpu_solo_toma_las_capas_que_caben() {
        // 600 MB of free RAM: the budget is 600 - 512 = 88 MB, and a layer of
        // Qwen3-0.6B is about 13.5 MB, so 6 layers fit and the other 22 stay
        // on the CPU.
        let mut e = estado(true);
        e.prompt_tokens = 4_000;
        e.ram_libre_mb = Some(600);
        let p = plan_llm(&e);
        assert_eq!(p.backend, "vulkan", "{}", p.motivo);
        assert_eq!(p.capas_gpu, 6, "{}", p.motivo);
        assert!(p.capas_gpu < e.capas_totales - 1, "the CPU keeps the head");
    }

    # [test]
    fn sin_ram_la_gpu_no_compensa() {
        let mut e = estado(true);
        e.prompt_tokens = 4_000;
        e.ram_libre_mb = Some(300);
        let p = plan_llm(&e);
        assert_eq!(p.backend, "cpu", "{}", p.motivo);
        assert_eq!(p.capas_gpu, 0);
    }

    # [test]
    fn el_calor_reduce_los_hilos_y_el_contexto() {
        let mut e = estado(false);
        e.temp_cpu_c = Some(59.0);
        let p = plan_llm(&e);
        assert_eq!(p.hilos, 2, "the phone is hot: fewer threads");
        assert_eq!(p.contexto, 1024, "the phone is hot: a smaller context");
        e.temp_cpu_c = Some(52.0);
        let p = plan_llm(&e);
        assert_eq!(p.hilos, 3);
    }

    # [test]
    fn con_poca_ram_el_cache_se_cuantiza_y_el_contexto_baja() {
        let mut e = estado(false);
        e.ram_libre_mb = Some(1_200);
        let p = plan_llm(&e);
        assert_eq!(p.cache_k, "q8_0", "with no RAM the KV cache is 8 bits");
        assert_eq!(p.cache_v, "q8_0");
        assert_eq!(p.contexto, 2048);
        e.ram_libre_mb = Some(2_500);
        let p = plan_llm(&e);
        assert_eq!(p.cache_k, "f16");
        assert_eq!(p.contexto, 4096);
    }

    # [test]
    fn la_lectura_del_gguf_dice_la_arquitectura_y_las_capas() {
        // A synthetic GGUF: the magic, the version, the tensors, the keys.
        let mut b: Vec<u8> = Vec::new();
        b.extend_from_slice(&0x4655_4747u32.to_le_bytes()); // "GGUF"
        b.extend_from_slice(&3u32.to_le_bytes()); // the version
        b.extend_from_slice(&0u64.to_le_bytes()); // the tensors
        b.extend_from_slice(&2u64.to_le_bytes()); // the keys
                                                  // "general.architecture" = "qwen3"
        let k = b"general.architecture";
        b.extend_from_slice(&(k.len() as u64).to_le_bytes());
        b.extend_from_slice(k);
        b.extend_from_slice(&8u32.to_le_bytes()); // a string
        let v = b"qwen3";
        b.extend_from_slice(&(v.len() as u64).to_le_bytes());
        b.extend_from_slice(v);
        // "qwen3.block_count" = 28
        let k = b"qwen3.block_count";
        b.extend_from_slice(&(k.len() as u64).to_le_bytes());
        b.extend_from_slice(k);
        b.extend_from_slice(&4u32.to_le_bytes()); // an u32
        b.extend_from_slice(&28u32.to_le_bytes());

        let d = tmp("gguf");
        let f = d.join("modelo.gguf");
        std::fs::write(&f, &b).unwrap();
        let info = leer_gguf(&f).expect("the GGUF must be read");
        assert_eq!(info.arquitectura, "qwen3");
        assert_eq!(info.capas, 28);
        assert_eq!(tamano(&f), b.len() as u64);
        let _ = std::fs::remove_dir_all(&d);
    }

    # [test]
    fn un_fichero_que_no_es_gguf_no_inventa_capas() {
        let d = tmp("noguf");
        let f = d.join("modelo.bin");
        std::fs::write(&f, b"not a gguf at all").unwrap();
        assert!(leer_gguf(&f).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
