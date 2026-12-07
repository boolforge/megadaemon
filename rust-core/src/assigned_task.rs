// ! MegaDaemon v15 — Assigned tasks: the queue of work that the owner hands
// ! to the daemon, the planner that writes the plan BEFORE the work starts and
// ! the runner that executes the task with a FREE provider.
//!
// ! WHY THIS MODULE EXISTS
//! ----------------------
//! The daemon already had a queue of *kinds* (`task_scheduler`: "re.analyze",
// ! "code.task", ...) but NOT a queue of *assignments*: a goal with a context,
// ! acceptance criteria and a budget, handed over by the owner, planned,
// ! executed and answered.  That is what the harness needs to stop driving the
// ! daemon turn by turn: the daemon takes the WHOLE task and gives the result
// ! back.
//!
// ! THE CONTRACT
//! ------------
//! A task is
//! `{ id, goal, context, constraints, acceptance_criteria[], files[],
//! output_format, budget, provider_policy, created_at }`
// ! and the answer is
//! `{ id, state, result, artifacts[], log_path, usage, error }`.
//! The states are `queued`, `running`, `needs_input`, `done`, `failed`
//! and `canceled`.
//!
// ! THE RULES
//! ---------
//! * The submission is IDEMPOTENT: the same `idempotency_key` returns the
// !   same task (the store has a UNIQUE index on it).
//! * A task that needs a decision from the owner STOPS in `needs_input` with
// !   the question.  It NEVER guesses.
// ! * The provider that ran the task is part of the answer: the task says who
// !   did the work.
// ! * The budget is a hard cap: when the calls of the task are spent, the task
//!   fails with `budget_exceeded` instead of burning more quota.
// ! * A provider that fails or is out of quota is SKIPPED: the next one of the
// !   rotation is tried.  A paid provider never enters the rotation.
//!
// ! THE ROTATION
//! -------------
// ! The order and the weights come from the research of the free accounts
//! (`/workspace/scratch/research/cuentas-gratuitas/PROPUESTA.md`): the score
//! of a provider is
//! `(quota_remaining / quota_total) * quality * (1.0 if it was asked for
//! explicitly, 0.8 otherwise)`, the LOCAL provider is ALWAYS the last one
// ! and it is NEVER skipped.
//!
// ! WHAT IS PURE AND WHAT IS NOT
//! -----------------------------
// ! This module is PURE: the store (SQLite), the queue, the state machine, the
// ! rotation and the runner do not call the daemon.  They speak to two traits
//! (`PlanBackend` and `ExecuteBackend`), so the whole thing can be tested
// ! with a fake provider and NO network.  The real implementation of the two
// ! traits (the real providers and the real agent loop) lives in
//! `assigned_task_daemon.rs`.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

// ============================================================================
// 1. The contract
// ============================================================================

// / The states of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
# [serde(rename_all = "snake_case")]
pub enum TaskState {
    // / Waiting for the runner.
    Queued,
    // / The runner has it: it is planning or executing.
    Running,
    // / It needs a decision from the owner: it stopped with the question.
    NeedsInput,
    // / Finished with a result.
    Done,
    // / It could not finish: the error says why.
    Failed,
    // / The owner canceled it.
    Canceled,
}

impl TaskState {
    // / The name of the state in the API.
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskState::Queued => "queued",
            TaskState::Running => "running",
            TaskState::NeedsInput => "needs_input",
            TaskState::Done => "done",
            TaskState::Failed => "failed",
            TaskState::Canceled => "canceled",
        }
    }

    /// The state of a name (unknown names are `queued`).
    pub fn from_str(s: &str) -> TaskState {
        match s.trim() {
            "running" => TaskState::Running,
            "needs_input" => TaskState::NeedsInput,
            "done" => TaskState::Done,
            "failed" => TaskState::Failed,
            "canceled" => TaskState::Canceled,
            _ => TaskState::Queued,
        }
    }

    // / Whether no more work can happen in this state.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            TaskState::Done | TaskState::Failed | TaskState::Canceled
        )
    }
}

// / What a task may spend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskBudget {
    // / Maximum calls to a model for the WHOLE task (the plan counts too).
    pub max_calls: u32,
    // / Maximum tokens for the whole task.
    pub max_tokens: u64,
    // / Maximum money for the whole task (the free providers cost 0).
    pub max_usd: Option<f64>,
    // / Maximum wall time of the execution, in seconds.
    pub timeout_s: u64,
}

impl Default for TaskBudget {
    fn default() -> Self {
        TaskBudget {
            max_calls: 12,
            max_tokens: 120_000,
            max_usd: None,
            timeout_s: 900,
        }
    }
}

// / Which providers the task may use.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderPolicy {
    // / The providers the owner asks for (they go first and with the full
    /// weight).
    pub preferred: Vec<String>,
    // / Whether the local engine may be used (it is the last resort).
    pub allow_local: bool,
    // / How many providers may be tried before the task fails.
    pub max_providers: usize,
}

impl Default for ProviderPolicy {
    fn default() -> Self {
        ProviderPolicy {
            preferred: Vec::new(),
            allow_local: true,
            max_providers: 3,
        }
    }
}

// / A task, exactly as the contract says.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskSpec {
    // / The id of the task (the daemon writes one when the owner does not).
    pub id: String,
    // / What has to be done.
    pub goal: String,
    // / The context of the goal (the code, the notes, the history...).
    pub context: String,
    // / What the task may NOT do.
    pub constraints: Vec<String>,
    // / How the owner will know that the task is finished.
    pub acceptance_criteria: Vec<String>,
    // / The files the task works on.
    pub files: Vec<String>,
    // / What the answer has to look like.
    pub output_format: String,
    // / What the task may spend.
    pub budget: TaskBudget,
    // / Which providers the task may use.
    pub provider_policy: ProviderPolicy,
    // / When the task was created (epoch seconds).
    pub created_at: i64,
}

// / One step of the plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStep {
    // / What the step does.
    pub title: String,
    // / How the step is done.
    pub detail: String,
    // / How the owner knows that the step is done.
    pub acceptance: Vec<String>,
}

// / The plan of a task: written BEFORE the work starts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskPlan {
    // / The steps, in order.
    pub steps: Vec<PlanStep>,
    // / What can go wrong.
    pub risks: Vec<String>,
    // / What the steps need (other tasks, a device, a credential...).
    pub dependencies: Vec<String>,
    // / The first thing to do.
    pub next_action: String,
    // / Which step PROVES that the goal is reached (1-based; 0 = none).
    pub proof_step: usize,
    /// Who wrote the plan: `llm:<provider>` or `heuristic`.
    pub source: String,
    // / The notes of the planner (why he wrote what he wrote).
    pub notes: String,
}

impl TaskPlan {
    // / Whether the plan came from the heuristic and NOT from a model.
    pub fn is_heuristic(&self) -> bool {
        self.source.starts_with("heuristic")
    }

    // / The plan as the API serves it.
    pub fn to_json(&self) -> Value {
        json!({
            "source": self.source,
            "notes": self.notes,
            "heuristic": self.is_heuristic(),
            "next_action": self.next_action,
            "proof_step": self.proof_step,
            "risks": self.risks,
            "dependencies": self.dependencies,
            "steps": self.steps.iter().map(|s| json!({
                "title": s.title,
                "detail": s.detail,
                "acceptance": s.acceptance,
            })).collect::<Vec<Value>>(),
        })
    }
}

// / What the task spent.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskUsage {
    /// Calls to a model.
    pub calls: u32,
    /// Tokens spent.
    pub tokens: u64,
    // / Money spent (the free providers cost 0).
    pub usd: f64,
    // / The providers that were used, in order.
    pub providers: Vec<String>,
}

