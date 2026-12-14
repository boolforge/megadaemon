//! `supervisor` — the **supervisor loop** and **tunnel management
//! fusionada** (el replacement de `99-megadaemon.sh` + `98-cloudflared.sh`
//! + `tunnel-watchdog.sh`).
//!
//! WHY THE SUPERVISOR AND THE WATCHDOG FUSE
//! ---------------------------------------------
//! MEASURED (2026-11-28, Samsung+Magisk mobile): the supervisor, the `98` and the
//! watchdog of the tunnel **relaunched the tunnel BETWEEN THEM** (each
//! relaunch regenerates the public Cloudflare hostname and blinds
//! the entire fleet) and the guardian multiplied the entire stack (4
//! supervisores, 5 `cloudflared`, 4 watchdogs, 6 daemons, `load1=58`).
//!
//! Here there is **a single actor** in the tunnel, with **a single bolt**
//! ([`Config::lock_cloudflared`]), y el "túnel" y el "watchdog" son el
//! same loop.  The `98-cloudflared.sh` and `tunnel-watchdog.sh` are
//! **remove** from the stack (your Magisk scripts are the *front-end*; the logic
//! lives here).
//!
//! THE SWEEP: ZERO FORKS
//! -----------------------
//! MEASURED (2026-11-30, mobile): shell sweep read `cmdline` from
//! 849 procesos con **un `tr` POR CADA UNO** ⇒ ~850 forks por barrido × 4
//! scripts × cada 60 s ⇒ `load1=26`, dos `tr` colgados al 97 % de CPU y
//! **el daemon muerto**.  Aquí el barrido es [`crate::procs::procesos`]:
//! **una** lectura de `/proc` y **cero** procesos hijos.
//!
//! OUTPUT CONTRACT (what root plugs into the CLI)
//! -----------------------------------------------------
//! * [`correr`] — el bucle completo del supervisor (`megadaemon-movil
//!   supervise`).  **No returns**: termina el proceso.
//! * [`correr_tunel`] — only the tunnel loop (`megadaemon-movil tunnel`),
//! for when the tunnel wants to separate from the supervisor.
//! * [`estado_daemon`] — el estado del daemon (3 estados).
//! * [`arrancar_daemon`] — arranca el daemon y devuelve su PID.
//! * [`asegurar_tunel`] — una vuelta del gestor del túnel.
//! * [`write_url`] / [`write_state`] — los ficheros que lee el usuario.

use super::{roles, Config, Sonda, SondaReal};
use crate::procs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Status of an actor with PID file.
///
/// It is the **same** type as [`crate::procs`] ⇒ the native runtime and the
/// legacy respect each other during the transition.
pub type EstadoActor = procs::EstadoPid;

/// State of an actor with PID file (readable alias).
pub const VIVO: EstadoActor = procs::EstadoPid::Vivo;
/// The actor is dead (proven).
pub const MUERTO: EstadoActor = procs::EstadoPid::Muerto;
/// You can't know ⇒ **don't touch anything** (golden rule).
pub const INCONCLUYENTE: EstadoActor = procs::EstadoPid::Inconcluyente;
/// There is no PID file.
pub const SIN_REGISTRO: EstadoActor = procs::EstadoPid::SinRegistro;

// ---------------------------------------------------------------------------
// EL DAEMON
// ---------------------------------------------------------------------------

/// The result of starting the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arranque {
    /// The daemon booted (and is still alive after 3 seconds).  Bring your PID.
    Vivo(i32),
    /// Fast failure: retry with backoff.  Take the reason.
    Reintentar(String),
    /// Code failure: wait 5 min and retry (supervisor **does not**
    /// never gives up).  Take the reason.
    Parar(String),
}

/// The state of the daemon (three states, like the shell).
///
/// MEASURED (2026-11-28): the "is he alive?" was answered by reading the
/// `cmdline`; con SELinux no se puede leer ⇒ falso negativo ⇒ el guardián
/// relanzaba el supervisor DETRÁS del vivo (4 supervisores, `load1=58`).
/// Ahora: **fichero de PID + cerrojo** (sin `/proc`) y, sólo como segunda
/// opinion, a **native sweep** (zero forks).
pub fn estado_daemon(cfg: &Config) -> EstadoActor {
    match procs::pid_estado(&cfg.pid_daemon) {
        procs::EstadoPid::Vivo => return procs::EstadoPid::Vivo,
        procs::EstadoPid::Muerto => {
            // Our daemon no longer exists: there may be another one (the one that started
            // the installer) ⇒ it is searched and **adopted**.
        }
        _ => {
            // No registration or illegible: decides the sweep, and ONLY if it is
            // CONCLUSIVE ("could not be read" is NOT "does not exist").
        }
    }
    let (candidatos, completo) = roles::barrido(roles::RolMovil::Daemon);
    if let Some(p) = candidatos.first() {
        let _ = procs::pid_escribe(&cfg.pid_daemon, p.pid);
        return procs::EstadoPid::Vivo;
    }
    if completo {
        procs::EstadoPid::Muerto
    } else {
        procs::EstadoPid::Inconcluyente
    }
}

/// Arranca el daemon (`megadaemon-core cockpit <puerto>`).
///
/// MEASURED (2026-11-23): el daemon se lanzaba **desacoplado** (`setsid
/// nohup`) so that it would not die when closing Termux or the shell session that
/// he threw it.  Here we do the same with `setsid()` in the child (a `fork`
/// **by bootstrap**, not by polling).
///
/// MEASURED (2026-11-21): the API key and the rest of the secrets are read from a
/// fichero `600`, **NUNCA** de la línea de comandos (quedaría en
/// `/proc/*/cmdline`).  That is why the child's environment keeps the file of
/// environment and the command line **does not** carry any secrets.
pub fn arrancar_daemon(cfg: &Config) -> Arranque {
    // --- el binario -------------------------------------------------------
    if !cfg.bin.exists() {
        // MEASURED (2026-11-23): `/data/local/tmp` es VOLATIL; si el binario
        // is there, it is migrated to the persistent prefix.
        let legacy = Path::new("/data/local/tmp/megadaemon/megadaemon-core");
        if legacy.exists() {
            let _ = std::fs::create_dir_all(&cfg.prefix);
            let _ = std::fs::copy(legacy, &cfg.bin);
            let _ = set_ejecutable(&cfg.bin);
            super::log_linea(
                cfg,
                &format!(
                    "migrado el binario de {} a {}",
                    legacy.display(),
                    cfg.prefix.display()
                ),
            );
        }
    }
    if !cfg.bin.exists() {
        // MEASURED (2026-11-20): during an installation the binary can
        // estar AUSENTE (la ventana del `mv`); eso NO es un fallo de
        // boot ⇒ wait for deployment.
        let en_curso =
            cfg.bin.with_extension("new").exists() || cfg.bin.with_extension("restore").exists();
        if en_curso {
            return Arranque::Reintentar(format!(
                "{} ausente pero hay un despliegue en curso: se espera",
                cfg.bin.display()
            ));
        }
        return Arranque::Reintentar(format!("no existe {}", cfg.bin.display()));
    }
    if !es_ejecutable(&cfg.bin) {
        set_ejecutable(&cfg.bin);
        if !es_ejecutable(&cfg.bin) {
            return Arranque::Reintentar(format!(
                "{} existe pero no se puede hacer ejecutable",
                cfg.bin.display()
            ));
        }
        super::log_linea(
            cfg,
            "AVISO: el binario no era ejecutable; chmod 755 aplicado",
        );
    }

    // --- the start --------------------------------------------------------------
    let mut cmd = std::process::Command::new(&cfg.bin);
    cmd.arg("cockpit").arg(cfg.port.to_string());
    cmd.env_clear();
    for (k, v) in cfg.entorno_del_hijo(true) {
        cmd.env(k, v);
    }
    cmd.env("PATH", "/system/bin:/system/xbin");
    cmd.stdin(std::process::Stdio::null());
    if let Some(log) = abrir_log(&cfg.log) {
        // MEASURED (2026-12-12, the audit): the second abrir_log was unwrap()ed.
        // On Android the second open can fail (EMFILE: the fd limit is low and
        // the daemon holds many) and the panic killed the SUPERVISOR, the only
        // entry door of the phone.  The handle is cloned once (stdout and
        // stderr also share the offset now) and a failure falls back to null.
        let clon = log.try_clone();
        cmd.stdout(std::process::Stdio::from(log));
        match clon {
            Ok(c) => {
                cmd.stderr(std::process::Stdio::from(c));
            }
            Err(e) => {
                eprintln!("supervisor: the log could not be duplicated for stderr: {e}");
                cmd.stderr(std::process::Stdio::null());
            }
        }
    }
    // `setsid`: the daemon goes to its own session (does not receive the SIGHUP from the
    // terminal).
    //
    // MEASURED (2026-12-06, mobile): the comment here said that the
    // daemon "NO es hijo del supervisor" => FALSO.  `setsid` no cambia la
    // parent-child relationship (session and process group only): the daemon
    // He is STILL the supervisor's son, so if no one expects him, every
    // Dead daemon leaves a ZOMBIE (207 measured).
    desensillar_publica(&mut cmd);
    let mut hijo = match cmd.spawn() {
        Ok(p) => p,
        Err(e) => return Arranque::Reintentar(format!("arrancar el daemon: {e}")),
    };
    let pid = hijo.id() as i32;
    // A thread waits for the son: this is how it is reaped and does not leave zombies.
    // It is the same pattern that the local engine already uses (further down in this
    // fichero).
    std::thread::spawn(move || {
        let _ = hijo.wait();
    });
    super::log_linea(
        cfg,
        &format!(
            "megadaemon-core arrancado PID {pid} (cockpit en 127.0.0.1:{}, instancia=samsung/primary)",
            cfg.port
        ),
    );

    // MEASURED (2026-11-25): with the sha16 of the binary you know at a glance
    // what CODE is in service.
    let reinicios = cfg.prefix.join("reinicios.log");
    let _ = std::fs::write(
        &reinicios,
        format!(
            "[{}] arrancado PID {pid} puerto={} sha16={}\n",
            super::ahora_iso(),
            cfg.port,
            sha16(&cfg.bin)
        ),
    );

    // MEASURED (2026-11-23): `lmkd` killed the daemon (the one that uses the most RAM) and
    // with it the tunnel fell (502 = origin fallen) ⇒ the entire fleet fell.
    // Negative `oom_score_adj` leaves you as the LAST victim.
    let _ = std::fs::write(format!("/proc/{pid}/oom_score_adj"), "-800");

    // Is he still alive at 3s?  If he dies immediately it is not a fault of
    // network: It's a boot failure (broken binary, template busting).
    std::thread::sleep(Duration::from_secs(espera_arranque_s()));
    if !procs::vivo(pid) {
        return Arranque::Reintentar(format!("megadaemon-core ha muerto al arrancar (PID {pid})"));
    }
    if procs::pid_escribe(&cfg.pid_daemon, pid).is_ok() {
        super::log_linea(
            cfg,
            &format!(
                "daemon registrado en {} (PID {pid})",
                cfg.pid_daemon.display()
            ),
        );
    }
    write_state(
        cfg,
        &format!("OK: cockpit vivo en http://localhost:{}/", cfg.port),
    );
    write_url(cfg);
    Arranque::Vivo(pid)
}

/// **auto-rollback**: if the new binary dies on boot, it is restored
/// the previous one (known-good) and the bad one is marked so that the
/// auto-updater skipped it.
///
/// MEASURED (2026-11-25): When restoring the previous binary, the
/// auto-updater would reinstall the **same** asset (the one that just
/// to die) ⇒ infinite loop of installs and reboots.  That's why you sign up
/// the SHA-256 of the binary that failed.
pub fn auto_rollback(cfg: &Config) -> bool {
    if !cfg.prev_bin.exists() {
        return false;
    }
    super::log_linea(
        cfg,
        &format!(
            "AUTO-ROLLBACK: restaurando el binario anterior ({})",
            cfg.prev_bin.display()
        ),
    );
    // The bad binary is saved (only the last one: the `.bad-*` were accumulated
    // without limit: MEASURED 2026-11-21, 12 files and 104 MB on mobile).
    let marca = format!("{}.bad-{}", cfg.bin.display(), super::ahora());
    let _ = std::fs::copy(&cfg.bin, &marca);
    podar_bad(&cfg.bin, 2);
    // The SHA of the bad binary (so the auto-updater will skip it).
    if let Some(sha) = sha256_hex(&cfg.bin) {
        let destino = cfg.state_dir().join("binario_malo.sha256");
        let _ = std::fs::create_dir_all(cfg.state_dir());
        let _ = crate::util_fs::write_atomic(&destino, sha.as_bytes(), 0o644);
        super::log_linea(
            cfg,
            &format!("binario marcado como malo (sha16 {})", &sha[..16]),
        );
    }
    // The previous one is restored.
    match std::fs::copy(&cfg.prev_bin, &cfg.bin) {
        Ok(_) => {
            super::log_linea(
                cfg,
                &format!(
                    "AUTO-ROLLBACK: binario restaurado (sha16 {})",
                    sha16(&cfg.bin)
                ),
            );
            write_state(cfg, "AUTO-ROLLBACK: binario restaurado; reintentando");
            true
        }
        Err(e) => {
            super::log_linea(cfg, &format!("AUTO-ROLLBACK: no se pudo restaurar: {e}"));
            false
        }
    }
}

/// Deja sólo los `--cuantos` ficheros `.bad-*` más recientes.
fn podar_bad(bin: &Path, cuantos: usize) {
    let dir = bin.parent().unwrap_or_else(|| Path::new("."));
    let nombre = bin
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let prefijo = format!("{nombre}.bad-");
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    let mut candidatos: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for e in entradas.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if !n.starts_with(&prefijo) {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        let Ok(t) = m.modified() else { continue };
        candidatos.push((t, e.path()));
    }
    candidatos.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, ruta) in candidatos.into_iter().skip(cuantos) {
        let _ = std::fs::remove_file(ruta);
    }
}

// ---------------------------------------------------------------------------
// THE FILES THAT THE USER READS
// ---------------------------------------------------------------------------

/// Write the **URL** of the cockpit (what the user opens in the browser).
///
/// MEASURED (2026-11-19, P0): port 9090 is protected by the gate
/// API key y el NAVEGADOR NO PUEDE mandar la cabecera `X-API-Key` ⇒ en
/// Chrome gets a 401 with a JSON error, not the interface.  The URLs that
/// really work are the aliases (80/3000/3030/8090/8080) ⇒ here
/// list **only those that are listening** (if not, the browser gives
/// ERR_CONNECTION_REFUSED).
pub fn write_url(cfg: &Config) {
    let mut texto = String::new();
    texto.push_str("# MegaDaemon - cockpit (generado por el runtime nativo)\n");
    texto.push_str("# ABRE EN EL MOVIL (Chrome) - cualquiera de estos funciona:\n");
    for p in super::puertos_alias_en_escucha() {
        texto.push_str(&format!("UI=http://localhost:{p}/\n"));
    }
    texto.push_str(&format!("HEALTH=http://localhost:{}/health\n", cfg.port));
    texto.push_str("# Cockpit puro (solo loopback, EXIGE cabecera X-API-Key):\n");
    texto.push_str(&format!("RAW=http://127.0.0.1:{}/\n", cfg.port));
    if let Some(tun) = leer_url_tunel(cfg) {
        texto.push_str("# Tunel publico (URL EFIMERA: se regenera al reiniciar el tunel):\n");
        texto.push_str(&format!("PUBLIC={tun}/\n"));
        texto.push_str(&format!("PUBLIC_HEALTH={tun}/health\n"));
    }
    if let Some(p) = cfg.url_file.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let _ = crate::util_fs::write_atomic(&cfg.url_file, texto.as_bytes(), 0o644);
}

/// Writes the **last known line** of the daemon state.
pub fn write_state(cfg: &Config, mensaje: &str) {
    let linea = format!("{} {}\n", super::ahora_iso(), mensaje);
    if let Some(p) = cfg.state_file.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let _ = crate::util_fs::write_atomic(&cfg.state_file, linea.as_bytes(), 0o644);
}

// ---------------------------------------------------------------------------
// THE LOG (rotation) AND THE PRUNING OF CACHES
// ---------------------------------------------------------------------------

/// Main log byte limit (10 MB).
pub const MAX_BYTES_LOG: u64 = 10 * 1024 * 1024;
/// Cuántos logs rotados se conservan (5 ⇒ 50 MB máx.).
pub const KEEP_LOGS: usize = 5;

/// The cap of the size of the main log (bytes).
///
/// MEASURED (2026-12-04): the rotation limit was the constant 10 MB; now
/// the configuration decides when the log is rotated.
pub fn max_bytes_log() -> u64 {
    crate::effective_config::u64_de("red.supervisor_max_bytes_log", MAX_BYTES_LOG)
}

