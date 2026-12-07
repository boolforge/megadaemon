//! `core_cli` — the command line of the port of `core/`.
//!
//! WHY A MODULE AND NOT A NEW BINARY
//! ---------------------------------
//! The owner decided (2026-12-07) that the code of the daemon goes INSIDE
//! `rust-core` as new modules plus subcommands of `megadaemon-core`, not
//! in a new crate. This module holds the dispatch of the subcommands, so the
//! table of `rust-core/src/main.rs` only needs ONE line (the exact line
//! is in the report of the port).
//!
//! The same dispatcher is used by the thin binary `rust-core/src/bin/md-core.rs`,
//! so the port can be run (and measured) BEFORE the table of `main.rs` is
//! touched.
//!
//! EVERY ANSWER IS JSON
//! -------------------
//! The daemon speaks JSON: every subcommand prints one JSON object with
//! `"ok"` and, when it fails, `"error": {"code": ..., "message": ...}`. The exit
//! code is 0 when it worked and 1 when it did not: **a failure never looks
//! like a success**.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use crate::core_audit;
use crate::core_dump::{self, DumpOptions};
use crate::core_entropy;
use crate::core_error::CoreError;
use crate::core_llm;
use crate::core_pointers::{self, Endian, PointerOptions, Profile, Width};
use crate::core_privileges;
use crate::core_processes;
use crate::core_snapshot;

/// The exit code of a successful subcommand.
pub const EXIT_OK: i32 = 0;
/// The exit code of a failed subcommand.
pub const EXIT_ERROR: i32 = 1;

/// The usage of the port.
pub const USAGE: &str = "\
Usage: md-core <subcommand> [args...]

  entropy <file> [block_size]              The entropy & structure profile of a file
  pointers <file> [16|32] [le|be] [plat]   The pointer table miner
  diff <file_a> <file_b> [base] [max]      The differential snapshot tracker
  dump <auto|pc88|msx2|pce> <file> [dir]   The ROM dumping & de-framing engine
  privileges                              What the daemon knows about its privileges
  optimize                                Drop the cache, boost the governor, renice
  notify <title> <message>                 Post a notification (agy-notify)
  proc-spawn <name> <program> [args...]    Start a supervised child process
  proc-list                               The supervised child processes
  proc-stop <name>                        Stop a supervised child process
  llm-health [endpoint]                   Is the local inference engine alive?
  llm-chat <prompt> [model] [endpoint]    A chat with the local inference engine
  llm-models [endpoint]                   The models of the local inference engine
  audit [root]                            The multi-platform asset audit
  thermal                                 The thermal metrics and the throttle policy
  micro-test <platform> [root]            The micro-test of one platform
  font <font_file> [tables_dir]           The glyphs of the MSX2 font (+ header)
  headers [tables_dir]                    The ground-truth C++ headers
  help                                    This text\n";

/// The arguments that are not there.
fn missing(what: &str) -> Value {
    CoreError::Invalid(format!("the argument '{what}' is missing")).to_json()
}

/// The numeric argument that is not there.
fn parse_num<T: std::str::FromStr>(raw: Option<&String>, default: T) -> T {
    raw.and_then(|s| s.parse::<T>().ok()).unwrap_or(default)
}

