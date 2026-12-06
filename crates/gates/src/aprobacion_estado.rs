// ! The STATUS of a permit request: what is requested, how it is and by whom
// ! resolve.
//!
// ! # SOURCE (direct port, Apache-2.0)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `ugurboz/openchef` | `crates/openchef-core/src/approval.rs` | `ApprovalKind` / `ApprovalStatus` / `Approval` / `Decision` / `APPROVAL_TIMEOUT` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
// ! # THAT IS TRANSPLANT (the idea, not the file)
//!
// ! 1. A queued request says WHAT is requested (command, file change,
// !    tool, mode change or question) and AS is (the only state does not
//!    final es `pendiente`).
// ! 2. There are two different questions that are similar and are not the same:
//!    * `permitida` / `denegada` / `aplazada` / `rechazada` son DECISIONES
// !      about a PERMISSION;
//!    * `respondida` es la RESPUESTA a una PREGUNTA del agente.
//!      Por eso `validar` rechaza "permitir una pregunta" y "responder un
// !      command": these are states that cannot be mixed.
//! 3. `es_final` = el agente ya sabe como queda (no espera). `necesita_usuario`
// !    = you still have to look at the queue (pending and postponed).
// ! 4. A request EXPIRES after 15 minutes: whoever does not answer, expires.
//! 5. `aplazada` es la peticion critica de una tarea desatendida: al agente se
//!    le dice `no` de inmediato y la decision se guarda para el usuario.
//!
// ! # ADAPTATIONS (because it is not a copy)
//!
//! * `time::OffsetDateTime` -> epoch en segundos (`i64`): el daemon no depende
//!   del crate `time`.
//! * El macro `string_enum!` del upstream (y su conversor a texto) se
//!   reimplementa con `as_str` / `desde_str` a mano.
//! * `Error` del upstream -> `String` con el motivo: este crate no tiene
// !   dependencies and the caller decides what to do with the error.

use std::time::Duration;

// / How long a request waits before expiring (15 minutes).
pub const TIEMPO_LIMITE: Duration = Duration::from_secs(15 * 60);

// / What is requested of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TipoAprobacion {
    // /Execute a command.
    Comando,
    // / Change a file.
    CambioFichero,
    // / Use another tool.
    Herramienta,
    // / Change the session permissions mode.
    CambioModo,
    // / Answer a question from the agent.
    Pregunta,
}

impl TipoAprobacion {
    // / All types, in order.
    pub const ALL: [TipoAprobacion; 5] = [
        TipoAprobacion::Comando,
        TipoAprobacion::CambioFichero,
        TipoAprobacion::Herramienta,
        TipoAprobacion::CambioModo,
        TipoAprobacion::Pregunta,
    ];

    /// El nombre en el almacen (`command`, `file_change`, ...).
    # [must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Comando => "command",
            Self::CambioFichero => "file_change",
            Self::Herramienta => "tool",
            Self::CambioModo => "mode_change",
            Self::Pregunta => "question",
        }
    }

    /// El tipo por su nombre; `None` si no se conoce.
    # [must_use]
    pub fn desde_str(s: &str) -> Option<Self> {
        match s {
            "command" => Some(Self::Comando),
            "file_change" => Some(Self::CambioFichero),
            "tool" => Some(Self::Herramienta),
            "mode_change" => Some(Self::CambioModo),
            "question" => Some(Self::Pregunta),
            _ => None,
        }
    }
}

// / How does a queued request look like?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EstadoAprobacion {
    // / Waiting for a decision.
    Pendiente,
    // / Permission granted.
    Permitida,
    // / Permission denied.
    Denegada,
    // / The question has an answer.
    Respondida,
    // / Nobody answered in time: a permit is denied, a question is left without
    // / nobody.
    Caducada,
    // / The agent stopped waiting (his shift ended, the task was canceled).
    Retirada,
    // / Critical request for an unattended task: the agent is told no and
    // / is saved for the user.
    Aplazada,
    // / The user rejected a deferred request.
    Rechazada,
}

impl EstadoAprobacion {
    // / All states, in order.
    pub const ALL: [EstadoAprobacion; 8] = [
        EstadoAprobacion::Pendiente,
        EstadoAprobacion::Permitida,
        EstadoAprobacion::Denegada,
        EstadoAprobacion::Respondida,
        EstadoAprobacion::Caducada,
        EstadoAprobacion::Retirada,
        EstadoAprobacion::Aplazada,
        EstadoAprobacion::Rechazada,
    ];

