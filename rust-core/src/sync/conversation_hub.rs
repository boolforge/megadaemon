// The conversation import hub: EVERY conversation the daemon can reach, in
// ONE place, ready for the search and for the digest.
//
// WHY
// ---
// MEASURED (2026-12-04, the boss): "import ALL the conversations of ALL the
// LLM/chatbot accounts automatically and act as a hub/router".
//
// The daemon already knew how to READ conversations, but every engine kept
// its own store and nothing ever brought them together:
//
// * `crate::sync` reads the AI apps of the device (ChatGPT, Claude, ...).
//   Its store is the one the SEARCH reads (`search.conversations`).
// * `crate::sync_chats` reads the chat apps (WhatsApp, Telegram, ...) and
//   the AI apps through the same engines.  Its store is the one the DIGEST
//   reads (`conversations.digest`).
// * `crate::antigravity_sessions` reads the Antigravity sessions.
// * `crate::messaging` reads the messaging of the phone.
//
// MEASURED (2026-12-04): `sync_chats::merge_all` was never called by the
// daemon (only by the `md-sync-chats` CLI), so the store the digest reads
// stayed EMPTY: the digest reported "0 conversations read" no matter how
// many chats the phone had.  This module is what fills both stores.
//
// WHAT IT DOES
// ------------
// 1. COLLECTS the conversations of every source that is within reach, in a
//    neutral model ([HubConversation]).
// 2. WRITES them into BOTH stores, so the search finds them AND the digest
//    reads them AND the agent keeps them.
// 3. REPORTS the inventory: the sources, how many conversations each one
//    has and the state of the last import.
//
// RULES
// -----
// * IDEMPOTENT: the key is `service::conversation_id` and, inside a
//   conversation, the CONTENT of the message.  Importing twice does not
//   duplicate anything.
// * HONEST: a source that cannot be read is reported as such.  Nothing is
//   invented: an encrypted chat stays empty.
// * NO NETWORK unless the source asks for it: the automatic cycle only runs
//   the offline sources.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The maximum number of messages kept per conversation.
const MAX_MESSAGES_PER_CONVERSATION: usize = 2000;

/// The maximum size of an export file read from disk (bytes).
const MAX_EXPORT_BYTES: usize = 64 * 1024 * 1024;

/// The messages that are kept per conversation (the knob decides it).
fn max_messages() -> usize {
    crate::effective_config::u64_de(
        "conversations.max_messages",
        MAX_MESSAGES_PER_CONVERSATION as u64,
    ) as usize
}

/// The size of the exports that are read from disk (the knob decides it).
fn max_export_bytes() -> usize {
    crate::effective_config::u64_de("conversations.max_export_bytes", MAX_EXPORT_BYTES as u64)
        as usize
}

/// One source of conversations the hub can import from.
#[derive(Clone, Copy, Debug)]
pub struct SourceSpec {
    /// Stable identifier (the key in the inventory and in the knobs).
    pub id: &'static str,
    /// Human readable label.
    pub label: &'static str,
    /// Where the data comes from.
    pub origin: crate::sync_chats::Origin,
    /// How much of the real content is reachable.
    pub access: crate::sync_chats::AccessLevel,
    /// `true` when reading the source needs the network.
    pub needs_network: bool,
    /// `true` when the source runs in the automatic cycle.
    pub automatic: bool,
}

/// The registry of the sources the hub imports from.
pub const SOURCES: &[SourceSpec] = &[
    SourceSpec {
        id: "sync_store",
        label: "AI app store on disk (the conversations the search already reads)",
        origin: crate::sync_chats::Origin::LocalDb,
        access: crate::sync_chats::AccessLevel::Completo,
        needs_network: false,
        automatic: true,
    },
    SourceSpec {
        id: "chat_store",
        label: "Chat store on disk (WhatsApp, Telegram, Signal, Discord)",
        origin: crate::sync_chats::Origin::LocalDb,
        access: crate::sync_chats::AccessLevel::Completo,
        needs_network: false,
        automatic: true,
    },
    SourceSpec {
        id: "antigravity_sessions",
        label: "Antigravity sessions",
        origin: crate::sync_chats::Origin::LocalDb,
        access: crate::sync_chats::AccessLevel::Completo,
        needs_network: false,
        automatic: true,
    },
    SourceSpec {
        id: "messaging_snapshots",
        label: "Messaging snapshots on disk (Telegram, WhatsApp)",
        origin: crate::sync_chats::Origin::LocalDb,
        access: crate::sync_chats::AccessLevel::Completo,
        needs_network: false,
        automatic: true,
    },
    SourceSpec {
        id: "whatsapp",
        label: "WhatsApp on the device (msgstore.db, decrypted when it is encrypted)",
        origin: crate::sync_chats::Origin::LocalDb,
        access: crate::sync_chats::AccessLevel::Completo,
        needs_network: false,
        automatic: true,
    },
    SourceSpec {
        id: "telegram",
        label: "Telegram on the device (every client of the family that is installed: the official one, its forks and AyuGram; the text of the official one and of its forks is read from the TL of its local cache)",
        origin: crate::sync_chats::Origin::LocalDb,
        access: crate::sync_chats::AccessLevel::Completo,
        needs_network: false,
        automatic: true,
    },
    SourceSpec {
        id: "web_versions",
        label: "The web versions of the services (the pages that the browser of the phone has open: the DevTools socket of Chrome or of a WebView, no adb needed)",
        origin: crate::sync_chats::Origin::WebApi,
        access: crate::sync_chats::AccessLevel::Completo,
        needs_network: true,
        automatic: false,
    },
    SourceSpec {
        id: "exports",
        label: "Official exports on disk (ChatGPT, Anthropic, Takeout)",
        origin: crate::sync_chats::Origin::Export,
        access: crate::sync_chats::AccessLevel::Completo,
        needs_network: false,
        automatic: true,
    },
    SourceSpec {
        id: "drive",
        label: "Drive folder (it needs the network)",
        origin: crate::sync_chats::Origin::Export,
        access: crate::sync_chats::AccessLevel::Completo,
        needs_network: true,
        automatic: false,
    },
];

/// The registry of the sources (same as [SOURCES]).
pub fn sources() -> &'static [SourceSpec] {
    SOURCES
}

/// A message in the neutral shape of the hub.
#[derive(Clone, Debug, Default)]
pub struct HubMessage {
    /// Stable id of the message inside its conversation.
    pub id: String,
    /// Unix seconds (0 when the origin does not give a date).
    pub ts: i64,
    /// Who wrote it: `user`, `peer` or the real name.
    pub author: String,
    /// The literal text (never invented).
    pub text: String,
    /// The kind of entry (`text`, `notification`, ...).
    pub kind: String,
    /// `false` when the content does not come from the real schema.
    pub verified: bool,
    /// The attachments of the message (the picture, the audio, the file).
    ///
    /// MEASURED (2026-12-04, the boss): "any attachment of any conversation
    /// (his and the other party's) has to be extracted and saved, and
    /// everything has to be processable by an LLM".  The web versions of the
    /// services carry them from the page: the route of the attachments
    /// (`attachments.rs`) serves the bytes of the device.
    pub attachments: Vec<Value>,
}

/// A conversation in the neutral shape of the hub.
#[derive(Clone, Debug, Default)]
pub struct HubConversation {
    /// The service it belongs to (`chatgpt`, `telegram`, ...).
    pub service: String,
    /// The id of the conversation inside the service.
    pub id: String,
    /// The account it belongs to.
    ///
    /// MEASURED (2026-12-04, the boss): there can be several accounts of
    /// every service and two conversations of different accounts are NOT the
    /// same conversation.  The merge NEVER loses it.
    pub account: crate::accounts::Ref,
    /// The readable title.
    pub title: String,
    /// The last known activity (Unix seconds).
    pub updated_at: i64,
    /// The model in use, when it is known.
    pub model: String,
    /// Where the data comes from.
    pub origin: crate::sync_chats::Origin,
    /// How much of the real content was read.
    pub access: crate::sync_chats::AccessLevel,
    /// The exact path (or endpoint) it was read from.
    pub source: String,
    /// The hub source that produced it.
    pub hub_source: String,
    /// A free note.
    pub note: String,
    /// The phone of the other party when the app knows it (the extractor of
    /// Telegram and the one of Signal fill it): the hub resolves the NAME
    /// with the contacts of the phone.
    pub peer_phone: String,
    /// The messages.
    pub messages: Vec<HubMessage>,
}

