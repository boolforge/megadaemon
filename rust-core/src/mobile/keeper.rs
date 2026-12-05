//! `keeper` — el **guardián del supervisor** (el replacement de
//! `97-megadaemon-keeper.sh`).
//!
//! POR QUÉ EXISTE
//! ---------------
//! MEASURED (2026-11-23, móvil Samsung del usuario): el supervisor es lo único
//! que relanza el daemon si éste muere.  Si el supervisor **también** muere,
//! el móvil se queda sin daemon Y sin supervisor: el túnel de Cloudflare
//! sigue vivo (lo sostiene otro script de `service.d`) pero responde 502
//! para siempre, y no hay quien reinstale nada.  MEASURED: **1644 reinicios**
//! del daemon por un falso positivo del watchdog, y después el supervisor
//! murió sin dejar NADIE que lo resucitara ⇒ móvil inalcanzable hasta un
//! reinicio manual.
//!
//! Este módulo es el guardián del guardián: cada 60 s comprueba que el
//! supervisor siga vivo y, si no, lo relanza.  Es un **hermano** del
//! supervisor (lo lanza Magisk, no el supervisor), así que no hereda su
//! entorno ni muere con él.
//!
//! LAS REGLAS (medidas, no supuestas)
//! ----------------------------------
//! * **NO** reinicia el daemon directamente: de eso se encarga el supervisor.
//! * Espera a que el sistema se asiente antes de actuar.
//! * Es **idempotente**: si ya hay un supervisor, no hace nada.
//! * Si la comprobación es **INCONCLUYENTE**, NO relanza NADA (regla de
//!   oro: es preferible quedarse sin supervisor a tener seis).
//! * Si el barrido es **CONCLUYENTE** y hay más de un supervisor, se queda
//!   el canónico y se matan los sobrantes.
//!
//! CONTRATO DE SALIDA (lo que el root enchufa en el CLI)
//! -----------------------------------------------------
//! * [`correr`] — el bucle del guardián (`megadaemon-movil keeper`).
//!   **No returns**.
//! * [`estado_supervisor`] — el estado del supervisor (3 estados).
//! * [`matar_duplicados`] — deja UN solo supervisor vivo.

use super::{roles, Config};
use crate::procs;

/// El estado de un actor con fichero de PID.
pub type EstadoActor = procs::EstadoPid;

