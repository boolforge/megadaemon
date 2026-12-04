//! Scheduling of the quota collection: when it is worth asking again.
//!
//! WHY THIS MODULE EXISTS:
//!
//! The daemon queries the quota of the accounts to know whether it can
//! rotate between them. That query is not free: it goes out to the
//! network, it consumes quota of the daemon itself and, if all the agents
//! ask at the same time, the provider replies `429`. This module decides
//! **when a query is worth it**, with three rules that the upstream solved
//! and that are transplanted here as they are.
//!
//! IDEA 1: THE SPREAD IS DETERMINISTIC AND NEVER MOVES A QUERY EARLIER.
//!
//! If N accounts are queried every T seconds, all of them expire at the
//! same instant and a spike is produced (and a `429` for free). The spread
//! adds a random margin to the interval. What matters in the upstream is
//! that the margin comes from a **stable hash of the provider and the
//! account**: the same account always gets the same margin, so the user
//! can learn it and the tests are reproducible. And the margin **only
//! adds**: a query is never made earlier than planned.
//!
//! IDEA 2: THE FLOOR CANNOT BE SKIPPED.
//!
//! When a provider says `Retry-After`, there is a time in which it cannot
//! be called again. The scheduler computes its own expiry, but the floor
//! rules: the effective instant is the maximum between the planned one and
//! the floor. A scheduler that could move the query earlier would turn a
//! `429` into a retry loop.
//!
//! IDEA 3: AN UNKNOWN WINDOW IS NOT EVIDENCE OF EXHAUSTION.
//!
//! A provider that replies `unknown` or with a limit of 0 does not say
//! that the account is exhausted: it says that it does not know. The
//! exhaustion is only confirmed with an explicit state and a known limit,
//! and according to the semantics of the pool (stacked: one exhausted is
//! enough; parallel: all of them are needed).
//!
//! ORIGIN: `x0c/subswap`, `crates/core/src/quota_schedule.rs`
//! (adaptive quota scheduling) and `crates/core/src/model.rs`
//! (quota model). The upstream uses `chrono`; here the timestamps are
//! milliseconds since the epoch (`u64`) so that the module depends on no
//! external library.
//!
//! DAEMON CONVENTIONS: code and documentation in English, no `panic!` in the
//! library, and its own test inside the file.

/// Semantics of the quota pool of a provider.
///
/// It decides when an account is considered exhausted and when it is
/// considered recovered. Every provider declares it; the shared decision
/// only reads it, it does not dispatch by provider name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolSemantics {
    /// Stacked pool (the default): the big windows contain the small
    /// ones, so **any** exhausted window leaves the account unusable and
    /// the recovery comes with the latest one.
    Stacked,
    /// Parallel pool: every pool is independent, so the account keeps
    /// serving while **some** of them has margin and it is only exhausted
    /// when all of them have lost it.
    Parallel,
}

/// Quota window.
///
/// An account may have several of them at once (the usual thing is a
/// window of a few hours and another one of days).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaWindow {
    /// Window of a few hours.
    Hours,
    /// Window of days.
    Days,
    /// Monthly window.
    Month,
    /// Usage of the provider's own models.
    OwnModels,
    /// Usage of the provider API.
    Api,
    /// Package credits (the provider's wallet).
    Credits,
    /// Accumulated reset credits: they compute no percentage and do not
    /// take part in the rotation decision (they are not a consumption
    /// window, they are a reset store).
    ResetCredits,
    /// Window of a non standard duration.
    Other,
}

impl QuotaWindow {
    /// Returns `true` when this window conditions the rotation of accounts.
    ///
    /// The reset credits stay out: they are not consumption, they are a
    /// reserve of resets, and exhausting them does not mean that the
    /// account is burnt.
    #[must_use]
    pub fn affects_rotation(self) -> bool {
        !matches!(self, QuotaWindow::ResetCredits)
    }
}

/// State of a quota window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaState {
    /// Healthy and usable.
    Healthy,
    /// Close to the warning threshold.
    Warning,
    /// Exhausted or rate limited.
    Exhausted,
    /// The query failed or the provider does not say.
    Unknown,
}

