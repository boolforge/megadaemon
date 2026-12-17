//! MegaDaemon v15 — **Service bus**: unified catalog of MODELS and
//! AGENTS/SERVICES, with automatic selection by task type, real *fallback*,
//! and per-tick/per-day budget.
//!
//! # Why it exists
//!
//! The daemon had loose pieces: `providers.rs` with 13 LLM providers,
//! `mesh.rs` with the swarm board, `agent_voice.rs` with the daemon voice,
//! `repo_updates.rs`/`git_ops.rs` for GitHub. But **nothing tied them
//! together**: voice picked a model manually (`LlmBrain::provider_id`),
//! there was no way to know if a service was alive without making up an
//! answer, and there was no budget (the swarm could burn a full day's
//! quota on a bad decision).
//!
//! This module is the **catalog + selection policy**:
//!
//! * **MODELS**: what lives in `providers.rs` (MiniMax, Gemini, Groq,
//!   OpenRouter, GLM, Pollinations, local SEERE, ...).
//! * **AGENTS/SERVICES**: the other MegaDaemon nodes (mesh peers),
//! Antigravity as a client, third-party MCP servers and tools
//!   local tools.
//!
//! Each entry has exactly the fields that the master plan asks for:
//! `id, kind, endpoint, auth_kind, health, latency, cost_estimate,
//! capabilities, enabled`.
//!
//! # Hard rules
//!
//! * **Health is never invented.** A newly built entrance has
//!   `health.available = false` and `reason = "sin comprobar"`. Only a
//! actual checking (a TCP `connect()`, a mesh `last_seen`) can
//! set `available = true`, and the failure reason is always saved.
//! * **No secret travels in the catalog.** Only one credential is
//! publishes the *how* (`auth_kind`) and *where* (`auth_ref` = file path
//! of secrets).  Neither the key, nor its prefix, nor its hash.
//! * **Budget rules.** If the call would cost more than what is left
//! of the tick or of the day, the service is not chosen (not even if it is the only one).
//! * **The fallback is real**: if the chosen provider fails, the
//! next in the chain and the attempt is noted.
//!
//! This module **does not talk to anyone**: it decides.  The one who executes is the
//! caller (voice, MCP tool, UI).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Catalog schema version (used by the UI to detect drift).
pub const SERVICE_BUS_SCHEMA: &str = "service-bus/v1";

/// The schema of the catalog of the bus.
pub fn esquema() -> String {
    crate::effective_config::string_de("red.service_bus_schema", SERVICE_BUS_SCHEMA)
}

/// The timeout of the TCP probe of a service of the bus (milliseconds).
pub fn timeout_probe_ms() -> u64 {
    crate::effective_config::u64_de("red.service_bus_timeout_probe_ms", 1500)
}

/// The output tokens assumed when the cost of a decision call is estimated.
pub fn tokens_estimados() -> u32 {
    crate::effective_config::u64_de("red.service_bus_output_tokens", 256).min(u32::MAX as u64)
        as u32
}

/// The name of the Antigravity server inside the MCP config.
pub fn nombre_servidor() -> String {
    crate::effective_config::string_de("red.service_bus_server_name", ANTIGRAVITY_SERVER_NAME)
}

/// Types of tasks that the bus knows how to route.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskType {
    /// Decide/ask/answer (voice prompt).
    Inference,
    /// Write or fix code.
    Build,
    /// Analyze data, binaries, or logs.
    Analysis,
    /// Draft human-readable text.
    Writing,
}

impl TaskType {
    /// Stable name (`inference`, `build`, `analysis`, `writing`).
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskType::Inference => "inference",
            TaskType::Build => "build",
            TaskType::Analysis => "analysis",
            TaskType::Writing => "writing",
        }
    }

    /// Parses the name (also accepts Spanish: `inferencia`, `análisis`,
    /// `redacción`).
    pub fn parse(s: &str) -> Option<TaskType> {
        let k = s.trim().to_lowercase();
        let k = k
            .replace('ó', "o")
            .replace('í', "i")
            .replace('á', "a")
            .replace('é', "e")
            .replace('ú', "u");
        Some(match k.as_str() {
            "inference" | "inferencia" | "infer" | "decide" | "decision" => TaskType::Inference,
            "build" | "code" | "codigo" | "programacion" => TaskType::Build,
            "analysis" | "analisis" | "analyze" | "reasoning" => TaskType::Analysis,
            "writing" | "redaccion" | "write" | "draft" | "text" => TaskType::Writing,
            _ => return None,
        })
    }

    /// Capacities that a service must have for this type of task.
    pub fn required_capabilities(&self) -> &'static [&'static str] {
        match self {
            TaskType::Inference => &["inference"],
            TaskType::Build => &["code"],
            TaskType::Analysis => &["analysis"],
            TaskType::Writing => &["writing"],
        }
    }

    /// All task types (for the UI).
    pub fn all() -> &'static [TaskType] {
        &[
            TaskType::Inference,
            TaskType::Build,
            TaskType::Analysis,
            TaskType::Writing,
        ]
    }
}

/// What kind of service an entry represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceKind {
    /// A language model (from `providers.rs`).
    Model,
    /// Another swarm node (another MegaDaemon).
    Agent,
    /// An MCP **client** from another IDE/agent (Antigravity `com.agy`): no
    /// receives work, but consumes our tools and talks to our
    /// providers.
    AgentClient,
    /// A third-party MCP server.
    McpServer,
    /// A local tool of the daemon itself.
    LocalTool,
}

impl ServiceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ServiceKind::Model => "model",
            ServiceKind::Agent => "agent",
            ServiceKind::AgentClient => "agent_client",
            ServiceKind::McpServer => "mcp_server",
            ServiceKind::LocalTool => "local_tool",
        }
    }

    pub fn parse(s: &str) -> Option<ServiceKind> {
        Some(match s.trim().to_lowercase().as_str() {
            "model" | "modelo" | "llm" => ServiceKind::Model,
            "agent" | "agente" | "peer" | "node" => ServiceKind::Agent,
            "agent_client" | "client" | "cliente" | "mcp_client" => ServiceKind::AgentClient,
            "mcp_server" | "mcp" | "server" => ServiceKind::McpServer,
            "local_tool" | "tool" | "local" => ServiceKind::LocalTool,
            _ => return None,
        })
    }
}

/// **Real** health status of a service.
///
/// `available` is only `true` if actually verified. If never checked,
/// `available = false` and `reason = "sin comprobar"`: absence of data
/// is **not** a yes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Health {
    /// Was it checked and did it respond?
    pub available: bool,
    /// When it was checked (ISO-8601); `None` = never checked.
    pub checked_at: Option<String>,
    /// Reason why it is not available (or why it is, on one line).
    pub reason: String,
    /// Check details (error, HTTP code, latency...).
    pub detail: String,
}

impl Default for Health {
    fn default() -> Self {
        Health::unknown()
    }
}

impl Health {
    /// Health **unknown** (never checked): Not available, with reason.
    pub fn unknown() -> Health {
        Health {
            available: false,
            checked_at: None,
            reason: "sin comprobar".to_string(),
            detail: String::new(),
        }
    }

    /// Check succeeded.
    pub fn ok(latency_ms: u64) -> Health {
        Health {
            available: true,
            checked_at: Some(now_iso()),
            reason: "ok".to_string(),
            detail: format!("latencia {} ms", latency_ms),
        }
    }

    /// Check failed (with real reason).
    pub fn down(reason: &str, detail: &str) -> Health {
        Health {
            available: false,
            checked_at: Some(now_iso()),
            reason: reason.to_string(),
            detail: detail.to_string(),
        }
    }
}

/// Estimated cost of a service (USD).  The free services
/// (already-paid accounts, local models, keyless) have `free = true` and
/// cost 0: that is the savings of the swarm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CostEstimate {
    /// USD per 1k input tokens.
    pub usd_per_1k_input: f64,
    /// USD per 1k output tokens.
    pub usd_per_1k_output: f64,
    /// Fixed USD per call (if any).
    pub usd_per_call: f64,
    /// The service does not cost money (fee already paid / local).
    pub free: bool,
}

impl Default for CostEstimate {
    fn default() -> Self {
        CostEstimate::free()
    }
}

impl CostEstimate {
    /// Free service.
    pub fn free() -> CostEstimate {
        CostEstimate {
            usd_per_1k_input: 0.0,
            usd_per_1k_output: 0.0,
            usd_per_call: 0.0,
            free: true,
        }
    }

    /// Payment service with fee per token.
    pub fn per_token(usd_per_1k_input: f64, usd_per_1k_output: f64) -> CostEstimate {
        CostEstimate {
            usd_per_1k_input,
            usd_per_1k_output,
            usd_per_call: 0.0,
            free: false,
        }
    }

    /// Estimated cost of a call.
    pub fn estimate(&self, input_tokens: u32, output_tokens: u32) -> f64 {
        if self.free {
            return 0.0;
        }
        (input_tokens as f64 / 1000.0) * self.usd_per_1k_input
            + (output_tokens as f64 / 1000.0) * self.usd_per_1k_output
            + self.usd_per_call
    }

    /// Estimated cost of a call with `output_tokens` output tokens.
    pub fn estimate_call(&self, output_tokens: u32) -> f64 {
        self.estimate(0, output_tokens)
    }
}

/// A catalog entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServiceEntry {
    /// Stable identifier (`minimax-m3.1-flash`, `peer-cloud-sandbox`).
    pub id: String,
    /// Service kind.
    pub kind: ServiceKind,
    /// Human-readable name.
    pub label: String,
    /// Endpoint (URL, host:port, or local path). **Empty** if not applicable.
    pub endpoint: String,
    /// *How* it authenticates: `none`, `bearer`, `anthropic`, `gh_cli`,
    /// `local`, `session_token`, `api_key_file`.
    pub auth_kind: String,
    /// *Where* the credential is: path to the secrets file.  **Never the
    /// credential itself.**
    pub auth_ref: String,
    /// Is the credential present in that file? `None` = not applicable
    /// (local or keyless service) or not checked.
    ///
    /// Be careful: this is **not** health.  A free provider without a key can be
    /// perfectly available (keyless); what health says is if the
    /// service responds.
    pub auth_ready: Option<bool>,
    /// Real health.
    pub health: Health,
    /// Measured latency in ms (`None` if never measured).
    pub latency_ms: Option<u64>,
    /// Cost estimate.
    pub cost_estimate: CostEstimate,
    /// Capabilities offered.
    pub capabilities: Vec<String>,
    /// Subset of tools that are exposed to this service (empty = all).
    ///
    /// Antigravity (and any MCP client) supports per-server `enabled_tools` /
    /// `disabled_tools`: exposing fewer tools = fewer tokens for the client
    /// and smaller attack surface.
    pub tool_allowlist: Vec<String>,
    /// If the service is enabled.
    pub enabled: bool,
    /// Concrete model name (for `kind = model`).
    pub model: String,
    /// Provider tier (`free`, `paid`, `local`, ...).
    pub tier: String,
    /// Free notes (where it is, how to use it...).
    pub notes: String,
}

