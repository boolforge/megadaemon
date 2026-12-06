//! Fusion of ranking signals with RRF (Reciprocal Rank Fusion).
//!
//! WHY THIS MODULE EXISTS:
//!
//! The daemon ranks candidates by several signals at once (semantic,
//! lexical, entity match and recency). Ranking by a single signal is
//! fragile: each one fails in a different scenario. The classic
//! alternative is to add up the scores, but the signals live on
//! incomparable scales (cosine similarities 0..1 against BM25 0..40).
//!
//! RRF avoids that problem: **it only counts the order**, not the
//! magnitude. Every signal contributes `weight / (k + rank)`, so a signal
//! that scores 40 or 0.001 weighs the same when it takes the same
//! position. It is the technique hybrid search engines use to combine
//! BM25 with vectors.
//!
//! THE IDEA THAT SOLVES A REAL PROBLEM OF THE DAEMON: the cold start.
//! A signal may have nothing to contribute (no result of the channel
//! scores above zero). If its weight were left as it was, the sum of the
//! fusion weights would be below one and the dead channels would eat part
//! of the relevance budget. Here the empty channels are detected and
//! their weight is **renormalized** among the ones that do contribute, so
//! the total weight always adds up to one.
//!
//! ORIGIN: `vvooki-sys/loomem`, `loomem-core/src/search/fusion.rs`
//! (RRF fusion), with the recency signal of
//! `loomem-core/src/search/signals/recency.rs` and the weight table of
//! `loomem-core/src/search/query_taxonomy.rs`. Upstream license: the one of
//! the repository (according to the header of the root LICENSE file).
//!
//! ADAPTATIONS TO THE DAEMON:
//!
//! - The channels the daemon does not use were removed (graph edges) and
//!   the "dense" signal is called `dense`, like the rest of the vocabulary.
//! - The weight table goes from `WeightVector` to `Weights` and the query
//!   kinds are named in English.
//! - The upstream computed the raw signals internally; here the caller
//!   provides them already computed (the daemon keeps them in different
//!   systems) and the module takes care of the part that is really
//!   reusable: ranks, active weights, fusion and breakdown.
//!
//! DAEMON CONVENTIONS: code and documentation in English, no `panic!` in the
//! library (everything returns valid values or `Option`), and its own test
//! inside the file.

/// RRF constant `k`.
///
/// 60 is the default value of the literature and the one the upstream uses.
/// It is the "floor" that softens the difference between the first place
/// and the second: with a big `k` the signals look alike to each other;
/// with a small `k` the first place dominates.
pub const RRF_K: f32 = 60.0;

/// Kind of query, which decides how the weight is split between channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QueryKind {
    /// Search for a concrete fact: the semantic and the lexical lead.
    Fact,
    /// Search centred on time: the recency weighs more.
    Temporal,
    /// Search that crosses entities: the entity match weighs more.
    Relational,
    /// Search for what is recent: the recency dominates.
    Recent,
    /// Search for a concrete document.
    Document,
}

/// Weights per channel, normalized to add up to one.
///
/// The raw values are levels (high, medium, low, zero) and they are
/// normalized when the weights are built; what matters is the relative
/// split, not the scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weights {
    /// Weight of the semantic channel (dense).
    pub dense: f32,
    /// Weight of the lexical channel (BM25 and the like).
    pub lexical: f32,
    /// Weight of the entity match channel.
    pub entity: f32,
    /// Weight of the recency channel.
    pub recency: f32,
}

/// High weight level.
const LEVEL_HIGH: f32 = 0.35;
/// Medium weight level.
const LEVEL_MEDIUM: f32 = 0.20;
/// Low weight level.
const LEVEL_LOW: f32 = 0.08;

impl Weights {
    /// Default weights for a kind of query, already normalized.
    ///
    /// Every row adds up to exactly one (within floating point tolerance)
    /// so that the fusion does not depend on the kind of query in the
    /// magnitude, only in the split.
    #[must_use]
    pub fn for_kind(kind: QueryKind) -> Self {
        // MEASURED (2026-12-04): the levels were constants of the module:
        // the split between the channels of the fusion could not be tuned.
        let high =
            crate::effective_config::f64_de("datos.rrf_level_high", LEVEL_HIGH as f64) as f32;
        let medium =
            crate::effective_config::f64_de("datos.rrf_level_medium", LEVEL_MEDIUM as f64) as f32;
        let low = crate::effective_config::f64_de("datos.rrf_level_low", LEVEL_LOW as f64) as f32;
        let raw = match kind {
            // Semantic and lexical high, entity medium, recency low.
            QueryKind::Fact => [high, high, medium, low],
            // Recency carries the temporal signal.
            QueryKind::Temporal => [medium, low, low, medium],
            // Entities lead in relational questions.
            QueryKind::Relational => [medium, low, high, low],
            // Recency dominates; the rest comes along.
            QueryKind::Recent => [low, low, low, high],
            // Looking for a document: semantic and lexical high.
            QueryKind::Document => [high, high, low, low],
        };
        Self::normalized(raw)
    }

