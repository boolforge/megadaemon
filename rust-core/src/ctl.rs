//! MegaDaemon v15 control plane: `ctl` (`pause`/`resume`/`stop`/`status`),
//! `PAUSED` sentinel management, `waitpid()` circuit breaker with exponential
//! backoff, subprocess-isolated hardware probing (`probe-hw`), and zero-fork
//! free-disk guard.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Default MegaDaemon runtime prefix on Android.
pub const DEFAULT_PREFIX: &str = "/data/adb/megadaemon";
/// Sentinel filename that prevents supervisor/boot scripts from starting the daemon.
pub const PAUSED_SENTINEL: &str = "PAUSED";
/// Minimum free disk space (MiB) required before writing non-essential artifacts.
pub const DEFAULT_MIN_FREE_DISK_MIB: u64 = 512;
/// Exponential backoff schedule in seconds (`2s -> 5s -> 15s -> 60s`).
pub const BACKOFF_SECS: [u64; 4] = [2, 5, 15, 60];

/// Resolve the active MegaDaemon prefix from `MEGADAEMON_PREFIX` or [`DEFAULT_PREFIX`].
pub fn default_prefix() -> PathBuf {
    match std::env::var("MEGADAEMON_PREFIX") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v.trim()),
        _ => PathBuf::from(DEFAULT_PREFIX),
    }
}

/// Path to the `PAUSED` sentinel file inside `prefix`.
pub fn sentinel_path(prefix: &Path) -> PathBuf {
    prefix.join(PAUSED_SENTINEL)
}

/// Returns `true` if the `PAUSED` sentinel exists inside `prefix`.
pub fn is_paused(prefix: &Path) -> bool {
    sentinel_path(prefix).exists()
}

/// Runtime status snapshot returned by `megadaemon-core ctl status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CtlStatus {
    /// Active runtime prefix directory.
    pub prefix: String,
    /// Whether the `PAUSED` sentinel file is present.
    pub paused: bool,
    /// Recorded supervisor PID, if any.
    pub supervisor_pid: Option<i32>,
    /// Whether the recorded supervisor PID is alive.
    pub supervisor_alive: bool,
    /// Recorded daemon PID, if any.
    pub daemon_pid: Option<i32>,
    /// Whether the recorded daemon PID is alive.
    pub daemon_alive: bool,
    /// Free disk space (MiB) on `prefix`, if measurable.
    pub free_disk_mib: Option<u64>,
}

/// Result of a `pause`, `resume`, or `stop` control action.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CtlReport {
    /// Whether the control operation succeeded.
    pub ok: bool,
    /// Executed action name (`pause`, `resume`, `stop`).
    pub action: String,
    /// PIDs that were signaled during the action.
    pub signaled_pids: Vec<i32>,
    /// Resulting status snapshot.
    pub status: CtlStatus,
}

fn read_pid_file(path: &Path) -> Option<i32> {
    let raw = fs::read_to_string(path).ok()?;
    let pid: i32 = raw.trim().parse().ok()?;
    if pid > 1 { Some(pid) } else { None }
}

/// Returns `true` if `pid` exists (signal 0 probe, zero forks).
#[cfg(unix)]
pub fn pid_alive(pid: i32) -> bool {
    if pid <= 1 {
        return false;
    }
    crate::sys::proceso_vivo(pid)
}

/// Fallback for non-Unix targets.
#[cfg(not(unix))]
pub fn pid_alive(_pid: i32) -> bool {
    false
}

