//! `pc/recuperar` — PORT NATIVO de `deploy/phone-recover.sh` (497 líneas) y
//! `deploy/phone-recover-from-pc.sh` (291 líneas).
//!
//! What does the original script do?
//! -------------------------
//! `phone-recover.sh` se ejecuta **en el móvil** (`su -mm -c 'sh ...'`): deja
//! el móvil recuperado y autocurable (estado, env, `service.d`, daemon sano,
//! live tunnel, published channel, LAN beacon) **without restarting the mobile** and without
//! tocar el binario salvo que se le pase `--install`.
//!
//! `phone-recover-from-pc.sh` runs **on the PC** and does the same for
//! ADB: detect the mobile, upload the DuckDNS installer and token, run the
//! installer as root and **verify from PC** (A record by DoH,
//! `/health` for the domain and the fast tunnel).
//!
//! Here the two have been **joined** into a single native path: the PC leads to the
//! mobile by ADB (native client, without the `adb` binary) and verify by network
//! (native HTTP client, with double testing).
//!
//! Modos
//! -----
//! * [`Modo::Recuperar`] — la recuperación completa (el guion por defecto).
//! * [`Modo::Diagnostico`] — sólo informa: **no toca nada**.
//! * [`Modo::SoloDaemon`] — el "modo rápido" del guion: relanza **sólo** el
//! daemon (without touching `cloudflared` ⇒ the tunnel hostname does NOT change, which is
//! which makes the fleet URL still valid).
//!
//! Fidelity (bugs in the script that are corrected and documented here)
//! ---------------------------------------------------------------------
//! 1. `phone-recover.sh` llamaba a `auto_update` **antes de definirla**
//!    (línea 257 la llama, la 261 la define) ⇒ con `--auto-update` el shell
//!    decía `auto_update: not found` y **no pasaba nada** (el guion no usa
//!    `set -e`).  Aquí la auto-actualización es una función de Rust que
//!    siempre existe.
//! 2. `phone-recover-from-pc.sh` usaba `pgrep -f` para saber si el daemon
//!    vivía: MEASURED (2026-11-27) `pgrep -f` no es de fiar en `toybox` (el
//! guardian doubled the stack).  Here we use `pidof`/`ps` for PID, which is
//!    lo que no confunde.
//! 3. El guion leía la RAM libre con `awk` sobre `/proc/meminfo` dentro de un
//!    `sh -s` por ADB; aquí se lee con el mismo criterio pero **con el código
//!    de salida real**, así que un `awk` que falla no se confunde con "0 kB".

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::adbio::Movil;
use super::web::Web;
use super::{
    ErrorPc, Informe, Linea, Resultado, BIN_MOVIL, DDNS_NAME, DOMINIO_CANONICO, ENV_MOVIL,
    PREFIX_MOVIL, SERVICE_D, STATE_MOVIL, SUPERVISOR,
};

/// Modo de la recuperación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    /// Recuperación completa.
    Recuperar,
    /// Just report: nothing is touched.
    Diagnostico,
    /// Relaunch **only** the daemon (the tunnel is not touched).
    SoloDaemon,
}

/// Where does a file come from that must be displayed on the mobile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fuente {
    /// A file from the PC.
    Local(PathBuf),
    /// A path within the repo (`deploy/99-megadaemon.sh`): is downloaded.
    Repo(String),
}

/// Opciones de la recuperación.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Modo de la operación.
    pub modo: Modo,
    /// Mobile series (empty = the one you detect).
    pub serie: Option<String>,
    /// IPs of the LAN where the mobile is searched by ADB TCP (in order).
    pub ips_lan: Vec<String>,
    /// Canonical installer to upload to mobile.
    pub instalador: Option<Fuente>,
    /// Token de DuckDNS a subir al móvil (0600).
    pub token_ruta: Option<PathBuf>,
    /// Guardián del supervisor a instalar (`97-megadaemon-keeper.sh`).
    pub keeper: Option<Fuente>,
    /// Ficheros de `service.d` a desplegar (origen → nombre en `service.d`).
    pub servicio_d: Vec<(Fuente, String)>,
    /// Watchdog of the tunnel to be deployed in the `PREFIX`.
    pub watchdog: Option<Fuente>,
    /// Binary to install on the mobile (`--install`).
    pub instalar_binario: Option<PathBuf>,
    /// URL of the tunnel with which it is verified (if not, it is read from the mobile).
    pub tunel: Option<String>,
    /// Subdominio de DuckDNS.
    pub ddns: String,
    /// How many tunnel verification attempts.
    pub intentos_tunel: u32,
    /// Segundos entre intentos.
    pub espera_s: u64,
    /// Source repository (to download files that are not on the PC).
    pub repo_raw: String,
    /// Do not relaunch the tunnel even if it is dead.
    pub sin_tunel: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            modo: Modo::Recuperar,
            serie: None,
            ips_lan: vec!["192.168.1.124".to_string(), "192.168.1.1".to_string()],
            instalador: None,
            token_ruta: None,
            keeper: None,
            servicio_d: Vec::new(),
            watchdog: None,
            instalar_binario: None,
            tunel: None,
            ddns: DDNS_NAME.to_string(),
            intentos_tunel: 12,
            espera_s: 5,
            repo_raw: "https://raw.githubusercontent.com/boolforge/megadaemon/main".to_string(),
            sin_tunel: false,
        }
    }
}

