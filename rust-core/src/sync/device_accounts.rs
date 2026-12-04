//! The accounts of the device: EVERY account of EVERY service.
//!
//! MEASURED (2026-12-04, the phone, the daemon runs as root):
//!
//! * the provider of the contacts of the device
//!   (`com.samsung.android.providers.contacts`) keeps a table `accounts`
//!   with 30 rows: 7 Google accounts, the phone, the two SIMs, the aggregate
//!   account, WhatsApp and 20 accounts of apps.  **Only 16 of the 30 rows
//!   hold an identifier** (an email): the other 14 hold a placeholder
//!   (`WhatsApp`, `primary.sim.account_name`, ...).  A placeholder is
//!   NOT an identifier: hashing it would be a lie.
//! * the account manager of Android (`/data/system_ce/0/accounts_ce.db`
//!   and `/data/system_ce/0/account_cache`) keeps 18 rows of 8 distinct
//!   accounts: 7 of them are `com.google` and one is Blinkist.
//! * every AI app keeps its OWN account: Claude, ChatGPT, Grok, MiniMax,
//!   Perplexity and Mistral keep it in their shared preferences and
//!   DeepSeek keeps it in its own database (`app_user_info.email`).
//! * the messengers do NOT keep their account: WhatsApp has no row of
//!   accounts, Telegram has no table of accounts and every database of
//!   Molly is SQLCipher-encrypted.
//!
//! THE RULES
//! ---------
//! * READ-ONLY: nothing is written on the phone and nothing is opened.
//! * the raw identifier is NEVER stored: the store keeps its sha16 (16 hex
//!   chars) and a masked label.
//! * what could NOT be read is recorded as "not read": the hash of the word
//!   `unread` and the label `not read`.  Nothing is invented.
//! * what the daemon can do with the account travels with it
//!   (`availability`) and what is missing for it to be usable
//!   (`missing`).

use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

use crate::accounts::{self, Availability, Kind, Missing};

/// The providers of the contacts of Android (they all write the same schema).
pub const PROVIDERS: &[&str] = &[
    "com.android.providers.contacts",
    "com.samsung.android.providers.contacts",
    "com.google.android.providers.contacts",
];

/// One source of an account inside the shared preferences of an app.
///
/// MEASURED (2026-12-04, the phone): every app keeps its account in its own
/// file and with its own key.  The table below is the measured map: the
/// file, the key of the preference and, when the key carries a hash, the
/// prefix of the key.
pub struct PrefSource {
    /// The service of the account.
    pub service: &'static str,
    /// The package of the app.
    pub package: &'static str,
    /// The prefix of the file, inside `shared_prefs`.
    pub file: &'static str,
    /// The key of the preference (empty: the first email of the file).
    pub key: &'static str,
    /// The prefix of the key (the name of the key carries a hash).
    pub key_prefix: &'static str,
}

/// The accounts of the AI apps that keep them in their shared preferences.
pub const PREF_SOURCES: &[PrefSource] = &[
    PrefSource {
        service: "claude",
        package: "com.anthropic.claude",
        file: "account_prefs",
        key: "known_account",
        key_prefix: "",
    },
    PrefSource {
        service: "claude",
        package: "com.anthropic.claude",
        file: "app_prefs.xml",
        key: "app_remembered_account",
        key_prefix: "",
    },
    PrefSource {
        service: "chatgpt",
        package: "com.openai.chatgpt",
        file: "analytics-android-oai.xml",
        key: "segment.traits",
        key_prefix: "",
    },
    PrefSource {
        service: "grok",
        package: "ai.x.grok",
        file: "INTERCOM_SDK_USER_PREFS.xml",
        key: "",
        key_prefix: "intercomsdk-session-INTERCOM_SDK_EMAIL_ID",
    },
    PrefSource {
        service: "minimax",
        package: "com.minimax.ai",
        file: "com.google.android.gms.signin.xml",
        key: "",
        key_prefix: "googleSignInAccount:",
    },
    PrefSource {
        service: "minimax",
        package: "com.minimax.ai",
        file: "com.google.firebase.auth.api.Store.",
        key: "com.google.firebase.auth.FIREBASE_USER",
        key_prefix: "",
    },
    PrefSource {
        service: "perplexity",
        package: "ai.perplexity.app.android",
        file: "ai.perplexity.app.android_preferences.xml",
        key: "",
        key_prefix: "",
    },
    PrefSource {
        service: "mistral",
        package: "ai.mistral.chat",
        file: "com.google.android.gms.signin.xml",
        key: "",
        key_prefix: "googleSignInAccount:",
    },
];

