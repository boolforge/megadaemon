//! MegaDaemon v13.4 — Planificador multitarea.
//!
//! Un monolito puede hacer muchas cosas a la vez **si** las cosas que hace
//! son tareas con estado, prioridad, dependencias y presupuesto de recursos.
//! Este módulo es esa cola:
//!
//! * `Task` describe una unidad de trabajo (qué, con qué datos, con qué
//!   dependencias, qué recursos consume).
//! * El planificador decide **qué se ejecuta ahora** teniendo en cuenta:
//!   prioridad, dependencias satisfechas, presupuesto de CPU/red y la
//!   **política de energía** del dispositivo (`crate::power_policy`): sin
//!   cargador y con batería baja no se lanzan tareas pesadas.
//! * El estado se **persiste** en disco, de modo que un reinicio no pierde el
//!   trabajo en curso.
//! * `export_tasks` / `import_tasks` permiten repartir el trabajo entre varios
//!   nodos: es la base del futuro sistema distribuido (móvil + PC Linux).
//! * Todo lo que se ejecuta queda en un **journal** en disco: se puede
//!   auditar qué se hizo y por qué.

use serde_json::{json, Value};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

/// Estado de una tarea.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Running,
    /// Pausada: se espera a `resume_after` (cuota agotada, red caida...).
    Paused,
    Done,
    Failed,
    Canceled,
}

impl State {
    pub fn as_str(&self) -> &'static str {
        match self {
            State::Pending => "pending",
            State::Running => "running",
            State::Paused => "paused",
            State::Done => "done",
            State::Failed => "failed",
            State::Canceled => "canceled",
        }
    }
    fn from_str(s: &str) -> State {
        match s {
            "running" => State::Running,
            "paused" => State::Paused,
            "done" => State::Done,
            "failed" => State::Failed,
            "canceled" => State::Canceled,
            _ => State::Pending,
        }
    }
}

/// Recursos consumidos por una tarea.
#[derive(Clone, Copy, Debug, Default)]
pub struct Resources {
    /// Coste de CPU relativo (0 = trivial, 3 = pesado).
    pub cpu: u8,
    /// Necesita red.
    pub net: bool,
    /// No debe lanzarse con batería baja (o sin cargador).
    pub heavy: bool,
}

/// Una unidad de trabajo.
#[derive(Clone, Debug)]
pub struct Task {
    pub id: String,
    pub kind: String,
    pub priority: u8,
    pub payload: Value,
    pub state: State,
    pub attempts: u32,
    pub max_attempts: u32,
    pub deps: Vec<String>,
    pub res: Resources,
    pub created_at: u64,
    pub started_at: Option<u64>,
    pub finished_at: Option<u64>,
    pub error: Option<String>,
    pub result: Option<Value>,
    /// Nodo al que se asignó (para el reparto distribuido).
    pub node: String,
    /// Epoch hasta el que la tarea está en pausa (cuota, red...).  `None`
    /// = se puede ejecutar ya.
    pub resume_after: Option<u64>,
    /// Epoch en que caduca el lease del nodo que la tiene.
    pub lease_expira: Option<u64>,
    /// Motivo de la última pausa (para que el agente lo sepa).
    pub motivo_pausa: Option<String>,
    /// How many times this task was taken back from a peer and reassigned.
    ///
    /// MEASURED (2026-12-04): a task that was handed to another instance
    /// and never answered stayed in the queue pointing at that node FOREVER
    /// (the work was lost in silence).  This is the retry counter of the
    /// redistribution; the cap is the knob `cola.reintentos`.
    pub redistributions: u32,
    /// The peer that ignored the task the last time (empty = none).
    pub previous_node: String,
    /// Why the task was reassigned the last time (the stable code:
    /// `no_ack`, `no_result` or `peer_down`).
    pub redistribution_reason: String,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// La cola GLOBAL, aislada por `state_dir`.
///
/// MEASURED 2026-11-25 (CI rojo, run 0d74b89): la cola era un `static` único
/// del proceso ⇒ TODOS los tests la compartían y, como corren en PARALELO,
/// se pisaban: `un_lease_caducado_devuelve_la_tarea_a_la_cola` fallaba con
/// "assertion failed: t.node.is_empty()" (otro test le había reclamado la
/// tarea) y `migrar_tareas_mueve_el_trabajo_a_otro_nodo` con `n == 1`.
///
/// Ahora hay una cola por `state_dir` (en producción hay UNO solo ⇒ el
/// comportamiento es el de antes) y, como el `state_dir` de los tests
/// deriva del hilo (`state_dir::state_dir_de_test()`), cada test tiene su
/// cola.  `Box::leak` da la referencia `'static` que pide la firma.
fn queue() -> &'static Mutex<Vec<Task>> {
    /// Mapa `state_dir` -> cola (alias para que el parser no confunda los
    /// `>>>` anidados).
    type Mapa = std::collections::HashMap<String, &'static Mutex<Vec<Task>>>;
    static MAP: OnceLock<Mutex<Mapa>> = OnceLock::new();
    let clave = crate::cockpit_server::state_dir();
    let mapa = MAP.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let mut g = mapa.lock().unwrap_or_else(|p| p.into_inner());
    g.entry(clave)
        .or_insert_with(|| Box::leak(Box::new(Mutex::new(Vec::new()))))
}

/// La bitácora, aislada por `state_dir` (mismo motivo que [`queue`]).
fn journal() -> &'static Mutex<Vec<Value>> {
    type Mapa = std::collections::HashMap<String, &'static Mutex<Vec<Value>>>;
    static MAP: OnceLock<Mutex<Mapa>> = OnceLock::new();
    let clave = crate::cockpit_server::state_dir();
    let mapa = MAP.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let mut g = mapa.lock().unwrap_or_else(|p| p.into_inner());
    g.entry(clave)
        .or_insert_with(|| Box::leak(Box::new(Mutex::new(Vec::new()))))
}

fn queue_path() -> String {
    format!("{}/task_queue.json", crate::cockpit_server::state_dir())
}

fn journal_path() -> String {
    format!("{}/task_journal.ndjson", crate::cockpit_server::state_dir())
}

/// Genera un id de tarea estable y único.
fn new_id(kind: &str) -> String {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let c = COUNTER.get_or_init(|| Mutex::new(0));
    let mut n = c.lock().unwrap_or_else(|p| p.into_inner());
    *n += 1;
    format!("{}-{}-{:04}", kind, now(), *n)
}

/// Encola una tarea y devuelve su id.
/// The cap of attempts of a queued task from the value of the knob: never
/// below ONE (a task has to run at least once) and never above `u32::MAX`.
///
/// MEASURED (2026-12-04): this is THE adjustment for a deterministic failure
/// (a permission, a missing field, an error that repeats): with the cap at
/// one the queue does not run the same doomed job twice.
fn intentos(valor: u64) -> u32 {
    valor.max(1).min(u32::MAX as u64) as u32
}

pub fn submit(
    kind: &str,
    payload: Value,
    priority: u8,
    deps: Vec<String>,
    res: Resources,
) -> String {
    // MEASURED (2026-12-04): the ceiling of the priority and the
    // attempts of a queued task were constants; now the knobs decide.
    let prioridad_max = crate::effective_config::u64_de("cola.prioridad_max", 255).min(255) as u8;
    let max_attempts = intentos(crate::effective_config::u64_de("cola.max_attempts", 2));
    let t = Task {
        id: new_id(kind),
        kind: kind.to_string(),
        priority: priority.min(prioridad_max),
        payload: payload.clone(),
        state: State::Pending,
        attempts: 0,
        max_attempts,
        deps,
        res,
        created_at: now(),
        started_at: None,
        finished_at: None,
        error: None,
        result: None,
        node: String::new(),
        resume_after: None,
        lease_expira: None,
        motivo_pausa: None,
        redistributions: 0,
        previous_node: String::new(),
        redistribution_reason: String::new(),
    };
    let id = t.id.clone();
    queue().lock().unwrap_or_else(|p| p.into_inner()).push(t);
    persist();
    // El plan de distribución del motor de delegación tiene que ver los
    // trabajos REALES: sin esto el plan sale siempre vacío.
    crate::delegate::encolar_trabajo(&id, kind, &payload);
    id
}

