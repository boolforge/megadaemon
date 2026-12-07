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
    /// One sentence that says what the plan achieves (empty with the
    /// heuristic, which has no model to write it).
    pub summary: String,
    /// The steps of the plan, in order: what to do, why, how to know it is
    /// done, the risk and (when it maps to a known task) the kind.
    pub steps: Vec<PlanStep>,
    pub tasks: Vec<PlannedTask>,
    pub source: String,
    pub notes: String,
}

/// One step of a plan.
#[derive(Clone, Debug, Default)]
pub struct PlanStep {
    pub title: String,
    pub why: String,
    pub acceptance: String,
    pub risk: String,
    /// A known task kind, or empty when the step is free-form.
    pub kind: String,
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
    // MEASURED (2026-12-04, phone): `su ` matched "escribe SU test" and
    // planned a root audit that had nothing to do with the objective.  A
    // keyword that short has to be a WHOLE word.
    let has_word = |w: &str| {
        g.split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|tok| tok == w)
    };
    if has(&[
        "detector",
        "detect",
        "rootcheck",
        "shamiko",
        "magisk",
        "veredicto",
    ]) || has_word("su")
    {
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

    // MEASURED (2026-12-04, the boss): "tareas muchisimo mas complejas,
    // tareas de codigo del propio MegaDaemon y de ingenieria inversa".  The
    // heuristic knows the two families: an objective about a binary plans the
    // reverse engineering chain and an objective about code plans the REAL
    // coding agent (multi-turn, with its own tools and session).
    let archivo = extract_path(goal).unwrap_or_default();
    if has(&[
        "binario",
        "binary",
        "elf",
        "firmware",
        "dex",
        "ingenieria inversa",
        "reverse engineering",
        "decompila",
        "desempaqueta",
        "unpack",
        "analiza el fichero",
        "analiza el archivo",
        "analyze the file",
    ]) {
        tasks.push(PlannedTask {
            kind: "re.analyze".into(),
            payload: json!({ "file": archivo }),
            priority: 7,
            deps: vec![],
        });
        if has(&["extrae", "extract", "carve", "desempaqueta", "unpack"]) {
            tasks.push(PlannedTask {
                kind: "re.extract".into(),
                payload: json!({ "file": archivo }),
                priority: 6,
                deps: vec![],
            });
        }
        if has(&["dex", "decompila", "java", "smali", "apk"]) {
            tasks.push(PlannedTask {
                kind: "re.dex".into(),
                payload: json!({ "file": archivo }),
                priority: 5,
                deps: vec![],
            });
        }
    }
    if has(&[
        "codigo",
        "code",
        "rust",
        "refactor",
        "arregla",
        "fix the",
        "bug",
        "compila",
        "implementa",
        "implement",
        "parche",
        "patch",
    ]) {
        tasks.push(PlannedTask {
            kind: "code.task".into(),
            payload: json!({ "goal": goal }),
            priority: 7,
            deps: vec![],
        });
    }

    if tasks.is_empty() {
        // MEASURED (2026-12-04, the boss): "the heuristic is shit".  An
        // unknown objective planned a reverse-engineering task with an empty
        // file.  The generic method is now the one a careful engineer would
        // follow: know the state, look for the context the user already has,
        // do the work with the coding agent and check the result.
        notes.push_str(
            "No heuristic match: the generic method (state, context, work, verification) is used.",
        );
        tasks.push(PlannedTask {
            kind: "device.overview".into(),
            payload: json!({}),
            priority: 5,
            deps: vec![],
        });
        tasks.push(PlannedTask {
            kind: "search.conversations".into(),
            payload: json!({ "query": goal }),
            priority: 5,
            deps: vec![],
        });
        tasks.push(PlannedTask {
            kind: "code.task".into(),
            payload: json!({ "goal": goal }),
            priority: 6,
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
        summary: String::new(),
        steps: pasos_de_tareas(&tasks),
        tasks,
        source: "heuristic".into(),
        notes,
    }
}

/// The steps that describe a list of tasks (the heuristic has no model to
/// write prose: every step is the task itself, said in words).
fn pasos_de_tareas(tasks: &[PlannedTask]) -> Vec<PlanStep> {
    tasks
        .iter()
        .map(|t| {
            let detalle = t
                .payload
                .get("goal")
                .or_else(|| t.payload.get("query"))
                .or_else(|| t.payload.get("file"))
                .or_else(|| t.payload.get("url"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            PlanStep {
                title: if detalle.is_empty() {
                    format!("Run {}", t.kind)
                } else {
                    format!("Run {}: {}", t.kind, detalle)
                },
                why: String::new(),
                acceptance: String::new(),
                risk: String::new(),
                kind: t.kind.clone(),
            }
        })
        .collect()
}

/// The first path-looking token of an objective (a file to work on).
///
/// MEASURED (2026-12-04): the reverse engineering tasks need the file; when
/// the objective does not name one, the executor falls back to the newest
/// upload (what the chat attaches).
fn extract_path(text: &str) -> Option<String> {
    for tok in text.split_whitespace() {
        let t = tok.trim_matches(['"', '\'', ',', ';', '(', ')', '`']);
        if t.starts_with('/') && t.len() > 1 {
            return Some(t.to_string());
        }
    }
    None
}

/// The file a reverse engineering task works on.
///
/// The `file`/`path`/`target` of the payload, or the NEWEST upload when the
/// objective does not name one (that is what the chat attaches).
fn objetivo_re(payload: &Value) -> Option<String> {
    for k in ["file", "path", "target"] {
        if let Some(v) = payload.get(k).and_then(|v| v.as_str()) {
            let v = v.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    newest_upload()
}

/// The newest file of the uploads directory (what the chat attached last).
fn newest_upload() -> Option<String> {
    let dir = crate::cockpit_server::uploads_dir();
    let rd = std::fs::read_dir(&dir).ok()?;
    let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        if p.file_name()
            .and_then(|s| s.to_str())
            .map(|n| n.starts_with('.'))
            .unwrap_or(false)
        {
            continue;
        }
        let when = e
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().map(|(w, _)| when > *w).unwrap_or(true) {
            best = Some((when, p));
        }
    }
    best.map(|(_, p)| p.to_string_lossy().to_string())
}

/// The stem of a path, safe to use as a directory name.
fn stem_de(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("target")
        .replace(['/', '\\', ' '], "_")
}

/// The first `n` characters of a text (never cuts a character in half).
fn head(texto: &str, n: usize) -> String {
    texto.chars().take(n).collect()
}

/// The output of a task as TEXT (for the log file): a string as is, anything
/// else as pretty JSON, capped so a huge output does not eat the disk.
fn salida_texto(v: Option<&Value>) -> String {
    let raw = match v {
        Some(Value::String(s)) => s.clone(),
        Some(other) => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
        None => String::new(),
    };
    // MEASURED (2026-12-04): the cap of the output of a task in the
    // log was a constant; now the knob decides.
    let max_caracteres =
        crate::effective_config::u64_de("agente.log_max_caracteres", 20000) as usize;
    let total = raw.chars().count();
    if total > max_caracteres {
        format!(
            "{}\n... ({} chars in total, truncated in the log)",
            head(&raw, max_caracteres),
            total
        )
    } else {
        raw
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

/// Plans with the LOCAL engine and a JSON schema (the normal mode).
///
/// MEASURED (2026-12-04, the phone SM-G998B): the grammar of the engine only
/// admits "A: <OP> <args>" or "R: <text>", so the engine CANNOT return the
/// plan that the planner needs.  llama.cpp accepts a JSON schema PER REQUEST,
/// so the same server serves the grammar of the ReAct loop and the schema of
/// the plan.
///
/// It returns `None` when the phone can not afford the engine, when the engine
/// does not answer or when the answer is not a plan of tasks: the planner
/// never invents a task.
fn plan_local_con_esquema(goal: &str) -> Option<Plan> {
    let decision = crate::llm_scheduler::decidir(&crate::llm_scheduler::medir());
    if !decision.permitido {
        return None;
    }
    let system = "You are the planner of MegaDaemon. Answer ONLY with a JSON of the shape \
                  {\"tasks\":[{\"kind\":\"...\",\"payload\":{}}]}. Valid kinds: \
                  sync.local, sync.web, search.conversations, apk.inventory, \
                  updates.plan, profile.analyze, messaging.ingest, alerts.check, \
                  device.overview, web.scrape, capabilities.verify. At most 4 tasks.";
    let messages = vec![
        json!({"role": "system", "content": system}),
        json!({"role": "user", "content": goal}),
    ];
    let schema = crate::plan_local::schema_de_tareas();
    let (answer, _fr, _tk) =
        crate::seere_v11::call_llama_oai_con_esquema(&messages, 512, 0.2, None, Some(&schema))
            .ok()?;
    let pares = crate::plan_local::extraer_tareas(&answer)?;
    let mut tasks = Vec::new();
    for (kind, payload) in pares {
        if !is_known_kind(&kind) {
            continue;
        }
        tasks.push(PlannedTask {
            kind,
            payload,
            priority: 5,
            deps: vec![],
        });
        if tasks.len() >= 4 {
            break;
        }
    }
    if tasks.is_empty() {
        return None;
    }
    Some(Plan {
        goal: goal.to_string(),
        summary: String::new(),
        steps: pasos_de_tareas(&tasks),
        tasks,
        source: "local-seere-json".into(),
        notes: "Plan generated by the local LLM with the JSON schema (0 tokens).".into(),
    })
}

/// The model of the agent when the user does NOT choose one
/// (`agente.modelo`).
///
/// MEASURED (2026-12-04): the default model was a constant ("local-seere"),
/// so the knob was decoration: the UI showed it and changing it did
/// NOTHING.  Now the engine reads it, so the operator decides with which
/// model the agent plans (and it can be changed while it runs).
pub fn modelo_por_defecto() -> String {
    let m = crate::effective_config::string_de("agente.modelo", "local-seere");
    let m = m.trim();
    if m.is_empty() {
        "local-seere".to_string()
    } else {
        m.to_string()
    }
}

/// El modelo pedido por el usuario; si no pide ninguno, el configurado.
///
/// MEASURED (2026-12-03, queja del jefe: "no se puede seleccionar modelo
/// cuando se escribe con el agente"): el planificador usaba SIEMPRE el
/// motor local y el modelo elegido se ignoraba.  Ahora el modelo viaja
/// desde la UI hasta aquí.
pub fn modelo_elegido(model: Option<&str>) -> String {
    match model.map(|m| m.trim()).filter(|m| !m.is_empty()) {
        Some(m) => m.to_string(),
        None => modelo_por_defecto(),
    }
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
                if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&limpio[inicio..=fin])
                {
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
        let line = line
            .trim()
            .trim_start_matches(['-', '*', '1', '2', '3', '4', '.', ' ']);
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

/// The system prompt of the planner.
///
/// MEASURED (2026-12-04, the phone): with this prompt the free providers
/// (`groq-free`, `ovhcloud-free`, `pollinations-free`) answer a clean JSON
/// object with a summary and 3-8 steps (title, why, acceptance, risk, kind),
/// and the local engine answers an error text (`ERR_RC127: ... git:
/// inaccessible or not found`).  The old prompt asked for an array of known
/// kinds, the local engine rejected it with its grammar and the plan was
/// ALWAYS the heuristic.
const PLAN_SYSTEM: &str = "You are the planner of MegaDaemon, an autonomous daemon that runs on a phone and a PC and has tools for the device, the conversations of the user, reverse engineering, code and the web. Turn the goal into a plan a careful engineer would follow. Answer ONLY with one JSON object, no prose and no markdown fence: {\"summary\": \"<one sentence>\", \"steps\": [{\"title\": \"<what to do>\", \"why\": \"<why>\", \"acceptance\": \"<how to know it is done>\", \"risk\": \"<what can go wrong>\", \"kind\": \"<a known kind or empty>\"}]}. Rules: between 3 and 8 steps, in order; every step concrete and verifiable; use a known kind only when the step is exactly one of: device.overview, device.apps, search.conversations, conversations.digest, messaging.ingest, sync.local, sync.web, web.scrape, apk.inventory, apk.analyze, updates.plan, profile.analyze, alerts.check, capabilities.verify, code.task, self.improve, re.analyze, re.extract, re.struct, re.mba, re.dex; otherwise leave kind empty.";

/// The plan of a model's answer, whatever shape it came in: the JSON object
/// the prompt asks for, a JSON array of `{kind, payload}` or `kind|payload`
/// lines.  Every step is KEPT (the planner plans anything); only the
/// executable tasks are restricted to the known kinds.
pub fn extraer_plan(texto: &str, goal: &str) -> (String, Vec<PlanStep>, Vec<PlannedTask>) {
    let mut summary = String::new();
    let mut steps: Vec<PlanStep> = Vec::new();
    let mut tasks: Vec<PlannedTask> = Vec::new();
    let limpio = texto
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    // 1) The JSON object with `steps` (what the prompt asks for).
    if let (Some(inicio), Some(fin)) = (limpio.find('{'), limpio.rfind('}')) {
        if fin > inicio {
            if let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&limpio[inicio..=fin]) {
                summary = o
                    .get("summary")
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let arr = o
                    .get("steps")
                    .or_else(|| o.get("tasks"))
                    .and_then(|s| s.as_array())
                    .cloned()
                    .unwrap_or_default();
                for s in arr {
                    let campo = |n: &str| {
                        s.get(n)
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string()
                    };
                    let title = campo("title");
                    let kind = campo("kind");
                    if title.is_empty() && kind.is_empty() {
                        continue;
                    }
                    let conocido = is_known_kind(&kind);
                    if steps.len() < 8 {
                        steps.push(PlanStep {
                            title: if title.is_empty() {
                                kind.clone()
                            } else {
                                title.clone()
                            },
                            why: campo("why"),
                            acceptance: campo("acceptance"),
                            risk: campo("risk"),
                            kind: if conocido {
                                kind.clone()
                            } else {
                                String::new()
                            },
                        });
                    }
                    if conocido && tasks.len() < 8 {
                        let mut payload = s.get("payload").cloned().unwrap_or_else(|| json!({}));
                        if let Value::Object(ref mut m) = payload {
                            if !m.contains_key("goal") {
                                m.insert("goal".into(), json!(title));
                            }
                            if !m.contains_key("query") {
                                m.insert("query".into(), json!(goal));
                            }
                        }
                        tasks.push(PlannedTask {
                            kind,
                            payload,
                            priority: 5,
                            deps: vec![],
                        });
                    }
                }
            }
        }
    }
    // 2) The old shapes: an array of `{kind, payload}` and `kind|payload`
    //    lines (or prose that mentions a known kind).
    if steps.is_empty() {
        for t in extraer_tareas(texto, goal) {
            steps.push(PlanStep {
                title: format!("Run {}", t.kind),
                why: String::new(),
                acceptance: String::new(),
                risk: String::new(),
                kind: t.kind.clone(),
            });
            tasks.push(t);
        }
    }
    (summary, steps, tasks)
}

/// Planifica con el modelo. `Err` = el motivo por el que no pudo.
fn llm_plan(goal: &str, model: Option<&str>) -> Result<Plan, String> {
    let pedido = modelo_elegido(model);
    // The local engine with a JSON schema: the scheduler decides whether the
    // phone can afford it and the knob `proveedores.modo_hibrido` whether the
    // local model goes first (the free providers are the default until the
    // better local model is installed).
    let modo = crate::effective_config::string_de("proveedores.modo_hibrido", "remoto_primero");
    if !matches!(modo.trim(), "remoto_primero" | "remote-first") {
        if let Some(p) = plan_local_con_esquema(goal) {
            return Ok(p);
        }
    }
    let explicito = model.map(|m| m.trim()).filter(|m| !m.is_empty()).is_some();
    let motivo_no_disponible = if explicito {
        modelo_disponible(&pedido).err()
    } else {
        None
    };
    let con_motivo = |msg: String| match motivo_no_disponible.as_ref() {
        Some(base) => format!("{} | {}", base, msg),
        None => msg,
    };
    let probar = |nombre: &str, res: &crate::providers::ChatResult| -> Option<Plan> {
        if res.reply.trim().is_empty() {
            return None;
        }
        let (summary, steps, tasks) = extraer_plan(&res.reply, goal);
        if steps.is_empty() {
            return None;
        }
        let n_pasos = steps.len();
        let n_tareas = tasks.len();
        Some(Plan {
            goal: goal.to_string(),
            summary,
            steps,
            tasks,
            source: nombre.to_string(),
            notes: format!(
                "Plan generated by {} ({} step(s), {} executable task(s)).",
                nombre, n_pasos, n_tareas
            ),
        })
    };
    // MEASURED (2026-12-04, the phone, the boss: "the heuristic is shit"):
    // the local engine answers the planner prompt with an error text, so the
    // planner asks the CASCADE first (the free providers answer a clean JSON
    // plan) and only uses the model the user chose when there is one.
    if explicito {
        if motivo_no_disponible.is_some() {
            return Err(con_motivo(format!("the model '{}' cannot be used", pedido)));
        }
        let res = if pedido == "local-seere" || pedido == "local" {
            crate::providers::execute_chat(goal, Some("local-seere"), None, Some(PLAN_SYSTEM), 900)
        } else {
            crate::providers::execute_chat_strict(goal, Some(&pedido), None, Some(PLAN_SYSTEM), 900)
        };
        if let Some(p) = probar(&pedido, &res) {
            return Ok(p);
        }
    }
    let res = crate::providers::execute_chat(goal, None, None, Some(PLAN_SYSTEM), 900);
    if let Some(p) = probar("cascada", &res) {
        return Ok(p);
    }
    // One retry: the model is told that its answer was not a plan.
    let aviso = format!(
        "{}\n\nYour previous answer was not a valid plan. Answer ONLY with the JSON object with summary and steps.",
        goal
    );
    let res = crate::providers::execute_chat(&aviso, None, None, Some(PLAN_SYSTEM), 900);
    if let Some(p) = probar("cascada", &res) {
        return Ok(p);
    }
    Err(con_motivo(
        "no model returned a plan (the chosen model and the free providers were asked)".to_string(),
    ))
}

/// The kinds the agent may plan: the WHITE LIST (nothing else is ever run).
///
/// MEASURED (2026-12-04): the predicate and the list were TWO literals and
/// the list knew 12 kinds less than the predicate, so the planner (the prose
/// path) and `capabilities.verify` ignored the whole automation layer.  Now
/// there is ONE list and both ask it.
pub const KINDS: &[&str] = &[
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
    // MEASURED (2026-12-04, the boss): the reverse engineering tasks.
    "re.analyze",
    "re.extract",
    "re.struct",
    "re.mba",
    "re.dex",
    // The catalog refresh (it was executed but could not be planned).
    "models.update",
];

/// Is this kind one of the known ones?
pub fn is_known_kind(kind: &str) -> bool {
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
    let t0 = std::time::Instant::now();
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
        "summary": p.summary,
        "steps": p.steps.iter().map(|s| json!({
            "title": s.title, "why": s.why, "acceptance": s.acceptance,
            "risk": s.risk, "kind": s.kind
        })).collect::<Vec<Value>>(),
        "plan_source": p.source,
        "notes": p.notes,
        "tasks": ids,
        "executed": results.len(),
        "succeeded": ok_count,
        "results": results,
        "run_id": run_id,
        "log_path": log_path_de(&run_id),
        "elapsed_ms": t0.elapsed().as_millis() as u64,
    })
}

/// **Task executor**: every `kind` is resolved with the real modules.
///
/// MEASURED (2026-12-04, the boss): "que guarde logs y se vea todo".  The
/// wrapper TIMES every task: `ms` travels in the result and ends up in the
/// log of the run, so the Web UI can say how long each thing took.
pub fn execute(kind: &str, payload: &Value) -> Value {
    let t0 = std::time::Instant::now();
    let mut out = execute_inner(kind, payload);
    if let Some(o) = out.as_object_mut() {
        o.insert("ms".into(), json!(t0.elapsed().as_millis() as u64));
    }
    out
}

fn execute_inner(kind: &str, payload: &Value) -> Value {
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
            // MEASURED (2026-12-04): the number of hits of the search
            // was a constant; now the knob decides.
            let limit = payload.get("limit").and_then(|v| v.as_u64()).unwrap_or(
                crate::effective_config::u64_de("agente.busqueda_conversaciones_limite", 10),
            ) as usize;
            let r = crate::sync::search(q, svc, None, limit);
            json!({ "ok": true, "summary": format!("{} resultados para '{}'", r["total_hits"], q), "detail": r })
        }
        "apk.inventory" => {
            // MEASURED (2026-12-04): the number of APKs of the
            // inventory was a constant; now the knob decides.
            let limit = payload.get("limit").and_then(|v| v.as_u64()).unwrap_or(
                crate::effective_config::u64_de("agente.inventario_apk_limite", 50),
            ) as usize;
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
            // MEASURED (2026-12-04): the number of conversations of
            // the digest was a constant; now the knob decides.
            let max = payload
                .get("max_conversations")
                .and_then(|v| v.as_u64())
                .unwrap_or(crate::effective_config::u64_de(
                    "agente.digest_max_conversaciones_por_defecto",
                    25,
                )) as usize;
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
            // MEASURED (2026-12-04): the number of conversations of
            // the digest was a constant; now the knob decides.
            let max = payload
                .get("max_conversations")
                .and_then(|v| v.as_u64())
                .unwrap_or(crate::effective_config::u64_de(
                    "agente.digest_max_conversaciones_por_defecto",
                    25,
                )) as usize;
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
            // MEASURED (2026-12-04, the boss): "tareas de codigo del propio
            // MegaDaemon".  `repo: true` points the coding agent at the
            // checkout of MegaDaemon itself (`MEGADAEMON_REPO` or
            // `<state>/repo`); without it the agent works in its workspace.
            let es_repo = payload
                .get("repo")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let workspace = if root.is_empty() {
                if es_repo {
                    std::env::var("MEGADAEMON_REPO")
                        .ok()
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| {
                            std::path::PathBuf::from(crate::cockpit_server::state_dir())
                                .join("repo")
                        })
                } else {
                    std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("workspace")
                }
            } else {
                std::path::PathBuf::from(root)
            };
            if !workspace.is_dir() {
                if es_repo {
                    return json!({
                        "ok": false,
                        "error": "missing_workspace",
                        "hint": format!("{} does not exist: set MEGADAEMON_REPO or pass {{\"workspace\": \"/path\"}}", workspace.display()),
                    });
                }
                let _ = std::fs::create_dir_all(&workspace);
            }
            let model = payload
                .get("model")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            // MEASURED (2026-12-04): the turns and the context budget
            // of a coding task were constants; now the knobs decide.
            let turnos_tope =
                crate::effective_config::u64_de("agente.codigo_max_turnos_tope", 20).max(1);
            let turnos_defecto =
                crate::effective_config::u64_de("agente.codigo_turnos_por_defecto", 8).max(1);
            let cfg = crate::agent_coding::CodingAgentConfig {
                workspace_root: workspace.clone(),
                max_turns: payload
                    .get("max_turns")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(turnos_defecto)
                    .clamp(1, turnos_tope) as usize,
                max_context_chars: crate::effective_config::u64_de(
                    "agente.codigo_contexto_caracteres_tarea",
                    96000,
                ) as usize,
                model: if model.is_empty() {
                    None
                } else {
                    Some(model.clone())
                },
                session_id: payload
                    .get("session_id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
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
                    "workspace": workspace.display().to_string(),
                    "total_tokens": report.total_tokens,
                    "tool_calls_executed": report.tool_calls_executed,
                    "compactions": report.compactions,
                    "loop_interventions": report.loop_interventions,
                    "trace": report.trace,
                }
            })
        }
        "self.improve" => {
            // MEDIDO (2026-12-03, el jefe): "auto-mejora".  El agente lee
            // su propio rastro (journal + cola), aprende que falla y
            // CONSERVA la nota con una propuesta por problema.
            let r = crate::agent_mejora::aprender();
            // MEASURED (2026-12-04): the knob `auto_mejora.activo` decides:
            // with it off nothing was read and no note was written, and the
            // report says so instead of pretending that it worked.
            let apagado = r.get("skipped").and_then(|v| v.as_bool()).unwrap_or(false);
            if apagado {
                json!({
                    "ok": true,
                    "summary": "the auto-improvement is off (auto_mejora.activo): nothing was read and no note was written",
                    "detail": r
                })
            } else {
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
            // MEASURED (2026-12-04): the size of the page that the
            // scrape read was a constant; now the knob decides.
            let max_bytes =
                crate::effective_config::u64_de("agente.scrape_max_bytes", 524288) as usize;
            let r = crate::service_identity::scrape(url, ident, respect, max_bytes);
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
                    // MEASURED (2026-12-04): the number of free models
                    // that the report shows was a constant; now the knob
                    // decides.
                    let max_gratis =
                        crate::effective_config::u64_de("agente.modelos_gratis_limite", 12)
                            as usize;
                    let ids: Vec<String> = libres
                        .iter()
                        .filter_map(|m| m.get("id").and_then(|x| x.as_str()).map(|s| s.to_string()))
                        .take(max_gratis)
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
        // ── Reverse engineering ────────────────────────────────────────────
        // MEASURED (2026-12-04, the boss): "tareas de ingenieria inversa y
        // muchisimo mas complejas".  Every arm works on a REAL file: the one
        // in the payload or, when there is none, the newest upload (what the
        // chat attaches).  No shell is ever run.
        "re.analyze" => {
            let file = match objetivo_re(payload) {
                Some(f) => f,
                None => {
                    return json!({ "ok": false, "error": "missing_file", "hint": "attach a file in the chat or pass {\"file\": \"/path\"}" })
                }
            };
            let rep = crate::binwalk_die::analyze_binary_full(&file);
            json!({
                "ok": true,
                "summary": format!(
                    "{}: {} / {} / {} ({} bytes, entropy {:.2}, {} signature(s))",
                    rep.filename,
                    rep.format_family,
                    rep.target_os,
                    rep.architecture,
                    rep.file_size,
                    rep.global_entropy,
                    rep.embedded_signatures.len()
                ),
                "detail": serde_json::to_value(&rep).unwrap_or(Value::Null),
            })
        }
        "re.extract" => {
            let file = match objetivo_re(payload) {
                Some(f) => f,
                None => {
                    return json!({ "ok": false, "error": "missing_file", "hint": "attach a file in the chat or pass {\"file\": \"/path\"}" })
                }
            };
            let out_dir = format!(
                "{}/{}",
                crate::cockpit_server::extracted_dir(),
                stem_de(&file)
            );
            match crate::binwalk_die::extract_archive_or_carve(&file, &out_dir) {
                Ok(v) => json!({
                    "ok": true,
                    "summary": format!("extracted into {}", out_dir),
                    "detail": v,
                }),
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        "re.struct" => {
            let file = match objetivo_re(payload) {
                Some(f) => f,
                None => {
                    return json!({ "ok": false, "error": "missing_file", "hint": "attach a file in the chat or pass {\"file\": \"/path\"}" })
                }
            };
            let template = payload
                .get("template")
                .and_then(|v| v.as_str())
                .unwrap_or("header_preview");
            let offset = payload.get("offset").and_then(|v| v.as_u64()).unwrap_or(0);
            let custom = payload.get("custom_schema").and_then(|v| v.as_str());
            match crate::kaitai_imhex::parse_struct_at_offset(&file, template, offset, custom) {
                Ok(rep) => json!({
                    "ok": true,
                    "summary": format!("{} field(s) parsed at {}", rep.fields.len(), rep.base_offset_hex),
                    "detail": serde_json::to_value(&rep).unwrap_or(Value::Null),
                }),
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        "re.mba" => {
            let expr = payload
                .get("expression")
                .or_else(|| payload.get("expr"))
                .and_then(|v| v.as_str())
                .unwrap_or("(x ^ y) + 2*(x & y)");
            let rep = crate::kaitai_imhex::simplify_mba_expression(expr);
            json!({
                "ok": true,
                "summary": format!("{} -> {} ({} rule(s))", rep.original, rep.simplified, rep.rules_applied),
                "detail": serde_json::to_value(&rep).unwrap_or(Value::Null),
            })
        }
        "re.dex" => {
            let file = match objetivo_re(payload) {
                Some(f) => f,
                None => {
                    return json!({ "ok": false, "error": "missing_file", "hint": "attach an APK/DEX in the chat or pass {\"file\": \"/path\"}" })
                }
            };
            let texto = if file.to_lowercase().ends_with(".dex") {
                match std::fs::read(&file)
                    .map_err(|e| e.to_string())
                    .and_then(|b| crate::dex_decompile::decompile_dex_bytes(&b))
                {
                    Ok(t) => t,
                    Err(e) => return json!({ "ok": false, "error": e }),
                }
            } else {
                match crate::dex_decompile::decompile_apk(&file) {
                    Ok(t) => t,
                    Err(e) => return json!({ "ok": false, "error": e }),
                }
            };
            // The whole pseudo-Java goes to a FILE (a real app is megabytes
            // of text): the log and the UI show the head and the path.
            let dir = format!("{}/{}", crate::cockpit_server::re_dir(), stem_de(&file));
            let _ = std::fs::create_dir_all(&dir);
            let out = format!("{}/pseudo-java.txt", dir);
            let _ =
                crate::util_fs::write_atomic(std::path::Path::new(&out), texto.as_bytes(), 0o600);
            json!({
                "ok": true,
                "summary": format!("{} chars of pseudo-Java in {}", texto.chars().count(), out),
                "detail": {
                    "path": out,
                    "chars": texto.chars().count(),
                    "head": head(&texto, 4000),
                },
            })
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

/// The list of the supported task kinds (the same white list the predicate
/// asks, so the planner and the reports can never disagree).
pub fn is_known_kind_list() -> Vec<&'static str> {
    KINDS.to_vec()
}

/// The directory where the runs of the agent are saved.
fn runs_dir() -> std::path::PathBuf {
    std::path::Path::new(&crate::cockpit_server::state_dir()).join("agent_runs")
}

/// The directory where the LOGS of the runs are saved (one text file per run).
///
/// MEASURED (2026-12-04, the boss): "que guarde logs y se vea todo en la Web
/// UI".  A run is a JSON (for the machine) and a LOG (for the human).
fn logs_dir() -> std::path::PathBuf {
    std::path::Path::new(&crate::cockpit_server::state_dir()).join("agent_logs")
}

/// The path of the log of a run.
pub fn log_path_de(run_id: &str) -> String {
    logs_dir()
        .join(format!("{}.log", run_id))
        .to_string_lossy()
        .to_string()
}

/// The millisecond clock (the id of a run).
fn ahora_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The sequence number of the runs of this process.
///
/// MEASURED (2026-12-04, CI): two runs saved in the SAME millisecond had the
/// same id and one overwrote the other; with the counter the id is unique.
fn secuencia_run() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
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
    let id = format!("run-{}-{:06}", ahora_ms(), secuencia_run());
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
                "ms": r.get("result").and_then(|x| x.get("ms")).cloned().unwrap_or(Value::Null),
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
        "log_path": log_path_de(&id),
    });
    let ruta = dir.join(format!("{}.json", id));
    if crate::util_fs::write_atomic(&ruta, doc.to_string().as_bytes(), 0o600).is_err() {
        return String::new();
    }
    // The human log: the same run, as text, so it can be read in the Web UI
    // (or with `cat`) without parsing JSON.
    let _ = std::fs::create_dir_all(logs_dir());
    let mut log = String::new();
    log.push_str(&format!("# MegaDaemon agent run {}\n", id));
    log.push_str(&format!("when_ms: {}\n", ahora_ms()));
    log.push_str(&format!("goal: {}\n", goal));
    log.push_str(&format!("plan_source: {}\n", p.source));
    log.push_str(&format!("notes: {}\n", p.notes));
    log.push_str(&format!("planned: {} task(s)\n", tareas.len()));
    for t in &tareas {
        log.push_str(&format!("  - {} {}\n", t["kind"], t["payload"]));
    }
    let ok_count = results
        .iter()
        .filter(|r| r["ok"].as_bool().unwrap_or(false))
        .count();
    log.push_str(&format!(
        "executed: {}, succeeded: {}\n",
        results.len(),
        ok_count
    ));
    for r in results {
        log.push_str(&format!("\n## task {} ({})\n", r["kind"], r["id"]));
        log.push_str(&format!("ok: {}\n", r["ok"]));
        let ms = r
            .get("result")
            .and_then(|x| x.get("ms"))
            .and_then(|v| v.as_u64())
            .or_else(|| r.get("ms").and_then(|v| v.as_u64()));
        if let Some(ms) = ms {
            log.push_str(&format!("ms: {}\n", ms));
        }
        if let Some(e) = r.get("error").and_then(|v| v.as_str()) {
            log.push_str(&format!("error: {}\n", e));
        }
        log.push_str("output:\n");
        log.push_str(&salida_texto(r.get("result")));
        log.push('\n');
    }
    let _ = crate::util_fs::write_atomic(
        std::path::Path::new(&log_path_de(&id)),
        log.as_bytes(),
        0o600,
    );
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

/// The LOGS of the runs, the most recent first, with their text.
///
/// MEASURED (2026-12-04, the boss): "que guarde logs y se vea todo en la Web
/// UI".  Every run writes a text log next to its JSON; this is what the Web UI
/// paints (and what `GET /api/v2/agent-logs` serves).
pub fn logs_recientes(limite: usize) -> Value {
    let dir = logs_dir();
    let mut nombres: Vec<String> = match std::fs::read_dir(&dir) {
        Ok(entradas) => entradas
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                if n.ends_with(".log") {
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
    let mut logs: Vec<Value> = Vec::new();
    for n in nombres.into_iter().take(limite.max(1)) {
        let ruta = dir.join(&n);
        let texto = std::fs::read_to_string(&ruta).unwrap_or_default();
        let total = texto.chars().count();
        // MEASURED (2026-12-04): the cap of the log that the UI shows
        // was a constant; now the knob decides.
        let max_caracteres =
            crate::effective_config::u64_de("agente.log_max_caracteres", 20000) as usize;
        logs.push(json!({
            "id": n.trim_end_matches(".log"),
            "path": ruta.to_string_lossy(),
            "bytes": texto.len(),
            "chars": total,
            "truncated": total > max_caracteres,
            "text": head(&texto, max_caracteres),
        }));
    }
    json!({
        "ok": true,
        "logs": logs,
        "count": logs.len(),
        "dir": dir.to_string_lossy(),
    })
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
            summary: String::new(),
            steps: vec![],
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

    /// MEASURED (2026-12-04, the phone): the free providers answer the
    /// planner prompt with this shape.  The plan keeps EVERY step (also the
    /// free-form ones) and only the known kinds become executable tasks.
    #[test]
    fn el_plan_del_modelo_conserva_los_pasos_y_solo_ejecuta_kinds_conocidos() {
        let r = "{\"summary\":\"Do it.\",\"steps\":[
{\"title\":\"Read the conversations\",\"why\":\"context\",\"acceptance\":\"a digest exists\",\"risk\":\"none\",\"kind\":\"conversations.digest\"},
{\"title\":\"Write the migration\",\"why\":\"the store is JSON\",\"acceptance\":\"the tests are green\",\"risk\":\"the sandbox cannot compile\",\"kind\":\"\"},
{\"title\":\"Invented\",\"kind\":\"rm -rf /\"}]}";
        let (summary, steps, tasks) = super::extraer_plan(r, "goal");
        assert_eq!(summary, "Do it.");
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[1].kind, "");
        assert_eq!(steps[1].acceptance, "the tests are green");
        assert_eq!(steps[2].kind, "");
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].kind, "conversations.digest");
        assert_eq!(tasks[0].payload["goal"], "Read the conversations");
    }

    #[test]
    fn el_plan_heuristico_tiene_pasos() {
        let p = heuristic_plan("sincroniza mis conversaciones de chatgpt");
        assert!(!p.steps.is_empty());
        assert!(p.steps.iter().any(|s| s.kind == "sync.local"));
    }
}
