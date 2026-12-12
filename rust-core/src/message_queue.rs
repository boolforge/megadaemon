//! MegaDaemon — **message queue**: The sending queue for a session.
//!
//! ## Qué capacidad implementa
//!
//! The **queued** message queue of a session: queue a message,
//! list the queue, update a queued message, delete it and **redirect**
//! ("steer") one that is already queued to take the turn.  Every change
//! leaves your reason (the "why") in the history and can be published by the
//! bus, so the client receives the **information update** from
//! la cola (`messages_in_queued`).
//!
//! ## Fuentes MEDIDAS (documentadas; NO transcritas)
//!
//! | qué | dónde se midió |
//! |---|---|
//! | la cola de envío se lee de `messages_in_queued` (`cognition.ai/queuedMessages` en `_meta`) | `docs/RE_ACP.md:331` (fila 5 de la tabla §6.1) |
//! | convergencia `mcode/session/queue/{list,enqueue,update,delete,steer}` ≈ `cognition.ai/queuedMessagesInfoUpdate` | `docs/RE_ACP_COMPARADO.md:307` y `docs/EXTENSIONES_PROPIETARIAS.md:39` |
//! | "la cola ES el protocolo" (no es un añadido nuestro) | `docs/EXTENSIONES_PROPIETARIAS.md:39` |
//! | `cognition.ai/*` capabilities are **opt-in**: the agent only announces what the client requests | `docs/RE_ACP.md:320` |
//!
//! ## Implementación NUESTRA
//!
//! This is **OUR Rust**, with the AST → Rust procedure from the repo
//! (`docs/EXTENSIONES_PROPIETARIAS.md` §4, lines 51-78): the names, the
//! structure, state machine, errors and JSON format are
//! **our**.  Of the reference, only **behavior has been measured
//! observable** (mismas entradas aceptadas y rechazadas, misma salida, mismos
//! efectos secundarios) y **no** se ha copiado ni transcrito código de ningún
//! producto de terceros.
//!
//! ## Nombres
//!
//! * **actions** are in Spanish, like those of the repo tools
//!   (`plugin_data`: `listar`/`escribir`/`purgar`; `acp_sesion`:
//!   `nueva`/`cancelar`/`reanudar`): `listar`, `encolar`, `actualizar`,
//!   `borrar`, `redirigir`.
//! * The **extension methods** are in English with namespace, like those in
//!   `protocol_acp.rs` (`policy/evaluate`, `board/publish`): `queue/list`,
//!   `queue/enqueue`, `queue/update`, `queue/delete`, `queue/steer`.
//!
//! ## Cómo se cuelga del bus real
//!
//! El catálogo del repo asigna esta capacidad a `service_bus.rs`
//! (`docs/EXTENSIONES_PROPIETARIAS.md:39`), y ese fichero no se toca aquí.
//! That's why this module leaves the **plug** ready and not a copy of the bus:
//!
//! * the queue is a **pure** model (no disk, no network): everything decidable
//! It is decided here and can be tested without I/O;
//! * la E/S es **fina**: [`Cola::guarda`]/[`Cola::carga`] (un fichero JSON)
//!   y [`BusEventos`], un *trait* de un solo método que el root implementa
//! about the bus that already exists (the `service_bus` or the board events
//!   `board.rs`).  Trae dos implementaciones de serie: [`BusEnMemoria`] (para
//!   tests) y [`BusNdjson`] (un journal por línea, como los del repo);
//! * [`opera`] es el **despachador** fino: recibe la acción y sus parámetros
//! in JSON and returns the same JSON.  The root hooks it as is to the
//!   extensión `mdaemon/queue/*` o a la tool MCP.
//!
//! ### The hitch that the root has to deal with
//!
//! ```ignore
//! // 1) The actual bus subscribes to queue events (in `service_bus.rs`):
//! impl message_queue::BusEventos for ServiceBus {
//!     fn registra(&mut self, ev: &message_queue::Evento) -> Result<(), String> {
//!         self.publica_en_el_tablon("cola", &ev.a_json()); // nombre ilustrativo
//!         Ok(())
//!     }
//! }
//!
//! // 2) Y el despachador responde a `mdaemon/queue/*` (en el router de ACP):
//! "mdaemon/queue/enqueue" => message_queue::opera(&mut cola, "encolar", &params, ahora_s()),
//! "mdaemon/queue/list"    => message_queue::opera(&mut cola, "listar", &params, ahora_s()),
//! ```
//!
//! Las extensiones a registrar salen de [`extensiones`] (o de [`anuncios`],
//! si el cliente ha declarado [`CAPACIDAD_COLA`]).
//!
//! ## What is NOT measured
//!
//! * The reference publishes the status of the queue, but does **not** publish a
//! change history: the **history** of this module is a decision
//! OURS (so that deleting a message does not erase its trace) and that is why the
//! module says it instead of pretending that it is measured.
//! * Persistence in a JSON file is OURS: the reference carries the
//! queue in the protocol, not in a file.
//!
//! ## Robustez (directiva del jefe: mínimo `unsafe`, quality máxima)
//!
//! MEASURED in this file:
//!
//! * **0 bloques `unsafe`**: no hay módulo frontera que confine porque no
//!   hay nada que confinar.  Todo es Rust seguro y la API pública es 100 %
//!   segura.
//! * **0 `unwrap()` / `expect()` / `panic!` en producción**: cada camino de
//!   error devuelve un error **tipado** ([`ErrorCola`] para el dominio,
//!   [`ErrorEcs`] para la E/S).  Ni una indexación que pueda entrar en
//!   panic: se usa `get()`/`get_mut()`.
//! * Los dos tipos de error implementan [`std::error::Error`] y
//!   [`std::fmt::Display`] (C-GOOD-ERR de las Rust API Guidelines).
//! * Al tocar disco: escritura **atómica** (staging + `fsync` + `rename`),
//!   `O_NOFOLLOW` (no se siguen enlaces simbólicos), `O_EXCL` vía
//!   `create_new` (exclusión atómica) y permisos `0600`.
//!
//! Fuentes del endurecimiento (MEDIDAS, no de memoria):
//!
//! * `O_NOFOLLOW` ⇒ `ELOOP` si el último componente es un enlace:
//!   <https://www.man7.org/linux/man-pages/man2/open.2.html>.
//! * `create_new` = `O_CREAT|O_EXCL`: atómico y **no sigue enlaces**
//!   (POSIX lo exige): <https://doc.rust-lang.org/std/fs/struct.OpenOptions.html>
//!   y <https://www.man7.org/linux/man-pages/man3/open.3p.html>.
//! * `rename(2)` is atomic and replaces the target; via a `rename`
//! symbolic link is **replaced**, not followed
//!   (<https://doc.rust-lang.org/std/fs/fn.rename.html>).
//! * El patrón correcto es *staging en el MISMO directorio* → `fsync` →
//! `rename` → directory `fsync`; without the last step, a power outage
//! you can lose the replacement
//!   (<https://docs.rs/craft-atomic/latest/craft_atomic/>,
//!   <https://docs.rs/nanofts/latest/nanofts/persist/index.html>).
//! * `O_CLOEXEC` **the std already puts it** in all the files it opens
//!   (<https://doc.rust-lang.org/src/std/sys/fs/unix.rs.html>): por eso este
//! module does not add it by hand.
//! * `ErrorKind::FilesystemLoop` **sigue inestable**
//!   (<https://github.com/rust-lang/rust/issues/130188>) ⇒ el `ELOOP` se
//! detected with raw system error (`libc::ELOOP`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

/// Capacity that the client declares to be able to use the queue.
///
/// MEASURED: Proprietary dialect capabilities are **opt-in** (the agent
/// it only announces the one that the client requests) — `docs/RE_ACP.md:320`.
pub const CAPACIDAD_COLA: &str = "mdaemon/queue";

// ── Estados ───────────────────────────────────────────────────────────────

/// Status of a message within the queue.
///
/// La cola tiene **un** estado "en línea" (`Encolado`) y tres estados
/// terminals.  Terminals **do not** leave the structure: the record is
/// kept so you can ask about it (the message already consumed, the one
/// failed, the one that was canceled), but they are no longer *online*.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoMensaje {
    /// In line, waiting for your turn.
    Encolado,
    /// It has already been delivered: it left the queue, but the record is preserved.
    Consumido,
    /// The delivery failed (the reason remains).
    Fallido,
    /// Dequeued on request (record is preserved).
    Cancelado,
}

impl EstadoMensaje {
    /// Stable name (the one that goes to the disk and the JSON).
    pub fn as_str(&self) -> &'static str {
        match self {
            EstadoMensaje::Encolado => "encolado",
            EstadoMensaje::Consumido => "consumido",
            EstadoMensaje::Fallido => "fallido",
            EstadoMensaje::Cancelado => "cancelado",
        }
    }

    /// Does the state no longer support changes?
    pub fn es_terminal(&self) -> bool {
        !matches!(self, EstadoMensaje::Encolado)
    }
}

/// What happened to a message (what appears in the history).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accion {
    /// Entró en la cola.
    Encolado,
    /// Cambió su texto o su prioridad.
    Actualizado,
    /// Took the turn (redirection).
    Redirigido,
    /// Se entregó.
    Consumido,
    /// La entrega falló.
    Fallido,
    /// He left the line without surrendering.
    Cancelado,
    /// It was deleted from the queue (only the trace remains).
    Eliminado,
}

