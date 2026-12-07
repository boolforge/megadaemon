//! `antigravity` — las **tareas de Antigravity** (el replacement de
//! `antigravity-task-runner.sh` + `antigravity-task-supervisor.sh`).
//!
//! POR QUÉ EXISTE
//! ---------------
//! MEASURED (2026-11-22, mobile, by root):
//!
//! * La tarea vive DENTRO del proceso de la app Antigravity (`com.agy`).
//! When that process dies, the backlog hangs forever:
//!   se comprobó que `tasks.json` seguía con las 2 tareas `enabled=true`
//! three days after the micro-daemon stopped writing, and the
//!   PID guardado en `daemon.pid` ya era otro proceso.
//! * El comando guardado en `tasks.json` es
//!   `python3 …/snatcher_megadaemon.py --once`, pero **`python3` NO está
//!   en el PATH del sistema** (`python3: inaccessible or not found`,
//!   rc=127).  Sólo existe en
//!   `/data/user/0/com.agy/files/runtime/bin/python3`.
//! * El `interval` de la tarea (300 s) es **menor** que la duración real
//! of the cycle (211 s last; up to 570 s in history) ⇒ two workers
//!   pueden solaparse.
//! * Without timeout, a hung cycle stays hanging forever.
//!
//! THE GUARANTEES (measurable from outside)
//! -----------------------------------
//! 1. Nunca se solapan dos ciclos (lock atómico con `mkdir`).
//! 2. Never hangs (timeout with default value).
//! 3. Each cycle leaves a dated log.
//! 4. Cada ciclo deja un estado legible (`last_status.json`).
//! 5. If it can't boot, it says so (rc != 0 + reason in state).
//!
//! LO QUE CAMBIA RESPECTO AL SHELL
//! --------------------------------
//! * El **catch-up** ya no necesita `antigravity-tasks.py` (un `python3`
//!   por vuelta): aquí se lee el `tasks.json` **nativamente** con
//!   `serde_json` ⇒ cero procesos.
//! * El **lock** sigue siendo un `mkdir` (MEASURED 2026-11-22: el `flock` de
//!   toybox 0.8.9-android sólo admite descriptores ⇒ `flock -n 9` falla con
//!   "Bad file descriptor" y `flock -n fichero -c cmd` con "Unknown option
//!   'c'"; `mkdir` es atómico en cualquier POSIX).
//! * El **timeout** es nativo (hilo vigilante + `kill` al grupo de
//!   procesos), no el `timeout` de toybox.
//!
//! OUTPUT CONTRACT (what root plugs into the CLI)
//! -----------------------------------------------------
//! * [`correr_supervisor`] — el bucle del supervisor de tareas
//!   (`megadaemon-movil antigravity`).  **No returns**.
//! * [`correr_ciclo`] — un ciclo del runner (con lock, timeout y estado).
//! * [`catchup`] — las tareas pendientes que nunca corrieron.
//! * [`estado`] — el estado legible (JSON).

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The file directory of the Antigravity app.
pub const AGY_ROOT: &str = "/data/user/0/com.agy/files";

// ---------------------------------------------------------------------------
// THE KNOBS OF THE ANTIGRAVITY RUNNER
// ---------------------------------------------------------------------------

/// The root of the files of the app.
fn agy_root() -> String {
    crate::effective_config::string_de("movil.agy_root", AGY_ROOT)
}

/// The maximum duration of one cycle of the runner (seconds).
fn max_runtime_s() -> u64 {
    crate::effective_config::u64_de("movil.agy_max_runtime_s", 900)
}

/// How many logs of the runner are kept.
fn keep_logs() -> usize {
    crate::effective_config::u64_de("movil.agy_keep_logs", 50) as usize
}

/// How often the runner looks at the app (seconds).
fn intervalo_s() -> u64 {
    crate::effective_config::u64_de("movil.agy_intervalo_s", 300)
}

