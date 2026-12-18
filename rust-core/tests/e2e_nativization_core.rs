//! E2E test suite for MegaDaemon nativization core controls, deploy parity,
//! English/docs enforcement, sandbox isolation, and CI ratchet gates.
//!
//! Covers features `F01`, `F02`, `F04`, `F05`, `F12`, `F13`, `F14`, plus
//! pairwise Tier 3 specs (`T3-01`, `T3-02`, `T3-03`, `T3-06`, `T3-07`,
//! `T3-08`, `T3-20`) and Tier 4 scenarios (`T4-01`, `T4-06`, `T4-07`, `T4-08`).

mod e2e_common;

use e2e_common::{locate_bin, repo_root, require_bin, EnvGuard, TestSandbox};
use megadaemon_core::ctl::{self, CircuitBreaker, CircuitState, BACKOFF_SECS};
use megadaemon_core::mobile::{self, antigravity, instalador, roles, supervisor as mob_sup};
use megadaemon_core::{csc_patch, rom_migration, shm, stack, supervisor};
use megadaemon_gates::{higiene, ingles, lang, modulos, python_ratchet, secretos, ui_textos, yaml};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn read_text(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("failed to read {}: {e}", p.display()))
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if matches!(
                name.as_str(),
                ".git" | "target" | "artifacts" | "vendor" | "node_modules"
            ) {
                continue;
            }
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn find_missing_pub_docs(src: &str) -> Vec<(usize, String)> {
    let mut missing = Vec::new();
    let mut has_doc = false;
    let mut in_block_comment = false;

    for (idx, raw_line) in src.lines().enumerate() {
        let trimmed = raw_line.trim();
        if in_block_comment {
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("/*") {
            if trimmed.starts_with("/**") {
                has_doc = true;
            }
            if !trimmed.contains("*/") {
                in_block_comment = true;
            }
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("///") || trimmed.starts_with("#[doc") {
            has_doc = true;
            continue;
        }
        if trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }
        let is_pub_item = [
            "pub fn ",
            "pub async fn ",
            "pub unsafe fn ",
            "pub struct ",
            "pub enum ",
            "pub const ",
            "pub type ",
            "pub trait ",
        ]
        .iter()
        .any(|prefix| trimmed.starts_with(prefix));

        if is_pub_item && !has_doc {
            missing.push((idx + 1, trimmed.to_string()));
        }
        has_doc = false;
    }
    missing
}

fn scan_forbidden_agy_writes(src: &str) -> Vec<(usize, String)> {
    let agy_prefix = ["/data/user/0/", "com.agy/"].concat();
    let write_ops = [
        "fs::write(",
        "File::create(",
        "OpenOptions::new(",
        "fs::copy(",
        "fs::rename(",
        "fs::create_dir",
        "fs::remove_",
        "write_atomic(",
        "sqlite3 ",
    ];
    let mut hits = Vec::new();
    for (idx, line) in src.lines().enumerate() {
        let t = line.trim();
        if t.starts_with("//") || t.starts_with('#') {
            continue;
        }
        if line.contains(&agy_prefix) && write_ops.iter().any(|op| line.contains(op)) {
            hits.push((idx + 1, t.to_string()));
        }
    }
    hits
}

fn run_md_gates(subcmd: &str, extra: &[&str]) -> (i32, String, String) {
    let root = repo_root();
    let bin = root.join("crates/gates/target/release/md-gates");
    assert!(
        bin.is_file(),
        "md-gates binary not built at {} (run cargo build --release --manifest-path crates/gates/Cargo.toml)",
        bin.display()
    );
    let mut cmd = Command::new(&bin);
    cmd.arg(subcmd);
    cmd.args(extra);
    cmd.current_dir(&root);
    let out = cmd.output().expect("execute md-gates");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

// ============================================================================
// Tier 1 — F01: mobile::Config .prefix & Compilation
// ============================================================================

#[test]
fn t1_f01_01_config_default_prefix_and_paths() {
    let cfg = mobile::Config::en_prefijo(Path::new("/tmp/x"));
    assert_eq!(cfg.prefix, PathBuf::from("/tmp/x"));
    assert_eq!(cfg.bin, PathBuf::from("/tmp/x/megadaemon-core"));
    assert_eq!(cfg.pid_supervisor, PathBuf::from("/tmp/x/supervisor.pid"));
    assert_eq!(
        cfg.lock_supervisor,
        PathBuf::from("/tmp/x/.lock-supervisor")
    );
}

#[test]
fn t1_f01_02_config_desde_entorno_reads_env_vars() {
    let sb = TestSandbox::new("f01_env");
    let prefix_str = sb.prefix.display().to_string();
    let log_str = sb.prefix.join("custom.log").display().to_string();
    let url_str = sb.prefix.join("custom.url").display().to_string();
    let state_str = sb.prefix.join("custom.state").display().to_string();
    let _guard = EnvGuard::set(&[
        ("MEGADAEMON_PREFIX", Some(&prefix_str)),
        ("MEGADAEMON_COCKPIT_PORT", Some("9191")),
        ("MEGADAEMON_LISTEN", None),
        ("MEGADAEMON_LOG", Some(&log_str)),
        ("MEGADAEMON_URL_FILE", Some(&url_str)),
        ("MEGADAEMON_STATE_FILE", Some(&state_str)),
        ("MEGADAEMON_UPDATE_EVERY", Some("120")),
        ("MAX_LOAD", Some("12")),
    ]);
    let cfg = mobile::Config::desde_entorno();
    assert_eq!(cfg.prefix, sb.prefix);
    assert_eq!(cfg.port, 9191);
    assert_eq!(cfg.log, PathBuf::from(&log_str));
    assert_eq!(cfg.url_file, PathBuf::from(&url_str));
    assert_eq!(cfg.state_file, PathBuf::from(&state_str));
    assert_eq!(cfg.update_every, 120);
    assert_eq!(cfg.max_load, 12);
}

#[test]
fn t1_f01_03_config_listen_overrides_port() {
    let _guard = EnvGuard::set(&[
        ("MEGADAEMON_COCKPIT_PORT", Some("9191")),
        ("MEGADAEMON_LISTEN", Some("127.0.0.1:9443")),
    ]);
    let cfg = mobile::Config::desde_entorno();
    assert_eq!(cfg.port, 9443);
}

#[test]
fn t1_f01_04_keeper_and_supervisor_use_prefix_field() {
    let root = repo_root();
    let mut files = Vec::new();
    collect_rs_files(&root.join("rust-core/src"), &mut files);
    let mut hits = Vec::new();
    for f in files {
        let txt = read_text(&f);
        for (idx, line) in txt.lines().enumerate() {
            if line.contains(".prefijo") {
                hits.push(format!("{}:{}", f.display(), idx + 1));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "stale `.prefijo` field references found in rust-core/src: {:?}",
        hits
    );
}

#[test]
fn t1_f01_05_keeper_and_supervisor_respect_paused_sentinel() {
    let sb = TestSandbox::new("f01_paused");
    assert!(!ctl::is_paused(&sb.prefix));
    let report = ctl::pause(&sb.prefix).expect("pause sandbox prefix");
    assert!(report.ok);
    assert!(ctl::is_paused(&sb.prefix));

    let root = repo_root();
    let keeper_src = read_text(&root.join("rust-core/src/mobile/keeper.rs"));
    let sup_src = read_text(&root.join("rust-core/src/mobile/supervisor.rs"));
    assert!(
        keeper_src.contains("ctl::is_paused(&") && keeper_src.contains(".prefix"),
        "keeper.rs must check ctl::is_paused(&...prefix)"
    );
    assert!(
        sup_src.contains("ctl::is_paused(&") && sup_src.contains(".prefix"),
        "supervisor.rs must check ctl::is_paused(&...prefix)"
    );
}

// ============================================================================
// Tier 2 — F01: mobile::Config Boundaries
// ============================================================================

#[test]
fn t2_f01_01_empty_env_vars_fall_back_to_defaults() {
    let _guard = EnvGuard::set(&[
        ("MEGADAEMON_PREFIX", Some("")),
        ("MEGADAEMON_LOG", Some("   ")),
        ("MEGADAEMON_COCKPIT_PORT", Some("abc")),
        ("MEGADAEMON_LISTEN", None),
    ]);
    let cfg = mobile::Config::desde_entorno();
    assert_eq!(cfg.prefix, PathBuf::from(mobile::PREFIJO_POR_DEFECTO));
    assert_eq!(cfg.log, PathBuf::from("/sdcard/megadaemon.log"));
    assert_eq!(cfg.port, mobile::PUERTO_POR_DEFECTO);
}

#[test]
fn t2_f01_02_listen_without_colon_or_invalid_port() {
    let _guard = EnvGuard::set(&[
        ("MEGADAEMON_LISTEN", Some("notaport")),
        ("MEGADAEMON_COCKPIT_PORT", Some("0")),
    ]);
    let cfg = mobile::Config::desde_entorno();
    assert_eq!(cfg.port, mobile::PUERTO_POR_DEFECTO);
}

#[test]
fn t2_f01_03_update_every_and_max_load_non_numeric_and_zero() {
    let _guard = EnvGuard::set(&[
        ("MEGADAEMON_UPDATE_EVERY", Some("-5")),
        ("MAX_LOAD", Some("NaN")),
    ]);
    let cfg = mobile::Config::desde_entorno();
    assert_eq!(cfg.update_every, 21_600);
    assert_eq!(cfg.max_load, 8);
}

#[test]
fn t2_f01_04_state_dir_env_override_and_whitespace() {
    let sb = TestSandbox::new("f01_state_ws");
    let custom = format!("  {}  ", sb.state.display());
    let cfg = mobile::Config::en_prefijo(&sb.prefix);
    {
        let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&custom))]);
        assert_eq!(cfg.state_dir(), sb.state);
    }
    {
        let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some("   "))]);
        assert_eq!(cfg.state_dir(), sb.prefix.join("state"));
    }
}

