// ! The bank of the energy policy.
//!
//! WHAT IT PROVES
//! ---------------
//! 1. The policy of the canonical copy (this crate) gives the MEASURED class
//!    of every scenario (the brightness flicker of 2026-11-27 included).
//! 2. The binary exits 0 when the bank is green and 1 when it is NOT: a
//!    failure NEVER exits 0 (that is the "lie path" of the method).
//! 3. The TWO other copies (the shell of the Magisk service and the daemon)
//!    have the SAME thresholds as the canonical one: that is the hole this
//!    crate closes (the shell bank only proved the shell copy).

use megadaemon_energia::{umbrales_del_daemon, umbrales_del_shell, Umbrales};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The root of the repository (the crate lives in `crates/energia`).
fn raiz_repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("the root of the repository")
        .to_path_buf()
}

/// The binary of the crate (the same one the CI runs).
fn binario() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_md-energia"))
}

#[test]
fn el_banco_de_los_escenarios_es_verde() {
    let fallos = megadaemon_energia::verificar_escenarios(&Umbrales::default());
    assert!(
        fallos.is_empty(),
        "the bank of the policy is red: {:?}",
        fallos
    );
}

#[test]
fn el_binario_del_banco_sale_con_cero() {
    let salida = Command::new(binario()).arg("check").output().expect("md-energia");
    let stdout = String::from_utf8_lossy(&salida.stdout);
    assert!(
        salida.status.success(),
        "md-energia check must exit 0 when the bank is green:\n{}",
        stdout
    );
    assert!(stdout.contains("RESULT: 0 failure(s)"), "{}", stdout);
}

#[test]
fn la_mentira_hace_rojo() {
    // The scenario is right but the expectation is wrong: the tool has to
    // say FALLO and exit 1.  A tool that exits 0 when the thing failed is
    // the bug this lane is fixing.
    let salida = Command::new(binario())
        .args(["comprobar", "90", "45", "1000000", "Discharging", "normal", "normal"])
        .output()
        .expect("md-energia");
    let stdout = String::from_utf8_lossy(&salida.stdout);
    assert!(
        !salida.status.success(),
        "a wrong expectation must NOT exit 0:\n{}",
        stdout
    );
    assert!(stdout.contains("FALLO"), "{}", stdout);
}

#[test]
fn la_clase_se_imprime() {
    let salida = Command::new(binario())
        .args(["classify", "90", "45", "1000000", "Discharging", "normal"])
        .output()
        .expect("md-energia");
    let stdout = String::from_utf8_lossy(&salida.stdout);
    assert!(salida.status.success());
    assert_eq!(stdout.trim(), "thermal");
}

#[test]
fn la_copia_del_shell_tiene_los_mismos_umbrales() {
    let ruta = raiz_repo().join("deploy/99-megadaemon.sh");
    let texto = std::fs::read_to_string(&ruta)
        .unwrap_or_else(|e| panic!("cannot read {}: {}", ruta.display(), e));
    let u = umbrales_del_shell(&texto).expect("the thresholds of the shell copy");
    assert_eq!(
        u,
        Umbrales::default(),
        "the shell copy of the policy has DIVERGED from the canonical one"
    );
}

#[test]
fn la_copia_del_daemon_tiene_los_mismos_umbrales() {
    let ruta = raiz_repo().join("rust-core/src/mobile/supervisor.rs");
    let texto = std::fs::read_to_string(&ruta)
        .unwrap_or_else(|e| panic!("cannot read {}: {}", ruta.display(), e));
    let u = umbrales_del_daemon(&texto).expect("the thresholds of the daemon copy");
    assert_eq!(
        u,
        Umbrales::default(),
        "the daemon copy of the policy has DIVERGED from the canonical one"
    );
}

#[test]
fn una_copia_que_se_desvia_se_ve() {
    // The check of the divergence has to FAIL when a copy drifts: otherwise
    // it would be a gate that always passes.
    let texto = "            seal_below_pct: 20,\n            thermal_warn_c: 40,\n\
                 thermal_crit_c: 55,\n            thermal_hard_c: 80,\n\
                 ram_floor_kb: 524_288,\n            hyst_ram_kb: 65_536,\n\
                 hyst_c: 3,\n            hyst_pct: 5,\n";
    let u = umbrales_del_daemon(texto).expect("the thresholds of the daemon copy");
    assert_ne!(u, Umbrales::default());
}