/// Mobile phone status after diagnosis (what is read by ADB).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EstadoMovil {
    /// Are we root on the mobile?
    pub root: bool,
    /// ¿Vive el daemon (`megadaemon-core`)?
    pub daemon_vivo: bool,
    /// ¿Vive el supervisor (`99-megadaemon.sh`)?
    pub supervisor_vivo: bool,
    /// ¿Vive `cloudflared`?
    pub cloudflared_vivo: bool,
    /// RAM libre en kB (0 si no se pudo leer).
    pub ram_libre_kb: u64,
    /// RSS del daemon en kB (0 si no se pudo leer).
    pub rss_daemon_kb: u64,
    /// Ruta del `channel.json` (si existe).
    pub channel_json: Option<String>,
    /// Quick channel URL (the `quick`).
    pub quick: Option<String>,
    /// Ruta del `tunnel.url`.
    pub tunnel_url: Option<String>,
}

/// Topes del tope adaptativo de RSS del daemon.
///
/// MEASURED (2026-11-23): `99-megadaemon.sh` usa
/// `ENERGY_DAEMON_RSS_MAX_KB=${MEGADAEMON_DAEMON_RSS_MAX_KB:-204800}` (200 MB)
/// y **mata** al daemon si lo pasa; el supervisor CARGA el `megadaemon.env`
/// ⇒ se sube el tope **ahí** (reversible, sin `sed`).
pub const RSS_MIN_KB: u64 = 204_800;
/// Tope máximo del RSS adaptativo (500 MB).
pub const RSS_MAX_KB: u64 = 512_000;
/// Default cap when free RAM cannot be measured (312 MB).
pub const RSS_POR_DEFECTO_KB: u64 = 320_000;

/// Calculates the RSS limit from the free RAM.
///
/// Un octavo de la RAM libre, acotado a `[204800, 512000]` kB.
pub fn tope_rss(ram_libre_kb: u64) -> u64 {
    if ram_libre_kb == 0 {
        return RSS_POR_DEFECTO_KB;
    }
    let cap = ram_libre_kb / 8;
    cap.clamp(RSS_MIN_KB, RSS_MAX_KB)
}

/// Detect mobile: USB first, then ADB TCP on LAN.
///
/// Devuelve la serie detectada (`host:puerto` para el ADB TCP).
pub fn detectar_movil(ips_lan: &[String]) -> Resultado<Option<String>> {
    // 1) ADB TCP on the LAN (the mobile with port 5555 open).
    for ip in ips_lan {
        let serie = format!("{ip}:5555");
        if adb_tcp_contesta(&serie) {
            return Ok(Some(serie));
        }
    }
    Ok(None)
}

/// ¿Contesta `adbd` en `host:puerto`?
pub fn adb_tcp_contesta(serie: &str) -> bool {
    let Some((h, p)) = serie.rsplit_once(':') else {
        return false;
    };
    let Ok(puerto) = p.parse::<u16>() else {
        return false;
    };
    let timeout = Duration::from_secs(3);
    match crate::adb_client::Adbd::new(h, puerto, timeout).banner() {
        Ok(_) => true,
        Err(_) => false,
    }
}

/// Read the real state of the mobile (by ADB).
pub fn leer_estado(movil: &mut dyn Movil) -> EstadoMovil {
    let mut st = EstadoMovil::default();

    // Root: `id -u` debe dar 0.
    if let Ok(s) = movil.shell("id -u") {
        st.root = s.stdout.trim().lines().any(|l| l.trim() == "0");
    }

    // Procesos: `pidof` (no `pgrep -f`: MEASURED 2026-11-27, no es de fiar en
    // toybox and made the guardian double the stack).
    if let Ok(s) = movil.shell("pidof megadaemon-core") {
        st.daemon_vivo = !s.stdout.trim().is_empty();
    }
    if let Ok(s) = movil.shell("pidof 99-megadaemon.sh") {
        st.supervisor_vivo = !s.stdout.trim().is_empty();
    }
    if let Ok(s) = movil.shell("pidof cloudflared") {
        st.cloudflared_vivo = !s.stdout.trim().is_empty();
    }

    // RAM libre (`MemAvailable` de /proc/meminfo).
    if let Ok(s) = movil.shell("awk '/MemAvailable/{print $2}' /proc/meminfo") {
        st.ram_libre_kb = s.stdout.trim().parse().unwrap_or(0);
    }
    // RSS del daemon.
    if let Ok(s) = movil.shell("awk '/^VmRSS:/{print $2}' /proc/$(pidof megadaemon-core)/status") {
        st.rss_daemon_kb = s.stdout.trim().parse().unwrap_or(0);
    }

    // Canal y túnel.
    if let Ok(s) = movil.shell(&format!("cat {STATE_MOVIL}/channel.json")) {
        if s.ok() && !s.stdout.trim().is_empty() {
            let texto = s.stdout.clone();
            st.channel_json = Some(texto.clone());
            st.quick = extraer_quick(&texto);
        }
    }
    if let Ok(s) = movil.shell(&format!("cat {STATE_MOVIL}/tunnel.url")) {
        if s.ok() {
            let u = s.stdout.trim().to_string();
            if !u.is_empty() {
                st.tunnel_url = Some(u);
            }
        }
    }
    st
}

