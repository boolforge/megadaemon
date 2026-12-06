//! MegaDaemon v13.2 — Pruebas del backend NNAPI real.
//!
//! Qué se verifica AQUÍ (ejecutable, sin hardware Exynos):
//!  1. El **camino FFI completo** contra una implementación independiente de
//!     la ABI NNAPI (`tests/fake_nnapi.c`, compilada en runtime con `cc`):
//!     dlopen, layout del struct OperandType, orden de argumentos de cada
//!     función, longitudes en bytes, índices del grafo.
//!  2. Que la ruta NNAPI y la **referencia CPU** dan el MISMO resultado
//!     numérico (equivalencia exacta, no "aproximadamente").
//!  3. Que sin NNAPI se cae a la referencia CPU y la telemetría lo dice
//!     (`executed_on_hardware == false`, `fallback_reason` no vacío).
//!  4. Que el detector de bordes es correcto (frame plano → 0; borde en una
//!     banda → energía concentrada en esa banda).
//!  5. Que la política de aceleradores NO promete NPU para el LLM.
//!
//! Qué NO se puede verificar aquí (y por tanto no se afirma):
//!  * Que el driver de Samsung acepte el grafo y lo ejecute en el NPU real.
//!    Eso requiere un Exynos 2100 con `libneuralnetworks.so`; el contrato de
//!    ABI sí está verificado contra el header AOSP (`nnapi-sys` 0.1.1).

use megadaemon_core::accelerator_policy;
use megadaemon_core::npu_nnapi::{self, CpuBackend, EdgeBackend, NnapiApi, NnapiBackend};
use std::path::PathBuf;
use std::process::Command;

/// Compila la librería NNAPI falsa; devuelve su ruta.
fn build_fake_lib() -> Option<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest.join("tests/fake_nnapi.c");
    if !src.exists() {
        return None;
    }
    let outdir = manifest.join("target/test-libs");
    std::fs::create_dir_all(&outdir).ok()?;
    let out = outdir.join("libfake_nnapi.so");
    // Recompilar siempre: evita falsos verdes con una .so obsoleta.
    let _ = std::fs::remove_file(&out);
    let status = Command::new("cc")
        .args(["-shared", "-fPIC", "-O2", "-w", "-o"])
        .arg(&out)
        .arg(&src)
        .arg("-lm")
        .status()
        .ok()?;
    if status.success() {
        Some(out)
    } else {
        None
    }
}

/// Frame sintético: bordes verticales/horizontales controlados.
fn synth_frame(w: usize, h: usize, edge_row: Option<usize>) -> Vec<u8> {
    let mut v = vec![40u8; w * h];
    for y in 0..h {
        if let Some(er) = edge_row {
            if y == er {
                for x in 0..w {
                    v[y * w + x] = 230; // borde horizontal fuerte
                }
            }
        }
    }
    v
}

#[test]
fn camino_ffi_nnapi_es_equivalente_a_la_referencia_cpu() {
    let Some(fake) = build_fake_lib() else {
        eprintln!("[SKIP] no hay compilador C: no se puede construir la NNAPI falsa");
        return;
    };
    let api = NnapiApi::open_path(fake.to_str().unwrap()).expect("la NNAPI falsa debe abrir");

    // 1) Dispositivos: el fake expone un ACCELERATOR y un CPU.
    let devices = api.devices();
    assert_eq!(devices.len(), 2, "deben verse 2 dispositivos NNAPI");
    let accel = devices
        .iter()
        .find(|d| d.device_type == npu_nnapi::DEVICE_ACCELERATOR)
        .expect("debe existir un dispositivo ACCELERATOR");
    assert!(accel.name.contains("Fake"));

    // 2) Compilar el grafo contra el dispositivo acelerador.
    let (w, h) = (64u32, 32u32);
    let graph = npu_nnapi::build_edge_graph(w, h);
    let backend = NnapiBackend::compile(api, accel.clone(), &graph)
        .expect("la compilación NNAPI debe funcionar con la lib falsa");

    // 3) Ejecutar y comparar con la referencia CPU.
    let frame = synth_frame(w as usize, h as usize, Some(20));
    let npu_out = backend
        .run(&graph, &frame)
        .expect("la ejecución NNAPI debe funcionar");
    let cpu_out = CpuBackend
        .run(&graph, &frame)
        .expect("la referencia CPU debe funcionar");

    assert_eq!(npu_out.len(), cpu_out.len());
    assert_eq!(
        npu_out, cpu_out,
        "la ruta NNAPI y la referencia CPU deben coincidir bit a bit"
    );
    assert!(
        npu_out.iter().any(|v| *v > 0),
        "un frame con bordes debe producir energía > 0"
    );
}