/// ¿Está vivo el supervisor?
///
/// La respuesta tiene **tres** estados (como los del shell):
///
/// * [`procs::EstadoPid::Vivo`] — demostrado (cerrojo o fichero de PID).
/// * [`procs::EstadoPid::Muerto`] — demostrado (no hay nadie).
/// * [`procs::EstadoPid::Inconcluyente`] — **no se puede saber** ⇒ el
///   guardián NO relanza nada.
///
/// MEASURED (2026-11-28): el guardián decidía si el supervisor vivía
/// **leyendo el `cmdline`**; con SELinux no se puede leer ⇒ falso negativo
/// ⇒ relanzaba el supervisor DETRÁS del vivo ⇒ 4 supervisores, 5
/// `cloudflared`, 4 watchdogs, 6 daemons y `load1=58`.
pub fn estado_supervisor(cfg: &Config) -> EstadoActor {
    // Las señales SIN cmdline mandan: el cerrojo (quién tiene el puesto) y
    // el fichero de PID (pid + starttime).
    let cerrojo = procs::lock_estado(&cfg.lock_supervisor);
    let pid = procs::pid_estado(&cfg.pid_supervisor);
    if cerrojo == procs::EstadoCerrojo::Vivo {
        return procs::EstadoPid::Vivo;
    }
    if pid == procs::EstadoPid::Vivo {
        return procs::EstadoPid::Vivo;
    }
    // El cerrojo libre Y el PID registrado ya no existen => muerto (prueba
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
/// MEASURED (2026-11-28): con 4 supervisores vivos, cada uno relanzaba el
/// daemon mientras otro lo mataba ⇒ bucle de reinicios ("el daemon no
/// responde /health (fallo 3/3)" cada ~5 min).
///
/// Antes de cada `kill` se **relee el `cmdline`**: si ya no se puede leer,
/// NO se mata (el PID podría ser ya otro proceso).
///
/// Devuelve los PIDs matados.
pub fn matar_duplicados(cfg: &Config) -> Vec<i32> {
    let (candidatos, completo) = roles::barrido(roles::RolMovil::Supervisor);
    if !completo || candidatos.len() < 2 {
        return Vec::new();
    }
    // Quién se queda: el que tiene el PUESTO (el cerrojo), si no el del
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
    crate::effective_config::u64_de("movil.keeper_intervalo_tunel_s", 120)
}

/// How many failed probes in a row before the tunnel is relaunched.
fn keeper_fallos_tunel() -> u32 {
    crate::effective_config::u64_de("movil.keeper_fallos_tunel", 3).max(1) as u32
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

/// Watches the tunnel and relaunches it when it is really dead.
///
/// The rule is the same as with the supervisor: INCONCLUSIVE means DO
/// NOTHING.  A URL that is not known yet is not a dead tunnel.
fn vigila_tunel(cfg: &Config, fallos: &mut u32) {
    match estado_tunel(cfg) {
        EstadoTunel::Vivo(code) => {
            if *fallos > 0 {
                super::log_linea(
                    cfg,
                    &format!("keeper: el tunel vuelve a contestar (HTTP {code})"),
                );
                *fallos = 0;
            }
        }
        EstadoTunel::SinUrl => {
            *fallos = 0;
        }
        EstadoTunel::Muerto(motivo) => {
            *fallos = *fallos.saturating_add(1);
            if *fallos < keeper_fallos_tunel() {
                super::log_linea(
                    cfg,
                    &format!("keeper: el tunel no contesta ({motivo}): fallo {fallos}"),
                );
                return;
            }
            *fallos = 0;
            super::log_linea(
                cfg,
                &format!("keeper: el tunel esta muerto ({motivo}): lo relanzo"),
            );
            for a in relanzar_tunel(cfg) {
                super::log_linea(cfg, &format!("keeper: {a}"));
            }
        }
    }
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
        super::numero_de_entorno("KEEPER_START_WAIT").unwrap_or_else(|| keeper_espera_inicio_s());
    let intervalo =
        super::numero_de_entorno("KEEPER_INTERVAL").unwrap_or_else(|| keeper_intervalo_s());
    let reintento = super::numero_de_entorno("KEEPER_RETRY_WAIT")
        .unwrap_or_else(|| keeper_espera_reintento_s());
    std::thread::sleep(std::time::Duration::from_secs(espera));

    // The TUNNEL: nobody watched it (MEASURED 2026-12-05: the phone was
    // invisible for hours with the cloudflared alive and the hostname
    // burnt).  The keeper is a separate process, so it survives the daemon
    // and it is the one that can bring the tunnel back.
    let intervalo_tunel = keeper_intervalo_tunel_s();
    let mut ultimo_tunel = std::time::Instant::now();
    let mut fallos_tunel: u32 = 0;

    loop {
        std::thread::sleep(std::time::Duration::from_secs(intervalo));
        match estado_supervisor(&cfg) {
            procs::EstadoPid::Vivo => {
                // El supervisor vive: no se relanza NADA.  Si el barrido es
                // concluyente y hay más de uno, se matan los sobrantes.
                matar_duplicados(&cfg);
            }
            procs::EstadoPid::Muerto => {
                super::log_linea(&cfg, "keeper: el supervisor no esta vivo: lo relanzo");
                if relanzar_supervisor(&cfg) {
                    std::thread::sleep(std::time::Duration::from_secs(reintento));
                    match estado_supervisor(&cfg) {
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
                // Sin fichero de PID: el barrido decide (dentro de
                // `estado_supervisor`); aquí no hay nada que hacer.
            }
        }
        if ultimo_tunel.elapsed().as_secs() >= intervalo_tunel {
            ultimo_tunel = std::time::Instant::now();
            vigila_tunel(&cfg, &mut fallos_tunel);
        }
    }
}

/// Relanza el supervisor (el binario nativo, o el script de Magisk si el
/// runtime nativo todavía no está instalado).
///
/// MEASURED (2026-11-28): Magisk ejecuta TODO lo ejecutable de
/// `/data/adb/service.d/`, así que la "copia de seguridad" del supervisor
/// (`99-megadaemon.sh.bak-50k`) era un **SEGUNDO supervisor**: los dos se
/// peleaban por el daemon ("el daemon no responde /health (fallo 3/3)" cada
/// ~5 min) y el viejo relanzaba el túnel `mcp-legacy` en bucle (MEASURED: 12
/// reinicios/15 min) contra un puerto (8765) que nadie escuchaba.
pub fn relanzar_supervisor(cfg: &Config) -> bool {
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
        return cmd.spawn().is_ok();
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
    cmd.spawn().is_ok()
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
        assert_eq!(estado_supervisor(&cfg), procs::EstadoPid::Muerto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_cerrojo_tomado_dice_que_el_supervisor_vive() {
        let dir = temporal("cerrojo");
        let cfg = Config::en_prefijo(&dir);
        // Tomamos el puesto (como hace el supervisor al arrancar).
        assert_eq!(procs::lock_toma(&cfg.lock_supervisor), procs::Toma::Tomado);
        assert_eq!(estado_supervisor(&cfg), procs::EstadoPid::Vivo);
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
            .split("pub fn estado_supervisor")
            .nth(1)
            .unwrap_or("");
        let sondeo = sondeo.split("pub fn ").nth(1).unwrap_or("");
        assert!(
            !sondeo.contains("process::Command"),
            "el sondeo del guardián no debe lanzar procesos"
        );
    }
}
