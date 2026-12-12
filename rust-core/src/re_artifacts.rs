//! `re_artifacts` — the artifacts of the lane: ONE directory, a manifest with
//! one line per artifact, and names that carry the digest of the content.
//!
//! THE RULE (owner)
//! -----------------
//! * ONE directory: `artifacts/` in the repository, `/data/adb/megadaemon/artifacts/` on
//!   the device, with the SAME layout.
//! * NEVER delete what is research- or forensic-relevant.
//! * A manifest: `artifacts/MANIFEST.ndjson`, one line per artifact with the
//!   path, the sha256, the bytes, the producer (tool + version + commit), the
//!   inputs with their hashes, the timestamp, the reason and the
//!   `forensic` flag.
//! * NEVER overwrite: a re-run writes a versioned name (`<name>-<sha8>`), so
//!   two runs can be diffed.
//!
//! WHY IT IS CODE
//! --------------
//! So that the PHONE can produce its own artifacts with the same layout and
//! the same manifest, without a PC and without a shell script: the daemon
//! writes what it measured, where it measured it and with which input.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// The name of the manifest.
pub const MANIFEST: &str = "MANIFEST.ndjson";
/// The directory of the lane inside the root of the artifacts.
pub const LANE: &str = "lto-decomp";

/// One input of an artifact: a path and the digest of its content.
#[derive(Debug, Clone, Serialize)]
pub struct Input {
    /// The path of the input, relative to the root of the repository.
    pub path: String,
    /// The digest of the content, when it could be read.
    pub sha256: Option<String>,
}

/// One line of the manifest.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    /// The path of the artifact, relative to the root of the artifacts.
    pub path: String,
    /// The digest of the content.
    pub sha256: String,
    /// The size of the content in bytes.
    pub bytes: u64,
    /// The tool, the version and the commit that produced it.
    pub producer: String,
    /// The inputs with their digests.
    pub inputs: Vec<Input>,
    /// When it was produced.
    pub timestamp: String,
    /// Why it was produced.
    pub reason: String,
    /// Whether it is forensic (it has to survive).
    pub forensic: bool,
}

/// The digest of a text, in hexadecimal.
pub fn sha256_text(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

/// The digest of a file, when it can be read.
pub fn sha256_file(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(sha256_text(&String::from_utf8_lossy(&bytes)))
}

/// The identity of the producer: the tool, the version and the commit.
pub fn producer() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let commit = option_env!("MEGADAEMON_COMMIT").unwrap_or("unknown");
    format!("re-spec-check {}+{}", version, commit)
}

/// The date of the Unix epoch, in days, to the civil date (the algorithm of
/// Howard Hinnant): no dependency and no locale.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The current time, in UTC, in the format of the ISO 8601.
pub fn timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Writes one artifact with its versioned name and appends its line to the
/// manifest.
///
/// The name carries the digest of the content: a re-run NEVER overwrites and
/// two runs can be diffed.
pub fn write(
    root: &Path,
    lane: &str,
    name: &str,
    extension: &str,
    content: &str,
    reason: &str,
    forensic: bool,
    inputs: Vec<Input>,
) -> Result<PathBuf, String> {
    let dir = root.join(lane);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {}", dir.display(), e))?;
    let sha = sha256_text(content);
    let short = &sha[..8.min(sha.len())];
    let file_name = format!("{}-{}.{}", name, short, extension);
    let path = dir.join(&file_name);
    std::fs::write(&path, content).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    let entry = Entry {
        path: format!("{}/{}", lane, file_name),
        sha256: sha,
        bytes: content.len() as u64,
        producer: producer(),
        inputs,
        timestamp: timestamp(),
        reason: reason.to_string(),
        forensic,
    };
    let manifest = root.join(MANIFEST);
    let line = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
    let mut text = String::new();
    if let Ok(previous) = std::fs::read_to_string(&manifest) {
        text = previous;
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&line);
    text.push('\n');
    std::fs::write(&manifest, text)
        .map_err(|e| format!("cannot write {}: {}", manifest.display(), e))?;
    Ok(path)
}

/// Produces the whole set of the artifacts of the lane in one directory.
///
/// The same code runs on the repository and on the phone: the layout is the
/// same and the manifest is the same.
pub fn produce(root: &Path, spec_path: &Path) -> Result<Vec<PathBuf>, String> {
    let spec = std::fs::read_to_string(spec_path)
        .map_err(|e| format!("cannot read {}: {}", spec_path.display(), e))?;
    let spec_name = spec_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| spec_path.display().to_string());
    let inputs = vec![Input {
        path: format!("lto-decomp/spec/{}", spec_name),
        sha256: Some(sha256_text(&spec)),
    }];

    let report = crate::re_spec::run_text(&spec, &spec_name, &crate::re_spec::RunOptions::default());
    let mut written = Vec::new();
    written.push(write(
        root,
        LANE,
        "checks",
        "ndjson",
        &report.to_ndjson(),
        "the findings of the six checks of the specification, in NDJSON",
        true,
        inputs.clone(),
    )?);

    let bank = crate::re_bank::run(spec_path, crate::re_bank::GOLDEN)
        .map(|b| serde_json::to_string_pretty(&b).unwrap_or_default())
        .unwrap_or_else(|e| format!("{{\"error\":\"{}\"}}", e));
    written.push(write(
        root,
        LANE,
        "bank",
        "json",
        &bank,
        "the bank of the checks against the captured output of the prototype",
        true,
        inputs.clone(),
    )?);

    let conformance = serde_json::to_string_pretty(&crate::cirx_conformance::run()).unwrap_or_default();
    written.push(write(
        root,
        LANE,
        "conformance",
        "json",
        &conformance,
        "the five conformance vectors of the reference implementation against the integrated engine",
        true,
        inputs.clone(),
    )?);

    Ok(written)
}

/// The entry point of the subcommand.
pub fn dispatch(args: &[String]) -> i32 {
    let mut spec: Option<String> = None;
    let mut root: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                root = args.get(i).cloned();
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
        eprintln!("usage: megadaemon-core re-spec-artifacts <spec.md> [--out <dir>]");
        return 2;
    };
    let root = root.unwrap_or_else(|| "artifacts".to_string());
    match produce(Path::new(&root), Path::new(&spec)) {
        Ok(written) => {
            let report = serde_json::json!({
                "tool": "re-spec-artifacts",
                "root": root,
                "manifest": format!("{}/{}", root, MANIFEST),
                "artifacts": written.iter().map(|p| p.display().to_string()).collect::<Vec<String>>(),
                "count": written.len(),
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            2
        }
    }
}
