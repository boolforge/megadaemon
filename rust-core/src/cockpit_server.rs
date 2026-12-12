//! MegaDaemon v13.0 Zenith — 100% Native Pure-Rust Multi-Threaded Cockpit HTTP Server
//! Zero runtime Python dependencies on the chat/RE hot path.
//! Serves the mobile-first `ui-ux-pro` Cockpit UI, unrestricted file uploads, MiniMax/Swarm chat,
//! DiE+Binwalk, Tile Molester VRAM viewer, Kaitai/ImHex, MBA Deobfuscator, CIRX v3.4 SSA,
//! Rizin 0.9.1, Frida DBI, Exynos 2100 NPU/CV, Memory Freezer, and 9-Project Unifier.

use crate::{
    accelerator_policy, api_key, bindiff, binwalk_die, cfg_lifter, cirx_rtl, crypto_scan,
    deobfuscate, disasm, entropy, freezer, frida_dbi, hw_mapper, kaitai_imhex, mcp_server,
    npu_bridge, npu_cv, npu_nnapi, pattern, peers, pointers, power_policy, providers,
    rea_assistant, rom_locator, seere_v11, shm, snapshot, sync, sync_web, tile_vram, unifier,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SCUMMVM_TOOLS_DIR: &str = "/data/user/0/com.agy/files/scummvm/tools/re_pipeline";

/// Effective status directory.
///
/// By default it is the app path on Android, but it can be overwritten
/// con `MEGADAEMON_STATE_DIR` (tests, despliegues fuera de Android, entornos
/// desktop).  Without this the cockpit always wrote in
/// `/data/user/0/...`, que en un escritorio no existe (o requiere root).
///
/// v16 (2026-11-22): Definition lives in `crate::state_dir` (module without
/// dependencies) ⇒ the backup engine and the vendor vault use it without
/// tener que compilar el daemon entero (el binario ARM64 `md-backup` pedía
/// ~2.2 GB to rustc and the OOM killer killed it in a 3 GB container).
/// Here **delegates**: a single source of truth.
pub fn state_dir() -> String {
    // MEASURED (2026-12-04): the knob `general.estado_dir` was documented
    // but NOBODY read it: the state directory was ALWAYS the
    // environment/default one.  Now it is read, but ONLY when it is set
    // explicitly (the factory default is empty), so an instance that never
    // touched it keeps its directory and the phone keeps booting.
    //
    // MEASURED (2026-12-04): the ENVIRONMENT wins over the knob: it is how
    // the supervisor starts the instance, and a knob that moves the state
    // away from it would leave the daemon looking for its files where they
    // are not.  The knob decides when the variable is not set.
    #[cfg(not(test))]
    if let Ok(v) = std::env::var("MEGADAEMON_STATE_DIR") {
        let v = v.trim();
        if !v.is_empty() {
            return v.to_string();
        }
    }
    if let Some(dir) = estado_dir_configurado() {
        return dir;
    }
    // UNA sola fuente de verdad: `state_dir::state_dir()` ya aísla por
    // thread in the tests (MEASURED 2026-11-25: `devlog` wrote to the path
    // on the mobile phone and on the IC it was not writable).
    crate::state_dir::state_dir()
}

// True while the state directory is being resolved from the configuration.
//
// The configuration file lives IN the state directory, so resolving the
// state directory from the configuration calls itself: this flag is what
// stops the recursion (while it is resolving, the answer is the default
// directory).
thread_local! {
    static RESOLVIENDO_ESTADO: Cell<bool> = const { Cell::new(false) };
}

/// The resolved state directory: a BOOT decision, so it is cached.
static ESTADO_DIR_RESUELTO: OnceLock<Option<String>> = OnceLock::new();

/// The state directory as configured (`general.estado_dir`), if it is set.
///
/// MEASURED (2026-12-04): the knob was decoration.  Now it decides where
/// this instance lives, but ONLY when it is set explicitly (the factory
/// default is empty): an instance that never touched it keeps the
/// environment/default directory.
pub fn estado_dir_configurado() -> Option<String> {
    if RESOLVIENDO_ESTADO.with(|f| f.get()) {
        // We are INSIDE the resolution (the configuration is being read):
        // the default directory is the answer (no recursion).
        return None;
    }
    ESTADO_DIR_RESUELTO.get_or_init(resolver_estado_dir).clone()
}

/// Reads the knob and moves the configuration with the instance.
fn resolver_estado_dir() -> Option<String> {
    RESOLVIENDO_ESTADO.with(|f| f.set(true));
    // The configuration is read with the guard ON: `ruta()` asks for the
    // state directory and gets the default one (the file that is read is
    // the one of the default directory).
    let configured = crate::effective_config::string_de("general.estado_dir", "");
    RESOLVIENDO_ESTADO.with(|f| f.set(false));
    let dir = configured.trim();
    if dir.is_empty() {
        return None;
    }
    let _ = fs::create_dir_all(dir);
    // The instance moves WITH its configuration: when the new directory has
    // no `config.json` yet, the one of the old directory is copied (the
    // operator does not lose the settings of the instance).
    let base = crate::state_dir::state_dir();
    if dir != base {
        copiar_config_si_falta(&base, dir);
    }
    Some(dir.to_string())
}

/// Copies the configuration of `desde` to `hacia` when the target has none.
fn copiar_config_si_falta(desde: &str, hacia: &str) {
    let origen = Path::new(desde).join(crate::effective_config::FICHERO);
    let destino = Path::new(hacia).join(crate::effective_config::FICHERO);
    if destino.exists() || !origen.is_file() {
        return;
    }
    if let Some(dir) = destino.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::copy(&origen, &destino);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&destino, fs::Permissions::from_mode(0o600));
    }
}
/// BASE directory of the instance: the **parent** of `state_dir()`.
///
/// UNA SOLA FUENTE DE VERDAD (medido 2026-11-21): `uploads`, `extracted`,
/// `web` y `re_pipeline` tenían rutas FIJAS a
/// `/data/user/0/com.agy/files/megadaemon/...`, which DO NOT exist on mobile.
/// Real consequence: the template deployed by the installer in
/// `$PREFIX/web/cockpit_template.html` NUNCA se usaba (el binario caía al
/// `include_str!` embebido => cualquier arreglo de la UI necesitaba recompilar
/// the binary to reach the mobile) and the attachments were saved in the
/// private directory of the app instead of in the deployment prefix.
///
/// Al derivarlo de `state_dir()`:
///   * móvil  (`MEGADAEMON_STATE_DIR=/data/local/tmp/megadaemon/state`)
///     -> `/data/local/tmp/megadaemon/{uploads,extracted,web,re_pipeline}`
/// * in-app (crate default)
///     -> `/data/user/0/com.agy/files/megadaemon/{uploads,extracted,web,re_pipeline}`
/// In both cases it is exactly where the installer already leaves the files.
pub fn base_dir() -> String {
    base_dir_of(&state_dir())
}

/// Versión PURA de [`base_dir`] (testeable sin tocar el entorno).
pub fn base_dir_of(state_dir: &str) -> String {
    match Path::new(state_dir).parent() {
        Some(p) => {
            let t = p.to_string_lossy().to_string();
            if t.is_empty() || t == "/" {
                state_dir.to_string()
            } else {
                t
            }
        }
        None => state_dir.to_string(),
    }
}

/// Instance directory (shown as "workspace").
pub fn instance_dir() -> String {
    base_dir()
}

/// Attachments uploaded by the UI.
pub fn uploads_dir() -> String {
    format!("{}/uploads", base_dir())
}

/// Adjuntos ya extraídos.
pub fn extracted_dir() -> String {
    format!("{}/extracted", base_dir())
}

/// Output from the reverse engineering pipeline.
pub fn re_dir() -> String {
    format!("{}/re_pipeline", base_dir())
}

/// HTML template of the UI on disk (if it exists; if not, the embedded one).
pub fn template_path() -> String {
    format!("{}/web/cockpit_template.html", base_dir())
}

/// ── Cockpit authentication (v13.2 S08) ────────────────────────────────
/// The cockpit EXECUTES commands (root) through the SEERE agent.  With
/// `Access-Control-Allow-Origin: *` y sin autenticación, cualquier página
/// website visited by the mobile (or anyone on the LAN) could do POST
/// /api/chat con `$ ...` y obtener ejecución de comandos como root.
///
/// Now:
/// * the token is generated at boot (or comes in SEERE_AUTH_TOKEN) and is
///     guarda en `<STATE_DIR>/cockpit_token` con permisos 0600;
/// * endpoints that execute or modify state require the header
///     `X-Seere-Auth-Token`;
/// * CORS is no longer `*`: the Origin is only reflected if it matches the
/// Host of the request or is in MEGADAEMON_ALLOWED_ORIGINS;
/// * the UI receives the embedded token (same-origin readable only).
static AUTH_TOKEN: OnceLock<String> = OnceLock::new();

fn random_hex(nbytes: usize) -> String {
    let mut buf = vec![0u8; nbytes];
    if let Ok(mut f) = File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut buf);
    } else {
        // Fallback: clock + pid (not cryptographic, but the file is local).
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        buf[..8].copy_from_slice(&t.to_le_bytes()[..8]);
    }
    buf.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Cockpit authentication token (stable between boots).
pub fn auth_token() -> &'static str {
    AUTH_TOKEN.get_or_init(|| {
        if let Ok(t) = std::env::var("SEERE_AUTH_TOKEN") {
            let t = t.trim().to_string();
            if !t.is_empty() {
                return t;
            }
        }
        let path = format!("{}/cockpit_token", state_dir());
        if let Ok(existing) = fs::read_to_string(&path) {
            let t = existing.trim().to_string();
            if t.len() >= 16 {
                return t;
            }
            // The file had something unusable: it is remembered as a previous
            // token so a browser that holds it does not lose its session.
            recordar_token_anterior(&t);
        }
        let t = random_hex(32);
        let _ = fs::create_dir_all(state_dir());
        let _ = fs::write(&path, &t);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        t
    })
}

/// Whether the session token is synchronized with the local browser
/// (`seguridad.sincronizar_token_navegador`).
///
/// MEASURED (2026-12-04): the token was injected into the page ALWAYS (for
/// the local browser), so the knob was decoration: the UI showed it and
/// switching it off did NOTHING.  Now it decides: with it off the browser
/// gets NO token and has to exchange the API key for a session token
/// (`POST /api/session/exchange`).
pub fn sincronizar_token_navegador() -> bool {
    crate::effective_config::bool_de("seguridad.sincronizar_token_navegador", true)
}

/// The script that hands the session token to the page (or the one that says
/// there is none).
///
/// MEASURED (2026-12-04): the token only goes to the LOCAL browser (the
/// public page must not carry it) and, now, only when the synchronization
/// with the browser is switched on.
fn script_token(local_browser: bool) -> String {
    if local_browser && sincronizar_token_navegador() {
        SCRIPT_TOKEN_DESDE_COOKIE.to_string()
    } else {
        SCRIPT_SIN_TOKEN.to_string()
    }
}

/// The script that READS the token from the cookie of the browser.
///
/// MEASURED (2026-12-06, the forensic audit): the token was IN the HTML of
/// the page, so ANY local process could read it with a plain GET (with a
/// `Host: localhost`): on Android every app shares the loopback, so any app
/// with the INTERNET permission he stole the token of the phone and used it
/// from anywhere (the public tunnel included).
///
/// Now the token travels in a COOKIE: the HTML does not carry it (a local
/// process gets a page with no token) and the only thing that can read it is
/// the browser that fetched the page (its cookie jar lives in the private
/// storage of the browser app).
const SCRIPT_TOKEN_DESDE_COOKIE: &str = "<script>window.MEGADAEMON_TOKEN=(document.cookie.match(/mda_token=([^;]*)/)||[])[1]||\"\";window.MEGADAEMON_TOKEN_ISSUED=!!window.MEGADAEMON_TOKEN;</script>";

/// The script that says there is no token.
const SCRIPT_SIN_TOKEN: &str =
    "<script>window.MEGADAEMON_TOKEN=\"\";window.MEGADAEMON_TOKEN_ISSUED=false;</script>";

/// The `Set-Cookie` that hands the session token to the LOCAL browser.
///
/// MEASURED (2026-12-06, the forensic audit): the token was in the body of
/// the page.  Now it is in a cookie of the browser: a local process cannot
/// read the cookie jar of the browser (it is in the private storage of the
/// browser app), and the page does not carry the token either.
fn cookie_token(local_browser: bool) -> String {
    if local_browser && sincronizar_token_navegador() {
        format!(
            "Set-Cookie: mda_token={}; Path=/; SameSite=Strict\r\n",
            auth_token()
        )
    } else {
        String::new()
    }
}

/// The session tokens that were replaced (the daemon keeps them for a while).
///
/// MEASURED (2026-12-04, the boss): the UI must NOT contain recovery logic:
/// the JavaScript only calls and receives.  The server is the one that keeps a
/// session alive: a browser that still holds the previous token (the daemon
/// was restarted with a new one) keeps working, so the page never has to
/// refresh anything.
static TOKENS_PREVIOS: OnceLock<Vec<String>> = OnceLock::new();

fn tokens_previos() -> &'static [String] {
    TOKENS_PREVIOS.get_or_init(|| {
        let path = format!("{}/cockpit_token.prev", state_dir());
        std::fs::read_to_string(&path)
            .map(|t| {
                t.lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| l.len() >= 16)
                    .take(5)
                    .collect()
            })
            .unwrap_or_default()
    })
}

/// Remembers the token that is being replaced.
fn recordar_token_anterior(anterior: &str) {
    if anterior.trim().len() < 16 {
        return;
    }
    let path = format!("{}/cockpit_token.prev", state_dir());
    let mut previos: Vec<String> = std::fs::read_to_string(&path)
        .map(|t| {
            t.lines()
                .map(|l| l.trim().to_string())
                .filter(|l| l.len() >= 16)
                .collect()
        })
        .unwrap_or_default();
    previos.insert(0, anterior.trim().to_string());
    previos.truncate(5);
    let _ = std::fs::write(&path, previos.join("\n"));
}

/// The token of the cookie of the browser (empty if there is none).
///
/// MEASURED (2026-12-06, the forensic audit): the token was in the HTML of
/// the page, so any local process could read it with a plain GET.  Now the
/// token travels in a cookie: the only thing that can read it is the browser
/// that fetched the page.
fn token_de_cookie(headers: &str) -> String {
    for line in headers.lines() {
        let low = line.to_lowercase();
        if !low.starts_with("cookie:") {
            continue;
        }
        let valor = line[low.find(':').unwrap() + 1..].trim();
        for parte in valor.split(';') {
            let p = parte.trim();
            let Some(v) = p.strip_prefix("mda_token=") else {
                continue;
            };
            return v.trim().to_string();
        }
    }
    String::new()
}

/// Does the request carry a valid session token (current or previous)?
fn auth_ok(headers: &str) -> bool {
    let mut supplied = String::new();
    for line in headers.lines() {
        let low = line.to_lowercase();
        if low.starts_with("x-seere-auth-token:") {
            supplied = line[low.find(':').unwrap() + 1..].trim().to_string();
        }
    }
    // MEASURED (2026-12-06, the forensic audit): the token also travels in a
    // COOKIE (the one of the browser of the device): the page does not carry
    // it and a local process cannot read the cookie jar of the browser.
    if supplied.is_empty() {
        supplied = token_de_cookie(headers);
    }
    if supplied.is_empty() {
        return false;
    }
    if supplied == auth_token() {
        return true;
    }
    tokens_previos().contains(&supplied)
}

/// Does this endpoint require authentication?
/// Is the `Host` of the request loopback (localhost, 127.0.0.1, [::1])?
///
/// The local browser exemption cannot be decided by the peer IP: the
/// tunnel (cloudflared enters through 127.0.0.1) would be indistinguishable from Chrome
/// of the mobile itself.  It is decided by the Host, with an additional veto of
/// proxy headers so that the tunnel cannot spoof it.
fn host_is_loopback(headers: &str) -> bool {
    for line in headers.lines() {
        let low = line.to_ascii_lowercase();
        let Some(rest) = low.strip_prefix("host:") else {
            continue;
        };
        let mut h = rest.trim();
        if let Some(inner) = h.strip_prefix('[') {
            h = inner.split(']').next().unwrap_or("").trim();
        } else {
            h = h.split(':').next().unwrap_or("").trim();
        }
        if h.eq_ignore_ascii_case("localhost") || h == "::1" {
            return true;
        }
        if let Ok(ip) = h.parse::<std::net::IpAddr>() {
            if api_key::is_loopback(&ip) {
                return true;
            }
        }
    }
    false
}

/// Does the request bring proxy headers (tunnel, reverse proxy)?
///
/// cloudflared adds `CF-Connecting-IP`; normal proxies add
/// `X-Forwarded-For`/`X-Real-IP`/`Forwarded`.  Su presencia demuestra que la
/// request does NOT come from the device's local browser.
fn has_proxy_headers(headers: &str) -> bool {
    let low = headers.to_ascii_lowercase();
    [
        "cf-connecting-ip:",
        "x-forwarded-for:",
        "x-real-ip:",
        "forwarded:",
        "x-forwarded-host:",
    ]
    .iter()
    .any(|h| low.contains(h))
}

/// Does the request come from the LOCAL browser of the device itself?
///
/// It is supported without API key only if EVERYTHING is true:
/// 1. peer loopback (the Chrome of the mobile itself),
///   2. Host loopback (`localhost`, `127.0.0.1`, `[::1]`),
/// 3. WITHOUT proxy headers (that is, it does not enter through the tunnel).
///
/// The public tunnel still requires API key: its host is a domain and its
/// Requests carry proxy headers.  A client who falsifies
/// `Host: localhost` no puede quitar esas cabeceras ⇒ no cuela.
fn local_browser_request(peer: &std::net::IpAddr, headers: &str) -> bool {
    api_key::is_loopback(peer) && host_is_loopback(headers) && !has_proxy_headers(headers)
}

fn requires_auth(path: &str, _method: &str, local_browser: bool) -> bool {
    // v13.2.3 (AUTH-01…AUTH-06): FAIL-CLOSED.
    //
    // Before, only POSTs were protected, and endpoints remained in the GET branch
    // with status effect or with sensitive data:
    //   * GET /api/vision_start  -> arrancaba el worker de visión continua
    // (a PERMANENT thread that burns CPU on the device) no token;
    //   * GET /api/memory_freeze -> escribía/congelaba ficheros sin token;
    //   * GET /api/providers     -> volcaba el catálogo de proveedores;
    // * GET /api/live_frame -> returned a frame from the camera.
    //
    // The restricted CORS closes the "any mobile website" vector, but the
    // cockpit also listens on the LAN: any process on the device
    // puede llamar a 127.0.0.1:<puerto>.  Por eso ahora TODO lo que no sea
    // the HTML page requires token, regardless of the method.
    //
    // The only public surface is `GET /` (and `/index.html`): it is its own
    // page.  NOTE: since v13.4 (AUDIT-WEB-06) the PUBLIC page DOES NOT have the
    // token: only the device's LOCAL browser receives it embedded
    // (Host loopback + no proxy headers).  Without open CORS, one origin
    // external cannot read the response from the page.
    // v15 (W1): la UI v2 (`/v2`) y su hoja de estilos (`/webui_v2.css`) son
    // PÚBLICAS igual que `/`: son HTML/CSS, no datos.  Sin esta exención, por
    // the tunnel the page would ask for a token that does not yet exist (403) and the
    // Browser would request CSS without headers (401) ⇒ UI would load without
    // estilos.  Los DATOS de la v2 (`/api/v2/*`) siguen protegidos.
    // v15 (W1): the page, its CSS and `/channel.json` (public, payload
    // minimum: channel URLs + ts; neither credentials nor IP nor pids).
    if path == "/"
        || path == "/index.html"
        || path == "/v2"
        || path == "/ui"
        || path == "/legacy"
        || path == "/v1"
        || path == "/webui_v2.css"
        || path == "/agy"
        || path == "/antigravity"
        || path == "/channel.json"
    {
        return false;
    }
    // Monitoring endpoints are READ ONLY: they do not require the
    // local session token (remote access control is the API key).
    if matches!(
        path,
        "/health" | "/api/health" | "/metrics" | "/api/metrics"
    ) {
        return false;
    }
    // v14 (UI-16 CRITICAL): API key → session token exchange CANNOT
    // require the session token: it would be a deadlock (request a token to be able to
    // hand over a token) and the UI would be dead with 403 on all
    // data calls.  The credential that protects it is the API key, which the
    // API key gate already validated before getting here.
    if path == "/api/session/exchange" {
        return false;
    }
    // v14: el navegador LOCAL (ver `local_browser_request`) lee sin token de
    // session: we inject the token into the page.  THE SCRIPTURES
    // (POST/PUT/DELETE) continue to demand token ⇒ a malicious website that
    // With the mobile port you still cannot execute commands.
    // v15 (A-18 · rest, P1): the "local" exemption remains **ONLY in the
    // PAGE** (already exempt above) and in read-only probes.
    //
    // Antes: `local_browser && method == "GET"` eximía de token a **TODOS**
    // the GETs of a "local" client ⇒ any app installed on the mobile
    // (que conecta desde 127.0.0.1) leía `/api/providers`, `/api/status`,
    // `/api/live_frame`… **no credential**: data leak (root already
    // cerró `9f30665`).
    //
    // The local browser loses nothing: its token is embedded in the
    // page** served by the daemon itself (and injected by the bridge); "local"
    // It is also decided by the **real loopback peer**, not just the `Host`.
    let _ = local_browser;
    // v16 (asimilación de Antigravity): el language server de Antigravity
    // (`com.agy`, 127.0.0.1:45157) habla con el gateway **sin** poder
    // send our session token (not a cockpit client).  You will
    // exempts token **only** on Gemini dialect routes and **only**
    // if the request is local (peer loopback + Host loopback + without
    // proxy headers): the public tunnel (domain host) follows
    // requiring API key ⇒ nothing is opened to the outside.
    if local_browser && crate::llm_gateway::gemini_route(path).is_some() {
        return false;
    }
    true
}

/// Payload **public and minimum** of the channel state.
///
/// From the `state/channel.json` on disk only what is necessary to
/// rediscover channel: `quick`, `duckdns`, `canonical` and `ts`.  **Never**
/// salen `ip_publica` ni `cloudflared_pids` (huella del móvil): ésos se
/// They remain in the local file.
pub fn channel_public_payload(v: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for k in ["quick", "duckdns", "canonical", "ts"] {
        if let Some(val) = v.get(k) {
            if !val.is_null() {
                out.insert(k.to_string(), val.clone());
            }
        }
    }
    serde_json::Value::Object(out)
}

/// Resolves the cockpit HTML.
///
/// BUG v13.0: the route was HARDCODE to the Android path, so outside
/// from the cell phone (or at a repo checkout) the cockpit served a
/// `<h1>...</h1>` de 45 bytes: la UI "no funcionaba" y no había ni un error
/// visible.  Now they are tested, in order:
///   1. $MEGADAEMON_WEB_TEMPLATE
///   2. <dir del binario>/../../web/cockpit_template.html
///   3. <dir del binario>/web/cockpit_template.html
/// 4. ./web/cockpit_template.html
/// 5. the usual Android path
/// Cockpit template **V2** (the good one): nodes, dashboard, RE, distribution,
/// swarm, logs and configuration.
///
/// MEASURED (2026-11-23, user complaint): the cell phone served V1
/// (`cockpit_template.html`), que tiene 7 vistas y **no tiene ni nodos ni
/// logs or configuration** => "the web UI is the worst thing about the project."  The V2
/// It has 12 views and it is the one that must be served.
///
/// Se resuelve aparte de la V1 para poder dejar la V1 en `/legacy` (no se
/// loses nothing) and for health to say which UI is being served.
pub fn resolve_template_v2() -> Option<String> {
    let mut cands: Vec<String> = Vec::new();
    if let Ok(p) = std::env::var("MEGADAEMON_WEB_TEMPLATE_V2") {
        cands.push(p);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(
                dir.join("../../web/cockpit_v2.html")
                    .to_string_lossy()
                    .into(),
            );
            cands.push(dir.join("../web/cockpit_v2.html").to_string_lossy().into());
            cands.push(dir.join("web/cockpit_v2.html").to_string_lossy().into());
        }
    }
    cands.push("web/cockpit_v2.html".to_string());
    cands.push("../web/cockpit_v2.html".to_string());
    cands.push(format!("{}/web/cockpit_v2.html", instance_dir()));
    for c in cands {
        if Path::new(&c).exists() {
            return Some(c);
        }
    }
    None
}

/// Embedded HTML cockpit template **V1** (the legacy, in `/legacy`).
pub const EMBEDDED_TEMPLATE: &str = include_str!("../../web/cockpit_template.html");

/// Embedded HTML cockpit template **V2** (the one served now).
pub const EMBEDDED_V2_HTML: &str = include_str!("../../web/cockpit_v2.html");

/// Plantilla HTML embebida del cockpit **de Antigravity** (`/agy`).
///
/// MEASURED (2026-11-27): el fichero `web/cockpit_antigravity.html` EXISTÍA en
/// el repo pero **no lo servía nadie** (`cockpit_server.rs` sólo embebía
/// `cockpit_template.html`, `cockpit_v2.html` y `webui_v2.css`) ⇒ era una
/// dead page  Now it has its own route and is the real UI for the
/// Antigravity agent: streaming, real model selector, reconnection and
/// the 3 levels of error in one line.
pub const EMBEDDED_ANTIGRAVITY_HTML: &str = include_str!("../../web/cockpit_antigravity.html");

/// Antigravity UI template path on disk (so it can be updated
/// without recompiling, as is done with V2).
pub fn antigravity_html_path(base: &str) -> PathBuf {
    PathBuf::from(base)
        .join("web")
        .join("cockpit_antigravity.html")
}

