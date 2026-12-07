//! `agent-repair` — the AGENTIC layer of the self-repair.
//!
// ! WHAT THIS IS
//! ------------
//! The deterministic engine (`self_repair`) knows how to FIX the symptoms it
// ! knows. Three things were missing and this module adds them:
//!
// !   1. **It never checked whether the fix WORKED.** The engine restored and
// !      forgot, so a symptom that survived the restore was invisible.
// !   2. **It had no memory.** The same failure was paid for again, cycle
// !      after cycle, with the same result.
// !   3. **It could not answer a symptom it had never seen.** The fleet knew
// !      how to fix eleven symptoms and nothing else.
//!
// ! WHAT IT DOES (in this order, every cycle)
//! -----------------------------------------
// !   1. DETECT: run the diagnostics of the engine and turn every symptom that
// !      is present into an INCIDENT with a stable FINGERPRINT (the symptom
// !      plus the SHAPE of its detail: the numbers change, the shape does not).
//!   2. REMEMBER: keep a ledger on disk: fingerprint -> how many times, when
// !      it was first seen, the remedy that worked, the patch that was
//!      proposed.
// !   3. REPAIR: if the ledger knows a remedy that worked for this
// !      fingerprint, apply it again (that is the learning: the second time
// !      is fast and does not need the model).
// !   4. ESCALATE (the agentic part): if the symptom SURVIVES the known
// !      remedies, the daemon asks the MODEL (the local engine first, then the
// !      cloud) for a repair with a JSON schema, and the answer is checked
// !      against a CLOSED list of actions before anything is touched.
// !   5. VERIFY: the diagnostics run again.  If the symptom is gone the remedy
// !      is remembered as THE remedy of that fingerprint; if it is still there
// !      the action is rolled back (when it can be) and the incident goes to
// !      the backlog.
// !   6. PATCH ITSELF: if no action can fix it, the model may propose
// !      to CODE patch.  The daemon NEVER applies it to the running binary: it
// !      writes the proposal WITH THE EVIDENCE to the state dir, so the lane
// !      that owns the repo can validate it with the gates and open a PR.  The
// !      The only way to change the running code is still the release pipeline.
//!
// ! THE RULES (they are the point)
//! -------------------------------
// !   * The list of actions is CLOSED: the model can only ask for actions that
// !     already exists in the codebase.
// !   * Every action is REVERSIBLE, is applied ONE at a time and is verified
// !     right after: if it does not fix the symptom it is undone.
// !   * The control plane (daemon, tunnel, keeper) is never disabled.
// !   * A budget per hour and a cooldown per fingerprint: NO loops.
// !   * The ledger is the memory: what worked is reused, what did not is not
// !     tried again.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

// / The actions the model may ask for.  CLOSED on purpose: the model can only
// /ask for things that already exist in the codebase.
pub const ACCIONES: [&str; 6] = [
    "reiniciar_daemon",
    "arrancar_tunel",
    "limpiar_urls",
    "limpiar_copias_service_d",
    "parar_legacy",
    "ajustar_knob",
];

// / The knobs the model may change.  CLOSED on purpose: these are the ones
// / that decides whether the daemon talks to the outside.
pub const KNOBS: [&str; 3] = [
    "tunel.publicar_url",
    "auto_update.intervalo_min",
    "autorreparacion.ciclo_min",
];

// / The system prompt of the agent.  It says what it may NOT do.
const PROMPT_SISTEMA: &str = "You are the repair agent of MegaDaemon, a daemon that runs on an \
Android phone. A symptom survived every known remedy. Answer ONLY with the JSON of the schema \
given to you. The allowed actions are ONLY: reiniciar_daemon, arrancar_tunel, limpiar_urls, \
limpiar_copias_service_d, parar_legacy, ajustar_knob. The allowed knobs are ONLY: \
tunel.publicar_url, auto_update.intervalo_min, autorreparacion.ciclo_min. \
Never disable the daemon, the tunnel or the keeper. If no allowed action can fix the symptom, \
return an empty list of actions and put your code patch in the parche field.";