/// One source of an account inside the database of an app.
pub struct DbSource {
    /// The service of the account.
    pub service: &'static str,
    /// The package of the app.
    pub package: &'static str,
    /// The file, inside `databases`.
    pub file: &'static str,
    /// The table that holds the account.
    pub table: &'static str,
    /// The column that holds the identifier.
    pub column: &'static str,
}

/// The accounts of the AI apps that keep them in their own database.
pub const DB_SOURCES: &[DbSource] = &[DbSource {
    service: "deepseek",
    package: "com.deepseek.chat",
    file: "deepseek_chat.db",
    table: "app_user_info",
    column: "email",
}];

/// One messenger: the identifier of its account is a phone number.
pub struct MessengerSource {
    /// The service of the account.
    pub service: &'static str,
    /// The package of the app.
    pub package: &'static str,
    /// Where the identifier was looked for (the source of the truth).
    pub looked_in: &'static str,
}

/// The messengers of the phone.
///
/// MEASURED (2026-12-04): the account of a messenger is a phone number and
/// NONE of them keeps it in a readable place: the switcher of WhatsApp has
/// no table of accounts, the cache of Telegram has no marker of "self" and
/// EVERY database of Molly is SQLCipher-encrypted.  The account is recorded
/// as "not read" and the source says where it was looked for.
pub const MESSENGERS: &[MessengerSource] = &[
    MessengerSource {
        service: "whatsapp",
        package: "com.whatsapp",
        looked_in: "the switcher of the accounts (databases/account_switcher.db) has NO table of accounts and the own JID is not in the store of this version",
    },
    MessengerSource {
        service: "telegram",
        package: "org.telegram.messenger",
        looked_in: "the shared preferences have only the country of the phone and the cache has no marker of self",
    },
    MessengerSource {
        service: "telegram",
        package: "fork.risin42.nagramx",
        looked_in: "the shared preferences have only the country of the phone and the cache has no marker of self",
    },
    MessengerSource {
        service: "telegram",
        package: "nep.timeline.re_telegram",
        looked_in: "the shared preferences have only the country of the phone and the cache has no marker of self",
    },
    MessengerSource {
        service: "telegram",
        package: "app.fayaz.otgmaster",
        looked_in: "the shared preferences have only the country of the phone and the cache has no marker of self",
    },
    MessengerSource {
        service: "signal",
        package: "im.molly.app",
        looked_in: "EVERY database of the app is SQLCipher-encrypted: the own number is not readable and the cipher is not attacked",
    },
];

/// The root of the data of the apps of the device.
fn data_root() -> PathBuf {
    PathBuf::from(std::env::var("MD_DEVICE_DATA_ROOT").unwrap_or_else(|_| "/data/data".to_string()))
}

/// The root of the data of the SYSTEM of the device (the account manager).
fn system_root() -> PathBuf {
    PathBuf::from(
        std::env::var("MD_DEVICE_SYSTEM_ROOT").unwrap_or_else(|_| "/data/system_ce/0".to_string()),
    )
}

/// The state dir of the daemon (the credentials that it has).
fn state_dir() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir())
}

/// The service of an account of the device.
///
/// The type of the row is the package of the app: the Google accounts are
/// the accounts of the service `google` and the ones of Grok are the
/// accounts of the service `grok`, so the chips of the UI speak the same
/// language as the conversations.
pub fn servicio(account_type: &str) -> String {
    match account_type {
        "com.google" => "google".to_string(),
        "ai.x.grok" => "grok".to_string(),
        "com.whatsapp" => "whatsapp".to_string(),
        "com.github.android" => "github".to_string(),
        "com.microsoft.msa.ltw" | "com.microsoft.appmanager" => "microsoft".to_string(),
        "com.adobe.creativesdk.foundation.auth.adobeID.DC" => "adobe".to_string(),
        "com.a3.sgt.a3playeracount" => "a3player".to_string(),
        "com.meetup.auth" => "meetup".to_string(),
        "com.osp.app.signin" => "osp".to_string(),
        "com.samsung.android.mobileservice" => "samsung".to_string(),
        "com.simejikeyboard.sync.account" => "simejikeyboard".to_string(),
        "com.blinkslabs.blinkist.android" => "blinkist".to_string(),
        "com.google.android.apps.tachyon" => "tachyon".to_string(),
        "com.tripadvisor.android" => "tripadvisor".to_string(),
        "app.revanced" => "revanced".to_string(),
        "elCorteIngles" => "elcorteingles".to_string(),
        other => other.to_string(),
    }
}

