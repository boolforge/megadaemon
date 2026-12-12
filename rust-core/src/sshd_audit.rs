//! The audit trail of the native SSH recovery server.
//!
//! WHAT IS AUDITED
//! ---------------
//! One NDJSON line per connection attempt and one per executed command. The
//! line carries the channel, the peer, the result and the identity of the key
//! as `sha16` (the first 16 hexadecimal characters of the SHA-256 of the
//! public key blob).
//!
//! The key MATERIAL is never written: not the private key, not the public
//! key line, not a signature. The identity of the key is the hash, and the
//! hash is computed from the public blob.
//!
//! The arguments of a command are redacted BEFORE they are written: the
//! obvious secret shapes (`password=`, `token=`, `Bearer ...`, a private key
//! block, a long base64 run, ...) become `[redacted]`.
//!
//! The file is created with mode 0600 and the mode is enforced on every write:
//! the audit says who entered the phone, and that list is worth protecting
//! too.
//!
//! WHY A SEPARATE FILE
//! -------------------
//! The audit of the recovery server is a DIFFERENT artifact from the audit of
//! the general daemon (`ssh_audit.ndjson`, written by `sshd.rs`): this one
//! lives in `state/ssh-audit.ndjson` and it follows the policy of the
//! recovery server (a key as `sha16`, redacted arguments, a channel and a
//! result on every line). The two files never mix.

use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The name of the audit file inside the state directory.
pub const AUDIT_FILE_NAME: &str = "ssh-audit.ndjson";

/// The text that replaces a secret.
pub const REDACTED: &str = "[redacted]";

/// The text that replaces a public key found inside an argument.
pub const REDACTED_KEY: &str = "[redacted:public-key]";

/// The text that replaces a private key block.
pub const REDACTED_PRIVATE: &str = "[redacted:private-key]";

/// The shapes of a token that are a secret by themselves (a prefix).
const SECRET_PREFIXES: &[&str] = &[
    "ya29.",
    "1//",
    "4/0A",
    "ghp_",
    "gho_",
    "github_pat_",
    "sk-",
    "sk_live_",
    "mdaemon_sk_live_",
    "GOCSPX-",
    "AIza",
    "xoxb-",
    "xoxp-",
    "AKIA",
];

/// The names of an assignment whose value is always a secret.
const SENSITIVE_NAMES: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "accesstoken",
    "access_token",
    "apikey",
    "api_key",
    "authorization",
    "auth",
    "bearer",
    "credential",
    "credentials",
    "private_key",
    "privatekey",
    "passphrase",
    "session_key",
];

/// The types of a public key (their presence in an argument means that the
/// material of a key is there).
const KEY_TYPES: &[&str] = &[
    "ssh-ed25519",
    "ssh-rsa",
    "ssh-dss",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "sk-ssh-ed25519@openssh.com",
    "sk-ecdsa-sha2-nistp256@openssh.com",
];

/// The first 16 hexadecimal characters of the SHA-256 of a public key blob.
///
/// This is the ONLY identity of a key that reaches the log and the audit.
pub fn sha16(blob: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(blob);
    let mut out = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        out.push_str(&format!("{:02x}", byte));
    }
    out
}

/// The seconds since the epoch.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Is this token the type of a public key?
fn is_key_type(token: &str) -> bool {
    KEY_TYPES.contains(&token)
}

/// Is this name the name of a secret?
fn is_sensitive_name(name: &str) -> bool {
    let clean: String = name
        .trim_start_matches('-')
        .trim_start_matches('.')
        .to_ascii_lowercase();
    SENSITIVE_NAMES.iter().any(|n| *n == clean)
}

/// Does this value look like a secret (a long opaque run)?
fn looks_like_secret(value: &str) -> bool {
    if value.len() < 24 {
        return false;
    }
    // A path is not a token.
    if value.starts_with('/') {
        return false;
    }
    if SECRET_PREFIXES.iter().any(|p| value.starts_with(p)) {
        return true;
    }
    value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-'))
}

/// The name and the value of an assignment (`name=value` or `name:value`).
fn split_assignment(token: &str) -> Option<(&str, &str)> {
    let idx = token.find(['=', ':'])?;
    let name = &token[..idx];
    let value = &token[idx + 1..];
    if name.is_empty() {
        return None;
    }
    Some((name, value))
}

/// Redacts one token (a word without spaces).
fn redact_token(token: &str, redact_next: &mut bool) -> String {
    if *redact_next {
        *redact_next = false;
        return REDACTED.to_string();
    }
    if is_key_type(token) {
        return REDACTED_KEY.to_string();
    }
    let lower = token.to_ascii_lowercase();
    if lower == "bearer" || lower == "basic" {
        // The secret is the NEXT word (Bearer eyJhbGci...).
        *redact_next = true;
        return token.to_string();
    }
    if let Some((name, value)) = split_assignment(token) {
        let sep = if token.contains('=') { '=' } else { ':' };
        if is_sensitive_name(name) {
            return format!("{}{}{}", name, sep, REDACTED);
        }
        if looks_like_secret(value) {
            return format!("{}{}{}", name, sep, REDACTED);
        }
        return token.to_string();
    }
    if looks_like_secret(token) {
        return REDACTED.to_string();
    }
    token.to_string()
}