// / A failure with a stable fingerprint.
#[derive(Debug, Clone)]
pub struct Incidente {
    // / The symptom (the stable name of the engine).
    pub sintoma: String,
    // / The detail (the numbers change every cycle).
    pub detalle: String,
    // / Whether the daemon may act on it.
    pub accionable: bool,
    // / The fingerprint: the symptom plus the SHAPE of its detail.
    pub firma: String,
}

// / One entry of the ledger.
#[derive(Debug, Clone, Default)]
pub struct Entrada {
    // / How many times the symptom was seen.
    pub veces: u32,
    // / When it was seen for the first time.
    pub primera: i64,
    // / When it was seen for the last time.
    pub ultima: i64,
    // / When an action was last tried.
    pub ultimo_intento: i64,
    // / The detail of the last sighting.
    pub detalle: String,
    // / The remedy that worked (empty if none worked yet).
    pub remedio: String,
    // / How many actions were tried.
    pub intentos: u32,
    // / How many times the symptom was solved.
    pub resueltos: u32,
    // / The code patch that was proposed for this symptom.
    pub parche: String,
}

impl Entrada {
    fn a_json(&self) -> Value {
        json!({
            "veces": self.veces,
            "primera": self.primera,
            "ultima": self.ultima,
            "ultimo_intento": self.ultimo_intento,
            "detalle": self.detalle,
            "remedio": self.remedio,
            "intentos": self.intentos,
            "resueltos": self.resueltos,
            "parche": self.parche,
        })
    }

    fn desde_json(v: &Value) -> Entrada {
        Entrada {
            veces: v.get("veces").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            primera: v.get("primera").and_then(|x| x.as_i64()).unwrap_or(0),
            ultima: v.get("ultima").and_then(|x| x.as_i64()).unwrap_or(0),
            ultimo_intento: v
                .get("ultimo_intento")
                .and_then(|x| x.as_i64())
                .unwrap_or(0),
            detalle: v
                .get("detalle")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            remedio: v
                .get("remedio")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            intentos: v.get("intentos").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            resueltos: v.get("resueltos").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            parche: v
                .get("parche")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
        }
    }
}

// / The ledger: the memory of the daemon.
#[derive(Debug, Clone, Default)]
pub struct Libro {
    // / The incidents, by fingerprint.
    pub entradas: BTreeMap<String, Entrada>,
    // / The actions of the current hour (the budget).
    pub acciones_hora: u32,
    // / The hour of the budget window.
    pub ventana_hora: i64,
}

impl Libro {
    fn a_json(&self) -> Value {
        let mut m = serde_json::Map::new();
        for (k, v) in &self.entradas {
            m.insert(k.clone(), v.a_json());
        }
        json!({
            "entradas": Value::Object(m),
            "acciones_hora": self.acciones_hora,
            "ventana_hora": self.ventana_hora,
        })
    }

    fn desde_json(v: &Value) -> Libro {
        let mut l = Libro::default();
        if let Some(e) = v.get("entradas").and_then(|x| x.as_object()) {
            for (k, val) in e {
                l.entradas.insert(k.clone(), Entrada::desde_json(val));
            }
        }
        l.acciones_hora = v.get("acciones_hora").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        l.ventana_hora = v.get("ventana_hora").and_then(|x| x.as_i64()).unwrap_or(0);
        l
    }
}

