//! `keeper` — the **guardian of the supervisor** (the replacement for
//! `97-megadaemon-keeper.sh`).
//!
//! WHY IT EXISTS
//! ---------------
//! MEASURED (2026-11-23, user's Samsung mobile): the supervisor is the only thing
//! which relaunches the daemon if it dies.  If the supervisor **also** dies,
//! the mobile is left without a daemon AND without a supervisor: the Cloudflare tunnel
//! still alive (held by another `service.d` script) but responds 502
//! forever, and there is no one to reinstall anything.  MEASURED: **1644 resets**
//! from the daemon due to a false positive from the watchdog, and then the supervisor
//! died without leaving ANYONE to resurrect him ⇒ mobile phone unreachable up to a
//! manual reset.
//!
//! This module is the guardian of the guardian: every 60 s it checks that the
//! supervisor is still alive and, if not, relaunches it.  He is a **brother** of
//! supervisor (it is launched by Magisk, not the supervisor), so it does not inherit its
//! environment nor does it die with it.
//!
//! THE RULES (measurements, not assumptions)
//! ----------------------------------
//! * **DO NOT** restart the daemon directly: the supervisor takes care of that.
//! * Wait for the system to settle before acting.
//! * It is **idempotent**: if there is already a supervisor, it does nothing.
//! * If the check is **INCONCLUSIVE**, DO NOT repeat ANYTHING (rule of
//! gold: it is preferable to have no supervisor than to have six).
//! * If the sweep is **CONCLUSIVE** and there is more than one supervisor, it remains
//! the canonical and the leftovers are killed.
//!
//! OUTPUT CONTRACT (what root plugs into the CLI)
//! -----------------------------------------------------
//! * [`correr`] — the keeper loop (`megadaemon-movil keeper`).
//!   **No returns**.
//! * [`supervisor_state`] — the status of the supervisor (3 states).
//! * [`matar_duplicados`] — deja UN solo supervisor vivo.

use super::{roles, Config};
use crate::procs;
use crate::self_repair::Sistema;

/// The status of an actor with a PID file.
pub type EstadoActor = procs::EstadoPid;

/// Is the supervisor alive?
///
/// The response has **three** states (like those of the shell):
///
/// * [`procs::EstadoPid::Vivo`] — demostrado (cerrojo o fichero de PID).
/// * [`procs::EstadoPid::Muerto`] — demonstrated (there is no one).
/// * [`procs::EstadoPid::Inconcluyente`] — **no se puede saber** ⇒ el
/// Guardian DOES NOT relaunch anything.
///
/// MEASURED (2026-11-28): the guardian decided if the supervisor lived
/// **reading the `cmdline`**; with SELinux it cannot be read ⇒ false negative
/// ⇒ relaunched the supervisor BEHIND the live ⇒ 4 supervisors, 5
/// `cloudflared`, 4 watchdogs, 6 daemons y `load1=58`.
pub fn supervisor_state(cfg: &Config) -> EstadoActor {
    // The signals WITHOUT cmdline command: the bolt (who has the position) and
    // the PID file (pid + starttime).
    let cerrojo = procs::lock_estado(&cfg.lock_supervisor);
    let pid = procs::pid_estado(&cfg.pid_supervisor);
    if cerrojo == procs::EstadoCerrojo::Vivo {
        return procs::EstadoPid::Vivo;
    }
    if pid == procs::EstadoPid::Vivo {
        return procs::EstadoPid::Vivo;
    }
    // The free latch AND the registered PID no longer exist => dead (test
    // without cmdline: every supervisor takes the lock on boot).
    if cerrojo == procs::EstadoCerrojo::Libre && pid == procs::EstadoPid::Muerto {
        return procs::EstadoPid::Muerto;
    }
    // Without clear evidence: decide the sweep, and ONLY if it is CONCLUSIVE.
    let (candidatos, completo) = roles::barrido(roles::RolMovil::Supervisor);
    if let Some(p) = candidatos.first() {
        let _ = procs::pid_escribe(&cfg.pid_supervisor, p.pid);
        return procs::EstadoPid::Vivo;
    }
    if completo {
        procs::EstadoPid::Muerto
    } else {
        procs::EstadoPid::Inconcluyente
    }
}

