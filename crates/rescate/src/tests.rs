// ! The unit tests of the rescue.
//!
// ! They cover the parts that DECIDE: the checksum, the choice of the asset,
// ! the verdict of the test, the state of each step, the journal and the
// ! installation.  NONE of them touches the network: the HTTP client is
// ! behind a trait, so the tests inject a fake one.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::checksum::{self, Checksum, Verification};
use crate::config::{Cli, CliError, Config};
use crate::decision::{self, Decision, Smoke, Verification as Verdict};
use crate::diag;
use crate::health;
use crate::install;
use crate::journal::{self, JournalEntry};
use crate::probe::{Probe, Reply};
use crate::release::{self, Release};
use crate::steps::{Step, StepLog, StepStatus};

// / A temporary directory for the tests.
fn tmpdir(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "mdrescate-{name}-{}-{}",
        std::process::id(),
        journal::now_epoch()
    ));
    let _ = fs::create_dir_all(&base);
    base
}

// / The arguments of the command line, as a vector.
fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// / A probe that answers what the test needs (and NOTHING else: there is no
// / network in the tests of this crate).
struct FakeProbe {
    answer: Option<(u16, String)>,
}

impl FakeProbe {
    // / A probe that answers 200 with the given body.
    fn ok(body: &str) -> FakeProbe {
        FakeProbe {
            answer: Some((200, body.to_string())),
        }
    }

    // / A probe that does not answer at all.
    fn silent() -> FakeProbe {
        FakeProbe { answer: None }
    }
}

impl Probe for FakeProbe {
    fn get(&self, _url: &str, _timeout: Duration) -> Result<Reply, String> {
        match &self.answer {
            Some((status, body)) => Ok(Reply {
                status: *status,
                body: body.clone(),
            }),
            None => Err("the connection was refused".to_string()),
        }
    }
}

// ---------------------------------------------------------------------------
// THE COMMAND LINE
// ---------------------------------------------------------------------------

// / The flags are read.
# [test]
fn las_banderas_se_leen() {
    let cli = Cli::parse(&args(&[
        "--state-dir",
        "/tmp/state",
        "--install-dir",
        "/tmp/install",
        "--repo",
        "acme/thing",
        "--port",
        "3001",
        "--timeout",
        "30",
        "--check",
        "--restart",
        "--json",
    ]))
    .unwrap();
    assert_eq!(cli.state_dir, Some(PathBuf::from("/tmp/state")));
    assert_eq!(cli.install_dir, Some(PathBuf::from("/tmp/install")));
    assert_eq!(cli.repo.as_deref(), Some("acme/thing"));
    assert_eq!(cli.port, Some(3001));
    assert_eq!(cli.timeout_s, Some(30));
    assert!(cli.check && cli.restart && cli.json);
    assert!(!cli.rollback);
}

// / A flag that needs a value and does not get one is an error.
# [test]
fn un_valor_que_falta_es_un_error() {
    let error = Cli::parse(&args(&["--state-dir"])).unwrap_err();
    assert_eq!(error, CliError::MissingValue("--state-dir"));
}

// / A flag that does not exist is an error.
# [test]
fn una_bandera_desconocida_es_un_error() {
    let error = Cli::parse(&args(&["--borrar-todo"])).unwrap_err();
    assert_eq!(error, CliError::UnknownFlag("--borrar-todo".to_string()));
}

// / A value that cannot be used is an error.
# [test]
fn un_valor_invalido_es_un_error() {
    let error = Cli::parse(&args(&["--port", "cero"])).unwrap_err();
    assert!(matches!(error, CliError::BadValue { flag: "--port", .. }));
    let error = Cli::parse(&args(&["--repo", "sin-arroba"])).unwrap_err();
    assert!(matches!(error, CliError::BadValue { flag: "--repo", .. }));
}

// / Without arguments the paths are the ones of the phone.
# [test]
fn los_valores_por_defecto_son_los_del_movil() {
    let cli = Cli::parse(&[]).unwrap();
    let config = Config::resolve(&cli, &|_| None);
    assert_eq!(
        config.state_dir,
        PathBuf::from("/data/adb/megadaemon/state")
    );
    assert_eq!(config.install_dir, PathBuf::from("/data/adb/megadaemon"));
    assert_eq!(config.repo, "boolforge/megadaemon");
    assert_eq!(config.port, 9090);
    assert_eq!(config.timeout_s, 60);
}

