//! **NATIVE** renewal of the Google Drive credential on the mobile.
//!
//! MEASURED (2026-12-07): `tools/renovar-drive.sh` (429 líneas de shell)
//! ya está BORRADO: el tool nativo standalone es el crate `crates/drive-oauth`
//! (binario `md-drive-oauth`), que imprime UNA sola url de autorización (este
//! module continues with the 5 candidates, `REDIRECT_CANDIDATAS`).
//!
//! Sustituye a `tools/renovar-drive.sh` (429 líneas de shell): mismo
//! contract, same text, but in pure Rust and **without a single external binary**
//! (ni `curl`, ni `sh`, ni `dd`, ni `pgrep`): HTTP con `ureq` (el mismo agente
//! endurecido que usa el resto del repo) y ficheros con `std::fs`.
//!
//! POR QUÉ existe (MEASURED 2026-11-30):
//! * el `refresh_token` de Drive está **REVOCADO** en los dos lados (el del
//! mobile and `/workspace/md-secrets`): Google responds `invalid_grant`
//!   ("Token has been expired or revoked.");
//! * ADB is blocked at the `adbd` level ⇒ the boss CANNOT push a
//! new file to the mobile from outside.  This module renews the token THERE
//! SAME: the cell phone asks Google for the authorization code, the boss
//! approves in the browser (with the account he wants) and the new token
//! it is written to the SAME file, 0600, without leaving the phone;
//! * our OAuth client is of type **WEB** ⇒ the device code flow is NOT
//!   vale: `POST /device/code` responde `invalid_client` ("Invalid client
//! type."). The only way that works is **"paste"** (authorization
//!   code).  El modo `dispositivo` se conserva sólo por compatibilidad con el
//!   banco y cae al modo `pega` en cuanto Google dice `invalid_client`.
//!
//! REUSE (this is NOT a reimplementation of the OAuth client):
//! * `crate::google_auth` → el endpoint del token, la resolución de la ruta
//!   de la credencial (`ENV_CREDENTIALS` > state dir > ruta por defecto), la
//! building authorization URL with PKCE
//!   (`build_pkce_auth_url`) y el `refresh_token` de la credencial;
//! * `crate::util_fs::write_atomic` → la **única** forma canónica de escribir
//!   estado (temporal + `fsync` + `rename` + modo 0600): el fichero de
//!   credenciales nunca existe a medias;
//! * `crate::drive_native` / `crate::drive_client` → el cliente de Drive
//! (streaming upload and download) for F1 acceptance;
//! * `crate::state_dir` → el state dir canónico.
//!
//! SECRETOS: el `refresh_token`, el `client_secret` y el token de acceso
//! They are NEVER printed (only their sha16 footprint), they NEVER go in the line
//! commands (they would remain in `/proc/*/cmdline`) and only live in files 0600.
//!
//! Lo que `google_auth::start_device_flow()` (código muerto: nadie lo llama)
//! ago is **reimplemented here** on purpose: its URL is fixed (not
//! can point to a test server) and the device code flow does not
//! It serves for our WEB client.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::drive_client;
use crate::drive_native;
use crate::google_auth;
use crate::util_fs;

/// Scope por defecto: acceso completo a Drive.
pub const SCOPE_POR_DEFECTO: &str = "https://www.googleapis.com/auth/drive";
/// Endpoint del flujo de device code (sólo para el modo `dispositivo`).
pub const DEVICE_URL: &str = "https://oauth2.googleapis.com/device/code";
/// Endpoint de autorización (el navegador).
pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/auth";
/// Endpoint de listado de ficheros de Drive.
pub const DRIVE_FILES_URL: &str = "https://www.googleapis.com/drive/v3/files";

/// `redirect_uri` candidates (MEASURED 2026-11-30: are those that the client
/// This project's OAuth has authorized; Google warns with
/// `redirect_uri_mismatch` ANTES del login si la que se le pasa no vale).
pub const REDIRECT_CANDIDATAS: [&str; 5] = [
    "http://localhost",
    "http://localhost:8080",
    "http://localhost:3000",
    "http://127.0.0.1:8765",
    "http://127.0.0.1",
];

/// Modo del flujo de renovación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    /// The boss pastes the consent code (or URL).  **This is the
    /// only one that works with our WEB client.**
    Pega,
    /// Google automatic flow (device code).  Only with clients of type
    /// desk/TV; with ours it responds `invalid_client` and crashes
    /// modo `Pega`.
    Dispositivo,
}

/// Endpoints OAuth/Drive.
///
/// In production they are those of Google; the tests point to a server
/// mentira en `localhost` (por eso los endpoints son configurables y no
/// constantes mezcladas en el código).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    /// `POST` de intercambio de token.
    pub token: String,
    /// `POST` de device code.
    pub device: String,
    /// Authorization URL (build only, not download).
    pub auth: String,
    /// Listado de ficheros de Drive.
    pub drive_files: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            // MEASURED (2026-11-30): `google_auth::TOKEN_URL` es el endpoint
            // real de Google; se reutiliza en vez de reescribirlo.
            token: google_auth::TOKEN_URL.to_string(),
            device: DEVICE_URL.to_string(),
            auth: AUTH_URL.to_string(),
            drive_files: DRIVE_FILES_URL.to_string(),
        }
    }
}

/// Renewal options (equivalent to script options).
#[derive(Debug, Clone)]
pub struct Opciones {
    /// `--cred`: where the credential is (and remains).
    pub cred: Option<PathBuf>,
    /// `--client-id`: if not, it is read from the credentials file itself.
    pub client_id: Option<String>,
    /// `--client-secret`: if not, it is read from the credentials file itself.
    ///
    /// MEASURED (2026-11-30): the secret is **not** passed over the line
    /// commands in the native version (it would be in `/proc/*/cmdline`); it is read
    /// del fichero 0600 de credenciales o de `--client-secret-fichero=`.
    pub client_secret: Option<String>,
    /// `--scope`.
    pub scope: String,
    /// `--modo`.
    pub modo: Modo,
    /// `--redirect-uri`: the one indicated by the boss (the first one is tried).
    pub redirect_uri: Option<String>,
    /// State dir of the daemon (where the default credential comes from).
    pub state_dir: Option<String>,
    /// Endpoints (Google's unless changed for testing).
    pub endpoints: Endpoints,
    /// `--fuente`: fichero de origen de la aceptación F1.
    pub fuente: Option<PathBuf>,
    /// `--carpeta`: id de la carpeta de destino de la aceptación F1.
    pub carpeta: Option<String>,
    /// Lista de candidatas **completa** (sustituye a la calculada).  `None`
    /// = la calculada (`candidatas()`); los tests la fijan para ser
    /// herméticos (sin variables de entorno globales).
    pub candidatas: Option<Vec<PathBuf>>,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            cred: None,
            client_id: None,
            client_secret: None,
            scope: SCOPE_POR_DEFECTO.to_string(),
            modo: Modo::Pega,
            redirect_uri: None,
            state_dir: None,
            endpoints: Endpoints::default(),
            fuente: None,
            carpeta: None,
            candidatas: None,
        }
    }
}

/// Why the renewal failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// There is no credential on any of the canonical sites.
    CredencialAusente,
    /// The credential indicated with `--cred` does not exist.
    CredencialInexistente,
    /// The credential does not have `client_id` and was not passed through `--client-id`.
    SinClientId,
    /// The credential is not valid JSON.
    CredencialInvalida,
    /// No se pegó nada.
    EntradaVacia,
    /// The device code flow does not work with this client (WEB).
    DispositivoNoSoportado,
    /// Fallo de red (DNS, TLS, conexión...).
    Red,
    /// Google responded with an OAuth error.
    OAuth,
    /// El `refresh_token` nuevo no sirve.
    TokenInvalido,
    /// The `redirect_uri` is not authorized in the OAuth client.
    RedirMismatch,
    /// Error de sistema de ficheros.
    Io,
}

/// Renewal error: the message is the one the boss sees (in Spanish, with
/// the **literal** error of the API when there is one).
#[derive(Debug, Clone)]
pub struct Error {
    /// Why it failed.
    pub motivo: Motivo,
    /// The message for the boss.
    pub msg: String,
}

impl Error {
    fn nuevo(motivo: Motivo, msg: impl Into<String>) -> Error {
        Error {
            motivo,
            msg: msg.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.msg)
    }
}

impl std::error::Error for Error {}

/// Resultado de una renovación correcta.
#[derive(Debug, Clone)]
pub struct Resultado {
    /// Where was the credential?
    pub credencial: PathBuf,
    /// Sha16 fingerprint of access token (token is NEVER returned).
    pub huella_token: String,
    /// Cuántos ficheros vio en Drive (comprobación de vida).
    pub ficheros_drive: usize,
    /// Notices (e.g. another credential on another site).
    pub avisos: Vec<String>,
}

// ===========================================================================
// Utilidades pequeñas
// ===========================================================================

/// Percent-encoding de un valor de formulario (`application/x-www-form-urlencoded`).
fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Percent-decoding de un valor de query (sólo `%XX`; el `+` se deja como
/// is: Google codes do not take spaces).
fn urldecode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Trim a long text (so as not to dump megabytes of response on your mobile).
fn recorte(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Cuerpo de respuesta de OAuth, recortado y SIN tokens.
///
/// MEASURED (2026-11-30): un 200 sin `refresh_token` trae el `access_token`
/// DENTRO (`{"access_token":"ya29...","expires_in":3599}`) => imprimir el
/// RAW body leaks a token to the log.  Here are the field values
/// sensibles se sustituyen por `***` antes de enseñarlos.
fn cuerpo_seguro(cuerpo: &str, n: usize) -> String {
    let recortado = recorte(cuerpo, n);
    let mut out = recortado;
    for clave in ["access_token", "refresh_token", "id_token", "client_secret"] {
        out = redactar_campo(&out, clave);
    }
    out
}

/// Sustituye el VALOR de un campo JSON por `***` (deja la clave y el resto).
fn redactar_campo(texto: &str, clave: &str) -> String {
    let patron = format!("\"{}\"", clave);
    let mut out = String::with_capacity(texto.len());
    let mut pos = 0usize;
    while let Some(i) = texto[pos..].find(&patron) {
        let ini = pos + i;
        let tras = ini + patron.len();
        out.push_str(&texto[pos..tras]);
        let cola = &texto[tras..];
        let Some(colon) = cola.find(':') else {
            out.push_str(cola);
            return out;
        };
        let Some(comilla) = cola[colon..].find('"') else {
            out.push_str(cola);
            return out;
        };
        let vini = tras + colon + comilla + 1;
        let Some(fin) = texto[vini..].find('"') else {
            out.push_str(&texto[pos..]);
            return out;
        };
        out.push_str(": \"***\"");
        pos = vini + fin + 1;
    }
    out.push_str(&texto[pos..]);
    out
}

/// sha16 fingerprint of a secret: allows you to say "this token" without seeing it.
fn huella(s: &str) -> String {
    let h = Sha256::digest(s.as_bytes());
    h.iter()
        .map(|b| format!("{:02x}", b))
        .collect::<String>()
        .chars()
        .take(16)
        .collect()
}

/// Valor de un parámetro de query (`?clave=valor`); `None` si no está.
fn valor_param(url: &str, clave: &str) -> Option<String> {
    let patron = format!("{}=", clave);
    let pos = url.find(&patron)? + patron.len();
    let resto = &url[pos..];
    let fin = resto.find('&').unwrap_or(resto.len());
    Some(urldecode(&resto[..fin]))
}

/// `redirect_uri` deducido de la URL pegada (MEASURED 2026-11-30: si lo pegado
/// es la URL ENTIERA, el `redirect_uri` correcto se deduce de ella; Google
/// exige que coincidan, puerto incluido).
fn deducir_redirect(entrada: &str) -> Option<String> {
    let s = entrada.trim();
    let i = s.find("://")?;
    let resto = &s[i + 3..];
    let fin = resto.find(['/', '?', '#']).unwrap_or(resto.len());
    let host = &resto[..fin];
    if host.is_empty() {
        None
    } else {
        Some(format!("{}{}", &s[..i + 3], host))
    }
}

/// Writes a line to the report (destination write errors do not
/// can abort the renewal: the report is informative).
macro_rules! linea {
    ($dst:expr, $($arg:tt)*) => {
        let _ = writeln!($dst, $($arg)*);
    };
}

// ===========================================================================
// Where is the credential
// ===========================================================================

/// Candidatas de credencial, en orden (MEASURED 2026-11-30):
/// 1. `$MEGADAEMON_GDRIVE_CREDENTIALS` (la pone el bootstrap);
/// 2. `<state_dir>/gdrive_credentials.json` (la canónica del daemon);
/// 3. `/data/adb/megadaemon/state/...` (la persistente del móvil);
/// 4. `/data/local/tmp/megadaemon/state/...` (la **legada**: Android la
///    BORRA al reiniciar);
/// 5. `/data/user/0/com.agy/files/megadaemon/state/...` (la de la app).
pub fn candidatas(state_dir: Option<&str>) -> Vec<PathBuf> {
    candidatas_con(
        state_dir,
        std::env::var(google_auth::ENV_CREDENTIALS).ok().as_deref(),
    )
}

/// Igual que [`candidatas`] pero con la variable de entorno **dada**
/// (pure function: the tests do not touch the process environment, which is global).
pub fn candidatas_con(state_dir: Option<&str>, env: Option<&str>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if let Some(p) = env {
        let p = p.trim();
        if !p.is_empty() {
            v.push(PathBuf::from(p));
        }
    }
    let sd = match state_dir {
        Some(s) if !s.trim().is_empty() => s.to_string(),
        _ => crate::state_dir::state_dir(),
    };
    v.push(PathBuf::from(sd).join("gdrive_credentials.json"));
    v.push(PathBuf::from(
        "/data/adb/megadaemon/state/gdrive_credentials.json",
    ));
    v.push(PathBuf::from(google_auth::LEGACY_CREDENTIALS));
    v.push(PathBuf::from(
        "/data/user/0/com.agy/files/megadaemon/state/gdrive_credentials.json",
    ));
    v.dedup();
    v
}

/// La lista efectiva de candidatas de estas opciones.
fn lista_candidatas(opts: &Opciones) -> Vec<PathBuf> {
    match &opts.candidatas {
        Some(v) => v.clone(),
        None => candidatas(opts.state_dir.as_deref()),
    }
}

/// Locate the credentials file.
fn localizar(opts: &Opciones) -> Result<PathBuf, Error> {
    if let Some(c) = &opts.cred {
        if !c.exists() {
            return Err(Error::nuevo(
                Motivo::CredencialInexistente,
                format!(
                    "el fichero de credenciales {} no existe.\n  \
                     Si es la primera vez, copia ahí el fichero con client_id y client_secret\n  \
                     (0600) y vuelve a ejecutar este script.",
                    c.display()
                ),
            ));
        }
        return Ok(c.clone());
    }
    let cands = lista_candidatas(opts);
    for c in &cands {
        if c.is_file() {
            return Ok(c.clone());
        }
    }
    let lista = cands
        .iter()
        .map(|c| format!("  {}", c.display()))
        .collect::<Vec<_>>()
        .join("\n");
    Err(Error::nuevo(
        Motivo::CredencialAusente,
        format!(
            "no encuentro la credencial de Drive.  Se espera en uno de estos sitios:\n{}\n\
             Si no existe todavía, copia ahí el fichero de credenciales (con client_id y\n\
             client_secret) y vuelve a ejecutar este script.",
            lista
        ),
    ))
}

/// Lee el `client_id`/`client_secret` de la credencial y devuelve también el
/// JSON original (para conservarlo al reescribir).
///
/// MEASURED (2026-11-30): REAL credentials file goes **pretty-printed**
/// (con saltos de línea y espacio tras los dos puntos).  `serde_json` lo lee
/// igual; un parser que exija `"clave":"valor"` (sin espacio) NO encuentra
/// nothing and says "I don't know the client_id".
fn leer_cliente(cred: &Path, opts: &Opciones) -> Result<(String, String, Value, String), Error> {
    let raw = std::fs::read_to_string(cred).map_err(|e| {
        Error::nuevo(
            Motivo::CredencialInvalida,
            format!("no se puede leer la credencial {}: {}", cred.display(), e),
        )
    })?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| {
        Error::nuevo(
            Motivo::CredencialInvalida,
            format!("la credencial {} no es JSON: {}", cred.display(), e),
        )
    })?;
    let mut cid = opts.client_id.clone().unwrap_or_default();
    if cid.trim().is_empty() {
        cid = v
            .get("client_id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
    }
    if cid.trim().is_empty() {
        return Err(Error::nuevo(
            Motivo::SinClientId,
            format!(
                "no sé el client_id: pásalo con --client-id=... o ponlo en {}",
                cred.display()
            ),
        ));
    }
    let mut csec = opts.client_secret.clone().unwrap_or_default();
    if csec.trim().is_empty() {
        csec = v
            .get("client_secret")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
    }
    // The original text is returned in order to preserve the FORMAT of the
    // file when rewriting it (MEASURED: the real one is pretty-printed).
    Ok((cid, csec, v, raw))
}

// ===========================================================================
// HTTP
// ===========================================================================

// ---------------------------------------------------------------------------
// THE KNOBS OF THE RENEWAL OF THE CREDENTIAL OF DRIVE
// ---------------------------------------------------------------------------

/// The global budget of an OAuth request (seconds).
fn timeout_global_s() -> u64 {
    crate::effective_config::u64_de("movil.drive_timeout_global_s", 60)
}

/// The budget of the TCP connection of an OAuth request (seconds).
fn timeout_conexion_s() -> u64 {
    crate::effective_config::u64_de("movil.drive_timeout_conexion_s", 15)
}

/// How long the device code is valid when Google does not say it (seconds).
fn expires_in_s() -> u64 {
    crate::effective_config::u64_de("movil.drive_expires_in_s", 1800)
}

/// How often the token is polled when Google does not say it (seconds).
fn intervalo_poll_s() -> u64 {
    crate::effective_config::u64_de("movil.drive_intervalo_poll_s", 5)
}

/// How many seconds are added to the poll interval when Google says "slow down".
fn slow_down_incremento_s() -> u64 {
    crate::effective_config::u64_de("movil.drive_slow_down_incremento_s", 5)
}

/// How many characters of a raw answer are shown in the report.
fn cuerpo_max_chars() -> usize {
    crate::effective_config::u64_de("movil.drive_cuerpo_max_chars", 240) as usize
}

/// The size of the chunk of the upload to Drive (bytes).
fn chunk_bytes() -> u64 {
    crate::effective_config::u64_de("movil.drive_chunk_bytes", 8 * 1024 * 1024)
}

/// The size of the folder where the big file is looked for.
fn carpeta_media() -> String {
    crate::effective_config::string_de("movil.drive_carpeta_media", "/data/media/0")
}

/// HTTP agent with limited times (no infinite waits).
///
/// MEASURED: `drive_native::agent()` tiene un timeout global de 900 s (pensado
/// to upload 1 GB files); here OAuth requests have to fail
/// rápido, así que el agente es propio (igual que el de `google_auth`).
fn agente() -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_global_s())))
        .timeout_connect(Some(Duration::from_secs(timeout_conexion_s())))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