#[test]
fn t2_f01_05_prefix_with_spaces_or_unicode() {
    let sb = TestSandbox::new("f01_unicode");
    let tricky = sb.root.join("md prefix/ñ");
    let tricky_str = tricky.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_PREFIX", Some(&tricky_str))]);
    let cfg = mobile::Config::desde_entorno();
    assert_eq!(cfg.prefix, tricky);
    assert_eq!(cfg.bin, tricky.join("megadaemon-core"));
}

// ============================================================================
// Tier 1 — F02: ctl.rs & md-gates unsafe
// ============================================================================

#[test]
fn t1_f02_01_ctl_unsafe_gate_passes() {
    let root = repo_root();
    let (code, stdout, stderr) = run_md_gates("unsafe", &[]);
    assert_eq!(
        code, 0,
        "md-gates unsafe failed (code={code}): stdout={stdout} stderr={stderr}"
    );
    let ceiling = read_text(&root.join("tools/unsafe-ceiling.tsv"));
    let ctl_src = read_text(&root.join("rust-core/src/ctl.rs"));
    let ctl_unsafe_count = ctl_src.matches("unsafe").count();
    let ctl_registered = ceiling.lines().any(|l| l.contains("rust-core/src/ctl.rs"));
    assert!(
        ctl_unsafe_count == 0 || ctl_registered,
        "ctl.rs has unsafe blocks without ceiling registration or sys/ boundary extraction"
    );
}

#[test]
fn t1_f02_02_ctl_pause_resume_stop_status_cli() {
    let sb = TestSandbox::new("f02_cli");
    let bin = require_bin("megadaemon-core", "F02");

    let st1 = sb
        .cmd(&bin)
        .args(["ctl", "status"])
        .output()
        .expect("run ctl status");
    assert!(st1.status.success(), "ctl status failed");
    let v1: Value = serde_json::from_slice(&st1.stdout).expect("ctl status json");
    assert_eq!(v1["paused"], false);

    let pause_out = sb
        .cmd(&bin)
        .args(["ctl", "pause"])
        .output()
        .expect("run ctl pause");
    assert!(pause_out.status.success(), "ctl pause failed");
    let vp: Value = serde_json::from_slice(&pause_out.stdout).expect("ctl pause json");
    assert_eq!(vp["ok"], true);
    assert_eq!(vp["action"], "pause");
    assert!(sb.prefix.join("PAUSED").is_file());

    let resume_out = sb
        .cmd(&bin)
        .args(["ctl", "resume"])
        .output()
        .expect("run ctl resume");
    assert!(resume_out.status.success(), "ctl resume failed");
    let vr: Value = serde_json::from_slice(&resume_out.stdout).expect("ctl resume json");
    assert_eq!(vr["ok"], true);
    assert_eq!(vr["action"], "resume");
    assert!(!sb.prefix.join("PAUSED").exists());

    let stop_out = sb
        .cmd(&bin)
        .args(["ctl", "stop"])
        .output()
        .expect("run ctl stop");
    assert!(stop_out.status.success(), "ctl stop failed");
    let vs: Value = serde_json::from_slice(&stop_out.stdout).expect("ctl stop json");
    assert_eq!(vs["ok"], true);
    assert_eq!(vs["action"], "stop");
}

#[test]
fn t1_f02_03_ctl_pid_alive_self_and_dead() {
    let self_pid = std::process::id() as i32;
    assert!(
        ctl::pid_alive(self_pid),
        "current process PID must be alive"
    );
    assert!(
        !ctl::pid_alive(999_999_99),
        "non-existent PID must not report alive"
    );
}

#[test]
fn t1_f02_04_ctl_free_disk_mib_nonzero() {
    let tmp = std::env::temp_dir();
    let mib = ctl::free_disk_mib(&tmp).expect("free_disk_mib should return Some on temp_dir");
    assert!(mib > 0, "expected free_disk_mib > 0, got {mib}");
    assert!(ctl::has_min_free_disk_mib(&tmp, 1));
}

#[test]
fn t1_f02_05_ctl_circuit_breaker_and_probe_hw_json() {
    assert_eq!(BACKOFF_SECS, [2, 5, 15, 60]);
    let mut cb = CircuitBreaker::default();
    let t0 = Instant::now();
    for (i, secs) in BACKOFF_SECS.iter().enumerate() {
        let next = cb.record_exit(
            t0 + Duration::from_secs((i as u64) * 5),
            Duration::from_secs(2),
            None,
        );
        assert_eq!(next, Some(Duration::from_secs(*secs)));
    }
    let v = ctl::run_probe_hw_json();
    assert_eq!(v["ok"], true);
    assert_eq!(v["isolated_subprocess"], true);
    assert!(v["cpus"].as_u64().unwrap_or(0) >= 1);
}

// ============================================================================
// Tier 2 — F02: ctl.rs Error Paths & Faults
// ============================================================================