impl Accion {
    /// Stable name (the one that goes to the disk and the JSON).
    pub fn as_str(&self) -> &'static str {
        match self {
            Accion::Encolado => "encolado",
            Accion::Actualizado => "actualizado",
            Accion::Redirigido => "redirigido",
            Accion::Consumido => "consumido",
            Accion::Fallido => "fallido",
            Accion::Cancelado => "cancelado",
            Accion::Eliminado => "eliminado",
        }
    }
}

// ── Errores ───────────────────────────────────────────────────────────────

/// The errors in the queue, **typed** (each one with its code).
///
/// Los cuatro que exige el contrato medido son [`ErrorCola::MensajeDuplicado`],
/// [`ErrorCola::SesionDesconocida`], [`ErrorCola::ColaVacia`] y
/// [`ErrorCola::MensajeYaConsumido`]; los demás cubren los huecos que deja
/// an API with states (message that does not exist, message that can no longer be
/// tocar, acción desconocida, petición incompleta).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorCola {
    /// There is already a queued message with that id.
    MensajeDuplicado {
        /// Id of the message that is repeated.
        id: String,
    },
    /// The session is not registered in the queue.
    SesionDesconocida {
        /// The session that does not exist.
        sesion: String,
    },
    /// There is no message to list or take.
    ColaVacia,
    /// The message has already been delivered: no further changes are allowed.
    MensajeYaConsumido {
        /// Id of the message already consumed.
        id: String,
    },
    /// That id is not in the queue.
    MensajeDesconocido {
        /// Id que no existe.
        id: String,
    },
    /// The message is in a terminal state that does not support this change.
    MensajeNoEditable {
        /// Id del mensaje.
        id: String,
        /// State in which it is.
        estado: EstadoMensaje,
    },
    /// La acción no existe.
    AccionDesconocida {
        /// The action that is not recognized.
        accion: String,
    },
    /// A required field is missing from the request.
    PeticionIncompleta {
        /// The missing field.
        campo: String,
    },
}

impl ErrorCola {
    /// Stable error code (the one in the JSON).
    pub fn code(&self) -> &'static str {
        match self {
            ErrorCola::MensajeDuplicado { .. } => "duplicado",
            ErrorCola::SesionDesconocida { .. } => "sesion_inexistente",
            ErrorCola::ColaVacia => "cola_vacia",
            ErrorCola::MensajeYaConsumido { .. } => "ya_consumido",
            ErrorCola::MensajeDesconocido { .. } => "desconocido",
            ErrorCola::MensajeNoEditable { .. } => "no_editable",
            ErrorCola::AccionDesconocida { .. } => "accion_desconocida",
            ErrorCola::PeticionIncompleta { .. } => "peticion_incompleta",
        }
    }

    /// Explicación para humanos (en castellano).
    pub fn mensaje(&self) -> String {
        match self {
            ErrorCola::MensajeDuplicado { id } => {
                format!("ya hay un mensaje encolado con el id '{}'", id)
            }
            ErrorCola::SesionDesconocida { sesion } => {
                format!("la sesión '{}' no existe", sesion)
            }
            ErrorCola::ColaVacia => "la cola está vacía".to_string(),
            ErrorCola::MensajeYaConsumido { id } => {
                format!("el mensaje '{}' ya se consumió", id)
            }
            ErrorCola::MensajeDesconocido { id } => {
                format!("no hay ningún mensaje con el id '{}'", id)
            }
            ErrorCola::MensajeNoEditable { id, estado } => format!(
                "el mensaje '{}' está en estado '{}' y no admite más cambios",
                id,
                estado.as_str()
            ),
            ErrorCola::AccionDesconocida { accion } => {
                format!("acción desconocida: '{}'", accion)
            }
            ErrorCola::PeticionIncompleta { campo } => {
                format!("falta el campo '{}' en la petición", campo)
            }
        }
    }

    /// El error en JSON (el `error` de una respuesta fallida).
    pub fn a_json(&self) -> Value {
        json!({ "code": self.code(), "message": self.mensaje() })
    }
}

impl std::fmt::Display for ErrorCola {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.mensaje())
    }
}

impl std::error::Error for ErrorCola {}

// ── Errores de E/S (tipados) ──────────────────────────────────────────────

/// Queue **I/O** errors, typed (C-GOOD-ERR from the Rust APIs
/// Guidelines: un tipo de error debe implementar [`std::error::Error`]).
///
/// Previously this returned `String`, which does not distinguish "could not be created" from "could not
/// "could be written" nor does it allow the original cause to be uploaded. Now each failure takes
/// its variant, its stable code and the [`std::io::Error`] that caused it.
#[derive(Debug)]
pub enum ErrorEcs {
    /// The directory where the file lives could not be prepared.
    Directorio {
        /// Ruta del directorio.
        ruta: String,
        /// Causa original.
        causa: std::io::Error,
    },
    /// The staging file could not be created.
    Creacion {
        /// Ruta del staging.
        ruta: String,
        /// Causa original.
        causa: std::io::Error,
    },
    /// No se pudo escribir el contenido.
    Escritura {
        /// File path.
        ruta: String,
        /// Causa original.
        causa: std::io::Error,
    },
    /// No se pudo volcar a disco (`fsync`).
    Sincronizacion {
        /// File path.
        ruta: String,
        /// Causa original.
        causa: std::io::Error,
    },
    /// Failed to rename staging on destination.
    Renombrado {
        /// Ruta del destino.
        ruta: String,
        /// Causa original.
        causa: std::io::Error,
    },
    /// The file could not be read.
    Lectura {
        /// File path.
        ruta: String,
        /// Causa original.
        causa: std::io::Error,
    },
    /// The file could not be interpreted as a queue.
    Formato {
        /// File path.
        ruta: String,
        /// Detalle del error de formato.
        detalle: String,
    },
    /// The path is a symbolic link: **not followed** (hardening).
    Simbolo {
        /// Route that is a link.
        ruta: String,
    },
    /// El bus de eventos no pudo registrar el cambio.
    Bus(String),
}

impl ErrorEcs {
    /// Stable error code (the one in the JSON).
    pub fn code(&self) -> &'static str {
        match self {
            ErrorEcs::Directorio { .. } => "directorio",
            ErrorEcs::Creacion { .. } => "creacion",
            ErrorEcs::Escritura { .. } => "escritura",
            ErrorEcs::Sincronizacion { .. } => "sincronizacion",
            ErrorEcs::Renombrado { .. } => "renombrado",
            ErrorEcs::Lectura { .. } => "lectura",
            ErrorEcs::Formato { .. } => "formato",
            ErrorEcs::Simbolo { .. } => "simbolo",
            ErrorEcs::Bus(_) => "bus",
        }
    }

    /// Wrapper for bus errors that root already has typed.
    pub fn bus(detalle: impl Into<String>) -> Self {
        ErrorEcs::Bus(detalle.into())
    }
}

impl std::fmt::Display for ErrorEcs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorEcs::Directorio { ruta, causa } => {
                write!(f, "no se pudo preparar el directorio {}: {}", ruta, causa)
            }
            ErrorEcs::Creacion { ruta, causa } => {
                write!(f, "no se pudo crear {}: {}", ruta, causa)
            }
            ErrorEcs::Escritura { ruta, causa } => {
                write!(f, "no se pudo escribir {}: {}", ruta, causa)
            }
            ErrorEcs::Sincronizacion { ruta, causa } => {
                write!(f, "no se pudo volcar {} a disco: {}", ruta, causa)
            }
            ErrorEcs::Renombrado { ruta, causa } => {
                write!(f, "no se pudo renombrar sobre {}: {}", ruta, causa)
            }
            ErrorEcs::Lectura { ruta, causa } => {
                write!(f, "no se pudo leer {}: {}", ruta, causa)
            }
            ErrorEcs::Formato { ruta, detalle } => {
                write!(
                    f,
                    "el contenido de {} no es una cola válida: {}",
                    ruta, detalle
                )
            }
            ErrorEcs::Simbolo { ruta } => write!(
                f,
                "{} es un enlace simbólico y no se sigue (endurecimiento)",
                ruta
            ),
            ErrorEcs::Bus(detalle) => write!(f, "el bus no pudo registrar el evento: {}", detalle),
        }
    }
}

impl std::error::Error for ErrorEcs {
    /// The original cause (the [`std::io::Error`]), when there is one.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ErrorEcs::Directorio { causa, .. }
            | ErrorEcs::Creacion { causa, .. }
            | ErrorEcs::Escritura { causa, .. }
            | ErrorEcs::Sincronizacion { causa, .. }
            | ErrorEcs::Renombrado { causa, .. }
            | ErrorEcs::Lectura { causa, .. } => Some(causa),
            ErrorEcs::Formato { .. } | ErrorEcs::Simbolo { .. } | ErrorEcs::Bus(_) => None,
        }
    }
}

// ── Modelo ────────────────────────────────────────────────────────────────

/// A message from the queue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mensaje {
    /// Stable id of the message within the queue.
    pub id: String,
    /// Session to which it belongs (the queue is multi-session).
    pub sesion: String,
    /// Cuerpo del mensaje.
    pub texto: String,
    /// Estado actual.
    pub estado: EstadoMensaje,
    /// Priority (higher = earlier, within the same band).
    pub prioridad: i32,
    /// Did you take the turn (redirection)?  The redirected go ahead.
    pub dirigido: bool,
    /// **inline** position (1 = first in line).  0 if it is no longer there
    /// en línea (consumido, fallido o cancelado).
    pub posicion: usize,
    /// Order of arrival (stable tiebreaker within the same priority).
    pub llegada: u64,
    /// Momento de encolado (epoch).
    pub creado_s: u64,
    /// Momento del último cambio (epoch).
    pub actualizado_s: u64,
    /// **Why** changed status last time.
    pub motivo: Option<String>,
}

