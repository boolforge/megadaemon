//! MegaDaemon v13.4 — Ledger of the requests in flight: idempotent retries.
//!
//! WHAT IT SOLVES
//!
//! When the daemon sends a request through a socket (MCP, gateway, proxy)
//! and the socket dies before the answer, the question is: is it retried or
//! is it lost? Retrying blindly can **run twice** the same operation (a
//! charge, a deletion, a write). This module is the ledger that makes the
//! retry safe:
//!
//!   * every request **with a ledger** gets a `command_id` mined once and
//!     stable; on reconnect it is sent again **with the same id**, so the
//!     host runs it **at most once**;
//!   * every request **without a ledger** that was on the wire when the
//!     socket died comes back as **failed** (it is not resent): there is no
//!     way to guarantee that it does not run twice;
//!   * the state of each request (`Queued`, `Sent`, `InProgress`) is
//!     explicit, and a request that the host reports as `in_progress` is
//!     asked about again once the interval passes, without duplicating it.
//!
//! WHY IT MATTERS IN MEGADAEMON
//!
//! The delegation engine (`delegate.rs`) sends work to accounts and
//! providers that can die in the middle of the flight. Without this ledger,
//! a reconnection can repeat a task that was already charged or already
//! written. With it, the guarantee is **exactly once** for the work with a
//! ledger and an **honest failure** for the work without one.
//!
//! ORIGIN
//!
//! Transplanted from `gnoviawan/troupe`
//! (`apps/rune/crates/client/src/ledger.rs`, MIT) and adapted: the
//! `CallId`/`Config` types of the upstream are replaced by generic
//! parameters (`I` for the identifier, `K` for the kind of request, `P`
//! for the payload) so that the daemon can use it with its own queues, and
//! the `Value` of `serde_json` is changed for a receipt `&str`, which is
//! all that is needed to decide whether the host is still on the first
//! execution.

use std::collections::BTreeMap;

/// The channel a request travels through. A ledger is per channel: two
/// channels do not share ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// Requests to the MCP server.
    Mcp,
    /// Internal requests of the daemon (proxy, gateway, tools).
    Internal,
}

impl Channel {
    /// The letter that tells the channel apart inside the `command_id`.
    #[must_use]
    pub const fn letter(&self) -> char {
        match self {
            Self::Mcp => 'm',
            Self::Internal => 'i',
        }
    }
}

/// Maximum length of the `client_instance_id` that is used as it is in the
/// id. The whole id has to fit in the 128 byte limit of the host.
pub const CLIENT_PLAIN_MAX: usize = 64;

/// How long it waits before asking again about a request that the host says
/// is still running (`receipt: "in_progress"`).
pub const RETRY_IN_PROGRESS_S: f64 = 1.0;

/// Where a request is.
#[derive(Clone, Debug, PartialEq)]
pub enum RequestState {
    /// Waiting for a live socket.
    Queued,
    /// On the wire with this request id.
    Sent {
        /// The identifier the request carries on the wire.
        request: String,
    },
    /// The host is still on the first execution: ask again at `retry_at`.
    InProgress {
        /// Moment (monotonic, in seconds) at which it has to be asked again.
        retry_at: f64,
    },
}

/// A request in the ledger.
#[derive(Clone, Debug, PartialEq)]
pub struct Call<K, P> {
    /// Order of arrival: the requests leave in the order they were made.
    order: u64,
    /// Kind of the request (what the daemon knows how to do with it).
    pub kind: K,
    /// Payload of the request.
    pub payload: P,
    /// The mined `command_id`, if the request goes with a ledger.
    pub command_id: Option<String>,
    /// Current state.
    pub state: RequestState,
}

/// The ledger of the requests in flight of a client.
#[derive(Clone, Debug)]
pub struct RequestLedger<K, P, I> {
    calls: BTreeMap<I, Call<K, P>>,
    prefix: String,
    added: u64,
}

impl<K: Clone, P, I: Ord + Clone> RequestLedger<K, P, I> {
    /// Creates a ledger with the prefix of ids that belongs to it.
    ///
    /// The prefix is made of the client, the channel and a seed: two clients
    /// never share an id, and neither do two channels of the same client.
    #[must_use]
    pub fn new(prefix: &str) -> Self {
        Self {
            calls: BTreeMap::new(),
            prefix: prefix.to_string(),
            added: 0,
        }
    }

    /// The prefix of the ids of this ledger.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// Queues a request. If it goes with a ledger it gets its `command_id`
    /// here.
    ///
    /// It returns `false` and does **not** touch the previous request if
    /// the id is already in use.
    pub fn add(&mut self, id: I, kind: K, payload: P, with_ledger: bool) -> bool {
        let mined = with_ledger.then(|| format!("{}-{}", self.prefix, self.added + 1));
        self.insert(id, kind, payload, mined)
    }

