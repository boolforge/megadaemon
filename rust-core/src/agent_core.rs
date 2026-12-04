//! MegaDaemon v13.4 — Núcleo agéntico.
//!
//! Convierte un **objetivo en lenguaje natural** en una lista de tareas
//! ejecutables, las encola en el planificador (`crate::task_scheduler`) y
//! hace el seguimiento.  Además es el punto donde se decide **qué LLM usar**:
//!
//! * **oportunista**: primero el LLM local (SEERE) —0 tokens, sin red—;
//! * si el local no está o no puede, se cae al enjambre remoto (`swarm`);
//! * si no hay ningún LLM disponible, se usa un **planificador heurístico**
//!   determinista que funciona sin modelo.
//!
//! El planificador heurístico no es un adorno: garantiza que el agente
//! **siempre** puede actuar, incluso en un móvil sin red y sin modelo local.
//!
//! El ejecutor de tareas (`execute`) es el punto de extensión donde se
//! conectan las capacidades: cada `kind` de tarea se resuelve con los módulos
//! reales (sync, apk, updates, alerts, messaging...).  Un `kind` desconocido
//! se rechaza con error explícito: nunca se ejecuta shell libre.

use serde_json::{json, Value};
use std::collections::HashMap;

/// Objetivo → plan de tareas.
#[derive(Clone, Debug)]
pub struct Plan {
    pub goal: String,
    pub tasks: Vec<PlannedTask>,
    pub source: String,
    pub notes: String,
}

/// Tarea planificada (aún no encolada).
#[derive(Clone, Debug)]
pub struct PlannedTask {
    pub kind: String,
    pub payload: Value,
    pub priority: u8,
    pub deps: Vec<String>,
}

/// Clasificador heurístico: palabras clave → tipo de tarea.
///
/// Es determinista y no depende de ningún modelo.
pub fn heuristic_plan(goal: &str) -> Plan {
    let g = goal.to_lowercase();
    let mut tasks: Vec<PlannedTask> = vec![];
    let mut notes = String::new();

    let has = |k: &[&str]| k.iter().any(|w| g.contains(w));

    // MEDIDO (2026-12-03, el jefe): "el agente lee y conserva las
    // conversaciones y los envios de mensajes, los procesa ya".  Un
    // "resumen" NO es una sincronizacion: la sincronizacion TRAE los
    // mensajes, el digest los PROCESA y los CONSERVA.  Si el objetivo pide
    // un resumen, el digest manda (y no se sincroniza dos veces).
    let pide_digest = has(&[
        "digest",
        "resumen",
        "resume",
        "resumir",
        "pendiente",
        "sin responder",
        "quien espera",
        "quien me escribe",
        "no he contestado",
        "sin contestar",
    ]);
    if pide_digest {
        tasks.push(PlannedTask {
            kind: "conversations.digest".into(),
            payload: json!({}),
            priority: 8,
            deps: vec![],
        });
    }
    if !pide_digest
        && has(&[
            "sincroniz",
            "sync",
            "conversacion",
            "chatgpt",
            "claude",
            "deepseek",
            "kimi",
            "historial",
        ])
    {
        tasks.push(PlannedTask {
            kind: "sync.local".into(),
            payload: json!({}),
            priority: 7,
            deps: vec![],
        });
        tasks.push(PlannedTask {
            kind: "sync.web".into(),
            payload: json!({}),
            priority: 5,
            deps: vec![],
        });
    }
    if has(&["buscar", "search", "encuentra", "recupera", "localiza"]) {
        tasks.push(PlannedTask {
            kind: "search.conversations".into(),
            payload: json!({ "query": goal }),
            priority: 6,
            deps: vec![],
        });
    }
    if has(&[
        "apk",
        "aplicacion",
        "app",
        "paquete",
        "instal",
        "actualiz",
        "update",
        "repo",
    ]) {
        tasks.push(PlannedTask {
            kind: "apk.inventory".into(),
            payload: json!({}),
            priority: 5,
            deps: vec![],
        });
        tasks.push(PlannedTask {
            kind: "updates.plan".into(),
            payload: json!({}),
            priority: 4,
            deps: vec![],
        });
    }
    if has(&[
        "perfil",
        "interes",
        "fortaleza",
        "debilidad",
        "psicolog",
        "adiccion",
        "pendiente",
    ]) {
        tasks.push(PlannedTask {
            kind: "profile.analyze".into(),
            payload: json!({}),
            priority: 6,
            deps: vec![],
        });
    }
    if has(&[
        "telegram", "whatsapp", "sms", "mensaje", "cita", "medic", "salud",
    ]) {
        tasks.push(PlannedTask {
            kind: "messaging.ingest".into(),
            payload: json!({}),
            priority: 6,
            deps: vec![],
        });
    }
    if has(&[
        "banco", "bbva", "a eat", "aeat", "fiscal", "root", "stealth", "ocult",
    ]) {
        tasks.push(PlannedTask {
            kind: "root.stealth.status".into(),
            payload: json!({}),
            priority: 5,
            deps: vec![],
        });
    }
    if has(&[
        "detector",
        "detect",
        "rootcheck",
        "shamiko",
        "magisk",
        "su ",
        "veredicto",
    ]) {
        tasks.push(PlannedTask {
            kind: "root.occlusion.audit".into(),
            payload: json!({ "mode": "audit" }),
            priority: 5,
            deps: vec![],
        });
    }
    if has(&["alerta", "aviso", "vigila", "monitor", "controla"]) {
        tasks.push(PlannedTask {
            kind: "alerts.check".into(),
            payload: json!({}),
            priority: 8,
            deps: vec![],
        });
    }
    if has(&[
        "dispositivo",
        "movil",
        "telefono",
        "bateria",
        "memoria",
        "almacenamiento",
        "espacio",
    ]) {
        tasks.push(PlannedTask {
            kind: "device.overview".into(),
            payload: json!({}),
            priority: 6,
            deps: vec![],
        });
    }
    if has(&["web", "scrap", "pagina", "sitio"]) {
        tasks.push(PlannedTask {
            kind: "web.scrape".into(),
            payload: json!({ "url": extract_url(goal).unwrap_or_default() }),
            priority: 4,
            deps: vec![],
        });
    }

    if tasks.is_empty() {
        notes.push_str("No heuristic match: the device summary and the system state are executed.");
        tasks.push(PlannedTask {
            kind: "device.overview".into(),
            payload: json!({}),
            priority: 5,
            deps: vec![],
        });
        tasks.push(PlannedTask {
            kind: "capabilities.verify".into(),
            payload: json!({}),
            priority: 4,
            deps: vec![],
        });
    }
    Plan {
        goal: goal.to_string(),
        tasks,
        source: "heuristic".into(),
        notes,
    }
}

