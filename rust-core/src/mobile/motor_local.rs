//! The local agent engine (llama-server), supervised by the supervisor.
//!
//! WHY IT EXISTS
//! --------------
//! MEASURED (2026-12-03, mobile): SHELL supervisor had a role
//! "ensure_llama_server" (starts the llama-server with its model and a
//! keeper) and the RUST supervisor **didn't have any**.  Like runtime
//! native is the one who runs on the mobile, the local engine never got up:
//! the chat fell to the cloud (and if the cloud was paused due to quota, the chat
//! was dead) and the agent did not have his own engine.
//!
//! This is the equivalent in Rust, with the important difference: **everything
//! that decides can be tested without a device** (the candidate routes, the
//! model, the arguments and the reason for each "no").
//!
//! THE RULES (measurements, not invented)
//! -----------------------------------
//! * The local LLM uses port **8081**: 8080 is the cockpit alias
//! (if the call-server takes it, the cockpit disappears from the 8080).
//! * If there is already something listening on the port, **it is not touched** (it may be another
//! legitimate process).
//! * If there is no binary, **it is not a failure**: it is warned ONCE and it continues (the
//! cloud waterfall is the normal path).
//! * If there is binary but **no .gguf model**, it does not start (the
//! llama-server would start and crash when loading the model).
//! * The phone uses only RAM: 4 threads, context 4096, without GPU.

use std::path::{Path, PathBuf};

/// The local engine port (NOT the cockpit one).
pub const PUERTO_LLM_LOCAL: u16 = 8081;

// ---------------------------------------------------------------------------
// THE KNOBS OF THE LOCAL ENGINE
// ---------------------------------------------------------------------------

/// The timeout of the probe of the port of the local engine (milliseconds).
fn timeout_probe_ms() -> u64 {
    crate::effective_config::u64_de("movil.motor_local_timeout_ms", 250)
}

/// The context window of the local engine (0 = the value of the caller).
fn contexto_config() -> u32 {
    crate::effective_config::u64_de("movil.motor_local_contexto", 4096) as u32
}

/// The threads of the local engine (0 = the value of the caller).
fn hilos_config() -> u32 {
    crate::effective_config::u64_de("movil.motor_local_hilos", 4) as u32
}

/// The layers of the LLM that go to the GPU (0 = the policy decides).
///
/// MEASURED (2026-12-05, the phone SM-G998B): this device has no Vulkan
/// device and no OpenCL platform, so the policy always decides 0. The knob
/// is the manual override for a device that DOES have a GPU.
fn capas_gpu_config() -> u32 {
    crate::effective_config::u64_de("movil.motor_local_gpu_capas", 0) as u32
}

/// The type of the KV cache of the engine ("f16" or "q8_0").
///
/// MEASURED: the KV cache of Qwen3-0.6B with a context of 4096 is about
/// 115 MB in f16 and about 57 MB in q8_0.  With 3 GB of free RAM the
/// difference is not worth the (small) loss of quality; with 1.4 GB it is.
fn cache_config() -> String {
    crate::effective_config::string_de("movil.motor_local_cache", "f16")
}

/// Whether the engine asks for the flash attention.
fn flash_attn_config() -> bool {
    crate::effective_config::bool_de("movil.motor_local_flash_attn", true)
}

/// The model that is used when the caller does not choose one.
fn modelo_por_defecto() -> String {
    let v = crate::effective_config::string_de("movil.motor_local_modelo", "");
    if !v.trim().is_empty() {
        return v;
    }
    // MEASURED (2026-12-05, the phone SM-G998B): with no knob the engine
    // serves the best model of the catalog that fits in the RAM that is free
    // (the winner of the measurement is Qwen3-1.7B).
    let carpetas = modelos_candidatos();
    let refs: Vec<&str> = carpetas.iter().map(|s| s.as_str()).collect();
    let presentes = crate::modelo_local::listar_modelos(&refs);
    let ram = crate::llm_scheduler::medir()
        .ram_disponible_kb
        .unwrap_or(i64::MAX / 2);
    crate::modelo_local::resolver(&presentes, None, ram)
        .map(|e| e.archivo)
        .unwrap_or_else(|| crate::modelo_local::recomendado().archivo.to_string())
}

/// The folders where the binary of the engine may live.
fn binarios_candidatos() -> Vec<String> {
    let v = crate::effective_config::vector_de("movil.motor_local_binarios");
    match v {
        Some(l) if !l.is_empty() => l,
        _ => BINARIOS_CANDIDATOS
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<String>>(),
    }
}

