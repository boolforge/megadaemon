// ! MegaDaemon v15 — The daemon side of the assigned tasks: the rotation of
// ! the FREE providers, the planner that asks one of them and the executor
// ! that runs the agent loop with the real tools.
//!
// ! WHY THIS FILE EXISTS
//! ---------------------
//! `assigned_task.rs` is PURE: the store, the queue, the state machine, the
// ! rotation and the runner do not know anything about the daemon (that is why
// ! they can be tested with a fake provider and no network).  This file is
// ! the WIRING: it builds the rotation out of the vault and the quota of the
// ! daemon, it asks a provider for the plan and it runs the agent loop
//! (`agent_coding`) with the tools of the daemon.
//!
// ! THE ROTATION OF THE FREE ACCOUNTS
//! ---------------------------------
// ! The candidates come from the research of the free accounts
//! (`/workspace/scratch/research/cuentas-gratuitas/PROPUESTA.md`): only the
// ! FREE providers enter, a provider that is paused (its quota is gone) does
// ! NOT enter and the LOCAL engine is the last resort.  The order is NOT a
// ! round robin: the provider with more quota left goes first.
//!
// ! NEVER A CASCADE
//! ----------------
// ! The planner and the executor ask EXACTLY ONE provider (the strict
//! candidate list of `providers::build_candidates_strict`): the task has to
// ! say which provider did the work, so a silent fallback to another provider
// ! would be a lie.

use crate::assigned_task::{
    plan_with_provider, ExecuteBackend, ExecutionOutcome, PlanBackend, ProviderCandidate, TaskPlan,
    TaskRunner, TaskSpec, TaskStore,
};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

// / The marker that the agent writes when it needs a decision of the owner.
pub const NEEDS_INPUT: &str = "NEEDS_INPUT:";

// / Where the store of the assigned tasks lives.
pub fn store_path() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("assigned_tasks.db")
}

// / Where the traces of the tasks live.
pub fn log_dir() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("assigned-tasks")
}

// /Opens the store of the assigned tasks.
pub fn open_store() -> Result<TaskStore, String> {
    TaskStore::open(&store_path())
}

// / The quota that is left of a provider (in calls, of the share of the plan).
fn quota_left(provider: &str, quota_total: f64) -> f64 {
    let estados = crate::quota_guard::estado(Some(provider));
    let Some(estado) = estados.first() else {
        return quota_total;
    };
    let mut used: f64 = 0.0;
    for v in &estado.ventanas {
        if v.pct_usado > used {
            used = v.pct_usado;
        }
    }
    let fraction = (1.0 - used / 100.0).clamp(0.0, 1.0);
    quota_total * fraction
}

// / The candidates of the rotation: the free providers that can be used now.
pub fn candidates() -> Vec<ProviderCandidate> {
    let vault = crate::providers::load_vault();
    let mut out: Vec<ProviderCandidate> = Vec::new();
    for (id, quality, quota_total) in crate::assigned_task::FREE_PROVIDERS {
        let id = *id;
        let quality = *quality;
        let quota_total = *quota_total;
        let Some(entry) = vault.providers.iter().find(|p| p.id == id) else {
            continue;
        };
        if !entry.enabled {
            continue;
        }
        let local = entry.auth_type == "local"
            || entry.auth_type == "hybrid"
            || entry.id.starts_with("local");
        let paused = crate::quota_guard::en_pausa(id);
        let left = quota_left(id, quota_total);
        let (available, reason) = if paused {
            (
                false,
                Some("the quota of the provider is paused".to_string()),
            )
        } else if left <= 0.0 {
            (false, Some("the quota of the provider is gone".to_string()))
        } else {
            (true, None)
        };
        out.push(ProviderCandidate {
            id: entry.id.clone(),
            model: entry.model.clone(),
            quality,
            quota_total,
            quota_remaining: left,
            local,
            available,
            reason,
        });
    }
    out
}

// / Whether a provider of the vault is the local engine.
fn is_local(entry: &crate::providers::ProviderEntry) -> bool {
    entry.auth_type == "local" || entry.auth_type == "hybrid" || entry.id.starts_with("local")
}