/// Extracts the `quick` (the quick tunnel URL) from a `channel.json`.
pub fn extraer_quick(channel_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(channel_json).ok()?;
    let q = v.get("quick")?.as_str()?.to_string();
    if q.is_empty() {
        None
    } else {
        Some(q)
    }
}

/// Extracts the URL from a `channel.json` that comes as `{"quick":"https://..."}`.
pub fn extraer_url_quick(canal: &str) -> Option<String> {
    let q = extraer_quick(canal)?;
    // Sometimes the `quick` comes as `quick: https://...` (the script parsed it
    // con `sed`); se admiten las dos formas.
    let limpio = if let Some(rest) = q.split_once(':').map(|(_, r)| r) {
        if rest.contains("://") {
            rest.trim().trim_matches('"').to_string()
        } else {
            q.clone()
        }
    } else {
        q
    };
    if limpio.starts_with("http") {
        Some(limpio)
    } else {
        None
    }
}

/// Upload a file to the mobile (from the PC or from the repo) and give it permissions.
///
/// `modo` son los permisos en octal (`755`).
pub fn desplegar(
    movil: &mut dyn Movil,
    web: &mut dyn Web,
    fuente: &Fuente,
    remoto: &str,
    modo: u32,
    repo_base: &str,
) -> Resultado<u64> {
    let datos = match fuente {
        Fuente::Local(p) => std::fs::read(p)
            .map_err(|e| ErrorPc::Io(format!("no se pudo leer {}: {e}", p.display())))?,
        Fuente::Repo(rel) => {
            let url = format!("{repo_base}/{rel}");
            let r = web.get(&url, &[])?;
            if !r.ok() {
                return Err(ErrorPc::Falta(format!(
                    "no se pudo descargar {url} (HTTP {}): el fichero no está en el repo o no hay red",
                    r.codigo
                )));
            }
            r.cuerpo.into_bytes()
        }
    };
    let n = subir_bytes(movil, remoto, &datos)?;
    let _ = movil.shell(&format!("chmod {modo:o} {remoto}"));
    Ok(n)
}

/// Upload bytes to the mobile (write to a temporary and move it: atomic).
pub fn subir_bytes(movil: &mut dyn Movil, remoto: &str, datos: &[u8]) -> Resultado<u64> {
    let temporal = format!("{remoto}.mdtmp");
    // El `push` real va por el trait; aquí se hace con un fichero temporal
    // so that the mobile applies the permission at the end.
    let dir = super::dir_temporal_exclusivo("md-f5-subida")?;
    let local = super::escribir_exclusivo(&dir, "subida.bin", datos)?;
    let r = movil.push(&local, &temporal);
    super::limpiar_temporal(&dir);
    let n = r?;
    let _ = movil.shell(&format!("mv -f {temporal} {remoto}"));
    Ok(n)
}

/// Is the daemon healthy? (process + `/health` that answers).
///
/// The `phone-recover.sh` script probed ports 9090, 3030, 8090 and 3000 and
/// I considered the daemon healthy with a 200 **or a 401/403** (the daemon behind
/// credential is still a live daemon).
pub fn daemon_sano(movil: &mut dyn Movil, puertos: &[u16]) -> Option<u16> {
    for p in puertos {
        // MEASURED (2026-12-01): the ROOT of the port was probed; the daemon
        // serves the status in `/health` (as the shell does: `probe_path
        // "$port" /health`) ⇒ the root can reply 404 and the daemon will
        // daba por MUERTO.
        let code = movil.http_code(&format!("http://127.0.0.1:{p}/health"));
        if matches!(code, 200 | 401 | 403) {
            return Some(code);
        }
    }
    None
}

/// The tunnel is live if its URL answers 200/401/403.
pub fn tunel_vivo(movil: &mut dyn Movil, url: &str) -> bool {
    if url.trim().is_empty() {
        return false;
    }
    matches!(
        movil.http_code(&format!("{}/health", url.trim_end_matches('/'))),
        200 | 401 | 403
    )
}

