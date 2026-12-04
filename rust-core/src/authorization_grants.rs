//! Capability grants: what each tool may do, on which paths, and with which
//! confirmation.
//!
//! The daemon offers many tools (reading files, writing, running commands,
//! touching accounts) and each one needs a different permission with a
//! different scope: "read only the .rs files of the project", "write in /tmp",
//! "never touch the credentials folder". This module is the permission model:
//!
//! - A CAPABILITY (read, write, cleanup...) says WHAT is allowed.
//! - A SCOPE (root + pattern) says WHERE it is allowed.
//! - A GRANT ties the three together (tool + capability + scope) and can be
//!   revoked.
//! - The capabilities that MODIFY things (write, cleanup, insert) require a
//!   CONFIRMATION: a single-use token that expires after 10 minutes and that is
//!   bound to the tool, the capability and the exact path. Without that token
//!   the operation does not go through.
//!
//! The scope is checked against the pattern (wildcards with "**" and "*") and
//! the path has to be inside the root: the containment check is done by the
//! "path_jail" module, the containment primitive of this repo.
//!
//! Provenance of the idea: Caffrey-Li/ankou-app, file "crates/core/src/guard.rs"
//! (symbols "Capability", "Grant", "PathScope", "ConfirmToken"). Apache-2.0, so
//! there is a copyright grant: this piece is an ADAPTED COPY with attribution in
//! the daemon license notice (pattern "docs/ACP_VENDOR_LICENSE.md"). The
//! adaptation to the daemon: the names are in English, the clock is injectable
//! (to test the expiry without waiting), the token is generated without external
//! dependencies and the API does not depend on any serialization framework.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::path_jail;

/// How long a confirmation lives before it expires.
pub const CONFIRMATION_TTL: Duration = Duration::from_secs(10 * 60);

/// Capability that can be granted to a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    /// Query the usage and the quotas of a tool.
    Usage,
    /// Read the conversation history.
    Conversation,
    /// Link an external account.
    AccountLink,
    /// Create a new conversation.
    CreateConversation,
    /// Insert content into a conversation.
    InsertContent,
    /// Touch a protected location (credentials, sensitive configuration).
    ProtectedLocation,
    /// Free disk space.
    Cleanup,
    /// Walk the disk to see the usage.
    DiskUsageScan,
}

impl Capability {
    /// Whether the capability MODIFIES something and therefore needs a prior
    /// confirmation.
    pub fn is_write(self) -> bool {
        matches!(
            self,
            Self::CreateConversation | Self::InsertContent | Self::Cleanup
        )
    }

    /// Stable name of the capability, for the registry and for the reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Usage => "usage",
            Self::Conversation => "conversation",
            Self::AccountLink => "account_link",
            Self::CreateConversation => "create_conversation",
            Self::InsertContent => "insert_content",
            Self::ProtectedLocation => "protected_location",
            Self::Cleanup => "cleanup",
            Self::DiskUsageScan => "disk_usage_scan",
        }
    }
}

/// Where the capability is allowed: a root and a pattern of relative paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathScope {
    /// Root directory of the scope. It has to exist.
    pub root: PathBuf,
    /// Pattern of the relative paths inside the root ("**/*.rs", "notes/*.txt").
    pub pattern: String,
}

/// A concrete permission: tool, capability and scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// Number of the permission, unique inside the registry.
    pub id: u64,
    /// Tool it is granted to.
    pub tool: String,
    /// Capability that is granted.
    pub capability: Capability,
    /// Where it is allowed.
    pub scope: PathScope,
}

/// Why a permission request is rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrantError {
    /// The root of the scope does not exist or is not a directory.
    InvalidRoot(String),
    /// The path pattern is empty.
    EmptyPattern,
    /// There is no permission for that tool and that capability.
    NotGranted {
        tool: String,
        capability: Capability,
    },
    /// The path is outside the root of the permission.
    PathOutsideScope,
    /// The path is inside the root but does not match the pattern.
    PatternMismatch,
    /// The confirmation does not exist or is not valid.
    InvalidConfirmation,
    /// The confirmation was already used.
    ConfirmationAlreadyUsed,
    /// The confirmation expired.
    ConfirmationExpired,
    /// The confirmation belongs to another tool, capability or path.
    ConfirmationMismatch,
    /// A confirmation was asked for a capability that does not modify anything.
    NotAWriteCapability,
}