/// The database of the contacts of one provider.
fn db_de(provider: &str) -> PathBuf {
    data_root()
        .join(provider)
        .join("databases")
        .join("contacts2.db")
}

/// Whether a character can be part of the local part of an address.
fn es_del_parte_local(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '%' || c == '+' || c == '-'
}

/// The first email of a text (None when there is none).
///
/// It is the scanner of the inventory: it does NOT need the crate of the
/// regular expressions and it is tested apart.
pub fn first_email(text: &str) -> Option<String> {
    let bytes: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if !(c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '%' || c == '+' || c == '-')
        {
            i += 1;
            continue;
        }
        // The local part: it cannot start with a dot and it cannot have two
        // dots in a row (the rule of the addresses).
        let start = i;
        let mut local = String::new();
        let mut prev_dot = true;
        let mut valido = true;
        while i < bytes.len() {
            let c = bytes[i];
            if c == '@' {
                break;
            }
            // The local part only accepts the characters of an address: a
            // quote or a space means that this is NOT an address.
            if !es_del_parte_local(c) {
                valido = false;
                break;
            }
            if c == '.' {
                if prev_dot {
                    valido = false;
                    break;
                }
                prev_dot = true;
            } else {
                prev_dot = false;
            }
            local.push(c);
            i += 1;
        }
        if !valido
            || i >= bytes.len()
            || bytes[i] != '@'
            || local.is_empty()
            || local.ends_with('.')
        {
            i = start + 1;
            continue;
        }
        i += 1; // the '@'
        let dom_start = i;
        while i < bytes.len() {
            let c = bytes[i];
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                i += 1;
            } else {
                break;
            }
        }
        let domain: String = bytes[dom_start..i].iter().collect();
        if domain.contains('.') && !domain.ends_with('.') && !domain.starts_with('.') {
            let tld = domain.rsplit('.').next().unwrap_or("");
            if tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()) {
                return Some(format!("{}@{}", local, domain));
            }
        }
        i = start + 1;
    }
    None
}

/// The value of a preference of a shared preferences file.
///
/// `key` is the exact name of the preference; `key_prefix` is the prefix
/// of the name (the name of the key carries a hash).
pub fn pref_value(text: &str, key: &str, key_prefix: &str) -> Option<String> {
    if !key.is_empty() {
        return pref_by_key(text, &format!("name=\"{}\"", key));
    }
    if !key_prefix.is_empty() {
        return pref_by_prefix(text, key_prefix);
    }
    None
}

/// The value of the preference whose name is exactly `needle`.
fn pref_by_key(text: &str, needle: &str) -> Option<String> {
    let mut from = 0usize;
    loop {
        let idx = text[from..].find(needle)?;
        let at = from + idx;
        let after = at + needle.len();
        let gt = match text[after..].find('>') {
            Some(p) => after + p + 1,
            None => return None,
        };
        let end = match text[gt..].find('<') {
            Some(p) => gt + p,
            None => return None,
        };
        let value = text[gt..end].trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
        from = after;
    }
}

/// The value of the FIRST preference whose name starts with `prefix`.
fn pref_by_prefix(text: &str, prefix: &str) -> Option<String> {
    let needle = format!("name=\"{}", prefix);
    let mut from = 0usize;
    loop {
        let Some(idx) = text[from..].find(&needle) else {
            return None;
        };
        let at = from + idx;
        let after = at + needle.len();
        let close = match text[after..].find('"') {
            Some(p) => after + p,
            None => return None,
        };
        let gt = match text[close..].find('>') {
            Some(p) => close + p + 1,
            None => return None,
        };
        let end = match text[gt..].find('<') {
            Some(p) => gt + p,
            None => return None,
        };
        let value = text[gt..end].trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
        from = close;
    }
}

