//! Quota regime of an account: before delegating, the daemon has to know HOW
//! that account is metered, because one regime and another are measured
//! differently.
//!
//! ORIGIN (reverse-engineering campaign, band 3): `roviix/nexus`,
//! `crates/nexus-accounts/src/usage.rs` — `AccountUsage`, `UsageWindow`,
//! `PlanRegime`, `plan_regime`, `includes_third_party_models`.
//! DESTINATION: `rust-core/src/quota_guard.rs`.
//!
//! THE IDEA (what is transplanted): an account can be in a "legacy" regime
//! (monthly cycle with separate buckets for automatic use and for the API) or
//! in a unified subscription regime (a single bucket, with a short cycle).
//! Measuring the % spent of an account without knowing its regime gives
//! numbers that mean nothing: 90 % of a weekly cycle is not 90 % of a monthly
//! one.
//!
//! The regime is deduced from:
//!
//! * if the account came in through an API key: regime UNKNOWN (no cycle);
//! * if it has separate automatic/API buckets: LEGACY;
//! * if the plan name is one of the old ones (`pro`, `hobby`, `start`...):
//!   LEGACY;
//! * if the plan name is one of the new ones (`plus`, `premium`, `super`)
//!   or starts with `x_`/`grok_`: unified subscription;
//! * if the name is shared (`ultra`, `enterprise`, `team`): it is decided
//!   by the DURATION of the cycle (10 days or less = unified, 20 or more =
//!   legacy).
//!
//! THIS MODULE DOES NOT EDIT `quota_guard.rs`: it is a piece of its own; the
//! shared module calls it.

/// How the quota of an account is metered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regimen {
    /// Monthly cycle with separate buckets (automatic use and API).
    Legacy,
    /// Unified subscription: a single bucket with a short cycle.
    UnifiedSubscription,
    /// It cannot be known (no cycle or no data).
    Unknown,
}

/// Milliseconds in a day.
pub const DAY_MS: i64 = 86_400_000;

/// The quota data of an account, as the provider returns it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Account {
    /// Plan name, exactly as the provider gives it.
    pub plan: Option<String>,
    /// Entry path (`apiKey` if it came in with an API key).
    pub via: Option<String>,
    /// Percentage spent of the automatic-use bucket, if there is one.
    pub auto_percent: Option<f64>,
    /// Percentage spent of the API bucket, if there is one.
    pub api_percent: Option<f64>,
    /// Percentage spent of the total, if there is one.
    pub total_percent: Option<f64>,
    /// Start of the cycle (epoch in milliseconds).
    pub cycle_start: Option<i64>,
    /// End of the cycle (epoch in milliseconds).
    pub cycle_end: Option<i64>,
}

impl Account {
    /// The quota regime of this account.
    pub fn regimen(&self) -> Regimen {
        if self.via.as_deref() == Some("apiKey") {
            return Regimen::Unknown;
        }
        let plan = self
            .plan
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();

        let has_separate_buckets = self.auto_percent.is_some() || self.api_percent.is_some();
        if has_separate_buckets {
            return Regimen::Legacy;
        }

        if matches!(
            plan.as_str(),
            "pro" | "pro_plus" | "pro-plus" | "proplus" | "hobby" | "start" | "free_trial"
        ) {
            return Regimen::Legacy;
        }

        if matches!(plan.as_str(), "plus" | "premium" | "super")
            || plan.starts_with("x_")
            || plan.starts_with("grok_")
        {
            return Regimen::UnifiedSubscription;
        }

        if !plan.is_empty() && self.total_percent.is_some() {
            if let (Some(start), Some(end)) = (self.cycle_start, self.cycle_end) {
                let duration = end.saturating_sub(start);
                if duration > 0 && duration <= 10 * DAY_MS {
                    return Regimen::UnifiedSubscription;
                }
                if duration >= 20 * DAY_MS {
                    return Regimen::Legacy;
                }
            }
        }

        Regimen::Unknown
    }

    /// Whether the account pool includes quota for third-party models.
    ///
    /// `api_line` is the exhaustion threshold of the API bucket (for example
    /// `99.5`). `None` means the usage has not been queried yet.
    pub fn includes_third_party_models(&self, api_line: f64) -> Option<bool> {
        let plan = self
            .plan
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if matches!(plan.as_str(), "free" | "hobby") || plan.starts_with("credit-grant") {
            return Some(false);
        }
        match self.regimen() {
            Regimen::UnifiedSubscription => Some(false),
            Regimen::Legacy => {
                if let Some(percent) = self.api_percent {
                    return Some(percent < api_line);
                }
                if let Some(percent) = self.total_percent {
                    return Some(percent < api_line);
                }
                Some(true)
            }
            Regimen::Unknown => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_with_an_api_key_has_an_unknown_regime() {
        let account = Account {
            via: Some("apiKey".to_string()),
            plan: Some("pro".to_string()),
            ..Account::default()
        };
        assert_eq!(account.regimen(), Regimen::Unknown);
    }

    #[test]
    fn separate_buckets_mean_the_legacy_regime() {
        let account = Account {
            api_percent: Some(12.0),
            ..Account::default()
        };
        assert_eq!(account.regimen(), Regimen::Legacy);
    }

    #[test]
    fn the_plan_names_say_the_regime() {
        let legacy = Account {
            plan: Some("Pro".to_string()),
            ..Account::default()
        };
        assert_eq!(legacy.regimen(), Regimen::Legacy);

        let unified = Account {
            plan: Some("x_premium".to_string()),
            ..Account::default()
        };
        assert_eq!(unified.regimen(), Regimen::UnifiedSubscription);
    }

    #[test]
    fn with_a_shared_name_the_cycle_duration_decides() {
        let weekly = Account {
            plan: Some("ultra".to_string()),
            total_percent: Some(10.0),
            cycle_start: Some(0),
            cycle_end: Some(7 * DAY_MS),
            ..Account::default()
        };
        assert_eq!(weekly.regimen(), Regimen::UnifiedSubscription);

        let monthly = Account {
            plan: Some("ultra".to_string()),
            total_percent: Some(10.0),
            cycle_start: Some(0),
            cycle_end: Some(30 * DAY_MS),
            ..Account::default()
        };
        assert_eq!(monthly.regimen(), Regimen::Legacy);
    }

    #[test]
    fn without_data_no_regime_is_invented() {
        assert_eq!(Account::default().regimen(), Regimen::Unknown);
        assert_eq!(Account::default().includes_third_party_models(99.5), None);
    }

    #[test]
    fn the_unified_subscription_brings_no_third_party_models() {
        let account = Account {
            plan: Some("super".to_string()),
            ..Account::default()
        };
        assert_eq!(account.includes_third_party_models(99.5), Some(false));
    }

    #[test]
    fn the_legacy_regime_looks_at_the_api_bucket() {
        let account = Account {
            plan: Some("pro".to_string()),
            api_percent: Some(50.0),
            ..Account::default()
        };
        assert_eq!(account.includes_third_party_models(99.5), Some(true));

        let exhausted = Account {
            plan: Some("pro".to_string()),
            api_percent: Some(99.9),
            ..Account::default()
        };
        assert_eq!(exhausted.includes_third_party_models(99.5), Some(false));
    }
}