// / The command line wins over the environment.
# [test]
fn la_linea_de_comandos_manda_sobre_el_entorno() {
    let cli = Cli::parse(&args(&["--state-dir", "/tmp/gana"])).unwrap();
    let env = |key: &str| match key {
        "MEGADAEMON_STATE_DIR" => Some("/tmp/ambiente".to_string()),
        "MEGADAEMON_PREFIX" => Some("/tmp/prefijo".to_string()),
        "MEGADAEMON_COCKPIT_PORT" => Some("4000".to_string()),
        _ => None,
    };
    let config = Config::resolve(&cli, &env);
    assert_eq!(config.state_dir, PathBuf::from("/tmp/gana"));
    // The ones that are not in the command line come from the environment.
    assert_eq!(config.install_dir, PathBuf::from("/tmp/prefijo"));
    assert_eq!(config.port, 4000);
}

// / The paths of the installation are derived from the configuration.
# [test]
fn las_rutas_del_binario_esta_bien() {
    let cli = Cli::parse(&args(&["--install-dir", "/tmp/inst"])).unwrap();
    let config = Config::resolve(&cli, &|_| None);
    assert_eq!(
        config.binary_path(),
        PathBuf::from("/tmp/inst/megadaemon-core")
    );
    assert_eq!(
        config.prev_path(),
        PathBuf::from("/tmp/inst/megadaemon-core.prev")
    );
    assert_eq!(
        config.new_path(),
        PathBuf::from("/tmp/inst/megadaemon-core.new")
    );
    assert_eq!(
        config.tmp_dir(),
        PathBuf::from("/data/adb/megadaemon/state/tmp")
    );
    assert_eq!(config.health_url(), "http://127.0.0.1:9090/health");
}

// ---------------------------------------------------------------------------
// THE SHA-256
// ---------------------------------------------------------------------------

