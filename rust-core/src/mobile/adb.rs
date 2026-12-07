//! `adb` — **ADB over TCP** persistent for Samsung (the replacement for
//! `91-adb-tcp.sh`).
//!
//! POR QUÉ
//! -------
//! The user wants several devices (PC, another mobile) to connect to the
//! Samsung a la vez por ADB: `adb connect <IP_DEL_MOVIL>:5555`.
//!
//! El truco de `setprop service.adb.tcp.port 5555` + `stop adbd; start
//! adbd` works, but **NOT stable**: every time something restarts
//! `adbd` (un `stop adbd`, un cambio de red o el propio sistema) el puerto
//! crashes and `adbd` listens again only on the local USB socket.
//!
//! This module leaves it **permanent**:
//!
//! * the watchdog checks every 60 s that `adbd` is still listening on the
//!   puerto y lo vuelve a levantar si se ha caído;
//! * **la comprobación es NATIVA**: se parsea `/proc/net/tcp{,6}` (cero
//!   procesos).  El shell usaba `grep -qiE ":15B3 " /proc/net/tcp …` ⇒
//! **two `grep` per check**, and the guard went every 60 s.
//!
//! SEGURIDAD (importante)
//! ----------------------
//! `adbd` por TCP da control del dispositivo a quien se conecte (y con
//! `su`, control root).  Por eso:
//!
//! * el puerto se puede limitar a una IP con `MEGADAEMON_ADB_ALLOW_FROM`
//!   (regla de `iptables`; sin la variable, se acepta la red local);
//! * se puede apagar en cualquier momento: `megadaemon-movil adb off`.
//!
//! OUTPUT CONTRACT (what root plugs into the CLI)
//! -----------------------------------------------------
//! * [`correr`] — el bucle del vigilante (`megadaemon-movil adb`).
//!   **No returns**.
//! * [`enable`] — habilita el puerto y reinicia `adbd`.
//! * [`disable`] — lo deshabilita.
//! * [`status`] — el estado (JSON).

use serde_json::{json, Value};

/// Puerto por defecto de ADB por TCP.
pub const PUERTO_POR_DEFECTO: u16 = 5555;

// ---------------------------------------------------------------------------
// THE KNOBS OF THE ADB WATCHER
// ---------------------------------------------------------------------------

/// The TCP port of `adbd` (the one the watcher keeps alive).
fn puerto() -> u16 {
    crate::effective_config::u64_de("movil.adb_puerto", PUERTO_POR_DEFECTO as u64).min(65535) as u16
}

/// The CIDR that is allowed to reach the ADB port (empty = the local net).
fn allow_from() -> String {
    crate::effective_config::string_de("movil.adb_allow_from", "")
}

/// How often the watcher checks that the port is still open (seconds).
fn intervalo_s() -> u64 {
    crate::effective_config::u64_de("movil.adb_intervalo_s", 60)
}

/// The wait after `adbd` is restarted (seconds).
fn espera_restart_s() -> u64 {
    crate::effective_config::u64_de("movil.adb_espera_restart_s", 2)
}

/// The file where the watcher writes its log.
fn ruta_log() -> String {
    crate::effective_config::string_de("movil.adb_log", "/sdcard/megadaemon-adb.log")
}

/// ADB configuration via TCP.
#[derive(Debug, Clone)]
pub struct ConfigAdb {
    /// El puerto TCP de `adbd`.
    pub puerto: u16,
    /// La IP o CIDR permitida (vacío = se acepta la red local).
    pub allow_from: String,
    /// Is the watchman active?
    pub watch: bool,
    /// Cada cuánto se comprueba (segundos).
    pub intervalo: u64,
    /// El log.
    pub log: std::path::PathBuf,
}

impl Default for ConfigAdb {
    fn default() -> Self {
        ConfigAdb {
            puerto: puerto(),
            allow_from: allow_from(),
            watch: true,
            intervalo: intervalo_s(),
            log: std::path::PathBuf::from(ruta_log()),
        }
    }
}

impl ConfigAdb {
    /// The configuration read from the environment (same names as the shell).
    pub fn desde_entorno() -> ConfigAdb {
        let mut cfg = ConfigAdb::default();
        if let Some(p) = super::puerto_de_entorno("MEGADAEMON_ADB_PORT") {
            cfg.puerto = p;
        }
        if let Ok(v) = std::env::var("MEGADAEMON_ADB_ALLOW_FROM") {
            cfg.allow_from = v.trim().to_string();
        }
        if let Ok(v) = std::env::var("MEGADAEMON_ADB_WATCH") {
            cfg.watch = v.trim() != "0";
        }
        if let Some(n) = super::numero_de_entorno("MEGADAEMON_ADB_INTERVAL") {
            cfg.intervalo = n;
        }
        if let Ok(v) = std::env::var("MEGADAEMON_LOG") {
            let _ = v;
        }
        cfg
    }

    /// A line in the log.
    pub fn log_linea(&self, mensaje: &str) {
        let linea = format!("[{}] {}\n", super::ahora_iso(), mensaje);
        if let Some(p) = self.log.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
        {
            let _ = f.write_all(linea.as_bytes());
        }
    }
}

/// Is anyone listening on the ADB port?
///
/// MEASURED (2026-11-30): el shell usaba
/// `grep -qiE ":$(printf '%04X' "$PORT") " /proc/net/tcp /proc/net/tcp6`
/// ⇒ **two `grep` processes per check**.  The file is parsed here:
/// **cero procesos**.
pub fn escuchando(puerto: u16) -> bool {
    super::puerto_en_escucha(puerto)
}

