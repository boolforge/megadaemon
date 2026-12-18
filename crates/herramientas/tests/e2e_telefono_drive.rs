//! E2E CLI tests of the native tools of the phone and of Drive.
//!
//! They are the native ports of nine shell scripts of `tools/`:
//! `subir_binario_movil.sh`, `completar_subida_movil.sh`,
//! `levantar_instancia.sh`, `kernel_backup_drive.sh`, `nh_backup_phone.sh`,
//! `swift_drive_pull.sh`, `swift_extract.sh`, `md_backup_prueba.sh` and
//! `md_backup_prueba_launch.sh`.
//!
//! The tests do NOT need the phone nor the network: they check the paths
//! that fail without them (the usage, the missing credential, the unknown
//! phase, the missing token), which are the ones with an exit code.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

/// The two tests that touch the prefix of the daemon (/data/local/tmp) are
/// serialized: they would create and remove the same directory.
static PREFIJO: Mutex<()> = Mutex::new(());

fn repo_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("repo root")
}

/// The path of a binary of the crate (built or not).
fn locate_bin(name: &str) -> Option<PathBuf> {
    let env_u = format!("CARGO_BIN_EXE_{}", name.replace('-', "_"));
    if let Ok(v) = std::env::var(&env_u) {
        let p = PathBuf::from(v);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let cands = [
                dir.join(name),
                dir.parent().map(|p| p.join(name)).unwrap_or_default(),
            ];
            for c in cands {
                if c.is_file() {
                    return Some(c);
                }
            }
        }
    }
    let root = repo_root();
    for base in [
        root.join("crates/herramientas/target"),
        root.join("target"),
    ] {
        for perfil in ["release", "debug"] {
            let c = base.join(perfil).join(name);
            if c.is_file() {
                return Some(c);
            }
        }
    }
    None
}

/// The path of a binary (the test fails when it is not built).
fn require_bin(name: &str) -> PathBuf {
    locate_bin(name)
        .unwrap_or_else(|| panic!("missing native binary '{name}' (build the crate first)"))
}

/// The stdout and the stderr of a run.
fn correr(bin: &PathBuf, args: &[&str], dir: &PathBuf) -> (i32, String, String) {
    let salida = Command::new(bin)
        .args(args)
        .current_dir(dir)
        .env_remove("MEGADAEMON_DRIVE_TOKEN")
        .env_remove("MEGADAEMON_DRIVE_TOKEN_FILE")
        .env_remove("MEGADAEMON_DRIVE_FOLDER")
        .env_remove("MD_KEY_FILE")
        .env_remove("MD_TUNNEL")
        .env_remove("SWIFT_DUMP_DIR")
        .output()
        .expect("run the binary");
    (
        salida.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&salida.stdout).to_string(),
        String::from_utf8_lossy(&salida.stderr).to_string(),
    )
}

/// A temporary directory for the run.
fn temporal(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("md_herr_tel_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create the temporary directory");
    dir
}

#[test]
fn t1_tel_01_los_nueve_binarios_existen() {
    for nombre in [
        "md-subir-binario-movil",
        "md-completar-subida-movil",
        "md-levantar-instancia",
        "md-kernel-backup-drive",
        "md-nh-backup-phone",
        "md-swift-drive-pull",
        "md-swift-extract",
        "md-backup-prueba",
        "md-backup-prueba-launch",
    ] {
        let _ = require_bin(nombre);
    }
}

#[test]
fn t1_tel_02_subir_sin_argumento_es_error_de_uso() {
    let bin = require_bin("md-subir-binario-movil");
    let dir = temporal("subir");
    let (rc, _out, err) = correr(&bin, &[], &dir);
    assert_eq!(rc, 1, "the upload without a file must fail with 1");
    assert!(
        err.contains("md-subir-binario-movil <local_file>"),
        "the usage is missing:\n{err}"
    );
}

#[test]
fn t1_tel_03_completar_sin_argumento_es_error_de_uso() {
    let bin = require_bin("md-completar-subida-movil");
    let dir = temporal("completar");
    let (rc, _out, err) = correr(&bin, &[], &dir);
    assert_eq!(rc, 1, "the completion without a file must fail with 1");
    assert!(
        err.contains("md-completar-subida-movil <local_file>"),
        "the usage is missing:\n{err}"
    );
}