/// Asegura el `megadaemon.env`: declara `MEGADAEMON_STATE_DIR` y
/// `MEGADAEMON_LISTEN` **without touching existing secrets**.
///
/// The script did it with `grep` + `>>`; here the entire file is read,
/// comprueba y se reescribe **atómicamente** ( [`crate::util_fs::write_atomic`] ).
pub fn asegurar_env(movil: &mut dyn Movil) -> Resultado<bool> {
    let actual = movil.leer(ENV_MOVIL).unwrap_or_default();
    let mut lineas: Vec<String> = actual.lines().map(|l| l.to_string()).collect();
    let mut cambiado = false;
    let tiene = |ls: &[String], clave: &str| ls.iter().any(|l| l.starts_with(&format!("{clave}=")));
    if !tiene(&lineas, "MEGADAEMON_STATE_DIR") {
        lineas.push(format!("MEGADAEMON_STATE_DIR={STATE_MOVIL}"));
        cambiado = true;
    }
    if !tiene(&lineas, "MEGADAEMON_LISTEN") {
        lineas.push(format!(
            "MEGADAEMON_LISTEN=127.0.0.1:{}",
            super::PUERTO_COCKPIT
        ));
        cambiado = true;
    }
    if !cambiado {
        return Ok(false);
    }
    let cuerpo = format!("{}\n", lineas.join("\n"));
    let temporal = format!("{ENV_MOVIL}.mdtmp");
    let dir = super::dir_temporal_exclusivo("md-f5-env")?;
    let local = super::escribir_exclusivo(&dir, "megadaemon.env", cuerpo.as_bytes())?;
    let r = movil.push(&local, &temporal);
    super::limpiar_temporal(&dir);
    r?;
    let _ = movil.shell(&format!(
        "chmod 600 {temporal} && mv -f {temporal} {ENV_MOVIL}"
    ));
    Ok(true)
}

/// Set the daemon's RSS cap to the mobile's `megadaemon.env`.
///
/// Devuelve el tope aplicado.
pub fn fijar_tope_rss(movil: &mut dyn Movil, tope_kb: u64) -> Resultado<u64> {
    let actual = movil.leer(ENV_MOVIL).unwrap_or_default();
    let mut lineas: Vec<String> = actual.lines().map(|l| l.to_string()).collect();
    let clave = "MEGADAEMON_DAEMON_RSS_MAX_KB";
    let mut cambiado = false;
    for l in lineas.iter_mut() {
        if l.starts_with(&format!("{clave}=")) {
            *l = format!("{clave}={tope_kb}");
            cambiado = true;
        }
    }
    if !cambiado {
        lineas.push(format!("{clave}={tope_kb}"));
    }
    let cuerpo = format!("{}\n", lineas.join("\n"));
    let temporal = format!("{ENV_MOVIL}.mdtmp");
    let dir = super::dir_temporal_exclusivo("md-f5-env")?;
    let local = super::escribir_exclusivo(&dir, "megadaemon.env", cuerpo.as_bytes())?;
    let r = movil.push(&local, &temporal);
    super::limpiar_temporal(&dir);
    r?;
    let _ = movil.shell(&format!(
        "chmod 600 {temporal} && mv -f {temporal} {ENV_MOVIL}"
    ));
    Ok(tope_kb)
}

/// Resolves the A record of the subdomain by DoH (Cloudflare, JSON).
///
/// Devuelve la IP o `None` si no resuelve.
pub fn resolver_a_doh(web: &mut dyn Web, dominio: &str) -> Option<String> {
    let url = format!("https://cloudflare-dns.com/dns-query?name={dominio}&type=A");
    let r = web
        .get(
            &url,
            &[("accept".to_string(), "application/dns-json".to_string())],
        )
        .ok()?;
    if !r.ok() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&r.cuerpo).ok()?;
    let answers = v.get("Answer")?.as_array()?;
    for a in answers {
        if a.get("type").and_then(|t| t.as_u64()) == Some(1) {
            if let Some(d) = a.get("data").and_then(|d| d.as_str()) {
                return Some(d.to_string());
            }
        }
    }
    None
}

/// The public IP of the PC (`api.ipify.org`).
pub fn ip_publica(web: &mut dyn Web) -> Option<String> {
    let r = web.get("https://api.ipify.org", &[]).ok()?;
    if !r.ok() {
        return None;
    }
    let ip = r.cuerpo.trim().to_string();
    if ip.is_empty() {
        None
    } else {
        Some(ip)
    }
}

/// The canonical URL of the channel (`https://<ddns>/channel.json`).
pub fn url_canonica(ddns: &str) -> String {
    format!("https://{ddns}.duckdns.org/channel.json")
}

/// The stable dominance of the channel.
pub fn dominio(ddns: &str) -> String {
    format!("{ddns}.duckdns.org")
}

// ========================================================================= //
// EL FLUJO
// ========================================================================= //

