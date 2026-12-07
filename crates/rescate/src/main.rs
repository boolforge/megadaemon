//! md-rescate: the native rescue of MegaDaemon.
//!
//! WHAT IT DOES, IN THIS ORDER
//! ---------------------------
//!   1. DIAGNOSE  — reads the phone.  Nothing is written (the journal line
//!                   of the step is the only thing that is appended).
//!   2. DOWNLOAD  — the latest release, the binary and its .sha256.
//!   3. VERIFY    — the SHA-256 has to match.  If it does not, NOTHING is
//!                   installed and the exit code is not zero.
//!   4. TEST      — the DOWNLOADED binary is started in a sandbox and has to
//!                   answer /health with 200 and with its own SHA-256.  If
//!                   it does not, the binary in service is left alone (the
//!                   rollback) and the exit code is not zero.
//!   5. INSTALL   — only when 3 and 4 passed: the binary in service is kept
//!                   in .prev and the new one is installed with a rename.
//!   6. RESTART   — only with --restart.
//!   7. JOURNAL   — one JSON line per operation in <state>/rescate.log.

use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use megadaemon_rescate::config::{self, Cli, Config};
use megadaemon_rescate::decision::{self, Decision, Smoke, Verification};
use megadaemon_rescate::journal::{self, JournalEntry};
use megadaemon_rescate::probe::{HttpProbe, Probe};
use megadaemon_rescate::steps::{Step, StepLog, StepStatus};
use megadaemon_rescate::{checksum, diag, health, install, net, release, smoke};

/// Everything went well.
const EXIT_OK: i32 = 0;
/// The rescue worked but something is not perfect.
const EXIT_WARN: i32 = 1;
/// The rescue failed: nothing was installed or it was rolled back.
const EXIT_FAIL: i32 = 2;
/// The command line could not be read.
const EXIT_USAGE: i32 = 3;

const USAGE: &str = "\
md-rescate 1.0.0 — the native rescue of MegaDaemon

  md-rescate [options]

  --state-dir <dir>     state directory (default /data/adb/megadaemon/state)
  --install-dir <dir>   installation directory (default /data/adb/megadaemon)
  --repo <owner/name>   repository of the releases (default boolforge/megadaemon)
  --port <port>         port of the daemon for the diagnostics (default 9090)
  --timeout <seconds>   budget of each step (default 60)
  --check               diagnostics only: nothing is downloaded, nothing is touched
  --rollback            go back to megadaemon-core.prev and stop
  --restart             restart the daemon after the installation
  --json                print the verdict as JSON
  --help                this text

  exit codes: 0 ok · 1 ok with warnings · 2 the rescue failed · 3 wrong usage
";

fn main() {
    std::process::exit(run());
}

/// Everything the run needs to remember.
struct Ctx {
    config: Config,
    steps: StepLog,
    json: bool,
    decision: Option<Decision>,
    release_tag: Option<String>,
    sha_expected: Option<String>,
    sha_downloaded: Option<String>,
    sha_installed: Option<String>,
    sha_in_service: Option<String>,
    exit_code: i32,
}

impl Ctx {
    /// A context for the configuration.
    fn new(config: Config) -> Ctx {
        let json = config.json;
        Ctx {
            config,
            steps: StepLog::new(),
            json,
            decision: None,
            release_tag: None,
            sha_expected: None,
            sha_downloaded: None,
            sha_installed: None,
            sha_in_service: None,
            exit_code: EXIT_OK,
        }
    }

    /// Prints a line of the run (one line per step, as the shell did).
    fn line(&self, step: &str, text: &str) {
        if !self.json {
            println!("[{step}] {text}");
            let _ = std::io::stdout().flush();
        }
    }

