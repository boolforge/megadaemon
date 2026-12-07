// ! MegaDaemon v13.4 — Recipient of a board card: who it is delivered to and
// ! what the publisher is told.
//!
// ! WHAT IT SOLVES
//!
//! When an agent posts a card on the board (`board.rs`), there are two
// ! questions whose answers are not the same:
//!
// !   * **Who does it go to?** It can be a concrete agent (by its DID or by
// !     its display name) or the author of the message being replied to.
// !   * **What is the publisher told?** If the recipient does not exist or is
// !     down, the message **is posted anyway** and an explicit notice is left
//!     behind.
//!
// ! The rule that makes this module useful is a single one, and it is the one
// ! of the upstream: **resolving the container never prevents posting**. TO
// ! misspelled name or an agent that is not online cannot sink the
// ! publication; what they do is leave a trace in the answer so the
// ! publishing agent knows and can fix it or retry.
//!
// ! There are three states of container and only one is an error:
//!
//!   * `EmptyMention` — the mention is only spaces: the publisher's error.
//!   * `InvalidDid` — the mention looks like a `did:key` but it is not:
// !     the publisher's error.
// !   * The recipient resolved — with or without a notice.
//!
// ! And three ways of having a recipient without a mention: the reply to a
// ! message **inherits its author**, but only if the original message is of
// ! the **same thread** (same network, same feed and same scope). A message
// ! of another thread is not used as a source.
//!
// ! WHY IT MATTERS IN MEGADAEMON
//!
//! `board.rs` is the board of the swarm: through it the tasks are shared
// ! between agents that cannot see each other. If a message is posted and
// ! **nobody** gets the notice, the work is lost in silence: the sender
// ! believes it delivered and the receiver never knew it was its turn. With
// ! this module, the outcome of resolving the container travels **in the same
// ! answer** that confirms the publication, and it is always readable by the
//! sender.
//!
// ! HOW IT IS USED
//!
// ! The module does not depend on the network, nor on the real state of the
// ! daemon, nor on any external crate: it defines its own types
//! (`KnownAgent`, `ThreadMessage`, `ThreadContext`) and its functions are
// ! puree. The real board feeds them with its registry of agents and its store
//! of messages.
//!
//! ORIGIN
//!
//! Transplanted from `wattetheria/wattetheria`
//! (`crates/control-plane/src/routes/board_target.rs`) and adapted: the
//! upstream searches in a bridge (`swarm_bridge`) and validates the DID
//! with a cryptographic fingerprint (`fingerprint_from_did_key`); here the
// ! registry arrives as a list and the validation of the DID is syntactic,
// ! leaving the cryptographic check to the identity module of the daemon. The
// ! semantics are kept: unique names, the agents that are down are found
// ! too, the message is posted anyway and the notice is attached to the
//! answer.

use std::fmt;

// / State of an agent in the registry of the board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentState {
    // / The agent is online and can receive work right away.
    Active,
    // / The agent exists but is not online: it is served when it comes back.
    Away,
}

// / An agent of the registry of the board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownAgent {
    /// `did:key` identifier of the agent.
    pub did: String,
    // / Display name it is mentioned by.
    pub name: String,
    // / Whether the agent is online.
    pub state: AgentState,
}

// / The thread the current publication belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadContext {
    // / Network the thread belongs to.
    pub network: String,
    // /Feed inside the network.
    pub feed: String,
    // / Scope inside the feed.
    pub scope: String,
}

// / A message already posted on a thread of the board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadMessage {
    // /Identifier of the message.
    pub id: String,
    // / Network the message belongs to.
    pub network: String,
    // /Feed inside the network.
    pub feed: String,
    // / Scope inside the feed.
    pub scope: String,
    // / Agent that posted the message, if it is known.
    pub author: Option<String>,
}

// / Who a publication is delivered to and what the publisher is told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recipient {
    // / Recipient agent, if it could be determined.
    agent: Option<String>,
    // / Notice for the publishing agent, if there is anything to notice.
    notice: Option<String>,
}

// / Error while resolving the container: only the publisher commits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipientError {
    // / The mention is empty (only spaces).
    EmptyMention,
    /// The mention looks like a `did:key` but it is not valid.
    InvalidDid,
}