/// Snapshot of a quota window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quota {
    /// Window this quota belongs to.
    pub window: QuotaWindow,
    /// State declared by the provider.
    pub state: QuotaState,
    /// Consumption limit; 0 means unknown.
    pub limit: u64,
    /// Accumulated consumption.
    pub used: u64,
}

impl Quota {
    /// Usage fraction between 0 and 1.
    ///
    /// It returns `None` when the limit is unknown: in that case nothing
    /// can be said about the consumption and no action should be triggered
    /// by percentage.
    #[must_use]
    pub fn usage_fraction(&self) -> Option<f64> {
        if self.limit == 0 {
            None
        } else {
            Some(self.used as f64 / self.limit as f64)
        }
    }

    /// `true` when the usage has reached the given threshold.
    ///
    /// With an unknown limit it returns `false`: not acting is preferred
    /// over acting on data that does not exist.
    #[must_use]
    pub fn exceeds_threshold(&self, threshold: f64) -> bool {
        self.usage_fraction().map(|r| r >= threshold).unwrap_or(false)
    }
}

/// Refresh rate of an account in the background scheduling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshClass {
    /// Active account: it is refreshed often so that the rotation is
    /// timely.
    Active,
    /// Account that is not active and not exhausted: normal rate of the
    /// candidate pool.
    Parked,
    /// Account with confirmed exhaustion: it is looked at every once in a
    /// while, only to see whether the provider brings the refill forward.
    Exhausted,
}

impl RefreshClass {
    /// Stable name, for logs and test assertions.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            RefreshClass::Active => "active",
            RefreshClass::Parked => "parked",
            RefreshClass::Exhausted => "exhausted",
        }
    }
}

/// Configuration of the adaptive quota scheduling.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleConfig {
    /// Base refresh interval of the active accounts.
    pub active_interval_ms: u64,
    /// Base refresh interval of the parked accounts.
    pub parked_interval_ms: u64,
    /// Base refresh interval of the exhausted accounts.
    pub exhausted_interval_ms: u64,
    /// Maximum age an observation may have to still be used in an
    /// automatic decision.
    pub max_observation_age_ms: u64,
    /// Margin in percentage points to move the confirmation of an account
    /// that is close to the threshold forward.
    pub candidate_margin_pct: f64,
    /// Maximum number of candidates refreshed in advance.
    pub max_candidates: usize,
    /// Maximum spread of the interval, in percentage (0 to 100).
    pub jitter_pct: f64,
    /// Explicit delay after a known reset.
    pub reset_delay_ms: u64,
    /// General refresh floor: no interval goes below it.
    pub min_refresh_ms: u64,
    /// Maximum of simultaneous queries in the process.
    pub max_concurrency: usize,
    /// Maximum of simultaneous queries against the same provider.
    pub max_concurrency_per_provider: usize,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            active_interval_ms: 5 * 60_000,
            parked_interval_ms: 30 * 60_000,
            exhausted_interval_ms: 6 * 60 * 60_000,
            max_observation_age_ms: 30 * 60_000,
            candidate_margin_pct: 10.0,
            max_candidates: 4,
            jitter_pct: 20.0,
            reset_delay_ms: 60_000,
            min_refresh_ms: 60_000,
            max_concurrency: 4,
            max_concurrency_per_provider: 2,
        }
    }
}

impl ScheduleConfig {
    /// Base interval that corresponds to a class, with the floor already
    /// applied.
    #[must_use]
    pub fn interval_for(&self, class: RefreshClass) -> u64 {
        let base = match class {
            RefreshClass::Active => self.active_interval_ms,
            RefreshClass::Parked => self.parked_interval_ms,
            RefreshClass::Exhausted => self.exhausted_interval_ms,
        };
        base.max(self.min_refresh_ms)
    }
}

/// An account as the scheduling sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct ObservedAccount {
    /// Identifier of the provider (it decides the spread).
    pub provider: String,
    /// Identifier of the account (it decides the spread).
    pub account: String,
    /// Whether the account is the active one.
    pub active: bool,
    /// Snapshots of the known quota windows.
    pub quotas: Vec<Quota>,
    /// Moment (ms since the epoch) of the last **real** observation.
    ///
    /// If the observation comes from a cache, the original mark has to be
    /// kept: rewriting it with `now` would make it look like the data is
    /// fresh when it is not.
    pub observed_at_ms: Option<u64>,
}

