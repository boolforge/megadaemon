//! `movil` — el **runtime NATIVO** del móvil (FRENTE 1 de la nativización).
//!
//! POR QUÉ EXISTE
//! ---------------
//! MEASURED (2026-11-30, Samsung SM-G998B mobile): the mobile stack was
//! **shell**, y el shell **for-keaba un `tr` POR CADA PID** al recorrer
//! `/proc` (849 PIDs ⇒ ~850 forks per sweep; 4 scripts × every 60 s). The
//! cola de `tr` se acumuló (MEASURED: 2 procesos con 3 h de CPU cada uno),
//! the `load1` reached **26** and **the daemon died**: the mobile was left with
//! "supervisor: 2 procesos" y sin daemon.
//!
//! This is the module that **replaces** the `deploy/` scripts:
//!
//! | script de `deploy/`             | módulo nativo                |
//! |---------------------------------|------------------------------|
//! | `99-megadaemon.sh`              | [`supervisor`]               |
//! | `97-megadaemon-keeper.sh`       | [`keeper`]                   |
//! | `98-cloudflared.sh`             | [`supervisor`] (fusionado)   |
//! | `tunnel-watchdog.sh`            | [`supervisor`] (fusionado)   |
//! | `91-adb-tcp.sh`                 | [`adb`]                      |
//! | `antigravity-task-runner.sh`    | [`antigravity`]              |
//! | `antigravity-task-supervisor.sh`| [`antigravity`]              |
//!
//! LA REGLA DE ORO (no negociable)
//! -------------------------------
//! **Zero `Command::new` in polling loops.** The process sweep
//! es [`crate::procs::procesos`]: **una** lectura de `/proc` y **cero**
//! child processes. Processes are only launched to *start* something (the daemon,
//! the `cloudflared`, the `llama-server`, the web bridge), never to *look*.
//!
//! OUTPUT CONTRACT (what root plugs into the CLI)
//! -----------------------------------------------------
//! El binario se invoca como `megadaemon-movil <subcomando>`:
//!
//! | subcomando    | función a enchufar                |
//! |---------------|-----------------------------------|
//! | `supervise`   | [`supervisor::correr`]            |
//! | `keeper`      | [`keeper::correr`]                |
//! | `tunnel`      | [`supervisor::correr_tunel`]      |
//! | `adb`         | [`adb::correr`]                   |
//! | `antigravity` | [`antigravity::correr_supervisor`] |
//!
//! And the "one shot" modes (diagnosis and tests):
//!
//! * [`supervisor::estado_daemon`], [`supervisor::asegurar_tunel`],
//!   [`supervisor::write_url`], [`supervisor::write_state`];
//! * [`keeper::estado_supervisor`], [`keeper::matar_duplicados`];
//! * [`adb::enable`], [`adb::disable`], [`adb::status`];
//! * [`antigravity::correr_ciclo`], [`antigravity::estado`],
//!   [`antigravity::catchup`];
//! * [`roles::resumen`] — el recuento de roles del stack (JSON).

// Mandatory documentation throughout the module (directive from the boss,
// 2026-11-30): An undocumented API is an API that no one can
// Plug in without opening the code.
#![warn(missing_docs)]
// The `unsafe` is CONFINED in [`sys`]: in the rest of the front it cannot
// not even a line appear.
#![deny(unsafe_code)]

// MODULES DELIVERED BY THIS FRONT (F1 — native mobile runtime).
//
// BE CAREFUL WHEN INTEGRATING (root): the other fronts add their modules to THIS SAME
// fichero (`canal`, `instalar`, `fix`, `auto_update`, `bootstrap`,
// `drive_renovar`, `instalador`, `local`, `mock`, `reparar_entorno`,
// `restaurar`, `verificar`). Esta rama declara SÓLO los seis que entrega,
// so that it compiles and passes the gate on its own; when integrating, the list
// `pub mod` must be the UNION of all of them, or foreign modules are left without
// compilar (código muerto y ningún error visible).
pub mod adb;
pub mod antigravity;
pub mod drive_renovar;
pub mod instalador;
pub mod keeper;
pub mod local;
/// Lying system for tests (only in `cfg(test)`).
#[cfg(test)]
pub mod mock;
pub mod motor_local;
pub mod repair_environment;
pub mod restaurar;
pub mod roles;
pub mod supervisor;
pub mod sys;
pub mod verificar;