// / The planner of the daemon: it asks ONE provider for a structured plan.
pub struct DaemonPlanner {
    // / The maximum size of the answer of the planner.
    pub max_tokens: u32,
}

impl DaemonPlanner {
    // / A planner with the default budget of the daemon.
    pub fn new() -> Self {
        DaemonPlanner {
            max_tokens: crate::effective_config::u64_de("agente.max_tokens_backend", 1024) as u32,
        }
    }
}

impl Default for DaemonPlanner {
    fn default() -> Self {
        DaemonPlanner::new()
    }
}

impl PlanBackend for DaemonPlanner {
    fn ask(&mut self, provider: &str, prompt: &str) -> Result<String, String> {
        let vault = crate::providers::load_vault();
        let policy = crate::providers::ChatPolicy::default();
        let (candidates, notes) =
            crate::providers::build_candidates_strict(&vault, provider, &policy);
        let Some(entry) = candidates.into_iter().next() else {
            return Err(format!(
                "the provider {} is not usable: {}",
                provider,
                notes.join(" | ")
            ));
        };
        let messages = vec![crate::agent_coding::ChatMessage::user(prompt)];
        if is_local(&entry) {
            // The local engine does not speak OpenAI HTTP: it has its own
            // path (the same one the coding engine uses).
            let mut backend =
                crate::agent_coding::LiveVaultBackend::new(Some(provider.to_string()));
            let turn = crate::agent_coding::CodingBackend::next_turn(
                &mut backend,
                &messages,
                &Value::Array(Vec::new()),
                self.max_tokens,
            )?;
            return Ok(turn.content);
        }
        let transport = crate::providers::UreqTransport::default();
        let turn = crate::agent_coding::call_provider_messages_with(
            &transport,
            &policy,
            &entry,
            &messages,
            &Value::Array(Vec::new()),
            self.max_tokens,
        )?;
        Ok(turn.content)
    }
}

// / The backend of the agent loop that talks with ONE provider.
///
/// The cascade of `providers.rs` is NOT used: the task has to say which
// / provider did the work.
struct SingleProvider {
    provider: String,
    max_tokens: u32,
}

impl crate::agent_coding::CodingBackend for SingleProvider {
    fn next_turn(
        &mut self,
        messages: &[crate::agent_coding::ChatMessage],
        tools: &Value,
        max_tokens: u32,
    ) -> Result<crate::agent_coding::AssistantTurn, String> {
        let vault = crate::providers::load_vault();
        let policy = crate::providers::ChatPolicy::default();
        let (candidates, notes) =
            crate::providers::build_candidates_strict(&vault, &self.provider, &policy);
        let Some(entry) = candidates.into_iter().next() else {
            return Err(format!(
                "the provider {} is not usable: {}",
                self.provider,
                notes.join(" | ")
            ));
        };
        if is_local(&entry) {
            let mut backend =
                crate::agent_coding::LiveVaultBackend::new(Some(self.provider.clone()));
            return crate::agent_coding::CodingBackend::next_turn(
                &mut backend,
                messages,
                tools,
                max_tokens,
            );
        }
        let transport = crate::providers::UreqTransport::default();
        crate::agent_coding::call_provider_messages_with(
            &transport,
            &policy,
            &entry,
            messages,
            tools,
            max_tokens.min(self.max_tokens),
        )
    }
}

// / The executor of the daemon: it runs the agent loop with the real tools.
pub struct DaemonExecutor {
    // / Where the agent works.
    pub workspace: PathBuf,
    // / The maximum size of an answer of the model.
    pub max_tokens: u32,
}

impl DaemonExecutor {
    // / An executor with the default workspace of the daemon.
    pub fn new() -> Self {
        DaemonExecutor {
            workspace: PathBuf::from(crate::cockpit_server::state_dir()).join("workspace"),
            max_tokens: crate::effective_config::u64_de("agente.max_tokens_codigo", 2048) as u32,
        }
    }
}

impl Default for DaemonExecutor {
    fn default() -> Self {
        DaemonExecutor::new()
    }
}