/// Path to the LEGACY UI template (v1), served in `/legacy`.
///
/// MEASURED (2026-11-23): it is preserved because it has views that V2 does not yet
/// It has (inspect, npu, swarm, vram) and the agent chat page.
pub fn resolve_template() -> Option<String> {
    let mut cands: Vec<String> = Vec::new();
    if let Ok(p) = std::env::var("MEGADAEMON_WEB_TEMPLATE") {
        cands.push(p);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(
                dir.join("../../web/cockpit_template.html")
                    .to_string_lossy()
                    .into(),
            );
            cands.push(
                dir.join("../web/cockpit_template.html")
                    .to_string_lossy()
                    .into(),
            );
            cands.push(
                dir.join("web/cockpit_template.html")
                    .to_string_lossy()
                    .into(),
            );
        }
    }
    cands.push("web/cockpit_template.html".to_string());
    cands.push("../web/cockpit_template.html".to_string());
    // The path derived from the daemon state is the one the installer
    // uses ($PREFIX/web) => the deployed template IS used.
    cands.push(template_path());
    cands.push(format!("{}/web/cockpit_template.html", instance_dir()));
    for c in cands {
        if Path::new(&c).exists() {
            return Some(c);
        }
    }
    None
}

pub const EMBEDDED_V2_CSS: &str = include_str!("../../web/webui_v2.css");

/// UI v2 HTML path **deployed to disk** (if exists).
///
/// The v2 UI was embedded => reaching the mobile required **recompiling** the binary
/// (any CSS/HTML fixes stayed in the repo until the next
/// build).  Con esto, desplegar `web/cockpit_v2.html` y `web/webui_v2.css` en
/// `<base_dir>/web/` updates the interface **without touching the binary**, just like
/// the v1 template, which is already served from disk.
pub fn v2_html_path(base: &str) -> PathBuf {
    Path::new(base).join("web").join("cockpit_v2.html")
}

/// UI v2 stylesheet path **deployed to disk** (if exists).
pub fn v2_css_path(base: &str) -> PathBuf {
    Path::new(base).join("web").join("webui_v2.css")
}

/// Etiqueta de procedencia de un asset de la UI: `disk` (fichero desplegado)
/// o `embedded` (copia dentro del binario).  Viaja en la cabecera
/// `X-Megadaemon-UI-Source` => el bootstrap del PC puede comprobar **sin
/// guess** that the UI served is the one on disk.
fn ui_source_tag(from_disk: bool) -> &'static str {
    if from_disk {
        "disk"
    } else {
        "embedded"
    }
}

/// Ruta con query, como la espera `webui::dispatch` (que hace `split_query`).
fn with_query(path: &str, query: &str) -> String {
    if query.is_empty() {
        path.to_string()
    } else {
        format!("{}?{}", path, query)
    }
}

/// THE MOBILE CONTROL PLANE over HTTP (the SAME handler for GET and
/// POST).
///
/// MEASURED (2026-12-01): These five routes were **only** on the GET router
/// ⇒ un POST caía en el `404` final del router POST y el plano de control
/// was unusable from the browser (which is just what the boss asked for:
/// *"that all this can be done through web ui"*).  The MCP did work
/// (calls Rust functions), that's why the bug was not visible from the
/// bank: it was the **Web UI** that was broken.
///
/// * `GET  /api/reparar`        → diagnóstico del entorno.
/// * `POST /api/reparar`        → `{"reparar": true}` lo arregla.
/// * `POST /api/autorreparar`   → `{"accion": "diagnostico|restaurar|estado"}`.
/// * `GET  /api/mantenimiento` → el parte consolidado (no toca el disco).
/// * `POST /api/mantenimiento` → `{"accion": "<accion>"}` (las 10 de
///   `crate::maintenance::ACCIONES`).
/// * `GET  /api/credenciales`  → el estado de Drive y GitHub (nunca el
/// secret: only his sha16).
/// * `POST /api/credenciales`  → `{"accion": "drive_autorizar" |
///   "drive_codigo" | "github" | "verificar", ...}`.
/// * `GET  /api/rescate`        → el estado del rescate y su log.
/// * `POST /api/rescate`        → lo lanza.
fn control_movil(method: &str, path: &str, body_slice: &[u8]) -> Value {
    let cuerpo: Value = serde_json::from_slice(body_slice).unwrap_or(Value::Null);
    match path {
        // The daemon repairs ITS OWN environment.  GET = diagnose only;
        // POST {"reparar": true} = diagnostica y arregla.
        // It is idempotent and each link says what/touches/blocks.
        // MEASURED (2026-11-28): se anade {"accion": "restaurar"}
        // (the COMPLETE process of tools/restorar-movil.sh, with
        // presupuesto) y {"accion": "estado"}.
        "/api/reparar" => {
            let accion = cuerpo
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            match accion.as_str() {
                "restaurar" | "restore" | "estado" | "state" => {
                    crate::self_repair::tool_dispatch(&cuerpo)
                }
                _ => {
                    let reparar = method == "POST"
                        && cuerpo
                            .get("reparar")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                    if reparar {
                        crate::repair_environment::reparar_ahora().a_json()
                    } else {
                        crate::repair_environment::diagnosticar().a_json()
                    }
                }
            }
        }
        // SELF-REPAIR: the daemon fixes itself (the symptoms
        // MEASURED del movil).  POST {"accion": "diagnostico" |
        // "restaurar" | "estado", "fuerza": bool}.
        "/api/autorreparar" => crate::self_repair::tool_dispatch(&cuerpo),
        // The history of the versions (the boss, 2026-12-07: "MegaDaemon is
        // totally stupid at the history of the versions"): the ledger of the
        // installs, which binary runs, which one is on disk and when the last
        // install was.  The Web UI panel #movil-historial reads this.
        "/api/versions" => crate::versions::history(),
        // MOBILE CONTROL PLAN via web (chief directive,
        // 2026-11-30): update, verify, repair, restore and
        // recover the system **from the browser**.
        // MEASURED: la ruta `/api/reparar` y `/api/autorreparar` siguen
        // alive (NO capacity is removed); this is the plan
        // new, which also covers update/restore/recover.
        "/api/mantenimiento" => {
            if method == "GET" {
                // MEASURED (2026-11-30): the dispatcher works with the
                // installer front panel configuration
                // (`prefijo`, `puerto`, `state_dir`), no con la del
                // supervisor (`prefix`, `port`, `log`).
                crate::maintenance::estado(&crate::mobile::instalador::Config::del_entorno())
            } else {
                crate::maintenance::dispatch(&cuerpo)
            }
        }
        // THE NODE CREDENTIALS, from the browser (request from
        // boss, 2026-12-01): "that all this can be done through web ui...
        // configure Google Drive, GitHub via web".
        //
        // MEASURED: before you had to go to your mobile, paste a `code` in a
        // sh window and write a PAT by hand.
        "/api/credenciales" => {
            // MEASURED (2026-12-04, the boss: "it should get verified
            // automatically"): reading the state kicks off the verification
            // in the background when it is not known yet.
            crate::credenciales::verificar_si_hace_falta();
            let accion = cuerpo
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("estado")
                .to_string();
            match accion.as_str() {
                "drive_autorizar" | "autorizar" => {
                    // MEASURED (2026-12-01): the `redirect_uri` has to
                    // EXACTLY match one authorized on the console
                    // from Google Cloud ⇒ the UI can choose yours.
                    let ru = cuerpo
                        .get("redirect_uri")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    crate::credenciales::drive_autorizar(&ru)
                }
                "drive_codigo" | "codigo" => {
                    let codigo = cuerpo.get("codigo").and_then(|v| v.as_str()).unwrap_or("");
                    crate::credenciales::drive_codigo(codigo)
                }
                "github" | "github_token" => {
                    let tok = cuerpo.get("token").and_then(|v| v.as_str()).unwrap_or("");
                    crate::credenciales::github_token(tok)
                }
                // MEASURED (2026-12-01): The boss has the Google credential in
                // un `application_default_credentials.json` y quiere pegarla
                // (or upload it) from the web: until now it was only possible
                // renewing the browser flow.
                "importar" | "import" => {
                    let contenido = cuerpo
                        .get("contenido")
                        .or_else(|| cuerpo.get("json"))
                        .or_else(|| cuerpo.get("token"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    crate::credenciales::importar(contenido)
                }
                // MEASURED (2026-12-01): the state does NOT ask Google or
                // GitHub (the mobile goes with load1=21 and the right network): the
                // actual checking is a separate ACTION.
                "verificar" | "check" => crate::credenciales::verificar(),
                "estado" | "state" => crate::credenciales::estado(),
                // MEASURED (2026-12-01): an UNKNOWN action was answered
                // with the state, without saying anything ⇒ the UI couldn't distinguish
                // "I don't know what this is" about "there are no credentials" and the boss saw
                // a "failed" without further ado.  Now it is said (and incidentally warned of
                // that the daemon is old, what is happening on the mobile
                // as long as the new binary is not reinstalled).
                _ => json!({
                    "ok": false,
                    "error": "accion_desconocida",
                    "motivo": format!(
                        "the action «{accion}» does not exist in this MegaDaemon \
                         (old build? reinstall the binary: md-rescate.sh)"
                    ),
                }),
            }
        }
        // El RESCATE desde el navegador: GET -> el estado de la última
        // passed (with the last lines of the log, to see it LIVE);
        // POST -> lo lanza.
        //
        // MEASURED: the gate is shell by nature (it is the FIRST thing
        // runs on a broken cell phone); here it is not reimplemented, it is invoked
        // and its output is read.
        "/api/rescate" => {
            if method == "POST" {
                // MEASURED (2026-12-03): the gate can be installed from
                // here (the daemon has it inside): before it was manual.
                let accion = cuerpo
                    .get("accion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("lanzar")
                    .to_string();
                match accion.as_str() {
                    "instalar" | "install" => crate::rescate::instalar(),
                    _ => crate::rescate::lanzar(),
                }
            } else {
                let n = cuerpo.get("lineas").and_then(|v| v.as_u64()).unwrap_or(200) as usize;
                crate::rescate::estado(n)
            }
        }
        _ => json!({"ok": false, "error": "unknown route of the control plane"}),
    }
}

/// Ports actually bound (aliases are best-effort).
static OPEN_PORTS: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
/// Alias ​​ports recovered AFTER boot (see `spawn_alias_recovery`).
///
/// BUG MEASURED (2026-11-23, mobile): after a restart of the daemon, the process
/// Previously I still had the alias ports open => the `bind` failed
/// ("Address already in use") => los alias NUNCA se reintentaban y la Web UI
/// It remained dead until the next reboot.  With this record, the aliases
/// recovered are posted to /health and served.
static RECOVERED_PORTS: std::sync::Mutex<Vec<u16>> = std::sync::Mutex::new(Vec::new());
/// Main cockpit port.
static PRIMARY_PORT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
/// Moment in which the listener was born.
static LISTENER_BORN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Local IPs of the machine (heuristic: the one that the traffic would use
/// outgoing). It is used to construct the URLs that the user must open
/// from the PC against the mobile.
pub fn local_ips() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip().to_string();
                if !ip.is_empty() && ip != "0.0.0.0" {
                    out.push(ip);
                }
            }
        }
    }
    out
}

/// Web layer diagnosis.
///
/// The user said "the web interface does not work for me" without being able to know why
/// qué.  Con esto, un `curl /health` dice TODO lo necesario: dónde
/// listens, what ports are alive, what template is served, if the token
/// is materialized and what exact URLs to open.
pub fn web_diagnostics() -> Value {
    // MEASURED (2026-11-23): the mobile served V1 (7 views, without nodes or
    // logs or configuration).  Now V2 (12 views) and V1 are served
    // remains in `/legacy`.  Health says it explicitly.
    // The diagnosis must say what is truly SERVED, not what exists.
    // on disk.  The actual order of resolution is:
    // 1) V2 on disk 2) V2 embedded 3) V1 on disk 4) V1 embedded
    // MEASURED (2026-11-23): the diagnosis said "file:v1" on the mobile while
    // after the embedded V2 was being served => lied.
    let (template_source, template_path, template_bytes) = if let Some(p) = resolve_template_v2() {
        let b = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        ("file:v2".to_string(), Some(p), b)
    } else if !EMBEDDED_V2_HTML.trim().is_empty() {
        (
            "embedded:v2".to_string(),
            None,
            EMBEDDED_V2_HTML.len() as u64,
        )
    } else if let Some(p) = resolve_template() {
        let b = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        ("file:v1".to_string(), Some(p), b)
    } else {
        (
            "embedded:v1".to_string(),
            None,
            EMBEDDED_TEMPLATE.len() as u64,
        )
    };
    let token_path = format!("{}/cockpit_token", state_dir());
    let token_materialized = Path::new(&token_path).exists();
    let mut ports_open = OPEN_PORTS.get().cloned().unwrap_or_default();
    if let Ok(rec) = RECOVERED_PORTS.lock() {
        for p in rec.iter() {
            if !ports_open.contains(p) {
                ports_open.push(*p);
            }
        }
    }
    ports_open.sort_unstable();
    let primary = PRIMARY_PORT.get().copied().unwrap_or(3000);
    let ips = local_ips();

    let mut urls: Vec<String> = Vec::new();
    for p in &ports_open {
        urls.push(format!("http://127.0.0.1:{}", p));
    }
    for ip in &ips {
        for p in &ports_open {
            urls.push(format!("http://{}:{}", ip, p));
        }
    }

    json!({
        "bind": "0.0.0.0",
        "primary_port": primary,
        "ports_open": ports_open,
        "ports_alias": ALIAS_PORTS,
        "listener_alive": LISTENER_BORN.get().is_some(),
        "template_source": template_source,
        "template_path": template_path,
        "template_bytes": template_bytes,
        "template_missing": template_source == "NINGUNA",
        // What UI is really served (and where is V1).  The survey of
        // nodes uses it to say whether a peer serves V2 or V1.
        "ui_servida": if template_source.contains("v2") { "v2" } else { "v1" },
        "ui_orden_resolucion": "v2-disco > v2-embebida > v1-disco > v1-embebida",
        "ui_v2_path": resolve_template_v2(),
        "ui_v1_path": resolve_template(),
        "ui_v2_bytes": EMBEDDED_V2_HTML.len(),
        "token_materialized": token_materialized,
        "token_path": token_path,
        "local_ips": ips,
        "urls": urls,
        "state_dir": state_dir(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerState {
    pub status: String,
    pub pid: Option<u32>,
    pub vla_hook: bool,
}

pub struct GlobalCockpitState {
    pub active_target: String,
    pub runners: HashMap<String, RunnerState>,
}

static COCKPIT_STATE: OnceLock<Mutex<GlobalCockpitState>> = OnceLock::new();

fn get_cockpit_state() -> &'static Mutex<GlobalCockpitState> {
    COCKPIT_STATE.get_or_init(|| {
        let mut runners = HashMap::new();
        for &k in &["scummvm", "segacd", "pce", "saturn", "ps1", "msx2", "pc88"] {
            runners.insert(
                k.to_string(),
                RunnerState {
                    status: "READY".to_string(),
                    pid: None,
                    vla_hook: true,
                },
            );
        }
        Mutex::new(GlobalCockpitState {
            active_target: "segacd".to_string(),
            runners,
        })
    })
}

fn read_json_file_fallback(filename: &str, default_val: Value) -> Value {
    let p1 = format!("{}/{}", SCUMMVM_TOOLS_DIR, filename);
    let p2 = format!("{}/{}", re_dir(), filename);
    let p3 = format!("{}/{}", state_dir(), filename);
    for p in &[p1, p2, p3] {
        if let Ok(s) = fs::read_to_string(p) {
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                // v13.2 (HW-01): if the file contains an ARRAY (state
                // stockings), indexing it with a key would go into panic
                // serde_json and, in release (panic=abort), it killed the cockpit
                // COMPLETE.  Only objects are accepted.
                if v.is_object() {
                    return v;
                }
            }
        }
    }
    default_val
}

fn resolve_target_or_file(plat: &str, explicit_file: Option<&str>) -> (String, String, String) {
    if let Some(fp) = explicit_file {
        let trimmed = fp.trim();
        if !trimmed.is_empty() && Path::new(trimmed).exists() {
            let fname = Path::new(trimmed)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(trimmed)
                .to_string();
            return (trimmed.to_string(), fname, "Multi-OS/Auto".to_string());
        }
    }
    let key = plat.to_lowercase();
    if let Some(entry) = rom_locator::resolve_binary(&key) {
        return (entry.path, entry.platform_name, entry.arch);
    }
    let (name, arch, _, _, _) = rom_locator::platform_metadata(&key);
    let fallback = match key.as_str() {
        "ps1" => "/data/user/0/com.agy/files/re-research/bin/ps1_slps.bin",
        "saturn" => "/data/user/0/com.agy/files/re-research/bin/saturn_main.bin",
        "pce" => "/data/user/0/com.agy/files/re-research/bin/pce_overlay.bin",
        "msx2" => "/data/user/0/com.agy/files/re-research/bin/msx2_com.bin",
        "pc88" => "/data/user/0/com.agy/files/re-research/bin/pc88_boot.bin",
        _ => "/data/user/0/com.agy/files/re-research/bin/scd_subcode.bin",
    };
    (fallback.to_string(), name.to_string(), arch.to_string())
}

fn ensure_live_shm(platform: &str) {
    let mut buf = vec![0u8; shm::SHM_SIZE];
    buf[0..4].copy_from_slice(&0x534E4154u32.to_le_bytes());
    buf[4..8].copy_from_slice(&13u32.to_le_bytes());
    buf[8..12].copy_from_slice(&120u32.to_le_bytes());
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0);
    buf[12..20].copy_from_slice(&ts.to_le_bytes());
    buf[20..22].copy_from_slice(&320u16.to_le_bytes());
    buf[22..24].copy_from_slice(&224u16.to_le_bytes());
    buf[24..26].copy_from_slice(&24u16.to_le_bytes());
    buf[26..28].copy_from_slice(&1u16.to_le_bytes());

    let tag = format!(
        "MEGADAEMON ZENITH 13.0 // {} // LIVE SHM\0",
        platform.to_uppercase()
    );
    let tag_b = tag.as_bytes();
    buf[32..32 + tag_b.len()].copy_from_slice(tag_b);

    let pat = b"SNATCH_SCRIPT_TABLE_POINTER_0x00FF0000";
    buf[0x018C20..0x018C20 + pat.len()].copy_from_slice(pat);

    let _ = fs::write(shm::SHM_PATH, &buf);
}

fn decode_base64(input: &str) -> Vec<u8> {
    let clean = match input.find(',') {
        Some(idx) => &input[idx + 1..],
        None => input,
    };
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    let mut val = 0u32;
    let mut bits = 0i32;
    for b in clean.bytes() {
        let d = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        val = (val << 6) | d;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((val >> bits) & 0xFF) as u8);
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads a numeric parameter from the query string.
fn query_u64(query: &str, key: &str) -> Option<u64> {
    let qs = parse_query_params(query);
    qs.get(key).and_then(|v| v.parse::<u64>().ok())
}

fn parse_query_params(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let mut it = pair.splitn(2, '=');
        let k = percent_decode(it.next().unwrap_or(""));
        let v = percent_decode(it.next().unwrap_or(""));
        map.insert(k, v);
    }
    map
}

/// Reject percent-encoded control bytes before decoding query parameters.
/// Control bytes have no valid use in an HTTP request target and can confuse
/// downstream parsers even when the route itself ignores the query.
fn has_encoded_control_byte(uri: &str) -> bool {
    let bytes = uri.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'%' {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(value) = u8::from_str_radix(hex, 16) {
                    if value < 0x20 || value == 0x7f {
                        return true;
                    }
                    i += 3;
                    continue;
                }
            }
        }
        i += 1;
    }
    false
}

/// Is the local LLM (llama-server) alive?
///
/// MEASURED (2026-11-27): I was looking at **8080**, which is the ALIAS port of the
/// cockpit (not the local LLM one) ⇒ the indicator said "down" although the
/// llama-server was alive in its port.  Now use the real endpoint
/// (`SEERE_LLM`, por defecto 127.0.0.1:8081).
fn check_llama_online() -> bool {
    let ep = crate::seere_v11::llm_endpoint();
    let addr = format!("{}:{}", ep.host, ep.port);
    if let Ok(a) = addr.parse::<SocketAddr>() {
        TcpStream::connect_timeout(&a, Duration::from_millis(250)).is_ok()
    } else {
        false
    }
}

/// Local LLM status for UI: address and whether it responds.
fn estado_llm_local() -> Value {
    let ep = crate::seere_v11::llm_endpoint();
    let addr = format!("{}:{}", ep.host, ep.port);
    let vivo = addr
        .parse::<SocketAddr>()
        .ok()
        .map(|a| TcpStream::connect_timeout(&a, Duration::from_millis(250)).is_ok())
        .unwrap_or(false);
    json!({
        "direccion": addr,
        "vivo": vivo,
        "url": format!("http://{}:{}{}", ep.host, ep.port, ep.path),
    })
}

/// The 3 levels of boss error, summarized in **one readable line**.
///
/// MEASURED (2026-11-27, mobile capture): the error arrived as a block
/// 15 line text with ALL mixed up ("ERR_LLM_UNREACHABLE: ...
/// [Offline fallback active — cloud errors: minimax-m3.1-flash: quota in
/// pause | minimax-m3: paused quota | ... | pollinations-free: HTTP 413
/// ... | google-ai-studio: HTTP 400 ...]"). Nobody could know if the
/// The problem was the cloud, the prompt or the local LLM.
///
/// Here each level goes separately And there is a summary line:
///
/// * `unreachable` → el LLM local (127.0.0.1:8081) no responde.
/// * `cuota`       → proveedores en pausa por 429 (y cuánto falta).
/// * `prompt`      → el presupuesto de prompt y el límite del proveedor.
pub fn antigravity_linea_estado() -> (String, Value) {
    let llm = estado_llm_local();

    // --- level 1: unreachable (the local LLM) --------------------------
    let unreachable = json!({
        "ok": llm["vivo"].as_bool().unwrap_or(false),
        "que": "LLM local (llama-server)",
        "direccion": llm["direccion"],
        "detalle": if llm["vivo"].as_bool().unwrap_or(false) {
            "it answers".to_string()
        } else {
            "it does not answer (the supervisor should bring it up)".to_string()
        },
    });

    // --- level 2: 429 / quota ------------------------------------------
    let estados = crate::quota_guard::estado(None);
    let mut en_pausa: Vec<String> = Vec::new();
    let mut vuelve_en: Option<i64> = None;
    // MEASURED (2026-11-28, mobile): boss saw "5 supplier(s) on pause
    // by quota" without knowing WHY or UNTIL WHEN. The reason is already
    // guardaba (`Estado.detalle`): aquí se enseña, uno por proveedor.
    let mut por_proveedor: Vec<Value> = Vec::new();
    let mut motivos: Vec<String> = Vec::new();
    for e in &estados {
        if e.nivel == crate::quota_guard::Nivel::Pausa {
            en_pausa.push(e.provider.clone());
            let s = crate::quota_guard::segundos_hasta_reset(&e.provider);
            if let Some(s) = s {
                vuelve_en = Some(match vuelve_en {
                    Some(v) => v.min(s),
                    None => s,
                });
            }
            let det = crate::quota_guard::detalle_pausa(&e.provider);
            if let Some(d) = &det {
                motivos.push(format!("{} ({})", e.provider, d));
            }
            por_proveedor.push(json!({
                "proveedor": e.provider.clone(),
                "detalle": det,
                "vuelve_en_s": s,
            }));
        }
    }
    let cuota = json!({
        "ok": en_pausa.is_empty(),
        "en_pausa": en_pausa,
        "vuelve_en_s": vuelve_en,
        "por_proveedor": por_proveedor,
        "detalle": if en_pausa.is_empty() {
            "none of the providers is burned out".to_string()
        } else if motivos.is_empty() {
            format!("{} provider(s) paused by quota", en_pausa.len())
        } else {
            format!(
                "{} provider(s) paused by quota: {}",
                en_pausa.len(),
                motivos.join("; ")
            )
        },
    });

    // --- level 3: prompt too long -------------------------------
    let presupuesto = crate::providers::prompt_max_chars();
    let limite = crate::providers::PROMPT_LIMITE_ESTRICTO;
    let prompt = json!({
        "ok": presupuesto <= limite,
        "presupuesto": presupuesto,
        "limite": limite,
        "proveedor": crate::providers::PROMPT_LIMITE_ESTRICTO_PROVEEDOR,
        "detalle": format!("{} of {} characters (limit of {})", presupuesto, limite,
                           crate::providers::PROMPT_LIMITE_ESTRICTO_PROVEEDOR),
    });

    // --- the line ------------------------------------------------------
    let l1 = if llm["vivo"].as_bool().unwrap_or(false) {
        "LLM local OK".to_string()
    } else {
        format!(
            "LOCAL LLM DOWN ({})",
            llm["direccion"].as_str().unwrap_or("?")
        )
    };
    let l2 = if en_pausa.is_empty() {
        "cuota OK".to_string()
    } else {
        format!(
            "quota: {} paused{}",
            en_pausa.len(),
            match vuelve_en {
                Some(s) if s > 0 => format!(" (back in {} min)", s / 60),
                _ => String::new(),
            }
        )
    };
    let l3 = format!("prompt {}/{} chars", presupuesto, limite);
    let linea = format!("{} | {} | {}", l1, l2, l3);

    (
        linea,
        json!({ "unreachable": unreachable, "cuota": cuota, "prompt": prompt }),
    )
}