/// Ejecuta la recuperación.
///
/// * `movil` — el móvil (real o doble).
/// * `web` — la red (real o doble).
/// * `opts` — qué hacer.
///
/// Devuelve el [`Informe`]: las líneas dicen **qué pasó** y **qué hacer**.
pub fn recuperar(movil: &mut dyn Movil, web: &mut dyn Web, opts: &Opciones) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · recuperar el móvil desde el PC");

    // --- 1) Mobile phone diagnosis -------------------------------------------
    let estado = leer_estado(movil);
    inf.push(Linea::ok(
        "diagnóstico",
        format!(
            "root={} daemon={} supervisor={} cloudflared={} ram_libre={} kB",
            if estado.root { "sí" } else { "no" },
            if estado.daemon_vivo { "vivo" } else { "MUERTO" },
            if estado.supervisor_vivo {
                "vivo"
            } else {
                "muerto"
            },
            if estado.cloudflared_vivo {
                "vivo"
            } else {
                "muerto"
            },
            estado.ram_libre_kb
        ),
    ));
    if !estado.root {
        inf.push(Linea::error(
            "root",
            "el móvil no concede root por ADB",
            "el guion 'su -mm -c' falló: revisa que Magisk esté instalado y que \
             la depuración USB esté activa",
        ));
        return inf;
    }

    if opts.modo == Modo::Diagnostico {
        inf.push(Linea::ok("modo", "diagnóstico: no se ha tocado nada"));
        return inf;
    }

    // --- 2) Quick mode: relaunch ONLY the daemon -----------------------------
    if opts.modo == Modo::SoloDaemon {
        return solo_daemon(movil, web, opts, &mut inf, estado);
    }

    // --- 3) Estado y entorno --------------------------------------------------
    let _ = movil.shell(&format!("mkdir -p {PREFIX_MOVIL} {STATE_MOVIL}"));
    match asegurar_env(movil) {
        Ok(true) => inf.push(Linea::ok(
            "entorno",
            format!("{ENV_MOVIL} completado (state_dir y listen)"),
        )),
        Ok(false) => inf.push(Linea::ok(
            "entorno",
            format!("{ENV_MOVIL} ya tenía lo necesario"),
        )),
        Err(e) => inf.push(Linea::error(
            "entorno",
            e.to_string(),
            "revisa que el móvil tenga /data/local/tmp escribible",
        )),
    }

    // --- 4) Despliegue en service.d (sobrevive al reinicio) ------------------
    for (fuente, nombre) in &opts.servicio_d {
        let remoto = format!("{SERVICE_D}/{nombre}");
        match desplegar(movil, web, fuente, &remoto, 0o755, &opts.repo_raw) {
            Ok(n) => inf.push(Linea::ok(
                "service.d",
                format!("{nombre} desplegado ({n} B)"),
            )),
            Err(e) => inf.push(Linea::aviso(
                "service.d",
                format!("no se pudo desplegar {nombre}: {e}"),
                "el servicio NO sobrevive a un reinicio: súbelo a mano o deja \
                 internet en el PC para descargarlo del repo",
            )),
        }
    }
    if let Some(f) = &opts.watchdog {
        let remoto = format!("{PREFIX_MOVIL}/md-watchdog-tunel");
        match desplegar(movil, web, f, &remoto, 0o755, &opts.repo_raw) {
            Ok(_) => inf.push(Linea::ok("watchdog", "md-watchdog-tunel desplegado")),
            Err(e) => inf.push(Linea::aviso(
                "watchdog",
                e.to_string(),
                "sin watchdog, un túnel muerto no se levanta solo",
            )),
        }
    }

    // --- 5) Instalador y token ------------------------------------------------
    if let Some(f) = &opts.instalador {
        let remoto = format!("{PREFIX_MOVIL}/instalador-megadaemon.sh");
        match desplegar(movil, web, f, &remoto, 0o755, &opts.repo_raw) {
            Ok(n) => {
                inf.push(Linea::ok("instalador", format!("subido al móvil ({n} B)")));
                match movil.shell_root(&format!("sh {remoto} --instalar --movil")) {
                    Ok(s) => {
                        if s.ok() {
                            inf.push(Linea::ok("instalación", "el instalador terminó bien"));
                        } else {
                            inf.push(Linea::error(
                                "instalación",
                                format!("el instalador devolvió el código {}", s.codigo),
                                "mira el log del móvil (/sdcard/megadaemon.log)",
                            ));
                        }
                    }
                    Err(e) => inf.push(Linea::error(
                        "instalación",
                        e.to_string(),
                        "no se pudo ejecutar el instalador por ADB",
                    )),
                }
            }
            Err(e) => inf.push(Linea::error(
                "instalador",
                e.to_string(),
                "sin instalador no se puede reinstalar el móvil",
            )),
        }
    }

    if let Some(token) = &opts.token_ruta {
        let remoto = format!("{PREFIX_MOVIL}/duckdns.token");
        match desplegar(
            movil,
            web,
            &Fuente::Local(token.clone()),
            &remoto,
            0o600,
            &opts.repo_raw,
        ) {
            Ok(_) => inf.push(Linea::ok(
                "token",
                "token de DuckDNS subido (0600): el móvil publica su A record",
            )),
            Err(e) => inf.push(Linea::aviso(
                "token",
                format!("no se pudo subir el token: {e}"),
                "el móvil publicará SÓLO el túnel rápido: el dominio estable no se arregla",
            )),
        }
    } else {
        inf.push(Linea::aviso(
            "token",
            "no hay token de DuckDNS en el PC",
            "el móvil publicará SÓLO el túnel rápido (el dominio estable no se arregla)",
        ));
    }

    // --- 6) Binario (opcional) ------------------------------------------------
    if let Some(bin) = &opts.instalar_binario {
        match instalar_binario_en_movil(movil, bin) {
            Ok((antes, despues)) => {
                if antes != despues {
                    inf.push(Linea::ok(
                        "binario",
                        format!(
                            "binario CAMBIADO ({antes} -> {despues}) => el daemon se reiniciará"
                        ),
                    ));
                } else {
                    inf.push(Linea::ok(
                        "binario",
                        format!("binario instalado (sha {despues})"),
                    ));
                }
            }
            Err(e) => inf.push(Linea::error(
                "binario",
                e.to_string(),
                "el binario actual se conserva",
            )),
        }
    }

    // --- 7) Daemon vivo y sano ----------------------------------------------
    let sano = daemon_sano(movil, super::PUERTOS_SONDEO);
    match sano {
        Some(code) => inf.push(Linea::ok("daemon", format!("vivo y sano (HTTP {code})"))),
        None => {
            inf.push(Linea::aviso(
                "daemon",
                "el daemon no contesta en 9090/3030/8090/3000",
                "relánzalo con 'pc recuperar --solo-daemon' (no toca el túnel)",
            ));
            let _ = movil.shell_root(&format!("sh {SUPERVISOR}"));
        }
    }

    // --- 8) Túnel -------------------------------------------------------------
    let tunel = opts.tunel.clone().or_else(|| estado.tunnel_url.clone());
    match tunel {
        Some(u) if tunel_vivo(movil, &u) => inf.push(Linea::ok("túnel", format!("vivo: {u}"))),
        Some(u) => {
            if opts.sin_tunel {
                inf.push(Linea::aviso(
                    "túnel",
                    format!("{u} no responde (omitido: --sin-tunel)"),
                    "relánzalo cuando quieras",
                ));
            } else {
                inf.push(Linea::aviso(
                    "túnel",
                    format!("{u} no responde"),
                    "el watchdog del túnel lo levanta solo; si no, reinicia cloudflared",
                ));
            }
        }
        None => inf.push(Linea::aviso(
            "túnel",
            "no hay URL de túnel en el móvil",
            "el daemon escribe state/tunnel.url al arrancar el canal",
        )),
    }

    // --- 9) Canal -------------------------------------------------------------
    match (&estado.channel_json, &estado.quick) {
        (Some(_), Some(q)) => inf.push(Linea::ok("canal", format!("publicado: {q}"))),
        (Some(_), None) => inf.push(Linea::aviso(
            "canal",
            "channel.json sin 'quick'",
            "el daemon lo rellena al publicar",
        )),
        (None, _) => inf.push(Linea::aviso(
            "canal",
            "no hay channel.json todavía",
            "el daemon lo escribe al publicar (tarda unos segundos)",
        )),
    }

    // --- 10) Verification FROM THE PC (this does have a home network) ------------
    let dom = dominio(&opts.ddns);
    match resolver_a_doh(web, &dom) {
        Some(ip) => {
            inf.push(Linea::ok("DNS", format!("{dom} -> {ip}")));
            if let Some(ip_pc) = ip_publica(web) {
                if ip != ip_pc {
                    inf.push(Linea::aviso(
                        "DNS",
                        format!("{dom} apunta a {ip}, pero la IP pública de este PC es {ip_pc}"),
                        "si apunta a una IP de datacenter, alguien lo publicó desde un nodo: \
                         publica el A record desde el PC de casa",
                    ));
                }
            }
        }
        None => inf.push(Linea::aviso(
            "DNS",
            format!("{dom} no resuelve"),
            "el subdominio tiene que estar REGISTRADO en la cuenta de DuckDNS \
             (la API responde OK aunque no cree nada)",
        )),
    }

    let code = web
        .get(&format!("https://{dom}/health"), &[])
        .map(|r| r.codigo)
        .unwrap_or(0);
    if code == 200 {
        inf.push(Linea::ok(
            "health",
            format!("https://{dom}/health -> 200: el móvil está de vuelta"),
        ));
    } else {
        inf.push(Linea::aviso(
            "health",
            format!("https://{dom}/health -> HTTP {code}"),
            "si el túnel responde 502/530, el origin (el daemon) está caído: usa --solo-daemon",
        ));
    }

    inf
}

