//! MegaDaemon v13.5 — **CHAT** sync engine (WhatsApp,
//! Telegram, Signal, Discord) and expansion of the agentic SaaS
//! catalog (Grok).
//!
//! What this adds on top of [`crate::sync`] (which already syncs ChatGPT, Claude,
//! Gemini, DeepSeek, Kimi, Perplexity, Mistral, Copilot, and Poe):
//!
//! 1. **Adapters per service**, each with its **actual data source**,
//! your **measured schema** and your declared **access level**.  There is not a
//! generic extractor that "guesses": each service tells where it gets the
//! data and how far it can go.
//! 2. **Unified model** for conversation/message, with `origin`
//!    (`local_db` | `web_api` | `export` | `notificaciones`) and **access
//!    level** (`completo` | `metadatos` | `cifrado_no_descifrado`). The web UI
//!    and MCP can distinguish a REAL message from a notification or an
//!    encrypted gap: a nonexistent "message" is never shown.
//! 3. **Idempotent merge** by `service::conversation_id::message_id` (at
//!    the **message** level, not conversation) and **incremental**: each
//!    service saves its cursor and only pulls new messages.
//! 4. **Without inventing data**: If WhatsApp or Signal are encrypted with
//!    SQLCipher, status is `cifrado_no_descifrado` and the message list
//! remains EMPTY.  There is no attempt to break Signal or WhatsApp encryption.
//!
//! Relationship with the rest of the repo:
//!
//! * `crate::sync` → AI app sync engine (local + web). This module
//!   **consumes it** (does not duplicate it): for AI services it calls
//!   `sync::run_sync` / `sync_web::web_pull` and converts its output to the
//!   unified model. Grok is the only **new** AI service, so it has its own
//!   web connector (same pattern as `sync_web.rs`: device `curl` + cookies).
//!
//! * `crate::messaging` → you already know how to read Telegram and WhatsApp.  This module
//!   **reuses** its schema detection, blob decoder, and notifications
//!   parser, adding the incremental cursor and unified model.
//!
//! * `crate::sync_web` → device `curl` (Cloudflare rejects the
//!   Rust's TLS fingerprint) and base64 decoder. Also reused.
//!
//! Harness rules:
//!
//! * Pure Rust, English identifiers, English comments.
//! * No network in tests: all fixtures are local (temporary SQLite,
//!   JSON, and `dumpsys` dumps).
//! * No secret in the repo: the Discord token lives in a file `0600`
//!   inside `state_dir`.

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

// ========================================================================= //
// 1. Unified model
// ========================================================================= //

/// Where the data comes from.
///
/// - `local_db`: app's private database on the device.
/// - `web_api`: service API (user session token/cookie).
/// - `export`: official service export.
/// - `notificaciones`: system notification layer (the only part readable
///   without decrypting anything).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    #[serde(rename = "local_db")]
    LocalDb,
    #[serde(rename = "web_api")]
    WebApi,
    #[serde(rename = "export")]
    Export,
    #[serde(rename = "notificaciones")]
    Notifications,
}

impl Default for Origin {
    fn default() -> Self {
        Origin::LocalDb
    }
}

impl Origin {
    /// Stable name (same in the JSON and in the documentation).
    pub fn as_str(&self) -> &'static str {
        match self {
            Origin::LocalDb => "local_db",
            Origin::WebApi => "web_api",
            Origin::Export => "export",
            Origin::Notifications => "notificaciones",
        }
    }

    /// Parses the stable name (`None` if not one of the four).
    pub fn parse(s: &str) -> Option<Origin> {
        match s {
            "local_db" => Some(Origin::LocalDb),
            "web_api" => Some(Origin::WebApi),
            "export" => Some(Origin::Export),
            "notificaciones" => Some(Origin::Notifications),
            _ => None,
        }
    }
}

/// How much of the actual content could be read.
///
/// Order matters (`Ord`): `max()` is used when merging, so a conversation
/// upgrading from `metadatos` to `completo` **rises** in level, while one
/// already at `completo` is never downgraded by a partial pull.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AccessLevel {
    /// The store is encrypted and has not been decrypted (WhatsApp, Signal).
    #[serde(rename = "cifrado_no_descifrado")]
    CifradoNoDescifrado,
    /// Only metadata could be read (contacts, chats, conversation list,
    /// notifications).
    #[serde(rename = "metadatos")]
    Metadatos,
    /// Complete conversation (all messages).
    #[serde(rename = "completo")]
    Completo,
}

impl Default for AccessLevel {
    fn default() -> Self {
        AccessLevel::Metadatos
    }
}

impl AccessLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            AccessLevel::CifradoNoDescifrado => "cifrado_no_descifrado",
            AccessLevel::Metadatos => "metadatos",
            AccessLevel::Completo => "completo",
        }
    }

    pub fn parse(s: &str) -> Option<AccessLevel> {
        match s {
            "cifrado_no_descifrado" => Some(AccessLevel::CifradoNoDescifrado),
            "metadatos" => Some(AccessLevel::Metadatos),
            "completo" => Some(AccessLevel::Completo),
            _ => None,
        }
    }
}

/// A message within a conversation.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChatMessage {
    /// Stable identifier of the message **within the conversation**.
    ///
    /// Third part of the merge key (`service::conversation_id::message_id`).
    /// If the source schema lacks an ID, a deterministic one is synthesized
    /// from `(ts, author, text)` so re-syncing never duplicates messages.
    ///
    #[serde(default)]
    pub id: String,
    /// Seconds since epoch (UTC).  `0` if the origin does not give it.
    #[serde(default)]
    pub ts: i64,
    /// Who wrote: `"user"`, `"peer"` or real name if known.
    #[serde(default)]
    pub author: String,
    /// Literal text (never invented).
    #[serde(default)]
    pub text: String,
    /// Entry kind: `texto`, `notificacion`, `sistema`, `adjunto`, `imagen`.
    ///
    #[serde(default)]
    pub kind: String,
    /// `false` = **NOT VERIFIED**: content is not from the actual schema
    /// of the service (e.g. a placeholder while the
    /// scheme).  An unverified message is NEVER counted as a message.
    #[serde(default = "verified_default")]
    pub verified: bool,
}

fn verified_default() -> bool {
    true
}

/// A normalized conversation (the same scheme for all services).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Conversation {
    /// Service (`whatsapp`, `telegram`, `signal`, `discord`, `grok`, ...).
    pub service: String,
    /// Conversation identifier **within the service**.
    pub conversation_id: String,
    /// The account the conversation belongs to.
    ///
    /// MEASURED (2026-12-04, the boss): there can be several accounts of
    /// every service and two conversations of different accounts are NOT the
    /// same conversation.  The account is the id `service::kind::hash` (the
    /// hash of the identifier of the account: the value in clear is never
    /// stored).
    #[serde(default)]
    pub account: String,
    /// Human-readable title (chat name, channel name, ...).
    #[serde(default)]
    pub title: String,
    /// Messages (sorted by `(ts, id)`).
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    /// Where the data came from.
    pub origin: Origin,
    /// How much could be read.
    pub access: AccessLevel,
    /// Last known activity (epoch).
    #[serde(default)]
    pub updated_at: i64,
    /// Exact path or endpoint from which everything came.
    #[serde(default)]
    pub source: String,
    /// Explanation (why access is not complete, what is missing, ...).
    #[serde(default)]
    pub note: String,
}

impl Conversation {
    /// Storage key for the conversation.
    pub fn key(&self) -> String {
        conversation_key_of(&self.service, &self.account, &self.conversation_id)
    }

    /// Count of **verified** messages (unverified ones do not count).
    pub fn verified_messages(&self) -> usize {
        self.messages.iter().filter(|m| m.verified).count()
    }
}

/// Incremental cursor for a service.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cursor {
    /// Service it belongs to.
    #[serde(default)]
    pub service: String,
    /// `ts` of the last consumed message.
    #[serde(default)]
    pub last_ts: i64,
    /// ID of the last consumed message (tie-breaker for equal `ts`).
    #[serde(default)]
    pub last_id: String,
    /// Epoch of the last cursor update.
    #[serde(default)]
    pub updated_at: i64,
    /// Source fingerprint (e.g. `size:mtime` of an export).
    #[serde(default)]
    pub fingerprint: String,
}

/// Idempotent key for a conversation.
pub fn conversation_key(service: &str, conversation_id: &str) -> String {
    format!("{}::{}", service, conversation_id)
}

/// The idempotent key of a conversation **with its account**.
///
/// MEASURED (2026-12-04, the boss): "there can be several accounts of every
/// service and without that the store is chaos".  The key is
/// `service::account::id`: a conversation without an account (imported
/// before the accounts existed) keeps the key it always had.
pub fn conversation_key_of(service: &str, account: &str, conversation_id: &str) -> String {
    if account.trim().is_empty() {
        conversation_key(service, conversation_id)
    } else {
        format!("{}::{}::{}", service, account, conversation_id)
    }
}

/// Idempotent key for a message.
pub fn message_key(service: &str, conversation_id: &str, message_id: &str) -> String {
    format!("{}::{}::{}", service, conversation_id, message_id)
}

// ========================================================================= //
// 2. Service catalog
// ========================================================================= //

/// How data is fetched for each service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceKind {
    /// Local device database (with root).
    LocalDb,
    /// System notification layer.
    Notifications,
    /// Service API with the user session.
    WebApi,
    /// Official export (file on disk).
    Export,
    /// Existing AI sync engine (`crate::sync`), local path.
    AiLocal,
    /// Existing AI sync engine (`crate::sync_web`), web path.
    AiWeb,
}

/// Service file: where the data comes from, with what scheme, up to
/// where to go and what is missing.
#[derive(Clone, Copy, Debug)]
pub struct ServiceSpec {
    /// Service identifier.
    pub service: &'static str,
    /// Name for the UI.
    pub label: &'static str,
    /// Access path.
    pub kind: ServiceKind,
    /// Data origin.
    pub origin: Origin,
    /// **Maximum** access level achievable with what is measured today.
    pub access: AccessLevel,
    /// Where is the data (exact route on the mobile or endpoint).
    pub data_source: &'static str,
    /// Actual measured schema (tables/columns or JSON form).
    pub schema: &'static str,
    /// How it is accessed.
    pub route: &'static str,
    /// What is missing to reach the full level.
    pub missing: &'static str,
    /// EXACT measurement commands on your mobile.
    pub measure: &'static [&'static str],
}

/// Service catalog.
///
/// AI services already in `crate::sync` are **not duplicated**: only their
/// spec and level are declared here, and pulling delegates to
/// `sync::run_sync` / `sync_web::web_pull`. Grok is the only addition.
pub fn catalog() -> &'static [ServiceSpec] {
    &[
        // ------------------------------------------------------------- chat --
        ServiceSpec {
            service: "whatsapp",
            label: "WhatsApp",
            kind: ServiceKind::LocalDb,
            origin: Origin::LocalDb,
            access: AccessLevel::Metadatos,
            data_source: "/data/data/com.whatsapp/databases/msgstore.db (+ .crypt15) y \
                          /data/data/com.whatsapp/databases/wa.db",
            schema: "msgstore.db: SQLCipher (cabecera no-SQLite) -> NO legible. \
                     wa.db: tabla de contactos (jid, display_name) y de chats \
                     (jid, unread_count, message_count, last_message_time)",
            route: "root (su -mm -c) + dumpsys notification --noredact",
            missing: "el texto de los mensajes: la clave AES vive en el \
                      AndroidKeyStore y no es exportable; hace falta hook \
                      in-process (Frida) o la exportación oficial. NO se \
                      intenta descifrar.",
            measure: &[
                "su -mm -c 'ls -l /data/data/com.whatsapp/databases/'",
                "su -mm -c 'head -c 16 /data/data/com.whatsapp/databases/msgstore.db | xxd'",
                "su -mm -c 'head -c 16 /data/data/com.whatsapp/databases/wa.db | xxd'",
                "su -mm -c 'dumpsys notification --noredact | grep -A3 com.whatsapp'",
            ],
        },
        ServiceSpec {
            service: "whatsapp_business",
            label: "WhatsApp Business",
            kind: ServiceKind::LocalDb,
            origin: Origin::LocalDb,
            access: AccessLevel::Metadatos,
            data_source: "/data/data/com.whatsapp.w4b/databases/{msgstore.db,wa.db}",
            schema: "igual que WhatsApp (mismo motor, otro paquete)",
            route: "root + dumpsys notification --noredact",
            missing: "mismo límite de cifrado que WhatsApp",
            measure: &[
                "su -mm -c 'ls -l /data/data/com.whatsapp.w4b/databases/'",
                "su -mm -c 'dumpsys notification --noredact | grep -A3 com.whatsapp.w4b'",
            ],
        },
        ServiceSpec {
            service: "telegram",
            label: "Telegram",
            kind: ServiceKind::LocalDb,
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            data_source: "/data/data/org.telegram.messenger/databases/*.db",
            schema: "SQLite SIN cifrar: messages(uid, chat_id, from_id, date, \
                     message), chats/dialogs, users, info",
            route: "root: se copia la BD (con -wal/-shm) a un snapshot y se \
                    lee con SQLite",
            missing: "nada para el texto; sólo el formato de `message` cambia \
                      entre versiones (se detecta por columnas)",
            measure: &[
                "su -mm -c 'ls -l /data/data/org.telegram.messenger/databases/'",
                "su -mm -c 'cp /data/data/org.telegram.messenger/databases/*.db /data/local/tmp/'",
                "sqlite3 /data/local/tmp/msgstore.db '.tables'",
                "sqlite3 /data/local/tmp/msgstore.db 'PRAGMA table_info(messages)'",
                "sqlite3 /data/local/tmp/msgstore.db 'PRAGMA table_info(chats)'",
            ],
        },
        ServiceSpec {
            service: "signal",
            label: "Signal",
            kind: ServiceKind::Notifications,
            origin: Origin::Notifications,
            access: AccessLevel::CifradoNoDescifrado,
            data_source: "/data/data/org.thoughtcrime.securesms/app_database/*.db \
                          (SQLCipher) + dumpsys notification --noredact",
            schema: "signal.db va cifrado con SQLCipher (cabecera no-SQLite): \
                     la lista de tablas NO es legible. Lo legible es la capa \
                     de notificaciones (pkg, android.title, android.text)",
            route: "root + dumpsys notification --noredact",
            missing: "TODO el contenido de los mensajes. NO se intenta romper \
 Signal encryption: the key is tied to the device.",
            measure: &[
                "su -mm -c 'ls -l /data/data/org.thoughtcrime.securesms/app_database/'",
                "su -mm -c 'head -c 16 /data/data/org.thoughtcrime.securesms/app_database/signal.db | xxd'",
                "su -mm -c 'dumpsys notification --noredact | grep -A3 org.thoughtcrime.securesms'",
            ],
        },
        ServiceSpec {
            service: "discord",
            label: "Discord",
            kind: ServiceKind::WebApi,
            origin: Origin::WebApi,
            access: AccessLevel::Completo,
 data_source: "Official API with user token \
                          (discord.com/api/v9) o exportación oficial (messages.json)",
            schema: "API: {channels:[{id,name,type,guild:{name}}]} y \
                     {messages:[{id,timestamp,content,author:{name,username}}]}. \
                     Export: {\"channels\":[{\"id\",\"name\",\"messages\":[...]}]} \
                     (mismo formato de mensaje)",
            route: "curl del dispositivo con cabecera Authorization (token en \
 file 0600) or ingest messages.json from the export",
 missing: "the token: you have to paste it once (it is never saved in \
 the repo). Without token, only the official export remains.",
            measure: &[
                "su -mm -c 'ls -l /data/data/com.discord/app_localstorage/leveldb'",
                "su -mm -c 'curl -s -H \"Authorization: <TOKEN>\" https://discord.com/api/v9/users/@me/channels | head -c 400'",
                "su -mm -c 'find /sdcard -name messages.json 2>/dev/null'",
            ],
        },
        ServiceSpec {
            service: "grok",
            label: "Grok (xAI)",
            kind: ServiceKind::WebApi,
            origin: Origin::WebApi,
            access: AccessLevel::Completo,
 data_source: "Grok website: browser/app session (cookies) or \
                          exportación oficial",
            schema: "NO VERIFICADO: los endpoints internos de grok.com hay \
 You have to measure them on your mobile (see `measure`). The API\
 xAI's public address is https://api.x.ai/ but it does NOT give the \
                     historial de chat.",
 route: "curl device with session cookies\
                    (hook de Frida `assets/frida_chrome_cookies.js` o la \
                    exportación oficial)",
            missing: "el paquete Android verificado es `ai.x.grok` \
 (previous id: `com.x.ai`); the app's local history \
 is not mapped yet",
            measure: &[
                "su -mm -c 'pm list packages | grep -i grok'",
                "su -mm -c 'ls -l /data/data/ai.x.grok/app_webview/Default/'",
                "su -mm -c 'dumpsys activity activities | grep -i grok'",
                "su -mm -c 'curl -s -o /dev/null -w \"%{http_code}\" https://grok.com/'",
            ],
        },
        // ---------------------------------------------------------- AI apps --
        ServiceSpec {
            service: "chatgpt",
            label: "ChatGPT",
            kind: ServiceKind::AiLocal,
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            data_source: "/data/data/com.openai.chatgpt/files/sessions/*/default/databases/*_conversations.db",
            schema: "DBMessageChunk.chunk.content.content (medido)",
            route: "crate::sync::run_sync (extractor Python embebido)",
 missing: "nothing (already resolved); Grok is the one added",
            measure: &["su -mm -c 'ls /data/data/com.openai.chatgpt/files/sessions/*/default/databases/'"],
        },
        ServiceSpec {
            service: "claude",
            label: "Claude",
            kind: ServiceKind::AiLocal,
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            data_source: "/data/data/com.anthropic.claude/databases/*conversation_snapshots*.db",
            schema: "snapshot_messages.body (JSON con blocks[].content.block.text/thinking) (medido)",
            route: "crate::sync::run_sync",
            missing: "nada",
            measure: &["su -mm -c 'ls /data/data/com.anthropic.claude/databases/'"],
        },
        ServiceSpec {
            service: "gemini",
            label: "Gemini",
            kind: ServiceKind::AiWeb,
            origin: Origin::WebApi,
            access: AccessLevel::Metadatos,
            data_source: "servidor (la app Android NO guarda historial local)",
            schema: "NO hay store local: la app no persiste el chat. Sólo la \
                     web (gemini.google.com) y la exportación de Takeout",
            route: "crate::sync_web::web_pull (necesita la cookie __Secure-1PSID \
                    de la cuenta real)",
            missing: "la cookie de la cuenta real (la sesión cosechada es de \
                      invitado)",
            measure: &["su -mm -c 'ls /data/data/com.google.android.apps.bard/databases/'"],
        },
        ServiceSpec {
            service: "deepseek",
            label: "DeepSeek",
            kind: ServiceKind::AiLocal,
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            data_source: "/data/data/com.deepseek.chat/databases/deepseek_chat_*.db",
            schema: "chat_session_list + chat_session_messages_<id> (medido)",
            route: "crate::sync::run_sync",
            missing: "nada",
            measure: &["su -mm -c 'ls /data/data/com.deepseek.chat/databases/'"],
        },
        ServiceSpec {
            service: "kimi",
            label: "Kimi",
            kind: ServiceKind::AiLocal,
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            data_source: "/data/data/com.moonshot.kimichat/databases/kimi_*_chat.db",
            schema: "DBChatMessage.extra.blocks[].text / .think (medido)",
            route: "crate::sync::run_sync",
            missing: "nada",
            measure: &["su -mm -c 'ls /data/data/com.moonshot.kimichat/databases/'"],
        },
        ServiceSpec {
            service: "mistral",
            label: "Mistral",
            kind: ServiceKind::AiLocal,
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            data_source: "/data/data/ai.mistral.chat/databases/*.db",
            schema: "genérico (el extractor busca tablas con estructura de \
                     conversación; esquema exacto NO medido)",
            route: "crate::sync::run_sync",
            missing: "el esquema exacto de la app (NO VERIFICADO: hay que \
                      medirlo)",
            measure: &["su -mm -c 'ls /data/data/ai.mistral.chat/databases/'"],
        },
        ServiceSpec {
            service: "perplexity",
            label: "Perplexity",
            kind: ServiceKind::AiLocal,
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            data_source: "/data/data/ai.perplexity.app.android/databases/*.db",
            schema: "genérico (esquema exacto NO medido)",
            route: "crate::sync::run_sync",
            missing: "el esquema exacto de la app (NO VERIFICADO)",
            measure: &["su -mm -c 'ls /data/data/ai.perplexity.app.android/databases/'"],
        },
        ServiceSpec {
            service: "copilot",
            label: "Copilot",
            kind: ServiceKind::AiLocal,
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            data_source: "/data/data/com.microsoft.copilot/databases/*.db",
            schema: "genérico (esquema exacto NO medido)",
            route: "crate::sync::run_sync",
            missing: "el esquema exacto de la app (NO VERIFICADO)",
            measure: &["su -mm -c 'ls /data/data/com.microsoft.copilot/databases/'"],
        },
        ServiceSpec {
            service: "poe",
            label: "Poe",
            kind: ServiceKind::AiLocal,
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            data_source: "/data/data/com.poe.android/databases/*.db",
            schema: "genérico (esquema exacto NO medido)",
            route: "crate::sync::run_sync",
            missing: "el esquema exacto de la app (NO VERIFICADO)",
            measure: &["su -mm -c 'ls /data/data/com.poe.android/databases/'"],
        },
    ]
}

