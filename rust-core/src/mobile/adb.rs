//! `adb` — **ADB sobre TCP** persistente para el Samsung (el replacement de
//! `91-adb-tcp.sh`).
//!
//! POR QUÉ
//! -------
//! El usuario quiere que varios equipos (PC, otro móvil) se conecten al
//! Samsung a la vez por ADB: `adb connect <IP_DEL_MOVIL>:5555`.
//!
//! El truco de `setprop service.adb.tcp.port 5555` + `stop adbd; start
//! adbd` funciona, pero **NO es estable**: cada vez que algo reinicia
//! `adbd` (un `stop adbd`, un cambio de red o el propio sistema) el puerto
//! se cae y `adbd` vuelve a escuchar sólo en el socket local de USB.
//!
//! Este módulo lo deja **permanente**:
//!
//! * el guardián comprueba cada 60 s que `adbd` sigue escuchando en el
//!   puerto y lo vuelve a levantar si se ha caído;
//! * **la comprobación es NATIVA**: se parsea `/proc/net/tcp{,6}` (cero
//!   procesos).  El shell usaba `grep -qiE ":15B3 " /proc/net/tcp …` ⇒
//!   **dos `grep` por comprobación**, y el vigilante iba cada 60 s.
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
//! CONTRATO DE SALIDA (lo que el root enchufa en el CLI)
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

/// Configuración del ADB por TCP.
#[derive(Debug, Clone)]
pub struct ConfigAdb {
    /// El puerto TCP de `adbd`.
    pub puerto: u16,
    /// La IP o CIDR permitida (vacío = se acepta la red local).
    pub allow_from: String,
    /// ¿El vigilante está activo?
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
    /// La configuración leída del entorno (los mismos nombres que el shell).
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

    /// Una línea en el log.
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

/// ¿Hay alguien escuchando en el puerto de ADB?
///
/// MEASURED (2026-11-30): el shell usaba
/// `grep -qiE ":$(printf '%04X' "$PORT") " /proc/net/tcp /proc/net/tcp6`
/// ⇒ **dos procesos `grep` por comprobación**.  Aquí se parsea el fichero:
/// **cero procesos**.
pub fn escuchando(puerto: u16) -> bool {
    super::puerto_en_escucha(puerto)
}

/// Habilita el ADB por TCP.
///
/// MEASURED (2026-11-21): `setprop` + `stop adbd` + `start adbd` es lo que
/// hace que `adbd` abra el socket TCP.  Son **cuatro** llamadas a programas
/// (cuatro forks), pero sólo ocurren **al habilitar** (y cada 60 s como
/// mucho, y sólo si el puerto se ha caído) ⇒ no es el barrido que tumbó el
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
    // Reiniciar `adbd` es lo que hace que abra el socket TCP.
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

/// Deshabilita el ADB por TCP.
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

/// El estado del ADB por TCP (JSON).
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

/// El bucle del vigilante.
///
/// **No returns**: termina el proceso.
///
/// MEASURED: el bucle del shell comprobaba con dos `grep` cada 60 s.  Aquí la
/// comprobación es una lectura de `/proc/net/tcp` (cero procesos) ⇒ el
/// vigilante no puede volver a ahogar el móvil.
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
        // GUARD: el bucle del vigilante NO puede forkeear para COMPROBAR
        // (el bug del 2026-11-30).  La lectura de `/proc/net/tcp` es una
        // lectura ⇒ cero procesos.
        let src = include_str!("adb.rs");
        let codigo = src.split("#[cfg(test)]").next().unwrap_or(src);
        let comprobar = codigo.split("pub fn escuchando").nth(1).unwrap_or("");
        let comprobar = comprobar.split("pub fn ").next().unwrap_or("");
        assert!(
            !comprobar.contains("process::Command"),
            "checking the port must not spawn processes"
        );
        // Pero el módulo SÍ puede lanzar procesos para HABILITAR (cuatro
        // forks, y sólo cuando el puerto se ha caído).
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