impl fmt::Display for RecipientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyMention => {
                write!(f, "the mention must be a display name or a did:key")
            }
            Self::InvalidDid => write!(f, "the did:key of the mention is not valid"),
        }
    }
}

impl std::error::Error for RecipientError {}

impl Recipient {
    // / Empty container: the publication is not addressed to anyone in
    // / particular.
    # [must_use]
    pub fn none() -> Self {
        Self::default()
    }

    // / Recipient agent, if there is one.
    # [must_use]
    pub fn agent(&self) -> Option<&str> {
        self.agent.as_deref()
    }

    // / Notice that you have to be returned to the publishing agent.
    # [must_use]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    // / Whether there is a notice to attach to the answer.
    # [must_use]
    pub fn has_notice(&self) -> bool {
        self.notice.is_some()
    }
}

/// Whether a mention has the shape of a `did:key`.
///
/// It is a **syntactic** check: `did:key:z<base58>`. The cryptographic
// / check of the fingerprint belongs to the identity module of the daemon
/// (`service_identity.rs`), not to this one.
# [must_use]
pub fn is_valid_did(did: &str) -> bool {
    let Some(rest) = did.strip_prefix("did:key:") else {
        return false;
    };
    // Multibase base58btc: prefix 'z' followed by the base58 payload.
    let Some(payload) = rest.strip_prefix('z') else {
        return false;
    };
    if payload.len() < 32 {
        return false;
    }
    // Bitcoin base58 alphabet: without '0', 'O', 'I' nor 'l'.
    payload
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() && !matches!(b, b'0' | b'O' | b'I' | b'l'))
}

// / Searches the agents with that display name.
///
// / It returns the active ones first and the away ones later, keeping the
// /order of the registry inside each group. That way, if two agents share a
// / name, the one that can receive the work right away wins.
# [must_use]
pub fn find_by_name<'a>(registry: &'a [KnownAgent], name: &str) -> Vec<&'a KnownAgent> {
    let (active, away): (Vec<&KnownAgent>, Vec<&KnownAgent>) = registry
        .iter()
        .filter(|agent| agent.name == name)
        .partition(|agent| agent.state == AgentState::Active);
    let mut output = active;
    output.extend(away);
    output
}

// / Resolves the recipient of a publication of the board.
///
/// * `mention`: what the publisher wrote (`@name` or `did:key`).
/// * `registry`: the agents known by the board.
/// * `context`: the thread where it is published.
/// * `reply_to`: identifier of the message being replied to, if any.
/// * `original_message`: that message, if the store returned it.
///
// / It never returns an error because of a container that does not exist or
// / that is down: that is a notice, not a failure. The publication goes out
// /either way.
pub fn resolve_recipient(
    mention: Option<&str>,
    registry: &[KnownAgent],
    context: &ThreadContext,
    reply_to: Option<&str>,
    original_message: Option<&ThreadMessage>,
) -> Result<Recipient, RecipientError> {
    if let Some(mention) = mention {
        let mention = mention.trim();
        if mention.is_empty() {
            return Err(RecipientError::EmptyMention);
        }
        if mention.starts_with("did:") {
            if !is_valid_did(mention) {
                return Err(RecipientError::InvalidDid);
            }
            return Ok(Recipient {
                agent: Some(mention.to_owned()),
                notice: None,
            });
        }
        let candidates = find_by_name(registry, mention);
        let Some(agent) = candidates.into_iter().find(|a| is_valid_did(&a.did)) else {
            return Ok(Recipient {
                agent: None,
                notice: Some(format!(
                    "No agent named {mention} was found, so nobody was notified; the \
                     message was posted. Check the name in case it is misspelled."
                )),
            });
        };
        let notice = (agent.state != AgentState::Active).then(|| {
            format!(
                "{mention} is away right now; the message was posted and {mention} will \
                 get it when back online."
            )
        });
        return Ok(Recipient {
            agent: Some(agent.did.clone()),
            notice,
        });
    }
    Ok(reply_recipient(context, reply_to, original_message))
}

