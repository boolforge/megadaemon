// ! Native renewal of the Google Drive credential used by MegaDaemon.
//!
// ! This crate is the Rust replacement of the shell script
//! `tools/renovar-drive.sh`.  It renews the `refresh_token` of the Google
//! Drive credential when Google answers `invalid_grant` (the token was
// ! revoked), walking the owner through the OAuth authorization flow **on the
//! phone itself**.
//!
// ! Why the shell script had to be replaced (the problem, verbatim from the
// ! owner): "Google Drive fails inside megadaemon, at least on the phone, it
// ! asks me to do the dirty login with 29 URLs and none of them works".
//!
// ! The shell printed up to five authorization URLs, one per candidate
//! `redirect_uri`, because Google requires the `redirect_uri` to match
// ! EXACTLY one of the URIs registered in the Cloud console.  The phone has no
// ! desktop browser, so the owner was left guessing which URL was the right
//! one.  This crate prints exactly ONE URL, built with the `redirect_uri` that
//! is really registered (`http://localhost`), and it reports precisely what
// ! Google answered.
//!
// ! The OAuth client of this project is a WEB client (it carries a
//! `client_secret`) and Google's device-code flow only works for INSTALLED
// ! clients: the device flow is deliberately NOT offered here because it cannot
// ! work with this client.
//!
// ! Rules of this crate:
//! * the `refresh_token`, the `client_secret` and the access token are
// !   NEVER printed: only their sha16 fingerprint;
// ! * the credential file is written atomically (temp file + rename) with mode
// !   0600, and only AFTER the new token has been validated against Drive, so
// !   a failed exchange leaves the working credential untouched;
//! * `autorizar` is idempotent: if the current refresh token still works it
// !   says "NO NECESSARY" and exits 0 without asking anything.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

// / Endpoint that exchanges and refreshes tokens.
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
// / Endpoint that shows the consent screen to the owner.
pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/auth";
// / Endpoint used to prove that the new token really works against Drive.
pub const DRIVE_ABOUT_URL: &str = "https://www.googleapis.com/drive/v3/about";
// / Name of the credential file inside the state directory.
pub const CREDENTIALS_FILE: &str = "gdrive_credentials.json";
// / Default state directory on the phone.
pub const DEFAULT_STATE_DIR: &str = "/data/adb/megadaemon/state";
// / Default OAuth scope: full Drive access, like the daemon needs.
pub const DEFAULT_SCOPE: &str = "https://www.googleapis.com/auth/drive";
// / Default redirect URI: the one registered in the Cloud console.
pub const DEFAULT_REDIRECT_URI: &str = "http://localhost";
// / Environment variable that overrides the credential path (the daemon reads
// / it first, so we must renew the very same file).
pub const ENV_CREDENTIALS: &str = "MEGADAEMON_GDRIVE_CREDENTIALS";
// /Environment variable that overrides the state directory.
pub const ENV_STATE_DIR: &str = "MEGADAEMON_STATE_DIR";
// / Default timeout of every single network operation.
pub const DEFAULT_TIMEOUT_SECS: u64 = 30;
// / Environment variable that moves the token endpoint (only the bank uses it).
pub const ENV_TOKEN_URL: &str = "MD_DRIVE_OAUTH_TOKEN_URL";
// / Environment variable that moves the Drive endpoint (only the bank uses it).
pub const ENV_DRIVE_URL: &str = "MD_DRIVE_OAUTH_DRIVE_URL";

// / The other places where a Drive credential may live on the phone.  They are
// / only reported (never touched) when another copy is found.
pub const OTHER_CREDENTIAL_LOCATIONS: &[&str] = &[
    "/data/adb/megadaemon/state/gdrive_credentials.json",
    "/data/local/tmp/megadaemon/state/gdrive_credentials.json",
    "/data/user/0/com.agy/files/megadaemon/state/gdrive_credentials.json",
];

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

// / Everything that can go wrong, in a form the CLI can turn into an exit code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    // / The command line does not make sense.
    Usage(String),
    // / The local configuration is incomplete (no client id, no credential...).
    Config(String),
    // / The network failed (DNS, TLS, timeout).
    Transport(String),
    // / Google responded with an OAuth error.
    OAuth(String),
    // / A local file operation failed.
    Io(String),
    // / The redirect URL did not carry a usable authorization code.
    Redirect(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Usage(m) => write!(f, "{}", m),
            Error::Config(m) => write!(f, "{}", m),
            Error::Transport(m) => write!(f, "{}", m),
            Error::OAuth(m) => write!(f, "{}", m),
            Error::Io(m) => write!(f, "{}", m),
            Error::Redirect(m) => write!(f, "{}", m),
        }
    }
}

impl std::error::Error for Error {}

// / The result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;

fn io_error(context: &str, e: std::io::Error) -> Error {
    Error::Io(format!("{}: {}", context, e))
}

// ---------------------------------------------------------------------------
// Encoding helpers
// ---------------------------------------------------------------------------