impl std::fmt::Display for GrantError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRoot(reason) => write!(f, "the scope root is not valid: {reason}"),
            Self::EmptyPattern => write!(f, "the path pattern is empty"),
            Self::NotGranted { tool, capability } => {
                write!(f, "the tool '{tool}' has no permission for '{}'", capability.as_str())
            }
            Self::PathOutsideScope => write!(f, "the path is outside the scope"),
            Self::PatternMismatch => write!(f, "the path does not match the permission pattern"),
            Self::InvalidConfirmation => {
                write!(f, "the confirmation does not exist or is not valid")
            }
            Self::ConfirmationAlreadyUsed => write!(f, "the confirmation was already used"),
            Self::ConfirmationExpired => write!(f, "the confirmation expired"),
            Self::ConfirmationMismatch => {
                write!(f, "the confirmation is not for this operation")
            }
            Self::NotAWriteCapability => {
                write!(f, "this capability changes nothing, it does not ask for confirmation")
            }
        }
    }
}

impl std::error::Error for GrantError {}

/// Injectable clock, to test the expiry without waiting ten minutes.
pub trait Clock: Send + Sync {
    /// Current instant.
    fn now(&self) -> SystemTime;
}

/// The system clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// Confirmation token: 16 bytes, in hexadecimal.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfirmationToken {
    id: [u8; 16],
}

impl ConfirmationToken {
    /// The token in hexadecimal, which is what the user sees.
    pub fn to_hex(&self) -> String {
        self.id.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Reads a token from its hexadecimal form.
    pub fn from_hex(text: &str) -> Option<Self> {
        if text.len() != 32 {
            return None;
        }
        let mut id = [0u8; 16];
        for (index, byte) in id.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
        }
        Some(Self { id })
    }
}

impl std::fmt::Debug for ConfirmationToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConfirmationToken(..)")
    }
}

/// Constant time comparison: it does not leak how many bytes matched.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut difference = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        difference |= x ^ y;
    }
    difference == 0
}

/// Random bytes for the token, without depending on any library.
///
/// It relies on the randomness of the "RandomState" keys, which the operating
/// system seeds on every call.
fn random_bytes() -> [u8; 16] {
    let mut out = [0u8; 16];
    let timestamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    for block in 0..2usize {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(timestamp);
        hasher.write_u64(std::process::id() as u64);
        hasher.write_usize(block);
        let value = hasher.finish();
        out[block * 8..(block + 1) * 8].copy_from_slice(&value.to_le_bytes());
    }
    out
}

/// Compares one pattern segment with a file name.
///
/// It accepts "*" as a wildcard inside the segment (it never crosses a slash).
fn segment_matches(pattern: &str, text: &str) -> bool {
    if !pattern.contains('*') {
        return pattern == text;
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let last = parts.len() - 1;
    let mut rest = text;
    for (index, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if index == 0 {
            if !rest.starts_with(part) {
                return false;
            }
            rest = &rest[part.len()..];
        } else if index == last {
            if !rest.ends_with(part) {
                return false;
            }
            rest = "";
        } else {
            match rest.find(part) {
                Some(position) => rest = &rest[position + part.len()..],
                None => return false,
            }
        }
    }
    true
}

/// Compares the list of pattern segments with the parts of the path.
fn segments_match(pattern: &[&str], parts: &[String]) -> bool {
    if pattern.is_empty() {
        return parts.is_empty();
    }
    if pattern[0] == "**" {
        if segments_match(&pattern[1..], parts) {
            return true;
        }
        for index in 0..parts.len() {
            if segments_match(&pattern[1..], &parts[index + 1..]) {
                return true;
            }
        }
        return false;
    }
    if parts.is_empty() {
        return false;
    }
    segment_matches(pattern[0], &parts[0]) && segments_match(&pattern[1..], &parts[1..])
}

/// Whether a relative path fits the pattern of the scope.
pub fn pattern_matches(pattern: &str, relative_path: &Path) -> bool {
    let segments: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return false;
    }
    let parts: Vec<String> = relative_path
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    segments_match(&segments, &parts)
}

/// Registry of permissions and confirmations.
pub struct GrantRegistry {
    clock: Arc<dyn Clock>,
    next_id: u64,
    grants: Vec<Grant>,
    confirmations: Vec<Confirmation>,
}

