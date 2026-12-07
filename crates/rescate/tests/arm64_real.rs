//! The test of the rescue against a REAL ARM64 binary.
//!
//! MEASURED (2026-12-07): the sandbox and the CI runners are x86_64, and the
//! Android ARM64 binary needs bionic, so it CANNOT run there: until now the
//! smoke test of the rescue had only been proven with a fake daemon.
//!
//! This test is the one that uses the REAL binary:
//!
//!   * the environment variable ~MD_RESCATE_ARM64_BIN~ points at an ARM64
//!     binary (in the CI: the release asset of the daemon, executed under
//!     qemu-user-static with binfmt);
//!   * the test starts it in a sandbox and demands that it answers
//!     ~/health~ with 200 and with ITS OWN sha256;
//!   * and with a TRUNCATED copy of the SAME binary (a real ARM64 binary
//!     that does NOT start) it demands that the test FAILS: that is the
//!     rollback path of the rescue.
//!
//! Without the environment variable the test is SKIPPED (it is not a
//! failure: the normal CI has no ARM64 binary).

use std::path::PathBuf;
use std::time::Duration;

use megadaemon_rescate::checksum;
use megadaemon_rescate::decision::{self, Smoke};
use megadaemon_rescate::probe::HttpProbe;
use megadaemon_rescate::smoke;

/// The real ARM64 binary to test (empty = the test is skipped).
fn binario_real() -> Option<PathBuf> {
    std::env::var("MD_RESCATE_ARM64_BIN")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// A temporary directory for the sandbox of the test.
fn tmpdir(nombre: &str) -> PathBuf {
    let base =
        std::env::temp_dir().join(format!("mdrescate-arm64-{nombre}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&base);
    base
}

/// The REAL ARM64 binary starts, answers /health and publishes its own sha.
#[test]
fn el_binario_arm64_real_arranca_y_publica_su_sha() {
    let Some(binario) = binario_real() else {
        eprintln!(
            "MD_RESCATE_ARM64_BIN no esta: el test del binario ARM64 real se SALTA (no es un fallo)"
        );
        return;
    };
    let sha = checksum::sha256_file(&binario).expect("se puede leer el binario");
    let dir = tmpdir("ok");
    let request = smoke::SmokeRequest {
        binary: binario,
        expected_sha256: sha.clone(),
        port: smoke::free_port().expect("hay un puerto libre"),
        timeout: Duration::from_secs(60),
        sandbox: dir.join("sandbox"),
    };
    let report = smoke::run(&request, &HttpProbe::new());
    assert!(
        report.ok,
        "el binario ARM64 real no paso la prueba: {}",
        report.reason
    );
    assert_eq!(report.http_status, Some(200));
    assert_eq!(report.reported_sha256.as_deref(), Some(sha.as_str()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The SAME REAL ARM64 binary, truncated, does NOT start: the test has to
/// fail and the verdict has to be the ROLLBACK (nothing is installed).
#[test]
fn un_binario_arm64_real_que_no_arranca_hace_rollback() {
    let Some(binario) = binario_real() else {
        eprintln!(
            "MD_RESCATE_ARM64_BIN no esta: el test del binario ARM64 real se SALTA (no es un fallo)"
        );
        return;
    };
    let dir = tmpdir("roto");
    let roto = dir.join("megadaemon-core-roto");
    let datos = std::fs::read(&binario).expect("se puede leer el binario");
    // The first 64 KiB of an ELF is the header: with the file cut there it
    // is NOT a program anymore, and the kernel/qemu refuses to run it.
    let corte = datos.len().min(64 * 1024);
    std::fs::write(&roto, &datos[..corte]).expect("se puede escribir el corte");
    std::os::unix::fs::PermissionsExt::set_mode(
        &std::fs::metadata(&roto).expect("metadata").permissions(),
        0o755,
    );
    let sha = checksum::sha256_file(&roto).expect("se puede leer el corte");
    let request = smoke::SmokeRequest {
        binary: roto,
        expected_sha256: sha,
        port: smoke::free_port().expect("hay un puerto libre"),
        timeout: Duration::from_secs(30),
        sandbox: dir.join("sandbox"),
    };
    let report = smoke::run(&request, &HttpProbe::new());
    assert!(
        !report.ok,
        "un binario que no arranca NO puede pasar la prueba"
    );
    assert!(!report.reason.is_empty());
    // The verdict of the rescue with that failure is the ROLLBACK: the
    // binary in service is not touched.
    let veredicto = decision::decide(
        &megadaemon_rescate::decision::Verification::Ok {
            sha256: "00".repeat(32),
        },
        &Smoke::Failed {
            reason: report.reason.clone(),
        },
    );
    assert_eq!(veredicto, decision::Decision::Rollback);
    let _ = std::fs::remove_dir_all(&dir);
}
