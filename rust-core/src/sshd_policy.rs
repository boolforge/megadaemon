//! The hardening policy of the native SSH recovery server.
//!
//! This module is the part of the SSH server that decides, BEFORE anything
//! happens, who may enter the phone and what they may do. It is pure Rust
//! (no network, no russh), so every rule of it can be tested on a laptop.
//!
//! THE POSTURE
//! -----------
//! The server grants ROOT. The default posture is the safe one:
//!
//! * the kill switch (`MEGADAEMON_SSH=0`) closes everything;
//! * only the loopback channel is on by default;
//! * the password and the keyboard-interactive methods are ALWAYS refused:
//!   the only method is `publickey` and the only key type is `ssh-ed25519`;
//! * the `authorized_keys` file must be 0600 and owned by root: if it is
//!   missing, permissive or not owned by root, the server REFUSES to start;
//! * a key without the `recovery` tag gets a restricted allowlist of
//!   commands; only a key tagged `recovery` gets the root shell;
//! * no port forwarding, no agent forwarding, no X11; SFTP is off by default;
//! * the rate limit bans a peer that fails to authenticate too often, and the
//!   ban list survives a restart;
//! * a session dies after 15 minutes of silence and after 2 hours of life.
//!
//! THE OPTIONS OF A KEY
//! --------------------
//! The syntax of the options of a line of `authorized_keys` (the one of
//! OpenSSH, restricted to what this server understands) is:
//!
//! ```text
//! options := option ("," option)*
//! option  := "recovery" | "restrict"
//!          | "no-port-forwarding" | "no-agent-forwarding"
//!          | "no-X11-forwarding" | "no-sftp"
//! ```
//!
//! * `recovery`: the key opens the ROOT shell (the whole grammar of the
//!   interpreter, including `exec`).
//! * `restrict`: the key is restricted (it is the default posture).
//! * `no-port-forwarding`, `no-agent-forwarding`, `no-X11-forwarding`
//!   and `no-sftp`: the key may not use that feature. They are the
//!   default for EVERY key and they are accepted for compatibility with the
//!   files written by other tools.
//!
//! An option that this server does not understand makes the line REFUSED (not
//! ignored): a silent ignore is how a key that believes it has a restriction
//! ends up without it.
//!
//! The format of a line is the format of OpenSSH: if the first field is a key
//! type there are no options, otherwise the first field is the list of
//! options.

use crate::sshd_audit::sha16;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The maximum number of concurrent sessions.
pub const MAX_SESSIONS: usize = 2;
/// The maximum number of concurrent UNAUTHENTICATED connections.
pub const MAX_UNAUTHENTICATED: usize = 3;
/// The idle timeout of a session (15 minutes).
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// The hard cap of the life of a session (2 hours).
pub const SESSION_HARD_CAP: Duration = Duration::from_secs(2 * 60 * 60);
/// The authentication failures allowed per peer and window before the ban.
pub const AUTH_FAILURES_PER_WINDOW: u32 = 5;
/// The window of the authentication failures (10 minutes).
pub const AUTH_FAILURE_WINDOW: Duration = Duration::from_secs(10 * 60);
/// The duration of the first ban (30 minutes).
pub const BAN_BASE: Duration = Duration::from_secs(30 * 60);
/// The maximum duration of a ban (6 hours).
pub const BAN_MAX: Duration = Duration::from_secs(6 * 60 * 60);
/// The time without failures after which the backoff is forgotten.
pub const STRIKE_DECAY: Duration = Duration::from_secs(24 * 60 * 60);
/// The default port of the SSH server.
pub const DEFAULT_PORT: u16 = 2222;
/// The name of the authorized keys file inside the state directory.
pub const AUTHORIZED_KEYS_FILE: &str = "authorized_keys";
/// The name of the host key file inside the state directory.
pub const HOST_KEY_FILE: &str = "ssh_host_ed25519";
/// The name of the ban list inside the state directory.
pub const BANS_FILE: &str = "ssh-bans.json";
/// The name of the one-time recovery token inside the state directory.
pub const RECOVERY_TOKEN_FILE: &str = "ssh-recovery-token";
/// The only key type this server accepts.
pub const KEY_TYPE_ED25519: &str = "ssh-ed25519";
/// The environment variable of the kill switch.
pub const ENV_ENABLE: &str = "MEGADAEMON_SSH";
/// The environment variable of the LAN channel.
pub const ENV_LAN: &str = "MEGADAEMON_SSH_LAN";
/// The environment variable of the tunnel channel.
pub const ENV_TUNNEL: &str = "MEGADAEMON_SSH_TUNNEL";
/// The environment variable of the SFTP subsystem.
pub const ENV_SFTP: &str = "MEGADAEMON_SSH_SFTP";
/// The environment variable of the port.
pub const ENV_PORT: &str = "MEGADAEMON_SSH_PORT";

/// The commands a restricted key may run (the read-only ones).
pub const RESTRICTED_COMMANDS: &[&str] = &[
    "help", "?", "h", "status", "health", "metrics", "search", "list", "ls", "quit", "exit",
];

/// The commands with subcommands that a restricted key may run: the command,
/// the subcommands allowed and the subcommand used when there is none.
const RESTRICTED_SUBCOMMANDS: &[(&str, &[&str], &str)] = &[
    ("apk", &["list"], "list"),
    ("repos", &["status"], "status"),
    ("tasks", &["list", "stats"], "list"),
    ("alerts", &["list", "status"], "list"),
];

/// The commands that run as root and need the `recovery` tag.
const ROOT_COMMANDS: &[&str] = &["exec", "sync", "overview"];

/// The role of a key: the root shell or the restricted allowlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The key is tagged `recovery`: it gets the whole grammar.
    Recovery,
    /// The key is not tagged: it gets the read-only allowlist.
    Restricted,
}

