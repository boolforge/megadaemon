//! Clean-room open-source Rust core for `agy-next`.
//! Zero external dependencies — compiles natively on Android ARM64 (Bionic) and Linux.

pub mod ops;
pub mod pty;

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

/// Escapes a string for safe JSON emission.
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Extracts a top-level string or integer field from a flat/simple JSON object line.
/// Designed for fast, zero-dependency JSON-RPC 2.0 dispatch.
pub fn json_get_raw<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{}\"", key);
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let val = rest[colon + 1..].trim_start();
    if val.starts_with('"') {
        let mut escaped = false;
        for (i, ch) in val[1..].char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                return Some(&val[1..1 + i]);
            }
        }
        None
    } else if val.starts_with('{') || val.starts_with('[') {
        let open = val.as_bytes()[0];
        let close = if open == b'{' { b'}' } else { b']' };
        let mut depth = 0usize;
        let mut in_str = false;
        let mut esc = false;
        for (i, b) in val.bytes().enumerate() {
            if in_str {
                if esc {
                    esc = false;
                } else if b == b'\\' {
                    esc = true;
                } else if b == b'"' {
                    in_str = false;
                }
                continue;
            }
            match b {
                b'"' => in_str = true,
                x if x == open => depth += 1,
                x if x == close => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&val[..=i]);
                    }
                }
                _ => {}
            }
        }
        None
    } else {
        let end = val
            .find(|c: char| c == ',' || c == '}' || c == ']' || c.is_whitespace())
            .unwrap_or(val.len());
        Some(&val[..end])
    }
}

#[derive(Debug, Clone)]
pub struct HostTelemetry {
    pub os: String,
    pub arch: String,
    pub cpus: usize,
    pub home: String,
    pub prefix: String,
    pub installed_core_version: String,
}

impl HostTelemetry {
    pub fn collect() -> Self {
        let home = env::var("HOME").unwrap_or_else(|_| "/data/user/0/com.agy/files".into());
        let prefix = env::var("PREFIX").unwrap_or_else(|_| format!("{}/usr", home));
        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let core_log = Path::new(&home).join("logs/core.log");
        let installed_core_version = detect_core_version(&core_log).unwrap_or_else(|| "unknown".into());

        Self {
            os: env::consts::OS.to_string(),
            arch: env::consts::ARCH.to_string(),
            cpus,
            home,
            prefix,
            installed_core_version,
        }
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"os\":{},\"arch\":{},\"cpus\":{},\"home\":{},\"prefix\":{},\"installed_core_version\":{}}}",
            json_escape(&self.os),
            json_escape(&self.arch),
            self.cpus,
            json_escape(&self.home),
            json_escape(&self.prefix),
            json_escape(&self.installed_core_version),
        )
    }
}

fn detect_core_version(log_path: &Path) -> Option<String> {
    let content = fs::read_to_string(log_path).ok()?;
    for line in content.lines().take(50) {
        if let Some(pos) = line.find("Language server version:") {
            return Some(line[pos + "Language server version:".len()..].trim().to_string());
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct ExecResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u128,
}

pub fn run_shell(cmd: &str, cwd: Option<&Path>) -> io::Result<ExecResult> {
    let start = Instant::now();
    let mut command = Command::new("sh");
    command.arg("-c").arg(cmd);
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    let output = command.output()?;
    Ok(ExecResult {
        exit_code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        duration_ms: start.elapsed().as_millis(),
    })
}

#[derive(Debug, Default, Clone)]
pub struct RepoAudit {
    pub name: String,
    pub path: PathBuf,
    pub exists: bool,
    pub total_files: usize,
    pub total_bytes: u64,
    pub by_ext: BTreeMap<String, usize>,
    pub capabilities: Vec<String>,
}

impl RepoAudit {
    pub fn scan(name: &str, root: &Path) -> Self {
        let mut audit = Self {
            name: name.to_string(),
            path: root.to_path_buf(),
            exists: root.exists(),
            ..Default::default()
        };
        if !audit.exists {
            return audit;
        }
        walk_dir(root, 0, 6, &mut audit);

        let checks = [
            ("build.sh", "automated_build_script"),
            ("test_all_modules.sh", "module_test_suite"),
            ("patches/patch_runner.py", "fail_closed_patch_runner"),
            ("modules", "modular_architecture"),
            ("runtime/manifest.json", "sha256_runtime_manifest"),
            ("Cargo.toml", "rust_workspace"),
            (".github/workflows", "github_actions_ci"),
        ];
        for (rel, cap) in checks {
            if root.join(rel).exists() {
                audit.capabilities.push(cap.to_string());
            }
        }
        audit
    }

    pub fn to_json(&self) -> String {
        let exts: Vec<String> = self
            .by_ext
            .iter()
            .map(|(k, v)| format!("{}:{}", json_escape(k), v))
            .collect();
        let caps: Vec<String> = self.capabilities.iter().map(|c| json_escape(c)).collect();
        format!(
            "{{\"name\":{},\"exists\":{},\"total_files\":{},\"total_bytes\":{},\"by_ext\":{{{}}},\"capabilities\":[{}]}}",
            json_escape(&self.name),
            self.exists,
            self.total_files,
            self.total_bytes,
            exts.join(","),
            caps.join(","),
        )
    }
}

fn walk_dir(dir: &Path, depth: usize, max_depth: usize, audit: &mut RepoAudit) {
    if depth > max_depth {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        if name == ".git" || name == "target" || name == "node_modules" {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                walk_dir(&path, depth + 1, max_depth, audit);
            } else if meta.is_file() {
                audit.total_files += 1;
                audit.total_bytes += meta.len();
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("none")
                    .to_lowercase();
                if matches!(
                    ext.as_str(),
                    "rs" | "java" | "kt" | "sh" | "py" | "js" | "ts" | "c" | "cpp" | "so" | "md"
                ) {
                    *audit.by_ext.entry(ext).or_insert(0) += 1;
                }
            }
        }
    }
}

/// Polls a file's mtime and invokes `on_change` when modified (up to `max_ticks` if set).
pub fn watch_file<F>(path: &Path, interval: Duration, max_ticks: Option<usize>, mut on_change: F)
where
    F: FnMut(SystemTime),
{
    let mut last_mtime = fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut ticks = 0usize;
    loop {
        if let Some(limit) = max_ticks {
            if ticks >= limit {
                break;
            }
        }
        std::thread::sleep(interval);
        ticks += 1;
        if let Ok(mtime) = fs::metadata(path).and_then(|m| m.modified()) {
            if last_mtime.map(|prev| prev != mtime).unwrap_or(true) {
                last_mtime = Some(mtime);
                on_change(mtime);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_json_escape_and_get() {
        let payload = r#"{"jsonrpc":"2.0","id":7,"method":"tools/list","params":{"name":"sys_info"}}"#;
        assert_eq!(json_get_raw(payload, "jsonrpc"), Some("2.0"));
        assert_eq!(json_get_raw(payload, "id"), Some("7"));
        assert_eq!(json_get_raw(payload, "method"), Some("tools/list"));
        assert_eq!(json_get_raw(payload, "params"), Some(r#"{"name":"sys_info"}"#));
        assert_eq!(json_escape("a\"b\nc"), "\"a\\\"b\\nc\"");
    }

    #[test]
    fn test_run_shell() {
        let res = run_shell("echo agy_ok", None).expect("sh should run");
        assert_eq!(res.exit_code, 0);
        assert_eq!(res.stdout.trim(), "agy_ok");
    }
}