/// Respuesta cruda de un POST a oauth2.
struct Respuesta {
    status: u16,
    cuerpo: String,
    json: Option<Value>,
}

/// `POST` de formulario (el formato que espera Google).
///
/// MEASURED (2026-11-30): RED error is said with the text **LITERAL** of the
/// cliente HTTP (`dns error: ...`, `Connection refused (os error 111)`, ...):
/// Swallowing the answer leaves the boss with a "failed" without knowing why.
fn post_form(url: &str, campos: &[(&str, &str)], contexto: &str) -> Result<Respuesta, Error> {
    let mut cuerpo = String::new();
    for (k, v) in campos {
        if !cuerpo.is_empty() {
            cuerpo.push('&');
        }
        cuerpo.push_str(&urlencode(k));
        cuerpo.push('=');
        cuerpo.push_str(&urlencode(v));
    }
    let resp = agente()
        .post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(cuerpo.as_bytes())
        .map_err(|e| Error::nuevo(Motivo::Red, format!("{} (fallo de RED): {}", contexto, e)))?;
    let status = resp.status().as_u16();
    let bytes = resp.into_body().read_to_vec().unwrap_or_default();
    let cuerpo = String::from_utf8_lossy(&bytes).to_string();
    let json = serde_json::from_str::<Value>(&cuerpo).ok();
    Ok(Respuesta {
        status,
        cuerpo,
        json,
    })
}

/// If Google's response brings an OAuth error, it returns it as is.
fn err_oauth(j: &Value) -> Option<(String, String)> {
    let e = j.get("error").and_then(|x| x.as_str()).unwrap_or("");
    if e.is_empty() {
        None
    } else {
        let d = j
            .get("error_description")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        Some((e.to_string(), d.to_string()))
    }
}

// ===========================================================================
// Los dos flujos
// ===========================================================================

/// Flujo de device code (sólo clientes de escritorio/TV).
///
/// MEASURED (2026-11-30): with our WEB client this answers
/// `invalid_client` ("Invalid client type.") ⇒ el llamante cae al modo
/// `Pega`.
fn flujo_dispositivo(
    opts: &Opciones,
    client_id: &str,
    salida: &mut dyn Write,
) -> Result<String, Error> {
    let r = post_form(
        &opts.endpoints.device,
        &[("client_id", client_id), ("scope", &opts.scope)],
        "no se pudo pedir el device code",
    )?;
    let j = match &r.json {
        Some(j) => j.clone(),
        None => {
            return Err(Error::nuevo(
                Motivo::Red,
                format!(
                    "no se pudo pedir el device code.  Respuesta cruda (HTTP {}): {}",
                    r.status,
                    cuerpo_seguro(&r.cuerpo, cuerpo_max_chars())
                ),
            ))
        }
    };
    if let Some((e, d)) = err_oauth(&j) {
        return Err(Error::nuevo(
            Motivo::DispositivoNoSoportado,
            format!(
                "el flujo de device code NO sirve con este cliente: {} ({})",
                e, d
            ),
        ));
    }
    let dc = j
        .get("device_code")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let uc = j
        .get("user_code")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let url = j
        .get("verification_url")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let exp = j
        .get("expires_in")
        .and_then(|x| x.as_u64())
        .unwrap_or_else(expires_in_s);
    let mut int = j
        .get("interval")
        .and_then(|x| x.as_u64())
        .unwrap_or_else(intervalo_poll_s)
        .max(1);
    if dc.is_empty() {
        return Err(Error::nuevo(
            Motivo::OAuth,
            "Google no devolvió device_code".to_string(),
        ));
    }

    linea!(
        salida,
        "\n1) abre esta URL en el navegador (con la cuenta que quieras usar para Drive):\n   {}",
        url
    );
    linea!(salida, "2) teclea este código cuando te lo pida: {}\n", uc);
    linea!(salida, "esperando la aprobación (máximo {} s)...", exp);

    let limite = exp / int;
    for _ in 0..limite {
        let r = post_form(
            &opts.endpoints.token,
            &[
                ("client_id", client_id),
                ("device_code", &dc),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
            "no se pudo pedir el token",
        )?;
        let j = match &r.json {
            Some(j) => j.clone(),
            None => {
                return Err(Error::nuevo(
                    Motivo::Red,
                    format!(
                        "no se pudo pedir el token.  Respuesta cruda (HTTP {}): {}",
                        r.status,
                        cuerpo_seguro(&r.cuerpo, cuerpo_max_chars())
                    ),
                ))
            }
        };
        match err_oauth(&j) {
            None => {
                let rt = j
                    .get("refresh_token")
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                if !rt.is_empty() {
                    return Ok(rt.to_string());
                }
                return Err(Error::nuevo(
                    Motivo::TokenInvalido,
                    format!(
                        "respuesta sin refresh_token: {}",
                        cuerpo_seguro(&r.cuerpo, cuerpo_max_chars())
                    ),
                ));
            }
            Some((e, d)) => match e.as_str() {
                "authorization_pending" => {}
                "slow_down" => int += slow_down_incremento_s(),
                "access_denied" => {
                    return Err(Error::nuevo(
                        Motivo::OAuth,
                        "el jefe ha denegado el acceso".to_string(),
                    ))
                }
                "expired_token" => {
                    return Err(Error::nuevo(
                        Motivo::OAuth,
                        "el código ha caducado antes de aprobarse".to_string(),
                    ))
                }
                _ => {
                    return Err(Error::nuevo(
                        Motivo::OAuth,
                        format!("fallo del flujo: {} ({})", e, d),
                    ))
                }
            },
        }
        std::thread::sleep(Duration::from_secs(int));
    }
    Err(Error::nuevo(
        Motivo::OAuth,
        "se agotó el tiempo del código de autorización".to_string(),
    ))
}

/// Una URL de autorización con su `redirect_uri`, su `state` y su
/// verificador PKCE.
struct Candidata {
    redirect: String,
    url: String,
    verifier: String,
    state: String,
}

/// What the boss hit.
struct Entrada {
    code: String,
    state: Option<String>,
    redirect: Option<String>,
}

/// Analyze what is pasted: it can be the stripped code or the entire URL.
fn analizar_entrada(pegado: &str) -> Entrada {
    let s = pegado.trim();
    let code = match valor_param(s, "code") {
        Some(c) if !c.is_empty() => c,
        _ => s.to_string(),
    };
    Entrada {
        code,
        state: valor_param(s, "state").filter(|x| !x.is_empty()),
        redirect: deducir_redirect(s),
    }
}

/// Construye las candidatas de `redirect_uri` (la del jefe primero).
fn construir_candidatas(
    opts: &Opciones,
    client_id: &str,
    client_secret: &str,
) -> Result<Vec<Candidata>, Error> {
    let mut redirects: Vec<String> = Vec::new();
    if let Some(r) = &opts.redirect_uri {
        let r = r.trim();
        if !r.is_empty() {
            redirects.push(r.to_string());
        }
    }
    for r in REDIRECT_CANDIDATAS.iter() {
        if !redirects.iter().any(|x| x == r) {
            redirects.push(r.to_string());
        }
    }
    let mut out = Vec::with_capacity(redirects.len());
    for r in redirects {
        // REUSE: Authorization URL is constructed by the OAuth client
        // del repo (`google_auth::build_pkce_auth_url`: PKCE S256 + state).
        let (url0, verifier, state) = google_auth::build_pkce_auth_url(
            client_id,
            if client_secret.is_empty() {
                None
            } else {
                Some(client_secret)
            },
            &opts.endpoints.auth,
            &opts.endpoints.token,
            &r,
            &[opts.scope.as_str()],
        )
        .map_err(|e| {
            Error::nuevo(
                Motivo::OAuth,
                format!("no se pudo construir la URL de autorización: {}", e),
            )
        })?;
        // `access_type=offline` y `prompt=consent` los pone ya el constructor
        // de la URL (`google_auth::build_pkce_auth_url`, MEASURED 2026-12-07:
        // sin ellos Google no renueva el refresh token).  `ordenar_url` los
        // leave at the end, without duplicating.
        let url = url0;
        out.push(Candidata {
            redirect: r,
            url: ordenar_url(&url),
            verifier,
            state,
        });
    }
    Ok(out)
}

/// Leave the authorization URL with the same **parameter order** as the
/// script de shell (`?client_id=...&response_type=code&scope=...`).
///
/// It's not cosmetic: the shell bank counts URLs by searching
/// `accounts.google.com/o/oauth2/auth?client_id=`; y de paso el `client_id`
/// (which is not a secret) is read at a glance.
fn ordenar_url(url: &str) -> String {
    let Ok(mut u) = url::Url::parse(url) else {
        return url.to_string();
    };
    let mut q: Vec<(String, String)> = u
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    // The parameters that we add always go at the end.
    for extra in ["access_type", "prompt"] {
        q.retain(|(k, _)| k != extra);
    }
    q.sort_by_key(|(k, _)| if k == "client_id" { 0 } else { 1 });
    let extras: Vec<(String, String)> = vec![
        ("access_type".to_string(), "offline".to_string()),
        ("prompt".to_string(), "consent".to_string()),
    ];
    u.set_query(None);
    {
        let mut pairs = u.query_pairs_mut();
        for (k, v) in q.iter().chain(extras.iter()) {
            pairs.append_pair(k, v);
        }
    }
    u.to_string()
}

/// Qué parejas (`redirect_uri`, verificador PKCE) se prueban al intercambiar.
fn pares_a_probar(cands: &[Candidata], entrada: &Entrada) -> Vec<(String, String)> {
    // 1) el `state` que devuelve Google identifica al candidato exacto.
    if let Some(estado) = &entrada.state {
        if let Some(c) = cands.iter().find(|c| &c.state == estado) {
            let redirect = entrada
                .redirect
                .clone()
                .unwrap_or_else(|| c.redirect.clone());
            return vec![(redirect, c.verifier.clone())];
        }
    }
    // 2) el `redirect_uri` deducido de la URL pegada (MEASURED 2026-11-30).
    if let Some(r) = &entrada.redirect {
        if let Some(c) = cands.iter().find(|c| &c.redirect == r) {
            return vec![(c.redirect.clone(), c.verifier.clone())];
        }
        // The pasted URL uses a redirect that is not one of the candidates:
        // it is tested with the first one's verifier.
        if let Some(c) = cands.first() {
            return vec![(r.clone(), c.verifier.clone())];
        }
        return Vec::new();
    }
    // 3) there is only one code: the candidates are tested in order.
    cands
        .iter()
        .map(|c| (c.redirect.clone(), c.verifier.clone()))
        .collect()
}

/// Intercambia el código por un `refresh_token`.
fn intercambiar(
    opts: &Opciones,
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect: &str,
    verifier: &str,
) -> Result<String, Error> {
    let mut campos: Vec<(&str, &str)> = vec![
        ("code", code),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect),
        ("client_id", client_id),
    ];
    if !client_secret.is_empty() {
        campos.push(("client_secret", client_secret));
    }
    campos.push(("code_verifier", verifier));
    let r = post_form(&opts.endpoints.token, &campos, "no se pudo pedir el token")?;
    let j = match &r.json {
        Some(j) => j.clone(),
        None => {
            // If it is not JSON, the NETWORK failed: the response is shown
            // LITERAL instead of a "did not return refresh_token" which lies.
            return Err(Error::nuevo(
                Motivo::Red,
                format!(
                    "Google no devolvió refresh_token.  Respuesta cruda (HTTP {}): {}\n  \
                     (si eso no es JSON, falló la RED: no hay salida a internet, o\n   \
                     Google no responde)",
                    r.status,
                    cuerpo_seguro(&r.cuerpo, cuerpo_max_chars())
                ),
            ));
        }
    };
    if let Some((e, d)) = err_oauth(&j) {
        let mut msg = format!("el intercambio falló: {} ({})", e, d);
        if e == "redirect_uri_mismatch" {
            msg.push_str(
                "\n  => ese redirect_uri NO está autorizado en el cliente OAuth.\n     \
                 Mira los \"URIs de redirección autorizados\" del cliente en la consola\n     \
                 de Google Cloud y pásalo con --redirect-uri=...",
            );
            return Err(Error::nuevo(Motivo::RedirMismatch, msg));
        }
        return Err(Error::nuevo(Motivo::OAuth, msg));
    }
    let rt = j
        .get("refresh_token")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    if rt.is_empty() {
        return Err(Error::nuevo(
            Motivo::TokenInvalido,
            format!(
                "Google no devolvió refresh_token.  Respuesta cruda (HTTP {}): {}",
                r.status,
                cuerpo_seguro(&r.cuerpo, cuerpo_max_chars())
            ),
        ));
    }
    Ok(rt.to_string())
}