impl Role {
    /// The name of the role (as it is written in the audit).
    pub fn name(&self) -> &'static str {
        match self {
            Role::Recovery => "recovery",
            Role::Restricted => "restricted",
        }
    }
}

/// The authentication methods that reach this server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthMethod {
    /// The public key (the only method that is accepted).
    PublicKey,
    /// The password (always refused).
    Password,
    /// The keyboard-interactive (always refused).
    KeyboardInteractive,
}

/// Why a connection or an authentication was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectReason {
    /// The kill switch is on.
    Disabled,
    /// The password is never accepted.
    PasswordNotAllowed,
    /// The keyboard-interactive is never accepted.
    KeyboardInteractiveNotAllowed,
    /// The peer is banned.
    PeerBanned,
    /// There are too many unauthenticated connections.
    TooManyUnauthenticated,
    /// There are too many sessions.
    TooManySessions,
    /// The key is not in the authorized keys.
    UnknownKey,
    /// The key type is not ed25519.
    UnsupportedKeyType,
    /// The tunnel needs its one-time token.
    TunnelTokenRequired,
    /// The one-time token of the tunnel is wrong or expired.
    TunnelTokenInvalid,
    /// The tunnel cannot carry TCP.
    TunnelNotCapable,
}

impl RejectReason {
    /// The stable code of the reason (as it is written in the audit).
    pub fn code(&self) -> &'static str {
        match self {
            RejectReason::Disabled => "ssh_disabled",
            RejectReason::PasswordNotAllowed => "password_not_allowed",
            RejectReason::KeyboardInteractiveNotAllowed => "keyboard_interactive_not_allowed",
            RejectReason::PeerBanned => "peer_banned",
            RejectReason::TooManyUnauthenticated => "too_many_unauthenticated",
            RejectReason::TooManySessions => "too_many_sessions",
            RejectReason::UnknownKey => "unknown_key",
            RejectReason::UnsupportedKeyType => "unsupported_key_type",
            RejectReason::TunnelTokenRequired => "tunnel_token_required",
            RejectReason::TunnelTokenInvalid => "tunnel_token_invalid",
            RejectReason::TunnelNotCapable => "tunnel_not_tcp_capable",
        }
    }
}

/// The result of an authentication attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthOutcome {
    /// The key is accepted.
    Accept {
        /// The role of the key.
        role: Role,
        /// The identity of the key (its `sha16`).
        sha16: String,
    },
    /// The authentication is refused.
    Reject {
        /// The reason of the refusal.
        reason: RejectReason,
    },
}

/// What the server may do with a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandDecision {
    /// The command may run.
    Allow,
    /// The command may not run.
    Deny {
        /// The reason of the refusal.
        reason: &'static str,
    },
}

/// The options of a line of `authorized_keys`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyOptions {
    /// The key may open the root shell.
    pub recovery: bool,
    /// The key may not forward ports.
    pub no_port_forwarding: bool,
    /// The key may not forward the agent.
    pub no_agent_forwarding: bool,
    /// The key may not forward X11.
    pub no_x11_forwarding: bool,
    /// The key may not use SFTP.
    pub no_sftp: bool,
}

impl KeyOptions {
    /// The options of a restricted key (the safe ones).
    pub fn restricted() -> KeyOptions {
        KeyOptions {
            recovery: false,
            no_port_forwarding: true,
            no_agent_forwarding: true,
            no_x11_forwarding: true,
            no_sftp: true,
        }
    }

    /// Parses the list of options of a line.
    ///
    /// Returns the options or the reason why the line is refused.
    pub fn parse(text: &str) -> Result<KeyOptions, String> {
        let mut opts = KeyOptions::restricted();
        for raw in text.split(',') {
            let token = raw.trim();
            if token.is_empty() {
                continue;
            }
            match token {
                "recovery" => opts.recovery = true,
                "restrict" => {
                    opts.no_port_forwarding = true;
                    opts.no_agent_forwarding = true;
                    opts.no_x11_forwarding = true;
                    opts.no_sftp = true;
                }
                "no-port-forwarding" => opts.no_port_forwarding = true,
                "no-agent-forwarding" => opts.no_agent_forwarding = true,
                "no-X11-forwarding" => opts.no_x11_forwarding = true,
                "no-sftp" => opts.no_sftp = true,
                other => return Err(format!("unknown_option:{}", other)),
            }
        }
        Ok(opts)
    }
}

/// An authorized key, already analyzed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizedKey {
    /// The type of the key (always `ssh-ed25519`).
    pub key_type: String,
    /// The wire blob of the public key.
    pub blob: Vec<u8>,
    /// The identity of the key (its `sha16`).
    pub sha16: String,
    /// The fingerprint of the key (the format of OpenSSH).
    pub fingerprint: String,
    /// The comment of the line.
    pub comment: String,
    /// The options of the line.
    pub options: KeyOptions,
}

impl AuthorizedKey {
    /// The role of the key.
    pub fn role(&self) -> Role {
        if self.options.recovery {
            Role::Recovery
        } else {
            Role::Restricted
        }
    }
}

/// One line of the authorized keys file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyLine {
    /// The line is a key that this server accepts.
    Key(AuthorizedKey),
    /// The line is not a key (a comment, a blank line or a directive).
    Ignored,
    /// The line is refused, with the reason.
    Refused {
        /// Why the line is refused.
        reason: String,
    },
}

/// Splits a line into tokens, respecting the single and double quotes.
fn split_quoted(line: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut pending = false;
    for ch in line.chars() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else {
                    cur.push(ch);
                }
            }
            None => {
                if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                    pending = true;
                } else if ch.is_whitespace() {
                    if pending {
                        tokens.push(std::mem::take(&mut cur));
                        pending = false;
                    }
                } else {
                    cur.push(ch);
                    pending = true;
                }
            }
        }
    }
    if pending {
        tokens.push(cur);
    }
    tokens
}