impl ServiceEntry {
    /// Minimal entry: **unknown** health (never invented).
    pub fn new(id: &str, kind: ServiceKind) -> ServiceEntry {
        ServiceEntry {
            id: id.to_string(),
            kind,
            label: id.to_string(),
            endpoint: String::new(),
            auth_kind: "none".to_string(),
            auth_ref: String::new(),
            auth_ready: None,
            health: Health::unknown(),
            latency_ms: None,
            cost_estimate: CostEstimate::free(),
            capabilities: Vec::new(),
            tool_allowlist: Vec::new(),
            enabled: true,
            model: String::new(),
            tier: String::new(),
            notes: String::new(),
        }
    }

    /// Do you have the requested capacity?  An input **without** capabilities is
    /// It is considered generic and can be used for everything.
    pub fn supports(&self, capability: &str) -> bool {
        if self.capabilities.is_empty() {
            return true;
        }
        let cap = capability.trim().to_lowercase();
        self.capabilities
            .iter()
            .any(|c| c.trim().to_lowercase() == cap)
    }

    /// Is it on the network (that is, it depends on whether there is internet)?
    pub fn is_remote(&self) -> bool {
        let e = self.endpoint.trim().to_lowercase();
        e.starts_with("http://") || e.starts_with("https://") || e.starts_with("ws://")
    }

    /// Is it local (offline, loopback, local path)?
    ///
    /// A service on `127.0.0.1` **is** local even over `http://`: the phone's
    /// own SEERE does not depend on the internet and is therefore the last
    /// resort (not the first) when network is available.
    pub fn is_local(&self) -> bool {
        let e = self.endpoint.trim().to_lowercase();
        if e.starts_with("http://") || e.starts_with("https://") || e.starts_with("ws://") {
            return e.contains("127.0.0.1")
                || e.contains("localhost")
                || e.contains("[::1]")
                || e.contains("0.0.0.0");
        }
        true
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Budget
// ─────────────────────────────────────────────────────────────────────────────

/// Bus spending budget (USD) per tick and per day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Budget {
    /// Per-tick cap.
    pub per_tick_usd: f64,
    /// Per-day cap.
    pub per_day_usd: f64,
    /// Spent in the current tick.
    pub spent_tick_usd: f64,
    /// Spent in the current day.
    pub spent_day_usd: f64,
    /// Day (epoch / 86400) on which the expense is accumulated.
    pub day_epoch: u64,
}

impl Default for Budget {
    fn default() -> Self {
        // MEASURED (2026-12-04): the budget of the bus was hardcoded (0.05
        // USD per tick and 1 USD per day).  Now the knobs
        // `cuota.bus_tick_usd` and `cuota.bus_dia_usd` decide it and the
        // factory default is the value the code REALLY used.
        Budget::new(
            crate::effective_config::f64_de("cuota.bus_tick_usd", 0.05),
            crate::effective_config::f64_de("cuota.bus_dia_usd", 1.0),
        )
    }
}

impl Budget {
    /// Fresh budget (zero spent).
    pub fn new(per_tick_usd: f64, per_day_usd: f64) -> Budget {
        Budget {
            per_tick_usd,
            per_day_usd,
            spent_tick_usd: 0.0,
            spent_day_usd: 0.0,
            day_epoch: today_epoch(),
        }
    }

    /// What's left of the tick.
    pub fn remaining_tick(&self) -> f64 {
        (self.per_tick_usd - self.spent_tick_usd).max(0.0)
    }

    /// What remains of the day.
    ///
    /// v16 (AUDIT-LLM-16-D): Day turn only occurred within
    /// [`Budget::spend`]. If the process exhausted the day's budget and
    /// crossed midnight **without spending anything**, `spent_day_usd` stayed
    /// at the previous day's value ⇒ `remaining_day()` = 0 ⇒ **all paid
    /// providers stayed blocked until the next spend call**. Now day rollover
    /// also happens on READ.
    pub fn remaining_day(&self) -> f64 {
        let today = today_epoch();
        if today != self.day_epoch {
            return self.per_day_usd.max(0.0);
        }
        (self.per_day_usd - self.spent_day_usd).max(0.0)
    }

    /// Does the budget allow this spend?
    pub fn allows(&self, cost_usd: f64) -> bool {
        cost_usd <= self.remaining_tick() + 1e-12 && cost_usd <= self.remaining_day() + 1e-12
    }

    /// Write down an expense (rotate the day if it has changed).
    pub fn spend(&mut self, cost_usd: f64) {
        let today = today_epoch();
        if today != self.day_epoch {
            self.day_epoch = today;
            self.spent_day_usd = 0.0;
        }
        self.spent_tick_usd += cost_usd;
        self.spent_day_usd += cost_usd;
    }

    /// Restart the tick spending (the day continues).
    pub fn reset_tick(&mut self) {
        self.spent_tick_usd = 0.0;
    }

    /// **Reserve** an expense: check AND set aside the money at once.
    ///
    /// v16 (AUDIT-LLM-16-D): `allows()` + `spend()` is a *check-then-act*:
    /// two threads that look at the budget at the same time see the same "remains" and
    /// both spend. With reservation, the second caller sees the funds already
    /// reserved and is rejected.
    ///
    /// Returns `None` if the budget does not allow the spend.
    pub fn try_reserve(&mut self, cost_usd: f64) -> Option<BudgetReservation> {
        if !self.allows(cost_usd) {
            return None;
        }
        let today = today_epoch();
        if today != self.day_epoch {
            self.day_epoch = today;
            self.spent_day_usd = 0.0;
        }
        self.spent_tick_usd += cost_usd;
        self.spent_day_usd += cost_usd;
        Some(BudgetReservation { cost_usd })
    }
}

/// Budget reservation: **committed** if the call succeeds and
/// **released** if it fails (a call that never reached the provider is not charged).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BudgetReservation {
    cost_usd: f64,
}

impl BudgetReservation {
    /// Reserved cost (USD).
    pub fn cost_usd(&self) -> f64 {
        self.cost_usd
    }

    /// Return the money to the budget (the call failed).
    pub fn release(self, budget: &mut Budget) {
        budget.spent_tick_usd = (budget.spent_tick_usd - self.cost_usd).max(0.0);
        budget.spent_day_usd = (budget.spent_day_usd - self.cost_usd).max(0.0);
    }
}

/// Budget **shared throughout the entire process**.
///
/// v16 (AUDIT-LLM-16-D): The budget lived **within** each
/// `ServiceBus`, and `mcp_ext.rs` builds a NEW bus on every tool
/// invocation ⇒ each call saw the full budget ⇒ N concurrent calls
/// Concurrent participants spent N× the limit.  Furthermore, the state did not persist, thus
/// that restarting the daemon reset the day's spending.
///
/// There is now a global budget (mutex) that all instances
/// share, with atomic reservation.
pub fn global_budget() -> &'static Mutex<Budget> {
    static GLOBAL: OnceLock<Mutex<Budget>> = OnceLock::new();
    GLOBAL.get_or_init(|| Mutex::new(Budget::default()))
}

/// Runs `f` with the global budget (blocking).
pub fn with_global_budget<R>(f: impl FnOnce(&mut Budget) -> R) -> R {
    let mut g = match global_budget().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    f(&mut g)
}

// ─────────────────────────────────────────────────────────────────────────────
// Selection policy
// ─────────────────────────────────────────────────────────────────────────────

/// How the candidate chain is ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionPolicy {
    /// **Parasitic**: free first (already-paid quota, local, keyless),
    /// then the cheapest.  It is the default policy of the swarm.
    Cheapest,
    /// **Capable**: first the service with the most capabilities and best latency;
    /// local last (it is the last resort, not the first).
    Best,
}

/// Result of selecting a service for a task type.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Selection {
    /// Requested task type.
    pub task: TaskType,
    /// Selected service (if any).
    pub chosen: Option<String>,
    /// Fallback chain, in order.
    pub chain: Vec<String>,
    /// Rejected services and why (`id`, reason).
    pub rejected: Vec<(String, String)>,
    /// Explanation in one line.
    pub reason: String,
    /// Estimated cost of the selected call.
    pub estimated_cost_usd: f64,
    /// Policy used.
    pub policy: SelectionPolicy,
}

/// Result of executing with fallback.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RouteOutcome {
    /// Whether a response was received.
    pub ok: bool,
    /// The response of the service that responded.
    pub reply: String,
    /// Id of the service that responded.
    pub used: Option<String>,
    /// Attempts: `(id, error)` for each failure.
    pub attempts: Vec<(String, String)>,
    /// Estimated actual spend.
    pub spent_usd: f64,
    /// Final error if no response was received.
    pub error: Option<String>,
}

// ─────────────────────────────────────────────────────────────────────────────
// Health probes (REAL checks)
// ─────────────────────────────────────────────────────────────────────────────

/// A probe checks if a service is alive. **Never invents**: if it cannot
/// check, returns `Health::unknown()`.
pub trait Prober {
    fn probe(&self, entry: &ServiceEntry) -> Health;
}

/// TCP probe: Opens a real connection to the endpoint's host:port and measures the
/// latency.  If the host does not resolve or accept, the service is down.
pub struct TcpProber {
    /// Maximum connection waiting time.
    pub timeout_ms: u64,
}

impl Default for TcpProber {
    fn default() -> Self {
        TcpProber {
            timeout_ms: timeout_probe_ms(),
        }
    }
}

