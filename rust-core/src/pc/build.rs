//! FRENTE 6 — `build.rs`: CONSTRUIR Y DESPLEGAR EL BINARIO ARM64, en nativo.
//!
//! PORT DE
//! --------
//! * `deploy/build-arm64.sh` (44 líneas).
//! * `deploy/deploy-arm64.sh` (112 líneas).
//!
//! POR QUÉ EL `CARGO_TARGET_DIR` VA A DISCO LOCAL
//! ----------------------------------------------
//! MEASURED (en el script): en NFS los builds fallan con "failed to copy
//! bitcode" / "cannot open .rcgu.o". Además, los overrides de perfil evitan
//! que el `rustc` muera por OOM: con `lto = true` + `codegen-units = 1` el
//! `rustc` acaba en SIGKILL.
//!
//! POR QUÉ EL DEPLOY PARE PUENTE Y SUPERVISOR
//! -------------------------------------------
//! MEASURED (en el script): si el daemon nuevo hace bind de esos puertos con
//! el puente python vivo => EADDRINUSE y el daemon **MUERE**. Por eso el
//! orden es: parar puente y supervisor -> instalar -> arrancar -> verificar.
//!
//! LO QUE NO SE PUEDE PORTAR (y por qué)
//! -------------------------------------
//! * El **build** en sí sigue siendo `cargo` (es el compilador): aquí se
//!   calcula el plan (NDK, API, entorno, `CARGO_TARGET_DIR`, overrides de
//!   perfil) y se **ejecuta** con `Command`, sin shell.
//! * `file` (el `file(1)` del script) no aporta nada verificable ⇒ se
//!   sustituye por el tamaño + SHA-256, que sí se pueden comprobar.

#![warn(missing_docs)]

use crate::pc::{Canal, Salida};
use std::path::{Path, PathBuf};
use std::process::Command;

/// NDK por defecto (MEASURED: el que estaba instalado).
pub const NDK_POR_DEFECTO: &str = "/opt/ndk/android-ndk-r27c";

/// API por defecto del NDK.
pub const API_POR_DEFECTO: u32 = 24;

/// `CARGO_TARGET_DIR` por defecto (disco LOCAL, no NFS).
pub const TARGET_DIR_POR_DEFECTO: &str = "/run/agent-runtime/md/target-arm64";

/// Target de Rust para el móvil.
pub const TARGET_ARM64: &str = "aarch64-linux-android";

/// Plan de build del ARM64.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanBuild {
    /// Raíz del repo.
    pub root: PathBuf,
    /// NDK a usar.
    pub ndk: PathBuf,
    /// API del NDK.
    pub api: u32,
    /// `CARGO_TARGET_DIR` (disco local).
    pub target_dir: PathBuf,
    /// Jobs de cargo.
    pub jobs: u32,
    /// Entorno que se exporta (sin valores secretos).
    pub env: Vec<(String, String)>,
    /// Argumentos de `cargo build`.
    pub cargo_args: Vec<String>,
}

/// El `clang` del NDK para la API dada.
pub fn clang_del_ndk(ndk: &Path, api: u32) -> PathBuf {
    ndk.join("toolchains/llvm/prebuilt/linux-x86_64")
        .join(format!("bin/aarch64-linux-android{api}-clang"))
}

/// Comprueba que el NDK tiene el clang para la API pedida.
///
/// El script abortaba con un mensaje que listaba los NDKs instalados.
pub fn comprobar_ndk(ndk: &Path, api: u32) -> Result<PathBuf, String> {
    let clang = clang_del_ndk(ndk, api);
    if clang.is_file() {
        Ok(clang)
    } else {
        let mut ndis = String::new();
        if let Ok(entradas) = std::fs::read_dir(ndk.parent().unwrap_or(Path::new("/opt/ndk"))) {
            let mut v: Vec<String> = entradas
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.starts_with("android-ndk-"))
                .collect();
            v.sort();
            ndis = v.join(", ");
        }
        Err(format!(
            "no encuentro el clang del NDK en {} (API={api}); ajusta NDK= o API=; NDKs en /opt/ndk: {ndis}",
            clang.display()
        ))
    }
}