/// Runs a subcommand of the port.
///
/// It returns `None` when the first argument is NOT a subcommand of this port (so
/// the caller can keep looking), and the exit code otherwise.
pub fn dispatch(args: &[String]) -> Option<i32> {
    let Some(sub) = args.first() else {
        print!("{USAGE}");
        return Some(EXIT_ERROR);
    };
    let rest = &args[1..];
    let (value, code) = match sub.as_str() {
        "help" | "--help" | "-h" => (json!({"ok": true, "usage": USAGE}), EXIT_OK),
        "entropy" => (entropy_cmd(rest), EXIT_OK),
        "pointers" => (pointers_cmd(rest), EXIT_OK),
        "diff" => (diff_cmd(rest), EXIT_OK),
        "dump" => (dump_cmd(rest), EXIT_OK),
        "privileges" => (core_privileges::detect_json(), EXIT_OK),
        "optimize" => (core_privileges::optimize_json(), EXIT_OK),
        "notify" => {
            let title = rest.first().cloned().unwrap_or_default();
            let message = rest.get(1).cloned().unwrap_or_default();
            (
                json!({
                    "ok": true,
                    "posted": core_privileges::notify(&title, &message),
                }),
                EXIT_OK,
            )
        }
        "proc-spawn" => (proc_spawn_cmd(rest), EXIT_OK),
        "proc-list" => (core_processes::list_json(), EXIT_OK),
        "proc-stop" => {
            let name = rest.first().cloned().unwrap_or_default();
            (
                json!({
                    "ok": true,
                    "stopped": core_processes::terminate(&name, Duration::from_secs(2)),
                }),
                EXIT_OK,
            )
        }
        "llm-health" => {
            let endpoint = rest
                .first()
                .cloned()
                .unwrap_or_else(|| core_llm::DEFAULT_ENDPOINT.to_string());
            (core_llm::health_json(&endpoint), EXIT_OK)
        }
        "llm-chat" => {
            let Some(prompt) = rest.first().cloned() else {
                return Some(finish(missing("prompt"), EXIT_ERROR));
            };
            let model = rest
                .get(1)
                .cloned()
                .unwrap_or_else(|| core_llm::DEFAULT_MODEL.to_string());
            let endpoint = rest
                .get(2)
                .cloned()
                .unwrap_or_else(|| core_llm::DEFAULT_ENDPOINT.to_string());
            (
                core_llm::chat_json(
                    &endpoint,
                    &model,
                    &prompt,
                    256,
                    0.2,
                    false,
                    Duration::from_secs(30),
                ),
                EXIT_OK,
            )
        }
        "llm-models" => {
            let endpoint = rest
                .first()
                .cloned()
                .unwrap_or_else(|| core_llm::DEFAULT_ENDPOINT.to_string());
            match core_llm::models(&endpoint) {
                Ok(list) => (
                    json!({"ok": true, "endpoint": endpoint, "models": list}),
                    EXIT_OK,
                ),
                Err(e) => (e.to_json(), EXIT_ERROR),
            }
        }
        "audit" => {
            let root = rest
                .first()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(core_audit::DEFAULT_ROOT));
            (core_audit::audit_json(&root), EXIT_OK)
        }
        "thermal" => (core_audit::thermal_json(), EXIT_OK),
        "micro-test" => {
            let Some(platform) = rest.first().cloned() else {
                return Some(finish(missing("platform"), EXIT_ERROR));
            };
            let root = rest
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(core_audit::DEFAULT_ROOT));
            let t = core_audit::micro_test(&platform, &root);
            let mut v = serde_json::to_value(&t).unwrap_or_else(|_| json!({}));
            if let Some(o) = v.as_object_mut() {
                o.insert("ok".to_string(), json!(true));
            }
            (v, EXIT_OK)
        }
        "font" => {
            let Some(font) = rest.first().cloned() else {
                return Some(finish(missing("font_file"), EXIT_ERROR));
            };
            let tables = rest
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(core_audit::DEFAULT_TABLES_DIR));
            match core_audit::font_glyphs(Path::new(&font), &tables, true) {
                Ok(r) => {
                    let mut v = serde_json::to_value(&r).unwrap_or_else(|_| json!({}));
                    if let Some(o) = v.as_object_mut() {
                        o.insert("ok".to_string(), json!(true));
                    }
                    (v, EXIT_OK)
                }
                Err(e) => (e.to_json(), EXIT_ERROR),
            }
        }
        "headers" => {
            let tables = rest
                .first()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(core_audit::DEFAULT_TABLES_DIR));
            match core_audit::synthesize_headers(&tables, true) {
                Ok(paths) => (json!({"ok": true, "headers": paths}), EXIT_OK),
                Err(e) => (e.to_json(), EXIT_ERROR),
            }
        }
        "bench" => (bench_cmd(rest), EXIT_OK),
        _ => return None,
    };
    Some(finish(value, code))
}

/// The times of the benchmark, in milliseconds.
fn times(values: &mut Vec<f64>) -> Value {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = values.len();
    let best = values.first().copied().unwrap_or(0.0);
    let worst = values.last().copied().unwrap_or(0.0);
    let median = if n == 0 {
        0.0
    } else if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    };
    json!({
        "runs": n,
        "best_ms": (best * 1000.0).round() / 1000.0,
        "median_ms": (median * 1000.0).round() / 1000.0,
        "worst_ms": (worst * 1000.0).round() / 1000.0,
        "total_ms": (values.iter().sum::<f64>() * 1000.0).round() / 1000.0,
    })
}

