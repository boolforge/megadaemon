//! `sys` — the **`unsafe` BOUNDARY** of the native mobile runtime.
//!
//! THE RULE (chief directive, 2026-11-30)
//! -----------------------------------------
//! * **All** `unsafe` on this front lives **here** and **nowhere else**.
//! * The API of this module is **100% safe** on top: the other
//!   modules call normal functions and do not know there is `libc`
//!   underneath.
//! * The `unsafe` is **minimal**: three system calls, nothing more.
//! * Every function that needs it has its explicit `unsafe { }` block
//!   and its `# Safety` section with the invariants right next to it.
//!
//! THE THREE CALLS
//! -----------------
//! 1. [`localtime_r`] — the local time zone offset (so that the
//!    log outputs in local time, like the shell time).
//!    **Eliminated alternative**: reading `/etc/localtime` by hand (binary
//!    dependent on tzdata) or spawning `date` (one fork per log line).
//! 2. [`setsid`] — the detached child (the daemon and `cloudflared` must NOT
//!    die with the supervisor).
//!    **Eliminated alternative**: `setsid nohup sh -c …` (two extra processes
//!    and a command line with the command inside ⇒ the secret
//!    would end up in `/proc/*/cmdline`).
//! 3. [`killpg`] — killing the process **group** of the cycle command
//!    (toybox's `timeout` kills the process, not its grandchildren).
//!    **Eliminated alternative**: `timeout -k 10 …` (another binary) or killing
//!    only the child (left orphaned grandchildren ⇒ the backlog overlapped).

// This module is the ONLY exception to the parent's `#![deny(unsafe_code)]`:
// it is, precisely, the boundary.
#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![allow(clippy::missing_safety_doc)]

/// The local time zone offset (seconds) for a UNIX instant.
///
/// MEASURED (2026-11-30): the shell log came out in **local time**
/// (`date '+%Y-%m-%d %H:%M:%S'`) ⇒ we must preserve it: diagnostics
/// compare it with `dmesg` and with the user's screenshots.
///
/// Returns `0` if the system cannot provide the local time (⇒ UTC is used).
pub fn offset_local(epoch: i64) -> i64 {
    // SAFETY: `localtime_r` writes into `tm` (a valid `libc::tm` of
    // sufficient size) and returns a pointer to that same buffer or `NULL`
    // if it cannot convert. `epoch` fits in a 64-bit `time_t`
    // (Android and Linux x86_64/ARM64 are 64-bit) and the `tm` buffer
    // lives for the entire call.
    unsafe {
        let t: libc::time_t = epoch as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i64
    }
}

/// Prepare a command for your child to be their **own session leader**.
///
/// The child remains in its own process group and is **not** a child of the
/// supervisor ⇒ when the supervisor dies, the daemon and tunnel continue
/// alive (MEASURED 2026-11-23: the shell's `setsid nohup` did this).
///
/// It's safe: `setsid` only changes the session and group of the process that
/// calls; It does not touch memory nor can it fail fatally.
pub fn desensillar(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: `pre_exec` runs in the child, between `fork` and `exec`. The
    // function passed to it only calls `setsid`, which is
    // `async-signal-safe` (it does not allocate memory or acquire locks) ⇒ it is
    // valid at that point. If it were to return an error, `Command::spawn`
    // aborts the child with a clear error (`exec` is not run).
    unsafe {
        cmd.pre_exec(|| {
            setsid();
            Ok(())
        });
    }
}

/// `setsid`: The calling process becomes the leader of a new session.
///
/// # Safety
///
/// Should be called on a process that is **not** already the leader of a group of
/// processes (if it were, `setsid` returns `-1` and does nothing). Is
/// `async-signal-safe`.
unsafe fn setsid() {
    // SAFETY: The caller guarantees the context (see the documentation for
    // `desensillar`); `setsid` receives no pointers and does not touch memory.
    let _ = unsafe { libc::setsid() };
}

/// Sends a signal to a process (or to a **group** if `pgid` is negative).
///
/// Returns `true` if the signal was delivered (or if the process exists but cannot
/// be signaled: it cannot be distinguished, and the shell could not distinguish it
/// either).
pub fn kill_grupo(pgid: i32, sig: i32) -> bool {
    if pgid <= 0 {
        return false;
    }
    // SAFETY: `kill` with a negative PID sends the signal to the process
    // group `-pgid`. No pointers or memory are involved.
    unsafe { libc::kill(-pgid, sig) == 0 }
}

/// The free disk space (kB) of a path.
///
/// The shell did this with `df -k /storage/emulated/0 | awk 'NR==2 {print $4}'`
/// ⇒ **two forks** per supervisor turn. Here it is a single system
/// call (zero forks).
pub fn disco_libre_kb(ruta: &str) -> Option<i64> {
    let c = std::ffi::CString::new(ruta).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a valid `CString` (with its trailing NUL) alive during
    // the call; `st` is a properly aligned `libc::statvfs` of
    // sufficient size, and `statvfs` fills it completely if it returns 0.
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if rc != 0 {
        return None;
    }
    Some(st.f_bavail as i64 * st.f_frsize as i64 / 1024)
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_desfase_local_es_un_numero() {
        let o = offset_local(1_793_685_728);
        // The offset must be within the range of the real zones
        // (-12 h … +14 h).
        assert!(
            (-43_200..=50_400).contains(&o),
            "desfase local fuera de rango: {o}"
        );
    }

    #[test]
    fn kill_grupo_ignora_los_pgids_invalidos() {
        assert!(!kill_grupo(0, crate::procs::SIGKILL));
        assert!(!kill_grupo(-3, crate::procs::SIGKILL));
    }
}