/// Construye el plan de build.
///
/// `target_dir` y `jobs` se pueden dejar a `None` para usar los valores
/// medidos (disco local, 1 job).
pub fn plan_build(
    root: &Path,
    ndk: Option<&str>,
    api: Option<u32>,
    target_dir: Option<&str>,
    jobs: Option<u32>,
) -> Result<PlanBuild, String> {
    let ndk = PathBuf::from(ndk.unwrap_or(NDK_POR_DEFECTO));
    let api = api.unwrap_or(API_POR_DEFECTO);
    let clang = comprobar_ndk(&ndk, api)?;
    let tc = ndk.join("toolchains/llvm/prebuilt/linux-x86_64");
    let target_dir = PathBuf::from(target_dir.unwrap_or(TARGET_DIR_POR_DEFECTO));
    let jobs = jobs.unwrap_or(1);
    let env = vec![
        (
            "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER".to_string(),
            clang.to_string_lossy().to_string(),
        ),
        (
            "CC_aarch64_linux_android".to_string(),
            clang.to_string_lossy().to_string(),
        ),
        (
            "CXX_aarch64_linux_android".to_string(),
            tc.join("bin/aarch64-linux-android-clang++")
                .to_string_lossy()
                .to_string(),
        ),
        (
            "AR_aarch64_linux_android".to_string(),
            tc.join("bin/llvm-ar").to_string_lossy().to_string(),
        ),
        (
            "RANLIB_aarch64_linux_android".to_string(),
            tc.join("bin/llvm-ranlib").to_string_lossy().to_string(),
        ),
        (
            "CARGO_TARGET_DIR".to_string(),
            target_dir.to_string_lossy().to_string(),
        ),
        // Overrides de perfil: evitan que el rustc muera por OOM.
        ("CARGO_PROFILE_RELEASE_DEBUG".to_string(), "0".to_string()),
        (
            "CARGO_PROFILE_RELEASE_CODEGEN_UNITS".to_string(),
            "16".to_string(),
        ),
        ("CARGO_PROFILE_RELEASE_LTO".to_string(), "false".to_string()),
    ];
    let cargo_args = vec![
        "build".to_string(),
        "--release".to_string(),
        "--target".to_string(),
        TARGET_ARM64.to_string(),
        "-j".to_string(),
        jobs.to_string(),
    ];
    Ok(PlanBuild {
        root: root.to_path_buf(),
        ndk,
        api,
        target_dir,
        jobs,
        env,
        cargo_args,
    })
}

/// Ejecuta el build (sin shell) y devuelve la ruta del binario.
pub fn ejecutar_build(plan: &PlanBuild, salida: &mut dyn Salida) -> Result<PathBuf, String> {
    let crate_dir = plan.root.join("rust-core");
    let mut cmd = Command::new("cargo");
    cmd.current_dir(&crate_dir);
    cmd.args(&plan.cargo_args);
    for (k, v) in &plan.env {
        cmd.env(k, v);
    }
    salida.linea(&format!("==> cargo {}", plan.cargo_args.join(" ")));
    let out = cmd.output().map_err(|e| format!("cargo: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "cargo falló (rc={:?}): {}",
            out.status.code(),
            err.lines().last().unwrap_or("")
        ));
    }
    Ok(plan
        .target_dir
        .join(TARGET_ARM64)
        .join("release/megadaemon-core"))
}

/// Copia el binario a `dist/` y escribe su `.sha256`.
pub fn publicar_dist(root: &Path, binario: &Path) -> Result<(PathBuf, String), String> {
    let datos = std::fs::read(binario).map_err(|e| format!("leer {}: {e}", binario.display()))?;
    let sha = crate::pc::sha256_hex(&datos);
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).map_err(|e| format!("mkdir {}: {e}", dist.display()))?;
    let destino = dist.join("megadaemon-core-arm64");
    crate::pc::escribir_atomico(&destino, &datos, 0o755)?;
    let sha_file = dist.join("megadaemon-core-arm64.sha256");
    crate::pc::escribir_atomico(
        &sha_file,
        format!("{sha}  megadaemon-core-arm64\n").as_bytes(),
        0o644,
    )?;
    Ok((destino, sha))
}

// ─────────────────────────────────────────────────────────────────────────────
// `deploy/deploy-arm64.sh` — se ejecuta EN el móvil
// ─────────────────────────────────────────────────────────────────────────────

/// Prefijo del daemon en el móvil (el del script).
pub const PREFIJO: &str = "/data/local/tmp/megadaemon";

/// Puerto del cockpit.
pub const PUERTO_COCKPIT: u16 = 9090;

/// Alias que el daemon nuevo sirve (en vez del puente python).
pub const PUERTOS_ALIAS: &[u16] = &[3000, 3030, 8090, 8080];

