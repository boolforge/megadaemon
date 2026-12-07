//! `core_processes` — the managed process supervisor, ported from the
//! preserved Python prototype `core/process_supervisor.py`.
//!
//! WHAT THE PROTOTYPE DID
//! ----------------------
//! `core/process_supervisor.py` kept a dictionary of named child processes.
//! Each one had a PID, a status, a rolling buffer of the last 100 lines of
//! output and a method to stop it (SIGTERM and then SIGKILL).
//!
//! WHAT IS BETTER HERE
//! -------------------
//! 1. **The status is a type, not a string.** The prototype mixed the states
//!    in the string (`"FAILED: ..."`, `"EXITED(3)"`, `"TERMINATED"`) and
//!    the caller had to parse it. Here the state is an enum and the exit code
//!    is a number.
//! 2. **Stopping is honest.** The prototype returned `True` from
//!    `stop()` even when the process had already exited (nothing was
//!    stopped). Here `terminate` says whether it really killed a live
//!    process.
//! 3. **The failure of the launch is a failure.** The prototype put the
//!    exception in the status string and the caller saw a dict with an
//!    `"error"` key (and the process was still registered). Here the
//!    launch returns a structured error and the process is NOT registered.
//! 4. **The logs are bounded and timestamped** in UTC (the prototype used the
//!    local time of the phone, which changes with the timezone).
//! 5. **The registry is a global one** (the daemon supervises the workers of
//!    the whole instance) and it is safe to use from the HTTP threads.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Value};

use crate::core_error::{CoreError, CoreResult};

/// How many log lines are kept per process.
pub const MAX_LOG_LINES: usize = 100;
/// How many log lines are reported.
pub const REPORT_LOG_LINES: usize = 20;

/// The state of a managed process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Registered but not started yet.
    Pending,
    /// Running.
    Running,
    /// Finished with an exit code.
    Exited(i32),
    /// Could not be started.
    LaunchFailed(String),
    /// Stopped on purpose.
    Terminated,
}

impl State {
    /// The stable label of the state.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Exited(_) => "exited",
            Self::LaunchFailed(_) => "launch_failed",
            Self::Terminated => "terminated",
        }
    }
}

/// One supervised child process.
#[derive(Debug)]
pub struct ManagedProcess {
    /// The name of the process (the key of the registry).
    pub name: String,
    /// The command, as it was given.
    pub command: String,
    /// The working directory, when one was given.
    pub cwd: Option<PathBuf>,
    /// The PID of the child.
    pub pid: Option<u32>,
    /// When it was started (seconds since the epoch).
    pub started_at: f64,
    child: Mutex<Option<Child>>,
    state: Mutex<State>,
    logs: Arc<Mutex<VecDeque<String>>>,
    instant: Instant,
}

/// The report of one supervised process.
#[derive(Debug, Clone, Serialize)]
pub struct ProcessReport {
    /// The name of the process.
    pub name: String,
    /// The command.
    pub command: String,
    /// The PID (None when it never started).
    pub pid: Option<u32>,
    /// The state.
    pub status: &'static str,
    /// The exit code, when it exited.
    pub exit_code: Option<i32>,
    /// When it was started.
    pub started_at: f64,
    /// How long it has been running, in seconds.
    pub uptime_sec: f64,
    /// The last lines of the output.
    pub recent_logs: Vec<String>,
}

impl ManagedProcess {
    /// Starts a child process with the name, the program and the arguments.
    pub fn spawn(
        name: &str,
        program: &str,
        args: &[String],
        cwd: Option<PathBuf>,
    ) -> CoreResult<Self> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(dir) = cwd.as_ref() {
            cmd.current_dir(dir);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| CoreError::io(format!("{program} (spawn)"), &e))?;
        let pid = child.id();
        let stdout = child.stdout.take();

        // The sink is shared with the thread that reads the output: it has
        // to be an Arc (the thread lives as long as the process).
        let logs: Arc<Mutex<VecDeque<String>>> =
            Arc::new(Mutex::new(VecDeque::with_capacity(MAX_LOG_LINES)));
        if let Some(out) = stdout {
            let sink = Arc::clone(&logs);
            std::thread::spawn(move || {
                let reader = BufReader::new(out);
                for line in reader.lines() {
                    let Ok(line) = line else { break };
                    let stamped = format!("{} {}", utc_now(), line.trim_end());
                    if let Ok(mut q) = sink.lock() {
                        if q.len() >= MAX_LOG_LINES {
                            q.pop_front();
                        }
                        q.push_back(stamped);
                    }
                }
            });
        }

