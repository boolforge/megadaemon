// ! Durable inbox of hook events: the identity of an event.
//!
// ! WHY THIS MODULE EXISTS:
//!
// ! A hook is a "something just happened to me" notification that the daemon
// ! receives over HTTP. The classic problem is **redelivery**: if the daemon
// ! replies 200 and then dies, the sender does not know whether the event
// ! arrived, so it redelivers it, and the event may end up processed twice.
// ! The solution is a durable inbox: the event is written first, 200 is
// ! he replied afterwards, and every event carries an **identity key** that
//! makes a redelivery recognisable.
//!
// ! THE IDEA THAT SOLVES A REAL PROBLEM: THE KEY USES THE SENDER'S
// ! TIMESTAMP, NOT THE ARRIVAL TIME.
//!
// ! It is tempting to use "the time it arrived" as the identity. That is a
// ! mistake: a redelivery arrives later, so every redelivery would be a new
// ! event and the deduplication would be worthless. The key has to be built
// ! from the data the **sender** put in the event: its timestamp, the event
// ! name, the session and the turn.
//!
// ! There is a second detail: some events may repeat within the same second
// ! and the same turn (several tool calls, several subagents). For those an
// ! extra discriminator is needed (the call or subagent identifier); when it
// ! does not come, a fingerprint of the whole payload is used instead. And if
// ! there is no way at all to recognize the identity, the event is **always
// ! accepted**: processing one event too many is better than losing one.
//!
//! ORIGIN (reverse engineering campaign, batch 2): `Eden-Sun/agents-manager`,
//! `crates/am-base/src/hook_inbox.rs` (`dedupe_key`, `Accepted.accept`,
//! `Pending.pending`).
//! DESTINATION: `rust-core/src/hook_inbox.rs` (its own new module; this module
//! does NOT edit `hooks_bridge.rs`, which is shared).
//!
//! ADAPTATIONS: the upstream uses `sqlx`/`sqlite` and `serde_json`; what is
// ! transplanted here is the **decision** (which key this event has, and
// ! whether it is a redelivery), which is the pure part. Writing to the
// ! database is still the caller's job. The SHA-256 fingerprint is
// ! implemented here (the standard library does not provide it) so that the
// ! module depends on nothing.
//!
//! DAEMON CONVENTIONS: code and documentation in English, no `panic!` in the
// ! library, and its own test inside the file.

use std::collections::BTreeSet;
use std::sync::Mutex;

// / A hook event, with the data the **sender** put in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookEvent<'a> {
    // / Bot the event belongs to.
    pub bot_id: &'a str,
    // / Provider that emitted the event.
    pub provider: &'a str,
    // / Timestamp put there by the sender.
    ///
    // / It is part of the identity **on purpose**: if the arrival time were
    // / used instead, every redelivery would be a brand new event.
    pub received_at: Option<&'a str>,
    // / Raw payload: only used for the content fingerprint.
    pub payload: &'a str,
    // / Payload fields already extracted by the caller.
    ///
    /// Several spellings per field are accepted (`session_id`, `sessionId`,
    /// `thread-id`...) because every sender uses its own.
    pub fields: &'a [(&'a str, &'a str)],
    /// `true` when the stop hook was active (nested stop).
    ///
    // / A nested stop is not the end of a turn: it cannot carry the
    // / "turn completed" key.
    pub stop_hook_active: bool,
}

// / Finds the first non-empty field among several possible names.
fn field_value<'a>(event: &HookEvent<'a>, keys: &[&str]) -> &'a str {
    for key in keys {
        for (name, value) in event.fields {
            if name == key && !value.is_empty() {
                return value;
            }
        }
    }
    ""
}

// / Name of the event.
fn event_name<'a>(event: &HookEvent<'a>) -> &'a str {
    field_value(event, &["hook_event_name", "hookEventName", "type"])
}

/// Session identifier.
fn session_id<'a>(event: &HookEvent<'a>) -> &'a str {
    field_value(event, &["session_id", "sessionId", "thread-id"])
}

