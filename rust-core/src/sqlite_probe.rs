//! Read-only SQLite queries against device databases.
//!
//! It is used to read the database of the Magisk app (Kitsune saves there
//! the deny list and the policies per package) without depending on whether there is a
//! `sqlite3` in the mobile's PATH.

use rusqlite::OpenFlags;

/// Opens a database in READ ONLY mode. He never writes.
fn open_ro(db: &str) -> Result<rusqlite::Connection, String> {
    rusqlite::Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("no se pudo abrir {}: {}", db, e))
}

/// Returns the first column of each row as text.
pub fn query_column(db: &str, sql: &str) -> Result<Vec<String>, String> {
    let conn = open_ro(db)?;
    let mut stmt = conn.prepare(sql).map_err(|e| format!("prepare: {}", e))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, Option<String>>(0))
        .map_err(|e| format!("query: {}", e))?;
    let mut out = Vec::new();
    for r in rows.flatten() {
        if let Some(v) = r {
            out.push(v);
        }
    }
    Ok(out)
}

/// Returns pairs of the first two columns of each row.
pub fn query_pairs(db: &str, sql: &str) -> Result<Vec<(String, String)>, String> {
    let conn = open_ro(db)?;
    let mut stmt = conn.prepare(sql).map_err(|e| format!("prepare: {}", e))?;
    let rows = stmt
        .query_map([], |r| {
            let a: Option<String> = r.get(0)?;
            let b: Option<String> = r.get(1)?;
            Ok((a.unwrap_or_default(), b.unwrap_or_default()))
        })
        .map_err(|e| format!("query: {}", e))?;
    let mut out = Vec::new();
    for r in rows.flatten() {
        out.push(r);
    }
    Ok(out)
}

/// Lists the tables of a database (useful for discovering the schema).
pub fn tables(db: &str) -> Result<Vec<String>, String> {
    query_column(
        db,
        "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name",
    )
}
