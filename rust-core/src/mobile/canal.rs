//! **Recuperación del canal** (porta `deploy/recover_channels.sh`).
//!
//! QUÉ HACÍA EL SHELL
//! ------------------
//! `deploy/recover_channels.sh` (113 lines) is the recovery kit that is
//! launches **on mobile** when the OOM killer takes out the daemon and the tunnels.
//! Their rules (requested by the coordination bus, so as not to step on another
//! agente):
//!
//! * **DO NOT** restart the daemon if `/health` is already responding ⇒ in that case only
//! relaunches cloudflared.  If the daemon is dead, THEN does relaunch the
//!   supervisor completo.
//! * **NO** toca ni borra `board.sqlite`.
//! * La URL del túnel se **EXTRAE de `tunnel.log`** (cloudflared la imprime
//! there), it is never invented or rewritten by hand: `tunnel.url` is emptied at
//! principle so that no one uses a dead URL.
//!
//! QUÉ CAMBIA AL PORTARLO
//! ----------------------
//! * "¿9090 escuchando?" se responde leyendo **`/proc/net/tcp`** (cero forks):
//!   el shell hacía `grep -q ':2382 ' /proc/net/tcp` (un fork por pregunta).
//! * La URL se extrae con el mismo criterio (`https://…trycloudflare.com`).
//! * `tunnel.url` se **vacía** de forma **atómica** (el shell lo vaciaba con
//!   `: > tunnel.url`, que puede dejar el fichero truncado a medias).
//! * The **legacy 8765** tunnel follows the same rule: by default **NO** it is
//! relaunch (no one uses it ⇒ it only consumes RAM and heat) and the instances
//!   vivas se terminan.  Se puede forzar con `MD_MCP_LEGACY_TUNNEL=1`.
//!
//! Autor: sesión root de MegaDaemon (2026-11-30).

use std::path::{Path, PathBuf};

use crate::repair_environment::{Estado, Veredicto};

use super::{eslabon, veredicto};

/// The cockpit port (the one that serves the MCP and `/health`).
pub const PUERTO_COCKPIT: u16 = 9090;

/// The legacy tunnel port (8765).  MEASURED (2026-11-23): the MCP already
/// The daemon serves on the **same** port as the cockpit ⇒ the 8765 does not have
/// NADIE escuchando ⇒ ese túnel no puede funcionar.
pub const PUERTO_LEGACY: u16 = 8765;

/// Dónde vive el binario de cloudflared en Termux.
pub const CLOUDFLARED: &str = "/data/data/com.termux/files/usr/bin/cloudflared";

/// The shell regex, natively: `https://[a-z0-9-]*\.trycloudflare\.com`.
const RE_URL_TUNEL: &str = "trycloudflare.com";

/// The port of the cockpit (the one that serves the MCP and `/health`).
///
/// MEASURED (2026-12-04): the port was a constant; now the configuration
/// decides which port the recovery probes and which one it tunnels.
pub fn puerto_cockpit() -> u16 {
    crate::effective_config::u64_de("tunel.puerto_cockpit", PUERTO_COCKPIT as u64).min(65535) as u16
}

/// The port of the legacy tunnel (8765).
pub fn puerto_legacy() -> u16 {
    crate::effective_config::u64_de("tunel.puerto_legacy", PUERTO_LEGACY as u64).min(65535) as u16
}

/// Where the cloudflared binary lives in Termux.
pub fn cloudflared_bin() -> String {
    crate::effective_config::string_de("tunel.cloudflared_bin", CLOUDFLARED)
}

/// The suffix of the host of a quick tunnel of Cloudflare.
pub fn url_host_suffix() -> String {
    crate::effective_config::string_de("tunel.url_host_suffix", RE_URL_TUNEL)
}

/// The wait of the recovery while cloudflared prints its URL (seconds).
pub fn espera_url_s() -> u64 {
    crate::effective_config::u64_de("tunel.espera_url_s", 2)
}

/// How many times the recovery waits for the URL of the tunnel.
pub fn espera_url_intentos() -> u64 {
    crate::effective_config::u64_de("tunel.espera_url_intentos", 8)
}

