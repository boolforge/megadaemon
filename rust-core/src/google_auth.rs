//! OAuth2 de Google en **Rust puro** (sin Python, sin shell, sin `curl`).
//!
//! Credencial tipo `authorized_user` (`application_default_credentials.json`):
//!
//! ```text
//! POST https://oauth2.googleapis.com/token
//! Content-Type: application/x-www-form-urlencoded
//! grant_type=refresh_token&client_id=..&client_secret=..&refresh_token=..
//! -> { "access_token": "...", "expires_in": 3599, "token_type": "Bearer" }
//! ```
//!
//! Rules of this module:
//! * the secret is **never** printed, returned, or left from file 0600;
//! * the token is cached in memory with its expiration and refreshes itself
//! (60 s before expiring) or on demand (after a 401 from Drive);
//! * if the file is not there, the error says **where** it is expected, never the value.
//!
//! Credentials file tab (0600):
//! `/data/local/tmp/megadaemon/state/gdrive_credentials.json` on mobile,
//!   o la ruta que diga `MEGADAEMON_GDRIVE_CREDENTIALS`.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Google token exchange endpoint.
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Environment variable with the path of the credentials file.
pub const ENV_CREDENTIALS: &str = "MEGADAEMON_GDRIVE_CREDENTIALS";
/// Default route on the mobile (within the `state_dir`).
pub const DEFAULT_CREDENTIALS: &str = "/data/local/tmp/megadaemon/state/gdrive_credentials.json";

/// LEGACY path of credentials.
///
/// MEASURED (2026-11-23): `/data/local/tmp` es VOLÁTIL en Android (se borra al
/// restart the phone) ⇒ the Drive credentials disappeared and the
/// daemon was left without access to Drive until they were reinstalled.  Now
/// the default value is the **canonical state dir** (on mobile,
/// `/data/adb/megadaemon/state`, persistent) and this path is only used as
/// READING alternative.
pub const LEGACY_CREDENTIALS: &str = DEFAULT_CREDENTIALS;
/// Margin: Refreshes before it expires.
const RENEW_MARGIN_SECS: u64 = 60;

/// The margin: the token is renewed BEFORE it expires (the knob decides).
fn renew_margin_secs() -> u64 {
    crate::effective_config::u64_de("datos.token_renew_margin_s", RENEW_MARGIN_SECS)
}

/// The configuration of rclone where a token can be found (the knob decides).
fn rclone_conf_path() -> String {
    crate::effective_config::string_de("datos.rclone_conf_path", "/data/local/tmp/rc/rclone.conf")
}

/// How long the token of rclone is valid (the knob decides).
fn rclone_ttl_secs() -> u64 {
    crate::effective_config::u64_de("datos.token_rclone_ttl_s", 1800)
}

/// Access token with its expiration.
#[derive(Debug, Clone)]
pub struct GoogleToken {
    /// El `access_token` (Bearer).
    pub access_token: String,
    /// When it is no longer valid (with the margin applied).
    pub expires_at: Instant,
}

impl GoogleToken {
    /// Expired (or about to expire)?
    pub fn is_expired(&self) -> bool {
        self.expires_at <= Instant::now()
    }
}

static CACHE: Mutex<Option<GoogleToken>> = Mutex::new(None);

/// The last failure to renew, with the **credential fingerprint** that was
/// intentó.
///
/// MEASURED (2026-11-30): sin esto, cada llamada a [`token()`] que encontraba el
/// token caducado reintentaba el `POST /token` contra Google ⇒ la API
/// respondía `invalid_grant` una y otra vez (y el daemon, que publica
/// telemetry every so often, it burned CPU on that).  And, worse: if the boss left a
/// **new** credential on the mobile, the daemon did not know (the cache
/// still with the old token) ⇒ without self-repair.
///
/// With this record:
///
/// * if the credential **has not changed**, the saved error is returned without
/// call API (backoff: 1 min → 2 → 5 → 15 → 60 min, cap 60 min);
/// * if the credential **has changed** (different fingerprint), retry NOW
/// ⇒ the daemon **adopts only** the new credential, without restarting.
///
/// The fingerprint is the sha16 of the file (not the secret): [`credentials_fingerprint`].
#[derive(Debug, Clone)]
struct FalloDeRenovacion {
    /// sha16 of the credential that was attempted.
    huella: String,
    /// Last error (the API literal, without secrets).
    error: String,
    /// Epoch of the last attempt.
    intento: u64,
    /// Epoch of next attempt allowed.
    proximo: u64,
    /// Number of consecutive attempts (for backoff).
    intentos: u32,
}

