//! The PLAN of the PARASITE: the bodies of the pending RPCs, written by the
//! free external LLMs.
//!
//! The spec bundle says WHAT to write (the machine code of the original) and
//! the providers say HOW (a free LLM that reads the disassembly).  This
//! module runs the plan: it builds one prompt per RPC, calls the providers
//! round-robin with a pool of workers, writes every candidate body and
//! reports what every provider answered.
//!
//! THE RULES OF THE ARTIFACTS: a body that already exists is NOT written
//! again (the plan is RESUMABLE), and nothing that exists is ever
//! overwritten: a second run writes the next revision of the file.

use crate::llm;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The options of the plan.
pub struct Options {
    /// The number of workers (the threads that call the providers).
    pub workers: usize,
    /// Whether a body that already exists is written again.
    pub force: bool,
    /// The maximum number of RPCs of the plan.
    pub limit: Option<usize>,
    /// The provider to use (None: every provider whose key is in the
    /// environment, round-robin).
    pub provider: Option<String>,
    /// The model of the provider (None: the default of the provider).
    pub model: Option<String>,
    /// The seconds that a call may take.
    pub timeout_secs: u64,
    /// The seconds that the whole plan may take.
    pub budget_secs: Option<u64>,
    /// The number of example prompts that are written.
    pub examples: usize,
    /// The number of retries of a task whose call failed.
    pub retries: usize,
    /// The queue of the work (the order of the functions of the core).
    pub queue: Option<PathBuf>,
    /// The corpus of the oracle: the expected answer of the original for
    /// every RPC (the prompt carries it and the admission checks it).
    pub corpus: Option<PathBuf>,
    /// The report of the differential gate: the bodies that it rejected and
    /// the exact difference (the prompt carries it and the model fixes it).
    pub feedback: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            workers: 4,
            force: false,
            limit: None,
            provider: None,
            model: None,
            timeout_secs: 180,
            budget_secs: None,
            examples: 3,
            retries: 5,
            queue: None,
            corpus: None,
            feedback: None,
        }
    }
}

/// The kind of the plan: the RPCs of the surface of the original or the
/// functions of the CORE of the app (the bundle of the core has another
/// shape and another prompt).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The RPCs of the surface (the trait of every service).
    Rpc,
    /// The functions of the core of the app (free functions).
    Core,
    /// The scripts that have to become native (the wave of the nativization).
    Script,
}

/// The counters of the run: the retries, the quotas and the bodies that
/// copied the stub of the port.
#[derive(Default)]
pub struct Counters {
    /// The calls that failed and were tried again.
    pub retries: std::sync::atomic::AtomicUsize,
    /// The answers that were a quota (HTTP 429 or 402).
    pub quotas: std::sync::atomic::AtomicUsize,
    /// The bodies that copied the stub of the port (they are NOT bodies).
    pub stub_rejected: std::sync::atomic::AtomicUsize,
    /// The bodies that called themselves (they would recurse forever).
    pub recursive_rejected: std::sync::atomic::AtomicUsize,
    /// The bodies that do not carry the answer that the corpus expects.
    pub corpus_rejected: std::sync::atomic::AtomicUsize,
}

/// The name of a file of the parasite: the characters that are not valid
/// in a path are replaced (the name of a function of Go carries them: the
/// asterisks of the pointer receivers).
///
/// MEASURED (2026-12-18, the run 50402710947): the upload of the artifact of
/// the parasite refused the path of a body whose name had an asterisk ("The
/// path for one of the files in artifact is not valid: contains the following
/// character: Asterisk *"), the upload FAILED and the 66 bodies that the
/// parasite had written were LOST.
pub fn sanitize_file_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        match ch {
            '*' | '?' | ':' | '"' | '<' | '>' | '|' | '\\' | '/' => out.push('_'),
            other => out.push(other),
        }
    }
    out
}

/// The backoff of the retries: 2 s, 4 s, 8 s, 16 s, 32 s (the cap is 60 s).
fn backoff(attempt: usize) -> u64 {
    let step = 2u64 << attempt.saturating_sub(1).min(5);
    step.min(60)
}

/// The marker of the stub of the port: a body that copies it is not a body.
pub const STUB_MARKER: &str = "not ported yet";

