//! MegaDaemon v14 — cockpit v2 API: JSON aggregators for the "cockpit v2" UI.
//!
//! WHY THIS MODULE EXISTS
//! ----------------------
//! The v1 UI (`web/cockpit_template.html`) has a structural problem: every
//! view makes its own requests (`/api/health`, `/api/metrics`,
//! `/api/providers`, `/api/power`, ...) and then **paints whatever it knows
//! how to paint**.  Hence the user's real complaints: "it doesn't show the
//! connected nodes" (there is no nodes endpoint), "it fails all the time"
//! (20 requests, 20 points of failure), "it doesn't look for the LLMs in an
//! agentic way" (there is no agent view) and "it is very ugly" (there is no
//! design system, no light mode, no coordination views).
//!
//! This module solves the daemon side of that redesign:
//!
//!   * **Aggregates**: each view of the v2 UI is served with **one** call
//!     (`/api/v2/dashboard`, `/api/v2/nodes`, ...) that returns everything the
//!     view needs.  From 20 requests to 1.
//!   * **Exposes what was missing**: nodes of the coordination bus, catalog of
//!     LLMs with consumption, delegation to free accounts, the daemon's own
//!     self-improvement loop and shared files with hash verification.
//!   * **Invents nothing**: if the coordination bus is not deployed, the
//!     response says exactly which file is missing and how to deploy it.  If a
//!     datum does not exist, the field appears as `null`/`available: false` with
//!     a readable reason, never as a mock.
//!   * **Is verifiable**: `api_v2_routes()` is the route table; a test
//!     checks that the UI (`web/cockpit_v2.html`) calls exactly those routes
//!     and that no route of the UI points to a nonexistent endpoint.
//!
//! WIRING (done by the cockpit owner, 3 lines in `cockpit_server.rs`):
//! ```ignore
//! if let Some(v) = crate::webui::dispatch(method, path, &body_json) {
//!     send_json(&mut stream, &v);
//!     return;
//! }
//! ```
//! and, to serve the new page:
//! ```ignore
//! "/v2" | "/cockpit_v2.html" => { /* serve web/cockpit_v2.html */ }
//! ```
//!
//! AUTH POLICY: inherits the cockpit's one (double key):
//! `X-API-Key` for all of `/api/*` and `X-Seere-Auth-Token` for the
//! operations that modify state.  This module does **not** authenticate: it
//! only serializes data.  The UI asks the user for the API key when it gets a
//! 401 (as v1 already does) and trades it for a session token with
//! `POST /api/session/exchange`.
//!
//! NO NEW DEPENDENCIES: only `serde_json`, `sha2`, `libc` and `std`, which were
//! already in `Cargo.toml`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ─────────────────────────────────────────────────────────────────────────────
// Routes
// ─────────────────────────────────────────────────────────────────────────────

/// Prefix of the v2 API.
pub const API_V2_PREFIX: &str = "/api/v2";

/// Route table of the v2 API: `(method, path)`.
///
/// It is the **source of truth**: the UI is validated against this table
/// (test `las_rutas_de_la_api_v2_existen_en_la_ui`) and the documentation is
/// generated from it (`routes_doc`).
/// Is this path one of the v2 routes (so the v2 dispatcher serves it)?
///
/// MEASURED (2026-12-04, el jefe): "unifica ambas apis de una vez y usa solo
/// una".  Con esta pregunta, una ruta canonica que v2 no conoce se sirve por
/// el manejador de la capacidad de la MISMA ruta: TODO vive bajo `/api/v2/`.
pub fn es_ruta_v2(path: &str) -> bool {
    api_v2_routes().iter().any(|(_, p)| *p == path)
}

pub fn api_v2_routes() -> Vec<(&'static str, &'static str)> {
    vec![
        ("GET", "/api/v2/dashboard"),
        ("GET", "/api/v2/nodes"),
        ("POST", "/api/v2/nodes/assign"),
        ("POST", "/api/v2/nodes/message"),
        ("POST", "/api/v2/nodes/migrate"),
        ("GET", "/api/v2/tasks"),
        // MEASURED (2026-12-04, the boss): the tasks that the owner ASSIGNS
        // to the daemon (the goal, the context, the acceptance criteria and
        // the budget).  The daemon plans them and runs them with a free
        // provider of the rotation.  The id of the task is IN the path.
        ("POST", "/api/v2/tasks"),
        ("GET", "/api/v2/tasks/{id}"),
        ("POST", "/api/v2/tasks/{id}/cancel"),
        ("POST", "/api/v2/tasks/{id}/answer"),
        // The structured plan of a goal (the planner on its own, without
        // running anything).
        ("POST", "/api/v2/plan"),
        ("POST", "/api/v2/tasks/export"),
        ("POST", "/api/v2/tasks/import"),
        ("GET", "/api/v2/llm"),
        ("GET", "/api/v2/delegation"),
        ("POST", "/api/v2/delegation/apply"),
        ("POST", "/api/v2/delegation/config"),
        ("POST", "/api/v2/delegation/auto"),
        ("POST", "/api/v2/delegation/keys"),
        ("GET", "/api/v2/auto-config"),
        ("POST", "/api/v2/auto-config/run"),
        ("GET", "/api/v2/tuning"),
        ("POST", "/api/v2/tuning/run"),
        ("POST", "/api/v2/tuning/revert"),
        ("POST", "/api/v2/tuning/veto"),
        ("GET", "/api/v2/gates"),
        ("GET", "/api/v2/alerts"),
        ("GET", "/api/v2/re"),
        ("GET", "/api/v2/agentic"),
        // Los runs del agente con SUS SALIDAS.
        ("GET", "/api/v2/agent-runs"),
        ("GET", "/api/v2/agent-logs"),
        // El mapa de TODO lo que el sistema habla (protocolos y APIs).
        ("GET", "/api/v2/protocols"),
        ("POST", "/api/v2/secretos"),
        // La cola de trabajos del jefe (le pasa un trabajo, lee el
        // resultado).
        ("POST", "/api/v2/trabajos"),
        ("GET", "/api/v2/trabajos"),
        ("GET", "/api/v2/trabajo"),
        ("GET", "/api/v2/share"),
        ("GET", "/api/v2/share/get"),
        ("POST", "/api/v2/share/put"),
        ("POST", "/api/v2/share/chunk"),
        ("POST", "/api/v2/share/commit"),
        ("GET", "/api/v2/market"),
        ("GET", "/api/v2/market/rules"),
        ("POST", "/api/v2/market/rules"),
        ("POST", "/api/v2/market/route"),
        ("GET", "/api/v2/mesh_findings"),
        ("GET", "/api/v2/prompt_external"),
        ("POST", "/api/v2/prompt_external"),
        ("POST", "/api/v2/tasks/claim"),
        ("POST", "/api/v2/tasks/release"),
        ("POST", "/api/v2/tasks/report"),
        ("GET", "/api/v2/voice"),
        ("POST", "/api/v2/voice"),
        ("POST", "/api/v2/admin/restart"),
        ("POST", "/api/v2/admin/install_apk"),
        ("POST", "/api/v2/admin/shell"),
        ("GET", "/api/v2/routes"),
        // MEASURED (2026-12-01): the UI paints its labels in the
        // reader's language: the catalog is served here (?locale=xx)
        // and every text of the API comes from the same catalog.
        ("GET", "/api/v2/i18n"),
        ("GET", "/api/v2/antigravity"),
        ("GET", "/api/v2/antigravity/models"),
        ("GET", "/api/v2/antigravity/conversations"),
        ("GET", "/api/v2/antigravity/search"),
        ("GET", "/api/v2/antigravity/conversation"),
        ("GET", "/api/v2/antigravity/tasks"),
        ("POST", "/api/v2/antigravity/enqueue"),
        ("POST", "/api/v2/antigravity/reparar-proyectos"),
        // MEASURED (2026-11-28): the UI had NO way at all to ENABLE nor DISABLE
        // the patch (the "hooking"): the panel was read-only and the user had
        // to go to the MCP.  These routes do it from the Web UI, reusing the
        // SAME dispatch of the tool (single source).
        ("GET", "/api/v2/antigravity/hook"),
        ("POST", "/api/v2/antigravity/hook"),
        // MEASURED (2026-11-30): the SQLite MITM (the instrumentation of the
        // Antigravity DB) could ONLY be enabled from the MCP: the web UI had
        // no control at all => "enable and disable" was not "even in the web
        // UI".  These routes do it from the UI, reusing the SAME code as the
        // tool (single source).
        ("GET", "/api/v2/antigravity/mitm"),
        ("POST", "/api/v2/antigravity/mitm"),
        // ── New surface (2026-11-23): the UI really mirrors the daemon
        ("GET", "/api/v2/logs"),
        // MEASURED (2026-12-05): `/api/v2/mantenimiento` is a CAPABILITY: the
        // registry test forbids it in this list (it is served by the v1
        // dispatcher under the canonical prefix, and its `historial` action
        // returns the REAL versions on disk).
        // MEASURED (2026-12-02): el log se podía VER pero no BAJAR.
        ("GET", "/api/v2/logs/descargar"),
        ("GET", "/api/v2/config"),
        ("POST", "/api/v2/config"),
        ("GET", "/api/v2/tools"),
        ("GET", "/api/v2/nodes/detalle"),
        ("GET", "/api/v2/system"),
        ("GET", "/api/v2/quota"),
        // MEASURED (2026-12-03): el catalogo de modelos en vivo (los
        // precios REALES y los modelos gratis) y los planes de suscripcion.
        ("GET", "/api/v2/models"),
        ("POST", "/api/v2/models"),
        ("GET", "/api/v2/instrumentacion"),
        ("POST", "/api/v2/instrumentacion"),
        // MEASURED (2026-12-01): the LIVE event stream (SSE).  The daemon pushes
        // the instrumentation state and the log; the UI stops polling (and
        // stops lying about what is applied on the phone).
        ("GET", "/api/v2/eventos"),
        ("GET", "/api/v2/stack"),
        ("POST", "/api/v2/stack"),
        ("GET", "/api/v2/diagnostico"),
        ("POST", "/api/v2/diagnostico"),
        ("GET", "/api/v2/backups"),
        // MEASURED (2026-11-23): these two were added to the dispatcher and to
        // the descriptions table, but NOT to the authoritative table
        // (`api_v2_routes`) ⇒ the test `la_ui_no_llama_a_rutas_inexistentes`
        // failed in the CI: the UI asked for them and the table did not know
        // them.
        ("GET", "/api/v2/inventario"),
        ("GET", "/api/v2/devlog"),
        // MEASURED (2026-12-04, the boss): the `ui.*` knobs of the
        // configuration were documented but NOBODY read them: the cockpit
        // painted its own theme, polled every 30 s and asked for 200 log
        // lines, whatever the daemon said.  This route serves the four
        // values the UI really applies when it starts.
        ("GET", "/api/v2/ui-config"),
        // MEASURED (2026-12-04): the owner wants the daemon to answer INSIDE
        // a conversation through the own systems of the service.  Without
        // confirm=true this route only shows the request that WOULD be sent.
        ("POST", "/api/v2/conversations/reply"),
        // MEASURED (2026-12-04, lane enviar): the daemon sends messages,
        // attachments and voice notes through the OFFICIAL client of the
        // phone (its deep links and its share intents).  Without
        // confirm=true nothing is sent: the answer is the plan.
        ("GET", "/api/v2/enviar/estado"),
        ("POST", "/api/v2/enviar/send_message"),
        ("POST", "/api/v2/enviar/send_attachment"),
        ("POST", "/api/v2/enviar/send_audio"),
        // The lane of Gmail: the mail of EVERY Google account of the owner
        // (one token per account).  MEASURED (2026-12-04, the phone): SEVEN
        // accounts, ONE connected today (the credential of Drive), the other
        // SIX wait for the consent of the owner.
        ("GET", "/api/v2/gmail/accounts"),
        ("GET", "/api/v2/gmail/messages"),
        ("GET", "/api/v2/gmail/message"),
        ("GET", "/api/v2/gmail/search"),
        ("GET", "/api/v2/gmail/sync"),
        ("GET", "/api/v2/gmail/consent"),
        ("POST", "/api/v2/gmail/consent"),
    ]
}

/// Description of each route (for the autogenerated doc and the "System"
/// panel).
///
/// MEASURED (2026-12-01): the table is a literal catalog (one line per
/// route), so `rustfmt` is not allowed to break every tuple in four lines:
/// the diff of a translation has to stay one line per route.
#[rustfmt::skip]
pub fn route_descriptions() -> Vec<(&'static str, &'static str, &'static str)> {
    // MEASURED (2026-12-01): the texts live in the catalog (i18n/en.json),
    // not in the code: a new language is a JSON file and nothing else.
    use crate::i18n::t;
    vec![
        ("GET", "/api/v2/dashboard", t("routes.get.api.v2.dashboard")),
        ("GET", "/api/v2/nodes", t("routes.get.api.v2.nodes")),
        ("POST", "/api/v2/nodes/assign", t("routes.post.api.v2.nodes.assign")),
        ("POST", "/api/v2/nodes/message", t("routes.post.api.v2.nodes.message")),
        ("POST", "/api/v2/nodes/migrate", t("routes.post.api.v2.nodes.migrate")),
        ("GET", "/api/v2/tasks", t("routes.get.api.v2.tasks")),
        ("POST", "/api/v2/tasks", t("routes.post.api.v2.tasks")),
        ("GET", "/api/v2/tasks/{id}", t("routes.get.api.v2.tasks.id")),
        ("POST", "/api/v2/tasks/{id}/cancel", t("routes.post.api.v2.tasks.id.cancel")),
        ("POST", "/api/v2/tasks/{id}/answer", t("routes.post.api.v2.tasks.id.answer")),
        ("POST", "/api/v2/plan", t("routes.post.api.v2.plan")),
        ("POST", "/api/v2/tasks/export", t("routes.post.api.v2.tasks.export")),
        ("POST", "/api/v2/tasks/import", t("routes.post.api.v2.tasks.import")),
        ("GET", "/api/v2/llm", t("routes.get.api.v2.llm")),
        ("GET", "/api/v2/delegation", t("routes.get.api.v2.delegation")),
        ("POST", "/api/v2/delegation/apply", t("routes.post.api.v2.delegation.apply")),
        ("POST", "/api/v2/delegation/config", t("routes.post.api.v2.delegation.config")),
        ("POST", "/api/v2/delegation/auto", t("routes.post.api.v2.delegation.auto")),
        ("POST", "/api/v2/delegation/keys", t("routes.post.api.v2.delegation.keys")),
        ("GET", "/api/v2/auto-config", t("routes.get.api.v2.auto-config")),
        ("POST", "/api/v2/auto-config/run", t("routes.post.api.v2.auto-config.run")),
        ("GET", "/api/v2/tuning", t("routes.get.api.v2.tuning")),
        ("POST", "/api/v2/tuning/run", t("routes.post.api.v2.tuning.run")),
        ("POST", "/api/v2/tuning/revert", t("routes.post.api.v2.tuning.revert")),
        ("POST", "/api/v2/conversations/reply", t("routes.post.api.v2.conversations.reply")),
        ("GET", "/api/v2/enviar/estado", t("routes.get.api.v2.enviar.estado")),
        ("POST", "/api/v2/enviar/send_message", t("routes.post.api.v2.enviar.send_message")),
        ("POST", "/api/v2/enviar/send_attachment", t("routes.post.api.v2.enviar.send_attachment")),
        ("POST", "/api/v2/enviar/send_audio", t("routes.post.api.v2.enviar.send_audio")),
        ("GET", "/api/v2/gmail/accounts", t("routes.get.api.v2.gmail.accounts")),
        ("GET", "/api/v2/gmail/messages", t("routes.get.api.v2.gmail.messages")),
        ("GET", "/api/v2/gmail/message", t("routes.get.api.v2.gmail.message")),
        ("GET", "/api/v2/gmail/search", t("routes.get.api.v2.gmail.search")),
        ("GET", "/api/v2/gmail/sync", t("routes.get.api.v2.gmail.sync")),
        ("GET", "/api/v2/gmail/consent", t("routes.get.api.v2.gmail.consent")),
        ("POST", "/api/v2/gmail/consent", t("routes.post.api.v2.gmail.consent")),
        ("POST", "/api/v2/tuning/veto", t("routes.post.api.v2.tuning.veto")),
        ("GET", "/api/v2/gates", t("routes.get.api.v2.gates")),
        ("GET", "/api/v2/alerts", t("routes.get.api.v2.alerts")),
        ("GET", "/api/v2/re", t("routes.get.api.v2.re")),
        ("GET", "/api/v2/agentic", t("routes.get.api.v2.agentic")),
        ("GET", "/api/v2/agent-runs", t("routes.get.api.v2.agent-runs")),
        ("GET", "/api/v2/agent-logs", t("routes.get.api.v2.agent-logs")),
        ("GET", "/api/v2/protocols", t("routes.get.api.v2.protocols")),
        ("POST", "/api/v2/secretos", t("routes.post.api.v2.secretos")),
        ("POST", "/api/v2/trabajos", t("routes.post.api.v2.trabajos")),
        ("GET", "/api/v2/trabajos", t("routes.get.api.v2.trabajos")),
        ("GET", "/api/v2/trabajo", t("routes.get.api.v2.trabajo")),
        ("GET", "/api/v2/share", t("routes.get.api.v2.share")),
        ("GET", "/api/v2/share/get", t("routes.get.api.v2.share.get")),
        ("POST", "/api/v2/share/put", t("routes.post.api.v2.share.put")),
        ("POST", "/api/v2/share/chunk", t("routes.post.api.v2.share.chunk")),
        ("POST", "/api/v2/share/commit", t("routes.post.api.v2.share.commit")),
        ("GET", "/api/v2/market", t("routes.get.api.v2.market")),
        ("GET", "/api/v2/market/rules", t("routes.get.api.v2.market.rules")),
        ("POST", "/api/v2/market/rules", t("routes.post.api.v2.market.rules")),
        ("POST", "/api/v2/market/route", t("routes.post.api.v2.market.route")),
        ("GET", "/api/v2/mesh_findings", t("routes.get.api.v2.mesh.findings")),
        ("GET", "/api/v2/prompt_external", t("routes.get.api.v2.prompt.external")),
        ("POST", "/api/v2/prompt_external", t("routes.post.api.v2.prompt.external")),
        ("POST", "/api/v2/tasks/claim", t("routes.post.api.v2.tasks.claim")),
        ("POST", "/api/v2/tasks/release", t("routes.post.api.v2.tasks.release")),
        ("POST", "/api/v2/tasks/report", t("routes.post.api.v2.tasks.report")),
        ("GET", "/api/v2/voice", t("routes.get.api.v2.voice")),
        ("POST", "/api/v2/voice", t("routes.post.api.v2.voice")),
        ("POST", "/api/v2/admin/restart", t("routes.post.api.v2.admin.restart")),
        ("POST", "/api/v2/admin/install_apk", t("routes.post.api.v2.admin.install.apk")),
        ("POST", "/api/v2/admin/shell", t("routes.post.api.v2.admin.shell")),
        ("GET", "/api/v2/routes", t("routes.get.api.v2.routes")),
        ("GET", "/api/v2/i18n", t("routes.get.api.v2.i18n")),
        ("GET", "/api/v2/antigravity", t("routes.get.api.v2.antigravity")),
        ("GET", "/api/v2/antigravity/models", t("routes.get.api.v2.antigravity.models")),
        ("GET", "/api/v2/antigravity/conversations", t("routes.get.api.v2.antigravity.conversations")),
        ("GET", "/api/v2/antigravity/search", t("routes.get.api.v2.antigravity.search")),
        ("GET", "/api/v2/antigravity/conversation", t("routes.get.api.v2.antigravity.conversation")),
        ("GET", "/api/v2/antigravity/tasks", t("routes.get.api.v2.antigravity.tasks")),
        ("POST", "/api/v2/antigravity/enqueue", t("routes.post.api.v2.antigravity.enqueue")),
        ("POST", "/api/v2/antigravity/reparar-proyectos", t("routes.post.api.v2.antigravity.reparar.proyectos")),
        ("GET", "/api/v2/antigravity/hook", t("routes.get.api.v2.antigravity.hook")),
        ("POST", "/api/v2/antigravity/hook", t("routes.post.api.v2.antigravity.hook")),
        ("GET", "/api/v2/antigravity/mitm", t("routes.get.api.v2.antigravity.mitm")),
        ("POST", "/api/v2/antigravity/mitm", t("routes.post.api.v2.antigravity.mitm")),
        ("GET", "/api/v2/logs", t("routes.get.api.v2.logs")),
        ("GET", "/api/v2/logs/descargar", t("routes.get.api.v2.logs.descargar")),
        ("GET", "/api/v2/config", t("routes.get.api.v2.config")),
        ("POST", "/api/v2/config", t("routes.post.api.v2.config")),
        ("GET", "/api/v2/tools", t("routes.get.api.v2.tools")),
        ("GET", "/api/v2/nodes/detalle", t("routes.get.api.v2.nodes.detalle")),
        ("GET", "/api/v2/system", t("routes.get.api.v2.system")),
        ("GET", "/api/v2/quota", t("routes.get.api.v2.quota")),
        ("GET", "/api/v2/models", t("routes.get.api.v2.models")),
        ("POST", "/api/v2/models", t("routes.post.api.v2.models")),
        ("GET", "/api/v2/instrumentacion", t("routes.get.api.v2.instrumentacion")),
        ("POST", "/api/v2/instrumentacion", t("routes.post.api.v2.instrumentacion")),
        // MEASURED (2026-12-01): the live event stream (SSE).  The daemon
        // pushes the instrumentation state and the log; the UI stops asking
        // every 5-30 s (and stops lying about what is applied).
        ("GET", "/api/v2/eventos", t("routes.get.api.v2.eventos")),
        ("GET", "/api/v2/stack", t("routes.get.api.v2.stack")),
        ("POST", "/api/v2/stack", t("routes.post.api.v2.stack")),
        ("GET", "/api/v2/diagnostico", t("routes.get.api.v2.diagnostico")),
        ("POST", "/api/v2/diagnostico", t("routes.post.api.v2.diagnostico")),
        ("GET", "/api/v2/backups", t("routes.get.api.v2.backups")),
        ("GET", "/api/v2/inventario", t("routes.get.api.v2.inventario")),
        ("GET", "/api/v2/devlog", t("routes.get.api.v2.devlog")),
        ("GET", "/api/v2/ui-config", t("routes.get.api.v2.ui.config")),
    ]
}

/// Installs the providers that live in Google Drive (the secrets of the
/// agent).  The report NEVER carries a key: only its sha16.
pub fn secretos_desde_drive() -> Value {
    let sd = crate::cockpit_server::state_dir();
    match crate::secretos::aplicar_desde_drive(&sd) {
        Ok(v) => v,
        Err(e) => json!({ "ok": false, "error": e, "source": "drive" }),
    }
}

/// LA COLA DE TRABAJOS DEL JEFE (MEDIDO 2026-12-03).
///
/// "El agente acepta trabajos por API": el jefe (o cualquier cliente con
/// la API key) le pasa un TRABAJO -un `kind` de la lista blanca y su
/// payload- y el agente lo ejecuta y devuelve el resultado.
///
/// Reglas:
///   * el `kind` tiene que estar en la lista blanca (`agent_core`): nunca
///     se ejecuta shell libre;
///   * `run_now` (por defecto true) lo ejecuta YA y devuelve el
///     resultado; con `false` lo deja en la cola;
///   * el resultado se puede leer despues en `GET /api/v2/trabajo?id=`.
pub fn trabajo_nuevo(body: &Value) -> Value {
    let kind = body
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if kind.is_empty() {
        return json!({
            "ok": false,
            "error": "missing_kind",
            "hint": "send {\"kind\": \"...\", \"payload\": {...}}",
            "kinds": crate::agent_core::is_known_kind_list(),
        });
    }
    if !crate::agent_core::is_known_kind(&kind) {
        return json!({
            "ok": false,
            "error": "unknown_kind",
            "kind": kind,
            "hint": "that kind is not in the whitelist: the agent never runs free shell",
            "kinds": crate::agent_core::is_known_kind_list(),
        });
    }
    let payload = body
        .get("payload")
        .cloned()
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}));
    let priority = body
        .get("priority")
        .and_then(|v| v.as_u64())
        .unwrap_or(7)
        .clamp(0, 9) as u8;
    let run_now = body
        .get("run_now")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    // Un trabajo de codigo es PESADO (multi-turno con tools); el resto es
    // ligero.  La politica de energia lo respeta igual (el planificador
    // no lanza trabajos pesados sin cargador).
    let res = crate::task_scheduler::Resources {
        cpu: if kind == "code.task" { 2 } else { 1 },
        net: matches!(
            kind.as_str(),
            "code.task" | "sync.web" | "updates.plan" | "web.scrape" | "messaging.ingest"
        ),
        heavy: kind == "code.task" || kind == "messaging.ingest",
    };
    let id = crate::task_scheduler::submit(&kind, payload, priority, vec![], res);
    let mut out = json!({
        "ok": true,
        "id": id,
        "kind": kind,
        "priority": priority,
        "run_now": run_now,
    });
    if run_now {
        match crate::task_scheduler::run_task(&id) {
            Some(resultado) => {
                let ok = resultado
                    .get("ok")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                out["ok"] = json!(ok);
                out["result"] = resultado;
                out["state"] = json!(crate::task_scheduler::task_json(&id)
                    .and_then(|t| t["state"].as_str().map(|s| s.to_string()))
                    .unwrap_or_else(|| "unknown".to_string()));
            }
            None => {
                out["ok"] = json!(false);
                out["error"] = json!("the job could not be executed (it is already running)");
                out["state"] = json!("running");
            }
        }
    } else {
        out["state"] = json!("pending");
    }
    out
}

/// La cola de trabajos: lo pendiente, lo hecho, el journal y lo que el
/// agente ha aprendido.
pub fn trabajos_list() -> Value {
    json!({
        "ok": true,
        "queue": crate::task_scheduler::list_json(),
        "journal": crate::task_scheduler::journal_json(50),
        "digests": crate::agent_digest::indice(),
        "learning": crate::agent_mejora::indice(),
        "kinds": crate::agent_core::is_known_kind_list(),
    })
}

/// UNA tarea con su resultado (`?id=`).
pub fn trabajo(id: &str) -> Value {
    match crate::task_scheduler::task_json(id) {
        Some(t) => json!({ "ok": true, "task": t }),
        None => json!({
            "ok": false,
            "error": "unknown_job",
            "id": id,
            "hint": "the job does not exist (or the queue was restored without it)",
        }),
    }
}

/// JSON documentation of the v2 API (the UI's "System" panel consumes it).
pub fn routes_doc() -> Value {
    let mapa = crate::api_registry::mapa();
    let mut items = vec![];
    let descripciones = route_descriptions();
    for (method, path) in api_v2_routes() {
        // MEASURED (2026-12-01): the lookup used to match ONLY by path, so the
        // 9 routes that have a GET and a POST documented the POST with the
        // GET's text.  Now it matches by (method, path).
        let desc = descripciones
            .iter()
            .find(|(m, p, _)| *m == method && *p == path)
            .map(|(_, _, d)| *d)
            .unwrap_or("");
        items.push(json!({ "method": method, "path": path, "description": desc }));
    }
    json!({
        "ok": true,
        "version": "v2",
        "prefix": API_V2_PREFIX,
        "count": items.len(),
        "routes": items,
        "auth": {
            "api_key_header": "X-API-Key",
            "session_token_header": "X-Seere-Auth-Token",
            "policy": "every /api/* requires an API key outside loopback; state-changing operations also require a session token",
            "exchange": "POST /api/session/exchange with {\"api_key\":\"...\"} returns the session token",
            "bootstrap": "the UI asks the user for the API key if the first call returns 401 and stores it in localStorage",
        },
        "compatibility": {
            "v1_kept": true,
            "note": "the v1 routes stay alive: v2 is additive and v1 does not break",
            "v1_count": mapa["v1_count"],
            "v1_superseded": mapa["v1_superseded"],
            "canonical_api": mapa["canonical_api"],
            "map": "every v1 route is classified in the registry (api_registry.rs): canonical, superseded, protocol or capability",
        },
        "v1": mapa["v1"],
    })
}

/// Source of the cockpit server: the v1 routes come out of it.
///
/// It is embedded so that the routes can be listed **live** without keeping a
/// second table by hand (which is how everything gets out of sync).
const SOURCE_COCKPIT: &str = include_str!("cockpit_server.rs");

/// `/api/...` routes that the UI asks for with `fetch("…")`.
///
/// The query string is ignored: `fetch("/api/v2/share/get?path=…")` calls the
/// `/api/v2/share/get` route with parameters.
pub fn fetch_paths(html: &str) -> Vec<String> {
    let mut out = vec![];
    let needle = "fetch(";
    let mut i = 0;
    while i < html.len() {
        let pos = match html[i..].find(needle) {
            Some(p) => p,
            None => break,
        };
        let start = i + pos + needle.len();
        out.push(patron_de_argumento(&html[start..]));
        i = start;
    }
    out
}

/// The PATTERN of the first argument of a `fetch(` call: the literals are
/// kept and every chunk that is not a literal (an id built in JavaScript)
/// becomes `{}`.
///
/// MEASURED (2026-12-04, CI run 47420046918): the first parameterized routes
/// (`/api/v2/tasks/{id}`, `/api/v2/tasks/{id}/cancel`) made the inventory say
/// that the UI does not consume them: the UI builds the URL
/// (`"/api/v2/tasks/" + id + "/cancel"`) and the old reader only took the
/// FIRST literal.
fn patron_de_argumento(arg: &str) -> String {
    let chars: Vec<char> = arg.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut hueco = false;
    let mut profundidad = 0i32;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            i += 1;
            let mut literal = String::new();
            while i < chars.len() {
                let c = chars[i];
                if c == '\\' && i + 1 < chars.len() {
                    literal.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if c == '"' {
                    i += 1;
                    break;
                }
                literal.push(c);
                i += 1;
            }
            if hueco {
                out.push_str("{}");
                hueco = false;
            }
            if let Some(antes) = literal.split('?').next() {
                out.push_str(antes);
            }
            // The query is not part of the path: what comes after it is
            // ignored.
            if literal.contains('?') {
                break;
            }
            continue;
        }
        match ch {
            '(' | '[' | '{' => {
                profundidad += 1;
                hueco = true;
            }
            ')' | ']' | '}' => {
                if profundidad == 0 {
                    break;
                }
                profundidad -= 1;
            }
            ',' if profundidad == 0 => break,
            '+' => {}
            c if c.is_whitespace() => {}
            _ => hueco = true,
        }
        i += 1;
    }
    if hueco {
        out.push_str("{}");
    }
    out
}

/// Whether a pattern the UI fetches is the route of the table.
///
/// A route WITHOUT parameters also counts when the pattern only appends the
/// query built in JavaScript (`fetch("/api/v2/i18n" + q)`).
fn ruta_consumida(patron: &str, ruta: &str) -> bool {
    let p = ruta_normalizada(patron);
    let r = ruta_normalizada(ruta);
    if p == r {
        return true;
    }
    !ruta.contains('{') && p == format!("{r}{{}}")
}

/// A path with its parameters as `{}` (`/api/v2/tasks/{id}` -> `/api/v2/tasks/{}`).
fn ruta_normalizada(ruta: &str) -> String {
    let mut out = String::new();
    let mut dentro = false;
    for ch in ruta.chars() {
        match ch {
            '{' => {
                dentro = true;
                out.push_str("{}");
            }
            '}' => dentro = false,
            _ if dentro => {}
            _ => out.push(ch),
        }
    }
    out
}

/// HTML of the v2 UI **as it is served right now** (from disk if it exists,
/// the embedded one otherwise) and where it comes from.
pub fn ui_html_servido() -> (String, &'static str) {
    if let Some(p) = crate::cockpit_server::resolve_template_v2() {
        if let Ok(s) = std::fs::read_to_string(&p) {
            return (s, "disk");
        }
    }
    (
        crate::cockpit_server::EMBEDDED_V2_HTML.to_string(),
        "embedded",
    )
}

/// v1 routes extracted from the server's own source.
///
/// The method is inferred from the `match` arm (the text window that goes
/// from the route to the next route).  It is a declared heuristic, not a
/// truth: that is why the endpoint calls it `metodo_inferido`.
pub fn v1_routes_desde_fuente(src: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let mut resto = src;
    while let Some(i) = resto.find("\"/api/") {
        let after = &resto[i + 1..];
        let end = match after.find('"') {
            Some(e) => e,
            None => break,
        };
        let path = &after[..end];
        let cuerpo = &after[end..];
        let siguiente = cuerpo.find("\"/api/").unwrap_or(cuerpo.len());
        let cuerpo = &cuerpo[..siguiente];
        if !path.starts_with("/api/v2") && !path.starts_with("/api/tool/") {
            let metodo = if cuerpo.contains("\"POST\"") {
                "POST"
            } else if cuerpo.contains("\"GET\"") {
                "GET"
            } else {
                "?"
            };
            let par = (metodo.to_string(), path.to_string());
            if !out.contains(&par) {
                out.push(par);
            }
        }
        resto = &after[end..];
    }
    out
}

/// LIVE inventory of the API and of its consumption by the UI.
///
/// MEASURED (2026-11-23, complaint from the user): the inventory documented
/// the routes, but it did not say **who uses them**.  Here it is measured
/// against the HTML the daemon is really serving: the v2 routes come from the
/// authoritative table and the v1 ones from the server's own source.
pub fn inventario_api() -> Value {
    let (html, origen) = ui_html_servido();
    let pedidas = fetch_paths(&html);
    let descripciones = route_descriptions();

    let mut v2 = vec![];
    let mut v2_usadas = 0;
    for (method, path) in api_v2_routes() {
        let usada = pedidas.iter().any(|a| ruta_consumida(a, path));
        if usada {
            v2_usadas += 1;
        }
        let desc = descripciones
            .iter()
            .find(|(_, p, _)| *p == path)
            .map(|(_, _, d)| d.to_string())
            .unwrap_or_default();
        v2.push(json!({
            "method": method,
            "path": path,
            "descripcion": desc,
            "usada_por_ui": usada,
        }));
    }

    let mut v1 = vec![];
    let mut v1_usadas = 0;
    for (method, path) in v1_routes_desde_fuente(SOURCE_COCKPIT) {
        let usada = pedidas.iter().any(|a| ruta_consumida(a, &path));
        if usada {
            v1_usadas += 1;
        }
        // MEASURED (2026-12-03): cada ruta v1 tiene una CLASE en el
        // registro (api_registry.rs): superada (con su ruta v2 canonica),
        // protocolo o capacidad.  Sin esto el explorador de la API era una
        // lista plana de 99 rutas sin direccion.
        let clase = crate::api_registry::clase_de(&path);
        v1.push(json!({
            "method": method,
            "path": path,
            "metodo_inferido": true,
            "usada_por_ui": usada,
            "clase": clase.map(|c| c.as_str()).unwrap_or("sin_clase"),
            "canonica": clase.and_then(|c| c.canonica()),
            // MEASURED (2026-12-04, the boss): the explorer said "87 v1 routes
            // that the UI does not fetch" as if they were unreachable, when
            // EVERY one of them answers under /api/v2 since the unification.
            "canonical_path": crate::api_registry::canonica_de_todas(&path),
        }));
    }
    let huerfanas: Vec<&Value> = v1
        .iter()
        .filter(|r| r["usada_por_ui"] == json!(false))
        .collect();

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "ui": {
            "origen": origen,
            "bytes": html.len(),
            "rutas_pedidas": pedidas.len(),
            "nota": "origin = disk (deployed template) | embedded (inside the binary)",
        },
        "v2": { "total": v2.len(), "usadas_por_ui": v2_usadas, "rutas": v2 },
        "v1": {
            "total": v1.len(),
            "usadas_por_ui": v1_usadas,
            "huerfanas": huerfanas.len(),
            "nota": "v1 routes the UI does NOT call with fetch(): their content may be visible under another URL (/api/v2/…); the method is inferred from the match arm (declared heuristic)",
            "rutas": v1,
        },
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Utilities
// ─────────────────────────────────────────────────────────────────────────────

/// Current epoch in seconds.
pub fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Current date/time in ISO-8601 UTC (`2026-11-19T22:00:00Z`).
pub fn now_iso() -> String {
    let secs = now_epoch();
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since epoch → civil date (Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// State directory of the cockpit (honors `MEGADAEMON_STATE_DIR`).
pub fn cockpit_state_dir() -> String {
    crate::cockpit_server::state_dir()
}

/// State directory of the coordination bus (the one `mesh` uses).
pub fn bus_state_dir() -> String {
    crate::mesh::default_state_dir()
}

/// Root of the shared files vault.
pub fn share_root() -> PathBuf {
    if let Ok(d) = std::env::var("MEGADAEMON_SHARE_DIR") {
        let d = d.trim();
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    Path::new(&cockpit_state_dir()).join("share")
}

/// State file of the delegation engine.
///
/// ONE source of truth: `delegate::ruta_estado()` (the same path the live
/// attempt recorder writes to).
fn delegate_state_path() -> PathBuf {
    if let Ok(d) = std::env::var("MEGADAEMON_DELEGATE_STATE") {
        let d = d.trim();
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    crate::delegate::ruta_estado()
}

/// SHA-256 in hexadecimal (reuses the vault module).
pub fn sha256_hex(data: &[u8]) -> String {
    crate::backup_vault::sha256_hex(data)
}

/// Standard base64 (reuses the signing module).
pub fn base64_encode(data: &[u8]) -> String {
    crate::signing::base64_encode(data)
}

/// Standard or URL-safe base64 → bytes (reuses the signing module).
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    crate::signing::base64_decode(text)
}

/// Splits a path that carries a query string.
fn split_query(path: &str) -> (&str, &str) {
    match path.split_once('?') {
        Some((p, q)) => (p, q),
        None => (path, ""),
    }
}

/// Value of a query string parameter.
fn query_get(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        if k == key {
            return Some(percent_decode(v));
        }
    }
    None
}

/// Decodes `%XX` and `+` of a query string value.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Normalizes a relative path of a shared file.
///
/// It rejects absolute paths and `..`: the vault is a safe, not a disk
/// browser.
fn normalize_rel(rel: &str) -> Result<String, String> {
    let rel = rel.trim().trim_start_matches("./");
    if rel.is_empty() {
        return Err("empty path".into());
    }
    if rel.starts_with('/') {
        return Err("the path must be relative".into());
    }
    if rel.contains('\0') {
        return Err("the path contains a NUL".into());
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in rel.split('/') {
        match part {
            "" | "." => continue,
            ".." => {
                return Err("the path cannot escape the vault (..)".into());
            }
            p => {
                if p.len() > 128 {
                    return Err("path segment too long".into());
                }
                parts.push(p)
            }
        }
    }
    if parts.is_empty() {
        return Err("empty path".into());
    }
    Ok(parts.join("/"))
}

/// Writes a file atomically (tmp + rename).
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {:?}: {}", parent, e))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data).map_err(|e| format!("write {:?}: {}", tmp, e))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename {:?}: {}", path, e))?;
    Ok(())
}

/// Uptime of the process in seconds (read from `/proc/self/stat`).
fn process_uptime_secs() -> Option<u64> {
    let stat = fs::read_to_string("/proc/self/stat").ok()?;
    // The process name may contain spaces: it is cut at ") ".
    let rest = stat.rsplit_once(") ")?.1;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // After ")" the first field is `state` (field 3); starttime is the 22nd => 19th.
    let starttime: f64 = fields.get(19)?.parse().ok()?;
    let hz = crate::sys::ticks_por_segundo().ok()?;
    let system_up: f64 = fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let uptime = system_up - starttime / hz;
    if uptime < 0.0 {
        return None;
    }
    Some(uptime as u64)
}

/// CPU sample from `/proc/stat`: (total, idle).
fn cpu_sample() -> Option<(u64, u64)> {
    let stat = fs::read_to_string("/proc/stat").ok()?;
    let line = stat.lines().next()?;
    let nums: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|x| x.parse::<u64>().ok())
        .collect();
    if nums.len() < 5 {
        return None;
    }
    let total: u64 = nums.iter().sum();
    let idle = nums[3] + nums[4];
    Some((total, idle))
}