/// A confirmation that was issued, with its expiry and its state.
struct Confirmation {
    token: ConfirmationToken,
    tool: String,
    capability: Capability,
    path: PathBuf,
    issued_at: SystemTime,
    used: bool,
}

impl GrantRegistry {
    /// Registry with the system clock.
    pub fn new() -> Self {
        Self::with_clock(Arc::new(SystemClock))
    }

    /// Registry with an injected clock (for the tests).
    pub fn with_clock(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            next_id: 0,
            grants: Vec::new(),
            confirmations: Vec::new(),
        }
    }

    /// Grants a permission and returns its number.
    ///
    /// If an identical permission already exists (same tool, same capability,
    /// same root and same pattern) it returns the number of the existing one
    /// instead of duplicating it.
    pub fn grant(
        &mut self,
        tool: &str,
        capability: Capability,
        scope: PathScope,
    ) -> Result<u64, GrantError> {
        let pattern = scope.pattern.trim();
        if pattern.is_empty() {
            return Err(GrantError::EmptyPattern);
        }
        let root = path_jail::canonical_root(&scope.root)
            .map_err(|error| GrantError::InvalidRoot(format!("{}", error)))?;
        if let Some(existing) = self.grants.iter().find(|grant| {
            grant.tool == tool
                && grant.capability == capability
                && grant.scope.root == root
                && grant.scope.pattern == pattern
        }) {
            return Ok(existing.id);
        }
        self.next_id += 1;
        let id = self.next_id;
        self.grants.push(Grant {
            id,
            tool: tool.to_string(),
            capability,
            scope: PathScope {
                root,
                pattern: pattern.to_string(),
            },
        });
        Ok(id)
    }

    /// Revokes a permission. Returns whether it was there.
    pub fn revoke(&mut self, id: u64) -> bool {
        let before = self.grants.len();
        self.grants.retain(|grant| grant.id != id);
        before != self.grants.len()
    }

    /// All the live permissions.
    pub fn grants(&self) -> Vec<Grant> {
        self.grants.clone()
    }

    /// The live permissions of one tool.
    pub fn grants_for(&self, tool: &str) -> Vec<Grant> {
        self.grants
            .iter()
            .filter(|grant| grant.tool == tool)
            .cloned()
            .collect()
    }

    /// Whether the tool can do the operation on that path.
    ///
    /// The path has to be inside the root of the permission and fit its
    /// pattern. It returns the concrete permission that allows it.
    pub fn allows(
        &self,
        tool: &str,
        capability: Capability,
        path: &Path,
    ) -> Result<Grant, GrantError> {
        let candidates: Vec<&Grant> = self
            .grants
            .iter()
            .filter(|grant| grant.tool == tool && grant.capability == capability)
            .collect();
        if candidates.is_empty() {
            return Err(GrantError::NotGranted {
                tool: tool.to_string(),
                capability,
            });
        }
        let mut inside_scope = false;
        for grant in candidates {
            let root = &grant.scope.root;
            let joined = if path.is_absolute() {
                path.to_path_buf()
            } else {
                root.join(path)
            };
            let clean = match path_jail::lexical_clean(&joined) {
                Ok(clean) => clean,
                Err(_) => continue,
            };
            if !clean.starts_with(root) {
                continue;
            }
            inside_scope = true;
            let relative = clean.strip_prefix(root).unwrap_or(&clean);
            if pattern_matches(&grant.scope.pattern, relative) {
                return Ok(grant.clone());
            }
        }
        if inside_scope {
            Err(GrantError::PatternMismatch)
        } else {
            Err(GrantError::PathOutsideScope)
        }
    }

    /// Issues a confirmation for an operation that modifies something.
    ///
    /// The token is bound to the tool, the capability and the path, it expires
    /// after ten minutes and it works only once.
    pub fn request_confirmation(
        &mut self,
        tool: &str,
        capability: Capability,
        path: &Path,
    ) -> Result<ConfirmationToken, GrantError> {
        if !capability.is_write() {
            return Err(GrantError::NotAWriteCapability);
        }
        let token = ConfirmationToken {
            id: random_bytes(),
        };
        self.confirmations.push(Confirmation {
            token: token.clone(),
            tool: tool.to_string(),
            capability,
            path: path.to_path_buf(),
            issued_at: self.clock.now(),
            used: false,
        });
        Ok(token)
    }

    /// Consumes a confirmation and says whether it is valid for that operation.
    pub fn consume_confirmation(
        &mut self,
        token: &ConfirmationToken,
        tool: &str,
        capability: Capability,
        path: &Path,
    ) -> Result<(), GrantError> {
        let now = self.clock.now();
        let found = self
            .confirmations
            .iter()
            .position(|confirmation| constant_time_eq(&confirmation.token.id, &token.id));
        let Some(index) = found else {
            return Err(GrantError::InvalidConfirmation);
        };
        if self.confirmations[index].used {
            return Err(GrantError::ConfirmationAlreadyUsed);
        }
        let confirmation = &self.confirmations[index];
        if now
            .duration_since(confirmation.issued_at)
            .map(|elapsed| elapsed >= CONFIRMATION_TTL)
            .unwrap_or(false)
        {
            return Err(GrantError::ConfirmationExpired);
        }
        if confirmation.tool != tool
            || confirmation.capability != capability
            || confirmation.path != path
        {
            return Err(GrantError::ConfirmationMismatch);
        }
        self.confirmations[index].used = true;
        Ok(())
    }

    /// Number of issued confirmations that are still unused.
    pub fn live_confirmations(&self) -> usize {
        self.confirmations
            .iter()
            .filter(|confirmation| !confirmation.used)
            .count()
    }
}

