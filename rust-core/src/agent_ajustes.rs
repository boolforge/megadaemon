// ! The adjustments that the agent APPLIES BY ITSELF: bounded, reversible
// ! and written down.
//!
// ! MEASURED (2026-12-04, the boss): "apply the improvement adjustments
// ! yourself instead of me doing it by hand". Until now the learning note
//! of `agent_mejora` only PROPOSED in text: nobody applied a single
// ! proposal and there was no way back.
//!
// ! What this module does in every cycle:
//!
// !   1. READS the queue: which tasks failed and with which error.
// !   2. CLASSIFIES every error in a pattern (timeout, network, quota,
//!      permission, missing, other).
// !   3. PROPOSES a change of knob ONLY for the patterns that a knob can
// !      really fix: a timeout is fixed with more time, a permission is
// !      NOT fixed with a knob and the engine says so.
//!   4. APPLIES at most `auto_mejora.max_cambios` changes, each one
// !      validated, with a cooldown per knob, never on a key that the user
// !      edited by hand and never on a vetoed key.
// !   5. WRITE every change down (from, to, why, when) so that it can be
// !      reverted, and ROLLS BACK the last batch by itself when the failure
//!      rate gets worse.
//!
// ! The engine never invents: without failures in the window there is no
// ! proposal, and a knob only goes back toward its factory value when its
//! pattern disappeared.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

// / One cycle at a time (the background cycle and a task can be asked at once).
static LOCK: Mutex<()> = Mutex::new(());

// / Now (epoch seconds).
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// / The directory of the learning notes (the same knob as the notes).
fn directory() -> String {
    crate::effective_config::string_de("auto_mejora.directorio", "agent/learning")
}

// / The file with the history, the vetoes and the last batch.
fn state_path() -> PathBuf {
    PathBuf::from(format!(
        "{}/{}/tuning.json",
        crate::cockpit_server::state_dir(),
        directory()
    ))
}

// / The state on disk: the history, the vetoes and the last batch.
fn read_state() -> Value {
    match std::fs::read_to_string(state_path()) {
        Ok(txt) => serde_json::from_str::<Value>(&txt).unwrap_or_else(|_| json!({})),
        Err(_) => json!({}),
    }
}

// / Writes the state (atomic, 0600).
fn write_state(state: &Value) -> Result<(), String> {
    let txt = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    crate::util_fs::write_atomic(&state_path(), txt.as_bytes(), 0o600)
}

/// Whether the agent applies its own adjustments (`tuning.auto_apply`).
fn auto_apply() -> bool {
    crate::effective_config::bool_de("tuning.auto_apply", true)
}

/// The minimum number of failures of a pattern to act (`tuning.min_failures`).
fn min_failures() -> usize {
    crate::effective_config::u64_de("tuning.min_failures", 3).max(1) as usize
}

/// The step of the multiplicative adjustments (`tuning.step_pct`).
fn step_pct() -> u64 {
    crate::effective_config::u64_de("tuning.step_pct", 25).clamp(5, 100)
}

// / The minimum time between two adjustments of the same knob, in seconds
/// (`tuning.cooldown_min`).
fn cooldown_s() -> u64 {
    crate::effective_config::u64_de("tuning.cooldown_min", 30).saturating_mul(60)
}

// / How long a reversed knob is not touched again, in seconds
/// (`tuning.veto_min`).
fn veto_s() -> u64 {
    crate::effective_config::u64_de("tuning.veto_min", 240).saturating_mul(60)
}

/// The ceiling of the timeout of the provider (`tuning.timeout_max_s`).
fn timeout_max() -> u64 {
    crate::effective_config::u64_de("tuning.timeout_max_s", 180).clamp(10, 600)
}

/// The ceiling of the retries of the provider (`tuning.retries_max`).
fn retries_max() -> u64 {
    crate::effective_config::u64_de("tuning.retries_max", 5).clamp(0, 10)
}

// / Whether the engine rolls back a batch that made things worse
/// (`tuning.rollback_if_worse`).
fn rollback_if_worse() -> bool {
    crate::effective_config::bool_de("tuning.rollback_if_worse", true)
}

// / How much worse the failure rate has to get to roll back, as a fraction
/// (`tuning.worse_margin_pct`).
fn worse_margin() -> f64 {
    crate::effective_config::u64_de("tuning.worse_margin_pct", 10) as f64 / 100.0
}

// / The window of failures that the engine looks at, in seconds
/// (`tuning.window_min`).
fn window_s() -> u64 {
    crate::effective_config::u64_de("tuning.window_min", 60)
        .max(1)
        .saturating_mul(60)
}

// / The minimum number of finished tasks to evaluate a batch
/// (`tuning.min_samples`).
fn min_samples() -> usize {
    crate::effective_config::u64_de("tuning.min_samples", 5).max(1) as usize
}

/// How many entries of the history are kept (`tuning.history_max`).
fn history_max() -> usize {
    crate::effective_config::u64_de("tuning.history_max", 100).max(10) as usize
}

// / The limits of the engine: read from the knobs, so that the plan can be
// / built and tested without the configuration.
#[derive(Clone, Debug)]
pub struct Limits {
    // / The minimum number of failures of a pattern to act.
    pub min_failures: usize,
    // / The step of the multiplicative adjustments (percent).
    pub step_pct: u64,
    // / The ceiling of the timeout of the provider (seconds).
    pub timeout_max: u64,
    // / The ceiling of the retries of the provider.
    pub retries_max: u64,
    // / The minimum number of finished tasks to evaluate a batch.
    pub min_samples: usize,
    // / The window of failures that the engine looks at (minutes).
    pub window_min: u64,
}

// / The limits that the knobs say right now.
fn limits() -> Limits {
    Limits {
        min_failures: min_failures(),
        step_pct: step_pct(),
        timeout_max: timeout_max(),
        retries_max: retries_max(),
        min_samples: min_samples(),
        window_min: window_s() / 60,
    }
}

