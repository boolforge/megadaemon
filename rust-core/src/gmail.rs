//! Gmail of the owner: EVERY Google account of the phone, read with the
//! Gmail API v1 and **ONE token per account**.
//!
//! WHAT THIS LANE IS
//! -----------------
//! The daemon has to reach the Gmail of ALL the accounts of the owner, not
//! only one.  A phone carries several Google accounts (MEASURED on the
//! phone: the table `accounts` of the provider of contacts holds SEVEN
//! `com.google` accounts) and the daemon must be able to read the mail of
//! every one of them.
//!
//! WHY IT IS NOT JUST "ONE MORE TOKEN"
//! ----------------------------------
//! A Google OAuth token belongs to ONE account.  The credential that the
//! daemon already had (the one of Drive) serves `jfcarrb@gmail.com` and
//! nothing else.  Reading the mail of another account needs ANOTHER
//! consent of the owner: nobody can cross a consent screen for him.
//!
//! THE FOUR PARTS OF THIS MODULE
//! -----------------------------
//!
//! 1. **The accounts**: the list of the Google accounts of the phone (the
//!    table `accounts` of the provider of contacts) plus the ones the owner
//!    has connected.  One token per account, in the vault of the instance.
//! 2. **The reader**: the Gmail API v1 (`users.messages.list`,
//!    `users.messages.get`, `users.threads.get`, `users.labels.list`,
//!    the query `q`), with the refresh of the token and its cache.
//! 3. **The store**: what is read goes into the store of the conversations
//!    (service `gmail`, the account inside the document) so the search and
//!    the digest see it.  **The text is NEVER translated.**
//! 4. **The consent**: the flow that gives a token to an account that does
//!    not have one, without a browser on the phone and without crossing the
//!    consent screen for the owner.
//!
//! MEASURED (2026-12-04, the phone and the sandbox):
//!
//! * The credential of the sandbox (`/workspace/md-secrets`) is REVOKED:
//!   the token endpoint answers `invalid_grant` ("Token has been expired
//!   or revoked").  The credential of the PHONE (the same client, another
//!   refresh token) works and its scopes include `https://mail.google.com/`.
//! * With that credential the Gmail API answers: the profile says
//!   `jfcarrb@gmail.com`, 2,497,974 messages and 438,049 threads.
//! * The OAuth client of the instance does NOT accept the device flow
//!   (`invalid_client`: "Invalid client type."), so the consent of this
//!   lane is the LOOPBACK one (the redirect URI `http://127.0.0.1:<port>`
//!   is accepted by the endpoint of authorization).
//!
//! The secret NEVER leaves the vault: what the logs and the answers show is
//! the fingerprint (sha16) of the credential, never the credential.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// --------------------------------------------------------------------------- //
// Constants
// --------------------------------------------------------------------------- //

/// The base of the Gmail API v1.
pub const GMAIL_API: &str = "https://gmail.googleapis.com/gmail/v1";
/// The endpoint of the token of OAuth2 of Google.
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// The endpoint of authorization of Google (the consent screen of the owner).
pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// The endpoint of the device flow (NOT available for the client of this instance).
pub const DEVICE_CODE_URL: &str = "https://oauth2.googleapis.com/device/code";
/// The scope of this lane: read the mail, never send it.
pub const SCOPE_READONLY: &str = "https://www.googleapis.com/auth/gmail.readonly";
/// The service of the store of the conversations.
pub const SERVICE: &str = "gmail";
/// The label of a message that the owner sent.
pub const LABEL_SENT: &str = "SENT";
/// The label of a message that the owner received.
pub const LABEL_INBOX: &str = "INBOX";

/// The providers of contacts of Android (they all write the same schema).
///
/// MEASURED (2026-12-04, the phone): the provider of this phone is the
/// Samsung one (`com.samsung.android.providers.contacts`); the AOSP one
/// is not there.
pub const PROVIDERS: &[&str] = &[
    "com.android.providers.contacts",
    "com.samsung.android.providers.contacts",
    "com.google.android.providers.contacts",
];

// --------------------------------------------------------------------------- //
// The knobs of the section
// --------------------------------------------------------------------------- //

/// The timeout of the whole HTTP request of the Gmail API.
fn timeout_global_s() -> u64 {
    crate::effective_config::u64_de("gmail.timeout_global_s", 60)
}

/// The timeout of the connect of the HTTP client.
fn timeout_connect_s() -> u64 {
    crate::effective_config::u64_de("gmail.timeout_connect_s", 15)
}

/// The default number of messages of a list.
fn messages_default_limit() -> u64 {
    crate::effective_config::u64_de("gmail.messages_default_limit", 20)
}

/// The ceiling of the number of messages of a list.
fn messages_limit_max() -> u64 {
    crate::effective_config::u64_de("gmail.messages_limit_max", 200)
}

/// The default number of hits of a search.
fn search_default_limit() -> u64 {
    crate::effective_config::u64_de("gmail.search_default_limit", 20)
}

/// The ceiling of the number of hits of a search.
fn search_limit_max() -> u64 {
    crate::effective_config::u64_de("gmail.search_limit_max", 100)
}

/// The default number of messages of an import.
fn sync_default_limit() -> u64 {
    crate::effective_config::u64_de("gmail.sync_default_limit", 50)
}

/// The ceiling of the number of messages of an import.
fn sync_limit_max() -> u64 {
    crate::effective_config::u64_de("gmail.sync_limit_max", 500)
}

/// The characters of the body of a message that are stored.
fn body_max_chars() -> u64 {
    crate::effective_config::u64_de("gmail.body_max_chars", 20000)
}

/// The characters of the preview of a message.
fn snippet_max_chars() -> u64 {
    crate::effective_config::u64_de("gmail.snippet_max_chars", 400)
}

/// The margin: the access token is renewed BEFORE it expires.
fn token_renew_margin_s() -> u64 {
    crate::effective_config::u64_de("gmail.token_renew_margin_s", 60)
}

/// The port of the loopback listener of the consent.
fn consent_port() -> u64 {
    crate::effective_config::u64_de("gmail.consent_port", 8087)
}

/// How long the consent waits for the owner (seconds).
fn consent_timeout_s() -> u64 {
    crate::effective_config::u64_de("gmail.consent_timeout_s", 900)
}

/// The directory of the vault of the tokens, inside the state dir.
fn vault_dir() -> String {
    crate::effective_config::string_de("gmail.vault_dir", "gmail")
}

/// The root of the data of the apps of the device.
fn contacts_data_root() -> String {
    crate::effective_config::string_de("gmail.contacts_data_root", "/data/data")
}

/// How long the list of the accounts of the phone is cached (seconds).
fn accounts_refresh_s() -> u64 {
    crate::effective_config::u64_de("gmail.accounts_refresh_s", 300)
}

// --------------------------------------------------------------------------- //
// Small helpers
// --------------------------------------------------------------------------- //

/// The epoch in seconds (0 when the clock is before 1970).
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The HTTP agent of the Gmail API (the times are bounded, never infinite).
fn agent() -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_global_s())))
        .timeout_connect(Some(Duration::from_secs(timeout_connect_s())))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

/// Percent-encoding of a value of a query string.
pub fn urlencode(s: &str) -> String {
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

/// The query string of a request, from its parts.
pub fn query_string(params: &[(String, String)]) -> String {
    params
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{}={}", urlencode(k), urlencode(v)))
        .collect::<Vec<String>>()
        .join("&")
}

/// The fingerprint of a name (sha16): it identifies an account in the vault
/// WITHOUT writing the address of the owner in the name of the file.
pub fn fingerprint(name: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(name.trim().to_lowercase().as_bytes());
    let out = h.finalize();
    out.iter().take(8).map(|b| format!("{:02x}", b)).collect()
}

/// Decodes the `%XX` and the `+` of a value of a query string.
///
/// MEASURED (2026-12-04): the code of the consent arrives PERCENT-ENCODED
/// (`4/0A...` comes as `4%2F0A...`): encoding it again would send a broken
/// code to Google and the exchange would fail with `invalid_grant`.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Decodes base64URL (the encoding that the Gmail API uses: without the
/// padding and with `-` and `_`).
pub fn decode_base64url(s: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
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
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// The entities of the HTML that the mail uses the most (the accented ones
/// matter: the mail of the owner is in Spanish).
const ENTIDADES: &[(&str, &str)] = &[
    ("&nbsp;", " "),
    ("&amp;", "&"),
    ("&lt;", "<"),
    ("&gt;", ">"),
    ("&quot;", "\""),
    ("&apos;", "'"),
    ("&#39;", "'"),
    ("&aacute;", "\u{e1}"),
    ("&eacute;", "\u{e9}"),
    ("&iacute;", "\u{ed}"),
    ("&oacute;", "\u{f3}"),
    ("&uacute;", "\u{fa}"),
    ("&ntilde;", "\u{f1}"),
    ("&Aacute;", "\u{c1}"),
    ("&Eacute;", "\u{c9}"),
    ("&Iacute;", "\u{cd}"),
    ("&Oacute;", "\u{d3}"),
    ("&Uacute;", "\u{da}"),
    ("&Ntilde;", "\u{d1}"),
    ("&hellip;", "\u{2026}"),
    ("&mdash;", "\u{2014}"),
    ("&ndash;", "\u{2013}"),
    ("&rsquo;", "'"),
    ("&lsquo;", "'"),
    ("&ldquo;", "\u{201c}"),
    ("&rdquo;", "\u{201d}"),
];

/// Removes the markup of an HTML body (the text is kept verbatim: it is
/// decoded, NEVER translated).
///
/// The blocks of markup become a space and the runs of spaces are folded:
/// the result is what a reader would see, not the source of the page.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        if in_tag {
            if c == '>' {
                in_tag = false;
                out.push(' ');
            }
            continue;
        }
        match c {
            '<' => in_tag = true,
            '&' => out.push('&'),
            '>' => out.push('>'),
            _ => out.push(c),
        }
    }
    for (entidad, texto) in ENTIDADES {
        out = out.replace(entidad, texto);
    }
    // The runs of spaces become ONE (the body of the mail is indented).
    let mut plegado = String::with_capacity(out.len());
    let mut espacio = false;
    for c in out.chars() {
        if c.is_whitespace() {
            if !espacio && !plegado.is_empty() {
                plegado.push(' ');
            }
            espacio = true;
        } else {
            plegado.push(c);
            espacio = false;
        }
    }
    plegado.trim().to_string()
}