/// Send `SIGTERM` then `SIGKILL` to `pid` and its process group (`-pid`).
#[cfg(unix)]
fn terminate_pid_tree(pid: i32) -> bool {
    if pid <= 1 || pid == std::process::id() as i32 {
        return false;
    }
    if !pid_alive(pid) {
        return false;
    }
    crate::sys::enviar_senal(-pid, crate::procs::SIGTERM);
    crate::sys::enviar_senal(pid, crate::procs::SIGTERM);
    let deadline = Instant::now() + Duration::from_millis(600);
    while Instant::now() < deadline {
        if !pid_alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    if pid_alive(pid) {
        crate::sys::matar_grupo(pid);
    }
    true
}

#[cfg(not(unix))]
fn terminate_pid_tree(_pid: i32) -> bool {
    false
}

/// Inspect current supervisor/daemon/sentinel status under `prefix`.
pub fn status(prefix: &Path) -> CtlStatus {
    let sup_pid = read_pid_file(&prefix.join("supervisor.pid"));
    let dmn_pid = read_pid_file(&prefix.join("daemon.pid"));
    CtlStatus {
        prefix: prefix.display().to_string(),
        paused: is_paused(prefix),
        supervisor_pid: sup_pid,
        supervisor_alive: sup_pid.map(pid_alive).unwrap_or(false),
        daemon_pid: dmn_pid,
        daemon_alive: dmn_pid.map(pid_alive).unwrap_or(false),
        free_disk_mib: free_disk_mib(prefix),
    }
}

/// Write the `PAUSED` sentinel atomically and terminate supervisor + daemon cleanly.
pub fn pause(prefix: &Path) -> Result<CtlReport, String> {
    fs::create_dir_all(prefix).map_err(|e| format!("create prefix {}: {e}", prefix.display()))?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let tmp = prefix.join(format!(".{PAUSED_SENTINEL}.tmp.{}", std::process::id()));
    fs::write(&tmp, format!("paused_at={ts}\n"))
        .map_err(|e| format!("write sentinel tmp: {e}"))?;
    fs::rename(&tmp, sentinel_path(prefix))
        .map_err(|e| format!("rename sentinel: {e}"))?;
    let signaled = stop_recorded_pids(prefix);
    Ok(CtlReport {
        ok: true,
        action: "pause".to_string(),
        signaled_pids: signaled,
        status: status(prefix),
    })
}

/// Remove the `PAUSED` sentinel so the supervisor/boot launcher may start again.
pub fn resume(prefix: &Path) -> Result<CtlReport, String> {
    let p = sentinel_path(prefix);
    if p.exists() {
        fs::remove_file(&p).map_err(|e| format!("remove sentinel {}: {e}", p.display()))?;
    }
    Ok(CtlReport {
        ok: true,
        action: "resume".to_string(),
        signaled_pids: Vec::new(),
        status: status(prefix),
    })
}

/// Stop supervisor and daemon without creating the `PAUSED` sentinel.
pub fn stop(prefix: &Path) -> Result<CtlReport, String> {
    let signaled = stop_recorded_pids(prefix);
    Ok(CtlReport {
        ok: true,
        action: "stop".to_string(),
        signaled_pids: signaled,
        status: status(prefix),
    })
}

fn stop_recorded_pids(prefix: &Path) -> Vec<i32> {
    let mut signaled = Vec::new();
    for name in ["supervisor.pid", "keeper.pid", "daemon.pid"] {
        let p = prefix.join(name);
        if let Some(pid) = read_pid_file(&p) {
            if terminate_pid_tree(pid) {
                signaled.push(pid);
            }
            fs::remove_file(&p).ok();
        }
    }
    signaled
}

/// Free disk space in MiB for the filesystem containing `path` (zero forks).
#[cfg(unix)]
pub fn free_disk_mib(path: &Path) -> Option<u64> {
    let target = if path.exists() {
        path
    } else {
        path.parent().unwrap_or_else(|| Path::new("/"))
    };
    crate::sys::espacio_libre(target)
        .ok()
        .map(|bytes| bytes / (1024 * 1024))
}

/// Fallback for non-Unix targets.
#[cfg(not(unix))]
pub fn free_disk_mib(_path: &Path) -> Option<u64> {
    None
}

/// Returns `true` if the filesystem containing `path` has at least `min_mib` free.
pub fn has_min_free_disk_mib(path: &Path, min_mib: u64) -> bool {
    free_disk_mib(path).map(|m| m >= min_mib).unwrap_or(true)
}

/// Circuit breaker state for the `waitpid()` supervisor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CircuitState {
    /// Normal operation: restarts allowed with exponential backoff.
    Closed,
    /// Tripped: too many crashes or consecutive fatal signals; restarts halted.
    Tripped,
}

/// `waitpid()` supervisor circuit breaker with exponential backoff (`2s -> 5s -> 15s -> 60s`).
///
/// Trips after `max_crashes` within `window_secs` (default: 5 in 180 s) OR
/// `max_consecutive_fatal` fatal signals in a row (default: 3).
#[derive(Debug, Clone)]
pub struct CircuitBreaker {
    max_crashes: usize,
    window: Duration,
    max_consecutive_fatal: usize,
    crash_times: VecDeque<Instant>,
    consecutive_fatal: usize,
    backoff_idx: usize,
    state: CircuitState,
}

impl Default for CircuitBreaker {
    fn default() -> Self {
        Self::new(5, Duration::from_secs(180), 3)
    }
}