// / The pattern of an error: what kind of failure it is.
pub fn pattern_of(error: &str) -> &str {
    let e = error.to_lowercase();
    if e.contains("timeout") || e.contains("timed out") || e.contains("deadline") {
        "timeout"
    } else if e.contains("429")
        || e.contains("quota")
        || e.contains("rate limit")
        || e.contains("insufficient balance")
        || e.contains("payment")
    {
        "quota"
    } else if e.contains("connection")
        || e.contains("dns")
        || e.contains("unreachable")
        || e.contains("reset")
        || e.contains("refused")
        || e.contains("tls")
        || e.contains("network")
    {
        "network"
    } else if e.contains("permission")
        || e.contains("denied")
        || e.contains("forbidden")
        || e.contains("401")
        || e.contains("403")
    {
        "permission"
    } else if e.contains("not found")
        || e.contains("missing")
        || e.contains("404")
        || e.contains("invalid")
    {
        "missing"
    } else if e.trim().is_empty() {
        "unknown"
    } else {
        "other"
    }
}

// / Whether a knob can fix the pattern.  The engine says NO when it cannot:
// /a permission is not fixed with a timeout.
pub fn knob_can_fix(pattern: &str) -> bool {
    matches!(pattern, "timeout" | "network")
}

// / Whether a retry can fix the pattern.  A permission, a missing input or an
// / error nobody knows repeat the same way: the retry only runs the doomed job
/// again, so the queue stops retrying it (`cola.max_attempts`).
pub fn retry_is_useless(pattern: &str) -> bool {
    matches!(pattern, "permission" | "missing" | "other")
}

// / What failed in the window, for one pattern.
#[derive(Clone, Debug, Default)]
pub struct Evidence {
    // /The pattern (timeout, network, quota, permission, missing, other).
    pub pattern: String,
    // / How many tasks failed with it.
    pub failures: usize,
    // / The kinds of the tasks that failed.
    pub kinds: Vec<String>,
    // / Up to three examples of the error (shortened).
    pub examples: Vec<String>,
}

// / The failures of the queue in the last window, by pattern.
pub fn evidence() -> BTreeMap<String, Evidence> {
    let cutoff = now().saturating_sub(window_s());
    let queue = crate::task_scheduler::list_json();
    let tasks = queue["tasks"].as_array().cloned().unwrap_or_default();
    let mut out: BTreeMap<String, Evidence> = BTreeMap::new();
    for t in &tasks {
        let Some(error) = t["error"].as_str() else {
            continue;
        };
        if error.trim().is_empty() {
            continue;
        }
        let ts = t["finished_at"]
            .as_u64()
            .or_else(|| t["started_at"].as_u64())
            .unwrap_or_else(|| t["created_at"].as_u64().unwrap_or(0));
        if ts < cutoff {
            continue;
        }
        let p = pattern_of(error);
        let ev = out.entry(p.to_string()).or_insert_with(|| Evidence {
            pattern: p.to_string(),
            ..Default::default()
        });
        ev.failures += 1;
        let kind = t["kind"].as_str().unwrap_or("?").to_string();
        if !ev.kinds.contains(&kind) {
            ev.kinds.push(kind);
        }
        if ev.examples.len() < 3 {
            let short: String = error.chars().take(160).collect();
            if !ev.examples.contains(&short) {
                ev.examples.push(short);
            }
        }
    }
    out
}

/// The tasks that finished in `[from, to)` and how many of them failed.
fn window_stats(from: u64, to: u64) -> (usize, usize) {
    let queue = crate::task_scheduler::list_json();
    let tasks = queue["tasks"].as_array().cloned().unwrap_or_default();
    let mut total = 0usize;
    let mut failed = 0usize;
    for t in &tasks {
        let Some(ts) = t["finished_at"].as_u64() else {
            continue;
        };
        if ts < from || ts >= to {
            continue;
        }
        total += 1;
        let state = t["state"].as_str().unwrap_or("");
        let has_error = t["error"]
            .as_str()
            .map(|e| !e.trim().is_empty())
            .unwrap_or(false);
        if state == "failed" || has_error {
            failed += 1;
        }
    }
    (total, failed)
}

/// One step UP, bounded by `max`.  `None` when it is already at the top.
pub fn step_up(current: u64, max: u64, pct: u64) -> Option<u64> {
    if current >= max {
        return None;
    }
    let grown = current.saturating_add(current.saturating_mul(pct) / 100);
    let next = grown.max(current.saturating_add(1)).min(max);
    if next > current {
        Some(next)
    } else {
        None
    }
}

/// One step DOWN, never below `floor`.  `None` when it is already there.
pub fn step_down(current: u64, floor: u64, pct: u64) -> Option<u64> {
    if current <= floor {
        return None;
    }
    let cut = current.saturating_sub(current.saturating_mul(pct) / 100);
    let next = cut.min(current - 1).max(floor);
    if next < current {
        Some(next)
    } else {
        None
    }
}

/// The nested JSON of a dotted key (`a.b` becomes `{"a":{"b":...}}`).
pub fn nest(key: &str, value: Value) -> Value {
    let mut root = json!({});
    let parts: Vec<&str> = key.split('.').collect();
    let mut cur = root.as_object_mut().expect("an empty object is an object");
    for (i, p) in parts.iter().enumerate() {
        if i + 1 == parts.len() {
            cur.insert((*p).to_string(), value.clone());
        } else {
            cur.insert((*p).to_string(), json!({}));
            cur = cur
                .get_mut(*p)
                .and_then(|v| v.as_object_mut())
                .expect("the key was just inserted");
        }
    }
    root
}

