//! The test of the downloaded binary, in a sandbox.
//!
//! WHAT THE TEST PROVES
//! --------------------
//! That the binary that was just downloaded is not a broken build: it is
//! started with ITS OWN state directory and on a FREE port, and it has to
//! answer `/health` with 200 and with the SHA-256 of the file that was
//! downloaded.
//!
//! The binary in service is NOT involved: it keeps running with the file it
//! had.  That is the whole point: the new binary is proved BEFORE it
//! replaces the old one.
//!
//! WHY A SANDBOX
//! -------------
//! The daemon writes in its state directory (the tunnel URL, the channel,
//! the logs) and it opens the port of the cockpit.  Both are pointed to a
//! temporary directory inside `<state>/tmp`, so the test does not disturb
//! the phone and the temporals are removed at the end.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::health;
use crate::probe::Probe;

/// How often the `/health` of the sandbox is asked.
pub const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// The prefix that RUNS the binary (empty = the binary runs by itself).
///
/// MEASURED (2026-12-07): the release publishes an ARM64 binary and every
/// runner (and the sandbox) is x86_64: the binary cannot run by itself.  With
/// qemu-user it can:
///
///     MEGADAEMON_RESCATE_RUNNER="qemu-aarch64-static -L /usr/aarch64-linux-gnu"
///
/// On the phone (and on a real ARM64 runner) the variable is NOT set and the
/// binary runs directly.  It is read on every call, so a test can set it.
pub fn runner() -> Vec<String> {
    std::env::var("MEGADAEMON_RESCATE_RUNNER")
        .ok()
        .map(|v| {
            v.split_whitespace()
                .map(|parte| parte.to_string())
                .collect::<Vec<String>>()
        })
        .unwrap_or_default()
}

/// What the test needs to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmokeRequest {
    /// The binary that was downloaded (the one to test).
    pub binary: PathBuf,
    /// The SHA-256 that the binary has to publish.
    pub expected_sha256: String,
    /// The port of the sandbox (a free one).
    pub port: u16,
    /// How long the binary has to answer.
    pub timeout: Duration,
    /// The temporary directory of the test.
    pub sandbox: PathBuf,
}

/// How the test ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmokeReport {
    /// Whether the binary passed the test.
    pub ok: bool,
    /// Why it passed or why it failed.
    pub reason: String,
    /// The SHA-256 that the binary published.
    pub reported_sha256: Option<String>,
    /// The HTTP status that the binary answered.
    pub http_status: Option<u16>,
}

impl SmokeReport {
    /// A failed test.
    pub fn failed(reason: impl Into<String>) -> SmokeReport {
        SmokeReport {
            ok: false,
            reason: reason.into(),
            reported_sha256: None,
            http_status: None,
        }
    }
}

/// A free port of the loopback.
///
/// The port is free NOW: between this moment and the start of the binary
/// another process could take it (it is a race that does not happen in the
/// practice of the phone, and the test fails loudly if it does).
pub fn free_port() -> Option<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    listener.local_addr().ok().map(|addr| addr.port())
}

/// Stops the binary of the sandbox (it is killed, not asked to stop: the
/// test does not care about what it is doing with the state directory).
fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// The last lines of the log of the sandbox (for the reason of a failure).
fn log_tail(sandbox: &Path) -> String {
    let mut tail = String::new();
    for name in ["daemon.err", "daemon.out"] {
        let path = sandbox.join(name);
        if let Ok(text) = std::fs::read_to_string(&path) {
            let text = text.trim();
            if !text.is_empty() {
                tail.push_str(name);
                tail.push_str(": ");
                tail.push_str(
                    &text
                        .chars()
                        .rev()
                        .take(400)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect::<String>(),
                );
                tail.push('\n');
            }
        }
    }
    tail.trim().to_string()
}

