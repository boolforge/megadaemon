//! **ACP session persistence in SQLite** (`acp_sesion_store.rs`).
//!
//! ## Purpose
//!
//! `protocol_acp/sesion.rs` keeps the ACP sessions **in the process
//! memory** (`docs/DECISION_ACP.md` §3.2: «the persistence of sessions ...
// ! is another module").  This module is that other module: a **SQLite store**
//! that persists the **same model** that exists today in memory (`id`, `cwd`,
//! `mode`, `parent`, `state`, history, `turns`) and restores it as is,
// ! with the **epoch** semantics of pattern 4 (compacting **does not delete**).
//!
// ! The rule of the repo is that every new capability lives in Rust inside the
// ! daemon; this module is only the **store**: it decides nothing about ACP, it does
// ! do not talk to the client and it does not depend on the protocol.  What it does
//! decide (validate a row, compute the next `seq`, tell whether a message goes into the
// ! live view) are **pure** functions, testable without a database.
//!
//! ## Measured sources
//!
//! * `docs/RE_DEVIN_CLI_RUST.md` §4.1 — literal DDL measured from the reference
//!   product: `sessions(id, working_directory, …, current_epoch)`,
//!   `messages(…, compaction_epoch, sequence_number,
//!   UNIQUE(session_id, compaction_epoch, sequence_number))` and index
//!   `idx_messages_session_epoch`.
//! * `docs/PATRONES_CLI_RUST_DEFINICION.md` §Pattern 4 (the compaction marks
// !   an **epoch**, it does not delete) and §Pattern 10 (SQLite schema of sessions).
//! * `rust-core/src/compaction_epoch.rs` — the epoch semantics already
//!   implemented: a **global** `seq` that does not restart, live view = current
// !   epoch, full history queryable by epoch.
//! * `rust-core/src/protocol_acp/sesion.rs` — the ACP model that exists today
// !   in memory (id, cwd, mode, parent, state, messages, turns) and the
//!   state names (`activa` / `cancelada` / `terminada`).
//! * `rust-core/src/protocol_acp/updates.rs` — the `session/update` that
//!   go into the history (a heterogeneous JSON `Value`).
//! * `rust-core/src/board.rs` — the rusqlite pattern of the repo: file in the
//!   `state_dir`, `busy_timeout`, WAL with degradation to DELETE,
//!   `schema_version` in a `*_meta` table, idempotent schema.
//!
// ! ##What is NOT measured
//!
// ! * The DDL of the 10 tables of the reference product **is not copied**: the
//!   **measured** DDL is used, which is already transcribed in
//!   `rust-core/src/board_schema.rs` (`docs/RE_DEVIN_CLI_RUST.md` §4.1).
//! * The behavior on the **phone** (`su -mm -c`) is not measured: the repo
// !   only verifies types, tests and contracts.
//!
// ! ## The MEASURED schema is the schema of this store (pattern 10)
//!
// ! MEASURED (2026-11-28): the measured schema is the one of the **sessions**
//! (`sessions`, `messages`, `message_nodes`, `subagent_heads`,
//! `tool_call_state`, `prompt_history`, `rendered_commits`,
//! `live_row_times`, `session_window_tools`, `app_state`).  This store
//! **uses those tables** (before it used its own `acp_*` ones and the measured
// ! schema was an unused module).
//!
//! Database file: **`board.sqlite`** inside the `state_dir`
//! (`state_dir::state_dir()`): the instance has **one** SQLite database and in
//! it the board (`board.rs`) and the sessions live together.
//!
// ! | table | who uses it |
//! |---|---|
//! | `sessions` | the session row (`id`, `working_directory`, `backend_type`, `current_epoch`, …) |
//! | `message_nodes` | the **FOREST** (pattern 3): the topology of the message nodes (`node_id`, `parent_node_id`) |
//! | `messages` | the history (global `sequence_number`, `compaction_epoch`, `role`, `content`, `tool_calls_json`) |
//! | `app_state` | the schema version **and** the ACP fields that the measured schema does not have (`estado`, `padre`, `turnos`), with the key `acp:sesion:<id>` |
//! | `acp_session_extensions` | **own extension**: the key/value extensions of a session |
//! | `acp_sessions_borradas` | **own extension**: the tombstone (it tells «it never existed» from «it was deleted») |
//!
//! The indexes are the **measured** ones: `idx_message_nodes_session`,
//! `idx_messages_session_epoch`, `idx_sessions_activity` and
//! `idx_sessions_hidden`.
//!
// ! ## Correspondence with the measured DDL
//!
// ! | measured DDL | here |
//! |---|---|
//! | `sessions.working_directory` | the ACP `cwd` |
//! | `sessions.backend_type` | the ACP `mode` (empty ⇒ `None`) |
//! | `sessions.last_activity_at` | the ACP `updated_at` |
//! | `messages.role` / `messages.content` | the ACP `rol` / `contenido` |
//! | `messages.tool_calls_json` | the **exact** ACP `Value` (the whole `session/update`: without it the round-trip loses information) |
//! | `messages.timestamp` | the `created_at` of the message |
//! | *(does not exist)* | `es_resumen`: it is **deduced** from the `role` (`"resumen"`) |
//! | *(does not exist)* | `estado`, `padre` and `turnos`: they go into `app_state` (`acp:sesion:<id>`) |
//!
//! ## Decisions
//!
//! * **Deleting is EXPLICIT**: `borrar_sesion` is the **only** operation that
// !   removes rows.  Saving, compacting, reverting or loading **do not** delete
// !   anything (pattern 4: the compaction marks an epoch, it does not delete).
//! * The deletion leaves a tombstone (`acp_sessions_borradas`) ⇒ a typed error
//!   tells «it never existed» ([`ErrorStore::SesionNoExiste`]) from
//!   «it existed and it was deleted» ([`ErrorStore::SesionYaBorrada`]).
//! * **`seq` is global per session** and **does not restart**: neither when compacting,
//!   nor when reloading, nor when reopening the database.  It is the `sequence_number` of the
//!   measured DDL.
//!
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// ACP sessions database file inside the `state_dir`.
///
// / MEASURED (2026-11-28, pattern 10): it is the **same** file as the board
/// (`board.sqlite`): the instance has **one** SQLite database and in it
// / the board tables and the **measured** schema of the sessions live together.
// / That way the measured schema is not a dead module: it is the real schema.
pub const ACPS_DB_FILE: &str = crate::board_schema::DB_FILE;

/// Schema version of this store (`schema_version` key of `app_state`).
pub const SCHEMA_VERSION: i64 = 1;

// / Seconds to wait for SQLite to release a lock (the same value that
/// `board.rs` uses).
pub const BUSY_TIMEOUT_MS: u32 = 5_000;

// =============================================================================
// TYPED ERRORS
// =============================================================================

/// Store errors: a **type**, not a `String`.
///
// / MEASURED (pattern 5): the caller decides whether to degrade, retry or fix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorStore {
    // / The session does not exist (it never existed in this database).
    SesionNoExiste(String),
    // / The session existed, it was explicitly deleted and it is still asked for.
    ///
    /// Telling it apart from [`ErrorStore::SesionNoExiste`] matters: deleting is
    // / an explicit decision and **resurrecting** a deleted session also
    // / has to be explicit.
    SesionYaBorrada(String),
    // / The database does not have the schema this code expects.
    ///
    // / MEASURED: the measured DDL and the one of this store are different; if someone
    // / opens here a database with another shape, the failure has to be
    // / explicit and not a generic SQL error.
    EsquemaIncompatible(String),
    // / There is already a message with the same key
    /// (`session_id`, `compaction_epoch`, `sequence_number`) with **another**
    /// content.
    MensajeDuplicado {
        session_id: String,
        compaction_epoch: u32,
        sequence_number: u64,
    },
    /// The message with that `id` does not exist (it cannot be updated).
    MensajeNoExiste(String),
    // / The data that is wanted to be saved is not valid.
    DatosInvalidos(String),
    // / Another SQLite or disk error.
    Sqlite(String),
}

impl std::fmt::Display for ErrorStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorStore::SesionNoExiste(id) => write!(f, "no existe la sesión {}", id),
            ErrorStore::SesionYaBorrada(id) => {
                write!(f, "la sesión {} fue borrada (borrado explícito)", id)
            }
            ErrorStore::EsquemaIncompatible(m) => {
                write!(f, "esquema incompatible con este store: {}", m)
            }
            ErrorStore::MensajeDuplicado {
                session_id,
                compaction_epoch,
                sequence_number,
            } => write!(
                f,
                "mensaje duplicado en {} (epoch {}, seq {})",
                session_id, compaction_epoch, sequence_number
            ),
            ErrorStore::MensajeNoExiste(id) => write!(f, "no existe el mensaje {}", id),
            ErrorStore::DatosInvalidos(m) => write!(f, "datos inválidos: {}", m),
            ErrorStore::Sqlite(m) => write!(f, "error de SQLite: {}", m),
        }
    }
}

impl std::error::Error for ErrorStore {}

impl From<rusqlite::Error> for ErrorStore {
    fn from(e: rusqlite::Error) -> Self {
        match e {
            rusqlite::Error::SqliteFailure(ref inner, _) => match inner.code {
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked => {
                    ErrorStore::Sqlite(format!("la base está ocupada: {}", e))
                }
                rusqlite::ErrorCode::DiskFull => {
                    ErrorStore::Sqlite(format!("no queda espacio en disco: {}", e))
                }
                rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase => {
                    ErrorStore::EsquemaIncompatible(format!("la base no es usable: {}", e))
                }
                rusqlite::ErrorCode::ConstraintViolation => {
                    ErrorStore::Sqlite(format!("violación de restricción: {}", e))
                }
                _ => ErrorStore::Sqlite(e.to_string()),
            },
            other => ErrorStore::Sqlite(other.to_string()),
        }
    }
}

// =============================================================================
// MODEL
// =============================================================================

// /The state of an ACP session.
///
/// MEASURED (`protocol_acp/sesion.rs`): los nombres son los mismos que allí
/// (`activa` / `cancelada` / `terminada`) ⇒ el root puede mapear sin
/// diccionarios.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstadoSesion {
    /// Activa: admite `session/prompt`.
    Activa,
    /// Cancelada: se puede `session/resume`.
    Cancelada,
    /// Terminada: el turno ended con un `stopReason`.
    Terminada,
}

impl EstadoSesion {
    // / The stable name (the one that goes to the disk and the JSON).
    pub fn nombre(self) -> &'static str {
        match self {
            EstadoSesion::Activa => "activa",
            EstadoSesion::Cancelada => "cancelada",
            EstadoSesion::Terminada => "terminada",
        }
    }

    /// Tolerant parsing: an unknown state is [`EstadoSesion::Activa`]
    /// (same as `board.rs` with the board states).
    pub fn desde_nombre(s: &str) -> EstadoSesion {
        match s.trim().to_ascii_lowercase().as_str() {
            "cancelada" | "canceled" | "canceled" => EstadoSesion::Cancelada,
            "terminada" | "terminated" | "ended" => EstadoSesion::Terminada,
            _ => EstadoSesion::Activa,
        }
    }

    /// Does it accept a `session/prompt`?
    pub fn admite_prompt(self) -> bool {
        matches!(self, EstadoSesion::Activa)
    }
}