/// Merges `add` into `base` (deep), so that two keys of the same section
// / travel together in ONE write.
pub fn merge_into(base: &mut Value, add: &Value) {
    if let (Some(b), Some(a)) = (base.as_object_mut(), add.as_object()) {
        for (k, v) in a {
            match b.get_mut(k) {
                Some(existing) if existing.is_object() && v.is_object() => {
                    merge_into(existing, v);
                }
                _ => {
                    b.insert(k.clone(), v.clone());
                }
            }
        }
    }
}

// / The entries of the history.
fn history(state: &Value) -> Vec<Value> {
    state["history"].as_array().cloned().unwrap_or_default()
}

// / Whether the engine changed this key and the change is still in force.
fn engine_changed(state: &Value, key: &str) -> bool {
    history(state)
        .iter()
        .any(|e| e["key"].as_str() == Some(key) && e["reverted_at"].is_null())
}

// / The moment of the last change of the engine to this key.
fn last_change_ts(state: &Value, key: &str) -> Option<u64> {
    history(state)
        .iter()
        .filter(|e| e["key"].as_str() == Some(key) && e["reverted_at"].is_null())
        .filter_map(|e| e["ts"].as_u64())
        .max()
}

// / Whether the key was adjusted too recently.
fn in_cooldown(state: &Value, key: &str) -> bool {
    match last_change_ts(state, key) {
        Some(t) => t.saturating_add(cooldown_s()) > now(),
        None => false,
    }
}

// / Whether the key is vetoed right now.
fn vetoed(state: &Value, key: &str) -> bool {
    state["veto"][key]["until"]
        .as_u64()
        .map(|u| u > now())
        .unwrap_or(false)
}

// / A change of knob that the engine makes (or is about to make).
#[derive(Clone, Debug, Default)]
pub struct Change {
    // / The dotted key of the knob.
    pub key: String,
    // / The value it had.
    pub from: Value,
    // / The value it has after the change.
    pub to: Value,
    // / Why (the measured fact that leads to it).
    pub reason: String,
    // / Where it comes from.
    pub source: String,
    // / The pattern that caused it.
    pub pattern: String,
}

// / What the engine would apply right now.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    // / The changes that pass every guard.
    pub proposals: Vec<crate::auto_config::Propuesta>,
    // / The pattern of every proposal (the same order).
    pub patterns: Vec<String>,
    // / What was discarded and why.
    pub skipped: Vec<Value>,
    // / The patterns that no knob can fix.
    pub no_knob: Vec<Value>,
}

// / What the plan is built from (so that it can be tested without the queue
// / and without the configuration).
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    // / The failures of the window, by pattern.
    pub evidence: BTreeMap<String, Evidence>,
    // / The state on disk (history, vetoes, batch).
    pub state: Value,
    // / The keys that the user edited by hand (the engine never touches them).
    pub edited: Vec<String>,
    // / The factory configuration (the floor of every knob).
    pub factory: Value,
    // /How many tasks finished in the window.
    pub finished: usize,
    // / The timeout of the provider right now.
    pub timeout_now: u64,
    // / The retries of the provider right now.
    pub retries_now: u64,
    /// The attempts a queued task gets right now (`cola.max_attempts`).
    pub max_attempts_now: u64,
}

// / Pushes a proposal when every guard lets it through.
fn propose(p: &mut Plan, inp: &Inputs, c: Change) {
    let key = c.key.as_str();
    if inp.edited.iter().any(|k| k == key) {
        p.skipped.push(json!({
            "key": key,
            "reason": "the user edited this key by hand: the engine never touches it",
        }));
        return;
    }
    if vetoed(&inp.state, key) {
        p.skipped
            .push(json!({"key": key, "reason": "the key is vetoed"}));
        return;
    }
    if in_cooldown(&inp.state, key) {
        p.skipped.push(json!({
            "key": key,
            "reason": "the key was adjusted recently (cooldown)",
        }));
        return;
    }
    p.proposals.push(crate::auto_config::Propuesta {
        key: c.key,
        value: c.to,
        reason: c.reason,
        source: c.source,
        evidence: None,
    });
    p.patterns.push(c.pattern);
}