/// File of a service by name.
pub fn spec(service: &str) -> Option<&'static ServiceSpec> {
    catalog().iter().find(|s| s.service == service)
}

/// Names of all the services in the catalog.
pub fn service_names() -> Vec<&'static str> {
    catalog().iter().map(|s| s.service).collect()
}

// ========================================================================= //
// 3. Store, cursors, and merge
// ========================================================================= //

/// Chat store directory (independent of `sync.rs`).
pub fn store_dir() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("sync_chats")
}

/// Cursors file.
pub fn cursor_path() -> PathBuf {
    store_dir().join("cursors.json")
}

/// Discord token file (0600, NEVER in the repo).
pub fn discord_token_path() -> PathBuf {
    store_dir().join("discord_token")
}

fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Loads the store (key `service::conversation_id` → conversation).
pub fn load_store() -> BTreeMap<String, Conversation> {
    let mut map: BTreeMap<String, Conversation> = BTreeMap::new();
    let dir = store_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return map;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("ndjson") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(c) = serde_json::from_str::<Conversation>(line) else {
                continue;
            };
            if c.service.is_empty() || c.conversation_id.is_empty() {
                continue;
            }
            map.insert(c.key(), c);
        }
    }
    map
}

/// Saves the store (one NDJSON per service).
pub fn save_store(store: &BTreeMap<String, Conversation>) -> Result<(), String> {
    let dir = store_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir {:?}: {}", dir, e))?;
    let mut by_service: BTreeMap<String, Vec<&Conversation>> = BTreeMap::new();
    for c in store.values() {
        by_service.entry(c.service.clone()).or_default().push(c);
    }
    for (svc, list) in by_service {
        let mut buf = String::new();
        for c in list {
            buf.push_str(&serde_json::to_string(c).unwrap_or_default());
            buf.push('\n');
        }
        let path = dir.join(format!("{}.ndjson", svc));
        let tmp = dir.join(format!(".{}.tmp", svc));
        fs::write(&tmp, buf.as_bytes()).map_err(|e| format!("write {:?}: {}", tmp, e))?;
        fs::rename(&tmp, &path).map_err(|e| format!("rename: {}", e))?;
    }
    Ok(())
}

/// Merge an incoming conversation with one already in the store.
///
/// **Message-level** idempotency: key is `service::conversation_id::message_id`.
/// A repeated message is counted once; newer text replaces older text
/// (same key).
pub fn merge_conversation(existing: Option<Conversation>, incoming: Conversation) -> Conversation {
    let Some(mut prev) = existing else {
        let mut c = incoming;
        sort_messages(&mut c.messages);
        return c;
    };

    // MEASURED (2026-12-04, the boss): the merge NEVER loses the account:
    // the one that arrives wins and, when it has none, the one that was
    // there is kept.
    if !incoming.account.trim().is_empty() {
        prev.account = incoming.account.clone();
    }

    // Messages are indexed by id (idempotent key).
    let mut index: BTreeMap<String, ChatMessage> = BTreeMap::new();
    for m in prev.messages.drain(..) {
        index.insert(m.id.clone(), m);
    }
    for m in incoming.messages.into_iter() {
        index.insert(m.id.clone(), m);
    }
    let mut messages: Vec<ChatMessage> = index.into_values().collect();
    sort_messages(&mut messages);

    // The title wins if the new one does not come empty.
    if !incoming.title.trim().is_empty() {
        prev.title = incoming.title;
    }
    // The access level only goes up (and the origin is recalculated with it).
    if incoming.access > prev.access {
        prev.access = incoming.access;
        prev.origin = incoming.origin;
    }
    if !incoming.source.trim().is_empty() {
        prev.source = incoming.source;
    }
    if !incoming.note.trim().is_empty() {
        prev.note = incoming.note;
    }
    prev.updated_at = prev.updated_at.max(incoming.updated_at);
    prev.messages = messages;
    prev
}

/// Sorts messages by `(ts, id)`.
fn sort_messages(msgs: &mut [ChatMessage]) {
    msgs.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.id.cmp(&b.id)));
}

/// Result of a merge.
#[derive(Clone, Copy, Debug, Default)]
pub struct MergeStats {
    /// New conversations.
    pub added: usize,
    /// Existing conversations updated.
    pub updated: usize,
    /// New messages (IDs not previously present).
    pub new_messages: usize,
    /// Repeated messages (idempotency).
    pub repeated_messages: usize,
}

/// Merge a batch of conversations into the store.
pub fn merge_all(
    store: &mut BTreeMap<String, Conversation>,
    incoming: Vec<Conversation>,
) -> MergeStats {
    let mut stats = MergeStats::default();
    for conv in incoming {
        let key = conv.key();
        let prev = store.get(&key);
        let before: Vec<String> = prev
            .map(|p| p.messages.iter().map(|m| m.id.clone()).collect())
            .unwrap_or_default();
        let merged = merge_conversation(prev.cloned(), conv);
        for m in &merged.messages {
            if before.contains(&m.id) {
                stats.repeated_messages += 1;
            } else {
                stats.new_messages += 1;
            }
        }
        if prev.is_some() {
            stats.updated += 1;
        } else {
            stats.added += 1;
        }
        store.insert(key, merged);
    }
    stats
}

/// Load cursors per service.
pub fn load_cursors() -> BTreeMap<String, Cursor> {
    let mut map = BTreeMap::new();
    let Ok(text) = fs::read_to_string(cursor_path()) else {
        return map;
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return map;
    };
    if let Some(obj) = v.as_object() {
        for (svc, cur) in obj {
            if let Ok(c) = serde_json::from_value::<Cursor>(cur.clone()) {
                map.insert(svc.clone(), c);
            }
        }
    }
    map
}

/// Cursor of a service (empty if none).
pub fn cursor_for(service: &str) -> Cursor {
    load_cursors()
        .get(service)
        .cloned()
        .unwrap_or_else(|| Cursor {
            service: service.to_string(),
            ..Default::default()
        })
}

/// Save a cursor.
pub fn save_cursor(cursor: &Cursor) -> Result<(), String> {
    let mut cursors = load_cursors();
    cursors.insert(cursor.service.clone(), cursor.clone());
    let dir = store_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir {:?}: {}", dir, e))?;
    let path = cursor_path();
    let tmp = dir.join(".cursors.tmp");
    fs::write(
        &tmp,
        serde_json::to_string_pretty(&cursors).unwrap_or_default(),
    )
    .map_err(|e| format!("write {:?}: {}", tmp, e))?;
    fs::rename(&tmp, &path).map_err(|e| format!("rename: {}", e))?;
    Ok(())
}

/// Is a message newer than the cursor? (incremental)
pub fn is_newer_than_cursor(ts: i64, id: &str, cursor: &Cursor) -> bool {
    if cursor.last_ts == 0 && cursor.last_id.is_empty() {
        return true;
    }
    if ts > cursor.last_ts {
        return true;
    }
    ts == cursor.last_ts && id > cursor.last_id.as_str()
}

/// Calculates the cursor that corresponds to a batch of messages.
pub fn advance_cursor(service: &str, cursor: &Cursor, messages: &[ChatMessage]) -> Cursor {
    let mut next = cursor.clone();
    next.service = service.to_string();
    for m in messages {
        if m.ts > next.last_ts || (m.ts == next.last_ts && m.id > next.last_id) {
            next.last_ts = m.ts;
            next.last_id = m.id.clone();
        }
    }
    next.updated_at = now_epoch();
    next
}

/// Short deterministic hash (for synthesized message IDs).
pub fn short_hash(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    let d = h.finalize();
    d.iter().take(6).map(|b| format!("{:02x}", b)).collect()
}

/// Deterministic id for a message without its own id.
pub fn synthetic_message_id(ts: i64, author: &str, text: &str) -> String {
    format!("{}-{}-{}", ts, short_hash(author), short_hash(text))
}

// ========================================================================= //
// 4. Database classification (honest encryption reporting)
// ========================================================================= //

/// State of a database file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbState {
    /// Plaintext SQLite: readable.
    Plain,
    /// Encrypted (SQLCipher) or corrupt: **cannot** be read.
    Encrypted,
    /// Empty file.
    Empty,
}

/// Classifies a DB file by its header.
///
/// Plaintext SQLite starts with `SQLite format 3\0`. A SQLCipher-encrypted
/// file does **not** have that header: this is the exact case of
/// `msgstore.db` (WhatsApp) and `signal.db` (Signal). In that case the
/// honest state is `cifrado_no_descifrado` and **no** messages are invented.
pub fn classify_db(bytes: &[u8]) -> DbState {
    if bytes.is_empty() {
        return DbState::Empty;
    }
    if bytes.starts_with(b"SQLite format 3\0") {
        return DbState::Plain;
    }
    DbState::Encrypted
}

/// Standard explanation of encryption status (no guessing).
pub const ENCRYPTION_REASON: &str = "El almacén está cifrado (SQLCipher): la cabecera del \
    fichero no es SQLite, así que no se puede leer el contenido sin la clave. La clave vive \
    en el AndroidKeyStore y no es exportable, ni siquiera con root. NO se intenta descifrar: \
    el nivel de acceso es `cifrado_no_descifrado` y la lista de mensajes queda vacía.";

/// Result of an adapter.
#[derive(Clone, Debug, Default)]
pub struct AdapterReport {
    /// Service.
    pub service: String,
    /// Data origin.
    pub origin: Origin,
    /// Achieved access level.
    pub access: AccessLevel,
    /// Status: `ok`, `sin_acceso`, `cifrado`, `parcial`, `error`.
    pub status: String,
    /// Conversations found.
    pub conversations: Vec<Conversation>,
    /// Actual detected schema (JSON).
    pub schema: Value,
    /// Notes (what's missing, why you can't do more).
    pub notes: Vec<String>,
    /// Actual errors (as is).
    pub errors: Vec<String>,
    /// Exact source (path/endpoint).
    pub source: String,
    /// Extra REAL service data (contacts, chats, ...).
    pub data: Value,
}

impl AdapterReport {
    /// Honest error report (nothing invented).
    pub fn error(service: &str, msg: &str) -> AdapterReport {
        AdapterReport {
            service: service.to_string(),
            origin: Origin::LocalDb,
            access: AccessLevel::Metadatos,
            status: "error".to_string(),
            conversations: vec![],
            schema: Value::Null,
            notes: vec![],
            errors: vec![msg.to_string()],
            source: String::new(),
            data: Value::Null,
        }
    }

    /// Report without access (no device, no token, ...).
    pub fn sin_acceso(service: &str, origin: Origin, msg: &str) -> AdapterReport {
        AdapterReport {
            service: service.to_string(),
            origin,
            access: AccessLevel::Metadatos,
            status: "sin_acceso".to_string(),
            conversations: vec![],
            schema: Value::Null,
            notes: vec![msg.to_string()],
            errors: vec![],
            source: String::new(),
            data: Value::Null,
        }
    }

    /// Encrypted store report.
    pub fn cifrado(service: &str, origin: Origin, source: &str) -> AdapterReport {
        AdapterReport {
            service: service.to_string(),
            origin,
            access: AccessLevel::CifradoNoDescifrado,
            status: "cifrado".to_string(),
            conversations: vec![],
            schema: json!({ "cifrado": true, "cabecera": "no-SQLite" }),
            notes: vec![ENCRYPTION_REASON.to_string()],
            errors: vec![],
            source: source.to_string(),
            data: Value::Null,
        }
    }

    /// Number of verified messages.
    pub fn messages(&self) -> usize {
        self.conversations
            .iter()
            .map(|c| c.verified_messages())
            .sum()
    }

    /// Convert the report to JSON (the format seen by the website and the MCP).
    pub fn to_value(&self) -> Value {
        json!({
            "service": self.service,
            "origin": self.origin.as_str(),
            "access": self.access.as_str(),
            "status": self.status,
            "source": self.source,
            "conversations": self.conversations.len(),
            "messages": self.messages(),
            "schema": self.schema,
            "notes": self.notes,
            "errors": self.errors,
            "data": self.data,
            "items": self.conversations,
        })
    }
}

// ========================================================================= //
// 5. SQLite and text utilities
// ========================================================================= //

