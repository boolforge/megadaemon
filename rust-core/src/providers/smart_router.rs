// Smart model routing: the task decides the model, not the other way around.
//
// WHY THIS MODULE EXISTS
// ----------------------
// The provider vault of MegaDaemon mixes four very different things: the
// local engine (offline, free), the keyless endpoints, the free tiers and
// the paid providers.  The cascade used to walk that list in the order of
// the vault, so the SAME model answered every task: a one line question
// and a long code review cost the same, and the paid providers were
// reached (or not) by accident.
//
// This module is the ROUTER.  Given a task (how hard it is and what it
// needs) it answers with the provider that fits, in the order the boss
// asked for:
//
// 1. the LOCAL engine, when it can serve that complexity;
// 2. the VERIFIED FREE providers (tier free / keyless);
// 3. the PAID providers, only when the daily budget and the balance allow
//    it, and only for what the local engine and the free ones cannot do.
//
// THE RULES THAT DO NOT MOVE
// --------------------------
// * An EXPLICIT choice is always respected: the router is only asked when
//   the user did NOT pick a model (see [`resolve_for_task`]).
// * Nothing is invented: a provider that is disabled, retired, paused by
//   the quota guard or without a credential is never chosen, and the
//   reason travels with the decision (SelectionPlan::rejected).
// * The default behavior does not change: a plain request keeps going to
//   the vault default (the local engine), because the router only routes
//   AWAY from it when the task needs something it cannot do.
//
// WHERE THE DATA COMES FROM
// --------------------------
// * the tool protocol and the context window come from the CATALOG
//   (model_catalog), not from a constant written here (pattern 5 of the
//   repo: "the per model thresholds are read from the catalog");
// * the free tiers come from the provider catalog (provider_catalog);
// * the money comes from the daily budget of the daemon
//   (providers::daily_budget_snapshot).
//
// The whole module is PURE: no network, no clock, no disk.  The state that
// cannot be derived (the budget, the paused providers) arrives in the
// RoutingContext, so the decision is testable offline and the same
// decision is taken every time.

use crate::model_catalog::{familia, tool_formatter, ToolFormatter};
use crate::provider_catalog;
use crate::providers::{ProviderEntry, ProviderVault};
use serde::{Deserialize, Serialize};

/// How hard the task is.
///
/// The variants are ordered by difficulty: Trivial < Simple < Moderate <
/// Hard < Expert.  The order is the contract between the task and the
/// provider: a provider declares the hardest task it can serve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskComplexity {
    /// A fact, a lookup, a one line answer.
    Trivial,
    /// A short summary, a classification, a small edit.
    Simple,
    /// A real piece of work: several steps, some context.
    Moderate,
    /// A long analysis, a code review, a multi file change.
    Hard,
    /// The frontier: a plan that has to be right.
    Expert,
}

impl TaskComplexity {
    /// Stable name (logs, JSON, reasons).
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskComplexity::Trivial => "trivial",
            TaskComplexity::Simple => "simple",
            TaskComplexity::Moderate => "moderate",
            TaskComplexity::Hard => "hard",
            TaskComplexity::Expert => "expert",
        }
    }
}

impl Default for TaskComplexity {
    fn default() -> Self {
        TaskComplexity::Simple
    }
}

/// What the task needs from the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRequirements {
    /// How hard the task is.
    pub complexity: TaskComplexity,
    /// The task needs the model to CALL the tools (structured calls).
    ///
    /// A provider that only reads the tools as text does NOT serve this:
    /// the caller would get prose instead of a call it can execute.
    pub needs_tools: bool,
    /// The task needs step by step reasoning.
    pub needs_reasoning: bool,
    /// The task carries an image.
    pub needs_vision: bool,
    /// How many characters of context the task carries.
    pub context_chars: usize,
    /// How many output tokens the answer may need.
    pub output_tokens: u32,
}

impl Default for TaskRequirements {
    fn default() -> Self {
        TaskRequirements {
            complexity: TaskComplexity::Simple,
            needs_tools: false,
            needs_reasoning: false,
            needs_vision: false,
            context_chars: 0,
            output_tokens: 0,
        }
    }
}

impl TaskRequirements {
    /// A plain request: nothing special is needed.
    ///
    /// This is the default of the daemon: the router keeps the vault
    /// default for it, so the behavior does not change.
    pub fn plain() -> TaskRequirements {
        TaskRequirements::default()
    }