// / Builds the plan from the evidence: what a knob can fix, bounded by the
// / ceilings, and what no knob can fix (reported, never invented).
pub fn build_plan(inp: &Inputs, lim: &Limits) -> Plan {
    let mut p = Plan::default();
    let timeouts = inp.evidence.get("timeout").map(|e| e.failures).unwrap_or(0);
    let networks = inp.evidence.get("network").map(|e| e.failures).unwrap_or(0);
    let calm = timeouts == 0 && networks == 0 && inp.finished >= lim.min_samples;

    // The patterns that NO knob can fix: the engine says so, it does not invent.
    for e in inp.evidence.values() {
        if e.failures >= lim.min_failures && !knob_can_fix(&e.pattern) {
            p.no_knob.push(json!({
                "pattern": e.pattern.clone(),
                "failures": e.failures,
                "kinds": e.kinds.clone(),
                "example": e.examples.first().cloned().unwrap_or_default(),
                "reason": if retry_is_useless(&e.pattern) {
                    "no knob fixes this pattern: it needs a fix in the job or in the executor (the engine only stops wasting retries on it)"
                } else {
                    "no knob fixes this pattern: it needs a fix in the job or in the executor"
                },
            }));
        }
    }

    // 1) The timeout of the provider.
    let timeout_floor = inp.factory["proveedores"]["timeout_s"]
        .as_u64()
        .unwrap_or(45);
    if timeouts >= lim.min_failures {
        match step_up(inp.timeout_now, lim.timeout_max, lim.step_pct) {
            Some(next) => propose(
                &mut p,
                inp,
                Change {
                    key: "proveedores.timeout_s".to_string(),
                    from: json!(inp.timeout_now),
                    to: json!(next),
                    reason: format!(
                        "{} task(s) failed with a timeout in the last {} min: raise the provider timeout from {}s to {}s (ceiling {}s)",
                        timeouts, lim.window_min, inp.timeout_now, next, lim.timeout_max
                    ),
                    source: crate::auto_config::ERRORES.to_string(),
                    pattern: "timeout".to_string(),
                },
            ),
            None => p.skipped.push(json!({
                "key": "proveedores.timeout_s",
                "reason": format!("it is already at the ceiling ({}s)", lim.timeout_max),
            })),
        }
    } else if calm
        && inp.timeout_now > timeout_floor
        && engine_changed(&inp.state, "proveedores.timeout_s")
    {
        if let Some(next) = step_down(inp.timeout_now, timeout_floor, lim.step_pct) {
            propose(
                &mut p,
                inp,
                Change {
                    key: "proveedores.timeout_s".to_string(),
                    from: json!(inp.timeout_now),
                    to: json!(next),
                    reason: format!(
                        "no timeout in the last {} min: bring the provider timeout back from {}s to {}s (the factory value is {}s)",
                        lim.window_min, inp.timeout_now, next, timeout_floor
                    ),
                    source: crate::auto_config::USO.to_string(),
                    pattern: "calm".to_string(),
                },
            );
        }
    }

    // 2) The retries of the provider (only what is retried: transport, 5xx
    // and timeouts).
    let retries_floor = inp.factory["proveedores"]["reintentos"]
        .as_u64()
        .unwrap_or(2);
    let timeout_at_top = timeouts >= lim.min_failures && inp.timeout_now >= lim.timeout_max;
    if networks >= lim.min_failures || timeout_at_top {
        let why = if networks >= lim.min_failures {
            format!(
                "{} task(s) failed with a network error in the last {} min",
                networks, lim.window_min
            )
        } else {
            format!(
                "{} task(s) failed with a timeout in the last {} min and the timeout is at its ceiling",
                timeouts, lim.window_min
            )
        };
        match step_up(inp.retries_now, lim.retries_max, 0) {
            Some(next) => propose(
                &mut p,
                inp,
                Change {
                    key: "proveedores.reintentos".to_string(),
                    from: json!(inp.retries_now),
                    to: json!(next),
                    reason: format!(
                        "{}: raise the retries of the provider from {} to {} (ceiling {})",
                        why, inp.retries_now, next, lim.retries_max
                    ),
                    source: crate::auto_config::ERRORES.to_string(),
                    pattern: "network".to_string(),
                },
            ),
            None => p.skipped.push(json!({
                "key": "proveedores.reintentos",
                "reason": format!("it is already at the ceiling ({})", lim.retries_max),
            })),
        }
    } else if calm
        && inp.retries_now > retries_floor
        && engine_changed(&inp.state, "proveedores.reintentos")
    {
        if let Some(next) = step_down(inp.retries_now, retries_floor, 0) {
            propose(
                &mut p,
                inp,
                Change {
                    key: "proveedores.reintentos".to_string(),
                    from: json!(inp.retries_now),
                    to: json!(next),
                    reason: format!(
                        "no network error and no timeout in the last {} min: bring the retries of the provider back from {} to {} (the factory value is {})",
                        lim.window_min, inp.retries_now, next, retries_floor
                    ),
                    source: crate::auto_config::USO.to_string(),
                    pattern: "calm".to_string(),
                },
            );
        }
    }

    // 3) The attempts of the queue: a failure that repeats with the same
    // pattern is DETERMINISTIC (a permission, a missing input, an error
    // nobody knows): a retry does not fix it, it only runs the doomed job
    // again.  The queue stops retrying, down to ONE attempt; when the
    // pattern disappears it goes back to the factory value.
    let deterministas: usize = inp
        .evidence
        .iter()
        .filter(|(name, _)| retry_is_useless(name))
        .map(|(_, e)| e.failures)
        .sum();
    let attempts_floor = 1u64;
    let attempts_factory = inp.factory["cola"]["max_attempts"].as_u64().unwrap_or(2);
    let calma_determinista = deterministas == 0 && inp.finished >= lim.min_samples;
    if deterministas >= lim.min_failures {
        if inp.max_attempts_now > attempts_floor {
            propose(
                &mut p,
                inp,
                Change {
                    key: "cola.max_attempts".to_string(),
                    from: json!(inp.max_attempts_now),
                    to: json!(inp.max_attempts_now - 1),
                    reason: format!(
                        "{} task(s) failed with an error that a retry cannot fix (a permission, a missing input or an unknown error) in the last {} min: the queue stops retrying them (from {} to {} attempt(s))",
                        deterministas,
                        lim.window_min,
                        inp.max_attempts_now,
                        inp.max_attempts_now - 1
                    ),
                    source: crate::auto_config::ERRORES.to_string(),
                    pattern: "deterministic".to_string(),
                },
            );
        } else {
            p.skipped.push(json!({
                "key": "cola.max_attempts",
                "reason": "it is already at the floor (one attempt: a task has to run at least once)",
            }));
        }
    } else if calma_determinista
        && inp.max_attempts_now < attempts_factory
        && engine_changed(&inp.state, "cola.max_attempts")
    {
        propose(
            &mut p,
            inp,
            Change {
                key: "cola.max_attempts".to_string(),
                from: json!(inp.max_attempts_now),
                to: json!(inp.max_attempts_now + 1),
                reason: format!(
                    "no failure that a retry cannot fix in the last {} min: the queue retries again (from {} to {} attempt(s), the factory value is {})",
                    lim.window_min,
                    inp.max_attempts_now,
                    inp.max_attempts_now + 1,
                    attempts_factory
                ),
                source: crate::auto_config::USO.to_string(),
                pattern: "calm".to_string(),
            },
        );
    }
    p
}