/// REDACTS what looks like a secret of Google in a text that goes to a log.
///
/// The policy of the instance is in `megadaemon-redact` (the single source
/// of truth: the NAME of the key and its VALUE are hidden).  Here the tokens
/// of Google that travel bare (the access token `ya29.…`, the refresh token
/// `1//…`, the secret of the client `GOCSPX-…`) are hidden too.
pub fn redact(text: &str) -> String {
    let mut out = megadaemon_redact::redactar(text);
    for (prefijo, minimo) in [("ya29.", 20usize), ("1//", 20), ("GOCSPX-", 20)] {
        out = redacta_prefijo(&out, prefijo, minimo);
    }
    out
}

/// Replaces the run of characters that follows a prefix with an ellipsis.
fn redacta_prefijo(texto: &str, prefijo: &str, minimo: usize) -> String {
    let mut out = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(i) = resto.find(prefijo) {
        let (antes, desde) = resto.split_at(i);
        out.push_str(antes);
        out.push_str(prefijo);
        let cola = &desde[prefijo.len()..];
        let fin = cola
            .find(|c: char| !(c.is_alphanumeric() || c == '.' || c == '_' || c == '-'))
            .unwrap_or(cola.len());
        if fin >= minimo {
            out.push('…');
        } else {
            out.push_str(&cola[..fin]);
        }
        resto = &cola[fin..];
    }
    out.push_str(resto);
    out
}

// --------------------------------------------------------------------------- //
// The state dir and the vault
// --------------------------------------------------------------------------- //

/// The state dir of the instance.
fn state_dir() -> String {
    crate::cockpit_server::state_dir()
}

/// The directory of the vault of the tokens.
fn vault_path() -> PathBuf {
    PathBuf::from(state_dir()).join(vault_dir())
}

/// The file of the vault of ONE account.
fn vault_file(account: &str) -> PathBuf {
    vault_path().join(format!("{}.json", fingerprint(account)))
}

/// The file of the copy of the database of the provider of contacts.
fn work_db_path() -> PathBuf {
    vault_path().join("accounts.db")
}

/// Reads the file of the vault of an account (None when there is none).
pub fn vault_entry(account: &str) -> Option<Value> {
    let raw = std::fs::read_to_string(vault_file(account)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Writes the file of the vault of an account (0600: it holds a secret).
fn write_vault_entry(account: &str, entry: &Value) -> Result<(), String> {
    let dir = vault_path();
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir {:?}: {}", dir, e))?;
    let path = vault_file(account);
    let txt = serde_json::to_string_pretty(entry).map_err(|e| e.to_string())?;
    crate::util_fs::write_atomic(&path, txt.as_bytes(), 0o600)
        .map_err(|e| format!("write {:?}: {}", path, e))
}

// --------------------------------------------------------------------------- //
// The OAuth client of the instance (the one of Drive)
// --------------------------------------------------------------------------- //

/// The OAuth client of the instance: the one that Drive already uses.
///
/// MEASURED (2026-12-04): the client is the SAME for every account: only
/// the refresh token changes.  That is why the consent of this lane asks
/// the owner for a token of THIS client and not for a new one.
pub fn oauth_client() -> Result<(String, String), String> {
    for path in crate::google_auth::credentials_candidates(Some(&state_dir())) {
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let id = v.get("client_id").and_then(|x| x.as_str()).unwrap_or("");
        let secret = v
            .get("client_secret")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        if !id.is_empty() && !secret.is_empty() {
            return Ok((id.to_string(), secret.to_string()));
        }
    }
    Err(format!(
        "the OAuth client of Drive is not installed ({}/gdrive_credentials.json)",
        state_dir()
    ))
}

/// The credential of Drive: the refresh token that serves `jfcarrb@gmail.com`.
fn drive_credential() -> Option<Value> {
    for path in crate::google_auth::credentials_candidates(Some(&state_dir())) {
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        if v.get("refresh_token")
            .and_then(|x| x.as_str())
            .map(|s| !s.is_empty())
            .unwrap_or(false)
        {
            return Some(v);
        }
    }
    None
}

// --------------------------------------------------------------------------- //
// The accounts of the phone
// --------------------------------------------------------------------------- //

/// The cache of the accounts of the phone: `((epoch, accounts))`.
static CUENTA_CACHE: Mutex<Option<(u64, Vec<String>)>> = Mutex::new(None);

/// The Google accounts of the phone (the table `accounts` of the provider
/// of contacts).
///
/// MEASURED (2026-12-04, the phone): SEVEN accounts with the type
/// `com.google`.  The list is cached (the provider is a database of the
/// system: reading it costs a copy).
pub fn phone_accounts() -> Vec<String> {
    let ahora = now_secs();
    if let Ok(c) = CUENTA_CACHE.lock() {
        if let Some((t, cuentas)) = c.as_ref() {
            if ahora.saturating_sub(*t) < accounts_refresh_s() {
                return cuentas.clone();
            }
        }
    }
    let cuentas = lee_cuentas_de_telefono();
    if let Ok(mut c) = CUENTA_CACHE.lock() {
        *c = Some((ahora, cuentas.clone()));
    }
    cuentas
}

/// Reads the table `accounts` of the provider of contacts of the device.
fn lee_cuentas_de_telefono() -> Vec<String> {
    let root = contacts_data_root();
    let Some((_provider, db)) = proveedor_de_contactos(&root) else {
        return Vec::new();
    };
    // The database of the provider is copied (with its WAL): the daemon
    // reads the copy and never the original.
    let copia = work_db_path();
    if copia_de_la_base(&db, &copia).is_err() {
        return Vec::new();
    }
    let Ok(conn) =
        rusqlite::Connection::open_with_flags(&copia, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
    else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare("SELECT account_name, account_type FROM accounts") else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, rusqlite::types::Value>(0)?,
            row.get::<_, rusqlite::types::Value>(1)?,
        ))
    }) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for (nombre, tipo) in rows.flatten() {
        let nombre = texto_de(&nombre);
        let tipo = texto_de(&tipo);
        if tipo == "com.google" && !nombre.is_empty() {
            if !out.iter().any(|x| x.eq_ignore_ascii_case(&nombre)) {
                out.push(nombre);
            }
        }
    }
    out.sort_by_key(|a| a.to_lowercase());
    out
}

/// The first provider of contacts that has a database in the device.
fn proveedor_de_contactos(root: &str) -> Option<(String, PathBuf)> {
    for p in PROVIDERS {
        let db = PathBuf::from(format!("{root}/{p}/databases/contacts2.db"));
        if db.is_file() {
            return Some((p.to_string(), db));
        }
    }
    None
}

/// Copies a database (and its WAL) to the work file.
///
/// The daemon runs as root on the phone, so the copy is a plain read; when
/// it is not allowed, the root shell of the device copies it.
fn copia_de_la_base(origen: &Path, destino: &Path) -> Result<(), String> {
    if let Some(parent) = destino.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {:?}: {}", parent, e))?;
    }
    let _bytes = match std::fs::copy(origen, destino) {
        Ok(b) => b,
        Err(e) => {
            if cfg!(target_os = "android") {
                let script = format!(
                    "cat {} > {} 2>/dev/null",
                    crate::android::sh_quote(&origen.display().to_string()),
                    crate::android::sh_quote(&destino.display().to_string())
                );
                let _ = crate::android::root_exec(&script, 300_000, 200_000);
            }
            let bytes = std::fs::metadata(destino).map(|m| m.len()).unwrap_or(0);
            if bytes == 0 {
                return Err(format!("copy {:?}: {}", origen, e));
            }
            bytes
        }
    };
    for sufijo in ["-wal", "-shm"] {
        let src = PathBuf::from(format!("{}{}", origen.display(), sufijo));
        if src.is_file() {
            let _ = std::fs::copy(
                &src,
                PathBuf::from(format!("{}{}", destino.display(), sufijo)),
            );
        }
    }
    Ok(())
}