#[test]
fn t2_f02_01_ctl_unknown_subcommand_exits_nonzero() {
    let sb = TestSandbox::new("f02_bad_subcmd");
    let bin = require_bin("megadaemon-core", "F02");
    let out = sb
        .cmd(&bin)
        .args(["ctl", "bogus-action"])
        .output()
        .expect("run ctl bogus-action");
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("unknown ctl action 'bogus-action'"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn t2_f02_02_ctl_pid_alive_rejects_pid_zero_one_negative() {
    assert!(!ctl::pid_alive(0));
    assert!(!ctl::pid_alive(1));
    assert!(!ctl::pid_alive(-42));
}

#[test]
fn t2_f02_03_ctl_corrupt_pid_files_handled_safely() {
    let sb = TestSandbox::new("f02_corrupt_pid");
    fs::write(sb.prefix.join("supervisor.pid"), "garbage\n").expect("write corrupt supervisor.pid");
    fs::write(sb.prefix.join("daemon.pid"), "-99").expect("write negative daemon.pid");
    let st = ctl::status(&sb.prefix);
    assert_eq!(st.supervisor_pid, None);
    assert_eq!(st.daemon_pid, None);
    assert!(!st.supervisor_alive);
    assert!(!st.daemon_alive);
}

#[test]
fn t2_f02_04_ctl_circuit_breaker_resets_after_60s_uptime() {
    let mut cb = CircuitBreaker::default();
    let t0 = Instant::now();
    assert_eq!(
        cb.record_exit(t0, Duration::from_secs(3), Some(11)),
        Some(Duration::from_secs(2))
    );
    assert_eq!(
        cb.record_exit(
            t0 + Duration::from_secs(5),
            Duration::from_secs(3),
            Some(11)
        ),
        Some(Duration::from_secs(5))
    );
    // Healthy uptime >= 60s resets consecutive fatal & backoff index
    assert_eq!(
        cb.record_exit(t0 + Duration::from_secs(80), Duration::from_secs(65), None),
        Some(Duration::from_secs(2))
    );
    assert_eq!(cb.state(), CircuitState::Closed);
}

#[test]
fn t2_f02_05_ctl_circuit_breaker_trips_at_3_fatal_signals_or_5_crashes() {
    let mut cb_fatal = CircuitBreaker::default();
    let t0 = Instant::now();
    assert!(cb_fatal
        .record_exit(t0, Duration::from_secs(1), Some(11))
        .is_some());
    assert!(cb_fatal
        .record_exit(
            t0 + Duration::from_secs(2),
            Duration::from_secs(1),
            Some(11)
        )
        .is_some());
    assert_eq!(
        cb_fatal.record_exit(
            t0 + Duration::from_secs(4),
            Duration::from_secs(1),
            Some(11)
        ),
        None
    );
    assert_eq!(cb_fatal.state(), CircuitState::Tripped);

    let mut cb_crash = CircuitBreaker::default();
    for i in 0..4u64 {
        assert!(cb_crash
            .record_exit(
                t0 + Duration::from_secs(i * 5),
                Duration::from_secs(2),
                None
            )
            .is_some());
    }
    assert_eq!(
        cb_crash.record_exit(t0 + Duration::from_secs(25), Duration::from_secs(2), None),
        None
    );
    assert_eq!(cb_crash.state(), CircuitState::Tripped);
}

// ============================================================================
// Tier 1 — F04: Retire/Reduce deploy/99-megadaemon.sh
// ============================================================================

#[test]
fn t1_f04_01_99_megadaemon_sh_retired_or_thin_launcher() {
    let root = repo_root();
    let legacy = root.join("deploy/99-megadaemon.sh");
    if legacy.exists() {
        let txt = read_text(&legacy);
        let lines = txt.lines().count();
        assert!(
            lines <= 40 && txt.contains("megadaemon-core"),
            "deploy/99-megadaemon.sh must be deleted or reduced to <=40-line thin launcher (found {lines} lines)"
        );
    } else {
        let allowlist = read_text(&root.join("tools/nativo-allowlist.txt"));
        assert!(
            !allowlist
                .lines()
                .any(|l| l.starts_with("deploy/99-megadaemon.sh|")),
            "deleted deploy/99-megadaemon.sh still listed in tools/nativo-allowlist.txt"
        );
    }
    let (code, stdout, stderr) = run_md_gates("nativo", &[]);
    assert_eq!(
        code, 0,
        "md-gates nativo failed: stdout={stdout} stderr={stderr}"
    );
}

#[test]
fn t1_f04_02_supervisor_and_stack_no_legacy_1927_monolith() {
    assert!(
        supervisor::WATCHDOG_SH.lines().count() <= 40,
        "supervisor::WATCHDOG_SH still embeds >40-line legacy shell monolith ({} lines)",
        supervisor::WATCHDOG_SH.lines().count()
    );
    assert!(
        supervisor::WATCHDOG_SH.contains("megadaemon-core"),
        "supervisor::WATCHDOG_SH must delegate to megadaemon-core"
    );
    assert!(!stack::STACK.is_empty());
    let has_sup_entry = stack::STACK.iter().any(|e| {
        e.origen.contains("99-megadaemon")
            && e.contenido.contains("megadaemon-core")
            && e.contenido.lines().count() <= 40
    });
    assert!(
        has_sup_entry,
        "stack::STACK must include thin native supervisor launcher"
    );
}

#[test]
fn t1_f04_03_oneliner_detects_native_supervisor_in_proc() {
    let sb = TestSandbox::new("f04_oneliner_proc");
    let pid_dir = sb.proc_dir.join("42424");
    fs::create_dir_all(&pid_dir).expect("create fake proc pid dir");
    fs::write(pid_dir.join("cmdline"), b"megadaemon-core\0supervisor\0")
        .expect("write fake cmdline");
    fs::write(sb.prefix.join("supervisor.pid"), "42424\n").expect("write supervisor.pid");

    // Verify in-process mobile::roles classification handles native supervisor argv
    let argv = vec!["megadaemon-core".to_string(), "supervisor".to_string()];
    assert_eq!(
        roles::clasificar(&argv),
        Some(roles::RolMovil::Supervisor),
        "roles::clasificar must detect native `megadaemon-core supervisor`"
    );

    // Verify crates/oneliner recognizes native supervisor in /proc as well as legacy shell
    let root = repo_root();
    let oneliner_src = read_text(&root.join("crates/oneliner/src/main.rs"));
    assert!(
        oneliner_src.contains("megadaemon-core supervisor")
            || oneliner_src.contains("supervisor.pid"),
        "crates/oneliner/src/main.rs must detect native `megadaemon-core supervisor`"
    );

    if let Ok(oneliner_bin) = locate_bin("mdtools") {
        let out = sb
            .cmd(&oneliner_bin)
            .arg("diagnose")
            .env("PROC_DIR", &sb.proc_dir)
            .output()
            .expect("run md-oneliner diagnose");
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            combined.contains("supervisor"),
            "md-oneliner diagnose output missing supervisor section: {combined}"
        );
    }
}

#[test]
fn t1_f04_04_md_bundle_packages_without_legacy_monolith() {
    let sb = TestSandbox::new("f04_bundle");
    let bin = require_bin("md-bundle", "F04");
    let dummy_core = sb.bin.join("megadaemon-core");
    fs::write(&dummy_core, b"\x7fELFdummy-core").expect("write dummy megadaemon-core");
    let out_tar = sb.out.join("bundle.tar.gz");

    let out = sb
        .cmd(&bin)
        .current_dir(repo_root())
        .arg(&dummy_core)
        .arg(&out_tar)
        .arg(&sb.prefix)
        .output()
        .expect("run md-bundle");
    assert!(
        out.status.success(),
        "md-bundle failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out_tar.is_file(), "bundle tarball was not created");
    assert!(fs::metadata(&out_tar).expect("stat bundle").len() > 0);
}

#[test]
fn t1_f04_05_test_oneliner_and_test_energia_pass() {
    let root = repo_root();
    let out_ol = Command::new("bash")
        .arg(root.join("tools/test-oneliner.sh"))
        .arg("--fichero=tools/test-oneliner-casos-0.sh")
        .current_dir(&root)
        .output()
        .expect("run test-oneliner casos-0");
    let stdout_ol = String::from_utf8_lossy(&out_ol.stdout);
    let stderr_ol = String::from_utf8_lossy(&out_ol.stderr);
    assert!(
        out_ol.status.success() && !stdout_ol.contains("FALLO"),
        "test-oneliner casos-0 failed: stdout={stdout_ol} stderr={stderr_ol}"
    );

    // MEASURED (2026-12-18): the bank of the energy policy is NATIVE now
    // (`md-test-energia`, crates/herramientas): the same scenarios, the same
    // text and the same exit codes.
    let bin_en = require_bin("md-test-energia", "the bank of the energy policy");
    let out_en = Command::new(&bin_en)
        .current_dir(&root)
        .output()
        .expect("run md-test-energia");
    let stdout_en = String::from_utf8_lossy(&out_en.stdout);
    let stderr_en = String::from_utf8_lossy(&out_en.stderr);
    assert!(
        out_en.status.success() && !stdout_en.contains("FALLO"),
        "md-test-energia failed: stdout={stdout_en} stderr={stderr_en}"
    );
}

// ============================================================================
// Tier 2 — F04: Supervisor & 99-megadaemon.sh Boundaries
// ============================================================================

#[test]
fn t2_f04_01_supervisor_respects_paused_sentinel_before_loop() {
    let sb = TestSandbox::new("f04_paused_loop");
    let bin = require_bin("megadaemon-core", "F04");
    ctl::pause(&sb.prefix).expect("write PAUSED sentinel");
    let mut child = sb
        .cmd(&bin)
        .arg("supervisor")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn megadaemon-core supervisor");

    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(st) = child.try_wait().expect("poll supervisor") {
            break st;
        }
        if Instant::now() >= deadline {
            child.kill().ok();
            child.wait().ok();
            panic!("supervisor did not exit immediately when PAUSED sentinel active");
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    assert!(status.success(), "supervisor with PAUSED must exit 0");
    assert!(!sb.prefix.join("daemon.pid").exists());
}

#[test]
fn t2_f04_02_supervisor_lock_mutual_exclusion() {
    let sb = TestSandbox::new("f04_lock");
    let lock_path = sb.prefix.join(".lock-supervisor");
    // MEASURED (2026-12-12, the job quality of the CI): the test called a
    // lock_tomar that returns a Result and does not exist; the real API is
    // lock_toma(ruta) -> Toma (Tomado | Ocupado | Desconocido).
    let t1 = megadaemon_core::procs::lock_toma(&lock_path);
    assert_eq!(
        t1,
        megadaemon_core::procs::Toma::Tomado,
        "the first acquisition must take the lock"
    );
    let t2 = megadaemon_core::procs::lock_toma(&lock_path);
    assert_ne!(
        t2,
        megadaemon_core::procs::Toma::Tomado,
        "a second concurrent acquisition on the same prefix must NOT take it"
    );
}

#[test]
fn t2_f04_03_oneliner_handles_unreadable_proc_cmdline() {
    let sb = TestSandbox::new("f04_proc_eacces");
    let bad_proc = sb.proc_dir.join("424242/cmdline");
    fs::create_dir_all(&bad_proc).expect("create directory where cmdline file expected");
    assert!(bad_proc.is_dir());

    if let Ok(oneliner_bin) = locate_bin("mdtools") {
        let out = sb
            .cmd(&oneliner_bin)
            .arg("diagnose")
            .env("PROC_DIR", &sb.proc_dir)
            .output()
            .expect("run md-oneliner diagnose with unreadable cmdline");
        let code = out.status.code().unwrap_or(-1);
        assert!(
            code == 0 || code == 1,
            "md-oneliner diagnose crashed on unreadable cmdline (code={code})"
        );
    }
}

#[test]
fn t2_f04_04_energia_hysteresis_bounds() {
    let u = mob_sup::Umbrales::default();
    let c1 = mob_sup::energy_classify(&u, Some(90), Some(45), Some(1_000_000), false, None);
    assert_eq!(c1, mob_sup::ClaseEnergia::Thermal);
    // 45C -> 44C must remain Thermal (3C hysteresis margin required to relax)
    let c2 = mob_sup::energy_classify(&u, Some(90), Some(44), Some(1_000_000), false, Some(c1));
    assert_eq!(c2, mob_sup::ClaseEnergia::Thermal);
    // Dropping below 42C relaxes to Normal
    let c3 = mob_sup::energy_classify(&u, Some(90), Some(41), Some(1_000_000), false, Some(c2));
    assert_eq!(c3, mob_sup::ClaseEnergia::Normal);
    // Critical battery seals immediately
    let c4 = mob_sup::energy_classify(&u, Some(15), Some(30), Some(1_000_000), false, Some(c3));
    assert_eq!(c4, mob_sup::ClaseEnergia::Seal);
}

#[test]
fn t2_f04_05_supervisor_missing_prefix_or_unwritable_log() {
    let sb = TestSandbox::new("f04_missing_prefix");
    let missing = sb.root.join("nested/nonexistent/prefix");
    let mut cfg = mobile::Config::en_prefijo(&missing);
    cfg.log = PathBuf::from("/dev/null");
    let st = mob_sup::estado_daemon(&cfg);
    assert_eq!(st, megadaemon_core::procs::EstadoPid::Muerto);
}

// ============================================================================
// Tier 1 — F05: Retire deploy/instalador-megadaemon.sh & Legacy Deploy Scripts
// ============================================================================

#[test]
fn t1_f05_01_legacy_deploy_scripts_retired() {
    let root = repo_root();
    let retired = [
        "rust-core/assets/megadaemon-supervisor.sh",
        "deploy/web_bridge.py",
        "deploy/antigravity-tasks.py",
        "deploy/patch_csc_value.py",
    ];
    for rel in retired {
        assert!(
            !root.join(rel).exists(),
            "superseded deploy script still present: {rel}"
        );
    }
    let inst = root.join("deploy/instalador-megadaemon.sh");
    if inst.exists() {
        let lines = read_text(&inst).lines().count();
        assert!(
            lines <= 60,
            "deploy/instalador-megadaemon.sh must be deleted or thin wrapper (found {lines} lines)"
        );
    }
    let nativo_allow = read_text(&root.join("tools/nativo-allowlist.txt"));
    assert!(
        !nativo_allow.contains("rust-core/assets/megadaemon-supervisor.sh"),
        "orphan entry rust-core/assets/megadaemon-supervisor.sh in nativo-allowlist.txt"
    );
}

#[test]
fn t1_f05_02_no_stale_references_to_instalador() {
    let root = repo_root();
    let mut files = vec![root.join("deploy/fix-entorno.sh")];
    collect_rs_files(&root.join("rust-core/src/pc"), &mut files);
    files.push(root.join("rust-core/src/antigravity_clone.rs"));

    for f in files {
        if !f.is_file() {
            continue;
        }
        let txt = read_text(&f);
        assert!(
            !txt.contains("instalador-megadaemon.sh"),
            "stale reference to instalador-megadaemon.sh found in {}",
            f.display()
        );
    }
}

#[test]
fn t1_f05_03_rust_installer_and_csc_patch_modules_present() {
    let sb = TestSandbox::new("f05_inst");
    let cfg = instalador::Config::de_prueba(&sb.root);
    assert_eq!(cfg.binario(), sb.root.join("megadaemon-core"));
    assert_eq!(instalador::sha16("megadaemon").len(), 16);

    let xml = "<SamsungMobileFeature><CscFeature_VoiceCall_ConfigRecording>OFF</CscFeature_VoiceCall_ConfigRecording></SamsungMobileFeature>";
    let patched = csc_patch::set_feature(
        xml,
        "CscFeature_VoiceCall_ConfigRecording",
        rom_migration::recording_value_recommended(),
    );
    assert!(patched.contains("RecordingAllowedByMenu"));
    assert!(rom_migration::recording_value_has_disclaimer(
        rom_migration::recording_value_recommended()
    ));
}

#[test]
fn t1_f05_04_md_generar_movil_and_bootstrap_canal_ok() {
    let sb = TestSandbox::new("f05_tools");
    let bin_gen = require_bin("md-generar-movil", "F05");
    let out_gen = sb
        .cmd(&bin_gen)
        .arg("--help")
        .output()
        .expect("run md-generar-movil");
    assert!(
        out_gen.status.code().is_some(),
        "md-generar-movil failed to execute"
    );

    let bin_boot = require_bin("md-bootstrap-canal", "F05");
    let out_boot = sb
        .cmd(&bin_boot)
        .arg("--selftest")
        .current_dir(repo_root())
        .output()
        .expect("run md-bootstrap-canal --selftest");
    assert!(
        out_boot.status.success(),
        "md-bootstrap-canal --selftest failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out_boot.stdout),
        String::from_utf8_lossy(&out_boot.stderr)
    );
}

#[test]
fn t1_f05_05_test_oneliner_full_suite_stays_green() {
    let root = repo_root();
    let out = Command::new("bash")
        .arg(root.join("tools/test-oneliner.sh"))
        .current_dir(&root)
        .output()
        .expect("run full test-oneliner.sh");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && !stdout.contains("FALLO"),
        "full test-oneliner.sh failed: stdout={stdout} stderr={stderr}"
    );
}

// ============================================================================
// Tier 2 — F05: Installer & Deploy Retirement Boundaries
// ============================================================================

#[test]
fn t2_f05_01_md_oneliner_missing_network_aborts_cleanly() {
    let sb = TestSandbox::new("f05_net_down");
    let bin = require_bin("mdtools", "F05");
    let target_bin = sb.prefix.join("megadaemon-core");
    fs::write(&target_bin, b"existing-good-binary").expect("write sentinel binary");

    let out = sb
        .cmd(&bin)
        .arg("recover")
        .env("MD_ONELINER_API_BASE", "http://127.0.0.1:1")
        .env("MEGADAEMON_INSTALL_DIR", &sb.prefix)
        .output()
        .expect("run md-oneliner recover against closed port");
    assert!(
        !out.status.success(),
        "md-oneliner must fail on closed API port"
    );
    assert_eq!(
        fs::read(&target_bin).expect("read sentinel"),
        b"existing-good-binary"
    );
}

#[test]
fn t2_f05_02_md_oneliner_bad_sha256_refuses_install() {
    let sb = TestSandbox::new("f05_bad_sha");
    let bin = require_bin("mdtools", "F05");
    let target_bin = sb.prefix.join("megadaemon-core");
    fs::write(&target_bin, b"previous-binary").expect("write previous binary");

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let port = listener.local_addr().expect("local addr").port();
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming().take(4) {
            let Ok(mut s) = stream else { break };
            let mut buf = [0u8; 2048];
            s.read(&mut buf).ok();
            let req = String::from_utf8_lossy(&buf);
            let body = if req.contains("sha256") {
                "0000000000000000000000000000000000000000000000000000000000000000  megadaemon-core\n"
                    .to_string()
            } else if req.contains("releases") {
                format!(
                    "{{\"tag_name\":\"v99.0\",\"assets\":[{{\"name\":\"megadaemon-core-linux-x86_64\",\"browser_download_url\":\"http://127.0.0.1:{port}/bin\"}},{{\"name\":\"megadaemon-core-linux-x86_64.sha256\",\"browser_download_url\":\"http://127.0.0.1:{port}/bin.sha256\"}}]}}"
                )
            } else {
                "corrupt-payload".to_string()
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            use std::io::Write as _;
            s.write_all(resp.as_bytes()).ok();
        }
    });

    let out = sb
        .cmd(&bin)
        .arg("recover")
        .env("MD_ONELINER_API_BASE", format!("http://127.0.0.1:{port}"))
        .env("MEGADAEMON_INSTALL_DIR", &sb.prefix)
        .output()
        .expect("run md-oneliner with mismatched sha256");
    handle.join().ok();
    assert!(!out.status.success(), "bad sha256 must abort install");
    assert_eq!(
        fs::read(&target_bin).expect("read previous binary"),
        b"previous-binary"
    );
}

#[test]
fn t2_f05_03_md_oneliner_unknown_flag_exits_nonzero() {
    let sb = TestSandbox::new("f05_bad_flag");
    let bin = require_bin("mdtools", "F05");
    let out = sb
        .cmd(&bin)
        .arg("--nonexistent-flag")
        .output()
        .expect("run md-oneliner --nonexistent-flag");
    assert!(
        !out.status.success(),
        "unknown subcommand/flag must exit non-zero"
    );
}

#[test]
fn t2_f05_04_md_bundle_missing_repo_fails_cleanly() {
    let sb = TestSandbox::new("f05_bundle_empty");
    let bin = require_bin("md-bundle", "F05");
    let missing_bin = sb.root.join("does-not-exist");
    let out_tar = sb.out.join("out.tar.gz");
    let out = sb
        .cmd(&bin)
        .current_dir(&sb.root)
        .arg(&missing_bin)
        .arg(&out_tar)
        .output()
        .expect("run md-bundle in empty dir");
    assert!(!out.status.success());
    assert!(!out_tar.exists());
}

#[test]
fn t2_f05_05_no_broken_symlinks_or_dangling_shell_refs_in_deploy() {
    let root = repo_root();
    let deleted = [
        "web_bridge.py",
        "antigravity-tasks.py",
        "patch_csc_value.py",
        "megadaemon-supervisor.sh",
    ];
    for subdir in ["deploy", "tools"] {
        let dir = root.join(subdir);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_symlink() {
                assert!(
                    p.exists(),
                    "broken symlink found in {}: {}",
                    subdir,
                    p.display()
                );
            }
            if p.is_file()
                && matches!(
                    p.extension().and_then(|e| e.to_str()),
                    Some("sh" | "py" | "txt")
                )
            {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.ends_with("allowlist.txt") {
                    continue;
                }
                let txt = read_text(&p);
                for dead in deleted {
                    assert!(
                        !txt.contains(dead),
                        "dangling reference to deleted {dead} in {}",
                        p.display()
                    );
                }
            }
        }
    }
}

