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
//! Reglas de este módulo:
//! * el secreto **nunca** se imprime, ni se devuelve, ni sale del fichero 0600;
//! * el token se cachea en memoria con su caducidad y se refresca solo
//!   (60 s antes de expirar) o a petición (tras un 401 de Drive);
//! * si el fichero no está, el error dice **dónde** se espera, nunca el valor.
//!
//! Ficha del fichero de credenciales (0600):
//!   `/data/local/tmp/megadaemon/state/gdrive_credentials.json` en el móvil,
//!   o la ruta que diga `MEGADAEMON_GDRIVE_CREDENTIALS`.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Endpoint de intercambio de token de Google.
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Variable de entorno con la ruta del fichero de credenciales.
pub const ENV_CREDENTIALS: &str = "MEGADAEMON_GDRIVE_CREDENTIALS";
/// Ruta por defecto en el móvil (dentro del `state_dir`).
pub const DEFAULT_CREDENTIALS: &str = "/data/local/tmp/megadaemon/state/gdrive_credentials.json";

/// Ruta LEGADA de las credenciales.
///
/// MEASURED (2026-11-23): `/data/local/tmp` es VOLÁTIL en Android (se borra al
/// reiniciar el móvil) ⇒ las credenciales de Drive desaparecían y el
/// daemon se quedaba sin acceso a Drive hasta volver a instalarlas.  Ahora
/// el valor por defecto es el **state dir canónico** (en el móvil,
/// `/data/adb/megadaemon/state`, persistente) y esta ruta sólo se usa como
/// alternativa de LECTURA.
pub const LEGACY_CREDENTIALS: &str = DEFAULT_CREDENTIALS;
/// Margen: se refresca antes de que caduque.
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

/// Token de acceso con su caducidad.
#[derive(Debug, Clone)]
pub struct GoogleToken {
    /// El `access_token` (Bearer).
    pub access_token: String,
    /// Cuándo deja de valer (con el margen aplicado).
    pub expires_at: Instant,
}

impl GoogleToken {
    /// ¿Caducado (o a punto de caducar)?
    pub fn is_expired(&self) -> bool {
        self.expires_at <= Instant::now()
    }
}

static CACHE: Mutex<Option<GoogleToken>> = Mutex::new(None);

/// El último fallo al renovar, con la **huella de la credencial** que se
/// intentó.
///
/// MEASURED (2026-11-30): sin esto, cada llamada a [`token()`] que encontraba el
/// token caducado reintentaba el `POST /token` contra Google ⇒ la API
/// respondía `invalid_grant` una y otra vez (y el daemon, que publica
/// telemetría cada poco, quemaba CPU en eso).  Y, peor: si el jefe dejaba una
/// credencial **nueva** en el móvil, el daemon no se enteraba (la caché
/// seguía con el token viejo) ⇒ sin autoreparación.
///
/// Con este registro:
///
/// * si la credencial **no ha cambiado**, se devuelve el error guardado sin
///   llamar a la API (backoff: 1 min → 2 → 5 → 15 → 60 min, tope 60 min);
/// * si la credencial **ha cambiado** (huella distinta), se reintenta YA
///   ⇒ el daemon **adopta solo** la credencial nueva, sin reiniciar.
///
/// La huella es el sha16 del fichero (no el secreto): [`credentials_fingerprint`].
#[derive(Debug, Clone)]
struct FalloDeRenovacion {
    /// sha16 de la credencial que se intentó.
    huella: String,
    /// Último error (el literal de la API, sin secretos).
    error: String,
    /// Epoch del último intento.
    intento: u64,
    /// Epoch del próximo intento permitido.
    proximo: u64,
    /// Nº de intentos consecutivos (para el backoff).
    intentos: u32,
}

/// El registro de fallos (global: el token es global del proceso).
static FALLO: Mutex<Option<FalloDeRenovacion>> = Mutex::new(None);

/// Backoff de los reintentos (segundos), por intento consecutivo.
const BACKOFF: [u64; 5] = [60, 120, 300, 900, 3600];

/// Segundos que se espera antes de volver a intentar (con tope de 1 hora).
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

/// ¿Toca llamar a la API?
///
/// Función **pura** (sin red, sin reloj): el banco la testea directamente.
/// * sin fallo previo ⇒ sí;
/// * fallo con la MISMA credencial y aún dentro del backoff ⇒ **no** (no se
///   martillea la API);
/// * fallo con OTRA credencial (el jefe dejó una nueva) ⇒ **sí** (adopción
///   automática).
fn debe_reintentar(huella: &str, fallo: Option<&FalloDeRenovacion>, ahora: u64) -> bool {
    match fallo {
        None => true,
        Some(f) => !(f.huella == huella && ahora < f.proximo),
    }
}