// / A message of the history, as it is stored on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct MensajeAcp {
    /// Row id (`0` = it is not in the database yet).
    pub id: i64,
    // / The session it belongs to.
    pub session_id: String,
    // / The epoch it belongs to (pattern 4).
    pub compaction_epoch: u32,
    /// The **global** `seq` of the session (it always grows; it does not restart).
    pub sequence_number: u64,
    /// The role (`user`, `assistant`, `thought`, `resumen`, `update`...).
    pub rol: String,
    // / The text of the message (what the context budget measures).
    pub contenido: String,
    // / Is this message the **summary** that opened its epoch?
    pub es_resumen: bool,
    /// The **exact** ACP `Value` (without it the round-trip loses the
    /// `session/update` and the `ContentBlock`s).
    pub acp_json: Value,
    /// Creation instant (Unix seconds).
    pub created_at: i64,
}

impl MensajeAcp {
    // / A new message (without a row id yet).
    pub fn nuevo(
        session_id: &str,
        rol: &str,
        contenido: &str,
        acp_json: Value,
        epoch: u32,
        seq: u64,
    ) -> Self {
        MensajeAcp {
            id: 0,
            session_id: session_id.to_string(),
            compaction_epoch: epoch,
            sequence_number: seq,
            rol: rol.to_string(),
            contenido: contenido.to_string(),
            es_resumen: false,
            acp_json,
            created_at: ahora(),
        }
    }

    // / Characters of the content (what the context budget measures).
    pub fn chars(&self) -> usize {
        self.contenido.chars().count()
    }
}

/// A persisted ACP session.
///
/// It reflects the model of `protocol_acp/sesion.rs` (`Sesion`) plus the current
// / epoch, which does not exist yet in the in-memory model.
#[derive(Clone, Debug, PartialEq)]
pub struct SesionAcp {
    // /Identifier (opaque for the client).
    pub id: String,
    // / Working directory of the session.
    pub cwd: String,
    // / Current mode (ACP v1 has modes).
    pub modo: Option<String>,
    // / The session it forked from (the FOREST).
    pub padre: Option<String>,
    // /State.
    pub estado: EstadoSesion,
    // / The epoch that is being worked on right now.
    pub current_epoch: u32,
    // / Completed shifts.
    pub turnos: u32,
    /// The **complete** history in ACP format (what `session/load`
    /// returns): messages and `session/update`, from all the epochs.
    pub mensajes: Vec<Value>,
    /// Creation instant (Unix seconds).
    pub created_at: i64,
    // / Instant of the last write (Unix seconds).
    pub updated_at: i64,
}

impl SesionAcp {
    // / A new session (epoch 0, active, without history).
    pub fn nueva(id: &str, cwd: &str) -> Self {
        SesionAcp {
            id: id.to_string(),
            cwd: cwd.to_string(),
            modo: None,
            padre: None,
            estado: EstadoSesion::Activa,
            current_epoch: 0,
            turnos: 0,
            mensajes: Vec::new(),
            created_at: ahora(),
            updated_at: ahora(),
        }
    }

    // / The number of messages of the history (all the epochs).
    pub fn num_mensajes(&self) -> usize {
        self.mensajes.len()
    }
}

/// A session with its detailed history (the messages with their `seq` and their
/// epoch, not only the ACP `Value`).
#[derive(Clone, Debug, PartialEq)]
pub struct HistorialSesion {
    // /The session (metadata).
    pub sesion: SesionAcp,
    /// All the messages, in `seq` order (epochs included).
    pub mensajes: Vec<MensajeAcp>,
}

/// The summary of a session (what the client sees in `session/list`).
#[derive(Clone, Debug, PartialEq)]
pub struct ResumenSesion {
    pub id: String,
    pub cwd: String,
    pub modo: Option<String>,
    pub padre: Option<String>,
    pub estado: EstadoSesion,
    pub current_epoch: u32,
    pub turnos: u32,
    // / Number of messages of the complete history.
    pub mensajes: usize,
    pub created_at: i64,
    pub updated_at: i64,
}

impl ResumenSesion {
    /// The summary in JSON (compatible with `sesion::Sesion::resumen()`: the
    /// same fields, plus `current_epoch` and the timestamps).
    pub fn a_json(&self) -> Value {
        json!({
            "sessionId": self.id,
            "cwd": self.cwd,
            "estado": self.estado.nombre(),
            "modo": self.modo,
            "padre": self.padre,
            "turnos": self.turnos,
            "mensajes": self.mensajes,
            "current_epoch": self.current_epoch,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        })
    }
}

// / What a compaction returned (same fields as
/// `compaction_epoch::Compactacion`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compactacion {
    // / The new epoch (the previous one stays sealed).
    pub epoch_nueva: u32,
    // / The epoch that has been sealed.
    pub epoch_sellada: u32,
    // / How many messages were moved to the previous epoch (**they are NOT deleted**).
    pub mensajes_sellados: usize,
    // / Characters that the summary saves in the prompt.
    pub chars_ahorrados: usize,
    // / The COMPLETE history is still the same number of messages.
    pub mensajes_totales: usize,
}

/// What an explicit `borrar_sesion` deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Borrado {
    // /The deleted session.
    pub session_id: String,
    // / Deleted messages.
    pub mensajes: usize,
    /// **Forest** nodes that were removed (measured table `message_nodes`).
    pub nodos: usize,
    // / Extensions removed.
    pub extensiones: usize,
}

// =============================================================================
// PURE DECISIONS (testable without a database)
// =============================================================================

/// The next global `seq` of a session.
///
/// MEASURED (pattern 4): the `seq` is global and **does not restart**; the next one
// / is always the highest + 1. With an empty list, the first one is 1.
pub fn siguiente_seq(seqs: &[u64]) -> u64 {
    seqs.iter().copied().max().unwrap_or(0).saturating_add(1)
}

// / Does this message go into the **live view**?
///
// / The live view is what the agent sees now: **only** the current epoch
/// (pattern 4, criterion 2).
pub fn es_mensaje_vivo(m: &MensajeAcp, current_epoch: u32) -> bool {
    m.compaction_epoch == current_epoch
}

// / Is this message from that specific epoch?
pub fn es_mensaje_en_epoch(m: &MensajeAcp, epoch: u32) -> bool {
    m.compaction_epoch == epoch
}

// / Validates a session before saving it.
///
// / MEASURED: what is validated is the **structural** part (the id has to exist and be
/// usable as a key); the `cwd` is **not** checked against the disk
// / (a session can point to a directory that does not exist yet) and the
// /optional fields accept anything.
pub fn validar_sesion(s: &SesionAcp) -> Result<(), ErrorStore> {
    if s.id.trim().is_empty() {
        return Err(ErrorStore::DatosInvalidos(
            "el id de sesión está vacío".into(),
        ));
    }
    if s.id.contains('\0') {
        return Err(ErrorStore::DatosInvalidos(
            "el id de sesión contiene un NUL".into(),
        ));
    }
    if s.id.len() > 256 {
        return Err(ErrorStore::DatosInvalidos(
            "el id de sesión es más largo de 256 bytes".into(),
        ));
    }
    Ok(())
}

// / Validates a message before saving it.
pub fn validar_mensaje(m: &MensajeAcp) -> Result<(), ErrorStore> {
    if m.session_id.trim().is_empty() {
        return Err(ErrorStore::DatosInvalidos(
            "el mensaje no tiene sesión".into(),
        ));
    }
    if m.sequence_number == 0 {
        return Err(ErrorStore::DatosInvalidos(
            "el seq del mensaje tiene que ser >= 1".into(),
        ));
    }
    Ok(())
}

/// The role of an ACP `Value` (pure).
///
// / The ACP history messages are heterogeneous: a prompt
/// (`{"role":"user","content":[…]}`), a response
/// (`{"role":"assistant","stopReason":…}`) or a `session/update`
/// (`{"sessionUpdate":"agent_message_chunk",…}`).  Here the
/// discriminant is normalized into a flat role (what goes into the `rol` column).
pub fn rol_de_json(v: &Value) -> String {
    if let Some(r) = v.get("role").and_then(|x| x.as_str()) {
        return r.to_string();
    }
    match v
        .get("sessionUpdate")
        .and_then(|x| x.as_str())
        .unwrap_or("")
    {
        "user_message_chunk" => "user".to_string(),
        "agent_message_chunk" => "assistant".to_string(),
        "agent_thought_chunk" => "thought".to_string(),
        "tool_call" => "tool_call".to_string(),
        "tool_call_update" => "tool_call_update".to_string(),
        _ => "update".to_string(),
    }
}

/// The text of an ACP `Value` (pure).
///
/// The text is what the context budget measures; if the `Value` has no
// / readable text it falls back to the serialized JSON (the content is never lost).
// / content).
pub fn contenido_de_json(v: &Value) -> String {
    // 1. `{"role":…,"content":[…]}` (the `ContentBlock`s of the prompt).
    if let Some(c) = v.get("content") {
        let t = texto_de_bloque(c);
        if !t.is_empty() {
            return t;
        }
    }
    // 2. `{"sessionUpdate":"agent_message_chunk","content":{"type":"text",…}}`.
    if let Some(u) = v.get("update") {
        let t = texto_de_bloque(u.get("content").unwrap_or(&Value::Null));
        if !t.is_empty() {
            return t;
        }
    }
    // 3. `{"role":"assistant","stopReason":…}` ⇒ the reason is what there is.
    if let Some(r) = v.get("stopReason").and_then(|x| x.as_str()) {
        return format!("stopReason: {}", r);
    }
    // 4. Without readable text: the whole JSON (nothing is lost).
    if v.is_null() {
        String::new()
    } else {
        serializar(v)
    }
}