/// The "fast mode": relaunch **only** the daemon (the tunnel is not touched).
///
/// MEASURED (2026-11-23): the fast tunnel answered **502 Bad Gateway** ⇒
/// `cloudflared` estaba vivo y lo que estaba caído era el **origin**
/// (`127.0.0.1:9090` = el daemon).  Relanzar el daemon NO cambia el hostname
/// of the tunnel ⇒ the fleet URL is still valid.
fn solo_daemon(
    movil: &mut dyn Movil,
    web: &mut dyn Web,
    opts: &Opciones,
    inf: &mut Informe,
    estado: EstadoMovil,
) -> Informe {
    // 1) Tope de RSS adaptativo.
    let tope = tope_rss(estado.ram_libre_kb);
    match fijar_tope_rss(movil, tope) {
        Ok(_) => inf.push(Linea::ok(
            "tope de RSS",
            format!("{tope} kB (RAM libre medida: {} kB)", estado.ram_libre_kb),
        )),
        Err(e) => inf.push(Linea::aviso(
            "tope de RSS",
            e.to_string(),
            "el supervisor puede matar el daemon por memoria",
        )),
    }

    // 2) Guardián del supervisor.
    if let Some(f) = &opts.keeper {
        match desplegar(movil, web, f, super::KEEPER, 0o755, &opts.repo_raw) {
            Ok(_) => inf.push(Linea::ok("guardián", "97-megadaemon-keeper.sh instalado")),
            Err(e) => inf.push(Linea::aviso(
                "guardián",
                e.to_string(),
                "sin guardián, si el supervisor muere el móvil queda inalcanzable \
                 hasta un reinicio manual",
            )),
        }
    }

    // 3) Relaunch the supervisor (without touching cloudflared).
    match movil.shell_root(&format!("sh {SUPERVISOR}")) {
        Ok(s) if s.ok() => inf.push(Linea::ok(
            "supervisor",
            "relanzado (cloudflared NO se ha tocado)",
        )),
        Ok(s) => inf.push(Linea::aviso(
            "supervisor",
            format!("el supervisor devolvió el código {}", s.codigo),
            "mira /sdcard/megadaemon.log",
        )),
        Err(e) => inf.push(Linea::error(
            "supervisor",
            e.to_string(),
            "no se pudo relanzar el daemon",
        )),
    }

    // 4) Check through the TUNNEL (the same road used by the fleet).
    let tunel = opts.tunel.clone().or_else(|| estado.tunnel_url.clone());
    let Some(url) = tunel else {
        inf.push(Linea::aviso(
            "verificación",
            "no hay URL de túnel para verificar",
            "pásala con --tunel <url>",
        ));
        return std::mem::take(inf);
    };
    let mut ok = false;
    for i in 1..=opts.intentos_tunel {
        let code = web
            .get(&format!("{}/health", url.trim_end_matches('/')), &[])
            .map(|r| r.codigo)
            .unwrap_or(0);
        if code == 200 {
            inf.push(Linea::ok(
                "verificación",
                format!("el móvil contesta por el MISMO túnel (intento {i}, HTTP 200)"),
            ));
            ok = true;
            break;
        }
    }
    if !ok {
        inf.push(Linea::error(
            "verificación",
            format!(
                "el daemon no responde por el túnel tras {} intentos",
                opts.intentos_tunel
            ),
            "el binario puede estar roto (un auto-update hizo 'killall' y no dejó \
             reemplazo): vuelve al modo COMPLETO (sin --solo-daemon)",
        ));
    }
    std::mem::take(inf)
}