    /// Writes the result of a step: in the log of the steps and in the
    /// journal of the phone (one JSON line per operation).
    ///
    /// The INSTALL also goes to the ledger of the versions
    /// (state/versions.ndjson): when, what and by what.
    fn record(&mut self, step: Step, status: StepStatus, detail: &str) {
        self.steps.record(step, status, detail);
        let entry = JournalEntry {
            ts: journal::now_epoch(),
            step: step.as_str().to_string(),
            ok: status.is_ok(),
            detail: detail.to_string(),
        };
        // A journal that cannot be written must not stop the rescue: the
        // rescue matters more than its history.
        let _ = journal::append(&self.config.journal_path(), &entry);
    }

    /// How the run was called.
    fn mode(&self) -> &'static str {
        if self.config.check {
            "check"
        } else if self.config.rollback {
            "rollback"
        } else {
            "rescue"
        }
    }

    /// The verdict, as JSON.
    fn verdict_json(&self) -> String {
        let steps: Vec<serde_json::Value> = self
            .steps
            .entries()
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "step": entry.step.as_str(),
                    "status": entry.status.as_str(),
                    "detail": entry.detail,
                })
            })
            .collect();
        let warnings = self
            .steps
            .entries()
            .iter()
            .filter(|entry| entry.status == StepStatus::Warning)
            .count();
        serde_json::json!({
            "ok": self.exit_code == EXIT_OK || self.exit_code == EXIT_WARN,
            "exit_code": self.exit_code,
            "warnings": warnings,
            "mode": self.mode(),
            "decision": self.decision.map(|d| d.as_str()),
            "repo": self.config.repo,
            "release": self.release_tag,
            "paths": {
                "state_dir": self.config.state_dir.display().to_string(),
                "install_dir": self.config.install_dir.display().to_string(),
                "binary": self.config.binary_path().display().to_string(),
                "previous": self.config.prev_path().display().to_string(),
                "journal": self.config.journal_path().display().to_string(),
            },
            "sha256": {
                "expected": self.sha_expected,
                "downloaded": self.sha_downloaded,
                "installed": self.sha_installed,
                "in_service": self.sha_in_service,
            },
            "steps": steps,
        })
        .to_string()
    }

    /// Closes the run: the final line and, with --json, the verdict.
    fn finish(&mut self, code: i32, decision: Option<Decision>) {
        self.exit_code = code;
        self.decision = decision;
        self.sha_in_service = install::binary_sha256(&self.config.install_dir);
        if self.json {
            println!("{}", self.verdict_json());
            let _ = std::io::stdout().flush();
        } else {
            let verdict = match decision {
                Some(Decision::Install) => "the rescue finished: the new binary is installed",
                Some(Decision::Rollback) => {
                    "the rescue finished with a rollback: the binary in service was not touched"
                }
                Some(Decision::Abort) => "the rescue was aborted: nothing was installed",
                None => "the rescue finished",
            };
            println!(
                "[done] {verdict} (journal: {})",
                self.config.journal_path().display()
            );
            let _ = std::io::stdout().flush();
        }
    }
}

/// The token of GitHub: the environment first, then the vault of the phone.
///
/// The token is never printed and never written to the journal.
fn read_token(config: &Config) -> Option<String> {
    if let Ok(value) = std::env::var("GITHUB_TOKEN") {
        let value = value.trim().to_string();
        if !value.is_empty() {
            return Some(value);
        }
    }
    net::read_token_file(&config.token_path())
}

/// The first bytes of a hash (the way the rest of the repo shows them).
fn short(sha: &str) -> String {
    sha.chars().take(16).collect()
}