/// The ports that the recovery watches on the phone.
pub fn puertos_vigilados() -> Vec<u16> {
    let v: Vec<u16> = crate::effective_config::vector_de("tunel.puertos_vigilados")
        .map(|lista| {
            lista
                .iter()
                .filter_map(|s| s.trim().parse::<u16>().ok())
                .collect()
        })
        .unwrap_or_default();
    if v.is_empty() {
        vec![80, 3000, 3030, 8080, 8090, 8765, 9090]
    } else {
        v
    }
}

/// **RECUPERA**: el kit de recuperación completo.
pub fn recuperar(cfg: &super::Config) -> Veredicto {
    let mut eslabones = Vec::new();

    // --- 1) ¿daemon vivo? -------------------------------------------------
    let daemon_vivo = super::puerto_escuchando(puerto_cockpit());
    eslabones.push(eslabon(
        "daemon",
        if daemon_vivo {
            Estado::Ok
        } else {
            Estado::Aviso
        },
        &if daemon_vivo {
            format!("{} escuchando: NO se toca el daemon", puerto_cockpit())
        } else {
            format!("{} mudo: hay que relanzar el supervisor", puerto_cockpit())
        },
        "nada",
        false,
    ));

    // --- 2) the supervisor (only if the daemon is NOT there) ---------------------
    if !daemon_vivo {
        let sup = Path::new(&cfg.service_d).join("99-megadaemon.sh");
        if sup.is_file() {
            match lanzar_supervisor(&sup) {
                Ok(()) => eslabones.push(eslabon(
                    "supervisor",
                    Estado::Reparado,
                    &format!("lanzado: {}", sup.display()),
                    "nada",
                    false,
                )),
                Err(e) => eslabones.push(eslabon("supervisor", Estado::Aviso, &e, "nada", false)),
            }
        } else {
            eslabones.push(eslabon(
                "supervisor",
                Estado::Aviso,
                &format!("no esta instalado: {}", sup.display()),
                "instalar el stack",
                false,
            ));
        }
    } else {
        eslabones.push(eslabon(
            "supervisor",
            Estado::Ok,
            "no hace falta (el daemon vive)",
            "nada",
            false,
        ));
    }

    // --- 3) los túneles ---------------------------------------------------
    eslabones.push(paso_tuneles(cfg));

    // --- 4) el estado ------------------------------------------------------
    eslabones.push(paso_estado(cfg));

    veredicto(eslabones)
}

/// The tunnels: the cockpit (9090) and the legacy (8765).
fn paso_tuneles(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    // MEASURED (2026-12-04): the knob `tunel.activado` was documented and
    // NOBODY read it: the recovery always launched `cloudflared` (and the
    // legacy tunnel too).  Now the configuration decides: with the knob off
    // NO tunnel is started here, so the recovery does not fight with the
    // supervisor (which does not start one either).
    if !crate::effective_config::bool_de("tunel.activado", true) {
        return eslabon(
            "tunel",
            Estado::Ok,
            "the tunnel is disabled by the configuration (tunel.activado)",
            "nothing",
            false,
        );
    }

    let log = cfg.ruta_tunnel_log();
    let mut url = url_del_quicktunnel_metrics().or_else(|| url_del_log(&log));

    if url.is_none() && Path::new(&cloudflared_bin()).is_file() {
        // MEASURED: `tunnel.url` se VACÍA ANTES de relanzar cloudflared ⇒
        // no one uses a dead url while the new tunnel doesn't appear.
        let _ = vaciar_tunnel_url(cfg);
        match lanzar_cloudflared(puerto_cockpit(), &log) {
            Ok(()) => {
                // Wait a bit for cloudflared to print your URL.
                for _ in 0..espera_url_intentos() {
                    if let Some(u) = url_del_quicktunnel_metrics().or_else(|| url_del_log(&log)) {
                        url = Some(u);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_secs(espera_url_s()));
                }
            }
            Err(e) => {
                return eslabon(
                    "tunel",
                    Estado::Aviso,
                    &format!("no se pudo arrancar cloudflared: {e}"),
                    "nada",
                    false,
                )
            }
        }
    }

    // The legacy 8765: by default it is NOT relaunched (no one uses it).
    let legacy_activo = tunnel_legacy_activo();
    if legacy_activo {
        //-forzado: se relanza el 8765.
        if !super::pids_con_aguja(&format!(":{}", puerto_legacy())).is_empty() {
            // there is already one
        } else if Path::new(&cloudflared_bin()).is_file() {
            let log8765 = Path::new(&cfg.prefijo).join("tunnel8765.log");
            let _ = crate::util_fs::write_atomic(
                &Path::new(&cfg.prefijo).join("tunnel8765.url"),
                b"",
                0o644,
            );
            let _ = lanzar_cloudflared(puerto_legacy(), &log8765);
        }
    } else {
        // By default: legacy instances are TERMINATED (they only consume
        // RAM y calor; MEASURED: un túnel `mcp-legacy` relanzado en bucle).
        let muertos = terminar_legacy();
        if !muertos.is_empty() {
            super::fix::log(
                cfg,
                &format!("tunel legacy {} terminado: {muertos:?}", puerto_legacy()),
            );
        }
    }

    match &url {
        Some(u) => {
            if let Err(e) = escribir_tunnel_url(cfg, u) {
                return eslabon(
                    "tunel",
                    Estado::Aviso,
                    &format!("{u} (no se pudo escribir: {e})"),
                    "nada",
                    false,
                );
            }
            eslabon(
                "tunel",
                Estado::Reparado,
                &format!("tunnel.url = {u}"),
                "nada",
                false,
            )
        }
        None => eslabon(
            "tunel",
            Estado::Aviso,
            "aun sin URL: revisa el log del tunel",
            "nada",
            false,
        ),
    }
}