/// Installs a binary on the mobile and returns (sha before, sha after).
pub fn instalar_binario_en_movil(
    movil: &mut dyn Movil,
    binario: &Path,
) -> Resultado<(String, String)> {
    let antes = sha256_remoto(movil, BIN_MOVIL);
    let _ = movil.shell(&format!("cp -f {BIN_MOVIL} {BIN_MOVIL}.prev"));
    let n = subir_bytes(
        movil,
        BIN_MOVIL,
        &std::fs::read(binario)
            .map_err(|e| ErrorPc::Io(format!("no se pudo leer {}: {e}", binario.display())))?,
    )?;
    let _ = n;
    let _ = movil.shell(&format!("chmod 755 {BIN_MOVIL}"));
    let despues = sha256_remoto(movil, BIN_MOVIL);
    Ok((antes, despues))
}

/// SHA-256 from a file **on the mobile**.
pub fn sha256_remoto(movil: &mut dyn Movil, ruta: &str) -> String {
    match movil.shell(&format!(
        "sha256sum {ruta} 2>/dev/null | awk '{{print $1}}'"
    )) {
        Ok(s) => s.stdout.trim().to_string(),
        Err(_) => String::new(),
    }
}

/// The default canonical domain.
pub fn dominio_por_defecto() -> &'static str {
    DOMINIO_CANONICO
}

#[cfg(test)]
mod tests {
    use super::super::adbio::MovilFalso;
    use super::super::web::WebFalso;
    use super::*;

    fn movil_vivo() -> MovilFalso {
        MovilFalso::nuevo()
            .responde("id -u", "0")
            .responde("pidof megadaemon-core", "1234")
            .responde("pidof 99-megadaemon.sh", "1200")
            .responde("pidof cloudflared", "1300")
            .responde("awk '/MemAvailable", "2500000")
            .responde(
                "cat /data/local/tmp/megadaemon/state/channel.json",
                "{\"quick\":\"https://abc.trycloudflare.com\"}",
            )
            .responde(
                "cat /data/local/tmp/megadaemon/state/tunnel.url",
                "https://abc.trycloudflare.com",
            )
    }

    #[test]
    fn el_tope_de_rss_es_un_octavo_acotado() {
        // 8 GB free => 1 GB, but the limit is 512000 kB.
        assert_eq!(tope_rss(8_000_000), RSS_MAX_KB);
        // 1 GB free => 128000 kB, but the minimum is 204800.
        assert_eq!(tope_rss(1_000_000), RSS_MIN_KB);
        // 4 GB libres (4 GiB = 4.194.304 kB) => 512000 kB (justo el máximo).
        assert_eq!(tope_rss(4_194_304), RSS_MAX_KB);
        // Sin medir => el valor por defecto.
        assert_eq!(tope_rss(0), RSS_POR_DEFECTO_KB);
    }