    /// Normalises a row of weights so that it adds up to one.
    ///
    /// If the sum is zero (empty row) a row of zeros is returned: a
    /// degenerate but detectable split is better than a division by zero.
    #[must_use]
    pub fn normalized(raw: [f32; 4]) -> Self {
        let sum: f32 = raw.iter().sum();
        if sum <= 0.0 {
            return Self {
                dense: 0.0,
                lexical: 0.0,
                entity: 0.0,
                recency: 0.0,
            };
        }
        Self {
            dense: raw[0] / sum,
            lexical: raw[1] / sum,
            entity: raw[2] / sum,
            recency: raw[3] / sum,
        }
    }
}

/// Raw score of a candidate in every channel.
///
/// The values are the ones each subsystem of the daemon produces (no
/// channel is recomputed here); only their order and whether they are
/// zero matter.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Scores {
    /// Score of the semantic channel.
    pub dense: f32,
    /// Score of the lexical channel.
    pub lexical: f32,
    /// Score of the entity channel.
    pub entity: f32,
    /// Score of the recency channel.
    pub recency: f32,
}

/// Parameters of the fusion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FusionParams {
    /// Current timestamp (Unix seconds), used by the recency.
    pub now_ts: i64,
    /// Time constant of the recency, in days.
    pub recency_tau_days: f64,
    /// RRF constant `k`.
    pub k: f32,
}

impl Default for FusionParams {
    fn default() -> Self {
        Self {
            now_ts: 0,
            recency_tau_days: recency_tau_days(),
            k: crate::effective_config::f64_de("datos.rrf_k", RRF_K as f64) as f32,
        }
    }
}

/// Default tau of the recency signal, in days.
pub const DEFAULT_RECENCY_TAU: f64 = 30.0;

/// The tau of the recency signal (the knob decides it).
fn recency_tau_days() -> f64 {
    crate::effective_config::f64_de("datos.rrf_recency_tau_days", DEFAULT_RECENCY_TAU)
}

/// Seconds per day, to turn the tau into seconds.
const SECONDS_PER_DAY: f64 = 86_400.0;

/// Score and rank of a candidate in a concrete channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelScore {
    /// Position of the candidate in the channel (1 = first) or `None` when
    /// the channel did not pick it up (zero score).
    pub rank: Option<u32>,
    /// Raw score of the channel.
    pub raw: f32,
}

/// Breakdown of a candidate: its position in every channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Breakdown {
    /// Semantic channel.
    pub dense: ChannelScore,
    /// Lexical channel.
    pub lexical: ChannelScore,
    /// Entity channel.
    pub entity: ChannelScore,
    /// Recency channel.
    pub recency: ChannelScore,
}

/// Result of the fusion.
#[derive(Debug, Clone, PartialEq)]
pub struct FusionResult {
    /// Breakdown per candidate, in the **same order** as the input.
    pub breakdowns: Vec<Breakdown>,
    /// Indices of the candidates sorted by descending fused score.
    pub order: Vec<usize>,
    /// Fused score of every candidate, in the input order.
    pub scores: Vec<f32>,
}

/// Which channels are empty (no candidate contributes to them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EmptyChannels {
    dense: bool,
    lexical: bool,
    entity: bool,
    recency: bool,
}

/// Effective weight of every channel after discarding the empty ones.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ActiveWeights {
    dense: f32,
    lexical: f32,
    entity: f32,
    recency: f32,
}