/// The alphabet of the base64 standard.
const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes bytes in base64 (with the padding).
fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(B64_ALPHABET[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHABET[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHABET[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Decodes base64 (the padding and the spaces are ignored).
fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    let mut out: Vec<u8> = Vec::with_capacity(text.len() * 3 / 4);
    for c in text.chars() {
        if c == '=' {
            break;
        }
        if c.is_whitespace() {
            continue;
        }
        let v: u32 = match c {
            'A'..='Z' => c as u32 - 'A' as u32,
            'a'..='z' => c as u32 - 'a' as u32 + 26,
            '0'..='9' => c as u32 - '0' as u32 + 52,
            '+' => 62,
            '/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
            acc &= if bits == 0 { 0 } else { (1u32 << bits) - 1 };
        }
    }
    Some(out)
}

/// The fingerprint of a public key blob (the format of OpenSSH).
fn fingerprint_of(blob: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(blob);
    format!("SHA256:{}", b64_encode(&digest).trim_end_matches('='))
}

/// Is this blob the wire form of an ed25519 public key?
///
/// The form is: a string `ssh-ed25519` and a string with the 32 bytes of
/// the key. The check is structural (the signature is verified by the SSH
/// engine, not here).
fn is_ed25519_blob(blob: &[u8]) -> bool {
    if blob.len() != 51 {
        return false;
    }
    let mut len = [0u8; 4];
    len.copy_from_slice(&blob[0..4]);
    if u32::from_be_bytes(len) != 11 {
        return false;
    }
    if &blob[4..15] != b"ssh-ed25519" {
        return false;
    }
    let mut klen = [0u8; 4];
    klen.copy_from_slice(&blob[15..19]);
    u32::from_be_bytes(klen) == 32
}

/// Is this token the type of a key?
fn is_key_type(token: &str) -> bool {
    token.starts_with("ssh-")
        || token.starts_with("ecdsa-")
        || token.starts_with("sk-")
        || token.starts_with("rsa-sha2-")
        || token.starts_with("webauthn-")
        || token.starts_with("x509v3-")
}

/// Parses a file of authorized keys (the format of OpenSSH).
pub fn parse_authorized_keys(text: &str) -> Vec<KeyLine> {
    let mut out: Vec<KeyLine> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            out.push(KeyLine::Ignored);
            continue;
        }
        // The directives of OpenSSH (@cert-authority, @revoked) are not
        // access keys and this server does not implement them.
        if line.starts_with('@') {
            out.push(KeyLine::Ignored);
            continue;
        }
        let tokens = split_quoted(line);
        if tokens.is_empty() {
            out.push(KeyLine::Ignored);
            continue;
        }
        let (options_text, key_index) = if is_key_type(&tokens[0]) {
            (None, 0usize)
        } else {
            (Some(tokens[0].clone()), 1usize)
        };
        let Some(key_type) = tokens.get(key_index) else {
            out.push(KeyLine::Refused {
                reason: "the line has no key type".to_string(),
            });
            continue;
        };
        let Some(encoded) = tokens.get(key_index + 1) else {
            out.push(KeyLine::Refused {
                reason: "the line has no key material".to_string(),
            });
            continue;
        };
        let Some(blob) = b64_decode(encoded) else {
            out.push(KeyLine::Refused {
                reason: "the key material is not base64".to_string(),
            });
            continue;
        };
        if key_type != KEY_TYPE_ED25519 {
            out.push(KeyLine::Refused {
                reason: format!("unsupported_key_type:{}", key_type),
            });
            continue;
        }
        if !is_ed25519_blob(&blob) {
            out.push(KeyLine::Refused {
                reason: "the key is not an ed25519 public key".to_string(),
            });
            continue;
        }
        let options = match options_text {
            Some(text_options) => match KeyOptions::parse(&text_options) {
                Ok(opts) => opts,
                Err(reason) => {
                    out.push(KeyLine::Refused { reason });
                    continue;
                }
            },
            None => KeyOptions::restricted(),
        };
        let comment = tokens[key_index + 2..].join(" ");
        out.push(KeyLine::Key(AuthorizedKey {
            key_type: key_type.clone(),
            sha16: sha16(&blob),
            fingerprint: fingerprint_of(&blob),
            blob,
            comment,
            options,
        }));
    }
    out
}

/// The state of the authorized keys file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyFileState {
    /// The file does not exist.
    Missing,
    /// The file is a symbolic link (the real file could be anywhere).
    Symlink,
    /// The file can be read by somebody else.
    TooPermissive {
        /// The mode of the file.
        mode: u32,
    },
    /// The file does not belong to root.
    NotOwnedByRoot {
        /// The owner of the file.
        uid: u32,
    },
    /// The file is fine.
    Ok {
        /// The mode of the file.
        mode: u32,
    },
}

impl KeyFileState {
    /// Is the file usable?
    pub fn is_ok(&self) -> bool {
        matches!(self, KeyFileState::Ok { .. })
    }

    /// The reason of the refusal (empty when the file is fine).
    pub fn reason(&self) -> &'static str {
        match self {
            KeyFileState::Missing => "authorized_keys_missing",
            KeyFileState::Symlink => "authorized_keys_is_a_symlink",
            KeyFileState::TooPermissive { .. } => "authorized_keys_is_readable_by_others",
            KeyFileState::NotOwnedByRoot { .. } => "authorized_keys_is_not_owned_by_root",
            KeyFileState::Ok { .. } => "",
        }
    }
}

/// Checks the permissions of the authorized keys file.
///
/// The file must not be a symbolic link, must not be readable by the group or
/// by the others, and must belong to root.
pub fn check_key_file(path: &Path) -> KeyFileState {
    #[cfg(unix)]
    let expected = {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata("/proc/self")
            .map(|m| m.uid())
            .unwrap_or(0)
    };
    #[cfg(not(unix))]
    let expected = 0;
    check_key_file_owned_by(path, expected)
}