#[test]
fn t1_tel_04_levantar_con_un_orden_desconocido_es_2() {
    let bin = require_bin("md-levantar-instancia");
    let dir = temporal("levantar");
    let (rc, _out, err) = correr(&bin, &["orden-inventada"], &dir);
    assert_eq!(rc, 2, "an unknown order must fail with 2");
    assert!(
        err.contains("{diagnostico|movil|relay}"),
        "the usage is missing:\n{err}"
    );
}

#[test]
fn t1_tel_05_kernel_sin_credenciales_aborta() {
    let bin = require_bin("md-kernel-backup-drive");
    let dir = temporal("kernel");
    let (rc, out, _err) = correr(&bin, &[], &dir);
    assert_eq!(rc, 1, "without the credential of Drive it must abort with 1");
    assert!(
        out.contains("ABORT: falta"),
        "the abort is missing:\n{out}"
    );
}

#[test]
fn t1_tel_06_nh_con_una_fase_desconocida_aborta() {
    let bin = require_bin("md-nh-backup-phone");
    let dir = temporal("nh");
    let (rc, out, _err) = correr(&bin, &["fase-inventada"], &dir);
    assert_eq!(rc, 1, "an unknown phase must fail with 1");
    assert!(
        out.contains("fase desconocida: fase-inventada"),
        "the phase is missing:\n{out}"
    );
}

#[test]
fn t1_tel_07_swift_pull_sin_token_es_2() {
    let bin = require_bin("md-swift-drive-pull");
    let dir = temporal("swift-pull");
    let (rc, out, _err) = correr(&bin, &[], &dir);
    assert_eq!(rc, 2, "without the token of Drive it must fail with 2");
    assert!(
        out.contains("FALTA EL TOKEN de Google Drive."),
        "the help of the token is missing:\n{out}"
    );
}

#[test]
fn t1_tel_08_swift_extract_sin_clave_es_2() {
    let bin = require_bin("md-swift-extract");
    let dir = temporal("swift-extract");
    // The key file does NOT exist: the tool must stop before the beacon of
    // the LAN (the file of the key is the first thing that it reads).
    let clave = dir.join("no-hay-clave");
    let salida = Command::new(&bin)
        .current_dir(&dir)
        .env("MD_KEY_FILE", &clave)
        .output()
        .expect("run md-swift-extract");
    let rc = salida.status.code().unwrap_or(-1);
    let out = String::from_utf8_lossy(&salida.stdout).to_string();
    assert_eq!(rc, 2, "without the API key it must fail with 2");
    assert!(
        out.contains("no hay clave API en"),
        "the missing key is missing:\n{out}"
    );
}

#[test]
fn t1_tel_09_el_lanzador_sin_el_prefijo_aborta() {
    let _guard = PREFIJO.lock().unwrap_or_else(|e| e.into_inner());
    let bin = require_bin("md-backup-prueba-launch");
    let dir = temporal("launch");
    // The prefix of the daemon does NOT exist: the launcher must abort.
    let _ = fs::remove_dir_all("/data/local/tmp/megadaemon");
    let (rc, _out, err) = correr(&bin, &[], &dir);
    assert_eq!(rc, 1, "without the prefix of the daemon it must fail with 1");
    assert!(
        err.contains("does not exist"),
        "the abort is missing:\n{err}"
    );
}

#[test]
fn t1_tel_10_la_prueba_de_backup_recorre_los_pasos() {
    let _guard = PREFIJO.lock().unwrap_or_else(|e| e.into_inner());
    let bin = require_bin("md-backup-prueba");
    let dir = temporal("prueba");
    // `/bin/true` stands for the engine of the backup: the test of the
    // harness does not need the real one.
    let (rc, out, _err) = correr(&bin, &["/bin/true"], &dir);
    assert_eq!(rc, 0, "the harness must end well:\n{out}");
    for paso in [
        "=== ESTADO ANTES ===",
        "=== SUBIDA PIPELINING (upload --create) ===",
        "=== COMPARACION ===",
        "=== ESTADO DESPUES ===",
        "=== LIMPIEZA ===",
    ] {
        assert!(out.contains(paso), "the step '{paso}' is missing:\n{out}");
    }
    assert!(
        out.contains("=== FIN (log en"),
        "the final step is missing:\n{out}"
    );
}