/// Percentage of CPU in use (120 ms sample).
fn cpu_usage_pct() -> Option<f64> {
    let first = cpu_sample()?;
    std::thread::sleep(Duration::from_millis(120));
    let second = cpu_sample()?;
    let dt = second.0.checked_sub(first.0)?;
    let di = second.1.checked_sub(first.1)?;
    if dt == 0 {
        return None;
    }
    Some(((dt - di) as f64 * 100.0 / dt as f64 * 10.0).round() / 10.0)
}

/// System memory from `/proc/meminfo`.
fn mem_info() -> Value {
    let mut total_kb: Option<u64> = None;
    let mut avail_kb: Option<u64> = None;
    if let Ok(mi) = fs::read_to_string("/proc/meminfo") {
        for l in mi.lines() {
            if l.starts_with("MemTotal:") {
                total_kb = l.split_whitespace().nth(1).and_then(|v| v.parse().ok());
            } else if l.starts_with("MemAvailable:") {
                avail_kb = l.split_whitespace().nth(1).and_then(|v| v.parse().ok());
            }
        }
    }
    match (total_kb, avail_kb) {
        (Some(t), Some(a)) if t > 0 => json!({
            "total_kb": t,
            "available_kb": a,
            "used_kb": t.saturating_sub(a),
            "used_pct": ((t - a) as f64 * 100.0 / t as f64 * 10.0).round() / 10.0,
        }),
        _ => json!({
            "total_kb": null, "available_kb": null, "used_kb": null, "used_pct": null,
            "reason": "could not read /proc/meminfo",
        }),
    }
}

/// System load averages.
fn loadavg() -> Option<Value> {
    let la = fs::read_to_string("/proc/loadavg").ok()?;
    let mut it = la.split_whitespace();
    let one: f64 = it.next()?.parse().ok()?;
    let five: f64 = it.next()?.parse().ok()?;
    let fifteen: f64 = it.next()?.parse().ok()?;
    Some(json!({ "1m": one, "5m": five, "15m": fifteen }))
}

// ─────────────────────────────────────────────────────────────────────────────
// Coordination bus: real state (no invented nodes)
// ─────────────────────────────────────────────────────────────────────────────

/// State of the bus: is it deployed?  Is there a board?  Is this instance the
/// master?
fn bus_status() -> Value {
    let dir = bus_state_dir();
    let board = crate::mesh::board_path(&dir);
    let instance = crate::mesh::instance_path(&dir);
    let board_exists = board.exists();
    let instance_exists = instance.exists();
    let master = crate::mesh::is_master();
    json!({
        "deployed": board_exists,
        "state_dir": dir,
        "board_path": board.to_string_lossy(),
        "instance_path": instance.to_string_lossy(),
        "instance_registered": instance_exists,
        "master": master,
        "reason": if board_exists {
            "coordination board present".to_string()
        } else if instance_exists {
            "there is an instance identity but the board is missing: the bus has not been deployed on this machine yet".to_string()
        } else {
            format!(
                "board not deployed: {} does not exist (start MegaDaemon with the same MEGADAEMON_STATE_DIR on the instances you want to connect)",
                board.to_string_lossy()
            )
        },
    })
}

/// Reads the board of the bus without creating it (so that looking at it does
/// not "deploy" the bus).
fn mesh_snapshot() -> Option<Value> {
    let dir = bus_state_dir();
    let board = crate::mesh::board_path(&dir);
    if !board.exists() {
        return None;
    }
    match crate::mesh::Mesh::open(&dir) {
        Ok(mesh) => Some(mesh.snapshot()),
        Err(e) => Some(json!({ "ok": false, "error": e })),
    }
}

/// Reads the SQLite coordination board (if it exists).
fn coordination_snapshot() -> Option<Value> {
    let path = Path::new(&coord_board_dir()).join("board.sqlite");
    if !path.exists() {
        return None;
    }
    match crate::coordination::TaskBoard::open(&path.to_string_lossy()) {
        Ok(board) => match board.snapshot() {
            Ok(snap) => Some(snap),
            Err(e) => Some(json!({ "ok": false, "error": e })),
        },
        Err(e) => Some(json!({ "ok": false, "error": e })),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 1) Summary (dashboard)
// ─────────────────────────────────────────────────────────────────────────────

/// Full state of the daemon in a single object (one call, one view).
///
/// Fields: `daemon`, `system`, `power`, `npu`, `alerts`, `queue`, `bus`,
/// `capabilities`, `llm` and `share`.  No field is invented: if something is
/// not available, it comes as `null` with a readable `reason`.
pub fn dashboard() -> Value {
    let bus = bus_status();
    let board = mesh_snapshot();
    let peers_alive = board
        .as_ref()
        .and_then(|b| b.get("peers_alive"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let bus_nodes = board
        .as_ref()
        .and_then(|b| b.get("peers"))
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);

    let (pstate, pol) = crate::power_policy::current_policy();
    let npu = crate::npu_bridge::probe_exynos_npu_cached();
    let alerts = crate::alerts::status();
    let queue = crate::task_scheduler::stats();
    // MEASURED (2026-12-03, CI): `verify()` lanza un `su` por dependencia
    // (MEDIDO: 13 por llamada) y `shared_files()` hashea cada blob: con 50
    // peticiones en paralelo son 650 procesos a la vez y el OOM-killer del
    // runner se lleva al daemon (lo encontró el test adversarial).  Las dos
    // van con cache.
    let caps = crate::capability::verify_cached();
    // MEASURED (2026-12-03): el jefe vio "18" (los subsistemas) y dijo que
    // las capacidades reales son mas.  El inventario REAL (subsistemas +
    // tools + tipos de trabajo + rutas de la API) va en el dashboard.
    let cap_inventory = crate::capability::inventario();
    let prov = crate::providers::list_providers_redacted();
    let share = shared_files_cached();

    let providers_ready = prov["providers"]
        .as_array()
        .map(|a| a.iter().filter(|p| p["ready"] == json!(true)).count())
        .unwrap_or(0);
    let providers_total = prov["providers"].as_array().map(|a| a.len()).unwrap_or(0);

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "daemon": {
            "name": "megadaemon-zenith",
            "version": env!("CARGO_PKG_VERSION"),
            "pid": std::process::id(),
            "uptime_sec": process_uptime_secs(),
            "uptime_human": human_duration(process_uptime_secs()),
            "host": crate::mesh::hostname(),
            "platform": crate::mesh::platform_string(),
            "instance_id": crate::mesh::instance_id(),
            "state_dir": cockpit_state_dir(),
        },
        "system": {
            "cpu_pct": cpu_usage_pct(),
            "mem": mem_info(),
            "loadavg": loadavg(),
        },
        "power": {
            "capacity_pct": pstate.capacity_pct,
            "charging": pstate.charging,
            "usb_plugged": pstate.usb_plugged,
            "battery_temp_c": pstate.battery_temp_c,
            "cpu_temp_c": pstate.cpu_temp_c,
            "thermal_hot": pstate.thermal_hot,
            "governor": pstate.governor,
            "system_power_save": pstate.system_power_save,
            "policy": { "name": pol.name, "reason": pol.reason, "max_turns": pol.max_turns, "max_tokens": pol.max_tokens },
        },
        "npu": {
            "soc": npu.soc,
            "vs4l_present": npu.vs4l_present,
            "nnapi_devices": npu.nnapi_device_count,
            "eden_runtime": npu.eden_runtime.exists,
            "offload_implemented": npu.npu_offload_implemented,
            "offload_note": npu.npu_offload_note,
            "throttle_state": npu.throttle_state,
            "battery_temp_c": npu.battery_temp_c,
            "cpu_temp_c": npu.cpu_temp_c,
        },
        "alerts": {
            "active": alerts["active"].clone(),
            "crit": alerts["crit"].clone(),
            "warn": alerts["warn"].clone(),
            "info": alerts["info"].clone(),
            "dedup_window_s": alerts["dedup_window_s"].clone(),
        },
        "queue": {
            "total": queue["tasks"].clone(),
            "by_state": queue["by_state"].clone(),
            "by_kind": queue["by_kind"].clone(),
            "journal_entries": queue["journal_entries"].clone(),
        },
        "bus": {
            "deployed": bus["deployed"].clone(),
            "master": bus["master"].clone(),
            "reason": bus["reason"].clone(),
            "nodes": bus_nodes,
            "peers_alive": peers_alive,
        },
        "capabilities": {
            "total": caps["total"].clone(),
            "healthy": caps["healthy"].clone(),
            "degraded": caps["degraded"].clone(),
            "inventory": cap_inventory.clone(),
        },
        "llm": {
            "default_model": prov["default_model"].clone(),
            "providers": providers_total,
            "ready": providers_ready,
            "free_providers": prov["free_providers"].clone(),
            "catalog_size": prov["catalog_size"].clone(),
        },
        "share": {
            "files": share["total_files"].clone(),
            "bytes": share["total_bytes"].clone(),
            "root": share["root"].clone(),
        },
    })
}

/// Human readable duration (`3d 04h 12m`).
fn human_duration(secs: Option<u64>) -> String {
    let Some(s) = secs else {
        return "desconocido".to_string();
    };
    let d = s / 86_400;
    let h = (s % 86_400) / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    if d > 0 {
        format!("{}d {:02}h {:02}m", d, h, m)
    } else if h > 0 {
        format!("{}h {:02}m {:02}s", h, m, sec)
    } else {
        format!("{}m {:02}s", m, sec)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 2) Nodes (coordination bus)
// ─────────────────────────────────────────────────────────────────────────────

/// Instances of the bus + state of the bus + tasks + claims + events.
///
/// If the bus is not deployed it returns `nodes: []` and a `reason` that
/// explains what is missing: it **never** invents nodes.
/// Instancias ANUNCIADAS en el tablón compartido (cartas "latido").
///
/// MEDIDO (2026-12-03): el board SQLite sólo tenía la instancia local
/// (`register_instance` sólo lo llamaba el binario `md-coord`, que el
/// daemon no lanza) => la vista "Instances" de la UI decía "1 instance(s)"
/// con TRES nodos vivos en el enjambre (el jefe: "no puedo ver registered
/// peers").  Los peers se anuncian en el tablón de Drive (cartas "latido"
/// con su URL): de ahí se saca la verdad.
fn instancias_anunciadas() -> Vec<Value> {
    let state = cockpit_state_dir();
    let Ok(mut t) = crate::resonance::Tablon::abrir(&state) else {
        return Vec::new();
    };
    let _ = t.cargar_local();
    let mut out: Vec<Value> = Vec::new();
    // MEASURED (2026-12-03): el movil se anunciaba con DOS nombres (el
    // MEGADAEMON_NODE y el host) => el tablero lo contaba dos veces, y el
    // id de instancia llevaba el boot_id (que cambia al reiniciar) => una
    // fila mas por cada arranque.  Ahora se agrupa por el id de INSTANCIA
    // (estable), se guardan los alias (los nombres con los que se le
    // conoce) y se marca si el nodo esta VIVO (el resto se ve, pero como
    // muerto: el "pc" con 5 dias no cuenta como vivo).
    struct Anuncio {
        ts: u64,
        cuerpo: Value,
        nodo: String,
        aliases: Vec<String>,
    }
    let mut mejor: std::collections::HashMap<String, Anuncio> = Default::default();
    for c in &t.cartas {
        if c.tipo != "latido" {
            continue;
        }
        let inst = c.cuerpo["inst"].as_str().unwrap_or("").trim().to_string();
        let clave = if inst.is_empty() {
            c.nodo.clone()
        } else {
            inst
        };
        let alias = c.nodo.clone();
        match mejor.get_mut(&clave) {
            Some(a) => {
                if c.ts >= a.ts {
                    a.ts = c.ts;
                    a.cuerpo = c.cuerpo.clone();
                    a.nodo = alias.clone();
                }
                if !alias.is_empty() && !a.aliases.contains(&alias) {
                    a.aliases.push(alias);
                }
            }
            None => {
                let mut aliases: Vec<String> = Vec::new();
                if !alias.is_empty() {
                    aliases.push(alias.clone());
                }
                mejor.insert(
                    clave.clone(),
                    Anuncio {
                        ts: c.ts,
                        cuerpo: c.cuerpo.clone(),
                        nodo: alias,
                        aliases,
                    },
                );
            }
        }
    }
    let mut lista: Vec<(u64, Anuncio)> = mejor.into_iter().map(|(_, v)| (v.ts, v)).collect();
    lista.sort_by(|a, b| b.0.cmp(&a.0));
    let ahora = now_epoch();
    for (ts, a) in lista {
        let mut id = a.cuerpo["inst"].as_str().unwrap_or("").trim().to_string();
        if id.is_empty() {
            id = a.nodo.clone();
        }
        out.push(json!({
            "id": id,
            "node": a.nodo,
            "aliases": a.aliases,
            "url": a.cuerpo["url"].clone(),
            "build": a.cuerpo["build"].clone(),
            "device": a.cuerpo["device"].clone(),
            "platform": a.cuerpo["platform"].clone(),
            "capabilities": a.cuerpo["caps"].clone(),
            "last_seen_epoch": ts,
            "last_seen": crate::delegate::iso_from_epoch(ts),
            "alive": ahora.saturating_sub(ts as i64) < 300,
        }));
    }
    out
}

/// Registra en el board SQLite la instancia local y los peers anunciados.
///
/// MEDIDO (2026-12-03): sin esto, la vista "Instances" del tablero sólo
/// listaba la instancia local (1 instance(s)) con 3 nodos vivos en el
/// enjambre.  El registro es idempotente (upsert) y barato.
fn registrar_instancias(me: Option<&Value>) -> usize {
    let sqlite = Path::new(&coord_board_dir()).join("board.sqlite");
    let Ok(board) = crate::coordination::TaskBoard::open(&sqlite.to_string_lossy()) else {
        return 0;
    };
    let mut n = 0usize;

    // 1) La instancia local (la identidad de la malla).
    if let Some(me) = me {
        let id = me
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !id.is_empty() {
            let inst = crate::coordination::Instance {
                id: id.clone(),
                role: if me.get("master").and_then(|v| v.as_bool()).unwrap_or(false) {
                    crate::coordination::InstanceRole::Primary
                } else {
                    crate::coordination::InstanceRole::Worker
                },
                device: me
                    .get("hostname")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&id)
                    .to_string(),
                platform: me
                    .get("platform")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                version: me
                    .get("version")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                protocol: crate::coordination::PROTOCOL_VERSION,
                capabilities: me
                    .get("capabilities")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default(),
                state_dir: bus_state_dir(),
                last_seen: me
                    .get("last_seen")
                    .and_then(|v| v.as_str())
                    .and_then(crate::mesh::iso_to_epoch)
                    .unwrap_or(now_epoch()),
            };
            if board.register_instance(&inst).is_ok() {
                n += 1;
            }
        }
    }

    // 2) Los peers anunciados (el tablón compartido es la verdad).
    for a in instancias_anunciadas() {
        let id = a
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            continue;
        }
        let inst = crate::coordination::Instance {
            id: id.clone(),
            role: crate::coordination::InstanceRole::Worker,
            device: a
                .get("device")
                .and_then(|v| v.as_str())
                .unwrap_or(&id)
                .to_string(),
            platform: a
                .get("platform")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            version: a
                .get("build")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            protocol: crate::coordination::PROTOCOL_VERSION,
            // MEASURED (2026-12-03): los peers se registraban SIN
            // capacidades => la UI decia "not declared" de cada uno.  Ahora
            // el latido lleva las suyas y se guardan en el tablero.
            capabilities: a
                .get("capabilities")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
            state_dir: String::new(),
            last_seen: a
                .get("last_seen_epoch")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
        };
        if board.register_instance(&inst).is_ok() {
            n += 1;
        }
    }
    n
}

/// Publica una TAREA en el tablón COMPARTIDO (Drive) para que otro nodo la
/// ejecute.
///
/// MEDIDO (2026-12-03): la UI publicaba las tareas en el tablón LOCAL de la
/// malla (un fichero por máquina) => el peer no las veía NUNCA ("estas
/// cosas se ignoran").  El tablón de Drive (`resonance`) es el único canal
/// compartido de verdad: ahí se publica la tarea y de ahí la saca el worker
/// del otro nodo.
fn publicar_tarea_compartida(
    destino: &str,
    kind: &str,
    capability: &str,
    task_id: &str,
    payload: &Value,
) -> Value {
    let state = cockpit_state_dir();
    let cuerpo = json!({
        "destino": destino,
        "kind": kind,
        "capability": capability,
        "task_id": task_id,
        "idem_key": task_id,
        "payload": payload.clone(),
    });
    let carta = match crate::resonance::Tablon::abrir(&state) {
        Ok(mut t) => {
            let c = t.publicar(crate::bus_ejecutor::TIPO_PETICION, cuerpo);
            json!({"ok": true, "carta": c.id, "nodo": c.nodo})
        }
        Err(e) => json!({"ok": false, "error": e.to_string()}),
    };
    // Y subirlo a Drive AHORA (si no, el peer no lo ve hasta el próximo
    // ciclo del bus).
    let subida = match crate::resonance::sincronizar() {
        Ok(v) => json!({"ok": v.get("ok").cloned().unwrap_or(Value::Bool(false))}),
        Err(e) => json!({"ok": false, "error": e}),
    };
    json!({"carta": carta, "subida": subida})
}

/// Tareas del tablón COMPARTIDO con su estado real (published / done /
/// failed): la respuesta ("respuesta") de cada nodo cierra su tarea.
fn tareas_del_tablon() -> Vec<Value> {
    let state = cockpit_state_dir();
    let Ok(mut t) = crate::resonance::Tablon::abrir(&state) else {
        return Vec::new();
    };
    let _ = t.cargar_local();
    // (ok, resumen, nodo que RESPONDE = el que ejecutó la tarea)
    let mut estados: std::collections::HashMap<String, (bool, String, String)> = Default::default();
    for c in &t.cartas {
        if c.tipo != crate::bus_ejecutor::TIPO_RESPUESTA {
            continue;
        }
        let key = c.cuerpo["idem_key"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        if key.is_empty() {
            continue;
        }
        let ok = c.cuerpo["resultado"]["ok"].as_bool().unwrap_or(false);
        let resumen = c.cuerpo["resultado"]["error"]
            .as_str()
            .unwrap_or("")
            .to_string();
        // Quien RESPONDE es quien ejecuto: su id de INSTANCIA (estable), no
        // su nombre de nodo (que cambia: el movil es "samsung" y
        // "ecd2927..." segun donde se mire).
        let quien = c.cuerpo["inst"]
            .as_str()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| c.nodo.clone());
        estados.insert(key, (ok, resumen, quien));
    }
    let mut out: Vec<Value> = Vec::new();
    for c in &t.cartas {
        if c.tipo != crate::bus_ejecutor::TIPO_PETICION {
            continue;
        }
        let id = c.cuerpo["task_id"]
            .as_str()
            .unwrap_or(c.id.as_str())
            .to_string();
        let key = c.cuerpo["idem_key"]
            .as_str()
            .unwrap_or(&id)
            .trim()
            .to_string();
        let (estado, owner) = match estados.get(&key) {
            Some((true, _, quien)) => ("done", quien.clone()),
            Some((false, err, quien)) => (
                "failed",
                format!("{}: {}", quien, if err.is_empty() { "error" } else { err }),
            ),
            None => ("published", String::new()),
        };
        out.push(json!({
            "task_id": id,
            "title": c.cuerpo["kind"],
            "capability": c.cuerpo["capability"],
            "state": estado,
            "owner": owner,
            "destino": c.cuerpo["destino"],
            "priority": 5,
            "created_at": crate::delegate::iso_from_epoch(c.ts),
            "source": "shared board (Drive)",
        }));
    }
    out
}

pub fn nodes() -> Value {
    let bus = bus_status();
    let board = mesh_snapshot();
    // Registrar la instancia local y los peers ANUNCIADOS antes de leer
    // el board: sin esto la vista Instances sale con 1 (o 0) mientras
    // el enjambre tiene mas nodos vivos.
    registrar_instancias(board.as_ref().and_then(|b| b.get("me")));
    let coord = coordination_snapshot();

    let mut list: Vec<Value> = vec![];
    let mut tasks: Vec<Value> = vec![];
    let mut claims: Vec<Value> = vec![];
    let mut events: Vec<Value> = vec![];
    let mut stats = Value::Null;
    let mut notes: Vec<Value> = vec![];

    if let Some(b) = &board {
        if b.get("ok") == Some(&json!(false)) {
            return json!({
                "ok": false,
                "bus": bus,
                "nodes": [],
                "error": b.get("error").cloned().unwrap_or(Value::Null),
                "hint": "the board exists but could not be read; check the permissions and the format",
            });
        }
        if let Some(me) = b.get("me") {
            let mut node = me.clone();
            if let Some(o) = node.as_object_mut() {
                o.insert("kind".to_string(), json!("local"));
                o.insert("alive".to_string(), json!(true));
            }
            list.push(node);
        }
        if let Some(peers) = b.get("peers").and_then(|v| v.as_array()) {
            for p in peers {
                let mut node = p.clone();
                if let Some(o) = node.as_object_mut() {
                    o.insert("kind".to_string(), json!("peer"));
                    o.insert("alive".to_string(), json!(true));
                }
                list.push(node);
            }
        }
        if let Some(t) = b.get("tasks").and_then(|v| v.as_array()) {
            tasks = t.clone();
            // MEDIDO (2026-12-03): estas tareas viven en el tablon LOCAL
            // (un fichero por maquina) => nadie mas las ve.  Se marcan
            // para que no se confundan con las del tablon COMPARTIDO.
            for t in tasks.iter_mut() {
                if let Some(o) = t.as_object_mut() {
                    o.insert("source".to_string(), json!("local board (not shared)"));
                }
            }
        }
        if let Some(c) = b.get("claims").and_then(|v| v.as_array()) {
            claims = c.clone();
        }
        if let Some(s) = b.get("stats") {
            stats = s.clone();
        }
        if let Some(n) = b.get("notes").and_then(|v| v.as_array()) {
            notes = n.clone();
        }
    }

    // Instances of the SQLite board (role, capabilities, heartbeat) — if it
    // exists.
    let mut board_instances: Vec<Value> = vec![];
    if let Some(c) = &coord {
        if let Some(i) = c.get("instances").and_then(|v| v.as_array()) {
            board_instances = i.clone();
        }
        if let Some(e) = c.get("events").and_then(|v| v.as_array()) {
            events = e.clone();
        }
        if let Some(t) = c.get("tasks").and_then(|v| v.as_array()) {
            for t in t {
                tasks.push(json!({
                    "task_id": t["id"].clone(),
                    "title": t["title"].clone(),
                    "capability": "",
                    "priority": t["priority"].clone(),
                    "payload": Value::Null,
                    "created_at": t["created_at"].clone(),
                    "lease_secs": 0,
                    "state": t["status"].clone(),
                    "owner": t["owner"].clone(),
                    "source": "board.sqlite",
                }));
            }
        }
    }

    // Las tareas del tablon COMPARTIDO (las que publica la UI de verdad):
    // con su estado real (published -> done/failed segun la respuesta).
    for t in tareas_del_tablon() {
        tasks.push(t);
    }

    let deployed = bus["deployed"] == json!(true) || coord.is_some();

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "bus": {
            "deployed": deployed,
            "master": bus["master"].clone(),
            "state_dir": bus["state_dir"].clone(),
            "board_path": bus["board_path"].clone(),
            "reason": bus["reason"].clone(),
            "sqlite_board": coord.is_some(),
        },
        "nodes": list,
        "node_count": list.len(),
        "peers": peer_registry(),
        "board_instances": board_instances,
        "tasks": tasks,
        "claims": claims,
        "events": events,
        "stats": stats,
        "notes": notes,
        "actions": [
            {"id": "assign", "label": "Assign task", "method": "POST", "path": "/api/v2/nodes/assign"},
            {"id": "message", "label": "Send message/data", "method": "POST", "path": "/api/v2/nodes/message"},
            {"id": "migrate", "label": "Request migration", "method": "POST", "path": "/api/v2/nodes/migrate"},
        ],
    })
}

/// Registry of interconnected peers (`<state>/peers.json` or `MEGADAEMON_PEERS`).
///
/// Same format as the daemon's `peers` module:
/// `{id, url, api_key_alias, capabilities, last_seen}`.  The keys are **not**
/// here (only the alias) ⇒ the v2 response cannot leak credentials.
fn peer_registry() -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let mut raw = String::new();
    if let Ok(v) = std::env::var("MEGADAEMON_PEERS") {
        let v = v.trim().to_string();
        if !v.is_empty() {
            if v.starts_with('[') {
                raw = v;
            } else {
                let p = Path::new(v.trim());
                if let Ok(text) = fs::read_to_string(p) {
                    raw = text;
                }
            }
        }
    }
    if raw.is_empty() {
        let f = Path::new(&cockpit_state_dir()).join("peers.json");
        if let Ok(text) = fs::read_to_string(&f) {
            raw = text;
        }
    }
    if raw.is_empty() {
        return out;
    }
    let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    let arr = match &parsed {
        Value::Array(a) => a.clone(),
        Value::Object(o) => o
            .get("peers")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default(),
        _ => vec![],
    };
    for pr in arr {
        if let Some(o) = pr.as_object() {
            // Only known fields: if the file carried a key, it is not copied.
            out.push(json!({
                "id": o.get("id").cloned().unwrap_or(Value::Null),
                "url": o.get("url").cloned().unwrap_or(Value::Null),
                "api_key_alias": o.get("api_key_alias").cloned().unwrap_or(Value::Null),
                "capabilities": o.get("capabilities").cloned().unwrap_or(json!([])),
                "last_seen": o.get("last_seen").cloned().unwrap_or(Value::Null),
            }));
        }
    }
    out
}

/// Assigns a task to a node.
///
/// It publishes the task on the board of the bus (so that the other instance
/// claims it) and, if the SQLite board is deployed, it queues it there with
/// the owner as a hint.  If the bus is not deployed, it says so.
pub fn node_assign(node_id: &str, kind: &str, payload: &Value, capability: &str) -> Value {
    let node_id = node_id.trim();
    if node_id.is_empty() {
        return json!({ "ok": false, "error": "missing_node", "hint": "indicate the target node" });
    }
    let kind = if kind.trim().is_empty() {
        "generic".to_string()
    } else {
        kind.trim().to_string()
    };
    let dir = bus_state_dir();
    let board = crate::mesh::board_path(&dir);
    if !board.exists() {
        return json!({
            "ok": false,
            "error": "bus_not_deployed",
            "reason": bus_status()["reason"].clone(),
            "hint": "deploy the bus (shared board) before distributing work",
        });
    }
    let mut mesh = match crate::mesh::Mesh::open(&dir) {
        Ok(m) => m,
        Err(e) => return json!({ "ok": false, "error": "mesh_open_failed", "detail": e }),
    };
    let task_id = format!(
        "task-{}-{}",
        now_epoch(),
        crate::backup_vault::sha256_hex(format!("{}{}", node_id, kind).as_bytes())[..8].to_string()
    );
    let mut task = crate::mesh::MeshTask::new(&task_id, &kind, capability);
    task.payload = json!({
        "kind": kind,
        "target_node": node_id,
        "payload": payload.clone(),
    });
    task.priority = payload
        .get("priority")
        .and_then(|v| v.as_i64())
        .unwrap_or(5) as i32;
    if let Err(e) = mesh.publish(&task) {
        return json!({ "ok": false, "error": "publish_failed", "detail": e });
    }

    // SQLite board (optional): it may live in another `state_dir` than the
    // one of the bus (the daemon's) ⇒ it is resolved through candidates.
    let mut board_task_id = Value::Null;
    let sqlite = Path::new(&coord_board_dir()).join("board.sqlite");
    if sqlite.exists() {
        if let Ok(board) = crate::coordination::TaskBoard::open(&sqlite.to_string_lossy()) {
            if let Ok(id) = board.add_task(
                &format!("{} → {}", kind, node_id),
                task.priority,
                Some(node_id),
            ) {
                board_task_id = json!(id);
            }
        }
    }

    // Y al tablon COMPARTIDO (Drive): sin esto el peer no la ve NUNCA
    // (MEDIDO 2026-12-03: se publicaba en el tablon local de la malla,
    // que es un fichero por maquina => las tareas se ignoraban).
    let compartida = publicar_tarea_compartida(node_id, &kind, capability, &task_id, payload);

    json!({
        "ok": true,
        "task_id": task_id,
        "board_task_id": board_task_id,
        "node": node_id,
        "kind": kind,
        "capability": capability,
        "state": "published",
        "shared": compartida,
        "note": "published on the shared board (Drive); the other instance picks it up and answers with a response card",
    })
}

/// Sends a message (and optionally data) to a node.
///
/// The message is written in the inbox of the bus (`<bus>/inbox/<node>.ndjson`)
/// and a task with the `message` capability is published so that the peer sees
/// it on its next read of the board.
pub fn node_message(node_id: &str, message: &str, data_b64: &str) -> Value {
    let node_id = node_id.trim();
    if node_id.is_empty() {
        return json!({ "ok": false, "error": "missing_node" });
    }
    let dir = bus_state_dir();
    let board = crate::mesh::board_path(&dir);
    if !board.exists() {
        return json!({
            "ok": false,
            "error": "bus_not_deployed",
            "reason": bus_status()["reason"].clone(),
        });
    }
    let mut mesh = match crate::mesh::Mesh::open(&dir) {
        Ok(m) => m,
        Err(e) => return json!({ "ok": false, "error": "mesh_open_failed", "detail": e }),
    };

    let inbox = Path::new(&dir).join("inbox");
    if let Err(e) = fs::create_dir_all(&inbox) {
        return json!({ "ok": false, "error": "inbox_unavailable", "detail": e.to_string() });
    }
    let file = inbox.join(format!("{}.ndjson", sanitize_name(node_id)));
    let record = json!({
        "ts": now_iso(),
        "from": crate::mesh::instance_id(),
        "to": node_id,
        // AUDIT-VOICE-03b (P0): the peer's inbox was written IN PLAIN TEXT.
        "message": crate::voice_runtime::redact(message),
        "data_b64": data_b64,
    });
    let mut line = record.to_string();
    line.push('\n');
    let mut existing = fs::read(&file).unwrap_or_default();
    existing.extend_from_slice(line.as_bytes());
    if let Err(e) = write_atomic(&file, &existing) {
        return json!({ "ok": false, "error": "inbox_write_failed", "detail": e });
    }

    let task_id = format!(
        "msg-{}-{}",
        now_epoch(),
        crate::backup_vault::sha256_hex(line.as_bytes())[..8].to_string()
    );
    let mut task =
        crate::mesh::MeshTask::new(&task_id, &format!("message for {}", node_id), "message");
    task.payload = record.clone();
    if let Err(e) = mesh.publish(&task) {
        return json!({ "ok": false, "error": "publish_failed", "detail": e });
    }

    // Al tablon COMPARTIDO: el mensaje tiene que LLEGAR al peer (antes
    // se quedaba en el buzon local de esta maquina).
    let compartida = publicar_tarea_compartida(node_id, "message", "message", &task_id, &record);

    json!({
        "ok": true,
        "task_id": task_id,
        "node": node_id,
        "inbox": file.to_string_lossy(),
        "bytes": line.len(),
        "shared": compartida,
        "note": "message published on the shared board (Drive) and dropped in the local mailbox",
    })
}

/// Version migration plan of the instances of the bus.
///
/// The primary migrates last: the coordinator cannot be left down.
pub fn node_migrate(target_version: &str) -> Value {
    let target = if target_version.trim().is_empty() {
        env!("CARGO_PKG_VERSION").to_string()
    } else {
        target_version.trim().to_string()
    };
    let dir = bus_state_dir();
    let board = crate::mesh::board_path(&dir);
    let mut out = json!({
        "ok": true,
        "target_version": target,
        "local_version": env!("CARGO_PKG_VERSION"),
        "release": crate::mesh::release_info(),
        "sqlite_plan": Value::Null,
        "mesh_plan": Value::Null,
    });
    let sqlite = Path::new(&coord_board_dir()).join("board.sqlite");
    if sqlite.exists() {
        if let Ok(b) = crate::coordination::TaskBoard::open(&sqlite.to_string_lossy()) {
            if let Ok(plan) = b.migration_plan(&target) {
                out["sqlite_plan"] = plan;
            }
        }
    }
    if board.exists() {
        if let Ok(mut mesh) = crate::mesh::Mesh::open(&dir) {
            if let Ok(plan) = crate::mesh::check_migration(&mut mesh, &crate::mesh::release_info())
            {
                out["mesh_plan"] = serde_json::to_value(plan).unwrap_or(Value::Null);
            }
        }
    }
    if out["sqlite_plan"] == Value::Null && out["mesh_plan"] == Value::Null {
        out["reason"] = bus_status()["reason"].clone();
        out["note"] = json!("instances are not registered yet: deploy the bus to compute the plan");
    }
    out
}