/// Epoch en segundos (0 si el reloj está antes de 1970).
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Ruta del fichero de credenciales: env > `state_dir` > ruta por defecto.
pub fn credentials_path(state_dir: Option<&str>) -> PathBuf {
    if let Ok(p) = std::env::var(ENV_CREDENTIALS) {
        let p = p.trim();
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    match state_dir {
        Some(d) if !d.trim().is_empty() => PathBuf::from(d).join("gdrive_credentials.json"),
        // Sin state_dir explícito: el state dir CANÓNICO (que respeta
        // MEGADAEMON_STATE_DIR).  Antes era `/data/local/tmp/…`, volátil.
        _ => PathBuf::from(crate::state_dir::state_dir()).join("gdrive_credentials.json"),
    }
}

/// Candidatas para **leer** las credenciales: la canónica y la legada.
///
/// Se leen en orden: si la canónica no está, se usa la legada (para no
/// romper un móvil que aún tenga las credenciales en el sitio viejo).
pub fn credentials_candidates(state_dir: Option<&str>) -> Vec<PathBuf> {
    let mut v = vec![credentials_path(state_dir)];
    let leg = PathBuf::from(LEGACY_CREDENTIALS);
    if !v.contains(&leg) {
        v.push(leg);
    }
    v
}

/// Percent-encoding de un valor de formulario (form-urlencoded).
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

/// Agente HTTP de ureq con tiempos acotados (nada de esperas infinitas).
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

/// Refresca el token desde el fichero (sin caché).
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
        // El cuerpo de error de Google NO contiene el secreto, pero se
        // recorta por si acaso.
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

/// Token válido: de la caché, o refrescado.
pub fn token(state_dir: Option<&str>) -> Result<GoogleToken, String> {
    let mut guard = CACHE
        .lock()
        .map_err(|_| "la caché de token está envenenada".to_string())?;
    if let Some(t) = guard.as_ref() {
        if !t.is_expired() {
            return Ok(t.clone());
        }
    }
    // La credencial puede estar en la ruta canónica o en la legada
    // (MEASURED 2026-11-23): se prueban en orden.
    let candidatas = credentials_candidates(state_dir);
    let path = candidatas
        .iter()
        .find(|p| p.exists())
        .cloned()
        .unwrap_or_else(|| candidatas[0].clone());
    // El BACKOFF (MEASURED 2026-11-30): si ya fallamos con ESTA credencial y
    // no toca reintentar, se devuelve el error guardado SIN llamar a la API
    // (antes se reintentaba en cada llamada => `invalid_grant` una y otra
    // vez y el daemon quemando CPU).  Si la credencial ha CAMBIADO (huella
    // distinta: el jefe ha dejado una nueva), se reintenta YA => el daemon
    // adopta solo la credencial nueva, sin reiniciar.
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
            // Se limpia el fallo: el sistema vuelve a estar sano.
            if let Ok(mut f) = FALLO.lock() {
                *f = None;
            }
            Ok(tok)
        }
        Err(e) => {
            // Se registra el fallo con backoff creciente (tope: 1 hora).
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

/// Fuerza el refresco (tras un 401 de Drive).
pub fn invalidate() {
    if let Ok(mut g) = CACHE.lock() {
        *g = None;
    }
    // Un refresco forzado reinicia también el backoff: si el jefe acaba de
    // dejar una credencial nueva, se intenta YA.
    if let Ok(mut f) = FALLO.lock() {
        *f = None;
    }
}

/// Estado de la renovación: ¿hay una credencial sin renovar? ¿cuándo se
/// reintenta? (sin exponer ningún secreto).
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

/// Huella sha16 de la credencial: permite registrarla **sin** exponerla.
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

/// Estado del acceso a Google (para la tool y para los informes).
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
        // MEASURED (2026-11-30): el estado de la RENOVACIÓN (backoff y motivo),
        // para que el daemon no repita el intento a lo loco y se vea POR QUÉ
        // Drive no publica (y cuándo lo intentará de nuevo).
        "renovacion": estado_renovacion(state_dir),
        "state_dir": state_dir.unwrap_or(""),
        "oauth2_crate": "oauth2 5.0 (PKCE + Device Flow + Refresh Token via ureq)",
    })
}

/// Pure-sync `oauth2` v5.0 HTTP adapter backed by MegaDaemon's hardened `ureq` agent (zero `tokio`/`reqwest` bloat).
/// El cliente HTTP del crate `oauth2` (TLS incluido).
///
/// MEASURED (2026-12-01): pasa a ser `pub` porque el canje del código de
/// autorización (el flujo de la Web UI, `crate::credenciales`) lo necesita:
/// el `oauth2` exige su propia función de transporte.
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
        // Sin env y sin state_dir => la ruta por defecto del móvil.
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

    // --- AUTORREPARACION DE DRIVE (MEASURED 2026-11-30) ----------------------

    #[test]
    fn el_backoff_crece_y_tiene_tope_de_una_hora() {
        assert_eq!(espera_reintento(1), 60);
        assert_eq!(espera_reintento(2), 120);
        assert_eq!(espera_reintento(3), 300);
        assert_eq!(espera_reintento(4), 900);
        assert_eq!(espera_reintento(5), 3600);
        // Tope: nunca mas de una hora.
        assert_eq!(espera_reintento(99), 3600);
    }

    #[test]
    fn sin_fallo_previo_siempre_se_reintenta() {
        assert!(debe_reintentar("abc", None, 1000));
    }

    #[test]
    fn con_la_misma_credencial_no_se_martillea_la_api() {
        // MEASURED (2026-11-30): antes, cada llamada reintentaba el POST /token
        // y Google respondia `invalid_grant` una y otra vez (el daemon
        // quemaba CPU en eso).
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

    /// MEASURED (2026-12-07): la url de autorizacion tiene que PEDIR un
    /// refresh_token NUEVO: sin `access_type=offline` ni `prompt=consent`,
    /// Google no lo devuelve cuando la app ya estaba autorizada (la cuenta
    /// conserva el permiso viejo) => el canje va bien pero el daemon responde
    /// `sin_refresh_token` y la credencial NO se renueva.
    ///
    /// El shell que funcionaba los tenia y el modulo del arbol
    /// (`mobile/drive_renovar.rs`) tambien; el camino de la UI los habia
    /// perdido.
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
        // El jefe deja una credencial nueva => la huella cambia => se reintenta
        // YA (sin esperar al backoff): el daemon se recupera solo.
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