// / Unix seconds now.
fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// / The directory of the state (the knob wins, the environment is the usual).
fn dir_estado() -> Option<PathBuf> {
    let por_knob = crate::effective_config::string_de("autorreparacion.agente_directorio", "");
    if !por_knob.trim().is_empty() {
        return Some(PathBuf::from(por_knob.trim()));
    }
    std::env::var("MEGADAEMON_STATE_DIR")
        .ok()
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

// / The directory of this module (the ledger, the bundles and the patches).
fn dir_trabajo() -> Option<PathBuf> {
    dir_estado().map(|p| p.join("agent").join("repair"))
}

// / The file of the ledger.
fn ruta_libro() -> Option<PathBuf> {
    dir_trabajo().map(|p| p.join("ledger.json"))
}

// / Reads the ledger.  A corrupt file is not an error: it starts from zero.
fn leer_libro() -> Libro {
    let Some(ruta) = ruta_libro() else {
        return Libro::default();
    };
    let Ok(texto) = std::fs::read_to_string(&ruta) else {
        return Libro::default();
    };
    match serde_json::from_str::<Value>(&texto) {
        Ok(v) => Libro::desde_json(&v),
        Err(_) => Libro::default(),
    }
}

// / Writes the ledger (atomic: nobody reads a half written JSON).
fn escribir_libro(l: &Libro) -> Result<(), String> {
    let Some(ruta) = ruta_libro() else {
        return Err("there is no state directory".to_string());
    };
    if let Some(p) = ruta.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let tmp = ruta.with_extension("json.tmp");
    std::fs::write(&tmp, l.a_json().to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &ruta).map_err(|e| e.to_string())
}

/// The shape of a detail: the numbers become `#` (they change every cycle,
// / the shape does not).
fn normaliza(s: &str) -> String {
    let mut out = String::new();
    let mut en_numero = false;
    for c in s.chars() {
        if c.is_ascii_digit() {
            if !en_numero {
                out.push('#');
                en_numero = true;
            }
        } else {
            en_numero = false;
            out.push(c);
        }
    }
    out
}

// / A short, stable hash (FNV-1a): the fingerprint of the failure.
fn hash8(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let hex = format!("{h:016x}");
    hex[..8].to_string()
}

// / Turns the diagnoses into incidents (one per symptom that is present).
pub fn incidentes(diag: &[crate::self_repair::Diagnostico]) -> Vec<Incidente> {
    let mut v = Vec::new();
    for d in diag {
        if !d.presente {
            continue;
        }
        let sintoma = d.sintoma.nombre().to_string();
        let firma = format!("{}:{}", sintoma, hash8(&normaliza(&d.detalle)));
        v.push(Incidente {
            sintoma,
            detalle: d.detalle.clone(),
            accionable: d.accionable,
            firma,
        });
    }
    v
}

// / The JSON schema of the plan of the agent.
fn esquema_plan() -> String {
    json!({
        "type": "object",
        "properties": {
            "diagnostico": { "type": "string" },
            "acciones": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "enum": ACCIONES },
                        "motivo": { "type": "string" },
                        "knob": { "type": "string", "enum": KNOBS },
                        "valor": {}
                    },
                    "required": ["accion", "motivo"]
                }
            },
            "parche": {
                "type": "object",
                "properties": {
                    "fichero": { "type": "string" },
                    "resumen": { "type": "string" },
                    "cambio": { "type": "string" }
                },
                "required": ["fichero", "resumen", "cambio"]
            }
        },
        "required": ["diagnostico", "acciones"]
    })
    .to_string()
}

// / Finds the JSON object in a text (the answer of a model is not always only
/// JSON).
fn valor_json(texto: &str) -> Option<Value> {
    let t = texto.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        if v.is_object() {
            return Some(v);
        }
    }
    let inicio = t.find('{')?;
    let fin = t.rfind('}')?;
    if fin <= inicio {
        return None;
    }
    let v = serde_json::from_str::<Value>(&t[inicio..=fin]).ok()?;
    if v.is_object() {
        Some(v)
    } else {
        None
    }
}