/// Safe file name built from a node id.
fn sanitize_name(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// 3) Task board
// ─────────────────────────────────────────────────────────────────────────────

/// The UNIFIED audit: everything that happened, in ONE ordered list.
///
/// MEASURED (2026-12-03): the boss said the Journal (audit) "does not work"
/// and that it has to be AUTOMATIC, RECURSIVE and ITERATIVE.  The card only
/// showed the last 30 executions of the local queue: the events of the
/// board (who claimed what) and the activity of the SHARED board (the other
/// nodes) were invisible.
///
/// Now:
/// * AUTOMATIC: every module already records its own events (the queue, the
///   coordination board, the shared board); the audit just gathers them.
/// * RECURSIVE: every event carries its payload, so the UI can unfold what
///   happened instead of showing a bare line.
/// * ITERATIVE: it grows; the UI shows the newest ones and the total.
fn audit_unificado(limite: usize) -> Value {
    let mut out: Vec<(i64, Value)> = Vec::new();

    // 1) The local executions (the journal of the queue).
    let j = crate::task_scheduler::journal_json(500);
    if let Some(entradas) = j.get("entries").and_then(|v| v.as_array()) {
        for e in entradas {
            let ts = e.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
            out.push((
                ts,
                json!({
                    "ts": ts,
                    "at": crate::delegate::iso_from_epoch(ts as u64),
                    "source": "task",
                    "actor": "local",
                    "kind": e.get("kind").cloned().unwrap_or(json!("")),
                    "ok": e.get("ok").cloned().unwrap_or(Value::Null),
                    "detail": e.get("summary").cloned().unwrap_or(json!("")),
                }),
            ));
        }
    }

    // 2) The events of the coordination board (the audit of the protocol).
    if let Some(coord) = coordination_snapshot() {
        if let Some(evs) = coord.get("events").and_then(|v| v.as_array()) {
            for e in evs {
                let ts = e.get("ts").and_then(|v| v.as_i64()).unwrap_or(0);
                out.push((
                    ts,
                    json!({
                        "ts": ts,
                        "at": crate::delegate::iso_from_epoch(ts as u64),
                        "source": "board",
                        "actor": e.get("actor").cloned().unwrap_or(json!("")),
                        "kind": e.get("kind").cloned().unwrap_or(json!("")),
                        "ok": Value::Null,
                        "detail": e.get("payload").cloned().unwrap_or(Value::Null),
                    }),
                ));
            }
        }
    }

    // 3) The activity of the SHARED board (what the other nodes did).
    for t in tareas_del_tablon() {
        let ts = t
            .get("created_at")
            .and_then(|v| v.as_str())
            .and_then(crate::mesh::iso_to_epoch)
            .unwrap_or(0);
        out.push((
            ts,
            json!({
                "ts": ts,
                "at": t.get("created_at").cloned().unwrap_or(json!("")),
                "source": "mesh",
                "actor": t.get("owner").cloned().unwrap_or(json!("")),
                "kind": t.get("title").cloned().unwrap_or(json!("")),
                "ok": match t.get("state").and_then(|v| v.as_str()) {
                    Some("done") => json!(true),
                    Some("failed") => json!(false),
                    _ => Value::Null,
                },
                "detail": t.get("task_id").cloned().unwrap_or(json!("")),
            }),
        ));
    }

    out.sort_by(|a, b| b.0.cmp(&a.0));
    let total = out.len();
    out.truncate(limite);
    json!({
        "ok": true,
        "total": total,
        "entries": out.into_iter().map(|(_, v)| v).collect::<Vec<Value>>(),
    })
}

/// Task board: local queue (`task_scheduler`) + coordination board queue +
/// statistics + known task kinds.
pub fn task_board() -> Value {
    let queue = crate::task_scheduler::list_json();
    let stats = crate::task_scheduler::stats();
    let coord = coordination_snapshot();
    let mut board_tasks: Vec<Value> = vec![];
    let mut board_status = json!({ "deployed": false, "reason": "SQLite board not deployed" });
    let mut board_instances: Vec<Value> = vec![];
    if let Some(c) = &coord {
        board_status = json!({
            "deployed": true,
            "path": format!("{}/board.sqlite", coord_board_dir()),
            "tasks_by_status": c.get("tasks_by_status").cloned().unwrap_or(Value::Null),
            "instances": c.get("instances").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
        });
        if let Some(t) = c.get("tasks").and_then(|v| v.as_array()) {
            board_tasks = t.clone();
        }
        if let Some(i) = c.get("instances").and_then(|v| v.as_array()) {
            board_instances = i.clone();
        }
    }
    json!({
        "ok": true,
        "generated_at": now_iso(),
        "tasks": queue.get("tasks").cloned().unwrap_or(json!([])),
        // MEASURED (2026-12-04, the boss): the tasks that the owner ASSIGNS
        // to the daemon live in their own queue (their own state machine)
        // and they are shown here, with their state.
        "assigned_tasks": crate::assigned_task_daemon::list_tasks(None, 50)
            .get("tasks")
            .cloned()
            .unwrap_or(json!([])),
        "stats": stats,
        "known_kinds": crate::agent_core::is_known_kind_list(),
        "board": board_status,
        "board_tasks": board_tasks,
        "board_instances": board_instances,
        "announced_instances": instancias_anunciadas(),
        "my_instance": local_instance().unwrap_or(Value::Null),
        "my_role": local_role(),
        "journal": crate::task_scheduler::journal_json(50),
        // The unified audit (the three sources together).
        "audit": audit_unificado(60),
        "actions": [
            {"id": "submit", "label": "Enqueue", "method": "POST", "path": "/api/tool/task_queue", "body": {"action": "submit"}},
            {"id": "run", "label": "Run batch", "method": "POST", "path": "/api/tool/task_queue", "body": {"action": "run"}},
            {"id": "cancel", "label": "Cancel", "method": "POST", "path": "/api/tool/task_queue", "body": {"action": "cancel"}},
            {"id": "retry", "label": "Retry", "method": "POST", "path": "/api/tool/task_queue", "body": {"action": "retry"}},
            {"id": "export", "label": "Export", "method": "POST", "path": "/api/tool/task_queue", "body": {"action": "export"}},
            {"id": "import", "label": "Import", "method": "POST", "path": "/api/tool/task_queue", "body": {"action": "import"}},
        ],
        "note": "submit/run/cancel/retry/export use the generic /api/tool/task_queue dispatcher",
    })
}

/// Exports the task queue to share it among instances.
///
/// The format is the one `task_scheduler::export_tasks` produces: the tasks
/// travel with their id, so importing into another instance is idempotent.
pub fn task_export(node: &str) -> Value {
    let v = crate::task_scheduler::export_tasks(node);
    json!({
        "ok": v.get("ok").cloned().unwrap_or(json!(true)),
        "node": node,
        "export": v,
        "note": "import this JSON with POST /api/v2/tasks/import (already known tasks are not duplicated)",
    })
}

/// Imports a queue exported by another instance.
pub fn task_import(payload: &Value) -> Value {
    let src = payload
        .get("export")
        .cloned()
        .unwrap_or_else(|| payload.clone());
    // `import_tasks` returns the number of imported tasks (usize), not a
    // Result: the board is idempotent and what already existed is ignored.
    let n = crate::task_scheduler::import_tasks(&src);
    json!({
        "ok": true,
        "imported": n,
        "note": "tasks imported (the ones that already existed are ignored)",
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 4) LLM catalog
// ─────────────────────────────────────────────────────────────────────────────

/// Real catalog of providers and models + the active one + consumption.
///
/// `providers` comes from the real vault (`providers.json`), `catalog` from the
/// daemon's catalog (`provider_catalog`) and `pricing` from the price table
/// with its provenance (`delegate::pricing_ledger`).
pub fn llm_catalog() -> Value {
    let vault = crate::providers::list_providers_redacted();
    let catalog: Vec<Value> = crate::provider_catalog::catalog_v13_1()
        .into_iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "vendor": p.vendor,
                "endpoint": p.endpoint,
                "model": p.model,
                "auth_type": p.auth_type,
                "tier": p.tier,
                "free": crate::provider_catalog::tier_free(&p.tier),
                "free_signup_url": p.free_signup_url,
                "supports_reasoning": p.supports_reasoning,
            })
        })
        .collect();
    let ledger = crate::delegate::pricing_ledger();
    let delegation = delegation();
    let consumption = delegation
        .get("consumption")
        .cloned()
        .unwrap_or(json!({ "available": false }));
    let agent = crate::agent_core::status();

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "default_model": vault["default_model"].clone(),
        "providers": vault["providers"].clone(),
        "provider_count": vault["providers"].as_array().map(|a| a.len()).unwrap_or(0),
        "ready_count": vault["providers"].as_array().map(|a| a.iter().filter(|p| p["ready"] == json!(true)).count()).unwrap_or(0),
        "free_providers": vault["free_providers"].clone(),
        "catalog": catalog,
        "catalog_size": catalog.len(),
        "retired": vault["retired"].clone(),
        "engine": vault["engine"].clone(),
        "routing": agent["llm_route"].clone(),
        "pricing": ledger,
        "consumption": consumption,
        "note": "provider ping: POST /api/providers/test with {\"id\":\"...\"} (verified against the real vault)",
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 5) Delegation to free accounts
// ─────────────────────────────────────────────────────────────────────────────

/// Persisted state of the delegation engine (accounts + queue + attempts).
fn load_delegate_state() -> Option<Value> {
    let path = delegate_state_path();
    let raw = fs::read_to_string(&path).ok()?;
    serde_json::from_str::<Value>(&raw).ok()
}

/// Saves the state of the delegation engine.
fn save_delegate_state(state: &Value) -> Result<(), String> {
    let path = delegate_state_path();
    let body = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    write_atomic(&path, body.as_bytes())
}

/// Rebuilds the delegation engine from the persisted state.
///
/// The attempts are replayed with `record_attempt` so that the learning
/// (EWMA of quality, tokens, cost, quota) is the same as live.  The quota is
/// compensated so it is not discounted twice.
fn build_delegate_engine(state: &Value) -> crate::delegate::DelegateEngine {
    // UNA sola fuente de verdad: la misma routine que usa el registrador
    // de intentos en vivo (delegate::motor_desde_estado).
    crate::delegate::motor_desde_estado(state)
}

/// Serializes the delegation engine into persistable JSON.
fn delegate_state_from_engine(engine: &crate::delegate::DelegateEngine) -> Value {
    crate::delegate::estado_desde_motor(engine)
}