/// "Paste" flow: The boss approves in the browser and pastes the code (or URL).
fn flujo_pega(
    opts: &Opciones,
    client_id: &str,
    client_secret: &str,
    entrada: Option<&str>,
    salida: &mut dyn Write,
) -> Result<String, Error> {
    let cands = construir_candidatas(opts, client_id, client_secret)?;
    linea!(
        salida,
        "\nAbre ESTA URL en el navegador y aprueba el acceso:\n"
    );
    for (i, c) in cands.iter().enumerate() {
        linea!(salida, "  {}) {}", i + 1, c.url);
    }
    linea!(
        salida,
        "\n(la 1ª es la que se usa por defecto; si Google dice \"redirect_uri_mismatch\",\n \
         prueba la siguiente: son las que se autorizan normalmente)"
    );
    linea!(
        salida,
        "\ntras aprobar, COPIA el código de la barra de direcciones (o la URL\nentera) y pégalo aquí:\n"
    );
    linea!(salida, "código (pégalo aquí): ");

    let pegado = entrada.unwrap_or("").trim();
    if pegado.is_empty() {
        return Err(Error::nuevo(
            Motivo::EntradaVacia,
            "no se pegó nada".to_string(),
        ));
    }
    let e = analizar_entrada(pegado);
    if e.code.is_empty() {
        return Err(Error::nuevo(
            Motivo::EntradaVacia,
            "no se pudo sacar el código".to_string(),
        ));
    }
    if let Some(r) = &e.redirect {
        let por_defecto = cands
            .first()
            .map(|c| c.redirect.clone())
            .unwrap_or_default();
        if &por_defecto != r {
            linea!(salida, "  (uso el redirect_uri de lo que pegaste: {})", r);
        }
    }

    let pares = pares_a_probar(&cands, &e);
    let mut ultimo: Option<Error> = None;
    for (redirect, verifier) in pares {
        match intercambiar(
            opts,
            client_id,
            client_secret,
            &e.code,
            &redirect,
            &verifier,
        ) {
            Ok(rt) => return Ok(rt),
            Err(err) => {
                // A network or client error is not retried with another
                // candidate: it is said as is.
                if err.motivo == Motivo::Red || err.motivo == Motivo::DispositivoNoSoportado {
                    return Err(err);
                }
                ultimo = Some(err);
            }
        }
    }
    Err(ultimo.unwrap_or_else(|| {
        Error::nuevo(
            Motivo::OAuth,
            "el intercambio falló: sin respuesta".to_string(),
        )
    }))
}

// ===========================================================================
// Verificar, escribir y comprobar
// ===========================================================================

/// Check the **new** `refresh_token` before touching the file.
///
/// MEASURED (2026-11-30): If written first and checked later, a
/// `refresh_token` MUERTO deja el móvil peor que antes (el fichero bueno, con
/// the old token that at least worked is lost).
fn verificar_refresh(
    opts: &Opciones,
    client_id: &str,
    client_secret: &str,
    refresh: &str,
) -> Result<String, Error> {
    let mut campos: Vec<(&str, &str)> = vec![
        ("client_id", client_id),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh),
    ];
    if !client_secret.is_empty() {
        campos.push(("client_secret", client_secret));
    }
    let r = post_form(
        &opts.endpoints.token,
        &campos,
        "no se pudo comprobar el token nuevo",
    )?;
    let j = match &r.json {
        Some(j) => j.clone(),
        None => {
            return Err(Error::nuevo(
                Motivo::TokenInvalido,
                format!(
                    "el refresh_token NUEVO no sirve.  Respuesta cruda (HTTP {}): {}",
                    r.status,
                    cuerpo_seguro(&r.cuerpo, cuerpo_max_chars())
                ),
            ))
        }
    };
    if let Some((e, d)) = err_oauth(&j) {
        return Err(Error::nuevo(
            Motivo::TokenInvalido,
            format!("el refresh_token NUEVO no sirve: {} ({})", e, d),
        ));
    }
    let at = j.get("access_token").and_then(|x| x.as_str()).unwrap_or("");
    if at.is_empty() {
        return Err(Error::nuevo(
            Motivo::TokenInvalido,
            format!(
                "el refresh_token NUEVO no sirve.  Respuesta cruda (HTTP {}): {}",
                r.status,
                cuerpo_seguro(&r.cuerpo, cuerpo_max_chars())
            ),
        ));
    }
    Ok(at.to_string())
}

/// Write the new credential (0600, atomically).
///
/// REUSE: `util_fs::write_atomic` is the **only** canonical way to
/// escribir estado en este repo (temporal + `fsync` + `rename` + modo): si
/// the process is cut in half, the old file (with the dead token)
/// sigue intacto.
fn escribir_credencial(
    cred: &Path,
    original: &Value,
    client_id: &str,
    client_secret: &str,
    refresh: &str,
    bonito: bool,
) -> Result<u64, Error> {
    let mut m: Map<String, Value> = match original {
        Value::Object(o) => o.clone(),
        _ => Map::new(),
    };
    m.insert("type".to_string(), json!("authorized_user"));
    m.insert("client_id".to_string(), json!(client_id));
    if client_secret.is_empty() {
        m.remove("client_secret");
    } else {
        m.insert("client_secret".to_string(), json!(client_secret));
    }
    m.insert("refresh_token".to_string(), json!(refresh));
    m.insert("universe_domain".to_string(), json!("googleapis.com"));
    // MEASURED (2026-11-30): the REAL file is pretty-printed.  If
    // reescribe en compacto, otro lector que busque `"clave": "valor"` deja
    // to find the keys: the format of the original is preserved.
    let doc = Value::Object(m);
    let bytes = if bonito {
        serde_json::to_vec_pretty(&doc)
    } else {
        serde_json::to_vec(&doc)
    }
    .map_err(|e| {
        Error::nuevo(
            Motivo::Io,
            format!("no se pudo preparar la credencial: {}", e),
        )
    })?;
    util_fs::write_atomic(cred, &bytes, 0o600).map_err(|e| {
        Error::nuevo(
            Motivo::Io,
            format!("no se pudo escribir la credencial: {}", e),
        )
    })?;
    Ok(bytes.len() as u64)
}

/// Check that Drive is responding (without printing the token).
fn comprobar_drive(opts: &Opciones, access: &str) -> Result<usize, Error> {
    let url = format!(
        "{}?fields=files(id,name)&pageSize=5",
        opts.endpoints.drive_files
    );
    let resp = agente()
        .get(&url)
        .header("Authorization", format!("Bearer {}", access))
        .call()
        .map_err(|e| {
            Error::nuevo(
                Motivo::Red,
                format!("no se pudo comprobar Drive (fallo de RED): {}", e),
            )
        })?;
    let st = resp.status().as_u16();
    let body = resp.into_body().read_to_vec().unwrap_or_default();
    if st != 200 {
        return Err(Error::nuevo(
            Motivo::Red,
            format!(
                "Drive devolvió {}: {}",
                st,
                recorte(&String::from_utf8_lossy(&body), 200)
            ),
        ));
    }
    let j: Value = serde_json::from_slice(&body).map_err(|e| {
        Error::nuevo(
            Motivo::Io,
            format!("la respuesta de Drive no es JSON: {}", e),
        )
    })?;
    Ok(j.get("files")
        .and_then(|f| f.as_array())
        .map(|a| a.len())
        .unwrap_or(0))
}

// ===========================================================================
// LA renovación
// ===========================================================================

/// Renew the Drive token and enter the new credential (0600).
///
/// `entrada` es lo que el jefe pega (el código o la URL entera); `None` en
/// el modo `Dispositivo`.
pub fn renovar(
    opts: &Opciones,
    entrada: Option<&str>,
    salida: &mut dyn Write,
) -> Result<Resultado, Error> {
    let cred = localizar(opts)?;
    let (client_id, client_secret, original, raw) = leer_cliente(&cred, opts)?;

    linea!(salida, "== renovar el token de Drive ==");
    linea!(salida, "credencial: {}", cred.display());
    let cid = client_id.chars().collect::<Vec<_>>();
    let n = cid.len();
    let ini: String = cid.iter().take(10).collect();
    let fin: String = cid.iter().skip(n.saturating_sub(8)).collect();
    linea!(salida, "cliente:    {}...{} (client_id)", ini, fin);
    linea!(salida, "scope:      {}", opts.scope);

    // --- 3) EL FLUJO --------------------------------------------------------
    let refresh = match opts.modo {
        Modo::Dispositivo => match flujo_dispositivo(opts, &client_id, salida) {
            Ok(rt) => rt,
            Err(e) if e.motivo == Motivo::DispositivoNoSoportado => {
                // MEASURED (2026-11-30): with the WEB client of this project the
                // flujo de device code responde `invalid_client` ("Invalid
                // client type") => se cae al modo `pega`, que sí funciona.
                linea!(
                    salida,
                    "\n-> cambio al modo \"pega\" (el cliente OAuth es de tipo WEB)\n"
                );
                // MEASURED (2026-12-01): the reason was written in the log of the
                // daemon, but NOT in the exit that the boss sees: he saw the
                // change without knowing why.
                linea!(salida, "   motivo: {}", e.msg);
                flujo_pega(opts, &client_id, &client_secret, entrada, salida)?
            }
            Err(e) => return Err(e),
        },
        Modo::Pega => flujo_pega(opts, &client_id, &client_secret, entrada, salida)?,
    };

    // --- 4) CHECK THE NEW TOKEN (BEFORE touching the file) -----------
    linea!(salida, "\n-- comprobando el token nuevo --");
    let access = match verificar_refresh(opts, &client_id, &client_secret, &refresh) {
        Ok(a) => a,
        Err(e) => {
            return Err(Error::nuevo(
                e.motivo,
                format!(
                    "{}\n  el fichero de credenciales NO se ha tocado (sigue el viejo)",
                    e.msg
                ),
            ))
        }
    };
    linea!(salida, "  token de acceso: OK (huella {})", huella(&access));

    // --- 5) WRITE THE CREDENTIAL (0600, in the same place) ---------------
    let tam = escribir_credencial(
        &cred,
        &original,
        &client_id,
        &client_secret,
        &refresh,
        raw.contains('\n'),
    )?;
    linea!(
        salida,
        "\ncredencial escrita: {} (0600, {} B)",
        cred.display(),
        tam
    );

    // --- 5.b) NOTICE: if there is ANOTHER credential on another site ------------------
    let mut avisos = Vec::new();
    let cands = lista_candidatas(opts);
    let otras: Vec<&PathBuf> = cands
        .iter()
        .filter(|c| **c != cred && c.is_file())
        .collect();
    if !otras.is_empty() {
        linea!(
            salida,
            "\nATENCIÓN: hay credenciales de Drive en OTRO sitio (con el token viejo):"
        );
        for o in &otras {
            linea!(salida, "  {}", o.display());
            avisos.push(format!("hay otra credencial en {}", o.display()));
        }
        linea!(salida, "  Si el daemon lee esa, dime cuál y la renuevo:");
    }

    // --- 6) VERIFY WHICH DRIVE RESPONDS (without printing the token) -----------
    let ficheros = match comprobar_drive(opts, &access) {
        Ok(n) => n,
        Err(e) => {
            linea!(salida, "  Drive responde: ? ({})", e.msg);
            avisos.push(e.msg);
            0
        }
    };
    linea!(
        salida,
        "  Drive responde: {} fichero(s) en las primeras 5 posiciones",
        ficheros
    );
    linea!(
        salida,
        "\nLISTO: el móvil vuelve a poder publicar en Drive."
    );
    linea!(
        salida,
        "  el daemon NO necesita reinicio: al refreshing (o tras un 401) relee\n  \
         este mismo fichero y ya usa el token nuevo."
    );

    Ok(Resultado {
        credencial: cred,
        huella_token: huella(&access),
        ficheros_drive: ficheros,
        avisos,
    })
}

// ===========================================================================
// CLI
// ===========================================================================

/// Subcomandos de la CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    /// Renew the credential (default).
    Renovar,
    /// Aceptación F1: subida a Drive en streaming + verificación.
    Aceptacion,
    /// Ayuda.
    Ayuda,
}

/// Ejecuta la CLI con la entrada pegada (`None` = leer de la entrada
/// estándar).
///
/// Returns the exit code (0 = all good).
pub fn ejecutar(
    args: &[String],
    entrada: Option<&str>,
    salida: &mut dyn Write,
    errores: &mut dyn Write,
) -> i32 {
    ejecutar_con(Opciones::default(), args, entrada, salida, errores)
}

