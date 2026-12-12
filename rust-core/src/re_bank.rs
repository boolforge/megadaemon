//! `re_bank` — the reproducible bank of the checks.
//!
//! WHAT
//! ---
//! The distribution package holds `lto-decomp/verify/checks_output.md`, the CAPTURED
//! output of the Python checks of the version 3.4.  It is a file: nobody
//! could run it, and nobody could gate on it.  Here the captured output is
//! the GOLDEN FIXTURE of the bank, and the bank compares the Rust engine with
//! it, metric by metric.
//!
//! WHAT IS BETTER, MEASURED
//! -------------------------
//! * The comparison knows WHICH metric it compares and HOW: the counts must
//!   be equal, the coverages are compared with the tolerance of the noise of
//!   the Monte Carlo (0.02 for 40 000 trials).
//! * A metric of the golden that the engine does not produce is a MISMATCH,
//!   never a silent skip.
//! * The bank carries the digest of the golden and of the specification, so
//!   a re-run can be diffed against the previous one.
//! * The fixture travels with the binary: it is compiled in, so the bank runs
//!   on the phone, with no file to lose.

use crate::re_spec::{self, RunOptions, RunReport};
use serde::Serialize;
use std::collections::BTreeMap;

/// The captured output of the prototype: the golden fixture of the bank.
pub const GOLDEN: &str = include_str!("../../lto-decomp/verify/checks_output.md");

/// The tolerance of the coverage: the noise of 40 000 trials is about 0.0015.
pub const COVERAGE_TOLERANCE: f64 = 0.02;

/// One metric of the bank.
#[derive(Debug, Clone, Serialize)]
pub struct Metric {
    /// The check that measured the metric.
    pub check: String,
    /// The name of the metric.
    pub metric: String,
    /// The value of the golden fixture.
    pub golden: String,
    /// The value that the engine measured.
    pub measured: String,
    /// Whether the two agree.
    pub matched: bool,
    /// The tolerance of the comparison, when it has one.
    pub tolerance: Option<f64>,
}

/// The result of the bank.
#[derive(Debug, Clone, Serialize)]
pub struct BankResult {
    /// The tool that produced the result.
    pub tool: String,
    /// The version of the tool.
    pub version: String,
    /// The specification that was checked.
    pub spec: String,
    /// The digest of the specification.
    pub spec_sha256: String,
    /// The digest of the golden fixture.
    pub golden_sha256: String,
    /// The metrics, one by one.
    pub metrics: Vec<Metric>,
    /// The number of metrics that agree.
    pub matched: usize,
    /// The number of metrics that do not agree.
    pub mismatched: usize,
    /// The milliseconds the bank took.
    pub elapsed_ms: u128,
    /// The exit code: 0 when every metric agrees.
    pub exit_code: i32,
}

/// The metrics that the golden fixture declares.
pub fn golden_metrics(text: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut check = String::new();
    for line in text.lines() {
        if line.starts_with("## Check ") {
            let lower = line.to_lowercase();
            check = if lower.contains("overlap") {
                "overlap".to_string()
            } else if lower.contains("polarity") {
                "polarity".to_string()
            } else if lower.contains("alignment") {
                "align".to_string()
            } else if lower.contains("conformal") {
                "conformal".to_string()
            } else if lower.contains("badge") {
                "badges".to_string()
            } else {
                String::new()
            };
            continue;
        }
        if check.is_empty() {
            continue;
        }
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Cases: ") {
            out.insert(format!("{}.cases", check), rest.trim().to_string());
        } else if t.starts_with("Mismatches") {
            if let Some((_, value)) = t.rsplit_once(": ") {
                out.insert(format!("{}.mismatches", check), value.trim().to_string());
            }
        } else if t.ends_with("badge digests verified.") {
            let head = t.trim_end_matches(" badge digests verified.");
            if let Some((a, b)) = head.split_once(" / ") {
                out.insert("badges.verified".to_string(), a.trim().to_string());
                out.insert("badges.total".to_string(), b.trim().to_string());
            }
        } else if check == "conformal" {
            let parts: Vec<&str> = t.split_whitespace().collect();
            if parts.len() == 4 && parts[0].parse::<u64>().is_ok() {
                out.insert(
                    format!("conformal.corrected.{}", parts[0]),
                    parts[2].to_string(),
                );
                out.insert(format!("conformal.v2_2.{}", parts[0]), parts[3].to_string());
            }
        }
    }
    out
}