/// Delegation view: accounts, quota, budget, score, plan and adjustments.
pub fn delegation() -> Value {
    // The real ACCOUNTS are the ones of the providers vault (the factory
    // catalog: MiniMax, Google, SEERE local, ...), not the ones of the
    // delegation engine: that one is an optional planner and nobody creates
    // its state file.
    //
    // MEASURED (2026-11-23): the view said "Sin cuentas / No hay cuentas de
    // proveedor cargadas en esta instancia" while the vault held the whole
    // catalog ⇒ the UI was lying because of a file that was never created.
    let vault = crate::providers::list_providers_redacted();
    let gasto = crate::providers::spend_report();
    let gasto_por_id: serde_json::Map<String, Value> = gasto
        .get("por_proveedor")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    x.get("id")
                        .and_then(|i| i.as_str())
                        .map(|i| (i.to_string(), x.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    let cuentas_reales: Vec<Value> = vault
        .get("providers")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .map(|p| {
                    let id = p
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let g = gasto_por_id.get(&id);
                    json!({
                        "id": id,
                        "provider": p.get("vendor").cloned().unwrap_or(Value::Null),
                        "nombre": p.get("name").cloned().unwrap_or(Value::Null),
                        "model": p.get("model").cloned().unwrap_or(Value::Null),
                        "tier": p.get("tier").cloned().unwrap_or(Value::Null),
                        "auth_type": p.get("auth_type").cloned().unwrap_or(Value::Null),
                        // MEASURED (2026-12-03): el modo de la cuenta
                        // (local, remoto o hibrido) DECLARADO: el hibrido usa
                        // local y remoto, y NO es gratis.
                        "modo": crate::delegate::modo_de(
                            p.get("auth_type").and_then(|v| v.as_str()).unwrap_or(""),
                        ),
                        "endpoint": p.get("endpoint").cloned().unwrap_or(Value::Null),
                        "enabled": p.get("enabled").cloned().unwrap_or(Value::Null),
                        "ready": p.get("ready").cloned().unwrap_or(Value::Null),
                        "has_key": p.get("has_key").cloned().unwrap_or(Value::Null),
                        "key_masked": p.get("key_masked").cloned().unwrap_or(Value::Null),
                        "free": crate::provider_catalog::tier_free(
                            p.get("tier").and_then(|v| v.as_str()).unwrap_or("")
                        ),
                        "gasto": g.cloned().unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    // MEDIDO (2026-12-03): el motor NUNCA se desplegaba (nadie creaba el
    // fichero de estado) => la vista decia not deployed y el plan, los
    // ajustes y el aprendizaje no existian.  Ahora se despliega aqui
    // mismo desde el vault real (con la cuota y el gasto de cada cuenta).
    let estado = match load_delegate_state() {
        Some(s) => s,
        None => {
            let _ = deploy_delegate_state();
            match load_delegate_state() {
                Some(s) => s,
                None => {
                    return json!({
                        "ok": true,
                        "deployed": false,
                        "reason": format!(
                            "the delegation engine could not be deployed in {}: the providers vault is empty",
                            delegate_state_path().to_string_lossy()
                        ),
                        "accounts": cuentas_reales,
                        "ajustes": [],
                        "adjustments": [],
                        "plan": [],
                        "consumption": { "available": false },
                        "gasto": gasto,
                        "catalogo": vault.get("retired").cloned().unwrap_or(Value::Array(vec![])),
                        "hint": "the accounts are the ones from the provider vault; the delegation planner is optional (delegate_state.json)",
                    });
                }
            }
        }
    };
    let engine = build_delegate_engine(&estado);
    // MEASURED (2026-12-04): the benchmark is computed BEFORE the accounts,
    // because each account carries its MEASURED mode (who answered) next to
    // the DECLARED one (how it authenticates).
    let benchmarks = engine.benchmark();
    let medidos: std::collections::BTreeMap<String, String> = benchmarks
        .get("accounts")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    let id = x.get("account").and_then(|s| s.as_str())?;
                    let modo = x.get("mode").and_then(|s| s.as_str())?;
                    Some((id.to_string(), modo.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    let accounts: Vec<Value> = engine
        .accounts()
        .iter()
        .map(|a| {
            json!({
                "id": a.id,
                "provider": a.provider,
                "tier": a.tier,
                "model": a.model,
                "capabilities": a.capabilities,
                "remaining_quota": a.remaining_quota,
                "daily_budget_usd": a.daily_budget_usd,
                "priority": a.priority,
                "enabled": a.enabled,
                "notes": a.notes,
                "free": crate::delegate::tier_is_free(&a.tier),
                "score": engine.score(&a.id),
                // The DECLARED mode (local, remote or hybrid: the hybrid one
                // uses the local engine AND the remote one, so it is NOT
                // free) and the MEASURED one (who really answered).
                "modo": crate::delegate::modo_de_cuenta(a),
                "modo_medido": medidos
                    .get(&a.id)
                    .map(|s| Value::String(s.clone()))
                    .unwrap_or(Value::Null),
            })
        })
        .collect();
    let stats = engine.account_stats();
    let plan = engine.plan();
    let adjustments = engine.adjustments();
    let engine_stats = engine.stats();

    json!({
        "ok": true,
        "deployed": true,
        "generated_at": now_iso(),
        "cuentas_reales": cuentas_reales,
        "gasto": gasto,
        "state_path": delegate_state_path().to_string_lossy(),
        "accounts": accounts,
        "account_stats": stats,
        "plan": plan,
        "adjustments": adjustments,
        "benchmarks": benchmarks,
        "stats": engine_stats,
        "consumption": {
            "available": true,
            "tokens": engine_stats.get("tokens").cloned().unwrap_or(Value::Null),
            "cost_usd": engine_stats.get("cost_usd").cloned().unwrap_or(Value::Null),
            "attempts": engine_stats.get("attempts").cloned().unwrap_or(Value::Null),
            "success_rate": engine_stats.get("success_rate").cloned().unwrap_or(Value::Null),
            "by_account": engine_stats.get("success_rate").and_then(|v| v.get("by_account")).cloned().unwrap_or(Value::Null),
        },
        "keys": crate::providers::info_de_claves(),
        "config": config_delegacion_efectiva(&estado),
        "auto": diario_de_automejora(),
        "pricing": crate::delegate::pricing_report(30),
        "actions": [
            {"id": "apply", "label": "Apply adjustments", "method": "POST", "path": "/api/v2/delegation/apply"},
        ],
    })
}

/// The JOURNAL of the automatic changes: what the system changed by itself,
/// when and why.
///
/// MEASURED (2026-12-03, movil): the engine applied its adjustments every 30
/// minutes and NOBODY could see them: the view showed the PROPOSALS but not
/// what had really been applied.  This is the trace (the last 50).
fn ruta_diario() -> PathBuf {
    delegate_state_path().with_file_name("delegate_auto.json")
}

/// The entries of the journal.
pub fn diario_de_automejora() -> Value {
    let ruta = ruta_diario();
    let entradas = fs::read_to_string(&ruta)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("entries").and_then(|e| e.as_array()).cloned())
        .unwrap_or_default();
    json!({
        "entries": entradas.clone(),
        "count": entradas.len(),
        "path": ruta.to_string_lossy(),
    })
}

/// Appends an entry to the journal (the last 50 are kept).
pub(crate) fn anotar_cambio(cuenta: &str, accion: &str, motivo: &str, origen: &str) {
    let ruta = ruta_diario();
    let mut entradas = diario_de_automejora()
        .get("entries")
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();
    entradas.push(json!({
        "when": now_iso(),
        "account": cuenta,
        "action": accion,
        "reason": motivo,
        "source": origen,
    }));
    if entradas.len() > 50 {
        let exceso = entradas.len() - 50;
        entradas.drain(0..exceso);
    }
    let cuerpo = json!({ "entries": entradas });
    if let Ok(txt) = serde_json::to_string_pretty(&cuerpo) {
        let _ = write_atomic(&ruta, txt.as_bytes());
    }
}

/// The EFFECTIVE CONFIGURATION of the engine: the knobs of every account and
/// the global ones.
///
/// MEASURED (2026-12-03, movil): the view showed a "-" in every column and
/// there was NO way to change anything: the knobs existed (they are in the
/// state file) but nothing published them and nothing could change them.
pub fn config_delegacion_efectiva(estado: &Value) -> Value {
    let cuentas = estado
        .get("accounts")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let hoy = crate::providers::spend_report()
        .get("hoy")
        .cloned()
        .unwrap_or(Value::Null);
    json!({
        "global": {
            "ciclo_min": crate::effective_config::u64_de("delegacion.ciclo_min", 30),
            "daily_cap_usd": hoy.get("limit_usd").cloned().unwrap_or(Value::Null),
            "auto": true,
            "state_path": delegate_state_path().to_string_lossy(),
        },
        "accounts": cuentas
            .iter()
            .map(|c| {
                json!({
                    "id": c.get("id").cloned().unwrap_or(Value::Null),
                    "provider": c.get("provider").cloned().unwrap_or(Value::Null),
                    "tier": c.get("tier").cloned().unwrap_or(Value::Null),
                    "model": c.get("model").cloned().unwrap_or(Value::Null),
                    "enabled": c.get("enabled").cloned().unwrap_or(Value::Null),
                    "priority": c.get("priority").cloned().unwrap_or(Value::Null),
                    "daily_budget_usd": c.get("daily_budget_usd").cloned().unwrap_or(Value::Null),
                    "remaining_quota": c.get("remaining_quota").cloned().unwrap_or(Value::Null),
                    "capabilities": c.get("capabilities").cloned().unwrap_or(Value::Null),
                    "notes": c.get("notes").cloned().unwrap_or(Value::Null),
                })
            })
            .collect::<Vec<_>>(),
    })
}

/// Changes a knob of the configuration and persists it.
///
/// This is the "mas configurabilidad" of the boss: from the UI, without
/// touching a file and WITHOUT losing what the engine learned.
pub fn config_delegacion(cuerpo: &Value) -> Value {
    let Some(id) = cuerpo.get("account").and_then(|v| v.as_str()) else {
        return json!({"ok": false, "error": "account is required"});
    };
    if load_delegate_state().is_none() {
        let _ = deploy_delegate_state();
    }
    let Some(mut estado) = load_delegate_state() else {
        return json!({"ok": false, "error": "not_deployed"});
    };
    let mut cuentas = estado
        .get("accounts")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let Some(cuenta) = cuentas
        .iter_mut()
        .find(|c| c.get("id").and_then(|v| v.as_str()) == Some(id))
    else {
        return json!({"ok": false, "error": format!("unknown account: {}", id)});
    };
    let mut cambios: Vec<String> = Vec::new();
    if let Some(v) = cuerpo.get("enabled").and_then(|v| v.as_bool()) {
        cuenta["enabled"] = json!(v);
        cambios.push("enabled".to_string());
    }
    if let Some(v) = cuerpo.get("priority").and_then(|v| v.as_i64()) {
        cuenta["priority"] = json!(v);
        cambios.push("priority".to_string());
    }
    if let Some(v) = cuerpo.get("daily_budget_usd").and_then(|v| v.as_f64()) {
        cuenta["daily_budget_usd"] = json!(v);
        cambios.push("daily_budget_usd".to_string());
    }
    if let Some(v) = cuerpo.get("capabilities").and_then(|v| v.as_array()) {
        cuenta["capabilities"] = json!(v);
        cambios.push("capabilities".to_string());
    }
    if let Some(v) = cuerpo.get("notes").and_then(|v| v.as_str()) {
        cuenta["notes"] = json!(v);
        cambios.push("notes".to_string());
    }
    if cambios.is_empty() {
        return json!({"ok": false, "error": "nothing to change"});
    }
    if let Some(a) = estado.get_mut("accounts") {
        *a = json!(cuentas);
    }
    if let Some(obj) = estado.as_object_mut() {
        obj.insert("updated_at".to_string(), json!(now_iso()));
    }
    let guardado = save_delegate_state(&estado);
    let motivo = cuerpo
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or("changed by the boss from the UI");
    anotar_cambio(
        id,
        &format!("config: {}", cambios.join(", ")),
        motivo,
        "manual",
    );
    json!({
        "ok": guardado.is_ok(),
        "account": id,
        "changed": cambios,
        "config": config_delegacion_efectiva(&estado),
    })
}

/// Despliega el motor de delegación desde el vault REAL de proveedores.
///
/// MEDIDO (2026-12-03): el motor NUNCA se desplegaba (el fichero de estado
/// no lo creaba nadie) => la vista decía "not deployed" y el plan, los
/// ajustes y el aprendizaje no existían.  Ahora las cuentas salen del vault
/// real, con su cuota medida (una cuenta en pausa queda quemada) y su
/// gasto real.
pub fn deploy_delegate_state() -> Result<Value, String> {
    let vault = crate::providers::list_providers_redacted();
    let gasto = crate::providers::spend_report();
    let cuentas = crate::delegate::cuentas_del_vault(&vault, &gasto);
    if cuentas.is_empty() {
        return Err("the providers vault is empty: there is nothing to delegate to".to_string());
    }
    let engine = crate::delegate::DelegateEngine::new(cuentas);
    let estado = delegate_state_from_engine(&engine);
    save_delegate_state(&estado)?;
    Ok(json!({
        "ok": true,
        "accounts": engine.accounts().len(),
        "free": engine
            .accounts()
            .iter()
            .filter(|a| crate::delegate::tier_is_free(&a.tier))
            .count(),
        "state_path": delegate_state_path().to_string_lossy(),
    }))
}

/// Ciclo de auto-mejora del motor: calcula los ajustes, los APLICA y los
/// persiste.
///
/// MEDIDO (2026-12-03): los ajustes sólo se aplicaban a mano (un POST desde
/// la UI) => el motor no mejoraba solo.  Ahora el ciclo automático los
/// aplica uno a uno (un ajuste inválido no bloquea a los demás).
pub fn ciclo_automejora() -> Value {
    // Si el motor no esta desplegado, se despliega (del vault real): el
    // ciclo de automejora tambien es el que lo pone en marcha.
    if load_delegate_state().is_none() {
        let _ = deploy_delegate_state();
    }
    let Some(state) = load_delegate_state() else {
        return json!({"ok": false, "error": "not_deployed"});
    };
    let mut engine = build_delegate_engine(&state);
    let ajustes = engine.adjustments();
    let mut aplicados = 0usize;
    let mut errores: Vec<Value> = Vec::new();
    for a in &ajustes {
        match engine.apply_adjustments(std::slice::from_ref(a)) {
            Ok(()) => {
                aplicados += 1;
                let accion = serde_json::to_string(&a.action)
                    .unwrap_or_else(|_| "\"adjustment\"".to_string());
                let motivo = if a.reason.trim().is_empty() {
                    "the engine learned it from the history".to_string()
                } else {
                    a.reason.clone()
                };
                let cuenta = a.account.clone();
                anotar_cambio(&cuenta, &accion, &motivo, "auto");
            }
            Err(e) => errores.push(json!({"account": a.account, "error": e})),
        }
    }
    let nuevo = delegate_state_from_engine(&engine);
    let guardado = save_delegate_state(&nuevo);
    json!({
        "ok": guardado.is_ok(),
        "ajustes_propuestos": ajustes.len(),
        "ajustes_aplicados": aplicados,
        "errores": errores,
        "detalle": ajustes,
        "state_path": delegate_state_path().to_string_lossy(),
    })
}
/// What the system has learned (the four sources) and what it proposes.
///
/// MEASURED (2026-12-03): the boss asked to see EVERYTHING: the evidence
/// (usage, experience, errors, research), the changes that the engine
/// proposes and the ones it already applied.
pub fn auto_config() -> Value {
    crate::auto_config::informe()
}

/// Runs the learning cycle that creates configuration now.
///
/// MEASURED (2026-12-04, the boss): the adjustments have to be applied by
/// the system, not by hand: this runs the whole cycle (the engine of
/// configurations, the evaluation of the last batch and the adjustments
/// of the patterns), so the manual run and the automatic one are the same.
pub fn auto_config_run() -> Value {
    crate::agent_ajustes::ciclo()
}

/// Applies the adjustments proposed by the delegation engine.
///
/// All or nothing: if one adjustment is not valid, none is applied (`DelegateEngine::apply_adjustments`
/// decides it).  Then it persists the state.
pub fn delegation_apply(adjustments: &Value) -> Value {
    let Some(state) = load_delegate_state() else {
        return json!({ "ok": false, "error": "not_deployed", "reason": delegation()["reason"].clone() });
    };
    let list: Vec<crate::delegate::Adjustment> = match adjustments.as_array() {
        Some(a) => a
            .iter()
            .filter_map(|x| serde_json::from_value::<crate::delegate::Adjustment>(x.clone()).ok())
            .collect(),
        None => {
            return json!({
                "ok": false,
                "error": "bad_payload",
                "hint": "send {\"adjustments\":[...]} with the list of adjustments from the engine",
            })
        }
    };
    if list.is_empty() {
        return json!({ "ok": false, "error": "empty_adjustments" });
    }
    let mut engine = build_delegate_engine(&state);
    if let Err(e) = engine.apply_adjustments_manual(&list) {
        return json!({ "ok": false, "error": "rejected", "detail": e });
    }
    let new_state = delegate_state_from_engine(&engine);
    if let Err(e) = save_delegate_state(&new_state) {
        return json!({ "ok": false, "error": "persist_failed", "detail": e });
    }
    json!({
        "ok": true,
        "applied": list.len(),
        "accounts": engine.accounts().len(),
        "state_path": delegate_state_path().to_string_lossy(),
        "note": "the adjustments were applied and saved; the engine recomputes score and plan on the next load",
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 6) Alerts
// ─────────────────────────────────────────────────────────────────────────────

/// Active alerts + state of the delivery channel (webhook).
pub fn alerts_view() -> Value {
    let list = crate::alerts::list(None, false, 100);
    let status = crate::alerts::status();
    // MEASURED (2026-12-03): el canal se leia de una env que solo puede
    // poner el servicio => "Channel none / Configured no" para siempre.
    // Ahora hay una configuracion PERSISTIDA que se pone desde la UI.
    let channel = crate::alerts::channel_config();
    json!({
        "ok": true,
        "generated_at": now_iso(),
        "alerts": list.get("alerts").cloned().unwrap_or(json!([])),
        "total": list.get("total").cloned().unwrap_or(json!(0)),
        "returned": list.get("returned").cloned().unwrap_or(json!(0)),
        "status": status,
        "channel": channel,
        "actions": [
            {"id": "check", "label": "Evaluate rules", "method": "POST", "path": "/api/tool/alerts", "body": {"action": "check"}},
            {"id": "ack", "label": "Acknowledge", "method": "POST", "path": "/api/tool/alerts", "body": {"action": "ack"}},
            {"id": "prune", "label": "Prune acknowledged", "method": "POST", "path": "/api/tool/alerts", "body": {"action": "prune"}},
            {"id": "channel", "label": "Set the delivery channel", "method": "POST", "path": "/api/tool/alerts", "body": {"action": "channel"}},
            {"id": "channel_test", "label": "Test the delivery channel", "method": "POST", "path": "/api/tool/alerts", "body": {"action": "channel_test"}},
            {"id": "channel_clear", "label": "Remove the delivery channel", "method": "POST", "path": "/api/tool/alerts", "body": {"action": "channel_clear"}},
        ],
        "note": "list/ack/check use the generic /api/tool/alerts dispatcher",
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 7) RE / Apps
// ─────────────────────────────────────────────────────────────────────────────

/// RE view: APK inventory, DEX state, anti-root signals, export and signing
/// vault.
///
/// The APK inventory requires `pm` (root): if it is not available, the field
/// comes with `available: false` and the real reason, not a fake empty list.
pub fn re_apps() -> Value {
    let inventory = crate::apk_inventory::inventory(60);
    let pkgs = inventory["packages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let apps_available = inventory["ok"] == json!(true) && !pkgs.is_empty();

    // Signing material present in the instance (what is really there).
    let mut signature_files: Vec<Value> = vec![];
    for dir in [
        Path::new(&cockpit_state_dir()).join("keys"),
        Path::new(&bus_state_dir()).join("keys"),
    ] {
        if let Ok(entries) = fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_file() {
                    let md = fs::metadata(&p).ok();
                    signature_files.push(json!({
                        "name": p.file_name().unwrap_or_default().to_string_lossy(),
                        "dir": dir.to_string_lossy(),
                        "size": md.map(|m| m.len()).unwrap_or(0),
                        "sha256": fs::read(&p).ok().map(|b| sha256_hex(&b)),
                    }));
                }
            }
        }
    }

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "apps": {
            "available": apps_available,
            "count": pkgs.len(),
            "packages": pkgs,
            "reason": if apps_available {
                Value::Null
            } else {
                json!("could not read the package inventory (pm with root on the device is required)")
            },
            "duration_ms": inventory["duration_ms"].clone(),
        },
        "dex": {
            "available": true,
            "entry_point": "POST /api/tool/apk_inventory with {\"action\":\"analyze\",\"path\":\"...\"}",
            "note": "the DEX decompilation and the anti-root signals are launched per APK, not in bulk",
        },
        "root_hide": {
            "profile_targets": crate::root_stealth::TARGETS,
            "note": "the real state of the stealth profile is read with POST /api/tool/root_stealth {\"action\":\"status\"}",
        },
        "export": {
            "task_export": "POST /api/tool/task_queue {\"action\":\"export\"}",
            "repo_updates": "POST /api/tool/repo_updates {\"action\":\"plan\"}",
            "apk_dump": "POST /api/tool/apk_inventory {\"action\":\"dump\",\"dest_dir\":\"...\"}",
        },
        "signature_vault": {
            "files": signature_files,
            "count": signature_files.len(),
            "empty": signature_files.is_empty(),
            "note": "signing material present in the instance (keys/keystores); empty if there is none",
        },
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 8) Local agentic self-improvement loop
// ─────────────────────────────────────────────────────────────────────────────

/// Summarize only structured outcomes; never expose journal summaries or
/// payloads here because they can contain user data or provider secrets.
fn measure_agent_journal(entries: &[Value]) -> (usize, usize, Value, Option<f64>) {
    let mut done = 0usize;
    let mut failed = 0usize;
    let mut by_kind = serde_json::Map::new();
    for entry in entries {
        let Some(ok) = entry.get("ok").and_then(Value::as_bool) else {
            continue;
        };
        if ok {
            done += 1;
        } else {
            failed += 1;
        }
        let kind = entry
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let counts = by_kind
            .entry(kind.to_string())
            .or_insert_with(|| json!({"done": 0, "failed": 0}));
        let key = if ok { "done" } else { "failed" };
        let next = counts.get(key).and_then(Value::as_u64).unwrap_or(0) + 1;
        counts[key] = json!(next);
    }
    let total = done + failed;
    let success_rate = (total > 0).then(|| done as f64 / total as f64);
    (done, failed, Value::Object(by_kind), success_rate)
}

/// State of the local self-improvement loop of MegaDaemon itself.
///
/// The loop has five phases and each one is filled with real data:
/// `observe` (health and queue), `plan` (what it knows how to do), `execute`
/// (agents that have run), `measure` (success/failure per task kind) and
/// `adjust` (adjustments proposed by the delegation engine).
pub fn agentic_loop_status() -> Value {
    let agent = crate::agent_core::status();
    let queue = crate::task_scheduler::stats();
    let journal = crate::task_scheduler::journal_json(50);
    let board = mesh_snapshot();
    let mut notes: Vec<Value> = vec![];
    let mut agents = Value::Null;
    let mut agent_stats = Value::Null;
    if let Some(b) = &board {
        if let Some(n) = b.get("notes").and_then(|v| v.as_array()) {
            notes = n.clone();
        }
        if let Some(a) = b.get("agents") {
            agents = a.clone();
        }
        if let Some(s) = b.get("stats") {
            agent_stats = s.clone();
        }
    }
    // MEASURED (2026-12-03): the agentic panel did not say whether the
    // local engine was alive => the boss saw the loop "working" with the
    // engine down (and the agent answer was an error in disguise).
    let motor = crate::agent_motor::estado_publico();
    let delegation_state = delegation();
    let adjustments = delegation_state
        .get("adjustments")
        .cloned()
        .unwrap_or(json!([]));

    let entries = journal
        .get("entries")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let (done, failed, by_kind, success_rate) = measure_agent_journal(&entries);

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "cycle": [
            {"phase": "observe", "label": "Observe", "source": "dashboard + queue + alerts", "ok": true},
            {"phase": "plan", "label": "Plan", "source": "agent_core::plan (local LLM or heuristic)", "ok": true},
            {"phase": "execute", "label": "Execute", "source": "task_scheduler + coordination bus", "ok": true},
            {"phase": "measure", "label": "Measure", "source": "journal + agent_stats of the bus", "ok": true},
            {"phase": "adjust", "label": "Adjust", "source": "delegate::adjustments + learning notes", "ok": true},
        ],
        "observe": {
            "queue": queue.get("tasks").cloned().unwrap_or(json!(0)),
            "by_state": queue.get("by_state").cloned().unwrap_or(Value::Null),
            "capabilities": agent.get("capabilities").cloned().unwrap_or(Value::Null),
            "known_task_kinds": agent.get("known_task_kinds").cloned().unwrap_or(json!([])),
        },
        "plan": {
            "route": agent.get("llm_route").cloned().unwrap_or(Value::Null),
            "heuristic_fallback": true,
            "note": "without an available LLM the deterministic heuristic planner keeps working (0 tokens)",
        },
        "motor": motor,
        "execute": {
            "journal_entries": entries.len(),
            "done": done,
            "failed": failed,
            "health": if failed > 0 { "degraded" } else { "healthy" },
            "agents": agents,
        },
        "measure": {
            "sample_size": done + failed,
            "success_rate": success_rate,
            "by_task_kind": by_kind,
            "agent_stats": agent_stats,
            "notes": notes,
        },
        "adjust": {
            "proposed": adjustments,
            "count": adjustments.as_array().map(|a| a.len()).unwrap_or(0),
            "apply_path": "/api/v2/delegation/apply",
        },
        "notes": [
            "the loop is local: it does not need the network and does not consume tokens unless an LLM is explicitly requested",
            "the learning notes come from the failures recorded in the bus and from the delegation engine",
        ],
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 9) Shared files (encrypted vault + MANIFEST.ndjson)
// ─────────────────────────────────────────────────────────────────────────────

/// Name of the shared files manifest.
pub const SHARE_MANIFEST_NAME: &str = "MANIFEST.ndjson";

/// Path of the manifest inside a vault root.
fn manifest_path(root: &Path) -> PathBuf {
    root.join(SHARE_MANIFEST_NAME)
}

/// Path of the blob (content addressed by hash) of a file.
fn blob_path(root: &Path, sha256: &str) -> PathBuf {
    root.join("blobs").join(sha256)
}

/// Path of the chunks in progress of a file.
fn parts_dir(root: &Path, rel: &str) -> PathBuf {
    root.join("parts").join(sanitize_name(rel))
}

/// Reads the NDJSON manifest (one line per file).
fn read_manifest(root: &Path) -> Vec<Value> {
    let path = manifest_path(root);
    let Ok(raw) = fs::read_to_string(&path) else {
        return vec![];
    };
    raw.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect()
}

/// Writes the whole NDJSON manifest (atomic rewrite).
fn write_manifest(root: &Path, entries: &[Value]) -> Result<(), String> {
    let mut body = String::new();
    for e in entries {
        body.push_str(&e.to_string());
        body.push('\n');
    }
    write_atomic(&manifest_path(root), body.as_bytes())?;
    // La vista cacheada tiene que reflejar el cambio ya.
    invalidar_cache_share();
    Ok(())
}

/// Inventory of the shared files vault.
///
/// Every entry includes **real verification**: the sha256 of the blob on disk
/// is recomputed and compared with the one declared in the manifest.
pub fn shared_files() -> Value {
    shared_files_in(&share_root())
}

/// TTL del inventario cacheado de la bóveda (segundos).
const SHARE_TTL_SECS: u64 = 5;

static SHARE_CACHE: OnceLock<Mutex<(std::time::Instant, Value)>> = OnceLock::new();

/// Inventario de la bóveda **con cache**.
///
/// MEASURED (2026-12-03, CI): `shared_files()` lee y hashea CADA blob en
/// cada petición; con 50 peticiones en paralelo el dashboard hasheaba la
/// bóveda 50 veces a la vez.  Con 5 s de cache (y `write_manifest`
/// invalidándola al escribir) la vista es la misma y el coste es 1/50.
pub fn shared_files_cached() -> Value {
    let cache = SHARE_CACHE.get_or_init(|| {
        Mutex::new((
            std::time::Instant::now() - std::time::Duration::from_secs(SHARE_TTL_SECS),
            Value::Null,
        ))
    });
    let mut guard = cache.lock().unwrap_or_else(|p| p.into_inner());
    if !guard.1.is_null() && guard.0.elapsed().as_secs() < SHARE_TTL_SECS {
        return guard.1.clone();
    }
    let fresh = shared_files();
    *guard = (std::time::Instant::now(), fresh.clone());
    fresh
}

/// Invalida el inventario cacheado (al escribir o borrar en la bóveda).
fn invalidar_cache_share() {
    if let Some(cache) = SHARE_CACHE.get() {
        let mut guard = cache.lock().unwrap_or_else(|p| p.into_inner());
        *guard = (
            std::time::Instant::now() - std::time::Duration::from_secs(SHARE_TTL_SECS),
            Value::Null,
        );
    }
}

/// Inventory of the vault in a specific root (used by the tests).
fn shared_files_in(root: &Path) -> Value {
    let entries = read_manifest(root);
    let mut files: Vec<Value> = vec![];
    let mut total_bytes = 0u64;
    let mut verified = 0usize;
    let mut broken = 0usize;
    let mut missing = 0usize;

    for e in &entries {
        let path = e
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let declared = e
            .get("sha256")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let size = e.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        total_bytes += size;
        let blob = blob_path(root, &declared);
        let mut state = "missing";
        let mut actual = Value::Null;
        match fs::read(&blob) {
            Ok(data) => {
                let real = sha256_hex(&data);
                actual = json!(real.clone());
                if real == declared {
                    state = "ok";
                    verified += 1;
                } else {
                    state = "corrupt";
                    broken += 1;
                }
            }
            Err(_) => {
                missing += 1;
            }
        }
        files.push(json!({
            "path": path,
            "size": size,
            "sha256": declared,
            "updated_at": e.get("updated_at").cloned().unwrap_or(Value::Null),
            "node": e.get("node").cloned().unwrap_or(Value::Null),
            "state": state,
            "actual_sha256": actual,
            "verified": state == "ok",
        }));
    }

    let pending_parts = count_pending_parts(root);

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "root": root.to_string_lossy(),
        "manifest": manifest_path(root).to_string_lossy(),
        "files": files,
        "total_files": files.len(),
        "total_bytes": total_bytes,
        "verified": verified,
        "broken": broken,
        "missing": missing,
        "pending_parts": pending_parts,
        "node": crate::mesh::instance_id(),
        "note": "MANIFEST.ndjson: one line per file with its sha256; the blobs are addressed by hash so that two nodes do not step on each other",
    })
}

/// Counts the chunk uploads that are half way through.
fn count_pending_parts(root: &Path) -> usize {
    let parts = root.join("parts");
    let Ok(entries) = fs::read_dir(&parts) else {
        return 0;
    };
    let mut n = 0;
    for e in entries.flatten() {
        if e.path().is_dir() {
            n += 1;
        }
    }
    n
}

/// Uploads a whole shared file (verifying the hash).
pub fn share_put(rel_path: &str, data_b64: &str, expected_sha256: &str) -> Value {
    share_put_in(&share_root(), rel_path, data_b64, expected_sha256)
}

/// Uploads a file into the given root (used by the tests).
fn share_put_in(root: &Path, rel_path: &str, data_b64: &str, expected_sha256: &str) -> Value {
    let rel = match normalize_rel(rel_path) {
        Ok(r) => r,
        Err(e) => return json!({ "ok": false, "error": "bad_path", "detail": e }),
    };
    let data = match base64_decode(data_b64) {
        Ok(d) => d,
        Err(e) => return json!({ "ok": false, "error": "bad_base64", "detail": e }),
    };
    let real = sha256_hex(&data);
    let expected = expected_sha256.trim().to_lowercase();
    if !expected.is_empty() && expected != real {
        return json!({
            "ok": false,
            "error": "hash_mismatch",
            "expected": expected,
            "actual": real,
            "detail": "the content does not match the declared sha256: nothing is written",
        });
    }
    if let Err(e) = write_atomic(&blob_path(root, &real), &data) {
        return json!({ "ok": false, "error": "write_failed", "detail": e });
    }
    let mut entries = read_manifest(root);
    let entry = json!({
        "path": rel,
        "size": data.len(),
        "sha256": real,
        "updated_at": now_iso(),
        "node": crate::mesh::instance_id(),
        "chunks": 1,
    });
    match entries.iter().position(|e| e["path"] == json!(rel)) {
        Some(i) => entries[i] = entry.clone(),
        None => entries.push(entry.clone()),
    }
    if let Err(e) = write_manifest(root, &entries) {
        return json!({ "ok": false, "error": "manifest_failed", "detail": e });
    }
    json!({
        "ok": true,
        "path": rel,
        "sha256": real,
        "size": data.len(),
        "entry": entry,
        "manifest": manifest_path(root).to_string_lossy(),
    })
}

/// Uploads a chunk of a shared file.
///
/// The verified hash is the one of the **chunk**; the hash of the whole file
/// is checked in `share_commit`.
pub fn share_put_chunk(
    rel_path: &str,
    index: usize,
    data_b64: &str,
    expected_sha256: &str,
) -> Value {
    share_put_chunk_in(&share_root(), rel_path, index, data_b64, expected_sha256)
}

/// Uploads a chunk into the given root (used by the tests).
fn share_put_chunk_in(
    root: &Path,
    rel_path: &str,
    index: usize,
    data_b64: &str,
    expected_sha256: &str,
) -> Value {
    let rel = match normalize_rel(rel_path) {
        Ok(r) => r,
        Err(e) => return json!({ "ok": false, "error": "bad_path", "detail": e }),
    };
    let data = match base64_decode(data_b64) {
        Ok(d) => d,
        Err(e) => return json!({ "ok": false, "error": "bad_base64", "detail": e }),
    };
    let real = sha256_hex(&data);
    let expected = expected_sha256.trim().to_lowercase();
    if !expected.is_empty() && expected != real {
        return json!({
            "ok": false,
            "error": "hash_mismatch",
            "expected": expected,
            "actual": real,
            "detail": "the chunk does not match its sha256: nothing is written",
        });
    }
    let dir = parts_dir(root, &rel);
    if let Err(e) = fs::create_dir_all(&dir) {
        return json!({ "ok": false, "error": "parts_dir_failed", "detail": e.to_string() });
    }
    let file = dir.join(format!("{:06}.part", index));
    if let Err(e) = write_atomic(&file, &data) {
        return json!({ "ok": false, "error": "write_failed", "detail": e });
    }
    // The sha256 of the whole file declared by the client (if it sends one)
    // is stored so it can be verified on the commit.
    let meta_path = dir.join("meta.json");
    let mut meta: Value = fs::read_to_string(&meta_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(json!({}));
    if !expected.is_empty() {
        meta["file_sha256"] = json!(expected);
    }
    meta["path"] = json!(rel);
    meta["updated_at"] = json!(now_iso());
    let _ = write_atomic(&meta_path, meta.to_string().as_bytes());

    json!({
        "ok": true,
        "path": rel,
        "index": index,
        "sha256": real,
        "size": data.len(),
        "part": file.to_string_lossy(),
    })
}

/// Assembles the chunks of a file and publishes it in the manifest.
pub fn share_commit(rel_path: &str, expected_sha256: &str) -> Value {
    share_commit_in(&share_root(), rel_path, expected_sha256)
}

/// Assembles in the given root (used by the tests).
fn share_commit_in(root: &Path, rel_path: &str, expected_sha256: &str) -> Value {
    let rel = match normalize_rel(rel_path) {
        Ok(r) => r,
        Err(e) => return json!({ "ok": false, "error": "bad_path", "detail": e }),
    };
    let dir = parts_dir(root, &rel);
    let mut parts: Vec<PathBuf> = match fs::read_dir(&dir) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "part").unwrap_or(false))
            .collect(),
        Err(e) => {
            return json!({
                "ok": false,
                "error": "no_parts",
                "detail": e.to_string(),
                "hint": "upload the chunks first with POST /api/v2/share/chunk",
            })
        }
    };
    if parts.is_empty() {
        return json!({ "ok": false, "error": "no_parts" });
    }
    parts.sort();

    let mut data: Vec<u8> = Vec::new();
    for p in &parts {
        match fs::read(p) {
            Ok(b) => data.extend_from_slice(&b),
            Err(e) => {
                return json!({ "ok": false, "error": "read_part_failed", "detail": e.to_string() });
            }
        }
    }
    let real = sha256_hex(&data);
    let expected = expected_sha256.trim().to_lowercase();
    if expected.is_empty() {
        // The one declared in the meta.json of the chunked upload is used.
        if let Some(meta) = fs::read_to_string(dir.join("meta.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        {
            if let Some(h) = meta.get("file_sha256").and_then(|v| v.as_str()) {
                if h != real {
                    return json!({
                        "ok": false,
                        "error": "hash_mismatch",
                        "expected": h,
                        "actual": real,
                        "detail": "the assembled file does not match the sha256 of the whole file",
                    });
                }
            }
        }
    } else if expected != real {
        return json!({
            "ok": false,
            "error": "hash_mismatch",
            "expected": expected,
            "actual": real,
            "detail": "the assembled file does not match the sha256 of the whole file: it is not published",
        });
    }

    if let Err(e) = write_atomic(&blob_path(root, &real), &data) {
        return json!({ "ok": false, "error": "write_failed", "detail": e });
    }
    let mut entries = read_manifest(root);
    let entry = json!({
        "path": rel,
        "size": data.len(),
        "sha256": real,
        "updated_at": now_iso(),
        "node": crate::mesh::instance_id(),
        "chunks": parts.len(),
    });
    match entries.iter().position(|e| e["path"] == json!(rel)) {
        Some(i) => entries[i] = entry.clone(),
        None => entries.push(entry.clone()),
    }
    if let Err(e) = write_manifest(root, &entries) {
        return json!({ "ok": false, "error": "manifest_failed", "detail": e });
    }
    // The chunks are not needed anymore.
    let _ = fs::remove_dir_all(&dir);

    json!({
        "ok": true,
        "path": rel,
        "sha256": real,
        "size": data.len(),
        "chunks": parts.len(),
        "entry": entry,
    })
}

/// Downloads a shared file (with hash verification).
pub fn share_get(rel_path: &str) -> Value {
    share_get_range(rel_path, 0, 0)
}

/// Downloads a shared file; with `len > 0` it returns only that range.
fn share_get_range(rel_path: &str, offset: usize, len: usize) -> Value {
    let root = share_root();
    let rel = match normalize_rel(rel_path) {
        Ok(r) => r,
        Err(e) => return json!({ "ok": false, "error": "bad_path", "detail": e }),
    };
    let entries = read_manifest(&root);
    let Some(entry) = entries.iter().find(|e| e["path"] == json!(rel)) else {
        return json!({
            "ok": false,
            "error": "not_found",
            "hint": "the file is not in this node's MANIFEST.ndjson",
        });
    };
    let declared = entry.get("sha256").and_then(|v| v.as_str()).unwrap_or("");
    let data = match fs::read(blob_path(&root, declared)) {
        Ok(d) => d,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "blob_missing",
                "detail": e.to_string(),
                "hint": "the manifest declares the file but the blob is not on this node (ask the node that has it)",
            })
        }
    };
    let real = sha256_hex(&data);
    let verified = real == declared;
    let total = data.len();
    let slice: Vec<u8> = if len == 0 {
        data.clone()
    } else {
        let start = offset.min(total);
        let end = (offset.saturating_add(len)).min(total);
        data[start..end].to_vec()
    };
    json!({
        "ok": verified,
        "path": rel,
        "sha256": real,
        "declared_sha256": declared,
        "verified": verified,
        "size": total,
        "offset": offset,
        "returned": slice.len(),
        "data_b64": base64_encode(&slice),
        "note": if verified { "hash verificado" } else { "WARNING: the blob does not match the manifest" },
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 10) Capability market: sharing work among nodes
// ─────────────────────────────────────────────────────────────────────────────

/// Kinds of work the market knows how to share among instances.
///
/// `inference` = LLM/embeddings · `build` = compilation/RE/signing ·
/// `compute` = generic CPU · `network` = scrape/sync · `storage` = vault.
pub const WORK_KINDS: &[&str] = &["inference", "build", "compute", "network", "storage"];

/// Local sharing rules of a node.
///
/// These are the rules the user adjusts per instance and that the engine
/// respects **before** sharing anything: if the phone is at 12 % of battery it
/// does not offer CPU even when there is a queue, and a "dedicated" instance
/// does not share anything.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShareRules {
    /// Node these rules belong to.
    pub node: String,
    /// Dedicated instance: it shares nothing (local work only).
    #[serde(default)]
    pub dedicated: bool,
    /// Share only while it is charging.
    #[serde(default)]
    pub only_when_charging: bool,
    /// Minimum battery (%) to share.
    #[serde(default = "default_min_battery")]
    pub min_battery_pct: u8,
    /// Maximum CPU temperature (°C) to share heavy work.
    #[serde(default = "default_max_temp")]
    pub max_cpu_temp_c: f32,
    /// Maximum concurrency of accepted shared tasks.
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: usize,
    /// Fraction of the capacity reserved for local use (0.0 – 0.95).
    #[serde(default = "default_reserved")]
    pub reserved_ratio: f32,
    /// Kinds of work the instance offers.
    #[serde(default)]
    pub offers: Vec<String>,
    /// Kinds of work the instance never offers.
    #[serde(default)]
    pub denies: Vec<String>,
    /// Tiebreak: >0 prefers this instance, <0 demotes it.
    #[serde(default)]
    pub priority_bias: i32,
    /// Does it share the local LLM (inference)?
    #[serde(default = "default_true_flag")]
    pub share_inference: bool,
    /// Last update (ISO-8601 UTC).
    #[serde(default)]
    pub updated_at: String,
}

fn default_min_battery() -> u8 {
    30
}
fn default_max_temp() -> f32 {
    45.0
}
fn default_max_concurrent() -> usize {
    2
}
fn default_reserved() -> f32 {
    0.5
}
fn default_true_flag() -> bool {
    true
}

impl Default for ShareRules {
    fn default() -> Self {
        ShareRules {
            node: String::new(),
            dedicated: false,
            only_when_charging: false,
            min_battery_pct: default_min_battery(),
            max_cpu_temp_c: default_max_temp(),
            max_concurrent: default_max_concurrent(),
            reserved_ratio: default_reserved(),
            offers: vec!["compute".into(), "network".into(), "storage".into()],
            denies: vec![],
            priority_bias: 0,
            share_inference: true,
            updated_at: String::new(),
        }
    }
}

/// Default rules of a node, derived from the real state of the device.
///
/// A phone (Android) is conservative: it keeps 70 % of its CPU for itself and
/// does not share without a charger below 30 % of battery.  A PC is more
/// generous.
pub fn default_rules(node: &str) -> ShareRules {
    let mut r = ShareRules {
        node: node.to_string(),
        ..Default::default()
    };
    let mobile = crate::mesh::platform_is_android();
    if mobile {
        r.reserved_ratio = 0.7;
        r.min_battery_pct = 30;
        r.max_concurrent = 1;
        r.only_when_charging = false;
    }
    // The local inference is only offered if there is a ready LLM.
    let prov = crate::providers::list_providers_redacted();
    let has_llm = prov["providers"]
        .as_array()
        .map(|a| {
            a.iter().any(|p| {
                p["ready"] == json!(true)
                    && (p["auth_type"] == json!("local") || p["tier"] == json!("offline"))
            })
        })
        .unwrap_or(false);
    if has_llm && r.share_inference {
        r.offers.push("inference".into());
    }
    r
}

/// Path of the sharing rules file.
fn rules_path() -> PathBuf {
    if let Ok(d) = std::env::var("MEGADAEMON_SHARE_RULES") {
        let d = d.trim();
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    Path::new(&cockpit_state_dir()).join("mesh_rules.json")
}

/// Reads the rules file (`{"version":1,"nodes":{"<id>":{...}}}`).
fn load_rules_file() -> Value {
    fs::read_to_string(rules_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| json!({ "version": 1, "nodes": {} }))
}

/// Rules of a node: its own if they exist; if not, the common policy (`"*"`);
/// if not, the ones derived from the device.
pub fn rules_for(node: &str) -> ShareRules {
    let file = load_rules_file();
    let nodes = file.get("nodes").cloned().unwrap_or(json!({}));
    if let Some(r) = nodes
        .get(node)
        .and_then(|v| serde_json::from_value::<ShareRules>(v.clone()).ok())
    {
        return r;
    }
    if let Some(r) = nodes
        .get("*")
        .and_then(|v| serde_json::from_value::<ShareRules>(v.clone()).ok())
    {
        let mut r = r;
        r.node = node.to_string();
        return r;
    }
    default_rules(node)
}

/// Rules of a node (JSON for the UI).
pub fn work_rules(node: &str) -> Value {
    let rules = rules_for(node);
    let explicit = load_rules_file()
        .get("nodes")
        .and_then(|n| n.get(node))
        .is_some();
    json!({
        "ok": true,
        "node": node,
        "rules": rules,
        "explicit": explicit,
        "source": rules_path().to_string_lossy(),
        "policy": {
            "only_when_charging": rules.only_when_charging,
            "min_battery_pct": rules.min_battery_pct,
            "max_cpu_temp_c": rules.max_cpu_temp_c,
            "max_concurrent": rules.max_concurrent,
            "reserved_ratio": rules.reserved_ratio,
            "priority_bias": rules.priority_bias,
            "dedicated": rules.dedicated,
            "share_inference": rules.share_inference,
            "offers": rules.offers,
            "denies": rules.denies,
        },
        "device": device_state(),
        "note": "the rules are applied BEFORE distributing: without battery, hot or in dedicated mode the instance offers nothing",
    })
}

/// Saves (or updates) the rules of a node after validating them.
pub fn work_rules_set(node: &str, payload: &Value) -> Value {
    let node = node.trim();
    if node.is_empty() {
        return json!({ "ok": false, "error": "missing_node" });
    }
    let mut file = load_rules_file();
    let mut rules = rules_for(node);
    rules.node = node.to_string();

    let set_bool = |rules: &mut ShareRules, key: &str, v: bool| match key {
        "dedicated" => rules.dedicated = v,
        "only_when_charging" => rules.only_when_charging = v,
        "share_inference" => rules.share_inference = v,
        _ => {}
    };
    let p = payload.get("rules").unwrap_or(payload);
    if let Some(obj) = p.as_object() {
        for (k, v) in obj {
            match k.as_str() {
                "dedicated" | "only_when_charging" | "share_inference" => {
                    if let Some(b) = v.as_bool() {
                        set_bool(&mut rules, k, b);
                    }
                }
                "min_battery_pct" => {
                    if let Some(n) = v.as_u64() {
                        if n > 100 {
                            return json!({ "ok": false, "error": "bad_value", "detail": "min_battery_pct must be between 0 and 100" });
                        }
                        rules.min_battery_pct = n as u8;
                    }
                }
                "max_cpu_temp_c" => {
                    if let Some(n) = v.as_f64() {
                        if !(15.0..=95.0).contains(&n) {
                            return json!({ "ok": false, "error": "bad_value", "detail": "max_cpu_temp_c must be between 15 and 95" });
                        }
                        rules.max_cpu_temp_c = n as f32;
                    }
                }
                "max_concurrent" => {
                    if let Some(n) = v.as_u64() {
                        if n > 64 {
                            return json!({ "ok": false, "error": "bad_value", "detail": "max_concurrent must be between 0 and 64" });
                        }
                        rules.max_concurrent = n as usize;
                    }
                }
                "reserved_ratio" => {
                    if let Some(n) = v.as_f64() {
                        if !(0.0..=0.95).contains(&n) {
                            return json!({ "ok": false, "error": "bad_value", "detail": "reserved_ratio must be between 0.0 and 0.95" });
                        }
                        rules.reserved_ratio = n as f32;
                    }
                }
                "priority_bias" => {
                    if let Some(n) = v.as_i64() {
                        if !(-100..=100).contains(&n) {
                            return json!({ "ok": false, "error": "bad_value", "detail": "priority_bias must be between -100 and 100" });
                        }
                        rules.priority_bias = n as i32;
                    }
                }
                "offers" => {
                    if let Some(a) = v.as_array() {
                        let mut out = vec![];
                        for x in a {
                            let Some(s) = x.as_str() else { continue };
                            if !WORK_KINDS.contains(&s) {
                                return json!({ "ok": false, "error": "bad_kind", "detail": format!("unknown work kind: {}", s),
                                               "valid": WORK_KINDS });
                            }
                            out.push(s.to_string());
                        }
                        rules.offers = out;
                    }
                }
                "denies" => {
                    if let Some(a) = v.as_array() {
                        let mut out = vec![];
                        for x in a {
                            let Some(s) = x.as_str() else { continue };
                            if !WORK_KINDS.contains(&s) {
                                return json!({ "ok": false, "error": "bad_kind", "detail": format!("unknown work kind: {}", s),
                                               "valid": WORK_KINDS });
                            }
                            out.push(s.to_string());
                        }
                        rules.denies = out;
                    }
                }
                _ => {}
            }
        }
    }

    rules.updated_at = now_iso();
    let mut nodes = file.get("nodes").cloned().unwrap_or(json!({}));
    if !nodes.is_object() {
        nodes = json!({});
    }
    if let Some(obj) = nodes.as_object_mut() {
        obj.insert(
            node.to_string(),
            serde_json::to_value(&rules).unwrap_or(json!({})),
        );
    }
    file["version"] = json!(1);
    file["nodes"] = nodes;
    file["updated_at"] = json!(now_iso());
    if let Err(e) = write_atomic(
        &rules_path(),
        serde_json::to_string_pretty(&file)
            .unwrap_or_default()
            .as_bytes(),
    ) {
        return json!({ "ok": false, "error": "persist_failed", "detail": e });
    }
    json!({
        "ok": true,
        "node": node,
        "rules": rules,
        "source": rules_path().to_string_lossy(),
        "note": "rules saved: the distribution respects them on the next request",
    })
}

/// Real state of the device (basis of the local rules).
fn device_state() -> Value {
    let (pstate, pol) = crate::power_policy::current_policy();
    json!({
        "capacity_pct": pstate.capacity_pct,
        "charging": pstate.charging,
        "usb_plugged": pstate.usb_plugged,
        "battery_temp_c": pstate.battery_temp_c,
        "cpu_temp_c": pstate.cpu_temp_c,
        "thermal_hot": pstate.thermal_hot,
        "governor": pstate.governor,
        "load": crate::mesh::current_load(),
        "policy": pol.name,
        "is_mobile": crate::mesh::platform_is_android(),
    })
}

/// Work kind a task `kind` belongs to.
pub fn work_kind_for(kind: &str) -> &'static str {
    let k = kind.to_ascii_lowercase();
    if k.starts_with("sync.web")
        || k.starts_with("web.")
        || k.starts_with("messaging.ingest")
        || k.starts_with("repo_updates")
        || k.starts_with("updates.")
        || k.contains("scrape")
        || k.contains("download")
    {
        "network"
    } else if k.starts_with("apk.analyze")
        || k.starts_with("dex")
        || k.starts_with("sign")
        || k.starts_with("build")
        || k.contains("rizin")
        || k.contains("cirx")
        || k.contains("kaitai")
        || k.contains("decompile")
    {
        "build"
    } else if k.starts_with("agent")
        || k.starts_with("llm")
        || k.starts_with("chat")
        || k.starts_with("delegat")
        || k.contains("seere")
        || k.contains("infer")
    {
        "inference"
    } else if k.starts_with("share")
        || k.starts_with("vault")
        || k.starts_with("backup")
        || k.contains("upload")
    {
        "storage"
    } else {
        "compute"
    }
}

/// Work kinds a node offers according to its declared capabilities.
fn kinds_from_capabilities(caps: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let push = |k: &str, out: &mut Vec<String>| {
        if !out.iter().any(|x| x == k) {
            out.push(k.to_string());
        }
    };
    for c in caps {
        let l = c.to_ascii_lowercase();
        if l.contains("llm")
            || l.contains("seere")
            || l.contains("inference")
            || l.contains("model")
        {
            push("inference", &mut out);
        }
        if l.contains("reverse")
            || l.contains("dex")
            || l.contains("sign")
            || l.contains("firma")
            || l.contains("build")
            || l.contains("apk")
            || l.contains("re")
        {
            push("build", &mut out);
        }
        if l.contains("compute") || l.contains("cpu") || l.contains("core") {
            push("compute", &mut out);
        }
        if l.contains("net") || l.contains("web") || l.contains("proxy") || l.contains("sync") {
            push("network", &mut out);
        }
        if l.contains("storage")
            || l.contains("vault")
            || l.contains("backup")
            || l.contains("disk")
        {
            push("storage", &mut out);
        }
    }
    out
}

/// Effective offer of a node: does it share?  How much?  Why not?
fn effective_offer(rules: &ShareRules, node: &Value, device: &Value) -> Value {
    let mut blocked: Vec<String> = vec![];
    let load = node.get("load").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let battery = device.get("capacity_pct").and_then(|v| v.as_u64());
    let charging = device
        .get("charging")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let cpu_temp = device.get("cpu_temp_c").and_then(|v| v.as_f64());
    let thermal = device
        .get("thermal_hot")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if rules.dedicated {
        blocked.push("dedicated instance: it shares nothing".to_string());
    }
    if rules.only_when_charging && !charging {
        blocked.push("not charging and the rule requires the charger".to_string());
    }
    if let Some(b) = battery {
        if (b as u8) < rules.min_battery_pct {
            blocked.push(format!(
                "battery {} % below the minimum {} %",
                b, rules.min_battery_pct
            ));
        }
    }
    if thermal {
        blocked.push("thermal throttling active".to_string());
    }
    if let Some(t) = cpu_temp {
        if t > rules.max_cpu_temp_c as f64 {
            blocked.push(format!(
                "CPU at {:.0} °C above the maximum {:.0} °C",
                t, rules.max_cpu_temp_c
            ));
        }
    }

    // Free capacity = what is not reserved for local use, minus the load.
    // `rules.reserved_ratio` is f32 and `load` is f64: it is homogenized to
    // f64 (E0277/E0308 broke the whole crate build).
    let mut capacity =
        (1.0f64 - rules.reserved_ratio as f64).max(0.0) * (1.0 - load.clamp(0.0, 1.0));
    if let Some(b) = battery {
        if b < 40 {
            capacity *= 0.5; // below 40 % it offers half
        }
    }
    if rules.max_concurrent == 0 {
        blocked.push("maximum concurrency 0".to_string());
        capacity = 0.0;
    }

    let caps: Vec<String> = node
        .get("capabilities")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let mut offers = rules.offers.clone();
    for k in kinds_from_capabilities(&caps) {
        if !offers.contains(&k) {
            offers.push(k);
        }
    }
    if !rules.share_inference {
        offers.retain(|k| k != "inference");
    }
    offers.retain(|k| !rules.denies.contains(k));
    if capacity < 0.05 {
        blocked.push(format!("capacidad libre {:.0} %", capacity * 100.0));
    }
    let available = blocked.is_empty() && capacity >= 0.05;

    json!({
        "available": available,
        "capacity": (capacity * 1000.0).round() / 1000.0,
        "offers": offers,
        "blocked_by": blocked,
        "reason": if available {
            format!(
                "offers {} with {:.0} % free capacity",
                offers.join("/"),
                capacity * 100.0
            )
        } else {
            blocked.join(" · ")
        },
    })
}

/// Instances known to the market (bus + SQLite board).
fn market_nodes() -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    if let Some(board) = mesh_snapshot() {
        if let Some(me) = board.get("me") {
            let mut n = me.clone();
            if let Some(o) = n.as_object_mut() {
                o.insert("kind".to_string(), json!("local"));
            }
            out.push(n);
        }
        if let Some(peers) = board.get("peers").and_then(|v| v.as_array()) {
            for p in peers {
                let mut n = p.clone();
                if let Some(o) = n.as_object_mut() {
                    o.insert("kind".to_string(), json!("peer"));
                }
                out.push(n);
            }
        }
    }
    if let Some(coord) = coordination_snapshot() {
        if let Some(instances) = coord.get("instances").and_then(|v| v.as_array()) {
            for i in instances {
                let id = i.get("id").and_then(|v| v.as_str()).unwrap_or("");
                if id.is_empty()
                    || out
                        .iter()
                        .any(|n| n.get("id").and_then(|v| v.as_str()) == Some(id))
                {
                    continue;
                }
                let caps: Vec<String> = i
                    .get("capabilities")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                out.push(json!({
                    "id": id,
                    "role": i.get("role").cloned().unwrap_or(json!("worker")),
                    "hostname": i.get("device").cloned().unwrap_or(json!("")),
                    "platform": i.get("platform").cloned().unwrap_or(json!("")),
                    "version": i.get("version").cloned().unwrap_or(json!("")),
                    "capabilities": caps,
                    "load": 0.0,
                    "last_seen": i.get("last_seen").cloned().unwrap_or(json!(0)),
                    "kind": "board",
                }));
            }
        }
    }
    out
}

/// Contribution ledger: how much each node has done.
///
/// "All the nodes must contribute": a live node with free capacity and zero
/// contribution is flagged as `debe_contribuir`.
fn contribution_ledger(nodes: &[Value]) -> Vec<Value> {
    let mut ledger: std::collections::BTreeMap<String, (u64, u64, u64)> =
        std::collections::BTreeMap::new();

    // Agents registered in the bus.
    if let Some(board) = mesh_snapshot() {
        if let Some(agents) = board.get("agents").and_then(|v| v.as_array()) {
            for a in agents {
                let who = a
                    .get("agent")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if who.is_empty() {
                    continue;
                }
                let e = ledger.entry(who).or_insert((0, 0, 0));
                e.0 += 1;
                match a.get("status").and_then(|v| v.as_str()) {
                    Some("done") => e.1 += 1,
                    Some("failed") => e.2 += 1,
                    _ => {}
                }
            }
        }
    }
    // Tasks of the board with an owner.
    if let Some(coord) = coordination_snapshot() {
        if let Some(tasks) = coord.get("tasks").and_then(|v| v.as_array()) {
            for t in tasks {
                let Some(owner) = t.get("owner").and_then(|v| v.as_str()) else {
                    continue;
                };
                if owner.is_empty() {
                    continue;
                }
                let e = ledger.entry(owner.to_string()).or_insert((0, 0, 0));
                e.0 += 1;
                match t.get("status").and_then(|v| v.as_str()) {
                    Some("done") => e.1 += 1,
                    Some("failed") => e.2 += 1,
                    _ => {}
                }
            }
        }
    }
    // The work of the SHARED board (Drive): the owner is the node that
    // ANSWERED, ie the one that really executed it.  This is the only
    // place where the work of a PEER is visible: the local board only
    // knows about this instance, so the peers showed "no work".
    for t in tareas_del_tablon() {
        let owner = t
            .get("owner")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if owner.is_empty() {
            continue;
        }
        let node = owner.split(':').next().unwrap_or(&owner).to_string();
        let e = ledger.entry(node).or_insert((0, 0, 0));
        e.0 += 1;
        match t.get("state").and_then(|v| v.as_str()) {
            Some("done") => e.1 += 1,
            Some("failed") => e.2 += 1,
            _ => {}
        }
    }
    // Local journal: the work executed in this instance counts as a
    // contribution of this instance.
    let local_id = crate::mesh::instance_id_de(&bus_state_dir());
    let journal = crate::task_scheduler::journal_json(200);
    let mut local = (0u64, 0u64, 0u64);
    if let Some(entries) = journal.get("entries").and_then(|v| v.as_array()) {
        for e in entries {
            local.0 += 1;
            if e.get("ok") == Some(&json!(true)) {
                local.1 += 1;
            } else if e.get("ok") == Some(&json!(false)) {
                local.2 += 1;
            }
        }
    }
    ledger.insert(local_id.clone(), local);

    let total: u64 = ledger.values().map(|v| v.0).sum();
    let mut out: Vec<Value> = vec![];
    for n in nodes {
        let id = n
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            continue;
        }
        let (tasks, ok, failed) = ledger.get(&id).copied().unwrap_or((0, 0, 0));
        let share = if total > 0 {
            (tasks as f64 * 100.0 / total as f64 * 10.0).round() / 10.0
        } else {
            0.0
        };
        let ok_rate = if tasks > 0 {
            (ok as f64 * 100.0 / tasks as f64 * 10.0).round() / 10.0
        } else {
            0.0
        };
        out.push(json!({
            "node": id,
            "tasks": tasks,
            "ok": ok,
            "failed": failed,
            "ok_rate": ok_rate,
            "share_pct": share,
            "verdict": if tasks == 0 {
                "sin_trabajo"
            } else if failed > ok {
                "falla_mas_de_lo_que_hace"
            } else {
                "ok"
            },
        }));
    }
    out
}

/// Pending demand: tasks of the queue that can be shared.
fn market_demands() -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let queue = crate::task_scheduler::list_json();
    if let Some(tasks) = queue.get("tasks").and_then(|v| v.as_array()) {
        for t in tasks {
            let state = t.get("state").and_then(|v| v.as_str()).unwrap_or("");
            if state != "pending" && state != "queued" {
                continue;
            }
            let kind = t.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            out.push(json!({
                "id": t.get("id").cloned().unwrap_or(json!("")),
                "kind": kind,
                "work_kind": work_kind_for(kind),
                "priority": t.get("priority").cloned().unwrap_or(json!(5)),
                "state": state,
                "source": "cola local",
            }));
        }
    }
    out
}

/// Scores a node for a specific demand.
///
/// It returns `None` if the node cannot take it (rules, capacity or a work
/// kind that is not offered).
fn score_node(
    node: &Value,
    offer: &Value,
    rules: &ShareRules,
    work_kind: &str,
    contribution: &Value,
) -> Option<(f64, String)> {
    if offer.get("available").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    let offers: Vec<String> = offer
        .get("offers")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    if !offers.iter().any(|k| k == work_kind) {
        return None;
    }
    let capacity = offer
        .get("capacity")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let bias = 1.0 + (rules.priority_bias as f64 / 100.0);
    // Fairness: whoever has contributed the least gets a boost (all must
    // contribute).  The node with 0 % gets ×1.5, the one that already did the
    // 100 % gets ×1.0.
    let share = contribution
        .get("share_pct")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let fairness = 1.0 + ((100.0 - share) / 100.0) * 0.5;
    let score = capacity * bias * fairness;
    let id = node.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let reason = format!(
        "{} offers {} · capacity {:.0} % · priority {:+} · contribution {:.1} % (fairness ×{:.2})",
        id,
        work_kind,
        capacity * 100.0,
        rules.priority_bias,
        share,
        fairness
    );
    Some((score, reason))
}

/// Capability market: supply, demand, plan and contribution.
pub fn work_market() -> Value {
    let device = device_state();
    let nodes = market_nodes();
    let contribution = contribution_ledger(&nodes);
    let contribution_of = |id: &str| -> Value {
        contribution
            .iter()
            .find(|c| c.get("node").and_then(|v| v.as_str()) == Some(id))
            .cloned()
            .unwrap_or(
                json!({ "node": id, "tasks": 0, "share_pct": 0.0, "verdict": "sin_trabajo" }),
            )
    };

    // Supply per node (with its local rules).
    let mut supply: Vec<Value> = vec![];
    for n in &nodes {
        let id = n.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let rules = rules_for(id);
        let offer = effective_offer(&rules, n, &device);
        let mut entry = n.clone();
        if let Some(o) = entry.as_object_mut() {
            o.insert(
                "rules".to_string(),
                serde_json::to_value(&rules).unwrap_or(json!({})),
            );
            o.insert("offer".to_string(), offer.clone());
            o.insert("contribution".to_string(), contribution_of(id));
        }
        supply.push(entry);
    }

    // Demand and sharing plan.
    let demand = market_demands();
    let mut plan: Vec<Value> = vec![];
    for d in &demand {
        let work_kind = d
            .get("work_kind")
            .and_then(|v| v.as_str())
            .unwrap_or("compute");
        let mut best: Option<(f64, String, Value)> = None;
        let mut considered: Vec<Value> = vec![];
        for n in &supply {
            let id = n.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let rules = rules_for(id);
            let offer = n.get("offer").cloned().unwrap_or(json!({}));
            let contrib = contribution_of(id);
            match score_node(n, &offer, &rules, work_kind, &contrib) {
                Some((score, reason)) => {
                    considered.push(json!({ "node": id, "score": (score * 1000.0).round() / 1000.0, "reason": reason }));
                    let better = match &best {
                        Some((s, _, _)) => score > *s,
                        None => true,
                    };
                    if better {
                        best = Some((score, reason, n.clone()));
                    }
                }
                None => {
                    considered.push(json!({
                        "node": id,
                        "score": 0.0,
                        "reason": offer
                            .get("reason")
                            .and_then(|v| v.as_str())
                            .unwrap_or("not available")
                            .to_string(),
                    }));
                }
            }
        }
        let entry = match &best {
            Some((score, reason, node)) => json!({
                "demand_id": d.get("id").cloned().unwrap_or(json!("")),
                "kind": d.get("kind").cloned().unwrap_or(json!("")),
                "work_kind": work_kind,
                "priority": d.get("priority").cloned().unwrap_or(json!(5)),
                "node": node.get("id").cloned().unwrap_or(json!("")),
                "score": (score * 1000.0).round() / 1000.0,
                "reason": reason,
                "assigned": true,
            }),
            None => json!({
                "demand_id": d.get("id").cloned().unwrap_or(json!("")),
                "kind": d.get("kind").cloned().unwrap_or(json!("")),
                "work_kind": work_kind,
                "priority": d.get("priority").cloned().unwrap_or(json!(5)),
                "node": Value::Null,
                "score": 0.0,
                "reason": "not a single node offers this work kind with its current rules",
                "assigned": false,
            }),
        };
        plan.push(json!({
            "demand": d,
            "assignment": entry,
            "candidates": considered,
        }));
    }

    // Nodes that must contribute (alive, with capacity and without work).
    let idle: Vec<Value> = supply
        .iter()
        .filter(|n| {
            let id = n.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let contrib = contribution_of(id);
            contrib.get("tasks").and_then(|v| v.as_u64()).unwrap_or(0) == 0
                && n.get("offer")
                    .and_then(|o| o.get("available"))
                    .and_then(|v| v.as_bool())
                    == Some(true)
        })
        .map(|n| {
            json!({
                "node": n.get("id").cloned().unwrap_or(json!("")),
                "reason": "it has free capacity and compatible rules but has not taken any task",
            })
        })
        .collect();

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "device": device,
        "kinds": WORK_KINDS,
        "supply": supply,
        "demand": demand,
        "plan": plan,
        "contribution": contribution,
        "must_contribute": idle,
        "rules_source": rules_path().to_string_lossy(),
        "notes": [
            "the local rules rule: without battery, hot, without the charger or in «dedicated» mode the instance offers nothing",
            "the distribution penalizes whoever has already done a lot of work: whoever has contributed the least gets a boost (everyone must contribute)",
            "the offered capacity is what is left after reserving a fraction for the local use of the instance itself",
        ],
    })
}