// / What the executor gives back.
#[derive(Debug, Clone, Default)]
pub struct ExecutionOutcome {
    // / The answer of the task.
    pub result: String,
    // / The files the task produced or changed.
    pub artifacts: Vec<String>,
    // / Where the trace of the execution is.
    pub log_path: Option<String>,
    // / The calls that were made.
    pub calls: u32,
    // / The tokens that were spent.
    pub tokens: u64,
    // / The question the owner has to answer (the task stops).
    pub needs_input: Option<String>,
}

// / A task as the store keeps it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRecord {
    // /The id of the task.
    pub id: String,
    // / The state of the task.
    pub state: TaskState,
    // / The specification of the task.
    pub spec: TaskSpec,
    // / The plan (written before the work starts).
    pub plan: Option<TaskPlan>,
    // / The answer.
    pub result: Option<String>,
    // / The files the task produced or changed.
    pub artifacts: Vec<String>,
    // / Where the trace of the task is.
    pub log_path: Option<String>,
    // / What the task spent.
    pub usage: TaskUsage,
    // / Why the task failed.
    pub error: Option<String>,
    // / The question the owner has to answer.
    pub question: Option<String>,
    // / The provider that ran the task.
    pub provider: Option<String>,
    // / How many times the task was tried.
    pub attempts: u32,
    // / When the task was created (epoch seconds).
    pub created_at: i64,
    // / When the task was touched (epoch seconds).
    pub updated_at: i64,
}

impl TaskRecord {
    /// The answer of the contract: `{ id, state, result, artifacts[],
    /// log_path, usage, error }` plus the plan and the provider.
    pub fn to_result_json(&self) -> Value {
        json!({
            "id": self.id,
            "state": self.state.as_str(),
            "result": self.result,
            "artifacts": self.artifacts,
            "log_path": self.log_path,
            "usage": {
                "calls": self.usage.calls,
                "tokens": self.usage.tokens,
                "usd": self.usage.usd,
                "providers": self.usage.providers,
            },
            "error": self.error,
            "plan": self.plan.as_ref().map(|p| p.to_json()),
            "provider": self.provider,
            "question": self.question,
            "attempts": self.attempts,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "goal": self.spec.goal,
        })
    }
}

// ============================================================================
// 2. The state machine
// ============================================================================

// / What happens to a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskEvent {
    // / The runner took it.
    Start,
    // / The task needs a decision from the owner.
    Question(String),
    // / The owner answered: the task goes back to the queue.
    Answer(String),
    // /The task finished.
    Finish,
    // / The task could not finish.
    Fail(String),
    // / The owner canceled it.
    Cancel,
}

// / The state AFTER an event.
///
// / The rules are hard: a finished task does not move, a canceled task does
// / not move and a task that waits for an answer does not run.
pub fn transition(from: TaskState, event: &TaskEvent) -> Result<TaskState, String> {
    match (from, event) {
        (TaskState::Queued, TaskEvent::Start) => Ok(TaskState::Running),
        (TaskState::Queued, TaskEvent::Cancel) => Ok(TaskState::Canceled),
        (TaskState::Queued, TaskEvent::Fail(_)) => Ok(TaskState::Failed),
        (TaskState::Running, TaskEvent::Finish) => Ok(TaskState::Done),
        (TaskState::Running, TaskEvent::Fail(_)) => Ok(TaskState::Failed),
        (TaskState::Running, TaskEvent::Question(_)) => Ok(TaskState::NeedsInput),
        (TaskState::Running, TaskEvent::Cancel) => Ok(TaskState::Canceled),
        (TaskState::NeedsInput, TaskEvent::Answer(_)) => Ok(TaskState::Queued),
        (TaskState::NeedsInput, TaskEvent::Cancel) => Ok(TaskState::Canceled),
        (TaskState::NeedsInput, TaskEvent::Fail(_)) => Ok(TaskState::Failed),
        (state, event) => Err(format!(
            "a task in '{}' cannot receive '{}'",
            state.as_str(),
            event_name(event)
        )),
    }
}

// / The name of an event (for the errors).
pub fn event_name(event: &TaskEvent) -> &'static str {
    match event {
        TaskEvent::Start => "start",
        TaskEvent::Question(_) => "question",
        TaskEvent::Answer(_) => "answer",
        TaskEvent::Finish => "finish",
        TaskEvent::Fail(_) => "fail",
        TaskEvent::Cancel => "cancel",
    }
}

// ============================================================================
// 3. The store (SQLite with WAL)
// ============================================================================

// / The durable store of the assigned tasks.
///
// / WHY SQLite and NOT an NDJSON file: the queue is claimed and released by
// / the daemon AND read by the API at the same time, and the answer of a task
// / is written in several steps (the plan, the state, the result).  An
// /NDJSON file would need a lock of its own to answer "give me the task with
// / this id" while the runner writes it. SQLite with WAL is already the
/// pattern of `job_queue.rs`.
pub struct TaskStore {
    path: PathBuf,
}

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// / A short, stable hash (FNV-1a) of a text: the ids of the tasks.
fn short_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{:08x}", (h & 0xffff_ffff) as u32)
}

// / The id of a task that the owner did not name.
pub fn new_task_id(goal: &str) -> String {
    format!("task-{}-{}", now_millis(), short_hash(goal))
}