/// The account of an app that keeps it in its shared preferences.
///
/// It returns the identifier (the email) when the app has one.  It reads
/// ONE file: the first one whose name starts with the prefix of the source.
pub fn read_pref_source(src: &PrefSource) -> Option<String> {
    let dir = data_root().join(src.package).join("shared_prefs");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with(src.file))
        .collect();
    names.sort();
    for name in names {
        let Ok(text) = std::fs::read_to_string(dir.join(&name)) else {
            continue;
        };
        let found = if src.key.is_empty() && src.key_prefix.is_empty() {
            first_email(&text)
        } else {
            pref_value(&text, src.key, src.key_prefix)
                .and_then(|v| first_email(&v))
                .or_else(|| first_email(&text))
        };
        if let Some(email) = found {
            return Some(email);
        }
    }
    None
}

/// The account of an app that keeps it in its own database.
pub fn read_db_source(src: &DbSource) -> Option<String> {
    let path = data_root()
        .join(src.package)
        .join("databases")
        .join(src.file);
    if !path.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let sql = format!("SELECT \"{}\" FROM \"{}\" LIMIT 5", src.column, src.table);
    let mut stmt = conn.prepare(&sql).ok()?;
    let rows = stmt.query_map([], |r| r.get::<_, Option<String>>(0)).ok()?;
    for value in rows.filter_map(|r| r.ok().flatten()) {
        let value = value.trim().to_string();
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

/// The value of ONE cell of a database (the identifier of an account).
///
/// It reads the value and FORGETS it: the caller hashes it and stores the
/// hash.  `None` when the table (or the row) is not there.
pub fn valor_de(conn: &Connection, sql: &str) -> Option<String> {
    let mut stmt = conn.prepare(sql).ok()?;
    let filas = stmt.query_map([], |r| r.get::<_, Option<String>>(0)).ok()?;
    for valor in filas.filter_map(|r| r.ok().flatten()) {
        let valor = valor.trim().to_string();
        if !valor.is_empty() {
            return Some(valor);
        }
    }
    None
}

/// One account that was found in the device.
///
/// THE RAW IDENTIFIER LIVES HERE AND NOWHERE ELSE: it is hashed, masked
/// and forgotten as soon as the account is registered.
pub struct Found {
    /// The service of the account.
    pub service: String,
    /// The kind of the identifier.
    pub kind: Kind,
    /// The identifier, exactly as it was read.
    pub identifier: String,
    /// Where it was read from.
    pub source: String,
    /// What the daemon can do with it today.
    pub availability: Availability,
    /// What is missing for it to be usable.
    pub missing: Missing,
}

impl Found {
    /// The account of the inventory without its raw identifier.
    pub fn to_json(&self) -> Value {
        // An identifier that could NOT be read is the hash of the word
        // `unread` (the same rule of the store).
        let (hash, label) = if self.identifier.trim().is_empty() {
            (
                accounts::hash16(accounts::UNREAD),
                accounts::UNREAD_LABEL.to_string(),
            )
        } else {
            (
                accounts::hash16(&self.identifier),
                accounts::mask(self.kind, &self.identifier),
            )
        };
        json!({
            "id": accounts::id_of(&self.service, self.kind, &hash),
            "service": self.service,
            "kind": self.kind.as_str(),
            "label": label,
            "hash": hash,
            "source": self.source,
            "availability": self.availability.as_str(),
            "missing": self.missing.as_str(),
            "usable": self.availability != Availability::Nothing,
        })
    }
}

/// The account of the inventory as an entry of the store.
fn entrada(found: &Found) -> accounts::Entry {
    accounts::Entry {
        service: found.service.clone(),
        kind: found.kind,
        identifier: found.identifier.clone(),
        source: found.source.clone(),
        availability: found.availability,
        missing: found.missing,
    }
}

/// Registers the accounts of the inventory in the store (and forgets them).
///
/// The store is written ONCE: the hub reads the inventory on every cycle
/// and the store has forty accounts.
fn registrar(found: &[Found]) -> Vec<accounts::Ref> {
    let entries: Vec<accounts::Entry> = found.iter().map(entrada).collect();
    accounts::register_all(&entries)
}

/// Reads the accounts of the device into the store of the accounts.
///
/// It returns what it did: the accounts it registered (never the identifier
/// itself, only the hash and the masked label) and the reason of every
/// provider it could not read.
pub fn leer() -> Value {
    let (found, errors) = inventario();
    let _refs = registrar(&found);
    // The answer carries the state of every account: what the daemon can
    // do with it today and what is missing for it to be usable.
    let cuentas: Vec<Value> = found.iter().map(|f| f.to_json()).collect();
    json!({
        "ok": errors.is_empty(),
        "accounts_read": found.len(),
        "accounts": cuentas,
        "errors": errors,
        "note": "the identifier of an account is never stored: only its hash and a masked label",
    })
}

/// THE INVENTORY of every account of the device (read-only).
///
/// The order is the order of the sources: the provider of the contacts, the
/// account manager of Android, the AI apps, the messengers and the
/// credentials of the daemon.
fn inventario() -> (Vec<Found>, Vec<Value>) {
    let mut found: Vec<Found> = vec![];
    let mut errores: Vec<Value> = vec![];

    // 1) the provider of the contacts (the Google accounts and the accounts
    //    of the apps that are installed).
    for provider in PROVIDERS {
        let path = db_de(provider);
        if !path.is_file() {
            continue;
        }
        match leer_proveedor(&path, provider) {
            Ok(lista) => found.extend(lista),
            Err(e) => errores.push(json!({ "provider": provider, "error": e })),
        }
    }

    // 2) the account manager of Android (every authenticator of the device).
    match leer_cuenta_del_sistema() {
        Ok(lista) => found.extend(lista),
        Err(e) => errores.push(json!({
            "provider": "the account manager of Android",
            "error": e
        })),
    }

    // 3) the AI apps: each one keeps its account in its own store.
    found.extend(leer_apps());

    // 4) the messengers: the identifier is NOT readable and it is recorded
    //    as "not read" (nothing is invented).
    found.extend(leer_mensajeros());

    // 5) the credentials of the daemon (the Drive credential and the token
    //    of GitHub).
    let (credenciales, errs) = leer_credenciales();
    found.extend(credenciales);
    errores.extend(errs);

    (found, errores)
}

/// Reads the table `accounts` of one provider of the contacts.
fn leer_proveedor(path: &Path, provider: &str) -> Result<Vec<Found>, String> {
    let conn = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("open: {e}"))?;
    let mut stmt = conn
        .prepare("SELECT account_type, account_name FROM accounts")
        .map_err(|e| format!("prepare: {e}"))?;
    let filas = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            ))
        })
        .map_err(|e| format!("query: {e}"))?;
    let mut out: Vec<Found> = vec![];
    for fila in filas.flatten() {
        let (account_type, account_name) = fila;
        let name = account_name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        // Only the rows whose name IS an identifier are registered.
        let kind = if name.contains('@') {
            Kind::Email
        } else {
            continue;
        };
        let svc = servicio(account_type.trim());
        let source = format!(
            "the provider of the contacts of the device: accounts ({})",
            provider
        );
        out.push(Found {
            service: svc,
            kind,
            identifier: name,
            source,
            availability: Availability::Nothing,
            missing: Missing::Login,
        });
    }
    Ok(out)
}