/// Extrae la primera URL de un texto.
fn extract_url(text: &str) -> Option<String> {
    let idx = text.find("http")?;
    let rest = &text[idx..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
        .unwrap_or(rest.len());
    Some(rest[..end].trim_end_matches(['.', ',', ';']).to_string())
}

/// El modelo pedido por el usuario; si no pide ninguno, el local.
///
/// MEASURED (2026-12-03, queja del jefe: "no se puede seleccionar modelo
/// cuando se escribe con el agente"): el planificador usaba SIEMPRE el
/// motor local y el modelo elegido se ignoraba.  Ahora el modelo viaja
/// desde la UI hasta aquí.
pub fn modelo_elegido(model: Option<&str>) -> String {
    model
        .map(|m| m.trim())
        .filter(|m| !m.is_empty())
        .unwrap_or("local-seere")
        .to_string()
}

/// ¿Se puede atender con este modelo?  Si no, el motivo (que viaja al plan).
///
/// El motivo es lo que hace que el agente sea HONESTO: no dice "planificado
/// por el modelo" cuando en realidad.planifico la heuristica.
pub fn modelo_disponible(model: &str) -> Result<(), String> {
    if model == "local-seere" || model == "local" {
        return if crate::agent_motor::vivo() {
            Ok(())
        } else {
            Err(format!(
                "the local engine is not running ({}): start it or pick a cloud provider",
                crate::agent_motor::estado().1
            ))
        };
    }
    let vault = crate::providers::list_providers_redacted();
    let lista = vault["providers"].as_array().cloned().unwrap_or_default();
    match lista
        .iter()
        .find(|p| p["id"] == model || p["model"] == model)
    {
        None => Err(format!(
            "the model '{}' is not in the vault: configure it in the Providers panel",
            model
        )),
        Some(p) => {
            if p["enabled"] == json!(false) {
                Err(format!("the provider '{}' is disabled", model))
            } else if p["ready"] != json!(true) {
                Err(format!(
                    "the provider '{}' has no key: add it in the Providers panel",
                    model
                ))
            } else {
                Ok(())
            }
        }
    }
}

/// Planifica con el modelo pedido. `Err` = el motivo por el que no pudo.
/// The tasks of a model's answer, whatever shape it came in.
///
/// MEASURED (2026-12-04): a small local model does not obey a format: it
/// answers with a JSON array, with `kind|payload` lines or with prose that
/// mentions the kinds.  All three are accepted here; what is NOT accepted is
/// inventing a kind that does not exist.
pub fn extraer_tareas(texto: &str, goal: &str) -> Vec<PlannedTask> {
    let mut out: Vec<PlannedTask> = Vec::new();
    let mut push = |kind: &str, payload: Value| {
        if out.len() >= 4 || out.iter().any(|t| t.kind == kind) {
            return;
        }
        out.push(PlannedTask {
            kind: kind.to_string(),
            payload,
            priority: 5,
            deps: vec![],
        });
    };

    // 1) A JSON array (with or without a ```json fence around it).
    let limpio = texto
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    if let Some(inicio) = limpio.find('[') {
        if let Some(fin) = limpio.rfind(']') {
            if fin > inicio {
                if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&limpio[inicio..=fin]) {
                    for t in arr {
                        let kind = t
                            .get("kind")
                            .and_then(|k| k.as_str())
                            .unwrap_or_default()
                            .trim()
                            .to_string();
                        if is_known_kind(&kind) {
                            let payload = t.get("payload").cloned().unwrap_or_else(|| json!({}));
                            push(&kind, payload);
                        }
                    }
                }
            }
        }
    }

    // 2) `kind|payload` lines and 3) lines that MENTION a known kind.
    for line in texto.lines() {
        let line = line.trim().trim_start_matches(['-', '*', '1', '2', '3', '4', '.', ' ']);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, p)) = line.split_once('|') {
            let kind = k.trim().to_string();
            if is_known_kind(&kind) {
                let payload: Value =
                    serde_json::from_str(p.trim()).unwrap_or_else(|_| json!({ "query": goal }));
                push(&kind, payload);
                continue;
            }
        }
        for kind in is_known_kind_list() {
            if line.contains(kind) {
                push(kind, json!({ "query": goal }));
            }
        }
    }
    out
}