/// The value of SQLite as text (empty when it is not text or a number).
fn texto_de(v: &rusqlite::types::Value) -> String {
    match v {
        rusqlite::types::Value::Text(t) => t.clone(),
        rusqlite::types::Value::Integer(n) => n.to_string(),
        rusqlite::types::Value::Real(f) => f.to_string(),
        _ => String::new(),
    }
}

/// EVERY account the daemon knows: the ones of the phone and the ones the
/// owner has connected.
pub fn all_accounts() -> Vec<String> {
    let mut out: Vec<String> = phone_accounts();
    if let Ok(entries) = std::fs::read_dir(vault_path()) {
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let cuenta = v.get("account").and_then(|x| x.as_str()).unwrap_or("");
            if !cuenta.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(cuenta)) {
                out.push(cuenta.to_string());
            }
        }
    }
    out.sort_by_key(|a| a.to_lowercase());
    out
}

/// The account of a string, matched without case.
pub fn resolve_account(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    all_accounts()
        .into_iter()
        .find(|a| a.eq_ignore_ascii_case(name))
}

// --------------------------------------------------------------------------- //
// The token of each account
// --------------------------------------------------------------------------- //

/// A token in the cache: the account and when it stops being valid.
#[derive(Debug, Clone)]
struct CachedToken {
    token: String,
    expires_at: Instant,
}

/// The tokens in the cache (ONE per account).
static TOKENS: Mutex<BTreeMap<String, CachedToken>> = Mutex::new(BTreeMap::new());

/// The refresh token of an account and the source that serves it.
///
/// * `vault`  => the token that the owner consented (in the vault of the
///   instance, 0600).
/// * `drive`  => the credential of Drive, when it belongs to THIS account.
fn refresh_token_of(account: &str) -> Result<(String, String), String> {
    if let Some(entry) = vault_entry(account) {
        let source = entry
            .get("source")
            .and_then(|x| x.as_str())
            .unwrap_or("vault")
            .to_string();
        if source == "vault" {
            let token = entry
                .get("refresh_token")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if !token.is_empty() {
                return Ok((token, "vault".to_string()));
            }
        }
    }
    // The credential of Drive: it serves ONE account.  Which one is asked
    // to the API (and remembered in the vault).
    if let Some(cuenta) = drive_account() {
        if cuenta.eq_ignore_ascii_case(account) {
            if let Some(cred) = drive_credential() {
                let token = cred
                    .get("refresh_token")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                if !token.is_empty() {
                    return Ok((token, "drive".to_string()));
                }
            }
        }
    }
    Err(format!(
        "there is no token for '{}' (the consent of the owner is needed)",
        account
    ))
}

/// The cache of the account of the credential of Drive: `((epoch, account))`.
///
/// MEASURED (2026-12-04): without this cache, a credential that is REVOKED
/// (as the one of the sandbox) was refreshed once per account (seven times
/// in one `gmail_accounts`) against an endpoint that always says
/// `invalid_grant`.
static DRIVE_CACHE: Mutex<Option<(u64, Option<String>)>> = Mutex::new(None);

/// The account that the credential of Drive serves (remembered in the vault).
pub fn drive_account() -> Option<String> {
    let ahora = now_secs();
    if let Ok(c) = DRIVE_CACHE.lock() {
        if let Some((t, cuenta)) = c.as_ref() {
            if ahora.saturating_sub(*t) < 60 {
                return cuenta.clone();
            }
        }
    }
    let cuenta = drive_account_real();
    if let Ok(mut c) = DRIVE_CACHE.lock() {
        *c = Some((ahora, cuenta.clone()));
    }
    cuenta
}

/// The account that the credential of Drive serves (the real work).
fn drive_account_real() -> Option<String> {
    // The link is remembered in the vault of the account.
    if let Ok(entries) = std::fs::read_dir(vault_path()) {
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            if v.get("source").and_then(|x| x.as_str()) == Some("drive") {
                if let Some(cuenta) = v.get("account").and_then(|x| x.as_str()) {
                    if !cuenta.is_empty() {
                        return Some(cuenta.to_string());
                    }
                }
            }
        }
    }
    // It is not known yet: the API says which account it is.
    let cred = drive_credential()?;
    let refresh = cred.get("refresh_token")?.as_str()?.to_string();
    let (client_id, client_secret) = oauth_client().ok()?;
    let (token, _expires_in, scopes) =
        refresh_access_token(&refresh, &client_id, &client_secret).ok()?;
    let profile = api_get_with_token("profile", &[], &token).ok()?;
    let cuenta = profile
        .get("emailAddress")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if cuenta.is_empty() {
        return None;
    }
    // The link is remembered (the token is NOT copied: it stays in the
    // credential of Drive).
    let entry = json!({
        "account": cuenta,
        "source": "drive",
        "scopes": scopes,
        "obtained_at": now_secs(),
        "linked_at": crate::mesh::now_iso(),
    });
    let _ = write_vault_entry(&cuenta, &entry);
    Some(cuenta)
}

/// Exchanges a refresh token for an access token (and its life in seconds).
fn refresh_access_token(
    refresh: &str,
    client_id: &str,
    client_secret: &str,
) -> Result<(String, u64, String), String> {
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
        .map_err(|e| format!("POST {}: {}", TOKEN_URL, redact(&e.to_string())))?;
    let status = resp.status().as_u16();
    let body = resp.into_body().read_to_vec().unwrap_or_default();
    if status != 200 {
        let txt: String = String::from_utf8_lossy(&body).chars().take(200).collect();
        return Err(format!("oauth2 devolvió {}: {}", status, redact(&txt)));
    }
    let j: Value = serde_json::from_slice(&body)
        .map_err(|e| format!("respuesta de oauth2 no es JSON: {}", e))?;
    let token = j.get("access_token").and_then(|x| x.as_str()).unwrap_or("");
    if token.is_empty() {
        return Err("oauth2 no devolvió `access_token`".to_string());
    }
    let expires_in = j.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(3600);
    let scopes = j
        .get("scope")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    Ok((token.to_string(), expires_in, scopes))
}

/// The access token of an account (from the cache or refreshed).
pub fn access_token(account: &str) -> Result<String, String> {
    if let Ok(cache) = TOKENS.lock() {
        if let Some(t) = cache.get(&fingerprint(account)) {
            if t.expires_at > Instant::now() {
                return Ok(t.token.clone());
            }
        }
    }
    let (refresh, _source) = refresh_token_of(account)?;
    let (client_id, client_secret) = oauth_client()?;
    let (access, expires_in, _scopes) = refresh_access_token(&refresh, &client_id, &client_secret)?;
    let ttl = expires_in.saturating_sub(token_renew_margin_s()).max(1);
    if let Ok(mut cache) = TOKENS.lock() {
        cache.insert(
            fingerprint(account),
            CachedToken {
                token: access.clone(),
                expires_at: Instant::now() + Duration::from_secs(ttl),
            },
        );
    }
    Ok(access)
}

/// Forgets the token of an account (after a 401).
pub fn invalidate(account: &str) {
    if let Ok(mut cache) = TOKENS.lock() {
        cache.remove(&fingerprint(account));
    }
}

// --------------------------------------------------------------------------- //
// The Gmail API
// --------------------------------------------------------------------------- //

/// A call of the Gmail API with a token in the hand.
fn api_get_with_token(
    path: &str,
    params: &[(String, String)],
    token: &str,
) -> Result<Value, String> {
    let url = if params.is_empty() {
        format!("{GMAIL_API}/users/me/{path}")
    } else {
        format!("{GMAIL_API}/users/me/{path}?{}", query_string(params))
    };
    let resp = agent()
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| format!("GET {}: {}", path, redact(&e.to_string())))?;
    let status = resp.status().as_u16();
    let body = resp.into_body().read_to_vec().unwrap_or_default();
    if status != 200 {
        let txt: String = String::from_utf8_lossy(&body).chars().take(200).collect();
        return Err(format!("{} devolvió {}: {}", path, status, redact(&txt)));
    }
    serde_json::from_slice(&body).map_err(|e| format!("json de {}: {}", path, e))
}

/// A call of the Gmail API for an account (the token is refreshed after a 401).
fn api_get(account: &str, path: &str, params: &[(String, String)]) -> Result<Value, String> {
    let token = access_token(account)?;
    match api_get_with_token(path, params, &token) {
        Ok(v) => Ok(v),
        Err(e) if e.contains(" devolvió 401") => {
            invalidate(account);
            let token = access_token(account)?;
            api_get_with_token(path, params, &token)
        }
        Err(e) => Err(e),
    }
}

/// The profile of an account (the API says which account the token serves).
pub fn profile(account: &str) -> Result<Value, String> {
    api_get(account, "profile", &[])
}

/// The labels of an account.
pub fn labels(account: &str) -> Result<Value, String> {
    api_get(account, "labels", &[])
}