    /// El nombre en el almacen (`pending`, `allowed`, ...).
    # [must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pendiente => "pending",
            Self::Permitida => "allowed",
            Self::Denegada => "denied",
            Self::Respondida => "answered",
            Self::Caducada => "expired",
            Self::Retirada => "withdrawn",
            Self::Aplazada => "deferred",
            Self::Rechazada => "rejected",
        }
    }

    /// El estado por su nombre; `None` si no se conoce.
    # [must_use]
    pub fn desde_str(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pendiente),
            "allowed" => Some(Self::Permitida),
            "denied" => Some(Self::Denegada),
            "answered" => Some(Self::Respondida),
            "expired" => Some(Self::Caducada),
            "withdrawn" => Some(Self::Retirada),
            "deferred" => Some(Self::Aplazada),
            "rejected" => Some(Self::Rechazada),
            _ => None,
        }
    }

    /// Si el agente ya sabe como queda: solo `pendiente` deja en el aire.
    # [must_use]
    pub const fn es_final(self) -> bool {
        !matches!(self, Self::Pendiente)
    }

    // / If the user still has to look at it (pending and postponed).
    # [must_use]
    pub const fn necesita_usuario(self) -> bool {
        matches!(self, Self::Pendiente | Self::Aplazada)
    }
}

// / Who settled the petition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecididoPor {
    // / A person, through the interface or through the command line.
    Usuario,
    // / Time expires.
    Tiempo,
    // / The daemon: a restart, a cancellation or a shift that ended.
    Daemon,
    // / The risk classes of the unattended mode, while the user was away.
    SinSupervision,
    // / The supervising agent, who decides before the user.
    Supervisor,
}

impl DecididoPor {
    // / The name in the store.
    # [must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Usuario => "user",
            Self::Tiempo => "timeout",
            Self::Daemon => "daemon",
            Self::SinSupervision => "unattended",
            Self::Supervisor => "chef",
        }
    }
}

// / How to settle a pending petition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    // / The final state.
    pub estado: EstadoAprobacion,
    // / The user's response, or the message to the agent.
    pub respuesta: Option<String>,
    // / Who decided.
    pub decidido_por: DecididoPor,
}

impl Decision {
    /// Comprueba que esta decision puede zanjar una peticion de `tipo`.
    ///
    // / Returns the reason for rejection (text), not a typed error: the crate
    // / has no dependencies and the caller decides what to do.
    pub fn validar(&self, tipo: TipoAprobacion) -> Result<(), String> {
        match self.estado {
            EstadoAprobacion::Permitida
            | EstadoAprobacion::Denegada
            | EstadoAprobacion::Aplazada
            | EstadoAprobacion::Rechazada => {
                if tipo == TipoAprobacion::Pregunta {
                    return Err(format!(
                        "una pregunta se RESPONDE, no se {}",
                        self.estado.as_str()
                    ));
                }
            }
            EstadoAprobacion::Respondida => {
                if tipo != TipoAprobacion::Pregunta {
                    return Err(format!(
                        "solo una pregunta se responde; aprueba o deniega una peticion de {}",
                        tipo.as_str()
                    ));
                }
                if self.respuesta.as_deref().unwrap_or("").is_empty() {
                    return Err("respuesta vacia".to_string());
                }
            }
            EstadoAprobacion::Caducada | EstadoAprobacion::Retirada => {}
            EstadoAprobacion::Pendiente => {
                return Err(format!(
                    "el estado {} no es una decision",
                    self.estado.as_str()
                ));
            }
        }
        Ok(())
    }
}

// / A queued request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aprobacion {
    // / Its id in the store (typed by the user).
    pub id: i64,
    // / The task that asked for it.
    pub tarea: String,
    // / The agent who requested it.
    pub agente: String,
    // / What is requested.
    pub tipo: TipoAprobacion,
    // / How are you doing.
    pub estado: EstadoAprobacion,
    /// La herramienta en vocabulario del editor (`Bash`, `Edit`, ...).
    pub herramienta: Option<String>,
    // / The line that a person decides: the command, the routes, the question.
    pub resumen: String,
    // / Suggested answers to a question.
    pub opciones: Vec<String>,
    // / The user's response, or their message to the agent.
    pub respuesta: Option<String>,
    // / Who settled it.
    pub decidido_por: Option<DecididoPor>,
    // / When glued (epoch, seconds).
    pub creado_en: i64,
    // / When expires (epoch, seconds).
    pub expira_en: i64,
    // / When it was settled (epoch, seconds).
    pub decidido_en: Option<i64>,
}

impl Aprobacion {
    /// Si la peticion ha caducado en `ahora` (y sigue sin decidirse).
    # [must_use]
    pub fn ha_caducado(&self, ahora: i64) -> bool {
        self.estado == EstadoAprobacion::Pendiente && ahora >= self.expira_en
    }

    // / What would happen if no one answers: a permit is denied and a question is asked
    // / is left with no one (not "allowed" by default).
    # [must_use]
    pub fn al_caducar(&self) -> EstadoAprobacion {
        EstadoAprobacion::Caducada
    }

