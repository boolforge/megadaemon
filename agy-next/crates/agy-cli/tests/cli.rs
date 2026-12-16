//! The end-to-end tests of the CLI: the binary is run as a user runs it.

use agy_testkit::{json_valid, temp_dir, write};
use std::io::Write;
use std::process::{Command, Stdio};

/// The binary under test (the path of the built binary).
const BIN: &str = env!("CARGO_BIN_EXE_agy-next");

/// Runs the CLI and returns what it printed and how it ended.
fn run(args: &[&str]) -> (String, String, bool) {
    let out = Command::new(BIN)
        .args(args)
        .output()
        .expect("the CLI must run");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.success(),
    )
}

/// The telemetry of the host.
#[test]
fn the_status_prints_the_telemetry() {
    let (stdout, _stderr, ok) = run(&["status"]);
    assert!(ok, "the status must succeed");
    assert!(
        json_valid(stdout.trim()),
        "the status is not valid JSON: {stdout}"
    );
    assert!(stdout.contains("\"os\""), "{stdout}");
    assert!(stdout.contains("\"arch\""), "{stdout}");
}

/// The audit of a directory.
#[test]
fn the_audit_prints_the_audit() {
    let dir = temp_dir("cli-audit");
    write(&dir.join("main.rs"), "fn main() {}");
    let (stdout, _stderr, ok) = run(&["audit", dir.to_str().unwrap()]);
    assert!(ok, "the audit must succeed");
    assert!(
        json_valid(stdout.trim()),
        "the audit is not valid JSON: {stdout}"
    );
    assert!(stdout.contains("total_files"), "{stdout}");
}

/// The exec runs the command and prints what it printed.
#[test]
fn the_exec_runs_the_command() {
    let (stdout, _stderr, ok) = run(&["exec", "echo", "cli_ok"]);
    assert!(ok, "the exec must succeed");
    assert!(stdout.contains("cli_ok"), "{stdout}");
}

/// The exec without a command says how to use it and fails.
#[test]
fn the_exec_without_a_command_fails() {
    let (_stdout, stderr, ok) = run(&["exec"]);
    assert!(!ok, "the exec without a command must fail");
    assert!(stderr.contains("usage"), "{stderr}");
}

/// The PTY of the CLI runs the command.
#[test]
fn the_pty_runs_the_command() {
    let (stdout, _stderr, ok) = run(&["pty", "echo", "pty_cli_ok"]);
    assert!(ok, "the pty must succeed");
    assert!(stdout.contains("pty_cli_ok"), "{stdout}");
}

/// The self test prints the state of the package store.
#[test]
fn the_self_test_prints_the_state() {
    let (stdout, _stderr, ok) = run(&["self-test"]);
    assert!(ok, "the self test must succeed");
    assert!(!stdout.trim().is_empty(), "the self test printed nothing");
}

/// The MCP of the CLI answers a request that arrives by the pipe.
#[test]
fn the_mcp_answers_through_the_pipe() {
    let mut child = Command::new(BIN)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI must start");
    {
        let stdin = child.stdin.as_mut().expect("the pipe must be there");
        stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n")
            .expect("the request must be written");
    }
    let out = child.wait_with_output().expect("the CLI must end");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("sys_info"),
        "the answer of the MCP: {stdout}"
    );
    assert!(
        json_valid(stdout.trim()),
        "the answer is not valid JSON: {stdout}"
    );
}

/// A command that does not exist says how to use it and fails.
#[test]
fn a_command_that_does_not_exist_fails() {
    let (_stdout, stderr, ok) = run(&["a_command_that_does_not_exist"]);
    assert!(!ok, "the unknown command must fail");
    assert!(stderr.contains("agy-next"), "{stderr}");
}

/// The task store of the CLI (add, list, remove).
#[test]
fn the_task_store_of_the_cli() {
    let dir = temp_dir("cli-daemon");
    std::env::set_var("HOME", &dir);
    let (_out, stderr, ok) = run(&["daemon", "add", "task1", "daily", "echo one"]);
    assert!(ok, "the add must succeed: {stderr}");
    let (stdout, _stderr, ok) = run(&["daemon", "list"]);
    assert!(ok);
    assert!(stdout.contains("task1"), "{stdout}");
    let (stdout, _stderr, ok) = run(&["daemon", "remove", "task1"]);
    assert!(ok);
    assert!(stdout.contains("\"removed\":true"), "{stdout}");
}