/// Lists the messages of an account.
///
/// The query `q` is the one of the Gmail API (the same language of the
/// search box of the phone): `from:boss`, `is:unread`, `subject:invoice`,
/// `has:attachment`, `after:2026/01/01`.
pub fn list_messages(
    account: &str,
    q: &str,
    label: &str,
    max_results: usize,
    page_token: &str,
) -> Result<Value, String> {
    let mut params: Vec<(String, String)> = Vec::new();
    if !q.trim().is_empty() {
        params.push(("q".to_string(), q.trim().to_string()));
    }
    if !label.trim().is_empty() {
        params.push(("labelIds".to_string(), label.trim().to_string()));
    }
    params.push(("maxResults".to_string(), max_results.to_string()));
    if !page_token.trim().is_empty() {
        params.push(("pageToken".to_string(), page_token.trim().to_string()));
    }
    api_get(account, "messages", &params)
}

/// Lists the threads of an account.
pub fn list_threads(account: &str, q: &str, max_results: usize) -> Result<Value, String> {
    let mut params: Vec<(String, String)> = Vec::new();
    if !q.trim().is_empty() {
        params.push(("q".to_string(), q.trim().to_string()));
    }
    params.push(("maxResults".to_string(), max_results.to_string()));
    api_get(account, "threads", &params)
}

/// Reads ONE message (the whole body).
pub fn get_message(account: &str, id: &str) -> Result<Value, String> {
    api_get(
        account,
        &format!("messages/{}", urlencode(id)),
        &[("format".to_string(), "full".to_string())],
    )
}

/// Reads ONE thread (every message of it).
pub fn get_thread(account: &str, id: &str) -> Result<Value, String> {
    api_get(
        account,
        &format!("threads/{}", urlencode(id)),
        &[("format".to_string(), "full".to_string())],
    )
}

// --------------------------------------------------------------------------- //
// The parsing of a message
// --------------------------------------------------------------------------- //