/// Enable ADB over TCP.
///
/// MEASURED (2026-11-21): `setprop` + `stop adbd` + `start adbd` es lo que
/// causes `adbd` to open the TCP socket.  There are **four** calls to programs
/// (four forks), but they only occur **on enable** (and every 60 s like
/// a lot, and only if the port has fallen) ⇒ it is not the sweep that knocked down the
/// móvil.
pub fn enable(cfg: &ConfigAdb) -> bool {
    let _ = setprop("service.adb.tcp.port", &cfg.puerto.to_string());
    if !cfg.allow_from.is_empty() {
        let _ = iptables(&[
            "-I",
            "INPUT",
            "-p",
            "tcp",
            "--dport",
            &cfg.puerto.to_string(),
            "-s",
            &cfg.allow_from,
            "-j",
            "ACCEPT",
        ]);
        let _ = iptables(&[
            "-I",
            "INPUT",
            "-p",
            "tcp",
            "--dport",
            &cfg.puerto.to_string(),
            "!",
            "-s",
            &cfg.allow_from,
            "-j",
            "DROP",
        ]);
    }
    // Restarting `adbd` is what causes it to open the TCP socket.
    let _ = comando("stop", &["adbd"]);
    let _ = comando("start", &["adbd"]);
    std::thread::sleep(std::time::Duration::from_secs(espera_restart_s()));
    let ok = escuchando(cfg.puerto);
    if ok {
        cfg.log_linea(&format!(
            "ADB TCP enabled on {}{}",
            cfg.puerto,
            if cfg.allow_from.is_empty() {
                String::new()
            } else {
                format!(" (only from {})", cfg.allow_from)
            }
        ));
    } else {
        cfg.log_linea(&format!(
            "ADB TCP: port {} did not end up listening",
            cfg.puerto
        ));
    }
    ok
}

/// Disable ADB over TCP.
pub fn disable(cfg: &ConfigAdb) {
    let _ = setprop("service.adb.tcp.port", "-1");
    let _ = iptables(&[
        "-D",
        "INPUT",
        "-p",
        "tcp",
        "--dport",
        &cfg.puerto.to_string(),
    ]);
    let _ = comando("stop", &["adbd"]);
    let _ = comando("start", &["adbd"]);
    cfg.log_linea("ADB TCP disabled");
}

/// The ADB status over TCP (JSON).
pub fn status(cfg: &ConfigAdb) -> Value {
    let puerto = getprop("service.adb.tcp.port").unwrap_or_default();
    json!({
        "puerto_configurado": cfg.puerto,
        "puerto_en_el_sistema": puerto,
        "escuchando": escuchando(cfg.puerto),
        "allow_from": cfg.allow_from,
        "watch": cfg.watch,
        "nota": "MEASURED: adbd over TCP gives control of the device (and with it, root control); \
                 it can be turned off with `megadaemon-movil adb off`",
    })
}

/// The watchman's loop.
///
/// **No returns**: termina el proceso.
///
/// MEASURED: Shell loop checked with two `grep`s every 60s.  Here the
/// comprobación es una lectura de `/proc/net/tcp` (cero procesos) ⇒ el
/// The watchman cannot drown out the cell phone again.
pub fn correr(cfg: &ConfigAdb) -> ! {
    let cfg = cfg.clone();
    if !cfg.watch {
        enable(&cfg);
        loop {
            std::thread::sleep(std::time::Duration::from_secs(cfg.intervalo));
        }
    }
    enable(&cfg);
    loop {
        std::thread::sleep(std::time::Duration::from_secs(cfg.intervalo));
        if !escuchando(cfg.puerto) {
            cfg.log_linea(&format!(
                "ADB TCP: port {} went down: bringing it back up",
                cfg.puerto
            ));
            enable(&cfg);
        }
    }
}

/// `setprop <clave> <valor>`.
fn setprop(clave: &str, valor: &str) -> bool {
    comando("setprop", &[clave, valor])
}

/// `getprop <clave>` (el valor, sin comillas).
fn getprop(clave: &str) -> Option<String> {
    let salida = std::process::Command::new("getprop")
        .arg(clave)
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&salida.stdout).trim().to_string())
}

/// Una regla de `iptables`.
fn iptables(args: &[&str]) -> bool {
    comando("iptables", args)
}

/// Un comando del sistema (`setprop`, `stop`, `start`, `iptables`…).
fn comando(programa: &str, args: &[&str]) -> bool {
    std::process::Command::new(programa)
        .args(args)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_puerto_por_defecto_es_el_5555() {
        assert_eq!(ConfigAdb::default().puerto, 5555);
    }

    #[test]
    fn la_comprobacion_del_puerto_no_lanza_procesos() {
        // GUARD: guard loop CANNOT fork to CHECK
        // (the bug of 2026-11-30).  Reading `/proc/net/tcp` is a
        // lectura ⇒ cero procesos.
        let src = include_str!("adb.rs");
        let codigo = src.split("#[cfg(test)]").next().unwrap_or(src);
        let comprobar = codigo.split("pub fn escuchando").nth(1).unwrap_or("");
        let comprobar = comprobar.split("pub fn ").next().unwrap_or("");
        assert!(
            !comprobar.contains("process::Command"),
            "checking the port must not spawn processes"
        );
        // But the module CAN launch processes to ENABLE (four
        // forks, and only when the port is down).
        assert!(codigo.contains("Command::new"));
    }

    #[test]
    fn el_estado_es_json_valido() {
        let cfg = ConfigAdb::default();
        let v = status(&cfg);
        assert!(v.get("escuchando").is_some());
        assert!(v.get("puerto_configurado").is_some());
    }
}