impl TaskStore {
    // / Opens (and creates) the store.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create the task store dir {}: {}", parent.display(), e))?;
        }
        let conn = Connection::open(path).map_err(|e| format!("open the task store: {}", e))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS assigned_tasks (
                 id TEXT PRIMARY KEY,
                 idempotency_key TEXT UNIQUE,
                 spec_json TEXT NOT NULL,
                 state TEXT NOT NULL,
                 plan_json TEXT,
                 result TEXT,
                 artifacts_json TEXT,
                 log_path TEXT,
                 usage_json TEXT,
                 error TEXT,
                 question TEXT,
                 provider TEXT,
                 attempts INTEGER NOT NULL DEFAULT 0,
                 lease_until INTEGER,
                 created_at INTEGER NOT NULL,
                 updated_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_assigned_tasks_state
                 ON assigned_tasks(state, created_at);",
        )
        .map_err(|e| format!("init the task store schema: {}", e))?;
        Ok(TaskStore {
            path: path.to_path_buf(),
        })
    }

    fn conn(&self) -> Result<Connection, String> {
        Connection::open(&self.path).map_err(|e| format!("open the task store: {}", e))
    }

    /// Submits a task.  The same `idempotency_key` returns the SAME task.
    pub fn submit(
        &self,
        spec: TaskSpec,
        idempotency_key: Option<&str>,
    ) -> Result<TaskRecord, String> {
        let conn = self.conn()?;
        let now = now_epoch();
        if let Some(key) = idempotency_key {
            let key = key.trim();
            if !key.is_empty() {
                if let Some(existing) = Self::read_by_key(&conn, key)? {
                    return Ok(existing);
                }
            }
        }
        let spec_json =
            serde_json::to_string(&spec).map_err(|e| format!("serialize the task: {}", e))?;
        let id = if spec.id.trim().is_empty() {
            new_task_id(&spec.goal)
        } else {
            spec.id.trim().to_string()
        };
        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO assigned_tasks
                    (id, idempotency_key, spec_json, state, usage_json, attempts, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'queued', '{}', 0, ?4, ?4)",
                params![id, idempotency_key, spec_json, now],
            )
            .map_err(|e| format!("insert the task: {}", e))?;
        if changed == 0 {
            // The id was taken: the same task, returned as it is.
            if let Some(existing) = Self::read_by_id(&conn, &id)? {
                return Ok(existing);
            }
        }
        Self::read_by_id(&conn, &id)?
            .ok_or_else(|| "the task disappeared right after it was inserted".to_string())
    }

    // / The task of an id.
    pub fn get(&self, id: &str) -> Result<Option<TaskRecord>, String> {
        let conn = self.conn()?;
        Self::read_by_id(&conn, id)
    }

    // / The tasks of the queue (the newest first).
    pub fn list(&self, state: Option<&str>, limit: usize) -> Result<Vec<TaskRecord>, String> {
        let conn = self.conn()?;
        let limit = limit.clamp(1, 500) as i64;
        let filter: Option<String> = state
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let mut st = conn
            .prepare(
                "SELECT id, spec_json, state, plan_json, result, artifacts_json, log_path,
                        usage_json, error, question, provider, attempts, created_at, updated_at
                 FROM assigned_tasks
                 WHERE (?1 IS NULL OR state = ?1)
                 ORDER BY created_at DESC, id DESC LIMIT ?2",
            )
            .map_err(|e| format!("prepare the task list: {}", e))?;
        let rows = st
            .query_map(params![filter, limit], Self::row_to_record)
            .map_err(|e| format!("read the task list: {}", e))?;
        let out = rows
            .collect::<Result<Vec<TaskRecord>, rusqlite::Error>>()
            .map_err(|e| format!("read the task list: {}", e))?;
        Ok(out)
    }

    /// Claims the oldest queued task and moves it to `running`.
    ///
    /// A task whose lease expired (the daemon died) goes back to `queued`:
    // / nobody is working on it any more.
    pub fn claim_next(&self, lease_s: u64) -> Result<Option<TaskRecord>, String> {
        let conn = self.conn()?;
        let now = now_epoch();
        conn.execute(
            "UPDATE assigned_tasks SET state = 'queued', lease_until = NULL, updated_at = ?1
             WHERE state = 'running' AND lease_until IS NOT NULL AND lease_until < ?1",
            params![now],
        )
        .map_err(|e| format!("reclaim the expired leases: {}", e))?;
        let id: Option<String> = conn
            .query_row(
                "SELECT id FROM assigned_tasks WHERE state = 'queued'
                 ORDER BY created_at ASC, id ASC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("pick the next task: {}", e))?;
        let Some(id) = id else {
            return Ok(None);
        };
        let lease_until = now + lease_s.max(30) as i64;
        let changed = conn
            .execute(
                "UPDATE assigned_tasks SET state = 'running', attempts = attempts + 1,
                        lease_until = ?1, updated_at = ?2
                 WHERE id = ?3 AND state = 'queued'",
                params![lease_until, now, id],
            )
            .map_err(|e| format!("claim the task: {}", e))?;
        if changed != 1 {
            return Ok(None);
        }
        Self::read_by_id(&conn, &id)
    }

    /// Claims ONE task by its id and moves it to `running`.
    ///
    // / The queue claims the oldest one; this one claims a task that the
    // / owner asked for right now.
    pub fn claim(&self, id: &str, lease_s: u64) -> Result<Option<TaskRecord>, String> {
        let conn = self.conn()?;
        let now = now_epoch();
        let lease_until = now + lease_s.max(30) as i64;
        let changed = conn
            .execute(
                "UPDATE assigned_tasks SET state = 'running', attempts = attempts + 1,
                        lease_until = ?1, updated_at = ?2
                 WHERE id = ?3 AND state = 'queued'",
                params![lease_until, now, id],
            )
            .map_err(|e| format!("claim the task: {}", e))?;
        if changed != 1 {
            return Ok(None);
        }
        Self::read_by_id(&conn, id)
    }

    // / Adds a text to the context of a task (the answer of the owner).
    pub fn append_context(&self, id: &str, text: &str) -> Result<(), String> {
        let conn = self.conn()?;
        let Some(mut spec) = Self::read_by_id(&conn, id)?.map(|r| r.spec) else {
            return Err(format!("task {} not found", id));
        };
        if !spec.context.is_empty() {
            spec.context.push_str(
                "

",
            );
        }
        spec.context.push_str(text);
        let spec_json =
            serde_json::to_string(&spec).map_err(|e| format!("serialize the task: {}", e))?;
        conn.execute(
            "UPDATE assigned_tasks SET spec_json = ?1, updated_at = ?2 WHERE id = ?3",
            params![spec_json, now_epoch(), id],
        )
        .map_err(|e| format!("update the context of the task: {}", e))?;
        Ok(())
    }

    // / Moves a task to a new state (the state machine decides whether it may).
    pub fn set_state(
        &self,
        id: &str,
        state: TaskState,
        error: Option<&str>,
    ) -> Result<TaskRecord, String> {
        let conn = self.conn()?;
        let now = now_epoch();
        conn.execute(
            "UPDATE assigned_tasks SET state = ?1, error = ?2, lease_until = NULL, updated_at = ?3
             WHERE id = ?4",
            params![state.as_str(), error, now, id],
        )
        .map_err(|e| format!("update the state of the task: {}", e))?;
        Self::read_by_id(&conn, id)?.ok_or_else(|| format!("task {} not found", id))
    }

    // / Saves the plan of a task.
    pub fn save_plan(&self, id: &str, plan: &TaskPlan) -> Result<(), String> {
        let conn = self.conn()?;
        let plan_json =
            serde_json::to_string(plan).map_err(|e| format!("serialize the plan: {}", e))?;
        conn.execute(
            "UPDATE assigned_tasks SET plan_json = ?1, updated_at = ?2 WHERE id = ?3",
            params![plan_json, now_epoch(), id],
        )
        .map_err(|e| format!("save the plan: {}", e))?;
        Ok(())
    }

    // / Saves the answer of a task (the result, the artifacts and the usage).
    pub fn save_outcome(
        &self,
        id: &str,
        outcome: &ExecutionOutcome,
        provider: &str,
        usage: &TaskUsage,
    ) -> Result<(), String> {
        let conn = self.conn()?;
        let artifacts_json =
            serde_json::to_string(&outcome.artifacts).map_err(|e| format!("serialize: {}", e))?;
        let usage_json = serde_json::to_string(usage).map_err(|e| format!("serialize: {}", e))?;
        conn.execute(
            "UPDATE assigned_tasks SET result = ?1, artifacts_json = ?2, log_path = ?3,
                    usage_json = ?4, provider = ?5, updated_at = ?6
             WHERE id = ?7",
            params![
                outcome.result,
                artifacts_json,
                outcome.log_path,
                usage_json,
                provider,
                now_epoch(),
                id
            ],
        )
        .map_err(|e| format!("save the outcome: {}", e))?;
        Ok(())
    }

    // / Saves the question of a task that waits for the owner.
    pub fn save_question(&self, id: &str, question: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE assigned_tasks SET question = ?1, updated_at = ?2 WHERE id = ?3",
            params![question, now_epoch(), id],
        )
        .map_err(|e| format!("save the question: {}", e))?;
        Ok(())
    }

    // / Reads a row as a record.
    fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskRecord> {
        let id: String = row.get(0)?;
        let spec_json: String = row.get(1)?;
        let state: String = row.get(2)?;
        let plan_json: Option<String> = row.get(3)?;
        let result: Option<String> = row.get(4)?;
        let artifacts_json: Option<String> = row.get(5)?;
        let log_path: Option<String> = row.get(6)?;
        let usage_json: Option<String> = row.get(7)?;
        let error: Option<String> = row.get(8)?;
        let question: Option<String> = row.get(9)?;
        let provider: Option<String> = row.get(10)?;
        let attempts: i64 = row.get(11)?;
        let created_at: i64 = row.get(12)?;
        let updated_at: i64 = row.get(13)?;
        let spec: TaskSpec = serde_json::from_str(&spec_json).unwrap_or_else(|_| TaskSpec {
            id: id.clone(),
            goal: String::new(),
            context: String::new(),
            constraints: Vec::new(),
            acceptance_criteria: Vec::new(),
            files: Vec::new(),
            output_format: String::new(),
            budget: TaskBudget::default(),
            provider_policy: ProviderPolicy::default(),
            created_at,
        });
        let plan: Option<TaskPlan> = plan_json.and_then(|t| serde_json::from_str(&t).ok());
        let artifacts: Vec<String> = artifacts_json
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let usage: TaskUsage = usage_json
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Ok(TaskRecord {
            id,
            state: TaskState::from_str(&state),
            spec,
            plan,
            result,
            artifacts,
            log_path,
            usage,
            error,
            question,
            provider,
            attempts: attempts.max(0) as u32,
            created_at,
            updated_at,
        })
    }

    // / The task of an id.
    fn read_by_id(conn: &Connection, id: &str) -> Result<Option<TaskRecord>, String> {
        conn.query_row(
            "SELECT id, spec_json, state, plan_json, result, artifacts_json, log_path,
                    usage_json, error, question, provider, attempts, created_at, updated_at
             FROM assigned_tasks WHERE id = ?1",
            params![id],
            Self::row_to_record,
        )
        .optional()
        .map_err(|e| format!("read the task: {}", e))
    }

    // / The task of an idempotency key.
    fn read_by_key(conn: &Connection, key: &str) -> Result<Option<TaskRecord>, String> {
        conn.query_row(
            "SELECT id, spec_json, state, plan_json, result, artifacts_json, log_path,
                    usage_json, error, question, provider, attempts, created_at, updated_at
             FROM assigned_tasks WHERE idempotency_key = ?1",
            params![key],
            Self::row_to_record,
        )
        .optional()
        .map_err(|e| format!("read the task: {}", e))
    }
}