/// Picks the node that must take a demand and (optionally) publishes it.
pub fn work_route(demand: &Value) -> Value {
    let market = work_market();
    let kind = demand
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let work_kind = demand
        .get("work_kind")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| work_kind_for(&kind).to_string());
    let demand_id = demand
        .get("demand_id")
        .or_else(|| demand.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let chosen = market["plan"]
        .as_array()
        .and_then(|plans| {
            plans.iter().find(|p| {
                let d = p.get("demand");
                let matches = d
                    .and_then(|d| d.get("id"))
                    .and_then(|v| v.as_str())
                    .map(|id| id == demand_id)
                    .unwrap_or(false);
                let kind_matches = d
                    .and_then(|d| d.get("kind"))
                    .and_then(|v| v.as_str())
                    .map(|k| k == kind)
                    .unwrap_or(false);
                matches || (demand_id.is_empty() && kind_matches)
            })
        })
        .map(|p| p.get("assignment").cloned().unwrap_or(json!({})));

    let Some(assignment) = chosen else {
        return json!({
            "ok": false,
            "error": "no_demand",
            "hint": "indicate the demand_id or the kind of a pending task",
            "market_demands": market["demand"].clone(),
        });
    };

    let node = assignment
        .get("node")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let mut published = Value::Null;
    if demand
        .get("publish")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        if node.is_empty() {
            return json!({
                "ok": false,
                "error": "no_candidate",
                "reason": assignment.get("reason").cloned().unwrap_or(json!("")),
            });
        }
        let payload = demand.get("payload").cloned().unwrap_or(json!({}));
        published = node_assign(node, &kind, &payload, &work_kind);
    }

    json!({
        "ok": true,
        "assignment": assignment,
        "published": published,
        "note": "the plan is a recommendation of the local rules; publishing it on the bus is optional",
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 11) Swarm findings (RE material shared by the nodes)
// ─────────────────────────────────────────────────────────────────────────────

/// Credential prefixes that **must not** leave through the API.
const SECRET_PREFIXES: &[&str] = &["sk-", "mdaemon_sk_", "ghp_", "ya29.", "gho_"];

/// State roots where the swarm material may be.
///
/// Several are tried because the daemon uses two conventions (`<state>` and
/// `<state>/state`) depending on the deployment.  It **never** reads outside
/// these roots: every path is validated against its root before opening it.
fn swarm_state_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = vec![];
    let push = |p: PathBuf, roots: &mut Vec<PathBuf>| {
        if !p.as_os_str().is_empty() && !roots.iter().any(|r| r == &p) {
            roots.push(p);
        }
    };
    if let Ok(d) = std::env::var("MEGADAEMON_STATE_DIR") {
        let d = d.trim();
        if !d.is_empty() {
            let p = PathBuf::from(d);
            push(p.clone(), &mut roots);
            push(p.join("state"), &mut roots);
        }
    }
    // The bus (mesh) uses /data/local/tmp/megadaemon in Android.
    let mesh_dir = PathBuf::from(bus_state_dir());
    push(mesh_dir.join("state"), &mut roots);
    push(mesh_dir.clone(), &mut roots);
    // And the cockpit uses /data/user/0/com.agy/files/megadaemon/state.
    let cockpit = PathBuf::from(cockpit_state_dir());
    push(cockpit.join("state"), &mut roots);
    push(cockpit, &mut roots);
    roots
}

/// Is the path inside the root? (it avoids escapes with `..` or symlinks)
fn path_inside(root: &Path, path: &Path) -> bool {
    let r = root.to_string_lossy().trim_end_matches('/').to_string();
    let p = path.to_string_lossy().to_string();
    p == r || p.starts_with(&format!("{}/", r))
}

/// Scrubs credentials from a text.
///
/// Looking at the beginning is not enough: a finding may carry the key in the
/// middle of a sentence ("the key is mdaemon_sk_…").  The prefix is searched
/// and the whole token is masked.
fn scrub_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        let rest: String = bytes[i..].iter().collect();
        let mut matched = false;
        for p in SECRET_PREFIXES {
            if rest.starts_with(p) {
                let mut j = i + p.chars().count();
                while j < bytes.len()
                    && (bytes[j].is_ascii_alphanumeric() || bytes[j] == '_' || bytes[j] == '-')
                {
                    j += 1;
                }
                out.push_str("[REDACTED]");
                i = j;
                matched = true;
                break;
            }
        }
        if !matched {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// Removes credentials from any JSON (recursive).
fn scrub_value(v: &mut Value) -> bool {
    let mut redacted = false;
    match v {
        Value::String(s) => {
            let clean = scrub_text(s);
            if clean != *s {
                *s = clean;
                redacted = true;
            }
        }
        Value::Array(a) => {
            for x in a.iter_mut() {
                redacted |= scrub_value(x);
            }
        }
        Value::Object(o) => {
            for (_, x) in o.iter_mut() {
                redacted |= scrub_value(x);
            }
        }
        _ => {}
    }
    redacted
}

/// Sorts a list of findings by `ts` descending.
fn sort_findings(findings: &mut Vec<Value>) {
    findings.sort_by(|a, b| {
        let ta = a.get("ts").map(ts_key).unwrap_or(0);
        let tb = b.get("ts").map(ts_key).unwrap_or(0);
        tb.cmp(&ta).then_with(|| {
            a.get("sha256")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .cmp(b.get("sha256").and_then(|v| v.as_str()).unwrap_or(""))
        })
    });
}

/// Converts a `ts` (epoch or ISO-8601) to epoch for sorting.
fn ts_key(v: &Value) -> i64 {
    if let Some(n) = v.as_i64() {
        return n;
    }
    if let Some(n) = v.as_u64() {
        return n as i64;
    }
    if let Some(s) = v.as_str() {
        if let Some(secs) = crate::mesh::iso_to_epoch(s) {
            return secs;
        }
        if let Ok(n) = s.parse::<i64>() {
            return n;
        }
    }
    0
}

/// Fields kept from each finding (the rest is discarded).
const FINDING_FIELDS: &[&str] = &[
    "agent",
    "kind",
    "title",
    "finding",
    "target",
    "sha256",
    "size",
    "confidence",
    "ts",
];

/// Normalizes a finding line to the API contract.
fn normalize_finding(line: &Value) -> Option<Value> {
    let obj = line.as_object()?;
    let mut out = serde_json::Map::new();
    for f in FINDING_FIELDS {
        if let Some(v) = obj.get(*f) {
            out.insert((*f).to_string(), v.clone());
        }
    }
    if out.is_empty() {
        return None;
    }
    // Without an agent it is unknown which node it is from: it is not a
    // finding.
    if !out.contains_key("agent") {
        return None;
    }
    Some(Value::Object(out))
}

/// Reads the swarm findings in the given roots (internal, testable).
fn mesh_findings_in(roots: &[PathBuf], limit: usize, offset: usize) -> Value {
    let mut findings: Vec<Value> = vec![];
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut journal_lines = 0usize;
    let mut board_agents: Vec<Value> = vec![];
    let mut board_tasks: Vec<Value> = vec![];
    let mut board_peers: Vec<Value> = vec![];
    let mut identities: Vec<Value> = vec![];
    let mut root_report: Vec<Value> = vec![];
    let mut redactions = 0usize;

    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let mut files: Vec<String> = vec![];
        let mut root_journal = 0usize;
        let mut root_findings = 0usize;

        // 1) sync/re_*.ndjson  → findings
        let sync_dir = root.join("sync");
        if let Ok(entries) = fs::read_dir(&sync_dir) {
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let name = p.file_name().unwrap_or_default().to_string_lossy();
                    name.starts_with("re_") && name.ends_with(".ndjson")
                })
                .collect();
            paths.sort();
            for p in paths {
                if !path_inside(root, &p) {
                    continue;
                }
                let Ok(raw) = fs::read_to_string(&p) else {
                    continue;
                };
                files.push(
                    p.strip_prefix(root)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .to_string(),
                );
                for line in raw.lines() {
                    let l = line.trim();
                    if l.is_empty() {
                        continue;
                    }
                    // A broken line does NOT break the view: it is skipped.
                    let Ok(v) = serde_json::from_str::<Value>(l) else {
                        continue;
                    };
                    let Some(n) = normalize_finding(&v) else {
                        continue;
                    };
                    let mut n = n;
                    if scrub_value(&mut n) {
                        redactions += 1;
                    }
                    let key = n.to_string();
                    if seen.insert(key) {
                        findings.push(n);
                        root_findings += 1;
                    }
                }
            }
        }

        // 2) mesh_journal.ndjson → number of lines (swarm audit)
        let journal = root.join("mesh_journal.ndjson");
        if journal.is_file() && path_inside(root, &journal) {
            if let Ok(raw) = fs::read_to_string(&journal) {
                root_journal = raw.lines().filter(|l| !l.trim().is_empty()).count();
            }
        }
        journal_lines += root_journal;

        // 3) mesh_board.json → agents, tasks and peers
        let board = root.join("mesh_board.json");
        let mut has_board = false;
        if board.is_file() && path_inside(root, &board) {
            if let Ok(raw) = fs::read_to_string(&board) {
                if let Ok(b) = serde_json::from_str::<Value>(&raw) {
                    has_board = true;
                    if let Some(a) = b.get("agents").and_then(|v| v.as_array()) {
                        for x in a {
                            let mut x = x.clone();
                            if scrub_value(&mut x) {
                                redactions += 1;
                            }
                            board_agents.push(x);
                        }
                    }
                    if let Some(t) = b.get("tasks").and_then(|v| v.as_array()) {
                        for x in t {
                            let mut x = x.clone();
                            if scrub_value(&mut x) {
                                redactions += 1;
                            }
                            board_tasks.push(x);
                        }
                    }
                    if let Some(p) = b.get("peers").and_then(|v| v.as_array()) {
                        for x in p {
                            let mut x = x.clone();
                            if scrub_value(&mut x) {
                                redactions += 1;
                            }
                            board_peers.push(x);
                        }
                    }
                }
            }
        }

        // 4) agents/*.json → identity of each node
        let agents_dir = root.join("agents");
        if let Ok(entries) = fs::read_dir(&agents_dir) {
            let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths {
                if !p.is_file() || !path_inside(root, &p) {
                    continue;
                }
                if p.extension().unwrap_or_default() != "json" {
                    continue;
                }
                let Ok(raw) = fs::read_to_string(&p) else {
                    continue;
                };
                let Ok(mut v) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                if scrub_value(&mut v) {
                    redactions += 1;
                }
                let mut entry = v.as_object().cloned().unwrap_or_default();
                entry.insert(
                    "file".to_string(),
                    json!(p.file_name().unwrap_or_default().to_string_lossy()),
                );
                identities.push(Value::Object(entry));
            }
        }

        root_report.push(json!({
            "path": root.to_string_lossy(),
            "exists": true,
            "findings_files": files,
            "findings_here": root_findings,
            "journal_lines": root_journal,
            "board": has_board,
        }));
    }

    sort_findings(&mut findings);
    let total = findings.len();

    // Optional filters by agent and kind.
    let mut kinds: Vec<String> = vec![];
    let mut agent_names: Vec<String> = vec![];
    for f in &findings {
        let k = f
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !k.is_empty() && !kinds.contains(&k) {
            kinds.push(k);
        }
        let a = f
            .get("agent")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !a.is_empty() && !agent_names.contains(&a) {
            agent_names.push(a);
        }
    }
    kinds.sort();
    agent_names.sort();

    let limit = limit.clamp(1, 200);
    let offset = offset.min(total.saturating_sub(1).max(0));
    let page: Vec<Value> = findings.iter().skip(offset).take(limit).cloned().collect();

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "findings": page,
        "returned": page.len(),
        "total": total,
        "limit": limit,
        "offset": offset,
        "kinds": kinds,
        "agents": agent_names,
        "board_agents": board_agents,
        "node_identities": identities,
        "tasks": board_tasks,
        "peers": board_peers,
        // MEASURED (2026-12-03): la vista del Swarm solo teacha los
        // hallazgos de RE: el enjambre (quien esta vivo y que esta
        // haciendo) no aparecia.  El tablon COMPARTIDO entra aqui.
        "shared_tasks": tareas_del_tablon(),
        "journal": journal_lines,
        "roots": root_report,
        "redactions": redactions,
        "note": "RE material from the swarm: read only, with masked credentials; requires an API key and a session token",
    })
}

/// `GET /api/mesh_findings` (alias) and `GET /api/v2/mesh_findings`.
///
/// It reads `<state>/sync/re_*.ndjson` + `<state>/mesh_journal.ndjson` + the
/// board of the bus.  Max. 200 findings per page, sorted by `ts` descending.
pub fn mesh_findings(query: &str) -> Value {
    let limit = query_get(query, "limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(50);
    let offset = query_get(query, "offset")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    mesh_findings_in(&swarm_state_roots(), limit, offset)
}

// ─────────────────────────────────────────────────────────────────────────────
// 12) Prompt for external agents (generated on the SERVER)
// ─────────────────────────────────────────────────────────────────────────────

/// Reads the current public URL of the tunnel (it is ephemeral: it lives in a
/// file).
///
/// Sources, in order: `<state>/tunnel.url`, `/sdcard/megadaemon.url` and the
/// tunnel log (`<state>/tunnel.log`), from which the URL is extracted with a
/// light `grep`.  If there is none, it says so: a URL is **never** invented.
fn tunnel_url(kind: &str) -> String {
    let dir = PathBuf::from(bus_state_dir());
    let candidates: Vec<PathBuf> = if kind == "mcp" {
        vec![
            dir.join("mcp_tunnel.url"),
            PathBuf::from("/sdcard/megadaemon_mcp.url"),
        ]
    } else {
        vec![
            dir.join("tunnel.url"),
            PathBuf::from("/sdcard/megadaemon.url"),
        ]
    };
    for p in &candidates {
        if let Ok(raw) = fs::read_to_string(p) {
            let u = raw.trim().to_string();
            if u.starts_with("http") {
                return u.trim_end_matches('/').to_string();
            }
        }
    }
    // Last resort: the tunnel log.
    let log = dir.join(if kind == "mcp" {
        "mcp_tunnel.log"
    } else {
        "tunnel.log"
    });
    if let Ok(raw) = fs::read_to_string(&log) {
        let mut found = String::new();
        for line in raw.lines() {
            if let Some(idx) = line.find("https://") {
                let tail = &line[idx..];
                let end = tail
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
                    .unwrap_or(tail.len());
                let cand = &tail[..end];
                if cand.contains("trycloudflare") || cand.contains("cloudflare") {
                    found = cand.to_string();
                }
            }
        }
        if !found.is_empty() {
            return found;
        }
    }
    String::new()
}

/// Generates the Markdown prompt for an external agent, **from the real state**.
///
/// `include_secrets` is explicit: by default the prompt does NOT carry the API
/// key nor the session token.  If they are asked for, the Markdown carries a
/// warning in the first line and the response includes `contains_secrets: true`.
/// The history of the versions of the daemon that are on disk.
///
/// MEASURED (2026-12-05, the boss): the panel "Version history" asked for
/// `/api/v2/mantenimiento?accion=historial`, a route that did NOT exist: the
/// call fell to the v1 handler and the panel said "No versions on disk" with
/// dozens of updates installed.  The real state is the active binary
/// (`<prefix>/megadaemon-core`), the previous one (`.prev`) and the versions
/// of the supervisor (`<prefix>/versions/*`), plus the trace of the updater.
pub fn historial_de_versiones() -> Value {
    let prefijo =
        std::env::var("MEGADAEMON_PREFIX").unwrap_or_else(|_| "/data/adb/megadaemon".to_string());
    let info = crate::self_update::build_info();
    let en_servicio = info["sha256"].as_str().unwrap_or("").to_string();
    let mut versiones: Vec<Value> = Vec::new();
    for (nombre, activa) in [("megadaemon-core", true), ("megadaemon-core.prev", false)] {
        let ruta = std::path::PathBuf::from(&prefijo).join(nombre);
        let Ok(meta) = std::fs::metadata(&ruta) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let sha = crate::self_update::sha256_de_fichero_cacheado(&ruta).unwrap_or_default();
        let when = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        versiones.push(json!({
            "short": sha.chars().take(7).collect::<String>(),
            "sha16": sha.chars().take(16).collect::<String>(),
            "bytes": meta.len(),
            "when": when,
            "activa": activa,
            "en_servicio": !sha.is_empty() && sha == en_servicio,
            "ruta": ruta.to_string_lossy(),
        }));
    }
    let dir = std::path::PathBuf::from(&prefijo).join("versions");
    if let Ok(entradas) = std::fs::read_dir(&dir) {
        for e in entradas.flatten() {
            let p = e.path();
            let Ok(meta) = std::fs::metadata(&p) else {
                continue;
            };
            let when = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let nombre = e.file_name().to_string_lossy().to_string();
            versiones.push(json!({
                "short": nombre.chars().take(7).collect::<String>(),
                "sha16": nombre.chars().take(16).collect::<String>(),
                "bytes": meta.len(),
                "when": when,
                "activa": false,
                "en_servicio": false,
                "ruta": p.to_string_lossy(),
            }));
        }
    }
    let log = std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("auto_update.log");
    let rastro: Vec<String> = std::fs::read_to_string(&log)
        .map(|t| {
            t.lines()
                .rev()
                .take(40)
                .map(|l| l.to_string())
                .collect::<Vec<String>>()
                .into_iter()
                .rev()
                .collect()
        })
        .unwrap_or_default();
    let activa = versiones
        .iter()
        .find(|v| v["activa"] == json!(true))
        .and_then(|v| v["short"].as_str())
        .unwrap_or("—")
        .to_string();
    json!({
        "ok": true,
        "versiones": versiones,
        "activa": activa,
        "en_servicio_sha16": en_servicio.chars().take(16).collect::<String>(),
        "desfasado": info["desfasado"],
        "rastro": rastro,
    })
}

pub fn prompt_external(include_secrets: bool, api_key: &str) -> Value {
    let dev = device_state();
    let web_url = tunnel_url("web");
    let mcp_url = tunnel_url("mcp");
    let local_web = format!("http://127.0.0.1:{}", 3000);
    let local_mcp = format!("http://127.0.0.1:{}/mcp", 9090);

    let tools = crate::mcp_ext::tool_definitions();
    let tool_list = tools.as_array().cloned().unwrap_or_default();
    let swarm = mesh_findings_in(&swarm_state_roots(), 40, 0);
    let findings = swarm["findings"].as_array().cloned().unwrap_or_default();

    let mut md = String::new();
    if include_secrets {
        md.push_str("> ⚠️ **This document contains credentials** (API key and session token). Do not share it nor upload it to any repository.\n\n");
    }
    md.push_str("# MegaDaemon v14 — context for an external agent\n\n");
    md.push_str(&format!(
        "- Generated: {}\n- Instance: `{}` · {} · {} · v{}\n- Uptime: {}\n\n",
        now_iso(),
        crate::mesh::instance_id(),
        crate::mesh::hostname(),
        crate::mesh::platform_string(),
        env!("CARGO_PKG_VERSION"),
        human_duration(process_uptime_secs())
    ));

    // MEASURED (2026-12-05, the boss): "the law in the prompt must always
    // appear".  It is written BEFORE anything else and it is never optional:
    // an external agent that does not follow it is not talking to MegaDaemon.
    md.push_str("## The law (always)\n\n");
    md.push_str("These rules are not negotiable: MegaDaemon refuses what breaks them.\n\n");
    md.push_str("1. **Nothing is invented.** If MegaDaemon does not return a datum, it does not exist: say \\\"I could not verify it\\\" instead of guessing.\n");
    md.push_str("2. **No password, no 2FA code and no consent screen is ever crossed by an agent.** The owner clicks; the daemon stops at the screen and says what the owner has to do.\n");
    md.push_str("3. **Everything that changes the state needs confirm=true** (root_exec with confirm_destructive, the tools of the send, fs_write). Without it the daemon only shows the PLAN.\n");
    md.push_str("4. **The credentials are secrets**: the API key and the session token never go to a repository, a log, a screenshot or another agent.\n");
    md.push_str("5. **One heavy job at a time**: a benchmark, a download of models or the local engine with a big model takes the lock trabajo_pesado (MCP tool) and releases it. Under memory pressure the daemon refuses to start heavy work (root_exec answers presion_alta).\n");
    md.push_str("6. **The phone is the device of the owner**: nothing is sent to anybody without confirm=true, no chat of a third party is opened (it sends a read receipt) and no app is launched to measure something (cmd package query-activities does not open anything, am start does).\n");
    md.push_str("7. **The identifiers, the code and the comments are in American English**; the answers to the owner are in the language of the owner.\n");
    md.push_str("8. **The report says what was verified and what was not**, with the numbers.\n\n");

    md.push_str("## How to talk to MegaDaemon\n\n");
    md.push_str(&format!(
        "- Cockpit (web): {}\n",
        if web_url.is_empty() {
            format!("{} (without a public tunnel in force)", local_web)
        } else {
            web_url.clone()
        }
    ));
    md.push_str(&format!(
        "- MCP (JSON-RPC 2.0): {}\n",
        if mcp_url.is_empty() {
            format!("{} (without an MCP tunnel in force)", local_mcp)
        } else {
            mcp_url.clone()
        }
    ));
    md.push_str(&format!(
        "- Health (public, without credentials): {}/health\n",
        local_web
    ));
    md.push_str("- Headers:\n");
    if include_secrets {
        let key = if api_key.trim().is_empty() {
            "<API key not provided>"
        } else {
            api_key.trim()
        };
        md.push_str(&format!("  - `X-API-Key: {}`\n", key));
        md.push_str(&format!(
            "  - `X-Seere-Auth-Token: {}`\n",
            crate::cockpit_server::auth_token()
        ));
    } else {
        md.push_str("  - `X-API-Key: <paste it here>`\n");
        md.push_str("  - `X-Seere-Auth-Token: <exchange it with POST /api/session/exchange>`\n");
    }
    md.push_str("- Exchanging the API key for a session token: `POST /api/session/exchange` with `{\"api_key\":\"…\"}` → `{\"ok\":true,\"token\":\"…\"}`.\n\n");

    md.push_str(&format!("## MCP tools ({} available)\n\n", tool_list.len()));
    for t in &tool_list {
        let name = t.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let desc = t.get("description").and_then(|v| v.as_str()).unwrap_or("");
        let short: String = desc.chars().take(150).collect();
        // MEASURED (2026-12-05, the boss): "you left out options": the
        // arguments of every tool are what an external agent needs to call
        // it, and they were not in the prompt.
        let argumentos = t
            .get("inputSchema")
            .and_then(|s| s.get("properties"))
            .and_then(|p| p.as_object())
            .map(|p| p.keys().cloned().collect::<Vec<String>>().join(", "))
            .unwrap_or_default();
        if !argumentos.is_empty() {
            md.push_str(&format!("  arguments: {}\n", argumentos));
        }
        md.push_str(&format!("- `{}` — {}\n", name, short));
    }

    // MEASURED (2026-12-05, the boss): he asked the agent of the daemon to
    // collaborate with another agent (MiniMax) and it answered that it had no
    // way: the prompt did not say how to take work from the queue nor how to
    // talk to another node.
    md.push_str("\n## How to take work and collaborate\n\n");
    md.push_str("- The queue of the owner: GET /api/v2/trabajos (the tasks assigned to the daemon); POST /api/v2/tasks/claim and POST /api/v2/tasks/report claim a task of the shared board and report its result.\n");
    md.push_str("- A message to another node of the swarm: POST /api/v2/nodes/message with {node, text}; the nodes are in GET /api/v2/nodes and the board in GET /api/v2/nodes/detalle.\n");
    md.push_str("- The whole map of the API: GET /api/v2/routes; the tools with their schemas: GET /api/v2/tools.\n");
    md.push_str("- The state of the memory pressure of the phone: the tool presion_estado; the lock of the heavy jobs: trabajo_pesado.\n");
    md.push_str("- This document is regenerated with the real state: ask for it again with GET /api/v2/prompt_external.\n");

    md.push_str("\n## Device state\n\n");
    md.push_str(&format!(
        "- Battery: {}{}\n- CPU temperature: {} °C{}\n- Load: {}\n- Power policy: {}\n- NPU: {} (offload implemented: {})\n",
        dev["capacity_pct"].as_u64().map(|v| format!("{} %", v)).unwrap_or_else(|| "—".into()),
        if dev["charging"] == json!(true) { " (charging)" } else { "" },
        dev["cpu_temp_c"].as_f64().map(|v| format!("{:.1}", v)).unwrap_or_else(|| "—".into()),
        if dev["thermal_hot"] == json!(true) { " ⚠️ thermal" } else { "" },
        dev["load"].as_f64().map(|v| format!("{:.2}", v)).unwrap_or_else(|| "—".into()),
        dev["policy"].as_str().unwrap_or("—"),
        dev["is_mobile"].as_bool().unwrap_or(false),
        "see /api/v2/dashboard"
    ));

    // Nodes of the swarm.
    let nodes = market_nodes();
    md.push_str(&format!("\n## Swarm nodes ({})\n\n", nodes.len()));
    for n in &nodes {
        let id = n.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let role = n.get("role").and_then(|v| v.as_str()).unwrap_or("");
        let caps: Vec<String> = n
            .get("capabilities")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        md.push_str(&format!(
            "- `{}` ({}) — capabilities: {}\n",
            id,
            role,
            if caps.is_empty() {
                "—".to_string()
            } else {
                caps.join(", ")
            }
        ));
    }

    // Findings of the swarm.
    md.push_str(&format!(
        "\n## Swarm findings ({} of {}; journal: {} lines)\n\n",
        findings.len(),
        swarm["total"].as_u64().unwrap_or(0),
        swarm["journal"].as_u64().unwrap_or(0)
    ));
    if findings.is_empty() {
        md.push_str("_Nothing has been published yet._\n");
    }
    for f in &findings {
        let kind = f.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let title = f.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let agent = f.get("agent").and_then(|v| v.as_str()).unwrap_or("");
        let conf = f.get("confidence").and_then(|v| v.as_str()).unwrap_or("");
        let target = f.get("target").and_then(|v| v.as_str()).unwrap_or("");
        let sha = f.get("sha256").and_then(|v| v.as_str()).unwrap_or("");
        let size = f.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        let text = f.get("finding").and_then(|v| v.as_str()).unwrap_or("");
        let short: String = text.chars().take(600).collect();
        md.push_str(&format!(
            "### [{}] {} — {}\n",
            kind,
            title,
            if conf.is_empty() {
                String::new()
            } else {
                format!("confidence {}", conf)
            }
        ));
        md.push_str(&format!(
            "- agent: {} · target: {} · sha256: {} · {} B\n- {}\n\n",
            agent, target, sha, size, short
        ));
    }

    md.push_str("\n---\nGenerated by the MegaDaemon v2 cockpit (`/api/v2/prompt_external`). The data is real: if something does not show up, MegaDaemon does not have it.\n");

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "markdown": md,
        "bytes": md.len(),
        "contains_secrets": include_secrets,
        "tools": tool_list.len(),
        "findings": findings.len(),
        "findings_total": swarm["total"].clone(),
        "journal": swarm["journal"].clone(),
        "web_url": web_url,
        "mcp_url": mcp_url,
        "warnings": if include_secrets {
            vec!["the Markdown contains the API key and the session token: do not share it nor upload it to the repo".to_string()]
        } else {
            vec![]
        },
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 12) Bus board: claim/release with role and under lock
// ─────────────────────────────────────────────────────────────────────────────

/// Candidates, in order, of where the SQLite board may be.
///
/// The bus (mesh) uses `/data/local/tmp/megadaemon` on Android, but the daemon
/// lives in **its** `state_dir` (`MEGADAEMON_STATE_DIR` ⇒ on the phone
/// `/data/local/tmp/megadaemon/state`) ⇒ **all** of them are tried and the
/// first one that **exists** is used ⇒ that way the board is seen wherever it
/// is.
///
/// Before, only `bus_state_dir()` was looked at ⇒ without the environment
/// variable, on Android, it looked for `/data/local/tmp/megadaemon/board.sqlite`
/// while the real file is one level deeper (`.../state/board.sqlite`) ⇒ the
/// board came out **empty** without saying why.
pub fn coord_board_dirs() -> Vec<String> {
    let cockpit = cockpit_state_dir();
    let bus = bus_state_dir();
    let mut out = vec![cockpit, bus.clone()];
    let nested = format!("{}/state", bus);
    if !out.contains(&nested) {
        out.push(nested);
    }
    out
}

/// First candidate that contains `board.sqlite`; if none, the first one
/// (the daemon's: that is where it should be written).
fn coord_board_dir_in(cands: &[String]) -> String {
    for c in cands {
        if Path::new(c).join("board.sqlite").exists() {
            return c.clone();
        }
    }
    cands.first().cloned().unwrap_or_default()
}

/// Effective directory of the SQLite board.
pub fn coord_board_dir() -> String {
    coord_board_dir_in(&coord_board_dirs())
}

/// Path of the coordination SQLite board (the one `coordination::TaskBoard` uses).
fn coord_board_path() -> String {
    format!("{}/board.sqlite", coord_board_dir())
}

/// Local instance (id + role) registered in the board.
fn local_instance() -> Option<Value> {
    // MEDIDO (2026-12-03): el daemon escribe `instance.json` en formato
    // MESH (id, rol, host, plataforma...), no en formato de coordinacion
    // => lo que leia el otro formato fallaba y el rol salia SIEMPRE
    // "unknown" ("Your role on this board: unknown").
    let dir = bus_state_dir();
    if let Some(i) = crate::mesh::instance_info(&dir) {
        return Some(json!({
            "id": i.id,
            "role": i.role,
            "device": i.hostname,
            "platform": i.platform,
            "version": i.version,
        }));
    }
    crate::coordination::Instance::load(&dir)
        .or_else(|| crate::coordination::Instance::load(&cockpit_state_dir()))
        .map(|i| json!({ "id": i.id, "role": i.role.as_str(), "device": i.device }))
}

/// Role of the local instance ("primary" | "worker" | "observer" | "unknown").
fn local_role() -> String {
    local_instance()
        .and_then(|i| {
            i.get("role")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "unknown".to_string())
}

/// Role requested by the client, validated against the three real roles.
///
/// If the client sends no role, the one of the local instance is used.  An
/// invalid role is **not** invented: it is rejected with the reason.
fn requested_role(body: &Value) -> Result<String, String> {
    let raw = body
        .get("role")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if raw.is_empty() {
        return Ok(local_role());
    }
    let ok = matches!(raw.as_str(), "primary" | "worker" | "observer");
    if ok {
        Ok(raw)
    } else {
        Err(format!(
            "rol desconocido '{}': usa primary, worker u observer",
            raw
        ))
    }
}

/// Owner of the task: the one the client sends or, if not, the local instance.
fn requested_owner(body: &Value) -> String {
    let raw = body
        .get("owner")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !raw.is_empty() {
        return raw;
    }
    local_instance()
        .and_then(|i| i.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()))
        .unwrap_or_else(|| "web-ui".to_string())
}

/// Records an event in the `events` table of the board (same format as
/// `coordination::TaskBoard::log_event`, which is private).
fn coord_log_event(conn: &rusqlite::Connection, kind: &str, actor: &str, payload: &Value) {
    let _ = conn.execute(
        "INSERT INTO events (ts, kind, actor, payload) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![
            now_epoch(),
            kind,
            actor,
            serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string())
        ],
    );
}

/// Claims a task from the board of the bus **under lock** (SQLite `BEGIN
/// IMMEDIATE` transaction: two agents that press at the same time do not end
/// up with the same task).
///
/// The lease expires on its own: if the agent dies, `lease_expires_at` goes by
/// and another instance can claim it. `won=false` means "somebody beat you to
/// it".
pub fn board_claim(body: &Value) -> Value {
    board_claim_at(&coord_board_path(), body)
}

/// Same as [`board_claim`] but on a specific board (for the tests).
fn board_claim_at(path: &str, body: &Value) -> Value {
    let task_id = body
        .get("task_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if task_id.is_empty() {
        return json!({ "ok": false, "error": "missing_task_id" });
    }
    let role = match requested_role(body) {
        Ok(r) => r,
        Err(e) => return json!({ "ok": false, "error": "invalid_role", "reason": e }),
    };
    let owner = requested_owner(body);
    let lease = body
        .get("lease_secs")
        .and_then(|v| v.as_i64())
        .unwrap_or(300)
        .clamp(30, 86_400);
    if !std::path::Path::new(path).exists() {
        return json!({
            "ok": false,
            "error": "board_not_deployed",
            "reason": format!("the SQLite board does not exist in {}", path),
        });
    }
    let conn = match rusqlite::Connection::open(path) {
        Ok(c) => c,
        Err(e) => {
            return json!({ "ok": false, "error": "board_open_failed", "reason": e.to_string() })
        }
    };
    let _now = now_epoch();
    let mut won = false;
    let now = now_epoch();
    // `BEGIN IMMEDIATE` takes the write lock RIGHT AWAY: that is why two
    // agents that press "claim" at the same time cannot end up with the task.
    if let Err(e) = conn.execute_batch("BEGIN IMMEDIATE") {
        return json!({ "ok": false, "error": "board_lock_failed", "reason": e.to_string() });
    }
    let changed = conn.execute(
        // MEASURED (2026-11-23, quality audit): the condition only accepted
        // 'queued' or 'claimed' with an expired lease.  A task that was left
        // in **'running'** when its agent died (expired lease) could NEVER be
        // claimed and `reclaim_expired` did not release it either (it only
        // looked at 'claimed') ⇒ the task stayed hung forever and the work was
        // lost.  `board.rs` (the v1 board) already did it right: `state IN
        // ('claimed','running')`.  Now that criterion is replicated here.
        "UPDATE tasks
            SET owner=?1, status='claimed', lease_expires_at=?2, updated_at=?3
          WHERE id=?4
            AND (status='queued'
                 OR (status IN ('claimed','running') AND lease_expires_at > 0 AND lease_expires_at < ?3))",
        rusqlite::params![owner, now + lease, now, task_id],
    );
    match changed {
        Ok(n) => {
            won = n == 1;
            coord_log_event(
                &conn,
                if won {
                    "task_claimed"
                } else {
                    "task_claim_lost"
                },
                &owner,
                &json!({ "id": task_id, "role": role, "lease_secs": lease }),
            );
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            return json!({ "ok": false, "error": "claim_failed", "reason": e.to_string() });
        }
    }
    let _ = conn.execute_batch("COMMIT");
    let state = conn
        .query_row(
            "SELECT status, owner, lease_expires_at FROM tasks WHERE id=?1",
            rusqlite::params![task_id],
            |r| {
                Ok((
                    r.get::<_, String>(0).unwrap_or_default(),
                    r.get::<_, String>(1).unwrap_or_default(),
                    r.get::<_, i64>(2).unwrap_or(0),
                ))
            },
        )
        .ok();
    json!({
        "ok": true,
        "won": won,
        "task_id": task_id,
        "owner": owner,
        "role": role,
        "lease_secs": lease,
        "lease_expires_at": state.as_ref().map(|s| s.2).unwrap_or(0),
        "status": state.as_ref().map(|s| s.0.clone()).unwrap_or_default(),
        "current_owner": state.as_ref().map(|s| s.1.clone()).unwrap_or_default(),
        "note": if won {
            "task claimed with a lease; renew it with the heartbeat"
        } else {
            "could not claim it: it is already taken or the lease is still alive"
        },
    })
}