/// Text of a block or a list of blocks (`ContentBlock`).
fn texto_de_bloque(c: &Value) -> String {
    match c {
        Value::Array(items) => {
            let partes: Vec<String> = items.iter().map(texto_de_bloque).collect();
            partes
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        }
        Value::Object(_) => {
            if let Some(t) = c.get("text").and_then(|x| x.as_str()) {
                t.to_string()
            } else {
                String::new()
            }
        }
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

// / Which messages have to be **appended** when saving a session.
///
// / Pure: the already saved messages and the new ones are compared by their exact
// / JSON and **only the suffix** that was not there is appended (the common prefix is
// /considered already saved).  That is what makes saving the same session twice
/// **idempotent**.
pub fn nuevos_para_anexar(existentes: &[String], nuevos: &[String]) -> Vec<String> {
    let mut i = 0usize;
    while i < existentes.len() && i < nuevos.len() && existentes[i] == nuevos[i] {
        i += 1;
    }
    let corte = i.min(nuevos.len());
    nuevos[corte..].to_vec()
}

// / You decide whether to compact (pattern 4) and how much is saved.
///
/// MEASURED (`compaction_epoch.rs`): under budget it does **not** compact
// / (creating an epoch would cost more than it saves) and the saving is **0** if
// / the summary is worse than the history (no number is invented).
///
/// `None` = it does not compact.  `Some(saved)` = it compacts and saves
// / that many characters.
pub fn plan_compactacion(
    chars_vivos: usize,
    presupuesto: usize,
    chars_sellados: usize,
    chars_resumen: usize,
) -> Option<usize> {
    if chars_vivos <= presupuesto {
        return None;
    }
    Some(chars_sellados.saturating_sub(chars_resumen))
}

// / Two message rows are **the same** (for the idempotence).
pub fn fila_mensaje_igual(a: &MensajeAcp, b: &MensajeAcp) -> bool {
    a.rol == b.rol
        && a.contenido == b.contenido
        && a.es_resumen == b.es_resumen
        && serializar(&a.acp_json) == serializar(&b.acp_json)
}

/// Serializes a `Value` to text (it never fails: a `Value` is serializable).
pub fn serializar(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".to_string())
}

// / Now, in Unix seconds.
pub fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// =============================================================================
// SCHEME
// =============================================================================

// / The **own extensions** of this store (applied in an idempotent way).
/// idempotente).
///
// / MEASURED (2026-11-28, pattern 10): the **measured** schema
/// (`docs/RE_DEVIN_CLI_RUST.md` §4.1, transcribed in `board_schema.rs`) is
/// the one of the **sessions**: `sessions`, `messages`, `message_nodes`,
/// `subagent_heads`, `tool_call_state`, `prompt_history`,
/// `rendered_commits`, `live_row_times`, `session_window_tools` and
/// `app_state`.  This store **uses** those tables (not its own): the
// /measured ones are the source of truth of the schema.
///
// / What is left here are the **two own extensions**, because the
// / measured schema does not have them:
/// * `acp_sessions_borradas`: the **tombstone** (it tells «it never existed» from
// / «it existed and it was deleted»).
/// * `acp_session_extensions`: the key/value extensions of a session.
pub const ESQUEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS acp_session_extensions (
    session_id TEXT NOT NULL,
    key        TEXT NOT NULL,
    value      TEXT NOT NULL DEFAULT 'null',
    updated_at INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (session_id, key)
);
CREATE TABLE IF NOT EXISTS acp_sessions_borradas (
    session_id TEXT PRIMARY KEY,
    borrada_at INTEGER NOT NULL DEFAULT 0
);
"#;

// / The tables that this store expects to find, with their columns.
///
// / It is used to detect an **incompatible schema** (a database with another shape)
// / and to avoid SQLite failing later with a generic error.
pub const TABLAS_ESPERADAS: &[(&str, &[&str])] = &[
    // The MEASURED ones (`board_schema.rs`).
    (
        "sessions",
        &[
            "id",
            "working_directory",
            "backend_type",
            "model",
            "permission_mode",
            "created_at",
            "last_activity_at",
            "total_tokens",
            "current_epoch",
        ],
    ),
    (
        "messages",
        &[
            "id",
            "session_id",
            "sequence_number",
            "role",
            "content",
            "tool_call_id",
            "tool_calls_json",
            "timestamp",
            "compaction_epoch",
        ],
    ),
    ("app_state", &["key", "value"]),
    // The own EXTENSIONS.
    (
        "acp_session_extensions",
        &["session_id", "key", "value", "updated_at"],
    ),
    ("acp_sessions_borradas", &["session_id", "borrada_at"]),
];

// ============================================================================
// THE EXTRAS: WHAT THE MEASURED SCHEMA DOES NOT HAVE
// ============================================================================

// / The ACP session fields that the **measured schema** does not have a column for.
///
/// MEASURED (2026-11-28, pattern 10): the measured `sessions` table has
/// `working_directory`, `backend_type`, `model`, `permission_mode`,
/// `created_at`, `last_activity_at`, `total_tokens` and `current_epoch`, but
// / it **does not** have the state of the session, its parent (the *fork*) nor the number of
/// turns.  Those three fields are stored in `app_state` (the **measured**
/// key/value table), with the key `acp:sesion:<id>`: that way the measured schema
// / stays **intact** (no columns are invented for it) and the data is not
// /lost.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExtrasAcp {
    /// The state (`activa`, `cancelada`, `terminada`).
    #[serde(default)]
    pub estado: String,
    // / The session it forked from (the FOREST).
    #[serde(default)]
    pub padre: Option<String>,
    // / The completed turns.
    #[serde(default)]
    pub turnos: u32,
}

impl ExtrasAcp {
    // / The default extras: a session **active**, without parent and without turns.
    fn por_defecto() -> ExtrasAcp {
        ExtrasAcp {
            estado: "activa".to_string(),
            padre: None,
            turnos: 0,
        }
    }
}

/// The `app_state` key with the extras of a session.
fn clave_extras(id: &str) -> String {
    format!("acp:sesion:{}", id)
}

// / Reads the extras of a session (if there are none, the default ones).
fn leer_extras(conn: &Connection, id: &str) -> ExtrasAcp {
    let txt: Option<String> = conn
        .query_row(
            "SELECT value FROM app_state WHERE key=?1",
            params![clave_extras(id)],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    match txt {
        Some(t) => {
            serde_json::from_str::<ExtrasAcp>(&t).unwrap_or_else(|_| ExtrasAcp::por_defecto())
        }
        None => ExtrasAcp::por_defecto(),
    }
}

// / Writes the extras of a session.
fn escribir_extras(conn: &Connection, id: &str, e: &ExtrasAcp) -> Result<(), ErrorStore> {
    let txt = serde_json::to_string(e).unwrap_or_else(|_| "{}".to_string());
    conn.execute(
        "INSERT INTO app_state(key,value) VALUES(?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![clave_extras(id), txt],
    )?;
    Ok(())
}

// / Reads the extras of **all** the sessions (a single query).
fn leer_todas_extras(conn: &Connection) -> HashMap<String, ExtrasAcp> {
    let mut out: HashMap<String, ExtrasAcp> = HashMap::new();
    let Ok(mut stmt) =
        conn.prepare("SELECT key,value FROM app_state WHERE key LIKE 'acp:sesion:%'")
    else {
        return out;
    };
    let Ok(filas) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    else {
        return out;
    };
    for f in filas.flatten() {
        let (clave, valor) = f;
        if let Some(id) = clave.strip_prefix("acp:sesion:") {
            if let Ok(e) = serde_json::from_str::<ExtrasAcp>(&valor) {
                out.insert(id.to_string(), e);
            }
        }
    }
    out
}

// ============================================================================
// DATABASE OPERATIONS (free functions: `&Connection`)
// ============================================================================

// / Creates the schema (idempotent: it can be applied a thousand times).
///
/// MEASURED: `CREATE TABLE IF NOT EXISTS` + `CREATE INDEX IF NOT EXISTS` ⇒
// / applying the schema twice does not fail and does not duplicate anything.
pub fn aplicar_esquema(conn: &Connection) -> Result<(), ErrorStore> {
    // 1) The MEASURED schema (`board_schema`): the 10 tables, their indexes and
    //    the `sessions.hidden` extension.  It is idempotent.
    crate::board_schema::aplicar(conn).map_err(ErrorStore::from)?;
    // 2) The own extensions of this store.
    conn.execute_batch(ESQUEMA_V1).map_err(map_error_esquema)?;
    // 3) The version of this store (in `app_state`, the measured key/value
    // table; the one of the measured schema uses another key).
    conn.execute(
        "INSERT INTO app_state(key,value) VALUES('schema_version',?1)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![SCHEMA_VERSION.to_string()],
    )?;
    Ok(())
}

// / A SQLite error when applying the schema: if the database has **another
// / shape** (a column that does not exist), it is an incompatible schema and not a
// / generic error.
fn map_error_esquema(e: rusqlite::Error) -> ErrorStore {
    match &e {
        rusqlite::Error::SqliteFailure(_, Some(msg)) if msg.contains("no such column") => {
            ErrorStore::EsquemaIncompatible(format!("la base tiene otra forma: {}", msg))
        }
        _ => ErrorStore::from(e),
    }
}

// / Checks that the database has the schema this code expects.
///
/// Errors: [`ErrorStore::EsquemaIncompatible`] if a table or a
// / column is missing, or if the database is of a **newer** version than the code.
pub fn verificar_esquema(conn: &Connection) -> Result<(), ErrorStore> {
    // 1. The version (if the meta table exists; in a new database it does not, and
    // then there is nothing to check).
    if tabla_existe(conn, "app_state")? {
        let version: Option<String> = conn
            .query_row(
                "SELECT value FROM app_state WHERE key='schema_version'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(v) = version {
            if let Ok(n) = v.parse::<i64>() {
                if n > SCHEMA_VERSION {
                    return Err(ErrorStore::EsquemaIncompatible(format!(
                        "la base es de la versión {} y este código sólo entiende la {}",
                        n, SCHEMA_VERSION
                    )));
                }
            }
        }
    }
    // 2. The tables and their columns.
    for (tabla, columnas) in TABLAS_ESPERADAS {
        if !tabla_existe(conn, tabla)? {
            // A table that is not there yet is not a conflict: `aplicar_esquema`
            // create it.  Only the ones that EXIST are audited.
            continue;
        }
        let presentes = columnas_de(conn, tabla)?;
        for c in *columnas {
            if !presentes.iter().any(|p| p == c) {
                return Err(ErrorStore::EsquemaIncompatible(format!(
                    "la tabla {} no tiene la columna {}",
                    tabla, c
                )));
            }
        }
    }
    Ok(())
}

// / Does that table exist in the database?
fn tabla_existe(conn: &Connection, tabla: &str) -> Result<bool, ErrorStore> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
        params![tabla],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

// / The columns of a table (the table names come from a fixed list:
// / there is no injection possible).
fn columnas_de(conn: &Connection, tabla: &str) -> Result<Vec<String>, ErrorStore> {
    let sql = format!("PRAGMA table_info({})", tabla);
    let mut stmt = conn.prepare(&sql)?;
    let filas = stmt.query_map([], |r| r.get::<_, String>(1))?;
    let mut out = Vec::new();
    for f in filas {
        out.push(f?);
    }
    Ok(out)
}

// / Saves (upsert) a session and **appends** the missing history.
///
// /* The session row is **updated** (cwd, mode, state, turns…), but
///   `created_at` is **not** touched and `current_epoch` only **goes up** (to go
///   down there is [`revertir_a_epoch`], which is explicit).
// /* The history is appended *only** with what was not there (common prefix):
// / saving the same session twice **does not** duplicate messages.
// /* **It does not delete anything** (pattern 4).
pub fn guardar_sesion(conn: &Connection, s: &SesionAcp) -> Result<(), ErrorStore> {
    validar_sesion(s)?;
    if esta_borrada(conn, &s.id)? {
        return Err(ErrorStore::SesionYaBorrada(s.id.clone()));
    }
    conn.execute(
        "INSERT INTO sessions
            (id, working_directory, backend_type, model, permission_mode,
             created_at, last_activity_at, total_tokens, current_epoch)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
         ON CONFLICT(id) DO UPDATE SET
            working_directory = excluded.working_directory,
            backend_type      = excluded.backend_type,
            current_epoch     = MAX(sessions.current_epoch, excluded.current_epoch),
            last_activity_at  = excluded.last_activity_at",
        params![
            &s.id,
            &s.cwd,
            s.modo.as_deref().unwrap_or(""),
            "",
            "",
            s.created_at,
            s.updated_at,
            0i64,
            s.current_epoch as i64,
        ],
    )?;
    // The fields that the MEASURED schema does not have in `sessions` (the state,
    // the fork parent and the turns) go into `app_state`.
    escribir_extras(
        conn,
        &s.id,
        &ExtrasAcp {
            estado: s.estado.nombre().to_string(),
            padre: s.padre.clone(),
            turnos: s.turnos,
        },
    )?;

    // The history: append only the suffix that was not there.
    let existentes: Vec<String> = cargar_mensajes(conn, &s.id)?
        .iter()
        .map(|m| serializar(&m.acp_json))
        .collect();
    let nuevos: Vec<String> = s.mensajes.iter().map(serializar).collect();
    let anexar = nuevos_para_anexar(&existentes, &nuevos);
    if anexar.is_empty() {
        return Ok(());
    }
    let mut seq = siguiente_seq_de_sesion(conn, &s.id)?;
    for texto in anexar {
        let v: Value = serde_json::from_str(&texto).unwrap_or(Value::Null);
        let m = MensajeAcp::nuevo(
            &s.id,
            &rol_de_json(&v),
            &contenido_de_json(&v),
            v,
            s.current_epoch,
            seq,
        );
        insertar_mensaje(conn, &m)?;
        seq += 1;
    }
    Ok(())
}

// / Loads a session with its **complete** history (all the epochs).
///
/// Errors: [`ErrorStore::SesionNoExiste`] or [`ErrorStore::SesionYaBorrada`].
pub fn cargar_sesion(conn: &Connection, id: &str) -> Result<SesionAcp, ErrorStore> {
    let fila = conn
        .query_row(
            "SELECT id, working_directory, backend_type, created_at, last_activity_at, current_epoch
             FROM sessions WHERE id=?1",
            params![id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            },
        )
        .optional()?;
    let (id, cwd, backend_type, created_at, updated_at, epoch) = match fila {
        Some(f) => f,
        None => return Err(error_sesion_inexistente(conn, id)),
    };
    let extras = leer_extras(conn, &id);
    let mensajes: Vec<Value> = cargar_mensajes(conn, &id)?
        .iter()
        .map(|m| m.acp_json.clone())
        .collect();
    Ok(SesionAcp {
        id,
        cwd,
        modo: if backend_type.is_empty() {
            None
        } else {
            Some(backend_type)
        },
        padre: extras.padre,
        estado: EstadoSesion::desde_nombre(&extras.estado),
        current_epoch: epoch.max(0) as u32,
        turnos: extras.turnos,
        mensajes,
        created_at,
        updated_at,
    })
}

/// Loads a session with its **detailed** messages (with `seq` and epoch).
pub fn cargar_historial(conn: &Connection, id: &str) -> Result<HistorialSesion, ErrorStore> {
    let sesion = cargar_sesion(conn, id)?;
    let mensajes = cargar_mensajes(conn, id)?;
    Ok(HistorialSesion { sesion, mensajes })
}

/// All the messages of a session, in `seq` order (epochs included).
pub fn cargar_mensajes(conn: &Connection, id: &str) -> Result<Vec<MensajeAcp>, ErrorStore> {
    let mut stmt = conn.prepare(
        "SELECT id, session_id, compaction_epoch, sequence_number, role, content,
                tool_calls_json, timestamp
         FROM messages WHERE session_id=?1
         ORDER BY sequence_number ASC, id ASC",
    )?;
    let filas = stmt.query_map(params![id], fila_a_mensaje)?;
    let mut out = Vec::new();
    for f in filas {
        out.push(f?);
    }
    Ok(out)
}

// / The **live view**: the messages of the current epoch (pattern 4).
pub fn cargar_vista_viva(conn: &Connection, id: &str) -> Result<Vec<MensajeAcp>, ErrorStore> {
    let s = cargar_sesion(conn, id)?;
    let todos = cargar_mensajes(conn, id)?;
    Ok(todos
        .into_iter()
        .filter(|m| es_mensaje_vivo(m, s.current_epoch))
        .collect())
}

// / The history of a concrete epoch (still queryable after compacting).
pub fn cargar_historial_por_epoch(
    conn: &Connection,
    id: &str,
    epoch: u32,
) -> Result<Vec<MensajeAcp>, ErrorStore> {
    let todos = cargar_mensajes(conn, id)?;
    Ok(todos
        .into_iter()
        .filter(|m| es_mensaje_en_epoch(m, epoch))
        .collect())
}

// / The epochs that exist in a session (in order).
pub fn cargar_epochs(conn: &Connection, id: &str) -> Result<Vec<u32>, ErrorStore> {
    let todos = cargar_mensajes(conn, id)?;
    let mut v: Vec<u32> = todos.iter().map(|m| m.compaction_epoch).collect();
    v.sort_unstable();
    v.dedup();
    Ok(v)
}

/// The next global `seq` of a session (it never restarts).
pub fn siguiente_seq_de_sesion(conn: &Connection, id: &str) -> Result<u64, ErrorStore> {
    let max: Option<i64> = conn
        .query_row(
            "SELECT MAX(sequence_number) FROM messages WHERE session_id=?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(siguiente_seq(&[max.unwrap_or(0).max(0) as u64]))
}

/// Saves (upsert) concrete messages, with their `seq` and their epoch.
///
/// * A message with `id = 0` is **new**: if there is already another one with the same
///   key `(session_id, compaction_epoch, sequence_number)` and **another**
///   content ⇒ [`ErrorStore::MensajeDuplicado`]; if the content is
// / **equal**, it is idempotent and does nothing.
/// * A message with `id > 0` **updates** the existing row (if it does not exist,
///   [`ErrorStore::MensajeNoExiste`]).
// /* **It does not delete anything**.
pub fn guardar_mensajes(
    conn: &Connection,
    session_id: &str,
    msgs: &[MensajeAcp],
) -> Result<(), ErrorStore> {
    exigir_sesion(conn, session_id)?;
    for m in msgs {
        validar_mensaje(m)?;
        if m.id > 0 {
            let n = conn.execute(
                "UPDATE messages
                 SET compaction_epoch=?2, sequence_number=?3, role=?4, content=?5,
                     tool_calls_json=?6, timestamp=?7
                 WHERE id=?1 AND session_id=?8",
                params![
                    m.id,
                    m.compaction_epoch as i64,
                    m.sequence_number as i64,
                    &m.rol,
                    &m.contenido,
                    serializar(&m.acp_json),
                    m.created_at,
                    session_id,
                ],
            )?;
            if n == 0 {
                return Err(ErrorStore::MensajeNoExiste(m.id.to_string()));
            }
            continue;
        }
        let existente = buscar_por_clave(conn, session_id, m.compaction_epoch, m.sequence_number)?;
        match existente {
            Some(e) => {
                if fila_mensaje_igual(&e, m) {
                    // Idempotent: the same row, the same content.
                    continue;
                }
                return Err(ErrorStore::MensajeDuplicado {
                    session_id: session_id.to_string(),
                    compaction_epoch: m.compaction_epoch,
                    sequence_number: m.sequence_number,
                });
            }
            None => {
                insertar_mensaje(conn, m)?;
            }
        }
    }
    Ok(())
}

// / Appends a message to a session: it assigns the current epoch and the next
/// **global** `seq` (which does not restart).
pub fn añadir_mensaje(
    conn: &Connection,
    session_id: &str,
    rol: &str,
    contenido: &str,
    acp_json: &Value,
) -> Result<MensajeAcp, ErrorStore> {
    let s = cargar_sesion(conn, session_id)?;
    let seq = siguiente_seq_de_sesion(conn, session_id)?;
    let m = MensajeAcp::nuevo(
        session_id,
        rol,
        contenido,
        acp_json.clone(),
        s.current_epoch,
        seq,
    );
    let id = insertar_mensaje(conn, &m)?;
    Ok(MensajeAcp { id, ..m })
}

/// `session/list`: the summary of all the sessions.
pub fn listar(conn: &Connection) -> Result<Vec<ResumenSesion>, ErrorStore> {
    let mut stmt = conn.prepare(
        "SELECT s.id, s.working_directory, s.backend_type, s.current_epoch,
                s.created_at, s.last_activity_at,
                (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id) AS n_mensajes
         FROM sessions s
         ORDER BY s.created_at ASC, s.id ASC",
    )?;
    let extras = leer_todas_extras(conn);
    let filas = stmt.query_map([], |r| {
        let id: String = r.get(0)?;
        let backend_type: String = r.get(2)?;
        let extra = extras.get(&id).cloned().unwrap_or_default();
        Ok(ResumenSesion {
            id,
            cwd: r.get(1)?,
            modo: if backend_type.is_empty() {
                None
            } else {
                Some(backend_type)
            },
            padre: extra.padre,
            estado: EstadoSesion::desde_nombre(&extra.estado),
            current_epoch: r.get::<_, i64>(3)?.max(0) as u32,
            turnos: extra.turnos,
            mensajes: r.get::<_, i64>(6)?.max(0) as usize,
            created_at: r.get(4)?,
            updated_at: r.get(5)?,
        })
    })?;
    let mut out = Vec::new();
    for f in filas {
        out.push(f?);
    }
    Ok(out)
}

// / **Deletes** a session and its history.
///
// / It is the **only** operation that removes rows (explicit decision):
// / compacting, saving, reverting and loading **do not** delete anything.
///
/// Errors: [`ErrorStore::SesionNoExiste`] (it never existed) or
/// [`ErrorStore::SesionYaBorrada`] (it was already deleted).  The deletion leaves
/// a **tombstone** in `acp_sessions_borradas` so that the two cases can be told apart.
pub fn borrar_sesion(conn: &Connection, id: &str) -> Result<Borrado, ErrorStore> {
    if !existe_sesion(conn, id)? {
        return Err(error_sesion_inexistente(conn, id));
    }
    let tx = conn.unchecked_transaction()?;
    let mensajes = tx.execute("DELETE FROM messages WHERE session_id=?1", params![id])?;
    // The FOREST of the session (measured table `message_nodes`) and its live head
    // (`app_state`): the deletion is EXPLICIT ⇒ it goes with the session.
    let nodos = tx.execute("DELETE FROM message_nodes WHERE session_id=?1", params![id])?;
    tx.execute(
        "DELETE FROM app_state WHERE key=?1",
        params![format!("{}{}", crate::message_tree::PREFIJO_CABEZA, id)],
    )?;
    let extensiones = tx.execute(
        "DELETE FROM acp_session_extensions WHERE session_id=?1",
        params![id],
    )?;
    tx.execute("DELETE FROM sessions WHERE id=?1", params![id])?;
    tx.execute(
        "DELETE FROM app_state WHERE key=?1",
        params![clave_extras(id)],
    )?;
    tx.execute(
        "INSERT INTO acp_sessions_borradas(session_id, borrada_at) VALUES(?1,?2)
         ON CONFLICT(session_id) DO UPDATE SET borrada_at=excluded.borrada_at",
        params![id, ahora()],
    )?;
    tx.commit()?;
    Ok(Borrado {
        session_id: id.to_string(),
        mensajes,
        nodos,
        extensiones,
    })
}

// / **Compacts WITHOUT DELETING**: it seals the current epoch and opens a new one with a
/// summary (pattern 4).
///
// /* The previous messages **are not deleted**: they keep their epoch.
// /* The new epoch starts with the summary.
/// * The `seq` is global and **does not restart**.
// /* Under budget it does **not** compact (it would cost more than it saves).
pub fn compactar(
    conn: &Connection,
    id: &str,
    resumen: &str,
    presupuesto_chars: usize,
) -> Result<Compactacion, ErrorStore> {
    let s = cargar_sesion(conn, id)?;
    let todos = cargar_mensajes(conn, id)?;
    let vista: Vec<&MensajeAcp> = todos
        .iter()
        .filter(|m| es_mensaje_vivo(m, s.current_epoch))
        .collect();
    let chars_vivos: usize = vista.iter().map(|m| m.chars()).sum();
    let sellados: Vec<&&MensajeAcp> = vista.iter().filter(|m| !m.es_resumen).collect();
    let chars_sellados: usize = sellados.iter().map(|m| m.chars()).sum();
    let chars_resumen = resumen.chars().count();

    let plan = plan_compactacion(
        chars_vivos,
        presupuesto_chars,
        chars_sellados,
        chars_resumen,
    );
    let ahorro = match plan {
        None => {
            return Ok(Compactacion {
                epoch_nueva: s.current_epoch,
                epoch_sellada: s.current_epoch,
                mensajes_sellados: 0,
                chars_ahorrados: 0,
                mensajes_totales: todos.len(),
            })
        }
        Some(a) => a,
    };

    let nueva = s.current_epoch + 1;
    let seq = siguiente_seq_de_sesion(conn, id)?;
    let m = MensajeAcp::nuevo(
        id,
        "resumen",
        resumen,
        json!({"role": "resumen", "content": resumen}),
        nueva,
        seq,
    );
    let mut m = m;
    m.es_resumen = true;
    let tx = conn.unchecked_transaction()?;
    insertar_mensaje(&tx, &m)?;
    tx.execute(
        "UPDATE sessions SET current_epoch=?2, last_activity_at=?3 WHERE id=?1",
        params![id, nueva as i64, ahora()],
    )?;
    tx.commit()?;
    Ok(Compactacion {
        epoch_nueva: nueva,
        epoch_sellada: s.current_epoch,
        mensajes_sellados: sellados.len(),
        chars_ahorrados: ahorro,
        mensajes_totales: todos.len() + 1,
    })
}

// / **Reverts** to a previous epoch: the history remains intact, only
// / the epoch being worked on changes (pattern 4).
pub fn revertir_a_epoch(conn: &Connection, id: &str, epoch: u32) -> Result<(), ErrorStore> {
    let s = cargar_sesion(conn, id)?;
    let epochs = cargar_epochs(conn, id)?;
    if !epochs.contains(&epoch) {
        return Err(ErrorStore::DatosInvalidos(format!(
            "la sesión {} no tiene la época {}",
            id, epoch
        )));
    }
    conn.execute(
        "UPDATE sessions SET current_epoch=?2, last_activity_at=?3 WHERE id=?1",
        params![id, epoch as i64, ahora()],
    )?;
    let _ = s; // the load validates that the session exists
    Ok(())
}

// / Saves a session **extension** (key → JSON value).
pub fn guardar_extension(
    conn: &Connection,
    session_id: &str,
    key: &str,
    value: &Value,
) -> Result<(), ErrorStore> {
    exigir_sesion(conn, session_id)?;
    conn.execute(
        "INSERT INTO acp_session_extensions(session_id, key, value, updated_at)
         VALUES(?1,?2,?3,?4)
         ON CONFLICT(session_id, key) DO UPDATE SET
            value=excluded.value, updated_at=excluded.updated_at",
        params![session_id, key, serializar(value), ahora()],
    )?;
    Ok(())
}

/// Reads a session extension (`None` if it is not there).
pub fn cargar_extension(
    conn: &Connection,
    session_id: &str,
    key: &str,
) -> Result<Option<Value>, ErrorStore> {
    let txt: Option<String> = conn
        .query_row(
            "SELECT value FROM acp_session_extensions WHERE session_id=?1 AND key=?2",
            params![session_id, key],
            |r| r.get(0),
        )
        .optional()?;
    Ok(txt.map(|t| serde_json::from_str::<Value>(&t).unwrap_or(Value::Null)))
}

// ============================================================================
// THE FOREST (pattern 3): the measured table `message_nodes`
// ============================================================================
//
// MEASURED (pattern 3 + 10): the conversation is a **forest** of message nodes;
// the measured table is `message_nodes(session_id, node_id,
// parent_node_id, chat_message, created_at)` with `UNIQUE(session_id, node_id)`
// and a null `parent_node_id` at the root.  The live head (that the measured DDL does
// not have a place for) goes to `app_state`, which **is** a measured table.
//
// The forest is built and used by `crate::message_tree`; here it is only
// **saved** and **loaded** (the store is the warehouse, it does not decide the topology).

/// Saves the **forest** of a session in the **measured** table `message_nodes`.
///
/// MEASURED: one `upsert` per node ⇒ the save is **idempotent**: saving the
// / same forest twice does not duplicate nor corrupt anything.
///
/// It does not touch `sessions` nor `messages`: those rows belong to this store (which is their
/// owner) and overwriting them would lose data (`total_tokens`,
/// `last_activity_at` and the exact ACP `Value`).  The topology of the forest and
/// the live head (in `app_state`) are its own.
pub fn guardar_bosque(
    conn: &Connection,
    estado: &crate::message_tree::Estado,
) -> Result<(), ErrorStore> {
    crate::message_tree::guardar_bosque(conn, estado).map_err(ErrorStore::from)
}

/// Loads the **forest** of a session from `message_nodes`.
///
/// `None` if that session **does not have** a saved forest (it was not
// / persisted yet): that way the caller tells "there is no forest" from "there is an
// / empty one" and can rebuild it from the history without losing anything.
pub fn cargar_bosque(
    conn: &Connection,
    id: &str,
) -> Result<Option<crate::message_tree::Estado>, ErrorStore> {
    let hay: i64 = conn.query_row(
        "SELECT COUNT(*) FROM message_nodes WHERE session_id=?1",
        params![id],
        |r| r.get(0),
    )?;
    if hay == 0 {
        return Ok(None);
    }
    crate::message_tree::cargar(conn, id)
        .map(Some)
        .map_err(ErrorStore::from)
}

// / The ids of the sessions that **have** a saved forest.
pub fn listar_bosques(conn: &Connection) -> Result<Vec<String>, ErrorStore> {
    let mut stmt =
        conn.prepare("SELECT DISTINCT session_id FROM message_nodes ORDER BY session_id")?;
    let filas = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for f in filas {
        out.push(f?);
    }
    Ok(out)
}

// / Removes the **tombstone** of a deleted session (resurrecting is explicit).
pub fn limpiar_tumba(conn: &Connection, id: &str) -> Result<(), ErrorStore> {
    conn.execute(
        "DELETE FROM acp_sessions_borradas WHERE session_id=?1",
        params![id],
    )?;
    Ok(())
}

// ── Internal assistants ───────────────────────── ─────────────────────────

/// Converts a row of `messages` (measured table) into an [`MensajeAcp`].
fn fila_a_mensaje(r: &rusqlite::Row<'_>) -> rusqlite::Result<MensajeAcp> {
    let epoch: i64 = r.get("compaction_epoch")?;
    let seq: i64 = r.get("sequence_number")?;
    let json_txt: String = r.get("tool_calls_json")?;
    let rol: String = r.get("role")?;
    Ok(MensajeAcp {
        id: r.get("id")?,
        session_id: r.get("session_id")?,
        compaction_epoch: epoch.max(0) as u32,
        sequence_number: seq.max(0) as u64,
        // MEASURED (2026-11-28): el esquema medido no tiene `es_resumen`:
        // se deduce del `role` (el resumen de una compactación es el
        // único mensaje con `role = "resumen"`).
        es_resumen: rol == "resumen",
        rol,
        contenido: r.get("content")?,
        acp_json: serde_json::from_str::<Value>(&json_txt).unwrap_or(Value::Null),
        created_at: r.get("timestamp")?,
    })
}

// / Insert a message (returns the new row id).
fn insertar_mensaje(conn: &Connection, m: &MensajeAcp) -> Result<i64, ErrorStore> {
    match conn.execute(
        "INSERT INTO messages
            (session_id, compaction_epoch, sequence_number, role, content,
             tool_call_id, tool_calls_json, timestamp)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            &m.session_id,
            m.compaction_epoch as i64,
            m.sequence_number as i64,
            &m.rol,
            &m.contenido,
            Option::<String>::None,
            serializar(&m.acp_json),
            m.created_at,
        ],
    ) {
        Ok(_) => Ok(conn.last_insert_rowid()),
        Err(e) => match e {
            rusqlite::Error::SqliteFailure(ref inner, _)
                if inner.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(ErrorStore::MensajeDuplicado {
                    session_id: m.session_id.clone(),
                    compaction_epoch: m.compaction_epoch,
                    sequence_number: m.sequence_number,
                })
            }
            other => Err(ErrorStore::from(other)),
        },
    }
}

/// Busca un mensaje por su clave `(session, epoch, seq)`.
fn buscar_por_clave(
    conn: &Connection,
    session_id: &str,
    epoch: u32,
    seq: u64,
) -> Result<Option<MensajeAcp>, ErrorStore> {
    conn.query_row(
        "SELECT id, session_id, compaction_epoch, sequence_number, role, content,
                tool_calls_json, timestamp
         FROM messages
         WHERE session_id=?1 AND compaction_epoch=?2 AND sequence_number=?3",
        params![session_id, epoch as i64, seq as i64],
        fila_a_mensaje,
    )
    .optional()
    .map_err(ErrorStore::from)
}

// / Does the session exist?
fn existe_sesion(conn: &Connection, id: &str) -> Result<bool, ErrorStore> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sessions WHERE id=?1",
        params![id],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

// / Is the session in the grave (explicitly deleted)?
fn esta_borrada(conn: &Connection, id: &str) -> Result<bool, ErrorStore> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM acp_sessions_borradas WHERE session_id=?1",
        params![id],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

// / The correct error depending on the session **does not** exist: did it never exist or was it
/// borrada?
fn error_sesion_inexistente(conn: &Connection, id: &str) -> ErrorStore {
    match esta_borrada(conn, id) {
        Ok(true) => ErrorStore::SesionYaBorrada(id.to_string()),
        _ => ErrorStore::SesionNoExiste(id.to_string()),
    }
}

// / Requires the session to exist (if not, correct type error).
fn exigir_sesion(conn: &Connection, id: &str) -> Result<(), ErrorStore> {
    if existe_sesion(conn, id)? {
        Ok(())
    } else {
        Err(error_sesion_inexistente(conn, id))
    }
}

// =============================================================================
// EL STORE (la conexión y el fichero)
// =============================================================================

// / The ACP session store on SQLite.
///
/// El **patrón de conexión** es el de `board.rs`: fichero en el `state_dir`,
/// `busy_timeout`, WAL con degradación a DELETE si el sistema de ficheros no
/// lo soporta (una `state_dir` en NFS), `synchronous=FULL` y
/// `foreign_keys=ON`.
#[derive(Debug)]
pub struct AcpSesionStore {
    conn: Connection,
    path: Option<PathBuf>,
}

impl AcpSesionStore {
    /// Abre (o crea) el almacén en `path`.
    ///
    // / Create the directory if necessary, apply the scheme (idempotent) and
    // / **verifies** that the base has the expected shape.
    pub fn open(path: &Path) -> Result<AcpSesionStore, ErrorStore> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        AcpSesionStore::configurar(&conn)?;
        let store = AcpSesionStore {
            conn,
            path: Some(path.to_path_buf()),
        };
        // First it is **verified** (a base that already exists and has another
        // form ⇒ type error, not a SQLite failure when creating an index),
        // then the scheme is applied (idempotent) and again
        // verify.
        store.verificar_esquema()?;
        store.aplicar_esquema()?;
        store.verificar_esquema()?;
        Ok(store)
    }

    /// Abre el almacén en el `state_dir` de la instancia.
    ///
    /// La ruta es `state_dir()/board.sqlite` (`state_dir::state_dir()` es la
    // / single source of truth of the state path): the plank and the
    // / sessions share the **same** base (MEASURED 2026-11-28, pattern 10).
    pub fn abrir_en_state_dir() -> Result<AcpSesionStore, ErrorStore> {
        let dir = PathBuf::from(crate::state_dir::state_dir());
        AcpSesionStore::open(&dir.join(ACPS_DB_FILE))
    }

    // / An **in-memory** store (for tests and for ephemeral mode).
    pub fn en_memoria() -> Result<AcpSesionStore, ErrorStore> {
        let conn = Connection::open_in_memory()?;
        AcpSesionStore::configurar(&conn)?;
        let store = AcpSesionStore { conn, path: None };
        store.aplicar_esquema()?;
        store.verificar_esquema()?;
        Ok(store)
    }

    // / Wraps an **already open connection** (in case root wants to live in
    // / the same basis as something else).  Apply the scheme and verify it.
    pub fn con_conexion(conn: Connection) -> Result<AcpSesionStore, ErrorStore> {
        AcpSesionStore::configurar(&conn)?;
        let store = AcpSesionStore { conn, path: None };
        store.aplicar_esquema()?;
        store.verificar_esquema()?;
        Ok(store)
    }

    /// Configura la conexión (igual que `board.rs`).
    fn configurar(conn: &Connection) -> Result<(), ErrorStore> {
        conn.busy_timeout(std::time::Duration::from_millis(BUSY_TIMEOUT_MS as u64))?;
        // WAL: Best for many concurrent writers.  **Not** all
        // los sistemas de ficheros lo soportan (una `state_dir` en NFS): si
        // fails, DELETE continues (slower but correct).
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "FULL");
        let _ = conn.pragma_update(None, "foreign_keys", "ON");
        Ok(())
    }

    // / The connection (in case the caller needs their own SQL).
    pub fn conexion(&self) -> &Connection {
        &self.conn
    }

    // / The file path (if persistent).
    pub fn ruta(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    // /Applies the scheme (idempotent).
    pub fn aplicar_esquema(&self) -> Result<(), ErrorStore> {
        aplicar_esquema(&self.conn)
    }

    // / Verify that the base has the expected shape.
    pub fn verificar_esquema(&self) -> Result<(), ErrorStore> {
        verificar_esquema(&self.conn)
    }

    // / Saves (upsert) a session and appends missing history.
    pub fn guardar_sesion(&self, s: &SesionAcp) -> Result<(), ErrorStore> {
        guardar_sesion(&self.conn, s)
    }

    // / Loads a session with its complete history.
    pub fn cargar_sesion(&self, id: &str) -> Result<SesionAcp, ErrorStore> {
        cargar_sesion(&self.conn, id)
    }

    // / Loads a session with its detailed messages.
    pub fn cargar_historial(&self, id: &str) -> Result<HistorialSesion, ErrorStore> {
        cargar_historial(&self.conn, id)
    }

    // / All messages (epochs included).
    pub fn cargar_mensajes(&self, id: &str) -> Result<Vec<MensajeAcp>, ErrorStore> {
        cargar_mensajes(&self.conn, id)
    }

    // / The living view (the current era).
    pub fn cargar_vista_viva(&self, id: &str) -> Result<Vec<MensajeAcp>, ErrorStore> {
        cargar_vista_viva(&self.conn, id)
    }

    // / The history of a specific era.
    pub fn cargar_historial_por_epoch(
        &self,
        id: &str,
        epoch: u32,
    ) -> Result<Vec<MensajeAcp>, ErrorStore> {
        cargar_historial_por_epoch(&self.conn, id, epoch)
    }

    // / The eras that exist.
    pub fn cargar_epochs(&self, id: &str) -> Result<Vec<u32>, ErrorStore> {
        cargar_epochs(&self.conn, id)
    }

    // / Save (upsert) specific messages.
    pub fn guardar_mensajes(
        &self,
        session_id: &str,
        msgs: &[MensajeAcp],
    ) -> Result<(), ErrorStore> {
        guardar_mensajes(&self.conn, session_id, msgs)
    }

    /// Anexa un mensaje (le asigna época y `seq`).
    pub fn añadir_mensaje(
        &self,
        session_id: &str,
        rol: &str,
        contenido: &str,
        acp_json: &Value,
    ) -> Result<MensajeAcp, ErrorStore> {
        añadir_mensaje(&self.conn, session_id, rol, contenido, acp_json)
    }

    // / Compact **without erasing**.
    pub fn compactar(
        &self,
        id: &str,
        resumen: &str,
        presupuesto_chars: usize,
    ) -> Result<Compactacion, ErrorStore> {
        compactar(&self.conn, id, resumen, presupuesto_chars)
    }

    // / Revert to a previous era (without touching the history).
    pub fn revertir_a_epoch(&self, id: &str, epoch: u32) -> Result<(), ErrorStore> {
        revertir_a_epoch(&self.conn, id, epoch)
    }

    // / The summary of all sessions.
    pub fn listar(&self) -> Result<Vec<ResumenSesion>, ErrorStore> {
        listar(&self.conn)
    }

    // / **Deletes** a session and its history (explicit decision).
    pub fn borrar_sesion(&self, id: &str) -> Result<Borrado, ErrorStore> {
        borrar_sesion(&self.conn, id)
    }

    // / Saves a session extension.
    pub fn guardar_extension(
        &self,
        session_id: &str,
        key: &str,
        value: &Value,
    ) -> Result<(), ErrorStore> {
        guardar_extension(&self.conn, session_id, key, value)
    }

    // / Read a session extension.
    pub fn cargar_extension(
        &self,
        session_id: &str,
        key: &str,
    ) -> Result<Option<Value>, ErrorStore> {
        cargar_extension(&self.conn, session_id, key)
    }

    // / Removes the grave from a deleted session.
    pub fn limpiar_tumba(&self, id: &str) -> Result<(), ErrorStore> {
        limpiar_tumba(&self.conn, id)
    }
}