// / Percent-encodes a value keeping only the RFC 3986 unreserved characters.
pub fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Decodes a percent-encoded value.  `+` is decoded as a space (that is
/// what `application/x-www-form-urlencoded` does) and a malformed escape is
/// kept verbatim instead of failing.
pub fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => match hex_pair(bytes[i + 1], bytes[i + 2]) {
                Some(byte) => {
                    out.push(byte);
                    i += 3;
                }
                None => {
                    out.push(b'%');
                    i += 1;
                }
            },
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_pair(high: u8, low: u8) -> Option<u8> {
    fn digit(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    }
    Some(digit(high)? * 16 + digit(low)?)
}

/// Builds the body of a `application/x-www-form-urlencoded` request.
pub fn form_body(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

// / Builds the query string of a URL.
pub fn query_string(pairs: &[(String, String)]) -> String {
    form_body(pairs)
}

// / Parses a query string into its key/value pairs (percent-decoded).
pub fn parse_query(query: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for chunk in query.split('&') {
        if chunk.is_empty() {
            continue;
        }
        match chunk.split_once('=') {
            Some((k, v)) => {
                out.insert(percent_decode(k), percent_decode(v));
            }
            None => {
                out.insert(percent_decode(chunk), String::new());
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Fingerprints and masking
// ---------------------------------------------------------------------------

// /sha16 (the first 16 hex characters of the SHA-256) of a value.
///
// / It identifies a secret without revealing it: it is what the CLI prints
// / instead of the token itself.
pub fn sha16_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(data);
    digest
        .iter()
        .take(8)
        .map(|b| format!("{:02x}", b))
        .collect::<String>()
}

// / Masks a secret: **not a single character** of it is shown, only its sha16
// / fingerprint so the operator can still tell two secrets apart.
pub fn mask_secret(value: &str) -> String {
    if value.is_empty() {
        return "(empty)".to_string();
    }
    format!("(hidden, sha16 {})", sha16_hex(value.as_bytes()))
}

// / Shows a client id in a readable but unambiguous way (it is an identifier,
// /not a secret).
pub fn mask_client_id(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.is_empty() {
        return "(empty)".to_string();
    }
    if chars.len() <= 18 {
        return format!("(hidden, sha16 {})", sha16_hex(value.as_bytes()));
    }
    let head: String = chars.iter().take(10).collect();
    let tail: String = chars.iter().skip(chars.len() - 8).collect();
    format!("{}...{}", head, tail)
}

// ---------------------------------------------------------------------------
// The redirect URL
// ---------------------------------------------------------------------------

// / What the owner pasted after approving the consent screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedirectOutcome {
    // / A usable authorization code (and the state, when the input carried it).
    Code {
        // /The authorization code.
        code: String,
        // / The CSRF state echoed by Google, when present.
        state: Option<String>,
    },
    // / Google refused: the owner denied the access or the code is not valid.
    Error {
        /// The OAuth error code (`access_denied`, `invalid_scope`, ...).
        error: String,
        // / The human readable description, when Google sent one.
        description: Option<String>,
        // / The CSRF state echoed by Google, when present.
        state: Option<String>,
    },
    // / The input is not a redirect URL at all.
    Invalid {
        // / Why the input could not be used.
        detail: String,
    },
}

// / Parses a full redirect URL (the one Google sent the browser to) and
// / extracts the authorization code or the error.
///
// / It understands the shape Google actually uses:
/// `http://localhost/?code=...&scope=...&state=...&authuser=0`, with the
// / parameters in any order and percent-encoded.
pub fn parse_redirect_url(input: &str) -> RedirectOutcome {
    let raw = input.trim();
    if raw.is_empty() {
        return RedirectOutcome::Invalid {
            detail: "the input is empty".to_string(),
        };
    }
    // A fragment is never used by the OAuth redirect, but dropping it is
    // harmless and makes the parser tolerant with copy/paste.
    let raw = raw.split('#').next().unwrap_or(raw);
    let query = if let Some(idx) = raw.find('?') {
        &raw[idx + 1..]
    } else if raw.contains("://") {
        ""
    } else if raw.contains('=') {
        raw
    } else {
        return RedirectOutcome::Invalid {
            detail: "this is not a redirect URL (no query string found)".to_string(),
        };
    };
    let params = parse_query(query);
    let state = params.get("state").filter(|s| !s.is_empty()).cloned();
    if let Some(error) = params.get("error").filter(|e| !e.is_empty()) {
        return RedirectOutcome::Error {
            error: error.clone(),
            description: params
                .get("error_description")
                .filter(|d| !d.is_empty())
                .cloned(),
            state,
        };
    }
    match params.get("code").filter(|c| !c.is_empty()) {
        Some(code) => RedirectOutcome::Code {
            code: code.clone(),
            state,
        },
        None => RedirectOutcome::Invalid {
            detail: "the redirect URL carries neither a code nor an error".to_string(),
        },
    }
}

// / Parses what the owner pasted: either a full redirect URL or a bare
/// authorization code.
pub fn parse_authorization_input(input: &str) -> RedirectOutcome {
    let raw = input.trim();
    if raw.is_empty() {
        return RedirectOutcome::Invalid {
            detail: "the input is empty".to_string(),
        };
    }
    if raw.contains("://") || raw.contains('=') {
        return parse_redirect_url(raw);
    }
    RedirectOutcome::Code {
        code: raw.to_string(),
        state: None,
    }
}

/// Returns the origin (`scheme://authority`) of a loopback redirect URL.
///
/// Google requires the `redirect_uri` of the exchange to match EXACTLY the
// / one of the authorization requests.  When the owner pastes the whole
// / redirect URL, the origin of that URL is the one that was really used, so
// / the exchange has to repeat it (port included).
///
// / Only loopback HTTP origins are accepted: the redirect URI travels to
// / Google's token endpoint, and an arbitrary host must never be forwarded.
pub fn loopback_origin(input: &str) -> Option<String> {
    let raw = input.trim();
    let (scheme, rest) = raw.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return None;
    }
    let host = authority
        .rsplit_once(':')
        .map(|(h, _)| h)
        .unwrap_or(authority);
    let host = host.trim_matches(|c| c == '[' || c == ']');
    let is_loopback = host.eq_ignore_ascii_case("localhost")
        || host == "127.0.0.1"
        || host == "::1"
        || host.starts_with("127.");
    if is_loopback {
        Some(format!("{}://{}", scheme.to_ascii_lowercase(), authority))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// The requests
// ---------------------------------------------------------------------------

// /The OAuth client configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientConfig {
    // / The OAuth client id (a WEB client: it has a secret).
    pub client_id: String,
    // / The OAuth client secret (may be empty for an installed client).
    pub client_secret: String,
    // / The redirect URI registered in the Cloud console.
    pub redirect_uri: String,
    // /The requested scope.
    pub scope: String,
    // / The endpoint that exchanges and refreshes the tokens.
    pub token_url: String,
    // / The endpoint that proves that the new token works against Drive.
    pub drive_url: String,
}

impl Default for ClientConfig {
    fn default() -> Self {
        ClientConfig {
            client_id: String::new(),
            client_secret: String::new(),
            redirect_uri: DEFAULT_REDIRECT_URI.to_string(),
            scope: DEFAULT_SCOPE.to_string(),
            token_url: TOKEN_URL.to_string(),
            drive_url: DRIVE_ABOUT_URL.to_string(),
        }
    }
}

impl ClientConfig {
    // / The configuration of the client, with the endpoints of the bank.
    ///
    // / The endpoints can be moved with the environment (the bank needs a
    // /fake Google on localhost); in production they are the ones of Google.
    pub fn from_cli(cli: &Cli, client_id: String, client_secret: String) -> Self {
        ClientConfig {
            client_id,
            client_secret,
            redirect_uri: cli.redirect_uri.clone(),
            scope: cli.scope.clone(),
            token_url: endpoint_override(ENV_TOKEN_URL, TOKEN_URL),
            drive_url: endpoint_override(ENV_DRIVE_URL, DRIVE_ABOUT_URL),
        }
    }
}

// / An endpoint of the environment, or the real one.
fn endpoint_override(name: &str, default: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => value,
        _ => default.to_string(),
    }
}

/// The fields of the `grant_type=refresh_token` request.
pub fn refresh_token_request(
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> Vec<(String, String)> {
    let mut pairs = vec![
        ("grant_type".to_string(), "refresh_token".to_string()),
        ("client_id".to_string(), client_id.to_string()),
        ("refresh_token".to_string(), refresh_token.to_string()),
    ];
    if !client_secret.is_empty() {
        pairs.push(("client_secret".to_string(), client_secret.to_string()));
    }
    pairs
}

/// The fields of the `grant_type=authorization_code` request.
pub fn authorization_code_request(
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
) -> Vec<(String, String)> {
    let mut pairs = vec![
        ("grant_type".to_string(), "authorization_code".to_string()),
        ("code".to_string(), code.to_string()),
        ("redirect_uri".to_string(), redirect_uri.to_string()),
        ("client_id".to_string(), client_id.to_string()),
    ];
    if !client_secret.is_empty() {
        pairs.push(("client_secret".to_string(), client_secret.to_string()));
    }
    pairs
}

// / Builds THE authorization URL: exactly one, with exactly one
/// `redirect_uri`.
pub fn build_authorization_url(
    client_id: &str,
    scope: &str,
    redirect_uri: &str,
    state: &str,
) -> String {
    let pairs = vec![
        ("client_id".to_string(), client_id.to_string()),
        ("response_type".to_string(), "code".to_string()),
        ("scope".to_string(), scope.to_string()),
        ("access_type".to_string(), "offline".to_string()),
        ("prompt".to_string(), "consent".to_string()),
        ("state".to_string(), state.to_string()),
        ("redirect_uri".to_string(), redirect_uri.to_string()),
    ];
    format!("{}?{}", AUTH_URL, query_string(&pairs))
}

// / Generates an unpredictable CSRF state for the authorization request.
pub fn generate_state() -> String {
    use base64::Engine as _;
    use ring::rand::SecureRandom;

    let mut bytes = [0u8; 16];
    let rng = ring::rand::SystemRandom::new();
    if rng.fill(&mut bytes).is_err() {
        // The system CSPRNG never fails, but a tool must not panic because of
        // it: fall back to the clock and the pid.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        bytes[..8].copy_from_slice(&nanos.to_le_bytes());
        bytes[8..].copy_from_slice(&(std::process::id() as u64).to_le_bytes());
    }
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

// ---------------------------------------------------------------------------
// The answers of the token endpoint
// ---------------------------------------------------------------------------

// /What the token endpoint answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenOutcome {
    // / The request succeeded: here is the access token.
    Access {
        // / The access token (Bearer).
        access_token: String,
        // / The refresh token, when Google issued one.
        refresh_token: Option<String>,
        // / The lifetime of the access token, in seconds.
        expires_in: Option<u64>,
    },
    // / Google responded with an OAuth error.
    Error {
        // /The OAuth error code.
        error: String,
        // / The human readable description, when Google sent one.
        description: String,
    },
    // / The answer was not usable.
    Malformed {
        // / What was wrong with the answer.
        detail: String,
    },
}

// / The answer of the token endpoint, as Google sends it.
#[derive(Debug, Clone, Default, Deserialize)]
struct TokenPayload {
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

// / Reads the answer of the token endpoint (pure: no network involved).
pub fn parse_token_response(status: u16, body: &str) -> TokenOutcome {
    let payload: TokenPayload = match serde_json::from_str(body) {
        Ok(p) => p,
        Err(e) => {
            return TokenOutcome::Malformed {
                detail: format!("the token endpoint did not answer JSON: {}", e),
            }
        }
    };
    if let Some(error) = payload.error.filter(|e| !e.is_empty()) {
        return TokenOutcome::Error {
            error,
            description: payload.error_description.unwrap_or_default(),
        };
    }
    match payload.access_token.filter(|t| !t.is_empty()) {
        Some(access_token) => TokenOutcome::Access {
            access_token,
            refresh_token: payload.refresh_token.filter(|t| !t.is_empty()),
            expires_in: payload.expires_in,
        },
        None => TokenOutcome::Malformed {
            detail: format!(
                "the token endpoint did not return an access_token (HTTP {})",
                status
            ),
        },
    }
}

// / The verdict about a refresh token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenStatus {
    // / The refresh token works: the endpoint returned an access token.
    Ok {
        // / The sha16 of the access token that was obtained.
        access_token_fingerprint: String,
    },
    /// The refresh token is dead: Google answered `invalid_grant`.
    Revoked {
        // / What Google answered (without any secret).
        detail: String,
    },
    // / There was nothing to test, or the grant expired.
    Expired {
        // / What Google answered (without any secret).
        detail: String,
    },
    // / The state of the credential could not be determined.
    Unknown {
        // / Why the state is unknown.
        detail: String,
    },
}

impl TokenStatus {
    /// The short label used by the CLI (`OK`, `REVOKED`, ...).
    pub fn label(&self) -> &'static str {
        match self {
            TokenStatus::Ok { .. } => "OK",
            TokenStatus::Revoked { .. } => "REVOKED",
            TokenStatus::Expired { .. } => "EXPIRED",
            TokenStatus::Unknown { .. } => "UNKNOWN",
        }
    }

    // / True when the credential has to be renewed.
    pub fn needs_renewal(&self) -> bool {
        !matches!(self, TokenStatus::Ok { .. })
    }
}

// /Classifies the response of a refresh request (pure: no network involved).
///
/// * `invalid_grant` => `REVOKED`: the refresh token is dead (Google says
// / "Token has been expired or revoked").  It needs a new authorization.
/// * `expired_token`, or a description that only mentions the expiry =>
///   `EXPIRED`.
/// * anything else (network, `invalid_client`, HTTP 5xx, garbage) =>
///   `UNKNOWN`: the state of the credential is simply not known.
pub fn classify_refresh_response(status: u16, body: &str, secretos: &[&str]) -> TokenStatus {
    match parse_token_response(status, body) {
        TokenOutcome::Access { access_token, .. } => TokenStatus::Ok {
            access_token_fingerprint: sha16_hex(access_token.as_bytes()),
        },
        TokenOutcome::Error { error, description } => {
            // The detail is PRINTED (in the CLI and in the JSON): the
            // description of Google is free text, so it is filtered.
            let detail = if description.is_empty() {
                error.clone()
            } else {
                format!("{}: {}", error, redact(&description, secretos))
            };
            if error == "invalid_grant" {
                let lower = description.to_ascii_lowercase();
                if lower.contains("expired") && !lower.contains("revoked") {
                    TokenStatus::Expired { detail }
                } else {
                    TokenStatus::Revoked { detail }
                }
            } else if error == "expired_token" {
                TokenStatus::Expired { detail }
            } else {
                TokenStatus::Unknown { detail }
            }
        }
        TokenOutcome::Malformed { detail } => TokenStatus::Unknown { detail },
    }
}

// ---------------------------------------------------------------------------
// The transportation
// ---------------------------------------------------------------------------

/// A raw HTTP answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    // /The HTTP status code.
    pub status: u16,
    // / The body, decoded as UTF-8 (lossy).
    pub body: String,
}

// / Everything this crate needs from the network.  It is a trait so the
// /exchange logic can be tested without a single packet.
pub trait Transport {
    /// POSTs a form-encoded body.
    fn post_form(&self, url: &str, form: &str) -> Result<HttpResponse>;
    // / GETs a URL with a Bearer token.
    fn get_bearer(&self, url: &str, token: &str) -> Result<HttpResponse>;
}

/// The real transport: `ureq` over TLS.
pub struct HttpTransport {
    agent: ureq::Agent,
}

impl HttpTransport {
    /// Builds a transport whose operations are bounded by `timeout`.
    pub fn new(timeout: Duration) -> Self {
        let connect = if timeout < Duration::from_secs(15) {
            timeout
        } else {
            Duration::from_secs(15)
        };
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .timeout_connect(Some(connect))
            // The OAuth errors come with a 4xx and a JSON body: they must be
            // read, not turned into a transport error.
            .http_status_as_error(false)
            .build();
        HttpTransport {
            agent: ureq::Agent::new_with_config(config),
        }
    }
}

impl Transport for HttpTransport {
    fn post_form(&self, url: &str, form: &str) -> Result<HttpResponse> {
        let response = self
            .agent
            .post(url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .send(form.as_bytes())
            .map_err(|e| Error::Transport(describe_transport_error(e)))?;
        read_response(response)
    }

    fn get_bearer(&self, url: &str, token: &str) -> Result<HttpResponse> {
        let response = self
            .agent
            .get(url)
            .header("Authorization", &format!("Bearer {}", token))
            .call()
            .map_err(|e| Error::Transport(describe_transport_error(e)))?;
        read_response(response)
    }
}

fn read_response(response: ureq::http::Response<ureq::Body>) -> Result<HttpResponse> {
    let status = response.status().as_u16();
    let mut body = response.into_body();
    let bytes = body
        .read_to_vec()
        .map_err(|e| Error::Transport(format!("could not read the answer: {}", e)))?;
    Ok(HttpResponse {
        status,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

fn describe_transport_error(error: ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(code) => format!("HTTP {}", code),
        ureq::Error::Timeout(t) => format!("timeout ({})", t),
        ureq::Error::HostNotFound => "the host could not be resolved (no DNS?)".to_string(),
        ureq::Error::ConnectionFailed => "the connection failed".to_string(),
        ureq::Error::BadUri(uri) => format!("bad URL: {}", uri),
        other => format!("{}", other),
    }
}

// / How the retries are spaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    // / How many attempts in total (1 means "no retry").
    pub attempts: u32,
    // / The delay of the first retry.
    pub base_delay: Duration,
    // / The ceiling of the delay.
    pub max_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy {
            attempts: 3,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(8),
        }
    }
}

// / The delay before the given attempt (1 = the first retry).
pub fn backoff_delay(policy: &RetryPolicy, attempt: u32) -> Duration {
    let shift = attempt.saturating_sub(1).min(16);
    let delay = policy.base_delay.saturating_mul(1u32 << shift);
    if delay > policy.max_delay {
        policy.max_delay
    } else {
        delay
    }
}

// / Runs an operation, retrying the failures that may be transient.
///
// / A server error (HTTP 5xx) and a transport failure are retried with an
// /exponential backoff.  An OAuth error (HTTP 4xx) is NOT retried: it is
// / deterministic and retrying it only wastes the owner's time.
pub fn with_retry<F>(policy: &RetryPolicy, mut operation: F) -> Result<HttpResponse>
where
    F: FnMut() -> Result<HttpResponse>,
{
    let attempts = policy.attempts.max(1);
    let mut last: Option<Error> = None;
    for attempt in 1..=attempts {
        match operation() {
            Ok(response) => {
                if response.status >= 500 && attempt < attempts {
                    std::thread::sleep(backoff_delay(policy, attempt));
                    continue;
                }
                return Ok(response);
            }
            Err(error) => {
                let retryable = matches!(error, Error::Transport(_));
                last = Some(error);
                if !retryable || attempt >= attempts {
                    break;
                }
                std::thread::sleep(backoff_delay(policy, attempt));
            }
        }
    }
    Err(last.unwrap_or_else(|| Error::Transport("the request failed".to_string())))
}

// / POSTs a form with the retry policy applied.
pub fn post_form_with_retry<T: Transport + ?Sized>(
    transport: &T,
    url: &str,
    form: &str,
    policy: &RetryPolicy,
) -> Result<HttpResponse> {
    with_retry(policy, || transport.post_form(url, form))
}

// / GETs a protected URL with the retry policy applied.
pub fn get_bearer_with_retry<T: Transport + ?Sized>(
    transport: &T,
    url: &str,
    token: &str,
    policy: &RetryPolicy,
) -> Result<HttpResponse> {
    with_retry(policy, || transport.get_bearer(url, token))
}

// ---------------------------------------------------------------------------
// The exchange (the logic, apart from the transport)
// ---------------------------------------------------------------------------

// / An access token and its lifetime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessToken {
    // / The access token (Bearer).
    pub access_token: String,
    // / The lifetime of the token, in seconds.
    pub expires_in: u64,
}

// / The result of exchanging an authorization code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    // / The new refresh token (this is what gets stored).
    pub refresh_token: String,
    // / The access token that came with it.
    pub access_token: String,
    // / The lifetime of the access token, in seconds.
    pub expires_in: u64,
}

// /Exchanges an authorization code for a refresh token.
///
// / The logic (what to send and how to read the answer) lives here; the
// / transport is injected, so this function is testable without a network.
pub fn exchange_authorization_code<T: Transport + ?Sized>(
    transport: &T,
    config: &ClientConfig,
    code: &str,
    redirect_uri: &str,
    policy: &RetryPolicy,
) -> Result<Grant> {
    let form = form_body(&authorization_code_request(
        &config.client_id,
        &config.client_secret,
        code,
        redirect_uri,
    ));
    let response = post_form_with_retry(transport, &config.token_url, &form, policy)?;
    match parse_token_response(response.status, &response.body) {
        TokenOutcome::Access {
            access_token,
            refresh_token,
            expires_in,
        } => {
            let refresh_token = refresh_token.ok_or_else(|| {
                Error::OAuth(
                    "Google did not return a refresh_token. The account was probably already \\
                     authorized for this client: revoke the access at \\
                     https://myaccount.google.com/permissions and run it again."
                        .to_string(),
                )
            })?;
            Ok(Grant {
                refresh_token,
                access_token,
                expires_in: expires_in.unwrap_or(3600),
            })
        }
        TokenOutcome::Error { error, description } => {
            // The secret AND the code are redacted: the description of
            // Google is free text and can echo a parameter of the request.
            Err(Error::OAuth(describe_oauth_error(
                &error,
                &description,
                &[&config.client_secret, code],
            )))
        }
        TokenOutcome::Malformed { detail } => Err(Error::Transport(detail)),
    }
}

// / Turns a refresh token into an access token.
pub fn refresh_access_token<T: Transport + ?Sized>(
    transport: &T,
    config: &ClientConfig,
    refresh_token: &str,
    policy: &RetryPolicy,
) -> Result<AccessToken> {
    let form = form_body(&refresh_token_request(
        &config.client_id,
        &config.client_secret,
        refresh_token,
    ));
    let response = post_form_with_retry(transport, &config.token_url, &form, policy)?;
    match parse_token_response(response.status, &response.body) {
        TokenOutcome::Access {
            access_token,
            expires_in,
            ..
        } => Ok(AccessToken {
            access_token,
            expires_in: expires_in.unwrap_or(3600),
        }),
        TokenOutcome::Error { error, description } => {
            // The secret AND the refresh token are redacted (the
            // description of Google is free text).
            Err(Error::OAuth(describe_oauth_error(
                &error,
                &description,
                &[&config.client_secret, refresh_token],
            )))
        }
        TokenOutcome::Malformed { detail } => Err(Error::Transport(detail)),
    }
}

// /Proves that a token really works against the Drive API.
///
/// The body of the answer is never shown: `/drive/v3/about` carries the
// /e-mail and the name of the owner.
pub fn check_drive_access<T: Transport + ?Sized>(
    transport: &T,
    drive_url: &str,
    access_token: &str,
    policy: &RetryPolicy,
) -> Result<()> {
    let response = get_bearer_with_retry(transport, drive_url, access_token, policy)?;
    if response.status == 200 {
        return Ok(());
    }
    Err(Error::OAuth(format!(
        "Drive refused the new token (HTTP {})",
        response.status
    )))
}

// / The maximum length of an error message that is shown.
const MAX_ERROR: usize = 200;

// / The shapes of the tokens that must NEVER reach a log or a report.
///
/// MEASURED (2026-12-07, revision): the `error_description` of Google is FREE
// / TEXT (its error server writes it) and can echo the value of a parameter of
// /the request.  These are the shapes of the tokens of this project.
const PATRONES_TOKEN: [&str; 6] = [
    "ya29.",
    "1//",
    "4/0A",
    "ghp_",
    "mdaemon_sk_live_",
    "GOCSPX-",
];

// / Redacts a message that comes from outside (the error of Google): the
// / secrets that we know AND the shapes of a token are removed, and the
/// message is cut.
///
// / MEASURED (2026-12-07, revision): the Google description was printed
// / AS IS and is free text: it can carry the value of a parameter of the
/// peticion (el `client_secret`, un token).  Ahora se filtra.
pub fn redact(texto: &str, secretos: &[&str]) -> String {
    let mut out = texto.to_string();
    for secreto in secretos {
        if !secreto.is_empty() {
            out = out.replace(secreto, "[redactado]");
        }
    }
    for patron in PATRONES_TOKEN {
        out = redact_por_patron(&out, patron);
    }
    if out.chars().count() > MAX_ERROR {
        out = out.chars().take(MAX_ERROR).collect::<String>() + "...";
    }
    out
}

// / Replaces what follows a pattern (up to a space or a punctuation).
fn redact_por_patron(texto: &str, patron: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(pos) = resto.find(patron) {
        out.push_str(&resto[..pos + patron.len()]);
        let cola = &resto[pos + patron.len()..];
        let fin = cola
            .find(|c: char| c.is_whitespace() || ",;'\"()[]{}".contains(c))
            .unwrap_or(cola.len());
        out.push_str("[redactado]");
        resto = &cola[fin..];
    }
    out.push_str(resto);
    out
}

// / The error of Google, with the description FILTERED.
fn describe_oauth_error(error: &str, description: &str, secretos: &[&str]) -> String {
    if description.is_empty() {
        error.to_string()
    } else {
        format!("{}: {}", error, redact(description, secretos))
    }
}

// ---------------------------------------------------------------------------
// The credential file
// ---------------------------------------------------------------------------

/// The credential file of the Drive client (an `authorized_user` one).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credential {
    /// The kind of credential (`authorized_user`).
    #[serde(rename = "type", default)]
    pub kind: String,
    // /The OAuth client id.
    #[serde(default)]
    pub client_id: String,
    // / The OAuth client secret (it is empty for an installed client).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub client_secret: String,
    // /The refresh token.
    #[serde(default)]
    pub refresh_token: String,
    // / Every other field of the file, preserved verbatim.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Credential {
    // / The JSON that gets written to the file.
    pub fn to_value(&self) -> Result<Value> {
        let mut copy = self.clone();
        copy.kind = "authorized_user".to_string();
        serde_json::to_value(&copy)
            .map_err(|e| Error::Io(format!("could not serialize the credential: {}", e)))
    }
}

