//! `supervisor` — el **bucle del supervisor** y la **gestión del túnel
//! fusionada** (el replacement de `99-megadaemon.sh` + `98-cloudflared.sh`
//! + `tunnel-watchdog.sh`).
//!
//! POR QUÉ SE FUSAN EL SUPERVISOR Y EL WATCHDOG
//! ---------------------------------------------
//! MEASURED (2026-11-28, móvil Samsung+Magisk): el supervisor, el `98` y el
//! watchdog del túnel se **relanzaban el túnel ENTRE ELLOS** (cada
//! relanzamiento regenera el hostname público de Cloudflare y deja ciega a
//! toda la flota) y el guardián multiplicaba el stack entero (4
//! supervisores, 5 `cloudflared`, 4 watchdogs, 6 daemons, `load1=58`).
//!
//! Aquí hay **un solo actor** del túnel, con **un solo cerrojo**
//! ([`Config::lock_cloudflared`]), y el "túnel" y el "watchdog" son el
//! mismo bucle.  El `98-cloudflared.sh` y el `tunnel-watchdog.sh` se
//! **eliminan** del stack (sus guiones Magisk son el *front-end*; la lógica
//! vive aquí).
//!
//! EL BARRIDO: CERO FORKS
//! -----------------------
//! MEASURED (2026-11-30, móvil): el barrido del shell leía el `cmdline` de los
//! 849 procesos con **un `tr` POR CADA UNO** ⇒ ~850 forks por barrido × 4
//! scripts × cada 60 s ⇒ `load1=26`, dos `tr` colgados al 97 % de CPU y
//! **el daemon muerto**.  Aquí el barrido es [`crate::procs::procesos`]:
//! **una** lectura de `/proc` y **cero** procesos hijos.
//!
//! CONTRATO DE SALIDA (lo que el root enchufa en el CLI)
//! -----------------------------------------------------
//! * [`correr`] — el bucle completo del supervisor (`megadaemon-movil
//!   supervise`).  **No returns**: termina el proceso.
//! * [`correr_tunel`] — sólo el bucle del túnel (`megadaemon-movil tunnel`),
//!   para cuando el túnel se quiere separar del supervisor.
//! * [`estado_daemon`] — el estado del daemon (3 estados).
//! * [`arrancar_daemon`] — arranca el daemon y devuelve su PID.
//! * [`asegurar_tunel`] — una vuelta del gestor del túnel.
//! * [`write_url`] / [`write_state`] — los ficheros que lee el usuario.

use super::{roles, Config, Sonda, SondaReal};
use crate::procs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Estado de un actor con fichero de PID.
///
/// Es el **mismo** tipo que el de [`crate::procs`] ⇒ el runtime nativo y el
/// legacy se respetan mutuamente durante la transición.
pub type EstadoActor = procs::EstadoPid;

/// Estado de un actor con fichero de PID (alias legible).
pub const VIVO: EstadoActor = procs::EstadoPid::Vivo;
/// El actor está muerto (demostrado).
pub const MUERTO: EstadoActor = procs::EstadoPid::Muerto;
/// No se puede saber ⇒ **no se toca nada** (regla de oro).
pub const INCONCLUYENTE: EstadoActor = procs::EstadoPid::Inconcluyente;
/// No hay fichero de PID.
pub const SIN_REGISTRO: EstadoActor = procs::EstadoPid::SinRegistro;

// ---------------------------------------------------------------------------
// EL DAEMON
// ---------------------------------------------------------------------------

/// El resultado de arrancar el daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arranque {
    /// El daemon arrancó (y sigue vivo a los 3 s).  Lleva su PID.
    Vivo(i32),
    /// Fallo rápido: se reintenta con backoff.  Lleva el motivo.
    Reintentar(String),
    /// Fallo de código: se espera 5 min y se reintenta (el supervisor **no**
    /// se rinde nunca).  Lleva el motivo.
    Parar(String),
}

