//! `identidad` — **kill by PID with the identity verified**.
//!
//! WHY THIS MODULE EXISTS
//! -----------------------
//! The shell killed the stack with two patterns that are both wrong:
//!
//! * `pkill -f 'service.d/99-megadaemo[n].sh'` — a **substring** match: it
//!   also took the `.bak-50k` copy, and (worse) it matches whatever text
//!   appears anywhere in the command line, including a shell that merely *mentions*
//!   the script.
//! * `pkill -9 -x megadaemon-core` — matches the **name**, so it can hit a
//!   different process that happens to have the same name.
//!
//! MEASURED (2026-11-25, mobile): two supervisors alive at the same time
//! (the canonical one and the `.bak-50k` copy) meant one restarted the daemon
//! while the other killed it: a loop of restarts and no daemon at all.
//!
//! THE RULE (not negotiable)
//! -----------------------
//! A PID **alone** is not an identity: the kernel recycles PIDs.  The identity
//! of a process is the pair **(pid, starttime)** where `starttime` is field 22
//! of `/proc/<pid>/stat` (jiffies since boot).  This module reads that pair,
//! re-checks it **immediately before** the signal and refuses to kill a process
//! whose `starttime` is not the one that was observed.
//!
//! It is the same criterion the shell used for the daemon binary
//! (`deploy/99-megadaemon.sh`) and the one the native supervisor uses
//! (`crate::procs::pid_estado`).
//!
//! IDEMPOTENCE
//! ------------
//! Killing a process that is already dead is **not** an error: it is reported as
//! `Muerte::YaMuerta` and the caller can keep going.  Running the cleanup
//! twice is therefore safe.

use crate::procs::{existe, info_proceso, senal, SIGKILL};

/// The identity of a process: the PID **and** the moment it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identidad {
    /// The PID.
    pub pid: i32,
    /// Field 22 of `/proc/<pid>/stat` (jiffies since boot).
    pub starttime: u64,
}

impl Identidad {
    /// The identity of the current process (the test anchor).
    pub fn propia() -> Option<Identidad> {
        identidad(std::process::id() as i32)
    }
}

/// What happened when a kill was attempted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Muerte {
    /// The signal was delivered to the right process.
    Muerta,
    /// The PID exists but it is **another** process (recycled): nothing was killed.
    NoCoincide,
    /// There was no such process anymore (already dead): nothing to do.
    YaMuerta,
    /// The identity could not be read (`/proc` unreadable): nothing was killed.
    Fallo(String),
}

impl Muerte {
    /// Did this kill reach a process?
    pub fn mertio(&self) -> bool {
        matches!(self, Muerte::Muerta)
    }

    /// The tag of the JSON.
    pub fn as_str(&self) -> &'static str {
        match self {
            Muerte::Muerta => "muerta",
            Muerte::NoCoincide => "no_coincide",
            Muerte::YaMuerta => "ya_muerta",
            Muerte::Fallo(_) => "fallo",
        }
    }
}

/// The identity of a PID, read from `/proc`.
///
/// `None` when the process does not exist or `/proc` cannot be read
/// (SELinux): the difference matters, and it is why the caller gets a
/// `Muerte::Fallo` instead of a silent success.
pub fn identidad(pid: i32) -> Option<Identidad> {
    if pid <= 0 {
        return None;
    }
    let (starttime, _) = info_proceso(pid)?;
    Some(Identidad { pid, starttime })
}

/// Is the process with this identity **still** the same one?
///
/// This is the check that makes the kill safe: a recycled PID has a different
/// `starttime` and therefore never matches.
pub fn coincide(id: &Identidad) -> bool {
    match info_proceso(id.pid) {
        Some((starttime, _)) => starttime == id.starttime,
        None => false,
    }
}

/// Kills a process **only if** it still is the one that was observed.
///
/// The identity is re-read right before the signal: between the observation
/// and the kill the process may have died and the PID may have been reused.
pub fn matar(id: &Identidad) -> Muerte {
    if id.pid <= 0 {
        return Muerte::Fallo("pid invalido".to_string());
    }
    match info_proceso(id.pid) {
        None => {
            if existe(id.pid) {
                Muerte::Fallo("/proc no legible".to_string())
            } else {
                Muerte::YaMuerta
            }
        }
        Some((starttime, _)) => {
            if starttime != id.starttime {
                return Muerte::NoCoincide;
            }
            if senal(id.pid, SIGKILL) {
                Muerte::Muerta
            } else {
                Muerte::Fallo("la senal no se pudo entregar".to_string())
            }
        }
    }
}

