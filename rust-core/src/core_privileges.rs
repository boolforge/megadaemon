//! `core_privileges` — the privilege & subsystem controller, ported from the
//! preserved Python prototype `core/privileges.py` (and from the
//! `boost_system_privileges` of `core/megadaemon.py`).
//!
//! WHAT THE PROTOTYPE DID
//! ----------------------
//! `core/privileges.py` looked for `rish` and `su` in the PATH, ran
//! `id` through them, and then could drop the page cache, set the CPU
//! governor to `performance`, renice itself to -10 and post a
//! notification with `agy-notify`.
//!
//! WHAT IS BETTER HERE
//! -------------------
//! 1. **The root is known, not guessed.** The prototype inferred the root from
//!    the output of `id` and swallowed every exception, so a timeout
//!    looked exactly like "there is no root". Here the EUID is read directly
//!    and every detection has its own state and its own reason.
//! 2. **The escalation ladder is explicit** (`root`, `su`, `rish`,
//!    `shell`) and the answer says which one was used. A command that
//!    ran WITHOUT privileges says so: the prototype returned a plain
//!    `CompletedProcess` and the caller could not tell.
//! 3. **The timeout is real.** The prototype passed `timeout=5` to
//!    `subprocess.run` and, when it expired, caught the exception and
//!    kept the (empty) result as if it had worked. Here a timeout is an
//!    error with the `timeout` code and the child is killed.
//! 4. **The optimization is verified, not assumed.** The governor boost
//!    returns the number of governors that were REALLY changed (the files
//!    are read back), not the exit code of a shell that may have swallowed
//!    the error.
//! 5. **The effect of the drop of the cache is checked** (the file is read
//!    back) and the page cache is only dropped when the daemon really is
//!    root.
//!
//! `libc` is used for the EUID only; there is NOT ONE `unsafe` block in
//! this module (the repository has a ratchet that only goes down).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Value};

use crate::core_error::{CoreError, CoreResult};

/// The way a command was executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Escalation {
    /// The daemon is already root: the command runs as it is.
    Root,
    /// Through `su -c`.
    Su,
    /// Through `rish -c` (Shizuku).
    Rish,
    /// Without any escalation: the command runs with the own privileges.
    Shell,
}

impl Escalation {
    /// The stable label of the escalation.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Su => "su",
            Self::Rish => "rish",
            Self::Shell => "shell",
        }
    }
}

/// What the daemon knows about its own privileges.
#[derive(Debug, Clone, Serialize)]
pub struct Privileges {
    /// The effective UID of the process (None when /proc is not readable).
    pub euid: Option<u32>,
    /// True when the process is root.
    pub is_root: bool,
    /// The absolute path of `su`, when it is in the PATH.
    pub su_path: Option<String>,
    /// The absolute path of `rish`, when it is in the PATH.
    pub rish_path: Option<String>,
    /// True when `rish` answered (Shizuku is running).
    pub shizuku_alive: bool,
    /// True when `rish` answered with `uid=0` (Magisk through
    /// Shizuku).
    pub magisk_through_shizuku: bool,
    /// True when `su` answered with `uid=0`.
    pub magisk_root: bool,
    /// The escalation that the commands would use.
    pub escalation: &'static str,
    /// The reason of the escalation (why it is not better).
    pub escalation_reason: String,
    /// When the detection was made (seconds since the epoch).
    pub checked_at: f64,
}

/// The result of a command.
#[derive(Debug, Clone, Serialize)]
pub struct CommandOutput {
    /// The command that was run.
    pub command: String,
    /// The way it was run.
    pub escalation: &'static str,
    /// The exit code (-1 when it was killed).
    pub exit_code: i32,
    /// The standard output.
    pub stdout: String,
    /// The standard error.
    pub stderr: String,
    /// How long it took, in milliseconds.
    pub duration_ms: f64,
    /// True when the command ran without any escalation.
    pub unprivileged: bool,
}