/// The header of a message, without the case.
fn header_of(msg: &Value, name: &str) -> String {
    msg.get("payload")
        .and_then(|p| p.get("headers"))
        .and_then(|h| h.as_array())
        .map(|hs| {
            hs.iter()
                .filter(|h| {
                    h.get("name")
                        .and_then(|n| n.as_str())
                        .map(|n| n.eq_ignore_ascii_case(name))
                        .unwrap_or(false)
                })
                .filter_map(|h| h.get("value").and_then(|v| v.as_str()))
                .collect::<Vec<&str>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// The body of a part (decoded from base64URL).
fn body_of(part: &Value) -> String {
    let data = part
        .get("body")
        .and_then(|b| b.get("data"))
        .and_then(|d| d.as_str())
        .unwrap_or("");
    if data.is_empty() {
        return String::new();
    }
    let bytes = match decode_base64url(data) {
        Some(b) => b,
        None => return String::new(),
    };
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Walks the payload of a message and returns the text and the HTML.
fn texts_of(part: &Value) -> (String, String) {
    let mime = part
        .get("mimeType")
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    let texto = body_of(part);
    if mime == "text/plain" {
        return (texto, String::new());
    }
    if mime == "text/html" {
        return (String::new(), texto);
    }
    let Some(children) = part.get("parts").and_then(|p| p.as_array()) else {
        return (String::new(), String::new());
    };
    let mut plano = String::new();
    let mut html = String::new();
    for c in children {
        let (t, h) = texts_of(c);
        if !t.is_empty() {
            plano.push_str(&t);
        }
        if !h.is_empty() {
            html.push_str(&h);
        }
    }
    (plano, html)
}

/// The attachments of a message (the name, the type and the size).
fn attachments_of(part: &Value) -> Vec<Value> {
    let mut out = vec![];
    let Some(children) = part.get("parts").and_then(|p| p.as_array()) else {
        return out;
    };
    for c in children {
        let mime = c.get("mimeType").and_then(|m| m.as_str()).unwrap_or("");
        let filename = c
            .get("filename")
            .and_then(|f| f.as_str())
            .unwrap_or("")
            .to_string();
        let size = c
            .get("body")
            .and_then(|b| b.get("size"))
            .and_then(|s| s.as_u64())
            .unwrap_or(0);
        if !filename.is_empty() || !mime.starts_with("application/") {
            out.push(json!({
                "filename": filename,
                "mime": mime,
                "size": size,
            }));
        }
        out.extend(attachments_of(c));
    }
    out
}

/// PARSES a message of the Gmail API into the shape of the daemon.
///
/// The text is kept **verbatim**: it is never translated and never
/// modified.  Only the body is truncated (and it says so).
pub fn parse_message(msg: &Value) -> Value {
    let id = msg
        .get("id")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let thread = msg
        .get("threadId")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let labels: Vec<String> = msg
        .get("labelIds")
        .and_then(|l| l.as_array())
        .map(|ls| {
            ls.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let ts = msg
        .get("internalDate")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse::<i64>().ok())
        .map(|ms| (ms / 1000) as f64)
        .unwrap_or(0.0);
    let snippet = msg
        .get("snippet")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .chars()
        .take(snippet_max_chars() as usize)
        .collect::<String>();
    let payload = msg.get("payload").cloned().unwrap_or(Value::Null);
    let (plano, html) = if payload.is_null() {
        (String::new(), String::new())
    } else {
        texts_of(&payload)
    };
    let es_html = plano.trim().is_empty() && !html.trim().is_empty();
    let mut cuerpo = if !plano.trim().is_empty() {
        plano
    } else if !html.trim().is_empty() {
        html_to_text(&html)
    } else {
        snippet.clone()
    };
    let limite = body_max_chars() as usize;
    let truncado = cuerpo.chars().count() > limite;
    if truncado {
        cuerpo = cuerpo.chars().take(limite).collect();
    }
    let size = msg
        .get("sizeEstimate")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    json!({
        "id": id,
        "thread_id": thread,
        "label_ids": labels,
        "ts": ts,
        "snippet": snippet,
        "from": header_of(msg, "From"),
        "to": header_of(msg, "To"),
        "cc": header_of(msg, "Cc"),
        "reply_to": header_of(msg, "Reply-To"),
        "subject": header_of(msg, "Subject"),
        "date": header_of(msg, "Date"),
        "message_id": header_of(msg, "Message-Id"),
        "body": cuerpo,
        "body_truncated": truncado,
        "body_is_html": es_html,
        "size": size,
        "attachments": attachments_of(&payload),
    })
}

/// The role of a message in the store: `me` when the owner sent it.
pub fn role_of(msg: &Value) -> &'static str {
    let enviado = msg
        .get("label_ids")
        .and_then(|l| l.as_array())
        .map(|ls| {
            ls.iter().any(|x| {
                x.as_str()
                    .map(|s| s.eq_ignore_ascii_case(LABEL_SENT))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);
    if enviado {
        "me"
    } else {
        "them"
    }
}

// --------------------------------------------------------------------------- //
// The store of the conversations
// --------------------------------------------------------------------------- //

/// The identifier of a conversation of Gmail: the account AND the thread.
///
/// MEASURED (2026-12-04): the account is part of the identifier because two
/// accounts of the owner can have a thread with the SAME id: without the
/// account the mail of one would overwrite the mail of the other.
pub fn conversation_id(account: &str, thread_id: &str) -> String {
    format!("{}:{}", account.trim().to_lowercase(), thread_id)
}

/// The title of a conversation: the subject and who wrote it.
fn title_of(mensajes: &[Value]) -> String {
    let asunto = mensajes
        .iter()
        .find_map(|m| m.get("subject").and_then(|s| s.as_str()))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let de = mensajes
        .iter()
        .find(|m| m.get("role").and_then(|r| r.as_str()) != Some("me"))
        .and_then(|m| m.get("from").and_then(|f| f.as_str()))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    match (asunto, de) {
        (Some(a), Some(d)) => format!("{} — {}", a, d),
        (Some(a), None) => a,
        (None, Some(d)) => d,
        (None, None) => "(no subject)".to_string(),
    }
}

/// BUILDS the conversations of the messages read (one per thread).
///
/// It is a pure function: it does NOT write anything.  The account is part
/// of the identifier and of the document, so the mail of two accounts never
/// mixes (the same thread id in two accounts is TWO conversations).
pub fn conversations_of(mensajes: &[Value], account: &str) -> Vec<Value> {
    // One conversation per thread.
    let mut por_hilo: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for m in mensajes {
        let hilo = m
            .get("thread_id")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
        let clave = if hilo.is_empty() {
            m.get("id")
                .and_then(|i| i.as_str())
                .unwrap_or("")
                .to_string()
        } else {
            hilo
        };
        por_hilo.entry(clave).or_default().push(m.clone());
    }
    let mut nuevas: Vec<Value> = Vec::new();
    for (hilo, mut msgs) in por_hilo {
        msgs.sort_by(|a, b| {
            a.get("ts")
                .and_then(|t| t.as_f64())
                .unwrap_or(0.0)
                .partial_cmp(&b.get("ts").and_then(|t| t.as_f64()).unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let id = conversation_id(account, &hilo);
        let updated = msgs
            .iter()
            .filter_map(|m| m.get("ts").and_then(|t| t.as_f64()))
            .fold(0.0f64, f64::max);
        let almacenados: Vec<Value> = msgs
            .iter()
            .map(|m| {
                json!({
                    "id": m.get("id").cloned().unwrap_or(Value::Null),
                    "role": role_of(m),
                    "content": m.get("body").cloned().unwrap_or(Value::Null),
                    "ts": m.get("ts").cloned().unwrap_or(Value::Null),
                    "kind": "text",
                    "subject": m.get("subject").cloned().unwrap_or(Value::Null),
                    "from": m.get("from").cloned().unwrap_or(Value::Null),
                    "to": m.get("to").cloned().unwrap_or(Value::Null),
                    "date": m.get("date").cloned().unwrap_or(Value::Null),
                    "account": account,
                })
            })
            .collect();
        nuevas.push(json!({
            "service": SERVICE,
            "id": id,
            "account": account,
            "title": title_of(&msgs),
            "updated_at": updated,
            "messages": almacenados,
            "source": format!("gmail:{}", account),
        }));
    }
    nuevas
}

/// Puts the messages read into the store of the conversations.
///
/// The service is `gmail` and the account is inside the document, so the
/// search and the digest see the mail of every account.
pub fn ingest(mensajes: &[Value], account: &str) -> usize {
    if mensajes.is_empty() {
        return 0;
    }
    fusionar(conversations_of(mensajes, account))
}

/// Merges the conversations read now with the ones already in the store (by
/// the identifier of the message) and writes them.
fn fusionar(nuevas: Vec<Value>) -> usize {
    let existentes = crate::sync::stored_conversations();
    let mut por_clave: BTreeMap<String, Value> = BTreeMap::new();
    for c in existentes {
        let svc = c
            .get("service")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let id = c
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        if svc == SERVICE {
            por_clave.insert(format!("{}|{}", svc, id), c);
        }
    }
    let mut salida: Vec<Value> = Vec::new();
    for mut c in nuevas {
        let id = c
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let clave = format!("{}|{}", SERVICE, id);
        if let Some(prev) = por_clave.get(&clave) {
            let mut vistos: BTreeMap<String, Value> = BTreeMap::new();
            for m in prev
                .get("messages")
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default()
            {
                vistos.insert(
                    m.get("id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    m,
                );
            }
            for m in c
                .get("messages")
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default()
            {
                vistos.insert(
                    m.get("id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    m,
                );
            }
            let mut msgs: Vec<Value> = vistos.into_values().collect();
            msgs.sort_by(|a, b| {
                a.get("ts")
                    .and_then(|t| t.as_f64())
                    .unwrap_or(0.0)
                    .partial_cmp(&b.get("ts").and_then(|t| t.as_f64()).unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            c["messages"] = json!(msgs);
            let prev_ts = prev
                .get("updated_at")
                .and_then(|t| t.as_f64())
                .unwrap_or(0.0);
            let nuevo_ts = c.get("updated_at").and_then(|t| t.as_f64()).unwrap_or(0.0);
            if prev_ts > nuevo_ts {
                c["updated_at"] = json!(prev_ts);
            }
            if c.get("title")
                .and_then(|t| t.as_str())
                .map(|t| t.trim().is_empty())
                .unwrap_or(true)
            {
                c["title"] = prev.get("title").cloned().unwrap_or(Value::Null);
            }
        }
        salida.push(c);
    }
    crate::sync::ingest_conversations(salida)
}

// --------------------------------------------------------------------------- //
// The tools
// --------------------------------------------------------------------------- //

/// The state of ONE account: is it connected? does it need the consent?
pub fn state_of(account: &str) -> Value {
    let mut entry = vault_entry(account);
    let mut source = entry
        .as_ref()
        .and_then(|e| e.get("source"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let mut conectado = false;
    let mut motivo = String::new();
    let mut scopes = String::new();
    let mut obtenido = 0u64;
    let mut huella = String::new();
    if source.is_empty() {
        // The credential of Drive may serve this account.
        if let Some(cuenta) = drive_account() {
            if cuenta.eq_ignore_ascii_case(account) {
                source = "drive".to_string();
                // The link has just been written in the vault: it carries the
                // scopes of the credential (the file is read again).
                entry = vault_entry(account);
            }
        }
    }
    if !source.is_empty() {
        match refresh_token_of(account) {
            Ok((token, origen)) => {
                conectado = true;
                source = origen;
                huella = fingerprint(&token);
                if let Some(e) = &entry {
                    scopes = e
                        .get("scopes")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    obtenido = e.get("obtained_at").and_then(|x| x.as_u64()).unwrap_or(0);
                }
            }
            Err(e) => motivo = redact(&e),
        }
    } else {
        motivo = format!("there is no token for '{}'", account);
    }
    let necesita = !conectado;
    json!({
        "account": account,
        "connected": conectado,
        "needs_consent": necesita,
        "source": source,
        "scopes": scopes,
        "obtained_at": obtenido,
        "refresh_sha16": huella,
        "reason": motivo,
    })
}

/// The accounts of the owner and their state.
pub fn accounts() -> Value {
    let (client_id, _secret) = match oauth_client() {
        Ok(c) => c,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "no_oauth_client",
                "detail": redact(&e),
                "accounts": [],
            })
        }
    };
    let cuentas = all_accounts();
    let mut estados: Vec<Value> = Vec::new();
    let mut conectadas = 0usize;
    let mut pendientes = 0usize;
    for c in &cuentas {
        let mut st = state_of(c);
        if st
            .get("connected")
            .and_then(|x| x.as_bool())
            .unwrap_or(false)
        {
            conectadas += 1;
            // The profile of the account (the API says which account the
            // token serves).
            if let Ok(p) = profile(c) {
                st["profile"] = json!({
                    "email": p.get("emailAddress").cloned().unwrap_or(Value::Null),
                    "messages_total": p.get("messagesTotal").cloned().unwrap_or(Value::Null),
                    "threads_total": p.get("threadsTotal").cloned().unwrap_or(Value::Null),
                });
            }
        } else {
            pendientes += 1;
            // The EXACT URL that the owner has to open for this account.
            if let Some(plan) = planned_url(c) {
                st["consent"] = plan;
            }
        }
        estados.push(st);
    }
    json!({
        "ok": true,
        "oauth_client": {
            "present": true,
            "client_id_sha16": fingerprint(&client_id),
            "scope_requested": SCOPE_READONLY,
        },
        "accounts": estados,
        "connected": conectadas,
        "pending_consent": pendientes,
        "total": cuentas.len(),
        "device_flow": device_flow_state(),
        "notes": "the account of a Google token belongs to that token only: every other account needs the consent of the owner",
    })
}

/// THE PLAN OF THE CONSENT: the accounts that have a token and the ones
/// that need the consent, with the EXACT URL that the owner has to open.
///
/// It does NOT bind the listener, it does NOT write anything and it does
/// NOT cross any screen: it only builds the URL of the loopback flow for
/// every account that needs it.  The state of every URL is remembered, so
/// the consent that the owner starts later (`consent`) returns THE SAME
/// URL.
pub fn consent_plan() -> Value {
    let (client_id, _secret) = match oauth_client() {
        Ok(c) => c,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "no_oauth_client",
                "detail": redact(&e),
                "accounts": [],
            })
        }
    };
    let cuentas = all_accounts();
    let mut items: Vec<Value> = vec![];
    let mut conectadas = 0usize;
    let mut pendientes = 0usize;
    for c in &cuentas {
        let st = state_of(c);
        let conectado = st
            .get("connected")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let mut item = json!({
            "account": c,
            "connected": conectado,
            "needs_consent": !conectado,
            "source": st.get("source").cloned().unwrap_or(Value::Null),
            "refresh_sha16": st.get("refresh_sha16").cloned().unwrap_or(Value::Null),
            "scopes": st.get("scopes").cloned().unwrap_or(Value::Null),
            "reason": st.get("reason").cloned().unwrap_or(Value::Null),
        });
        if conectado {
            conectadas += 1;
        } else {
            pendientes += 1;
            if let Some(plan) = planned_url(c) {
                item["consent"] = plan;
            }
        }
        items.push(item);
    }
    json!({
        "ok": true,
        "oauth_client": {
            "present": true,
            "client_id_sha16": fingerprint(&client_id),
            "scope_requested": SCOPE_READONLY,
        },
        "accounts": items,
        "connected": conectadas,
        "pending_consent": pendientes,
        "total": cuentas.len(),
        "flow": "loopback: the daemon binds 127.0.0.1:<port>, the owner opens the URL, Google sends the browser back to the listener and the daemon exchanges the code",
        "note": "the owner clicks: the daemon NEVER types a password and NEVER crosses the consent screen",
    })
}

/// The state of the device flow of the client of the instance.
///
/// MEASURED (2026-12-04): the client of this instance does NOT accept the
/// device flow (`invalid_client`: "Invalid client type."), so the consent
/// of this lane is the LOOPBACK one.  The state is probed so the answer is
/// the truth of the moment, not a constant.
fn device_flow_state() -> Value {
    let (client_id, _secret) = match oauth_client() {
        Ok(c) => c,
        Err(e) => {
            return json!({
                "supported": false,
                "error": "no_oauth_client",
                "detail": redact(&e),
            })
        }
    };
    let form = format!(
        "client_id={}&scope={}",
        urlencode(&client_id),
        urlencode(SCOPE_READONLY)
    );
    match agent()
        .post(DEVICE_CODE_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form.as_bytes())
    {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let body = resp.into_body().read_to_vec().unwrap_or_default();
            if status == 200 {
                json!({ "supported": true, "endpoint": DEVICE_CODE_URL })
            } else {
                let txt: String = String::from_utf8_lossy(&body).chars().take(200).collect();
                json!({ "supported": false, "status": status, "error": redact(&txt) })
            }
        }
        Err(e) => json!({ "supported": false, "error": redact(&e.to_string()) }),
    }
}

/// The messages of an account (the headers, not the body).
pub fn messages(
    account: &str,
    q: &str,
    label: &str,
    max_results: usize,
    page_token: &str,
) -> Value {
    let max = max_results.clamp(1, messages_limit_max() as usize);
    match list_messages(account, q, label, max, page_token) {
        Ok(v) => {
            let mensajes = v
                .get("messages")
                .and_then(|m| m.as_array())
                .cloned()
                .unwrap_or_default();
            json!({
                "ok": true,
                "account": account,
                "query": q,
                "label": label,
                "returned": mensajes.len(),
                "estimate": v.get("resultSizeEstimate").cloned().unwrap_or(Value::Null),
                "next_page_token": v.get("nextPageToken").cloned().unwrap_or(Value::Null),
                "messages": mensajes
                    .iter()
                    .map(|m| {
                        json!({
                            "id": m.get("id").cloned().unwrap_or(Value::Null),
                            "thread_id": m.get("threadId").cloned().unwrap_or(Value::Null),
                        })
                    })
                    .collect::<Vec<Value>>(),
            })
        }
        Err(e) => json!({ "ok": false, "account": account, "error": redact(&e) }),
    }
}

/// ONE message, whole (and it goes to the store of the conversations).
pub fn message(account: &str, id: &str) -> Value {
    match get_message(account, id) {
        Ok(raw) => {
            let parsed = parse_message(&raw);
            let n = ingest(std::slice::from_ref(&parsed), account);
            json!({
                "ok": true,
                "account": account,
                "message": parsed,
                "stored": true,
                "conversations": n,
            })
        }
        Err(e) => json!({ "ok": false, "account": account, "error": redact(&e) }),
    }
}

/// The search of the mail.
///
/// * `local` = false (the default) => the query goes to the Gmail API (the
///   language of the search box of the phone) and every hit is READ and
///   stored, so the digest sees it.
/// * `local` = true => the search of the store of the conversations.
pub fn search(query: &str, account: &str, max_results: usize, local: bool) -> Value {
    let max = max_results.clamp(1, search_limit_max() as usize);
    if local {
        let cuentas: Vec<String> = account
            .trim()
            .split(',')
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect();
        let mut v = crate::sync::search(query, Some(SERVICE), None, max);
        if !cuentas.is_empty() {
            if let Some(hits) = v.get_mut("hits").and_then(|h| h.as_array_mut()) {
                hits.retain(|h| {
                    let cuenta = h.get("account").and_then(|a| a.as_str()).unwrap_or("");
                    cuenta.is_empty() || cuentas.iter().any(|c| cuenta.eq_ignore_ascii_case(c))
                });
            }
        }
        v["ok"] = json!(true);
        v["mode"] = json!("local");
        return v;
    }
    // The query goes to the API of every account that is connected.
    let cuentas: Vec<String> = match account.trim() {
        "" => all_accounts(),
        a => a
            .split(',')
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect(),
    };
    let mut hits: Vec<Value> = Vec::new();
    let mut errores: Vec<Value> = Vec::new();
    let mut leidas = 0usize;
    let mut almacenadas = 0usize;
    for c in &cuentas {
        let st = state_of(c);
        if !st
            .get("connected")
            .and_then(|x| x.as_bool())
            .unwrap_or(false)
        {
            continue;
        }
        match list_messages(c, query, "", max, "") {
            Ok(v) => {
                let ids = v
                    .get("messages")
                    .and_then(|m| m.as_array())
                    .cloned()
                    .unwrap_or_default();
                for m in ids {
                    let id = m
                        .get("id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    if id.is_empty() {
                        continue;
                    }
                    match get_message(c, &id) {
                        Ok(raw) => {
                            let parsed = parse_message(&raw);
                            leidas += 1;
                            hits.push(parsed.clone());
                            almacenadas += ingest(std::slice::from_ref(&parsed), c);
                        }
                        Err(e) => errores.push(json!({
                            "account": c,
                            "id": id,
                            "error": redact(&e),
                        })),
                    }
                    if hits.len() >= max {
                        break;
                    }
                }
            }
            Err(e) => errores.push(json!({ "account": c, "error": redact(&e) })),
        }
        if hits.len() >= max {
            break;
        }
    }
    hits.truncate(max);
    json!({
        "ok": true,
        "mode": "gmail",
        "query": query,
        "returned": hits.len(),
        "read": leidas,
        "stored": almacenadas,
        "hits": hits,
        "errors": errores,
    })
}

/// Imports the newest messages of an account into the store.
pub fn sync(account: &str, max_messages: usize) -> Value {
    let max = max_messages.clamp(1, sync_limit_max() as usize);
    let mut leidas = 0usize;
    let almacenadas;
    let mut errores: Vec<Value> = Vec::new();
    match list_messages(account, "", "", max, "") {
        Ok(v) => {
            let ids = v
                .get("messages")
                .and_then(|m| m.as_array())
                .cloned()
                .unwrap_or_default();
            let mut leidas_msgs: Vec<Value> = Vec::new();
            for m in ids {
                let id = m
                    .get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                if id.is_empty() {
                    continue;
                }
                match get_message(account, &id) {
                    Ok(raw) => {
                        leidas += 1;
                        leidas_msgs.push(parse_message(&raw));
                    }
                    Err(e) => errores.push(json!({ "id": id, "error": redact(&e) })),
                }
            }
            almacenadas = ingest(&leidas_msgs, account);
        }
        Err(e) => {
            return json!({ "ok": false, "account": account, "error": redact(&e) });
        }
    }
    json!({
        "ok": true,
        "account": account,
        "read": leidas,
        "stored": almacenadas,
        "errors": errores,
    })
}

// --------------------------------------------------------------------------- //
// The consent of the owner
// --------------------------------------------------------------------------- //

/// A consent that is waiting for the owner.
struct Pending {
    account: String,
    state: String,
    port: u16,
    /// When it expires (the epoch).
    expires_at: u64,
}

/// The consent that is waiting (ONE at a time).
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

/// The consents that were PLANNED: the account, the state and the port.
///
/// MEASURED (2026-12-04): the plan of the owner has to carry the EXACT URL
/// that he has to open.  The plan remembers the state, so the consent that
/// the owner starts later returns THE SAME URL (nothing is bound by the
/// plan and nothing is written on the phone).
static PLANNED: Mutex<BTreeMap<String, (String, u16)>> = Mutex::new(BTreeMap::new());

/// The URL of the consent of an account (the loopback flow) WITHOUT
/// binding the listener.
///
/// It does NOT cross anything: it only builds the URL of Google for the
/// account and remembers the state of it.
pub fn planned_url(account: &str) -> Option<Value> {
    let port = consent_port().clamp(1024, 65535) as u16;
    let state = crate::util_fs::nonce();
    if let Ok(mut p) = PLANNED.lock() {
        p.insert(account.to_string(), (state.clone(), port));
    }
    let url = authorization_url(account, port, &state).ok()?;
    Some(json!({
        "url": url,
        "port": port,
        "steps": steps_of(account, &url, port),
    }))
}

/// The authorization URL of the consent.
pub fn authorization_url(account: &str, port: u16, state: &str) -> Result<String, String> {
    let (client_id, _secret) = oauth_client()?;
    let redirect = format!("http://127.0.0.1:{}", port);
    let params = vec![
        ("client_id".to_string(), client_id),
        ("redirect_uri".to_string(), redirect),
        ("response_type".to_string(), "code".to_string()),
        ("scope".to_string(), SCOPE_READONLY.to_string()),
        ("access_type".to_string(), "offline".to_string()),
        ("prompt".to_string(), "consent".to_string()),
        ("include_granted_scopes".to_string(), "true".to_string()),
        ("login_hint".to_string(), account.to_string()),
        ("state".to_string(), state.to_string()),
    ];
    Ok(format!("{}?{}", AUTH_URL, query_string(&params)))
}

/// The exact steps the owner has to click.
pub fn steps_of(account: &str, url: &str, port: u16) -> Vec<String> {
    vec![
        format!(
            "Open this URL on the phone (Chrome) or on any other device: {}",
            url
        ),
        "Google asks which account to use: pick the account of this row (the daemon cannot choose for you).".to_string(),
        "Accept the permission to READ the mail (the scope is gmail.readonly: sending is NOT asked).".to_string(),
        format!(
            "Google sends the browser back to 127.0.0.1:{}. If the browser is on this phone, the daemon finishes on its own; if it is on another device, copy the `code` of the address bar and give it to `gmail_consent`.",
            port
        ),
        "The daemon exchanges the code for a token and keeps it in the vault (0600). Nothing is sent: this lane only READS.".to_string(),
        format!(
            "Then run `gmail_accounts`: '{}' must appear as connected.",
            account
        ),
    ]
}

/// Starts the consent of an account (or finishes it with a code).
pub fn consent(account: &str, code: Option<&str>) -> Value {
    let cuenta = match resolve_account(account) {
        Some(c) => c,
        None => {
            return json!({
                "ok": false,
                "error": "unknown_account",
                "detail": format!("'{}' is not a Google account of this device", account),
            })
        }
    };
    if let Some(code) = code {
        return finish_consent(&cuenta, code.trim(), None);
    }
    // The listener of the loopback: 127.0.0.1 of THIS device.
    let (listener, port) = match bind_listener() {
        Ok(v) => v,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "no_listener",
                "detail": redact(&e),
            })
        }
    };
    // The state of the plan is reused when the port is the planned one:
    // the URL that the owner opens is EXACTLY the one of the plan.
    let state = match PLANNED.lock().ok().and_then(|p| p.get(&cuenta).cloned()) {
        Some((st, planned_port)) if planned_port == port => st,
        _ => {
            let st = crate::util_fs::nonce();
            if let Ok(mut p) = PLANNED.lock() {
                p.insert(cuenta.clone(), (st.clone(), port));
            }
            st
        }
    };
    let url = match authorization_url(&cuenta, port, &state) {
        Ok(u) => u,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "no_oauth_client",
                "detail": redact(&e),
            })
        }
    };
    let expires_at = now_secs() + consent_timeout_s();
    if let Ok(mut p) = PENDING.lock() {
        *p = Some(Pending {
            account: cuenta.clone(),
            state: state.clone(),
            port,
            expires_at,
        });
    }
    // The thread that waits for the callback.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        if let Some(codigo) = wait_for_code(listener, consent_timeout_s()) {
            let _ = tx.send(codigo);
        }
    });
    // The thread of the daemon that finishes the exchange.
    let cuenta_fin = cuenta.clone();
    std::thread::spawn(move || {
        if let Ok(codigo) = rx.recv_timeout(Duration::from_secs(consent_timeout_s())) {
            let _ = finish_consent(&cuenta_fin, &codigo, None);
        }
    });
    json!({
        "ok": true,
        "account": cuenta,
        "url": url,
        "port": port,
        "expires_in_s": consent_timeout_s(),
        "steps": steps_of(&cuenta, &url, port),
        "manual": "If the browser is on another device, copy the `code` of the address bar and call gmail_consent with {account, code}.",
        "scope": SCOPE_READONLY,
    })
}

/// Binds the listener of the loopback (the configured port, or the next one).
fn bind_listener() -> Result<(std::net::TcpListener, u16), String> {
    let primero = consent_port().clamp(1024, 65535) as u16;
    for delta in 0..20u16 {
        let puerto = primero.wrapping_add(delta);
        if let Ok(l) = std::net::TcpListener::bind(("127.0.0.1", puerto)) {
            return Ok((l, puerto));
        }
    }
    Err("no free port for the loopback of the consent".to_string())
}

/// Waits for the callback of the consent and returns the code.
fn wait_for_code(listener: std::net::TcpListener, timeout_s: u64) -> Option<String> {
    listener.set_nonblocking(true).ok()?;
    let limite = Instant::now() + Duration::from_secs(timeout_s);
    let mut buffer = [0u8; 8192];
    while Instant::now() < limite {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let n = stream.read(&mut buffer).unwrap_or(0);
                let peticion = String::from_utf8_lossy(&buffer[..n]).into_owned();
                let ruta = peticion
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .to_string();
                let (_, query) = ruta.split_once('?').unwrap_or((ruta.as_str(), ""));
                let codigo = parametro(query, "code").unwrap_or_default();
                let estado = parametro(query, "state").unwrap_or_default();
                let cuerpo = if codigo.is_empty() {
                    "<html><body><h1>Gmail consent</h1><p>The authorization did not bring a code. You can close this tab.</p></body></html>"
                } else {
                    "<html><body><h1>Gmail consent</h1><p>Done. You can close this tab.</p></body></html>"
                };
                let respuesta = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    cuerpo.len(),
                    cuerpo
                );
                let _ = stream.write_all(respuesta.as_bytes());
                if codigo.is_empty() {
                    continue;
                }
                // The state must be the one of this consent.
                let esperado = PENDING
                    .lock()
                    .ok()
                    .and_then(|p| p.as_ref().map(|x| x.state.clone()));
                if let Some(esperado) = esperado {
                    if !estado.is_empty() && estado != esperado {
                        continue;
                    }
                }
                return Some(codigo);
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(_) => return None,
        }
    }
    None
}