/// Encola y ejecuta en el acto (atajo del agente).
pub fn submit_now(kind: &str, payload: Value, priority: u8) -> Value {
    let id = submit(kind, payload, priority, vec![], Resources::default());
    run_due(1)
        .into_iter()
        .find(|r| r["id"] == json!(id))
        .unwrap_or(json!({ "ok": false, "error": "no_task_ran", "id": id }))
}

/// Todas las tareas.
pub fn list() -> Vec<Task> {
    queue().lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// Una tarea por id.
pub fn get(id: &str) -> Option<Task> {
    queue()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .find(|t| t.id == id)
        .cloned()
}

/// Cancela una tarea pendiente.
pub fn cancel(id: &str) -> bool {
    let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(t) = q.iter_mut().find(|t| t.id == id) {
        if t.state == State::Pending || t.state == State::Running {
            t.state = State::Canceled;
            t.finished_at = Some(now());
            record(&format!("cancel:{}", id), &json!({ "kind": t.kind }));
            drop(q);
            persist();
            return true;
        }
    }
    false
}

/// Reintenta una tarea fallida.
pub fn retry(id: &str) -> bool {
    let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(t) = q.iter_mut().find(|t| t.id == id) {
        if t.state == State::Failed {
            t.state = State::Pending;
            t.error = None;
            t.attempts = 0;
            drop(q);
            persist();
            return true;
        }
    }
    false
}

/// ¿Están satisfechas las dependencias de la tarea?
fn deps_ok(t: &Task, q: &[Task]) -> bool {
    t.deps.iter().all(|d| {
        q.iter()
            .find(|x| x.id == *d)
            .map(|x| x.state == State::Done)
            .unwrap_or(false)
    })
}

/// Selección de la siguiente tarea a ejecutar, según energía y recursos.
fn pick(q: &[Task], allow_heavy: bool, max_cpu: u8) -> Option<String> {
    let t0 = now();
    let mut best: Option<&Task> = None;
    for t in q {
        if t.state != State::Pending {
            continue;
        }
        // Una tarea con `resume_after` futuro NO se ejecuta (cuota o red).
        if t.resume_after.map(|r| r > t0).unwrap_or(false) {
            continue;
        }
        if !deps_ok(t, q) {
            continue;
        }
        if t.res.heavy && !allow_heavy {
            continue;
        }
        if t.res.cpu > max_cpu {
            continue;
        }
        best = match best {
            None => Some(t),
            Some(b) => {
                if t.priority > b.priority
                    || (t.priority == b.priority && t.created_at < b.created_at)
                {
                    Some(t)
                } else {
                    Some(b)
                }
            }
        };
    }
    best.map(|t| t.id.clone())
}

/// Ejecuta como máximo `max` tareas pendientes y devuelve sus resultados.
///
/// El ejecutor es **interpretativo**: cada `kind` de tarea tiene un handler
/// registrado en `crate::agent_core`.  Aquí sólo se gestiona el ciclo de
/// vida, la cola y la persistencia.
pub fn run_due(max: usize) -> Vec<Value> {
    // MEASURED (2026-12-04): the tasks that the peers ignored are taken back
    // BEFORE anything is picked: a task that nobody answers would otherwise
    // stay in the queue pointing at a node that will never work on it.
    redistribute_ignored_now();
    let mut out = vec![];
    for _ in 0..max {
        // Política de energía real del dispositivo.
        let (pstate, pol) = crate::power_policy::current_policy();
        let allow_heavy = pol.allow_heavy || pstate.charging;
        let max_cpu: u8 = if allow_heavy { 3 } else { 1 };

        // Despausar lo que ya puede volver (cuota recuperada, reset pasado).
        {
            let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
            let t0 = now();
            for t in q.iter_mut() {
                if t.state == State::Paused {
                    if t.resume_after.map(|r| r <= t0).unwrap_or(true) {
                        t.state = State::Pending;
                        t.motivo_pausa = None;
                    }
                }
            }
        }
        let id = {
            let q = queue().lock().unwrap_or_else(|p| p.into_inner());
            pick(&q, allow_heavy, max_cpu)
        };
        let Some(id) = id else { break };

        let outcome = ejecutar_tarea(&id);
        let kind = get(&id).map(|t| t.kind.clone()).unwrap_or_default();
        let ok = outcome.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        out.push(json!({ "id": id, "kind": kind, "ok": ok, "result": outcome }));
    }
    out
}

/// Ejecuta UNA tarea concreta y guarda su resultado.
///
/// MEDIDO (2026-12-03): el jefe quiere PODER PASARLE TRABAJOS al agente y
/// leer el resultado.  `run_due` elige la de mayor prioridad de la cola,
/// asi que no sirve para "ejecuta ESTA".  Este es el mismo camino que usa
/// la cola (misma ejecucion, mismo journal, misma persistencia): no hay dos
/// formas de ejecutar una tarea.
fn ejecutar_tarea(id: &str) -> Value {
    // Marks the task in progress (and remembers why it was reassigned, so
    // the reason can travel with the result).
    let (reason_code, redistribution_count, previous_node) = {
        let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
        match q.iter_mut().find(|t| t.id == id) {
            Some(t) => {
                t.state = State::Running;
                t.started_at = Some(now());
                t.attempts += 1;
                (
                    t.redistribution_reason.clone(),
                    t.redistributions,
                    t.previous_node.clone(),
                )
            }
            None => (String::new(), 0, String::new()),
        }
    };
    persist();

    let payload = get(id).map(|t| t.payload.clone()).unwrap_or(Value::Null);
    let kind = get(id).map(|t| t.kind.clone()).unwrap_or_default();
    let outcome = crate::agent_core::execute(&kind, &payload);

    // The reason of the reassignment travels with the result of the work.
    let outcome = if reason_code.is_empty() {
        outcome
    } else {
        let extra = json!({
            "reason": reason_code,
            "count": redistribution_count,
            "previous_node": previous_node,
        });
        match outcome {
            Value::Object(mut o) => {
                o.insert("redistribution".to_string(), extra);
                Value::Object(o)
            }
            otra => json!({
                "ok": false,
                "error": "the handler did not return an object",
                "result": otra,
                "redistribution": extra,
            }),
        }
    };

    let ok = outcome.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let err = outcome
        .get("error")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    {
        let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
        if let Some(t) = q.iter_mut().find(|t| t.id == id) {
            t.finished_at = Some(now());
            t.result = Some(outcome.clone());
            if ok {
                t.state = State::Done;
            } else if t.attempts < t.max_attempts {
                t.state = State::Pending; // reintento con backoff lógico
                t.error = err.clone();
            } else {
                t.state = State::Failed;
                t.error = err.clone();
            }
        }
    }
    record(&kind, &outcome);
    persist();
    // El motor de delegación cierra el trabajo (y con él aprende).
    crate::delegate::cerrar_trabajo(id, &kind, ok, err.as_deref());
    outcome
}

/// Ejecuta YA la tarea que se le pide y devuelve su resultado.
///
/// `None` si no existe (o si ya la tiene otro nodo).
pub fn run_task(id: &str) -> Option<Value> {
    let t = get(id)?;
    if t.state == State::Running {
        return None;
    }
    Some(ejecutar_tarea(id))
}

/// Escribe una entrada en el journal.
fn record(kind: &str, outcome: &Value) {
    let entry = json!({
        "ts": now(),
        "kind": kind,
        "ok": outcome.get("ok").cloned().unwrap_or(Value::Null),
        "summary": outcome
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .chars()
            .take(crate::effective_config::u64_de("cola.journal_resumen_caracteres", 200) as usize)
            .collect::<String>(),
    });
    let mut j = journal().lock().unwrap_or_else(|p| p.into_inner());
    j.push(entry.clone());
    // MEASURED (2026-12-04): the size of the journal of the queue was a
    // constant; now the knob decides.
    let max_entradas =
        crate::effective_config::u64_de("cola.journal_max_entradas", 500).max(1) as usize;
    if j.len() > max_entradas {
        let excess = j.len() - max_entradas;
        j.drain(0..excess);
    }
    drop(j);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(journal_path())
    {
        let _ = writeln!(f, "{}", entry);
    }
}

/// Guarda la cola en disco.
pub fn persist() {
    let q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let items: Vec<Value> = q
        .iter()
        .map(|t| {
            json!({
                "id": t.id, "kind": t.kind, "priority": t.priority,
                "payload": t.payload, "state": t.state.as_str(),
                "attempts": t.attempts, "max_attempts": t.max_attempts,
                "deps": t.deps, "created_at": t.created_at,
                "started_at": t.started_at, "finished_at": t.finished_at,
                "error": t.error, "node": t.node,
                "resume_after": t.resume_after, "lease_expira": t.lease_expira,
                "motivo_pausa": t.motivo_pausa,
                "redistributions": t.redistributions,
                "previous_node": t.previous_node,
                "redistribution_reason": t.redistribution_reason,
            })
        })
        .collect();
    drop(q);
    let _ = std::fs::create_dir_all(crate::cockpit_server::state_dir());
    let ruta = queue_path();
    // MEASURED (2026-11-23, auditoría de calidad): la cola se guardaba con
    // `fs::write`, que **trunca** el destino.  Si el proceso moría a mitad de
    // la escritura, `task_queue.json` quedaba corrupto y `restore()` devolvía
    // 0 tareas sin explicar por qué => el trabajo en curso se perdía en
    // silencio.  Ahora se escribe de forma ATÓMICA (tmp + rename): el
    // fichero que hay en disco es siempre el de la última cola COMPLETA.
    let datos = serde_json::to_string_pretty(&json!({ "tasks": items })).unwrap_or_default();
    if let Err(e) =
        crate::util_fs::write_atomic(std::path::Path::new(&ruta), datos.as_bytes(), 0o600)
    {
        eprintln!("[task_scheduler] no se pudo guardar la cola en {ruta}: {e}");
    }
}

/// Restaura la cola desde disco.
///
/// MEASURED (2026-11-23, auditoría de calidad): antes `restore()` devolvía 0
/// tanto si no había cola como si la cola estaba CORRUPTA (JSON inválido) ⇒
/// el llamante no podía distinguir "no hay nada que restaurar" de "el
/// trabajo se perdió" (la clase de bug nº4 de los 4 bugs reales del motor
/// de backup: el llamante necesita el MOTIVO, no un error genérico).
///
/// Ahora:
/// * si el fichero no existe ⇒ 0 (y no es un error);
/// * si el fichero existe pero no se puede leer ⇒ se avisa por stderr;
/// * si el fichero está corrupto ⇒ se avisa por stderr y se **conserva**
///   como `<cola>.corrupto` (el trabajo no se borra: queda para inspección
///   o rescate manual) y se devuelve 0.
pub fn restore() -> usize {
    let ruta = queue_path();
    let txt = match std::fs::read_to_string(&ruta) {
        Ok(t) => t,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                eprintln!("[task_scheduler] no se pudo leer la cola {ruta}: {e}");
            }
            return 0;
        }
    };
    let v: Value = match serde_json::from_str(&txt) {
        Ok(v) => v,
        Err(e) => {
            let copia = format!("{ruta}.corrupto");
            let _ = std::fs::rename(&ruta, &copia);
            eprintln!(
                "[task_scheduler] la cola {ruta} está CORRUPTA ({e}); se conservó en {copia}"
            );
            return 0;
        }
    };
    let Some(items) = v["tasks"].as_array() else {
        eprintln!("[task_scheduler] la cola {ruta} no tiene la lista 'tasks'");
        return 0;
    };
    let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let mut n = 0;
    for it in items {
        let state = State::from_str(it["state"].as_str().unwrap_or("pending"));
        // Una tarea que quedó "running" al morir el proceso vuelve a pendiente.
        let state = if state == State::Running {
            State::Pending
        } else {
            state
        };
        q.push(Task {
            id: it["id"].as_str().unwrap_or("").to_string(),
            kind: it["kind"].as_str().unwrap_or("").to_string(),
            priority: it["priority"].as_u64().unwrap_or(0) as u8,
            payload: it["payload"].clone(),
            state,
            attempts: it["attempts"].as_u64().unwrap_or(0) as u32,
            max_attempts: it["max_attempts"]
                .as_u64()
                .map(intentos)
                .unwrap_or_else(|| {
                    intentos(crate::effective_config::u64_de("cola.max_attempts", 2))
                }),
            deps: it["deps"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
            res: Resources::default(),
            created_at: it["created_at"].as_u64().unwrap_or(0),
            started_at: it["started_at"].as_u64(),
            finished_at: it["finished_at"].as_u64(),
            error: it["error"].as_str().map(|s| s.to_string()),
            result: None,
            node: it["node"].as_str().unwrap_or("").to_string(),
            resume_after: it["resume_after"].as_u64(),
            lease_expira: it["lease_expira"].as_u64(),
            motivo_pausa: it["motivo_pausa"].as_str().map(|s| s.to_string()),
            redistributions: it["redistributions"].as_u64().unwrap_or(0) as u32,
            previous_node: it["previous_node"].as_str().unwrap_or("").to_string(),
            redistribution_reason: it["redistribution_reason"]
                .as_str()
                .unwrap_or("")
                .to_string(),
        });
        n += 1;
    }
    n
}