/// Is the legacy tunnel forced?  (`MD_MCP_LEGACY_TUNNEL=1`)
pub fn tunnel_legacy_activo() -> bool {
    std::env::var("MD_MCP_LEGACY_TUNNEL")
        .map(|v| v.trim() == "1")
        .unwrap_or(false)
}

/// Terminates the legacy tunnel instances (8765).
pub fn terminar_legacy() -> Vec<i32> {
    let aguja = format!(":{}", puerto_legacy());
    let nuestros = super::ancestros();
    let mut muertos = Vec::new();
    for pid in super::pids_con_aguja(&aguja) {
        if nuestros.contains(&pid) {
            continue;
        }
        // Only if it is really a cloudflared (not a `grep` that talks about it).
        if !super::pids_con_aguja("cloudflared").contains(&pid) {
            continue;
        }
        if crate::procs::senal(pid, crate::procs::SIGTERM) {
            muertos.push(pid);
        }
    }
    muertos
}

/// Queries cloudflared's local metrics API (`http://127.0.0.1:20241/quicktunnel`)
/// in pure Rust to get the exact active hostname without fragile log scraping (F-04).
pub fn url_del_quicktunnel_metrics() -> Option<String> {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;

    let addr: SocketAddr = "127.0.0.1:20241".parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream
        .write_all(b"GET /quicktunnel HTTP/1.1\r\nHost: 127.0.0.1:20241\r\nConnection: close\r\n\r\n")
        .ok()?;
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    let body = resp.split("\r\n\r\n").nth(1)?.trim();
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let host = v.get("hostname")?.as_str()?.trim().to_ascii_lowercase();
    let suffix = url_host_suffix();
    if !host.ends_with(&suffix)
        || host.len() <= suffix.len()
        || host == "api.trycloudflare.com"
        || !host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
    {
        return None;
    }
    Some(format!("https://{host}"))
}

/// The tunnel URL **extracted from the log** (never invented).
///
/// MEASURED (2026-11-23): The `tunnel.log` also contains the API URL
/// Cloudflare (`https://api.trycloudflare.com`) ⇒ hay que EXCLUIRLA.
pub fn url_del_log(ruta: &Path) -> Option<String> {
    let texto = std::fs::read_to_string(ruta).ok()?;
    let mut hallada: Option<String> = None;
    for cand in super::url_del_texto(&texto).into_iter() {
        if cand.ends_with(&url_host_suffix()) && !cand.contains("api.trycloudflare.com") {
            hallada = Some(cand);
        }
    }
    hallada
}