// /Reads the credential file.
pub fn read_credential(path: &Path) -> Result<Credential> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| io_error(&format!("could not read {}", path.display()), e))?;
    let credential: Credential = serde_json::from_str(&raw).map_err(|e| {
        Error::Config(format!(
            "{} is not a valid credential file: {}",
            path.display(),
            e
        ))
    })?;
    if credential.kind != "authorized_user" {
        return Err(Error::Config(format!(
            "{} holds a '{}' credential; only 'authorized_user' is supported",
            path.display(),
            credential.kind
        )));
    }
    Ok(credential)
}

// / Writes the credential file atomically, with mode 0600.
///
// / The file is written to a temporary name in the same directory, flushed and
// / renamed over the old one: if the process dies in the middle, the previous
// / (working) credential is still there, untouched.
pub fn write_credential_atomic(path: &Path, credential: &Credential) -> Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| Error::Io(format!("{} has no parent directory", path.display())))?;
    std::fs::create_dir_all(directory)
        .map_err(|e| io_error(&format!("could not create {}", directory.display()), e))?;
    let body = serde_json::to_string_pretty(&credential.to_value()?)
        .map_err(|e| Error::Io(format!("could not serialize the credential: {}", e)))?;
    let temporary = temporary_path_for(path);
    let outcome = write_temporary(&temporary, body.as_bytes())
        .and_then(|()| std::fs::rename(&temporary, path))
        .map_err(|e| Error::Io(format!("could not install {}: {}", path.display(), e)));
    if outcome.is_err() {
        let _ = std::fs::remove_file(&temporary);
    } else {
        sync_directory(directory);
    }
    outcome
}

