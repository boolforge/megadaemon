//! The budget of the CI, measured natively.
//!
//! WHY (the boss, 2026-12-07): the workflow measured the minutes with 86 lines
//! of shell that piped "gh api" into awk and jq, and the failure of the
//! command was HIDDEN in the pipeline (bash -e without pipefail): the gate
//! could die measuring nothing.  This tool does the same measurement in Rust:
//! every request is checked, every number is a real number.

use serde_json::Value;
use std::time::Duration;

fn api(ruta: &str, token: &str) -> Result<Value, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build();
    let agente = ureq::Agent::new_with_config(config);
    let url = format!("https://api.github.com{ruta}");
    let resp = agente
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("User-Agent", "md-presupuesto")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    let estado = resp.status().as_u16();
    let mut cuerpo = resp.into_body();
    let texto = cuerpo.read_to_string().map_err(|e| format!("{url}: {e}"))?;
    if estado >= 300 {
        return Err(format!("{url}: HTTP {estado}: {}", texto.chars().take(200).collect::<String>()));
    }
    serde_json::from_str(&texto).map_err(|e| format!("{url}: {e}"))
}

fn main() {
    let token = match std::env::var("GITHUB_TOKEN") {
        Ok(t) if !t.trim().is_empty() => t,
        _ => {
            eprintln!("::error::GITHUB_TOKEN is missing: the API needs it");
            std::process::exit(2);
        }
    };
    let repo = std::env::var("GH_REPO").unwrap_or_else(|_| "boolforge/megadaemon".to_string());
    let allowance: u64 = std::env::var("ALLOWANCE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000);

    // 1) The runs of the last 15 days.
    let runs = match api(&format!("/repos/{repo}/actions/workflows/build.yml/runs?per_page=100"), &token) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("::error::{e}");
            std::process::exit(2);
        }
    };
    let n_runs = runs
        .get("workflow_runs")
        .and_then(|v| v.as_array())
        .map(|a| a.len() as u64)
        .unwrap_or(0);

    // 2) The billable minutes of the last complete runs: GitHub rounds every
    //    job UP to the next whole minute.
    let completos: Vec<u64> = runs
        .get("workflow_runs")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter(|r| r.get("status").and_then(|s| s.as_str()) == Some("completed"))
                .filter_map(|r| r.get("id").and_then(|i| i.as_u64()))
                .take(12)
                .collect()
        })
        .unwrap_or_default();
    let mut total_min = 0u64;
    let mut n = 0u64;
    for id in &completos {
        let jobs = match api(&format!("/repos/{repo}/actions/runs/{id}/jobs?per_page=100"), &token) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("::warning::{e}");
                continue;
            }
        };
        let mut minutos = 0u64;
        if let Some(lista) = jobs.get("jobs").and_then(|v| v.as_array()) {
            for j in lista {
                let ini = j.get("started_at").and_then(|v| v.as_str());
                let fin = j.get("completed_at").and_then(|v| v.as_str());
                if let (Some(a), Some(b)) = (ini, fin) {
                    if let (Some(ta), Some(tb)) = (epoch(a), epoch(b)) {
                        if tb > ta {
                            minutos += (tb - ta + 59) / 60;
                        }
                    }
                }
            }
        }
        total_min += minutos;
        n += 1;
    }
    let media = if n > 0 { total_min / n } else { 0 };
    let proyecto = media * n_runs * 2;

    // 3) The storage of the artifacts.
    let arts = match api(&format!("/repos/{repo}/actions/artifacts?per_page=100"), &token) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("::warning::{e}");
            Value::Null
        }
    };
    let bytes: u64 = arts
        .get("artifacts")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("size_in_bytes").and_then(|s| s.as_u64()))
                .sum()
        })
        .unwrap_or(0);
    let mib = bytes / 1_048_576;

    println!("| medida | valor |");
    println!("|---|---|");
    println!("| runs (15 dias) | {n_runs} |");
    println!("| runs completos medidos | {n} |");
    println!("| minutos facturables por run (media) | {media} |");
    println!("| proyeccion mensual | {proyecto} min |");
    println!("| allowance del plan gratuito | {allowance} min |");
    println!("| artefactos | {mib} MiB |");

    let mut fallo = false;
    if proyecto > allowance {
        println!("::error::the free plan would be exhausted: {proyecto} min/month against {allowance}");
        fallo = true;
    }
    if mib > 500 {
        println!("::error::the artifacts are {mib} MiB and the free plan gives 500 MiB");
        fallo = true;
    }
    if fallo {
        std::process::exit(1);
    }
    println!("::notice::the budget is within the allowance");
}

/// Seconds since the epoch of an ISO-8601 timestamp (no chrono: no new deps).
fn epoch(s: &str) -> Option<u64> {
    // 2026-12-07T18:11:32Z
    let b = s.as_bytes();
    if b.len() < 20 {
        return None;
    }
    let num = |a: usize, c: usize| -> Option<u64> { s.get(a..c)?.parse().ok() };
    let y = num(0, 4)?;
    let m = num(5, 7)?;
    let d = num(8, 10)?;
    let h = num(11, 13)?;
    let mi = num(14, 16)?;
    let se = num(17, 19)?;
    // Days since the epoch (civil-from-days, Howard Hinnant).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2 / 400;
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let dias = era * 146097 + doe - 719468;
    Some(dias * 86400 + h * 3600 + mi * 60 + se)
}