impl TcpProber {
    /// Extracts `host:port` from an endpoint (supports `http://`, `https://`,
    /// and bare `host:port`).
    pub fn host_port(endpoint: &str) -> Option<(String, u16)> {
        let e = endpoint.trim();
        if e.is_empty() {
            return None;
        }
        let rest = if let Some(r) = e.strip_prefix("https://") {
            r
        } else if let Some(r) = e.strip_prefix("http://") {
            r
        } else if let Some(r) = e.strip_prefix("ws://") {
            r
        } else {
            e
        };
        let hostport = rest.split('/').next().unwrap_or(rest);
        let (host, port) = match hostport.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse::<u16>().ok()?),
            None => (
                hostport.to_string(),
                if e.starts_with("https://") { 443 } else { 80 },
            ),
        };
        if host.is_empty() {
            return None;
        }
        Some((host, port))
    }

    fn connect_once(host: &str, port: u16, timeout_ms: u64) -> std::io::Result<u64> {
        use std::net::{TcpStream, ToSocketAddrs};
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let mut last_err = std::io::Error::new(std::io::ErrorKind::Other, "sin dirección");
        let addrs = (host, port).to_socket_addrs()?;
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, Duration::from_millis(timeout_ms)) {
                Ok(_) => return Ok(t0.elapsed().as_millis() as u64),
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }
}

impl Prober for TcpProber {
    fn probe(&self, entry: &ServiceEntry) -> Health {
        if entry.endpoint.trim().is_empty() {
            return Health::down("sin endpoint", "no hay dirección que comprobar");
        }
        let (host, port) = match TcpProber::host_port(&entry.endpoint) {
            Some(hp) => hp,
            None => {
                return Health::down(
                    "endpoint no comprobable",
                    &format!("no parece host:puerto: {}", entry.endpoint),
                )
            }
        };
        match TcpProber::connect_once(&host, port, self.timeout_ms) {
            Ok(ms) => Health::ok(ms),
            Err(e) => Health::down("conexión fallida", &format!("{}:{} · {}", host, port, e)),
        }
    }
}

/// Probe that never asserts anything: always returns "unchecked".
///
/// It is used for the "I don't know, and I'm not going to make it up" case and for tests.
pub struct UnknownProber;

impl Prober for UnknownProber {
    fn probe(&self, _entry: &ServiceEntry) -> Health {
        Health::unknown()
    }
}

/// Local Services Probe: Verifies that the path exists on disk.
pub struct PathProber;

impl Prober for PathProber {
    fn probe(&self, entry: &ServiceEntry) -> Health {
        let p = entry.endpoint.trim();
        if p.is_empty() {
            return Health::down("sin ruta", "no hay ruta local que comprobar");
        }
        if std::path::Path::new(p).exists() {
            Health::ok(0)
        } else {
            Health::down("ruta inexistente", p)
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// The bus
// ─────────────────────────────────────────────────────────────────────────────

/// Catalog + selection policy.
#[derive(Clone, Debug, Default)]
pub struct ServiceBus {
    entries: Vec<ServiceEntry>,
    budget: Budget,
    /// v16: use the **global** budget of the process instead of the local one.
    shared_budget: bool,
}

impl ServiceBus {
    /// Creates the bus with a catalog (duplicate IDs collapse: first wins).
    ///
    ///
    /// The budget is **local** to this instance (deterministic and
    /// isolated: used by tests).
    pub fn new(entries: Vec<ServiceEntry>) -> ServiceBus {
        let mut out: Vec<ServiceEntry> = Vec::new();
        for e in entries {
            if e.id.trim().is_empty() {
                continue;
            }
            if out.iter().any(|x| x.id == e.id) {
                continue;
            }
            out.push(e);
        }
        ServiceBus {
            entries: out,
            budget: Budget::default(),
            shared_budget: false,
        }
    }

    /// Create the bus with the **global** budget of the process.
    ///
    /// v16 (AUDIT-LLM-16-D): the real caller (`mcp_ext.rs`) builds a new
    /// bus on each invocation ⇒ with a local budget each call saw the FULL
    /// cap ⇒ N concurrent calls spent N× the budget. With the global budget,
    /// the limit is respected across calls and threads.
    ///
    pub fn with_global_budget(entries: Vec<ServiceEntry>) -> ServiceBus {
        let mut b = ServiceBus::new(entries);
        b.shared_budget = true;
        b
    }

    /// All entries.
    pub fn entries(&self) -> &[ServiceEntry] {
        &self.entries
    }

    /// One entry per id.
    pub fn entry(&self, id: &str) -> Option<&ServiceEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// The budget.
    pub fn budget(&self) -> &Budget {
        &self.budget
    }

    /// Sets the budget.
    pub fn set_budget(&mut self, b: Budget) {
        self.budget = b;
    }

    /// Add or replace an entry.
    pub fn upsert(&mut self, e: ServiceEntry) {
        match self.entries.iter_mut().find(|x| x.id == e.id) {
            Some(slot) => *slot = e,
            None => self.entries.push(e),
        }
    }

    /// Advertise delegation accounts to the bus **without credentials**.
    ///
    /// Each account is published as a service of type `model`.  health is
    /// the **actual** (the last measured call): if the account was never called,
    /// `available=false` with reason "sin comprobar" (never assumed up).
    /// Only the auth mode and file path are exposed for credentials.
    pub fn announce_delegate(&mut self, engine: &crate::delegate::DelegateEngine) -> usize {
        let mut n = 0usize;
        for st in engine.account_statuses() {
            let mut e = ServiceEntry::new(&format!("delegate-{}", st.id), ServiceKind::Model);
            e.label = format!("{} · {}", st.model, st.provider);
            e.auth_kind = st.auth_kind.clone();
            e.auth_ref = st.auth_ref.clone();
            e.auth_ready = st.auth_ready;
            e.health = Health {
                available: st.available,
                checked_at: st.checked_at_epoch.map(crate::delegate::iso_from_epoch),
                reason: st.reason.clone(),
                detail: st.detail.clone(),
            };
            e.latency_ms = st.latency_ms;
            e.cost_estimate = CostEstimate {
                usd_per_1k_input: st.usd_per_1k_input,
                usd_per_1k_output: st.usd_per_1k_output,
                usd_per_call: 0.0,
                free: st.free,
            };
            e.capabilities = st.capabilities.clone();
            e.enabled = st.enabled;
            e.model = st.model.clone();
            e.tier = st.tier.clone();
            e.notes = st.notes.clone();
            self.upsert(e);
            n += 1;
        }
        n
    }

    /// Removes an entry; returns whether it existed.
    pub fn remove(&mut self, id: &str) -> bool {
        let n = self.entries.len();
        self.entries.retain(|e| e.id != id);
        self.entries.len() != n
    }

    /// Enables/disables an entry.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), String> {
        match self.entries.iter_mut().find(|e| e.id == id) {
            Some(e) => {
                e.enabled = enabled;
                Ok(())
            }
            None => Err(format!("servicio desconocido: {}", id)),
        }
    }

    /// Sets the health of an entry (for when another module has already checked it
    /// really: the mesh, for example).
    pub fn set_health(&mut self, id: &str, health: Health) -> Result<(), String> {
        match self.entries.iter_mut().find(|e| e.id == id) {
            Some(e) => {
                if let Some(ms) = health.detail.strip_prefix("latencia ") {
                    if let Some(v) = ms.split(' ').next().and_then(|x| x.parse::<u64>().ok()) {
                        e.latency_ms = Some(v);
                    }
                }
                e.health = health;
                Ok(())
            }
            None => Err(format!("servicio desconocido: {}", id)),
        }
    }

    /// Checks health of all entries with the given probe (and saves the
    /// real result).
    pub fn probe_all(&mut self, prober: &dyn Prober) -> Vec<(String, Health)> {
        let mut out = Vec::new();
        for e in self.entries.iter_mut() {
            let h = prober.probe(e);
            if let Some(ms) = h.detail.strip_prefix("latencia ") {
                if let Some(v) = ms.split(' ').next().and_then(|x| x.parse::<u64>().ok()) {
                    e.latency_ms = Some(v);
                }
            }
            out.push((e.id.clone(), h.clone()));
            e.health = h;
        }
        out
    }

    /// Checks the health of an entry.
    pub fn probe_one(&mut self, id: &str, prober: &dyn Prober) -> Result<Health, String> {
        let e = self
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| format!("servicio desconocido: {}", id))?;
        let h = prober.probe(e);
        if let Some(ms) = h.detail.strip_prefix("latencia ") {
            if let Some(v) = ms.split(' ').next().and_then(|x| x.parse::<u64>().ok()) {
                e.latency_ms = Some(v);
            }
        }
        e.health = h.clone();
        Ok(h)
    }

    /// Does the active budget allow for this expense?
    fn budget_allows(&self, cost_usd: f64) -> bool {
        if self.shared_budget {
            with_global_budget(|b| b.allows(cost_usd))
        } else {
            self.budget.allows(cost_usd)
        }
    }

    /// What remains of the tick in the active budget.
    fn budget_remaining_tick(&self) -> f64 {
        if self.shared_budget {
            with_global_budget(|b| b.remaining_tick())
        } else {
            self.budget.remaining_tick()
        }
    }

    /// Valid candidates for a task type, **in order of preference**.
    /// They are left out (and it is noted why): the disabled, those who do not
    /// have the capacity, those who are known to have fallen (proven and with
    /// `available = false`) and those that do not fit in the budget.
    pub fn candidates(&self, task: TaskType) -> (Vec<&ServiceEntry>, Vec<(String, String)>) {
        let mut ok: Vec<&ServiceEntry> = Vec::new();
        let mut rejected: Vec<(String, String)> = Vec::new();
        for e in &self.entries {
            if !e.enabled {
                rejected.push((e.id.clone(), "deshabilitado".into()));
                continue;
            }
            let missing: Vec<&str> = task
                .required_capabilities()
                .iter()
                .copied()
                .filter(|c| !e.supports(c))
                .collect();
            if !missing.is_empty() {
                rejected.push((
                    e.id.clone(),
                    format!("no tiene la capacidad {}", missing.join(",")),
                ));
                continue;
            }
            // Truly down (checked) → exclude. Unchecked entries are tried:
            // try: the attempt is the verification.
            if e.health.checked_at.is_some() && !e.health.available {
                rejected.push((e.id.clone(), format!("caído: {}", e.health.reason)));
                continue;
            }
            let cost = e.cost_estimate.estimate_call(tokens_estimados());
            if !self.budget_allows(cost) {
                rejected.push((
                    e.id.clone(),
                    format!(
                        "fuera de presupuesto (${:.6} > ${:.6} del tick)",
                        cost,
                        self.budget_remaining_tick()
                    ),
                ));
                continue;
            }
            ok.push(e);
        }
        (ok, rejected)
    }

    /// Select a service for a task type (without running anything).
    pub fn select(&self, task: TaskType) -> Selection {
        self.select_with(SelectionPolicy::Cheapest, task)
    }

    /// Select with explicit policy.
    pub fn select_with(&self, policy: SelectionPolicy, task: TaskType) -> Selection {
        let (mut cands, rejected) = self.candidates(task);
        match policy {
            SelectionPolicy::Cheapest => cands.sort_by(|a, b| {
                let ca = a.cost_estimate.estimate_call(tokens_estimados());
                let cb = b.cost_estimate.estimate_call(tokens_estimados());
                ca.partial_cmp(&cb)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.latency_ms.cmp(&b.latency_ms))
                    .then(a.id.cmp(&b.id))
            }),
            SelectionPolicy::Best => cands.sort_by(|a, b| {
                // Local last: it is the last resort, not the first.
                let la = if a.is_local() { 1 } else { 0 };
                let lb = if b.is_local() { 1 } else { 0 };
                la.cmp(&lb)
                    .then(b.capabilities.len().cmp(&a.capabilities.len()))
                    .then(a.latency_ms.cmp(&b.latency_ms))
                    .then(a.id.cmp(&b.id))
            }),
        }
        let chain: Vec<String> = cands.iter().map(|e| e.id.clone()).collect();
        let chosen = chain.first().cloned();
        let cost = chosen
            .as_ref()
            .and_then(|id| self.entry(id))
            .map(|e| e.cost_estimate.estimate_call(tokens_estimados()))
            .unwrap_or(0.0);
        let reason = match &chosen {
            Some(id) => {
                let e = self.entry(id).expect("existe");
                let verif = if e.health.available {
                    format!("verificado ({} ms)", e.latency_ms.unwrap_or(0))
                } else if e.health.checked_at.is_some() {
                    format!("caído: {}", e.health.reason)
                } else {
                    "sin verificar (se intentará)".to_string()
                };
                format!(
                    "{} para {} · {} · coste ${:.6} · {}",
                    e.id,
                    task.as_str(),
                    e.kind.as_str(),
                    cost,
                    verif
                )
            }
            None => format!(
                "ningún servicio sirve para {} ({} descartados)",
                task.as_str(),
                rejected.len()
            ),
        };
        Selection {
            task,
            chosen,
            chain,
            rejected,
            reason,
            estimated_cost_usd: cost,
            policy,
        }
    }