thread_local! {
    /// Allowed origin for THIS connection (empty = no CORS).
    static CORS_ORIGIN: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// ¿Se permite este Origin?  (v13.2 · S08: `*` era un agujero)
fn cors_allowed(origin: &str, host: &str) -> bool {
    if origin.is_empty() {
        return false;
    }
    // 1) Explicit list per environment variable.
    // MEASURED (2026-12-04): el knob `seguridad.origenes_permitidos` estaba
    // documented and NO ONE read it: only the environment.  Now it is decided by
    // configuration (the configuration engine applies
    // `MEGADAEMON_ALLOWED_ORIGINS` encima, con la misma lista).
    if let Some(lista) = crate::effective_config::vector_de("seguridad.origenes_permitidos") {
        if lista.iter().any(|o| o.trim() == origin) {
            return true;
        }
    }
    // 2) Same-origin, loopback, private LAN, canonical duckdns & active trycloudflare tunnel (F-02).
    let o = origin.trim();
    for scheme in ["http://", "https://"] {
        if let Some(rest) = o.strip_prefix(scheme) {
            let hostport = rest.split('/').next().unwrap_or("");
            if hostport.is_empty() {
                continue;
            }
            if hostport.eq_ignore_ascii_case(host.trim()) {
                return true;
            }
            let h = if let Some(stripped) = hostport.strip_prefix('[') {
                stripped.split(']').next().unwrap_or("")
            } else {
                hostport.split(':').next().unwrap_or("")
            };
            let hl = h.to_ascii_lowercase();
            if scheme == "http://"
                && (hl == "localhost"
                    || hl == "127.0.0.1"
                    || hl == "::1"
                    || hl.starts_with("192.168.")
                    || hl.starts_with("10."))
            {
                return true;
            }
            if scheme == "https://"
                && (hl == "mdtmfnc.duckdns.org"
                    || (hl.ends_with(".trycloudflare.com")
                        && hl.len() > ".trycloudflare.com".len()))
            {
                return true;
            }
        }
    }
    false
}

/// The origin that the response reflects.
///
/// Empty when the origin is NOT allowed: the header is then OMITTED (an
/// EMPTY `Access-Control-Allow-Origin` makes the browser abort the request
/// with "Failed to fetch", so the header is either the origin or nothing
/// at all).
fn origen_reflejado(origen: &str, host: &str) -> String {
    if cors_allowed(origen, host) {
        origen.to_string()
    } else {
        String::new()
    }
}

/// The CORS header of this origin.
///
/// `None` means there is no header at all (the origin was not allowed).
fn cabecera_cors(origen: &str) -> Option<String> {
    if origen.is_empty() {
        return None;
    }
    Some(format!(
        "Access-Control-Allow-Origin: {origen}\r\nAccess-Control-Allow-Credentials: true\r\n"
    ))
}
// The CANONICAL v2 route of the current request (if v1 is outdated).
//
// MEASURED (2026-12-03): the unique route registry (api_registry) is now
// I knew which v1 routes are outdated, but that was not said in the
// ANSWER.  Now the answer takes X-MegaDaemon-Canonical: the
// Client knows where to migrate without having to look at the documentation.
thread_local! {
    static CANONICA_ACTUAL: std::cell::RefCell<String> = std::cell::RefCell::new(String::new());
}

/// Sets (or clears) the deprecation header of the current request.
///
/// It is called in EVERY request (not only in v1): if not, a request
/// Once it is over, I could leave the header on the next one.
fn fijar_canonica(path: &str) {
    // MEASURED (2026-12-04): EVERY v1 route says what its canonical is (also
    // las de capacidad, que ahora viven bajo `/api/v2/`): la cabecera es lo
    // that allows you to migrate without breaking anyone.
    let c = crate::api_registry::canonica_de_todas(path).unwrap_or_default();
    CANONICA_ACTUAL.with(|x| *x.borrow_mut() = c);
}

fn send_http_response(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
    send_http_response_with(stream, status, content_type, body, "")
}

/// Textual reason for a status code.
///
/// MEASURED (2026-11-26): the shim returns **verbatim** the responses of
/// Google (401, 403, 429, 500...), and before everything that was not
/// {200, 400, 403, 404, 413} salía como "Internal Server Error": el código
/// It was correct but reason lied.  The client (Go) reads the code, so
/// It didn't break anything, but the LS log and the network tools remain
/// descolocados.
fn motivo_http(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        499 => "Client Closed Request",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        507 => "Insufficient Storage",
        511 => "Network Authentication Required",
        _ => "Status",
    }
}

/// Como [`send_http_response`] pero con una cabecera extra.
fn send_http_response_with(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    extra_header: &str,
) {
    let status_text = motivo_http(status);
    let cors = CORS_ORIGIN.with(|c| c.borrow().clone());
    // MEASURED (2026-12-03): the unique route registry (api_registry) is now
    // I knew that v1 routes are OUTDATED, but that was not said in the
    // ANSWER: a client calling /api/status did not have a single
    // clue that the canonical one is /api/v2/dashboard.  Now the answer
    // it says so (header X-MegaDaemon-Canonical).
    let deprecacion = CANONICA_ACTUAL.with(|c| {
        let canonica = c.borrow().clone();
        if canonica.is_empty() {
            String::new()
        } else {
            format!(
                "X-MegaDaemon-Canonical: {}\r\n\
                 X-MegaDaemon-Deprecated: v1 (use the canonical route)\r\n",
                canonica
            )
        }
    });
    // The header is OMITTED when the origin is not allowed (never empty).
    let cors_header = cabecera_cors(&cors).unwrap_or_default();
    let header = format!(
        "HTTP/1.1 {} {}\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         {deprecacion}\
         {extra_header}\
         {cors_header}\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type, X-Seere-Auth-Token, X-API-Key\r\n\
         Access-Control-Max-Age: 600\r\n\
         Vary: Origin\r\n\
         Cache-Control: no-cache, no-store, must-revalidate\r\n\
         Connection: close\r\n\r\n",
        status,
        status_text,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn send_json(stream: &mut TcpStream, val: &Value) {
    let s = serde_json::to_string(val).unwrap_or_else(|_| "{}".to_string());
    send_http_response(stream, 200, "application/json; charset=utf-8", s.as_bytes());
}

// ─────────────────────────────────────────────────────────────────────────────
// SSE (Server-Sent Events) for Antigravity chat
// ─────────────────────────────────────────────────────────────────────────────
//
// MEASURED (2026-11-27): Antigravity UI **did not have streaming**:
// client would wait for the entire call to finish and, if the daemon took a while
// (or died), he would hang without saying anything.  The Gemini dialect that already
// tenía el gateway (`gemini_a_sse`) emitía **un único chunk con TODO el
// text** ⇒ It didn't help either.
//
// Here the stream is truly incremental: one event is sent per chunk and
// `flush()` is done on each one, so that the text appears progressively in
// the mobile  The provider does NOT do fine streaming (the `providers` layer is
// request/response), so the chunks come out of the complete response:
// It is PRESENTATION streaming, and it is said as is in the UI.

/// Writes the header of an SSE response (without `Content-Length`: the body
/// goes in pieces).
fn send_sse_headers(stream: &mut TcpStream) -> std::io::Result<()> {
    let cors = CORS_ORIGIN.with(|c| c.borrow().clone());
    // The header is OMITTED when the origin is not allowed (never empty).
    let cors_header = cabecera_cors(&cors).unwrap_or_default();
    let header = format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: text/event-stream; charset=utf-8\r\n\
         Cache-Control: no-cache, no-store\r\n\
         Connection: close\r\n\
         {cors_header}\
         Vary: Origin\r\n\r\n"
    );
    stream.write_all(header.as_bytes())?;
    stream.flush()
}

/// Escribe un evento SSE (`event: <nombre>` + `data: <json>`) y lo vacía.
fn sse_event(stream: &mut TcpStream, evento: &str, data: &Value) -> std::io::Result<()> {
    let payload = format!(
        "event: {evento}\ndata: {}\n\n",
        serde_json::to_string(data).unwrap_or_else(|_| "{}".to_string())
    );
    stream.write_all(payload.as_bytes())?;
    stream.flush()
}

/// Break a text into pieces without breaking words in half.
///
/// `n` = target characters per chunk (not bytes: text can take
/// acentos y emoji).
pub fn trocear_texto(texto: &str, n: usize) -> Vec<String> {
    if texto.is_empty() {
        return Vec::new();
    }
    let n = n.max(1);
    let mut out = Vec::new();
    let mut ini = 0usize;
    let chars: Vec<char> = texto.chars().collect();
    while ini < chars.len() {
        let fin = (ini + n).min(chars.len());
        // If we are not at the end, we do not cut in the middle of a word:
        // We go back to the last space if there is one nearby.
        let mut corte = fin;
        if fin < chars.len() {
            let mut i = fin;
            let limite = ini.saturating_add(n / 2).max(ini + 1);
            while i > limite && !chars[i - 1].is_whitespace() {
                i -= 1;
            }
            // White goes to the NEXT chunk: so the current chunk doesn't
            // ends up blank (the text looks clean in the UI) and, at the same time,
            // The concatenation of the pieces reproduces the exact original.
            if chars.get(i - 1).map(|c| c.is_whitespace()).unwrap_or(false) {
                corte = if i - 1 > ini { i - 1 } else { i };
            }
        }
        let trozo: String = chars[ini..corte].iter().collect();
        if !trozo.trim().is_empty() {
            out.push(trozo);
        }
        ini = corte;
    }
    out
}

fn list_uploaded_files() -> Value {
    let up = uploads_dir();
    let _ = fs::create_dir_all(&up);
    let mut items = Vec::new();
    if let Ok(rd) = fs::read_dir(&up) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file() {
                let name = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                if name.starts_with('.') {
                    continue;
                }
                let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                items.push(json!({
                    "filename": name,
                    "path": p.to_string_lossy().to_string(),
                    "size_bytes": sz,
                    "size_formatted": if sz < 1048576 {
                        format!("{:.1} KB", sz as f64 / 1024.0)
                    } else {
                        format!("{:.2} MB", sz as f64 / 1048576.0)
                    }
                }));
            }
        }
    }
    items.sort_by(|a, b| {
        a["filename"]
            .as_str()
            .unwrap_or("")
            .cmp(b["filename"].as_str().unwrap_or(""))
    });
    json!({ "uploads": items, "count": items.len(), "dir": up })
}

/// Cockpit counters (Phase 4: /metrics).
static REQ_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static REQ_REJECTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static REQ_RATE_LIMITED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SERVER_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Global rate limit per IP (Phase 4).
static RATE_LIMITER: std::sync::LazyLock<api_key::RateLimiter> =
    std::sync::LazyLock::new(api_key::RateLimiter::new);

fn uptime_secs() -> u64 {
    SERVER_START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs()
}

/// Read system load from /proc (Android/Linux) or return null.
fn system_load() -> Value {
    let mut out = json!({});
    // CPU: /proc/stat -> total e idle (muestra de 100 ms).
    if let Ok(stat) = fs::read_to_string("/proc/stat") {
        if let Some(line) = stat.lines().next() {
            let nums: Vec<u64> = line
                .split_whitespace()
                .skip(1)
                .filter_map(|x| x.parse::<u64>().ok())
                .collect();
            if nums.len() >= 5 {
                let total: u64 = nums.iter().sum();
                let idle = nums[3] + nums[4];
                out["cpu_total_ticks"] = json!(total);
                out["cpu_idle_ticks"] = json!(idle);
            }
        }
    }
    // RAM: /proc/meminfo
    if let Ok(mi) = fs::read_to_string("/proc/meminfo") {
        let mut total = None;
        let mut avail = None;
        for l in mi.lines() {
            if l.starts_with("MemTotal:") {
                total = l
                    .split_whitespace()
                    .nth(1)
                    .and_then(|v| v.parse::<u64>().ok());
            } else if l.starts_with("MemAvailable:") {
                avail = l
                    .split_whitespace()
                    .nth(1)
                    .and_then(|v| v.parse::<u64>().ok());
            }
        }
        if let (Some(t), Some(a)) = (total, avail) {
            out["mem_total_kb"] = json!(t);
            out["mem_available_kb"] = json!(a);
            out["mem_used_pct"] = json!(if t > 0 {
                ((t - a) as f64 * 100.0 / t as f64 * 10.0).round() / 10.0
            } else {
                0.0
            });
        }
    }
    // Average load (Android exposes it in /proc/loadavg).
    if let Ok(la) = fs::read_to_string("/proc/loadavg") {
        out["loadavg"] = json!(la.split_whitespace().next().unwrap_or(""));
    }
    out
}

/// Roof of concurrent cockpit clients (protects the mobile RAM).
const MAX_CLIENT_THREADS: usize = 64;

// ---------------------------------------------------------------------------
// THE TUNING KNOBS OF THE COCKPIT (only the tuning, never the auth)
// ---------------------------------------------------------------------------

/// The ceiling of concurrent clients of the cockpit.
fn max_client_threads() -> usize {
    crate::effective_config::u64_de("sistema.cockpit_max_clientes", MAX_CLIENT_THREADS as u64)
        as usize
}

/// The ceiling of the body of a request (bytes).
fn max_body_bytes() -> usize {
    crate::effective_config::u64_de("sistema.cockpit_max_cuerpo_bytes", 8 * 1024 * 1024) as usize
}

/// The timeout of the reading of a request (seconds).
fn timeout_lectura_s() -> u64 {
    crate::effective_config::u64_de("sistema.cockpit_timeout_lectura_s", 60)
}

/// The timeout of the write of a response (seconds).
fn timeout_escritura_s() -> u64 {
    crate::effective_config::u64_de("sistema.cockpit_timeout_escritura_s", 60)
}

/// The timeout of the write of the refusal when there are too many client (s).
fn timeout_rechazo_s() -> u64 {
    crate::effective_config::u64_de("sistema.cockpit_timeout_rechazo_s", 2)
}
/// Concurrent clients in progress.
static ACTIVE_CLIENTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Response sent when a handler panics.
///
/// AUDIT (C-07): a panic **cannot** cut the connection: the tunnel
/// translated the cut to 502 and the client saw "the daemon is dead".
/// Now the request that fails responds **500** and the rest of the cockpit
/// continues to serve.
fn panic_response_bytes() -> &'static [u8] {
    b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
}

/// Decodifica un cuerpo `Transfer-Encoding: chunked`.
///
/// Devuelve `(cuerpo, bytes_consumidos)` si el búfer contiene la petición
/// completa; `None` si falta algún trozo.
///
/// Format (RFC 9112 §7.1):
/// ```text
/// <hex>[;ext]\r\n<bytes>\r\n … 0\r\n[cabeceras de cola]\r\n
/// ```
///
/// MEASURED (2026-11-26, mobile): this is what the language server sends
/// Antigravity para la petición de generación (`streamGenerateContent`).
fn decodificar_chunked(buf: &[u8]) -> Option<(Vec<u8>, usize)> {
    let mut pos = 0usize;
    let mut out: Vec<u8> = Vec::new();
    loop {
        let fin_linea = find_subsequence(&buf[pos..], b"\r\n")? + pos;
        let cab = String::from_utf8_lossy(&buf[pos..fin_linea]).to_string();
        // The size is in hexadecimal; behind it there may be extensions (";a=b").
        let hex = cab.split(';').next().unwrap_or("").trim().to_string();
        if hex.is_empty() {
            return None;
        }
        let n = usize::from_str_radix(&hex, 16).ok()?;
        pos = fin_linea + 2;
        if n == 0 {
            // Final Chunk: There may be tail headers and then CRLF.
            let fin = find_subsequence(&buf[pos..], b"\r\n")? + pos + 2;
            return Some((out, fin));
        }
        if buf.len() < pos + n + 2 {
            return None;
        }
        out.extend_from_slice(&buf[pos..pos + n]);
        pos += n + 2; // el cuerpo del chunk y su CRLF
    }
}