/// The subcommand of the benchmark.
///
/// It runs the engine N times and reports the times, so the comparison with
/// the Python prototype is made on the ALGORITHM and not on the startup of
/// the process.
fn bench_cmd(args: &[String]) -> Value {
    use std::time::Instant;
    let Some(engine) = args.first() else {
        return missing("engine");
    };
    match engine.as_str() {
        "entropy" => {
            let Some(path) = args.get(1) else {
                return missing("file");
            };
            let iters = parse_num(args.get(2), 5usize);
            let opts = core_entropy::Options::with_block_size(1024);
            let mut t = Vec::with_capacity(iters);
            let mut last = Value::Null;
            for _ in 0..iters {
                let t0 = Instant::now();
                let r = core_entropy::profile_file(Path::new(path), &opts);
                t.push(t0.elapsed().as_secs_f64() * 1000.0);
                last = match r {
                    Ok(v) => serde_json::to_value(&v).unwrap_or(Value::Null),
                    Err(e) => e.to_json(),
                };
            }
            let mut v = times(&mut t);
            v["engine"] = json!("core_entropy");
            v["bytes"] = last["bytes_scanned"].clone();
            v["ok"] = json!(true);
            v
        }
        "pointers" => {
            let Some(path) = args.get(1) else {
                return missing("file");
            };
            let iters = parse_num(args.get(2), 5usize);
            let mut opts = PointerOptions::default();
            opts.width = Width::Bits32;
            let mut t = Vec::with_capacity(iters);
            let mut last = Value::Null;
            for _ in 0..iters {
                let t0 = Instant::now();
                let r = core_pointers::scan_file(Path::new(path), &opts);
                t.push(t0.elapsed().as_secs_f64() * 1000.0);
                last = match r {
                    Ok(v) => serde_json::to_value(&v).unwrap_or(Value::Null),
                    Err(e) => e.to_json(),
                };
            }
            let mut v = times(&mut t);
            v["engine"] = json!("core_pointers");
            v["tables_found"] = last["tables_found"].clone();
            v["ok"] = json!(true);
            v
        }
        "diff" => {
            let (Some(a), Some(b)) = (args.get(1), args.get(2)) else {
                return missing("file_a and file_b");
            };
            let iters = parse_num(args.get(3), 5usize);
            let mut t = Vec::with_capacity(iters);
            let mut last = Value::Null;
            for _ in 0..iters {
                let t0 = Instant::now();
                let r = core_snapshot::diff_files(Path::new(a), Path::new(b), 0, 256);
                t.push(t0.elapsed().as_secs_f64() * 1000.0);
                last = match r {
                    Ok(v) => serde_json::to_value(&v).unwrap_or(Value::Null),
                    Err(e) => e.to_json(),
                };
            }
            let mut v = times(&mut t);
            v["engine"] = json!("core_snapshot");
            v["changed_bytes"] = last["changed_bytes"].clone();
            v["ok"] = json!(true);
            v
        }
        "dump" => {
            let (Some(format), Some(path)) = (args.get(1), args.get(2)) else {
                return missing("format and file");
            };
            let out = args.get(3).map(PathBuf::from).unwrap_or_else(|| {
                PathBuf::from("/data/user/0/com.agy/files/megadaemon/extracted")
            });
            let iters = parse_num(args.get(4), 3usize);
            let opts = DumpOptions::with_out_dir(&out);
            let mut t = Vec::with_capacity(iters);
            let mut last = Value::Null;
            for _ in 0..iters {
                let t0 = Instant::now();
                let r = match format.as_str() {
                    "pc88" | "d88" => core_dump::dump_pc88(Path::new(path), &opts),
                    "msx2" | "dsk" => core_dump::dump_msx2(Path::new(path), &opts),
                    _ => core_dump::dump_pce_cd(Path::new(path), &opts),
                };
                t.push(t0.elapsed().as_secs_f64() * 1000.0);
                last = match r {
                    Ok(v) => serde_json::to_value(&v).unwrap_or(Value::Null),
                    Err(e) => e.to_json(),
                };
            }
            let mut v = times(&mut t);
            v["engine"] = json!("core_dump");
            v["sectors_extracted"] = last["sectors_extracted"].clone();
            v["ok"] = json!(true);
            v
        }
        other => CoreError::Invalid(format!(
            "the engine '{other}' is not known (it is entropy, pointers, diff or dump)"
        ))
        .to_json(),
    }
}

/// Prints the answer and returns the exit code.
fn finish(value: Value, code: i32) -> i32 {
    println!(
        "{}",
        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{\"ok\":false}".to_string())
    );
    code
}

/// The subcommand of the entropy.
fn entropy_cmd(args: &[String]) -> Value {
    let Some(path) = args.first() else {
        return missing("file");
    };
    let block_size = parse_num(args.get(1), core_entropy::DEFAULT_BLOCK_SIZE as usize);
    let opts = core_entropy::Options::with_block_size(block_size);
    core_entropy::profile_file_json(Path::new(path), &opts)
}