/// The folders where the model of the engine may live.
fn modelos_candidatos() -> Vec<String> {
    let v = crate::effective_config::vector_de("movil.motor_local_modelos");
    match v {
        Some(l) if !l.is_empty() => l,
        _ => MODELOS_CANDIDATOS
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<String>>(),
    }
}

/// The paths where the local engine binary can be.
///
/// The first is the Antigravity sandbox (where the actual runtime of the game lives).
/// mobile); the second, the own installation; the third, the legacy.
pub const BINARIOS_CANDIDATOS: &[&str] = &[
    "/data/data/com.agy/files/runtime/bin/llama-server",
    "/data/data/com.agy/files/usr/bin/llama-server",
    "/data/adb/megadaemon/runtime/bin/llama-server",
];

/// The folders where the model can be.
pub const MODELOS_CANDIDATOS: &[&str] = &[
    "/data/data/com.agy/files/models",
    "/data/adb/megadaemon/models",
];

/// The default model when one with this name exists.
///
/// MEASURED (2026-12-05, the phone): Qwen3-1.7B is the winner of the
/// measurement (the biggest model that fits in the RAM of the phone); the
/// solve serves the best model of the catalog that fits in the RAM that
/// is free, and this constant is only the fallback of the fallback.
pub const MODELO_POR_DEFECTO: &str = "Qwen3-1.7B-Q4_K_M.gguf";

/// What did the supervisor decide regarding the local engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// He was already alive: nothing is touched.
    YaVivo,
    /// There is no binary on mobile: you warn once and continue.
    SinBinario(String),
    /// There is binary but there is no model: it does not start.
    SinModelo(String),
    /// The local engine has been started.
    Arrancado(String),
    /// Startup failed (real reason).
    Fallo(String),
}

impl Decision {
    /// Stable name (reports and status).
    pub fn as_str(&self) -> &'static str {
        match self {
            Decision::YaVivo => "ya_vivo",
            Decision::SinBinario(_) => "sin_binario",
            Decision::SinModelo(_) => "sin_modelo",
            Decision::Arrancado(_) => "arrancado",
            Decision::Fallo(_) => "fallo",
        }
    }

    /// The reason (empty if there is none).
    pub fn motivo(&self) -> &str {
        match self {
            Decision::YaVivo => "",
            Decision::SinBinario(m) | Decision::SinModelo(m) | Decision::Fallo(m) => m,
            Decision::Arrancado(m) => m,
        }
    }

    /// Will the local engine be available?
    pub fn disponible(&self) -> bool {
        matches!(self, Decision::YaVivo | Decision::Arrancado(_))
    }
}

/// The local engine binary, if it exists and is executable.
///
/// MEASURED (2026-12-03): it is verified that it is EXECUTABLE, not only that
/// exists: a file without execution permission causes the boot to fail
/// with an incomprehensible error.
pub fn resolver_binario() -> Option<PathBuf> {
    let candidatos: Vec<String> = binarios_candidatos();
    let refs: Vec<&str> = candidatos.iter().map(|s| s.as_str()).collect();
    resolver_binario_en(&refs)
}

/// The same, but with the list of candidates (to test it).
pub fn resolver_binario_en(candidatos: &[&str]) -> Option<PathBuf> {
    for c in candidatos {
        let p = Path::new(c);
        if es_ejecutable(p) {
            return Some(p.to_path_buf());
        }
    }
    None
}

/// The directory of the GPU of the phone: the driver of Mesa PanVK, its ICD
/// and the shim that the load of the driver needs.
pub fn dir_gpu() -> PathBuf {
    PathBuf::from(crate::effective_config::string_de(
        "movil.motor_local_gpu_dir",
        "/data/adb/megadaemon/gpu",
    ))
}

/// The environment of the engine when it offloads layers to the GPU.
pub struct EntornoGpu {
    /// The REAL binary (the wrapper of the app overwrites the environment).
    pub binario: PathBuf,
    /// The `LD_LIBRARY_PATH` that makes the driver load.
    pub ld_library_path: String,
    /// The ICD of Mesa PanVK (`VK_ICD_FILENAMES`).
    pub icd: String,
    /// The cache of shaders of Mesa (a writable directory).
    pub cache: String,
    /// The prefix of the app (its binaries and libraries).
    pub prefijo: String,
}