/// El estado del daemon (tres estados, como el del shell).
///
/// MEASURED (2026-11-28): la "¿está vivo?" se contestaba leyendo el
/// `cmdline`; con SELinux no se puede leer ⇒ falso negativo ⇒ el guardián
/// relanzaba el supervisor DETRÁS del vivo (4 supervisores, `load1=58`).
/// Ahora: **fichero de PID + cerrojo** (sin `/proc`) y, sólo como segunda
/// opinión, un **barrido nativo** (cero forks).
pub fn estado_daemon(cfg: &Config) -> EstadoActor {
    match procs::pid_estado(&cfg.pid_daemon) {
        procs::EstadoPid::Vivo => return procs::EstadoPid::Vivo,
        procs::EstadoPid::Muerto => {
            // Nuestro daemon ya no existe: puede haber otro (el que arrancó
            // el instalador) ⇒ se busca y se **adopta**.
        }
        _ => {
            // Sin registro o ilegible: decide el barrido, y SÓLO si es
            // CONCLUYENTE ("no se pudo leer" NO es "no existe").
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
/// nohup`) para que no muriese al cerrar Termux ni la sesión de shell que
/// lo lanzó.  Aquí se hace lo mismo con `setsid()` en el hijo (un `fork`
/// **por arranque**, no por sondeo).
///
/// MEASURED (2026-11-21): la API key y el resto de secretos se leen de un
/// fichero `600`, **NUNCA** de la línea de comandos (quedaría en
/// `/proc/*/cmdline`).  Por eso el entorno del hijo lleva el fichero de
/// entorno y la línea de comandos **no** lleva ningún secreto.
pub fn arrancar_daemon(cfg: &Config) -> Arranque {
    // --- el binario -------------------------------------------------------
    if !cfg.bin.exists() {
        // MEASURED (2026-11-23): `/data/local/tmp` es VOLATIL; si el binario
        // está allí, se migra al prefijo persistente.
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
        // MEASURED (2026-11-20): durante una instalación el binario puede
        // estar AUSENTE (la ventana del `mv`); eso NO es un fallo de
        // arranque ⇒ se espera al despliegue.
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

    // --- el arranque ------------------------------------------------------
    let mut cmd = std::process::Command::new(&cfg.bin);
    cmd.arg("cockpit").arg(cfg.port.to_string());
    cmd.env_clear();
    for (k, v) in cfg.entorno_del_hijo(true) {
        cmd.env(k, v);
    }
    cmd.env("PATH", "/system/bin:/system/xbin");
    cmd.stdin(std::process::Stdio::null());
    if let Some(log) = abrir_log(&cfg.log) {
        cmd.stdout(std::process::Stdio::from(log));
        cmd.stderr(std::process::Stdio::from(abrir_log(&cfg.log).unwrap()));
    }
    // `setsid`: el daemon va a su propia sesion (no recibe el SIGHUP del
    // terminal).
    //
    // MEASURED (2026-12-06, el movil): el comentario de aqui decia que el
    // daemon "NO es hijo del supervisor" => FALSO.  `setsid` no cambia la
    // relacion padre-hijo (solo la sesion y el grupo de procesos): el daemon
    // SIGUE siendo hijo del supervisor, asi que si nadie lo espera, cada
    // daemon muerto deja un ZOMBIE (207 medidos).
    desensillar_publica(&mut cmd);
    let mut hijo = match cmd.spawn() {
        Ok(p) => p,
        Err(e) => return Arranque::Reintentar(format!("arrancar el daemon: {e}")),
    };
    let pid = hijo.id() as i32;
    // Un hilo espera al hijo: asi se recoge (reap) y no deja zombis.
    // Es el mismo patron que ya usa el motor local (mas abajo en este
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

    // MEASURED (2026-11-25): con el sha16 del binario se sabe de un vistazo
    // qué CÓDIGO está en servicio.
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

    // MEASURED (2026-11-23): `lmkd` mataba al daemon (el que más RAM usa) y
    // con él caía el túnel (502 = origen caído) ⇒ toda la flota caía.
    // `oom_score_adj` negativo lo deja como la ÚLTIMA víctima.
    let _ = std::fs::write(format!("/proc/{pid}/oom_score_adj"), "-800");

    // ¿Sigue vivo a los 3 s?  Si muere inmediatamente no es un fallo de
    // red: es un fallo de arranque (binario roto, plantilla que revienta).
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

/// El **auto-rollback**: si el binario nuevo muere al arrancar, se restaura
/// el anterior (conocido-bueno) y se marca el malo para que el
/// auto-actualizador lo salte.
///
/// MEASURED (2026-11-25): al restaurar el binario anterior, el
/// auto-actualizador volvería a instalar el **mismo** asset (el que acaba
/// de morir) ⇒ bucle infinito de installs y reinicios.  Por eso se apunta
/// el SHA-256 del binario que falló.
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
    // Se guarda el binario malo (sólo el último: los `.bad-*` se acumulaban
    // sin límite: MEASURED 2026-11-21, 12 ficheros y 104 MB en el móvil).
    let marca = format!("{}.bad-{}", cfg.bin.display(), super::ahora());
    let _ = std::fs::copy(&cfg.bin, &marca);
    podar_bad(&cfg.bin, 2);
    // El SHA del binario malo (para que el auto-actualizador lo salte).
    if let Some(sha) = sha256_hex(&cfg.bin) {
        let destino = cfg.state_dir().join("binario_malo.sha256");
        let _ = std::fs::create_dir_all(cfg.state_dir());
        let _ = crate::util_fs::write_atomic(&destino, sha.as_bytes(), 0o644);
        super::log_linea(
            cfg,
            &format!("binario marcado como malo (sha16 {})", &sha[..16]),
        );
    }
    // Se restaura el anterior.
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
// LOS FICHEROS QUE LEE EL USUARIO
// ---------------------------------------------------------------------------

/// Escribe la **URL** del cockpit (lo que el usuario abre en el navegador).
///
/// MEASURED (2026-11-19, P0): el puerto 9090 está protegido por el gate de
/// API key y el NAVEGADOR NO PUEDE mandar la cabecera `X-API-Key` ⇒ en
/// Chrome sale un 401 con un JSON de error, no la interfaz.  Las URLs que
/// de verdad funcionan son las de alias (80/3000/3030/8090/8080) ⇒ aquí se
/// listan **sólo las que están escuchando** (si no, el navegador da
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

/// Escribe la **última línea conocida** del estado del daemon.
pub fn write_state(cfg: &Config, mensaje: &str) {
    let linea = format!("{} {}\n", super::ahora_iso(), mensaje);
    if let Some(p) = cfg.state_file.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let _ = crate::util_fs::write_atomic(&cfg.state_file, linea.as_bytes(), 0o644);
}

// ---------------------------------------------------------------------------
// EL LOG (rotación) Y LA PODA DE CACHES
// ---------------------------------------------------------------------------

/// Tope de bytes del log principal (10 MB).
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

/// The base of the backoff of the supervisor (seconds).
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

/// The wait of the health probe of the daemon (seconds).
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
/// 8.834 tasks in /proc (22 runnable) the cockpit takes more than the
/// timeout of the probe to answer, so three failures in a row were enough to
/// SIGKILL a **healthy** daemon; the next turn saw it dead and relaunched
/// it, and so on every 5 s (the loop of the supervisor).  That is the loop
/// the boss saw on the phone.  Now the threshold is 12 (60 s of sustained
/// unresponsiveness, with the grace below, before a restart).
///
/// THE PRICE (measured).  It applies ONLY to the daemon that is ALIVE but
/// does not answer /health: a daemon that is really DEAD is relaunched at
/// once, in the same turn of the loop (the branch EstadoPid::Muerto), and
/// that path does NOT use this counter.
///   * the probe fails at once (the port is not listening): 60 s of grace +
///     12 x 5 s = **2 minutes** before the restart;
///   * the probe hangs the read timeout of the probe (25 s): 60 s + 12 x 30 s
///     = **7 minutes**;
///   * between two restarts the backoff waits 10 s, 20 s, 40 s ... up to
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
/// counted.  60 s covers the start with a wide margin.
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

/// How many supervisor rounds between two searches of the secrets.
pub fn cada_cuantos_secretos() -> u64 {
    crate::effective_config::u64_de("red.supervisor_secreto_cada_vueltas", CADA_CUANTOS_SECRETOS)
}

/// The characters of the SHA-256 that identify a binary.
pub fn sha16_chars() -> usize {
    crate::effective_config::u64_de("red.supervisor_sha16_chars", 16) as usize
}

/// Rota el log si supera el tope (10 MB × 5 ficheros).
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

/// Poda las cachés **regenerables** por antigüedad (una vez al día).
///
/// MEASURED (2026-11-21): `/data/local/tmp/megadaemon` ocupaba 257 MB, de los
/// que 90 MB eran cachés REGENERABLES (`dex/` 29 MB, `sync_snap/` 60 MB).
/// Se podan por **antigüedad** (no se toca lo reciente) y **una sola vez al
/// día**: en reposo no cuesta NADA.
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

/// La clase de energía del móvil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaseEnergia {
    /// Todo bien.
    Normal,
    /// Se recorta (batería baja o RAM justa).
    Conserve,
    /// Calor: se baja la lista de CPUs.
    Thermal,
    /// Crítico: se sella.
    Seal,
}

impl ClaseEnergia {
    /// El nombre estable.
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

/// Los umbrales de la política de energía.
///
/// MEASURED (2026-11-20, SM-G998B): carga 80 % | aviso térmico 45 °C |
/// crítico 55 °C | techo duro 80 °C | batería < 20 % ⇒ SELLAR | RAM 512 MB
/// | disco 1 GB.
///
/// MEASURED (2026-11-27): **HISTÉRESIS**.  El brillo iba 247 → 60 → 247 cada
/// ~75 s porque la clase de energía parpadeaba entre "normal" y una
/// restrictiva.  Con histéresis, RELAJAR exige un margen (3 °C, 64 MB de
/// RAM y 5 % de batería); **escalar** sigue siendo inmediato.
#[derive(Debug, Clone, Copy)]
pub struct Umbrales {
    /// Batería por debajo de la cual se sella (%).
    pub seal_below_pct: i64,
    /// Temperatura de aviso (°C).
    pub thermal_warn_c: i64,
    /// Temperatura crítica (°C).
    pub thermal_crit_c: i64,
    /// Techo duro (°C).
    pub thermal_hard_c: i64,
    /// Suelo de RAM (kB).
    pub ram_floor_kb: i64,
    /// Margen de RAM para relajar (kB).
    pub hyst_ram_kb: i64,
    /// Margen térmico para relajar (°C).
    pub hyst_c: i64,
    /// Margen de batería para relajar (%).
    pub hyst_pct: i64,
    /// Suelo de disco (kB).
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
/// procesos ⇒ se puede probar).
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
    // --- umbrales de ENTRADA (sin margen): escalar es inmediato ----------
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
    // --- umbrales de RELAJACIÓN (con margen si veníamos de restrictiva) --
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
    /// Temperatura de la batería (°C).
    pub temp_bat: Option<i64>,
    /// Temperatura máxima del sistema (°C).
    pub temp_sistema: Option<i64>,
    /// RAM disponible (kB).
    pub ram_kb: Option<i64>,
    /// Disco libre (kB).
    pub disco_kb: Option<i64>,
    /// RSS del daemon (kB).
    pub rss_daemon_kb: Option<i64>,
    /// Brillo actual (0..255), leído por el módulo de brillo.
    pub brillo: Option<u8>,
}

/// Lee las medidas de energía (todo de `sysfs`/`procfs`: **cero forks**).
///
/// MEASURED (2026-11-30): el shell leía todo con `cat | tr | awk | df` ⇒
/// **6-8 forks por vuelta** del supervisor.  Aquí son lecturas directas.
pub fn medidas_energia(cfg: &Config) -> Medidas {
    let mut m = Medidas::default();
    m.pct = leer_numero(Path::new("/sys/class/power_supply/battery/capacity"));
    m.estado = leer_texto(Path::new("/sys/class/power_supply/battery/status"));
    let temp = leer_numero(Path::new("/sys/class/power_supply/battery/temp"));
    m.temp_bat = temp.map(|v| if v > 1000 { v / 1000 } else { v });
    m.temp_sistema = temp_maxima();
    m.ram_kb = leer_meminfo_disponible();
    m.disco_kb = disco_libre_kb();
    m.rss_daemon_kb = rss_del_daemon(cfg);
    // MEASURED (2026-11-27): la política de energía **no** toca el brillo
    // (lo gobierna `brightness.rs`, 100 % manual).  Sólo se lee para
    // informarlo.
    m.brillo = crate::brightness::leer_ajustes_xml().and_then(|l| l.brillo_255());
    m
}

/// Aplica la política de energía y la **registra con números**.
///
/// Las acciones sólo se ejecutan cuando la clase **cambia** (no se
/// martillea el sistema).  MEASURED (2026-11-27): el brillo NO se escribe
/// aquí (era el origen del "serrucho" 247 → 60 → 247).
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
                // sólo en el TRANSICIÓN (no en cada vuelta).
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
    // El techo de brillo (sólo informativo: el módulo de brillo es el que
    // manda).
    if cls.es_restrictiva() {
        let cap: u8 = if cls == ClaseEnergia::Seal { 40 } else { 60 };
        let _ = std::fs::write(cfg.prefix.join("brightness_cap"), format!("{cap}\n"));
    }
    // Disco por debajo del suelo ⇒ poda del estado.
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
            m.temp_bat.map(|v| v.to_string()).unwrap_or("?".into()),
            m.ram_kb.map(|v| v.to_string()).unwrap_or("?".into()),
            m.disco_kb.map(|v| v.to_string()).unwrap_or("?".into()),
            m.rss_daemon_kb.map(|v| v.to_string()).unwrap_or("?".into()),
            m.brillo.map(|v| v.to_string()).unwrap_or("?".into()),
        ),
    );
    cls
}

/// La clase de energía guardada (para la histéresis).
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

/// Poda el estado del daemon para que no crezca sin límite.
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
// EL TÚNEL (FUSIONADO con el watchdog)
// ---------------------------------------------------------------------------

/// El estado del túnel entre dos vueltas.
#[derive(Debug, Clone, Default)]
pub struct EstadoTunel {
    /// La URL vigente.
    pub url: Option<String>,
    /// El PID del `cloudflared` registrado.
    pub pid: Option<i32>,
    /// Fallos seguidos (⇒ 2 ⇒ reinicio).
    pub strikes: u32,
    /// Cuántas veces se ha reiniciado el túnel.
    pub reinicios: u32,
}

/// Las URLs de *quick tunnel* que hay en un texto.
///
/// MEASURED (2026-11-23, móvil): el `grep` del shell cogía
/// `https://api.trycloudflare.com` (la URL de la **API** que el propio
/// `cloudflared` escribe en su log) ⇒ el fichero `tunnel.url` guardaba una
/// URL que **no** era el túnel ⇒ el móvil se quedaba "sin URL pública".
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

/// La URL vigente del túnel (del fichero; si no, del log).
pub fn leer_url_tunel(cfg: &Config) -> Option<String> {
    if let Ok(t) = std::fs::read_to_string(&cfg.tunnel_url_file) {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return Some(t);
        }
    }
    url_del_tunel(&cfg.tunnel_log)
}

/// ¿El túnel está **MUERTO**?
///
/// MEASURED (2026-11-25): un `502/503/504` significa que el túnel está bien
/// pero el **ORIGEN** (el daemon) no responde ⇒ NO se toca el túnel (el
/// supervisor ya relanza el daemon); reiniciarlo cambiaría la URL pública y
/// dejaría a toda la flota con un 530.
///
/// MEASURED (2026-11-25): el túnel estaba MUERTO y nadie lo relanzaba: el
/// proceso de `cloudflared` seguía vivo pero su host ya no resolvía
/// (NXDOMAIN) ⇒ `curl` devolvía `000` ⇒ la función decía "está vivo".
/// `000` ⇒ **no hay ni edge ni origen** ⇒ el túnel está muerto.
pub fn tunel_muerto(code: u16) -> bool {
    matches!(code, 0 | 521 | 522 | 530)
}

/// Las conexiones con el edge, según las **métricas** del `cloudflared`.
///
/// Es la SEÑAL FIABLE: el proceso puede seguir vivo sin ninguna conexión
/// (eso es exactamente lo que pasaba y devolvía 530 a toda la flota).
///
/// MEASURED: el shell lo hacía con `grep` + `curl` + `awk` ⇒ **3 forks** por
/// comprobación.  Aquí: un `grep` replaced por un `parse` y una petición
/// HTTP en crudo (0 forks).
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

/// El `cloudflared` del prefijo (migrándolo si hace falta).
///
/// MEASURED (2026-11-21): el `cloudflared` vivía en el directorio PRIVADO de
/// Termux (una app: si el usuario la cierra, la matan) ⇒ el móvil se
/// quedaba sin canal público en cuanto se tocaba Termux.  Ahora se copia al
/// prefijo (root lo puede leer) y a partir de ahí no depende de ninguna app.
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
        // Se copia al prefijo (si se puede) y se usa la copia.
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

/// Una vuelta de la gestión del túnel (supervisor + watchdog **fusionados**).
///
/// El algoritmo (fiel al shell, pero con un solo actor):
///
/// 1. ¿Hay un `cloudflared` **vivo**?  (fichero de PID ⇒ sin `/proc`; y, si
///    no, un barrido nativo).  Si lo hay **no se relanza**: relanzar
///    regenera el hostname público y deja ciega a la flota.
/// 2. Si no hay ninguno: se toma el **cerrojo del túnel** (compartido con el
///    `98` y el watchdogduring la transición).  Si otro actor lo tiene ⇒
///    **no se hace nada**; si no se puede saber ⇒ **no se hace nada**
///    (regla de oro).
/// 3. La URL: se lee del log; si es **nueva**, se **sondea** y sólo se
///    publica si responde (200/401/403).  Si no, se conserva la anterior.
/// 4. Si el proceso vive pero el túnel está **caído**, hacen falta **DOS**
///    fallos seguidos (`strikes`) para reiniciar ⇒ un micro-corte de red no
///    cambia la URL pública.  Y si el `cloudflared` tiene **conexiones con
///    el edge**, no se toca nada (falso positivo del propio *hairpin*).
pub fn asegurar_tunel(
    cfg: &Config,
    estado: &mut EstadoTunel,
    sonda: &dyn Sonda,
) -> Result<(), String> {
    // MEASURED (2026-12-04): the knob `tunel.activado` was documented and
    // NOBODY read it: the quick tunnel was always started (and always
    // relaunched).  Now the configuration decides: with the knob off the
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

    // --- 1) ¿hay uno vivo? ----------------------------------------------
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
    if hay_vivo {
        if registrados_vivo(registrado) {
            // No se relanza: el hostname se conserva.
            estado.pid = procs::pid_lee(&cfg.pid_cloudflared).map(|(p, _)| p);
            estado.url = leer_url_tunel(cfg);
            return Ok(());
        }
    }

    // --- 2) arrancar uno (bajo el cerrojo) ------------------------------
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
        // Dentro del cerrojo: se vuelve a comprobar (otro puede haber
        // relanzado mientras lo tomábamos).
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
            // MEASURED (2026-11-23): se publicaba la URL sin comprobar que el
            // túnel responde ⇒ un host equivocado se guardaba como "URL
            // vigente" y la flota se quedaba fuera.
            let codigo = sonda.codigo(&format!("{nueva}/health"));
            match codigo {
                200 | 401 | 403 => {
                    let _ = std::fs::create_dir_all(&cfg.prefix);
                    let _ = crate::util_fs::write_atomic(
                        &cfg.tunnel_url_file,
                        format!("{nueva}\n").as_bytes(),
                        0o644,
                    );
                    // MEASURED (2026-11-27): el daemon lee su estado de AQUÍ
                    // (`cockpit_server::state_dir()`) ⇒ la URL del túnel
                    // tiene que estar ALSO en el directorio de estado.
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

    // --- 4) proceso vivo pero túnel CAÍDO -------------------------------
    if !hay_vivo {
        return Ok(());
    }
    let Some(url) = estado.url.clone() else {
        return Ok(());
    };
    let mut codigo = sonda.codigo(&format!("{url}/health"));
    // Si el `cloudflared` tiene conexiones con el edge, el túnel está VIVO:
    // un 530 aquí puede ser un falso positivo del propio *hairpin* (el
    // túnel acaba de arrancar y aún no se propagó) ⇒ no se toca nada.
    if let Some(conexiones) = conexiones_con_el_edge(&cfg.tunnel_log) {
        if conexiones > 0 {
            estado.strikes = 0;
            return Ok(());
        }
        codigo = 0; // 0 conexiones con el edge ⇒ el túnel está CAÍDO
    }
    if tunel_muerto(codigo) {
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
    } else {
        if estado.strikes > 0 {
            super::log_linea(cfg, &format!("tunel recuperado (HTTP {codigo})"));
        }
        estado.strikes = 0;
    }
    Ok(())
}

/// ¿El `cloudflared` registrado sigue vivo?
fn registrados_vivo(estado: procs::EstadoPid) -> bool {
    estado == procs::EstadoPid::Vivo
}

/// Reinicia el túnel (mata el viejo y arranca uno nuevo).
fn reiniciar_tunel(cfg: &Config, estado: &mut EstadoTunel) {
    // Se matan los cloudflared **con firma verificada** (nunca un proceso
    // ajeno).
    let muertos = procs::matar_firmados(&["cloudflared", "tunnel"]);
    if !muertos.is_empty() {
        super::log_linea(
            cfg,
            &format!("tunel: cloudflared anteriores eliminados ({:?})", muertos),
        );
    }
    std::thread::sleep(Duration::from_secs(espera_previo_s()));
    match arrancar_cloudflared(cfg) {
        Ok(pid) => {
            estado.pid = Some(pid);
            estado.reinicios += 1;
        }
        Err(e) => super::log_linea(cfg, &format!("tunel: reinicio fallido: {e}")),
    }
}

/// Arranca el `cloudflared` del quick tunnel (desacoplado del daemon).
pub fn arrancar_cloudflared(cfg: &Config) -> Result<i32, String> {
    let bin = resolver_cloudflared(cfg).ok_or_else(|| "no hay cloudflared".to_string())?;
    // MEASURED (2026-11-28): el `98` mataba TODOS los `cloudflared` y dejaba
    // **exactamente uno** ⇒ no había dos peleando por el edge.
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
    // Ni la key ni el token de sesión viajan al `cloudflared` (el shell
    // hacía `unset MEGADAEMON_API_KEY MEGADAEMON_COCKPIT_TOKEN`).
    cmd.env_remove("MEGADAEMON_API_KEY");
    cmd.env_remove("MEGADAEMON_COCKPIT_TOKEN");
    cmd.env("PATH", "/system/bin:/system/xbin");
    cmd.stdin(std::process::Stdio::null());
    if let Some(log) = abrir_log(&cfg.tunnel_log) {
        cmd.stdout(std::process::Stdio::from(log));
        cmd.stderr(std::process::Stdio::from(
            abrir_log(&cfg.tunnel_log).unwrap(),
        ));
    }
    desensillar_publica(&mut cmd);
    // MEASURED (2026-12-06, el movil): igual que el daemon, el `cloudflared`
    // se soltaba SIN esperar => cada tunnel muerto dejaba un zombie del
    // supervisor.  Un hilo lo recoge (el mismo patron del motor local).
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

/// El backoff del supervisor: 10 s, 20 s, 40 s … hasta 300 s.
///
/// MEASURED (2026-11-21): antes reintentaba en bucle infinito y se comía la
/// batería ⇒ se corta tras `MAX_FAST_FAILS`.
pub fn backoff(intentos: u32) -> u64 {
    let exp = intentos.min(backoff_max_exp());
    backoff_base_s()
        .saturating_mul(1u64 << exp)
        .min(backoff_max_s())
}

// ---------------------------------------------------------------------------
/// El estado del motor local entre dos vueltas.
///
/// MEASURED (2026-12-03): el motor local no lo supervisaba NADIE en Rust
/// (solo el shell), asi que en el movil el agente se quedaba sin motor
/// propio.  Este estado lleva la ultima decision y si ya se aviso (para no
/// repetir el aviso en cada vuelta del bucle).
#[derive(Debug, Clone, Default)]
pub struct EstadoMotor {
    /// La ultima decision tomada (super::motor_local::Decision).
    pub decision: Option<super::motor_local::Decision>,
    /// Si ya se aviso de que no hay motor (el aviso se dice UNA vez).
    pub avisado: bool,
    /// The last notice written to the log (the notices are written ONCE per
    /// episode: the loop of the supervisor turns every 5 s).
    pub last_notice: Option<String>,
    /// El instante (epoch) del ultimo arranque del motor.
    pub ultimo_arranque: i64,
    /// Cuantos arranques seguidos NO sobrevivieron (el motor murio).
    pub fallos_seguidos: u32,
    /// Si la muerte del ultimo arranque ya se conto.
    pub muerte_contada: bool,
    /// Si ya se dijo que se espera el backoff (una vez por ventana).
    pub avisado_backoff: bool,
}

/// Los segundos que se esperan antes de arrancar el motor otra vez tras
/// `fallos` fallos seguidos: 30 s, 1 min, 2 min, 5 min y 15 min (el tope).
///
/// MEASURED (2026-12-05, el movil): un motor que muere al arrancar se
/// relanzaba en CADA vuelta del bucle (5 s): 159 zombis en 15 minutos.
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
// EL MOTOR LOCAL DEL AGENTE (SEERE / llama-server)
// ---------------------------------------------------------------------------
//
// MEASURED (2026-12-03, movil): el supervisor de SHELL tenia
// "ensure_llama_server" y el de RUST no tenia NADA.  El motor local nunca
// se levantaba => el chat caia a la nube (y con la nube en pausa por cuota,
// el agente se quedaba sin voz).  Estas dos funciones son el equivalente
// en Rust: una DECIDE (sin lanzar nada, testeable) y otra ARRANCA.
//
// El bucle de sondeo NUNCA hace fork (regla del GUARD del repo): por eso
// la decision va aparte del arranque, y solo el "arrancar_*" usa Command.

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

/// Se asegura de que el motor local este vivo (o decide por que no).
///
/// Devuelve la decision: "YaVivo" no hace nada; "SinBinario"/"SinModelo"
/// NO son fallos (se avisa una vez y se sigue); "Arrancado" significa que
/// se ha lanzado el motor.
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
            // El aviso se dice UNA vez (el bucle gira cada 5 s).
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

/// Arranca el motor local (el UNICO sitio del supervisor que puede hacer
/// Command: el GUARD del repo lo exige).
pub fn arrancar_motor_local(cfg: &Config, bin: &Path, modelo: &Path) -> Result<i32, String> {
    // MEASURED (2026-12-05): with the memory pressure in "critico" the engine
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
    // needs the system libbinder_ndk.so and the ICD of Mesa PanVK.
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
    // El motor tarda en levantar el socket: se le da margen antes de
    // comprobarlo (si no, el bucle lo relanzaria en bucle).
    std::thread::sleep(Duration::from_secs(espera_arranque_s()));
    Ok(pid)
}

// ---------------------------------------------------------------------------
// LOS SECRETOS DEL AGENTE (PROVEEDORES) DESDE DRIVE
// ---------------------------------------------------------------------------

/// Cada cuantas vueltas del supervisor se buscan los secretos en Drive.
///
/// MEDIDO (2026-12-03): el jefe autorizo que los secretos vivan en Drive.
/// El supervisor los instala en el vault 0600 del dispositivo: sin ADB y
/// sin que nadie escriba una key en la pantalla del movil.
pub const CADA_CUANTOS_SECRETOS: u64 = 12;

/// El estado del aprovisionamiento de secretos (para no machacar Drive).
#[derive(Debug, Clone, Default)]
pub struct EstadoSecretos {
    /// Vuelta del ultimo intento.
    pub ultimo_intento: u64,
    /// Si ya se aviso de que no se pudieron aplicar (el aviso, UNA vez).
    pub avisado: bool,
    /// Los ids instalados en el ultimo intento con exito.
    pub instalados: Vec<String>,
}

/// Instala (si toca) los proveedores que viven en Drive.
///
/// Devuelve `true` cuando se instalo algo.  El log NUNCA lleva una key:
/// solo el id del proveedor.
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

// EL BUCLE
// ---------------------------------------------------------------------------

/// El estado mutable del supervisor (para poder probarlo sin bucles).
#[derive(Debug, Clone, Default)]
pub struct Estado {
    /// Fallos de arranque seguidos.
    pub fast_fails: u32,
    /// El estado del túnel.
    pub tunel: EstadoTunel,
    /// Instante del último auto-update.
    pub ultimo_update: i64,
    /// Fallos seguidos de `responsivo`.
    pub unresponsive_streak: u32,
    /// El estado del motor local del agente (SEERE / llama-server).
    pub motor: EstadoMotor,
    /// El estado del aprovisionamiento de secretos desde Drive.
    pub secretos: EstadoSecretos,
    /// Vuelta del bucle (para no repetir trabajo cada vuelta).
    pub turno: u64,
    /// Cuando arranco el daemon por ultima vez (la gracia del arranque).
    ///
    /// MEASURED (2026-12-06, el movil): durante el arranque el daemon NO
    /// contesta /health y eso NO es un fallo.
    pub arranque_daemon: Option<std::time::Instant>,
    /// Cuantos reinicios se han hecho por "vivo pero no responde".
    ///
    /// Es el exponente del backoff: sin esto el supervisor reiniciaba en
    /// cada vuelta.
    pub reinicios_sin_respuesta: u32,
    /// El instante mas temprano en que se permite otro reinicio por
    /// "vivo pero no responde" (el backoff).
    pub proximo_reinicio: Option<std::time::Instant>,
}

/// Toma el **puesto** del supervisor (un solo supervisor en el móvil).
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
            // No se puede saber si hay otro supervisor: sólo se arranca si el
            // barrido NO encuentra ninguno (y el barrido es concluyente).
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
            // Segundo intento (por si otro lo tomó entre medias).
            return procs::lock_toma(&cfg.lock_supervisor) == procs::Toma::Tomado;
        }
    }
}

/// Materializa la plantilla web V2 en el prefijo ANTES de arrancar el daemon.
///
/// MEASURED (2026-11-23): se servía `cockpit_template.html` (la V1) ⇒ «la
/// web UI es lo peor del proyecto».  La V2 va embebida en el binario, así que
/// si no hay ninguna en disco se sirve la embebida: la UI nunca cae en el
/// placeholder.  Esto es el `ensure_web_template` del shell, en Rust.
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
    // Sin plantilla en disco: el binario sirve la embebida (no es un fallo).
}