/// May the queue be synchronized with Drive (the knob
/// `cola.sincronizar_drive`)?
///
/// MEASURED (2026-12-04): this knob was documented and NOBODY read it: the
/// queue ALWAYS went to Drive (and always came back from it).  Now the
/// configuration decides: with the knob off the queue stays local (the
/// daemon still works, it just does not share the tasks with the swarm).
pub fn drive_sync_enabled() -> bool {
    crate::effective_config::bool_de("cola.sincronizar_drive", true)
}

/// Exporta las tareas pendientes (reparto entre nodos).
pub fn export_tasks(node: &str) -> Value {
    let q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let tasks: Vec<Value> = q
        .iter()
        .filter(|t| t.state == State::Pending)
        .map(|t| {
            json!({
                "id": t.id, "kind": t.kind, "priority": t.priority,
                "payload": t.payload, "deps": t.deps,
                "node": node,
                "redistributions": t.redistributions,
                "previous_node": t.previous_node,
                "redistribution_reason": t.redistribution_reason,
            })
        })
        .collect();
    json!({ "ok": true, "node": node, "count": tasks.len(), "tasks": tasks })
}

/// Exporta **todas** las tareas con su estado (para sincronizar nodos).
///
/// `export_tasks` sólo saca las `pending`: para sincronizar hace falta el
/// estado completo (running, paused, done...).
pub fn export_all_tasks(node: &str) -> Value {
    let q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let tasks: Vec<Value> = q
        .iter()
        .map(|t| {
            json!({
                "id": t.id, "kind": t.kind, "state": t.state.as_str(),
                "priority": t.priority, "payload": t.payload,
                "attempts": t.attempts, "max_attempts": t.max_attempts,
                "deps": t.deps, "node": t.node, "error": t.error,
                "resume_after": t.resume_after, "lease_expira": t.lease_expira,
                "motivo_pausa": t.motivo_pausa,
                "redistributions": t.redistributions,
                "previous_node": t.previous_node,
                "redistribution_reason": t.redistribution_reason,
                "created_at": t.created_at, "started_at": t.started_at,
                "finished_at": t.finished_at,
            })
        })
        .collect();
    json!({ "ok": true, "node": node, "count": tasks.len(), "tasks": tasks })
}

/// Cuanto "avanzado" está un estado (para la fusión).
fn rango_estado(s: State) -> u8 {
    match s {
        State::Done => 5,
        State::Running => 4,
        State::Paused => 3,
        State::Pending => 2,
        State::Failed => 1,
        State::Canceled => 0,
    }
}

