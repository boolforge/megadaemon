//! Route groups: a **stable model ID** that points at several upstreams with
//! an explicit selection policy, and **every attempt leaves a trace**.
//!
//! THE REAL PROBLEM: the client should never see the provider URL or the
//! provider key: it sees a model ID and a local key. But if "if provider A
//! fails use B" is written as loose `if` statements scattered around the
//! gateway, nobody can audit who actually answered, cannot tell which path
//! ran out, and cannot reproduce the result.
//!
//! THE IDEA THAT IS PORTED (from `blueokanna/Crabforge`,
//! `crates/core/src/gateway.rs`, `router` and `Gateway`):
//!
//! 1. A **route group** publishes a stable model ID; behind it there are
//!    several destinations (upstreams), each with its own ID, its upstream
//!    model and its weight.
//! 2. The **selection policy** is explicit and one of four kinds: ordered
//!    failover, rotation, weighted or manual.
//! 3. A destination that is **not available** is not chosen: failover skips
//!    it.
//! 4. **Every attempt is recorded**: client, gateway, upstream model and HTTP
//!    status. The observability is per attempt, not per request.
//! 5. In **manual** mode nothing is chosen on its own: without an explicit
//!    choice there is no destination.
//!
//! WHAT IS PORTED AND WHAT IS NOT
//!
//! - The idea and the data model are ported (`router`, `Gateway`,
//!   `Target`). The upstream is PolyForm (not OSI): this is a
//!   **re-implementation of the idea**, not a copy.
//! - The HTTP server and the provider catalog are NOT ported: in the daemon
//!   that lives in `llm_gateway.rs` and `provider_catalog.rs`.
//! - No external dependencies: `std` only.
//!
//! PORT: blueokanna/Crabforge `crates/core/src/gateway.rs` (`router`,
//! `Gateway`, `Target`) — PolyForm Perimeter 1.0.0 (not OSI) =>
//! re-implementation of the idea — 2026-12-04.

/// How the destination of a request is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionPolicy {
    /// They are tried in order and the unavailable one is skipped.
    #[default]
    FailoverOrdered,
    /// They are handed out in turns: the most used one the least.
    Rotation,
    /// They are handed out by weight.
    Weighted,
    /// Only the one a person chose; if nobody chose, there is no target.
    Manual,
}

/// A destination (upstream) inside the group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Identifier of the destination.
    pub id: String,
    /// Model asked of the upstream.
    pub upstream_model: String,
    /// Weight, for the weighted policy.
    pub weight: u32,
    /// Whether the destination is available right now.
    pub available: bool,
}

impl Target {
    /// An available destination with the given weight.
    pub fn new(id: &str, upstream_model: &str, weight: u32) -> Self {
        Self {
            id: id.to_string(),
            upstream_model: upstream_model.to_string(),
            weight,
            available: true,
        }
    }
}

/// How an attempt ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptOutcome {
    /// It was answered from that destination.
    Served,
    /// There was no destination available.
    NoTarget,
    /// The destination failed.
    Failed,
}

/// An attempt that is left on record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// Who asked (the client).
    pub client: String,
    /// Which gateway took the request.
    pub gateway: String,
    /// Model of the upstream that was tried (empty if there was no target).
    pub upstream_model: String,
    /// HTTP status of the response.
    pub http_status: u16,
    /// How it ended.
    pub outcome: AttemptOutcome,
}

/// A route group: a published model ID and its destinations.
#[derive(Debug, Clone, Default)]
pub struct RouteGroup {
    /// Model ID the clients see.
    pub published_model: String,
    /// Selection policy.
    pub policy: SelectionPolicy,
    /// Destinations of the group, in order.
    pub targets: Vec<Target>,
    /// Attempts on record.
    pub attempts: Vec<Attempt>,
    /// Cursor for the rotation and for the weighted split.
    cursor: usize,
    /// Manual choice (manual policy).
    manual_choice: Option<String>,
}

impl RouteGroup {
    /// An empty group.
    pub fn new(
        published_model: &str,
        policy: SelectionPolicy,
        targets: Vec<Target>,
    ) -> Self {
        Self {
            published_model: published_model.to_string(),
            policy,
            targets,
            attempts: Vec::new(),
            cursor: 0,
            manual_choice: None,
        }
    }

    /// Chooses a destination for a client and **leaves the attempt on record**.
    ///
    /// Returns the chosen destination. If there is none, the attempt is still
    /// recorded with the `NoTarget` outcome: that too has to be auditable.
    pub fn select(&mut self, client: &str, gateway: &str) -> Option<Target> {
        let chosen = self.choose_target();
        let (model, status, outcome) = match &chosen {
            Some(t) => (t.upstream_model.clone(), 200u16, AttemptOutcome::Served),
            None => (String::new(), 503u16, AttemptOutcome::NoTarget),
        };
        self.attempts.push(Attempt {
            client: client.to_string(),
            gateway: gateway.to_string(),
            upstream_model: model,
            http_status: status,
            outcome,
        });
        chosen
    }

    /// Records that a destination failed (and therefore stops being available).
    pub fn record_failure(&mut self, id: &str) {
        if let Some(t) = self.targets.iter_mut().find(|t| t.id == id) {
            t.available = false;
        }
        if let Some(last) = self.attempts.last_mut() {
            if last.upstream_model.is_empty() {
                last.http_status = 503;
                last.outcome = AttemptOutcome::NoTarget;
            } else {
                last.http_status = 502;
                last.outcome = AttemptOutcome::Failed;
            }
        }
    }