    /// Estimates the requirements of a request from its size.
    ///
    /// The size is the honest signal available without a model in front of
    /// us: a short message is a short task.  The bands follow the
    /// compaction thresholds of the catalog (12.000 chars is the budget of
    /// the cascade), so the complexity and the window agree with each other.
    pub fn estimate(context_chars: usize, needs_tools: bool) -> TaskRequirements {
        let complexity = if context_chars < 1_000 {
            TaskComplexity::Trivial
        } else if context_chars < 4_000 {
            TaskComplexity::Simple
        } else if context_chars < 12_000 {
            TaskComplexity::Moderate
        } else if context_chars < 60_000 {
            TaskComplexity::Hard
        } else {
            TaskComplexity::Expert
        };
        let complexity = if needs_tools && complexity < TaskComplexity::Simple {
            TaskComplexity::Simple
        } else {
            complexity
        };
        TaskRequirements {
            complexity,
            needs_tools,
            ..TaskRequirements::default()
        }
    }
}

/// What a provider costs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostClass {
    /// Offline: the local engine.  No money, no network.
    Local,
    /// Free: a verified free tier or a keyless endpoint.  No money.
    Free,
    /// Paid: it spends the balance.
    Paid,
}

impl CostClass {
    /// Stable name (logs, JSON, reasons).
    pub fn as_str(&self) -> &'static str {
        match self {
            CostClass::Local => "local",
            CostClass::Free => "free",
            CostClass::Paid => "paid",
        }
    }
}

/// How a provider talks about the tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolProtocol {
    /// The provider speaks the structured tool protocol (it returns calls).
    Structured,
    /// The provider only understands the tools written in the prompt.
    Text,
    /// The provider does not run tools at all.
    None,
}

/// What a provider can do, derived from the vault entry and the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapacities {
    /// What it costs.
    pub cost_class: CostClass,
    /// How it talks about the tools.
    pub tool_protocol: ToolProtocol,
    /// Can it reason step by step?
    pub reasoning: bool,
    /// Can it see an image?
    pub vision: bool,
    /// The hardest task it can serve.
    pub max_complexity: TaskComplexity,
    /// How many characters of context the daemon keeps for it.
    pub context_chars: usize,
}

/// The capabilities of a provider.
///
/// The data comes from the vault entry (the fields the user fills in) and
/// from the CATALOG (the tool protocol and the context window), never from
/// a constant written here.
pub fn capabilities_of(p: &ProviderEntry) -> ProviderCapacities {
    let cost_class = cost_class_of(p);
    let tool_protocol = match tool_formatter(&p.model, &p.endpoint) {
        ToolFormatter::Texto => ToolProtocol::Text,
        ToolFormatter::OpenAiJson | ToolFormatter::GeminiNativo | ToolFormatter::AnthropicTools => {
            ToolProtocol::Structured
        }
    };
    ProviderCapacities {
        cost_class,
        tool_protocol,
        reasoning: p.supports_reasoning,
        vision: sees_images(&p.model),
        max_complexity: max_complexity_of(p, cost_class),
        context_chars: crate::model_catalog::umbral_compactacion(&p.model),
    }
}

/// What this provider costs.
///
/// * the local engine is Local (offline: no money, no network);
/// * a verified free tier (free) or a keyless endpoint (keyless, or the
///   none authentication) is Free;
/// * everything else is Paid (it spends the balance).
pub fn cost_class_of(p: &ProviderEntry) -> CostClass {
    let tier = p.tier.trim().to_ascii_lowercase();
    let auth = p.auth_type.trim().to_ascii_lowercase();
    if auth == "local" || tier == "offline" || tier == "local" {
        return CostClass::Local;
    }
    if provider_catalog::tier_free(&tier) || auth == "none" || auth == "keyless" {
        return CostClass::Free;
    }
    CostClass::Paid
}

/// Can this model see an image?
///
/// MEASURED (the provider catalog of the daemon):
///
/// * google-ai-studio serves gemini-3.8-flash: the Gemini family is
///   multimodal;
/// * anthropic serves claude-sonnet-5: the Claude family reads images;
/// * minimax-m3.1-flash is described in the catalog as "multimodal";
/// * zai-glm-free serves glm-4.7-flash (the 4.6V sibling of the same
///   family is the one that sees).
///
/// The rest of the models are text only, and a text only model is not
/// offered for a task that carries an image.
fn sees_images(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    let fam = familia(&m);
    if fam == "gemini" || fam == "claude" {
        return true;
    }
    m.contains("vision")
        || m.contains("-vl")
        || m.contains("4v")
        || m.contains("omni")
        || m.contains("multimodal")
        || m.contains("minimax")
}

