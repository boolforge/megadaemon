//! Retry policy: which failure is retried, which one is not, and with which
//! delay.
//!
//! The daemon calls LLM providers over HTTP and sometimes fails. The temptation
//! is to always retry, and that is a mistake: a 429 of "you ran out of quota"
//! is not fixed by waiting (retrying burns the budget and the time), a 401 is
//! not either, and a 5xx is. This module separates the three cases and also
//! caps the number of attempts and the delay.
//!
//! Rules:
//!
//! - 429 (rate limit): it is retried ONLY if the reason is transient. If the
//!   provider says that the quota, the invoice or the balance is exhausted, the
//!   failure is PERMANENT and retrying is throwing the budget away.
//! - 408, 409 and 5xx: transient failures, they are retried.
//! - Any other 4xx: it comes from the client, it is not retried.
//! - Network failure or timeout: it is retried if the policy allows it.
//! - The number of attempts and the delay have a cap: the delay grows by powers
//!   of two from the base and the delay the provider asks for (Retry-After) is
//!   respected but with the cap in place, so that a provider cannot keep us
//!   waiting for an hour.
//!
//! The reasons not to retry are looked up in the headers the provider sends
//! (the code or the reason of the rate limit) and also in the JSON body of the
//! response, where they appear as "code", "type" or "reason".
//!
//! Provenance of the idea: MorseWayne/aisub2api, file
//! "crates/aisub2api-providers/src/http.rs" (symbols "should_retry_result",
//! "should_retry_status", "is_non_retryable_rate_limit_headers",
//! "is_non_retryable_rate_limit_error_body"). That repository publishes NO
//! license, so there is no copyright grant: this is NOT a copy, it is a
//! reimplementation of the idea with a different vocabulary and without
//! dependencies.

use std::time::Duration;

/// Default maximum number of attempts before giving up.
pub const MAX_ATTEMPTS: usize = 3;

/// Default base delay between attempts.
pub const BASE_DELAY: Duration = Duration::from_millis(200);

/// Default cap of the delay between attempts.
pub const MAX_DELAY: Duration = Duration::from_secs(5);

/// Values the provider uses to say "there is no quota left".
///
/// They are API codes, not creative text: the list is a protocol fact.
pub const NO_QUOTA_VALUES: &[&str] = &[
    "insufficient_quota",
    "billing",
    "hard_limit",
    "payment_required",
    "quota_exceeded",
    "credit_balance_exhausted",
    "usage_not_included",
];

/// Keys of the JSON body where the provider leaves the reason of the failure.
pub const SIGNAL_KEYS: &[&str] = &["code", "type", "reason"];

/// How the call to the provider failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The provider answered with an HTTP status.
    Status(u16),
    /// Network failure: there was no answer.
    Network,
    /// The call ran out of time.
    Timeout,
}

/// Why it is not retried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The attempts were already used up.
    AttemptsExhausted,
    /// The quota, the invoice or the balance is exhausted: retrying does not
    /// help.
    QuotaExhausted,
    /// The HTTP status comes from the client: retrying gives the same error.
    NonTransientStatus,
    /// The policy has this kind of failure turned off.
    PolicyDisabled,
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AttemptsExhausted => write!(f, "the retries were exhausted"),
            Self::QuotaExhausted => write!(f, "the quota or the balance is exhausted"),
            Self::NonTransientStatus => {
                write!(f, "the error comes from the client and is not transient")
            }
            Self::PolicyDisabled => write!(f, "the policy does not retry this kind of failure"),
        }
    }
}

/// What to do with the failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Retry, waiting this long.
    Retry {
        /// Delay before the next attempt.
        delay: Duration,
    },
    /// Do not retry, and this is the reason.
    DoNotRetry {
        /// Reason of the no-retry.
        reason: Reason,
    },
}

impl Decision {
    /// Whether the decision is to retry.
    pub fn retries(&self) -> bool {
        matches!(self, Self::Retry { .. })
    }
}

/// Retry policy of one call to a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Maximum number of attempts, counting the first one.
    pub max_attempts: usize,
    /// Delay of the first retry.
    pub base_delay: Duration,
    /// Cap of the delay between attempts.
    pub max_delay: Duration,
    /// Whether a 429 with a transient reason is retried.
    pub retry_rate_limit: bool,
    /// Whether a 408, a 409 or a 5xx is retried.
    pub retry_transient: bool,
    /// Whether a network failure is retried.
    pub retry_network: bool,
    /// Whether a timeout is retried.
    pub retry_timeout: bool,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: MAX_ATTEMPTS,
            base_delay: BASE_DELAY,
            max_delay: MAX_DELAY,
            retry_rate_limit: true,
            retry_transient: true,
            retry_network: true,
            retry_timeout: true,
        }
    }
}

