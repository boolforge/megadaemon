//! megadaemon-tunnel-watchdog - the NATIVE WATCHDOG of the public tunnel.
//!
//! WHY IT EXISTS
//! -------------
//! MEASURED (2026-12-05, the phone of the boss): the tunnel of the phone was
//! dead for hours and NOBODY noticed.  The cloudflared process was still
//! alive, but its hostname was burnt: the channel kept publishing a URL that
//! did not answer, and the whole fleet went blind.  The shell watchdog
//! (deploy/tunnel-watchdog.sh, 528 lines) was the only thing that could have
//! seen it, and it was the thing that was not running.
//!
//! WHAT IT DOES
//! -------------
//! One round of the watchdog:
//!
//! 1. It probes the health path of the tunnel with a plain HTTP GET.
//! 2. It classifies the answer into THREE states:
//! * Alive - the tunnel answered (HTTP 2xx/3xx).  Also 401/403: the
//! daemon answered, so the problem is the credential, not the tunnel
//! (killing the tunnel would only regenerate the URL and the key).
//! * Dead - the tunnel is conclusively broken: HTTP 502/503/504/530 or the
//! connection was refused.
//! * Inconclusive - we could not tell (timeout, network down, DNS
//! failure, TLS failure).  NOTHING is touched.  This is the golden rule
//! of the repo: an inconclusive check never changes anything.
//! 3. It counts the CONSECUTIVE failures.  After N of them (3 by default)
//! the tunnel is relaunched.
//! 4. When the tunnel is relaunched and a cloudflared is still alive, that
//! process is stopped BY PID (SIGTERM first, SIGKILL after the grace
//! period) and a new one is started.  NEVER pkill -f: that kills the
//! watchdog's own shell.
//!
//! The state is read with the SAME paths the daemon uses (tunnel.url and
//! tunnel.log inside the state directory), so both agree on what the current
//! public URL is.
//!
//! EVERY DECISION IS JOURNALED
//! ----------------------------
//! One JSON line per decision in <state-dir>/watchdog-tunel.log, so the phone
//! can be audited without a human reading a free-text log.
//!
//! EXIT CODES
//! ----------
//! * 0 - the tunnel responded; nothing to do.
//! * 1 - the tunnel is dead (it was relaunched, or it is still counting
//! failures toward the threshold).
//! * 2 - the check was inconclusive: NOTHING was touched.

use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// The frontier of the `unsafe` of this crate (the signals and the session of
// the tunnel).  All of it lives there and nowhere else.
mod sys;

// ---------------------------------------------------------------------
// THE CONSTANTS OF THE REPO
// ---------------------------------------------------------------------

/// The state directory of the daemon on the phone (persistent).
pub const DEFAULT_STATE_DIR: &str = "/data/adb/megadaemon/state";
/// The cloudflared binary that the daemon installs in its own prefix.
pub const DEFAULT_CLOUDFLARED_BIN: &str = "/data/adb/megadaemon/cloudflared";

/// The file where mb-bridge publishes the URL of ITS connector.
///
/// ONE OWNER PER FUNCTION (measured 2026-12-18 on the SM-G998B): the
/// connector of the phone belongs to mb-bridge, the general Android root
/// bridge.  With two stacks (the keeper, the supervisor and the connector of
/// MegaDaemon, and the bridge) the phone carried FOUR supervisors, FIVE
/// cloudflared and FOUR watchdogs: the load went to 58 and the phone froze.
/// Worse, each side KILLS the connectors of the other, so the hostname
/// changed and the fleet went blind.
///
/// So this watchdog ADOPTS the URL of the bridge (when its connector is
/// alive) and it NEVER starts a second cloudflared.
pub const BRIDGE_TUNNEL_URL_FILE: &str = "/data/adb/mb-bridge/state/tunnel_url";
/// The local origin of the tunnel (the cockpit of the daemon).
pub const DEFAULT_TUNNEL_TARGET: &str = "http://127.0.0.1:9090";
/// How many consecutive failures relaunch the tunnel.
pub const DEFAULT_FAILURES: u32 = 3;
/// How long the probe waits for the tunnel (seconds).
pub const DEFAULT_TIMEOUT_S: u64 = 25;
/// The health path of the daemon (the same one the shell used).
pub const HEALTH_PATH: &str = "/health";
/// The journal of the decisions (inside the state directory).
pub const JOURNAL_NAME: &str = "watchdog-tunel.log";
/// The file with the consecutive failure counter (inside the state directory).
pub const COUNTER_NAME: &str = "watchdog-tunel.state";
/// The file with the current public URL (inside the state directory).
pub const TUNNEL_URL_NAME: &str = "tunnel.url";
/// The log of the cloudflared (inside the state directory).
pub const TUNNEL_LOG_NAME: &str = "tunnel.log";
/// SIGTERM: the polite stop.
pub const SIGTERM: i32 = 15;
/// SIGKILL: the last resort.
pub const SIGKILL: i32 = 9;
/// How long SIGTERM is given before SIGKILL (seconds).
pub const GRACE_S: u64 = 5;
/// How long we wait for the new URL of the tunnel after the relaunch (seconds).
pub const WAIT_FOR_URL_S: u64 = 30;
/// How many bytes of a cmdline are read (the same cap as the shell head -c).
pub const MAX_CMDLINE: usize = 4096;
/// The argv of the LEGACY watchdog of the shell (the one that gave up:
/// "registered cloudflared is still alive: I'm not relaunching it").
pub const LEGACY_WATCHDOG_ARGV: &str = "tunnel-watchdog.sh";

/// The suffix of the host of a quick tunnel of Cloudflare.
pub const TUNNEL_HOST_SUFFIX: &str = ".trycloudflare.com";

// ---------------------------------------------------------------------
// THE STATE MACHINE
// ---------------------------------------------------------------------

/// The state of the public tunnel, as the watchdog sees it.
///
/// Three states, and the third one is the important one: INCONCLUSIVE means
/// nothing is touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelState {
    /// The tunnel answered.
    Alive {
        /// The HTTP status code that came back.
        code: u16,
    },
    /// The tunnel is conclusively broken.
    Dead {
        /// The HTTP status code, when there was one.
        code: Option<u16>,
        /// Why it is considered dead (for the journal).
        detail: String,
    },
    /// We could not tell.  NOTHING is touched.
    Inconclusive {
        /// Why the check was inconclusive.
        reason: String,
    },
}

impl TunnelState {
    /// Is the tunnel alive?
    pub fn is_alive(&self) -> bool {
        matches!(self, TunnelState::Alive { .. })
    }

    /// Is the tunnel conclusively dead?
    pub fn is_dead(&self) -> bool {
        matches!(self, TunnelState::Dead { .. })
    }

    /// Is the check inconclusive?
    pub fn is_inconclusive(&self) -> bool {
        matches!(self, TunnelState::Inconclusive { .. })
    }

    /// The stable name of the state (for the journal).
    pub fn name(&self) -> &'static str {
        match self {
            TunnelState::Alive { .. } => "alive",
            TunnelState::Dead { .. } => "dead",
            TunnelState::Inconclusive { .. } => "inconclusive",
        }
    }

    /// The HTTP status code, when there was one.
    pub fn http_code(&self) -> Option<u16> {
        match self {
            TunnelState::Alive { code } => Some(*code),
            TunnelState::Dead { code, .. } => *code,
            TunnelState::Inconclusive { .. } => None,
        }
    }
}

/// Classifies an HTTP status code.
///
/// MEASURED (2026-11-25): an HTTP code alone is NOT a reason to kill the
/// tunnel.  Only the codes that mean "the edge could not reach the origin"
/// are conclusive; 401/403 mean the daemon answered (the credential is the
/// problem, not the tunnel), and any other code means the tunnel is alive
/// and serving.
pub fn classify_code(code: u16) -> TunnelState {
    match code {
        502 | 503 | 504 | 530 => TunnelState::Dead {
            code: Some(code),
            detail: format!("HTTP {code}"),
        },
        _ => TunnelState::Alive { code },
    }
}

/// Classifies a transport error of the probe.
///
/// * Connection refused - the peer responded with a TCP RST: the tunnel is
///   there but nothing serves it => DEAD (conclusive).
/// * Timeout, network down, DNS failure, TLS failure - we could not tell =>
/// INCONCLUSIVE (nothing is touched).
pub fn classify_error(error: &ureq::Error) -> TunnelState {
    match error {
        // The status code arrived as an error (only when the agent is built
        // with http_status_as_error).
        ureq::Error::StatusCode(code) => classify_code(*code),
        // The socket failed: the kind of the I/O error tells the difference.
        ureq::Error::Io(io) => match io.kind() {
            std::io::ErrorKind::ConnectionRefused => TunnelState::Dead {
                code: None,
                detail: "connection refused".to_string(),
            },
            std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted => {
                TunnelState::Dead {
                    code: None,
                    detail: format!("connection reset ({})", io.kind()),
                }
            }
            std::io::ErrorKind::TimedOut => TunnelState::Inconclusive {
                reason: "timeout".to_string(),
            },
            std::io::ErrorKind::NetworkUnreachable | std::io::ErrorKind::HostUnreachable => {
                TunnelState::Inconclusive {
                    reason: format!("network unreachable ({})", io.kind()),
                }
            }
            other => TunnelState::Inconclusive {
                reason: format!("io error: {other}"),
            },
        },
        // Any configured timeout: the network or the phone is stuck.
        ureq::Error::Timeout(_) => TunnelState::Inconclusive {
            reason: "timeout".to_string(),
        },
        // The name did not resolve: the network is down, not the tunnel.
        ureq::Error::HostNotFound => TunnelState::Inconclusive {
            reason: "host not found (dns)".to_string(),
        },
        ureq::Error::ConnectionFailed => TunnelState::Inconclusive {
            reason: "connection failed".to_string(),
        },
        ureq::Error::Tls(reason) => TunnelState::Inconclusive {
            reason: format!("tls: {reason}"),
        },
        ureq::Error::Rustls(reason) => TunnelState::Inconclusive {
            reason: format!("tls: {reason}"),
        },
        other => TunnelState::Inconclusive {
            reason: format!("{other}"),
        },
    }
}

/// The URL of the health path of a tunnel.
///
/// If the caller already pointed at a path, that path is kept (the caller
/// knows what it wants to probe); otherwise the health path of the daemon is
/// appended.
pub fn health_url(url: &str) -> String {
    let base = url.trim().trim_end_matches('/');
    let rest = base.split_once("://").map(|(_, r)| r).unwrap_or(base);
    if let Some((_, path)) = rest.split_once('/') {
        if !path.is_empty() {
            return base.to_string();
        }
    }
    format!("{base}{HEALTH_PATH}")
}

// ---------------------------------------------------------------------
// THE PROBE
// ---------------------------------------------------------------------

/// The thing that answers "is the tunnel alive?"
///
/// It is a trait so the tests can decide the state without touching the
/// network.
pub trait Prober {
    /// Probes the health path of the given URL.
    fn probe(&self, url: &str) -> TunnelState;
}