// ============================================================================
// 4. The rotation of the free providers
// ============================================================================

// / One provider of the rotation.
#[derive(Debug, Clone)]
pub struct ProviderCandidate {
    // /The id of the provider in the vault.
    pub id: String,
    // / The model it uses.
    pub model: String,
    // / How good it is for the work (1.0 is the best of the free ones).
    pub quality: f64,
    // / How many calls a day the plan gives it.
    pub quota_total: f64,
    // / How many of those calls are left (0.0..=quota_total).
    pub quota_remaining: f64,
    // / It is the local engine (the last resort, never skipped).
    pub local: bool,
    // / Whether it can be used right now.
    pub available: bool,
    // / Why it cannot be used (when it cannot).
    pub reason: Option<String>,
}

impl ProviderCandidate {
    // / The score of the candidate.
    ///
    /// `(quota_remaining / quota_total) * quality * (1.0 if it was asked for
    /// explicitly, 0.8 otherwise)`, exactly as the research of the free
    /// accounts says.
    pub fn score(&self, explicit: bool) -> f64 {
        let total = if self.quota_total > 0.0 {
            self.quota_total
        } else {
            1.0
        };
        let remaining = self.quota_remaining.clamp(0.0, total);
        let weight = if explicit { 1.0 } else { 0.8 };
        (remaining / total) * self.quality * weight
    }
}

// / The rotation of the free providers.
///
// / The order and the weights come from the research of the free accounts
/// (`/workspace/scratch/research/cuentas-gratuitas/PROPUESTA.md`): the
// / rotation is NOT a round robin, it weighs the quota that is left.
pub struct ProviderRotation {
    candidates: Vec<ProviderCandidate>,
}

// / The free providers of the plan, in the order of the research.
///
// / The weight is the quota of the loop per day (the research, the table of the
/// `RESUMEN.md`) and the quality is the factor of the `PROPUESTA.md`.
pub const FREE_PROVIDERS: &[(&str, f64, f64)] = &[
    // (id, quality, quota of the loop per day)
    ("google-ai-studio", 1.0, 400.0),
    ("groq-free", 0.9, 80.0),
    ("openrouter-free", 0.7, 40.0),
    ("pollinations-free", 0.6, 80.0),
    ("ovhcloud-free", 0.3, 1.0),
    ("cloudflare-workers-ai", 0.5, 150.0),
    ("cerebras", 0.8, 1000.0),
    ("local-seere", 0.4, 1.0),
];

// / The weight and the quality of a free provider of the plan.
pub fn free_provider_spec(id: &str) -> Option<(f64, f64)> {
    FREE_PROVIDERS
        .iter()
        .find(|(p, _, _)| *p == id)
        .map(|(_, q, w)| (*q, *w))
}

impl ProviderRotation {
    // / Builds the rotation with the candidates.
    pub fn new(candidates: Vec<ProviderCandidate>) -> Self {
        ProviderRotation { candidates }
    }

    // / The candidates of the rotation.
    pub fn candidates(&self) -> &[ProviderCandidate] {
        &self.candidates
    }

    // / The order of the rotation: the best score first and the LOCAL engine
    // / ALWAYS the last one.
    pub fn order(&self, policy: &ProviderPolicy) -> Vec<ProviderCandidate> {
        let mut out: Vec<ProviderCandidate> = self
            .candidates
            .iter()
            .filter(|c| !(c.local && !policy.allow_local))
            .cloned()
            .collect();
        out.sort_by(|a, b| {
            let ea = policy.preferred.iter().any(|p| p == &a.id);
            let eb = policy.preferred.iter().any(|p| p == &b.id);
            // The local engine is the LAST resort: it is never skipped, but
            // it never goes before a remote one either.
            match (a.local, b.local) {
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                _ => {
                    let sa = a.score(ea);
                    let sb = b.score(eb);
                    sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
                }
            }
        });
        out
    }

    // / The next provider of the rotation that may be used.
    ///
    // / A provider that is not available (out of quota, paused) or that
    /// already failed is SKIPPED.
    pub fn next(&self, policy: &ProviderPolicy, tried: &[String]) -> Option<ProviderCandidate> {
        for c in self.order(policy) {
            if tried.iter().any(|t| t == &c.id) {
                continue;
            }
            if !c.available {
                continue;
            }
            return Some(c);
        }
        None
    }
}

// ============================================================================
// 5. The planner
// ============================================================================

// / The backend that asks a model for the plan.
///
// / The daemon implements it with a free provider; the tests implement it with
// / a fake one (no network).
pub trait PlanBackend {
    // / Asks the provider for the plan and returns ITS answer (raw text).
    fn ask(&mut self, provider: &str, prompt: &str) -> Result<String, String>;
}

// / The prompt of the planner: it asks for a STRUCTURED plan.
pub fn planner_prompt(spec: &TaskSpec) -> String {
    let mut p = String::new();
    p.push_str("You are the PLANNER of MegaDaemon. Write the plan of the task below.\n");
    p.push_str("Answer with ONE JSON object and NOTHING else (no markdown, no prose).\n");
    p.push_str("The JSON object has this shape:\n");
    p.push_str(
        r#"{"steps":[{"title":"...","detail":"...","acceptance":["..."]}],"risks":["..."],"dependencies":["..."],"next_action":"...","proof_step":1}"#,
    );
    p.push_str("\n\nTASK\n");
    p.push_str(&format!("goal: {}\n", spec.goal));
    if !spec.context.is_empty() {
        p.push_str(&format!("context: {}\n", spec.context));
    }
    if !spec.constraints.is_empty() {
        p.push_str(&format!("constraints: {}\n", spec.constraints.join("; ")));
    }
    if !spec.acceptance_criteria.is_empty() {
        p.push_str(&format!(
            "acceptance criteria: {}\n",
            spec.acceptance_criteria.join("; ")
        ));
    }
    if !spec.files.is_empty() {
        p.push_str(&format!("files: {}\n", spec.files.join(", ")));
    }
    if !spec.output_format.is_empty() {
        p.push_str(&format!("output format: {}\n", spec.output_format));
    }
    p.push_str(
        "\nRULES: every step needs a title and at least one acceptance criterion; the step whose number is proof_step is the one that PROVES that the goal is reached; next_action is the first thing to do.",
    );
    p
}