impl ActiveWeights {
    /// Renormalizes the weights leaving the empty channels out.
    ///
    /// If every channel is empty the active weights are zero: the caller
    /// still gets a valid breakdown and can decide on its own what to do.
    fn renormalize(weights: &Weights, empty: EmptyChannels) -> Self {
        let channels = [
            (weights.dense, empty.dense),
            (weights.lexical, empty.lexical),
            (weights.entity, empty.entity),
            (weights.recency, empty.recency),
        ];
        let active_sum: f32 = channels
            .iter()
            .filter(|(_, empty)| !*empty)
            .map(|(weight, _)| *weight)
            .sum();
        let take = |raw: f32, empty: bool| -> f32 {
            if empty || active_sum <= 0.0 {
                0.0
            } else {
                raw / active_sum
            }
        };
        Self {
            dense: take(weights.dense, empty.dense),
            lexical: take(weights.lexical, empty.lexical),
            entity: take(weights.entity, empty.entity),
            recency: take(weights.recency, empty.recency),
        }
    }
}

/// Fuses the candidates with RRF.
///
/// `ids` gives a stable identifier per candidate (in the same order and
/// with the same length as `candidates`): it is the tie breaker, and
/// without it two runs with the same scores could give different orders.
#[must_use]
pub fn fuse(
    candidates: &[Scores],
    ids: &[&str],
    weights: &Weights,
    params: &FusionParams,
) -> FusionResult {
    if candidates.is_empty() {
        return FusionResult {
            breakdowns: Vec::new(),
            order: Vec::new(),
            scores: Vec::new(),
        };
    }

    let dense = dense_vector(candidates);
    let lexical = lexical_vector(candidates);
    let entity = entity_vector(candidates);
    let recency = recency_vector(candidates);

    let dense_ranks = ranks_from_raw(&dense, ids);
    let lexical_ranks = ranks_from_raw(&lexical, ids);
    let entity_ranks = ranks_from_raw(&entity, ids);
    let recency_ranks = ranks_from_raw(&recency, ids);

    let active = ActiveWeights::renormalize(
        weights,
        EmptyChannels {
            dense: all_zero(&dense),
            lexical: all_zero(&lexical),
            entity: all_zero(&entity),
            recency: all_zero(&recency),
        },
    );

    let n = candidates.len();
    let mut scores = vec![0.0f32; n];
    for i in 0..n {
        scores[i] = rrf_term(active.dense, dense_ranks[i], params.k)
            + rrf_term(active.lexical, lexical_ranks[i], params.k)
            + rrf_term(active.entity, entity_ranks[i], params.k)
            + rrf_term(active.recency, recency_ranks[i], params.k);
    }

    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        scores[b]
            .partial_cmp(&scores[a])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| ids[a].cmp(ids[b]))
    });

    let breakdowns = (0..n)
        .map(|i| Breakdown {
            dense: ChannelScore {
                rank: dense_ranks[i],
                raw: dense[i],
            },
            lexical: ChannelScore {
                rank: lexical_ranks[i],
                raw: lexical[i],
            },
            entity: ChannelScore {
                rank: entity_ranks[i],
                raw: entity[i],
            },
            recency: ChannelScore {
                rank: recency_ranks[i],
                raw: recency[i],
            },
        })
        .collect();

    FusionResult {
        breakdowns,
        order,
        scores,
    }
}

/// An RRF term: `weight / (k + rank)`.
///
/// If the channel did not pick the candidate up (`rank` is `None`) the
/// term is zero: RRF treats it as an infinite rank.
fn rrf_term(weight: f32, rank: Option<u32>, k: f32) -> f32 {
    match rank {
        Some(r) => weight / (k + r as f32),
        None => 0.0,
    }
}

/// Computes the position of every candidate in a channel (1 = the best).
///
/// The positions are only given to the candidates with a score above zero:
/// the others do not contribute to that channel and stay with `None`. The
/// ties are broken by ascending identifier, so that the order does not
/// depend on the input order.
fn ranks_from_raw(raw: &[f32], ids: &[&str]) -> Vec<Option<u32>> {
    let n = raw.len();
    let mut indexed: Vec<(usize, f32)> = raw.iter().copied().enumerate().collect();
    indexed.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| ids[a.0].cmp(ids[b.0]))
    });
    let mut ranks: Vec<Option<u32>> = vec![None; n];
    let mut next: u32 = 1;
    for (index, score) in indexed {
        if score > 0.0 {
            ranks[index] = Some(next);
            next += 1;
        }
    }
    ranks
}

/// Checks whether a channel contributes nothing (all the scores are zero).
fn all_zero(raw: &[f32]) -> bool {
    raw.iter().all(|s| *s <= 0.0)
}

/// Vector of scores of the dense channel.
fn dense_vector(candidates: &[Scores]) -> Vec<f32> {
    candidates.iter().map(|c| c.dense).collect()
}

