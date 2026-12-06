// ! The end-to-end test of the binary: a FAKE charge and a FAKE gates binary.
//!
// ! WHY A FAKE
//! ----------
//! `cargo check` of `rust-core` dies of OOM in a box of 3 GB, so the
// ! suite of the daemon cannot be run here (the CI is the only compiler of
// ! the big crate).  With a fake charge the WHOLE verdict can be checked in
// ! seconds and without the network: the red that is known, the red that is
// ! unexpected, the compilation error without a binary and the gate that
//! fails.
//!
// ! It also proves the promise of the crate: the binary works on a checkout
//! where `rust-core` has NEVER been compiled (the fake repository has an
//! empty `rust-core/`).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

// / A fake repository: the files the binary reads, a fake charge and a fake
// /binary of the gates.
struct Repo {
    dir: PathBuf,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Repo {
    fn nuevo(nombre: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("md-calidad-e2e-{}-{}", std::process::id(), nombre));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("rust-core")).unwrap();
        fs::create_dir_all(dir.join("tools")).unwrap();
        fs::create_dir_all(dir.join(".github").join("workflows")).unwrap();
        fs::write(
            dir.join(".github").join("workflows").join("build.yml"),
            "name: test\n",
        )
        .unwrap();
        fs::write(
            dir.join("tools").join("ci-known-red.txt"),
            "# the known reds\n\naudit_scout_ui\n",
        )
        .unwrap();
        // The fake binary of the gates.
        let gates = dir
            .join("crates")
            .join("gates")
            .join("target")
            .join("release");
        fs::create_dir_all(&gates).unwrap();
        let bin = gates.join("md-gates");
        fs::write(&bin, "#!/bin/sh\necho \"the gate $1\"\nexit $GATE_RC\n").unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        Repo { dir }
    }

    // / Writes the fake charge.
    fn cargo_falso(&self) {
        let bin = self.dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let script = r#"#!/bin/sh
case "$*" in
  "fmt --check") exit $FAKE_FMT_RC ;;
  clippy*) exit $FAKE_CLIPPY_RC ;;
  *"api_key::"*) echo "test result: ok. 1 passed; 0 failed;"; exit 0 ;;
  *"harness_policy"*) echo "test result: ok. 1 passed; 0 failed;"; exit 0 ;;
  *"crates/redact"*) echo "test result: ok. 3 passed; 0 failed;"; exit 0 ;;
  *"crates/webcdp"*) echo "test result: ok. 2 passed; 0 failed;"; exit 0 ;;
  *"crates/herramientas"*) echo "test result: ok. 7 passed; 0 failed;"; exit 0 ;;
  *"--no-fail-fast"*)
    case "$FAKE_CARGO_MODE" in
      green)
        echo "     Running tests/ok.rs"
        echo "test result: ok. 5 passed; 0 failed; 0 ignored;"
        exit 0 ;;
      known_red)
        echo "     Running tests/audit_scout_ui.rs"
        echo "test result: FAILED. 0 passed; 1 failed; 0 ignored;"
        echo "     Running tests/ok.rs"
        echo "test result: ok. 5 passed; 0 failed; 0 ignored;"
        exit 101 ;;
      unexpected_red)
        echo "     Running tests/malo.rs"
        echo "test result: FAILED. 0 passed; 1 failed; 0 ignored;"
        exit 101 ;;
      compile_error)
        echo "error[E0433]: failed to resolve: use of undeclared crate or module"
        echo " --> src/lib.rs:1:1"
        exit 101 ;;
      *)
        exit 0 ;;
    esac ;;
