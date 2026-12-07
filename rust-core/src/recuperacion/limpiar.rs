//! `limpiar` — the **emergency cleanup** of the duplicated stack.
//!
//! WHY THIS MODULE EXISTS
//! -----------------------
//! MEASURED (2026-11-28, Samsung + Magisk): the mobile ended up with **4
//! supervisors, 5 `cloudflared`, 4 watchdogs and 6 daemons** (`load1=58`) and
//! the tunnel never came up.  The cause was in `97-megadaemon-keeper.sh`:
//! `[ -r "$_pp/cmdline" ] || continue` — when the `cmdline` could not be read
//! (SELinux) the process was counted as **dead** and the keeper relaunched the
//! supervisor **behind** the live one.
//!
//! WHAT IT DOES (and what it does NOT)
//! ----------------------------------
//! 1. the **keepers** out (they are the ones who relaunch the supervisor in a
//!    loop);
//! 2. the **non-canonical** supervisors out (the one of the canonical route stays).
//!
//! It does **not** touch the `cloudflared`, the watchdog nor the daemon: the
//! one-liner does that.
//!
//! THE KILL IS ALWAYS VERIFIED
//! ---------------------------
//! The PID is killed **with its identity** ([`super::identidad`]): the PID and
//! its `starttime` are read before and re-checked right before the signal.
//! `pkill -f` does not exist here: it matched the `.bak-50k` copy too and
//! it matched any process that merely *mentions* the script.
//!
//! IDEMPOTENT
//! ------------
//! Running it twice is safe: the second run finds nothing to kill and says so.

use crate::mobile::roles::clasificar_con_ruta;

use super::identidad::{identidad, matar, Muerte};

/// What to do with a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Kill it (and verify the identity before the signal).
    Matar,
    /// Keep it (it is the canonical one).
    Conservar,
    /// It is not one of ours.
    Ignorar,
}

/// The result of the cleanup.
#[derive(Debug, Clone, Default)]
pub struct ResultadoLimpieza {
    /// The processes that were killed: `(pid, what happened)`.
    pub muertos: Vec<(i32, Muerte)>,
    /// The processes that were kept.
    pub conservados: Vec<i32>,
}

impl ResultadoLimpieza {
    /// How many processes were really killed.
    pub fn n_muertos(&self) -> usize {
        self.muertos.iter().filter(|(_, m)| m.mertio()).count()
    }

    /// The JSON of the cleanup.
    pub fn a_json(&self) -> serde_json::Value {
        use serde_json::json;
        json!({
            "ok": true,
            "muertos": self.muertos.iter().map(|(pid, m)| json!({
                "pid": pid,
                "resultado": m.as_str(),
            })).collect::<Vec<_>>(),
            "conservados": self.conservados,
        })
    }
}

/// Decides what to do with a process (the **pure** rule).
///
/// * the **keepers** go out (they relaunch the supervisor in a loop);
/// * the **supervisors** that are NOT the canonical one go out;
/// * everything else is ignored.
///
/// MEASURED (2026-11-30, mobile): the canonical supervisor is recognized by its
/// route **as an element** of the argv.  The `.bak-50k` copy has the canonical
/// route as a **PREFIX** (`.../99-megadaemon.sh.bak-50k`) and therefore it is
/// **not** the canonical one.
pub fn decidir(argv: &[String], canonico: &str) -> Decision {
    let Some(rol) = clasificar_con_ruta(argv, canonico) else {
        return Decision::Ignorar;
    };
    match rol {
        crate::mobile::roles::RolMovil::Keeper => Decision::Matar,
        crate::mobile::roles::RolMovil::Supervisor => {
            if argv.iter().any(|a| a == canonico) {
                Decision::Conservar
            } else {
                Decision::Matar
            }
        }
        _ => Decision::Ignorar,
    }
}

/// Cleans the duplicated stack (read the processes, kill the wrong ones).
///
/// The canonical supervisor and the daemon are **not** touched.
pub fn limpiar(cfg: &crate::mobile::instalador::Config) -> ResultadoLimpieza {
    let canonico = super::estado::ruta_supervisor_canonico(cfg);
    let canonico = canonico.to_string_lossy().to_string();
    let mut out = ResultadoLimpieza::default();

    for p in crate::procs::procesos() {
        let decision = decidir(&p.argv, &canonico);
        match decision {
            Decision::Ignorar => continue,
            Decision::Conservar => {
                out.conservados.push(p.pid);
                continue;
            }
            Decision::Matar => {}
        }
        // The identity is read BEFORE the kill and re-checked inside `matar`.
        let Some(id) = identidad(p.pid) else {
            out.muertos.push((p.pid, Muerte::YaMuerta));
            continue;
        };
        let muerte = matar(&id);
        out.muertos.push((id.pid, muerte));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANONICO: &str = "/data/adb/service.d/99-megadaemon.sh";

    fn argv(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn el_keeper_se_mata() {
        let a = argv(&["sh", "/data/adb/service.d/97-megadaemon-keeper.sh"]);
        assert_eq!(decidir(&a, CANONICO), Decision::Matar);
    }

    #[test]
    fn el_supervisor_canonico_se_conserva() {
        let a = argv(&["sh", "/data/adb/service.d/99-megadaemon.sh"]);
        assert_eq!(decidir(&a, CANONICO), Decision::Conservar);
    }

    #[test]
    fn la_copia_bak_no_es_el_canonico() {
        // MEASURED: the copy has the canonical route as a PREFIX, not as an element.
        let a = argv(&["sh", "/data/adb/service.d/99-megadaemon.sh.bak-50k"]);
        assert_eq!(decidir(&a, CANONICO), Decision::Matar);
    }

    #[test]
    fn lo_que_no_es_del_stack_se_ignora() {
        let a = argv(&["sleep", "1000"]);
        assert_eq!(decidir(&a, CANONICO), Decision::Ignorar);
    }

    #[test]
    fn el_envoltorio_no_cuenta_como_rol() {
        // `sh -c ...` is the launcher, not the role.
        let a = argv(&["sh", "-c", "/data/adb/service.d/97-megadaemon-keeper.sh"]);
        assert_eq!(decidir(&a, CANONICO), Decision::Ignorar);
    }

    #[test]
    fn la_limpieza_no_toca_el_daemon() {
        let a = argv(&["/data/adb/megadaemon/megadaemon-core", "cockpit", "9090"]);
        assert_eq!(decidir(&a, CANONICO), Decision::Ignorar);
    }
}