/// Leave **ONE** supervisor alive and kill the leftovers.
///
/// MEASURED (2026-11-28): with 4 supervisors alive, each one relaunched the
/// daemon while another one killed it ⇒ reboot loop ("the daemon didn't
/// responds /health (failure 3/3)" every ~5 min).
///
/// Before each `kill` the `cmdline` is **reread**: if it can no longer be read,
/// It is NOT killed (the PID could already be another process).
///
/// Returns the killed PIDs.
pub fn matar_duplicados(cfg: &Config) -> Vec<i32> {
    let (candidatos, completo) = roles::barrido(roles::RolMovil::Supervisor);
    if !completo || candidatos.len() < 2 {
        return Vec::new();
    }
    // Who stays: the one who has the POSITION (the lock), if not the one in charge
    // PID file, if not the oldest.  They NEVER all kill each other.
    let se_queda = {
        let del_cerrojo = procs::pid_lee(&cfg.lock_supervisor).map(|(p, _)| p);
        let del_pid = procs::pid_lee(&cfg.pid_supervisor).map(|(p, _)| p);
        let candidatos_pids: Vec<i32> = candidatos.iter().map(|p| p.pid).collect();
        let elegido = del_cerrojo
            .filter(|p| candidatos_pids.contains(p))
            .or_else(|| del_pid.filter(|p| candidatos_pids.contains(p)))
            .unwrap_or_else(|| *candidatos_pids.iter().min().unwrap_or(&0));
        elegido
    };
    let mut muertos: Vec<i32> = Vec::new();
    for p in &candidatos {
        if p.pid == se_queda {
            continue;
        }
        // The cmdline is reread JUST before the kill.
        let Some(argv) = procs::cmdline(p.pid) else {
            continue;
        };
        if roles::clasificar(&argv) != Some(roles::RolMovil::Supervisor) {
            continue;
        }
        if procs::senal(p.pid, procs::SIGKILL) {
            muertos.push(p.pid);
            super::log_linea(
                cfg,
                &format!(
                    "supervisor duplicado PID {} eliminado (se queda el canonico)",
                    p.pid
                ),
            );
        }
    }
    muertos
}

// The Guardian Loop.
//
// **No returns**: ends the process (like the shell's `while true`).
// ---------------------------------------------------------------------------
// THE KNOBS OF THE KEEPER
// ---------------------------------------------------------------------------

/// The wait at the start, so the supervisor has time to install (seconds).
fn keeper_espera_inicio_s() -> u64 {
    crate::effective_config::u64_de("movil.keeper_espera_inicio_s", 90)
}

/// How often the keeper checks the supervisor (seconds).
fn keeper_intervalo_s() -> u64 {
    crate::effective_config::u64_de("movil.keeper_intervalo_s", 60)
}

/// The wait after the supervisor is relaunched (seconds).
fn keeper_espera_reintento_s() -> u64 {
    crate::effective_config::u64_de("movil.keeper_espera_reintento_s", 20)
}

/// The state of the public tunnel of the phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoTunel {
    /// It answers.
    Vivo(u16),
    /// There is no public URL to probe (yet).
    SinUrl,
    /// It does not answer.
    Muerto(String),
}

/// How often the keeper checks the tunnel (seconds).
fn keeper_intervalo_tunel_s() -> u64 {
    // MEASURED (2026-12-06, the phone): the default of the knob is 30 s
    // (the value that the factory declares): 120 s x 3 failures left the
    // phone WITHOUT a way in for 6 minutes.
    crate::effective_config::u64_de("movil.keeper_intervalo_tunel_s", 30)
}

/// How many failed probes in a row before the tunnel is relaunched.
fn keeper_fallos_tunel() -> u32 {
    // MEASURED (2026-12-06, the phone): the default of the knob is 2.
    crate::effective_config::u64_de("movil.keeper_fallos_tunel", 2).max(1) as u32
}

/// The timeout of the probe of the tunnel (seconds).
///
/// MEASURED: the network of this phone to Cloudflare is unstable (timeouts
/// of DNS and UDP): a short timeout makes the probe fail for the wrong reason
/// and relaunches a tunnel that is fine.
fn keeper_timeout_tunel_s() -> u64 {
    crate::effective_config::u64_de("movil.keeper_timeout_tunel_s", 10)
}