// =============================================================================
// TESTS
// =============================================================================

# [cfg(test)]
mod tests {
    use super::*;

    // / A temporary path **per test** (tests run in parallel).
    fn ruta_temporal(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("acp-store-{}-{}", std::process::id(), nombre));
        let _ = std::fs::create_dir_all(&d);
        d.join(ACPS_DB_FILE)
    }

    fn store(nombre: &str) -> AcpSesionStore {
        AcpSesionStore::open(&ruta_temporal(nombre)).expect("abre el store")
    }

    fn prompt(texto: &str) -> Value {
        json!({"role": "user", "content": [{"type": "text", "text": texto}]})
    }

    fn respuesta(texto: &str) -> Value {
        json!({"role": "assistant", "content": [{"type": "text", "text": texto}]})
    }

    fn sesion_con_historial(id: &str) -> SesionAcp {
        let mut s = SesionAcp::nueva(id, "/tmp/proyecto");
        s.mensajes = vec![prompt("hola"), respuesta("buenas"), prompt("más cosas")];
        s
    }

    # [test]
    fn el_esquema_es_idempotente() {
        let s = store("esquema");
        // Applying it twice does not fail.
        s.aplicar_esquema().expect("1ª");
        s.aplicar_esquema().expect("2ª");
        s.aplicar_esquema().expect("3ª");
        // And the MEASURES tables are there (the 10 of the DDL of RE §4.1).
        let n: i64 = s
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table'
                 AND name IN ('sessions','messages','message_nodes','subagent_heads',
                             'tool_call_state','prompt_history','rendered_commits',
                             'live_row_times','session_window_tools','app_state')",
                [],
                |r| r.get(0),
            )
            .expect("cuenta");
        assert_eq!(n, 10, "las 10 tablas medidas: {}", n);
        // And the store's two own extensions.
        let e: i64 = s
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table'
                 AND name IN ('acp_session_extensions','acp_sessions_borradas')",
                [],
                |r| r.get(0),
            )
            .expect("cuenta");
        assert_eq!(e, 2, "las 2 extensiones propias: {}", e);
        // And the measured indices.
        let i: i64 = s
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name LIKE 'idx_%'",
                [],
                |r| r.get(0),
            )
            .expect("cuenta");
        assert!(i >= 4, "los índices medidos: {}", i);
    }

    # [test]
    fn guardar_y_cargar_devuelve_lo_mismo() {
        let s = store("roundtrip");
        let original = sesion_con_historial("ses-1");
        s.guardar_sesion(&original).expect("guarda");
        let leida = s.cargar_sesion("ses-1").expect("carga");
        assert_eq!(leida.id, original.id);
        assert_eq!(leida.cwd, original.cwd);
        assert_eq!(leida.modo, original.modo);
        assert_eq!(leida.padre, original.padre);
        assert_eq!(leida.estado, original.estado);
        assert_eq!(leida.turnos, original.turnos);
        assert_eq!(leida.current_epoch, original.current_epoch);
        assert_eq!(
            leida.mensajes, original.mensajes,
            "el historial ACP vuelve igual"
        );
    }

    # [test]
    fn guardar_dos_veces_no_duplica_el_historial() {
        let s = store("idempotente");
        let original = sesion_con_historial("ses-2");
        s.guardar_sesion(&original).expect("1º");
        s.guardar_sesion(&original).expect("2º");
        s.guardar_sesion(&original).expect("3º");
        let h = s.cargar_historial("ses-2").expect("historial");
        assert_eq!(h.mensajes.len(), 3, "no se duplica: {}", h.mensajes.len());
        // And the seq are 1, 2, 3.
        let seqs: Vec<u64> = h.mensajes.iter().map(|m| m.sequence_number).collect();
        assert_eq!(seqs, vec![1, 2, 3]);
    }

    # [test]
    fn el_seq_es_global_y_no_se_reinicia() {
        let ruta = ruta_temporal("seq");
        {
            let s = AcpSesionStore::open(&ruta).expect("abre");
            s.guardar_sesion(&SesionAcp::nueva("ses-3", "/tmp"))
                .expect("guarda");
            s.añadir_mensaje("ses-3", "user", "uno", &prompt("uno"))
                .expect("1");
            s.añadir_mensaje("ses-3", "assistant", "dos", &respuesta("dos"))
                .expect("2");
        }
        // The base is **reopened**: the counter is not reset.
        {
            let s = AcpSesionStore::open(&ruta).expect("reabre");
            let m = s
                .añadir_mensaje("ses-3", "user", "tres", &prompt("tres"))
                .expect("3");
            assert_eq!(m.sequence_number, 3, "el seq sigue: {}", m.sequence_number);
        }
        // And after compacting it doesn't restart either.
        let s = AcpSesionStore::open(&ruta).expect("reabre");
        s.compactar("ses-3", "resumen", 1).expect("compacta");
        let m = s
            .añadir_mensaje("ses-3", "user", "cuatro", &prompt("cuatro"))
            .expect("4");
        assert_eq!(
            m.sequence_number, 5,
            "tras compactar sigue: {}",
            m.sequence_number
        );
        let h = s.cargar_historial("ses-3").expect("historial");
        let seqs: Vec<u64> = h.mensajes.iter().map(|m| m.sequence_number).collect();
        assert_eq!(
            seqs,
            vec![1, 2, 3, 4, 5],
            "el seq es global y no se reinicia"
        );
        // The summary opens epoch 1 and does NOT delete the previous ones.
        assert_eq!(h.mensajes[3].compaction_epoch, 1);
        assert!(h.mensajes[3].es_resumen);
        assert_eq!(h.mensajes[4].compaction_epoch, 1);
    }

    # [test]
    fn la_vista_viva_es_la_epoch_actual_y_el_historial_completo_sigue_consultable() {
        let s = store("epochs");
        s.guardar_sesion(&SesionAcp::nueva("ses-4", "/tmp"))
            .expect("guarda");
        s.añadir_mensaje("ses-4", "user", "hola", &prompt("hola"))
            .expect("1");
        s.añadir_mensaje("ses-4", "assistant", "buenas", &respuesta("buenas"))
            .expect("2");
        // Compact: seals epoch 0 and opens epoch 1. **Does not delete anything**.
        let c = s
            .compactar("ses-4", "resumen de la conversación", 1)
            .expect("compacta");
        assert_eq!(c.epoch_sellada, 0);
        assert_eq!(c.epoch_nueva, 1);
        assert_eq!(c.mensajes_sellados, 2);
        // Living sight is **only** the new age.
        let viva = s.cargar_vista_viva("ses-4").expect("vista");
        assert_eq!(viva.len(), 1, "sólo el resumen");
        assert!(viva[0].es_resumen);
        // Epoch 0 is still queryable.
        let e0 = s.cargar_historial_por_epoch("ses-4", 0).expect("epoch 0");
        assert_eq!(e0.len(), 2, "la epoch 0 no se borró");
        // And the complete history has all 3.
        let todos = s.cargar_mensajes("ses-4").expect("todos");
        assert_eq!(todos.len(), 3);
        assert_eq!(s.cargar_epochs("ses-4").expect("epochs"), vec![0, 1]);
    }

    # [test]
    fn listar_devuelve_el_resumen_correcto() {
        let s = store("listar");
        let mut a = SesionAcp::nueva("ses-a", "/tmp/a");
        a.turnos = 3;
        a.estado = EstadoSesion::Terminada;
        s.guardar_sesion(&a).expect("guarda a");
        s.añadir_mensaje("ses-a", "user", "x", &prompt("x"))
            .expect("1");
        s.añadir_mensaje("ses-a", "user", "y", &prompt("y"))
            .expect("2");
        let mut b = SesionAcp::nueva("ses-b", "/tmp/b");
        b.modo = Some("plan".into());
        b.padre = Some("ses-a".into());
        s.guardar_sesion(&b).expect("guarda b");

        let lista = s.listar().expect("lista");
        assert_eq!(lista.len(), 2);
        let ra = lista.iter().find(|r| r.id == "ses-a").expect("ses-a");
        assert_eq!(ra.cwd, "/tmp/a");
        assert_eq!(ra.estado, EstadoSesion::Terminada);
        assert_eq!(ra.turnos, 3);
        assert_eq!(ra.mensajes, 2, "el nº de mensajes");
        assert_eq!(ra.current_epoch, 0);
        let rb = lista.iter().find(|r| r.id == "ses-b").expect("ses-b");
        assert_eq!(rb.mensajes, 0);
        assert_eq!(rb.modo.as_deref(), Some("plan"));
        assert_eq!(rb.padre.as_deref(), Some("ses-a"));
        // And the JSON digest has the model fields in memory.
        let j = ra.a_json();
        assert_eq!(j["sessionId"], json!("ses-a"));
        assert_eq!(j["estado"], json!("terminada"));
        assert_eq!(j["mensajes"], json!(2));
    }

    # [test]
    fn borrar_quita_la_sesion_de_la_lista_y_su_historial() {
        let s = store("borrar");
        s.guardar_sesion(&sesion_con_historial("ses-5"))
            .expect("guarda");
        assert_eq!(s.listar().expect("lista").len(), 1);
        let b = s.borrar_sesion("ses-5").expect("borra");
        assert_eq!(b.mensajes, 3, "borra los 3 mensajes");
        assert_eq!(
            s.listar().expect("lista").len(),
            0,
            "ya no está en la lista"
        );
        assert!(s.cargar_mensajes("ses-5").expect("mensajes").is_empty());
        // And the error is the TYPE: it was deleted (not "never existed").
        match s.cargar_sesion("ses-5") {
            Err(ErrorStore::SesionYaBorrada(id)) => assert_eq!(id, "ses-5"),
            otro => panic!("esperaba SesionYaBorrada, {:?}", otro),
        }
    }

    # [test]
    fn ni_guardar_ni_compactar_borran_nada() {
        let s = store("noborrar");
        s.guardar_sesion(&sesion_con_historial("ses-6"))
            .expect("guarda");
        // Saving again (upsert) does not delete the history.
        let mut otra = s.cargar_sesion("ses-6").expect("carga");
        otra.cwd = "/tmp/otro".into();
        otra.turnos = 1;
        s.guardar_sesion(&otra).expect("guarda otra vez");
        assert_eq!(s.cargar_mensajes("ses-6").expect("mensajes").len(), 3);
        // Compacting doesn't delete: sealing an era leaves messages where they are.
        s.compactar("ses-6", "resumen", 1).expect("compacta");
        assert_eq!(s.cargar_mensajes("ses-6").expect("mensajes").len(), 4);
        // And the session is still on the list.
        assert_eq!(s.listar().expect("lista").len(), 1);
        // Only explicit deletion removes rows.
        s.borrar_sesion("ses-6").expect("borra");
        assert_eq!(s.cargar_mensajes("ses-6").expect("mensajes").len(), 0);
    }

    # [test]
    fn error_tipado_de_sesion_inexistente() {
        let s = store("inexistente");
        match s.cargar_sesion("no-existe") {
            Err(ErrorStore::SesionNoExiste(id)) => assert_eq!(id, "no-existe"),
            otro => panic!("esperaba SesionNoExiste, {:?}", otro),
        }
        match s.cargar_vista_viva("no-existe") {
            Err(ErrorStore::SesionNoExiste(_)) => {}
            otro => panic!("esperaba SesionNoExiste, {:?}", otro),
        }
        match s.borrar_sesion("no-existe") {
            Err(ErrorStore::SesionNoExiste(_)) => {}
            otro => panic!("esperaba SesionNoExiste, {:?}", otro),
        }
        match s.añadir_mensaje("no-existe", "user", "x", &prompt("x")) {
            Err(ErrorStore::SesionNoExiste(_)) => {}
            otro => panic!("esperaba SesionNoExiste, {:?}", otro),
        }
    }

    # [test]
    fn error_tipado_de_mensaje_duplicado() {
        let s = store("duplicado");
        s.guardar_sesion(&SesionAcp::nueva("ses-7", "/tmp"))
            .expect("guarda");
        let m = s
            .añadir_mensaje("ses-7", "user", "hola", &prompt("hola"))
            .expect("1");
        // The same key with **other** content ⇒ duplicate.
        let otro = MensajeAcp::nuevo("ses-7", "user", "otro", prompt("otro"), 0, 1);
        match s.guardar_mensajes("ses-7", &[otro]) {
            Err(ErrorStore::MensajeDuplicado {
                session_id,
                compaction_epoch,
                sequence_number,
            }) => {
                assert_eq!(session_id, "ses-7");
                assert_eq!(compaction_epoch, 0);
                assert_eq!(sequence_number, 1);
            }
            otro => panic!("esperaba MensajeDuplicado, {:?}", otro),
        }
        // The same key with the **same** content ⇒ idempotent.
        let igual = MensajeAcp::nuevo("ses-7", "user", "hola", prompt("hola"), 0, 1);
        s.guardar_mensajes("ses-7", &[igual]).expect("idempotente");
        assert_eq!(s.cargar_mensajes("ses-7").expect("mensajes").len(), 1);
        // And the saved message can be updated on your site.
        let mut cambio = m.clone();
        cambio.id = m.id;
        cambio.contenido = "hola editado".into();
        s.guardar_mensajes("ses-7", &[cambio]).expect("actualiza");
        let h = s.cargar_historial("ses-7").expect("historial");
        assert_eq!(h.mensajes.len(), 1);
        assert_eq!(h.mensajes[0].contenido, "hola editado");
    }

    # [test]
    fn una_sesion_con_cwd_inexistente_y_datos_raros_se_guarda_y_se_recupera() {
        let s = store("raros");
        let mut x = SesionAcp::nueva("ses-8", "/no/existe/este/directorio/nunca");
        x.modo = None;
        x.padre = None;
        x.mensajes = vec![
            json!({"role": "user", "content": [{"type": "text", "text": "acentúa ñ 🦀"}]}),
            json!({"role": "assistant", "stopReason": "EndTurn"}),
            json!({"sessionUpdate": "agent_message_chunk",
                   "content": {"type": "text", "text": "linea1\nlinea2"}}),
        ];
        s.guardar_sesion(&x).expect("guarda");
        let leida = s.cargar_sesion("ses-8").expect("carga");
        assert_eq!(leida.cwd, "/no/existe/este/directorio/nunca");
        assert_eq!(leida.modo, None);
        assert_eq!(leida.padre, None);
        assert_eq!(leida.mensajes, x.mensajes, "vuelve byte a byte");
        // And the derived role/content are reasonable.
        let h = s.cargar_historial("ses-8").expect("historial");
        assert_eq!(h.mensajes[0].rol, "user");
        assert!(h.mensajes[0].contenido.contains("acentúa"));
        assert_eq!(h.mensajes[1].rol, "assistant");
        assert_eq!(h.mensajes[2].rol, "assistant", "el update es del agente");
        assert!(h.mensajes[2].contenido.contains("linea2"));
    }

    # [test]
    fn un_esquema_incompatible_da_error_tipado() {
        let ruta = ruta_temporal("incompatible");
        {
            // A base with the correct table but **another shape**.
            let conn = Connection::open(&ruta).expect("abre");
            conn.execute_batch(
                "CREATE TABLE sessions (id TEXT PRIMARY KEY, cwd TEXT NOT NULL);
                 CREATE TABLE app_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO app_state(key,value) VALUES('schema_version','1');",
            )
            .expect("crea el esquema raro");
        }
        let e = match AcpSesionStore::open(&ruta) {
            Ok(_) => panic!("debe fallar: la base no tiene el esquema"),
            Err(e) => e,
        };
        match e {
            ErrorStore::EsquemaIncompatible(m) => {
                assert!(m.contains("sessions"), "el error dice qué tabla: {}", m)
            }
            otro => panic!("esperaba EsquemaIncompatible, {:?}", otro),
        }
    }

    # [test]
    fn un_fichero_que_no_es_una_base_da_error_tipado() {
        let ruta = ruta_temporal("no-base");
        std::fs::write(&ruta, b"esto no es una base de datos").expect("escribe");
        let e = match AcpSesionStore::open(&ruta) {
            Ok(_) => panic!("debe fallar: el fichero no es una base"),
            Err(e) => e,
        };
        match e {
            ErrorStore::EsquemaIncompatible(_) => {}
            otro => panic!("esperaba EsquemaIncompatible, {:?}", otro),
        }
    }

    # [test]
    fn las_extensiones_de_sesion_se_guardan_y_se_recuperan() {
        let s = store("extensiones");
        s.guardar_sesion(&SesionAcp::nueva("ses-9", "/tmp"))
            .expect("guarda");
        s.guardar_extension("ses-9", "modelo", &json!({"id": "x"}))
            .expect("guarda");
        s.guardar_extension("ses-9", "modelo", &json!({"id": "y"}))
            .expect("sobrescribe");
        let v = s.cargar_extension("ses-9", "modelo").expect("lee");
        assert_eq!(v, Some(json!({"id": "y"})));
        assert_eq!(s.cargar_extension("ses-9", "nada").expect("lee"), None);
        // And when you delete the session, the extensions go with it.
        s.borrar_sesion("ses-9").expect("borra");
        assert_eq!(s.cargar_extension("ses-9", "modelo").expect("lee"), None);
    }

    # [test]
    fn revertir_de_epoca_no_toca_el_historial() {
        let s = store("revertir");
        s.guardar_sesion(&SesionAcp::nueva("ses-10", "/tmp"))
            .expect("guarda");
        s.añadir_mensaje("ses-10", "user", "hola", &prompt("hola"))
            .expect("1");
        s.compactar("ses-10", "resumen", 1).expect("compacta");
        assert_eq!(s.cargar_vista_viva("ses-10").expect("vista").len(), 1);
        s.revertir_a_epoch("ses-10", 0).expect("revierte");
        let viva = s.cargar_vista_viva("ses-10").expect("vista");
        assert_eq!(viva.len(), 1, "vuelve a la epoch 0");
        assert_eq!(viva[0].rol, "user");
        assert_eq!(
            s.cargar_mensajes("ses-10").expect("mensajes").len(),
            2,
            "no se borró"
        );
        // Reverting to a time that does not exist is a mistake.
        assert!(s.revertir_a_epoch("ses-10", 99).is_err());
    }

    # [test]
    fn las_funciones_puras_dicen_lo_que_deben() {
        // El `seq` global.
        assert_eq!(siguiente_seq(&[]), 1);
        assert_eq!(siguiente_seq(&[1, 2, 3]), 4);
        assert_eq!(siguiente_seq(&[9]), 10);
        // The living view.
        let m = MensajeAcp::nuevo("s", "user", "x", json!("null"), 1, 5);
        assert!(es_mensaje_vivo(&m, 1));
        assert!(!es_mensaje_vivo(&m, 0));
        assert!(es_mensaje_en_epoch(&m, 1));
        // Compaction (pattern 4): low budget does not compact.
        assert_eq!(plan_compactacion(10, 100, 10, 3), None);
        assert_eq!(plan_compactacion(200, 100, 200, 50), Some(150));
        // And if the summary is worse than the history, the savings is 0.
        assert_eq!(plan_compactacion(200, 100, 200, 500), Some(0));
        // El prefijo común (idempotencia).
        let a = vec!["1".to_string(), "2".to_string()];
        let b = vec!["1".to_string(), "2".to_string(), "3".to_string()];
        assert!(nuevos_para_anexar(&a, &a).is_empty());
        assert_eq!(nuevos_para_anexar(&a, &b), vec!["3".to_string()]);
        assert_eq!(
            nuevos_para_anexar(&[], &b).len(),
            3,
            "sin histórico, todo es nuevo"
        );
        // El rol y el contenido derivados de un `Value` ACP.
        assert_eq!(rol_de_json(&json!({"role": "user"})), "user");
        assert_eq!(
            rol_de_json(&json!({"sessionUpdate": "agent_thought_chunk"})),
            "thought"
        );
        assert_eq!(
            rol_de_json(&json!({"sessionUpdate": "lo_que_sea"})),
            "update"
        );
        assert_eq!(
            contenido_de_json(
                &json!({"role": "user", "content": [{"type": "text", "text": "hola"}]})
            ),
            "hola"
        );
        assert_eq!(
            contenido_de_json(&json!({"role": "assistant", "stopReason": "EndTurn"})),
            "stopReason: EndTurn"
        );
    }

    # [test]
    fn el_bosque_y_el_estado_de_la_sesion_se_persisten() {
        let s = store("estado");
        let mut x = SesionAcp::nueva("ses-11", "/tmp");
        x.estado = EstadoSesion::Cancelada;
        x.turnos = 7;
        s.guardar_sesion(&x).expect("guarda");
        let leida = s.cargar_sesion("ses-11").expect("carga");
        assert_eq!(leida.estado, EstadoSesion::Cancelada);
        assert!(!leida.estado.admite_prompt());
        assert_eq!(leida.turnos, 7);
        // And an unknown state falls into "active" (tolerant, like the plank).
        assert_eq!(
            EstadoSesion::desde_nombre("inventado"),
            EstadoSesion::Activa
        );
    }

    // ── THE FOREST (pattern 3) ───────────────────── ──────────────────────

    // / A forest with a **branch**: three nodes, the last one hanging from the
    // / first (the original branch remains intact).
    fn bosque_con_rama(id: &str) -> crate::message_tree::Estado {
        let mut b = crate::message_tree::Estado::nuevo(id.to_string());
        let raiz = b.anadir_mensaje("user", "hola").expect("raiz");
        b.anadir_mensaje("assistant", "adios").expect("hijo");
        // You return to the root and follow another path: that is a branch.
        b.revertir_a(raiz).expect("vuelve a la raiz");
        b.anadir_mensaje("user", "otro camino").expect("rama");
        b
    }

    # [test]
    fn el_bosque_se_guarda_y_vuelve_igual() {
        // MEASURED (3 + 10 pattern): the forest lives in the measured table
        // `message_nodes` y al reabrir la base vuelve **igual** (la
        // topology, the history of each node and the live head).
        let store = store("bosque");
        let b = bosque_con_rama("ses-bosque");
        crate::acp_session_store::guardar_bosque(store.conexion(), &b).expect("guarda el bosque");

        // The rows are in the MEASURE table (and only in that one).
        let filas: i64 = store
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM message_nodes WHERE session_id=?1",
                ["ses-bosque"],
                |r| r.get(0),
            )
            .expect("cuenta los nodos");
        assert_eq!(filas, 3, "tres nodos en `message_nodes`");

        // Close and reopen the database (another connection to the same file).
        let ruta = store.ruta().expect("ruta").to_path_buf();
        drop(store);
        let store2 = AcpSesionStore::open(&ruta).expect("reabre el store");
        let leido = crate::acp_session_store::cargar_bosque(store2.conexion(), "ses-bosque")
            .expect("carga el bosque")
            .expect("hay bosque");

        // The forest returns **the same**: the same nodes, the same parents,
        // the same history and the same head.
        assert_eq!(leido, b);
        assert_eq!(leido.raices().len(), 1);
        assert_eq!(leido.nodos[&3].padre, Some(1), "la rama cuelga de la raíz");
        assert_eq!(
            leido.historial_de(2).len(),
            2,
            "la rama original sigue intacta"
        );
    }

    # [test]
    fn guardar_el_bosque_dos_veces_no_duplica_nada() {
        // MEASURED: el guardado es un `upsert` ⇒ es **idempotente**.
        let store = store("bosque-idem");
        let b = bosque_con_rama("ses-idem");
        crate::acp_session_store::guardar_bosque(store.conexion(), &b).expect("guarda");
        crate::acp_session_store::guardar_bosque(store.conexion(), &b).expect("guarda otra vez");

        let filas: i64 = store
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM message_nodes WHERE session_id=?1",
                ["ses-idem"],
                |r| r.get(0),
            )
            .expect("cuenta");
        assert_eq!(filas, 3, "tres nodos, no seis");
        // Y la cabeza viva (en `app_state`) tampoco se duplica.
        let cabezas: i64 = store
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM app_state WHERE key LIKE 'message_tree.head/%'",
                [],
                |r| r.get(0),
            )
            .expect("cuenta");
        assert_eq!(cabezas, 1, "una sola cabeza viva");
    }

    # [test]
    fn una_sesion_sin_bosque_no_inventa_uno() {
        // `None` = "no hay bosque guardado" (distinto de "hay uno vacío").
        let store = store("bosque-vacio");
        assert!(
            crate::acp_session_store::cargar_bosque(store.conexion(), "no-existe")
                .expect("carga")
                .is_none()
        );
        let ids = crate::acp_session_store::listar_bosques(store.conexion()).expect("lista");
        assert!(ids.is_empty(), "no hay ningún bosque: {:?}", ids);
    }

    # [test]
    fn si_el_bosque_no_se_puede_guardar_el_error_es_tipado() {
        // The warehouse failure **does not erase anything**: the forest is still in
        // memoria (el parámetro es `&Estado`) y el error es **tipado** (no
        // un pánico).
        let ruta = ruta_temporal("bosque-solo-lectura");
        let store = AcpSesionStore::open(&ruta).expect("abre el store");
        let b = bosque_con_rama("ses-rota");
        drop(store);
        let conn = Connection::open_with_flags(&ruta, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("abre en solo lectura");
        let e = crate::acp_session_store::guardar_bosque(&conn, &b)
            .expect_err("no se puede escribir en solo lectura");
        match e {
            ErrorStore::Sqlite(_) | ErrorStore::EsquemaIncompatible(_) => {}
            otro => panic!("esperaba un error de SQLite, {:?}", otro),
        }
        // The forest remains intact in memory.
        assert_eq!(b.nodos.len(), 3);
        assert_eq!(b.cabeza, Some(3));
    }

    # [test]
    fn borrar_la_sesion_se_lleva_su_bosque() {
        // The deletion is EXPLICIT ⇒ the forest goes with the session.
        let store = store("bosque-borrar");
        let b = bosque_con_rama("ses-borrar");
        crate::acp_session_store::guardar_bosque(store.conexion(), &b).expect("guarda");
        crate::acp_session_store::guardar_sesion(
            store.conexion(),
            &SesionAcp::nueva("ses-borrar", "/tmp"),
        )
        .expect("guarda la sesion");

        let r =
            crate::acp_session_store::borrar_sesion(store.conexion(), "ses-borrar").expect("borra");
        assert_eq!(r.nodos, 3, "los tres nodos se van con la sesión");
        let filas: i64 = store
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM message_nodes WHERE session_id=?1",
                ["ses-borrar"],
                |r| r.get(0),
            )
            .expect("cuenta");
        assert_eq!(filas, 0, "no queda ningún nodo");
        assert!(
            crate::acp_session_store::cargar_bosque(store.conexion(), "ses-borrar")
                .expect("carga")
                .is_none()
        );
    }
}