impl Mensaje {
    /// The message in JSON format from the queue.
    pub fn a_json(&self) -> Value {
        json!({
            "id": self.id,
            "session_id": self.sesion,
            "position": self.posicion,
            "priority": self.prioridad,
            "state": self.estado.as_str(),
            "text": self.texto,
            "created_at": self.creado_s,
            "updated_at": self.actualizado_s,
            "reason": self.motivo,
        })
    }
}

/// A history event: the "why" of each queue change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evento {
    /// Monotonous sequence (allows publishing only what is new).
    pub seq: u64,
    /// Mensaje afectado.
    pub mensaje_id: String,
    /// Message session.
    pub sesion: String,
    /// Qué pasó.
    pub accion: Accion,
    /// Por qué.
    pub motivo: String,
    /// Epoch del cambio.
    pub momento_s: u64,
}

impl Evento {
    /// El evento en JSON.
    pub fn a_json(&self) -> Value {
        json!({
            "seq": self.seq,
            "message_id": self.mensaje_id,
            "session_id": self.sesion,
            "action": self.accion.as_str(),
            "reason": self.motivo,
            "at": self.momento_s,
        })
    }
}

/// Petición de encolado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeticionEncolar {
    /// Destination session (must exist).
    pub sesion: String,
    /// Cuerpo del mensaje.
    pub texto: String,
    /// Prioridad (mayor = antes).
    pub prioridad: i32,
    /// Id opcional (si no, la cola genera uno estable).
    pub id: Option<String>,
}

impl PeticionEncolar {
    /// Minimum request: session and text.
    pub fn nueva(sesion: &str, texto: &str) -> Self {
        PeticionEncolar {
            sesion: sesion.to_string(),
            texto: texto.to_string(),
            prioridad: 0,
            id: None,
        }
    }

    /// Con prioridad.
    pub fn con_prioridad(mut self, prioridad: i32) -> Self {
        self.prioridad = prioridad;
        self
    }

    /// Con id explícito (el root lo usa para el `clientMessageId`).
    pub fn con_id(mut self, id: &str) -> Self {
        self.id = Some(id.to_string());
        self
    }
}

/// Request to update a queued message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeticionActualizar {
    /// Id del mensaje.
    pub id: String,
    /// Texto nuevo (si no se cambia, se conserva).
    pub texto: Option<String>,
    /// Prioridad nueva (si no se cambia, se conserva).
    pub prioridad: Option<i32>,
}

impl PeticionActualizar {
    /// Minimum update: only the id.
    pub fn nueva(id: &str) -> Self {
        PeticionActualizar {
            id: id.to_string(),
            texto: None,
            prioridad: None,
        }
    }

    /// Con texto nuevo.
    pub fn con_texto(mut self, texto: &str) -> Self {
        self.texto = Some(texto.to_string());
        self
    }

    /// Con prioridad nueva.
    pub fn con_prioridad(mut self, prioridad: i32) -> Self {
        self.prioridad = Some(prioridad);
        self
    }
}

/// Filtro de listado de la cola.
#[derive(Clone, Debug, Default)]
pub struct FiltroCola {
    /// Only messages from this session (if not set, all).
    pub sesion: Option<String>,
    /// Tope de filas (0 = sin tope).
    pub limite: usize,
}

// ── La cola ───────────────────────────────────────────────────────────────

/// The message queue for one or more sessions.
///
/// It is a **pure** model: it does not touch the puck or the net.  All I/O lives in
/// [`Cola::guarda`]/[`Cola::carga`] y en [`BusEventos`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cola {
    /// The messages, **in queue order** (the first one is the one that comes out).
    mensajes: Vec<Mensaje>,
    /// Known sessions: a session that is not here does not exist.
    sesiones: Vec<String>,
    /// History of changes (audit; OUR decision, see header).
    historial: Vec<Evento>,
    /// Contador de mensajes (ids y orden de llegada).
    contador: u64,
    /// Contador de eventos del historial.
    secuencia: u64,
}

/// Queue order: first the **redirected** (take the turn), then
/// prioridad (mayor primero) y, a igualdad, por orden de llegada.
fn cmp_mensajes(a: &Mensaje, b: &Mensaje) -> Ordering {
    b.dirigido
        .cmp(&a.dirigido)
        .then(b.prioridad.cmp(&a.prioridad))
        .then(a.llegada.cmp(&b.llegada))
}

impl Cola {
    /// Cola vacía (sin sesiones y sin mensajes).
    pub fn nueva() -> Self {
        Cola::default()
    }

    /// Queue with sessions that already exist.
    pub fn con_sesiones(sesiones: &[&str]) -> Self {
        let mut c = Cola::nueva();
        for s in sesiones {
            c.registrar_sesion(s);
        }
        c
    }

    /// Registra una sesión.  Devuelve `false` si ya estaba (no duplica).
    pub fn registrar_sesion(&mut self, sesion: &str) -> bool {
        if self.sesion_existe(sesion) {
            return false;
        }
        self.sesiones.push(sesion.to_string());
        true
    }

    /// Does that session exist?
    pub fn sesion_existe(&self, sesion: &str) -> bool {
        self.sesiones.iter().any(|s| s == sesion)
    }

    /// Las sesiones conocidas.
    pub fn sesiones(&self) -> &[String] {
        &self.sesiones
    }

    /// All messages (queued and not).
    pub fn mensajes(&self) -> &[Mensaje] {
        &self.mensajes
    }

    /// El historial de cambios.
    pub fn historial(&self) -> &[Evento] {
        &self.historial
    }

    /// How many messages are **online**.
    pub fn total(&self) -> usize {
        self.mensajes
            .iter()
            .filter(|m| m.estado == EstadoMensaje::Encolado)
            .count()
    }

    /// One message per id (queued or not).
    pub fn buscar(&self, id: &str) -> Option<&Mensaje> {
        self.mensajes.iter().find(|m| m.id == id)
    }

    // ── Encolar ───────────────────────────────────────────────────────────

    /// Encola un mensaje.
    ///
    /// The message enters **at the end of its priority band**: if there is
    /// messages with higher priority in front, the new one is placed behind
    /// they; at equal priority, behind those that were already there (FIFO).
    ///
    /// Errores: [`ErrorCola::SesionDesconocida`] si la sesión no existe y
    /// [`ErrorCola::MensajeDuplicado`] si el id ya está encolado.
    pub fn encolar(
        &mut self,
        peticion: PeticionEncolar,
        ahora_s: u64,
    ) -> Result<Mensaje, ErrorCola> {
        if !self.sesion_existe(&peticion.sesion) {
            return Err(ErrorCola::SesionDesconocida {
                sesion: peticion.sesion.clone(),
            });
        }
        self.contador += 1;
        let id = match peticion.id.as_deref().map(str::trim) {
            Some(i) if !i.is_empty() => i.to_string(),
            _ => format!("m-{:06}", self.contador),
        };
        if self.mensajes.iter().any(|m| m.id == id) {
            return Err(ErrorCola::MensajeDuplicado { id });
        }
        let mensaje = Mensaje {
            id: id.clone(),
            sesion: peticion.sesion.clone(),
            texto: peticion.texto,
            estado: EstadoMensaje::Encolado,
            prioridad: peticion.prioridad,
            dirigido: false,
            posicion: 0,
            llegada: self.contador,
            creado_s: ahora_s,
            actualizado_s: ahora_s,
            motivo: Some("mensaje encolado".to_string()),
        };
        self.mensajes.push(mensaje);
        self.ordena();
        let mensaje = match self.mensajes.iter().find(|m| m.id == id) {
            Some(m) => m.clone(),
            None => return Err(ErrorCola::MensajeDesconocido { id }),
        };
        self.registra(
            &mensaje,
            Accion::Encolado,
            &format!("prioridad {}", mensaje.prioridad),
            ahora_s,
        );
        Ok(mensaje)
    }

    // ── Listar ────────────────────────────────────────────────────────────

    /// Lists messages **inline**, in queue order.
    ///
    /// Devuelve [`ErrorCola::ColaVacia`] si no hay nada que listar (ni
    /// messages that match that filter).
    pub fn listar(&self, filtro: &FiltroCola) -> Result<Vec<Mensaje>, ErrorCola> {
        if let Some(s) = &filtro.sesion {
            if !self.sesion_existe(s) {
                return Err(ErrorCola::SesionDesconocida { sesion: s.clone() });
            }
        }
        let mut out: Vec<Mensaje> = self
            .mensajes
            .iter()
            .filter(|m| m.estado == EstadoMensaje::Encolado)
            .filter(|m| match &filtro.sesion {
                Some(s) => &m.sesion == s,
                None => true,
            })
            .cloned()
            .collect();
        if filtro.limite > 0 && out.len() > filtro.limite {
            out.truncate(filtro.limite);
        }
        if out.is_empty() {
            return Err(ErrorCola::ColaVacia);
        }
        Ok(out)
    }

    /// The next message in a session, **without** consuming it.
    pub fn siguiente(&self, sesion: &str) -> Result<Mensaje, ErrorCola> {
        if !self.sesion_existe(sesion) {
            return Err(ErrorCola::SesionDesconocida {
                sesion: sesion.to_string(),
            });
        }
        self.mensajes
            .iter()
            .find(|m| m.sesion == sesion && m.estado == EstadoMensaje::Encolado)
            .cloned()
            .ok_or(ErrorCola::ColaVacia)
    }

    // ── Actualizar ────────────────────────────────────────────────────────