/// Probes the public URL of the phone.
///
/// MEASURED (2026-12-05): the tunnel of the phone was dead for hours and
/// NOBODY noticed: the cloudflared was alive, the hostname was burnt and the
/// whole fleet was blind.  The keeper is a SEPARATE process (it survives the
/// daemon), so it is the one that has to watch the tunnel.
pub fn estado_tunel(cfg: &Config) -> EstadoTunel {
    let dir = cfg.prefix.join("state").to_string_lossy().to_string();
    let Some(canal) = crate::channel::read_channel_json(Some(dir.as_str())) else {
        return EstadoTunel::SinUrl;
    };
    let quick = canal
        .get("quick")
        .and_then(|q| q.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if quick.is_empty() {
        return EstadoTunel::SinUrl;
    }
    let sis = crate::self_repair::SistemaReal;
    match sis.sondear_con_timeout(&quick, keeper_timeout_tunel_s()) {
        Ok(code) if (200..400).contains(&code) => EstadoTunel::Vivo(code),
        Ok(code) => EstadoTunel::Muerto(format!("HTTP {code}")),
        Err(e) => EstadoTunel::Muerto(e),
    }
}

/// Relaunches the tunnel.
///
/// The cloudflared process can be ALIVE and the tunnel DEAD (its hostname is
/// burnt): then it is killed and another one is started, with a new
/// hostname (which the channel publishes, so the fleet finds the phone
/// again).
pub fn relanzar_tunel() -> Vec<String> {
    let mut acciones = Vec::new();
    let sis = crate::self_repair::SistemaReal;
    let cfg2 = crate::self_repair::Config::del_entorno();
    let vivos =
        crate::self_repair::vivos_del_rol(&sis, &cfg2, crate::self_repair::Rol::Cloudflared);
    for p in &vivos {
        if crate::procs::senal(p.pid, 15) {
            acciones.push(format!("tunel muerto: cloudflared {} terminado", p.pid));
        }
    }
    for a in crate::self_repair::arrancar_tunel(&sis, &cfg2) {
        acciones.push(a);
    }
    acciones
}

/// How long the probe of the tunnel waits (seconds).
fn keeper_timeout_tunel_s() -> u64 {
    // MEASURED (2026-12-06): el sondeo va por INTERNET (el tunel publico del
    // movil) => 10 s.  El probe vive en un hilo aparte, asi que la espera
    // NO retrasa la vigilancia del supervisor (que va cada 5 s).
    crate::effective_config::u64_de("movil.keeper_timeout_tunel_s", 10).max(1)
}

/// Watches the tunnel and relaunches it when it is really dead.
///
/// MEASURED (2026-12-05/06, movil SM-G998B): nobody watched the tunnel: the
/// cloudflared stayed alive with a burnt hostname (HTTP 530) and the fleet
/// went blind for hours.  The rules now live in the crate
/// `megadaemon-tunnel-watchdog` (the native replacement of the shell
/// `deploy/tunnel-watchdog.sh`): the probe, the THREE states (VIVO / MUERTO /
/// INCONCLUSO), the consecutive failures, the stop-by-PID of the burnt
/// cloudflared, the publication of the new URL and the JSON journal.
///
/// INCONCLUSIVE means DO NOTHING (the golden rule of the repo): a timeout or
/// a dead network is NOT a dead tunnel.
fn vigila_tunel(cfg: &Config) {
    let decision = megadaemon_tunnel_watchdog::run_once_real(megadaemon_tunnel_watchdog::Config {
        // None => the URL is read from <state-dir>/tunnel.url (the path of the
        // daemon itself: the guardian and the daemon match the URL).
        url: None,
        state_dir: cfg.state_dir().to_path_buf(),
        failures: keeper_fallos_tunel(),
        timeout: std::time::Duration::from_secs(keeper_timeout_tunel_s()),
        // The cloudflared of the PREFIX (measured on the mobile: 29,138,256 B in
        // /data/adb/megadaemon), NO el de Termux.
        cloudflared_bin: cfg.prefix.join("cloudflared"),
        tunnel_target: format!("http://127.0.0.1:{}", cfg.port),
        // The SAME lock used by the supervisor and the shell - two actors
        // relanzando a la vez dejarian DOS cloudflareds peleando.
        lock_path: Some(cfg.lock_cloudflared.clone()),
        ..Default::default()
    });
    super::log_linea(cfg, &format!("keeper: {}", decision.detail));
}

/// Runs the keeper (the guardian of the supervisor) until it is killed.
///
/// It monitors the supervisor and the public tunnel until `PAUSED` is set.
///
/// **No returns**: loops indefinitely until `PAUSED` is detected or the process exits.
pub fn correr(cfg: &Config) -> ! {
    let cfg = cfg.clone();
    // The keeper's position (only ONE).
    match procs::lock_toma(&cfg.lock_keeper) {
        procs::Toma::Ocupado => {
            super::log_linea(&cfg, "keeper: ya hay un keeper vivo: no arranco");
            std::process::exit(0);
        }
        procs::Toma::Desconocido => {
            super::log_linea(
                &cfg,
                "keeper: AVISO: no se puede saber si hay otro keeper vivo: sigo",
            );
        }
        procs::Toma::Tomado => {}
    }
    let mio = std::process::id() as i32;
    let _ = procs::pid_escribe(&cfg.pid_keeper, mio);

    // Al arrancar, Magisk lanza TODOS los scripts de `service.d` a la vez:
    // Allow time for the supervisor to settle in and the system to settle.
    let espera =
        super::numero_de_entorno("KEEPER_START_WAIT").unwrap_or_else(keeper_espera_inicio_s);
    let intervalo = super::numero_de_entorno("KEEPER_INTERVAL").unwrap_or_else(keeper_intervalo_s);
    let reintento =
        super::numero_de_entorno("KEEPER_RETRY_WAIT").unwrap_or_else(keeper_espera_reintento_s);
    std::thread::sleep(std::time::Duration::from_secs(espera));

    // The TUNNEL: nobody watched it (MEASURED 2026-12-05: the phone was
    // invisible for hours with the cloudflared alive and the hostname
    // burnt).  The keeper is a separate process, so it survives the daemon
    // and it is the one that can bring the tunnel back.
    let intervalo_tunel = keeper_intervalo_tunel_s();
    // The tunnel runs on a SEPARATE THREAD: the probe takes up to 10 s and the
    // relaunched waits for new URL up to 30 s; the main loop NOT
    // You can stop monitoring the supervisor in the meantime.
    {
        let cfg_tunel = cfg.clone();
        std::thread::spawn(move || {
            let mut ultimo = std::time::Instant::now();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(5));
                if crate::ctl::is_paused(&cfg_tunel.prefix) {
                    return;
                }
                if ultimo.elapsed().as_secs() >= intervalo_tunel {
                    ultimo = std::time::Instant::now();
                    vigila_tunel(&cfg_tunel);
                }
            }
        });
    }

    loop {
        std::thread::sleep(std::time::Duration::from_secs(intervalo));
        if crate::ctl::is_paused(&cfg.prefix) {
            super::log_linea(&cfg, "keeper: PAUSED sentinel detected; exiting cleanly");
            std::process::exit(0);
        }
        match supervisor_state(&cfg) {
            procs::EstadoPid::Vivo => {
                // Supervisor lives: NOTHING is relaunched.  If the sweep is
                // conclusive and there is more than one, the leftovers are killed.
                matar_duplicados(&cfg);
            }
            procs::EstadoPid::Muerto => {
                super::log_linea(&cfg, "keeper: el supervisor no esta vivo: lo relanzo");
                if relaunch_supervisor(&cfg) {
                    std::thread::sleep(std::time::Duration::from_secs(reintento));
                    match supervisor_state(&cfg) {
                        procs::EstadoPid::Vivo => {
                            super::log_linea(&cfg, "keeper: supervisor relanzado");
                        }
                        procs::EstadoPid::Inconcluyente => {
                            super::log_linea(
                                &cfg,
                                "keeper: AVISO: el supervisor se lanzo pero no se puede comprobar si vive",
                            );
                        }
                        _ => super::log_linea(&cfg, "keeper: AVISO: el supervisor no arranco"),
                    }
                }
            }
            procs::EstadoPid::Inconcluyente => {
                // GOLDEN RULE: INCONCLUSIVE verification ⇒ NOT relaunched
                // NOTHING.  We prefer to be left without a supervisor than to have six:
                // a false positive cures itself, a false negative
                // multiplica.
                super::log_linea(
                    &cfg,
                    "keeper: no se puede comprobar si el supervisor vive (cmdline ilegible): NO relanzo",
                );
            }
            procs::EstadoPid::SinRegistro => {
                // Without PID file: the scan decides (within
                // `estado_supervisor`); aquí no hay nada que hacer.
            }
        }
    }
}