/// Reads the account manager of Android.
///
/// MEASURED (2026-12-04, the phone): 18 rows of 8 distinct accounts in
/// `/data/system_ce/0/accounts_ce.db` (the table `accounts`) and one file
/// per authenticator in `/data/system_ce/0/account_cache`.
fn leer_cuenta_del_sistema() -> Result<Vec<Found>, String> {
    let root = system_root();
    let mut out: Vec<Found> = vec![];
    let db = root.join("accounts_ce.db");
    if db.is_file() {
        let conn = Connection::open_with_flags(
            &db,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| format!("open: {e}"))?;
        let mut stmt = conn
            .prepare("SELECT name, type FROM accounts")
            .map_err(|e| format!("prepare: {e}"))?;
        let filas = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            })
            .map_err(|e| format!("query: {e}"))?;
        for fila in filas.flatten() {
            let (name, ty) = fila;
            let name = name.trim().to_string();
            if !name.contains('@') {
                continue;
            }
            let svc = servicio(ty.trim());
            let source = "the account manager of Android: accounts_ce.db (accounts)";
            out.push(Found {
                service: svc,
                kind: Kind::Email,
                identifier: name,
                source: source.to_string(),
                availability: Availability::Nothing,
                missing: Missing::Login,
            });
        }
    }
    // The cache of the details: one file per authenticator (it holds the
    // name of the account and the authenticator that serves it).
    let cache = root.join("account_cache");
    if cache.is_dir() {
        let mut names: Vec<String> = std::fs::read_dir(&cache)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        for name in names {
            let Ok(text) = std::fs::read_to_string(cache.join(&name)) else {
                continue;
            };
            let Some(email) = first_email(&text) else {
                continue;
            };
            let auth = between(&text, "authenticator=\"", "\"").unwrap_or_default();
            let svc = if auth.is_empty() {
                "android".to_string()
            } else {
                servicio(auth.trim())
            };
            let source = format!(
                "the account manager of Android: account_cache/{} (authenticator {})",
                name, auth
            );
            out.push(Found {
                service: svc,
                kind: Kind::Email,
                identifier: email,
                source,
                availability: Availability::Nothing,
                missing: Missing::Login,
            });
        }
    }
    Ok(out)
}