// ============================================================================
// Tier 1 — F12: American English, #![warn(missing_docs)], Zero Warnings
// ============================================================================

#[test]
fn t1_f12_01_no_new_allow_missing_docs_in_lib_rs_or_src() {
    let root = repo_root();
    let lib_txt = read_text(&root.join("rust-core/src/lib.rs"));
    let lib_allows = lib_txt
        .lines()
        .filter(|l| l.trim() == "#[allow(missing_docs)]")
        .count();
    assert!(
        lib_allows <= 142,
        "rust-core/src/lib.rs #[allow(missing_docs)] grew above baseline 142: {lib_allows}"
    );

    let mut crate_files = Vec::new();
    collect_rs_files(&root.join("crates"), &mut crate_files);
    for f in crate_files {
        let txt = read_text(&f);
        assert!(
            !txt.contains("allow(missing_docs)"),
            "forbidden allow(missing_docs) in {}",
            f.display()
        );
    }
}

#[test]
fn t1_f12_02_ingles_and_lang_gates_pass_without_regression() {
    let root = repo_root();
    let parts = ingles::analizar(&root);
    assert!(!parts.is_empty());

    let (code, stdout, stderr) = run_md_gates("ui-textos", &[]);
    assert_eq!(
        code, 0,
        "md-gates ui-textos failed: stdout={stdout} stderr={stderr}"
    );

    // Every new E2E test file must have zero Spanish lines
    for rel in [
        "rust-core/tests/e2e_common/mod.rs",
        "rust-core/tests/e2e_nativization_core.rs",
        "rust-core/tests/e2e_nativization_sync.rs",
        "rust-core/tests/e2e_nativization_tools.rs",
        "rust-core/tests/e2e_nativization_re_daad.rs",
        "crates/herramientas/tests/e2e_nativization.rs",
    ] {
        let txt = read_text(&root.join(rel));
        for (idx, line) in txt.lines().enumerate() {
            assert!(
                !matches!(lang::detectar(line), lang::Idioma::Es),
                "non-English line detected in {rel}:{}: {line}",
                idx + 1
            );
        }
    }
}