    /// Execute a call with **real fallback**: test the chain in order and
    /// He stays with the first one to respond.  The expense is recorded in the
    /// budget, and services that fail are marked as down
    /// (real evidence, not assumption).
    pub fn route(
        &mut self,
        task: TaskType,
        call: &mut dyn FnMut(&ServiceEntry) -> Result<String, String>,
    ) -> RouteOutcome {
        self.route_with(SelectionPolicy::Cheapest, task, call)
    }

    /// Same as [`ServiceBus::route`] but with explicit policy.
    ///
    /// v16 (AUDIT-LLM-16-D): Budget check was a
    /// *check-then-act* (`allows()` followed after the call by `spend()`).
    /// With two concurrent calls, they both saw the same "stay" and the
    /// two spent ⇒ the limit was exceeded.  The cost is now **reserved**
    /// before calling (atomic), and if the call fails, the reservation is
    /// **releases** (a call that did not reach the provider is not charged).
    pub fn route_with(
        &mut self,
        policy: SelectionPolicy,
        task: TaskType,
        call: &mut dyn FnMut(&ServiceEntry) -> Result<String, String>,
    ) -> RouteOutcome {
        let sel = self.select_with(policy, task);
        let mut attempts: Vec<(String, String)> = Vec::new();
        let mut spent = 0.0f64;
        for id in &sel.chain {
            let (entry, cost) = {
                let e = match self.entry(id) {
                    Some(e) => e,
                    None => continue,
                };
                let c = e.cost_estimate.estimate_call(tokens_estimados());
                (e.clone(), c)
            };
            // ATOMIC budget reservation.
            let reservation = if self.shared_budget {
                with_global_budget(|b| b.try_reserve(cost))
            } else {
                self.budget.try_reserve(cost)
            };
            let reservation = match reservation {
                Some(r) => r,
                None => {
                    attempts.push((id.clone(), "sin presupuesto".to_string()));
                    continue;
                }
            };
            match call(&entry) {
                Ok(reply) => {
                    spent += reservation.cost_usd();
                    if let Some(e) = self.entries.iter_mut().find(|x| x.id == *id) {
                        e.health = Health::ok(e.latency_ms.unwrap_or(0));
                    }
                    return RouteOutcome {
                        ok: true,
                        reply,
                        used: Some(id.clone()),
                        attempts,
                        spent_usd: spent,
                        error: None,
                    };
                }
                Err(err) => {
                    // The call failed: the money goes back to the budget.
                    if self.shared_budget {
                        with_global_budget(|b| reservation.release(b));
                    } else {
                        reservation.release(&mut self.budget);
                    }
                    attempts.push((id.clone(), err.clone()));
                    // Real evidence: this service failed right now.
                    if let Some(e) = self.entries.iter_mut().find(|x| x.id == *id) {
                        e.health = Health::down("fallo en la llamada", &err);
                    }
                }
            }
        }
        RouteOutcome {
            ok: false,
            reply: String::new(),
            used: None,
            attempts,
            spent_usd: spent,
            error: Some(
                sel.rejected
                    .iter()
                    .map(|(id, why)| format!("{}: {}", id, why))
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
        }
    }

    /// The model you should use **the voice** for your decision prompt:
    /// MiniMax (or best cloud available) if live; the local SEERE if
    /// there is no network.  Also returns the fallback string.
    pub fn voice_plan(&self) -> Selection {
        self.select_with(SelectionPolicy::Best, TaskType::Inference)
    }

    /// Shortcut: model id for the voice (`None` if there is none).
    pub fn voice_model(&self) -> Option<String> {
        self.voice_plan().chosen
    }

    /// Complete catalog in JSON (for the UI and for the agents).
    ///
    /// **Does not include secrets**: only `auth_kind` and `auth_ref` (the path of the
    /// file).  Keys are never copied here.
    pub fn catalog_json(&self) -> Value {
        let entries: Vec<Value> = self
            .entries
            .iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "kind": e.kind.as_str(),
                    "label": e.label,
                    "endpoint": e.endpoint,
                    "auth_kind": e.auth_kind,
                    "auth_ref": e.auth_ref,
                    "auth_ready": e.auth_ready,
                    "health": {
                        "available": e.health.available,
                        "checked_at": e.health.checked_at,
                        "reason": e.health.reason,
                        "detail": e.health.detail,
                    },
                    "latency_ms": e.latency_ms,
                    "cost_estimate": {
                        "free": e.cost_estimate.free,
                        "usd_per_1k_input": e.cost_estimate.usd_per_1k_input,
                        "usd_per_1k_output": e.cost_estimate.usd_per_1k_output,
                        "usd_per_call": e.cost_estimate.usd_per_call,
                    },
                    "capabilities": e.capabilities,
                    "tool_allowlist": e.tool_allowlist,
                    "enabled": e.enabled,
                    "model": e.model,
                    "tier": e.tier,
                    "notes": e.notes,
                })
            })
            .collect();

        let mut counts: HashMap<&str, u64> = HashMap::new();
        for e in &self.entries {
            *counts.entry(e.kind.as_str()).or_insert(0) += 1;
            if e.health.available {
                *counts.entry("available").or_insert(0) += 1;
            }
            if e.enabled {
                *counts.entry("enabled").or_insert(0) += 1;
            }
            if e.cost_estimate.free {
                *counts.entry("free").or_insert(0) += 1;
            }
        }

        let mut selections = serde_json::Map::new();
        for t in TaskType::all() {
            let s = self.select(*t);
            selections.insert(
                t.as_str().to_string(),
                json!({
                    "chosen": s.chosen,
                    "chain": s.chain,
                    "reason": s.reason,
                    "estimated_cost_usd": s.estimated_cost_usd,
                }),
            );
        }

        json!({
            "schema": esquema(),
            "generated_at": now_iso(),
            "counts": {
                "total": self.entries.len(),
                "models": counts.get("model").copied().unwrap_or(0),
                "agents": counts.get("agent").copied().unwrap_or(0),
                "mcp_servers": counts.get("mcp_server").copied().unwrap_or(0),
                "local_tools": counts.get("local_tool").copied().unwrap_or(0),
                "available": counts.get("available").copied().unwrap_or(0),
                "enabled": counts.get("enabled").copied().unwrap_or(0),
                "free": counts.get("free").copied().unwrap_or(0),
            },
            "budget": {
                "per_tick_usd": self.budget.per_tick_usd,
                "per_day_usd": self.budget.per_day_usd,
                "spent_tick_usd": self.budget.spent_tick_usd,
                "spent_day_usd": self.budget.spent_day_usd,
                "remaining_tick_usd": self.budget.remaining_tick(),
                "remaining_day_usd": self.budget.remaining_day(),
            },
            "task_types": TaskType::all().iter().map(|t| t.as_str()).collect::<Vec<_>>(),
            "entries": entries,
            "selection": Value::Object(selections),
        })
    }
}

/// Output tokens that are assumed when estimating the cost of a call
/// decision (voice prompts are short).
pub const DEFAULT_OUTPUT_TOKENS: u32 = 256;

// ─────────────────────────────────────────────────────────────────────────────
// Catalog builders
// ─────────────────────────────────────────────────────────────────────────────

/// Converts the **redacted** list from `providers::list_providers_redacted()`
/// into catalog entries.
///
/// The list that already exists is reused (this way the catalog of items is not duplicated).
/// suppliers and the keys are not touched): from each supplier a `kind = is output
/// `model` with its endpoint, `auth_kind`, and **reference** to the
/// secrets (`secrets_ref`), never the credential.
pub fn catalog_from_providers_json(redacted: &Value, secrets_ref: &str) -> Vec<ServiceEntry> {
    let mut out = Vec::new();
    let list = match redacted.get("providers").and_then(|v| v.as_array()) {
        Some(a) => a,
        None => return out,
    };
    for p in list {
        let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
        if id.is_empty() {
            continue;
        }
        let tier = p.get("tier").and_then(|v| v.as_str()).unwrap_or("");
        let model = p.get("model").and_then(|v| v.as_str()).unwrap_or("");
        let endpoint = p.get("endpoint").and_then(|v| v.as_str()).unwrap_or("");
        let auth_type = p
            .get("auth_type")
            .and_then(|v| v.as_str())
            .unwrap_or("bearer");
        let ready = p.get("ready").and_then(|v| v.as_bool()).unwrap_or(false);

        let mut e = ServiceEntry::new(id, ServiceKind::Model);
        e.label = p
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(id)
            .to_string();
        e.endpoint = endpoint.to_string();
        e.auth_kind = auth_kind_for(auth_type).to_string();
        e.auth_ref = secrets_ref.to_string();
        e.auth_ready = Some(ready);
        e.model = model.to_string();
        e.tier = tier.to_string();
        e.enabled = p.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
        e.capabilities = model_capabilities(id, tier, model);
        e.cost_estimate = cost_for_model(model, tier);
        e.notes = if ready {
            "credencial presente en el fichero de secretos".to_string()
        } else {
            "sin credencial: el servicio sólo sirve si es local o keyless".to_string()
        };
        out.push(e);
    }
    out
}