/// Turn identifier.
fn turn_id<'a>(event: &HookEvent<'a>) -> &'a str {
    field_value(
        event,
        &["prompt_id", "promptId", "turn_id", "turnId", "turn-id"],
    )
}

// / Key in the legacy format (without discriminator).
///
// / It is kept to compare against rows already stored: if an old row has
// / this key and the same discriminator, it is the same event.
fn legacy_key<'a>(event: &HookEvent<'a>) -> Option<String> {
    let received = event.received_at.unwrap_or("");
    if received.is_empty() {
        return None;
    }
    Some(format!(
        "{}|{}|{}|{}|{}",
        event.provider,
        received,
        event_name(event),
        session_id(event),
        turn_id(event)
    ))
}

// / Discriminator for the events that may repeat within the same turn.
///
/// `PostToolUse` can happen several times in the same second and turn
/// (several tool calls), and so can `SubagentStart` and `SubagentStop`.
// / For those its own identifier is needed; when it does not come, it falls
// / back to a fingerprint of the whole payload.
fn discriminator<'a>(event: &HookEvent<'a>) -> Option<String> {
    let (label, keys): (&str, &[&str]) = match event_name(event) {
        "PostToolUse" => ("tool_use_id", &["tool_use_id", "toolUseId"]),
        "SubagentStart" | "SubagentStop" => ("agent_id", &["agent_id", "agentId"]),
        _ => return None,
    };
    let id = field_value(event, keys);
    if !id.is_empty() {
        return Some(format!("{label}:{id}"));
    }
    Some(format!(
        "payload-sha256:{}",
        sha256_hex(event.payload.as_bytes())
    ))
}

// / If the event is the end of a codex turn, returns the session and the turn.
///
/// A **nested** stop (`stop_hook_active`) does not count: the turn is still
// / alive and cannot carry the "turn completed" key.
fn codex_turn_end<'a>(event: &HookEvent<'a>) -> Option<(String, String)> {
    if event.provider != "codex" || event.stop_hook_active {
        return None;
    }
    let kind = field_value(event, &["type"]);
    let name = field_value(event, &["hook_event_name", "hookEventName"]);
    let is_complete = kind == "agent-turn-complete" || name.eq_ignore_ascii_case("stop");
    if !is_complete {
        return None;
    }
    let session = field_value(event, &["session_id", "sessionId", "thread-id"]);
    let turn = field_value(
        event,
        &["turn_id", "turnId", "turn-id", "prompt_id", "promptId"],
    );
    if session.is_empty() || turn.is_empty() {
        return None;
    }
    Some((session.to_owned(), turn.to_owned()))
}

// / Identity key of an event.
///
/// `None` means **unknown identity**: the event is always accepted. It is
// / the safe option: one event too many is better than losing one.
# [must_use]
pub fn dedupe_key<'a>(event: &HookEvent<'a>) -> Option<String> {
    if let Some((session, turn)) = codex_turn_end(event) {
        // The length in front avoids the ambiguity of concatenation:
        // ("ab","c") and ("a","bc") cannot produce the same key.
        return Some(format!(
            "codex|completed|{}:{session}:{}:{turn}",
            session.len(),
            turn.len()
        ));
    }
    let base = legacy_key(event)?;
    Some(match discriminator(event) {
        Some(discriminator) => format!("{base}|{discriminator}"),
        None => base,
    })
}

// / Outcome of accepting an event into the inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accepted {
    // / New event: it is stored.
    Stored,
    // / The same key was already in the inbox: it is a **redelivery**, not a
    /// second event.
    ///
    // / It is not an error: the reply to the sender is the same as for a new
    // / event, because the event is already inside.
    Duplicate,
}

impl Accepted {
    /// `true` when the event really is new.
    # [must_use]
    pub fn is_new(self) -> bool {
        self == Accepted::Stored
    }
}

// / In-memory inbox with the keys already seen.
///
/// It replaces the `INSERT OR IGNORE` of the database: the caller uses the
// / verdict to write (or not to write) and stays the owner of the store.
#[derive(Debug, Default)]
pub struct HookInbox {
    seen: Mutex<BTreeSet<String>>,
}