/// The crash log (global: the token is global to the process).
static FALLO: Mutex<Option<FalloDeRenovacion>> = Mutex::new(None);

/// Backoff of retries (seconds), per consecutive attempt.
const BACKOFF: [u64; 5] = [60, 120, 300, 900, 3600];

/// Seconds to wait before trying again (with a limit of 1 hour).
///
/// MEASURED (2026-12-04): the backoff was an array of constants: the owner
/// of the instance could not tune how long the daemon waits between two
/// attempts of the renewal.
fn espera_reintento(intentos: u32) -> u64 {
    let i = (intentos.saturating_sub(1) as usize).min(BACKOFF.len() - 1);
    match i {
        0 => crate::effective_config::u64_de("datos.token_backoff_1_s", BACKOFF[0]),
        1 => crate::effective_config::u64_de("datos.token_backoff_2_s", BACKOFF[1]),
        2 => crate::effective_config::u64_de("datos.token_backoff_3_s", BACKOFF[2]),
        3 => crate::effective_config::u64_de("datos.token_backoff_4_s", BACKOFF[3]),
        _ => crate::effective_config::u64_de("datos.token_backoff_5_s", BACKOFF[4]),
    }
}

/// Should I call the API?
///
/// **Pure** function (no network, no clock): the bank tests it directly.
/// * without prior failure ⇒ yes;
/// * failed with the SAME credential and still within the backoff ⇒ **no** (not
///   martillea la API);
/// * failed with ANOTHER credential (boss left a new one) ⇒ **yes** (adoption
///   automática).
fn debe_reintentar(huella: &str, fallo: Option<&FalloDeRenovacion>, ahora: u64) -> bool {
    match fallo {
        None => true,
        Some(f) => !(f.huella == huella && ahora < f.proximo),
    }
}

/// Epoch in seconds (0 if the clock is before 1970).
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Credentials file path: env > `state_dir` > default path.
pub fn credentials_path(state_dir: Option<&str>) -> PathBuf {
    if let Ok(p) = std::env::var(ENV_CREDENTIALS) {
        let p = p.trim();
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    match state_dir {
        Some(d) if !d.trim().is_empty() => PathBuf::from(d).join("gdrive_credentials.json"),
        // Without explicit state_dir: the CANONICAL state dir (which respects
        // MEGADAEMON_STATE_DIR).  Antes era `/data/local/tmp/…`, volátil.
        _ => PathBuf::from(crate::state_dir::state_dir()).join("gdrive_credentials.json"),
    }
}

/// Candidates to **read** the credentials: the canonical and the legacy.
///
/// They are read in order: if the canonical is not there, the legacy is used (so as not to
/// break a mobile that still has the credentials on the old site).
pub fn credentials_candidates(state_dir: Option<&str>) -> Vec<PathBuf> {
    let mut v = vec![credentials_path(state_dir)];
    let leg = PathBuf::from(LEGACY_CREDENTIALS);
    if !v.contains(&leg) {
        v.push(leg);
    }
    v
}

/// Percent-encoding of a form value (form-urlencoded).
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Ureq HTTP agent with limited times (no infinite waits).
fn agent() -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(crate::effective_config::u64_de(
            "datos.token_http_timeout_s",
            60,
        ))))
        .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
            "datos.token_connect_timeout_s",
            15,
        ))))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