/// The options of one import run.
#[derive(Clone, Debug)]
pub struct Options {
    /// The sources to import (`None` = every enabled one).
    pub sources: Option<Vec<String>>,
    /// The maximum number of conversations per source.
    pub max_per_source: usize,
    /// `true` to also run the sources that need the network.
    pub include_network: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            sources: None,
            max_per_source: crate::effective_config::u64_de("conversations.max_per_source", 200)
                as usize,
            include_network: false,
        }
    }
}

/// What one source produced.
struct SourceResult {
    conversations: Vec<HubConversation>,
    notes: Vec<String>,
    error: Option<String>,
}

impl SourceResult {
    fn ok(conversations: Vec<HubConversation>) -> Self {
        SourceResult {
            conversations,
            notes: Vec::new(),
            error: None,
        }
    }

    fn failed(error: String) -> Self {
        SourceResult {
            conversations: Vec::new(),
            notes: Vec::new(),
            error: Some(error),
        }
    }
}

/// The lock that keeps two imports from running at the same time.
static IMPORT_LOCK: Mutex<()> = Mutex::new(());

/// Now (Unix seconds).
fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The directory of the hub state.
fn hub_dir() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("conversation_hub")
}

/// The file with the state of the last import.
fn state_path() -> PathBuf {
    hub_dir().join("state.json")
}

/// The idempotent key of a message inside a conversation.
///
/// The key is the CONTENT (who wrote it, when and what), not the id the
/// origin gave: two engines that read the same message with a different id
/// must NOT produce two copies of it.
fn message_content_key(author: &str, ts: i64, text: &str) -> String {
    format!("{}|{}|{}", author, ts, crate::sync_chats::short_hash(text))
}

/// The id given to a message that has none.
fn message_id(author: &str, ts: i64, text: &str) -> String {
    message_content_key(author, ts, text)
}

/// The marker that says which hub source owns a conversation.
const HUB_MARKER: &str = "hub source: ";

/// The hub source recorded in a note, when there is one.
fn hub_source_of(note: &str) -> Option<String> {
    let i = note.rfind(HUB_MARKER)? + HUB_MARKER.len();
    let v = note[i..].trim();
    if v.is_empty() {
        None
    } else {
        Some(v.to_string())
    }
}

/// A note without the hub marker.
fn strip_hub_marker(note: &str) -> String {
    match note.rfind(HUB_MARKER) {
        Some(i) => note[..i].trim_end_matches([' ', '|']).trim().to_string(),
        None => note.trim().to_string(),
    }
}

/// A note that says which hub source owns the conversation.
fn note_for(source_id: &str, note: &str) -> String {
    let base = strip_hub_marker(note);
    if base.is_empty() {
        format!("{}{}", HUB_MARKER, source_id)
    } else {
        format!("{} | {}{}", base, HUB_MARKER, source_id)
    }
}

/// Reads the conversations of one source.
fn collect_source(id: &str, options: &Options) -> SourceResult {
    match id {
        "sync_store" => collect_sync_store(options.max_per_source),
        "chat_store" => collect_chat_store(options.max_per_source),
        "antigravity_sessions" => collect_antigravity(options.max_per_source),
        "messaging_snapshots" => collect_messaging_snapshots(options.max_per_source),
        "whatsapp" => collect_whatsapp(options.max_per_source),
        "telegram" => collect_telegram(options.max_per_source),
        "exports" => collect_exports(options.max_per_source),
        "web_versions" => collect_web_versions(options.max_per_source),
        "drive" => collect_drive(options.max_per_source),
        other => SourceResult::failed(format!("unknown source: {other}")),
    }
}

/// The conversations of WhatsApp: the extractor reads the database of the
/// device (in clear, or decrypting the newest encrypted copy) and writes them
/// into the store; the hub reads them back from there.
fn collect_whatsapp(max: usize) -> SourceResult {
    // The cap of the hub is of conversations; the extractor reads the newest
    // messages of every chat in the first run and, afterwards, only what is
    // newer than the cursor.
    let r = crate::whatsapp_extract::extraer(crate::whatsapp_extract::NEWEST_PER_CHAT);
    if r["chats_read"].as_u64().unwrap_or(0) == 0 && r["cursor_ts"].as_i64().unwrap_or(0) == 0 {
        // Nothing was ever read: the reason is in the report of the extractor.
        let detalle: Vec<String> = r["apps"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|a| a["error"].as_str().map(|s| s.to_string()))
            .collect();
        if !detalle.is_empty() {
            return SourceResult::failed(detalle.join(" | "));
        }
    }
    let mut convs = Vec::new();
    // El filtro y el tope se aplican ANTES de la copia: sólo se copian
    // las conversaciones de WhatsApp (y como mucho `max`).
    for doc in crate::sync::stored_conversations_of_capped("whatsapp", max) {
        if let Some(c) = from_search_doc(&doc, "whatsapp") {
            convs.push(c);
        }
    }
    SourceResult::ok(convs)
}

/// The conversations of Telegram: the extractor reads the database of every
/// client of the family that is installed (the official one, its forks and
/// AyuGram), in clear, and writes them into the store; the hub reads them
/// back from there.
///
/// It needs no network: everything is read from the device.
fn collect_telegram(max: usize) -> SourceResult {
    // The cap of the hub is of conversations; the extractor reads the newest
    // messages of every chat in the first run and, afterwards, only what is
    // newer than the cursor of that chat.
    let r = crate::telegram_extract::extraer(crate::telegram_extract::NEWEST_PER_CHAT);
    if r["chats_read"].as_u64().unwrap_or(0) == 0 && r["cursors"].as_u64().unwrap_or(0) == 0 {
        // Nothing was ever read: the reason is in the report of the extractor.
        let detalle: Vec<String> = r["clients"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|a| a["error"].as_str().map(|s| s.to_string()))
            .collect();
        if !detalle.is_empty() {
            return SourceResult::failed(detalle.join(" | "));
        }
    }
    let mut convs = Vec::new();
    // El filtro y el tope se aplican ANTES de la copia.
    for doc in crate::sync::stored_conversations_of_capped("telegram", max) {
        if let Some(c) = from_search_doc(&doc, "telegram") {
            convs.push(c);
        }
    }
    SourceResult::ok(convs)
}

/// The conversations that the browser of the phone has OPEN.
///
/// MEASURED (2026-12-04, the boss): the web versions are a source of
/// conversations like any other.  This one READS the pages that are already
/// open: it never navigates (that would take the page of the owner away)
/// and it never sends anything.
///
/// THE ACCOUNT IS PART OF THE KEY: the id of the conversation is
/// "<id of the account>@<id of the target>", so two accounts of the same
/// service NEVER merge into one conversation.
///
/// The documents carry the attachments that the page loaded, so the route
/// of the attachments (`attachments.rs`) serves them like the ones of a
/// message of WhatsApp.
fn collect_web_versions(max: usize) -> SourceResult {
    let documents = crate::web_cdp::open_pages(max);
    let mut convs = Vec::new();
    let mut notes = Vec::new();
    for doc in &documents {
        if let Some(c) = from_search_doc(doc, "web_versions") {
            convs.push(c);
        }
    }
    if convs.is_empty() {
        notes.push(
            "the browser of the phone has no page of a service open (or there is no browser at all)"
                .to_string(),
        );
    }
    SourceResult {
        conversations: convs,
        notes,
        error: None,
    }
}