// / The plan of this cycle, from the real queue and the real configuration.
pub fn plan() -> Plan {
    let ts = now();
    let (finished, _failed) = window_stats(ts.saturating_sub(window_s()), ts);
    let inp = Inputs {
        evidence: evidence(),
        state: read_state(),
        edited: crate::auto_config::claves_editadas(),
        factory: crate::effective_config::por_defecto(),
        finished,
        timeout_now: crate::effective_config::u64_de("proveedores.timeout_s", 45),
        retries_now: crate::effective_config::u64_de("proveedores.reintentos", 2),
        max_attempts_now: crate::effective_config::u64_de("cola.max_attempts", 2).max(1),
    };
    build_plan(&inp, &limits())
}

// / Writes a change down in the history (and the state to disk).
fn record(state: &mut Value, c: &Change, cycle: u64) {
    if !state["history"].is_array() {
        state["history"] = json!([]);
    }
    let entry = json!({
        "ts": now(),
        "cycle": cycle,
        "key": c.key.clone(),
        "from": c.from.clone(),
        "to": c.to.clone(),
        "reason": c.reason.clone(),
        "source": c.source.clone(),
        "pattern": c.pattern.clone(),
        "reverted_at": Value::Null,
    });
    if let Some(list) = state["history"].as_array_mut() {
        list.push(entry);
    }
    let _ = write_state(state);
}

/// Keeps the last `tuning.history_max` entries of the history.
fn trim_history(state: &mut Value) {
    let max = history_max();
    let Some(list) = state["history"].as_array_mut() else {
        return;
    };
    if list.len() > max {
        let excess = list.len() - max;
        list.drain(0..excess);
    }
}

/// A key that was reverted is not touched again for `tuning.veto_min`.
fn veto(state: &mut Value, key: &str, ts: u64, reason: &str) {
    let until = ts.saturating_add(veto_s());
    state["veto"][key] = json!({
        "until": until,
        "until_date": crate::agent_digest::fecha(until as i64),
        "reason": reason,
    });
}

// / Marks the entries as reverted.
fn mark_reverted(state: &mut Value, entries: &[Value], ts: u64, by: &str) {
    let Some(list) = state["history"].as_array_mut() else {
        return;
    };
    for e in list.iter_mut() {
        let hit = entries
            .iter()
            .any(|x| x["key"] == e["key"] && x["ts"] == e["ts"] && x["to"] == e["to"]);
        if hit && e["reverted_at"].is_null() {
            e["reverted_at"] = json!(ts);
            e["reverted_by"] = json!(by);
        }
    }
}

/// What to write to undo `entries` (the oldest `from` of every key) and
// / what is skipped: a key whose value is no longer the one the engine left
// / belongs to someone else now and is NOT touched.
pub fn restore_plan(
    entries: &[Value],
    current: &BTreeMap<String, Value>,
) -> (BTreeMap<String, Value>, Vec<Value>) {
    let mut target: BTreeMap<String, Value> = BTreeMap::new();
    let mut last_to: BTreeMap<String, Value> = BTreeMap::new();
    for e in entries {
        let key = e["key"].as_str().unwrap_or("").to_string();
        if key.is_empty() {
            continue;
        }
        target
            .entry(key.clone())
            .or_insert_with(|| e["from"].clone());
        last_to.insert(key, e["to"].clone());
    }
    let mut out: BTreeMap<String, Value> = BTreeMap::new();
    let mut skipped: Vec<Value> = Vec::new();
    for (k, v) in target {
        match (current.get(&k), last_to.get(&k)) {
            (Some(cur), Some(last)) if cur == last => {
                out.insert(k, v);
            }
            (Some(_), _) => skipped.push(json!({
                "key": k,
                "reason": "the value is no longer the one the engine left: it is not reverted",
            })),
            (None, _) => skipped.push(json!({
                "key": k,
                "reason": "the key is not in the configuration anymore",
            })),
        }
    }
    (out, skipped)
}

/// Undoes `entries`: every key goes back to the value it had before the
// /oldest entry of the list.
fn restore(state: &mut Value, entries: &[Value], ts: u64, by: &str, reason: &str) -> Value {
    let mut current: BTreeMap<String, Value> = BTreeMap::new();
    for e in entries {
        if let Some(k) = e["key"].as_str() {
            if !k.is_empty() && !current.contains_key(k) {
                current.insert(
                    k.to_string(),
                    crate::effective_config::valor(k).unwrap_or(Value::Null),
                );
            }
        }
    }
    let (target, skipped) = restore_plan(entries, &current);
    let mut restored: Vec<Value> = Vec::new();
    let mut errors: Vec<Value> = Vec::new();
    if !target.is_empty() {
        let mut cambios = json!({});
        for (k, v) in &target {
            merge_into(&mut cambios, &nest(k, v.clone()));
        }
        match crate::effective_config::validar(&cambios) {
            Err(e) => errors.push(json!({"error": e})),
            Ok(()) => match crate::effective_config::escribir(&cambios) {
                Err(e) => errors.push(json!({"error": e})),
                Ok(_) => {
                    for (k, v) in &target {
                        let from = current.get(k).cloned().unwrap_or(Value::Null);
                        restored.push(json!({"key": k, "from": from, "to": v}));
                        crate::webui::anotar_cambio(k, &format!("{} -> {}", from, v), reason, by);
                        veto(state, k, ts, reason);
                    }
                    mark_reverted(state, entries, ts, by);
                }
            },
        }
    }
    json!({"restored": restored, "skipped": skipped, "errors": errors})
}