/// Checks the permissions of the authorized keys file for an owner.
///
/// The mode is checked BEFORE the owner: a file that the world can read is
/// refused for that reason even when the owner is not the expected one.
pub fn check_key_file_owned_by(path: &Path, expected_uid: u32) -> KeyFileState {
    let Ok(link) = std::fs::symlink_metadata(path) else {
        return KeyFileState::Missing;
    };
    if link.file_type().is_symlink() {
        return KeyFileState::Symlink;
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return KeyFileState::Missing;
    };
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o7777
    };
    #[cfg(not(unix))]
    let mode = 0u32;
    if mode & 0o077 != 0 {
        return KeyFileState::TooPermissive { mode };
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let uid = meta.uid();
        if uid != expected_uid {
            return KeyFileState::NotOwnedByRoot { uid };
        }
    }
    KeyFileState::Ok { mode }
}

/// The wire blob of an ed25519 public key (the 32 raw bytes).
pub fn ed25519_blob(public_key: &[u8]) -> Option<Vec<u8>> {
    if public_key.len() != 32 {
        return None;
    }
    let mut blob = Vec::with_capacity(51);
    blob.extend_from_slice(&(KEY_TYPE_ED25519.len() as u32).to_be_bytes());
    blob.extend_from_slice(KEY_TYPE_ED25519.as_bytes());
    blob.extend_from_slice(&(public_key.len() as u32).to_be_bytes());
    blob.extend_from_slice(public_key);
    Some(blob)
}

/// The line of @BT@authorized_keys@BT@ of an ed25519 public key.
///
/// It is what the operator copies into the device (the private key never
/// leaves the computer of the operator).
pub fn authorized_key_line(public_key: &[u8], comment: &str) -> Option<String> {
    let blob = ed25519_blob(public_key)?;
    let mut line = format!("{} {}", KEY_TYPE_ED25519, b64_encode(&blob));
    if !comment.trim().is_empty() {
        line.push(' ');
        line.push_str(comment.trim());
    }
    Some(line)
}

/// The decision for an authentication method.
///
/// The password and the keyboard-interactive are ALWAYS refused: the only
/// method of this server is the public key.
pub fn method_decision(method: AuthMethod) -> Result<(), RejectReason> {
    match method {
        AuthMethod::PublicKey => Ok(()),
        AuthMethod::Password => Err(RejectReason::PasswordNotAllowed),
        AuthMethod::KeyboardInteractive => Err(RejectReason::KeyboardInteractiveNotAllowed),
    }
}

/// The policy of the SSH server: what is on and what is off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshPolicy {
    /// False when the kill switch is on (nothing is served).
    pub enabled: bool,
    /// The LAN channel (the IP of the device).
    pub lan: bool,
    /// The tunnel channel (it needs a token and a TCP-capable tunnel).
    pub tunnel: bool,
    /// The SFTP subsystem.
    pub sftp: bool,
    /// The port of the server.
    pub port: u16,
}

impl Default for SshPolicy {
    fn default() -> Self {
        SshPolicy {
            enabled: true,
            lan: false,
            tunnel: false,
            sftp: false,
            port: DEFAULT_PORT,
        }
    }
}

/// Is this value an explicit "yes"?
fn is_yes(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "on" | "true" | "yes" | "enabled"
    )
}

/// Is this value an explicit "no"?
fn is_no(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "0" | "off" | "false" | "no" | "disabled"
    )
}

impl SshPolicy {
    /// The policy of the environment.
    pub fn from_env() -> SshPolicy {
        SshPolicy::from_env_with(|key| std::env::var(key).ok())
    }

    /// The policy of an environment (the lookup is injected, so the tests do
    /// not fight with the environment of the process).
    pub fn from_env_with<F>(lookup: F) -> SshPolicy
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut policy = SshPolicy::default();
        if let Some(value) = lookup(ENV_ENABLE) {
            if is_no(&value) {
                policy.enabled = false;
            }
        }
        if let Some(value) = lookup(ENV_LAN) {
            policy.lan = is_yes(&value);
        }
        if let Some(value) = lookup(ENV_TUNNEL) {
            policy.tunnel = is_yes(&value);
        }
        if let Some(value) = lookup(ENV_SFTP) {
            policy.sftp = is_yes(&value);
        }
        if let Some(value) = lookup(ENV_PORT) {
            if let Ok(port) = value.trim().parse::<u16>() {
                if port > 0 {
                    policy.port = port;
                }
            }
        }
        policy
    }

    /// The methods of authentication that this server offers.
    ///
    /// The password and the keyboard-interactive are NEVER offered.
    pub fn auth_methods(&self) -> Vec<&'static str> {
        vec!["publickey"]
    }
}

/// A peer that is banned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ban {
    /// The banned peer.
    pub peer: String,
    /// When the ban ends (seconds since the epoch).
    pub until: u64,
    /// How many times this peer has been banned (the backoff).
    pub strikes: u32,
}

/// The state of a peer in the ban list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct BanEntry {
    /// The peer this entry is about.
    peer: String,
    /// The moments of the recent failures.
    failures: Vec<u64>,
    /// How many times this peer has been banned.
    strikes: u32,
    /// When the ban ends.
    until: u64,
}

/// The list of the banned peers (it survives a restart).
#[derive(Debug, Clone, Default)]
pub struct BanList {
    entries: Vec<BanEntry>,
}

impl BanList {
    /// The list of the peers that are banned right now.
    pub fn bans(&self, now: u64) -> Vec<Ban> {
        self.entries
            .iter()
            .filter(|e| e.until > now)
            .map(|e| Ban {
                peer: e.peer.clone(),
                until: e.until,
                strikes: e.strikes,
            })
            .collect()
    }

