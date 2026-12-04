//! El ESTADO de una peticion de permiso: que se pide, como queda y quien la
//! resuelve.
//!
//! # ORIGEN (puerto directo, Apache-2.0)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `ugurboz/openchef` | `crates/openchef-core/src/approval.rs` | `ApprovalKind` / `ApprovalStatus` / `Approval` / `Decision` / `APPROVAL_TIMEOUT` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # QUE SE TRASPLANTA (la idea, no el fichero)
//!
//! 1. Una peticion encolada dice QUE se pide (comando, cambio de fichero,
//!    herramienta, cambio de modo o pregunta) y COMO está (el unico estado no
//!    final es `pendiente`).
//! 2. Hay dos preguntas distintas que se parecen y no son lo mismo:
//!    * `permitida` / `denegada` / `aplazada` / `rechazada` son DECISIONES
//!      sobre una PERMISION;
//!    * `respondida` es la RESPUESTA a una PREGUNTA del agente.
//!    Por eso `validar` rechaza "permitir una pregunta" y "responder un
//!    comando": son estados que no se pueden mixingar.
//! 3. `es_final` = el agente ya sabe como queda (no espera). `necesita_usuario`
//!    = todavia hay que mirar la cola (pendientes y aplazadas).
//! 4. Una peticion CADUCA a los 15 minutos: quien no contesto, caduca.
//! 5. `aplazada` es la peticion critica de una tarea desatendida: al agente se
//!    le dice `no` de inmediato y la decision se guarda para el usuario.
//!
//! # ADAPTACIONES (por que no es una copia)
//!
//! * `time::OffsetDateTime` -> epoch en segundos (`i64`): el daemon no depende
//!   del crate `time`.
//! * El macro `string_enum!` del upstream (y su conversor a texto) se
//!   reimplementa con `as_str` / `from_str` a mano.
//! * `Error` del upstream -> `String` con el motivo: este crate no tiene
//!   dependencias y el llamante decide que hacer con el error.

use std::time::Duration;

/// Cuanto espera una peticion antes de caducar (15 minutos).
pub const TIEMPO_LIMITE: Duration = Duration::from_secs(15 * 60);

/// Que se pide al usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TipoAprobacion {
    /// Ejecutar un comando.
    Comando,
    /// Cambiar un fichero.
    CambioFichero,
    /// Usar otra herramienta.
    Herramienta,
    /// Cambiar el modo de permisos de la sesion.
    CambioModo,
    /// Responder a una pregunta del agente.
    Pregunta,
}

impl TipoAprobacion {
    /// Todos los tipos, en orden.
    pub const ALL: [TipoAprobacion; 5] = [
        TipoAprobacion::Comando,
        TipoAprobacion::CambioFichero,
        TipoAprobacion::Herramienta,
        TipoAprobacion::CambioModo,
        TipoAprobacion::Pregunta,
    ];

    /// El nombre en el almacen (`command`, `file_change`, ...).
    #[must_use]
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
    #[must_use]
    pub fn from_str(s: &str) -> Option<Self> {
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

/// Como queda una peticion encolada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EstadoAprobacion {
    /// Esperando una decision.
    Pendiente,
    /// Permiso concedido.
    Permitida,
    /// Permiso denegado.
    Denegada,
    /// La pregunta tiene respuesta.
    Respondida,
    /// Nadie contesto a tiempo: un permiso se deniega, una pregunta se queda sin
    /// nadie.
    Caducada,
    /// El agente dejo de esperar (su turno acabo, la tarea se cancelo).
    Retirada,
    /// Peticion critica de una tarea desatendida: se le dice que no al agente y
    /// se guarda para el usuario.
    Aplazada,
    /// El usuario rechazo una peticion aplazada.
    Rechazada,
}

impl EstadoAprobacion {
    /// Todos los estados, en orden.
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
    #[must_use]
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
    #[must_use]
    pub fn from_str(s: &str) -> Option<Self> {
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
    #[must_use]
    pub const fn es_final(self) -> bool {
        !matches!(self, Self::Pendiente)
    }

    /// Si el usuario todavia tiene que mirarla (pendientes y aplazadas).
    #[must_use]
    pub const fn necesita_usuario(self) -> bool {
        matches!(self, Self::Pendiente | Self::Aplazada)
    }
}

/// Quien zanjó la peticion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecididoPor {
    /// Una persona, por la interfaz o por la linea de ordenes.
    Usuario,
    /// Caduco el tiempo.
    Tiempo,
    /// El daemon: un reinicio, una cancelacion o un turno que acabo.
    Daemon,
    /// Las clases de riesgo del modo desatendido, mientras el usuario no estaba.
    SinSupervision,
    /// El agente supervisor, que decide antes que el usuario.
    Supervisor,
}

impl DecididoPor {
    /// El nombre en el almacen.
    #[must_use]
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

/// Como se zanja una peticion pendiente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// El estado final.
    pub estado: EstadoAprobacion,
    /// La respuesta del usuario, o el mensaje al agente.
    pub respuesta: Option<String>,
    /// Quien decidio.
    pub decidido_por: DecididoPor,
}

impl Decision {
    /// Comprueba que esta decision puede zanjar una peticion de `tipo`.
    ///
    /// Devuelve el motivo del rechazo (texto), no un error tipado: el crate
    /// no tiene dependencias y el llamante decide que hacer.
    #[must_use]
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

/// Una peticion encolada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aprobacion {
    /// Su id en el almacen (lo teclea el usuario).
    pub id: i64,
    /// La tarea que la pidio.
    pub tarea: String,
    /// El agente que la pidio.
    pub agente: String,
    /// Que se pide.
    pub tipo: TipoAprobacion,
    /// Como esta.
    pub estado: EstadoAprobacion,
    /// La herramienta en vocabulario del editor (`Bash`, `Edit`, ...).
    pub herramienta: Option<String>,
    /// La linea que decide una persona: el comando, las rutas, la pregunta.
    pub resumen: String,
    /// Las respuestas sugeridas de una pregunta.
    pub opciones: Vec<String>,
    /// La respuesta del usuario, o su mensaje al agente.
    pub respuesta: Option<String>,
    /// Quien la zanjo.
    pub decidido_por: Option<DecididoPor>,
    /// Cuando se encolo (epoch, segundos).
    pub creado_en: i64,
    /// Cuando caduca (epoch, segundos).
    pub expira_en: i64,
    /// Cuando se zanjo (epoch, segundos).
    pub decidido_en: Option<i64>,
}

impl Aprobacion {
    /// Si la peticion ha caducado en `ahora` (y sigue sin decidirse).
    #[must_use]
    pub fn ha_caducado(&self, ahora: i64) -> bool {
        self.estado == EstadoAprobacion::Pendiente && ahora >= self.expira_en
    }