/// Refreshes the token from the file (no cache).
pub fn refresh_from_file(path: &Path) -> Result<GoogleToken, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("no se puede leer la credencial {}: {}", path.display(), e))?;
    let v: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("la credencial {} no es JSON: {}", path.display(), e))?;
    let kind = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
    if kind != "authorized_user" {
        return Err(format!(
            "tipo de credencial '{}' no soportado (este módulo habla 'authorized_user')",
            kind
        ));
    }
    let client_id = v.get("client_id").and_then(|x| x.as_str()).unwrap_or("");
    let client_secret = v
        .get("client_secret")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    let refresh = v
        .get("refresh_token")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    if refresh.is_empty() {
        return Err("la credencial no trae `refresh_token`".to_string());
    }
    let form = format!(
        "grant_type=refresh_token&client_id={}&client_secret={}&refresh_token={}",
        urlencode(client_id),
        urlencode(client_secret),
        urlencode(refresh)
    );
    let resp = agent()
        .post(TOKEN_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form.as_bytes())
        .map_err(|e| format!("POST {}: {}", TOKEN_URL, e))?;
    let status = resp.status().as_u16();
    let body = resp
        .into_body()
        .read_to_vec()
        .map_err(|e| format!("no se pudo leer la respuesta de oauth2: {}", e))?;
    if status != 200 {
        // Google's error body does NOT contain the secret, but it is
        // trim just in case.
        let txt: String = String::from_utf8_lossy(&body).chars().take(200).collect();
        return Err(format!("oauth2 devolvió {}: {}", status, txt));
    }
    let j: Value = serde_json::from_slice(&body)
        .map_err(|e| format!("respuesta de oauth2 no es JSON: {}", e))?;
    let token = j.get("access_token").and_then(|x| x.as_str()).unwrap_or("");
    if token.is_empty() {
        return Err("oauth2 no devolvió `access_token`".to_string());
    }
    let expires_in = j.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(3600);
    Ok(GoogleToken {
        access_token: token.to_string(),
        expires_at: Instant::now()
            + Duration::from_secs(expires_in.saturating_sub(renew_margin_secs())),
    })
}

/// Lee un `access_token` vigente desde `rclone.conf` si no existe `gdrive_credentials.json`.
fn fallback_rclone_token() -> Option<GoogleToken> {
    let raw = std::fs::read_to_string(rclone_conf_path()).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("token") {
            let rest = rest.trim_start();
            if let Some(json_str) = rest.strip_prefix('=') {
                if let Ok(v) = serde_json::from_str::<Value>(json_str.trim()) {
                    if let Some(tok) = v.get("access_token").and_then(|x| x.as_str()) {
                        if !tok.is_empty() {
                            return Some(GoogleToken {
                                access_token: tok.to_string(),
                                expires_at: Instant::now() + Duration::from_secs(rclone_ttl_secs()),
                            });
                        }
                    }
                }
            }
        }
    }
    None
}

/// Valid token: from cache, or refreshed.
pub fn token(state_dir: Option<&str>) -> Result<GoogleToken, String> {
    let mut guard = CACHE
        .lock()
        .map_err(|_| "la caché de token está envenenada".to_string())?;
    if let Some(t) = guard.as_ref() {
        if !t.is_expired() {
            return Ok(t.clone());
        }
    }
    // The credential can be in the canonical route or in the legacy
    // (MEASURED 2026-11-23): Tested in order.
    let candidatas = credentials_candidates(state_dir);
    let path = candidatas
        .iter()
        .find(|p| p.exists())
        .cloned()
        .unwrap_or_else(|| candidatas[0].clone());
    // The BACKOFF (MEASURED 2026-11-30): if we already failed with THIS credential and
    // no need to retry, the saved error is returned WITHOUT calling the API
    // (before it was retried with each call => `invalid_grant` over and over again
    // time and the daemon burning CPU).  If the credential has CHANGED (fingerprint
    // distinta: el jefe ha dejado una nueva), se reintenta YA => el daemon
    // adopts only the new credential, without rebooting.
    let huella = credentials_fingerprint(&path);
    let ahora = now_secs();
    if let Ok(f) = FALLO.lock() {
        if !debe_reintentar(&huella, f.as_ref(), ahora) {
            if let Some(x) = f.as_ref() {
                return Err(x.error.clone());
            }
        }
    }
    let t = if path.exists() {
        refresh_from_file(&path)
    } else if let Some(tok) = fallback_rclone_token() {
        Ok(tok)
    } else {
        refresh_from_file(&path)
    };
    match t {
        Ok(tok) => {
            *guard = Some(tok.clone());
            // The fault is cleared: the system is healthy again.
            if let Ok(mut f) = FALLO.lock() {
                *f = None;
            }
            Ok(tok)
        }
        Err(e) => {
            // The failure is recorded with increasing backoff (limit: 1 hour).
            let intentos = match FALLO.lock() {
                Ok(mut f) => {
                    let n = f
                        .as_ref()
                        .map(|x| x.intentos.saturating_add(1))
                        .unwrap_or(1);
                    *f = Some(FalloDeRenovacion {
                        huella: huella.clone(),
                        error: e.clone(),
                        intento: ahora,
                        proximo: ahora.saturating_add(espera_reintento(n)),
                        intentos: n,
                    });
                    n
                }
                Err(_) => 1,
            };
            Err(format!(
                "{} (credencial sin renovar; reintento en {} s, intento {})",
                e,
                espera_reintento(intentos),
                intentos
            ))
        }
    }
}

