//! The DEGRADATION of the local engine (pure, with no dependencies).
//!
//! WHAT THIS MODULE IS
//! ------------------
//! The local engine (llama-server + the ReAct loop of SEERE) returns a JSON
//! with its answer.  That JSON can be a real answer OR a failure dressed up
//! as an answer.  This module says which one it is, WITHOUT touching the
//! network and WITHOUT any dependency: it is a pure function over the data
//! that the engine returns, so it can be tested on a laptop, in the CI and
//! on the phone.
//!
//! MEASURED (2026-12-04, the phone SM-G998B): the engine answered a
//! planning request with the ERROR of a shell:
//!
//!     ERR_RC127:/system/bin/sh: git: inaccessible or not found [SRC:1]
//!
//! The model asked for a command, the shell could not find the binary and
//! the engine handed the text of the failure to the user as if the model
//! had said it (the trace said "local-seere => OK (offline)" next to it).
//! With another prompt the answer was "ERR_EOF:1/1" (the error of the
//! CHUNK_READ tool).
//!
//! THE RULE: a failure is a STATE, never an answer.

/// The prefix of the answer when the engine could not reach the model.
pub const PREFIJO_ERR: &str = "ERR_LLM_UNREACHABLE";

/// The prefix of the answer when the engine could not produce one.
pub const PREFIJO_SIN_RESPUESTA: &str = "NO_VERIFIED_DATA";

/// What the engine says about its own answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diagnostico {
    /// The text of the answer.
    pub answer: String,
    /// Whether the engine could verify the answer (`None` = it did not say).
    pub grounded: Option<bool>,
    /// Whether the answer is a tool output and not an answer.
    pub answer_is_observation: bool,
    /// The reason the engine gives when it could not answer.
    pub degradado: Option<String>,
}

/// Why the result of the local engine is NOT an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Motivo {
    /// The engine could not reach the model at all.
    MotorInaccesible(String),
    /// The answer is the ERROR of a tool.
    ErrorDeHerramienta(String),
    /// The engine could not produce a verified answer.
    SinVerificar(String),
}

impl Motivo {
    /// The reason, in one line (what the user reads).
    pub fn mensaje(&self) -> String {
        match self {
            Motivo::MotorInaccesible(m) => m.clone(),
            Motivo::ErrorDeHerramienta(m) => {
                format!("the engine answered with the error of a tool: {}", m)
            }
            Motivo::SinVerificar(m) => m.clone(),
        }
    }
}

/// Classifies the result of the local engine.
///
/// Returns `None` when the result IS an answer of the model.
pub fn clasificar(d: &Diagnostico) -> Option<Motivo> {
    // 1) The engine says what went wrong (the most precise source).
    if let Some(m) = d.degradado.as_ref() {
        if !m.trim().is_empty() {
            return Some(Motivo::SinVerificar(m.trim().to_string()));
        }
    }
    let answer = d.answer.as_str();
    let trimmed = answer.trim_start();
    // 2) The engine could not reach the model at all.
    if trimmed.starts_with(PREFIJO_ERR) {
        return Some(Motivo::MotorInaccesible(answer.trim().to_string()));
    }
    // 3) The answer is the ERROR of a tool (MEASURED 2026-12-04).
    if trimmed.starts_with("ERR_") || trimmed.starts_with("ERR:") {
        return Some(Motivo::ErrorDeHerramienta(answer.trim().to_string()));
    }
    // 4) The engine says it could not produce a verified answer.
    if trimmed.starts_with(PREFIJO_SIN_RESPUESTA) {
        return Some(Motivo::SinVerificar(
            "the engine did not produce a verified answer".to_string(),
        ));
    }
    // 5) The engine says the answer is a tool output, not an answer.
    if d.answer_is_observation {
        return Some(Motivo::SinVerificar(
            "the engine returned a tool output instead of an answer".to_string(),
        ));
    }
    // 6) There is no answer at all.
    if answer.trim().is_empty() {
        return Some(Motivo::SinVerificar(
            "the engine returned an empty answer".to_string(),
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_error_de_una_herramienta_no_es_una_respuesta() {
        // MEASURED (2026-12-04, the phone SM-G998B): this is EXACTLY the
        // text that the engine delivered as the answer of the model.
        let d = Diagnostico {
            answer: "ERR_RC127:/system/bin/sh: git: inaccessible or not found [SRC:1]".to_string(),
            ..Default::default()
        };
        let m = clasificar(&d).expect("the error of a tool is not an answer");
        assert!(matches!(m, Motivo::ErrorDeHerramienta(_)));
        assert!(m.mensaje().contains("error of a tool"), "{}", m.mensaje());
    }

    #[test]
    fn el_error_de_una_lectura_tampoco_es_una_respuesta() {
        // MEASURED (2026-12-04, the phone): the answer was "ERR_EOF:1/1".
        let d = Diagnostico {
            answer: "ERR_EOF:1/1".to_string(),
            ..Default::default()
        };
        assert!(clasificar(&d).is_some());
    }

    #[test]
    fn el_motor_inaccesible_se_reconoce() {
        let d = Diagnostico {
            answer: "ERR_LLM_UNREACHABLE: connection refused".to_string(),
            ..Default::default()
        };
        assert!(matches!(clasificar(&d), Some(Motivo::MotorInaccesible(_))));
    }

    #[test]
    fn el_motor_que_dice_que_no_respondio_esta_degradado() {
        let d = Diagnostico {
            answer: "NO_VERIFIED_DATA: the engine did not produce an answer".to_string(),
            answer_is_observation: true,
            ..Default::default()
        };
        assert!(clasificar(&d).is_some());
    }

    #[test]
    fn una_observacion_marcada_no_es_una_respuesta() {
        let d = Diagnostico {
            answer: "PID 1042".to_string(),
            answer_is_observation: true,
            ..Default::default()
        };
        let m = clasificar(&d).expect("a tool output is not an answer");
        assert!(m.mensaje().contains("tool output"), "{}", m.mensaje());
    }

    #[test]
    fn una_respuesta_vacia_no_es_una_respuesta() {
        let d = Diagnostico {
            answer: "   ".to_string(),
            ..Default::default()
        };
        assert!(clasificar(&d).is_some());
    }

    #[test]
    fn una_respuesta_real_no_es_una_degradacion() {
        let d = Diagnostico {
            answer: "the answer is 42".to_string(),
            grounded: Some(true),
            ..Default::default()
        };
        assert!(clasificar(&d).is_none());
    }

    #[test]
    fn el_motivo_del_motor_manda_sobre_el_texto() {
        let d = Diagnostico {
            answer: "anything".to_string(),
            degradado: Some("the engine is down".to_string()),
            ..Default::default()
        };
        assert_eq!(clasificar(&d).unwrap().mensaje(), "the engine is down");
    }
}