/// The hardest task this provider can serve.
///
/// * the local engine is a small offline model: it answers, it does not
///   reason (Simple is its ceiling);
/// * the frontier families (gemini, claude, minimax) reach Expert;
/// * everything else reaches Moderate.
fn max_complexity_of(p: &ProviderEntry, cost_class: CostClass) -> TaskComplexity {
    let fam = familia(&p.model);
    let m = p.model.trim().to_ascii_lowercase();
    if cost_class == CostClass::Local {
        return TaskComplexity::Simple;
    }
    if fam == "gemini" || fam == "claude" || m.contains("minimax") {
        return TaskComplexity::Expert;
    }
    TaskComplexity::Moderate
}

/// The state of the wallet at the moment of the decision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BudgetView {
    /// The daily cap in USD (None = there is no cap).
    pub limit_usd: Option<f64>,
    /// What has been spent today.
    pub spend_usd: f64,
}

impl Default for BudgetView {
    fn default() -> Self {
        BudgetView {
            limit_usd: None,
            spend_usd: 0.0,
        }
    }
}

impl BudgetView {
    /// What is left of the daily cap (None = there is no cap).
    pub fn remaining_usd(&self) -> Option<f64> {
        self.limit_usd.map(|cap| (cap - self.spend_usd).max(0.0))
    }

    /// The wallet of the running daemon (the daily budget snapshot).
    pub fn current() -> BudgetView {
        let snap = crate::providers::daily_budget_snapshot();
        BudgetView {
            limit_usd: snap.get("limit_usd").and_then(|v| v.as_f64()),
            spend_usd: snap
                .get("spend_usd")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
        }
    }
}

/// Everything the router needs besides the task and the vault.
#[derive(Debug, Clone, PartialEq)]
pub struct RoutingContext {
    /// The state of the wallet (the daily budget).
    pub budget: BudgetView,
    /// The maximum output tokens of the call (for the cost estimate).
    pub max_tokens: u32,
    /// The providers that cannot be used right now, with the reason.
    ///
    /// The daemon fills it with the providers the quota guard has paused.
    pub blocked: Vec<(String, String)>,
}

impl Default for RoutingContext {
    fn default() -> Self {
        RoutingContext {
            budget: BudgetView::default(),
            max_tokens: crate::providers::DEFAULT_MAX_TOKENS,
            blocked: Vec::new(),
        }
    }
}

impl RoutingContext {
    /// The context of the running daemon (the real budget and the real
    /// quota pauses).
    pub fn current(vault: &ProviderVault) -> RoutingContext {
        let mut blocked: Vec<(String, String)> = Vec::new();
        for p in &vault.providers {
            if crate::quota_guard::en_pausa(&p.id) {
                let reason = crate::quota_guard::detalle_pausa(&p.id)
                    .unwrap_or_else(|| "the quota is paused".to_string());
                blocked.push((p.id.clone(), reason));
            }
        }
        RoutingContext {
            budget: BudgetView::current(),
            max_tokens: crate::providers::DEFAULT_MAX_TOKENS,
            blocked,
        }
    }

    /// A context where nothing is blocked and there is no cap (the tests).
    pub fn permissive() -> RoutingContext {
        RoutingContext::default()
    }

    /// The reason why this provider is blocked, if it is.
    fn blocked_reason(&self, provider_id: &str) -> Option<&str> {
        self.blocked
            .iter()
            .find(|(id, _)| id == provider_id)
            .map(|(_, reason)| reason.as_str())
    }

    /// Does the wallet allow spending cost_usd today?
    fn allows_cost(&self, cost_usd: f64) -> bool {
        match self.budget.remaining_usd() {
            None => true,
            Some(remaining) => cost_usd <= remaining + 1e-12,
        }
    }
}

/// The provider the router chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderChoice {
    /// The id of the provider in the vault.
    pub provider_id: String,
    /// The model that provider serves.
    pub model: String,
    /// What it costs.
    pub cost_class: CostClass,
    /// Why it was chosen (one line).
    pub reason: String,
}

