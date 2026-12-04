//! Reading a provider quota response without inventing anything.
//!
//! # ORIGIN (direct port, MIT)
//!
//! | upstream | file | symbol |
//! |---|---|---|
//! | `avensolutions/ai-allowance` | `src/providers/claude.rs` | `UsageData / RateLimits / parse_helper_output` |
//!
//! The attribution is in `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # WHAT IS PORTED (the idea, not the file)
//!
//! 1. **What does not arrive is NOT a zero.** Every field of the response is
//!    optional and a missing field stays "unavailable": a missing percentage
//!    is not 0 % and a missing reset is not "it already reset".
//! 2. **The same information can arrive in two shapes.** The per-model window
//!    comes in a TYPED field and, in what has been seen live, also in a
//!    GENERIC list. The typed one wins and, ONLY if it yields no window at
//!    all, the generic one is used: it is a REPLACEMENT, not a merge (merging
//!    would report the same window twice).
//! 3. **"Not applicable" is not "no data".** When the provider says the plan
//!    does not apply to this session (an API key, a mode without a
//!    subscription), that is a different thing from a network failure: the
//!    first is not retried, the second is.
//! 4. **An empty window is not a window.** It only exists if it carries some
//!    data.
//! 5. **The error is classified by its kind**, not only by its text: a missing
//!    session, a rate limit (with its wait) and "not applicable" are three
//!    different things.
//!
//! # ADAPTATIONS (why this is not a copy)
//!
//! * `chrono` is gone: an ISO-8601 stamp is converted to epoch with local
//!   arithmetic (the daemon does not depend on `chrono`).
//! * `serde::Deserialize` is gone: the reader is tolerant and works on
//!   `serde_json::Value` (the daemon already has it), so a new field from the
//!   provider does not break the read.
//! * the window identifier is the provider's own (Claude, as upstream).
//! * the error messages are VISIBLE text (they end up as the reason of a
//!   refusal) and are in ENGLISH, like the rest of the project.
//! * the module lives in its own file with its own `pub mod`, so the shared
//!   destination module (`quota_guard.rs`) is never edited in place.

use serde_json::Value;

/// A quota window read from the response.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedWindow {
    /// Stable identifier of the window.
    pub id: String,
    /// Label to show.
    pub label: String,
    /// Used percentage, if the response carries one (and it is finite).
    pub used_percent: Option<f64>,
    /// Epoch (seconds) of the reset, if the response carries one.
    pub resets_at: Option<i64>,
    /// Length of the window in seconds, if known.
    pub window_secs: Option<i64>,
}

/// What the response says when it cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The plan does not apply to this session (not a failure: it does not
    /// apply).
    NotApplicable(String),
    /// There is no session, or the token was rejected.
    SessionRequired(String),
    /// The provider asks to slow down.
    RateLimited {
        /// How long the provider asks to wait, if it says so.
        wait_secs: Option<u64>,
        /// The message.
        message: String,
    },
    /// The response carried no usable data (a transient provider failure: it
    /// can be retried).
    NoData(String),
    /// Any other failure.
    Other(String),
}

/// A successful read.
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaReading {
    /// Which account (subscription) the reading belongs to, if the response
    /// says so.
    pub account_key: Option<String>,
    /// The quota windows that were read.
    pub windows: Vec<ParsedWindow>,
}

/// The weekly window.
const WEEK_SECS: i64 = 7 * 24 * 60 * 60;

/// The five hour window.
const FIVE_HOUR_SECS: i64 = 5 * 60 * 60;

/// Reads a quota response.
///
/// Both envelopes are accepted: the helper one (`{"ok": ...}`) and the plain
/// body of the provider.
pub fn read_response(body: &Value) -> Result<QuotaReading, ReadError> {
    if let Some(ok) = body.get("ok").and_then(Value::as_bool) {
        if !ok {
            return Err(error_from_response(body.get("error")));
        }
        let data = body
            .get("data")
            .ok_or_else(|| ReadError::NoData("usage response missing data".to_string()))?;
        return read_data(data);
    }
    if body.get("rate_limits").is_some() || body.get("rateLimits").is_some() {
        return read_data(body);
    }
    Err(ReadError::NoData(
        "usage response contained no recognizable windows".to_string(),
    ))
}

