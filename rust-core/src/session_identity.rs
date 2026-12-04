//! Session identity rewrite that refuses to corrupt the transcript.
//!
//! WHY THIS MODULE EXISTS:
//!
//! When a session has to be "cloned" (to compare two branches of a
//! conversation, to run an experiment, to take a snapshot) the session
//! identifier has to change everywhere. It is tempting to do a plain
//! text substitution: look for the old identifier and replace it. That is
//! **wrong**, and the failure is silent.
//!
//! THE IDEA THAT FIXES IT: CHANGE ONLY WHERE IT BELONGS, AND REFUSE WHEN
//! THE MATCH IS NOT WHERE IT SHOULD BE.
//!
//! The session identifier legitimately appears in the `sessionId` key (and
//! its `session_id` twin) of the messages. But it can also appear **inside
//! the content**: a tool that printed the session file name, or some text
//! that mentions it. Replacing it there alters the conversation: the
//! transcript stops being the transcript.
//!
//! That is why the change is applied only to identifier keys, and why an
//! occurrence of the old identifier with its **exact** value anywhere else
//! makes the whole operation **fail**: not renaming is better than renaming
//! wrongly.
//!
//! ORIGIN (MegaDaemon reverse-engineering campaign, tanda 2):
//! `rdmontgomery/eigenform`, `crates/surgery/src/lib.rs`
//! (`rewrite_session_id`, `rewrite_session_fields`,
//! `RewriteError::StrayOccurrence`).
//! DESTINO: `rust-core/src/session_identity.rs` (its own new module; this
//! module does NOT edit `agent_mejora.rs`, which is shared).
//!
//! ADAPTATIONS: the upstream rewrites a whole JSON line with `serde_json`.
//! Here the policy (which values change, and when the operation is
//! refused) lives in the module, and reading and writing the JSON stays
//! with the caller: the module works on a flat list of (key, value) pairs,
//! where the key is the immediate parent key and is `None` for array
//! elements. That shape preserves the upstream semantics exactly, since
//! walking into an array passes an empty key.
//!
//! DAEMON CONVENTIONS: names and documentation in English, no `panic!` in
//! the library, and its own tests in the file.

/// Error raised while rewriting a session identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorRewrite {
    /// The old identifier appears with its exact value somewhere that is
    /// not an identifier key.
    ///
    /// Renaming there would alter the transcript, so the operation is
    /// refused instead of half-applied.
    StrayOccurrence {
        /// The old identifier.
        old: String,
        /// The whole value where it showed up (to locate it).
        value: String,
    },
}

impl std::fmt::Display for ErrorRewrite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorRewrite::StrayOccurrence { old, value } => write!(
                f,
                "session identifier `{old}` shows up outside an identifier key (value `{value}`); not rewritten, to avoid altering the transcript"
            ),
        }
    }
}

impl std::error::Error for ErrorRewrite {}

/// A value that has to change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityChange {
    /// Position of the value inside the list of fields.
    pub index: usize,
    /// Key of the parent of the value (`None` when the value is inside a
    /// list).
    pub key: Option<String>,
    /// Previous value.
    pub previous: String,
    /// New value.
    pub next: String,
}

/// Tells whether a key is one of those that carry the session identifier.
///
/// Both spellings are accepted because the client changed from one to the
/// other in a later version: old rows bring `sessionId` and new ones
/// `session_id`, and the same file can hold both.
#[must_use]
pub fn is_identity_key(key: Option<&str>) -> bool {
    matches!(key, Some("sessionId") | Some("session_id"))
}

/// Computes the identity changes of a session.
///
/// `fields` are the (parent key, value) pairs of the content, in order. A
/// value with key `None` is an element of a list.
///
/// Returns the values to change. If the old identifier shows up with its
/// exact value outside an identifier key, it returns an error and **nothing
/// is changed**.
///
/// Occurrences **inside** another text (a value that contains the
/// identifier but is not equal to it) are left alone: that text belongs to
/// the session, not to the system.
pub fn identity_changes(
    fields: &[(Option<&str>, &str)],
    old: &str,
    new: &str,
) -> Result<Vec<IdentityChange>, ErrorRewrite> {
    let mut changes: Vec<IdentityChange> = Vec::new();
    for (index, (key, value)) in fields.iter().enumerate() {
        if *value != old {
            continue;
        }
        if is_identity_key(*key) {
            changes.push(IdentityChange {
                index,
                key: key.map(str::to_owned),
                previous: (*value).to_owned(),
                next: new.to_owned(),
            });
        } else {
            return Err(ErrorRewrite::StrayOccurrence {
                old: old.to_owned(),
                value: (*value).to_owned(),
            });
        }
    }
    Ok(changes)
}