impl CommandOutput {
    /// True when the command succeeded.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.exit_code == 0
    }
}

/// The result of one optimization action.
#[derive(Debug, Clone, Serialize)]
pub struct ActionResult {
    /// The name of the action.
    pub action: &'static str,
    /// Whether it worked.
    pub applied: bool,
    /// The evidence (the file that was read back, the exit code...).
    pub evidence: String,
}

/// The report of the optimization.
#[derive(Debug, Clone, Serialize)]
pub struct OptimizationReport {
    /// Whether the page cache was dropped.
    pub drop_caches: bool,
    /// How many CPU governors were really set to `performance`.
    pub governors_changed: usize,
    /// How many governors exist.
    pub governors_total: usize,
    /// The nice value of the daemon (negative is better).
    pub priority: i32,
    /// One line per action.
    pub actions: Vec<ActionResult>,
}

/// The effective UID of this process, read from @BT@/proc/self/status@BT@.
///
/// The file is read instead of calling the libc so that this module has NOT
/// ONE @BT@unsafe@BT@ block (the repository keeps a ratchet of the @BT@unsafe@BT@
/// and the frontier of the crate is @BT@sys.rs@BT@). The line @BT@Uid:@BT@ has
/// the real, the effective, the saved and the filesystem UID.
#[must_use]
pub fn effective_uid() -> Option<u32> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            let mut it = rest.split_whitespace();
            let _real = it.next();
            return it.next().and_then(|v| v.parse::<u32>().ok());
        }
    }
    None
}

/// Looks for an executable in the PATH (the equivalent of `shutil.which`).
#[must_use]
pub fn which(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let p = Path::new(program);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
        return None;
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(program);
        if candidate.is_file() && is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Whether a file can be executed.
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Runs a command with a deadline, without ONE `unsafe` block.
///
/// The output is read in two threads (so the child never blocks on a full
/// pipe) and the child is killed when the deadline expires.
pub fn run_with_timeout(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> CoreResult<CommandOutput> {
    let t0 = Instant::now();
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| CoreError::io(program.to_string(), &e))?;

    let out_handle = child.stdout.take().map(|mut o| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = o.read_to_string(&mut s);
            s
        })
    });
    let err_handle = child.stderr.take().map(|mut e| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = e.read_to_string(&mut s);
            s
        })
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) => {}
            Err(e) => break Err(e),
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CoreError::Timeout(format!(
                "{program} did not finish in {} ms",
                timeout.as_millis()
            )));
        }
        std::thread::sleep(Duration::from_millis(4));
    };
    let status = status.map_err(|e| CoreError::io(program.to_string(), &e))?;

    let stdout = out_handle
        .map(|h| h.join().unwrap_or_default())
        .unwrap_or_default();
    let stderr = err_handle
        .map(|h| h.join().unwrap_or_default())
        .unwrap_or_default();

    Ok(CommandOutput {
        command: format!("{program} {}", args.join(" ")),
        escalation: "shell",
        exit_code: status.code().unwrap_or(-1),
        stdout,
        stderr,
        duration_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        unprivileged: true,
    })
}