/// The metrics that the engine measured.
pub fn measured_metrics(report: &RunReport) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for finding in &report.findings {
        let Some(data) = finding.data.as_object() else {
            continue;
        };
        match finding.check.as_str() {
            "overlap" | "polarity" | "align" => {
                if let Some(value) = data.get("cases") {
                    out.insert(
                        format!("{}.cases", finding.check),
                        value.to_string().trim_matches('"').to_string(),
                    );
                }
                if let Some(value) = data.get("mismatches") {
                    out.insert(
                        format!("{}.mismatches", finding.check),
                        value.to_string().trim_matches('"').to_string(),
                    );
                }
            }
            "badges" => {
                // The golden fixture writes "3 / 3 badge digests verified.": the
                // names of the metrics have to be the same on both sides.
                for (key, name) in [("verified", "verified"), ("badges", "total")] {
                    if let Some(value) = data.get(key) {
                        out.insert(
                            format!("badges.{}", name),
                            value.to_string().trim_matches('"').to_string(),
                        );
                    }
                }
            }
            "conformal" => {
                if let Some(rows) = data.get("rows").and_then(|r| r.as_array()) {
                    for row in rows {
                        let Some(n) = row.get("n") else { continue };
                        let n = n.to_string().trim_matches('"').to_string();
                        if let Some(value) = row.get("corrected") {
                            out.insert(
                                format!("conformal.corrected.{}", n),
                                value.to_string().trim_matches('"').to_string(),
                            );
                        }
                        if let Some(value) = row.get("v2_2") {
                            out.insert(
                                format!("conformal.v2_2.{}", n),
                                value.to_string().trim_matches('"').to_string(),
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether two values of a metric agree.
fn agrees(metric: &str, golden: &str, measured: &str) -> (bool, Option<f64>) {
    let tolerance = if metric.starts_with("conformal.") {
        Some(COVERAGE_TOLERANCE)
    } else {
        None
    };
    let g = golden.trim().parse::<f64>().ok();
    let m = measured.trim().parse::<f64>().ok();
    match (g, m, tolerance) {
        (Some(g), Some(m), Some(t)) => ((g - m).abs() <= t, Some(t)),
        (Some(g), Some(m), None) => (g == m, None),
        _ => (golden.trim() == measured.trim(), None),
    }
}

/// Runs the bank over a specification: the engine against the golden fixture.
pub fn run(spec_path: &std::path::Path, golden: &str) -> Result<BankResult, String> {
    let started = std::time::Instant::now();
    let report = re_spec::run_file(spec_path, &RunOptions::default())?;
    let golden_map = golden_metrics(golden);
    let measured_map = measured_metrics(&report);
    let mut metrics: Vec<Metric> = Vec::new();
    let mut matched = 0usize;
    let mut mismatched = 0usize;
    for (key, golden_value) in &golden_map {
        let measured_value = measured_map
            .get(key)
            .cloned()
            .unwrap_or_else(|| "(missing)".to_string());
        let (ok, tolerance) = agrees(key, golden_value, &measured_value);
        if ok {
            matched += 1;
        } else {
            mismatched += 1;
        }
        metrics.push(Metric {
            check: key.split('.').next().unwrap_or("").to_string(),
            metric: key.clone(),
            golden: golden_value.clone(),
            measured: measured_value,
            matched: ok,
            tolerance,
        });
    }
    // A metric that the engine produces and the golden does not have is a
    // mismatch too: it is never skipped in silence.
    for (key, value) in &measured_map {
        if golden_map.contains_key(key) {
            continue;
        }
        mismatched += 1;
        metrics.push(Metric {
            check: key.split('.').next().unwrap_or("").to_string(),
            metric: key.clone(),
            golden: "(absent in the golden fixture)".to_string(),
            measured: value.clone(),
            matched: false,
            tolerance: None,
        });
    }
    Ok(BankResult {
        tool: "re-spec-bank".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        spec: report.spec.clone(),
        spec_sha256: report.spec_sha256.clone(),
        golden_sha256: re_spec::sha256_hex(golden),
        metrics,
        matched,
        mismatched,
        elapsed_ms: started.elapsed().as_millis(),
        exit_code: if mismatched == 0 { 0 } else { 1 },
    })
}

/// The entry point of the subcommand.
pub fn dispatch(args: &[String]) -> i32 {
    let mut spec: Option<String> = None;
    let mut golden: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--golden" => {
                i += 1;
                golden = args.get(i).cloned();
            }
            other => {
                if spec.is_none() && !other.starts_with("--") {
                    spec = Some(other.to_string());
                }
            }
        }
        i += 1;
    }
    let Some(spec) = spec else {
        eprintln!("usage: megadaemon-core re-spec-bank <spec.md> [--golden <file>]");
        return 2;
    };
    let fixture = match &golden {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) => {
                eprintln!("cannot read {}: {}", path, e);
                return 2;
            }
        },
        None => GOLDEN.to_string(),
    };
    let result = match run(std::path::Path::new(&spec), &fixture) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{}", e);
            return 2;
        }
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&result).unwrap_or_default()
    );
    result.exit_code
}