/// Reads the account of every AI app (from its OWN store).
///
/// MEASURED (2026-12-04, the phone): Claude, ChatGPT, Grok, MiniMax,
/// Perplexity and Mistral keep the account in their shared preferences and
/// DeepSeek keeps it in its own database.  Poe has no shared preferences at
/// all and Gemini takes the account of the account manager of Google.
fn leer_apps() -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    for src in PREF_SOURCES {
        if !data_root().join(src.package).is_dir() {
            continue;
        }
        let source = format!(
            "the store of the app: {}/shared_prefs/{}",
            src.package, src.file
        );
        match read_pref_source(src) {
            Some(email) => out.push(Found {
                service: src.service.to_string(),
                kind: Kind::Email,
                identifier: email,
                source,
                availability: Availability::Session,
                missing: Missing::Nothing,
            }),
            None => out.push(Found {
                service: src.service.to_string(),
                kind: Kind::Email,
                identifier: String::new(),
                source: format!(
                    "the store of the app: {}/shared_prefs/{} (the account was NOT read)",
                    src.package, src.file
                ),
                availability: Availability::Nothing,
                missing: Missing::Login,
            }),
        }
    }
    for src in DB_SOURCES {
        if !data_root().join(src.package).is_dir() {
            continue;
        }
        let source = format!(
            "the store of the app: {}/databases/{} ({} .{})",
            src.package, src.file, src.table, src.column
        );
        match read_db_source(src) {
            Some(email) => out.push(Found {
                service: src.service.to_string(),
                kind: Kind::Email,
                identifier: email,
                source,
                availability: Availability::Session,
                missing: Missing::Nothing,
            }),
            None => out.push(Found {
                service: src.service.to_string(),
                kind: Kind::Email,
                identifier: String::new(),
                source: format!(
                    "the store of the app: {}/databases/{} (the account was NOT read)",
                    src.package, src.file
                ),
                availability: Availability::Nothing,
                missing: Missing::Login,
            }),
        }
    }
    out
}

/// Reads the accounts of the messengers (the identifier is not readable).
fn leer_mensajeros() -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    for src in MESSENGERS {
        if !data_root().join(src.package).is_dir() {
            continue;
        }
        out.push(Found {
            service: src.service.to_string(),
            kind: Kind::Phone,
            identifier: String::new(),
            source: format!("the store of the app: {}", src.looked_in),
            availability: Availability::Session,
            missing: Missing::Nothing,
        });
    }
    out
}