/// The environment of the engine with the GPU of the phone, if there is one.
///
/// MEASURED (2026-12-05, the phone SM-G998B, Mali-G78): the CAN engine use the
/// GPU through Mesa PanVK (Vulkan 1.3) — `--list-devices` prints
/// `Vulkan0: Mali-G78 MC14 (3525 MiB)` — but two things have to be true:
///
/// * `VK_ICD_FILENAMES` has to point at the ICD of PanVK: the vendor blob
///   does NOT export the ICD interface (`vk_icdGetInstanceProcAddr`) and the
/// Android HAL is not reachable from the namespace of the app;
/// * `LD_LIBRARY_PATH` has to start with a directory that has the SYSTEM
///   `libbinder_ndk.so`: the app ships a stub with that name that shadows the
/// real one and breaks the load of the driver.
///
/// And the wrapper of the app (`runtime/bin/llama-server`) exports its own
/// `LD_LIBRARY_PATH`, so the environment of the daemon does NOT reach the
/// engine: with the GPU the daemon launches the REAL binary with this
/// environment.  Without the ICD (or with the plan on CPU) it returns `None`.
pub fn entorno_gpu(bin: &Path) -> Option<EntornoGpu> {
    entorno_gpu_en(&dir_gpu(), bin)
}

/// The same with the directory given (to test it).
pub fn entorno_gpu_en(dir: &Path, bin: &Path) -> Option<EntornoGpu> {
    let dir = dir.to_path_buf();
    let icd = dir.join("panvk_icd.json");
    if !icd.exists() {
        return None;
    }
    let lib = dir.join("lib");
    std::fs::create_dir_all(&lib).ok()?;
    let shim = lib.join("libbinder_ndk.so");
    if !shim.exists() {
        // A COPY (not a symlink): the linker refuses a path that resolves
        // outside the namespace of the app.
        std::fs::copy("/system/lib64/libbinder_ndk.so", &shim).ok()?;
    }
    let cache = dir.join("mesa-cache");
    let _ = std::fs::create_dir_all(&cache);
    let prefijo = "/data/data/com.agy/files/usr".to_string();
    let real = if bin.ends_with("runtime/bin/llama-server") {
        PathBuf::from(format!("{prefijo}/bin/llama-server"))
    } else {
        bin.to_path_buf()
    };
    Some(EntornoGpu {
        binario: real,
        ld_library_path: format!("{}:{prefijo}/lib", lib.display()),
        icd: icd.display().to_string(),
        cache: cache.display().to_string(),
        prefijo,
    })
}

/// The local model, if it exists.
///
/// The default model (0.5 B) is preferred and, if it is not there, the first
/// ".gguf" to appear (alphabetical order: the result is stable).
pub fn resolver_modelo() -> Option<PathBuf> {
    let carpetas: Vec<String> = modelos_candidatos();
    let refs: Vec<&str> = carpetas.iter().map(|s| s.as_str()).collect();
    resolver_modelo_en(&refs, &modelo_por_defecto())
}

/// The same, but with the default folders and model (to test it).
pub fn resolver_modelo_en(carpetas: &[&str], por_defecto: &str) -> Option<PathBuf> {
    for dir in carpetas {
        let d = Path::new(dir);
        let preferido = d.join(por_defecto);
        if preferido.is_file() {
            return Some(preferido);
        }
    }
    for dir in carpetas {
        let d = Path::new(dir);
        let Ok(entradas) = std::fs::read_dir(d) else {
            continue;
        };
        let mut cands: Vec<PathBuf> = entradas
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "gguf").unwrap_or(false))
            .collect();
        cands.sort();
        if let Some(p) = cands.into_iter().next() {
            return Some(p);
        }
    }
    None
}

/// Does the file exist and is it executable?
pub fn es_ejecutable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(p) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// Is there anything listening at the local engine port?
///
/// If the answer is yes, **nothing is touched**: it may be another process
/// legitimate (or the engine itself, already started).
///
/// MEASURED (2026-12-05, mobile): the motor takes a while to open the port (charging
/// the model) and the supervisor took it for DEAD: he relaunched it every
/// vuelta del bucle => dos motores, mas RAM, y el guardian los mataba.  El
/// engine BORN AND DIES, BORN AND DIES (159 zombies in 15 min).
///
/// Now, if the port is not yet open, also look at the PROCESS:
/// If the engine is starting, it is LIVE and does not restart (the engine backoff).
/// supervisor, `supervisor.rs:1346`, es lo que decide cuando se reintenta).
pub fn puerto_ocupado(puerto: u16) -> bool {
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let addr = format!("127.0.0.1:{}", puerto);
    if let Ok(a) = addr.parse::<SocketAddr>() {
        if TcpStream::connect_timeout(&a, Duration::from_millis(timeout_probe_ms())).is_ok() {
            return true;
        }
    }
    motor_arrancando()
}