/// Runs the test of the downloaded binary.
pub fn run(request: &SmokeRequest, probe: &dyn Probe) -> SmokeReport {
    let sandbox = &request.sandbox;
    let state = sandbox.join("state");
    let prefix = sandbox.join("prefix");
    for dir in [&state, &prefix] {
        if let Err(e) = std::fs::create_dir_all(dir) {
            return SmokeReport::failed(format!(
                "could not create the sandbox {}: {e}",
                dir.display()
            ));
        }
    }

    // The file that comes from the network has no permissions: without
    // this the test would fail with a "Permission denied" that says nothing
    // about the build.
    if let Err(e) = crate::install::make_executable(&request.binary) {
        return SmokeReport::failed(format!(
            "the downloaded binary could not be made executable ({e})"
        ));
    }

    let stdout = match std::fs::File::create(sandbox.join("daemon.out")) {
        Ok(file) => file,
        Err(e) => {
            return SmokeReport::failed(format!("could not create the log of the sandbox: {e}"));
        }
    };
    let stderr = match std::fs::File::create(sandbox.join("daemon.err")) {
        Ok(file) => file,
        Err(e) => {
            return SmokeReport::failed(format!("could not create the log of the sandbox: {e}"));
        }
    };

    // The daemon is started the same way the supervisor starts it: the
    // subcommand is `cockpit` and the port is the second argument.
    let prefijo = runner();
    let mut command = if prefijo.is_empty() {
        Command::new(&request.binary)
    } else {
        let mut c = Command::new(&prefijo[0]);
        for parte in &prefijo[1..] {
            c.arg(parte);
        }
        c.arg(&request.binary);
        c
    };
    command
        .arg("cockpit")
        .arg(request.port.to_string())
        .env("MEGADAEMON_STATE_DIR", &state)
        .env("MEGADAEMON_PREFIX", &prefix)
        .env("MEGADAEMON_BIN", &request.binary)
        .env("MEGADAEMON_COCKPIT_PORT", request.port.to_string())
        // The auto-updater of the daemon is disabled inside the sandbox: it
        // must not download or install anything while it is being tested.
        .env("MD_NO_AUTO_UPDATE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            return SmokeReport::failed(format!(
                "the downloaded binary could not be started ({e}): it cannot run on this machine"
            ));
        }
    };

    let health_url = format!("http://127.0.0.1:{}/health", request.port);
    let deadline = Instant::now() + request.timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let tail = log_tail(sandbox);
                stop(&mut child);
                return SmokeReport::failed(format!(
                    "the downloaded binary exited with {status} before answering /health{}",
                    if tail.is_empty() {
                        String::new()
                    } else {
                        format!(" ({tail})")
                    }
                ));
            }
            Ok(None) => {}
            Err(e) => {
                stop(&mut child);
                return SmokeReport::failed(format!("could not watch the downloaded binary: {e}"));
            }
        }

        match probe.get(&health_url, Duration::from_secs(2)) {
            Ok(reply) if reply.status == 200 => {
                let reported = match health::parse_health(&reply.body) {
                    Ok(info) => info.build_sha256,
                    Err(e) => {
                        stop(&mut child);
                        let tail = log_tail(sandbox);
                        return SmokeReport::failed(format!(
                            "/health did not answer a valid JSON ({e}){tail}",
                            tail = if tail.is_empty() {
                                String::new()
                            } else {
                                format!(" ({tail})")
                            }
                        ));
                    }
                };
                let Some(reported) = reported else {
                    stop(&mut child);
                    return SmokeReport::failed(
                        "/health does not publish the sha256 of the binary in service".to_string(),
                    );
                };
                if health::sha_matches(&request.expected_sha256, &reported) {
                    stop(&mut child);
                    return SmokeReport {
                        ok: true,
                        reason: format!(
                            "the downloaded binary answered /health with 200 and sha256 {}",
                            &reported.chars().take(16).collect::<String>()
                        ),
                        reported_sha256: Some(reported),
                        http_status: Some(200),
                    };
                }
                stop(&mut child);
                return SmokeReport {
                    ok: false,
                    reason: format!(
                        "/health answered 200 but the sha256 it publishes ({}) is not the one of the downloaded file",
                        &reported.chars().take(16).collect::<String>()
                    ),
                    reported_sha256: Some(reported),
                    http_status: Some(200),
                };
            }
            Ok(reply) => {
                // It answers something else (a redirect, an error): the
                // daemon is not ready yet, so the test waits.
                let _ = reply;
            }
            Err(_) => {
                // It does not answer yet: the daemon is still starting.
            }
        }

        if Instant::now() >= deadline {
            stop(&mut child);
            let tail = log_tail(sandbox);
            return SmokeReport {
                ok: false,
                reason: format!(
                    "the downloaded binary did not answer /health in {} s{}",
                    request.timeout.as_secs(),
                    if tail.is_empty() {
                        String::new()
                    } else {
                        format!(" ({tail})")
                    }
                ),
                reported_sha256: None,
                http_status: None,
            };
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}