/// The real probe: one HTTP GET with ureq.
pub struct HttpProber {
    timeout: Duration,
}

impl HttpProber {
    /// A probe that waits at most the given timeout for the answer.
    pub fn new(timeout: Duration) -> Self {
        HttpProber { timeout }
    }
}

impl Prober for HttpProber {
    fn probe(&self, url: &str) -> TunnelState {
        let objetivo = health_url(url);
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(self.timeout))
            .timeout_connect(Some(self.timeout))
            // The status code is data, not an error: a 502 is the answer.
            .http_status_as_error(false)
            .build();
        let agent = ureq::Agent::new_with_config(config);
        match agent.get(&objetivo).call() {
            Ok(respuesta) => classify_code(respuesta.status().as_u16()),
            Err(error) => classify_error(&error),
        }
    }
}

// ---------------------------------------------------------------------
// /proc: THE PROCESSES, WITHOUT ps AND WITHOUT pkill
// ---------------------------------------------------------------------

/// The identity of a process, read from /proc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    /// The PID.
    pub pid: i32,
    /// The starttime of /proc/PID/stat: it tells a recycled PID from our own
    /// process.
    pub starttime: u64,
    /// The state letter of /proc/PID/stat (R, S, Z, ...).
    pub state: char,
    /// The argv of the process.
    pub argv: Vec<String>,
}

/// A reader of /proc.
///
/// The root is a parameter (and not a constant) so the tests can simulate
/// /proc with a temporary directory.
#[derive(Debug, Clone)]
pub struct ProcFs {
    root: PathBuf,
}

impl ProcFs {
    /// A reader of the /proc tree at the given root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        ProcFs { root: root.into() }
    }

    /// The root of the tree that is being read.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Does the process exist?
    pub fn exists(&self, pid: i32) -> bool {
        self.root.join(pid.to_string()).is_dir()
    }

    /// The argv of a process, with the read capped at MAX_CMDLINE.
    ///
    /// None when it cannot be read (SELinux, or the process is gone): that
    /// does NOT mean the process is dead.
    pub fn read_cmdline(&self, pid: i32) -> Option<Vec<String>> {
        let bytes = leer_acotado(
            &self.root.join(pid.to_string()).join("cmdline"),
            MAX_CMDLINE,
        )?;
        Some(
            bytes
                .split(|c| *c == 0)
                .filter(|s| !s.is_empty())
                .map(|s| String::from_utf8_lossy(s).to_string())
                .collect(),
        )
    }

    /// The starttime and the state letter of /proc/PID/stat.
    ///
    /// MEASURED (2026-11-30): the comm of a process can carry parentheses
    /// inside, so everything up to the LAST ") " is dropped (exactly what the
    /// shell did).
    pub fn read_stat(&self, pid: i32) -> Option<(u64, char)> {
        let texto = fs::read_to_string(self.root.join(pid.to_string()).join("stat")).ok()?;
        let (_, resto) = texto.rsplit_once(") ")?;
        let campos: Vec<&str> = resto.split_whitespace().collect();
        // After dropping "pid (comm) " the first field is the STATE (field 3
        // of the stat) => the starttime (field 22) is the index 19.
        if campos.len() < 20 {
            return None;
        }
        let starttime = campos[19].parse::<u64>().ok()?;
        let estado = campos[0].chars().next()?;
        Some((starttime, estado))
    }

    /// The identity of a process (its argv plus its stat).
    pub fn info(&self, pid: i32) -> Option<ProcessInfo> {
        let argv = self.read_cmdline(pid)?;
        let (starttime, state) = self.read_stat(pid).unwrap_or((0, '?'));
        Some(ProcessInfo {
            pid,
            starttime,
            state,
            argv,
        })
    }

    /// Every PID of the tree.
    pub fn pids(&self) -> Vec<i32> {
        let Ok(entradas) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut pids: Vec<i32> = entradas
            .flatten()
            .filter_map(|entrada| {
                let nombre = entrada.file_name().to_string_lossy().to_string();
                if !nombre.chars().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                nombre.parse::<i32>().ok()
            })
            .collect();
        pids.sort_unstable();
        pids
    }

    /// The cloudflared processes of the QUICK TUNNEL that are alive.
    ///
    /// The processes whose cmdline cannot be read are skipped: not being
    /// able to read them does not mean they are not there, and the watchdog
    /// only stops what it can identify.
    /// The processes whose argv contains the given string.
    ///
    /// It is the generic scan of /proc: the legacy watchdog of the shell is
    /// found by the name of its script.
    pub fn con_en_argv(&self, needle: &str) -> Vec<ProcessInfo> {
        let mut salida = Vec::new();
        for pid in self.pids() {
            let Some(info) = self.info(pid) else {
                continue;
            };
            if !info.argv.iter().any(|a| a.contains(needle)) {
                continue;
            }
            // A zombie does nothing: it is not running anything.
            if info.state == 'Z' || info.state == 'z' {
                continue;
            }
            salida.push(info);
        }
        salida
    }

    pub fn cloudflared(&self) -> Vec<ProcessInfo> {
        let mut salida = Vec::new();
        for pid in self.pids() {
            let Some(info) = self.info(pid) else {
                continue;
            };
            if !is_cloudflared_tunnel(&info.argv) {
                continue;
            }
            // A zombie does nothing: it is not a tunnel.
            if info.state == 'Z' || info.state == 'z' {
                continue;
            }
            salida.push(info);
        }
        salida
    }
}

/// Is this argv the quick tunnel of Cloudflare?
///
/// MEASURED (2026-11-28): the shell discarded the processes whose cmdline
/// started with "sh -c " (the wrappers): the same is done here, element by
/// element, so a shell that merely MENTIONS cloudflared is never touched.
pub fn is_cloudflared_tunnel(argv: &[String]) -> bool {
    if argv.len() < 2 {
        return false;
    }
    // The wrapper: sh -c "cloudflared tunnel...".
    if argv[0].ends_with("sh") && argv[1] == "-c" {
        return false;
    }
    let es_cloudflared = argv
        .iter()
        .any(|a| a == "cloudflared" || a.ends_with("/cloudflared"));
    let es_tunel = argv.iter().any(|a| a == "tunnel");
    es_cloudflared && es_tunel
}

// ---------------------------------------------------------------------
// THE SYSTEM (the only thing that touches the phone)
// ---------------------------------------------------------------------

/// The actions on the phone that the watchdog needs.
///
/// It is a trait so the tests can watch (and forbid) every action without
/// touching a real process.
pub trait System {
    /// The cloudflared processes that are alive right now.
    fn cloudflared_processes(&self) -> Vec<ProcessInfo>;
    /// The processes whose argv contains the given string.
    fn procesos_con(&self, needle: &str) -> Vec<ProcessInfo>;
    /// The argv of a PID, re-read right before killing it.
    fn argv(&self, pid: i32) -> Option<Vec<String>>;
    /// Is the process still doing something (not a zombie)?
    fn is_alive(&self, pid: i32) -> bool;
    /// The starttime of a PID (it tells a recycled PID from our own process).
    fn process_starttime(&self, pid: i32) -> Option<u64>;
    /// The state letter of a PID (None when the process does not exist).
    fn process_state(&self, pid: i32) -> Option<char>;
    /// Send a signal to a PID.  True when the signal was delivered.
    fn signal(&self, pid: i32, sig: i32) -> bool;
    /// Start a new cloudflared and return its PID.
    fn spawn_tunnel(&self, bin: &Path, target: &str, log: &Path) -> Result<i32, String>;
    /// The short fingerprint (first 16 hex chars of the SHA-256) of a binary.
    fn fingerprint(&self, bin: &Path) -> Option<String>;
}

/// A system can also be used by reference.
///
/// It lets a caller (or a test) keep its handle while the watchdog works
/// with it.
impl<T: System + ?Sized> System for &T {
    fn process_starttime(&self, pid: i32) -> Option<u64> {
        (**self).process_starttime(pid)
    }

    fn procesos_con(&self, needle: &str) -> Vec<ProcessInfo> {
        (**self).procesos_con(needle)
    }

    fn process_state(&self, pid: i32) -> Option<char> {
        (**self).process_state(pid)
    }

    fn cloudflared_processes(&self) -> Vec<ProcessInfo> {
        (**self).cloudflared_processes()
    }

    fn argv(&self, pid: i32) -> Option<Vec<String>> {
        (**self).argv(pid)
    }

    fn is_alive(&self, pid: i32) -> bool {
        (**self).is_alive(pid)
    }

    fn signal(&self, pid: i32, sig: i32) -> bool {
        (**self).signal(pid, sig)
    }

    fn spawn_tunnel(&self, bin: &Path, target: &str, log: &Path) -> Result<i32, String> {
        (**self).spawn_tunnel(bin, target, log)
    }

    fn fingerprint(&self, bin: &Path) -> Option<String> {
        (**self).fingerprint(bin)
    }
}

/// A system can also be shared with an Arc (so the caller keeps its handle
/// while the watchdog works with it).
impl<T: System + ?Sized> System for Arc<T> {
    fn process_starttime(&self, pid: i32) -> Option<u64> {
        (**self).process_starttime(pid)
    }

    fn procesos_con(&self, needle: &str) -> Vec<ProcessInfo> {
        (**self).procesos_con(needle)
    }

    fn process_state(&self, pid: i32) -> Option<char> {
        (**self).process_state(pid)
    }

    fn cloudflared_processes(&self) -> Vec<ProcessInfo> {
        (**self).cloudflared_processes()
    }

    fn argv(&self, pid: i32) -> Option<Vec<String>> {
        (**self).argv(pid)
    }

    fn is_alive(&self, pid: i32) -> bool {
        (**self).is_alive(pid)
    }

    fn signal(&self, pid: i32, sig: i32) -> bool {
        (**self).signal(pid, sig)
    }

    fn spawn_tunnel(&self, bin: &Path, target: &str, log: &Path) -> Result<i32, String> {
        (**self).spawn_tunnel(bin, target, log)
    }

    fn fingerprint(&self, bin: &Path) -> Option<String> {
        (**self).fingerprint(bin)
    }
}

/// The real system: /proc, signals and processes.
#[derive(Debug, Clone)]
pub struct RealSystem {
    procfs: ProcFs,
}

impl RealSystem {
    /// A system that reads /proc at the given root.
    pub fn new(proc_root: impl Into<PathBuf>) -> Self {
        RealSystem {
            procfs: ProcFs::new(proc_root),
        }
    }

    /// The reader of /proc behind this system.
    pub fn procfs(&self) -> &ProcFs {
        &self.procfs
    }
}

impl System for RealSystem {
    fn cloudflared_processes(&self) -> Vec<ProcessInfo> {
        self.procfs.cloudflared()
    }

    fn procesos_con(&self, needle: &str) -> Vec<ProcessInfo> {
        self.procfs.con_en_argv(needle)
    }

    fn argv(&self, pid: i32) -> Option<Vec<String>> {
        self.procfs.read_cmdline(pid)
    }