impl CircuitBreaker {
    /// Create a circuit breaker with custom thresholds.
    pub fn new(max_crashes: usize, window: Duration, max_consecutive_fatal: usize) -> Self {
        Self {
            max_crashes: max_crashes.max(1),
            window,
            max_consecutive_fatal: max_consecutive_fatal.max(1),
            crash_times: VecDeque::new(),
            consecutive_fatal: 0,
            backoff_idx: 0,
            state: CircuitState::Closed,
        }
    }

    /// Current circuit state.
    pub fn state(&self) -> CircuitState {
        self.state
    }

    /// Returns `true` if `sig` is a fatal memory/abort signal (`SIGSEGV`, `SIGABRT`, `SIGBUS`, `SIGILL`, `SIGFPE`).
    pub fn is_fatal_signal(sig: i32) -> bool {
        matches!(sig, 4 | 6 | 7 | 8 | 11)
    }

    /// Record a child exit at `now`, returning the next backoff duration or `None` if tripped.
    pub fn record_exit(&mut self, now: Instant, uptime: Duration, signal: Option<i32>) -> Option<Duration> {
        if uptime >= Duration::from_secs(60) {
            self.backoff_idx = 0;
            self.consecutive_fatal = 0;
        }
        while let Some(&front) = self.crash_times.front() {
            if now.saturating_duration_since(front) > self.window {
                self.crash_times.pop_front();
            } else {
                break;
            }
        }
        self.crash_times.push_back(now);
        if signal.map(Self::is_fatal_signal).unwrap_or(false) {
            self.consecutive_fatal += 1;
        } else {
            self.consecutive_fatal = 0;
        }

        if self.crash_times.len() >= self.max_crashes
            || self.consecutive_fatal >= self.max_consecutive_fatal
        {
            self.state = CircuitState::Tripped;
            return None;
        }
        let secs = BACKOFF_SECS[self.backoff_idx.min(BACKOFF_SECS.len() - 1)];
        self.backoff_idx = (self.backoff_idx + 1).min(BACKOFF_SECS.len() - 1);
        Some(Duration::from_secs(secs))
    }
}

/// Run a subcommand of THIS binary in an ephemeral child process and parse its
/// JSON output.
///
/// MEASURED (2026-12-11, the phone): the Android HAL/NPU/NNAPI/OpenCL probes
/// have to run in a child process.  A library that owns `libhwbinder.so`
/// starts `HwBinder:<pid>_` threads inside the process that loads it, and the
/// daemon mapped ~350 MB and died with `SIGSEGV` when that library was
/// unloaded.  In a child the crash (if any) kills the child, not the daemon,
/// and the memory is reclaimed when the child exits.
///
/// The child is killed when it exceeds the timeout, so a probe that hangs on a
/// HAL call cannot take the daemon down with it.
pub fn ejecutar_json_aislado(args: &[&str], timeout_secs: u64) -> Result<Value, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn {args:?}: {e}"))?;

    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let out = child
                    .wait_with_output()
                    .map_err(|e| format!("read {args:?} output: {e}"))?;
                let txt = String::from_utf8_lossy(&out.stdout);
                return serde_json::from_str(txt.trim())
                    .map_err(|e| format!("invalid {args:?} json: {e}"));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    child.kill().ok();
                    child.wait().ok();
                    return Err(format!("{args:?} timed out after {timeout_secs}s"));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                child.kill().ok();
                return Err(format!("wait {args:?}: {e}"));
            }
        }
    }
}

/// Execute hardware probing inside an isolated short-lived subprocess (`probe-hw --json`)
/// with a hard timeout so `cockpit` never loads Android HAL/NNAPI `.so` libraries in-process.
pub fn probe_hw_isolated(timeout_secs: u64) -> Result<Value, String> {
    ejecutar_json_aislado(&["probe-hw", "--json"], timeout_secs)
}

/// Collect lightweight hardware facts (intended to run inside the isolated `probe-hw` subprocess).
pub fn run_probe_hw_json() -> Value {
    let prefix = default_prefix();
    let nnapi_paths = [
        "/apex/com.android.neuralnetworks/lib64/libneuralnetworks.so",
        "/system/lib64/libneuralnetworks.so",
    ];
    let nnapi_present = nnapi_paths.iter().any(|p| Path::new(p).exists());
    let vertex10_present = Path::new("/dev/vertex10").exists();
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let bat_temp_c = fs::read_to_string("/sys/class/power_supply/battery/temp")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|v| {
            if v > 1000.0 {
                v / 1000.0
            } else if v > 100.0 {
                v / 10.0
            } else {
                v
            }
        });
    json!({
        "ok": true,
        "isolated_subprocess": true,
        "cpus": cpus,
        "nnapi_so_present": nnapi_present,
        "vertex10_present": vertex10_present,
        "battery_temp_c": bat_temp_c,
        "free_disk_mib": free_disk_mib(&prefix),
        "disk_guard_ok": has_min_free_disk_mib(&prefix, DEFAULT_MIN_FREE_DISK_MIB),
    })
}