/// How many rotated logs are kept.
pub fn keep_logs() -> usize {
    crate::effective_config::u64_de("red.supervisor_keep_logs", KEEP_LOGS as u64).max(1) as usize
}

/// The basis of the backoff of the supervisor (seconds).
pub fn backoff_base_s() -> u64 {
    crate::effective_config::u64_de("red.supervisor_backoff_base_s", 10)
}

/// The ceiling of the backoff of the supervisor (seconds).
pub fn backoff_max_s() -> u64 {
    crate::effective_config::u64_de("red.supervisor_backoff_max_s", 300)
}

/// The maximum exponent of the backoff of the supervisor.
pub fn backoff_max_exp() -> u32 {
    crate::effective_config::u64_de("red.supervisor_backoff_max_exp", 5).min(63) as u32
}

/// The pause before a failed boot is retried (seconds).
pub fn reintento_s() -> u64 {
    crate::effective_config::u64_de("red.supervisor_reintento_s", 300)
}

/// The wait after the daemon is started (seconds).
pub fn espera_arranque_s() -> u64 {
    crate::effective_config::u64_de("red.supervisor_espera_arranque_s", 3)
}

/// The wait for the health probe of the daemon (seconds).
pub fn espera_salud_s() -> u64 {
    crate::effective_config::u64_de("red.supervisor_espera_salud_s", 1)
}

/// The wait before the tunnel is started again (seconds).
pub fn espera_previo_s() -> u64 {
    crate::effective_config::u64_de("red.supervisor_espera_previo_s", 2)
}

/// Whether a failed probe of the daemon is INSIDE the grace of the start
/// (and therefore is NOT a failure).
///
/// MEASURED (2026-12-06, the phone): during the start the daemon does not
/// answer /health yet and the old code counted it as a failure.
pub fn en_gracia_arranque(
    arranque: Option<std::time::Instant>,
    ahora: std::time::Instant,
    gracia_s: u64,
) -> bool {
    match arranque {
        Some(t) => ahora.duration_since(t).as_secs() < gracia_s,
        None => false,
    }
}

/// How many failed /health probes in a row the supervisor tolerates before
/// it considers the daemon dead and restarts it.
///
/// MEASURED (2026-12-06, the phone): it was **3**.  With load1 = 22 and
/// 8,834 tasks in /proc (22 runnable) the cockpit takes more than the
/// timeout of the probe to answer, so three failures in a row were enough to
/// SIGKILL to **healthy** daemon; the next turn saw it dead and relaunched
/// it, and so on every 5 s (the loop of the supervisor).  That's the loop
/// the boss saw on the phone.  Now the threshold is 12 (60 s of sustained
/// unresponsiveness, with the grace below, before a restart).
///
/// THE PRICE (measured).  It applies ONLY to the daemon that is ALIVE but
/// does not answer /health: a daemon that is really DEAD is relaunched at
/// once, in the same turn of the loop (the branch EstadoPid::Muerto), and
/// that path does NOT use this counter.
/// * the probe fails at once (the port is not heard): 60 s of grace +
/// 12 x 5 s = **2 minutes** before the restart;
/// * the probe hangs the read timeout of the probe (25 s): 60 s + 12 x 30 s
///     = **7 minutes**;
/// * between two restarts the backoff waits 10 s, 20 s, 40 s... up to
///     300 s.
/// The knob makes it configurable without touching the code.
pub fn fallos_sin_respuesta() -> u32 {
    crate::effective_config::u64_de("red.supervisor_fallos_sin_respuesta", 12) as u32
}

/// The grace after the daemon is started: during it a failed /health is
/// NOT a failure (the daemon is still coming up and does not answer yet).
///
/// MEASURED (2026-12-06, the phone): the daemon needs seconds to open the
/// cockpit; with the old code the FIRST probe of the next turn failed and
/// counted.  60s covers the start with a wide margin.
pub fn gracia_arranque_s() -> u64 {
    crate::effective_config::u64_de("red.supervisor_gracia_arranque_s", 60)
}

/// The read timeout of the probe of the daemon (seconds).
///
/// MEASURED (2026-12-06, the phone): with load1 = 22 a /health of the
/// cockpit can take 10 s: it is NOT a failure.  This timeout is the
/// multiplier of the expensive case of the restart: 12 failures x (5 s of
/// the loop + this timeout) = 6 minutes before the supervisor restarts a
/// daemon that is alive but hung (with it at 25 s the case is 7 minutes; at
/// 10 s it would be 3 minutes, but a /health that takes more than 10 s
/// would count as a failure).
pub fn sonda_read_timeout_s() -> u64 {
    crate::effective_config::u64_de("red.supervisor_sonda_read_timeout_s", 25)
}

/// The wait between the SIGTERM and the SIGKILL of the daemon (seconds).
///
/// MEASURED (2026-12-06, the phone): the daemon was killed with SIGKILL
/// directly, so it never closed its state and the port could stay busy.
pub fn espera_sigterm_s() -> u64 {
    crate::effective_config::u64_de("red.supervisor_espera_sigterm_s", 5)
}

/// How many times the supervisor waits for the port to be free.
pub fn espera_puerto_intentos() -> u64 {
    crate::effective_config::u64_de("red.supervisor_espera_puerto_intentos", 20)
}

/// The maximum size of the metrics of the edge that are read.
pub fn metricas_max_bytes() -> usize {
    crate::effective_config::u64_de("red.supervisor_metricas_max_bytes", 65_536) as usize
}

/// How many supervisor rounds between two searches for the secrets.
pub fn cada_cuantos_secretos() -> u64 {
    crate::effective_config::u64_de("red.supervisor_secreto_cada_vueltas", CADA_CUANTOS_SECRETOS)
}

/// The characters of the SHA-256 that identify a binary.
pub fn sha16_chars() -> usize {
    crate::effective_config::u64_de("red.supervisor_sha16_chars", 16) as usize
}

/// Rotate the log if it exceeds the limit (10 MB × 5 files).
pub fn rotar_log(cfg: &Config) {
    let Ok(meta) = std::fs::metadata(&cfg.log) else {
        return;
    };
    if meta.len() <= max_bytes_log() {
        return;
    }
    let _ = std::fs::create_dir_all(&cfg.log_dir);
    // .4 -> .5, .3 -> .4 … .1 -> .2, y el actual a .1
    let mut i = keep_logs().saturating_sub(1);
    while i >= 1 {
        let origen = cfg.log_dir.join(format!("megadaemon.log.{i}"));
        if origen.exists() {
            let destino = cfg.log_dir.join(format!("megadaemon.log.{}", i + 1));
            let _ = std::fs::rename(&origen, &destino);
        }
        i -= 1;
    }
    let _ = std::fs::rename(&cfg.log, cfg.log_dir.join("megadaemon.log.1"));
    super::log_linea(
        cfg,
        &format!("log rotado (tamaño máximo {} bytes)", max_bytes_log()),
    );
}

/// Prune **regenerable** caches by age (once per day).
///
/// MEASURED (2026-11-21): `/data/local/tmp/megadaemon` ocupaba 257 MB, de los
/// que 90 MB eran cachés REGENERABLES (`dex/` 29 MB, `sync_snap/` 60 MB).
/// They are pruned by **age** (the recentness is not touched) and **only once a
/// day**: at rest it costs NOTHING.
pub fn podar_caches(cfg: &Config, ahora: i64) -> bool {
    let dias_dex: i64 = super::numero_de_entorno("MEGADAEMON_PRUNE_DIAS_DEX").unwrap_or(7) as i64;
    let dias_snap: i64 =
        super::numero_de_entorno("MEGADAEMON_PRUNE_DIAS_SNAP").unwrap_or(14) as i64;
    let hoy = ahora / 86_400;
    let marca = cfg.prefix.join("state/.ultima-poda");
    if let Ok(texto) = std::fs::read_to_string(&marca) {
        if let Ok(ultimo) = texto.trim().parse::<i64>() {
            if hoy - ultimo < 1 {
                return false;
            }
        }
    }
    if let Some(dir) = cfg.state_dir().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&marca, format!("{hoy}\n"));
    podar_por_antiguedad(&cfg.prefix.join("dex"), dias_dex);
    podar_por_antiguedad(&cfg.prefix.join("sync_snap"), dias_snap);
    true
}

/// Borra los ficheros más antiguos de `dir` que tengan más de `dias` días.
fn podar_por_antiguedad(dir: &Path, dias: i64) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    let ahora = std::time::SystemTime::now();
    for e in entradas.flatten() {
        let ruta = e.path();
        let Ok(meta) = std::fs::metadata(&ruta) else {
            continue;
        };
        if meta.is_dir() {
            continue;
        }
        let Ok(m) = meta.modified() else { continue };
        let Ok(antiguedad) = ahora.duration_since(m) else {
            continue;
        };
        if antiguedad.as_secs() > (dias.max(0) as u64) * 86_400 {
            let _ = std::fs::remove_file(&ruta);
        }
    }
}

// ---------------------------------------------------------------------------
// LA POLÍTICA DE ENERGÍA
// ---------------------------------------------------------------------------

/// The energy class of the mobile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaseEnergia {
    /// All good.
    Normal,
    /// It cuts out (low battery or just RAM).
    Conserve,
    /// Heat: the list of CPUs is lowered.
    Thermal,
    /// Crítico: se sella.
    Seal,
}

impl ClaseEnergia {
    /// The stable name.
    pub fn nombre(&self) -> &'static str {
        match self {
            ClaseEnergia::Normal => "normal",
            ClaseEnergia::Conserve => "conserve",
            ClaseEnergia::Thermal => "thermal",
            ClaseEnergia::Seal => "seal",
        }
    }
    /// ¿Es restrictiva?
    pub fn es_restrictiva(&self) -> bool {
        !matches!(self, ClaseEnergia::Normal)
    }
}

/// The thresholds of energy policy.
///
/// MEASURED (2026-11-20, SM-G998B): carga 80 % | aviso térmico 45 °C |
/// crítico 55 °C | techo duro 80 °C | batería < 20 % ⇒ SELLAR | RAM 512 MB
/// | 1 GB disk.
///
/// MEASURED (2026-11-27): **HYSTERESIS**.  The brightness went 247 → 60 → 247 each
/// ~75 s because the power class was flashing between "normal" and a
/// restrictive.  With hysteresis, RELAX requires a margin (3 °C, 64 MB of
/// RAM y 5 % de batería); **escalar** sigue siendo inmediato.
#[derive(Debug, Clone, Copy)]
pub struct Umbrales {
    /// Batería por debajo de la cual se sella (%).
    pub seal_below_pct: i64,
    /// Warning temperature (°C).
    pub thermal_warn_c: i64,
    /// Critical temperature (°C).
    pub thermal_crit_c: i64,
    /// Hard roof (°C).
    pub thermal_hard_c: i64,
    /// RAM floor (kB).
    pub ram_floor_kb: i64,
    /// RAM margin to relax (kB).
    pub hyst_ram_kb: i64,
    /// Thermal margin to relax (°C).
    pub hyst_c: i64,
    /// Margen de batería para relajar (%).
    pub hyst_pct: i64,
    /// Disk floor (kB).
    pub disk_floor_kb: i64,
}

impl Default for Umbrales {
    fn default() -> Self {
        Umbrales {
            seal_below_pct: 20,
            thermal_warn_c: 45,
            thermal_crit_c: 55,
            thermal_hard_c: 80,
            ram_floor_kb: 524_288,
            hyst_ram_kb: 65_536,
            hyst_c: 3,
            hyst_pct: 5,
            disk_floor_kb: 1_048_576,
        }
    }
}

impl Umbrales {
    /// The thresholds of the canonical configuration (the knobs
    /// `energia.termico_*` and `energia.suelo_*`).
    ///
    /// MEASURED (2026-12-04): the thresholds were hardcoded here, so the
    /// knobs were orphans: nobody could move the thermal limits or the
    /// RAM/disk floors without recompiling the daemon.  Now they come from
    /// the canonical config (hot reload included) and the factory values
    /// are the measured ones (45/55/80 C, 512 MB of RAM, 1 GB of disk), so
    /// an instance that never touched the config behaves exactly the same.
    pub fn from_config() -> Self {
        let d = Self::default();
        Self {
            seal_below_pct: d.seal_below_pct,
            thermal_warn_c: crate::effective_config::u64_de("energia.termico_aviso_c", 45) as i64,
            thermal_crit_c: crate::effective_config::u64_de("energia.termico_hard_c", 55) as i64,
            thermal_hard_c: crate::effective_config::u64_de("energia.termico_critico_c", 80) as i64,
            ram_floor_kb: crate::effective_config::u64_de("energia.suelo_ram_kb", 524288) as i64,
            hyst_ram_kb: d.hyst_ram_kb,
            hyst_c: d.hyst_c,
            hyst_pct: d.hyst_pct,
            disk_floor_kb: crate::effective_config::u64_de("energia.suelo_disco_kb", 1048576)
                as i64,
        }
    }
}

/// Clasifica el estado de energía (función **pura**: sin `sysfs`, sin
/// processes ⇒ can be tested).
///
/// `prev` es la clase ANTERIOR (para la histéresis).
pub fn energy_classify(
    u: &Umbrales,
    pct: Option<i64>,
    temp_c: Option<i64>,
    ram_kb: Option<i64>,
    cargando: bool,
    prev: Option<ClaseEnergia>,
) -> ClaseEnergia {
    let Some(pct) = pct else {
        return ClaseEnergia::Normal;
    };
    let restrictiva = prev.map(|c| c.es_restrictiva()).unwrap_or(false);
    // --- ENTRY thresholds (no margin): scaling is immediate ----------
    if pct < u.seal_below_pct {
        return ClaseEnergia::Seal;
    }
    if let Some(t) = temp_c {
        if t >= u.thermal_hard_c {
            return ClaseEnergia::Seal;
        }
        if t >= u.thermal_crit_c {
            return ClaseEnergia::Thermal;
        }
    }
    // --- RELAXATION thresholds (with margin if we came from restrictive) --
    let t_low = if restrictiva {
        u.thermal_warn_c - u.hyst_c
    } else {
        u.thermal_warn_c
    };
    let ram_low = if restrictiva {
        u.ram_floor_kb + u.hyst_ram_kb
    } else {
        u.ram_floor_kb
    };
    let p_low = if restrictiva { 35 + u.hyst_pct } else { 35 };
    if let Some(t) = temp_c {
        if t >= t_low {
            return ClaseEnergia::Thermal;
        }
    }
    if let Some(r) = ram_kb {
        if r > 0 && r < ram_low {
            return ClaseEnergia::Conserve;
        }
    }
    if !cargando && pct < p_low {
        return ClaseEnergia::Conserve;
    }
    ClaseEnergia::Normal
}

/// Las medidas de energía del móvil (lecturas de `sysfs`, **cero forks**).
#[derive(Debug, Clone, Default)]
pub struct Medidas {
    /// Batería (%).
    pub pct: Option<i64>,
    /// Estado de la batería (`Charging`…).
    pub estado: String,
    /// Battery temperature (°C).
    ///
    /// MEASURED (2026-12-11): `sysfs` reports it in TENTHS of a degree
    /// (358 = 35.8 C), so it is a `f32`: with an integer it printed "35 C"
    /// and the phone was reported 0.8 degrees cooler than it really was.
    pub temp_bat: Option<f32>,
    /// Maximum system temperature (°C).
    pub temp_sistema: Option<i64>,
    /// Available RAM (kB).
    pub ram_kb: Option<i64>,
    /// Free disk (kB).
    pub disco_kb: Option<i64>,
    /// Daemon RSS (kB).
    pub rss_daemon_kb: Option<i64>,
    /// Current brightness (0..255), read by the brightness module.
    pub brillo: Option<u8>,
}

/// Lee las medidas de energía (todo de `sysfs`/`procfs`: **cero forks**).
///
/// MEASURED (2026-11-30): el shell leía todo con `cat | tr | awk | df` ⇒
/// **6-8 forks per turn** from the supervisor.  Here are direct readings.
pub fn medidas_energia(cfg: &Config) -> Medidas {
    let mut m = Medidas::default();
    m.pct = leer_numero(Path::new("/sys/class/power_supply/battery/capacity"));
    m.estado = leer_texto(Path::new("/sys/class/power_supply/battery/status"));
    let temp = leer_numero(Path::new("/sys/class/power_supply/battery/temp"));
    // `sysfs` reports the battery temperature in tenths of a degree (358 =
    // 35.8 C): the divisor is 10.0 and the result keeps the fraction.
    m.temp_bat = temp.map(|v| {
        if v > 1000 {
            v as f32 / 1000.0
        } else if v > 100 {
            v as f32 / 10.0
        } else {
            v as f32
        }
    });
    m.temp_sistema = temp_maxima();
    m.ram_kb = leer_meminfo_disponible();
    m.disco_kb = disco_libre_kb();
    m.rss_daemon_kb = rss_del_daemon(cfg);
    // MEASURED (2026-11-27): energy policy **does not** touch the shine
    // (lo gobierna `brightness.rs`, 100 % manual).  Sólo se lee para
    // informarlo.
    m.brillo = crate::brightness::leer_ajustes_xml().and_then(|l| l.brillo_255());
    m
}