/// Normalized `auth_kind` (`providers.rs` values mapped to bus vocabulary).
///
pub fn auth_kind_for(auth_type: &str) -> &'static str {
    match auth_type.trim().to_lowercase().as_str() {
        "none" | "keyless" => "none",
        "local" | "hybrid" => "local",
        "gh_cli" => "gh_cli",
        "anthropic" => "anthropic",
        "bearer" => "bearer",
        _ => "bearer",
    }
}

/// Doesn't this tier cost money (fee already paid, keyless, local)?
pub fn tier_is_free(tier: &str) -> bool {
    matches!(
        tier.trim().to_lowercase().as_str(),
        "free" | "trial" | "keyless" | "offline" | "local" | "family" | "subscription"
    )
}

/// Capabilities that are deduced from the supplier (stable heuristic).
pub fn model_capabilities(id: &str, tier: &str, model: &str) -> Vec<String> {
    let hay = format!("{} {} {}", id, tier, model).to_lowercase();
    let mut caps: Vec<String> = vec!["inference".into()];
    if hay.contains("local") || hay.contains("offline") || hay.contains("seere") {
        caps.push("offline".into());
        caps.push("analysis".into());
        caps.push("writing".into());
    }
    if hay.contains("code") || hay.contains("cod") {
        caps.push("code".into());
    }
    if hay.contains("gemini") {
        caps.push("vision".into());
        caps.push("analysis".into());
        caps.push("long_context".into());
    }
    if hay.contains("minimax") {
        caps.push("analysis".into());
        caps.push("long_context".into());
        caps.push("writing".into());
    }
    if hay.contains("gpt-oss") || hay.contains("groq") {
        caps.push("fast".into());
    }
    if hay.contains("openrouter") || hay.contains("ollama") {
        caps.push("writing".into());
    }
    caps.sort();
    caps.dedup();
    caps
}

/// Estimated cost of a model from the daemon's pricing table
/// (`crate::delegate`): free models cost 0.
pub fn cost_for_model(model: &str, tier: &str) -> CostEstimate {
    // MEASURED (2026-12-17): a FREE tier costs zero, even when the model
    // also has a published price (the same model id is served for free by
    // another vendor).  The tier is checked FIRST so the swarm never
    // believes that a free provider spends money.
    if tier_is_free(tier) || crate::delegate::is_free_model(model) {
        return CostEstimate::free();
    }
    match crate::delegate::model_price(model) {
        Some((inp, out)) => CostEstimate::per_token(inp / 1000.0, out / 1000.0),
        None => {
            // Model without published rate: assumed **paid** and marked
            // as an estimate (the UI shows it as "estimate").
            CostEstimate::per_token(
                crate::effective_config::f64_de("cuota.precio_defecto_entrada_usd", 0.00125),
                crate::effective_config::f64_de("cuota.precio_defecto_salida_usd", 0.01),
            )
        }
    }
}

/// Converts an ISO-8601 UTC timestamp (`2026-11-19T12:00:00Z`) to epoch.
///
/// The mesh board saves `last_seen` as **ISO-8601** (not epoch), like this
/// that without this the health of the peers would always be "contactless".
pub fn parse_iso_epoch(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 {
        return None;
    }
    let num = |a: usize, z: usize| -> Option<i64> { s.get(a..z)?.parse::<i64>().ok() };
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, se) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    // Inverse of `days_from_civil` (Hinnant).
    let y_adj = if mo <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = if mo > 2 { mo - 3 } else { mo + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + se)
}

/// Extracts `last_seen` from a peer (epoch or ISO-8601).
fn last_seen_epoch(p: &Value) -> Option<i64> {
    let v = p.get("last_seen")?;
    if let Some(n) = v.as_i64() {
        return Some(n);
    }
    v.as_str().and_then(parse_iso_epoch)
}