    /// Queues a request with the `command_id` it has to carry (for example
    /// the turn id of a prompt).
    pub fn add_with_id(&mut self, id: I, kind: K, payload: P, command_id: String) -> bool {
        self.insert(id, kind, payload, Some(command_id))
    }

    fn insert(&mut self, id: I, kind: K, payload: P, command_id: Option<String>) -> bool {
        if self.calls.contains_key(&id) {
            return false;
        }
        self.added += 1;
        self.calls.insert(
            id,
            Call {
                order: self.added,
                kind,
                payload,
                command_id,
                state: RequestState::Queued,
            },
        );
        true
    }

    /// The requests that have to go on the wire now, in the order they were
    /// made.
    ///
    /// `now` is a monotonic clock in seconds; the `InProgress` requests
    /// come out again when their `retry_at` is reached.
    #[must_use]
    pub fn pending(&self, now: f64) -> Vec<I> {
        let mut pending: Vec<(u64, I)> = self
            .calls
            .iter()
            .filter(|(_, c)| match c.state {
                RequestState::Queued => true,
                RequestState::InProgress { retry_at } => now >= retry_at,
                RequestState::Sent { .. } => false,
            })
            .map(|(id, c)| (c.order, id.clone()))
            .collect();
        pending.sort_unstable();
        pending.into_iter().map(|(_, id)| id).collect()
    }

    /// The request `id`, if it is still in the ledger.
    #[must_use]
    pub fn get(&self, id: &I) -> Option<&Call<K, P>> {
        self.calls.get(id)
    }

    /// Marks the request as put on the wire.
    pub fn mark_sent(&mut self, id: &I, request: String) {
        if let Some(c) = self.calls.get_mut(id) {
            c.state = RequestState::Sent { request };
        }
    }

    /// The host says it is still on the first execution: it returns the
    /// moment at which it has to be asked again.
    pub fn mark_in_progress(&mut self, id: &I, now: f64) -> f64 {
        let retry_at = now + RETRY_IN_PROGRESS_S;
        if let Some(c) = self.calls.get_mut(id) {
            c.state = RequestState::InProgress { retry_at };
        }
        retry_at
    }

    /// Takes the request out of the ledger (or gives it back if it was not
    /// there).
    pub fn take(&mut self, id: &I) -> Option<Call<K, P>> {
        self.calls.remove(id)
    }

    /// The socket died.
    ///
    /// The requests **with a ledger** go back to the queue: they will be sent
    /// again with the same `command_id`, so the host will run them at most
    /// once. The requests **without a ledger** that were on the wire come
    /// back as **failed**: sending them again could run them twice.
    pub fn down(&mut self) -> Vec<(I, Call<K, P>)> {
        let failed: Vec<I> = self
            .calls
            .iter()
            .filter(|(_, c)| c.command_id.is_none() && matches!(c.state, RequestState::Sent { .. }))
            .map(|(id, _)| id.clone())
            .collect();
        for c in self.calls.values_mut() {
            c.state = RequestState::Queued;
        }
        failed
            .into_iter()
            .filter_map(|id| self.calls.remove(&id).map(|c| (id, c)))
            .collect()
    }
}

/// Builds the id prefix of a client.
///
/// The `client_instance_id` is used as it is if it is short and plain (only
/// ASCII letters and digits and dashes); otherwise its FNV-1a hash is used.
/// That way two clients never share a `command_id`.
#[must_use]
pub fn client_prefix(client: &str, channel: Channel, seed: u64) -> String {
    let plain = !client.is_empty()
        && client.len() <= CLIENT_PLAIN_MAX
        && client
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let id = if plain {
        client.to_string()
    } else {
        format!("_{:016x}", fnv1a(client.as_bytes()))
    };
    format!("{id}-{}{:x}", channel.letter(), seed)
}