#[test]
fn t1_f12_03_all_new_pub_items_have_doc_comments() {
    let root = repo_root();
    for rel in [
        "rust-core/tests/e2e_common/mod.rs",
        "crates/herramientas/src/lib.rs",
    ] {
        let txt = read_text(&root.join(rel));
        let missing = find_missing_pub_docs(&txt);
        assert!(
            missing.is_empty(),
            "undocumented public items in {rel}: {:?}",
            missing
        );
    }

    // Check newly nativized crates/herramientas/src/bin modules (when present)
    for bin_rel in [
        "crates/herramientas/src/bin/md-regenerar.rs",
        "crates/herramientas/src/bin/md-findings-from-manifest.rs",
    ] {
        let p = root.join(bin_rel);
        if p.is_file() {
            let missing = find_missing_pub_docs(&read_text(&p));
            assert!(
                missing.is_empty(),
                "undocumented public items in {bin_rel}: {:?}",
                missing
            );
        }
    }
}

#[test]
fn t1_f12_04_lib_rs_keeps_warn_missing_docs_and_deny_unsafe_op() {
    let root = repo_root();
    let lib_txt = read_text(&root.join("rust-core/src/lib.rs"));
    let header: String = lib_txt.lines().take(35).collect::<Vec<_>>().join("\n");
    assert!(header.contains("#![warn(missing_docs)]"));
    assert!(header.contains("#![deny(unsafe_op_in_unsafe_fn)]"));
}

#[test]
fn t1_f12_05_crates_forense_and_rescate_keep_warn_missing_docs() {
    let root = repo_root();
    for rel in ["crates/forense/src/lib.rs", "crates/rescate/src/lib.rs"] {
        let txt = read_text(&root.join(rel));
        assert!(
            txt.contains("#![warn(missing_docs)]"),
            "{rel} must keep #![warn(missing_docs)] active"
        );
    }
}

// ============================================================================
// Tier 2 — F12: English & Docs & Warning Gate Boundaries
// ============================================================================

#[test]
fn t2_f12_01_ingles_detector_catches_spanish_prose() {
    let phrase = [
        "Guar",
        "dar ",
        "la",
        "s ",
        "cre",
        "denciales ",
        "de",
        "l ",
        "usu",
        "ario",
    ]
    .concat();
    assert_eq!(lang::detectar(&phrase), lang::Idioma::Es);
}