// / Evaluates the last batch: when the failure rate got worse, the batch is
// / rolled back by itself.
fn evaluate(state: &mut Value, ts: u64) -> Value {
    if !rollback_if_worse() {
        return json!({
            "ok": true,
            "evaluated": false,
            "reason": "the automatic rollback is off (tuning.rollback_if_worse)",
        });
    }
    if !state["batch"].is_object() || state["batch"]["evaluated"].as_bool().unwrap_or(true) {
        return json!({"ok": true, "evaluated": false, "reason": "there is no batch to evaluate"});
    }
    let batch_ts = state["batch"]["ts"].as_u64().unwrap_or(0);
    let before_total = state["batch"]["before"]["total"].as_u64().unwrap_or(0) as usize;
    let before_failed = state["batch"]["before"]["failed"].as_u64().unwrap_or(0) as usize;
    let (after_total, after_failed) = window_stats(batch_ts, ts);
    let need = min_samples();
    let before_rate = if before_total > 0 {
        before_failed as f64 / before_total as f64
    } else {
        0.0
    };
    let after_rate = if after_total > 0 {
        after_failed as f64 / after_total as f64
    } else {
        0.0
    };
    let measured = json!({
        "before": {"total": before_total, "failed": before_failed, "rate": before_rate},
        "after": {"total": after_total, "failed": after_failed, "rate": after_rate},
        "margin": worse_margin(),
    });
    if before_total < need || after_total < need {
        if ts.saturating_sub(batch_ts) > 86_400 {
            state["batch"]["evaluated"] = json!(true);
            state["batch"]["result"] = json!("not enough samples");
            return json!({
                "ok": true,
                "evaluated": false,
                "reason": "not enough samples to evaluate the batch",
                "measured": measured,
            });
        }
        return json!({
            "ok": true,
            "evaluated": false,
            "pending": true,
            "reason": "not enough samples yet",
            "measured": measured,
        });
    }
    let worse = after_rate > before_rate + worse_margin();
    state["batch"]["evaluated"] = json!(true);
    state["batch"]["result"] = json!(if worse { "worse" } else { "same or better" });
    if !worse {
        return json!({"ok": true, "evaluated": true, "worse": false, "measured": measured});
    }
    let cycle = state["batch"]["cycle"].as_u64().unwrap_or(0);
    let entries: Vec<Value> = history(state)
        .into_iter()
        .filter(|e| e["cycle"].as_u64().unwrap_or(0) == cycle && e["reverted_at"].is_null())
        .collect();
    let out = restore(
        state,
        &entries,
        ts,
        "auto",
        "the failure rate got worse after the batch: rolled back by the engine",
    );
    json!({
        "ok": true,
        "evaluated": true,
        "worse": true,
        "measured": measured,
        "rollback": out,
    })
}

// / One cycle: the engine of configurations, the evaluation of the last batch
// / and the adjustments of the patterns.
pub fn ciclo() -> Value {
    let _guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    if !crate::agent_mejora::activo() {
        return json!({
            "ok": true,
            "skipped": true,
            "applied": 0,
            "reason": "the auto-improvement is off (auto_mejora.activo)",
        });
    }
    if !auto_apply() {
        return json!({
            "ok": true,
            "skipped": true,
            "applied": 0,
            "reason": "the automatic adjustments are off (tuning.auto_apply)",
        });
    }
    let mut state = read_state();
    let ts = now();
    let cycle = state["cycle"].as_u64().unwrap_or(0) + 1;
    state["cycle"] = json!(cycle);
    let before = window_stats(ts.saturating_sub(window_s()), ts);
    let mut changes: Vec<Value> = Vec::new();
    let mut errors: Vec<Value> = Vec::new();

    // 1) The engine of configurations (usage, experience, errors, research).
    // Its changes are written down here too, so that everything the engine
    // did can be reverted from ONE place.
    let auto = crate::auto_config::aplicar();
    if let Some(list) = auto["changes"].as_array() {
        for c in list {
            let key = c["key"].as_str().unwrap_or("").to_string();
            if key.is_empty() {
                continue;
            }
            let cambio = Change {
                key,
                from: c["from"].clone(),
                to: c["to"].clone(),
                reason: c["reason"].as_str().unwrap_or("").to_string(),
                source: "auto_config".to_string(),
                pattern: String::new(),
            };
            record(&mut state, &cambio, cycle);
            changes.push(c.clone());
        }
    }

    // 2) The evaluation of the last batch: rollback when it got worse.
    let evaluation = evaluate(&mut state, ts);

    // 3) The adjustments of the patterns.
    let p = plan();
    let max = crate::effective_config::u64_de("auto_mejora.max_cambios", 5).max(1) as usize;
    for (i, prop) in p.proposals.iter().enumerate().take(max) {
        let cambios = nest(&prop.key, prop.value.clone());
        if let Err(e) = crate::effective_config::validar(&cambios) {
            errors.push(json!({"key": prop.key.clone(), "error": e}));
            continue;
        }
        let from = crate::effective_config::valor(&prop.key).unwrap_or(Value::Null);
        match crate::effective_config::escribir(&cambios) {
            Ok(_) => {
                let cambio = Change {
                    key: prop.key.clone(),
                    from: from.clone(),
                    to: prop.value.clone(),
                    reason: prop.reason.clone(),
                    source: prop.source.clone(),
                    pattern: p.patterns.get(i).cloned().unwrap_or_default(),
                };
                record(&mut state, &cambio, cycle);
                crate::webui::anotar_cambio(
                    &cambio.key,
                    &format!("{} -> {}", cambio.from, cambio.to),
                    &cambio.reason,
                    &cambio.source,
                );
                changes.push(json!({
                    "key": cambio.key,
                    "from": cambio.from,
                    "to": cambio.to,
                    "reason": cambio.reason,
                    "source": cambio.source,
                }));
            }
            Err(e) => errors.push(json!({"key": prop.key.clone(), "error": e})),
        }
    }

    // 4) The batch of this cycle: the baseline to evaluate it later.
    if !changes.is_empty() {
        let keys: Vec<String> = changes
            .iter()
            .filter_map(|c| c["key"].as_str().map(|s| s.to_string()))
            .collect();
        state["batch"] = json!({
            "ts": ts,
            "cycle": cycle,
            "keys": keys,
            "before": {"total": before.0, "failed": before.1},
            "evaluated": false,
        });
    }
    trim_history(&mut state);
    let saved = write_state(&state);
    json!({
        "ok": true,
        "cycle": cycle,
        "applied": changes.len(),
        "changes": changes,
        "errors": errors,
        "proposals": p.proposals.len(),
        "skipped": p.skipped,
        "no_knob": p.no_knob,
        "auto_config": auto,
        "evaluation": evaluation,
        "state_path": state_path().to_string_lossy(),
        "state_saved": saved.is_ok(),
    })
}