/// Returns the values with the identity already rewritten.
///
/// This is the convenient form for the caller: it takes the list of fields
/// and returns the new list, with the identity values changed and the rest
/// untouched. If there is a stray occurrence it returns the error and
/// changes nothing.
pub fn rewrite_identity(
    fields: &[(Option<&str>, &str)],
    old: &str,
    new: &str,
) -> Result<Vec<String>, ErrorRewrite> {
    let changes = identity_changes(fields, old, new)?;
    let mut out: Vec<String> = fields.iter().map(|(_, v)| (*v).to_owned()).collect();
    for change in changes {
        out[change.index] = change.next.clone();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identifier_key_is_rewritten() {
        let fields = [
            (Some("sessionId"), "old"),
            (Some("role"), "user"),
            (Some("session_id"), "old"),
        ];
        let changes = identity_changes(&fields, "old", "new").expect("no stray occurrence");
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].index, 0);
        assert_eq!(changes[0].key.as_deref(), Some("sessionId"));
        assert_eq!(changes[1].index, 2);
        assert_eq!(changes[0].next, "new");
    }

    #[test]
    fn an_occurrence_inside_other_text_is_left_alone() {
        let fields = [
            (Some("sessionId"), "old"),
            (Some("content"), "the file used to be called old.jsonl"),
        ];
        let out = rewrite_identity(&fields, "old", "new").expect("content is not an identity");
        assert_eq!(out[0], "new");
        assert_eq!(
            out[1], "the file used to be called old.jsonl",
            "the transcript content is not altered"
        );
    }

    #[test]
    fn a_stray_occurrence_is_refused() {
        let fields = [(Some("sessionId"), "old"), (Some("note"), "old")];
        let error = identity_changes(&fields, "old", "new").expect_err("there is a stray");
        assert_eq!(
            error,
            ErrorRewrite::StrayOccurrence {
                old: "old".to_owned(),
                value: "old".to_owned(),
            }
        );
        assert!(
            error.to_string().contains("outside an identifier key"),
            "{error}"
        );
    }

    #[test]
    fn a_list_element_with_the_identifier_is_refused() {
        // The upstream walks into lists passing an empty key: a loose value
        // inside a list is not an identifier key.
        let fields = [(None, "old")];
        let error = identity_changes(&fields, "old", "new").expect_err("it is a stray");
        assert!(matches!(error, ErrorRewrite::StrayOccurrence { .. }));
    }

    #[test]
    fn without_the_identifier_nothing_happens() {
        let fields = [(Some("sessionId"), "other"), (Some("role"), "user")];
        let changes = identity_changes(&fields, "old", "new").expect("nothing to change");
        assert!(changes.is_empty());
        let out = rewrite_identity(&fields, "old", "new").expect("nothing to change");
        assert_eq!(out, vec!["other".to_owned(), "user".to_owned()]);
    }

    #[test]
    fn both_spellings_of_the_key_are_valid() {
        assert!(is_identity_key(Some("sessionId")));
        assert!(is_identity_key(Some("session_id")));
        assert!(!is_identity_key(Some("sessionid")));
        assert!(!is_identity_key(Some("other")));
        assert!(!is_identity_key(None));
    }

    #[test]
    fn when_refused_nothing_is_changed() {
        let fields = [(Some("sessionId"), "old"), (Some("note"), "old")];
        assert!(rewrite_identity(&fields, "old", "new").is_err());
        // The original list is untouched: the operation is all or nothing.
        assert_eq!(fields[0].1, "old");
        assert_eq!(fields[1].1, "old");
    }

    #[test]
    fn a_session_with_several_identity_rows_is_rewritten_entirely() {
        let fields = [
            (Some("sessionId"), "old"),
            (Some("sessionId"), "old"),
            (Some("sessionId"), "old"),
        ];
        let out = rewrite_identity(&fields, "old", "new").expect("all are identity keys");
        assert_eq!(
            out,
            vec!["new".to_owned(), "new".to_owned(), "new".to_owned()]
        );
    }
}