// / The known vector of the SHA-256.
# [test]
fn el_sha256_de_abc_es_el_conocido() {
    assert_eq!(
        checksum::sha256_bytes(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        checksum::sha256_bytes(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

// / The hash of a file is the hash of its bytes.
# [test]
fn el_sha256_de_un_fichero_es_el_de_sus_bytes() {
    let dir = tmpdir("fichero");
    let path = dir.join("datos");
    fs::write(&path, b"abc").unwrap();
    assert_eq!(
        checksum::sha256_file(&path).unwrap(),
        checksum::sha256_bytes(b"abc")
    );
}

// / The format of the published file is read.
# [test]
fn el_formato_del_sha256_se_lee() {
    let text = "ccb3b39e231a2ea589f95165dc7cc40c9b8dec65c50ef18dd822bdd1dbb6802f  dist/megadaemon-core-android-arm64\n";
    let parsed: Checksum = checksum::parse_checksum(text).unwrap();
    assert_eq!(
        parsed.sha256,
        "ccb3b39e231a2ea589f95165dc7cc40c9b8dec65c50ef18dd822bdd1dbb6802f"
    );
    assert_eq!(
        parsed.file_name.as_deref(),
        Some("megadaemon-core-android-arm64")
    );
}

// / The marker of the binary mode and the final CRLF are tolerated.
# [test]
fn el_formato_del_sha256_tolera_los_detalles() {
    let sha = "ccb3b39e231a2ea589f95165dc7cc40c9b8dec65c50ef18dd822bdd1dbb6802f";
    let parsed = checksum::parse_checksum(&format!("{sha} *megadaemon-core\r\n")).unwrap();
    assert_eq!(parsed.sha256, sha);
    assert_eq!(parsed.file_name.as_deref(), Some("megadaemon-core"));
    // A file with only the hash is accepted (the name is unknown).
    let parsed = checksum::parse_checksum(&format!("{sha}\n")).unwrap();
    assert_eq!(parsed.sha256, sha);
    assert!(parsed.file_name.is_none());
}

// / A checksum that cannot be understood is an error (never a "good" one).
# [test]
fn un_sha256_invalido_es_un_error() {
    assert!(checksum::parse_checksum("no es un hash\n").is_err());
    assert!(checksum::parse_checksum("abc\n").is_err());
    assert!(checksum::parse_checksum("").is_err());
    assert!(checksum::parse_checksum("   \n").is_err());
}

// / The comparison of a file with the published checksum.
# [test]
fn el_choque_de_sha256_se_detecta() {
    let sha = checksum::sha256_bytes(b"abc");
    let good = checksum::verify_bytes(b"abc", &sha);
    assert!(good.ok);
    assert_eq!(good.actual, sha);
    let bad = checksum::verify_bytes(b"abd", &sha);
    assert!(!bad.ok);
    assert!(bad.summary().contains("mismatch"));
}

// ---------------------------------------------------------------------------
// THE RELEASE
// ---------------------------------------------------------------------------

// / The JSON of the API of GitHub is read.
# [test]
fn la_release_de_la_api_se_lee() {
    let json = r#"{
        "tag_name": "v8e0f891",
        "assets": [
            {"id": 1, "name": "megadaemon-core-android-arm64",
             "browser_download_url": "https://example.invalid/a", "size": 43773240},
            {"id": 2, "name": "megadaemon-core-android-arm64.sha256",
             "browser_download_url": "https://example.invalid/b", "size": 101}
        ]
    }"#;
    let release = release::parse_release(json).unwrap();
    assert_eq!(release.tag, "v8e0f891");
    assert_eq!(release.assets.len(), 2);
    assert_eq!(release.assets[0].size, 43773240);
}

// / The exact name wins.
# [test]
fn el_asset_se_elige_por_el_nombre_exacto() {
    let json = r#"{"tag_name":"v1","assets":[
        {"id":1,"name":"megadaemon-core-android-arm64","browser_download_url":"https://x/1","size":10},
        {"id":2,"name":"megadaemon-core-android-arm64.sha256","browser_download_url":"https://x/2","size":1},
        {"id":3,"name":"megadaemon-core-android-arm64-8e0f891","browser_download_url":"https://x/3","size":10},
        {"id":4,"name":"megadaemon-core-android-arm64-8e0f891.sha256","browser_download_url":"https://x/4","size":1}
    ]}"#;
    let release = release::parse_release(json).unwrap();
    let chosen = release::choose_assets(&release, "megadaemon-core-android-arm64").unwrap();
    assert_eq!(chosen.binary.name, "megadaemon-core-android-arm64");
    assert_eq!(chosen.checksum.name, "megadaemon-core-android-arm64.sha256");
}

// / When the exact name is not there, the copy with the commit is used.
# [test]
fn la_variante_con_el_commit_es_el_recurso() {
    let json = r#"{"tag_name":"v1","assets":[
        {"id":3,"name":"megadaemon-core-android-arm64-8e0f891","browser_download_url":"https://x/3","size":10},
        {"id":4,"name":"megadaemon-core-android-arm64-8e0f891.sha256","browser_download_url":"https://x/4","size":1}
    ]}"#;
    let release = release::parse_release(json).unwrap();
    let chosen = release::choose_assets(&release, "megadaemon-core-android-arm64").unwrap();
    assert_eq!(chosen.binary.name, "megadaemon-core-android-arm64-8e0f891");
    // The checksum is ALWAYS the one of the chosen binary (same build).
    assert_eq!(
        chosen.checksum.name,
        "megadaemon-core-android-arm64-8e0f891.sha256"
    );
}

// / A release that does not publish the asset is an error.
# [test]
fn una_release_sin_el_asset_es_un_error() {
    let json = r#"{"tag_name":"v1","assets":[
        {"id":1,"name":"otro-cosa","browser_download_url":"https://x/1","size":10}
    ]}"#;
    let release = release::parse_release(json).unwrap();
    assert!(release::choose_assets(&release, "megadaemon-core-android-arm64").is_err());
    // The binary without its checksum also fails (they come from the same build).
    let json = r#"{"tag_name":"v1","assets":[
        {"id":1,"name":"megadaemon-core-android-arm64","browser_download_url":"https://x/1","size":10}
    ]}"#;
    let release = release::parse_release(json).unwrap();
    assert!(release::choose_assets(&release, "megadaemon-core-android-arm64").is_err());
}

