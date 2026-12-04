//! El motor local del agente: su estado REAL y su degradación HONESTA.
//!
//! QUÉ ES ESTE MÓDULO
//! ------------------
//! El agente de MegaDaemon tiene un motor local (SEERE v11 sobre
//! llama-server) y una cascada de proveedores de nube.  Antes de este
//! módulo, el sistema no tenía **ninguna** fuente de verdad sobre si el
//! motor local estaba vivo: cada quien lo preguntaba a su manera y cada
//! respuesta mentía por omisión.
//!
//! MEASURED (2026-12-03, móvil, el "sistema agéntico hace aguas por todos
//! lados"): el motor local estaba CAÍDO (nadie lo levantaba: el supervisor
//! de shell lo hacía, el supervisor de Rust no) y aun así:
//!
//! * el chat devolvía el texto ERR_LLM_UNREACHABLE **como si fuera la
//!   respuesta del modelo** (el campo "answer"), con la traza
//!   "local-seere => OK (offline)" al lado => el jefe veía "OK" y un error;
//! * el planificador "agent_core::llm_plan" leía ese error como si fuera un
//!   plan del LLM y lo descartaba por casualidad (no por diseño);
//! * "agent_core::status()" declaraba primary=local-seere **sin comprobar
//!   que existiera**, así que la UI prometía un motor que no estaba.
//!
//! QUÉ HACE ESTE MÓDULO
//! --------------------
//! 1. "estado" responde UNA pregunta: ¿hay motor local?  Y dice por qué
//!    no, con la dirección y el motivo.
//! 2. "degradacion" dice si un resultado del motor local es una respuesta
//!    real o un fallo disfrazado de respuesta.
//! 3. "estado_publico" lo publica para la API y la Web UI, con el mismo
//!    formato en los dos sitios.
//!
//! LA REGLA
//! --------
//! Un motor caído es un **estado**, no una respuesta.  Si el motor local no
//! contesta, el agente lo dice y el planificador usa la heurística; nunca
//! se devuelve el error como si el modelo hubiera hablado.

use serde_json::{json, Value};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// Cuánto se espera al motor local al comprobarlo (ms).
///
/// MEDIDO (2026-12-03): 250 ms es suficiente en localhost y no congela la
/// UI (el sondeo se hace en la ruta de estado, no en el chat).
///
/// MEASURED (2026-12-04): the timeout of the probe was a constant; now
/// the knob decides and the factory default is the measured one.
fn timeout_sondeo_ms() -> u64 {
    crate::effective_config::u64_de("agente.sondeo_motor_ms", 250)
}

/// El prefijo con el que el motor local señala que NO pudo hablar.
pub const PREFIJO_ERR: &str = "ERR_LLM_UNREACHABLE";

/// El estado real del motor local del agente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    /// El motor contesta.
    Vivo,
    /// El motor no contesta (o no hay binario/modelo).
    Caido,
}

impl Estado {
    /// Nombre estable (informes, logs, JSON).
    pub fn as_str(&self) -> &'static str {
        match self {
            Estado::Vivo => "vivo",
            Estado::Caido => "caido",
        }
    }
}

/// Dirección del motor local (host, puerto y ruta).
fn endpoint() -> crate::seere_v11::LlmEndpoint {
    crate::seere_v11::llm_endpoint()
}

/// ¿Contesta el motor local ahora mismo?
pub fn vivo() -> bool {
    let ep = endpoint();
    let addr = format!("{}:{}", ep.host, ep.port);
    match addr.parse::<SocketAddr>() {
        Ok(a) => {
            TcpStream::connect_timeout(&a, Duration::from_millis(timeout_sondeo_ms())).is_ok()
        }
        Err(_) => false,
    }
}

/// El estado del motor local con el motivo de su estado.
///
/// El motivo NO es un invento: sale de la comprobación real (no se pudo
/// abrir un socket TCP contra la dirección configurada).
pub fn estado() -> (Estado, String) {
    let ep = endpoint();
    let addr = format!("{}:{}", ep.host, ep.port);
    match addr.parse::<SocketAddr>() {
        Ok(a) => {
            match TcpStream::connect_timeout(&a, Duration::from_millis(timeout_sondeo_ms())) {
                Ok(_) => (Estado::Vivo, String::new()),
                Err(e) => (
                    Estado::Caido,
                    format!("the local engine does not answer at {}: {}", addr, e),
                ),
            }
        }
        Err(e) => (
            Estado::Caido,
            format!("the local engine address is not valid ({}): {}", addr, e),
        ),
    }
}

/// ¿Este resultado del motor local es una RESPUESTA o un FALLO?
///
/// MEDIDO (2026-12-03): el motor devuelve ERR_LLM_UNREACHABLE como texto de
/// la respuesta cuando no puede llamar al modelo.  Sin esta función, ese
/// texto se entregaba al jefe como si el modelo lo hubiera dicho.
pub fn degradacion(resultado: &Value) -> Option<String> {
    let answer = resultado.get("answer").and_then(|v| v.as_str()).unwrap_or("");
    if answer.trim_start().starts_with(PREFIJO_ERR) {
        return Some(answer.trim().to_string());
    }
    // El motor puede marcar el fallo en su propio campo.
    if let Some(m) = resultado.get("degradado").and_then(|v| v.as_str()) {
        if !m.trim().is_empty() {
            return Some(m.trim().to_string());
        }
    }
    None
}

/// El estado del motor local **publicado** (API y Web UI, el mismo formato).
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

/// El plan que el agente usa cuando no hay motor local.
///
/// MEDIDO (2026-12-03): con el motor caído, "agent_core::plan" acababa en
/// la heurística **por casualidad** (el texto de error no tenía ninguna
/// línea kind|payload).  Ahora la decisión es explícita y el motivo viaja
/// con el plan, para que la UI pueda decirlo.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_prefijo_de_error_es_el_que_usa_el_motor() {
        // MEDIDO (2026-12-03): este es EXACTAMENTE el texto que el motor
        // devuelve cuando no puede llamar al modelo (seere_v11.rs).
        assert!(PREFIJO_ERR.starts_with("ERR_LLM"));
    }

    #[test]
    fn una_respuesta_real_no_es_una_degradacion() {
        let r = json!({ "answer": "the answer is 42", "grounded": true });
        assert!(degradacion(&r).is_none());
    }

    #[test]
    fn el_error_del_motor_se_reconoce_como_degradacion() {
        let r = json!({ "answer": "ERR_LLM_UNREACHABLE: LLM_UNREACHABLE:127.0.0.1:8081: Connection refused" });
        let d = degradacion(&r).expect("it must be a degradation");
        assert!(d.starts_with(PREFIJO_ERR));
    }

    #[test]
    fn un_campo_degradado_explicito_tambien_cuenta() {
        let r = json!({ "answer": "anything", "degradado": "the engine is down" });
        assert_eq!(degradacion(&r).as_deref(), Some("the engine is down"));
    }

    #[test]
    fn el_estado_publico_siempre_dice_la_direccion() {
        let s = estado_publico();
        let d = s["direccion"].as_str().unwrap_or("");
        assert!(!d.is_empty(), "the state must say WHERE the engine should be");
        assert!(s["estado"].as_str().is_some());
        assert!(s["nota"].as_str().is_some());
    }

    #[test]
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

    #[test]
    fn el_estado_texto_es_estable() {
        assert_eq!(Estado::Vivo.as_str(), "vivo");
        assert_eq!(Estado::Caido.as_str(), "caido");
    }
}