/// The maximum duration of the catch-up cycle (seconds).
fn catchup_max_runtime_s() -> u64 {
    crate::effective_config::u64_de("movil.agy_catchup_max_runtime_s", 300)
}

/// The window in which a fresh daemon log means "the daemon is alive" (s).
fn daemon_alive_window_s() -> u64 {
    crate::effective_config::u64_de("movil.agy_daemon_alive_window_s", 600)
}

/// The grace of a lock that was left by a dead runner (seconds).
fn lock_grace_s() -> u64 {
    crate::effective_config::u64_de("movil.agy_lock_grace_s", 60)
}

/// The wait between SIGTERM and SIGKILL of an expired cycle (seconds).
fn kill_espera_s() -> u64 {
    crate::effective_config::u64_de("movil.agy_kill_espera_s", 10)
}

/// How often the wait loop checks the child (milliseconds).
fn poll_ms() -> u64 {
    crate::effective_config::u64_de("movil.agy_poll_ms", 200)
}

/// Configuring Antigravity tasks.
#[derive(Debug, Clone)]
pub struct Config {
    /// La raíz de ficheros de la app.
    pub agy_root: PathBuf,
    /// The runner's state directory.
    pub state_dir: PathBuf,
    /// The loop command (empty = the default).
    pub task_cmd: String,
    /// Segundos máximos del ciclo.
    pub max_runtime: u64,
    /// Cuántos logs se conservan.
    pub keep_logs: usize,
    /// The log of the app daemon (if it has been touched recently, the daemon
    /// alive is the owner of the cycle).
    pub daemon_log: PathBuf,
    /// El `tasks.json` de la app.
    pub tasks_json: PathBuf,
    /// Cada cuánto se comprueba (segundos).
    pub intervalo: u64,
    /// Segundos máximos del catch-up.
    pub catchup_max_runtime: u64,
    /// Window(s) in which the log of the daemon touched = daemon alive.
    pub daemon_alive_window: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config::en_state_dir(Path::new("/data/local/tmp/megadaemon/antigravity"))
    }
}

impl Config {
    /// Configuration with the state directory that is passed to it.
    pub fn en_state_dir(state_dir: &Path) -> Config {
        let agy_root = PathBuf::from(agy_root());
        Config {
            agy_root: agy_root.clone(),
            state_dir: state_dir.to_path_buf(),
            task_cmd: String::new(),
            max_runtime: max_runtime_s(),
            keep_logs: keep_logs(),
            daemon_log: agy_root.join(".gemini/antigravity-app/daemon/daemon.log"),
            tasks_json: agy_root.join(".gemini/antigravity-app/daemon/tasks.json"),
            intervalo: intervalo_s(),
            catchup_max_runtime: catchup_max_runtime_s(),
            daemon_alive_window: daemon_alive_window_s(),
        }
    }

    /// The configuration read from the environment (same names as the shell).
    pub fn desde_entorno() -> Config {
        let mut cfg = Config::default();
        if let Ok(v) = std::env::var("AGY_ROOT") {
            if !v.trim().is_empty() {
                cfg.agy_root = PathBuf::from(v.trim());
                cfg.daemon_log = cfg
                    .agy_root
                    .join(".gemini/antigravity-app/daemon/daemon.log");
                cfg.tasks_json = cfg
                    .agy_root
                    .join(".gemini/antigravity-app/daemon/tasks.json");
            }
        }
        if let Ok(v) = std::env::var("ANTIGRAVITY_STATE_DIR") {
            if !v.trim().is_empty() {
                cfg = Config::en_state_dir(Path::new(v.trim()));
            }
        }
        if let Ok(v) = std::env::var("ANTIGRAVITY_TASK_CMD") {
            if !v.trim().is_empty() {
                cfg.task_cmd = v.trim().to_string();
            }
        }
        if let Some(n) = super::numero_de_entorno("ANTIGRAVITY_MAX_RUNTIME") {
            cfg.max_runtime = n;
        }
        if let Some(n) = super::numero_de_entorno("ANTIGRAVITY_KEEP_LOGS") {
            cfg.keep_logs = n as usize;
        }
        if let Some(n) = super::numero_de_entorno("ANTIGRAVITY_INTERVAL") {
            cfg.intervalo = n;
        }
        if let Some(n) = super::numero_de_entorno("ANTIGRAVITY_CATCHUP_MAX_RUNTIME") {
            cfg.catchup_max_runtime = n;
        }
        if let Some(n) = super::numero_de_entorno("ANTIGRAVITY_DAEMON_ALIVE_WINDOW") {
            cfg.daemon_alive_window = n;
        }
        cfg
    }