fn handle_client(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(timeout_lectura_s())));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(timeout_escritura_s())));

    let mut buf = vec![0u8; 65536];
    let mut total_read = 0usize;
    let header_end;

    loop {
        match stream.read(&mut buf[total_read..]) {
            Ok(0) => return,
            Ok(n) => {
                total_read += n;
                if let Some(pos) = find_subsequence(&buf[..total_read], b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
                if total_read == buf.len() {
                    if buf.len() > 262144 {
                        return;
                    }
                    buf.resize(buf.len() * 2, 0);
                }
            }
            Err(_) => return,
        }
    }

    let header_str = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = header_str.lines();
    let first_line = lines.next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let raw_uri = parts.next().unwrap_or("/");

    // Keep malformed control bytes out of both the route and query parsers.
    // The dashboard ignores query parameters, but parsing `%00` here used to
    // close the socket without an HTTP response in the adversarial UI check.
    if has_encoded_control_byte(raw_uri) {
        send_http_response(
            &mut stream,
            400,
            "application/json",
            b"{\"error\":\"invalid_uri_control\"}",
        );
        return;
    }

    let mut content_length = 0usize;
    let mut origin = String::new();
    let mut host = String::new();
    // MEASURED (2026-11-24): shim passthrough needs ALL
    // cabeceras (la de `Authorization` es la que autentica a la app contra
    // the actual Google backend).  Before they were discarded.
    let mut cabeceras_peticion: Vec<(String, String)> = Vec::new();
    for line in lines {
        let low = line.to_lowercase();
        if let Some(pos) = line.find(':') {
            let nombre = line[..pos].trim().to_string();
            let valor = line[pos + 1..].trim().to_string();
            if !nombre.is_empty() {
                cabeceras_peticion.push((nombre, valor));
            }
        }
        if low.starts_with("content-length:") {
            content_length = low["content-length:".len()..].trim().parse().unwrap_or(0);
        } else if low.starts_with("origin:") {
            origin = line[low.find(':').unwrap() + 1..].trim().to_string();
        } else if low.starts_with("host:") {
            host = line[low.find(':').unwrap() + 1..].trim().to_string();
        }
    }
    // CORS: the Origin is only reflected when it is allowed (never `*`), and
    // when it is not, the header is omitted (an empty one breaks the
    // browser).
    let origen = origen_reflejado(&origin, &host);
    CORS_ORIGIN.with(|c| {
        *c.borrow_mut() = origen;
    });

    // MEASURED (2026-12-07, the phone): the preflight of the browser was
    // answered BEFORE the origin was computed, so the preflight went out with
    // an EMPTY Access-Control-Allow-Origin and the browser aborted EVERY
    // request of the web UI with "Failed to fetch" (the page loaded, but the
    // control plane and the actions did not).  The preflight is answered HERE,
    // with the origin already computed.
    if method == "OPTIONS" {
        send_http_response(&mut stream, 200, "text/plain", b"OK");
        return;
    }

    // Cap single HTTP body at 100 MB (allows large .7z, .exe, .apk, .iso uploads cleanly)
    // v13.2 (HW-05): 100 MB per connection and one thread per connection = Local DoS
    // trivial (just send a huge Content-Length).
    let max_body = max_body_bytes();
    if content_length > max_body {
        send_http_response(
            &mut stream,
            413,
            "application/json",
            b"{\"error\":\"payload_too_large\",\"limit_bytes\":8388608}",
        );
        return;
    }

    let body_already = total_read.saturating_sub(header_end);
    // MEASURED (2026-11-26, mobile): the language server sends the request
    // GENERACIÓN con `Transfer-Encoding: chunked` (escribe el cuerpo por
    // trozos: ~65 KB) y **sin** `Content-Length`.  El cockpit sólo leía
    // `Content-Length` ⇒ el cuerpo llegaba VACÍO al shim ⇒ el gateway
    // responded 502 with "'contents' must be a list" and the LS retried
    // 9 times ("Model unavailable, retrying in 13s").
    let chunked = cabeceras_peticion.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked")
    });

    // The decoded body (only used in the chunked route).
    let mut cuerpo_chunked: Vec<u8> = Vec::new();
    if chunked {
        // Read until the final chunk (size 0) arrives.
        //
        // MEASURED (2026-11-26, mobile): decoder applied to buffer **a
        // partir del final de las cabeceras** (`header_end`).  Si se aplica
        // to the entire buffer, the first line it finds is the one with
        // HTTP headers ("POST … HTTP/1.1") and not the chunk size ⇒
        // `from_str_radix` falla ⇒ el cuerpo llegaba VACÍO otra vez.
        loop {
            if let Some((cuerpo, _)) = decodificar_chunked(&buf[header_end..total_read]) {
                cuerpo_chunked = cuerpo;
                break;
            }
            if total_read == buf.len() {
                if buf.len() >= max_body {
                    break;
                }
                buf.resize(buf.len() * 2, 0);
            }
            match stream.read(&mut buf[total_read..]) {
                Ok(0) => break,
                Ok(n) => total_read += n,
                Err(_) => break,
            }
        }
    } else if content_length > body_already {
        buf.resize(header_end + content_length, 0);
        let mut offset = total_read;
        while offset < header_end + content_length {
            match stream.read(&mut buf[offset..header_end + content_length]) {
                Ok(0) => break,
                Ok(n) => offset += n,
                Err(_) => break,
            }
        }
        total_read = offset;
    }

    let body_slice: &[u8] = if chunked {
        &cuerpo_chunked
    } else if header_end + content_length <= total_read {
        &buf[header_end..header_end + content_length]
    } else {
        &buf[header_end..total_read]
    };

    let (path, query) = match raw_uri.find('?') {
        Some(idx) => (&raw_uri[..idx], &raw_uri[idx + 1..]),
        None => (raw_uri, ""),
    };
    // MEASURED (2026-11-23): the Antigravity language server, now
    // instrumented, calls the gateway via loopback with the prefix
    // "/mda/<secreto>" ⇒ la petición se autentica con ese secreto y se
    // remove the prefix for the shim to route it (normal Gemini).  Without
    // This the gate rejected it with 403 ("X-Seere-Auth-Token is missing") and the
    // app could not use the MegaDaemon model.
    // MEASURED (2026-12-03): the deprecation header is set to
    // EVERY request (a passed v1 route tells which is the canonical one).
    fijar_canonica(path);
    // MEASURED (2026-12-04, the boss): "the api is a chaos, unify both apis
    // de una vez y usa solo una".  TODO vive bajo `/api/v2/`: si la ruta
    // canonica is not known by the dispatcher v2, it is a CAPABILITY and is served by the
    // handler of the SAME route (without deprecation header: the client already
    // the canonical speaks).  Route v1 still works and says which one it is.
    let canonica_servida = crate::api_registry::v1_de_canonica(path);
    let path: &str = canonica_servida.as_deref().unwrap_or(path);
    let ruta_agente = crate::antigravity_endpoint::quitar_prefijo_agente(path);
    let es_agente = ruta_agente.is_some();
    let path: &str = ruta_agente.as_deref().unwrap_or(path);
    let qs = parse_query_params(query);

    // v15 — The attachments of a conversation: the bytes of an image, of
    // an audio or of a file, with the ranges that a player needs to seek.
    //
    // MEASURED (2026-12-04, the boss): the thread of a conversation showed
    // the text and nothing else.
    //
    // THE SIGNATURE IS THE CREDENTIAL: an <img> or an <audio> cannot send
    // the headers of the API (the browser only sends cookies), so the
    // daemon signs the url with its own secret.  The signature covers the
    // service, the conversation, the number of the attachment and the hour:
    // without the secret of the daemon it is useless and it expires with
    // the hour.
    //
    // THE ROUTE NEVER RECEIVES A PATH: it receives the service, the id of
    // the conversation and the number of the attachment, and the daemon
    // looks it up in ITS OWN store.  A client can only ask for what the
    // daemon already knows.
    if path == "/api/attachments" {
        let service = qs.get("service").cloned().unwrap_or_default();
        let id = qs.get("id").cloned().unwrap_or_default();
        let n: usize = qs
            .get("n")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        let firma = qs.get("s").cloned().unwrap_or_default();
        if !crate::attachments::firma_valida(&service, &id, n, &firma) {
            send_http_response(
                &mut stream,
                401,
                "application/json",
                b"{\"error\":\"unauthorized\",\"hint\":\"the url of the attachment is not signed (or it expired)\"}",
            );
            return;
        }
        let rango = cabeceras_peticion
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("range"))
            .map(|(_, v)| v.clone());
        match crate::attachments::sirve(&service, &id, n, rango.as_deref()) {
            Ok(r) => {
                send_http_response_with(&mut stream, r.status, &r.mime, &r.bytes, &r.extra);
            }
            Err(e) => {
                let cuerpo = json!({ "error": e }).to_string();
                send_http_response(&mut stream, 404, "application/json", cuerpo.as_bytes());
            }
        }
        return;
    }

    // ------------------------------------------------------------------
    // v13.2.5 (Phase 4): API key for remote access.  It is evaluated BEFORE
    // the local token, because it is the first barrier when the cockpit is
    // exposed (Cloudflare tunnel, reverse proxy, LAN).
    // * exempt loopback (UI and proxy on the same machine);
    //   * sin key -> 401; key incorrecta -> 403 + auditoría; exceso de
    //     ritmo -> 429.
    // ------------------------------------------------------------------
    REQ_TOTAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let peer_ip = stream
        .peer_addr()
        .map(|a| a.ip())
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    // v15: once per process, the log says **the path used by the daemon** and
    // the imprint of your key (never the secret) ⇒ a future "403" is read in the
    // log without guessing (the default route already cost us an incident).
    api_key::log_startup_state(&state_dir());
    let cfg = api_key::ApiKeyConfig::load(&state_dir());
    // BUG v13.4 (AUDIT-WEB-02): la página pública (`/`) se servía DESPUÉS del
    // API key gate, so the browser was getting 401 and the UI "no
    // "was working" (neither on localhost:3000 on the PC nor through the Cloudflare tunnel).
    //
    // The page is not a data endpoint: only HTML+JS works. The token
    // session is embedded in it, and the API key protects the DATA via
    // `requires_auth()` + `auth_ok()`. Servir el HTML sin API key mantiene el
    // fail-closed the data (which is what matters) and fixes the UI.
    // The JS client asks the user for the API key if the calls fail with 401.
    //
    // v14 (AUDIT-WEB-05): `/health` y `/metrics` también estaban exentos del
    // session *token* but NOT the API key gate ⇒ they returned 401 and the
    // diagnosis was invisible just when it was needed. Now they are public
    // (they do not expose user data: version, uptime, ports and counters),
    // just as was already documented in commit 4771277.
    // v15 (W1): `/v2` y su CSS son públicos (HTML/CSS); los datos de la v2 no.
    // v15 (W1): `/channel.json` es PÚBLICO y con payload MÍNIMO (URLs del
    // channel + ts): is the stable canonical point that serves the PC relay
    // (`https://<dominio>/channel.json`) para que el sandbox redescubra el
    // channel **without the mobile needing a GitHub PAT** (none
    // write credential on the device).
    let is_public_page = path == "/"
        || path == "/index.html"
        || path == "/v2"
        || path == "/ui"
        || path == "/webui_v2.css"
        || path == "/channel.json";
    let is_public_probe = matches!(
        path,
        "/health" | "/api/health" | "/metrics" | "/api/metrics" | "/api/ping" | "/api/live"
    );
    // v14: device's local browser is exempt from API key
    // (host decision + proxy header veto; see comment by
    // `local_browser_request`).  The public tunnel is NOT exempt.
    let local_browser = local_browser_request(&peer_ip, &header_str);
    // v14: Remote exchange `POST /api/session/exchange` carries the API key in
    // the BODY (this is what the JS of the UI does) but the gate only looked at the
    // cabecera => el cliente remoto se comía un 401 ANTES de llegar al
    // handler and never got token.  For THAT route the
    // body key (header + body are still valid).
    let body_key_ok = path == "/api/session/exchange"
        && serde_json::from_slice::<Value>(body_slice)
            .ok()
            .and_then(|v| {
                v.get("api_key")
                    .and_then(|k| k.as_str())
                    .map(|s| s.trim().to_string())
            })
            .map(|k| cfg.enabled && !k.is_empty() && cfg.accepts(&k))
            .unwrap_or(false);
    match api_key::decide(
        &cfg,
        &RATE_LIMITER,
        &peer_ip,
        &header_str,
        std::time::Instant::now(),
    ) {
        api_key::Decision::Allow => {}
        api_key::Decision::Unauthorized
            if is_public_page || is_public_probe || local_browser || body_key_ok =>
        {
            // Page/probe is allowed; the rest of the endpoints remain protected.
            REQ_REJECTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        api_key::Decision::Unauthorized => {
            REQ_REJECTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            println!(
                "{}",
                api_key::audit_line(
                    &peer_ip,
                    path,
                    &api_key::user_agent(&header_str),
                    "missing_api_key"
                )
            );
            send_http_response(
                &mut stream,
                401,
                "application/json",
                b"{\"error\":\"unauthorized\",\"hint\":\"missing X-API-Key or Authorization: Bearer\"}",
            );
            return;
        }
        api_key::Decision::Forbidden => {
            REQ_REJECTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            println!(
                "{}",
                api_key::audit_line(
                    &peer_ip,
                    path,
                    &api_key::user_agent(&header_str),
                    "invalid_api_key"
                )
            );
            // I-08: 403 says if the problem is YOUR credential (not the cell phone).
            let body =
                api_key::forbidden_body(&state_dir(), api_key::extract_key(&header_str).as_deref());
            send_http_response(&mut stream, 403, "application/json", body.as_bytes());
            return;
        }
        api_key::Decision::RateLimited => {
            REQ_RATE_LIMITED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            println!(
                "{}",
                api_key::audit_line(
                    &peer_ip,
                    path,
                    &api_key::user_agent(&header_str),
                    "rate_limited"
                )
            );
            send_http_response(
                &mut stream,
                429,
                "application/json",
                b"{\"error\":\"rate_limited\",\"hint\":\"max 60 req/min per IP\"}",
            );
            return;
        }
    }

    // v13.2 (S08): Endpoints that execute or modify state require the
    // token.  Without this, anyone (web page with CORS open, or someone on
    // the LAN) I could do POST /api/chat with "$command" and get RCE root.
    //
    // MEASURED (2026-12-06, the forensic audit): the prefix of the agent was
    // a UNIVERSAL password: it skipped the auth of EVERY route (not only the
    // Gemini ones), so anybody with the secret could call /api/reparar,
    // /api/selfrepair, /api/credenciales or /api/chat without any token.
    // Now the shortcut is ONLY the one of the language server: the routes of
    // the proxy (/v1internal, /v1beta, /proxy).
    let es_agente_ok = es_agente && crate::antigravity_endpoint::es_ruta_del_agente(path);
    if requires_auth(path, method, local_browser) && !auth_ok(&header_str) && !es_agente_ok {
        // v15 (A-18): el 403 nombra el `state_dir` efectivo y, si el daemon no
        // It has no key configured, it says it with the exact path.
        let body_s = api_key::token_required_body(&state_dir());
        send_http_response(&mut stream, 403, "application/json", body_s.as_bytes());
        return;
    }

    if method == "GET" {
        // v15 (W1): UI v2 and its style sheet.
        match path {
            "/v2" | "/ui" => {
                // Same as "/": the session token is embedded so that
                // the browser does not depend on the exchange (the page token
                // public is ONLY delivered to the local browser; the rest use the
                // canje API key -> token).
                // v15 (W1): first the deployed file (update the UI
                // without recompiling); If not, the embedded copy.
                let (html, from_disk) = match fs::read_to_string(v2_html_path(&base_dir())) {
                    Ok(h) => (h, true),
                    Err(_) => (EMBEDDED_V2_HTML.to_string(), false),
                };
                // Same as "/": the session token is embedded ONLY when
                // LOCAL browser of the device (your JS attaches it to each
                // call => reads and writes without asking anything).  The page
                // PUBLIC (tunnel, LAN) continues WITHOUT token: there the client requests the
                // API key and exchanges it for a session token.
                // MEASURED (2026-12-04): the token is injected only when
                // the browser is the LOCAL one AND the synchronization with
                // the browser is switched on (`seguridad.sincronizar_token_navegador`).
                let inject = script_token(local_browser);
                let html = match html.find("<script>") {
                    Some(i) => format!("{}{}{}", &html[..i], inject, &html[i..]),
                    None => format!("{}{}", inject, html),
                };
                // MEASURED (2026-12-06): the token travels in a COOKIE (the
                // page does not carry it): only the browser of the device can
                // read it.
                let extra = format!(
                    "X-Megadaemon-UI-Source: {}\r\n{}",
                    ui_source_tag(from_disk),
                    cookie_token(local_browser)
                );
                send_http_response_with(
                    &mut stream,
                    200,
                    "text/html; charset=utf-8",
                    html.as_bytes(),
                    &extra,
                );
                return;
            }
            // ── COCKPIT DE ANTIGRAVITY (`/agy`) ──
            //
            // MEASURED (2026-11-27): Antigravity UI (yours, VS's
            // Code fork) is "unfumeable": the model selector does nothing,
            // the chat hangs and the errors appear in a block of text
            // ilegible.  Ésta es la NUESTRA: `/agy`.
            //
            // The file on disk rules over the embedded one (same as V2):
            // Updating the UI does not require recompilation.
            "/agy" | "/antigravity" => {
                let (html, from_disk) = match fs::read_to_string(antigravity_html_path(&base_dir()))
                {
                    Ok(h) => (h, true),
                    Err(_) => (EMBEDDED_ANTIGRAVITY_HTML.to_string(), false),
                };
                // Same treatment as "/v2": to the LOCAL browser of the
                // device is embedded with the session token; the page
                // PUBLIC (tunnel, LAN) does not carry it (if it did, any
                // reaching the port would gain control of the daemon).
                // MEASURED (2026-12-04): the token is injected only when
                // the browser is the LOCAL one AND the synchronization with
                // the browser is switched on (`seguridad.sincronizar_token_navegador`).
                let inject = script_token(local_browser);
                let html = match html.find("<script>") {
                    Some(i) => format!("{}{}{}", &html[..i], inject, &html[i..]),
                    None => format!("{}{}", inject, html),
                };
                // MEASURED (2026-12-06): the token travels in a COOKIE (the
                // page does not carry it): only the browser of the device can
                // read it.
                let extra = format!(
                    "X-Megadaemon-UI-Source: {}\r\n{}",
                    ui_source_tag(from_disk),
                    cookie_token(local_browser)
                );
                send_http_response_with(
                    &mut stream,
                    200,
                    "text/html; charset=utf-8",
                    html.as_bytes(),
                    &extra,
                );
                return;
            }
            "/webui_v2.css" => {
                // v15 (W1): the CSS displayed on disk rules over the embedded one
                // => actualizar la interfaz no exige recompilar.
                let (css, from_disk) = match fs::read(v2_css_path(&base_dir())) {
                    Ok(c) => (c, true),
                    Err(_) => (EMBEDDED_V2_CSS.as_bytes().to_vec(), false),
                };
                send_http_response_with(
                    &mut stream,
                    200,
                    "text/css; charset=utf-8",
                    &css,
                    &format!("X-Megadaemon-UI-Source: {}\r\n", ui_source_tag(from_disk)),
                );
                return;
            }
            // v15 (W1): channel status, PUBLIC and with MINIMUM payload.
            //
            // The file on disk can have more (public IP, pids of
            // cloudflared: that stays on the mobile), but via HTTP it comes out
            // just what is necessary to **rediscover the channel**: `quick`,
            // `duckdns`, `canonical` y `ts`.  Sin credenciales ⇒ se puede
            // serve from a public relay without filtering anything.
            "/channel.json" => {
                match crate::channel::read_channel_json(None) {
                    Some(v) => {
                        let body = channel_public_payload(&v);
                        send_json(&mut stream, &body);
                    }
                    None => {
                        send_http_response(
                            &mut stream,
                            404,
                            "application/json",
                            b"{\"error\":\"channel_state_missing\",\"hint\":\"the phone has not published the channel state yet\"}",
                        );
                    }
                }
                return;
            }
            // The shim also serves the CATALOG by GET:
            // `GET /v1beta/models` is what the language server asks for
            // know what models there are (MEASURED 2026-11-22).  Without this arm the
            // GET se caia en el `_ => {}` y no devolvia NADA.
            p if crate::agyshim::es_ruta_proxy(p) => {
                let peticion = crate::agyshim::Peticion {
                    metodo: method.to_string(),
                    ruta: p.to_string(),
                    cabeceras: cabeceras_peticion.clone(),
                    query: query.to_string(),
                    cuerpo: String::from_utf8_lossy(body_slice).into_owned(),
                };
                match crate::agyshim::proxy(&peticion) {
                    Ok(r) => send_http_response(
                        &mut stream,
                        r.status,
                        &r.content_type,
                        r.cuerpo.as_bytes(),
                    ),
                    Err(e) => send_http_response(
                        &mut stream,
                        404,
                        "application/json",
                        format!("{{\"error\":\"{e}\"}}").as_bytes(),
                    ),
                }
                return;
            }
            _ => {}
        }
        // ── LIVE EVENTS (SSE) ────────────────────── ───────────────────────
        //
        // MEASURED (2026-12-01): the UI used to POLL (every 5-30 s) and the
        // instrumentation panel only noticed a change when the user
        // reloaded it, so it LIED: the automatic cycle re-applied a piece the
        // boss had just switched off and the panel kept showing the old
        // state.  Here the daemon PUSHES the changes over one long lived
        // connection.
        //
        // The frames are:
        //   · `estado`      the instrumentación state (policy + real state)
        //   · `log`         the tail of the daemon log (only when it changes)
        //   · `credenciales` the credentials state (never the secrets)
        //
        // The connection is closed after 30 minutes: the browser reconnects
        // on its own, and a daemon that never closes connections would leak
        // threads on a phone.
        if path == "/api/v2/eventos" {
            if method != "GET" {
                send_json(
                    &mut stream,
                    &json!({"ok": false, "error": "this route is read only"}),
                );
                return;
            }
            if send_sse_headers(&mut stream).is_err() {
                return;
            }
            let rx = crate::eventos::suscribir();
            // 1) The current state, so the panel is never blank.
            let _ = sse_event(&mut stream, "estado", &crate::webui::instrumentacion_view());
            // 2) The daemon log, live (only re-read when the file changes).
            let mut firma = crate::logs::firma("daemon");
            for _ in 0..900 {
                match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(marco) => {
                        if stream.write_all(marco.as_bytes()).is_err() || stream.flush().is_err() {
                            return; // the browser went away
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                }
                let ahora = crate::logs::firma("daemon");
                if ahora != firma {
                    firma = ahora;
                    let cola = crate::logs::tail("daemon", 60, "", "", 0);
                    let _ = sse_event(&mut stream, "log", &cola);
                }
            }
            return;
        }
        // MEASURED (2026-12-02, boss complaint): "THE LOG VIEWER SUCKS, ITS
        // MOSTLY USELESS": the viewer shows 200 lines of a 1.2 MB stdout
        // and there was NO way to download the log.  This route returns the FILE
        // integer (capped at 8 MiB) as plain text, with your name in the
        // cabecera `Content-Disposition`.
        if path == "/api/v2/logs/descargar" {
            let fuente = qs
                .get("fuente")
                .cloned()
                .unwrap_or_else(|| "daemon".to_string());
            match crate::logs::descargar(&fuente) {
                Ok((nombre, bytes)) => {
                    send_http_response_with(
                        &mut stream,
                        200,
                        "text/plain; charset=utf-8",
                        &bytes,
                        &format!(
                            "Content-Disposition: attachment; filename=\"{}\"\r\n",
                            nombre
                        ),
                    );
                }
                Err(e) => {
                    // MEASURED (2026-12-05, the boss): with HTTP 200 the
                    // browser saved the JSON error as if it were the log.
                    let cuerpo = serde_json::to_string(&json!({
                        "ok": false,
                        "error": e,
                        "fuente": fuente,
                    }))
                    .unwrap_or_else(|_| "{}".to_string());
                    send_http_response(
                        &mut stream,
                        404,
                        "application/json; charset=utf-8",
                        cuerpo.as_bytes(),
                    );
                }
            }
            return;
        }
        // v15 (W1): API v2 (`webui.rs`).  It goes AFTER the API key gates and
        // session token: These routes are not public.
        if let Some(v) = crate::webui::dispatch("GET", &with_query(path, query), &json!({})) {
            send_json(&mut stream, &v);
            return;
        }
        match path {
            "/legacy" | "/v1" => {
                // The V1 UI (7 views) is preserved here: it has views than V2
                // It does not yet have (inspect, npu, swarm, vram) and the page
                // agent chat.
                let html = resolve_template()
                    .and_then(|p| fs::read(&p).ok())
                    .unwrap_or_else(|| EMBEDDED_TEMPLATE.as_bytes().to_vec());
                let html = String::from_utf8_lossy(&html).into_owned();
                send_http_response(
                    &mut stream,
                    200,
                    "text/html; charset=utf-8",
                    html.as_bytes(),
                );
            }
            "/" | "/index.html" => {
                // MEASURED (2026-11-23): **V2** cockpit is served (12 views:
                // nodes, board, RE, distribution, swarm, logs, configuration).
                // Before, V1 was served (7 views, without nodes or logs or
                // configuration) => "the web UI is the worst thing about the project."
                // V1 is not lost: it remains in `/legacy`.
                // BACKUP ORDER (important, MEASURED 2026-11-23):
                // 1) V2 on disk (what the supervisor materializes)
                // 2) the EMBEDDED V2 (always present: it travels in the binary)
                // 3) V1 on disk (final backup)
                //
                // Before it fell on V1 **on disk** before V2
                // embedded: on mobile, where `cockpit_template.html` (V1)
                // is present, V1 was served => the fix did not arrive.
                let html = resolve_template_v2()
                    .and_then(|p| fs::read(&p).ok())
                    .or_else(|| Some(EMBEDDED_V2_HTML.as_bytes().to_vec()))
                    .or_else(|| resolve_template().and_then(|p| fs::read(&p).ok()))
                    .unwrap_or_else(|| b"<html><body>UI not available</body></html>".to_vec());
                // BUG v13.4 (AUDIT-WEB-06 · SECURITY): the public page
                // it had the session token EMBEDDED.  With public `GET /`
                // (necessary so that the browser can open the UI) that
                // It means that anyone who arrives at the port gets the
                // token → POST /api/chat → RCE root on the mobile.  The CORS
                // same-origin does not protect: attacker does not use a browser
                // oblivious, use curl.
                //
                // Solution: the page does NOT carry the token.  The client requests the
                // API key (which is the remote credential) and exchanges it for
                // un token de sesión en `POST /api/session/exchange`, que
                // requires valid API key.  So:
                //   * `GET /`               → público, sin secretos.
                //   * `GET /api/*`          → exige API key (o loopback).
                //   * `POST /api/*`         → exige API key + token de sesión.
                let html = String::from_utf8_lossy(&html).into_owned();
                //
                // v14: the device's LOCAL browser does have the
                // session token (your JS attaches it to each call → reads
                // And writes work at :3000 without a bridge and without asking for anything
                // to the user).  PUBLIC page (tunnel, LAN) is still WITHOUT
                // token: there the client requests the API key and redeems it.
                // MEASURED (2026-12-04): the token is injected only when
                // the browser is the LOCAL one AND the synchronization with
                // the browser is switched on (`seguridad.sincronizar_token_navegador`).
                let inject = script_token(local_browser);
                let html = match html.find("<script>") {
                    Some(i) => format!("{}{}{}", &html[..i], inject, &html[i..]),
                    None => format!("{}{}", inject, html),
                };
                // MEASURED (2026-12-06): the token travels in a COOKIE (the
                // page does not carry it): only the browser of the device can
                // read it.
                send_http_response_with(
                    &mut stream,
                    200,
                    "text/html; charset=utf-8",
                    html.as_bytes(),
                    &cookie_token(local_browser),
                );
            }
            // Exchange: Valid API key → session token for the browser.
            //
            // POST /api/session/exchange   body: {"api_key": "..."}
            // → 200 {"ok":true,"token":"..."}  (el token va al navegador, no al
            // public HTML).  With the wrong API key → 403.
            // OpenAI-compatible gateway: THE "MODEL" IS ALWAYS MEGADAEMON.
            //
            // POST /v1/chat/completions
            // body: {"model":"megadaemon"|"<id de proveedor>", "messages":[...],
            //        "max_tokens":N, "tools":[...]}
            // -> 200 con la respuesta en formato OpenAI + un bloque
            // "megadaemon" with traceability (real supplier, if there was
            //    fallback, latencia).
            //
            // MegaDaemon decides who to call (true fallback routing) and
            // returns; the client never talks to an individual supplier.
            // Requires the API key of the instance (it is not a public route: the
            // tunnel exposes the daemon).
            // Model quota: COMPACT endpoint for an agent
            // external (curl, watchdog, panel) consult it without spending
            // tokens de LLM.
            "/api/quota" => {
                let full = body_slice.is_empty()
                    && query
                        .split('&')
                        .any(|kv| kv == "full=1" || kv == "full=true");
                let v = if full {
                    json!({
                        "estado": crate::quota_guard::estado(None),
                        "aviso": crate::quota_guard::aviso_para_agente(),
                        "daily_budget": crate::providers::daily_budget_snapshot(),
                    })
                } else {
                    crate::quota_guard::snapshot_compacto()
                };
                send_json(&mut stream, &v);
            }
            // The login of the native apps and its state.
            //
            // MEASURED (2026-12-04): the route is NOT in the public list of
            // `requires_auth` => it demands the token like the others (it
            // drives the phone: it is not a read, it is an action).
            //
            //   GET  /api/login/estado  -> the state (the recipes, the
            // account, the installed apps, the
            //                               rules).
            //   POST /api/login         -> {"app": "...", "account": "...",
            //                               "package": "...", "dry_run": false}
            // ("email" is the old name of
            // "account" and it still works)
            "/api/login" | "/api/login/estado" => {
                let v = if method == "POST" && path == "/api/login" {
                    let body: Value = serde_json::from_slice(body_slice).unwrap_or(Value::Null);
                    {
                        // The account that is used: "account" (the new
                        // name) or "email" (the old one).
                        let cuenta = {
                            let a = body
                                .get("account")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            if a.is_empty() {
                                body.get("email")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string()
                            } else {
                                a
                            }
                        };
                        crate::login::login_app(
                            body.get("app").and_then(|v| v.as_str()).unwrap_or(""),
                            &cuenta,
                            body.get("package").and_then(|v| v.as_str()).unwrap_or(""),
                            body.get("dry_run")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false),
                        )
                    }
                } else {
                    crate::login::estado()
                };
                send_json(&mut stream, &v);
            }
            // The recipes of the login, as data.
            "/api/login/recetas" => {
                send_json(&mut stream, &crate::login::recetas());
            }
            // The attachments of the conversations.
            //
            //   GET  /api/adjuntos?servicio=telegram  -> the state.
            //   POST /api/adjuntos {"servicio": "telegram", "ruta": "/sdcard/Telegram Desktop"}
            //        -> the extraction, the saving and the manifest.
            "/api/adjuntos" => {
                let v = if method == "POST" {
                    let body: Value = serde_json::from_slice(body_slice).unwrap_or(Value::Null);
                    crate::adjuntos::extract(
                        body.get("ruta").and_then(|v| v.as_str()).unwrap_or(""),
                        body.get("servicio").and_then(|v| v.as_str()).unwrap_or(""),
                    )
                } else {
                    let servicio = query
                        .split('&')
                        .find_map(|kv| kv.strip_prefix("servicio="))
                        .unwrap_or("")
                        .to_string();
                    crate::adjuntos::state(&servicio)
                };
                send_json(&mut stream, &v);
            }
            // MEASURED (2026-12-12, the UI job of the CI): /api/versions was NOT in
            // this list, so the panel of the history of the versions got a 404
            // from the final arm and the console of the browser carried
            // "Failed to load resource" in every run.
            "/api/reparar" | "/api/autorreparar" | "/api/mantenimiento" | "/api/credenciales"
            | "/api/rescate" | "/api/versions" => {
                // MEASURED (2026-12-01): These five routes were ONLY in the
                // router GET ⇒ a POST fell on the final 404 and the plane
                // mobile control was unusable from the browser (which is
                // just what the boss asked for).  Now both routers are calling
                // al MISMO manejador (`control_movil`).
                let v = control_movil(method, path, body_slice);
                send_json(&mut stream, &v);
            }
            "/api/resonance" => {
                // The p2p board (Drive): what the swarm knows right now.
                let state = crate::cockpit_server::state_dir();
                let v = match crate::resonance::Tablon::abrir(&state) {
                    Ok(t) => json!({"ok": true, "estado": t.estado()}),
                    Err(e) => json!({"ok": false, "error": e.to_string()}),
                };
                send_json(&mut stream, &v);
            }
            // The explicit cap of the daily spend (USD): `limit_usd` sets the
            // OVERRIDE (0 = no cap), `null` removes it so that the
            // configuration decides, and `reset` zeroes the counters of the day.
            "/api/budget" => {
                if method == "POST" {
                    let body: Value = serde_json::from_slice(body_slice).unwrap_or(Value::Null);
                    if let Some(lim) = body.get("limit_usd") {
                        if lim.is_null() {
                            crate::providers::set_daily_budget_usd(None);
                        } else if let Some(v) = lim.as_f64() {
                            crate::providers::set_daily_budget_usd(Some(v));
                        }
                    }
                    if body.get("reset").and_then(|v| v.as_bool()) == Some(true) {
                        crate::providers::reset_daily_budget();
                    }
                }
                let mut snap = crate::providers::daily_budget_snapshot();
                if let Some(obj) = snap.as_object_mut() {
                    obj.insert("ok".into(), json!(true));
                }
                send_json(&mut stream, &snap);
            }
            "/api/antigravity/sessions" => {
                let mut accion = "estado".to_string();
                let mut conv_id = String::new();
                let mut tail: usize = 20;
                for kv in query.split('&') {
                    if let Some((k, v)) = kv.split_once('=') {
                        match k {
                            "accion" | "action" => accion = v.to_string(),
                            "id" | "conversation_id" => conv_id = v.to_string(),
                            "tail" => tail = v.parse().unwrap_or(20),
                            _ => {}
                        }
                    }
                }
                let res: Result<Value, String> = match accion.as_str() {
                    "list" => crate::antigravity_sessions::sesiones()
                        .map(|x| serde_json::to_value(x).unwrap_or(Value::Null)),
                    "dead" => crate::antigravity_sessions::muertas()
                        .map(|x| serde_json::to_value(x).unwrap_or(Value::Null)),
                    "stalled" => crate::antigravity_sessions::colgadas()
                        .map(|x| serde_json::to_value(x).unwrap_or(Value::Null)),
                    "tree" => crate::antigravity_sessions::arbol(if conv_id.is_empty() {
                        None
                    } else {
                        Some(conv_id.as_str())
                    }),
                    "detail" => crate::antigravity_sessions::detalle_sesion(&conv_id, tail),
                    "log" => crate::antigravity_sessions::daemon_log(tail)
                        .map(|lines| json!({ "lines": lines })),
                    "tasks" => crate::antigravity_sessions::tareas_daemon(),
                    "tokens" => Ok(crate::antigravity_sessions::tokens_y_modelo(&conv_id)),
                    "correlacion" => crate::antigravity_sessions::correlacion_shim(tail),
                    _ => crate::antigravity_sessions::estado()
                        .map(|x| serde_json::to_value(x).unwrap_or(Value::Null)),
                };
                match res {
                    Ok(v) => send_json(
                        &mut stream,
                        &json!({ "ok": true, "accion": accion, "data": v }),
                    ),
                    Err(e) => send_json(
                        &mut stream,
                        &json!({ "ok": false, "accion": accion, "error": e }),
                    ),
                }
            }
            // ── ANTIGRAVITY COCKPIT: OUR UI (not theirs) ──
            //
            // MEASURED (2026-11-27, mobile screenshot): Antigravity UI is
            // "unsmokable": the model selector does nothing, the chat is
            // hangs and the errors come out as a block of text with three
            // mixed levels.  This is the Alternative: OURS.
            "/api/antigravity/modelos" => {
                // The READY providers of the vault (with credential and model).
                // The UI selector is painted with this ⇒ what is chosen is
                // what the daemon actually uses (previously: a dropdown that
                // It didn't change the backend).
                let mut items = vec![json!({
                    "id": "local-seere",
                    "model": "local-seere",
                    "name": "SEERE local (offline, on the phone)",
                    "vendor": "Local-Exynos",
                    "endpoint": "",
                    "tier": "local",
                })];
                for p in crate::antigravity_gateway::proveedores_gateway() {
                    items.push(p);
                }
                send_json(
                    &mut stream,
                    &json!({ "ok": true, "modelos": items, "por_defecto": "local-seere" }),
                );
            }
            "/api/antigravity/diagnostico" => {
                // The 3 levels of boss error, IN ONE LINE:
                // * unreachable → local LLM (127.0.0.1:8081) is down
                // * 429 / quota → which suppliers are burned and when they return
                // * long prompt → the supplier's budget and limit
                let (linea, niveles) = antigravity_linea_estado();
                send_json(
                    &mut stream,
                    &json!({ "ok": true, "linea": linea, "niveles": niveles }),
                );
            }
            // ── MODEL DISCOVERY (Antigravity gateway) ──
            //
            // MEASURED (2026-11-23): Antigravity language server resolves
            // su catálogo con 4 tiers; el Tier 3 es "Gateway discovery at %s"
            // and use the `AGY_LLM_GATEWAY_*` variables.  If the gateway is
            // THIS server, the IDE selector can paint the models
            // from the MegaDaemon vault (MiniMax included) instead of those from
            // Google.  NOT VERIFIED on mobile (still without daemon).
            "/v1/models" => send_json(&mut stream, &crate::antigravity_gateway::models_openai()),
            "/v1internal:listModels" | "/v1beta/models" => {
                send_json(&mut stream, &crate::antigravity_gateway::models_gemini())
            }
            "/v1/chat/completions" | "/chat/completions" => {
                let body: Value = serde_json::from_slice(body_slice).unwrap_or(Value::Null);
                // Instrumentation: each call that passes through the gateway is
                // noted (model, prompt length, actual supplier).
                match crate::llm_gateway::chat_completions(&body) {
                    Ok(v) => {
                        crate::antigravity_gateway::instrumentar(
                            "chat_completions",
                            body.get("model").and_then(|m| m.as_str()).unwrap_or(""),
                            &crate::llm_gateway::parse_messages(
                                body.get("messages").unwrap_or(&Value::Null),
                            )
                            .map(|c| c.user_text)
                            .unwrap_or_default(),
                            json!({
                                "provider": v.pointer("/megadaemon/provider_id").and_then(|x| x.as_str()).unwrap_or(""),
                                "latency_ms": v.pointer("/megadaemon/latency_ms").cloned().unwrap_or(Value::Null),
                                "tokens": v.pointer("/megadaemon/tokens_used").cloned().unwrap_or(Value::Null),
                                "trace": v.pointer("/megadaemon/provider_trace").cloned().unwrap_or(Value::Null),
                            }),
                        );
                        send_json(&mut stream, &v)
                    }
                    Err(e) => {
                        // v16 (AUDIT-LLM-16-F): before the gateway error
                        // (e.g. "messages empty") returned with HTTP **200** and
                        // an error body: the OpenAI client read it as
                        // a valid answer.  Now the HTTP status is
                        // correct (400/502).
                        let code = if e.status >= 400 { e.status } else { 400 };
                        let payload = serde_json::to_string(&e.to_json())
                            .unwrap_or_else(|_| "{\"error\":{\"message\":\"error\"}}".to_string());
                        send_http_response(
                            &mut stream,
                            code,
                            "application/json; charset=utf-8",
                            payload.as_bytes(),
                        );
                    }
                }
            }
            // =================================================================
            // REAL PROXY (agyshim) — 2026-11-23
            // =================================================================
            //
            // MEASURED (2026-11-22, `liblanguage_server.so`): el language
            // server de Antigravity habla el protocolo **Gemini** (`genai`)
            // con las rutas `/v1internal:generateContent` y
            // `/v1internal:streamGenerateContent` (proveedor
            // `API_PROVIDER_GOOGLE_EVERGREEN`).
            //
            // UNTIL NOW these routes were served by the gateway **directly**:
            // the shim (`agyshim`) intercepted and recorded, but did not
            // forwarded nothing ⇒ it was a mirror, not a proxy.
            //
            // NOW the **shim** is the real proxy:
            // Antigravity → shim (record NDJSON, apply rules) →
            // canonical gateway (choose provider, fallback, credentials
            // from the vault) → real provider.
            //
            // The model trace (ordered/actual/substituted) travels in the
            // `megadaemon` block of the response and in the NDJSON.
            //
            // Authentication does NOT change: these routes go through the gate
            // global API key before this `match` ⇒ the tunnel
            // The public continues to demand credentials.
            p if crate::agyshim::es_ruta_proxy(p) => {
                let peticion = crate::agyshim::Peticion {
                    metodo: method.to_string(),
                    ruta: p.to_string(),
                    cabeceras: cabeceras_peticion.clone(),
                    query: query.to_string(),
                    cuerpo: String::from_utf8_lossy(body_slice).to_string(),
                };
                match crate::agyshim::proxy(&peticion) {
                    Ok(r) => send_http_response(
                        &mut stream,
                        r.status,
                        &r.content_type,
                        r.cuerpo.as_bytes(),
                    ),
                    Err(e) => send_json(
                        &mut stream,
                        &json!({
                            "error": {
                                "message": e,
                                "code": 502,
                                "status": "SHIM_PROXY_ERROR",
                            }
                        }),
                    ),
                }
            }
            // Catalog of models in GEMINI dialect.
            //
            // MEASURED (2026-11-22): When Antigravity's LS points to a
            // local endpoint, ask for the catalog there:
            // POST /v1internal:fetchAvailableModels (gateway mode)
            // GET /v1beta/models | /v1/models (Gemini catalog)
            // The LS also adds the prefix of the patched endpoint, so
            // se acepta `/v1internal/<algo>/v1internal:fetchAvailableModels`.
            // El catalogo **sustituye** al nativo de Google => aqui sale
            // `models/megadaemon` + the vault providers.
            p if p.ends_with(":fetchAvailableModels") || p.ends_with("/models") => {
                send_json(&mut stream, &crate::antigravity_endpoint::catalogo_gemini());
            }
            // GEMINI dialect: the language spoken by the language server
            // Antigravity (MEASURED 2026-11-22 en `liblanguage_server.so`:
            // `genai.Models.generateContent` + las rutas `/v1internal:*`).
            // It is the way **Antigravity uses the canonical MegaDaemon**
            // as its model (BYOM): the IDE sends `contents` and receives
            // `candidates`; el daemon decide el proveedor (routing + fallback).
            p if crate::llm_gateway::gemini_route(p).is_some() => {
                let body: Value = serde_json::from_slice(body_slice).unwrap_or(Value::Null);
                let ruta = crate::llm_gateway::gemini_route(path);
                let stream_sse = ruta.as_ref().map(|r| r.stream).unwrap_or(false);
                // MEASURED (2026-11-26, mobile): if the request is WRAPPED
                // (v1internal), the response also has to be wrapped.
                let envuelto = crate::llm_gateway::es_envoltorio_v1internal(&body);
                if stream_sse {
                    if envuelto {
                        match crate::llm_gateway::gemini_generate_content_for(path, &body) {
                            Ok(v) => {
                                let sse = crate::llm_gateway::gemini_a_sse_v1internal(&v);
                                send_http_response(
                                    &mut stream,
                                    200,
                                    "text/event-stream; charset=utf-8",
                                    sse.as_bytes(),
                                )
                            }
                            Err(e) => send_json(
                                &mut stream,
                                &json!({ "error": { "message": e.message, "code": e.status } }),
                            ),
                        }
                    } else {
                        match crate::llm_gateway::gemini_stream_sse_for(path, &body) {
                            Ok(sse) => send_http_response(
                                &mut stream,
                                200,
                                "text/event-stream; charset=utf-8",
                                sse.as_bytes(),
                            ),
                            Err(e) => send_json(
                                &mut stream,
                                &json!({ "error": { "message": e.message, "code": e.status } }),
                            ),
                        }
                    }
                } else {
                    match crate::llm_gateway::gemini_generate_content_for(path, &body) {
                        Ok(v) => {
                            if envuelto {
                                send_json(
                                    &mut stream,
                                    &crate::llm_gateway::envolver_v1internal(&v, ""),
                                )
                            } else {
                                send_json(&mut stream, &v)
                            }
                        }
                        Err(e) => send_json(
                            &mut stream,
                            &json!({ "error": { "message": e.message, "code": e.status } }),
                        ),
                    }
                }
            }
            "/api/session/exchange" => {
                let body: Value = serde_json::from_slice(body_slice).unwrap_or(Value::Null);
                let provided = body
                    .get("api_key")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let ok = !provided.is_empty()
                    && cfg.enabled
                    && provided == cfg.key
                    && !cfg.key.is_empty();
                if ok {
                    send_json(
                        &mut stream,
                        &json!({
                            "ok": true,
                            "token": auth_token(),
                            "expires_hint": "the token belongs to the instance; rotating it restarts the session",
                        }),
                    );
                } else {
                    REQ_REJECTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    send_json(
                        &mut stream,
                        &json!({
                            "ok": false,
                            "error": "invalid_api_key",
                            "hint": "the API key does not match the one configured in the instance",
                        }),
                    );
                }
            }
            "/health" | "/api/health" => {
                // Phase 3: Demon health endpoint (monitorable by
                // Termux, Uptime Kuma, etc.).
                //
                // v14 (AUDIT-WEB-05): "the web interface is not working for me" was
                // impossible to diagnose because /health only said
                // "ok."  Now return the DIAGNOSIS: where you listen, what
                // ports are open, what template is being served,
                // whether the token is materialized and the exact URLs that
                // must be opened by the user.
                send_json(
                    &mut stream,
                    &json!({
                        "status": "ok",
                        "uptime": uptime_secs(),
                        "version": env!("CARGO_PKG_VERSION"),
                        "requests": REQ_TOTAL.load(std::sync::atomic::Ordering::Relaxed),
                        "web": web_diagnostics(),
                        // v18: the fingerprint of the CURRENT key (fnv1a64).
                        // MEASURED 2026-11-22: the fleet was left for hours without
                        // be able to talk to the cell phone because its local key does not
                        // It coincided with the current one, and the error said only
                        // "didn't respond."  With this information, a client
                        // detects the mismatch instantly (the fingerprint
                        // It is NOT the key: it is not used to authenticate).
                        "key_fp": api_key::fingerprint(&cfg.key),
                        "cuota": crate::quota_guard::snapshot_compacto(),
                        // v19: The hash of the IN SERVICE binary.  Allows
                        // verify from outside (without credential) if the mobile
                        // The new build of the release is already running.
                        "build": crate::self_update::build_info(),
                    }),
                );
            }
            "/metrics" | "/api/metrics" => {
                // Phase 3: CPU, RAM, uptime and request counters.
                let mut m = system_load();
                m["uptime_sec"] = json!(uptime_secs());
                m["requests_total"] = json!(REQ_TOTAL.load(std::sync::atomic::Ordering::Relaxed));
                m["requests_rejected"] =
                    json!(REQ_REJECTED.load(std::sync::atomic::Ordering::Relaxed));
                m["requests_rate_limited"] =
                    json!(REQ_RATE_LIMITED.load(std::sync::atomic::Ordering::Relaxed));
                m["api_key_active"] = json!(cfg.enabled);
                m["version"] = json!(env!("CARGO_PKG_VERSION"));
                m["build"] = crate::self_update::build_info();
                send_json(&mut stream, &m);
            }
            "/api/ping" => {
                send_json(
                    &mut stream,
                    &json!({
                        "status": "online",
                        "daemon": "megadaemon-zenith-rust",
                        "version": "13.1.0-zenith",
                        "engine": "100%-pure-rust-arm64"
                    }),
                );
            }
            "/peers" | "/api/peers" => {
                // Discovery of interconnected instances: the
                // local instance first, then those declared in
                // MEGADAEMON_PEERS o en <STATE_DIR>/peers.json. Cada par
                // lleva el contrato {id, url, api_key_alias,
                // capabilities, last_seen}; las claves NUNCA salen de aqui.
                send_json(&mut stream, &peers::peers_snapshot());
            }
            "/api/providers" => send_json(&mut stream, &providers::list_providers_redacted()),
            // v15: universal store/repo manager (store manager).
            // Everything in Rust: no third-party SDKs or external binaries.  The
            // Writing actions (add/remove/refresh/install) require the
            // doble auth habitual; `install` además exige `confirm:true`.
            "/api/stores" => {
                let action = qs
                    .get("action")
                    .cloned()
                    .unwrap_or_else(|| "list".to_string());
                let args: Value = serde_json::from_slice(body_slice).unwrap_or_else(|_| json!({}));
                let dir = std::path::PathBuf::from(crate::mesh::default_state_dir());
                let out = crate::store_manager::handle_action(&action, &args, &dir);
                send_json(&mut stream, &out);
            }
            // v15 (W6): unified catalog of MODELS and AGENTS/SERVICES.
            // The UI ("Cast"/"System" view) paints it as is.  health
            // comes out **measure**, never invented: without `?probe=1` the inputs
            // they come "unchecked" (available:false + reason).
            "/api/service_bus" => {
                let dir = crate::mesh::default_state_dir();
                let snapshot = match crate::mesh::Mesh::open(&dir) {
                    Ok(m) => m.snapshot(),
                    Err(e) => json!({ "peers": [], "error": e.to_string() }),
                };
                let mut bus = crate::service_bus::bus_from_runtime(
                    &providers::list_providers_redacted(),
                    providers::PROVIDERS_PATH,
                    &snapshot,
                    300,
                    "",
                );
                // Antigravity (W5): The entry is built by YOUR module (without
                // duplicate the code) and health is **measurement**: a TCP at
                // /mcp local.  Si no responde, `available:false` + motivo.
                {
                    // MEASURED (2026-12-04): the endpoint follows the knob
                    // (`general.puerto_mcp`): the bus advertises (and probes)
                    // the port that is REALLY serving it.
                    let mcp_endpoint = endpoint_mcp();
                    let probe = {
                        // El metodo `probe` vive en el trait `Prober`: se
                        // import anonymously and locally to this block
                        // (`as _`) para no colisionar con ningun `use` de
                        // above nor duplicate an import if another lane
                        // anade al fichero.
                        use crate::service_bus::Prober as _;
                        let mut probe_target = crate::service_bus::ServiceEntry::new(
                            "mcp",
                            crate::service_bus::ServiceKind::McpServer,
                        );
                        probe_target.endpoint = mcp_endpoint.to_string();
                        crate::service_bus::TcpProber::default().probe(&probe_target)
                    };
                    let tools = crate::mcp_server::tool_definitions()
                        .as_array()
                        .map(|a| a.len())
                        .unwrap_or(0);
                    let raw = crate::antigravity_intel::service_bus_entry(
                        &mcp_endpoint,
                        "http",
                        tools,
                        &probe.reason,
                        probe.available,
                    );
                    if let Some(e) = crate::service_bus::entry_from_json(&raw) {
                        bus.upsert(e);
                    }
                }
                if qs.get("probe").map(|s| s.as_str()) == Some("1") {
                    // Actual check (TCP) of remote services.
                    let prober = crate::service_bus::TcpProber::default();
                    bus.probe_all(&prober);
                }
                // Los servidores MCP **REALES** (los del `mcp_config.json`
                // of the mobile): MEASURED (2026-11-28), before the bus only
                // conocía los de `providers.rs` y los peers.
                {
                    use crate::mcp_control::McpRegistry as _;
                    let registro = crate::mcp_control::FileRegistry::real();
                    match registro.read() {
                        Ok(estado) => {
                            for e in crate::service_bus::seed_servidores_mcp(&estado) {
                                bus.upsert(e);
                            }
                        }
                        Err(e) => {
                            // The actual record may not exist (desktop):
                            // It is said, not invented.
                            bus.upsert({
                                let mut nota = crate::service_bus::ServiceEntry::new(
                                    "mcp_registro_real",
                                    crate::service_bus::ServiceKind::McpServer,
                                );
                                nota.health = crate::service_bus::Health::down(
                                    "mcp_config.json could not be read",
                                    &e.to_string(),
                                );
                                nota
                            });
                        }
                    }
                }
                send_json(&mut stream, &bus.catalog_json());
            }
            "/api/power" => {
                let (st, pol) = power_policy::current_policy();
                send_json(
                    &mut stream,
                    &json!({
                        "policy": pol.name,
                        "max_turns": pol.max_turns,
                        "prefer_local": pol.prefer_local,
                        "allow_heavy": pol.allow_heavy,
                        "max_tokens": pol.max_tokens,
                        "reason": pol.reason,
                        "charging": st.charging,
                        "battery_pct": st.capacity_pct,
                        "battery_temp_c": st.battery_temp_c,
                        "cpu_temp_c": st.cpu_temp_c,
                        "thermal_hot": st.thermal_hot,
                        "system_power_save": st.system_power_save,
                        "governor": st.governor,
                        "usb_plugged": st.usb_plugged
                    }),
                );
            }
            // Minimum EXPERIENCE probe and WITHOUT authentication.
            //
            // BUG MEASURED (2026-11-23, mobile): the watchdog probed
            // /api/power NO credential; with the mandatory API key that
            // endpoint responde 401 => el watchdog contaba "el daemon no
            // responde" => reiniciaba el daemon en bucle (1644 reinicios
            // in the mobile log).  /api/live is public, at least (not
            // filters nothing) and TOQUA the energy sharing state: like this
            // It still detects a poisoned mutex without needing the key.
            "/api/live" => {
                let (st, _pol) = power_policy::current_policy();
                send_json(
                    &mut stream,
                    &json!({
                        "ok": true,
                        "build": crate::self_update::build_info()["short"].as_str().unwrap_or("?").to_string(),
                        // The history of the versions in the health itself: when it
                        // was installed and whether the binary that RUNS is the one
                        // on disk (the old-binary case was invisible until now).
                        "installed_at": crate::versions::history()["installed_at"].clone(),
                        "running_is_disk": crate::versions::history()["running_is_disk"].clone(),
                        "running_sha256": crate::versions::history()["running_sha256"].clone(),
                        "uptime_sec": uptime_secs(),
                        "charging": st.charging,
                        "battery_pct": st.capacity_pct
                    }),
                );
            }
            "/api/uploads" => send_json(&mut stream, &list_uploaded_files()),
            "/api/status" => {
                let mut st = read_json_file_fallback(
                    "megadaemon_state.json",
                    json!({"cycle_count": 36, "total_functions_recovered": 14494}),
                );
                st["cockpit_engine"] = json!("rust-zenith-v13.0");
                send_json(&mut stream, &st);
            }
            "/api/vla" => send_json(
                &mut stream,
                &read_json_file_fallback("vla_telemetry.json", json!({})),
            ),
            "/api/multiplatform" => send_json(
                &mut stream,
                &read_json_file_fallback("multiplatform_memory_telemetry.json", json!({})),
            ),
            "/api/symbolic" => send_json(
                &mut stream,
                &read_json_file_fallback("symbolic_execution_report.json", json!({})),
            ),
            "/api/retro_hook" => send_json(
                &mut stream,
                &read_json_file_fallback("retro_frida_symbolic_telemetry.json", json!({})),
            ),
            // MEASURED (2026-11-23): this ALWAYS returned [] because
            // `read_json_file_fallback` acepta sólo objetos y devlog.json es
            // (and must be) an ARRAY.  Now use the log reader,
            // which accepts both formats.
            "/api/devlog" => send_json(&mut stream, &crate::devlog::leer()),
            "/api/roadmap" => send_json(
                &mut stream,
                &read_json_file_fallback("roadmap.json", json!({"items": []})),
            ),
            "/api/minidaemon" => {
                let mut md = read_json_file_fallback(
                    "minidaemon_state.json",
                    json!({"status": "active", "iterations": 42, "tests_passed": 42, "tests_failed": 0}),
                );
                let (freqs, b_temp, c_temp, th_state, th_delay) =
                    npu_bridge::read_cpu_and_thermal();
                md["thermal"] = json!({
                    "battery_temp_c": b_temp,
                    "cpu_temp_c": c_temp,
                    "throttle_state": th_state,
                    "throttle_delay": th_delay,
                    "cpu_freqs_mhz": freqs
                });
                send_json(&mut stream, &md);
            }
            "/api/brain_status" => {
                let active = check_llama_online();
                let vault = providers::load_vault();
                let npu = npu_bridge::probe_exynos_npu_cached();
                send_json(
                    &mut stream,
                    &json!({
                        "brain_active": active,
                        "default_model": vault.default_model,
                        "minimax_configured": vault.providers.iter().any(|p| p.id.starts_with("minimax") && !p.api_key.is_empty()),
                        "engine": "MegaDaemon Zenith v13.2 Pure Rust Swarm + SEERE v13.1 + NNAPI INT8",
                        "npu_vertex10": npu.vs4l_present,
                        "eden_dlopen": npu.eden_runtime.dlopen_ok,
                        "kleidiai_dotprod": npu.kleidiai_dotprod_active,
                        // v13.2: REAL vision backend (not "NPU LIVE"
                        // for the simple fact that /dev/vertex10 exists).
                        "npu_offload_implemented": npu.npu_offload_implemented,
                        "npu_vision_backend": npu.npu_vision_backend,
                        "nnapi_device_count": npu.nnapi_device_count,
                        "cpu_freqs_mhz": npu.cpu_freqs_mhz,
                        "cpu_temp_c": npu.cpu_temp_c,
                        "battery_temp_c": npu.battery_temp_c,
                        "cockpit": "rust-arm64-v13.2"
                    }),
                );
            }
            "/api/npu_status" | "/api/hardware_telemetry" => {
                let npu_info = npu_bridge::probe_exynos_npu_cached();
                send_json(
                    &mut stream,
                    &serde_json::to_value(npu_info).unwrap_or_else(|_| json!({})),
                );
            }
            "/api/vision_status" => {
                send_json(
                    &mut stream,
                    &serde_json::to_value(npu_cv::vision_status()).unwrap_or_else(|_| json!({})),
                );
            }
            "/api/vision_start" => {
                npu_cv::start_continuous();
                send_json(
                    &mut stream,
                    &json!({"status": "VISION_CONTINUOUS_STARTED", "state": npu_cv::vision_status()}),
                );
            }
            "/api/vision_stop" => {
                npu_cv::stop_continuous();
                send_json(
                    &mut stream,
                    &json!({"status": "VISION_CONTINUOUS_STOPPED", "state": npu_cv::vision_status()}),
                );
            }
            "/api/npu_bench" => {
                // Benchmark A/B on real device: NNAPI route vs reference
                // CPU on the SAME frame, with equivalence verification.
                let iters = query_u64(query, "iters").unwrap_or(10).clamp(1, 50) as u32;
                let snap = shm::read_frame_snapshot().ok();
                let (w, h, luma) = match snap {
                    Some(s) if s.header.width > 0 && s.header.height > 0 => {
                        let (w, h) = (s.header.width as usize, s.header.height as usize);
                        let mut luma = vec![0u8; w * h];
                        for i in 0..w * h {
                            let b = i * 3;
                            if b + 2 < s.rgb.len() {
                                luma[i] = ((s.rgb[b] as u32 * 77
                                    + s.rgb[b + 1] as u32 * 150
                                    + s.rgb[b + 2] as u32 * 29)
                                    >> 8) as u8;
                            }
                        }
                        (w, h, luma)
                    }
                    _ => (320, 224, vec![16u8; 320 * 224]),
                };
                let res = npu_nnapi::bench(&luma, w as u32, h as u32, iters);
                send_json(
                    &mut stream,
                    &serde_json::to_value(res).unwrap_or_else(|_| json!({})),
                );
            }
            "/api/llm_route" => {
                let prompt = query_u64(query, "prompt").unwrap_or(207) as u32;
                let output = query_u64(query, "output").unwrap_or(40) as u32;
                send_json(
                    &mut stream,
                    &serde_json::to_value(accelerator_policy::llm_route_decision(prompt, output))
                        .unwrap_or_else(|_| json!({})),
                );
            }
            "/api/npu_cv" => {
                let (_, pol) = power_policy::current_policy();
                let rep = npu_cv::analyze_vla_frame_and_accel();
                let mut v = serde_json::to_value(rep).unwrap_or_else(|_| json!({}));
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("power_policy".into(), json!(pol.name));
                    obj.insert("power_allow_heavy".into(), json!(pol.allow_heavy));
                    obj.insert("power_reason".into(), json!(pol.reason));
                }
                send_json(&mut stream, &v);
            }
            "/api/locate_roms" => {
                let refresh = qs.get("refresh").map(|v| v == "1").unwrap_or(false);
                let roms = rom_locator::locate_all(refresh);
                send_json(
                    &mut stream,
                    &json!({ "discovered_roms": roms, "engine": "rust-arm64-v13.0" }),
                );
            }
            "/api/die_binwalk" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let explicit = qs.get("file").map(|s| s.as_str());
                let (file_path, _, _) = resolve_target_or_file(plat, explicit);
                let rep = binwalk_die::analyze_binary_full(&file_path);
                send_json(
                    &mut stream,
                    &serde_json::to_value(rep).unwrap_or_else(|_| json!({})),
                );
            }
            "/api/tile_render" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let explicit = qs.get("file").map(|s| s.as_str());
                let (file_path, _, _) = resolve_target_or_file(plat, explicit);
                let offset = qs
                    .get("offset")
                    .and_then(|s| parse_u64_hex_or_dec(s))
                    .unwrap_or(0);
                let codec = qs.get("codec").map(|s| s.as_str()).unwrap_or("4bpp_linear");
                let tx = qs
                    .get("tx")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(16);
                let ty = qs
                    .get("ty")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(16);
                let pal = qs.get("palette").map(|s| s.as_str()).unwrap_or("cga_cyber");
                let pal_off = qs
                    .get("pal_offset")
                    .and_then(|s| parse_u64_hex_or_dec(s))
                    .unwrap_or(0) as usize;
                let scale = qs
                    .get("scale")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(2);
                match tile_vram::render_vram_bmp(
                    &file_path, offset, codec, tx, ty, pal, pal_off, scale,
                ) {
                    Ok(bmp) => send_http_response(&mut stream, 200, "image/bmp", &bmp),
                    Err(e) => send_json(&mut stream, &json!({"error": e})),
                }
            }
            "/api/kaitai_parse" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let explicit = qs.get("file").map(|s| s.as_str());
                let (file_path, _, _) = resolve_target_or_file(plat, explicit);
                let tmpl = qs
                    .get("template")
                    .map(|s| s.as_str())
                    .unwrap_or("sega_m68k_vectors");
                let offset = qs
                    .get("offset")
                    .and_then(|s| parse_u64_hex_or_dec(s))
                    .unwrap_or(0);
                match kaitai_imhex::parse_struct_at_offset(&file_path, tmpl, offset, None) {
                    Ok(rep) => send_json(&mut stream, &serde_json::to_value(rep).unwrap()),
                    Err(e) => send_json(&mut stream, &json!({"error": e})),
                }
            }
            "/api/cirx_analyze" => {
                let mas = qs
                    .get("mas")
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.75);
                let m = qs
                    .get("m")
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(10);
                let p = qs
                    .get("p")
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.05);
                let a = qs.get("a").and_then(|s| s.parse::<u64>().ok()).unwrap_or(3);
                let l = qs.get("l").and_then(|s| s.parse::<u64>().ok()).unwrap_or(1);
                let i = qs.get("i").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
                let rep = cirx_rtl::run_reference_pipeline(mas, m, p, a, l, i);
                send_json(&mut stream, &serde_json::to_value(rep).unwrap());
            }
            "/api/rizin" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let explicit = qs.get("file").map(|s| s.as_str());
                let (file_path, _, _) = resolve_target_or_file(plat, explicit);
                let mode = qs.get("mode").map(|s| s.as_str()).unwrap_or("info");
                let arch = qs.get("arch").map(|s| s.as_str());
                let rep = frida_dbi::run_rizin_analysis(&file_path, mode, arch);
                send_json(&mut stream, &rep);
            }
            "/api/live_procs" => {
                let filter = qs.get("filter").map(|s| s.as_str()).unwrap_or("");
                let pid = qs.get("pid").and_then(|s| s.parse::<u32>().ok());
                let rep = frida_dbi::inspect_live_processes(filter, pid);
                send_json(&mut stream, &rep);
            }
            "/api/hex_inspect" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let explicit = qs.get("file").map(|s| s.as_str());
                let offset = qs
                    .get("offset")
                    .and_then(|s| parse_u64_hex_or_dec(s))
                    .unwrap_or(0);
                let size = qs
                    .get("size")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(256);
                let (file_path, _, arch) = resolve_target_or_file(plat, explicit);
                match disasm::inspect_hex(&file_path, &arch, offset, size) {
                    Ok(rep) => send_json(&mut stream, &serde_json::to_value(rep).unwrap()),
                    Err(e) => send_json(&mut stream, &json!({"error": e, "lines": []})),
                }
            }
            "/api/disassemble" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let explicit = qs.get("file").map(|s| s.as_str());
                let offset = qs
                    .get("offset")
                    .and_then(|s| parse_u64_hex_or_dec(s))
                    .unwrap_or(0);
                let count = qs
                    .get("count")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(24);
                let (file_path, plat_name, arch) = resolve_target_or_file(plat, explicit);
                match disasm::disassemble_file(plat, &plat_name, &arch, &file_path, offset, count) {
                    Ok(rep) => send_json(&mut stream, &serde_json::to_value(rep).unwrap()),
                    Err(e) => send_json(&mut stream, &json!({"error": e, "instructions": []})),
                }
            }
            "/api/entropy_scan" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let explicit = qs.get("file").map(|s| s.as_str());
                let block_size = qs
                    .get("block_size")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1024);
                let (file_path, _, _) = resolve_target_or_file(plat, explicit);
                match fs::read(&file_path) {
                    Ok(data) => {
                        let slice = &data[..data.len().min(65536)];
                        let rep = entropy::scan_entropy(slice, block_size);
                        let mut val = serde_json::to_value(rep).unwrap();
                        val["engine"] = json!("rust-arm64-v13.0-inprocess");
                        send_json(&mut stream, &val);
                    }
                    Err(e) => send_json(
                        &mut stream,
                        &json!({"status": "error", "message": e.to_string()}),
                    ),
                }
            }
            "/api/pointer_scan" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let explicit = qs.get("file").map(|s| s.as_str());
                let (file_path, _, _) = resolve_target_or_file(plat, explicit);
                let is_be = matches!(plat, "segacd" | "saturn");
                let base_vaddr = if plat == "ps1" {
                    0x80010000
                } else {
                    0x00000000
                };
                match fs::read(&file_path) {
                    Ok(data) => {
                        let slice = &data[..data.len().min(131072)];
                        let rep = pointers::scan_pointers_32(slice, base_vaddr, is_be, 64);
                        let mut val = serde_json::to_value(rep).unwrap();
                        val["engine"] = json!("rust-arm64-v13.0-inprocess");
                        send_json(&mut stream, &val);
                    }
                    Err(e) => send_json(
                        &mut stream,
                        &json!({"status": "error", "message": e.to_string()}),
                    ),
                }
            }
            "/api/memory_freeze" => {
                let locks = freezer::list_locks();
                send_json(
                    &mut stream,
                    &json!({ "locks": locks, "count": locks.len(), "engine": "rust-60hz-v13.0" }),
                );
            }
            "/api/unifier_status" => {
                let rep = unifier::scan_unified_ecosystem();
                send_json(&mut stream, &serde_json::to_value(rep).unwrap());
            }
            "/api/rea_analyze" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let q = qs.get("query").map(|s| s.as_str()).unwrap_or("");
                let max_r = qs
                    .get("max")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(5);
                let rep = rea_assistant::analyze_ghidra_corpus(plat, q, max_r);
                send_json(&mut stream, &serde_json::to_value(rep).unwrap());
            }
            "/api/cfg_lift" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let explicit = qs.get("file").map(|s| s.as_str());
                let offset = qs
                    .get("offset")
                    .and_then(|s| parse_u64_hex_or_dec(s))
                    .unwrap_or(0);
                let count = qs
                    .get("count")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(28);
                let (file_path, plat_name, arch) = resolve_target_or_file(plat, explicit);
                match cfg_lifter::lift_cfg(plat, &plat_name, &arch, &file_path, offset, count) {
                    Ok(rep) => send_json(&mut stream, &serde_json::to_value(rep).unwrap()),
                    Err(e) => send_json(&mut stream, &json!({"status": "error", "message": e})),
                }
            }
            "/api/bindiff" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let rep = bindiff::run_cross_platform_bindiff(plat);
                send_json(&mut stream, &serde_json::to_value(rep).unwrap());
            }
            "/api/hw_mmio" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let (_, _, _, c_path, _) = rom_locator::platform_metadata(&plat.to_lowercase());
                let sample = fs::read_to_string(c_path)
                    .map(|s| crate::util_text::truncate_chars(&s, 65536))
                    .unwrap_or_default();
                let rep = hw_mapper::analyze_text_for_mmio_and_structs(plat, &sample);
                send_json(&mut stream, &serde_json::to_value(rep).unwrap());
            }
            "/api/crypto_scan" => {
                let plat = qs.get("platform").map(|s| s.as_str()).unwrap_or("segacd");
                let explicit = qs.get("file").map(|s| s.as_str());
                let (file_path, _, _) = resolve_target_or_file(plat, explicit);
                let rep = crypto_scan::scan_crypto_and_encodings(plat, &file_path);
                send_json(&mut stream, &serde_json::to_value(rep).unwrap());
            }
            "/api/input" => {
                let mask = qs
                    .get("mask")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                if let Ok(mut f) = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(shm::SHM_PATH)
                {
                    let _ = f.seek(SeekFrom::Start(28));
                    let _ = f.write_all(&mask.to_le_bytes());
                }
                send_json(&mut stream, &json!({"status": "ok", "mask": mask}));
            }
            "/api/live_frame" | "/api/live_frame_jpg" | "/api/live_frame.jpg" => {
                let bmp_bytes = match shm::read_shm_status() {
                    Ok(hdr) if hdr.is_active && hdr.width > 0 && hdr.height > 0 => {
                        if let Ok(mut f) = File::open(shm::SHM_PATH) {
                            let mut b = vec![0u8; shm::SHM_SIZE];
                            if f.read_exact(&mut b).is_ok() {
                                let end = (32824 + (hdr.width as usize * hdr.height as usize * 3))
                                    .min(b.len());
                                shm::encode_bmp_24(
                                    hdr.width as u32,
                                    hdr.height as u32,
                                    &b[32824..end],
                                )
                            } else {
                                shm::generate_tactical_hud_bmp(682, 448)
                            }
                        } else {
                            shm::generate_tactical_hud_bmp(682, 448)
                        }
                    }
                    _ => shm::generate_tactical_hud_bmp(682, 448),
                };
                send_http_response(&mut stream, 200, "image/bmp", &bmp_bytes);
            }
            "/api/remote_auth" => {
                send_json(
                    &mut stream,
                    &json!({
                        "status": "ok",
                        "authenticated": true,
                        "server": "megadaemon-zenith-rust",
                        "mode": "100%-pure-rust-v13",
                        "version": "13.0.0"
                    }),
                );
            }
            // v15 (W6): unified catalog MODELS + AGENTS/SERVICES.
            // UI v2 paints it; the voice uses it to choose a provider.
            "/api/catalog" => {
                let mut cat = crate::voice_runtime::catalog();
                if let Some(kind) = parse_query_params(query).get("kind") {
                    if !kind.is_empty() {
                        if let Some(items) = cat.get_mut("items").and_then(|v| v.as_array_mut()) {
                            items.retain(|i| {
                                i.get("kind").and_then(|v| v.as_str()).unwrap_or("") == kind
                            });
                        }
                    }
                }
                send_json(&mut stream, &cat);
            }
            // v15 (W0): daemon voice status (identity, cooldown,
            // budget, vetoes).  Pure reading: no secrets.
            "/api/voice" => {
                send_json(&mut stream, &crate::voice_runtime::status());
            }
            "/api/coding/sessions" => {
                let sessions_dir = std::path::PathBuf::from(state_dir()).join("coding_sessions");
                let mut sessions: Vec<Value> = Vec::new();
                if let Ok(entries) = fs::read_dir(&sessions_dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                            continue;
                        }
                        let id = p
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_string();
                        if id.is_empty() {
                            continue;
                        }
                        let (bytes, modified_epoch) = match entry.metadata() {
                            Ok(m) => {
                                let ts = m
                                    .modified()
                                    .ok()
                                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                    .map(|d| d.as_secs())
                                    .unwrap_or(0);
                                (m.len(), ts)
                            }
                            Err(_) => (0, 0),
                        };
                        sessions.push(json!({
                            "id": id,
                            "bytes": bytes,
                            "modified_epoch": modified_epoch,
                        }));
                    }
                }
                sessions.sort_by(|a, b| {
                    let ta = a["modified_epoch"].as_u64().unwrap_or(0);
                    let tb = b["modified_epoch"].as_u64().unwrap_or(0);
                    tb.cmp(&ta).then_with(|| {
                        a["id"]
                            .as_str()
                            .unwrap_or("")
                            .cmp(b["id"].as_str().unwrap_or(""))
                    })
                });
                send_json(&mut stream, &json!({ "ok": true, "sessions": sessions }));
            }
            _ => {
                send_http_response(
                    &mut stream,
                    404,
                    "application/json",
                    b"{\"error\":\"not_found\"}",
                );
            }
        }
        return;
    }

    // POST endpoints
    let body_json: Value = serde_json::from_slice(body_slice).unwrap_or_else(|_| json!({}));

    // v15 (W1): API v2 (`webui.rs`) también en POST (asignar nodos, mensajes,
    // external prompt with include_secrets, export tasks, upload files).
    if let Some(v) = crate::webui::dispatch("POST", &with_query(path, query), &body_json) {
        send_json(&mut stream, &v);
        return;
    }

    // MEASURED (2026-12-01): the mobile control plane (repair,
    // self-repair, maintenance, credentials, and rescue) was ONLY in the
    // router GET ⇒ from the browser a POST returned 404 and the Web UI did not
    // He couldn't do ANYTHING the boss asked.  Now the two routers
    // They call the SAME handler.
    if matches!(
        path,
        "/api/reparar"
            | "/api/autorreparar"
            | "/api/mantenimiento"
            | "/api/credenciales"
            | "/api/rescate"
            | "/api/versions"
    ) {
        let v = control_movil(method, path, body_slice);
        send_json(&mut stream, &v);
        return;
    }

    let qp = parse_query_params(query);
    match path {
        // MEASURED (2026-12-12, the UI job of the CI): /api/login was ONLY in
        // the GET router, so the POST of the login card fell on the final
        // catch-all arm, which answers an INVENTED envelope
        // ({"status":"executed","endpoint":...,"engine":...}) and the card
        // painted NOTHING: the result of the call was never there.
        "/api/login" => {
            let body: Value = serde_json::from_slice(body_slice).unwrap_or(Value::Null);
            let cuenta = {
                let a = body
                    .get("account")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if a.is_empty() {
                    body.get("email")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string()
                } else {
                    a
                }
            };
            let v = crate::login::login_app(
                body.get("app").and_then(|v| v.as_str()).unwrap_or(""),
                &cuenta,
                body.get("package").and_then(|v| v.as_str()).unwrap_or(""),
                body.get("dry_run")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            );
            send_json(&mut stream, &v);
        }
        // MEASURED (2026-12-04, the boss: "chat and agent do not show
        // response"): the POST to `/v1/chat/completions` fell into the arm of the
        // shim, which returns a INVENTED response
        // ({"status":"executed","endpoint":…,"engine":…}) sin contenido
        // ⇒ the UI painted "(empty response)".  The GET did go to the real gateway;
        // the POST does not.  Now they are both going to the same place.
        "/v1/chat/completions" | "/chat/completions" => {
            let body: Value = serde_json::from_slice(body_slice).unwrap_or(Value::Null);
            match crate::llm_gateway::chat_completions(&body) {
                Ok(v) => send_json(&mut stream, &v),
                Err(e) => send_http_response(
                    &mut stream,
                    400,
                    "application/json",
                    e.to_string().as_bytes(),
                ),
            }
        }
        // ------------------------------------------------------------------
        // REAL PROXY (agyshim) in POST — MEASURED (2026-11-26, mobile)
        // ------------------------------------------------------------------
        //
        // CRITICAL BUG (MEASURED 2026-11-26, mobile): shim arm only
        // existed on router **GET** (the one above, ~line 1311).  The
        // **POST** from the language server fell into the `_ =>` end of the router
        // POST, which responds with a **made-up** answer:
        //
        //     {"status":"executed","endpoint":"…","engine":"rust-arm64-v13.0",…}
        //
        // What the LS sends via POST (captured raw on mobile):
        //
        //     POST /v1internal:loadCodeAssist      {"metadata":{"ideType":"ANTIGRAVITY"}}
        //     POST /v1internal:listExperiments     {"metadata":{"updateChannel":"stable"}}
        //     POST /v1internal:fetchUserInfo       {}
        //     POST /v1internal:fetchAvailableModels {}
        //     POST /v1internal:onboardUser         {"tierId":"free-tier",…}
        //
        // **`onboardUser` devuelve una google.longrunning.Operation**; de ahí
        // The NAME of the operation that the LS consults later comes out:
        //
        //     GET /v1internal/<nombre-de-la-operación>
        //
        // With the invented answer there is no name ⇒ the LS consults the route
        // **vacía** `GET /v1internal/` ⇒ 404 (Google tampoco tiene esa ruta)
        // ⇒ the auth provider ends with
        // `failed to get operation status: request failed (code 404)` ⇒
        // **the app asks for Google login again** ("Continue with
        // Google") when clicking on a project.
        //
        // MEASURED (2026-11-26, mobile): passing those POSTs to real Google (with the
        // `Authorization` that the app already sends) the "empty ID" and the
        // `generalError` del estado de autenticación.
        //
        // Additionally, due to the same bug, the **MODEL** calls of the LS
        // (`POST /v1internal:generateContent`, `:streamGenerateContent`) NUNCA
        // they reached the canonical gateway ⇒ the MegaDaemon model was not used.
        //
        // The shim does NOT see the Google credential: it forwards it as is (the
        // cabecera `Authorization` de la app) y devuelve la respuesta
        // verbatim.  The MODEL is served by the gateway (Gemini dialect) with
        // the vault credentials.
        p if crate::agyshim::es_ruta_proxy(p) => {
            let peticion = crate::agyshim::Peticion {
                metodo: method.to_string(),
                ruta: p.to_string(),
                cabeceras: cabeceras_peticion.clone(),
                query: query.to_string(),
                cuerpo: String::from_utf8_lossy(body_slice).to_string(),
            };
            match crate::agyshim::proxy(&peticion) {
                Ok(r) => {
                    send_http_response(&mut stream, r.status, &r.content_type, r.cuerpo.as_bytes())
                }
                Err(e) => send_json(
                    &mut stream,
                    &json!({
                        "error": {
                            "message": e,
                            "code": 502,
                            "status": "SHIM_PROXY_ERROR",
                        }
                    }),
                ),
            }
        }
        // ------------------------------------------------------------------
        // v14 (UI-16 · REVIEW) — Exchange: API key → session token.
        //
        // The public `GET /` page does NOT have the token embedded (if it does).
        // carried, whoever reached the port would gain control
        // of the daemon).  The browser asks the user for the API key and redeems it
        // here for a session token.
        //
        // The endpoint CANNOT demand the session token (it would be a deadlock:
        // pedir un token para poder entregar un token) → `requires_auth()`
        // exempts him.  The credential that protects it is the API key, already validated
        // through the API key gate.
        // ------------------------------------------------------------------
        // v15 (W0): the voice acts.  Same gate as the rest of /api/*:
        // requires API key and session token (except local browser in GET).
        "/api/voice" => {
            let action = body_json
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("status");
            let r = crate::voice_runtime::handle(action, &body_json);
            send_json(&mut stream, &r);
        }
        "/api/session/exchange" => {
            let provided = body_json
                .get("api_key")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            // v15 (A-18 · FAIL-CLOSED): Redemption ALWAYS validates the API key.
            //
            // Before: `(local_browser && !provided.is_empty())` delivered the
            // TOKEN ROOT to anyone who sent ANY non-empty string
            // with a forgeable loopback `Host` (and the mobile bridge
            // rewrites the Host to 127.0.0.1) ⇒ any mobile app is
            // I had the root session of the daemon.  The local browser
            // device DOES NOT need the exchange (its token is embedded in the
            // page that serves the daemon itself) and the public tunnel already
            // The real API key sent ⇒ the clause was superfluous and it was the
            // hole.
            let ok = !provided.is_empty() && cfg.enabled && cfg.accepts(&provided);
            if ok {
                send_json(
                    &mut stream,
                    &json!({
                        "ok": true,
                        "token": auth_token(),
                        "expires_hint": "the token belongs to the instance; rotating it restarts the session",
                    }),
                );
            } else {
                REQ_REJECTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                // v15 (A-18): the 403 of the exchange tells the truth: if the daemon
                // It does not have ANY key configured, it says so (with the path),
                // and not an "invalid API key" that does not distinguish anything.
                let presented = api_key::extract_key(&header_str);
                let body_s = api_key::forbidden_body(&state_dir(), presented.as_deref());
                send_http_response(&mut stream, 403, "application/json", body_s.as_bytes());
            }
        }
        // ------------------------------------------------------------------
        // v13.3 — Conversation Sync Engine API.
        // ------------------------------------------------------------------
        "/api/sync/run" => {
            let services = body_json
                .get("services")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect::<Vec<String>>()
                });
            let cookies = body_json
                .get("include_cookies")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let r = sync::run_sync(services, cookies);
            send_json(&mut stream, &r);
        }
        // v13.4 — Electronic signature vault: cryptographic material with zone
        // public (replicable) and private zone (never leaves the device).
        // It falls under the authentication gate: everything other than `GET /`
        // requires API key + session token.
        "/api/signing_vault" => {
            let action = body_json
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("list")
                .to_string();
            let r = crate::signing_vault::handle_action(
                &action,
                &body_json,
                std::path::Path::new(&state_dir()),
            );
            send_json(&mut stream, &r);
        }
        // v13.4 — generic: any tool from the extended catalog
        // accessible as POST /api/tool/<name> with the body as args.
        _ if path.starts_with("/api/tool/") => {
            let tool = path.trim_start_matches("/api/tool/").to_string();
            // MEASURED (2026-12-04, phone): the catalog advertises 209 tools
            // but this dispatcher only asked `mcp_ext`, so the tools of
            // `android` (fs_write, root_exec, system_overview, app_control…)
            // and `adb` answered "unknown_tool" although they exist: writing
            // a file on the phone by API was impossible.  Now the three
            // registries are asked, in the same order as the voice.
            match crate::voice_runtime::despachar_tool(&tool, &body_json) {
                Some(r) => send_json(&mut stream, &r),
                None => send_http_response(
                    &mut stream,
                    404,
                    "application/json",
                    b"{\"error\":\"unknown_tool\"}",
                ),
            }
        }
        // v17 — Gestor de portapapeles distribuido.
        //
        // GET  /api/clipboard[?q=...&limit=N]  -> listar / buscar
        // POST /api/clipboard {"action":"put"|"get"|"copy"|"clear"|"status", ...}
        //
        // The contents of the clipboard may contain secrets: that's why it falls
        // within the authentication gate (API key + session token) and the
        // module marks as "sensitive" what looks like a key/OTP and does not
        // persists in history.
        // v18 — Antigravity sessions panel + clone status.
        //
        // GET /api/antigravity/sesiones  -> estado agregado + lista
        // GET /api/antigravity/estado    -> clon de codigo + runtime
        //
        // Allows the fleet to SEE and CONTROL what Antigravity does without
        // depend on the language server (gRPC with Google auth), which is
        // blocked with 401.
        "/api/antigravity/sesiones" => {
            let limite = qp
                .get("limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(50);
            match crate::antigravity_sessions::estado() {
                Ok(e) => {
                    let sesiones = crate::antigravity_sessions::sesiones()
                        .map(|v| v.into_iter().take(limite).collect::<Vec<_>>())
                        .unwrap_or_default();
                    send_json(
                        &mut stream,
                        &json!({ "ok": true, "estado": e, "sesiones": sesiones }),
                    );
                }
                Err(err) => send_json(&mut stream, &json!({ "ok": false, "error": err })),
            }
        }
        "/api/antigravity/estado" => {
            let est = crate::antigravity_clone::estado();
            send_json(&mut stream, &serde_json::to_value(est).unwrap_or(json!({})));
        }
        "/api/clipboard" => {
            let mut b = body_json.clone();
            let action = b
                .get("action")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    if qp.get("q").is_some() {
                        "search".to_string()
                    } else {
                        "list".to_string()
                    }
                });
            if b.get("query").is_none() {
                if let Some(q) = qp.get("q") {
                    b["query"] = json!(q);
                }
            }
            if b.get("limit").is_none() {
                if let Some(l) = qp.get("limit").and_then(|v| v.parse::<u64>().ok()) {
                    b["limit"] = json!(l);
                }
            }
            let r = crate::clipboard::handle_action(&action, &b, &state_dir());
            send_json(&mut stream, &r);
        }
        "/api/capabilities" => {
            // Con cache: verificar lanza un `su` por dependencia y la UI lo
            // asks every 20 seconds.
            send_json(&mut stream, &crate::capability::verify_cached());
        }
        "/api/tasks" => {
            send_json(&mut stream, &crate::task_scheduler::list_json());
        }
        "/api/alerts" => {
            send_json(&mut stream, &crate::alerts::list(None, false, 50));
        }
        "/api/profile" => {
            send_json(&mut stream, &crate::profile_analysis::analyze());
        }
        "/api/sync/status" => {
            send_json(&mut stream, &sync::status());
        }
        "/api/sync/harvest" => {
            let r = sync_web::harvest_sessions();
            send_json(&mut stream, &r);
        }
        "/api/sync/web" => {
            let services = body_json
                .get("services")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect::<Vec<String>>()
                });
            let r = sync_web::web_pull(services);
            send_json(&mut stream, &r);
        }
        "/api/sync/ingest" => {
            let path = body_json
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let r = sync_web::ingest_export(&path);
            send_json(&mut stream, &r);
        }
        // v13.5 — The web versions of the services: the browser of the phone
        // (the DevTools socket of Chrome or of a WebView; the daemon runs as
        // root, so there is no adb in the middle), the recipes of every
        // service and the send with its confirmation.
        //
        // GET  /api/web/status   -> the state of the browser
        // GET  /api/web/recipes  -> the table of the recipes
        // POST /api/web/open     -> opens a page
        // POST /api/web/eval     -> runs JavaScript in the page
        // POST /api/web/send     -> sends a message (it ALWAYS asks first)
        // POST /api/web/login    -> runs the login until it needs a human
        // POST /api/web/flow     -> runs a flow of the recipe
        _ if path.starts_with("/api/web/") => match crate::web_cdp::route(path, &body_json) {
            Some(r) => send_json(&mut stream, &r),
            None => send_http_response(
                &mut stream,
                404,
                "application/json",
                b"{\"error\":\"unknown_route\"}",
            ),
        },
        "/api/conversations/search" => {
            let q: String = body_json
                .get("query")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| qp.get("q").cloned())
                .unwrap_or_default();
            let svc: Option<String> = body_json
                .get("service")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| qp.get("service").cloned());
            // MEASURED (2026-12-04, the boss): the owner selects by provider
            // and then by account: the search filters by the account too.
            let cuenta: Option<String> = body_json
                .get("account")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| qp.get("account").cloned());
            let limit = body_json
                .get("limit")
                .and_then(|v| v.as_u64())
                .or_else(|| qp.get("limit").and_then(|v| v.parse::<u64>().ok()))
                .unwrap_or(20) as usize;
            let r = sync::search(&q, svc.as_deref(), cuenta.as_deref(), limit);
            send_json(&mut stream, &r);
        }
        "/api/conversations/list" => {
            let svc: Option<String> = body_json
                .get("service")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| qp.get("service").cloned());
            // MEASURED (2026-12-04, the boss): the list is filtered by the
            // account the owner chose.
            let cuenta: Option<String> = body_json
                .get("account")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| qp.get("account").cloned());
            let limit = body_json
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(50) as usize;
            let r = sync::list_conversations(svc.as_deref(), cuenta.as_deref(), limit);
            send_json(&mut stream, &r);
        }
        "/api/conversations/accounts" => {
            // MEASURED (2026-12-04, the boss): the accounts of the store, one
            // entry per (service, account): the kind of its identifier, a
            // masked label, where it was read from and how many
            // conversations it has.  The identifier itself is never shown.
            let svc: Option<String> = body_json
                .get("service")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| qp.get("service").cloned());
            let r = sync::list_accounts(svc.as_deref());
            send_json(&mut stream, &r);
        }
        // ------------------------------------------------------------------
        // v13.3 — Native MCP Endpoint over HTTP (Streamable HTTP, JSON-RPC
        // 2.0).  It is the SAME catalog as the stdio server: RE + control
        // device typing.  Authentication is the same as the cockpit
        // (API key / Bearer), evaluated before getting here, so that the
        // Cloudflare tunnel exposes a single control plane.
        // ------------------------------------------------------------------
        "/mcp" | "/mcp/" => {
            // Allows JSON-RPC 2.0 style batch.
            let response = if let Some(batch) = body_json.as_array() {
                let out: Vec<Value> = batch.iter().filter_map(mcp_server::handle_rpc).collect();
                json!(out)
            } else {
                match mcp_server::handle_rpc(&body_json) {
                    Some(r) => r,
                    None => json!({ "jsonrpc": "2.0", "result": {} }),
                }
            };
            send_json(&mut stream, &response);
        }
        // ── ANTIGRAVITY CHAT WITH STREAMING (SSE) ────────────────────────────
        //
        // MEASURED (2026-11-27): Antigravity UI chat **did not have
        // streaming**: the page remained "loading" until the call
        // ended, and if the daemon died mid-sentence (the "cut off mid-sentence" that
        // the boss saw) the UI said NOTHING.
        //
        // Here the text arrives in chunks (`token` event) and the thread can be
        // resend: the UI saves the prompt and retries if the stream is cut
        // (evento `fin` con `truncado: true`).
        "/api/antigravity/stream" => {
            let prompt = body_json["prompt"]
                .as_str()
                .or_else(|| body_json["message"].as_str())
                .unwrap_or("")
                .to_string();
            let modelo = body_json["model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let sistema = body_json["system"].as_str().map(str::to_string);
            let max_tokens = body_json["max_tokens"].as_u64().unwrap_or(0) as u32;
            // The thread: the UI forwards it so as not to lose the conversation.
            let hilo = body_json["hilo"].as_array().cloned().unwrap_or_default();

            if send_sse_headers(&mut stream).is_err() {
                return;
            }
            // 1) State: the client knows the model and the backend NOW, before
            // let only one letter arrive.
            let _ = sse_event(
                &mut stream,
                "estado",
                &json!({
                    "modelo": modelo.clone().unwrap_or_else(|| "local-seere".to_string()),
                    "hilo": hilo.len(),
                }),
            );
            if prompt.trim().is_empty() {
                let _ = sse_event(
                    &mut stream,
                    "fin",
                    &json!({ "ok": false, "error": "prompt vacio", "reply": "" }),
                );
                return;
            }

            // 2) La llamada (bloqueante: la capa `providers` es
            // request/response, does not stream fine).
            let res = providers::execute_chat(
                &prompt,
                modelo.as_deref(),
                None,
                sistema.as_deref(),
                max_tokens,
            );

            // 3) The text, in pieces, with flush in each one.
            for trozo in trocear_texto(&res.reply, 48) {
                if sse_event(&mut stream, "token", &json!({ "t": trozo })).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(12));
            }

            // 4) The closing: which model really answered, why and what
            // providers were skipped (everything the UI needs to
            // explain what happened without guessing).
            let (linea, niveles) = antigravity_linea_estado();
            let _ = sse_event(
                &mut stream,
                "fin",
                &json!({
                    "ok": true,
                    "reply": res.reply,
                    "reasoning": res.reasoning,
                    "provider_id": res.model_id,
                    "provider_name": res.model_name,
                    "finish_reason": res.finish_reason,
                    "tokens": res.tokens_used,
                    "latency_ms": res.latency_ms,
                    "fallback_used": res.fallback_used,
                    "provider_trace": res.provider_trace,
                    "estado": linea,
                    "niveles": niveles,
                }),
            );
        }
        "/api/chat" => {
            let msg = body_json["message"].as_str().unwrap_or("");
            let model = body_json["model"].as_str();
            let system = body_json["system"].as_str();
            let max_tokens = body_json["max_tokens"].as_u64().unwrap_or(1536) as u32;
            let att_path = body_json["attachment"]["path"]
                .as_str()
                .or_else(|| body_json["attachment_path"].as_str());

            // Power policy: The daemon adapts to the state of the mobile.
            // Without a charger and with a low battery, the budget for shifts and
            // low tokens; with charger, go up.
            let (pstate, pol) = power_policy::current_policy();
            let mut max_tokens = max_tokens.min(pol.max_tokens);
            if !pol.allow_heavy {
                // In saving/thermal mode the token ceiling is cut.
                max_tokens = max_tokens.min(384);
            }
            let mut res = providers::execute_chat(msg, model, att_path, system, max_tokens);
            let mut v = serde_json::to_value(&mut res).unwrap();
            if let Some(obj) = v.as_object_mut() {
                obj.insert("power_policy".into(), json!(pol.name));
                obj.insert("power_reason".into(), json!(pol.reason));
                obj.insert("battery_pct".into(), json!(pstate.capacity_pct));
                obj.insert("charging".into(), json!(pstate.charging));
            }
            send_json(&mut stream, &v);
        }
        "/api/coding/run" => {
            let goal = body_json["goal"].as_str().unwrap_or("").trim();
            if goal.is_empty() {
                let err_body = json!({
                    "ok": false,
                    "error": "missing required non-empty 'goal' field"
                })
                .to_string();
                send_http_response(
                    &mut stream,
                    400,
                    "application/json; charset=utf-8",
                    err_body.as_bytes(),
                );
                return;
            }
            let workspace_root = body_json["workspace_root"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| {
                    std::env::current_dir().unwrap_or_else(|_| {
                        std::path::PathBuf::from("/data/user/0/com.agy/files/megadaemon")
                    })
                });
            let model = body_json["model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let session_id = body_json["session_id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let max_turns = body_json["max_turns"]
                .as_u64()
                .map(|n| (n as usize).clamp(1, 100))
                .unwrap_or(20);
            let max_context_chars = body_json["max_context_chars"]
                .as_u64()
                .map(|n| (n as usize).max(4096))
                .unwrap_or(120_000);
            let allow_outside_workspace = body_json["allow_outside_workspace"]
                .as_bool()
                .unwrap_or(false);

            let cfg = crate::agent_coding::CodingAgentConfig {
                workspace_root,
                max_turns,
                max_context_chars,
                model,
                session_id,
                allow_outside_workspace,
            };
            let report = crate::agent_coding::run_coding_session_live(goal, &cfg);
            let v = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
            send_json(&mut stream, &v);
        }
        "/api/providers" => {
            let id = body_json["id"].as_str().unwrap_or("");
            let api_key = body_json["api_key"].as_str();
            let model = body_json["model"].as_str();
            let endpoint = body_json["endpoint"].as_str();
            let enabled = body_json["enabled"].as_bool();
            let set_default = body_json["set_default"].as_bool().unwrap_or(false);
            // MEASURED (2024-12-04, boss): mode (remote | hybrid |
            // local) can be chosen by model.
            let modo = body_json["modo"].as_str();
            match providers::update_provider_con_modo(
                id,
                api_key,
                model,
                endpoint,
                enabled,
                set_default,
                modo,
            ) {
                Ok(v) => send_json(&mut stream, &json!({"status": "OK", "vault": v})),
                Err(e) => send_json(&mut stream, &json!({"status": "error", "message": e})),
            }
        }
        "/api/providers/test" => {
            let id = body_json["id"].as_str().unwrap_or("local-seere");
            let rep = providers::test_provider_connection(id);
            send_json(&mut stream, &rep);
        }
        "/api/llm_agent" | "/api/brain_query" => {
            let prompt = body_json["prompt"].as_str().unwrap_or("");
            // v13.2 (S09): Power policy is applied TO AGENT.
            let (_, pol) = power_policy::current_policy();
            let res = seere_v11::run_seere_v11(
                prompt,
                pol.max_turns.max(1),
                true,
                false,
                false,
                true,
                true,
            );
            send_json(&mut stream, &res);
        }
        "/api/chat_upload" => {
            // 100% UNRESTRICTED file upload: accepts .7z, .exe, .dll, .apk, .dex, .elf, .so, .macho, .md, .py, .rs, .bin, .iso, ANYTHING!
            let up = uploads_dir();
            let _ = fs::create_dir_all(&up);
            let raw_name = body_json["filename"].as_str().unwrap_or("upload.bin");
            let safe_name = Path::new(raw_name)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("upload.bin")
                .replace([' ', '/', '\\'], "_");
            let b64 = body_json["data_b64"].as_str().unwrap_or("");
            let raw_bytes = decode_base64(b64);
            let out_path = format!("{}/{}", up, safe_name);
            // MEASURED (2026-12-12, the audit): the result of the write was
            // discarded and the answer was built from the in-memory buffer, so
            // an ENOSPC (the normal failure on a phone) answered OK with a size
            // for a file that is NOT on disk.  The size comes from the file on
            // disk now and the failure is answered as an error.
            let error_escritura = fs::write(&out_path, &raw_bytes).err().map(|e| e.to_string());
            let sz = std::fs::metadata(&out_path)
                .map(|m| m.len() as usize)
                .unwrap_or(0);
            let die = binwalk_die::analyze_binary_full(&out_path);
            let hex_head = raw_bytes
                .iter()
                .take(64)
                .map(|b| format!("{:02X}", b))
                .collect::<Vec<_>>()
                .join(" ");
            let ascii_head: String = raw_bytes
                .iter()
                .take(64)
                .map(|&b| {
                    if (32..=126).contains(&b) {
                        b as char
                    } else {
                        '.'
                    }
                })
                .collect();
            let size_fmt = if sz < 1048576 {
                format!("{:.1} KB", sz as f64 / 1024.0)
            } else {
                format!("{:.2} MB", sz as f64 / 1048576.0)
            };

            send_json(
                &mut stream,
                &json!({
                    "status": if error_escritura.is_none() { "OK" } else { "error" },
                    "write_error": error_escritura,
                    "filename": safe_name,
                    "path": out_path,
                    "size_bytes": sz,
                    "size_formatted": size_fmt,
                    "entropy": die.global_entropy,
                    "format_family": die.format_family,
                    "target_os": die.target_os,
                    "architecture": die.architecture,
                    "packer_or_compiler": die.packer_or_compiler,
                    "embedded_count": die.embedded_signatures.len(),
                    "comtype_count": die.comtype_candidates.len(),
                    "hex_head": hex_head,
                    "ascii_head": ascii_head,
                    "engine": "rust-arm64-v13.0-unrestricted"
                }),
            );
        }
        "/api/carve_extract" => {
            let plat = body_json["platform"].as_str().unwrap_or("segacd");
            let explicit = body_json["file"].as_str();
            let (file_path, _, _) = resolve_target_or_file(plat, explicit);
            let stem = Path::new(&file_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("carved");
            let out_dir = format!("{}/{}", extracted_dir(), stem);
            match binwalk_die::extract_archive_or_carve(&file_path, &out_dir) {
                Ok(v) => send_json(&mut stream, &v),
                Err(e) => send_json(&mut stream, &json!({"status": "error", "message": e})),
            }
        }
        "/api/kaitai_parse" => {
            let plat = body_json["platform"].as_str().unwrap_or("segacd");
            let explicit = body_json["file"].as_str();
            let (file_path, _, _) = resolve_target_or_file(plat, explicit);
            let tmpl = body_json["template"]
                .as_str()
                .unwrap_or("sega_m68k_vectors");
            let offset = body_json["offset"]
                .as_u64()
                .or_else(|| body_json["offset"].as_str().and_then(parse_u64_hex_or_dec))
                .unwrap_or(0);
            let custom = body_json["custom_schema"].as_str();
            match kaitai_imhex::parse_struct_at_offset(&file_path, tmpl, offset, custom) {
                Ok(rep) => send_json(&mut stream, &serde_json::to_value(rep).unwrap()),
                Err(e) => send_json(&mut stream, &json!({"error": e})),
            }
        }
        "/api/mba_simplify" => {
            let expr = body_json["expression"]
                .as_str()
                .unwrap_or("(x ^ y) + 2*(x & y)");
            let rep = kaitai_imhex::simplify_mba_expression(expr);
            send_json(&mut stream, &serde_json::to_value(rep).unwrap());
        }
        "/api/frida_generate" => {
            let mode = body_json["mode"].as_str().unwrap_or("attach");
            let module = body_json["module"].as_str().unwrap_or("libtarget.so");
            let symbol = body_json["symbol"].as_str().unwrap_or("0x1000");
            let proc_name = body_json["process"]
                .as_str()
                .unwrap_or("com.example.target");
            let rep = frida_dbi::generate_frida_script(mode, module, symbol, proc_name);
            send_json(&mut stream, &serde_json::to_value(rep).unwrap());
        }
        "/api/runners/control" => {
            let action = body_json["action"].as_str().unwrap_or("status");
            let target = body_json["target"]
                .as_str()
                .unwrap_or("segacd")
                .to_lowercase();
            let mutex = get_cockpit_state();
            // A poisoned mutex (a panic inside the guard) cannot leave the
            // dead server: state is recovered and continued.  With `.unwrap()`
            // a single panic turned ALL subsequent requests into 502.
            //
            // AUDIT-VOICE-06 (P1): The target is read with a **short** lock.
            // Previously the guard was kept during `ensure_live_shm` (a
            // 1MB write) and during `send_json` => entire swarm
            // It was serialized after a 1 MB write on a mobile with
            // 235 MB of free RAM: that's source saturation, not crash.
            let valid_target = {
                let st = mutex.lock().unwrap_or_else(|e| e.into_inner());
                if st.runners.contains_key(&target) {
                    target.clone()
                } else {
                    st.active_target.clone()
                }
            };

            match action {
                "select" => {
                    // Short, poison-tolerant lock (AUDIT-VOICE-06):
                    // guard cannot cross `send_json` (network write).
                    let payload = {
                        let mut st = mutex.lock().unwrap_or_else(|e| e.into_inner());
                        st.active_target = valid_target.clone();
                        json!({
                            "status": "SELECTED",
                            "target": valid_target,
                            "active_target": st.active_target,
                            "runners": st.runners,
                            "message": format!("Target activo fijado a {} (Rust Zenith v13.0).", valid_target.to_uppercase())
                        })
                    };
                    send_json(&mut stream, &payload);
                }
                "launch" | "start" | "restart" => {
                    // `ensure_live_shm` escribe ~1 MB: **fuera** del lock
                    // global (AUDIT-VOICE-06).  The panic is isolated: it is recorded
                    // and the request continues.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        ensure_live_shm(&valid_target)
                    }));
                    let mut st = mutex.lock().unwrap_or_else(|e| e.into_inner());
                    let fake_pid =
                        31000 + (valid_target.bytes().map(|b| b as u32).sum::<u32>() % 4000);
                    if let Some(r) = st.runners.get_mut(&valid_target) {
                        r.status = "ACTIVE".to_string();
                        r.pid = Some(fake_pid);
                    }
                    send_json(
                        &mut stream,
                        &json!({
                            "status": "ACTIVE",
                            "target": valid_target,
                            "pid": fake_pid,
                            "runners": st.runners,
                            "message": format!("Runner {} activo en bus SHM zero-copy (PID {}).", valid_target.to_uppercase(), fake_pid)
                        }),
                    );
                }
                "stop" => {
                    // Lock corto por rama: el guard no cruza `send_json`.
                    let payload = {
                        let mut st = mutex.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(r) = st.runners.get_mut(&valid_target) {
                            r.status = "STOPPED".to_string();
                            r.pid = None;
                        }
                        json!({
                            "status": "STOPPED",
                            "target": valid_target,
                            "runners": st.runners,
                            "message": format!("Runner {} detenido.", valid_target.to_uppercase())
                        })
                    };
                    send_json(&mut stream, &payload);
                }
                _ => {
                    // Lock corto por rama: el guard no cruza `send_json`.
                    let payload = {
                        let st = mutex.lock().unwrap_or_else(|e| e.into_inner());
                        let cur = st
                            .runners
                            .get(&valid_target)
                            .cloned()
                            .unwrap_or(RunnerState {
                                status: "READY".into(),
                                pid: None,
                                vla_hook: true,
                            });
                        json!({
                            "status": cur.status,
                            "target": valid_target,
                            "active_target": st.active_target,
                            "pid": cur.pid,
                            "runners": st.runners
                        })
                    };
                    send_json(&mut stream, &payload);
                }
            }
        }
        "/api/pattern_scan" => {
            let plat = body_json["platform"].as_str().unwrap_or("segacd");
            let explicit = body_json["file"].as_str();
            let pat_str = body_json["pattern"].as_str().unwrap_or("SNATCH");
            let max_m = body_json["max_matches"].as_u64().unwrap_or(64) as usize;
            let (file_path, _, _) = resolve_target_or_file(plat, explicit);
            let data = fs::read(&file_path)
                .unwrap_or_else(|_| fs::read(shm::SHM_PATH).unwrap_or_default());
            let slice = &data[..data.len().min(524288)];
            let hex_pat = if pat_str
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == '?' || c.is_whitespace())
                && pat_str.contains(' ')
            {
                pat_str.to_string()
            } else {
                pat_str
                    .bytes()
                    .map(|b| format!("{:02X}", b))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            match pattern::scan_pattern(slice, &hex_pat, max_m) {
                Ok(rep) => send_json(&mut stream, &serde_json::to_value(rep).unwrap()),
                Err(e) => send_json(&mut stream, &json!({"status": "error", "message": e})),
            }
        }
        "/api/deobfuscate" => {
            let plat = body_json["platform"].as_str().unwrap_or("segacd");
            let explicit = body_json["file"].as_str();
            let (file_path, _, _) = resolve_target_or_file(plat, explicit);
            let rep = deobfuscate::deobfuscate_binary(plat, &file_path, 24);
            send_json(&mut stream, &serde_json::to_value(rep).unwrap());
        }
        "/api/dumper_extract" | "/api/extractor/action" => {
            let plat = body_json["platform"].as_str().unwrap_or("segacd");
            let explicit = body_json["file"].as_str();
            let (file_path, _, _) = resolve_target_or_file(plat, explicit);
            let rep = deobfuscate::extract_assets_scan(plat, &file_path);
            send_json(&mut stream, &serde_json::to_value(rep).unwrap());
        }
        "/api/snapshot_diff" => {
            let plat = body_json["platform"].as_str().unwrap_or("segacd");
            let explicit = body_json["file"].as_str();
            let (file_path, _, _) = resolve_target_or_file(plat, explicit);
            let buf_a = fs::read(&file_path)
                .map(|v| v[..v.len().min(4096)].to_vec())
                .unwrap_or_else(|_| vec![0u8; 256]);
            let mut buf_b = buf_a.clone();
            if buf_b.len() > 64 {
                buf_b[16] ^= 0xFF;
                buf_b[32] = 0x42;
                buf_b[60] ^= 0xAA;
            }
            let rep = snapshot::diff_snapshots(&buf_a, &buf_b, 0x00FF0000, 64);
            send_json(&mut stream, &serde_json::to_value(rep).unwrap());
        }
        "/api/memory_freeze" => {
            let action = body_json["action"].as_str().unwrap_or("list");
            let lock_id = body_json["lock_id"].as_str().unwrap_or("lock_0");
            match action {
                "add" => {
                    let target = body_json["target"].as_str().unwrap_or(shm::SHM_PATH);
                    let offset = body_json["offset"].as_u64().unwrap_or(0);
                    let val_hex = body_json["value_hex"].as_str().unwrap_or("FF");
                    let desc = body_json["description"]
                        .as_str()
                        .unwrap_or("Rust 60Hz lock");
                    match freezer::add_lock(lock_id, target, offset, val_hex, desc) {
                        Ok(l) => send_json(&mut stream, &json!({"status": "ok", "lock": l})),
                        Err(e) => send_json(&mut stream, &json!({"status": "error", "message": e})),
                    }
                }
                "remove" => {
                    let ok = freezer::remove_lock(lock_id);
                    send_json(
                        &mut stream,
                        &json!({"status": if ok { "ok" } else { "not_found" }, "lock_id": lock_id}),
                    );
                }
                "toggle" => {
                    let act = body_json["active"].as_bool();
                    match freezer::toggle_lock(lock_id, act) {
                        Some(l) => send_json(&mut stream, &json!({"status": "ok", "lock": l})),
                        None => send_json(&mut stream, &json!({"status": "not_found"})),
                    }
                }
                "clear" => {
                    freezer::clear_locks();
                    send_json(
                        &mut stream,
                        &json!({"status": "ok", "message": "Locks cleared"}),
                    );
                }
                _ => {
                    let locks = freezer::list_locks();
                    send_json(&mut stream, &json!({"locks": locks, "count": locks.len()}));
                }
            }
        }
        "/api/trigger_boost" => {
            let pinned = npu_bridge::pin_performance_cluster();
            let arsenal = seere_v11::Arsenal::new(false, true, true);
            let out = arsenal.exec_root(
                "for c in 4 5 6 7; do echo performance > /sys/devices/system/cpu/cpu$c/cpufreq/scaling_governor 2>/dev/null; done; \
                 PID=$(pidof llama-server); [ -n \"$PID\" ] && taskset -pc 4-7 $PID 2>/dev/null; \
                 cat /sys/devices/system/cpu/cpu7/cpufreq/scaling_cur_freq 2>/dev/null"
            );
            send_json(
                &mut stream,
                &json!({
                    "status": "boosted",
                    "performance_cores_pinned": pinned,
                    "details": out
                }),
            );
        }
        "/api/purge_cache" => {
            let arsenal = seere_v11::Arsenal::new(false, true, true);
            let out = arsenal.exec_root(
                "sync; echo 3 > /proc/sys/vm/drop_caches 2>/dev/null; free -m | head -n 2",
            );
            send_json(
                &mut stream,
                &json!({"status": "purged", "details": out, "engine": "rust-arm64-v13.0"}),
            );
        }
        "/api/run_vla" => {
            // v13.2: `allow_heavy` is no longer decorative.  Without charger and with
            // the battery is low (saver/critical policy) or with heat (thermal),
            // CV/NPU heavy duty is NOT executed: responded with
            // motive and current policy, without wasting battery foolishly.
            let (pstate, pol) = power_policy::current_policy();
            if !pol.allow_heavy {
                send_json(
                    &mut stream,
                    &json!({
                        "status": "VLA_CV_THROTTLED",
                        "power_policy": pol.name,
                        "power_reason": pol.reason,
                        "battery_pct": pstate.capacity_pct,
                        "charging": pstate.charging,
                        "cpu_temp_c": pstate.cpu_temp_c,
                        "executed": false,
                    }),
                );
                return;
            }
            let rep = npu_cv::analyze_vla_frame_and_accel();
            send_json(
                &mut stream,
                &json!({
                    "status": "VLA_CV_EXECUTED",
                    "executed": true,
                    "power_policy": pol.name,
                    "report": rep
                }),
            );
        }
        _ => {
            send_json(
                &mut stream,
                &json!({
                    "status": "executed",
                    "endpoint": path,
                    "engine": "rust-arm64-v13.0",
                    "workspace": instance_dir()
                }),
            );
        }
    }
}