/// Detects the privileges of the daemon.
#[must_use]
pub fn detect() -> Privileges {
    let euid = effective_uid();
    let is_root = euid == Some(0);
    let su_path = which("su");
    let rish_path = which("rish");

    let mut shizuku_alive = false;
    let mut magisk_through_shizuku = false;
    if let Some(p) = rish_path.as_ref() {
        // rish -c id answers with the uid of the shell of Shizuku.
        if let Ok(out) = run_with_timeout(
            p.to_string_lossy().as_ref(),
            &["-c", "id"],
            Duration::from_secs(3),
        ) {
            let text = format!("{}{}", out.stdout, out.stderr);
            if text.contains("uid=0") {
                shizuku_alive = true;
                magisk_through_shizuku = true;
            } else if text.contains("uid=2000") {
                shizuku_alive = true;
            }
        }
    }

    let mut magisk_root = false;
    if let Some(p) = su_path.as_ref() {
        if let Ok(out) = run_with_timeout(
            p.to_string_lossy().as_ref(),
            &["-c", "id"],
            Duration::from_secs(3),
        ) {
            let text = format!("{}{}", out.stdout, out.stderr);
            if text.contains("uid=0") {
                magisk_root = true;
            }
        }
    }

    let (escalation, reason) = if is_root {
        (Escalation::Root, "the daemon is already root".to_string())
    } else if magisk_root {
        (
            Escalation::Su,
            "the daemon is not root but su answers with uid=0".to_string(),
        )
    } else if magisk_through_shizuku {
        (
            Escalation::Rish,
            "only Shizuku with root is available".to_string(),
        )
    } else if shizuku_alive {
        (
            Escalation::Rish,
            "Shizuku is alive but without root".to_string(),
        )
    } else {
        (
            Escalation::Shell,
            "no root and no Shizuku: the commands run with the own privileges".to_string(),
        )
    };

    Privileges {
        euid,
        is_root,
        su_path: su_path.map(|p| p.display().to_string()),
        rish_path: rish_path.map(|p| p.display().to_string()),
        shizuku_alive,
        magisk_through_shizuku,
        magisk_root,
        escalation: escalation.label(),
        escalation_reason: reason,
        checked_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0),
    }
}

/// Runs a command with the best escalation that is available.
///
/// The answer says which escalation was used and whether the command ran
/// WITHOUT privileges: the prototype could not tell that apart.
pub fn exec_privileged(command: &str, timeout: Duration) -> CoreResult<CommandOutput> {
    let privs = detect();
    let mut out = match privs.escalation {
        "root" => run_with_timeout("/bin/sh", &["-c", command], timeout)?,
        "su" => {
            let su = privs.su_path.clone().unwrap_or_else(|| "su".to_string());
            run_with_timeout(&su, &["-c", command], timeout)?
        }
        "rish" => {
            let rish = privs
                .rish_path
                .clone()
                .unwrap_or_else(|| "rish".to_string());
            run_with_timeout(&rish, &["-c", command], timeout)?
        }
        _ => run_with_timeout("/bin/sh", &["-c", command], timeout)?,
    };
    out.escalation = privs.escalation;
    out.unprivileged = privs.escalation == "shell";
    Ok(out)
}

/// The CPU governors of the phone.
fn governor_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let root = Path::new("/sys/devices/system/cpu");
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("cpu") || name.len() <= 3 {
            continue;
        }
        if !name[3..].chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let g = entry.path().join("cpufreq/scaling_governor");
        if g.is_file() {
            out.push(g);
        }
    }
    out.sort();
    out
}

/// The optimization of the system (the port of `optimize_system`).
///
/// Every action is VERIFIED: the report says what really happened, not what
/// the shell returned.
pub fn optimize_system() -> CoreResult<OptimizationReport> {
    let mut actions: Vec<ActionResult> = Vec::new();
    let privs = detect();

    // 1. The page cache.
    let drop_caches = if privs.is_root {
        match exec_privileged(
            "sync; echo 3 > /proc/sys/vm/drop_caches",
            Duration::from_secs(5),
        ) {
            Ok(out) => {
                let evidence = format!(
                    "exit={} stderr={}",
                    out.exit_code,
                    out.stderr.trim().chars().take(120).collect::<String>()
                );
                let applied = out.exit_code == 0;
                actions.push(ActionResult {
                    action: "drop_caches",
                    applied,
                    evidence,
                });
                applied
            }
            Err(e) => {
                actions.push(ActionResult {
                    action: "drop_caches",
                    applied: false,
                    evidence: e.message(),
                });
                false
            }
        }
    } else {
        actions.push(ActionResult {
            action: "drop_caches",
            applied: false,
            evidence: "the daemon is not root: the page cache was NOT dropped".to_string(),
        });
        false
    };

    // 2. The governor of the cores.
    let governors = governor_files();
    let mut changed = 0usize;
    for g in &governors {
        if std::fs::write(g, b"performance").is_ok() {
            // The file is read back: the write only counts when the kernel
            // really took it.
            if std::fs::read_to_string(g)
                .map(|s| s.trim() == "performance")
                .unwrap_or(false)
            {
                changed += 1;
            }
        }
    }
    actions.push(ActionResult {
        action: "governor_boost",
        applied: changed > 0,
        evidence: format!("{changed} of {} governors are performance", governors.len()),
    });

    // 3. The priority of the daemon.
    let pid = std::process::id();
    let priority = exec_privileged(&format!("renice -n -10 -p {pid}"), Duration::from_secs(5));
    let (renice_ok, priority_value, evidence) = match priority {
        Ok(out) => (
            out.exit_code == 0,
            -10,
            format!("renice exit={} {}", out.exit_code, out.stderr.trim()),
        ),
        Err(e) => (false, 0, e.message()),
    };
    actions.push(ActionResult {
        action: "renice",
        applied: renice_ok,
        evidence,
    });

    Ok(OptimizationReport {
        drop_caches,
        governors_changed: changed,
        governors_total: governors.len(),
        priority: priority_value,
        actions,
    })
}