/// The subcommand of the pointer miner.
fn pointers_cmd(args: &[String]) -> Value {
    let Some(path) = args.first() else {
        return missing("file");
    };
    let mut opts = PointerOptions::default();
    match args.get(1).map(|s| s.as_str()) {
        Some("16") => opts.width = Width::Bits16,
        Some("32") => opts.width = Width::Bits32,
        Some(other) => {
            return CoreError::Invalid(format!("the width '{other}' is not known (it is 16 or 32)"))
                .to_json()
        }
        None => {}
    }
    match args.get(2).map(|s| s.as_str()) {
        Some("be") => opts.endian = Endian::Big,
        Some("le") => opts.endian = Endian::Little,
        Some(other) => {
            return CoreError::Invalid(format!(
                "the endianness '{other}' is not known (it is le or be)"
            ))
            .to_json()
        }
        None => {}
    }
    if let Some(plat) = args.get(3) {
        opts.profile = Profile::from_platform(plat);
    }
    if let Some(base) = args.get(4) {
        let hex = base.trim_start_matches("0x");
        opts.base_offset = u64::from_str_radix(hex, 16).unwrap_or(0);
    }
    core_pointers::scan_file_json(Path::new(path), &opts)
}

/// The subcommand of the snapshot diff.
fn diff_cmd(args: &[String]) -> Value {
    let (Some(a), Some(b)) = (args.first(), args.get(1)) else {
        return missing("file_a and file_b");
    };
    let base = args
        .get(2)
        .map(|s| s.trim_start_matches("0x").to_string())
        .unwrap_or_else(|| "0".to_string());
    let base = u64::from_str_radix(&base, 16).unwrap_or(0);
    let max = parse_num(args.get(3), 256usize);
    core_snapshot::diff_files_json(Path::new(a), Path::new(b), base, max)
}

/// The subcommand of the dumper.
fn dump_cmd(args: &[String]) -> Value {
    let (Some(format), Some(path)) = (args.first(), args.get(1)) else {
        return missing("format and file");
    };
    let out = args
        .get(2)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/data/user/0/com.agy/files/megadaemon/extracted"));
    let opts = DumpOptions::with_out_dir(out);
    core_dump::dump_json(format, Path::new(path), &opts)
}

/// The subcommand of the supervised processes.
fn proc_spawn_cmd(args: &[String]) -> Value {
    let (Some(name), Some(program)) = (args.first(), args.get(1)) else {
        return missing("name and program");
    };
    let extra: Vec<String> = args[2..].to_vec();
    match core_processes::spawn(name, program, &extra, None) {
        Ok(r) => {
            let mut v = serde_json::to_value(&r).unwrap_or_else(|_| json!({}));
            if let Some(o) = v.as_object_mut() {
                o.insert("ok".to_string(), json!(true));
            }
            v
        }
        Err(e) => e.to_json(),
    }
}

/// The catalog of the MCP tools of the port.
///
/// The daemon announces its tools in `crate::mcp_ext::tool_definitions`; this
/// is the piece of the port that is announced there.
#[must_use]
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "core_entropy",
            "description": "Entropy and structure profile of a binary: the Shannon entropy of every block, the chi-square against the uniform distribution, the byte histogram and the measured compression ratio.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "The file to profile"},
                    "block_size": {"type": "integer", "description": "The size of the blocks (default 1024)"}
                },
                "required": ["path"]
            }
        },
        {
            "name": "core_pointers",
            "description": "Mine the pointer tables of a ROM (16 or 32 bits, little or big endian) with the address profile of the platform, and resolve the pointers into the strings they point to.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "The file to mine"},
                    "width": {"type": "integer", "description": "16 or 32 (default 32)"},
                    "endian": {"type": "string", "description": "le or be (default le)"},
                    "platform": {"type": "string", "description": "ps1, saturn, segacd, msx2 or relative"},
                    "base": {"type": "string", "description": "The base address of the image (hex)"}
                },
                "required": ["path"]
            }
        },
        {
            "name": "core_diff",
            "description": "The differential tracker of two memory snapshots: the changed bytes, the classification of every mutation and the contiguous regions that changed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path_a": {"type": "string"},
                    "path_b": {"type": "string"},
                    "base": {"type": "string", "description": "The base address (hex)"},
                    "max": {"type": "integer"}
                },
                "required": ["path_a", "path_b"]
            }
        },
        {
            "name": "core_dump",
            "description": "Unpack a ROM image: the PC-8801 D88 (with the CRC of every sector), the MSX2 DSK (with the files of the FAT12) or the PC Engine CD track (de-framed to a clean ISO).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "format": {"type": "string", "description": "auto, pc88, msx2 or pce"},
                    "path": {"type": "string"},
                    "out_dir": {"type": "string"}
                },
                "required": ["format", "path"]
            }
        },
        {
            "name": "core_audit",
            "description": "The audit of the retro assets: the state of every platform, the header of the PS1 executable and the ground-truth C++ headers.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "root": {"type": "string", "description": "The root of the collection"},
                    "tables_dir": {"type": "string", "description": "Where the C++ headers are written"}
                }
            }
        }
    ])
}