    /// Updates a queued message (its text and/or its priority).
    ///
    /// The message is **not lost**: it preserves its id, its session, its moment of
    /// creation and its text if not changed.  What can change is your
    /// posición en la cola (si cambia la prioridad).
    ///
    /// Errores: [`ErrorCola::MensajeDesconocido`],
    /// [`ErrorCola::MensajeYaConsumido`] y [`ErrorCola::MensajeNoEditable`].
    pub fn actualizar(
        &mut self,
        peticion: PeticionActualizar,
        ahora_s: u64,
    ) -> Result<Mensaje, ErrorCola> {
        let PeticionActualizar {
            id,
            texto,
            prioridad,
        } = peticion;
        {
            let mensaje = self
                .mensajes
                .iter_mut()
                .find(|m| m.id == id)
                .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.clone() })?;
            if mensaje.estado == EstadoMensaje::Consumido {
                return Err(ErrorCola::MensajeYaConsumido { id });
            }
            if mensaje.estado.es_terminal() {
                return Err(ErrorCola::MensajeNoEditable {
                    id,
                    estado: mensaje.estado,
                });
            }
            let mut motivos: Vec<String> = Vec::new();
            if let Some(t) = texto {
                mensaje.texto = t;
                motivos.push("texto actualizado".to_string());
            }
            if let Some(p) = prioridad {
                if p != mensaje.prioridad {
                    mensaje.prioridad = p;
                    motivos.push(format!("prioridad {}", p));
                }
            }
            if motivos.is_empty() {
                motivos.push("sin cambios".to_string());
            }
            mensaje.actualizado_s = ahora_s;
            mensaje.motivo = Some(motivos.join("; "));
        }
        self.ordena();
        let mensaje = self
            .mensajes
            .iter()
            .find(|m| m.id == id)
            .cloned()
            .ok_or(ErrorCola::MensajeDesconocido { id })?;
        let motivo = mensaje.motivo.clone().unwrap_or_default();
        self.registra(&mensaje, Accion::Actualizado, &motivo, ahora_s);
        Ok(mensaje)
    }

    // ── Borrar ────────────────────────────────────────────────────────────

    /// Borra un mensaje encolado.
    ///
    /// The message **does not leave a trace in the queue** (disappears from it), but
    /// **sí** en el historial: queda el evento `eliminado` con su motivo.
    /// That trace is OUR decision (see the header): the history does not
    /// It is measured at the reference.
    ///
    /// Errores: [`ErrorCola::MensajeDesconocido`],
    /// [`ErrorCola::MensajeYaConsumido`] y [`ErrorCola::MensajeNoEditable`].
    pub fn borrar(&mut self, id: &str, ahora_s: u64) -> Result<Mensaje, ErrorCola> {
        let indice = self
            .mensajes
            .iter()
            .position(|m| m.id == id)
            .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })?;
        // No indexing: if the message is not there (or is no longer there), it is an error
        // typed, never a panic.
        let estado = match self.mensajes.get(indice) {
            Some(m) => m.estado,
            None => return Err(ErrorCola::MensajeDesconocido { id: id.to_string() }),
        };
        if estado == EstadoMensaje::Consumido {
            return Err(ErrorCola::MensajeYaConsumido { id: id.to_string() });
        }
        if estado.es_terminal() {
            return Err(ErrorCola::MensajeNoEditable {
                id: id.to_string(),
                estado,
            });
        }
        let mut mensaje = match self.mensajes.get(indice).cloned() {
            Some(m) => m,
            None => return Err(ErrorCola::MensajeDesconocido { id: id.to_string() }),
        };
        self.mensajes.remove(indice);
        mensaje.estado = EstadoMensaje::Cancelado;
        mensaje.posicion = 0;
        mensaje.actualizado_s = ahora_s;
        mensaje.motivo = Some("borrado de la cola".to_string());
        self.renumera();
        self.registra(&mensaje, Accion::Eliminado, "borrado de la cola", ahora_s);
        Ok(mensaje)
    }

    // ── Redirigir ("steer") ──────────────────────────────────────────────

    /// Redirects a queued message: changes its priority and puts it
    /// **delante** (toma el turno).
    ///
    /// The message is **not lost**: it retains its id, its session, its text and its
    /// moment of creation; they only change their priority, their position and the
    /// motivo.
    ///
    /// Errores: [`ErrorCola::MensajeDesconocido`],
    /// [`ErrorCola::MensajeYaConsumido`] y [`ErrorCola::MensajeNoEditable`].
    pub fn redirigir(
        &mut self,
        id: &str,
        prioridad: i32,
        ahora_s: u64,
    ) -> Result<Mensaje, ErrorCola> {
        let indice = self
            .mensajes
            .iter()
            .position(|m| m.id == id)
            .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })?;
        let estado = match self.mensajes.get(indice) {
            Some(m) => m.estado,
            None => return Err(ErrorCola::MensajeDesconocido { id: id.to_string() }),
        };
        if estado == EstadoMensaje::Consumido {
            return Err(ErrorCola::MensajeYaConsumido { id: id.to_string() });
        }
        if estado.es_terminal() {
            return Err(ErrorCola::MensajeNoEditable {
                id: id.to_string(),
                estado,
            });
        }
        {
            // No indexing: if it is not there, it is a typo (not a panic).
            let mensaje = self
                .mensajes
                .iter_mut()
                .find(|m| m.id == id)
                .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })?;
            mensaje.prioridad = prioridad;
            mensaje.dirigido = true;
            mensaje.actualizado_s = ahora_s;
            mensaje.motivo = Some(format!("redirigido al frente (prioridad {})", prioridad));
        }
        self.ordena();
        let mensaje = self
            .mensajes
            .iter()
            .find(|m| m.id == id)
            .cloned()
            .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })?;
        let motivo = mensaje.motivo.clone().unwrap_or_default();
        self.registra(&mensaje, Accion::Redirigido, &motivo, ahora_s);
        Ok(mensaje)
    }

    // ── Consumir / fallar / cancelar ──────────────────────────────────────

    /// Consumes (delivers) the first queued message of a session.
    ///
    /// El mensaje pasa a `consumido` (deja de estar en línea) pero su
    /// record is preserved: that's why touching it again gives the typed error
    /// [`ErrorCola::MensajeYaConsumido`] y no "no existe".
    ///
    /// Errores: [`ErrorCola::SesionDesconocida`] y [`ErrorCola::ColaVacia`].
    pub fn consumir(&mut self, sesion: &str, ahora_s: u64) -> Result<Mensaje, ErrorCola> {
        if !self.sesion_existe(sesion) {
            return Err(ErrorCola::SesionDesconocida {
                sesion: sesion.to_string(),
            });
        }
        let indice = self
            .mensajes
            .iter()
            .position(|m| m.sesion == sesion && m.estado == EstadoMensaje::Encolado)
            .ok_or(ErrorCola::ColaVacia)?;
        let mut mensaje = match self.mensajes.get(indice).cloned() {
            Some(m) => m,
            None => return Err(ErrorCola::ColaVacia),
        };
        mensaje.estado = EstadoMensaje::Consumido;
        mensaje.posicion = 0;
        mensaje.actualizado_s = ahora_s;
        mensaje.motivo = Some(format!("entregado a la sesión {}", sesion));
        if let Some(slot) = self.mensajes.get_mut(indice) {
            *slot = mensaje.clone();
        }
        self.renumera();
        let motivo = format!("entregado a la sesión {}", sesion);
        self.registra(&mensaje, Accion::Consumido, &motivo, ahora_s);
        Ok(mensaje)
    }

    /// Mark message delivery as failed (reason is saved).
    pub fn fallar(&mut self, id: &str, motivo: &str, ahora_s: u64) -> Result<Mensaje, ErrorCola> {
        self.cambia_estado(id, EstadoMensaje::Fallido, motivo, Accion::Fallido, ahora_s)
    }

    /// Removes a message from the queue without consuming it (the record is preserved).
    pub fn cancelar(&mut self, id: &str, motivo: &str, ahora_s: u64) -> Result<Mensaje, ErrorCola> {
        self.cambia_estado(
            id,
            EstadoMensaje::Cancelado,
            motivo,
            Accion::Cancelado,
            ahora_s,
        )
    }

    /// Cambio de estado terminal (consumido/fallido/cancelado).
    fn cambia_estado(
        &mut self,
        id: &str,
        estado: EstadoMensaje,
        motivo: &str,
        accion: Accion,
        ahora_s: u64,
    ) -> Result<Mensaje, ErrorCola> {
        let indice = self
            .mensajes
            .iter()
            .position(|m| m.id == id)
            .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })?;
        let estado_actual = match self.mensajes.get(indice) {
            Some(m) => m.estado,
            None => return Err(ErrorCola::MensajeDesconocido { id: id.to_string() }),
        };
        if estado_actual == EstadoMensaje::Consumido {
            return Err(ErrorCola::MensajeYaConsumido { id: id.to_string() });
        }
        if estado_actual.es_terminal() {
            return Err(ErrorCola::MensajeNoEditable {
                id: id.to_string(),
                estado: estado_actual,
            });
        }
        let mut mensaje = match self.mensajes.get(indice).cloned() {
            Some(m) => m,
            None => return Err(ErrorCola::MensajeDesconocido { id: id.to_string() }),
        };
        mensaje.estado = estado;
        mensaje.posicion = 0;
        mensaje.actualizado_s = ahora_s;
        mensaje.motivo = Some(motivo.to_string());
        if let Some(slot) = self.mensajes.get_mut(indice) {
            *slot = mensaje.clone();
        }
        self.renumera();
        self.registra(&mensaje, accion, motivo, ahora_s);
        Ok(mensaje)
    }

    // ── Internos ──────────────────────────────────────────────────────────

    /// Sort the queue and renumber the positions.
    fn ordena(&mut self) {
        self.mensajes.sort_by(cmp_mensajes);
        self.renumera();
    }

    /// Renumbers positions **inline** (1 = first).
    fn renumera(&mut self) {
        let mut posicion = 0usize;
        for mensaje in self.mensajes.iter_mut() {
            if mensaje.estado == EstadoMensaje::Encolado {
                posicion += 1;
                mensaje.posicion = posicion;
            } else {
                mensaje.posicion = 0;
            }
        }
    }

    /// Record an event in history.
    fn registra(&mut self, mensaje: &Mensaje, accion: Accion, motivo: &str, ahora_s: u64) {
        self.secuencia += 1;
        self.historial.push(Evento {
            seq: self.secuencia,
            mensaje_id: mensaje.id.clone(),
            sesion: mensaje.sesion.clone(),
            accion,
            motivo: motivo.to_string(),
            momento_s: ahora_s,
        });
        // MEASURED (2026-12-12, the audit): the history grew without limit and
        // a long session took the daemon to the RSS that lmkd kills on the
        // phone.  The oldest events are dropped beyond the cap; the QUEUE
        // itself (self.mensajes) is NOT capped: it holds messages that are
        // not delivered yet and dropping one would lose data.
        const HISTORIAL_MAX: usize = 10_000;
        if self.historial.len() > HISTORIAL_MAX {
            let exceso = self.historial.len() - HISTORIAL_MAX;
            self.historial.drain(..exceso);
        }
    }

    // ── E/S (fina) ────────────────────────────────────────────────────────

    /// The **information update** of the queue.
    ///
    /// MEASURED: la cola de envío se lee de `messages_in_queued`
    /// (`docs/RE_ACP.md:331`), so that is the field that carries the list.
    pub fn info(&self) -> Value {
        let encolados: Vec<Value> = self
            .mensajes
            .iter()
            .filter(|m| m.estado == EstadoMensaje::Encolado)
            .map(|m| m.a_json())
            .collect();
        json!({
            "ok": true,
            "messages_in_queued": encolados,
            "total": encolados.len(),
            "sessions": self.sesiones,
        })
    }

    /// Saves the queue in a JSON file, **atomically** and hardened.
    ///
    /// OUR decision: the reference carries the tail in the protocol, not in a
    /// file (see header).
    ///
    /// The pattern is correct for a state file: you write a
    /// **staging** en el MISMO directorio, se volca a disco (`fsync`) y se
    /// renown about destiny.  The `rename` is atomic (POSIX) ⇒ a
    /// The reader sees the old file or the new one, never one halfway; and if something
    /// fails before renaming, destination retains its contents
    /// anterior.
    ///
    /// # Errors
    ///
    /// Devuelve [`ErrorEcs`] tipado: `Directorio`, `Creacion`, `Escritura`,
    /// `Sincronizacion` o `Renombrado`, cada uno con su causa original.
    pub fn guarda(&self, ruta: &Path) -> Result<(), ErrorEcs> {
        let texto = serde_json::to_string_pretty(self).map_err(|e| ErrorEcs::Formato {
            ruta: ruta.display().to_string(),
            detalle: e.to_string(),
        })?;
        escribe_atomico(ruta, texto.as_bytes())
    }

    /// Load the queue of a JSON file.  If the file does not exist, queue
    /// empty (not an error: the queue starts empty).
    ///
    /// Hardening: on Unix the file is opened with `O_NOFOLLOW`, so
    /// un enlace simbólico en la ruta da [`ErrorEcs::Simbolo`] en vez de
    /// read the file it points to.
    ///
    /// # Errors
    ///
    /// Devuelve [`ErrorEcs`]: `Lectura` (no se pudo abrir o leer),
    /// `Simbolo` (la ruta es un enlace) o `Formato` (el contenido no es una
    /// cola).
    pub fn carga(ruta: &Path) -> Result<Cola, ErrorEcs> {
        let mut opciones = OpenOptions::new();
        opciones.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opciones.custom_flags(libc::O_NOFOLLOW);
        }
        let mut fichero = match opciones.open(ruta) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Cola::nueva()),
            Err(e) if es_enlace_simbolico(&e) => {
                return Err(ErrorEcs::Simbolo {
                    ruta: ruta.display().to_string(),
                })
            }
            Err(e) => {
                return Err(ErrorEcs::Lectura {
                    ruta: ruta.display().to_string(),
                    causa: e,
                })
            }
        };
        let mut texto = String::new();
        fichero
            .read_to_string(&mut texto)
            .map_err(|e| ErrorEcs::Lectura {
                ruta: ruta.display().to_string(),
                causa: e,
            })?;
        serde_json::from_str(&texto).map_err(|e| ErrorEcs::Formato {
            ruta: ruta.display().to_string(),
            detalle: e.to_string(),
        })
    }

    /// Publish **new** events to the bus (those with `seq` greater than
    /// `desde_seq`) y devuelve cuántos publicó.
    ///
    /// # Errors
    ///
    /// Devuelve [`ErrorEcs::Bus`] si el bus no pudo registrar algún evento.
    pub fn publica(&self, bus: &mut dyn BusEventos, desde_seq: u64) -> Result<usize, ErrorEcs> {
        let nuevos: Vec<Evento> = self
            .historial
            .iter()
            .filter(|e| e.seq > desde_seq)
            .cloned()
            .collect();
        for evento in &nuevos {
            bus.registra(evento)?;
        }
        Ok(nuevos.len())
    }
}