/// The value of a parameter of a query string.
pub fn parametro(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k == name {
            return Some(percent_decode(v));
        }
    }
    None
}

/// Finishes the consent: the code is exchanged for a token and the token
/// goes to the vault of the instance (0600).
pub fn finish_consent(account: &str, code: &str, state: Option<&str>) -> Value {
    if code.is_empty() {
        return json!({ "ok": false, "error": "no_code" });
    }
    if let Some(s) = state {
        let esperado = PENDING
            .lock()
            .ok()
            .and_then(|p| p.as_ref().map(|x| x.state.clone()));
        if let Some(esperado) = esperado {
            if s != esperado {
                return json!({
                    "ok": false,
                    "error": "state_mismatch",
                    "detail": "the state of the code is not the one of this consent",
                });
            }
        }
    }
    let (client_id, client_secret) = match oauth_client() {
        Ok(c) => c,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "no_oauth_client",
                "detail": redact(&e),
            })
        }
    };
    let port = PENDING
        .lock()
        .ok()
        .and_then(|p| p.as_ref().map(|x| x.port))
        .unwrap_or(consent_port().clamp(1024, 65535) as u16);
    let redirect = format!("http://127.0.0.1:{}", port);
    let form = format!(
        "grant_type=authorization_code&code={}&client_id={}&client_secret={}&redirect_uri={}",
        urlencode(code),
        urlencode(&client_id),
        urlencode(&client_secret),
        urlencode(&redirect)
    );
    let resp = match agent()
        .post(TOKEN_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form.as_bytes())
    {
        Ok(r) => r,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "token_request",
                "detail": redact(&e.to_string()),
            })
        }
    };
    let status = resp.status().as_u16();
    let body = resp.into_body().read_to_vec().unwrap_or_default();
    if status != 200 {
        let txt: String = String::from_utf8_lossy(&body).chars().take(300).collect();
        return json!({
            "ok": false,
            "error": "token_exchange",
            "status": status,
            "detail": redact(&txt),
        });
    }
    let j: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "bad_token_json",
                "detail": e.to_string(),
            })
        }
    };
    let refresh = j
        .get("refresh_token")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let scopes = j
        .get("scope")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if refresh.is_empty() {
        return json!({
            "ok": false,
            "error": "no_refresh_token",
            "detail": "Google did not return a refresh token: the consent must be done with access_type=offline and prompt=consent",
        });
    }
    let entry = json!({
        "account": account,
        "source": "vault",
        "refresh_token": refresh,
        "scopes": scopes,
        "obtained_at": now_secs(),
        "obtained_at_iso": crate::mesh::now_iso(),
        "client_id_sha16": fingerprint(&client_id),
    });
    if let Err(e) = write_vault_entry(account, &entry) {
        return json!({
            "ok": false,
            "error": "vault_write",
            "detail": redact(&e),
        });
    }
    // The token of this account is forgotten: the next call refreshes it.
    invalidate(account);
    json!({
        "ok": true,
        "account": account,
        "scopes": scopes,
        "refresh_sha16": fingerprint(&refresh),
        "vault": vault_file(account).display().to_string(),
        "note": "the token is in the vault of the instance (0600); it is never printed",
    })
}