/// Igual que [`ejecutar`] pero con unas **opciones base** (las de la CLI las
/// step).  The tests use them to point to a fake server.
pub fn ejecutar_con(
    base: Opciones,
    args: &[String],
    entrada: Option<&str>,
    salida: &mut dyn Write,
    errores: &mut dyn Write,
) -> i32 {
    let (sub, opts, code_fichero, ayuda) = match parse_args(args, base) {
        Ok(v) => v,
        Err(e) => {
            let _ = writeln!(errores, "ERROR: {}", e.msg);
            return 2;
        }
    };
    if ayuda || sub == Sub::Ayuda {
        let _ = escribir_ayuda(salida);
        return 0;
    }
    match sub {
        Sub::Renovar => {
            let pegado: Option<String> = match (&code_fichero, entrada) {
                (Some(p), _) => match std::fs::read_to_string(p) {
                    Ok(s) => Some(s),
                    Err(e) => {
                        let _ = writeln!(errores, "ERROR: no se pudo leer {}: {}", p, e);
                        return 1;
                    }
                },
                (None, Some(e)) => Some(e.to_string()),
                (None, None) => {
                    let mut s = String::new();
                    match std::io::BufRead::read_line(&mut std::io::stdin().lock(), &mut s) {
                        Ok(_) => Some(s),
                        Err(_) => None,
                    }
                }
            };
            match renovar(&opts, pegado.as_deref(), salida) {
                Ok(_) => 0,
                Err(e) => {
                    let _ = writeln!(errores, "ERROR: {}", e.msg);
                    1
                }
            }
        }
        Sub::Aceptacion => {
            let aopts = AceptacionOpciones {
                fuente: opts.fuente.clone(),
                carpeta: opts.carpeta.clone().unwrap_or_default(),
                chunk: chunk_bytes(),
                state_dir: opts.state_dir.clone(),
                buscar_en: vec![PathBuf::from(carpeta_media())],
            };
            match aceptacion_f1(&aopts, salida) {
                Ok(r) => {
                    if r.ok {
                        0
                    } else {
                        7
                    }
                }
                Err(e) => {
                    let _ = writeln!(errores, "FALLO: {}", e.msg);
                    1
                }
            }
        }
        Sub::Ayuda => 0,
    }
}

/// Entry point de la CLI (lee la entrada estándar).
pub fn main_cli(args: &[String]) -> i32 {
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    ejecutar(args, None, &mut out, &mut err)
}

fn escribir_ayuda(salida: &mut dyn Write) -> std::io::Result<()> {
    writeln!(
        salida,
        "renovar-drive (nativo) — renueva el token de Google Drive en el móvil"
    )?;
    writeln!(salida)?;
    writeln!(
        salida,
        "Uso: md-drive-renovar [renovar|aceptacion] [opciones]"
    )?;
    writeln!(salida)?;
    writeln!(salida, "Opciones:")?;
    writeln!(
        salida,
        "  --cred=FICHERO      dónde está (y queda) la credencial"
    )?;
    writeln!(
        salida,
        "  --client-id=ID      cliente OAuth (si no, se lee del fichero)"
    )?;
    writeln!(
        salida,
        "  --client-secret-fichero=F   el secreto, de un fichero 0600"
    )?;
    writeln!(
        salida,
        "  --scope=SCOPE       por defecto: {}",
        SCOPE_POR_DEFECTO
    )?;
    writeln!(
        salida,
        "  --modo=MODO         `pega` (por defecto) o `dispositivo`"
    )?;
    writeln!(
        salida,
        "  --redirect-uri=URI  URI de redirección (se prueba la primera)"
    )?;
    writeln!(
        salida,
        "  --code-fichero=F    el código pegado, en un fichero (nunca en argv)"
    )?;
    writeln!(salida, "  --ayuda")?;
    writeln!(salida)?;
    writeln!(
        salida,
        "El `client_secret` NUNCA va en la línea de comandos (quedaría en /proc/*/cmdline)."
    )?;
    Ok(())
}

/// Parse CLI arguments (based on base options).
fn parse_args(
    args: &[String],
    base: Opciones,
) -> Result<(Sub, Opciones, Option<String>, bool), Error> {
    let mut opts = base;
    let mut sub = Sub::Renovar;
    let mut code_fichero: Option<String> = None;
    let mut ayuda = false;
    let mut i = 0;
    if let Some(primero) = args.first() {
        match primero.as_str() {
            "renovar" => {
                sub = Sub::Renovar;
                i = 1;
            }
            "aceptacion" => {
                sub = Sub::Aceptacion;
                i = 1;
            }
            "ayuda" | "--ayuda" | "-h" => {
                sub = Sub::Ayuda;
                ayuda = true;
                i = 1;
            }
            _ => {}
        }
    }
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--ayuda" | "-h" => ayuda = true,
            _ => {
                if let Some(v) = a.strip_prefix("--cred=") {
                    opts.cred = Some(PathBuf::from(v));
                } else if let Some(v) = a.strip_prefix("--client-id=") {
                    opts.client_id = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--client-secret-fichero=") {
                    let s = std::fs::read_to_string(v).map_err(|e| {
                        Error::nuevo(
                            Motivo::CredencialInexistente,
                            format!("no se pudo leer el secreto de {}: {}", v, e),
                        )
                    })?;
                    opts.client_secret = Some(s.trim().to_string());
                } else if let Some(v) = a.strip_prefix("--scope=") {
                    opts.scope = v.to_string();
                } else if let Some(v) = a.strip_prefix("--modo=") {
                    opts.modo = match v {
                        "pega" => Modo::Pega,
                        "dispositivo" => Modo::Dispositivo,
                        otro => {
                            return Err(Error::nuevo(
                                Motivo::Io,
                                format!("modo desconocido: {} (usa 'pega' o 'dispositivo')", otro),
                            ))
                        }
                    };
                } else if let Some(v) = a.strip_prefix("--redirect-uri=") {
                    opts.redirect_uri = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--code-fichero=") {
                    code_fichero = Some(v.to_string());
                } else if let Some(v) = a.strip_prefix("--fuente=") {
                    opts.fuente = Some(PathBuf::from(v));
                } else if let Some(v) = a.strip_prefix("--carpeta=") {
                    opts.carpeta = Some(v.to_string());
                } else {
                    return Err(Error::nuevo(
                        Motivo::Io,
                        format!("opción desconocida: {}", a),
                    ));
                }
            }
        }
        i += 1;
    }
    Ok((sub, opts, code_fichero, ayuda))
}

// ===========================================================================
// Aceptación F1 (sustituye a `deploy/drive_stream_acceptance.sh`)
// ===========================================================================

/// Opciones de la aceptación F1.
#[derive(Debug, Clone)]
pub struct AceptacionOpciones {
    /// Source file (if `None`, the largest is searched).
    pub fuente: Option<PathBuf>,
    /// Carpeta de destino en Drive (id).  Vacía = "Mi Drive".
    pub carpeta: String,
    /// Chunk size (multiple of 256 KiB, as required by Drive).
    pub chunk: u64,
    /// State dir (where the Drive credential comes from).
    pub state_dir: Option<String>,
    /// Where to look for the large file if one is not indicated.
    pub buscar_en: Vec<PathBuf>,
}

impl Default for AceptacionOpciones {
    fn default() -> Self {
        AceptacionOpciones {
            fuente: None,
            carpeta: String::new(),
            chunk: chunk_bytes(),
            state_dir: None,
            buscar_en: vec![PathBuf::from(carpeta_media())],
        }
    }
}

/// Resultado de la aceptación F1.
#[derive(Debug, Clone)]
pub struct AceptacionF1 {
    /// Id of the file in Drive.
    pub fichero: String,
    /// Bytes subidos.
    pub bytes: u64,
    /// SHA-256 del origen.
    pub sha_origen: String,
    /// SHA-256 de lo que volvió de Drive.
    pub sha_descarga: String,
    /// ¿Coinciden?
    pub ok: bool,
}

/// Acceptance Drive backend (allows you to test logic without
/// tocar la red).
pub trait DriveF1 {
    /// SHA-256 of a file (streaming).
    fn hash(&self, ruta: &Path) -> Result<String, String>;
    /// Crea (o reutiliza) la carpeta de destino.
    fn carpeta(&self, nombre: &str, padre: &str) -> Result<String, String>;
    /// Upload the file in streaming and return (id, bytes).
    fn subir(
        &self,
        ruta: &Path,
        nombre: &str,
        carpeta: &str,
        chunk: u64,
    ) -> Result<(String, u64), String>;
    /// Download the file to `dest` and return (bytes, sha256).
    fn bajar(&self, id: &str, dest: &Path) -> Result<(u64, String), String>;
}

/// The actual backend: the repo's **native** Drive client.
///
/// REUTILIZACIÓN: `drive_native::upload_file` (subida resumible en trozos,
/// never the entire file in memory), `drive_native::download_file`
/// (descarga atómica a `<dest>.part` + `rename`) y `drive_native::sha256_file`
/// (hash en streaming).
pub struct DriveNativo {
    /// State dir (de dónde sale el token).
    pub state_dir: Option<String>,
}

impl DriveF1 for DriveNativo {
    fn hash(&self, ruta: &Path) -> Result<String, String> {
        drive_native::sha256_file(ruta)
    }

    fn carpeta(&self, nombre: &str, padre: &str) -> Result<String, String> {
        drive_native::ensure_folder(nombre, padre, self.state_dir.as_deref())
    }

    fn subir(
        &self,
        ruta: &Path,
        nombre: &str,
        carpeta: &str,
        _chunk: u64,
    ) -> Result<(String, u64), String> {
        // El trozo real lo decide `drive_native` (16 MiB = 64 × 256 KiB, la
        // granularidad que exige Google).
        let target = drive_client::DriveTarget::folder(carpeta);
        let up = drive_native::upload_file(ruta, nombre, &target, self.state_dir.as_deref())?;
        Ok((up.file_id, up.bytes))
    }

    fn bajar(&self, id: &str, dest: &Path) -> Result<(u64, String), String> {
        let n = drive_native::download_file(id, dest, self.state_dir.as_deref())?;
        let sha = drive_native::sha256_file(dest)?;
        Ok((n, sha))
    }
}

/// F1 acceptance with the native Drive client.
pub fn aceptacion_f1(
    opts: &AceptacionOpciones,
    salida: &mut dyn Write,
) -> Result<AceptacionF1, Error> {
    let backend = DriveNativo {
        state_dir: opts.state_dir.clone(),
    };
    aceptacion_f1_con(&backend, opts, salida)
}

/// F1 acceptance (with any backend).
///
/// Acceptance criterion: the SHA-256 of what comes back from Drive is EQUAL to
/// from the origin, and **no** copy of the file remains on the disk.
pub fn aceptacion_f1_con<B: DriveF1>(
    backend: &B,
    opts: &AceptacionOpciones,
    salida: &mut dyn Write,
) -> Result<AceptacionF1, Error> {
    let fuente = match &opts.fuente {
        Some(f) => {
            if !f.is_file() {
                return Err(Error::nuevo(
                    Motivo::Io,
                    format!("no hay fichero de origen en {}", f.display()),
                ));
            }
            f.clone()
        }
        None => {
            let mut mejor: Option<(u64, PathBuf)> = None;
            for d in &opts.buscar_en {
                if let Some((sz, p)) = fichero_grande(d, 1000 * 1024 * 1024) {
                    if mejor.as_ref().map(|(s, _)| sz > *s).unwrap_or(true) {
                        mejor = Some((sz, p));
                    }
                }
            }
            match mejor {
                Some((_, p)) => p,
                None => {
                    return Err(Error::nuevo(
                        Motivo::Io,
                        "no hay fichero >1 GB para probar".to_string(),
                    ))
                }
            }
        }
    };
    let meta = std::fs::metadata(&fuente).map_err(|e| {
        Error::nuevo(
            Motivo::Io,
            format!("no se pudo leer {}: {}", fuente.display(), e),
        )
    })?;
    let tam = meta.len();
    linea!(salida, "== origen: {} ({} bytes)", fuente.display(), tam);

    let sha_origen = backend
        .hash(&fuente)
        .map_err(|e| Error::nuevo(Motivo::Io, format!("no se pudo hashear el origen: {}", e)))?;
    linea!(salida, "   sha256 origen: {}", sha_origen);

    let nombre = fuente
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "aceptacion".to_string());
    let carpeta = backend
        .carpeta("megadaemon-acceptance", &opts.carpeta)
        .map_err(|e| Error::nuevo(Motivo::Io, format!("no se pudo crear la carpeta: {}", e)))?;
    linea!(salida, "== carpeta creada: {}", carpeta);

    let (id, subidos) = backend
        .subir(&fuente, &nombre, &carpeta, opts.chunk)
        .map_err(|e| Error::nuevo(Motivo::Io, format!("no se pudo subir: {}", e)))?;
    linea!(salida, "== fichero en Drive: {} ({} bytes)", id, subidos);

    // The download goes to a temporary and is DELETED: the mobile has no room to
    // one more copy of a 1 GB video.
    let dest = std::env::temp_dir().join(format!("md_aceptacion_{}.bin", std::process::id()));
    let baja = backend.bajar(&id, &dest);
    let _ = std::fs::remove_file(&dest);
    let (bajados, sha_descarga) =
        baja.map_err(|e| Error::nuevo(Motivo::Io, format!("no se pudo descargar: {}", e)))?;
    linea!(salida, "== sha256 descargado: {}", sha_descarga);
    linea!(salida, "== bytes descargados: {}", bajados);

    let ok = sha_origen == sha_descarga && subidos == bajados;
    if ok {
        linea!(
            salida,
            "RESULTADO: OK (sha256 coincide, fichero de {} bytes subido y verificado)",
            tam
        );
    } else {
        linea!(
            salida,
            "RESULTADO: FALLO (sha256 origen {} != descarga {})",
            sha_origen,
            sha_descarga
        );
    }
    Ok(AceptacionF1 {
        fichero: id,
        bytes: tam,
        sha_origen,
        sha_descarga,
        ok,
    })
}

/// El fichero más grande de `dir` que pase de `minimo` bytes.
pub fn fichero_grande(dir: &Path, minimo: u64) -> Option<(u64, PathBuf)> {
    let mut mejor: Option<(u64, PathBuf)> = None;
    let mut pila = vec![dir.to_path_buf()];
    while let Some(d) = pila.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(meta) = e.metadata() else {
                continue;
            };
            if meta.is_dir() {
                pila.push(p);
            } else if meta.is_file() && meta.len() > minimo {
                if mejor.as_ref().map(|(s, _)| meta.len() > *s).unwrap_or(true) {
                    mejor = Some((meta.len(), p));
                }
            }
        }
    }
    mejor
}

// ===========================================================================
// Tests: the 13 shell bank scenarios, one by one, against a
// servidor OAuth de mentira en localhost.
// ===========================================================================
// ===========================================================================
// Drive Credential SELF-REPAIR
// ===========================================================================
//
// MEASURED (2026-11-30): el `refresh_token` de Drive está REVOCADO en los dos
// sides (the mobile one and the `/workspace/md-secrets` one); Google responds
// `invalid_grant` ("Token has been expired or revoked.").  Un "arreglo" a lo
// raw leaves the mobile WORSE than before (half-finished file, mode 644, JSON
// corrupt).  This function:
//
// 1. TEST the credential (without touching anything);
// 2. if the `refresh_token` works -> leave the file as it should be (JSON
// valid, 0600, atomic write) and says "READY";
// 3. if Google says `invalid_grant` -> DO NOT touch the credential (it remains
// INTACT), writes a state file (0600, atomic) with the
// LITERAL diagnosis and fix ("paste" mode), and it says so;
// 4. If the boss pasted an authorization code, RENEW the credential
//      entera (intercambio -> se VERIFICA el token nuevo -> escritura
//      atómica 0600);
//   5. si se cae la RED -> lo dice con el error LITERAL y no toca nada.
//
// IDEMPOTENT: calling her twice doesn't break anything (the second time she sees the credential
// It is already healthy and leaves it the same; if it is still revoked, rewrite the same file
// state with the same content).