// ── E/S a disco (endurecida, sin `unsafe`) ────────────────────────────────

/// Queue file permissions: only its owner reads and writes it
/// (`0600`).  The queue can carry message text.
///
/// Outside of Unix they are not used (the permissions are set by the `umask`), so
/// there the constant is not used.
#[cfg_attr(not(unix), allow(dead_code))]
const PERMISOS_COLA: u32 = 0o600;

/// Counter so that each staging has a different name.
static CONTADOR_STAGING: AtomicU64 = AtomicU64::new(0);

/// Does this I/O error mean "the path is a symbolic link"?
///
/// MEASURED: with `O_NOFOLLOW`, `open(2)` fails with `ELOOP` when last
/// path component is a symbolic link
/// (<https://www.man7.org/linux/man-pages/man2/open.2.html>).
///
/// `ErrorKind::FilesystemLoop` **does not** work here: it is still an API
/// inestable (`io_error_more`, <https://github.com/rust-lang/rust/issues/130188>),
/// so the raw system error is compared.
#[cfg(unix)]
fn es_enlace_simbolico(causa: &std::io::Error) -> bool {
    causa.raw_os_error() == Some(libc::ELOOP)
}

/// Fuera de Unix no hay `O_NOFOLLOW`: nunca se detecta un enlace.
#[cfg(not(unix))]
fn es_enlace_simbolico(_causa: &std::io::Error) -> bool {
    false
}

/// The name of the staging file, in the **same directory** as the
/// destino (obligatorio: un `rename` entre sistemas de ficheros distintos no
/// es atómico, falla).
fn staging_para(ruta: &Path) -> PathBuf {
    let nombre = ruta
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "cola".to_string());
    let unico = CONTADOR_STAGING.fetch_add(1, AtomicOrdering::Relaxed);
    let dir = directorio_de(ruta);
    dir.join(format!(".{}.{}.{}.tmp", nombre, std::process::id(), unico))
}

/// El directorio que contiene a `ruta` (o `"."` si no tiene).
fn directorio_de(ruta: &Path) -> &Path {
    match ruta.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}

/// Escribe `contenido` en `ruta` de forma **atómica** y endurecida.
///
/// The pattern (the correct one for a state file): staging in the same
/// directorio* → `fsync` → `rename` sobre el destino → (Unix) `fsync` del
/// directorio.  El `rename` es atómico (POSIX) ⇒ nunca hay un fichero a
/// socks; and if something fails before, the destination preserves its content.
///
/// Endurecimiento, **todo sin `unsafe`**:
///
/// * el staging se crea con `create_new` (`O_CREAT|O_EXCL`): es atómico y no
///   sigue enlaces simbólicos (POSIX lo exige para `O_CREAT|O_EXCL`);
/// * en Unix, además `O_NOFOLLOW` y permisos `0600`;
/// * if something fails, the staging is deleted and the destination is not touched.
///
/// # Errors
///
/// Devuelve [`ErrorEcs`] con la variante y la causa que corresponde.
fn escribe_atomico(ruta: &Path, contenido: &[u8]) -> Result<(), ErrorEcs> {
    let dir = directorio_de(ruta);
    fs::create_dir_all(dir).map_err(|e| ErrorEcs::Directorio {
        ruta: dir.display().to_string(),
        causa: e,
    })?;
    let staging = staging_para(ruta);
    let resultado = (|| -> Result<(), ErrorEcs> {
        let mut opciones = OpenOptions::new();
        opciones.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opciones.mode(PERMISOS_COLA);
            opciones.custom_flags(libc::O_NOFOLLOW);
        }
        let mut fichero = opciones.open(&staging).map_err(|e| ErrorEcs::Creacion {
            ruta: staging.display().to_string(),
            causa: e,
        })?;
        fichero
            .write_all(contenido)
            .map_err(|e| ErrorEcs::Escritura {
                ruta: staging.display().to_string(),
                causa: e,
            })?;
        fichero.sync_all().map_err(|e| ErrorEcs::Sincronizacion {
            ruta: staging.display().to_string(),
            causa: e,
        })?;
        fs::rename(&staging, ruta).map_err(|e| ErrorEcs::Renombrado {
            ruta: ruta.display().to_string(),
            causa: e,
        })
    })();
    if resultado.is_err() {
        // Staging should not be left lying around.
        let _ = fs::remove_file(&staging);
        return resultado;
    }
    // Durability: the `rename` is an update to the *directory*; without
    // overturn it, a power outage can lose the replacement (the file
    // old man reappears).  It's a better effort: the `rename` is already done and not
    // se puede deshacer.
    #[cfg(unix)]
    {
        if let Ok(fichero_dir) = fs::File::open(dir) {
            let _ = fichero_dir.sync_all();
        }
    }
    resultado
}