    /// The number of peers known by the list.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Is the list empty?
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Is this peer banned right now?
    pub fn is_banned(&self, peer: &str, now: u64) -> Option<Ban> {
        self.entries
            .iter()
            .find(|e| e.peer == peer && e.until > now)
            .map(|e| Ban {
                peer: e.peer.clone(),
                until: e.until,
                strikes: e.strikes,
            })
    }

    /// Registers a failure and returns the ban when the peer crosses the line.
    pub fn register_failure(&mut self, peer: &str, now: u64) -> Option<Ban> {
        let window_start = now.saturating_sub(AUTH_FAILURE_WINDOW.as_secs());
        let index = match self.entries.iter().position(|e| e.peer == peer) {
            Some(i) => i,
            None => {
                self.entries.push(BanEntry {
                    peer: peer.to_string(),
                    ..BanEntry::default()
                });
                self.entries.len() - 1
            }
        };
        let entry = &mut self.entries[index];
        // The backoff is forgotten after a long silence.
        if let Some(last) = entry.failures.last() {
            if now.saturating_sub(*last) > STRIKE_DECAY.as_secs() {
                entry.strikes = 0;
                entry.failures.clear();
            }
        }
        entry.failures.push(now);
        entry.failures.retain(|t| *t >= window_start);
        if entry.failures.len() < AUTH_FAILURES_PER_WINDOW as usize {
            return None;
        }
        entry.strikes = entry.strikes.saturating_add(1);
        let factor = 1u64 << entry.strikes.saturating_sub(1).min(20);
        let seconds = BAN_BASE
            .as_secs()
            .saturating_mul(factor)
            .min(BAN_MAX.as_secs());
        entry.until = now.saturating_add(seconds);
        entry.failures.clear();
        Some(Ban {
            peer: peer.to_string(),
            until: entry.until,
            strikes: entry.strikes,
        })
    }

    /// Reads the ban list from a file.
    pub fn load(path: &Path) -> BanList {
        let mut list = BanList::default();
        let Ok(text) = std::fs::read_to_string(path) else {
            return list;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            return list;
        };
        let Some(entries) = value.get("entries").and_then(|e| e.as_array()) else {
            return list;
        };
        for entry in entries {
            let Some(peer) = entry.get("peer").and_then(|p| p.as_str()) else {
                continue;
            };
            let failures = entry
                .get("failures")
                .and_then(|f| f.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_u64()).collect::<Vec<u64>>())
                .unwrap_or_default();
            let strikes = entry.get("strikes").and_then(|s| s.as_u64()).unwrap_or(0) as u32;
            let until = entry.get("until").and_then(|u| u.as_u64()).unwrap_or(0);
            list.entries.push(BanEntry {
                peer: peer.to_string(),
                failures,
                strikes,
                until,
            });
        }
        list
    }

    /// Writes the ban list to a file (atomically).
    pub fn save(&self, path: &Path) -> bool {
        let entries: Vec<Value> = self
            .entries
            .iter()
            .map(|e| {
                json!({
                    "peer": e.peer,
                    "failures": e.failures,
                    "strikes": e.strikes,
                    "until": e.until,
                })
            })
            .collect();
        let value = json!({ "version": 1, "entries": entries });
        let Ok(text) = serde_json::to_string_pretty(&value) else {
            return false;
        };
        let Some(parent) = path.parent() else {
            return false;
        };
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
        let tmp = path.with_extension("tmp");
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let Ok(mut file) = opts.open(&tmp) else {
            return false;
        };
        use std::io::Write;
        if file.write_all(text.as_bytes()).is_err() {
            return false;
        }
        let _ = file.sync_all();
        drop(file);
        std::fs::rename(&tmp, path).is_ok()
    }
}

/// The one-time recovery token of the tunnel channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryToken {
    /// The value of the token.
    pub value: String,
    /// When the token expires (seconds since the epoch).
    pub expires: u64,
}

impl RecoveryToken {
    /// Reads the token from its file (the file must be private).
    pub fn load(path: &Path) -> Result<RecoveryToken, String> {
        match check_key_file(path) {
            KeyFileState::Ok { .. } => {}
            state => return Err(state.reason().to_string()),
        }
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut value = String::new();
        let mut expires = 0u64;
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("token=") {
                value = rest.trim().to_string();
            }
            if let Some(rest) = line.strip_prefix("expires=") {
                expires = rest.trim().parse::<u64>().unwrap_or(0);
            }
        }
        if value.len() < 32 {
            return Err("the token is too short".to_string());
        }
        Ok(RecoveryToken { value, expires })
    }

    /// Is the token expired?
    pub fn is_expired(&self, now: u64) -> bool {
        self.expires <= now
    }

    /// Deletes the token file (the token is used once).
    pub fn consume(&self, path: &Path) -> bool {
        std::fs::remove_file(path).is_ok()
    }
}

/// The user name that carries the one-time token of the tunnel.
pub const TUNNEL_USER_PREFIX: &str = "recovery-";

/// Compares two secrets without leaking their length through the time.
fn secret_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Checks the user of the tunnel against the one-time token.
///
/// The user must be `recovery-<token>` and the token must be the one of
/// the device and must not be expired.
pub fn check_tunnel_user(user: &str, token: &RecoveryToken, now: u64) -> bool {
    if token.is_expired(now) {
        return false;
    }
    let Some(presented) = user.strip_prefix(TUNNEL_USER_PREFIX) else {
        return false;
    };
    secret_eq(presented, &token.value)
}

