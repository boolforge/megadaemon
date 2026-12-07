//! **Recolector de zombis** del propio proceso.
//!
//! MEASURED (2026-12-05, boss's mobile): the daemon left more than 20
//! procesos zombi `[megadaemon-core]`: tres `spawn()` soltaban el `Child` sin
//! wait for you (already corrected), and those that were left hanging can only be
//! collect your father: this process.
//!
//! POR QUÉ NO SE USA `waitpid(-1)` A CIEGAS
//! ------------------------------------------
//! `waitpid(-1, WNOHANG)` recoge **cualquier** hijo terminado y puede robarle
//! el estado de salida a un hilo que está en `child.wait()` (su `wait` pasa a
//! devolver `ECHILD`).  Por eso aquí se mira `/proc` y sólo se recogen los
//! zombis **de este proceso** que llevan más de `umbral_s` segundos: un hijo en
//! vuelo (los `root_exec` duran segundos) nunca se toca.

use std::fs;

extern "C" {
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
}

/// `WNOHANG`: no esperar si el hijo no ha terminado.
const WNOHANG: i32 = 1;

/// The system clock seconds.
fn uptime_s() -> u64 {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse::<f64>().ok())
        .map(|v| v as u64)
        .unwrap_or(0)
}

/// The zombie children of this process: (pid, age in seconds).
pub fn zombis_propios() -> Vec<(i32, u64)> {
    let yo = std::process::id() as i32;
    let ahora = uptime_s();
    let mut out = Vec::new();
    let Ok(entradas) = fs::read_dir("/proc") else {
        return out;
    };
    for e in entradas.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(e.path().join("stat")) else {
            continue;
        };
        // El `comm` puede llevar espacios y paréntesis: se corta por el último ')'.
        let Some(corte) = stat.rfind(')') else {
            continue;
        };
        let c: Vec<&str> = stat[corte + 1..].split_whitespace().collect();
        // Tras `comm`: estado(0), ppid(1), ..., starttime(19).
        if c.len() < 20 || c[0] != "Z" {
            continue;
        }
        let ppid: i32 = c[1].parse().unwrap_or(-1);
        if ppid != yo {
            continue;
        }
        let inicio: u64 = c[19].parse().unwrap_or(0);
        out.push((pid, ahora.saturating_sub(inicio / 100)));
    }
    out
}

/// Recoge los zombis hijos de este proceso con más de `umbral_s` segundos.
///
/// Devuelve cuántos ha recogido.  Con `umbral_s = 0` recoge todos (seguro al
/// arrancar: no hay hijos en vuelo).
pub fn recolectar_zombis(umbral_s: u64) -> usize {
    let mut n = 0;
    for (pid, edad) in zombis_propios() {
        if edad < umbral_s {
            continue;
        }
        // Safety: `waitpid` con un pid concreto y `WNOHANG`; el puntero nulo
        // is valid (we don't want the state) and the call does not block.
        let r = unsafe { waitpid(pid, std::ptr::null_mut(), WNOHANG) };
        if r == pid {
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A child that dies and that NOBODY waits for stays a zombie until its
    /// parent reaps it.  The reaper is what stops them from piling up.
    #[test]
    fn el_reaper_recoge_a_un_hijo_sin_esperar() {
        let mut hijo = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg("exit 0")
            .spawn()
            .expect("debe poder arrancar /bin/sh");
        let pid = hijo.id() as i32;
        // The child is NOT waited on purpose: it stays a zombie.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let antes = zombis_propios().iter().any(|(p, _)| *p == pid);
        assert!(antes, "el hijo sin esperar debe estar zombi todavia");
        let n = recolectar_zombis(0);
        let despues = zombis_propios().iter().any(|(p, _)| *p == pid);
        assert!(!despues, "el reaper debe recoger el zombi (n={n})");
    }
}

// NOTE (2026-12-07, the boss's phone): the reaper of the supervisor
// (mobile/supervisor.rs) calls `recolectar_zombis` with a threshold of 2 s:
// a child whose thread is in `child.wait()` is reaped by that thread (which
// always wins the race, because it reaps in milliseconds) and the reaper
// **does not steal** its exit status.  At the same time it reaps any other
// zombie of this process, whatever launched it.
//
// MEASURED (2026-12-07): 1,464 `[megadaemon-core]` zombies piled up by a
// supervisor that had been running the OLD binary for 10 h (the auto-update
// replaces the FILE, not the process).  `init` reaped them when the
// supervisor died: the kernel reparented them to PID 1.
