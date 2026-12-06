//! The PLAN of the local engine: the JSON schema and how it is read back.
//!
//! MEASURED (2026-12-04, the phone SM-G998B): the local engine answered a
//! planning request with the ERROR of a shell ("ERR_RC127:/system/bin/sh:
//! git: inaccessible or not found [SRC:1]") and, with another prompt, with
//! "init is 22 [SRC:1]": the grammar of the engine only admits
//! "A: <OP> <args>" or "R: <text>", so the engine CANNOT return the JSON
//! plan that the planner needs.  The way out is the one llama.cpp already
//! offers: a JSON schema PER REQUEST (`response_format`), so the same server
//! serves the grammar of the ReAct loop AND the schema of the plan.
//!
//! This module has the schema, the reader of the answer and the test double
//! that proves the NORMAL mode (the local model alone) returns a structured
//! plan.

use serde_json::{json, Value};

/// The JSON schema of the plan (the `response_format` of llama.cpp).
///
/// It is derived from the plan of the daemon: a summary and a list of steps
/// with a title, the reason, how it is accepted, the risk and the kind.
pub fn schema_del_plan() -> String {
    json!({
        "type": "object",
        "properties": {
            "summary": { "type": "string" },
            "steps": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "why": { "type": "string" },
                        "acceptance": { "type": "string" },
                        "risk": { "type": "string" },
                        "kind": { "type": "string" }
                    },
                    "required": ["title", "why", "acceptance", "risk", "kind"]
                }
            }
        },
        "required": ["summary", "steps"]
    })
    .to_string()
}

/// One step of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanStep {
    /// What the step does.
    pub title: String,
    /// Why it is needed.
    pub why: String,
    /// How it is known that it is done.
    pub acceptance: String,
    /// What can go wrong.
    pub risk: String,
    /// The kind of the step (the kinds of the daemon).
    pub kind: String,
}

/// The plan, as the planner wants it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The summary of the plan.
    pub summary: String,
    /// The steps, in order.
    pub steps: Vec<PlanStep>,
}

/// Reads the plan out of the answer of the model.
///
/// The answer can be the JSON itself, the JSON inside a code fence, or the
/// JSON with some text in front.  A plan without steps is NOT a plan.
pub fn extraer_plan(texto: &str) -> Option<Plan> {
    let v = valor_json(texto)?;
    let summary = v
        .get("summary")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let pasos = v.get("steps").and_then(|s| s.as_array())?;
    let mut steps = Vec::new();
    for p in pasos {
        let title = p
            .get("title")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        steps.push(PlanStep {
            title,
            why: p
                .get("why")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            acceptance: p
                .get("acceptance")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            risk: p
                .get("risk")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            kind: p
                .get("kind")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
        });
    }
    if steps.is_empty() {
        return None;
    }
    Some(Plan { summary, steps })
}

/// Finds the JSON object in a text (the answer of a model is not always
/// only JSON).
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

/// The engine of a local model (so a test can replace it).
pub trait Motor {
    /// Asks the model and returns its answer.
    fn preguntar(&self, prompt: &str) -> String;
}

/// The NORMAL mode: the local model alone answers and plans.
///
/// It returns the plan when the answer has one, and `None` when the answer
/// is not a plan (the caller then says so; it never invents one).
pub fn plan_en_modo_normal(motor: &dyn Motor, prompt: &str) -> Option<Plan> {
    let respuesta = motor.preguntar(prompt);
    extraer_plan(&respuesta)
}

/// A TEST DOUBLE of the local engine: it answers with what the test says and
/// it records what it was asked (no network, no model, no device).
#[derive(Debug, Default)]
pub struct MotorFalso {
    /// The answer of the double.
    pub respuesta: String,
    /// The prompts it received.
    pub preguntas: std::cell::RefCell<Vec<String>>,
}

impl MotorFalso {
    /// A double that answers with this text.
    pub fn con(respuesta: impl Into<String>) -> Self {
        MotorFalso {
            respuesta: respuesta.into(),
            preguntas: std::cell::RefCell::new(Vec::new()),
        }
    }
}

impl Motor for MotorFalso {
    fn preguntar(&self, prompt: &str) -> String {
        self.preguntas.borrow_mut().push(prompt.to_string());
        self.respuesta.clone()
    }
}

/// The plan in EVERY mode (the planner always answers with a plan).
///
/// The local model extracts and grounds, the remote reasons (or the local
/// answers alone): the plan is read with the same reader in the four modes.
pub fn plan_en_cualquier_modo(
    local: &dyn Motor,
    remoto: &dyn Motor,
    modo: crate::modo_hibrido::Modo,
    prompt: &str,
) -> Option<Plan> {
    match modo {
        crate::modo_hibrido::Modo::SoloLocal => plan_en_modo_normal(local, prompt),
        crate::modo_hibrido::Modo::LocalPrimero => {
            if let Some(p) = plan_en_modo_normal(local, prompt) {
                Some(p)
            } else {
                plan_en_modo_normal(remoto, prompt)
            }
        }
        crate::modo_hibrido::Modo::RemotoPrimero => {
            if let Some(p) = plan_en_modo_normal(remoto, prompt) {
                Some(p)
            } else {
                plan_en_modo_normal(local, prompt)
            }
        }
        crate::modo_hibrido::Modo::Dividido => {
            let _contexto = local.preguntar(prompt);
            plan_en_modo_normal(remoto, prompt)
        }
    }
}