esac
exit 0
"#;
        let ruta = bin.join("cargo");
        fs::write(&ruta, script).unwrap();
        fs::set_permissions(&ruta, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

// / The environment of the fakes: the defaults of the scripts.
fn entorno(repo: &Repo, modo: &str) -> Vec<(String, String)> {
    vec![
        (
            "MEGADAEMON_REPO".to_string(),
            repo.dir.display().to_string(),
        ),
        (
            "PATH".to_string(),
            format!(
                "{}:{}",
                repo.dir.join("bin").display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        ),
        ("FAKE_CARGO_MODE".to_string(), modo.to_string()),
        ("FAKE_FMT_RC".to_string(), "0".to_string()),
        ("FAKE_CLIPPY_RC".to_string(), "0".to_string()),
        ("GATE_RC".to_string(), "0".to_string()),
    ]
}

// / Runs the binary and returns its exit code and everything is printed.
fn correr(repo: &Repo, modo: &str, extra: &[&str]) -> (i32, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_md-calidad"));
    cmd.args(extra);
    for (k, v) in entorno(repo, modo) {
        cmd.env(k, v);
    }
    let salida = cmd.current_dir(&repo.dir).output().unwrap();
    let mut texto = String::from_utf8_lossy(&salida.stdout).to_string();
    texto.push_str(&String::from_utf8_lossy(&salida.stderr));
    (salida.status.code().unwrap_or(-1), texto)
}

// / Runs the binary with some variables of the fakes changed.
fn correr_con(repo: &Repo, modo: &str, extra: &[&str], cambios: &[(&str, &str)]) -> (i32, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_md-calidad"));
    cmd.args(extra);
    for (k, v) in entorno(repo, modo) {
        cmd.env(k, v);
    }
    for (k, v) in cambios {
        cmd.env(k, v);
    }
    let salida = cmd.current_dir(&repo.dir).output().unwrap();
    let mut texto = String::from_utf8_lossy(&salida.stdout).to_string();
    texto.push_str(&String::from_utf8_lossy(&salida.stderr));
    (salida.status.code().unwrap_or(-1), texto)
}

# [test]
fn todo_en_verde_pasa() {
    let repo = Repo::nuevo("verde");
    repo.cargo_falso();
    let (codigo, texto) = correr(&repo, "green", &["all"]);
    assert_eq!(codigo, 0, "{}", texto);
    assert!(texto.contains("QUALITY: PASS"), "{}", texto);
    // Every step ran.
    for id in [
        "fmt",
        "clippy",
        "redact",
        "webcdp",
        "herramientas",
        "suite",
        "api_key",
        "harness_policy",
        "higiene",
        "yaml",
        "lang",
        "estado_state",
        "estado_reference",
    ] {
        assert!(
            texto.contains(id),
            "the step {} did not run:\n{}",
            id,
            texto
        );
    }
    // The gates were invoked with their subcommand (the fake binary echoes
    // it): a gate without its subcommand is a gate that does nothing.
    for gate in ["higiene", "yaml", "lang", "estado"] {
        assert!(
            texto.contains(&format!("the gate {}", gate)),
            "the gate {} did not run:\n{}",
            gate,
            texto
        );
    }
}

# [test]
fn un_rojo_conocido_no_bloquea() {
    let repo = Repo::nuevo("conocido");
    repo.cargo_falso();
    let (codigo, texto) = correr(&repo, "known_red", &["all"]);
    assert_eq!(codigo, 0, "{}", texto);
    assert!(
        texto.contains("the only reds are the known ones"),
        "{}",
        texto
    );
    assert!(texto.contains("KNOWN red"), "{}", texto);
    assert!(texto.contains("QUALITY: PASS"), "{}", texto);
}

# [test]
fn un_rojo_inesperado_bloquea_y_nombra_el_binario() {
    let repo = Repo::nuevo("inesperado");
    repo.cargo_falso();
    let (codigo, texto) = correr(&repo, "unexpected_red", &["all"]);
    assert_eq!(codigo, 1, "{}", texto);
    assert!(texto.contains("UNEXPECTED red tests: malo"), "{}", texto);
    assert!(texto.contains("QUALITY: FAIL"), "{}", texto);
    // The output of the red binary is published (the known reds were a
    // black box before: nobody could see why they kept failing).
    assert!(texto.contains("the output of malo"), "{}", texto);
}

# [test]
fn un_error_de_compilacion_sin_binario_se_publica() {
    let repo = Repo::nuevo("compilacion");
    repo.cargo_falso();
    let (codigo, texto) = correr(&repo, "compile_error", &["all"]);
    assert_eq!(codigo, 1, "{}", texto);
    assert!(
        texto.contains("the failing binary could not be identified"),
        "{}",
        texto
    );
    assert!(texto.contains("failed to resolve"), "{}", texto);
    assert!(texto.contains("QUALITY: FAIL"), "{}", texto);
}

# [test]
fn el_formato_y_el_clippy_avisan_pero_no_bloquean() {
    let repo = Repo::nuevo("avisos");
    repo.cargo_falso();
    let (codigo, texto) = correr_con(
        &repo,
        "green",
        &["all"],
        &[("FAKE_FMT_RC", "1"), ("FAKE_CLIPPY_RC", "1")],
    );
    assert_eq!(codigo, 0, "{}", texto);
    assert!(texto.contains("WARNING"), "{}", texto);
    assert!(texto.contains("QUALITY: PASS"), "{}", texto);
}

# [test]
fn un_gate_que_falla_bloquea() {
    let repo = Repo::nuevo("gate");
    repo.cargo_falso();
    let (codigo, texto) = correr_con(&repo, "green", &["all"], &[("GATE_RC", "1")]);
    assert_eq!(codigo, 1, "{}", texto);
    assert!(texto.contains("QUALITY: FAIL"), "{}", texto);
}

# [test]
fn la_suite_sola_es_el_mismo_veredicto() {
    let repo = Repo::nuevo("suite");
    repo.cargo_falso();
    let (codigo, texto) = correr(&repo, "unexpected_red", &["suite"]);
    assert_eq!(codigo, 1, "{}", texto);
    assert!(texto.contains("UNEXPECTED red tests: malo"), "{}", texto);
    let (codigo, texto) = correr(&repo, "green", &["suite"]);
    assert_eq!(codigo, 0, "{}", texto);
    assert!(texto.contains("the whole suite is GREEN"), "{}", texto);
}

# [test]
fn los_pasos_se_imprimen_sin_ejecutar_nada() {
    let repo = Repo::nuevo("pasos");
    let (codigo, texto) = correr(&repo, "green", &["steps"]);
    assert_eq!(codigo, 0, "{}", texto);
    assert!(texto.contains("cargo fmt --check"), "{}", texto);
    assert!(texto.contains("md-gates lang --catalogo"), "{}", texto);
    assert!(texto.contains("it does NOT block the job"), "{}", texto);
}

# [test]
fn la_raiz_del_repositorio_se_busca_hacia_arriba() {
    // The binary finds the root by walking up from the current directory
    // (the same rule as the gates).
    let repo = Repo::nuevo("raiz");
    repo.cargo_falso();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_md-calidad"));
    cmd.args(["steps"]).env_remove("MEGADAEMON_REPO");
    let salida = cmd
        .current_dir(repo.dir.join("rust-core"))
        .output()
        .unwrap();
    let texto = String::from_utf8_lossy(&salida.stdout).to_string();
    assert_eq!(salida.status.code().unwrap_or(-1), 0, "{}", texto);
    // There is no ".git" in the fake repository: the root is the current
    // directory, so the workflows are not found and the gate of YAML has no
    // files.  The step still exists.
    assert!(texto.contains("md-gates yaml"), "{}", texto);
}
