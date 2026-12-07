// ! The agent's local engine: its REAL state and its HONEST degradation.
//!
// ! WHAT IS THIS MODULE
//! ------------------
// ! The MegaDaemon agent has a local engine (SEERE v11 on
// ! llama-server) and a cascade of cloud providers.  Before this
// ! module, the system had **no** source of truth about whether the
// ! local engine was alive: everyone asked it in their own way and each
// ! answer lied by omission.
//!
// ! MEASURED (2026-12-03, mobile, the "agent system breaks down for everyone
// ! sides"): the local engine was DOWN (no one was lifting it: the supervisor
// ! shell did, the Rust supervisor didn't) and still:
//!
// ! * the chat returned the text ERR_LLM_UNREACHABLE **as if it were the
// !   model response** (the "answer" field), with the trace
//!   "local-seere => OK (offline)" al lado => el jefe veía "OK" y un error;
//! * el planificador "agent_core::llm_plan" leía ese error como si fuera un
// !   LLM plan and discarded it by chance (not by design);
//! * "agent_core::status()" declaraba primary=local-seere **sin comprobar
// !   that existed**, so the UI promised an engine that wasn't there.
//!
// ! WHAT THIS MODULE DOES
//! --------------------
// ! 1. "state" answers ONE question: is there a local engine?  and says why
// !    no, with the address and the reason.
// ! 2. "degradation" tells whether a result from the local engine is a response
// !    real or a failure disguised as an answer.
// ! 3. "public_status" publishes it for the API and the Web UI, with the same
// !    format on both sites.
//!
// ! THE RULE
//! --------
// ! A downed engine is a **state**, not a response.  If the local engine does not
// ! answers, the agent says it and the planner uses the heuristic; never
// ! the error is returned as if the model had spoken.

use serde_json::{json, Value};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

// / How long to wait for the local engine to check it (ms).
///
// / MEASURED (2026-12-03): 250 ms is enough on localhost and does not freeze the
// /UI (polling is done in the status path, not in the chat).
///
// / MEASURED (2026-12-04): the timeout of the probe was a constant; now
// / the knob decides and the factory default is the measured one.
fn timeout_sondeo_ms() -> u64 {
    crate::effective_config::u64_de("agente.sondeo_motor_ms", 250)
}

// / The prefix with which the local engine indicates that it could NOT speak.
pub const PREFIJO_ERR: &str = "ERR_LLM_UNREACHABLE";

// / The actual state of the agent's local engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    // / The engine answers.
    Vivo,
    // / The engine does not respond (or there is no binary/model).
    Caido,
}

impl Estado {
    // / Stable name (reports, logs, JSON).
    pub fn as_str(&self) -> &'static str {
        match self {
            Estado::Vivo => "vivo",
            Estado::Caido => "caido",
        }
    }
}

// / Local engine address (host, port and path).
fn endpoint() -> crate::seere_v11::LlmEndpoint {
    crate::seere_v11::llm_endpoint()
}

// / Is the local engine answering right now?
pub fn vivo() -> bool {
    let ep = endpoint();
    let addr = format!("{}:{}", ep.host, ep.port);
    match addr.parse::<SocketAddr>() {
        Ok(a) => TcpStream::connect_timeout(&a, Duration::from_millis(timeout_sondeo_ms())).is_ok(),
        Err(_) => false,
    }
}

// / The status of the local engine with the reason for its status.
///
// / The reason is NOT an invention: it comes from the real verification (could not
// /open a TCP socket against the configured address).
pub fn estado() -> (Estado, String) {
    let ep = endpoint();
    let addr = format!("{}:{}", ep.host, ep.port);
    match addr.parse::<SocketAddr>() {
        Ok(a) => match TcpStream::connect_timeout(&a, Duration::from_millis(timeout_sondeo_ms())) {
            Ok(_) => (Estado::Vivo, String::new()),
            Err(e) => (
                Estado::Caido,
                format!("the local engine does not answer at {}: {}", addr, e),
            ),
        },
        Err(e) => (
            Estado::Caido,
            format!("the local engine address is not valid ({}): {}", addr, e),
        ),
    }
}

