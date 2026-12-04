//! Quota retry: tell the request-scoped 429 apart from the account-scoped one.
//!
//! ORIGIN (reverse-engineering campaign, band 3): `dhkts1/tcr`,
//! DESTINATION: `rust-core/src/delegate.rs`.
//!
//! THE IDEA (what is transplanted):
//!
//! 1. **Request-scoped 429 vs account-scoped 429**: when the answer carries NO
//!    guidance (`retry-after`, unified quota state) and the request does NOT
//!    carry the `beta=true` flag (the one the Anthropic SDK sets), the 429
//!    belongs to the REQUEST: retrying with another account fixes nothing.
//!    A call with `beta=true` that gets a 429 without guidance belongs to the
//!    ACCOUNT: it has to rotate to another account.
//! 2. **How many attempts**: the attempts per request are derived from the
//!    number of accounts (sends per account + offline waits), with a minimum
//!    of 1.
//! 3. **How long to wait**: the wait is capped (1 hour at most) and, when it
//!    reaches the cap, a jitter derived from the nanoseconds is subtracted:
//!    otherwise every account comes back at once and the provider falls again.
//! 4. **Wait in line or park it**: a 429 with a short `retry-after` is waited
//!    out in line (up to 15 s and 2 retries per account); the rest parks the
//!    account and moves on to the next one.
//!
//! THIS MODULE DOES NOT EDIT `delegate.rs`: it is a piece of its own; the
//! shared module calls it.

/// Sends to the same account before rotating (transport retries, 429s and 529s
/// included).
pub const MAX_SENDS_PER_ACCOUNT: usize = 9;
/// Offline waits (parked account) allowed per request.
pub const MAX_OFFLINE_WAITS: u32 = 3;
/// Extra attempts per request, apart from the accounts.
pub const EXTRA_ATTEMPTS: usize = 4;
/// Cap of the quota hold, in seconds (1 hour).
pub const MAX_HOLD_SECONDS: i64 = 3600;
/// Cap of the jitter subtracted from a hold at the cap, in seconds.
pub const MAX_HOLD_JITTER: i64 = 90;
/// How many 429s the same account takes.
pub const MAX_429_SAME_ACCOUNT: u32 = 2;
/// Maximum INLINE wait (without parking the account), in seconds.
pub const MAX_INLINE_WAIT: i64 = 15;
/// Base wait when the provider says nothing, in seconds.
pub const SECONDS_WITHOUT_GUIDE: i64 = 15;
/// Maximum jitter when the provider says nothing, in seconds.
pub const MAX_JITTER_WITHOUT_GUIDE: i64 = 5;
/// Cap of the soft exhaustion wait (no guidance + its jitter).
pub const MAX_SOFT_WAIT: i64 = SECONDS_WITHOUT_GUIDE + MAX_JITTER_WITHOUT_GUIDE;

/// How many attempts a request with this number of accounts allows.
pub fn max_attempts_for(accounts: usize) -> usize {
    accounts
        .saturating_mul(MAX_SENDS_PER_ACCOUNT)
        .saturating_add(EXTRA_ATTEMPTS + MAX_OFFLINE_WAITS as usize)
        .max(1)
}

/// The quota hold, with jitter so that the accounts do not fall together.
///
/// `nanos` is the clock part used as the jitter seed: the same instant
/// produces the same wait (reproducible in the tests).
pub fn hold_with_jitter(retry_after: i64, nanos: u32) -> i64 {
    let capped = retry_after.clamp(1, MAX_HOLD_SECONDS);
    if capped < MAX_HOLD_SECONDS {
        return capped;
    }
    let jitter = i64::from(nanos) % (MAX_HOLD_JITTER + 1);
    (capped - jitter).max(1)
}

/// What to do with a 429.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clause429 {
    /// Wait in line (short) and retry with the same account.
    WaitInline(u64),
    /// Park the account and move to the next one.
    Park(u64),
}