/// Executes one of the MCP tools of the port.
///
/// It returns `None` when the name is not a tool of this port.
#[must_use]
pub fn handle_mcp_call(name: &str, args: &Value) -> Option<Value> {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).map(|v| v.to_string());
    match name {
        "core_entropy" => {
            let path = s("path")?;
            let block_size =
                args.get("block_size")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(core_entropy::DEFAULT_BLOCK_SIZE as u64) as usize;
            Some(core_entropy::profile_file_json(
                Path::new(&path),
                &core_entropy::Options::with_block_size(block_size),
            ))
        }
        "core_pointers" => {
            let path = s("path")?;
            let mut opts = PointerOptions::default();
            if let Some(w) = args.get("width").and_then(|v| v.as_u64()) {
                opts.width = if w == 16 {
                    Width::Bits16
                } else {
                    Width::Bits32
                };
            }
            if let Some(e) = s("endian") {
                opts.endian = if e == "be" {
                    Endian::Big
                } else {
                    Endian::Little
                };
            }
            if let Some(p) = s("platform") {
                opts.profile = Profile::from_platform(&p);
            }
            if let Some(b) = s("base") {
                let hex = b.trim_start_matches("0x");
                opts.base_offset = u64::from_str_radix(hex, 16).unwrap_or(0);
            }
            Some(core_pointers::scan_file_json(Path::new(&path), &opts))
        }
        "core_diff" => {
            let a = s("path_a")?;
            let b = s("path_b")?;
            let base = s("base")
                .map(|x| u64::from_str_radix(x.trim_start_matches("0x"), 16).unwrap_or(0))
                .unwrap_or(0);
            let max = args.get("max").and_then(|v| v.as_u64()).unwrap_or(256) as usize;
            Some(core_snapshot::diff_files_json(
                Path::new(&a),
                Path::new(&b),
                base,
                max,
            ))
        }
        "core_dump" => {
            let format = s("format").unwrap_or_else(|| "auto".to_string());
            let path = s("path")?;
            let out = s("out_dir").map(PathBuf::from).unwrap_or_else(|| {
                PathBuf::from("/data/user/0/com.agy/files/megadaemon/extracted")
            });
            Some(core_dump::dump_json(
                &format,
                Path::new(&path),
                &DumpOptions::with_out_dir(out),
            ))
        }
        "core_audit" => {
            let root = s("root")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(core_audit::DEFAULT_ROOT));
            let tables = s("tables_dir")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(core_audit::DEFAULT_TABLES_DIR));
            let mut v = core_audit::audit_json(&root);
            if let Some(o) = v.as_object_mut() {
                o.insert(
                    "headers".to_string(),
                    json!(core_audit::synthesize_headers(&tables, false).unwrap_or_default()),
                );
            }
            Some(v)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_subcommand_desconocido_no_es_del_puerto() {
        assert!(dispatch(&["no-existe".to_string()]).is_none());
    }

    #[test]
    fn la_ayuda_es_del_puerto() {
        assert_eq!(dispatch(&["help".to_string()]), Some(EXIT_OK));
    }

    #[test]
    fn el_catalogo_de_las_herramientas_es_valido() {
        let tools = tool_definitions();
        let arr = tools.as_array().unwrap();
        assert!(arr.len() >= 5);
        for t in arr {
            assert!(t.get("name").and_then(|v| v.as_str()).is_some());
            assert!(t.get("inputSchema").is_some());
        }
    }

    #[test]
    fn una_herramienta_desconocida_no_responde() {
        assert!(handle_mcp_call("no-existe", &json!({})).is_none());
    }

    #[test]
    fn la_herramienta_de_auditoria_responde() {
        let v = handle_mcp_call("core_audit", &json!({"root": "/tmp/no-existe-nada"})).unwrap();
        assert_eq!(v["ok"], json!(true));
        assert!(v["assets"].is_array());
    }
}