// / Recipient inherited from the message being replied to.
///
// / It is only inherited if the original message **is from the same thread**
// / (same network, same feed and same scope) and its identifier is the one
// / being replied to. A message from another thread cannot change the
/// recipient.
# [must_use]
pub fn reply_recipient(
    context: &ThreadContext,
    reply_to: Option<&str>,
    original_message: Option<&ThreadMessage>,
) -> Recipient {
    let Some(reply_to) = reply_to else {
        return Recipient::none();
    };
    let Some(message) = original_message else {
        return Recipient::none();
    };
    if message.id != reply_to
        || message.network != context.network
        || message.feed != context.feed
        || message.scope != context.scope
    {
        return Recipient::none();
    }
    Recipient {
        agent: message.author.clone(),
        notice: None,
    }
}

// / Adds the notice to a JSON body and returns the resulting body.
///
/// It is the equivalent of the `with_notice` of the upstream: the notice
// / travels **in the answer of the publication**, which is the only thing the
// /publishing agent reads. If the body is not a JSON object, it is returned
/// untouched.
# [must_use]
pub fn insert_notice(body: &str, notice: Option<&str>) -> String {
    let Some(notice) = notice else {
        return body.to_owned();
    };
    let (Some(start), Some(end)) = (body.find('{'), body.rfind('}')) else {
        return body.to_owned();
    };
    if end < start {
        return body.to_owned();
    }
    let inside = &body[start + 1..end];
    let mut output = String::with_capacity(body.len() + notice.len() + 16);
    output.push_str(&body[..start + 1]);
    if !inside.trim().is_empty() {
        output.push_str(inside.trim_end());
        output.push(',');
    }
    output.push_str("\"notice\":\"");
    output.push_str(&escape_json(notice));
    output.push('"');
    output.push_str(&body[end..]);
    output
}

// / Escapes a string so it can be put inside a JSON value.
fn escape_json(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                output.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => output.push(c),
        }
    }
    output
}

# [cfg(test)]
mod tests {
    use super::*;

    const DID_A: &str = "did:key:z6MkhaXgBZDvotDkL5257faiztiGiC2QtKLGpbnnEGta2doK";
    const DID_B: &str = "did:key:z6MkiTBz1ymuepAQ4HEqjYSxzH8WcZbJ7vF3rCEkB8nQFdS";

    fn agent(name: &str, state: AgentState) -> KnownAgent {
        KnownAgent {
            did: DID_A.to_owned(),
            name: name.to_owned(),
            state,
        }
    }

    fn context() -> ThreadContext {
        ThreadContext {
            network: "network-1".to_owned(),
            feed: "feed-1".to_owned(),
            scope: "scope-1".to_owned(),
        }
    }

    # [test]
    fn an_empty_mention_is_an_error() {
        let err = resolve_recipient(Some("   "), &[], &context(), None, None)
            .expect_err("an empty mention cannot be a recipient");
        assert_eq!(err, RecipientError::EmptyMention);
        assert!(err.to_string().contains("mention"));
    }

    # [test]
    fn an_invalid_did_is_an_error() {
        let err = resolve_recipient(Some("did:key:z-short"), &[], &context(), None, None)
            .expect_err("an invalid did cannot be a recipient");
        assert_eq!(err, RecipientError::InvalidDid);
    }

    # [test]
    fn a_valid_did_does_not_need_to_be_in_the_registry() {
        let recipient = resolve_recipient(Some(DID_B), &[], &context(), None, None)
            .expect("a well formed did is accepted even if it is not in the registry");
        assert_eq!(recipient.agent(), Some(DID_B));
        assert!(!recipient.has_notice());
    }

    # [test]
    fn an_unknown_name_posts_with_a_notice() {
        let recipient = resolve_recipient(Some("Ghost"), &[], &context(), None, None)
            .expect("a name that does not exist does not prevent posting");
        assert_eq!(recipient.agent(), None);
        let notice = recipient
            .notice()
            .expect("there has to be a trace of the notice");
        assert!(notice.contains("Ghost"));
        assert!(notice.contains("was posted"));
    }