/// Vector of scores of the lexical channel.
fn lexical_vector(candidates: &[Scores]) -> Vec<f32> {
    candidates.iter().map(|c| c.lexical).collect()
}

/// Vector of scores of the entity channel.
fn entity_vector(candidates: &[Scores]) -> Vec<f32> {
    candidates.iter().map(|c| c.entity).collect()
}

/// Vector of scores of the recency channel.
fn recency_vector(candidates: &[Scores]) -> Vec<f32> {
    candidates.iter().map(|c| c.recency).collect()
}

/// Exponential decay of the recency.
///
/// Returns a value in `[0, 1]`: 1 for a candidate with the same timestamp
/// as `now_ts` and 0 for a very old one. Future timestamps are treated as
/// the present instant (they are clipped to zero) instead of scoring
/// above one.
#[must_use]
pub fn recency_decay(timestamp: i64, now_ts: i64, tau_days: f64) -> f32 {
    let tau_seconds = tau_days.max(1e-3) * SECONDS_PER_DAY;
    let delta = ((now_ts - timestamp).max(0)) as f64 / tau_seconds;
    (-delta).exp() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actual_weights() -> Weights {
        Weights::for_kind(QueryKind::Fact)
    }

    fn candidate(dense: f32, lexical: f32, entity: f32, recency: f32) -> Scores {
        Scores {
            dense,
            lexical,
            entity,
            recency,
        }
    }

    #[test]
    fn fusing_without_candidates_gives_an_empty_result() {
        let res = fuse(&[], &[], &actual_weights(), &FusionParams::default());
        assert!(res.breakdowns.is_empty());
        assert!(res.order.is_empty());
        assert!(res.scores.is_empty());
    }

    #[test]
    fn the_weights_of_every_kind_add_up_to_one() {
        for kind in [
            QueryKind::Fact,
            QueryKind::Temporal,
            QueryKind::Relational,
            QueryKind::Recent,
            QueryKind::Document,
        ] {
            let p = Weights::for_kind(kind);
            let sum = p.dense + p.lexical + p.entity + p.recency;
            assert!(
                (sum - 1.0).abs() < 1e-5,
                "the weights of {kind:?} add up to {sum}, they should add up to 1"
            );
        }
    }

    #[test]
    fn an_empty_row_of_weights_is_normalised_to_zeros() {
        let p = Weights::normalized([0.0; 4]);
        assert_eq!(p.dense, 0.0);
        assert_eq!(p.lexical, 0.0);
        assert_eq!(p.entity, 0.0);
        assert_eq!(p.recency, 0.0);
    }

    #[test]
    fn the_ranks_are_given_in_descending_order_and_start_at_one() {
        let ids = ["a", "b", "c", "d"];
        let ranks = ranks_from_raw(&[0.5, 0.9, 0.1, 0.7], &ids);
        assert_eq!(ranks, vec![Some(3), Some(1), Some(4), Some(2)]);
    }

    #[test]
    fn a_candidate_with_a_zero_score_has_no_rank() {
        let ids = ["a", "b", "c", "d"];
        let ranks = ranks_from_raw(&[0.0, 0.5, 0.0, 0.3], &ids);
        assert_eq!(ranks, vec![None, Some(1), None, Some(2)]);
    }

    #[test]
    fn the_ties_are_broken_by_ascending_identifier() {
        let ids = ["zebra", "alfa", "mike"];
        let ranks = ranks_from_raw(&[0.5, 0.5, 0.5], &ids);
        assert_eq!(ranks, vec![Some(3), Some(1), Some(2)]);
    }

    #[test]
    fn an_empty_channel_takes_no_weight() {
        let weights = actual_weights();
        let active = ActiveWeights::renormalize(
            &weights,
            EmptyChannels {
                dense: true,
                lexical: false,
                entity: false,
                recency: false,
            },
        );
        assert_eq!(active.dense, 0.0, "an empty channel contributes no weight");
        let sum = active.dense + active.lexical + active.entity + active.recency;
        assert!(
            (sum - 1.0).abs() < 1e-5,
            "the active weights add up to {sum}, they should add up to 1"
        );
        assert!(
            active.lexical > weights.lexical,
            "the weight of the empty channel is redistributed: {} -> {}",
            weights.lexical,
            active.lexical
        );
    }

    #[test]
    fn when_every_channel_is_empty_the_active_weights_are_zero() {
        let weights = actual_weights();
        let active = ActiveWeights::renormalize(
            &weights,
            EmptyChannels {
                dense: true,
                lexical: true,
                entity: true,
                recency: true,
            },
        );
        let sum = active.dense + active.lexical + active.entity + active.recency;
        assert_eq!(
            sum, 0.0,
            "with no live channel there is no weight to spread"
        );
    }

    #[test]
    fn the_fusion_sorts_by_the_combined_score() {
        let candidates = [
            candidate(0.9, 8.0, 0.0, 0.0),
            candidate(0.1, 0.5, 0.0, 0.0),
            candidate(0.5, 4.0, 0.0, 0.0),
        ];
        let ids = ["a", "b", "c"];
        let res = fuse(
            &candidates,
            &ids,
            &actual_weights(),
            &FusionParams::default(),
        );
        assert_eq!(res.order[0], 0, "the strongest one goes first");
        assert_eq!(*res.order.last().expect("there are candidates"), 1);
    }

    #[test]
    fn the_breakdowns_follow_the_input_order() {
        let candidates = [candidate(0.9, 5.0, 0.0, 0.0), candidate(0.5, 8.0, 0.0, 0.0)];
        let ids = ["alfa", "bravo"];
        let res = fuse(
            &candidates,
            &ids,
            &actual_weights(),
            &FusionParams::default(),
        );
        assert_eq!(res.breakdowns[0].dense.rank, Some(1));
        assert_eq!(res.breakdowns[1].dense.rank, Some(2));
        assert_eq!(res.breakdowns[1].lexical.rank, Some(1));
        assert_eq!(res.breakdowns[0].lexical.rank, Some(2));
    }

    #[test]
    fn a_channel_without_contributions_leaves_the_rank_at_none() {
        let candidates = [candidate(0.9, 5.0, 0.0, 0.0)];
        let ids = ["a"];
        let res = fuse(
            &candidates,
            &ids,
            &actual_weights(),
            &FusionParams::default(),
        );
        assert_eq!(res.breakdowns[0].entity.rank, None);
    }

    #[test]
    fn the_dominant_recency_beats_an_older_candidate() {
        let candidates = [
            candidate(0.9, 8.0, 0.0, 0.01),
            candidate(0.5, 4.0, 0.0, 0.99),
        ];
        let ids = ["old", "new"];
        // With the weights of "Recent" the recency dominates the split.
        let weights = Weights::for_kind(QueryKind::Recent);
        let res = fuse(&candidates, &ids, &weights, &FusionParams::default());
        let pos_new = res.order.iter().position(|&i| ids[i] == "new");
        let pos_old = res.order.iter().position(|&i| ids[i] == "old");
        assert!(
            pos_new < pos_old,
            "the recent candidate must go first: {:?}",
            res.order.iter().map(|&i| ids[i]).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_tie_is_broken_by_the_identifier() {
        let candidates = [candidate(0.5, 5.0, 0.0, 0.0), candidate(0.5, 5.0, 0.0, 0.0)];
        let ids = ["zebra", "alfa"];
        let res = fuse(
            &candidates,
            &ids,
            &actual_weights(),
            &FusionParams::default(),
        );
        assert_eq!(ids[res.order[0]], "alfa");
    }

    #[test]
    fn the_recency_decay_goes_from_one_to_zero() {
        let now = 1_000_000;
        assert!((recency_decay(now, now, 30.0) - 1.0).abs() < 1e-6);
        let one_tau = (DEFAULT_RECENCY_TAU * SECONDS_PER_DAY) as i64;
        let value = recency_decay(now - one_tau, now, DEFAULT_RECENCY_TAU);
        assert!(
            (value - (-1.0f64).exp() as f32).abs() < 1e-6,
            "at one tau the decay is exp(-1): {value}"
        );
        // One year of age with a tau of 30 days: exp(-365/30) ` 5e-6.
        let one_year = 365 * SECONDS_PER_DAY as i64;
        let old = recency_decay(0, one_year, DEFAULT_RECENCY_TAU);
        assert!(old >= 0.0);
        assert!(
            old < 0.01,
            "one year of age is worth {old}, not almost zero"
        );
    }

    #[test]
    fn a_future_timestamp_is_treated_as_the_present() {
        let now = 1_000_000;
        let value = recency_decay(now + 5_000, now, DEFAULT_RECENCY_TAU);
        assert!(
            (value - 1.0).abs() < 1e-6,
            "the future does not score above one: {value}"
        );
    }

    #[test]
    fn the_k_constant_is_the_one_of_the_literature() {
        assert_eq!(RRF_K, 60.0);
    }
}