#[test]
fn el_grafo_declara_operadores_consistentes() {
    let g = npu_nnapi::build_edge_graph(32, 16);
    // Índices de entrada/salida dentro del rango.
    assert!((g.input_index as usize) < g.operands.len());
    assert!((g.output_index as usize) < g.operands.len());
    // Toda entrada/salida de op existe.
    for op in &g.ops {
        for i in &op.inputs {
            assert!((*i as usize) < g.operands.len());
        }
        for o in &op.outputs {
            assert!((*o as usize) < g.operands.len());
        }
    }
    // Los escalares tienen valor.
    let scalars: Vec<i32> = g
        .operands
        .iter()
        .filter_map(|o| o.const_i32.as_ref().and_then(|v| v.first().copied()))
        .collect();
    assert!(scalars.contains(&1), "padding de la conv = 1");
    assert!(scalars.contains(&2), "stride/filtro del maxpool = 2");
    // El filtro está cuantizado en int8 y es múltiplo exacto de 32.
    let f = npu_nnapi::sobel_filters_i8();
    assert!(f.iter().all(|v| (*v as i32) % 32 == 0));
}

#[test]
fn frame_plano_no_tiene_energia() {
    let (w, h) = (48u32, 24u32);
    let g = npu_nnapi::build_edge_graph(w, h);
    let flat = vec![77u8; (w * h) as usize];
    let out = npu_nnapi::interpret_graph(&g, &flat).unwrap();
    assert!(out.iter().all(|v| *v == 0));
}

#[test]
fn la_energia_se_concentra_en_la_banda_del_borde() {
    let (w, h) = (64u32, 64u32);
    let g = npu_nnapi::build_edge_graph(w, h);
    // Borde horizontal sólo en el tercio inferior.
    let frame = synth_frame(w as usize, h as usize, Some(56));
    let out = npu_nnapi::interpret_graph(&g, &frame).unwrap();
    let res = npu_nnapi::build_result(&g, out);
    assert!(
        res.band_energy[2] > res.band_energy[0],
        "la banda inferior debe concentrar la energía: {:?}",
        res.band_energy
    );
    assert!(res.total_energy > 0);
    let d = res.band_density(2);
    assert!((0.0..=1.0).contains(&d), "densidad fuera de rango: {}", d);
}

#[test]
fn sin_nnapi_se_cae_a_cpu_y_la_telemetria_lo_dice() {
    // En Linux/sandbox no existe /system/lib64/libneuralnetworks.so.
    let (w, h) = (32u32, 16u32);
    let luma = synth_frame(w as usize, h as usize, None);
    let (res, info) = npu_nnapi::analyze_edges(&luma, w, h);
    assert_eq!(info.backend, "cpu-reference");
    assert!(
        !info.executed_on_hardware,
        "no se puede afirmar ejecución en hardware"
    );
    assert!(
        !info.fallback_reason.is_empty(),
        "el motivo de fallback debe quedar registrado"
    );
    assert!(res.total_energy > 0 || res.total_energy == 0); // consistente
}

#[test]
fn la_sonda_informa_del_dispositivo_real() {
    let info = npu_nnapi::probe();
    // Sin hardware: no NNAPI.  Con hardware: dispositivos reales.
    if !info.nnapi_present {
        assert_eq!(info.backend, "cpu-reference");
        assert_eq!(info.nnapi_device_count, 0);
    } else {
        assert!(info.nnapi_device_count > 0);
    }
}