/// State in which the credential remains after self-repair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoCredencial {
    /// The `refresh_token` refreshes fine: the credential is healthy.
    Sana,
    /// It did NOT work and has been repaired with an authorization code attached.
    Reparada,
    /// The `refresh_token` is revoked or expired (`invalid_grant`).
    Revocado,
    /// The credential does not include the minimum (`client_id` or `refresh_token`).
    Incompleta,
}

/// What to do when `refresh_token` is revoked ("paste" mode).
pub const INSTRUCCION_PEGA: &str = "\
el refresh_token de Drive está REVOCADO (Google dice invalid_grant): hay que
autorizar de cero con el modo \"pega\".
  1) ejecuta el flujo de renovación en modo \"pega\": imprime las URLs de
     autorización (abre la 1ª en el navegador; si Google dice
     \"redirect_uri_mismatch\", prueba la siguiente);
  2) aprueba el acceso con la cuenta de Google que quieras;
  3) copia el código (o la URL ENTERA) de la barra de direcciones y pégalo;
  4) la credencial se VERIFICA antes de escribirse y se reescribe sola, 0600
     y de forma atómica (nunca a medias).";

/// Self-repair report (NO secrets: just traces).
#[derive(Debug, Clone)]
pub struct Informe {
    /// State in which the credential remains.
    pub estado: EstadoCredencial,
    /// The credential (the one that has been repaired or the one that needs to be renewed).
    pub credencial: PathBuf,
    /// El error LITERAL de la API (p. ej. `invalid_grant: Token has been expired or revoked.`).
    pub error_literal: String,
    /// How to fix it ("paste" mode): text for the boss.
    pub como_arreglar: String,
    /// The trace of the flow (e.g. authorization URLs if a code was pasted).
    pub log: String,
    /// Huella sha16 del `refresh_token` (NUNCA el token).
    pub huella_refresh: String,
    /// Sha16 fingerprint of the credential (after repair).
    pub huella_credencial: String,
    /// `true` if the credential has been (re)written (atomically, 0600).
    pub credencial_escrita: bool,
    /// Fichero de estado escrito (atómicamente, 0600) o `None`.
    pub estado_escrito: Option<PathBuf>,
    /// Lo que ve el daemon (`drive_native::status`): sin secretos.
    pub estado_daemon: Value,
    /// Avisos.
    pub avisos: Vec<String>,
}

/// Configuring self-heal.
pub struct ConfigAutorreparacion {
    /// La credencial a reparar.  Si no se pone, la resuelve `google_auth`
    /// (variable de entorno > state dir > ruta canónica del móvil).
    pub credencial: Option<PathBuf>,
    /// State dir del daemon (lo usan `google_auth` y `drive_native`).
    pub state_dir: Option<String>,
    /// Endpoints OAuth (los de Google; los tests apuntan a `localhost`).
    pub endpoints: Endpoints,
    /// Scope de las URLs de autorización.
    pub scope: String,
    /// What the boss pastes (the code or the entire URL).  If it comes and the token
    /// is revoked, self-repair RENEWS the credential altogether.
    pub entrada: Option<String>,
    /// How to test the saved `refresh_token`.
    ///
    /// Default: `google_auth::refresh_from_file` (the OAuth client of the
    /// repo; NOT reimplemented here).  The tests inject their own because the
    /// Google endpoint is a constant and cannot be pointed to a
    /// servidor de mentira.
    pub probar_refresh: Option<Arc<dyn Fn(&Path) -> Result<String, String>>>,
    /// Where the status file (diagnosis) is written.
    /// Por defecto, junto a la credencial: `<credencial>.estado.json`.
    pub fichero_estado: Option<PathBuf>,
}

impl Default for ConfigAutorreparacion {
    fn default() -> Self {
        ConfigAutorreparacion {
            credencial: None,
            state_dir: None,
            endpoints: Endpoints::default(),
            scope: SCOPE_POR_DEFECTO.to_string(),
            entrada: None,
            probar_refresh: None,
            fichero_estado: None,
        }
    }
}

/// Prueba el `refresh_token` guardado con el cliente OAuth DEL REPO.
///
/// REUSE: `google_auth::refresh_from_file` (the same one used by
/// daemon).  The OAuth client is NOT reimplemented here.
fn refresh_por_defecto(path: &Path) -> Result<String, String> {
    let t = google_auth::refresh_from_file(path)?;
    Ok(t.access_token)
}

/// Is the file already in 0600 mode?
#[cfg(unix)]
fn ya_es_0600(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o777 == 0o600)
        .unwrap_or(false)
}

/// Is the file already in 0600 mode?  (on permissionless platforms: it is assumed
/// yes, so as not to rewrite for pleasure).
#[cfg(not(unix))]
fn ya_es_0600(_path: &Path) -> bool {
    true
}

/// Value of a JSON key (text) within other text.
fn valor_json_str(texto: &str, clave: &str) -> Option<String> {
    let patron = format!("\"{}\"", clave);
    let i = texto.find(&patron)? + patron.len();
    let resto = texto[i..].trim_start();
    let resto = resto.strip_prefix(':')?.trim_start();
    let resto = resto.strip_prefix('"')?;
    let fin = resto.find('"')?;
    Some(resto[..fin].to_string())
}

/// Remove the OAuth error (and its description) from the error message.
///
/// The message brings the RAW body of Google's response, so the
/// error sale LITERAL (`invalid_grant`, `Token has been expired or revoked.`).
fn extraer_error_oauth(msg: &str) -> Option<(String, String)> {
    let e = valor_json_str(msg, "error")?;
    let d = valor_json_str(msg, "error_description").unwrap_or_default();
    Some((e, d))
}

/// Leave the credential as it should be (valid JSON, 0600) WITHOUT touching the
/// `refresh_token`.
///
/// Returns `true` if you typed something (if it was already fine, it doesn't touch anything:
/// that's what makes the call idempotent).
fn sanear_credencial(
    cred: &Path,
    raw: &str,
    v: &Value,
    client_id: &str,
    client_secret: &str,
    refresh: &str,
    bonito: bool,
) -> Result<bool, String> {
    let tipo_ok = v.get("type").and_then(|x| x.as_str()).unwrap_or("") == "authorized_user";
    let secreto_ok = client_secret.is_empty() || v.get("client_secret").is_some();
    let falta = !tipo_ok || !secreto_ok;
    let modo_ok = ya_es_0600(cred);
    if !falta && modo_ok {
        return Ok(false);
    }
    if falta {
        // It is rewritten normalized (preserving the format of the original).
        escribir_credencial(cred, v, client_id, client_secret, refresh, bonito)
            .map_err(|e| e.msg)?;
    } else {
        // Only the mode is wrong: the SAME bytes, 0600, are rewritten.
        util_fs::write_atomic(cred, raw.as_bytes(), 0o600)
            .map_err(|e| format!("no se pudo arreglar el modo de {}: {}", cred.display(), e))?;
    }
    Ok(true)
}

/// Write the status file (diagnosis) in ATOMIC form and 0600.
///
/// It does not contain any secrets: only the fingerprint of the `refresh_token` and the
/// error literal de la API.
fn escribir_estado(path: &Path, informe: &Informe) -> Result<(), String> {
    let estado = match informe.estado {
        EstadoCredencial::Sana => "sana",
        EstadoCredencial::Reparada => "reparada",
        EstadoCredencial::Revocado => "revocado",
        EstadoCredencial::Incompleta => "incompleta",
    };
    let doc = json!({
        "estado": estado,
        "error_literal": informe.error_literal,
        "como_arreglar": informe.como_arreglar,
        "credencial": informe.credencial.display().to_string(),
        "huella_refresh": informe.huella_refresh,
        "huella_credencial": informe.huella_credencial,
        "fecha": google_auth::now_secs(),
    });
    let bytes = serde_json::to_vec_pretty(&doc)
        .map_err(|e| format!("no se pudo preparar el estado: {}", e))?;
    util_fs::write_atomic(path, &bytes, 0o600)
        .map_err(|e| format!("no se pudo escribir el estado {}: {}", path.display(), e))
}

/// Report an incomplete credential (missing `client_id` or `refresh_token`).
fn informe_incompleta(
    cred: &Path,
    fichero_estado: &Path,
    error_literal: &str,
    huella_refresh: &str,
    state_dir: Option<&str>,
) -> Result<Informe, String> {
    let mut informe = Informe {
        estado: EstadoCredencial::Incompleta,
        credencial: cred.to_path_buf(),
        error_literal: error_literal.to_string(),
        como_arreglar: INSTRUCCION_PEGA.to_string(),
        log: String::new(),
        huella_refresh: huella_refresh.to_string(),
        huella_credencial: google_auth::credentials_fingerprint(cred),
        credencial_escrita: false,
        estado_escrito: None,
        estado_daemon: drive_native::status(state_dir),
        avisos: vec![format!(
            "la credencial {} NO se ha tocado (sigue como estaba)",
            cred.display()
        )],
    };
    escribir_estado(fichero_estado, &informe)?;
    informe.estado_escrito = Some(fichero_estado.to_path_buf());
    Ok(informe)
}