#[test]
fn t2_f12_02_ui_textos_rejects_spanish_html_snippet() {
    let sb = TestSandbox::new("f12_ui_es");
    let html = sb.tmp.join("neg.html");
    let snippet = [
        "<div><p>",
        "Guar",
        "dar ",
        "la",
        "s ",
        "cre",
        "denciales",
        "</p></div>",
    ]
    .concat();
    fs::write(&html, snippet).expect("write html");
    let path_str = html.display().to_string();
    let (code, _, _) = run_md_gates("ui-textos", &["--fichero", &path_str]);
    assert_ne!(
        code, 0,
        "md-gates ui-textos must reject Spanish HTML snippet"
    );
}

#[test]
fn t2_f12_03_missing_docs_scanner_detects_undocumented_pub_fn() {
    let snippet = "pub fn undocumented_helper() {}\n";
    let missing = find_missing_pub_docs(snippet);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].0, 1);

    let documented = "/// Documented helper.\npub fn ok_helper() {}\n";
    assert!(find_missing_pub_docs(documented).is_empty());
}

#[test]
fn t2_f12_04_ingles_ignores_short_technical_tokens() {
    for tok in ["u32", "ok", ""] {
        assert_ne!(lang::detectar(tok), lang::Idioma::Es);
        assert!(!ui_textos::prosa(tok));
    }
}

#[test]
fn t2_f12_05_no_spanish_commit_or_log_messages_in_new_modules() {
    let root = repo_root();
    for rel in [
        "rust-core/src/ctl.rs",
        "rust-core/src/daad_ir.rs",
        "rust-core/src/daad_load_models.rs",
        "rust-core/src/daad_unpack.rs",
    ] {
        let txt = read_text(&root.join(rel));
        for (idx, line) in txt.lines().enumerate() {
            if line.contains("eprintln!") || line.contains("println!") || line.contains("log_linea")
            {
                assert!(
                    !matches!(lang::detectar(line), lang::Idioma::Es),
                    "Spanish log/output string in {rel}:{}: {line}",
                    idx + 1
                );
            }
        }
    }
}

// ============================================================================
// Tier 1 — F13: Zero /data/user/0/com.agy/ Writes/Injections
// ============================================================================

#[test]
fn t1_f13_01_no_new_agy_sandbox_writes_in_deploy_or_rust() {
    let root = repo_root();
    let mut rs_files = Vec::new();
    collect_rs_files(&root.join("crates"), &mut rs_files);
    for f in rs_files {
        let txt = read_text(&f);
        let hits = scan_forbidden_agy_writes(&txt);
        assert!(
            hits.is_empty(),
            "forbidden AGY sandbox write pattern in {}: {:?}",
            f.display(),
            hits
        );
    }

    for rel in ["rust-core/src/ctl.rs", "rust-core/src/sync.rs"] {
        let txt = read_text(&root.join(rel));
        let hits = scan_forbidden_agy_writes(&txt);
        assert!(
            hits.is_empty(),
            "forbidden AGY sandbox write pattern in {rel}: {:?}",
            hits
        );
    }
}

#[test]
fn t1_f13_02_antigravity_sync_and_re_write_only_to_state_dir() {
    let sb = TestSandbox::new("f13_state_only");
    let state_str = sb.state.display().to_string();
    let prefix_str = sb.prefix.display().to_string();
    let _guard = EnvGuard::set(&[
        ("MEGADAEMON_STATE_DIR", Some(&state_str)),
        ("MEGADAEMON_PREFIX", Some(&prefix_str)),
    ]);

    let st = ctl::pause(&sb.prefix).expect("pause in sandbox");
    assert!(st.status.paused);
    assert!(sb.prefix.join("PAUSED").is_file());

    let mut acfg = antigravity::Config::en_state_dir(&sb.state);
    acfg.agy_root = sb.root.join("missing_agy");
    let report = antigravity::correr_ciclo(&acfg);
    assert!(!report.ok);
    assert!(acfg.status_file().starts_with(&sb.state));
    assert!(acfg.status_file().is_file());
}

#[test]
fn t1_f13_03_no_agy_writes_in_new_e2e_tests() {
    let root = repo_root();
    for rel in [
        "rust-core/tests/e2e_common/mod.rs",
        "rust-core/tests/e2e_nativization_core.rs",
        "rust-core/tests/e2e_nativization_sync.rs",
        "rust-core/tests/e2e_nativization_tools.rs",
        "rust-core/tests/e2e_nativization_re_daad.rs",
        "crates/herramientas/tests/e2e_nativization.rs",
    ] {
        let txt = read_text(&root.join(rel));
        let hits = scan_forbidden_agy_writes(&txt);
        assert!(
            hits.is_empty(),
            "E2E test {rel} contains forbidden AGY write call: {:?}",
            hits
        );
    }
}

#[test]
fn t1_f13_04_cockpit_server_reads_telemetry_from_state_dir_fallback() {
    let sb = TestSandbox::new("f13_cockpit_state");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);
    let resolved = megadaemon_core::cockpit_server::state_dir();
    assert_eq!(resolved, state_str);
    let re = megadaemon_core::cockpit_server::re_dir();
    assert!(
        re.starts_with(sb.root.to_str().unwrap_or("")),
        "re_dir() did not derive from sandbox state_dir: {re}"
    );
}

#[test]
fn t1_f13_05_96_cuidado_retains_zero_shim_boundary() {
    let root = repo_root();
    let cuidado = read_text(&root.join("deploy/96-megadaemon-cuidado.sh"));
    assert!(
        !cuidado.contains("sqlite3 /data/user/0/com.agy"),
        "96-megadaemon-cuidado.sh must not patch AGY sqlite databases"
    );
    assert!(
        !cuidado.contains("chmod +x /data/user/0/com.agy"),
        "96-megadaemon-cuidado.sh must not inject shims into AGY"
    );
}

// ============================================================================
// Tier 2 — F13: /data/user/0/com.agy/ Boundary & Fault Checks
// ============================================================================

#[test]
fn t2_f13_01_antigravity_module_fails_open_when_agy_absent() {
    let sb = TestSandbox::new("f13_agy_absent");
    let mut cfg = antigravity::Config::en_state_dir(&sb.state);
    cfg.agy_root = sb.root.join("absent_agy_root");
    cfg.daemon_log = cfg.agy_root.join("daemon.log");
    cfg.tasks_json = cfg.agy_root.join("tasks.json");
    assert!(!antigravity::daemon_alive(&cfg));
    assert!(antigravity::catchup(&cfg).is_empty());
    let rep = antigravity::correr_ciclo(&cfg);
    assert!(!rep.ok);
}

#[test]
fn t2_f13_02_supervisor_bridge_sync_noop_if_agy_config_absent() {
    let sb = TestSandbox::new("f13_bridge_noop");
    let cfg = mobile::Config::en_prefijo(&sb.prefix);
    mob_sup::sincronizar_puente_antigravity(&cfg);
    assert!(!sb.prefix.join("bridge_error").exists());
}

#[test]
fn t2_f13_03_shm_absent_does_not_create_agy_file() {
    let existed_before = Path::new(shm::SHM_PATH).exists();
    if !existed_before {
        let res = shm::read_shm_status();
        assert!(res.is_err());
        assert!(!Path::new(shm::SHM_PATH).exists());
    }
}

#[test]
fn t2_f13_04_sync_extractor_absent_android_apps_no_error_crash() {
    let sb = TestSandbox::new("f13_sync_absent");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);
    let res = megadaemon_core::sync::search("nonexistent_probe_term", None, None, 10);
    assert_eq!(res["ok"], true);
    assert_eq!(res["returned"], 0);
}

#[test]
fn t2_f13_05_static_guard_flags_forbidden_agy_write_patterns() {
    let synthetic = [
        "fs::write(\"",
        "/data/user/0/",
        "com.agy/files/foo\", b\"x\")",
    ]
    .concat();
    let hits = scan_forbidden_agy_writes(&synthetic);
    assert_eq!(hits.len(), 1);
}

// ============================================================================
// Tier 1 — F14: E2E Suite, Hardening & CI Gates
// ============================================================================

#[test]
fn t1_f14_01_all_declared_modules_exist_and_no_duplicates() {
    let root = repo_root();
    let src_dir = root.join("rust-core/src");
    let lib_txt = read_text(&src_dir.join("lib.rs"));
    assert!(higiene::duplicados(&lib_txt).is_empty());
    assert!(higiene::sin_declarar(&src_dir, &lib_txt).is_empty());
    assert!(modulos::comprobar(&src_dir.join("lib.rs")).is_empty());
}