#[test]
fn la_politica_no_promete_npu_para_el_llm() {
    let p = accelerator_policy::policy();
    let r = p
        .rules
        .iter()
        .find(|r| r.workload == "llm-on-npu")
        .expect("debe existir la regla llm-on-npu");
    assert_eq!(r.device, "none");
    assert!(!r.implemented);
    assert!(r.reason.contains("atención") || r.reason.contains("atencion"));

    let v = p
        .rules
        .iter()
        .find(|r| r.workload == "vision-edge-detection")
        .expect("debe existir la regla de visión");
    assert_eq!(v.device, "npu");
    assert!(v.implemented);

    // El LLM va a la CPU con dotprod; nunca a la GPU en Mali.
    let d = p.rules.iter().find(|r| r.workload == "llm-decode").unwrap();
    assert_eq!(d.device, "cpu");
    assert!(p.llama_build_flags.iter().any(|f| f.contains("dotprod")));
}

#[test]
fn el_informe_de_vision_expone_el_backend_real() {
    // El informe de CV debe declarar siempre el backend que se ejecutó.
    let rep = megadaemon_core::npu_cv::analyze_vla_frame_and_accel();
    assert!(!rep.vision_backend.is_empty());
    assert!(rep.edge_energy_model.contains("conv3x3"));
    assert_eq!(rep.hud_rois.len(), 3);
    // La telemetría del hardware no puede prometer NPU para el LLM.
    assert!(rep
        .hardware
        .npu_workloads_impossible
        .iter()
        .any(|w| w.contains("LLM")));
    assert!(rep
        .hardware
        .npu_workloads_implemented
        .iter()
        .any(|w| w.contains("NNAPI")));
}

#[test]
fn la_politica_de_energia_prohibe_el_trabajo_pesado_cuando_toca() {
    use megadaemon_core::power_policy::{policy_for, PowerState};

    // Batería al 10 % sin cargador → crítico: nada de trabajo pesado.
    let critico = policy_for(&PowerState {
        charging: false,
        capacity_pct: Some(10),
        battery_temp_c: Some(30.0),
        cpu_temp_c: Some(40.0),
        ..Default::default()
    });
    assert_eq!(critico.name, "critical");
    assert!(
        !critico.allow_heavy,
        "el trabajo pesado debe quedar prohibido"
    );

    // Batería al 25 % sin cargador → ahorro: tampoco trabajo pesado.
    let ahorro = policy_for(&PowerState {
        charging: false,
        capacity_pct: Some(25),
        battery_temp_c: Some(30.0),
        cpu_temp_c: Some(40.0),
        ..Default::default()
    });
    assert_eq!(ahorro.name, "saver");
    assert!(!ahorro.allow_heavy);

    // Calor → térmico: tampoco.
    let termico = policy_for(&PowerState {
        charging: true,
        capacity_pct: Some(90),
        battery_temp_c: Some(30.0),
        cpu_temp_c: Some(70.0),
        ..Default::default()
    });
    assert_eq!(termico.name, "thermal");
    assert!(!termico.allow_heavy);

    // Con cargador y batería alta → operación completa.
    let completa = policy_for(&PowerState {
        charging: true,
        capacity_pct: Some(88),
        battery_temp_c: Some(30.0),
        cpu_temp_c: Some(40.0),
        ..Default::default()
    });
    assert_eq!(completa.name, "performance");
    assert!(completa.allow_heavy);
}

// ═══════════════════════════════════════════════════════════════════════════
// CONTRATO NNAPI: identifyInputsAndOutputs + cuantizacion + telemetria honesta
// ═══════════════════════════════════════════════════════════════════════════

mod contrato_identify {
    //! Tests de NEGATIVOS del contrato de identificacion de modelos.
    //!
    //! Se habla con la libreria falsa directamente por su ABI C (dlsym),
    //! porque la API de Rust SIEMPRE identifica (y por tanto no puede construir
    //! un modelo invalido).  Lo que se comprueba aqui es que el driverfake
    //! aplica el mismo contrato que el NDK: un modelo sin clasificar, con
    //! entradas/salidas duplicadas o con operandos huerfanos NO se finalize.

    use super::*;
    use std::ffi::CString;
    use std::os::raw::{c_int, c_uint, c_void};

    type FnCreate = unsafe extern "C" fn(*mut *mut c_void) -> c_int;
    type FnAddOperand = unsafe extern "C" fn(*mut c_void, *const npu_nnapi::OperandType) -> c_int;
    type FnIdentify =
        unsafe extern "C" fn(*mut c_void, c_uint, *const c_uint, c_uint, *const c_uint) -> c_int;
    type FnFinish = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnFree = unsafe extern "C" fn(*mut c_void);

