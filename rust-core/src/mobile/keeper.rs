//! `keeper` — the **guardian of the supervisor** (the replacement for
//! `97-megadaemon-keeper.sh`).
//!
//! POR QUÉ EXISTE
//! ---------------
 //! MEASURED (2026-11-23, user's Samsung mobile): the supervisor is the only thing
 //! which relaunches the daemon if it dies.  If the supervisor **also** dies,
 //! the mobile is left without a daemon AND without a supervisor: the Cloudflare tunnel
 //! still alive (held by another `service.d` script) but responds 502
 //! forever, and there is no one to reinstall anything.  MEASURED: **1644 resets**
 //! from the daemon due to a false positive from the watchdog, and then the supervisor
 //! died without leaving ANYONE to resurrect him ⇒ mobile phone unreachable up to a
//! reinicio manual.
//!
 //! This module is the guardian of the guardian: every 60 s it checks that the
//! supervisor siga vivo y, si no, lo relanza.  Es un **hermano** del
//! supervisor (lo lanza Magisk, no el supervisor), así que no hereda su
//! entorno ni muere con él.
//!
//! LAS REGLAS (medidas, no supuestas)
//! ----------------------------------
//! * **NO** reinicia el daemon directamente: de eso se encarga el supervisor.
 //! * Wait for the system to settle before acting.
 //! * It is **idempotent**: if there is already a supervisor, it does nothing.
 //! * If the check is **INCONCLUSIVE**, DO NOT repeat ANYTHING (rule of
//!   oro: es preferible quedarse sin supervisor a tener seis).
 //! * If the sweep is **CONCLUSIVE** and there is more than one supervisor, it remains
 //!   the canonical and the leftovers are killed.
//!
//! CONTRATO DE SALIDA (lo que el root enchufa en el CLI)
//! -----------------------------------------------------
 //! * [`run`] — the keeper loop (`megadaemon-movil keeper`).
//!   **No returns**.
 //! * [`supervisor_status`] — the status of the supervisor (3 states).
//! * [`matar_duplicados`] — deja UN solo supervisor vivo.

use super::{roles, Config};
use crate::procs;
use crate::self_repair::Sistema;

/// El estado de un actor con fichero de PID.
pub type EstadoActor = procs::EstadoPid;

/// ¿Está vivo el supervisor?
 ///
/// La respuesta tiene **tres** estados (como los del shell):
///
/// * [`procs::EstadoPid::Vivo`] — demostrado (cerrojo o fichero de PID).
 /// * [`procs::EstadoPid::Muerto`] — demonstrated (there is no one).
/// * [`procs::EstadoPid::Inconcluyente`] — **no se puede saber** ⇒ el
///   guardián NO relanza nada.
 ///
 /// MEASURED (2026-11-28): the guardian decided if the supervisor lived
 /// **reading the `cmdline`**; with SELinux it cannot be read ⇒ false negative