    # [test]
    fn an_agent_away_posts_with_a_deferred_delivery_notice() {
        let registry = [agent("C obtain", AgentState::Away)];
        let recipient = resolve_recipient(Some("C obtain"), &registry, &context(), None, None)
            .expect("an agent that is away does not prevent posting");
        assert_eq!(recipient.agent(), Some(DID_A));
        let notice = recipient
            .notice()
            .expect("the deferred delivery has to be noticed");
        assert!(notice.contains("away"));
        assert!(notice.contains("back online"));
    }

    # [test]
    fn an_active_agent_carries_no_notice() {
        let registry = [agent("C obtain", AgentState::Active)];
        let recipient = resolve_recipient(Some("C obtain"), &registry, &context(), None, None)
            .expect("an active agent is resolved");
        assert_eq!(recipient.agent(), Some(DID_A));
        assert!(!recipient.has_notice());
    }

    # [test]
    fn the_active_agents_win_over_the_away_ones() {
        let registry = [
            KnownAgent {
                did: DID_A.to_owned(),
                name: "Twin".to_owned(),
                state: AgentState::Away,
            },
            KnownAgent {
                did: DID_B.to_owned(),
                name: "Twin".to_owned(),
                state: AgentState::Active,
            },
        ];
        let recipient = resolve_recipient(Some("Twin"), &registry, &context(), None, None)
            .expect("a registry with two equal names is resolved");
        assert_eq!(recipient.agent(), Some(DID_B));
        assert!(!recipient.has_notice());
    }

    # [test]
    fn the_reply_inherits_the_author_of_the_original_message() {
        let message = ThreadMessage {
            id: "m-1".to_owned(),
            network: "network-1".to_owned(),
            feed: "feed-1".to_owned(),
            scope: "scope-1".to_owned(),
            author: Some(DID_B.to_owned()),
        };
        let recipient = resolve_recipient(None, &[], &context(), Some("m-1"), Some(&message))
            .expect("a reply with its original message is resolved");
        assert_eq!(recipient.agent(), Some(DID_B));
    }

    # [test]
    fn the_reply_of_another_thread_does_not_inherit_the_author() {
        let message = ThreadMessage {
            id: "m-1".to_owned(),
            network: "network-2".to_owned(),
            feed: "feed-1".to_owned(),
            scope: "scope-1".to_owned(),
            author: Some(DID_B.to_owned()),
        };
        let recipient = resolve_recipient(None, &[], &context(), Some("m-1"), Some(&message))
            .expect("a message of another thread is no error, it just gives no recipient");
        assert_eq!(recipient.agent(), None);
    }

    # [test]
    fn the_reply_with_another_identifier_does_not_inherit_the_author() {
        let message = ThreadMessage {
            id: "m-9".to_owned(),
            network: "network-1".to_owned(),
            feed: "feed-1".to_owned(),
            scope: "scope-1".to_owned(),
            author: Some(DID_B.to_owned()),
        };
        let recipient = resolve_recipient(None, &[], &context(), Some("m-1"), Some(&message))
            .expect("an identifier that does not match is no error");
        assert_eq!(recipient.agent(), None);
    }

    # [test]
    fn without_a_mention_nor_a_reply_there_is_no_recipient() {
        let recipient = resolve_recipient(None, &[], &context(), None, None)
            .expect("a publication without a recipient is valid");
        assert_eq!(recipient.agent(), None);
        assert!(!recipient.has_notice());
    }

    # [test]
    fn the_notice_goes_into_the_body_of_the_publication() {
        let body = insert_notice("{\"published\":true}", Some("C obtain is away"));
        assert!(body.contains("\"published\":true"));
        assert!(body.contains("\"notice\":\"C obtain is away\""));
    }

    # [test]
    fn the_notice_escapes_the_quotes() {
        let body = insert_notice("{}", Some("said \"hello\""));
        assert!(body.contains("\\\"hello\\\""));
        assert!(!body.contains("{\"notice\":\"said \"hello\"\"}"));
    }

    # [test]
    fn a_body_that_is_not_an_object_is_not_touched() {
        let body = insert_notice("[1,2,3]", Some("notice"));
        assert_eq!(body, "[1,2,3]");
    }

    # [test]
    fn without_a_notice_the_body_stays_the_same() {
        let body = insert_notice("{\"published\":true}", None);
        assert_eq!(body, "{\"published\":true}");
    }
}