/// The run.
fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match Cli::parse(&args) {
        Ok(cli) => cli,
        Err(e) => {
            eprintln!("md-rescate: {e}");
            eprint!("{USAGE}");
            return EXIT_USAGE;
        }
    };
    if cli.help {
        print!("{USAGE}");
        return EXIT_OK;
    }
    let config = Config::resolve(&cli, &|key| std::env::var(key).ok());
    let mut ctx = Ctx::new(config);
    let probe = HttpProbe::new();

    // ---- 1. DIAGNOSE ------------------------------------------------------
    let diagnostics = diag::diagnose(&ctx.config, &probe);
    for entry in diagnostics.entries() {
        ctx.line("diagnose", &format!("{}: {}", entry.name, entry.detail));
    }
    let diag_status = if !diagnostics.ok() {
        StepStatus::Failed
    } else if diagnostics.warnings() > 0 {
        StepStatus::Warning
    } else {
        StepStatus::Ok
    };
    ctx.record(Step::Diagnose, diag_status, &diagnostics.summary());
    if !diagnostics.ok() {
        ctx.line(
            "diagnose",
            "the installation directory cannot be written: nothing is touched",
        );
        ctx.finish(EXIT_FAIL, Some(Decision::Abort));
        return EXIT_FAIL;
    }
    // The SHA-256 of the binary in service BEFORE the rescue: the rollback
    // checks that this binary was not touched.
    let service_before = install::binary_sha256(&ctx.config.install_dir);

    // ---- --check ----------------------------------------------------------
    if ctx.config.check {
        ctx.line(
            "check",
            "diagnostics only: nothing was downloaded and nothing was installed",
        );
        let code = if ctx.steps.worst() == StepStatus::Warning {
            EXIT_WARN
        } else {
            EXIT_OK
        };
        ctx.finish(code, None);
        return code;
    }

    // ---- --rollback --------------------------------------------------------
    if ctx.config.rollback {
        return run_rollback(&mut ctx);
    }

    // ---- 2. DOWNLOAD ------------------------------------------------------
    let timeout = Duration::from_secs(ctx.config.timeout_s);
    // The binary is 43 MB: it needs more budget than a JSON answer.
    let big_timeout = Duration::from_secs((ctx.config.timeout_s * 4).max(240));
    let token = read_token(&ctx.config);
    ctx.line(
        "download",
        &format!(
            "credentials: {}",
            if token.is_some() {
                "the token of the phone (the API of GitHub)"
            } else {
                "none (the release is public)"
            }
        ),
    );

    let release_json = match net::get_latest_release(
        &ctx.config.repo,
        token.as_deref(),
        timeout,
        net::DEFAULT_RETRIES,
    ) {
        Ok(text) => text,
        Err(e) => {
            ctx.line("download", &format!("FAILED: {e}"));
            ctx.record(Step::Download, StepStatus::Failed, &e);
            ctx.finish(EXIT_FAIL, Some(Decision::Abort));
            return EXIT_FAIL;
        }
    };
    let release = match release::parse_release(&release_json) {
        Ok(release) => release,
        Err(e) => {
            ctx.line("download", &format!("FAILED: {e}"));
            ctx.record(Step::Download, StepStatus::Failed, &e);
            ctx.finish(EXIT_FAIL, Some(Decision::Abort));
            return EXIT_FAIL;
        }
    };
    let chosen = match release::choose_assets(&release, &ctx.config.asset) {
        Ok(chosen) => chosen,
        Err(e) => {
            ctx.line("download", &format!("FAILED: {e}"));
            ctx.record(Step::Download, StepStatus::Failed, &e);
            ctx.finish(EXIT_FAIL, Some(Decision::Abort));
            return EXIT_FAIL;
        }
    };
    ctx.release_tag = Some(release.tag.clone());
    ctx.line(
        "download",
        &format!(
            "release {}: {} ({} bytes)",
            release.tag, chosen.binary.name, chosen.binary.size
        ),
    );

    let tmp = ctx.config.tmp_dir();
    if let Err(e) = std::fs::create_dir_all(&tmp) {
        let detail = format!("could not create {}: {e}", tmp.display());
        ctx.line("download", &format!("FAILED: {detail}"));
        ctx.record(Step::Download, StepStatus::Failed, &detail);
        ctx.finish(EXIT_FAIL, Some(Decision::Abort));
        return EXIT_FAIL;
    }
    let downloaded = tmp.join("megadaemon-core.download");
    let checksum_path = tmp.join("megadaemon-core.sha256");
    let bytes = match net::download_asset(
        &ctx.config.repo,
        &chosen.binary,
        &downloaded,
        token.as_deref(),
        big_timeout,
        net::DEFAULT_RETRIES,
    ) {
        Ok(bytes) => bytes,
        Err(e) => {
            ctx.line("download", &format!("FAILED: {e}"));
            ctx.record(Step::Download, StepStatus::Failed, &e);
            ctx.finish(EXIT_FAIL, Some(Decision::Abort));
            return EXIT_FAIL;
        }
    };
    ctx.line(
        "download",
        &format!(
            "{} -> {} ({} bytes)",
            chosen.binary.name,
            downloaded.display(),
            bytes
        ),
    );
    if let Err(e) = net::download_asset(
        &ctx.config.repo,
        &chosen.checksum,
        &checksum_path,
        token.as_deref(),
        timeout,
        net::DEFAULT_RETRIES,
    ) {
        ctx.line("download", &format!("FAILED: {e}"));
        ctx.record(Step::Download, StepStatus::Failed, &e);
        ctx.finish(EXIT_FAIL, Some(Decision::Abort));
        return EXIT_FAIL;
    }
    ctx.line(
        "download",
        &format!("{} -> {}", chosen.checksum.name, checksum_path.display()),
    );
    // The file that comes from the network has no permissions: it has to be
    // executable to be tested (and to be installed).
    if let Err(e) = install::make_executable(&downloaded) {
        ctx.line("download", &format!("FAILED: {e}"));
        ctx.record(Step::Download, StepStatus::Failed, &e);
        ctx.finish(EXIT_FAIL, Some(Decision::Abort));
        return EXIT_FAIL;
    }
    ctx.record(
        Step::Download,
        StepStatus::Ok,
        &format!(
            "release {}: {} ({} bytes) and its sha256",
            release.tag, chosen.binary.name, bytes
        ),
    );

    // ---- 3. VERIFY --------------------------------------------------------
    let published_text = match std::fs::read_to_string(&checksum_path) {
        Ok(text) => text,
        Err(e) => {
            let detail = format!("could not read {}: {e}", checksum_path.display());
            ctx.line("verify", &format!("FAILED: {detail}"));
            ctx.record(Step::Verify, StepStatus::Failed, &detail);
            ctx.finish(EXIT_FAIL, Some(Decision::Abort));
            return EXIT_FAIL;
        }
    };
    let published = match checksum::parse_checksum(&published_text) {
        Ok(published) => published,
        Err(e) => {
            ctx.line("verify", &format!("FAILED: {e}"));
            ctx.record(Step::Verify, StepStatus::Failed, &e);
            ctx.finish(EXIT_FAIL, Some(Decision::Abort));
            return EXIT_FAIL;
        }
    };
    let verification = match checksum::verify_file(&downloaded, &published.sha256) {
        Ok(verification) => verification,
        Err(e) => {
            ctx.line("verify", &format!("FAILED: {e}"));
            ctx.record(Step::Verify, StepStatus::Failed, &e);
            ctx.finish(EXIT_FAIL, Some(Decision::Abort));
            return EXIT_FAIL;
        }
    };
    ctx.sha_expected = Some(verification.expected.clone());
    ctx.sha_downloaded = Some(verification.actual.clone());
    if !verification.ok {
        // The download is not trustworthy: NOTHING is installed.
        ctx.line("verify", &format!("FAILED: {}", verification.summary()));
        ctx.record(Step::Verify, StepStatus::Failed, &verification.summary());
        ctx.finish(EXIT_FAIL, Some(Decision::Abort));
        return EXIT_FAIL;
    }
    ctx.line(
        "verify",
        &format!(
            "sha256 {} matches the published one",
            short(&verification.actual)
        ),
    );
    ctx.record(Step::Verify, StepStatus::Ok, &verification.summary());

    // ---- 4. TEST ----------------------------------------------------------
    let port = smoke::free_port().unwrap_or(ctx.config.port);
    let sandbox = tmp.join(format!(
        "smoke-{}-{}",
        std::process::id(),
        journal::now_epoch()
    ));
    let request = smoke::SmokeRequest {
        binary: downloaded.clone(),
        expected_sha256: verification.actual.clone(),
        port,
        timeout,
        sandbox: sandbox.clone(),
    };
    ctx.line(
        "test",
        &format!(
            "the downloaded binary is started in a sandbox (port {port}, state {})",
            request.sandbox.display()
        ),
    );
    let report = smoke::run(&request, &probe);
    let smoke_outcome = if report.ok {
        Smoke::Ok {
            sha256: report.reported_sha256.clone().unwrap_or_default(),
        }
    } else {
        Smoke::Failed {
            reason: report.reason.clone(),
        }
    };
    let verdict = decision::decide(
        &Verification::Ok {
            sha256: verification.actual.clone(),
        },
        &smoke_outcome,
    );
    if report.ok {
        ctx.line("test", &report.reason);
        ctx.record(Step::Test, StepStatus::Ok, &report.reason);
    } else {
        ctx.line("test", &format!("FAILED: {}", report.reason));
        ctx.record(Step::Test, StepStatus::Failed, &report.reason);
    }

    if verdict == Decision::Rollback {
        // The binary in service was NOT touched (the test happens before the
        // installation): this check proves it.
        let (status, detail) = ensure_service_untouched(&ctx, service_before.as_deref());
        ctx.line("rollback", &detail);
        ctx.record(Step::Rollback, status, &detail);
        cleanup(&ctx, &downloaded, &checksum_path, &sandbox);
        ctx.finish(EXIT_FAIL, Some(Decision::Rollback));
        return EXIT_FAIL;
    }

    // ---- 5. INSTALL -------------------------------------------------------
    match install::install_atomically(&ctx.config.install_dir, &downloaded, &verification.actual) {
        Ok(report) => {
            ctx.line("install", &report.detail);
            ctx.record(Step::Install, StepStatus::Ok, &report.detail);
            ctx.sha_installed = Some(report.sha256.clone());
        }
        Err(e) => {
            ctx.line("install", &format!("FAILED: {e}"));
            ctx.record(Step::Install, StepStatus::Failed, &e);
            cleanup(&ctx, &downloaded, &checksum_path, &sandbox);
            ctx.finish(EXIT_FAIL, Some(Decision::Rollback));
            return EXIT_FAIL;
        }
    }

    // ---- 6. RESTART -------------------------------------------------------
    if ctx.config.restart {
        let (status, detail) = restart_daemon(&ctx, &probe, &verification.actual, timeout);
        ctx.line("restart", &detail);
        ctx.record(Step::Restart, status, &detail);
    } else {
        let detail = "the daemon is not restarted without --restart";
        ctx.line("restart", detail);
        ctx.record(Step::Restart, StepStatus::Skipped, detail);
    }

    // ---- 7. CLEAN UP ------------------------------------------------------
    cleanup(&ctx, &downloaded, &checksum_path, &sandbox);

    let warnings = ctx
        .steps
        .entries()
        .iter()
        .any(|entry| entry.status == StepStatus::Warning);
    let code = if warnings { EXIT_WARN } else { EXIT_OK };
    ctx.finish(code, Some(Decision::Install));
    code
}