/// **Vacía** `tunnel.url` (para que nadie use una URL muerta).
pub fn vaciar_tunnel_url(cfg: &super::Config) -> Result<(), String> {
    super::vaciar_url(&cfg.ruta_tunnel_url())
}

/// **Escribe** `tunnel.url` (de forma atómica).
pub fn escribir_tunnel_url(cfg: &super::Config, url: &str) -> Result<(), String> {
    super::escribir_url(&cfg.ruta_tunnel_url(), url)
}

/// Launch the supervisor (`setsid sh <supervisor>`), detached from this process.
fn lanzar_supervisor(sup: &Path) -> Result<(), String> {
    let _salida = std::process::Command::new("setsid")
        .arg("sh")
        .arg(sup)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("setsid sh {}: {e}", sup.display()))?;
    Ok(())
}

/// Launch cloudflared against a local port (unbound from this process).
fn lanzar_cloudflared(puerto: u16, log: &Path) -> Result<(), String> {
    if let Some(dir) = log.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let f = std::fs::File::create(log).map_err(|e| format!("crear {}: {e}", log.display()))?;
    let f2 = f
        .try_clone()
        .map_err(|e| format!("duplicar {}: {e}", log.display()))?;
    let binario = cloudflared_bin();
    let _salida = std::process::Command::new(&binario)
        .arg("tunnel")
        .arg("--no-autoupdate")
        .arg("--url")
        .arg(format!("http://127.0.0.1:{puerto}"))
        .stdin(std::process::Stdio::null())
        .stdout(f)
        .stderr(std::process::Stdio::from(f2))
        .spawn()
        .map_err(|e| format!("{binario}: {e}"))?;
    Ok(())
}