/// Apply the energy policy and **record it with numbers**.
///
/// Actions are only executed when the class **changes** (not
/// hammer the system).  MEASURED (2026-11-27): brightness is NOT written
/// here (it was the origin of the "saw" 247 → 60 → 247).
pub fn aplicar_politica_energia(cfg: &Config) -> ClaseEnergia {
    // The thresholds come from the canonical config (the knobs of the
    // `energia` section): the measured values are the factory ones.
    let u = Umbrales::from_config();
    let m = medidas_energia(cfg);
    let prev = leer_clase_energia(cfg);
    let cls = energy_classify(
        &u,
        m.pct,
        m.temp_sistema,
        m.ram_kb,
        m.estado.eq_ignore_ascii_case("charging"),
        prev,
    );
    if prev != Some(cls) {
        match cls {
            ClaseEnergia::Seal | ClaseEnergia::Thermal => {
                // `appops` y `settings` son comandos de Android: 2 forks, y
                // only in the TRANSITION (not in each turn).
                comando_android(
                    "appops",
                    &[
                        "set",
                        "com.google.android.youtube",
                        "RUN_ANY_IN_BACKGROUND",
                        "ignore",
                    ],
                );
                comando_android(
                    "appops",
                    &[
                        "set",
                        "com.android.chrome",
                        "RUN_ANY_IN_BACKGROUND",
                        "ignore",
                    ],
                );
                comando_android("settings", &["put", "global", "low_power", "1"]);
                poner_governor_powersave();
            }
            ClaseEnergia::Conserve => {
                comando_android(
                    "appops",
                    &[
                        "set",
                        "com.google.android.youtube",
                        "RUN_ANY_IN_BACKGROUND",
                        "ignore",
                    ],
                );
            }
            ClaseEnergia::Normal => {
                comando_android("settings", &["put", "global", "low_power", "0"]);
            }
        }
        let _ = std::fs::write(cfg.prefix.join("energy_state"), cls.nombre());
    }
    // The brightness ceiling (informational only: the brightness module is the one that
    // command).
    if cls.es_restrictiva() {
        let cap: u8 = if cls == ClaseEnergia::Seal { 40 } else { 60 };
        let _ = std::fs::write(cfg.prefix.join("brightness_cap"), format!("{cap}\n"));
    }
    // Disc below ground ⇒ state pruning.
    if let Some(d) = m.disco_kb {
        if d > 0 && d < u.disk_floor_kb {
            podar_estado(cfg, 2);
        }
    }
    super::log_linea(
        cfg,
        &format!(
            "energia: clase={} (antes={}) bateria={}% estado={} temp_sistema={}C temp_bat={}C \
             ram_disponible={}kB disco_libre={}kB rss_daemon={}kB brillo={}",
            cls.nombre(),
            prev.map(|c| c.nombre()).unwrap_or("normal"),
            m.pct.map(|v| v.to_string()).unwrap_or("?".into()),
            if m.estado.is_empty() { "?" } else { &m.estado },
            m.temp_sistema.map(|v| v.to_string()).unwrap_or("?".into()),
            m.temp_bat.map(|v| format!("{v:.1}")).unwrap_or("?".into()),
            m.ram_kb.map(|v| v.to_string()).unwrap_or("?".into()),
            m.disco_kb.map(|v| v.to_string()).unwrap_or("?".into()),
            m.rss_daemon_kb.map(|v| v.to_string()).unwrap_or("?".into()),
            m.brillo.map(|v| v.to_string()).unwrap_or("?".into()),
        ),
    );
    cls
}

/// The stored energy class (for hysteresis).
pub fn leer_clase_energia(cfg: &Config) -> Option<ClaseEnergia> {
    let texto = std::fs::read_to_string(cfg.prefix.join("energy_state")).ok()?;
    match texto.trim() {
        "seal" => Some(ClaseEnergia::Seal),
        "thermal" => Some(ClaseEnergia::Thermal),
        "conserve" => Some(ClaseEnergia::Conserve),
        "normal" => Some(ClaseEnergia::Normal),
        _ => None,
    }
}

/// Prune the state of the daemon so that it does not grow without limit.
pub fn podar_estado(cfg: &Config, keep: usize) {
    for d in [
        cfg.prefix.join("state/inventory"),
        cfg.prefix.join("sync_snap"),
    ] {
        let Ok(entradas) = std::fs::read_dir(&d) else {
            continue;
        };
        let mut nombres: Vec<String> = entradas
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        nombres.sort();
        let total = nombres.len();
        for n in nombres.into_iter().take(total.saturating_sub(keep)) {
            let _ = std::fs::remove_file(d.join(n));
        }
    }
}

/// Pone el gobernador de CPU en `powersave` (escritura a `sysfs`: 0 forks).
fn poner_governor_powersave() {
    let Ok(entradas) = std::fs::read_dir("/sys/devices/system/cpu") else {
        return;
    };
    for e in entradas.flatten() {
        let g = e.path().join("cpufreq/scaling_governor");
        if g.exists() {
            let _ = std::fs::write(&g, "powersave");
        }
    }
}

/// Un comando de Android (`settings`, `appops`…).  Sólo en transiciones.
fn comando_android(programa: &str, args: &[&str]) {
    let _ = std::process::Command::new(programa).args(args).output();
}

// ---------------------------------------------------------------------------
// THE TUNNEL (MERGED with the watchdog)
// ---------------------------------------------------------------------------

/// The state of the tunnel between two turns.
#[derive(Debug, Clone, Default)]
pub struct EstadoTunel {
    /// La URL vigente.
    pub url: Option<String>,
    /// El PID del `cloudflared` registrado.
    pub pid: Option<i32>,
    /// Consecutive failures (⇒ 2 ⇒ restart).
    pub strikes: u32,
    /// How many times the tunnel has been restarted.
    pub reinicios: u32,
    /// The notice "the origin does not answer" was already written (the loop
    /// turns every 5 s: the notice is said ONCE per episode).
    pub avisado_origen: bool,
}

/// The *quick tunnel* URLs that are in a text.
///
/// MEASURED (2026-11-23, móvil): el `grep` del shell cogía
/// `https://api.trycloudflare.com` (la URL de la **API** que el propio
/// `cloudflared` escribe en su log) ⇒ el fichero `tunnel.url` guardaba una
/// URL that was **not** the tunnel ⇒ the mobile phone was left with "no public URL".
/// Aquí sólo se aceptan los hosts de túnel rápido y se excluyen `api.` y
/// `developers.`.
pub fn extraer_urls_trycloudflare(texto: &str) -> Vec<String> {
    let mut salida: Vec<String> = Vec::new();
    let mut resto = texto;
    while let Some(pos) = resto.find("https://") {
        let cola = &resto[pos + 8..];
        let fin = cola
            .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.'))
            .unwrap_or(cola.len());
        let host = &cola[..fin];
        resto = &cola[fin..];
        if !host.ends_with(".trycloudflare.com") {
            continue;
        }
        if host.starts_with("api.") || host.starts_with("developers.") {
            continue;
        }
        let url = format!("https://{host}");
        if salida.last().map(|u| u != &url).unwrap_or(true) {
            salida.push(url);
        }
    }
    salida
}

/// La **última** URL de túnel rápido del log (`None` si no hay).
pub fn url_del_tunel(log: &Path) -> Option<String> {
    let texto = std::fs::read_to_string(log).ok()?;
    extraer_urls_trycloudflare(&texto).pop()
}

/// The current URL of the tunnel (from the file; if not, from the log).
pub fn leer_url_tunel(cfg: &Config) -> Option<String> {
    if let Ok(t) = std::fs::read_to_string(&cfg.tunnel_url_file) {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return Some(t);
        }
    }
    url_del_tunel(&cfg.tunnel_log)
}

/// Is the tunnel **DEAD**?
///
/// MEASURED (2026-11-25): `000` ⇒ **neither edge nor origin** ⇒ the tunnel is
/// dead (the `cloudflared` process was alive but its host did not resolve).
///
/// MEASURED (2026-12-07, the phone): `502/503/504/530` mean "the edge could
/// not reach the origin" ⇒ the tunnel is NOT SERVING.  That does NOT say WHO
/// is to blame: if the local origin does not answer, the daemon is the
/// culprit (and the supervisor relaunches the daemon); if the origin answers,
/// the tunnel is the culprit (and the `cloudflared` is restarted by PID).
/// That is what [`estado_origen`] decides.
///
/// `401/403` mean the daemon answered (the credential is the problem, not the
/// tunnel) ⇒ the tunnel is alive.
pub fn tunel_muerto(code: u16) -> bool {
    matches!(code, 0 | 502 | 503 | 504 | 521 | 522 | 530)
}

/// The state of the local ORIGIN of the tunnel (the cockpit of the daemon).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoOrigen {
    /// Somebody is listening on the origin port.
    Vivo,
    /// Nobody is listening: the origin is conclusively dead.
    Muerto,
    /// It could not be determined: **nothing is touched** (golden rule).
    Inconcluyente,
}

/// Is the local ORIGIN of the tunnel alive?
///
/// MEASURED (2026-12-07): if the origin does not answer, the tunnel is NOT
/// the culprit: relaunching the `cloudflared` fixes nothing and only changes
/// the public hostname (the fleet loses the URL it had) ⇒ the daemon is
/// revived by its supervisor, not the tunnel.
///
/// The check reads `/proc/net/tcp` (**zero processes**, the same one the ADB
/// watcher uses).  If the file cannot be read at all the answer is
/// INCONCLUSIVE: what is not known is not touched.
pub fn estado_origen(puerto: u16) -> EstadoOrigen {
    let mut leido = false;
    for ruta in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(texto) = std::fs::read_to_string(ruta) else {
            continue;
        };
        leido = true;
        for linea in texto.lines().skip(1) {
            let Some((local, estado)) = linea
                .split_whitespace()
                .nth(1)
                .zip(linea.split_whitespace().nth(3))
            else {
                continue;
            };
            if estado == "0A" && super::puerto_de_hex(local) == Some(puerto) {
                return EstadoOrigen::Vivo;
            }
        }
    }
    if leido {
        EstadoOrigen::Muerto
    } else {
        EstadoOrigen::Inconcluyente
    }
}

/// What the tunnel watchdog has to do with the measurements it took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VeredictoTunel {
    /// The tunnel answers: nothing is touched.
    Vivo,
    /// The `cloudflared` has connections with the edge: a false positive of
    /// the *hairpin* (the tunnel has just started and has not spread yet).
    ConEdge,
    /// The local origin does not answer (or it could not be determined): the
    /// `cloudflared` is **not** touched (the daemon is the culprit).
    OrigenNoContesta,
    /// The tunnel is really dead: the `cloudflared` has to be restarted.
    Muerto,
}

/// The verdict of the tunnel watchdog (pure: no processes, no I/O).
///
/// The order of the rules:
/// 1. The `cloudflared` has connections with the edge ⇒ the tunnel is alive
///    (a false positive of the *hairpin*): nothing is touched.
/// 2. The local origin does not answer ⇒ the tunnel is not the culprit: the
///    `cloudflared` is **not** touched.
/// 3. Zero connections with the edge, or a code that says the tunnel is not
///    serving ⇒ DEAD: it is restarted (by PID, with the identity verified).
/// 4. Otherwise: nothing is touched.
pub fn veredicto_tunel(
    codigo: u16,
    origen: EstadoOrigen,
    conexiones: Option<u64>,
) -> VeredictoTunel {
    if let Some(n) = conexiones {
        if n > 0 {
            return VeredictoTunel::ConEdge;
        }
    }
    match origen {
        EstadoOrigen::Muerto | EstadoOrigen::Inconcluyente => {
            return VeredictoTunel::OrigenNoContesta
        }
        EstadoOrigen::Vivo => {}
    }
    if (200..300).contains(&codigo) {
        // The tunnel just served an HTTP 2xx response: never kill it even if
        // cloudflared edge metrics momentarily report 0 connections.
        return VeredictoTunel::Vivo;
    }
    if conexiones == Some(0) {
        // Zero connections with the edge: the process lives but it does not
        // serve (the code is irrelevant).
        return VeredictoTunel::Muerto;
    }
    if tunel_muerto(codigo) {
        return VeredictoTunel::Muerto;
    }
    VeredictoTunel::Vivo
}

/// Las conexiones con el edge, según las **métricas** del `cloudflared`.
///
/// It is the RELIABLE SIGNAL: the process can remain alive without any connection
/// (that's exactly what happened and returned 530 to the entire fleet).
///
/// MEASURED: el shell lo hacía con `grep` + `curl` + `awk` ⇒ **3 forks** por
/// testing.  Here: a `grep` replaced by a `parse` and a request
/// Raw HTTP (0 forks).
pub fn conexiones_con_el_edge(log: &Path) -> Option<u64> {
    let puerto = puerto_de_metricas(log)?;
    let (codigo, cuerpo) = super::http_get(
        &format!("http://127.0.0.1:{puerto}/metrics"),
        metricas_max_bytes(),
    )?;
    if codigo != 200 {
        return None;
    }
    for linea in cuerpo.lines() {
        if let Some(resto) = linea.strip_prefix("cloudflared_tunnel_ha_connections ") {
            let valor = resto.split_whitespace().next()?;
            return valor.parse::<u64>().ok();
        }
    }
    None
}

/// El puerto de métricas que el `cloudflared` anuncia en su log.
///
/// MEASURED (2026-11-21): el `cloudflared` escribe "Starting metrics server on
/// 127.0.0.1:<puerto>" en su propio log.
pub fn puerto_de_metricas(log: &Path) -> Option<u16> {
    let texto = std::fs::read_to_string(log).ok()?;
    let mut encontrado: Option<u16> = None;
    for linea in texto.lines() {
        if let Some(pos) = linea.find("Starting metrics server on 127.0.0.1:") {
            let cola = &linea[pos + "Starting metrics server on 127.0.0.1:".len()..];
            let fin = cola
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(cola.len());
            if let Ok(p) = cola[..fin].parse::<u16>() {
                encontrado = Some(p);
            }
        }
    }
    encontrado
}

/// The `cloudflared` prefix (migrating it if necessary).
///
/// MEASURED (2026-11-21): el `cloudflared` vivía en el directorio PRIVADO de
/// Termux (an app: if the user closes it, they kill it) ⇒ the mobile is
/// There was no public channel as soon as Termux was played.  Now it is copied to
/// prefix (root can read it) and from there it does not depend on any app.
pub fn resolver_cloudflared(cfg: &Config) -> Option<PathBuf> {
    let destino = cfg.prefix.join("cloudflared");
    if es_ejecutable(&destino) {
        return Some(destino);
    }
    let candidatos = [
        PathBuf::from("/data/local/tmp/megadaemon/cloudflared"),
        PathBuf::from("/data/data/com.termux/files/usr/bin/cloudflared"),
        PathBuf::from("/data/data/com.agy/files/usr/bin/cloudflared"),
    ];
    for c in candidatos {
        if !es_ejecutable(&c) {
            continue;
        }
        // Copy to the prefix (if possible) and use the copy.
        if let Some(dir) = cfg.prefix.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::create_dir_all(&cfg.prefix);
        let tmp = cfg.prefix.join("cloudflared.new");
        if std::fs::copy(&c, &tmp).is_ok() {
            set_ejecutable(&tmp);
            if std::fs::rename(&tmp, &destino).is_ok() {
                super::log_linea(
                    cfg,
                    &format!(
                        "cloudflared MIGRADO al prefijo persistente (estaba en {})",
                        c.display()
                    ),
                );
                return Some(destino);
            }
            let _ = std::fs::remove_file(&tmp);
        }
        return Some(c);
    }
    None
}