/// The local engine is STARTING (the process exists even though the port is not yet
/// is it open)?
///
/// It looks at the EXECUTABLE of the process (argv[0]), not any argument: otherwise,
/// a download of models or a bank with the name of the engine in the line of
/// commands would be passed through the motor.
fn motor_arrancando() -> bool {
    crate::procs::procesos().iter().any(|p| {
        p.argv
            .first()
            .map(|a| a.ends_with("llama-server") || a.ends_with("llama-server.exe"))
            .unwrap_or(false)
    })
}

/// The arguments of the local engine.
///
/// MEASURED (2026-12-03): the same ones used by the shell on mobile:
/// 4 threads and context 4096 (the phone uses only RAM) and without GPU (-ngl 0).
///
/// MEASURED (2026-12-05, the phone SM-G998B): the GPU of this device has NO
/// ICD registered, so llama.cpp finds no Vulkan device and no OpenCL
/// platform: "-ngl 0" is not a preference, it is the only thing that works.
/// The NPU cannot run the LLM either (no NNAPI NDK library on the device,
/// no llama.cpp backend, and the Eden operator board does not give the NPU
/// bit to FULLY_CONNECTED).  The flags below are therefore the CPU ones,
/// and the knob "movil.motor_local_gpu_capas" is the manual override for a
/// device that DOES have a GPU.
pub fn argumentos(puerto: u16, contexto: u32, hilos: u32) -> Vec<String> {
    // The configuration decides the shape of the engine; 0 means "keep the
    // value of the caller".
    let contexto = if contexto_config() > 0 {
        contexto_config()
    } else {
        contexto
    };
    let hilos = if hilos_config() > 0 {
        hilos_config()
    } else {
        hilos
    };
    let plan = crate::accelerator_policy::Plan {
        backend: "cpu".to_string(),
        capas_gpu: capas_gpu_config(),
        hilos,
        contexto,
        cache_k: cache_config(),
        cache_v: cache_config(),
        flash_attn: flash_attn_config(),
        motivo: String::new(),
    };
    argumentos_del_plan(puerto, &plan)
}

/// The arguments of the engine for a PLAN (pure).
///
/// The plan is the decision of the policy: the backend, the layers of the
/// GPU, the threads, the context and the type of the KV cache.  The output
/// and the sampling ALWAYS stay on the CPU (llama.cpp keeps the output
/// layer in the CPU for the sampling), so this list is the whole shape of
/// the engine.
pub fn argumentos_del_plan(puerto: u16, plan: &crate::accelerator_policy::Plan) -> Vec<String> {
    let mut v = vec![
        "-m".to_string(),
        "MODELO".to_string(),
        "--host".to_string(),
        "127.0.0.1".to_string(),
        "--port".to_string(),
        puerto.to_string(),
        "-c".to_string(),
        plan.contexto.to_string(),
        "-t".to_string(),
        plan.hilos.to_string(),
        "-ngl".to_string(),
        plan.capas_gpu.to_string(),
        "--cache-type-k".to_string(),
        plan.cache_k.clone(),
        "--cache-type-v".to_string(),
        plan.cache_v.clone(),
    ];
    // MEASURED (2026-12-05, the phone): this engine requires a VALUE for
    // --flash-attn ("on", "off" or "auto"): without it the server exits with
    // "expected value for argument" and the supervisor relaunches it every few
    // seconds (146 zombies and a load of 31 on the phone).
    if plan.flash_attn {
        v.push("--flash-attn".to_string());
        v.push("on".to_string());
    }
    v
}

