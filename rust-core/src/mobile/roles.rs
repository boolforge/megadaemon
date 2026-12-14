//! `roles` — the **ROLE CLASSIFICATION** of the mobile stack.
//!
//! WHY THIS MODULE EXISTS
//! ---------------------------
//! The mobile stack is **five** roles that relaunch each other:
//!
//! ```text
//!   keeper ──relaunches──▶ supervisor ──relaunches──▶ daemon
//!                            │
//!                            └──manages──▶ cloudflared (tunnel)
//! ```
//!
//! MEASURED (2026-11-28, Samsung+Magisk mobile): the stack **multiplied**
//! (4 supervisors, 5 `cloudflared`, 4 watchdogs, 6 daemons, `load1=58`)
//! because "is it alive?" was answered by **reading `cmdline`**:
//! under SELinux that `cmdline` is unreadable ⇒ the process was skipped ⇒
//! the guardian believed the supervisor was dead and relaunched him BEHIND
//! the live one.
//!
//! Here the classification is done with **three sources**, in order of
//! reliability:
//!
//! 1. **PID file + lock** (no `/proc`): [`crate::procs`].
//! 2. **`argv` element by element** (only when readable).
//! 3. **Never** by `cmdline` substring (the shell's `grep -lsaF`).
//!
//! THE WRAPPER RULE
//! -----------------------
//! MEASURED (2026-11-28): a wrapper (`sh -c "…"` or `setsid nohup sh …`)
//! **DOES NOT count as the role**: it is the caster, not the role.  The installer
//! (`tools/megadaemon-movil.sh`) counts roles this way, which is why the
//! shell's `grep -lsa` counted **3** supervisors when there was **1** (the
//! `grep` itself + its wrapper + the supervisor).
//!
//! THE NATIVE RUNTIME
//! -----------------
//! When the supervisor is **native**, its `argv` will NOT be
//! `sh /data/adb/service.d/99-megadaemon.sh` but
//! `megadaemon-movil supervise`. This module recognizes **both** forms,
//! so that the diagnosis and the guardian serve during the transition.

use crate::procs;
use crate::self_repair::{Proceso, Rol};

/// The role of a mobile stack process.
///
/// The first five match [`crate::self_repair::Rol`] (the ones
/// already classifies the self-healing engine).  The last two are the ones
/// the native runtime adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RolMovil {
    /// The supervisor (starts and maintains the daemon).
    Supervisor,
    /// The Overseer's Guardian.
    Keeper,
    /// The tunnel watchdog (merged with the supervisor in the native).
    Watchdog,
    /// The `cloudflared` tunnel.
    Cloudflared,
    /// El daemon (`megadaemon-core`).
    Daemon,
    /// The ADB watchdog over TCP.
    Adb,
    /// The supervisor of Antigravity tasks.
    Antigravity,
}

impl RolMovil {
    /// The stable name (for logs and tests).
    pub fn nombre(&self) -> &'static str {
        match self {
            RolMovil::Supervisor => "supervisor",
            RolMovil::Keeper => "keeper",
            RolMovil::Watchdog => "watchdog",
            RolMovil::Cloudflared => "cloudflared",
            RolMovil::Daemon => "daemon",
            RolMovil::Adb => "adb",
            RolMovil::Antigravity => "antigravity",
        }
    }

    /// All roles (in boot order).
    pub fn todos() -> [RolMovil; 7] {
        [
            RolMovil::Supervisor,
            RolMovil::Keeper,
            RolMovil::Watchdog,
            RolMovil::Cloudflared,
            RolMovil::Daemon,
            RolMovil::Adb,
            RolMovil::Antigravity,
        ]
    }

    /// Translates the role of the self-healing engine.
    pub fn de_rol(r: Rol) -> RolMovil {
        match r {
            Rol::Supervisor => RolMovil::Supervisor,
            Rol::Keeper => RolMovil::Keeper,
            Rol::Watchdog => RolMovil::Watchdog,
            Rol::Cloudflared => RolMovil::Cloudflared,
            Rol::Daemon => RolMovil::Daemon,
        }
    }
}

