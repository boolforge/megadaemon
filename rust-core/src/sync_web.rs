//! MegaDaemon v13.3 — Capa de sincronización **servidor**.
//!
//! Lo que hace [`crate::sync`] es la copia *local* (cachés y bases de datos
//! privadas de cada app).  Esta capa trae el resto: el historial que vive en
//! la nube.
//!
//! Tres mecanismos, complementarios y automáticos:
//!
//! 1. **Cosecha de sesión** (`harvest_sessions`): se leen las cookies en
//!    claro de las WebView de las apps, el token de la app de DeepSeek y la
//!    `last_app_key` de Kimi.  Lo que esté en claro se usa; lo que esté
//!    cifrado por el keystore se documenta como pendiente.
//! 2. **Pull por API** (`web_pull`): con esa sesión se consulta el endpoint
//!    real que usa cada web (los mismos que consumen las apps) y se
//!    normaliza al esquema común.
//! 3. **Ingesta de exportación oficial** (`ingest_export`): los ficheros que
//!    los propios servicios generan (ChatGPT, Anthropic, Google Takeout) se
//!    parsean tal cual.  Es la vía con máxima fidelidad y la que cubre
//!    servicios sin API pública.
//!
//! Principio: **no se inventan datos**.  Si la sesión está caducada o el
//! servicio responde 401/403, se reporta el error exacto y se sigue; nunca
//! se fabrican conversaciones vacías para "rellenar".

use megadaemon_login::account::{AccountKind, AccountRef};
use megadaemon_webhttp::{
    describe_headers, redact, ChunkReader, Head, HttpError, Limits, Request, SseEvent, SseReader,
};
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Sesión cosechada de un servicio.
#[derive(Clone, Debug)]
pub struct Session {
    pub service: String,
    /// The account of the session (None when the daemon does not know yet
    /// which account it is: the session is reported anyway, without account).
    pub account: Option<AccountRef>,
    pub cookie: String,
    pub bearer: String,
    pub source: String,
    pub note: String,
}

fn sync_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("sync")
}

fn vault_path() -> std::path::PathBuf {
    sync_dir().join("sessions.json")
}

/// WebView de cada app: las cookies de sesión suelen estar en claro.
const COOKIE_SOURCES: &[(&str, &str)] = &[
    (
        "chatgpt",
        "/data/data/com.openai.chatgpt/app_webview/Default/Cookies",
    ),
    (
        "claude",
        "/data/data/com.anthropic.claude/app_webview/Default/Cookies",
    ),
    (
        "deepseek",
        "/data/data/com.deepseek.chat/app_webview/Default/Cookies",
    ),
    (
        "kimi",
        "/data/data/com.moonshot.kimichat/app_webview/Default/Cookies",
    ),
    (
        "gemini",
        "/data/data/com.google.android.apps.bard/app_webview/Default/Cookies",
    ),
];

/// Cookies de analítica/ads que no aportan nada y sólo ruido.
const ANALYTICS_COOKIES: &[&str] = &[
    "_ga",
    "_gid",
    "_gcl_au",
    "gcl_aw_p",
    "_gac_",
    "_gad_",
    "__gads",
    "__gpi",
    "_clck",
    "_clsk",
    "ide",
    "muid",
    "test_cookie",
    "amzn_",
    "frc_",
    "ajs_anonymous_id",
    "amplitude",
    "mixpanel",
    "sensorsdata",
    "baidu",
    "_is_gd",
    "_is_c",
    "Hm_lvt_",
    "Hm_lpvt_",
    "loginexpiry",
    "yandex",
    "_ym_",
    "vk_",
    "tns_",
];

/// ¿Esta cookie sirve para autenticar?
///
/// Criterio: se descarta **todo lo que sea analítica/ads** y se conserva el
/// resto.  La regla de "lista blanca" era demasiado estricta: los servicios
/// anti-bot (Cloudflare) exigen cookies de estado (`__cf_bm`, `__cflb`) y de
/// cliente (`oai-did`, `_dd_s`) que no contienen nada identificable por sí
/// solas pero sin las cuales la API responde 401.
fn is_interesting_cookie(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if n.is_empty() {
        return false;
    }
    !ANALYTICS_COOKIES
        .iter()
        .any(|a| n.starts_with(&a.to_ascii_lowercase()))
}

/// Extrae cookies en claro de una base de datos de Chromium.
///
/// `sqlite3` no está en el intérprete de Rust, así que se delega en el
/// extractor Python embebido (`--cookies`): ya sabe abrir cookies cifradas
/// con el esquema de Chromium y devuelve el JSON.
fn cookies_via_extractor() -> Vec<(String, String, String, Vec<Value>)> {
    let mut out = vec![];
    let Some(cmd) = crate::sync::extractor_cmd(&["--cookies"]) else {
        return out;
    };
    let res = crate::android::root_exec(
        &cmd,
        crate::effective_config::u64_de("conversations.web_harvest_timeout_ms", 120_000),
        crate::effective_config::u64_de("conversations.web_harvest_max_output_bytes", 512 * 1024)
            as usize,
    );
    for line in res.stdout.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if v.get("__cookies__").is_none() {
            continue;
        }
        let origin = v["origin"].as_str().unwrap_or("").to_string();
        let mut jar = vec![];
        for c in v["cookies"].as_array().cloned().unwrap_or_default() {
            let name = c["name"].as_str().unwrap_or("").to_string();
            if !is_interesting_cookie(&name) {
                continue;
            }
            // Las cifradas no se pueden usar sin descifrar el keystore.
            if c["encrypted"].as_bool().unwrap_or(false) {
                continue;
            }
            let val = c["value"].as_str().unwrap_or("").to_string();
            if val.is_empty() {
                continue;
            }
            jar.push(json!({ "name": name, "value": val }));
        }
        out.push((origin, String::new(), String::new(), jar));
    }
    out
}

/// Extrae un valor concreto de un fichero XML de SharedPreferences.
fn pref_value(path: &str, key: &str) -> Option<String> {
    let txt = fs::read_to_string(path).ok()?;
    let needle = format!("name=\"{}\"", key);
    let idx = txt.find(&needle)?;
    let rest = &txt[idx..];
    let gt = rest.find('>')? + 1;
    let end = rest[gt..].find('<')? + gt;
    Some(rest[gt..end].trim().to_string())
}

/// Tokens de sesión que las apps guardan en su almacenamiento privado.
fn app_tokens_via_extractor() -> Vec<(String, String, String)> {
    let mut out = vec![];
    let Some(cmd) = crate::sync::extractor_cmd(&["--harvest"]) else {
        return out;
    };
    let res = crate::android::root_exec(
        &cmd,
        crate::effective_config::u64_de("conversations.web_harvest_timeout_ms", 120_000),
        crate::effective_config::u64_de("conversations.web_harvest_max_output_bytes", 512 * 1024)
            as usize,
    );
    for line in res.stdout.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if v.get("__app_token__").is_some() {
            out.push((
                v["service"].as_str().unwrap_or("").to_string(),
                v["token"].as_str().unwrap_or("").to_string(),
                v["source"].as_str().unwrap_or("").to_string(),
            ));
        }
    }
    out
}

/// Cosecha sesiones de todas las fuentes disponibles.
pub fn harvest_sessions() -> Value {
    harvest_sessions_for(None)
}