/// Tamaño mínimo (en bytes) que debe devolver `/` para que el alias cuente.
///
/// MEASURED (en el script): con el binario nuevo el gate de API key devolvía
/// un 401 JSON también en `/` ⇒ el navegador no veía la interfaz. El
/// criterio del script era `200` **y** más de 10 000 bytes.
pub const BYTES_MINIMOS_ALIAS: usize = 10_000;

/// Verifica el material local: el binario existe y su SHA-256 cuadra.
pub fn verificar_material(binario: &Path, sha_esperado: &str) -> Result<String, String> {
    if !binario.is_file() {
        return Err(format!("no existe el binario {}", binario.display()));
    }
    let datos = std::fs::read(binario).map_err(|e| format!("leer {}: {e}", binario.display()))?;
    let sha = crate::pc::sha256_hex(&datos);
    if !sha_esperado.trim().is_empty() && !sha.eq_ignore_ascii_case(sha_esperado.trim()) {
        return Err(format!("sha256 distinto al esperado ({sha_esperado})"));
    }
    Ok(sha)
}

/// Procesos que hay que PARAR antes de instalar (evitan EADDRINUSE).
///
/// MEASURED (en el script): el daemon viejo, el puente python
/// (`web_bridge.py`) y el supervisor (`service.d/99-megadaemon.sh`).
pub fn procesos_a_parar(proc_root: &Path) -> Vec<(i32, &'static str)> {
    let cmdlines = crate::pc::recuperar_movil::cmdlines_de(proc_root);
    let mut out = Vec::new();
    for (pid, cmd) in cmdlines {
        let etiqueta = if cmd.contains("web_bridge.py") {
            "puente"
        } else if cmd.contains("service.d/99-megadaemon.sh") {
            "supervisor"
        } else if cmd.contains("megadaemon-core") {
            "daemon"
        } else {
            continue;
        };
        out.push((pid, etiqueta));
    }
    out
}

/// Instala el binario en el móvil (con `.prev` para el rollback).
///
/// El script hacía `cp` a `.new` + `mv` al final (para no dejar el binario
/// en ejecución a medio escribir).
pub fn instalar_binario_local(prefijo: &Path, origen: &Path) -> Result<(), String> {
    let datos = std::fs::read(origen).map_err(|e| format!("leer {}: {e}", origen.display()))?;
    let destino = prefijo.join("megadaemon-core");
    if destino.exists() {
        let prev = PathBuf::from(format!("{}.prev", destino.display()));
        std::fs::copy(&destino, &prev).map_err(|e| format!("copia .prev: {e}"))?;
    }
    let tmp = prefijo.join("megadaemon-core.new");
    crate::pc::escribir_atomico(&tmp, &datos, 0o755)?;
    std::fs::rename(&tmp, &destino).map_err(|e| format!("mv: {e}"))?;
    Ok(())
}

/// Instala el supervisor canónico (si está subido en `uploads/`).
pub fn instalar_supervisor_local(service_d: &Path, prefijo: &Path, uploads: &Path) -> bool {
    let fuente = uploads.join("99-megadaemon.sh");
    let Ok(datos) = std::fs::read(&fuente) else {
        return false;
    };
    std::fs::create_dir_all(service_d).ok();
    let destino = service_d.join("99-megadaemon.sh");
    if crate::pc::escribir_atomico(&destino, &datos, 0o755).is_err() {
        return false;
    }
    let _ = crate::pc::escribir_atomico(&prefijo.join("99-megadaemon.sh"), &datos, 0o755);
    true
}

/// El comando con el que se arranca el daemon (sin shell).
pub fn comando_arrancar(prefijo: &Path, puerto: u16) -> String {
    format!(
        "cd \"{}\" && setsid nohup \"{}/megadaemon-core\" cockpit {puerto} >> /sdcard/megadaemon.log 2>&1 &",
        prefijo.display(),
        prefijo.display()
    )
}

/// Lo que se midió del servicio después de instalar.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct InformeDeploy {
    /// Código de `/health` en el puerto del cockpit (0 = sin respuesta).
    pub health: u16,
    /// (puerto, código) de cada alias.
    pub aliases: Vec<(u16, u16)>,
    /// Nº de alias que sirven la interfaz de verdad (200 + >10 000 B).
    pub alias_ok: usize,
    /// Código de `[::1]:3000` (Chrome en Android resuelve `localhost` a `::1`).
    pub ipv6: u16,
}