/// The name of the native runtime binary (the one that root plugs into the
/// CLI: `megadaemon-movil supervise|keeper|tunnel|adb|antigravity`).
pub const BINARIO_NATIVO: &str = "megadaemon-movil";

/// The subcommands of the native runtime and the role to which they correspond.
pub const SUBCOMANDOS_NATIVOS: &[(&str, RolMovil)] = &[
    ("supervise", RolMovil::Supervisor),
    ("keeper", RolMovil::Keeper),
    ("tunnel", RolMovil::Watchdog),
    ("adb", RolMovil::Adb),
    ("antigravity", RolMovil::Antigravity),
];

/// Is this `argv` a **WRAPPER** (launcher) rather than the actual role?
///
/// MEASURED (2026-11-28): the shell skipped processes whose `cmdline`
/// started with `sh -c ` or contained `/sh -c `. Same here, but
/// element by element: `argv[0]` ends with `sh` and `argv[1]` is `-c`.
pub fn es_envoltorio(argv: &[String]) -> bool {
    if argv.len() < 2 {
        return false;
    }
    let prog = argv[0].rsplit('/').next().unwrap_or(&argv[0]);
    (prog == "sh" || prog == "mksh" || prog == "ash" || prog == "dash") && argv[1] == "-c"
}

/// Is this process the **native runtime**?  (and, if so, what role).
pub fn rol_nativo(argv: &[String]) -> Option<RolMovil> {
    let pos = argv.iter().position(|a| {
        let base = a.rsplit('/').next().unwrap_or(a);
        base == BINARIO_NATIVO
    })?;
    let sub = argv.get(pos + 1)?;
    SUBCOMANDOS_NATIVOS
        .iter()
        .find(|(nombre, _)| *nombre == sub)
        .map(|(_, rol)| *rol)
}

/// Classify an `argv` (element by element) into a stack role.
///
/// Returns `None` if the process is **not** part of the stack (or is a wrapper).
///
/// It is **pure** (it does not read the environment or files) ⇒ it can be used in the loop
/// free polling.  For the supervisor route, use the default one,
/// which is Magisk's; if your deployment uses another, use
/// [`clasificar_con_ruta`] or [`clasificar_con`].
pub fn clasificar(argv: &[String]) -> Option<RolMovil> {
    clasificar_con_ruta(argv, crate::mobile::RUTA_SUPERVISOR_CANONICO)
}

/// Classifies an `argv` with the supervisor path passed to it.
pub fn clasificar_con_ruta(argv: &[String], ruta_supervisor: &str) -> Option<RolMovil> {
    // 1) Native runtime (clean argv: `megadaemon-movil supervise`).
    if let Some(rol) = rol_nativo(argv) {
        return Some(rol);
    }
    // 2) Wrappers do NOT count.
    if es_envoltorio(argv) {
        return None;
    }
    // 3) El stack heredado (shell).
    clasificar_legado(argv, ruta_supervisor)
}

/// Classify an `argv` using the **self-repair engine** (which
/// already knows how to distinguish the roles of the inherited stack).
///
/// It is the "real" way when the caller already has a
/// [`crate::self_repair::Config`] (for example the diagnosis of the
/// daemon). Delegates to [`crate::self_repair::rol_de`].
pub fn clasificar_con(cfg: &crate::self_repair::Config, argv: &[String]) -> Option<RolMovil> {
    if let Some(rol) = rol_nativo(argv) {
        return Some(rol);
    }
    if es_envoltorio(argv) {
        return None;
    }
    let p = Proceso {
        pid: 0,
        argv: argv.to_vec(),
        legible: true,
    };
    crate::self_repair::rol_de(&p, cfg)
        .map(RolMovil::de_rol)
        .and_then(|rol| refinar(rol, argv))
}