// / The URL of the API carries the token in the header, never in the URL.
# [test]
fn las_urls_estan_bien_hechas() {
    assert_eq!(
        release::api_latest_url("boolforge/megadaemon"),
        "https://api.github.com/repos/boolforge/megadaemon/releases/latest"
    );
    assert_eq!(
        release::api_asset_url("boolforge/megadaemon", 42),
        "https://api.github.com/repos/boolforge/megadaemon/releases/assets/42"
    );
    assert_eq!(
        release::public_asset_url("boolforge/megadaemon", "x"),
        "https://github.com/boolforge/megadaemon/releases/latest/download/x"
    );
}

// / A release that is not a JSON is an error (and not a panic).
# [test]
fn una_release_que_no_es_json_es_un_error() {
    assert!(release::parse_release("esto no es json").is_err());
    assert!(release::parse_release("[]").is_err());
}

// ---------------------------------------------------------------------------
// THE HEALTH
// ---------------------------------------------------------------------------

// / The daemon's response is read.
# [test]
fn el_health_se_lee() {
    let body = r#"{"status":"ok","version":"13.4.0","build":{"sha256":"CCB3B39E231A2EA589F95165DC7CC40C9B8DEC65C50EF18DD822BDD1DBB6802F","commit":"8e0f891"}}"#;
    let info = health::parse_health(body).unwrap();
    assert_eq!(info.status.as_deref(), Some("ok"));
    assert_eq!(info.version.as_deref(), Some("13.4.0"));
    assert_eq!(info.commit.as_deref(), Some("8e0f891"));
    assert_eq!(
        info.build_sha256.as_deref(),
        Some("ccb3b39e231a2ea589f95165dc7cc40c9b8dec65c50ef18dd822bdd1dbb6802f")
    );
}