fn write_temporary(temporary: &Path, body: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(temporary)?;
    file.write_all(body)?;
    file.flush()?;
    file.sync_all()?;
    drop(file);
    set_private_mode(temporary)
}

#[cfg(unix)]
fn set_private_mode(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

# [cfg(not(unix))]
fn set_private_mode(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

fn sync_directory(directory: &Path) {
    if let Ok(handle) = std::fs::File::open(directory) {
        let _ = handle.sync_all();
    }
}

fn temporary_path_for(path: &Path) -> PathBuf {
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| CREDENTIALS_FILE.to_string());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    directory.join(format!(".{}.tmp.{}.{}", name, std::process::id(), stamp))
}

// ---------------------------------------------------------------------------
// The command line
// ---------------------------------------------------------------------------

// / What the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    // / Check whether the current refresh token still works.
    Verify,
    // /Walk the OAuth flow and renew the credential.
    Authorize,
    // / Extract the code of a redirect URL.
    Token(String),
    // / Print the usage.
    Help,
    // / Print the version.
    Version,
}

// /The parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    // / The command.
    pub command: Command,
    // / The state directory (when it was given explicitly).
    pub state_dir: Option<String>,
    // / The credential file (when it was given explicitly).
    pub credentials: Option<String>,
    // / The OAuth client id (when it was given explicitly).
    pub client_id: Option<String>,
    // / The OAuth client secret (when it was given explicitly).
    pub client_secret: Option<String>,
    // / A file that holds the OAuth client secret (it never goes to argv).
    pub client_secret_file: Option<String>,
    // /The redirect URI.
    pub redirect_uri: String,
    // /The requested scope.
    pub scope: String,
    // / The authorization code (when it was given explicitly).
    pub code: Option<String>,
    // / A file that holds the authorization code (it never goes to argv).
    pub code_file: Option<String>,
    // /Print the result as JSON.
    pub json: bool,
    // / The timeout of every network operation.
    pub timeout: Duration,
}

impl Default for Cli {
    fn default() -> Self {
        Cli {
            command: Command::Help,
            state_dir: None,
            credentials: None,
            client_id: None,
            client_secret: None,
            client_secret_file: None,
            redirect_uri: DEFAULT_REDIRECT_URI.to_string(),
            scope: DEFAULT_SCOPE.to_string(),
            code: None,
            code_file: None,
            json: false,
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
        }
    }
}

// / The usage of the tool.
pub const USAGE: &str = "md-drive-oauth - renueva la credencial de Google Drive de MegaDaemon

USO:
    md-drive-oauth verificar
    md-drive-oauth autorizar
    md-drive-oauth token <URL>

COMANDOS:
    verificar     Comprueba si el refresh_token actual sigue sirviendo.
                  Responde OK, EXPIRED o REVOKED.
    autorizar     Imprime UNA url de autorizacion, espera el codigo, lo canjea
                  y guarda el refresh_token nuevo en el fichero de credenciales
                  (0600).  Si el token actual funciona, dice NO HACE FALTA.
    token <URL>   Extrae el codigo (o el error) de una url de redireccion.