/// Open a DB read-only.
///
/// If the DB is in WAL mode and `-shm` cannot be created, retries in
/// read-write mode (same policy as `crate::messaging`). NOTE: safe only
/// because it **always** opens a local copy (the device DB is copied to
/// a temp file first).
fn open_ro(path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
    match Connection::open_with_flags(path, flags) {
        Ok(c) => Ok(c),
        Err(e) => match Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
            Ok(c) => Ok(c),
            Err(e2) => Err(format!("{} / {}", e, e2)),
        },
    }
}

/// Writes bytes to a temp file and returns its path (to open a DB copied
/// from the device).
///
/// MEASURED (2026-12-04, RE bell fleet): the name bore the
/// hash of the **LENGTH** of the bytes, not their content.  Two bases of
/// different data of the same size and with the same tag shared ONE
/// file: one could read the other's data or step on it (the copy was
/// truncated while the other remained open).
///
/// Now the name carries the hash of the CONTENT and a nonce per run: each
/// copy has its own file.
pub fn temp_db_file(bytes: &[u8], tag: &str) -> Result<PathBuf, String> {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "md_sync_chats_{}_{}_{}.db",
        tag,
        short_hash_bytes(bytes),
        crate::util_fs::nonce()
    ));
    // MEASURED (2026-12-04, batch 1, with its own harness): `fs::write`
    // FOLLOWS symlinks: with a symlink planted in the temp path, the
    // daemon overwrote the victim's file. `create_new` fails if the name
    // already exists (including as a symlink), so the copy never clobbers
    // anything.
    escribe_nuevo(&p, bytes)?;
    Ok(p)
}

/// Writes the bytes to a file that **does not yet exist**.
///
/// MEASURED (2026-12-04): `fs::write` follows symlinks; with a symlink
/// symlink in the temporary, the daemon wrote over the file of the
/// victim.  `create_new` refuses to open the name if it already exists (also
/// if it's a link), so the copy can't step on anything.
fn escribe_nuevo(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut opciones = fs::OpenOptions::new();
    opciones.write(true).create_new(true);
    let mut fichero = opciones
        .open(path)
        .map_err(|e| format!("write {:?}: {}", path, e))?;
    std::io::Write::write_all(&mut fichero, bytes).map_err(|e| format!("write {:?}: {}", path, e))
}

/// The hash of the BYTES (the same 12 hexadecimals as `short_hash`).
/// What identifies the load are the BYTES and not its length: two loads
/// different ones of the same measure cannot share a file.
pub fn short_hash_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let d = h.finalize();
    d.iter().take(6).map(|b| format!("{:02x}", b)).collect()
}

/// Choose the first column that matches (case-insensitive).
fn pick_col(cols: &[String], candidates: &[&str]) -> Option<String> {
    for c in candidates {
        if let Some(found) = cols.iter().find(|x| x.eq_ignore_ascii_case(c)) {
            return Some(found.clone());
        }
    }
    None
}

/// Safe SQL identifier.
fn ident(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    format!("\"{}\"", clean)
}

/// Cell value as text (blobs pass through the cell decoder
/// `messaging`, which knows Telegram's binary format).
fn cell_text(row: &rusqlite::Row<'_>, idx: usize) -> Option<String> {
    use rusqlite::types::ValueRef;
    match row.get_ref(idx) {
        Ok(ValueRef::Null) => None,
        Ok(ValueRef::Integer(i)) => Some(i.to_string()),
        Ok(ValueRef::Real(f)) => Some(f.to_string()),
        Ok(ValueRef::Text(t)) => Some(String::from_utf8_lossy(t).into_owned()),
        Ok(ValueRef::Blob(b)) => crate::messaging::decode_message_blob(b),
        Err(_) => None,
    }
}

/// Cell value as integer.
fn cell_i64(row: &rusqlite::Row<'_>, idx: usize) -> Option<i64> {
    use rusqlite::types::ValueRef;
    match row.get_ref(idx) {
        Ok(ValueRef::Integer(i)) => Some(i),
        Ok(ValueRef::Real(f)) => Some(f as i64),
        Ok(ValueRef::Text(t)) => String::from_utf8_lossy(t).trim().parse().ok(),
        _ => None,
    }
}

/// Converts an ISO-8601 timestamp to epoch (UTC).
///
/// Discord uses `2024-01-02T03:04:05.123+00:00`. No date crate is
/// date in the crate, so the civil `messaging` calculation is used.
pub fn parse_iso8601(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    let minute: i64 = s.get(14..16)?.parse().ok()?;
    let second: i64 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let days = crate::messaging::days_from_civil(year, month, day);
    let mut ts = days * 86_400 + hour * 3600 + minute * 60 + second;
    let tail = &s[19..];
    if let Some(pos) = tail.rfind(|c| c == '+' || c == '-') {
        let off = &tail[pos..];
        if off.len() >= 6 {
            let sign: i64 = if off.starts_with('-') { -1 } else { 1 };
            let hh: i64 = off.get(1..3)?.parse().ok()?;
            let mm: i64 = off.get(4..6)?.parse().ok()?;
            ts -= sign * (hh * 3600 + mm * 60);
        }
    }
    Some(ts)
}

// ========================================================================= //
// 6. Adapter: Telegram (unencrypted local DB)
// ========================================================================= //

/// Read the conversations of a Telegram DB.
///
/// The cursor is pushed **to SQL**: `WHERE date > <last_ts>`, so the
/// The second pass does not bring back the messages already consumed.
pub fn telegram_from_path(path: &Path, cursor: &Cursor, limit: usize) -> AdapterReport {
    let conn = match open_ro(path) {
        Ok(c) => c,
        Err(e) => {
            let mut r = AdapterReport::error("telegram", &format!("no se pudo abrir: {}", e));
            r.source = path.to_string_lossy().into_owned();
            return r;
        }
    };
    telegram_from_conn(&conn, cursor, limit, &path.to_string_lossy())
}

/// Read conversations from a Telegram DB from its bytes.
pub fn telegram_from_bytes(bytes: &[u8], cursor: &Cursor, limit: usize) -> AdapterReport {
    match classify_db(bytes) {
        DbState::Empty => {
            let mut r = AdapterReport::error("telegram", "fichero vacío");
            r.status = "sin_acceso".to_string();
            return r;
        }
        DbState::Encrypted => return AdapterReport::cifrado("telegram", Origin::LocalDb, "bytes"),
        DbState::Plain => {}
    }
    let path = match temp_db_file(bytes, "telegram") {
        Ok(p) => p,
        Err(e) => return AdapterReport::error("telegram", &e),
    };
    let out = telegram_from_path(&path, cursor, limit);
    let _ = fs::remove_file(&path);
    out
}

/// Telegram reader on an open connection.
fn telegram_from_conn(
    conn: &Connection,
    cursor: &Cursor,
    limit: usize,
    source: &str,
) -> AdapterReport {
    let schema = crate::messaging::detect_telegram_schema(conn);
    let schema_json = json!({
        "tables": schema.tables,
        "messages_table": schema.messages_table,
        "messages_columns": schema.message_columns,
        "chats_table": schema.chats_table,
        "chats_columns": schema.chat_columns,
        "users_table": schema.users_table,
        "info_table": schema.info_table,
        "text_column": schema.text_col,
        "date_column": schema.date_col,
        "from_column": schema.from_id_col,
    });

    let Some(messages_table) = schema.messages_table.clone() else {
        let mut r = AdapterReport::error("telegram", "no hay tabla de mensajes");
        r.schema = schema_json;
        r.status = "parcial".to_string();
        return r;
    };

    // Chat names (`chats`/`dialogs` table).
    let mut titles: BTreeMap<i64, String> = BTreeMap::new();
    if let Some(chats_table) = schema.chats_table.as_ref() {
        let key_col = pick_col(
            &schema.chat_columns,
            &["chat_id", "dialog_id", "peer_id", "_id", "id", "rowid"],
        )
        .map(|c| ident(&c))
        .unwrap_or_else(|| "\"rowid\"".to_string());
        let title_expr = schema
            .title_col
            .as_ref()
            .map(|c| ident(c))
            .unwrap_or_else(|| "NULL".to_string());
        let sql = format!(
            "SELECT {}, {} FROM {}",
            key_col,
            title_expr,
            ident(chats_table)
        );
        if let Ok(mut st) = conn.prepare(&sql) {
            if let Ok(mut rows) = st.query_map([], |row| {
                let k = cell_i64(row, 0);
                let t = cell_text(row, 1);
                Ok::<(Option<i64>, Option<String>), rusqlite::Error>((k, t))
            }) {
                while let Some(Ok((id, name))) = rows.next() {
                    if let Some(name) = name {
                        if !name.trim().is_empty() {
                            titles.insert(id.unwrap_or(0), name);
                        }
                    }
                }
            }
        }
    }

    // User names (users table): this is where the real author comes from.
    let mut user_names: BTreeMap<i64, String> = BTreeMap::new();
    if let Some(users_table) = schema.users_table.as_ref() {
        let cols = crate::messaging::table_columns(conn, users_table);
        let id_col = pick_col(&cols, &["user_id", "uid", "id", "_id"]);
        let name_col = pick_col(
            &cols,
            &[
                "first_name",
                "name",
                "display_name",
                "full_name",
                "username",
            ],
        );
        if let (Some(id_col), Some(name_col)) = (id_col, name_col) {
            let sql = format!(
                "SELECT {}, {} FROM {} LIMIT 5000",
                ident(&id_col),
                ident(&name_col),
                ident(users_table)
            );
            if let Ok(mut st) = conn.prepare(&sql) {
                if let Ok(mut rows) = st.query_map([], |row| {
                    let id = cell_i64(row, 0);
                    let name = cell_text(row, 1);
                    Ok::<(Option<i64>, Option<String>), rusqlite::Error>((id, name))
                }) {
                    while let Some(Ok((id, name))) = rows.next() {
                        if let Some(name) = name {
                            if !name.trim().is_empty() {
                                user_names.insert(id.unwrap_or(0), name);
                            }
                        }
                    }
                }
            }
        }
    }

    // User's own identifier (to distinguish sent/received).
    let self_id = crate::messaging::self_id_from_info(conn, &schema)
        .or_else(|| crate::messaging::self_id_from_users(conn, &schema));

    // Message rows, with cursor applied in SQL.
    let id_expr = schema
        .id_col
        .as_ref()
        .map(|c| ident(c))
        .unwrap_or_else(|| "\"rowid\"".into());
    let chat_expr = schema
        .chat_id_col
        .as_ref()
        .map(|c| ident(c))
        .unwrap_or_else(|| "NULL".into());
    let from_expr = schema
        .from_id_col
        .as_ref()
        .map(|c| ident(c))
        .unwrap_or_else(|| "NULL".into());
    let date_expr = schema
        .date_col
        .as_ref()
        .map(|c| ident(c))
        .unwrap_or_else(|| "NULL".into());
    let text_expr = schema
        .text_col
        .as_ref()
        .map(|c| ident(c))
        .unwrap_or_else(|| "NULL".into());

    let where_clause = if schema.date_col.is_some() && cursor.last_ts > 0 {
        format!("WHERE {} > {}", date_expr, cursor.last_ts)
    } else {
        String::new()
    };
    let order_expr = schema
        .date_col
        .as_ref()
        .map(|c| ident(c))
        .unwrap_or_else(|| "\"rowid\"".into());
    let sql = format!(
        "SELECT {}, {}, {}, {}, {} FROM {}{} ORDER BY {} ASC LIMIT {}",
        id_expr,
        chat_expr,
        from_expr,
        date_expr,
        text_expr,
        ident(&messages_table),
        where_clause,
        order_expr,
        limit.clamp(
            1,
            crate::effective_config::u64_de("conversations.telegram_limit_max", 20_000) as usize
        )
    );

    let mut rows_raw: Vec<(
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
    )> = vec![];
    if let Ok(mut st) = conn.prepare(&sql) {
        if let Ok(mut rows) = st.query_map([], |row| {
            Ok::<_, rusqlite::Error>((
                cell_i64(row, 0),
                cell_i64(row, 1),
                cell_i64(row, 2),
                cell_i64(row, 3),
                cell_text(row, 4),
            ))
        }) {
            while let Some(Ok(r)) = rows.next() {
                rows_raw.push(r);
            }
        }
    }

    // Without `self_id` it is inferred by pattern: the most frequent sender is the
    // user (he is the one who sends the most messages).
    let self_id = match self_id {
        Some(v) => Some(v),
        None => {
            let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
            for (_, _, from, _, _) in &rows_raw {
                if let Some(f) = from {
                    *counts.entry(*f).or_insert(0) += 1;
                }
            }
            counts
                .iter()
                .max_by_key(|(k, v)| (**v, -(**k)))
                .map(|(k, _)| *k)
        }
    };

    // Group by chat.
    let mut order: Vec<i64> = vec![];
    let mut groups: BTreeMap<i64, Vec<(Option<i64>, Option<i64>, Option<i64>, Option<String>)>> =
        BTreeMap::new();
    for (id, chat, from, date, text) in rows_raw {
        let chat_id = chat.unwrap_or(0);
        if !groups.contains_key(&chat_id) {
            order.push(chat_id);
        }
        groups
            .entry(chat_id)
            .or_default()
            .push((id, from, date, text));
    }

    let mut conversations: Vec<Conversation> = vec![];
    let mut total_messages = 0usize;
    for chat_id in order {
        let items = groups.remove(&chat_id).unwrap_or_default();
        let mut msgs: Vec<ChatMessage> = vec![];
        let mut updated_at = 0i64;
        for (id, from, date, text) in items {
            let ts = date.unwrap_or(0);
            let body = text.unwrap_or_default();
            if body.trim().is_empty() {
                continue;
            }
            let mid = match id {
                Some(i) => i.to_string(),
                None => synthetic_message_id(ts, &from.unwrap_or(0).to_string(), &body),
            };
            // Also filter incrementally in Rust (in case `date` could not be filtered in SQL).
            if !is_newer_than_cursor(ts, &mid, cursor) {
                continue;
            }
            let author = match (from, self_id) {
                (Some(f), Some(s)) if f == s => "user".to_string(),
                (Some(f), _) => user_names
                    .get(&f)
                    .cloned()
                    .unwrap_or_else(|| format!("peer:{}", f)),
                (None, _) => "peer".to_string(),
            };
            updated_at = updated_at.max(ts);
            msgs.push(ChatMessage {
                id: mid,
                ts,
                author,
                text: body,
                kind: "texto".to_string(),
                verified: true,
            });
        }
        if msgs.is_empty() {
            continue;
        }
        sort_messages(&mut msgs);
        total_messages += msgs.len();
        let title = titles
            .get(&chat_id)
            .cloned()
            .unwrap_or_else(|| format!("chat {}", chat_id));
        conversations.push(Conversation {
            service: "telegram".to_string(),
            conversation_id: format!("chat_{}", chat_id),
            account: String::new(),
            title,
            messages: msgs,
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            updated_at,
            source: source.to_string(),
            note: String::new(),
        });
    }

    AdapterReport {
        service: "telegram".to_string(),
        origin: Origin::LocalDb,
        access: if total_messages > 0 {
            AccessLevel::Completo
        } else {
            AccessLevel::Metadatos
        },
        status: if total_messages > 0 { "ok" } else { "parcial" }.to_string(),
        conversations,
        schema: schema_json,
        notes: vec![],
        errors: vec![],
        source: source.to_string(),
        data: Value::Null,
    }
}

// ========================================================================= //
// 7. Adapter: WhatsApp (metadata + notifications)
// ========================================================================= //

/// Extracts contacts and chats from `wa.db` (which is **not** encrypted).
///
/// They are real metadata: who the user has in the agenda and what chats
/// There are how many unread ones.  The **text** of the messages DOES NOT come from here.
pub fn whatsapp_metadata_from_bytes(bytes: &[u8], limit: usize) -> AdapterReport {
    if classify_db(bytes) == DbState::Encrypted {
        return AdapterReport::cifrado("whatsapp", Origin::LocalDb, "wa.db");
    }
    let path = match temp_db_file(bytes, "wa") {
        Ok(p) => p,
        Err(e) => return AdapterReport::error("whatsapp", &e),
    };
    let out = whatsapp_metadata_from_path(&path, limit);
    let _ = fs::remove_file(&path);
    out
}