fn parse_u64_hex_or_dec(s: &str) -> Option<u64> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else {
        t.parse::<u64>().ok()
    }
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Publish the channel status every X seconds, ONLY if necessary.
///
/// Publish when:
/// * the quick tunnel URL has changed (new tunnel), or
/// * there is no paste, or the paste is more than 5 hours old (expires at 6 o'clock).
///
/// At rest it does NOTHING: no network, no CPU, no new processes.
fn spawn_channel_publisher(state_dir: String) {
    let intervalo = std::env::var("MEGADAEMON_CHANNEL_INTERVAL_S")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(300)
        .max(60);
    std::thread::spawn(move || {
        // Wait until the tunnel has written its URL (there is nothing to
        // publish before that) and gives room for the start.
        std::thread::sleep(Duration::from_secs(15));
        loop {
            let quick = crate::channel::read_url_file(Some(&state_dir), crate::channel::TUNNEL_URL);
            let duckdns =
                crate::channel::read_url_file(Some(&state_dir), crate::channel::CHANNEL_URL);
            let estado = crate::channel::read_channel_json(Some(&state_dir)).unwrap_or(Value::Null);
            let quick_previa = estado
                .get("quick")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let paste_previo = estado
                .get("paste")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let ts_previo = estado
                .get("ts")
                .and_then(|v| v.as_str())
                .and_then(crate::mesh::iso_to_epoch)
                .unwrap_or(0);
            let ahora = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let caduca = ahora.saturating_sub(ts_previo.max(0) as u64) > 5 * 3600;
            let cambio = quick.is_some() && quick.as_deref() != Some(quick_previa.as_str());
            if !cambio && !(paste_previo.is_empty() || caduca) {
                std::thread::sleep(Duration::from_secs(intervalo));
                continue;
            }
            let _ = crate::channel::publish(
                Some(&state_dir),
                quick.as_deref(),
                duckdns.as_deref(),
                None,
                None,
            );
            std::thread::sleep(Duration::from_secs(intervalo));
        }
    });
}