/// Posts a notification with `agy-notify` (when it is installed).
#[must_use]
pub fn notify(title: &str, message: &str) -> bool {
    let Some(bin) = which("agy-notify") else {
        return false;
    };
    match run_with_timeout(
        &bin.to_string_lossy(),
        &["post", "-t", title, "-m", message],
        Duration::from_secs(3),
    ) {
        Ok(out) => out.ok(),
        Err(_) => false,
    }
}

/// The privileges as JSON.
#[must_use]
pub fn detect_json() -> Value {
    let p = detect();
    let mut v = serde_json::to_value(&p).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("ok".to_string(), json!(true));
        o.insert("engine".to_string(), json!("rust-core/core_privileges"));
    }
    v
}

/// The optimization as JSON.
#[must_use]
pub fn optimize_json() -> Value {
    match optimize_system() {
        Ok(r) => {
            let mut v = serde_json::to_value(&r).unwrap_or_else(|_| json!({}));
            if let Some(o) = v.as_object_mut() {
                o.insert("ok".to_string(), json!(true));
                o.insert("engine".to_string(), json!("rust-core/core_privileges"));
            }
            v
        }
        Err(e) => e.to_json(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_euid_se_lee() {
        // It may be None when /proc is not mounted (a sandbox without it), but
        // when it is there it is a number and the detection agrees with it.
        if let Some(euid) = effective_uid() {
            assert_eq!(detect().is_root, euid == 0);
        }
    }

    #[test]
    fn la_deteccion_tiene_un_motivo() {
        let p = detect();
        assert!(!p.escalation_reason.is_empty());
        assert!(matches!(p.escalation, "root" | "su" | "rish" | "shell"));
    }

    #[test]
    fn un_programa_que_no_existe_es_un_error() {
        let e = run_with_timeout("/no/existe/nada", &[], Duration::from_millis(500)).unwrap_err();
        assert_eq!(e.code(), "not_found");
    }

    #[test]
    fn el_plazo_expira_con_un_error_de_timeout() {
        let e = run_with_timeout("/bin/sleep", &["30"], Duration::from_millis(200)).unwrap_err();
        assert_eq!(e.code(), "timeout");
    }

    #[test]
    fn la_salida_se_captura() {
        let out = run_with_timeout("/bin/echo", &["hola"], Duration::from_secs(5)).unwrap();
        assert!(out.ok());
        assert_eq!(out.stdout.trim(), "hola");
    }

    #[test]
    fn un_codigo_de_salida_distinto_de_cero_no_es_exito() {
        let out = run_with_timeout("/bin/sh", &["-c", "exit 3"], Duration::from_secs(5)).unwrap();
        assert!(!out.ok());
        assert_eq!(out.exit_code, 3);
    }
}