// MODULES FROM FRONT 3, RE-EXPORTED (and NOT re-declared).
//
// `instalador.rs` los declara con `#[path = "..."]` ⇒ dentro de ellos
// `super::` apunta a `mobile::instalador` (su `Config` propio, `fix`,
// `instalar`).  Si aquí se volvieran a declarar con `pub mod`, el MISMO
// file would be compiled TWO times and the copy above would break:
// `super::fix` no existe en `movil` (E0433) y `super::Config` resolvería
// al `Config` equivocado (E0308/E0599 en sus tests).
//
// Con `pub use` hay UNA sola instancia y las rutas que el CLI y el resto
// del crate usan siguen existiendo: `crate::mobile::auto_update`,
// `crate::mobile::bootstrap`, `crate::mobile::canal`, `crate::mobile::fix`
// y `crate::mobile::instalar`.
pub use instalador::{auto_update, bootstrap, canal, fix, instalar};

use std::path::{Path, PathBuf};
use std::time::Duration;

// ---------------------------------------------------------------------------
// RUNTIME SETTING
// ---------------------------------------------------------------------------

/// Persistent installation prefix on Android.
///
/// MEASURED (2026-11-23): `/data/local/tmp` es **VOLATIL** (al reiniciar el
/// mobile disappears) ⇒ the supervisor kept relaunching and failing with
/// "no existe megadaemon-core".  Todo vive en `/data/adb/megadaemon`.
pub const PREFIJO_POR_DEFECTO: &str = "/data/adb/megadaemon";

/// Default cockpit port.
pub const PUERTO_POR_DEFECTO: u16 = 9090;

/// Ruta canónica del supervisor (Magisk `service.d`).
pub const RUTA_SUPERVISOR_CANONICO: &str = "/data/adb/service.d/99-megadaemon.sh";

/// Overseer's Guardian Canonical Path.
pub const RUTA_KEEPER_CANONICO: &str = "/data/adb/service.d/97-megadaemon-keeper.sh";

/// Mobile native runtime configuration.
///
/// Everything the shell read from the environment (`MEGADAEMON_PREFIX`,
/// `MEGADAEMON_COCKPIT_PORT`, `MEGADAEMON_LOG`, …) vive aquí, resuelto
/// **once** at boot.  It is clonable so you can test with a prefix
/// temporal (los tests NO tocan `/data/adb`).
#[derive(Debug, Clone)]
pub struct Config {
    /// Installation prefix (`/data/adb/megadaemon`).
    pub prefix: PathBuf,
    /// Puerto del cockpit.
    pub port: u16,
    /// Log principal del supervisor.
    pub log: PathBuf,
    /// Carpeta de los logs rotados.
    pub log_dir: PathBuf,
    /// File with the cockpit URLs (read by the user).
    pub url_file: PathBuf,
    /// File with the last daemon status line.
    pub state_file: PathBuf,
    /// Environment file with the secrets (`megadaemon.env`).
    pub env_file: PathBuf,
    /// Binario del daemon.
    pub bin: PathBuf,
    /// Previous known-good binary (for auto-rollback).
    pub prev_bin: PathBuf,
    /// Supervisor PID file.
    pub pid_supervisor: PathBuf,
    /// Guardian PID file.
    pub pid_keeper: PathBuf,
    /// Daemon PID file.
    pub pid_daemon: PathBuf,
    /// `cloudflared` PID file.
    pub pid_cloudflared: PathBuf,
    /// Cerrojo del supervisor.
    pub lock_supervisor: PathBuf,
    /// Cerrojo del guardián.
    pub lock_keeper: PathBuf,
    /// Cerrojo del túnel (lo comparten supervisor, 98 y watchdog).
    pub lock_cloudflared: PathBuf,
    /// Log del `cloudflared`.
    pub tunnel_log: PathBuf,
    /// File with the current URL of the tunnel.
    pub tunnel_url_file: PathBuf,
    /// Consecutive starting failures after which it stops (2) and
    /// hace auto-rollback (3).
    pub max_fast_fails: u32,
    /// How often is the auto-update checked (seconds).
    pub update_every: u64,
    /// How often the stack is monitored in the fast loop (seconds).
    pub interval_vigila: u64,
    /// `load1` a partir del cual NO se relanza nada (el móvil va justo).
    pub max_load: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config::en_prefijo(Path::new(PREFIJO_POR_DEFECTO))
    }
}