fn llm_plan(goal: &str, model: Option<&str>) -> Result<Plan, String> {
    // MEASURED (2026-12-03): with the local engine DOWN this function spent a
    // whole call for the engine to return the error text and the plan to be
    // dropped BY ACCIDENT (that text has no "kind|payload" line).  Now the
    // engine is checked FIRST: if it is not there, the plan is the
    // deterministic heuristic and the reason travels with it.
    let elegido = modelo_elegido(model);
    modelo_disponible(&elegido)?;
    // MEASURED (2026-12-04, the boss): "Heuristic? WTF, use the local LLM and
    // make them work".  The prompt asked for `kind|payload` lines IN SPANISH
    // and the parser dropped everything that was not exactly that: a small
    // model answers with prose (or with JSON) and the plan was discarded ⇒
    // the agent ALWAYS ended up in the heuristic.  Now the prompt asks for
    // JSON in English and the parser accepts the three shapes a model really
    // produces (JSON, `kind|payload` lines, and lines that mention a kind).
    let system = "You are the planner of MegaDaemon. Answer ONLY with a JSON array of tasks, \
                  one object per task: {\"kind\": \"<kind>\", \"payload\": {}}. \
                  Valid kinds: sync.local, sync.web, search.conversations, apk.inventory, \
                  updates.plan, profile.analyze, messaging.ingest, alerts.check, \
                  conversations.digest, messaging.digest, device.overview, web.scrape, \
                  capabilities.verify. At most 4 tasks. No prose, no explanations.";
    // MEASURED (2026-12-03): con un modelo REMOTO se usa la puerta
    // ESTRICTA (sin cascada): si el proveedor elegido falla, la respuesta
    // NO la da otro en silencio (eso era lo que hacia "todo aguas").
    let res = if elegido == "local-seere" || elegido == "local" {
        crate::providers::execute_chat(goal, Some("local-seere"), None, Some(system), 512)
    } else {
        crate::providers::execute_chat_strict(goal, Some(&elegido), None, Some(system), 512)
    };
    // MEASURED (2026-12-04, the boss: "Heuristic? WTF, use the local LLM and
    // make them work"): the local engine REJECTS the planner prompt with its
    // grammar ("Unsupported literals") and answers nothing usable, so the
    // plan fell to the heuristic even with the LLM available.  The planner
    // now tries the CASCADE (whatever model can answer) before giving up.
    let mut elegido = elegido;
    let mut res = res;
    if extraer_tareas(&res.reply, goal).is_empty() {
        let cascada = crate::providers::execute_chat(goal, None, None, Some(system), 512);
        if !extraer_tareas(&cascada.reply, goal).is_empty() {
            res = cascada;
            elegido = "cascada".to_string();
        }
    }
    if res.reply.trim().is_empty() {
        return Err(format!("the model '{}' answered nothing", elegido));
    }
    let tasks = extraer_tareas(&res.reply, goal);
    if tasks.is_empty() {
        Err(format!(
            "the model '{}' did not return any known task",
            elegido
        ))
    } else {
        Ok(Plan {
            goal: goal.to_string(),
            tasks,
            source: elegido.clone(),
            notes: format!(
                "Plan generated by {} ({}).",
                elegido,
                if elegido == "local-seere" {
                    "local LLM, 0 tokens"
                } else {
                    "the provider you chose"
                }
            ),
        })
    }
}

/// Kinds conocidos (lista blanca: nunca se ejecuta lo que no esté aquí).
pub fn is_known_kind(kind: &str) -> bool {
    const KINDS: &[&str] = &[
        "sync.local",
        "sync.web",
        "sync.harvest",
        "search.conversations",
        "apk.inventory",
        "apk.analyze",
        "updates.plan",
        "updates.status",
        "profile.analyze",
        "profile.briefing",
        "messaging.ingest",
        "messaging.inventory",
        "conversations.digest",
        "messaging.digest",
        "code.task",
        "self.improve",
        "alerts.check",
        "alerts.list",
        "device.overview",
        "device.apps",
        "web.scrape",
        "capabilities.verify",
        "root.stealth.status",
        "root.stealth.apply",
        "root.occlusion.audit",
        "magisk.modules",
        "tasks.list",
        // v16 — capa de automatización (motor de reglas, cron, energía,
        // comunicaciones y puente con los automatizadores instalados).
        "automation.list",
        "automation.poll",
        "automation.fire",
        "cron.list",
        "cron.tick",
        "energy.status",
        "energy.apply",
        "comms.status",
        "comms.decide",
        "bridge.report",
        "bridge.detect",
    ];
    KINDS.contains(&kind)
}

/// Planifica un objetivo. `prefer_llm` intenta el LLM local primero.
pub fn plan(goal: &str, prefer_llm: bool) -> Plan {
    plan_with_model(goal, prefer_llm, None)
}

/// Planifica un objetivo CON el modelo que elige el usuario.
///
/// MEASURED (2026-12-03): si el modelo pedido no se puede usar, el plan
/// devuelto es la heurística y el motivo viaja en las notas: el agente
/// NUNCA dice "planificado por el modelo" cuando no fue así.
pub fn plan_with_model(goal: &str, prefer_llm: bool, model: Option<&str>) -> Plan {
    if prefer_llm {
        match llm_plan(goal, model) {
            Ok(p) => return p,
            Err(motivo) => {
                let mut h = heuristic_plan(goal);
                h.notes = format!("{} | The LLM planner was not used: {}", h.notes, motivo);
                return h;
            }
        }
    }
    heuristic_plan(goal)
}

/// Ejecuta un objetivo completo: plan → encolar → ejecutar → resumen.
pub fn run(goal: &str, prefer_llm: bool, max_tasks: usize) -> Value {
    run_with_model(goal, prefer_llm, max_tasks, None)
}

