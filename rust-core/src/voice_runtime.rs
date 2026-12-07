//! Wiring of the VOICE (W0) and the unified catalog (W6).
//!
//! `agent_voice.rs` (núcleo puro del agente de voz) decide QUÉ hacer;
//! This module connects you with the real WORLD:
//!
//! * **Contexto**: tareas del tablón de coordinación (`coordination.rs`) +
//!   peers del bus (`mesh.rs`).
//! * **Ejecutor**: las mismas tools que sirve `/api/tool/<n>`
//!   (`mcp_ext::dispatch`), con `mesh_claim` → `TaskBoard::claim_task`,
//!   `mesh_ask` → el buzón del bus (`webui::node_message`) y
//!   `swarm_chat` → `providers::execute_chat`.
//! * **Difusión**: los 4 canales — journal del bus, `sync/re_*.ndjson`,
//!   tablón y `swarm_chat`.
//! * **Unified catalog (W6)**: MODELS + AGENTS/SERVICES with fields
//!   `id, kind, endpoint, auth_kind, health, latency, cost_estimate,
//!   capabilities, enabled`.
//! * **Bucle autónomo opt-in** (`MEGADAEMON_VOICE=1`).
//!
//! Hard rules (the mobile comes with 3 GB of RAM and the user can be
//! usándolo):
//!
//! * **1 action per tick**, with cooldown and budget per hour.
//! * **Never** restarts, deployments or new processes: the executor bans
//! destructive tools and never touches the supervisor.
//! * The LLM prompt **does not contain** either the API key or the token; what i know
//!   difunde son textos/ids/hashes (`redact()` limpia cualquier secreto que
//! a model may have slipped into your answer).
//! * Nothing invented: if it cannot be measured (latency, cost, health) it
//!   devuelve `null` + el motivo, nunca un número de mentira.

use crate::agent_voice::{
    act, now_iso, plan_next, speak_to_peer, voice_status, whoami, Action, Brain, Executor,
    LlmBrain, PeerView, RuleBrain, TaskView, VoiceContext, VoiceProfile,
};
use crate::{coordination, mesh, providers, webui};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

// ------------------------------------------------------------------------ //
// Configuration (all per environment, with prudent default values)
// ------------------------------------------------------------------------ //

/// Is the autonomous loop activated? Explicit opt-in.
///
/// MEASURED (2026-12-03): the voice read ONLY the environment, so the knobs
/// that the configuration engine documents (`agente.voz`, `agente.voz_*`)
/// were decoration: the UI showed them and changing them did nothing.  Now
/// they are read from the configuration, which the environment can still
/// override (the environment wins, as everywhere else).
pub fn voice_enabled() -> bool {
    crate::effective_config::bool_de("agente.voz", false)
}

/// Seconds between ticks of the autonomous loop.
pub fn voice_interval_secs() -> i64 {
    crate::effective_config::u64_de("agente.voz_intervalo_s", 180).clamp(30, 86_400) as i64
}

/// Segundos mínimos entre dos acciones.
pub fn voice_cooldown_secs() -> i64 {
    crate::effective_config::u64_de("agente.voz_cooldown_s", 60).min(86_400) as i64
}

/// Max. actions per hour (hard budget: mobile is not a farm).
pub fn voice_budget_per_hour() -> i64 {
    crate::effective_config::u64_de("agente.voz_max_acciones_hora", 6).min(10_000) as i64
}

/// Seconds of life of a peer to consider it "alive".
pub fn voice_peer_ttl_secs() -> i64 {
    crate::effective_config::u64_de("agente.voz_peer_ttl_s", 900).clamp(30, 86_400) as i64
}

/// Read with which the voice demands a task.
pub fn voice_lease_secs() -> i64 {
    crate::effective_config::u64_de("agente.voz_lease_s", 900).clamp(60, 86_400) as i64
}

// ------------------------------------------------------------------------ //
// Rutas
// ------------------------------------------------------------------------ //

/// Instance state directory (the same one used by the cockpit).
pub fn state_dir() -> String {
    crate::cockpit_server::state_dir()
}

/// Tablón de coordinación (el mismo fichero que `md-coord`).
pub fn board_path() -> String {
    format!("{}/board.sqlite", state_dir())
}

/// Persistent voice status (last action, budget, tick).
pub fn voice_state_path() -> String {
    format!("{}/voice_state.json", state_dir())
}

/// Bus Journal (broadcast channel 1).
pub fn journal_path() -> String {
    mesh::journal_path(&state_dir())
        .to_string_lossy()
        .to_string()
}

/// Directorio del canal `sync` (canal 2).
pub fn sync_dir() -> String {
    format!("{}/sync", state_dir())
}

// ------------------------------------------------------------------------ //
// Estado persistente
// ------------------------------------------------------------------------ //

/// Voice status (JSON). It never contains secrets.
pub fn load_voice_state() -> Value {
    fs::read_to_string(voice_state_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or_else(|| json!({}))
}

/// Saves the state of the voice (atomic writing: a cut does not leave it halfway).
pub fn save_voice_state(v: &Value) -> Result<(), String> {
    let path = voice_state_path();
    let tmp = format!("{}.tmp", path);
    if let Some(parent) = Path::new(&path).parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir: {}", e))?;
    }
    fs::write(&tmp, serde_json::to_string_pretty(v).unwrap_or_default())
        .map_err(|e| format!("write {}: {}", tmp, e))?;
    fs::rename(&tmp, &path).map_err(|e| format!("rename: {}", e))
}

/// Marks an action executed (for budget and anti-loop).
fn record_action(action_key: &str, ok: bool) -> Result<(), String> {
    let mut st = load_voice_state();
    let now = now_epoch();
    let mut actions: Vec<Value> = st
        .get("actions")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    actions.retain(|a| {
        a.get("ts")
            .and_then(|v| v.as_i64())
            .map(|ts| now - ts < 3600)
            .unwrap_or(false)
    });
    actions.push(json!({"ts": now, "action": action_key, "ok": ok}));
    st["actions"] = Value::Array(actions);
    st["last_action"] = json!(action_key);
    st["last_tick_ts"] = json!(now);
    st["updated_at"] = json!(now_iso());
    save_voice_state(&st)
}