// ── The bus (the socket for the actual bus) ─────────────────────────────────

/// Event port: where changes come out of the queue.
///
/// It is **a single method** on purpose: root implements it on the bus that
/// there are already (`service_bus.rs` or the board events `board.rs`) untouched
/// this module.
pub trait BusEventos {
    /// Registers an event from the queue.
    ///
    /// # Errors
    ///
    /// Devuelve [`ErrorEcs::Bus`] si el bus no pudo con el evento.  El root
    /// lo envuelve con [`ErrorEcs::bus`].
    fn registra(&mut self, evento: &Evento) -> Result<(), ErrorEcs>;
}

/// Memory bus: saves events (for tests and inspection).
#[derive(Clone, Debug, Default)]
pub struct BusEnMemoria {
    /// Los eventos registrados, en orden.
    pub eventos: Vec<Evento>,
}

impl BusEventos for BusEnMemoria {
    fn registra(&mut self, evento: &Evento) -> Result<(), ErrorEcs> {
        self.eventos.push(evento.clone());
        Ok(())
    }
}

/// File bus: an NDJSON journal (one line per event), like those in
/// repo.
///
/// Endurecimiento: en Unix el journal se abre con `O_NOFOLLOW` (un enlace
/// simbólico da [`ErrorEcs::Simbolo`]) y se crea con permisos `0600` (el
/// journal carries the text of the messages).
#[derive(Clone, Debug)]
pub struct BusNdjson {
    /// Journal file.
    pub ruta: PathBuf,
}

impl BusNdjson {
    /// Journal en `ruta`.
    pub fn new(ruta: &Path) -> Self {
        BusNdjson {
            ruta: ruta.to_path_buf(),
        }
    }
}

impl BusEventos for BusNdjson {
    fn registra(&mut self, evento: &Evento) -> Result<(), ErrorEcs> {
        let dir = directorio_de(&self.ruta);
        fs::create_dir_all(dir).map_err(|e| ErrorEcs::Directorio {
            ruta: dir.display().to_string(),
            causa: e,
        })?;
        let mut opciones = OpenOptions::new();
        opciones.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opciones.mode(PERMISOS_COLA);
            opciones.custom_flags(libc::O_NOFOLLOW);
        }
        let mut fichero = match opciones.open(&self.ruta) {
            Ok(f) => f,
            Err(e) if es_enlace_simbolico(&e) => {
                return Err(ErrorEcs::Simbolo {
                    ruta: self.ruta.display().to_string(),
                })
            }
            Err(e) => {
                return Err(ErrorEcs::Escritura {
                    ruta: self.ruta.display().to_string(),
                    causa: e,
                })
            }
        };
        let linea = serde_json::to_string(evento).map_err(|e| ErrorEcs::Formato {
            ruta: self.ruta.display().to_string(),
            detalle: e.to_string(),
        })?;
        writeln!(fichero, "{}", linea).map_err(|e| ErrorEcs::Escritura {
            ruta: self.ruta.display().to_string(),
            causa: e,
        })
    }
}

// ── Capacidades (opt-in) ──────────────────────────────────────────────────

/// What the client has stated it extends.
///
/// MEASURED: capabilities are **opt-in**; the agent only announces what the
/// client requests (`docs/RE_ACP.md:320`).  This module has **its own** game
/// de capacidades para no depender de `subagentes.rs`: el root construye las
/// two from the same `_meta` of the `initialize`.
#[derive(Clone, Debug, Default)]
pub struct Capacidades {
    declaradas: BTreeSet<String>,
}

impl Capacidades {
    /// Without anything declared (nothing is announced).
    pub fn nueva() -> Self {
        Capacidades::default()
    }

    /// Declara una capacidad.  Devuelve `false` si ya estaba.
    pub fn declara(&mut self, capacidad: &str) -> bool {
        self.declaradas.insert(capacidad.to_string())
    }

    /// Has the customer declared this capability?
    pub fn pide(&self, capacidad: &str) -> bool {
        self.declaradas.contains(capacidad)
    }

    /// Las capacidades declaradas (ordenadas).
    pub fn declaradas(&self) -> Vec<String> {
        self.declaradas.iter().cloned().collect()
    }

    /// Lee las declaraciones de un `_meta` de ACP.
    ///
    /// Acepta las dos formas: una clave por capacidad (`{"mdaemon/queue":
    /// true}`) y una lista (`{"capacidades": ["mdaemon/queue"]}`).
    pub fn desde_meta(meta: &Value) -> Self {
        let mut c = Capacidades::nueva();
        if let Some(obj) = meta.as_object() {
            for (clave, valor) in obj {
                if clave == "capacidades" || clave == "capabilities" {
                    if let Some(lista) = valor.as_array() {
                        for entrada in lista {
                            if let Some(s) = entrada.as_str() {
                                c.declara(s);
                            }
                        }
                    }
                } else if valor.as_bool() == Some(true) {
                    c.declara(clave);
                }
            }
        }
        c
    }
}

// ── Extensions (registered by root) ────────────────────────────────────

/// The **own** extensions proposed by this module.
///
/// Devuelve la lista `(método, para qué)`; el root la convierte en
/// `protocol_acp::Extension { namespace: "mdaemon", metodo, para_que }` (ver
/// `rust-core/src/protocol_acp.rs`).  Se devuelve una lista **propia** (sin
/// crate types) so that this module does not depend on anything.
impl Cola {
    /// The **COMPLETE** status of the queue in JSON (what is persisted).
    ///
    /// MEASURED (2026-11-28): the `a_json` of each message is the format of the
    /// API (no lleva `dirigido` ni `llegada`, que son internos), asi que
    /// To persist, the entire state is serialized with serde, which if the
    /// carry.  Without this, reloading the queue would lose the redirection and
    /// el orden estable.
    pub fn estado_json(&self) -> Value {
        json!({
            "version": 1,
            "mensajes": self.mensajes,
            "sesiones": self.sesiones,
            "historial": self.historial,
            "contador": self.contador,
            "secuencia": self.secuencia,
        })
    }

    /// Read the full status of the queue.
    ///
    /// El error es un `String` (no un `ErrorCola`): esto es la CAPA DE
    /// PERSISTENCE (I/O), not the queue logic, which does have errors
    /// tipados.
    pub fn desde_json(v: &Value) -> Result<Cola, String> {
        let leer = |clave: &str| v.get(clave).cloned().unwrap_or(Value::Null);
        let mensajes: Vec<Mensaje> = serde_json::from_value(leer("mensajes"))
            .map_err(|e| format!("cola: mensajes ilegibles: {e}"))?;
        let sesiones: Vec<String> = serde_json::from_value(leer("sesiones"))
            .map_err(|e| format!("cola: sesiones ilegibles: {e}"))?;
        let historial: Vec<Evento> = serde_json::from_value(leer("historial"))
            .map_err(|e| format!("cola: historial ilegible: {e}"))?;
        Ok(Cola {
            mensajes,
            sesiones,
            historial,
            contador: v.get("contador").and_then(|x| x.as_u64()).unwrap_or(0),
            secuencia: v.get("secuencia").and_then(|x| x.as_u64()).unwrap_or(0),
        })
    }
}

pub fn extensiones() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "queue/list",
            "listar los mensajes encolados de una sesión (actualización de información de la cola)",
        ),
        ("queue/enqueue", "encolar un mensaje para una sesión"),
        (
            "queue/update",
            "cambiar el texto o la prioridad de un mensaje encolado",
        ),
        (
            "queue/delete",
            "borrar un mensaje encolado (queda la traza en el historial)",
        ),
        (
            "queue/steer",
            "redirigir un mensaje ya encolado al frente de la cola",
        ),
    ]
}

/// Methods that are advertised to a client that has declared
/// [`CAPACIDAD_COLA`].  Sin declaración, **no** se anuncia nada.
pub fn anuncios(capacidades: &Capacidades) -> Vec<(&'static str, &'static str)> {
    if capacidades.pide(CAPACIDAD_COLA) {
        extensiones()
    } else {
        Vec::new()
    }
}

// ── The dispatcher (the thin layer that root plugs in) ─────────────────────

/// The actions that this module knows how to do.
pub const ACCIONES: &[&str] = &["listar", "encolar", "actualizar", "borrar", "redirigir"];