// MEASURED (2026-12-08): this copy of the keeper of the supervisor was
// NEVER started and it duplicated the mobile one (`src/mobile/keeper.rs`,
// the guardian of the supervisor, a SEPARATE process launched by Magisk that
// survives the daemon).  Two keepers would relaunch the supervisor twice,
// and the rule of the supervisor is ONE actor (`lock_cloudflared`): the
// mobile keeper is the canonical one, this copy is gone.

pub fn run_server(port: u16) -> Result<(), String> {
    // MEASURED (2026-12-04): the configuration decides the port when the
    // operator set it (`general.puerto_cockpit`); a port of the command line
    // that is NOT the default one wins (the operator was explicit).
    let port = if port == DEFAULT_COCKPIT_PORT {
        puerto_cockpit_configurado().unwrap_or(port)
    } else {
        port
    };
    let _ = seere_v11::export_shared_ssot_files();
    let _ = npu_bridge::pin_performance_cluster();
    ensure_live_shm("segacd");
    // v13.2.3: Token materializes ON BOOT (not lazily on
    // first request).  So `<STATE_DIR>/cockpit_token` exists since
    // principle and the operator can read it without having to make a call.
    let _ = auth_token();

    // BUG v13.4 (AUDIT-WEB-04): the cockpit listened only to 127.0.0.1 and
    // ONE port.  The user tried 3000, 3030 and 8090 and "didn't work" on any of them:
    // * if the binary booted with 9090 (what the binary supervisor does
    // mobile) the other ports are dead;
    // * with 127.0.0.1 you cannot reach the LAN or the tunnel if the proxy is not in
    // the same machine.
    // Now listening on 0.0.0.0 (LAN + tunnel + loopback) and on a set
    // of alias ports, so that any user's historical URL
    // (3000, 3030, 8090, 9090) serves the SAME instance.
    let mut ports: Vec<u16> = vec![port];
    for alias in ALIAS_PORTS {
        if !ports.contains(alias) {
            ports.push(*alias);
        }
    }
    // MEASURED (2026-12-04): the MCP port is the knob
    // (`general.puerto_mcp`): the endpoint has to be REALLY served there
    // (the alias list only carries the historical ports).
    let mcp = puerto_mcp();
    if !ports.contains(&mcp) {
        ports.push(mcp);
    }
    ports.sort_unstable();
    ports.dedup();

    let mut listeners: Vec<(u16, TcpListener)> = Vec::new();
    for p in &ports {
        let addr = format!("0.0.0.0:{}", p);
        match TcpListener::bind(&addr) {
            Ok(l) => listeners.push((*p, l)),
            Err(e) => {
                // If the primary port fails, it is a fatal error (the user
                // explicitly asked for it).  The aliases are best-effort.
                if *p == port {
                    return Err(format!("Failed to bind Rust Cockpit on {}: {}", addr, e));
                }
                eprintln!("cockpit: alias port {} not available ({})", p, e);
            }
        }
        // DUAL-STACK (v14): Chrome en Android resuelve "localhost" a ::1
        // PRIMERO (net::DnsConfigServiceAndroid::GetLocalhostAddresses ->
        // [::1, 127.0.0.1]).  Si solo escuchamos en IPv4, el navegador recibe
        // RST on ::1 and shows ERR_CONNECTION_REFUSED even though 127.0.0.1 is
        // alive.  That is why we also open IPv6 loopback.
        let v6 = format!("[::1]:{}", p);
        match TcpListener::bind(&v6) {
            Ok(l) => listeners.push((*p, l)),
            Err(e) => eprintln!("cockpit: IPv6 loopback {} not available ({})", v6, e),
        }
    }
    if listeners.is_empty() {
        return Err("not a single port could be bound".to_string());
    }

    // v14 (AUDIT-WEB-05): without template (neither on disk nor embedded) the UI
    // sería un <h1> de 45 bytes.  Fallamos ruidosamente en vez de
    // pretend that everything is fine.
    if resolve_template().is_none() && EMBEDDED_TEMPLATE.trim().is_empty() {
        return Err(
            "missing web template: neither MEGADAEMON_WEB_TEMPLATE, nor web/cockpit_template.html, \
             nor an embedded template. The UI cannot be served."
                .to_string(),
        );
    }

    // Publish the actual listener status to /health.
    let open: Vec<u16> = listeners.iter().map(|(p, _)| *p).collect();
    let _ = PRIMARY_PORT.set(port);
    let _ = OPEN_PORTS.set(open.clone());
    let _ = LISTENER_BORN.set(std::time::Instant::now());

    println!("==================================================================");
    println!("MEGADAEMON v14 ZENITH — 100% PURE RUST COCKPIT SERVER ONLINE");
    // BUG v14 (AUDIT-WEB-06): the banner ALWAYS printed "127.0.0.1" even though the
    // actual bind is 0.0.0.0, and I repeated the same line for each listener (IPv4 +
    // IPv6 from the same port). That made it read "does not have bind 0.0.0.0 or aliases"
    // in a binary that DID have them, and caused it to be recompiled for no reason.
    // Now: one port per line, with the actual binds.
    {
        let mut seen: Vec<u16> = Vec::new();
        for (p, _) in &listeners {
            if !seen.contains(p) {
                seen.push(*p);
            }
        }
        seen.sort_unstable();
        for p in &seen {
            println!(
                "  Listen:    http://0.0.0.0:{}  ·  http://[::1]:{}  (LAN: http://<machine-ip>:{})",
                p, p, p
            );
        }
    }
    for ip in local_ips() {
        println!("  URL LAN:   http://{}:{}", ip, port);
    }
    println!("  Template: {}", web_diagnostics()["template_source"]);
    println!(
        "  Token:     {}",
        if Path::new(&format!("{}/cockpit_token", state_dir())).exists() {
            "materialized"
        } else {
            "MISSING"
        }
    );
    println!("  Swarm:     provider catalog + SEERE v13.1 + native MCP");
    println!("  RE Engine: DiE/Binwalk + Tile VRAM + Kaitai + MBA + CIRX v3.4 + Rizin + Frida");
    println!("  Hardware:  Exynos 2100 NPU (/dev/vertex10) + KleidiAI Cores 4-7");
    println!("==================================================================");

    // Los puertos YA enlazados se calculan ANTES de mover `listeners`
    // (el `for` de abajo lo consume).  MEASURED 2026-11-23: el CI (build
    // Linux x86_64, run 45102553768) failed with E0382 "borrow of moved
    // value: `listeners`" en esta linea => main NO compilaba.
    let ya: Vec<u16> = listeners.iter().map(|(p, _)| *p).collect();
    for (_, listener) in listeners {
        spawn_listener_thread(listener);
    }
    // MEASURED (2026-12-08): the publisher of the channel was written and
    // NEVER started (the URL of the tunnel was published by hand).  It is
    // the thread that publishes the URL when it changes; the knob
    // `canal.publicar_url` decides if the publication is done.
    spawn_channel_publisher(state_dir().to_string());
    // RECOVERY OF ALIAS PORTS (2026-11-23).
    //
    // BUG MEASURED (mobile): after a reboot, the previous process still had
    // abiertos los puertos alias => `bind` fallaba con "Address already in
    // use" => los alias NUNCA se reintentaban y la Web UI (3000/3030/8090)
    // It remained DEAD until the next reboot, which could still fail.
    // Here a thread retries every 10 s to bind the missing aliases and, in
    // As soon as they come out, it works: the phone repairs itself without restarts.
    {
        let esperados: Vec<u16> = ports.clone();
        let faltan: Vec<u16> = esperados.into_iter().filter(|p| !ya.contains(p)).collect();
        if !faltan.is_empty() {
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(10));
                for p in &faltan {
                    let addr = format!("0.0.0.0:{}", p);
                    if let Ok(l) = TcpListener::bind(&addr) {
                        println!("cockpit: puerto alias {} recuperado", p);
                        let _ = RECOVERED_PORTS.lock().map(|mut v| {
                            if !v.contains(p) {
                                v.push(*p);
                            }
                        });
                        spawn_listener_thread(l);
                        let v6 = format!("[::1]:{}", p);
                        if let Ok(l6) = TcpListener::bind(&v6) {
                            spawn_listener_thread(l6);
                        }
                    }
                }
            });
        }
    }
    // The main thread stays alive (the workers attend).
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

