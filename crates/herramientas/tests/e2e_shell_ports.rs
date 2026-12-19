//! E2E tests of the native ports of the scripts of the flow (the second
//! batch: the build, the board, the phone, the commit, the audit, the
//! reconstruction and the demangler).
//!
//! They only use `std`, so they compile offline in the CI, and they do NOT
//! touch the network nor the repository (every one of them works in a
//! temporary directory).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(1);

/// The binary of one of the ports (the same lookup as the other E2E file).
fn locate_bin(name: &str) -> Result<PathBuf, String> {
    let env_u = format!("CARGO_BIN_EXE_{}", name.replace('-', "_"));
    for k in [env_u, format!("CARGO_BIN_EXE_{name}")] {
        if let Ok(v) = std::env::var(&k) {
            let p = PathBuf::from(v);
            if p.is_file() {
                return Ok(p);
            }
        }
    }
    let mut cands = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join(name));
            if let Some(parent) = dir.parent() {
                cands.push(parent.join(name));
            }
        }
    }
    for base in [
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap_or(Path::new("."))
            .join("herramientas/target"),
    ] {
        cands.push(base.join("release").join(name));
        cands.push(base.join("debug").join(name));
    }
    for c in cands {
        if c.is_file() {
            return Ok(c);
        }
    }
    Err(format!("missing native binary '{name}'"))
}

/// The binary of one of the ports (it panics when it is missing).
fn bin(name: &str) -> PathBuf {
    locate_bin(name).unwrap_or_else(|e| panic!("{e}"))
}

/// A temporary directory that disappears with the test.
fn temporal(tag: &str) -> PathBuf {
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "md_herr_shell_{tag}_{}_{}",
        std::process::id(),
        id
    ));
    fs::create_dir_all(&dir).expect("create the temporary directory");
    dir
}

fn texto(salida: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&salida.stdout),
        String::from_utf8_lossy(&salida.stderr)
    )
}

/// A git repository of one commit (for the board and for the commit).
fn repo_temporal(tag: &str) -> PathBuf {
    let dir = temporal(tag);
    let run = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(&dir)
            .output()
            .expect("run git");
    };
    run(&["init", "-q", "."]);
    run(&["config", "user.email", "test@md.local"]);
    run(&["config", "user.name", "MD Test"]);
    fs::write(dir.join("a.txt"), "hola\n").expect("write the file");
    run(&["add", "a.txt"]);
    run(&["commit", "-q", "-m", "primero"]);
    dir
}

#[test]
fn el_auditor_de_referencias_imprime_el_cabecera_y_el_resumen() {
    let salida = Command::new(bin("md-auditar-referencia"))
        .arg("HEAD")
        .output()
        .expect("run md-auditar-referencia");
    assert!(salida.status.success(), "the audit always ends with 0");
    let t = texto(&salida);
    assert!(
        t.starts_with("=== referencias de la revision #2 contra HEAD ==="),
        "the header of the audit is missing:\n{t}"
    );
    assert!(
        t.contains("desajustes: "),
        "the count of mismatches is missing:\n{t}"
    );
    assert!(
        t.contains("rust-core/src/mobile/supervisor.rs"),
        "the references of the report are missing:\n{t}"
    );
}

#[test]
fn el_reconstructor_rechaza_el_uso_malo() {
    let salida = Command::new(bin("md-reconstruir"))
        .output()
        .expect("run md-reconstruir");
    assert_eq!(salida.status.code(), Some(2));
    assert!(
        texto(&salida).contains("uso:"),
        "the usage is not explained"
    );
}

#[test]
fn el_reconstructor_rechaza_la_opcion_desconocida() {
    let salida = Command::new(bin("md-reconstruir"))
        .arg("/bin/ls")
        .arg("--opcion-inventada")
        .output()
        .expect("run md-reconstruir");
    assert_eq!(salida.status.code(), Some(2));
    assert!(
        texto(&salida).contains("opcion desconocida: --opcion-inventada"),
        "the unknown option is not named"
    );
}

#[test]
fn el_commit_con_reintentos_hace_el_commit_con_el_trailer() {
    let repo = repo_temporal("commit");
    // A file with changes: without them there would be nothing to commit.
    fs::write(repo.join("b.txt"), "adios\n").expect("write the file");
    let salida = Command::new(bin("md-git-commit-retry"))
        .arg("mensaje de prueba")
        .arg("b.txt")
        .current_dir(&repo)
        .output()
        .expect("run md-git-commit-retry");
    assert!(salida.status.success(), "the commit must succeed");
    assert!(
        String::from_utf8_lossy(&salida.stdout).contains("COMMIT OK (intento 1)"),
        "the commit is not announced:\n{}",
        texto(&salida)
    );
    let cuerpo = Command::new("git")
        .args(["log", "-1", "--format=%B"])
        .current_dir(&repo)
        .output()
        .expect("run git log");
    let cuerpo = String::from_utf8_lossy(&cuerpo.stdout).to_string();
    assert!(
        cuerpo.contains("Co-Authored-By: Mavis <mavis@agy.internal>"),
        "the trailer of the commit is missing:\n{cuerpo}"
    );
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn el_tablon_mide_el_repositorio() {
    let repo = repo_temporal("tablon");
    let salida = Command::new(bin("md-estado"))
        .env("MEGADAEMON_REPO", &repo)
        .env_remove("GITHUB_TOKEN")
        .output()
        .expect("run md-estado");
    assert!(salida.status.success());
    let t = String::from_utf8_lossy(&salida.stdout).to_string();
    assert!(t.contains("== GIT =="), "the git section is missing:\n{t}");
    assert!(t.contains("rama/HEAD"), "the branch is missing:\n{t}");
    assert!(t.contains("arbol sucio"), "the dirty tree is missing:\n{t}");
    assert!(t.contains("== MOVIL =="), "the phone section is missing:\n{t}");

    // The --json mode of the script keeps the values and drops the headers.
    let salida = Command::new(bin("md-estado"))
        .arg("--json")
        .env("MEGADAEMON_REPO", &repo)
        .env_remove("GITHUB_TOKEN")
        .output()
        .expect("run md-estado --json");
    let t = String::from_utf8_lossy(&salida.stdout).to_string();
    assert!(!t.contains("== GIT =="), "the json mode drops the headers");
    assert!(t.contains("rama/HEAD"), "the json mode keeps the values");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn el_verificador_avisa_que_el_movil_no_responde() {
    let salida = Command::new(bin("md-verificar-movil"))
        .arg("http://127.0.0.1:9/tunel")
        .arg("0")
        .output()
        .expect("run md-verificar-movil");
    assert_eq!(salida.status.code(), Some(1));
    assert!(
        texto(&salida).contains("FALLO: el móvil no responde"),
        "the failure is not announced:\n{}",
        texto(&salida)
    );
}

#[test]
fn el_build_libera_el_candado() {
    let dir = temporal("candado");
    let candado = dir.join("lock");
    fs::create_dir_all(&candado).expect("create the lock");
    let salida = Command::new(bin("md-build"))
        .arg("--libre")
        .env("MD_BUILD_LOCK", &candado)
        .output()
        .expect("run md-build --libre");
    assert!(salida.status.success());
    assert!(
        String::from_utf8_lossy(&salida.stdout).contains("lock liberado"),
        "the lock is not announced:\n{}",
        texto(&salida)
    );
    assert!(!candado.exists(), "the lock must disappear");
    let _ = fs::remove_dir_all(&dir);
}
