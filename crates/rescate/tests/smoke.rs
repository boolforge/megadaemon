// ! The test of the SMOKE TEST (the new part of the rescue).
//!
// ! The released binary of the daemon is for ARM64, so it cannot be started
// ! in the IC of an x86 machine.  This test proves the MECHANISM with a fake
// ! daemon that is compiled here with ~rustc~ (no dependency, no network
// ! beyond the loopback): the binary is started, it has to answer ~/health~
// ! with 200 and with the SHA-256 of the file, and a binary that answers
// ! something else has to make the test FAIL.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use megadaemon_rescate::checksum;
use megadaemon_rescate::probe::HttpProbe;
use megadaemon_rescate::smoke;

// / A temporary directory for the test.
fn tmpdir(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("mdrescate-it-{name}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&base);
    base
}

// / Compiles the fake daemon.  None when ~rustc~ is not there (the test is
// /then skipped: it needs a compiler, not the network).
fn compile_fake_daemon(dir: &Path) -> Option<PathBuf> {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake_health.rs");
    let binary = dir.join("fake_health");
    let output = Command::new(&rustc)
        .arg("-O")
        .arg(&fixture)
        .arg("-o")
        .arg(&binary)
        .output()
        .ok()?;
    if !output.status.success() {
        eprintln!(
            "the fake daemon could not be compiled: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        return None;
    }
    Some(binary)
}

// / The binary that answers ~/health~ with the right SHA-256 passes the test.
# [test]
fn el_binario_que_responde_bien_pasa_la_prueba() {
    let dir = tmpdir("smoke-ok");
    let Some(binary) = compile_fake_daemon(&dir) else {
        eprintln!("rustc is not available: the test of the smoke test is skipped");
        return;
    };
    let sha = checksum::sha256_file(&binary).unwrap();
    std::fs::write(dir.join("fake_health.sha256"), &sha).unwrap();

    let port = smoke::free_port().expect("there is a free port");
    let request = smoke::SmokeRequest {
        binary: binary.clone(),
        expected_sha256: sha.clone(),
        port,
        timeout: Duration::from_secs(20),
        sandbox: dir.join("sandbox"),
    };
    let report = smoke::run(&request, &HttpProbe::new());
    assert!(report.ok, "the test failed: {}", report.reason);
    assert_eq!(report.reported_sha256.as_deref(), Some(sha.as_str()));
    assert_eq!(report.http_status, Some(200));
}

// / A binary that answers with ANOTHER SHA-256 does not pass the test (this
// / is the case of a build that is not the one that was published).
# [test]
fn el_binario_que_responde_con_otro_sha_no_pasa_la_prueba() {
    let dir = tmpdir("smoke-otro");
    let Some(binary) = compile_fake_daemon(&dir) else {
        eprintln!("rustc is not available: the test of the smoke test is skipped");
        return;
    };
    std::fs::write(dir.join("fake_health.sha256"), "00".repeat(32)).unwrap();

    let port = smoke::free_port().expect("there is a free port");
    let request = smoke::SmokeRequest {
        binary: binary.clone(),
        expected_sha256: "11".repeat(32),
        port,
        timeout: Duration::from_secs(20),
        sandbox: dir.join("sandbox"),
    };
    let report = smoke::run(&request, &HttpProbe::new());
    assert!(!report.ok, "the test should have failed: {}", report.reason);
    assert!(report.reason.contains("sha256"), "{}", report.reason);
}

// / A file that cannot even be started does not pass the test.
# [test]
fn un_fichero_que_no_arranca_no_pasa_la_prueba() {
    let dir = tmpdir("smoke-no-arranca");
    let binary = dir.join("no-es-un-programa");
    std::fs::write(&binary, b"esto no es un binario").unwrap();
    let request = smoke::SmokeRequest {
        binary: binary.clone(),
        expected_sha256: "22".repeat(32),
        port: smoke::free_port().unwrap_or(34567),
        timeout: Duration::from_secs(5),
        sandbox: dir.join("sandbox"),
    };
    let report = smoke::run(&request, &HttpProbe::new());
    assert!(!report.ok);
    assert!(!report.reason.is_empty());
}