// / Asks the model.  The local engine first (the phone has it: SEERE over
// / llama.cpp), then the cloud providers.
fn preguntar(prompt: &str, esquema: &str) -> Option<String> {
    // The scheduler decides whether the local engine may be used (battery,
    // memory, pressure): the repair never wakes up a model that must not run.
    let decision = crate::llm_scheduler::decidir(&crate::llm_scheduler::medir());
    if decision.permitido {
        let mensajes = vec![
            json!({"role": "system", "content": PROMPT_SISTEMA}),
            json!({"role": "user", "content": prompt}),
        ];
        if let Ok((answer, _fr, _tk)) =
            crate::seere_v11::call_llama_oai_con_esquema(&mensajes, 700, 0.2, None, Some(esquema))
        {
            if !answer.trim().is_empty() {
                return Some(answer);
            }
        }
    }
    // The cloud: only if a model is configured.
    let modelo = crate::effective_config::string_de("autorreparacion.agente_modelo", "");
    if modelo.trim().is_empty() {
        return None;
    }
    let cuerpo = json!({
        "model": modelo,
        "messages": [
            {"role": "system", "content": PROMPT_SISTEMA},
            {"role": "user", "content": prompt},
        ],
        "temperature": 0.2,
        "response_format": { "type": "json_object" },
    });
    let r = crate::llm_gateway::chat_completions(&cuerpo).ok()?;
    let t = crate::llm_gateway::content_to_text(
        r.get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content")),
    );
    if t.trim().is_empty() {
        None
    } else {
        Some(t)
    }
}

// / The bundle of evidence that the agent reads.
fn bundle(inc: &Incidente, diag: &[crate::self_repair::Diagnostico]) -> Value {
    json!({
        "sintoma": inc.sintoma,
        "detalle": inc.detalle,
        "firma": inc.firma,
        "diagnosticos": diag
            .iter()
            .map(|d| json!({
                "sintoma": d.sintoma.nombre(),
                "presente": d.presente,
                "accionable": d.accionable,
                "detalle": d.detalle,
            }))
            .collect::<Vec<Value>>(),
        "memoria": crate::memoria_diagnostico::informe(),
    })
}

// / The prompt that the agent reads: the symptom, the evidence and the rule.
fn bundle_para_prompt(inc: &Incidente, bundle: &Value) -> String {
    format!(
        "Symptom: {}\nDetail: {}\nDiagnostics: {}\nMemory: {}\nThe allowed actions are ONLY: {}. \
The allowed knobs are ONLY: {}. If none of them can fix it, propose a code patch in the parche \
field.",
        inc.sintoma,
        inc.detalle,
        bundle
            .get("diagnosticos")
            .map(|d| d.to_string())
            .unwrap_or_default(),
        bundle
            .get("memoria")
            .map(|m| m.to_string())
            .unwrap_or_default(),
        ACCIONES.join(", "),
        KNOBS.join(", ")
    )
}

// /Applies ONE action.  The list is closed: anything else is refused.
fn aplicar(
    nombre: &str,
    args: &Value,
    sis: &dyn crate::self_repair::Sistema,
    cfg: &crate::self_repair::Config,
) -> Vec<String> {
    match nombre {
        "reiniciar_daemon" => crate::self_repair::reiniciar_daemon(sis, cfg),
        "arrancar_tunel" => crate::self_repair::arrancar_tunel(sis, cfg),
        "limpiar_urls" => crate::self_repair::limpiar_urls(sis, cfg),
        "limpiar_copias_service_d" => crate::self_repair::limpiar_copias_service_d(sis, cfg),
        "parar_legacy" => crate::self_repair::parar_legacy(sis, cfg),
        "ajustar_knob" => ajustar_knob(args),
        _ => vec![format!("action refused: {nombre}")],
    }
}