/// Force the soda (after a 401 from Drive).
pub fn invalidate() {
    if let Ok(mut g) = CACHE.lock() {
        *g = None;
    }
    // A forced refresh also restarts the backoff: if the boss has just
    // leave a new credential, try NOW.
    if let Ok(mut f) = FALLO.lock() {
        *f = None;
    }
}

/// Renewal Status: Is there an unrenewed credential? when do you
/// retry? (without exposing any secrets).
pub fn estado_renovacion(state_dir: Option<&str>) -> Value {
    let candidatas = credentials_candidates(state_dir);
    let path = candidatas
        .iter()
        .find(|p| p.exists())
        .cloned()
        .unwrap_or_else(|| candidatas[0].clone());
    let huella = credentials_fingerprint(&path);
    let ahora = now_secs();
    let (fallo, reintento_en) = match FALLO.lock() {
        Ok(f) => match f.as_ref() {
            None => (None, None),
            Some(x) => {
                let en = x.proximo.saturating_sub(ahora);
                let json = json!({
                    "motivo": x.error,
                    "intentos": x.intentos,
                    "ultimo_intento": x.intento,
                    "proximo_intento": x.proximo,
                    "credencial_cambiada": x.huella != huella,
                });
                (Some(json), Some(en))
            }
        },
        Err(_) => (None, None),
    };
    json!({
        "renovacion_ok": fallo.is_none(),
        "fallo": fallo,
        "reintento_en_s": reintento_en,
        "credencial_sha16": huella,
        "credencial_presente": path.exists(),
    })
}

/// Cabecera `Authorization` para las llamadas a Drive.
pub fn auth_header(state_dir: Option<&str>) -> Result<(String, String), String> {
    let t = token(state_dir)?;
    Ok((
        "Authorization".to_string(),
        format!("Bearer {}", t.access_token),
    ))
}

/// Sha16 fingerprint of the credential: allows it to be registered **without** exposing it.
pub fn credentials_fingerprint(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    match std::fs::read(path) {
        Ok(b) => {
            let h = Sha256::digest(&b);
            h.iter()
                .map(|x| format!("{:02x}", x))
                .collect::<String>()
                .chars()
                .take(16)
                .collect()
        }
        Err(_) => "sin-credencial".to_string(),
    }
}

/// Google access status (for the tool and for reports).
pub fn status(state_dir: Option<&str>) -> Value {
    let candidatas = credentials_candidates(state_dir);
    let path = candidatas
        .iter()
        .find(|p| p.exists())
        .cloned()
        .unwrap_or_else(|| candidatas[0].clone());
    let fp = credentials_fingerprint(&path);
    let (has_file, size) = match std::fs::metadata(&path) {
        Ok(m) => (true, m.len()),
        Err(_) => (false, 0),
    };
    let cached = CACHE.lock().ok().and_then(|g| g.as_ref().cloned());
    json!({
        "credentials_path": path.display().to_string(),
        "credentials_present": has_file,
        "credentials_bytes": size,
        "credentials_fingerprint_sha16": fp,
        "token_cached": cached.is_some(),
        "token_expired": cached.map(|t| t.is_expired()).unwrap_or(true),
        // MEASURED (2026-11-30): the status of the RENEWAL (backoff and reason),
        // so that the daemon does not repeat the attempt like crazy and you can see WHY
        // Drive not publishing (and when will it try again).
        "renovacion": estado_renovacion(state_dir),
        "state_dir": state_dir.unwrap_or(""),
        "oauth2_crate": "oauth2 5.0 (PKCE + Device Flow + Refresh Token via ureq)",
    })
}