    fn is_alive(&self, pid: i32) -> bool {
        // A zombie is not alive: it does nothing (the shell counted it as
        // dead too).
        match self.procfs.read_stat(pid) {
            Some((_, state)) => state != 'Z' && state != 'z',
            None => false,
        }
    }

    fn process_starttime(&self, pid: i32) -> Option<u64> {
        self.procfs.read_stat(pid).map(|(starttime, _)| starttime)
    }

    fn process_state(&self, pid: i32) -> Option<char> {
        self.procfs.read_stat(pid).map(|(_, state)| state)
    }

    fn signal(&self, pid: i32, sig: i32) -> bool {
        sys::kill(pid, sig)
    }

    fn spawn_tunnel(&self, bin: &Path, target: &str, log: &Path) -> Result<i32, String> {
        if let Some(parent) = log.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let salida = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .map_err(|e| format!("open {}: {e}", log.display()))?;
        let errores = salida
            .try_clone()
            .map_err(|e| format!("clone {}: {e}", log.display()))?;
        let mut cmd = Command::new(bin);
        cmd.arg("tunnel")
            .arg("--no-autoupdate")
            .arg("--url")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::from(salida))
            .stderr(Stdio::from(errores));
        // The tunnel must NOT die with the watchdog: it gets its own session.
        sys::detach_session(&mut cmd);
        let hijo = cmd.spawn().map_err(|e| format!("{}: {e}", bin.display()))?;
        Ok(hijo.id() as i32)
    }

    fn fingerprint(&self, bin: &Path) -> Option<String> {
        sha16(bin)
    }
}

// The `unsafe` of this crate lives in the frontier module `sys`: the signals
// to the processes and the new session of the tunnel are sent from there.

/// The first 16 characters of the SHA-256 of a file.
pub fn sha16(ruta: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let bytes = fs::read(ruta).ok()?;
    let mut h = Sha256::new();
    h.update(&bytes);
    let hex = format!("{:x}", h.finalize());
    Some(hex[..16.min(hex.len())].to_string())
}

// ---------------------------------------------------------------------
// THE CONFIGURATION
// ---------------------------------------------------------------------

/// Everything the watchdog needs to know.
#[derive(Debug, Clone)]
pub struct Config {
    /// The URL to test.  When it is None, the URL is read from
    /// <state-dir>/tunnel.url.
    pub url: Option<String>,
    /// The state directory of the daemon (persistent).
    pub state_dir: PathBuf,
    /// How many consecutive failures relaunch the tunnel.
    pub failures: u32,
    /// How long the probe waits for the answer.
    pub timeout: Duration,
    /// Print the decision as JSON on stdout.
    pub json: bool,
    /// Decide, but touch nothing (no kill, no spawn, no file).
    pub dry_run: bool,
    /// The cloudflared binary.
    pub cloudflared_bin: PathBuf,
    /// The file where mb-bridge publishes the URL of ITS connector (the
    /// bridge owns the connector of the phone: this watchdog adopts it).
    pub bridge_url_file: PathBuf,
    /// The local origin of the tunnel.
    pub tunnel_target: String,
    /// How long we wait for the new URL after the relaunch (seconds).
    pub url_wait_s: u64,
    /// How long SIGTERM is given before SIGKILL (seconds).
    pub grace_s: u64,
    /// The root of the /proc tree (a parameter so the tests can fake it).
    pub proc_root: PathBuf,
    /// The latch of the tunnel (the SAME file the supervisor and the shell
    /// use: ".lock-cloudflared").
    ///
    /// When it is set, the watchdog takes it before it stops or starts the
    /// cloudflared: two actors that relaunch the tunnel at the same time
    /// would leave TWO cloudflareds fighting for the origin (and the fleet
    /// would go blind again).
    pub lock_path: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            url: None,
            state_dir: PathBuf::from(DEFAULT_STATE_DIR),
            failures: DEFAULT_FAILURES,
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_S),
            json: false,
            dry_run: false,
            cloudflared_bin: PathBuf::from(DEFAULT_CLOUDFLARED_BIN),
            bridge_url_file: PathBuf::from(BRIDGE_TUNNEL_URL_FILE),
            tunnel_target: DEFAULT_TUNNEL_TARGET.to_string(),
            url_wait_s: WAIT_FOR_URL_S,
            grace_s: GRACE_S,
            proc_root: PathBuf::from("/proc"),
            lock_path: None,
        }
    }
}

impl Config {
    /// The file with the current public URL.
    pub fn tunnel_url_path(&self) -> PathBuf {
        self.state_dir.join(TUNNEL_URL_NAME)
    }

    /// The log of the cloudflared (where it prints its URL).
    pub fn tunnel_log_path(&self) -> PathBuf {
        self.state_dir.join(TUNNEL_LOG_NAME)
    }

    /// The journal of the decisions.
    pub fn journal_path(&self) -> PathBuf {
        self.state_dir.join(JOURNAL_NAME)
    }

    /// The file with the consecutive failure counter.
    pub fn counter_path(&self) -> PathBuf {
        self.state_dir.join(COUNTER_NAME)
    }
}

// ---------------------------------------------------------------------
// THE DECISION
// ---------------------------------------------------------------------

/// What the watchdog decided to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The tunnel answered: nothing to do.
    None,
    /// The tunnel is dead but the threshold has not been reached yet.
    Counted,
    /// The tunnel was relaunched.
    Relaunched,
    /// The check was inconclusive: nothing was touched.
    Inconclusive,
}

impl Action {
    /// The stable name of the action (for the journal).
    pub fn name(&self) -> &'static str {
        match self {
            Action::None => "none",
            Action::Counted => "count",
            Action::Relaunched => "relaunch",
            Action::Inconclusive => "inconclusive",
        }
    }

    /// The exit code of this action.
    pub fn exit_code(&self) -> i32 {
        match self {
            Action::None => 0,
            Action::Inconclusive => 2,
            Action::Counted | Action::Relaunched => 1,
        }
    }
}

/// The full record of one round of the watchdog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Decision {
    /// alive, dead or inconclusive.
    pub state: String,
    /// The URL that was probed.
    pub url: Option<String>,
    /// The HTTP status code, when there was one.
    pub http_code: Option<u16>,
    /// The consecutive failures seen so far.
    pub consecutive_failures: u32,
    /// How many consecutive failures relaunch the tunnel.
    pub threshold: u32,
    /// none, count, relaunch or inconclusive.
    pub action: String,
    /// The cloudflared processes that were found.
    pub cloudflared_pids: Vec<i32>,
    /// The processes that were stopped (by PID).
    pub stopped_pids: Vec<i32>,
    /// The PID of the new cloudflared.
    pub new_pid: Option<i32>,
    /// The new public URL, when it was found in the log of the tunnel.
    pub new_url: Option<String>,
    /// The fingerprint of the binary that was started.
    pub binary_sha16: Option<String>,
    /// Was this a dry run?
    pub dry_run: bool,
    /// The human explanation of the decision.
    pub detail: String,
}

impl Decision {
    /// The exit code of this decision.
    ///
    /// * 0 - the tunnel responded.
    /// * 1 - the tunnel is dead (it was relaunched, or it is still counting
    /// failures toward the threshold).
    /// * 2 - the check was inconclusive: nothing was touched.
    pub fn exit_code(&self) -> i32 {
        match self.action.as_str() {
            "none" => 0,
            "inconclusive" => 2,
            _ => 1,
        }
    }
}

/// One line of the journal.
#[derive(Debug, Clone, Serialize)]
pub struct JournalEntry {
    /// The moment of the decision (UTC, ISO 8601).
    pub ts: String,
    /// The kind of event (always watchdog-tunnel).
    pub event: &'static str,
    /// The decision.
    #[serde(flatten)]
    pub decision: Decision,
}

impl JournalEntry {
    /// The journal line of a decision (one line of JSON, not newline inside).
    pub fn line(decision: Decision) -> String {
        let entrada = JournalEntry {
            ts: now_iso8601(),
            event: "watchdog-tunel",
            decision,
        };
        // serde_json never emits a raw newline inside a string.
        serde_json::to_string(&entrada)
            .unwrap_or_else(|_| String::from("{\"event\":\"watchdog-tunel\"}"))
    }
}

// ---------------------------------------------------------------------
// THE WATCHDOG
// ---------------------------------------------------------------------

/// The watchdog: one try, one decision.
pub struct Watchdog {
    /// The configuration of this round.
    pub config: Config,
    prober: Box<dyn Prober>,
    system: Box<dyn System>,
}

impl Watchdog {
    /// A watchdog with its prober and its system.
    pub fn new(config: Config, prober: Box<dyn Prober>, system: Box<dyn System>) -> Self {
        Watchdog {
            config,
            prober,
            system,
        }
    }

    /// One round: probe, count, and relaunch if the tunnel is really dead.
    pub fn run_once(&self) -> Decision {
        // MEASURED (2026-12-07): first retire the LEGACY shell watchdog:
        // if it is running, TWO watchdogs fight over the tunnel.
        let _retirados = self.retire_legacy_watchdog();
        let url = self.resolve_url();
        let Some(url) = url else {
            // A URL that is not known yet is not a dead tunnel: nothing is
            // touched (the same rule as the keeper in the daemon).
            let decision = self.base_decision(
                TunnelState::Inconclusive {
                    reason: "no tunnel URL known".to_string(),
                },
                None,
                Action::Inconclusive,
            );
            return self.finish(decision);
        };

        let state = self.prober.probe(&url);
        match &state {
            TunnelState::Alive { code } => {
                // A tunnel that answers resets the counter.
                let mut decision = self.base_decision(state.clone(), Some(url), Action::None);
                decision.consecutive_failures = 0;
                decision.detail = format!("the tunnel answers (HTTP {code})");
                if !self.config.dry_run {
                    self.write_counter(0);
                }
                self.finish(decision)
            }
            TunnelState::Inconclusive { reason } => {
                // INCONCLUSIVE: nothing is touched, and the counter is left
                // as it was (an unknown check is not a failure, but it is not
                // a success either).
                let mut decision =
                    self.base_decision(state.clone(), Some(url), Action::Inconclusive);
                decision.consecutive_failures = self.read_counter();
                decision.detail = format!("inconclusive: {reason}: nothing is touched");
                self.finish(decision)
            }
            TunnelState::Dead { .. } => {
                let umbral = self.config.failures.max(1);
                let fallos = self.read_counter().saturating_add(1);
                let mut decision = self.base_decision(state.clone(), Some(url), Action::Counted);
                decision.consecutive_failures = fallos;
                if fallos < umbral {
                    decision.detail = format!("the tunnel is dead: failure {fallos}/{umbral}");
                    if !self.config.dry_run {
                        self.write_counter(fallos);
                    }
                    return self.finish(decision);
                }
                // The threshold is reached: the tunnel is relaunched.
                decision.action = Action::Relaunched.name().to_string();
                if self.config.dry_run {
                    decision.cloudflared_pids = self
                        .system
                        .cloudflared_processes()
                        .iter()
                        .map(|p| p.pid)
                        .collect();
                    decision.detail = format!(
                        "the tunnel is dead: failure {fallos}/{umbral}: the tunnel WOULD be relaunched"
                    );
                    return self.finish(decision);
                }
                self.relaunch(&mut decision);
                self.finish(decision)
            }
        }
    }