/// Harvests the sessions and tags every one with the account it belongs to.
///
/// MEASURED (2026-12-04, the boss): "every synced account has to be
/// distinguished by its identifier... the harvest keeps the accounts apart
/// and nothing is merged across accounts".
///
/// `cuenta` is the account the sign in just used (the one of the owner):
/// it is REGISTERED here and from now on every session of that service
/// carries its account.  The sessions of a service with no registered
/// account are reported WITHOUT account (none is invented).
pub fn harvest_sessions_for(cuenta: Option<&AccountRef>) -> Value {
    if let Some(c) = cuenta {
        if !c.service.is_empty() {
            registra_cuenta(c);
        }
    }
    let cuentas = cuentas_registradas();
    let mut sessions: Vec<Session> = vec![];
    let mut notes: Vec<String> = vec![];

    // 1) cookies de las WebView de las apps (en claro)
    let jars = cookies_via_extractor();
    for (origin, _a, _b, jar) in &jars {
        if jar.is_empty() {
            continue;
        }
        let svc = if origin.contains("chatgpt") {
            "chatgpt"
        } else if origin.contains("claude") {
            "claude"
        } else if origin.contains("deepseek") {
            "deepseek"
        } else if origin.contains("kimi") {
            "kimi"
        } else if origin.contains("gemini") {
            "gemini"
        } else if origin.contains("chrome") {
            "chrome"
        } else if origin.contains("edge") {
            "edge"
        } else {
            continue;
        };
        // Orden por relevancia: primero las cookies de sesión y de estado
        // anti-bot, después el resto.  Se limitan a 40 para no exceder los
        // límites de cabecera.
        let mut scored: Vec<(u8, String)> = jar
            .iter()
            .map(|c| {
                let n = c["name"].as_str().unwrap_or("").to_ascii_lowercase();
                let prio = if n.contains("next-auth.session") || n == "sessionkey" {
                    0
                } else if n == "cf_clearance" || n.starts_with("__cf") || n == "__cflb" {
                    1
                } else if n.starts_with("oai-") || n.starts_with("_dd_") || n.starts_with("ds_") {
                    2
                } else {
                    3
                };
                (
                    prio,
                    format!(
                        "{}={}",
                        c["name"].as_str().unwrap_or(""),
                        c["value"].as_str().unwrap_or("")
                    ),
                )
            })
            .collect();
        scored.sort_by_key(|(p, _)| *p);
        let cookie = scored
            .into_iter()
            .take(crate::effective_config::u64_de("conversations.web_cookies_max", 40) as usize)
            .map(|(_, c)| c)
            .collect::<Vec<String>>()
            .join("; ");
        sessions.push(Session {
            service: svc.to_string(),
            account: cuenta_de_servicio(&cuentas, svc),
            cookie,
            bearer: String::new(),
            source: format!("webview:{}", origin),
            note: "cookies en claro de la WebView de la app".into(),
        });
    }

    // 2) tokens de las apps (DeepSeek `app_user_info.token`, Kimi
    //    `last_app_key`, tokens de WebView de ChatGPT/Claude/Gemini).
    let mut seen_tokens: Vec<String> = vec![];
    for (svc, token, source) in app_tokens_via_extractor() {
        if token.len() < 16 || seen_tokens.contains(&token) {
            continue;
        }
        seen_tokens.push(token.clone());
        sessions.push(Session {
            service: svc.clone(),
            account: cuenta_de_servicio(&cuentas, &svc),
            cookie: String::new(),
            bearer: token,
            source,
            note: "token de sesión de la app (puede estar caducado)".into(),
        });
    }
    if !seen_tokens.iter().any(|_| true) {
        notes.push("no se ha encontrado ningún token de sesión legible".into());
    }

    // 4) Chrome: las cookies están cifradas por el keystore → no son
    //    utilizables sin descifrado en proceso (Frida).  Se deja constancia.
    notes.push(
        "chrome: cookies cifradas por AndroidKeyStore (no exportables); \
         para las cuentas reales hay que inyectarse en el proceso (Frida) o \
         usar la exportación oficial del servicio"
            .into(),
    );

    // Guarda la bóveda (0600).
    let dir = sync_dir();
    let _ = fs::create_dir_all(&dir);
    let vault: Vec<Value> = sessions
        .iter()
        .map(|s| {
            json!({
                "service": s.service, "cookie": s.cookie, "bearer": s.bearer,
                "source": s.source, "note": s.note,
                "account": s.account.as_ref().map(json_de_cuenta),
                "harvested_at": now_secs(),
            })
        })
        .collect();
    let _ = fs::write(
        vault_path(),
        serde_json::to_string_pretty(&vault).unwrap_or_default(),
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(vault_path(), fs::Permissions::from_mode(0o600));
    }

    json!({
        "ok": true,
        "sessions": sessions.len(),
        "by_service": sessions.iter().map(|s| s.service.clone()).collect::<Vec<String>>(),
        "by_account": sessions
            .iter()
            .filter_map(|s| s.account.as_ref().map(|c| c.key()))
            .collect::<Vec<String>>(),
        "cuentas": cuentas
            .iter()
            .map(|c| json!({
                "service": c.service,
                "id": c.id,
                "kind": c.kind,
                "label": c.label,
                "fingerprint": c.fingerprint,
            }))
            .collect::<Vec<Value>>(),
        "vault": vault_path().to_string_lossy(),
        "notes": notes,
    })
}

/// The identity of an account, as it travels in the reports.
fn json_de_cuenta(c: &AccountRef) -> Value {
    json!({
        "service": c.service,
        "id": c.id,
        "kind": c.kind.as_str(),
        "label": c.label,
        "fingerprint": c.fingerprint(),
    })
}