/// Extracts contacts and chats from `wa.db` at a given path.
pub fn whatsapp_metadata_from_path(path: &Path, limit: usize) -> AdapterReport {
    let conn = match open_ro(path) {
        Ok(c) => c,
        Err(e) => {
            let mut r = AdapterReport::error("whatsapp", &format!("no se pudo abrir: {}", e));
            r.source = path.to_string_lossy().into_owned();
            return r;
        }
    };
    let tables = crate::messaging::table_names(&conn);
    let mut schema = vec![];
    let mut contacts_table: Option<String> = None;
    let mut chats_table: Option<String> = None;
    for t in &tables {
        let cols = crate::messaging::table_columns(&conn, t);
        schema.push(json!({ "name": t, "columns": cols }));
        let has_jid = cols.iter().any(|c| {
            let l = c.to_lowercase();
            l == "jid" || l.contains("jid") || l.contains("number") || l == "msisdn"
        });
        let has_name = cols.iter().any(|c| {
            let l = c.to_lowercase();
            l == "name"
                || l.contains("display_name")
                || l.contains("push_name")
                || l.contains("first_name")
        });
        let has_chat = cols.iter().any(|c| {
            let l = c.to_lowercase();
            l.contains("unread") || l.contains("message_count") || l.contains("chat_row")
        });
        if has_jid && has_name && contacts_table.is_none() {
            contacts_table = Some(t.clone());
        }
        if has_jid && has_chat && chats_table.is_none() {
            chats_table = Some(t.clone());
        }
    }

    let contacts = contacts_table
        .as_ref()
        .map(|t| rows_as_json(&conn, t, limit))
        .unwrap_or_default();
    let chats = chats_table
        .as_ref()
        .map(|t| rows_as_json(&conn, t, limit))
        .unwrap_or_default();

    // Chats are exposed as conversations WITHOUT messages: they are metadata.
    let mut conversations: Vec<Conversation> = vec![];
    if !chats.is_empty() {
        let mut msgs = vec![];
        let mut updated_at = 0i64;
        for c in &chats {
            let ts = c
                .get("last_message_time")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            updated_at = updated_at.max(ts);
            let jid = c.get("jid").and_then(|v| v.as_str()).unwrap_or("");
            let name = c
                .get("display_name")
                .or_else(|| c.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let unread = c
                .get("unread_count")
                .or_else(|| c.get("message_count"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            msgs.push(ChatMessage {
                id: format!("wa-chat-{}", jid),
                ts,
                author: if name.is_empty() {
                    jid.to_string()
                } else {
                    name.to_string()
                },
                text: format!("{} mensajes sin leer", unread),
                kind: "sistema".to_string(),
                // NOT VERIFIED: This is NOT the text of a message, it is a
                // counter read from the chats table.
                verified: false,
            });
        }
        conversations.push(Conversation {
            service: "whatsapp".to_string(),
            conversation_id: "chats".to_string(),
            account: String::new(),
            title: "WhatsApp (chats)".to_string(),
            messages: msgs,
            origin: Origin::LocalDb,
            access: AccessLevel::Metadatos,
            updated_at,
            source: path.to_string_lossy().into_owned(),
            note: "sólo metadatos (jid, no leídos): el texto de los mensajes \
                   va cifrado en msgstore.db"
                .to_string(),
        });
    }

    AdapterReport {
        service: "whatsapp".to_string(),
        origin: Origin::LocalDb,
        access: AccessLevel::Metadatos,
        status: "parcial".to_string(),
        conversations,
        schema: json!({
            "tables": schema,
            "contacts_table": contacts_table,
            "chats_table": chats_table,
            "contacts": contacts.len(),
        }),
        notes: vec![ENCRYPTION_REASON.to_string()],
        errors: vec![],
        source: path.to_string_lossy().into_owned(),
        data: json!({ "contacts": contacts, "chats": chats }),
    }
}

/// Actual contacts of `wa.db` (jid + name), as they are in the table.
///
/// `wa.db` is **not** encrypted: contacts are readable metadata. Message
/// text does not come from here (it lives in `msgstore.db`, encrypted
/// with SQLCipher).
pub fn whatsapp_contacts(path: &Path, limit: usize) -> Vec<Value> {
    let Ok(conn) = open_ro(path) else {
        return vec![];
    };
    let tables = crate::messaging::table_names(&conn);
    for t in &tables {
        let cols = crate::messaging::table_columns(&conn, t);
        let has_jid = cols.iter().any(|c| {
            let l = c.to_lowercase();
            l == "jid" || l.contains("jid") || l.contains("number") || l == "msisdn"
        });
        let has_name = cols.iter().any(|c| {
            let l = c.to_lowercase();
            l == "name"
                || l.contains("display_name")
                || l.contains("push_name")
                || l.contains("first_name")
        });
        if has_jid && has_name {
            return rows_as_json(&conn, t, limit);
        }
    }
    vec![]
}

/// Dumps rows from a table as an array of JSON objects.
fn rows_as_json(conn: &Connection, table: &str, limit: usize) -> Vec<Value> {
    let sql = format!(
        "SELECT * FROM {} LIMIT {}",
        ident(table),
        limit.clamp(
            1,
            crate::effective_config::u64_de("conversations.rows_limit_max", 5000) as usize
        )
    );
    let Ok(mut st) = conn.prepare(&sql) else {
        return vec![];
    };
    // rusqlite 0.43: `column_names()` IS the iterator (there is no `.iter()`).
    let cols: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
    let Ok(mut rows) = st.query_map([], |row| {
        let mut obj = serde_json::Map::new();
        for (i, c) in cols.iter().enumerate() {
            let v = match row.get_ref(i) {
                Ok(rusqlite::types::ValueRef::Null) => Value::Null,
                Ok(rusqlite::types::ValueRef::Integer(x)) => json!(x),
                Ok(rusqlite::types::ValueRef::Real(x)) => json!(x),
                Ok(rusqlite::types::ValueRef::Text(t)) => {
                    json!(String::from_utf8_lossy(t)
                        .chars()
                        .take(message_text_chars())
                        .collect::<String>())
                }
                Ok(rusqlite::types::ValueRef::Blob(b)) => {
                    json!(String::from_utf8_lossy(b)
                        .chars()
                        .take(message_text_chars())
                        .collect::<String>())
                }
                Err(_) => Value::Null,
            };
            obj.insert(c.clone(), v);
        }
        Ok::<Value, rusqlite::Error>(Value::Object(obj))
    }) else {
        return vec![];
    };
    let mut out = vec![];
    while let Some(Ok(r)) = rows.next() {
        out.push(r);
    }
    out
}

/// Converts a `dumpsys notification` dump into conversations.
///
/// What comes out of here is **real** (the text that the system already displayed) but
/// NOT the full chat history: hence origin `notificaciones` and level
/// `metadatos`.
pub fn notifications_conversations(
    service: &str,
    package: &str,
    dump: &str,
    cursor: &Cursor,
) -> Vec<Conversation> {
    let records = crate::messaging::parse_notification_dump(dump, &[package]);
    let mut by_title: BTreeMap<String, Vec<ChatMessage>> = BTreeMap::new();
    let mut order: Vec<String> = vec![];
    for r in records {
        let title = r.title.trim().to_string();
        let text = r.text.trim().to_string();
        if title.is_empty() && text.is_empty() {
            continue;
        }
        let ts = r.ts.unwrap_or(0);
        let body = if title.is_empty() {
            text.clone()
        } else if text.is_empty() {
            title.clone()
        } else {
            format!("{}: {}", title, text)
        };
        let id = format!("notif-{}-{}", ts, short_hash(&body));
        if !is_newer_than_cursor(ts, &id, cursor) {
            continue;
        }
        if !by_title.contains_key(&title) {
            order.push(title.clone());
        }
        by_title
            .entry(title.clone())
            .or_default()
            .push(ChatMessage {
                id,
                ts,
                author: if title.is_empty() {
                    "peer".to_string()
                } else {
                    title.clone()
                },
                text: body,
                kind: "notificacion".to_string(),
                verified: true,
            });
    }
    order
        .into_iter()
        .filter_map(|title| {
            let mut msgs = by_title.remove(&title)?;
            if msgs.is_empty() {
                return None;
            }
            sort_messages(&mut msgs);
            let updated_at = msgs.iter().map(|m| m.ts).max().unwrap_or(0);
            Some(Conversation {
                service: service.to_string(),
                conversation_id: format!("notif:{}", short_hash(&title)),
                account: String::new(),
                title: if title.is_empty() {
                    format!("{} (notificaciones)", service)
                } else {
                    title.clone()
                },
                messages: msgs,
                origin: Origin::Notifications,
                access: AccessLevel::Metadatos,
                updated_at,
                source: "dumpsys notification --noredact".to_string(),
                note: "texto de la notificación visible en el sistema: NO es \
                       el historial del chat"
                    .to_string(),
            })
        })
        .collect()
}

// ========================================================================= //
// 8. Adapter: Signal (encrypted, metadata only)
// ========================================================================= //

/// Signal store status.
///
/// Signal saves EVERYTHING in SQLCipher.  This reader does **not** try to decipher:
/// checks the header and returns the honest state.
pub fn signal_db_state(bytes: &[u8], source: &str) -> AdapterReport {
    match classify_db(bytes) {
        DbState::Encrypted => AdapterReport::cifrado("signal", Origin::LocalDb, source),
        DbState::Empty => {
            let mut r = AdapterReport::error("signal", "fichero vacío");
            r.status = "sin_acceso".to_string();
            r.source = source.to_string();
            r
        }
        DbState::Plain => {
            // If one day the scheme changes, it is reported instead of invented.
            let mut r = AdapterReport::error(
                "signal",
                "la cabecera es SQLite pero el esquema de Signal no está \
                 mapeado: no se inventa ningún mensaje",
            );
            r.status = "parcial".to_string();
            r.source = source.to_string();
            r
        }
    }
}

// ========================================================================= //
// 9. Adapter: Discord (API with token + official export)
// ========================================================================= //

/// Discord token from file `0600` in `state_dir`.
pub fn read_discord_token() -> Option<String> {
    let txt = fs::read_to_string(discord_token_path()).ok()?;
    let t = txt.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

/// Save the Discord token in a file `0600` (never in the repo).
pub fn write_discord_token(token: &str) -> Result<(), String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("token vacío".to_string());
    }
    let dir = store_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir {:?}: {}", dir, e))?;
    let path = discord_token_path();
    fs::write(&path, token.as_bytes()).map_err(|e| format!("write {:?}: {}", path, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// URL of the user's channels.
pub fn discord_channels_url() -> String {
    "https://discord.com/api/v9/users/@me/channels".to_string()
}

/// URL of a channel's messages (with `after` for incremental).
pub fn discord_messages_url(channel_id: &str, after: &str) -> String {
    let mut url = format!(
        "https://discord.com/api/v9/channels/{}/messages?limit=100",
        channel_id
    );
    if !after.is_empty() {
        url.push_str(&format!("&after={}", after));
    }
    url
}

/// Parses an official Discord export (`messages.json`).
///
/// Exports carry `{"channels":[{...,"messages":[...]}]}`; some files
/// carry the array directly. Both are accepted.
pub fn parse_discord_export(text: &str, cursor: &Cursor, limit: usize) -> AdapterReport {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return AdapterReport::error("discord", "el JSON de la exportación no se puede leer");
    };
    let channels = v
        .get("channels")
        .and_then(|c| c.as_array())
        .cloned()
        .or_else(|| v.as_array().cloned())
        .unwrap_or_default();
    let mut conversations: Vec<Conversation> = vec![];
    let mut total = 0usize;
    for ch in channels.iter().take(limit.clamp(
        1,
        crate::effective_config::u64_de("conversations.rows_limit_max", 5000) as usize,
    )) {
        let id = ch.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let name = ch.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let guild = ch
            .get("guild")
            .and_then(|g| g.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let title = if guild.is_empty() {
            name.to_string()
        } else {
            format!("{} / {}", guild, name)
        };
        let msgs =
            discord_messages_from_array(ch.get("messages").and_then(|m| m.as_array()), id, cursor);
        total += msgs.len();
        if msgs.is_empty() {
            continue;
        }
        conversations.push(Conversation {
            service: "discord".to_string(),
            conversation_id: id.to_string(),
            account: String::new(),
            title: if title.is_empty() {
                format!("canal {}", id)
            } else {
                title
            },
            messages: msgs,
            origin: Origin::Export,
            access: AccessLevel::Completo,
            updated_at: 0,
            source: "export:messages.json".to_string(),
            note: String::new(),
        });
    }
    for c in conversations.iter_mut() {
        c.updated_at = c.messages.iter().map(|m| m.ts).max().unwrap_or(0);
    }
    AdapterReport {
        service: "discord".to_string(),
        origin: Origin::Export,
        access: if total > 0 {
            AccessLevel::Completo
        } else {
            AccessLevel::Metadatos
        },
        status: if total > 0 { "ok" } else { "parcial" }.to_string(),
        conversations,
        schema: json!({ "channels": channels.len(), "formato": "channels[].messages[]" }),
        notes: vec![],
        errors: vec![],
        source: "export:messages.json".to_string(),
        data: Value::Null,
    }
}

/// Parses the Discord API response (`/channels/{id}/messages`).
pub fn parse_discord_api_messages(
    body: &str,
    channel_id: &str,
    channel_name: &str,
    cursor: &Cursor,
) -> AdapterReport {
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return AdapterReport::error("discord", "la respuesta de la API no es JSON");
    };
    let arr = v.as_array().cloned().unwrap_or_default();
    let msgs = discord_messages_from_array(Some(&arr), channel_id, cursor);
    let total = msgs.len();
    let mut conversations = vec![];
    if total > 0 {
        let updated_at = msgs.iter().map(|m| m.ts).max().unwrap_or(0);
        conversations.push(Conversation {
            service: "discord".to_string(),
            conversation_id: channel_id.to_string(),
            account: String::new(),
            title: if channel_name.is_empty() {
                format!("canal {}", channel_id)
            } else {
                channel_name.to_string()
            },
            messages: msgs,
            origin: Origin::WebApi,
            access: AccessLevel::Completo,
            updated_at,
            source: format!("discord.com/api/v9/channels/{}/messages", channel_id),
            note: String::new(),
        });
    }
    AdapterReport {
        service: "discord".to_string(),
        origin: Origin::WebApi,
        access: if total > 0 {
            AccessLevel::Completo
        } else {
            AccessLevel::Metadatos
        },
        status: if total > 0 { "ok" } else { "parcial" }.to_string(),
        conversations,
        schema: json!({ "formato": "discord api v9 messages[]" }),
        notes: vec![],
        errors: vec![],
        source: format!("discord.com/api/v9/channels/{}/messages", channel_id),
        data: Value::Null,
    }
}

/// Converts Discord's message array into unified messages.
fn discord_messages_from_array(
    arr: Option<&Vec<Value>>,
    channel_id: &str,
    cursor: &Cursor,
) -> Vec<ChatMessage> {
    let mut out: Vec<ChatMessage> = vec![];
    let Some(arr) = arr else { return out };
    for m in arr {
        let id = m
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let ts = m
            .get("timestamp")
            .and_then(|v| v.as_str())
            .and_then(parse_iso8601)
            .unwrap_or(0);
        let author = m
            .get("author")
            .and_then(|a| {
                a.get("global_name")
                    .or_else(|| a.get("username"))
                    .or_else(|| a.get("name"))
            })
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let content = m
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let attachments = m
            .get("attachments")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(0);
        let kind = if attachments > 0 && content.trim().is_empty() {
            "adjunto".to_string()
        } else {
            "texto".to_string()
        };
        let mid = if id.is_empty() {
            synthetic_message_id(ts, &author, &content)
        } else {
            id
        };
        if !is_newer_than_cursor(ts, &mid, cursor) {
            continue;
        }
        out.push(ChatMessage {
            id: mid,
            ts,
            author,
            text: content,
            kind,
            verified: true,
        });
    }
    let _ = channel_id;
    sort_messages(&mut out);
    out
}

// ========================================================================= //
// 10. Adapter: Grok (web, like the rest of web services)
// ========================================================================= //

/// Grok endpoints.
///
/// **NOT VERIFIED**: These are the internal endpoints used by the Grok website; there is
/// You have to measure them on your mobile (see `measure` in the catalog).  If the service
/// responds 401/403 the code is reported AS IS, without inventing anything.
pub const GROK_ENDPOINTS: &[(&str, &str)] = &[
    ("channels", "https://grok.com/rest/app-chat/conversations"),
    (
        "messages",
        "https://grok.com/rest/app-chat/conversations/{id}",
    ),
];

/// Parses a Grok export (tolerant JSON).
///
/// Accepts `{"conversations":[...]}` or an array of conversations with
/// `messages[{role|author, content|text, timestamp|created_at}]`.
pub fn parse_grok_export(text: &str, cursor: &Cursor, limit: usize) -> AdapterReport {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return AdapterReport::error("grok", "el JSON de la exportación no se puede leer");
    };
    let convs = v
        .get("conversations")
        .and_then(|c| c.as_array())
        .cloned()
        .or_else(|| v.as_array().cloned())
        .unwrap_or_default();
    let mut out: Vec<Conversation> = vec![];
    let mut total = 0usize;
    for c in convs.iter().take(limit.clamp(
        1,
        crate::effective_config::u64_de("conversations.rows_limit_max", 5000) as usize,
    )) {
        let id = c
            .get("id")
            .or_else(|| c.get("conversation_id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let title = c
            .get("title")
            .or_else(|| c.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let mut msgs: Vec<ChatMessage> = vec![];
        if let Some(arr) = c.get("messages").and_then(|m| m.as_array()) {
            for m in arr {
                let author = m
                    .get("role")
                    .or_else(|| m.get("author"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("user")
                    .to_string();
                let body = m
                    .get("content")
                    .or_else(|| m.get("text"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if body.trim().is_empty() {
                    continue;
                }
                let ts = m
                    .get("timestamp")
                    .or_else(|| m.get("created_at"))
                    .and_then(|v| v.as_str())
                    .and_then(parse_iso8601)
                    .unwrap_or(0);
                let mid = m
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| synthetic_message_id(ts, &author, &body));
                if !is_newer_than_cursor(ts, &mid, cursor) {
                    continue;
                }
                msgs.push(ChatMessage {
                    id: mid,
                    ts,
                    author,
                    text: body,
                    kind: "texto".to_string(),
                    verified: true,
                });
            }
        }
        if msgs.is_empty() {
            continue;
        }
        sort_messages(&mut msgs);
        total += msgs.len();
        let updated_at = msgs.iter().map(|m| m.ts).max().unwrap_or(0);
        out.push(Conversation {
            service: "grok".to_string(),
            conversation_id: if id.is_empty() {
                format!("grok-{}", short_hash(&title))
            } else {
                id
            },
            account: String::new(),
            title: if title.is_empty() {
                "conversación de Grok".to_string()
            } else {
                title
            },
            messages: msgs,
            origin: Origin::Export,
            access: AccessLevel::Completo,
            updated_at,
            source: "export:grok".to_string(),
            note: String::new(),
        });
    }
    AdapterReport {
        service: "grok".to_string(),
        origin: Origin::Export,
        access: if total > 0 {
            AccessLevel::Completo
        } else {
            AccessLevel::Metadatos
        },
        status: if total > 0 { "ok" } else { "parcial" }.to_string(),
        conversations: out,
        schema: json!({ "formato": "conversations[].messages[]" }),
        notes: vec![],
        errors: vec![],
        source: "export:grok".to_string(),
        data: Value::Null,
    }
}

// ========================================================================= //
// 11. Conversion from the existing AI engine (`crate::sync`)
// ========================================================================= //

/// Converts a conversation from the `sync.rs` schema to the unified model.
pub fn from_sync_conversation(v: &Value, service: &str, origin: Origin) -> Option<Conversation> {
    let id = v.get("id").and_then(|x| x.as_str())?;
    if id.is_empty() {
        return None;
    }
    let title = v
        .get("title")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let updated_at = v.get("updated_at").and_then(|x| x.as_f64()).unwrap_or(0.0) as i64;
    let source = v
        .get("source")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let mut msgs: Vec<ChatMessage> = vec![];
    if let Some(arr) = v.get("messages").and_then(|m| m.as_array()) {
        for (i, m) in arr.iter().enumerate() {
            let text = m
                .get("content")
                .or_else(|| m.get("text"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let author = m
                .get("role")
                .or_else(|| m.get("author"))
                .and_then(|x| x.as_str())
                .unwrap_or("user")
                .to_string();
            let ts = m.get("ts").and_then(|x| x.as_f64()).unwrap_or(0.0) as i64;
            if text.trim().is_empty() {
                continue;
            }
            let mid = m
                .get("id")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("{}-{}", i, short_hash(&text)));
            msgs.push(ChatMessage {
                id: mid,
                ts,
                author,
                text,
                kind: "texto".to_string(),
                verified: true,
            });
        }
    }
    let access = if msgs.is_empty() {
        AccessLevel::Metadatos
    } else {
        AccessLevel::Completo
    };
    Some(Conversation {
        service: service.to_string(),
        conversation_id: id.to_string(),
        // MEASURED (2026-12-04, the boss): the account travels with the
        // conversation.
        account: crate::accounts::Ref::from_json(v.get("account").unwrap_or(&Value::Null)).id,
        title,
        messages: msgs,
        origin,
        access,
        updated_at,
        source,
        note: String::new(),
    })
}

/// Runs the embedded extractor (`assets/sync_extract.py`) on the device.
///
/// This is the same extractor used by `crate::sync` (NOT duplicated): here only
/// converts its output to the unified model.
fn run_extractor(service: &str) -> Result<Vec<Value>, String> {
    let Some(cmd) = crate::sync::extractor_cmd(&[service]) else {
        return Err("no se pudo preparar el extractor embebido".to_string());
    };
    let r = crate::android::root_exec(&cmd, 180_000, 8 * 1024 * 1024);
    if r.timed_out {
        return Err("timeout ejecutando el extractor".to_string());
    }
    let mut out = vec![];
    for line in r.stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v.get("__error__").is_some()
            || v.get("__stats__").is_some()
            || v.get("__cookies__").is_some()
        {
            continue;
        }
        if v.get("service").and_then(|x| x.as_str()) == Some(service) {
            out.push(v);
        }
    }
    Ok(out)
}

// ========================================================================= //
// 12. Device layer
// ========================================================================= //

/// Run a command as root on the device.
fn device_shell(cmd: &str, timeout_ms: u64) -> crate::android::ExecResult {
    crate::android::root_exec(
        cmd,
        timeout_ms,
        crate::effective_config::u64_de("conversations.shell_max_output_bytes", 4 * 1024 * 1024)
            as usize,
    )
}

/// Read a file from the device (binary) via `root_exec`.
///
/// It is read **in pieces** (`tail -c +N | head -c M | base64`) because the DBs
/// of messaging apps can outweigh the top of a single
/// call, and `base64` is the only tool in `su -mm -c`'s PATH (no
/// python3, curl, or sqlite3).
fn device_read_bytes(path: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let quoted = crate::android::sh_quote(path);
    let stat = device_shell(
        &format!("stat -c %s {} 2>/dev/null || echo 0", quoted),
        crate::effective_config::u64_de("conversations.device_read_timeout_ms", 30_000),
    );
    let size: usize = stat.stdout.trim().parse().unwrap_or(0);
    if size == 0 {
        return Err(format!(
            "no se pudo leer {} (fichero vacío o inaccesible)",
            path
        ));
    }
    let chunk =
        crate::effective_config::u64_de("conversations.device_read_chunk_bytes", 4 * 1024 * 1024)
            as usize;
    let total = size.min(max_bytes);
    let mut out: Vec<u8> = Vec::with_capacity(total.min(8 * 1024 * 1024));
    let mut offset = 0usize;
    while offset < total {
        let want = chunk.min(total - offset);
        let cmd = format!(
            "tail -c +{} {} | head -c {} | base64 -w 0",
            offset + 1,
            quoted,
            want
        );
        let r = device_shell(
            &cmd,
            crate::effective_config::u64_de("conversations.device_read_chunk_timeout_ms", 120_000),
        );
        if r.timed_out {
            return Err(format!("timeout leyendo {}", path));
        }
        let Some(bytes) = decode_base64_bytes(r.stdout.trim()) else {
            return Err(format!("invalid base64 while reading {}", path));
        };
        if bytes.is_empty() {
            break;
        }
        out.extend_from_slice(&bytes);
        offset += bytes.len();
        if bytes.len() < want {
            break;
        }
    }
    if out.is_empty() {
        return Err(format!("no se pudo leer {}", path));
    }
    Ok(out)
}

/// Decodes standard base64 into bytes.
pub fn decode_base64_bytes(s: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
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
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

/// First file existing among the candidates.
fn device_find_first<S: AsRef<str>>(paths: &[S]) -> Option<String> {
    let list: Vec<String> = paths
        .iter()
        .map(|p| crate::android::sh_quote(p.as_ref()))
        .collect();
    let script = format!(
        "for f in {}; do if [ -e \"$f\" ]; then echo \"$f\"; break; fi; done",
        list.join(" ")
    );
    let r = device_shell(&script, 30_000);
    let found = r.stdout.trim().to_string();
    if found.is_empty() {
        None
    } else {
        Some(found)
    }
}

/// Lists the files in a directory on the device.
fn device_list_dir(dir: &str) -> Vec<String> {
    let script = format!(
        "for f in {}/*; do [ -e \"$f\" ] || continue; echo \"$f\"; done",
        crate::android::sh_quote(dir)
    );
    let r = device_shell(&script, 30_000);
    r.stdout
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// System notification dump.
fn device_notifications() -> Option<String> {
    let r = device_shell("dumpsys notification --noredact", 60_000);
    if r.stdout.trim().is_empty() {
        return None;
    }
    Some(r.stdout)
}

/// HTTP GET request with the device `curl` (same pattern as
/// `sync_web.rs`: Cloudflare rejects Rust's TLS fingerprint).
fn device_curl(url: &str, headers: &[(&str, &str)]) -> (u16, String) {
    let Some(curl) = crate::sync::curl_path() else {
        return (0, "no hay curl en el dispositivo".to_string());
    };
    let mut cmd = format!(
        "{} -s --compressed -m 45 -w '\n__MD_HTTP__%{{http_code}}'",
        crate::android::sh_quote(&curl)
    );
    for (k, v) in headers {
        cmd.push_str(&format!(
            " -H '{}: {}'",
            k.replace('\'', "'\''"),
            v.replace('\'', "'\''")
        ));
    }
    cmd.push_str(&format!(" '{}'", url.replace('\'', "'\''")));
    let r = device_shell(&cmd, 60_000);
    if r.timed_out {
        return (0, "timeout".to_string());
    }
    let out = r.stdout;
    match out.rfind("__MD_HTTP__") {
        Some(pos) => {
            let (body, tail) = out.split_at(pos);
            let code: u16 = tail["__MD_HTTP__".len()..].trim().parse().unwrap_or(0);
            (code, body.trim_end().to_string())
        }
        None => (0, out.trim().to_string()),
    }
}

// ========================================================================= //
// 13. Per-service pull (device layer)
// ========================================================================= //

const TELEGRAM_DB_DIR: &str = "/data/data/org.telegram.messenger/databases";
const WHATSAPP_DB_DIR: &str = "/data/data/com.whatsapp/databases";
const WHATSAPP_W4B_DB_DIR: &str = "/data/data/com.whatsapp.w4b/databases";
const SIGNAL_DB_DIR: &str = "/data/data/org.thoughtcrime.securesms/app_database";
const GROK_PACKAGE: &str = "ai.x.grok";
const UA: &str = "Mozilla/5.0 (Linux; Android 14; SM-G998B) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36";

/// The directory of the databases of Telegram (the knob decides it).
fn telegram_db_dir() -> String {
    crate::effective_config::string_de("conversations.telegram_db_dir", TELEGRAM_DB_DIR)
}

/// The directory of the databases of WhatsApp (the knob decides it).
fn whatsapp_db_dir() -> String {
    crate::effective_config::string_de("conversations.whatsapp_db_dir", WHATSAPP_DB_DIR)
}

/// The directory of the databases of WhatsApp Business (the knob decides it).
fn whatsapp_w4b_db_dir() -> String {
    crate::effective_config::string_de("conversations.whatsapp_w4b_db_dir", WHATSAPP_W4B_DB_DIR)
}

/// The directory of the database of Signal (the knob decides it).
fn signal_db_dir() -> String {
    crate::effective_config::string_de("conversations.signal_db_dir", SIGNAL_DB_DIR)
}

/// The characters of the body of a message that are kept (the knob decides).
fn message_text_chars() -> usize {
    crate::effective_config::u64_de("conversations.message_text_chars", 2000) as usize
}

/// The User-Agent of the pull of the device (the knob decides it).
fn user_agent() -> String {
    crate::effective_config::string_de("conversations.user_agent", UA)
}

/// Telegram pull (unencrypted local DB).
pub fn pull_telegram(cursor: &Cursor, limit: usize) -> AdapterReport {
    let files = device_list_dir(&telegram_db_dir());
    if files.is_empty() {
        return AdapterReport::sin_acceso(
            "telegram",
            Origin::LocalDb,
            "no se encuentra la base de datos de Telegram en el dispositivo \
             (o no hay root): sin acceso",
        );
    }
    let mut merged = AdapterReport {
        service: "telegram".to_string(),
        origin: Origin::LocalDb,
        access: AccessLevel::Metadatos,
        status: "ok".to_string(),
        ..Default::default()
    };
    for f in files.iter().take(6) {
        if !f.ends_with(".db") {
            continue;
        }
        let Ok(bytes) = device_read_bytes(f, 64 * 1024 * 1024) else {
            merged.errors.push(format!("no se pudo leer {}", f));
            continue;
        };
        let sub = telegram_from_bytes(&bytes, cursor, limit);
        merged.conversations.extend(sub.conversations);
        merged.errors.extend(sub.errors);
        merged.schema = sub.schema.clone();
        if !merged.source.is_empty() {
            merged.source.push_str(", ");
        }
        merged.source.push_str(f);
    }
    if merged.conversations.is_empty() && merged.errors.is_empty() {
        merged.status = "sin_acceso".to_string();
        merged
            .notes
            .push("no hay mensajes nuevos desde el cursor".to_string());
    }
    merged.access = if merged.messages() > 0 {
        AccessLevel::Completo
    } else {
        merged.access
    };
    merged
}

/// WhatsApp pull: metadata (`wa.db`) + notifications.
pub fn pull_whatsapp(cursor: &Cursor, limit: usize) -> AdapterReport {
    let mut merged = AdapterReport {
        service: "whatsapp".to_string(),
        origin: Origin::LocalDb,
        access: AccessLevel::Metadatos,
        status: "ok".to_string(),
        ..Default::default()
    };

    // 1) wa.db (metadata, unencrypted).
    let wa_candidates = [
        format!("{}/wa.db", whatsapp_db_dir()),
        format!("{}/wa.db", whatsapp_w4b_db_dir()),
    ];
    if let Some(wa) = device_find_first(&wa_candidates) {
        if let Ok(bytes) = device_read_bytes(&wa, 32 * 1024 * 1024) {
            let sub = whatsapp_metadata_from_bytes(&bytes, limit);
            merged.conversations.extend(sub.conversations);
            merged.schema = sub.schema.clone();
            merged.data = sub.data.clone();
            merged.notes.extend(sub.notes);
        } else {
            merged.errors.push(format!("no se pudo leer {}", wa));
        }
    }

    // 2) msgstore.db: encrypted (SQLCipher) → honest status, no messages.
    let msg_candidates = [
        format!("{}/msgstore.db", whatsapp_db_dir()),
        format!("{}/msgstore.db.crypt15", whatsapp_db_dir()),
        format!("{}/msgstore.db", whatsapp_w4b_db_dir()),
        format!("{}/msgstore.db.crypt15", whatsapp_w4b_db_dir()),
    ];
    if let Some(msg) = device_find_first(&msg_candidates) {
        match device_read_bytes(&msg, 4 * 1024 * 1024) {
            Ok(bytes) => match classify_db(&bytes) {
                DbState::Encrypted => {
                    merged.notes.push(format!("{}: {}", msg, ENCRYPTION_REASON));
                    merged.schema = json!({
                        "msgstore": msg,
                        "cifrado": true,
                        "cabecera": "no-SQLite",
                    });
                }
                DbState::Plain => {
                    merged.notes.push(format!(
                        "{}: la cabecera es SQLite pero el esquema de WhatsApp \
                         no está mapeado: no se inventa ningún mensaje",
                        msg
                    ));
                }
                DbState::Empty => {}
            },
            Err(e) => merged.errors.push(e),
        }
    }

    // 3) Notifications: actually visible text.
    if let Some(dump) = device_notifications() {
        let convs = notifications_conversations("whatsapp", "com.whatsapp", &dump, cursor);
        merged.conversations.extend(convs);
        merged.source = "dumpsys notification --noredact".to_string();
    } else {
        merged
            .notes
            .push("no se pudo leer 'dumpsys notification'".to_string());
    }

    if merged.conversations.is_empty() && merged.errors.is_empty() {
        merged.status = "sin_acceso".to_string();
    }
    merged
}

/// Signal pull: encrypted + notifications (metadata).
pub fn pull_signal(cursor: &Cursor, _limit: usize) -> AdapterReport {
    let mut merged = AdapterReport {
        service: "signal".to_string(),
        origin: Origin::Notifications,
        access: AccessLevel::CifradoNoDescifrado,
        status: "cifrado".to_string(),
        ..Default::default()
    };

    // 1) The store: encrypted (the header is checked, not decrypted).
    let files = device_list_dir(&signal_db_dir());
    for f in files.iter().take(4) {
        if !f.ends_with(".db") {
            continue;
        }
        match device_read_bytes(f, 4 * 1024 * 1024) {
            Ok(bytes) => {
                let sub = signal_db_state(&bytes, f);
                merged.notes.extend(sub.notes);
                merged.schema = sub.schema.clone();
                merged.source = f.clone();
            }
            Err(e) => merged.errors.push(e),
        }
    }
    if files.is_empty() {
        merged
            .notes
            .push("no se encuentra la base de datos de Signal".to_string());
    }

    // 2) Notifications: conversation list is readable.
    if let Some(dump) = device_notifications() {
        let convs =
            notifications_conversations("signal", "org.thoughtcrime.securesms", &dump, cursor);
        if !convs.is_empty() {
            merged.conversations.extend(convs);
            merged.access = AccessLevel::Metadatos;
            merged.status = "parcial".to_string();
            merged.source = "dumpsys notification --noredact".to_string();
        }
    }

    if merged.conversations.is_empty() && merged.errors.is_empty() && merged.notes.is_empty() {
        merged.status = "sin_acceso".to_string();
    }
    merged
}

/// Discord pull by API (user token) or by export.
pub fn pull_discord(cursor: &Cursor, limit: usize) -> AdapterReport {
    let mut merged = AdapterReport {
        service: "discord".to_string(),
        origin: Origin::WebApi,
        access: AccessLevel::Metadatos,
        status: "ok".to_string(),
        ..Default::default()
    };

    let Some(token) = read_discord_token() else {
        merged.status = "sin_acceso".to_string();
        merged.notes.push(
            "no hay token de Discord: hay que escribirlo una vez en el \
             fichero 0600 del state_dir (`md-sync-chats token --set ...`) o \
             usar la exportación oficial (messages.json)"
                .to_string(),
        );
        return merged;
    };

    let (status, body) = device_curl(
        &discord_channels_url(),
        &[
            ("Authorization", token.as_str()),
            ("User-Agent", user_agent().as_str()),
        ],
    );
    if status != 200 {
        merged.status = "sin_acceso".to_string();
        merged
            .errors
            .push(format!("HTTP {} en la API de Discord", status));
        merged.notes.push(
            "el token puede estar caducado o ser inválido: se reporta el \
             código HTTP tal cual, sin inventar conversaciones"
                .to_string(),
        );
        return merged;
    }
    let Ok(v) = serde_json::from_str::<Value>(&body) else {
        merged.status = "error".to_string();
        merged
            .errors
            .push("la respuesta de la API no es JSON".to_string());
        return merged;
    };
    let channels = v.as_array().cloned().unwrap_or_default();
    merged.schema = json!({ "channels": channels.len() });
    for ch in channels.iter().take(limit.clamp(1, 200)) {
        let id = ch.get("id").and_then(|x| x.as_str()).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let name = ch
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let (st, body2) = device_curl(
            &discord_messages_url(id, &cursor.last_id),
            &[
                ("Authorization", token.as_str()),
                ("User-Agent", user_agent().as_str()),
            ],
        );
        if st != 200 {
            merged
                .errors
                .push(format!("HTTP {} en el canal {}", st, id));
            continue;
        }
        let sub = parse_discord_api_messages(&body2, id, &name, cursor);
        merged.conversations.extend(sub.conversations);
    }
    if merged.conversations.is_empty() && merged.errors.is_empty() {
        merged.status = "parcial".to_string();
        merged
            .notes
            .push("no hay mensajes nuevos desde el cursor".to_string());
    }
    merged
}

/// Grok web pull (same pattern as `sync_web.rs`).
pub fn pull_grok(cursor: &Cursor, limit: usize) -> AdapterReport {
    let mut merged = AdapterReport {
        service: "grok".to_string(),
        origin: Origin::WebApi,
        access: AccessLevel::Metadatos,
        status: "ok".to_string(),
        ..Default::default()
    };

    let Some(cookie) = grok_session_cookie() else {
        merged.status = "sin_acceso".to_string();
        merged.notes.push(
            "no hay sesión de Grok: las cookies de Chrome están cifradas por \
             el AndroidKeyStore (no exportables ni con root). Hace falta el \
             hook de Frida (`assets/frida_chrome_cookies.js`) o la exportación \
             oficial de Grok"
                .to_string(),
        );
        return merged;
    };

    // UNVERIFIED: internal grok.com endpoint (see catalog).
    let (status, body) = device_curl(
        GROK_ENDPOINTS[0].1,
        &[
            ("Cookie", cookie.as_str()),
            ("User-Agent", user_agent().as_str()),
        ],
    );
    if status != 200 {
        merged.status = "sin_acceso".to_string();
        merged
            .errors
            .push(format!("HTTP {} en {}", status, GROK_ENDPOINTS[0].1));
        merged.notes.push(
            "endpoint NO VERIFICADO: hay que medirlo en el móvil (ver las \
             órdenes de `measure` del catálogo)"
                .to_string(),
        );
        return merged;
    }
    let Ok(v) = serde_json::from_str::<Value>(&body) else {
        merged.status = "error".to_string();
        merged
            .errors
            .push("la respuesta de Grok no es JSON".to_string());
        return merged;
    };
    let convs = v
        .get("conversations")
        .and_then(|c| c.as_array())
        .cloned()
        .or_else(|| v.as_array().cloned())
        .unwrap_or_default();
    merged.schema = json!({ "conversations": convs.len() });
    let mut total = 0usize;
    for c in convs.iter().take(limit.clamp(1, 500)) {
        let id = c
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let title = c
            .get("title")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let mut msgs: Vec<ChatMessage> = vec![];
        if let Some(arr) = c.get("messages").and_then(|m| m.as_array()) {
            for m in arr {
                let body = m
                    .get("content")
                    .or_else(|| m.get("text"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                if body.trim().is_empty() {
                    continue;
                }
                let author = m
                    .get("role")
                    .or_else(|| m.get("author"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("user")
                    .to_string();
                let ts = m.get("timestamp").and_then(|x| x.as_f64()).unwrap_or(0.0) as i64;
                let mid = m
                    .get("id")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| synthetic_message_id(ts, &author, &body));
                if !is_newer_than_cursor(ts, &mid, cursor) {
                    continue;
                }
                msgs.push(ChatMessage {
                    id: mid,
                    ts,
                    author,
                    text: body,
                    kind: "texto".to_string(),
                    verified: true,
                });
            }
        }
        if msgs.is_empty() {
            continue;
        }
        sort_messages(&mut msgs);
        total += msgs.len();
        merged.conversations.push(Conversation {
            service: "grok".to_string(),
            conversation_id: id,
            account: String::new(),
            title,
            messages: msgs,
            origin: Origin::WebApi,
            access: AccessLevel::Completo,
            updated_at: 0,
            source: GROK_ENDPOINTS[0].1.to_string(),
            note: String::new(),
        });
    }
    if total > 0 {
        merged.access = AccessLevel::Completo;
    } else {
        merged.status = "parcial".to_string();
    }
    merged
}

/// Plaintext cookies from the Grok app WebView.
///
/// It is the same criterion as `sync_web.rs`: only cookies are valid **in
/// clear**; those encrypted by the AndroidKeyStore need the Frida hook.
fn grok_session_cookie() -> Option<String> {
    let db_path = format!(
        "/{}/app_webview/Default/Cookies",
        crate::effective_config::string_de("conversations.grok_package", GROK_PACKAGE)
    );
    let bytes = device_read_bytes(&db_path, 16 * 1024 * 1024).ok()?;
    let path = temp_db_file(&bytes, "grok_cookies").ok()?;
    let out = chromium_cookies(&path);
    let _ = fs::remove_file(&path);
    if out.is_empty() {
        None
    } else {
        Some(out.join("; "))
    }
}

/// Extracts PLAINTEXT cookies from a Chromium DB.
pub fn chromium_cookies(path: &Path) -> Vec<String> {
    let Ok(conn) = open_ro(path) else {
        return vec![];
    };
    let sql = "SELECT name, value FROM cookies WHERE encrypted_value IS NULL OR length(encrypted_value) = 0";
    let Ok(mut st) = conn.prepare(sql) else {
        return vec![];
    };
    let Ok(mut rows) = st.query_map([], |row| {
        let n = cell_text(row, 0).unwrap_or_default();
        let v = cell_text(row, 1).unwrap_or_default();
        Ok::<String, rusqlite::Error>(format!("{}={}", n, v))
    }) else {
        return vec![];
    };
    let mut out = vec![];
    while let Some(Ok(c)) = rows.next() {
        if c.len() > 2 {
            out.push(c);
        }
    }
    out
}

/// Pull of an AI service via its local engine (`crate::sync`).
fn pull_ai_local(service: &str, cursor: &Cursor) -> AdapterReport {
    match run_extractor(service) {
        Ok(items) => {
            let mut convs: Vec<Conversation> = vec![];
            for v in items {
                if let Some(c) = from_sync_conversation(&v, service, Origin::LocalDb) {
                    // Incremental: only what is new from the cursor.
                    let fresh: Vec<ChatMessage> = c
                        .messages
                        .iter()
                        .filter(|m| is_newer_than_cursor(m.ts, &m.id, cursor))
                        .cloned()
                        .collect();
                    if fresh.is_empty() {
                        continue;
                    }
                    let mut c2 = c.clone();
                    c2.updated_at = fresh.iter().map(|m| m.ts).max().unwrap_or(0);
                    c2.messages = fresh;
                    convs.push(c2);
                }
            }
            let n = convs.iter().map(|c| c.verified_messages()).sum::<usize>();
            AdapterReport {
                service: service.to_string(),
                origin: Origin::LocalDb,
                access: if n > 0 {
                    AccessLevel::Completo
                } else {
                    AccessLevel::Metadatos
                },
                status: if n > 0 { "ok" } else { "parcial" }.to_string(),
                conversations: convs,
                schema: json!({ "motor": "crate::sync::run_sync" }),
                notes: vec![],
                errors: vec![],
                source: "sync_extract.py".to_string(),
                data: Value::Null,
            }
        }
        Err(e) => AdapterReport::sin_acceso(service, Origin::LocalDb, &e),
    }
}

/// Pull of an AI service via its web engine (`crate::sync_web`).
fn pull_ai_web(service: &str, cursor: &Cursor) -> AdapterReport {
    let res = crate::sync_web::web_pull(Some(vec![service.to_string()]));
    let errors: Vec<String> = res
        .get("errors")
        .and_then(|e| e.as_array())
        .map(|arr| {
            arr.iter()
                .map(|e| {
                    format!(
                        "{}: {}",
                        e.get("service").and_then(|x| x.as_str()).unwrap_or("?"),
                        e.get("error").and_then(|x| x.as_str()).unwrap_or("?")
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    // `web_pull` saves to `sync.rs` store; here you read it back to
    // convert it to the unified model (so the extractor is NOT duplicated).
    let mut convs: Vec<Conversation> = vec![];
    let listing = crate::sync::list_conversations(Some(service), None, 1000);
    if let Some(items) = listing.get("conversations").and_then(|c| c.as_array()) {
        for it in items {
            let id = it.get("id").and_then(|x| x.as_str()).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let full = crate::sync::get_conversation(service, id, None);
            if let Some(c) = full.get("conversation") {
                if let Some(c) = from_sync_conversation(c, service, Origin::WebApi) {
                    let fresh: Vec<ChatMessage> = c
                        .messages
                        .iter()
                        .filter(|m| is_newer_than_cursor(m.ts, &m.id, cursor))
                        .cloned()
                        .collect();
                    if fresh.is_empty() {
                        continue;
                    }
                    let mut c2 = c.clone();
                    c2.updated_at = fresh.iter().map(|m| m.ts).max().unwrap_or(0);
                    c2.messages = fresh;
                    convs.push(c2);
                }
            }
        }
    }
    let n = convs.iter().map(|c| c.verified_messages()).sum::<usize>();
    AdapterReport {
        service: service.to_string(),
        origin: Origin::WebApi,
        access: if n > 0 {
            AccessLevel::Completo
        } else {
            AccessLevel::Metadatos
        },
        status: if n > 0 {
            "ok".to_string()
        } else if errors.is_empty() {
            "parcial".to_string()
        } else {
            "sin_acceso".to_string()
        },
        conversations: convs,
        schema: json!({ "motor": "crate::sync_web::web_pull" }),
        notes: vec![],
        errors,
        source: "sync_web.rs".to_string(),
        data: Value::Null,
    }
}

// ========================================================================= //
// 14. High-level API
// ========================================================================= //

/// Lists the service catalog (for `list` and MCP).
pub fn list_services() -> Value {
    let items: Vec<Value> = catalog()
        .iter()
        .map(|s| {
            json!({
                "service": s.service,
                "label": s.label,
                "kind": format!("{:?}", s.kind),
                "origin": s.origin.as_str(),
                "access": s.access.as_str(),
                "data_source": s.data_source,
                "schema": s.schema,
                "route": s.route,
                "missing": s.missing,
                "measure": s.measure,
            })
        })
        .collect();
    json!({ "ok": true, "services": items, "count": items.len() })
}

/// Pull a service and merge the result into the store.
pub fn pull(service: &str) -> Value {
    let Some(spec) = spec(service) else {
        return json!({
            "ok": false,
            "error": "servicio_desconocido",
            "hint": "use `list` to see the services",
            "services": service_names(),
        });
    };
    let cursor = cursor_for(service);
    let limit = 5000usize;
    let report = match spec.kind {
        ServiceKind::LocalDb => match service {
            "telegram" => pull_telegram(&cursor, limit),
            "whatsapp" | "whatsapp_business" => pull_whatsapp(&cursor, limit),
            _ => AdapterReport::sin_acceso(service, spec.origin, "sin adaptador local"),
        },
        ServiceKind::Notifications => match service {
            "signal" => pull_signal(&cursor, limit),
            _ => AdapterReport::sin_acceso(service, spec.origin, "sin adaptador de notificaciones"),
        },
        ServiceKind::WebApi => match service {
            "discord" => pull_discord(&cursor, limit),
            "grok" => pull_grok(&cursor, limit),
            _ => AdapterReport::sin_acceso(service, spec.origin, "sin adaptador web"),
        },
        ServiceKind::Export => AdapterReport::sin_acceso(
            service,
            spec.origin,
            "la exportación se ingesta con `md-sync-chats ingest <fichero>`",
        ),
        ServiceKind::AiLocal => pull_ai_local(service, &cursor),
        ServiceKind::AiWeb => pull_ai_web(service, &cursor),
    };

    // Idempotent merge by `service::conversation_id::message_id`.
    let mut store = load_store();
    let stats = merge_all(&mut store, report.conversations.clone());
    let _ = save_store(&store);

    // Cursor: advance with what was actually consumed.
    let all_msgs: Vec<ChatMessage> = report
        .conversations
        .iter()
        .flat_map(|c| c.messages.clone())
        .collect();
    let next = advance_cursor(service, &cursor, &all_msgs);
    let _ = save_cursor(&next);

    json!({
        "ok": report.status != "error",
        "service": service,
        "status": report.status,
        "origin": report.origin.as_str(),
        "access": report.access.as_str(),
        "conversations": report.conversations.len(),
        "messages": report.messages(),
        "added": stats.added,
        "updated": stats.updated,
        "new_messages": stats.new_messages,
        "repeated_messages": stats.repeated_messages,
        "cursor": {
            "last_ts": next.last_ts,
            "last_id": next.last_id,
            "updated_at": next.updated_at,
        },
        "schema": report.schema,
        "notes": report.notes,
        "errors": report.errors,
        "items": report.conversations,
    })
}

/// Ingests an official export (Discord, Grok, ChatGPT, ...).
///
/// Format detection is the same as that used by `sync_web.rs`; here it is
/// wraps it in the unified model (with `origin` and `access`).
///
/// The file can be on the system where the binary runs **or** on the
/// device (if not local, read via `root_exec`).
pub fn ingest_export(path: &str) -> Value {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => match read_device_file(path) {
            Some(t) => t,
            None => {
                return json!({
                    "ok": false,
                    "error": "no_se_puede_leer",
                    "hint": format!("{}: {}", path, e),
                })
            }
        },
    };
    let head: String = text.chars().take(4000).collect();
    let report = if head.contains("channels") && head.contains("messages") {
        parse_discord_export(&text, &Cursor::default(), 5000)
    } else if head.contains("conversations") || head.contains("\"messages\"") {
        parse_grok_export(&text, &Cursor::default(), 5000)
    } else if let Some(fmt) = crate::sync_web::detect_export_format("conversations.json", &head) {
        let convs = crate::sync_web::parse_export(&text, fmt);
        let mut out = vec![];
        for c in convs {
            let svc = c
                .get("service")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if let Some(u) = from_sync_conversation(&c, &svc, Origin::Export) {
                out.push(u);
            }
        }
        AdapterReport {
            service: svc_name(&out),
            origin: Origin::Export,
            access: AccessLevel::Completo,
            status: "ok".to_string(),
            conversations: out,
            schema: json!({ "formato": fmt }),
            notes: vec![],
            errors: vec![],
            source: format!("export:{}", path),
            data: Value::Null,
        }
    } else {
        return json!({
            "ok": false,
            "error": "formato_desconocido",
            "hint": "it does not look like a Discord, Grok, ChatGPT or Takeout export",
        });
    };

    let mut store = load_store();
    let stats = merge_all(&mut store, report.conversations.clone());
    let _ = save_store(&store);
    json!({
        "ok": true,
        "path": path,
        "origin": report.origin.as_str(),
        "access": report.access.as_str(),
        "conversations": report.conversations.len(),
        "messages": report.messages(),
        "added": stats.added,
        "updated": stats.updated,
        "new_messages": stats.new_messages,
    })
}

fn svc_name(convs: &[Conversation]) -> String {
    convs
        .first()
        .map(|c| c.service.clone())
        .unwrap_or_else(|| "desconocido".to_string())
}

/// Read a text file from the device (if it is not local).
fn read_device_file(path: &str) -> Option<String> {
    if !path.starts_with('/') || path.contains("..") {
        return None;
    }
    let cmd = format!(
        "head -c 8000000 {} | base64 -w 0",
        crate::android::sh_quote(path)
    );
    let r = device_shell(&cmd, 120_000);
    if r.stdout.trim().is_empty() {
        return None;
    }
    let bytes = decode_base64_bytes(r.stdout.trim())?;
    String::from_utf8(bytes).ok()
}

/// Chat store status.
pub fn status() -> Value {
    let store = load_store();
    let cursors = load_cursors();
    let mut per_service: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    for c in store.values() {
        let e = per_service.entry(c.service.clone()).or_insert((0, 0, 0));
        e.0 += 1;
        e.1 += c.verified_messages();
        e.2 += c.messages.len();
    }
    let mut services = serde_json::Map::new();
    let mut total_c = 0usize;
    let mut total_m = 0usize;
    for (svc, (c, m, raw)) in &per_service {
        services.insert(
            svc.clone(),
            json!({
                "conversations": c,
                "messages": m,
                "messages_raw": raw,
            }),
        );
        total_c += c;
        total_m += m;
    }
    let mut cats = serde_json::Map::new();
    for s in catalog() {
        let cursor = cursors.get(s.service).cloned();
        cats.insert(
            s.service.to_string(),
            json!({
                "label": s.label,
                "origin": s.origin.as_str(),
                "access": s.access.as_str(),
                "missing": s.missing,
                "cursor": cursor,
                "in_store": per_service.get(s.service).map(|e| e.0).unwrap_or(0),
            }),
        );
    }
    json!({
        "ok": true,
        "store": store_dir().to_string_lossy(),
        "services": Value::Object(services),
        "catalog": Value::Object(cats),
        "total_conversations": total_c,
        "total_messages": total_m,
        "discord_token": if read_discord_token().is_some() { "presente" } else { "ausente" },
    })
}

/// Lists the conversations in the store (with their origin and level).
pub fn list_conversations(service: Option<&str>, limit: usize) -> Value {
    let store = load_store();
    let mut items: Vec<Value> = store
        .values()
        .filter(|c| match service {
            Some(s) => c.service == s,
            None => true,
        })
        .map(|c| {
            json!({
                "service": c.service,
                "conversation_id": c.conversation_id,
                "title": c.title,
                "messages": c.verified_messages(),
                "origin": c.origin.as_str(),
                "access": c.access.as_str(),
                "updated_at": c.updated_at,
                "source": c.source,
                "note": c.note,
            })
        })
        .collect();
    items.sort_by(|a, b| {
        let ta = a["updated_at"].as_i64().unwrap_or(0);
        let tb = b["updated_at"].as_i64().unwrap_or(0);
        tb.cmp(&ta)
    });
    let total = items.len();
    items.truncate(limit.clamp(1, 1000));
    json!({
        "ok": true,
        "total": total,
        "returned": items.len(),
        "conversations": items,
    })
}

/// Returns a complete conversation from the store.
pub fn get_conversation(service: &str, conversation_id: &str) -> Value {
    let store = load_store();
    match store.get(&conversation_key(service, conversation_id)) {
        Some(c) => json!({ "ok": true, "conversation": c }),
        None => json!({
            "ok": false,
            "error": "no_encontrada",
            "hint": "that conversation does not exist in the chat store",
        }),
    }
}

/// Migrate conversations from the `sync.rs` store to the unified model.
///
/// It serves what was already synchronized before this module existed (the apps
/// of AI) without downloading it again from the device.
pub fn migrate_legacy() -> Value {
    let mut out: Vec<Conversation> = vec![];
    for service in crate::sync::SERVICES {
        let listing = crate::sync::list_conversations(Some(service), None, 1000);
        if let Some(items) = listing.get("conversations").and_then(|c| c.as_array()) {
            for it in items {
                let id = it.get("id").and_then(|x| x.as_str()).unwrap_or("");
                if id.is_empty() {
                    continue;
                }
                let full = crate::sync::get_conversation(service, id, None);
                if let Some(c) = full.get("conversation") {
                    if let Some(u) = from_sync_conversation(c, service, Origin::LocalDb) {
                        out.push(u);
                    }
                }
            }
        }
    }
    let migrated = out.len();
    let mut store = load_store();
    let stats = merge_all(&mut store, out);
    let _ = save_store(&store);
    json!({
        "ok": true,
        "migrated": migrated,
        "added": stats.added,
        "updated": stats.updated,
        "new_messages": stats.new_messages,
    })
}

// ========================================================================= //
// 15. MCP definitions
// ========================================================================= //

/// MCP tools for the chat engine.
///
/// Web and MCP ALWAYS receive `origin` and `access` on every conversation
/// so they can distinguish a real message from a notification or an
/// encrypted gap.
pub fn tool_definitions() -> Value {
    let services: Vec<&str> = service_names();
    json!([
        {
            "name": "sync_chats_pull",
            "description": "Synchronises the conversations of one service (WhatsApp, Telegram, Signal, Discord, Grok, ...) with its real origin (local_db/web_api/export/notificaciones) and its access level (completo/metadatos/cifrado_no_descifrado). Incremental: it only downloads what is new since the service cursor. Encrypted stores are reported as `cifrado_no_descifrado` WITHOUT inventing messages.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "enum": services },
                    "limit": { "type": "integer", "default": 5000, "maximum": 20000 }
                },
                "required": ["service"]
            }
        },
        {
            "name": "sync_chats_status",
            "description": "Status of the chat store: conversations and messages per service, incremental cursor of each service and whether the Discord token is present.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "sync_chats_list",
            "description": "Lists the synchronized conversations with their origin (local_db/web_api/export/notificaciones), their access level and the number of verified messages.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string" },
                    "limit": { "type": "integer", "default": 50, "maximum": 1000 }
                }
            }
        },
        {
            "name": "sync_chats_catalog",
            "description": "Catalog of services: where the data is, the real measured schema, the access path, the maximum level and what is missing to reach the full level.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "sync_chats_conversation",
            "description": "Returns a full conversation (service + conversation_id) with its messages, its origin and its access level.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string" },
                    "conversation_id": { "type": "string" }
                },
                "required": ["service", "conversation_id"]
            }
        },
        {
            "name": "sync_chats_ingest_export",
            "description": "Ingests an official export (Discord messages.json, Grok, ChatGPT conversations.json, Google Takeout) into the chat store.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        }
    ])
}

/// Dispatches chat tools.
pub fn dispatch(name: &str, args: &Value) -> Option<Value> {
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let n = |k: &str| args.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    match name {
        "sync_chats_pull" => {
            let svc = s("service");
            if svc.is_empty() {
                return Some(json!({ "ok": false, "error": "falta_service" }));
            }
            Some(pull(&svc))
        }
        "sync_chats_status" => Some(status()),
        "sync_chats_list" => {
            let svc = s("service");
            Some(list_conversations(
                if svc.is_empty() {
                    None
                } else {
                    Some(svc.as_str())
                },
                if n("limit") == 0 { 50 } else { n("limit") },
            ))
        }
        "sync_chats_catalog" => Some(list_services()),
        "sync_chats_conversation" => Some(get_conversation(&s("service"), &s("conversation_id"))),
        "sync_chats_ingest_export" => Some(ingest_export(&s("path"))),
        _ => None,
    }
}

// ========================================================================= //
// 16. Documentation generated from the catalog
// ========================================================================= //

/// Generates the documentation table (`docs/SYNC_CHATS_POR_SERVICIO.md`).
///
/// It is generated from the catalog so that the doc and the code are not separated.
pub fn catalog_markdown() -> String {
    let mut out = String::new();
    out.push_str("| Servicio | Dónde están los datos | Esquema real medido | Vía de acceso | Nivel | Qué falta |\n");
    out.push_str("|---|---|---|---|---|---|\n");
    for s in catalog() {
        out.push_str(&format!(
            "| **{}** (`{}`) | {} | {} | {} | `{}` | {} |\n",
            s.label,
            s.service,
            s.schema.replace('\n', " ").replace("|", "\\|"),
            s.data_source.replace('\n', " ").replace("|", "\\|"),
            s.route.replace('\n', " ").replace("|", "\\|"),
            s.access.as_str(),
            s.missing.replace('\n', " ").replace("|", "\\|"),
        ));
    }
    out
}

/// Measurement commands (per service) in code block format.
pub fn measure_markdown() -> String {
    let mut out = String::new();
    for s in catalog() {
        out.push_str(&format!("### {}\n\n```bash\n", s.label));
        for m in s.measure {
            out.push_str(m);
            out.push('\n');
        }
        out.push_str("```\n\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MEASURED (2026-12-04, RE campaign fleet): the temp filename carried
    /// temporary carried the hash of the LENGTH of the bytes, so two
    /// DIFFERENT databases of the same size (and the same tag) shared ONE
    /// file: one could read the data of the other, or overwrite it while the
    /// other still had it open.
    /// MEASURED (2026-12-04, batch 1): with a symlink planted at the temp
    /// name of the temporary, the old `fs::write` wrote OVER the victim.  Now
    /// the copy refuses to open the name and the victim stays intact.
    #[test]
    fn un_enlace_plantado_no_pisa_la_victima() {
        let dir = std::env::temp_dir().join(format!("md-symlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the directory of the test");
        let victima = dir.join("victima.txt");
        std::fs::write(&victima, b"intacto").expect("the victim");
        let enlace = dir.join("temporal.db");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&victima, &enlace).expect("the planted symlink");
        #[cfg(not(unix))]
        let _ = &enlace;
        let r = escribe_nuevo(&enlace, b"pisado");
        assert!(
            r.is_err(),
            "the copy must refuse to write through the symlink"
        );
        assert_eq!(
            std::fs::read(&victima).expect("the victim"),
            b"intacto".to_vec(),
            "the victim must stay intact"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dos_bases_distintas_del_mismo_tamano_no_comparten_temporal() {
        let a = vec![1u8; 4096];
        let mut b = vec![2u8; 4096];
        b[0] = 3;
        let pa = temp_db_file(&a, "telegram").expect("the copy of the first database");
        let pb = temp_db_file(&b, "telegram").expect("the copy of the second database");
        assert_ne!(
            pa, pb,
            "two databases of the same size must not share the temporary file"
        );
        assert_eq!(std::fs::read(&pa).expect("the first copy").len(), 4096);
        assert_eq!(std::fs::read(&pb).expect("the second copy").len(), 4096);
        assert_ne!(
            std::fs::read(&pa).expect("the first copy"),
            std::fs::read(&pb).expect("the second copy"),
            "each copy keeps ITS OWN data"
        );
        let _ = std::fs::remove_file(&pa);
        let _ = std::fs::remove_file(&pb);
    }

    /// The hash of the CONTENT: the same bytes, the same hash.
    #[test]
    fn el_hash_es_del_contenido_y_no_del_tamano() {
        assert_eq!(short_hash_bytes(b"hola"), short_hash_bytes(b"hola"));
        assert_ne!(short_hash_bytes(b"hola"), short_hash_bytes(b"holb"));
        assert_ne!(
            short_hash_bytes(b"hola"),
            short_hash_bytes(b"hola "),
            "one byte more is another content"
        );
    }

    // ------------------------------------------------------------- fixtures --

    /// Create a minimal Telegram DB with the actual measured schema.
    fn fixture_telegram_db(path: &Path) {
        let conn = Connection::open(path).expect("debe abrir la BD de prueba");
        conn.execute_batch(
            "CREATE TABLE messages (
                uid INTEGER PRIMARY KEY,
                chat_id INTEGER,
                from_id INTEGER,
                date INTEGER,
                message TEXT
             );
             CREATE TABLE chats (
                chat_id INTEGER,
                title TEXT
             );
             CREATE TABLE users (
                user_id INTEGER,
                first_name TEXT
             );
             CREATE TABLE info (
                key TEXT,
                value TEXT
             );
             INSERT INTO info VALUES ('user_id', '7');
             INSERT INTO users VALUES (7, 'Yo');
             INSERT INTO users VALUES (9, 'Ana');
             INSERT INTO chats VALUES (42, 'Ana');
             INSERT INTO messages VALUES (1, 42, 9, 1700000000, 'hola');
             INSERT INTO messages VALUES (2, 42, 7, 1700000060, 'hola Ana');
             INSERT INTO messages VALUES (3, 42, 9, 1700000120, '¿que tal?');
            ",
        )
        .expect("debe crear el esquema");
    }

    fn fixture_path(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "md_sync_chats_test_{}_{}.db",
            tag,
            std::process::id()
        ));
        p
    }

    /// Creates a minimal `wa.db` (unencrypted): contacts + chats.
    fn fixture_whatsapp_db(path: &Path) {
        let conn = Connection::open(path).expect("debe abrir la BD de prueba");
        conn.execute_batch(
            "CREATE TABLE wa_contacts (jid TEXT, display_name TEXT, number TEXT);
             CREATE TABLE wa_chats (jid TEXT, unread_count INTEGER, message_count INTEGER,
                 last_message_time INTEGER);
             INSERT INTO wa_contacts VALUES ('34600111222@s.whatsapp.net', 'Ana', '34600111222');
             INSERT INTO wa_contacts VALUES ('34600999888@s.whatsapp.net', 'Luis', '34600999888');
             INSERT INTO wa_chats VALUES ('34600111222@s.whatsapp.net', 3, 12, 1700000000);",
        )
        .expect("debe crear el esquema");
    }

    /// Minimal `dumpsys notification` dump (real format).
    const DUMPSYS_FIXTURE: &str = r#"NotificationRecord(0x1234: pkg=com.whatsapp user=android uid=10123)
    extras={
      android.title=String (Ana)
      android.text=String (hola, ¿estás?)
    }
    postTime=11-20 12:34:56.789
    NotificationRecord(0x5678: pkg=org.thoughtcrime.securesms user=android uid=10456)
    extras={
      android.title=String (Luis)
      android.text=String (mañana a las 10)
    }
    postTime=11-20 13:00:00.000
"#;

    const DISCORD_EXPORT_FIXTURE: &str = r#"{
      "channels": [
        {
          "id": "111222333",
          "name": "general",
          "type": "GuildTextChat",
          "guild": { "id": "999", "name": "MegaDaemon" },
          "messages": [
            {"id": "1001", "timestamp": "2024-01-02T03:04:05.000+00:00",
             "content": "hola discord", "author": {"id": "5", "username": "ana"}},
            {"id": "1002", "timestamp": "2024-01-02T03:05:05.000+00:00",
             "content": "hola de nuevo", "author": {"id": "6", "username": "luis"}}
          ]
        }
      ]
    }"#;

    // --------------------------------------------------------------- model --

    #[test]
    fn los_nombres_de_origen_y_nivel_son_los_establecidos() {
        assert_eq!(Origin::LocalDb.as_str(), "local_db");
        assert_eq!(Origin::WebApi.as_str(), "web_api");
        assert_eq!(Origin::Export.as_str(), "export");
        assert_eq!(Origin::Notifications.as_str(), "notificaciones");
        assert_eq!(AccessLevel::Completo.as_str(), "completo");
        assert_eq!(AccessLevel::Metadatos.as_str(), "metadatos");
        assert_eq!(
            AccessLevel::CifradoNoDescifrado.as_str(),
            "cifrado_no_descifrado"
        );
        assert_eq!(Origin::parse("notificaciones"), Some(Origin::Notifications));
        assert_eq!(
            AccessLevel::parse("cifrado_no_descifrado"),
            Some(AccessLevel::CifradoNoDescifrado)
        );
        assert_eq!(Origin::parse("inventado"), None);
    }

    #[test]
    fn la_clave_de_mensaje_es_servicio_conversacion_mensaje() {
        assert_eq!(
            message_key("telegram", "chat_42", "7"),
            "telegram::chat_42::7"
        );
        assert_ne!(
            message_key("telegram", "chat_42", "7"),
            message_key("whatsapp", "chat_42", "7")
        );
    }

    #[test]
    fn el_nivel_de_acceso_sube_pero_no_baja_al_fusionar() {
        let meta = Conversation {
            service: "signal".into(),
            conversation_id: "c1".into(),
            account: String::new(),
            title: "Luis".into(),
            messages: vec![],
            origin: Origin::Notifications,
            access: AccessLevel::Metadatos,
            updated_at: 0,
            source: String::new(),
            note: String::new(),
        };
        let mut full = meta.clone();
        full.access = AccessLevel::Completo;
        full.origin = Origin::LocalDb;
        let merged = merge_conversation(Some(meta.clone()), full.clone());
        assert_eq!(merged.access, AccessLevel::Completo);
        assert_eq!(merged.origin, Origin::LocalDb);

        // And vice versa: a partial pull DOES NOT degrade an entire conversation.
        let merged2 = merge_conversation(Some(full.clone()), meta.clone());
        assert_eq!(merged2.access, AccessLevel::Completo);
    }

    #[test]
    fn el_merge_es_idempotente_por_mensaje() {
        let conv = Conversation {
            service: "telegram".into(),
            conversation_id: "chat_42".into(),
            account: String::new(),
            title: "Ana".into(),
            messages: vec![ChatMessage {
                id: "1".into(),
                ts: 10,
                author: "peer".into(),
                text: "hola".into(),
                kind: "texto".into(),
                verified: true,
            }],
            origin: Origin::LocalDb,
            access: AccessLevel::Completo,
            updated_at: 10,
            source: String::new(),
            note: String::new(),
        };
        let mut store = BTreeMap::new();
        let s1 = merge_all(&mut store, vec![conv.clone()]);
        assert_eq!(s1.added, 1);
        assert_eq!(s1.new_messages, 1);

        // Second merge of the SAME content: nothing is duplicated.
        let s2 = merge_all(&mut store, vec![conv.clone()]);
        assert_eq!(s2.added, 0);
        assert_eq!(s2.updated, 1);
        assert_eq!(s2.new_messages, 0);
        assert_eq!(s2.repeated_messages, 1);
        assert_eq!(store.len(), 1);
        assert_eq!(store.get("telegram::chat_42").unwrap().messages.len(), 1);
    }

    #[test]
    fn el_cursor_solo_deja_pasar_lo_nuevo() {
        let cursor = Cursor {
            service: "telegram".into(),
            last_ts: 100,
            last_id: "5".into(),
            ..Default::default()
        };
        assert!(is_newer_than_cursor(101, "1", &cursor));
        assert!(!is_newer_than_cursor(100, "5", &cursor));
        assert!(!is_newer_than_cursor(100, "4", &cursor));
        assert!(is_newer_than_cursor(100, "6", &cursor));
        assert!(!is_newer_than_cursor(99, "9", &cursor));

        // Empty cursor: everything is new.
        let empty = Cursor::default();
        assert!(is_newer_than_cursor(0, "", &empty));
    }

    #[test]
    fn el_cursor_avanza_con_el_mensaje_mas_reciente() {
        let cursor = Cursor::default();
        let msgs = vec![
            ChatMessage {
                id: "1".into(),
                ts: 10,
                ..Default::default()
            },
            ChatMessage {
                id: "2".into(),
                ts: 20,
                ..Default::default()
            },
            ChatMessage {
                id: "3".into(),
                ts: 20,
                ..Default::default()
            },
        ];
        let next = advance_cursor("telegram", &cursor, &msgs);
        assert_eq!(next.last_ts, 20);
        assert_eq!(next.last_id, "3");
    }

    // ------------------------------------------------------- telegram --

    #[test]
    fn telegram_lee_el_fixture_y_mapea_chat_y_mensajes() {
        let path = fixture_path("tg");
        let _ = fs::remove_file(&path);
        fixture_telegram_db(&path);
        let cursor = Cursor::default();
        let rep = telegram_from_path(&path, &cursor, 100);
        assert_eq!(rep.status, "ok");
        assert_eq!(rep.access, AccessLevel::Completo);
        assert_eq!(rep.conversations.len(), 1);
        let c = &rep.conversations[0];
        assert_eq!(c.service, "telegram");
        assert_eq!(c.conversation_id, "chat_42");
        assert_eq!(c.title, "Ana");
        assert_eq!(c.origin, Origin::LocalDb);
        assert_eq!(c.messages.len(), 3);
        // The first was written by the peer (Ana), the second by the user.
        assert_eq!(c.messages[0].author, "Ana");
        assert_eq!(c.messages[0].text, "hola");
        assert_eq!(c.messages[1].author, "user");
        assert_eq!(c.messages[1].ts, 1700000060);
        assert!(c.messages.iter().all(|m| m.verified));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn telegram_es_incremental_con_el_cursor() {
        let path = fixture_path("tg2");
        let _ = fs::remove_file(&path);
        fixture_telegram_db(&path);

        // First pass: everything.
        let rep = telegram_from_path(&path, &Cursor::default(), 100);
        assert_eq!(rep.messages(), 3);

        // Second cursor pass on the last message: nothing new.
        let cursor = Cursor {
            service: "telegram".into(),
            last_ts: 1700000120,
            last_id: "3".into(),
            ..Default::default()
        };
        let rep2 = telegram_from_path(&path, &cursor, 100);
        assert_eq!(rep2.messages(), 0);

        // Middle cursor: only the last message.
        let cursor2 = Cursor {
            service: "telegram".into(),
            last_ts: 1700000060,
            last_id: "2".into(),
            ..Default::default()
        };
        let rep3 = telegram_from_path(&path, &cursor2, 100);
        assert_eq!(rep3.messages(), 1);
        assert_eq!(rep3.conversations[0].messages[0].text, "¿que tal?");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn una_bd_cifrada_no_devuelve_mensajes_inventados() {
        // 32 bytes that are NOT the SQLite header (= SQLCipher).
        let cifrado = vec![0xABu8; 32];
        assert_eq!(classify_db(&cifrado), DbState::Encrypted);
        let rep = telegram_from_bytes(&cifrado, &Cursor::default(), 10);
        assert_eq!(rep.status, "cifrado");
        assert_eq!(rep.access, AccessLevel::CifradoNoDescifrado);
        assert_eq!(rep.conversations.len(), 0);
        assert_eq!(rep.messages(), 0);
        assert!(!rep.notes.is_empty());
    }

    // ------------------------------------------------------- whatsapp --

    #[test]
    fn whatsapp_detecta_el_almacen_cifrado_y_no_inventa_mensajes() {
        let cifrado = vec![0x5Au8; 64];
        let rep = whatsapp_metadata_from_bytes(&cifrado, 10);
        assert_eq!(rep.access, AccessLevel::CifradoNoDescifrado);
        assert_eq!(rep.conversations.len(), 0);
        assert_eq!(rep.messages(), 0);
    }

    #[test]
    fn whatsapp_lee_los_contactos_reales_y_no_inventa_mensajes() {
        let path = fixture_path("wa");
        let _ = fs::remove_file(&path);
        fixture_whatsapp_db(&path);
        let rep = whatsapp_metadata_from_path(&path, 100);
        assert_eq!(rep.status, "parcial");
        assert_eq!(rep.access, AccessLevel::Metadatos);

        // REAL contacts (wa.db contacts table).
        let contacts = rep.data["contacts"].as_array().unwrap();
        assert_eq!(contacts.len(), 2);
        assert_eq!(contacts[0]["display_name"], json!("Ana"));
        assert_eq!(contacts[0]["jid"], json!("34600111222@s.whatsapp.net"));

        // Chats are metadata: their entries are NOT verified messages.
        assert_eq!(rep.conversations.len(), 1);
        let c = &rep.conversations[0];
        assert_eq!(c.service, "whatsapp");
        assert_eq!(c.access, AccessLevel::Metadatos);
        assert_eq!(c.origin, Origin::LocalDb);
        assert_eq!(c.messages.len(), 1);
        assert!(
            !c.messages[0].verified,
            "un contador no leídos no es un mensaje"
        );
        assert_eq!(c.verified_messages(), 0);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn las_notificaciones_son_texto_real_y_de_origen_notificaciones() {
        let convs = notifications_conversations(
            "whatsapp",
            "com.whatsapp",
            DUMPSYS_FIXTURE,
            &Cursor::default(),
        );
        assert_eq!(convs.len(), 1);
        let c = &convs[0];
        assert_eq!(c.service, "whatsapp");
        assert_eq!(c.origin, Origin::Notifications);
        assert_eq!(c.access, AccessLevel::Metadatos);
        assert_eq!(c.messages.len(), 1);
        assert_eq!(c.messages[0].kind, "notificacion");
        assert!(c.messages[0].text.contains("hola"));
        assert!(c.messages[0].verified);
        // And those of Signal, with their own package.
        let signal = notifications_conversations(
            "signal",
            "org.thoughtcrime.securesms",
            DUMPSYS_FIXTURE,
            &Cursor::default(),
        );
        assert_eq!(signal.len(), 1);
        assert_eq!(signal[0].service, "signal");
        assert!(signal[0].messages[0].text.contains("mañana"));
    }

    #[test]
    fn las_notificaciones_respetan_el_cursor() {
        // Cursor in front of everything: no notification should enter.
        let convs = notifications_conversations(
            "whatsapp",
            "com.whatsapp",
            DUMPSYS_FIXTURE,
            &Cursor {
                last_ts: 4_000_000_000,
                last_id: "z".into(),
                ..Default::default()
            },
        );
        assert_eq!(convs.len(), 0);
    }

    // --------------------------------------------------------- signal --

    #[test]
    fn signal_esta_cifrado_y_no_se_intenta_descifrar() {
        let rep = signal_db_state(&vec![0x11u8; 40], "signal.db");
        assert_eq!(rep.status, "cifrado");
        assert_eq!(rep.access, AccessLevel::CifradoNoDescifrado);
        assert_eq!(rep.conversations.len(), 0);
        assert_eq!(rep.messages(), 0);
        assert!(rep.notes[0].contains("AndroidKeyStore"));
    }

    // -------------------------------------------------------- discord --

    #[test]
    fn la_exportacion_de_discord_se_normaliza() {
        let rep = parse_discord_export(DISCORD_EXPORT_FIXTURE, &Cursor::default(), 100);
        assert_eq!(rep.status, "ok");
        assert_eq!(rep.access, AccessLevel::Completo);
        assert_eq!(rep.origin, Origin::Export);
        assert_eq!(rep.conversations.len(), 1);
        let c = &rep.conversations[0];
        assert_eq!(c.service, "discord");
        assert_eq!(c.conversation_id, "111222333");
        assert_eq!(c.title, "MegaDaemon / general");
        assert_eq!(c.messages.len(), 2);
        assert_eq!(c.messages[0].author, "ana");
        assert_eq!(c.messages[0].text, "hola discord");
        assert_eq!(c.messages[0].ts, 1704164645);
        assert_eq!(c.messages[0].id, "1001");
    }

    #[test]
    fn la_exportacion_de_discord_respeta_el_cursor() {
        let cursor = Cursor {
            last_ts: 1704164645,
            last_id: "1001".into(),
            ..Default::default()
        };
        let rep = parse_discord_export(DISCORD_EXPORT_FIXTURE, &cursor, 100);
        assert_eq!(rep.messages(), 1);
        assert_eq!(rep.conversations[0].messages[0].id, "1002");
    }

    #[test]
    fn el_token_de_discord_se_guarda_en_un_fichero_0600() {
        // MEASURED 2026-11-25 (red CI, 2nd time): this test SET
        // `MEGADAEMON_STATE_DIR`, which is process-GLOBAL ⇒ in parallel
        // another test read or deleted this same directory. Now no env var is
        // touched: test state uses per-thread temp dirs
        // (`state_dir::state_dir_de_test()`).
        let dir = std::path::PathBuf::from(crate::cockpit_server::state_dir());
        let _ = fs::remove_dir_all(&dir);

        let res = write_discord_token("token-de-prueba");
        let path = dir.join("sync_chats").join("discord_token");
        let existe = path.is_file();
        let leido = read_discord_token();
        #[cfg(unix)]
        let modo = {
            use std::os::unix::fs::PermissionsExt;
            fs::metadata(&path)
                .map(|m| m.permissions().mode() & 0o777)
                .unwrap_or(0)
        };

        assert!(res.is_ok(), "no se pudo guardar el token: {:?}", res);
        assert!(existe, "no se creó el fichero del token");
        assert_eq!(leido.as_deref(), Some("token-de-prueba"));
        #[cfg(unix)]
        assert_eq!(modo, 0o600, "el token debe ser 0600");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_url_de_mensajes_de_discord_lleva_el_cursor() {
        let url = discord_messages_url("123", "456");
        assert!(url.contains("/channels/123/messages"));
        assert!(url.contains("after=456"));
        let url2 = discord_messages_url("123", "");
        assert!(!url2.contains("after="));
    }

    // ----------------------------------------------------------- grok --

    #[test]
    fn grok_parsea_una_exportacion_y_avisa_de_los_endpoints_no_verificados() {
        let export = r#"{"conversations":[{"id":"c1","title":"Sobre Rust","messages":[
            {"role":"user","content":"hola grok","timestamp":"2024-05-06T07:08:09.000+00:00"},
            {"role":"assistant","content":"hola","timestamp":"2024-05-06T07:08:10.000+00:00"}]}]}"#;
        let rep = parse_grok_export(export, &Cursor::default(), 10);
        assert_eq!(rep.status, "ok");
        assert_eq!(rep.access, AccessLevel::Completo);
        assert_eq!(rep.conversations.len(), 1);
        assert_eq!(rep.conversations[0].messages.len(), 2);
        assert_eq!(rep.conversations[0].messages[0].author, "user");
        // The web endpoint is marked as UNVERIFIED in the catalog.
        let spec = spec("grok").unwrap();
        assert!(spec.schema.contains("NO VERIFICADO"));
    }

    // ------------------------------------------------------------- catalog --

    #[test]
    fn el_catalogo_cubre_los_cuatro_chats_y_grok() {
        for s in ["whatsapp", "telegram", "signal", "discord", "grok"] {
            assert!(spec(s).is_some(), "falta el servicio {}", s);
        }
        // Grok is the only new AI service: the rest was already there.
        assert!(spec("grok").is_some());
        for s in crate::sync::SERVICES {
            assert!(spec(s).is_some(), "falta el servicio de IA {}", s);
        }
    }

    #[test]
    fn whatsapp_y_signal_declaran_el_limite_de_cifrado() {
        assert_eq!(spec("whatsapp").unwrap().access, AccessLevel::Metadatos);
        assert_eq!(
            spec("signal").unwrap().access,
            AccessLevel::CifradoNoDescifrado
        );
        assert!(spec("signal").unwrap().missing.contains("NO se intenta"));
        assert!(spec("whatsapp")
            .unwrap()
            .missing
            .contains("AndroidKeyStore"));
    }

    #[test]
    fn cada_servicio_tiene_sus_ordenes_de_medicion() {
        for s in catalog() {
            assert!(
                !s.measure.is_empty(),
                "{} sin comandos de medición",
                s.service
            );
            for m in s.measure {
                assert!(!m.trim().is_empty());
            }
        }
    }

    #[test]
    fn la_doc_generada_tiene_una_fila_por_servicio() {
        let md = catalog_markdown();
        assert_eq!(md.matches("\n|").count(), catalog().len() + 1);
        assert!(md.contains("cifrado_no_descifrado"));
        let meas = measure_markdown();
        assert!(meas.contains("dumpsys notification --noredact"));
    }

    // ---------------------------------------------------------------- misc --

    #[test]
    fn una_conversacion_legacy_se_convierte_al_modelo_unificado() {
        let legacy = json!({
            "service": "claude",
            "id": "abc",
            "title": "Conversación",
            "updated_at": 1700000000.0,
            "source": "/data/data/com.anthropic.claude/databases/x.db",
            "messages": [
                {"role": "user", "content": "hola", "ts": 1700000000.0, "id": "m1"},
                {"role": "assistant", "content": "respuesta", "ts": 1700000001.0, "id": "m2"}
            ]
        });
        let c = from_sync_conversation(&legacy, "claude", Origin::LocalDb).unwrap();
        assert_eq!(c.service, "claude");
        assert_eq!(c.conversation_id, "abc");
        assert_eq!(c.access, AccessLevel::Completo);
        assert_eq!(c.origin, Origin::LocalDb);
        assert_eq!(c.messages.len(), 2);
        assert_eq!(c.messages[0].id, "m1");
        assert_eq!(c.messages[0].author, "user");
        assert_eq!(c.messages[0].text, "hola");
        assert_eq!(c.messages[0].kind, "texto");
    }

    #[test]
    fn el_iso8601_de_discord_se_convierte_bien() {
        assert_eq!(
            parse_iso8601("2024-01-02T03:04:05.000+00:00"),
            Some(1704164645)
        );
        assert_eq!(
            parse_iso8601("2024-01-02T04:04:05.000+01:00"),
            Some(1704164645)
        );
        assert_eq!(parse_iso8601("2024-01-02T03:04:05Z"), Some(1704164645));
        assert_eq!(parse_iso8601("no es una fecha"), None);
    }

    #[test]
    fn el_base64_propio_descodifica_bytes_binarios() {
        let b = decode_base64_bytes("aGVsbG8=").unwrap();
        assert_eq!(b, b"hello");
        // A binary that is NOT UTF-8 (encrypted BD) is also decoded.
        let raw: Vec<u8> = vec![0x00, 0x01, 0xFE, 0xFF];
        let enc = base64_encode(&raw);
        assert_eq!(decode_base64_bytes(&enc).unwrap(), raw);
    }

    fn base64_encode(data: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        out
    }
}