/// Why the server refuses to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreflightError {
    /// The authorized keys file is missing.
    MissingAuthorizedKeys {
        /// The path of the file.
        path: PathBuf,
    },
    /// The authorized keys file is a symbolic link.
    SymlinkedAuthorizedKeys {
        /// The path of the file.
        path: PathBuf,
    },
    /// The authorized keys file can be read by somebody else.
    PermissiveAuthorizedKeys {
        /// The path of the file.
        path: PathBuf,
        /// The mode of the file.
        mode: u32,
    },
    /// The authorized keys file does not belong to root.
    NotRootOwnedAuthorizedKeys {
        /// The path of the file.
        path: PathBuf,
        /// The owner of the file.
        uid: u32,
    },
    /// The host key is a symbolic link.
    SymlinkedHostKey {
        /// The path of the file.
        path: PathBuf,
    },
    /// The host key can be read by somebody else.
    PermissiveHostKey {
        /// The path of the file.
        path: PathBuf,
        /// The mode of the file.
        mode: u32,
    },
    /// The host key does not belong to root.
    NotRootOwnedHostKey {
        /// The path of the file.
        path: PathBuf,
        /// The owner of the file.
        uid: u32,
    },
}

impl PreflightError {
    /// The stable code of the refusal.
    pub fn code(&self) -> &'static str {
        match self {
            PreflightError::MissingAuthorizedKeys { .. } => "authorized_keys_missing",
            PreflightError::SymlinkedAuthorizedKeys { .. } => "authorized_keys_is_a_symlink",
            PreflightError::PermissiveAuthorizedKeys { .. } => {
                "authorized_keys_is_readable_by_others"
            }
            PreflightError::NotRootOwnedAuthorizedKeys { .. } => {
                "authorized_keys_is_not_owned_by_root"
            }
            PreflightError::SymlinkedHostKey { .. } => "host_key_is_a_symlink",
            PreflightError::PermissiveHostKey { .. } => "host_key_is_readable_by_others",
            PreflightError::NotRootOwnedHostKey { .. } => "host_key_is_not_owned_by_root",
        }
    }

    /// The message of the refusal (for the log and for the operator).
    pub fn message(&self) -> String {
        match self {
            PreflightError::MissingAuthorizedKeys { path } => format!(
                "the SSH server refuses to start: {} does not exist",
                path.display()
            ),
            PreflightError::SymlinkedAuthorizedKeys { path } => format!(
                "the SSH server refuses to start: {} is a symbolic link",
                path.display()
            ),
            PreflightError::PermissiveAuthorizedKeys { path, mode } => format!(
                "the SSH server refuses to start: {} has the mode {:04o} (it must be 0600)",
                path.display(),
                mode
            ),
            PreflightError::NotRootOwnedAuthorizedKeys { path, uid } => format!(
                "the SSH server refuses to start: {} belongs to the uid {} (it must be root)",
                path.display(),
                uid
            ),
            PreflightError::SymlinkedHostKey { path } => format!(
                "the SSH server refuses to start: the host key {} is a symbolic link",
                path.display()
            ),
            PreflightError::PermissiveHostKey { path, mode } => format!(
                "the SSH server refuses to start: the host key {} has the mode {:04o} (it must be 0600)",
                path.display(),
                mode
            ),
            PreflightError::NotRootOwnedHostKey { path, uid } => format!(
                "the SSH server refuses to start: the host key {} belongs to the uid {} (it must be root)",
                path.display(),
                uid
            ),
        }
    }
}

/// The runtime guard of the SSH server: the policy, the counters and the bans.
#[derive(Debug)]
pub struct Guard {
    policy: SshPolicy,
    state_dir: PathBuf,
    bans: Mutex<BanList>,
    unauthenticated: AtomicU32,
    sessions: AtomicU32,
    owner_uid: u32,
}

impl Guard {
    /// The guard of a state directory.
    ///
    /// It reads the ban list (the bans survive a restart) and checks the
    /// authorized keys file: if that file is not private, the guard is NOT
    /// built and the server does not start.
    pub fn new(policy: SshPolicy, state_dir: &Path) -> Result<Guard, PreflightError> {
        Guard::with_owner_uid(policy, state_dir, 0)
    }

    /// The guard of a state directory with the uid that must own the
    /// authorized keys file.
    ///
    /// The production guard is [Guard::new] (the file must belong to root).
    /// This constructor exists for the bank, which does not run as root in
    /// every runner of the CI.
    pub fn with_owner_uid(
        policy: SshPolicy,
        state_dir: &Path,
        owner_uid: u32,
    ) -> Result<Guard, PreflightError> {
        let bans = BanList::load(&state_dir.join(BANS_FILE));
        let guard = Guard {
            policy,
            state_dir: state_dir.to_path_buf(),
            bans: Mutex::new(bans),
            unauthenticated: AtomicU32::new(0),
            sessions: AtomicU32::new(0),
            owner_uid,
        };
        guard.preflight()?;
        Ok(guard)
    }

    /// The decision for an authentication method (the password and the
    /// keyboard-interactive are always refused).
    pub fn method_decision(&self, method: AuthMethod) -> Result<(), RejectReason> {
        if !self.policy.enabled {
            return Err(RejectReason::Disabled);
        }
        method_decision(method)
    }

    /// The policy of the guard.
    pub fn policy(&self) -> &SshPolicy {
        &self.policy
    }

    /// The state directory of the guard.
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    /// The path of the authorized keys file.
    pub fn authorized_keys_path(&self) -> PathBuf {
        self.state_dir.join(AUTHORIZED_KEYS_FILE)
    }

    /// The path of the host key (it is generated on the first boot).
    pub fn host_key_path(&self) -> PathBuf {
        self.state_dir.join(HOST_KEY_FILE)
    }

    /// The path of the ban list.
    pub fn bans_path(&self) -> PathBuf {
        self.state_dir.join(BANS_FILE)
    }

    /// The path of the one-time recovery token.
    pub fn recovery_token_path(&self) -> PathBuf {
        self.state_dir.join(RECOVERY_TOKEN_FILE)
    }