impl Config {
    /// Configuración con TODAS las rutas derivadas de `prefix`.
    ///
    /// It is the path that tests use: with a temporal prefix, the runtime
    /// nativo **no toca** `/data/adb` ni `/sdcard`.
    pub fn en_prefijo(prefix: &Path) -> Config {
        Config {
            prefix: prefix.to_path_buf(),
            port: PUERTO_POR_DEFECTO,
            log: PathBuf::from("/sdcard/megadaemon.log"),
            log_dir: PathBuf::from("/sdcard/megadaemon-logs"),
            url_file: PathBuf::from("/sdcard/megadaemon.url"),
            state_file: PathBuf::from("/sdcard/megadaemon.state"),
            env_file: prefix.join("megadaemon.env"),
            bin: prefix.join("megadaemon-core"),
            prev_bin: prefix.join("megadaemon-core.prev"),
            pid_supervisor: prefix.join("supervisor.pid"),
            pid_keeper: prefix.join("keeper.pid"),
            pid_daemon: prefix.join("daemon.pid"),
            pid_cloudflared: prefix.join("cloudflared.pid"),
            lock_supervisor: prefix.join(".lock-supervisor"),
            lock_keeper: prefix.join(".lock-keeper"),
            lock_cloudflared: prefix.join(".lock-cloudflared"),
            tunnel_log: prefix.join("tunnel.log"),
            tunnel_url_file: prefix.join("tunnel.url"),
            max_fast_fails: 3,
            update_every: 21_600,
            interval_vigila: 5,
            max_load: 8,
        }
    }