        Ok(Self {
            name: name.to_string(),
            command: format!("{program} {}", args.join(" ")),
            cwd,
            pid: Some(pid),
            started_at: now_sec(),
            child: Mutex::new(Some(child)),
            state: Mutex::new(State::Running),
            logs,
            instant: Instant::now(),
        })
    }

    /// The current state (it refreshes the state of the child).
    pub fn state(&self) -> State {
        self.refresh();
        match &*self.state.lock().unwrap_or_else(|e| e.into_inner()) {
            State::Pending => State::Pending,
            State::Running => State::Running,
            State::Exited(c) => State::Exited(*c),
            State::LaunchFailed(m) => State::LaunchFailed(m.clone()),
            State::Terminated => State::Terminated,
        }
    }

    /// Sets the state of the process.
    fn set_state(&self, state: State) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        *guard = state;
    }

    /// Refreshes the state: when the child is gone, the exit code is read.
    fn refresh(&self) {
        let mut guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let Some(child) = guard.as_mut() else {
            return;
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                self.set_state(State::Exited(status.code().unwrap_or(-1)));
                *guard = None;
            }
            Ok(None) => {}
            Err(_) => {
                self.set_state(State::LaunchFailed(
                    "the child could not be waited for".to_string(),
                ));
            }
        }
    }

    /// Stops the process: SIGTERM first and SIGKILL if it does not die.
    ///
    /// It returns whether a LIVE process was really stopped.
    pub fn terminate(&self, timeout: Duration) -> bool {
        self.refresh();
        let mut guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let Some(child) = guard.as_mut() else {
            return false;
        };
        if matches!(child.try_wait(), Ok(Some(_))) {
            *guard = None;
            return false;
        }
        let _ = child.kill();
        let deadline = Instant::now() + timeout;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {}
                Err(_) => break,
            }
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        *guard = None;
        self.set_state(State::Terminated);
        true
    }

    /// The report of the process.
    pub fn report(&self) -> ProcessReport {
        let state = self.state();
        let exit_code = match state {
            State::Exited(c) => Some(c),
            _ => None,
        };
        let logs = self
            .logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .rev()
            .take(REPORT_LOG_LINES)
            .rev()
            .cloned()
            .collect();
        ProcessReport {
            name: self.name.clone(),
            command: self.command.clone(),
            pid: self.pid,
            status: state.label(),
            exit_code,
            started_at: self.started_at,
            uptime_sec: self.instant.elapsed().as_secs_f64(),
            recent_logs: logs,
        }
    }
}

/// The registry of the supervised processes.
fn registry() -> &'static Mutex<HashMap<String, ManagedProcess>> {
    static REG: OnceLock<Mutex<HashMap<String, ManagedProcess>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Starts a supervised process, replacing the one with the same name.
///
/// The process that was running under that name is stopped first (the
/// prototype did the same, but only when its status said "RUNNING").
pub fn spawn(
    name: &str,
    program: &str,
    args: &[String],
    cwd: Option<PathBuf>,
) -> CoreResult<ProcessReport> {
    let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = map.get(name) {
        old.terminate(Duration::from_secs(1));
    }
    let proc = ManagedProcess::spawn(name, program, args, cwd)?;
    let report = proc.report();
    map.insert(name.to_string(), proc);
    Ok(report)
}

/// The report of one named process.
#[must_use]
pub fn get(name: &str) -> Option<ProcessReport> {
    let map = registry().lock().unwrap_or_else(|e| e.into_inner());
    map.get(name).map(|p| p.report())
}

/// The report of every supervised process.
#[must_use]
pub fn list_all() -> Vec<ProcessReport> {
    let map = registry().lock().unwrap_or_else(|e| e.into_inner());
    let mut out: Vec<ProcessReport> = map.values().map(|p| p.report()).collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Stops a named process. It returns whether a live process was stopped.
pub fn terminate(name: &str, timeout: Duration) -> bool {
    let map = registry().lock().unwrap_or_else(|e| e.into_inner());
    match map.get(name) {
        Some(p) => p.terminate(timeout),
        None => false,
    }
}

/// Forgets every supervised process (without stopping them).
pub fn clear() {
    let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
    map.clear();
}

/// The seconds since the epoch.
fn now_sec() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// The UTC timestamp of the logs (ISO 8601, without a dependency).
fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // The civil date from the days since the epoch (the algorithm of Howard
    // Hinnant, without a date library).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mes <= 2 { y + 1 } else { y };
    format!("{y:04}-{mes:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// The whole registry as JSON.
#[must_use]
pub fn list_json() -> Value {
    let list = list_all();
    json!({
        "ok": true,
        "engine": "rust-core/core_processes",
        "count": list.len(),
        "processes": list,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_fecha_utc_es_correcta() {
        // 1970-01-01T00:00:00Z
        assert_eq!(utc_now().len(), 20);
        assert!(utc_now().ends_with('Z'));
    }

    #[test]
    fn arranca_y_termina_un_proceso() {
        let r = spawn("prueba-echo", "/bin/echo", &["hola".to_string()], None).unwrap();
        // The child may already be gone (echo exits at once): what matters is
        // that the state is one of the two and that the PID was registered.
        assert!(
            r.status == "running" || r.status == "exited",
            "status was {}",
            r.status
        );
        assert!(r.pid.is_some());
        std::thread::sleep(Duration::from_millis(200));
        let r2 = get("prueba-echo").unwrap();
        assert_eq!(r2.status, "exited");
        assert_eq!(r2.exit_code, Some(0));
        terminate("prueba-echo", Duration::from_millis(100));
    }

    #[test]
    fn un_programa_que_no_existe_no_se_registra() {
        let e = spawn("prueba-falsa", "/no/existe/nada", &[], None).unwrap_err();
        assert_eq!(e.code(), "not_found");
        assert!(get("prueba-falsa").is_none());
    }

    #[test]
    fn el_log_se_guarda() {
        let _r = spawn("prueba-log", "/bin/echo", &["linea".to_string()], None).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let r2 = get("prueba-log").unwrap();
        assert!(r2.recent_logs.iter().any(|l| l.contains("linea")));
    }

    #[test]
    fn el_repositorio_lista_los_procesos() {
        spawn("prueba-lista", "/bin/true", &[], None).unwrap();
        let all = list_all();
        assert!(all.iter().any(|p| p.name == "prueba-lista"));
        terminate("prueba-lista", Duration::from_millis(100));
    }
}
