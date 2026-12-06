// ! The ATTACHMENTS of the conversations: the metadata, the extraction
// ! and the manifest for an LLM.
//!
// ! WHY: the owner asks that every attachment of every conversation (his and
// ! the other party's) is extracted and saved, and that everything is
// ! processable by an LLM.  The part that decides WHAT an attachment is and
// ! what the manifest says is pure, so it lives here and it is testable
// ! without a phone: the daemon only moves the bytes.
//!
// ! THE ACCOUNT: every attachment carries the account of the conversation it
// ! belongs to (the service, the id, the kind of the id and the label that
// ! the owner sees).  Two accounts of the same service never end up in the
// ! same place.

use crate::json::Value;

// / The state of an attachment.
pub const EXTRACTED: &str = "extracted";
// / The metadata is known but the bytes were not reachable.
pub const METADATA_ONLY: &str = "metadata_only";
// / The bytes are not there (the source does not have them).
pub const UNREACHABLE: &str = "unreachable";

/// An attachment of a conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    // /The name of the file.
    pub name: String,
    // / The type of the file (the mime type of the source).
    pub mime: String,
    // / The path of the file, relative to the export.
    pub path: String,
    // / Who sent it: "user" (the owner) or "peer" (the other party).
    pub from: String,
    // / The name of the author, as the source gives it.
    pub author: String,
    // / The conversation it belongs to.
    pub conversation: String,
    // / The account it belongs to.
    pub account: String,
    // / How many bytes it has.
    pub bytes: u64,
    // / The SHA-256 of the bytes (empty when they were not read).
    pub sha256: String,
    // / The text of the attachment, when it is a text one.
    pub text: String,
    // / The state: extracted, metadata_only or unreachable.
    pub state: String,
}

impl Attachment {
    // / A new attachment with no bytes yet.
    pub fn new(name: &str, mime: &str, path: &str) -> Self {
        Attachment {
            name: name.to_string(),
            mime: mime.to_string(),
            path: path.to_string(),
            from: "peer".to_string(),
            author: String::new(),
            conversation: String::new(),
            account: String::new(),
            bytes: 0,
            sha256: String::new(),
            text: String::new(),
            state: METADATA_ONLY.to_string(),
        }
    }

    // / The file name without the folders.
    pub fn file_name(&self) -> String {
        self.path
            .rsplit('/')
            .next()
            .unwrap_or(self.name.as_str())
            .to_string()
    }
}