/// The gate of the rate limits: a provider that says "please wait N
/// seconds" is not asked again before that time.
struct Gate {
    next: Mutex<HashMap<String, Instant>>,
    /// The providers whose quota is GONE for the day (the free tier of AI
    /// Studio is 500 requests per day per model: the 429 says so and asks
    /// for a wait of hours).
    exhausted: Mutex<std::collections::HashSet<String>>,
    /// The MOMENT the run has to stop (the budget of the parasite).
    ///
    /// MEASURED (2026-12-18, the run 50285957947 of the CI): the budget was
    /// NOT the wall of the run.  A provider that answers 'wait N seconds'
    /// parked a worker for N seconds (the wait of the gate had no
    /// deadline), the job died at its 75-minute timeout and EVERY body was
    /// LOST, because the step that uploads the report comes after the one
    /// that writes the bodies.  The wait of a provider is now bounded by the
    /// deadline of the run: the worker wakes up, sees that the budget is
    /// gone and returns with the tasks it had.
    deadline: Option<Instant>,
}

impl Gate {
    fn new(deadline: Option<Instant>) -> Gate {
        Gate {
            next: Mutex::new(HashMap::new()),
            exhausted: Mutex::new(std::collections::HashSet::new()),
            deadline,
        }
    }

    /// Whether the budget of the run is GONE.
    fn out_of_time(&self) -> bool {
        self.deadline.map(|d| Instant::now() >= d).unwrap_or(false)
    }

    /// The seconds that are left (None when the run has no deadline).
    fn left(&self) -> Option<u64> {
        self.deadline
            .map(|d| d.saturating_duration_since(Instant::now()).as_secs())
    }

    /// Whether the quota of the provider is gone (it answered that it needs
    /// a wait of hours: the free tier of AI Studio spends its 500 requests
    /// per day).
    fn is_exhausted(&self, provider: &str) -> bool {
        self.exhausted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(provider)
    }

    /// Marks the provider as exhausted.
    fn exhaust(&self, provider: &str) {
        self.exhausted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(provider.to_string());
    }

    /// Waits until the provider may be asked again.
    fn wait(&self, provider: &str) {
        loop {
            // MEASURED (2026-12-18): the wait of a provider is bounded by
            // the budget of the run.  Without this, a provider that answers
            // 'wait 3600 seconds' parked the worker for an hour and the CI
            // lost every body it had written.
            if self.out_of_time() {
                return;
            }
            let until = {
                let map = self.next.lock().unwrap_or_else(|e| e.into_inner());
                map.get(provider).copied()
            };
            let Some(until) = until else {
                return;
            };
            let now = Instant::now();
            if now >= until {
                return;
            }
            let mut left = until.saturating_duration_since(now);
            // The nap is never longer than the budget that is left.
            if let Some(remain) = self.left() {
                left = left.min(Duration::from_secs(remain.saturating_add(1)));
            }
            std::thread::sleep(left.min(Duration::from_secs(5)));
        }
    }

    /// The pace of the provider: the next request is at least that many
    /// seconds after the last one (the quota of the free tier of that
    /// provider).
    fn pace(&self, provider: &str, pace: u64) {
        if pace == 0 {
            return;
        }
        let at = Instant::now() + Duration::from_secs(pace);
        let mut map = self.next.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(provider.to_string()).or_insert(at);
        if *entry < at {
            *entry = at;
        }
    }

    /// Blocks the provider for a while.
    fn block(&self, provider: &str, seconds: u64) {
        let until = Instant::now() + Duration::from_secs(seconds);
        let mut map = self.next.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(provider.to_string()).or_insert(until);
        if *entry < until {
            *entry = until;
        }
    }
}