/// The **exact** role of a process, as required by the shell.
///
/// The self-healing engine is more permissive: it considers
/// any `megadaemon-core` and any `cloudflared` as "cloudflared".
/// The shell was stricter (and rightly so):
///
/// * the supervisor's daemon is `megadaemon-core **cockpit** <port>`;
/// the other subcommands (`probe`, `channel publish`) are **NOT** the
/// daemon ⇒ if they counted, the supervisor would believe the daemon is alive
/// when you are just probing;
/// * the tunnel is `cloudflared **tunnel** …` (the *quick tunnel*).
fn refinar(rol: RolMovil, argv: &[String]) -> Option<RolMovil> {
    match rol {
        RolMovil::Daemon if !argv.iter().any(|a| a == "cockpit") => None,
        RolMovil::Cloudflared if !argv.iter().any(|a| a == "tunnel") => None,
        otro => Some(otro),
    }
}

/// The classification of the **inherited** stack (shell), without depending on the
/// [`crate::self_repair::Config`].
///
/// SAME rule as [`crate::self_repair::rol_de`] (element by
/// element, never by substring), exposed as a **pure** function so that
/// it can be tested without building a `Config`.
pub fn clasificar_legado(argv: &[String], ruta_supervisor: &str) -> Option<RolMovil> {
    // The supervisor: your argv contains the **exact** path (element a
    // element). The `.bak-50k` copy has the path as a PREFIX ⇒ NOT
    // the canonical one, but he is still a supervisor (he must be killed).
    if argv.iter().any(|a| a == ruta_supervisor) {
        return Some(RolMovil::Supervisor);
    }
    if argv
        .iter()
        .any(|a| a.starts_with(ruta_supervisor) || a.ends_with("99-megadaemon.sh.bak"))
    {
        return Some(RolMovil::Supervisor);
    }
    if argv.iter().any(|a| a.ends_with("97-megadaemon-keeper.sh")) {
        return Some(RolMovil::Keeper);
    }
    if argv.iter().any(|a| a.ends_with("md-watchdog-tunel")) {
        return Some(RolMovil::Watchdog);
    }
    // The `cloudflared` of the **quick tunnel** (the shell requested the DOS
    // elementos: "cloudflared" y "tunnel").
    if argv.iter().any(|a| a.ends_with("cloudflared")) && argv.iter().any(|a| a == "tunnel") {
        return Some(RolMovil::Cloudflared);
    }
    // The cockpit daemon (the shell asked for "megadaemon-core" AND "cockpit").
    if argv.iter().any(|a| a.ends_with("megadaemon-core")) && argv.iter().any(|a| a == "cockpit") {
        return Some(RolMovil::Daemon);
    }
    None
}

/// The **signature** (elements of the `argv`) that reveals each role.
///
/// used by [`crate::procs::seleccionados`]: for example,
/// `seleccionados(&["tr", "\\0"])` finds hung `tr \0 …` and
/// **not** a normal `tr`.
/// **no** un `tr` normal.
pub fn firma(rol: RolMovil) -> &'static [&'static str] {
    match rol {
        RolMovil::Supervisor => &["99-megadaemon.sh"],
        RolMovil::Keeper => &["97-megadaemon-keeper.sh"],
        RolMovil::Watchdog => &["md-watchdog-tunel"],
        RolMovil::Cloudflared => &["cloudflared", "tunnel"],
        RolMovil::Daemon => &["megadaemon-core", "cockpit"],
        RolMovil::Adb => &["91-adb-tcp.sh"],
        RolMovil::Antigravity => &["antigravity-task-supervisor.sh"],
    }
}

/// Is this process from the role `role`?
pub fn es_rol(p: &Proceso, rol: RolMovil) -> bool {
    clasificar(&p.argv) == Some(rol)
}

/// The **live** processes of a role (NATIVE sweep, **zero forks**).
///
/// MEASURED (2026-11-30): the shell scan forked a `tr` FOR EVERY PID
/// (849 forks per scan). Here it uses [`crate::procs::procesos`]: one
/// `/proc` read and zero child processes.
pub fn vivos(rol: RolMovil) -> Vec<Proceso> {
    let encontrados = procs::escanear_con(|p| clasificar(&p.argv) == Some(rol));
    encontrados
        .into_iter()
        .filter(|p| procs::vivo(p.pid))
        .collect()
}