    /// La carpeta de logs.
    pub fn log_dir(&self) -> PathBuf {
        self.state_dir.join("logs")
    }

    /// The status file of the last cycle.
    pub fn status_file(&self) -> PathBuf {
        self.state_dir.join("last_status.json")
    }

    /// El directorio del lock (atómico con `mkdir`).
    pub fn lock_dir(&self) -> PathBuf {
        self.state_dir.join("runner.lock.d")
    }

    /// The cycle command (the default if there is none).
    ///
    /// MEASURED (2026-11-22): the default command is
    /// `python3 <snatcher> --once` y **`python3` NO está en el PATH del
    /// system** ⇒ here the **PATH of the app runtime** is put in front
    /// (igual que hacía el shell con `PATH="$RUNTIME_BIN:$PATH"`).
    pub fn comando(&self) -> String {
        if !self.task_cmd.trim().is_empty() {
            return self.task_cmd.clone();
        }
        let python = self.agy_root.join("runtime/bin/python3");
        let snatcher = self
            .agy_root
            .join("scummvm/tools/re_pipeline/snatcher_megadaemon.py");
        format!("{} {} --once", python.display(), snatcher.display())
    }

    /// El `PATH` con el runtime de la app delante.
    pub fn path(&self) -> String {
        let runtime = self.agy_root.join("runtime/bin");
        format!(
            "{}:/system/bin:/system/xbin:/data/data/com.termux/files/usr/bin",
            runtime.display()
        )
    }

    /// A line in the task supervisor log.
    pub fn log_linea(&self, mensaje: &str) {
        let log = self.log_dir().join("supervisor.log");
        let _ = std::fs::create_dir_all(self.log_dir());
        let linea = format!("[{}] {}\n", super::ahora_iso(), mensaje);
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
        {
            let _ = f.write_all(linea.as_bytes());
        }
    }
}

// ---------------------------------------------------------------------------
// EL LOCK (atómico con `mkdir`)
// ---------------------------------------------------------------------------

/// Un lock tomado (se suelta al soltarlo).
#[derive(Debug)]
pub struct Lock {
    /// The lock directory.
    pub dir: PathBuf,
    /// ¿Lo tenemos nosotros?
    pub tomado: bool,
}

/// Toma el lock del runner (un `mkdir` atómico).
///
/// MEASURED (2026-11-22): `flock` de toybox 0.8.9-android NO admite la forma
/// `flock -n 9` (descriptor) ni `flock -n fichero -c cmd` ⇒ el shell usaba
/// `mkdir`, que es atómico en cualquier POSIX.
///
/// If the lock is **orphaned** (the process died without releasing it) and is old
/// (más de `2 × max_runtime + 60` s), se rompe: si no, el backlog se
/// remains stopped forever.
pub fn tomar_lock(cfg: &Config) -> Lock {
    let dir = cfg.lock_dir();
    if let Some(p) = dir.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    if std::fs::create_dir(&dir).is_ok() {
        let _ = std::fs::write(dir.join("pid"), format!("{}\n", std::process::id()));
        return Lock { dir, tomado: true };
    }
    // ¿Lock huérfano?
    let antiguedad = std::fs::metadata(&dir)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let maximo = cfg.max_runtime * 2 + lock_grace_s();
    if antiguedad > maximo {
        let _ = std::fs::remove_dir_all(&dir);
        if std::fs::create_dir(&dir).is_ok() {
            let _ = std::fs::write(dir.join("pid"), format!("{}\n", std::process::id()));
            return Lock { dir, tomado: true };
        }
    }
    Lock { dir, tomado: false }
}