/// Sincroniza el token de sesión en la config MCP de Antigravity.
///
/// MEASURED (2026-12-04, el jefe: «sustituye el shell por Rust»): esto lo
/// hacía `sync_antigravity_bridge`, que lanzaba PYTHON cada minuto para
/// escribir el token en `mcp_config.json`.  Aquí es nativo: se lee el JSON,
/// se actualiza la cabecera de los servidores que apuntan al MCP del daemon
/// y se escribe de forma atómica, con el dueño y el modo de la app (lo
/// escribe root y la app tiene que poder leerlo).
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
    // Si el token y el fichero no han cambiado, no se toca nada (el móvil no
    // arrastra un proceso por minuto).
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
        // El token ya estaba bien: sólo se deja el fichero legible por la app.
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

/// Deja un fichero con el dueño y el modo de la app (lo escribe root y la
/// app tiene que poder leerlo y gestionarlo).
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

/// El bucle del supervisor.
///
/// **No returns**: termina el proceso (como el `while true` del shell).
pub fn correr(cfg: &Config) -> ! {
    let cfg = cfg.clone();
    if !tomar_puesto(&cfg) {
        std::process::exit(0);
    }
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

    // La plantilla web y el puente de Antigravity, ANTES de arrancar (el
    // shell lo hacía en `ensure_web_template` y `sync_antigravity_bridge`).
    asegurar_plantilla_web(&cfg);
    sincronizar_puente_antigravity(&cfg);

    let sonda = SondaReal;
    let mut estado = Estado::default();
    // Los túneles se levantan ANTES de arrancar el daemon: la URL pública
    // no depende de que el cockpit esté listo.
    let _ = asegurar_tunel(&cfg, &mut estado.tunel, &sonda);

    loop {
        rotar_log(&cfg);
        podar_caches(&cfg, super::ahora());
        // El puente de Antigravity se resincroniza cuando cambia el token o
        // el fichero (la huella evita tocar nada si no ha cambiado).
        sincronizar_puente_antigravity(&cfg);
        // MEASURED (2026-12-06, el movil): el tunel se ASEGURABA solo en la
        // rama "el daemon esta VIVO": si el daemon moria, el tunel se
        // quedaba caido y el movil se quedaba SIN PUERTA DE ENTRADA (530
        // medido a las 22:44 UTC).  Ahora se asegura en CADA vuelta (vivo
        // o muerto): el tunel es la entrada al movil, no un extra del
        // daemon.
        let _ = asegurar_tunel(&cfg, &mut estado.tunel, &sonda);

        match estado_daemon(&cfg) {
            procs::EstadoPid::Inconcluyente => {
                // INCONCLUYENTE: no se puede saber si el daemon vive ⇒ NO se
                // relanza (regla de oro) y NO se toca nada.
                super::log_linea(
                    &cfg,
                    "no se puede comprobar si el daemon vive (cmdline ilegible): no relanzo",
                );
            }
            procs::EstadoPid::Muerto => {
                super::log_linea(&cfg, "megadaemon no esta corriendo: relanzando");
                match arrancar_daemon(&cfg) {
                    Arranque::Vivo(_) => {
                        estado.fast_fails = 0;
                        estado.unresponsive_streak = 0;
                        // MEASURED (2026-12-06, el movil): la gracia del
                        // arranque empieza aqui: el daemon acaba de
                        // levantarse y todavia no contesta /health.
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
                // v15: vivo ≠ funcional (un mutex envenenado por un panic
                // deja el proceso vivo pero cada petición muere a medias).
                if !daemon_responsivo(&cfg, &sonda) {
                    // MEASURED (2026-12-06, el movil): with load1=22 and
                    // 8.834 tasks a /health can take MORE than the timeout of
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
                        // there is a wait (10 s, 20 s, 40 s ... up to 300 s).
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
                // MEASURED (2026-12-03): el motor local del agente lo
                // supervisaba el shell y no Rust => en el movil el agente
                // se quedaba sin motor propio (y sin voz con la nube en
                // pausa).  Ahora el supervisor de Rust tambien lo levanta.
                let _ = asegurar_motor_local(&cfg, &mut estado.motor);
                // Los secretos (proveedores) llegan desde Drive: el vault
                // 0600 del dispositivo se actualiza solo.
                estado.turno = estado.turno.wrapping_add(1);
                let _ = asegurar_secretos(&cfg, &mut estado.secretos, estado.turno);
                write_url(&cfg);
            }
        }
        std::thread::sleep(Duration::from_secs(cfg.interval_vigila));
    }
}

/// El bucle **sólo del túnel** (para cuando se quiere separar del
/// supervisor: `megadaemon-movil tunnel`).
pub fn correr_tunel(cfg: &Config) -> ! {
    let cfg = cfg.clone();
    let sonda = SondaReal;
    let mut estado = EstadoTunel::default();
    let mut ultimo_canal: Option<std::time::Instant> = None;
    loop {
        let _ = asegurar_tunel(&cfg, &mut estado, &sonda);
        // MEASURED (2026-12-04): el watchdog de shell publicaba el canal
        // (channel.json + el paste + el repo) y el bucle nativo no lo hacía:
        // sin esto, la flota se queda ciega cuando el túnel cambia de
        // hostname.  Aquí está, en Rust.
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

/// Cada cuánto se comprueba que el repo sigue teniendo la URL viva.
const VERIFICAR_CADA_S: u64 = 300;

/// La última publicación en el repo (la URL y cuándo se verificó).
static ULTIMA_PUBLICACION: std::sync::Mutex<Option<(String, std::time::Instant)>> =
    std::sync::Mutex::new(None);

/// Publica el canal: el estado local (`channel.json` + el paste) y, si hay
/// token de GitHub, el `state/channel.json` del repo (lo que usa la flota
/// para redescubrir el móvil cuando el túnel regenera su hostname).
///
/// MEASURED (2026-12-05, el móvil del jefe): este bucle publicaba en el repo
/// en CADA ciclo (un commit cada 15 s) y sin verificar nada.  Ahora sólo
/// publica cuando la URL cambió o cuando el repo NO tiene la URL viva, y
/// siempre lo verifica leyéndolo de vuelta.
pub fn publicar_canal(cfg: &Config) {
    let sd = cfg.state_dir().to_string_lossy().to_string();
    let url = leer_url_tunel(cfg);
    let _ = crate::channel::publish(Some(&sd), url.as_deref(), None, None, None);
    // MEASURED (2026-12-04): the knob `tunel.publicar_url` was documented and
    // NOBODY read it: the channel (with the public URL of the device) was
    // ALWAYS published in the paste AND in the public repository.  Now the
    // configuration decides: with the knob off the local state is kept but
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
        // El repo ya puede tener la URL viva: si la tiene, no hay commit.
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
    let _ = crate::channel::publicar_y_verificar(Some(&sd), Some(viva));
    marcar_publicacion(viva, ahora);
}

/// Remember the URL that is in the repo and when it was verified.
fn marcar_publicacion(url: &str, cuando: std::time::Instant) {
    if let Ok(mut g) = ULTIMA_PUBLICACION.lock() {
        *g = Some((url.to_string(), cuando));
    }
}

/// El token de GitHub (nunca se imprime): el fichero 0600 del estado o el
/// entorno.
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

/// ¿El daemon **responde**?  (no sólo si está vivo).
///
/// MEASURED (2026-11-23): con la API key obligatoria, `/api/power` responde
/// `401` ⇒ el watchdog contaba "el daemon no responde" 3 veces ⇒ lo
/// reiniciaba ⇒ **1644 reinicios** en el log.  Aquí `200`, `401` y `403`
/// significan "**respondió**" ⇒ está vivo.
pub fn daemon_responsivo(cfg: &Config, sonda: &dyn Sonda) -> bool {
    let url = format!("http://127.0.0.1:{}/health", cfg.port);
    // El read timeout de ESTA sonda es un knob (red.supervisor_sonda_read_timeout_s):
    // es el multiplicador del caso caro del reinicio (12 fallos x (5 s de vuelta
    // + el timeout) = 6 min con un daemon vivo-pero-colgado).  Ninguna otra
    // sonda usa el knob.
    let codigo = sonda.codigo_con_timeout(&url, sonda_read_timeout_s());
    matches!(codigo, 200 | 401 | 403)
}

/// Reinicia el daemon (SIGKILL + espera a que el puerto quede libre).
///
/// MEASURED (2026-11-23): con `pkill` (SIGTERM) + 3 s de espera el proceso
/// anterior seguía escuchando los puertos alias ⇒ el daemon nuevo no los
/// podía enlazar ("Address already in use") ⇒ la Web UI quedaba MUERTA.
/// Ahora: SIGKILL + espera real a que `/proc/net/tcp` deje de mostrar el
/// puerto en LISTEN.
pub fn reiniciar_daemon(cfg: &Config) {
    // Primero el daemon registrado (verificado por su `starttime`) y luego
    // los que aparezcan en el barrido (verificados por su `argv`): nunca se
    // mata un PID sin comprobar que es el suyo.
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
        // El cmdline se relee JUSTO antes del kill.
        if procs::cmdline(p.pid)
            .map(|c| c.contains(&"cockpit".to_string()))
            .unwrap_or(false)
        {
            objetivos.push(p.pid);
        }
    }
    objetivos.sort_unstable();
    objetivos.dedup();
    // MEASURED (2026-12-06, el movil): antes era SIGKILL DIRECTO: el daemon
    // no tenia tiempo de cerrar su estado (y el movil se quedaba con el
    // puerto ocupado).  Ahora: SIGTERM primero (cierre limpio) y, si sigue
    // vivo tras la espera, SIGKILL.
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
    // Espera real a que el puerto quede libre.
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

/// Abre el log en modo "append" (para `stdout`/`stderr` de los hijos).
///
/// * `O_NOFOLLOW`: el log no puede ser un symlink plantado por otro
///   proceso (directiva del jefe, 2026-11-30).  Si el fichero **es** un
///   symlink, se reintenta sin la bandera y se avisa: el runtime no puede
///   quedarse sin log por una defensa.
/// * `O_CLOEXEC`: Rust lo pone en todos los ficheros que abre ⇒ el log no
///   se hereda a los hijos que no lo necesitan.
/// * modo `0644`: se crea con el modo pedido (no el del `umask`).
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
            // Puede ser un symlink (ELOOP) u otro error.  Se reintenta sin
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

/// El hijo se **`setsid`** (no es hijo del supervisor ⇒ no muere con él).
///
/// El `unsafe` vive en [`crate::mobile::sys`] (la frontera): aquí no hay ni
/// una línea de `libc`.
pub fn desensillar_publica(cmd: &mut std::process::Command) {
    crate::mobile::sys::desensillar(cmd);
}

/// ¿El fichero es ejecutable?
pub fn es_ejecutable(ruta: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(ruta)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Marca el fichero como ejecutable (`chmod 755`).
pub fn set_ejecutable(ruta: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(ruta) {
        let mut perm = meta.permissions();
        perm.set_mode(0o755);
        let _ = std::fs::set_permissions(ruta, perm);
    }
}

/// Los 16 primeros caracteres del SHA-256 del fichero (`""` si no se puede).
pub fn sha16(ruta: &Path) -> String {
    match sha256_hex(ruta) {
        Some(s) => {
            let n = sha16_chars().min(s.len());
            s[..n].to_string()
        }
        None => String::new(),
    }
}

/// El SHA-256 del fichero (hexadecimal), o `None`.
pub fn sha256_hex(ruta: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(ruta).ok()?;
    let mut h = Sha256::new();
    h.update(&bytes);
    Some(format!("{:x}", h.finalize()))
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

/// La temperatura máxima del sistema (°C) entre todas las zonas térmicas.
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

/// El disco libre (kB) de la partición de datos del móvil.
///
/// El `unsafe` (la llamada a `statvfs`) vive en [`crate::mobile::sys`].
fn disco_libre_kb() -> Option<i64> {
    crate::mobile::sys::disco_libre_kb("/storage/emulated/0")
}

/// El RSS del daemon (kB), leído de `/proc/<pid>/status` (sin `awk`).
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
        // MEASURED (2026-11-25): 502/503/504 = el ORIGIN está caído, no el
        // túnel ⇒ NO se toca el túnel (si no, cambia la URL pública).
        assert!(tunel_muerto(0));
        assert!(tunel_muerto(530));
        assert!(tunel_muerto(521));
        assert!(tunel_muerto(522));
        assert!(!tunel_muerto(200));
        assert!(!tunel_muerto(401));
        assert!(!tunel_muerto(403));
        assert!(!tunel_muerto(502));
        assert!(!tunel_muerto(503));
        assert!(!tunel_muerto(504));
    }

    #[test]
    fn la_url_del_tunel_ignora_la_de_la_api() {
        // MEASURED (2026-11-23): el `grep` cogía `https://api.trycloudflare.com`
        // ⇒ el fichero `tunnel.url` guardaba una URL que NO era el túnel.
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
        // Escalar es INMEDIATO (sin margen).
        assert_eq!(
            energy_classify(&u, Some(50), Some(60), Some(1_000_000), false, None),
            ClaseEnergia::Thermal
        );
        assert_eq!(
            energy_classify(&u, Some(10), Some(20), Some(1_000_000), false, None),
            ClaseEnergia::Seal
        );
        // Relajar exige margen si veníamos de restrictiva (MEASURED 2026-11-27:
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
        // Sin registro y sin daemon ⇒ muerto (el barrido es concluyente).
        assert_eq!(estado_daemon(&cfg), procs::EstadoPid::Muerto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// El cuerpo de una función de primer nivel: desde su firma hasta su
    /// llave de cierre en la columna 0.
    ///
    /// MEASURED (2026-12-01): el guard anterior cogía **todo lo que venía
    /// después** de la firma (hasta el final del fichero), así que veía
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
        // GUARD: el bucle de sondeo NUNCA puede forkear (el bug del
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
            // Ni por la puerta de atrás: el helper que lanza comandos de
            // Android (`settings`, `dumpsys`, ...).
            assert!(
                !cuerpo.contains("comando_android"),
                "{que} no debe lanzar comandos de Android"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// TESTS (sin red, sin movil, sin daemon)
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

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
}