// /An answer that doesn't post the hash does NOT add up (it's never a "yes").
# [test]
fn un_health_sin_sha_no_cuadra() {
    let info = health::parse_health(r#"{"status":"ok"}"#).unwrap();
    assert!(info.build_sha256.is_none());
    assert!(!health::sha_matches(
        "ccb3b39e231a2ea589f95165dc7cc40c9b8dec65c50ef18dd822bdd1dbb6802f",
        info.build_sha256.as_deref().unwrap_or("")
    ));
    assert!(!health::sha_matches("", "abc"));
    // The comparison does not care about the case.
    assert!(health::sha_matches(
        "CCB3B39E231A2EA589F95165DC7CC40C9B8DEC65C50EF18DD822BDD1DBB6802F",
        "ccb3b39e231a2ea589f95165dc7cc40c9b8dec65c50ef18dd822bdd1dbb6802f"
    ));
}

// / A health that is not JSON is an error.
# [test]
fn un_health_que_no_es_json_es_un_error() {
    assert!(health::parse_health("no soy json").is_err());
}

// ---------------------------------------------------------------------------
// THE DECISION
// ---------------------------------------------------------------------------

// / A checksum that does not add up ABORT: nothing is installed.
# [test]
fn un_sha_que_no_cuadra_aborta() {
    let decision = decision::decide(
        &Verdict::Mismatch {
            expected: "aa".to_string(),
            actual: "bb".to_string(),
        },
        &Smoke::Ok {
            sha256: "aa".to_string(),
        },
    );
    assert_eq!(decision, Decision::Abort);
    assert_eq!(decision.as_str(), "abort");
    assert!(decision::explain(
        &Verdict::Mismatch {
            expected: "aa".to_string(),
            actual: "bb".to_string(),
        },
        &Smoke::Ok {
            sha256: "aa".to_string()
        }
    )
    .contains("nothing is installed"));
}

// / A failing test ROLLBACKs: the in-service binary is not touched.
# [test]
fn una_prueba_que_falla_hace_rollback() {
    let decision = decision::decide(
        &Verdict::Ok {
            sha256: "aa".to_string(),
        },
        &Smoke::Failed {
            reason: "it did not answer".to_string(),
        },
    );
    assert_eq!(decision, Decision::Rollback);
    assert_eq!(decision.as_str(), "rollback");
}

/// Una prueba que no se pudo hacer también hace ROLLBACK (inconcluso =>
// / nothing is touched).
# [test]
fn una_prueba_que_no_se_puede_hacer_hace_rollback() {
    let decision = decision::decide(
        &Verdict::Ok {
            sha256: "aa".to_string(),
        },
        &Smoke::NotRun {
            reason: "the binary does not run here".to_string(),
        },
    );
    assert_eq!(decision, Decision::Rollback);
}

// / Everything in order INSTALL.
# [test]
fn todo_en_orden_instala() {
    let decision = decision::decide(
        &Verdict::Ok {
            sha256: "aa".to_string(),
        },
        &Smoke::Ok {
            sha256: "aa".to_string(),
        },
    );
    assert_eq!(decision, Decision::Install);
    assert_eq!(decision.as_str(), "install");
}

// ---------------------------------------------------------------------------
// THE STEPS
// ---------------------------------------------------------------------------

// / The state of each step is saved and the worst one rules.
# [test]
fn el_estado_de_cada_paso_se_guarda() {
    let mut steps = StepLog::new();
    steps.record(Step::Diagnose, StepStatus::Ok, "all good");
    steps.record(Step::Download, StepStatus::Warning, "the tunnel is down");
    steps.record(Step::Verify, StepStatus::Ok, "sha256 ok");
    assert_eq!(steps.entries().len(), 3);
    assert_eq!(steps.status_of(Step::Diagnose), Some(StepStatus::Ok));
    assert_eq!(steps.status_of(Step::Download), Some(StepStatus::Warning));
    assert_eq!(steps.status_of(Step::Install), None);
    assert_eq!(steps.detail_of(Step::Verify), Some("sha256 ok"));
    assert_eq!(steps.worst(), StepStatus::Warning);
    assert!(!steps.has_failure());
}

// / A step that fails is a failure (and the worst state says so).
# [test]
fn un_paso_que_falla_manda() {
    let mut steps = StepLog::new();
    steps.record(Step::Test, StepStatus::Failed, "the binary is broken");
    assert!(steps.has_failure());
    assert_eq!(steps.worst(), StepStatus::Failed);
    assert!(!steps.status_of(Step::Test).unwrap().is_ok());
    // The unfinished thing is worse than a warning and better than a failure.
    assert!(StepStatus::Inconclusive.severity() > StepStatus::Warning.severity());
    assert!(StepStatus::Inconclusive.severity() < StepStatus::Failed.severity());
}

// ---------------------------------------------------------------------------
// THE JOURNAL
// ---------------------------------------------------------------------------

// / The journal line is a JSON line with what the boss asked for.
# [test]
fn la_linea_del_journal_es_una_linea_de_json() {
    let entry = JournalEntry {
        ts: 1700000000,
        step: "verify".to_string(),
        ok: true,
        detail: "sha256 ok".to_string(),
    };
    let line = entry.to_json_line();
    assert!(!line.contains('\n'));
    let value: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(value["ts"], 1700000000);
    assert_eq!(value["step"], "verify");
    assert_eq!(value["ok"], true);
    assert_eq!(value["detail"], "sha256 ok");
}

// / The journal grows one line per operation.
# [test]
fn el_journal_crece_una_linea_por_operacion() {
    let dir = tmpdir("journal");
    let path = dir.join("state").join("rescate.log");
    for step in ["diagnose", "download", "verify"] {
        let entry = JournalEntry {
            ts: 1,
            step: step.to_string(),
            ok: true,
            detail: "detail".to_string(),
        };
        journal::append(&path, &entry).unwrap();
    }
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(text.lines().count(), 3);
    for line in text.lines() {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(value["step"].is_string());
        assert!(value["ok"].is_boolean());
    }
}

// ---------------------------------------------------------------------------
// THE INSTALLATION
// ---------------------------------------------------------------------------

// / The installation is atomic and saves the previous binary.
# [test]
fn la_instalacion_es_atomica_y_guarda_el_anterior() {
    let dir = tmpdir("instalacion");
    let install_dir = dir.join("instalacion");
    fs::create_dir_all(&install_dir).unwrap();
    let binary = install_dir.join("megadaemon-core");
    fs::write(&binary, b"old binary").unwrap();
    let source = dir.join("new");
    fs::write(&source, b"new binary").unwrap();
    let expected = checksum::sha256_bytes(b"new binary");

    let report = install::install_atomically(&install_dir, &source, &expected).unwrap();
    assert!(report.installed);
    assert_eq!(report.sha256, expected);
    assert_eq!(
        report.previous_sha256.as_deref(),
        Some(checksum::sha256_bytes(b"old binary").as_str())
    );
    // The new binary is in service and the old one is in the .prev.
    assert_eq!(fs::read(&binary).unwrap(), b"new binary");
    assert_eq!(
        fs::read(install_dir.join("megadaemon-core.prev")).unwrap(),
        b"old binary"
    );
    // There is no half written file left behind.
    assert!(!install_dir.join("megadaemon-core.new").exists());
}

// / A file that does not fit is NOT installed (nothing is written).
# [test]
fn un_fichero_con_otro_sha_no_se_instala() {
    let dir = tmpdir("sha-distinto");
    let install_dir = dir.join("instalacion");
    fs::create_dir_all(&install_dir).unwrap();
    let binary = install_dir.join("megadaemon-core");
    fs::write(&binary, b"old binary").unwrap();
    let source = dir.join("new");
    fs::write(&source, b"new binary").unwrap();

    let result = install::install_atomically(&install_dir, &source, &"00".repeat(32));
    assert!(result.is_err());
    // The binary in service was NOT touched.
    assert_eq!(fs::read(&binary).unwrap(), b"old binary");
    assert!(!install_dir.join("megadaemon-core.prev").exists());
}

// / The rollback returns to the previous binary (and does not delete the .prev).
# [test]
fn el_rollback_vuelve_al_anterior() {
    let dir = tmpdir("rollback");
    let install_dir = dir.join("instalacion");
    fs::create_dir_all(&install_dir).unwrap();
    let binary = install_dir.join("megadaemon-core");
    fs::write(&binary, b"old binary").unwrap();
    let prev = install_dir.join("megadaemon-core.prev");
    fs::write(&prev, b"older binary").unwrap();

    let report = install::rollback_to_prev(&install_dir).unwrap();
    assert!(report.installed);
    assert_eq!(fs::read(&binary).unwrap(), b"older binary");
    // The .prev is still there: it is the way back.
    assert!(prev.exists());
}

// / A rollback without .prev does not touch anything.
# [test]
fn un_rollback_sin_prev_no_toca_nada() {
    let dir = tmpdir("rollback-sin-prev");
    let install_dir = dir.join("instalacion");
    fs::create_dir_all(&install_dir).unwrap();
    let binary = install_dir.join("megadaemon-core");
    fs::write(&binary, b"the only binary").unwrap();

    assert!(install::rollback_to_prev(&install_dir).is_err());
    assert_eq!(fs::read(&binary).unwrap(), b"the only binary");
}

// ---------------------------------------------------------------------------
// THE DIAGNOSIS
// ---------------------------------------------------------------------------

// / The diagnostic reads and does NOT write.
# [test]
fn el_diagnostico_no_escribe_nada() {
    let dir = tmpdir("diagnostico");
    let install_dir = dir.join("instalacion");
    let state_dir = dir.join("estado");
    fs::create_dir_all(&install_dir).unwrap();
    fs::write(install_dir.join("megadaemon-core"), b"binary").unwrap();
    let cli = Cli::parse(&args(&[
        "--install-dir",
        install_dir.to_str().unwrap(),
        "--state-dir",
        state_dir.to_str().unwrap(),
    ]))
    .unwrap();
    let config = Config::resolve(&cli, &|_| None);

    let diagnostics = diag::diagnose(&config, &FakeProbe::silent());
    assert!(!diagnostics.entries().is_empty());
    // The state directory and its tmp were NOT created by the diagnosis.
    assert!(!state_dir.exists());
    // The facts about the binary in service are there.
    let binary_entry = diagnostics
        .entries()
        .iter()
        .find(|e| e.name == "binary in service")
        .unwrap();
    assert!(binary_entry.ok);
}

// / The diagnostic sees the daemon when it answers.
# [test]
fn el_diagnostico_ve_el_daemon() {
    let dir = tmpdir("diagnostico-daemon");
    let install_dir = dir.join("instalacion");
    fs::create_dir_all(&install_dir).unwrap();
    let cli = Cli::parse(&args(&[
        "--install-dir",
        install_dir.to_str().unwrap(),
        "--state-dir",
        dir.join("estado").to_str().unwrap(),
    ]))
    .unwrap();
    let config = Config::resolve(&cli, &|_| None);
    let body = r#"{"status":"ok","build":{"sha256":"ccb3b39e231a2ea589f95165dc7cc40c9b8dec65c50ef18dd822bdd1dbb6802f"}}"#;
    let diagnostics = diag::diagnose(&config, &FakeProbe::ok(body));
    let daemon = diagnostics
        .entries()
        .iter()
        .find(|e| e.name == "daemon")
        .unwrap();
    assert!(daemon.ok);
    assert!(daemon.detail.contains("200"));
}

// / The binary in service is read with its SHA-256.
# [test]
fn el_binario_en_servicio_se_lee() {
    let dir = tmpdir("binario");
    let install_dir = dir.join("instalacion");
    fs::create_dir_all(&install_dir).unwrap();
    fs::write(install_dir.join("megadaemon-core"), b"abc").unwrap();
    assert_eq!(
        install::binary_sha256(&install_dir).as_deref(),
        Some(checksum::sha256_bytes(b"abc").as_str())
    );
}

// / A directory that does not yet exist is judged by its parent.
# [test]
fn un_directorio_que_no_existe_se_juzga_por_su_padre() {
    let dir = tmpdir("futuro");
    let inside = dir.join("a").join("b");
    assert!(diag::can_be_written(&inside));
    assert!(!diag::can_be_written(Path::new("/proc/1/nope")));
}

// / The release that is read is that of the real API (a piece, without a network).
# [test]
fn la_release_real_se_lee() {
    let json = r#"{"tag_name":"v8e0f891","assets":[
        {"id":842774016,"name":"megadaemon-core-android-arm64","browser_download_url":"https://github.com/boolforge/megadaemon/releases/download/v8e0f891/megadaemon-core-android-arm64","size":43773240},
        {"id":842773944,"name":"megadaemon-core-android-arm64.sha256","browser_download_url":"https://github.com/boolforge/megadaemon/releases/download/v8e0f891/megadaemon-core-android-arm64.sha256","size":101},
        {"id":7,"name":"otro","browser_download_url":"https://x/7","size":1}
    ]}"#;
    let release: Release = release::parse_release(json).unwrap();
    assert_eq!(release.tag, "v8e0f891");
    assert_eq!(release.assets.len(), 3);
    let chosen = release::choose_assets(&release, "megadaemon-core-android-arm64").unwrap();
    assert_eq!(chosen.binary.id, 842774016);
    assert_eq!(chosen.checksum.id, 842773944);
}

// / The installed binary has permissions of 755 (the supervisor
// /executes: a 644 does not start).
# [test]
#[cfg(unix)]
fn el_binario_instalado_queda_ejecutable() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmpdir("permisos");
    let install_dir = dir.join("instalacion");
    fs::create_dir_all(&install_dir).unwrap();
    let source = dir.join("new");
    fs::write(&source, b"new binary").unwrap();
    let expected = checksum::sha256_bytes(b"new binary");
    install::install_atomically(&install_dir, &source, &expected).unwrap();
    let mode = fs::metadata(install_dir.join("megadaemon-core"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
}

// / Verification of a real file.
# [test]
fn la_verificacion_de_un_fichero_real() {
    let dir = tmpdir("verificacion");
    let path = dir.join("binario");
    fs::write(&path, b"abc").unwrap();
    let expected = checksum::sha256_bytes(b"abc");
    let good: Verification = checksum::verify_file(&path, &expected).unwrap();
    assert!(good.ok);
    let bad = checksum::verify_file(&path, &"00".repeat(32)).unwrap();
    assert!(!bad.ok);
}