impl RetryPolicy {
    /// Delay before the next attempt.
    ///
    /// If the provider asks for a delay (Retry-After), it is respected with the
    /// cap in place. If not, the delay grows by powers of two from the base.
    pub fn delay_between_attempts(&self, attempt: usize, requested: Option<Duration>) -> Duration {
        if let Some(delay) = requested {
            return delay.min(self.max_delay);
        }
        let factor = 1u32 << attempt.saturating_sub(1).min(16);
        let delay = self.base_delay.saturating_mul(factor);
        delay.min(self.max_delay)
    }

    /// Decides what to do with a failure.
    ///
    /// "attempt" is the number of the attempt that just failed (1 is the
    /// first). "signals" are the reasons the provider gives: the codes of the
    /// headers or the ones of the body of the response.
    pub fn decide(
        &self,
        attempt: usize,
        failure: &Failure,
        signals: &[&str],
        requested: Option<Duration>,
    ) -> Decision {
        if attempt >= self.max_attempts {
            return Decision::DoNotRetry {
                reason: Reason::AttemptsExhausted,
            };
        }
        match failure {
            Failure::Status(429) => {
                if !self.retry_rate_limit {
                    return Decision::DoNotRetry {
                        reason: Reason::PolicyDisabled,
                    };
                }
                if contains_no_quota(signals) {
                    return Decision::DoNotRetry {
                        reason: Reason::QuotaExhausted,
                    };
                }
                Decision::Retry {
                    delay: self.delay_between_attempts(attempt, requested),
                }
            }
            Failure::Status(status) => {
                if !is_transient(*status) {
                    return Decision::DoNotRetry {
                        reason: Reason::NonTransientStatus,
                    };
                }
                if !self.retry_transient {
                    return Decision::DoNotRetry {
                        reason: Reason::PolicyDisabled,
                    };
                }
                Decision::Retry {
                    delay: self.delay_between_attempts(attempt, requested),
                }
            }
            Failure::Network => {
                if !self.retry_network {
                    return Decision::DoNotRetry {
                        reason: Reason::PolicyDisabled,
                    };
                }
                Decision::Retry {
                    delay: self.delay_between_attempts(attempt, requested),
                }
            }
            Failure::Timeout => {
                if !self.retry_timeout {
                    return Decision::DoNotRetry {
                        reason: Reason::PolicyDisabled,
                    };
                }
                Decision::Retry {
                    delay: self.delay_between_attempts(attempt, requested),
                }
            }
        }
    }
}

/// Whether the HTTP status is a transient failure.
pub fn is_transient(status: u16) -> bool {
    status == 408 || status == 409 || status == 429 || (500..=599).contains(&status)
}

/// Whether any of the signals says that the quota or the balance is exhausted.
pub fn contains_no_quota(signals: &[&str]) -> bool {
    signals.iter().any(|signal| {
        let signal = signal.trim().to_ascii_lowercase();
        NO_QUOTA_VALUES.iter().any(|value| *value == signal)
    })
}