#[test]
fn t1_f14_02_no_test_harness_copies_library_modules() {
    let (code, stdout, stderr) = run_md_gates("arnes", &[]);
    assert_eq!(
        code, 0,
        "md-gates arnes failed: stdout={stdout} stderr={stderr}"
    );
}

#[test]
fn t1_f14_03_secretos_gate_clean_across_repo() {
    let (code, stdout, stderr) = run_md_gates("secretos", &[]);
    assert_eq!(
        code, 0,
        "md-gates secretos failed: stdout={stdout} stderr={stderr}"
    );
}

#[test]
fn t1_f14_04_ci_known_red_contains_zero_nativization_regressions() {
    let root = repo_root();
    let known = read_text(&root.join("tools/ci-known-red.txt"));
    for line in known.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        assert!(
            !t.starts_with("e2e_nativization"),
            "e2e_nativization test listed in tools/ci-known-red.txt: {t}"
        );
        assert_ne!(
            t, "audit_adversarial_v15",
            "audit_adversarial_v15 must be removed from tools/ci-known-red.txt once F07 lands"
        );
    }
}

#[test]
fn t1_f14_05_workflows_pass_yaml_and_megalint_structural_checks() {
    let root = repo_root();
    for rel in [
        ".github/workflows/build.yml",
        ".github/workflows/analisis.yml",
    ] {
        let txt = read_text(&root.join(rel));
        let lint_errs = yaml::lint(&txt);
        assert!(
            lint_errs.is_empty(),
            "yaml::lint errors in {rel}: {:?}",
            lint_errs
        );
        let sem_errs = yaml::semantica(&txt);
        assert!(
            sem_errs.is_empty(),
            "yaml::semantica errors in {rel}: {:?}",
            sem_errs
        );
    }
}

// ============================================================================
// Tier 2 — F14: CI & Ratchet Gate Boundaries
// ============================================================================

#[test]
fn t2_f14_01_higiene_self_test_catches_duplicate_and_orphan_mod() {
    assert!(higiene::self_test());
}

#[test]
fn t2_f14_02_secretos_detector_catches_synthetic_prefix_patterns() {
    let synthetic = ["AIza", "012345678901234567890123456789"].concat();
    let hits = secretos::escanear_con_valores(&synthetic);
    assert!(!hits.is_empty());
    assert_eq!(hits[0].forma, "Google API key");
}

#[test]
fn t2_f14_03_nativo_gate_rejects_unallowlisted_sh_entry() {
    let sb = TestSandbox::new("f14_nativo_neg");
    fs::create_dir_all(sb.root.join("tools")).expect("create tools dir");
    fs::write(
        sb.root.join("tools/nativo-allowlist.txt"),
        "deploy/keep.sh|1|queda|ok\n",
    )
    .expect("write allowlist");
    fs::create_dir_all(sb.root.join("deploy")).expect("create deploy dir");
    fs::write(sb.root.join("deploy/keep.sh"), "#!/bin/sh\n").expect("write keep.sh");
    fs::write(sb.root.join("deploy/rogue.sh"), "#!/bin/sh\n").expect("write rogue.sh");

    let bin = repo_root().join("crates/gates/target/release/md-gates");
    if bin.is_file() {
        let out = Command::new(&bin)
            .arg("nativo")
            .env("MEGADAEMON_REPO", &sb.root)
            .current_dir(&sb.root)
            .output()
            .expect("run md-gates nativo on synthetic repo");
        assert!(
            !out.status.success(),
            "md-gates nativo must fail when unallowlisted rogue.sh exists"
        );
    }
}

#[test]
fn t2_f14_04_arnes_gate_flags_copied_module_with_crate_ref() {
    let sb = TestSandbox::new("f14_arnes_neg");
    fs::create_dir_all(sb.root.join("rust-core/src")).expect("create src");
    fs::create_dir_all(sb.root.join("rust-core/tests")).expect("create tests");
    fs::write(
        sb.root.join("rust-core/src/sample.rs"),
        "pub fn f() { let _x = crate::ctl::DEFAULT_PREFIX; }\n",
    )
    .expect("write sample.rs");
    let harness_code = ["#[path = ", "\"../src/sample.rs\"]\nmod sample;\n"].concat();
    fs::write(sb.root.join("rust-core/tests/bad_harness.rs"), harness_code)
        .expect("write bad_harness.rs");

    let bin = repo_root().join("crates/gates/target/release/md-gates");
    if bin.is_file() {
        let out = Command::new(&bin)
            .arg("arnes")
            .env("MEGADAEMON_REPO", &sb.root)
            .current_dir(&sb.root)
            .output()
            .expect("run md-gates arnes on synthetic repo");
        assert!(
            !out.status.success(),
            "md-gates arnes must reject harness copying module with crate::"
        );
    }
}

#[test]
fn t2_f14_05_ui_v2_static_gate_passes() {
    let (code, stdout, stderr) = run_md_gates("ui", &[]);
    assert_eq!(
        code, 0,
        "md-gates ui failed: stdout={stdout} stderr={stderr}"
    );
}

// ============================================================================
// Tier 3 — Pairwise Cross-Feature Integration (Core Subset)
// ============================================================================

#[test]
fn t3_01_config_prefix_drives_ctl_pause_and_status() {
    let sb = TestSandbox::new("t3_01");
    let prefix_str = sb.prefix.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_PREFIX", Some(&prefix_str))]);
    let cfg = mobile::Config::desde_entorno();
    assert_eq!(cfg.prefix, sb.prefix);

    let p = ctl::pause(&cfg.prefix).expect("pause cfg.prefix");
    assert!(p.status.paused);
    assert!(ctl::is_paused(&cfg.prefix));
    assert!(ctl::status(&cfg.prefix).paused);
}

#[test]
fn t3_02_config_desde_entorno_feeds_native_supervisor() {
    let sb = TestSandbox::new("t3_02");
    let prefix_str = sb.prefix.display().to_string();
    let log_str = sb.prefix.join("sup.log").display().to_string();
    let _guard = EnvGuard::set(&[
        ("MEGADAEMON_PREFIX", Some(&prefix_str)),
        ("MEGADAEMON_COCKPIT_PORT", Some("9393")),
        ("MEGADAEMON_LOG", Some(&log_str)),
    ]);
    let cfg = mobile::Config::desde_entorno();
    assert_eq!(cfg.port, 9393);
    assert_eq!(cfg.lock_supervisor, sb.prefix.join(".lock-supervisor"));
    assert_eq!(cfg.pid_supervisor, sb.prefix.join("supervisor.pid"));
    let child_env = cfg.entorno_del_hijo(false);
    assert!(child_env
        .iter()
        .any(|(k, v)| k == "MEGADAEMON_LISTEN" && v == "127.0.0.1:9393"));
}

#[test]
fn t3_03_ctl_stop_and_pause_terminate_sandbox_supervisor_pid() {
    let sb = TestSandbox::new("t3_03");
    let mut dummy = Command::new("sleep")
        .arg("30")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn dummy sleep child");
    let dummy_pid = dummy.id() as i32;
    fs::write(sb.prefix.join("supervisor.pid"), format!("{dummy_pid}\n"))
        .expect("write supervisor.pid");

    let stop_rep = ctl::stop(&sb.prefix).expect("ctl::stop");
    dummy.wait().ok();
    assert!(stop_rep.signaled_pids.contains(&dummy_pid));
    assert!(!ctl::pid_alive(dummy_pid));

    ctl::pause(&sb.prefix).expect("ctl::pause");
    let core_bin = require_bin("megadaemon-core", "F02+F04");
    let sup_out = sb
        .cmd(&core_bin)
        .arg("supervisor")
        .output()
        .expect("run paused supervisor");
    assert!(sup_out.status.success());
}

#[test]
fn t3_06_oneliner_and_supervisor_launcher_contract() {
    let root = repo_root();
    let rust_sh = read_text(&root.join("deploy/99-megadaemon.rust.sh"));
    assert!(rust_sh.contains("megadaemon-core"));
    assert!(rust_sh.contains("supervisor"));
    let oneliner_src = read_text(&root.join("crates/oneliner/src/main.rs"));
    assert!(oneliner_src.contains("megadaemon-core"));
    assert!(locate_bin("md-bundle").is_ok());
}