/// The conversations already in the AI app store (the one the search reads).
fn collect_sync_store(max: usize) -> SourceResult {
    let mut convs = Vec::new();
    // El tope se aplica ANTES de la copia (antes se copiaba el almacén
    // entero para tirar casi todo).
    for doc in crate::sync::stored_conversations_capped(max) {
        if let Some(c) = from_search_doc(&doc, "sync_store") {
            convs.push(c);
        }
    }
    SourceResult::ok(convs)
}

/// The conversations already in the chat store (the one the digest reads).
fn collect_chat_store(max: usize) -> SourceResult {
    let store = crate::sync_chats::load_store();
    let mut convs = Vec::new();
    for c in store.values().take(max) {
        convs.push(from_chat_conversation(c, "chat_store"));
    }
    SourceResult::ok(convs)
}

/// The Antigravity sessions of the phone.
fn collect_antigravity(max: usize) -> SourceResult {
    let app_dir = crate::antigravity_sessions::default_app_dir();
    if !app_dir.exists() {
        // Not an error: the source is simply not there (the desktop, the CI).
        return SourceResult {
            conversations: Vec::new(),
            notes: vec![format!(
                "the Antigravity directory is not here ({})",
                app_dir.display()
            )],
            error: None,
        };
    }
    let sessions = match crate::antigravity_sessions::sesiones_en(&app_dir) {
        Ok(s) => s,
        Err(e) => return SourceResult::failed(e),
    };
    let mut convs = Vec::new();
    let mut notes = Vec::new();
    if sessions.is_empty() {
        notes.push(format!("no session found in {}", app_dir.display()));
    }
    for s in sessions.iter().take(max) {
        let id = s.conversation_id.trim().to_string();
        if id.is_empty() {
            continue;
        }
        let title = if s.titulo.trim().is_empty() {
            id.clone()
        } else {
            s.titulo.trim().to_string()
        };
        let updated_at = crate::antigravity_sessions::parse_iso_utc_secs(&s.ultima_modificacion)
            .unwrap_or(0) as i64;
        let path = crate::antigravity_sessions::session_transcript_path(&app_dir, &id);
        let messages = read_transcript(&path);
        if messages.is_empty() {
            notes.push(format!(
                "{id}: the transcript is empty or unreadable ({})",
                path.display()
            ));
        }
        convs.push(HubConversation {
            service: "antigravity".to_string(),
            id,
            // MEASURED (2026-12-04): the sessions of Antigravity are of the
            // desktop and its account is not readable: the entry says so
            // instead of inventing one.
            account: crate::accounts::unread(
                "antigravity",
                crate::accounts::Kind::User,
                "the Antigravity sessions of the desktop",
            ),
            title,
            updated_at,
            model: s.modelo.trim().to_string(),
            origin: crate::sync_chats::Origin::LocalDb,
            access: if messages.is_empty() {
                crate::sync_chats::AccessLevel::Metadatos
            } else {
                crate::sync_chats::AccessLevel::Completo
            },
            source: path.display().to_string(),
            hub_source: "antigravity_sessions".to_string(),
            note: format!("Antigravity session ({} steps)", s.pasos),
            peer_phone: String::new(),
            messages,
        });
    }
    SourceResult {
        conversations: convs,
        notes,
        error: None,
    }
}

/// The messaging snapshots already on disk (Telegram, WhatsApp).
fn collect_messaging_snapshots(max: usize) -> SourceResult {
    let mut convs = Vec::new();
    let mut notes = Vec::new();
    let mut seen = 0usize;
    for dir in crate::messaging::snapshot_dirs() {
        let dir = PathBuf::from(dir);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        files.sort();
        for path in files {
            if seen >= max {
                break;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("db") {
                continue;
            }
            seen += 1;
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.starts_with("telegram") {
                let r = crate::messaging::extract_telegram_db(&path, max);
                if r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                    if let Some(arr) = r.get("conversations").and_then(|c| c.as_array()) {
                        for c in arr {
                            if let Some(hc) = from_search_doc(c, "messaging_snapshots") {
                                convs.push(hc);
                            }
                        }
                    }
                } else {
                    notes.push(format!(
                        "{name}: {}",
                        r.get("error")
                            .and_then(|v| v.as_str())
                            .unwrap_or("the database could not be read")
                    ));
                }
            } else if name.starts_with("wa") {
                let r = crate::messaging::extract_whatsapp_db(&path, max);
                let chats = r
                    .get("chats")
                    .and_then(|c| c.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                notes.push(format!(
                    "{name}: {chats} chats read as metadata and 0 messages (the message store is encrypted)"
                ));
            } else {
                notes.push(format!("{name}: unknown snapshot (skipped)"));
            }
        }
    }
    if convs.is_empty() && notes.is_empty() {
        notes.push("no messaging snapshot on disk".to_string());
    }
    SourceResult {
        conversations: convs,
        notes,
        error: None,
    }
}

/// The directories where the exports are looked for.
fn export_dirs() -> Vec<PathBuf> {
    let base = PathBuf::from(crate::cockpit_server::state_dir());
    vec![
        base.join("exports"),
        base.join("imports"),
        base.join("conversations"),
    ]
}

/// The official exports already on disk.
fn collect_exports(max: usize) -> SourceResult {
    let mut convs = Vec::new();
    let mut notes = Vec::new();
    for dir in export_dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        files.sort();
        for path in files {
            if convs.len() >= max {
                break;
            }
            // MEASURED (2026-12-05, the phone of the owner): the export of
            // Signal/Molly is a DIRECTORY with `main.jsonl` (one JSON per
            // line) and `files/` (the attachments); the other exports are
            // single `.json` files.
            if path.is_dir() {
                let main = path.join("main.jsonl");
                if !main.is_file() {
                    continue;
                }
                let nombre = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let Ok(text) = read_text_capped(&main, max_export_bytes()) else {
                    notes.push(format!("{nombre}: it could not be read"));
                    continue;
                };
                let docs = crate::sync_web::parse_signal_export(&text);
                let leidas = docs.len();
                for c in docs {
                    if let Some(hc) = from_search_doc(&c, "exports") {
                        convs.push(hc);
                    }
                }
                notes.push(format!(
                    "{nombre}: Signal/Molly export, {leidas} conversation(s)"
                ));
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let Ok(text) = read_text_capped(&path, max_export_bytes()) else {
                notes.push(format!("{name}: it could not be read"));
                continue;
            };
            let head: String = text
                .chars()
                .take(
                    crate::effective_config::u64_de("conversations.export_head_chars", 4000)
                        as usize,
                )
                .collect();
            match crate::sync_web::detect_export_format(&name, &head) {
                Some(format) => {
                    for c in crate::sync_web::parse_export(&text, format) {
                        if let Some(hc) = from_search_doc(&c, "exports") {
                            convs.push(hc);
                        }
                    }
                }
                None => notes.push(format!(
                    "{name}: it does not look like a ChatGPT, Anthropic or Takeout export (skipped)"
                )),
            }
        }
    }
    SourceResult {
        conversations: convs,
        notes,
        error: None,
    }
}

/// The exports living in a Drive folder (it needs the network).
fn collect_drive(max: usize) -> SourceResult {
    // MEASURED (2026-12-04): this knob WAS read, but the call was split in
    // several lines, so the knob registry (which looks for the literal
    // accessor call) did not see it and the Drive folder of the
    // conversations looked like an orphan knob.  The read is now on ONE line
    // (and the folder is really configurable: the exports of that folder
    // are the ones the hub imports).
    let folder = crate::effective_config::string_de(
        "conversations.drive_folder",
        "drive:/MegaDaemon/conversations",
    );
    let entries = match crate::drive_vfs::ls(&folder, None, max) {
        Ok(e) => e,
        Err(e) => return SourceResult::failed(e),
    };
    let mut convs = Vec::new();
    let mut notes = Vec::new();
    for entry in entries {
        if entry.is_dir || !entry.name.ends_with(".json") {
            continue;
        }
        if convs.len() >= max {
            break;
        }
        let path = format!("{}/{}", folder.trim_end_matches('/'), entry.name);
        let bytes = match crate::drive_vfs::read_file_bytes(&path, max_export_bytes(), None) {
            Ok(b) => b,
            Err(e) => {
                notes.push(format!("{}: {e}", entry.name));
                continue;
            }
        };
        let text = String::from_utf8_lossy(&bytes).to_string();
        let head: String = text
            .chars()
            .take(crate::effective_config::u64_de("conversations.export_head_chars", 4000) as usize)
            .collect();
        match crate::sync_web::detect_export_format(&entry.name, &head) {
            Some(format) => {
                for c in crate::sync_web::parse_export(&text, format) {
                    if let Some(hc) = from_search_doc(&c, "drive") {
                        convs.push(hc);
                    }
                }
            }
            None => notes.push(format!(
                "{}: it does not look like an export (skipped)",
                entry.name
            )),
        }
    }
    SourceResult {
        conversations: convs,
        notes,
        error: None,
    }
}

/// Reads a text file, refusing to read more than `max_bytes`.
fn read_text_capped(path: &Path, max_bytes: usize) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() as usize > max_bytes {
        return Err(format!("the file is too big ({} bytes)", meta.len()));
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

/// The maximum size of the text kept of ONE step of a transcript (chars).
const MAX_TRANSCRIPT_STEP_CHARS: usize = 64 * 1024;

/// Reads the transcript of an Antigravity session (the JSONL with the steps).
///
/// MEASURED (2026-12-04, the phone): a session of 21,977 steps has a transcript
/// of 28 MB and it was imported with ZERO messages.  `read_to_string` needs the
/// WHOLE file to be valid UTF-8 and one byte is enough to fail, and the reader
/// kept the FIRST steps instead of the last ones.  Now it reads line by line
/// (lossy UTF-8 per line), keeps the NEWEST `max_messages()` steps and caps the
/// text of one step.
fn read_transcript(path: &Path) -> Vec<HubMessage> {
    use std::collections::VecDeque;
    use std::io::{BufRead, BufReader};
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let cap = max_messages().max(1);
    let mut out: VecDeque<HubMessage> = VecDeque::with_capacity(cap.min(4096));
    let mut reader = BufReader::new(file);
    let mut buf: Vec<u8> = Vec::new();
    loop {
        buf.clear();
        let Ok(n) = reader.read_until(b'\n', &mut buf) else {
            break;
        };
        if n == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&buf);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let mut content = v
            .get("content")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if content.is_empty() {
            continue;
        }
        if content.chars().count() > MAX_TRANSCRIPT_STEP_CHARS {
            content = content
                .chars()
                .take(MAX_TRANSCRIPT_STEP_CHARS)
                .collect::<String>()
                + " …(truncated)";
        }
        let author = role_from(
            v.get("type").and_then(|c| c.as_str()).unwrap_or(""),
            v.get("source").and_then(|c| c.as_str()).unwrap_or(""),
        );
        let ts = transcript_ts(&v);
        if out.len() == cap {
            out.pop_front();
        }
        out.push_back(HubMessage {
            id: message_id(author, ts, &content),
            ts,
            author: author.to_string(),
            text: content,
            kind: "text".to_string(),
            verified: true,
            attachments: Vec::new(),
        });
    }
    out.into()
}

/// Who wrote a transcript step.
///
/// MEASURED (2026-12-04): the transcript marks the user steps with
/// `USER_INPUT` / `USER_EXPLICIT` and the model steps with
/// `PLANNER_RESPONSE` / `MODEL`.  Everything that is not the user is the
/// agent.
fn role_from(type_: &str, source: &str) -> &'static str {
    let t = type_.to_ascii_uppercase();
    let s = source.to_ascii_uppercase();
    if t.contains("USER") || s.contains("USER") {
        "user"
    } else {
        "assistant"
    }
}