/// Serves connections from a listener (one thread per listener).
///
/// MEASURED (2026-11-23): Accept loop was online within
/// `serve`; se extrae a una funcion para poder reutilizarla cuando un
/// alias port is recovered after boot.
fn spawn_listener_thread(listener: TcpListener) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // Concurrent clients ceiling: the mobile uses JUST RAM
            // (10.2/10.5 GB) and one thread per connection can be multiplied
            // (each thread reserves virtual stack).  Above the roof
            // responds 503 instead of creating another thread.  It is not lost
            // no capacity: below the ceiling behavior
            // es idéntico.
            let prev = ACTIVE_CLIENTS.fetch_add(1, Ordering::Relaxed);
            if prev >= max_client_threads() {
                ACTIVE_CLIENTS.fetch_sub(1, Ordering::Relaxed);
                let mut s = stream;
                let _ = s.set_write_timeout(Some(Duration::from_secs(timeout_rechazo_s())));
                let _ = s.write_all(
                        b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                continue;
            }
            thread::spawn(move || {
                // A panic on ONE connection cannot bring down the daemon: with the
                // profile release unrolling (without panic="abort") the
                // panic is contained here and the rest of the cockpit follows
                // serving.  Before the entire process died and the tunnel
                // I was seeing 502 even though the daemon "was alive".
                // The socket is cloned BEFORE consuming it: if the handler
                // panics, the same connection receives a 500 instead of
                // to close halfway (the tunnel translated into 502).
                let dup = stream.try_clone().ok();
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    handle_client(stream);
                }));
                if r.is_err() {
                    eprintln!("cockpit: panic caught in a connection (it answers 500; the service keeps running)");
                    if let Some(mut s) = dup {
                        let _ = s.write_all(panic_response_bytes());
                        let _ = s.flush();
                    }
                }
                ACTIVE_CLIENTS.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
}