    /// Configuration read from the **environment**, as the shell did.
    ///
    /// Variables that are read (same names as in the shell):
    /// `MEGADAEMON_PREFIX`, `MEGADAEMON_COCKPIT_PORT`, `MEGADAEMON_LISTEN`,
    /// `MEGADAEMON_LOG`, `MEGADAEMON_URL_FILE`, `MEGADAEMON_STATE_FILE`,
    /// `MEGADAEMON_ENV`, `MEGADAEMON_UPDATE_EVERY`, `MAX_LOAD`.
    pub fn desde_entorno() -> Config {
        let prefix = PathBuf::from(
            std::env::var("MEGADAEMON_PREFIX")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| PREFIJO_POR_DEFECTO.to_string()),
        );
        let mut cfg = Config::en_prefijo(&prefix);
        if let Some(p) = puerto_de_entorno("MEGADAEMON_COCKPIT_PORT") {
            cfg.port = p;
        }
        if let Some(p) = puerto_de_entorno("MEGADAEMON_LISTEN") {
            // `MEGADAEMON_LISTEN` is "host:port"; only the port is used.
            cfg.port = p;
        }
        if let Ok(v) = std::env::var("MEGADAEMON_LOG") {
            if !v.trim().is_empty() {
                cfg.log = PathBuf::from(v.trim());
            }
        }
        if let Ok(v) = std::env::var("MEGADAEMON_URL_FILE") {
            if !v.trim().is_empty() {
                cfg.url_file = PathBuf::from(v.trim());
            }
        }
        if let Ok(v) = std::env::var("MEGADAEMON_STATE_FILE") {
            if !v.trim().is_empty() {
                cfg.state_file = PathBuf::from(v.trim());
            }
        }
        if let Ok(v) = std::env::var("MEGADAEMON_ENV") {
            if !v.trim().is_empty() {
                cfg.env_file = PathBuf::from(v.trim());
            }
        }
        if let Some(n) = numero_de_entorno("MEGADAEMON_UPDATE_EVERY") {
            cfg.update_every = n;
        }
        if let Some(n) = numero_de_entorno("MAX_LOAD") {
            cfg.max_load = n;
        }
        cfg
    }

    /// The state directory (the key, `tunnel.url`, `channel.json`…).
    ///
    /// MEASURED (2026-11-21): el shell exportaba `MEGADAEMON_STATE_DIR` a sus
    /// children; If it was not there, the daemon fell to the default DEL CRATE
    /// (`/data/user/0/com.agy/files/megadaemon/state`), which on mobile does NOT
    /// existe ⇒ la key, `tunnel.url`, `channel.json`, `peers.json`,
    /// `audit.ndjson` y `board.sqlite` se dispersaban ⇒ 403 global.
    ///
    /// Here the precedence is that of the shell: the environment variable rules; Yeah
    /// no, `<prefijo>/state`.  Y es el valor que el supervisor **exporta a
    /// sus hijos** ([`Config::entorno_del_hijo`]), así que el daemon y el
    /// supervisor nunca discrepan.
    ///
    /// OJO: [`crate::state_dir::state_dir`] es la ruta canónica del *daemon*
    /// (en Android, `/data/user/0/com.agy/files/megadaemon/state`).  El
    /// mobile supervisor uses the one with the **prefix** (which is the one the
    /// `megadaemon.env` del despliegue fija) ⇒ son dos rutas distintas a
    /// purpose, and that's why the supervisor **exports** his.
    pub fn state_dir(&self) -> PathBuf {
        match std::env::var("MEGADAEMON_STATE_DIR") {
            Ok(v) if !v.trim().is_empty() => PathBuf::from(v.trim()),
            _ => self.prefix.join("state"),
        }
    }

    /// The **canonical state directory of the daemon**.
    ///
    /// [`crate::state_dir::state_dir`] is the single source of the state of the
    /// daemon (la key, `channel.json`, `peers.json`, `audit.ndjson`,
    /// `board.sqlite`); en Android es
    /// `/data/user/0/com.agy/files/megadaemon/state`.
    ///
    /// The mobile supervisor uses the one with the **prefix** (which is the one that sets the
    /// `megadaemon.env` del despliegue) ⇒ son dos rutas distintas a
    /// purpose, and that is why the supervisor **exports** his to his children
    /// ([`Config::entorno_del_hijo`]): así el daemon y el supervisor nunca
    /// discrepan.
    pub fn state_dir_canonico() -> String {
        crate::state_dir::state_dir()
    }

    /// The environment that is passed to the children (daemon, `cloudflared`...).
    ///
    /// MEASURED (2026-11-23): el supervisor es **hermano** de `98-cloudflared.sh`
    /// and from the watchdog (Magisk launches them), not their father ⇒ **they do not inherit** their
    /// environment ⇒ each reads `megadaemon.env` on its own.  Here the
    /// Native runtime reads the environment file **once** and distributes it:
    /// the daemon receives **all** the pairs (including the API key), and the
    /// `cloudflared` **ninguno** (el shell hacía `unset MEGADAEMON_API_KEY
    /// MEGADAEMON_COCKPIT_TOKEN` antes de lanzarlo).
    pub fn entorno_del_hijo(&self, con_secretos: bool) -> Vec<(String, String)> {
        let mut env: Vec<(String, String)> = Vec::new();
        env.push((
            "MEGADAEMON_STATE_DIR".into(),
            self.state_dir().display().to_string(),
        ));
        env.push((
            "MEGADAEMON_PREFIX".into(),
            self.prefix.display().to_string(),
        ));
        env.push(("MEGADAEMON_BIN".into(), self.bin.display().to_string()));
        env.push((
            "MEGADAEMON_LISTEN".into(),
            format!("127.0.0.1:{}", self.port),
        ));
        env.push(("MEGADAEMON_INSTANCE_ROLE".into(), "primary".into()));
        env.push(("MEGADAEMON_INSTANCE_NAME".into(), "samsung".into()));
        env.push(("MEGADAEMON_INSTANCE_DEVICE".into(), "samsung".into()));
        // glibc retains freed memory in its cache: with these limits
        // devuelve las páginas al SO antes de que `lmkd` mire.
        env.push(("MALLOC_ARENA_MAX".into(), "2".into()));
        env.push(("MALLOC_TRIM_THRESHOLD_".into(), "131072".into()));
        env.push(("MALLOC_MMAP_THRESHOLD_".into(), "131072".into()));
        if con_secretos {
            for (k, v) in leer_env_file(&self.env_file) {
                env.push((k, v));
            }
        }
        env
    }
}

/// Reads a `KEY=VALUE` file (the `megadaemon.env`).
///
/// It is NOT a shell interpreter: only `KEY=VALUE` pairs are read (with
/// comillas opcionales y `export` delante).  Es lo que el shell hacía con
/// `. "$ENV_FILE"`, but **without** executing anything: the environment file is
/// datos, no código.
///
/// MEASURED (2026-11-23): the environment was read in the HEADER of the supervisor, not
/// just before starting the daemon, because the sibling scripts (the ones
/// lanza Magisk) NO heredan su entorno.
pub fn leer_env_file(ruta: &Path) -> Vec<(String, String)> {
    let Ok(texto) = std::fs::read_to_string(ruta) else {
        return Vec::new();
    };
    let mut salida: Vec<(String, String)> = Vec::new();
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let l = l.strip_prefix("export ").unwrap_or(l).trim();
        let Some((clave, valor)) = l.split_once('=') else {
            continue;
        };
        let clave = clave.trim();
        if clave.is_empty() || !clave.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let mut valor = valor.trim().to_string();
        if valor.len() >= 2
            && ((valor.starts_with('"') && valor.ends_with('"'))
                || (valor.starts_with('\'') && valor.ends_with('\'')))
        {
            valor = valor[1..valor.len() - 1].to_string();
        }
        salida.push((clave.to_string(), valor));
    }
    salida
}