/// Fusiona las tareas de otro nodo con las locales **por id**.
///
/// Regla: gana el estado más avanzado (done > running > paused > pending).
/// Así, un nodo que acaba de terminar una tarea no la re-ejecuta otro, y
/// una tarea que el otro nodo tiene en curso no se duplica aquí.
/// Devuelve (insertadas, actualizadas).
pub fn merge_tasks(v: &Value) -> (usize, usize) {
    let Some(items) = v["tasks"].as_array() else {
        return (0, 0);
    };
    let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let mut ins = 0;
    let mut upd = 0;
    for it in items {
        let id = it["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() {
            continue;
        }
        let remoto = State::from_str(it["state"].as_str().unwrap_or("pending"));
        match q.iter_mut().find(|t| t.id == id) {
            None => {
                q.push(Task {
                    id,
                    kind: it["kind"].as_str().unwrap_or("").to_string(),
                    priority: it["priority"].as_u64().unwrap_or(0) as u8,
                    payload: it["payload"].clone(),
                    state: remoto,
                    attempts: it["attempts"].as_u64().unwrap_or(0) as u32,
                    max_attempts: it["max_attempts"]
                        .as_u64()
                        .map(intentos)
                        .unwrap_or_else(|| {
                            intentos(crate::effective_config::u64_de("cola.max_attempts", 2))
                        }),
                    deps: it["deps"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    res: Resources::default(),
                    created_at: it["created_at"].as_u64().unwrap_or_else(now),
                    started_at: it["started_at"].as_u64(),
                    finished_at: it["finished_at"].as_u64(),
                    error: it["error"].as_str().map(|s| s.to_string()),
                    result: None,
                    node: it["node"].as_str().unwrap_or("").to_string(),
                    resume_after: it["resume_after"].as_u64(),
                    lease_expira: it["lease_expira"].as_u64(),
                    motivo_pausa: it["motivo_pausa"].as_str().map(|s| s.to_string()),
                    redistributions: it["redistributions"].as_u64().unwrap_or(0) as u32,
                    previous_node: it["previous_node"].as_str().unwrap_or("").to_string(),
                    redistribution_reason: it["redistribution_reason"]
                        .as_str()
                        .unwrap_or("")
                        .to_string(),
                });
                ins += 1;
            }
            Some(local) => {
                if rango_estado(remoto) > rango_estado(local.state) {
                    local.state = remoto;
                    local.node = it["node"].as_str().unwrap_or("").to_string();
                    local.resume_after = it["resume_after"].as_u64();
                    local.lease_expira = it["lease_expira"].as_u64();
                    local.motivo_pausa = it["motivo_pausa"].as_str().map(|s| s.to_string());
                    local.error = it["error"].as_str().map(|s| s.to_string());
                    local.finished_at = it["finished_at"].as_u64();
                    upd += 1;
                }
                // The redistribution counter travels with the task: the
                // highest one wins (both instances may have taken the task
                // back) and the reason of the first one is kept (the work
                // has ONE history, not two).
                let remotas = it["redistributions"].as_u64().unwrap_or(0) as u32;
                if remotas > local.redistributions {
                    local.redistributions = remotas;
                }
                if local.redistribution_reason.is_empty() {
                    local.redistribution_reason = it["redistribution_reason"]
                        .as_str()
                        .unwrap_or("")
                        .to_string();
                    local.previous_node = it["previous_node"].as_str().unwrap_or("").to_string();
                }
            }
        }
    }
    drop(q);
    if ins + upd > 0 {
        persist();
    }
    (ins, upd)
}

/// Importa tareas desde otro nodo (fusión por id).
pub fn import_tasks(v: &Value) -> usize {
    let Some(items) = v["tasks"].as_array() else {
        return 0;
    };
    let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let mut n = 0;
    for it in items {
        let id = it["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() || q.iter().any(|t| t.id == id) {
            continue;
        }
        q.push(Task {
            id,
            kind: it["kind"].as_str().unwrap_or("").to_string(),
            priority: it["priority"].as_u64().unwrap_or(0) as u8,
            payload: it["payload"].clone(),
            state: State::Pending,
            attempts: 0,
            max_attempts: intentos(crate::effective_config::u64_de("cola.max_attempts", 2)),
            deps: it["deps"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
            res: Resources::default(),
            created_at: now(),
            started_at: None,
            finished_at: None,
            error: None,
            result: None,
            node: it["node"].as_str().unwrap_or("").to_string(),
            resume_after: it["resume_after"].as_u64(),
            lease_expira: it["lease_expira"].as_u64(),
            motivo_pausa: it["motivo_pausa"].as_str().map(|s| s.to_string()),
            redistributions: it["redistributions"].as_u64().unwrap_or(0) as u32,
            previous_node: it["previous_node"].as_str().unwrap_or("").to_string(),
            redistribution_reason: it["redistribution_reason"]
                .as_str()
                .unwrap_or("")
                .to_string(),
        });
        n += 1;
    }
    drop(q);
    persist();
    n
}

/// Estadísticas de la cola.
pub fn stats() -> Value {
    let q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let mut by_state = serde_json::Map::new();
    let mut by_kind = serde_json::Map::new();
    for t in q.iter() {
        let e = by_state
            .entry(t.state.as_str().to_string())
            .or_insert(json!(0));
        *e = json!(e.as_u64().unwrap_or(0) + 1);
        let k = by_kind.entry(t.kind.clone()).or_insert(json!(0));
        *k = json!(k.as_u64().unwrap_or(0) + 1);
    }
    let j = journal().lock().unwrap_or_else(|p| p.into_inner());
    json!({
        "ok": true,
        "tasks": q.len(),
        "by_state": Value::Object(by_state),
        "by_kind": Value::Object(by_kind),
        "journal_entries": j.len(),
        "queue_path": queue_path(),
    })
}

/// Lista las tareas en JSON.
pub fn list_json() -> Value {
    json!({
        "ok": true,
        "tasks": list().iter().map(|t| json!({
            "id": t.id, "kind": t.kind, "priority": t.priority,
            "state": t.state.as_str(), "attempts": t.attempts,
            "deps": t.deps, "created_at": t.created_at,
            "started_at": t.started_at, "finished_at": t.finished_at,
            "error": t.error, "node": t.node,
            "redistributions": t.redistributions,
            "redistribution_reason": t.redistribution_reason,
            "previous_node": t.previous_node,
        })).collect::<Vec<Value>>(),
    })
}

/// UNA tarea con su resultado.
///
/// MEDIDO (2026-12-03, el jefe): el jefe pasa TRABAJOS al agente y quiere
/// leer COMO HAN IDO.  `list_json()` no lleva el resultado (para no
/// arrastrarlo en cada listado), asi que esta es la vista de UNA tarea.
pub fn task_json(id: &str) -> Option<Value> {
    let t = get(id)?;
    Some(json!({
        "id": t.id,
        "kind": t.kind,
        "priority": t.priority,
        "state": t.state.as_str(),
        "attempts": t.attempts,
        "payload": t.payload,
        "created_at": t.created_at,
        "started_at": t.started_at,
        "finished_at": t.finished_at,
        "error": t.error,
        "result": t.result,
        "node": t.node,
        "redistributions": t.redistributions,
        "redistribution_reason": t.redistribution_reason,
        "previous_node": t.previous_node,
    }))
}

/// Journal completo (auditoría de lo ejecutado).
pub fn journal_json(limit: usize) -> Value {
    let j = journal().lock().unwrap_or_else(|p| p.into_inner());
    let start = j.len().saturating_sub(limit);
    json!({ "ok": true, "entries": j[start..].to_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encolar_y_listar() {
        let id = submit(
            "test.kind",
            json!({ "x": 1 }),
            5,
            vec![],
            Resources::default(),
        );
        assert!(!id.is_empty());
        let t = get(&id).expect("la tarea debe existir");
        assert_eq!(t.kind, "test.kind");
        assert_eq!(t.priority, 5);
        assert_eq!(t.state, State::Pending);
        cancel(&id);
        assert_eq!(get(&id).unwrap().state, State::Canceled);
    }

    #[test]
    fn las_dependencias_bloquean_hasta_que_se_resuelven() {
        let a = submit("test.dep_a", json!({}), 5, vec![], Resources::default());
        let b = submit(
            "test.dep_b",
            json!({}),
            5,
            vec![a.clone()],
            Resources::default(),
        );
        // "b" depende de "a": no es elegible hasta que "a" esté hecha.
        let q = list();
        let tb = q.iter().find(|t| t.id == b).unwrap();
        assert!(!deps_ok(tb, &q));
        // Se marca "a" como hecha y entonces "b" sí queda satisfecha.
        {
            let mut q2 = queue().lock().unwrap_or_else(|p| p.into_inner());
            if let Some(t) = q2.iter_mut().find(|t| t.id == a) {
                t.state = State::Done;
            }
        }
        let q3 = list();
        let tb3 = q3.iter().find(|t| t.id == b).unwrap();
        assert!(deps_ok(tb3, &q3));
    }

    #[test]
    fn la_prioridad_manda_en_la_seleccion() {
        let low = submit("test.low", json!({}), 1, vec![], Resources::default());
        let high = submit("test.high", json!({}), 9, vec![], Resources::default());
        let q = list();
        let picked = pick(&q, true, 3).expect("debe elegir una");
        assert_eq!(picked, high);
        cancel(&low);
        cancel(&high);
    }

    #[test]
    fn las_tareas_pesadas_se_omiten_sin_presupuesto() {
        let id = submit(
            "test.heavy",
            json!({}),
            9,
            vec![],
            Resources {
                cpu: 3,
                net: false,
                heavy: true,
            },
        );
        let q = list();
        assert!(pick(&q, false, 3).is_none() || pick(&q, false, 3).unwrap() != id);
        cancel(&id);
    }

    #[test]
    fn exportar_e_importar_reparte_tareas() {
        let id = submit(
            "test.export",
            json!({ "k": 1 }),
            3,
            vec![],
            Resources::default(),
        );
        let exp = export_tasks("nodo-b");
        assert!(exp["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == json!(id)));
        // El nodo receptor no duplica ids ya conocidos.
        let n = import_tasks(&exp);
        assert_eq!(n, 0, "no debe reimportar tareas ya presentes");
        cancel(&id);
    }

    #[test]
    fn el_estado_usa_nombres_estables() {
        assert_eq!(State::Pending.as_str(), "pending");
        assert_eq!(State::from_str("failed"), State::Failed);
    }
}

// ---------------------------------------------------------------------------
// MIGRACIÓN Y PAUSA (2026-11-22)
//
// MEASURED: los agentes de la flota se quedaron SIN CUOTA a mitad de un
// bloque y perdieron el trabajo que no estaba commiteado.  Con estas tres
// funciones, la cola no se pierde y el trabajo se REPARTE:
//
// * `pausar_por_cuota`: el nodo agota la cuota -> sus tareas quedan en
//   `paused` con `resume_after = reset_at` (no se cortan a mitad).
// * `migrar_tareas`: el nodo died/se quedo sin cuota -> sus tareas pasan a
//   otro nodo, que las retoma desde el checkpoint.
// * `expirar_leases`: el nodo murio sin devolver la tarea -> el lease
//   caduca y la tarea vuelve a la cola para que otro la coja.
// ---------------------------------------------------------------------------

/// Pausa las tareas de un nodo porque se agotó la cuota.
///
/// Devuelve cuántas quedaron en pausa.  `reset_at` es el epoch del reset;
/// si es `None`, la pausa es de 15 minutos por defecto.
pub fn pausar_por_cuota(node: &str, reset_at: Option<u64>, motivo: &str) -> usize {
    let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let hasta = reset_at.unwrap_or(now() + 900);
    let mut n = 0;
    for t in q.iter_mut() {
        if t.node == node && (t.state == State::Running || t.state == State::Pending) {
            t.state = State::Paused;
            t.resume_after = Some(hasta);
            t.motivo_pausa = Some(motivo.to_string());
            n += 1;
        }
    }
    drop(q);
    persist();
    n
}

/// Reasigna las tareas de un nodo a otro (handoff).
///
/// Útil cuando un agente falla, se queda sin cuota o se apaga: el trabajo
/// pasa a otro nodo SIN perderse.
pub fn migrar_tareas(desde: &str, hacia: &str) -> usize {
    let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let mut n = 0;
    for t in q.iter_mut() {
        if t.node == desde && matches!(t.state, State::Running | State::Pending | State::Paused) {
            t.node = hacia.to_string();
            t.state = State::Pending;
            t.resume_after = None;
            t.lease_expira = None;
            t.motivo_pausa = None;
            n += 1;
        }
    }
    drop(q);
    persist();
    n
}

/// Devuelve a la cola las tareas cuyo lease ha caducado.
///
/// Un nodo que muere con una tarea en curso NO la pierde: el lease caduca
/// y otro nodo puede cogerla.
pub fn expirar_leases() -> usize {
    let t0 = now();
    let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let mut n = 0;
    for t in q.iter_mut() {
        // MEASURED (2026-11-23, auditoría de calidad): `expirar_leases` sólo
        // miraba las tareas EN CURSO (`Running`).  Una tarea REPARTIDA
        // (`repartir_por_nodo` la deja en `Pending` con `node` y
        // `lease_expira` puestos) cuyo nodo moría ANTES de empezarla se
        // quedaba apuntando a ese nodo para siempre:
        //   * `expirar_leases` no la tocaba (no estaba `Running`);
        //   * `repartir_por_nodo` sólo coge tareas con `node` VACÍO;
        //   => el trabajo NUNCA volvía a repartirse: la tarea se quedaba
        //      colgada para siempre (trabajo perdido en silencio).
        // Ahora una lease caducada libera el nodo SIEMPRE, esté la tarea en
        // curso o pendiente.
        if !t.lease_expira.map(|e| e <= t0).unwrap_or(false) {
            continue;
        }
        match t.state {
            State::Running => {
                t.state = State::Pending;
                t.node = String::new();
                t.lease_expira = None;
                t.motivo_pausa = Some("lease caducado (el nodo no devolvio la tarea)".to_string());
                n += 1;
            }
            State::Pending => {
                t.node = String::new();
                t.lease_expira = None;
                n += 1;
            }
            _ => {}
        }
    }
    drop(q);
    if n > 0 {
        persist();
    }
    n
}

/// Asigna un lease a las tareas que este nodo está ejecutando.
///
/// `segundos` = duración del lease; el nodo lo refresca mientras trabaja.
pub fn renovar_lease(nodo: &str, segundos: u64) -> usize {
    let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let mut n = 0;
    for t in q.iter_mut() {
        if t.node == nodo && t.state == State::Running {
            t.lease_expira = Some(now() + segundos);
            n += 1;
        }
    }
    drop(q);
    n
}

/// Reparte el trabajo entre nodos: cada nodo coge hasta `max` tareas
/// pendientes.  Devuelve los ids que se ha asignado.
pub fn repartir_por_nodo(nodo: &str, max: usize, lease_segundos: u64) -> Vec<String> {
    let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
    let mut out = Vec::new();
    for t in q.iter_mut() {
        if out.len() >= max {
            break;
        }
        if t.state == State::Pending && t.node.is_empty() {
            t.node = nodo.to_string();
            t.lease_expira = Some(now() + lease_segundos);
            out.push(t.id.clone());
        }
    }
    drop(q);
    if !out.is_empty() {
        persist();
    }
    out
}

// ---------------------------------------------------------------------------
// REDISTRIBUTION (2026-12-04)
//
// MEASURED (2026-12-04, the boss): "redistribute the tasks when the other
// MegaDaemons ignore them".  The queue handed a task to another instance and
// FORGOT it: when that instance never answered (no ack, no result) the task
// stayed in the queue pointing at a node that was never going to do anything
// with it, and the work was lost in silence.
//
// THE RULE (written down so nobody has to guess it):
//
//   * A task that a PEER owns (its `node` is another instance) and that is
//     still `pending` or `running` is TAKEN BACK when either
//       (a) the peer is known to be DOWN (the swarm saw it and it did not
//           report in time), or
//       (b) the peer did not answer within the DEADLINE (the lease of the
//           task expired).
//   * The task goes back to the LOCAL queue with the SAME id (no copy, so the
//     work is never executed twice) and it is REASSIGNED: to another peer
//     that is alive, or to the local instance when there is nobody else.
//   * Every reassignment counts. After the cap (the knob `cola.reintentos`)
//     the task is not handed to another peer anymore: it stays with the local
//     instance, so the work is never lost and the loop can never be endless.
//   * Every reassignment is written to the journal of the queue (the one
//     that already exists) and the reason travels with the task and with its
//     result.
// ---------------------------------------------------------------------------

/// Default deadline (in seconds) a peer may keep a task without answering.
pub const REDISTRIBUTION_DEADLINE_SECS: u64 = 300;

/// Default cap of reassignments of the same task.
pub const REDISTRIBUTION_LIMIT: u32 = 3;

/// The deadline (in seconds) a peer may keep a task without answering.
///
/// The knob `cola.lease_s` is the source of truth: it is the window of the
/// queue, so the peer has exactly that time to answer before the task is
/// taken back from it.
pub fn redistribution_deadline_secs() -> u64 {
    crate::effective_config::u64_de("cola.lease_s", REDISTRIBUTION_DEADLINE_SECS)
}

/// The cap of reassignments of the same task (the knob `cola.reintentos`).
pub fn redistribution_limit() -> u32 {
    let n = crate::effective_config::u64_de("cola.reintentos", REDISTRIBUTION_LIMIT as u64);
    n.min(u32::MAX as u64) as u32
}

/// Why a task was taken back from the peer that had it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedistributionReason {
    /// The peer never acknowledged the task (it stayed pending).
    NoAck,
    /// The peer acknowledged it but never delivered a result.
    NoResult,
    /// The peer is down: the swarm knows it and it did not report.
    PeerDown,
}

impl RedistributionReason {
    /// The stable code of the reason (it travels with the task).
    pub fn code(self) -> &'static str {
        match self {
            RedistributionReason::NoAck => "no_ack",
            RedistributionReason::NoResult => "no_result",
            RedistributionReason::PeerDown => "peer_down",
        }
    }

    /// The sentence that the journal and the result carry.
    pub fn message(self) -> &'static str {
        match self {
            RedistributionReason::NoAck => "the peer never acknowledged the task",
            RedistributionReason::NoResult => "the peer never delivered a result",
            RedistributionReason::PeerDown => "the peer is down",
        }
    }
}

/// What the swarm knows about one peer.
#[derive(Clone, Debug, PartialEq)]
pub struct PeerState {
    /// The id of the peer (the same id the queue uses in `node`).
    pub id: String,
    /// Whether the peer reported recently.
    pub alive: bool,
}

/// One task taken back from a peer and reassigned.
#[derive(Clone, Debug, PartialEq)]
pub struct Redistribution {
    /// The id of the task (the SAME id: the work is never duplicated).
    pub task_id: String,
    /// The peer that had the task.
    pub from_node: String,
    /// The new owner (empty = the local instance).
    pub to_node: String,
    /// Why it was taken back.
    pub reason: RedistributionReason,
    /// How many times this task has been reassigned (after this one).
    pub count: u32,
}

/// Another peer that is alive: not the one that just ignored the task and
/// not this instance.  The choice is deterministic (the smallest id) so two
/// instances that see the same swarm do the same thing.
fn another_live_peer(
    peers: Option<&[PeerState]>,
    previous_owner: &str,
    local_node: &str,
) -> Option<String> {
    let known = peers?;
    let mut candidates: Vec<&str> = known
        .iter()
        .filter(|p| {
            p.alive && p.id != previous_owner && p.id != local_node && !p.id.trim().is_empty()
        })
        .map(|p| p.id.as_str())
        .collect();
    candidates.sort_unstable();
    candidates.first().map(|s| (*s).to_string())
}

/// Takes back the tasks that the peers ignored and reassigns them.
///
/// * `deadline_secs`: how long a peer may keep a task without answering.
///   The lease of the task wins over this value: a task with a lease is
///   taken back when the lease expires; a task without one uses this
///   deadline from the moment it was created.
/// * `max_redistributions`: how many times the same task may be handed to
///   another peer.  After that the task stays with the local instance.
/// * `peers`: what the swarm knows about the other instances.  `None`
///   means "unknown" and then only the deadline applies: a peer that is not
///   on the list is NOT assumed to be down (that would be a lie).
/// * `local_node`: the id of this instance.
///
/// Returns one entry per task that was reassigned; the journal of the queue
/// gets one line per entry.
pub fn redistribute_ignored(
    deadline_secs: u64,
    max_redistributions: u32,
    peers: Option<&[PeerState]>,
    local_node: &str,
) -> Vec<Redistribution> {
    let t0 = now();
    let mut out: Vec<Redistribution> = Vec::new();
    {
        let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
        for t in q.iter_mut() {
            // 1) Only the tasks that a PEER owns (an empty owner is ours).
            if t.node.trim().is_empty() || t.node == local_node {
                continue;
            }
            // 2) Only the ones that are not finished yet.
            if !matches!(t.state, State::Pending | State::Running) {
                continue;
            }
            // 3) The reason: the peer is down, or it did not answer in time.
            let known_down = match peers {
                Some(known) => match known.iter().find(|p| p.id == t.node) {
                    Some(p) => !p.alive,
                    None => false,
                },
                None => false,
            };
            let reason = if known_down {
                RedistributionReason::PeerDown
            } else {
                let deadline = match t.lease_expira {
                    Some(e) => e,
                    None => t.created_at.saturating_add(deadline_secs),
                };
                if t0 < deadline {
                    continue; // the peer still has time to answer
                }
                if t.state == State::Running {
                    RedistributionReason::NoResult
                } else {
                    RedistributionReason::NoAck
                }
            };

            // 4) The task goes back to the local queue (same id, no copy).
            let from = t.node.clone();
            t.redistributions += 1;
            t.previous_node = from.clone();
            t.redistribution_reason = reason.code().to_string();
            t.node = String::new();
            t.state = State::Pending;
            t.lease_expira = None;
            t.resume_after = None;
            t.motivo_pausa = None;

            // 5) Reassign: another peer that is alive, or the local instance.
            //    The task is only handed to another peer when the swarm
            //    KNOWS the peer that ignored it: the ids of the queue and the
            //    ids of the swarm are the same namespace, and handing a task
            //    to a peer of another namespace would be a wild guess.
            let owner_known = match peers {
                Some(known) => known.iter().any(|p| p.id == from),
                None => false,
            };
            let target = if t.redistributions < max_redistributions && owner_known {
                another_live_peer(peers, &from, local_node)
            } else {
                None
            };
            if let Some(peer) = target {
                t.node = peer.clone();
                t.lease_expira = Some(t0 + deadline_secs);
            }
            out.push(Redistribution {
                task_id: t.id.clone(),
                from_node: from,
                to_node: t.node.clone(),
                reason,
                count: t.redistributions,
            });
        }
    }
    if out.is_empty() {
        return out;
    }
    // 6) The journal of the queue (the one that already exists).
    for r in &out {
        let new_owner = if r.to_node.is_empty() {
            "the local instance".to_string()
        } else {
            r.to_node.clone()
        };
        record(
            "redistribution",
            &json!({
                "ok": true,
                "summary": format!(
                    "task {} taken back from {} ({}): reassigned to {} (reassignment {} of {})",
                    r.task_id,
                    r.from_node,
                    r.reason.message(),
                    new_owner,
                    r.count,
                    max_redistributions
                ),
            }),
        );
    }
    persist();
    out
}

/// The same pass with the real configuration and the real state of the swarm.
///
/// * The deadline comes from the knob `cola.lease_s`.
/// * The cap comes from the knob `cola.reintentos`.
/// * The liveness comes from the board of the coordination bus: a peer that
///   did not report within `mesh::STALE_PEER_SECS` is DOWN.
pub fn redistribute_ignored_now() -> Vec<Redistribution> {
    // Nothing is delegated: this is the common case and it has to stay cheap
    // (no file, no network, no hash).
    if !has_tasks_held_by_a_peer() {
        return Vec::new();
    }
    let deadline = redistribution_deadline_secs();
    let limit = redistribution_limit();
    let local = crate::mesh::instance_id_de(&crate::mesh::default_state_dir());
    let peers = swarm_peers();
    redistribute_ignored(deadline, limit, peers.as_deref(), &local)
}

/// Is there any task in the hands of another instance?
fn has_tasks_held_by_a_peer() -> bool {
    let q = queue().lock().unwrap_or_else(|p| p.into_inner());
    q.iter().any(|t| !t.node.trim().is_empty())
}

/// What the coordination bus knows about the other instances.
///
/// `None` when the board is not there: then the liveness of the swarm is
/// UNKNOWN and only the deadline of the task applies.
fn swarm_peers() -> Option<Vec<PeerState>> {
    let board = crate::mesh::board_path(&crate::mesh::default_state_dir());
    let txt = std::fs::read_to_string(board).ok()?;
    let v: Value = serde_json::from_str(&txt).ok()?;
    let peers = v.get("peers")?.as_array()?.clone();
    let t0 = now() as i64;
    let ttl = crate::mesh::STALE_PEER_SECS;
    let out: Vec<PeerState> = peers
        .iter()
        .filter_map(|p| {
            let id = p.get("id")?.as_str()?.trim().to_string();
            if id.is_empty() {
                return None;
            }
            let last = p
                .get("last_seen")
                .and_then(|s| s.as_str())
                .and_then(crate::mesh::iso_to_epoch)
                .unwrap_or(0);
            let alive = last > 0 && (t0 - last) <= ttl;
            Some(PeerState { id, alive })
        })
        .collect();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

#[cfg(test)]
mod tests_redistribution {
    use super::*;

    /// Hands a task to a peer, the way `repartir_por_nodo` does.
    fn assign_to_peer(id: &str, node: &str, state: State, lease: Option<u64>) {
        let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
        if let Some(t) = q.iter_mut().find(|t| t.id == id) {
            t.node = node.to_string();
            t.state = state;
            t.lease_expira = lease;
        }
    }

    /// A task of the test bank.
    fn new_task(kind: &str) -> String {
        submit(kind, json!({}), 1, vec![], Resources::default())
    }

    #[test]
    fn a_task_that_nobody_answers_goes_back_to_the_local_queue() {
        let id = new_task("test.redistribution");
        assign_to_peer(&id, "peer-a", State::Pending, Some(now() - 1));

        let out = redistribute_ignored(300, 3, None, "local-node");

        assert_eq!(out.len(), 1, "the ignored task is taken back");
        assert_eq!(out[0].task_id, id);
        assert_eq!(out[0].from_node, "peer-a");
        assert_eq!(out[0].reason, RedistributionReason::NoAck);
        let t = get(&id).expect("the task still exists");
        assert!(t.node.is_empty(), "the task is back in the local queue");
        assert_eq!(t.state, State::Pending);
        assert_eq!(t.redistributions, 1);
        assert_eq!(t.redistribution_reason, "no_ack");
        assert_eq!(t.previous_node, "peer-a");
    }

    #[test]
    fn a_task_that_is_still_running_on_a_peer_is_taken_back_too() {
        let id = new_task("test.redistribution.running");
        assign_to_peer(&id, "peer-a", State::Running, Some(now() - 1));

        let out = redistribute_ignored(300, 3, None, "local-node");

        assert_eq!(out.len(), 1);
        assert_eq!(out[0].reason, RedistributionReason::NoResult);
        let t = get(&id).unwrap();
        assert_eq!(t.state, State::Pending);
        assert_eq!(t.redistribution_reason, "no_result");
    }

    #[test]
    fn a_dead_peer_is_taken_back_at_once() {
        // The peer is down: the task does NOT have to wait for the deadline.
        let id = new_task("test.redistribution.dead");
        assign_to_peer(&id, "peer-a", State::Pending, Some(now() + 3600));
        let peers = vec![PeerState {
            id: "peer-a".to_string(),
            alive: false,
        }];

        let out = redistribute_ignored(300, 3, Some(&peers), "local-node");

        assert_eq!(out.len(), 1);
        assert_eq!(out[0].reason, RedistributionReason::PeerDown);
        assert!(
            out[0].to_node.is_empty(),
            "there is nobody else: it stays here"
        );
        let t = get(&id).unwrap();
        assert!(t.node.is_empty());
        assert_eq!(t.state, State::Pending);
    }

    #[test]
    fn the_task_goes_to_another_peer_that_is_alive() {
        let id = new_task("test.redistribution.other");
        assign_to_peer(&id, "peer-a", State::Pending, Some(now() - 1));
        let peers = vec![
            PeerState {
                id: "peer-a".to_string(),
                alive: false,
            },
            PeerState {
                id: "peer-c".to_string(),
                alive: true,
            },
            PeerState {
                id: "peer-b".to_string(),
                alive: true,
            },
        ];

        let out = redistribute_ignored(300, 3, Some(&peers), "local-node");

        assert_eq!(out.len(), 1);
        assert_eq!(out[0].reason, RedistributionReason::PeerDown);
        assert_eq!(out[0].to_node, "peer-b", "the choice is deterministic");
        let t = get(&id).unwrap();
        assert_eq!(t.node, "peer-b");
        assert!(
            t.lease_expira.unwrap_or(0) > now(),
            "the new owner gets a new lease"
        );
    }

    #[test]
    fn a_peer_that_still_has_time_is_not_taken_back() {
        let id = new_task("test.redistribution.wait");
        assign_to_peer(&id, "peer-a", State::Pending, Some(now() + 3600));

        let out = redistribute_ignored(300, 3, None, "local-node");

        assert!(out.is_empty(), "the peer still has time to answer");
        let t = get(&id).unwrap();
        assert_eq!(t.node, "peer-a");
        assert_eq!(t.redistributions, 0);
    }

    #[test]
    fn a_peer_that_the_swarm_does_not_know_is_not_assumed_to_be_down() {
        let id = new_task("test.redistribution.unknown");
        assign_to_peer(&id, "peer-x", State::Pending, Some(now() + 3600));
        let peers = vec![PeerState {
            id: "peer-a".to_string(),
            alive: true,
        }];

        let out = redistribute_ignored(300, 3, Some(&peers), "local-node");

        assert!(out.is_empty(), "an unknown peer is not a dead peer");
        assert_eq!(get(&id).unwrap().node, "peer-x");
    }

    #[test]
    fn the_local_instance_never_takes_its_own_tasks_back() {
        let id = new_task("test.redistribution.own");
        assign_to_peer(&id, "local-node", State::Pending, Some(now() - 1));

        let out = redistribute_ignored(300, 3, None, "local-node");

        assert!(out.is_empty());
        assert_eq!(get(&id).unwrap().node, "local-node");
    }

    #[test]
    fn the_redistribution_stops_at_the_cap() {
        let id = new_task("test.redistribution.cap");
        {
            let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
            if let Some(t) = q.iter_mut().find(|t| t.id == id) {
                t.node = "peer-a".to_string();
                t.state = State::Pending;
                t.lease_expira = Some(now() - 1);
                t.redistributions = 2; // the cap is 3
            }
        }
        let peers = vec![
            PeerState {
                id: "peer-a".to_string(),
                alive: false,
            },
            PeerState {
                id: "peer-b".to_string(),
                alive: true,
            },
        ];

        let out = redistribute_ignored(300, 3, Some(&peers), "local-node");

        assert_eq!(out.len(), 1);
        assert_eq!(out[0].count, 3);
        assert!(
            out[0].to_node.is_empty(),
            "at the cap the task stays with the local instance"
        );
        let t = get(&id).unwrap();
        assert_eq!(t.redistributions, 3);
        assert!(t.node.is_empty());
    }

    #[test]
    fn the_work_is_never_duplicated() {
        let id = new_task("test.redistribution.once");
        assign_to_peer(&id, "peer-a", State::Pending, Some(now() - 1));
        let antes = list().len();

        redistribute_ignored(300, 3, None, "local-node");

        let q = list();
        assert_eq!(q.len(), antes, "the reassignment does not create a copy");
        assert_eq!(q.iter().filter(|t| t.id == id).count(), 1);
    }

    #[test]
    fn merging_the_copy_of_another_instance_does_not_duplicate_the_task() {
        let id = new_task("test.redistribution.merge");
        assign_to_peer(&id, "peer-a", State::Pending, Some(now() - 1));
        redistribute_ignored(300, 3, None, "local-node");

        let export = export_all_tasks("peer-a");
        let (inserted, _) = merge_tasks(&export);

        assert_eq!(inserted, 0, "the task is already known");
        assert_eq!(list().iter().filter(|t| t.id == id).count(), 1);
    }

    #[test]
    fn every_redistribution_is_written_in_the_journal() {
        let id = new_task("test.redistribution.journal");
        assign_to_peer(&id, "peer-a", State::Pending, Some(now() - 1));
        let antes = journal_json(500)["entries"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0);

        redistribute_ignored(300, 3, None, "local-node");

        let entries = journal_json(500);
        let arr = entries["entries"].as_array().cloned().unwrap_or_default();
        assert!(arr.len() > antes, "the journal grew");
        let last = arr.last().cloned().unwrap_or(json!({}));
        assert_eq!(last["kind"], json!("redistribution"));
        let summary = last["summary"].as_str().unwrap_or("");
        assert!(
            summary.contains(&id),
            "the journal names the task: {summary}"
        );
        assert!(
            summary.contains("peer-a"),
            "the journal names the peer: {summary}"
        );
    }

    #[test]
    fn the_reason_travels_with_the_result() {
        let id = new_task("test.redistribution.result");
        assign_to_peer(&id, "peer-a", State::Pending, Some(now() - 1));
        redistribute_ignored(300, 3, None, "local-node");

        let r = run_task(&id).expect("the task runs");
        assert_eq!(r["redistribution"]["reason"], json!("no_ack"));
        assert_eq!(r["redistribution"]["count"], json!(1));
        assert_eq!(r["redistribution"]["previous_node"], json!("peer-a"));
        // And it stays in the result of the task.
        let t = get(&id).unwrap();
        let resultado = t.result.expect("the task has a result");
        assert_eq!(resultado["redistribution"]["reason"], json!("no_ack"));
    }

    #[test]
    fn the_counter_and_the_reason_survive_a_restart() {
        let id = new_task("test.redistribution.persist");
        assign_to_peer(&id, "peer-a", State::Pending, Some(now() - 1));
        redistribute_ignored(300, 3, None, "local-node");
        persist();

        let txt = std::fs::read_to_string(queue_path()).unwrap_or_default();
        let v: Value = serde_json::from_str(&txt).unwrap_or(json!({}));
        let tasks = v["tasks"].as_array().cloned().unwrap_or_default();
        let t = tasks
            .iter()
            .find(|t| t["id"] == json!(id))
            .expect("the task is on disk");
        assert_eq!(t["redistributions"], json!(1));
        assert_eq!(t["redistribution_reason"], json!("no_ack"));
        assert_eq!(t["previous_node"], json!("peer-a"));
    }

    #[test]
    fn the_deadline_and_the_cap_come_from_the_knobs_of_the_queue() {
        // The knobs of the queue are the source of truth: they were
        // documented but nobody read them.
        assert_eq!(
            redistribution_deadline_secs(),
            crate::effective_config::u64_de("cola.lease_s", REDISTRIBUTION_DEADLINE_SECS)
        );
        assert_eq!(
            redistribution_limit(),
            crate::effective_config::u64_de("cola.reintentos", REDISTRIBUTION_LIMIT as u64)
                .min(u32::MAX as u64) as u32
        );
        assert!(redistribution_deadline_secs() > 0);
    }

    #[test]
    fn the_reason_codes_are_stable() {
        assert_eq!(RedistributionReason::NoAck.code(), "no_ack");
        assert_eq!(RedistributionReason::NoResult.code(), "no_result");
        assert_eq!(RedistributionReason::PeerDown.code(), "peer_down");
    }
}

#[cfg(test)]
mod tests_migracion {
    use super::*;

    /// El objetivo: si un nodo se queda sin cuota o muere, la tarea NO se
    /// pierde y otro nodo puede cogerla.
    #[test]
    fn pausar_por_cuota_deja_las_tareas_para_el_reset() {
        let id = submit(
            "test-cuota",
            json!({"x": 1}),
            1,
            vec![],
            Resources::default(),
        );
        {
            let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
            if let Some(t) = q.iter_mut().find(|t| t.id == id) {
                t.node = "nodo-a".to_string();
                t.state = State::Running;
            }
        }
        let n = pausar_por_cuota("nodo-a", Some(now() + 3600), "cuota agotada");
        assert_eq!(n, 1);
        let t = get(&id).unwrap();
        assert_eq!(t.state, State::Paused);
        assert!(t.resume_after.unwrap() > now());
        assert_eq!(t.motivo_pausa.as_deref(), Some("cuota agotada"));
    }

    #[test]
    fn migrar_tareas_mueve_el_trabajo_a_otro_nodo() {
        let id = submit("test-migra", json!({}), 1, vec![], Resources::default());
        {
            let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
            if let Some(t) = q.iter_mut().find(|t| t.id == id) {
                t.node = "nodo-muerto".to_string();
                t.state = State::Running;
            }
        }
        let n = migrar_tareas("nodo-muerto", "nodo-vivo");
        assert_eq!(n, 1);
        let t = get(&id).unwrap();
        assert_eq!(t.node, "nodo-vivo");
        assert_eq!(t.state, State::Pending);
    }

    #[test]
    fn un_lease_caducado_devuelve_la_tarea_a_la_cola() {
        let id = submit("test-lease", json!({}), 1, vec![], Resources::default());
        {
            let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
            if let Some(t) = q.iter_mut().find(|t| t.id == id) {
                t.node = "nodo-muerto".to_string();
                t.state = State::Running;
                t.lease_expira = Some(now() - 10);
            }
        }
        assert_eq!(expirar_leases(), 1);
        let t = get(&id).unwrap();
        assert_eq!(t.state, State::Pending);
        assert!(t.node.is_empty());
    }

    #[test]
    fn una_tarea_pausada_no_se_ejecuta_hasta_el_reset() {
        let id = submit("test-pausa", json!({}), 1, vec![], Resources::default());
        {
            let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
            if let Some(t) = q.iter_mut().find(|t| t.id == id) {
                t.state = State::Paused;
                t.resume_after = Some(now() + 3600);
            }
        }
        let ids = repartir_por_nodo("nodo-x", 10, 60);
        assert!(!ids.contains(&id), "una tarea en pausa no se reparte");
    }

    #[test]
    fn the_enqueue_carries_the_cap_of_the_knob() {
        let id = submit("test.intentos", json!({}), 5, vec![], Resources::default());
        let t = get(&id).expect("the task has to exist");
        let esperado = crate::effective_config::u64_de("cola.max_attempts", 2).max(1) as u32;
        assert_eq!(
            t.max_attempts, esperado,
            "the task does not carry the cap of the knob"
        );
        assert!(t.max_attempts >= 1, "a task has to run at least once");
        cancel(&id);
    }

    #[test]
    fn the_cap_of_attempts_is_never_zero() {
        assert_eq!(intentos(0), 1);
        assert_eq!(intentos(1), 1);
        assert_eq!(intentos(2), 2);
        assert_eq!(intentos(u64::MAX), u32::MAX);
    }

    #[test]
    fn a_failure_is_retried_until_the_cap() {
        // An unknown kind ALWAYS fails: it is the deterministic failure.
        let id = submit("test.fallo", json!({}), 5, vec![], Resources::default());
        {
            let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
            if let Some(t) = q.iter_mut().find(|t| t.id == id) {
                t.max_attempts = 2;
            }
        }
        let r = ejecutar_tarea(&id);
        assert_eq!(r["ok"], json!(false), "an unknown kind has to fail");
        let t = get(&id).unwrap();
        assert_eq!(t.attempts, 1);
        assert_eq!(
            t.state,
            State::Pending,
            "with attempts left the task goes back to the queue"
        );
        let _ = ejecutar_tarea(&id);
        let t = get(&id).unwrap();
        assert_eq!(t.attempts, 2);
        assert_eq!(
            t.state,
            State::Failed,
            "with no attempts left the task fails"
        );
    }

    #[test]
    fn with_one_attempt_a_failure_is_not_retried() {
        let id = submit("test.fallo", json!({}), 5, vec![], Resources::default());
        {
            let mut q = queue().lock().unwrap_or_else(|p| p.into_inner());
            if let Some(t) = q.iter_mut().find(|t| t.id == id) {
                t.max_attempts = 1;
            }
        }
        let _ = ejecutar_tarea(&id);
        let t = get(&id).unwrap();
        assert_eq!(t.attempts, 1);
        assert_eq!(
            t.state,
            State::Failed,
            "a deterministic failure is not run twice"
        );
    }
}