/// Relaunch the supervisor (the native binary, or the Magisk script if the
/// native runtime is not installed yet).
///
/// MEASURED (2026-11-28): Magisk runs EVERY executable of
/// `/data/adb/service.d/`, so the supervisor "backup"
/// (`99-megadaemon.sh.bak-50k`) was a **SECOND supervisor**: the two
/// fought over the daemon ("daemon not responding /health (failure 3/3)" every
/// ~5 min) y el viejo relanzaba el túnel `mcp-legacy` en bucle (MEASURED: 12
/// reboots/15 min) against a port (8765) that no one was listening to.
pub fn relaunch_supervisor(cfg: &Config) -> bool {
    // 1) The native runtime (if already installed): `megadaemon-movil
    //    supervise`.
    let nativo = cfg.prefix.join("megadaemon-movil");
    if super::supervisor::es_ejecutable(&nativo) {
        let mut cmd = std::process::Command::new(&nativo);
        cmd.arg("supervise");
        cmd.env_clear();
        for (k, v) in cfg.entorno_del_hijo(false) {
            cmd.env(k, v);
        }
        cmd.env("PATH", "/system/bin:/system/xbin");
        cmd.stdin(std::process::Stdio::null());
        cmd.stdout(std::process::Stdio::null());
        cmd.stderr(std::process::Stdio::null());
        super::supervisor::desensillar_publica(&mut cmd);
        // MEASURED (2026-12-06, mobile): 207 ZOMBIES.  The Child was released WITHOUT
        // wait => each relaunched supervisor left a zombie, and the reaper
        // del daemon (sys/reaper.rs:59, "if ppid != yo { continue }") solo
        // recoge SUS propios hijos => los del keeper se acumulaban para
        // always.  Now a thread waits for the child (the same pattern used
        // supervisor.rs with the local engine).
        // The value of the match is the boolean "started": the block of the
        // "if" has to end in (), so the match is saved in a
        // variable and is returned explicitly.
        let arrancado = match cmd.spawn() {
            Ok(mut hijo) => {
                std::thread::spawn(move || {
                    let _ = hijo.wait();
                });
                true
            }
            Err(_) => false,
        };
        return arrancado;
    }
    // 2) El script de Magisk (legacy).
    let script = super::RUTA_SUPERVISOR_CANONICO;
    if !std::path::Path::new(script).exists() {
        super::log_linea(
            cfg,
            &format!("keeper: ERROR: no existe {script} (no se puede relanzar)"),
        );
        return false;
    }
    let mut cmd = std::process::Command::new("sh");
    cmd.arg(script);
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());
    super::supervisor::desensillar_publica(&mut cmd);
    // The same anti-zombie as in the native branch (above).
    match cmd.spawn() {
        Ok(mut hijo) => {
            std::thread::spawn(move || {
                let _ = hijo.wait();
            });
            true
        }
        Err(_) => false,
    }
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("md-f1-keeper-{}-{}", std::process::id(), nombre));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn sin_registro_el_supervisor_esta_muerto() {
        let dir = temporal("muerto");
        let cfg = Config::en_prefijo(&dir);
        // No latch, no PID file and sweep (conclusive)
        // does not find any dead supervisor ⇒.
        assert_eq!(supervisor_state(&cfg), procs::EstadoPid::Muerto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_cerrojo_tomado_dice_que_el_supervisor_vive() {
        let dir = temporal("cerrojo");
        let cfg = Config::en_prefijo(&dir);
        // We take the position (as the supervisor does when starting out).
        assert_eq!(procs::lock_toma(&cfg.lock_supervisor), procs::Toma::Tomado);
        assert_eq!(supervisor_state(&cfg), procs::EstadoPid::Vivo);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn matar_duplicados_no_hace_nada_con_un_solo_supervisor() {
        let dir = temporal("uno");
        let cfg = Config::en_prefijo(&dir);
        let muertos = matar_duplicados(&cfg);
        assert!(muertos.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_guardian_no_lanza_procesos_al_sondear() {
        let src = include_str!("keeper.rs");
        let codigo = src.split("#[cfg(test)]").next().unwrap_or(src);
        let sondeo = codigo.split("pub fn supervisor_state").nth(1).unwrap_or("");
        let sondeo = sondeo.split("pub fn ").nth(1).unwrap_or("");
        assert!(
            !sondeo.contains("process::Command"),
            "el sondeo del guardián no debe lanzar procesos"
        );
    }
}
