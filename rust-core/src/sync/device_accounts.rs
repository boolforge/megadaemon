//! The accounts of the device: the ones the provider of the contacts keeps.
//!
//! MEASURED (2026-12-04, the phone): the provider of the contacts of the
//! device (`com.samsung.android.providers.contacts`) keeps a table
//! `accounts` with one row per account of the phone:
//!
//! * the Google accounts of the phone: the row holds the EMAIL of the
//!   account (7 of them on this phone);
//! * the accounts of the device: the phone itself, the two SIMs and the
//!   aggregate account (their names are placeholders, not identifiers);
//! * the accounts of the third-party apps that are installed (Grok, GitHub,
//!   Adobe, Microsoft, ...): their row holds the email of the account of
//!   that app.
//!
//! ONLY the rows whose name IS an identifier (an email) are registered: the
//! rows of the SIM and of the phone hold a placeholder
//! (`primary.sim.account_name`) and the hash of a placeholder would be a
//! lie.
//!
//! The raw value is never stored: the store keeps the hash of the
//! identifier and a masked label (see [crate::accounts]).

use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::PathBuf;

use crate::accounts::{self, Kind};

/// The providers of the contacts of Android (they all write the same schema).
pub const PROVIDERS: &[&str] = &[
    "com.android.providers.contacts",
    "com.samsung.android.providers.contacts",
    "com.google.android.providers.contacts",
];

/// The root of the data of the apps of the device.
fn data_root() -> PathBuf {
    PathBuf::from(
        std::env::var("MD_DEVICE_DATA_ROOT").unwrap_or_else(|_| "/data/data".to_string()),
    )
}

/// The service of an account of the device.
///
/// The type of the row is the package of the app: the Google accounts are
/// the accounts of the service `google` and the ones of Grok are the
/// accounts of the service `grok`, so the chips of the UI speak the same
/// language as the conversations.
fn servicio(account_type: &str) -> String {
    match account_type {
        "com.google" => "google".to_string(),
        "ai.x.grok" => "grok".to_string(),
        "com.whatsapp" => "whatsapp".to_string(),
        "com.github.android" => "github".to_string(),
        "com.microsoft.msa.ltw" | "com.microsoft.appmanager" => "microsoft".to_string(),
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

/// Reads the accounts of the device into the store of the accounts.
///
/// It returns what it did: the accounts it registered (never the identifier
/// itself, only the hash and the masked label) and the reason of every
/// provider it could not read.
pub fn leer() -> Value {
    let mut cuentas: Vec<Value> = vec![];
    let mut errores: Vec<Value> = vec![];
    let mut leidas = 0usize;
    for provider in PROVIDERS {
        let path = db_de(provider);
        if !path.is_file() {
            continue;
        }
        match leer_proveedor(&path, provider) {
            Ok((n, lista)) => {
                leidas += n;
                cuentas.extend(lista);
            }
            Err(e) => errores.push(json!({ "provider": provider, "error": e })),
        }
    }
    json!({
        "ok": errores.is_empty(),
        "accounts_read": leidas,
        "accounts": cuentas,
        "errors": errores,
        "note": "the identifier of an account is never stored: only its hash and a masked label",
    })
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

/// Reads the table `accounts` of one provider of the contacts.
fn leer_proveedor(path: &PathBuf, provider: &str) -> Result<(usize, Vec<Value>), String> {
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
    let mut total = 0usize;
    let mut cuentas: Vec<Value> = vec![];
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
        let source = format!("the provider of the contacts of the device: accounts ({})", provider);
        let cuenta = accounts::register(&svc, kind, &name, &source);
        total += 1;
        cuentas.push(json!({
            "id": cuenta.id,
            "service": svc,
            "kind": cuenta.kind,
            "label": cuenta.label,
        }));
    }
    Ok((total, cuentas))
}