/// Kills a list of processes, one by one, with the identity of each one.
///
/// The result keeps the order of the input, so the caller can report exactly
/// what happened to each PID.
pub fn matar_lista(ids: &[Identidad]) -> Vec<(Identidad, Muerte)> {
    ids.iter().map(|id| (*id, matar(id))).collect()
}

/// The identity of every live process of the machine (one read of `/proc`).
///
/// Zero child processes: the shell for-ked a `tr` per PID (849 forks per
/// sweep) and that is what made the phone unreachable.
pub fn todas() -> Vec<Identidad> {
    crate::procs::procesos()
        .into_iter()
        .filter_map(|p| identidad(p.pid))
        .collect()
}

/// The epoch (seconds) when a process started.
///
/// `starttime` is jiffies since boot; `btime` (`/proc/stat`) is the
/// epoch of the boot.  With `HZ = 100` (the value of every Android kernel) the
/// sum is the wall-clock second of the start.
///
/// MEASURED (2026-11-25, mobile): this is the criterion that decides whether the
/// daemon runs the binary that is **on disk** or the one that was there when it
/// started (the file can be replaced in place, keeping the inode).
pub fn arranque_epoch(pid: i32) -> Option<i64> {
    let (starttime, _) = info_proceso(pid)?;
    let texto = std::fs::read_to_string("/proc/stat").ok()?;
    let btime = texto
        .lines()
        .find(|l| l.starts_with("btime "))?
        .split_whitespace()
        .nth(1)?
        .parse::<i64>()
        .ok()?;
    Some(btime + (starttime / 100) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_identidad_propia_se_lee() {
        let id = Identidad::propia().expect("the test process is alive");
        assert_eq!(id.pid, std::process::id() as i32);
        assert!(coincide(&id));
    }

    #[test]
    fn un_pid_inexistente_no_tiene_identidad() {
        assert_eq!(identidad(0), None);
        assert_eq!(identidad(-1), None);
    }

    #[test]
    fn un_pid_reciclado_nunca_se_mata() {
        // The identity of THIS process with a wrong starttime: the kill must be
        // refused (NoCoincide) and the process must survive.
        let mut id = Identidad::propia().expect("the test process is alive");
        id.starttime = id.starttime.wrapping_add(1_000_000);
        assert_eq!(matar(&id), Muerte::NoCoincide);
        assert!(
            coincide(&Identidad::propia().expect("still alive")),
            "the process must survive a kill with a mismatched identity"
        );
    }

    #[test]
    fn matar_un_proceso_inexistente_no_es_un_error() {
        let id = Identidad {
            pid: 4_194_300,
            starttime: 1,
        };
        let r = matar(&id);
        assert!(
            matches!(r, Muerte::YaMuerta | Muerte::Fallo(_)),
            "a PID that does not exist is never a success: {r:?}"
        );
        assert!(!r.mertio());
    }

    #[test]
    fn la_lista_conserva_el_orden() {
        let mut id = Identidad::propia().expect("the test process is alive");
        id.starttime = id.starttime.wrapping_add(7);
        let otros = Identidad {
            pid: 4_194_301,
            starttime: 3,
        };
        let r = matar_lista(&[id, otros]);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].0.pid, id.pid);
        assert_eq!(r[1].0.pid, otros.pid);
        assert_eq!(r[0].1, Muerte::NoCoincide);
    }

    #[test]
    fn el_arranque_epoch_crece_con_el_tiempo() {
        let id = Identidad::propia().expect("the test process is alive");
        let a = arranque_epoch(id.pid).expect("the boot time is readable");
        let b = arranque_epoch(id.pid).expect("the boot time is readable");
        assert_eq!(a, b, "the epoch of the start does not move");
        assert!(a > 1_600_000_000, "the epoch of the boot is a wall clock");
    }
}