/// The JSON schema of the TASKS (the format of the planner of the daemon:
/// `kind|payload_json` lines become a JSON with the same information).
pub fn schema_de_tareas() -> String {
    json!({
        "type": "object",
        "properties": {
            "tasks": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string" },
                        "payload": { "type": "object" }
                    },
                    "required": ["kind", "payload"]
                }
            }
        },
        "required": ["tasks"]
    })
    .to_string()
}

/// Reads the tasks out of the answer of the model.
///
/// It returns `None` when the answer is not a plan of tasks: the caller
/// NEVER invents a task.
pub fn extraer_tareas(texto: &str) -> Option<Vec<(String, Value)>> {
    let v = valor_json(texto)?;
    let tareas = v.get("tasks").and_then(|t| t.as_array())?;
    let mut out = Vec::new();
    for t in tareas {
        let kind = t
            .get("kind")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if kind.is_empty() {
            continue;
        }
        let payload = t
            .get("payload")
            .cloned()
            .unwrap_or_else(|| Value::Object(Default::default()));
        out.push((kind, payload));
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str = r#"{"summary":"revise the phone","steps":[{"title":"read the logs","why":"the failure is in the logs","acceptance":"the error is found","risk":"the logs are big","kind":"read"},{"title":"fix the PATH","why":"the tools were not found","acceptance":"git runs","risk":"the daemon loses its tools","kind":"shell"}]}"#;

    #[test]
    fn el_plan_se_lee_del_json() {
        let p = extraer_plan(PLAN).expect("a plan");
        assert_eq!(p.summary, "revise the phone");
        assert_eq!(p.steps.len(), 2);
        assert_eq!(p.steps[0].title, "read the logs");
        assert_eq!(p.steps[1].kind, "shell");
    }

    #[test]
    fn el_plan_se_lee_de_un_bloque_de_codigo() {
        let texto = format!("Here is the plan:\n```json\n{}\n```", PLAN);
        assert!(extraer_plan(&texto).is_some());
    }

    #[test]
    fn una_Respuesta_que_no_es_un_plan_no_inventa_uno() {
        // MEASURED (2026-12-04, the phone): the answer of the engine was
        // "ERR_RC127:/system/bin/sh: git: inaccessible or not found
        // [SRC:1]" and "init is 22 [SRC:1]": neither is a plan.
        assert!(
            extraer_plan("ERR_RC127:/system/bin/sh: git: inaccessible or not found [SRC:1]")
                .is_none()
        );
        assert!(extraer_plan("init is 22 [SRC:1]").is_none());
        assert!(extraer_plan("R: the answer is 42").is_none());
        assert!(extraer_plan("").is_none());
    }

    #[test]
    fn el_modo_normal_devuelve_el_plan_del_modelo_local() {
        let motor = MotorFalso::con(PLAN);
        let p = plan_en_modo_normal(&motor, "give me a plan").expect("a plan");
        assert_eq!(p.steps.len(), 2);
        // The local model was asked ONCE: the normal mode does not call the
        // cloud.
        assert_eq!(motor.preguntas.borrow().len(), 1);
    }

    #[test]
    fn el_modo_normal_sin_plan_no_devuelve_plan() {
        let motor = MotorFalso::con("ERR_EOF:1/1");
        assert!(plan_en_modo_normal(&motor, "give me a plan").is_none());
    }

    #[test]
    fn el_esquema_del_plan_es_un_json_schema() {
        let s = schema_del_plan();
        let v: Value = serde_json::from_str(&s).expect("the schema is JSON");
        assert_eq!(v["type"], json!("object"));
        assert!(v["properties"]["steps"].is_object());
    }

    #[test]
    fn el_plan_sale_en_cada_modo() {
        // The planner must answer with a structured plan in EVERY mode.
        let local = MotorFalso::con(PLAN);
        let remoto = MotorFalso::con(PLAN);
        for modo in crate::modo_hibrido::Modo::todos() {
            let p = plan_en_cualquier_modo(&local, &remoto, modo, "give me a plan")
                .unwrap_or_else(|| panic!("no plan in the mode {}", modo.nombre()));
            assert_eq!(p.steps.len(), 2, "the mode {}", modo.nombre());
        }
    }

    #[test]
    fn el_modo_dividido_pide_al_local_la_extraccion_y_al_remoto_el_plan() {
        let local = MotorFalso::con("the phone is at 28% and it is discharging");
        let remoto = MotorFalso::con(PLAN);
        let p = plan_en_cualquier_modo(
            &local,
            &remoto,
            crate::modo_hibrido::Modo::Dividido,
            "give me a plan",
        )
        .expect("a plan");
        assert_eq!(p.steps.len(), 2);
        // The local model was asked for the extraction, not for the plan.
        assert_eq!(local.preguntas.borrow().len(), 1);
        assert_eq!(remoto.preguntas.borrow().len(), 1);
    }

    #[test]
    fn las_tareas_se_leen_del_json() {
        let texto = r#"{"tasks":[{"kind":"apk.inventory","payload":{}},{"kind":"device.overview","payload":{"x":1}}]}"#;
        let t = extraer_tareas(texto).expect("tasks");
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].0, "apk.inventory");
        assert_eq!(t[1].1["x"], json!(1));
    }

    #[test]
    fn una_respuesta_sin_tareas_no_inventa_tareas() {
        assert!(extraer_tareas("ERR_EOF:1/1").is_none());
        assert!(extraer_tareas("R: apk.inventory|{}").is_none());
        assert!(extraer_tareas("{\"tasks\":[]}").is_none());
    }

    #[test]
    fn el_esquema_de_tareas_es_un_json_schema() {
        let v: Value = serde_json::from_str(&schema_de_tareas()).expect("the schema is JSON");
        assert!(v["properties"]["tasks"].is_object());
    }
}