/// Pure-sync `oauth2` v5.0 HTTP adapter backed by MegaDaemon's hardened `ureq` agent (zero `tokio`/`reqwest` bloat).
/// The `oauth2` crate HTTP client (TLS included).
///
/// MEASURED (2026-12-01): becomes `pub` because the exchange of the code
/// autorización (el flujo de la Web UI, `crate::credenciales`) lo necesita:
/// `oauth2` requires its own transport function.
pub fn ureq_oauth_http(
    request: oauth2::HttpRequest,
) -> Result<oauth2::HttpResponse, std::io::Error> {
    let ag = agent();
    let uri = request.uri().to_string();
    let method = request.method().as_str();
    let mut out_resp = if method == "POST" {
        let mut req = ag.post(&uri);
        for (k, v) in request.headers().iter() {
            if let Ok(vs) = v.to_str() {
                req = req.header(k.as_str(), vs);
            }
        }
        req.send(request.body().as_slice())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?
    } else {
        let mut req = ag.get(&uri);
        for (k, v) in request.headers().iter() {
            if let Ok(vs) = v.to_str() {
                req = req.header(k.as_str(), vs);
            }
        }
        req.call()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?
    };

    let status_u16 = out_resp.status().as_u16();
    let status = oauth2::http::StatusCode::from_u16(status_u16)
        .unwrap_or(oauth2::http::StatusCode::INTERNAL_SERVER_ERROR);
    let mut headers = oauth2::http::HeaderMap::new();
    for (k, v) in out_resp.headers().iter() {
        if let (Ok(hn), Ok(hv)) = (
            oauth2::http::header::HeaderName::from_bytes(k.as_str().as_bytes()),
            oauth2::http::header::HeaderValue::from_bytes(v.as_bytes()),
        ) {
            headers.insert(hn, hv);
        }
    }
    let body = out_resp
        .body_mut()
        .read_to_vec()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;

    let mut builder = oauth2::http::Response::builder().status(status);
    if let Some(hm) = builder.headers_mut() {
        *hm = headers;
    }
    builder
        .body(body)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))
}

/// Generates an OAuth2 Authorization URL + PKCE (`S256`) verifier/state using the `oauth2` crate.
pub fn build_pkce_auth_url(
    client_id: &str,
    client_secret: Option<&str>,
    auth_url: &str,
    token_url: &str,
    redirect_url: &str,
    scopes: &[&str],
) -> Result<(String, String, String), String> {
    use oauth2::basic::BasicClient;
    use oauth2::{
        AuthUrl, ClientId, ClientSecret, CsrfToken, PkceCodeChallenge, RedirectUrl, Scope, TokenUrl,
    };

    let mut client = BasicClient::new(ClientId::new(client_id.to_string()))
        .set_auth_uri(AuthUrl::new(auth_url.to_string()).map_err(|e| e.to_string())?)
        .set_token_uri(TokenUrl::new(token_url.to_string()).map_err(|e| e.to_string())?)
        .set_redirect_uri(RedirectUrl::new(redirect_url.to_string()).map_err(|e| e.to_string())?);
    if let Some(sec) = client_secret {
        client = client.set_client_secret(ClientSecret::new(sec.to_string()));
    }
    let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();
    let mut req = client
        .authorize_url(CsrfToken::new_random)
        .set_pkce_challenge(pkce_challenge)
        // MEASURED (2026-12-07): WITHOUT these two, Google does NOT give
        // back a `refresh_token` when the app was ALREADY authorized (the
        // account keeps the OLD grant) => the exchange works but the daemon
        // answers `sin_refresh_token` and the credential is NOT renewed.
        // The shell that worked had them (`tools/renovar-drive.sh`) and the
        // Rust rewrite had lost them: the button «Authorize in the browser»
        // could never finish.
        .add_extra_param("access_type", "offline")
        .add_extra_param("prompt", "consent");
    for sc in scopes {
        req = req.add_scope(Scope::new((*sc).to_string()));
    }
    let (url, csrf) = req.url();
    Ok((
        url.to_string(),
        pkce_verifier.secret().to_string(),
        csrf.secret().to_string(),
    ))
}

