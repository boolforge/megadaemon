//! The single database of the daemon: SQLite (WAL + FTS5), ONE schema (v1),
//! ONE compression (zstd) and ONE chunker.
//!
//! PHASE 1 (2026-12-04): the ENGINE ALONE.  Nothing calls this module yet:
//! the daemon still reads and writes the NDJSON stores.  The engine exists
//! (with its schema, its knobs and its tests) so that the next phases move
//! the data without touching the engine.
//!
//! WHAT IT IS
//! ----------
//! One file (`<state_dir>/datos/datos.db`) with EVERYTHING: conversations,
//! messages, attachments, chunks, tags, reminders, alerts, ideas and the
//! memory of the agent.  The schema is the one of the design (v1) and it is
//! applied idempotently: every statement is `IF NOT EXISTS`, so opening an
//! existing database twice is NOT an error.
//!
//! WHY SQLite
//! ----------
//! * It is ALREADY a dependency (`rusqlite` with `bundled` ⇒ FTS5 inside).
//! * WAL: the UI reads while the daemon writes, without blocking each other.
//! * `synchronous = NORMAL`: safe inside WAL and cheap on a phone.
//! * `INSERT OR IGNORE` over `UNIQUE (conversation_id, content_hash)`: the
//!   idempotency is ENFORCED by the database instead of trusted to the code.
//!
//! THE COMPRESSION
//! ---------------
//! A message shorter than `datos.texto_plano_max_bytes` is stored in clear
//! (`messages.text`); a longer one is stored compressed (`messages.text_zstd`,
//! zstd level `datos.zstd_nivel`).  The text NEVER disappears: the two
//! columns hold the same message, one of them compressed.
//!
//! An attachment is stored in `blob_chunks`, every piece compressed on its
//! own (`datos.chunk_adjunto_bytes`, 256 KiB by default: the granularity of
//! Drive), so a blob can be read, uploaded or verified BY PARTS and without
//! loading 300 MiB in the RAM of the phone.
//!
//! THE ATTACHMENTS ARE FIRST CLASS
//! -------------------------------
//! Every message can carry attachments (`message_blobs`), and an attachment
//! is addressed by the SHA-256 of its bytes: the same file is ONE blob, no
//! matter how many messages link it.  A blob knows its kind, its size, its
//! MIME type, whether it is still encrypted, the duration of the audio (in
//! milliseconds) and the text transcribed from it.
//!
//! `read_blob_range(blob_id, offset, len)` reads ONLY the bytes of a
//! range (the semantics of the route that already serves the shared files:
//! `share_get_range` of `webui.rs`), and it decompresses only the pieces
//! that overlap the range: the audio player of the UI can seek without
//! loading the whole recording in the RAM of the phone.  `blob_info()` gives
//! the route everything it needs to answer (the MIME type, the total size,
//! the duration and the transcription).
//!
//! The route itself is NOT here (phase 1 is the engine alone): `parse_range`
//! reads the `Range: bytes=a-b` header and `blob_response()` returns what
//! the route has to answer: 200 with `Accept-Ranges: bytes` for the whole
//! blob, 206 with `Content-Range: bytes a-b/total` for a range, and 416
//! with `Content-Range: bytes */total` for a range that cannot be served.
//!
//! THE SEARCH
//! ----------
//! FTS5 over `chunks` with `tokenize = "unicode61 remove_diacritics 2"`:
//! `como` finds `cómo` (the defect measured in `sync.rs`).  The ranking is
//! `bm25`, the lexical channel that the fusion of `rrf_fusion.rs` expects.
//!
//! THE KNOBS
//! ---------
//! Every value this module reads comes from the `datos` section
//! (`seccion_knobs!` of `effective_config.rs`), never from a constant hidden
//! in the code: `datos.texto_plano_max_bytes`, `datos.zstd_nivel`,
//! `datos.chunk_mensajes`, `datos.chunk_chars`, `datos.chunk_adjunto_bytes`,
//! `datos.filas_pagina`, `datos.busqueda_max`, `datos.db_path` and
//! `datos.modo`.
//!
//! DAEMON CONVENTIONS: code and documentation in English, no `panic!` in the
//! library (everything returns a value or an error) and no new dependency.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::effective_config::datos;

/// The version of the schema this module creates and checks.
pub const SCHEMA_VERSION: &str = "datos/1";

/// The schema v1, applied as ONE batch (idempotent).
///
/// The DDL comes from the design; the tables are the ones the whole daemon
/// will share: control, conversations, messages, attachments, chunks, tags,
/// reminders, alerts, ideas and the memory of the agent.
pub const DDL_V1: &str = r#"
CREATE TABLE IF NOT EXISTS schema_meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
INSERT OR IGNORE INTO schema_meta(key, value) VALUES ('schema_version', 'datos/1');
INSERT OR IGNORE INTO schema_meta(key, value) VALUES ('created_at', strftime('%s','now'));