/// Reads the quota data of the response.
fn read_data(data: &Value) -> Result<QuotaReading, ReadError> {
    // When the provider says the plan limits do not apply to this session
    // (an API key, a mode without a subscription) that is NOT the same as a
    // network failure: there is nothing to retry.
    if data.get("rate_limits_available").and_then(Value::as_bool) == Some(false) {
        return Err(ReadError::NotApplicable(
            "plan rate limits do not apply to this session".to_string(),
        ));
    }
    // The provider returns null when its own read of the endpoint failed
    // (timeout, network or rate limit): that one is transient.
    let limits = data
        .get("rate_limits")
        .or_else(|| data.get("rateLimits"))
        .filter(|v| !v.is_null())
        .ok_or_else(|| ReadError::NoData("usage endpoint returned no data".to_string()))?;

    let mut windows = Vec::new();

    // The weekly window. If it is not in its own field, it is looked up in
    // the generic list (the same information, another shape).
    let weekly = limits
        .get("seven_day")
        .or_else(|| limits.get("sevenDay"))
        .filter(|v| !v.is_null());
    match weekly {
        Some(w) => {
            if has_data(w) {
                windows.push(window("claude:overall", "Claude", w, Some(WEEK_SECS)));
            }
        }
        None => {
            if let Some(l) = limits
                .get("limits")
                .and_then(Value::as_array)
                .and_then(|ls| ls.iter().find(|l| is_kind(l, "weekly_all")))
            {
                windows.push(window("claude:overall", "Claude", l, Some(WEEK_SECS)));
            }
        }
    }

    // The five hour window.
    let five = limits
        .get("five_hour")
        .or_else(|| limits.get("fiveHour"))
        .filter(|v| !v.is_null());
    if let Some(f) = five {
        if has_data(f) {
            windows.push(window("claude:5h", "Claude 5h", f, Some(FIVE_HOUR_SECS)));
        }
    }

    // The per-model windows. The TYPED field wins; the GENERIC list is used
    // only if the typed one yields nothing (it is a replacement, not a
    // merge: merging would report the same window twice).
    let mut per_model = false;
    if let Some(models) = limits.get("model_scoped").and_then(Value::as_array) {
        for m in models {
            let Some(name) = m
                .get("display_name")
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty())
            else {
                continue;
            };
            windows.push(window(
                &format!("claude:model:{}", slug(name)),
                &format!("Claude {name}"),
                m,
                Some(WEEK_SECS),
            ));
            per_model = true;
        }
    }
    if !per_model {
        if let Some(ls) = limits.get("limits").and_then(Value::as_array) {
            for l in ls {
                if !is_kind(l, "weekly_scoped") {
                    continue;
                }
                let Some(name) = l
                    .get("scope")
                    .and_then(|s| s.get("model"))
                    .and_then(|m| m.get("display_name"))
                    .and_then(Value::as_str)
                    .filter(|n| !n.is_empty())
                else {
                    continue;
                };
                windows.push(window(
                    &format!("claude:model:{}", slug(name)),
                    &format!("Claude {name}"),
                    l,
                    Some(WEEK_SECS),
                ));
            }
        }
    }

    if windows.is_empty() {
        return Err(ReadError::NoData(
            "usage response contained no recognizable windows".to_string(),
        ));
    }
    Ok(QuotaReading {
        account_key: data
            .get("subscription_type")
            .and_then(Value::as_str)
            .map(str::to_string),
        windows,
    })
}

/// Builds a window out of one piece of the response.
fn window(id: &str, label: &str, data: &Value, window_secs: Option<i64>) -> ParsedWindow {
    ParsedWindow {
        id: id.to_string(),
        label: label.to_string(),
        used_percent: used_percent(data),
        resets_at: resets_at(data),
        window_secs,
    }
}

/// The used percentage, if the response carries one as a FINITE number.
///
/// The typed shape calls it `utilization` and the generic one `percent`: the
/// same magnitude with two names.
///
/// A number that is not finite (NaN, infinity) is not a percentage: it is
/// discarded, but the window still exists.
fn used_percent(data: &Value) -> Option<f64> {
    data.get("utilization")
        .or_else(|| data.get("percent"))
        .and_then(Value::as_f64)
        .filter(|u| u.is_finite())
}

/// The epoch of the reset, if the response carries a readable stamp.
fn resets_at(data: &Value) -> Option<i64> {
    data.get("resets_at")
        .and_then(Value::as_str)
        .and_then(parse_iso_epoch)
}