/// The decision of the router.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectionPlan {
    /// The provider to use first (None = nothing serves the task).
    pub chosen: Option<ProviderChoice>,
    /// The fallback chain, in order (the chosen one is the first).
    pub chain: Vec<String>,
    /// The providers that were left out, with the reason.
    pub rejected: Vec<(String, String)>,
    /// One line explaining the decision.
    pub reason: String,
    /// Does the decision spend money?
    pub spends_money: bool,
}

impl SelectionPlan {
    /// The id the cascade has to ask for.
    ///
    /// When the router has no answer (chosen is None) the vault default is
    /// returned: the decision of the daemon stays where it was.
    pub fn target(&self, vault: &ProviderVault) -> String {
        self.chosen
            .as_ref()
            .map(|c| c.provider_id.clone())
            .unwrap_or_else(|| vault.default_model.clone())
    }

    /// The decision as JSON (for the API and the UI).
    pub fn to_json(&self) -> serde_json::Value {
        let rejected: Vec<serde_json::Value> = self
            .rejected
            .iter()
            .map(|(id, reason)| serde_json::json!({"id": id, "reason": reason}))
            .collect();
        serde_json::json!({
            "chosen": self.chosen,
            "chain": self.chain,
            "rejected": rejected,
            "reason": self.reason,
            "spends_money": self.spends_money,
        })
    }
}

/// The model of a task: what the user picked, or what the router decided.
#[derive(Debug, Clone, PartialEq)]
pub enum ModelResolution {
    /// The user chose this model: it is respected (the rule of the boss).
    Explicit {
        /// The model the user chose.
        model: String,
    },
    /// Nobody chose: the router decided.
    Routed(SelectionPlan),
}

impl ModelResolution {
    /// The id the cascade has to ask for.
    pub fn target(&self, vault: &ProviderVault) -> String {
        match self {
            ModelResolution::Explicit { model } => model.clone(),
            ModelResolution::Routed(plan) => plan.target(vault),
        }
    }
}

/// Picks the provider that fits a task.
///
/// The order is the one of the boss: the local engine first (when it can
/// serve that complexity), then the verified free providers, and the paid
/// ones only when the daily budget allows the call AND nothing free can
/// serve the task.
pub fn choose_for_task(
    vault: &ProviderVault,
    task: &TaskRequirements,
    ctx: &RoutingContext,
) -> SelectionPlan {
    let mut rejected: Vec<(String, String)> = Vec::new();
    let mut local: Vec<(&ProviderEntry, ProviderCapacities)> = Vec::new();
    let mut free: Vec<(&ProviderEntry, ProviderCapacities)> = Vec::new();
    let mut paid: Vec<(&ProviderEntry, ProviderCapacities)> = Vec::new();

    for p in &vault.providers {
        if let Some(reason) = unusable_reason(p, ctx) {
            rejected.push((p.id.clone(), reason));
            continue;
        }
        let caps = capabilities_of(p);
        if let Some(reason) = blocking_reason(&caps, task) {
            rejected.push((p.id.clone(), reason));
            continue;
        }
        match caps.cost_class {
            CostClass::Local => local.push((p, caps)),
            CostClass::Free => free.push((p, caps)),
            CostClass::Paid => paid.push((p, caps)),
        }
    }

    // Inside a tier the best fit comes first; the order of the vault breaks
    // the ties (the sort is stable, so the vault order is preserved).
    local.sort_by(|a, b| fit_score(&b.1, task).cmp(&fit_score(&a.1, task)));
    free.sort_by(|a, b| fit_score(&b.1, task).cmp(&fit_score(&a.1, task)));
    paid.sort_by(|a, b| fit_score(&b.1, task).cmp(&fit_score(&a.1, task)));

    // The paid tier is reached ONLY for what the local engine and the free
    // ones cannot do, and only if the wallet allows the call.
    let free_can_serve = !local.is_empty() || !free.is_empty();
    let mut chain: Vec<String> = Vec::new();
    let mut spends_money = false;
    if let Some((p, _)) = local.first() {
        chain.push(p.id.clone());
    }
    for (p, _) in &free {
        chain.push(p.id.clone());
    }
    if free_can_serve {
        for (p, _) in &paid {
            rejected.push((
                p.id.clone(),
                "the local engine or a free provider can serve this task".to_string(),
            ));
        }
    } else {
        for (p, _) in &paid {
            let cost = crate::providers::estimate_call_cost(p, ctx.max_tokens);
            if ctx.allows_cost(cost) {
                chain.push(p.id.clone());
                spends_money = true;
            } else {
                let left = ctx.budget.remaining_usd().unwrap_or(0.0);
                rejected.push((
                    p.id.clone(),
                    format!(
                        "the daily budget does not allow it (${:.6} left, ${:.6} needed)",
                        left, cost
                    ),
                ));
            }
        }
    }

    let chosen = chain.first().and_then(|id| {
        vault.providers.iter().find(|p| &p.id == id).map(|p| {
            let caps = capabilities_of(p);
            ProviderChoice {
                provider_id: p.id.clone(),
                model: p.model.clone(),
                cost_class: caps.cost_class,
                reason: format!(
                    "{} · up to {}",
                    caps.cost_class.as_str(),
                    caps.max_complexity.as_str()
                ),
            }
        })
    });

    let reason = match &chosen {
        Some(c) => format!(
            "{} for a {} task ({})",
            c.provider_id,
            task.complexity.as_str(),
            c.reason
        ),
        None => format!(
            "no provider serves a {} task ({} left out)",
            task.complexity.as_str(),
            rejected.len()
        ),
    };

    SelectionPlan {
        chosen,
        chain,
        rejected,
        reason,
        spends_money,
    }
}