    // / Apply a decision: return the request already updated, or the reason
    // / of rejection.
    pub fn decidir(&mut self, decision: Decision, ahora: i64) -> Result<(), String> {
        decision.validar(self.tipo)?;
        self.estado = decision.estado;
        self.respuesta = decision.respuesta;
        self.decidido_por = Some(decision.decidido_por);
        self.decidido_en = Some(ahora);
        Ok(())
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    fn peticion() -> Aprobacion {
        Aprobacion {
            id: 12,
            tarea: "t-1".to_string(),
            agente: "worker".to_string(),
            tipo: TipoAprobacion::Comando,
            estado: EstadoAprobacion::Pendiente,
            herramienta: Some("Bash".to_string()),
            resumen: "ls -la /etc".to_string(),
            opciones: vec![],
            respuesta: None,
            decidido_por: None,
            creado_en: 1_000,
            expira_en: 1_000 + TIEMPO_LIMITE.as_secs() as i64,
            decidido_en: None,
        }
    }

    # [test]
    fn solo_pendiente_no_es_final_y_pendiente_y_aplazada_necesitan_usuario() {
        assert!(!EstadoAprobacion::Pendiente.es_final());
        assert!(EstadoAprobacion::Permitida.es_final());
        assert!(EstadoAprobacion::Caducada.es_final());
        assert!(EstadoAprobacion::Pendiente.necesita_usuario());
        assert!(EstadoAprobacion::Aplazada.necesita_usuario());
        assert!(!EstadoAprobacion::Denegada.necesita_usuario());
    }

    # [test]
    fn una_pregunta_se_responde_y_un_comando_se_aprueba() {
        let comando = Decision {
            estado: EstadoAprobacion::Permitida,
            respuesta: None,
            decidido_por: DecididoPor::Usuario,
        };
        assert!(comando.validar(TipoAprobacion::Comando).is_ok());
        let pregunta = Decision {
            estado: EstadoAprobacion::Respondida,
            respuesta: Some("si".to_string()),
            decidido_por: DecididoPor::Usuario,
        };
        assert!(pregunta.validar(TipoAprobacion::Pregunta).is_ok());
        // Mixing the two states is NOT possible.
        assert!(pregunta.validar(TipoAprobacion::Comando).is_err());
        assert!(comando.validar(TipoAprobacion::Pregunta).is_err());
    }

    # [test]
    fn responder_sin_texto_no_es_responder() {
        let vacia = Decision {
            estado: EstadoAprobacion::Respondida,
            respuesta: Some(String::new()),
            decidido_por: DecididoPor::Usuario,
        };
        assert!(vacia.validar(TipoAprobacion::Pregunta).is_err());
        let sin_texto = Decision {
            estado: EstadoAprobacion::Respondida,
            respuesta: None,
            decidido_por: DecididoPor::Usuario,
        };
        assert!(sin_texto.validar(TipoAprobacion::Pregunta).is_err());
    }

    # [test]
    fn pendiente_no_es_una_decision() {
        let d = Decision {
            estado: EstadoAprobacion::Pendiente,
            respuesta: None,
            decidido_por: DecididoPor::Usuario,
        };
        assert!(d.validar(TipoAprobacion::Comando).is_err());
    }

    # [test]
    fn la_peticion_caduca_a_los_quince_minutos() {
        let p = peticion();
        assert!(!p.ha_caducado(p.expira_en - 1));
        assert!(p.ha_caducado(p.expira_en));
        assert_eq!(p.al_caducar(), EstadoAprobacion::Caducada);
        // A request already decided does not expire.
        let mut decidida = p.clone();
        let d = Decision {
            estado: EstadoAprobacion::Permitida,
            respuesta: None,
            decidido_por: DecididoPor::Usuario,
        };
        decidida.decidir(d, 1_100).expect("decision valida");
        assert!(!decidida.ha_caducado(decidida.expira_en + 10_000));
        assert_eq!(decidida.estado, EstadoAprobacion::Permitida);
        assert_eq!(decidida.decidido_por, Some(DecididoPor::Usuario));
        assert_eq!(decidida.decidido_en, Some(1_100));
    }

    # [test]
    fn una_decision_invalida_no_cambia_la_peticion() {
        let mut p = peticion();
        let mala = Decision {
            estado: EstadoAprobacion::Respondida,
            respuesta: Some("x".to_string()),
            decidido_por: DecididoPor::Usuario,
        };
        assert!(p.decidir(mala, 1_200).is_err());
        assert_eq!(p.estado, EstadoAprobacion::Pendiente);
        assert_eq!(p.decidido_en, None);
    }

    # [test]
    fn los_nombres_de_tipos_y_estados_van_y_vuelven() {
        for t in TipoAprobacion::ALL {
            assert_eq!(TipoAprobacion::desde_str(t.as_str()), Some(t));
        }
        for e in EstadoAprobacion::ALL {
            assert_eq!(EstadoAprobacion::desde_str(e.as_str()), Some(e));
        }
        assert_eq!(TipoAprobacion::desde_str("nada"), None);
        assert_eq!(EstadoAprobacion::desde_str("nada"), None);
        assert_eq!(DecididoPor::Usuario.as_str(), "user");
        assert_eq!(TIEMPO_LIMITE, Duration::from_secs(900));
    }
}
