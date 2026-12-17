//! The system tests of the core: the shell, the audit, the watcher, the
//! package store, the task store and the PTY.
//!
//! They are the tests that touch the real system (a temporary directory, a
//! real process, a real pseudo-terminal): the properties of the parsers live
//! in `properties.rs`.

use agy_core::{ops, pty, run_shell, watch_file, RepoAudit};
use agy_testkit::{check, temp_dir, write};
use std::time::Duration;

/// The environment is GLOBAL and the tests of a binary run in parallel: the
/// tests that change it are serialized with this lock.
///
/// MEASURED (2026-12-17, the CI): two tests changed `HOME` at the same time
/// and the store of the tasks was read from the wrong directory: the suite
/// was green in the sandbox and red in the runner.
static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The shell returns the exit code of the command.
#[test]
fn the_shell_returns_the_exit_code() {
    for code in [0u8, 1, 2, 7, 42, 127, 255] {
        let res = run_shell(&format!("exit {code}"), None).expect("sh must run");
        assert_eq!(res.exit_code, code as i32, "the exit code of `exit {code}`");
    }
}

/// The stdout and the stderr do not mix.
#[test]
fn the_shell_separates_the_stdout_and_the_stderr() {
    let res = run_shell("printf out; printf err 1>&2", None).expect("sh must run");
    assert_eq!(res.stdout, "out");
    assert_eq!(res.stderr, "err");
    assert_eq!(res.exit_code, 0);
}

/// The command that does not exist is a 127 (the shell says so), not a panic.
#[test]
fn the_shell_of_a_command_that_does_not_exist() {
    let res = run_shell("agy_next_command_that_does_not_exist_12345", None).expect("sh must run");
    assert_eq!(res.exit_code, 127);
}

/// The shell runs in the directory that it is given.
#[test]
fn the_shell_runs_in_the_directory_it_is_given() {
    let dir = temp_dir("cwd");
    let res = run_shell("pwd", Some(&dir)).expect("sh must run");
    let printed = res.stdout.trim();
    let real = std::fs::canonicalize(&dir).unwrap_or(dir.clone());
    let printed =
        std::fs::canonicalize(printed).unwrap_or_else(|_| std::path::PathBuf::from(printed));
    assert_eq!(printed, real, "the command did not run in the directory");
}

/// The shell never panics, whatever the command is.
#[test]
fn the_shell_never_panics() {
    check(300, |rng, _| {
        let cmd = rng.string(32);
        let _ = run_shell(&cmd, None);
        Ok(())
    });
}

/// The audit counts the files, the bytes and the extensions.
#[test]
fn the_audit_counts_the_files_and_the_bytes() {
    let dir = temp_dir("audit");
    write(&dir.join("a.rs"), "fn main() {}");
    write(&dir.join("b.py"), "print(1)");
    write(&dir.join("sub/c.txt"), "hello");
    let audit = RepoAudit::scan("demo", &dir);
    assert!(audit.exists);
    assert_eq!(audit.total_files, 3, "the files: {:?}", audit.by_ext);
    assert_eq!(audit.total_bytes, 12 + 8 + 5, "the bytes");
    assert_eq!(audit.by_ext.get("rs"), Some(&1));
    assert_eq!(audit.by_ext.get("py"), Some(&1));
    assert_eq!(
        audit.by_ext.get("txt"),
        None,
        "the extensions of interest only"
    );
}

/// The audit ignores the noise of the build.
#[test]
fn the_audit_ignores_the_noise() {
    let dir = temp_dir("audit-noise");
    write(&dir.join("keep.rs"), "x");
    write(&dir.join("target/skip.rs"), "x");
    write(&dir.join(".git/skip.rs"), "x");
    write(&dir.join("node_modules/skip.js"), "x");
    let audit = RepoAudit::scan("noise", &dir);
    assert_eq!(audit.total_files, 1, "the noise was counted");
}

/// The audit of a directory that does not exist is empty (and does not panic).
#[test]
fn the_audit_of_a_directory_that_does_not_exist() {
    let audit = RepoAudit::scan("ghost", std::path::Path::new("/agy-next/does/not/exist"));
    assert!(!audit.exists);
    assert_eq!(audit.total_files, 0);
    assert_eq!(audit.total_bytes, 0);
    assert!(audit.by_ext.is_empty());
    assert!(audit.capabilities.is_empty());
    assert!(audit.to_json().contains("\"exists\":false"));
}

/// The audit finds the capabilities of a repository.
#[test]
fn the_audit_finds_the_capabilities() {
    let dir = temp_dir("audit-caps");
    write(&dir.join("build.sh"), "#!/bin/sh");
    write(&dir.join("Cargo.toml"), "[package]");
    write(&dir.join(".github/workflows/ci.yml"), "name: ci");
    let audit = RepoAudit::scan("caps", &dir);
    assert!(audit
        .capabilities
        .contains(&"automated_build_script".to_string()));
    assert!(audit.capabilities.contains(&"rust_workspace".to_string()));
    assert!(audit
        .capabilities
        .contains(&"github_actions_ci".to_string()));
}

/// The watcher stops after the ticks that it is given.
#[test]
fn the_watcher_stops_after_its_ticks() {
    let dir = temp_dir("watch");
    let file = dir.join("f.txt");
    write(&file, "one");
    let mut ticks = 0u32;
    watch_file(&file, Duration::from_millis(1), Some(3), |_| ticks += 1);
    assert!(
        ticks <= 3,
        "the watcher ran more ticks than the limit: {ticks}"
    );
}