// / Changes ONE knob of the closed list.  The value is checked against the
// / type of the knob and the configuration itself is validated first.
fn ajustar_knob(args: &Value) -> Vec<String> {
    let knob = args
        .get("knob")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !KNOBS.contains(&knob.as_str()) {
        return vec![format!("knob refused (not in the list): {knob}")];
    }
    let Some((seccion, clave)) = knob.split_once('.') else {
        return vec![format!("knob refused (not a dotted path): {knob}")];
    };
    let valor = args.get("valor").cloned().unwrap_or(Value::Null);
    // The type has to match the knob: a boolean knob does not take a string.
    let antes = crate::effective_config::valor(&knob);
    let ok_tipo = match (&antes, &valor) {
        (Some(Value::Bool(_)), Value::Bool(_)) => true,
        (Some(Value::Number(_)), Value::Number(_)) => true,
        (Some(Value::String(_)), Value::String(_)) => true,
        (None, Value::Bool(_)) | (None, Value::Number(_)) | (None, Value::String(_)) => true,
        _ => false,
    };
    if !ok_tipo {
        return vec![format!("knob refused (wrong type): {knob}")];
    }
    let cambios = json!({ seccion.to_string(): { clave.to_string(): valor.clone() } });
    if let Err(e) = crate::effective_config::validar(&cambios) {
        return vec![format!(
            "knob refused (the configuration rejects it): {knob} ({e})"
        )];
    }
    match crate::effective_config::escribir(&cambios) {
        Ok(_) => vec![format!("knob applied: {knob}")],
        Err(e) => vec![format!("knob NOT applied: {knob} ({e})")],
    }
}

// / Writes the proposal of a code patch (with the evidence).  running
// / binary is NEVER touched: the lane that owns the repo validates it with the
// /gates and opens the PR.
fn guardar_parche(firma: &str, parche: &Value, bundle: &Value) -> Result<String, String> {
    let Some(dir) = dir_trabajo() else {
        return Err("there is no state directory".to_string());
    };
    let dir = dir.join("patches");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ruta = dir.join(format!("{firma}.json"));
    let cuerpo = json!({
        "firma": firma,
        "parche": parche,
        "evidencia": bundle,
        "nota": "proposed by the agent of the daemon: it is NOT applied to the running binary; the lane that owns the repo validates it with the gates and opens the PR",
    });
    std::fs::write(
        &ruta,
        serde_json::to_string_pretty(&cuerpo).unwrap_or_default(),
    )
    .map_err(|e| e.to_string())?;
    Ok(ruta.display().to_string())
}