impl HookInbox {
    /// Empty inbox.
    # [must_use]
    pub fn new() -> Self {
        Self {
            seen: Mutex::new(BTreeSet::new()),
        }
    }

    // / You decide whether the event is new or a redelivery, and records it.
    pub fn accept(&self, event: &HookEvent<'_>) -> Accepted {
        let Some(key) = dedupe_key(event) else {
            // Unknown identity: it is always accepted.
            return Accepted::Stored;
        };
        match self.seen.lock() {
            Ok(mut seen) => {
                if seen.insert(key) {
                    Accepted::Stored
                } else {
                    Accepted::Duplicate
                }
            }
            Err(_) => Accepted::Stored,
        }
    }

    /// Number of keys seen.
    # [must_use]
    pub fn seen_count(&self) -> usize {
        self.seen.lock().map(|v| v.len()).unwrap_or(0)
    }
}

// / SHA-256 fingerprint of some bytes, in hexadecimal.
///
// / It is used as the discriminator when the event carries no identifier of
// / its own: the same content always produces the same fingerprint, and
// /different contents produces different fingerprints.
# [must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = sha256(data);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

// / SHA-256 of some bytes.
///
// / Own implementation (the standard library does not provide it) so that the
// / module depends on nothing external.
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    const START: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let mut state = START;
    let mut message = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in message.chunks(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = state;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ ((!v[4]) & v[6]);
            let temp1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let temp2 = s0.wrapping_add(maj);
            v[7] = v[6];
            v[6] = v[5];
            v[5] = v[4];
            v[4] = v[3].wrapping_add(temp1);
            v[3] = v[2];
            v[2] = v[1];
            v[1] = v[0];
            v[0] = temp1.wrapping_add(temp2);
        }
        for i in 0..8 {
            state[i] = state[i].wrapping_add(v[i]);
        }
    }

    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    fn event<'a>(
        fields: &'a [(&'a str, &'a str)],
        received: Option<&'a str>,
        payload: &'a str,
    ) -> HookEvent<'a> {
        HookEvent {
            bot_id: "bot-1",
            provider: "claude",
            received_at: received,
            payload,
            fields,
            stop_hook_active: false,
        }
    }

    # [test]
    fn sha256_hex_matches_the_known_vectors() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    # [test]
    fn the_digest_is_stable_and_distinguishes_contents() {
        assert_eq!(sha256_hex(b"hello"), sha256_hex(b"hello"));
        assert_ne!(sha256_hex(b"hello"), sha256_hex(b"hellp"));
    }

    # [test]
    fn a_redelivery_is_recognised_as_duplicate() {
        let inbox = HookInbox::new();
        let fields = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let ev = event(&fields, Some("2026-12-04T10:00:00Z"), "{}");
        assert_eq!(inbox.accept(&ev), Accepted::Stored);
        assert_eq!(inbox.accept(&ev), Accepted::Duplicate);
        assert!(!Accepted::Duplicate.is_new());
        assert_eq!(inbox.seen_count(), 1);
    }

    # [test]
    fn two_different_turns_are_not_confused() {
        let inbox = HookInbox::new();
        let first = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let second = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t2"),
        ];
        assert_eq!(
            inbox.accept(&event(&first, Some("2026-12-04T10:00:00Z"), "{}")),
            Accepted::Stored
        );
        assert_eq!(
            inbox.accept(&event(&second, Some("2026-12-04T10:00:01Z"), "{}")),
            Accepted::Stored
        );
    }

    # [test]
    fn without_the_sender_timestamp_there_is_no_identity_and_it_is_always_accepted() {
        let inbox = HookInbox::new();
        let fields = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let ev = event(&fields, None, "{}");
        assert_eq!(dedupe_key(&ev), None);
        assert_eq!(inbox.accept(&ev), Accepted::Stored);
        assert_eq!(
            inbox.accept(&ev),
            Accepted::Stored,
            "without identity nothing is dropped: one event too many beats losing one"
        );
        assert_eq!(inbox.seen_count(), 0);
    }

    # [test]
    fn the_sender_timestamp_is_part_of_the_identity() {
        let fields = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let a = event(&fields, Some("2026-12-04T10:00:00Z"), "{}");
        let b = event(&fields, Some("2026-12-04T10:00:09Z"), "{}");
        assert_ne!(
            dedupe_key(&a),
            dedupe_key(&b),
            "two events with different timestamps are two events"
        );
    }

    # [test]
    fn post_tool_use_is_distinguished_by_the_call_id() {
        let inbox = HookInbox::new();
        let one = [
            ("hook_event_name", "PostToolUse"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
            ("tool_use_id", "call-1"),
        ];
        let other = [
            ("hook_event_name", "PostToolUse"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
            ("tool_use_id", "call-2"),
        ];
        let stamp = Some("2026-12-04T10:00:00Z");
        assert_eq!(inbox.accept(&event(&one, stamp, "{}")), Accepted::Stored);
        assert_eq!(
            inbox.accept(&event(&other, stamp, "{}")),
            Accepted::Stored,
            "two tool calls in the same turn are two events"
        );
    }

    # [test]
    fn without_an_identifier_it_falls_back_to_the_payload_digest() {
        let fields = [
            ("hook_event_name", "PostToolUse"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let ev = event(&fields, Some("2026-12-04T10:00:00Z"), "{\"a\":1}");
        let key = dedupe_key(&ev).expect("the sender timestamp is there");
        assert!(
            key.contains("payload-sha256:"),
            "without an identifier the fingerprint is used: {key}"
        );
        let same = event(&fields, Some("2026-12-04T10:00:00Z"), "{\"a\":1}");
        assert_eq!(dedupe_key(&same), Some(key.clone()));
        let other = event(&fields, Some("2026-12-04T10:00:00Z"), "{\"a\":2}");
        assert_ne!(dedupe_key(&other), Some(key));
    }

    # [test]
    fn the_codex_turn_end_has_its_own_key() {
        let fields = [
            ("type", "agent-turn-complete"),
            ("session_id", "s1"),
            ("turn_id", "t1"),
        ];
        let mut ev = event(&fields, Some("2026-12-04T10:00:00Z"), "{}");
        ev.provider = "codex";
        let key = dedupe_key(&ev).expect("the timestamp is there");
        assert!(
            key.starts_with("codex|completed|"),
            "the end of a turn has its own key: {key}"
        );
    }

    # [test]
    fn a_nested_stop_is_not_the_end_of_a_turn() {
        let fields = [
            ("type", "agent-turn-complete"),
            ("session_id", "s1"),
            ("turn_id", "t1"),
        ];
        let mut ev = event(&fields, Some("2026-12-04T10:00:00Z"), "{}");
        ev.provider = "codex";
        ev.stop_hook_active = true;
        let key = dedupe_key(&ev).expect("the timestamp is there");
        assert!(
            !key.starts_with("codex|completed|"),
            "a nested stop does not close the turn: {key}"
        );
    }

    # [test]
    fn the_length_prefix_avoids_concatenation_ambiguity() {
        let one = [
            ("type", "agent-turn-complete"),
            ("session_id", "ab"),
            ("turn_id", "c"),
        ];
        let other = [
            ("type", "agent-turn-complete"),
            ("session_id", "a"),
            ("turn_id", "bc"),
        ];
        let mut ev1 = event(&one, Some("2026-12-04T10:00:00Z"), "{}");
        ev1.provider = "codex";
        let mut ev2 = event(&other, Some("2026-12-04T10:00:00Z"), "{}");
        ev2.provider = "codex";
        assert_ne!(
            dedupe_key(&ev1),
            dedupe_key(&ev2),
            "session and turn concatenated without a length are ambiguous"
        );
    }

    # [test]
    fn several_spellings_of_the_same_field_are_accepted() {
        let with_dash = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let with_camel = [
            ("hook_event_name", "Stop"),
            ("sessionId", "s1"),
            ("promptId", "t1"),
        ];
        let stamp = Some("2026-12-04T10:00:00Z");
        assert_eq!(
            dedupe_key(&event(&with_dash, stamp, "{}")),
            dedupe_key(&event(&with_camel, stamp, "{}"))
        );
    }
}