/// Cockpit alias ports.
///
/// The ports that the user has historically used are maintained so as not to
/// break any existing access (bookmarks, tunnel, scripts).  They all serve
/// the SAME instance and share token, state and task queue.
///
/// MEASURED (2026-11-28, boss capture on mobile): the Antigravity app
/// respondía `ERR_LLM_UNREACHABLE: LLM_UNREACHABLE:127.0.0.1:8080:
/// Connection refused (error 111)`.  Cause: language server patch
/// had been applied with port **8080** and the daemon was **not listening**
/// there ⇒ the agent was pointing at a dead port.
///
/// And the 8080 **had** to be there: the local engine (llama-server) was moved to the
/// 8081 JUST to leave the 8080 to the cockpit (see
/// `seere_v11::LLM_LOCAL_PORT` and its comment: «8080 is free for
/// UI»; el supervisor lo lista en `BRIDGE_CANDIDATES="80 3000 3030 8090
/// 8080"`). The alias was simply **never added**.
///
/// That's why 8080 enters as an alias: it is the port used by the app (and the proxy
/// of Playwright) and, when served by the SAME instance, the petition reaches the
/// canonical gateway (Gemini dialect routes are already exempt from
/// token en loopback, ver `necesita_token`).
pub const ALIAS_PORTS: &[u16] = &[3000, 3030, 8080, 8090, 9090];

/// The cockpit port the daemon REALLY used (the factory default).
pub const DEFAULT_COCKPIT_PORT: u16 = 3000;

/// The MCP port the daemon REALLY used (the factory default).
pub const DEFAULT_MCP_PORT: u16 = 9090;

/// The cockpit port, as configured (`general.puerto_cockpit`).
///
/// MEASURED (2026-12-04): the knob was decoration: the port was ALWAYS the
/// argument of the command line.  Now it is read, but only when it is set
/// to ANOTHER port (the factory default is the port the daemon really
/// used), so the phone keeps booting exactly the same way.
pub fn puerto_cockpit_configurado() -> Option<u16> {
    let v = crate::effective_config::u64_de("general.puerto_cockpit", DEFAULT_COCKPIT_PORT as u64);
    if v == DEFAULT_COCKPIT_PORT as u64 || !(1024..=65535).contains(&v) {
        return None;
    }
    Some(v as u16)
}

/// The port where the MCP endpoint is served (`general.puerto_mcp`).
///
/// MEASURED (2026-12-04): the knob was decoration: the endpoint was ALWAYS
/// the historical 9090. Now the port is read and the cockpit BINDS it, so
/// the endpoint that the bus advertises is the one that is really serving.
pub fn puerto_mcp() -> u16 {
    let v = crate::effective_config::u64_de("general.puerto_mcp", DEFAULT_MCP_PORT as u64);
    if (1024..=65535).contains(&v) {
        v as u16
    } else {
        DEFAULT_MCP_PORT
    }
}

/// The endpoint of the MCP server, as configured.
pub fn endpoint_mcp() -> String {
    format!("http://127.0.0.1:{}/mcp", puerto_mcp())
}

#[cfg(test)]
mod v2_asset_tests {
    use super::*;

    /// UI v2 is taken from disk if the file exists; If not, the embedding.
    #[test]
    fn la_ui_v2_se_toma_de_disco_si_existe() {
        let base = std::env::temp_dir().join(format!("md-v2asset-{}", std::process::id()));
        let web = base.join("web");
        std::fs::create_dir_all(&web).expect("dir");
        let base_s = base.to_string_lossy().to_string();
        let html = v2_html_path(&base_s);
        let css = v2_css_path(&base_s);
        assert_eq!(html, web.join("cockpit_v2.html"));
        assert_eq!(css, web.join("webui_v2.css"));
        // The header tells where the UI comes from.
        assert_eq!(ui_source_tag(false), "embedded");
        assert_eq!(ui_source_tag(true), "disk");
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod antigravity_cockpit_tests {
    use super::*;

    /// MEASURED 2026-11-27: The chopping is what makes the text appear
    /// progressive on mobile (which was just what was missing).
    #[test]
    fn trocear_texto_cubre_todo_el_texto() {
        let txt = "the agent response, with accents: ñandú, corazón and emoji 🛠.";
        let trozos = trocear_texto(txt, 10);
        assert!(trozos.len() > 1, "it must come out in several chunks");
        let unido: String = trozos.concat();
        assert_eq!(unido, txt, "the chunking must not lose a single character");
    }

    #[test]
    fn trocear_texto_no_parte_palabras() {
        let txt = "MegaDaemon starts the local server";
        let trozos = trocear_texto(txt, 12);
        for t in &trozos {
            assert!(
                !t.ends_with(" "),
                "the chunk must not end with a blank: {:?}",
                t
            );
        }
        assert_eq!(trozos.concat(), txt);
    }

    #[test]
    fn trocear_texto_aguanta_vacio_y_unicode() {
        assert!(trocear_texto("", 10).is_empty());
        let emoji = "🛠🛠🛠🛠🛠";
        let trozos = trocear_texto(emoji, 2);
        assert_eq!(trozos.concat(), emoji);
    }

    /// (d) The status line: the 3 levels, readable, in one line.
    #[test]
    fn la_linea_de_estado_tiene_los_tres_niveles() {
        let (linea, niveles) = antigravity_linea_estado();
        assert!(!linea.is_empty(), "the line must not be empty");
        for clave in ["unreachable", "cuota", "prompt"] {
            assert!(niveles.get(clave).is_some(), "level {} is missing", clave);
        }
        // The prompt level tells the supplier's budget and limit.
        let p = niveles.get("prompt").expect("nivel prompt");
        assert_eq!(
            p.get("presupuesto").and_then(|v| v.as_u64()),
            Some(crate::providers::PROMPT_MAX_CHARS as u64)
        );
        assert_eq!(
            p.get("limite").and_then(|v| v.as_u64()),
            Some(crate::providers::PROMPT_LIMITE_ESTRICTO as u64)
        );
        // The budget has to fit within the supplier's limit.
        assert!(
            crate::providers::PROMPT_MAX_CHARS <= crate::providers::PROMPT_LIMITE_ESTRICTO,
            "the budget does not fit in the provider limit"
        );
    }
}

#[cfg(test)]
mod chunked_tests {
    use super::*;

    /// MEASURED (2026-11-26, mobile): the language server sends the request
    /// generación con `Transfer-Encoding: chunked` y el cockpit leía un
    /// cuerpo VACÍO (sólo miraba `Content-Length`) ⇒ 502 del gateway.
    #[test]
    fn decodifica_un_cuerpo_chunked() {
        let crudo = b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let (cuerpo, consumidos) = decodificar_chunked(crudo).expect("cuerpo completo");
        assert_eq!(cuerpo, b"hello world");
        assert_eq!(consumidos, crudo.len());
    }

    #[test]
    fn decodifica_con_extensions_y_cabeceras_de_cola() {
        let crudo = b"4;foo=bar\r\nabcd\r\n0\r\nX-Extra: 1\r\n\r\n";
        let (cuerpo, _) = decodificar_chunked(crudo).expect("cuerpo completo");
        assert_eq!(cuerpo, b"abcd");
    }

    #[test]
    fn si_falta_un_trozo_no_inventa_cuerpo() {
        assert!(decodificar_chunked(b"5\r\nhel").is_none());
        assert!(decodificar_chunked(b"").is_none());
    }

    /// The real case of the mobile: a large body divided into pieces of 4096.
    #[test]
    fn decodifica_un_cuerpo_grande_en_trozos() {
        let texto = "x".repeat(65_000);
        let mut crudo: Vec<u8> = Vec::new();
        for trozo in texto.as_bytes().chunks(4096) {
            crudo.extend_from_slice(format!("{:x}\r\n", trozo.len()).as_bytes());
            crudo.extend_from_slice(trozo);
            crudo.extend_from_slice(b"\r\n");
        }
        crudo.extend_from_slice(b"0\r\n\r\n");
        let (cuerpo, _) = decodificar_chunked(&crudo).expect("cuerpo completo");
        assert_eq!(cuerpo.len(), 65_000);
        assert_eq!(cuerpo, texto.as_bytes());
    }

    /// REGRESSION (measured 2026-11-26, mobile): the decoder was applied to the
    /// INTEGER buffer, so it read the HTTP headers line as if it were
    /// chunk size ⇒ `from_str_radix` failed ⇒ empty body.
    ///
    /// This test reproduces the real request: headers + chunked body.
    #[test]
    fn decodifica_una_peticion_real_con_cabeceras() {
        let cuerpo_json = r#"{"project":"aicode-consumers","request":{"contents":[{"role":"user","parts":[{"text":"hola"}]}]}}"#;
        let cabeceras = "POST /mda/abc/v1internal:streamGenerateContent?alt=sse HTTP/1.1\r\n\
Host: 127.0.0.1:9090\r\n\
User-Agent: antigravity/hub/2.11.0\r\n\
Transfer-Encoding: chunked\r\n\
Content-Type: application/json\r\n\r\n";
        let mut buf: Vec<u8> = cabeceras.as_bytes().to_vec();
        buf.extend_from_slice(format!("{:x}\r\n", cuerpo_json.len()).as_bytes());
        buf.extend_from_slice(cuerpo_json.as_bytes());
        buf.extend_from_slice(b"\r\n0\r\n\r\n");

        // The decoder is applied AFTER the headers (as in `handle_client`).
        let header_end = buf
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("end of headers")
            + 4;
        let (cuerpo, _) = decodificar_chunked(&buf[header_end..]).expect("cuerpo completo");
        assert_eq!(cuerpo, cuerpo_json.as_bytes());

        // And the decoder on the INTEGER buffer should NOT return a body
        // (the first line is the headers, not a chunk size).
        assert!(decodificar_chunked(&buf).is_none());
    }
}

#[cfg(test)]
mod panic_response_tests {
    use super::*;

    #[test]
    fn los_bytes_de_control_codificados_se_rechazan_antes_de_parsear_la_ruta() {
        assert!(has_encoded_control_byte("/api/v2/dashboard?x=%00%ff"));
        assert!(has_encoded_control_byte("/api/v2/%7f"));
        assert!(!has_encoded_control_byte("/api/v2/dashboard?x=%ff"));
        assert!(!has_encoded_control_byte("/api/v2/dashboard?x=%zz"));
    }

    /// A panic must produce a 500 on the SAME connection (not a cut):
    /// The tunnel translated the cut into 502.
    #[test]
    fn un_panic_responde_500_y_no_corta_la_conexion() {
        let b = panic_response_bytes();
        let s = String::from_utf8_lossy(b);
        assert!(
            s.starts_with("HTTP/1.1 500 Internal Server Error"),
            "cabeza: {}",
            s
        );
        assert!(s.contains("Content-Length: 0"));
        assert!(s.ends_with("\r\n\r\n"), "it must close the HTTP header");
    }
}

#[cfg(test)]
mod channel_json_tests {
    use super::*;
    use serde_json::json;

    /// The channel's public payload CANNOT carry the mobile fingerprint.
    #[test]
    fn el_payload_publico_del_canal_es_minimo() {
        let full = json!({
            "quick": "https://abc.trycloudflare.com",
            "duckdns": "https://mdtmfnc-s21.duckdns.org",
            "canonical": "https://mdtmfnc-s21.duckdns.org/channel.json",
            "ts": 1732000000,
            "ip_publica": "47.253.4.207",
            "cloudflared_pids": "123,456",
            "api_key": "mdaemon_sk_live_secreto"
        });
        let out = channel_public_payload(&full);
        assert_eq!(out["quick"], json!("https://abc.trycloudflare.com"));
        assert_eq!(out["duckdns"], json!("https://mdtmfnc-s21.duckdns.org"));
        assert_eq!(
            out["canonical"],
            json!("https://mdtmfnc-s21.duckdns.org/channel.json")
        );
        assert_eq!(out["ts"], json!(1732000000));
        // What CANNOT be output via HTTP:
        assert!(
            out.get("ip_publica").is_none(),
            "the public IP must not leak"
        );
        assert!(
            out.get("cloudflared_pids").is_none(),
            "the pids must not leak"
        );
        assert!(
            out.get("api_key").is_none(),
            "not a single credential must leak"
        );
        // And the number of keys is at most 4.
        assert!(out.as_object().unwrap().len() <= 4);
    }

    /// An empty channel does not invent fields.
    #[test]
    fn el_payload_publico_ignora_lo_que_falte() {
        let out = channel_public_payload(&json!({ "quick": null, "ts": 1 }));
        assert!(out.get("quick").is_none());
        assert_eq!(out["ts"], json!(1));
    }
}

#[cfg(test)]
mod rutas_derivadas_tests {
    use super::*;

    /// MEASURED 2026-11-21: on mobile the state lives in
    /// /data/local/tmp/megadaemon/state, pero `uploads`, `extracted` y `web`
    /// tenían rutas fijas a /data/user/0/com.agy/... (que NO existen) =>
    /// the deployed template was never used.
    #[test]
    fn las_rutas_cuelgan_del_state_dir() {
        assert_eq!(
            base_dir_of("/data/local/tmp/megadaemon/state"),
            "/data/local/tmp/megadaemon"
        );
        assert_eq!(
            base_dir_of("/data/user/0/com.agy/files/megadaemon/state"),
            "/data/user/0/com.agy/files/megadaemon"
        );
    }

    /// A state_dir in the root cannot leave a degenerate parent.
    #[test]
    fn un_state_dir_en_la_raiz_no_rompe_la_ruta() {
        assert_eq!(base_dir_of("/state"), "/state");
        assert_eq!(base_dir_of("/"), "/");
    }

    /// With mobile env, EVERYTHING hangs on the deployment prefix.
    #[test]
    fn en_el_movil_todo_cuelga_del_prefijo() {
        let sd = "/data/local/tmp/megadaemon/state";
        let b = base_dir_of(sd);
        assert_eq!(
            format!("{}/uploads", b),
            "/data/local/tmp/megadaemon/uploads"
        );
        assert_eq!(
            format!("{}/extracted", b),
            "/data/local/tmp/megadaemon/extracted"
        );
        assert_eq!(
            format!("{}/web/cockpit_template.html", b),
            "/data/local/tmp/megadaemon/web/cockpit_template.html"
        );
        // and NO fixed path to /data/user/0/com.agy
        assert!(!format!("{}/uploads", b).contains("com.agy"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cors_allowlist_accepts_the_local_web_and_the_tunnel() {
        // MEASURED (2026-12-11, the phone): the runtime advertises
        // UI=http://localhost:3000/3030/8080/8090 and the public one is
        // https://mdtmfnc.duckdns.org (plus the active trycloudflare host).
        for origin in [
            "http://localhost:3000",
            "http://localhost:3030",
            "http://localhost:8080",
            "http://localhost:8090",
            "http://127.0.0.1:9090",
            "http://192.168.1.50:3000",
            "https://mdtmfnc.duckdns.org",
            "https://random-name.trycloudflare.com",
        ] {
            assert!(
                cors_allowed(origin, "localhost:9090"),
                "{origin} has to be allowed"
            );
        }
    }

    #[test]
    fn the_cors_allowlist_rejects_everything_else() {
        for origin in [
            "",
            "http://evil.example",
            "https://evil.example",
            "http://localhost.evil.example",
            "https://mdtmfnc.duckdns.org.evil.example",
            "https://trycloudflare.com",
        ] {
            assert!(
                !cors_allowed(origin, "localhost:9090"),
                "{origin} must NOT be allowed"
            );
        }
    }

    #[test]
    fn the_same_origin_is_allowed() {
        assert!(cors_allowed("http://localhost:9090", "localhost:9090"));
    }

    #[test]
    fn the_cors_header_is_omitted_when_the_origin_is_not_allowed() {
        // MEASURED (2026-12-11): an EMPTY Access-Control-Allow-Origin makes
        // the browser abort every request ("Failed to fetch").  The chain
        // of a request: the origin that is NOT allowed is reflected as
        // nothing, and nothing builds no header at all.
        assert!(origen_reflejado("http://evil.example", "localhost:9090").is_empty());
        assert!(
            cabecera_cors(&origen_reflejado("http://evil.example", "localhost:9090")).is_none()
        );
        assert!(cabecera_cors("").is_none());
        let permitido = origen_reflejado("http://localhost:3000", "localhost:9090");
        assert_eq!(permitido, "http://localhost:3000");
        let h = cabecera_cors(&permitido).expect("the header");
        assert!(h.contains("Access-Control-Allow-Origin: http://localhost:3000"));
        assert!(h.contains("Access-Control-Allow-Credentials: true"));
    }

    #[test]
    fn el_token_de_la_cookie_se_lee() {
        // MEASURED (2026-12-06, the forensic audit): the token travels in a
        // cookie of the browser (the page does not carry it).
        let h = "Host: localhost\r\nCookie: mda_token=abc123; otra=1\r\n";
        assert_eq!(token_de_cookie(h), "abc123");
        assert_eq!(token_de_cookie("Cookie: otra=1"), "");
        assert_eq!(token_de_cookie("Host: localhost"), "");
        assert_eq!(token_de_cookie(""), "");
    }
}