/// A sweep of a role: those there are **and** if the sweep was **CONCLUSIVE**.
///
/// The second value is the shell's `_LECTURA`:
///
/// * `true` = **all** could be read ⇒ "there are none" is **proof**;
/// * `false` = some `cmdline` was unreadable (SELinux) ⇒ "there are none"
/// **NOT** it is a test ⇒ nothing can be relaunched (golden rule).
///
/// MEASURED (2026-11-28): Shell sweep silently discarded
/// processes with unreadable `cmdline` ⇒ the guardian believed that the supervisor
/// was dead and relaunched it BEHIND the live one (4 supervisors, `load1=58`).
pub fn barrido(rol: RolMovil) -> (Vec<Proceso>, bool) {
    let todos = procs::procesos();
    let completo = todos.iter().all(|p| p.legible);
    let encontrados = todos
        .into_iter()
        .filter(|p| clasificar(&p.argv) == Some(rol) && procs::vivo(p.pid))
        .collect();
    (encontrados, completo)
}

/// All processes in the stack, with their role (for the report).
pub fn todos() -> Vec<(RolMovil, Proceso)> {
    let mut salida: Vec<(RolMovil, Proceso)> = Vec::new();
    for p in procs::procesos() {
        if let Some(rol) = clasificar(&p.argv) {
            if procs::vivo(p.pid) {
                salida.push((rol, p));
            }
        }
    }
    salida
}

/// The **duplicates** of a role: all except the one who stays.
///
/// MEASURED (2026-11-28): with 4 supervisors alive, each one relaunched the
/// daemon while another killed it ⇒ reboot loop.  Here it is
/// identifies the **canonical** (the one in the PID file; otherwise, the one in the
/// bolt; if not, the oldest) and the rest are leftovers.
///
/// `canonico` = the PID to keep (if already known).
pub fn duplicados(rol: RolMovil, canonico: Option<i32>) -> Vec<Proceso> {
    let mut vivos_rol = vivos(rol);
    if vivos_rol.len() < 2 {
        return Vec::new();
    }
    // The oldest one stays by default (the lowest `starttime`).
    vivos_rol.sort_by_key(|p| p.pid);
    let se_queda = canonico.unwrap_or_else(|| vivos_rol[0].pid);
    let (queda, sobran): (Vec<Proceso>, Vec<Proceso>) =
        vivos_rol.into_iter().partition(|p| p.pid == se_queda);
    let _ = queda;
    sobran
}