/// The date of a transcript step.
fn transcript_ts(v: &Value) -> i64 {
    for key in ["created_at", "createdAt", "timestamp", "ts"] {
        match v.get(key) {
            Some(Value::Number(n)) => {
                if let Some(f) = n.as_f64() {
                    return f as i64;
                }
            }
            Some(Value::String(s)) => {
                if let Ok(f) = s.parse::<f64>() {
                    return f as i64;
                }
                if let Some(secs) = crate::antigravity_sessions::parse_iso_utc_secs(s) {
                    return secs as i64;
                }
            }
            _ => {}
        }
    }
    0
}

/// The timestamp of a message document.
fn doc_ts(m: &Value) -> i64 {
    m.get("ts").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64
}

/// The id of a message document.
fn doc_id(m: &Value) -> String {
    m.get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// The content key of a message document.
fn doc_content_key(m: &Value) -> String {
    let author = m
        .get("role")
        .or_else(|| m.get("author"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let text = m
        .get("content")
        .or_else(|| m.get("text"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    message_content_key(author, doc_ts(m), text)
}

/// Converts a document of the search store into the neutral shape.
fn from_search_doc(doc: &Value, source_id: &str) -> Option<HubConversation> {
    let service = doc
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let id = doc
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if service.is_empty() || id.is_empty() {
        return None;
    }
    let mut messages: Vec<HubMessage> = Vec::new();
    if let Some(arr) = doc.get("messages").and_then(|m| m.as_array()) {
        for m in arr {
            let text = m
                .get("content")
                .or_else(|| m.get("text"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                continue;
            }
            let author = m
                .get("role")
                .or_else(|| m.get("author"))
                .and_then(|v| v.as_str())
                .unwrap_or("user")
                .to_string();
            let ts = doc_ts(m);
            let mid = m
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| message_id(&author, ts, &text));
            messages.push(HubMessage {
                id: mid,
                ts,
                author,
                text,
                kind: m
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("text")
                    .to_string(),
                verified: m.get("verified").and_then(|v| v.as_bool()).unwrap_or(true),
                attachments: m
                    .get("attachments")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default(),
            });
        }
    }
    let origin = doc
        .get("origin")
        .and_then(|v| v.as_str())
        .and_then(crate::sync_chats::Origin::parse)
        .unwrap_or(crate::sync_chats::Origin::LocalDb);
    let access = doc
        .get("access")
        .and_then(|v| v.as_str())
        .and_then(crate::sync_chats::AccessLevel::parse)
        .unwrap_or(if messages.is_empty() {
            crate::sync_chats::AccessLevel::Metadatos
        } else {
            crate::sync_chats::AccessLevel::Completo
        });
    let hub_source = doc
        .get("hub_source")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(source_id)
        .to_string();
    Some(HubConversation {
        service,
        id,
        // MEASURED (2026-12-04, the boss): every document carries its
        // account: the hub reads it and never loses it.
        account: crate::accounts::Ref::from_json(doc.get("account").unwrap_or(&Value::Null)),
        title: doc
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        updated_at: doc
            .get("updated_at")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as i64,
        model: doc
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        origin,
        access,
        source: doc
            .get("source")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        hub_source,
        note: strip_hub_marker(doc.get("note").and_then(|v| v.as_str()).unwrap_or("")),
        peer_phone: doc
            .get("peer_phone")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        messages,
    })
}

/// Converts a conversation of the chat store into the neutral shape.
fn from_chat_conversation(c: &crate::sync_chats::Conversation, source_id: &str) -> HubConversation {
    HubConversation {
        service: c.service.clone(),
        id: c.conversation_id.clone(),
        account: crate::accounts::Ref {
            id: c.account.clone(),
            kind: String::new(),
            label: String::new(),
        },
        title: c.title.clone(),
        updated_at: c.updated_at,
        model: String::new(),
        origin: c.origin,
        access: c.access,
        source: c.source.clone(),
        hub_source: hub_source_of(&c.note).unwrap_or_else(|| source_id.to_string()),
        note: strip_hub_marker(&c.note),
        peer_phone: String::new(),
        messages: c
            .messages
            .iter()
            .map(|m| HubMessage {
                id: m.id.clone(),
                ts: m.ts,
                author: m.author.clone(),
                text: m.text.clone(),
                kind: m.kind.clone(),
                verified: m.verified,
                attachments: Vec::new(),
            })
            .collect(),
    }
}

/// Converts a conversation of the hub into a document of the search store.
fn to_search_doc(c: &HubConversation) -> Value {
    let msgs: Vec<Value> = c
        .messages
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "role": m.author,
                "content": m.text,
                "ts": m.ts as f64,
                "kind": m.kind,
                "verified": m.verified,
                "attachments": m.attachments,
            })
        })
        .collect();
    json!({
        "service": c.service,
        "id": c.id,
        // MEASURED (2026-12-04, the boss): the document carries its account.
        "account": c.account.to_json(),
        "title": c.title,
        "updated_at": c.updated_at as f64,
        "model": c.model,
        "messages": msgs,
        "source": c.source,
        "origin": c.origin.as_str(),
        "access": c.access.as_str(),
        "hub_source": c.hub_source,
        "note": c.note,
        "peer_phone": c.peer_phone,
    })
}

/// Merges two conversations of the hub (the same one from two sources).
fn merge_hub(prev: &mut HubConversation, next: &HubConversation) {
    // MEASURED (2026-12-04, the boss): the merge NEVER loses the account.
    prev.account = crate::accounts::merge_ref(&next.account, &prev.account);
    if prev.title.trim().is_empty() && !next.title.trim().is_empty() {
        prev.title = next.title.clone();
    }
    if prev.model.trim().is_empty() && !next.model.trim().is_empty() {
        prev.model = next.model.clone();
    }
    if prev.source.trim().is_empty() && !next.source.trim().is_empty() {
        prev.source = next.source.clone();
    }
    if prev.peer_phone.trim().is_empty() && !next.peer_phone.trim().is_empty() {
        prev.peer_phone = next.peer_phone.clone();
    }
    if prev.updated_at < next.updated_at {
        prev.updated_at = next.updated_at;
    }
    if next.access > prev.access {
        prev.access = next.access;
        prev.origin = next.origin;
    }
    let mut index: BTreeMap<String, HubMessage> = BTreeMap::new();
    for m in prev.messages.drain(..) {
        index
            .entry(message_content_key(&m.author, m.ts, &m.text))
            .or_insert(m);
    }
    for m in &next.messages {
        index
            .entry(message_content_key(&m.author, m.ts, &m.text))
            .or_insert(m.clone());
    }
    let mut messages: Vec<HubMessage> = index.into_values().collect();
    messages.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.id.cmp(&b.id)));
    prev.messages = messages;
}