    /// The URL to probe: the one given on the command line, or the one the
    /// daemon published in <state-dir>/tunnel.url.
    fn resolve_url(&self) -> Option<String> {
        if let Some(url) = self.config.url.as_ref() {
            let limpio = url.trim().to_string();
            if !limpio.is_empty() {
                return Some(limpio);
            }
        }
        let texto = fs::read_to_string(self.config.tunnel_url_path()).ok()?;
        let url = texto.trim().to_string();
        if url.is_empty() {
            None
        } else {
            Some(url)
        }
    }

    /// The empty decision of this round (filled by the caller).
    fn base_decision(&self, state: TunnelState, url: Option<String>, action: Action) -> Decision {
        Decision {
            state: state.name().to_string(),
            url,
            http_code: state.http_code(),
            consecutive_failures: 0,
            threshold: self.config.failures.max(1),
            action: action.name().to_string(),
            cloudflared_pids: Vec::new(),
            stopped_pids: Vec::new(),
            new_pid: None,
            new_url: None,
            binary_sha16: None,
            dry_run: self.config.dry_run,
            detail: String::new(),
        }
    }

    /// The connector of mb-bridge, when it is ALIVE.
    ///
    /// The file alone is not enough: a stale URL must never be adopted (the
    /// connector of the bridge can be down while its file is still there).
    fn bridge_connector(&self) -> Option<String> {
        let texto = match fs::read_to_string(&self.config.bridge_url_file) {
            Ok(t) => t,
            Err(_) => return None,
        };
        let url = texto.trim().to_string();
        if !url.starts_with("https://") || !url.ends_with(TUNNEL_HOST_SUFFIX) {
            return None;
        }
        let vivos = self.system.cloudflared_processes();
        let alive = vivos
            .iter()
            .any(|p| p.argv.iter().any(|a| a.contains(&url)));
        if alive {
            Some(url)
        } else {
            None
        }
    }

    /// Stops the cloudflared that is alive (by PID) and starts a new one.
    ///
    /// It takes the latch of the tunnel first: the supervisor and the shell
    /// use the SAME file, and two actors relaunching at the same time would
    /// leave two cloudflareds fighting for the origin (the fleet goes blind).
    fn relaunch(&self, decision: &mut Decision) {
        // ONE OWNER: the connector of the phone belongs to mb-bridge.  When
        // its connector is alive this watchdog adopts the URL and starts
        // NOTHING: a second cloudflared would fight for the origin and the
        // hostname would change under the fleet.
        if let Some(url) = self.bridge_connector() {
            decision.url = Some(url.clone());
            decision.action = "adopt".to_string();
            decision.detail = format!(
                "the connector of mb-bridge is alive ({}): the URL is adopted and NO second cloudflared is started",
                url
            );
            return;
        }
        // MEASURED (2026-12-07): if the LOCAL ORIGIN (the daemon of the phone)
        // is not listening, the tunnel is not the culprit: relaunching the
        // cloudflared fixes nothing and only changes the hostname (the fleet
        // loses the URL and the channel publishes one that does not answer).
        // => the cloudflared is left alone; the supervisor revives the daemon.
        if let Some(reason) = self.local_origin_is_dead() {
            decision.detail = format!(
                "the tunnel is dead but the local origin ({}) does not answer: the cloudflared is left alone ({reason}); the supervisor revives the daemon",
                self.config.tunnel_target
            );
            return;
        }
        if let Some(ruta) = self.config.lock_path.as_ref() {
            match lock_toma(ruta, self.system.as_ref()) {
                Toma::Ocupado => {
                    decision.detail = "otro actor esta relanzando el tunel: no lo hago".to_string();
                    return;
                }
                Toma::Desconocido => {
                    decision.detail =
                        "no se puede saber si otro actor esta relanzando el tunel: no lo hago"
                            .to_string();
                    return;
                }
                Toma::Tomado => {}
            }
        }
        self.relanzar_sin_cerrojo(decision);
        if let Some(ruta) = self.config.lock_path.as_ref() {
            lock_suelta(ruta);
        }
    }

    /// Stops the burnt cloudflared and starts a new one (the latch is taken).
    fn relanzar_sin_cerrojo(&self, decision: &mut Decision) {
        let vivos = self.system.cloudflared_processes();
        decision.cloudflared_pids = vivos.iter().map(|p| p.pid).collect();

        // MEASURED (2026-12-05): the cloudflared was ALIVE with a burnt
        // hostname.  It has to be stopped by PID before the new one starts,
        // otherwise both fight for the origin.
        let parados = self.stop_tunnel();
        decision.stopped_pids = parados;

        let bin = self.config.cloudflared_bin.clone();
        if !bin.exists() {
            decision.detail = format!(
                "the tunnel is dead but {} does not exist: it cannot be relaunched",
                bin.display()
            );
            return;
        }
        match self.system.spawn_tunnel(
            &bin,
            &self.config.tunnel_target,
            &self.config.tunnel_log_path(),
        ) {
            Ok(pid) => {
                decision.new_pid = Some(pid);
                decision.binary_sha16 = self.system.fingerprint(&bin);
            }
            Err(e) => {
                decision.detail = format!("the tunnel is dead and could not be relaunched: {e}");
                return;
            }
        }

        // The new tunnel prints a new URL: the old one is burnt, and the
        // channel must publish the new one or the fleet stays blind.
        let nueva = self.wait_for_new_url(decision.url.as_deref());
        if let Some(url) = nueva {
            let _ = write_atomic(&self.config.tunnel_url_path(), url.as_bytes(), 0o644);
            decision.detail = format!("the tunnel was dead: relaunched (new URL: {url})");
            decision.new_url = Some(url);
        } else {
            decision.detail =
                "the tunnel was dead: relaunched (the new URL has not appeared in the log yet)"
                    .to_string();
        }
        // The tunnel was relaunched: the counter starts again from zero.
        self.write_counter(0);
    }

    /// MEASURED (2026-12-07): the NATIVE and SHELL watchdogs cannot
    /// run at the same time: if the legacy one runs, both relaunch the tunnel and the
    /// hostname changes every 60 s (the fleet goes blind). The native one
    /// RETIRES the legacy one: the native watchdog takes the seat.
    fn retire_legacy_watchdog(&self) -> Vec<i32> {
        let mut parados = Vec::new();
        for proceso in self.system.procesos_con(LEGACY_WATCHDOG_ARGV) {
            if !self.system.is_alive(proceso.pid) {
                continue;
            }
            // The identity is confirmed right before the kill (a recycled PID
            // is NOT touched).
            let Some(argv) = self.system.argv(proceso.pid) else {
                continue;
            };
            if !argv.iter().any(|a| a.ends_with(LEGACY_WATCHDOG_ARGV)) {
                continue;
            }
            self.system.signal(proceso.pid, SIGTERM);
            if self.wait_gone(proceso.pid, self.config.grace_s) {
                parados.push(proceso.pid);
                continue;
            }
            // It did not go away politely: now the hard stop.
            self.system.signal(proceso.pid, SIGKILL);
            if self.wait_gone(proceso.pid, 2) {
                parados.push(proceso.pid);
            }
        }
        parados
    }

    /// Stops the cloudflared processes that are alive.
    ///
    /// SIGTERM first (the polite stop) and SIGKILL after the grace period.
    /// The argv is re-read right before the kill: if the PID was recycled,
    /// the process is not touched.
    fn stop_tunnel(&self) -> Vec<i32> {
        let mut parados = Vec::new();
        for proceso in self.system.cloudflared_processes() {
            if !self.system.is_alive(proceso.pid) {
                continue;
            }
            // The identity is confirmed right before the kill.
            let Some(argv) = self.system.argv(proceso.pid) else {
                continue;
            };
            if !is_cloudflared_tunnel(&argv) {
                continue;
            }
            self.system.signal(proceso.pid, SIGTERM);
            if self.wait_gone(proceso.pid, self.config.grace_s) {
                parados.push(proceso.pid);
                continue;
            }
            // It did not go away politely: now the hard stop.
            self.system.signal(proceso.pid, SIGKILL);
            if self.wait_gone(proceso.pid, 2) {
                parados.push(proceso.pid);
            }
        }
        parados
    }

    /// The local origin (the daemon of the phone) is NOT listening?
    ///
    /// MEASURED (2026-12-07): the daemon can listen on 9090 and NOT answer
    /// /health (it is hung).  Then the tunnel is dead because the ORIGIN is
    /// dead, and relaunching the cloudflared fixes nothing: it only changes
    /// the hostname and the fleet loses the URL it had.
    ///
    /// It returns the reason only when the origin is CONCLUSIVELY dead (nobody
    /// listening).  An inconclusive probe (a timeout) does NOT veto: the
    /// death of the tunnel HAS been proven, and the rule of the repo is that
    /// an inconclusive check of something ELSE never blocks the action.
    fn local_origin_is_dead(&self) -> Option<String> {
        let url = format!("{}/health", self.config.tunnel_target.trim_end_matches('/'));
        match self.prober.probe(&url) {
            TunnelState::Alive { .. } => None,
            TunnelState::Dead { detail, .. } => Some(detail),
            TunnelState::Inconclusive { .. } => None,
        }
    }