/// The consent that is waiting for the owner (None when there is none).
pub fn consent_status() -> Value {
    let pending = PENDING.lock().ok().and_then(|p| {
        p.as_ref().map(|x| {
            json!({
                "account": x.account,
                "port": x.port,
                "expires_at": x.expires_at,
                "expires_in_s": x.expires_at.saturating_sub(now_secs()),
            })
        })
    });
    match pending {
        Some(p) => json!({ "ok": true, "pending": p }),
        None => json!({ "ok": true, "pending": Value::Null }),
    }
}

// --------------------------------------------------------------------------- //
// The catalog of the tools and the dispatcher
// --------------------------------------------------------------------------- //

/// The catalog of the tools of this lane.
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "gmail_accounts",
            "description": "The Google accounts of the owner and their state: which ones are connected (with a token), which ones need the consent of the owner, where the token comes from and its fingerprint. The token itself is never printed.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "gmail_messages",
            "description": "Lists the messages of a Gmail account (the headers: id, thread, date, subject, sender and preview). The query `q` is the language of the search box of the phone (from:, is:unread, subject:, has:attachment, after:2026/01/01).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "account": { "type": "string", "description": "The account (the address of the owner). The only connected one is used when it is omitted." },
                    "q": { "type": "string", "description": "The query of the Gmail API." },
                    "label": { "type": "string", "description": "The label (INBOX, SENT, UNREAD, STARRED, DRAFT)." },
                    "max_results": { "type": "integer", "default": crate::effective_config::u64_de("gmail.messages_default_limit", 20), "maximum": crate::effective_config::u64_de("gmail.messages_limit_max", 200) },
                    "page_token": { "type": "string" }
                }
            }
        },
        {
            "name": "gmail_message",
            "description": "Reads ONE message of Gmail, whole (the headers, the body and the attachments). What is read goes into the store of the conversations (service `gmail`, the account inside the document) so the search and the digest see it. The text is never translated.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "account": { "type": "string" },
                    "id": { "type": "string", "description": "The id of the message." }
                },
                "required": ["id"]
            }
        },
        {
            "name": "gmail_search",
            "description": "Searches the mail of the connected accounts with the query of the Gmail API and READS the hits, so they go into the store of the conversations. With local=true it searches the store instead of the API.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "account": { "type": "string", "description": "The account (or several, separated by commas). All the connected ones are used when it is omitted." },
                    "max_results": { "type": "integer", "default": crate::effective_config::u64_de("gmail.search_default_limit", 20), "maximum": crate::effective_config::u64_de("gmail.search_limit_max", 100) },
                    "local": { "type": "boolean", "default": false }
                },
                "required": ["query"]
            }
        },
        {
            "name": "gmail_sync",
            "description": "Imports the newest messages of a Gmail account into the store of the conversations (service `gmail`, the account inside the document).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "account": { "type": "string" },
                    "max_messages": { "type": "integer", "default": crate::effective_config::u64_de("gmail.sync_default_limit", 50), "maximum": crate::effective_config::u64_de("gmail.sync_limit_max", 500) }
                }
            }
        },
        {
            "name": "gmail_consent_plan",
            "description": "The plan of the consent of Gmail: the list of the accounts that HAVE a token and the list of the ones that NEED the consent of the owner, with the EXACT URL that the owner has to open for each one (the loopback flow) and the steps to click. It binds nothing and it crosses nothing.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "gmail_consent",
            "description": "The consent of the owner for a Gmail account: it returns the URL of Google and the exact steps to click. The daemon never crosses the consent screen: the owner clicks. With `code` it finishes a consent done on another device.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "account": { "type": "string", "description": "The account that needs the consent." },
                    "code": { "type": "string", "description": "The code of the address bar (when the browser is not on this device)." }
                },
                "required": ["account"]
            }
        }
    ])
}