/// Verifica `/health` y los alias.
pub fn verificar_servicios(kanal: &mut dyn Canal, puerto_cockpit: u16) -> InformeDeploy {
    let mut inf = InformeDeploy::default();
    let (code, _) = kanal
        .get(&format!("http://127.0.0.1:{puerto_cockpit}/health"), &[])
        .unwrap_or((0, String::new()));
    inf.health = code;
    for p in PUERTOS_ALIAS {
        let (c, cuerpo) = kanal
            .get(&format!("http://127.0.0.1:{p}/"), &[])
            .unwrap_or((0, String::new()));
        inf.aliases.push((*p, c));
        if c == 200 && cuerpo.len() > BYTES_MINIMOS_ALIAS {
            inf.alias_ok += 1;
        }
    }
    let (c6, _) = kanal
        .get(&format!("http://[::1]:{puerto_cockpit}"), &[])
        .unwrap_or((0, String::new()));
    inf.ipv6 = c6;
    inf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::dobles::CanalFalso;

    fn temporal(nombre: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("f6-build-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn sin_ndk_el_plan_falla_con_el_mensaje_del_script() {
        let raiz = temporal("ndk");
        let e =
            plan_build(&raiz, Some("/opt/ndk/que-no-existe"), Some(24), None, None).unwrap_err();
        assert!(e.contains("no encuentro el clang del NDK"), "{e}");
        assert!(e.contains("API=24"), "{e}");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_plan_pone_el_target_dir_en_disco_local_y_evita_el_oom() {
        let raiz = temporal("plan");
        // Un NDK falso con el clang de la API.
        let ndk = raiz.join("android-ndk-r27c");
        let tc = ndk.join("toolchains/llvm/prebuilt/linux-x86_64/bin");
        std::fs::create_dir_all(&tc).unwrap();
        std::fs::write(tc.join("aarch64-linux-android24-clang"), "#!/bin/sh").unwrap();
        let plan = plan_build(&raiz, Some(ndk.to_str().unwrap()), Some(24), None, None).unwrap();
        let get = |k: &str| {
            plan.env
                .iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        assert_eq!(get("CARGO_TARGET_DIR"), TARGET_DIR_POR_DEFECTO);
        assert_eq!(get("CARGO_PROFILE_RELEASE_LTO"), "false");
        assert_eq!(get("CARGO_PROFILE_RELEASE_CODEGEN_UNITS"), "16");
        assert!(get("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER").contains("android24-clang"));
        assert!(plan.cargo_args.contains(&"--release".to_string()));
        assert!(plan.cargo_args.contains(&TARGET_ARM64.to_string()));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn publicar_dist_copia_y_escribe_el_sha() {
        let raiz = temporal("dist");
        let bin = raiz.join("megadaemon-core");
        std::fs::write(&bin, b"arm64").unwrap();
        let (destino, sha) = publicar_dist(&raiz, &bin).unwrap();
        assert!(destino.ends_with("dist/megadaemon-core-arm64"));
        assert_eq!(sha, crate::pc::sha256_hex(b"arm64"));
        let txt = std::fs::read_to_string(raiz.join("dist/megadaemon-core-arm64.sha256")).unwrap();
        assert!(txt.starts_with(&sha));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_material_se_verifica_por_sha() {
        let raiz = temporal("material");
        let bin = raiz.join("bin");
        std::fs::write(&bin, b"arm64").unwrap();
        let sha = crate::pc::sha256_hex(b"arm64");
        assert_eq!(verificar_material(&bin, &sha).unwrap(), sha);
        assert!(verificar_material(&bin, "deadbeef").is_err());
        assert!(verificar_material(&raiz.join("no"), "").is_err());
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn los_procesos_a_parar_se_detectan_sin_forkear() {
        let raiz = temporal("proc");
        let proc = raiz.join("proc");
        for (pid, cmd) in [
            ("10", "megadaemon-core\0cockpit\09090"),
            ("11", "python3\0/data/local/tmp/megadaemon/web_bridge.py"),
            ("12", "/system/bin/sh\0/data/adb/service.d/99-megadaemon.sh"),
            ("13", "otro_proceso_cualquiera"),
        ] {
            std::fs::create_dir_all(proc.join(pid)).unwrap();
            std::fs::write(proc.join(pid).join("cmdline"), cmd).unwrap();
        }
        let v = procesos_a_parar(&proc);
        assert_eq!(v.len(), 3, "el proceso ajeno no se toca: {v:?}");
        assert!(v.iter().any(|(_, e)| *e == "puente"));
        assert!(v.iter().any(|(_, e)| *e == "supervisor"));
        assert!(v.iter().any(|(_, e)| *e == "daemon"));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn instalar_en_el_movil_deja_el_anterior_en_prev() {
        let raiz = temporal("instalar");
        let prefijo = raiz.join("megadaemon");
        std::fs::create_dir_all(&prefijo).unwrap();
        std::fs::write(prefijo.join("megadaemon-core"), b"viejo").unwrap();
        let src = raiz.join("nuevo");
        std::fs::write(&src, b"nuevo").unwrap();
        instalar_binario_local(&prefijo, &src).unwrap();
        assert_eq!(
            std::fs::read(prefijo.join("megadaemon-core")).unwrap(),
            b"nuevo"
        );
        assert_eq!(
            std::fs::read(prefijo.join("megadaemon-core.prev")).unwrap(),
            b"viejo"
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn los_alias_solo_cuentan_con_200_y_mas_de_10k_bytes() {
        let mut c = CanalFalso::nuevo()
            .con_respuesta("GET", "http://127.0.0.1:9090/health", 200, "{}")
            .con_respuesta("GET", "http://127.0.0.1:3000/", 200, "x")
            .con_respuesta("GET", "http://127.0.0.1:3030/", 200, &"y".repeat(20_000))
            .con_respuesta("GET", "http://127.0.0.1:8090/", 401, "{}")
            .con_respuesta("GET", "http://127.0.0.1:8080/", 200, &"z".repeat(20_000));
        let inf = verificar_servicios(&mut c, 9090);
        assert_eq!(inf.health, 200);
        assert_eq!(
            inf.alias_ok, 2,
            "sólo 3030 y 8080 sirven la interfaz: {:?}",
            inf.aliases
        );
        assert_eq!(inf.aliases.len(), 4);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// SUBCOMANDO PARA EL ROOT
// ─────────────────────────────────────────────────────────────────────────────

/// Subcomandos que el root enchufa en `main.rs`.
///
/// ```text
/// megadaemon-core build plan [--ndk DIR] [--api N] [--target-dir DIR] [--jobs N]
/// megadaemon-core build dist <BINARIO> [--root DIR]
/// megadaemon-core build deploy-check [--puerto N]
/// ```
pub fn ejecutar(args: &[String]) -> i32 {
    let pos = crate::pc::posicionales(args);
    match pos.first().map(|s| s.as_str()) {
        Some("plan") => {
            let root = crate::pc::opcion(args, "root")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| ".".into());
            match plan_build(
                &root,
                crate::pc::opcion(args, "ndk").as_deref(),
                crate::pc::opcion(args, "api").and_then(|v| v.parse().ok()),
                crate::pc::opcion(args, "target-dir").as_deref(),
                crate::pc::opcion(args, "jobs").and_then(|v| v.parse().ok()),
            ) {
                Ok(p) => {
                    println!("ndk        : {}", p.ndk.display());
                    println!("api        : {}", p.api);
                    println!("target dir : {}", p.target_dir.display());
                    println!("jobs       : {}", p.jobs);
                    for (k, v) in &p.env {
                        println!("{k}={v}");
                    }
                    println!("cargo {}", p.cargo_args.join(" "));
                    0
                }
                Err(e) => crate::pc::error(&e),
            }
        }
        Some("dist") => {
            let Some(b) = pos.get(1) else {
                return crate::pc::uso("uso: build dist <BINARIO> [--root DIR]");
            };
            let root = crate::pc::opcion(args, "root")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| ".".into());
            match publicar_dist(&root, std::path::Path::new(b)) {
                Ok((destino, sha)) => {
                    println!("{} ({sha})", destino.display());
                    0
                }
                Err(e) => crate::pc::error(&e),
            }
        }
        Some("deploy-check") => {
            let puerto = crate::pc::opcion(args, "puerto")
                .and_then(|v| v.parse().ok())
                .unwrap_or(PUERTO_COCKPIT);
            let mut canal = crate::pc::CanalHttp::nuevo();
            let inf = verificar_servicios(&mut canal, puerto);
            println!("health={}", inf.health);
            for (p, c) in &inf.aliases {
                println!("  alias {p} => {c}");
            }
            println!(
                "RESULTADO: health={} alias_ok={}/4 ipv6={}",
                inf.health, inf.alias_ok, inf.ipv6
            );
            if inf.health == 200 {
                0
            } else {
                crate::pc::RC_ERROR
            }
        }
        _ => crate::pc::uso("uso: build {plan|dist BINARIO|deploy-check}"),
    }
}