// / The attachments of a Telegram export (the metadata of the source).
///
// / The export is a JSON with the chats and their messages; the messages that
// / carry a file or a photo have the path of the media in the keys "file",
// / "photo", "media" and "thumbnail".  The bytes are NOT here: the daemon
// / reads them and fills the bytes, the sha256 and the text.
///
// / The messages of the owner are told apart from one another
// / party with the personal_information.user_id of the export.
pub fn attachments_of_export(document: &str) -> Vec<Attachment> {
    let Ok(value) = crate::json::parse(document) else {
        return vec![];
    };
    let owner_id = match value
        .get("personal_information")
        .and_then(|p| p.get("user_id"))
    {
        Some(Value::Text(t)) => t.clone(),
        Some(Value::Number(n)) => format!("{}", *n as i64),
        _ => String::new(),
    };
    let Some(chats) = value
        .get("chats")
        .and_then(|c| c.get("list"))
        .and_then(|v| v.as_array())
    else {
        return vec![];
    };
    let mut out: Vec<Attachment> = Vec::new();
    for chat in chats {
        let titulo = chat
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let id = match chat.get("id") {
            Some(Value::Number(n)) => format!("{}", *n as i64),
            Some(Value::Text(t)) => t.clone(),
            _ => titulo.clone(),
        };
        let conversacion = if titulo.is_empty() {
            id.clone()
        } else {
            format!("{} ({})", titulo, id)
        };
        let Some(mensajes) = chat.get("messages").and_then(|v| v.as_array()) else {
            continue;
        };
        for mensaje in mensajes {
            let autor = mensaje
                .get("from")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let from_id = mensaje
                .get("from_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let de_quien = if !owner_id.is_empty()
                && id_normalizado(&from_id) == id_normalizado(&owner_id)
            {
                "user"
            } else {
                "peer"
            };
            let mime = mensaje
                .get("media_type")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            for clave in ["file", "photo", "media", "thumbnail"] {
                let Some(ruta) = mensaje.get(clave).and_then(|v| v.as_str()) else {
                    continue;
                };
                if ruta.is_empty() {
                    continue;
                }
                let mut adjunto = Attachment::new(ruta, &mime, ruta);
                adjunto.author = autor.clone();
                adjunto.from = de_quien.to_string();
                adjunto.conversation = conversacion.clone();
                out.push(adjunto);
            }
        }
    }
    out
}

// / The id of the author, in the form that compares ("user1234" and
// / "1234" are the same person).
fn id_normalizado(id: &str) -> String {
    let limpio = id.trim();
    for prefijo in ["user", "channel"] {
        if let Some(resto) = limpio.strip_prefix(prefijo) {
            return resto.to_string();
        }
    }
    limpio.to_string()
}

// / Fills the bytes of an attachment (the daemon reads them) and its state.
pub fn with_bytes(adjunto: &mut Attachment, bytes: &[u8]) {
    adjunto.bytes = bytes.len() as u64;
    adjunto.sha256 = crate::sha::sha256_hex(bytes);
    adjunto.state = EXTRACTED.to_string();
    if is_text(&adjunto.mime) {
        let text = String::from_utf8_lossy(bytes);
        // Only the first 4000 characters: the manifest has to be READABLE.
        adjunto.text = text.chars().take(4000).collect();
    }
}

// / Is this mime type a text one?
pub fn is_text(mime: &str) -> bool {
    let m = mime.to_ascii_lowercase();
    m.starts_with("text/")
        || m.contains("json")
        || m.contains("xml")
        || m.contains("csv")
        || m.contains("markdown")
        || m.contains("pdf")
        || m.ends_with("+json")
}

// / The manifest of the attachments, ready for an LLM.
///
// / It is Markdown: the model reads it as it is, and every line says WHICH
// / ACCOUNT the attachment belongs to, WHICH CONVERSATION and WHO sent it
// / (the owner or the other party).
pub fn manifest(attachments: &[Attachment], account_label: &str) -> String {
    let mut out = String::new();
    out.push_str("# Attachments\n\n");
    out.push_str(&format!("- account: {}\n", account_label));
    out.push_str(&format!("- attachments: {}\n", attachments.len()));
    out.push_str("\n## Inventory\n\n");
    out.push_str("| account | conversation | from | author | type | bytes | sha256 | file |\n");
    out.push_str("|---|---|---|---|---|---|---|---|\n");
    for a in attachments {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
            if a.account.is_empty() {
                account_label
            } else {
                a.account.as_str()
            },
            a.conversation,
            a.from,
            a.author,
            if a.mime.is_empty() {
                "unknown"
            } else {
                a.mime.as_str()
            },
            a.bytes,
            if a.sha256.is_empty() {
                "-"
            } else {
                a.sha256.as_str()
            },
            a.file_name(),
        ));
    }
    out.push_str("\n## Content\n\n");
    for a in attachments {
        out.push_str(&format!(
            "### {} ({} , {})\n\n",
            a.file_name(),
            a.conversation,
            a.from
        ));
        if a.text.is_empty() {
            out.push_str(&format!(
                "- state: {} (no text: it is not a text file)\n\n",
                a.state
            ));
        } else {
            out.push_str(&format!("- state: {}\n\n", a.state));
            out.push_str("```\n");
            out.push_str(&a.text);
            out.push_str("\n```\n\n");
        }
    }
    out
}

// / The manifest of the attachments, one JSON object per line.
pub fn manifest_jsonl(attachments: &[Attachment]) -> String {
    let mut out = String::new();
    for a in attachments {
        let objeto = crate::json::Value::Object(vec![
            ("account".to_string(), crate::json::Value::Text(a.account.clone())),
            (
                "conversation".to_string(),
                crate::json::Value::Text(a.conversation.clone()),
            ),
            ("from".to_string(), crate::json::Value::Text(a.from.clone())),
            ("author".to_string(), crate::json::Value::Text(a.author.clone())),
            ("name".to_string(), crate::json::Value::Text(a.file_name())),
            ("mime".to_string(), crate::json::Value::Text(a.mime.clone())),
            ("bytes".to_string(), crate::json::Value::Number(a.bytes as f64)),
            ("sha256".to_string(), crate::json::Value::Text(a.sha256.clone())),
            ("state".to_string(), crate::json::Value::Text(a.state.clone())),
            ("text".to_string(), crate::json::Value::Text(a.text.clone())),
        ]);
        out.push_str(&format!(
            "{}\n",
            match crate::json::to_string(&objeto) {
                Ok(t) => t,
                Err(_) => String::new(),
            }
        ));
    }
    out
}