/// The dispatcher of the tools of this lane.
pub fn dispatch(name: &str, args: &Value) -> Option<Value> {
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let n = |k: &str| args.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let b = |k: &str| args.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    match name {
        "gmail_accounts" => Some(accounts()),
        "gmail_messages" => Some(messages(
            &s("account"),
            &s("q"),
            &s("label"),
            if n("max_results") == 0 {
                messages_default_limit() as usize
            } else {
                n("max_results")
            },
            &s("page_token"),
        )),
        "gmail_message" => Some(message(&s("account"), &s("id"))),
        "gmail_search" => Some(search(
            &s("query"),
            &s("account"),
            if n("max_results") == 0 {
                search_default_limit() as usize
            } else {
                n("max_results")
            },
            b("local"),
        )),
        "gmail_sync" => Some(sync(
            &s("account"),
            if n("max_messages") == 0 {
                sync_default_limit() as usize
            } else {
                n("max_messages")
            },
        )),
        "gmail_consent" => {
            let codigo = s("code");
            Some(consent(
                &s("account"),
                if codigo.is_empty() {
                    None
                } else {
                    Some(codigo.as_str())
                },
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_id_de_una_conversacion_lleva_la_cuenta() {
        assert_eq!(
            conversation_id("JFCarrb@gmail.com", "18f0a1"),
            "jfcarrb@gmail.com:18f0a1"
        );
        assert_ne!(
            conversation_id("a@gmail.com", "1"),
            conversation_id("b@gmail.com", "1")
        );
    }

    #[test]
    fn la_consulta_se_arma_con_sus_partes() {
        let q = query_string(&[
            (
                "q".to_string(),
                "from:jfcarrb@gmail.com is:unread".to_string(),
            ),
            ("maxResults".to_string(), "20".to_string()),
        ]);
        assert_eq!(
            q,
            "q=from%3Ajfcarrb%40gmail.com%20is%3Aunread&maxResults=20"
        );
    }

    #[test]
    fn un_mensaje_se_parsea_como_el_daemon() {
        let crudo = json!({
            "id": "m1",
            "threadId": "t1",
            "labelIds": ["INBOX", "UNREAD"],
            "internalDate": "1700000000000",
            "snippet": "hola",
            "sizeEstimate": 42,
            "payload": {
                "mimeType": "text/plain",
                "headers": [
                    {"name": "From", "value": "jefe@example.com"},
                    {"name": "Subject", "value": "La cuenta"},
                    {"name": "Date", "value": "Tue, 14 Nov 2023 22:13:20 +0000"}
                ],
                "body": {"data": "SG9sYSBtdW5kbw"}
            }
        });
        let p = parse_message(&crudo);
        assert_eq!(p["id"], "m1");
        assert_eq!(p["thread_id"], "t1");
        assert_eq!(p["from"], "jefe@example.com");
        assert_eq!(p["subject"], "La cuenta");
        assert_eq!(p["body"], "Hola mundo");
        assert_eq!(p["ts"], 1_700_000_000.0);
        assert_eq!(role_of(&p), "them");
    }

    #[test]
    fn el_que_manda_es_el_que_manda() {
        let crudo = json!({
            "id": "m2",
            "threadId": "t2",
            "labelIds": ["SENT"],
            "payload": {"mimeType": "text/plain", "headers": [], "body": {"data": "ZHVxdQ"}}
        });
        let p = parse_message(&crudo);
        assert_eq!(role_of(&p), "me");
        assert_eq!(p["body"], "duqu");
    }

    #[test]
    fn el_html_se_convierte_en_texto() {
        assert_eq!(
            html_to_text("<html><body><p>Hola &amp; adi&oacute;s</p></body></html>"),
            "Hola & adi\u{f3}s"
        );
    }

    #[test]
    fn los_secretos_no_salen_en_el_log() {
        // The access token BEHIND a name: the politics of
        // instancia lo tapa entero.
        let texto = concat!("Authorization: Bearer ya29.", "AbCdEf0123456789ABCDEFGHIJKLMNOPQRSTUV");
        let limpio = redact(texto);
        assert!(!limpio.contains(concat!("ya29.", "AbCdEf0123456789ABCDEFGHIJKLMNOPQRSTUV")));
        assert!(limpio.contains("REDACTADO"));
        // The BARE token: is covered by the Google rule of this module.
        let bare = concat!("the token is ya29.", "AbCdEf0123456789ABCDEFGHIJKLMNOPQRSTUV here");
        let limpio_bare = redact(bare);
        assert!(!limpio_bare.contains(concat!("ya29.", "AbCdEf0123456789ABCDEFGHIJKLMNOPQRSTUV")));
        let con_clave = "refresh_token=1//0abcdefghijklmnopqrstuvwxyz";
        let limpio2 = redact(con_clave);
        assert!(!limpio2.contains("1//0abcdefghijklmnopqrstuvwxyz"));
    }

    #[test]
    fn el_base64url_se_decodifica() {
        assert_eq!(
            decode_base64url("SG9sYSBtdW5kbw").unwrap(),
            b"Hola mundo".to_vec()
        );
        assert_eq!(decode_base64url("").unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn la_huella_no_es_la_cuenta() {
        let h = fingerprint("jfcarrb@gmail.com");
        assert_eq!(h.len(), 16);
        assert!(!h.contains("gmail"));
        assert_eq!(h, fingerprint("JFCarrb@gmail.com"));
    }

    #[test]
    fn las_cuentas_no_se_mezclan() {
        // The SAME thread id in TWO accounts: two conversations, two
        // documents, and each one carries its own account.
        let msg = json!({
            "id": "m1",
            "thread_id": "t1",
            "ts": 1_700_000_000.0,
            "subject": "La cuenta",
            "from": "jefe@example.com",
            "body": "Hola",
            "label_ids": ["INBOX"],
        });
        let a = conversations_of(std::slice::from_ref(&msg), "a@gmail.com");
        let b = conversations_of(std::slice::from_ref(&msg), "b@gmail.com");
        assert_eq!(a.len(), 1);
        assert_eq!(b.len(), 1);
        assert_ne!(a[0]["id"], b[0]["id"]);
        assert_eq!(a[0]["id"], "a@gmail.com:t1");
        assert_eq!(b[0]["id"], "b@gmail.com:t1");
        assert_eq!(a[0]["account"], "a@gmail.com");
        assert_eq!(b[0]["account"], "b@gmail.com");
        assert_eq!(a[0]["service"], "gmail");
        // The text goes as it is (it is NEVER translated).
        assert_eq!(a[0]["messages"][0]["content"], "Hola");
        assert_eq!(a[0]["messages"][0]["role"], "them");
        assert_eq!(a[0]["messages"][0]["account"], "a@gmail.com");
    }

    #[test]
    fn el_codigo_del_consent_llega_decodificado() {
        // MEASURED: Google manda el codigo percent-encoded.
        assert_eq!(
            parametro("code=4%2F0Aean&state=abc", "code").as_deref(),
            Some("4/0Aean")
        );
    }

    #[test]
    fn el_parametro_de_una_consulta_se_busca() {
        assert_eq!(
            parametro("code=abc%2Fdef&state=xyz", "code").as_deref(),
            Some("abc/def")
        );
        assert_eq!(parametro("code=abc", "state"), None);
    }
}