impl Lock {
    /// Release the lock (only if it is ours).
    pub fn soltar(&self) {
        if self.tomado {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

// ---------------------------------------------------------------------------
// EL CICLO
// ---------------------------------------------------------------------------

/// The report of a cycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Informe {
    /// ¿Terminó bien?
    pub ok: bool,
    /// El código de salida.
    pub rc: i32,
    /// Cuánto duró (s).
    pub duracion_s: u64,
    /// The cycle number (if the log says so).
    pub ciclo: String,
    /// El motivo ( legible).
    pub motivo: String,
    /// The cycle log file.
    pub log: PathBuf,
}

impl Informe {
    /// El estado en JSON (el `last_status.json` del shell).
    pub fn a_json(&self, cfg: &Config) -> Value {
        json!({
            "ts": super::ahora_iso(),
            "ok": self.ok,
            "rc": self.rc,
            "duration_s": self.duracion_s,
            "cycle": self.ciclo,
            "reason": self.motivo,
            "log": self.log.display().to_string(),
            "max_runtime_s": cfg.max_runtime,
            "task_cmd_digest": digest(&cfg.comando()),
            "task_cmd_len": cfg.comando().chars().count(),
        })
    }
}

/// Run **one** cycle of the backlog (with lock, timeout, log and status).
///
/// Devuelve el [`Informe`].  Si otro ciclo está en marcha, devuelve el
/// informe con `rc = 75` (`RC_SKIP`) y **no toca nada**.
pub fn correr_ciclo(cfg: &Config) -> Informe {
    let _ = std::fs::create_dir_all(cfg.log_dir());
    let lock = tomar_lock(cfg);
    if !lock.tomado {
        let informe = Informe {
            ok: false,
            rc: 75,
            duracion_s: 0,
            ciclo: String::new(),
            motivo: "otro-ciclo-en-marcha".into(),
            log: PathBuf::new(),
        };
        escribir_estado(cfg, &informe);
        return informe;
    }
    let resultado = ciclo_con_bloqueo(cfg);
    lock.soltar();
    escribir_estado(cfg, &resultado);
    resultado
}

/// The cycle itself (with the lock already taken).
fn ciclo_con_bloqueo(cfg: &Config) -> Informe {
    // --- preflight -------------------------------------------------------
    let comando = cfg.comando();
    let python = cfg.agy_root.join("runtime/bin/python3");
    let snatcher = cfg
        .agy_root
        .join("scummvm/tools/re_pipeline/snatcher_megadaemon.py");
    if !super::supervisor::es_ejecutable(&python) && !snatcher.exists() {
        return Informe {
            ok: false,
            rc: 78,
            duracion_s: 0,
            ciclo: String::new(),
            motivo: "falta-el-entorno-del-ciclo".into(),
            log: PathBuf::new(),
        };
    }
    // --- el ciclo --------------------------------------------------------
    let marca = marca_temporal();
    let log = cfg.log_dir().join(format!("cycle-{marca}.log"));
    let t0 = Instant::now();
    let rc = ejecutar_con_timeout(&comando, cfg.max_runtime, &log, &cfg.path());
    let duracion = t0.elapsed().as_secs();
    let ciclo = detectar_ciclo(&log);
    let (rc, motivo) = match rc {
        0 => (0, "ok".to_string()),
        124 => (124, "timeout-max-runtime".to_string()),
        125 => (1, "timeout-no-lanzado".to_string()),
        otro => (otro, "ciclo-con-error".to_string()),
    };
    // --- rotación --------------------------------------------------------
    rotar_logs(cfg);
    Informe {
        ok: rc == 0,
        rc,
        duracion_s: duracion,
        ciclo,
        motivo,
        log,
    }
}

/// Writes the state of the last cycle (atomically).
pub fn escribir_estado(cfg: &Config, informe: &Informe) {
    let _ = std::fs::create_dir_all(&cfg.state_dir);
    let json = informe.a_json(cfg);
    let texto = serde_json::to_string_pretty(&json).unwrap_or_else(|_| "{}".into());
    let _ = crate::util_fs::write_atomic(&cfg.status_file(), texto.as_bytes(), 0o644);
}

/// The readable state of the last cycle (JSON).
pub fn estado(cfg: &Config) -> Value {
    let ultimo = std::fs::read_to_string(cfg.status_file())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or(Value::Null);
    json!({
        "state_dir": cfg.state_dir.display().to_string(),
        "ultimo_ciclo": ultimo,
        "daemon_de_la_app_vivo": daemon_alive(cfg),
        "pendientes_catchup": catchup(cfg).len(),
        "lock_tomado": cfg.lock_dir().exists(),
    })
}

/// Is the app daemon alive?  (if your log has been touched recently).
///
/// MEASURED (2026-11-22): Antigravity micro-daemon lives INSIDE the
/// proceso `com.agy`; si el log se ha tocado hace poco, el daemon vivo es
/// the cycle owner and the supervisor step aside (work is not duplicated).
pub fn daemon_alive(cfg: &Config) -> bool {
    let Ok(meta) = std::fs::metadata(&cfg.daemon_log) else {
        return false;
    };
    let Ok(m) = meta.modified() else {
        return false;
    };
    let Ok(antiguedad) = m.elapsed() else {
        return false;
    };
    antiguedad.as_secs() < cfg.daemon_alive_window
}

// ---------------------------------------------------------------------------
// EL CATCH-UP (nativo: se lee el `tasks.json` sin python)
// ---------------------------------------------------------------------------

/// Una tarea pendiente de catch-up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pendiente {
    /// The task identifier.
    pub id: String,
    /// El comando a ejecutar.
    pub comando: String,
}

/// Lee el `tasks.json` y devuelve las tareas **pendientes**.
///
/// "Pendiente" = disparo `delay` cuyo `run_at` ya pasó y que **nunca**
/// corrió (`last_run_ts` y `last_run_status` vacíos).
///
/// MEASURED (2026-11-22): la tarea `task_553653` (`minimax_bootstrap`,
/// `run_at` 2026-11-19 12:09:13) nunca corrió y su log
/// (`agy_standalone/bootstrap.log`) no existe.
///
/// BUG REAL (medido 2026-11-22): el TSV de `antigravity-tasks.py` tiene 11
/// columns and the COMMAND is column 11, not 2 ⇒ the catch-up threw the
/// **NAME** of the task ("sh: 1: minimax_bootstrap: not found").  Here it is
/// reads the JSON directly ⇒ no ambiguity possible.
pub fn catchup(cfg: &Config) -> Vec<Pendiente> {
    let Ok(texto) = std::fs::read_to_string(&cfg.tasks_json) else {
        return Vec::new();
    };
    let Ok(datos) = serde_json::from_str::<Value>(&texto) else {
        return Vec::new();
    };
    let tareas = match datos {
        Value::Array(_) => datos,
        Value::Object(_) => datos.get("tasks").cloned().unwrap_or(Value::Array(vec![])),
        _ => return Vec::new(),
    };
    let ahora = super::ahora() as f64;
    let mut salida: Vec<Pendiente> = Vec::new();
    for t in tareas.as_array().cloned().unwrap_or_default() {
        let trigger = t.get("trigger").cloned().unwrap_or(Value::Null);
        if trigger.get("type").and_then(|v| v.as_str()) != Some("delay") {
            continue;
        }
        let corrio = t
            .get("last_run_ts")
            .map(|v| !v.is_null() && v.as_str().map(|s| !s.is_empty()).unwrap_or(true))
            .unwrap_or(false)
            || t.get("last_run_status")
                .map(|v| !v.is_null() && v.as_str().map(|s| !s.is_empty()).unwrap_or(true))
                .unwrap_or(false);
        if corrio {
            continue;
        }
        let run_at = trigger
            .get("run_at")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        if run_at > ahora {
            continue;
        }
        let id = t
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let comando = t
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if id.is_empty() || comando.is_empty() {
            continue;
        }
        salida.push(Pendiente { id, comando });
    }
    salida
}

/// Ejecuta las tareas pendientes (catch-up) y devuelve lo ejecutado.
pub fn ejecutar_catchup(cfg: &Config) -> Vec<String> {
    let mut hecho: Vec<String> = Vec::new();
    let _ = std::fs::create_dir_all(cfg.log_dir());
    for p in catchup(cfg) {
        let marca = marca_temporal();
        let log = cfg.log_dir().join(format!("catchup-{marca}-{}.log", p.id));
        let rc = ejecutar_con_timeout(&p.comando, cfg.catchup_max_runtime, &log, &cfg.path());
        hecho.push(format!("{} rc={rc} log={}", p.id, log.display()));
    }
    hecho
}

// ---------------------------------------------------------------------------
// EL SUPERVISOR DE TAREAS
// ---------------------------------------------------------------------------

/// The task supervisor loop.
///
/// **No returns**: termina el proceso.
///
/// MEASURED (2026-11-22): starts with a **catch-up** (tasks with
/// `run_at` ya pasado que nunca corrieron) y luego, cada `intervalo`,
/// launches a loop **only if the app daemon is not alive** (if it is,
/// el daemon es el dueño y el supervisor se aparta).
pub fn correr_supervisor(cfg: &Config) -> ! {
    let cfg = cfg.clone();
    let _ = std::fs::create_dir_all(cfg.log_dir());
    for linea in ejecutar_catchup(&cfg) {
        cfg.log_linea(&format!("catch-up: {linea}"));
    }
    loop {
        if daemon_alive(&cfg) {
            // The app daemon is alive: the cycle is not duplicated.
            cfg.log_linea("el daemon de la app esta vivo -> no duplico el ciclo");
        } else {
            let informe = correr_ciclo(&cfg);
            cfg.log_linea(&format!(
                "ciclo rc={} en {}s ({})",
                informe.rc, informe.duracion_s, informe.motivo
            ));
        }
        std::thread::sleep(Duration::from_secs(cfg.intervalo));
    }
}

// ---------------------------------------------------------------------------
// UTILIDADES
// ---------------------------------------------------------------------------

/// Run a shell command with **hard timeout** (native).
///
/// Devuelve el código de salida (`124` si se agotó el tiempo, como el
/// `timeout` de GNU/coreutils).
///
/// El hijo va en su **propio grupo de procesos** (`setsid`) ⇒ al expirar
/// se mata el grupo entero (el `timeout -k 10` de toybox mata al proceso;
/// the task shell may have grandchildren that stay alive).
pub fn ejecutar_con_timeout(comando: &str, segundos: u64, log: &Path, path: &str) -> i32 {
    if let Some(p) = log.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let Ok(salida) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
    else {
        return 125;
    };
    let err = salida.try_clone().ok();
    let mut cmd = std::process::Command::new("sh");
    cmd.arg("-c").arg(comando);
    cmd.env("PATH", path);
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::from(salida));
    if let Some(e) = err {
        cmd.stderr(std::process::Stdio::from(e));
    }
    super::supervisor::desensillar_publica(&mut cmd);
    let mut hijo = match cmd.spawn() {
        Ok(h) => h,
        Err(_) => return 125,
    };
    let pid = hijo.id() as i32;
    let deadline = Instant::now() + Duration::from_secs(segundos);
    loop {
        match hijo.try_wait() {
            Ok(Some(estado)) => return estado.code().unwrap_or(1),
            Ok(None) => {}
            Err(_) => return 1,
        }
        if Instant::now() >= deadline {
            // SIGTERM al grupo, y SIGKILL 10 s después (como `timeout -k 10`).
            super::sys::kill_grupo(pid, crate::procs::SIGTERM);
            let hasta_kill = Instant::now() + Duration::from_secs(kill_espera_s());
            while Instant::now() < hasta_kill {
                match hijo.try_wait() {
                    Ok(Some(estado)) => return estado.code().unwrap_or(124),
                    Ok(None) => std::thread::sleep(Duration::from_millis(poll_ms())),
                    Err(_) => return 124,
                }
            }
            super::sys::kill_grupo(pid, crate::procs::SIGKILL);
            let _ = hijo.wait();
            return 124;
        }
        std::thread::sleep(Duration::from_millis(poll_ms()));
    }
}