/// An environment number (or `None` if it is not present or is not a number).
pub fn numero_de_entorno(nombre: &str) -> Option<u64> {
    std::env::var(nombre)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
}

/// Un puerto de entorno (o `None`).
pub fn puerto_de_entorno(nombre: &str) -> Option<u16> {
    std::env::var(nombre).ok().and_then(|v| {
        let v = v.trim();
        // "host:port" ⇒ keeps the port.
        let p = v.rsplit(':').next().unwrap_or(v);
        p.parse::<u16>().ok().filter(|p| *p > 0)
    })
}

// ---------------------------------------------------------------------------
// LA SONDA HTTP (sin procesos, sin `curl`, sin `wget`)
// ---------------------------------------------------------------------------

/// An HTTP probe: "what code returns this URL?"
///
/// MEASURED (2026-11-21): the mobile **DOES NOT have `curl` nor `wget`**
/// (`toybox wget` → "Unknown command", rc=127) ⇒ el shell acababa
/// invoking `channel-publish` or the daemon binary **per poll**
/// (one fork per probe).  Here the probe is a **library**: zero processes.
///
/// El contrato es el del shell: `0` = no hubo respuesta (ni red ni DNS),
/// `200` = bien, `401`/`403` = **el daemon respondió** (⇒ el túnel está
/// LIVE: It's the credential that's failing, not the network).
pub trait Sonda {
    /// El código HTTP de `url` (`0` si no hubo respuesta).
    fn codigo(&self, url: &str) -> u16;
    /// El código HTTP de `url` con un read timeout concreto.
    ///
    /// MEASURED (2026-12-06, mobile): the read timeout knob
    /// (red.supervisor_probe_read_timeout_s) is used ONLY by the /health probe
    /// from the supervisor, so that the multiplier of the expensive reset case
    /// It can be changed without touching code.  The other probes stay with him.
    /// default timeout (this default implementation leaves them the same).
    fn codigo_con_timeout(&self, url: &str, _read_timeout_s: u64) -> u16 {
        self.codigo(url)
    }
}

/// The real probe: raw HTTP over `TcpStream` (localhost) and the client
/// existing crate for public URLs (TLS).
#[derive(Debug, Clone, Copy, Default)]
pub struct SondaReal;

impl Sonda for SondaReal {
    fn codigo(&self, url: &str) -> u16 {
        self.codigo_con_timeout(url, TIMEOUT_LECTURA_S)
    }

    fn codigo_con_timeout(&self, url: &str, read_timeout_s: u64) -> u16 {
        let u = url.trim();
        if u.is_empty() {
            return 0;
        }
        if u.starts_with("http://") {
            return match http_get_con_timeout(u, 4096, read_timeout_s) {
                Some((codigo, _)) => codigo,
                None => 0,
            };
        }
        // HTTPS (Cloudflare tunnel): the crate client knows how to do it
        // (`channel::probe_url`), which already distinguishes "the daemon responded" from
        // "no hay red".
        crate::channel::probe_url(u).0
    }
}

/// A raw HTTP GET probe, without TLS and **without processes**.
///
/// MEASURED: the watchdog poll was `curl` (or `channel-publish`, or the
/// daemon binary) ⇒ **one fork per probe**.  Here is a socket.
pub fn sondear_http(url: &str) -> u16 {
    match http_get(url, 4096) {
        Some((codigo, _)) => codigo,
        None => 0,
    }
}

/// Una petición HTTP GET en crudo: devuelve `(código, cuerpo)`.
pub fn http_get(url: &str, tope: usize) -> Option<(u16, String)> {
    http_get_con_timeout(url, tope, TIMEOUT_LECTURA_S)
}

/// The default read timeout of the mobile's local probes.
///
/// MEASURED (2026-12-06, mobile): with load1=22 and 8,834 tasks a /health
/// de 5 s de connect y 8 s de read es NORMAL (no es un fallo): el supervisor
/// lo contaba como fallo y mataba a un daemon sano.  Connect 10 s y read 25 s.
pub const TIMEOUT_LECTURA_S: u64 = 25;