/// Una cuenta desde su JSON.
fn cuenta_de_json(v: &Value) -> Option<AccountRef> {
    let service = v.get("service")?.as_str()?.to_string();
    if service.is_empty() {
        return None;
    }
    let kind = match v.get("kind").and_then(|k| k.as_str()).unwrap_or("email") {
        "phone" => AccountKind::Phone,
        "user" => AccountKind::User,
        "google_account" => AccountKind::GoogleAccount,
        _ => AccountKind::Email,
    };
    Some(AccountRef {
        service,
        id: v
            .get("id")
            .and_then(|i| i.as_str())
            .unwrap_or("")
            .to_string(),
        kind,
        label: v
            .get("label")
            .and_then(|l| l.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

/// La cuenta registrada de un servicio.
fn cuenta_de_servicio(cuentas: &[CuentaRegistrada], servicio: &str) -> Option<AccountRef> {
    cuentas
        .iter()
        .find(|c| c.service == servicio)
        .and_then(|c| {
            cuenta_de_json(&json!({
                "service": c.service,
                "id": c.id,
                "kind": c.kind,
                "label": c.label,
            }))
        })
}

/// An account that the daemon knows.
///
/// MEASURED (2026-12-04, CI run 47438094390): the registry is written with
/// `serde_json::to_string_pretty`, so the type has to be `Serialize`.
#[derive(Clone, Debug, serde::Serialize)]
pub struct CuentaRegistrada {
    /// The service of the account.
    pub service: String,
    /// The identifier of the account.
    pub id: String,
    /// The kind of the identifier (email, phone, user, google_account).
    pub kind: String,
    /// The label that the owner sees.
    pub label: String,
    /// The fingerprint of the account (16 hexadecimal characters).
    pub fingerprint: String,
    /// When it was registered.
    pub at: u64,
}

/// The file with the registry of the accounts.
fn ruta_cuentas() -> std::path::PathBuf {
    sync_dir().join("accounts.json")
}

/// The registry of the accounts that the daemon knows.
pub fn cuentas_registradas() -> Vec<CuentaRegistrada> {
    let Ok(txt) = fs::read_to_string(ruta_cuentas()) else {
        return vec![];
    };
    let Ok(v) = serde_json::from_str::<Value>(&txt) else {
        return vec![];
    };
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    Some(CuentaRegistrada {
                        service: e.get("service")?.as_str()?.to_string(),
                        id: e.get("id")?.as_str()?.to_string(),
                        kind: e.get("kind")?.as_str()?.to_string(),
                        label: e.get("label")?.as_str()?.to_string(),
                        fingerprint: e.get("fingerprint")?.as_str()?.to_string(),
                        at: e.get("at").and_then(|a| a.as_u64()).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Registers an account (the login does it after a good sign in).
///
/// The accounts are kept PER SERVICE: the login of one app says nothing
/// about the others, and the ones that are not known stay without account
/// (they are never guessed).
pub fn registra_cuenta(account: &AccountRef) {
    let mut cuentas = cuentas_registradas();
    cuentas.retain(|c| !(c.service == account.service && c.id == account.id));
    cuentas.push(CuentaRegistrada {
        service: account.service.clone(),
        id: account.id.clone(),
        kind: account.kind.as_str().to_string(),
        label: account.label.clone(),
        fingerprint: account.fingerprint(),
        at: now_secs(),
    });
    let dir = sync_dir();
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(
        ruta_cuentas(),
        serde_json::to_string_pretty(&cuentas).unwrap_or_default(),
    );
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Carga la bóveda de sesiones.
pub(crate) fn load_vault() -> Vec<Session> {
    let Ok(txt) = fs::read_to_string(vault_path()) else {
        return vec![];
    };
    let Ok(v) = serde_json::from_str::<Value>(&txt) else {
        return vec![];
    };
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|s| Session {
                    service: s["service"].as_str().unwrap_or("").to_string(),
                    account: s["account"]
                        .as_object()
                        .and_then(|o| cuenta_de_json(&Value::Object(o.clone()))),
                    cookie: s["cookie"].as_str().unwrap_or("").to_string(),
                    bearer: s["bearer"].as_str().unwrap_or("").to_string(),
                    source: s["source"].as_str().unwrap_or("").to_string(),
                    note: s["note"].as_str().unwrap_or("").to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Petición HTTP GET con el `curl` del dispositivo.
///
/// Devuelve (status, cuerpo).  Se usa `curl` en vez de un cliente TLS de Rust
/// porque Cloudflare rechaza (401/403) las peticiones con huella TLS distinta
/// a la de un navegador, aunque la cookie sea válida.
fn http_get(url: &str, cookie: &str, bearer: &str, ua: &str) -> (u16, String) {
    let Some(curl) = crate::sync::curl_path() else {
        return (0, "no hay curl en el dispositivo".into());
    };
    let mut cmd = format!(
        "{} -s --compressed -m 45 -w '\n__MD_HTTP__%{{http_code}}' -H 'User-Agent: {}' -H 'Accept: application/json, text/plain, */*'",
        crate::android::sh_quote(&curl),
        ua
    );
    if !cookie.is_empty() {
        cmd.push_str(&format!(" -H 'Cookie: {}'", cookie.replace('\'', "'\''")));
    }
    if !bearer.is_empty() {
        cmd.push_str(&format!(
            " -H 'Authorization: Bearer {}'",
            bearer.replace('\'', "'\''")
        ));
    }
    cmd.push_str(&format!(" '{}'", url.replace('\'', "'\''")));
    let r = crate::android::root_exec(
        &cmd,
        crate::effective_config::u64_de("conversations.web_http_timeout_ms", 60_000),
        crate::effective_config::u64_de("conversations.web_http_max_output_bytes", 8 * 1024 * 1024)
            as usize,
    );
    if r.timed_out {
        return (0, "timeout".into());
    }
    let out = r.stdout;
    match out.rfind("__MD_HTTP__") {
        Some(pos) => {
            let (body, tail) = out.split_at(pos);
            let code: u16 = tail["__MD_HTTP__".len()..].trim().parse().unwrap_or(0);
            (code, body.trim_end().to_string())
        }
        None => (0, out.trim().to_string()),
    }
}

const UA: &str = "Mozilla/5.0 (Linux; Android 14; SM-G998B) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36";

/// The User-Agent of the web pull (the knob decides it).
///
/// MEASURED (2026-12-04): it was a constant of the module, so the owner of
/// the instance could not change it (some services answer differently to a
/// different agent).
fn user_agent() -> String {
    crate::effective_config::string_de("conversations.user_agent", UA)
}

// --------------------------------------------------------------------------- //
// POST y lector de streams
// --------------------------------------------------------------------------- //
//
// MEASURED (2026-12-04): this layer only had a GET: without a POST and
// without a reader of streams NOTHING could be sent to any service.  The
// transport is still the `curl` of the device (Cloudflare tells the TLS
// fingerprints apart: with a Rust client the service answers 401/403 even
// with a valid cookie), but the rules of the request and of the stream live
// in `megadaemon_webhttp`, which is tested with a local server and never
// touches the network.

/// The `curl` of the device, read while it answers.
///
/// The output of the process is read by a thread and handed over through a
/// channel: that is what lets the daemon read a stream of events AS THEY
/// ARRIVE (what an SSE needs) without leaving a zombie behind.
struct Curler {
    rx: Receiver<std::io::Result<Vec<u8>>>,
    err: Arc<Mutex<String>>,
    child: Option<Child>,
}

impl Drop for Curler {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Curler {
    /// Starts the `curl` of the device with the command given.
    fn start(cmd: &str) -> Result<Curler, String> {
        let mut child = Command::new("su")
            .arg("-mm")
            .arg("-c")
            .arg(cmd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not start the curl of the device: {}", e))?;
        let salida = child.stdout.take();
        let errores = child.stderr.take();
        let (tx, rx) = mpsc::channel::<std::io::Result<Vec<u8>>>();
        let err = Arc::new(Mutex::new(String::new()));
        let err_hilo = Arc::clone(&err);
        thread::spawn(move || {
            if let Some(mut s) = salida {
                let mut buf = [0u8; 8192];
                loop {
                    match s.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx.send(Ok(buf[..n].to_vec())).is_err() {
                                break;
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(Err(e));
                            break;
                        }
                    }
                }
            }
            // The end of the stream: an empty piece.
            let _ = tx.send(Ok(Vec::new()));
        });
        thread::spawn(move || {
            if let Some(mut s) = errores {
                let mut buf = [0u8; 1024];
                let mut acc = String::new();
                loop {
                    match s.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if acc.len() < 4096 {
                                acc.push_str(&String::from_utf8_lossy(&buf[..n]));
                            }
                        }
                        Err(_) => break,
                    }
                }
                if let Ok(mut w) = err_hilo.lock() {
                    *w = acc;
                }
            }
        });
        Ok(Curler {
            rx,
            err,
            child: Some(child),
        })
    }

    /// The next piece of the output (None when it ends).
    fn next_piece(&mut self, deadline: Instant) -> Result<Option<Vec<u8>>, String> {
        let now = Instant::now();
        if now >= deadline {
            return Err("timeout".into());
        }
        match self.rx.recv_timeout(deadline - now) {
            Ok(Ok(pieza)) => Ok(if pieza.is_empty() { None } else { Some(pieza) }),
            Ok(Err(e)) => Err(format!("network error: {}", e)),
            Err(RecvTimeoutError::Timeout) => Err("timeout".into()),
            Err(RecvTimeoutError::Disconnected) => Ok(None),
        }
    }

    /// What the `curl` said when it failed.
    fn error(&self) -> String {
        self.err
            .lock()
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }
}

/// The body of the answer of the `curl`, piece by piece.
struct CurlerBody {
    curler: Curler,
    pending: Vec<u8>,
    deadline: Instant,
}

impl ChunkReader for CurlerBody {
    fn read_chunk(&mut self, max: usize) -> Result<Option<Vec<u8>>, HttpError> {
        if !self.pending.is_empty() {
            let n = max.max(1).min(self.pending.len());
            let out = self.pending[..n].to_vec();
            self.pending.drain(..n);
            return Ok(Some(out));
        }
        match self.curler.next_piece(self.deadline) {
            Ok(Some(pieza)) => Ok(Some(pieza)),
            Ok(None) => Ok(None),
            Err(e) if e == "timeout" => Err(HttpError::Timeout),
            Err(e) => Err(HttpError::Io(e)),
        }
    }
}

/// The command of the `curl` of a POST.
///
/// The request is the object of `megadaemon_webhttp`: the SAME object that
/// the dry run shows, so what the user confirms is what goes out.
fn curl_post_cmd(req: &Request, timeout_ms: u64, streaming: bool) -> Option<String> {
    let curl = crate::sync::curl_path()?;
    let seg = (timeout_ms / 1000).max(1);
    let mut cmd = format!(
        "{} -sS --compressed -m {} -D -",
        crate::android::sh_quote(&curl),
        seg
    );
    if streaming {
        // Without the buffer of curl the body arrives as it is produced.
        cmd.push_str(" -N");
    }
    for (name, value) in &req.headers {
        cmd.push_str(&format!(
            " -H {}",
            crate::android::sh_quote(&format!("{}: {}", name, value))
        ));
    }
    if !req.body.is_empty() {
        let body = String::from_utf8_lossy(&req.body).into_owned();
        // --data-binary sends the body as it is; a body that starts with an
        // @ would be read from a file, so that case goes with --data-raw.
        let flag = if body.starts_with('@') {
            "--data-raw"
        } else {
            "--data-binary"
        };
        cmd.push_str(&format!(" {} {}", flag, crate::android::sh_quote(&body)));
    }
    cmd.push_str(&format!(" {}", crate::android::sh_quote(&req.url)));
    Some(cmd)
}

/// Reads the head of the answer of the `curl` and returns the bytes that
/// come after it.
fn head_curl(curler: &mut Curler, deadline: Instant) -> Result<(Head, Vec<u8>), String> {
    let mut raw: Vec<u8> = Vec::new();
    loop {
        if let Some(pos) = megadaemon_webhttp::find_head_end(&raw) {
            let head = megadaemon_webhttp::parse_head(&raw[..pos]).map_err(|e| e.to_string())?;
            return Ok((head, raw[pos + 4..].to_vec()));
        }
        if raw.len() > 64 * 1024 {
            return Err("the head of the answer is too big".into());
        }
        match curler.next_piece(deadline)? {
            Some(pieza) => raw.extend_from_slice(&pieza),
            None => return Err("the connection closed before the head".into()),
        }
    }
}

/// Removes the values of the headers from a text.
///
/// It is the last line of defense: a message of the device, a body of an
/// error, a log.
fn sin_secretos(texto: &str, req: &Request) -> String {
    let secretos: Vec<&str> = req.headers.iter().map(|(_, v)| v.as_str()).collect();
    redact(texto, &secretos)
}

/// A POST with the `curl` of the device.  Returns (status, body).
///
/// It is the POST of the layer: the next services (Kimi, DeepSeek, Grok,
/// ChatGPT) answer with the same transport and only change the body.
pub fn http_post(
    req: &Request,
    timeout_ms: u64,
    max_bytes: usize,
) -> Result<(u16, String), String> {
    let Some(cmd) = curl_post_cmd(req, timeout_ms, false) else {
        return Err("there is no curl in the device".into());
    };
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut curler = Curler::start(&cmd)?;
    let (head, pending) = match head_curl(&mut curler, deadline) {
        Ok(x) => x,
        Err(e) => {
            let detalle = curler.error();
            let msg = if detalle.is_empty() {
                e
            } else {
                format!("{} ({})", e, detalle)
            };
            return Err(sin_secretos(&msg, req));
        }
    };
    let mut acc: Vec<u8> = Vec::new();
    if !pending.is_empty() {
        if pending.len() > max_bytes {
            return Err(format!(
                "the answer is bigger than the cap of {} bytes",
                max_bytes
            ));
        }
        acc.extend_from_slice(&pending);
    }
    loop {
        match curler.next_piece(deadline) {
            Ok(Some(pieza)) => {
                if acc.len() + pieza.len() > max_bytes {
                    return Err(format!(
                        "the answer is bigger than the cap of {} bytes",
                        max_bytes
                    ));
                }
                acc.extend_from_slice(&pieza);
            }
            Ok(None) => break,
            Err(e) => return Err(sin_secretos(&e, req)),
        }
    }
    Ok((head.status, String::from_utf8_lossy(&acc).into_owned()))
}

/// A POST whose answer is a stream of events.
///
/// The reader of the stream is the one of `megadaemon_webhttp`: the same
/// that the tests of that crate use against a local server.
fn http_post_sse(
    req: &Request,
    timeout_ms: u64,
    max_bytes: usize,
) -> Result<(u16, Vec<SseEvent>), String> {
    let Some(cmd) = curl_post_cmd(req, timeout_ms, true) else {
        return Err("there is no curl in the device".into());
    };
    let limits = Limits::new(timeout_ms, max_bytes);
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut curler = Curler::start(&cmd)?;
    let (head, pending) = match head_curl(&mut curler, deadline) {
        Ok(x) => x,
        Err(e) => {
            let detalle = curler.error();
            let msg = if detalle.is_empty() {
                e
            } else {
                format!("{} ({})", e, detalle)
            };
            return Err(sin_secretos(&msg, req));
        }
    };
    let fuente = Box::new(CurlerBody {
        curler,
        pending,
        deadline,
    });
    let mut reader = SseReader::new(fuente, limits);
    let eventos: Vec<SseEvent> = reader.by_ref().collect();
    if let Some(e) = reader.error() {
        return Err(sin_secretos(&e.to_string(), req));
    }
    Ok((head.status, eventos))
}

/// Pull por API de un servicio. Devuelve (conversaciones, mensaje de error).
fn pull_service(service: &str, session: &Session) -> (Vec<Value>, Option<String>) {
    match service {
        "chatgpt" => {
            let mut out = vec![];
            let mut offset = 0;
            let mut total = 0i64;
            while offset < crate::effective_config::u64_de("conversations.chatgpt_max_pages", 500) {
                let url = format!(
                    "https://chatgpt.com/backend-api/conversations?offset={}&limit={}",
                    offset,
                    crate::effective_config::u64_de("conversations.chatgpt_page_limit", 25)
                );
                let (st, body) = http_get(&url, &session.cookie, "", user_agent().as_str());
                if st == 0 {
                    return (vec![], Some(format!("http: {}", body)));
                }
                if st != 200 {
                    return (vec![], Some(format!("HTTP {} en {}", st, url)));
                }
                let Ok(v) = serde_json::from_str::<Value>(&body) else {
                    return (vec![], Some("respuesta no JSON".into()));
                };
                total = v["total"].as_i64().unwrap_or(0);
                let items = v["items"].as_array().cloned().unwrap_or_default();
                if items.is_empty() {
                    break;
                }
                let n_items = items.len();
                for it in items {
                    let id = it["id"].as_str().unwrap_or("").to_string();
                    if id.is_empty() {
                        continue;
                    }
                    let title = it["title"].as_str().unwrap_or("").to_string();
                    let updated = it["update_time"].as_f64().unwrap_or(0.0);
                    // detalle completo
                    let (st2, body2) = http_get(
                        &format!("https://chatgpt.com/backend-api/conversation/{}", id),
                        &session.cookie,
                        "",
                        user_agent().as_str(),
                    );
                    let mut msgs = vec![];
                    if st2 == 200 {
                        if let Ok(cv) = serde_json::from_str::<Value>(&body2) {
                            if let Some(mapping) = cv["mapping"].as_object() {
                                let mut nodes: Vec<(&String, &Value)> = mapping.iter().collect();
                                nodes.sort_by(|a, b| {
                                    let ta = a.1["message"]["create_time"].as_f64().unwrap_or(0.0);
                                    let tb = b.1["message"]["create_time"].as_f64().unwrap_or(0.0);
                                    ta.partial_cmp(&tb).unwrap_or(std::cmp::Ordering::Equal)
                                });
                                for (_nid, node) in nodes {
                                    let msg = &node["message"];
                                    if msg.is_null() {
                                        continue;
                                    }
                                    let role = msg["author"]["role"].as_str().unwrap_or("");
                                    if role.is_empty() || role == "system" || role == "tool" {
                                        continue;
                                    }
                                    let parts = msg["content"]["parts"]
                                        .as_array()
                                        .cloned()
                                        .unwrap_or_default();
                                    let text = parts
                                        .iter()
                                        .filter_map(|p| p.as_str())
                                        .collect::<Vec<&str>>()
                                        .join("\n");
                                    let adjs = chatgpt_adjuntos(&msg);
                                    if text.trim().is_empty() && adjs.is_empty() {
                                        continue;
                                    }
                                    let mut mensaje = json!({
                                        "role": role,
                                        "content": text,
                                        "ts": msg["create_time"].as_f64().unwrap_or(0.0),
                                        "meta": {"model": msg["metadata"]["model_slug"].clone()},
                                    });
                                    if !adjs.is_empty() {
                                        mensaje["attachments"] = Value::Array(adjs);
                                    }
                                    msgs.push(mensaje);
                                }
                            }
                        }
                    }
                    if !msgs.is_empty() {
                        out.push(json!({
                            "service": "chatgpt", "id": id, "title": title,
                            "updated_at": updated, "model": it["default_model_slug"].clone(),
                            "messages": msgs, "source": "chatgpt.com/backend-api",
                        }));
                    }
                }
                offset += n_items as u64;
                if offset >= total as u64 {
                    break;
                }
            }
            (out, None)
        }
        "deepseek" => {
            let (st, body) = http_get(
                "https://chat.deepseek.com/api/v0/chat_session_list",
                &session.cookie,
                &session.bearer,
                user_agent().as_str(),
            );
            if st != 200 {
                return (vec![], Some(format!("HTTP {} en chat_session_list", st)));
            }
            let Ok(v) = serde_json::from_str::<Value>(&body) else {
                return (vec![], Some("respuesta no JSON".into()));
            };
            let items = v.as_array().cloned().unwrap_or_default();
            let mut out = vec![];
            for it in items {
                let id = it["id"].as_str().unwrap_or("").to_string();
                let title = it["title"].as_str().unwrap_or("").to_string();
                if id.is_empty() {
                    continue;
                }
                let (st2, body2) = http_get(
                    &format!(
                        "https://chat.deepseek.com/api/v0/chat_session?chat_session_id={}",
                        id
                    ),
                    &session.cookie,
                    &session.bearer,
                    user_agent().as_str(),
                );
                let mut msgs = vec![];
                if st2 == 200 {
                    if let Ok(cv) = serde_json::from_str::<Value>(&body2) {
                        let resp = cv["response"].as_array().cloned().unwrap_or_default();
                        for m in resp {
                            let text = m["content"].as_str().unwrap_or("").to_string();
                            if text.trim().is_empty() {
                                continue;
                            }
                            msgs.push(json!({
                                "role": m["role"].as_str().unwrap_or("user"),
                                "content": text,
                                "ts": 0,
                                "meta": {},
                            }));
                        }
                    }
                }
                if !msgs.is_empty() {
                    out.push(json!({
                        "service": "deepseek", "id": id, "title": title,
                        "updated_at": it["updated_at"].as_f64().unwrap_or(0.0),
                        "model": it["model_type"].clone(), "messages": msgs,
                        "source": "chat.deepseek.com/api/v0",
                    }));
                }
            }
            (out, None)
        }
        "kimi" => {
            let (st, body) = http_get(
                "https://www.kimi.com/api/chat/list",
                &session.cookie,
                &session.bearer,
                user_agent().as_str(),
            );
            if st != 200 {
                return (vec![], Some(format!("HTTP {} en kimi api/chat/list", st)));
            }
            let Ok(v) = serde_json::from_str::<Value>(&body) else {
                return (vec![], Some("respuesta no JSON".into()));
            };
            let items = v["data"].as_array().cloned().unwrap_or_default();
            let mut out = vec![];
            for it in items {
                let id = it["id"].as_str().unwrap_or("").to_string();
                let title = it["title"]
                    .as_str()
                    .unwrap_or(it["name"].as_str().unwrap_or(""))
                    .to_string();
                if id.is_empty() {
                    continue;
                }
                let (st2, body2) = http_get(
                    &format!("https://www.kimi.com/api/chat/{}", id),
                    &session.cookie,
                    &session.bearer,
                    user_agent().as_str(),
                );
                let mut msgs = vec![];
                if st2 == 200 {
                    if let Ok(cv) = serde_json::from_str::<Value>(&body2) {
                        for m in cv["messages"].as_array().cloned().unwrap_or_default() {
                            let text = m["content"].as_str().unwrap_or("").to_string();
                            if text.trim().is_empty() {
                                continue;
                            }
                            msgs.push(json!({
                                "role": m["role"].as_str().unwrap_or("user"),
                                "content": text,
                                "ts": 0, "meta": {},
                            }));
                        }
                    }
                }
                if !msgs.is_empty() {
                    out.push(json!({
                        "service": "kimi", "id": id, "title": title,
                        "updated_at": it["updated_at"].as_f64().unwrap_or(0.0),
                        "model": "", "messages": msgs, "source": "kimi.com/api",
                    }));
                }
            }
            (out, None)
        }
        "claude" => {
            let (st, body) = http_get(
                "https://claude.ai/api/organizations",
                &session.cookie,
                "",
                user_agent().as_str(),
            );
            if st != 200 {
                return (
                    vec![],
                    Some(format!("HTTP {} en claude.ai/api/organizations", st)),
                );
            }
            let Ok(v) = serde_json::from_str::<Value>(&body) else {
                return (vec![], Some("respuesta no JSON".into()));
            };
            let mut out = vec![];
            for org in v.as_array().cloned().unwrap_or_default() {
                let oid = org["uuid"].as_str().unwrap_or("").to_string();
                if oid.is_empty() {
                    continue;
                }
                let (st2, body2) = http_get(
                    &format!(
                        "https://claude.ai/api/organizations/{}/chat_conversations?limit={}",
                        oid,
                        crate::effective_config::u64_de("conversations.claude_page_limit", 100)
                    ),
                    &session.cookie,
                    "",
                    user_agent().as_str(),
                );
                if st2 != 200 {
                    continue;
                }
                let Ok(cv) = serde_json::from_str::<Value>(&body2) else {
                    continue;
                };
                for c in cv.as_array().cloned().unwrap_or_default() {
                    let id = c["uuid"].as_str().unwrap_or("").to_string();
                    let title = c["name"].as_str().unwrap_or("").to_string();
                    let (st3, body3) = http_get(
                        &format!(
                            "https://claude.ai/api/organizations/{}/chat_conversations/{}?rendering_mode=raw",
                            oid, id
                        ),
                        &session.cookie,
                        "",
                        user_agent().as_str(),
                    )
    ;
                    let mut msgs = vec![];
                    if st3 == 200 {
                        if let Ok(cv2) = serde_json::from_str::<Value>(&body3) {
                            for m in cv2["chat_messages"].as_array().cloned().unwrap_or_default() {
                                let text = m["text"].as_str().unwrap_or("").to_string();
                                let adjs = claude_adjuntos(&m);
                                if text.trim().is_empty() && adjs.is_empty() {
                                    continue;
                                }
                                let mut mensaje = json!({
                                    "role": m["sender"].as_str().unwrap_or("user"),
                                    "content": text,
                                    "ts": m["created_at"].as_str().unwrap_or("").parse::<f64>().unwrap_or(0.0),
                                    "meta": {},
                                });
                                if !adjs.is_empty() {
                                    mensaje["attachments"] = Value::Array(adjs);
                                }
                                msgs.push(mensaje);
                            }
                        }
                    }
                    if !msgs.is_empty() {
                        out.push(json!({
                            "service": "claude", "id": id, "title": title,
                            "updated_at": c["updated_at"].as_str().unwrap_or("").parse::<f64>().unwrap_or(0.0),
                            "model": "", "messages": msgs, "source": "claude.ai/api",
                        }));
                    }
                }
            }
            (out, None)
        }
        "gemini" => {
            let (st, body) = http_get(
                "https://gemini.google.com/app/api/rpc",
                &session.cookie,
                "",
                user_agent().as_str(),
            );
            if st != 200 {
                return (
                    vec![],
                    Some(format!(
                        "HTTP {} en gemini.google.com (la sesión cosechada es de invitado: \
                         hace falta la cookie __Secure-1PSID de la cuenta real)",
                        st
                    )),
                );
            }
            let _ = body;
            (vec![], None)
        }
        other => (
            vec![],
            Some(format!("sin conector de servidor para {}", other)),
        ),
    }
}

/// Ejecuta el pull de todos los servicios con sesión disponible.
pub fn web_pull(services: Option<Vec<String>>) -> Value {
    let vault = load_vault();
    let wanted = services.unwrap_or_else(|| {
        vec![
            "chatgpt".into(),
            "claude".into(),
            "deepseek".into(),
            "kimi".into(),
            "gemini".into(),
        ]
    });
    let mut all = vec![];
    let mut per_service = serde_json::Map::new();
    let mut errors = vec![];
    for svc in wanted {
        let Some(session) = vault.iter().find(|s| s.service == svc) else {
            per_service.insert(svc.clone(), json!({ "skipped": "sin sesión cosechada" }));
            continue;
        };
        let (convs, err) = pull_service(&svc, session);
        let n_msgs: usize = convs
            .iter()
            .filter_map(|c| c["messages"].as_array())
            .map(|a| a.len())
            .sum();
        per_service.insert(
            svc.clone(),
            json!({ "conversations": convs.len(), "messages": n_msgs, "source": session.source }),
        );
        if let Some(e) = err {
            errors.push(json!({ "service": svc, "error": e }));
        }
        all.extend(convs);
    }
    let n = all.len();
    let ingested = crate::sync::ingest_conversations(all);
    json!({
        "ok": true,
        "pulled": n,
        "ingested": ingested,
        "per_service": Value::Object(per_service),
        "errors": errors,
    })
}

// --------------------------------------------------------------------------- //
// Ingesta de exportaciones oficiales
// --------------------------------------------------------------------------- //

/// Detecta el formato de un fichero de exportación y lo normaliza.
pub fn detect_export_format(name: &str, head: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    if n.contains("conversations.json") {
        // ChatGPT: {"title":...,"mapping":{...}}   Anthropic: {"name":...,"chat_messages":[...]}
        if head.contains("chat_messages") {
            return Some("anthropic");
        }
        if head.contains("\"mapping\"") {
            return Some("openai");
        }
    }
    if head.contains("chat_messages") {
        return Some("anthropic");
    }
    if head.contains("\"mapping\"") {
        return Some("openai");
    }
    if head.contains("clientId") && head.contains("title") {
        return Some("takeout");
    }
    None
}

/// Parsea una exportación oficial → conversaciones normalizadas.
pub fn parse_export(text: &str, format: &str) -> Vec<Value> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return vec![];
    };
    match format {
        "openai" => {
            let arr = v.as_array().cloned().unwrap_or_default();
            let mut out = vec![];
            for c in arr {
                let id = c["id"].as_str().unwrap_or("").to_string();
                let title = c["title"].as_str().unwrap_or("").to_string();
                let mut msgs = vec![];
                if let Some(mapping) = c["mapping"].as_object() {
                    let mut nodes: Vec<(&String, &Value)> = mapping.iter().collect();
                    nodes.sort_by(|a, b| {
                        let ta = a.1["message"]["create_time"].as_f64().unwrap_or(0.0);
                        let tb = b.1["message"]["create_time"].as_f64().unwrap_or(0.0);
                        ta.partial_cmp(&tb).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    for (_nid, node) in nodes {
                        let msg = &node["message"];
                        if msg.is_null() {
                            continue;
                        }
                        let role = msg["author"]["role"].as_str().unwrap_or("");
                        if role != "user" && role != "assistant" && role != "system" {
                            continue;
                        }
                        let parts = msg["content"]["parts"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default();
                        let body = parts
                            .iter()
                            .filter_map(|p| p.as_str())
                            .collect::<Vec<&str>>()
                            .join("\n");
                        if body.trim().is_empty() {
                            continue;
                        }
                        msgs.push(json!({
                            "role": role, "content": body,
                            "ts": msg["create_time"].as_f64().unwrap_or(0.0),
                            "meta": {"model": msg["metadata"]["model_slug"].clone()},
                        }));
                    }
                }
                if !msgs.is_empty() {
                    out.push(json!({
                        "service": "chatgpt", "id": id,
                        "title": title,
                        "updated_at": c["update_time"].as_f64().unwrap_or(0.0),
                        "model": c["default_model_slug"].clone(),
                        "messages": msgs, "source": "openai-export",
                    }));
                }
            }
            out
        }
        "anthropic" => {
            let arr = v.as_array().cloned().unwrap_or_default();
            let mut out = vec![];
            for c in arr {
                let id = c["uuid"].as_str().unwrap_or("").to_string();
                let title = c["name"].as_str().unwrap_or("").to_string();
                let mut msgs = vec![];
                for m in c["chat_messages"].as_array().cloned().unwrap_or_default() {
                    let body = m["text"].as_str().unwrap_or("").to_string();
                    if body.trim().is_empty() {
                        continue;
                    }
                    msgs.push(json!({
                        "role": m["sender"].as_str().unwrap_or("user"),
                        "content": body,
                        "ts": m["created_at"].as_str().unwrap_or("").parse::<f64>().unwrap_or(0.0),
                        "meta": {},
                    }));
                }
                if !msgs.is_empty() {
                    out.push(json!({
                        "service": "claude", "id": id, "title": title,
                        "updated_at": c["updated_at"].as_str().unwrap_or("").parse::<f64>().unwrap_or(0.0),
                        "model": c["model"].clone(), "messages": msgs,
                        "source": "anthropic-export",
                    }));
                }
            }
            out
        }
        "takeout" => {
            let arr = v.as_array().cloned().unwrap_or_default();
            let mut out = vec![];
            for c in arr {
                let id = c["clientId"].as_str().unwrap_or("").to_string();
                let title = c["title"].as_str().unwrap_or("").to_string();
                let mut msgs = vec![];
                for m in c["messages"].as_array().cloned().unwrap_or_default() {
                    let body = m["message"].as_str().unwrap_or("").to_string();
                    if body.trim().is_empty() {
                        continue;
                    }
                    msgs.push(json!({
                        "role": m["author"].as_str().unwrap_or("user"),
                        "content": body,
                        "ts": m["create_time"].as_f64().unwrap_or(0.0),
                        "meta": {},
                    }));
                }
                if !msgs.is_empty() {
                    out.push(json!({
                        "service": "gemini", "id": id, "title": title,
                        "updated_at": c["create_time"].as_f64().unwrap_or(0.0),
                        "model": "", "messages": msgs, "source": "google-takeout",
                    }));
                }
            }
            out
        }
        _ => vec![],
    }
}

/// The export of Signal/Molly (`main.jsonl`: one JSON per line).
///
/// MEASURED (2026-12-05, the phone of the owner): the app exports ONE chat as
/// a directory `signal-export-<date>/` with `main.jsonl`, `metadata.json`
/// and `files/` (the attachments).  The lines are the header (`version`,
/// `backupTimeMs`), the `account`, one `recipient` per contact (with its
/// `contact.e164` and the name of its profile), one `chat` per conversation
/// and one `chatItem` per message (`standardMessage.text.body`, `dateSent`
/// in milliseconds, `outgoing` when the owner wrote it).
///
/// The text is NEVER invented: an item without a body is skipped and a chat
/// without messages does not appear.  The phone of the peer travels as
/// `peer_phone`, so the name of the agenda is resolved when it is read.
pub fn parse_signal_export(text: &str) -> Vec<Value> {
    use std::collections::BTreeMap;
    let mut contactos: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut chats: Vec<(String, String)> = Vec::new();
    let mut items: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for linea in text.lines() {
        let linea = linea.trim();
        if linea.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(linea) else {
            continue;
        };
        if let Some(r) = v.get("recipient") {
            let id = r
                .get("id")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() {
                continue;
            }
            let contacto = r.get("contact");
            let e164 = contacto
                .and_then(|c| c.get("e164"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let nombre = contacto
                .map(|c| {
                    let g = c
                        .get("profileGivenName")
                        .and_then(|x| x.as_str())
                        .unwrap_or("");
                    let f = c
                        .get("profileFamilyName")
                        .and_then(|x| x.as_str())
                        .unwrap_or("");
                    format!("{g} {f}").trim().to_string()
                })
                .unwrap_or_default();
            contactos.insert(id, (nombre, e164));
        } else if let Some(c) = v.get("chat") {
            let id = c
                .get("id")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let rid = c
                .get("recipientId")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if !id.is_empty() {
                chats.push((id, rid));
            }
        } else if let Some(it) = v.get("chatItem") {
            let chat = it
                .get("chatId")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let cuerpo = it
                .get("standardMessage")
                .and_then(|m| m.get("text"))
                .and_then(|t| t.get("body"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if chat.is_empty() || cuerpo.is_empty() {
                continue;
            }
            let ts = it
                .get("dateSent")
                .and_then(|x| x.as_str())
                .and_then(|s| s.parse::<i64>().ok())
                .map(|ms| ms / 1000)
                .unwrap_or(0);
            let autor = if it.get("outgoing").is_some() {
                "user"
            } else {
                "peer"
            };
            items.entry(chat).or_default().push(json!({
                "role": autor,
                "content": cuerpo,
                "ts": ts,
            }));
        }
    }
    let mut out = Vec::new();
    for (chat, rid) in chats {
        let Some(mensajes) = items.get(&chat) else {
            continue;
        };
        if mensajes.is_empty() {
            continue;
        }
        let (nombre, e164) = contactos.get(&rid).cloned().unwrap_or_default();
        let titulo = if !nombre.is_empty() {
            nombre
        } else if !e164.is_empty() {
            e164.clone()
        } else {
            format!("chat {chat}")
        };
        let actualizado = mensajes
            .iter()
            .filter_map(|m| m.get("ts").and_then(|x| x.as_i64()))
            .max()
            .unwrap_or(0);
        out.push(json!({
            "service": "signal",
            "id": format!("export-{chat}"),
            "title": titulo,
            "updated_at": actualizado,
            "messages": mensajes,
            "peer_phone": e164,
            "origin": "export",
            "hub_source": "exports",
            "note": "Signal/Molly export (main.jsonl)",
        }));
    }
    out
}

/// Ingesta un fichero de exportación desde el dispositivo.
pub fn ingest_export(path: &str) -> Value {
    if !path.starts_with('/') || path.contains("..") {
        return json!({ "ok": false, "error": "bad_path", "hint": "absolute path without '..'" });
    }
    if !Path::new(path).exists() {
        return json!({ "ok": false, "error": "not_found", "hint": path });
    }
    let cmd = format!(
        "head -c 2000000 {} | base64 -w 0",
        crate::android::sh_quote(path)
    );
    let r = crate::android::root_exec(
        &cmd,
        crate::effective_config::u64_de("conversations.web_export_timeout_ms", 120_000),
        crate::effective_config::u64_de(
            "conversations.web_export_max_output_bytes",
            4 * 1024 * 1024,
        ) as usize,
    );
    if r.stdout.trim().is_empty() {
        return json!({ "ok": false, "error": "empty", "hint": r.stderr });
    }
    let decoded = match decode_base64(&r.stdout) {
        Some(d) => d,
        None => {
            return json!({ "ok": false, "error": "decode", "hint": "invalid base64" });
        }
    };
    let head: String = decoded
        .chars()
        .take(crate::effective_config::u64_de("conversations.export_head_chars", 4000) as usize)
        .collect();
    let name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("export.json");
    let Some(format) = detect_export_format(name, &head) else {
        return json!({
            "ok": false, "error": "unknown_format",
            "hint": "it does not look like a ChatGPT, Anthropic or Takeout export",
            "head": head
                .chars()
                .take(crate::effective_config::u64_de("conversations.export_head_report_chars", 200) as usize)
                .collect::<String>(),
        });
    };
    let convs = parse_export(&decoded, format);
    let n = convs.len();
    let msgs: usize = convs
        .iter()
        .filter_map(|c| c["messages"].as_array())
        .map(|a| a.len())
        .sum();
    let ingested = crate::sync::ingest_conversations(convs);
    json!({
        "ok": true, "path": path, "format": format,
        "conversations": n, "messages": msgs, "ingested": ingested,
    })
}

/// Decodifica base64 estándar.
pub fn decode_base64(s: &str) -> Option<String> {
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64_decode_bytes(&compact)?;
    String::from_utf8(bytes).ok()
}

/// Decodes base64 into the BYTES it carries.
///
/// It is the one that serves a file: a file is not text and a String would
/// corrupt it.
pub fn base64_decode_bytes(s: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut rev = [255u8; 256];
    for (i, c) in TABLE.iter().enumerate() {
        rev[*c as usize] = i as u8;
    }
    let mut out = vec![];
    let mut buf = 0u32;
    let mut bits = 0u32;
    for ch in s.bytes() {
        if ch == b'=' {
            break;
        }
        let v = rev[ch as usize];
        if v == 255 {
            continue;
        }
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

// --------------------------------------------------------------------------- //
// Responder por el servicio
// --------------------------------------------------------------------------- //
//
// MEASURED (2026-12-04): the first answer that goes out through the own
// systems of a service is Claude: its surface is the best documented of the
// inventory and the cookies that it needs are ALREADY harvested by this
// module.
//
// SAFETY (not negotiable): nothing is sent unless `confirm` is true.  With
// no confirmation the answer is the request that WOULD be sent (a dry run)
// and not a single byte leaves the daemon.  The text is sent VERBATIM: it is
// never translated and never modified.

/// The model used when the caller does not say which one.
///
/// NOT VERIFIED (2026-12-04): there is no endpoint of models in claude.ai;
/// the id comes from the captured traffic and the server may reject it.
const CLAUDE_MODELO: &str = "claude-sonnet-5";

/// The effort used when the caller does not say.
const CLAUDE_EFFORT: &str = "medium";

/// The `thinking_mode` used when the caller does not say.
const CLAUDE_THINKING: &str = "off";

/// The deadline of an answer of a service.
const RESPUESTA_TIMEOUT_MS: u64 = 120_000;

/// The cap of the bytes that may be read from the stream of a service.
const RESPUESTA_MAX_BYTES: usize = 4 * 1024 * 1024;

/// The services that can answer through their own systems, and why the
/// others cannot (yet).
pub fn servicios_que_responden() -> Vec<Value> {
    vec![
        json!({
            "service": "claude",
            "can_reply": true,
            "note": "its own /completion endpoint, with the session already harvested",
        }),
        json!({
            "service": "chatgpt",
            "can_reply": false,
            "note": "the web route needs the proof of work of Sentinel; the Codex OAuth route is not implemented",
        }),
        json!({
            "service": "deepseek",
            "can_reply": false,
            "note": "the POST needs the proof of work solved first",
        }),
        json!({
            "service": "kimi",
            "can_reply": false,
            "note": "the Connect-RPC framing is known but the body of the turn is not",
        }),
        json!({
            "service": "grok",
            "can_reply": false,
            "note": "the endpoint of the send is not verified",
        }),
    ]
}

/// True when a service can answer through its own systems.
pub fn puede_responder(servicio: &str) -> bool {
    matches!(servicio, "claude")
}

/// Answers inside a conversation of a service, through the service itself.
///
/// The text is sent VERBATIM: it is never translated and never modified.
pub fn service_reply(args: &Value) -> Value {
    let servicio = args
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("claude")
        .trim()
        .to_string();
    if !puede_responder(&servicio) {
        return json!({
            "ok": false,
            "error": "service_not_repliable",
            "service": servicio,
            "hint": "today only claude answers through its own systems",
            "reply_services": servicios_que_responden(),
        });
    }
    claude_reply(args)
}

/// Answers inside a Claude conversation, through Claude itself.
///
/// Nothing is sent unless `confirm` is true: without it the answer is the
/// request that WOULD be sent, with the secrets redacted.
pub fn claude_reply(args: &Value) -> Value {
    let id = args
        .get("id")
        .or_else(|| args.get("conversation_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let texto = args
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let confirm = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if id.is_empty() {
        return json!({
            "ok": false,
            "error": "missing_id",
            "hint": "the id of the conversation is needed",
        });
    }
    if texto.trim().is_empty() {
        return json!({
            "ok": false,
            "error": "empty_text",
            "hint": "there is no text to send",
        });
    }
    let thinking = args
        .get("thinking_mode")
        .and_then(|v| v.as_str())
        .unwrap_or(CLAUDE_THINKING)
        .trim()
        .to_string();
    if thinking != "off" && thinking != "auto" {
        // MEASURED: the service answers 400 when the mode is "on".
        return json!({
            "ok": false,
            "error": "bad_thinking_mode",
            "thinking_mode": thinking,
            "hint": "the service rejects thinking_mode=on: use off or auto",
        });
    }
    let effort = args
        .get("effort")
        .and_then(|v| v.as_str())
        .unwrap_or(CLAUDE_EFFORT)
        .trim()
        .to_string();
    if !["low", "medium", "high"].contains(&effort.as_str()) {
        return json!({
            "ok": false,
            "error": "bad_effort",
            "effort": effort,
            "hint": "low, medium or high",
        });
    }
    let modelo = args
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or(CLAUDE_MODELO)
        .trim()
        .to_string();
    if modelo.is_empty() {
        return json!({
            "ok": false,
            "error": "bad_model",
            "hint": "the model cannot be empty",
        });
    }

    // The session: the cookies that this module already harvested.
    let vault = load_vault();
    let Some(session) = vault.iter().find(|s| s.service == "claude") else {
        return json!({
            "ok": false,
            "error": "no_session",
            "hint": "there is no harvested session of claude: run harvest_sessions first",
        });
    };
    if session.cookie.trim().is_empty() {
        return json!({
            "ok": false,
            "error": "no_session",
            "hint": "the harvested session of claude has no cookie: it may have expired",
        });
    }

    // The organization: the first one that the service returns.
    let org = match args
        .get("org")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(o) => o,
        None => match claude_organizacion(&session.cookie) {
            Ok(o) => o,
            Err(e) => {
                return json!({
                    "ok": false,
                    "error": "no_organization",
                    "reason": e,
                    "hint": "the session of claude may have expired",
                })
            }
        },
    };

    let req = claude_request(
        &org,
        &id,
        &texto,
        &modelo,
        &effort,
        &thinking,
        &session.cookie,
    );

    if !confirm {
        // The dry run: the exact request, with the secrets redacted.
        let cabeceras: serde_json::Map<String, Value> = describe_headers(&req.headers)
            .into_iter()
            .map(|(n, v)| (n, Value::String(v)))
            .collect();
        let cuerpo = serde_json::from_str::<Value>(&String::from_utf8_lossy(&req.body)).unwrap_or(
            Value::String(String::from_utf8_lossy(&req.body).into_owned()),
        );
        return json!({
            "ok": true,
            "sent": false,
            "dry_run": true,
            "service": "claude",
            "conversation_id": id,
            "request": {
                "method": req.method,
                "url": req.url,
                "headers": Value::Object(cabeceras),
                "body": cuerpo,
            },
            "note": "nothing was sent: confirm=true sends it for real",
        });
    }

    // The real thing.
    match http_post_sse(&req, RESPUESTA_TIMEOUT_MS, RESPUESTA_MAX_BYTES) {
        Ok((status, eventos)) => {
            if status != 200 {
                return json!({
                    "ok": false,
                    "error": "http_error",
                    "status": status,
                    "conversation_id": id,
                    "hint": "the service did not accept the request: the session may have expired",
                });
            }
            let respuesta = claude_lee(&eventos);
            if !respuesta.error.is_empty() {
                return json!({
                    "ok": false,
                    "error": "service_error",
                    "reason": respuesta.error,
                    "conversation_id": id,
                    "events": respuesta.events,
                });
            }
            // The exchange joins the store: the thread shows what was said.
            let guardado = guarda_intercambio(&id, &texto, &respuesta.text);
            json!({
                "ok": true,
                "sent": true,
                "service": "claude",
                "conversation_id": id,
                "text": respuesta.text,
                "thinking_summary": respuesta.thinking,
                "model": respuesta.model,
                "assistant_message_uuid": respuesta.assistant_uuid,
                "stop_reason": respuesta.stop_reason,
                "quota": respuesta.quota,
                "events": respuesta.events,
                "stored": guardado,
            })
        }
        Err(e) => json!({
            "ok": false,
            "error": "send_failed",
            "reason": e,
            "conversation_id": id,
        }),
    }
}

/// The organization of the account: the first one that the service returns.
fn claude_organizacion(cookie: &str) -> Result<String, String> {
    let (st, body) = http_get("https://claude.ai/api/organizations", cookie, "", UA);
    if st != 200 {
        return Err(format!("HTTP {} asking for the organizations", st));
    }
    let Ok(v) = serde_json::from_str::<Value>(&body) else {
        return Err("the answer is not JSON".into());
    };
    let org = v
        .as_array()
        .and_then(|a| a.first())
        .and_then(|o| o["uuid"].as_str())
        .unwrap_or("")
        .to_string();
    if org.is_empty() {
        return Err("the account has no organizations".into());
    }
    Ok(org)
}

/// The request that answers inside a Claude conversation.
///
/// The headers are the ones that the captured traffic of the web client
/// sends; the body is the minimum that the service accepts.
fn claude_request(
    org: &str,
    conv: &str,
    texto: &str,
    modelo: &str,
    effort: &str,
    thinking: &str,
    cookie: &str,
) -> Request {
    let url = format!(
        "https://claude.ai/api/organizations/{}/chat_conversations/{}/completion",
        org, conv
    );
    let body = json!({
        "prompt": texto,
        "model": modelo,
        "effort": effort,
        "thinking_mode": thinking,
        "turn_message_uuids": {
            "human_message_uuid": uuid_v4(),
            "assistant_message_uuid": uuid_v4(),
        },
        "rendering_mode": "messages",
        "timezone": "UTC",
        "locale": "en-US",
        "attachments": [],
        "files": [],
        "sync_sources": [],
        "tools": [],
    });
    Request::post(&url)
        .header("Accept", "text/event-stream")
        .header("Content-Type", "application/json")
        .header("anthropic-client-platform", "web_claude_ai")
        .header("anthropic-device-id", &device_id())
        .header("Cookie", cookie)
        .header("Origin", "https://claude.ai")
        .header("Referer", &format!("https://claude.ai/chat/{}", conv))
        .header("User-Agent", UA)
        .header("Sec-Fetch-Dest", "empty")
        .header("Sec-Fetch-Mode", "cors")
        .header("Sec-Fetch-Site", "same-origin")
        .json(&body.to_string())
}

/// The attachments of a message of ChatGPT.
///
/// MEASURED: the parts of the content of a message are NOT only text: an
/// image is an object with its content_type and its asset_pointer, and the
/// metadata of the content carries the name, the size and the type of every
/// file.  Before, the normalization kept the strings and DROPPED the rest:
/// the thread could not show the images.
fn chatgpt_adjuntos(msg: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let parts = msg["content"]["parts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let meta = &msg["content"]["metadata"];
    let files = meta["attachments"].as_object();
    for p in &parts {
        if p.is_string() {
            continue;
        }
        let ct = p["content_type"].as_str().unwrap_or("");
        if ct.is_empty() || ct == "text" {
            continue;
        }
        let pointer = p["asset_pointer"].as_str().unwrap_or("");
        let mut nombre = pointer.to_string();
        let mut mime = String::new();
        let mut size = Value::Null;
        if let Some(f) = files {
            if let Some(info) = f.get(pointer) {
                if let Some(n) = info["file_name"].as_str() {
                    nombre = n.to_string();
                }
                if let Some(m) = info["mime_type"].as_str() {
                    mime = m.to_string();
                }
                if let Some(s) = info["file_size"].as_i64() {
                    size = json!(s);
                }
            }
        }
        if mime.is_empty() {
            mime = "application/octet-stream".to_string();
        }
        let kind = if ct.starts_with("image") {
            "image"
        } else if ct.contains("audio") {
            "audio"
        } else {
            "file"
        };
        out.push(json!({
            "kind": kind,
            "name": if nombre.is_empty() { "file".to_string() } else { nombre },
            "mime": mime,
            "size": size,
            "id": pointer,
        }));
    }
    out
}

/// The attachments of a message of Claude.
///
/// NOT VERIFIED (2026-12-04): the shape of the attachments of a message is
/// not documented (the research only documents the ones of the REQUEST).
/// Whatever comes is read defensively: the name, the type, the size and the
/// text that was extracted from the file (that text is the transcription of
/// an audio and the content of a document).
fn claude_adjuntos(m: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let Some(lista) = m["attachments"].as_array() else {
        return out;
    };
    for a in lista {
        let nombre = a["file_name"]
            .as_str()
            .or_else(|| a["name"].as_str())
            .unwrap_or("")
            .to_string();
        let mime = a["file_type"]
            .as_str()
            .or_else(|| a["mime_type"].as_str())
            .unwrap_or("")
            .to_string();
        let texto = a["extracted_content"]
            .as_str()
            .or_else(|| a["transcription"].as_str())
            .unwrap_or("")
            .to_string();
        let size = a["file_size"]
            .as_i64()
            .map(|s| json!(s))
            .unwrap_or(Value::Null);
        let kind = if mime.starts_with("image/") {
            "image"
        } else if mime.starts_with("audio/") {
            "audio"
        } else {
            "file"
        };
        out.push(json!({
            "kind": kind,
            "name": if nombre.is_empty() { "file".to_string() } else { nombre },
            "mime": if mime.is_empty() { "application/octet-stream".to_string() } else { mime },
            "size": size,
            "transcription": texto,
        }));
    }
    out
}

/// What the stream of the service said.
struct Respuesta {
    text: String,
    thinking: String,
    model: String,
    assistant_uuid: String,
    stop_reason: String,
    quota: Value,
    events: usize,
    error: String,
}

/// Reads the events of the answer of Claude.
///
/// IMPORTANT: the index of the block of text DEPENDS on the thinking mode
/// (0 with off, 1 with auto), so it is NOT fixed here: the type of the delta
/// is what tells a text from a summary of the reasoning.  The block of
/// thinking never carries the real reasoning: it carries a summary.
fn claude_lee(eventos: &[SseEvent]) -> Respuesta {
    let mut r = Respuesta {
        text: String::new(),
        thinking: String::new(),
        model: String::new(),
        assistant_uuid: String::new(),
        stop_reason: String::new(),
        quota: Value::Null,
        events: eventos.len(),
        error: String::new(),
    };
    for ev in eventos {
        let Ok(v) = serde_json::from_str::<Value>(&ev.data) else {
            continue;
        };
        let tipo = v["type"]
            .as_str()
            .or(ev.event.as_deref())
            .unwrap_or("")
            .to_string();
        match tipo.as_str() {
            "message_start" => {
                let msg = &v["message"];
                if let Some(m) = msg["model"].as_str() {
                    r.model = m.to_string();
                }
                if let Some(u) = msg["uuid"].as_str() {
                    r.assistant_uuid = u.to_string();
                }
            }
            "content_block_delta" => {
                let dt = v["delta"]["type"].as_str().unwrap_or("");
                match dt {
                    "text_delta" => {
                        if let Some(t) = v["delta"]["text"].as_str() {
                            r.text.push_str(t);
                        }
                    }
                    "thinking_summary_delta" => {
                        let s = v["delta"]["summary"]["summary"]
                            .as_str()
                            .or_else(|| v["delta"]["summary"].as_str());
                        if let Some(t) = s {
                            r.thinking.push_str(t);
                        }
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                let sr = v["delta"]["stop_reason"]
                    .as_str()
                    .or_else(|| v["stop_reason"].as_str());
                if let Some(s) = sr {
                    r.stop_reason = s.to_string();
                }
            }
            "message_limit" => {
                if !v["windows"].is_null() {
                    r.quota = v["windows"].clone();
                }
            }
            "error" => {
                let e = &v["error"];
                let msg = e["message"]
                    .as_str()
                    .or_else(|| e.as_str())
                    .unwrap_or("the service reported an error");
                r.error = msg.to_string();
            }
            _ => {}
        }
    }
    r
}

/// Adds the exchange to the store, so the thread shows what was said.
fn guarda_intercambio(id: &str, pregunta: &str, respuesta: &str) -> bool {
    let ahora = now_secs() as f64;
    let guardada = crate::sync::get_conversation("claude", id, None);
    let mut conv = match guardada.get("conversation").cloned() {
        Some(c) => c,
        None => json!({
            "service": "claude",
            "id": id,
            "title": "",
            "updated_at": ahora,
            "model": "",
            "messages": [],
            "source": "claude.ai/api",
        }),
    };
    let mut msgs = conv["messages"].as_array().cloned().unwrap_or_default();
    msgs.push(json!({ "role": "user", "content": pregunta, "ts": ahora, "meta": {} }));
    msgs.push(json!({
        "role": "assistant",
        "content": respuesta,
        "ts": ahora,
        "meta": {},
    }));
    conv["messages"] = Value::Array(msgs);
    conv["updated_at"] = json!(ahora);
    crate::sync::ingest_conversations(vec![conv]);
    true
}

/// A UUID v4 (the web client generates the ids of the turn).
fn uuid_v4() -> String {
    let mut bytes = [0u8; 16];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut bytes);
    } else {
        // Without entropy the id is not unique: it is only the identifier of
        // a turn, so it is better than nothing.
        let now = now_secs().to_le_bytes();
        bytes[..8].copy_from_slice(&now);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut out = String::with_capacity(36);
    for (i, b) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push_str(&format!("{:02x}", b));
    }
    out
}

/// The id of the device that the web client sends.
///
/// It is not a secret (it is the fingerprint of the client) but it is
/// stable: the web client persists it and so does the daemon.
fn device_id() -> String {
    let path = sync_dir().join("device_id");
    if let Ok(txt) = fs::read_to_string(&path) {
        let t = txt.trim().to_string();
        if t.len() >= 32 {
            return t;
        }
    }
    let id = uuid_v4();
    let _ = fs::create_dir_all(sync_dir());
    let _ = fs::write(&path, &id);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_propio_descodifica() {
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), "hello");
        assert_eq!(decode_base64("").unwrap(), "");
    }

    #[test]
    fn detecta_el_formato_de_exportacion() {
        let openai = r#"{"title":"x","mapping":{"1":{"message":{"author":{"role":"user"}}}}}"#;
        let anthropic = r#"[{"name":"x","chat_messages":[]}]"#;
        assert_eq!(
            detect_export_format("conversations.json", openai),
            Some("openai")
        );
        assert_eq!(
            detect_export_format("conversations.json", anthropic),
            Some("anthropic")
        );
        assert_eq!(detect_export_format("otro.json", "{}"), None);
    }

    #[test]
    fn parsea_una_exportacion_de_openai() {
        let sample = r#"[
          {"id":"abc","title":"Prueba","update_time":1700000000.0,"default_model_slug":"gpt-5",
           "mapping":{
             "1":{"message":{"create_time":1699999999.0,"author":{"role":"user"},"content":{"parts":["hola"]},
                             "metadata":{"model_slug":"gpt-5"}}},
             "2":{"message":{"create_time":1700000000.0,"author":{"role":"assistant"},"content":{"parts":["respuesta"]},
                             "metadata":{"model_slug":"gpt-5"}}}}}
        ]"#;
        let convs = parse_export(sample, "openai");
        assert_eq!(convs.len(), 1);
        assert_eq!(convs[0]["service"], json!("chatgpt"));
        assert_eq!(convs[0]["messages"].as_array().unwrap().len(), 2);
        assert_eq!(convs[0]["messages"][0]["content"], json!("hola"));
    }

    #[test]
    fn parsea_una_exportacion_de_anthropic() {
        let sample = r#"[{"uuid":"u1","name":"Conversación","updated_at":"1700000000.0",
          "chat_messages":[{"sender":"human","text":"hola","created_at":"1700000000.0"},
                           {"sender":"assistant","text":"respuesta","created_at":"1700000001.0"}]}]"#;
        let convs = parse_export(sample, "anthropic");
        assert_eq!(convs.len(), 1);
        assert_eq!(convs[0]["messages"].as_array().unwrap().len(), 2);
        assert_eq!(convs[0]["messages"][0]["role"], json!("human"));
    }

    #[test]
    fn las_cookies_de_tracking_se_descartan_y_el_resto_se_conserva() {
        // Se conserva todo lo que pueda autenticar…
        assert!(is_interesting_cookie("__Secure-next-auth.session-token"));
        assert!(is_interesting_cookie("cf_clearance"));
        assert!(is_interesting_cookie("__cf_bm"));
        assert!(is_interesting_cookie("oai-did"));
        // …y se descarta el ruido de analítica/ads.
        assert!(!is_interesting_cookie("_ga"));
        assert!(!is_interesting_cookie("_gcl_au"));
        assert!(!is_interesting_cookie("GCL_AW_P"));
        assert!(!is_interesting_cookie(
            "Hm_lvt_1fff341d7a963a4043e858ef0e19a17c"
        ));
        assert!(!is_interesting_cookie(""));
    }
}