/// Undoes the last `n` changes of the engine (by hand).  A key that was
// / reverted by hand is never touched again by the engine.
pub fn revertir(n: usize) -> Value {
    let _guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut state = read_state();
    let ts = now();
    let mut pending: Vec<Value> = history(&state)
        .into_iter()
        .filter(|e| e["reverted_at"].is_null())
        .collect();
    if pending.is_empty() {
        return json!({"ok": true, "reverted": 0, "reason": "there is nothing to revert"});
    }
    let take = n.max(1).min(pending.len());
    let start = pending.len() - take;
    let entries = pending.split_off(start);
    let out = restore(&mut state, &entries, ts, "manual", "reverted by hand");
    let _ = write_state(&state);
    let count = out["restored"].as_array().map(|a| a.len()).unwrap_or(0);
    json!({"ok": true, "reverted": count, "detail": out})
}

/// Vetoes a key: the engine does not touch it for `minutes`.
pub fn vetar(key: &str, minutes: u64, reason: &str) -> Value {
    let _guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    if key.trim().is_empty() || !key.contains('.') {
        return json!({
            "ok": false,
            "error": "the key must be a dotted path (for example proveedores.timeout_s)",
        });
    }
    let mut state = read_state();
    let until = now().saturating_add(minutes.max(1).saturating_mul(60));
    state["veto"][key] = json!({
        "until": until,
        "until_date": crate::agent_digest::fecha(until as i64),
        "reason": reason,
    });
    let saved = write_state(&state);
    crate::webui::anotar_cambio(key, &format!("veto until {}", until), reason, "veto");
    json!({
        "ok": saved.is_ok(),
        "key": key,
        "until": until,
        "until_date": crate::agent_digest::fecha(until as i64),
        "minutes": minutes,
    })
}

// / What the engine would do right now, what it did and what it will not do.
pub fn estado() -> Value {
    let state = read_state();
    let p = plan();
    let ev = evidence();
    json!({
        "ok": true,
        "auto_apply": auto_apply(),
        "window_min": window_s() / 60,
        "min_failures": min_failures(),
        "evidence": ev
            .values()
            .map(|e| {
                json!({
                    "pattern": e.pattern.clone(),
                    "failures": e.failures,
                    "kinds": e.kinds.clone(),
                    "examples": e.examples.clone(),
                })
            })
            .collect::<Vec<Value>>(),
        "proposals": p
            .proposals
            .iter()
            .map(|x| {
                json!({
                    "key": x.key.clone(),
                    "value": x.value.clone(),
                    "reason": x.reason.clone(),
                    "source": x.source.clone(),
                })
            })
            .collect::<Vec<Value>>(),
        "skipped": p.skipped,
        "no_knob": p.no_knob,
        "history": history(&state),
        "veto": state["veto"].clone(),
        "batch": state["batch"].clone(),
        "cycle": state["cycle"].as_u64().unwrap_or(0),
        "state_path": state_path().to_string_lossy(),
    })
}

# [cfg(test)]
mod tests {
    use super::*;

    fn limits() -> Limits {
        Limits {
            min_failures: 3,
            step_pct: 25,
            timeout_max: 180,
            retries_max: 5,
            min_samples: 5,
            window_min: 60,
        }
    }

    fn inputs() -> Inputs {
        Inputs {
            timeout_now: 45,
            retries_now: 2,
            max_attempts_now: 2,
            ..Default::default()
        }
    }

    fn evidence_with(pattern: &str, failures: usize) -> BTreeMap<String, Evidence> {
        let mut m = BTreeMap::new();
        m.insert(
            pattern.to_string(),
            Evidence {
                pattern: pattern.to_string(),
                failures,
                kinds: vec!["code.task".to_string()],
                examples: vec!["boom".to_string()],
            },
        );
        m
    }

    # [test]
    fn the_pattern_comes_from_the_error() {
        assert_eq!(pattern_of("request timeout after 45s"), "timeout");
        assert_eq!(pattern_of("HTTP 429 too many requests"), "quota");
        assert_eq!(pattern_of("connection reset by peer"), "network");
        assert_eq!(pattern_of("permission denied"), "permission");
        assert_eq!(pattern_of("field not found"), "missing");
        assert_eq!(pattern_of(""), "unknown");
        assert_eq!(pattern_of("something else"), "other");
    }

    # [test]
    fn a_knob_only_fixes_what_a_knob_can_fix() {
        assert!(knob_can_fix("timeout"));
        assert!(knob_can_fix("network"));
        assert!(!knob_can_fix("quota"));
        assert!(!knob_can_fix("permission"));
        assert!(!knob_can_fix("missing"));
        assert!(!knob_can_fix("other"));
    }

    # [test]
    fn the_steps_are_bounded() {
        assert_eq!(step_up(45, 180, 25), Some(56));
        assert_eq!(step_up(180, 180, 25), None);
        assert_eq!(step_up(170, 180, 25), Some(180));
        assert_eq!(step_up(2, 5, 0), Some(3));
        assert_eq!(step_up(5, 5, 0), None);
        assert_eq!(step_down(56, 45, 25), Some(45));
        assert_eq!(step_down(45, 45, 25), None);
        assert_eq!(step_down(3, 2, 0), Some(2));
        assert_eq!(step_down(0, 0, 25), None);
    }