/// Classifies a transient 429.
pub fn classify_429(retry_after: Option<i64>, retries: u32, jitter: i64) -> Clause429 {
    match retry_after {
        Some(seconds) => {
            let wait = seconds.clamp(1, 300);
            if retries < MAX_429_SAME_ACCOUNT && wait <= MAX_INLINE_WAIT {
                Clause429::WaitInline(wait as u64)
            } else {
                Clause429::Park(wait as u64)
            }
        }
        None => Clause429::Park((SECONDS_WITHOUT_GUIDE + jitter.max(0)) as u64),
    }
}

/// Does the request carry the `beta=true` flag?
///
/// The Anthropic SDK (the beta namespace) sets it on every Messages call:
/// with that flag, a 429 without guidance belongs to the ACCOUNT.
pub fn has_beta_flag(path_and_query: &str) -> bool {
    path_and_query
        .split_once('?')
        .is_some_and(|(_, query)| query.split('&').any(|part| part == "beta=true"))
}

/// Is the 429 REQUEST-scoped (and not account-scoped)?
///
/// `guided` says whether the answer carries guidance (`retry-after` or the
/// unified quota state). `quota_rejected` says whether the provider stated
/// explicitly that the quota is gone.
pub fn is_request_scoped_429(path_and_query: &str, guided: bool, quota_rejected: bool) -> bool {
    let has_guidance = quota_rejected || guided;
    !has_guidance && !has_beta_flag(path_and_query)
}

/// Whether a soft wait (transient exhaustion) fits, or it is a hard 429.
///
/// `soonest_free_seconds` is when the first account is released.
pub fn soft_wait(soonest_free_seconds: i64, already_waited: bool) -> Option<u64> {
    if already_waited || soonest_free_seconds <= 0 || soonest_free_seconds > MAX_SOFT_WAIT {
        None
    } else {
        Some(soonest_free_seconds as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attempts_grow_with_the_accounts() {
        assert_eq!(max_attempts_for(0), 7);
        assert_eq!(max_attempts_for(1), 16);
        assert_eq!(max_attempts_for(3), 34);
    }

    #[test]
    fn the_hold_is_capped_and_the_jitter_only_acts_at_the_cap() {
        assert_eq!(hold_with_jitter(0, 0), 1);
        assert_eq!(hold_with_jitter(30, 500), 30);
        assert_eq!(hold_with_jitter(9999, 0), MAX_HOLD_SECONDS);
        assert_eq!(hold_with_jitter(9999, 60), MAX_HOLD_SECONDS - 60);
        assert_eq!(hold_with_jitter(9999, 60), 3540);
    }

    #[test]
    fn a_short_429_is_waited_out_in_line() {
        assert_eq!(classify_429(Some(5), 0, 0), Clause429::WaitInline(5));
        assert_eq!(
            classify_429(Some(5), MAX_429_SAME_ACCOUNT, 0),
            Clause429::Park(5)
        );
        assert_eq!(classify_429(Some(60), 0, 0), Clause429::Park(60));
    }

    #[test]
    fn without_guidance_it_is_parked_with_the_base_wait() {
        assert_eq!(classify_429(None, 0, 0), Clause429::Park(15));
        assert_eq!(classify_429(None, 0, 3), Clause429::Park(18));
    }

    #[test]
    fn the_beta_flag_makes_the_429_account_scoped() {
        assert!(is_request_scoped_429("/v1/messages", false, false));
        assert!(!is_request_scoped_429(
            "/v1/messages?beta=true",
            false,
            false
        ));
        assert!(!is_request_scoped_429("/v1/messages", true, false));
        assert!(!is_request_scoped_429("/v1/messages", false, true));
    }

    #[test]
    fn the_soft_wait_fits_only_once() {
        assert_eq!(soft_wait(10, false), Some(10));
        assert_eq!(soft_wait(10, true), None);
        assert_eq!(soft_wait(999, false), None);
        assert_eq!(soft_wait(0, false), None);
    }
}