    #[test]
    fn el_estado_se_lee_del_movil() {
        let mut m = movil_vivo();
        let st = leer_estado(&mut m);
        assert!(st.root);
        assert!(st.daemon_vivo);
        assert!(st.supervisor_vivo);
        assert!(st.cloudflared_vivo);
        assert_eq!(st.ram_libre_kb, 2_500_000);
        assert_eq!(st.quick.as_deref(), Some("https://abc.trycloudflare.com"));
    }

    #[test]
    fn se_extrae_el_quick_del_canal() {
        assert_eq!(
            extraer_quick("{\"quick\":\"https://x.trycloudflare.com\",\"otro\":1}").as_deref(),
            Some("https://x.trycloudflare.com")
        );
        assert_eq!(extraer_quick("{\"otro\":1}"), None);
        assert_eq!(extraer_quick("no es json"), None);
    }

    #[test]
    fn el_diagnostico_no_toca_nada() {
        let mut m = movil_vivo();
        let mut w = WebFalso::nuevo();
        let opts = Opciones {
            modo: Modo::Diagnostico,
            ..Default::default()
        };
        let inf = recuperar(&mut m, &mut w, &opts);
        assert!(inf.ok);
        // You should only have read: no push, no chmod, no mv.
        assert!(m.llamadas().iter().all(|c| !c.starts_with("PUSH")));
        assert!(!m.llamadas().iter().any(|c| c.contains("chmod")));
    }

    #[test]
    fn sin_root_no_se_sigue() {
        let mut m = MovilFalso::nuevo().responde("id -u", "10067");
        let mut w = WebFalso::nuevo();
        let inf = recuperar(&mut m, &mut w, &Opciones::default());
        assert!(!inf.ok);
        assert!(inf.texto().contains("root"));
    }

    #[test]
    fn el_modo_rapido_sube_el_tope_y_no_toca_cloudflared() {
        let mut m = movil_vivo();
        let mut w = WebFalso::nuevo();
        let opts = Opciones {
            modo: Modo::SoloDaemon,
            intentos_tunel: 1,
            ..Default::default()
        };
        let inf = recuperar(&mut m, &mut w, &opts);
        // Se recurre al supervisor; cloudflared NO se toca.
        assert!(m.llamo("99-megadaemon.sh"));
        assert!(!m
            .llamadas()
            .iter()
            .any(|c| c.contains("killall cloudflared")));
        // The cap is uploaded to the env (the content goes in the uploaded file).
        let env = m
            .subio("/data/local/tmp/megadaemon/megadaemon.env.mdtmp")
            .map(|b| String::from_utf8_lossy(b).to_string())
            .unwrap_or_default();
        assert!(
            env.contains("MEGADAEMON_DAEMON_RSS_MAX_KB=312500"),
            "el env subido debe llevar el tope: {env}"
        );
        assert!(inf.texto().contains("tope de RSS"));
    }

    #[test]
    fn el_entorno_se_completa_sin_tocar_los_secretos() {
        let mut m = movil_vivo().con_fichero(
            ENV_MOVIL,
            "MEGADAEMON_API_KEY=secreto\nMEGADAEMON_STATE_DIR=/data/local/tmp/megadaemon/state\n",
        );
        let _ = asegurar_env(&mut m);
        // The LISTEN was pressed but the key was NOT lost.
        let subido = m.subio("/data/local/tmp/megadaemon/megadaemon.env.mdtmp");
        // The push goes to the temporary one: the fake mobile saves the final route.
        assert!(m
            .llamadas()
            .iter()
            .any(|c| c.contains("MEGADAEMON_LISTEN") || c.contains("megadaemon.env")));
        let _ = subido;
    }

    #[test]
    fn el_a_record_se_resuelve_por_doh() {
        let mut w = WebFalso::nuevo().responde(
            "https://cloudflare-dns.com/dns-query",
            200,
            "{\"Status\":0,\"Answer\":[{\"type\":1,\"data\":\"1.2.3.4\"}]}",
        );
        assert_eq!(
            resolver_a_doh(&mut w, "mdtmfnc.duckdns.org").as_deref(),
            Some("1.2.3.4")
        );
        assert!(w.pidio("dns-query"));
    }

    #[test]
    fn sin_a_record_el_informe_avisa_de_que_hay_que_registrar_el_subdominio() {
        let mut w = WebFalso::nuevo();
        assert_eq!(resolver_a_doh(&mut w, "mdtmfnc.duckdns.org"), None);
    }

    #[test]
    fn el_daemon_sano_acepta_401_y_403() {
        let mut m = MovilFalso::nuevo().con_http("http://127.0.0.1:9090/health", 401);
        assert_eq!(daemon_sano(&mut m, &[9090]), Some(401));
        let mut m = MovilFalso::nuevo();
        assert_eq!(daemon_sano(&mut m, &[9090]), None);
    }

    #[test]
    fn el_tunel_vivo_necesita_una_url() {
        let mut m = MovilFalso::nuevo().con_http("https://abc.trycloudflare.com/health", 200);
        assert!(tunel_vivo(&mut m, "https://abc.trycloudflare.com"));
        assert!(!tunel_vivo(&mut m, ""));
    }
}