/// The plan of the engine for THIS phone (measured, not guessed).
///
/// The state comes from the phone (sysfs and procfs), the accelerators from
/// the device itself (the ICD of the Vulkan and the OpenCL drivers, the
/// NNAPI library) and the shape of the model from its own GGUF header.
pub fn plan_del_motor(modelo: &Path) -> crate::accelerator_policy::Plan {
    let estado = crate::llm_scheduler::medir();
    let aceleradores = crate::accelerator_policy::detectar();
    let info = crate::accelerator_policy::leer_gguf(modelo);
    let capas = info.as_ref().map(|i| i.capas).unwrap_or(0);
    let bytes = crate::accelerator_policy::tamano(modelo);
    let mut plan = crate::llm_scheduler::plan(
        &estado,
        &aceleradores,
        capas,
        bytes,
        crate::accelerator_policy::PROMPT_TIPICO,
        crate::accelerator_policy::OUTPUT_TIPICO,
    )
    .unwrap_or_else(|| crate::accelerator_policy::Plan {
        backend: "cpu".to_string(),
        capas_gpu: 0,
        hilos: 4,
        contexto: 4096,
        cache_k: "f16".to_string(),
        cache_v: "f16".to_string(),
        flash_attn: true,
        motivo: "the phone is not in a state to run the engine: the default plan".to_string(),
    });
    // MEASURED (2026-12-05, the phone): the knob of the flash attention was
    // read in `argumentos` (the old path) and NOT here, which is the one the
    // supervisor uses: the flag was always passed, and this engine needs a
    // value for it (the server exited and the supervisor relaunched it in a
    // loop: 159 zombies).
    if !flash_attn_config() {
        plan.flash_attn = false;
    }
    plan
}

/// The complete command line (for the log and for the tests).
pub fn linea_comando(bin: &Path, modelo: &Path, puerto: u16, contexto: u32, hilos: u32) -> String {
    let mut parts = vec![bin.to_string_lossy().to_string()];
    for a in argumentos(puerto, contexto, hilos) {
        if a == "MODELO" {
            parts.push(modelo.to_string_lossy().to_string());
        } else {
            parts.push(a);
        }
    }
    parts.join(" ")
}