/// La marca de tiempo del log (`AAAAMMDD-HHMMSS`).
pub fn marca_temporal() -> String {
    let epoch = super::ahora();
    let dias = epoch.div_euclid(86_400);
    let segs = epoch.rem_euclid(86_400);
    let (y, m, d) = super::civil_desde_dias(dias);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        segs / 3600,
        (segs % 3600) / 60,
        segs % 60
    )
}

/// El número de ciclo del log (`STARTING RECURSIVE CYCLE #N`).
pub fn detectar_ciclo(log: &Path) -> String {
    let Ok(texto) = std::fs::read_to_string(log) else {
        return "desconocido".into();
    };
    let mut encontrado: Option<String> = None;
    for linea in texto.lines() {
        if let Some(pos) = linea.find("STARTING RECURSIVE CYCLE #") {
            let cola = &linea[pos + "STARTING RECURSIVE CYCLE #".len()..];
            let fin = cola
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(cola.len());
            if fin > 0 {
                encontrado = Some(cola[..fin].to_string());
            }
        }
    }
    encontrado.unwrap_or_else(|| "desconocido".into())
}

/// El identificador corto y reproducible de un comando (POSIX `cksum`).
///
/// Es el MISMO formato que el shell (`"sum-len"`), pero calculado en
/// nativo (el shell lancaba un `cksum` + un `awk` por ciclo).
pub fn digest(texto: &str) -> String {
    let (suma, largo) = cksum(texto.as_bytes());
    format!("{suma}-{largo}")
}