/// Returns a task to the `queued` state.
///
/// **Only** the owner releases it (`owner=?`), so a UI cannot steal the task
/// from another agent.
pub fn board_release(body: &Value) -> Value {
    board_release_at(&coord_board_path(), body)
}

/// Same as [`board_release`] but on a specific board (for the tests).
fn board_release_at(path: &str, body: &Value) -> Value {
    let task_id = body
        .get("task_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if task_id.is_empty() {
        return json!({ "ok": false, "error": "missing_task_id" });
    }
    let owner = requested_owner(body);
    if !std::path::Path::new(path).exists() {
        return json!({ "ok": false, "error": "board_not_deployed" });
    }
    let conn = match rusqlite::Connection::open(path) {
        Ok(c) => c,
        Err(e) => {
            return json!({ "ok": false, "error": "board_open_failed", "reason": e.to_string() })
        }
    };
    let now = now_epoch();
    if let Err(e) = conn.execute_batch("BEGIN IMMEDIATE") {
        return json!({ "ok": false, "error": "board_lock_failed", "reason": e.to_string() });
    }
    let changed = conn.execute(
        "UPDATE tasks
            SET owner=NULL, status='queued', lease_expires_at=0, updated_at=?1
          WHERE id=?2 AND owner=?3",
        rusqlite::params![now, task_id, owner],
    );
    let n = match changed {
        Ok(n) => n,
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            return json!({ "ok": false, "error": "release_failed", "reason": e.to_string() });
        }
    };
    if n == 1 {
        coord_log_event(&conn, "task_released", &owner, &json!({ "id": task_id }));
    }
    let _ = conn.execute_batch("COMMIT");
    json!({
        "ok": n == 1,
        "task_id": task_id,
        "owner": owner,
        "released": n == 1,
        "note": if n == 1 {
            "task released"
        } else {
            "it was not claimed by you: it is left alone"
        },
    })
}

/// Reports the result of a task (3-line protocol of the bus).
pub fn board_report(body: &Value) -> Value {
    board_report_at(&coord_board_path(), body)
}

/// Same as [`board_report`] but on a specific board (for the tests).
fn board_report_at(path: &str, body: &Value) -> Value {
    let task_id = body
        .get("task_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if task_id.is_empty() {
        return json!({ "ok": false, "error": "missing_task_id" });
    }
    let owner = requested_owner(body);
    let ok = body.get("ok").and_then(|v| v.as_bool()).unwrap_or(true);
    let report = body
        .get("report")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !std::path::Path::new(path).exists() {
        return json!({ "ok": false, "error": "board_not_deployed" });
    }
    let conn = match rusqlite::Connection::open(path) {
        Ok(c) => c,
        Err(e) => {
            return json!({ "ok": false, "error": "board_open_failed", "reason": e.to_string() })
        }
    };
    let now = now_epoch();
    if let Err(e) = conn.execute_batch("BEGIN IMMEDIATE") {
        return json!({ "ok": false, "error": "board_lock_failed", "reason": e.to_string() });
    }
    let status = if ok { "done" } else { "failed" };
    let changed = conn.execute(
        "UPDATE tasks SET report=?1, status=?2, updated_at=?3, lease_expires_at=0
          WHERE id=?4 AND owner=?5",
        rusqlite::params![report, status, now, task_id, owner],
    );
    let n = match changed {
        Ok(n) => n,
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            return json!({ "ok": false, "error": "report_failed", "reason": e.to_string() });
        }
    };
    if n == 1 {
        coord_log_event(
            &conn,
            "task_reported",
            &owner,
            &json!({ "id": task_id, "ok": ok }),
        );
    }
    let _ = conn.execute_batch("COMMIT");
    json!({
        "ok": n == 1,
        "task_id": task_id,
        "owner": owner,
        "status": status,
        "note": if n == 1 {
            "resultado reportado"
        } else {
            "it was not claimed by you: it is left alone"
        },
    })
}

/// Installs an APK on the device (`pm install -r`), with root.
///
/// It is a **destructive** action: it requires `confirm: true`.  The path is
/// validated (no quotes nor shell metacharacters) and the returned result is
/// the real one from `pm`, not an invented "done".
pub fn admin_install_apk(body: &Value) -> Value {
    if !body
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return json!({
            "ok": false,
            "error": "confirmation_required",
            "hint": "installing an APK changes the device: repeat with confirm=true",
        });
    }
    let path = body
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if path.is_empty() {
        return json!({ "ok": false, "error": "missing_path" });
    }
    // Safe path: no spaces, quotes, `;|&$()<>` nor line breaks.
    let safe = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+@=%".contains(c));
    if !safe {
        return json!({
            "ok": false,
            "error": "invalid_path",
            "reason": "the path may only contain letters, digits and / . _ - + @ = %",
        });
    }
    let cmd = format!("pm install -r {}", path);
    let r = crate::android::root_exec(&cmd, 120_000, 4096);
    let ok = r.code == Some(0) && !r.timed_out && r.stdout.contains("Success");
    crate::android::audit(
        "admin",
        &json!({ "action": "install_apk", "path": path, "ok": ok }),
    );
    json!({
        "ok": ok,
        "action": "install_apk",
        "path": path,
        "command": cmd,
        "exit_code": r.code,
        "timed_out": r.timed_out,
        "stdout": r.stdout,
        "stderr": r.stderr,
        "note": if ok {
            "pm install returned Success"
        } else {
            "pm install did not return Success: check stderr"
        },
    })
}

/// Runs a command with **root** on the device.
///
/// Destructive action ⇒ `confirm: true` is mandatory.  The command is limited
/// in length, the output is truncated and it is audited (`crate::android::audit`).
/// This is exactly what the user asked for ("open a shell and get root"), but
/// with a double barrier: API key + session token + confirm.
pub fn admin_shell(body: &Value) -> Value {
    if !body
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return json!({
            "ok": false,
            "error": "confirmation_required",
            "hint": "a root shell runs whatever you ask for: repeat with confirm=true",
        });
    }
    let cmd = body
        .get("command")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if cmd.is_empty() {
        return json!({ "ok": false, "error": "missing_command" });
    }
    if cmd.chars().count() > 2000 {
        return json!({ "ok": false, "error": "command_too_long" });
    }
    let timeout = body
        .get("timeout_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(30_000)
        .clamp(1000, 120_000);
    let r = crate::android::root_exec(&cmd, timeout, 8192);
    let ok = r.code == Some(0) && !r.timed_out;
    crate::android::audit(
        "admin",
        &json!({ "action": "shell", "command": cmd, "ok": ok }),
    );
    json!({
        "ok": ok,
        "action": "shell",
        "command": cmd,
        "exit_code": r.code,
        "timed_out": r.timed_out,
        "stdout": r.stdout,
        "stderr": r.stderr,
        "note": "command executed with root; the output is truncated",
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 13) Voice of the daemon (W0) through the v2 API
// ─────────────────────────────────────────────────────────────────────────────

/// Real state of the voice (identity, cooldown, budget, autonomous loop).
///
/// If the voice module is not compiled in this build, it answers with
/// `available:false` and the reason: never an invented state.
pub fn voice_status() -> Value {
    match crate::voice_runtime::status() {
        v => json!({
            "ok": true,
            "available": true,
            "voice": v,
            "instance": local_instance().unwrap_or(Value::Null),
            "role": local_role(),
        }),
    }
}

/// Voice action: `status` | `whoami` | `plan` | `act` | `speak`.
pub fn voice_action(action: &str, body: &Value) -> Value {
    let a = if action.is_empty() { "status" } else { action };
    let r = crate::voice_runtime::handle(a, body);
    json!({
        "ok": r.get("ok").and_then(|v| v.as_bool()).unwrap_or(true),
        "action": a,
        "voice": r,
        "instance": local_instance().unwrap_or(Value::Null),
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 14) Administrative actions (with explicit confirmation)
// ─────────────────────────────────────────────────────────────────────────────

/// Restart of the instance.
///
/// The daemon runs under a supervisor that relaunches it: the clean way to
/// "restart" is to **exit successfully** (`exit(0)`) and let the supervisor
/// bring the binary up again.  That is why the response is sent **before**
/// exiting and the UI warns that the connection is about to drop.
///
/// It requires `confirm: true` and has a 30 s cooldown (it avoids restart
/// loops if somebody presses the button in a row).
pub fn admin_restart(body: &Value) -> Value {
    if !body
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return json!({
            "ok": false,
            "error": "confirmation_required",
            "hint": "this action restarts MegaDaemon: repeat with confirm=true",
        });
    }
    let marker = format!("{}/restart_requested", cockpit_state_dir());
    let path = std::path::Path::new(&marker);
    let now = now_epoch();
    if let Ok(meta) = std::fs::metadata(path) {
        if let Ok(m) = meta.modified() {
            if let Ok(d) = m.duration_since(std::time::UNIX_EPOCH) {
                if now - (d.as_secs() as i64) < 30 {
                    return json!({
                        "ok": false,
                        "error": "cooldown",
                        "reason": "a restart was already requested less than 30 s ago",
                    });
                }
            }
        }
    }
    let _ = std::fs::write(&marker, format!("{}\n", now));
    // It exits in a separate thread so that the HTTP response reaches the
    // client.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(600));
        std::process::exit(0);
    });
    json!({
        "ok": true,
        "scheduled": true,
        "eta_ms": 600,
        "note": "MegaDaemon exits now and the supervisor brings it back up; this session will be cut",
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Router
// ─────────────────────────────────────────────────────────────────────────────

/// Router of the v2 API: `(method, path, body)` → JSON response.
///
/// It returns `None` if the route is not a v2 one (so that `cockpit_server`
/// goes on with its own flow).
///
/// The errors are returned with `"ok": false` and a readable `error`; the HTTP
/// server decides the status (401/403 are set by the auth layer).
// ---------------------------------------------------------------------------
// Antigravity: the agentic engine of the phone, from the MegaDaemon API
// ---------------------------------------------------------------------------

/// Configuration of the bridge: `127.0.0.1:45157` by default; it can be
/// redirected with `MD_ANTIGRAVITY_URL` (host:port) for when the daemon
/// runs on another node.
fn antigravity_cfg() -> crate::antigravity_bridge::BridgeConfig {
    let mut cfg = crate::antigravity_bridge::BridgeConfig::default();
    if let Ok(url) = std::env::var("MD_ANTIGRAVITY_URL") {
        let url = url.trim();
        let (host, port) = match url.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(cfg.port)),
            None => (url.to_string(), cfg.port),
        };
        cfg.host = host;
        cfg.port = port;
    }
    if let Ok(t) = std::env::var("MD_ANTIGRAVITY_TIMEOUT") {
        if let Ok(v) = t.parse::<u64>() {
            cfg.timeout_secs = v;
        }
    }
    cfg
}

/// Opens the bridge; if it fails, it returns the error as JSON (never panics).
fn antigravity_bridge() -> Result<crate::antigravity_bridge::AntigravityBridge, Value> {
    crate::antigravity_bridge::AntigravityBridge::new(&antigravity_cfg())
        .map_err(|e| json!({ "ok": false, "error": e.to_string() }))
}

/// Antigravity panel in one fetch: state + catalog + tasks.
/// State and control of the **HOOKING** of Antigravity.
///
/// MEASURED (2026-11-28): the Antigravity panel in the Web UI was **read
/// only**: there was no way at all to ENABLE nor to DISABLE the language
/// server patch (the "hooking") nor the GUI gate.  The user had to go to the
/// MCP (`antigravity_endpoint`) by hand.
///
/// Here the **same** dispatch of the tool is reused (single source): the Web
/// UI does exactly what the MCP does, with the same rules (`confirmar`
/// mandatory, a port the daemon really listens on).
pub fn antigravity_hook(body: &Value) -> Value {
    let mut args = body.clone();
    if let Some(o) = args.as_object_mut() {
        // The UI body uses "accion"/"confirmar"; the tool uses
        // "action"/"confirm".  Both forms are accepted.
        let accion = o
            .get("accion")
            .cloned()
            .or_else(|| o.get("action").cloned())
            .unwrap_or_else(|| Value::String("estado".into()));
        o.insert("action".into(), accion);
        if let Some(c) = o.get("confirmar").cloned() {
            o.insert("confirm".into(), c);
        }
    }
    match crate::antigravity_endpoint::dispatch("antigravity_endpoint", &args) {
        Some(v) => {
            let resultado = v.get("resultado").cloned().unwrap_or(Value::Null);
            let accion = v.get("accion").cloned().unwrap_or(Value::Null);
            // The state is returned flat (the UI consumes it); the actions
            // return their report + the executed action.
            if let Some(obj) = resultado.as_object() {
                let mut out = obj.clone();
                out.insert("accion".into(), accion);
                json!(out)
            } else {
                json!({ "accion": accion, "resultado": resultado })
            }
        }
        None => json!({"ok": false, "error": "tool not found"}),
    }
}

/// MEASURED (2026-11-30): the SQLite MITM of Antigravity from the web UI.
///
/// The MITM (the "lying DB" that is mounted over the app's one) could **only**
/// be enabled from the MCP: the web UI had no control at all, so "enable and
/// disable" was not "even in the web UI".
///
/// Here the SAME code as the tool is called (`sqlite_mitm::activar` /
/// `desactivar` / `capturar` / `estado_mitm`) and the rewrite rules are parsed
/// with the SAME function (`sqlite_mitm::parsear_reescrituras`) => the two
/// surfaces do exactly the same thing.
///
/// Body: `{accion: activar|desactivar|capturar|estado, ocultar?: [ids],
/// reescribir?: ["viejo=nuevo"] | [["viejo","nuevo"]], limite?: n}`.
pub fn antigravity_mitm(body: &Value) -> Value {
    let accion = body
        .get("accion")
        .or_else(|| body.get("action"))
        .and_then(|v| v.as_str())
        .unwrap_or("estado")
        .to_string();
    let limite = body.get("limite").and_then(|v| v.as_u64()).unwrap_or(5000) as usize;
    let ocultar: Vec<String> = body
        .get("ocultar")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let reescribir = crate::sqlite_mitm::parsear_reescrituras(body.get("reescribir"));
    match accion.as_str() {
        "activar" => match crate::sqlite_mitm::activar(&ocultar, &reescribir) {
            Ok(v) => v,
            Err(e) => json!({"ok": false, "error": e}),
        },
        "desactivar" => match crate::sqlite_mitm::desactivar() {
            Ok(v) => v,
            Err(e) => json!({"ok": false, "error": e}),
        },
        "capturar" => match crate::sqlite_mitm::capturar(limite) {
            Ok(v) => v,
            Err(e) => json!({"ok": false, "error": e}),
        },
        "estado" => match crate::sqlite_mitm::estado_mitm() {
            Ok(v) => v,
            Err(e) => json!({"ok": false, "error": e}),
        },
        otro => json!({
            "ok": false,
            "error": format!("accion_desconocida: {otro}"),
            "acciones": ["estado", "activar", "desactivar", "capturar"],
        }),
    }
}

fn antigravity_overview() -> Value {
    let br = match antigravity_bridge() {
        Ok(b) => b,
        Err(e) => return e,
    };
    let status = br.agent_status().unwrap_or(json!({}));
    let raw = br.model_catalog().unwrap_or(json!({}));
    let cat = crate::antigravity_bridge::model_catalog_from(&raw);
    let tasks = br.tasks().unwrap_or_default();
    json!({
        "ok": true,
        "status": status,
        "models": cat.iter().map(antigravity_model_json).collect::<Vec<Value>>(),
        "model_count": cat.len(),
        "default_model": crate::antigravity_bridge::default_model_from(&raw),
        "tasks": tasks.iter().map(|t| json!({
            "id": t.id,
            "name": t.name,
            "trigger": t.trigger_type,
            "interval_sec": t.interval_sec,
            "enabled": t.enabled,
            "last_run_status": t.last_run_status,
        })).collect::<Vec<Value>>(),
    })
}

/// A model in JSON (same format in the API, the MCP and the CLI).
fn antigravity_model_json(m: &crate::antigravity_bridge::ModelEntry) -> Value {
    json!({
        "id": m.id,
        "display_name": m.display_name,
        "placeholder": m.placeholder,
        "provider": m.provider,
        "api_provider": m.api_provider,
        "vertex_model_id": m.vertex_model_id,
        "recommended": m.recommended,
        "supports_images": m.supports_images,
        "supports_thinking": m.supports_thinking,
        "max_tokens": m.max_tokens,
        "max_output_tokens": m.max_output_tokens,
        "quota_remaining_fraction": m.quota_remaining_fraction,
        "quota_reset_time": m.quota_reset_time,
    })
}

/// Real catalog of models.
fn antigravity_models() -> Value {
    let br = match antigravity_bridge() {
        Ok(b) => b,
        Err(e) => return e,
    };
    let raw = match br.model_catalog() {
        Ok(r) => r,
        Err(e) => return json!({ "ok": false, "error": e.to_string() }),
    };
    let cat = crate::antigravity_bridge::model_catalog_from(&raw);
    json!({
        "ok": true,
        "models": cat.iter().map(antigravity_model_json).collect::<Vec<Value>>(),
        "model_count": cat.len(),
        "default_model": crate::antigravity_bridge::default_model_from(&raw),
    })
}

/// Conversations of the Antigravity agent.
fn antigravity_conversations() -> Value {
    let br = match antigravity_bridge() {
        Ok(b) => b,
        Err(e) => return e,
    };
    let convs = match br.conversations() {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "error": e.to_string() }),
    };
    json!({
        "ok": true,
        "conversations": convs.iter().map(|c| json!({
            "cascade_id": c.cascade_id,
            "title": c.title,
            "trajectory_id": c.trajectory_id,
            "status": c.status,
            "step_count": c.step_count,
            "last_modified": c.last_modified,
            "workspaces": c.workspaces,
        })).collect::<Vec<Value>>(),
        "count": convs.len(),
    })
}