/// The `--rollback` mode: the binary in service goes back to the `.prev`.
fn run_rollback(ctx: &mut Ctx) -> i32 {
    match install::rollback_to_prev(&ctx.config.install_dir) {
        Ok(report) => {
            ctx.line("rollback", &report.detail);
            ctx.record(Step::Rollback, StepStatus::Ok, &report.detail);
            ctx.finish(EXIT_OK, Some(Decision::Rollback));
            EXIT_OK
        }
        Err(e) => {
            ctx.line("rollback", &format!("FAILED: {e}"));
            ctx.record(Step::Rollback, StepStatus::Failed, &e);
            ctx.finish(EXIT_FAIL, Some(Decision::Rollback));
            EXIT_FAIL
        }
    }
}

/// Makes sure that the binary in service is the one that was there.
///
/// The test happens BEFORE the installation, so it must be untouched.  If it
/// is not (something else wrote it), the `.prev` is put back in service.
fn ensure_service_untouched(ctx: &Ctx, before: Option<&str>) -> (StepStatus, String) {
    let now = install::binary_sha256(&ctx.config.install_dir);
    if now.as_deref() == before {
        return (
            StepStatus::Ok,
            "the binary in service was not touched (the test is done before the installation)"
                .to_string(),
        );
    }
    match install::rollback_to_prev(&ctx.config.install_dir) {
        Ok(report) => (
            StepStatus::Ok,
            format!(
                "the binary in service had changed and it was restored from the .prev ({})",
                report.detail
            ),
        ),
        Err(e) => (
            StepStatus::Failed,
            format!("the binary in service changed and there is no way back: {e}"),
        ),
    }
}

