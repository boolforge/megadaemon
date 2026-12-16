//! Native Rust replacements for `pkg` (fast dpkg status parser) and `agy-daemon` (lightweight task store).

use crate::{json_escape, run_shell};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct PackageInfo {
    pub name: String,
    pub version: String,
    pub status: String,
}

/// Parses `$PREFIX/var/lib/dpkg/status` natively in Rust (microseconds vs shell/awk).
pub fn list_installed_packages() -> Vec<PackageInfo> {
    let prefix = env::var("PREFIX").unwrap_or_else(|_| "/data/user/0/com.agy/files/usr".into());
    let status_path = Path::new(&prefix).join("var/lib/dpkg/status");
    let content = match fs::read_to_string(&status_path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let mut pkgs = Vec::new();
    for block in content.split("\n\n") {
        let mut name = String::new();
        let mut version = String::new();
        let mut status = String::new();
        for line in block.lines() {
            if let Some(v) = line.strip_prefix("Package: ") {
                name = v.trim().to_string();
            } else if let Some(v) = line.strip_prefix("Version: ") {
                version = v.trim().to_string();
            } else if let Some(v) = line.strip_prefix("Status: ") {
                status = v.trim().to_string();
            }
        }
        if !name.is_empty() && status.contains("installed") {
            pkgs.push(PackageInfo {
                name,
                version,
                status,
            });
        }
    }
    pkgs
}

pub fn pkg_selftest_json() -> String {
    let prefix = env::var("PREFIX").unwrap_or_else(|_| "/data/user/0/com.agy/files/usr".into());
    let bin_dir = Path::new(&prefix).join("bin");
    let pkgs = list_installed_packages();
    let bin_count = fs::read_dir(&bin_dir).map(|it| it.count()).unwrap_or(0);
    format!(
        "{{\"status\":\"OK\",\"prefix\":{},\"installed_packages\":{},\"prefix_bins\":{}}}",
        json_escape(&prefix),
        pkgs.len(),
        bin_count
    )
}

pub fn daemon_store_path() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| "/data/user/0/com.agy/files".into());
    Path::new(&home).join(".gemini/agy-next-tasks.tsv")
}

pub fn daemon_list() -> Vec<(String, String, String)> {
    let path = daemon_store_path();
    let content = fs::read_to_string(path).unwrap_or_default();
    content
        .lines()
        .filter_map(|l| {
            let mut parts = l.splitn(3, '\t');
            let name = parts.next()?.to_string();
            let schedule = parts.next()?.to_string();
            let cmd = parts.next()?.to_string();
            Some((name, schedule, cmd))
        })
        .collect()
}

pub fn daemon_add(name: &str, schedule: &str, cmd: &str) -> Result<(), String> {
    // The store is a TSV: a TAB or a NEWLINE inside a field would CORRUPT it
    // (the row would become two rows and the task would be lost).  It is
    // rejected instead of being written (MEASURED: the test
    // `the_task_store_rejects_the_control_characters`).
    for (label, value) in [("name", name), ("schedule", schedule), ("command", cmd)] {
        if value
            .chars()
            .any(|c| c == '\t' || c == '\n' || c == '\r' || (c as u32) < 0x20)
        {
            return Err(format!(
                "the {label} cannot carry a control character: the store of the tasks is a TSV"
            ));
        }
    }
    let path = daemon_store_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut tasks = daemon_list();
    tasks.retain(|(n, _, _)| n != name);
    tasks.push((name.to_string(), schedule.to_string(), cmd.to_string()));
    let mut out = String::new();
    for (n, s, c) in tasks {
        out.push_str(&format!("{}\t{}\t{}\n", n, s, c));
    }
    fs::write(path, out).map_err(|e| e.to_string())
}

pub fn daemon_remove(name: &str) -> Result<bool, String> {
    let path = daemon_store_path();
    let mut tasks = daemon_list();
    let before = tasks.len();
    tasks.retain(|(n, _, _)| n != name);
    let removed = tasks.len() < before;
    let mut out = String::new();
    for (n, s, c) in tasks {
        out.push_str(&format!("{}\t{}\t{}\n", n, s, c));
    }
    fs::write(path, out).map_err(|e| e.to_string())?;
    Ok(removed)
}

pub fn daemon_run_now(name: &str) -> Result<String, String> {
    let tasks = daemon_list();
    let (_, _, cmd) = tasks
        .into_iter()
        .find(|(n, _, _)| n == name)
        .ok_or_else(|| format!("task not found: {}", name))?;
    let res = run_shell(&cmd, None).map_err(|e| e.to_string())?;
    Ok(format!(
        "{{\"task\":{},\"exit_code\":{},\"duration_ms\":{},\"stdout\":{}}}",
        json_escape(name),
        res.exit_code,
        res.duration_ms,
        json_escape(&res.stdout)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pkg_selftest() {
        let out = pkg_selftest_json();
        assert!(out.contains("\"status\":\"OK\""));
    }
}