/// 64-bit FNV-1a: stable on every target and enough for two clients not to
/// collide.
#[must_use]
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Whether the answer of the host says that the first execution is still
/// running.
///
/// The daemon passes here the `receipt` field of the answer; the upstream
/// compared the whole `Value`, here only the string is needed.
#[must_use]
pub fn is_receipt_in_progress(receipt: Option<&str>) -> bool {
    receipt == Some("in_progress")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ledger() -> RequestLedger<u8, String, u32> {
        RequestLedger::new("client-m1234")
    }

    #[test]
    fn a_request_with_a_ledger_gets_a_command_id() {
        let mut l = ledger();
        assert!(l.add(1, 7, "payload".to_string(), true));
        let call = l.get(&1).expect("the request is there");
        assert_eq!(call.command_id.as_deref(), Some("client-m1234-1"));
        assert_eq!(call.state, RequestState::Queued);
    }

    #[test]
    fn a_request_without_a_ledger_gets_no_command_id() {
        let mut l = ledger();
        assert!(l.add(1, 7, "payload".to_string(), false));
        assert!(l
            .get(&1)
            .expect("the request is there")
            .command_id
            .is_none());
    }

    #[test]
    fn the_command_ids_are_numbered_and_never_repeat() {
        let mut l = ledger();
        assert!(l.add(1, 7, "a".to_string(), true));
        assert!(l.add(2, 7, "b".to_string(), true));
        assert_eq!(
            l.get(&1).expect("p").command_id.as_deref(),
            Some("client-m1234-1")
        );
        assert_eq!(
            l.get(&2).expect("p").command_id.as_deref(),
            Some("client-m1234-2")
        );
    }

    #[test]
    fn a_repeated_id_does_not_overwrite_the_previous_request() {
        let mut l = ledger();
        assert!(l.add(1, 7, "first".to_string(), true));
        assert!(!l.add(1, 7, "second".to_string(), true));
        assert_eq!(l.get(&1).expect("p").payload, "first");
    }

    #[test]
    fn the_pending_ones_follow_the_order_of_arrival() {
        let mut l = ledger();
        assert!(l.add(3, 7, "c".to_string(), true));
        assert!(l.add(1, 7, "a".to_string(), true));
        assert!(l.add(2, 7, "b".to_string(), true));
        assert_eq!(l.pending(0.0), vec![3, 1, 2]);
    }

    #[test]
    fn a_sent_request_does_not_come_out_until_it_is_taken() {
        let mut l = ledger();
        assert!(l.add(1, 7, "c".to_string(), true));
        l.mark_sent(&1, "req-1".to_string());
        assert!(l.pending(0.0).is_empty());
        assert_eq!(
            l.get(&1).expect("p").state,
            RequestState::Sent {
                request: "req-1".to_string()
            }
        );
    }

    #[test]
    fn an_in_progress_request_comes_out_again_when_it_expires() {
        let mut l = ledger();
        assert!(l.add(1, 7, "c".to_string(), true));
        let retry_at = l.mark_in_progress(&1, 100.0);
        assert_eq!(retry_at, 100.0 + RETRY_IN_PROGRESS_S);
        assert!(l.pending(100.5).is_empty());
        assert_eq!(l.pending(101.5), vec![1]);
    }

    #[test]
    fn when_the_socket_dies_the_request_with_a_ledger_goes_back_to_the_queue() {
        let mut l = ledger();
        assert!(l.add(1, 7, "c".to_string(), true));
        l.mark_sent(&1, "req-1".to_string());
        let failed = l.down();
        assert!(failed.is_empty(), "a request with a ledger is not lost");
        assert_eq!(l.pending(0.0), vec![1]);
        assert_eq!(
            l.get(&1).expect("p").command_id.as_deref(),
            Some("client-m1234-1"),
            "the command_id is kept: the host will run it only once"
        );
    }

    #[test]
    fn when_the_socket_dies_the_request_without_a_ledger_fails() {
        let mut l = ledger();
        assert!(l.add(1, 7, "c".to_string(), false));
        l.mark_sent(&1, "req-1".to_string());
        let failed = l.down();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, 1);
        assert!(l.get(&1).is_none(), "the failed one leaves the ledger");
    }

    #[test]
    fn when_the_socket_dies_what_was_waiting_does_not_fail() {
        let mut l = ledger();
        assert!(l.add(1, 7, "c".to_string(), false));
        let failed = l.down();
        assert!(
            failed.is_empty(),
            "it was not on the wire: it cannot have run twice"
        );
        assert_eq!(l.pending(0.0), vec![1]);
    }

    #[test]
    fn taking_removes_the_request_from_the_ledger() {
        let mut l = ledger();
        assert!(l.add(1, 7, "c".to_string(), true));
        let call = l.take(&1).expect("the request was there");
        assert_eq!(call.kind, 7);
        assert!(l.get(&1).is_none());
    }

    #[test]
    fn two_different_clients_do_not_share_a_prefix() {
        let a = client_prefix("client-a", Channel::Mcp, 1);
        let b = client_prefix("client-b", Channel::Mcp, 1);
        assert_ne!(a, b);
    }

    #[test]
    fn two_channels_of_the_same_client_do_not_share_a_prefix() {
        let a = client_prefix("client-a", Channel::Mcp, 1);
        let b = client_prefix("client-a", Channel::Internal, 1);
        assert_ne!(a, b);
    }

    #[test]
    fn a_long_or_odd_client_is_hashed() {
        let p = client_prefix("client with spaces and 100 characters", Channel::Mcp, 7);
        assert!(p.starts_with('_'), "a non plain id is hashed: {p}");
        let hash = &p[1..17];
        assert_eq!(hash.len(), 16, "the hash takes 16 hex digits: {p}");
        assert!(
            hash.chars().all(|c| c.is_ascii_hexdigit()),
            "the hash is hexadecimal: {p}"
        );
        assert!(p.ends_with("-m7"));
    }

    #[test]
    fn the_in_progress_receipt_is_recognised() {
        assert!(is_receipt_in_progress(Some("in_progress")));
        assert!(!is_receipt_in_progress(Some("done")));
        assert!(!is_receipt_in_progress(None));
    }
}