/// Repair (or diagnose) Drive credential.
///
/// REUSE (OAuth client is not reimplemented):
/// * `google_auth` -> dónde está la credencial (`credentials_candidates`), el
///   refresco (`refresh_from_file`), la caché (`invalidate`), el reloj
///   (`now_secs`) y la huella (`credentials_fingerprint`);
/// * `drive_native` -> lo que ve el daemon (`status`);
/// * `util_fs::write_atomic` -> la escritura atómica con modo 0600.
///
/// Returns `Err` only when it CANNOT even be DIAGNOSE (there is no
/// credential, the file is not JSON, the NETWORK is down).  In that case it is NOT
/// NOTHING has been touched: the credential remains as it was.
pub fn autoreparar_credencial(cfg: &ConfigAutorreparacion) -> Result<Informe, String> {
    // --- 1) WHERE IS THE CREDENTIAL (REUSE: google_auth) ---------
    let cred = match &cfg.credencial {
        Some(p) => {
            if !p.is_file() {
                return Err(format!("la credencial {} no existe", p.display()));
            }
            p.to_path_buf()
        }
        None => {
            let cands = google_auth::credentials_candidates(cfg.state_dir.as_deref());
            match cands.iter().find(|p| p.is_file()) {
                Some(p) => p.to_path_buf(),
                None => {
                    return Err(format!(
                        "no encuentro la credencial.  Se espera en: {}",
                        cands
                            .iter()
                            .map(|p| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                }
            }
        }
    };

    // --- 2) LEERLA (JSON bonito o compacto: MEASURED 2026-11-30) -------------
    let raw = std::fs::read_to_string(&cred)
        .map_err(|e| format!("no se puede leer la credencial {}: {}", cred.display(), e))?;
    let v: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("la credencial {} no es JSON: {}", cred.display(), e))?;
    let bonito = raw.contains('\n');
    let client_id = v
        .get("client_id")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let client_secret = v
        .get("client_secret")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let refresh = v
        .get("refresh_token")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let huella_refresh = if refresh.is_empty() {
        String::new()
    } else {
        huella(&refresh)
    };

    let opts = Opciones {
        cred: Some(cred.clone()),
        state_dir: cfg.state_dir.clone(),
        endpoints: cfg.endpoints.clone(),
        scope: cfg.scope.clone(),
        modo: Modo::Pega,
        ..Default::default()
    };
    let fichero_estado = cfg.fichero_estado.clone().unwrap_or_else(|| {
        let mut s = cred.clone().into_os_string();
        s.push(".estado.json");
        PathBuf::from(s)
    });

    // --- 3) ¿TRAE LO MÍNIMO? ----------------------------------------------
    if client_id.is_empty() {
        return Err(format!(
            "no sé el client_id: ponlo en {} o pásalo en la configuración",
            cred.display()
        ));
    }
    if refresh.is_empty() {
        return informe_incompleta(
            &cred,
            &fichero_estado,
            "la credencial no trae `refresh_token`",
            &huella_refresh,
            cfg.state_dir.as_deref(),
        );
    }

    // --- 4) ¿SIRVE EL refresh_token? ---------------------------------------
    let probar: Arc<dyn Fn(&Path) -> Result<String, String>> = match cfg.probar_refresh.clone() {
        Some(f) => f,
        None => Arc::new(refresh_por_defecto),
    };
    match probar(&cred) {
        Ok(_access) => {
            // --- 4a) SANA: the file is left as it should be ---------------
            let escrita = sanear_credencial(
                &cred,
                &raw,
                &v,
                &client_id,
                &client_secret,
                &refresh,
                bonito,
            )?;
            // The daemon may have the old token in its cache: invalidate it.
            google_auth::invalidate();
            // The old notice (if there was one) is no longer valid: the system remains coherent.
            let _ = std::fs::remove_file(&fichero_estado);
            // La huella se calcula ANTES de mover `cred` al informe.
            let huella_cred = google_auth::credentials_fingerprint(&cred);
            Ok(Informe {
                estado: EstadoCredencial::Sana,
                credencial: cred,
                error_literal: String::new(),
                como_arreglar: "nada que arreglar: el refresh_token sirve.".to_string(),
                log: String::new(),
                huella_refresh,
                huella_credencial: huella_cred,
                credencial_escrita: escrita,
                estado_escrito: None,
                estado_daemon: drive_native::status(cfg.state_dir.as_deref()),
                avisos: Vec::new(),
            })
        }
        Err(e) => {
            // --- 4b) ¿ES UN `invalid_grant`? ------------------------------
            if !e.contains("invalid_grant") {
                if e.contains("tipo de credencial") || e.contains("no trae `refresh_token`") {
                    return informe_incompleta(
                        &cred,
                        &fichero_estado,
                        &e,
                        &huella_refresh,
                        cfg.state_dir.as_deref(),
                    );
                }
                // NETWORK (or other) failure: LITERAL is said and nothing is touched.
                return Err(e);
            }
            let (cod, desc) =
                extraer_error_oauth(&e).unwrap_or_else(|| ("invalid_grant".to_string(), e.clone()));
            let error_literal = if desc.is_empty() {
                cod.clone()
            } else {
                format!("{}: {}", cod, desc)
            };

            // --- 4c) THE BOSS HAS PUT A CODE: it is RENEWED ---------------
            if let Some(entrada) = cfg.entrada.as_deref() {
                if !entrada.trim().is_empty() {
                    let mut log: Vec<u8> = Vec::new();
                    let nuevo = match flujo_pega(
                        &opts,
                        &client_id,
                        &client_secret,
                        Some(entrada),
                        &mut log,
                    ) {
                        Ok(rt) => rt,
                        Err(err) => {
                            return Err(format!("{}\n{}", err.msg, String::from_utf8_lossy(&log)))
                        }
                    };
                    // The NEW token is checked BEFORE touching the file.
                    verificar_refresh(&opts, &client_id, &client_secret, &nuevo)
                        .map_err(|e| e.msg)?;
                    escribir_credencial(&cred, &v, &client_id, &client_secret, &nuevo, bonito)
                        .map_err(|e| e.msg)?;
                    google_auth::invalidate();
                    let _ = std::fs::remove_file(&fichero_estado);
                    // La huella se calcula ANTES de mover `cred` al informe.
                    let huella_cred = google_auth::credentials_fingerprint(&cred);
                    return Ok(Informe {
                        estado: EstadoCredencial::Reparada,
                        credencial: cred.clone(),
                        error_literal,
                        como_arreglar:
                            "arreglado: la credencial se ha reescrito con el token nuevo (0600)."
                                .to_string(),
                        log: String::from_utf8_lossy(&log).to_string(),
                        huella_refresh: huella(&nuevo),
                        huella_credencial: huella_cred,
                        credencial_escrita: true,
                        estado_escrito: None,
                        estado_daemon: drive_native::status(cfg.state_dir.as_deref()),
                        avisos: vec![format!(
                            "la credencial {} se ha reescrito (0600, atómicamente)",
                            cred.display()
                        )],
                    });
                }
            }

            // --- 4d) REVOKED AND WITHOUT CODE: diagnosis, without touching anything -----
            let mut informe = Informe {
                estado: EstadoCredencial::Revocado,
                credencial: cred.clone(),
                error_literal,
                como_arreglar: INSTRUCCION_PEGA.to_string(),
                log: String::new(),
                huella_refresh,
                huella_credencial: google_auth::credentials_fingerprint(&cred),
                credencial_escrita: false,
                estado_escrito: None,
                estado_daemon: drive_native::status(cfg.state_dir.as_deref()),
                avisos: vec![format!(
                    "la credencial {} NO se ha tocado (sigue como estaba)",
                    cred.display()
                )],
            };
            escribir_estado(&fichero_estado, &informe)?;
            informe.estado_escrito = Some(fichero_estado);
            Ok(informe)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};

    /// Bookmarks (same as shell bank): If any appear in the
    /// output, the module has leaked a secret.
    const REFRESH: &str = "REFRESH_MARCADOR_1234567890";
    const SECRETO: &str = "SECRETO_MARCADOR_9876543210";
    const ACCESO: &str = "ACCESO_MARCADOR_5555555555";
    const CODIGO: &str = "4/0CODIGO_PEGADO_MARCADOR";

    // ---------------------------------------------------------------------
    // The fake server (imitates Google: device code, token and Drive)
    // ---------------------------------------------------------------------
    #[derive(Default)]
    struct Estado {
        device: String,
        code: String,
        refresh_fallo: bool,
        refresh_viejo_fallo: bool,
        pendientes: u32,
        pendientes_objetivo: u32,
        peticiones: Vec<String>,
    }

    struct Servidor {
        base: String,
        estado: Arc<Mutex<Estado>>,
    }

    impl Servidor {
        fn nuevo() -> Servidor {
            let l = TcpListener::bind("127.0.0.1:0").expect("bind");
            let base = format!("http://{}", l.local_addr().expect("addr"));
            let estado = Arc::new(Mutex::new(Estado {
                pendientes_objetivo: 2,
                ..Default::default()
            }));
            let e2 = Arc::clone(&estado);
            std::thread::spawn(move || {
                for s in l.incoming() {
                    let Ok(s) = s else { continue };
                    let e3 = Arc::clone(&e2);
                    std::thread::spawn(move || {
                        let _ = atender(s, e3);
                    });
                }
            });
            Servidor { base, estado }
        }

        fn endpoints(&self) -> Endpoints {
            Endpoints {
                token: format!("{}/token", self.base),
                device: format!("{}/device/code", self.base),
                auth: AUTH_URL.to_string(),
                drive_files: format!("{}/drive/v3/files", self.base),
            }
        }

        fn peticiones(&self) -> Vec<String> {
            self.estado.lock().expect("estado").peticiones.clone()
        }
    }

    fn atender(mut s: TcpStream, estado: Arc<Mutex<Estado>>) -> std::io::Result<()> {
        let mut reader = BufReader::new(s.try_clone()?);
        let mut primera = String::new();
        reader.read_line(&mut primera)?;
        let mut partes = primera.split_whitespace();
        let metodo = partes.next().unwrap_or("").to_string();
        let ruta = partes.next().unwrap_or("").to_string();
        let mut cl = 0usize;
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h)? == 0 {
                break;
            }
            let t = h.trim_end().to_string();
            if t.is_empty() {
                break;
            }
            let low = t.to_ascii_lowercase();
            if let Some(v) = low.strip_prefix("content-length:") {
                cl = v.trim().parse().unwrap_or(0);
            }
        }
        let mut cuerpo = vec![0u8; cl];
        if cl > 0 {
            reader.read_exact(&mut cuerpo)?;
        }
        let cuerpo_s = String::from_utf8_lossy(&cuerpo).to_string();
        {
            let mut e = estado.lock().expect("estado");
            e.peticiones
                .push(format!("{} {} | {}", metodo, ruta, cuerpo_s.clone()));
        }
        let (status, body) = responder(&ruta, &cuerpo_s, &estado);
        let resp = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{}",
            status,
            motivo_status(status),
            body.len(),
            body
        );
        s.write_all(resp.as_bytes())?;
        s.flush()?;
        Ok(())
    }

    fn motivo_status(s: u16) -> &'static str {
        match s {
            200 => "OK",
            400 => "Bad Request",
            404 => "Not Found",
            _ => "Error",
        }
    }

    fn responder(ruta: &str, cuerpo: &str, estado: &Arc<Mutex<Estado>>) -> (u16, String) {
        if ruta.starts_with("/device/code") {
            let e = estado.lock().expect("estado");
            if e.device == "invalid_client" {
                return (
                    400,
                    r#"{"error":"invalid_client","error_description":"Invalid client type."}"#
                        .to_string(),
                );
            }
            return (
                200,
                r#"{"device_code":"DEVICECODE_MARCADOR","user_code":"ABCD-EFGH","verification_url":"https://www.google.com/device","expires_in":1800,"interval":1}"#
                    .to_string(),
            );
        }
        if ruta.starts_with("/token") {
            if cuerpo.contains("device_code") {
                let mut e = estado.lock().expect("estado");
                let n = e.pendientes;
                e.pendientes += 1;
                if n < e.pendientes_objetivo {
                    return (
                        400,
                        r#"{"error":"authorization_pending","error_description":"waiting"}"#
                            .to_string(),
                    );
                }
                return (
                    200,
                    format!(
                        r#"{{"access_token":"{}","expires_in":3599,"refresh_token":"{}","token_type":"Bearer"}}"#,
                        ACCESO, REFRESH
                    ),
                );
            }
            if cuerpo.contains("grant_type=authorization_code") {
                let e = estado.lock().expect("estado");
                if e.code == "redirect_uri_mismatch" {
                    return (
                        400,
                        r#"{"error":"redirect_uri_mismatch","error_description":"Bad Request"}"#
                            .to_string(),
                    );
                }
                return (
                    200,
                    format!(
                        r#"{{"access_token":"{}","expires_in":3599,"refresh_token":"{}","token_type":"Bearer"}}"#,
                        ACCESO, REFRESH
                    ),
                );
            }
            if cuerpo.contains("grant_type=refresh_token") {
                let e = estado.lock().expect("estado");
                if e.refresh_fallo {
                    return (
                        400,
                        r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#
                            .to_string(),
                    );
                }
                // The revoked OLD token (the one in the file) fails, but the NEW one
                // It works: that's what happens in self-repair.
                if e.refresh_viejo_fallo && cuerpo.contains("REF_VIEJO") {
                    return (
                        400,
                        r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#
                            .to_string(),
                    );
                }
                return (
                    200,
                    format!(
                        r#"{{"access_token":"{}","expires_in":3599,"token_type":"Bearer"}}"#,
                        ACCESO
                    ),
                );
            }
            return (400, r#"{"error":"unsupported_grant_type"}"#.to_string());
        }
        if ruta.starts_with("/drive/v3/files") {
            return (
                200,
                r#"{"files":[{"id":"ID_UNO","name":"uno"},{"id":"ID_DOS","name":"dos"}]}"#
                    .to_string(),
            );
        }
        (404, r#"{"error":"unknown_url"}"#.to_string())
    }

    // ---------------------------------------------------------------------
    // Utilidades de los tests
    // ---------------------------------------------------------------------
    fn lab(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("md_f4_{}_{}", nombre, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("crear lab");
        d
    }

    #[cfg(unix)]
    fn modo_0600(p: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(p).expect("meta").permissions();
        perms.set_mode(0o600);
        std::fs::set_permissions(p, perms).expect("chmod");
    }

    #[cfg(not(unix))]
    fn modo_0600(_p: &Path) {}

    #[cfg(unix)]
    fn modo(p: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).expect("meta").permissions().mode() & 0o777
    }

    #[cfg(not(unix))]
    fn modo(_p: &Path) -> u32 {
        0
    }

    fn credencial(dir: &Path, bonito: bool) -> PathBuf {
        let p = dir.join("gdrive_credentials.json");
        let cuerpo = if bonito {
            // MEASURED (2026-11-30): the REAL file is pretty-printed.
            format!(
                "{{\n  \"account\": \"\",\n  \"client_id\": \"CLIENTE_BONITO_4321\",\n  \
                 \"client_secret\": \"{}\",\n  \"refresh_token\": \"REF_VIEJO\",\n  \
                 \"type\": \"authorized_user\"\n}}\n",
                SECRETO
            )
        } else {
            format!(
                "{{\"type\":\"authorized_user\",\"client_id\":\"CLIENTE_MARCADOR_1234\",\
                 \"client_secret\":\"{}\",\"refresh_token\":\"REF_VIEJO_MARCADOR\"}}",
                SECRETO
            )
        };
        std::fs::write(&p, cuerpo).expect("crear credencial");
        modo_0600(&p);
        p
    }

    fn opciones(srv: &Servidor, cred: &Path) -> Opciones {
        Opciones {
            cred: Some(cred.to_path_buf()),
            endpoints: srv.endpoints(),
            candidatas: Some(vec![cred.to_path_buf()]),
            ..Default::default()
        }
    }

    fn correr(opts: &Opciones, entrada: Option<&str>) -> (Result<Resultado, Error>, String) {
        let mut buf: Vec<u8> = Vec::new();
        let r = renovar(opts, entrada, &mut buf);
        (r, String::from_utf8_lossy(&buf).to_string())
    }

    /// A port with no one listening (to simulate no NETWORK).
    fn puerto_muerto() -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let p = l.local_addr().expect("addr").port();
        drop(l);
        p
    }

    fn sha256_hex(b: &[u8]) -> String {
        let h = Sha256::digest(b);
        h.iter().map(|x| format!("{:02x}", x)).collect()
    }

    // =====================================================================
    // THE 13 SHELL BANK SCENARIOS, one by one
    // =====================================================================

    /// case 1: no credential anywhere -> it says WHERE to wait.
    #[test]
    fn caso01_sin_credencial_dice_donde_la_espera() {
        let srv = Servidor::nuevo();
        let dir = lab("c01");
        let opts = Opciones {
            endpoints: srv.endpoints(),
            candidatas: Some(vec![dir.join("gdrive_credentials.json")]),
            ..Default::default()
        };
        let (r, _out) = correr(&opts, Some(CODIGO));
        let e = r.expect_err("debe fallar");
        assert_eq!(e.motivo, Motivo::CredencialAusente);
        assert!(e.msg.contains("no encuentro la credencial"), "{}", e.msg);
        assert!(e.msg.contains("gdrive_credentials.json"), "{}", e.msg);
    }

    /// caso 2: modo 'pega' -> renueva y escribe 0600 (y no filtra secretos).
    #[test]
    fn caso02_modo_pega_renueva_y_escribe_0600() {
        let srv = Servidor::nuevo();
        let dir = lab("c02");
        let cred = credencial(&dir, false);
        let opts = opciones(&srv, &cred);
        let (r, out) = correr(&opts, Some(CODIGO));
        let res = r.expect("debe renovar");
        assert!(out.contains("LISTO"), "{}", out);
        assert!(!out.contains(CODIGO), "el código pegado NO debe imprimirse");
        assert_eq!(modo(&cred), 0o600, "la credencial debe quedar 0600");
        let texto = std::fs::read_to_string(&cred).expect("leer");
        assert!(texto.contains("CLIENTE_MARCADOR_1234"), "{}", texto);
        assert!(texto.contains("\"type\":\"authorized_user\""), "{}", texto);
        assert!(texto.contains(REFRESH), "{}", texto);
        assert!(
            !out.contains(REFRESH),
            "el refresh_token no debe imprimirse"
        );
        assert!(
            !out.contains(SECRETO),
            "el client_secret no debe imprimirse"
        );
        assert!(
            !out.contains(ACCESO),
            "el token de acceso no debe imprimirse"
        );
        assert!(out.contains("Drive responde: 2"), "{}", out);
        assert_eq!(res.ficheros_drive, 2);
        assert_eq!(res.huella_token.len(), 16);
    }

    /// case 3: the file is NOT touched if the new token is useless.
    #[test]
    fn caso03_el_fichero_no_se_toca_si_el_token_nuevo_no_sirve() {
        let srv = Servidor::nuevo();
        srv.estado.lock().expect("estado").refresh_fallo = true;
        let dir = lab("c03");
        let cred = credencial(&dir, false);
        let antes = std::fs::read(&cred).expect("leer");
        let opts = opciones(&srv, &cred);
        let (r, _out) = correr(&opts, Some(CODIGO));
        let e = r.expect_err("debe fallar");
        assert!(
            e.msg.to_lowercase().contains("no se ha tocado"),
            "{}",
            e.msg
        );
        assert!(e.msg.contains("invalid_grant"), "{}", e.msg);
        let despues = std::fs::read(&cred).expect("leer");
        assert_eq!(antes, despues, "la credencial NO debe tocarse");
    }

    /// caso 4: cliente WEB (device code NO sirve) -> cae al modo 'pega'.
    #[test]
    fn caso04_cliente_web_cae_al_modo_pega() {
        let srv = Servidor::nuevo();
        srv.estado.lock().expect("estado").device = "invalid_client".to_string();
        let dir = lab("c04");
        let cred = credencial(&dir, false);
        let mut opts = opciones(&srv, &cred);
        opts.modo = Modo::Dispositivo;
        let (r, out) = correr(&opts, Some(CODIGO));
        let res = r.expect("debe renovar tras el cambio de modo");
        assert!(out.contains("invalid_client"), "{}", out);
        assert!(out.contains("cambio al modo"), "{}", out);
        assert_eq!(res.ficheros_drive, 2);
    }

    /// caso 5: flujo automático (device code) -> sin pegar nada.
    #[test]
    fn caso05_flujo_automatico_device_code() {
        let srv = Servidor::nuevo();
        let dir = lab("c05");
        let cred = credencial(&dir, false);
        let mut opts = opciones(&srv, &cred);
        opts.modo = Modo::Dispositivo;
        let (r, out) = correr(&opts, None);
        r.expect("debe renovar");
        assert!(out.contains("ABCD-EFGH"), "{}", out);
        assert!(out.contains("google.com/device"), "{}", out);
        let texto = std::fs::read_to_string(&cred).expect("leer");
        assert!(texto.contains(REFRESH), "{}", texto);
        assert!(!out.contains(REFRESH), "{}", out);
        assert!(!out.contains(ACCESO), "{}", out);
    }

    /// caso 6: redirect_uri no autorizado -> lo dice y sugiere --redirect-uri.
    #[test]
    fn caso06_redirect_uri_no_autorizado_lo_dice() {
        let srv = Servidor::nuevo();
        srv.estado.lock().expect("estado").code = "redirect_uri_mismatch".to_string();
        let dir = lab("c06");
        let cred = credencial(&dir, false);
        let opts = opciones(&srv, &cred);
        let (r, _out) = correr(&opts, Some(CODIGO));
        let e = r.expect_err("debe fallar");
        assert_eq!(e.motivo, Motivo::RedirMismatch);
        assert!(e.msg.contains("redirect_uri_mismatch"), "{}", e.msg);
        assert!(e.msg.contains("--redirect-uri"), "{}", e.msg);
    }

    /// caso 7: sin client_secret (cliente de escritorio) -> funciona igual.
    #[test]
    fn caso07_sin_client_secret_funciona_igual() {
        let srv = Servidor::nuevo();
        let dir = lab("c07");
        let cred = dir.join("gdrive_credentials.json");
        std::fs::write(
            &cred,
            r#"{"type":"authorized_user","client_id":"CLIENTE_ESCRITORIO_9999","refresh_token":"REF_VIEJO"}"#,
        )
        .expect("crear");
        modo_0600(&cred);
        let opts = opciones(&srv, &cred);
        let (r, _out) = correr(&opts, Some(CODIGO));
        r.expect("debe renovar");
        let texto = std::fs::read_to_string(&cred).expect("leer");
        assert!(texto.contains(REFRESH), "{}", texto);
        // Without a secret, the request does NOT carry it (same as the script).
        for p in srv.peticiones() {
            assert!(!p.contains("client_secret"), "{}", p);
        }
    }

    /// case 8: --cred to a file that does NOT exist -> it says so.
    #[test]
    fn caso08_cred_inexistente_lo_dice() {
        let srv = Servidor::nuevo();
        let dir = lab("c08");
        let opts = Opciones {
            cred: Some(dir.join("inexistente.json")),
            endpoints: srv.endpoints(),
            ..Default::default()
        };
        let (r, _out) = correr(&opts, Some(CODIGO));
        let e = r.expect_err("debe fallar");
        assert_eq!(e.motivo, Motivo::CredencialInexistente);
        assert!(e.msg.contains("no existe"), "{}", e.msg);
    }

    /// case 9: there is another credential on another site -> warn.
    #[test]
    fn caso09_otra_credencial_en_otro_sitio_avisa() {
        let srv = Servidor::nuevo();
        let dir = lab("c09");
        let cred = credencial(&dir, false);
        let otra_dir = dir.join("com.agy");
        std::fs::create_dir_all(&otra_dir).expect("dir");
        let otra = otra_dir.join("gdrive_credentials.json");
        std::fs::write(
            &otra,
            r#"{"type":"authorized_user","client_id":"CLIENTE_OTRO_7777","refresh_token":"REF_OTRO"}"#,
        )
        .expect("crear");
        modo_0600(&otra);
        let mut opts = opciones(&srv, &cred);
        opts.candidatas = Some(vec![cred.clone(), otra.clone()]);
        let (r, out) = correr(&opts, Some(CODIGO));
        let res = r.expect("debe renovar");
        assert!(out.contains("ATENCIÓN"), "{}", out);
        assert!(out.contains("com.agy/gdrive_credentials.json"), "{}", out);
        assert_eq!(res.avisos.len(), 1, "{}", out);
    }

    /// caso 10: pega la URL ENTERA -> deduce el redirect_uri de ella.
    #[test]
    fn caso10_pega_la_url_entera_deduce_el_redirect_uri() {
        let srv = Servidor::nuevo();
        let dir = lab("c10");
        let cred = credencial(&dir, false);
        let opts = opciones(&srv, &cred);
        let (r, out) = correr(
            &opts,
            Some("http://localhost:8080/?code=4/0CODIGO_EN_LA_URL&scope=x"),
        );
        r.expect("debe renovar");
        assert!(
            out.contains("redirect_uri de lo que pegaste: http://localhost:8080"),
            "{}",
            out
        );
        let texto = std::fs::read_to_string(&cred).expect("leer");
        assert!(texto.contains(REFRESH), "{}", texto);
        // El intercambio usó EXACTAMENTE el redirect_uri deducido.
        let pet = srv.peticiones().join("\n");
        assert!(
            pet.contains("redirect_uri=http%3A%2F%2Flocalhost%3A8080"),
            "{}",
            pet
        );
    }

    /// caso 11: credencial en formato BONITO (el real) -> la lee igual.
    #[test]
    fn caso11_credencial_pretty_printed_se_lee_igual() {
        let srv = Servidor::nuevo();
        let dir = lab("c11");
        let cred = credencial(&dir, true);
        let opts = opciones(&srv, &cred);
        let (r, out) = correr(&opts, Some(CODIGO));
        r.expect("debe renovar");
        assert!(out.contains("CLIENTE_BONITO_4321"), "{}", out);
        let texto = std::fs::read_to_string(&cred).expect("leer");
        assert!(texto.contains(REFRESH), "{}", texto);
        // Fields that were already there are preserved (e.g. "account").
        assert!(texto.contains("\"account\""), "{}", texto);
    }

    /// caso 12: imprime VARIAS URLs de authorization (para probar en orden).
    #[test]
    fn caso12_imprime_varias_urls_de_authorization() {
        let srv = Servidor::nuevo();
        let dir = lab("c12");
        let cred = credencial(&dir, false);
        let opts = opciones(&srv, &cred);
        let (_r, out) = correr(&opts, Some(CODIGO));
        let n = out
            .matches("accounts.google.com/o/oauth2/auth?client_id=")
            .count();
        assert!(n >= 3, "debería imprimir varias URLs (imprimió {})", n);
        let primera = out
            .lines()
            .find(|l| l.trim_start().starts_with("1) "))
            .unwrap_or("");
        assert!(
            primera.contains("redirect_uri=http%3A%2F%2Flocalhost"),
            "{}",
            primera
        );
        assert!(
            !primera.contains("localhost%3A8080"),
            "la 1ª candidata es http://localhost (sin puerto): {}",
            primera
        );
        assert!(
            out.contains("prueba la siguiente") || out.contains("redirect_uri_mismatch"),
            "{}",
            out
        );
    }

    /// caso 13: la RED CAE -> lo dice con el error LITERAL y no toca el fichero.
    #[test]
    fn caso13_la_red_cae_lo_dice_con_el_error_literal() {
        let srv = Servidor::nuevo();
        let dir = lab("c13");
        let cred = credencial(&dir, false);
        let antes = std::fs::read(&cred).expect("leer");
        let muerto = puerto_muerto();
        let url = format!("http://127.0.0.1:{}/token", muerto);
        let mut opts = opciones(&srv, &cred);
        opts.endpoints.token = url.clone();
        let (r, _out) = correr(&opts, Some(CODIGO));
        let e = r.expect_err("debe fallar");
        assert_eq!(e.motivo, Motivo::Red);
        assert!(e.msg.contains("fallo de RED"), "{}", e.msg);
        // HTTP client LITERAL error appears in the message (not
        // traga la respuesta).
        let propio = match ureq::Agent::new_with_defaults().post(&url).send(b"x") {
            Ok(_) => String::new(),
            Err(e) => e.to_string(),
        };
        assert!(
            e.msg.contains(&propio),
            "el error literal debe aparecer:\n{}\npropio: {}",
            e.msg,
            propio
        );
        assert_eq!(
            antes,
            std::fs::read(&cred).expect("leer"),
            "la credencial NO debe tocarse"
        );
    }

    // =====================================================================
    // Additional tests (what the bank did NOT cover)
    // =====================================================================

    /// El intercambio va con PKCE (code_verifier) y con `access_type=offline`.
    #[test]
    fn el_intercambio_va_con_pkce_y_el_cliente_secret_si_lo_hay() {
        let srv = Servidor::nuevo();
        let dir = lab("pkce");
        let cred = credencial(&dir, false);
        let opts = opciones(&srv, &cred);
        let (r, out) = correr(&opts, Some(CODIGO));
        r.expect("debe renovar");
        assert!(out.contains("access_type=offline"), "{}", out);
        assert!(out.contains("code_challenge="), "{}", out);
        let pet = srv.peticiones().join("\n");
        assert!(pet.contains("code_verifier="), "{}", pet);
        assert!(pet.contains("client_secret="), "{}", pet);
        assert!(pet.contains("grant_type=authorization_code"), "{}", pet);
        assert!(pet.contains("grant_type=refresh_token"), "{}", pet);
    }

    /// No se pega nada -> error claro.
    #[test]
    fn sin_codigo_pegado_lo_dice() {
        let srv = Servidor::nuevo();
        let dir = lab("sin_codigo");
        let cred = credencial(&dir, false);
        let opts = opciones(&srv, &cred);
        let (r, _out) = correr(&opts, Some("   "));
        let e = r.expect_err("debe fallar");
        assert_eq!(e.motivo, Motivo::EntradaVacia);
        assert!(e.msg.contains("no se pegó nada"), "{}", e.msg);
    }

    /// The credential without `client_id` -> says so (and suggests `--client-id`).
    #[test]
    fn sin_client_id_lo_dice() {
        let srv = Servidor::nuevo();
        let dir = lab("sin_cid");
        let cred = dir.join("gdrive_credentials.json");
        std::fs::write(&cred, r#"{"type":"authorized_user","refresh_token":"x"}"#).expect("crear");
        modo_0600(&cred);
        let opts = opciones(&srv, &cred);
        let (r, _out) = correr(&opts, Some(CODIGO));
        let e = r.expect_err("debe fallar");
        assert_eq!(e.motivo, Motivo::SinClientId);
        assert!(e.msg.contains("--client-id"), "{}", e.msg);
    }

    /// The module does NOT call external binaries (truly native).
    #[test]
    fn el_modulo_no_llama_a_binarios_externos() {
        let src = include_str!("drive_renovar.rs");
        // MEASURED (2026-12-01): the guard looked at the ENTIRE file (with this
        // test inside) and found himself => always red.  Only the
        // production code (the same cut used by the guard next door).
        let codigo = src.split("#[cfg(test)]").next().unwrap_or(src);
        for prohibido in [
            "std::process::Command",
            "Command::new",
            "std::process::Stdio",
        ] {
            assert!(
                !codigo.contains(prohibido),
                "el módulo no debe usar {} (nativo, sin shell)",
                prohibido
            );
        }
    }

    /// In production there is no `unwrap()` (a panic would kill the daemon).
    #[test]
    fn sin_unwrap_en_produccion() {
        let src = include_str!("drive_renovar.rs");
        let codigo = src.split("#[cfg(test)]").next().unwrap_or("").to_string();
        assert!(
            !codigo.contains(".unwrap()"),
            "no debe haber unwrap() en producción:\n{}",
            codigo
        );
    }

    /// Las candidatas de `redirect_uri` son las 5 medidas.
    #[test]
    fn las_candidatas_de_redirect_uri_son_las_medidas() {
        assert_eq!(REDIRECT_CANDIDATAS.len(), 5);
        assert_eq!(REDIRECT_CANDIDATAS[0], "http://localhost");
        assert_eq!(REDIRECT_CANDIDATAS[4], "http://127.0.0.1");
    }

    /// The credential candidate list (pure, no global environment).
    #[test]
    fn las_candidatas_de_credencial_son_las_canonicas() {
        let v = candidatas_con(Some("/data/adb/megadaemon/state"), Some("/tmp/env.json"));
        assert_eq!(v[0], PathBuf::from("/tmp/env.json"));
        assert!(v
            .iter()
            .any(|p| p.to_string_lossy().contains("/data/adb/megadaemon/state")));
        assert!(v.iter().any(|p| p
            .to_string_lossy()
            .contains("com.agy/files/megadaemon/state")));
        assert!(v
            .iter()
            .any(|p| p.to_string_lossy().contains("/data/local/tmp")));
    }

    /// The CLI: rc=0 when everything goes well and rc=1 when it fails.
    #[test]
    fn la_cli_devuelve_el_codigo_de_salida_correcto() {
        let srv = Servidor::nuevo();
        let dir = lab("cli");
        let cred = credencial(&dir, false);
        let args = vec![
            "renovar".to_string(),
            format!("--cred={}", cred.display()),
            "--modo=pega".to_string(),
        ];
        let base = Opciones {
            endpoints: srv.endpoints(),
            candidatas: Some(vec![cred.clone()]),
            ..Default::default()
        };
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        let rc = ejecutar_con(base.clone(), &args, Some(CODIGO), &mut out, &mut err);
        assert_eq!(rc, 0, "{}", String::from_utf8_lossy(&err));
        // No credential -> rc=1 and the error goes to stderr.
        let args2 = vec!["renovar".to_string(), "--cred=/no/existe.json".to_string()];
        let mut out2: Vec<u8> = Vec::new();
        let mut err2: Vec<u8> = Vec::new();
        let rc2 = ejecutar_con(base, &args2, Some(CODIGO), &mut out2, &mut err2);
        assert_eq!(rc2, 1);
        assert!(String::from_utf8_lossy(&err2).contains("no existe"));
    }

    /// El subcomando `aceptacion` verifica el SHA-256 de lo que vuelve de
    /// Drive (and does not leave a copy on the disk).
    #[test]
    fn la_aceptacion_f1_verifica_el_sha256_y_no_deja_copia() {
        let dir = lab("acept");
        let origen = dir.join("video.mp4");
        let datos = vec![7u8; 300_000];
        std::fs::write(&origen, &datos).expect("crear");
        let backend = BackendFalso {
            bytes: datos.clone(),
            max_trozo: std::cell::RefCell::new(0usize),
            corromper: false,
        };
        let opts = AceptacionOpciones {
            fuente: Some(origen.clone()),
            carpeta: String::new(),
            chunk: 64 * 1024,
            state_dir: None,
            buscar_en: vec![],
        };
        let mut buf: Vec<u8> = Vec::new();
        let r = aceptacion_f1_con(&backend, &opts, &mut buf).expect("aceptación");
        let out = String::from_utf8_lossy(&buf).to_string();
        assert!(r.ok, "{}", out);
        assert!(out.contains("RESULTADO: OK"), "{}", out);
        assert_eq!(r.sha_origen, r.sha_descarga);
        assert_eq!(r.bytes, datos.len() as u64);
        // The download is deleted (the mobile phone has no room for one more copy).
        let temporal =
            std::env::temp_dir().join(format!("md_aceptacion_{}.bin", std::process::id()));
        assert!(!temporal.exists(), "no debe quedar la descarga en disco");
        // The upload was read in pieces (never the entire file in memory).
        assert!(*backend.max_trozo.borrow() <= 64 * 1024);
    }

    /// The acceptance detects the CORRUPT file (FAIL, not OK).
    #[test]
    fn la_aceptacion_f1_detecta_el_fichero_corrupto() {
        let dir = lab("acept_mal");
        let origen = dir.join("video.mp4");
        let datos = vec![7u8; 100_000];
        std::fs::write(&origen, &datos).expect("crear");
        let backend = BackendFalso {
            bytes: vec![9u8; 100_000],
            max_trozo: std::cell::RefCell::new(0usize),
            corromper: true,
        };
        let opts = AceptacionOpciones {
            fuente: Some(origen),
            ..Default::default()
        };
        let mut buf: Vec<u8> = Vec::new();
        let r = aceptacion_f1_con(&backend, &opts, &mut buf).expect("aceptación");
        assert!(!r.ok);
        assert!(String::from_utf8_lossy(&buf).contains("RESULTADO: FALLO"));
    }

    /// The largest file is searched recursively.
    #[test]
    fn el_fichero_grande_se_encuentra_recursivamente() {
        let dir = lab("grande");
        let sub = dir.join("a/b");
        std::fs::create_dir_all(&sub).expect("dir");
        std::fs::write(dir.join("pequeno.bin"), vec![0u8; 10]).expect("crear");
        let grande = sub.join("grande.bin");
        std::fs::write(&grande, vec![0u8; 50_000]).expect("crear");
        let (sz, p) = fichero_grande(&dir, 1000).expect("debe encontrarlo");
        assert_eq!(sz, 50_000);
        assert_eq!(p, grande);
        assert!(fichero_grande(&dir, 10_000_000).is_none());
    }

    /// Fake Drive backend for acceptance.
    struct BackendFalso {
        bytes: Vec<u8>,
        max_trozo: std::cell::RefCell<usize>,
        corromper: bool,
    }

    impl DriveF1 for BackendFalso {
        fn hash(&self, ruta: &Path) -> Result<String, String> {
            let b = std::fs::read(ruta).map_err(|e| e.to_string())?;
            Ok(sha256_hex(&b))
        }

        fn carpeta(&self, _nombre: &str, _padre: &str) -> Result<String, String> {
            Ok("CARPETA_FALSA".to_string())
        }

        fn subir(
            &self,
            ruta: &Path,
            _nombre: &str,
            _carpeta: &str,
            chunk: u64,
        ) -> Result<(String, u64), String> {
            // It is read in PIECES: the entire file never enters memory.
            let mut f = std::fs::File::open(ruta).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; chunk as usize];
            let mut total = 0u64;
            loop {
                let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                total += n as u64;
                if *self.max_trozo.borrow() < n {
                    *self.max_trozo.borrow_mut() = n;
                }
            }
            Ok(("ID_FALSO".to_string(), total))
        }

        fn bajar(&self, _id: &str, dest: &Path) -> Result<(u64, String), String> {
            let datos = if self.corromper {
                vec![0u8; self.bytes.len()]
            } else {
                self.bytes.clone()
            };
            std::fs::write(dest, &datos).map_err(|e| e.to_string())?;
            Ok((datos.len() as u64, sha256_hex(&datos)))
        }
    }

    // =====================================================================
    // SELF-REPAIR credential (fake OAuth server)
    // =====================================================================

    /// Tester of `refresh_token` against lying server.
    ///
    /// Reproduce el formato del error de `google_auth::refresh_from_file`
    /// ("oauth2 devolvió 400: <cuerpo crudo>"), así que la detección de
    /// `invalid_grant` es EXACTAMENTE la misma que en producción.
    fn probador_falso(url: String) -> Arc<dyn Fn(&Path) -> Result<String, String>> {
        Arc::new(move |p: &Path| {
            let raw = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
            let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            let cid = v.get("client_id").and_then(|x| x.as_str()).unwrap_or("");
            let csec = v
                .get("client_secret")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let rt = v
                .get("refresh_token")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let campos: Vec<(&str, &str)> = vec![
                ("grant_type", "refresh_token"),
                ("client_id", cid),
                ("client_secret", csec),
                ("refresh_token", rt),
            ];
            let r = post_form(&url, &campos, "no se pudo comprobar el token").map_err(|e| e.msg)?;
            if r.status != 200 {
                return Err(format!("oauth2 devolvió {}: {}", r.status, r.cuerpo));
            }
            let j: Value = serde_json::from_str(&r.cuerpo)
                .map_err(|e| format!("respuesta de oauth2 no es JSON: {}", e))?;
            let at = j.get("access_token").and_then(|x| x.as_str()).unwrap_or("");
            if at.is_empty() {
                return Err("oauth2 no devolvió `access_token`".to_string());
            }
            Ok(at.to_string())
        })
    }

    fn cfg_autorreparar(srv: &Servidor, cred: &Path, dir: &Path) -> ConfigAutorreparacion {
        let ep = srv.endpoints();
        ConfigAutorreparacion {
            credencial: Some(cred.to_path_buf()),
            state_dir: Some(dir.display().to_string()),
            endpoints: ep.clone(),
            probar_refresh: Some(probador_falso(ep.token)),
            ..Default::default()
        }
    }

    #[test]
    fn autoreparar_detecta_invalid_grant_y_no_toca_la_credencial() {
        let srv = Servidor::nuevo();
        srv.estado.lock().expect("estado").refresh_viejo_fallo = true;
        let dir = lab("autorep_revocado");
        let cred = credencial(&dir, false);
        let antes = std::fs::read(&cred).expect("leer");
        let cfg = cfg_autorreparar(&srv, &cred, &dir);
        let inf = autoreparar_credencial(&cfg).expect("informe");
        assert_eq!(inf.estado, EstadoCredencial::Revocado);
        assert!(
            inf.error_literal.contains("invalid_grant"),
            "error literal: {}",
            inf.error_literal
        );
        assert!(inf
            .error_literal
            .contains("Token has been expired or revoked."));
        assert!(inf.como_arreglar.contains("pega"), "cómo arreglar");
        assert!(!inf.credencial_escrita, "no se escribe la credencial");
        // the credential has NOT been touched (byte by byte)
        assert_eq!(antes, std::fs::read(&cred).expect("leer"));
        // the status file exists and is 0600
        let est = inf.estado_escrito.clone().expect("fichero de estado");
        assert!(est.is_file());
        assert_eq!(modo(&est), 0o600);
        // y no filtra ningún secreto
        let txt = std::fs::read_to_string(&est).expect("leer estado");
        assert!(!txt.contains(SECRETO));
        assert!(!txt.contains(REFRESH));
        assert!(!txt.contains("REF_VIEJO_MARCADOR"));
    }

    #[test]
    fn autoreparar_con_refresh_bueno_no_toca_nada_y_es_idempotente() {
        let srv = Servidor::nuevo();
        let dir = lab("autorep_sana");
        let cred = credencial(&dir, false);
        let antes = std::fs::read(&cred).expect("leer");
        let cfg = cfg_autorreparar(&srv, &cred, &dir);
        let a = autoreparar_credencial(&cfg).expect("informe");
        assert_eq!(a.estado, EstadoCredencial::Sana);
        assert!(!a.credencial_escrita, "una credencial sana no se reescribe");
        assert_eq!(antes, std::fs::read(&cred).expect("leer"));
        // IDEMPOTENT: the second call doesn't break anything either
        let b = autoreparar_credencial(&cfg).expect("informe");
        assert_eq!(b.estado, EstadoCredencial::Sana);
        assert_eq!(antes, std::fs::read(&cred).expect("leer"));
    }

    #[test]
    fn autoreparar_lee_la_credencial_pretty_printed_y_conserva_el_formato() {
        let srv = Servidor::nuevo();
        let dir = lab("autorep_bonito");
        let cred = credencial(&dir, true);
        let cfg = cfg_autorreparar(&srv, &cred, &dir);
        let inf = autoreparar_credencial(&cfg).expect("informe");
        assert_eq!(inf.estado, EstadoCredencial::Sana);
        let txt = std::fs::read_to_string(&cred).expect("leer");
        assert!(txt.contains("\"client_id\": \"CLIENTE_BONITO_4321\""));
        assert!(txt.contains('\n'), "sigue pretty-printed");
    }

    #[test]
    fn autoreparar_con_error_de_red_lo_dice_literal_y_no_toca_nada() {
        let srv = Servidor::nuevo();
        let dir = lab("autorep_red");
        let cred = credencial(&dir, false);
        let antes = std::fs::read(&cred).expect("leer");
        let mut cfg = cfg_autorreparar(&srv, &cred, &dir);
        let puerto = puerto_muerto();
        cfg.probar_refresh = Some(probador_falso(format!("http://127.0.0.1:{}/token", puerto)));
        let e = autoreparar_credencial(&cfg).expect_err("debería fallar");
        assert!(e.contains("fallo de RED"), "mensaje: {}", e);
        assert!(
            e.contains("refused") || e.contains("Connection refused"),
            "el error literal de la red: {}",
            e
        );
        assert_eq!(antes, std::fs::read(&cred).expect("leer"));
    }

    #[cfg(unix)]
    #[test]
    fn autoreparar_deja_el_fichero_en_0600() {
        let srv = Servidor::nuevo();
        let dir = lab("autorep_modo");
        let cred = credencial(&dir, false);
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&cred).expect("meta").permissions();
            perms.set_mode(0o644);
            std::fs::set_permissions(&cred, perms).expect("chmod");
        }
        assert_eq!(modo(&cred), 0o644);
        let cfg = cfg_autorreparar(&srv, &cred, &dir);
        let inf = autoreparar_credencial(&cfg).expect("informe");
        assert_eq!(inf.estado, EstadoCredencial::Sana);
        assert!(inf.credencial_escrita, "se ha arreglado el modo");
        assert_eq!(modo(&cred), 0o600);
        // el contenido NO ha cambiado (mismos bytes)
        let txt = std::fs::read_to_string(&cred).expect("leer");
        assert!(txt.contains("CLIENTE_MARCADOR_1234"));
    }

    #[test]
    fn autoreparar_es_idempotente_con_el_token_revocado() {
        let srv = Servidor::nuevo();
        srv.estado.lock().expect("estado").refresh_viejo_fallo = true;
        let dir = lab("autorep_idem");
        let cred = credencial(&dir, false);
        let antes = std::fs::read(&cred).expect("leer");
        let cfg = cfg_autorreparar(&srv, &cred, &dir);
        let a = autoreparar_credencial(&cfg).expect("informe");
        let b = autoreparar_credencial(&cfg).expect("informe");
        assert_eq!(a.estado, EstadoCredencial::Revocado);
        assert_eq!(b.estado, EstadoCredencial::Revocado);
        assert_eq!(a.error_literal, b.error_literal);
        assert_eq!(antes, std::fs::read(&cred).expect("leer"));
        assert_eq!(modo(&b.estado_escrito.clone().expect("estado")), 0o600);
    }

    #[test]
    fn autoreparar_renueva_la_credencial_cuando_pegas_el_codigo() {
        let srv = Servidor::nuevo();
        srv.estado.lock().expect("estado").refresh_viejo_fallo = true;
        let dir = lab("autorep_pega");
        let cred = credencial(&dir, false);
        let mut cfg = cfg_autorreparar(&srv, &cred, &dir);
        cfg.entrada = Some(CODIGO.to_string());
        let inf = autoreparar_credencial(&cfg).expect("informe");
        assert_eq!(inf.estado, EstadoCredencial::Reparada);
        assert!(inf.credencial_escrita);
        let txt = std::fs::read_to_string(&cred).expect("leer");
        assert!(txt.contains(REFRESH), "guarda el refresh_token NUEVO");
        assert!(!txt.contains("REF_VIEJO_MARCADOR"), "el viejo ya no está");
        assert_eq!(modo(&cred), 0o600);
        // the old state file is no longer there (the system remains coherent)
        let est = PathBuf::from(format!("{}.estado.json", cred.display()));
        assert!(!est.exists());
    }

    #[test]
    fn autoreparar_no_filtra_el_secreto_en_el_informe() {
        let srv = Servidor::nuevo();
        srv.estado.lock().expect("estado").refresh_viejo_fallo = true;
        let dir = lab("autorep_secreto");
        let cred = credencial(&dir, false);
        let cfg = cfg_autorreparar(&srv, &cred, &dir);
        let inf = autoreparar_credencial(&cfg).expect("informe");
        let todo = format!(
            "{:?} {} {} {}",
            inf, inf.error_literal, inf.como_arreglar, inf.log
        );
        assert!(!todo.contains(SECRETO), "filtra el client_secret");
        assert!(!todo.contains("REF_VIEJO_MARCADOR"), "filtra el refresh");
        assert!(!todo.contains(REFRESH), "filtra un token nuevo");
    }

    #[test]
    fn autoreparar_sin_credencial_lo_dice() {
        let dir = lab("autorep_vacia");
        let cfg = ConfigAutorreparacion {
            credencial: Some(dir.join("no-existe.json")),
            state_dir: Some(dir.display().to_string()),
            ..Default::default()
        };
        let e = autoreparar_credencial(&cfg).expect_err("debería fallar");
        assert!(e.contains("no existe"), "mensaje: {}", e);
    }

    #[test]
    fn autoreparar_con_credencial_incompleta_lo_dice_sin_tocarla() {
        let srv = Servidor::nuevo();
        let dir = lab("autorep_incompleta");
        let cred = dir.join("gdrive_credentials.json");
        std::fs::write(&cred, "{\"type\":\"authorized_user\",\"client_id\":\"X\"}").expect("crear");
        modo_0600(&cred);
        let antes = std::fs::read(&cred).expect("leer");
        let cfg = cfg_autorreparar(&srv, &cred, &dir);
        let inf = autoreparar_credencial(&cfg).expect("informe");
        assert_eq!(inf.estado, EstadoCredencial::Incompleta);
        assert!(!inf.credencial_escrita);
        assert_eq!(antes, std::fs::read(&cred).expect("leer"));
        assert!(inf.estado_escrito.is_some());
    }

    #[test]
    fn el_cuerpo_de_google_se_imprime_sin_tokens() {
        // MEASURED (2026-11-30): un 200 SIN `refresh_token` trae el
        // `access_token` DENTRO => imprimir el cuerpo crudo filtra un token
        // to the log (the "raw" is written before being shown).
        let cuerpo = r#"{"access_token":"ACCESO_MARCADOR_5555555555","expires_in":3599,"token_type":"Bearer"}"#;
        let seguro = cuerpo_seguro(cuerpo, 240);
        assert!(
            !seguro.contains(ACCESO),
            "filtra el access_token: {}",
            seguro
        );
        assert!(seguro.contains("\"access_token\": \"***\""), "{}", seguro);
        let otro = r#"{"refresh_token":"REFRESH_MARCADOR_1234567890"}"#;
        let s2 = cuerpo_seguro(otro, 240);
        assert!(!s2.contains(REFRESH), "filtra el refresh_token: {}", s2);
        // the rest of the body is preserved (still diagnostic)
        assert!(seguro.contains("expires_in"));
    }
}