/// Converts the *snapshot* of the mesh (board) into `kind = agent` entries.
///
/// The health of a peer comes from its actual `last_seen`: if it is older than the
/// TTL, service is **down** (with reason), not "available".
pub fn catalog_from_mesh_snapshot(snapshot: &Value, stale_secs: i64) -> Vec<ServiceEntry> {
    let mut out = Vec::new();
    let now = now_epoch() as i64;
    let peers = match snapshot.get("peers").and_then(|v| v.as_array()) {
        Some(a) => a,
        None => return out,
    };
    for p in peers {
        let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
        if id.is_empty() {
            continue;
        }
        let mut e = ServiceEntry::new(id, ServiceKind::Agent);
        e.label = p
            .get("hostname")
            .and_then(|v| v.as_str())
            .unwrap_or(id)
            .to_string();
        e.endpoint = p
            .get("endpoint")
            .or_else(|| p.get("addr"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        e.auth_kind = "session_token".to_string();
        e.auth_ref = "md-secrets/instance.env".to_string();
        e.capabilities = p
            .get("capabilities")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        e.cost_estimate = CostEstimate::free();
        let last_seen = last_seen_epoch(p).unwrap_or(0);
        let age = now - last_seen;
        if last_seen == 0 {
            e.health = Health::down("sin contacto", "el peer nunca ha hecho heartbeat");
        } else if age > stale_secs {
            e.health = Health::down(
                "sin contacto",
                &format!("último heartbeat hace {} s (TTL {} s)", age, stale_secs),
            );
        } else {
            e.health = Health::ok((age.max(0) * 1000) as u64);
            e.latency_ms = Some((age.max(0) * 1000) as u64);
        }
        out.push(e);
    }
    out
}

/// Entry for a third-party MCP server.
pub fn seed_mcp_server(
    id: &str,
    endpoint: &str,
    auth_kind: &str,
    auth_ref: &str,
    capabilities: &[&str],
) -> ServiceEntry {
    let mut e = ServiceEntry::new(id, ServiceKind::McpServer);
    e.label = id.to_string();
    e.endpoint = endpoint.to_string();
    e.auth_kind = auth_kind.to_string();
    e.auth_ref = auth_ref.to_string();
    e.capabilities = capabilities.iter().map(|c| c.to_string()).collect();
    e.cost_estimate = CostEstimate::free();
    e.notes = "servidor MCP de terceros (se comprueba al usarlo)".to_string();
    e
}

/// Entry for a local daemon tool.
pub fn seed_local_tool(id: &str, path: &str, capabilities: &[&str]) -> ServiceEntry {
    let mut e = ServiceEntry::new(id, ServiceKind::LocalTool);
    e.label = id.to_string();
    e.endpoint = path.to_string();
    e.auth_kind = "none".to_string();
    e.capabilities = capabilities.iter().map(|c| c.to_string()).collect();
    e.cost_estimate = CostEstimate::free();
    e.notes = "herramienta local del daemon".to_string();
    e
}

/// Input of the **own capabilities** of the daemon (the façade of
/// `capacidades.rs`).
///
/// MEASURED (2026-11-28): own capabilities (message queue,
/// subagents, model options, context construction, and
/// revert by steps) are a **local tool** of the daemon, with its tool
/// MCP tool `capacidades`. Previously absent from the bus ⇒ the bus did
/// not know the daemon had these capabilities.
pub fn seed_capacidades_propias() -> ServiceEntry {
    let acciones = crate::capacidades::acciones();
    let familias: Vec<String> = {
        let mut v: Vec<String> = acciones
            .iter()
            .filter_map(|a| a.split('.').next().map(|f| f.to_string()))
            .collect();
        v.sort();
        v.dedup();
        v
    };
    let mut e = ServiceEntry::new("capacidades", ServiceKind::LocalTool);
    e.label =
        "Capacidades propias del daemon (cola, subagentes, modelos, contexto, revert)".to_string();
    e.endpoint = "tool:mcp/capacidades".to_string();
    e.auth_kind = "none".to_string();
    e.capabilities = familias;
    e.cost_estimate = CostEstimate::free();
    e.notes = format!(
        "fachada de capacidades propias ({} acciones); la cola y los subagentes se PERSISTEN",
        acciones.len()
    );
    e
}

/// Entries for **REAL** MCP servers (from `mcp_config.json`).
///
/// MEASURED (2026-11-28): The actual MCP registry is the `mcp_config.json` of the
/// mobile (the one used by Antigravity).  The bus classifies them as MCP servers
/// from third parties, with their real endpoint (URL or command).
pub fn seed_servidores_mcp(estado: &crate::mcp_control::McpState) -> Vec<ServiceEntry> {
    crate::mcp_control::list_servers(estado)
        .into_iter()
        .map(|s| {
            let mut e = ServiceEntry::new(&s.name, ServiceKind::McpServer);
            e.label = s.name.clone();
            e.endpoint = s.target.describe();
            e.auth_kind = "none".to_string();
            e.capabilities = s.tools.iter().map(|t| format!("tool:{}", t.name)).collect();
            e.cost_estimate = CostEstimate::free();
            e.notes = if s.enabled {
                "servidor MCP declarado en el mcp_config.json real".to_string()
            } else {
                "servidor MCP declarado en el mcp_config.json real (APAGADO)".to_string()
            };
            e
        })
        .collect()
}

/// Build the bus with the daemon's **real** catalog:
///
/// * **models**: from the redacted list in `providers.rs` (13 providers);
/// * **agents**: of the board's peers (with their real `last_seen`);
/// * **MCP client**: Antigravity (`com.agy`), if its endpoint is known.
///
/// `providers_secrets_ref` is the path of the secrets file: to the catalog
/// Only that route arrives, never the credential.
pub fn bus_from_runtime(
    providers_redacted: &Value,
    providers_secrets_ref: &str,
    mesh_snapshot: &Value,
    stale_secs: i64,
    mcp_endpoint: &str,
) -> ServiceBus {
    let mut entries = catalog_from_providers_json(providers_redacted, providers_secrets_ref);
    entries.extend(catalog_from_mesh_snapshot(mesh_snapshot, stale_secs));
    // The daemon's own capabilities (MEASURED 2026-11-28: previously absent
    // from the bus).
    entries.push(seed_capacidades_propias());
    if !mcp_endpoint.trim().is_empty() {
        entries.push(seed_antigravity_client(mcp_endpoint));
    }
    ServiceBus::new(entries)
}

/// Antigravity entry as mobile MCP **client**.
///
/// It is not a server: it is a client that talks to us.  It is cataloged
/// so the UI sees the other side of the connection, but your "endpoint" is the
/// MCP of the daemon itself and its health is checked against the daemon itself.
///
/// Data from node W5 (`docs/ANTIGRAVITY_INTEL.md`): package `com.agy`
/// ("AGY v2" for Android), internal runtime "Jetski", official plugin
/// `google-antigravity-sdk`, skill `minimax-megadaemon`, and reserved ports
/// 45157 (release) / 45158 (dev) — which are **not** used for servers.
pub fn seed_antigravity_client(mcp_endpoint: &str) -> ServiceEntry {
    let mut e = ServiceEntry::new("antigravity", ServiceKind::AgentClient);
    e.label = "Antigravity (cliente MCP, com.agy)".to_string();
    e.endpoint = mcp_endpoint.to_string();
    e.auth_kind = "api_key_and_session_token".to_string();
    e.auth_ref = "md-secrets/instance.env".to_string();
    e.capabilities = vec![
        "mcp_client".into(),
        "mcp_stdio_server".into(),
        "task_daemon".into(),
        "byok_models".into(),
        "ide".into(),
    ];
    e.cost_estimate = CostEstimate::free();
    e.notes = "cliente MCP (SDK oficial de Google): se conecta a nuestro /mcp; \
               su config `megadaemon-minimax` (stdio) está ROTO porque lanza \
               una copia del binario que no existe en el dispositivo: usar el \
               puente HTTP (X-API-Key + X-Seere-Auth-Token; el token sale de \
               POST /api/session/exchange en el propio móvil)"
        .to_string();
    e
}

/// MCP server name in Antigravity config.
///
/// **Not changed**: the `minimax-megadaemon` skill and the `config.json` of
/// Antigravity reference it by name (`mcp(megadaemon-minimax/minimax_chat)`).
/// Changing it would leave the allow-lists pointing to a non-existent server.
pub const ANTIGRAVITY_SERVER_NAME: &str = "megadaemon-minimax";

/// MCP bridge configured for Antigravity (`mcp_config.json`).
///
/// **The key is not embedded**: `api_key_ref` is the secrets file path and
/// the caller injects values with [`bridge_with_key`] and
/// [`bridge_with_token`] when writing the config.
///
/// The daemon's `/mcp` requires **two** headers (measured on the phone):
/// `X-API-Key` **and** `X-Seere-Auth-Token` (the session token is obtained
/// on-device via `POST /api/session/exchange`, API key in the body ⇒ the
/// secret never leaves the phone).
pub fn antigravity_bridge_config(
    mcp_url: &str,
    api_key_ref: &str,
    enabled_tools: &[&str],
) -> Value {
    let mut server = json!({
        "url": mcp_url,
        "headers": {
            "X-API-Key": format!("${{{}}}", api_key_ref),
            "X-Seere-Auth-Token": "${session_token}",
        },
    });
    if !enabled_tools.is_empty() {
        server["enabled_tools"] = json!(enabled_tools);
    }
    let mut servidores = serde_json::Map::new();
    servidores.insert(nombre_servidor(), server);
    json!({
        "mcpServers": servidores
    })
}

/// Inject the actual API key into the bridge (at the time of writing the
/// config, never before: the value does not go through the catalog or the board).
pub fn bridge_with_key(mut cfg: Value, api_key: &str) -> Value {
    if let Some(server) = cfg
        .get_mut("mcpServers")
        .and_then(|m| m.get_mut(&nombre_servidor()))
    {
        if let Some(h) = server.get_mut("headers").and_then(|h| h.as_object_mut()) {
            h.insert("X-API-Key".to_string(), json!(api_key));
        }
    }
    cfg
}

/// Inject the session token (`POST /api/session/exchange` on mobile).
pub fn bridge_with_token(mut cfg: Value, token: &str) -> Value {
    if let Some(server) = cfg
        .get_mut("mcpServers")
        .and_then(|m| m.get_mut(&nombre_servidor()))
    {
        if let Some(h) = server.get_mut("headers").and_then(|h| h.as_object_mut()) {
            h.insert("X-Seere-Auth-Token".to_string(), json!(token));
        }
    }
    cfg
}

/// **Merges** the bridge into the existing config **without losing anything**.
///
/// Antigravity's `mcp_config.json` has two root keys: `mcpServers` **and**
/// `providers` (the `providers.minimax` BYOK).  Overwrite the file
/// entire would leave Antigravity without a model ⇒ here it is only replaced
/// `mcpServers["megadaemon-minimax"]` and the rest is preserved intact
/// (semantically: every key and value is kept).
pub fn merge_bridge_config(existing_raw: &str, bridge: &Value) -> Result<String, String> {
    let mut root: Value = if existing_raw.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(existing_raw).map_err(|e| format!("config inválida: {}", e))?
    };
    if !root.is_object() {
        return Err("la config existente no es un objeto JSON".into());
    }
    let incoming = bridge
        .get("mcpServers")
        .and_then(|m| m.get(&nombre_servidor()))
        .cloned()
        .ok_or_else(|| "el puente no trae el servidor esperado".to_string())?;

    let obj = root.as_object_mut().expect("objeto");
    let servers = obj
        .entry("mcpServers".to_string())
        .or_insert_with(|| json!({}));
    if !servers.is_object() {
        *servers = json!({});
    }
    let servers = servers.as_object_mut().expect("objeto");
    let nombre = nombre_servidor();
    let prev = servers.get(&nombre).cloned().unwrap_or(Value::Null);
    servers.insert(nombre, merge_server(prev, incoming));
    serde_json::to_string_pretty(&root).map_err(|e| e.to_string())
}

/// Merges a server entry with the existing one.
///
/// Rule: **real headers that are already there are preserved** (they are not stepped on with
/// placeholders); the bridge controls the rest (url, allowlist).
fn merge_server(prev: Value, incoming: Value) -> Value {
    let mut out = incoming.clone();
    let prev_headers = prev
        .get("headers")
        .and_then(|h| h.as_object())
        .cloned()
        .unwrap_or_default();
    if prev_headers.is_empty() {
        return out;
    }
    if let Some(h) = out.get_mut("headers").and_then(|h| h.as_object_mut()) {
        for (k, v) in prev_headers {
            let es_real = v
                .as_str()
                .map(|s| !s.is_empty() && !s.starts_with("${"))
                .unwrap_or(false);
            if es_real {
                h.insert(k, v);
            }
        }
    }
    out
}

/// Write the bridge in the actual Antigravity config: **merge + backup +
/// atomic rename**, and idempotent (can be re-executed without fear).
///
/// Returns the summary (paths and sizes), **never** the content of the
/// headers.
pub fn apply_bridge_file(path: &str, bridge: &Value) -> Result<Value, String> {
    let p = std::path::Path::new(path);
    let existing = std::fs::read_to_string(p).unwrap_or_default();
    let merged = merge_bridge_config(&existing, bridge)?;
    // Backup before touching anything.
    let mut backup = String::new();
    if p.exists() {
        backup = format!("{}.bak-{}", path, now_epoch());
        std::fs::copy(p, &backup).map_err(|e| format!("no se pudo hacer backup: {}", e))?;
    }
    // Atomic writing: temporary file + rename (never halfway).
    let tmp = format!("{}.tmp-{}", path, now_epoch());
    std::fs::write(&tmp, merged.as_bytes()).map_err(|e| format!("no se pudo escribir: {}", e))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("no se pudo renombrar: {}", e))?;
    // Restrictive permissions: the file carries credentials.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(json!({
        "ok": true,
        "path": path,
        "backup": backup,
        "server": nombre_servidor(),
        "bytes": merged.len(),
        "preserved_root_keys": serde_json::from_str::<Value>(&merged)
            .ok()
            .and_then(|v| v.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()))
            .unwrap_or_default(),
    }))
}

/// Generic Adapter: Convert a JSON input made by another module
/// (e.g. `antigravity_intel::service_bus_entry`) into a [`ServiceEntry`].
///
/// **Does not create health**: if the JSON does not contain `healthy`, the entry is created
/// "unverified"; If you bring it, it is respected as is (with its reason).
pub fn entry_from_json(v: &Value) -> Option<ServiceEntry> {
    let id = v.get("id").and_then(|x| x.as_str())?.trim();
    if id.is_empty() {
        return None;
    }
    let kind = v
        .get("kind")
        .and_then(|x| x.as_str())
        .and_then(ServiceKind::parse)
        .unwrap_or(ServiceKind::Agent);
    let mut e = ServiceEntry::new(id, kind);
    e.label = v
        .get("label")
        .and_then(|x| x.as_str())
        .unwrap_or(id)
        .to_string();
    e.endpoint = v
        .get("endpoint")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    e.auth_kind = v
        .get("auth_kind")
        .and_then(|x| x.as_str())
        .unwrap_or("none")
        .to_string();
    e.auth_ref = v
        .get("auth_ref")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    e.capabilities = v
        .get("capabilities")
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|c| c.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    e.tool_allowlist = v
        .get("tool_allowlist")
        .or_else(|| v.get("enabled_tools"))
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|c| c.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    e.enabled = v.get("enabled").and_then(|x| x.as_bool()).unwrap_or(true);
    e.auth_ready = v.get("auth_ready").and_then(|x| x.as_bool());
    e.model = v
        .get("model")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    e.tier = v
        .get("tier")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    e.notes = v
        .get("notes")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    e.cost_estimate = match v.get("cost_estimate") {
        Some(Value::String(s)) if s == "included" || s == "free" => CostEstimate::free(),
        Some(Value::Object(o)) => {
            let g = |k: &str| o.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
            CostEstimate {
                usd_per_1k_input: g("usd_per_1k_input"),
                usd_per_1k_output: g("usd_per_1k_output"),
                usd_per_call: g("usd_per_call"),
                free: o.get("free").and_then(|x| x.as_bool()).unwrap_or(false),
            }
        }
        _ => CostEstimate::free(),
    };
    // Health: only if the JSON has it measured.
    match v.get("healthy").and_then(|x| x.as_bool()) {
        Some(true) => {
            e.health = Health::ok(v.get("latency_ms").and_then(|x| x.as_u64()).unwrap_or(0));
            if let Some(reason) = v.get("health").and_then(|x| x.as_str()) {
                if !reason.is_empty() {
                    e.health.reason = reason.to_string();
                }
            }
        }
        Some(false) => {
            let reason = v
                .get("health")
                .and_then(|x| x.as_str())
                .unwrap_or("caído")
                .to_string();
            e.health = Health::down(&reason, "");
        }
        None => {
            e.health = Health::unknown();
        }
    }
    Some(e)
}