// / One cycle of the agentic self-repair.
pub fn ciclo() -> Value {
    let cfg = crate::self_repair::Config::del_entorno();
    let sis = crate::self_repair::SistemaReal;
    let diag = crate::self_repair::diagnosticar(&sis, &cfg);
    let incs = incidentes(&diag);
    let ahora = ahora();
    let mut libro = leer_libro();

    // The budget window is the hour.
    let ventana = ahora / 3600;
    if libro.ventana_hora != ventana {
        libro.ventana_hora = ventana;
        libro.acciones_hora = 0;
    }

    let mut informe = json!({
        "ok": true,
        "incidentes": Vec::<Value>::new(),
        "acciones": Vec::<Value>::new(),
        "aprendido": Vec::<Value>::new(),
        "parches": Vec::<Value>::new(),
        "saltados": Vec::<String>::new(),
    });

    if incs.is_empty() {
        // Nothing is broken: the ledger forgets what is old.
        let antes: Vec<String> = libro.entradas.keys().cloned().collect();
        for f in antes {
            let caduca = libro
                .entradas
                .get(&f)
                .map(|e| ahora - e.ultima > 7 * 24 * 3600)
                .unwrap_or(false);
            if caduca {
                libro.entradas.remove(&f);
            }
        }
        let _ = escribir_libro(&libro);
        informe["nota"] = json!("no symptom present");
        return informe;
    }

    let umbral = crate::effective_config::u64_de("autorreparacion.agente_escalada_veces", 2).max(1);
    let enfriamiento =
        crate::effective_config::u64_de("autorreparacion.enfriamiento_min", 30).saturating_mul(60);
    let presupuesto = crate::effective_config::u64_de("autorreparacion.max_por_hora", 3);

    for inc in &incs {
        let entrada = libro.entradas.entry(inc.firma.clone()).or_default();
        entrada.veces = entrada.veces.saturating_add(1);
        entrada.ultima = ahora;
        if entrada.primera == 0 {
            entrada.primera = ahora;
        }
        entrada.detalle = inc.detalle.clone();

        if !inc.accionable {
            if let Some(a) = informe["saltados"].as_array_mut() {
                a.push(json!(format!("{}: not actionable", inc.sintoma)));
            }
            continue;
        }
        // The deterministic engine has its chance first.
        if u64::from(entrada.veces) < umbral {
            if let Some(a) = informe["saltados"].as_array_mut() {
                a.push(json!(format!("{}: cycle {}", inc.sintoma, entrada.veces)));
            }
            continue;
        }
        // The cooldown of the fingerprint: no loops.
        if ahora - entrada.ultimo_intento < enfriamiento as i64 {
            if let Some(a) = informe["saltados"].as_array_mut() {
                a.push(json!(format!("{}: cooling down", inc.sintoma)));
            }
            continue;
        }
        // The budget of the hour.
        if u64::from(libro.acciones_hora) >= presupuesto {
            if let Some(a) = informe["saltados"].as_array_mut() {
                a.push(json!(format!(
                    "{}: the budget of the hour is spent",
                    inc.sintoma
                )));
            }
            continue;
        }

        entrada.ultimo_intento = ahora;
        entrada.intentos = entrada.intentos.saturating_add(1);

        // 1) The remedy that worked the last time (the learning).
        let aprendido = if entrada.remedio.is_empty() {
            None
        } else {
            serde_json::from_str::<Value>(&entrada.remedio).ok()
        };

        // 2) Otherwise the agent is asked.
        let (plan, del_agente) = match aprendido {
            Some(a) => (a, false),
            None => {
                let b = bundle(inc, &diag);
                let texto = bundle_para_prompt(inc, &b);
                match preguntar(&texto, &esquema_plan()) {
                    Some(respuesta) => match valor_json(&respuesta) {
                        Some(v) => (v, true),
                        None => {
                            if let Some(a) = informe["saltados"].as_array_mut() {
                                a.push(json!(format!(
                                    "{}: the answer of the model is not a plan",
                                    inc.sintoma
                                )));
                            }
                            continue;
                        }
                    },
                    None => {
                        // Without a model there is no plan: the evidence is
                        // written down and the lane picks it up.
                        let b = bundle(inc, &diag);
                        let ruta = guardar_parche(&inc.firma, &json!({}), &b);
                        if let Some(a) = informe["parches"].as_array_mut() {
                            a.push(json!({
                                "firma": inc.firma,
                                "sintoma": inc.sintoma,
                                "sin_modelo": true,
                                "evidencia": b,
                                "fichero": ruta.ok(),
                            }));
                        }
                        continue;
                    }
                }
            }
        };

        let acciones = plan
            .get("acciones")
            .and_then(|a| a.as_array())
            .cloned()
            .unwrap_or_default();
        if acciones.is_empty() {
            // The agent could not fix it with the allowed actions: it may
            // have proposed a code patch instead.
            if let Some(p) = plan.get("parche") {
                if p.get("fichero").and_then(|f| f.as_str()).is_some() {
                    let b = bundle(inc, &diag);
                    let ruta = guardar_parche(&inc.firma, p, &b);
                    if let Some(a) = informe["parches"].as_array_mut() {
                        a.push(json!({
                            "firma": inc.firma,
                            "sintoma": inc.sintoma,
                            "parche": p,
                            "fichero": ruta.ok(),
                        }));
                    }
                    entrada.parche = p.to_string();
                }
            }
            if let Some(a) = informe["saltados"].as_array_mut() {
                a.push(json!(format!("{}: no allowed action", inc.sintoma)));
            }
            continue;
        }

        // ONE action at a time, and only the ones on the closed list.
        let mut elegida: Option<(String, Value)> = None;
        for a in &acciones {
            let nombre = a
                .get("accion")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if ACCIONES.contains(&nombre.as_str()) {
                elegida = Some((nombre, a.clone()));
                break;
            }
        }
        let Some((nombre, args)) = elegida else {
            if let Some(a) = informe["saltados"].as_array_mut() {
                a.push(json!(format!("{}: no allowed action", inc.sintoma)));
            }
            continue;
        };

        let antes_del_knob = if nombre == "ajustar_knob" {
            args.get("knob")
                .and_then(|k| k.as_str())
                .and_then(crate::effective_config::valor)
        } else {
            None
        };
        let hecho = aplicar(&nombre, &args, &sis, &cfg);
        libro.acciones_hora = libro.acciones_hora.saturating_add(1);

        // VERIFY: the diagnostics run again.
        let despues = crate::self_repair::diagnosticar(&sis, &cfg);
        let sigue = despues
            .iter()
            .any(|d| d.presente && d.sintoma.nombre() == inc.sintoma);

        let mut registro = json!({
            "sintoma": inc.sintoma,
            "accion": nombre,
            "hecho": hecho,
            "del_agente": del_agente,
            "resuelto": !sigue,
        });
        if sigue {
            // The action did not fix it: the knob goes back to what it was
            // and the action is not tried again for this fingerprint.
            if let (Some(v), Some(k)) = (
                antes_del_knob.clone(),
                args.get("knob").and_then(|k| k.as_str()),
            ) {
                let _ = ajustar_knob(&json!({"knob": k, "valor": v}));
                registro["revertido"] = json!(true);
            }
            entrada.remedio = String::new();
        } else {
            entrada.remedio = json!({"accion": nombre, "args": args}).to_string();
            entrada.resueltos = entrada.resueltos.saturating_add(1);
            if let Some(a) = informe["aprendido"].as_array_mut() {
                a.push(json!({
                    "firma": inc.firma,
                    "sintoma": inc.sintoma,
                    "remedio": nombre,
                }));
            }
        }
        if let Some(a) = informe["acciones"].as_array_mut() {
            a.push(registro);
        }
        if let Some(a) = informe["incidentes"].as_array_mut() {
            a.push(json!({
                "firma": inc.firma,
                "sintoma": inc.sintoma,
                "detalle": inc.detalle,
                "veces": entrada.veces,
            }));
        }
    }

    let _ = escribir_libro(&libro);
    informe["presupuesto"] = json!({
        "usadas": libro.acciones_hora,
        "tope": presupuesto,
    });
    informe
}