/// Does the piece carry ANY data? (the field is present, even if its value
/// is useless)
fn has_data(data: &Value) -> bool {
    data.get("utilization").is_some_and(|u| !u.is_null())
        || data.get("percent").is_some_and(|u| !u.is_null())
        || data.get("resets_at").is_some_and(|s| !s.is_null())
}

/// Is this element of the generic list of the requested kind?
fn is_kind(element: &Value, kind: &str) -> bool {
    element.get("kind").and_then(Value::as_str) == Some(kind)
}

/// The short identifier of a name: lowercase, alphanumerics and dashes.
#[must_use]
pub fn slug(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// The epoch (seconds) of an ISO-8601 stamp, or `None` if it cannot be read.
///
/// Accepts `YYYY-MM-DDTHH:MM:SS` with an optional fraction and with `Z` or
/// a `+HH:MM` / `-HH:MM` offset.
#[must_use]
pub fn parse_iso_epoch(text: &str) -> Option<i64> {
    let t = text.trim();
    if t.len() < 19 {
        return None;
    }
    let year = t.get(0..4)?.parse::<i64>().ok()?;
    let month = t.get(5..7)?.parse::<u32>().ok()?;
    let day = t.get(8..10)?.parse::<u32>().ok()?;
    let hour = t.get(11..13)?.parse::<i64>().ok()?;
    let minute = t.get(14..16)?.parse::<i64>().ok()?;
    let second = t.get(17..19)?.parse::<i64>().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    if t.as_bytes()[10] != b'T' && t.as_bytes()[10] != b' ' {
        return None;
    }
    let mut epoch = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
    // The offset: whatever the stamp does not carry is ignored.
    let rest = &t[19..];
    let rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if let Some(sign) = rest.chars().next() {
        if sign == '+' || sign == '-' {
            let hours: i64 = rest.get(1..3)?.parse().ok()?;
            let minutes: i64 = rest.get(4..6).unwrap_or("00").parse().ok()?;
            let offset = hours * 3600 + minutes * 60;
            epoch += if sign == '+' { -offset } else { offset };
        }
    }
    Some(epoch)
}

/// The days since 1970-01-01 (civil algorithm, no dependencies).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp as i64 + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The failure the response describes when the helper says it failed.
fn error_from_response(error: Option<&Value>) -> ReadError {
    let Some(e) = error else {
        return ReadError::Other("usage helper failed".to_string());
    };
    let message = e
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("usage helper failed")
        .to_string();
    match e.get("kind").and_then(Value::as_str) {
        Some("sign_in_required") => ReadError::SessionRequired(message),
        Some("rate_limited") => ReadError::RateLimited {
            wait_secs: e.get("retry_after_secs").and_then(Value::as_u64),
            message,
        },
        _ => classify_message(&message),
    }
}

/// Classifies the failure by its text when it carries no kind.
fn classify_message(message: &str) -> ReadError {
    let m = message.to_ascii_lowercase();
    if m.contains("auth")
        || m.contains("login")
        || m.contains("sign in")
        || m.contains("sign-in")
        || m.contains("api key")
        || m.contains("credential")
    {
        ReadError::SessionRequired(message.to_string())
    } else if m.contains("rate limit") || m.contains("429") {
        ReadError::RateLimited {
            wait_secs: None,
            message: message.to_string(),
        }
    } else {
        ReadError::Other(message.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_weekly_window_is_read_from_the_typed_shape() {
        let body = json!({
            "ok": true,
            "data": {
                "subscription_type": "max",
                "rate_limits": {
                    "seven_day": {"utilization": 63.0, "resets_at": "2026-11-23T00:00:00Z"}
                }
            }
        });
        let reading = read_response(&body).unwrap();
        assert_eq!(reading.account_key.as_deref(), Some("max"));
        assert_eq!(reading.windows.len(), 1);
        let w = &reading.windows[0];
        assert_eq!(w.id, "claude:overall");
        assert_eq!(w.label, "Claude");
        assert_eq!(w.used_percent, Some(63.0));
        assert_eq!(w.resets_at, Some(1_795_392_000));
        assert_eq!(w.window_secs, Some(WEEK_SECS));
    }

    #[test]
    fn the_generic_shape_replaces_the_typed_one_and_is_not_merged() {
        // Both shapes arrive: the typed one wins and the generic one is NOT
        // added on top.
        let body = json!({
            "rate_limits": {
                "seven_day": {"utilization": 10.0},
                "model_scoped": [{"display_name": "Fable", "utilization": 26.0}],
                "limits": [
                    {"kind": "weekly_scoped", "percent": 77.0,
                     "scope": {"model": {"display_name": "Fable"}}}
                ]
            }
        });
        let reading = read_response(&body).unwrap();
        let per_model: Vec<&ParsedWindow> = reading
            .windows
            .iter()
            .filter(|w| w.id.starts_with("claude:model:"))
            .collect();
        assert_eq!(per_model.len(), 1, "the same window cannot show up twice");
        assert_eq!(per_model[0].id, "claude:model:fable");
        assert_eq!(per_model[0].used_percent, Some(26.0));
    }

    #[test]
    fn the_generic_shape_is_used_when_the_typed_one_yields_nothing() {
        let body = json!({
            "rate_limits": {
                "model_scoped": [{"utilization": 26.0}],
                "limits": [
                    {"kind": "weekly_scoped", "percent": 77.0,
                     "scope": {"model": {"display_name": "Fable"}}}
                ]
            }
        });
        let reading = read_response(&body).unwrap();
        assert_eq!(reading.windows.len(), 1);
        assert_eq!(reading.windows[0].id, "claude:model:fable");
        assert_eq!(reading.windows[0].used_percent, Some(77.0));
    }

    #[test]
    fn a_missing_percentage_is_not_a_zero() {
        let body = json!({
            "rate_limits": {"five_hour": {"resets_at": "2026-11-16T07:00:00Z"}}
        });
        let reading = read_response(&body).unwrap();
        let w = &reading.windows[0];
        assert_eq!(w.id, "claude:5h");
        assert_eq!(w.used_percent, None);
        assert_ne!(w.used_percent, Some(0.0));
        assert_eq!(w.resets_at, Some(1_794_812_400));
        assert_eq!(w.window_secs, Some(FIVE_HOUR_SECS));
    }

    #[test]
    fn a_window_without_data_does_not_exist() {
        let body = json!({
            "rate_limits": {
                "seven_day": {"utilization": null, "resets_at": null},
                "five_hour": {"utilization": null, "resets_at": null}
            }
        });
        let error = read_response(&body).unwrap_err();
        assert!(matches!(error, ReadError::NoData(_)), "{error:?}");
    }

    #[test]
    fn not_applicable_is_not_the_same_as_no_data() {
        let not_applicable = json!({
            "ok": true,
            "data": {"rate_limits_available": false, "rate_limits": null}
        });
        assert!(matches!(
            read_response(&not_applicable).unwrap_err(),
            ReadError::NotApplicable(_)
        ));
        let no_data = json!({
            "ok": true,
            "data": {"rate_limits": null}
        });
        assert!(matches!(
            read_response(&no_data).unwrap_err(),
            ReadError::NoData(_)
        ));
    }

    #[test]
    fn the_error_is_classified_by_its_kind() {
        let missing =
            json!({"ok": false, "error": {"kind": "sign_in_required", "message": "no session"}});
        assert!(matches!(
            read_response(&missing).unwrap_err(),
            ReadError::SessionRequired(_)
        ));
        let limited = json!({"ok": false, "error": {"kind": "rate_limited", "message": "slow down", "retry_after_secs": 30}});
        match read_response(&limited).unwrap_err() {
            ReadError::RateLimited { wait_secs, .. } => assert_eq!(wait_secs, Some(30)),
            other => panic!("expected a rate limit: {other:?}"),
        }
        // Without a kind it is deduced from the text.
        let by_text = json!({"ok": false, "error": {"message": "login required"}});
        assert!(matches!(
            read_response(&by_text).unwrap_err(),
            ReadError::SessionRequired(_)
        ));
    }

    #[test]
    fn an_iso_stamp_becomes_an_epoch() {
        assert_eq!(parse_iso_epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso_epoch("2026-11-16T07:00:00Z"), Some(1_794_812_400));
        assert_eq!(parse_iso_epoch("2026-11-16T00:00:00Z"), Some(1_794_787_200));
        // With an offset: the same local hour is another instant.
        assert_eq!(
            parse_iso_epoch("2026-11-16T18:00:00+02:00"),
            Some(1_794_844_800)
        );
        // What cannot be read is not invented.
        assert_eq!(parse_iso_epoch("not a date"), None);
        assert_eq!(parse_iso_epoch("2026-13-16T07:00:00Z"), None);
        assert_eq!(parse_iso_epoch(""), None);
    }
}