impl ExecuteBackend for DaemonExecutor {
    fn execute(
        &mut self,
        spec: &TaskSpec,
        plan: &TaskPlan,
        provider: &str,
    ) -> Result<ExecutionOutcome, String> {
        let goal = crate::assigned_task::execution_prompt(spec, plan);
        let cfg = crate::agent_coding::CodingAgentConfig {
            workspace_root: self.workspace.clone(),
            max_turns: crate::effective_config::u64_de("agente.codigo_turnos_por_defecto", 8).max(1)
                as usize,
            max_context_chars: crate::effective_config::u64_de(
                "agente.codigo_contexto_caracteres_tarea",
                96000,
            ) as usize,
            model: Some(provider.to_string()),
            session_id: Some(spec.id.clone()),
            allow_outside_workspace: false,
        };
        let mut backend = SingleProvider {
            provider: provider.to_string(),
            max_tokens: self.max_tokens,
        };
        let report = crate::agent_coding::run_coding_session(&goal, &cfg, &mut backend);
        if let Some(e) = &report.error {
            return Err(e.clone());
        }
        let final_answer = report.final_answer.clone();
        let needs_input = needs_input_of(&final_answer);
        let result = match &needs_input {
            Some(q) => format!("{} {}", NEEDS_INPUT, q),
            None => final_answer,
        };
        Ok(ExecutionOutcome {
            result,
            artifacts: report.files_modified.clone(),
            log_path: Some(report.session_path.clone()),
            calls: report.turns_taken as u32,
            tokens: report.total_tokens,
            needs_input,
        })
    }
}

// / The question of the owner, if the agent asked for one.
pub fn needs_input_of(answer: &str) -> Option<String> {
    let at = answer.find(NEEDS_INPUT)?;
    let question = answer[at + NEEDS_INPUT.len()..].trim();
    if question.is_empty() {
        Some("the agent needs a decision of the owner".to_string())
    } else {
        Some(question.to_string())
    }
}

// / Builds the runner of the daemon (the real planner and the real executor).
pub fn runner<'a>(store: &'a TaskStore) -> TaskRunner<'a, DaemonPlanner, DaemonExecutor> {
    TaskRunner {
        store,
        candidates: candidates(),
        planner: DaemonPlanner::new(),
        executor: DaemonExecutor::new(),
        log_dir: log_dir(),
    }
}

// / The lease of a running task, in seconds.
pub fn lease_s() -> u64 {
    crate::effective_config::u64_de("agente.task_lease_s", 900).max(60)
}

// / The default budget of a task when the owner does not say.
pub fn default_budget_calls() -> u32 {
    crate::effective_config::u64_de("agente.task_budget_calls", 12).max(1) as u32
}

// / The default budget of tokens of a task when the owner does not say.
pub fn default_budget_tokens() -> u64 {
    crate::effective_config::u64_de("agente.task_budget_tokens", 120000).max(1)
}

// / The default number of providers a task may try.
pub fn default_max_providers() -> usize {
    crate::effective_config::u64_de("agente.task_max_providers", 3).max(1) as usize
}

// / Runs the next queued task (if there is one) and gives the record back.
pub fn run_next_task() -> Result<Option<crate::assigned_task::TaskRecord>, String> {
    let store = open_store()?;
    let mut runner = runner(&store);
    runner.run_next(lease_s())
}

// / The worker: it takes the queued tasks and runs them, one by one.
///
// / It is the daemon working on its own: the owner submits a task and the
// / daemon responds when it is done.
pub fn spawn_worker() {
    let builder = std::thread::Builder::new().name("assigned-tasks".to_string());
    let _ = builder.spawn(worker_loop);
}

// / The loop of the worker.
fn worker_loop() {
    loop {
        let interval = crate::effective_config::u64_de("agente.task_worker_interval_s", 60).max(10);
        std::thread::sleep(Duration::from_secs(interval));
        // One task at a time: the free accounts are slow and the phone is
        // small.
        let _ = run_next_task();
    }
}

// / The plan of a task, without running it: the owner wants to read it first.
pub fn plan_only(spec: &TaskSpec) -> Result<crate::assigned_task::TaskPlan, String> {
    let mut planner = DaemonPlanner::new();
    let free = candidates();
    let policy = spec.provider_policy.clone();
    let rotation = crate::assigned_task::ProviderRotation::new(free);
    match rotation.next(&policy, &[]) {
        Some(candidate) => Ok(plan_with_provider(spec, &candidate.id, &mut planner)),
        None => Err("no free provider of the rotation can plan right now".to_string()),
    }
}