/// Execute an action on the queue.
///
/// It is the thin layer: it receives the action and its parameters in JSON and returns the
/// mismo JSON (`{"ok": true, ...}` o el error tipado).  El root la engancha
/// tal cual a `mdaemon/queue/*` o a la tool MCP.
pub fn opera(
    cola: &mut Cola,
    accion: &str,
    params: &Value,
    ahora_s: u64,
) -> Result<Value, ErrorCola> {
    match accion {
        "listar" => {
            let filtro = filtro_desde_json(params);
            let lista = cola.listar(&filtro)?;
            let mensajes: Vec<Value> = lista.iter().map(|m| m.a_json()).collect();
            Ok(json!({
                "ok": true,
                "messages_in_queued": mensajes,
                "total": lista.len(),
            }))
        }
        "encolar" => {
            let peticion = peticion_desde_json(params)?;
            let mensaje = cola.encolar(peticion, ahora_s)?;
            Ok(json!({ "ok": true, "message": mensaje.a_json() }))
        }
        "actualizar" => {
            let peticion = peticion_actualizar_desde_json(params)?;
            let mensaje = cola.actualizar(peticion, ahora_s)?;
            Ok(json!({ "ok": true, "message": mensaje.a_json() }))
        }
        "borrar" => {
            let id = texto_obligatorio(params, "id")?;
            let mensaje = cola.borrar(&id, ahora_s)?;
            Ok(json!({ "ok": true, "message": mensaje.a_json() }))
        }
        "redirigir" => {
            let id = texto_obligatorio(params, "id")?;
            let prioridad = params.get("priority").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let mensaje = cola.redirigir(&id, prioridad, ahora_s)?;
            Ok(json!({ "ok": true, "message": message_json(&mensaje) }))
        }
        otro => Err(ErrorCola::AccionDesconocida {
            accion: otro.to_string(),
        }),
    }
}

/// The message in JSON (dispatcher's helper).
fn message_json(mensaje: &Mensaje) -> Value {
    mensaje.a_json()
}

/// Lee un campo de texto obligatorio.
fn texto_obligatorio(params: &Value, campo: &str) -> Result<String, ErrorCola> {
    params
        .get(campo)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| ErrorCola::PeticionIncompleta {
            campo: campo.to_string(),
        })
}