/// Ejecuta un objetivo completo con el modelo que elige el usuario.
pub fn run_with_model(
    goal: &str,
    prefer_llm: bool,
    max_tasks: usize,
    model: Option<&str>,
) -> Value {
    let p = plan_with_model(goal, prefer_llm, model);
    let mut ids = vec![];
    for t in &p.tasks {
        let res = crate::task_scheduler::Resources {
            cpu: if t.kind.starts_with("sync") || t.kind == "messaging.ingest" {
                2
            } else {
                1
            },
            net: matches!(
                t.kind.as_str(),
                "sync.web" | "updates.plan" | "web.scrape" | "messaging.ingest"
            ),
            heavy: matches!(t.kind.as_str(), "messaging.ingest"),
        };
        let id = crate::task_scheduler::submit(
            &t.kind,
            t.payload.clone(),
            t.priority,
            t.deps.clone(),
            res,
        );
        ids.push(json!({ "id": id, "kind": t.kind }));
    }
    let results = crate::task_scheduler::run_due(max_tasks.max(1));
    let ok_count = results
        .iter()
        .filter(|r| r["ok"].as_bool().unwrap_or(false))
        .count();
    // MEASURED (2026-12-04, el jefe): "ni muestra salidas ni las guarda".
    // The run is saved as a FILE: the objective, the plan and the OUTPUT of
    // every task, so the boss can read them again after a reload or a
    // restart.
    let run_id = guardar_run(goal, &p, &results);
    json!({
        "ok": true,
        "goal": goal,
        "plan_source": p.source,
        "notes": p.notes,
        "tasks": ids,
        "executed": results.len(),
        "succeeded": ok_count,
        "results": results,
        "run_id": run_id,
    })
}