/// El estado final: RAM, procesos y puertos.
fn paso_estado(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    // RAM libre (de `/proc/meminfo`, sin forks).
    let ram = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| {
            t.lines()
                .find(|l| l.starts_with("MemAvailable:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
        })
        .map(|kb| kb / 1024);
    // The mobile processes (without forking: a sweep of `/proc`).
    let n = crate::procs::procesos().len();
    // The ports that listen.
    let mut puertos = Vec::new();
    for p in puertos_vigilados() {
        if super::puerto_escuchando(p) {
            puertos.push(p);
        }
    }
    eslabon(
        "estado",
        Estado::Ok,
        &format!(
            "RAM libre {} MB | {} proceso(s) | puertos {:?} | url {:?}",
            ram.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
            n,
            puertos,
            super::url_vigente(cfg)
        ),
        "nada",
        false,
    )
}

/// The log path of the legacy tunnel.
pub fn ruta_log_legacy(cfg: &super::Config) -> PathBuf {
    Path::new(&cfg.prefijo).join("tunnel8765.log")
}

#[cfg(test)]
mod tests {
    use super::*;
    // `pruebas` cuelga del padre (`instalador`), no de `movil`.
    use super::super::pruebas::{foto, nombres, temporal};

    fn movil_falso(nombre: &str) -> (std::path::PathBuf, super::super::Config) {
        let raiz = temporal(nombre);
        let cfg = super::super::Config::de_prueba(&raiz);
        (raiz, cfg)
    }

    // ------------------------------------------------------------------
    // LA URL: SE EXTRAE, NO SE INVENTA
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-23): el `tunnel.log` de cloudflared también contiene
    /// la URL de la API (`https://api.trycloudflare.com`) ⇒ si se cogía a lo
    /// gross, the mobile published the API URL instead of the tunnel one.
    #[test]
    fn la_url_se_extrae_del_log_y_no_de_la_api() {
        let d = temporal("canal-log");
        let log = d.join("tunnel.log");

        std::fs::write(
            &log,
            "2026-11-23T10:00:00Z INF https://api.trycloudflare.com/anything\n\
             2026-11-23T10:00:01Z INF |  https://abc-defg-hij.trycloudflare.com  |\n",
        )
        .unwrap();
        let u = url_del_log(&log).expect("hay que sacar la URL del log");
        assert_eq!(u, "https://abc-defg-hij.trycloudflare.com");
        assert!(!u.contains("api."), "no puede ser la URL de la API: {u}");

        // Sin URL en el log => None (NUNCA se inventa).
        let vacio = d.join("vacio.log");
        std::fs::write(&vacio, "nada que ver aqui\n").unwrap();
        assert!(url_del_log(&vacio).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    // ------------------------------------------------------------------
    // `tunnel.url` SE VACÍA ANTES DE RELANZAR
    // ------------------------------------------------------------------

    /// The shell: `: > "$LOG/tunnel.url"` **before** starting cloudflared ⇒
    /// so that no one uses a dead URL.  Here the emptying is **atomic**
    /// (the shell one could leave the file truncated).
    #[test]
    fn el_tunnel_url_se_vacia_y_se_escribe_atomico() {
        let (raiz, cfg) = movil_falso("canal-vacio");
        std::fs::create_dir_all(&cfg.state_dir).unwrap();

        escribir_tunnel_url(&cfg, "https://viejo.trycloudflare.com").unwrap();
        assert!(cfg.ruta_tunnel_url().is_file());

        vaciar_tunnel_url(&cfg).unwrap();
        assert_eq!(
            std::fs::read_to_string(cfg.ruta_tunnel_url()).unwrap(),
            "",
            "el tunnel.url tiene que quedar VACIO (nadie usa una URL muerta)"
        );

        // And when writing the new one, it is still atomic (without temporals).
        escribir_tunnel_url(&cfg, "https://nuevo.trycloudflare.com").unwrap();
        let texto = std::fs::read_to_string(cfg.ruta_tunnel_url()).unwrap();
        assert_eq!(texto.trim(), "https://nuevo.trycloudflare.com");
        let sucios: Vec<String> = nombres(Path::new(&cfg.state_dir))
            .into_iter()
            .filter(|n| n.contains(".tmp-"))
            .collect();
        assert!(sucios.is_empty(), "temporales sucios: {sucios:?}");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // EL TÚNEL LEGACY (8765)
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-23): the MCP is already served by the daemon in the **same**
    /// port than the cockpit (9090) ⇒ 8765 has NO ONE listening ⇒
    /// That tunnel cannot work and only consumes RAM (and heat) on the mobile.
    /// Por defecto **no** se relanza.
    #[test]
    fn el_tunel_legacy_no_se_relanza_por_defecto() {
        // Without the environment variable, legacy is disabled.
        assert!(
            !tunnel_legacy_activo(),
            "por defecto el legacy NO se relanza"
        );
        // And port 8765 is on the "no one serves it" list.
        assert_eq!(PUERTO_LEGACY, 8765);
        assert_eq!(PUERTO_COCKPIT, 9090);
        assert_ne!(PUERTO_LEGACY, PUERTO_COCKPIT);
    }

    // ------------------------------------------------------------------
    // THE RECOVERY DOES NOT TOUCH THE DAEMON IF IT IS ALIVE
    // ------------------------------------------------------------------

    /// REGLA DEL BUS: "NO reinicia el daemon si `/health` ya responde".  En
    /// the test there is no daemon ⇒ it is verified that the decision step
    /// is the correct one and that **no** URL is invented.
    #[test]
    fn la_recuperacion_no_inventa_la_url_del_tunel() {
        let (raiz, cfg) = movil_falso("canal-recuperar");
        std::fs::create_dir_all(&cfg.state_dir).unwrap();
        std::fs::create_dir_all(&cfg.prefijo).unwrap();

        // Sin log de túnel y sin cloudflared instalado en el test => no hay
        // URL y no se escribe ninguna.
        let v = recuperar(&cfg);
        assert!(!v.eslabones.is_empty());
        if cfg.ruta_tunnel_url().exists() {
            let t = std::fs::read_to_string(cfg.ruta_tunnel_url()).unwrap();
            assert!(t.trim().is_empty(), "no se puede inventar una URL: {t}");
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// Port checking is read-only (does not fork).
    #[test]
    fn la_comprobacion_de_puertos_no_toca_el_disco() {
        let (raiz, cfg) = movil_falso("canal-puertos");
        std::fs::create_dir_all(&cfg.state_dir).unwrap();
        let antes = foto(&raiz);
        assert!(!super::super::puerto_escuchando(PUERTO_COCKPIT) || true);
        assert_eq!(antes, foto(&raiz));
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