// / The answer of the planner for the API.
pub fn plan_json(spec: &TaskSpec) -> Value {
    match plan_only(spec) {
        Ok(plan) => json!({
            "ok": true,
            "plan": plan.to_json(),
            "source": plan.source,
            "notes": plan.notes,
        }),
        Err(e) => json!({
            "ok": false,
            "error": "planner_unavailable",
            "reason": e,
        }),
    }
}

// ============================================================================
// The JSON of the API (the routes of the cockpit and the MCP tools share it)
// ============================================================================

// / The error of the API when the store cannot be opened.
fn store_error(e: String) -> Value {
    json!({
        "ok": false,
        "error": "store_unavailable",
        "reason": e,
    })
}

// / Submits a task and (by default) runs it right away.
///
/// The submission is idempotent: the same `idempotency_key` returns the same
// /task and does NOT run it twice.
pub fn submit_task(body: &Value) -> Value {
    let mut spec = match crate::assigned_task::parse_spec(body) {
        Ok(s) => s,
        Err(e) => {
            return json!({
                "ok": false,
                "error": e,
                "hint": "send {\"goal\": \"...\", \"context\": \"...\", \"acceptance_criteria\": [\"...\"]}",
            })
        }
    };
    // The knobs are the default when the owner does not say.
    if body
        .get("budget")
        .and_then(|b| b.get("max_calls"))
        .is_none()
    {
        spec.budget.max_calls = default_budget_calls();
    }
    if body
        .get("budget")
        .and_then(|b| b.get("max_tokens"))
        .is_none()
    {
        spec.budget.max_tokens = default_budget_tokens();
    }
    if body
        .get("provider_policy")
        .and_then(|p| p.get("max_providers"))
        .is_none()
    {
        spec.provider_policy.max_providers = default_max_providers();
    }
    let store = match open_store() {
        Ok(s) => s,
        Err(e) => return store_error(e),
    };
    let key = body
        .get("idempotency_key")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let record = match store.submit(spec, key.as_deref()) {
        Ok(r) => r,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "submit_failed",
                "reason": e,
            })
        }
    };
    let run_now = body
        .get("run_now")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if run_now {
        match store.claim(&record.id, lease_s()) {
            Ok(Some(claimed)) => {
                let mut runner = runner(&store);
                return match runner.run(claimed) {
                    Ok(done) => json!({
                        "ok": true,
                        "id": done.id,
                        "state": done.state.as_str(),
                        "task": done.to_result_json(),
                    }),
                    Err(e) => json!({
                        "ok": false,
                        "error": "run_failed",
                        "reason": e,
                        "id": record.id,
                    }),
                };
            }
            Ok(None) => {
                // Somebody else has it (the worker): the task is running.
            }
            Err(e) => {
                return json!({
                    "ok": false,
                    "error": "claim_failed",
                    "reason": e,
                    "id": record.id,
                })
            }
        }
    }
    json!({
        "ok": true,
        "id": record.id,
        "state": record.state.as_str(),
        "task": record.to_result_json(),
    })
}

// / The queue of the assigned tasks (the newest first).
pub fn list_tasks(state: Option<&str>, limit: usize) -> Value {
    let store = match open_store() {
        Ok(s) => s,
        Err(e) => return store_error(e),
    };
    match store.list(state, limit) {
        Ok(records) => json!({
            "ok": true,
            "tasks": records.iter().map(|r| r.to_result_json()).collect::<Vec<Value>>(),
            "total": records.len(),
        }),
        Err(e) => json!({
            "ok": false,
            "error": "list_failed",
            "reason": e,
        }),
    }
}

// / One task of the queue.
pub fn task_status(id: &str) -> Value {
    let store = match open_store() {
        Ok(s) => s,
        Err(e) => return store_error(e),
    };
    match store.get(id) {
        Ok(Some(record)) => json!({
            "ok": true,
            "id": record.id,
            "state": record.state.as_str(),
            "task": record.to_result_json(),
        }),
        Ok(None) => json!({
            "ok": false,
            "error": "not_found",
            "id": id,
        }),
        Err(e) => json!({
            "ok": false,
            "error": "read_failed",
            "reason": e,
            "id": id,
        }),
    }
}