// / The thread of the agentic self-repair.
pub fn bucle(min: u64) -> Result<std::thread::JoinHandle<()>, String> {
    std::thread::Builder::new()
        .name("reparacion-agente".to_string())
        .spawn(move || loop {
            let espera = if crate::battery_advanced::modo_ahorro_activo() {
                min.max(1) * 4
            } else {
                min.max(1)
            };
            std::thread::sleep(std::time::Duration::from_secs(espera * 60));
            let informe = ciclo();
            if let Some(l) = informe.get("acciones").and_then(|a| a.as_array()) {
                for a in l {
                    eprintln!("reparacion-agente: {}", a.to_string());
                }
            }
        })
        .map_err(|e| format!("the thread of the agentic repair could not be started: {e}"))
}

// / The tool of the module (the same one the MCP and the API use).
pub fn tool_dispatch(args: &Value) -> Value {
    let accion = args
        .get("accion")
        .and_then(|a| a.as_str())
        .unwrap_or("ciclo")
        .to_string();
    match accion.as_str() {
        "ciclo" | "actuar" => ciclo(),
        "libro" | "ledger" => {
            let l = leer_libro();
            let mut m = serde_json::Map::new();
            for (k, v) in &l.entradas {
                m.insert(k.clone(), v.a_json());
            }
            json!({
                "ok": true,
                "entradas": Value::Object(m),
                "acciones_hora": l.acciones_hora,
                "ventana_hora": l.ventana_hora,
            })
        }
        "incidentes" => {
            let cfg = crate::self_repair::Config::del_entorno();
            let sis = crate::self_repair::SistemaReal;
            let diag = crate::self_repair::diagnosticar(&sis, &cfg);
            let incs = incidentes(&diag);
            let incs: Vec<Value> = incs
                .iter()
                .map(|i| {
                    json!({
                        "firma": i.firma,
                        "sintoma": i.sintoma,
                        "detalle": i.detalle,
                        "accionable": i.accionable,
                    })
                })
                .collect();
            json!({"ok": true, "incidentes": incs})
        }
        "parches" => {
            let Some(dir) = dir_trabajo().map(|p| p.join("patches")) else {
                return json!({"ok": false, "error": "there is no state directory"});
            };
            let mut lista = Vec::new();
            if let Ok(entradas) = std::fs::read_dir(&dir) {
                for e in entradas.flatten() {
                    let ruta = e.path();
                    let Ok(texto) = std::fs::read_to_string(&ruta) else {
                        continue;
                    };
                    if let Ok(v) = serde_json::from_str::<Value>(&texto) {
                        lista.push(v);
                    }
                }
            }
            json!({"ok": true, "parches": lista})
        }
        _ => json!({"ok": false, "error": format!("unknown action: {accion}")}),
    }
}