    /// Waits until the process is gone (or the time runs out).
    fn wait_gone(&self, pid: i32, seconds: u64) -> bool {
        let deadline = std::time::Instant::now() + Duration::from_secs(seconds);
        loop {
            if !self.system.is_alive(pid) {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Waits for the new URL of the tunnel to appear in its log.
    fn wait_for_new_url(&self, old: Option<&str>) -> Option<String> {
        if self.config.url_wait_s == 0 {
            return None;
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(self.config.url_wait_s);
        loop {
            if let Ok(texto) = fs::read_to_string(self.config.tunnel_log_path()) {
                if let Some(url) = extract_tunnel_url(&texto) {
                    if Some(url.as_str()) != old {
                        // MEASURED (2026-12-07): the tunnel log may
                        // contain an OLD URL (the last one written by another
                        // actor) => ONLY publish a URL that RESPONDS.
                        if self.prober.probe(&url).is_alive() {
                            return Some(url);
                        }
                    }
                }
            }
            if std::time::Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    /// The consecutive failures that were seen so far.
    fn read_counter(&self) -> u32 {
        let Ok(texto) = fs::read_to_string(self.config.counter_path()) else {
            return 0;
        };
        let Ok(valor) = serde_json::from_str::<serde_json::Value>(&texto) else {
            return 0;
        };
        valor
            .get("consecutive_failures")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32
    }

    /// Writes the consecutive failure counter.
    fn write_counter(&self, fallos: u32) {
        let texto = format!(
            "{{\"consecutive_failures\":{fallos},\"updated\":\"{}\"}}\n",
            now_iso8601()
        );
        let _ = write_atomic(&self.config.counter_path(), texto.as_bytes(), 0o644);
    }

    /// Journals the decision (one JSON line) and returns it.
    fn finish(&self, decision: Decision) -> Decision {
        if self.config.dry_run {
            // A dry run touches nothing at all: not even the journal.
            return decision;
        }
        let linea = JournalEntry::line(decision.clone());
        let _ = append_line(&self.config.journal_path(), &linea);
        decision
    }
}

// ---------------------------------------------------------------------
// THE LATCH OF THE TUNNEL
// ---------------------------------------------------------------------

/// The result of trying to take the latch of the tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toma {
    /// Taken by us.
    Tomado,
    /// Another live actor has it.
    Ocupado,
    /// It cannot be known who has it => nothing is touched.
    Desconocido,
}

/// Take the latch of the tunnel.
///
/// It is the same file and the same format that the supervisor and the
/// shell use ("<pid> <starttime>"): the creation is atomic, so two actors
/// cannot take the same place.  A latch whose owner is dead can be taken; to
/// latch that cannot be interpreted is NEVER stolen (the golden rule of the
/// repo: an inconclusive check never changes anything).
pub fn lock_toma(ruta: &Path, system: &dyn System) -> Toma {
    if let Ok(texto) = fs::read_to_string(ruta) {
        let mut partes = texto.split_whitespace();
        let pid = partes.next().and_then(|p| p.parse::<i32>().ok());
        let starttime = partes
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        match pid {
            Some(pid) if starttime != 0 => match system.process_state(pid) {
                // The owner is gone (or it is a zombie: it holds nothing).
                None | Some('Z') | Some('z') => {
                    let _ = fs::remove_file(ruta);
                }
                Some(_) => {
                    if system.process_starttime(pid) == Some(starttime) {
                        // The owner is alive and it is the same process.
                        return Toma::Ocupado;
                    }
                    // The PID was recycled: the latch is stale.
                    let _ = fs::remove_file(ruta);
                }
            },
            Some(_) => {
                // A PID without a starttime: it cannot be known who holds it.
                return Toma::Desconocido;
            }
            None => {
                // Junk: it can be taken.
                let _ = fs::remove_file(ruta);
            }
        }
    }
    // Atomic creation (the other actor cannot slip in between).
    let contenido = format!(
        "{} {}\n",
        std::process::id(),
        system
            .process_starttime(std::process::id() as i32)
            .unwrap_or(0)
    );
    match OpenOptions::new().write(true).create_new(true).open(ruta) {
        Ok(mut f) => {
            if f.write_all(contenido.as_bytes()).is_err() {
                let _ = fs::remove_file(ruta);
                return Toma::Desconocido;
            }
            Toma::Tomado
        }
        Err(_) => {
            // Another actor took it in between: its state decides.
            match fs::read_to_string(ruta) {
                Ok(texto) => {
                    let pid = texto
                        .split_whitespace()
                        .next()
                        .and_then(|p| p.parse::<i32>().ok());
                    match pid {
                        Some(pid) if system.is_alive(pid) => Toma::Ocupado,
                        _ => Toma::Desconocido,
                    }
                }
                Err(_) => Toma::Desconocido,
            }
        }
    }
}

/// Releases the latch (only if it is ours).
pub fn lock_suelta(ruta: &Path) -> bool {
    let Ok(texto) = fs::read_to_string(ruta) else {
        return false;
    };
    let pid = texto
        .split_whitespace()
        .next()
        .and_then(|p| p.parse::<i32>().ok());
    if pid == Some(std::process::id() as i32) {
        let _ = fs::remove_file(ruta);
        true
    } else {
        false
    }
}

/// One round of the watchdog with the real probe and the real system.
///
/// It is the entry point of the guardian of the daemon (the keeper): the
/// caller only has to say WHERE the state is and HOW strict it is.
pub fn run_once_real(config: Config) -> Decision {
    let timeout = config.timeout;
    let prober = HttpProber::new(timeout);
    let system = RealSystem::new(config.proc_root.clone());
    Watchdog::new(config, Box::new(prober), Box::new(system)).run_once()
}

// ---------------------------------------------------------------------
// THE HELPERS
// ---------------------------------------------------------------------

/// Reads at most the given number of bytes of a file (the cap of head -c).
fn leer_acotado(ruta: &Path, tope: usize) -> Option<Vec<u8>> {
    let mut f = fs::File::open(ruta).ok()?;
    let mut buf: Vec<u8> = Vec::new();
    let mut trozo = [0u8; 1024];
    loop {
        if buf.len() >= tope {
            break;
        }
        let n = match f.read(&mut trozo) {
            Ok(n) => n,
            Err(_) => break,
        };
        if n == 0 {
            break;
        }
        let quedan = tope - buf.len();
        let tomar = n.min(quedan);
        buf.extend_from_slice(&trozo[..tomar]);
        if tomar < n {
            break;
        }
    }
    Some(buf)
}

/// Writes a file atomically (to a temporary, then a rename).
pub fn write_atomic(ruta: &Path, datos: &[u8], modo: u32) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(parent) = ruta.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
    }
    let tmp = ruta.with_extension(format!("tmp-{}", std::process::id()));
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(modo)
            .open(&tmp)
            .map_err(|e| format!("create {}: {e}", tmp.display()))?;
        f.write_all(datos)
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("write {}: {e}", tmp.display()))?;
    }
    fs::rename(&tmp, ruta).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("rename {} -> {}: {e}", tmp.display(), ruta.display())
    })
}

/// Appends a line to a file (creating it if needed).
fn append_line(ruta: &Path, linea: &str) -> Result<(), String> {
    if let Some(parent) = ruta.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(ruta)
        .map_err(|e| format!("open {}: {e}", ruta.display()))?;
    f.write_all(linea.as_bytes())
        .and_then(|_| f.write_all(b"\n"))
        .map_err(|e| format!("write {}: {e}", ruta.display()))
}

/// Extracts the quick-tunnel URL from the text of the log of the tunnel.
///
/// MEASURED (2026-11-23): the log also contains the URL of the API of
/// Cloudflare (https://api.trycloudflare.com) => it has to be excluded, or
/// the watchdog publishes a URL that is not the tunnel.  The LAST match wins
/// (the newest tunnel is the last one that was started).
pub fn extract_tunnel_url(texto: &str) -> Option<String> {
    let mut hallada: Option<String> = None;
    let mut resto = texto;
    while let Some(pos) = resto.find("https://") {
        let despues = &resto[pos + "https://".len()..];
        let fin = despues
            .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
            .unwrap_or(despues.len());
        let host = &despues[..fin];
        if !host.is_empty() && despues[fin..].starts_with(TUNNEL_HOST_SUFFIX) {
            // The API and the developers site are not tunnels.
            if !host.starts_with("api.") && !host.starts_with("developers.") {
                hallada = Some(format!("https://{host}{TUNNEL_HOST_SUFFIX}"));
            }
        }
        resto = &resto[pos + "https://".len()..];
    }
    hallada
}

/// The current time in UTC, as ISO 8601 (2026-12-06T22:41:16Z).
pub fn now_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    iso8601_from_unix(secs)
}

/// A UNIX timestamp as ISO 8601 (UTC).
pub fn iso8601_from_unix(secs: u64) -> String {
    let dias = (secs / 86_400) as i64;
    let resto = secs % 86_400;
    let (anio, mes, dia) = civil_from_days(dias);
    format!(
        "{anio:04}-{mes:02}-{dia:02}T{:02}:{:02}:{:02}Z",
        resto / 3600,
        (resto % 3600) / 60,
        resto % 60
    )
}