/// Dispatch CLI `megadaemon-core ctl <pause|resume|stop|status>` and return exit code.
pub fn run_cli(args: &[String]) -> i32 {
    let action = args.first().map(|s| s.as_str()).unwrap_or("status");
    let prefix = default_prefix();
    let out: Result<Value, String> = match action {
        "pause" => pause(&prefix).map(|r| serde_json::to_value(r).unwrap_or(Value::Null)),
        "resume" => resume(&prefix).map(|r| serde_json::to_value(r).unwrap_or(Value::Null)),
        "stop" => stop(&prefix).map(|r| serde_json::to_value(r).unwrap_or(Value::Null)),
        "status" => Ok(serde_json::to_value(status(&prefix)).unwrap_or(Value::Null)),
        other => Err(format!(
            "unknown ctl action '{other}' (expected: pause | resume | stop | status)"
        )),
    };
    match out {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            0
        }
        Err(e) => {
            eprintln!("ctl error: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_and_resume_manage_sentinel_cleanly() {
        let dir = std::env::temp_dir().join(format!("md_ctl_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        assert!(!is_paused(&dir));
        let p = pause(&dir).unwrap();
        assert!(p.ok);
        assert!(p.status.paused);
        assert!(is_paused(&dir));

        let r = resume(&dir).unwrap();
        assert!(r.ok);
        assert!(!r.status.paused);
        assert!(!is_paused(&dir));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn circuit_breaker_backs_off_and_trips_on_3_fatal_signals() {
        let mut cb = CircuitBreaker::default();
        let t0 = Instant::now();
        assert_eq!(cb.record_exit(t0, Duration::from_secs(5), Some(11)), Some(Duration::from_secs(2)));
        assert_eq!(cb.state(), CircuitState::Closed);
        assert_eq!(cb.record_exit(t0 + Duration::from_secs(10), Duration::from_secs(5), Some(11)), Some(Duration::from_secs(5)));
        assert_eq!(cb.state(), CircuitState::Closed);
        assert_eq!(cb.record_exit(t0 + Duration::from_secs(20), Duration::from_secs(5), Some(11)), None);
        assert_eq!(cb.state(), CircuitState::Tripped);
    }

    #[test]
    fn circuit_breaker_trips_on_5_crashes_in_180s() {
        let mut cb = CircuitBreaker::default();
        let t0 = Instant::now();
        let expected = [2, 5, 15, 60];
        for (i, secs) in expected.iter().enumerate() {
            assert_eq!(
                cb.record_exit(t0 + Duration::from_secs((i as u64) * 10), Duration::from_secs(3), None),
                Some(Duration::from_secs(*secs))
            );
        }
        assert_eq!(
            cb.record_exit(t0 + Duration::from_secs(50), Duration::from_secs(3), None),
            None
        );
        assert_eq!(cb.state(), CircuitState::Tripped);
    }

    #[test]
    fn probe_hw_json_returns_valid_object() {
        let v = run_probe_hw_json();
        assert_eq!(v["ok"], json!(true));
        assert_eq!(v["isolated_subprocess"], json!(true));
        assert!(v["cpus"].as_u64().unwrap_or(0) >= 1);
    }

    #[test]
    fn pid_alive_rejects_invalid_and_detects_self() {
        assert!(!pid_alive(-1));
        assert!(!pid_alive(0));
        assert!(!pid_alive(1));
        #[cfg(unix)]
        {
            let self_pid = std::process::id() as i32;
            if self_pid > 1 {
                assert!(pid_alive(self_pid));
            }
        }
    }

    #[test]
    fn free_disk_mib_resolves_existing_and_parent_paths() {
        #[cfg(unix)]
        {
            let tmp = std::env::temp_dir();
            assert!(free_disk_mib(&tmp).is_some());
            assert!(free_disk_mib(&tmp.join("nonexistent_ctl_probe_child")).is_some());
        }
    }
}