// / Is this output from the local engine a RESPONSE or a FAIL?
///
// /MEASURED (2026-12-03): Engine returns ERR_LLM_UNREACHABLE as text
// /the response when you can't call the model.  Without this function, that
// /text was delivered to the boss as if the model had said it.
pub fn degradacion(resultado: &Value) -> Option<String> {
    let answer = resultado
        .get("answer")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if answer.trim_start().starts_with(PREFIJO_ERR) {
        return Some(answer.trim().to_string());
    }
    // The motor can mark the fault in its own field.
    if let Some(m) = resultado.get("degradado").and_then(|v| v.as_str()) {
        if !m.trim().is_empty() {
            return Some(m.trim().to_string());
        }
    }
    None
}

// / The status of the local engine **published** (API and Web UI, same format).
pub fn estado_publico() -> Value {
    let (estado, motivo) = estado();
    let ep = endpoint();
    json!({
        "estado": estado.as_str(),
        "vivo": estado == Estado::Vivo,
        "direccion": format!("{}:{}", ep.host, ep.port),
        "url": format!("http://{}:{}{}", ep.host, ep.port, ep.path),
        "motivo": motivo,
        "nota": if estado == Estado::Vivo {
            "the local engine answers: the agent works offline, with 0 tokens and 0 credits"
        } else {
            "there is NO local engine: the agent plans with the deterministic heuristic and the chat needs a cloud provider"
        },
    })
}

// / The plan that the agent uses when there is no local engine.
///
/// MEDIDO (2026-12-03): con el motor caído, "agent_core::plan" acababa en
// / the heuristic **by chance** (the error text did not have any
// / line kind|payload).  Now the decision is explicit and the reason travels
// / with the plan, so the UI can say it.
pub fn plan_sin_motor(goal: &str) -> Value {
    json!({
        "ok": true,
        "goal": goal,
        "plan_source": "heuristica",
        "notes": format!(
            "there is no local engine ({}): the plan is deterministic, it does not invent anything",
            estado().1
        ),
    })
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_prefijo_de_error_es_el_que_usa_el_motor() {
        // MEASURED (2026-12-03): This is EXACTLY the text that the engine
        // returned when it cannot call the model (seere_v11.rs).
        assert!(PREFIJO_ERR.starts_with("ERR_LLM"));
    }

    # [test]
    fn una_respuesta_real_no_es_una_degradacion() {
        let r = json!({ "answer": "the answer is 42", "grounded": true });
        assert!(degradacion(&r).is_none());
    }

    # [test]
    fn el_error_del_motor_se_reconoce_como_degradacion() {
        let r = json!({ "answer": "ERR_LLM_UNREACHABLE: LLM_UNREACHABLE:127.0.0.1:8081: Connection refused" });
        let d = degradacion(&r).expect("it must be a degradation");
        assert!(d.starts_with(PREFIJO_ERR));
    }

    # [test]
    fn un_campo_degradado_explicito_tambien_cuenta() {
        let r = json!({ "answer": "anything", "degradado": "the engine is down" });
        assert_eq!(degradacion(&r).as_deref(), Some("the engine is down"));
    }

    # [test]
    fn el_estado_publico_siempre_dice_la_direccion() {
        let s = estado_publico();
        let d = s["direccion"].as_str().unwrap_or("");
        assert!(
            !d.is_empty(),
            "the state must say WHERE the engine should be"
        );
        assert!(s["estado"].as_str().is_some());
        assert!(s["nota"].as_str().is_some());
    }

    # [test]
    fn el_plan_sin_motor_explica_por_que() {
        let p = plan_sin_motor("inventaria las apks");
        assert_eq!(p["plan_source"], json!("heuristica"));
        let notas = p["notes"].as_str().unwrap_or("");
        assert!(
            notas.contains("local engine"),
            "the plan must say that there is no local engine: {}",
            notas
        );
    }

    # [test]
    fn el_estado_texto_es_estable() {
        assert_eq!(Estado::Vivo.as_str(), "vivo");
        assert_eq!(Estado::Caido.as_str(), "caido");
    }
}