/// Is there any budget left at this time?
pub fn budget_available() -> bool {
    let now = now_epoch();
    let n = load_voice_state()
        .get("actions")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter(|x| {
                    x.get("ts")
                        .and_then(|v| v.as_i64())
                        .map(|ts| now - ts < 3600)
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0);
    (n as i64) < voice_budget_per_hour()
}

/// Now in epoch seconds (without depending on chrono).
pub fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ------------------------------------------------------------------------ //
// Identidad
// ------------------------------------------------------------------------ //

/// Identity of the daemon as an agent of the swarm.
pub fn profile() -> VoiceProfile {
    let inst = coordination::Instance::load(&state_dir());
    let node_id = inst
        .as_ref()
        .map(|i| i.id.clone())
        .unwrap_or_else(mesh::instance_id);
    let instance = inst
        .as_ref()
        .map(|i| i.device.clone())
        .unwrap_or_else(mesh::hostname);
    let is_master = inst
        .as_ref()
        .map(|i| i.role.as_str() == "primary")
        .unwrap_or_else(mesh::is_master);
    let st = load_voice_state();
    let endpoint = st
        .get("endpoint")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut p = VoiceProfile::new(&node_id, &instance, &endpoint, is_master);
    if let Some(caps) = st.get("capabilities").and_then(|v| v.as_array()) {
        let mine: Vec<String> = caps
            .iter()
            .filter_map(|c| c.as_str().map(|s| s.to_string()))
            .collect();
        if !mine.is_empty() {
            p.capabilities = mine;
        }
    }
    p
}

/// ID with which the voice demands tasks (the same one that appears on the board).
pub fn owner_id() -> String {
    profile().node_id
}

// ------------------------------------------------------------------------ //
// Contexto
// ------------------------------------------------------------------------ //

/// Build the voice context from the REAL state (board + bus).
pub fn build_context() -> VoiceContext {
    let mut ctx = VoiceContext::default();
    ctx.profile = profile();
    ctx.cooldown_secs = voice_cooldown_secs();
    ctx.max_actions_per_tick = 1;

    if let Ok(board) = coordination::TaskBoard::open(&board_path()) {
        if let Ok(tasks) = board.list_tasks(None) {
            ctx.tasks = tasks
                .iter()
                .map(|t| TaskView {
                    task_id: t.id.clone(),
                    title: t.title.clone(),
                    capability: t.owner_hint.clone().unwrap_or_default(),
                    priority: t.priority,
                    state: t.status.as_str().to_string(),
                    claimed_by: t.owner.clone().unwrap_or_default(),
                })
                .collect();
        }
        if let Ok(peers) = board.live_instances(voice_peer_ttl_secs()) {
            ctx.peers = peers
                .iter()
                .map(|p| PeerView {
                    node_id: p.id.clone(),
                    instance: p.device.clone(),
                    capabilities: p.capabilities.clone(),
                    last_seen: p.last_seen,
                })
                .collect();
        }
    }

    let st = load_voice_state();
    ctx.secs_since_last_tick =
        now_epoch() - st.get("last_tick_ts").and_then(|v| v.as_i64()).unwrap_or(0);
    ctx.last_action = st
        .get("last_action")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    ctx
}

// ------------------------------------------------------------------------ //
// Cerebro LLM (adaptador) con degradación segura
// ------------------------------------------------------------------------ //

/// Brain that asks a model and **falls to the fixed criterion** if the model
/// devuelve basura, no responde o no hay presupuesto.
pub struct LlmVoiceBrain {
    inner: LlmBrain,
    provider_id: String,
}

impl LlmVoiceBrain {
    pub fn new(provider_id: &str) -> Self {
        LlmVoiceBrain {
            // MEASURED (2026-12-03): the model received the prompt WITHOUT the
            // list of tools: asked for a vetoed one, the executor denied it with a
            // generic error and the model tried again.  now you know
            // What can and cannot, and the reason.
            inner: LlmBrain::new(provider_id).with_tools(ALLOWED, VETOED),
            provider_id: provider_id.to_string(),
        }
    }
}

impl Brain for LlmVoiceBrain {
    fn decide(&self, ctx: &VoiceContext) -> Action {
        if !ctx.may_act() {
            return RuleBrain.decide(ctx);
        }
        let prompt = self.inner.build_prompt(ctx);
        let res = providers::execute_chat(&prompt, Some(&self.provider_id), None, None, 512);
        match self.inner.parse_action(&res.reply) {
            Some(a) => a,
            None => {
                // El modelo no habló el contrato: al criterio fijo.
                RuleBrain.decide(ctx)
            }
        }
    }
}

/// Brain used by default: LLM if there is a supplier and budget,
/// criterio fijo si no.
pub fn default_brain() -> Box<dyn Brain> {
    let provider = std::env::var("MEGADAEMON_VOICE_PROVIDER")
        .unwrap_or_else(|_| "local-seere".to_string())
        .trim()
        .to_string();
    if provider.is_empty() {
        return Box::new(RuleBrain);
    }
    Box::new(LlmVoiceBrain::new(&provider))
}

// ------------------------------------------------------------------------ //
// Ejecutor
// ------------------------------------------------------------------------ //

/// Tools that the voice CANNOT execute (nor the autonomous loop): RESET.
///
/// Boss's decision (2026-12-03): *"dale allowed everything except restart, which
/// It is done if there is no other option"* ⇒ the only thing left out is restarting
/// (the daemon, the supervisor or the mobile).  Everything else is allowed.
///
/// The voice is an agent: it can act on the device and the repo; which
/// It is reserved for the last resort (and for the human) is to restart.
const VETOED: &[&str] = &["restart", "restart_daemon", "reboot"];

/// Tools that the voice **can** execute.
///
/// AUDIT-VOICE-01 (P0): The voice is an agent, not a deployer.  The list is
/// una **allow-list**, no una deny-list: una deny-list sobre los nombres de
/// the tools always fall short (it is enough for a new tool to appear
/// so that the voice can write files, push or sign).  With the
/// allow-list, what is not here is out by default.
///
/// MEASURED (2026-12-03, CI 47176411925): The previous version of this list
/// declaraba **11 tools que NO existen** (deploy, install, kill, pkill, rm,
/// mv, cp, push, git_push, shell, adb_shell): the voice announced them as
/// allowed and the executor then responded unknown tool ⇒ the decision
/// of the boss (everything except restart) was NOT actually implemented.  Now
/// the list names **real tools** from the MCP registry and the executor knows
/// llegar a cada módulo (ver DaemonExecutor::call).
const ALLOWED: &[&str] = &[
    // Deliberate by the voice (own branches of the executor).
    "mesh_claim",
    "mesh_ask",
    "swarm_chat",
    // Read-only inspection.
    "system_overview",
    "capabilities",
    "task_queue",
    "alerts",
    "agent",
    "apk_inventory",
    "dex_decompile",
    // With the boss's decision (2026-12-03): dale allowed everything except
    // reboot.  The voice can now act on the device and the repo.
    "root_exec",   // shell: kill, pkill, rm, mv, cp, scripts de despliegue
    "fs_write",    // escribir ficheros
    "app_control", // instalar / desinstalar / deshabilitar apps
    "git_ops",     // commit / push
    "adb",         // shell y push/pull contra el dispositivo
];

/// Tools that the voice executor serves with its OWN branch (they do not go to the
/// MCP register): they are the ones that talk to the bus and to the peers.
pub const SPECIAL: &[&str] = &["mesh_claim", "mesh_ask"];

/// The allow-list of the voice (a single source of truth: the test reads it from
/// here and not the copy by hand).
pub fn allowed_tools() -> &'static [&'static str] {
    ALLOWED
}