    /// Sets the manual choice (manual policy).
    pub fn choose_manual(&mut self, id: &str) {
        self.manual_choice = Some(id.to_string());
    }

    /// The attempts on record.
    pub fn attempts(&self) -> &[Attempt] {
        &self.attempts
    }

    /// Chooses a destination following the policy, without recording anything.
    fn choose_target(&mut self) -> Option<Target> {
        match self.policy {
            SelectionPolicy::FailoverOrdered => {
                self.targets.iter().find(|t| t.available).cloned()
            }
            SelectionPolicy::Rotation => {
                let total = self.targets.len();
                if total == 0 {
                    return None;
                }
                for step in 0..total {
                    let idx = (self.cursor + step) % total;
                    if self.targets[idx].available {
                        self.cursor = (idx + 1) % total;
                        return Some(self.targets[idx].clone());
                    }
                }
                None
            }
            SelectionPolicy::Weighted => {
                let total: u32 = self
                    .targets
                    .iter()
                    .filter(|t| t.available)
                    .map(|t| t.weight)
                    .sum();
                if total == 0 {
                    return None;
                }
                let mut ticket = (self.cursor as u32) % total;
                self.cursor += 1;
                for t in self.targets.iter().filter(|t| t.available) {
                    if ticket < t.weight {
                        return Some(t.clone());
                    }
                    ticket -= t.weight;
                }
                None
            }
            SelectionPolicy::Manual => {
                let chosen = self.manual_choice.clone()?;
                self.targets
                    .iter()
                    .find(|t| t.id == chosen && t.available)
                    .cloned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(policy: SelectionPolicy) -> RouteGroup {
        RouteGroup::new(
            "stable-model",
            policy,
            vec![
                Target::new("a", "up-a", 1),
                Target::new("b", "up-b", 1),
                Target::new("c", "up-c", 1),
            ],
        )
    }

    /// The failover takes the first available destination.
    #[test]
    fn the_failover_takes_the_first_available_target() {
        let mut g = group(SelectionPolicy::FailoverOrdered);
        let t = g.select("client-1", "gw").expect("there is a target");
        assert_eq!(t.id, "a");
    }

    /// The failover skips the destination that is not available.
    #[test]
    fn the_failover_skips_an_unavailable_target() {
        let mut g = group(SelectionPolicy::FailoverOrdered);
        g.record_failure("a");
        let t = g.select("client-1", "gw").expect("there is a target");
        assert_eq!(t.id, "b", "the down target is not chosen");
    }

    /// The rotation hands out in turns and starts over.
    #[test]
    fn the_rotation_advances_and_starts_over() {
        let mut g = group(SelectionPolicy::Rotation);
        let first = g.select("c", "gw").expect("target").id;
        let second = g.select("c", "gw").expect("target").id;
        let third = g.select("c", "gw").expect("target").id;
        let fourth = g.select("c", "gw").expect("target").id;
        assert_eq!(first, "a");
        assert_eq!(second, "b");
        assert_eq!(third, "c");
        assert_eq!(fourth, "a", "the rotation starts over");
    }

    /// The weighted split hands out by weight.
    #[test]
    fn the_weighted_split_hands_out_by_weight() {
        let mut g = RouteGroup::new(
            "stable-model",
            SelectionPolicy::Weighted,
            vec![Target::new("fat", "up-a", 3), Target::new("thin", "up-b", 1)],
        );
        let mut fat = 0;
        let mut thin = 0;
        for _ in 0..8 {
            let t = g.select("c", "gw").expect("target");
            if t.id == "fat" {
                fat += 1;
            } else {
                thin += 1;
            }
        }
        assert_eq!(fat, 6);
        assert_eq!(thin, 2);
    }

    /// In manual mode nothing is chosen on its own.
    #[test]
    fn the_manual_policy_does_not_choose_on_its_own() {
        let mut g = group(SelectionPolicy::Manual);
        assert!(
            g.select("c", "gw").is_none(),
            "without an explicit choice there is no target"
        );
        g.choose_manual("b");
        let t = g.select("c", "gw").expect("target chosen by hand");
        assert_eq!(t.id, "b");
    }

    /// Every attempt leaves an observable trace.
    #[test]
    fn every_attempt_leaves_an_observable_trace() {
        let mut g = group(SelectionPolicy::FailoverOrdered);
        g.select("client-9", "local-gateway");
        let a = &g.attempts()[0];
        assert_eq!(a.client, "client-9");
        assert_eq!(a.gateway, "local-gateway");
        assert_eq!(a.upstream_model, "up-a");
        assert_eq!(a.http_status, 200);
        assert_eq!(a.outcome, AttemptOutcome::Served);
    }

    /// An attempt without a target is recorded too.
    #[test]
    fn an_attempt_without_a_target_is_recorded_too() {
        let mut g = RouteGroup::new("stable-model", SelectionPolicy::Manual, vec![]);
        assert!(g.select("c", "gw").is_none());
        let a = &g.attempts()[0];
        assert_eq!(a.outcome, AttemptOutcome::NoTarget);
        assert_eq!(a.http_status, 503);
    }

    /// A failure leaves the destination unavailable and shows in the attempt.
    #[test]
    fn a_failure_leaves_the_target_unavailable() {
        let mut g = group(SelectionPolicy::FailoverOrdered);
        g.select("c", "gw");
        g.record_failure("a");
        assert!(!g.targets[0].available);
        assert_eq!(g.attempts()[0].outcome, AttemptOutcome::Failed);
        assert_eq!(g.attempts()[0].http_status, 502);
    }
}