impl Default for GrantRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    /// Clock that can be moved by hand.
    struct FakeClock {
        instant: Mutex<SystemTime>,
    }

    impl Clock for FakeClock {
        fn now(&self) -> SystemTime {
            *self.instant.lock().expect("clock")
        }
    }

    fn scenario() -> (PathBuf, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let base = std::env::temp_dir().join(format!(
            "md-authorization-grants-{}-{}-{}",
            std::process::id(),
            nanos,
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let root = base.join("root");
        std::fs::create_dir_all(root.join("notes")).expect("root");
        std::fs::write(root.join("note.txt"), "ok").expect("note");
        std::fs::write(root.join("notes/guide.md"), "ok").expect("guide");
        (base, root)
    }

    fn scope(root: &Path, pattern: &str) -> PathScope {
        PathScope {
            root: root.to_path_buf(),
            pattern: pattern.to_string(),
        }
    }

    #[test]
    fn a_grant_allows_inside_the_scope() {
        let (base, root) = scenario();
        let mut registry = GrantRegistry::new();
        registry
            .grant(
                "reader",
                Capability::Conversation,
                scope(&root, "**/*.txt"),
            )
            .expect("grants");
        let allowed = registry
            .allows("reader", Capability::Conversation, Path::new("note.txt"))
            .expect("allows");
        assert_eq!(allowed.capability, Capability::Conversation);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn the_pattern_decides_not_only_the_root() {
        let (base, root) = scenario();
        let mut registry = GrantRegistry::new();
        registry
            .grant(
                "reader",
                Capability::Conversation,
                scope(&root, "**/*.txt"),
            )
            .expect("grants");
        assert_eq!(
            registry.allows(
                "reader",
                Capability::Conversation,
                Path::new("notes/guide.md")
            ),
            Err(GrantError::PatternMismatch)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn outside_the_root_fails_even_with_a_wide_pattern() {
        let (base, root) = scenario();
        let mut registry = GrantRegistry::new();
        registry
            .grant("reader", Capability::Conversation, scope(&root, "**/*"))
            .expect("grants");
        assert_eq!(
            registry.allows(
                "reader",
                Capability::Conversation,
                Path::new("../outside.txt")
            ),
            Err(GrantError::PathOutsideScope)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn without_a_grant_it_fails_and_so_does_another_tool() {
        let (base, root) = scenario();
        let mut registry = GrantRegistry::new();
        registry
            .grant("reader", Capability::Conversation, scope(&root, "**/*"))
            .expect("grants");
        assert_eq!(
            registry.allows("other", Capability::Conversation, Path::new("note.txt")),
            Err(GrantError::NotGranted {
                tool: "other".to_string(),
                capability: Capability::Conversation
            })
        );
        assert_eq!(
            registry.allows("reader", Capability::Cleanup, Path::new("note.txt")),
            Err(GrantError::NotGranted {
                tool: "reader".to_string(),
                capability: Capability::Cleanup
            })
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn revoking_takes_the_grant_away() {
        let (base, root) = scenario();
        let mut registry = GrantRegistry::new();
        let id = registry
            .grant("reader", Capability::Conversation, scope(&root, "**/*"))
            .expect("grants");
        assert!(registry.revoke(id));
        assert!(!registry.revoke(id));
        assert!(registry
            .allows("reader", Capability::Conversation, Path::new("note.txt"))
            .is_err());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn an_identical_grant_is_not_duplicated() {
        let (base, root) = scenario();
        let mut registry = GrantRegistry::new();
        let first = registry
            .grant("reader", Capability::Conversation, scope(&root, "**/*"))
            .expect("grants");
        let second = registry
            .grant("reader", Capability::Conversation, scope(&root, "**/*"))
            .expect("grants");
        assert_eq!(first, second);
        assert_eq!(registry.grants().len(), 1);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn writing_requires_confirmation_and_the_token_works_once() {
        let (base, root) = scenario();
        let mut registry = GrantRegistry::new();
        registry
            .grant("writer", Capability::Cleanup, scope(&root, "**/*"))
            .expect("grants");
        let token = registry
            .request_confirmation("writer", Capability::Cleanup, Path::new("note.txt"))
            .expect("confirmation");
        assert!(registry
            .consume_confirmation(
                &token,
                "writer",
                Capability::Cleanup,
                Path::new("note.txt")
            )
            .is_ok());
        assert_eq!(
            registry.consume_confirmation(
                &token,
                "writer",
                Capability::Cleanup,
                Path::new("note.txt")
            ),
            Err(GrantError::ConfirmationAlreadyUsed)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn the_token_does_not_work_for_another_operation() {
        let (base, root) = scenario();
        let mut registry = GrantRegistry::new();
        let token = registry
            .request_confirmation("writer", Capability::Cleanup, Path::new("note.txt"))
            .expect("confirmation");
        assert_eq!(
            registry.consume_confirmation(
                &token,
                "writer",
                Capability::Cleanup,
                Path::new("notes/guide.md")
            ),
            Err(GrantError::ConfirmationMismatch)
        );
        assert_eq!(
            registry.consume_confirmation(
                &token,
                "other",
                Capability::Cleanup,
                Path::new("note.txt")
            ),
            Err(GrantError::ConfirmationMismatch)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn the_token_expires() {
        let (base, root) = scenario();
        let clock = Arc::new(FakeClock {
            instant: Mutex::new(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000)),
        });
        let mut registry = GrantRegistry::with_clock(clock.clone());
        let token = registry
            .request_confirmation("writer", Capability::Cleanup, Path::new("note.txt"))
            .expect("confirmation");
        *clock.instant.lock().expect("clock") += CONFIRMATION_TTL + Duration::from_secs(1);
        assert_eq!(
            registry.consume_confirmation(
                &token,
                "writer",
                Capability::Cleanup,
                Path::new("note.txt")
            ),
            Err(GrantError::ConfirmationExpired)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_read_capability_does_not_ask_for_confirmation() {
        let (base, _root) = scenario();
        let mut registry = GrantRegistry::new();
        assert_eq!(
            registry.request_confirmation(
                "reader",
                Capability::Conversation,
                Path::new("note.txt")
            ),
            Err(GrantError::NotAWriteCapability)
        );
        assert!(!Capability::Conversation.is_write());
        assert!(Capability::Cleanup.is_write());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn the_token_round_trips_in_hex() {
        let token = ConfirmationToken {
            id: random_bytes(),
        };
        let hex = token.to_hex();
        assert_eq!(hex.len(), 32);
        let read = ConfirmationToken::from_hex(&hex).expect("reads");
        assert_eq!(read, token);
        assert!(ConfirmationToken::from_hex("short").is_none());
    }

    #[test]
    fn a_root_that_does_not_exist_cannot_be_granted() {
        let mut registry = GrantRegistry::new();
        assert!(matches!(
            registry.grant(
                "reader",
                Capability::Conversation,
                scope(Path::new("/no/exists/this/directory"), "**/*")
            ),
            Err(GrantError::InvalidRoot(_))
        ));
    }
}