/// **Ejecutor de tareas**: resuelve cada `kind` con los módulos reales.
pub fn execute(kind: &str, payload: &Value) -> Value {
    match kind {
        "sync.local" => {
            let services = payload.get("services").and_then(|v| v.as_array()).map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect::<Vec<String>>()
            });
            let r = crate::sync::run_sync(services, false);
            json!({ "ok": r["ok"].clone(), "summary": format!(
                "Sincronizadas {} conversaciones ({} nuevas, {} actualizadas)",
                r["total_conversations"], r["added"], r["updated"]
            ), "detail": r })
        }
        "sync.web" => {
            let r = crate::sync_web::web_pull(None);
            json!({ "ok": true, "summary": format!("Pull web: {} conversaciones", r["pulled"]), "detail": r })
        }
        "sync.harvest" => {
            let r = crate::sync_web::harvest_sessions();
            json!({ "ok": true, "summary": format!("Sesiones cosechadas: {}", r["sessions"]), "detail": r })
        }
        "search.conversations" => {
            let q = payload.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let svc = payload.get("service").and_then(|v| v.as_str());
            let limit = payload.get("limit").and_then(|v| v.as_u64()).unwrap_or(10) as usize;
            let r = crate::sync::search(q, svc, limit);
            json!({ "ok": true, "summary": format!("{} resultados para '{}'", r["total_hits"], q), "detail": r })
        }
        "apk.inventory" => {
            let limit = payload.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as usize;
            let r = crate::apk_inventory::inventory(limit);
            json!({ "ok": r["ok"].clone(), "summary": format!("{} APKs inventariadas", r["count"].clone()), "detail": r })
        }
        "apk.analyze" => {
            let path = payload.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let r = crate::apk_inventory::analyze_apk(path);
            json!({ "ok": r["ok"].clone(), "summary": format!("APK analizada: {}", path), "detail": r })
        }
        "updates.plan" => {
            let r = crate::repo_updates::plan(None);
            json!({ "ok": true, "summary": format!("{} actualizaciones disponibles", r["updatable"].clone()), "detail": r })
        }
        "updates.status" => {
            let r = crate::repo_updates::status();
            json!({ "ok": true, "summary": "Estado de repositorios", "detail": r })
        }
        "profile.analyze" => {
            let r = crate::profile_analysis::analyze();
            json!({ "ok": true, "summary": "Perfil generado", "detail": r })
        }
        "profile.briefing" => {
            let md = payload
                .get("markdown")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let r = crate::profile_analysis::briefing(md);
            json!({ "ok": true, "summary": "Informe de perfil generado", "detail": r })
        }
        "messaging.ingest" => {
            let r = crate::messaging::ingest_all();
            json!({ "ok": true, "summary": "Messaging ingested", "detail": r })
        }
        "conversations.digest" => {
            // MEDIDO (2026-12-03, el jefe): "el agente lee y conserva las
            // conversaciones y los envios de mensajes, los procesa ya".
            // El digest se CALCULA y se GUARDA (markdown + indice + ultimo),
            // con el texto redactado: un digest acaba en Drive.
            let modelo = payload
                .get("model")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let max = payload
                .get("max_conversations")
                .and_then(|v| v.as_u64())
                .unwrap_or(25) as usize;
            let r = crate::agent_digest::digest(&modelo, max);
            json!({
                "ok": true,
                "summary": format!(
                    "{} conversations read, {} waiting for a reply (saved: {})",
                    r["summary"]["conversations"], r["summary"]["waiting"],
                    r["saved"]["path"].as_str().unwrap_or("no")
                ),
                "detail": r
            })
        }
        "messaging.digest" => {
            // La mensajeria ingestada vive en el MISMO almacen que las
            // conversaciones, asi que el digest de mensajeria es el mismo
            // motor con el foco en los mensajes que esperan respuesta.
            let modelo = payload
                .get("model")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let max = payload
                .get("max_conversations")
                .and_then(|v| v.as_u64())
                .unwrap_or(25) as usize;
            let r = crate::agent_digest::digest(&modelo, max);
            json!({
                "ok": true,
                "summary": format!(
                    "{} messages read, {} waiting for a reply (saved: {})",
                    r["summary"]["messages"], r["summary"]["waiting"],
                    r["saved"]["path"].as_str().unwrap_or("no")
                ),
                "detail": r
            })
        }
        "code.task" => {
            // MEDIDO (2026-12-03, el jefe): "hace tareas agenticas de
            // codigo".  El motor de codigo es el de verdad
            // (`agent_coding`): multi-turno, con tools de verdad
            // (view_file, replace_file_content, write_to_file, ...) y su
            // propio session_id.
            let goal = payload
                .get("goal")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if goal.is_empty() {
                return json!({ "ok": false, "error": "missing_goal" });
            }
            let root = payload
                .get("workspace")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let workspace = if root.is_empty() {
                std::path::PathBuf::from(crate::cockpit_server::state_dir())
                    .join("workspace")
            } else {
                std::path::PathBuf::from(root)
            };
            let model = payload
                .get("model")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let cfg = crate::agent_coding::CodingAgentConfig {
                workspace_root: workspace.clone(),
                max_turns: payload
                    .get("max_turns")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(8)
                    .clamp(1, 20) as usize,
                max_context_chars: 96_000,
                model: if model.is_empty() { None } else { Some(model.clone()) },
                session_id: None,
                allow_outside_workspace: false,
            };
            let report = crate::agent_coding::run_coding_session_live(&goal, &cfg);
            json!({
                "ok": report.completed && report.error.is_none(),
                "summary": format!(
                    "coding session {}: {} turn(s), {} file(s) changed",
                    report.session_id,
                    report.turns_taken,
                    report.files_modified.len()
                ),
                "detail": {
                    "session_id": report.session_id,
                    "session_path": report.session_path,
                    "completed": report.completed,
                    "final_answer": crate::voice_runtime::redact(&report.final_answer),
                    "turns_taken": report.turns_taken,
                    "tools_used": report.tools_used,
                    "files_modified": report.files_modified,
                    "model_id": report.model_id,
                    "fallback_used": report.fallback_used,
                    "error": report.error,
                }
            })
        }
        "self.improve" => {
            // MEDIDO (2026-12-03, el jefe): "auto-mejora".  El agente lee
            // su propio rastro (journal + cola), aprende que falla y
            // CONSERVA la nota con una propuesta por problema.
            let r = crate::agent_mejora::aprender();
            json!({
                "ok": true,
                "summary": format!(
                    "{} execution(s) read, {} failed, {} proposal(s)",
                    r["learned"]["executions"], r["learned"]["failed"],
                    r["proposals"].as_array().map(|a| a.len()).unwrap_or(0)
                ),
                "detail": r
            })
        }
        "messaging.inventory" => {
            let r = crate::messaging::inventory();
            json!({ "ok": true, "summary": "Messaging inventory", "detail": r })
        }
        "alerts.check" => {
            let r = crate::alerts::check_rules();
            json!({ "ok": true, "summary": format!("{} alertas generadas", r["raised"].clone()), "detail": r })
        }
        "alerts.list" => {
            let r = crate::alerts::list(None, false, 50);
            json!({ "ok": true, "summary": format!("{} alertas activas", r["total"].clone()), "detail": r })
        }
        "device.overview" => {
            let r = crate::android::system_overview();
            json!({ "ok": true, "summary": "Device summary", "detail": r })
        }
        "device.apps" => {
            let scope = payload
                .get("scope")
                .and_then(|v| v.as_str())
                .unwrap_or("third_party");
            let r = crate::android::app_control("list", scope, "", "", "", "", "", false);
            json!({ "ok": true, "summary": format!("{} apps", r["count"].clone()), "detail": r })
        }
        "web.scrape" => {
            let url = payload.get("url").and_then(|v| v.as_str()).unwrap_or("");
            if url.is_empty() {
                return json!({ "ok": false, "error": "missing_url" });
            }
            let ident = payload
                .get("identity")
                .and_then(|v| v.as_str())
                .unwrap_or("browser.mobile");
            let respect = payload
                .get("respect_robots")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let r = crate::service_identity::scrape(url, ident, respect, 512 * 1024);
            json!({ "ok": r["ok"].clone(), "summary": format!("Scrape {} → {} bytes", url, r["bytes"].clone()), "detail": r })
        }
        "models.update" => {
            // MEASURED (2026-12-03): el jefe pidio que la lista de modelos
            // se actualizara sola y que se buscaran los modelos GRATIS.
            // La fuente real es la API del catalogo (468 modelos, 15 gratis,
            // medidos el 2026-12-03).
            match crate::live_catalog::refrescar() {
                Ok(v) => {
                    let libres = crate::live_catalog::libres(&v);
                    let ids: Vec<String> = libres
                        .iter()
                        .filter_map(|m| m.get("id").and_then(|x| x.as_str()).map(|s| s.to_string()))
                        .take(12)
                        .collect();
                    json!({
                        "ok": true,
                        "summary": format!(
                            "{} models in the live catalog, {} of them free",
                            v["total"].clone(),
                            v["free"].clone()
                        ),
                        "detail": {
                            "free_models": ids,
                            "catalog": crate::live_catalog::vista(""),
                        },
                    })
                }
                Err(e) => json!({
                    "ok": false,
                    "error": e,
                    "hint": "the live catalog is served from the saved snapshot until the next refresh works",
                }),
            }
        }
        "capabilities.verify" => {
            // MEASURED (2026-12-03): esto decia "18" (los subsistemas) y
            // el jefe: "las mostradas son menos de las reales".  Ahora sale
            // el inventario REAL (subsistemas + tools + tipos de trabajo +
            // rutas de la API) y en ingles.
            let inv = crate::capability::inventario();
            let c = inv["counts"].clone();
            json!({
                "ok": true,
                "summary": format!(
                    "{} capabilities: {} subsystems ({} healthy), {} tools, {} job kinds, {} API routes",
                    c["total"].clone(),
                    c["subsystems"].clone(),
                    c["subsystems_healthy"].clone(),
                    c["tools"].clone(),
                    c["kinds"].clone(),
                    c["api_routes"].clone()
                ),
                "detail": inv,
            })
        }
        "root.stealth.status" => {
            let r = crate::root_stealth::status();
            json!({ "ok": true, "summary": "State of the hiding profile", "detail": r })
        }
        "root.stealth.apply" => {
            let confirm = payload
                .get("confirm")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let scope = payload
                .get("scope")
                .and_then(|v| v.as_str())
                .unwrap_or("all");
            let r = crate::root_stealth::apply(scope, confirm);
            json!({ "ok": r["ok"].clone(), "summary": "Hiding profile applied", "detail": r })
        }
        "root.occlusion.audit" => {
            // Banco de pruebas de ocultación de root, ejecutable desde el
            // agente: `{"kind":"root.occlusion.audit","payload":{"packages":[...],
            // "mode":"audit|state|exec|static|csc"}}`.
            let packages = payload
                .get("packages")
                .cloned()
                .unwrap_or_else(|| serde_json::json!([]));
            let package = payload
                .get("package")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let mode = payload
                .get("mode")
                .and_then(|v| v.as_str())
                .unwrap_or("audit");
            let r = crate::android::root_occlusion_audit(&packages, package, mode);
            let summary = match mode {
                "state" => format!(
                    "{} señales vigiladas",
                    r["signals"].as_array().map(|a| a.len()).unwrap_or(0)
                ),
                "csc" => format!(
                    "CSC: {} = {}",
                    crate::csc_verify::FEATURE,
                    r["value"].as_str().unwrap_or("(ausente)")
                ),
                _ => format!(
                    "{} paquetes auditados (PASS={} FAIL={} PARCIAL={})",
                    r["audit"]["summary"]["total"].as_u64().unwrap_or(0),
                    r["audit"]["summary"]["pass"].as_u64().unwrap_or(0),
                    r["audit"]["summary"]["fail"].as_u64().unwrap_or(0),
                    r["audit"]["summary"]["parcial"].as_u64().unwrap_or(0)
                ),
            };
            json!({ "ok": true, "summary": summary, "detail": r })
        }
        "magisk.modules" => {
            let action = payload
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("list");
            let module_id = payload
                .get("module_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let zip_path = payload
                .get("zip_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let enable = payload
                .get("enable")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let dry_run = payload
                .get("dry_run")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let r =
                crate::android::magisk_module(action, module_id, "", "", zip_path, enable, dry_run);
            json!({ "ok": r["ok"].clone(), "summary": format!("magisk {}", action), "detail": r })
        }
        "tasks.list" => {
            let r = crate::task_scheduler::list_json();
            json!({ "ok": true, "summary": format!("{} tareas", r["tasks"].as_array().map(|a| a.len()).unwrap_or(0)), "detail": r })
        }
        // v16 — automatización: el agente puede pilotar los módulos nuevos.
        "automation.list" => {
            let r = crate::automation_runtime::automation_list();
            json!({ "ok": true, "summary": format!("{} automation rules", r["count"].clone()), "detail": r })
        }
        "automation.poll" => {
            let r = crate::automation_runtime::automation_poll(true);
            let n = r["outcomes"].as_array().map(|a| a.len()).unwrap_or(0);
            json!({ "ok": true, "summary": format!("{} eventos sondeados, {} acciones disparadas", r["events"].as_array().map(|a| a.len()).unwrap_or(0), n), "detail": r })
        }
        "automation.fire" => {
            let kind = payload
                .get("event")
                .and_then(|v| v.as_str())
                .unwrap_or("schedule");
            let key = payload.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let value = payload.get("value").and_then(|v| v.as_f64());
            let text = payload.get("text").and_then(|v| v.as_str()).unwrap_or("");
            match crate::automation_runtime::automation_fire(kind, key, value, text, true) {
                Ok(r) => {
                    json!({ "ok": true, "summary": format!("evento {} disparado", kind), "detail": r })
                }
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        "cron.list" => {
            let r = crate::automation_runtime::cron_list();
            json!({ "ok": true, "summary": format!("{} tareas cron", r["count"].clone()), "detail": r })
        }
        "cron.tick" => {
            let r = crate::automation_runtime::cron_tick(true);
            json!({ "ok": true, "summary": format!("{} tareas ejecutadas", r["executed"].as_array().map(|a| a.len()).unwrap_or(0)), "detail": r })
        }
        "energy.status" => {
            let r = crate::automation_runtime::energy_status();
            json!({ "ok": true, "summary": format!("perfil '{}'", r["decision"]["profile"].clone()), "detail": r })
        }
        "energy.apply" => {
            let profile = payload
                .get("profile")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let r = crate::automation_runtime::energy_apply(profile);
            json!({ "ok": true, "summary": format!("energy policy applied (perfil '{}')", r["profile"].clone()), "detail": r })
        }
        "comms.status" => {
            let r = crate::automation_runtime::comms_status();
            json!({ "ok": true, "summary": "state of the messaging automation", "detail": r })
        }
        "comms.decide" => {
            let kind = payload
                .get("event")
                .and_then(|v| v.as_str())
                .unwrap_or("sms_received");
            let peer = payload.get("peer").and_then(|v| v.as_str()).unwrap_or("");
            let body = payload.get("body").and_then(|v| v.as_str()).unwrap_or("");
            match crate::automation_runtime::comms_decide(kind, peer, body) {
                Ok(r) => {
                    json!({ "ok": true, "summary": format!("{} decisiones para {}", r["decisions"].as_array().map(|a| a.len()).unwrap_or(0), kind), "detail": r })
                }
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        "bridge.report" => {
            let r = crate::automation_runtime::bridge_report();
            json!({ "ok": true, "summary": "report of the bridge with the installed automators", "detail": r })
        }
        "bridge.detect" => {
            let r = crate::automation_runtime::bridge_detect();
            json!({ "ok": true, "summary": format!("{} automatizadores conocidos", r["targets"].as_array().map(|a| a.len()).unwrap_or(0)), "detail": r })
        }
        other => json!({
            "ok": false,
            "error": "unknown_kind",
            "hint": format!("tipo de tarea no soportado: {}", other),
        }),
    }
}

/// Estado del agente y de sus decisiones de enrutamiento.
pub fn status() -> Value {
    // Con cache: `verify()` lanza un `su` por dependencia (MEDIDO: 13 por
    // llamada) y el estado del agente se pide en cada tick.
    let caps = crate::capability::verify_cached();
    let queue = crate::task_scheduler::stats();
    let mut kinds: HashMap<String, usize> = HashMap::new();
    for k in is_known_kind_list() {
        kinds.insert(k.to_string(), 0);
    }
    json!({
        "ok": true,
        "known_task_kinds": is_known_kind_list(),
        "capabilities": { "total": caps["total"].clone(), "healthy": caps["healthy"].clone() },
        "queue": queue,
        "llm_route": {
            // MEASURED (2026-12-03): this said "local-seere" ALWAYS, without
            // checking that the engine existed => the UI promised a local
            // engine that was not there (nobody started it).  Now the state
            // of the engine is the REAL one and it travels with its reason.
            "primary": if crate::agent_motor::vivo() { "local-seere" } else { "heuristica" },
            "policy": "opportunistic: local first (0 tokens), remote swarm if the local one fails, deterministic heuristic if there is no LLM",
            "motor": crate::agent_motor::estado_publico(),
        },
        "kind_count": kinds.len(),
    })
}

/// Lista de tipos de tarea soportados.
pub fn is_known_kind_list() -> Vec<&'static str> {
    vec![
        "sync.local",
        "sync.web",
        "sync.harvest",
        "search.conversations",
        "apk.inventory",
        "apk.analyze",
        "updates.plan",
        "updates.status",
        "profile.analyze",
        "profile.briefing",
        "messaging.ingest",
        "messaging.inventory",
        "conversations.digest",
        "messaging.digest",
        "code.task",
        "self.improve",
        "alerts.check",
        "alerts.list",
        "device.overview",
        "device.apps",
        "web.scrape",
        "capabilities.verify",
        "root.stealth.status",
        "root.stealth.apply",
        "root.occlusion.audit",
        "magisk.modules",
        "tasks.list",
    ]
}

/// The directory where the runs of the agent are saved.
fn runs_dir() -> std::path::PathBuf {
    std::path::Path::new(&crate::cockpit_server::state_dir()).join("agent_runs")
}

/// The millisecond clock (the id of a run).
fn ahora_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Saves a run: the OBJECTIVE, the plan and the OUTPUTS of every task.
///
/// MEASURED (2026-12-04, el jefe): "ni muestra salidas ni las guarda".  The
/// outputs were in the answer of the API (and in the queue of the tasks),
/// but the boss saw nothing and, after a reload, nothing at all.  Now the
/// run is a FILE: it survives a restart and can be read again.
pub fn guardar_run(goal: &str, p: &Plan, results: &[Value]) -> String {
    let dir = runs_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return String::new();
    }
    let id = format!("run-{}", ahora_ms());
    let tareas: Vec<Value> = p
        .tasks
        .iter()
        .map(|t| json!({ "kind": t.kind, "payload": t.payload, "priority": t.priority }))
        .collect();
    let salidas: Vec<Value> = results
        .iter()
        .map(|r| {
            json!({
                "id": r.get("id").cloned().unwrap_or(Value::Null),
                "kind": r.get("kind").cloned().unwrap_or(Value::Null),
                "ok": r.get("ok").cloned().unwrap_or(Value::Null),
                "result": r.get("result").cloned().unwrap_or(Value::Null),
                "error": r.get("error").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let doc = json!({
        "id": id,
        "when": ahora_ms(),
        "goal": goal,
        "source": p.source,
        "notes": p.notes,
        "tasks": tareas,
        "results": salidas,
        "executed": results.len(),
        "succeeded": results.iter().filter(|r| r["ok"].as_bool().unwrap_or(false)).count(),
    });
    let ruta = dir.join(format!("{}.json", id));
    if crate::util_fs::write_atomic(&ruta, doc.to_string().as_bytes(), 0o600).is_err() {
        return String::new();
    }
    id
}

/// The runs of the agent, the most recent first (with their outputs).
pub fn runs_recientes(limite: usize) -> Value {
    let dir = runs_dir();
    let mut nombres: Vec<String> = match std::fs::read_dir(&dir) {
        Ok(entradas) => entradas
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                if n.ends_with(".json") {
                    Some(n)
                } else {
                    None
                }
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    nombres.sort();
    nombres.reverse();
    let mut runs: Vec<Value> = Vec::new();
    for n in nombres.into_iter().take(limite.max(1)) {
        if let Ok(texto) = std::fs::read_to_string(dir.join(&n)) {
            if let Ok(v) = serde_json::from_str::<Value>(&texto) {
                runs.push(v);
            }
        }
    }
    json!({ "ok": true, "runs": runs, "count": runs.len() })
}

#[cfg(test)]
mod tests {
    /// MEASURED (2026-12-04, the boss): "Heuristic? WTF, use the local LLM and
    /// make them work".  A small model answers in any of three shapes; the
    /// planner has to understand all of them (before, only `kind|payload`
    /// lines were accepted and everything else fell to the heuristic).
    #[test]
    fn el_plan_del_modelo_se_entiende_en_las_tres_formas() {
        // 1) JSON (with a fence around it).
        let json = "```json\n[{\"kind\": \"device.overview\", \"payload\": {}}]\n```";
        let t = super::extraer_tareas(json, "estado");
        assert_eq!(t.len(), 1, "the JSON array is understood");
        assert_eq!(t[0].kind, "device.overview");

        // 2) `kind|payload` lines.
        let lineas = "device.overview|{}\ncapabilities.verify|{}";
        let t = super::extraer_tareas(lineas, "estado");
        assert_eq!(t.len(), 2);

        // 3) Prose that MENTIONS the kinds.
        let prosa = "I would run device.overview first and then capabilities.verify.";
        let t = super::extraer_tareas(prosa, "estado");
        assert_eq!(t.len(), 2, "the kinds mentioned in prose are picked up");

        // What is NOT accepted: an invented kind.
        let inventado = "[{\"kind\": \"no.existe\"}]";
        assert!(super::extraer_tareas(inventado, "estado").is_empty());

        // And nothing at all is not a plan.
        assert!(super::extraer_tareas("", "estado").is_empty());
        assert!(super::extraer_tareas("I cannot help with that.", "estado").is_empty());
    }

    use super::*;

    /// MEASURED (2026-12-04, el jefe): "ni muestra salidas ni las guarda ni
    /// nada de nada".  The run is a FILE: it survives a reload.
    #[test]
    fn un_run_se_guarda_con_sus_salidas_y_se_vuelve_a_leer() {
        let p = Plan {
            goal: "mi objetivo".into(),
            tasks: vec![PlannedTask {
                kind: "sync.local".into(),
                payload: json!({ "x": 1 }),
                priority: 5,
                deps: vec![],
            }],
            source: "test".into(),
            notes: String::new(),
        };
        let resultados = vec![json!({
            "id": "t1", "kind": "sync.local", "ok": true, "result": "hecho"
        })];
        let id = guardar_run("mi objetivo", &p, &resultados);
        assert!(!id.is_empty(), "the run must be saved");
        let runs = runs_recientes(10);
        let lista = runs["runs"].as_array().expect("the runs");
        let primero = lista.first().expect("there is a run");
        assert_eq!(primero["goal"].as_str(), Some("mi objetivo"));
        assert_eq!(primero["results"][0]["result"].as_str(), Some("hecho"));
        assert_eq!(primero["results"][0]["kind"].as_str(), Some("sync.local"));
        assert_eq!(primero["tasks"][0]["kind"].as_str(), Some("sync.local"));
    }


    #[test]
    fn el_planificador_heuristico_reconoce_las_intenciones() {
        let p = heuristic_plan("sincroniza mis conversaciones de chatgpt y deepseek");
        assert!(p.tasks.iter().any(|t| t.kind == "sync.local"));
        assert!(p.tasks.iter().any(|t| t.kind == "sync.web"));

        let p2 = heuristic_plan("haz un inventario de todas las apks instaladas");
        assert!(p2.tasks.iter().any(|t| t.kind == "apk.inventory"));

        let p3 = heuristic_plan("analiza mi perfil para el psicólogo");
        assert!(p3.tasks.iter().any(|t| t.kind == "profile.analyze"));

        let p4 = heuristic_plan("hazme un resumen de lo que no sé");
        assert!(!p4.tasks.is_empty());
    }

    #[test]
    fn un_objetivo_desconocido_siempre_produce_un_plan() {
        let p = heuristic_plan("xyzzyloquid");
        assert!(!p.tasks.is_empty());
        assert_eq!(p.source, "heuristic");
    }

    #[test]
    fn solo_se_ejecutan_kinds_conocidos() {
        assert!(is_known_kind("sync.local"));
        assert!(!is_known_kind("rm -rf /"));
        assert!(!is_known_kind("exec"));
    }

    #[test]
    fn ejecutar_un_kind_desconocido_falla_sin_hacer_nada() {
        let r = execute("rm -rf /", &json!({}));
        assert_eq!(r["ok"], json!(false));
        assert_eq!(r["error"], json!("unknown_kind"));
    }

    #[test]
    fn el_modelo_elegido_llega_al_planificador() {
        // MEASURED (2026-12-03): el modelo elegido se perdia entre la UI y
        // el planificador (que usaba siempre el motor local).
        assert_eq!(modelo_elegido(None), "local-seere");
        assert_eq!(modelo_elegido(Some("   ")), "local-seere");
        assert_eq!(modelo_elegido(Some("openrouter")), "openrouter");
    }

    #[test]
    fn un_modelo_que_no_esta_en_el_vault_no_se_inventa() {
        let e = modelo_disponible("no-existe-este-modelo").unwrap_err();
        assert!(
            e.contains("not in the vault"),
            "the reason must travel: {}",
            e
        );
    }

    #[test]
    fn el_plan_dice_por_que_no_uso_el_modelo_elegido() {
        // El agente NUNCA dice "planificado por el modelo" cuando en realidad
        // planifico la heuristica: el motivo va en las notas.
        let p = plan_with_model("sync my conversations", true, Some("no-existe-este-modelo"));
        assert_eq!(p.source, "heuristic");
        assert!(
            p.notes.contains("not in the vault"),
            "the plan must say why: {}",
            p.notes
        );
    }

    #[test]
    fn extrae_urls() {
        assert_eq!(
            extract_url("mira https://x.test/pagina y avisa").as_deref(),
            Some("https://x.test/pagina")
        );
        assert_eq!(extract_url("sin url"), None);
    }

    #[test]
    fn el_estado_es_consistente() {
        let s = status();
        assert_eq!(s["ok"], json!(true));
        assert!(s["known_task_kinds"].as_array().unwrap().len() >= 15);
    }
}
