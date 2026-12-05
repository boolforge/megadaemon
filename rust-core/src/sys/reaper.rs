//! **Recolector de zombis** del propio proceso.
//!
//! MEASURED (2026-12-05, el móvil del jefe): el daemon dejaba más de 20
//! procesos zombi `[megadaemon-core]`: tres `spawn()` soltaban el `Child` sin
//! esperarle (ya corregidos), y los que quedaron colgando sólo los puede
//! recoger su padre: este proceso.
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

/// Los segundos de reloj del sistema.
fn uptime_s() -> u64 {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse::<f64>().ok())
        .map(|v| v as u64)
        .unwrap_or(0)
}

/// Los zombis hijos de este proceso: (pid, edad en segundos).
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
        // es válido (no queremos el estado) y la llamada no bloquea.
        let r = unsafe { waitpid(pid, std::ptr::null_mut(), WNOHANG) };
        if r == pid {
            n += 1;
        }
    }
    n
}