/// A return of tunnel management (supervisor + watchdog **merged**).
///
/// The algorithm (faithful to the shell, but with a single actor):
///
/// 1. ¿Hay un `cloudflared` **vivo**?  (fichero de PID ⇒ sin `/proc`; y, si
/// no, a native sweep).  If there is **it is not relaunched**: relaunch
/// regenerates the public hostname and blinds the fleet.
/// 2. If there is none: the **tunnel lock** is taken (shared with the
/// `98` and the watchdogduring the transition).  If another actor has it ⇒
/// **nothing is done**; If you can't know ⇒ **nothing is done**
/// (golden rule).
/// 3. The URL: it is read from the log; if it is **new**, it is **polled** and only
/// Post if you respond (200/401/403).  If not, the previous one is kept.
/// 4. If the process lives but the tunnel is **down**, **TWO** are required
///    fallos seguidos (`strikes`) para reiniciar ⇒ un micro-corte de red no
/// change the public URL.  And if the `cloudflared` has **connections with
/// the edge**, nothing is touched (false positive of the *hairpin* itself).
///
/// MEASURED (2026-12-07, the phone): the liveness of the PROCESS is not the
/// liveness of the TUNNEL.  The watchdog said "the tunnel is DEAD (HTTP 502)"
/// and then "the registered cloudflared is still alive: I do not relaunch it"
/// => the phone stayed WITHOUT AN ENTRANCE DOOR forever.  So step 1 does NOT
/// return: the tunnel is measured even when the cloudflared is alive, and a
/// dead tunnel is repaired (by PID, with the identity verified).
pub fn asegurar_tunel(
    cfg: &Config,
    estado: &mut EstadoTunel,
    sonda: &dyn Sonda,
) -> Result<(), String> {
    // MEASURED (2026-12-04): the knob `tunel.activado` was documented and
    // NOBODY read it: the quick tunnel was always started (and always
    // relaunched).  Now the configuration you decide: with the knob off the
    // daemon does not expose a public entry point at all, and a tunnel that
    // is already running is stopped (otherwise the knob would be a half
    // truth).  The detection is the SAME one the rest of this function
    // uses, so only OUR `cloudflared` processes are touched.
    if !crate::effective_config::bool_de("tunel.activado", true) {
        let (candidatos, _) = roles::barrido(roles::RolMovil::Cloudflared);
        let mut muertos: Vec<i32> = Vec::new();
        for p in candidatos {
            if procs::senal(p.pid, procs::SIGKILL) {
                muertos.push(p.pid);
            }
        }
        estado.url = None;
        estado.pid = None;
        if !muertos.is_empty() {
            super::log_linea(
                cfg,
                &format!(
                    "tunnel: disabled by the configuration (cloudflared stopped: {muertos:?})"
                ),
            );
        }
        return Ok(());
    }

    // --- 1) is there one alive? -------------------------------------------
    let registrado = procs::pid_estado(&cfg.pid_cloudflared);
    let (candidatos, _) = roles::barrido(roles::RolMovil::Cloudflared);
    let vivos: Vec<&crate::self_repair::Proceso> = candidatos
        .iter()
        .filter(|p| {
            p.argv
                .iter()
                .any(|a| a.contains(&format!("127.0.0.1:{}", cfg.port)))
        })
        .collect();
    let hay_vivo = registrado == procs::EstadoPid::Vivo || !vivos.is_empty();
    if hay_vivo && registrados_vivo(registrado) {
        // It is not relaunched: the hostname is preserved.
        //
        // MEASURED (2026-12-07): but the function does NOT return here: the
        // liveness of the process is not the liveness of the tunnel.  Before
        // this fix the supervisor returned and the dead tunnel was never
        // repaired ("the registered cloudflared is still alive: I do not
        // relaunch it") ⇒ the phone had no entrance door until a reboot.
        estado.pid = procs::pid_lee(&cfg.pid_cloudflared).map(|(p, _)| p);
        estado.url = leer_url_tunel(cfg);
    }

    // --- 2) start one (under the bolt) ------------------------------
    if !hay_vivo {
        match procs::lock_toma(&cfg.lock_cloudflared) {
            procs::Toma::Ocupado => {
                super::log_linea(
                    cfg,
                    "tunel: otro actor esta relanzando el tunel: no lo hago",
                );
                return Ok(());
            }
            procs::Toma::Desconocido => {
                super::log_linea(
                    cfg,
                    "tunel: no se puede saber si otro actor esta relanzando: no lo hago",
                );
                return Ok(());
            }
            procs::Toma::Tomado => {}
        }
        // Inside the bolt: it is checked again (there may be another
        // relaunched while we were taking it).
        let (candidatos2, _) = roles::barrido(roles::RolMovil::Cloudflared);
        if !candidatos2.is_empty() {
            super::log_linea(cfg, "tunel: otro actor relanzo el tunel: no lo hago");
            let _ = procs::lock_suelta(&cfg.lock_cloudflared);
            return Ok(());
        }
        let r = arrancar_cloudflared(cfg);
        let _ = procs::lock_suelta(&cfg.lock_cloudflared);
        match r {
            Ok(pid) => {
                estado.pid = Some(pid);
                estado.reinicios += 1;
                estado.strikes = 0;
                super::log_linea(
                    cfg,
                    &format!(
                        "tunel: arrancado cloudflared (PID {pid}) -> 127.0.0.1:{}",
                        cfg.port
                    ),
                );
            }
            Err(e) => {
                super::log_linea(cfg, &format!("tunel: no se pudo arrancar cloudflared: {e}"));
                return Err(e);
            }
        }
    }

    // --- 3) la URL vigente ----------------------------------------------
    let anterior = leer_url_tunel(cfg);
    if let Some(nueva) = url_del_tunel(&cfg.tunnel_log) {
        if anterior.as_deref() != Some(nueva.as_str()) {
            // MEASURED (2026-11-23): the URL was published without checking that the
            // tunnel responds ⇒ wrong host was saved as "URL
            // in force" and the fleet was left out.
            let codigo = sonda.codigo(&format!("{nueva}/health"));
            match codigo {
                200 | 401 | 403 => {
                    let _ = std::fs::create_dir_all(&cfg.prefix);
                    let _ = crate::util_fs::write_atomic(
                        &cfg.tunnel_url_file,
                        format!("{nueva}\n").as_bytes(),
                        0o644,
                    );
                    // MEASURED (2026-11-27): the daemon reads its status from HERE
                    // (`cockpit_server::state_dir()`) ⇒ the tunnel URL
                    // it has to be ALSO in the state directory.
                    let estado_url = cfg.state_dir().join("tunnel.url");
                    let _ = std::fs::create_dir_all(cfg.state_dir());
                    let _ = crate::util_fs::write_atomic(
                        &estado_url,
                        format!("{nueva}\n").as_bytes(),
                        0o644,
                    );
                    super::log_linea(cfg, &format!("tunel URL VIGENTE: {nueva} (HTTP {codigo})"));
                    estado.url = Some(nueva);
                }
                _ => {
                    super::log_linea(
                        cfg,
                        &format!("tunel: la URL nueva ({nueva}) NO responde (HTTP {codigo}): se conserva la anterior"),
                    );
                }
            }
        }
    }
    estado.url = leer_url_tunel(cfg);

    // --- 4) process alive but tunnel DOWN -------------------------------
    if !hay_vivo {
        return Ok(());
    }
    let Some(url) = estado.url.clone() else {
        return Ok(());
    };
    let codigo = sonda.codigo(&format!("{url}/health"));
    // Las conexiones con el edge (the metrics of the cloudflared) y el estado
    // del ORIGIN local (the daemon) decide who is to blame.
    let conexiones = conexiones_con_el_edge(&cfg.tunnel_log);
    let origen = estado_origen(cfg.port);
    match veredicto_tunel(codigo, origen, conexiones) {
        VeredictoTunel::Vivo => {
            if estado.strikes > 0 {
                super::log_linea(cfg, &format!("tunel recuperado (HTTP {codigo})"));
            }
            estado.strikes = 0;
            estado.avisado_origen = false;
        }
        VeredictoTunel::ConEdge => {
            // The cloudflared has connections with the edge: the tunnel is
            // ALIVE (a false positive of the *hairpin* itself).
            estado.strikes = 0;
        }
        VeredictoTunel::OrigenNoContesta => {
            // MEASURED (2026-12-07): the tunnel is not serving but the local
            // ORIGIN does not answer: the cloudflared is NOT touched (it would
            // only change the public hostname and the fleet would lose its
            // URL).  The daemon is the one that has to be revived.
            if !estado.avisado_origen {
                estado.avisado_origen = true;
                super::log_linea(
                    cfg,
                    &format!(
                        "tunnel: it does not serve (HTTP {codigo}) but the local ORIGIN does not answer: the cloudflared is NOT touched (the daemon is revived by its supervisor)"
                    ),
                );
            }
            estado.strikes = 0;
        }
        VeredictoTunel::Muerto => {
            estado.strikes += 1;
            super::log_linea(
                cfg,
                &format!("tunel sin conexion (HTTP {codigo}) [{}/2]", estado.strikes),
            );
            if estado.strikes >= 2 {
                estado.strikes = 0;
                super::log_linea(cfg, "tunel caido de verdad: reiniciando");
                reiniciar_tunel(cfg, estado);
            }
        }
    }
    Ok(())
}

/// Is the registered `cloudflared` still alive?
fn registrados_vivo(estado: procs::EstadoPid) -> bool {
    estado == procs::EstadoPid::Vivo
}