/// The watcher fires when the file changes.
#[test]
fn the_watcher_fires_when_the_file_changes() {
    let dir = temp_dir("watch-change");
    let file = dir.join("f.txt");
    write(&file, "one");
    let counter = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let sink = counter.clone();
    let path = file.clone();
    let handle = std::thread::spawn(move || {
        watch_file(&path, Duration::from_millis(5), Some(40), move |_| {
            sink.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
    });
    std::thread::sleep(Duration::from_millis(20));
    write(&file, "two");
    handle.join().expect("the watcher must end");
    assert!(
        counter.load(std::sync::atomic::Ordering::Relaxed) > 0,
        "the watcher did not fire"
    );
}

/// The watcher of a file that does not exist does NOT fire (it would report
/// a change of nothing, once per tick).
#[test]
fn the_watcher_of_a_file_that_does_not_exist_does_not_fire() {
    let dir = temp_dir("watch-missing");
    let file = dir.join("ghost.txt");
    let mut ticks = 0u32;
    watch_file(&file, Duration::from_millis(1), Some(5), |_| ticks += 1);
    assert_eq!(ticks, 0, "the watcher fired for a file that does not exist");
}

/// The package store and the task store (the environment is set here and
/// restored here: the tests of the same binary run in parallel).
#[test]
fn the_package_and_task_stores() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("ops");
    let prefix = dir.join("usr");
    let status = "Package: alpha\nVersion: 1.2.3\nStatus: install ok installed\n\nPackage: beta\nVersion: 0.1\nStatus: install ok installed\n\nPackage: gamma\nVersion: 9\nStatus: deinstall ok config-files\n";
    write(&prefix.join("var/lib/dpkg/status"), status);
    let home = dir.join("home");
    std::env::set_var("PREFIX", &prefix);
    std::env::set_var("HOME", &home);

    let packages = ops::list_installed_packages();
    assert_eq!(packages.len(), 2, "the installed packages: {packages:?}");
    assert_eq!(packages[0].name, "alpha");
    assert_eq!(packages[0].version, "1.2.3");
    assert_eq!(packages[1].name, "beta");

    let selftest = ops::pkg_selftest_json();
    assert!(selftest.contains("\"installed_packages\":2"), "{selftest}");

    assert!(ops::daemon_add("backup", "daily", "echo backup").is_ok());
    assert!(ops::daemon_add("sync", "hourly", "echo sync").is_ok());
    let tasks = ops::daemon_list();
    assert_eq!(tasks.len(), 2, "the tasks: {tasks:?}");
    assert_eq!(tasks[0].0, "backup");

    // The same name replaces the task (and does not duplicate it).
    assert!(ops::daemon_add("backup", "weekly", "echo backup2").is_ok());
    assert_eq!(ops::daemon_list().len(), 2, "the task was duplicated");

    let run = ops::daemon_run_now("backup").expect("the task must run");
    assert!(run.contains("\"exit_code\":0"), "{run}");
    assert!(run.contains("backup2"), "{run}");

    assert!(ops::daemon_remove("backup").expect("the removal must work"));
    assert_eq!(ops::daemon_list().len(), 1);
    assert!(!ops::daemon_remove("backup").expect("the removal must work"));
    assert!(
        ops::daemon_run_now("ghost").is_err(),
        "a task that does not exist"
    );
}

/// The task store does not accept a name with a TAB (it would corrupt the
/// store: the format is a TSV).
#[test]
fn the_task_store_rejects_the_control_characters() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("ops-tsv");
    std::env::set_var("HOME", &dir);
    assert!(
        ops::daemon_add("bad\tname", "daily", "echo x").is_err(),
        "a TAB in the name"
    );
    assert!(
        ops::daemon_add("ok", "bad\tschedule", "echo x").is_err(),
        "a TAB in the schedule"
    );
    assert!(
        ops::daemon_add("ok", "daily", "echo\nsecond").is_err(),
        "a NEWLINE in the command"
    );
    assert!(
        ops::daemon_list().is_empty(),
        "the store was written anyway"
    );
}

/// The PTY runs the command and returns what it printed.
#[test]
fn the_pty_runs_the_command() {
    let res = pty::run_in_pty("echo pty_ok").expect("the pty must run");
    assert_eq!(res.exit_code, 0);
    assert!(res.output.contains("pty_ok"), "{}", res.output);
}

/// The PTY returns the exit code of the command.
#[test]
fn the_pty_returns_the_exit_code() {
    let res = pty::run_in_pty("exit 7").expect("the pty must run");
    assert_eq!(res.exit_code, 7);
}

/// The PTY does NOT panic with a command that carries a NUL (the C string
/// cannot hold it).
#[test]
fn the_pty_does_not_panic_with_a_nul() {
    let outcome = std::panic::catch_unwind(|| pty::run_in_pty("echo a\0b"));
    assert!(
        outcome.is_ok(),
        "the pty panicked with a NUL in the command"
    );
}

/// The PTY survives a lot of output.
#[test]
fn the_pty_survives_a_lot_of_output() {
    let res =
        pty::run_in_pty("for i in $(seq 1 500); do echo line_$i; done").expect("the pty must run");
    assert_eq!(res.exit_code, 0);
    assert!(res.output.contains("line_500"), "the output was truncated");
}