/// Restarts the daemon and waits for it to come back with the new binary.
///
/// The daemon is started by the supervisor of Magisk, so the restart is a
/// signal: the supervisor starts it again with the file that is now in
/// service.
fn restart_daemon(
    ctx: &Ctx,
    probe: &dyn Probe,
    expected_sha256: &str,
    timeout: Duration,
) -> (StepStatus, String) {
    let pids = daemon_pids();
    if pids.is_empty() {
        return (
            StepStatus::Warning,
            "there is no daemon process to restart (the supervisor will start it)".to_string(),
        );
    }
    for pid in &pids {
        let _ = std::process::Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .status();
    }
    let deadline = Instant::now() + timeout;
    let mut last = String::from("the daemon did not answer");
    loop {
        std::thread::sleep(Duration::from_millis(500));
        if let Ok(reply) = probe.get(&ctx.config.health_url(), Duration::from_secs(2)) {
            if reply.status == 200 {
                if let Ok(info) = health::parse_health(&reply.body) {
                    if let Some(sha) = info.build_sha256 {
                        if health::sha_matches(expected_sha256, &sha) {
                            return (
                                StepStatus::Ok,
                                format!(
                                    "the daemon was restarted and it publishes the new sha256 {}",
                                    short(&sha)
                                ),
                            );
                        }
                        last = format!(
                            "the daemon publishes the sha256 {} (not the one just installed)",
                            short(&sha)
                        );
                    }
                }
            } else {
                last = format!("the daemon answered {}", reply.status);
            }
        }
        if Instant::now() >= deadline {
            return (
                StepStatus::Failed,
                format!(
                    "the daemon did not come back with the new binary in {} s ({last})",
                    timeout.as_secs()
                ),
            );
        }
    }
}

/// The PIDs of the processes of the daemon (read from `proc`).
fn daemon_pids() -> Vec<u32> {
    let mine = std::process::id();
    let mut pids = Vec::new();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return pids;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Ok(pid) = name.parse::<u32>() else {
            continue;
        };
        if pid == mine {
            continue;
        }
        let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let text = String::from_utf8_lossy(&cmdline).replace('\0', " ");
        if text.contains(config::BINARY_NAME) {
            pids.push(pid);
        }
    }
    pids
}

/// Removes the temporals of this run (they live in `<state>/tmp`).
fn cleanup(ctx: &Ctx, downloaded: &PathBuf, checksum_path: &PathBuf, sandbox: &PathBuf) {
    for path in [downloaded, checksum_path] {
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_dir_all(sandbox);
    let _ = ctx;
}