/// Redacts the obvious secrets of a text.
///
/// The private key block is cut as a whole (a partially written private key
/// is still a leak), the assignments with a secret name lose their value, and
/// a long opaque run becomes `[redacted]`.
pub fn redact(text: &str) -> String {
    if let Some(idx) = text.find("PRIVATE KEY-----") {
        // The block is cut from its header: the marker of a private key does
        // not reach the log either.
        let head = match text[..idx].rfind("-----BEGIN") {
            Some(start) => &text[..start],
            None => &text[..idx],
        };
        let mut out = String::with_capacity(head.len() + REDACTED_PRIVATE.len());
        out.push_str(head);
        out.push_str(REDACTED_PRIVATE);
        return out;
    }
    let mut out = String::with_capacity(text.len());
    let mut redact_next = false;
    let mut start = 0usize;
    for (i, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if i > start {
                out.push_str(&redact_token(&text[start..i], &mut redact_next));
            }
            out.push(ch);
            start = i + ch.len_utf8();
        }
    }
    if start < text.len() {
        out.push_str(&redact_token(&text[start..], &mut redact_next));
    }
    out
}

/// One event of the audit trail.
#[derive(Debug, Clone)]
pub struct Event {
    /// The channel of the connection (`loopback`, `lan` or `tunnel`).
    pub channel: &'static str,
    /// The peer (an IP address, with the port when it is known).
    pub peer: String,
    /// The result (`accept`, `reject`, `allow` or `deny`).
    pub result: &'static str,
    /// The reason of a rejection (empty when there is none).
    pub reason: &'static str,
    /// The identity of the key (`sha16`), never the key itself.
    pub key_sha16: Option<String>,
    /// The user asked by the client.
    pub user: Option<String>,
    /// The command (redacted before it is written).
    pub command: Option<String>,
    /// The moment of the event (seconds since the epoch).
    pub ts: u64,
}

impl Event {
    /// A new event of a connection attempt.
    pub fn connection(channel: &'static str, peer: &str, result: &'static str) -> Event {
        Event {
            channel,
            peer: peer.to_string(),
            result,
            reason: "",
            key_sha16: None,
            user: None,
            command: None,
            ts: now_secs(),
        }
    }

    /// The event of an executed command.
    pub fn command(
        channel: &'static str,
        peer: &str,
        result: &'static str,
        command: &str,
    ) -> Event {
        Event {
            channel,
            peer: peer.to_string(),
            result,
            reason: "",
            key_sha16: None,
            user: None,
            command: Some(command.to_string()),
            ts: now_secs(),
        }
    }

    /// The reason of the event.
    pub fn with_reason(mut self, reason: &'static str) -> Event {
        self.reason = reason;
        self
    }

    /// The identity of the key of the event.
    pub fn with_key(mut self, sha16: &str) -> Event {
        self.key_sha16 = Some(sha16.to_string());
        self
    }

    /// The user of the event.
    pub fn with_user(mut self, user: &str) -> Event {
        self.user = Some(user.to_string());
        self
    }

    /// The JSON of the event (the command is redacted here).
    pub fn to_json(&self) -> Value {
        let mut line = json!({
            "ts": self.ts,
            "event": if self.command.is_some() { "command" } else { "connection" },
            "channel": self.channel,
            "peer": self.peer,
            "result": self.result,
        });
        if let (Some(obj), Some(cmd)) = (line.as_object_mut(), self.command.as_ref()) {
            obj.insert("command".to_string(), json!(redact(cmd)));
        }
        if let Some(obj) = line.as_object_mut() {
            if !self.reason.is_empty() {
                obj.insert("reason".to_string(), json!(self.reason));
            }
            if let Some(key) = self.key_sha16.as_ref() {
                obj.insert("key_sha16".to_string(), json!(key));
            }
            if let Some(user) = self.user.as_ref() {
                obj.insert("user".to_string(), json!(user));
            }
        }
        line
    }
}

/// The audit trail of the SSH recovery server.
#[derive(Debug, Clone)]
pub struct Audit {
    path: PathBuf,
}

impl Audit {
    /// The audit of a state directory.
    pub fn new(state_dir: &Path) -> Audit {
        Audit {
            path: state_dir.join(AUDIT_FILE_NAME),
        }
    }

    /// The path of the audit file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one event to the trail.
    ///
    /// Returns false when the event could not be written (the audit must never
    /// take the server down, but the caller can report the loss).
    pub fn record(&self, event: &Event) -> bool {
        let Ok(text) = serde_json::to_string(&event.to_json()) else {
            return false;
        };
        let Some(parent) = self.path.parent() else {
            return false;
        };
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
        let mut opts = OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let Ok(mut file) = opts.open(&self.path) else {
            return false;
        };
        restrict_permissions(&file);
        writeln!(file, "{}", text).is_ok()
    }

    /// The lines of the trail (the raw NDJSON, one line per event).
    pub fn lines(&self) -> Vec<String> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => text
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.to_string())
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}

/// Forces the mode of an open file to 0600 (the audit is private).
#[cfg(unix)]
fn restrict_permissions(file: &std::fs::File) {
    use std::os::unix::fs::PermissionsExt;
    let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
}

/// The mode is not enforced on the platforms without POSIX permissions.
#[cfg(not(unix))]
fn restrict_permissions(_file: &std::fs::File) {}