/// Refreshes an OAuth2 token cleanly via `oauth2::basic::BasicClient::exchange_refresh_token`.
pub fn refresh_with_oauth2(
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> Result<GoogleToken, String> {
    use oauth2::basic::BasicClient;
    use oauth2::{ClientId, ClientSecret, RefreshToken, TokenResponse, TokenUrl};

    let client = BasicClient::new(ClientId::new(client_id.to_string()))
        .set_client_secret(ClientSecret::new(client_secret.to_string()))
        .set_token_uri(TokenUrl::new(TOKEN_URL.to_string()).map_err(|e| e.to_string())?);
    let rt = RefreshToken::new(refresh_token.to_string());
    let tok = client
        .exchange_refresh_token(&rt)
        .request(&ureq_oauth_http)
        .map_err(|e| format!("oauth2 refresh failed: {}", e))?;
    let secs = tok.expires_in().map(|d| d.as_secs()).unwrap_or(3600);
    Ok(GoogleToken {
        access_token: tok.access_token().secret().to_string(),
        expires_at: Instant::now() + Duration::from_secs(secs.saturating_sub(renew_margin_secs())),
    })
}

/// Starts an OAuth2 Device Authorization Flow (`RFC 8628`) via `oauth2::basic::BasicClient`.
pub fn start_device_flow(
    client_id: &str,
    client_secret: Option<&str>,
    device_auth_url: &str,
    scopes: &[&str],
) -> Result<Value, String> {
    use oauth2::basic::BasicClient;
    use oauth2::{ClientId, ClientSecret, DeviceAuthorizationUrl, Scope};

    let mut client = BasicClient::new(ClientId::new(client_id.to_string()))
        .set_device_authorization_url(
            DeviceAuthorizationUrl::new(device_auth_url.to_string()).map_err(|e| e.to_string())?,
        );
    if let Some(sec) = client_secret {
        client = client.set_client_secret(ClientSecret::new(sec.to_string()));
    }
    let mut req = client.exchange_device_code();
    for sc in scopes {
        req = req.add_scope(Scope::new((*sc).to_string()));
    }
    let details: oauth2::StandardDeviceAuthorizationResponse = req
        .request(&ureq_oauth_http)
        .map_err(|e| format!("oauth2 device flow failed: {}", e))?;
    Ok(json!({
        "verification_uri": details.verification_uri().to_string(),
        "user_code": details.user_code().secret(),
        "device_code": details.device_code().secret(),
        "expires_in_secs": details.expires_in().as_secs(),
        "interval_secs": details.interval().as_secs(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_orden_de_precedencia_de_la_ruta_es_env_state_por_defecto() {
        // Without env and without state_dir => the default route of the mobile.
        let p = credentials_path(None);
        assert!(p.display().to_string().contains("gdrive_credentials.json"));
        // Con state_dir => dentro del state_dir.
        let p2 = credentials_path(Some("/data/local/tmp/megadaemon/state"));
        assert!(p2
            .display()
            .to_string()
            .ends_with("gdrive_credentials.json"));
        assert!(p2.display().to_string().contains("megadaemon"));
    }

    #[test]
    fn urlencode_escapa_lo_que_hace_falta() {
        assert_eq!(urlencode("abcXYZ019-_.~"), "abcXYZ019-_.~");
        assert_eq!(urlencode("a b"), "a%20b");
        assert_eq!(urlencode("a+b/c"), "a%2Bb%2Fc");
        assert_eq!(urlencode("a&b=c"), "a%26b%3Dc");
    }

    #[test]
    fn una_credencial_que_no_es_authorized_user_se_rechaza() {
        let dir = std::env::temp_dir().join(format!("md_gauth_{}", now_secs()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("c.json");
        std::fs::write(&f, br#"{"type":"service_account","private_key":"x"}"#).unwrap();
        let e = refresh_from_file(&f).unwrap_err();
        assert!(e.contains("authorized_user"), "{}", e);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn una_credencial_sin_refresh_token_dice_que_falta() {
        let dir = std::env::temp_dir().join(format!("md_gauth2_{}", now_secs()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("c.json");
        std::fs::write(&f, br#"{"type":"authorized_user","client_id":"x"}"#).unwrap();
        let e = refresh_from_file(&f).unwrap_err();
        assert!(e.contains("refresh_token"), "{}", e);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_huella_no_revela_el_contenido() {
        let dir = std::env::temp_dir().join(format!("md_gauth3_{}", now_secs()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("c.json");
        std::fs::write(
            &f,
            br#"{"type":"authorized_user","refresh_token":"secreto"}"#,
        )
        .unwrap();
        let fp = credentials_fingerprint(&f);
        assert_eq!(fp.len(), 16);
        assert!(!fp.contains("secreto"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- DRIVE SELF-REPAIR (MEASURED 2026-11-30) ----------------------

    #[test]
    fn el_backoff_crece_y_tiene_tope_de_una_hora() {
        assert_eq!(espera_reintento(1), 60);
        assert_eq!(espera_reintento(2), 120);
        assert_eq!(espera_reintento(3), 300);
        assert_eq!(espera_reintento(4), 900);
        assert_eq!(espera_reintento(5), 3600);
        // Limit: never more than an hour.
        assert_eq!(espera_reintento(99), 3600);
    }

    #[test]
    fn sin_fallo_previo_siempre_se_reintenta() {
        assert!(debe_reintentar("abc", None, 1000));
    }

    #[test]
    fn con_la_misma_credencial_no_se_martillea_la_api() {
        // MEASURED (2026-11-30): Previously, each call retried the POST /token
        // and Google responded `invalid_grant` over and over again (the daemon
        // burned CPU on that).
        let f = FalloDeRenovacion {
            huella: "abc".to_string(),
            error: "oauth2 devolvio 400: invalid_grant".to_string(),
            intento: 1000,
            proximo: 1060,
            intentos: 1,
        };
        assert!(!debe_reintentar("abc", Some(&f), 1010));
    }

    #[test]
    fn pasado_el_backoff_se_reintenta() {
        let f = FalloDeRenovacion {
            huella: "abc".to_string(),
            error: "oauth2 devolvio 400: invalid_grant".to_string(),
            intento: 1000,
            proximo: 1060,
            intentos: 1,
        };
        assert!(debe_reintentar("abc", Some(&f), 1060));
        assert!(debe_reintentar("abc", Some(&f), 5000));
    }

    /// MEASURED (2026-12-07): the authorization url has to REQUEST a
    /// refresh_token NUEVO: sin `access_type=offline` ni `prompt=consent`,
    /// Google does not return it when the app was already authorized (the account
    /// conserva el permiso viejo) => el canje va bien pero el daemon responde
    /// `sin_refresh_token` y la credencial NO se renueva.
    ///
    /// The shell that worked had them and the tree module
    /// (`mobile/drive_renovar.rs`) also; the UI path had them
    /// lost.
    #[test]
    fn la_url_de_autorizacion_pide_un_refresh_token_nuevo() {
        let (url, _verifier, _csrf) = build_pkce_auth_url(
            "cid.apps.googleusercontent.com",
            Some("sec"),
            "https://accounts.google.com/o/oauth2/auth",
            "https://oauth2.googleapis.com/token",
            "http://localhost",
            &["https://www.googleapis.com/auth/drive"],
        )
        .expect("the url has to be built");
        assert!(url.contains("access_type=offline"), "{}", url);
        assert!(url.contains("prompt=consent"), "{}", url);
        assert!(
            url.contains("redirect_uri=http%3A%2F%2Flocalhost"),
            "{}",
            url
        );
        assert!(url.contains("code_challenge="), "{}", url);
        assert!(url.contains("code_challenge_method=S256"), "{}", url);
        assert!(url.contains("response_type=code"), "{}", url);
        assert!(url.contains("state="), "{}", url);
    }

    #[test]
    fn una_credencial_nueva_se_adopta_sola() {
        // The boss leaves a new credential => the fingerprint changes => a retry is made
        // NOW (without waiting for the backoff): the daemon recovers on its own.
        let f = FalloDeRenovacion {
            huella: "abc".to_string(),
            error: "oauth2 devolvio 400: invalid_grant".to_string(),
            intento: 1000,
            proximo: 100_000,
            intentos: 3,
        };
        assert!(debe_reintentar("nueva", Some(&f), 1010));
    }
}