/// What would be done, **without starting anything**.
///
/// It is the TESTABLE part: the decision can be verified on a mobile phone that does not
/// It has neither binary nor model, on an IC and on a laptop.
pub fn decidir(
    puerto_ocupado: bool,
    binario: Option<PathBuf>,
    modelo: Option<PathBuf>,
) -> Decision {
    if puerto_ocupado {
        return Decision::YaVivo;
    }
    let Some(bin) = binario else {
        return Decision::SinBinario(
            "there is no llama-server in this device: the cloud cascade is the normal path"
                .to_string(),
        );
    };
    let Some(modelo) = modelo else {
        return Decision::SinModelo(format!(
            "there is a llama-server ({}) but NO .gguf model: the engine would crash on load",
            bin.to_string_lossy()
        ));
    };
    Decision::Arrancado(linea_comando(&bin, &modelo, PUERTO_LLM_LOCAL, 4096, 4))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmpdir(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("md-motor-{}-{}", nombre, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn sin_binario_no_es_un_fallo_sino_una_decision() {
        // The REAL decision (the one made by the supervisor), not a fake one:
        // without binary is not a failure, cloud cascade is the normal path.
        let d = decidir(false, None, None);
        assert_eq!(d.as_str(), "sin_binario");
        assert!(!d.disponible());
        assert!(d.motivo().contains("cloud cascade"), "{}", d.motivo());
    }

    #[test]
    fn sin_modelo_no_se_arranca() {
        let d = Decision::SinModelo("x".into());
        assert_eq!(d.as_str(), "sin_modelo");
        assert!(!d.disponible());
    }

    #[test]
    fn el_puerto_ocupado_no_se_toca() {
        let d = decidir(true, None, None);
        assert_eq!(d, Decision::YaVivo);
        assert!(d.disponible());
    }

    #[test]
    fn sin_binario_la_decision_lo_dice() {
        let d = decidir(false, None, None);
        assert!(matches!(d, Decision::SinBinario(_)));
        assert!(!d.disponible());
    }

    #[test]
    fn sin_modelo_la_decision_lo_dice() {
        let d = decidir(false, Some(PathBuf::from("/x/llama-server")), None);
        assert!(matches!(d, Decision::SinModelo(_)));
        assert!(d.motivo().contains("NO .gguf model"));
    }

    #[test]
    fn con_binario_y_modelo_se_arranca_con_la_linea_correcta() {
        let d = decidir(
            false,
            Some(PathBuf::from("/x/llama-server")),
            Some(PathBuf::from("/x/modelo.gguf")),
        );
        assert!(matches!(d, Decision::Arrancado(_)));
        assert!(d.disponible());
        let linea = d.motivo();
        assert!(linea.contains("-m"));
        assert!(linea.contains("/x/modelo.gguf"));
        assert!(linea.contains("8081"));
        assert!(linea.contains("-c 4096"));
        assert!(linea.contains("-t 4"));
        assert!(linea.contains("-ngl 0"));
    }

    #[test]
    fn el_binario_debe_ser_ejecutable() {
        let d = tmpdir("exec");
        let f = d.join("llama-server");
        fs::write(&f, b"x").unwrap();
        // No execute permission: NOT a valid binary.
        assert!(!es_ejecutable(&f));
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(es_ejecutable(&f));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn el_modelo_se_resuelve_por_defecto_o_el_primero() {
        // The default model wins; without it, the first .gguf of the folder.
        let d = tmpdir("modelo");
        fs::write(d.join("otro.gguf"), b"x").unwrap();
        // MEASURED (2026-12-04): the default is the recommended model (Qwen3-0.6B),
        // so the test creates the file of the default, whatever it is.
        fs::write(d.join(MODELO_POR_DEFECTO), b"x").unwrap();
        let dir = d.to_string_lossy().to_string();
        let p = resolver_modelo_en(&[dir.as_str()], MODELO_POR_DEFECTO).unwrap();
        assert!(p.to_string_lossy().ends_with(MODELO_POR_DEFECTO));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn sin_ningun_modelo_no_hay_modelo() {
        let d = tmpdir("vacio");
        let dir = d.to_string_lossy().to_string();
        assert!(resolver_modelo_en(&[dir.as_str()], MODELO_POR_DEFECTO).is_none());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn el_binario_se_resuelve_de_la_lista() {
        // Candidates are FULL PATHS of the binary (as in the shell:
        // /data/data/com.agy/files/runtime/bin/llama-server, ...).
        let d = tmpdir("bin");
        let f = d.join("llama-server");
        fs::write(&f, b"x").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
        let ruta = f.to_string_lossy().to_string();
        let p = resolver_binario_en(&[ruta.as_str()]).unwrap();
        assert!(p.to_string_lossy().ends_with("llama-server"));
        // A candidate that does not exist is NOT invented.
        assert!(resolver_binario_en(&["/no/existe/llama-server"]).is_none());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn el_plan_deja_los_argumentos_del_motor() {
        // MEASURED (2026-12-05, the phone SM-G998B): the shape of the engine
        // comes from the plan: the backend, the layers of the GPU, the
        // threads, the context and the KV cache.
        let plan = crate::accelerator_policy::Plan {
            backend: "cpu".into(),
            capas_gpu: 0,
            hilos: 3,
            contexto: 2048,
            cache_k: "q8_0".into(),
            cache_v: "q8_0".into(),
            flash_attn: true,
            motivo: String::new(),
        };
        let a = argumentos_del_plan(8081, &plan);
        let linea = a.join(" ");
        assert!(linea.contains("-ngl 0"), "{}", linea);
        assert!(linea.contains("-c 2048"), "{}", linea);
        assert!(linea.contains("-t 3"), "{}", linea);
        assert!(linea.contains("--cache-type-k q8_0"), "{}", linea);
        assert!(linea.contains("--cache-type-v q8_0"), "{}", linea);
        assert!(linea.contains("--flash-attn"), "{}", linea);
        assert!(linea.contains("8081"), "{}", linea);
    }

    #[test]
    fn el_plan_mete_las_capas_de_la_gpu() {
        let plan = crate::accelerator_policy::Plan {
            backend: "vulkan".into(),
            capas_gpu: 14,
            hilos: 4,
            contexto: 4096,
            cache_k: "f16".into(),
            cache_v: "f16".into(),
            flash_attn: false,
            motivo: String::new(),
        };
        let linea = argumentos_del_plan(8081, &plan).join(" ");
        assert!(linea.contains("-ngl 14"), "{}", linea);
        assert!(!linea.contains("--flash-attn"), "{}", linea);
    }

    #[test]
    fn sin_icd_no_hay_entorno_de_gpu() {
        // MEASURED (2026-12-05): without the ICD of PanVK the daemon does not
        // touch the binary of the engine (it stays on the wrapper of the app).
        let dir = std::env::temp_dir().join("md-gpu-inexistente");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(entorno_gpu_en(&dir, Path::new("/x/llama-server")).is_none());
    }

    #[test]
    fn el_puerto_del_motor_no_es_el_del_cockpit() {
        // MEASURED (2026-12-03): if the engine takes the 8080, the cockpit
        // disappears from his alias.
        assert_eq!(PUERTO_LLM_LOCAL, 8081);
    }
}
