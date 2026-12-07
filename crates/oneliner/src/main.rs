//! The one-liner in Rust: it revives a phone whose daemon is dead.
//!
//! WHY THIS EXISTS (measured 2026-12-07 on the boss's phone): the shell
//! one-liner is 2,657 lines and the phone ended with the daemon dead, the
//! tunnel answering 502 (the origin refused) and no way in but the LAN.
//! The pieces that make this robust are already in `megadaemon-rescate`:
//! the release is resolved through the API, every download has retries and
//! a `.part`, the checksum is verified BEFORE any write, the install is
//! atomic and keeps the previous binary, and every step goes to the journal.
//!
//! WHAT THIS ADDS: the START.  After installing, it launches the supervisor
//! (or the daemon itself when the stack scripts are not there) and waits for
//! `/health` with a bounded deadline, and it says exactly what happened.
//!
//! EXIT CODES: 0 = installed and the daemon answers; 1 = installed but the
//! daemon does not answer (the previous binary is in `.prev`); 2 = failure.

use megadaemon_rescate::{checksum, install, journal, net, release};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Where the daemon lives on the phone.
const DEFAULT_INSTALL: &str = "/data/adb/megadaemon";
/// Where the state lives on the phone.
const DEFAULT_STATE: &str = "/data/adb/megadaemon/state";
/// The repository that publishes the releases (PUBLIC: no credential needed).
const DEFAULT_REPO: &str = "boolforge/megadaemon";
/// The port of the cockpit.
const DEFAULT_PORT: u16 = 9090;
/// The supervisor of the stack (it starts the daemon and keeps it alive).
const SUPERVISOR: &str = "/data/adb/service.d/99-megadaemon.sh";
/// How long the daemon has to answer /health after the start.
const START_DEADLINE_S: u64 = 120;

/// The asset of this platform.
fn asset_name() -> &'static str {
    if cfg!(target_os = "android") {
        "megadaemon-core-android-arm64"
    } else if cfg!(target_arch = "aarch64") {
        "megadaemon-core-linux-arm64"
    } else {
        "megadaemon-core-linux-x86_64"
    }
}

/// One line on the terminal (and nothing else: the phone has a small screen).
fn say(step: &str, text: &str) {
    println!("[{step}] {text}");
    let _ = std::io::stdout().flush();
}

/// One line in the journal (one JSON line per operation).
fn record(state: &Path, step: &str, ok: bool, detail: &str) {
    let entry = journal::JournalEntry {
        ts: journal::now_epoch(),
        step: step.to_string(),
        ok,
        detail: detail.to_string(),
    };
    // A journal that cannot be written must not stop the rescue.
    let _ = journal::append(&state.join("oneliner.log"), &entry);
}

/// The body of /health, or the reason why it does not answer.
fn health(port: u16, timeout: Duration) -> Result<String, String> {
    net::get_text(
        &format!("http://127.0.0.1:{port}/health"),
        None,
        "*/*",
        timeout,
        0,
    )
}

/// The PIDs whose complete argv contains `needle` (read from /proc).
///
/// It is used to take down a supervisor or a daemon that is STUCK: the
/// measured failure of 2026-12-07 was a supervisor alive and blocked in the
/// auto-update of a binary that listened and never answered, so nothing
/// relaunched the daemon and the phone stayed without a door.
fn pids_de(needle: &str) -> Vec<i32> {
    let mut out = Vec::new();
    let Ok(entradas) = std::fs::read_dir("/proc") else {
        return out;
    };
    for e in entradas.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else {
            continue;
        };
        let Ok(cmd) = std::fs::read(e.path().join("cmdline")) else {
            continue;
        };
        let texto = String::from_utf8_lossy(&cmd).replace('\0', " ");
        if texto.contains(needle) {
            out.push(pid);
        }
    }
    out
}

