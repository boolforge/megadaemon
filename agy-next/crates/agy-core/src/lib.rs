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

/// Extracts a field of the TOP level of a JSON object.
///
/// WHY it is a scanner and not a search: a search finds the first `"key"`
/// ANYWHERE, and a key that appears inside another value ("the id of the
/// tool") was read as if it were the key of the request (MEASURED: the
/// property `a_key_inside_a_value_is_not_a_key` failed with the search).
///
/// The contract of the value: a string comes WITHOUT its quotes, an object
/// or an array come WITH them, and a number, a boolean or null come as they
/// are written.
pub fn json_get_raw<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let bytes = json.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i] != b'{' {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    i += 1;
    loop {
        while i < bytes.len() && is_space(bytes[i]) {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        if bytes[i] == b'}' {
            return None;
        }
        if bytes[i] == b',' {
            i += 1;
            continue;
        }
        if bytes[i] != b'"' {
            return None;
        }
        let key_start = i + 1;
        let mut escaped = false;
        let mut key_end = key_start;
        while key_end < bytes.len() {
            let b = bytes[key_end];
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                break;
            }
            key_end += 1;
        }
        if key_end >= bytes.len() {
            return None;
        }
        let found_key = &json[key_start..key_end];
        let mut j = key_end + 1;
        while j < bytes.len() && is_space(bytes[j]) {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b':' {
            return None;
        }
        j += 1;
        while j < bytes.len() && is_space(bytes[j]) {
            j += 1;
        }
        let value = scan_value(json, j)?;
        if found_key == key {
            let raw = &json[j..value];
            if raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2 {
                return Some(&raw[1..raw.len() - 1]);
            }
            return Some(raw);
        }
        i = value;
    }
}

/// The RAW value of a key of the top level (a string WITH its quotes).
///
/// It is what a JSON-RPC server needs for the `id`: the id of a request may
/// be a number, a string or null, and each one has to be written back the
/// way it came (a string with its quotes, so the escapes are not doubled).
pub fn json_get_value_raw<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let bytes = json.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i] != b'{' {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    i += 1;
    loop {
        while i < bytes.len() && is_space(bytes[i]) {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'}' {
            return None;
        }
        if bytes[i] == b',' {
            i += 1;
            continue;
        }
        if bytes[i] != b'"' {
            return None;
        }
        let key_start = i + 1;
        let mut escaped = false;
        let mut key_end = key_start;
        while key_end < bytes.len() {
            let b = bytes[key_end];
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                break;
            }
            key_end += 1;
        }
        if key_end >= bytes.len() {
            return None;
        }
        let found_key = &json[key_start..key_end];
        let mut j = key_end + 1;
        while j < bytes.len() && is_space(bytes[j]) {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b':' {
            return None;
        }
        j += 1;
        while j < bytes.len() && is_space(bytes[j]) {
            j += 1;
        }
        let value = scan_value(json, j)?;
        if found_key == key {
            return Some(&json[j..value]);
        }
        i = value;
    }
}

/// Whether the top level of the object HAS a key (a notification has no
/// `id`, and that is not the same as an `id` that is null).
pub fn json_has_key(json: &str, key: &str) -> bool {
    json_get_value_raw(json, key).is_some()
}

/// The ASCII spaces (and only them: a byte of a multi-byte character is
/// never a space, whatever Latin-1 says about it).
fn is_space(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n' || b == b'\r'
}

/// The end (exclusive) of the value that starts at `start`.
fn scan_value(json: &str, start: usize) -> Option<usize> {
    let bytes = json.as_bytes();
    let first = *bytes.get(start)?;
    match first {
        b'"' => {
            let mut i = start + 1;
            let mut escaped = false;
            while i < bytes.len() {
                let c = bytes[i];
                if escaped {
                    escaped = false;
                } else if c == b'\\' {
                    escaped = true;
                } else if c == b'"' {
                    return Some(i + 1);
                }
                i += 1;
            }
            None
        }
        b'{' | b'[' => {
            let mut depth = 0i32;
            let mut i = start;
            let mut in_str = false;
            let mut esc = false;
            while i < bytes.len() {
                let c = bytes[i];
                if in_str {
                    if esc {
                        esc = false;
                    } else if c == b'\\' {
                        esc = true;
                    } else if c == b'"' {
                        in_str = false;
                    }
                } else {
                    match c {
                        b'"' => in_str = true,
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth -= 1;
                            if depth == 0 {
                                return Some(i + 1);
                            }
                        }
                        _ => {}
                    }
                }
                i += 1;
            }
            None
        }
        _ => {
            // BYTE by byte: the `as char` conversion would read the CONTINUATION
            // bytes of a multi-byte character as Latin-1, and a byte like 0xA0
            // is a whitespace in Latin-1: the scan stopped INSIDE a character
            // and the slice panicked (MEASURED: the property
            // `the_json_reader_returns_a_piece_of_the_input` found it).
            let mut i = start;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b','
                    || c == b'}'
                    || c == b']'
                    || c == b' '
                    || c == b'\t'
                    || c == b'\n'
                    || c == b'\r'
                {
                    break;
                }
                i += 1;
            }
            Some(i)
        }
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
        let installed_core_version =
            detect_core_version(&core_log).unwrap_or_else(|| "unknown".into());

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
            return Some(
                line[pos + "Language server version:".len()..]
                    .trim()
                    .to_string(),
            );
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
        let payload =
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/list","params":{"name":"sys_info"}}"#;
        assert_eq!(json_get_raw(payload, "jsonrpc"), Some("2.0"));
        assert_eq!(json_get_raw(payload, "id"), Some("7"));
        assert_eq!(json_get_raw(payload, "method"), Some("tools/list"));
        assert_eq!(
            json_get_raw(payload, "params"),
            Some(r#"{"name":"sys_info"}"#)
        );
        assert_eq!(json_escape("a\"b\nc"), "\"a\\\"b\\nc\"");
    }

    #[test]
    fn test_run_shell() {
        let res = run_shell("echo agy_ok", None).expect("sh should run");
        assert_eq!(res.exit_code, 0);
        assert_eq!(res.stdout.trim(), "agy_ok");
    }
}