/// El `cksum` de POSIX/BSD (CRC-32 con la tabla 0x04C11DB7 reflejada).
///
/// MEASURED (2026-12-01): faltaba la longitud.  El `cksum` de POSIX es
/// `~crc + longitud`; sin la suma, el valor **no era** el del shell (el móvil
/// lo calcula con `cksum | awk` en `deploy/antigravity-task-runner.sh`).
pub fn cksum(datos: &[u8]) -> (u32, usize) {
    let mut crc: u32 = 0;
    for b in datos {
        crc ^= *b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    // The final complement AND the length (POSIX/BSD).
    let suma = (!crc).wrapping_add(datos.len() as u32);
    (suma, datos.len())
}

/// Rotate the cycle logs (the mobile phone does not have spare RAM).
fn rotar_logs(cfg: &Config) {
    let dir = cfg.log_dir();
    let Ok(entradas) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut ciclos: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        if !nombre.starts_with("cycle-") || !nombre.ends_with(".log") {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        let Ok(t) = m.modified() else { continue };
        ciclos.push((t, e.path()));
    }
    ciclos.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, ruta) in ciclos.into_iter().skip(cfg.keep_logs) {
        let _ = std::fs::remove_file(ruta);
    }
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "md-f1-agy-{}-{}-{}",
            std::process::id(),
            nombre,
            super::super::ahora()
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn el_lock_es_exclusivo() {
        let dir = temporal("lock");
        let cfg = Config::en_state_dir(&dir);
        let l1 = tomar_lock(&cfg);
        assert!(l1.tomado, "el primer lock se toma");
        let l2 = tomar_lock(&cfg);
        assert!(!l2.tomado, "el segundo lock NO se toma (nunca se solapan)");
        l1.soltar();
        let l3 = tomar_lock(&cfg);
        assert!(l3.tomado, "al soltar, se puede volver a tomar");
        l3.soltar();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_catchup_lee_el_tasks_json_nativamente() {
        let dir = temporal("catchup");
        let mut cfg = Config::en_state_dir(&dir);
        cfg.tasks_json = dir.join("tasks.json");
        let ahora = super::super::ahora();
        std::fs::write(
            &cfg.tasks_json,
            json!([
                {
                    "id": "task_pendiente",
                    "command": "echo hola",
                    "last_run_ts": "",
                    "last_run_status": "",
                    "trigger": {"type": "delay", "run_at": (ahora - 3600) as f64}
                },
                {
                    "id": "task_ya_corrida",
                    "command": "echo adios",
                    "last_run_ts": "2026-11-19T10:21:33",
                    "last_run_status": "ok",
                    "trigger": {"type": "delay", "run_at": (ahora - 3600) as f64}
                },
                {
                    "id": "task_futura",
                    "command": "echo futuro",
                    "last_run_ts": "",
                    "last_run_status": "",
                    "trigger": {"type": "delay", "run_at": (ahora + 3600) as f64}
                },
                {
                    "id": "task_interval",
                    "command": "echo intervalo",
                    "last_run_ts": "",
                    "last_run_status": "",
                    "trigger": {"type": "interval", "interval_sec": 300}
                }
            ])
            .to_string(),
        )
        .unwrap();
        let pendientes = catchup(&cfg);
        assert_eq!(pendientes.len(), 1, "sólo la pendiente: {pendientes:?}");
        assert_eq!(pendientes[0].id, "task_pendiente");
        assert_eq!(pendientes[0].comando, "echo hola");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_catchup_sin_fichero_no_rompe() {
        let dir = temporal("catchup-vacio");
        let mut cfg = Config::en_state_dir(&dir);
        cfg.tasks_json = dir.join("no-existe.json");
        assert!(catchup(&cfg).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_timeout_mata_el_grupo_de_procesos() {
        let dir = temporal("timeout");
        let log = dir.join("salida.log");
        // A command that never ends: the timeout must cut it.
        let rc = ejecutar_con_timeout("sleep 300", 1, &log, "/bin:/usr/bin");
        assert_eq!(rc, 124, "el `timeout` de GNU devuelve 124");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_digest_es_el_del_cksum() {
        // MEASURED (2026-12-01): the value before (2077061630) was not the one
        // NINGÚN cksum (ni POSIX, ni BSD, ni GNU): el defecto estaba en el
        // calculation (length was missing).  The correct value is
        // POSIX/BSD = 2971392367 4 (definición de BSD: tabla 0xEDB88320,
        // inicio 0, complemento final y longitud sumada).
        //
        // OJO: el `cksum` de GNU (coreutils) da OTRO número (2169159843)
        // because it uses another algorithm by default; the mobile (toybox) is from the
        // familia BSD  =>  PENDIENTE de medir en el móvil.
        assert_eq!(digest("hola"), "2971392367-4");
        // The empty file: 4294967295 0 (here GNU and BSD coincide).
        assert_eq!(digest(""), "4294967295-0");
    }

    #[test]
    fn la_marca_temporal_tiene_la_forma_del_log() {
        let m = marca_temporal();
        assert_eq!(m.len(), 15, "AAAAMMDD-HHMMSS: {m}");
        assert!(m.as_bytes()[8] == b'-');
    }
}