CREATE TABLE IF NOT EXISTS sources (
  id            INTEGER PRIMARY KEY,
  code          TEXT NOT NULL UNIQUE,
  label         TEXT NOT NULL,
  origin        TEXT NOT NULL,
  access        TEXT NOT NULL,
  needs_network INTEGER NOT NULL DEFAULT 0,
  automatic     INTEGER NOT NULL DEFAULT 0,
  enabled       INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS ingest_log (
  batch_id   INTEGER PRIMARY KEY,
  source     TEXT NOT NULL,
  scope      TEXT NOT NULL DEFAULT '',
  started_at INTEGER NOT NULL,
  ended_at   INTEGER,
  rows       INTEGER NOT NULL DEFAULT 0,
  bytes      INTEGER NOT NULL DEFAULT 0,
  skipped    INTEGER NOT NULL DEFAULT 0,
  note       TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS cursors (
  source     TEXT NOT NULL,
  scope      TEXT NOT NULL,
  ts         INTEGER NOT NULL DEFAULT 0,
  token      TEXT    NOT NULL DEFAULT '',
  fingerprint TEXT   NOT NULL DEFAULT '',
  updated_at INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (source, scope)
);

CREATE TABLE IF NOT EXISTS conversations (
  id            INTEGER PRIMARY KEY,
  source_id     INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
  remote_id     TEXT NOT NULL,
  title         TEXT NOT NULL DEFAULT '',
  title_norm    TEXT NOT NULL DEFAULT '',
  model         TEXT NOT NULL DEFAULT '',
  started_at    INTEGER NOT NULL DEFAULT 0,
  updated_at    INTEGER NOT NULL DEFAULT 0,
  msg_count     INTEGER NOT NULL DEFAULT 0,
  bytes         INTEGER NOT NULL DEFAULT 0,
  origin        TEXT NOT NULL DEFAULT 'device',
  access        TEXT NOT NULL DEFAULT 'completo',
  source_path   TEXT NOT NULL DEFAULT '',
  hub_source    TEXT NOT NULL DEFAULT '',
  verified      INTEGER NOT NULL DEFAULT 1,
  content_hash  BLOB NOT NULL,
  UNIQUE (source_id, remote_id)
);

CREATE INDEX IF NOT EXISTS idx_conv_updated  ON conversations(updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_conv_title    ON conversations(title_norm);
CREATE INDEX IF NOT EXISTS idx_conv_hub      ON conversations(hub_source);
CREATE INDEX IF NOT EXISTS idx_conv_hash   ON conversations(content_hash);

CREATE TABLE IF NOT EXISTS messages (
  id            INTEGER PRIMARY KEY,
  conversation_id INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  seq           INTEGER NOT NULL,
  remote_id     TEXT NOT NULL DEFAULT '',
  role          TEXT NOT NULL DEFAULT 'user',
  ts            INTEGER NOT NULL DEFAULT 0,
  kind          TEXT NOT NULL DEFAULT 'text',
  verified      INTEGER NOT NULL DEFAULT 1,
  text          TEXT,
  text_zstd     BLOB,
  text_bytes    INTEGER NOT NULL DEFAULT 0,
  lang          TEXT NOT NULL DEFAULT '',
  content_hash  BLOB NOT NULL,
  UNIQUE (conversation_id, content_hash)
);

CREATE INDEX IF NOT EXISTS idx_msg_conv   ON messages(conversation_id, ts, id);
CREATE INDEX IF NOT EXISTS idx_msg_ts     ON messages(ts DESC);
CREATE INDEX IF NOT EXISTS idx_msg_kind   ON messages(kind);
CREATE INDEX IF NOT EXISTS idx_msg_hash   ON messages(content_hash);
CREATE INDEX IF NOT EXISTS idx_msg_text   ON messages(text) WHERE text IS NOT NULL;

CREATE TABLE IF NOT EXISTS blobs (
  id          INTEGER PRIMARY KEY,
  sha256      BLOB NOT NULL UNIQUE,
  bytes       INTEGER NOT NULL,
  stored      INTEGER NOT NULL,
  codec       TEXT NOT NULL DEFAULT 'zstd',
  mime        TEXT NOT NULL DEFAULT 'application/octet-stream',
  kind        TEXT NOT NULL DEFAULT 'other',
  encrypted   INTEGER NOT NULL DEFAULT 0,
  refcount    INTEGER NOT NULL DEFAULT 0,
  created_at  INTEGER NOT NULL DEFAULT 0,
  -- The duration of the audio in milliseconds (0 when it is not audio):
  -- the player of the UI needs it to show the length of the recording.
  duration_ms INTEGER NOT NULL DEFAULT 0,
  -- The text transcribed from the audio (empty until the ASR runs).
  transcription TEXT NOT NULL DEFAULT '',
  -- The language of the transcription.
  transcription_lang TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS blob_chunks (
  blob_id INTEGER NOT NULL REFERENCES blobs(id) ON DELETE CASCADE,
  seq     INTEGER NOT NULL,
  data    BLOB NOT NULL,
  raw_len INTEGER NOT NULL,
  PRIMARY KEY (blob_id, seq)
);

CREATE TABLE IF NOT EXISTS message_blobs (
  message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  blob_id    INTEGER NOT NULL REFERENCES blobs(id) ON DELETE CASCADE,
  name       TEXT NOT NULL DEFAULT '',
  role       TEXT NOT NULL DEFAULT 'attachment',
  PRIMARY KEY (message_id, blob_id)
);

CREATE INDEX IF NOT EXISTS idx_msgblob_blob ON message_blobs(blob_id);

CREATE TABLE IF NOT EXISTS chunks (
  id            INTEGER PRIMARY KEY,
  conversation_id INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  message_id    INTEGER REFERENCES messages(id) ON DELETE CASCADE,
  blob_id       INTEGER REFERENCES blobs(id) ON DELETE CASCADE,
  seq           INTEGER NOT NULL,
  kind          TEXT NOT NULL DEFAULT 'conversation',
  text          TEXT NOT NULL,
  token_est     INTEGER NOT NULL DEFAULT 0,
  char_start    INTEGER NOT NULL DEFAULT 0,
  char_end      INTEGER NOT NULL DEFAULT 0,
  created_at    INTEGER NOT NULL DEFAULT 0,
  -- The metadata that the FTS rows carry (the index reads them back from
  -- here: an external-content FTS5 table asks the content table for every
  -- column it declares).
  title_norm    TEXT NOT NULL DEFAULT '',
  service       TEXT NOT NULL DEFAULT '',
  ts            INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_chunk_conv ON chunks(conversation_id, seq);
CREATE INDEX IF NOT EXISTS idx_chunk_msg  ON chunks(message_id);
CREATE INDEX IF NOT EXISTS idx_chunk_blob ON chunks(blob_id);

CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
  text,
  title_norm UNINDEXED,
  service    UNINDEXED,
  ts         UNINDEXED,
  content='chunks', content_rowid='id',
  tokenize = "unicode61 remove_diacritics 2"
);

CREATE TABLE IF NOT EXISTS tags (
  id        INTEGER PRIMARY KEY,
  name      TEXT NOT NULL UNIQUE,
  label     TEXT NOT NULL DEFAULT '',
  kind      TEXT NOT NULL DEFAULT 'topic',
  color     TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS tag_links (
  tag_id    INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  obj_type  TEXT NOT NULL,
  obj_id    INTEGER NOT NULL,
  confidence REAL NOT NULL DEFAULT 1.0,
  source    TEXT NOT NULL DEFAULT 'auto',
  created_at INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (tag_id, obj_type, obj_id)
);

CREATE INDEX IF NOT EXISTS idx_taglink_obj ON tag_links(obj_type, obj_id);
CREATE INDEX IF NOT EXISTS idx_taglink_tag ON tag_links(tag_id);

CREATE TABLE IF NOT EXISTS reminders (
  id            INTEGER PRIMARY KEY,
  title         TEXT NOT NULL,
  body          TEXT NOT NULL DEFAULT '',
  due_at        INTEGER,
  rrule         TEXT NOT NULL DEFAULT '',
  status        TEXT NOT NULL DEFAULT 'pending',
  source_message_id INTEGER REFERENCES messages(id) ON DELETE SET NULL,
  conversation_id   INTEGER REFERENCES conversations(id) ON DELETE SET NULL,
  dedup_key     TEXT NOT NULL DEFAULT '',
  created_at    INTEGER NOT NULL DEFAULT 0,
  fired_at      INTEGER,
  snoozed_until INTEGER
);

CREATE INDEX IF NOT EXISTS idx_reminder_due ON reminders(status, due_at);
CREATE UNIQUE INDEX IF NOT EXISTS idx_reminder_dedup ON reminders(dedup_key) WHERE dedup_key != '';

CREATE TABLE IF NOT EXISTS alerts (
  id          INTEGER PRIMARY KEY,
  rule        TEXT NOT NULL,
  severity    TEXT NOT NULL DEFAULT 'info',
  title       TEXT NOT NULL,
  body        TEXT NOT NULL DEFAULT '',
  source      TEXT NOT NULL DEFAULT 'megadaemon',
  dedup_key   TEXT NOT NULL DEFAULT '',
  count       INTEGER NOT NULL DEFAULT 1,
  created_at  INTEGER NOT NULL DEFAULT 0,
  last_seen   INTEGER NOT NULL DEFAULT 0,
  acknowledged INTEGER NOT NULL DEFAULT 0,
  ack_at      INTEGER,
  ref_type    TEXT NOT NULL DEFAULT '',
  ref_id      INTEGER
);

CREATE INDEX IF NOT EXISTS idx_alert_open ON alerts(acknowledged, severity, last_seen DESC);

CREATE TABLE IF NOT EXISTS ideas (
  id          INTEGER PRIMARY KEY,
  title       TEXT NOT NULL,
  body        TEXT NOT NULL DEFAULT '',
  status      TEXT NOT NULL DEFAULT 'new',
  origin      TEXT NOT NULL DEFAULT 'auto',
  origin_ref  TEXT NOT NULL DEFAULT '',
  score       REAL NOT NULL DEFAULT 0,
  owner       TEXT NOT NULL DEFAULT '',
  created_at  INTEGER NOT NULL DEFAULT 0,
  updated_at  INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_idea_status ON ideas(status, score DESC);

CREATE TABLE IF NOT EXISTS episodes (
  id          INTEGER PRIMARY KEY,
  kind        TEXT NOT NULL,
  title       TEXT NOT NULL,
  body        TEXT NOT NULL DEFAULT '',
  ts          INTEGER NOT NULL DEFAULT 0,
  outcome     TEXT NOT NULL DEFAULT '',
  salience    REAL NOT NULL DEFAULT 0.5,
  conversation_id INTEGER REFERENCES conversations(id) ON DELETE SET NULL,
  ref_type    TEXT NOT NULL DEFAULT '',
  ref_id      INTEGER,
  created_at  INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_episode_ts   ON episodes(ts DESC);
CREATE INDEX IF NOT EXISTS idx_episode_sal  ON episodes(salience DESC, ts DESC);

CREATE TABLE IF NOT EXISTS facts (
  id          INTEGER PRIMARY KEY,
  subject     TEXT NOT NULL,
  predicate   TEXT NOT NULL,
  object      TEXT NOT NULL,
  text        TEXT NOT NULL DEFAULT '',
  confidence  REAL NOT NULL DEFAULT 0.5,
  valid_from  INTEGER NOT NULL DEFAULT 0,
  valid_to    INTEGER,
  superseded_by INTEGER REFERENCES facts(id) ON DELETE SET NULL,
  source_message_id INTEGER REFERENCES messages(id) ON DELETE SET NULL,
  episode_id  INTEGER REFERENCES episodes(id) ON DELETE SET NULL,
  created_at  INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_fact_subject ON facts(subject, predicate);
CREATE INDEX IF NOT EXISTS idx_fact_valid   ON facts(valid_to, valid_from DESC);

CREATE TABLE IF NOT EXISTS summaries (
  id          INTEGER PRIMARY KEY,
  level       INTEGER NOT NULL,
  scope_type  TEXT NOT NULL,
  scope_id    INTEGER,
  text        TEXT NOT NULL,
  tokens      INTEGER NOT NULL DEFAULT 0,
  covers_from INTEGER NOT NULL DEFAULT 0,
  covers_to   INTEGER NOT NULL DEFAULT 0,
  model       TEXT NOT NULL DEFAULT '',
  score       REAL NOT NULL DEFAULT 0,
  superseded_by INTEGER REFERENCES summaries(id) ON DELETE SET NULL,
  created_at  INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_summary_level ON summaries(level, covers_from DESC);
CREATE INDEX IF NOT EXISTS idx_summary_scope ON summaries(scope_type, scope_id);

CREATE TABLE IF NOT EXISTS summary_sources (
  summary_id INTEGER NOT NULL REFERENCES summaries(id) ON DELETE CASCADE,
  message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  PRIMARY KEY (summary_id, message_id)
);

CREATE INDEX IF NOT EXISTS idx_sumsrc_msg ON summary_sources(message_id);
"#;

/// The tables whose rows are counted in `DbState`.
const TABLAS_CUENTADAS: [&str; 12] = [
    "sources",
    "conversations",
    "messages",
    "chunks",
    "blobs",
    "blob_chunks",
    "message_blobs",
    "tags",
    "reminders",
    "alerts",
    "ideas",
    "episodes",
];

/// The database of the daemon.
pub struct DataDb {
    conn: Connection,
    path: PathBuf,
}

/// The state of the database (what `DataDb::state` reports).
#[derive(Clone, Debug)]
pub struct DbState {
    /// The path of the file.
    pub path: PathBuf,
    /// The journal mode SQLite reports (`wal`).
    pub journal_mode: String,
    /// The version of the schema stored in `schema_meta`.
    pub schema_version: String,
    /// The mode of the knob `datos.modo` (0 legacy, 1 both, 2 database only).
    pub mode: u64,
    /// The rows of each table.
    pub tables: BTreeMap<String, i64>,
}

/// A hit of the full-text search.
#[derive(Clone, Debug)]
pub struct SearchHit {
    /// The chunk that matched.
    pub chunk_id: i64,
    /// The conversation the chunk belongs to.
    pub conversation_id: i64,
    /// The message the chunk comes from (empty when it is a document).
    pub message_id: Option<i64>,
    /// The text of the chunk.
    pub text: String,
    /// The BM25 score (the lower, the better).
    pub rank: f64,
}

/// A conversation to store.
#[derive(Clone, Debug, Default)]
pub struct NewConversation {
    /// The code of the source (`whatsapp`, `chatgpt`, `exports`...).
    pub source: String,
    /// The label of the source (for the UI).
    pub source_label: String,
    /// Where the source lives (`device`, `cloud`, `export`, `drive`).
    pub source_origin: String,
    /// The access level of the source (`completo`, `metadatos`, `root`).
    pub source_access: String,
    /// The id of the conversation in its source.
    pub remote_id: String,
    /// The title of the conversation.
    pub title: String,
    /// The model of the conversation (when it has one).
    pub model: String,
    /// When the conversation started.
    pub started_at: i64,
    /// When the conversation was updated.
    pub updated_at: i64,
    /// Where the conversation comes from (`device`, `cloud`...).
    pub origin: String,
    /// The access level of the conversation.
    pub access: String,
    /// The exact provenance of the conversation.
    pub source_path: String,
    /// Who brought the conversation into the hub.
    pub hub_source: String,
    /// Whether the conversation was verified.
    pub verified: bool,
}

/// A message to store.
#[derive(Clone, Debug, Default)]
pub struct NewMessage {
    /// The id of the message in its source.
    pub remote_id: String,
    /// Who wrote it (`user`, `assistant`, `system`...).
    pub role: String,
    /// When it was written.
    pub ts: i64,
    /// The kind of the message (`text`, `notification`, `media`...).
    pub kind: String,
    /// Whether the message was verified.
    pub verified: bool,
    /// The language of the message.
    pub lang: String,
    /// The text of the message.
    pub text: String,
}

/// A chunk of text to store.
#[derive(Clone, Debug, Default)]
pub struct NewChunk {
    /// The conversation the chunk belongs to.
    pub conversation_id: i64,
    /// The message the chunk comes from (empty for a document).
    pub message_id: Option<i64>,
    /// The attachment the chunk comes from (empty for a conversation).
    pub blob_id: Option<i64>,
    /// The kind of the chunk (`conversation`, `attachment`, `document`).
    pub kind: String,
    /// The order of the chunk inside its conversation.
    pub seq: i64,
    /// The text of the chunk.
    pub text: String,
    /// The offset of the chunk inside its source.
    pub char_start: i64,
    /// The end of the chunk inside its source.
    pub char_end: i64,
}

/// A message used to build the chunks of a conversation.
#[derive(Clone, Debug, Default)]
pub struct ChunkMessage {
    /// The id of the message in the database.
    pub id: i64,
    /// Who wrote it.
    pub role: String,
    /// The text of the message.
    pub text: String,
}

/// An attachment to store.
#[derive(Clone, Debug, Default)]
pub struct NewBlob {
    /// The bytes of the attachment.
    pub data: Vec<u8>,
    /// The MIME type of the attachment.
    pub mime: String,
    /// The kind of the attachment (`image`, `video`, `audio`...).
    pub kind: String,
    /// Whether the attachment is still encrypted (WhatsApp).
    pub encrypted: bool,
    /// The duration of the audio in milliseconds (0 when it is not audio).
    pub duration_ms: u64,
    /// The text transcribed from the audio (empty until the ASR runs).
    pub transcription: String,
    /// The language of the transcription.
    pub transcription_lang: String,
}

/// The range of a request, as the `Range` header says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeSpec {
    /// The header is not a range (or it is malformed): the WHOLE blob is
    /// served (the status of the answer is 200).
    Whole,
    /// A range of the blob (the bytes from `start` to `end`, both
    /// included): the status of the answer is 206.
    Single {
        /// The first byte of the answer.
        start: u64,
        /// The last byte of the answer.
        end: u64,
    },
    /// The range cannot be served (it starts after the end of the blob):
    /// the status of the answer is 416.
    Unsatisfiable,
}

/// What the route that serves an attachment has to answer.
#[derive(Clone, Debug)]
pub enum BlobResponse {
    /// The whole blob: the status is 200 and the answer carries
    /// `Accept-Ranges: bytes`.
    Full {
        /// The MIME type (the `Content-Type` of the answer).
        mime: String,
        /// The bytes of the blob.
        data: Vec<u8>,
        /// The total size of the blob (the `Content-Length`).
        total: u64,
    },
    /// A range of the blob: the status is 206 and the answer carries
    /// `Accept-Ranges: bytes` and `Content-Range: bytes start-last/total`.
    Partial {
        /// The MIME type (the `Content-Type` of the answer).
        mime: String,
        /// The bytes of the range.
        data: Vec<u8>,
        /// The first byte of the answer.
        offset: u64,
        /// The last byte of the answer.
        last: u64,
        /// The total size of the blob.
        total: u64,
    },
    /// The range cannot be served: the status is 416 and the answer carries
    /// `Content-Range: bytes */total`.
    Unsatisfiable {
        /// The total size of the blob.
        total: u64,
    },
}

/// What a route needs to serve an attachment.
#[derive(Clone, Debug)]
pub struct BlobInfo {
    /// The id of the blob.
    pub id: i64,
    /// The SHA-256 of the bytes, in hexadecimal.
    pub sha256: String,
    /// The size of the original bytes.
    pub bytes: u64,
    /// The size of the bytes stored (compressed).
    pub stored: u64,
    /// The MIME type (the `Content-Type` of the route).
    pub mime: String,
    /// The kind of the attachment (`image`, `video`, `audio`...).
    pub kind: String,
    /// Whether the attachment is still encrypted.
    pub encrypted: bool,
    /// The duration of the audio in milliseconds.
    pub duration_ms: u64,
    /// The text transcribed from the audio.
    pub transcription: String,
    /// The language of the transcription.
    pub transcription_lang: String,
    /// How many messages link the blob.
    pub refcount: i64,
    /// When the blob was stored.
    pub created_at: i64,
}

impl DataDb {
    /// Opens the database of `path`, applies the PRAGMAs and the schema.
    ///
    /// The PRAGMAs are applied ONCE, when the database is opened, and they
    /// are idempotent: opening the same file twice is NOT an error.
    ///
    /// MEASURED (2026-12-04): `page_size` and `auto_vacuum` are written in
    /// the header of the file, so they only take effect on a database that is
    /// still EMPTY: on an existing one they are a no-op (changing them later
    /// would need a `VACUUM`, and a full `VACUUM` is forbidden on the
    /// phone).
    pub fn open(path: &Path) -> DbResult<Self> {
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            }
        }
        let conn = Connection::open(path)?;
        let db = DataDb {
            conn,
            path: path.to_path_buf(),
        };
        db.apply_pragmas()?;
        db.apply_schema()?;
        db.migrate()?;
        Ok(db)
    }

    /// Opens the database of a state directory, at the path of the knob
    /// `datos.db_path` (relative to the state directory).
    pub fn open_in(state_dir: &Path) -> DbResult<Self> {
        DataDb::open(&DataDb::path_in(state_dir))
    }

    /// The path of the database inside a state directory (the knob decides).
    pub fn path_in(state_dir: &Path) -> PathBuf {
        state_dir.join(datos::db_path())
    }

    /// The connection (for the phases that need the raw SQL).
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// The path of the file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Applies the PRAGMAs of the design (idempotent).
    fn apply_pragmas(&self) -> DbResult<()> {
        // The order matters: `page_size` and `auto_vacuum` are written in the
        // header of a file that is still empty.
        self.conn.pragma_update(None, "page_size", 4096i64)?;
        self.conn
            .pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        self.conn.pragma_update(None, "journal_mode", "WAL")?;
        self.conn.pragma_update(None, "synchronous", "NORMAL")?;
        self.conn.pragma_update(None, "foreign_keys", "ON")?;
        self.conn.pragma_update(None, "mmap_size", 67_108_864i64)?;
        self.conn.pragma_update(None, "cache_size", -8000i64)?;
        self.conn.pragma_update(None, "temp_store", "MEMORY")?;
        Ok(())
    }

    /// Applies the schema v1 (idempotent: every statement is `IF NOT EXISTS`).
    pub fn apply_schema(&self) -> DbResult<()> {
        self.conn.execute_batch(DDL_V1)
    }

    /// Records the version of the schema and the PRAGMAs that were applied.
    ///
    /// The design asks for the PRAGMAs to be auditable from the API: they
    /// are written in `schema_meta`, so the state of the file can be read
    /// without opening it with a client.
    pub fn migrate(&self) -> DbResult<()> {
        self.set_meta("schema_version", SCHEMA_VERSION)?;
        let journal = self.journal_mode()?;
        self.set_meta("pragma_journal_mode", &journal)?;
        for pragma in [
            "synchronous",
            "foreign_keys",
            "auto_vacuum",
            "page_size",
            "cache_size",
            "mmap_size",
            "temp_store",
        ] {
            let value: String = self
                .conn
                .query_row(&format!("PRAGMA {}", pragma), [], |r| r.get(0))
                .unwrap_or_default();
            self.set_meta(&format!("pragma_{}", pragma), &value)?;
        }
        Ok(())
    }

    /// The journal mode SQLite reports.
    pub fn journal_mode(&self) -> DbResult<String> {
        self.conn
            .pragma_query_value(None, "journal_mode", |r| r.get::<_, String>(0))
    }

    /// Writes a value of `schema_meta`.
    pub fn set_meta(&self, key: &str, value: &str) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO schema_meta(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Reads a value of `schema_meta`.
    pub fn meta(&self, key: &str) -> DbResult<String> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM schema_meta WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(value.unwrap_or_default())
    }

    /// The state of the database (for the API and for the audit).
    pub fn state(&self) -> DbResult<DbState> {
        let mut tables = BTreeMap::new();
        for tabla in TABLAS_CUENTADAS {
            let filas: i64 =
                self.conn
                    .query_row(&format!("SELECT COUNT(*) FROM {}", tabla), [], |r| r.get(0))?;
            tables.insert(tabla.to_string(), filas);
        }
        Ok(DbState {
            path: self.path.clone(),
            journal_mode: self.journal_mode()?,
            schema_version: self.meta("schema_version")?,
            mode: datos::modo(),
            tables,
        })
    }

    /// Returns the id of a source, creating it when it is new.
    pub fn ensure_source(
        &self,
        code: &str,
        label: &str,
        origin: &str,
        access: &str,
    ) -> DbResult<i64> {
        let code = if code.is_empty() { "unknown" } else { code };
        self.conn.execute(
            "INSERT INTO sources(code, label, origin, access) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(code) DO UPDATE SET label = excluded.label",
            params![code, label, origin, access],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM sources WHERE code = ?1",
            params![code],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    /// Stores a conversation and returns its id.
    ///
    /// The same conversation (same source and same remote id) is stored ONCE:
    /// the second call updates the fields that changed and returns the same
    /// id.
    pub fn insert_conversation(&self, c: &NewConversation) -> DbResult<i64> {
        let source_id = self.ensure_source(
            &c.source,
            &c.source_label,
            &c.source_origin,
            &c.source_access,
        )?;
        let title_norm = normalize_text(&c.title);
        let hash = sha256(
            format!(
                "{}\u{1f}{}\u{1f}{}\u{1f}{}",
                c.source, c.remote_id, c.title, c.updated_at
            )
            .as_bytes(),
        );
        let origin = if c.origin.is_empty() {
            "device"
        } else {
            c.origin.as_str()
        };
        let access = if c.access.is_empty() {
            "completo"
        } else {
            c.access.as_str()
        };
        self.conn.execute(
            "INSERT INTO conversations
               (source_id, remote_id, title, title_norm, model, started_at, updated_at,
                msg_count, bytes, origin, access, source_path, hub_source, verified, content_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 0, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(source_id, remote_id) DO UPDATE SET
               title = excluded.title,
               title_norm = excluded.title_norm,
               model = excluded.model,
               started_at = excluded.started_at,
               updated_at = excluded.updated_at,
               origin = excluded.origin,
               access = excluded.access,
               source_path = excluded.source_path,
               hub_source = excluded.hub_source,
               verified = excluded.verified",
            params![
                source_id,
                c.remote_id,
                c.title,
                title_norm,
                c.model,
                c.started_at,
                c.updated_at,
                origin,
                access,
                c.source_path,
                c.hub_source,
                i64::from(c.verified),
                hash.as_slice(),
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM conversations WHERE source_id = ?1 AND remote_id = ?2",
            params![source_id, c.remote_id],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    /// Stores a message and returns whether it was NEW.
    ///
    /// The idempotency is the one of the design: the same message (same
    /// role, same timestamp and same text) inside the same conversation is
    /// stored ONCE, because the database has
    /// `UNIQUE (conversation_id, content_hash)` and the insert is
    /// `INSERT OR IGNORE`.
    ///
    /// A short text is stored in clear; a long one is stored compressed
    /// (`datos.texto_plano_max_bytes` decides where the line is).
    pub fn insert_message(&self, conversation_id: i64, seq: i64, m: &NewMessage) -> DbResult<bool> {
        let role = if m.role.is_empty() { "user" } else { &m.role };
        let kind = if m.kind.is_empty() { "text" } else { &m.kind };
        let (plain, packed, bytes) = self.store_text(&m.text)?;
        let hash = content_hash(role, m.ts, &m.text);
        self.conn.execute(
            "INSERT OR IGNORE INTO messages
               (conversation_id, seq, remote_id, role, ts, kind, verified,
                text, text_zstd, text_bytes, lang, content_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                conversation_id,
                seq,
                m.remote_id,
                role,
                m.ts,
                kind,
                i64::from(m.verified),
                plain,
                packed,
                bytes as i64,
                m.lang,
                hash.as_slice(),
            ],
        )?;
        let inserted = self.conn.changes() > 0;
        if inserted {
            self.conn.execute(
                "UPDATE conversations
                    SET msg_count = msg_count + 1,
                        bytes = bytes + ?2,
                        updated_at = MAX(updated_at, ?3)
                  WHERE id = ?1",
                params![conversation_id, bytes as i64, m.ts],
            )?;
        }
        Ok(inserted)
    }

    /// Reads the text of a message (compressed or not).
    pub fn read_message_text(&self, message_id: i64) -> DbResult<String> {
        let row: (Option<String>, Option<Vec<u8>>, i64) = self.conn.query_row(
            "SELECT text, text_zstd, text_bytes FROM messages WHERE id = ?1",
            params![message_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        match (row.0, row.1) {
            (Some(text), _) => Ok(text),
            (None, Some(packed)) => {
                let raw = decompress(&packed, row.2 as usize)?;
                String::from_utf8(raw).map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })
            }
            (None, None) => Ok(String::new()),
        }
    }

    /// Recomputes the hash of a conversation from the messages it holds.
    ///
    /// The hash of the design is the hash of the set of messages: it
    /// detects that a conversation changed without reading it again.
    pub fn refresh_conversation_hash(&self, conversation_id: i64) -> DbResult<()> {
        let mut stmt = self.conn.prepare(
            "SELECT content_hash FROM messages WHERE conversation_id = ?1 ORDER BY seq, id",
        )?;
        let hashes: Vec<Vec<u8>> = stmt
            .query_map(params![conversation_id], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        let mut buf = Vec::new();
        for h in &hashes {
            buf.extend_from_slice(h);
        }
        let digest = sha256(&buf);
        self.conn.execute(
            "UPDATE conversations SET content_hash = ?2 WHERE id = ?1",
            params![conversation_id, digest.as_slice()],
        )?;
        Ok(())
    }

    /// Stores a chunk of text and returns its id.
    ///
    /// The chunk is ALSO written in the FTS index, so it can be found by the
    /// full-text search.  Storing the same chunk twice returns the id it
    /// already had and does not index it twice.
    pub fn insert_chunk(&self, c: &NewChunk) -> DbResult<i64> {
        let kind = if c.kind.is_empty() {
            "conversation"
        } else {
            &c.kind
        };
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM chunks
                  WHERE conversation_id = ?1 AND message_id IS ?2 AND seq = ?3",
                params![c.conversation_id, c.message_id, c.seq],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            return Ok(id);
        }
        let token_est = estimate_tokens(&c.text);
        let char_end = if c.char_end > 0 {
            c.char_end
        } else {
            c.char_start + c.text.chars().count() as i64
        };
        let (title_norm, service, ts) = self.conversation_meta(c.conversation_id)?;
        self.conn.execute(
            "INSERT INTO chunks
               (conversation_id, message_id, blob_id, seq, kind, text, token_est,
                char_start, char_end, created_at, title_norm, service, ts)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                c.conversation_id,
                c.message_id,
                c.blob_id,
                c.seq,
                kind,
                c.text,
                token_est as i64,
                c.char_start,
                char_end,
                now_seconds(),
                title_norm,
                service,
                ts,
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        self.index_chunk(id, &c.text, &title_norm, &service, ts)?;
        Ok(id)
    }

    /// Writes a chunk in the FTS index (with the metadata of its
    /// conversation).
    fn index_chunk(
        &self,
        chunk_id: i64,
        text: &str,
        title_norm: &str,
        service: &str,
        ts: i64,
    ) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO chunks_fts(rowid, text, title_norm, service, ts)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![chunk_id, text, title_norm, service, ts],
        )?;
        Ok(())
    }

    /// The metadata of a conversation (the normalized title, the source and
    /// the timestamp): the FTS rows carry it, so the search can filter
    /// without joining.
    fn conversation_meta(&self, conversation_id: i64) -> DbResult<(String, String, i64)> {
        let row: Option<(String, String, i64)> = self
            .conn
            .query_row(
                "SELECT c.title_norm, s.code, c.started_at
                   FROM conversations c JOIN sources s ON s.id = c.source_id
                  WHERE c.id = ?1",
                params![conversation_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(row.unwrap_or((String::new(), String::new(), 0)))
    }

    /// Builds the chunks of a conversation and stores them.
    ///
    /// The chunker follows the design: a window of `datos.chunk_mensajes`
    /// messages or `datos.chunk_chars` characters, whichever comes FIRST,
    /// with an overlap of ONE message (so a reply is never split between two
    /// chunks).
    ///
    /// The chunking NEVER throws text away: the chunks are an index, the
    /// message keeps its own text.
    pub fn chunk_conversation(
        &self,
        conversation_id: i64,
        messages: &[ChunkMessage],
    ) -> DbResult<Vec<i64>> {
        let max_messages = datos::chunk_mensajes().max(1) as usize;
        let max_chars = datos::chunk_chars().max(1) as usize;
        let mut ids = Vec::new();
        let mut start = 0usize;
        let mut seq = 0i64;
        while start < messages.len() {
            let mut end = start;
            let mut chars = 0usize;
            while end < messages.len() && end - start < max_messages {
                let len = messages[end].text.chars().count();
                if end > start && chars + len > max_chars {
                    break;
                }
                chars += len;
                end += 1;
            }
            if end == start {
                end = start + 1;
            }
            let mut text = String::new();
            for m in &messages[start..end] {
                if !text.is_empty() {
                    text.push('\n');
                }
                let role = if m.role.is_empty() { "user" } else { &m.role };
                text.push_str(role);
                text.push_str(": ");
                text.push_str(&m.text);
            }
            let chunk = NewChunk {
                conversation_id,
                message_id: Some(messages[start].id),
                blob_id: None,
                kind: "conversation".to_string(),
                text,
                char_start: 0,
                char_end: 0,
                seq,
            };
            ids.push(self.insert_chunk(&chunk)?);
            seq += 1;
            if end >= messages.len() {
                break;
            }
            // The overlap of ONE message.
            start = end - 1;
        }
        Ok(ids)
    }

    /// Searches the full text of the chunks (FTS5 + BM25).
    ///
    /// The tokenizer of the index removes the diacritics
    /// (`remove_diacritics 2`): a query written without accents finds the
    /// text written with them, and the other way round.  The defect
    /// measured in `sync.rs` does not exist here.
    ///
    /// The query is turned into a safe FTS5 expression (every word quoted,
    /// joined with `OR`): a query with punctuation can never break the
    /// parser of SQLite.
    pub fn search_fts(&self, query: &str, limit: Option<u64>) -> DbResult<Vec<SearchHit>> {
        // MEASURED (2026-12-06, CI): the `knobs` gate recognizes the read of
        // a knob by the call WITH parentheses (`datos::busqueda_max()`): with
        // the parentheses removed, the gate thought nobody read the knob and
        // it BLOCKED.  The form with the parentheses stays.
        let limit = limit.unwrap_or_else(datos::busqueda_max).max(1) as i64;
        let expression = fts_expression(query);
        if expression.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT c.id, c.conversation_id, c.message_id, c.text,
                    bm25(chunks_fts, 10.0, 5.0, 2.0, 1.0) AS rank
               FROM chunks_fts JOIN chunks c ON c.id = chunks_fts.rowid
              WHERE chunks_fts MATCH ?1
              ORDER BY rank
              LIMIT ?2",
        )?;
        let hits = stmt
            .query_map(params![expression, limit], |r| {
                Ok(SearchHit {
                    chunk_id: r.get(0)?,
                    conversation_id: r.get(1)?,
                    message_id: r.get(2)?,
                    text: r.get(3)?,
                    rank: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(hits)
    }

    /// Stores an attachment and returns the id of its blob.
    ///
    /// The blob is addressed by the SHA-256 of its bytes: the SAME file is
    /// ONE blob, no matter how many messages link it.
    pub fn insert_blob(&self, blob: &NewBlob) -> DbResult<i64> {
        let digest = sha256(&blob.data);
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM blobs WHERE sha256 = ?1",
                params![digest.as_slice()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            return Ok(id);
        }
        let mime = if blob.mime.is_empty() {
            "application/octet-stream"
        } else {
            &blob.mime
        };
        let kind = if blob.kind.is_empty() {
            "other"
        } else {
            &blob.kind
        };
        let piece = datos::chunk_adjunto_bytes().max(1) as usize;
        let level = datos::zstd_nivel() as i32;
        let mut stored = 0usize;
        let mut pieces: Vec<(usize, Vec<u8>, usize)> = Vec::new();
        if blob.data.is_empty() {
            pieces.push((0, compress(&[], level)?, 0));
        } else {
            for (seq, chunk) in blob.data.chunks(piece).enumerate() {
                let packed = compress(chunk, level)?;
                stored += packed.len();
                pieces.push((seq, packed, chunk.len()));
            }
        }
        self.conn.execute(
            "INSERT INTO blobs(sha256, bytes, stored, codec, mime, kind, encrypted, refcount, created_at,
                               duration_ms, transcription, transcription_lang)
             VALUES (?1, ?2, ?3, 'zstd', ?4, ?5, ?6, 0, ?7, ?8, ?9, ?10)",
            params![
                digest.as_slice(),
                blob.data.len() as i64,
                stored as i64,
                mime,
                kind,
                i64::from(blob.encrypted),
                now_seconds(),
                blob.duration_ms as i64,
                blob.transcription,
                blob.transcription_lang,
            ],
        )?;
        let blob_id: i64 = self.conn.query_row(
            "SELECT id FROM blobs WHERE sha256 = ?1",
            params![digest.as_slice()],
            |r| r.get(0),
        )?;
        for (seq, data, raw_len) in pieces {
            self.conn.execute(
                "INSERT OR REPLACE INTO blob_chunks(blob_id, seq, data, raw_len)
                 VALUES (?1, ?2, ?3, ?4)",
                params![blob_id, seq as i64, data, raw_len as i64],
            )?;
        }
        Ok(blob_id)
    }

    /// Links an attachment with a message (and counts the reference).
    pub fn link_blob(&self, message_id: i64, blob_id: i64, name: &str, role: &str) -> DbResult<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO message_blobs(message_id, blob_id, name, role)
             VALUES (?1, ?2, ?3, ?4)",
            params![message_id, blob_id, name, role],
        )?;
        if self.conn.changes() > 0 {
            self.conn.execute(
                "UPDATE blobs SET refcount = refcount + 1 WHERE id = ?1",
                params![blob_id],
            )?;
        }
        Ok(())
    }

    /// Reads an attachment back (the pieces are decompressed one by one).
    pub fn read_blob(&self, blob_id: i64) -> DbResult<Vec<u8>> {
        let mut stmt = self
            .conn
            .prepare("SELECT data, raw_len FROM blob_chunks WHERE blob_id = ?1 ORDER BY seq")?;
        let pieces: Vec<(Vec<u8>, usize)> = stmt
            .query_map(params![blob_id], |r| {
                Ok((r.get(0)?, r.get::<_, i64>(1)? as usize))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        let mut out = Vec::new();
        for (data, raw_len) in pieces {
            out.extend_from_slice(&decompress(&data, raw_len)?);
        }
        Ok(out)
    }

    /// Reads ONLY a range of an attachment (the primitive of the route that
    /// serves the media).
    ///
    /// The semantics are the ones of the route that already exists in the
    /// cockpit (§share_get_range(rel_path, offset, len)§ of `webui.rs`):
    /// with `len = 0` the WHOLE blob is returned, and with `len > 0` only
    /// the bytes of the range, clamped to the size of the blob.
    ///
    /// The pieces are compressed one by one, so only the pieces that
    /// overlap the range are decompressed: the player of the UI can seek
    /// without loading the whole recording in the RAM of the phone.
    pub fn read_blob_range(&self, blob_id: i64, offset: usize, len: usize) -> DbResult<Vec<u8>> {
        let pieces = self.blob_pieces(blob_id)?;
        let total: usize = pieces.iter().map(|(_, raw_len)| *raw_len).sum();
        if len == 0 {
            let mut whole = Vec::with_capacity(total);
            for (data, raw_len) in pieces {
                whole.extend_from_slice(&decompress(&data, raw_len)?);
            }
            return Ok(whole);
        }
        let start = offset.min(total);
        let end = offset.saturating_add(len).min(total);
        let mut out = Vec::new();
        let mut cursor = 0usize;
        for (data, raw_len) in pieces {
            let piece_start = cursor;
            let piece_end = cursor + raw_len;
            cursor = piece_end;
            if piece_end <= start {
                continue;
            }
            if piece_start >= end {
                break;
            }
            let raw = decompress(&data, raw_len)?;
            let from = start.saturating_sub(piece_start);
            let to = end.min(piece_end) - piece_start;
            out.extend_from_slice(&raw[from..to]);
        }
        Ok(out)
    }

    /// The compressed pieces of a blob, in order.
    fn blob_pieces(&self, blob_id: i64) -> DbResult<Vec<(Vec<u8>, usize)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT data, raw_len FROM blob_chunks WHERE blob_id = ?1 ORDER BY seq")?;
        let pieces: Vec<(Vec<u8>, usize)> = stmt
            .query_map(params![blob_id], |r| {
                Ok((r.get(0)?, r.get::<_, i64>(1)? as usize))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(pieces)
    }

    /// Answers the request of a route that serves an attachment.
    ///
    /// The route reads the answer and puts it on the wire:
    ///
    /// * no `Range` header (or a malformed one) ⇒ `BlobResponse::Full`:
    ///   the status is 200, `Content-Type` is the MIME type of the blob,
    ///   `Content-Length` is its size and `Accept-Ranges: bytes` says
    ///   that the route accepts ranges;
    /// * a valid `Range: bytes=a-b` ⇒ `BlobResponse::Partial`: the
    ///   status is 206 and the answer carries
    ///   `Content-Range: bytes a-b/total`;
    /// * a range that starts after the end of the blob ⇒
    ///   `BlobResponse::Unsatisfiable`: the status is 416 and the answer
    ///   carries `Content-Range: bytes */total`.
    ///
    /// Only the pieces that overlap the range are decompressed.
    pub fn blob_response(
        &self,
        blob_id: i64,
        range_header: Option<&str>,
    ) -> DbResult<BlobResponse> {
        let info = self
            .blob_info(blob_id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        let total = info.bytes;
        let mime = info.mime.clone();
        let spec = match range_header {
            Some(header) => parse_range(header, total),
            None => RangeSpec::Whole,
        };
        match spec {
            RangeSpec::Whole => Ok(BlobResponse::Full {
                mime,
                data: self.read_blob(blob_id)?,
                total,
            }),
            RangeSpec::Single { start, end } => {
                let len = (end - start + 1) as usize;
                Ok(BlobResponse::Partial {
                    mime,
                    data: self.read_blob_range(blob_id, start as usize, len)?,
                    offset: start,
                    last: end,
                    total,
                })
            }
            RangeSpec::Unsatisfiable => Ok(BlobResponse::Unsatisfiable { total }),
        }
    }

    /// What a route needs to serve an attachment (the MIME type, the size,
    /// the duration of the audio and its transcription).
    pub fn blob_info(&self, blob_id: i64) -> DbResult<Option<BlobInfo>> {
        let row: Option<(
            Vec<u8>,
            i64,
            i64,
            String,
            String,
            i64,
            i64,
            String,
            String,
            i64,
            i64,
        )> = self
            .conn
            .query_row(
                "SELECT sha256, bytes, stored, mime, kind, encrypted, duration_ms,
                        transcription, transcription_lang, refcount, created_at
                   FROM blobs WHERE id = ?1",
                params![blob_id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(
            |(
                sha256,
                bytes,
                stored,
                mime,
                kind,
                encrypted,
                duration_ms,
                transcription,
                transcription_lang,
                refcount,
                created_at,
            )| BlobInfo {
                id: blob_id,
                sha256: hex(&sha256),
                bytes: bytes as u64,
                stored: stored as u64,
                mime,
                kind,
                encrypted: encrypted != 0,
                duration_ms: duration_ms as u64,
                transcription,
                transcription_lang,
                refcount,
                created_at,
            },
        ))
    }

    /// Writes the duration of an audio (in milliseconds).
    pub fn set_blob_duration(&self, blob_id: i64, duration_ms: u64) -> DbResult<()> {
        self.conn.execute(
            "UPDATE blobs SET duration_ms = ?2 WHERE id = ?1",
            params![blob_id, duration_ms as i64],
        )?;
        Ok(())
    }

    /// Writes the text transcribed from an audio (and its language).
    pub fn set_blob_transcription(&self, blob_id: i64, text: &str, lang: &str) -> DbResult<()> {
        self.conn.execute(
            "UPDATE blobs SET transcription = ?2, transcription_lang = ?3 WHERE id = ?1",
            params![blob_id, text, lang],
        )?;
        Ok(())
    }

    /// The conversations, the most recent first (the knob
    /// `datos.filas_pagina` is the default size of the page).
    pub fn list_conversations(&self, limit: Option<u64>) -> DbResult<Vec<ConversationRow>> {
        // MEASURED (2026-12-06, CI): the `knobs` gate recognizes the read of
        // a knob by the call WITH parentheses (`datos::filas_pagina()`): with
        // the parentheses removed, the gate thought nobody read the knob and
        // it BLOCKED.  The form with the parentheses stays.
        let limit = limit.unwrap_or_else(|| datos::filas_pagina()).max(1) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT c.id, c.remote_id, c.title, c.updated_at, c.msg_count, s.code
               FROM conversations c JOIN sources s ON s.id = c.source_id
              ORDER BY c.updated_at DESC
              LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit], |r| {
                Ok(ConversationRow {
                    id: r.get(0)?,
                    remote_id: r.get(1)?,
                    title: r.get(2)?,
                    updated_at: r.get(3)?,
                    msg_count: r.get(4)?,
                    source: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Decides how a text is stored (in clear or compressed).
    fn store_text(&self, text: &str) -> DbResult<(Option<String>, Option<Vec<u8>>, usize)> {
        let bytes = text.len();
        if bytes <= datos::texto_plano_max_bytes() as usize {
            Ok((Some(text.to_string()), None, bytes))
        } else {
            let packed = compress(text.as_bytes(), datos::zstd_nivel() as i32)?;
            Ok((None, Some(packed), bytes))
        }
    }
}

/// A row of the list of conversations.
#[derive(Clone, Debug)]
pub struct ConversationRow {
    /// The id of the conversation.
    pub id: i64,
    /// The id of the conversation in its source.
    pub remote_id: String,
    /// The title of the conversation.
    pub title: String,
    /// When the conversation was updated.
    pub updated_at: i64,
    /// How many messages it holds.
    pub msg_count: i64,
    /// The code of the source.
    pub source: String,
}

/// The error of the module (an alias, so the signatures stay short).
pub type DbResult<T> = rusqlite::Result<T>;

/// Compresses with zstd (the level is the one of `datos.zstd_nivel`).
pub fn compress(data: &[u8], level: i32) -> DbResult<Vec<u8>> {
    let mut compressor = zstd::bulk::Compressor::new(level)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    compressor
        .compress(data)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

/// Decompresses with zstd (`expected_len` is the size of the original).
pub fn decompress(data: &[u8], expected_len: usize) -> DbResult<Vec<u8>> {
    let mut decompressor = zstd::bulk::Decompressor::new()
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    decompressor
        .decompress(data, expected_len)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

/// The range of a `Range: bytes=a-b` header, as the HTTP says it.
///
/// The three forms of the header are understood:
///
/// * `bytes=a-b`: the bytes from `a` to `b` (both included);
/// * `bytes=a-`: from `a` to the end of the blob;
/// * `bytes=-n`: the LAST `n` bytes.
///
/// A header that is not a range (or that asks for many ranges, which this
/// route does not do) is `RangeSpec::Whole`: the answer is the whole blob.
/// A range that starts after the end of the blob is
/// `RangeSpec::Unsatisfiable`.
pub fn parse_range(header: &str, total: u64) -> RangeSpec {
    let header = header.trim();
    let Some(rest) = header.strip_prefix("bytes=") else {
        return RangeSpec::Whole;
    };
    let rest = rest.trim();
    if rest.contains(',') {
        // Many ranges: this route serves one range at a time.
        return RangeSpec::Whole;
    }
    let Some((first, last)) = rest.split_once('-') else {
        return RangeSpec::Whole;
    };
    let first = first.trim();
    let last = last.trim();
    let last_byte = total.saturating_sub(1);
    if first.is_empty() {
        // The last N bytes.
        let Ok(n) = last.parse::<u64>() else {
            return RangeSpec::Whole;
        };
        if n == 0 || total == 0 {
            return RangeSpec::Unsatisfiable;
        }
        let n = n.min(total);
        return RangeSpec::Single {
            start: total - n,
            end: last_byte,
        };
    }
    let Ok(start) = first.parse::<u64>() else {
        return RangeSpec::Whole;
    };
    if start >= total {
        return RangeSpec::Unsatisfiable;
    }
    if last.is_empty() {
        return RangeSpec::Single {
            start,
            end: last_byte,
        };
    }
    let Ok(end) = last.parse::<u64>() else {
        return RangeSpec::Whole;
    };
    if end < start {
        return RangeSpec::Whole;
    }
    RangeSpec::Single {
        start,
        end: end.min(last_byte),
    }
}

/// The bytes in hexadecimal (the address of a blob, for the API).
pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(char::from_digit((b >> 4) as u32, 16).unwrap_or('0'));
        out.push(char::from_digit((b & 0x0f) as u32, 16).unwrap_or('0'));
    }
    out
}

/// The SHA-256 of the bytes (the address of a blob).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let out = hasher.finalize();
    let mut digest = [0u8; 32];
    digest.copy_from_slice(&out);
    digest
}

/// The idempotency key of a message: the hash of `role|ts|text`.
///
/// The separator (`U+001F`) keeps the three fields apart, so two different
/// messages can never produce the same hash by moving the boundary.
pub fn content_hash(role: &str, ts: i64, text: &str) -> [u8; 32] {
    let mut buf = Vec::with_capacity(role.len() + text.len() + 24);
    buf.extend_from_slice(role.as_bytes());
    buf.push(0x1f);
    buf.extend_from_slice(&ts.to_le_bytes());
    buf.push(0x1f);
    buf.extend_from_slice(text.as_bytes());
    sha256(&buf)
}

/// The text without case and without diacritics (the `title_norm` of the
/// design: to group and to deduplicate).
pub fn normalize_text(text: &str) -> String {
    text.chars()
        .map(|c| {
            let lower = c.to_lowercase().next().unwrap_or(c);
            strip_diacritics(lower)
        })
        .collect()
}

/// Removes the diacritics of one character (the same set that the
/// tokenizer of FTS5 removes).
fn strip_diacritics(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        'ý' | 'ÿ' => 'y',
        'š' | 'ś' | 'ş' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'č' | 'ć' => 'c',
        'ď' | 'đ' => 'd',
        'ģ' | 'ġ' => 'g',
        'ħ' | 'ĥ' => 'h',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' => 'l',
        'ń' | 'ņ' | 'ň' => 'n',
        'ŕ' | 'ŗ' => 'r',
        'ţ' | 'ť' => 't',
        'ŵ' => 'w',
        _ => c,
    }
}

/// The estimate of the tokens of a text (four characters per token).
///
/// It is an ESTIMATE: the memory budget needs to know the weight of a chunk
/// BEFORE it goes into a prompt, and the real tokenizer is not always there.
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

/// The FTS5 expression of a query (every word quoted, joined with `OR`).
///
/// Quoting keeps the punctuation of the query away from the parser of
/// SQLite: a query can never break the search.
pub fn fts_expression(query: &str) -> String {
    let mut terms: Vec<String> = Vec::new();
    let mut current = String::new();
    for c in query.chars() {
        if c.is_alphanumeric() {
            current.push(c);
        } else if !current.is_empty() {
            terms.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }
    terms
        .iter()
        .map(|t| format!("\"{}\"", t.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" OR ")
}

/// The seconds of the clock (the timestamps of the schema are in seconds).
fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database of its own for a test (the tests run in parallel).
    fn temp_db(name: &str) -> (DataDb, PathBuf) {
        let dir = std::env::temp_dir().join(format!("datos-unit-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the temporary directory is created");
        let path = dir.join("datos.db");
        let db = DataDb::open(&path).expect("the database is opened");
        (db, path)
    }

    /// A conversation of the tests.
    fn conversation() -> NewConversation {
        NewConversation {
            source: "whatsapp".to_string(),
            source_label: "WhatsApp".to_string(),
            source_origin: "device".to_string(),
            source_access: "completo".to_string(),
            remote_id: "chat-1".to_string(),
            title: "A chat".to_string(),
            started_at: 1_700_000_000,
            updated_at: 1_700_000_000,
            ..Default::default()
        }
    }

    /// The schema is applied twice and the file is opened again.
    #[test]
    fn the_schema_is_applied_twice_without_error() {
        let (db, path) = temp_db("schema");
        db.apply_schema().expect("the schema applies again");
        db.migrate().expect("the migration applies again");
        assert_eq!(
            db.state().expect("the state").schema_version,
            SCHEMA_VERSION
        );
        drop(db);
        let db = DataDb::open(&path).expect("the database is opened again");
        db.apply_schema().expect("the schema applies a third time");
    }

    /// The same message is stored ONCE (the database enforces it).
    #[test]
    fn the_same_message_is_stored_once() {
        let (db, _) = temp_db("dedup");
        let id = db
            .insert_conversation(&conversation())
            .expect("the conversation is stored");
        let message = NewMessage {
            role: "user".to_string(),
            ts: 1_700_000_001,
            text: "the same text".to_string(),
            ..Default::default()
        };
        assert!(db
            .insert_message(id, 0, &message)
            .expect("the message is stored"));
        assert!(!db
            .insert_message(id, 0, &message)
            .expect("the message is stored again"));
        let rows: i64 = db
            .connection()
            .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
            .expect("the rows are counted");
        assert_eq!(rows, 1);
    }

    /// The index removes the diacritics: a query without accents finds the
    /// text written with them.
    #[test]
    fn the_search_ignores_the_accents() {
        let (db, _) = temp_db("accents");
        let id = db
            .insert_conversation(&conversation())
            .expect("the conversation is stored");
        let texto = "a text with naïve ideas and a façade";
        db.insert_message(
            id,
            0,
            &NewMessage {
                role: "user".to_string(),
                ts: 1_700_000_002,
                text: texto.to_string(),
                ..Default::default()
            },
        )
        .expect("the message is stored");
        let message_id: i64 = db
            .connection()
            .query_row(
                "SELECT id FROM messages WHERE conversation_id = ?1",
                params![id],
                |r| r.get(0),
            )
            .expect("the message is there");
        db.chunk_conversation(
            id,
            &[ChunkMessage {
                id: message_id,
                role: "user".to_string(),
                text: texto.to_string(),
            }],
        )
        .expect("the chunks are built");
        assert_eq!(
            db.search_fts("naive", None).expect("the search runs").len(),
            1
        );
        assert_eq!(
            db.search_fts("facade", None)
                .expect("the search runs")
                .len(),
            1
        );
    }

    /// The compression round-trips.
    #[test]
    fn the_compression_round_trips() {
        let texto = "a text that repeats itself. ".repeat(100);
        let packed = compress(texto.as_bytes(), 3).expect("the text is compressed");
        assert!(packed.len() < texto.len());
        let back = decompress(&packed, texto.len()).expect("the text is decompressed");
        assert_eq!(String::from_utf8(back).expect("the text is UTF-8"), texto);
    }

    /// The same bytes are ONE blob.
    #[test]
    fn the_same_bytes_are_one_blob() {
        let (db, _) = temp_db("blobs");
        let data = vec![9u8; 4096];
        let blob = NewBlob {
            data: data.clone(),
            mime: "image/png".to_string(),
            kind: "image".to_string(),
            encrypted: false,
            duration_ms: 0,
            transcription: String::new(),
            transcription_lang: String::new(),
        };
        let primero = db.insert_blob(&blob).expect("the attachment is stored");
        let segundo = db
            .insert_blob(&blob)
            .expect("the attachment is stored again");
        assert_eq!(primero, segundo);
        assert_eq!(db.read_blob(primero).expect("the blob is read"), data);
    }

    /// The attachment carries its duration and its transcription, and the
    /// range read returns ONLY the bytes that were asked for.
    #[test]
    fn the_attachment_is_served_by_ranges() {
        let (db, _) = temp_db("range");
        let data: Vec<u8> = (0..600_000u32).map(|i| (i % 251) as u8).collect();
        let id = db
            .insert_blob(&NewBlob {
                data: data.clone(),
                mime: "audio/ogg".to_string(),
                kind: "audio".to_string(),
                encrypted: false,
                duration_ms: 12_345,
                transcription: "the words of the recording".to_string(),
                transcription_lang: "en".to_string(),
            })
            .expect("the attachment is stored");
        // The WHOLE blob (the range of length zero).
        assert_eq!(
            db.read_blob_range(id, 0, 0).expect("the blob is read"),
            data
        );
        // A range inside one piece.
        assert_eq!(
            db.read_blob_range(id, 10, 20).expect("the range is read"),
            &data[10..30]
        );
        // A range that crosses the border of two pieces.
        assert_eq!(
            db.read_blob_range(id, 262_000, 400)
                .expect("the range is read"),
            &data[262_000..262_400]
        );
        // A range that goes past the end is clamped.
        assert_eq!(
            db.read_blob_range(id, data.len() - 10, 100)
                .expect("the range is read"),
            &data[data.len() - 10..]
        );
        // The metadata that the route needs.
        let info = db
            .blob_info(id)
            .expect("the info is read")
            .expect("the blob is there");
        assert_eq!(info.kind, "audio");
        assert_eq!(info.mime, "audio/ogg");
        assert_eq!(info.bytes, data.len() as u64);
        assert_eq!(info.duration_ms, 12_345);
        assert_eq!(info.transcription, "the words of the recording");
        assert_eq!(info.transcription_lang, "en");
        assert_eq!(
            info.sha256.len(),
            64,
            "the address is a hexadecimal SHA-256"
        );
    }

    /// The `Range` header is understood as the HTTP says it.
    #[test]
    fn the_range_header_is_understood() {
        assert_eq!(
            parse_range("bytes=0-499", 1000),
            RangeSpec::Single { start: 0, end: 499 }
        );
        assert_eq!(
            parse_range("bytes=500-", 1000),
            RangeSpec::Single {
                start: 500,
                end: 999
            }
        );
        assert_eq!(
            parse_range("bytes=-200", 1000),
            RangeSpec::Single {
                start: 800,
                end: 999
            }
        );
        // A range that goes past the end is clamped.
        assert_eq!(
            parse_range("bytes=900-5000", 1000),
            RangeSpec::Single {
                start: 900,
                end: 999
            }
        );
        // A range that starts after the end cannot be served.
        assert_eq!(
            parse_range("bytes=2000-3000", 1000),
            RangeSpec::Unsatisfiable
        );
        // A header that is not a range serves the whole blob.
        assert_eq!(parse_range("nonsense", 1000), RangeSpec::Whole);
        assert_eq!(parse_range("bytes=0-1,5-6", 1000), RangeSpec::Whole);
        assert_eq!(parse_range("bytes=500-100", 1000), RangeSpec::Whole);
    }

    /// The answer of the route follows the range: 200 for the whole blob,
    /// 206 for a range and 416 for a range that cannot be served.
    #[test]
    fn the_answer_of_the_route_follows_the_range() {
        let (db, _) = temp_db("response");
        let data: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        let id = db
            .insert_blob(&NewBlob {
                data: data.clone(),
                mime: "audio/ogg".to_string(),
                kind: "audio".to_string(),
                encrypted: false,
                duration_ms: 1000,
                transcription: String::new(),
                transcription_lang: String::new(),
            })
            .expect("the attachment is stored");
        match db.blob_response(id, None).expect("the answer is built") {
            BlobResponse::Full {
                mime,
                data: body,
                total,
            } => {
                assert_eq!(mime, "audio/ogg");
                assert_eq!(total, 1000);
                assert_eq!(body, data);
            }
            _ => assert!(false, "without a range the answer is the whole blob"),
        }
        match db
            .blob_response(id, Some("bytes=10-19"))
            .expect("the answer is built")
        {
            BlobResponse::Partial {
                mime,
                data: body,
                offset,
                last,
                total,
            } => {
                assert_eq!(mime, "audio/ogg");
                assert_eq!(offset, 10);
                assert_eq!(last, 19);
                assert_eq!(total, 1000);
                assert_eq!(body, &data[10..20]);
            }
            _ => assert!(false, "with a range the answer is the range"),
        }
        match db
            .blob_response(id, Some("bytes=5000-6000"))
            .expect("the answer is built")
        {
            BlobResponse::Unsatisfiable { total } => assert_eq!(total, 1000),
            _ => assert!(false, "a range that cannot be served is 416"),
        }
    }

    /// The transcription is written AFTER the audio is stored (the ASR runs
    /// later, and the audio is already in the database).
    #[test]
    fn the_transcription_is_written_after_the_audio() {
        let (db, _) = temp_db("transcription");
        let id = db
            .insert_blob(&NewBlob {
                data: vec![1u8; 128],
                mime: "audio/ogg".to_string(),
                kind: "audio".to_string(),
                encrypted: false,
                duration_ms: 0,
                transcription: String::new(),
                transcription_lang: String::new(),
            })
            .expect("the attachment is stored");
        db.set_blob_duration(id, 999)
            .expect("the duration is written");
        db.set_blob_transcription(id, "the words", "en")
            .expect("the transcription is written");
        let info = db
            .blob_info(id)
            .expect("the info is read")
            .expect("the blob is there");
        assert_eq!(info.duration_ms, 999);
        assert_eq!(info.transcription, "the words");
        assert_eq!(info.transcription_lang, "en");
    }
}