/// Extracts the failure signals from the JSON body of the response.
///
/// The values of the keys "code", "type" and "reason" are looked up, at any
/// level. It is an approximate reading of the text: if the body is not JSON or
/// does not carry those keys, there are no signals. Whoever already has the
/// parsed body can pass the signals straight to "decide".
pub fn signals_from_body(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in SIGNAL_KEYS {
        let pattern = format!("\"{key}\"");
        let mut start = 0usize;
        while let Some(position) = body[start..].find(&pattern) {
            let absolute = start + position;
            let rest = &body[absolute + pattern.len()..];
            if let Some(after) = rest.trim_start().strip_prefix(':') {
                if let Some(value) = after.trim_start().strip_prefix('"') {
                    if let Some(end) = value.find('"') {
                        let text = value[..end].trim().to_ascii_lowercase();
                        if !text.is_empty() && !out.contains(&text) {
                            out.push(text);
                        }
                    }
                }
            }
            start = absolute + pattern.len();
            if out.len() >= 16 {
                return out;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_429_with_an_exhausted_quota_is_not_retried() {
        let policy = RetryPolicy::default();
        let decision = policy.decide(1, &Failure::Status(429), &["insufficient_quota"], None);
        assert_eq!(
            decision,
            Decision::DoNotRetry {
                reason: Reason::QuotaExhausted
            }
        );
    }

    #[test]
    fn a_transient_429_is_retried() {
        let policy = RetryPolicy::default();
        let decision = policy.decide(1, &Failure::Status(429), &["rate_limit_exceeded"], None);
        assert!(decision.retries());
    }

    #[test]
    fn the_client_errors_are_not_retried() {
        let policy = RetryPolicy::default();
        for status in [400u16, 401, 403, 404, 422] {
            let decision = policy.decide(1, &Failure::Status(status), &[], None);
            assert_eq!(
                decision,
                Decision::DoNotRetry {
                    reason: Reason::NonTransientStatus
                },
                "the status {status} should not be retried"
            );
        }
    }

    #[test]
    fn the_server_errors_are_retried() {
        let policy = RetryPolicy::default();
        for status in [408u16, 409, 500, 502, 503, 504] {
            assert!(
                policy
                    .decide(1, &Failure::Status(status), &[], None)
                    .retries(),
                "the status {status} should be retried"
            );
        }
    }

    #[test]
    fn the_number_of_attempts_is_the_cap() {
        let policy = RetryPolicy::default();
        assert!(policy.decide(1, &Failure::Network, &[], None).retries());
        assert!(policy.decide(2, &Failure::Network, &[], None).retries());
        assert_eq!(
            policy.decide(3, &Failure::Network, &[], None),
            Decision::DoNotRetry {
                reason: Reason::AttemptsExhausted
            }
        );
    }

    #[test]
    fn the_delay_grows_and_has_a_cap() {
        let policy = RetryPolicy::default();
        assert_eq!(
            policy.delay_between_attempts(1, None),
            Duration::from_millis(200)
        );
        assert_eq!(
            policy.delay_between_attempts(2, None),
            Duration::from_millis(400)
        );
        assert_eq!(
            policy.delay_between_attempts(9, None),
            Duration::from_secs(5)
        );
    }

    #[test]
    fn the_requested_delay_is_respected_with_the_cap() {
        let policy = RetryPolicy::default();
        assert_eq!(
            policy.delay_between_attempts(1, Some(Duration::from_secs(1))),
            Duration::from_secs(1)
        );
        assert_eq!(
            policy.delay_between_attempts(1, Some(Duration::from_secs(3600))),
            Duration::from_secs(5)
        );
    }

    #[test]
    fn the_policy_can_turn_off_each_kind_of_failure() {
        let policy = RetryPolicy {
            retry_rate_limit: false,
            retry_transient: false,
            retry_network: false,
            retry_timeout: false,
            ..RetryPolicy::default()
        };
        assert_eq!(
            policy.decide(1, &Failure::Status(429), &[], None),
            Decision::DoNotRetry {
                reason: Reason::PolicyDisabled
            }
        );
        assert_eq!(
            policy.decide(1, &Failure::Status(503), &[], None),
            Decision::DoNotRetry {
                reason: Reason::PolicyDisabled
            }
        );
        assert_eq!(
            policy.decide(1, &Failure::Network, &[], None),
            Decision::DoNotRetry {
                reason: Reason::PolicyDisabled
            }
        );
        assert_eq!(
            policy.decide(1, &Failure::Timeout, &[], None),
            Decision::DoNotRetry {
                reason: Reason::PolicyDisabled
            }
        );
    }

    #[test]
    fn the_signals_come_from_the_body_of_the_response() {
        let body = "{\"error\":{\"code\":\"insufficient_quota\",\"type\":\"billing_error\"}}";
        let signals = signals_from_body(body);
        assert!(signals.contains(&"insufficient_quota".to_string()));
        assert!(signals.contains(&"billing_error".to_string()));
        let views: Vec<&str> = signals.iter().map(|signal| signal.as_str()).collect();
        assert!(contains_no_quota(&views));
    }

    #[test]
    fn a_body_that_gives_nothing_invents_no_signals() {
        assert!(signals_from_body("not json").is_empty());
        assert!(signals_from_body("{\"error\":{}}").is_empty());
    }

    #[test]
    fn the_signals_do_not_need_normalizing_to_detect_the_quota() {
        assert!(contains_no_quota(&["  INSUFFICIENT_QUOTA "]));
        assert!(contains_no_quota(&["credit_balance_exhausted"]));
        assert!(!contains_no_quota(&["rate_limit_exceeded"]));
        assert!(!contains_no_quota(&[]));
    }
}