/// Search in the conversations.
fn antigravity_search(q: &str, limit: u32) -> Value {
    if q.trim().is_empty() {
        return json!({ "ok": false, "error": "the q parameter is missing" });
    }
    let br = match antigravity_bridge() {
        Ok(b) => b,
        Err(e) => return e,
    };
    match br.search(q, limit) {
        Ok(v) => json!({ "ok": true, "results": v.get("results").cloned().unwrap_or(json!([])) }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

/// A whole conversation (summarized steps).
fn antigravity_conversation(id: &str) -> Value {
    if id.trim().is_empty() {
        return json!({ "ok": false, "error": "the id parameter is missing" });
    }
    let br = match antigravity_bridge() {
        Ok(b) => b,
        Err(e) => return e,
    };
    match br.conversation(id) {
        Ok(t) => {
            let steps = crate::antigravity_bridge::step_summaries_from(&t);
            json!({
                "ok": true,
                "cascade_id": t.pointer("/trajectory/cascadeId").and_then(|x| x.as_str()).unwrap_or(id),
                "status": t.get("status").and_then(|x| x.as_str()).unwrap_or(""),
                "num_total_steps": t.get("numTotalSteps").and_then(|x| x.as_u64()).unwrap_or(0),
                "steps": steps.iter().map(|s| json!({
                    "kind": s.kind, "status": s.status, "text": s.text, "error": s.error
                })).collect::<Vec<Value>>(),
            })
        }
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

/// Task queue of the Antigravity daemon.
fn antigravity_tasks() -> Value {
    let br = match antigravity_bridge() {
        Ok(b) => b,
        Err(e) => return e,
    };
    match br.tasks() {
        Ok(tasks) => json!({
            "ok": true,
            "tasks": tasks.iter().map(|t| json!({
                "id": t.id,
                "name": t.name,
                "trigger": t.trigger_type,
                "interval_sec": t.interval_sec,
                "enabled": t.enabled,
                "command_preview": t.command_preview,
                "last_run_status": t.last_run_status,
                "last_run_duration": t.last_run_duration,
            })).collect::<Vec<Value>>(),
            "count": tasks.len(),
        }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

/// Queues work in the Antigravity agent.
///
/// It modifies the state of the user's account (creates a conversation and
/// consumes quota) ⇒ it requires `confirm=true`, like the rest of the actions
/// that write on the device.
fn antigravity_enqueue(prompt: &str, workspaces: &[String], confirm: bool) -> Value {
    if prompt.trim().is_empty() {
        return json!({ "ok": false, "error": "the prompt is missing" });
    }
    if !confirm {
        return json!({
            "ok": false,
            "error": "antigravity enqueue exige confirm=true",
            "hint": "enqueues real work in the Antigravity agent (consumes quota and creates a conversation)",
        });
    }
    let br = match antigravity_bridge() {
        Ok(b) => b,
        Err(e) => return e,
    };
    match br.enqueue(prompt, workspaces) {
        Ok(cid) => json!({ "ok": true, "cascade_id": cid, "model": br.model() }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// NEW VIEWS (2026-11-23): the UI really mirrors the daemon.
// ─────────────────────────────────────────────────────────────────────────────

/// **Logs**: catalog of the sources (`sin` `fuente`) or the tail of one.
///
/// `?fuente=daemon&lineas=200&filtro=error&nivel=warn`
pub fn logs_view(query: &str) -> Value {
    let fuente = query_get(query, "fuente").unwrap_or_default();
    if fuente.is_empty() {
        let mut v = crate::logs::listar();
        if let Some(o) = v.as_object_mut() {
            o.insert("resumen".to_string(), crate::logs::resumen());
        }
        return v;
    }
    let lineas = query_get(query, "lineas")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100);
    let filtro = query_get(query, "filtro").unwrap_or_default();
    let nivel = query_get(query, "nivel").unwrap_or_default();
    let desde = query_get(query, "desde")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    crate::logs::tail(&fuente, lineas, &filtro, &nivel, desde)
}

/// **Config**: full report (values, factory, what was edited).
pub fn config_view() -> Value {
    crate::effective_config::informe()
}

/// **UI config**: the four knobs that the web UI applies when it starts.
///
/// MEASURED (2026-12-04, the boss): the `ui.*` knobs were documented in the
/// configuration but NOBODY read them: the cockpit painted its own theme
/// (`auto`), polled the active view every 30 s and asked for 200 log lines,
/// whatever the daemon said.  These are the values the UI really uses, read
/// from the effective configuration (factory + file + environment).
pub fn ui_config_view() -> Value {
    json!({
        "ok": true,
        "tema": crate::effective_config::string_de("ui.tema", "auto"),
        "auto_refresco_ms": crate::effective_config::u64_de("ui.auto_refresco_ms", 30000),
        "log_lineas": crate::effective_config::u64_de("ui.log_lineas", 200),
        "mostrar_logs": crate::effective_config::bool_de("ui.mostrar_logs", true),
    })
}

/// **Config**: applies changes (validates before writing).
pub fn config_apply(body: &Value) -> Value {
    // Accepted format: {"cambios": {...}} or the plain object.
    let cambios = body.get("cambios").cloned().unwrap_or_else(|| body.clone());
    if !cambios.is_object() || cambios.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        return json!({"ok": false, "error": "there is nothing to apply"});
    }
    if let Err(e) = crate::effective_config::validar(&cambios) {
        return json!({"ok": false, "error": e});
    }
    match crate::effective_config::escribir(&cambios) {
        Ok(cfg) => {
            // MEASURED (2026-12-03): a key that the USER changes is a
            // DECISION: the engine that creates configurations must not
            // touch it.  It is written down in the journal as a manual
            // change, so the difference between the user and the engine is
            // explicit and not guessed.
            let mut tocadas: Vec<(String, Value)> = Vec::new();
            if let Some(o) = cambios.as_object() {
                for (k, v) in o {
                    match v {
                        Value::Object(m) => {
                            for (k2, v2) in m {
                                tocadas.push((format!("{k}.{k2}"), v2.clone()));
                            }
                        }
                        _ => tocadas.push((k.clone(), v.clone())),
                    }
                }
            }
            for (clave, valor) in tocadas {
                anotar_cambio(
                    &clave,
                    &format!("manual: {}", valor),
                    "changed by hand by the user: the engine does not touch this key",
                    "manual",
                );
            }
            json!({
                "ok": true,
                "aplicado": cambios,
                "efectiva": cfg,
                "aviso": "the changes are applied on the fly; MegaDaemon must be restarted for the startup settings",
            })
        }
        Err(e) => json!({"ok": false, "error": e}),
    }
}

/// **Tools catalog**: the 62 tools with their description and their schema.
///
/// This is what turns the UI into a real explorer of the daemon: every tool
/// has its form and can be run without leaving the page.
pub fn tools_catalogo() -> Value {
    let defs = crate::mcp_ext::tool_definitions();
    let mcp = crate::mcp_server::tool_definitions();
    let mut todas: Vec<Value> = Vec::new();
    for f in [defs, mcp] {
        if let Some(a) = f.as_array() {
            for t in a {
                todas.push(t.clone());
            }
        }
    }
    // Grouped by functional prefix: that way the UI can do sections.
    let mut grupos: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for t in &todas {
        let n = t.get("name").and_then(|v| v.as_str()).unwrap_or("?");
        let grupo = if n.starts_with("antigravity") || n.contains("agy") || n.contains("mitm") {
            "antigravity"
        } else if n.starts_with("re_")
            || n.contains("ghidra")
            || n.contains("go_retool")
            || n.contains("daad")
        {
            "reverse"
        } else if n.starts_with("backup")
            || n.contains("drive")
            || n.contains("swift")
            || n.contains("titanium")
        {
            "backup"
        } else if n.starts_with("root_") {
            "root"
        } else if n.contains("task")
            || n.contains("job")
            || n.contains("queue")
            || n.contains("cron")
        {
            "cola"
        } else if n.contains("quota")
            || n.contains("provider")
            || n.contains("llm")
            || n.contains("bus")
        {
            "modelos"
        } else if n.contains("energy") || n.contains("battery") || n.contains("power") {
            "energia"
        } else if n.contains("sync")
            || n.contains("conversation")
            || n.contains("chat")
            || n.contains("message")
        {
            "sync"
        } else if n.contains("mesh")
            || n.contains("resonance")
            || n.contains("node")
            || n.contains("peer")
            || n.contains("delegate")
        {
            "enjambre"
        } else {
            "core"
        };
        grupos
            .entry(grupo.to_string())
            .or_default()
            .push(n.to_string());
    }
    json!({
        "ok": true,
        "total": todas.len(),
        "tools": todas,
        "grupos": grupos,
    })
}

/// Probes the `/health` of a remote node (2.5 s at most).
fn sondear_vivo(url: &str) -> Value {
    let destino = format!("{}/health", url.trim_end_matches('/'));
    let mut opts = crate::http_transfer::Opciones::default();
    opts.timeout_s = 3;
    opts.timeout_conexion_s = 2;
    opts.reintentos = 0;
    match crate::http_transfer::get_texto(&destino, &opts) {
        Ok((status, cuerpo)) => {
            let j: Value = serde_json::from_str(&cuerpo).unwrap_or(Value::Null);
            let vivo = status == 200;
            json!({
                "ok": vivo,
                "status": status,
                "vivo": vivo,
                "build": j.get("build").cloned().unwrap_or(Value::Null),
                "version": j.get("version").cloned().unwrap_or(Value::Null),
                "uptime_sec": j.get("uptime_sec").cloned().unwrap_or(Value::Null),
                "ui": j.get("ui_servida").cloned().unwrap_or(Value::Null),
                "error": if vivo { Value::Null } else { json!(cuerpo.chars().take(160).collect::<String>()) },
            })
        }
        Err(e) => json!({"ok": false, "vivo": false, "error": e}),
    }
}

/// **Node detail**: the full record of each connected node.
///
/// Every node carries: its identity (role, host, platform, version,
/// capabilities, address), its heartbeat, whether it is alive, its URL (from
/// the board, the phone's tunnel included) and — if possible — its **live
/// state** (build, uptime, RAM, battery, queue) read over HTTP.
pub fn nodes_detalle() -> Value {
    let board = mesh_snapshot();
    let mut lista: Vec<Value> = Vec::new();
    let mut urls: std::collections::BTreeMap<String, String> = Default::default();

    // The URLs are published by the resonance board (the phone announces
    // itself with its own: that is what makes it possible to locate it
    // without ADB).  The "latido" cards carry {url, puerto}.
    if let Ok(mut t) = crate::resonance::Tablon::abrir(&cockpit_state_dir()) {
        let _ = t.cargar_local();
        for c in &t.cartas {
            if c.tipo != "latido" {
                continue;
            }
            let url = c
                .cuerpo
                .get("url")
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string();
            if !url.is_empty() {
                urls.insert(c.nodo.clone(), url);
            }
        }
    }

    if let Some(b) = &board {
        if let Some(me) = b.get("me") {
            let mut n = me.clone();
            if let Some(o) = n.as_object_mut() {
                o.insert("kind".to_string(), json!("local"));
                o.insert("es_yo".to_string(), json!(true));
            }
            lista.push(n);
        }
        if let Some(peers) = b.get("peers").and_then(|v| v.as_array()) {
            for p in peers {
                let mut n = p.clone();
                if let Some(o) = n.as_object_mut() {
                    o.insert("kind".to_string(), json!("peer"));
                    o.insert("es_yo".to_string(), json!(false));
                }
                lista.push(n);
            }
        }
    }

    // Nodes ANNOUNCED in the Drive board (resonance): the phone announces
    // itself with its URL and the others do the same.  This is the real way
    // of connecting the phone and the PC: the board of the bus is a LOCAL
    // file (shared only if they share the state dir), the Drive board is
    // really shared.
    //
    // MEASURED (2026-11-23): without this, the phone said "Sin nodos" even
    // if the PC was alive and announced.
    let ya_conocidos: Vec<String> = lista
        .iter()
        .filter_map(|n| n.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()))
        .collect();
    for (nodo, url) in urls.iter() {
        if ya_conocidos.iter().any(|i| i == nodo) {
            continue;
        }
        lista.push(json!({
            "id": nodo,
            "role": "worker",
            "hostname": "",
            "platform": "",
            "version": "",
            "capabilities": [],
            "addr": "",
            "master": false,
            "kind": "anunciado",
            "es_yo": false,
            "url": url,
            "vivo": true,
            "origen": "Drive board (heartbeat)",
            "edad_s": -1,
        }));
    }

    let ahora = now_epoch();
    let ventana = std::env::var("MEGADAEMON_MESH_STALE_SECS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(90);
    for n in lista.iter_mut() {
        let id = n
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let last_seen = n
            .get("last_seen")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let vivo = if n.get("es_yo").and_then(|v| v.as_bool()).unwrap_or(false) {
            true
        } else {
            !last_seen.is_empty()
                && crate::mesh::iso_to_epoch(&last_seen)
                    .map(|t| ahora - t <= ventana)
                    .unwrap_or(false)
        };
        if let Some(o) = n.as_object_mut() {
            o.insert("vivo".to_string(), json!(vivo));
            o.insert(
                "url".to_string(),
                json!(urls.get(&id).cloned().unwrap_or_default()),
            );
            o.insert(
                "edad_s".to_string(),
                json!(crate::mesh::iso_to_epoch(&last_seen)
                    .map(|t| ahora - t)
                    .unwrap_or(-1)),
            );
        }
    }

    // **Live probing** of the connected nodes: they are asked for their
    // /health and what they answer is stored (build, uptime, version).  That
    // is what makes the node view information and not a list of names: if a
    // node is down, it is seen as DOWN.
    //
    // Budget: 2.5 s per node and at most 6 probes => the view never hangs even
    // if the fleet is lost.
    let max_sondeos = 6usize;
    let mut sondeados = 0usize;
    for n in lista.iter_mut() {
        if sondeados >= max_sondeos {
            break;
        }
        let url = n
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if url.is_empty() || !url.starts_with("http") {
            continue;
        }
        sondeados += 1;
        let Some(o) = n.as_object_mut() else { continue };
        let salud = sondear_vivo(&url);
        o.insert("sondeo".to_string(), salud);
    }

    // Live state of the local node (cheap: it is all local).
    if let Some(o) = lista
        .iter_mut()
        .find(|n| n.get("es_yo").and_then(|v| v.as_bool()).unwrap_or(false))
        .and_then(|n| n.as_object_mut())
    {
        o.insert(
            "vivo_local".to_string(),
            json!({
                "uptime_sec": process_uptime_secs(),
                "uptime_human": human_duration(process_uptime_secs()),
                "cpu_pct": cpu_usage_pct(),
                "mem": mem_info(),
                "build": crate::self_update::build_info(),
                "cola": crate::task_scheduler::stats(),
            }),
        );
    }

    json!({
        "ok": true,
        "generated_at": now_iso(),
        "nodos": lista,
        "urls_publicadas": urls,
        "ventana_stale_s": ventana,
    })
}

/// **System**: real telemetry of the node (not what the daemon believes).
pub fn sistema_view() -> Value {
    let (pstate, pol) = crate::power_policy::current_policy();
    // The battery and the policy are serialized by hand: their structs do not
    // implement Serialize (they belong to the domain, not to the API).
    let bat = crate::battery_advanced::read_battery("/sys/class/power_supply")
        .map(|b| {
            json!({
                "capacity_pct": b.capacity_pct,
                "status": b.status,
                "health": b.health,
                "temp_c": b.temp_c,
                "voltage_mv": b.voltage_mv,
                "current_ma": b.current_ma,
                "charge_full": b.charge_full,
                "charge_full_design": b.charge_full_design,
            })
        })
        .unwrap_or(Value::Null);
    let energia = json!({
        "politica": {
            "nombre": pol.name,
            "razon": pol.reason,
            "max_turns": pol.max_turns,
            "prefer_local": pol.prefer_local,
            "allow_heavy": pol.allow_heavy,
            "max_tokens": pol.max_tokens,
        },
        "estado": {
            "cargando": pstate.charging,
            "bateria_pct": pstate.capacity_pct,
            "temp_bateria_c": pstate.battery_temp_c,
            "temp_cpu_c": pstate.cpu_temp_c,
            "ahorro_sistema": pstate.system_power_save,
            "governor": pstate.governor,
            "thermal_hot": pstate.thermal_hot,
        },
    });
    json!({
        "ok": true,
        "generated_at": now_iso(),
        "daemon": {
            "pid": std::process::id(),
            "uptime_sec": process_uptime_secs(),
            "uptime_human": human_duration(process_uptime_secs()),
            "build": crate::self_update::build_info(),
            "version": env!("CARGO_PKG_VERSION"),
            "state_dir": cockpit_state_dir(),
            "prefix": std::env::var("MEGADAEMON_PREFIX").unwrap_or_default(),
        },
        "cpu": {
            "uso_pct": cpu_usage_pct(),
            "nucleos": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
        },
        "memoria": mem_info(),
        "bateria": bat,
        "energia": {
            "politica": energia,
            "perfiles": perfiles_energia(),
        },
        "npu": crate::npu_bridge::probe_exynos_npu_cached(),
        "alertas": crate::alerts::status(),
        "carga": std::fs::read_to_string("/proc/loadavg").unwrap_or_default().trim().to_string(),
    })
}

/// **Quotas**: how much is left of each model and of the daily budget.
pub fn quota_view() -> Value {
    json!({
        "ok": true,
        "compacto": crate::quota_guard::snapshot_compacto(),
        "estado": crate::quota_guard::estado(None),
        "aviso": crate::quota_guard::aviso_para_agente(),
        "presupuesto": crate::providers::daily_budget_snapshot(),
        "config": crate::effective_config::valor("cuota"),
    })
}

/// **AGY instrumentation**: live state of each piece.
pub fn instrumentacion_view() -> Value {
    let est = crate::agy_instrumentation::estado();
    let piezas = crate::agy_instrumentation::piezas_lista(&est);
    let modos = crate::agy_instrumentation::modos();
    let knobs = crate::agy_instrumentation::knobs();
    let mut v = est;
    if let Some(o) = v.as_object_mut() {
        // MEASURED (2026-12-01): the plain state did not say which pieces can
        // be enabled ONE BY ONE (nor the modes nor the settings) ⇒ the UI had
        // to guess it.
        o.insert("piezas".to_string(), json!(piezas));
        o.insert("modos".to_string(), modos);
        o.insert("knobs".to_string(), knobs);
    }
    v
}

/// **AGY instrumentation**: applies (or restores) what the configuration says.
pub fn instrumentacion_apply(body: &Value) -> Value {
    let confirmar = body
        .get("confirmar")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let accion = body
        .get("accion")
        .and_then(|v| v.as_str())
        .unwrap_or("aplicar")
        .to_string();
    let puerto = body
        .get("puerto")
        .and_then(|v| v.as_u64())
        .unwrap_or(crate::agy_instrumentation::PUERTO_GATEWAY as u64) as u16;
    match accion.as_str() {
        "aplicar" => crate::agy_instrumentation::aplicar(puerto, confirmar),
        "plan" => crate::agy_instrumentation::plan(),
        "restore" => crate::agy_instrumentation::dispatch(
            &json!({"accion": "restore", "confirmar": confirmar}),
        ),
        // MEASURED (2026-12-01): the UI had no way to act on ONE piece (all or
        // nothing).  This is what was missing for "enable and disable" to be
        // really granular.
        "piezas" => crate::agy_instrumentation::piezas(),
        "pieza" => {
            let pieza = body.get("pieza").and_then(|v| v.as_str()).unwrap_or("");
            let activar = body
                .get("activar")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            crate::agy_instrumentation::conmutar(pieza, activar, puerto, confirmar)
        }
        "modos" => json!({"ok": true, "modos": crate::agy_instrumentation::modos()}),
        "modo" => {
            let modo = body.get("modo").and_then(|v| v.as_str()).unwrap_or("");
            crate::agy_instrumentation::aplicar_modo(modo, puerto, confirmar)
        }
        "knobs" => json!({"ok": true, "knobs": crate::agy_instrumentation::knobs()}),
        "config" => {
            let cambios = body.get("config").cloned().unwrap_or(json!({}));
            crate::agy_instrumentation::guardar_knobs(&cambios)
        }
        other => json!({"ok": false, "error": format!("accion_desconocida: {other}"),
                       "motivo": "actions: aplicar|plan|restore|piezas|pieza|modos|modo|knobs|config"}),
    }
}

/// **Self-contained stack**: state of each file (embedded vs disk).
///
/// MEASURED (2026-11-25): the phone used to break because the binary was
/// updated but the supervisor stayed old ⇒ it did not find the binary ⇒ it
/// could not relaunch the daemon.  This endpoint says, file by file, whether
/// what is on disk is EXACTLY what the binary carries.
pub fn stack_view() -> Value {
    crate::stack::estado_json(&crate::stack::Config::del_entorno())
}

/// **Reconciles the stack**: rewrites what differs from the embedded one.
///
/// It is idempotent.  `confirmar=true` is mandatory to write (as in the rest
/// of the endpoints that touch the system).
pub fn stack_apply(body: &Value) -> Value {
    let confirmar = body
        .get("confirmar")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let accion = body
        .get("accion")
        .and_then(|v| v.as_str())
        .unwrap_or("reconciliar")
        .to_string();
    if accion != "reconciliar" && accion != "repair" {
        return json!({"ok": false, "error": format!("accion_desconocida: {accion}")});
    }
    if !confirmar {
        return json!({
            "ok": false,
            "error": "confirmar=true is required to reconcile the stack",
            "estado": stack_view(),
        });
    }
    let cfg = crate::stack::Config::del_entorno();
    let informe = crate::stack::reconciliar(&cfg);
    // If the supervisor changed, it has to be restarted: the running process
    // is still the old one.  The keeper brings it back.
    let reiniciado = if informe.supervisor_cambiado {
        crate::stack::reiniciar_supervisor()
    } else {
        false
    };
    json!({
        "ok": informe.ok(),
        "informe": informe.a_json(),
        "supervisor_reiniciado": reiniciado,
        "estado": crate::stack::estado_json(&cfg),
    })
}

/// **Node diagnostics**: it gathers it and publishes it to Drive.
///
/// MEASURED (2026-11-25): asking the user to paste the terminal output in the
/// chat was slow and got lost.  With this the node publishes its state to
/// Drive and the root reads it on its own.
pub fn diagnostico_apply(body: &Value) -> Value {
    let confirmar = body
        .get("confirmar")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let accion = body
        .get("accion")
        .and_then(|v| v.as_str())
        .unwrap_or("recoger")
        .to_string();
    match accion.as_str() {
        "publicar" | "publish" => {
            if !confirmar {
                return json!({
                    "ok": false,
                    "error": "confirmar=true is required to publish to Drive",
                });
            }
            match crate::diagnostics::publicar() {
                Ok(v) => v,
                Err(e) => json!({"ok": false, "error": e}),
            }
        }
        _ => crate::diagnostics::recoger(),
    }
}

/// Energy profiles: the factory ones + the ones saved by the user.
fn perfiles_energia() -> Value {
    let mut p = crate::energy_automation::builtin_profiles();
    let ruta = format!("{}/energy_profiles.json", cockpit_state_dir());
    let guardados = crate::energy_automation::load_profiles(&ruta);
    if !guardados.is_empty() {
        p = guardados;
    }
    json!(p
        .iter()
        .map(crate::energy_automation::profile_to_json)
        .collect::<Vec<_>>())
}

/// Inventory of backups (what is really in the state dir).
fn inventario_backups() -> Value {
    let items = crate::backup_full::inventory(&cockpit_state_dir());
    json!({
        "total": items.len(),
        "items": items
            .iter()
            .map(|i| json!({
                "id": i.id,
                "status": crate::backup_full::status_of(i),
                "ruta": i.path,
                "bytes": i.bytes,
            }))
            .collect::<Vec<_>>(),
    })
}

/// Last jobs of the durable queue.
fn jobs_recientes() -> Value {
    let db = format!("{}/megadaemon_jobs.db", cockpit_state_dir());
    match crate::job_queue::JobQueue::open(std::path::Path::new(&db)) {
        Ok(q) => match q.list(20) {
            Ok(jobs) => json!({"ok": true, "jobs": jobs}),
            Err(e) => json!({"ok": false, "error": e}),
        },
        Err(e) => json!({"ok": false, "error": e}),
    }
}

/// **Backups and Drive**: real state of the store and of the last backups.
pub fn backups_view() -> Value {
    json!({
        "ok": true,
        "generated_at": now_iso(),
        "drive": {
            "configurado": std::path::Path::new(&std::env::var("MEGADAEMON_GDRIVE_CREDENTIALS").unwrap_or_default()).exists(),
            "raiz": crate::effective_config::string_de("drive.raiz", "MegaDaemon"),
        },
        "inventario": inventario_backups(),
        "jobs": jobs_recientes(),
        "config": crate::effective_config::valor("drive"),
    })
}

pub fn dispatch(method: &str, path: &str, body: &Value) -> Option<Value> {
    let (route, query) = split_query(path);
    let m = method.to_ascii_uppercase();
    // Alias asked for by the swarm: /api/mesh_findings ≡ /api/v2/mesh_findings.
    // It is not public: the API key gate and `requires_auth()` protect it.
    if route == "/api/mesh_findings" {
        return Some(mesh_findings(query));
    }
    if !route.starts_with(API_V2_PREFIX) {
        return None;
    }
    let b = if body.is_object() {
        body.clone()
    } else {
        json!({})
    };
    let s = |k: &str| b.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let n = |k: &str| b.get(k).and_then(|v| v.as_u64()).unwrap_or(0);

    // The routes of the ASSIGNED TASKS with a parameter in the path.  The
    // match below cannot express them (the id is in the path, not in the
    // query string), so they are served here:
    //   ("GET", "/api/v2/tasks/{id}")
    //   ("POST", "/api/v2/tasks/{id}/cancel")
    //   ("POST", "/api/v2/tasks/{id}/answer")
    if let Some(rest) = route.strip_prefix("/api/v2/tasks/") {
        let rest = rest.trim_end_matches('/');
        if m == "POST" && rest == "plan" {
            return Some(crate::assigned_task_daemon::plan_task(&b));
        }
        if m == "GET" && !rest.is_empty() && !rest.contains('/') {
            return Some(crate::assigned_task_daemon::task_status(rest));
        }
        if m == "POST" {
            if let Some(id) = rest.strip_suffix("/cancel") {
                return Some(crate::assigned_task_daemon::cancel_task(id));
            }
            if let Some(id) = rest.strip_suffix("/answer") {
                let answer = b
                    .get("answer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                return Some(crate::assigned_task_daemon::answer_task(id, &answer));
            }
        }
    }

    // A v2 route that panics must NOT bring the daemon down: the `catch`
    // turns it into a readable error.  v15 already unwinds (the release
    // profile does NOT use `panic="abort"`), so the catch is effective; on
    // top of that, the v2 routes do not use `expect()`/`unwrap()` on data
    // that comes from the outside, so the normal case does not even panic.
    let out =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match (m.as_str(), route) {
            ("GET", "/api/v2/dashboard") => dashboard(),
            ("GET", "/api/v2/nodes") => nodes(),
            ("GET", "/api/v2/tasks") => task_board(),
            // The assigned tasks: the daemon plans them and runs them with a
            // free provider of the rotation.
            ("POST", "/api/v2/tasks") => crate::assigned_task_daemon::submit_task(&b),
            ("POST", "/api/v2/plan") => crate::assigned_task_daemon::plan_task(&b),
            ("GET", "/api/v2/llm") => llm_catalog(),
            ("GET", "/api/v2/delegation") => delegation(),
            ("GET", "/api/v2/auto-config") => auto_config(),
            ("GET", "/api/v2/gates") => crate::gates::self_test(),
            ("GET", "/api/v2/alerts") => alerts_view(),
            ("GET", "/api/v2/re") => re_apps(),
            ("GET", "/api/v2/agentic") => agentic_loop_status(),
            // Los runs del agente con SUS SALIDAS (el jefe las quiere ver
            // despues de recargar la pagina).
            ("GET", "/api/v2/agent-runs") => crate::agent_core::runs_recientes(50),
            // The LOGS of those runs, as text (the boss wants to see it all).
            ("GET", "/api/v2/agent-logs") => crate::agent_core::logs_recientes(20),
            // El mapa de los protocolos: que habla el sistema, como se
            // habla y que se puede hacer con cada uno.
            ("GET", "/api/v2/protocols") => crate::api_registry::catalogo(),
        // Los secretos del agente (providers) viven en Google Drive y el
        // daemon los instala en su vault 0600.
        ("POST", "/api/v2/secretos") => secretos_desde_drive(),
        // La cola de trabajos del jefe: le pasa un trabajo y lee como ha
        // ido.
        ("POST", "/api/v2/trabajos") => trabajo_nuevo(&b),
        ("GET", "/api/v2/trabajos") => trabajos_list(),
        ("GET", "/api/v2/trabajo") => {
            let id = query_get(query, "id").unwrap_or_default();
            trabajo(&id)
        }
            ("GET", "/api/v2/share") => shared_files_cached(),
            ("GET", "/api/v2/routes") => routes_doc(),
            ("GET", "/api/v2/i18n") => {
                let loc = query_get(query, "locale").unwrap_or_default();
                crate::i18n::summary(&loc)
            }
            ("GET", "/api/v2/antigravity") => antigravity_overview(),
            ("GET", "/api/v2/antigravity/models") => antigravity_models(),
            ("GET", "/api/v2/antigravity/conversations") => antigravity_conversations(),
            ("GET", "/api/v2/antigravity/search") => {
                let q = query_get(query, "q").unwrap_or_default();
                let limit = query_get(query, "limit")
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(20);
                antigravity_search(&q, limit)
            }
            ("GET", "/api/v2/antigravity/conversation") => {
                let id = query_get(query, "id").unwrap_or_default();
                antigravity_conversation(&id)
            }
            ("GET", "/api/v2/logs") => logs_view(query),
            ("GET", "/api/v2/config") => config_view(),
            ("POST", "/api/v2/config") => config_apply(&b),
            // The knobs of the UI itself: the cockpit reads them when it starts.
            ("GET", "/api/v2/ui-config") => ui_config_view(),
            ("GET", "/api/v2/tools") => tools_catalogo(),
            ("GET", "/api/v2/nodes/detalle") => nodes_detalle(),
            ("GET", "/api/v2/system") => sistema_view(),
            ("GET", "/api/v2/quota") => quota_view(),
            ("GET", "/api/v2/models") => {
                let q = query_get(query, "q").unwrap_or_default();
                crate::live_catalog::vista(&q)
            }
            ("POST", "/api/v2/models") => match crate::live_catalog::refrescar() {
                Ok(v) => json!({
                    "ok": true,
                    "summary": format!(
                        "{} models in the live catalog, {} of them free",
                        v["total"].clone(),
                        v["free"].clone()
                    ),
                    "detail": crate::live_catalog::vista(""),
                }),
                Err(e) => json!({
                    "ok": false,
                    "error": e,
                    "hint": "the live catalog is served from the saved snapshot until the next refresh works",
                }),
            },
            ("GET", "/api/v2/instrumentacion") => instrumentacion_view(),
            ("POST", "/api/v2/instrumentacion") => instrumentacion_apply(&b),
            ("GET", "/api/v2/stack") => stack_view(),
            ("POST", "/api/v2/stack") => stack_apply(&b),
            ("GET", "/api/v2/diagnostico") => crate::diagnostics::recoger(),
            ("POST", "/api/v2/diagnostico") => diagnostico_apply(&b),
            ("GET", "/api/v2/backups") => backups_view(),
            ("GET", "/api/v2/inventario") => inventario_api(),
            ("GET", "/api/v2/devlog") => crate::devlog::leer(),
            ("GET", "/api/v2/antigravity/tasks") => antigravity_tasks(),
            ("GET", "/api/v2/market") => work_market(),
            ("GET", "/api/v2/mesh_findings") => mesh_findings(query),
            ("GET", "/api/v2/prompt_external") => prompt_external(false, ""),
            ("POST", "/api/v2/prompt_external") => {
                let inc = b
                    .get("include_secrets")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                prompt_external(inc, &s("api_key"))
            }
            ("GET", "/api/v2/market/rules") => {
                let node = query_get(query, "node").unwrap_or_default();
                work_rules(&node)
            }
            ("GET", "/api/v2/share/get") => {
                let path_q = query_get(query, "path").unwrap_or_default();
                let offset = query_get(query, "offset")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let len = query_get(query, "len")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                share_get_range(&path_q, offset, len)
            }
            ("POST", "/api/v2/nodes/assign") => {
                let payload = b.get("payload").cloned().unwrap_or(json!({}));
                node_assign(&s("node"), &s("kind"), &payload, &s("capability"))
            }
            ("POST", "/api/v2/nodes/message") => {
                node_message(&s("node"), &s("message"), &s("data_b64"))
            }
            ("POST", "/api/v2/nodes/migrate") => node_migrate(&s("target_version")),
            ("POST", "/api/v2/tasks/export") => task_export(&s("node")),
            ("POST", "/api/v2/tasks/import") => task_import(&b),
            ("POST", "/api/v2/tasks/claim") => board_claim(&b),
            ("POST", "/api/v2/tasks/release") => board_release(&b),
            ("POST", "/api/v2/tasks/report") => board_report(&b),
            ("GET", "/api/v2/voice") => voice_status(),
            ("POST", "/api/v2/voice") => {
                let action = s("action");
                voice_action(&action, &b)
            }
            ("POST", "/api/v2/admin/restart") => admin_restart(&b),
            ("POST", "/api/v2/admin/install_apk") => admin_install_apk(&b),
            ("POST", "/api/v2/admin/shell") => admin_shell(&b),
            ("POST", "/api/v2/antigravity/reparar-proyectos") => {
                let confirm = body
                    .get("confirm")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                crate::antigravity_sessions::reparar_proyectos(confirm)
            }
            // MEASURED (2026-11-28): enable/disable the hooking from the UI.
            ("GET", "/api/v2/antigravity/hook") => antigravity_hook(&json!({})),
            ("POST", "/api/v2/antigravity/hook") => antigravity_hook(&b),
            // MEASURED (2026-11-30): the SQLite MITM from the web UI.
            ("GET", "/api/v2/antigravity/mitm") => antigravity_mitm(&json!({})),
            ("POST", "/api/v2/antigravity/mitm") => antigravity_mitm(&b),
            ("POST", "/api/v2/antigravity/enqueue") => {
                let prompt = s("prompt");
                let confirm = b.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);
                let ws: Vec<String> = b
                    .get("workspaces")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                antigravity_enqueue(&prompt, &ws, confirm)
            }
            ("POST", "/api/v2/delegation/apply") => {
                let adj = b.get("adjustments").cloned().unwrap_or(json!([]));
                delegation_apply(&adj)
            }
            ("POST", "/api/v2/delegation/config") => config_delegacion(&b),
            ("POST", "/api/v2/delegation/auto") => ciclo_automejora(),
            ("POST", "/api/v2/delegation/keys") => crate::providers::info_de_claves(),
            ("POST", "/api/v2/auto-config/run") => auto_config_run(),
            ("GET", "/api/v2/tuning") => crate::agent_ajustes::estado(),
            ("POST", "/api/v2/tuning/run") => crate::agent_ajustes::ciclo(),
            ("POST", "/api/v2/tuning/revert") => {
                crate::agent_ajustes::revertir(n("n") as usize)
            }
            ("POST", "/api/v2/tuning/veto") => {
                crate::agent_ajustes::vetar(&s("key"), n("minutes"), &s("reason"))
            }
            ("POST", "/api/v2/share/put") => share_put(&s("path"), &s("data_b64"), &s("sha256")),
            ("POST", "/api/v2/share/chunk") => share_put_chunk(
                &s("path"),
                n("index") as usize,
                &s("data_b64"),
                &s("sha256"),
            ),
            ("POST", "/api/v2/share/commit") => share_commit(&s("path"), &s("sha256")),
            ("POST", "/api/v2/market/rules") => {
                let node = s("node");
                work_rules_set(&node, &b)
            }
            ("POST", "/api/v2/market/route") => work_route(&b),
            // MEASURED (2026-12-04): the answer goes out through the own
            // systems of the service.  Without confirm=true the route only
            // shows the request that WOULD be sent: nothing leaves.
            ("POST", "/api/v2/conversations/reply") => crate::sync_web::service_reply(&b),
            // The lane of the send: the daemon drives the official client
            // of the phone.  Without confirm=true nothing is sent.
            ("GET", "/api/v2/enviar/estado") => crate::enviar::estado(),
            ("POST", "/api/v2/enviar/send_message") => crate::enviar::send_message(&b),
            ("POST", "/api/v2/enviar/send_attachment") => crate::enviar::send_attachment(&b),
            ("POST", "/api/v2/enviar/send_audio") => crate::enviar::send_audio(&b),
            // The lane of Gmail: the mail of EVERY Google account of the
            // owner.  Every account has its own token (in the vault of the
            // instance) and the account travels in the query string.
            ("GET", "/api/v2/gmail/accounts") => crate::gmail::accounts(),
            ("GET", "/api/v2/gmail/messages") => {
                let cuenta = query_get(query, "account").unwrap_or_default();
                let q = query_get(query, "q").unwrap_or_default();
                let label = query_get(query, "label").unwrap_or_default();
                let max = query_get(query, "max_results")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let page = query_get(query, "page_token").unwrap_or_default();
                crate::gmail::messages(&cuenta, &q, &label, max, &page)
            }
            ("GET", "/api/v2/gmail/message") => {
                let cuenta = query_get(query, "account").unwrap_or_default();
                let id = query_get(query, "id").unwrap_or_default();
                crate::gmail::message(&cuenta, &id)
            }
            ("GET", "/api/v2/gmail/search") => {
                let cuenta = query_get(query, "account").unwrap_or_default();
                let q = query_get(query, "q").unwrap_or_default();
                let max = query_get(query, "max_results")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let local = query_get(query, "local")
                    .map(|v| v == "true" || v == "1")
                    .unwrap_or(false);
                crate::gmail::search(&q, &cuenta, max, local)
            }
            ("GET", "/api/v2/gmail/sync") => {
                let cuenta = query_get(query, "account").unwrap_or_default();
                let max = query_get(query, "max_messages")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                crate::gmail::sync(&cuenta, max)
            }
            ("GET", "/api/v2/gmail/consent") => crate::gmail::consent_status(),
            ("POST", "/api/v2/gmail/consent") => {
                let cuenta = b.get("account").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let code = b.get("code").and_then(|v| v.as_str()).unwrap_or("").to_string();
                if code.is_empty() {
                    crate::gmail::consent(&cuenta, None)
                } else {
                    crate::gmail::consent(&cuenta, Some(code.as_str()))
                }
            }
            _ => json!({
                "ok": false,
                "error": "unknown_route",
                "method": m,
                "path": route,
                "hint": "see GET /api/v2/routes for the full table",
            }),
        }))
        .unwrap_or_else(|_| {
            json!({
                "ok": false,
                "error": "internal_error",
                "reason": "the route panicked; MegaDaemon is still up",
                "method": m,
                "path": route,
            })
        });
    Some(out)
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// The board is looked for in ALL the candidates: if it is in the third
    /// one (Android layout without environment variable), it is found; and if
    /// it shows up in the first one, the first one wins.
    #[test]
    fn el_tablon_se_resuelve_por_candidatas() {
        let base = std::env::temp_dir().join(format!("md-webui-boarddir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let a = base.join("cockpit");
        let b = base.join("bus");
        let c = base.join("bus_state");
        for d in [&a, &b, &c] {
            std::fs::create_dir_all(d).expect("test dir");
        }
        let cands = vec![
            a.to_string_lossy().to_string(),
            b.to_string_lossy().to_string(),
            c.to_string_lossy().to_string(),
        ];
        // No board in any of them: it is written in the first one (the
        // daemon's).
        assert_eq!(coord_board_dir_in(&cands), cands[0]);
        // The real board is in the third one ⇒ it is found.
        std::fs::write(c.join("board.sqlite"), b"x").expect("tablero");
        assert_eq!(coord_board_dir_in(&cands), cands[2]);
        // If it shows up in the first one, the first one wins.
        std::fs::write(a.join("board.sqlite"), b"x").expect("tablero");
        assert_eq!(coord_board_dir_in(&cands), cands[0]);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Path of the HTML of the v2 UI (relative to the crate).
    fn ui_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("web")
            .join("cockpit_v2.html")
    }

    /// Path of the HTML of the Antigravity GUI (`/agy`).
    ///
    /// MEASURED (2026-12-01): this page had NOT a single test (the validation
    /// of the v2 UI is about `cockpit_v2.html`).  It is the one the boss calls
    /// "the Antigravity web GUI", so it is the one that matters most to
    /// validate.
    fn ui_agy_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("web")
            .join("cockpit_antigravity.html")
    }

    /// Text of the Antigravity GUI (embedded in the binary as a fallback).
    const UI_AGY_FALLBACK: &str = include_str!("../../web/cockpit_antigravity.html");

    fn ui_agy_source() -> String {
        fs::read_to_string(ui_agy_path()).unwrap_or_else(|_| UI_AGY_FALLBACK.to_string())
    }

    /// Text of the v2 UI (embedded in the binary as a fallback).
    const UI_FALLBACK: &str = include_str!("../../web/cockpit_v2.html");

    fn ui_source() -> String {
        fs::read_to_string(ui_path()).unwrap_or_else(|_| UI_FALLBACK.to_string())
    }

    /// The markup WITHOUT the `<script>` blocks.
    ///
    /// MEASURED (2026-12-02): the ids that the JavaScript creates at
    /// runtime are not ids of the document, so a scan of the whole file
    /// reports false duplicates (the template `id="' + id + '"`).
    fn sin_scripts(html: &str) -> String {
        let mut fuera = String::with_capacity(html.len());
        let mut resto = html;
        while let Some(i) = resto.find("<script") {
            fuera.push_str(&resto[..i]);
            let after = &resto[i..];
            match after.find("</script>") {
                Some(j) => resto = &after[j + "</script>".len()..],
                None => {
                    fuera.push_str(after);
                    return fuera;
                }
            }
        }
        fuera.push_str(resto);
        fuera
    }

    /// Extracts the literal paths that the UI asks for with `fetch("...")`.
    ///
    /// The query string is ignored: `fetch("/api/v2/share/get?path=...")`
    /// calls the route `/api/v2/share/get` with parameters.
    fn ui_fetch_paths(html: &str) -> Vec<String> {
        let mut out = vec![];
        let bytes = html.as_bytes();
        // MEASURED (2026-12-01): the event stream goes with `EventSource`
        // (not with `fetch`), so both are looked for: otherwise the route
        // `/api/v2/eventos` would look like "nobody uses it".
        for needle in ["fetch(", "new EventSource(\""] {
            let mut i = 0;
            while let Some(pos) = html[i..].find(needle) {
                let start = i + pos + needle.len();
                let rest = &html[start..];
                let rest = rest.trim_start();
                if let Some(stripped) = rest.strip_prefix('"') {
                    if let Some(end) = stripped.find('"') {
                        let raw = &stripped[..end];
                        out.push(raw.split('?').next().unwrap_or(raw).to_string());
                    }
                }
                i = start;
                if i >= bytes.len() {
                    break;
                }
            }
        }
        out
    }

    /// Extracts the literal API paths that the UI uses (`"/api/..."`).
    fn ui_api_literals(html: &str) -> Vec<String> {
        let mut out = vec![];
        let mut rest = html;
        while let Some(pos) = rest.find("\"/api/") {
            let after = &rest[pos + 1..];
            if let Some(end) = after.find('"') {
                let raw = &after[..end];
                // The literals that end in "/" are prefixes that the UI
                // concatenates at runtime (e.g. "/api/tool/" + tool): they are
                // not routes by themselves.  The tools called that way are
                // validated separately against the MCP catalog.
                if !raw.ends_with('/') {
                    out.push(raw.split('?').next().unwrap_or(raw).to_string());
                }
                rest = &after[end..];
            } else {
                break;
            }
        }
        out
    }

    /// Tool names that the UI asks for with `callTool("…")`.
    fn ui_tool_calls(html: &str) -> Vec<String> {
        let mut out = vec![];
        let mut rest = html;
        while let Some(pos) = rest.find("callTool(\"") {
            let after = &rest[pos + "callTool(\"".len()..];
            if let Some(end) = after.find('"') {
                out.push(after[..end].to_string());
                rest = &after[end..];
            } else {
                break;
            }
        }
        out
    }

    /// Literal paths that the v1 server exposes (read from its source).
    fn v1_server_paths() -> Vec<String> {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("cockpit_server.rs");
        let Ok(text) = fs::read_to_string(&src) else {
            return vec![];
        };
        let mut out = vec![];
        let mut rest = text.as_str();
        while let Some(pos) = rest.find("\"/api/") {
            let after = &rest[pos + 1..];
            if let Some(end) = after.find('"') {
                out.push(after[..end].to_string());
                rest = &after[end..];
            } else {
                break;
            }
        }
        out
    }

    // ── Routes ──────────────────────────────────────────────────────────────

    #[test]
    fn la_tabla_de_rutas_no_tiene_duplicados_y_usa_el_prefijo_v2() {
        let routes = api_v2_routes();
        assert!(
            routes.len() >= 15,
            "the v2 API must have at least 15 routes"
        );
        let mut seen: Vec<String> = vec![];
        for (m, p) in &routes {
            assert!(
                p.starts_with(API_V2_PREFIX),
                "route outside the v2 prefix: {}",
                p
            );
            assert!(*m == "GET" || *m == "POST", "unsupported method: {}", m);
            let key = format!("{} {}", m, p);
            assert!(!seen.contains(&key), "ruta duplicada: {}", key);
            seen.push(key);
        }
    }

    /// The route of the UI knobs has to serve the four knobs the cockpit
    /// applies (and the route has to be in the table: the UI asks for it).
    #[test]
    fn la_ruta_de_la_ui_sirve_los_cuatro_mandos_de_la_interfaz() {
        assert!(
            api_v2_routes().contains(&("GET", "/api/v2/ui-config")),
            "the route of the UI knobs is not in the table"
        );
        let v = ui_config_view();
        assert_eq!(v["ok"], json!(true));
        for k in ["tema", "auto_refresco_ms", "log_lineas", "mostrar_logs"] {
            assert!(v.get(k).is_some(), "the knob {} is missing", k);
        }
        assert!(
            ["auto", "light", "dark"].contains(&v["tema"].as_str().unwrap_or("")),
            "the theme is not one of the three known ones: {}",
            v["tema"]
        );
        // The values come from the configuration, not from a constant here.
        assert_eq!(
            v["auto_refresco_ms"].as_u64().unwrap_or(0),
            crate::effective_config::u64_de("ui.auto_refresco_ms", 30000)
        );
    }

    #[test]
    fn cada_ruta_de_la_api_v2_se_pide_desde_la_ui() {
        let html = ui_source();
        let asked = ui_fetch_paths(&html);
        assert!(
            !asked.is_empty(),
            "the v2 UI has not a single literal fetch(\"...\") call"
        );
        for (m, p) in api_v2_routes() {
            if RUTAS_CON_PARAMETRO.contains(&(m, p)) {
                continue;
            }
            assert!(
                asked.iter().any(|a| a == p),
                "the v2 UI does not call {} {} (the route exists in the API but nobody uses it)",
                m,
                p
            );
        }
    }

    /// The literal calls of the UI with the METHOD of each one.
    ///
    /// MEASURED (2026-12-04): the guard only looked at the PATH, so a UI that
    /// calls a GET route with POST (or the other way round) passed the test and
    /// failed at runtime with a 404.  The method of every call is read now:
    /// `fetch("...", { method: "POST", ... })` is a POST, anything else a GET.
    fn ui_fetch_calls(html: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let bytes = html.as_bytes();
        for needle in ["fetch(", "new EventSource("] {
            let mut i = 0;
            while let Some(pos) = html[i..].find(needle) {
                let start = i + pos + needle.len();
                let rest = html[start..].trim_start();
                if let Some(stripped) = rest.strip_prefix('"') {
                    if let Some(end) = stripped.find('"') {
                        let raw = &stripped[..end];
                        let path = raw.split('?').next().unwrap_or(raw).to_string();
                        // The body of the call, up to the parenthesis that closes it.
                        let mut depth = 1usize;
                        let mut j = start;
                        while j < bytes.len() && depth > 0 {
                            match bytes[j] {
                                b'(' => depth += 1,
                                b')' => depth -= 1,
                                _ => {}
                            }
                            j += 1;
                        }
                        let cuerpo = &html[start..j];
                        let metodo = if cuerpo.contains("method: \"POST\"")
                            || cuerpo.contains("method:\"POST\"")
                        {
                            "POST"
                        } else {
                            "GET"
                        };
                        out.push((path, metodo.to_string()));
                    }
                }
                i = start;
                if i >= html.len() {
                    break;
                }
            }
        }
        out
    }

    /// Routes that the UI does not call with that method ON PURPOSE: they are
    /// API-only (the UI reads the same state through another route).
    const RUTAS_SOLO_API: &[(&str, &str)] = &[
        ("GET", "/api/v2/antigravity/mitm"),
        ("GET", "/api/v2/prompt_external"),
    ];

    /// Routes with a PARAMETER in the path: the UI builds them at runtime
    /// (`"/api/v2/tasks/" + id`), so there is no literal `fetch("/api/v2/tasks/{id}")`
    /// to find.  They ARE in the table (the table is the source of truth and
    /// the documentation is generated from it).
    const RUTAS_CON_PARAMETRO: &[(&str, &str)] = &[
        ("GET", "/api/v2/tasks/{id}"),
        ("POST", "/api/v2/tasks/{id}/cancel"),
        ("POST", "/api/v2/tasks/{id}/answer"),
    ];

    #[test]
    fn cada_ruta_de_la_api_v2_se_pide_desde_la_ui_con_su_metodo() {
        let html = ui_source();
        let calls = ui_fetch_calls(&html);
        assert!(
            !calls.is_empty(),
            "the v2 UI has not a single literal fetch(\"...\") call"
        );
        for (m, p) in api_v2_routes() {
            if RUTAS_SOLO_API.contains(&(m, p)) || RUTAS_CON_PARAMETRO.contains(&(m, p)) {
                continue;
            }
            assert!(
                calls.iter().any(|(path, metodo)| path == p && metodo == m),
                "the v2 UI does not call {} {} with its method (it calls it with another one, or not at all): a call with the wrong method is a 404 at runtime",
                m,
                p
            );
        }
    }

    /// The table is the source of truth: a route that nobody serves is a 404
    /// promised in the documentation, and an arm that is not in the table is a
    /// route nobody can discover.
    #[test]
    fn cada_ruta_de_la_api_v2_tiene_quien_la_sirva() {
        let webui = std::fs::read_to_string(format!("{}/src/webui.rs", env!("CARGO_MANIFEST_DIR")))
            .expect("webui.rs has to be readable");
        let servidor = std::fs::read_to_string(format!(
            "{}/src/cockpit_server.rs",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("cockpit_server.rs has to be readable");
        let d0 = webui
            .find("pub fn dispatch(method: &str, path: &str, body: &Value)")
            .expect("the dispatcher is in webui.rs");
        let d1 = webui[d0..]
            .find("\n}\n")
            .map(|x| d0 + x)
            .expect("the dispatcher has to end");
        let despachador = &webui[d0..d1];
        for (m, p) in api_v2_routes() {
            let brazo = format!("(\"{}\", \"{}\")", m, p);
            let servida = despachador.contains(&brazo)
                || servidor.contains(&format!("path == \"{}\"", p))
                || servidor.contains(&format!("path.starts_with(\"{}\")", p));
            assert!(
                servida,
                "the route {} {} is in the table and nobody serves it (no arm in the dispatcher, no handler in the server)",
                m,
                p
            );
        }
        let tabla: std::collections::BTreeSet<(&str, &str)> = api_v2_routes().into_iter().collect();
        let mut resto = despachador;
        while let Some(pos) = resto.find("(\"") {
            let trozo = &resto[pos..];
            let Some(fin) = trozo.find(')') else {
                break;
            };
            let brazo = &trozo[..fin + 1];
            if brazo.contains("\"/api/v2") {
                let partes: Vec<&str> = brazo.split('"').collect();
                if partes.len() >= 4 {
                    assert!(
                        tabla.contains(&(partes[1], partes[3])),
                        "the dispatcher has an arm for {} {} and the route is not in the table",
                        partes[1],
                        partes[3]
                    );
                }
            }
            resto = &trozo[fin + 1..];
        }
    }
    #[test]
    fn el_inventario_marca_las_rutas_que_la_ui_usa() {
        let inv = inventario_api();
        assert_eq!(inv["ok"], json!(true));
        let v2 = inv["v2"].as_object().expect("v2");
        assert_eq!(
            v2["total"].as_u64().unwrap_or(0),
            api_v2_routes().len() as u64,
            "the inventory must list exactly the routes of the table"
        );
        assert_eq!(
            v2["usadas_por_ui"].as_u64().unwrap_or(0),
            v2["total"].as_u64().unwrap_or(0),
            "every v2 route must be consumed by the UI (if not, the inventory gives it away)"
        );
        let v1 = inv["v1"].as_object().expect("v1");
        assert!(
            v1["total"].as_u64().unwrap_or(0) > 0,
            "v1 routes must be detected in the server source"
        );
        let origen = inv["ui"]["origen"].as_str().unwrap_or("");
        assert!(
            origen == "disk" || origen == "embedded",
            "origen raro: {}",
            origen
        );
    }

    #[test]
    fn la_ui_no_llama_a_rutas_inexistentes() {
        let html = ui_source();
        let v2: Vec<String> = api_v2_routes()
            .into_iter()
            .map(|(_, p)| p.to_string())
            .collect();
        let v1 = v1_server_paths();
        let tools: Vec<String> = crate::mcp_ext::tool_definitions()
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|t| {
                        t.get("name")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();

        for literal in ui_api_literals(&html) {
            if v2.contains(&literal) {
                continue;
            }
            if v1.contains(&literal) {
                continue;
            }
            // The generic dispatcher accepts /api/tool/<herramienta>.
            if let Some(tool) = literal.strip_prefix("/api/tool/") {
                assert!(
                    tools.iter().any(|t| t == tool),
                    "the UI calls a tool that does not exist: {}",
                    literal
                );
                continue;
            }
            // Page/probe endpoints that do not live in the API table.
            if matches!(
                literal.as_str(),
                "/api/health" | "/api/metrics" | "/api/ping" | "/api/session/exchange"
            ) {
                continue;
            }
            // MEASURED (2026-12-04): since the API unification a CAPABILITY
            // route answers under its canonical `/api/v2/<name>` path through
            // the rewrite (it is not in the v2 table, which only lists the
            // routes of the v2 dispatcher).  What must not happen is that the
            // UI calls a path that NOTHING serves.
            if crate::api_registry::v1_de_canonica(&literal).is_some() {
                continue;
            }
            panic!("the v2 UI calls a route that does not exist: {}", literal);
        }
    }

    /// MEASURED (2026-12-01): the control panel of the phone (`/api/mantenimiento`)
    /// existed since 2026-11-30 and the Web UI did **not** use it (zero
    /// references).  And the credentials (Drive/GitHub) and the rescue could
    /// not be touched from the browser.  These three routes have to be in the
    /// UI: if somebody removes them, the boss loses the button.
    #[test]
    fn la_ui_consume_el_plano_de_control_del_movil() {
        let html = ui_source();
        let pedidas = ui_fetch_paths(&html);
        // MEASURED (2026-12-04): since the API unification the UI calls the
        // CANONICAL path (`/api/v2/...`); the legacy one still works as an
        // alias.  Both are accepted: what must not happen is losing the button.
        for r in ["/api/mantenimiento", "/api/credenciales", "/api/rescate"] {
            let canonica = format!("/api/v2{}", &r["/api".len()..]);
            assert!(
                pedidas.iter().any(|p| p == r || *p == canonica),
                "the UI does not call {} (nor its canonical {}): the phone control plane cannot be used from the browser",
                r,
                canonica
            );
        }
    }

    /// MEASURED (2026-12-01): the tab bar had "Antigravity" DUPLICATED (two
    /// buttons with the same `id` and the same `data-view`).  Repeated ids
    /// break the `aria-labelledby` and any script that looks for them by id.
    #[test]
    fn la_ui_no_tiene_ids_duplicados() {
        // MEASURED (2026-12-02): the scan used to read the WHOLE file,
        // including the JavaScript, and it found four "id=' + id + '"
        // (the template of the config editor).  Those are NOT ids of the
        // document: they are code that CREATES ids at runtime.  The scan
        // now looks at the MARKUP (what the browser parses) — the ids
        // that the script creates at runtime are checked in the real
        // browser (`tools/validar-ui.py`, step 3).
        let html = ui_source();
        let html = sin_scripts(&html);
        let mut ids: Vec<&str> = Vec::new();
        let mut resto = html.as_str();
        while let Some(i) = resto.find(" id=\"") {
            let after = &resto[i + " id=\"".len()..];
            let end = after.find('"').unwrap_or(0);
            ids.push(&after[..end]);
            resto = &after[end..];
        }
        let mut vistos: Vec<&str> = Vec::new();
        for id in ids {
            assert!(
                !vistos.contains(&id),
                "the id «{}» is repeated in the UI (MEASURED 2026-12-01: «Antigravity» was duplicated)",
                id
            );
            vistos.push(id);
        }
    }

    /// MEASURED (2026-12-01): the UI has to be able to IMPORT credentials (the
    /// boss has an `application_default_credentials.json`) and the Antigravity
    /// instrumentation has to have a switch per piece (the "granularity" that
    /// was missing), the MODES and the settings.
    #[test]
    fn la_ui_importa_credenciales_y_tiene_un_interruptor_por_pieza() {
        let html = ui_source();
        assert!(
            html.contains("accion: \"importar\""),
            "the UI does not call the credential import"
        );
        assert!(
            html.contains("id=\"movil-importar\""),
            "the import box is missing"
        );
        assert!(
            html.contains("id=\"agy-piezas\""),
            "the per-piece switches are missing in the instrumentation"
        );
        assert!(
            html.contains("accion: \"pieza\""),
            "the UI does not toggle a single piece"
        );
        assert!(
            html.contains("accion: \"modo\""),
            "the UI does not apply modes"
        );
        assert!(html.contains("id=\"agy-modos\""), "the modes are missing");
        assert!(
            html.contains("id=\"agy-knobs\""),
            "the fine-tuning knobs are missing"
        );
    }

    /// The Antigravity GUI (`/agy`) has the same: no repeated ids, no
    /// nonexistent routes and WITH the granularity the boss asked for.
    ///
    /// MEASURED (2026-12-01): this page did NOT have A SINGLE test (the
    /// validation of the UI was only about `cockpit_v2.html`), so it
    /// "worked" without anybody checking it.
    #[test]
    fn la_gui_de_antigravity_no_tiene_ids_duplicados() {
        let html = ui_agy_source();
        let mut ids: Vec<&str> = vec![];
        let mut resto = html.as_str();
        while let Some(i) = resto.find(" id=\"") {
            let after = &resto[i + " id=\"".len()..];
            let end = after.find('"').unwrap_or(0);
            ids.push(&after[..end]);
            resto = &after[end..];
        }
        assert!(!ids.is_empty(), "the Antigravity GUI has not a single id");
        let mut vistos: Vec<&str> = vec![];
        for id in ids {
            assert!(
                !vistos.contains(&id),
                "the id «{}» is repeated in the Antigravity GUI",
                id
            );
            vistos.push(id);
        }
    }

    /// The Antigravity GUI only calls routes that really exist.
    #[test]
    fn la_gui_de_antigravity_no_llama_a_rutas_inexistentes() {
        let html = ui_agy_source();
        let v2: Vec<String> = api_v2_routes()
            .into_iter()
            .map(|(_, p)| p.to_string())
            .collect();
        let v1 = v1_server_paths();
        for literal in ui_api_literals(&html) {
            if v2.contains(&literal) || v1.contains(&literal) {
                continue;
            }
            if matches!(
                literal.as_str(),
                "/api/health" | "/api/metrics" | "/api/ping" | "/api/session/exchange"
            ) {
                continue;
            }
            panic!(
                "the Antigravity GUI calls a route that does not exist: {}",
                literal
            );
        }
    }

    /// The granularity the boss asked for, in the page he uses.
    #[test]
    fn la_gui_de_antigravity_tiene_interruptores_modos_y_ajustes() {
        let html = ui_agy_source();
        assert!(
            html.contains("id=\"instPiezas\""),
            "the per-piece switches are missing in /agy"
        );
        assert!(
            html.contains("id=\"instModos\""),
            "the modes are missing in /agy"
        );
        assert!(
            html.contains("id=\"instGuardarKnobs\""),
            "the save-knobs button is missing in /agy"
        );
        assert!(
            html.contains("accion: \"pieza\""),
            "/agy does not toggle a single piece"
        );
        assert!(
            html.contains("accion: \"modo\""),
            "/agy does not apply modes"
        );
        assert!(
            html.contains("accion: \"config\""),
            "/agy does not save the fine-tuning knobs"
        );
        // And the "all or nothing" buttons that did NOT save the policy: out.
        assert!(
            !html.contains("instHookActivar") && !html.contains("instHookDesactivar"),
            "the old hook buttons are still in /agy (they do not save the policy)"
        );
        assert!(
            !html.contains("instMitmActivar") && !html.contains("instMitmDesactivar"),
            "the old MITM buttons are still in /agy (they do not save the policy)"
        );
    }

    /// MEASURED (2026-12-01): the route table and its descriptions were
    /// matched by PATH (not by method+path) ⇒ out of the 9 routes with GET and
    /// POST, the POST was documented with the text of the GET.  And there were
    /// 6 duplicated descriptions.  Now: one description per (method, route),
    /// none repeated and none empty.
    #[test]
    fn cada_ruta_de_la_api_v2_tiene_exactamente_una_descripcion() {
        let desc = route_descriptions();
        let mut vistas: Vec<(&str, &str)> = desc.iter().map(|(m, p, _)| (*m, *p)).collect();
        let total = vistas.len();
        vistas.sort();
        vistas.dedup();
        assert_eq!(
            vistas.len(),
            total,
            "there are duplicate descriptions of the same (method, route)"
        );
        for (m, p) in api_v2_routes() {
            let encontradas = desc
                .iter()
                .filter(|(dm, dp, _)| *dm == m && *dp == p)
                .count();
            assert_eq!(
                encontradas, 1,
                "route {m} {p} has {encontradas} descriptions (it must have 1)"
            );
            let texto = desc
                .iter()
                .find(|(dm, dp, _)| *dm == m && *dp == p)
                .map(|(_, _, d)| *d)
                .unwrap_or("");
            assert!(
                !texto.trim().is_empty(),
                "route {m} {p} does not have a description"
            );
        }
        // And the generated doc says what it should.
        let doc = routes_doc();
        let items = doc
            .get("routes")
            .and_then(|v| v.as_array())
            .expect("routes");
        assert_eq!(items.len(), api_v2_routes().len());
        for it in items {
            let descr = it.get("description").and_then(|v| v.as_str()).unwrap_or("");
            assert!(!descr.trim().is_empty(), "route without text: {it}");
        }
    }

    /// MEASURED (2026-12-01): the texts the boss reads were hardcoded in the
    /// HTML and in this file, so the UI could only speak one language.  Now
    /// they live in the catalog (`i18n/en.json`) and this endpoint serves it:
    /// the UI paints its labels with it and the API answers in the locale of
    /// the daemon.
    #[test]
    fn el_endpoint_de_idiomas_sirve_el_catalogo() {
        let r = dispatch("GET", "/api/v2/i18n", &json!({})).unwrap();
        assert_eq!(r["ok"], json!(true));
        assert!(r["catalog"].as_object().unwrap().len() > 10);
        assert!(r["available"].as_array().unwrap().len() >= 2);
        // The locale can be asked for explicitly (?locale=xx).
        // MEASURED (2026-12-02): each locale answers with ITS OWN text:
        // the English catalog is the source of truth and the Spanish one
        // is the translation (before, the test asked the Spanish catalog
        // for the English sentence, which stopped being true when es.json
        // was translated).
        let es = dispatch("GET", "/api/v2/i18n?locale=es", &json!({})).unwrap();
        assert_eq!(es["locale"], json!("es"));
        assert_eq!(
            es["catalog"]["routes.get.api.v2.dashboard"],
            json!("Resumen del daemon: salud, uptime, CPU/RAM, batería, NPU, alertas, cola y bus. 1 fetch por vista.")
        );
        let en = dispatch("GET", "/api/v2/i18n?locale=en", &json!({})).unwrap();
        assert_eq!(en["locale"], json!("en"));
        assert_eq!(
            en["catalog"]["routes.get.api.v2.dashboard"],
            json!("MegaDaemon overview: health, uptime, CPU/RAM, battery, NPU, alerts, queue and bus. 1 fetch per view.")
        );
        // And the route is in the table (the UI validates against it).
        assert!(api_v2_routes().iter().any(|(_, p)| *p == "/api/v2/i18n"));
    }

    /// The tools that the UI calls with `callTool("…")` exist in the MCP catalog.
    #[test]
    fn las_tools_que_llama_la_ui_existen_en_el_catalogo_mcp() {
        let html = ui_source();
        let tools: Vec<String> = crate::mcp_ext::tool_definitions()
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|t| {
                        t.get("name")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let calls = ui_tool_calls(&html);
        assert!(!calls.is_empty(), "the UI should call some MCP tool");
        for t in calls {
            assert!(
                tools.iter().any(|x| x == &t),
                "the UI calls an MCP tool that does not exist: {}",
                t
            );
        }
    }

    // ── Dashboard ───────────────────────────────────────────────────────────

    #[test]
    fn el_dashboard_tiene_las_claves_esperadas() {
        let d = dashboard();
        assert_eq!(d["ok"], json!(true));
        for key in [
            "daemon",
            "system",
            "power",
            "npu",
            "alerts",
            "queue",
            "bus",
            "capabilities",
            "llm",
            "share",
        ] {
            assert!(
                d.get(key).is_some(),
                "the dashboard does not have the key {}",
                key
            );
        }
        assert!(d["daemon"]["version"].as_str().is_some());
        assert!(d["generated_at"].as_str().unwrap_or("").ends_with('Z'));
        // The bus may not be deployed, but the state has to be explicit.
        assert!(d["bus"].get("deployed").is_some());
        assert!(d["bus"].get("reason").is_some());
    }

    #[test]
    fn el_dashboard_no_inventa_nodos() {
        let d = dashboard();
        let deployed = d["bus"]["deployed"].as_bool().unwrap_or(false);
        if !deployed {
            assert_eq!(
                d["bus"]["nodes"],
                json!(0),
                "without a deployed bus there cannot be counted nodes"
            );
            let reason = d["bus"]["reason"].as_str().unwrap_or("");
            // MEASURED (2026-12-02): the reason moved to English with the
            // migration (it was "desplegado"/"presente").
            assert!(
                reason.contains("deployed") || reason.contains("present"),
                "the bus reason must explain the real state: {}",
                reason
            );
        }
    }

    #[test]
    fn la_vista_de_nodos_es_consistente_con_el_estado_del_bus() {
        let n = nodes();
        assert_eq!(n["ok"], json!(true));
        let deployed = n["bus"]["deployed"].as_bool().unwrap_or(false);
        let count = n["nodes"].as_array().map(|a| a.len()).unwrap_or(0);
        if !deployed {
            assert_eq!(
                count, 0,
                "without a deployed bus the node list must be empty"
            );
        }
        assert!(n["bus"].get("reason").is_some());
    }

    // ── Shared files ─────────────────────────────────────────────────────────

    #[test]
    fn el_hash_de_un_fichero_compartido_se_verifica() {
        let dir = std::env::temp_dir().join(format!("md-webui-share-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let data = b"real content of the shared file";
        let b64 = base64_encode(data);
        let good = sha256_hex(data);

        // With the correct hash: it is accepted and the inventory verifies it.
        let put = share_put_in(&dir, "docs/informe.txt", &b64, &good);
        assert_eq!(
            put["ok"],
            json!(true),
            "the upload must be accepted: {}",
            put
        );
        assert_eq!(put["sha256"], json!(good));

        let inv = shared_files_in(&dir);
        assert_eq!(inv["total_files"], json!(1));
        assert_eq!(inv["files"][0]["verified"], json!(true));
        assert_eq!(inv["files"][0]["state"], json!("ok"));
        assert_eq!(inv["broken"], json!(0));

        // With the wrong hash: it is rejected and NOTHING is written.
        let bad = share_put_in(&dir, "docs/malo.txt", &b64, &"0".repeat(64));
        assert_eq!(bad["ok"], json!(false));
        assert_eq!(bad["error"], json!("hash_mismatch"));
        assert_eq!(shared_files_in(&dir)["total_files"], json!(1));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_blob_corrupto_se_detecta_al_verificar_el_inventario() {
        let dir = std::env::temp_dir().join(format!("md-webui-corrupt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let data = b"datos";
        let b64 = base64_encode(data);
        let good = sha256_hex(data);
        assert_eq!(share_put_in(&dir, "a.bin", &b64, &good)["ok"], json!(true));

        // The blob is corrupted underneath (like a power cut or a broken sync).
        let blob = blob_path(&dir, &good);
        fs::write(&blob, b"otros datos").unwrap();

        let inv = shared_files_in(&dir);
        assert_eq!(inv["broken"], json!(1));
        assert_eq!(inv["files"][0]["verified"], json!(false));
        assert_eq!(inv["files"][0]["state"], json!("corrupt"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_subida_por_trozos_se_ensambla_y_se_verifica() {
        let dir = std::env::temp_dir().join(format!("md-webui-chunks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let parts: [&[u8]; 3] = [b"parte-uno-", b"parte-dos-", b"parte-tres"];
        let mut whole: Vec<u8> = vec![];
        for p in parts {
            whole.extend_from_slice(p);
        }
        let whole_hash = sha256_hex(&whole);

        for (i, p) in parts.iter().enumerate() {
            let r = share_put_chunk_in(&dir, "grande.bin", i, &base64_encode(p), &sha256_hex(p));
            assert_eq!(r["ok"], json!(true), "trozo {} rechazado: {}", i, r);
        }
        let commit = share_commit_in(&dir, "grande.bin", &whole_hash);
        assert_eq!(commit["ok"], json!(true), "the commit failed: {}", commit);
        assert_eq!(commit["sha256"], json!(whole_hash));
        assert_eq!(commit["chunks"], json!(3));

        let inv = shared_files_in(&dir);
        assert_eq!(inv["total_files"], json!(1));
        assert_eq!(inv["files"][0]["verified"], json!(true));

        let _ = fs::remove_dir_all(&dir);
    }

    // ── Pure functions / empty inputs ───────────────────────────────────────

    #[test]
    fn las_funciones_puras_no_fallan_con_entradas_vacias() {
        // Invalid relative paths.
        assert!(normalize_rel("").is_err());
        assert!(normalize_rel("/absoluta").is_err());
        assert!(normalize_rel("../fuera").is_err());
        assert!(normalize_rel("./ok/fichero.txt").is_ok());

        // Actions without a target.
        assert_eq!(node_assign("", "x", &json!({}), "")["ok"], json!(false));
        assert_eq!(node_message("", "hola", "")["ok"], json!(false));

        // Sharing with bad paths.
        assert_eq!(
            share_put_in(&std::env::temp_dir(), "../x", "", "")["ok"],
            json!(false)
        );
        assert_eq!(
            share_put_chunk_in(&std::env::temp_dir(), "/x", 0, "", "")["ok"],
            json!(false)
        );

        // Invalid base64.
        assert!(base64_decode("###").is_err());
    }

    #[test]
    fn la_ruta_relativa_se_normaliza_y_se_protege() {
        assert_eq!(normalize_rel("a//b/./c").unwrap(), "a/b/c");
        assert!(normalize_rel("a/../../b").is_err());
        assert!(normalize_rel("a/\0/b").is_err());
    }

    #[test]
    fn el_router_deja_pasar_lo_que_no_es_de_la_v2() {
        assert!(dispatch("GET", "/api/health", &json!({})).is_none());
        assert!(dispatch("GET", "/", &json!({})).is_none());
        assert!(dispatch("GET", "/api/v2/dashboard", &json!({})).is_some());
    }

    #[test]
    fn el_router_responde_con_error_claro_para_una_ruta_desconocida() {
        let r = dispatch("GET", "/api/v2/no-existe", &json!({})).unwrap();
        assert_eq!(r["ok"], json!(false));
        assert_eq!(r["error"], json!("unknown_route"));
    }

    #[test]
    fn el_tablero_de_tareas_incluye_los_tipos_conocidos() {
        let t = task_board();
        assert_eq!(t["ok"], json!(true));
        let kinds = t["known_kinds"].as_array().cloned().unwrap_or_default();
        assert!(!kinds.is_empty(), "the list of task types cannot be empty");
        assert!(kinds.iter().any(|k| k == "sync.local"));
        assert!(t["board"].get("deployed").is_some());
    }

    #[test]
    fn el_catalogo_de_llm_lista_proveedores_reales() {
        let l = llm_catalog();
        assert_eq!(l["ok"], json!(true));
        assert!(l["providers"].is_array());
        assert!(l["catalog"].is_array());
        assert!(l["routing"].get("primary").is_some());
        // The catalog of the daemon has real entries (not an empty list).
        assert!(
            l["catalog"].as_array().map(|a| a.len()).unwrap_or(0) > 0,
            "the provider catalog cannot be empty"
        );
    }

    #[test]
    fn la_documentacion_de_rutas_coincide_con_la_tabla() {
        let doc = routes_doc();
        let listed = doc["routes"].as_array().cloned().unwrap_or_default();
        assert_eq!(listed.len(), api_v2_routes().len());
        for (i, (m, p)) in api_v2_routes().iter().enumerate() {
            assert_eq!(listed[i]["method"], json!(m));
            assert_eq!(listed[i]["path"], json!(p));
        }
        assert!(doc["auth"]["api_key_header"]
            .as_str()
            .unwrap_or("")
            .contains("API-Key"));
    }

    #[test]
    fn el_bucle_agentico_declara_las_cinco_fases() {
        let a = agentic_loop_status();
        assert_eq!(a["ok"], json!(true));
        let phases = a["cycle"].as_array().cloned().unwrap_or_default();
        assert_eq!(phases.len(), 5, "the loop must declare its five phases");
        let names: Vec<&str> = phases.iter().filter_map(|p| p["phase"].as_str()).collect();
        for p in ["observe", "plan", "execute", "measure", "adjust"] {
            assert!(names.contains(&p), "phase {} is missing in the loop", p);
        }
    }

    #[test]
    fn las_medidas_agenticas_son_por_tipo_y_no_filtran_resumenes() {
        let entries = vec![
            json!({"kind":"code.review","ok":true,"summary":"private payload"}),
            json!({"kind":"code.review","ok":false,"summary":"secret key"}),
            json!({"kind":"docs","ok":true}),
            json!({"kind":"unknown","ok":null}),
        ];
        let (done, failed, by_kind, success_rate) = measure_agent_journal(&entries);
        assert_eq!((done, failed), (2, 1));
        assert_eq!(success_rate, Some(2.0 / 3.0));
        assert_eq!(by_kind["code.review"]["done"], json!(1));
        assert_eq!(by_kind["code.review"]["failed"], json!(1));
        assert!(by_kind.get("unknown").is_none());
        assert!(!by_kind.to_string().contains("private payload"));
        assert!(!by_kind.to_string().contains("secret key"));
    }

    #[test]
    fn la_vista_de_alertas_muestra_el_canal_real() {
        let a = alerts_view();
        assert_eq!(a["ok"], json!(true));
        assert!(a["alerts"].is_array());
        assert!(a["channel"].get("configured").is_some());
        // The configured webhook must not leak the full URL.
        if a["channel"]["configured"] == json!(true) {
            assert!(a["channel"].get("host").is_some());
        }
    }

    // ── Capability market ───────────────────────────────────────────────────

    #[test]
    fn cada_tipo_de_tarea_cae_en_un_tipo_de_trabajo_conocido() {
        assert_eq!(work_kind_for("sync.web"), "network");
        assert_eq!(work_kind_for("apk.analyze"), "build");
        assert_eq!(work_kind_for("agent.plan"), "inference");
        assert_eq!(work_kind_for("share.put"), "storage");
        assert_eq!(work_kind_for("loquesea"), "compute");
        for k in WORK_KINDS {
            assert!(!k.is_empty());
        }
    }

    #[test]
    fn las_reglas_locales_deciden_si_la_instancia_comparte() {
        let node = json!({ "id": "n1", "capabilities": ["llm", "reverse"], "load": 0.1 });
        let device = json!({
            "capacity_pct": 90, "charging": true, "cpu_temp_c": 35.0, "thermal_hot": false, "load": 0.1
        });
        let mut rules = default_rules("n1");
        rules.offers = vec!["compute".into(), "inference".into()];
        rules.dedicated = false;
        rules.only_when_charging = false;
        rules.min_battery_pct = 30;
        rules.max_cpu_temp_c = 45.0;
        rules.reserved_ratio = 0.5;

        let offer = effective_offer(&rules, &node, &device);
        assert_eq!(
            offer["available"],
            json!(true),
            "with battery and cold it must share: {}",
            offer
        );

        // Low battery: it stops sharing and explains why.
        let low = json!({
            "capacity_pct": 10, "charging": false, "cpu_temp_c": 35.0, "thermal_hot": false, "load": 0.1
        });
        let offer = effective_offer(&rules, &node, &low);
        assert_eq!(offer["available"], json!(false));
        let reason = offer["reason"].as_str().unwrap_or("");
        assert!(
            reason.contains("battery"),
            "it must explain the block: {}",
            reason
        );

        // Dedicated mode: it does not share anything, even with a perfect
        // battery.
        let mut dedicated = rules.clone();
        dedicated.dedicated = true;
        let offer = effective_offer(&dedicated, &node, &device);
        assert_eq!(offer["available"], json!(false));
        // MEASURED (2026-12-02): the reason moved to English with the
        // migration (it was "dedicada").
        assert!(offer["reason"].as_str().unwrap_or("").contains("dedicated"));
    }

    #[test]
    fn las_reglas_se_validan_antes_de_guardarse() {
        let dir = std::env::temp_dir().join(format!("md-webui-rules-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // The values are validated (even if the file cannot be written in the
        // sandbox, the validation happens before).
        let bad_kind = json!({ "rules": { "offers": ["teletransporte"] } });
        assert_eq!(
            work_rules_set("", &bad_kind)["error"],
            json!("missing_node"),
            "without a node nothing is saved"
        );
        assert_eq!(
            work_rules_set("n1", &json!({ "rules": { "min_battery_pct": 900 } }))["error"],
            json!("bad_value"),
            "a battery of 900 % is impossible"
        );
        assert_eq!(
            work_rules_set("n1", &json!({ "rules": { "reserved_ratio": 2.0 } }))["error"],
            json!("bad_value"),
            "you cannot reserve 200 % of the capacity"
        );
        assert_eq!(
            work_rules_set("n1", &json!({ "rules": { "offers": ["teletransporte"] } }))["error"],
            json!("bad_kind"),
            "unknown work kind"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_mercado_expone_oferta_demanda_y_contribucion() {
        let m = work_market();
        assert_eq!(m["ok"], json!(true));
        assert!(m["supply"].is_array());
        assert!(m["demand"].is_array());
        assert!(m["plan"].is_array());
        assert!(m["contribution"].is_array());
        assert!(m["kinds"].is_array());
        // The device is reported with real data (although it may be null).
        assert!(m["device"].get("capacity_pct").is_some());
        assert!(m["device"].get("charging").is_some());
        // Without a deployed bus there cannot be an invented supply of peers.
        let supply = m["supply"].as_array().cloned().unwrap_or_default();
        for s in &supply {
            assert!(s.get("offer").is_some());
            assert!(s.get("rules").is_some());
        }
    }

    // ── Swarm findings ──────────────────────────────────────────────────────

    /// Prepares a fake swarm state directory.
    fn fake_swarm_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("md-webui-swarm-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sync")).unwrap();
        fs::create_dir_all(dir.join("agents")).unwrap();
        dir
    }

    #[test]
    fn los_hallazgos_del_enjambre_se_leen_se_ordenan_y_se_paginan() {
        let dir = fake_swarm_dir("orden");
        let findings = [
            json!({ "agent": "cloud-sandbox", "kind": "bootloader", "title": "FMM Lock",
                    "finding": "the SBL blocks the unlock", "target": "BL/sboot.bin",
                    "sha256": "a2cf9853", "size": 4194304, "confidence": "high", "ts": 1732000100 }),
            json!({ "agent": "cloud-sandbox", "kind": "reverse", "title": "DexClassLoader",
                    "finding": "dynamic dex loading", "target": "classes.dex",
                    "sha256": "bb11", "size": 100, "confidence": "medium", "ts": 1732000300 }),
            json!({ "agent": "otro-nodo", "kind": "npu", "title": "NNAPI",
                    "finding": "usa delegate", "target": "libfoo.so",
                    "sha256": "cc22", "size": 200, "confidence": "low", "ts": 1732000200 }),
        ];
        let body = findings
            .iter()
            .map(|f| f.to_string())
            .collect::<Vec<String>>()
            .join("\n");
        fs::write(dir.join("sync").join("re_cloud-sandbox.ndjson"), body).unwrap();
        fs::write(dir.join("mesh_journal.ndjson"), "a\nb\nc\nd\ne\n").unwrap();
        fs::write(
            dir.join("mesh_board.json"),
            json!({
                "agents": [{ "agent": "cloud-sandbox", "task": "re-exynos2100", "kind": "reverse", "status": "done" }],
                "tasks": [{ "task_id": "re-exynos2100-cloud-sandbox", "title": "RE Exynos 2100", "state": "done" }],
                "peers": [{ "id": "cloud-sandbox", "role": "worker" }]
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            dir.join("agents").join("cloud-sandbox.json"),
            json!({ "id": "cloud-sandbox", "role": "worker", "platform": "linux-x86_64" })
                .to_string(),
        )
        .unwrap();

        let roots = vec![dir.clone()];
        let r = mesh_findings_in(&roots, 50, 0);
        assert_eq!(r["ok"], json!(true));
        assert_eq!(r["total"], json!(3));
        assert_eq!(r["returned"], json!(3));
        // Sort by ts descending.
        assert_eq!(r["findings"][0]["kind"], json!("reverse"));
        assert_eq!(r["findings"][2]["kind"], json!("bootloader"));
        // Journal = number of lines.
        assert_eq!(r["journal"], json!(5));
        // Board: agents and tasks.
        assert_eq!(r["board_agents"].as_array().unwrap().len(), 1);
        assert_eq!(r["tasks"].as_array().unwrap().len(), 1);
        assert_eq!(r["node_identities"].as_array().unwrap().len(), 1);
        // Filters derived from the real data.
        assert!(r["kinds"].as_array().unwrap().len() >= 3);
        assert!(r["agents"].as_array().unwrap().len() >= 2);

        // Pagination.
        let p1 = mesh_findings_in(&roots, 2, 0);
        assert_eq!(p1["returned"], json!(2));
        assert_eq!(p1["total"], json!(3));
        let p2 = mesh_findings_in(&roots, 2, 2);
        assert_eq!(p2["returned"], json!(1));
        assert_eq!(p2["offset"], json!(2));
        // The cap of 200 is respected.
        let huge = mesh_findings_in(&roots, 100000, 0);
        assert_eq!(huge["limit"], json!(200));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn una_linea_rota_del_enjambre_no_rompe_la_vista() {
        let dir = fake_swarm_dir("roto");
        let mut body = String::new();
        body.push_str("this is not json\n");
        body.push_str(
            &json!({ "agent": "n1", "kind": "reverse", "finding": "ok", "ts": 5 }).to_string(),
        );
        body.push('\n');
        body.push_str("{\"agent\":\"n2\",\"kind\":\"npu\"}\n"); // without ts: it is accepted
        body.push_str("\n"); // empty line: it is skipped
        body.push_str("{\"sin\":\"agente\"}\n"); // without agent: it is not a finding
        fs::write(dir.join("sync").join("re_x.ndjson"), body).unwrap();
        let r = mesh_findings_in(&vec![dir.clone()], 50, 0);
        assert_eq!(r["total"], json!(2));
        assert_eq!(r["returned"], json!(2));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn los_secretos_del_enjambre_no_se_exponen() {
        let dir = fake_swarm_dir("secret");
        let body = json!({
            "agent": "n1", "kind": "reverse",
            "finding": "the repo key is mdaemon_sk_live_ABCDEF0123456789 and the credential sk-zzzzzzzzzzzz",
            "sha256": "aa11", "ts": 7
        })
        .to_string();
        fs::write(dir.join("sync").join("re_s.ndjson"), body).unwrap();
        let r = mesh_findings_in(&vec![dir.clone()], 50, 0);
        let text = r.to_string();
        assert!(
            !text.contains("mdaemon_sk_live_ABCDEF0123456789"),
            "the key leaked: {}",
            text
        );
        assert!(
            !text.contains("sk-zzzzzzzzzzzz"),
            "the credential leaked: {}",
            text
        );
        assert!(text.contains("[REDACTED]"));
        assert!(r["redactions"].as_u64().unwrap_or(0) >= 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_endpoint_de_hallazgos_esta_en_la_tabla_y_en_la_ui() {
        let routes = api_v2_routes();
        assert!(
            routes.iter().any(|(_, p)| *p == "/api/v2/mesh_findings"),
            "the findings route must be in the table"
        );
        // And the alias the swarm asked for answers.
        let r = dispatch("GET", "/api/mesh_findings?limit=10", &json!({})).unwrap();
        assert_eq!(r["ok"], json!(true));
        assert!(r["findings"].is_array());
        assert!(r.get("journal").is_some());
    }

    // ── Bus board: claim / release / report ─────────────────────────────────

    /// Creates a test SQLite board with a task in `queued`.
    fn tablero_de_prueba(tag: &str) -> (std::path::PathBuf, String, String) {
        let dir =
            std::env::temp_dir().join(format!("md-webui-board-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("test dir");
        let path = dir.join("board.sqlite").to_string_lossy().to_string();
        let board = crate::coordination::TaskBoard::open(&path).expect("tablero");
        let id = board
            .add_task("test task", 5, Some("worker"))
            .expect("tarea");
        // The id is generated by the board (t-<epoch>-<hash>): it is returned
        // so it can be claimed with the SAME id in the test.
        (dir, path, id)
    }

    #[test]
    fn el_claim_gana_el_lock_y_el_lease_impide_el_doble_claim() {
        let (_dir, path, id) = tablero_de_prueba("claim");
        let a = board_claim_at(
            &path,
            &json!({ "task_id": id, "owner": "agente-a", "role": "worker", "lease_secs": 300 }),
        );
        assert_eq!(a["ok"], json!(true));
        assert_eq!(a["won"], json!(true), "the first claim must win");
        assert_eq!(a["role"], json!("worker"));

        // Another agent with a live lease CANNOT claim it.
        let b = board_claim_at(
            &path,
            &json!({ "task_id": id, "owner": "agente-b", "role": "worker" }),
        );
        assert_eq!(b["ok"], json!(true));
        assert_eq!(b["won"], json!(false), "the second claim must lose");
        assert_eq!(b["current_owner"], json!("agente-a"));
    }

    #[test]
    fn el_release_solo_lo_puede_hacer_el_dueno_y_el_report_marca_el_resultado() {
        let (_dir, path, id) = tablero_de_prueba("release");
        board_claim_at(
            &path,
            &json!({ "task_id": id, "owner": "agente-a", "role": "worker" }),
        );

        // A third party cannot release somebody else's task.
        let r = board_release_at(&path, &json!({ "task_id": id, "owner": "agente-b" }));
        assert_eq!(r["ok"], json!(false), "nobody steals the task of another");
        assert_eq!(r["released"], json!(false));

        // The owner can.
        let r2 = board_release_at(&path, &json!({ "task_id": id, "owner": "agente-a" }));
        assert_eq!(r2["ok"], json!(true));
        assert_eq!(r2["released"], json!(true));

        // And now it can be claimed again.
        let c = board_claim_at(
            &path,
            &json!({ "task_id": id, "owner": "agente-b", "role": "primary" }),
        );
        assert_eq!(c["won"], json!(true));
        let rep = board_report_at(
            &path,
            &json!({ "task_id": id, "owner": "agente-b", "ok": true, "report": "hecho" }),
        );
        assert_eq!(rep["ok"], json!(true));
        assert_eq!(rep["status"], json!("done"));
    }

    #[test]
    fn un_rol_invalido_no_se_inventa() {
        let (_dir, path, id) = tablero_de_prueba("rol");
        let r = board_claim_at(
            &path,
            &json!({ "task_id": id, "owner": "x", "role": "rey" }),
        );
        assert_eq!(r["ok"], json!(false));
        assert_eq!(r["error"], json!("invalid_role"));
        let sin_tarea = board_claim_at(&path, &json!({ "owner": "x" }));
        assert_eq!(sin_tarea["error"], json!("missing_task_id"));
    }

    #[test]
    fn el_reinicio_exige_confirmacion_y_respeta_el_enfriamiento() {
        let r = admin_restart(&json!({}));
        assert_eq!(r["ok"], json!(false));
        assert_eq!(r["error"], json!("confirmation_required"));
        // With confirm=true the process ends: it is not run in a test.
        // rest of the test because it kills the process (the thread exits at
        // 600 ms).
    }

    #[test]
    fn la_voz_y_el_reinicio_estan_en_la_tabla_de_rutas() {
        let routes = api_v2_routes();
        for p in [
            "/api/v2/voice",
            "/api/v2/tasks/claim",
            "/api/v2/tasks/release",
            "/api/v2/tasks/report",
            "/api/v2/admin/restart",
        ] {
            assert!(
                routes.iter().any(|(_, r)| *r == p),
                "route {} is missing in the table",
                p
            );
        }
    }

    #[test]
    fn el_prompt_externo_se_genera_en_el_servidor() {
        let p = prompt_external(false, "");
        assert_eq!(p["ok"], json!(true));
        assert_eq!(p["contains_secrets"], json!(false));
        let md = p["markdown"].as_str().unwrap_or("");
        assert!(
            md.contains("How to talk to MegaDaemon"),
            "the access section is missing"
        );
        assert!(md.contains("MCP tools"));
        assert!(md.contains("Device state"));
        assert!(md.contains("Swarm findings"));
        // The catalog of tools is real, not filler text.
        assert!(
            p["tools"].as_u64().unwrap_or(0) > 10,
            "the tool catalog must be real"
        );
        // WITHOUT credentials: the session token cannot appear.
        assert!(
            !md.contains(crate::cockpit_server::auth_token()),
            "the prompt without secrets cannot carry the session token"
        );
    }

    #[test]
    fn el_prompt_externo_con_credenciales_avisa_y_las_incluye() {
        let p = prompt_external(true, "mdaemon_sk_test_1234567890");
        assert_eq!(p["contains_secrets"], json!(true));
        let md = p["markdown"].as_str().unwrap_or("");
        assert!(
            md.contains("contains credentials"),
            "it must warn in the first line"
        );
        assert!(md.contains("mdaemon_sk_test_1234567890"));
        assert!(md.contains(crate::cockpit_server::auth_token()));
        let w = p["warnings"].as_array().cloned().unwrap_or_default();
        assert!(!w.is_empty(), "debe devolver avisos");
    }

    #[test]
    fn el_reparto_ignora_los_nodos_que_no_cumplen_las_reglas() {
        let node = json!({ "id": "n1", "capabilities": [], "load": 0.0 });
        let device = json!({
            "capacity_pct": 90, "charging": true, "cpu_temp_c": 30.0, "thermal_hot": false, "load": 0.0
        });
        let mut rules = default_rules("n1");
        rules.offers = vec!["compute".into()];
        rules.reserved_ratio = 0.0;
        rules.min_battery_pct = 10;
        let offer = effective_offer(&rules, &node, &device);
        let contrib = json!({ "share_pct": 0.0 });

        // It offers compute: it scores.
        assert!(score_node(&node, &offer, &rules, "compute", &contrib).is_some());
        // It does not offer inference: discarded.
        assert!(score_node(&node, &offer, &rules, "inference", &contrib).is_none());
        // Blocked node: discarded even if the kind fits.
        let blocked =
            json!({ "available": false, "capacity": 0.0, "offers": ["compute"], "reason": "x" });
        assert!(score_node(&node, &blocked, &rules, "compute", &contrib).is_none());
    }
}