/// The listing filter, from JSON.
fn filtro_desde_json(params: &Value) -> FiltroCola {
    FiltroCola {
        sesion: params
            .get("session_id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        limite: params.get("limit").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
    }
}

/// The queuing request, from JSON.
fn peticion_desde_json(params: &Value) -> Result<PeticionEncolar, ErrorCola> {
    let sesion = texto_obligatorio(params, "session_id")?;
    let texto = texto_obligatorio(params, "text")?;
    let prioridad = params.get("priority").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let id = params
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    Ok(PeticionEncolar {
        sesion,
        texto,
        prioridad,
        id,
    })
}

/// The update request, from JSON.
fn peticion_actualizar_desde_json(params: &Value) -> Result<PeticionActualizar, ErrorCola> {
    let id = texto_obligatorio(params, "id")?;
    let texto = params
        .get("text")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let prioridad = params
        .get("priority")
        .and_then(|v| v.as_i64())
        .map(|v| v as i32);
    Ok(PeticionActualizar {
        id,
        texto,
        prioridad,
    })
}

/// The current epoch (for the dispatcher).
pub fn ahora_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// =============================================================================
// TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Single session queue with three messages.
    fn cola_de_prueba() -> Cola {
        let mut cola = Cola::con_sesiones(&["s1"]);
        cola.encolar(PeticionEncolar::nueva("s1", "hola"), 10)
            .unwrap();
        cola.encolar(PeticionEncolar::nueva("s1", "qué tal"), 20)
            .unwrap();
        cola.encolar(PeticionEncolar::nueva("s1", "adios"), 30)
            .unwrap();
        cola
    }

    #[test]
    fn encolar_y_listar_mantiene_el_orden() {
        let cola = cola_de_prueba();
        let lista = cola.listar(&FiltroCola::default()).unwrap();
        assert_eq!(lista.len(), 3);
        assert_eq!(lista[0].texto, "hola");
        assert_eq!(lista[1].texto, "qué tal");
        assert_eq!(lista[2].texto, "adios");
        // The positions are 1, 2, 3 (in line, in queue order).
        assert_eq!(lista[0].posicion, 1);
        assert_eq!(lista[2].posicion, 3);
        assert_eq!(cola.total(), 3);
    }

    #[test]
    fn la_prioridad_manda_al_encolar() {
        let mut cola = Cola::con_sesiones(&["s1"]);
        cola.encolar(PeticionEncolar::nueva("s1", "normal"), 1)
            .unwrap();
        cola.encolar(PeticionEncolar::nueva("s1", "urgente").con_prioridad(9), 2)
            .unwrap();
        let lista = cola.listar(&FiltroCola::default()).unwrap();
        assert_eq!(lista[0].texto, "urgente");
        assert_eq!(lista[1].texto, "normal");
    }

    #[test]
    fn actualizar_no_pierde_el_mensaje() {
        let mut cola = cola_de_prueba();
        let id = cola.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        let actualizado = cola
            .actualizar(
                PeticionActualizar::nueva(&id).con_texto("hola de nuevo"),
                50,
            )
            .unwrap();
        // The message is still in the queue, with its id and session.
        assert_eq!(actualizado.id, id);
        assert_eq!(actualizado.sesion, "s1");
        assert_eq!(actualizado.texto, "hola de nuevo");
        assert_eq!(
            actualizado.creado_s, 10,
            "no se pierde el momento de creación"
        );
        let lista = cola.listar(&FiltroCola::default()).unwrap();
        assert_eq!(lista.len(), 3);
        assert!(lista
            .iter()
            .any(|m| m.id == id && m.texto == "hola de nuevo"));
    }

    #[test]
    fn borrar_no_deja_rastro_en_la_cola_pero_si_en_el_historial() {
        let mut cola = cola_de_prueba();
        let id = cola.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        let borrado = cola.borrar(&id, 40).unwrap();
        assert_eq!(borrado.id, id);
        // 1) It is no longer in the queue.
        assert!(cola.buscar(&id).is_none());
        let lista = cola.listar(&FiltroCola::default()).unwrap();
        assert_eq!(lista.len(), 2);
        assert!(!lista.iter().any(|m| m.id == id));
        // 2) It is in the history, with its reason.
        let evento = cola
            .historial()
            .iter()
            .find(|e| e.mensaje_id == id && e.accion == Accion::Eliminado)
            .expect("el borrado deja traza en el historial");
        assert_eq!(evento.motivo, "borrado de la cola");
    }

    #[test]
    fn redirigir_pone_el_mensaje_al_frente_sin_perderlo() {
        let mut cola = cola_de_prueba();
        let id = cola.listar(&FiltroCola::default()).unwrap()[2].id.clone();
        let antes = cola.buscar(&id).cloned().unwrap();
        let redirigido = cola.redirigir(&id, 5, 60).unwrap();
        // The message is NOT lost: it preserves id, session, text and creation.
        assert_eq!(redirigido.id, antes.id);
        assert_eq!(redirigido.sesion, antes.sesion);
        assert_eq!(redirigido.texto, antes.texto);
        assert_eq!(redirigido.creado_s, antes.creado_s);
        // But change the priority and come to the front.
        assert_eq!(redirigido.prioridad, 5);
        assert!(redirigido.dirigido);
        assert_eq!(redirigido.posicion, 1);
        let lista = cola.listar(&FiltroCola::default()).unwrap();
        assert_eq!(lista[0].id, id);
        assert_eq!(lista.len(), 3, "siguen estando los mismos mensajes");
    }

    #[test]
    fn el_mensaje_duplicado_es_un_error_tipado() {
        let mut cola = cola_de_prueba();
        let id = cola.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        let err = cola
            .encolar(PeticionEncolar::nueva("s1", "otro").con_id(&id), 70)
            .unwrap_err();
        assert_eq!(err, ErrorCola::MensajeDuplicado { id: id.clone() });
        assert_eq!(err.code(), "duplicado");
    }

    #[test]
    fn la_sesion_inexistente_es_un_error_tipado() {
        let mut cola = Cola::con_sesiones(&["s1"]);
        let err = cola
            .encolar(PeticionEncolar::nueva("s9", "hola"), 80)
            .unwrap_err();
        assert_eq!(
            err,
            ErrorCola::SesionDesconocida {
                sesion: "s9".into()
            }
        );
        assert_eq!(err.code(), "sesion_inexistente");
        // And when listing for a session that doesn't exist, too.
        let filtro = FiltroCola {
            sesion: Some("s9".to_string()),
            limite: 0,
        };
        assert_eq!(
            cola.listar(&filtro).unwrap_err().code(),
            "sesion_inexistente"
        );
    }

    #[test]
    fn la_cola_vacia_es_un_error_tipado() {
        let cola = Cola::con_sesiones(&["s1"]);
        let err = cola.listar(&FiltroCola::default()).unwrap_err();
        assert_eq!(err, ErrorCola::ColaVacia);
        assert_eq!(err.code(), "cola_vacia");
        // And when requesting the following message.
        assert_eq!(cola.siguiente("s1").unwrap_err(), ErrorCola::ColaVacia);
    }

    #[test]
    fn el_mensaje_ya_consumido_es_un_error_tipado() {
        let mut cola = cola_de_prueba();
        let id = cola.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        let consumido = cola.consumir("s1", 90).unwrap();
        assert_eq!(consumido.id, id);
        assert_eq!(consumido.estado, EstadoMensaje::Consumido);
        // Touching it after consuming it gives the type error.
        let err = cola
            .actualizar(PeticionActualizar::nueva(&id), 91)
            .unwrap_err();
        assert_eq!(err, ErrorCola::MensajeYaConsumido { id: id.clone() });
        assert_eq!(err.code(), "ya_consumido");
        // Tampoco se puede borrar ni redirigir.
        assert_eq!(cola.borrar(&id, 92).unwrap_err().code(), "ya_consumido");
        assert_eq!(
            cola.redirigir(&id, 1, 93).unwrap_err().code(),
            "ya_consumido"
        );
    }

    #[test]
    fn el_historial_explica_cada_cambio_de_estado() {
        let mut cola = cola_de_prueba();
        let id = cola.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        cola.actualizar(PeticionActualizar::nueva(&id).con_texto("nuevo"), 100)
            .unwrap();
        cola.redirigir(&id, 3, 110).unwrap();
        cola.consumir("s1", 120).unwrap();
        let mio: Vec<&Evento> = cola
            .historial()
            .iter()
            .filter(|e| e.mensaje_id == id)
            .collect();
        assert_eq!(mio.len(), 4);
        assert_eq!(mio[0].accion, Accion::Encolado);
        assert_eq!(mio[1].accion, Accion::Actualizado);
        assert!(mio[1].motivo.contains("texto"));
        assert_eq!(mio[2].accion, Accion::Redirigido);
        assert!(mio[2].motivo.contains("prioridad 3"));
        assert_eq!(mio[3].accion, Accion::Consumido);
        // La secuencia es monótona.
        assert!(mio[0].seq < mio[1].seq && mio[1].seq < mio[3].seq);
    }

    #[test]
    fn la_cola_se_guarda_y_se_carga_sin_perder_nada() {
        let cola = cola_de_prueba();
        let ruta = std::env::temp_dir().join(format!("md-cola-{}.json", std::process::id()));
        let _ = fs::remove_file(&ruta);
        cola.guarda(&ruta).unwrap();
        let cargada = Cola::carga(&ruta).unwrap();
        let lista = cargada.listar(&FiltroCola::default()).unwrap();
        assert_eq!(lista.len(), 3);
        assert_eq!(lista[0].texto, "hola");
        assert_eq!(cargada.sesiones(), &["s1".to_string()]);
        // A file that does not exist = empty queue (not an error).
        let ruta_ausente = std::env::temp_dir().join("md-cola-no-existe-este-fichero.json");
        let _ = fs::remove_file(&ruta_ausente);
        assert_eq!(Cola::carga(&ruta_ausente).unwrap().total(), 0);
        let _ = fs::remove_file(&ruta);
    }

    #[test]
    fn el_guardado_es_atomico_y_no_deja_ficheros_tirados() {
        // MEASURED: staging (create_new) + fsync + rename => nunca hay un
        // file halfway, and the staging does not stop there.
        let dir = std::env::temp_dir().join(format!("md-cola-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("cola.json");
        let cola = cola_de_prueba();
        cola.guarda(&ruta).unwrap();
        // 1) El destino existe y es JSON válido.
        let texto = fs::read_to_string(&ruta).unwrap();
        assert!(texto.contains("mensajes"));
        // 2) No queda ningún staging.
        let sobrantes: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n != "cola.json")
            .collect();
        assert!(sobrantes.is_empty(), "ficheros tirados: {:?}", sobrantes);
        // 3) Save again REPLACES (does not fail, does not duplicate).
        cola.guarda(&ruta).unwrap();
        assert_eq!(Cola::carga(&ruta).unwrap().total(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn un_enlace_simbolico_no_se_sigue_al_guardar_ni_al_cargar() {
        // MEASURED: con O_NOFOLLOW, `open(2)` falla con ELOOP si el último
        // path component is a symbolic link.
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("md-cola-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let victima = dir.join("victima.json");
        fs::write(
            &victima,
            "{\"mensajes\":[],\"sesiones\":[],\"historial\":[],\"contador\":0,\"secuencia\":0}",
        )
        .unwrap();
        let enlace = dir.join("cola.json");
        let _ = fs::remove_file(&enlace);
        symlink(&victima, &enlace).unwrap();

        // 1) Load via link: typo, victim not read.
        let err = Cola::carga(&enlace).unwrap_err();
        assert_eq!(err.code(), "simbolo");

        // 2) Save over the link: the `rename` REPLACES the link (not
        // write through it) ⇒ the victim remains intact.
        let cola = cola_de_prueba();
        cola.guarda(&enlace).unwrap();
        let victima_tras = fs::read_to_string(&victima).unwrap();
        assert!(
            !victima_tras.contains("hola"),
            "se escribió a través del enlace"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn el_journal_no_se_sigue_si_es_un_enlace_simbolico() {
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("md-cola-journal-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let victima = dir.join("victima.ndjson");
        fs::write(&victima, "").unwrap();
        let enlace = dir.join("journal.ndjson");
        let _ = fs::remove_file(&enlace);
        symlink(&victima, &enlace).unwrap();
        let mut bus = BusNdjson::new(&enlace);
        let cola = cola_de_prueba();
        let err = cola.publica(&mut bus, 0).unwrap_err();
        assert_eq!(err.code(), "simbolo");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn los_errores_son_tipados_y_tienen_codigo_estable() {
        // C-GOOD-ERR: un error de biblioteca implementa Error y Display.
        let err = ErrorCola::ColaVacia;
        assert_eq!(err.code(), "cola_vacia");
        assert!(!err.to_string().is_empty());
        let como_error: &dyn std::error::Error = &err;
        assert!(!como_error.to_string().is_empty());
        // And the I/O error too, with its original cause.
        let io = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "sin permiso");
        let ecs = ErrorEcs::Lectura {
            ruta: "/x".to_string(),
            causa: io,
        };
        assert_eq!(ecs.code(), "lectura");
        assert!(!ecs.to_string().is_empty());
        // `source` es un método del trait: se llama cualificado para no
        // need the `use` of the trait in the test.
        assert!(std::error::Error::source(&ecs).is_some());
    }

    #[test]
    fn los_cambios_salen_por_el_bus() {
        let cola = cola_de_prueba();
        let mut bus = BusEnMemoria::default();
        let publicados = cola.publica(&mut bus, 0).unwrap();
        assert_eq!(publicados, 3);
        assert_eq!(bus.eventos.len(), 3);
        assert_eq!(bus.eventos[0].accion, Accion::Encolado);
        // Publicar otra vez con el mismo `desde_seq` repite; con el último
        // `seq` no repite nada.
        let nada = cola.publica(&mut bus, 3).unwrap();
        assert_eq!(nada, 0);
        assert_eq!(bus.eventos.len(), 3);
    }

    #[test]
    fn la_info_de_la_cola_trae_los_mensajes_encolados() {
        let mut cola = cola_de_prueba();
        let id = cola.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        cola.consumir("s1", 130).unwrap();
        let info = cola.info();
        assert_eq!(info["ok"], json!(true));
        let encolados = info["messages_in_queued"].as_array().unwrap();
        assert_eq!(encolados.len(), 2);
        // The consumed is no longer in the queue (but its record is still there).
        assert!(!encolados.iter().any(|m| m["id"] == json!(id)));
        assert!(cola.buscar(&id).is_some());
    }

    #[test]
    fn el_despachador_atiende_las_cinco_acciones() {
        let mut cola = Cola::con_sesiones(&["s1"]);
        let encolado = opera(
            &mut cola,
            "encolar",
            &json!({"session_id": "s1", "text": "hola"}),
            200,
        )
        .unwrap();
        let id = encolado["message"]["id"].as_str().unwrap().to_string();
        let actualizado = opera(
            &mut cola,
            "actualizar",
            &json!({"id": id, "text": "hola2"}),
            201,
        )
        .unwrap();
        assert_eq!(actualizado["message"]["text"], json!("hola2"));
        let redirigido = opera(
            &mut cola,
            "redirigir",
            &json!({"id": id, "priority": 7}),
            202,
        )
        .unwrap();
        assert_eq!(redirigido["message"]["priority"], json!(7));
        let listado = opera(&mut cola, "listar", &json!({}), 203).unwrap();
        assert_eq!(listado["total"], json!(1));
        let borrado = opera(&mut cola, "borrar", &json!({"id": id}), 204).unwrap();
        assert_eq!(borrado["ok"], json!(true));
        // Acción desconocida y petición incompleta: errores tipados.
        assert_eq!(
            opera(&mut cola, "inventada", &json!({}), 205)
                .unwrap_err()
                .code(),
            "accion_desconocida"
        );
        assert_eq!(
            opera(&mut cola, "borrar", &json!({}), 206)
                .unwrap_err()
                .code(),
            "peticion_incompleta"
        );
    }

    #[test]
    fn sin_declaracion_del_cliente_no_se_anuncia_la_cola() {
        // MEASURED: el opt-in es mutuo (`docs/RE_ACP.md:320`).
        let vacio = Capacidades::nueva();
        assert!(anuncios(&vacio).is_empty());
        let mut declara = Capacidades::nueva();
        assert!(declara.declara(CAPACIDAD_COLA));
        let anuncios = anuncios(&declara);
        assert_eq!(anuncios.len(), 5);
        assert!(anuncios.iter().any(|(m, _)| *m == "queue/steer"));
    }

    #[test]
    fn las_extensiones_propias_cuadran_con_las_acciones() {
        let ext = extensiones();
        assert_eq!(ext.len(), ACCIONES.len());
        let nombres: Vec<&str> = ext.iter().map(|(m, _)| *m).collect();
        assert!(nombres.contains(&"queue/list"));
        assert!(nombres.contains(&"queue/enqueue"));
        assert!(nombres.contains(&"queue/update"));
        assert!(nombres.contains(&"queue/delete"));
        assert!(nombres.contains(&"queue/steer"));
        // Ninguno puede repetir método.
        let mut ordenados = nombres.clone();
        ordenados.sort();
        let antes = ordenados.len();
        ordenados.dedup();
        assert_eq!(antes, ordenados.len());
    }
}