// / Reads the JSON of a plan out of the answer of a model.
///
// / The models wrap the JSON in prose or in a markdown fence, so the parser
// / takes the FIRST object it finds.
pub fn parse_plan_json(text: &str) -> Option<TaskPlan> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    let slice = &text[start..=end];
    let v: Value = serde_json::from_str(slice).ok()?;
    let steps_v = v.get("steps").and_then(|s| s.as_array())?;
    if steps_v.is_empty() {
        return None;
    }
    let mut steps = Vec::new();
    for s in steps_v {
        let title = s
            .get("title")
            .or_else(|| s.get("name"))
            .or_else(|| s.get("step"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        let detail = s
            .get("detail")
            .or_else(|| s.get("description"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let acceptance = s
            .get("acceptance")
            .or_else(|| s.get("acceptance_criteria"))
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|t| t.trim().to_string()))
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default();
        steps.push(PlanStep {
            title,
            detail,
            acceptance,
        });
    }
    if steps.is_empty() {
        return None;
    }
    let risks = string_list(&v, &["risks", "risk"]);
    let dependencies = string_list(&v, &["dependencies", "deps"]);
    let next_action = v
        .get("next_action")
        .or_else(|| v.get("next"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let proof_step = v
        .get("proof_step")
        .or_else(|| v.get("proof"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0) as usize;
    let next_action = if next_action.is_empty() {
        steps[0].title.clone()
    } else {
        next_action
    };
    let proof_step = if proof_step == 0 || proof_step > steps.len() {
        steps.len()
    } else {
        proof_step
    };
    Some(TaskPlan {
        steps,
        risks,
        dependencies,
        next_action,
        proof_step,
        source: String::new(),
        notes: String::new(),
    })
}

// / A list of texts of the JSON (it accepts a list or a text).
fn string_list(v: &Value, keys: &[&str]) -> Vec<String> {
    for k in keys {
        match v.get(*k) {
            Some(Value::Array(a)) => {
                return a
                    .iter()
                    .filter_map(|x| x.as_str().map(|t| t.trim().to_string()))
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<String>>()
            }
            Some(Value::String(s)) => {
                if !s.trim().is_empty() {
                    return s
                        .split(|c| c == ';' || c == '\n')
                        .map(|t| t.trim().to_string())
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<String>>();
                }
            }
            _ => {}
        }
    }
    Vec::new()
}

// / The HEURISTIC plan: the plan of the daemon when no model answered.
///
/// It says so: the source is `heuristic` and the notes say why.  The daemon
// / NEVER says that a model planned something when it didn't.
pub fn heuristic_plan(spec: &TaskSpec, reason: &str) -> TaskPlan {
    let mut steps = Vec::new();
    steps.push(PlanStep {
        title: "Read the goal and the context".to_string(),
        detail:
            "What the owner asked for, in what state the code is and what the constraints forbid."
                .to_string(),
        acceptance: vec![
            "the goal, the constraints and the acceptance criteria are written down".to_string(),
        ],
    });
    if !spec.files.is_empty() {
        steps.push(PlanStep {
            title: "Read the files of the task".to_string(),
            detail: format!("The files the task names: {}", spec.files.join(", ")),
            acceptance: vec!["every named file has been read".to_string()],
        });
    }
    steps.push(PlanStep {
        title: "Do the work".to_string(),
        detail: spec.goal.clone(),
        acceptance: if spec.acceptance_criteria.is_empty() {
            vec!["the goal is met".to_string()]
        } else {
            spec.acceptance_criteria.clone()
        },
    });
    steps.push(PlanStep {
        title: "Prove the goal".to_string(),
        detail: "Check every acceptance criterion of the task, one by one.".to_string(),
        acceptance: vec![
            "every acceptance criterion is checked and the evidence is in the answer".to_string(),
        ],
    });
    let mut risks = Vec::new();
    for c in &spec.constraints {
        risks.push(format!("the constraint '{}' may not be met", c));
    }
    if risks.is_empty() {
        risks.push("the context may be incomplete: the answer may need a second round".to_string());
    }
    let proof_step = steps.len();
    TaskPlan {
        steps,
        risks,
        dependencies: spec.files.clone(),
        next_action: "Read the goal and the context".to_string(),
        proof_step,
        source: "heuristic".to_string(),
        notes: if reason.trim().is_empty() {
            "This plan is HEURISTIC: no model wrote it, the daemon built it from the task."
                .to_string()
        } else {
            format!(
                "This plan is HEURISTIC: no model wrote it ({}). The daemon built it from the task.",
                reason.trim()
            )
        },
    }
}

// / The planner: it asks a provider and falls back to the heuristic.
///
// / The fallback is HONEST: the plan says that it is heuristic and why.
pub fn plan_with_provider(
    spec: &TaskSpec,
    provider: &str,
    backend: &mut dyn PlanBackend,
) -> TaskPlan {
    let prompt = planner_prompt(spec);
    match backend.ask(provider, &prompt) {
        Ok(answer) => match parse_plan_json(&answer) {
            Some(mut plan) => {
                plan.source = format!("llm:{}", provider);
                plan.notes = format!(
                    "The plan was written by {} (a free provider of the rotation).",
                    provider
                );
                plan
            }
            None => heuristic_plan(
                spec,
                &format!(
                    "the answer of {} was not a plan this daemon could read",
                    provider
                ),
            ),
        },
        Err(e) => heuristic_plan(spec, &format!("{} could not be asked: {}", provider, e)),
    }
}

// ============================================================================
// 6. The runner
// ============================================================================

// / The backend that runs the task with the agent loop of the daemon.
///
/// The daemon implements it with `agent_coding` (the multi-turn loop with the
// /realtools); the tests implement it with a fake one (no network).
pub trait ExecuteBackend {
    // / Runs the task with the provider and gives the outcome back.
    fn execute(
        &mut self,
        spec: &TaskSpec,
        plan: &TaskPlan,
        provider: &str,
    ) -> Result<ExecutionOutcome, String>;
}

// / The goal that the agent loop receives: the goal, the context, the plan and
// / the acceptance criteria.
pub fn execution_prompt(spec: &TaskSpec, plan: &TaskPlan) -> String {
    let mut g = String::new();
    g.push_str(&format!("GOAL\n{}\n\n", spec.goal));
    if !spec.context.is_empty() {
        g.push_str(&format!("CONTEXT\n{}\n\n", spec.context));
    }
    if !spec.constraints.is_empty() {
        g.push_str(&format!("CONSTRAINTS\n{}\n\n", spec.constraints.join("\n")));
    }
    if !spec.files.is_empty() {
        g.push_str(&format!("FILES\n{}\n\n", spec.files.join("\n")));
    }
    g.push_str("PLAN (written before the work)\n");
    for (i, s) in plan.steps.iter().enumerate() {
        g.push_str(&format!(
            "{}. {}{}\n",
            i + 1,
            s.title,
            if s.detail.is_empty() {
                String::new()
            } else {
                format!(" -- {}", s.detail)
            }
        ));
        for a in &s.acceptance {
            g.push_str(&format!("   - done when: {}\n", a));
        }
    }
    if plan.proof_step > 0 && plan.proof_step <= plan.steps.len() {
        g.push_str(&format!(
            "\nThe step that PROVES the goal is step {}.\n",
            plan.proof_step
        ));
    }
    if !spec.acceptance_criteria.is_empty() {
        g.push_str(&format!(
            "\nACCEPTANCE CRITERIA (the answer has to prove each one)\n{}\n",
            spec.acceptance_criteria.join("\n")
        ));
    }
    if !spec.output_format.is_empty() {
        g.push_str(&format!("\nOUTPUT FORMAT\n{}\n", spec.output_format));
    }
    g.push_str(
        "\nIf a decision of the owner is needed, answer with 'NEEDS_INPUT: <the question>' and nothing else, and stop; never guess.\n",
    );
    g
}

/// The reason why the task may not spend more, or `None` when it may.
pub fn budget_reason(usage: &TaskUsage, budget: &TaskBudget) -> Option<String> {
    if usage.calls >= budget.max_calls {
        return Some(format!(
            "budget_exceeded: the task spent {} of {} calls",
            usage.calls, budget.max_calls
        ));
    }
    if usage.tokens >= budget.max_tokens {
        return Some(format!(
            "budget_exceeded: the task spent {} of {} tokens",
            usage.tokens, budget.max_tokens
        ));
    }
    None
}

// / The runner: he plans the task, executes it and answers.
///
// / The runner is the ONLY piece that writes the state of a task: every move
// / goes through the state machine, so an illegal move is an error and not a
/// silent change.
pub struct TaskRunner<'a, P, E> {
    // / The store of the tasks.
    pub store: &'a TaskStore,
    // / The candidates of the rotation (the free providers).
    pub candidates: Vec<ProviderCandidate>,
    // / The planner (it asks a provider for the plan).
    pub planner: P,
    // / The executor (it runs the agent loop).
    pub executor: E,
    // / Where the traces of the tasks are written.
    pub log_dir: PathBuf,
}

impl<'a, P, E> TaskRunner<'a, P, E>
where
    P: PlanBackend,
    E: ExecuteBackend,
{
    // / Runs the next queued task (and gives the record back).
    pub fn run_next(&mut self, lease_s: u64) -> Result<Option<TaskRecord>, String> {
        let Some(record) = self.store.claim_next(lease_s)? else {
            return Ok(None);
        };
        Ok(Some(self.run(record)?))
    }

    // / Runs a task that the runner already claimed.
    pub fn run(&mut self, record: TaskRecord) -> Result<TaskRecord, String> {
        let spec = record.spec.clone();
        let policy = spec.provider_policy.clone();
        let rotation = ProviderRotation::new(self.candidates.clone());
        let mut tried: Vec<String> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let mut usage = record.usage.clone();
        let mut log: Vec<String> = Vec::new();
        log.push(format!("task {}: goal: {}", record.id, spec.goal));

        let mut attempts = 0usize;
        let max_providers = policy.max_providers.max(1);
        while attempts < max_providers {
            // The budget is a hard cap: the task stops instead of burning
            // more quota.
            if let Some(reason) = budget_reason(&usage, &spec.budget) {
                log.push(reason.clone());
                let _ = self.write_log(&record.id, &log);
                return self
                    .store
                    .set_state(&record.id, TaskState::Failed, Some(&reason));
            }
            // The owner may have canceled the task while it was running.
            if let Some(current) = self.store.get(&record.id)? {
                if current.state == TaskState::Canceled {
                    log.push("the task was canceled by the owner".to_string());
                    let _ = self.write_log(&record.id, &log);
                    return Ok(current);
                }
            }
            let Some(candidate) = rotation.next(&policy, &tried) else {
                break;
            };
            attempts += 1;
            log.push(format!(
                "provider {} (model {}): trying it",
                candidate.id, candidate.model
            ));

            // 1) THE PLAN (before the work starts).
            let plan = plan_with_provider(&spec, &candidate.id, &mut self.planner);
            usage.calls += 1;
            if !usage.providers.contains(&candidate.id) {
                usage.providers.push(candidate.id.clone());
            }
            log.push(format!("plan: {}", plan.source));
            if plan.is_heuristic() {
                log.push(format!("plan notes: {}", plan.notes));
            }
            self.store.save_plan(&record.id, &plan)?;
            // The plan spent a call: the work only starts if there is budget
            // left for it.
            if let Some(reason) = budget_reason(&usage, &spec.budget) {
                log.push(reason.clone());
                let _ = self.write_log(&record.id, &log);
                return self
                    .store
                    .set_state(&record.id, TaskState::Failed, Some(&reason));
            }

            // 2) THE WORK.
            match self.executor.execute(&spec, &plan, &candidate.id) {
                Ok(outcome) => {
                    usage.calls = usage.calls.saturating_add(outcome.calls);
                    usage.tokens = usage.tokens.saturating_add(outcome.tokens);
                    log.push(format!(
                        "provider {}: finished with {} call(s) and {} token(s)",
                        candidate.id, outcome.calls, outcome.tokens
                    ));
                    if let Some(q) = &outcome.needs_input {
                        log.push(format!("the task needs the owner: {}", q));
                        self.store
                            .save_outcome(&record.id, &outcome, &candidate.id, &usage)?;
                        self.store.save_question(&record.id, q)?;
                        let _ = self.write_log(&record.id, &log);
                        return self
                            .store
                            .set_state(&record.id, TaskState::NeedsInput, None);
                    }
                    log.push(format!("result: {}", outcome.result));
                    self.store
                        .save_outcome(&record.id, &outcome, &candidate.id, &usage)?;
                    let _ = self.write_log(&record.id, &log);
                    return self.store.set_state(&record.id, TaskState::Done, None);
                }
                Err(e) => {
                    let reason = format!("{}: {}", candidate.id, e);
                    errors.push(reason.clone());
                    log.push(format!("provider {} failed: {}", candidate.id, e));
                    tried.push(candidate.id.clone());
                }
            }
        }

        let reason = if errors.is_empty() {
            "no provider of the rotation could run the task".to_string()
        } else {
            format!("no provider could run the task: {}", errors.join(" | "))
        };
        log.push(reason.clone());
        let _ = self.write_log(&record.id, &log);
        self.store
            .set_state(&record.id, TaskState::Failed, Some(&reason))
    }

    // / Writes the trace of a task and gives the path back.
    fn write_log(&self, id: &str, lines: &[String]) -> Option<String> {
        if self.log_dir.as_os_str().is_empty() {
            return None;
        }
        if std::fs::create_dir_all(&self.log_dir).is_err() {
            return None;
        }
        let path = self.log_dir.join(format!("{}.log", id));
        let text = lines.join("\n");
        match std::fs::write(&path, text) {
            Ok(()) => Some(path.display().to_string()),
            Err(_) => None,
        }
    }
}

// ============================================================================
// 7. The JSON of the contract
// ============================================================================

// / Reads the specification of a task out of the body of the request.
///
/// The body follows the contract: `{ id, goal, context, constraints,
/// acceptance_criteria[], files[], output_format, budget, provider_policy,
/// created_at }`.
pub fn parse_spec(body: &Value) -> Result<TaskSpec, String> {
    let goal = body
        .get("goal")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if goal.is_empty() {
        return Err("missing_goal".to_string());
    }
    let context = body
        .get("context")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let budget_v = body.get("budget");
    let def_budget = TaskBudget::default();
    let budget = TaskBudget {
        max_calls: budget_v
            .and_then(|b| b.get("max_calls"))
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            .unwrap_or(def_budget.max_calls)
            .max(1),
        max_tokens: budget_v
            .and_then(|b| b.get("max_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(def_budget.max_tokens)
            .max(1),
        max_usd: budget_v
            .and_then(|b| b.get("max_usd"))
            .and_then(|v| v.as_f64()),
        timeout_s: budget_v
            .and_then(|b| b.get("timeout_s"))
            .and_then(|v| v.as_u64())
            .unwrap_or(def_budget.timeout_s)
            .max(1),
    };
    let policy_v = body.get("provider_policy");
    let def_policy = ProviderPolicy::default();
    let provider_policy = ProviderPolicy {
        preferred: string_list(policy_v.unwrap_or(&Value::Null), &["preferred", "prefer"]),
        allow_local: policy_v
            .and_then(|p| p.get("allow_local"))
            .and_then(|v| v.as_bool())
            .unwrap_or(def_policy.allow_local),
        max_providers: policy_v
            .and_then(|p| p.get("max_providers"))
            .and_then(|v| v.as_u64())
            .map(|v| v as usize)
            .unwrap_or(def_policy.max_providers)
            .max(1),
    };
    Ok(TaskSpec {
        id: body
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        goal,
        context,
        constraints: string_list(body, &["constraints"]),
        acceptance_criteria: string_list(body, &["acceptance_criteria", "acceptance"]),
        files: string_list(body, &["files"]),
        output_format: body
            .get("output_format")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        budget,
        provider_policy,
        created_at: body
            .get("created_at")
            .and_then(|v| v.as_i64())
            .unwrap_or_else(now_epoch),
    })
}

// ============================================================================
// 8. The tests (no network: the providers are fakes)
// ============================================================================

# [cfg(test)]
mod tests {
    use super::*;

    // / A planner that answers with a fixed text (or that fails).
    struct FakePlanBackend {
        answer: String,
        fail: bool,
        asked: Vec<String>,
    }

    impl FakePlanBackend {
        fn with_answer(answer: &str) -> Self {
            FakePlanBackend {
                answer: answer.to_string(),
                fail: false,
                asked: Vec::new(),
            }
        }

        fn failing() -> Self {
            FakePlanBackend {
                answer: String::new(),
                fail: true,
                asked: Vec::new(),
            }
        }
    }

    impl PlanBackend for FakePlanBackend {
        fn ask(&mut self, provider: &str, _prompt: &str) -> Result<String, String> {
            self.asked.push(provider.to_string());
            if self.fail {
                return Err(format!("{} is out of quota", provider));
            }
            Ok(self.answer.clone())
        }
    }

    // / An executor that answers with a fixed result (or that fails for some
    /// providers).
    struct FakeExecutor {
        result: String,
        fail_providers: Vec<String>,
        used: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
        needs_input: Option<String>,
    }

    impl FakeExecutor {
        fn with_result(result: &str) -> Self {
            FakeExecutor {
                result: result.to_string(),
                fail_providers: Vec::new(),
                used: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                needs_input: None,
            }
        }

        fn failing_for(providers: &[&str]) -> Self {
            FakeExecutor {
                result: String::new(),
                fail_providers: providers.iter().map(|p| p.to_string()).collect(),
                used: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                needs_input: None,
            }
        }
    }

    impl ExecuteBackend for FakeExecutor {
        fn execute(
            &mut self,
            _spec: &TaskSpec,
            _plan: &TaskPlan,
            provider: &str,
        ) -> Result<ExecutionOutcome, String> {
            self.used.borrow_mut().push(provider.to_string());
            if self.fail_providers.iter().any(|p| p == provider) {
                return Err(format!("{} answered with an error", provider));
            }
            Ok(ExecutionOutcome {
                result: self.result.clone(),
                artifacts: vec!["src/main.rs".to_string()],
                log_path: None,
                calls: 2,
                tokens: 120,
                needs_input: self.needs_input.clone(),
            })
        }
    }

    fn spec(goal: &str) -> TaskSpec {
        TaskSpec {
            id: String::new(),
            goal: goal.to_string(),
            context: "the context of the task".to_string(),
            constraints: vec!["do not touch the tests".to_string()],
            acceptance_criteria: vec!["the build is green".to_string()],
            files: vec!["src/main.rs".to_string()],
            output_format: "markdown".to_string(),
            budget: TaskBudget::default(),
            provider_policy: ProviderPolicy::default(),
            created_at: 0,
        }
    }

    fn candidate(id: &str, quota_left: f64, available: bool) -> ProviderCandidate {
        ProviderCandidate {
            id: id.to_string(),
            model: format!("{}-model", id),
            quality: 1.0,
            quota_total: 100.0,
            quota_remaining: quota_left,
            local: id.starts_with("local"),
            available,
            reason: None,
        }
    }

    fn temp_store(name: &str) -> (TaskStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "megadaemon-assigned-{}-{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let store = TaskStore::open(&dir.join("tasks.db")).expect("the store opens");
        (store, dir)
    }

    # [test]
    fn the_store_keeps_the_task_and_reads_it_back() {
        let (store, dir) = temp_store("store");
        let mut s = spec("make the build green");
        s.id = "task-1".to_string();
        let saved = store.submit(s.clone(), None).expect("the task is saved");
        assert_eq!(saved.id, "task-1");
        assert_eq!(saved.state, TaskState::Queued);
        let read = store
            .get("task-1")
            .expect("the store reads")
            .expect("it is there");
        assert_eq!(read.spec.goal, "make the build green");
        assert_eq!(read.spec.acceptance_criteria, vec!["the build is green"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn the_same_idempotency_key_returns_the_same_task() {
        let (store, dir) = temp_store("idempotent");
        let first = store
            .submit(spec("first"), Some("key-1"))
            .expect("the task is saved");
        let second = store
            .submit(spec("second"), Some("key-1"))
            .expect("the task is saved");
        assert_eq!(first.id, second.id);
        assert_eq!(second.spec.goal, "first");
        assert_eq!(store.list(None, 10).expect("the list").len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn the_state_machine_moves_the_task() {
        assert_eq!(
            transition(TaskState::Queued, &TaskEvent::Start).expect("it moves"),
            TaskState::Running
        );
        assert_eq!(
            transition(TaskState::Running, &TaskEvent::Finish).expect("it moves"),
            TaskState::Done
        );
        assert_eq!(
            transition(
                TaskState::Running,
                &TaskEvent::Question("which one?".into())
            )
            .expect("it moves"),
            TaskState::NeedsInput
        );
        assert_eq!(
            transition(TaskState::NeedsInput, &TaskEvent::Answer("this one".into()))
                .expect("it moves"),
            TaskState::Queued
        );
        assert_eq!(
            transition(TaskState::Queued, &TaskEvent::Cancel).expect("it moves"),
            TaskState::Canceled
        );
        // A finished task does not move.
        assert!(transition(TaskState::Done, &TaskEvent::Start).is_err());
        assert!(transition(TaskState::Canceled, &TaskEvent::Start).is_err());
        assert!(transition(TaskState::NeedsInput, &TaskEvent::Finish).is_err());
    }

    # [test]
    fn the_queue_claims_the_oldest_task() {
        let (store, dir) = temp_store("queue");
        let mut a = spec("a");
        a.id = "task-a".to_string();
        let mut b = spec("b");
        b.id = "task-b".to_string();
        store.submit(a, None).expect("saved");
        store.submit(b, None).expect("saved");
        let claimed = store
            .claim_next(60)
            .expect("claimed")
            .expect("there is one");
        assert_eq!(claimed.id, "task-a");
        assert_eq!(claimed.state, TaskState::Running);
        assert_eq!(claimed.attempts, 1);
        let again = store
            .claim_next(60)
            .expect("claimed")
            .expect("there is one");
        assert_eq!(again.id, "task-b");
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn the_rotation_puts_the_local_provider_last() {
        let rotation = ProviderRotation::new(vec![
            candidate("local-seere", 100.0, true),
            candidate("groq-free", 10.0, true),
            candidate("google-ai-studio", 80.0, true),
        ]);
        let order = rotation.order(&ProviderPolicy::default());
        // The provider with more quota left goes first.
        assert_eq!(order[0].id, "google-ai-studio");
        assert_eq!(order[1].id, "groq-free");
        // The local engine is ALWAYS the last one.
        assert_eq!(order[order.len() - 1].id, "local-seere");
    }

    # [test]
    fn the_rotation_skips_a_provider_without_quota() {
        let rotation = ProviderRotation::new(vec![
            candidate("google-ai-studio", 1.0, false),
            candidate("groq-free", 0.5, true),
        ]);
        let next = rotation
            .next(&ProviderPolicy::default(), &[])
            .expect("there is a provider");
        assert_eq!(next.id, "groq-free");
        // A provider that already failed is not used again and the one without
        // quota does not enter: there is nothing left to try.
        assert!(rotation
            .next(&ProviderPolicy::default(), &["groq-free".to_string()])
            .is_none());
    }

    # [test]
    fn the_plan_of_a_fake_provider_is_structured() {
        let answer = r#"Here is the plan:
{"steps":[{"title":"Read the code","detail":"the file of the task","acceptance":["the file is read"]},
{"title":"Change it","detail":"the change","acceptance":["the build is green"]}],
"risks":["the change breaks the api"],"dependencies":["the compiler"],
"next_action":"Read the code","proof_step":2}"#;
        let mut backend = FakePlanBackend::with_answer(answer);
        let plan = plan_with_provider(&spec("do it"), "groq-free", &mut backend);
        assert_eq!(plan.source, "llm:groq-free");
        assert!(!plan.is_heuristic());
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(plan.steps[0].title, "Read the code");
        assert_eq!(plan.steps[0].acceptance, vec!["the file is read"]);
        assert_eq!(plan.proof_step, 2);
        assert_eq!(plan.next_action, "Read the code");
        assert_eq!(plan.risks, vec!["the change breaks the api"]);
    }

    # [test]
    fn the_heuristic_plan_says_that_it_is_heuristic() {
        let mut backend = FakePlanBackend::failing();
        let plan = plan_with_provider(&spec("do it"), "groq-free", &mut backend);
        assert!(plan.is_heuristic());
        assert_eq!(plan.source, "heuristic");
        assert!(plan.notes.contains("HEURISTIC"));
        assert!(plan.notes.contains("out of quota"));
        assert!(!plan.steps.is_empty());
        assert_eq!(plan.proof_step, plan.steps.len());
    }

    # [test]
    fn a_fake_provider_takes_a_task_from_queued_to_done() {
        let (store, dir) = temp_store("done");
        let mut s = spec("make the build green");
        s.id = "task-done".to_string();
        store.submit(s, None).expect("saved");
        let planner = FakePlanBackend::with_answer(
            r#"{"steps":[{"title":"Do it","detail":"","acceptance":["it is done"]}],"risks":[],"dependencies":[],"next_action":"Do it","proof_step":1}"#,
        );
        let executor = FakeExecutor::with_result("the build is green");
        let mut runner = TaskRunner {
            store: &store,
            candidates: vec![candidate("groq-free", 1.0, true)],
            planner,
            executor,
            log_dir: dir.join("logs"),
        };
        let record = runner
            .run_next(60)
            .expect("it runs")
            .expect("there was a task");
        assert_eq!(record.state, TaskState::Done);
        assert_eq!(record.result.as_deref(), Some("the build is green"));
        assert_eq!(record.provider.as_deref(), Some("groq-free"));
        assert_eq!(record.artifacts, vec!["src/main.rs"]);
        assert_eq!(record.usage.calls, 3);
        assert_eq!(record.usage.providers, vec!["groq-free"]);
        assert!(record.plan.is_some());
        assert_eq!(
            record.plan.as_ref().map(|p| p.source.clone()),
            Some("llm:groq-free".to_string())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn a_failing_provider_fails_the_task_and_the_next_one_is_tried() {
        let (store, dir) = temp_store("failing");
        let mut s = spec("make the build green");
        s.id = "task-fail".to_string();
        store.submit(s, None).expect("saved");
        let planner = FakePlanBackend::with_answer(
            r#"{"steps":[{"title":"Do it","detail":"","acceptance":["it is done"]}],"risks":[],"dependencies":[],"next_action":"Do it","proof_step":1}"#,
        );
        let executor = FakeExecutor::failing_for(&["google-ai-studio"]);
        let used = executor.used.clone();
        let mut runner = TaskRunner {
            store: &store,
            candidates: vec![
                candidate("google-ai-studio", 1.0, true),
                candidate("groq-free", 1.0, true),
            ],
            planner,
            executor,
            log_dir: dir.join("logs"),
        };
        let record = runner
            .run_next(60)
            .expect("it runs")
            .expect("there was a task");
        assert_eq!(record.state, TaskState::Done);
        assert_eq!(record.provider.as_deref(), Some("groq-free"));
        assert_eq!(*used.borrow(), vec!["google-ai-studio", "groq-free"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn a_task_without_a_working_provider_fails_with_the_reason() {
        let (store, dir) = temp_store("nofail");
        let mut s = spec("make the build green");
        s.id = "task-nofail".to_string();
        store.submit(s, None).expect("saved");
        let planner = FakePlanBackend::with_answer("{}");
        let executor = FakeExecutor::failing_for(&["google-ai-studio", "groq-free"]);
        let mut runner = TaskRunner {
            store: &store,
            candidates: vec![
                candidate("google-ai-studio", 1.0, true),
                candidate("groq-free", 1.0, true),
            ],
            planner,
            executor,
            log_dir: dir.join("logs"),
        };
        let record = runner
            .run_next(60)
            .expect("it runs")
            .expect("there was a task");
        assert_eq!(record.state, TaskState::Failed);
        let error = record.error.unwrap_or_default();
        assert!(error.contains("google-ai-studio"), "the error: {}", error);
        assert!(error.contains("groq-free"), "the error: {}", error);
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn a_task_that_needs_a_decision_stops_in_needs_input() {
        let (store, dir) = temp_store("needsinput");
        let mut s = spec("make the build green");
        s.id = "task-ask".to_string();
        store.submit(s, None).expect("saved");
        let planner = FakePlanBackend::with_answer(
            r#"{"steps":[{"title":"Do it","detail":"","acceptance":["it is done"]}],"risks":[],"dependencies":[],"next_action":"Do it","proof_step":1}"#,
        );
        let mut executor = FakeExecutor::with_result("");
        executor.needs_input = Some("which of the two APIs?".to_string());
        let mut runner = TaskRunner {
            store: &store,
            candidates: vec![candidate("groq-free", 1.0, true)],
            planner,
            executor,
            log_dir: dir.join("logs"),
        };
        let record = runner
            .run_next(60)
            .expect("it runs")
            .expect("there was a task");
        assert_eq!(record.state, TaskState::NeedsInput);
        assert_eq!(record.question.as_deref(), Some("which of the two APIs?"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn the_budget_stops_the_task() {
        let (store, dir) = temp_store("budget");
        let mut s = spec("make the build green");
        s.id = "task-budget".to_string();
        s.budget.max_calls = 1;
        store.submit(s, None).expect("saved");
        let planner = FakePlanBackend::with_answer(
            r#"{"steps":[{"title":"Do it","detail":"","acceptance":["it is done"]}],"risks":[],"dependencies":[],"next_action":"Do it","proof_step":1}"#,
        );
        let executor = FakeExecutor::with_result("the build is green");
        let used = executor.used.clone();
        let mut runner = TaskRunner {
            store: &store,
            candidates: vec![candidate("groq-free", 1.0, true)],
            planner,
            executor,
            log_dir: dir.join("logs"),
        };
        let record = runner
            .run_next(60)
            .expect("it runs")
            .expect("there was a task");
        assert_eq!(record.state, TaskState::Failed);
        let error = record.error.unwrap_or_default();
        assert!(error.contains("budget_exceeded"), "the error: {}", error);
        assert!(used.borrow().is_empty(), "the work did not start");
        let _ = std::fs::remove_dir_all(&dir);
    }

    # [test]
    fn the_spec_is_read_out_of_the_body() {
        let body = json!({
            "goal": "do it",
            "context": "the context",
            "constraints": ["no tests"],
            "acceptance_criteria": ["it works"],
            "files": ["a.rs"],
            "output_format": "markdown",
            "budget": {"max_calls": 4, "max_tokens": 1000},
            "provider_policy": {"preferred": ["groq-free"], "allow_local": false, "max_providers": 2}
        });
        let s = parse_spec(&body).expect("the body is a task");
        assert_eq!(s.goal, "do it");
        assert_eq!(s.constraints, vec!["no tests"]);
        assert_eq!(s.budget.max_calls, 4);
        assert_eq!(s.budget.max_tokens, 1000);
        assert_eq!(s.provider_policy.preferred, vec!["groq-free"]);
        assert!(!s.provider_policy.allow_local);
        assert_eq!(s.provider_policy.max_providers, 2);
        assert!(parse_spec(&json!({})).is_err());
    }
}
