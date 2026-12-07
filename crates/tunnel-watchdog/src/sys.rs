//! `sys` - THE FRONTIER OF `unsafe`.
//!
//! WHY THIS MODULE EXISTS
//! -----------------------
//! The rule of the repo is that ALL the `unsafe` of a crate lives in its
//! frontier (`sys.rs`) and nowhere else.  The public API of this module is
//! 100 % safe: the caller cannot get it wrong.
//!
//! MEASURED (2026-12-07): the gate of `unsafe` of the CI failed because
//! `lib.rs` had 2 points of `unsafe` outside the frontier (the `kill` of
//! the signal and the `setsid` of the new session).  They moved here and
//! `lib.rs` is clean again.
//!
//! WHAT CANNOT BE DELETED (and why)
//! --------------------------------
//! * `kill`: the signals are the API of the kernel.
//! * `setsid`: the tunnel has to live in its own session so it survives
//!   the watchdog.  It is called between `fork` and `exec`, so it has to be
//!   async-signal-safe: it takes no pointer and it does not allocate.

use std::process::Command;

/// Sends a signal to a PID.
///
/// Returns `true` when the signal was delivered.  A PID of 0 or less is
/// refused: `kill(0, sig)` would signal the whole process group.
pub fn kill(pid: i32, sig: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: `kill` takes two integers, it does not touch pointers, it does
    // not allocate and it does not keep any state between calls.  A positive
    // PID signals exactly that process.
    unsafe { libc::kill(pid, sig) == 0 }
}

/// Puts the child in its own session, so it survives the watchdog.
pub fn detach_session(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: `pre_exec` runs in the child between `fork` and `exec`.  The
    // closure only calls `setsid`, which is async-signal-safe (it takes no
    // pointer and it does not allocate).
    unsafe {
        cmd.pre_exec(|| {
            // `setsid` takes no pointers and does not allocate.
            let _ = libc::setsid();
            Ok(())
        });
    }
}