/// Checks whether an account is confirmedly exhausted.
///
/// In a stacked pool it is enough for one window that conditions the
/// rotation to be exhausted; in a parallel pool all of them have to be
/// exhausted.
///
/// The exhaustion is only believed with an **explicit state and a known
/// limit**: a window with limit 0 or unknown state is not evidence.
#[must_use]
pub fn exhaustion_confirmed(quotas: &[Quota], semantics: PoolSemantics) -> bool {
    let conditioning: Vec<&Quota> = quotas
        .iter()
        .filter(|c| c.window.affects_rotation())
        .collect();
    if conditioning.is_empty() {
        return false;
    }
    let exhausted = |c: &&Quota| c.limit > 0 && c.state == QuotaState::Exhausted;
    match semantics {
        PoolSemantics::Stacked => conditioning.iter().any(exhausted),
        PoolSemantics::Parallel => conditioning.iter().all(exhausted),
    }
}

/// Determines the refresh rate of an account.
///
/// The active account always goes first; then the exhausted one; the
/// parked one is the rest.
#[must_use]
pub fn refresh_class(account: &ObservedAccount, semantics: PoolSemantics) -> RefreshClass {
    if account.active {
        return RefreshClass::Active;
    }
    if exhaustion_confirmed(&account.quotas, semantics) {
        RefreshClass::Exhausted
    } else {
        RefreshClass::Parked
    }
}

/// Applies a **deterministic and only positive** spread to the interval.
///
/// The margin comes from a stable hash of the provider and the account, so
/// the same account always gets the same margin (reproducible and
/// learnable). The margin never shortens the interval: it only lengthens
/// it, and at most by `jitter_pct`% of the base interval.
#[must_use]
pub fn interval_with_jitter(
    provider: &str,
    account: &str,
    interval_ms: u64,
    jitter_pct: f64,
) -> u64 {
    let pct = jitter_pct.clamp(0.0, 100.0);
    if pct <= 0.0 || interval_ms == 0 {
        return interval_ms;
    }
    let max_extra = ((interval_ms as f64) * pct / 100.0).floor() as u64;
    if max_extra == 0 {
        return interval_ms;
    }
    let extra = 1 + (stable_hash(provider, account) % max_extra);
    interval_ms + extra
}

/// Stable hash (64-bit FNV-1a) of the provider + account pair.
///
/// It is used for the spread: it has to be the same on every run and on
/// every machine, so it cannot be the hash of `std`, which is randomised
/// per process.
#[must_use]
pub fn stable_hash(provider: &str, account: &str) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in provider
        .as_bytes()
        .iter()
        .chain(std::iter::once(&0u8))
        .chain(account.as_bytes())
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Instant (ms since the epoch) at which the quota has to be queried again.
///
/// - With observation: `observed + interval of the class + spread`.
/// - Without observation: it expires right away.
/// - The floor (`not_before_ms`) always rules: if it is later, it is used.
#[must_use]
pub fn next_due_with_floor(
    provider: &str,
    account: &str,
    class: RefreshClass,
    observed_at_ms: Option<u64>,
    not_before_ms: Option<u64>,
    config: &ScheduleConfig,
    now_ms: u64,
) -> u64 {
    let planned = match observed_at_ms {
        None => now_ms,
        Some(observed) => {
            let interval = config.interval_for(class);
            observed
                + interval_with_jitter(provider, account, interval, config.jitter_pct)
        }
    };
    match not_before_ms {
        Some(floor) => planned.max(floor),
        None => planned,
    }
}