/// Resolves the model of a task.
///
/// An EXPLICIT model (the user picked one) is ALWAYS respected: the router
/// is only asked when nobody chose.  This is the rule of the boss.
pub fn resolve_for_task(
    vault: &ProviderVault,
    explicit_model: Option<&str>,
    task: &TaskRequirements,
    ctx: &RoutingContext,
) -> ModelResolution {
    match explicit_model.map(|m| m.trim()).filter(|m| !m.is_empty()) {
        Some(model) => ModelResolution::Explicit {
            model: model.to_string(),
        },
        None => ModelResolution::Routed(choose_for_task(vault, task, ctx)),
    }
}

/// Why this provider cannot be used AT ALL (not a capability problem).
fn unusable_reason(p: &ProviderEntry, ctx: &RoutingContext) -> Option<String> {
    if !p.enabled {
        return Some("it is disabled".to_string());
    }
    let auth = p.auth_type.trim().to_ascii_lowercase();
    if auth == "hybrid" {
        return Some("it is a mode, not a provider".to_string());
    }
    if provider_catalog::is_retired(&p.id)
        .or_else(|| provider_catalog::is_retired(&p.model))
        .is_some()
    {
        return Some("the model is retired".to_string());
    }
    if let Some(reason) = ctx.blocked_reason(&p.id) {
        return Some(format!("the quota is paused ({})", reason));
    }
    // A credential is needed unless the provider is keyless, local, or it
    // resolves its own credential (gh_cli).
    let needs_key = !matches!(auth.as_str(), "none" | "keyless" | "local" | "gh_cli");
    if needs_key && p.api_key.trim().is_empty() {
        return Some("it has no credential".to_string());
    }
    None
}

/// Why this provider cannot serve THIS task (None = it can).
fn blocking_reason(caps: &ProviderCapacities, task: &TaskRequirements) -> Option<String> {
    if task.complexity > caps.max_complexity {
        return Some(format!(
            "it only reaches a {} task and this one is {}",
            caps.max_complexity.as_str(),
            task.complexity.as_str()
        ));
    }
    if task.context_chars > caps.context_chars {
        return Some(format!(
            "its window is {} chars and the task carries {}",
            caps.context_chars, task.context_chars
        ));
    }
    if task.needs_vision && !caps.vision {
        return Some("it does not see images".to_string());
    }
    if task.needs_reasoning && !caps.reasoning {
        return Some("it does not reason".to_string());
    }
    if task.needs_tools {
        match caps.tool_protocol {
            ToolProtocol::Structured => {}
            ToolProtocol::Text => {
                return Some("it only reads the tools as text".to_string());
            }
            ToolProtocol::None => return Some("it does not run tools".to_string()),
        }
    }
    None
}