/// The union of two lists of message documents (by content).
fn union_messages(prev: &[Value], new: &[Value]) -> Vec<Value> {
    let mut index: BTreeMap<String, Value> = BTreeMap::new();
    for m in prev.iter().chain(new.iter()) {
        index.entry(doc_content_key(m)).or_insert_with(|| m.clone());
    }
    let mut out: Vec<Value> = index.into_values().collect();
    out.sort_by(|a, b| {
        doc_ts(a)
            .cmp(&doc_ts(b))
            .then_with(|| doc_id(a).cmp(&doc_id(b)))
    });
    out
}

/// Merges an incoming document with the one already in the search store.
fn merge_search_doc(stored: Option<&Value>, incoming: &Value) -> Value {
    let mut out = incoming.clone();
    let Some(prev) = stored else {
        return out;
    };
    let prev_msgs = prev
        .get("messages")
        .and_then(|m| m.as_array())
        .cloned()
        .unwrap_or_default();
    let new_msgs = out
        .get("messages")
        .and_then(|m| m.as_array())
        .cloned()
        .unwrap_or_default();
    out["messages"] = Value::Array(union_messages(&prev_msgs, &new_msgs));
    if out
        .get("title")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        if let Some(t) = prev.get("title") {
            out["title"] = t.clone();
        }
    }
    let a = prev
        .get("updated_at")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let b = out
        .get("updated_at")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    out["updated_at"] = json!(a.max(b));
    for key in ["model", "source", "note"] {
        if out
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            if let Some(v) = prev.get(key) {
                out[key] = v.clone();
            }
        }
    }
    // MEASURED (2026-12-04, the boss): the merge NEVER loses the account:
    // the one that arrives wins and, when it has none, the stored one is
    // kept.
    let cuenta = crate::accounts::Ref::from_json(out.get("account").unwrap_or(&Value::Null));
    if cuenta.is_empty() {
        let guardada = crate::accounts::Ref::from_json(prev.get("account").unwrap_or(&Value::Null));
        if !guardada.is_empty() {
            out["account"] = guardada.to_json();
        }
    }
    // The owner of the conversation is kept: a mirror source must not steal
    // it from the source that really read it.
    if let Some(tag) = prev.get("hub_source").and_then(|v| v.as_str()) {
        if !tag.trim().is_empty() {
            out["hub_source"] = json!(tag);
        }
    }
    out
}

/// Merges an incoming conversation into the one already in the chat store.
fn merge_digest_conversation(
    prev: Option<crate::sync_chats::Conversation>,
    c: &HubConversation,
) -> crate::sync_chats::Conversation {
    let mut merged = prev.unwrap_or_else(|| crate::sync_chats::Conversation {
        service: c.service.clone(),
        conversation_id: c.id.clone(),
        // MEASURED (2026-12-04, the boss): the digest store also separates
        // the accounts.
        account: c.account.id.clone(),
        title: String::new(),
        messages: Vec::new(),
        origin: c.origin,
        access: crate::sync_chats::AccessLevel::Metadatos,
        updated_at: 0,
        source: String::new(),
        note: String::new(),
    });
    if !c.title.trim().is_empty() {
        merged.title = c.title.clone();
    }
    if c.access > merged.access {
        merged.access = c.access;
        merged.origin = c.origin;
    }
    if !c.source.trim().is_empty() {
        merged.source = c.source.clone();
    }
    // MEASURED (2026-12-04, the boss): the merge NEVER loses the account.
    if !c.account.id.trim().is_empty() {
        merged.account = c.account.id.clone();
    }
    merged.note = note_for(&c.hub_source, &c.note);
    merged.updated_at = merged.updated_at.max(c.updated_at);
    let mut index: BTreeMap<String, crate::sync_chats::ChatMessage> = BTreeMap::new();
    for m in merged.messages.drain(..) {
        index
            .entry(message_content_key(&m.author, m.ts, &m.text))
            .or_insert(m);
    }
    for m in &c.messages {
        index
            .entry(message_content_key(&m.author, m.ts, &m.text))
            .or_insert(crate::sync_chats::ChatMessage {
                id: m.id.clone(),
                ts: m.ts,
                author: m.author.clone(),
                text: m.text.clone(),
                kind: m.kind.clone(),
                verified: m.verified,
            });
    }
    let mut messages: Vec<crate::sync_chats::ChatMessage> = index.into_values().collect();
    messages.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.id.cmp(&b.id)));
    merged.messages = messages;
    merged
}

/// How the last import went.
#[derive(Clone, Copy, Debug, Default)]
struct DigestStats {
    conversations: usize,
    messages: usize,
}