/// The civil date of a day counted from the epoch (Howard Hinnant's
/// algorithm: no dependencies, no leap-year bugs).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}
// ---------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A temporary directory for one test.
    fn temporal(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "md-watchdog-{}-{}-{}",
            std::process::id(),
            nombre,
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    /// A prober that always answers the same thing (no network in the tests).
    struct FakeProber {
        state: TunnelState,
    }

    impl FakeProber {
        fn new(state: TunnelState) -> Self {
            FakeProber { state }
        }
    }

    /// A prober that answers DEAD to some URLs and ALIVE to the others.
    ///
    /// It is what the test of the stale URL needs: the URL that the log of
    /// the tunnel brings is OLD, and it does not answer.
    struct ProberMuertoEn {
        muertas: Vec<String>,
    }

    impl Prober for ProberMuertoEn {
        fn probe(&self, url: &str) -> TunnelState {
            if self.muertas.iter().any(|m| m == url) {
                TunnelState::Dead {
                    code: Some(502),
                    detail: "HTTP 502".to_string(),
                }
            } else {
                TunnelState::Alive { code: 200 }
            }
        }
    }

    impl Prober for FakeProber {
        fn probe(&self, _url: &str) -> TunnelState {
            self.state.clone()
        }
    }

    /// A system that records every action instead of touching the phone.
    struct FakeSystem {
        procesos: Mutex<Vec<ProcessInfo>>,
        senales: Mutex<Vec<(i32, i32)>>,
        arranques: Mutex<Vec<String>>,
        ignora_sigterm: bool,
    }

    impl FakeSystem {
        fn new(procesos: Vec<ProcessInfo>) -> Self {
            FakeSystem {
                procesos: Mutex::new(procesos),
                senales: Mutex::new(Vec::new()),
                arranques: Mutex::new(Vec::new()),
                ignora_sigterm: false,
            }
        }

        /// A system whose process ignores SIGTERM (the hard stop is needed).
        fn obstinado(procesos: Vec<ProcessInfo>) -> Self {
            FakeSystem {
                procesos: Mutex::new(procesos),
                senales: Mutex::new(Vec::new()),
                arranques: Mutex::new(Vec::new()),
                ignora_sigterm: true,
            }
        }

        fn senales(&self) -> Vec<(i32, i32)> {
            self.senales.lock().unwrap().clone()
        }

        fn arranques(&self) -> Vec<String> {
            self.arranques.lock().unwrap().clone()
        }
    }

    impl System for FakeSystem {
        fn cloudflared_processes(&self) -> Vec<ProcessInfo> {
            self.procesos.lock().unwrap().clone()
        }

        fn procesos_con(&self, needle: &str) -> Vec<ProcessInfo> {
            self.procesos
                .lock()
                .unwrap()
                .iter()
                .filter(|p| p.argv.iter().any(|a| a.contains(needle)))
                .cloned()
                .collect()
        }

        fn argv(&self, pid: i32) -> Option<Vec<String>> {
            self.procesos
                .lock()
                .unwrap()
                .iter()
                .find(|p| p.pid == pid)
                .map(|p| p.argv.clone())
        }

        fn process_starttime(&self, pid: i32) -> Option<u64> {
            Some(1000 + pid as u64)
        }

        fn process_state(&self, pid: i32) -> Option<char> {
            if self.procesos.lock().unwrap().is_empty() {
                // We do not model the processes: they are there.
                return Some('S');
            }
            self.procesos
                .lock()
                .unwrap()
                .iter()
                .find(|p| p.pid == pid)
                .map(|p| p.state)
        }

        fn is_alive(&self, pid: i32) -> bool {
            let procesos = self.procesos.lock().unwrap();
            if !procesos.is_empty() && !procesos.iter().any(|p| p.pid == pid) {
                // It is not one of ours: it does not exist.
                return false;
            }
            drop(procesos);
            let senales = self.senales.lock().unwrap();
            let parado = senales.iter().any(|(p, s)| {
                *p == pid && (*s == SIGKILL || (*s == SIGTERM && !self.ignora_sigterm))
            });
            !parado
        }

        fn signal(&self, pid: i32, sig: i32) -> bool {
            self.senales.lock().unwrap().push((pid, sig));
            true
        }

        fn spawn_tunnel(&self, bin: &Path, target: &str, log: &Path) -> Result<i32, String> {
            self.arranques.lock().unwrap().push(format!(
                "{} {} {}",
                bin.display(),
                target,
                log.display()
            ));
            Ok(4242)
        }

        fn fingerprint(&self, _bin: &Path) -> Option<String> {
            Some("0123456789abcdef".to_string())
        }
    }

    /// A cloudflared process, as /proc would show it.
    fn cloudflared(pid: i32) -> ProcessInfo {
        ProcessInfo {
            pid,
            starttime: 1000 + pid as u64,
            state: 'S',
            argv: vec![
                "/data/adb/megadaemon/cloudflared".to_string(),
                "tunnel".to_string(),
                "--no-autoupdate".to_string(),
                "--url".to_string(),
                "http://127.0.0.1:9090".to_string(),
            ],
        }
    }

    /// The configuration of a test: a temporary state directory and no wait.
    fn config_en(dir: &Path) -> Config {
        Config {
            state_dir: dir.to_path_buf(),
            url: Some("https://abc-def.trycloudflare.com".to_string()),
            failures: 3,
            timeout: Duration::from_secs(1),
            url_wait_s: 0,
            grace_s: 0,
            cloudflared_bin: dir.join("cloudflared"),
            proc_root: dir.join("proc"),
            ..Config::default()
        }
    }

    /// The state of a tunnel that does not answer.
    fn muerto() -> TunnelState {
        TunnelState::Dead {
            code: Some(502),
            detail: "HTTP 502".to_string(),
        }
    }

    /// The code of the crate without its comments and without its tests (the
    /// guards look at it).
    fn solo_codigo(fuente: &str) -> String {
        fuente
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(fuente)
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    // ---------------------------------------------------------------
    // THE STATE MACHINE
    // ---------------------------------------------------------------

    #[test]
    fn the_tunnel_is_alive_when_it_answers_200() {
        let estado = classify_code(200);
        assert!(estado.is_alive());
        assert_eq!(estado.http_code(), Some(200));
        assert_eq!(estado.name(), "alive");
    }

    #[test]
    fn the_tunnel_is_dead_on_502_and_503() {
        for code in [502u16, 503, 504, 530] {
            let estado = classify_code(code);
            assert!(estado.is_dead(), "HTTP {code} must be dead");
            assert_eq!(estado.http_code(), Some(code));
            assert_eq!(estado.name(), "dead");
        }
    }

    #[test]
    fn a_401_means_the_daemon_answered() {
        // MEASURED (2026-11-25): the daemon answers 401 without the key.
        // The tunnel is ALIVE: only the credential is wrong.
        assert!(classify_code(401).is_alive());
        assert!(classify_code(403).is_alive());
    }

    #[test]
    fn a_refused_connection_is_dead_and_a_timeout_is_inconclusive() {
        let refused = ureq::Error::Io(std::io::Error::from(std::io::ErrorKind::ConnectionRefused));
        let estado = classify_error(&refused);
        assert!(estado.is_dead(), "a refused connection is conclusive");
        assert_eq!(estado.http_code(), None);

        let timeout = ureq::Error::Io(std::io::Error::from(std::io::ErrorKind::TimedOut));
        assert!(
            classify_error(&timeout).is_inconclusive(),
            "a timeout is NOT a dead tunnel"
        );

        let dns = ureq::Error::HostNotFound;
        assert!(classify_error(&dns).is_inconclusive());

        let caida = ureq::Error::Io(std::io::Error::from(std::io::ErrorKind::NetworkUnreachable));
        assert!(classify_error(&caida).is_inconclusive());
    }

    #[test]
    fn the_health_path_is_appended() {
        assert_eq!(
            health_url("https://abc.trycloudflare.com"),
            "https://abc.trycloudflare.com/health"
        );
        assert_eq!(
            health_url("https://abc.trycloudflare.com/"),
            "https://abc.trycloudflare.com/health"
        );
        // A URL that already points at a path is kept as it is.
        assert_eq!(
            health_url("https://abc.trycloudflare.com/health"),
            "https://abc.trycloudflare.com/health"
        );
        assert_eq!(
            health_url("https://abc.trycloudflare.com/mcp"),
            "https://abc.trycloudflare.com/mcp"
        );
    }

    // ---------------------------------------------------------------
    // THE COUNTER OF CONSECUTIVE FAILURES
    // ---------------------------------------------------------------

    #[test]
    fn the_consecutive_failures_are_counted_and_the_threshold_relaunches() {
        let dir = temporal("contador");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();
        let watchdog = Watchdog::new(
            config_en(&dir),
            Box::new(FakeProber::new(muerto())),
            Box::new(FakeSystem::new(Vec::new())),
        );

        let first = watchdog.run_once();
        assert_eq!(first.action, "count");
        assert_eq!(first.consecutive_failures, 1);
        assert_eq!(first.exit_code(), 1);

        let second = watchdog.run_once();
        assert_eq!(second.action, "count");
        assert_eq!(second.consecutive_failures, 2);

        let third = watchdog.run_once();
        assert_eq!(third.action, "relaunch");
        assert_eq!(third.consecutive_failures, 3);
        assert_eq!(third.threshold, 3);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_live_tunnel_resets_the_counter() {
        let dir = temporal("reset");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();
        let system = Arc::new(FakeSystem::new(Vec::new()));

        // Two dead rounds.
        let muerto_watchdog = Watchdog::new(
            config_en(&dir),
            // The public tunnel is DEAD but the local origin (the daemon)
            // answers: the hostname is burned => must relaunch.
            Box::new(ProberMuertoEn {
                muertas: vec!["https://abc-def.trycloudflare.com".to_string()],
            }),
            Box::new(system.clone()),
        );
        assert_eq!(muerto_watchdog.run_once().consecutive_failures, 1);
        assert_eq!(muerto_watchdog.run_once().consecutive_failures, 2);

        // A round where the tunnel answers: the counter goes back to zero.
        let vivo_watchdog = Watchdog::new(
            config_en(&dir),
            Box::new(FakeProber::new(TunnelState::Alive { code: 200 })),
            Box::new(FakeSystem::new(Vec::new())),
        );
        let viva = vivo_watchdog.run_once();
        assert_eq!(viva.action, "none");
        assert_eq!(viva.consecutive_failures, 0);
        assert_eq!(viva.exit_code(), 0);

        // And the next dead round starts counting again from one.
        let otra = muerto_watchdog.run_once();
        assert_eq!(otra.consecutive_failures, 1);
        assert_eq!(otra.action, "count");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_counter_survives_between_rounds() {
        let dir = temporal("persistente");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();

        // A first round (a different process would do exactly this).
        let primero = Watchdog::new(
            config_en(&dir),
            Box::new(FakeProber::new(muerto())),
            Box::new(FakeSystem::new(Vec::new())),
        );
        assert_eq!(primero.run_once().consecutive_failures, 1);

        // The counter was written where the next round will find it.
        let contador = dir.join(COUNTER_NAME);
        assert!(contador.is_file(), "the counter must be persisted");
        let valor: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&contador).unwrap()).unwrap();
        assert_eq!(valor["consecutive_failures"].as_u64(), Some(1));

        // A second round (a new process) continues the count.
        let segundo = Watchdog::new(
            config_en(&dir),
            Box::new(FakeProber::new(muerto())),
            Box::new(FakeSystem::new(Vec::new())),
        );
        assert_eq!(segundo.run_once().consecutive_failures, 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_inconclusive_check_touches_nothing() {
        let dir = temporal("inconcluso");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();
        let system = Arc::new(FakeSystem::new(vec![cloudflared(1234)]));
        let watchdog = Watchdog::new(
            config_en(&dir),
            Box::new(FakeProber::new(TunnelState::Inconclusive {
                reason: "timeout".to_string(),
            })),
            Box::new(system.clone()),
        );
        let decision = watchdog.run_once();

        assert_eq!(decision.action, "inconclusive");
        assert_eq!(decision.exit_code(), 2);
        // The counter is not touched by an unknown check.
        assert_eq!(decision.consecutive_failures, 0);
        assert!(!dir.join(COUNTER_NAME).exists());
        // And nothing was killed nor started.
        assert!(system.senales().is_empty());
        assert!(system.arranques().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------
    // THE URL OF THE TUNNEL
    // ---------------------------------------------------------------

    #[test]
    fn the_url_is_extracted_from_the_log_of_the_tunnel() {
        let texto = "2026-11-23T10:00:00Z INF https://api.trycloudflare.com/dns-query\n\
                     2026-11-23T10:00:01Z INF |  https://abc-def-123.trycloudflare.com  |\n\
                     2026-11-23T10:00:02Z INF |  https://developers.trycloudflare.com/x  |\n\
                     2026-11-23T10:00:03Z INF |  https://otro.trycloudflare.com  |\n";
        // MEASURED (2026-12-01): the API of Cloudflare is NOT a tunnel.
        assert_eq!(
            extract_tunnel_url(texto),
            Some("https://otro.trycloudflare.com".to_string())
        );

        // Without a tunnel there is no URL: it is never invented.
        assert_eq!(extract_tunnel_url("nada que ver aqui\n"), None);
        assert_eq!(extract_tunnel_url(""), None);
    }

    #[test]
    fn the_url_of_the_state_directory_is_used_when_there_is_no_argument() {
        let dir = temporal("urlestado");
        fs::write(
            dir.join(TUNNEL_URL_NAME),
            "https://desde-el-estado.trycloudflare.com\n",
        )
        .unwrap();
        let mut config = config_en(&dir);
        config.url = None;
        let watchdog = Watchdog::new(
            config,
            Box::new(FakeProber::new(TunnelState::Alive { code: 200 })),
            Box::new(FakeSystem::new(Vec::new())),
        );
        let decision = watchdog.run_once();
        assert_eq!(
            decision.url.as_deref(),
            Some("https://desde-el-estado.trycloudflare.com")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_url_nothing_is_touched() {
        let dir = temporal("nourl");
        let system = Arc::new(FakeSystem::new(vec![cloudflared(1234)]));
        let mut config = config_en(&dir);
        config.url = None;
        let watchdog = Watchdog::new(
            config,
            // The public tunnel is DEAD but the local origin (the daemon)
            // answers: the hostname is burned => must relaunch.
            Box::new(ProberMuertoEn {
                muertas: vec!["https://abc-def.trycloudflare.com".to_string()],
            }),
            Box::new(system.clone()),
        );
        let decision = watchdog.run_once();
        assert_eq!(decision.action, "inconclusive");
        assert_eq!(decision.exit_code(), 2);
        assert!(system.senales().is_empty());
        assert!(system.arranques().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------
    // THE PROCESSES, READ FROM /proc
    // ---------------------------------------------------------------

    /// Writes a fake /proc entry (a cmdline and a stat).
    fn escribir_proc(proc: &Path, pid: i32, cmdline: &[u8], stat: &str) {
        let dir = proc.join(pid.to_string());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("cmdline"), cmdline).unwrap();
        fs::write(dir.join("stat"), stat).unwrap();
    }

    #[test]
    fn the_live_cloudflared_is_detected_in_proc() {
        let dir = temporal("proc");
        let proc = dir.join("proc");
        let stat = "4242 (cloudflared) S 1234 4242 4242 34816 4242 4194304 500 0 0 0 10 20 0 0 20 0 3 0 98765 12345678 900 18446744073709551615 1 2 3 4 5 6 7 8\n";
        escribir_proc(
            &proc,
            4242,
            b"cloudflared\0tunnel\0--no-autoupdate\0--url\0http://127.0.0.1:9090\0",
            stat,
        );

        let procfs = ProcFs::new(&proc);
        let encontrados = procfs.cloudflared();
        assert_eq!(
            encontrados.len(),
            1,
            "the tunnel must be found: {encontrados:?}"
        );
        assert_eq!(encontrados[0].pid, 4242);
        assert_eq!(encontrados[0].starttime, 98765);
        assert_eq!(encontrados[0].state, 'S');
        assert_eq!(encontrados[0].argv[1], "tunnel");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_zombie_is_not_a_live_tunnel() {
        let dir = temporal("zombi");
        let proc = dir.join("proc");
        let stat = "4243 (cloudflared) Z 1234 4243 4243 34816 4243 4194304 500 0 0 0 10 20 0 0 20 0 3 0 98766 12345678 900 18446744073709551615 1 2 3 4 5 6 7 8\n";
        escribir_proc(&proc, 4243, b"cloudflared\0tunnel\0--no-autoupdate\0", stat);
        let procfs = ProcFs::new(&proc);
        assert!(
            procfs.cloudflared().is_empty(),
            "a zombie does nothing: it is not a tunnel"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_shell_that_mentions_cloudflared_is_not_the_tunnel() {
        // MEASURED (2026-11-28): the wrappers (sh -c ...) were the source of
        // the false positives: the watchdog killed its own shell.
        let envoltura = vec![
            "/system/bin/sh".to_string(),
            "-c".to_string(),
            "cloudflared tunnel --no-autoupdate".to_string(),
        ];
        assert!(!is_cloudflared_tunnel(&envoltura));

        let de_verdad = vec![
            "/data/adb/megadaemon/cloudflared".to_string(),
            "tunnel".to_string(),
        ];
        assert!(is_cloudflared_tunnel(&de_verdad));

        // A cloudflared that is NOT a tunnel (the metrics server) is not it.
        let otro = vec!["/data/adb/megadaemon/cloudflared".to_string()];
        assert!(!is_cloudflared_tunnel(&otro));
    }

    #[test]
    fn the_stat_is_parsed_like_the_kernel_writes_it() {
        // The real /proc of this machine: the parser must agree with it.
        let mio = std::process::id() as i32;
        let procfs = ProcFs::new("/proc");
        let (starttime, estado) = procfs.read_stat(mio).expect("we read our own stat");
        assert!(starttime > 0, "the starttime must be positive");
        assert!(estado.is_ascii_alphabetic(), "the state must be a letter");
        assert_eq!(procfs.read_stat(999_999_999), None);
    }

    // ---------------------------------------------------------------
    // THE RELAUNCH
    // ---------------------------------------------------------------

    #[test]
    fn a_live_cloudflared_is_stopped_by_pid_before_the_relaunch() {
        let dir = temporal("stop");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();
        let mut config = config_en(&dir);
        config.failures = 1;
        let system = Arc::new(FakeSystem::new(vec![cloudflared(1234)]));
        let watchdog = Watchdog::new(
            config,
            // The public tunnel is DEAD but the local origin (the daemon)
            // answers: the hostname is burned => must relaunch.
            Box::new(ProberMuertoEn {
                muertas: vec!["https://abc-def.trycloudflare.com".to_string()],
            }),
            Box::new(system.clone()),
        );
        let decision = watchdog.run_once();

        assert_eq!(decision.action, "relaunch");
        assert_eq!(decision.cloudflared_pids, vec![1234]);
        assert_eq!(decision.stopped_pids, vec![1234]);
        assert_eq!(decision.new_pid, Some(4242));
        // SIGTERM first (the polite stop): never pkill -f.
        assert_eq!(system.senales(), vec![(1234, SIGTERM)]);
        // And only then the new tunnel was started.
        assert_eq!(system.arranques().len(), 1);
        assert!(system.arranques()[0].contains("cloudflared"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cloudflared_that_ignores_sigterm_gets_the_hard_stop() {
        let dir = temporal("obstinado");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();
        let mut config = config_en(&dir);
        config.failures = 1;
        let system = Arc::new(FakeSystem::obstinado(vec![cloudflared(1234)]));
        let watchdog = Watchdog::new(
            config,
            // The public tunnel is DEAD but the local origin (the daemon)
            // answers: the hostname is burned => must relaunch.
            Box::new(ProberMuertoEn {
                muertas: vec!["https://abc-def.trycloudflare.com".to_string()],
            }),
            Box::new(system.clone()),
        );
        let decision = watchdog.run_once();

        assert_eq!(decision.stopped_pids, vec![1234]);
        assert_eq!(
            system.senales(),
            vec![(1234, SIGTERM), (1234, SIGKILL)],
            "SIGTERM first, SIGKILL after the grace period"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_new_url_is_taken_from_the_log_and_published() {
        let dir = temporal("nuevaurl");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();
        fs::write(
            dir.join(TUNNEL_URL_NAME),
            "https://quemao.trycloudflare.com\n",
        )
        .unwrap();
        fs::write(
            dir.join(TUNNEL_LOG_NAME),
            "INF |  https://quemao.trycloudflare.com  |\n",
        )
        .unwrap();

        let mut config = config_en(&dir);
        config.failures = 1;
        config.url = Some("https://quemao.trycloudflare.com".to_string());
        // The new tunnel prints its URL in the log.
        let watchdog = Watchdog::new(
            config.clone(),
            Box::new(FakeProber::new(muerto())),
            Box::new(FakeSystem::new(Vec::new())),
        );
        // The wait is disabled in the tests, so the URL of the log is read
        // once (it is the burnt one: nothing changes).
        let decision = watchdog.run_once();
        assert_eq!(decision.action, "relaunch");
        assert_eq!(decision.new_url, None);

        // With the wait, the new URL of the log is published.
        let mut config2 = config;
        config2.url_wait_s = 1;
        fs::write(
            dir.join(TUNNEL_LOG_NAME),
            "INF |  https://quemao.trycloudflare.com  |\nINF |  https://nuevo.trycloudflare.com  |\n",
        )
        .unwrap();
        let watchdog = Watchdog::new(
            config2,
            // The NEW url answers (the old one does not): only a url that
            // RESPONDS is published.
            Box::new(ProberMuertoEn {
                muertas: vec!["https://quemao.trycloudflare.com".to_string()],
            }),
            Box::new(FakeSystem::new(Vec::new())),
        );
        let decision = watchdog.run_once();
        assert_eq!(
            decision.new_url.as_deref(),
            Some("https://nuevo.trycloudflare.com")
        );
        assert_eq!(
            fs::read_to_string(dir.join(TUNNEL_URL_NAME))
                .unwrap()
                .trim(),
            "https://nuevo.trycloudflare.com",
            "the new URL must be published: otherwise the fleet stays blind"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------
    // THE JOURNAL
    // ---------------------------------------------------------------

    #[test]
    fn the_journal_is_one_json_line_per_decision() {
        let dir = temporal("journal");
        let watchdog = Watchdog::new(
            config_en(&dir),
            Box::new(FakeProber::new(TunnelState::Alive { code: 200 })),
            Box::new(FakeSystem::new(Vec::new())),
        );
        watchdog.run_once();
        watchdog.run_once();

        let journal = dir.join(JOURNAL_NAME);
        assert!(journal.is_file(), "the journal must exist");
        let texto = fs::read_to_string(&journal).unwrap();
        assert_eq!(texto.lines().count(), 2, "one line per decision");
        for linea in texto.lines() {
            assert!(!linea.is_empty());
            let valor: serde_json::Value = serde_json::from_str(linea).expect("valid JSON");
            assert_eq!(valor["event"], "watchdog-tunel");
            assert_eq!(valor["state"], "alive");
            assert_eq!(valor["action"], "none");
            assert_eq!(valor["http_code"].as_u64(), Some(200));
            assert_eq!(valor["consecutive_failures"].as_u64(), Some(0));
            assert_eq!(valor["threshold"].as_u64(), Some(3));
            assert_eq!(valor["dry_run"], false);
            let ts = valor["ts"].as_str().expect("the timestamp is a string");
            assert!(ts.ends_with('Z'), "the timestamp is UTC: {ts}");
            assert!(valor["detail"].as_str().is_some());
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_journal_line_has_no_newline_inside() {
        let decision = Decision {
            state: "dead".to_string(),
            url: Some("https://abc.trycloudflare.com".to_string()),
            http_code: Some(502),
            consecutive_failures: 3,
            threshold: 3,
            action: "relaunch".to_string(),
            cloudflared_pids: vec![1234],
            stopped_pids: vec![1234],
            new_pid: Some(4242),
            new_url: None,
            binary_sha16: Some("0123456789abcdef".to_string()),
            dry_run: false,
            detail: "the tunnel was dead\nwith two lines".to_string(),
        };
        let linea = JournalEntry::line(decision);
        assert_eq!(linea.lines().count(), 1, "one line, no newline inside");
        let valor: serde_json::Value = serde_json::from_str(&linea).unwrap();
        assert_eq!(valor["action"], "relaunch");
        assert_eq!(valor["stopped_pids"][0].as_i64(), Some(1234));
    }

    // ---------------------------------------------------------------
    // THE DRY RUN
    // ---------------------------------------------------------------

    #[test]
    fn the_dry_run_touches_nothing() {
        let dir = temporal("dry");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();
        fs::write(
            dir.join(TUNNEL_URL_NAME),
            "https://abc-def.trycloudflare.com\n",
        )
        .unwrap();
        // The counter says that two failures were already seen: the dry run
        // You reach the threshold and decide what it WOULD do.
        fs::write(dir.join(COUNTER_NAME), "{\"consecutive_failures\":2}\n").unwrap();

        let mut config = config_en(&dir);
        config.dry_run = true;
        config.url = None;
        let system = Arc::new(FakeSystem::new(vec![cloudflared(1234)]));
        let watchdog = Watchdog::new(
            config,
            // The public tunnel is DEAD but the local origin (the daemon)
            // answers: the hostname is burned => must relaunch.
            Box::new(ProberMuertoEn {
                muertas: vec!["https://abc-def.trycloudflare.com".to_string()],
            }),
            Box::new(system.clone()),
        );
        let decision = watchdog.run_once();

        assert_eq!(decision.action, "relaunch");
        assert_eq!(decision.consecutive_failures, 3);
        assert!(decision.dry_run);
        // Nothing was killed, nothing was started, nothing was written.
        assert!(system.senales().is_empty(), "the dry run sends no signal");
        assert!(system.arranques().is_empty(), "the dry run starts nothing");
        assert!(
            !dir.join(JOURNAL_NAME).exists(),
            "the dry run does not even write the journal"
        );
        assert_eq!(
            fs::read_to_string(dir.join(COUNTER_NAME)).unwrap(),
            "{\"consecutive_failures\":2}\n",
            "the dry run does not change the counter"
        );
        assert_eq!(
            fs::read_to_string(dir.join(TUNNEL_URL_NAME))
                .unwrap()
                .trim(),
            "https://abc-def.trycloudflare.com",
            "the dry run does not publish anything"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------
    // THE GUARDS
    // ---------------------------------------------------------------

    #[test]
    fn the_watchdog_never_kills_by_pattern() {
        // pkill -f kills the watchdog's own shell: it is FORBIDDEN.
        let codigo = solo_codigo(include_str!("lib.rs"));
        assert!(!codigo.contains("pkill"), "pkill is forbidden");
        assert!(!codigo.contains("kill -"), "kill -f is forbidden");
        // And it never starts a shell.
        assert!(
            !codigo.contains("Command::new(\"sh\")"),
            "no shell is ever started"
        );
    }

    #[test]
    fn a_url_that_does_not_answer_is_never_published() {
        // MEASURED (2026-12-07): the tunnel log may bring an OLD URL
        // (the last one another actor wrote).  If it were published without
        // check, the channel would announce a burned URL again.
        let dir = temporal("urlvieja");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();
        fs::write(
            dir.join(TUNNEL_URL_NAME),
            "https://actual.trycloudflare.com\n",
        )
        .unwrap();
        // The log shows a URL that does NOT respond (the old one).
        fs::write(
            dir.join(TUNNEL_LOG_NAME),
            "INF |  https://vieja.trycloudflare.com  |\n",
        )
        .unwrap();

        let mut config = config_en(&dir);
        config.failures = 1;
        config.url = Some("https://actual.trycloudflare.com".to_string());
        config.url_wait_s = 1;
        let watchdog = Watchdog::new(
            config,
            Box::new(ProberMuertoEn {
                // Neither the current URL nor the OLD URL in the log respond: the old one does not
                // can be published.
                muertas: vec![
                    "https://actual.trycloudflare.com".to_string(),
                    "https://vieja.trycloudflare.com".to_string(),
                ],
            }),
            Box::new(FakeSystem::new(Vec::new())),
        );
        let decision = watchdog.run_once();
        assert_eq!(decision.action, "relaunch");
        assert_eq!(
            decision.new_url, None,
            "una URL que no responde NO se publica: el canal no puede volver a anunciar una URL quemada"
        );
        // And the public URL file continues with what it had.
        assert_eq!(
            fs::read_to_string(dir.join(TUNNEL_URL_NAME))
                .unwrap()
                .trim(),
            "https://actual.trycloudflare.com"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    /// THE MOBILE CASE (2026-12-05, boss dump, NOT theory): the
    /// SHELL watchdog said
    ///   "watchdog: tunel MUERTO (HTTP 502) en https://...trycloudflare.com - load1=24"
    /// "watchdog: registered cloudflared is still alive: I'm not relaunching it"
    /// => it detected the dead tunnel and gave up: the phone was left
    /// WITHOUT A WAY IN forever (the only way in is the quick tunnel, and
    /// that only changes its URL when it is RELAUNCHED).
    ///
    /// Here: the tunnel gives 502 and the cloudflared is ALIVE => it is
    /// stopped BY PID (SIGTERM and then SIGKILL) and the new URL is
    /// PUBLISHED.
    #[test]
    fn the_mobile_case_tunnel_502_with_a_live_process_relaunches_and_publishes_the_new_url() {
        let dir = temporal("caso-movil");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();
        // The log of the tunnel with the URL that the relaunched cloudflared printed.
        fs::write(
            dir.join(TUNNEL_LOG_NAME),
            "INF |  https://nueva.trycloudflare.com  |\n",
        )
        .unwrap();

        let mut config = config_en(&dir);
        config.failures = 1;
        config.url = Some("https://quemao.trycloudflare.com".to_string());
        config.url_wait_s = 1;
        let system = Arc::new(FakeSystem::new(vec![cloudflared(1234)]));
        let watchdog = Watchdog::new(
            config,
            // The tunnel gives 502 (the mobile) and the new URL responds.
            Box::new(ProberMuertoEn {
                muertas: vec!["https://quemao.trycloudflare.com".to_string()],
            }),
            Box::new(system.clone()),
        );
        let decision = watchdog.run_once();

        // 1) The dead tunnel with the LIVE process => it is relaunched.
        assert_eq!(decision.state, "dead");
        assert_eq!(decision.action, "relaunch");
        // 2) The live cloudflared is STOPPED BY PID (never pkill -f) and logged.
        assert_eq!(decision.stopped_pids, vec![1234]);
        assert_eq!(system.senales(), vec![(1234, SIGTERM)]);
        // 3) A new one is started and the new URL is PUBLISHED: the door
        // mobile entry.
        assert_eq!(decision.new_pid, Some(4242));
        assert_eq!(
            decision.new_url.as_deref(),
            Some("https://nueva.trycloudflare.com")
        );
        assert_eq!(
            fs::read_to_string(dir.join(TUNNEL_URL_NAME))
                .unwrap()
                .trim(),
            "https://nueva.trycloudflare.com",
            "the new URL has to be published: otherwise the phone has no way in"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    /// MEASURED (2026-12-07): If the shell LEGACY watchdog is still alive, the
    /// native REMOVES it: if not, both relaunch the tunnel and the hostname
    /// changes every 60 s (fleet goes blind).
    #[test]
    fn el_nativo_retira_al_watchdog_legacy_de_shell() {
        let dir = temporal("legacy");
        let legacy = ProcessInfo {
            pid: 4321,
            starttime: 5432,
            state: 'S',
            argv: vec![
                "sh".to_string(),
                "/data/adb/megadaemon/tunnel-watchdog.sh".to_string(),
            ],
        };
        let system = Arc::new(FakeSystem::new(vec![legacy]));
        let watchdog = Watchdog::new(
            config_en(&dir),
            Box::new(FakeProber::new(TunnelState::Alive { code: 200 })),
            Box::new(system.clone()),
        );
        watchdog.run_once();
        assert_eq!(
            system.senales(),
            vec![(4321, SIGTERM)],
            "el legacy se para POR PID (SIGTERM primero, luego SIGKILL)"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// MEASURED (2026-12-07): if the local ORIGIN (the daemon) is not
    /// listening, relaunching cloudflared fixes nothing (it only changes the
    /// hostname and the fleet loses the URL) => cloudflared is NOT touched.
    #[test]
    fn if_the_local_origin_is_dead_the_cloudflared_is_left_alone() {
        let dir = temporal("origen");
        fs::write(dir.join("cloudflared"), b"binario falso").unwrap();
        let mut config = config_en(&dir);
        config.failures = 1;
        config.url = Some("https://quemao.trycloudflare.com".to_string());
        config.tunnel_target = "http://127.0.0.1:9090".to_string();
        config.url_wait_s = 0;
        let system = Arc::new(FakeSystem::new(vec![cloudflared(1234)]));
        let watchdog = Watchdog::new(
            config,
            // The public tunnel gives 502 and the local origin is dead.
            Box::new(ProberMuertoEn {
                muertas: vec![
                    "https://quemao.trycloudflare.com".to_string(),
                    "http://127.0.0.1:9090/health".to_string(),
                ],
            }),
            Box::new(system.clone()),
        );
        let decision = watchdog.run_once();
        assert!(
            system.senales().is_empty(),
            "el cloudflared NO se toca si el origen local no contesta: {:?}",
            system.senales()
        );
        assert_eq!(decision.new_pid, None, "no se arranca otro cloudflared");
        assert!(
            decision.detail.contains("local origin"),
            "el motivo queda en el journal: {}",
            decision.detail
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_latch_of_the_tunnel_is_taken_and_released() {
        let dir = temporal("cerrojo");
        let ruta = dir.join(".lock-cloudflared");
        let system = FakeSystem::new(Vec::new());

        assert_eq!(lock_toma(&ruta, &system), Toma::Tomado);
        // The file has our PID (the same format as the supervisor's).
        let texto = fs::read_to_string(&ruta).unwrap();
        assert!(
            texto.starts_with(&std::process::id().to_string()),
            "the latch has our PID: {texto}"
        );

        // Another actor finds it occupied.
        let otro = FakeSystem::new(Vec::new());
        assert_eq!(lock_toma(&ruta, &otro), Toma::Ocupado);

        // We release it, and only ours.
        assert!(lock_suelta(&ruta));
        assert!(!ruta.exists());
        assert!(!lock_suelta(&ruta), "it is not ours anymore");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_latch_with_a_pid_and_no_starttime_is_never_stolen() {
        let dir = temporal("cerrojo-desconocido");
        let ruta = dir.join(".lock-cloudflared");
        // A PID without a starttime: it cannot be known who holds it.
        fs::write(&ruta, format!("{} 0\n", std::process::id())).unwrap();
        let system = FakeSystem::new(Vec::new());
        assert_eq!(lock_toma(&ruta, &system), Toma::Desconocido);
        assert!(ruta.exists(), "an unknown latch is NOT touched");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_latch_with_junk_can_be_taken() {
        let dir = temporal("cerrojo-basura");
        let ruta = dir.join(".lock-cloudflared");
        fs::write(&ruta, "basura\n").unwrap();
        let system = FakeSystem::new(Vec::new());
        assert_eq!(lock_toma(&ruta, &system), Toma::Tomado);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_probe_does_not_start_any_process() {
        // MEASURED (2026-11-30): the shell probe forked a binary per probe.
        // The native probe only speaks HTTP.
        let codigo = solo_codigo(include_str!("lib.rs"));
        let inicio = codigo.find("impl Prober for HttpProber").unwrap();
        let cuerpo = &codigo[inicio..];
        let fin = cuerpo.find("\n}").unwrap();
        let cuerpo = &cuerpo[..fin];
        assert!(
            !cuerpo.contains("Command"),
            "the probe must not run anything"
        );
    }
}