/// How well a provider fits the task (the bigger, the better).
fn fit_score(caps: &ProviderCapacities, task: &TaskRequirements) -> i32 {
    let mut score = 0i32;
    if task.needs_tools && caps.tool_protocol == ToolProtocol::Structured {
        score += 8;
    }
    if task.needs_reasoning && caps.reasoning {
        score += 4;
    }
    if task.needs_vision && caps.vision {
        score += 4;
    }
    // The window that is left over is worth something, but not more than
    // the capabilities (a huge window does not make a small model smarter).
    let spare = caps.context_chars.saturating_sub(task.context_chars);
    score += std::cmp::min(spare / 4_000, 4) as i32;
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(id: &str, tier: &str, model: &str) -> ProviderEntry {
        ProviderEntry {
            id: id.to_string(),
            name: id.to_string(),
            vendor: "Test".to_string(),
            endpoint: "https://example.test/v1/chat/completions".to_string(),
            model: model.to_string(),
            api_key: "k".to_string(),
            auth_type: "bearer".to_string(),
            tier: tier.to_string(),
            free_signup_url: String::new(),
            enabled: true,
            supports_reasoning: false,
            modo: String::new(),
        }
    }

    fn local_provider(id: &str) -> ProviderEntry {
        let mut p = provider(id, "offline", "local");
        p.endpoint = "http://127.0.0.1:8080/v1/chat/completions".to_string();
        p.auth_type = "local".to_string();
        p.api_key = String::new();
        p
    }

    fn vault(providers: Vec<ProviderEntry>) -> ProviderVault {
        ProviderVault {
            default_model: providers
                .first()
                .map(|p| p.id.clone())
                .unwrap_or_else(|| "local-seere".to_string()),
            providers,
        }
    }

    #[test]
    fn the_local_engine_is_chosen_for_a_plain_task() {
        let v = vault(vec![
            local_provider("local-seere"),
            provider("pollinations-free", "keyless", "mistral"),
            provider("minimax-m3.1-flash", "paid", "MiniMax-M3.1-Flash"),
        ]);
        let plan = choose_for_task(
            &v,
            &TaskRequirements::plain(),
            &RoutingContext::permissive(),
        );
        let chosen = plan.chosen.expect("there is a provider");
        assert_eq!(chosen.provider_id, "local-seere");
        assert_eq!(chosen.cost_class, CostClass::Local);
        assert!(!plan.spends_money, "the local engine is free");
    }

    #[test]
    fn a_free_provider_is_chosen_when_the_local_engine_cannot_serve() {
        // The local engine cannot see images: the task goes to the free tier.
        let mut gemini = provider("google-ai-studio", "free", "gemini-3.8-flash");
        gemini.supports_reasoning = true;
        let v = vault(vec![
            local_provider("local-seere"),
            provider("pollinations-free", "keyless", "mistral"),
            gemini,
        ]);
        let task = TaskRequirements {
            needs_vision: true,
            ..TaskRequirements::plain()
        };
        let plan = choose_for_task(&v, &task, &RoutingContext::permissive());
        let chosen = plan.chosen.expect("there is a provider");
        assert_eq!(chosen.provider_id, "google-ai-studio");
        assert_eq!(chosen.cost_class, CostClass::Free);
        assert!(!plan.spends_money);
    }

    #[test]
    fn the_paid_tier_is_only_reached_when_nothing_free_can_serve() {
        // MEASURED (2026-12-04, CI): the fixture did NOT say that the paid
        // provider reasons, so the router (correctly) rejected it for a task
        // that needs reasoning and nothing was chosen.
        let mut paid = provider("minimax-m3.1-flash", "paid", "MiniMax-M3.1-Flash");
        paid.supports_reasoning = true;
        let v = vault(vec![
            local_provider("local-seere"),
            provider("pollinations-free", "keyless", "mistral"),
            paid,
        ]);
        // A task that nobody free can do: the paid one can (it reasons).
        let task = TaskRequirements {
            complexity: TaskComplexity::Expert,
            needs_reasoning: true,
            ..TaskRequirements::plain()
        };
        let plan = choose_for_task(&v, &task, &RoutingContext::permissive());
        let chosen = plan.chosen.expect("there is a provider");
        assert_eq!(chosen.provider_id, "minimax-m3.1-flash");
        assert_eq!(chosen.cost_class, CostClass::Paid);
        assert!(plan.spends_money, "the paid tier spends the balance");
    }

    #[test]
    fn the_paid_tier_is_refused_when_the_daily_budget_is_spent() {
        let v = vault(vec![
            local_provider("local-seere"),
            provider("minimax-m3.1-flash", "paid", "MiniMax-M3.1-Flash"),
        ]);
        let task = TaskRequirements {
            complexity: TaskComplexity::Expert,
            ..TaskRequirements::plain()
        };
        let ctx = RoutingContext {
            budget: BudgetView {
                limit_usd: Some(1.0),
                spend_usd: 1.0,
            },
            ..RoutingContext::permissive()
        };
        let plan = choose_for_task(&v, &task, &ctx);
        assert!(plan.chosen.is_none(), "there is no budget left");
        assert!(
            plan.rejected
                .iter()
                .any(|(id, reason)| id == "minimax-m3.1-flash" && reason.contains("daily budget")),
            "the reason travels with the decision: {:?}",
            plan.rejected
        );
    }

    #[test]
    fn a_free_provider_is_never_vetoed_by_the_budget() {
        let v = vault(vec![
            local_provider("local-seere"),
            provider("pollinations-free", "keyless", "mistral"),
        ]);
        let ctx = RoutingContext {
            budget: BudgetView {
                limit_usd: Some(0.0),
                spend_usd: 5.0,
            },
            ..RoutingContext::permissive()
        };
        let task = TaskRequirements {
            complexity: TaskComplexity::Moderate,
            ..TaskRequirements::plain()
        };
        let plan = choose_for_task(&v, &task, &ctx);
        let chosen = plan.chosen.expect("the free tier still serves");
        assert_eq!(chosen.provider_id, "pollinations-free");
    }

    #[test]
    fn an_explicit_model_is_always_respected() {
        let v = vault(vec![
            local_provider("local-seere"),
            provider("minimax-m3.1-flash", "paid", "MiniMax-M3.1-Flash"),
        ]);
        let ctx = RoutingContext::permissive();
        let res = resolve_for_task(
            &v,
            Some("minimax-m3.1-flash"),
            &TaskRequirements::plain(),
            &ctx,
        );
        match res {
            ModelResolution::Explicit { model } => assert_eq!(model, "minimax-m3.1-flash"),
            other => panic!("the explicit model must win: {:?}", other),
        }
        // An empty model is NOT an explicit choice: the router decides.
        let res = resolve_for_task(&v, Some("   "), &TaskRequirements::plain(), &ctx);
        assert!(matches!(res, ModelResolution::Routed(_)));
    }

    #[test]
    fn a_disabled_or_retired_provider_is_never_chosen() {
        let mut off = provider("google-ai-studio", "free", "gemini-3.8-flash");
        off.enabled = false;
        let mut dead = provider("minimax-m2.7", "paid", "MiniMax-M2.7");
        dead.api_key = "k".to_string();
        let v = vault(vec![off, dead]);
        let task = TaskRequirements {
            complexity: TaskComplexity::Expert,
            ..TaskRequirements::plain()
        };
        let plan = choose_for_task(&v, &task, &RoutingContext::permissive());
        assert!(plan.chosen.is_none());
        assert!(plan
            .rejected
            .iter()
            .any(|(id, reason)| id == "google-ai-studio" && reason.contains("disabled")));
        assert!(plan
            .rejected
            .iter()
            .any(|(id, reason)| id == "minimax-m2.7" && reason.contains("retired")));
    }

    #[test]
    fn a_provider_without_a_credential_is_left_out() {
        let mut bare = provider("google-ai-studio", "free", "gemini-3.8-flash");
        bare.api_key = String::new();
        let v = vault(vec![bare]);
        let task = TaskRequirements {
            needs_vision: true,
            ..TaskRequirements::plain()
        };
        let plan = choose_for_task(&v, &task, &RoutingContext::permissive());
        assert!(plan.chosen.is_none());
        assert!(plan
            .rejected
            .iter()
            .any(|(id, reason)| { id == "google-ai-studio" && reason.contains("credential") }));
    }

    #[test]
    fn a_paused_provider_is_left_out_with_its_reason() {
        let v = vault(vec![provider(
            "google-ai-studio",
            "free",
            "gemini-3.8-flash",
        )]);
        let ctx = RoutingContext {
            blocked: vec![(
                "google-ai-studio".to_string(),
                "quota exhausted".to_string(),
            )],
            ..RoutingContext::permissive()
        };
        let task = TaskRequirements {
            needs_vision: true,
            ..TaskRequirements::plain()
        };
        let plan = choose_for_task(&v, &task, &ctx);
        assert!(plan.chosen.is_none());
        assert!(plan.rejected.iter().any(|(id, reason)| {
            id == "google-ai-studio" && reason.contains("quota is paused")
        }));
    }

    #[test]
    fn the_task_that_needs_the_tools_skips_the_text_only_engine() {
        let v = vault(vec![
            local_provider("local-seere"),
            provider("google-ai-studio", "free", "gemini-3.8-flash"),
        ]);
        let task = TaskRequirements {
            needs_tools: true,
            ..TaskRequirements::plain()
        };
        let plan = choose_for_task(&v, &task, &RoutingContext::permissive());
        let chosen = plan.chosen.expect("there is a provider");
        assert_eq!(
            chosen.provider_id, "google-ai-studio",
            "the local engine only reads the tools as text"
        );
        assert!(plan
            .rejected
            .iter()
            .any(|(id, reason)| id == "local-seere" && reason.contains("as text")));
    }

    #[test]
    fn the_complexity_bands_follow_the_size_of_the_request() {
        assert_eq!(
            TaskRequirements::estimate(10, false).complexity,
            TaskComplexity::Trivial
        );
        assert_eq!(
            TaskRequirements::estimate(2_000, false).complexity,
            TaskComplexity::Simple
        );
        assert_eq!(
            TaskRequirements::estimate(8_000, false).complexity,
            TaskComplexity::Moderate
        );
        assert_eq!(
            TaskRequirements::estimate(30_000, false).complexity,
            TaskComplexity::Hard
        );
        assert_eq!(
            TaskRequirements::estimate(90_000, false).complexity,
            TaskComplexity::Expert
        );
        // The tools lift the floor of the complexity.
        assert_eq!(
            TaskRequirements::estimate(10, true).complexity,
            TaskComplexity::Simple
        );
    }

    #[test]
    fn the_capacities_come_from_the_catalog() {
        let mut gemini = provider("google-ai-studio", "free", "gemini-3.8-flash");
        gemini.supports_reasoning = true;
        let caps = capabilities_of(&gemini);
        assert_eq!(caps.cost_class, CostClass::Free);
        assert_eq!(caps.tool_protocol, ToolProtocol::Structured);
        assert!(caps.vision, "the Gemini family sees images");
        assert!(caps.reasoning);
        assert_eq!(
            caps.context_chars,
            crate::model_catalog::umbral_compactacion("gemini-3.8-flash")
        );

        let local = capabilities_of(&local_provider("local-seere"));
        assert_eq!(local.cost_class, CostClass::Local);
        assert_eq!(
            local.tool_protocol,
            ToolProtocol::Text,
            "the offline engine reads the tools as text"
        );
        assert!(!local.vision);
        assert_eq!(local.max_complexity, TaskComplexity::Simple);
    }

    #[test]
    fn the_decision_is_pure_and_repeatable() {
        let v = vault(vec![
            local_provider("local-seere"),
            provider("pollinations-free", "keyless", "mistral"),
        ]);
        let ctx = RoutingContext::permissive();
        let task = TaskRequirements::plain();
        let a = choose_for_task(&v, &task, &ctx);
        let b = choose_for_task(&v, &task, &ctx);
        assert_eq!(a, b, "the same input gives the same decision");
    }

    #[test]
    fn the_chain_is_the_fallback_order() {
        let v = vault(vec![
            local_provider("local-seere"),
            provider("pollinations-free", "keyless", "mistral"),
            provider("minimax-m3.1-flash", "paid", "MiniMax-M3.1-Flash"),
        ]);
        let plan = choose_for_task(
            &v,
            &TaskRequirements::plain(),
            &RoutingContext::permissive(),
        );
        assert_eq!(plan.chain.first().map(|s| s.as_str()), Some("local-seere"));
        assert!(
            plan.chain.contains(&"pollinations-free".to_string()),
            "the free tier is the fallback: {:?}",
            plan.chain
        );
        assert!(
            !plan.chain.contains(&"minimax-m3.1-flash".to_string()),
            "the paid tier is not in the chain while a free one serves: {:?}",
            plan.chain
        );
    }

    #[test]
    fn the_default_of_the_catalog_still_routes_to_the_local_engine() {
        // The real vault of the daemon: the plain request keeps the local
        // engine, so the default behavior does not change.
        let v = crate::providers::ProviderVault {
            default_model: "local-seere".to_string(),
            providers: crate::provider_catalog::catalog_v13_1(),
        };
        let plan = choose_for_task(
            &v,
            &TaskRequirements::plain(),
            &RoutingContext::permissive(),
        );
        let chosen = plan.chosen.expect("there is a provider");
        assert_eq!(
            chosen.provider_id, "local-seere",
            "the plain request keeps the local engine"
        );
        assert!(!plan.spends_money);
    }
}