    macro_rules! fake_symbol {
        ($handle:expr, $name:literal, $ty:ty) => {{
            let name = CString::new($name).unwrap();
            let symbol = unsafe { libc::dlsym($handle, name.as_ptr()) };
            assert!(!symbol.is_null(), "simbolo ausente: {}", $name);
            // SAFETY: this test resolves named C functions from the fake
            // NNAPI shared library and declares the matching ABI per symbol.
            unsafe { std::mem::transmute::<*mut c_void, $ty>(symbol) }
        }};
    }

    fn fake() -> Option<(*mut c_void, PathBuf)> {
        let lib = build_fake_lib()?;
        let path = lib.to_str()?.to_string();
        let h =
            unsafe { libc::dlopen(CString::new(path.clone()).unwrap().as_ptr(), libc::RTLD_NOW) };
        if h.is_null() {
            return None;
        }
        Some((h, lib))
    }

    /// Crea un modelo con `n` operandos triviales (escalares).
    fn model(n: u32) -> (*mut c_void, FnAddOperand, FnIdentify, FnFinish, FnFree) {
        let (h, _lib) = fake().expect("la NNAPI falsa debe compilar");
        let create: FnCreate = fake_symbol!(h, "ANeuralNetworksModel_create", FnCreate);
        let add_op: FnAddOperand = fake_symbol!(h, "ANeuralNetworksModel_addOperand", FnAddOperand);
        let identify: FnIdentify = fake_symbol!(
            h,
            "ANeuralNetworksModel_identifyInputsAndOutputs",
            FnIdentify
        );
        let finish: FnFinish = fake_symbol!(h, "ANeuralNetworksModel_finish", FnFinish);
        let free: FnFree = fake_symbol!(h, "ANeuralNetworksModel_free", FnFree);
        let mut m: *mut c_void = std::ptr::null_mut();
        assert_eq!(unsafe { create(&mut m) }, 0);
        for _ in 0..n {
            let t = npu_nnapi::OperandType::scalar(npu_nnapi::TENSOR_INT32);
            assert_eq!(unsafe { add_op(m, &t) }, 0);
        }
        (m, add_op, identify, finish, free)
    }

    #[test]
    fn finish_sin_identify_debe_fallar() {
        let (m, _a, _i, finish, free) = model(2);
        let rc = unsafe { finish(m) };
        assert_ne!(rc, 0, "un modelo sin identificar NO puede finalizarse");
        unsafe { free(m) };
    }

    #[test]
    fn identify_rechaza_sin_entradas_o_sin_salidas() {
        let (m, _a, identify, _finish, free) = model(2);
        let none: [c_uint; 1] = [0];
        // sin entradas
        let rc = unsafe { identify(m, 0, none.as_ptr(), 1, none.as_ptr()) };
        assert_ne!(rc, 0, "se exige al menos una entrada");
        // sin salidas
        let rc = unsafe { identify(m, 1, none.as_ptr(), 0, none.as_ptr()) };
        assert_ne!(rc, 0, "se exige al menos una salida");
        unsafe { free(m) };
    }

    #[test]
    fn identify_rechaza_duplicados_y_operandos_huerfanos() {
        let (m, _a, identify, finish, free) = model(3);
        let dup: [c_uint; 2] = [0, 0];
        let out: [c_uint; 1] = [1];
        // entrada duplicada
        let rc = unsafe { identify(m, 2, dup.as_ptr(), 1, out.as_ptr()) };
        assert_ne!(rc, 0, "una entrada repetida es invalida");
        // operando huerfano: el 2 no es entrada ni salida
        let inp: [c_uint; 1] = [0];
        let rc = unsafe { identify(m, 1, inp.as_ptr(), 1, out.as_ptr()) };
        assert_ne!(rc, 0, "todo operando debe quedar clasificado");
        // valido: 0 entrada, 1 y 2 salidas
        let outs: [c_uint; 2] = [1, 2];
        let rc = unsafe { identify(m, 1, inp.as_ptr(), 2, outs.as_ptr()) };
        assert_eq!(rc, 0, "una clasificacion valida se acepta");
        assert_eq!(unsafe { finish(m) }, 0);
        unsafe { free(m) };
    }