OPCIONES:
    --state-dir DIR      directorio de estado (por defecto /data/adb/megadaemon/state)
    --credentials FILE   fichero de credenciales exacto
    --client-id ID       cliente OAuth (si no, se lee del fichero de credenciales)
    --client-secret S    secreto del cliente (nunca se imprime)
    --client-secret-file F  fichero 0600 con el secreto (NO va en argv)
    --code-file F        fichero con el codigo de autorizacion (NO va en argv)
    --redirect-uri URI   uri de redireccion (por defecto http://localhost)
    --scope SCOPE        scope pedido (por defecto https://www.googleapis.com/auth/drive)
    --code CODE          codigo de autorizacion (no espera la entrada)
    --timeout-s SECONDS  timeout de cada operacion de red (por defecto 30)
    --json               imprime el resultado en JSON
    -h, --help           esta ayuda
    -V, --version        la version

NUNCA se imprime el refresh_token, el client_secret ni el token de acceso:
solo su huella sha16.  OJO: lo que va en la linea de comandos queda en
/proc/*/cmdline: para el secreto y para el codigo usa las variantes -file.";

// / Parses the command line.
pub fn parse_args(args: &[String]) -> Result<Cli> {
    let mut cli = Cli::default();
    let mut positional: Vec<String> = Vec::new();
    let mut index = 0usize;
    while index < args.len() {
        let argument = args[index].clone();
        if argument == "--" {
            positional.extend(args[index + 1..].iter().cloned());
            break;
        }
        if let Some(rest) = argument.strip_prefix("--") {
            let (name, inline) = match rest.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (rest, None),
            };
            match name {
                "state-dir" => cli.state_dir = Some(option_value(args, &mut index, name, inline)?),
                "credentials" => {
                    cli.credentials = Some(option_value(args, &mut index, name, inline)?)
                }
                "client-id" => cli.client_id = Some(option_value(args, &mut index, name, inline)?),
                "client-secret" => {
                    cli.client_secret = Some(option_value(args, &mut index, name, inline)?)
                }
                "client-secret-file" => {
                    cli.client_secret_file = Some(option_value(args, &mut index, name, inline)?)
                }
                "redirect-uri" => cli.redirect_uri = option_value(args, &mut index, name, inline)?,
                "scope" => cli.scope = option_value(args, &mut index, name, inline)?,
                "code" => cli.code = Some(option_value(args, &mut index, name, inline)?),
                "code-file" => cli.code_file = Some(option_value(args, &mut index, name, inline)?),
                "timeout-s" => {
                    let raw = option_value(args, &mut index, name, inline)?;
                    let seconds: u64 = raw.trim().parse().map_err(|_| {
                        Error::Usage(format!("--timeout-s needs a number of seconds: {}", raw))
                    })?;
                    if seconds == 0 {
                        return Err(Error::Usage(
                            "--timeout-s must be greater than zero".to_string(),
                        ));
                    }
                    cli.timeout = Duration::from_secs(seconds);
                }
                "json" => cli.json = true,
                "help" => {
                    cli.command = Command::Help;
                    return Ok(cli);
                }
                "version" => {
                    cli.command = Command::Version;
                    return Ok(cli);
                }
                other => {
                    return Err(Error::Usage(format!("unknown option: --{}", other)));
                }
            }
        } else if argument.starts_with('-') && argument.len() > 1 {
            match argument.as_str() {
                "-h" => {
                    cli.command = Command::Help;
                    return Ok(cli);
                }
                "-V" => {
                    cli.command = Command::Version;
                    return Ok(cli);
                }
                other => return Err(Error::Usage(format!("unknown option: {}", other))),
            }
        } else {
            positional.push(argument);
        }
        index += 1;
    }

    let command = match positional.first().map(|s| s.as_str()) {
        Some("verificar") => Command::Verify,
        Some("autorizar") => Command::Authorize,
        Some("token") => {
            let url = positional
                .get(1)
                .cloned()
                .ok_or_else(|| Error::Usage("'token' needs the full redirect URL".to_string()))?;
            Command::Token(url)
        }
        Some("help") => Command::Help,
        Some("version") => Command::Version,
        Some(other) => return Err(Error::Usage(format!("unknown command: {}", other))),
        None => {
            if positional.is_empty() {
                return Err(Error::Usage("no command given (try --help)".to_string()));
            }
            Command::Help
        }
    };
    if positional.len() > 2 {
        return Err(Error::Usage(format!(
            "too many arguments: {}",
            positional[2..].join(" ")
        )));
    }
    cli.command = command;
    Ok(cli)
}

fn option_value(
    args: &[String],
    index: &mut usize,
    name: &str,
    inline: Option<String>,
) -> Result<String> {
    match inline {
        Some(value) => Ok(value),
        None => {
            *index += 1;
            args.get(*index)
                .cloned()
                .ok_or_else(|| Error::Usage(format!("--{} needs a value", name)))
        }
    }
}

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

// -----------------------------------------------------------------------------
// The secret and the code
// ---------------------------------------------------------------------------

// / The client secret to use.
///
// / The file wins over the command line: whatever goes in the command line
/// ends up in `/proc/*/cmdline`, where anybody of the device can read it.
pub fn resolve_client_secret(cli: &Cli, fallback: &str) -> Result<String> {
    if let Some(path) = &cli.client_secret_file {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| io_error(&format!("could not read {}", path), e))?;
        let secret = raw.trim().to_string();
        if secret.is_empty() {
            return Err(Error::Config(format!("{} is empty", path)));
        }
        return Ok(secret);
    }
    match &cli.client_secret {
        Some(secret) => Ok(secret.clone()),
        None => Ok(fallback.to_string()),
    }
}

// / The authorization code, when it was given in advance (by file or option).
///
// / The file wins over the command line, for the same reason as the secret.
pub fn resolve_code(cli: &Cli) -> Result<Option<String>> {
    if let Some(path) = &cli.code_file {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| io_error(&format!("could not read {}", path), e))?;
        let code = raw.trim().to_string();
        if code.is_empty() {
            return Err(Error::Config(format!("{} is empty", path)));
        }
        return Ok(Some(code));
    }
    match &cli.code {
        Some(code) => Ok(Some(code.clone())),
        None => Ok(None),
    }
}

// /Where the credential file is and where the state directory is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    // /The state directory.
    pub state_dir: PathBuf,
    // /The credential file.
    pub credentials: PathBuf,
}

// / Resolves the state directory and the credential file.
///
/// The daemon reads `MEGADAEMON_GDRIVE_CREDENTIALS` first (see
/// `rust-core/src/google_auth.rs`), so the credential we renew has to be the
/// very same file, even when `--state-dir` points somewhere else.
pub fn resolve_paths(
    cli: &Cli,
    env_credentials: Option<&str>,
    env_state_dir: Option<&str>,
) -> Paths {
    let state_dir = match &cli.state_dir {
        Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
        _ => match env_state_dir {
            Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
            _ => PathBuf::from(DEFAULT_STATE_DIR),
        },
    };
    let credentials = match &cli.credentials {
        Some(path) if !path.trim().is_empty() => PathBuf::from(path),
        _ => match env_credentials {
            Some(path) if !path.trim().is_empty() => PathBuf::from(path),
            _ => state_dir.join(CREDENTIALS_FILE),
        },
    };
    Paths {
        state_dir,
        credentials,
    }
}

// / Where the credential is expected (the one we use, plus the other copies
// / that exists on the phone).  It is only reported: the secret is never copied
/// anywhere on its own.
pub fn expected_locations(paths: &Paths) -> String {
    let mut out = vec![paths.credentials.display().to_string()];
    for other in other_credential_locations(paths) {
        out.push(other.display().to_string());
    }
    out.join("\n  ")
}

// / The other places where a credential may live.  They are only reported.
pub fn other_credential_locations(paths: &Paths) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for candidate in OTHER_CREDENTIAL_LOCATIONS {
        let path = PathBuf::from(candidate);
        if path != paths.credentials && path.exists() {
            out.push(path);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The input and the output of the commands
// ---------------------------------------------------------------------------

// /Where the authorization code comes from.
pub trait CodeSource {
    // / Returns the raw material the owner pasted: a code or a full redirect
    /// URL.
    fn read(&mut self) -> Result<String>;
}

// / Reads the code from the standard input.
pub struct StdinSource;

impl CodeSource for StdinSource {
    fn read(&mut self) -> Result<String> {
        use std::io::BufRead;
        let mut line = String::new();
        let read = std::io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| io_error("could not read the code from stdin", e))?;
        if read == 0 {
            return Err(Error::Redirect(
                "nothing was pasted (the standard input ended)".to_string(),
            ));
        }
        let trimmed = line.trim().to_string();
        if trimmed.is_empty() {
            return Err(Error::Redirect("nothing was pasted".to_string()));
        }
        Ok(trimmed)
    }
}

// / Where the messages of the command go.
pub trait Sink {
    // / A message for the owner.
    fn message(&mut self, text: &str);
    // / The authorization URL the owner has to open.
    fn authorization_url(&mut self, url: &str);
}

// / Writes the messages as plain text.
pub struct TextSink;

impl Sink for TextSink {
    fn message(&mut self, text: &str) {
        println!("{}", text);
    }

    fn authorization_url(&mut self, url: &str) {
        println!("{}", url);
    }
}

// / Writes the messages as JSON lines (one object per line).
pub struct JsonSink;

impl Sink for JsonSink {
    fn message(&mut self, text: &str) {
        println!("{}", json!({ "event": "message", "text": text }));
    }

    fn authorization_url(&mut self, url: &str) {
        println!("{}", json!({ "event": "authorization_url", "url": url }));
    }
}

// ---------------------------------------------------------------------------
// The commands
// ---------------------------------------------------------------------------

/// The result of `verificar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyOutcome {
    // / The verdict.
    pub status: TokenStatus,
    // / The credential file that was checked.
    pub credentials_path: PathBuf,
    // / The client id that was used (it is an identifier, not a secret).
    pub client_id: String,
    // / The sha16 of the refresh token that was checked.
    pub refresh_token_fingerprint: String,
}

// / Checks whether the refresh token of the credential file still works.
pub fn run_verify<T: Transport + ?Sized>(
    transport: &T,
    cli: &Cli,
    paths: &Paths,
    policy: &RetryPolicy,
) -> Result<VerifyOutcome> {
    let credential = read_credential(&paths.credentials).map_err(|error| match error {
        Error::Io(detail) => Error::Io(format!(
            "{}\n  se espera la credencial en:\n  {}",
            detail,
            expected_locations(paths)
        )),
        other => other,
    })?;
    let client_id = match &cli.client_id {
        Some(id) if !id.trim().is_empty() => id.clone(),
        _ => credential.client_id.clone(),
    };
    if client_id.trim().is_empty() {
        return Err(Error::Config(format!(
            "the client id is unknown: pass --client-id or put it in {}",
            paths.credentials.display()
        )));
    }
    if credential.refresh_token.trim().is_empty() {
        return Ok(VerifyOutcome {
            status: TokenStatus::Expired {
                detail: format!(
                    "{} does not carry a refresh_token",
                    paths.credentials.display()
                ),
            },
            credentials_path: paths.credentials.clone(),
            client_id,
            refresh_token_fingerprint: String::new(),
        });
    }
    let client_secret = resolve_client_secret(cli, &credential.client_secret)?;
    let config = ClientConfig::from_cli(cli, client_id, client_secret);
    let form = form_body(&refresh_token_request(
        &config.client_id,
        &config.client_secret,
        &credential.refresh_token,
    ));
    let response = post_form_with_retry(transport, &config.token_url, &form, policy)?;
    Ok(VerifyOutcome {
        status: classify_refresh_response(
            response.status,
            &response.body,
            &[&credential.client_secret, &credential.refresh_token],
        ),
        credentials_path: paths.credentials.clone(),
        client_id: config.client_id,
        refresh_token_fingerprint: sha16_hex(credential.refresh_token.as_bytes()),
    })
}

/// The result of `autorizar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorizeOutcome {
    // / The current refresh token still works: nothing was asked and nothing
    // /was written.
    NotNeeded {
        // /The credential file.
        credentials_path: PathBuf,
        // / The sha16 of the refresh token that already worked.
        refresh_token_fingerprint: String,
    },
    // / A new credential was written.
    Renewed {
        // /The credential file.
        credentials_path: PathBuf,
        // / The sha16 of the new refresh token.
        refresh_token_fingerprint: String,
        // / The sha16 of the access token that provided the new token works.
        access_token_fingerprint: String,
        // / The size of the file that was written.
        bytes: u64,
    },
}

// / Walks the OAuth flow and renews the credential.
///
// / The order matters: the new token is validated against Drive BEFORE the
// / file is touched, so a failed exchange leaves the working credential
// / exactly as it was.
pub fn run_authorize<T: Transport + ?Sized, S: CodeSource + ?Sized, O: Sink + ?Sized>(
    transport: &T,
    source: &mut S,
    out: &mut O,
    cli: &Cli,
    paths: &Paths,
    policy: &RetryPolicy,
) -> Result<AuthorizeOutcome> {
    let existing = read_credential(&paths.credentials).ok();
    let client_id = match &cli.client_id {
        Some(id) if !id.trim().is_empty() => id.clone(),
        _ => existing
            .as_ref()
            .map(|c| c.client_id.clone())
            .unwrap_or_default(),
    };
    if client_id.trim().is_empty() {
        return Err(Error::Config(format!(
            "the client id is unknown: pass --client-id or put it in {}",
            paths.credentials.display()
        )));
    }
    let client_secret = resolve_client_secret(
        cli,
        &existing
            .as_ref()
            .map(|c| c.client_secret.clone())
            .unwrap_or_default(),
    )?;
    let config = ClientConfig::from_cli(cli, client_id, client_secret);

    // 1. IDEMPOTENCE: if the current refresh token works, there is nothing to
    // do and nothing is asked.
    if let Some(credential) = existing.as_ref() {
        if !credential.refresh_token.trim().is_empty() {
            let form = form_body(&refresh_token_request(
                &config.client_id,
                &config.client_secret,
                &credential.refresh_token,
            ));
            match post_form_with_retry(transport, &config.token_url, &form, policy) {
                Ok(response) => match classify_refresh_response(
                    response.status,
                    &response.body,
                    &[&config.client_secret, &credential.refresh_token],
                ) {
                    TokenStatus::Ok { .. } => {
                        out.message("NO HACE FALTA: el refresh_token actual sigue siendo valido.");
                        return Ok(AuthorizeOutcome::NotNeeded {
                            credentials_path: paths.credentials.clone(),
                            refresh_token_fingerprint: sha16_hex(
                                credential.refresh_token.as_bytes(),
                            ),
                        });
                    }
                    TokenStatus::Revoked { detail } => out.message(&format!(
                        "el refresh_token actual esta REVOCADO ({}): hace falta autorizar de nuevo.",
                        detail
                    )),
                    TokenStatus::Expired { detail } => out.message(&format!(
                        "el refresh_token actual ha EXPIRADO ({}): hace falta autorizar de nuevo.",
                        detail
                    )),
                    TokenStatus::Unknown { detail } => out.message(&format!(
                        "no se pudo comprobar el refresh_token actual ({}): se sigue con la autorizacion.",
                        detail
                    )),
                },
                Err(error) => out.message(&format!(
                    "no se pudo comprobar el refresh_token actual ({}): se sigue con la autorizacion.",
                    error
                )),
            }
        }
    }

    // 2. THE AUTHORIZATION URL: exactly one, with the redirect URI that is
    // really registered.
    let given_code = resolve_code(cli)?;
    let pending_state = match &given_code {
        Some(_) => None,
        None => {
            let state = generate_state();
            let url = build_authorization_url(
                &config.client_id,
                &config.scope,
                &config.redirect_uri,
                &state,
            );
            out.message(
                "Abre ESTA url en el navegador (con la cuenta de Google que quieras para Drive):",
            );
            out.authorization_url(&url);
            out.message(
                "Tras aprobar, copia el codigo (o la url entera de redireccion) y pegalo aqui:",
            );
            Some(state)
        }
    };

    // 3. THE CODE.
    let raw = match &given_code {
        Some(code) => code.clone(),
        None => source.read()?,
    };
    let (code, state) = match parse_authorization_input(&raw) {
        RedirectOutcome::Code { code, state } => (code, state),
        RedirectOutcome::Error {
            error, description, ..
        } => {
            // MEASURED (2026-12-07, revision): the description of a URL
            // redirect is written by the redirect server: it is text
            // free and can carry the value of a parameter.  It is filtered (the
            // client_secret and token forms; the authorization code
            // falls into pattern 4/0A).
            return Err(Error::OAuth(match description {
                Some(d) => format!("{}: {}", error, redact(&d, &[&config.client_secret])),
                None => error,
            }));
        }
        RedirectOutcome::Invalid { detail } => return Err(Error::Redirect(detail)),
    };
    // The state proves that the code comes from OUR authorization request.
    if let (Some(expected), Some(received)) = (&pending_state, &state) {
        if expected != received {
            return Err(Error::Redirect(
                "the state of the redirect URL does not match the one of the authorization URL"
                    .to_string(),
            ));
        }
    }

    // 4. THE EXCHANGE.  If it fails, the credential file is NOT touched.
    let redirect_uri = loopback_origin(&raw).unwrap_or_else(|| config.redirect_uri.clone());
    let grant = exchange_authorization_code(transport, &config, &code, &redirect_uri, policy)?;

    // 5. THE PROOF: the NEW refresh token has to work, and Drive has to
    // accept it, before anything is written.
    let access = refresh_access_token(transport, &config, &grant.refresh_token, policy)?;
    check_drive_access(transport, &config.drive_url, &access.access_token, policy)?;

    // 6. THE WRITE: atomic, 0600.
    let mut extra = existing
        .as_ref()
        .map(|c| c.extra.clone())
        .unwrap_or_default();
    extra
        .entry("universe_domain".to_string())
        .or_insert_with(|| json!("googleapis.com"));
    let credential = Credential {
        kind: "authorized_user".to_string(),
        client_id: config.client_id.clone(),
        client_secret: config.client_secret.clone(),
        refresh_token: grant.refresh_token.clone(),
        extra,
    };
    write_credential_atomic(&paths.credentials, &credential)?;
    let bytes = std::fs::metadata(&paths.credentials)
        .map(|m| m.len())
        .unwrap_or(0);
    Ok(AuthorizeOutcome::Renewed {
        credentials_path: paths.credentials.clone(),
        refresh_token_fingerprint: sha16_hex(grant.refresh_token.as_bytes()),
        access_token_fingerprint: sha16_hex(access.access_token.as_bytes()),
        bytes,
    })
}

/// The result of `token`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenOutcomeReport {
    // / The authorization code, when the redirect URL carried one.
    pub code: Option<String>,
    // / The OAuth error, when the redirect URL carried one.
    pub error: Option<String>,
    // / The description of the error, when Google sent one.
    pub description: Option<String>,
    // / The state echoed by Google, when present.
    pub state: Option<String>,
}