/// Kills by PID (never by name: `pkill -f` is forbidden on this phone).
fn matar(pids: &[i32]) -> usize {
    let mut n = 0;
    for pid in pids {
        // SIGKILL: a stuck process does not answer SIGTERM.
        if std::process::Command::new("/system/bin/kill")
            .arg("-9")
            .arg(pid.to_string())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            n += 1;
        }
    }
    n
}

/// The options of the run.
struct Opts {
    install_dir: PathBuf,
    state_dir: PathBuf,
    repo: String,
    port: u16,
    start: bool,
}

fn parse_args() -> Opts {
    let mut o = Opts {
        install_dir: PathBuf::from(DEFAULT_INSTALL),
        state_dir: PathBuf::from(DEFAULT_STATE),
        repo: DEFAULT_REPO.to_string(),
        port: DEFAULT_PORT,
        start: true,
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut value = |i: &mut usize| -> Option<String> {
            *i += 1;
            args.get(*i).cloned()
        };
        match a {
            "--install-dir" => o.install_dir = PathBuf::from(value(&mut i).unwrap_or_default()),
            "--state-dir" => o.state_dir = PathBuf::from(value(&mut i).unwrap_or_default()),
            "--repo" => o.repo = value(&mut i).unwrap_or_default(),
            "--port" => o.port = value(&mut i).and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_PORT),
            "--no-start" => o.start = false,
            "-h" | "--help" => {
                println!("md-oneliner [--install-dir D] [--state-dir S] [--repo R] [--port P] [--no-start]");
                std::process::exit(0);
            }
            other => {
                say("error", &format!("unknown option: {other}"));
                std::process::exit(2);
            }
        }
        i += 1;
    }
    o
}

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    let o = parse_args();
    let _ = std::fs::create_dir_all(&o.state_dir);
    let timeout = Duration::from_secs(60);

    // 1) The diagnosis: what is alive right now.
    let before = health(o.port, Duration::from_secs(5));
    match &before {
        Ok(body) => say(
            "diagnose",
            &format!("the daemon answers /health on port {} ({} bytes)", o.port, body.len()),
        ),
        Err(e) => say("diagnose", &format!("the daemon does NOT answer /health: {e}")),
    }
    record(&o.state_dir, "diagnose", before.is_ok(), "the state of the daemon before the run");

    // 2) The release: the assets of this platform and the published checksum.
    let token = std::env::var("GITHUB_TOKEN").ok();
    let token = token.as_deref();
    say("download", "resolving the latest release");
    let json = match net::get_latest_release(&o.repo, token, timeout, 3) {
        Ok(j) => j,
        Err(e) => {
            say("download", &format!("FAILED: {e}"));
            record(&o.state_dir, "download", false, &e);
            return 2;
        }
    };
    let rel = match release::parse_release(&json) {
        Ok(r) => r,
        Err(e) => {
            say("download", &format!("FAILED: the release does not parse: {e}"));
            record(&o.state_dir, "download", false, &e);
            return 2;
        }
    };
    let chosen = match release::choose_assets(&rel, asset_name()) {
        Ok(c) => c,
        Err(e) => {
            say("download", &format!("FAILED: {e}"));
            record(&o.state_dir, "download", false, &e);
            return 2;
        }
    };
    say(
        "download",
        &format!("release {}: {}", rel.tag, chosen.binary.name),
    );

    // 3) The download: the binary and its checksum, to the state directory.
    let tmp = o.state_dir.join("tmp");
    if let Err(e) = std::fs::create_dir_all(&tmp) {
        say("download", &format!("FAILED: cannot create {}: {e}", tmp.display()));
        return 2;
    }
    let bin_dest = tmp.join("megadaemon-core.download");
    let bytes = match net::download_asset(&o.repo, &chosen.binary, &bin_dest, token, timeout, 3) {
        Ok(b) => b,
        Err(e) => {
            say("download", &format!("FAILED: {e}"));
            record(&o.state_dir, "download", false, &e);
            return 2;
        }
    };
    let sha_text = match net::get_text(&chosen.checksum.url, None, "*/*", timeout, 3) {
        Ok(t) => t,
        Err(e) => {
            say("download", &format!("FAILED: the checksum: {e}"));
            record(&o.state_dir, "download", false, &e);
            return 2;
        }
    };
    let expected = match checksum::parse_checksum(&sha_text) {
        Ok(c) => c.sha256,
        Err(e) => {
            say("download", &format!("FAILED: the checksum does not parse: {e}"));
            record(&o.state_dir, "download", false, &e);
            return 2;
        }
    };
    say("download", &format!("{bytes} bytes, expected sha256 {}", &expected[..16.min(expected.len())]));
    record(&o.state_dir, "download", true, &format!("{bytes} bytes, sha256 {expected}"));

    // 4) The install: verified BEFORE any write, atomic, with the .prev.
    match install::install_atomically(&o.install_dir, &bin_dest, &expected) {
        Ok(rep) => {
            say(
                "install",
                &format!("installed sha256 {} (the previous one is in .prev)", rep.sha256),
            );
            record(&o.state_dir, "install", true, &rep.sha256);
        }
        Err(e) => {
            say("install", &format!("FAILED: {e}"));
            record(&o.state_dir, "install", false, &e);
            return 2;
        }
    }
    let _ = std::fs::remove_file(&bin_dest);

    if !o.start {
        say("done", "installed without starting (--no-start)");
        return 0;
    }

    // 5) The start: the supervisor if it is there, the daemon otherwise.
    let binary = o.install_dir.join("megadaemon-core");
    let supervisor = Path::new(SUPERVISOR);
    let lanzar = |motivo: &str| {
        if supervisor.is_file() {
            say("start", &format!("{motivo}: starting the supervisor of the stack (99-megadaemon.sh)"));
            let _ = std::process::Command::new("/system/bin/sh")
                .arg(SUPERVISOR)
                .env("MEGADAEMON_PREFIX", &o.install_dir)
                .spawn();
        } else {
            say("start", &format!("{motivo}: no supervisor, starting the daemon directly"));
            let _ = std::process::Command::new(&binary).arg("supervisor").spawn();
        }
    };
    lanzar("first attempt");
    record(&o.state_dir, "start", true, "the start was launched");

    // 6) The verdict: the daemon has a bounded deadline to answer /health.
    let mut last = String::new();
    for intento in 1..=2 {
        let deadline = Instant::now() + Duration::from_secs(START_DEADLINE_S);
        while Instant::now() < deadline {
            match health(o.port, Duration::from_secs(5)) {
                Ok(body) => {
                    say("verify", "the daemon answers /health");
                    record(&o.state_dir, "verify", true, &body);
                    say("done", "the phone is back: installed, started and answering");
                    return 0;
                }
                Err(e) => {
                    last = e;
                    std::thread::sleep(Duration::from_secs(3));
                }
            }
        }
        if intento == 1 {
            // The measured failure: a supervisor ALIVE and STUCK (it was
            // blocked in the auto-update of a binary that listened and never
            // answered) keeps the daemon down forever.  A reboot would fix it;
            // this does the same without the reboot: take the stuck processes
            // down BY PID and start the stack again.
            say(
                "restart",
                &format!("the daemon does not answer after {START_DEADLINE_S} s: taking the stuck stack down"),
            );
            let sup = pids_de("99-megadaemon.sh");
            let dae = pids_de("megadaemon-core");
            let n = matar(&sup) + matar(&dae);
            say("restart", &format!("{n} process(es) taken down by PID (supervisor: {}, daemon: {})", sup.len(), dae.len()));
            record(&o.state_dir, "restart", true, &format!("{n} processes taken down"));
            std::thread::sleep(Duration::from_secs(3));
            lanzar("second attempt");
        }
    }
    say("verify", &format!("the daemon does NOT answer after two attempts: {last}"));
    record(&o.state_dir, "verify", false, &last);
    say(
        "done",
        "installed but the daemon does not answer: the previous binary is in megadaemon-core.prev",
    );
    1
}