/// Reads the credentials of the daemon (the Drive credential and the token
/// of GitHub) and the account that each one serves.
///
/// The account of a credential is NOT in the file: the file carries only the
/// secret.  The account is the one that the API says (the lane of Gmail
/// asks Google and the GitHub API asks GitHub), so it is NOT read here: the
/// file only says WHICH credential there is.
fn leer_credenciales() -> (Vec<Found>, Vec<Value>) {
    let mut out: Vec<Found> = vec![];
    let mut errores: Vec<Value> = vec![];
    let dir = state_dir();

    // The credential of Drive (it serves ONE Google account).
    let cred = dir.join("gdrive_credentials.json");
    if cred.is_file() {
        let source = format!("the credential of the daemon: {}", cred.display());
        match std::fs::read_to_string(&cred) {
            Ok(text) => {
                let email = between(&text, "\"account\"", "\"")
                    .map(|c| c.trim().trim_matches('"').trim().to_string())
                    .filter(|c| c.contains('@'))
                    .unwrap_or_default();
                if email.is_empty() {
                    // The file does NOT say which account it serves: the
                    // account is asked to the API (the lane of Gmail does
                    // it).  It is recorded as "not read".
                    out.push(Found {
                        service: "drive".to_string(),
                        kind: Kind::Email,
                        identifier: String::new(),
                        source: format!(
                            "{} (the file does not name the account: the API says it)",
                            source
                        ),
                        availability: Availability::Token,
                        missing: Missing::Nothing,
                    });
                } else {
                    out.push(Found {
                        service: "drive".to_string(),
                        kind: Kind::Email,
                        identifier: email,
                        source,
                        availability: Availability::Token,
                        missing: Missing::Nothing,
                    });
                }
            }
            Err(e) => errores.push(json!({
                "credential": "gdrive_credentials.json",
                "error": e.to_string(),
            })),
        }
    }

    // The token of GitHub (it serves ONE account of GitHub).
    let ght = dir.join(".gh_token");
    if ght.is_file() {
        let source = format!("the token of the daemon: {}", ght.display());
        match std::fs::read_to_string(&ght) {
            Ok(text) => {
                if text.trim().is_empty() {
                    errores.push(json!({
                        "credential": ".gh_token",
                        "error": "the file is empty",
                    }));
                } else {
                    // The token does NOT name the account: the GitHub API
                    // says it.  The account is recorded as "not read" with
                    // the token that serves it.
                    out.push(Found {
                        service: "github".to_string(),
                        kind: Kind::User,
                        identifier: String::new(),
                        source: format!(
                            "{} (the token does not name the account: the API says it)",
                            source
                        ),
                        availability: Availability::Token,
                        missing: Missing::Nothing,
                    });
                }
            }
            Err(e) => errores.push(json!({
                "credential": ".gh_token",
                "error": e.to_string(),
            })),
        }
    }

    (out, errores)
}

// --------------------------------------------------------------------------- //
// The plan of the owner: what is missing and the exact step
// --------------------------------------------------------------------------- //

/// The exact step the owner has to take for an account.
///
/// The rules are the ones of the daemon: nobody crosses a consent screen
/// and nobody types a password.  The step says what the owner has to do.
pub fn paso_de(service: &str, kind: Kind, missing: Missing, label: &str) -> String {
    match missing {
        Missing::Nothing => "nothing: the daemon can use this account today".to_string(),
        Missing::Consent => match service {
            "google" | "gmail" | "drive" => format!(
                "run `gmail_consent` with account={}: the daemon binds 127.0.0.1:<port> and returns the URL of Google (the loopback flow). Open that URL, pick THIS account in the picker of Google and accept the permission to READ the mail (the scope is gmail.readonly: sending is NOT asked). The daemon never types your password.",
                label
            ),
            other => format!(
                "the owner has to accept the consent screen of {}: the daemon NEVER crosses a consent screen",
                other
            ),
        },
        Missing::Login => match kind {
            Kind::Phone => format!(
                "open the app of {} and log in with the phone number: the store of the app does NOT keep the identifier (it is encrypted or it is not there), so the daemon can only read the conversations of the device, never to answer as the owner",
                service
            ),
            _ => format!(
                "run `login_app` with app={} and account={}: the driver opens the app, taps THAT row of the picker and STOPS at the password: the owner types it (the driver never types a password nor a 2FA code)",
                service, label
            ),
        },
        Missing::Token => format!(
            "a token of {} has to be obtained: the harvest found nothing usable and nobody can create one",
            service
        ),
    }
}

/// THE PLAN: what is missing for every account and the exact step.
///
/// It is the answer of the tool `accounts_prepare`.  It refreshes the
/// inventory, it registers every account in the store and it tells the
/// owner, in order, what he has to click.
pub fn prepare(service: Option<&str>) -> Value {
    let (found, errors) = inventario();
    let refs = registrar(&found);
    let mut items: Vec<Value> = vec![];
    let mut steps: Vec<Value> = vec![];
    for (f, ref_acc) in found.iter().zip(refs.iter()) {
        // The identifier is registered (hashed and forgotten) and it is kept
        // in memory ONLY for the step of the owner.
        let label = if f.identifier.is_empty() {
            accounts::UNREAD_LABEL.to_string()
        } else {
            accounts::mask(f.kind, &f.identifier)
        };
        let paso = paso_de(&f.service, f.kind, f.missing, &label);
        let mut item = json!({
            "id": ref_acc.id,
            "service": f.service,
            "kind": f.kind.as_str(),
            "label": label,
            "hash": accounts::hash16(&f.identifier),
            "source": f.source,
            "availability": f.availability.as_str(),
            "missing": f.missing.as_str(),
            "usable": f.availability != Availability::Nothing,
            "step": paso,
        });
        if let Some(s) = service {
            if f.service != s {
                continue;
            }
        }
        // The raw identifier travels ONLY for the accounts that need an
        // action of the owner (he has to use that exact account).
        if f.missing != Missing::Nothing && !f.identifier.is_empty() {
            item["account"] = json!(f.identifier);
        }
        items.push(item.clone());
        if f.missing != Missing::Nothing {
            steps.push(item.clone());
        }
    }
    // The order of the work of the owner: the consent, then the login and
    // then the token.
    steps.sort_by_key(|s| {
        let m = s["missing"].as_str().unwrap_or("");
        match m {
            "consent" => 0u8,
            "login" => 1,
            "token" => 2,
            _ => 3,
        }
    });
    let mut pendientes = steps.len();
    for s in steps.iter_mut() {
        s["order"] = json!(pendientes);
        pendientes = pendientes.saturating_sub(1);
    }
    json!({
        "ok": errors.is_empty(),
        "accounts": items.len(),
        "total": items.len(),
        "pending": steps.len(),
        "accounts_list": items,
        "steps": steps,
        "errors": errors,
        "note": "the raw identifier travels ONLY for the accounts that need an action of the owner; the store keeps its hash and a masked label",
    })
}