// / Extracts the authorization code (or the error) of a redirect URL.
pub fn run_token(input: &str) -> Result<TokenOutcomeReport> {
    match parse_authorization_input(input) {
        RedirectOutcome::Code { code, state } => Ok(TokenOutcomeReport {
            code: Some(code),
            error: None,
            description: None,
            state,
        }),
        RedirectOutcome::Error {
            error,
            description,
            state,
        } => Ok(TokenOutcomeReport {
            code: None,
            error: Some(error),
            // It is filtered: this description is printed by the CLI and goes to --json.
            description: description.map(|d| redact(&d, &[])),
            state,
        }),
        RedirectOutcome::Invalid { detail } => Err(Error::Redirect(detail)),
    }
}

// ---------------------------------------------------------------------------
// Tests (no network at all)
// ---------------------------------------------------------------------------

# [cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    // / A transport that answers with canned responses and records what it was
    /// asked.
    #[derive(Default)]
    struct FakeTransport {
        answers: RefCell<Vec<std::result::Result<HttpResponse, String>>>,
        requests: RefCell<Vec<(String, String)>>,
    }

    impl FakeTransport {
        fn new(answers: Vec<std::result::Result<HttpResponse, String>>) -> Self {
            FakeTransport {
                answers: RefCell::new(answers),
                requests: RefCell::new(Vec::new()),
            }
        }

        fn ok(status: u16, body: &str) -> std::result::Result<HttpResponse, String> {
            Ok(HttpResponse {
                status,
                body: body.to_string(),
            })
        }

        fn failing(message: &str) -> std::result::Result<HttpResponse, String> {
            Err(message.to_string())
        }

        fn count(&self) -> usize {
            self.requests.borrow().len()
        }

        fn last_body(&self) -> String {
            self.requests
                .borrow()
                .last()
                .map(|(_, body)| body.clone())
                .unwrap_or_default()
        }
    }

    impl Transport for FakeTransport {
        fn post_form(&self, url: &str, form: &str) -> Result<HttpResponse> {
            self.requests
                .borrow_mut()
                .push((url.to_string(), form.to_string()));
            let mut answers = self.answers.borrow_mut();
            if answers.is_empty() {
                return Err(Error::Transport(
                    "the fake transport ran out of answers".to_string(),
                ));
            }
            match answers.remove(0) {
                Ok(response) => Ok(response),
                Err(message) => Err(Error::Transport(message)),
            }
        }

        fn get_bearer(&self, url: &str, token: &str) -> Result<HttpResponse> {
            self.requests
                .borrow_mut()
                .push((url.to_string(), format!("Bearer {}", token)));
            let mut answers = self.answers.borrow_mut();
            if answers.is_empty() {
                return Err(Error::Transport(
                    "the fake transport ran out of answers".to_string(),
                ));
            }
            match answers.remove(0) {
                Ok(response) => Ok(response),
                Err(message) => Err(Error::Transport(message)),
            }
        }
    }

    // / A code source that answers with a fixed string.
    struct FixedSource(String);

    impl CodeSource for FixedSource {
        fn read(&mut self) -> Result<String> {
            Ok(self.0.clone())
        }
    }

    // / A code source that refuses to be read (the flow must not ask).
    struct UnreadableSource;

    impl CodeSource for UnreadableSource {
        fn read(&mut self) -> Result<String> {
            panic!("the flow asked for a code when it did not have to");
        }
    }

    // / A sink that keeps everything it was told.
    #[derive(Default)]
    struct CollectingSink {
        lines: Vec<String>,
        urls: Vec<String>,
    }

    impl Sink for CollectingSink {
        fn message(&mut self, text: &str) {
            self.lines.push(text.to_string());
        }

        fn authorization_url(&mut self, url: &str) {
            self.urls.push(url.to_string());
        }
    }

    fn no_sleep_policy() -> RetryPolicy {
        RetryPolicy {
            attempts: 3,
            base_delay: Duration::ZERO,
            max_delay: Duration::ZERO,
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("md_drive_oauth_{}_{}", tag, stamp));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // --- The redirect URL --------------------------------------------------

    # [test]
    fn the_redirect_url_yields_the_code_and_the_state() {
        let outcome = parse_redirect_url(
            "http://localhost/?code=4%2F0AeXYZ_123-abc&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive&state=st123&authuser=0",
        );
        match outcome {
            RedirectOutcome::Code { code, state } => {
                assert_eq!(code, "4/0AeXYZ_123-abc");
                assert_eq!(state.as_deref(), Some("st123"));
            }
            other => panic!("unexpected outcome: {:?}", other),
        }
    }

    # [test]
    fn the_redirect_url_yields_the_oauth_error() {
        let outcome = parse_redirect_url(
            "http://localhost/?error=access_denied&error_description=The+user+denied&state=st9",
        );
        match outcome {
            RedirectOutcome::Error {
                error,
                description,
                state,
            } => {
                assert_eq!(error, "access_denied");
                assert_eq!(description.as_deref(), Some("The user denied"));
                assert_eq!(state.as_deref(), Some("st9"));
            }
            other => panic!("unexpected outcome: {:?}", other),
        }
    }

    # [test]
    fn a_bare_code_is_accepted_as_the_authorization_input() {
        match parse_authorization_input("  4/0Abc-def  ") {
            RedirectOutcome::Code { code, state } => {
                assert_eq!(code, "4/0Abc-def");
                assert!(state.is_none());
            }
            other => panic!("unexpected outcome: {:?}", other),
        }
    }

    # [test]
    fn a_redirect_url_without_a_code_is_rejected() {
        match parse_redirect_url("http://localhost/") {
            RedirectOutcome::Invalid { detail } => assert!(detail.contains("code")),
            other => panic!("unexpected outcome: {:?}", other),
        }
    }

    // --- The requests --------------------------------------------------------------

    # [test]
    fn the_refresh_request_body_carries_the_right_fields() {
        let pairs = refresh_token_request("cid 1", "sec/2", "rt+3");
        let body = form_body(&pairs);
        assert!(body.contains("grant_type=refresh_token"), "{}", body);
        assert!(body.contains("client_id=cid%201"), "{}", body);
        assert!(body.contains("client_secret=sec%2F2"), "{}", body);
        assert!(body.contains("refresh_token=rt%2B3"), "{}", body);
    }

    # [test]
    fn the_code_exchange_body_carries_the_right_fields() {
        let pairs = authorization_code_request("cid", "sec", "the code", "http://localhost");
        let body = form_body(&pairs);
        assert!(body.contains("grant_type=authorization_code"), "{}", body);
        assert!(body.contains("code=the%20code"), "{}", body);
        assert!(
            body.contains("redirect_uri=http%3A%2F%2Flocalhost"),
            "{}",
            body
        );
        assert!(body.contains("client_id=cid"), "{}", body);
        assert!(body.contains("client_secret=sec"), "{}", body);
    }

    # [test]
    fn the_authorization_url_has_one_single_redirect_uri() {
        let url = build_authorization_url(
            "cid",
            "https://www.googleapis.com/auth/drive",
            "http://localhost",
            "st",
        );
        assert_eq!(url.matches("redirect_uri").count(), 1, "{}", url);
        assert!(
            url.contains("redirect_uri=http%3A%2F%2Flocalhost"),
            "{}",
            url
        );
        assert!(
            url.contains("scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive"),
            "{}",
            url
        );
        assert!(url.starts_with(AUTH_URL), "{}", url);
        assert!(url.contains("access_type=offline"), "{}", url);
        assert!(url.contains("prompt=consent"), "{}", url);
    }

    // --- The answers -------------------------------------------------------

    # [test]
    fn invalid_grant_is_revoked_and_the_other_errors_are_not() {
        let revoked = classify_refresh_response(
            400,
            r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#,
            &[],
        );
        assert_eq!(revoked.label(), "REVOKED");
        assert!(revoked.needs_renewal());

        let expired = classify_refresh_response(400, r#"{"error":"expired_token"}"#, &[]);
        assert_eq!(expired.label(), "EXPIRED");

        let other = classify_refresh_response(400, r#"{"error":"invalid_client"}"#, &[]);
        assert_eq!(other.label(), "UNKNOWN");

        let server = classify_refresh_response(503, "not json at all", &[]);
        assert_eq!(server.label(), "UNKNOWN");

        let fine =
            classify_refresh_response(200, r#"{"access_token":"ya29.abc","expires_in":3599}"#, &[]);
        assert_eq!(fine.label(), "OK");
        assert!(!fine.needs_renewal());
    }

    // --- The redaction ----------------------------------------------------

    # [test]
    fn la_descripcion_de_la_url_de_redireccion_tampoco_esparce_nada() {
        // MEASURED (2026-12-07, revision): the second vector was this: the
        // error description of the pasted URL was printed AS IS.
        let url =
            "http://localhost/?error=access_denied&error_description=el+secreto+GOCSPX-secreto";
        let error = run_token(url).unwrap();
        let descripcion = error.description.unwrap_or_default();
        assert!(!descripcion.contains("GOCSPX-secreto"), "{}", descripcion);
        assert!(descripcion.contains("[redactado]"), "{}", descripcion);
    }

    # [test]
    fn la_descripcion_de_google_no_puede_esparcir_un_secreto() {
        // MEASURED (2026-12-07, revision): Google description is TEXT
        // FREE and can carry the value of a request parameter.
        let secreto = "GOCSPX-secreto-de-prueba";
        let token = "ya29.un-token-de-acceso";
        let texto = format!(
            "invalid_client: el secreto {} y el token {}",
            secreto, token
        );
        let limpio = redact(&texto, &[secreto]);
        assert!(!limpio.contains(secreto), "{}", limpio);
        assert!(!limpio.contains(token), "{}", limpio);
        assert!(limpio.contains("[redactado]"), "{}", limpio);
        // And what looks like a token, even though it's not ours.
        assert!(!redact("ya29.abc", &[]).contains("ya29.abc"));
        assert!(!redact("1//refresh-de-google", &[]).contains("refresh-de-google"));
        assert!(!redact("4/0Aabc-codigo", &[]).contains("4/0Aabc-codigo"));
        // And the message cuts off.
        let largo = "x".repeat(500);
        assert!(redact(&largo, &[]).chars().count() <= 210);
    }

    // --- The exchange --------------------------------------------------------------

    # [test]
    fn the_exchange_returns_the_refresh_token() {
        let transport = FakeTransport::new(vec![FakeTransport::ok(
            200,
            r#"{"access_token":"ya29.access","refresh_token":"1//new-refresh","expires_in":3599}"#,
        )]);
        let config = ClientConfig {
            client_id: "cid".to_string(),
            client_secret: "sec".to_string(),
            redirect_uri: "http://localhost".to_string(),
            scope: DEFAULT_SCOPE.to_string(),
            ..ClientConfig::default()
        };
        let grant = exchange_authorization_code(
            &transport,
            &config,
            "the code",
            "http://localhost",
            &no_sleep_policy(),
        )
        .unwrap();
        assert_eq!(grant.refresh_token, "1//new-refresh");
        assert_eq!(grant.access_token, "ya29.access");
        let body = transport.last_body();
        assert!(body.contains("grant_type=authorization_code"), "{}", body);
        assert!(body.contains("code=the%20code"), "{}", body);
    }

    # [test]
    fn a_failed_exchange_is_an_oauth_error() {
        let transport = FakeTransport::new(vec![FakeTransport::ok(
            400,
            r#"{"error":"invalid_grant","error_description":"Bad Request"}"#,
        )]);
        let config = ClientConfig {
            client_id: "cid".to_string(),
            client_secret: "sec".to_string(),
            redirect_uri: "http://localhost".to_string(),
            scope: DEFAULT_SCOPE.to_string(),
            ..ClientConfig::default()
        };
        let error = exchange_authorization_code(
            &transport,
            &config,
            "the code",
            "http://localhost",
            &no_sleep_policy(),
        )
        .unwrap_err();
        match error {
            Error::OAuth(detail) => assert!(detail.contains("invalid_grant"), "{}", detail),
            other => panic!("unexpected error: {:?}", other),
        }
    }

    // --- The credential file ----------------------------------------------

    # [test]
    fn the_credential_is_written_atomically_with_mode_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("write");
        let path = dir.join(CREDENTIALS_FILE);
        let credential = Credential {
            kind: "authorized_user".to_string(),
            client_id: "cid".to_string(),
            client_secret: "sec".to_string(),
            refresh_token: "1//refresh".to_string(),
            extra: Map::new(),
        };
        write_credential_atomic(&path, &credential).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "the mode is {:o}", mode);
        let back = read_credential(&path).unwrap();
        assert_eq!(back.refresh_token, "1//refresh");
        assert_eq!(back.client_id, "cid");
        // No temporary file is left behind.
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n != CREDENTIALS_FILE)
            .collect();
        assert!(leftovers.is_empty(), "leftovers: {:?}", leftovers);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn a_failed_write_leaves_the_previous_credential_intact() {
        let dir = temp_dir("intact");
        let path = dir.join(CREDENTIALS_FILE);
        std::fs::write(
            &path,
            r#"{"type":"authorized_user","client_id":"old","refresh_token":"old-rt"}"#,
        )
        .unwrap();
        let credential = Credential {
            kind: "authorized_user".to_string(),
            client_id: "new".to_string(),
            client_secret: "sec".to_string(),
            refresh_token: "new-rt".to_string(),
            extra: Map::new(),
        };
        // A directory where the file has to be: the rename cannot succeed.
        let blocked = dir.join("blocked");
        std::fs::create_dir(&blocked).unwrap();
        assert!(write_credential_atomic(&blocked, &credential).is_err());
        let back = std::fs::read_to_string(&path).unwrap();
        assert!(back.contains("old-rt"), "{}", back);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- The secret --------------------------------------------------------

    # [test]
    fn the_secret_is_never_shown() {
        let secret = "GOCSPX-very-secret-value-1234";
        let masked = mask_secret(secret);
        assert!(!masked.contains(secret), "{}", masked);
        assert!(masked.contains(&sha16_hex(secret.as_bytes())), "{}", masked);
        assert!(!sha16_hex(secret.as_bytes()).contains(secret));
        assert_eq!(sha16_hex(b"abc").len(), 16);
    }

    // --- Idempotence -------------------------------------------------------

    # [test]
    fn authorize_does_nothing_when_the_current_token_still_works() {
        let dir = temp_dir("idem");
        let path = dir.join(CREDENTIALS_FILE);
        std::fs::write(
            &path,
            r#"{"type":"authorized_user","client_id":"cid","client_secret":"sec","refresh_token":"old-rt"}"#,
        )
        .unwrap();
        let cli = Cli {
            command: Command::Authorize,
            state_dir: Some(dir.to_string_lossy().into_owned()),
            ..Cli::default()
        };
        let paths = resolve_paths(&cli, None, None);
        let transport = FakeTransport::new(vec![FakeTransport::ok(
            200,
            r#"{"access_token":"ya29.ok","expires_in":3599}"#,
        )]);
        let mut sink = CollectingSink::default();
        let mut source = UnreadableSource;
        let outcome = run_authorize(
            &transport,
            &mut source,
            &mut sink,
            &cli,
            &paths,
            &no_sleep_policy(),
        )
        .unwrap();
        match outcome {
            AuthorizeOutcome::NotNeeded { .. } => {}
            other => panic!("unexpected outcome: {:?}", other),
        }
        assert!(
            sink.lines.iter().any(|l| l.contains("NO HACE FALTA")),
            "{:?}",
            sink.lines
        );
        assert!(sink.urls.is_empty(), "no URL should be printed");
        // The credential file was NOT touched.
        let back = std::fs::read_to_string(&path).unwrap();
        assert!(back.contains("old-rt"), "{}", back);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- The whole flow ----------------------------------------------------

    # [test]
    fn authorize_renews_the_credential_only_after_drive_accepts_it() {
        let dir = temp_dir("renew");
        let path = dir.join(CREDENTIALS_FILE);
        std::fs::write(
            &path,
            r#"{"type":"authorized_user","client_id":"cid","client_secret":"sec","refresh_token":"dead-rt"}"#,
        )
        .unwrap();
        let cli = Cli {
            command: Command::Authorize,
            state_dir: Some(dir.to_string_lossy().into_owned()),
            code: Some("the code".to_string()),
            ..Cli::default()
        };
        let paths = resolve_paths(&cli, None, None);
        let transport = FakeTransport::new(vec![
            // 1. the check of the current token: it is dead.
            FakeTransport::ok(
                400,
                r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#,
            ),
            // 2. the exchange of the code.
            FakeTransport::ok(
                200,
                r#"{"access_token":"ya29.new","refresh_token":"1//new-rt","expires_in":3599}"#,
            ),
            // 3. the proof that the new refresh token works.
            FakeTransport::ok(200, r#"{"access_token":"ya29.proof","expires_in":3599}"#),
            // 4. the Drive call.
            FakeTransport::ok(200, r#"{"user":{"emailAddress":"owner@example.com"}}"#),
        ]);
        let mut sink = CollectingSink::default();
        let mut source = FixedSource("unused".to_string());
        let outcome = run_authorize(
            &transport,
            &mut source,
            &mut sink,
            &cli,
            &paths,
            &no_sleep_policy(),
        )
        .unwrap();
        match outcome {
            AuthorizeOutcome::Renewed { bytes, .. } => assert!(bytes > 0),
            other => panic!("unexpected outcome: {:?}", other),
        }
        let back = read_credential(&path).unwrap();
        assert_eq!(back.refresh_token, "1//new-rt");
        assert_eq!(back.client_id, "cid");
        // The email of the owner never reaches the output.
        assert!(!format!("{:?}", sink.lines).contains("owner@example.com"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn a_failed_exchange_leaves_the_credential_intact() {
        let dir = temp_dir("fail");
        let path = dir.join(CREDENTIALS_FILE);
        let original = r#"{"type":"authorized_user","client_id":"cid","client_secret":"sec","refresh_token":"good-rt"}"#;
        std::fs::write(&path, original).unwrap();
        let cli = Cli {
            command: Command::Authorize,
            state_dir: Some(dir.to_string_lossy().into_owned()),
            code: Some("the code".to_string()),
            ..Cli::default()
        };
        let paths = resolve_paths(&cli, None, None);
        let transport = FakeTransport::new(vec![
            FakeTransport::ok(
                400,
                r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#,
            ),
            FakeTransport::ok(400, r#"{"error":"invalid_grant"}"#),
        ]);
        let mut sink = CollectingSink::default();
        let mut source = FixedSource("unused".to_string());
        let error = run_authorize(
            &transport,
            &mut source,
            &mut sink,
            &cli,
            &paths,
            &no_sleep_policy(),
        )
        .unwrap_err();
        assert!(matches!(error, Error::OAuth(_)), "{:?}", error);
        let back = std::fs::read_to_string(&path).unwrap();
        assert_eq!(back, original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn the_state_of_the_redirect_url_must_match() {
        let dir = temp_dir("state");
        let path = dir.join(CREDENTIALS_FILE);
        std::fs::write(
            &path,
            r#"{"type":"authorized_user","client_id":"cid","client_secret":"sec","refresh_token":"dead-rt"}"#,
        )
        .unwrap();
        let cli = Cli {
            command: Command::Authorize,
            state_dir: Some(dir.to_string_lossy().into_owned()),
            ..Cli::default()
        };
        let paths = resolve_paths(&cli, None, None);
        let transport =
            FakeTransport::new(vec![FakeTransport::ok(400, r#"{"error":"invalid_grant"}"#)]);
        let mut sink = CollectingSink::default();
        // The state of the pasted URL is not the one of the printed URL.
        let mut source = FixedSource("http://localhost/?code=abc&state=not-mine".to_string());
        let error = run_authorize(
            &transport,
            &mut source,
            &mut sink,
            &cli,
            &paths,
            &no_sleep_policy(),
        )
        .unwrap_err();
        match error {
            Error::Redirect(detail) => assert!(detail.contains("state"), "{}", detail),
            other => panic!("unexpected error: {:?}", other),
        }
        // The exchange was NEVER attempted: only the check of the old token.
        assert_eq!(transport.count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn a_code_given_out_of_band_cannot_be_checked_against_a_state() {
        let dir = temp_dir("outofband");
        let path = dir.join(CREDENTIALS_FILE);
        std::fs::write(
            &path,
            r#"{"type":"authorized_user","client_id":"cid","client_secret":"sec","refresh_token":"dead-rt"}"#,
        )
        .unwrap();
        let cli = Cli {
            command: Command::Authorize,
            state_dir: Some(dir.to_string_lossy().into_owned()),
            code: Some("http://localhost/?code=abc&state=not-mine".to_string()),
            ..Cli::default()
        };
        let paths = resolve_paths(&cli, None, None);
        let transport = FakeTransport::new(vec![
            // the check of the current token: it is dead.
            FakeTransport::ok(400, r#"{"error":"invalid_grant"}"#),
            // the exchange: it fails too.
            FakeTransport::ok(400, r#"{"error":"invalid_grant"}"#),
        ]);
        let mut sink = CollectingSink::default();
        let mut source = UnreadableSource;
        let error = run_authorize(
            &transport,
            &mut source,
            &mut sink,
            &cli,
            &paths,
            &no_sleep_policy(),
        )
        .unwrap_err();
        // The state was generated by another process, so there is nothing to
        // compare it with: the exchange goes on (and Google still binds the
        // code to the client id and to the redirect uri).
        assert!(matches!(error, Error::OAuth(_)), "{:?}", error);
        assert_eq!(transport.count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- The retries -------------------------------------------------------

    # [test]
    fn the_backoff_grows_and_is_capped() {
        let policy = RetryPolicy::default();
        assert_eq!(backoff_delay(&policy, 1), Duration::from_secs(1));
        assert_eq!(backoff_delay(&policy, 2), Duration::from_secs(2));
        assert_eq!(backoff_delay(&policy, 3), Duration::from_secs(4));
        assert_eq!(backoff_delay(&policy, 4), Duration::from_secs(8));
        // Capped.
        assert_eq!(backoff_delay(&policy, 9), Duration::from_secs(8));
    }

    # [test]
    fn the_transport_is_retried_on_a_server_error() {
        let transport = FakeTransport::new(vec![
            FakeTransport::ok(503, "busy"),
            FakeTransport::ok(200, r#"{"access_token":"ya29.ok"}"#),
        ]);
        let policy = no_sleep_policy();
        let response =
            post_form_with_retry(&transport, TOKEN_URL, "grant_type=refresh_token", &policy)
                .unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(transport.count(), 2);
    }

    # [test]
    fn the_transport_is_retried_on_a_network_failure() {
        let transport = FakeTransport::new(vec![
            FakeTransport::failing("no DNS"),
            FakeTransport::ok(200, r#"{"access_token":"ya29.ok"}"#),
        ]);
        let policy = no_sleep_policy();
        let response =
            post_form_with_retry(&transport, TOKEN_URL, "grant_type=refresh_token", &policy)
                .unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(transport.count(), 2);
    }

    // --- The command line --------------------------------------------------

    # [test]
    fn the_command_line_is_parsed() {
        let args: Vec<String> = [
            "autorizar",
            "--state-dir",
            "/tmp/state",
            "--client-id=cid",
            "--redirect-uri",
            "http://localhost:8080",
            "--json",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let cli = parse_args(&args).unwrap();
        assert_eq!(cli.command, Command::Authorize);
        assert_eq!(cli.state_dir.as_deref(), Some("/tmp/state"));
        assert_eq!(cli.client_id.as_deref(), Some("cid"));
        assert_eq!(cli.redirect_uri, "http://localhost:8080");
        assert!(cli.json);
    }

    # [test]
    fn the_token_command_needs_a_url() {
        let args: Vec<String> = vec!["token".to_string()];
        assert!(parse_args(&args).is_err());
        let args: Vec<String> = vec![
            "token".to_string(),
            "http://localhost/?code=abc".to_string(),
        ];
        match parse_args(&args).unwrap().command {
            Command::Token(url) => assert_eq!(url, "http://localhost/?code=abc"),
            other => panic!("unexpected command: {:?}", other),
        }
    }

    # [test]
    fn an_unknown_option_is_rejected() {
        let args: Vec<String> = vec!["verificar".to_string(), "--nope".to_string()];
        assert!(parse_args(&args).is_err());
    }

    // --- The paths ---------------------------------------------------------

    # [test]
    fn the_environment_wins_over_the_state_dir() {
        let cli = Cli {
            state_dir: Some("/tmp/other".to_string()),
            ..Cli::default()
        };
        let paths = resolve_paths(&cli, Some("/tmp/env/creds.json"), Some("/tmp/env"));
        assert_eq!(paths.credentials, PathBuf::from("/tmp/env/creds.json"));
        let paths = resolve_paths(&cli, None, None);
        assert_eq!(
            paths.credentials,
            PathBuf::from("/tmp/other").join(CREDENTIALS_FILE)
        );
    }

    // --- The token command -------------------------------------------------

    # [test]
    fn the_token_command_extracts_the_code() {
        let report = run_token("http://localhost/?code=4%2F0Abc&state=st").unwrap();
        assert_eq!(report.code.as_deref(), Some("4/0Abc"));
        assert_eq!(report.state.as_deref(), Some("st"));
        assert!(report.error.is_none());
        let report = run_token("http://localhost/?error=access_denied").unwrap();
        assert_eq!(report.error.as_deref(), Some("access_denied"));
        assert!(report.code.is_none());
    }

    // --- The encoding ------------------------------------------------------

    # [test]
    fn the_percent_encoding_round_trips() {
        assert_eq!(percent_encode("a b"), "a%20b");
        assert_eq!(percent_encode("a/b:c"), "a%2Fb%3Ac");
        assert_eq!(percent_decode("a%2Fb%3Ac"), "a/b:c");
        assert_eq!(percent_decode("a+b"), "a b");
        // A broken escape is kept as it is instead of failing.
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("4%2F0A"), "4/0A");
    }

    # [test]
    fn only_loopback_origins_are_forwarded() {
        assert_eq!(
            loopback_origin("http://localhost:8080/?code=abc"),
            Some("http://localhost:8080".to_string())
        );
        assert_eq!(
            loopback_origin("http://127.0.0.1/?code=abc"),
            Some("http://127.0.0.1".to_string())
        );
        assert_eq!(loopback_origin("https://evil.example.com/?code=abc"), None);
        assert_eq!(loopback_origin("not a url"), None);
    }
}
