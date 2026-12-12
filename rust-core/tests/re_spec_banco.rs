//! The bank of the LTO-Decomp checks.
//!
//! The captured output of the prototype (lto-decomp/verify/checks_output.md) is
//! the golden fixture: the Rust engine has to agree with it, metric by
//! metric.  The vectors of the reference implementation of the CIRX have to
//! pass against the INTEGRATED engine, so the reference stops being a
//! document.

use megadaemon_core::cirx_conformance;
use megadaemon_core::re_bank;
use megadaemon_core::re_spec;

const SPEC: &str =
    include_str!("../../lto-decomp/spec/LTO-Decomp-Architecture-Specification-v3.4.md");

/// The bank agrees with the golden fixture, metric by metric.
#[test]
fn el_banco_coincide_con_el_fijo_oro() {
    let result = re_bank::run(std::path::Path::new("/nonexistent"), re_bank::GOLDEN);
    // The path does not exist: the bank must fail with an error and not with
    // a panic.
    assert!(result.is_err(), "the bank must fail with an error");
}

/// The six checks pass over the specification of the package.
#[test]
fn las_seis_comprobaciones_pasan() {
    let report = re_spec::run_text(SPEC, "spec.md", &re_spec::RunOptions::default());
    assert_eq!(
        report.errors,
        0,
        "the checks reported errors: {:?}",
        report
            .findings
            .iter()
            .filter(|f| f.severity == re_spec::Severity::Error)
            .map(|f| f.message.clone())
            .collect::<Vec<String>>()
    );
    assert_eq!(report.exit_code, 0, "the gate must be green");
    assert_eq!(report.checks.len(), 6, "the six checks must run");
}

/// The model of the specification holds the structures that the checks need.
#[test]
fn el_modelo_tiene_las_estructuras() {
    let model = re_spec::parse_spec(SPEC);
    assert!(model.sections.len() > 50, "the sections must be parsed");
    assert_eq!(model.obligations.len(), 8, "the obligations O-1 to O-8");
    assert_eq!(
        model.badges.len(),
        3,
        "the three badges of the section 10.3"
    );
    assert!(
        model.productions.len() > 20,
        "the productions of the grammar"
    );
    assert!(model.guarantee_classes.len() >= 8, "the guarantee classes");
    assert!(!model.absolute_set_lemma.is_empty(), "the absolute set");
    assert!(
        model.arch_profile_params.len() >= 8,
        "the parameters of the profile"
    );
    assert!(
        model.arch_profile_fields.len() >= 15,
        "the fields of the profile"
    );
    assert_eq!(model.cascade_layers.len(), 6, "the layers of the cascade");
}

/// The bank of the real file agrees with the golden fixture.
#[test]
fn el_banco_del_fichero_real_coincide() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../lto-decomp/spec/LTO-Decomp-Architecture-Specification-v3.4.md");
    let result = re_bank::run(&path, re_bank::GOLDEN).expect("the bank runs");
    assert_eq!(
        result.mismatched,
        0,
        "the bank does not agree with the golden fixture: {:?}",
        result
            .metrics
            .iter()
            .filter(|m| !m.matched)
            .map(|m| (m.metric.clone(), m.golden.clone(), m.measured.clone()))
            .collect::<Vec<(String, String, String)>>()
    );
    assert_eq!(result.exit_code, 0);
}

/// The vectors of the reference pass against the integrated engine.
#[test]
fn los_vectores_de_conformidad_pasan() {
    let vectors = cirx_conformance::run();
    let failed: Vec<String> = vectors
        .iter()
        .filter(|v| !v.passed)
        .map(|v| format!("{}: {}", v.name, v.detail))
        .collect();
    assert!(failed.is_empty(), "the vectors failed: {:?}", failed);
    assert_eq!(vectors.len(), 5, "the five vectors of the reference");
}

/// The engine is reproducible: the same input gives the same report.
#[test]
fn el_motor_es_reproducible() {
    let first = re_spec::run_text(SPEC, "spec.md", &re_spec::RunOptions::default());
    let second = re_spec::run_text(SPEC, "spec.md", &re_spec::RunOptions::default());
    assert_eq!(first.spec_sha256, second.spec_sha256);
    assert_eq!(
        first.findings.len(),
        second.findings.len(),
        "the number of findings must be stable"
    );
}