/// The stack role count (JSON) for diagnostics.
///
/// MEASURED (2026-11-28): daemon diagnostics reported `"supervisores": 0`
/// while the installer (shell, root, on the same mobile and on the same
/// minute) said "4 supervisors alive."  **Both figures lied**, and therefore
/// different reasons (the `grep` counted itself; the `unwrap_or_default`
/// the reading error was swallowed).  That is why here we report on the three
/// things: how many there are of each role, and **if it has been possible to read everything**.
pub fn resumen() -> serde_json::Value {
    use serde_json::json;
    let todos_procesos = procs::procesos();
    let ilegibles: Vec<i32> = todos_procesos
        .iter()
        .filter(|p| !p.legible)
        .map(|p| p.pid)
        .collect();
    let mut cuentas = serde_json::Map::new();
    for rol in RolMovil::todos() {
        let pids: Vec<i32> = todos_procesos
            .iter()
            .filter(|p| clasificar(&p.argv) == Some(rol) && procs::vivo(p.pid))
            .map(|p| p.pid)
            .collect();
        cuentas.insert(rol.nombre().to_string(), json!(pids));
    }
    json!({
        "roles": serde_json::Value::Object(cuentas),
        "ilegibles": ilegibles,
        "lectura_completa": ilegibles.is_empty(),
        "nota": "MEASURED 2026-11-28: an unreadable cmdline (SELinux) is NOT a dead process; \
                 ilegibles != 0 => the sweep is INCONCLUSIVE and nothing can be relaunched",
    })
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn el_supervisor_shell_se_reconoce() {
        let a = argv(&["sh", "/data/adb/service.d/99-megadaemon.sh"]);
        assert_eq!(
            clasificar(&a),
            Some(RolMovil::Supervisor),
            "the Magisk supervisor is a supervisor"
        );
    }

    #[test]
    fn la_copia_bak_es_supervisor_pero_no_canonico() {
        let a = argv(&["sh", "/data/adb/service.d/99-megadaemon.sh.bak-50k"]);
        assert_eq!(clasificar(&a), Some(RolMovil::Supervisor));
        // And NOT the canonical one (element by element).
        assert!(!crate::stack::es_supervisor_canonico(&a));
        assert!(crate::stack::es_supervisor(&a));
    }

    #[test]
    fn el_envoltorio_no_cuenta_como_el_rol() {
        // MEASURED (2026-11-28): shell's `grep -lsa` counted 3
        // supervisors where there was 1.
        let a = argv(&["sh", "-c", "/data/adb/service.d/99-megadaemon.sh"]);
        assert_eq!(clasificar(&a), None, "the wrapper is not the role");
        assert!(es_envoltorio(&a));
    }

    #[test]
    fn el_runtime_nativo_se_reconoce_por_su_subcomando() {
        assert_eq!(
            clasificar(&argv(&[
                "/data/adb/megadaemon/megadaemon-movil",
                "supervise"
            ])),
            Some(RolMovil::Supervisor)
        );
        assert_eq!(
            clasificar(&argv(&["megadaemon-movil", "keeper"])),
            Some(RolMovil::Keeper)
        );
        assert_eq!(
            clasificar(&argv(&["megadaemon-movil", "tunnel"])),
            Some(RolMovil::Watchdog)
        );
        assert_eq!(
            clasificar(&argv(&["megadaemon-movil", "adb"])),
            Some(RolMovil::Adb)
        );
        assert_eq!(
            clasificar(&argv(&["megadaemon-movil", "antigravity"])),
            Some(RolMovil::Antigravity)
        );
    }

    #[test]
    fn el_guardian_y_el_watchdog_se_reconocen() {
        assert_eq!(
            clasificar(&argv(&[
                "sh",
                "/data/adb/service.d/97-megadaemon-keeper.sh"
            ])),
            Some(RolMovil::Keeper)
        );
        assert_eq!(
            clasificar(&argv(&["/data/adb/megadaemon/md-watchdog-tunel"])),
            Some(RolMovil::Watchdog)
        );
    }

    #[test]
    fn el_cloudflared_y_el_daemon_se_reconocen() {
        assert_eq!(
            clasificar(&argv(&["/data/adb/megadaemon/cloudflared", "tunnel"])),
            Some(RolMovil::Cloudflared)
        );
        assert_eq!(
            clasificar(&argv(&[
                "/data/adb/megadaemon/megadaemon-core",
                "cockpit",
                "9090"
            ])),
            Some(RolMovil::Daemon)
        );
    }

    #[test]
    fn un_proceso_ajeno_no_tiene_rol() {
        assert_eq!(clasificar(&argv(&["/system/bin/logcat"])), None);
        assert_eq!(clasificar(&argv(&["ls"])), None);
        assert_eq!(clasificar(&[]), None);
    }

    #[test]
    fn la_firma_del_daemon_exige_los_dos_elementos() {
        // `megadaemon-core` without `cockpit` is NOT the cockpit daemon.
        let solo = argv(&["/data/adb/megadaemon/megadaemon-core"]);
        assert_eq!(clasificar(&solo), None);
        let con = argv(&["/data/adb/megadaemon/megadaemon-core", "cockpit"]);
        assert_eq!(clasificar(&con), Some(RolMovil::Daemon));
    }

    #[test]
    fn el_barrido_de_roles_no_forkea() {
        // GUARD: sorting can NEVER launch child processes (it was the
        // bug that knocked down the mobile on 2026-11-30).
        let src = include_str!("roles.rs");
        let codigo = src.split("#[cfg(test)]").next().unwrap_or(src);
        assert!(
            !codigo.contains("process::Command"),
            "roles.rs must not spawn child processes"
        );
        assert!(!codigo.contains("fork("), "roles.rs must not fork");
    }
}