/// Stops the REGISTERED `cloudflared` by PID, with the identity verified.
///
/// The PID file carries `<pid> <starttime>`: if the live process has another
/// `starttime`, that PID was recycled and it is NOT ours ⇒ nothing is killed
/// (the golden rule).  Never a `pkill -f`: the identity is the PID **and**
/// its start time.
fn matar_cloudflared_registrado(cfg: &Config) -> Option<i32> {
    let (pid, starttime) = procs::pid_lee(&cfg.pid_cloudflared)?;
    if pid <= 0 {
        return None;
    }
    if starttime != 0 {
        match procs::info_proceso(pid) {
            Some((actual, _)) if actual == starttime => {}
            // The PID was recycled: it is NOT our cloudflared.
            _ => return None,
        }
    }
    if !procs::senal(pid, procs::SIGTERM) {
        return None;
    }
    // SIGTERM first; SIGKILL only if it does not obey.
    for _ in 0..20 {
        if !procs::existe(pid) {
            return Some(pid);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if procs::senal(pid, procs::SIGKILL) {
        return Some(pid);
    }
    None
}

/// Restart the tunnel (stop the old one and start a new one).
///
/// MEASURED (2026-12-07): the old `cloudflared` is stopped **by PID**, with
/// the identity verified (PID + start time): a recycled PID is not killed and
/// a `pkill -f` is never used.
///
/// MEASURED (2026-11-28): the SAME bolt as the other actors (the shell's
/// `98`, the native watchdog of `crates/tunnel-watchdog`): two actors
/// relaunching at the same time leave two cloudflareds fighting for the
/// origin and the fleet goes blind.
fn reiniciar_tunel(cfg: &Config, estado: &mut EstadoTunel) {
    match procs::lock_toma(&cfg.lock_cloudflared) {
        procs::Toma::Ocupado => {
            super::log_linea(
                cfg,
                "tunnel: another actor is relaunching the tunnel: not done",
            );
            return;
        }
        procs::Toma::Desconocido => {
            super::log_linea(
                cfg,
                "tunnel: it cannot be known if another actor is relaunching: not done",
            );
            return;
        }
        procs::Toma::Tomado => {}
    }
    // The registered one first (PID + identity verified).
    if let Some(pid) = matar_cloudflared_registrado(cfg) {
        super::log_linea(
            cfg,
            &format!("tunnel: the registered cloudflared was stopped by PID {pid} (the identity was verified)"),
        );
    }
    // And the leftovers (the argv is verified: never a process unaffiliated).
    let muertos = procs::matar_firmados(&["cloudflared", "tunnel"]);
    if !muertos.is_empty() {
        super::log_linea(
            cfg,
            &format!(
                "tunnel: the previous cloudflareds were removed ({:?})",
                muertos
            ),
        );
    }
    std::thread::sleep(Duration::from_secs(espera_previo_s()));
    let r = arrancar_cloudflared(cfg);
    let _ = procs::lock_suelta(&cfg.lock_cloudflared);
    match r {
        Ok(pid) => {
            estado.pid = Some(pid);
            estado.reinicios += 1;
            estado.strikes = 0;
            super::log_linea(
                cfg,
                &format!("tunnel: the cloudflared was restarted (PID {pid})"),
            );
        }
        Err(e) => super::log_linea(cfg, &format!("tunnel: the restart failed: {e}")),
    }
}

/// Start the `cloudflared` from the quick tunnel (decoupled from the daemon).
pub fn arrancar_cloudflared(cfg: &Config) -> Result<i32, String> {
    let bin = resolver_cloudflared(cfg).ok_or_else(|| "no hay cloudflared".to_string())?;
    // MEASURED (2026-11-28): el `98` mataba TODOS los `cloudflared` y dejaba
    // **exactly one** ⇒ there were not two fighting for the edge.
    let muertos = procs::matar_firmados(&["cloudflared", "tunnel"]);
    if !muertos.is_empty() {
        super::log_linea(
            cfg,
            &format!("tunel: cloudflared sobrantes eliminados ({muertos:?})"),
        );
    }
    std::thread::sleep(Duration::from_secs(espera_salud_s()));
    let mut cmd = std::process::Command::new(&bin);
    cmd.arg("tunnel").arg("--no-autoupdate").arg("--url");
    cmd.arg(format!("http://127.0.0.1:{}", cfg.port));
    cmd.env_clear();
    for (k, v) in cfg.entorno_del_hijo(false) {
        cmd.env(k, v);
    }
    // Neither the key nor the session token travel to the `cloudflared` (the shell
    // hacía `unset MEGADAEMON_API_KEY MEGADAEMON_COCKPIT_TOKEN`).
    cmd.env_remove("MEGADAEMON_API_KEY");
    cmd.env_remove("MEGADAEMON_COCKPIT_TOKEN");
    cmd.env("PATH", "/system/bin:/system/xbin");
    cmd.stdin(std::process::Stdio::null());
    if let Some(log) = abrir_log(&cfg.tunnel_log) {
        // MEASURED (2026-12-12, the audit): same unwrap() on the tunnel path:
        // a panic here kills the supervisor and with it the only entry door.
        let clon = log.try_clone();
        cmd.stdout(std::process::Stdio::from(log));
        match clon {
            Ok(c) => {
                cmd.stderr(std::process::Stdio::from(c));
            }
            Err(e) => {
                eprintln!("supervisor: the tunnel log could not be duplicated for stderr: {e}");
                cmd.stderr(std::process::Stdio::null());
            }
        }
    }
    desensillar_publica(&mut cmd);
    // MEASURED (2026-12-06, el movil): igual que el daemon, el `cloudflared`
    // se soltaba SIN esperar => cada tunnel muerto dejaba un zombie del
    // supervisor.  A thread picks it up (the same pattern as the local motor).
    let mut hijo = cmd
        .spawn()
        .map_err(|e| format!("arrancar cloudflared: {e}"))?;
    let pid = hijo.id() as i32;
    std::thread::spawn(move || {
        let _ = hijo.wait();
    });
    std::thread::sleep(Duration::from_secs(espera_salud_s()));
    let _ = procs::pid_escribe(&cfg.pid_cloudflared, pid);
    Ok(pid)
}

// ---------------------------------------------------------------------------
// EL BACKOFF
// ---------------------------------------------------------------------------

/// Supervisor backoff: 10 s, 20 s, 40 s… up to 300 s.
///
/// MEASURED (2026-11-21): before it retried in infinite loop and ate the
/// batería ⇒ se corta tras `MAX_FAST_FAILS`.
pub fn backoff(intentos: u32) -> u64 {
    let exp = intentos.min(backoff_max_exp());
    backoff_base_s()
        .saturating_mul(1u64 << exp)
        .min(backoff_max_s())
}

// ---------------------------------------------------------------------------
/// The state of the local engine between two revolutions.
///
/// MEASURED (2026-12-03): The local engine was not monitored by ANYONE in Rust
/// (only the shell), so on the mobile the agent was left without motor
/// own.  This state carries the last decision and if it has already been notified (so as not to
/// repeat the warning on each turn of the loop).
#[derive(Debug, Clone, Default)]
pub struct EstadoMotor {
    /// La ultima decision tomada (super::motor_local::Decision).
    pub decision: Option<super::motor_local::Decision>,
    /// If there is already a warning that there is no engine (the warning is said ONCE).
    pub avisado: bool,
    /// The last notice written to the log (the notices are written ONCE per
    /// episode: the loop of the supervisor turns every 5 s).
    pub last_notice: Option<String>,
    /// The instant (epoch) of the last engine start.
    pub ultimo_arranque: i64,
    /// How many starts in a row did they NOT survive (the engine died).
    pub fallos_seguidos: u32,
    /// If the death of the last boot has already been counted.
    pub muerte_contada: bool,
    /// If it was already said that the backoff is expected (once per window).
    pub avisado_backoff: bool,
}

/// The seconds to wait before starting the engine again after
/// `fallos` fallos seguidos: 30 s, 1 min, 2 min, 5 min y 15 min (el tope).
///
/// MEASURED (2026-12-05, mobile): an engine that dies when starting is
/// relaunched on EVERY turn of the loop (5 s): 159 zombies in 15 minutes.
pub fn backoff_motor(fallos: u32) -> i64 {
    match fallos {
        0 => 0,
        1 => 30,
        2 => 60,
        3 => 120,
        4 => 300,
        _ => 900,
    }
}

// ---------------------------------------------------------------------------
// THE LOCAL AGENT ENGINE (SEERE / flame-server)
// ---------------------------------------------------------------------------
//
// MEASURED (2026-12-03, mobile): SHELL supervisor had
// "ensure_llama_server" and the RUST one had NOTHING.  The local engine never
// got up => the chat fell to the cloud (and with the cloud paused due to quota,
// the agent was left without a voice).  These two functions are the equivalent
// in Rust: one DECIDES (without launching anything, testable) and the other STARTS.
//
// The polling loop NEVER forks (repo GUARD rule): that's why
// the decision is separate from the boot, and only the "boot_*" uses Command.

/// Writes a notice to the log ONCE per episode (or when it changes).
///
/// MEASURED (2026-12-06, the phone): the loop of the supervisor turns every
/// 5 s and the refusal of the local engine (the pressure of the memory) was
/// written EVERY turn: 7,493 equal lines in one log (7.4 % of it).  A notice
/// that repeats is not information: it is noise that fills the disk of the
/// phone and buries the real failures.
///
/// Returns `true` when the notice has to be written.
pub fn log_once(estado: &mut EstadoMotor, notice: &str) -> bool {
    if estado.last_notice.as_deref() == Some(notice) {
        return false;
    }
    estado.last_notice = Some(notice.to_string());
    true
}

/// Makes sure the local engine is alive (or decides why not).
///
/// Returns the decision: "YaVivo" does nothing; "NoBinary"/"NoModel"
/// They are NOT failures (notify once and continue); "Booted" means
/// the engine has been launched.
pub fn asegurar_motor_local(
    cfg: &Config,
    estado: &mut EstadoMotor,
) -> super::motor_local::Decision {
    let ocupado = super::motor_local::puerto_ocupado(super::motor_local::PUERTO_LLM_LOCAL);
    // MEASURED (2026-12-05, the phone): an engine that dies at once was
    // relaunched in EVERY turn of the loop (5 s): 159 zombies in 15 minutes.
    // The deaths are counted and the next start waits (backoff_motor).
    let ahora = super::ahora();
    if ocupado {
        estado.fallos_seguidos = 0;
        estado.muerte_contada = false;
        estado.avisado_backoff = false;
    } else if estado.ultimo_arranque > 0 && !estado.muerte_contada {
        estado.muerte_contada = true;
        estado.fallos_seguidos = estado.fallos_seguidos.saturating_add(1);
        super::log_linea(
            cfg,
            &format!(
                "motor local: murio a los {} s de arrancar ({} fallo(s) seguido(s))",
                ahora - estado.ultimo_arranque,
                estado.fallos_seguidos
            ),
        );
    }
    if !ocupado && estado.fallos_seguidos > 0 {
        let espera = backoff_motor(estado.fallos_seguidos);
        if ahora - estado.ultimo_arranque < espera {
            if !estado.avisado_backoff {
                estado.avisado_backoff = true;
                super::log_linea(
                    cfg,
                    &format!(
                        "motor local: {} fallo(s) seguido(s); no se relanza hasta dentro de {} s",
                        estado.fallos_seguidos, espera
                    ),
                );
            }
            let d = super::motor_local::Decision::Fallo(format!(
                "backoff: {} fallo(s) seguido(s)",
                estado.fallos_seguidos
            ));
            estado.decision = Some(d.clone());
            return d;
        }
    }
    let binario = super::motor_local::resolver_binario();
    let modelo = super::motor_local::resolver_modelo();
    let decision = super::motor_local::decidir(ocupado, binario.clone(), modelo.clone());

    match &decision {
        super::motor_local::Decision::Arrancado(_) => {
            if let (Some(bin), Some(mdl)) = (binario, modelo) {
                match arrancar_motor_local(cfg, &bin, &mdl) {
                    Ok(pid) => {
                        estado.ultimo_arranque = ahora;
                        estado.muerte_contada = false;
                        estado.avisado_backoff = false;
                        estado.last_notice = None;
                        super::log_linea(
                            cfg,
                            &format!(
                                "motor local arrancado (PID {}): {} (puerto {})",
                                pid,
                                mdl.to_string_lossy(),
                                super::motor_local::PUERTO_LLM_LOCAL
                            ),
                        );
                        write_state(cfg, "MOTOR LOCAL: arrancado (el agente tiene voz)");
                    }
                    Err(e) => {
                        // MEASURED (2026-12-06): the notice is written ONCE
                        // (the loop turns every 5 s: 7,493 equal lines in one
                        // log): a notice that repeats buries the real failures.
                        let notice = format!("the local engine did not start: {e}");
                        if log_once(estado, &notice) {
                            super::log_linea(cfg, &format!("ERROR: {notice}"));
                            write_state(cfg, "MOTOR LOCAL: not started (the memory pressure)");
                        }
                        return super::motor_local::Decision::Fallo(e);
                    }
                }
            }
        }
        super::motor_local::Decision::YaVivo => {}
        super::motor_local::Decision::SinBinario(m)
        | super::motor_local::Decision::SinModelo(m) => {
            // The prompt is said ONE time (the loop rotates every 5 s).
            if !estado.avisado {
                estado.avisado = true;
                super::log_linea(cfg, &format!("AVISO: {m}"));
                write_state(
                    cfg,
                    "MOTOR LOCAL: no disponible (el agente usa la heuristica)",
                );
            }
        }
        super::motor_local::Decision::Fallo(m) => {
            // MEASURED (2026-12-06): also ONCE per episode (the same reason:
            // the loop of the supervisor turns every 5 s).
            if log_once(estado, m) {
                super::log_linea(cfg, &format!("ERROR: the local engine failed: {m}"));
            }
        }
    }
    estado.decision = Some(decision.clone());
    decision
}

/// Start the local engine (the ONLY supervisor site that can do
/// Command: Repo GUARD requires it).
pub fn arrancar_motor_local(cfg: &Config, bin: &Path, modelo: &Path) -> Result<i32, String> {
    // MEASURED (2026-12-05): with the memory pressure in "critical" the engine
    // is NOT started: the OOM killer would take it and the swap of the phone
    // would go to 0 MB (that is how the tunnel died).
    let nivel = crate::presion::medir().nivel;
    if nivel == crate::presion::Nivel::Critico {
        return Err("the memory pressure is critical: the local engine is not started".to_string());
    }
    // MEASURED (2026-12-05): with the pressure at the warning level (the swap
    // at 79 %) the engine took 1.6 GB and the phone stopped answering.
    if nivel == crate::presion::Nivel::Aviso
        && crate::effective_config::bool_de("movil.presion_parar_motor_aviso", true)
    {
        return Err(
            "the memory pressure is at the warning level: the local engine is not started"
                .to_string(),
        );
    }
    let log = cfg.prefix.join("llama.log");
    // MEASURED (2026-12-05, the phone SM-G998B): the shape of the engine is
    // the PLAN of the policy for the state of THIS phone (the backend, the
    // layers of the GPU, the threads, the context and the KV cache), not a
    // constant: the phone was at 66 C with the engine busy.
    let plan = super::motor_local::plan_del_motor(modelo);
    // MEASURED (2026-12-05, the Mali-G78 of the phone): with layers on the GPU
    // the daemon launches the REAL binary with its own environment: the
    // wrapper of the app overwrites LD_LIBRARY_PATH and the driver of the GPU
    // needs the system libinder_ndk.so and the ICD of Mesa PanVK.
    let gpu = if plan.capas_gpu > 0 {
        super::motor_local::entorno_gpu(bin)
    } else {
        None
    };
    let bin_efectivo = gpu
        .as_ref()
        .map(|g| g.binario.clone())
        .unwrap_or_else(|| bin.to_path_buf());
    let mut cmd = std::process::Command::new(bin_efectivo);
    for a in super::motor_local::argumentos_del_plan(super::motor_local::PUERTO_LLM_LOCAL, &plan) {
        if a == "MODELO" {
            cmd.arg(modelo);
        } else {
            cmd.arg(a);
        }
    }
    cmd.env_clear();
    cmd.env("PATH", "/system/bin:/system/xbin");
    match &gpu {
        Some(g) => {
            cmd.env("PREFIX", &g.prefijo);
            cmd.env("LD_LIBRARY_PATH", &g.ld_library_path);
            cmd.env("VK_ICD_FILENAMES", &g.icd);
            cmd.env("MESA_SHADER_CACHE_DIR", &g.cache);
        }
        None => {
            cmd.env("LD_LIBRARY_PATH", "/system/lib64:/vendor/lib64");
        }
    }
    cmd.stdin(std::process::Stdio::null());
    if let Some(f) = abrir_log(&log) {
        cmd.stdout(std::process::Stdio::from(f));
    }
    if let Some(f) = abrir_log(&log) {
        cmd.stderr(std::process::Stdio::from(f));
    }
    desensillar_publica(&mut cmd);
    let mut hijo = cmd
        .spawn()
        .map_err(|e| format!("arrancar el motor local: {e}"))?;
    let pid = hijo.id() as i32;
    // MEASURED (2026-12-05, the phone): the Child was dropped here and nobody
    // waited for it: every engine that died stayed as a ZOMBIE (159 on the
    // phone in 15 minutes).  A thread waits for it, so it is reaped.
    std::thread::spawn(move || {
        let _ = hijo.wait();
    });
    // MEASURED (2026-12-05): the engine is EXPENDABLE.  The OOM killer takes
    // it before the daemon and the tunnel, which are protected
    // (oom_score_adj = -1000): the engine is the biggest consumer and the one
    // that can be started again when there is room.
    let _ = std::fs::write(format!("/proc/{pid}/oom_score_adj"), "1000");
    // The motor takes time to lift the socket: it is given margin before
    // check it (if not, the loop would loop it again).
    std::thread::sleep(Duration::from_secs(espera_arranque_s()));
    Ok(pid)
}

// ---------------------------------------------------------------------------
// THE SECRETS OF THE AGENT (SUPPLIERS) FROM DRIVE
// ---------------------------------------------------------------------------

/// Every few turns of the supervisor the secrets are searched in Drive.
///
/// MEASURED (2026-12-03): The boss authorized the secrets to live in Drive.
/// The supervisor installs them in vault 0600 of the device: without ADB and
/// without anyone writing a key on the mobile screen.
pub const CADA_CUANTOS_SECRETOS: u64 = 12;

/// The status of secret provisioning (to avoid crushing Drive).
#[derive(Debug, Clone, Default)]
pub struct EstadoSecretos {
    /// Return of the last attempt.
    pub ultimo_intento: u64,
    /// If you have already been notified that they could not be applied (the notice, ONE time).
    pub avisado: bool,
    /// The ids installed in the last successful attempt.
    pub instalados: Vec<String>,
}

/// Installs (if applicable) providers that live in Drive.
///
/// Devuelve `true` cuando se instalo algo.  El log NUNCA lleva una key:
/// just the supplier id.
pub fn asegurar_secretos(cfg: &Config, estado: &mut EstadoSecretos, turno: u64) -> bool {
    if turno.saturating_sub(estado.ultimo_intento) < cada_cuantos_secretos() {
        return false;
    }
    estado.ultimo_intento = turno;
    let sd = crate::cockpit_server::state_dir();
    match crate::secretos::aplicar_desde_drive(&sd) {
        Ok(informe) => {
            let ids: Vec<String> = informe["applied"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x["id"].as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            if !ids.is_empty() {
                super::log_linea(
                    cfg,
                    &format!("secrets installed from Drive: {}", ids.join(", ")),
                );
                write_state(
                    cfg,
                    &format!("SECRETS: {} provider(s) installed from Drive", ids.len()),
                );
            }
            estado.instalados = ids;
            estado.avisado = false;
            true
        }
        Err(e) => {
            if !estado.avisado {
                estado.avisado = true;
                super::log_linea(
                    cfg,
                    &format!("secrets: they could not be applied from Drive: {e}"),
                );
            }
            false
        }
    }
}

// THE LOOP
// ---------------------------------------------------------------------------

/// The mutable state of the supervisor (so it can be tested without loops).
#[derive(Debug, Clone, Default)]
pub struct Estado {
    /// Consecutive starting failures.
    pub fast_fails: u32,
    /// The state of the tunnel.
    pub tunel: EstadoTunel,
    /// Time of the last auto-update.
    pub ultimo_update: i64,
    /// Fallos seguidos de `responsivo`.
    pub unresponsive_streak: u32,
    /// The state of the agent's local engine (SEERE/llama-server).
    pub motor: EstadoMotor,
    /// The status of secret provisioning from Drive.
    pub secretos: EstadoSecretos,
    /// Return of the loop (so as not to repeat work each return).
    pub turno: u64,
    /// When I start the daemon for the last time (the grace of the startup).
    ///
    /// MEASURED (2026-12-06, mobile): during startup the daemon does NOT
    /// it answers /health and that is NOT a bug.
    pub arranque_daemon: Option<std::time::Instant>,
    /// How many reboots have been done due to "alive but not responding".
    ///
    /// It is the exponent of the backoff: without this the supervisor restarted in
    /// every turn.
    pub reinicios_sin_respuesta: u32,
    /// The earliest time at which another reset is allowed
    /// "alive but not responding" (the backoff).
    pub proximo_reinicio: Option<std::time::Instant>,
}

// ---------------------------------------------------------------------------
// THE JOBS THAT ONLY THE SHELL DID
//
// MEASURED (2026-12-07, lane N3): the shell supervisor (`99-megadaemon.sh`,
// 1,927 lines) did four things that the Rust supervisor did NOT do.  The
// launcher (`99-megadaemon.rust.sh`) is only SUFFICIENT when these jobs are
// here: without them the phone would boot with a daemon but without the
// persistent root shell, without the auto-update and with the obsolete
// scripts of Magisk still in `service.d`.
// ---------------------------------------------------------------------------

/// The auto-update (the `try_update` of the shell).
///
/// MEASURED (2026-12-04): the shell ran `"$BIN" movil auto-update` every
/// `MEGADAEMON_UPDATE_EVERY` seconds (6 h by default).  The cadence was
/// ALREADY declared in the state (`update_every`) and the field
/// (`ultimo_update`) existed, but NOTHING read them ⇒ the job was declared
/// and never wired.
///
/// The updater runs in a CHILD PROCESS (it may replace the binary and restart
/// the daemon: doing it in this process would take the supervisor down with
/// it).  And it only runs when the daemon is NOT alive: the daemon has its
/// own updater (every 30 min) and two updaters would install the same
/// release twice.
pub fn auto_update_if_due(cfg: &Config, estado: &mut Estado, daemon_alive: bool) {
    if cfg.update_every == 0 {
        // 0 = never (the knob says so).
        return;
    }
    if daemon_alive {
        // The daemon updates itself.
        return;
    }
    let ahora = super::ahora();
    if estado.ultimo_update != 0 && (ahora - estado.ultimo_update) < cfg.update_every as i64 {
        return;
    }
    estado.ultimo_update = ahora;
    let Ok(ejecutable) = std::env::current_exe() else {
        return;
    };
    let mut cmd = std::process::Command::new(ejecutable);
    cmd.args(["movil", "auto-update"]);
    cmd.env_clear();
    for (k, v) in cfg.entorno_del_hijo(false) {
        cmd.env(k, v);
    }
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());
    match cmd.spawn() {
        Ok(mut hijo) => {
            super::log_linea(
                cfg,
                &format!(
                    "auto-update: the native updater started (PID {})",
                    hijo.id()
                ),
            );
            std::thread::spawn(move || {
                let _ = hijo.wait();
            });
        }
        Err(e) => super::log_linea(cfg, &format!("auto-update: it could not be started: {e}")),
    }
}

/// The persistent ROOT shell (the `ensure_shell_service` of the shell).
///
/// MEASURED (2026-11-21): the agentic loop cannot open a `su` per call: on
/// this phone each call creates 2+ processes and the machine goes to the
/// limit (load 17.65, 876 processes) ⇒ a closed loop takes the phone down.
/// With ONE live shell per unix socket the calls cost 0 processes.
///
/// The binary (`md-shell-serve`) is a separate one that lives in the prefix.
/// If it is not there, nothing is done (it is optional).
pub fn ensure_persistent_shell(cfg: &Config) {
    let bin = cfg.prefix.join("md-shell-serve");
    if !bin.exists() {
        return;
    }
    if !procs::escanear("md-shell-serve").is_empty() {
        // It is alive: nothing is done.
        return;
    }
    let socket = cfg.state_dir().join("shell.sock");
    let _ = std::fs::create_dir_all(cfg.state_dir());
    let mut cmd = std::process::Command::new("su");
    cmd.arg("-mm")
        .arg("-c")
        .arg(format!("{} {}", bin.display(), socket.display()));
    cmd.stdin(std::process::Stdio::null());
    match cmd.spawn() {
        Ok(mut hijo) => {
            super::log_linea(
                cfg,
                &format!("the persistent root shell started (PID {})", hijo.id()),
            );
            std::thread::spawn(move || {
                let _ = hijo.wait();
            });
        }
        Err(e) => super::log_linea(
            cfg,
            &format!("the persistent root shell: it could not be started: {e}"),
        ),
    }
}

/// The OBSOLETE MCP legacy tunnel (port 8765) is stopped.
///
/// MEASURED (2025-11-23, S21): MCP is served by the daemon on the SAME port
/// as the cockpit (`$PORT`).  Nobody listens on 8765 ⇒ that tunnel could
/// never work, and yet the supervisor relaunched it every ~30 s: the log was
/// full of "the new URL does NOT respond" and the phone sat in the "thermal"
/// class (53-62 C) because of that loop.
///
/// It is off by default and it can be turned on with
/// `MD_MCP_LEGACY_TUNNEL=1` (for an old client that still points to 8765).
pub fn stop_obsolete_mcp_tunnel(cfg: &Config) {
    if std::env::var("MD_MCP_LEGACY_TUNNEL").ok().as_deref() == Some("1") {
        return;
    }
    // The instances of the tunnel of 8765 (the argv is verified: never a
    // `pkill -f`).
    let (candidatos, _) = roles::barrido(roles::RolMovil::Cloudflared);
    let mut muertos: Vec<i32> = Vec::new();
    for p in candidatos {
        if p.argv.iter().any(|a| a.contains("127.0.0.1:8765")) {
            if procs::senal(p.pid, procs::SIGTERM) {
                muertos.push(p.pid);
            }
        }
    }
    if !muertos.is_empty() {
        super::log_linea(
            cfg,
            &format!("tunnel: the obsolete mcp-legacy instances were stopped ({muertos:?})"),
        );
    }
}

/// The OBSOLETE supervisors (`.bak`) are removed at boot.
///
/// MEASURED (2026-11-28, mobile): Magisk runs EVERY executable in
/// `/data/adb/service.d/`, so the backup of the supervisor
/// (`99-megadaemon.sh.bak-50k`) was a SECOND supervisor: the two fought over
/// the daemon ("daemon not responding /health (failure 3/3)" every ~5 min)
/// and the old one relaunched the `mcp-legacy` tunnel in a loop (measured:
/// 12 reboots / 15 min).
///
/// The processes are stopped BY PID (the argv is verified) and the files are
/// deleted: Magisk would run them at the next boot.
pub fn remove_obsolete_supervisors(cfg: &Config) {
    for p in procs::escanear("99-megadaemon.sh.bak") {
        if procs::senal(p.pid, procs::SIGKILL) {
            super::log_linea(
                cfg,
                &format!("the obsolete supervisor was stopped (PID {})", p.pid),
            );
        }
    }
    let Some(service_d) = cfg.prefix.parent().map(|p| p.join("service.d")) else {
        return;
    };
    let Ok(entradas) = std::fs::read_dir(&service_d) else {
        return;
    };
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        if !nombre.starts_with("99-megadaemon.sh.bak") {
            continue;
        }
        let ruta = e.path();
        if std::fs::remove_file(&ruta).is_ok() {
            super::log_linea(
                cfg,
                &format!("the obsolete copy was deleted ({})", ruta.display()),
            );
        }
    }
}

/// Take the **position** of the supervisor (single supervisor on mobile).
///
/// MEASURED (2026-11-28): 4 supervisores vivos ⇒ 4 daemons + 4 `cloudflared`
/// + 4 watchdogs ⇒ `load1=58`.  El puesto se toma con un cerrojo ATÓMICO.
pub fn tomar_puesto(cfg: &Config) -> bool {
    match procs::lock_toma(&cfg.lock_supervisor) {
        procs::Toma::Tomado => return true,
        procs::Toma::Ocupado => {
            super::log_linea(
                cfg,
                "ya hay un supervisor vivo: no arranco (el canonico manda; para forzar uno nuevo: \
                 rm -f el cerrojo y el fichero de PID)",
            );
            return false;
        }
        procs::Toma::Desconocido => {
            // You cannot know if there is another supervisor: it is only started if the
            // sweep does NOT find any (and the sweep is conclusive).
            let (candidatos, completo) = roles::barrido(roles::RolMovil::Supervisor);
            if !candidatos.is_empty() {
                super::log_linea(
                    cfg,
                    "hay otro supervisor vivo: no arranco (el canonico manda)",
                );
                return false;
            }
            if !completo {
                super::log_linea(
                    cfg,
                    "no se puede saber si hay otro supervisor (cmdline ilegible): no arranco",
                );
                return false;
            }
            // Second attempt (in case someone else took it in between).
            return procs::lock_toma(&cfg.lock_supervisor) == procs::Toma::Tomado;
        }
    }
}

/// Materialize the V2 web template in the prefix BEFORE starting the daemon.
///
/// MEASURED (2026-11-23): se servía `cockpit_template.html` (la V1) ⇒ «la
/// "web UI is the worst thing about the project."  V2 is embedded in the binary, so
/// If there is none on disk, the embedded one is served: the UI never falls into the
/// placeholder.  This is the `ensure_web_template` shell, in Rust.
pub fn asegurar_plantilla_web(cfg: &Config) {
    let destino = cfg.prefix.join("web").join("cockpit_v2.html");
    if destino.is_file() {
        std::env::set_var("MEGADAEMON_WEB_TEMPLATE_V2", &destino);
        return;
    }
    let _ = std::fs::create_dir_all(cfg.prefix.join("web"));
    for src in [
        "/data/user/0/com.agy/files/megadaemon/web/cockpit_v2.html",
        "/sdcard/megadaemon/web/cockpit_v2.html",
        "/sdcard/Download/megadaemon/web/cockpit_v2.html",
    ] {
        if std::path::Path::new(src).is_file() && std::fs::copy(src, &destino).is_ok() {
            std::env::set_var("MEGADAEMON_WEB_TEMPLATE_V2", &destino);
            super::log_linea(cfg, &format!("web template V2 copied from {src}"));
            return;
        }
    }
    // No template on disk: the binary serves the embedded (it is not a bug).
}

/// Synchronize the session token in the Antigravity MCP config.
///
/// MEASURED (2026-12-04, the boss: "replace the shell with Rust"): this
/// hacía `sync_antigravity_bridge`, que lanzaba PYTHON cada minuto para
/// write the token to `mcp_config.json`.  Here it is native: the JSON is read,
/// the header of the servers that point to the MCP of the daemon is updated
/// and is written atomically, with the owner and mode of the app (what
/// write root and the app has to be able to read it).
pub fn sincronizar_puente_antigravity(cfg: &Config) {
    use serde_json::{json, Value};
    let ruta_cfg =
        std::path::Path::new("/data/user/0/com.agy/files/.gemini/config/mcp_config.json");
    let Ok(tok) = std::fs::read_to_string(cfg.prefix.join("state").join("cockpit_token")) else {
        return;
    };
    let tok = tok.trim().to_string();
    if tok.is_empty() || !ruta_cfg.is_file() {
        return;
    }
    // If the token and the file have not changed, nothing is touched (the mobile does not
    // drags one process per minute).
    let huella = crate::self_update::sha256_hex(tok.as_bytes())[..16].to_string();
    let estado = cfg.prefix.join("state");
    let f_huella = estado.join("agy_bridge.sha16");
    let mtime = std::fs::metadata(ruta_cfg)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let f_mtime = estado.join("agy_bridge.mtime");
    let previo = std::fs::read_to_string(&f_huella).unwrap_or_default();
    let previo_m = std::fs::read_to_string(&f_mtime).unwrap_or_default();
    if previo.trim() == huella && previo_m.trim() == mtime.to_string() {
        return;
    }

    let Ok(texto) = std::fs::read_to_string(ruta_cfg) else {
        return;
    };
    let Ok(mut data) = serde_json::from_str::<Value>(&texto) else {
        return;
    };
    let Some(servers) = data.get_mut("mcpServers").and_then(|s| s.as_object_mut()) else {
        return;
    };
    let mut cambiado = false;
    for (_nombre, spec) in servers.iter_mut() {
        let Some(obj) = spec.as_object_mut() else {
            continue;
        };
        let url = obj.get("url").and_then(|u| u.as_str()).unwrap_or("");
        if !url.contains("127.0.0.1:9090/mcp") && !url.contains("localhost:9090/mcp") {
            continue;
        }
        let headers = obj.entry("headers").or_insert_with(|| json!({}));
        if headers.get("X-Seere-Auth-Token").and_then(|v| v.as_str()) != Some(tok.as_str()) {
            headers["X-Seere-Auth-Token"] = json!(tok);
            cambiado = true;
        }
    }
    if !cambiado {
        // The token was already fine: only the file is left readable by the app.
        dejar_legible_para_la_app(ruta_cfg);
        return;
    }
    let tmp = ruta_cfg.with_extension("json.tmp");
    let Ok(serializado) = serde_json::to_string_pretty(&data) else {
        return;
    };
    if std::fs::write(&tmp, format!("{serializado}\n")).is_ok()
        && std::fs::rename(&tmp, ruta_cfg).is_ok()
    {
        dejar_legible_para_la_app(ruta_cfg);
        let _ = std::fs::write(&f_huella, &huella);
        let _ = std::fs::write(&f_mtime, mtime.to_string());
        super::log_linea(cfg, "Antigravity bridge: session token synchronised");
    }
}

/// Leave a file with the owner and mode of the app (written by root and
/// app has to be able to read and manage it).
fn dejar_legible_para_la_app(ruta: &std::path::Path) {
    #[cfg(unix)]
    {
        if let Ok(meta) = std::fs::metadata("/data/user/0/com.agy") {
            use std::os::unix::fs::MetadataExt;
            let _ = std::os::unix::fs::chown(ruta, Some(meta.uid()), Some(meta.gid()));
        }
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = ruta;
}

/// The "fingerprint" of the binary on disk: (size, mtime in seconds).
///
/// MEASURED (2026-12-07, the boss's phone): the auto-update **replaces the
/// file** of the binary, but the process that was already running it keeps
/// the OLD inode (measured: `/proc/22694/exe` → `megadaemon-core (deleted)`,
/// sha16 `ccb3b39e…`, against the `ce361553…` of the disk).  That supervisor
/// ran for 10 h with the old code, and with it the leak of zombies.
fn firma_del_binario(ruta: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(ruta).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some((meta.len(), mtime))
}

/// If the binary on disk is not the one being executed, the process
/// **re-executes** with the new one.
///
/// It uses `exec` and not `exit`: the PID, the lock and the PID file stay
/// valid, so the handover **does not depend** on the keeper nor on
/// `service.d` (neither of them was alive on that phone: measured 2026-12-07).
fn reejecutar_si_el_binario_cambio(cfg: &Config, inicial: Option<(u64, u64)>) -> bool {
    let Some(inicial) = inicial else {
        return false;
    };
    let actual = firma_del_binario(&cfg.bin);
    if actual == Some(inicial) {
        return false;
    }
    super::log_linea(
        cfg,
        &format!(
            "el binario del disco ha cambiado ({}): me re-ejecuto con el nuevo",
            cfg.bin.display()
        ),
    );
    use std::os::unix::process::CommandExt;
    let err = std::process::Command::new(&cfg.bin).arg("supervisor").exec();
    super::log_linea(
        cfg,
        &format!("no se pudo re-ejecutar el binario nuevo: {err}"),
    );
    false
}

/// The supervisor loop.
///
/// **No returns**: ends the process (like the shell's `while true`).
pub fn correr(cfg: &Config) -> ! {
    let cfg = cfg.clone();
    if !tomar_puesto(&cfg) {
        std::process::exit(0);
    }
    // MEASURED (2026-12-07, the boss's phone): 1,464 `[megadaemon-core]`
    // zombies piled up by a supervisor that had been running the OLD binary
    // for 10 h.  This thread reaps any zombie of this process every 200 ms
    // (with a threshold of 2 s, so it does not steal the status from a thread
    // that is in `child.wait()`): that way NO child can stay a zombie, no
    // matter where it comes from.
    std::thread::spawn(|| loop {
        crate::sys::reaper::recolectar_zombis(2);
        std::thread::sleep(Duration::from_secs(2));
    });
    // The signature of the binary with which we start: if the file on the disk
    // changes (auto-update), the process is re-executed with the new one instead of
    // continue 10 hours with the old man.
    let firma_binario = firma_del_binario(&cfg.bin);
    let mio = std::process::id() as i32;
    let _ = procs::pid_escribe(&cfg.pid_supervisor, mio);
    super::log_linea(
        &cfg,
        &format!("supervisor arrancado (PID {mio}), puesto tomado"),
    );
    write_state(
        &cfg,
        &format!("ARRANCANDO: supervisor activo, puerto {}", cfg.port),
    );

    // The Antigravity web template and bridge, BEFORE launching (the
    // shell lo hacía en `ensure_web_template` y `sync_antigravity_bridge`).
    asegurar_plantilla_web(&cfg);
    sincronizar_puente_antigravity(&cfg);
    // The obsolete supervisors (`.bak`) of `service.d`: Magisk would run
    // them at the next boot and there would be TWO supervisors fighting.
    remove_obsolete_supervisors(&cfg);

    let sonda = SondaReal;
    let mut estado = Estado::default();
    let mut turno_shell_jobs: u64 = 0;
    // Tunnels are raised BEFORE starting the daemon: the public URL
    // It does not depend on the cockpit being ready.
    let _ = asegurar_tunel(&cfg, &mut estado.tunel, &sonda);

    let mut circuit = crate::ctl::CircuitBreaker::default();
    loop {
        if crate::ctl::is_paused(&cfg.prefix) {
            super::log_linea(
                &cfg,
                "supervisor: PAUSED sentinel detected; exiting cleanly",
            );
            write_state(&cfg, "PAUSED: halted by PAUSED sentinel");
            std::process::exit(0);
        }
        // The disk binary may have changed (auto-update): if so,
        // This process is re-executed with the new one (the PID and the lock
        // siguen siendo válidos).
        let _ = reejecutar_si_el_binario_cambio(&cfg, firma_binario);
        rotar_log(&cfg);
        podar_caches(&cfg, super::ahora());
        // The jobs that only the shell did (once a minute: they are cheap
        // and they must NOT be done on every turn of the loop).
        turno_shell_jobs = turno_shell_jobs.wrapping_add(1);
        if turno_shell_jobs % 12 == 0 {
            ensure_persistent_shell(&cfg);
            stop_obsolete_mcp_tunnel(&cfg);
        }
        // The Antigravity bridge resyncs when the token changes or
        // the file (the fingerprint avoids touching anything if it has not changed).
        sincronizar_puente_antigravity(&cfg);
        // MEASURED (2026-12-06, mobile): the tunnel was SECURED only in the
        // branch "the daemon is ALIVE": if the daemon died, the tunnel was
        // was left fallen and the cell phone was left WITHOUT ENTRY DOOR (530
        // measured at 22:44 UTC).  Now it is secured in EVERY turn (live
        // or dead): the tunnel is the entrance to the mobile, not an extra of the
        // daemon.
        let _ = asegurar_tunel(&cfg, &mut estado.tunel, &sonda);

        match estado_daemon(&cfg) {
            procs::EstadoPid::Inconcluyente => {
                // INCONCLUSIVE: cannot know if the daemon lives ⇒ NOT
                // relaunch (golden rule) and NOT touch anything.
                super::log_linea(
                    &cfg,
                    "no se puede comprobar si el daemon vive (cmdline ilegible): no relanzo",
                );
            }
            procs::EstadoPid::Muerto => {
                if let Some(t0) = estado.arranque_daemon.take() {
                    match circuit.record_exit(std::time::Instant::now(), t0.elapsed(), None) {
                        None => {
                            super::log_linea(
                                &cfg,
                                "supervisor: circuit breaker TRIPPED (too many crashes); halting restarts cleanly",
                            );
                            write_state(&cfg, "TRIPPED: circuit breaker halted restart loop");
                            std::process::exit(0);
                        }
                        Some(wait) => {
                            super::log_linea(
                                &cfg,
                                &format!("supervisor: backing off {}s before relaunch", wait.as_secs()),
                            );
                            std::thread::sleep(wait);
                        }
                    }
                }
                // MEASURED (2026-12-07): the auto-update of the shell
                // (`try_update`) had no native counterpart: the cadence was
                // declared and never read.  It only runs when the daemon is
                // NOT alive (the daemon updates itself: two updaters would
                // install the same release twice).
                auto_update_if_due(&cfg, &mut estado, false);
                super::log_linea(&cfg, "megadaemon no esta corriendo: relanzando");
                match arrancar_daemon(&cfg) {
                    Arranque::Vivo(_) => {
                        estado.fast_fails = 0;
                        estado.unresponsive_streak = 0;
                        // MEASURED (2026-12-06, mobile): the grace of
                        // boot starts here: the daemon has just
                        // Get up and still don't answer /health.
                        estado.arranque_daemon = Some(std::time::Instant::now());
                    }
                    Arranque::Reintentar(motivo) => {
                        estado.fast_fails += 1;
                        super::log_linea(
                            &cfg,
                            &format!(
                                "ERROR: {motivo} (fallo rapido #{}/{})",
                                estado.fast_fails, cfg.max_fast_fails
                            ),
                        );
                        if estado.fast_fails >= cfg.max_fast_fails {
                            if auto_rollback(&cfg) {
                                estado.fast_fails = 0;
                            } else {
                                write_state(
                                    &cfg,
                                    "FALLO_CODIGO: el binario muere al arrancar; se reintentara cada 5 min",
                                );
                                super::log_linea(
                                    &cfg,
                                    "el supervisor NO se rinde (reintenta cada 5 min)",
                                );
                                std::thread::sleep(Duration::from_secs(reintento_s()));
                                estado.fast_fails = 0;
                            }
                        }
                        let s = backoff(estado.fast_fails);
                        std::thread::sleep(Duration::from_secs(s));
                    }
                    Arranque::Parar(motivo) => {
                        write_state(&cfg, &format!("FALLO_CODIGO: {motivo}"));
                        std::thread::sleep(Duration::from_secs(reintento_s()));
                    }
                }
            }
            _ => {
                estado.fast_fails = 0;
                // v15: alive ≠ functional (a mutex poisoned by a panic
                // leaves the process alive but each request dies halfway).
                if !daemon_responsivo(&cfg, &sonda) {
                    // MEASURED (2026-12-06, mobile): with load1=22 and
                    // 8,834 tasks a /health can take MORE than the timeout of
                    // the probe => the supervisor killed a HEALTHY daemon
                    // (3 failures in a row) and relaunched it every 5 s (the
                    // loop the boss saw).  Now there is a GRACE (during the
                    // start it does not count), the threshold is 12 and
                    // there is a BACKOFF (it does not restart every turn).
                    let en_gracia = en_gracia_arranque(
                        estado.arranque_daemon,
                        std::time::Instant::now(),
                        gracia_arranque_s(),
                    );
                    if en_gracia {
                        // The grace: the daemon has just started and does
                        // not answer yet.  It is NOT a failure.
                        estado.unresponsive_streak = 0;
                        super::log_linea(
                            &cfg,
                            "el daemon no responde /health pero esta en la gracia de arranque: no lo cuento como fallo",
                        );
                    } else {
                        estado.unresponsive_streak += 1;
                        super::log_linea(
                            &cfg,
                            &format!(
                                "el daemon no responde /health (fallo {}/{})",
                                estado.unresponsive_streak,
                                fallos_sin_respuesta()
                            ),
                        );
                        // The backoff: between a restart and the next one
                        // there is a wait (10 s, 20 s, 40 s... up to 300 s).
                        let toca = estado
                            .proximo_reinicio
                            .map(|t| std::time::Instant::now() >= t)
                            .unwrap_or(true);
                        if estado.unresponsive_streak >= fallos_sin_respuesta() && toca {
                            estado.unresponsive_streak = 0;
                            estado.reinicios_sin_respuesta =
                                estado.reinicios_sin_respuesta.saturating_add(1);
                            let espera = backoff(estado.reinicios_sin_respuesta);
                            estado.proximo_reinicio =
                                Some(std::time::Instant::now() + Duration::from_secs(espera));
                            super::log_linea(
                                &cfg,
                                &format!(
                                    "el daemon esta VIVO pero NO responde: lo reinicio (puede ser un mutex envenenado); el siguiente reinicio no antes de {espera} s"
                                ),
                            );
                            reiniciar_daemon(&cfg);
                            estado.arranque_daemon = Some(std::time::Instant::now());
                        }
                    }
                } else {
                    estado.unresponsive_streak = 0;
                }
                aplicar_politica_energia(&cfg);
                // MEASURED (2026-12-03): The agent's local engine
                // supervisaba el shell y no Rust => en el movil el agente
                // was left without its own engine (and without a voice with the cloud in
                // pause).  Now Rust's supervisor also raises it.
                let _ = asegurar_motor_local(&cfg, &mut estado.motor);
                // The secrets (providers) come from Drive: the vault
                // 0600 of the device updates itself.
                estado.turno = estado.turno.wrapping_add(1);
                let _ = asegurar_secretos(&cfg, &mut estado.secretos, estado.turno);
                write_url(&cfg);
            }
        }
        std::thread::sleep(Duration::from_secs(cfg.interval_vigila));
    }
}

/// The **tunnel only** loop (for when you want to separate from the
/// supervisor: `megadaemon-movil tunnel`).
pub fn correr_tunel(cfg: &Config) -> ! {
    let cfg = cfg.clone();
    let sonda = SondaReal;
    let mut estado = EstadoTunel::default();
    let mut ultimo_canal: Option<std::time::Instant> = None;
    loop {
        let _ = asegurar_tunel(&cfg, &mut estado, &sonda);
        // MEASURED (2026-12-04): shell watchdog published channel
        // (channel.json + the paste + the repo) and the native loop didn't do it:
        // Without this, the fleet goes blind when the tunnel changes direction.
        // hostname.  Here it is, in Rust.
        // MEASURED (2026-12-05): it used to publish on EVERY turn (every 5 s).
        let toca = ultimo_canal
            .map(|t| t.elapsed().as_secs() >= PUBLICAR_CANAL_CADA_S)
            .unwrap_or(true);
        if toca {
            publicar_canal(&cfg);
            ultimo_canal = Some(std::time::Instant::now());
        }
        std::thread::sleep(Duration::from_secs(cfg.interval_vigila));
    }
}

/// How often the channel is published from the tunnel loop.
const PUBLICAR_CANAL_CADA_S: u64 = 60;

/// How often is it checked that the repo still has the live URL.
const VERIFICAR_CADA_S: u64 = 300;

/// The last release in the repo (the URL and when it was verified).
static ULTIMA_PUBLICACION: std::sync::Mutex<Option<(String, std::time::Instant)>> =
    std::sync::Mutex::new(None);

/// Publica el canal: el estado local (`channel.json` + el paste) y, si hay
/// GitHub token, the `state/channel.json` of the repo (what fleet uses
/// to rediscover the mobile when the tunnel regenerates its hostname).
///
/// MEASURED (2026-12-05, the boss's mobile): this loop published in the repo
/// in EVERY cycle (one commit every 15 s) and without verifying anything.  now only
/// publishes when the URL changed or when the repo does NOT have the live URL, and
/// He always checks it by reading it back.
pub fn publicar_canal(cfg: &Config) {
    let sd = cfg.state_dir().to_string_lossy().to_string();
    let url = leer_url_tunel(cfg);
    let _ = crate::channel::publish(Some(&sd), url.as_deref(), None, None, None);
    // MEASURED (2026-12-04): the knob `tunel.publicar_url` was documented and
    // NOBODY read it: the channel (with the public URL of the device) was
    // ALWAYS published in the paste AND in the public repository.  Now the
    // configuration you decide: with the knob off the local state is kept but
    // the URL does not leave the device.
    if !crate::channel::publicacion_url_activada() {
        return;
    }
    let Some(viva) = url.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    let ahora = std::time::Instant::now();
    let (cambiada, toca_verificar) = match ULTIMA_PUBLICACION.lock().ok().and_then(|g| g.clone()) {
        Some((ultima, cuando)) => (
            ultima != viva,
            ahora.duration_since(cuando).as_secs() >= VERIFICAR_CADA_S,
        ),
        None => (true, true),
    };
    if !cambiada && !toca_verificar {
        return;
    }
    if !cambiada {
        // The repo may already have the live URL: if it does, there is no commit.
        let token = token_de_github(&sd);
        if let Some(leido) = crate::channel::leer_repo(
            "boolforge",
            "megadaemon",
            "state/channel.json",
            token.as_deref(),
        ) {
            if leido
                .get("quick")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                == viva
            {
                marcar_publicacion(viva, ahora);
                return;
            }
        }
    }
    // MEASURED (2026-12-12, the audit): the result was discarded and the URL
    // was marked as published even when the repo did NOT carry it, so the
    // fleet kept a stale URL for up to five minutes and the sandbox could not
    // rediscover the phone.  It is marked ONLY when the read-back says ok.
    let publicado = crate::channel::publicar_y_verificar(Some(&sd), Some(viva));
    if publicado.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        marcar_publicacion(viva, ahora);
    } else {
        eprintln!(
            "supervisor: the channel was NOT published: {}",
            publicado
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
        );
    }
}

/// Remember the URL that is in the repo and when it was verified.
fn marcar_publicacion(url: &str, cuando: std::time::Instant) {
    if let Ok(mut g) = ULTIMA_PUBLICACION.lock() {
        *g = Some((url.to_string(), cuando));
    }
}

/// The GitHub token (never printed): the 0600 file of the state or the
/// around.
fn token_de_github(sd: &str) -> Option<String> {
    for nombre in [".gh_token", "github.token"] {
        if let Ok(t) = std::fs::read_to_string(std::path::Path::new(sd).join(nombre)) {
            let t = t.trim().to_string();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    for var in ["MEGADAEMON_GITHUB_TOKEN", "GITHUB_TOKEN"] {
        if let Ok(t) = std::env::var(var) {
            let t = t.trim().to_string();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

/// Is the daemon **responsive**?  (not just if he is alive).
///
/// MEASURED (2026-11-23): con la API key obligatoria, `/api/power` responde
/// `401` ⇒ el watchdog contaba "el daemon no responde" 3 veces ⇒ lo
/// restarted ⇒ **1644 restarts** in the log.  Here `200`, `401` and `403`
/// mean "**answered**" ⇒ is alive.
pub fn daemon_responsivo(cfg: &Config, sonda: &dyn Sonda) -> bool {
    let url = format!("http://127.0.0.1:{}/health", cfg.port);
    // The read timeout of THIS probe is a knob (red.supervisor_sonda_read_timeout_s):
    // is the multiplier of the expensive restart case (12 failures x (5 s return
    // + timeout) = 6 min with a live-but-hanging daemon).  No other
    // probe uses the knob.
    let codigo = sonda.codigo_con_timeout(&url, sonda_read_timeout_s());
    matches!(codigo, 200 | 401 | 403)
}

/// Restart the daemon (SIGKILL + wait for the port to become free).
///
/// MEASURED (2026-11-23): con `pkill` (SIGTERM) + 3 s de espera el proceso
/// old one kept listening to the alias ports ⇒ the new daemon did not listen to them
/// could link ("Address already in use") ⇒ the Web UI was DEAD.
/// Now: SIGKILL + actual wait for `/proc/net/tcp` to stop displaying the
/// port in LISTEN.
pub fn reiniciar_daemon(cfg: &Config) {
    // Primero el daemon registrado (verificado por su `starttime`) y luego
    // those that appear in the scan (verified by their `argv`): they will never be
    // kills a PID without checking that it is yours.
    let mut objetivos: Vec<i32> = Vec::new();
    if let Some((pid, starttime)) = procs::pid_lee(&cfg.pid_daemon) {
        if starttime != 0 {
            if let Some((ahora, _)) = procs::info_proceso(pid) {
                if ahora == starttime {
                    objetivos.push(pid);
                }
            }
        }
    }
    for p in procs::seleccionados(&["megadaemon-core", "cockpit"]) {
        // The cmdline is reread JUST before the kill.
        if procs::cmdline(p.pid)
            .map(|c| c.contains(&"cockpit".to_string()))
            .unwrap_or(false)
        {
            objetivos.push(p.pid);
        }
    }
    objetivos.sort_unstable();
    objetivos.dedup();
    // MEASURED (2026-12-06, mobile): before it was SIGKILL DIRECT: the daemon
    // He didn't have time to close his status (and the cell phone was left with the
    // busy port).  Now: SIGTERM first (clean close) and if it follows
    // I live after the wait, SIGKILL.
    for pid in &objetivos {
        let _ = procs::senal(*pid, procs::SIGTERM);
    }
    let limite = std::time::Instant::now() + Duration::from_secs(espera_sigterm_s());
    while std::time::Instant::now() < limite {
        if objetivos.iter().all(|p| !procs::vivo(*p)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let mut muertos = Vec::new();
    for pid in &objetivos {
        if procs::vivo(*pid) && procs::senal(*pid, procs::SIGKILL) {
            muertos.push(*pid);
        }
    }
    if !muertos.is_empty() {
        super::log_linea(cfg, &format!("daemon reiniciado (muertos: {muertos:?})"));
    }
    // Really wait for the port to be free.
    for _ in 0..espera_puerto_intentos() {
        if !super::puerto_en_escucha(cfg.port) {
            break;
        }
        std::thread::sleep(Duration::from_secs(espera_salud_s()));
    }
    let _ = arrancar_daemon(cfg);
}

// ---------------------------------------------------------------------------
// UTILIDADES
// ---------------------------------------------------------------------------

/// Open the log in "append" mode (for children's `stdout`/`stderr`).
///
/// * `O_NOFOLLOW`: the log cannot be a symlink planted by another
/// process (chief directive, 2026-11-30).  If the file **is** a
/// symlink, it is retried without the flag and it is warned: the runtime cannot
/// being left without a log by a defense.
/// * `O_CLOEXEC`: Rust puts it in all the files it opens ⇒ the log does not
/// It is inherited to children who do not need it.
/// * `0644` mode: created with the requested mode (not the `umask` one).
pub fn abrir_log(ruta: &Path) -> Option<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(p) = ruta.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let mut opciones = std::fs::OpenOptions::new();
    opciones.create(true).append(true).mode(0o644);
    match opciones.custom_flags(libc::O_NOFOLLOW).open(ruta) {
        Ok(f) => Some(f),
        Err(e) => {
            // It may be a symlink (ELOOP) or another error.  It is retried without
            // `O_NOFOLLOW` para no perder el log.
            let plano = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o644)
                .open(ruta);
            match plano {
                Ok(f) => {
                    eprintln!(
                        "aviso: el log {} se abrió sin O_NOFOLLOW ({e})",
                        ruta.display()
                    );
                    Some(f)
                }
                Err(e2) => {
                    eprintln!("aviso: no se pudo abrir el log {}: {e2}", ruta.display());
                    None
                }
            }
        }
    }
}

/// The son **`setsid`** (he is not the overseer's son ⇒ he does not die with him).
///
/// The `unsafe` lives in [`crate::mobile::sys`] (the border): there is no
/// una línea de `libc`.
pub fn desensillar_publica(cmd: &mut std::process::Command) {
    crate::mobile::sys::desensillar(cmd);
}

/// Is the file executable?
pub fn es_ejecutable(ruta: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(ruta)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Mark the file as executable (`chmod 755`).
pub fn set_ejecutable(ruta: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(ruta) {
        let mut perm = meta.permissions();
        perm.set_mode(0o755);
        let _ = std::fs::set_permissions(ruta, perm);
    }
}

/// The first 16 characters of the file's SHA-256 (`""` if not possible).
pub fn sha16(ruta: &Path) -> String {
    match sha256_hex(ruta) {
        Some(s) => {
            let n = sha16_chars().min(s.len());
            s[..n].to_string()
        }
        None => String::new(),
    }
}

/// The SHA-256 of the file (hexadecimal), or `None`.
pub fn sha256_hex(ruta: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(ruta).ok()?;
    let mut h = Sha256::new();
    h.update(&bytes);
    // sha2 0.11: the digest is an `Array` and it does not implement
    // `LowerHex`; `util_text::hex` builds the same string as before.
    Some(crate::util_text::hex(&h.finalize()))
}

/// Lee un número de un fichero de `sysfs` (sin `cat | tr`: 0 forks).
fn leer_numero(ruta: &Path) -> Option<i64> {
    let texto = std::fs::read_to_string(ruta).ok()?;
    let digitos: String = texto.chars().filter(|c| c.is_ascii_digit()).collect();
    if digitos.is_empty() {
        return None;
    }
    digitos.parse::<i64>().ok()
}

/// Lee un texto de `sysfs` (sin `cat`: 0 forks).
fn leer_texto(ruta: &Path) -> String {
    std::fs::read_to_string(ruta)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// La RAM disponible (kB), leída de `/proc/meminfo` (sin `awk`: 0 forks).
fn leer_meminfo_disponible() -> Option<i64> {
    let texto = std::fs::read_to_string("/proc/meminfo").ok()?;
    for linea in texto.lines() {
        if let Some(resto) = linea.strip_prefix("MemAvailable:") {
            let primero = resto.split_whitespace().next()?;
            return primero.parse::<i64>().ok();
        }
    }
    None
}

/// The maximum system temperature (°C) between all thermal zones.
fn temp_maxima() -> Option<i64> {
    let Ok(entradas) = std::fs::read_dir("/sys/class/thermal") else {
        return None;
    };
    let mut max: i64 = 0;
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        if !nombre.starts_with("thermal_zone") {
            continue;
        }
        if let Some(v) = leer_numero(&e.path().join("temp")) {
            let c = if v > 1000 { v / 1000 } else { v };
            if c > max {
                max = c;
            }
        }
    }
    if max > 0 {
        Some(max)
    } else {
        None
    }
}

/// The free disk (kB) of the mobile data partition.
///
/// The `unsafe` (the call to `statvfs`) lives in [`crate::mobile::sys`].
fn disco_libre_kb() -> Option<i64> {
    crate::mobile::sys::disco_libre_kb("/storage/emulated/0")
}

/// The daemon's RSS (kB), read from `/proc/<pid>/status` (without `awk`).
fn rss_del_daemon(cfg: &Config) -> Option<i64> {
    let pid = procs::pid_lee(&cfg.pid_daemon).map(|(p, _)| p)?;
    let texto = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for linea in texto.lines() {
        if let Some(resto) = linea.strip_prefix("VmRSS:") {
            return resto.split_whitespace().next()?.parse::<i64>().ok();
        }
    }
    None
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "md-f1-sup-{}-{}-{}",
            std::process::id(),
            nombre,
            super::super::ahora()
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn the_notice_is_written_once_per_episode() {
        let mut estado = EstadoMotor::default();
        assert!(log_once(
            &mut estado,
            "the pressure of the memory is critical"
        ));
        // The same notice: it does NOT come back (the loop turns every 5 s).
        assert!(!log_once(
            &mut estado,
            "the pressure of the memory is critical"
        ));
        // Another notice: it IS written (the situation changed).
        assert!(log_once(
            &mut estado,
            "the pressure of the memory is at the warning level"
        ));
        // And the first one comes back after the change (it is news again).
        assert!(log_once(
            &mut estado,
            "the pressure of the memory is critical"
        ));
    }

    #[test]
    fn el_backoff_crece_y_se_acota() {
        assert_eq!(backoff(0), 10);
        assert_eq!(backoff(1), 20);
        assert_eq!(backoff(2), 40);
        assert_eq!(backoff(3), 80);
        assert_eq!(backoff(4), 160);
        assert_eq!(backoff(5), 300);
        assert_eq!(backoff(9), 300);
    }

    #[test]
    fn el_tunel_muerto_solo_con_los_codigos_explicitos() {
        // MEASURED (2026-11-25): 000 = neither edge nor origin => dead.
        assert!(tunel_muerto(0));
        assert!(tunel_muerto(530));
        assert!(tunel_muerto(521));
        assert!(tunel_muerto(522));
        // MEASURED (2026-12-07): 502/503/504 = "the edge could not reach the
        // origin" => the tunnel is NOT SERVING.  Who is to blame is decided by
        // the local origin (see `veredicto_tunel`).
        assert!(tunel_muerto(502));
        assert!(tunel_muerto(503));
        assert!(tunel_muerto(504));
        // The daemon answered (the credential is the problem, not the tunnel).
        assert!(!tunel_muerto(200));
        assert!(!tunel_muerto(401));
        assert!(!tunel_muerto(403));
    }

    #[test]
    fn un_tunel_muerto_con_el_proceso_vivo_se_repara() {
        // MEASURED (2026-12-07, the phone): the watchdog detected the dead
        // tunnel and gave up because the registered cloudflared was ALIVE
        // ("the registered cloudflared is still alive: I do not relaunch it").
        // The liveness of the PROCESS is not the liveness of the TUNNEL: with
        // the origin answering, a 502 means the tunnel is at fault.
        assert_eq!(
            veredicto_tunel(502, EstadoOrigen::Vivo, None),
            VeredictoTunel::Muerto
        );
        assert_eq!(
            veredicto_tunel(0, EstadoOrigen::Vivo, Some(0)),
            VeredictoTunel::Muerto,
            "zero connections with the edge: the process lives but it does not serve"
        );
    }

    #[test]
    fn si_el_origen_local_no_contesta_no_se_toca_el_cloudflared() {
        // MEASURED (2026-12-07): relaunching the cloudflared when the origin
        // is dead does not fix anything and only changes the public hostname.
        assert_eq!(
            veredicto_tunel(502, EstadoOrigen::Muerto, None),
            VeredictoTunel::OrigenNoContesta
        );
        // An unknown origin is also "do not touch" (the golden rule).
        assert_eq!(
            veredicto_tunel(502, EstadoOrigen::Inconcluyente, None),
            VeredictoTunel::OrigenNoContesta
        );
    }

    #[test]
    fn el_tunel_con_conexiones_al_edge_no_se_toca() {
        // A false positive of the *hairpin*: the tunnel has just started and
        // has not spread yet.
        assert_eq!(
            veredicto_tunel(502, EstadoOrigen::Vivo, Some(4)),
            VeredictoTunel::ConEdge
        );
    }

    #[test]
    fn el_tunel_que_responde_no_se_toca() {
        assert_eq!(
            veredicto_tunel(200, EstadoOrigen::Vivo, None),
            VeredictoTunel::Vivo
        );
        assert_eq!(
            veredicto_tunel(401, EstadoOrigen::Vivo, None),
            VeredictoTunel::Vivo
        );
        assert_eq!(
            veredicto_tunel(403, EstadoOrigen::Vivo, None),
            VeredictoTunel::Vivo
        );
    }

    #[test]
    fn el_proceso_registrado_vivo_no_impide_reparar_el_tunel() {
        // GUARD of the MEASURED bug of 2026-12-07: the supervisor MUST NOT
        // return early when the registered cloudflared is alive, or the dead
        // tunnel is never repaired.
        let src = include_str!("supervisor.rs");
        let i = src
            .find("if hay_vivo && registrados_vivo(registrado)")
            .expect("the branch of the live registered cloudflared");
        let ventana = &src[i..(i + 400).min(src.len())];
        assert!(
            !ventana.contains("return Ok"),
            "the liveness of the process must not skip the check of the tunnel"
        );
        // And the verdict is really consulted.
        assert!(src.contains("veredicto_tunel(codigo, origen, conexiones)"));
    }

    #[test]
    fn las_copias_obsoletas_del_supervisor_se_borran() {
        // MEASURED (2026-11-28): Magisk runs EVERY executable of service.d:
        // a `.bak` of the supervisor was a SECOND supervisor and the two
        // fought over the daemon every ~5 min.
        let raiz = temporal("bak");
        let dir = raiz.join("megadaemon");
        let service_d = raiz.join("service.d");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::create_dir_all(&service_d);
        let obsoleto = service_d.join("99-megadaemon.sh.bak-50k");
        let canonico = service_d.join("99-megadaemon.sh");
        std::fs::write(&obsoleto, b"#!/system/bin/sh\n").unwrap();
        std::fs::write(&canonico, b"#!/system/bin/sh\n").unwrap();
        let cfg = Config::en_prefijo(&dir);
        remove_obsolete_supervisors(&cfg);
        assert!(
            !obsoleto.exists(),
            "the obsolete copy must be deleted: Magisk would run it at the next boot"
        );
        assert!(
            canonico.exists(),
            "the canonical supervisor must NOT be touched"
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_auto_update_solo_corre_cuando_el_daemon_no_vive() {
        // The cadence (`update_every`) and the field (`ultimo_update`) were
        // declared and NEVER read: the job of the shell (`try_update`) was
        // missing in the native supervisor.
        let mut estado = Estado::default();
        let mut cfg = Config::en_prefijo(Path::new("/tmp/md-n3-auto-update"));
        cfg.update_every = 21_600;
        // The daemon alive => IT updates itself (two updaters would install
        // the same release twice).
        auto_update_if_due(&cfg, &mut estado, true);
        assert_eq!(
            estado.ultimo_update, 0,
            "with the daemon alive the supervisor does not update"
        );
        // 0 = never: the spawn is never reached.
        cfg.update_every = 0;
        auto_update_if_due(&cfg, &mut estado, false);
        assert_eq!(estado.ultimo_update, 0, "the knob 0 means NEVER");
    }

    #[test]
    fn los_trabajos_del_shell_estan_cableados() {
        let src = include_str!("supervisor.rs");
        assert!(
            src.contains("auto_update_if_due(&cfg, &mut estado, false)"),
            "the auto-update must be wired in the loop of the supervisor"
        );
        assert!(
            src.contains("ensure_persistent_shell(&cfg)"),
            "the persistent root shell must be wired in the loop of the supervisor"
        );
        assert!(
            src.contains("stop_obsolete_mcp_tunnel(&cfg)"),
            "the obsolete mcp-legacy tunnel must be stopped"
        );
        assert!(
            src.contains("remove_obsolete_supervisors(&cfg)"),
            "the obsolete supervisors must be removed at boot"
        );
        // And never a pattern kill.
        let bloque = src
            .split("pub fn stop_obsolete_mcp_tunnel")
            .nth(1)
            .unwrap_or("");
        let bloque = bloque.split("pub fn ").next().unwrap_or("");
        // MEASURED (2026-12-13): the audit is about the CODE.  The block taken
        // this way includes the doc comment of the NEXT function, which says
        // in prose that a `pkill -f` is never used, so the assertion flagged a
        // comment as a pattern kill.  The comments are filtered out and the
        // assertion stays exactly as strong.
        let codigo: String = bloque
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !codigo.contains("pkill"),
            "the code of the block uses a pattern kill: {bloque}"
        );
    }

    #[test]
    fn el_cloudflared_registrado_se_mata_por_pid_con_la_identidad_verificada() {
        // The kill is by PID and the identity is verified: NEVER a `pkill -f`.
        let src = include_str!("supervisor.rs");
        let cuerpo = src
            .split("fn matar_cloudflared_registrado")
            .nth(1)
            .unwrap_or("");
        let cuerpo = cuerpo.split("pub fn ").next().unwrap_or("");
        assert!(cuerpo.contains("procs::info_proceso(pid)"));
        assert!(cuerpo.contains("procs::senal(pid, procs::SIGTERM)"));
        // The audit is about the CODE: a doc comment that mentions the command
        // is not a pattern kill (MEASURED 2026-12-13).
        let codigo: String = cuerpo
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !codigo.contains("pkill"),
            "the code kills by pattern: {cuerpo}"
        );
    }

    #[test]
    fn la_url_del_tunel_ignora_la_de_la_api() {
        // MEASURED (2026-11-23): el `grep` cogía `https://api.trycloudflare.com`
        // ⇒ the `tunnel.url` file saved a URL that was NOT the tunnel.
        let texto = "INF Starting metrics server on 127.0.0.1:20241\n\
                     INF |  https://api.trycloudflare.com/dns-query\n\
                     INF |  https://abc-def-123.trycloudflare.com\n\
                     INF |  https://developers.trycloudflare.com/x\n";
        let urls = extraer_urls_trycloudflare(texto);
        assert_eq!(urls, vec!["https://abc-def-123.trycloudflare.com"]);
    }

    #[test]
    fn la_url_del_tunel_toma_la_ultima() {
        let texto = "https://uno.trycloudflare.com\nhttps://dos.trycloudflare.com\n";
        let urls = extraer_urls_trycloudflare(texto);
        assert_eq!(urls.last().unwrap(), "https://dos.trycloudflare.com");
    }

    #[test]
    fn la_clase_de_energia_escala_inmediato_y_relaja_con_margen() {
        let u = Umbrales::default();
        // Scaling is IMMEDIATE (no margin).
        assert_eq!(
            energy_classify(&u, Some(50), Some(60), Some(1_000_000), false, None),
            ClaseEnergia::Thermal
        );
        assert_eq!(
            energy_classify(&u, Some(10), Some(20), Some(1_000_000), false, None),
            ClaseEnergia::Seal
        );
        // Relaxing requires margin if we came from restrictive (MEASURED 2026-11-27:
        // el brillo parpadeaba 247 -> 60 -> 247).
        assert_eq!(
            energy_classify(
                &u,
                Some(50),
                Some(44),
                Some(1_000_000),
                false,
                Some(ClaseEnergia::Thermal)
            ),
            ClaseEnergia::Thermal,
            "44 °C con la clase térmica anterior NO vuelve a normal (histeresis)"
        );
        assert_eq!(
            energy_classify(&u, Some(50), Some(44), Some(1_000_000), false, None),
            ClaseEnergia::Normal,
            "44 °C viniendo de normal SÍ es normal"
        );
    }

    #[test]
    fn la_clase_de_energia_respeta_la_bateria_y_la_ram() {
        let u = Umbrales::default();
        assert_eq!(
            energy_classify(&u, Some(80), Some(20), Some(100_000), false, None),
            ClaseEnergia::Conserve,
            "RAM por debajo del suelo => conserve"
        );
        assert_eq!(
            energy_classify(&u, Some(30), Some(20), Some(1_000_000), false, None),
            ClaseEnergia::Conserve,
            "batería al 30 % sin cargar => conserve"
        );
        assert_eq!(
            energy_classify(&u, Some(30), Some(20), Some(1_000_000), true, None),
            ClaseEnergia::Normal,
            "batería al 30 % CARGANDO => normal"
        );
    }

    #[test]
    fn el_estado_del_daemon_no_se_inventa() {
        let dir = temporal("daemon");
        let cfg = Config::en_prefijo(&dir);
        // No registration and no daemon ⇒ dead (sweep is conclusive).
        assert_eq!(estado_daemon(&cfg), procs::EstadoPid::Muerto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The body of a first-level function: from its signature to its
    /// closing brace in column 0.
    ///
    /// MEASURED (2026-12-01): the previous guard took **everything that came
    /// after** the signature (until the end of the file), so I saw
    /// los `Command` de las funciones de ARRANQUE (`arrancar_cloudflared`,
    /// `desensillar_publica`), que sí deben arrancar procesos.
    fn cuerpo_de<'a>(codigo: &'a str, firma: &str) -> &'a str {
        let resto = codigo.split(firma).nth(1).unwrap_or("");
        match resto.find("\n}") {
            Some(i) => &resto[..i],
            None => resto,
        }
    }

    #[test]
    fn el_barrido_de_los_modulos_no_lanza_procesos() {
        // GUARD: the polling loop can NEVER be forked (the bug
        // 2026-11-30).  Sólo se permite `Command` en los `arrancar_*`.
        let src = include_str!("supervisor.rs");
        let codigo = src.split("#[cfg(test)]").next().unwrap_or(src);
        for (firma, que) in [
            ("pub fn asegurar_tunel", "el bucle del túnel"),
            ("pub fn estado_daemon", "el sondeo del daemon"),
        ] {
            let cuerpo = cuerpo_de(codigo, firma);
            assert!(
                !cuerpo.contains("process::Command"),
                "{que} no debe lanzar procesos"
            );
            // Not even through the back door: the helper who issues commands
            // Android (`settings`, `dumpsys`, ...).
            assert!(
                !cuerpo.contains("comando_android"),
                "{que} no debe lanzar comandos de Android"
            );
        }
    }

    /// The grace of the startup: a /health that fails as soon as you start the
    /// daemon is NOT a bug (if it were, the supervisor would kill a daemon
    /// healthy with the load measured on the mobile).
    #[test]
    fn la_gracia_cubre_el_arranque() {
        let ahora = std::time::Instant::now();
        // Without startup there is no grace (the daemon has been alive for a long time).
        assert!(!en_gracia_arranque(None, ahora, 60));
        // Just started: there is fun.
        assert!(en_gracia_arranque(Some(ahora), ahora, 60));
        // Ripped off is more than funny: there is no fun.
        let viejo = ahora - Duration::from_secs(61);
        assert!(!en_gracia_arranque(Some(viejo), ahora, 60));
    }

    /// The failure threshold has to be GREATER than 3 (the old value): with
    /// load1=22 a slow /health may fail several rounds in a row.
    #[test]
    fn el_umbral_es_mayor_que_tres() {
        assert!(fallos_sin_respuesta() >= 12);
    }

    /// The restart backoff grows and does not drop for one minute.
    #[test]
    fn el_backoff_crece() {
        let primero = backoff(1);
        let segundo = backoff(2);
        assert!(segundo >= primero, "el backoff tiene que crecer");
        assert!(primero >= 10);
    }
}

    /// La gracia del arranque: un /health que falla nada mas arrancar el
    /// daemon NO es un fallo (si lo fuera, el supervisor mataba a un daemon
    /// sano con la carga medida en el movil).
    #[test]
    fn la_gracia_cubre_el_arranque() {
        let ahora = std::time::Instant::now();
        // Sin arranque no hay gracia (el daemon lleva tiempo vivo).
        assert!(!en_gracia_arranque(None, ahora, 60));
        // Recien arrancado: hay gracia.
        assert!(en_gracia_arranque(Some(ahora), ahora, 60));
        // Arrancado hace mas de la gracia: no hay gracia.
        let viejo = ahora - Duration::from_secs(61);
        assert!(!en_gracia_arranque(Some(viejo), ahora, 60));
    }

    /// El umbral de fallos tiene que ser MAYOR que 3 (el valor viejo): con
    /// load1=22 un /health lento puede fallar varias vueltas seguidas.
    #[test]
    fn el_umbral_es_mayor_que_tres() {
        assert!(fallos_sin_respuesta() >= 12);
    }

    /// El backoff del reinicio crece y no baja de un minuto.
    #[test]
    fn el_backoff_crece() {
        let primero = backoff(1);
        let segundo = backoff(2);
        assert!(segundo >= primero, "el backoff tiene que crecer");
        assert!(primero >= 10);
    }