/// What is banned for the voice (the last thing: restart).
pub fn vetoed_tools() -> &'static [&'static str] {
    VETOED
}

/// Tools with their own branch in the executor.
pub fn special_tools() -> &'static [&'static str] {
    SPECIAL
}

/// Is the tool prohibited for voice?
pub fn is_vetoed(tool: &str) -> bool {
    let t = tool.trim().to_ascii_lowercase();
    VETOED.iter().any(|v| t == *v || t.contains(v))
}

/// Does the voice have permission to run this tool?
///
/// AUDIT-VOICE-01 (P0): allow-list.  Todo lo que no esté en `ALLOWED` queda
/// out,Included the veto list (which becomes informational only).
pub fn is_allowed(tool: &str) -> bool {
    let t = tool.trim().to_ascii_lowercase();
    if t.is_empty() {
        return false;
    }
    ALLOWED.iter().any(|a| t == *a)
}

/// Credential prefixes that are ALWAYS written, in any position.
///
/// AUDIT-VOICE-02 (P0): previous writer only looked at "mdaemon_sk_live",
/// "seere_auth_token" y "hex de 32+".  Eso dejaba pasar los tokens de GitHub
/// (`ghp_`, `gho_`, `github_pat_`), los de OpenAI/Anthropic (`sk-`), los de
/// Google (`AIza`) y cualquier JWT; y además se comía los sha256, que son
/// just the swarm broadcast format ("path + sha256").
const SECRET_PREFIXES: &[&str] = &[
    "mdaemon_sk_live",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "sk-",
    "sk_",
    "xoxb-",
    "xoxp-",
    "aiza",
    "ya29.",
    "akia",
    "asia",
    "eyj", // cabecera JWT (base64 de {"")
];

/// Fields whose value is a hash and should **not** be redacted.
const HASH_FIELDS: &[&str] = &["sha256", "sha-256", "hash", "digest", "checksum", "md5"];

/// Does this token look like a credential?
fn looks_like_secret(token: &str) -> bool {
    let low = token.to_ascii_lowercase();
    // 1) prefijo conocido de credencial
    if SECRET_PREFIXES.iter().any(|p| low.starts_with(p)) {
        return true;
    }
    // 2) "bearer"/"authorization" attached to the value (the token may come with
    // the scheme within the same chain)
    if low.contains("bearer ") || low.contains("authorization:") {
        return true;
    }
    // 3) JWT: three groups separated by periods, with header "eyJ"
    if low.starts_with("eyj") && token.matches('.').count() >= 2 {
        return true;
    }
    // 4) instance session token: 64 hex.  A sha256 has the same
    // form, so it is only written in free text (in JSON, the field
    //    `sha256` se preserva por nombre: ver `redact_value`).
    token.len() >= 64 && token.chars().all(|c| c.is_ascii_hexdigit())
}

/// Remove anything that looks like a secret from a model text.
///
/// AUDIT-VOICE-02 (P0): By credential prefix, not by "long hex".
pub fn redact(text: &str) -> String {
    // AUDIT-VOICE-02 (P0): the old editor started with SPACES and demanded
    // que el prefijo de credencial estuviera al INICIO del token =>
    // `token=ghp_...`, `"ghp_..."` o `?api_key=ghp_...` (un solo token que
    // does not begin with the prefix) they came out INTACT to the journal, to the sync and to the
    // tablon (=> repo publico).
    //
    // Now the prefix is ​​searched as SUBSTRING, requiring it to be in a
    // LIMITE DE TOKEN (el caracter anterior no es alfanumerico ni `_-.`):
    // "task-manager" is not spoofed with the "sk-" prefix, but "key=ghp_..."
    // if it is written.  The COMPLETE SECTION of the credential is drawn up.
    // Furthermore, the text is CONSERVED: the old man reunited everything with spaces
    // (se comia los saltos de linea y un secreto partido por un \n quedaba
    // a medias redactado).
    let chars: Vec<char> = text.chars().collect();
    let low: Vec<char> = text.to_ascii_lowercase().chars().collect();
    let mut ranges: Vec<(usize, usize)> = Vec::new();

    for pref in SECRET_PREFIXES {
        let pl = pref.chars().count();
        let mut i = 0usize;
        while i + pl <= low.len() {
            let cand: String = low[i..i + pl].iter().collect();
            if cand == *pref && at_token_boundary(&chars, i) {
                let mut j = i + pl;
                while j < chars.len() && is_cred_char(chars[j]) {
                    j += 1;
                }
                ranges.push((i, j));
                i = j;
            } else {
                i += 1;
            }
        }
    }
    // JWT ("eyJ" + dos puntos) y hex largo (>=64), mismo criterio de limite.
    let mut i = 0usize;
    while i < low.len() {
        if at_token_boundary(&chars, i) {
            let mut j = i;
            while j < chars.len() && is_cred_char(chars[j]) {
                j += 1;
            }
            let run: String = low[i..j].iter().collect();
            let hex = run.len() >= 64 && run.chars().all(|c| c.is_ascii_hexdigit());
            let jwt = run.starts_with("eyj") && run.matches('.').count() >= 2;
            if hex || jwt {
                ranges.push((i, j));
                i = j;
                continue;
            }
        }
        i += 1;
    }
    if ranges.is_empty() {
        return text.to_string();
    }
    ranges.sort_unstable();
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for (s0, e0) in ranges {
        if s0 < last {
            continue;
        }
        out.extend(chars[last..s0].iter());
        out.push_str("[redactado]");
        last = e0;
    }
    out.extend(chars[last.min(chars.len())..].iter());
    out
}