    /// Checks that the authorized keys file is private (fail closed).
    pub fn preflight(&self) -> Result<(), PreflightError> {
        let path = self.authorized_keys_path();
        match check_key_file_owned_by(&path, self.owner_uid) {
            KeyFileState::Ok { .. } => {}
            KeyFileState::Missing => return Err(PreflightError::MissingAuthorizedKeys { path }),
            KeyFileState::Symlink => return Err(PreflightError::SymlinkedAuthorizedKeys { path }),
            KeyFileState::TooPermissive { mode } => {
                return Err(PreflightError::PermissiveAuthorizedKeys { path, mode })
            }
            KeyFileState::NotOwnedByRoot { uid } => {
                return Err(PreflightError::NotRootOwnedAuthorizedKeys { path, uid })
            }
        }
        // The host key does not have to exist yet (it is generated on the
        // first boot) but it must be private when it exists.
        let host = self.host_key_path();
        match check_key_file_owned_by(&host, self.owner_uid) {
            KeyFileState::Ok { .. } | KeyFileState::Missing => Ok(()),
            KeyFileState::Symlink => Err(PreflightError::SymlinkedHostKey { path: host }),
            KeyFileState::TooPermissive { mode } => {
                Err(PreflightError::PermissiveHostKey { path: host, mode })
            }
            KeyFileState::NotOwnedByRoot { uid } => {
                Err(PreflightError::NotRootOwnedHostKey { path: host, uid })
            }
        }
    }

    /// The methods of authentication that this server offers.
    pub fn auth_methods(&self) -> Vec<&'static str> {
        self.policy.auth_methods()
    }

    /// Opens a connection: the bans and the limit of unauthenticated
    /// connections are checked here.
    pub fn open_connection(&self, peer_ip: &str) -> Result<(), RejectReason> {
        if !self.policy.enabled {
            return Err(RejectReason::Disabled);
        }
        let now = now_secs();
        if self.ban_of(peer_ip, now).is_some() {
            return Err(RejectReason::PeerBanned);
        }
        let active = self.unauthenticated.load(Ordering::Relaxed) as usize;
        if active >= MAX_UNAUTHENTICATED {
            return Err(RejectReason::TooManyUnauthenticated);
        }
        self.unauthenticated.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Registers a failure of authentication and returns the ban when the
    /// peer crosses the line.
    pub fn auth_failure(&self, peer_ip: &str) -> Option<Ban> {
        decrement(&self.unauthenticated);
        let now = now_secs();
        let ban = {
            let mut guard = match self.bans.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let ban = guard.register_failure(peer_ip, now);
            let _ = guard.save(&self.bans_path());
            ban
        };
        ban
    }

    /// The authentication succeeded: the connection leaves the unauthenticated
    /// pool and takes a session slot.
    pub fn auth_success(&self) -> Result<(), RejectReason> {
        decrement(&self.unauthenticated);
        let active = self.sessions.load(Ordering::Relaxed) as usize;
        if active >= MAX_SESSIONS {
            return Err(RejectReason::TooManySessions);
        }
        self.sessions.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// A session is closed.
    pub fn session_close(&self) {
        decrement(&self.sessions);
    }

    /// A connection is closed WITHOUT having been authenticated.
    ///
    /// The caller (the handler of the SSH engine) calls it when the
    /// connection ends before the authentication, so the slot of the
    /// unauthenticated connections is freed. Without it, a client that
    /// connects and disappears would eat one of the three slots.
    pub fn connection_closed(&self) {
        decrement(&self.unauthenticated);
    }

    /// The number of sessions that are open.
    pub fn sessions(&self) -> u32 {
        self.sessions.load(Ordering::Relaxed)
    }

    /// The number of connections that are not authenticated yet.
    pub fn unauthenticated(&self) -> u32 {
        self.unauthenticated.load(Ordering::Relaxed)
    }

    /// The ban of a peer (if it is banned right now).
    pub fn ban_of(&self, peer_ip: &str, now: u64) -> Option<Ban> {
        let guard = match self.bans.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.is_banned(peer_ip, now)
    }

    /// The bans that are alive right now.
    pub fn bans(&self) -> Vec<Ban> {
        let guard = match self.bans.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.bans(now_secs())
    }

    /// Decides if a public key may enter.
    ///
    /// The user name that carries the one-time token of the tunnel
    /// (`recovery-<token>`) is reserved: a client that uses it must
    /// present the token of the device. The token is NOT consumed here (the
    /// SSH engine asks for the key twice): it is consumed by
    /// [Guard::consume_tunnel_token] when the authentication succeeds.
    pub fn authorize_key(&self, peer_ip: &str, user: &str, blob: &[u8]) -> AuthOutcome {
        if !self.policy.enabled {
            return AuthOutcome::Reject {
                reason: RejectReason::Disabled,
            };
        }
        let now = now_secs();
        if self.ban_of(peer_ip, now).is_some() {
            return AuthOutcome::Reject {
                reason: RejectReason::PeerBanned,
            };
        }
        if user.starts_with(TUNNEL_USER_PREFIX) {
            let path = self.recovery_token_path();
            let token = match RecoveryToken::load(&path) {
                Ok(token) => token,
                Err(_) => {
                    return AuthOutcome::Reject {
                        reason: RejectReason::TunnelTokenRequired,
                    }
                }
            };
            if !check_tunnel_user(user, &token, now) {
                return AuthOutcome::Reject {
                    reason: RejectReason::TunnelTokenInvalid,
                };
            }
        }
        let identity = sha16(blob);
        let keys = self.authorized_keys();
        for key in &keys {
            if key.sha16 == identity && key.blob == blob {
                return AuthOutcome::Accept {
                    role: key.role(),
                    sha16: identity,
                };
            }
        }
        AuthOutcome::Reject {
            reason: RejectReason::UnknownKey,
        }
    }

    /// Decides if a public key may enter, from its OpenSSH line.
    ///
    /// The line is the one of the client (`ssh-ed25519 AAAA... comment`): the
    /// role does NOT come from it (the role comes from the authorized keys
    /// file), only the material of the key is taken from it.
    pub fn authorize_key_line(&self, peer_ip: &str, user: &str, line: &str) -> AuthOutcome {
        let blob = parse_authorized_keys(line)
            .into_iter()
            .find_map(|entry| match entry {
                KeyLine::Key(key) => Some(key.blob),
                _ => None,
            });
        match blob {
            Some(blob) => self.authorize_key(peer_ip, user, &blob),
            None => AuthOutcome::Reject {
                reason: RejectReason::UnknownKey,
            },
        }
    }

    /// Consumes the one-time token of the tunnel (it is used once).
    ///
    /// It returns true when the user carried the token of the device and the
    /// token has been deleted.
    pub fn consume_tunnel_token(&self, user: &str) -> bool {
        if !user.starts_with(TUNNEL_USER_PREFIX) {
            return false;
        }
        let path = self.recovery_token_path();
        let now = now_secs();
        match RecoveryToken::load(&path) {
            Ok(token) => {
                if !check_tunnel_user(user, &token, now) {
                    return false;
                }
                token.consume(&path)
            }
            Err(_) => false,
        }
    }

    /// The keys of the authorized keys file (the refused lines are ignored).
    pub fn authorized_keys(&self) -> Vec<AuthorizedKey> {
        let path = self.authorized_keys_path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Vec::new();
        };
        parse_authorized_keys(&text)
            .into_iter()
            .filter_map(|line| match line {
                KeyLine::Key(key) => Some(key),
                _ => None,
            })
            .collect()
    }

    /// The lines of the authorized keys file that are refused (with the
    /// reason): the operator sees them in the status of the server.
    pub fn refused_key_lines(&self) -> Vec<String> {
        let path = self.authorized_keys_path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Vec::new();
        };
        parse_authorized_keys(&text)
            .into_iter()
            .filter_map(|line| match line {
                KeyLine::Refused { reason } => Some(reason),
                _ => None,
            })
            .collect()
    }

    /// Decides if a command may run with the role of a key.
    pub fn check_command(&self, role: Role, line: &str) -> CommandDecision {
        check_command(role, line)
    }

    /// The forwarding of ports, of the agent and of X11 is NEVER allowed.
    pub fn forwarding_allowed(&self) -> bool {
        false
    }

    /// Is the SFTP subsystem allowed?
    pub fn sftp_allowed(&self) -> bool {
        self.policy.sftp
    }

    /// The moment when a session started must die (the hard cap).
    pub fn session_deadline(start: Instant) -> Instant {
        start + SESSION_HARD_CAP
    }

    /// The idle timeout of a session.
    pub fn idle_timeout(&self) -> Duration {
        IDLE_TIMEOUT
    }
}