/// A file that does not exist yet: the artifacts are NEVER overwritten, so a
/// second run writes the next revision.
pub fn free_path(path: &Path) -> Result<PathBuf, String> {
    if !path.exists() {
        return Ok(path.to_path_buf());
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("artifact");
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("txt");
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    for revision in 2..10_000 {
        let candidate = parent.join(format!("{stem}.rev{revision}.{extension}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "there is no free name for {} (a thousand revisions already exist)",
        path.display()
    ))
}

/// Runs the plan over the spec bundle and returns the report.
pub fn run(spec: &Path, out_dir: &Path, options: &Options) -> Result<Value, String> {
    let text = std::fs::read_to_string(spec)
        .map_err(|e| format!("the spec bundle {} could not be read: {e}", spec.display()))?;
    let bundle: Value = serde_json::from_str(&text)
        .map_err(|e| format!("the spec bundle {} is not JSON: {e}", spec.display()))?;
    let rows: Vec<Value> = bundle
        .get("rows")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let selected: Vec<&'static llm::Provider> = match &options.provider {
        // The list of the providers (the CI passes one, or several with
        // commas): they answer round-robin.
        Some(list) => {
            let mut out: Vec<&'static llm::Provider> = Vec::new();
            for name in list.split(',').map(|n| n.trim()).filter(|n| !n.is_empty()) {
                let provider = llm::by_name(name)
                    .ok_or_else(|| format!("the provider {name} does not exist"))?;
                if !out.iter().any(|p| p.name == provider.name) {
                    out.push(provider);
                }
            }
            out
        }
        None => llm::available(),
    };
    if selected.is_empty() {
        return Err("no provider can answer: no key is in the environment".to_string());
    }
    let total = options.limit.unwrap_or(rows.len()).min(rows.len());
    // THE KIND: the RPCs of the surface, the functions of the core (the
    // bundle of the core has another shape and another prompt) or the scripts
    // of the nativization (the bundle of the scripts has its own prompt).
    let kind = if rows
        .first()
        .and_then(|row| row.get("kind"))
        .and_then(|v| v.as_str())
        .map(|kind| kind == "shell" || kind == "python")
        .unwrap_or(false)
    {
        Kind::Script
    } else if rows
        .first()
        .and_then(|row| row.get("service"))
        .is_some()
    {
        Kind::Rpc
    } else {
        Kind::Core
    };
    // THE ORDER: the queue of the work is the order of the functions (the
    // ones that the handlers need first and the ones with more callers).
    let order: Vec<usize> = match &options.queue {
        Some(queue) => queue_order(queue, &rows),
        None => (0..rows.len()).collect(),
    };
    // THE CORPUS OF THE ORACLE: the expected answer of the original for
    // every RPC.  The prompt carries it (the model does not have to guess)
    // and the admission checks it (the corpus is the oracle).
    let corpus = match &options.corpus {
        Some(path) => llm::corpus_of(path),
        None => std::collections::BTreeMap::new(),
    };
    let bodies = out_dir.join(match kind {
        Kind::Rpc => "llm_bodies",
        Kind::Core => "core_bodies",
        Kind::Script => "script_bodies",
    });
    // THE FEEDBACK OF THE DIFFERENTIAL GATE: the bodies that it rejected and
    // the exact difference (the parasite is a loop).
    let feedback: std::collections::BTreeMap<String, String> = match &options.feedback {
        Some(path) => feedback_of(path),
        None => std::collections::BTreeMap::new(),
    };
    std::fs::create_dir_all(&bodies).map_err(|e| {
        format!(
            "the directory {} could not be created: {e}",
            bodies.display()
        )
    })?;
    let started = Instant::now();
    let budget = options.budget_secs.map(Duration::from_secs);
    // MEASURED (2026-12-18): the deadline of the run: neither the wait of a
    // provider nor the call of a model can outlive it.
    let gate = Gate::new(budget.map(|b| started + b));
    let counters = Counters::default();
    let results: Mutex<Vec<(usize, Value)>> = Mutex::new(Vec::new());
    let queue: Mutex<VecDeque<usize>> =
        Mutex::new(order.iter().copied().take(total).collect());
    std::thread::scope(|scope| {
        for _ in 0..options.workers.max(1) {
            scope.spawn(|| loop {
                let index = {
                    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                    queue.pop_front()
                };
                let Some(index) = index else {
                    return;
                };
                if let Some(budget) = budget {
                    if started.elapsed() >= budget {
                        return;
                    }
                }
                let row = &rows[index];
                // THE EXPECTED ANSWER OF THE CORPUS for this RPC (the
                // prompt carries it and the admission checks it).
                let expect = corpus.get(
                    row.get("method")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default(),
                );
                // THE PROVIDER: the round-robin starts at the index of the
                // task and skips the providers whose quota is gone.
                let provider = match (0..selected.len())
                    .map(|offset| selected[(index + offset) % selected.len()])
                    .find(|provider| !gate.is_exhausted(provider.name))
                {
                    Some(provider) => provider,
                    None => {
                        // Every provider is spent: the task waits for the
                        // next run (the plan is resumable).
                        let outcome = one(
                            row,
                            selected[0],
                            &bodies,
                            options,
                            &gate,
                            &counters,
                            kind,
                            expect,
                            &feedback,
                        );
                        results
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push((index, outcome));
                        continue;
                    }
                };
                let outcome = one(
                    row,
                    provider,
                    &bodies,
                    options,
                    &gate,
                    &counters,
                    kind,
                    expect,
                    &feedback,
                );
                // MEASURED (2026-12-18): the tier that is SPENT (a 429 or a
                // 402) does not keep the task: the task goes back to the
                // queue and ANOTHER tier of the rotation takes it.  Without
                // this the run lost the task (the free tier of z.ai answers
                // 429 "Rate limit reached" when it is hammered, and the task
                // died with it: 0 bodies and 1 error).
                let spent = outcome
                    .get("status")
                    .and_then(|v| v.as_str())
                    .map(|status| status == "error")
                    .unwrap_or(false)
                    && gate.is_exhausted(provider.name);
                if spent {
                    let hay_otro = selected
                        .iter()
                        .any(|otro| !otro.name.eq(provider.name) && !gate.is_exhausted(otro.name));
                    if hay_otro {
                        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                        q.push_back(index);
                        continue;
                    }
                }
                results
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((index, outcome));
            });
        }
    });
    let mut ordered: Vec<(usize, Value)> = results.into_inner().unwrap_or_else(|e| e.into_inner());
    ordered.sort_by_key(|(index, _)| *index);
    let rows_out: Vec<Value> = ordered.into_iter().map(|(_, row)| row).collect();
    // THE REPORT: what every provider answered.
    let mut providers: Vec<Value> = Vec::new();
    for provider in &selected {
        let mine: Vec<&Value> = rows_out
            .iter()
            .filter(|row| row.get("provider").and_then(|v| v.as_str()) == Some(provider.name))
            .collect();
        let ok = mine
            .iter()
            .filter(|row| row.get("status").and_then(|v| v.as_str()) == Some("ok"))
            .count();
        let errors = mine
            .iter()
            .filter(|row| row.get("status").and_then(|v| v.as_str()) == Some("error"))
            .count();
        // THE RATE OF THE PROVIDER: the bodies per minute that its quota
        // gives (the budget of the port).
        let spent: u64 = mine
            .iter()
            .filter_map(|row| row.get("latency_ms").and_then(|v| v.as_u64()))
            .sum();
        let minutes = spent as f64 / 60_000.0;
        let rate = if minutes > 0.0 {
            (ok as f64 / minutes * 100.0).round() / 100.0
        } else {
            0.0
        };
        providers.push(json!({
            "name": provider.name,
            "model": options.model.as_deref().unwrap_or(provider.model),
            "key_env": provider.env.unwrap_or("none"),
            "signup": if provider.signup {
                "a free key of the owner"
            } else {
                "none (no key at all)"
            },
            "pace_secs": provider.pace_secs,
            "tasks": mine.len(),
            "ok": ok,
            "errors": errors,
            "minutes": (minutes * 100.0).round() / 100.0,
            "bodies_per_minute": rate,
        }));
    }
    let count = |status: &str| {
        rows_out
            .iter()
            .filter(|row| row.get("status").and_then(|v| v.as_str()) == Some(status))
            .count()
    };
    let rust_ok = rows_out
        .iter()
        .filter(|row| row.get("rustfmt").and_then(|v| v.as_str()) == Some("ok"))
        .count();
    // THE EXAMPLES OF THE PROMPT: the main agent audits what the LLM sees.
    let examples_dir = out_dir.join("llm_prompt_examples");
    std::fs::create_dir_all(&examples_dir).map_err(|e| {
        format!(
            "the directory {} could not be created: {e}",
            examples_dir.display()
        )
    })?;
    for (name, text, _) in examples_of(&rows, options.examples, &corpus) {
        let target = free_path(&examples_dir.join(&name))?;
        std::fs::write(&target, text.as_bytes())
            .map_err(|e| format!("the example {} could not be written: {e}", target.display()))?;
    }
    let report = json!({
        "generator": "go2rust --llm-plan (the parasite: free external LLMs)",
        "spec": spec.display().to_string(),
        "workers": options.workers.max(1),
        "seconds": started.elapsed().as_secs(),
        "providers": providers,
        "totals": {
            "tasks": rows_out.len(),
            "ok": count("ok"),
            "errors": count("error"),
            "skipped": count("skipped"),
            "rust_ok": rust_ok,
            "retries": counters.retries.load(std::sync::atomic::Ordering::Relaxed),
            "quotas": counters.quotas.load(std::sync::atomic::Ordering::Relaxed),
            "stub_rejected": counters
                .stub_rejected
                .load(std::sync::atomic::Ordering::Relaxed),
            "recursive_rejected": counters
                .recursive_rejected
                .load(std::sync::atomic::Ordering::Relaxed),
            "corpus_rejected": counters
                .corpus_rejected
                .load(std::sync::atomic::Ordering::Relaxed),
        },
        "rows": rows_out,
    });
    Ok(report)
}

/// The work of one RPC: the prompt, the call, the file and the record.
fn one(
    row: &Value,
    provider: &llm::Provider,
    bodies: &Path,
    options: &Options,
    gate: &Gate,
    counters: &Counters,
    kind: Kind,
    expect: Option<&llm::Expect>,
    feedback: &std::collections::BTreeMap<String, String>,
) -> Value {
    let text = |key: &str| row.get(key).and_then(|v| v.as_str()).unwrap_or_default();
    // THE RPC of the surface, the function of the core or the script of the
    // nativization.
    let (service, method, fn_name, signature, stub): (String, String, String, String, String) = match kind {
        Kind::Rpc => (
            text("service").to_string(),
            text("method").to_string(),
            text("fn_name").to_string(),
            text("signature").to_string(),
            text("stub_message").to_string(),
        ),
        Kind::Core => {
            let name = llm::core_name(&text("name"));
            (
                text("package").to_string(),
                text("name").to_string(),
                name,
                String::new(),
                String::new(),
            )
        }
        Kind::Script => (
            "script".to_string(),
            text("path").to_string(),
            crate::nativespec::FN_NAME.to_string(),
            crate::nativespec::FN_SIGNATURE.to_string(),
            String::new(),
        ),
    };
    let rpc = format!("{service}/{method}");
    let name = match kind {
        Kind::Rpc => format!("{service}_{method}"),
        Kind::Core => fn_name.clone(),
        Kind::Script => crate::nativespec::stem_of(&method),
    };
    // MEASURED (2026-12-18, the run 50402710947): the name of a body of
    // the CORE carries the characters of the name of the function of Go
    // (*uint8])_add) and the upload of the artifact REFUSED the path: "The
    // path for one of the files in artifact is not valid: contains the
    // following character: Asterisk *".  The upload of the report FAILED and
    // the 66 bodies that the parasite had written were LOST.  The name of a
    // FILE is now sanitized (the asterisk, the question mark, the colon, the
    // quotes, the angle brackets and the bar are not valid in a path).
    let path = bodies.join(format!("{}.rs", sanitize_file_name(&name)));
    let mut record = json!({
        "rpc": rpc,
        "provider": provider.name,
        "model": options.model.as_deref().unwrap_or(provider.model),
        "status": "error",
        "bytes": 0,
        "latency_ms": 0,
        "error": Value::Null,
        "path": Value::Null,
        "rustfmt": Value::Null,
        "expected_in_prompt": expect.is_some(),
        "admission": "pending",
    });
    if path.exists() && !options.force {
        record["status"] = json!("skipped");
        record["path"] = json!(path.display().to_string());
        return record;
    }
    let target = match free_path(&path) {
        Ok(target) => target,
        Err(error) => {
            record["error"] = json!(error);
            return record;
        }
    };
    // THE PROMPT: the one of the port or the one of the nativization.
    let prompt = match kind {
        Kind::Script => {
            let rechazo = feedback.get(&method).map(|texto| texto.as_str());
            crate::nativespec::script_prompt_of_with_feedback(row, rechazo)
        }
        _ => llm::prompt_of(row, expect),
    };
    // The answer of a provider that is busy, that rotates its model or that
    // is down is worth another try: the parasite waits and asks again.
    //
    // THE BUDGET OF THE PORT IS THE QUOTA OF THE FREE TIERS: a task that
    // was retried is NOT an error, and the report says how much of the
    // quota was spent.
    let mut attempt = 0usize;
    let answered = loop {
        // MEASURED (2026-12-18): the budget of the run stops the retries
        // too: a task that cannot be answered in the time that is left
        // waits for the next run (the plan is resumable).
        if gate.out_of_time() {
            break Err(
                "the budget of the run is gone: the task waits for the next run".to_string(),
            );
        }
        attempt += 1;
        // THE QUOTA OF EACH PROVIDER: the requests of a provider are paced
        // with its own quota (one provider does not eat the quota of the
        // others).
        gate.pace(provider.name, provider.pace_secs);
        gate.wait(provider.name);
        // MEASURED (2026-12-18): the call cannot outlive the budget: the
        // timeout of the request is the smaller of the one of the options
        // and the one that is left.
        let timeout = match gate.left() {
            Some(remain) => options.timeout_secs.min(remain.max(1)),
            None => options.timeout_secs,
        };
        match llm::call_model(
            provider,
            options.model.as_deref().unwrap_or(provider.model),
            &prompt,
            timeout,
        ) {
            Ok(answer) => {
                // THE BODY: the reader of the port for the RPCs and the reader
                // of the nativization for the scripts (the answer of a model
                // may carry the whole function or miss a brace).
                let body = match kind {
                    Kind::Script => crate::nativespec::sanitize_script_body(&answer.text, &fn_name),
                    _ => llm::sanitize(&answer.text, &fn_name),
                };
                // THE POST-CHECK: a body that calls ITSELF is not a body: the
                // delegation of the port would call itself (an infinite
                // recursion).  MEASURED (the CI of the parasite, the run
                // 50154295227): the LLM wrote Engine::X(self, request)
                // inside the body of X.
                if crate::wire::calls_itself(&body, &fn_name) {
                    counters
                        .recursive_rejected
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    counters
                        .retries
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if attempt > options.retries {
                        break Err("the body calls itself: it would recurse forever".to_string());
                    }
                    std::thread::sleep(Duration::from_secs(backoff(attempt)));
                    continue;
                }
                // THE ADMISSION OF THE CORPUS: the body has to produce the
                // answer that the original produces (the corpus is the
                // oracle: it is not the word of the model).
                if let Some(expect) = expect {
                    if !llm::carries_expectation(&body, expect) {
                        counters
                            .corpus_rejected
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        counters
                            .retries
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if attempt > options.retries {
                            break Err("the body does not carry the answer of the corpus".to_string());
                        }
                        std::thread::sleep(Duration::from_secs(backoff(attempt)));
                        continue;
                    }
                }
                // THE POST-CHECK: a body that copies the stub of the port is
                // not a body: it is not written and the task is tried again.
                if body.contains(STUB_MARKER) {
                    counters
                        .stub_rejected
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    counters
                        .retries
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if attempt > options.retries {
                        break Err(format!(
                            "the body copies the stub of the port ({STUB_MARKER})"
                        ));
                    }
                    std::thread::sleep(Duration::from_secs(backoff(attempt)));
                    continue;
                }
                break Ok((answer, body));
            }
            Err(failure) => {
                counters
                    .retries
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if failure.quota {
                    counters
                        .quotas
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    // MEASURED (2026-12-18): a key that is refused (401 or
                    // 403) or that has no quota (402 or 429) is a DEAD tier
                    // for this run: the rotation goes to the next one
                    // instead of burning the retries here.  MEASURED (the
                    // z.ai of the owner): a 429 with a SHORT Retry-After is
                    // the same case (the free tier of z.ai answers 429
                    // "Rate limit reached" when it is hammered), so EVERY
                    // quota failure exhausts the tier NOW.
                    gate.exhaust(provider.name);
                    break Err(failure.message);
                }
                let transient = failure.retry_after.is_some()
                    || failure.quota
                    || failure.message.contains("Invalid model or alias")
                    || failure.message.contains("HTTP 5");
                if !transient || attempt > options.retries {
                    break Err(failure.message);
                }
                // THE BACKOFF: the header Retry-After if the provider sent
                // one, and the exponential one otherwise.
                let wait = failure
                    .retry_after
                    .unwrap_or_else(|| backoff(attempt));
                // The quota of the DAY is gone: the provider is not asked
                // again (the tasks of the other providers go on).
                if wait > 3600 {
                    gate.exhaust(provider.name);
                }
                gate.block(provider.name, wait + 1);
            }
        }
    };
    match answered {
        Ok((answer, body)) => {
            let text = match kind {
                Kind::Rpc => llm::body_file(&fn_name, &signature, &body),
                Kind::Core => body.clone(),
                Kind::Script => crate::nativespec::script_body_file(&fn_name, &signature, &body),
            };
            let written = std::fs::write(&target, &text);
            record["status"] = json!("ok");
            record["bytes"] = json!(text.len());
            record["latency_ms"] = json!(answer.latency_ms as u64);
            record["path"] = json!(target.display().to_string());
            match written {
                Ok(()) => {
                    let mut check = check_rustfmt(&target);
                    // THE REPAIR: a body that answers the stub message as a
                    // bare text is not Rust: it is replaced by the exact
                    // statement that the port already has.
                    if check != "ok" {
                        if let Some(fixed) = llm::repair(&body, &stub) {
                            let text = llm::body_file(&fn_name, &signature, &fixed);
                            if std::fs::write(&target, text.as_bytes()).is_ok() {
                                check = check_rustfmt(&target);
                                record["repaired"] = json!(true);
                            }
                        }
                    }
                    // The body that parses is written FORMATTED: the main
                    // agent reads it, and rustfmt proves that it is Rust.
                    if check == "ok" {
                        if let Some(formatted) = format_rust(&target) {
                            let _ = std::fs::write(&target, formatted.as_bytes());
                            check = check_rustfmt(&target);
                        }
                    }
                    record["rustfmt"] = json!(check.clone());
                    record["admission"] = json!("ok");
                }
                Err(error) => {
                    record["status"] = json!("error");
                    record["error"] = json!(format!("the body could not be written: {error}"));
                }
            }
        }
        Err(error) => {
            record["error"] = json!(error.clone());
            record["latency_ms"] = json!(0);
            // The provider that says "please wait N seconds" is not asked
            // again before that time.
            if let Some(seconds) = llm::wait_of(&error) {
                gate.block(provider.name, seconds + 2);
            }
        }
    }
    record
}

/// Whether the file is valid Rust: rustfmt parses it (it does not need the
/// dependencies of the crate to do it).
pub fn check_rustfmt(path: &Path) -> String {
    match Command::new("rustfmt")
        .args(["--edition", "2021", "--emit", "stdout"])
        .arg(path)
        .output()
    {
        Ok(output) => {
            if output.status.success() {
                "ok".to_string()
            } else {
                let message = String::from_utf8_lossy(&output.stderr);
                let first = message
                    .lines()
                    .find(|line| line.contains("error"))
                    .unwrap_or("the file does not parse");
                format!("parse-error: {first}")
            }
        }
        Err(error) => format!("rustfmt-missing: {error}"),
    }
}

/// The body formatted by rustfmt (None when it does not parse).
///
/// MEASURED: rustfmt prints the name of the file before the code when it
/// writes to the standard output, so the header (the name and the blank
/// line) has to be cut: the file that is written has to be the code and
/// nothing else.
pub fn format_rust(path: &Path) -> Option<String> {
    let output = Command::new("rustfmt")
        .args(["--edition", "2021", "--emit", "stdout"])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    let mut lines = text.lines();
    let header = lines.next()?;
    if !header.ends_with(':') {
        return None;
    }
    let mut out = String::new();
    for line in lines {
        if out.is_empty() && line.trim().is_empty() {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    Some(out)
}

/// The order of the work: the queue of the port (the TSV with the function
/// of Go in its second column).
fn queue_order(queue: &Path, rows: &[Value]) -> Vec<usize> {
    let mut by_name: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (index, row) in rows.iter().enumerate() {
        if let Some(name) = row.get("name").and_then(|v| v.as_str()) {
            by_name.entry(name.to_string()).or_insert(index);
        }
    }
    let Ok(text) = std::fs::read_to_string(queue) else {
        return (0..rows.len()).collect();
    };
    let mut order: Vec<usize> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        if number == 0 {
            continue;
        }
        let mut fields = line.split('\t');
        fields.next();
        let Some(name) = fields.next() else {
            continue;
        };
        if let Some(index) = by_name.get(name) {
            if !order.contains(index) {
                order.push(*index);
            }
        }
    }
    // The rows that the queue does not name come last.
    for index in 0..rows.len() {
        if !order.contains(&index) {
            order.push(index);
        }
    }
    order
}

/// The examples of the prompt: the RPCs that the main agent has to audit.
///
/// They are chosen by the shape of the spec (the first one, the one with the
/// most literals and the biggest one), so the choice is the same in every
/// run.
pub fn examples_of(
    rows: &[Value],
    count: usize,
    corpus: &std::collections::BTreeMap<String, llm::Expect>,
) -> Vec<(String, String, String)> {
    let mut picked: Vec<usize> = Vec::new();
    if !rows.is_empty() {
        picked.push(0);
    }
    let mut with_literals: Option<usize> = None;
    let mut biggest: Option<usize> = None;
    for (index, row) in rows.iter().enumerate() {
        let literals = row
            .get("literals")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(0);
        let bytes = row.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0);
        if with_literals
            .map(|at| {
                literals
                    > rows[at]
                        .get("literals")
                        .and_then(|v| v.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0)
            })
            .unwrap_or(true)
        {
            with_literals = Some(index);
        }
        if biggest
            .map(|at| bytes > rows[at].get("bytes").and_then(|v| v.as_u64()).unwrap_or(0))
            .unwrap_or(true)
        {
            biggest = Some(index);
        }
    }
    for index in [with_literals, biggest].into_iter().flatten() {
        if !picked.contains(&index) {
            picked.push(index);
        }
    }
    let mut out: Vec<(String, String, String)> = Vec::new();
    // THE KIND: the examples of the nativization show the prompt of the
    // scripts (the one of the port would be a lie).
    let es_script = rows
        .first()
        .and_then(|row| row.get("kind"))
        .and_then(|v| v.as_str())
        .map(|kind| kind == "shell" || kind == "python")
        .unwrap_or(false);
    for index in picked.into_iter().take(count.max(1)) {
        let row = &rows[index];
        let text = |key: &str| row.get(key).and_then(|v| v.as_str()).unwrap_or_default();
        let name = if es_script {
            format!("script_{}.txt", crate::nativespec::stem_of(text("path")))
        } else {
            format!("{}_{}.txt", text("service"), text("method"))
        };
        let expect = corpus.get(
            row.get("method")
                .and_then(|v| v.as_str())
                .unwrap_or_default(),
        );
        let prompt = if es_script {
            crate::nativespec::script_prompt_of(row)
        } else {
            llm::prompt_of(row, expect)
        };
        let full = format!(
            "=== THE SYSTEM PROMPT ===\n{}\n=== THE USER PROMPT ===\n{}",
            prompt.system, prompt.user
        );
        out.push((
            name,
            full,
            format!("{}/{}", text("service"), text("method")),
        ));
    }
    out
}

/// THE FEEDBACK OF THE DIFFERENTIAL GATE: the report of the gate, read as
/// the rejections of the bodies.
///
/// The report of the gate is JSON (the same one that the CI keeps): every
/// script that was rejected carries the exact differences that the gate
/// found.  They go back to the model with the next attempt.
fn feedback_of(path: &Path) -> std::collections::BTreeMap<String, String> {
    let mut out: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return out;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return out;
    };
    let Some(rows) = value.get("scripts").and_then(|v| v.as_array()) else {
        return out;
    };
    for row in rows {
        if row
            .get("admitted")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            continue;
        }
        let guion = row
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if guion.is_empty() {
            continue;
        }
        let mut lineas: Vec<String> = Vec::new();
        if let Some(error) = row.get("error").and_then(|v| v.as_str()) {
            lineas.push(format!("- the body does not compile: {error}"));
        }
        for escenario in row
            .get("scenarios")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
        {
            let nombre = escenario
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            for diferencia in escenario
                .get("differences")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
            {
                if let Some(texto) = diferencia.as_str() {
                    lineas.push(format!("- in the scenario {nombre}: {texto}"));
                }
            }
        }
        if !lineas.is_empty() {
            out.insert(guion, lineas.join("\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MEASURED (2026-12-18, the run 50402710947): the name of a body of the
    /// CORE carries the characters of the name of the function of Go
    /// (*uint8])_add) and the upload of the artifact REFUSED the path: the
    /// upload failed and the 66 bodies that the parasite had written were
    /// LOST.  The name of the file is sanitized now.
    #[test]
    fn el_nombre_de_un_fichero_no_tiene_caracteres_invalidos() {
        assert_eq!(
            sanitize_file_name("(*uint8])_add"),
            "(_uint8])_add",
            "the asterisk is not valid in a path"
        );
        assert_eq!(
            sanitize_file_name("a/b:c*d?e\"f<g>h|i"),
            "a_b_c_d_e_f_g_h_i",
            "every character that a path refuses is replaced"
        );
        assert_eq!(
            sanitize_file_name("exa_cortex_pb.CheckoutCommit"),
            "exa_cortex_pb.CheckoutCommit",
            "a name without invalid characters is NOT changed"
        );
    }

    /// MEASURED (2026-12-18, the run 50285957947 of the CI): the wait of a
    /// provider parked the worker for the whole time that the provider asked
    /// for (an hour), the job died at its 75-minute timeout and EVERY body
    /// was lost.  The wait is now bounded by the deadline of the run.
    #[test]
    fn la_espera_del_proveedor_no_sobrevive_al_presupuesto() {
        let gate = Gate::new(Some(Instant::now() + Duration::from_millis(200)));
        gate.block("gemini", 3600);
        let started = Instant::now();
        gate.wait("gemini");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the wait of the provider did not respect the deadline of the run"
        );
    }

    /// The gate says that the budget is GONE when the deadline passed, and
    /// that a run without a deadline never runs out of time.
    #[test]
    fn el_presupuesto_se_acaba_con_el_tiempo() {
        let gate = Gate::new(Some(Instant::now() - Duration::from_secs(1)));
        assert!(gate.out_of_time());
        let gate = Gate::new(None);
        assert!(!gate.out_of_time());
        assert_eq!(gate.left(), None);
    }
}