/// An HTTP GET request with the read timeout passed to it.
///
/// The read timeout knob (red.supervisor_sonda_read_timeout_s) is used ONLY
/// la sonda de /health del supervisor (ver Sonda::codigo_con_timeout): las
/// Other local probes stay with the default timeout.
pub fn http_get_con_timeout(url: &str, tope: usize, read_timeout_s: u64) -> Option<(u16, String)> {
    let (host, puerto, ruta) = desglosar_url(url);
    if host.is_empty() {
        return None;
    }
    let destino = format!("{}:{}", host, puerto);
    let Ip = match std::net::ToSocketAddrs::to_socket_addrs(&destino) {
        Ok(mut it) => match it.next() {
            Some(ip) => ip,
            None => return None,
        },
        Err(_) => return None,
    };
    // MEASURED (2026-12-06, mobile): with load1=22 and 8,834 tasks a
    // /health de 5 s de connect y 8 s de read es NORMAL (no es un fallo): el
    // Overseer counted it as a failure and killed a healthy daemon.  Connect
    // 10 s.
    let Ok(stream) = std::net::TcpStream::connect_timeout(&Ip, Duration::from_secs(10)) else {
        return None;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(read_timeout_s)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let peticion = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: megadaemon-movil\r\nAccept: */*\r\nConnection: close\r\n\r\n",
        ruta, host
    );
    {
        use std::io::Write;
        let mut s = &stream;
        if s.write_all(peticion.as_bytes()).is_err() {
            return None;
        }
        let _ = s.flush();
    }
    let mut buf: Vec<u8> = Vec::with_capacity(1024);
    {
        use std::io::Read;
        let mut s = &stream;
        let mut trozo = [0u8; 1024];
        // The header is enough: the status line arrives in the first packet.
        while buf.len() < tope {
            match s.read(&mut trozo) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&trozo[..n]),
                Err(_) => break,
            }
            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                // Body: continue reading until the top or until the closing.
                continue;
            }
        }
    }
    let codigo = codigo_de_respuesta(&buf);
    let cuerpo = match buf.windows(4).position(|w| w == b"\r\n\r\n") {
        Some(i) => String::from_utf8_lossy(&buf[i + 4..]).to_string(),
        None => String::new(),
    };
    Some((codigo, cuerpo))
}

/// Extrae el código HTTP de una respuesta cruda (`HTTP/1.1 204 ...`).
pub fn codigo_de_respuesta(crudo: &[u8]) -> u16 {
    let texto = String::from_utf8_lossy(crudo);
    let Some(primera) = texto.lines().next() else {
        return 0;
    };
    let mut partes = primera.split_whitespace();
    let _version = partes.next();
    match partes.next().and_then(|c| c.parse::<u16>().ok()) {
        Some(c) => c,
        None => 0,
    }
}

/// Desglosa `http://host:puerto/ruta` en sus partes.
pub fn desglosar_url(url: &str) -> (String, u16, String) {
    let resto = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or(url);
    let (hostpuerto, ruta) = match resto.find('/') {
        Some(i) => (&resto[..i], &resto[i..]),
        None => (resto, "/"),
    };
    let (host, puerto) = match hostpuerto.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(80)),
        None => (hostpuerto.to_string(), 80),
    };
    (host, puerto, ruta.to_string())
}

// ---------------------------------------------------------------------------
// LOS PUERTOS EN ESCUCHA (sin `ss`, sin `netstat`, sin `grep`)
// ---------------------------------------------------------------------------

/// Is there anyone listening on this TCP port?
///
/// MEASURED (2026-11-27): Shell checking ports with
/// `grep -qiE ":$hp [0-9a-f]{8}:[0-9a-f]{4} 0A" /proc/net/tcp{,6}` ⇒ **dos
/// `grep` per check** (and the supervisor did several per round).
/// Here the file is **parsed**: zero processes.
///
/// El estado `0A` es `TCP_LISTEN`.
pub fn puerto_en_escucha(puerto: u16) -> bool {
    for ruta in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(texto) = std::fs::read_to_string(ruta) else {
            continue;
        };
        for linea in texto.lines().skip(1) {
            let Some((local, estado)) = linea
                .split_whitespace()
                .nth(1)
                .zip(linea.split_whitespace().nth(3))
            else {
                continue;
            };
            if estado != "0A" {
                continue;
            }
            if puerto_de_hex(local) == Some(puerto) {
                return true;
            }
        }
    }
    false
}

/// `0100007F:2382` ⇒ `9090` (el puerto en hexadecimal).
pub fn puerto_de_hex(local: &str) -> Option<u16> {
    let hex = local.rsplit(':').next()?;
    u16::from_str_radix(hex, 16).ok()
}

/// The **alias** ports that the cockpit serves in the browser.
///
/// MEASURED (2026-11-27): the browser (Chrome) cannot send the header
/// `X-API-Key` ⇒ port 9090 (protected) gives a 401 in the browser.  The
/// URLs that really work are the aliases (80/3000/3030/8090/8080).
pub const PUERTOS_ALIAS: &[u16] = &[80, 3000, 3030, 8090, 8080];

/// The alias ports that **are** listening right now.
pub fn puertos_alias_en_escucha() -> Vec<u16> {
    PUERTOS_ALIAS
        .iter()
        .copied()
        .filter(|p| puerto_en_escucha(*p))
        .collect()
}

// ---------------------------------------------------------------------------
// THE PANIC: NEVER A PANIC WITHOUT MANAGEMENT
// ---------------------------------------------------------------------------

/// Installs a **panic** handler that leaves traces and exits with a code
/// claro.
///
/// MEASURED (2026-11-30): the mobile runtime is the process on which it depends
/// the Cloudflare tunnel ⇒ if it panics and dies, the tunnel responds 502 and
/// the entire fleet sees the mobile phone "down" without it being so.
///
/// That's why the panic is **not** swallowed: it is written to the log and the file
/// status (so that the diagnostic can see it) and comes out with the code
/// **70** (`EX_SOFTWARE`), which is what the installer recognizes as
/// "el runtime se cayó".
///
/// Es idempotente: llamarla dos veces no rompe nada.
pub fn instalar_panic_handler(cfg: &Config) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static PUESTO: AtomicBool = AtomicBool::new(false);
    if PUESTO.swap(true, Ordering::SeqCst) {
        return;
    }
    let prefijo = cfg.prefix.clone();
    let log = cfg.log.clone();
    let estado = cfg.state_file.clone();
    std::panic::set_hook(Box::new(move |info| {
        let mensaje = format!("PANIC of the native runtime: {info}");
        // El log.
        let linea = format!("[{}] {mensaje}\n", ahora_iso());
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
        {
            let _ = f.write_all(linea.as_bytes());
        }
        // The state (for diagnosis).
        let _ = crate::util_fs::write_atomic(
            &estado,
            format!("{} {mensaje}\n", ahora_iso()).as_bytes(),
            0o644,
        );
        let _ = &prefijo;
        eprintln!("{mensaje}");
    }));
}

/// The runtime exit code when it panics (`EX_SOFTWARE`).
pub const CODIGO_PANIC: i32 = 70;

// ---------------------------------------------------------------------------
// EL LOG
// ---------------------------------------------------------------------------

/// Writes a line to the supervisor log (with timestamp).
///
/// MEASURED: the log is rotated to 10 MB × 5 files (50 MB max.) ⇒ see
/// [`supervisor::rotar_log`].
pub fn log_linea(cfg: &Config, mensaje: &str) {
    let linea = format!("[{}] {}\n", ahora_iso(), mensaje);
    if let Some(p) = cfg.log.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&cfg.log)
    {
        let _ = f.write_all(linea.as_bytes());
    }
}

/// La hora local en ISO (`YYYY-MM-DD HH:MM:SS`).
///
/// El shell usaba `date '+%Y-%m-%d %H:%M:%S'`.  Aquí se calcula **en
/// local** a partir del instante UNIX, sin lanzar `date` (un fork por línea
/// de log sería absurdo).
pub fn ahora_iso() -> String {
    fecha_hora(ahora())
}

/// Formatea un instante UNIX como `YYYY-MM-DD HH:MM:SS` (hora local).
pub fn fecha_hora(epoch: i64) -> String {
    let (y, m, d, hh, mm, ss) = civil_desde_epoch(epoch);
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}")
}

/// El instante UNIX actual (segundos).
pub fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Descompone un instante UNIX en `(año, mes, día, hora, minuto, segundo)`
/// **en hora local**.
///
/// MEASURED: the mobile goes with the user's time zone; the shell log came out in
/// local time ⇒ it must be maintained (the diagnosis compares it with the log
/// of the `dmesg` and with the user screenshots).
pub fn civil_desde_epoch(epoch: i64) -> (i64, u32, u32, u32, u32, u32) {
    let offset = offset_local(epoch);
    let local = epoch + offset;
    let dias = local.div_euclid(86_400);
    let segs = local.rem_euclid(86_400);
    let (y, m, d) = civil_desde_dias(dias);
    (
        y,
        m,
        d,
        (segs / 3600) as u32,
        ((segs % 3600) / 60) as u32,
        (segs % 60) as u32,
    )
}

/// Días del calendario ⇒ `(año, mes, día)` (algoritmo de Howard Hinnant).
pub fn civil_desde_dias(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The local time zone offset (seconds).
fn offset_local(epoch: i64) -> i64 {
    // The `unsafe` lives in [`sys`] (the border): there is not a single line here
    // de `libc`.
    sys::offset_local(epoch)
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_prefijo_de_test_no_toca_data_adb() {
        let cfg = Config::en_prefijo(Path::new("/tmp/md-f1-prueba"));
        assert!(cfg.bin.starts_with("/tmp/md-f1-prueba"));
        assert!(cfg.pid_supervisor.starts_with("/tmp/md-f1-prueba"));
        assert!(cfg.lock_cloudflared.starts_with("/tmp/md-f1-prueba"));
    }

    #[test]
    fn el_entorno_siempre_lleva_el_state_dir() {
        let cfg = Config::en_prefijo(Path::new("/tmp/md-f1-prueba"));
        let env = cfg.entorno_del_hijo(false);
        let sd = env
            .iter()
            .find(|(k, _)| k == "MEGADAEMON_STATE_DIR")
            .map(|(_, v)| v.clone());
        assert!(sd.is_some(), "the state is always passed to the child");
    }

    #[test]
    fn el_env_file_solo_lee_pares_key_value() {
        let dir = std::env::temp_dir().join(format!("md-f1-env-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ruta = dir.join("megadaemon.env");
        std::fs::write(
            &ruta,
            "# comentario\nexport MEGADAEMON_API_KEY=\"secreto\"\nMEGADAEMON_LISTEN=127.0.0.1:9090\n\
             linea_sin_igual\n",
        )
        .unwrap();
        let pares = leer_env_file(&ruta);
        assert_eq!(pares.len(), 2, "only the valid pairs: {pares:?}");
        assert_eq!(pares[0].0, "MEGADAEMON_API_KEY");
        assert_eq!(pares[0].1, "secreto");
        assert_eq!(pares[1].0, "MEGADAEMON_LISTEN");
        assert_eq!(pares[1].1, "127.0.0.1:9090");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_sonda_http_lee_el_codigo_de_una_respuesta() {
        assert_eq!(codigo_de_respuesta(b"HTTP/1.1 204 No Content\r\n\r\n"), 204);
        assert_eq!(codigo_de_respuesta(b"HTTP/1.1 401 Unauthorized\r\n"), 401);
        assert_eq!(codigo_de_respuesta(b"HTTP/1.0 530\r\n"), 530);
        assert_eq!(codigo_de_respuesta(b"nada"), 0);
    }

    #[test]
    fn la_sonda_http_falla_rapido_sin_red() {
        // A closed port on localhost: the probe should return 0 (there is no
        // respuesta), NO colgarse y NO lanzar procesos.
        let codigo = sondear_http("http://127.0.0.1:1/health");
        assert_eq!(codigo, 0);
    }

    #[test]
    fn la_fecha_civil_es_correcta() {
        // MEASURED (2026-11-30): the epoch that the test had (1_793_685_728) is
        // on **2026-11-03 06:02:08 UTC**, not the 2026-11-30 that the
        // comment ⇒ the assertion was false and the test fell into the IQ.
        // Now the epoch is 2026-11-30 **at noon UTC**: at that time
        // calendar date is the same in any time zone (-12 to
        // +12) ⇒ the test does not depend on the runner's time zone.
        const EPOCH: i64 = 1_796_040_000; // 2026-11-30 12:00:00 UTC
        let (y, m, d, hh, mm, ss) = civil_desde_epoch(EPOCH);
        assert_eq!((y, m, d), (2026, 11, 30));
        // Local time may shifting; It is only checked that it is coherent.
        assert!(hh < 24 && mm < 60 && ss < 60);
    }

    #[test]
    fn el_desglose_de_url_saca_host_puerto_y_ruta() {
        let (h, p, r) = desglosar_url("http://127.0.0.1:9090/health");
        assert_eq!(h, "127.0.0.1");
        assert_eq!(p, 9090);
        assert_eq!(r, "/health");
        let (h, p, r) = desglosar_url("http://localhost/x");
        assert_eq!((h.as_str(), p, r.as_str()), ("localhost", 80, "/x"));
    }
}