/// The text between two marks (None when it is not there).
fn between(text: &str, start: &str, end: &str) -> Option<String> {
    let at = text.find(start)? + start.len();
    let rest = &text[at..];
    let until = rest.find(end)?;
    Some(rest[..until].to_string())
}

/// of GitHub) and the account that each one serves.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scanner_finds_the_email_and_leaves_the_rest() {
        assert_eq!(
            first_email("<string name=\"known_account\">jfcarrb@gmail.com</string>"),
            Some("jfcarrb@gmail.com".to_string())
        );
        assert_eq!(
            first_email("{\"traits\":{\"email\":\"inesbenitezmendez@gmail.com\"}}"),
            Some("inesbenitezmendez@gmail.com".to_string())
        );
        assert_eq!(first_email("no address here"), None);
        assert_eq!(first_email("a@b"), None);
        assert_eq!(first_email("@example.com"), None);
        assert_eq!(first_email("name@host"), None);
    }

    #[test]
    fn the_scanner_does_not_accept_a_path_or_a_version() {
        assert_eq!(first_email("com.google.android.gms"), None);
        assert_eq!(first_email("1.2.3"), None);
        assert_eq!(first_email("file.xml"), None);
    }

    #[test]
    fn the_value_of_a_preference_is_read_by_its_key() {
        let xml = "<map><string name=\"known_account\">jfcarrb@gmail.com</string>\
                   <string name=\"other\">nope</string></map>";
        assert_eq!(
            pref_value(xml, "known_account", ""),
            Some("jfcarrb@gmail.com".to_string())
        );
        assert_eq!(pref_value(xml, "missing", ""), None);
    }

    #[test]
    fn the_value_of_a_preference_is_read_by_the_prefix_of_its_key() {
        // MEASURED 2026-12-04: the name of the key carries a hash.
        let xml = "<map><string name=\"googleSignInAccount:4450CACC1AC99BB50CADFED4449B2DA2\">\
                   josefranciscocarrascobenitez@gmail.com</string></map>";
        assert_eq!(
            pref_value(xml, "", "googleSignInAccount:"),
            Some("josefranciscocarrascobenitez@gmail.com".to_string())
        );
        assert_eq!(pref_value(xml, "", "other:"), None);
    }

    #[test]
    fn the_service_of_a_type_is_the_language_of_the_chips() {
        assert_eq!(servicio("com.google"), "google");
        assert_eq!(servicio("ai.x.grok"), "grok");
        assert_eq!(servicio("com.whatsapp"), "whatsapp");
        assert_eq!(servicio("com.github.android"), "github");
        assert_eq!(servicio("com.microsoft.msa.ltw"), "microsoft");
        assert_eq!(servicio("com.microsoft.appmanager"), "microsoft");
        // An unknown type keeps its name.
        assert_eq!(servicio("com.example.app"), "com.example.app");
    }

    #[test]
    fn the_text_between_two_marks_is_read() {
        assert_eq!(
            between(
                "<a authenticator=\"com.google\">x",
                "authenticator=\"",
                "\""
            ),
            Some("com.google".to_string())
        );
        assert_eq!(between("nothing", "a", "b"), None);
    }
}