/// Writes the conversations into the two stores the daemon reads.
fn persist(convs: &[HubConversation]) -> (usize, DigestStats) {
    // The same conversation can come from two sources: group them first.
    let mut grouped: BTreeMap<String, HubConversation> = BTreeMap::new();
    for c in convs {
        let key = crate::sync_chats::conversation_key_of(&c.service, &c.account.id, &c.id);
        match grouped.get_mut(&key) {
            Some(prev) => merge_hub(prev, c),
            None => {
                grouped.insert(key, c.clone());
            }
        }
    }

    // The search store (the one `search.conversations` reads).
    let mut stored: BTreeMap<String, Value> = BTreeMap::new();
    // SOLO se copian las conversaciones que se van a fusionar: el almacén
    // se LEE sin copiarlo (antes se copiaba entero en cada importación).
    crate::sync::with_store(|store| {
        for doc in store.values() {
            let svc = doc.get("service").and_then(|v| v.as_str()).unwrap_or("");
            let id = doc.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if svc.is_empty() || id.is_empty() {
                continue;
            }
            let cuenta =
                crate::accounts::Ref::from_json(doc.get("account").unwrap_or(&Value::Null));
            let key = crate::sync_chats::conversation_key_of(svc, &cuenta.id, id);
            if !grouped.contains_key(&key) {
                continue;
            }
            stored.insert(key, doc.clone());
        }
        let cuenta = crate::accounts::Ref::from_json(doc.get("account").unwrap_or(&Value::Null));
        stored.insert(
            crate::sync_chats::conversation_key_of(svc, &cuenta.id, id),
            doc,
        );
    }
    let mut docs: Vec<Value> = Vec::new();
    for (key, c) in &grouped {
        let merged = merge_search_doc(stored.get(key), &to_search_doc(c));
        docs.push(merged);
    }
    let _ = crate::sync::ingest_conversations(docs);

    // The chat store (the one `conversations.digest` reads).
    let mut chat_store = crate::sync_chats::load_store();
    let mut stats = DigestStats::default();
    for (key, c) in &grouped {
        let prev = chat_store.get(key).cloned();
        let merged = merge_digest_conversation(prev, c);
        stats.conversations += 1;
        stats.messages += merged.messages.len();
        chat_store.insert(key.clone(), merged);
    }
    let _ = crate::sync_chats::save_store(&chat_store);

    (grouped.len(), stats)
}

/// Imports every source that is within reach (idempotent).
pub fn import_all(options: &Options) -> Value {
    let started = std::time::Instant::now();
    // MEASURED (2026-12-04, the boss): the accounts of the device are part of
    // the store: they are read once per cycle (the Google accounts of the
    // phone and the accounts of the apps).
    let cuentas_dispositivo = crate::device_accounts::leer();
    let mut collected: Vec<HubConversation> = Vec::new();
    let mut per_source = serde_json::Map::new();
    let mut errors: Vec<Value> = Vec::new();

    for spec in SOURCES {
        match &options.sources {
            // Only the sources that were asked for run.
            Some(only) => {
                if !only.iter().any(|x| x == spec.id) {
                    continue;
                }
            }
            // Without a list, only the automatic sources run.
            None => {
                if !spec.automatic {
                    per_source.insert(
                        spec.id.to_string(),
                        json!({
                            "ok": true,
                            "skipped": true,
                            "reason": "the source is not automatic (ask for it by name)",
                        }),
                    );
                    continue;
                }
            }
        }
        if spec.needs_network && !options.include_network {
            per_source.insert(
                spec.id.to_string(),
                json!({
                    "ok": true,
                    "skipped": true,
                    "reason": "the source needs the network (conversations.drive_enabled)",
                }),
            );
            continue;
        }
        let r = collect_source(spec.id, options);
        if let Some(e) = &r.error {
            errors.push(json!({ "source": spec.id, "error": e }));
            per_source.insert(spec.id.to_string(), json!({ "ok": false, "error": e }));
            continue;
        }
        let messages: usize = r.conversations.iter().map(|c| c.messages.len()).sum();
        per_source.insert(
            spec.id.to_string(),
            json!({
                "ok": true,
                "label": spec.label,
                "origin": spec.origin.as_str(),
                "access": spec.access.as_str(),
                "needs_network": spec.needs_network,
                "collected": r.conversations.len(),
                "messages": messages,
                "notes": r.notes,
            }),
        );
        collected.extend(r.conversations);
    }

    let (search_count, digest) = persist(&collected);
    let mut state = json!({
        "ok": errors.is_empty(),
        "accounts": cuentas_dispositivo,
        "epoch": now_epoch(),
        "iso": crate::mesh::now_iso(),
        "duration_ms": started.elapsed().as_millis() as u64,
        "conversations": search_count,
        "messages": digest.messages,
        "sources": Value::Object(per_source),
        "errors": errors,
        "store": {
            "search": crate::sync::status(),
            "digest": digest_store_status(),
        },
    });
    // MEASURED (2026-12-04, A21): the audio that arrived with the
    // conversations is transcribed ON the device (whisper.cpp) and the text
    // is stored with the message.  It NEVER breaks the import: when the
    // engine or the model is not installed the hook says so and stops.
    state["transcription"] = crate::transcripcion::hook_import();
    save_state(&state);
    state
}

/// Imports ONE source (idempotent).
pub fn import_source(source_id: &str) -> Value {
    let Some(spec) = SOURCES.iter().find(|s| s.id == source_id) else {
        return json!({
            "ok": false,
            "error": "unknown_source",
            "hint": "the source does not exist",
            "source": source_id,
            "sources": sources().iter().map(|s| s.id).collect::<Vec<&str>>(),
        });
    };
    let mut options = default_options();
    options.sources = Some(vec![source_id.to_string()]);
    // Asking for a network source by name is asking for the network.
    options.include_network = spec.needs_network;
    import_all(&options)
}

/// The options of the automatic cycle (the knobs of the daemon).
pub fn default_options() -> Options {
    Options {
        sources: None,
        max_per_source: crate::effective_config::u64_de("conversations.max_per_source", 200)
            as usize,
        include_network: false,
    }
}

/// Runs the import when the configured interval has elapsed.
///
/// This is the automatic part: the daemon calls it from the cycle it already
/// has and the hub decides whether it is due.
pub fn tick() -> Value {
    if let Some(motivo) = motivo_para_no_correr() {
        return motivo;
    }
    // Only ONE import at a time.
    let Ok(_guard) = IMPORT_LOCK.try_lock() else {
        return json!({ "ran": false, "reason": "an import is already running" });
    };
    let mut options = default_options();
    options.include_network =
        crate::effective_config::bool_de("conversations.drive_enabled", false);
    let result = import_all(&options);
    drop(_guard);
    result
}

/// Why the tick does NOT run (`None` when it has to run).
///
/// The PURE part of the tick: the knob and the interval.  It is a function
/// apart so the test of the interval needs neither an import nor the lock.
fn motivo_para_no_correr() -> Option<Value> {
    if !crate::effective_config::bool_de("conversations.import_enabled", true) {
        return Some(json!({
            "ran": false,
            "reason": "the import is disabled (conversations.import_enabled)",
        }));
    }
    let minutes = crate::effective_config::u64_de("conversations.import_min", 30);
    let period = (minutes as i64).saturating_mul(60);
    let now = now_epoch();
    let last = last_import_epoch();
    if minutes > 0 && last > 0 && now - last < period {
        return Some(json!({
            "ran": false,
            "reason": "it is not due yet",
            "next_in_s": period - (now - last),
            "last_import_epoch": last,
        }));
    }
    None
}

/// The state of the last import.
pub fn last_import() -> Value {
    let Ok(text) = std::fs::read_to_string(state_path()) else {
        return json!({
            "ok": false,
            "reason": "no import has run yet",
            "epoch": 0,
        });
    };
    serde_json::from_str(&text).unwrap_or_else(|_| json!({ "ok": false, "epoch": 0 }))
}

/// The epoch of the last import (0 when there was none).
fn last_import_epoch() -> i64 {
    last_import()
        .get("epoch")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
}

/// Saves the state of the last import.
fn save_state(state: &Value) {
    let path = state_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = serde_json::to_string_pretty(state).unwrap_or_default();
    let _ = crate::util_fs::write_atomic(&path, text.as_bytes(), 0o600);
}

/// The state of the chat store (the one the digest reads).
fn digest_store_status() -> Value {
    let store = crate::sync_chats::load_store();
    let mut per_service: BTreeMap<String, usize> = BTreeMap::new();
    let mut messages = 0usize;
    for c in store.values() {
        *per_service.entry(c.service.clone()).or_insert(0) += 1;
        messages += c.messages.len();
    }
    json!({
        "conversations": store.len(),
        "messages": messages,
        "per_service": per_service,
    })
}

/// The hub inventory: the sources, how many conversations each one has and
/// the state of the last import.
pub fn inventory() -> Value {
    // El inventario sólo CUENTA: el almacén se lee sin copiarlo.
    let mut per_source: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    crate::sync::with_store(|store| {
        for doc in store.values() {
            let tag = doc
                .get("hub_source")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if tag.is_empty() {
                continue;
            }
            let e = per_source.entry(tag.to_string()).or_insert((0, 0));
            e.0 += 1;
            e.1 += doc
                .get("messages")
                .and_then(|m| m.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
        }
    });
    let mut list: Vec<Value> = Vec::new();
    for spec in SOURCES {
        let (convs, msgs) = per_source.get(spec.id).copied().unwrap_or((0, 0));
        list.push(json!({
            "id": spec.id,
            "label": spec.label,
            "origin": spec.origin.as_str(),
            "access": spec.access.as_str(),
            "needs_network": spec.needs_network,
            "automatic": spec.automatic,
            "conversations": convs,
            "messages": msgs,
        }));
    }
    let search = crate::sync::status();
    json!({
        "ok": true,
        "sources": list,
        "store": {
            "search": {
                "conversations": search.get("total_conversations").cloned().unwrap_or(json!(0)),
                "messages": search.get("total_messages").cloned().unwrap_or(json!(0)),
                "per_service": search.get("services").cloned().unwrap_or(json!({})),
            },
            "digest": digest_store_status(),
        },
        "last_import": last_import(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("md-hub-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn sample(service: &str, id: &str) -> HubConversation {
        HubConversation {
            service: service.to_string(),
            id: id.to_string(),
            account: crate::accounts::Ref {
                id: crate::accounts::id_of(
                    service,
                    crate::accounts::Kind::Email,
                    "0123456789abcdef",
                ),
                kind: "email".to_string(),
                label: "ow***@***.com".to_string(),
            },
            title: "a title".to_string(),
            updated_at: 1700000000,
            model: "some-model".to_string(),
            origin: crate::sync_chats::Origin::LocalDb,
            access: crate::sync_chats::AccessLevel::Completo,
            source: "/tmp/where".to_string(),
            hub_source: "exports".to_string(),
            note: "a note".to_string(),
            peer_phone: String::new(),
            messages: vec![
                HubMessage {
                    id: "m1".to_string(),
                    ts: 1700000000,
                    author: "user".to_string(),
                    text: "the first message".to_string(),
                    kind: "text".to_string(),
                    verified: true,
                    attachments: Vec::new(),
                },
                HubMessage {
                    id: "m2".to_string(),
                    ts: 1700000010,
                    author: "assistant".to_string(),
                    text: "the second message".to_string(),
                    kind: "text".to_string(),
                    verified: true,
                    attachments: Vec::new(),
                },
            ],
        }
    }

    #[test]
    #[test]
    fn el_export_de_signal_se_lee_como_conversacion() {
        // MEASURED (2026-12-05, the phone of the owner): the export of
        // Signal/Molly is `main.jsonl`, one JSON per line.
        let texto = concat!(
            r#"{"version":"1","backupTimeMs":"1796424955748"}"#,
            "\n",
            r#"{"recipient":{"id":"2","self":{"avatarColor":"A180"}}}"#,
            "\n",
            r#"{"recipient":{"id":"12","contact":{"e164":"34600000000","profileGivenName":"Ana","profileFamilyName":"Paz"}}}"#,
            "\n",
            r#"{"chat":{"id":"2","recipientId":"12","expireTimerVersion":1}}"#,
            "\n",
            r#"{"chatItem":{"chatId":"2","authorId":"2","dateSent":"1794343648868","outgoing":{},"standardMessage":{"text":{"body":"hola"}}}}"#,
            "\n",
            r#"{"chatItem":{"chatId":"2","authorId":"12","dateSent":"1794344064760","incoming":{},"standardMessage":{"text":{"body":"yo ya estoy"}}}}"#,
            "\n",
            r#"{"chatItem":{"chatId":"2","authorId":"12","dateSent":"1794344064761","incoming":{},"standardMessage":{"text":{}}}}"#,
            "\n",
        );
        let docs = crate::sync_web::parse_signal_export(texto);
        assert_eq!(docs.len(), 1, "one chat with messages");
        let d = &docs[0];
        assert_eq!(d["service"], "signal");
        assert_eq!(d["id"], "export-2");
        assert_eq!(d["title"], "Ana Paz");
        assert_eq!(d["peer_phone"], "34600000000");
        let msgs = d["messages"].as_array().expect("messages");
        assert_eq!(msgs.len(), 2, "the item without a body is skipped");
        assert_eq!(msgs[0]["role"], "user");
        assert_eq!(msgs[0]["content"], "hola");
        assert_eq!(msgs[0]["ts"], 1_794_343_648);
        assert_eq!(msgs[1]["role"], "peer");
    }

    #[test]
    fn el_export_de_signal_no_inventa_conversaciones() {
        // A chat without messages does not appear.
        let texto = r#"{"chat":{"id":"7","recipientId":"9"}}"#;
        assert!(crate::sync_web::parse_signal_export(texto).is_empty());
    }

    #[test]
    fn the_registry_has_no_duplicate_ids() {
        let mut ids: Vec<&str> = SOURCES.iter().map(|s| s.id).collect();
        ids.sort();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len(), "there are two sources with the same id");
        assert!(SOURCES.len() >= 2);
    }

    #[test]
    fn only_the_declared_sources_need_the_network() {
        let with_network: Vec<&str> = SOURCES
            .iter()
            .filter(|s| s.needs_network)
            .map(|s| s.id)
            .collect();
        // MEASURED (2026-12-05, CI run 47441694754): the lane of the web
        // versions added its source (the pages the browser of the phone has
        // open, through the DevTools socket) and it needs the network like
        // Drive: the registry says so and the test was one step behind.
        assert_eq!(with_network, vec!["web_versions", "drive"]);
        // The automatic cycle never needs the network.
        for s in SOURCES.iter().filter(|s| s.automatic) {
            assert!(
                !s.needs_network,
                "{} is automatic and needs the network",
                s.id
            );
        }
    }

    #[test]
    fn the_message_key_is_the_content_not_the_id() {
        let a = message_content_key("user", 10, "the same text");
        let b = message_content_key("user", 10, "the same text");
        assert_eq!(a, b);
        let c = message_content_key("peer", 10, "the same text");
        assert_ne!(a, c);
    }

    #[test]
    fn the_search_document_has_the_shape_the_search_reads() {
        let doc = to_search_doc(&sample("chatgpt", "c1"));
        assert_eq!(doc["service"].as_str(), Some("chatgpt"));
        assert_eq!(doc["id"].as_str(), Some("c1"));
        assert_eq!(doc["title"].as_str(), Some("a title"));
        assert!(doc["updated_at"].as_f64().is_some());
        let msgs = doc["messages"].as_array().expect("messages");
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["role"].as_str(), Some("user"));
        assert_eq!(msgs[0]["content"].as_str(), Some("the first message"));
        assert!(msgs[0]["ts"].as_f64().is_some());
    }

    #[test]
    fn the_digest_document_has_the_shape_the_digest_reads() {
        let merged = merge_digest_conversation(None, &sample("chatgpt", "c1"));
        assert_eq!(merged.service, "chatgpt");
        assert_eq!(merged.conversation_id, "c1");
        assert_eq!(merged.messages.len(), 2);
        assert_eq!(merged.messages[0].author, "user");
        assert_eq!(merged.messages[0].text, "the first message");
        assert!(merged.messages[0].verified);
        assert_eq!(merged.access, crate::sync_chats::AccessLevel::Completo);
    }

    #[test]
    fn importing_twice_does_not_duplicate() {
        let c = sample("chatgpt", "same-id");
        persist(std::slice::from_ref(&c));
        persist(std::slice::from_ref(&c));
        let docs = crate::sync::stored_conversations();
        let mine: Vec<&Value> = docs
            .iter()
            .filter(|d| d["id"].as_str() == Some("same-id"))
            .collect();
        assert_eq!(mine.len(), 1, "the conversation was duplicated");
        let msgs = mine[0]["messages"].as_array().expect("messages");
        assert_eq!(msgs.len(), 2, "the messages were duplicated");
        let store = crate::sync_chats::load_store();
        // MEASURED (2026-12-04, the boss): the key of a conversation carries
        // its account.
        let key = crate::sync_chats::conversation_key_of("chatgpt", &c.account.id, "same-id");
        let conv = store
            .get(&key)
            .expect("the conversation is in the digest store");
        assert_eq!(
            conv.messages.len(),
            2,
            "the digest store duplicated the messages"
        );
    }

    #[test]
    fn the_document_carries_its_account() {
        let doc = to_search_doc(&sample("claude", "c-cuenta"));
        assert_eq!(
            doc["account"]["id"].as_str(),
            Some("claude::email::0123456789abcdef")
        );
        assert_eq!(doc["account"]["kind"].as_str(), Some("email"));
        assert_eq!(doc["account"]["label"].as_str(), Some("ow***@***.com"));
    }

    #[test]
    fn the_merge_never_loses_the_account() {
        let guardada = to_search_doc(&sample("claude", "c-merge"));
        // The incoming document has no account: the stored one is kept.
        let entrante = json!({
            "service": "claude",
            "id": "c-merge",
            "messages": guardada["messages"].clone(),
        });
        let salida = merge_search_doc(Some(&guardada), &entrante);
        assert_eq!(
            salida["account"]["id"].as_str(),
            Some("claude::email::0123456789abcdef"),
            "the merge lost the account"
        );
        // The incoming document has an account: it wins.
        let mut con_cuenta = to_search_doc(&sample("claude", "c-merge"));
        con_cuenta["account"]["id"] = json!("claude::email::fedcba9876543210");
        let salida2 = merge_search_doc(Some(&guardada), &con_cuenta);
        assert_eq!(
            salida2["account"]["id"].as_str(),
            Some("claude::email::fedcba9876543210")
        );
    }

    #[test]
    fn two_accounts_of_the_same_service_are_two_conversations() {
        let mut otra = sample("claude", "c-dos");
        otra.account.id = "claude::email::fedcba9876543210".to_string();
        persist(std::slice::from_ref(&sample("claude", "c-dos")));
        persist(std::slice::from_ref(&otra));
        let docs = crate::sync::stored_conversations();
        let mios: Vec<&Value> = docs
            .iter()
            .filter(|d| d["id"].as_str() == Some("c-dos"))
            .collect();
        assert_eq!(mios.len(), 2, "the two accounts were merged");
    }

    #[test]
    fn a_partial_import_does_not_lose_the_stored_messages() {
        let full = to_search_doc(&sample("chatgpt", "c2"));
        let mut partial = full.clone();
        partial["messages"] = json!([full["messages"][0].clone()]);
        let merged = merge_search_doc(Some(&full), &partial);
        let msgs = merged["messages"].as_array().expect("messages");
        assert_eq!(msgs.len(), 2, "a partial read lost a message");
    }

    #[test]
    fn the_owner_of_a_conversation_survives_the_note() {
        let note = note_for("antigravity_sessions", "a note");
        assert_eq!(
            hub_source_of(&note).as_deref(),
            Some("antigravity_sessions")
        );
        assert_eq!(strip_hub_marker(&note), "a note");
        // The marker is never duplicated.
        let twice = note_for("exports", &note);
        assert_eq!(hub_source_of(&twice).as_deref(), Some("exports"));
        assert_eq!(twice.matches(HUB_MARKER).count(), 1);
    }

    #[test]
    fn the_export_is_read_into_conversations() {
        let text = r#"[{"id":"c9","title":"Hello","update_time":1700000000.0,
            "default_model_slug":"gpt-4","mapping":{"n1":{"message":{"author":{"role":"user"},
            "content":{"parts":["hello"]},"create_time":1700000000.0}}}}]"#;
        let parsed = crate::sync_web::parse_export(text, "openai");
        assert_eq!(parsed.len(), 1);
        let conv = from_search_doc(&parsed[0], "exports").expect("the conversation");
        assert_eq!(conv.service, "chatgpt");
        assert_eq!(conv.id, "c9");
        assert_eq!(conv.messages.len(), 1);
        assert_eq!(conv.messages[0].author, "user");
        assert_eq!(conv.access, crate::sync_chats::AccessLevel::Completo);
    }

    #[test]
    fn the_transcript_is_read_with_its_roles() {
        let dir = temp_dir("transcript");
        let path = dir.join("transcript.jsonl");
        std::fs::write(
            &path,
            "{\"step_index\":1,\"type\":\"USER_INPUT\",\"source\":\"USER_EXPLICIT\",\"status\":\"DONE\",\"content\":\"hello there\"}\n\
             {\"step_index\":2,\"type\":\"PLANNER_RESPONSE\",\"source\":\"MODEL\",\"status\":\"DONE\",\"content\":\"hi back\"}\n",
        )
        .expect("the transcript is written");
        let msgs = read_transcript(&path);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].author, "user");
        assert_eq!(msgs[0].text, "hello there");
        assert_eq!(msgs[1].author, "assistant");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_inventory_counts_the_conversations_of_every_source() {
        persist(std::slice::from_ref(&sample("chatgpt", "c3")));
        let inv = inventory();
        let list = inv["sources"].as_array().expect("sources");
        let exports = list
            .iter()
            .find(|s| s["id"].as_str() == Some("exports"))
            .expect("the exports source");
        // MEASURED (2026-12-04): the store is shared by the tests of the
        // module (and by the daemon): the exact count is not deterministic.
        assert!(exports["conversations"].as_u64().unwrap_or(0) >= 1);
        assert!(
            inv["store"]["search"]["conversations"]
                .as_u64()
                .unwrap_or(0)
                >= 1
        );
        assert!(
            inv["store"]["digest"]["conversations"]
                .as_u64()
                .unwrap_or(0)
                >= 1
        );
    }

    #[test]
    fn an_unknown_source_is_reported_and_not_imported() {
        let r = import_source("there-is-no-such-source");
        assert_eq!(r["ok"], json!(false));
        assert_eq!(r["error"].as_str(), Some("unknown_source"));
        let list = r["sources"].as_array().expect("the known sources");
        assert!(list.len() >= 2);
    }

    #[test]
    fn only_the_source_that_was_asked_for_runs() {
        let r = import_source("exports");
        let sources = r["sources"].as_object().expect("the report");
        assert!(sources.contains_key("exports"));
        assert!(!sources.contains_key("chat_store"), "another source ran");
        assert!(!sources.contains_key("drive"), "a network source ran");
    }

    #[test]
    fn the_tick_waits_for_the_interval() {
        // MEASURED (2026-12-04, CI runs 47406857092 and 47416294394): the
        // lock of the import is global to the PROCESS and the tests run in
        // parallel: the cycle of `bus_ejecutor` imports at the same moment
        // and a `tick()` of this test answered `{"ran": false, "reason": "an
        // import is already running"}` for more than 20 seconds (its import
        // is slow in the CI).  What this test asserts is the INTERVAL, so it
        // asks the pure part of the tick: no import and no lock.
        // MEASURED (2026-12-04): the state of the last import is shared by
        // the tests of the module: the test starts from an empty one.
        let _ = std::fs::remove_file(state_path());
        assert!(
            motivo_para_no_correr().is_none(),
            "the first tick has to be due (the state of this test is empty)"
        );
        // An import ran: the next one is not due yet.
        save_state(&json!({ "ok": true, "epoch": now_epoch(), "iso": crate::mesh::now_iso() }));
        let second = motivo_para_no_correr().expect("the second tick is not due");
        assert_eq!(second["ran"], json!(false));
        assert_eq!(second["reason"].as_str(), Some("it is not due yet"));
        assert!(second["next_in_s"].as_i64().unwrap_or(0) > 0);
    }
}