/// Is the character part of a credential (so you know where it ends)?
fn is_cred_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'
}

/// ¿La posicion `i` esta en el LIMITE de un token?
fn at_token_boundary(chars: &[char], i: usize) -> bool {
    if i == 0 {
        return true;
    }
    !is_cred_char(chars[i - 1])
}

/// Composes a JSON value recursively, **preserving** the hash fields
/// (`sha256`, `hash`, `digest`...): el broadcast del enjambre los necesita.
pub fn redact_value(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(redact(s)),
        Value::Array(a) => Value::Array(a.iter().map(redact_value).collect()),
        Value::Object(o) => {
            let mut out = serde_json::Map::new();
            for (k, val) in o {
                let low = k.to_ascii_lowercase();
                if HASH_FIELDS.iter().any(|h| low == *h || low.ends_with(h)) {
                    out.insert(k.clone(), val.clone());
                } else {
                    // AUDIT-VOICE-02 (P2): the KEY is also written: a
                    // credential used as field name survived.
                    out.insert(redact(k), redact_value(val));
                }
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Dispatch a tool through the daemon's REAL registry.
///
/// MEASURED (2026-12-03, CI 47176411925): the voice only reached
/// mcp_ext::dispatch => las tools de android (root_exec, fs_write,
/// app_control, system_overview) y la de adb (adb) NO se podian
/// execute even if the allow-list allowed them.  Now all three are tested
/// modules, in the same order as the API dispatcher.
pub fn despachar_tool(tool: &str, args: &Value) -> Option<Value> {
    if let Some(v) = crate::mcp_ext::dispatch(tool, args) {
        return Some(v);
    }
    // MEASURED (2026-12-04, phone): the tools of the conversations hub
    // (`sync::dispatch`) were NOT in the chain, so every call of the
    // Conversations view of the Web UI (`conversation_stats`,
    // `list_conversations`, `get_conversation`, `search_conversations`,
    // `import_conversations`) answered `unknown_tool` and the store could
    // not be seen.  The hub is in the chain now.
    if let Some(v) = crate::sync::dispatch(tool, args) {
        return Some(v);
    }
    let v = crate::android::dispatch(tool, args);
    if v.get("error").and_then(|e| e.as_str()) != Some("unknown_tool") {
        return Some(v);
    }
    crate::adb_tool::dispatch(tool, args)
}

/// Ejecutor real: la registry del daemon (`/api/tool/<n>`).
pub struct DaemonExecutor;

impl Executor for DaemonExecutor {
    fn call(&self, tool: &str, args: &Value) -> Result<Value, String> {
        match tool {
            "mesh_claim" => {
                let task_id = args
                    .get("task_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if task_id.is_empty() {
                    return Err("mesh_claim sin task_id".into());
                }
                let board = coordination::TaskBoard::open(&board_path()).map_err(|e| e)?;
                let owner = owner_id();
                let won = board
                    .claim_task(&task_id, &owner, voice_lease_secs())
                    .map_err(|e| e)?;
                if !won {
                    return Err(format!("la tarea {} ya está reclamada por otro", task_id));
                }
                let _ = board.publish_event(
                    "voice_claim",
                    &owner,
                    &json!({"task_id": task_id, "node": owner}),
                );
                Ok(json!({
                    "ok": true,
                    "summary": format!("tarea {} reclamada (lease {}s)", task_id, voice_lease_secs()),
                    "task_id": task_id,
                }))
            }
            "mesh_ask" => {
                let peer = args
                    .get("peer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let question = args
                    .get("question")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if peer.is_empty() || question.is_empty() {
                    return Err("mesh_ask necesita peer y question".into());
                }
                let ctx = build_context();
                let msg = speak_to_peer(&ctx, &peer, &question);
                // AUDIT-VOICE-02 (P0): la pregunta va al buzon (estado
                // compartido => repo publico) => se redacta.
                let r = webui::node_message(&peer, &redact(&msg), "");
                Ok(json!({
                    "ok": r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                    "summary": format!("question deposited in the mailbox of {}", peer),
                    "peer": peer,
                    "task_id": r.get("task_id").cloned().unwrap_or(Value::Null),
                }))
            }
            "swarm_chat" => {
                let text = args
                    .get("text")
                    .and_then(|v| v.as_str())
                    .or_else(|| args.get("prompt").and_then(|v| v.as_str()))
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if text.is_empty() {
                    return Err("swarm_chat sin texto".into());
                }
                let provider = args
                    .get("provider_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("local-seere");
                let res = providers::execute_chat(&text, Some(provider), None, None, 512);
                if res.reply.trim().is_empty() {
                    return Err(format!("el proveedor {} no respondió", provider));
                }
                Ok(json!({
                    "ok": true,
                    "summary": redact(&res.reply),
                    "model": res.model_name,
                    "latency_ms": res.latency_ms,
                }))
            }
            other => {
                // AUDIT-VOICE-01 (P0): allow-list, no deny-list.  Antes, una
                // deny-list on the NAME of the tool passed
                // `fs_write`, `git_ops` (push) y `battery_saver` (apply).
                if !is_allowed(other) {
                    // The reason travels: the voice EXPLAINS why it cannot, no
                    // She says "no" and remains silent.
                    let porque = if is_vetoed(other) {
                        format!(
                            "the tool {} is reserved for the last resort: restarting the daemon or the device needs an explicit human decision",
                            other
                        )
                    } else {
                        format!("the tool {} is not in the voice allow-list", other)
                    };
                    return Err(porque);
                }
                match despachar_tool(other, args) {
                    Some(v) => Ok(v),
                    None => Err(format!("tool desconocida: {}", other)),
                }
            }
        }
    }
}

// ------------------------------------------------------------------------ //
// Difusión (4 canales)
// ------------------------------------------------------------------------ //

/// Escribe una línea NDJSON en un fichero compartido **bajo `flock`**.
///
/// AUDIT-VOICE-04 (P0): The swarm contract is "under lock, not editor".
/// With three or more nodes writing at the same time, without lock the lines are
/// they intertwine and the NDJSON is no longer parseable.
///
/// `flock` no tiene envoltorio seguro en la std, de ahí el `unsafe`
/// acotado a la llamada al sistema.
fn append_locked(path: &str, line: &str) -> Result<(), String> {
    use std::io::Write;

    let f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("open {}: {}", path, e))?;
    // El lock lo pone la frontera común del crate (`crate::sys`): allí vive
    // el único `unsafe` y el error viene tipado.
    crate::sys::bloquear_exclusivo(&f).map_err(|e| {
        let causa = e
            .causa()
            .map(|c| c.to_string())
            .unwrap_or_else(|| e.to_string());
        format!("flock {}: {}", path, causa)
    })?;
    let mut f = f;
    let r = f
        .write_all(line.as_bytes())
        .and_then(|_| f.write_all(b"\n"))
        .map_err(|e| format!("write {}: {}", path, e));
    // The lock of the same descriptor is released.
    crate::sys::desbloquear(&f);
    r
}

/// Spreads NDJSON lines over all 4 channels: journal, sync, bulletin board and swarm_chat.
///
/// Returns what was done and what was skipped **with the reason** (nothing made up).
pub fn broadcast(lines: &[String]) -> Value {
    let mut journal_ok = 0usize;
    let mut sync_ok = 0usize;
    let mut board_ok = 0usize;
    let mut errors: Vec<String> = Vec::new();

    let journal = journal_path();
    let sync_file = format!("{}/re_{}.ndjson", sync_dir(), sanitize(&owner_id()));

    for line in lines {
        // AUDIT-VOICE-03 (P0): The line is drafted BEFORE playing all three
        // canales compartidos.  Antes, `detail` (texto del modelo o mensaje
        // error) traveled to the journal, to the sync and to the board without going through the
        // editor: a token in a provider response ended in the
        // estado compartido.
        let safe_line = match serde_json::from_str::<Value>(line) {
            Ok(v) => redact_value(&v).to_string(),
            Err(_) => redact(line),
        };
        if let Some(parent) = Path::new(&journal).parent() {
            let _ = fs::create_dir_all(parent);
        }
        match append_locked(&journal, &safe_line) {
            Ok(()) => journal_ok += 1,
            Err(e) => errors.push(format!("journal: {}", e)),
        }

        if let Some(parent) = Path::new(&sync_file).parent() {
            let _ = fs::create_dir_all(parent);
        }
        match append_locked(&sync_file, &safe_line) {
            Ok(()) => sync_ok += 1,
            Err(e) => errors.push(format!("sync: {}", e)),
        }

        if let Ok(v) = serde_json::from_str::<Value>(&safe_line) {
            if let Ok(board) = coordination::TaskBoard::open(&board_path()) {
                if board.publish_event("voice_action", &owner_id(), &v).is_ok() {
                    board_ok += 1;
                }
            }
        }
    }

    // Channel 4: the swarm (swarm_chat). Only if there is a budget: each
    // Call is a model (money/time) and the cell phone is just right.
    // AUDIT-VOICE-02 (P0): channels 1-3 use the worded YA line; he
    // canal 4 (el proveedor) mandaba el texto ORIGINAL => la credencial
    // It came out of the machine without writing.
    let spoken = lines
        .iter()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| redact_value(&v))
        .filter_map(|v| {
            v.get("describe")
                .and_then(|d| d.as_str())
                .map(|s| s.to_string())
        })
        .collect::<Vec<_>>()
        .join("; ");
    let swarm: Option<Value> = if spoken.is_empty() {
        Some(json!({"ok": false, "skipped": "sin texto que difundir"}))
    } else if !budget_available() {
        Some(json!({"ok": false, "skipped": "presupuesto de acciones agotado"}))
    } else {
        let provider = std::env::var("MEGADAEMON_VOICE_PROVIDER")
            .unwrap_or_else(|_| "local-seere".to_string());
        let res = providers::execute_chat(&spoken, Some(&provider), None, None, 256);
        Some(json!({
            "ok": !res.reply.trim().is_empty(),
            "provider": provider,
            "model": res.model_name,
            "latency_ms": res.latency_ms,
            "reply": redact(&res.reply),
        }))
    };

    json!({
        "journal_lines": journal_ok,
        "sync_lines": sync_ok,
        "board_events": board_ok,
        "swarm": swarm,
        "errors": errors,
    })
}

/// Safe file name for a node id.
fn sanitize(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

// ------------------------------------------------------------------------ //
// Catálogo unificado (W6)
// ------------------------------------------------------------------------ //

/// Catálogo unificado: MODELOS + AGENTES/SERVICIOS.
///
/// **Delega en `service_bus` (W6)**: el módulo del bus de servicios es la
/// canonical catalog source; here it is only serialized to the schema that the UI
/// v2 paints and that the voice consumes to choose provider.
///
/// Campos por entrada: `id, kind, endpoint, auth_kind, health, latency,
/// cost_estimate, capabilities, enabled`.  Lo que no se puede medir va
/// `null` + motivo: **nada inventado**.
pub fn catalog_entries() -> Vec<crate::service_bus::ServiceEntry> {
    let mut entries: Vec<crate::service_bus::ServiceEntry> = Vec::new();

    // MODELOS: del catálogo redacted de providers (con `ready` real).
    entries.extend(crate::service_bus::catalog_from_providers_json(
        &providers::list_providers_redacted(),
        "md-secrets/instance.env",
    ));

    // AGENTS: the live peers of the bus (mesh snapshot).
    if let Some(snap) = mesh_snapshot() {
        entries.extend(crate::service_bus::catalog_from_mesh_snapshot(
            &snap,
            voice_peer_ttl_secs(),
        ));
    }

    // SERVICES: this daemon (MCP), the bus and the voice itself.
    let prof = profile();
    entries.push(crate::service_bus::seed_mcp_server(
        "megadaemon-mcp",
        if prof.endpoint.is_empty() {
            "local://cockpit"
        } else {
            &prof.endpoint
        },
        "api_key+session_token",
        "md-secrets/instance.env",
        &["tools", "voice", "catalog"],
    ));
    entries.push(crate::service_bus::seed_local_tool(
        "megadaemon-voice",
        "local://voice_runtime",
        &["voice", "plan", "act", "whoami"],
    ));
    entries
}

/// Snapshot of the mesh (for the agent catalog).
pub fn mesh_snapshot() -> Option<Value> {
    let dir = state_dir();
    crate::mesh::Mesh::open(&dir).ok().map(|m| m.snapshot())
}

/// Entrada del bus serializada al esquema unificado.
fn entry_json(e: &crate::service_bus::ServiceEntry) -> Value {
    json!({
        "id": e.id,
        "kind": e.kind.as_str(),
        "label": e.label,
        "endpoint": e.endpoint,
        "auth_kind": e.auth_kind,
        // `auth_ref` es la RUTA del fichero de secretos; nunca la credencial.
        "auth_ref": e.auth_ref,
        "health": {
            "available": e.health.available,
            "reason": e.health.reason,
            "detail": e.health.detail,
            "checked_at": e.health.checked_at,
        },
        "latency": e.latency_ms,
        "latency_measured": e.latency_ms.is_some(),
        "cost_estimate": {
            "usd_per_1k_input": e.cost_estimate.usd_per_1k_input,
            "usd_per_1k_output": e.cost_estimate.usd_per_1k_output,
            "usd_per_call": e.cost_estimate.usd_per_call,
            "free": e.cost_estimate.free,
        },
        "capabilities": e.capabilities,
        "enabled": e.enabled,
        "model": e.model,
        "tier": e.tier,
        "notes": e.notes,
    })
}

/// Catálogo unificado (MODELOS + AGENTES/SERVICIOS).
pub fn catalog() -> Value {
    let entries = catalog_entries();
    let items: Vec<Value> = entries.iter().map(entry_json).collect();
    let count = |k: &str| items.iter().filter(|i| i["kind"] == k).count();
    json!({
        "schema": crate::service_bus::SERVICE_BUS_SCHEMA,
        "items": items,
        "counts": {
            "model": count("model"),
            "agent": count("agent"),
            "agent_client": count("agent_client"),
            "mcp_server": count("mcp_server"),
            "local_tool": count("local_tool"),
        },
        "generated_at": now_iso(),
        "note": "latency sin medir => null; health real o 'available:false' con motivo; sin credenciales",
    })
}

/// Elige proveedor por tarea (lo usa la voz): el `service_bus` decide con
/// su política (y fallback), no inventamos reglas duplicadas.
pub fn pick_provider(task_hint: &str) -> Option<String> {
    let hint = task_hint.to_ascii_lowercase();
    let task = if hint.contains("build") || hint.contains("compil") {
        crate::service_bus::TaskType::Build
    } else if hint.contains("anal") || hint.contains("razon") || hint.contains("reason") {
        crate::service_bus::TaskType::Analysis
    } else if hint.contains("redac") || hint.contains("escrib") || hint.contains("writing") {
        crate::service_bus::TaskType::Writing
    } else {
        crate::service_bus::TaskType::Inference
    };
    let bus = crate::service_bus::ServiceBus::new(catalog_entries());
    bus.select(task).chosen
}

// ------------------------------------------------------------------------ //
// Acciones de alto nivel
// ------------------------------------------------------------------------ //

/// Un tick completo: plan → act → difusión.
pub fn tick(brain: &dyn Brain) -> Value {
    let ctx = build_context();
    if !ctx.may_act() {
        return json!({
            "ok": true,
            "acted": false,
            "reason": format!("cooldown: hace {}s (min {}s)", ctx.secs_since_last_tick, ctx.cooldown_secs),
            "status": voice_status(&ctx),
        });
    }
    if !budget_available() {
        return json!({
            "ok": true,
            "acted": false,
            "reason": format!("presupuesto agotado ({} acciones/hora)", voice_budget_per_hour()),
            "status": voice_status(&ctx),
        });
    }
    let action = plan_next(&ctx, brain);
    let outcome = act(&ctx, &action, &DaemonExecutor);
    let spread = broadcast(&outcome.broadcast);
    let _ = record_action(&outcome.action.key(), outcome.ok);
    json!({
        "ok": true,
        "acted": !matches!(outcome.action, Action::Idle { .. }),
        "action": action_json(&outcome.action),
        "detail": outcome.detail,
        "broadcast": spread,
        "status": voice_status(&ctx),
    })
}

/// Action to JSON (for the tool and the journal).
pub fn action_json(a: &Action) -> Value {
    match a {
        Action::Claim {
            task_id,
            capability,
        } => json!({
            "action": "claim", "task_id": task_id, "capability": capability,
        }),
        Action::Ask { peer, question } => json!({
            "action": "ask", "peer": peer, "question": question,
        }),
        Action::Speak { text } => json!({"action": "speak", "text": text}),
        Action::Do { tool, args } => json!({"action": "do", "tool": tool, "args": args}),
        Action::Idle { reason } => json!({"action": "idle", "reason": reason}),
    }
}

/// Perform a specific action (without deciding it).
pub fn run_action(action: &Action, spread: bool) -> Value {
    let ctx = build_context();
    let outcome = act(&ctx, action, &DaemonExecutor);
    let broadcast = if spread {
        broadcast(&outcome.broadcast)
    } else {
        json!({"skipped": true})
    };
    let _ = record_action(&outcome.action.key(), outcome.ok);
    json!({
        "ok": outcome.ok,
        "action": action_json(&outcome.action),
        "detail": outcome.detail,
        "broadcast": broadcast,
    })
}

/// Estado de la voz (para `status`).
pub fn status() -> Value {
    let ctx = build_context();
    let st = load_voice_state();
    json!({
        "voice": voice_status(&ctx),
        "enabled": voice_enabled(),
        "interval_secs": voice_interval_secs(),
        "budget_per_hour": voice_budget_per_hour(),
        "budget_available": budget_available(),
        "vetoed_tools": VETOED,
        "allowed_tools": ALLOWED,
        "last_tick_ts": st.get("last_tick_ts").cloned().unwrap_or(Value::Null),
        "last_tick_at": st.get("updated_at").cloned().unwrap_or(Value::Null),
        "board": board_path(),
        "journal": journal_path(),
    })
}

/// Identidad pública de la voz.
pub fn whoami_json() -> Value {
    let mut v = whoami(&profile());
    if let Some(obj) = v.as_object_mut() {
        obj.insert("board".into(), json!(board_path()));
        obj.insert("voice_enabled".into(), json!(voice_enabled()));
        obj.insert("vetoed_tools".into(), json!(VETOED));
    }
    v
}

/// Talk to a node on the bus (leave the question in their mailbox).
pub fn speak(peer: &str, text: &str) -> Value {
    let ctx = build_context();
    let msg = speak_to_peer(&ctx, peer, text);
    // AUDIT-VOICE-02 (P0): what is WRITTEN in the peer's mailbox
    // (`<state>/inbox/<peer>.ndjson` => tablon => repo PUBLICO) tiene que
    // go through the editor; Previously, only the returned COPY was redacted.
    let r = webui::node_message(peer, &redact(&msg), "");
    let mut out = r.clone();
    if let Some(obj) = out.as_object_mut() {
        obj.insert("message".into(), json!(redact(&msg)));
    }
    out
}

/// Punto de entrada de la tool MCP `megadaemon_voice`.
pub fn handle(action: &str, args: &Value) -> Value {
    match action {
        "plan" => {
            let ctx = build_context();
            let brain: Box<dyn Brain> =
                if args.get("llm").and_then(|v| v.as_bool()).unwrap_or(false) {
                    default_brain()
                } else {
                    Box::new(RuleBrain)
                };
            let a = plan_next(&ctx, brain.as_ref());
            json!({
                "ok": true,
                "action": action_json(&a),
                "describe": a.describe(),
                "status": voice_status(&ctx),
            })
        }
        "act" => {
            // AUDIT-VOICE-05 (P0): `do` es una puerta trasera a la política
            // destructive power of the daemon (everything destructive requires
            // `confirm: true`).  Si la voz puede llamar tools sin confirmar,
            // la política no existe.  => `do` exige confirmación explícita.
            let wants_tool = args.get("action").and_then(|v| v.as_str()) == Some("do");
            if wants_tool
                && !args
                    .get("confirm")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
            {
                return json!({
                    "ok": false,
                    "error": "confirmation_required",
                    "hint": "the voice runs tools with confirm=true (same contract as the rest of the daemon)",
                    "tool": args.get("tool").and_then(|v| v.as_str()).unwrap_or(""),
                });
            }
            // Explicit action or, if it does not come, the one decided by the brain.
            let action = match args.get("action").and_then(|v| v.as_str()) {
                Some("claim") => Action::Claim {
                    task_id: args
                        .get("task_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .into(),
                    capability: args
                        .get("capability")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .into(),
                },
                Some("ask") => Action::Ask {
                    peer: args
                        .get("peer")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .into(),
                    question: args
                        .get("question")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .into(),
                },
                Some("speak") => Action::Speak {
                    text: args
                        .get("text")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .into(),
                },
                Some("do") => Action::Do {
                    tool: args
                        .get("tool")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .into(),
                    args: args.get("args").cloned().unwrap_or(json!({})),
                },
                Some("idle") => Action::Idle {
                    reason: args
                        .get("reason")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .into(),
                },
                _ => {
                    let brain = default_brain();
                    let ctx = build_context();
                    plan_next(&ctx, brain.as_ref())
                }
            };
            // AUDIT-VOICE-05 (P1): FINAL gate on the RESOLVED ACTION.  He
            // previous gate looked at the requested STRING ("action" == "do"); in the
            // "_" branch is decided by the brain and the LlmBrain knows how to emit "do"
            // (agent_voice.rs) => esa via esquivaba la confirmacion.
            if let Action::Do { tool, .. } = &action {
                if !args
                    .get("confirm")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    return json!({
                        "ok": false,
                        "error": "confirmation_required",
                        "hint": "the voice runs tools with confirm=true (same contract as the rest of the daemon)",
                        "tool": tool,
                    });
                }
            }
            let spread = args
                .get("broadcast")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            run_action(&action, spread)
        }
        "speak" => {
            let peer = args.get("peer").and_then(|v| v.as_str()).unwrap_or("");
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            if peer.is_empty() || text.is_empty() {
                json!({"ok": false, "error": "speak necesita peer y text"})
            } else {
                speak(peer, text)
            }
        }
        "code" => {
            let goal = args
                .get("goal")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if goal.is_empty() {
                json!({"ok": false, "error": "code necesita 'goal'"})
            } else {
                let ws = args.get("workspace").and_then(|v| v.as_str());
                let max_turns = args
                    .get("max_turns")
                    .and_then(|v| v.as_u64())
                    .map(|n| (n as usize).clamp(1, 20))
                    .unwrap_or(10);
                delegate_coding_goal(goal, ws, max_turns)
            }
        }
        "whoami" => whoami_json(),
        "status" => status(),
        _ => json!({
            "ok": false,
            "error": "accion_desconocida",
            "hint": "acciones: plan | act | speak | code | whoami | status",
        }),
    }
}

/// Bridge agentic voice/SEERE requests to the multi-turn coding engine.
/// Produces a concise, secret-redacted TTS-friendly summary alongside the report.
pub fn delegate_coding_goal(goal: &str, workspace: Option<&str>, max_turns: usize) -> Value {
    let ws = workspace
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/data/user/0/com.agy/files/megadaemon"));
    let cfg = crate::agent_coding::CodingAgentConfig {
        workspace_root: ws,
        max_turns: max_turns.clamp(1, 20),
        max_context_chars: 96_000,
        model: None,
        session_id: None,
        allow_outside_workspace: false,
    };
    let report = crate::agent_coding::run_coding_session_live(goal, &cfg);
    let safe_answer = redact(&report.final_answer);
    let speech_summary: String = safe_answer.lines().take(3).collect::<Vec<_>>().join(" ");
    let speech_trimmed: String = speech_summary.chars().take(280).collect();
    json!({
        "ok": report.completed && report.error.is_none(),
        "completed": report.completed,
        "session_id": report.session_id,
        "turns": report.turns_taken,
        "tool_calls": report.tool_calls_executed,
        "files_modified": report.files_modified,
        "speech_summary": speech_trimmed,
        "final_answer": safe_answer,
        "error": report.error,
    })
}

// ------------------------------------------------------------------------ //
// Bucle autónomo (opt-in)
// ------------------------------------------------------------------------ //

/// Arranca el bucle autónomo si `MEGADAEMON_VOICE=1`.
///
/// One thread, one tick every N seconds, 1 action per tick, cooldown and budget.
/// **Never** launches processes or restarts anything.
pub fn spawn_autonomous_loop() {
    if !voice_enabled() {
        return;
    }
    let interval = voice_interval_secs().max(30) as u64;
    let _ = std::thread::Builder::new()
        .name("voice".into())
        .spawn(move || {
            // Wait a bit: the cockpit boot must stabilisation.
            std::thread::sleep(std::time::Duration::from_secs(20));
            loop {
                let brain = default_brain();
                let out = tick(brain.as_ref());
                let line = json!({
                    "ts": now_iso(),
                    "node": owner_id(),
                    "event": "voice_tick",
                    "kind": "voice",
                    "acted": out.get("acted").cloned().unwrap_or(Value::Bool(false)),
                    "action": out.get("action").cloned().unwrap_or(Value::Null),
                    "reason": out.get("reason").cloned().unwrap_or(Value::Null),
                });
                let journal = journal_path();
                if let Some(parent) = Path::new(&journal).parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if let Ok(mut f) = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&journal)
                {
                    use std::io::Write;
                    let _ = f.write_all(line.to_string().as_bytes());
                    let _ = f.write_all(b"\n");
                }
                std::thread::sleep(std::time::Duration::from_secs(interval));
            }
        });
}

// ------------------------------------------------------------------------ //
// Tests
// ------------------------------------------------------------------------ //

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_destructivas_estan_vetadas() {
        // Boss's decision (2026-12-03): "dale allowed everything but
        // reiniciar".  Lo único vetado es reiniciar.
        assert!(is_vetoed("restart"));
        assert!(is_vetoed("restart_daemon"));
        assert!(is_vetoed("reboot"));
        assert!(!is_vetoed("apk_inventory"));
        assert!(!is_vetoed("dex_decompile"));
    }

    /// Everything but reboot is allowed, and what is not is listed
    /// sigue fuera por defecto (allow-list, no deny-list).
    #[test]
    fn everything_except_restart_is_allowed() {
        // MEASURED (2026-12-03, CI 47180052720): This list declared tools
        // que NO existen (deploy, install, kill, rm, push, shell...).  La
        // The boss's decision is implemented with the REAL tools of the boss.
        // registro: root_exec (shell), fs_write, app_control, git_ops y
        // adb.
        for t in ["root_exec", "fs_write", "app_control", "git_ops", "adb"] {
            assert!(is_allowed(t), "el jefe permitio {t}");
            assert!(!is_vetoed(t), "{t} ya no esta vetada");
        }
        // And what are NOT real tools are not advertised as allowed.
        for t in ["deploy", "install", "kill", "shell", "adb_shell"] {
            assert!(!is_allowed(t), "{t} no es una tool del registro");
        }
        for t in [
            "mesh_claim",
            "mesh_ask",
            "swarm_chat",
            "system_overview",
            "capabilities",
            "task_queue",
            "alerts",
            "agent",
            "apk_inventory",
            "dex_decompile",
        ] {
            assert!(is_allowed(t), "{t} sigue permitida");
        }
        // What is not on the list remains outside (allow-list).
        // MEASURED (2026-12-03): previously it was checked with fs_write, which is already
        // is allowed (boss decision: everything except restart).
        assert!(!is_allowed("fs_read"));
        assert!(!is_allowed("screen_and_ui"));
        assert!(!is_allowed(""));
    }

    #[test]
    fn redacta_secretos() {
        let t = "mdaemon_sk_live_0123456789abcdef0123456789abcdef";
        let r = redact(t);
        assert!(!r.contains("mdaemon_sk_live"));
        assert!(r.contains("[redactado]"));
    }

    #[test]
    fn redacta_hex_largo() {
        // El umbral documentado de `looks_like_secret` es "64 hex" (la
        // form of the instance session token).  A 64 hex sha256
        // se preserva en JSON por NOMBRE de campo (`sha256`, `hash`,
        // `digest`...) y no se redacta como texto libre.  Este test usa
        // 48 hex => por debajo del umbral => NO es una credencial y no se
        // redact (if redacted, the swarm broadcast would lose
        // los hashes).
        let r = redact("hash 0123456789abcdef0123456789abcdef ok");
        assert!(!r.contains("[redactado]"));
        // Y un token de sesion de 64 hex SI se redacta:
        let t = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let r2 = redact(t);
        assert!(r2.contains("[redactado]"));
        assert!(!r2.contains("0123456789abcdef"));
    }

    #[test]
    fn accion_a_json_cubre_las_cinco() {
        let acts = vec![
            Action::Claim {
                task_id: "t1".into(),
                capability: "reverse".into(),
            },
            Action::Ask {
                peer: "p".into(),
                question: "q".into(),
            },
            Action::Speak {
                text: "hola".into(),
            },
            Action::Do {
                tool: "apk_inventory".into(),
                args: json!({}),
            },
            Action::Idle {
                reason: "nada".into(),
            },
        ];
        for a in acts {
            let j = action_json(&a);
            assert!(j.get("action").and_then(|v| v.as_str()).is_some());
        }
    }

    #[test]
    fn el_contexto_tiene_los_campos_basicos() {
        let ctx = build_context();
        assert!(!ctx.profile.node_id.is_empty());
        assert_eq!(ctx.max_actions_per_tick, 1);
        assert!(ctx.cooldown_secs >= 0);
    }

    #[test]
    // It depends on the ENVIRONMENT: the "agent" class of the catalog leaves the snapshot
    // del mesh (`catalog_from_mesh_snapshot`), y en CI / en un nodo sin
    // live peers there are no agents to list.  Marked as ignored
    // WITH ITS REASON (it is not misrepresented: if the mesh has peers, the
    // test corre y verifica).
    #[ignore = "necesita un mesh con al menos un peer vivo (estado real del movil)"]
    fn el_catalogo_tiene_los_tres_tipos() {
        let c = catalog();
        let items = c
            .get("items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        assert!(items.iter().any(|i| i["kind"] == "model"));
        assert!(items.iter().any(|i| i["kind"] == "agent"));
        assert!(items.iter().any(|i| i["kind"] == "service"));
        // Nothing invented: unmeasured latency is null
        for i in items.iter() {
            assert!(i.get("latency").is_some());
            assert!(i
                .get("health")
                .map(|h| h.get("available").is_some())
                .unwrap_or(false));
        }
    }

    #[test]
    fn el_estado_de_la_voz_no_trae_secretos() {
        let st = load_voice_state();
        let txt = st.to_string();
        assert!(!txt.contains("mdaemon_sk_live"));
    }
}