// / The answer of a task, exactly as the contract says:
/// `{ id, state, result, artifacts[], log_path, usage, error }`.
pub fn task_result(id: &str) -> Value {
    let store = match open_store() {
        Ok(s) => s,
        Err(e) => return store_error(e),
    };
    match store.get(id) {
        Ok(Some(record)) => {
            let mut out = record.to_result_json();
            if let Some(obj) = out.as_object_mut() {
                obj.insert("ok".to_string(), json!(true));
            }
            out
        }
        Ok(None) => json!({
            "ok": false,
            "error": "not_found",
            "id": id,
        }),
        Err(e) => json!({
            "ok": false,
            "error": "read_failed",
            "reason": e,
            "id": id,
        }),
    }
}

// / Cancels a task (the state machine says whether it may).
pub fn cancel_task(id: &str) -> Value {
    let store = match open_store() {
        Ok(s) => s,
        Err(e) => return store_error(e),
    };
    let record = match store.get(id) {
        Ok(Some(r)) => r,
        Ok(None) => {
            return json!({
                "ok": false,
                "error": "not_found",
                "id": id,
            })
        }
        Err(e) => {
            return json!({
                "ok": false,
                "error": "read_failed",
                "reason": e,
                "id": id,
            })
        }
    };
    let next = match crate::assigned_task::transition(
        record.state,
        &crate::assigned_task::TaskEvent::Cancel,
    ) {
        Ok(s) => s,
        Err(reason) => {
            return json!({
                "ok": false,
                "error": "invalid_transition",
                "reason": reason,
                "id": id,
                "state": record.state.as_str(),
            })
        }
    };
    match store.set_state(id, next, None) {
        Ok(updated) => json!({
            "ok": true,
            "id": updated.id,
            "state": updated.state.as_str(),
            "task": updated.to_result_json(),
        }),
        Err(e) => json!({
            "ok": false,
            "error": "cancel_failed",
            "reason": e,
            "id": id,
        }),
    }
}

// / The answer of the owner to the question of a task that waits for one.
///
// / The answer goes to the context of the task and the task goes back to the
// / queue: the runner takes it again.
pub fn answer_task(id: &str, answer: &str) -> Value {
    let store = match open_store() {
        Ok(s) => s,
        Err(e) => return store_error(e),
    };
    let record = match store.get(id) {
        Ok(Some(r)) => r,
        Ok(None) => {
            return json!({
                "ok": false,
                "error": "not_found",
                "id": id,
            })
        }
        Err(e) => {
            return json!({
                "ok": false,
                "error": "read_failed",
                "reason": e,
                "id": id,
            })
        }
    };
    let next = match crate::assigned_task::transition(
        record.state,
        &crate::assigned_task::TaskEvent::Answer(answer.to_string()),
    ) {
        Ok(s) => s,
        Err(reason) => {
            return json!({
                "ok": false,
                "error": "invalid_transition",
                "reason": reason,
                "id": id,
                "state": record.state.as_str(),
            })
        }
    };
    if let Err(e) = store.append_context(id, &format!("ANSWER OF THE OWNER: {}", answer)) {
        return json!({
            "ok": false,
            "error": "answer_failed",
            "reason": e,
            "id": id,
        });
    }
    match store.set_state(id, next, None) {
        Ok(updated) => json!({
            "ok": true,
            "id": updated.id,
            "state": updated.state.as_str(),
            "task": updated.to_result_json(),
        }),
        Err(e) => json!({
            "ok": false,
            "error": "answer_failed",
            "reason": e,
            "id": id,
        }),
    }
}

// / The plan of a goal, without running it.
pub fn plan_task(body: &Value) -> Value {
    let spec = match crate::assigned_task::parse_spec(body) {
        Ok(s) => s,
        Err(e) => {
            return json!({
                "ok": false,
                "error": e,
                "hint": "send {\"goal\": \"...\", \"context\": \"...\"}",
            })
        }
    };
    plan_json(&spec)
}