    /// Que pasaria si nadie contesta: un permiso se deniega y una pregunta se
    /// queda sin nadie (no se "permite" por omision).
    #[must_use]
    pub fn al_caducar(&self) -> EstadoAprobacion {
        EstadoAprobacion::Caducada
    }

    /// Aplica una decision: devuelve la peticion ya actualizada, o el motivo
    /// del rechazo.
    pub fn decidir(&mut self, decision: Decision, ahora: i64) -> Result<(), String> {
        decision.validar(self.tipo)?;
        self.estado = decision.estado;
        self.respuesta = decision.respuesta;
        self.decidido_por = Some(decision.decidido_por);
        self.decidido_en = Some(ahora);
        Ok(())
    }
}

#[cfg(test)]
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

    #[test]
    fn solo_pendiente_no_es_final_y_pendiente_y_aplazada_necesitan_usuario() {
        assert!(!EstadoAprobacion::Pendiente.es_final());
        assert!(EstadoAprobacion::Permitida.es_final());
        assert!(EstadoAprobacion::Caducada.es_final());
        assert!(EstadoAprobacion::Pendiente.necesita_usuario());
        assert!(EstadoAprobacion::Aplazada.necesita_usuario());
        assert!(!EstadoAprobacion::Denegada.necesita_usuario());
    }

    #[test]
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
        // Mixingar los dos estados NO se puede.
        assert!(pregunta.validar(TipoAprobacion::Comando).is_err());
        assert!(comando.validar(TipoAprobacion::Pregunta).is_err());
    }

    #[test]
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

    #[test]
    fn pendiente_no_es_una_decision() {
        let d = Decision {
            estado: EstadoAprobacion::Pendiente,
            respuesta: None,
            decidido_por: DecididoPor::Usuario,
        };
        assert!(d.validar(TipoAprobacion::Comando).is_err());
    }

    #[test]
    fn la_peticion_caduca_a_los_quince_minutos() {
        let p = peticion();
        assert!(!p.ha_caducado(p.expira_en - 1));
        assert!(p.ha_caducado(p.expira_en));
        assert_eq!(p.al_caducar(), EstadoAprobacion::Caducada);
        // Una peticion ya decidida no caduca.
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

    #[test]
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

    #[test]
    fn los_nombres_de_tipos_y_estados_van_y_vuelven() {
        for t in TipoAprobacion::ALL {
            assert_eq!(TipoAprobacion::from_str(t.as_str()), Some(t));
        }
        for e in EstadoAprobacion::ALL {
            assert_eq!(EstadoAprobacion::from_str(e.as_str()), Some(e));
        }
        assert_eq!(TipoAprobacion::from_str("nada"), None);
        assert_eq!(EstadoAprobacion::from_str("nada"), None);
        assert_eq!(DecididoPor::Usuario.as_str(), "user");
        assert_eq!(TIEMPO_LIMITE, Duration::from_secs(900));
    }
}