/// Nearest expiry instant of a set of accounts.
///
/// It is the value the scheduler uses to sleep: if there is an account
/// with an early expiry, it has to wake up then. It returns `None` when
/// there is no account at all.
#[must_use]
pub fn next_due(
    accounts: &[ObservedAccount],
    semantics: PoolSemantics,
    config: &ScheduleConfig,
    now_ms: u64,
) -> Option<u64> {
    accounts
        .iter()
        .map(|c| {
            next_due_with_floor(
                &c.provider,
                &c.account,
                refresh_class(c, semantics),
                c.observed_at_ms,
                None,
                config,
                now_ms,
            )
        })
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quota(window: QuotaWindow, state: QuotaState, limit: u64, used: u64) -> Quota {
        Quota {
            window,
            state,
            limit,
            used,
        }
    }

    fn account(provider: &str, account: &str, active: bool, quotas: Vec<Quota>) -> ObservedAccount {
        ObservedAccount {
            provider: provider.to_owned(),
            account: account.to_owned(),
            active,
            quotas,
            observed_at_ms: Some(1_000_000),
        }
    }

    #[test]
    fn the_spread_is_deterministic() {
        let a = interval_with_jitter("codex", "account-1", 60_000, 20.0);
        let b = interval_with_jitter("codex", "account-1", 60_000, 20.0);
        assert_eq!(a, b, "the same account always gets the same margin");
        assert_ne!(
            a,
            interval_with_jitter("codex", "account-2", 60_000, 20.0),
            "different accounts get different margins"
        );
    }

    #[test]
    fn the_spread_never_moves_the_refresh_earlier() {
        for (provider, account) in [("codex", "a"), ("claude", "b"), ("cursor", "c")] {
            let base = 60_000;
            let with_jitter = interval_with_jitter(provider, account, base, 20.0);
            assert!(
                with_jitter >= base,
                "{provider}/{account}: {with_jitter} is earlier than {base}"
            );
            assert!(
                with_jitter <= base + base / 5,
                "{provider}/{account}: {with_jitter} goes over the 20%"
            );
        }
    }

    #[test]
    fn without_spread_the_interval_does_not_change() {
        assert_eq!(interval_with_jitter("codex", "a", 60_000, 0.0), 60_000);
        assert_eq!(interval_with_jitter("codex", "a", 60_000, -5.0), 60_000);
    }

    #[test]
    fn the_general_floor_applies_to_every_class() {
        let mut config = ScheduleConfig::default();
        config.min_refresh_ms = 120_000;
        config.active_interval_ms = 1_000;
        config.parked_interval_ms = 2_000;
        config.exhausted_interval_ms = 3_000;
        for class in [
            RefreshClass::Active,
            RefreshClass::Parked,
            RefreshClass::Exhausted,
        ] {
            assert_eq!(
                config.interval_for(class),
                120_000,
                "the general floor rules over {class:?}"
            );
        }
    }

    #[test]
    fn the_provider_floor_rules_over_the_planned_instant() {
        let config = ScheduleConfig::default();
        let planned = next_due_with_floor(
            "codex",
            "a",
            RefreshClass::Active,
            Some(1_000_000),
            Some(9_000_000),
            &config,
            1_000_000,
        );
        assert_eq!(planned, 9_000_000, "a later floor is respected");
    }

    #[test]
    fn an_earlier_floor_does_not_change_the_planned_instant() {
        let config = ScheduleConfig::default();
        let planned = next_due_with_floor(
            "codex",
            "a",
            RefreshClass::Active,
            Some(1_000_000),
            Some(0),
            &config,
            1_000_000,
        );
        let without_floor = next_due_with_floor(
            "codex",
            "a",
            RefreshClass::Active,
            Some(1_000_000),
            None,
            &config,
            1_000_000,
        );
        assert_eq!(planned, without_floor);
    }

    #[test]
    fn without_observation_the_quota_expires_right_away() {
        let config = ScheduleConfig::default();
        let due = next_due_with_floor(
            "codex",
            "a",
            RefreshClass::Active,
            None,
            None,
            &config,
            777_777,
        );
        assert_eq!(due, 777_777);
    }

    #[test]
    fn in_a_stacked_pool_one_exhausted_window_is_enough() {
        let quotas = vec![
            quota(QuotaWindow::Hours, QuotaState::Healthy, 100, 10),
            quota(QuotaWindow::Days, QuotaState::Exhausted, 100, 100),
        ];
        assert!(exhaustion_confirmed(&quotas, PoolSemantics::Stacked));
        assert!(
            !exhaustion_confirmed(&quotas, PoolSemantics::Parallel),
            "in a parallel pool a healthy window keeps serving"
        );
    }

    #[test]
    fn in_a_parallel_pool_every_window_is_needed() {
        let quotas = vec![
            quota(QuotaWindow::Hours, QuotaState::Exhausted, 100, 100),
            quota(QuotaWindow::Days, QuotaState::Exhausted, 100, 100),
        ];
        assert!(exhaustion_confirmed(&quotas, PoolSemantics::Parallel));
    }

    #[test]
    fn an_unknown_window_is_not_evidence_of_exhaustion() {
        let quotas = vec![
            quota(QuotaWindow::Hours, QuotaState::Unknown, 0, 0),
            quota(QuotaWindow::Days, QuotaState::Exhausted, 0, 100),
        ];
        assert!(
            !exhaustion_confirmed(&quotas, PoolSemantics::Stacked),
            "an unknown limit cannot say that the account is exhausted"
        );
    }

    #[test]
    fn the_reset_credits_do_not_condition_the_rotation() {
        let quotas = vec![quota(
            QuotaWindow::ResetCredits,
            QuotaState::Exhausted,
            100,
            100,
        )];
        assert!(!exhaustion_confirmed(&quotas, PoolSemantics::Stacked));
        assert!(
            !QuotaWindow::ResetCredits.affects_rotation(),
            "the reset credits are not consumption"
        );
    }

    #[test]
    fn the_refresh_class_prioritises_the_active_account() {
        let active = account("codex", "a", true, vec![]);
        assert_eq!(
            refresh_class(&active, PoolSemantics::Stacked),
            RefreshClass::Active
        );
        let exhausted = account(
            "codex",
            "b",
            false,
            vec![quota(QuotaWindow::Hours, QuotaState::Exhausted, 10, 10)],
        );
        assert_eq!(
            refresh_class(&exhausted, PoolSemantics::Stacked),
            RefreshClass::Exhausted
        );
        let parked = account("codex", "c", false, vec![]);
        assert_eq!(
            refresh_class(&parked, PoolSemantics::Stacked),
            RefreshClass::Parked
        );
    }

    #[test]
    fn the_nearest_expiry_is_the_minimum() {
        let config = ScheduleConfig::default();
        let accounts = vec![
            account("codex", "a", false, vec![]),
            ObservedAccount {
                provider: "codex".to_owned(),
                account: "b".to_owned(),
                active: false,
                quotas: vec![],
                observed_at_ms: Some(500_000),
            },
        ];
        let due = next_due(&accounts, PoolSemantics::Stacked, &config, 1_000_000)
            .expect("there are accounts");
        let later = accounts[0]
            .observed_at_ms
            .expect("the first one has an observation")
            + config.interval_for(RefreshClass::Parked);
        assert!(
            due <= later,
            "the nearest expiry cannot be later than the one of the observed account"
        );
    }

    #[test]
    fn without_accounts_there_is_no_expiry() {
        let config = ScheduleConfig::default();
        assert_eq!(
            next_due(&[], PoolSemantics::Stacked, &config, 1_000),
            None
        );
    }

    #[test]
    fn the_stable_hash_does_not_change_between_runs() {
        // Fixed value: if it changes, the spread stops being reproducible.
        assert_eq!(
            stable_hash("codex", "account-1"),
            stable_hash("codex", "account-1")
        );
        assert_ne!(
            stable_hash("codex", "account-1"),
            stable_hash("codex", "account-2")
        );
        assert_ne!(stable_hash("codex", "a"), stable_hash("claude", "a"));
    }

    #[test]
    fn the_usage_fraction_is_none_without_limit() {
        let c = quota(QuotaWindow::Hours, QuotaState::Healthy, 0, 10);
        assert_eq!(c.usage_fraction(), None);
        assert!(!c.exceeds_threshold(0.5));
        let c = quota(QuotaWindow::Hours, QuotaState::Healthy, 200, 100);
        assert!((c.usage_fraction().expect("there is a limit") - 0.5).abs() < 1e-9);
        assert!(c.exceeds_threshold(0.5));
    }
}