// ─────────────────────────────────────────────────────────────────────────────
// Utilities
// ─────────────────────────────────────────────────────────────────────────────

/// Today's epoch (UTC day) for the budget.
pub fn today_epoch() -> u64 {
    now_epoch() / 86_400
}

/// Seconds since epoch.
pub fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// ISO-8601 (UTC) timestamp from an epoch in seconds (Hinnant algorithm).
///
/// The conversion lives in `crate::delegate` (which needs it for attempts
/// and health) and here it is only delegated: a single implementation.
pub fn iso_from_epoch(secs: u64) -> String {
    crate::delegate::iso_from_epoch(secs)
}

pub fn now_iso() -> String {
    iso_from_epoch(now_epoch())
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, tier: &str, caps: &[&str], free: bool) -> ServiceEntry {
        let mut e = ServiceEntry::new(id, ServiceKind::Model);
        e.tier = tier.to_string();
        e.capabilities = caps.iter().map(|c| c.to_string()).collect();
        e.cost_estimate = if free {
            CostEstimate::free()
        } else {
            CostEstimate::per_token(0.001, 0.002)
        };
        e
    }

    fn verified(e: &mut ServiceEntry, up: bool) {
        e.health = if up {
            Health::ok(10)
        } else {
            Health::down("caído", "prueba")
        };
    }

    #[test]
    fn el_catalogo_tiene_los_campos_del_plan_maestro() {
        let mut e = model("minimax", "paid", &["inference"], false);
        e.endpoint = "https://api.minimax.io/v1/chat/completions".into();
        e.auth_kind = "bearer".into();
        e.auth_ref = "/state/providers.json".into();
        let v = serde_json::to_value(&e).unwrap();
        for f in [
            "id",
            "kind",
            "endpoint",
            "auth_kind",
            "health",
            "latency_ms",
            "cost_estimate",
            "capabilities",
            "enabled",
        ] {
            assert!(v.get(f).is_some(), "falta el campo {}", f);
        }
    }

    #[test]
    fn el_snapshot_del_mesh_trae_el_last_seen_en_iso() {
        // Board saves ISO-8601: if not parsed, all peers exit
        // "no contact" even if they are alive.
        let ahora = now_iso();
        let snap = json!({
            "peers": [
                {"id":"vivo","hostname":"cloud","capabilities":["gpu"],"last_seen": ahora},
                {"id":"muerto","hostname":"x","capabilities":[],"last_seen": "2020-01-01T00:00:00Z"}
            ]
        });
        let cat = catalog_from_mesh_snapshot(&snap, 300);
        let vivo = cat.iter().find(|c| c.id == "vivo").unwrap();
        assert!(vivo.health.available, "un peer recién visto está vivo");
        let muerto = cat.iter().find(|c| c.id == "muerto").unwrap();
        assert!(!muerto.health.available);
        assert!(muerto.health.reason.contains("contacto"));
    }

    #[test]
    fn el_parseo_de_iso_es_consistente() {
        let ahora = now_iso();
        let e = parse_iso_epoch(&ahora).expect("la fecha de ahora se parsea");
        let ahora_epoch = now_epoch() as i64;
        assert!(
            (e - ahora_epoch).abs() <= 2,
            "epoch: {} vs {}",
            e,
            ahora_epoch
        );
        assert_eq!(parse_iso_epoch("no es una fecha"), None);
    }

    #[test]
    fn la_salud_nunca_se_inventa() {
        let e = ServiceEntry::new("x", ServiceKind::Model);
        assert!(!e.health.available);
        assert_eq!(e.health.reason, "sin comprobar");
        assert!(e.health.checked_at.is_none());
        // A peer without a heartbeat is also not "available".
        let snap = json!({"peers":[{"id":"p1","last_seen":0,"capabilities":["reverse"]}]});
        let cat = catalog_from_mesh_snapshot(&snap, 300);
        assert_eq!(cat.len(), 1);
        assert!(!cat[0].health.available);
        assert!(cat[0].health.reason.contains("contacto"));
    }

    #[test]
    fn la_seleccion_prefiere_el_gratis_y_luego_el_mas_barato() {
        let mut cheap = model("barato", "paid", &["inference"], false);
        cheap.cost_estimate = CostEstimate::per_token(0.0001, 0.0002);
        let mut dear = model("caro", "paid", &["inference"], false);
        dear.cost_estimate = CostEstimate::per_token(0.01, 0.02);
        let mut free = model("gratis", "free", &["inference"], true);
        free.health = Health::unknown();
        let bus = ServiceBus::new(vec![dear.clone(), cheap.clone(), free.clone()]);
        let sel = bus.select(TaskType::Inference);
        assert_eq!(sel.chosen.as_deref(), Some("gratis"));
        assert_eq!(sel.chain.len(), 3);
        // With the free one gone (proven), the cheap one comes in.
        let mut bus2 = ServiceBus::new(vec![dear, cheap, free]);
        bus2.set_health("gratis", Health::down("caído", "prueba"))
            .unwrap();
        let sel2 = bus2.select(TaskType::Inference);
        assert_eq!(sel2.chosen.as_deref(), Some("barato"));
    }

    #[test]
    fn el_fallback_pasa_al_siguiente_cuando_el_primero_falla() {
        let mut a = model("a", "paid", &["inference"], false);
        a.cost_estimate = CostEstimate::per_token(0.001, 0.002);
        let mut b = model("b", "paid", &["inference"], false);
        b.cost_estimate = CostEstimate::per_token(0.002, 0.004);
        let mut bus = ServiceBus::new(vec![a, b]);
        let mut calls: Vec<String> = Vec::new();
        let out = bus.route(TaskType::Inference, &mut |e| {
            calls.push(e.id.clone());
            if e.id == "a" {
                Err("500".into())
            } else {
                Ok("respuesta".into())
            }
        });
        assert!(out.ok);
        assert_eq!(out.used.as_deref(), Some("b"));
        assert_eq!(calls, vec!["a", "b"]);
        assert_eq!(out.attempts.len(), 1);
        assert_eq!(out.attempts[0].0, "a");
        // The one who failed is marked as fallen (real evidence).
        assert!(!bus.entry("a").unwrap().health.available);
    }

    #[test]
    fn el_presupuesto_corta_la_cadena() {
        let mut e = model("caro", "paid", &["inference"], false);
        e.cost_estimate = CostEstimate::per_token(1.0, 2.0);
        let mut bus = ServiceBus::new(vec![e]);
        bus.set_budget(Budget::new(0.001, 10.0));
        let sel = bus.select(TaskType::Inference);
        assert!(sel.chosen.is_none());
        assert!(sel.rejected[0].1.contains("presupuesto"));
        // With enough budget, it is included.
        bus.set_budget(Budget::new(10.0, 10.0));
        assert!(bus.select(TaskType::Inference).chosen.is_some());
    }

    #[test]
    fn el_presupuesto_se_gasta_y_se_rota() {
        let mut b = Budget::new(1.0, 2.0);
        assert!(b.allows(0.5));
        b.spend(0.5);
        assert!((b.remaining_tick() - 0.5).abs() < 1e-9);
        b.reset_tick();
        assert!((b.remaining_tick() - 1.0).abs() < 1e-9);
        assert!((b.remaining_day() - 1.5).abs() < 1e-9);
        assert!(!b.allows(2.0));
    }

    #[test]
    fn la_voz_prefiere_el_cloud_y_cae_al_local() {
        let mut cloud = model("minimax", "paid", &["inference"], false);
        cloud.endpoint = "https://api.minimax.io/v1/chat/completions".into();
        verified(&mut cloud, true);
        let mut local = model("local-seere", "local", &["inference"], true);
        local.endpoint = "http://127.0.0.1:8080/v1/chat/completions".into();
        verified(&mut local, true);
        let bus = ServiceBus::new(vec![local.clone(), cloud.clone()]);
        let plan = bus.voice_plan();
        assert_eq!(plan.chosen.as_deref(), Some("minimax"));
        // Without live cloud: the local one.
        let mut bus2 = ServiceBus::new(vec![local, cloud]);
        bus2.set_health("minimax", Health::down("caído", "prueba"))
            .unwrap();
        assert_eq!(bus2.voice_model().as_deref(), Some("local-seere"));
    }

    #[test]
    fn el_catalogo_no_lleva_secretos() {
        let mut e = model("minimax", "paid", &["inference"], false);
        e.auth_kind = "bearer".into();
        e.auth_ref = "/state/providers.json".into();
        e.notes = "credencial en el fichero".into();
        let bus = ServiceBus::new(vec![e]);
        let j = bus.catalog_json().to_string();
        for bad in ["sk-", "ghp_", "Bearer ", "api_key\":", "mdaemon_sk_"] {
            assert!(!j.contains(bad), "el catálogo no debe contener {:?}", bad);
        }
        // But it does say how and where.
        assert!(j.contains("\"auth_kind\":\"bearer\""));
        assert!(j.contains("/state/providers.json"));
    }

    #[test]
    fn el_catalogo_json_refleja_el_estado_real() {
        let mut a = model("a", "free", &["inference"], true);
        verified(&mut a, true);
        let b = model("b", "paid", &["inference"], false);
        let bus = ServiceBus::new(vec![a, b]);
        let j = bus.catalog_json();
        assert_eq!(j["counts"]["total"], json!(2));
        assert_eq!(j["counts"]["available"], json!(1));
        assert_eq!(j["counts"]["free"], json!(1));
        assert_eq!(j["schema"], json!(SERVICE_BUS_SCHEMA));
        assert!(j["selection"]["inference"]["chosen"].is_string());
        assert_eq!(j["entries"][0]["health"]["available"], json!(true));
        assert_eq!(j["entries"][1]["health"]["available"], json!(false));
        assert_eq!(j["entries"][1]["health"]["reason"], json!("sin comprobar"));
    }

    #[test]
    fn el_tipo_de_tarea_filtra_por_capacidades() {
        let mut code = model("code", "free", &["code"], true);
        verified(&mut code, true);
        let mut wri = model("writer", "free", &["writing"], true);
        verified(&mut wri, true);
        let bus = ServiceBus::new(vec![code, wri]);
        assert_eq!(bus.select(TaskType::Build).chosen.as_deref(), Some("code"));
        assert_eq!(
            bus.select(TaskType::Writing).chosen.as_deref(),
            Some("writer")
        );
        assert!(bus.select(TaskType::Analysis).chosen.is_none());
    }

    #[test]
    fn los_tipos_de_tarea_se_parsean_en_espanol() {
        assert_eq!(TaskType::parse("inferencia"), Some(TaskType::Inference));
        assert_eq!(TaskType::parse("análisis"), Some(TaskType::Analysis));
        assert_eq!(TaskType::parse("redacción"), Some(TaskType::Writing));
        assert_eq!(TaskType::parse("BUILD"), Some(TaskType::Build));
        assert_eq!(TaskType::parse("cocina"), None);
    }

    #[test]
    fn el_catalogo_de_modelos_sale_del_listado_redactado() {
        let redacted = json!({
            "providers": [
                {"id":"minimax-m3.1-flash","name":"MiniMax","vendor":"MiniMax",
                 "endpoint":"https://api.minimax.io/v1/chat/completions","model":"MiniMax-M3.1-Flash",
                 "auth_type":"bearer","tier":"paid","enabled":true,"ready":true},
                {"id":"local-seere","name":"SEERE","vendor":"Local",
                 "endpoint":"http://127.0.0.1:8080/v1/chat/completions","model":"local",
                 "auth_type":"local","tier":"offline","enabled":true,"ready":true}
            ]
        });
        let cat = catalog_from_providers_json(&redacted, "/state/providers.json");
        assert_eq!(cat.len(), 2);
        assert_eq!(cat[0].kind, ServiceKind::Model);
        assert_eq!(cat[0].auth_kind, "bearer");
        assert_eq!(cat[0].auth_ref, "/state/providers.json");
        assert_eq!(cat[1].auth_kind, "local");
        // The premises are free; the cloud with fee, payment.
        assert!(cat[1].cost_estimate.free);
        assert!(!cat[0].cost_estimate.free);
        // Health is born without verification (the credential is not health).
        assert!(!cat[0].health.available);
        // But we do know if the credential is on.
        assert_eq!(cat[0].auth_ready, Some(true));
        assert_eq!(cat[1].auth_ready, Some(true));
    }

    #[test]
    fn la_sonda_tcp_no_inventa_salud() {
        let p = TcpProber { timeout_ms: 300 };
        let mut e = ServiceEntry::new("x", ServiceKind::Model);
        // Empty endpoint → uncheckable.
        e.endpoint = String::new();
        assert!(!p.probe(&e).available);
        // Closed port on localhost → genuinely down.
        e.endpoint = "http://127.0.0.1:1/x".into();
        let h = p.probe(&e);
        assert!(!h.available);
        assert!(h.checked_at.is_some());
        assert!(h.reason.contains("conexión") || h.reason.contains("endpoint"));
    }

    #[test]
    fn la_sonda_desconocida_no_afirma_nada() {
        let e = ServiceEntry::new("x", ServiceKind::Model);
        let h = UnknownProber.probe(&e);
        assert!(!h.available);
        assert_eq!(h.reason, "sin comprobar");
        assert!(h.checked_at.is_none());
    }

    #[test]
    fn probe_all_guarda_el_resultado_real() {
        let mut bus = ServiceBus::new(vec![model("a", "free", &["inference"], true)]);
        let res = bus.probe_all(&UnknownProber);
        assert_eq!(res.len(), 1);
        assert!(!bus.entry("a").unwrap().health.available);
    }

    #[test]
    fn el_adaptador_ingiere_la_entrada_de_antigravity() {
        // Same shape produced by `antigravity_intel::service_bus_entry`.
        let v = json!({
            "id": "antigravity",
            "kind": "agent_client",
            "endpoint": "http://127.0.0.1:9090/mcp",
            "auth_kind": "session_token_file",
            "health": "stdio roto, http vivo",
            "healthy": true,
            "tools_count": 7,
            "capabilities": ["mcp_client", "task_daemon"],
            "cost_estimate": "included",
            "latency_ms": null,
            "enabled": true
        });
        let e = entry_from_json(&v).expect("entrada válida");
        assert_eq!(e.id, "antigravity");
        assert_eq!(e.kind, ServiceKind::AgentClient);
        assert_eq!(e.auth_kind, "session_token_file");
        assert!(e.health.available, "la salud medida se respeta");
        assert_eq!(e.health.reason, "stdio roto, http vivo");
        assert!(e.cost_estimate.free, "incluido en el plan = coste 0");
        assert!(e.capabilities.contains(&"mcp_client".to_string()));
    }

    #[test]
    fn el_adaptador_no_inventa_salud() {
        // Without "healthy": born without checking.
        let e = entry_from_json(&json!({"id":"x","kind":"agent"})).unwrap();
        assert!(!e.health.available);
        assert_eq!(e.health.reason, "sin comprobar");
        assert!(e.health.checked_at.is_none());
        // With healthy=false: fallen, with its reason.
        let e2 = entry_from_json(
            &json!({"id":"x","kind":"agent","healthy":false,"health":"sin contacto"}),
        )
        .unwrap();
        assert!(!e2.health.available);
        assert_eq!(e2.health.reason, "sin contacto");
    }

    #[test]
    fn el_puente_mcp_para_antigravity_no_lleva_la_clave() {
        let cfg = antigravity_bridge_config(
            "http://127.0.0.1:9090/mcp",
            "md-secrets/instance.env",
            &["minimax_chat", "swarm_chat"],
        );
        let j = cfg.to_string();
        assert!(j.contains("127.0.0.1:9090/mcp"));
        // Server name is NOT changed: Antigravity allow-lists
        // reference it (`mcp(megadaemon-minimax/minimax_chat)`).
        assert!(j.contains(ANTIGRAVITY_SERVER_NAME));
        // /mcp requires BOTH headers.
        assert!(j.contains("X-API-Key"));
        assert!(j.contains("X-Seere-Auth-Token"));
        assert!(j.contains("minimax_chat"));
        // The key is NOT there: only the reference.
        assert!(!j.contains("mdaemon_sk_"));
        // And when you inject it, it is set (at the time of writing the config).
        let con = bridge_with_key(cfg.clone(), "mdaemon_sk_REAL");
        assert!(con.to_string().contains("mdaemon_sk_REAL"));
        assert!(!j.contains("mdaemon_sk_REAL"));
        let con2 = bridge_with_token(con, "tok_sesion_64chars");
        assert!(con2.to_string().contains("tok_sesion_64chars"));
    }

    #[test]
    fn el_merge_conserva_las_claves_raiz_del_fichero() {
        // Real Antigravity config carries `mcpServers` AND `providers`
        // (the minimax BYOK).  If the file is overwritten, the
        // model: the merge only touches our server.
        let existing = r#"{
            "mcpServers": {
                "otro": {"url": "http://x/mcp"}
            },
            "providers": {"minimax": {"api_key": "sk-cp-secreto"}}
        }"#;
        let bridge =
            antigravity_bridge_config("http://127.0.0.1:9090/mcp", "md-secrets/instance.env", &[]);
        let merged = merge_bridge_config(existing, &bridge).unwrap();
        let v: Value = serde_json::from_str(&merged).unwrap();
        // `providers` intact.
        assert_eq!(v["providers"]["minimax"]["api_key"], json!("sk-cp-secreto"));
        // Our server present.
        assert!(v["mcpServers"][ANTIGRAVITY_SERVER_NAME].is_object());
        // And the other server is still there.
        assert_eq!(v["mcpServers"]["otro"]["url"], json!("http://x/mcp"));
    }

    #[test]
    fn el_merge_es_idempotente() {
        let bridge =
            antigravity_bridge_config("http://127.0.0.1:9090/mcp", "md-secrets/instance.env", &[]);
        let once = merge_bridge_config("{}", &bridge).unwrap();
        let twice = merge_bridge_config(&once, &bridge).unwrap();
        let a: Value = serde_json::from_str(&once).unwrap();
        let b: Value = serde_json::from_str(&twice).unwrap();
        assert_eq!(a, b, "aplicar dos veces debe dar lo mismo");
    }

    #[test]
    fn el_merge_no_pisa_las_cabeceras_reales() {
        // Real case: the mobile already has the bridge applied with the headers
        // already set. Re-applying must NOT overwrite them with placeholders.
        let existing = r#"{
            "mcpServers": {
                "megadaemon-minimax": {
                    "url": "http://127.0.0.1:9090/mcp",
                    "headers": {"X-API-Key": "REAL_KEY", "X-Seere-Auth-Token": "REAL_TOKEN"}
                }
            },
            "providers": {"minimax": {"api_key": "sk-cp-secreto"}}
        }"#;
        let bridge =
            antigravity_bridge_config("http://127.0.0.1:9090/mcp", "md-secrets/instance.env", &[]);
        let merged = merge_bridge_config(existing, &bridge).unwrap();
        let v: Value = serde_json::from_str(&merged).unwrap();
        let h = &v["mcpServers"]["megadaemon-minimax"]["headers"];
        assert_eq!(h["X-API-Key"], json!("REAL_KEY"));
        assert_eq!(h["X-Seere-Auth-Token"], json!("REAL_TOKEN"));
        assert!(!merged.contains("${"), "no deben quedar placeholders");
        assert_eq!(
            v["providers"]["minimax"]["api_key"],
            json!("sk-cp-secreto"),
            "el BYOK debe seguir intacto"
        );
    }

    #[test]
    fn la_allowlist_de_tools_se_publica_en_el_catalogo() {
        let mut e = seed_antigravity_client("http://127.0.0.1:9090/mcp");
        e.tool_allowlist = vec!["minimax_chat".into(), "swarm_chat".into()];
        let bus = ServiceBus::new(vec![e]);
        let j = bus.catalog_json();
        assert_eq!(j["entries"][0]["kind"], json!("agent_client"));
        assert_eq!(
            j["entries"][0]["tool_allowlist"].as_array().unwrap().len(),
            2
        );
    }
}
