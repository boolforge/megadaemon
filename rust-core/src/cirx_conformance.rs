//! `cirx_conformance` — the conformance of the CIRX reference, run against the
//! integrated engine, and the measured difference between the two.
//!
//! WHAT
//! ---
//! The package holds `lto-decomp/src/cirx_micro_rtl_v2.rs`, the reference
//! implementation of the CIRX stage 1 and stage 2: a concrete interpreter of
//! a subset of AArch64, the construction of the SSA with the dominators of
//! Cooper, Harvey and Kennedy and the frontiers of Cytron, and the emitter of
//! the queries of overlap for SMT-LIB 2.  The daemon integrates it in
//! `rust-core/src/cirx_rtl.rs`, with the normative layer of the version 3.4
//! on top.
//!
//! THE MERGE (2026-12-08)
//! ---------------------
//! The integration DROPPED ten items of the reference, five of them the
//! conformance vectors.  They are now INSIDE `cirx_rtl.rs` (the vectors,
//! the two fixtures of the control flow graph, the helper of the edge values
//! and the deterministic generator), they run against the integrated engine
//! as the tests of the module, and THIS module reports them at runtime
//! through the subcommand `megadaemon-core cirx-conformance`.  There is
//! one definition of each vector, not two.
//!
//! The measured difference is in the constants of this module and it is
//! recomputed by the report of the lane.

use serde::Serialize;

/// The lines of the reference (revision 2).
pub const REFERENCE_LINES: usize = 743;
/// The items of the reference (revision 2).
pub const REFERENCE_ITEMS: usize = 39;
/// The lines of the integrated module (after the merge of the reference).
pub const INTEGRATED_LINES: usize = 2231;
/// The items of the integrated module (after the merge of the reference).
pub const INTEGRATED_ITEMS: usize = 52;

/// The items of the reference that the integration had dropped and that the
/// merge of 2026-12-08 restored.
pub const RESTORED: &[(&str, &str)] = &[
    ("Rng", "the deterministic generator of the reference (now Rng64)"),
    ("edge_values", "the helper of the edge values of the flags"),
    ("t_cond_semantics", "the sweep of the flags over the edge values and 20 000 random pairs"),
    ("t_memory", "the signed load, the overlap that wraps around and the read of a memory that was never written"),
    ("t_exec", "the program of 64 bits, the zero extension of 32 bits and the call with its return address"),
    ("diamond", "the fixture of the control flow graph with a diamond"),
    ("loop_cfg", "the fixture of the control flow graph with a loop"),
    ("t_ssa", "the frontiers of the dominance, the phis and the renaming of the clobbers of the call"),
    ("t_smt", "the emitter of the query of overlap"),
];

/// The items that the integration had dropped and that are NOT restored: the
/// runner of the reference is the daemon itself.
pub const NOT_RESTORED: &[(&str, &str)] = &[(
    "main",
    "the runner of the reference: the daemon IS the runner now",
)];

/// The items that the normative layer of the version 3.4 added.
pub const ADDED: &[(&str, &str)] = &[
    ("CirxPipelineReport", "the report of the reference pipeline"),
    (
        "verify_badge_closure",
        "the check of the closure of the badge",
    ),
    (
        "compute_risk_score",
        "the normative risk score of the section 6.1",
    ),
    (
        "route_track",
        "the routing of the tracks by the metadata availability",
    ),
    (
        "conformal_quantile",
        "the conformal quantile of the section 7.6",
    ),
    (
        "verify_flag_polarity_8bit",
        "the polarity of the carry of x86 and AArch64",
    ),
    ("run_reference_pipeline", "the pipeline of reference"),
    (
        "cirx_min_reaching_preds",
        "the predicates of the minimum that reaches",
    ),
    ("cirx_track_a_min", "the minimum of the track A"),
    ("cirx_track_a2_min", "the minimum of the track A prime"),
];

/// One vector of the conformance.
#[derive(Debug, Clone, Serialize)]
pub struct Vector {
    /// The name of the vector.
    pub name: String,
    /// The function of the reference that the vector comes from.
    pub origin: String,
    /// The defects of the revision 1 that the vector covers.
    pub defects: Vec<String>,
    /// Whether the vector passed against the integrated engine.
    pub passed: bool,
    /// What the vector measured.
    pub detail: String,
}

/// Runs the five vectors of the reference against the integrated engine.
///
/// The vectors live in `crate::cirx_rtl` (they are the tests of the
/// module): this function runs them and reports them.
pub fn run() -> Vec<Vector> {
    let mut out: Vec<Vector> = Vec::new();
    let vectors: Vec<(&str, &str, Vec<&str>, fn() -> Result<String, String>)> = vec![
        (
            "flags",
            "t_cond_semantics",
            vec![],
            crate::cirx_rtl::vector_cond_semantics,
        ),
        (
            "memory",
            "t_memory",
            vec![
                "the signed load of 64 bits panicked in the debug builds",
                "the overlap that wraps around",
                "the read of a memory that was never written",
            ],
            crate::cirx_rtl::vector_memory,
        ),
        (
            "interpreter",
            "t_exec",
            vec!["the write of 32 bits did not zero-extend"],
            crate::cirx_rtl::vector_exec,
        ),
        (
            "ssa",
            "t_ssa",
            vec!["the call did not rename its clobbers"],
            crate::cirx_rtl::vector_ssa,
        ),
        ("smt", "t_smt", vec![], crate::cirx_rtl::vector_smt),
    ];
    for (name, origin, defects, vector) in vectors {
        match vector() {
            Ok(detail) => out.push(Vector {
                name: name.to_string(),
                origin: origin.to_string(),
                defects: defects.iter().map(|d| d.to_string()).collect(),
                passed: true,
                detail,
            }),
            Err(error) => out.push(Vector {
                name: name.to_string(),
                origin: origin.to_string(),
                defects: defects.iter().map(|d| d.to_string()).collect(),
                passed: false,
                detail: error,
            }),
        }
    }
    out
}

/// The entry point of the subcommand.
pub fn dispatch(_args: &[String]) -> i32 {
    let vectors = run();
    let passed = vectors.iter().filter(|v| v.passed).count();
    let report = serde_json::json!({
        "tool": "cirx-conformance",
        "reference_lines": REFERENCE_LINES,
        "reference_items": REFERENCE_ITEMS,
        "integrated_lines": INTEGRATED_LINES,
        "integrated_items": INTEGRATED_ITEMS,
        "restored": RESTORED,
        "not_restored": NOT_RESTORED,
        "added": ADDED,
        "vectors": vectors,
        "passed": passed,
        "total": vectors.len(),
        "exit_code": if passed == vectors.len() { 0 } else { 1 },
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_default()
    );
    if passed == vectors.len() {
        0
    } else {
        1
    }
}