    # [test]
    fn the_nested_key_is_the_dotted_path() {
        assert_eq!(nest("a.b", json!(1)), json!({"a": {"b": 1}}));
        assert_eq!(nest("a", json!(2)), json!({"a": 2}));
    }

    # [test]
    fn the_merge_keeps_two_keys_of_the_same_section() {
        let mut base = json!({});
        merge_into(&mut base, &nest("a.x", json!(1)));
        merge_into(&mut base, &nest("a.y", json!(2)));
        assert_eq!(base, json!({"a": {"x": 1, "y": 2}}));
    }

    # [test]
    fn without_failures_there_is_no_proposal() {
        let p = build_plan(&inputs(), &limits());
        assert!(p.proposals.is_empty());
        assert!(p.no_knob.is_empty());
    }

    # [test]
    fn three_timeouts_raise_the_timeout_within_the_ceiling() {
        let mut inp = inputs();
        inp.evidence = evidence_with("timeout", 3);
        let p = build_plan(&inp, &limits());
        assert_eq!(p.proposals.len(), 1);
        assert_eq!(p.proposals[0].key, "proveedores.timeout_s");
        assert_eq!(p.proposals[0].value, json!(56));
    }

    # [test]
    fn a_pattern_that_no_knob_fixes_is_reported_not_invented() {
        let mut inp = inputs();
        inp.evidence = evidence_with("quota", 5);
        let p = build_plan(&inp, &limits());
        assert!(p.proposals.is_empty());
        assert_eq!(p.no_knob.len(), 1);
        assert_eq!(p.no_knob[0]["pattern"], json!("quota"));
    }

    # [test]
    fn a_key_edited_by_hand_is_never_touched() {
        let mut inp = inputs();
        inp.evidence = evidence_with("timeout", 4);
        inp.edited = vec!["proveedores.timeout_s".to_string()];
        let p = build_plan(&inp, &limits());
        assert!(p.proposals.is_empty());
        assert_eq!(p.skipped.len(), 1);
    }

    # [test]
    fn the_timeout_goes_back_when_the_pattern_disappeared() {
        let mut inp = inputs();
        inp.finished = 10;
        inp.timeout_now = 56;
        inp.state = json!({
            "history": [{"key": "proveedores.timeout_s", "from": 45, "to": 56, "ts": 1, "reverted_at": null}]
        });
        let p = build_plan(&inp, &limits());
        assert_eq!(p.proposals.len(), 1);
        assert_eq!(p.proposals[0].value, json!(45));
    }

    # [test]
    fn at_the_ceiling_the_retries_take_over() {
        let mut inp = inputs();
        inp.evidence = evidence_with("timeout", 9);
        inp.timeout_now = 180;
        let p = build_plan(&inp, &limits());
        assert!(p.proposals.iter().all(|x| x.key != "proveedores.timeout_s"));
        assert!(p
            .proposals
            .iter()
            .any(|x| x.key == "proveedores.reintentos"));
        assert_eq!(p.patterns.len(), p.proposals.len());
    }

    # [test]
    fn three_permission_failures_stop_the_retries_of_the_queue() {
        let mut inp = inputs();
        inp.evidence = evidence_with("permission", 3);
        let p = build_plan(&inp, &limits());
        assert_eq!(p.proposals.len(), 1);
        assert_eq!(p.proposals[0].key, "cola.max_attempts");
        assert_eq!(p.proposals[0].value, json!(1));
        // The pattern itself is still reported: no knob FIXES a permission.
        assert_eq!(p.no_knob.len(), 1);
    }

    # [test]
    fn the_queue_never_goes_below_one_attempt() {
        let mut inp = inputs();
        inp.evidence = evidence_with("missing", 5);
        inp.max_attempts_now = 1;
        let p = build_plan(&inp, &limits());
        assert!(p.proposals.iter().all(|x| x.key != "cola.max_attempts"));
        assert!(p
            .skipped
            .iter()
            .any(|s| s["key"] == json!("cola.max_attempts")));
    }

    # [test]
    fn a_quota_failure_is_not_deterministic() {
        let mut inp = inputs();
        inp.evidence = evidence_with("quota", 9);
        let p = build_plan(&inp, &limits());
        assert!(p.proposals.iter().all(|x| x.key != "cola.max_attempts"));
        assert_eq!(p.no_knob.len(), 1);
    }

    # [test]
    fn the_retries_of_the_queue_come_back_when_the_pattern_disappeared() {
        let mut inp = inputs();
        inp.finished = 10;
        inp.max_attempts_now = 1;
        inp.state = json!({
            "history": [{"key": "cola.max_attempts", "from": 2, "to": 1, "ts": 1, "reverted_at": null}]
        });
        let p = build_plan(&inp, &limits());
        assert_eq!(p.proposals.len(), 1);
        assert_eq!(p.proposals[0].key, "cola.max_attempts");
        assert_eq!(p.proposals[0].value, json!(2));
    }

    # [test]
    fn the_restore_only_touches_what_the_engine_left() {
        let entries = [
            json!({"key": "k.x", "from": 45, "to": 56, "ts": 1}),
            json!({"key": "k.x", "from": 56, "to": 70, "ts": 2}),
            json!({"key": "k.y", "from": 2, "to": 3, "ts": 2}),
        ];
        let mut current = BTreeMap::new();
        current.insert("k.x".to_string(), json!(70));
        current.insert("k.y".to_string(), json!(9));
        let (target, skipped) = restore_plan(&entries, &current);
        assert_eq!(target.get("k.x"), Some(&json!(45)));
        assert!(!target.contains_key("k.y"));
        assert_eq!(skipped.len(), 1);
    }
}