/// ⇒ relanzaba el supervisor DETRÁS del vivo ⇒ 4 supervisores, 5
/// `cloudflared`, 4 watchdogs, 6 daemons y `load1=58`.
 pub fn supervisor_state(cfg: &Config) -> EstadoActor {
     // The signals WITHOUT cmdline command: the bolt (who has the position) and
    // el fichero de PID (pid + starttime).
    let cerrojo = procs::lock_estado(&cfg.lock_supervisor);
    let pid = procs::pid_estado(&cfg.pid_supervisor);
    if cerrojo == procs::EstadoCerrojo::Vivo {
        return procs::EstadoPid::Vivo;
    }
    if pid == procs::EstadoPid::Vivo {
        return procs::EstadoPid::Vivo;
     }
     // The free latch AND the registered PID no longer exist => dead (test
    // sin cmdline: todo supervisor toma el cerrojo al arrancar).
    if cerrojo == procs::EstadoCerrojo::Libre && pid == procs::EstadoPid::Muerto {
        return procs::EstadoPid::Muerto;
    }
    // Sin pruebas claras: decide el barrido, y SÓLO si es CONCLUYENTE.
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

/// Deja **UN SOLO** supervisor vivo y mata los sobrantes.
 ///
 /// MEASURED (2026-11-28): with 4 supervisors alive, each one relaunched the
/// daemon mientras otro lo mataba ⇒ bucle de reinicios ("el daemon no
/// responde /health (fallo 3/3)" cada ~5 min).
 ///
 /// Before each `kill` the `cmdline` is **reread**: if it can no longer be read,
/// NO se mata (el PID podría ser ya otro proceso).
///
/// Devuelve los PIDs matados.
pub fn matar_duplicados(cfg: &Config) -> Vec<i32> {
    let (candidatos, completo) = roles::barrido(roles::RolMovil::Supervisor);
    if !completo || candidatos.len() < 2 {
        return Vec::new();
     }
     // Who stays: the one who has the POSITION (the lock), if not the one in charge
    // fichero de PID, si no el más antiguo.  NUNCA se matan todos.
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
        // El cmdline se relee JUSTO antes del kill.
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

/// El bucle del guardián.
 ///
/// **No returns**: termina el proceso (como el `while true` del shell).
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
    // MEASURED (2026-12-06, movil SM-G998B): el tunel murio a las 22:44Z
    // (HTTP 530, "Origin DNS error") y NADIE lo relanzo en 6 MINUTOS: el
    // guardianNn vigilaba el tunel cada 120 s y hacian falta 3 fallos
    // (3 x 120 s = 6 min a ciegas).  Con este tope la ventana a ciegas es de
    // 30 s como maximo.  El knob puede BAJAR el valor, pero no subirlo por
    // encima del tope: cuando el root baje el default canonico a 30 en
    // effective_config.rs, este tope puede desaparecer.
    crate::effective_config::u64_de("movil.keeper_intervalo_tunel_s", 30).min(30)
}

/// How many failed probes in a row before the tunnel is relaunched.
fn keeper_fallos_tunel() -> u32 {
    // MEASURED (2026-12-06): 3 fallos x 120 s = 6 minutos a ciegas (el movil
    // quedo INALCANZABLE: el tunel dio 530 a las 22:44Z y el canal dejo de
    // publicar a las 22:39:20Z).  Con 2 fallos x 30 s la puerta de entrada
    // vuelve en 1 minuto.  Mismo tope de seguridad que el intervalo: el knob
    // puede bajarlo, no subirlo.
    crate::effective_config::u64_de("movil.keeper_fallos_tunel", 2).clamp(1, 2) as u32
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
    match sis.sondear(&quick) {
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
pub fn relanzar_tunel(cfg: &Config) -> Vec<String> {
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
        // None => la URL se lee de <state-dir>/tunnel.url (la ruta del
        // propio daemon: el guardian y el daemon coinciden en la URL).
        url: None,
        state_dir: cfg.state_dir().to_path_buf(),
        failures: keeper_fallos_tunel(),
        timeout: std::time::Duration::from_secs(keeper_timeout_tunel_s()),
        // El cloudflared del PREFIJO (medido en el movil: 29.138.256 B en
        // /data/adb/megadaemon), NO el de Termux.
        cloudflared_bin: cfg.prefix.join("cloudflared"),
        tunnel_target: format!("http://127.0.0.1:{}", cfg.port),
        // El MISMO cerrojo que usan el supervisor y el shell: dos actores
        // relanzando a la vez dejarian DOS cloudflareds peleando.
        lock_path: Some(cfg.lock_cloudflared.clone()),
        ..Default::default()
    });
    super::log_linea(cfg, &format!("keeper: {}", decision.detail));
}

pub fn correr(cfg: &Config) -> ! {
     let cfg = cfg.clone();
    // El puesto del keeper (UNO solo).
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
    // dar margen para que el supervisor se instale y el sistema se asiente.
    let espera =
        super::numero_de_entorno("KEEPER_START_WAIT").unwrap_or_else(keeper_espera_inicio_s);
    let intervalo =
        super::numero_de_entorno("KEEPER_INTERVAL").unwrap_or_else(keeper_intervalo_s);
    let reintento = super::numero_de_entorno("KEEPER_RETRY_WAIT")
        .unwrap_or_else(keeper_espera_reintento_s);
    std::thread::sleep(std::time::Duration::from_secs(espera));

    // The TUNNEL: nobody watched it (MEASURED 2026-12-05: the phone was
    // invisible for hours with the cloudflared alive and the hostname
    // burnt).  The keeper is a separate process, so it survives the daemon
    // and it is the one that can bring the tunnel back.
    let intervalo_tunel = keeper_intervalo_tunel_s();
    // El tunel va en un HILO APARTE: el sondeo tarda hasta 10 s y el
    // relanzado espera a la URL nueva hasta 30 s; el bucle principal NO
    // puede dejar de vigilar al supervisor mientras tanto.
    {
        let cfg_tunel = cfg.clone();
        std::thread::spawn(move || {
            let mut ultimo = std::time::Instant::now();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(5));
                if ultimo.elapsed().as_secs() >= intervalo_tunel {
                    ultimo = std::time::Instant::now();
                    vigila_tunel(&cfg_tunel);
                }
            }
        });
    }

    loop {
        std::thread::sleep(std::time::Duration::from_secs(intervalo));
        match supervisor_state(&cfg) {
            procs::EstadoPid::Vivo => {
                 // Supervisor lives: NOTHING is relaunched.  If the sweep is
                // concluyente y hay más de uno, se matan los sobrantes.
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
                // REGLA DE ORO: comprobación INCONCLUYENTE ⇒ NO se relanza
                // NADA.  Preferimos quedarnos sin supervisor a tener seis:
                // un falso positivo se cura solo, un falso negativo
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
/// runtime nativo todavía no está instalado).
///
 /// MEASURED (2026-11-28): Magisk runs EVERY executable of
/// `/data/adb/service.d/`, así que la "copia de seguridad" del supervisor
 /// (`99-megadaemon.sh.bak-50k`) was a **SECOND supervisor**: the two
/// peleaban por el daemon ("el daemon no responde /health (fallo 3/3)" cada
/// ~5 min) y el viejo relanzaba el túnel `mcp-legacy` en bucle (MEASURED: 12
/// reinicios/15 min) contra un puerto (8765) que nadie escuchaba.
 pub fn relaunch_supervisor(cfg: &Config) -> bool {
    // 1) El runtime nativo (si ya está instalado): `megadaemon-movil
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
        // MEASURED (2026-12-06, movil): 207 ZOMBIES.  El Child se soltaba SIN
        // esperar => cada supervisor relanzado dejaba un zombie, y el reaper
        // del daemon (sys/reaper.rs:59, "if ppid != yo { continue }") solo
        // recoge SUS propios hijos => los del keeper se acumulaban para
        // siempre.  Ahora un hilo espera al hijo (el mismo patron que usa
        // supervisor.rs con el motor local).
        // El valor del match es el booleano "arrancado": el bloque del
        // "if" tiene que terminar en (), asi que el match se guarda en una
        // variable y se devuelve explicitamente.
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
    // El mismo anti-zombie que en la rama nativa (arriba).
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
        // No hay cerrojo, no hay fichero de PID y el barrido (concluyente)
        // no encuentra ningún supervisor ⇒ muerto.
        assert_eq!(supervisor_state(&cfg), procs::EstadoPid::Muerto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_cerrojo_tomado_dice_que_el_supervisor_vive() {
        let dir = temporal("cerrojo");
        let cfg = Config::en_prefijo(&dir);
        // Tomamos el puesto (como hace el supervisor al arrancar).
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
        let sondeo = codigo
            .split("pub fn supervisor_state")
            .nth(1)
            .unwrap_or("");
        let sondeo = sondeo.split("pub fn ").nth(1).unwrap_or("");
        assert!(
            !sondeo.contains("process::Command"),
            "el sondeo del guardián no debe lanzar procesos"
        );
    }
}