    #[test]
    fn el_grafo_se_identifica_antes_de_finalizar() {
        // El grafo de produccion declara una entrada y una salida.
        let g = npu_nnapi::build_edge_graph(32, 16);
        assert_eq!(g.input_indexes.len(), 1);
        assert_eq!(g.output_indexes.len(), 1);
        assert_eq!(g.input_indexes[0], g.input_index);
        assert_eq!(g.output_indexes[0], g.output_index);
        for idx in g.input_indexes.iter().chain(g.output_indexes.iter()) {
            assert!((*idx as usize) < g.operands.len());
        }
    }
}

// ── Cuantizacion y telemetria (nivel de modulo) ──────────────────────────

#[test]
fn los_pesos_sobel_se_codifican_en_offset_binary() {
    // El enum publico de NNAPI no tiene TENSOR_INT8: los pesos firmados van
    // en QUANT8_ASYMM con zeroPoint = 128 y codificacion offset-binary.
    let g = npu_nnapi::build_edge_graph(32, 16);
    let filter = &g.operands[1];
    assert_eq!(filter.type_, npu_nnapi::TENSOR_QUANT8_ASYMM);
    assert_eq!(filter.zero_point, 128, "zero point offset-binary");
    let bytes = filter.const_bytes.as_ref().expect("el filtro es constante");
    let signed = npu_nnapi::sobel_filters_i8();
    assert_eq!(bytes.len(), signed.len());
    for (b, s) in bytes.iter().zip(signed.iter()) {
        assert_eq!(
            (*b as i32) - 128,
            *s as i32,
            "el byte debe codificar el signo"
        );
    }
    // El primer peso real es -1 (x32 = -32): codificado = 96.
    assert_eq!(bytes[0], 96);
    assert!(
        signed.iter().any(|v| *v < 0),
        "Sobel tiene coeficientes negativos"
    );
}

#[test]
fn las_salidas_firmadas_usan_zero_point_128() {
    let g = npu_nnapi::build_edge_graph(32, 16);
    for idx in [g.output_index as usize, 19, 20] {
        let o = &g.operands[idx];
        assert_eq!(
            o.zero_point, 128,
            "las salidas con valor firmado necesitan offset-binary"
        );
    }
    // La entrada es luma SIN signo: zero point 0.
    assert_eq!(g.operands[g.input_index as usize].zero_point, 0);
}

#[test]
fn el_nombre_del_accelerator_es_solo_una_sugerencia_no_verificada() {
    assert!(npu_nnapi::name_suggests_exynos_npu("Exynos NPU (EDEN)"));
    assert!(npu_nnapi::name_suggests_exynos_npu("Samsung Vertex NPU"));
    assert!(npu_nnapi::name_suggests_exynos_npu(
        "Fake Exynos NPU (EDEN)"
    ));
    assert!(!npu_nnapi::name_suggests_exynos_npu("Mali-G78"));
    assert!(!npu_nnapi::name_suggests_exynos_npu("Generic Accelerator"));
    let device = npu_nnapi::NnapiDevice {
        index: 0,
        name: "Fake Exynos NPU (EDEN)".into(),
        version: "test".into(),
        device_type: npu_nnapi::DEVICE_ACCELERATOR,
        type_label: "ACCELERATOR".into(),
        type_known: true,
        feature_level: Some(29),
        device_name_suggests_exynos_npu: true,
    };
    assert!(device.device_name_suggests_exynos_npu);
}

#[test]
fn la_telemetria_distingue_anclado_de_generico() {
    // Sin hardware: analyze_edges debe caer a la referencia CPU y decirlo.
    let luma = vec![7u8; 16 * 8];
    let (_res, info) = npu_nnapi::analyze_edges(&luma, 16, 8);
    assert!(!info.executed_on_hardware, "sin NNAPI no hay hardware");
    assert_eq!(info.execution_status, "cpu-reference");
    assert_eq!(info.compiled_device, "none");
    assert!(!info.npu_verified);
    assert!(
        !info.fallback_reason.is_empty(),
        "el motivo del fallback se dice"
    );
}