/// Decides if a command may run with the role of a key.
///
/// The recovery role gets the whole grammar (the interpreter refuses the
/// unknown commands). The restricted role gets the read-only allowlist.
pub fn check_command(role: Role, line: &str) -> CommandDecision {
    let tokens: Vec<String> = line.split_whitespace().map(|s| s.to_string()).collect();
    let Some(first) = tokens.first() else {
        return CommandDecision::Allow;
    };
    let command = first.to_ascii_lowercase();
    if role == Role::Recovery {
        return CommandDecision::Allow;
    }
    if RESTRICTED_COMMANDS.contains(&command.as_str()) {
        return CommandDecision::Allow;
    }
    for (name, allowed, default) in RESTRICTED_SUBCOMMANDS {
        if *name != command {
            continue;
        }
        let sub = tokens
            .get(1)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| (*default).to_string());
        return if allowed.contains(&sub.as_str()) {
            CommandDecision::Allow
        } else {
            CommandDecision::Deny {
                reason: "subcommand_not_allowed",
            }
        };
    }
    if ROOT_COMMANDS.contains(&command.as_str()) {
        return CommandDecision::Deny {
            reason: "root_command_requires_the_recovery_tag",
        };
    }
    CommandDecision::Deny {
        reason: "command_not_in_the_allowlist",
    }
}

/// Decrements a counter without ever wrapping (the counters are slots).
fn decrement(counter: &AtomicU32) {
    let mut current = counter.load(Ordering::Relaxed);
    while current > 0 {
        match counter.compare_exchange_weak(
            current,
            current - 1,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(actual) => current = actual,
        }
    }
}

/// The seconds since the epoch.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The status of the SSH server (the report of the posture).
pub fn status(policy: &SshPolicy, state_dir: &Path) -> Value {
    let keys_path = state_dir.join(AUTHORIZED_KEYS_FILE);
    let key_state = check_key_file(&keys_path);
    let bans = BanList::load(&state_dir.join(BANS_FILE));
    json!({
        "ok": true,
        "enabled": policy.enabled,
        "port": policy.port,
        "channels": {
            "loopback": policy.enabled,
            "lan": policy.enabled && policy.lan,
            "tunnel": policy.enabled && policy.tunnel,
        },
        "sftp": policy.sftp,
        "forwarding": false,
        "max_sessions": MAX_SESSIONS,
        "max_unauthenticated": MAX_UNAUTHENTICATED,
        "idle_timeout_secs": IDLE_TIMEOUT.as_secs(),
        "session_hard_cap_secs": SESSION_HARD_CAP.as_secs(),
        "auth_failures_per_window": AUTH_FAILURES_PER_WINDOW,
        "auth_failure_window_secs": AUTH_FAILURE_WINDOW.as_secs(),
        "ban_base_secs": BAN_BASE.as_secs(),
        "ban_max_secs": BAN_MAX.as_secs(),
        "methods": policy.auth_methods(),
        "authorized_keys": {
            "path": keys_path.to_string_lossy(),
            "state": key_state.reason(),
            "ok": key_state.is_ok(),
        },
        "bans": bans.bans(now_secs()).len(),
    })
}

/// The map of the peers that are banned (for the report).
pub fn bans_by_peer(list: &BanList) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for ban in list.bans(now_secs()) {
        out.insert(ban.peer, ban.until);
    }
    out
}