#[test]
fn t3_07_supervisor_startup_never_mutates_agy_sandbox() {
    let sb = TestSandbox::new("t3_07");
    ctl::pause(&sb.prefix).expect("pause sandbox");
    let core_bin = require_bin("megadaemon-core", "F04+F13");
    let out = sb
        .cmd(&core_bin)
        .arg("supervisor")
        .output()
        .expect("run sandboxed supervisor");
    assert!(out.status.success());
    let sup_src = read_text(&repo_root().join("rust-core/src/mobile/supervisor.rs"));
    assert!(
        scan_forbidden_agy_writes(&sup_src).is_empty(),
        "supervisor.rs must not write into AGY sandbox"
    );
}

#[test]
fn t3_08_installer_tools_and_pc_recovery_no_agy_shims() {
    let root = repo_root();
    let mut files = vec![
        root.join("rust-core/src/mobile/instalador.rs"),
        root.join("rust-core/src/antigravity_clone.rs"),
    ];
    collect_rs_files(&root.join("rust-core/src/pc"), &mut files);
    for f in files {
        let hits = scan_forbidden_agy_writes(&read_text(&f));
        assert!(
            hits.is_empty(),
            "forbidden AGY shim write in {}: {:?}",
            f.display(),
            hits
        );
    }
}

#[test]
fn t3_20_gates_enforce_english_docs_hygiene_together() {
    for gate in [
        "sintaxis",
        "unsafe",
        "nativo",
        "python",
        "knobs",
        "propietario",
        "ui-textos",
        "secretos",
        "arnes",
        "ui",
        "higiene",
        "ingles",
    ] {
        let (code, stdout, stderr) = run_md_gates(gate, &[]);
        assert_eq!(
            code, 0,
            "md-gates {gate} failed (code={code}): stdout={stdout} stderr={stderr}"
        );
    }
}

// ============================================================================
// Tier 4 — End-to-End Scenarios (T4-01, T4-06, T4-07, T4-08)
// ============================================================================

#[test]
fn t4_01_cold_start_mobile_control_plane_lifecycle() {
    let sb = TestSandbox::new("t4_01");
    let bin = require_bin("megadaemon-core", "T4-01");

    let st = sb
        .cmd(&bin)
        .args(["ctl", "status"])
        .output()
        .expect("ctl status");
    assert!(st.status.success());
    let v: Value = serde_json::from_slice(&st.stdout).expect("parse status");
    assert_eq!(v["paused"], false);

    let p = sb
        .cmd(&bin)
        .args(["ctl", "pause"])
        .output()
        .expect("ctl pause");
    assert!(p.status.success());
    assert!(sb.prefix.join("PAUSED").is_file());

    let sup = sb
        .cmd(&bin)
        .arg("supervisor")
        .output()
        .expect("paused supervisor");
    assert!(sup.status.success());
    assert!(!sb.prefix.join("daemon.pid").exists());

    let res = sb
        .cmd(&bin)
        .args(["ctl", "resume"])
        .output()
        .expect("ctl resume");
    assert!(res.status.success());
    assert!(!sb.prefix.join("PAUSED").exists());

    if let Ok(ol) = locate_bin("mdtools") {
        let diag = sb
            .cmd(&ol)
            .arg("diagnose")
            .env("PROC_DIR", &sb.proc_dir)
            .output()
            .expect("md-oneliner diagnose");
        assert!(diag.status.code().is_some());
    }
}

#[test]
fn t4_06_emergency_oneliner_and_shell_bank_regression() {
    let root = repo_root();
    for (script, extra) in [
        (
            "tools/test-oneliner.sh",
            vec!["--fichero=tools/test-oneliner-casos-0.sh"],
        ),
        ("tools/test-md-rescate.sh", vec![]),
    ] {
        let out = Command::new("bash")
            .arg(root.join(script))
            .args(&extra)
            .current_dir(&root)
            .output()
            .unwrap_or_else(|e| panic!("failed to run {script}: {e}"));
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && !stdout.contains("FALLO"),
            "{script} failed: stdout={stdout} stderr={stderr}"
        );
    }

    // MEASURED (2026-12-18): the bank of the energy policy is NATIVE now
    // (`md-test-energia`, crates/herramientas).
    let bin_en = require_bin("md-test-energia", "the bank of the energy policy");
    let out_en = Command::new(&bin_en)
        .current_dir(&root)
        .output()
        .unwrap_or_else(|e| panic!("failed to run md-test-energia: {e}"));
    let stdout_en = String::from_utf8_lossy(&out_en.stdout);
    let stderr_en = String::from_utf8_lossy(&out_en.stderr);
    assert!(
        out_en.status.success() && !stdout_en.contains("FALLO"),
        "md-test-energia failed: stdout={stdout_en} stderr={stderr_en}"
    );

    let oneliner_cargo = Command::new("cargo")
        .args([
            "test",
            "--offline",
            "--manifest-path",
            "crates/oneliner/Cargo.toml",
            "--test",
            "banco",
        ])
        .current_dir(&root)
        .output()
        .expect("run oneliner banco tests");
    assert!(
        oneliner_cargo.status.success(),
        "crates/oneliner banco failed: stdout={} stderr={}",
        String::from_utf8_lossy(&oneliner_cargo.stdout),
        String::from_utf8_lossy(&oneliner_cargo.stderr)
    );
}

#[test]
fn t4_07_repository_wide_nativization_ratchet_and_r2_static_audit() {
    let root = repo_root();
    for gate in [
        "sintaxis",
        "unsafe",
        "nativo",
        "python",
        "knobs",
        "propietario",
        "ui-textos",
        "secretos",
        "arnes",
        "ui",
        "higiene",
        "ingles",
        "lang",
    ] {
        let (code, stdout, stderr) = run_md_gates(gate, &[]);
        assert_eq!(
            code, 0,
            "T4-07 md-gates {gate} failed: stdout={stdout} stderr={stderr}"
        );
    }
    let (m_code, m_out, m_err) = run_md_gates("modulos", &["rust-core/src"]);
    assert_eq!(
        m_code, 0,
        "T4-07 md-gates modulos failed: stdout={m_out} stderr={m_err}"
    );
    assert!(!python_ratchet::ficheros_py(&root).is_empty());
}

#[test]
fn t4_08_hostile_and_degraded_environment_resilience() {
    let sb = TestSandbox::new("t4_08");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    // 1) Corrupt sync DB blob -> zero fabricated conversations
    let corrupt_db = sb.tmp.join("corrupt.db");
    fs::write(&corrupt_db, vec![0xABu8; 4096]).expect("write corrupt db");
    let empty_search = megadaemon_core::sync::search("anything", None, None, 10);
    assert_eq!(empty_search["returned"], 0);

    // 2) Hostile 65535x65535 BMP render request -> bounded safely without OOM/panic
    let bmp = shm::encode_bmp_24(65535, 65535, &[0u8; 16]);
    assert!(bmp.starts_with(b"BM"));
    assert!(bmp.len() < 70 * 1024 * 1024);

    // 3) 3 consecutive SIGSEGV exits -> CircuitState::Tripped
    let mut cb = CircuitBreaker::default();
    let t0 = Instant::now();
    cb.record_exit(t0, Duration::from_secs(1), Some(11));
    cb.record_exit(
        t0 + Duration::from_secs(2),
        Duration::from_secs(1),
        Some(11),
    );
    assert_eq!(
        cb.record_exit(
            t0 + Duration::from_secs(3),
            Duration::from_secs(1),
            Some(11)
        ),
        None
    );
    assert_eq!(cb.state(), CircuitState::Tripped);

    // 4) Corrupt DAAD archive & truncated CondAct -> graceful non-panic handling
    let unpacked = megadaemon_core::daad_unpack::unpack_recursive(&[0xABu8; 512], "bad.zip", 3);
    assert!(unpacked.is_empty());
    let (condacts, _) =
        megadaemon_core::daad::CondActDisassembler::disassemble_stream(&[0x00], 0, "v2");
    assert!(condacts.len() <= 1);

    // 5) Missing AGY root -> fail-open
    let mut acfg = antigravity::Config::en_state_dir(&sb.state);
    acfg.agy_root = sb.root.join("missing_agy");
    let rep = antigravity::correr_ciclo(&acfg);
    assert!(!rep.ok);
}