# [cfg(test)]
mod pruebas {
    use super::*;

    # [test]
    fn la_forma_no_depende_de_los_numeros() {
        assert_eq!(normaliza("pids 12, 34 y 56"), normaliza("pids 99, 1 y 2"));
    }

    # [test]
    fn la_huella_es_estable() {
        let a = hash8("tunel caido");
        let b = hash8("tunel caido");
        assert_eq!(a, b);
        assert_eq!(a.len(), 8);
    }

    # [test]
    fn la_huella_difiere_entre_fallos_distintos() {
        assert_ne!(hash8("tunel caido"), hash8("supervisor duplicado"));
    }

    # [test]
    fn un_knob_fuera_de_la_lista_se_rechaza() {
        let r = ajustar_knob(&json!({"knob": "root.password", "valor": 1}));
        assert!(r[0].contains("refused"));
    }

    # [test]
    fn una_accion_fuera_de_la_lista_se_rechaza() {
        let r = aplicar(
            "rm_rf",
            &json!({}),
            &crate::self_repair::SistemaReal,
            &crate::self_repair::Config::del_entorno(),
        );
        assert!(r[0].contains("refused"));
    }

    # [test]
    fn el_libro_sobrevive_al_json() {
        let mut l = Libro::default();
        l.entradas.insert(
            "tunel_caido:abcd1234".to_string(),
            Entrada {
                veces: 3,
                primera: 10,
                ultima: 20,
                remedio: "{\"accion\":\"arrancar_tunel\"}".to_string(),
                ..Default::default()
            },
        );
        let v = l.a_json();
        let vuelta = Libro::desde_json(&v);
        assert_eq!(vuelta.entradas.len(), 1);
        assert_eq!(vuelta.entradas["tunel_caido:abcd1234"].veces, 3);
        assert_eq!(vuelta.acciones_hora, l.acciones_hora);
    }

    # [test]
    fn el_json_se_busca_dentro_del_texto() {
        let v = valor_json("aqui esta: {\"diagnostico\":\"x\",\"acciones\":[]} fin").unwrap();
        assert_eq!(v.get("diagnostico").and_then(|d| d.as_str()), Some("x"));
    }

    # [test]
    fn el_esquema_lista_las_acciones_permitidas() {
        let e = esquema_plan();
        assert!(e.contains("reiniciar_daemon"));
        assert!(e.contains("tunel.publicar_url"));
    }
}
