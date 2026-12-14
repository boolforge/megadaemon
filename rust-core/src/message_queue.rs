//! MegaDaemon — **message queue**: outbound send queue for a session.
//!
//! ## Capability Overview
//!
//! Manages the **queued** messages of a session: enqueue a message, list the
//! queue, update a queued message, delete it, and **redirect** ("steer") an
//! already-queued message to the front of the line. Every change records its
//! reason (the "why") in history and can be published on the event bus so the
//! client receives the queue **info update** (`messages_in_queued`).
//!
//! ## Measured Sources (documented; NOT transcribed)
//!
//! | Behavior | Where measured |
//! |---|---|
//! | Send queue is read from `messages_in_queued` (`cognition.ai/queuedMessages` in `_meta`) | `docs/RE_ACP.md:331` (row 5 of table §6.1) |
//! | Convergence `mcode/session/queue/{list,enqueue,update,delete,steer}` ≈ `cognition.ai/queuedMessagesInfoUpdate` | `docs/RE_ACP_COMPARADO.md:307` and `docs/EXTENSIONES_PROPIETARIAS.md:39` |
//! | "The queue IS the protocol" (not a custom bolt-on) | `docs/EXTENSIONES_PROPIETARIAS.md:39` |
//! | `cognition.ai/*` capabilities are **opt-in**: the agent only advertises what the client requests | `docs/RE_ACP.md:320` |
//!
//! ## Clean-Room Implementation
//!
//! This is **original Rust** following the repository's AST → Rust procedure
//! (`docs/EXTENSIONES_PROPIETARIAS.md` §4, lines 51-78): the names, structure,
//! state machine, errors, and JSON schema are our own. Only **observable
//! behavior** was measured against the reference (same accepted/rejected
//! inputs, outputs, and side effects); no third-party code was copied or
//! transcribed.
//!
//! ## Naming Conventions
//!
//! * **Actions** remain in Spanish for protocol parity with other repository
//!   tools (`plugin_data`: `listar`/`escribir`/`purgar`; `acp_sesion`:
//!   `nueva`/`cancelar`/`reanudar`): `listar`, `encolar`, `actualizar`,
//!   `borrar`, `redirigir`.
//! * **Extension methods** are namespaced in English, matching
//!   `protocol_acp.rs` (`policy/evaluate`, `board/publish`): `queue/list`,
//!   `queue/enqueue`, `queue/update`, `queue/delete`, `queue/steer`.
//!
//! ## Bus Integration
//!
//! The repository catalog assigns this capability to `service_bus.rs`
//! (`docs/EXTENSIONES_PROPIETARIAS.md:39`), which is not modified here.
//! Instead, this module exposes a clean **adapter boundary** rather than
//! duplicating the bus:
//!
//! * The queue itself is a **pure** model (no disk, no network): every
//!   decision can be tested without I/O.
//! * I/O is **thin**: [`Cola::guarda`]/[`Cola::carga`] (a single JSON file)
//!   and [`BusEventos`], a single-method trait that the root wires into the
//!   existing bus (`service_bus` or `board.rs` events). Two built-in
//!   implementations are included: [`BusEnMemoria`] (for tests) and
//!   [`BusNdjson`] (a line-delimited journal matching the repository format).
//! * [`opera`] is the thin **dispatcher**: it accepts an action and JSON
//!   parameters and returns JSON, ready to plug directly into `mdaemon/queue/*`
//!   or an MCP tool.
//!
//! ### Wiring Example for the Root Crate
//!
//! ```ignore
//! // 1) Subscribe the real bus to queue events (in `service_bus.rs`):
//! impl message_queue::BusEventos for ServiceBus {
//!     fn registra(&mut self, ev: &message_queue::Evento) -> Result<(), message_queue::ErrorEcs> {
//!         self.publish_to_board("queue", &ev.a_json()); // illustrative name
//!         Ok(())
//!     }
//! }
//!
//! // 2) Dispatch `mdaemon/queue/*` in the ACP router:
//! "mdaemon/queue/enqueue" => message_queue::opera(&mut queue, "encolar", &params, now_s()),
//! "mdaemon/queue/list"    => message_queue::opera(&mut queue, "listar", &params, now_s()),
//! ```
//!
//! The extensions to register come from [`extensiones`] (or [`anuncios`] when
//! the client declares [`CAPACIDAD_COLA`]).
//!
//! ## Design Decisions Beyond the Measured Reference
//!
//! * The reference publishes queue state but **not** change history; this
//!   module's **audit history** is our own addition so deleting a message
//!   preserves its trace.
//! * JSON file persistence is also our own addition; the reference keeps the
//!   queue purely in the protocol.
//!
//! ## Robustness (Zero `unsafe`, Maximum Safety)
//!
//! Verified in this file:
//!
//! * **0 `unsafe` blocks**: everything is safe Rust and the public API is 100%
//!   safe.
//! * **0 `unwrap()` / `expect()` / `panic!` in production code**: every error
//!   path returns a **typed** error ([`ErrorCola`] for domain errors,
//!   [`ErrorEcs`] for I/O). No panicking slice indexing; `get()`/`get_mut()` is
//!   used throughout.
//! * Both error types implement [`std::error::Error`] and
//!   [`std::fmt::Display`] (Rust API Guidelines `C-GOOD-ERR`).
//! * Disk I/O uses **atomic writes** (staging + `fsync` + `rename`),
//!   `O_NOFOLLOW` (symlinks are never followed), `O_EXCL` via `create_new`
//!   (atomic exclusive creation), and `0600` file permissions.
//!
//! Hardening references (verified, not from memory):
//!
//! * `O_NOFOLLOW` ⇒ `ELOOP` when the final path component is a symlink:
//!   <https://www.man7.org/linux/man-pages/man2/open.2.html>.
//! * `create_new` = `O_CREAT|O_EXCL`: atomic and **never follows symlinks**
//!   (POSIX requirement): <https://doc.rust-lang.org/std/fs/struct.OpenOptions.html>
//!   and <https://www.man7.org/linux/man-pages/man3/open.3p.html>.
//! * `rename(2)` is atomic and replaces the destination; renaming over a
//!   symlink **replaces** the symlink rather than following it
//!   (<https://doc.rust-lang.org/std/fs/fn.rename.html>).
//! * The safe persistence pattern is *staging in the SAME directory* → `fsync`
//!   → `rename` → directory `fsync`; without the final step, a power loss can
//!   lose the replacement
//!   (<https://docs.rs/craft-atomic/latest/craft_atomic/>,
//!   <https://docs.rs/nanofts/latest/nanofts/persist/index.html>).
//! * `O_CLOEXEC` is **already set by `std`** on all opened files
//!   (<https://doc.rust-lang.org/src/std/sys/fs/unix.rs.html>), so this module
//!   does not add it manually.
//! * `ErrorKind::FilesystemLoop` is **still unstable**
//!   (<https://github.com/rust-lang/rust/issues/130188>) ⇒ `ELOOP` is detected
//!   via the raw OS error (`libc::ELOOP`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

/// Capability that the client declares to enable the message queue.
///
/// MEASURED: Proprietary dialect capabilities are **opt-in** (the agent only
/// advertises what the client requests) — `docs/RE_ACP.md:320`.
pub const CAPACIDAD_COLA: &str = "mdaemon/queue";

// ── States ────────────────────────────────────────────────────────────────

/// Status of a message within the queue.
///
/// The queue has **one** active ("in-line") state (`Encolado`) and three
/// terminal states. Terminal messages **remain** in the record so callers can
/// query them (consumed, failed, or canceled), but they are no longer queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoMensaje {
    /// Queued and waiting for its turn.
    Encolado,
    /// Already delivered: out of the active queue, record preserved.
    Consumido,
    /// Delivery failed (reason is preserved).
    Fallido,
    /// Dequeued on request (record preserved).
    Cancelado,
}

impl EstadoMensaje {
    /// Stable string name (used on disk and in JSON).
    pub fn as_str(&self) -> &'static str {
        match self {
            EstadoMensaje::Encolado => "encolado",
            EstadoMensaje::Consumido => "consumido",
            EstadoMensaje::Fallido => "fallido",
            EstadoMensaje::Cancelado => "cancelado",
        }
    }

    /// Returns `true` if the state is terminal and no longer accepts mutations.
    pub fn es_terminal(&self) -> bool {
        !matches!(self, EstadoMensaje::Encolado)
    }
}

/// Lifecycle action recorded for a message in the audit history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accion {
    /// Entered the queue.
    Encolado,
    /// Updated text or priority.
    Actualizado,
    /// Moved to the front of the line (steered).
    Redirigido,
    /// Delivered to the session.
    Consumido,
    /// Delivery failed.
    Fallido,
    /// Left the queue without delivery.
    Cancelado,
    /// Deleted from the queue (only the history trace remains).
    Eliminado,
}

impl Accion {
    /// Stable string name (used on disk and in JSON).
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

// ── Errors ────────────────────────────────────────────────────────────────

/// Typed domain errors for queue operations, each with a stable error code.
///
/// The four variants required by the measured contract are
/// [`ErrorCola::MensajeDuplicado`], [`ErrorCola::SesionDesconocida`],
/// [`ErrorCola::ColaVacia`], and [`ErrorCola::MensajeYaConsumido`]; the
/// remaining variants cover stateful API edge cases (unknown message,
/// non-editable terminal state, unknown action, missing required field).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorCola {
    /// A message with this ID is already in the queue.
    MensajeDuplicado {
        /// Duplicate message ID.
        id: String,
    },
    /// The target session is not registered in the queue.
    SesionDesconocida {
        /// Unknown session identifier.
        sesion: String,
    },
    /// No queued messages are available to list or consume.
    ColaVacia,
    /// The message was already delivered and can no longer be modified.
    MensajeYaConsumido {
        /// ID of the consumed message.
        id: String,
    },
    /// No message with this ID exists in the queue.
    MensajeDesconocido {
        /// Unknown message ID.
        id: String,
    },
    /// The message is in a terminal state that rejects further edits.
    MensajeNoEditable {
        /// Message ID.
        id: String,
        /// Current terminal state.
        estado: EstadoMensaje,
    },
    /// The requested dispatcher action is not recognized.
    AccionDesconocida {
        /// Unrecognized action name.
        accion: String,
    },
    /// A required field is missing from the JSON request.
    PeticionIncompleta {
        /// Name of the missing field.
        campo: String,
    },
}

impl ErrorCola {
    /// Stable error code serialized into JSON responses.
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

    /// Human-readable error message (preserves protocol wording).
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

    /// Serializes the error into the JSON error payload format.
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

// ── Typed I/O Errors ──────────────────────────────────────────────────────

/// Typed queue **I/O** errors (`C-GOOD-ERR` from the Rust API Guidelines:
/// library error types implement [`std::error::Error`]).
///
/// Unlike untyped `String` errors, each failure carries a distinct variant, a
/// stable error code, and the underlying [`std::io::Error`] source when
/// applicable.
#[derive(Debug)]
pub enum ErrorEcs {
    /// Failed to prepare the parent directory for the file.
    Directorio {
        /// Directory path.
        ruta: String,
        /// Underlying I/O error.
        causa: std::io::Error,
    },
    /// Failed to create the staging file.
    Creacion {
        /// Staging file path.
        ruta: String,
        /// Underlying I/O error.
        causa: std::io::Error,
    },
    /// Failed to write file contents.
    Escritura {
        /// File path.
        ruta: String,
        /// Underlying I/O error.
        causa: std::io::Error,
    },
    /// Failed to flush data to disk (`fsync`).
    Sincronizacion {
        /// File path.
        ruta: String,
        /// Underlying I/O error.
        causa: std::io::Error,
    },
    /// Failed to atomically rename the staging file onto the destination.
    Renombrado {
        /// Destination path.
        ruta: String,
        /// Underlying I/O error.
        causa: std::io::Error,
    },
    /// Failed to open or read the file.
    Lectura {
        /// File path.
        ruta: String,
        /// Underlying I/O error.
        causa: std::io::Error,
    },
    /// Failed to serialize or deserialize the queue JSON format.
    Formato {
        /// File path.
        ruta: String,
        /// Serialization or parse error detail.
        detalle: String,
    },
    /// The target path is a symbolic link and is refused for hardening.
    Simbolo {
        /// Symlink path.
        ruta: String,
    },
    /// The event bus failed to record a queue change.
    Bus(String),
}

impl ErrorEcs {
    /// Stable error code serialized into JSON responses.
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

    /// Wraps a bus error reported by the root crate.
    pub fn bus(detail: impl Into<String>) -> Self {
        ErrorEcs::Bus(detail.into())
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
    /// Returns the underlying [`std::io::Error`] when present.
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

// ── Model ─────────────────────────────────────────────────────────────────

/// A message stored in the queue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mensaje {
    /// Stable ID of the message within the queue.
    pub id: String,
    /// Session this message belongs to (the queue is multi-session).
    pub sesion: String,
    /// Message body text.
    pub texto: String,
    /// Current lifecycle state.
    pub estado: EstadoMensaje,
    /// Priority (higher runs earlier within the same band).
    pub prioridad: i32,
    /// Whether this message was steered to the front of the queue.
    pub dirigido: bool,
    /// 1-based position in the active queue (`0` once consumed, failed, or canceled).
    pub posicion: usize,
    /// Arrival sequence number (stable FIFO tiebreaker within equal priority).
    pub llegada: u64,
    /// Enqueue timestamp (Unix epoch seconds).
    pub creado_s: u64,
    /// Last modification timestamp (Unix epoch seconds).
    pub actualizado_s: u64,
    /// Reason for the most recent state transition.
    pub motivo: Option<String>,
}

impl Mensaje {
    /// Serializes the message into the public queue API JSON format.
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

/// An audit history entry recording why a queue state change occurred.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evento {
    /// Monotonic sequence number (allows publishing only unseen events).
    pub seq: u64,
    /// Affected message ID.
    pub mensaje_id: String,
    /// Message session ID.
    pub sesion: String,
    /// Lifecycle action performed.
    pub accion: Accion,
    /// Reason for the change.
    pub motivo: String,
    /// Timestamp of the change (Unix epoch seconds).
    pub momento_s: u64,
}

impl Evento {
    /// Serializes the event to JSON.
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

/// Request to enqueue a new message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeticionEncolar {
    /// Target session (must already be registered).
    pub sesion: String,
    /// Message body text.
    pub texto: String,
    /// Priority (higher runs earlier).
    pub prioridad: i32,
    /// Optional explicit ID (otherwise the queue generates a stable one).
    pub id: Option<String>,
}

impl PeticionEncolar {
    /// Creates a minimal enqueue request with a session and text.
    pub fn nueva(session: &str, text: &str) -> Self {
        PeticionEncolar {
            sesion: session.to_string(),
            texto: text.to_string(),
            prioridad: 0,
            id: None,
        }
    }

    /// Sets the message priority.
    pub fn con_prioridad(mut self, priority: i32) -> Self {
        self.prioridad = priority;
        self
    }

    /// Sets an explicit ID (used by the root crate for `clientMessageId`).
    pub fn con_id(mut self, id: &str) -> Self {
        self.id = Some(id.to_string());
        self
    }
}

/// Request to update a queued message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeticionActualizar {
    /// Target message ID.
    pub id: String,
    /// New text (preserved if `None`).
    pub texto: Option<String>,
    /// New priority (preserved if `None`).
    pub prioridad: Option<i32>,
}

impl PeticionActualizar {
    /// Creates a minimal update request specifying only the message ID.
    pub fn nueva(id: &str) -> Self {
        PeticionActualizar {
            id: id.to_string(),
            texto: None,
            prioridad: None,
        }
    }

    /// Sets replacement text.
    pub fn con_texto(mut self, text: &str) -> Self {
        self.texto = Some(text.to_string());
        self
    }

    /// Sets a replacement priority.
    pub fn con_prioridad(mut self, priority: i32) -> Self {
        self.prioridad = Some(priority);
        self
    }
}

/// Filter options for listing queued messages.
#[derive(Clone, Debug, Default)]
pub struct FiltroCola {
    /// Restrict results to this session (all sessions when `None`).
    pub sesion: Option<String>,
    /// Maximum number of rows to return (`0` = unlimited).
    pub limite: usize,
}

// ── Queue ─────────────────────────────────────────────────────────────────

/// Message queue spanning one or more sessions.
///
/// This is a **pure** in-memory model: it touches neither disk nor network.
/// All I/O lives in [`Cola::guarda`], [`Cola::carga`], and [`BusEventos`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cola {
    /// Messages stored in active queue order (front first).
    mensajes: Vec<Mensaje>,
    /// Registered sessions: any session absent from this list is unknown.
    sesiones: Vec<String>,
    /// Audit history of changes (custom addition; see module docs).
    historial: Vec<Evento>,
    /// Monotonic counter for generated message IDs and FIFO arrival order.
    contador: u64,
    /// Monotonic sequence counter for history events.
    secuencia: u64,
}

/// Ordering comparator: **steered** messages first, then higher priority, then
/// FIFO arrival order.
fn cmp_messages(a: &Mensaje, b: &Mensaje) -> Ordering {
    b.dirigido
        .cmp(&a.dirigido)
        .then(b.prioridad.cmp(&a.prioridad))
        .then(a.llegada.cmp(&b.llegada))
}

impl Cola {
    /// Creates an empty queue with no sessions or messages.
    pub fn nueva() -> Self {
        Cola::default()
    }

    /// Creates a queue pre-populated with the given sessions.
    pub fn con_sesiones(sessions: &[&str]) -> Self {
        let mut queue = Cola::nueva();
        for session in sessions {
            queue.registrar_sesion(session);
        }
        queue
    }

    /// Registers a session. Returns `false` if it was already registered.
    pub fn registrar_sesion(&mut self, session: &str) -> bool {
        if self.sesion_existe(session) {
            return false;
        }
        self.sesiones.push(session.to_string());
        true
    }

    /// Returns `true` if `session` is registered in this queue.
    pub fn sesion_existe(&self, session: &str) -> bool {
        self.sesiones.iter().any(|s| s == session)
    }

    /// Returns all registered session IDs.
    pub fn sesiones(&self) -> &[String] {
        &self.sesiones
    }

    /// Returns all tracked messages (both active and terminal).
    pub fn mensajes(&self) -> &[Mensaje] {
        &self.mensajes
    }

    /// Returns the recorded audit history.
    pub fn historial(&self) -> &[Evento] {
        &self.historial
    }

    /// Returns how many messages are currently queued (`Encolado`).
    pub fn total(&self) -> usize {
        self.mensajes
            .iter()
            .filter(|m| m.estado == EstadoMensaje::Encolado)
            .count()
    }

    /// Looks up a message by ID (active or terminal).
    pub fn buscar(&self, id: &str) -> Option<&Mensaje> {
        self.mensajes.iter().find(|m| m.id == id)
    }

    // ── Enqueue ───────────────────────────────────────────────────────────

    /// Enqueues a message at the end of its priority band (FIFO within equal
    /// priority).
    ///
    /// Returns [`ErrorCola::SesionDesconocida`] if the session is unregistered
    /// or [`ErrorCola::MensajeDuplicado`] if the ID already exists.
    pub fn encolar(
        &mut self,
        request: PeticionEncolar,
        now_s: u64,
    ) -> Result<Mensaje, ErrorCola> {
        if !self.sesion_existe(&request.sesion) {
            return Err(ErrorCola::SesionDesconocida {
                sesion: request.sesion,
            });
        }
        self.contador += 1;
        let id = match request.id.as_deref().map(str::trim) {
            Some(explicit) if !explicit.is_empty() => explicit.to_string(),
            _ => format!("m-{:06}", self.contador),
        };
        if self.mensajes.iter().any(|m| m.id == id) {
            return Err(ErrorCola::MensajeDuplicado { id });
        }
        self.mensajes.push(Mensaje {
            id: id.clone(),
            sesion: request.sesion,
            texto: request.texto,
            estado: EstadoMensaje::Encolado,
            prioridad: request.prioridad,
            dirigido: false,
            posicion: 0,
            llegada: self.contador,
            creado_s: now_s,
            actualizado_s: now_s,
            motivo: Some("mensaje encolado".to_string()),
        });
        self.sort_and_renumber();
        let msg = self.get_cloned_by_id(&id)?;
        self.record_event(
            &msg,
            Accion::Encolado,
            &format!("prioridad {}", msg.prioridad),
            now_s,
        );
        Ok(msg)
    }

    // ── List ──────────────────────────────────────────────────────────────

    /// Lists currently queued messages in queue order.
    ///
    /// Returns [`ErrorCola::SesionDesconocida`] if the filtered session is
    /// unregistered, or [`ErrorCola::ColaVacia`] if no messages match.
    pub fn listar(&self, filter: &FiltroCola) -> Result<Vec<Mensaje>, ErrorCola> {
        if let Some(session) = &filter.sesion {
            if !self.sesion_existe(session) {
                return Err(ErrorCola::SesionDesconocida {
                    sesion: session.clone(),
                });
            }
        }
        let mut out: Vec<Mensaje> = self
            .mensajes
            .iter()
            .filter(|m| m.estado == EstadoMensaje::Encolado)
            .filter(|m| filter.sesion.as_ref().map_or(true, |s| &m.sesion == s))
            .cloned()
            .collect();
        if filter.limite > 0 && out.len() > filter.limite {
            out.truncate(filter.limite);
        }
        if out.is_empty() {
            return Err(ErrorCola::ColaVacia);
        }
        Ok(out)
    }

    /// Peeks at the next queued message for a session without consuming it.
    pub fn siguiente(&self, session: &str) -> Result<Mensaje, ErrorCola> {
        if !self.sesion_existe(session) {
            return Err(ErrorCola::SesionDesconocida {
                sesion: session.to_string(),
            });
        }
        self.mensajes
            .iter()
            .find(|m| m.sesion == session && m.estado == EstadoMensaje::Encolado)
            .cloned()
            .ok_or(ErrorCola::ColaVacia)
    }

    // ── Update ────────────────────────────────────────────────────────────

    /// Updates a queued message's text and/or priority in place.
    ///
    /// Preserves ID, session, creation timestamp, and unchanged fields;
    /// priority changes may reposition the message in the queue.
    ///
    /// Errors: [`ErrorCola::MensajeDesconocido`],
    /// [`ErrorCola::MensajeYaConsumido`], and [`ErrorCola::MensajeNoEditable`].
    pub fn actualizar(
        &mut self,
        request: PeticionActualizar,
        now_s: u64,
    ) -> Result<Mensaje, ErrorCola> {
        let PeticionActualizar {
            id,
            texto,
            prioridad,
        } = request;
        let idx = self.find_editable_index(&id)?;
        {
            let msg = self
                .mensajes
                .get_mut(idx)
                .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.clone() })?;
            let mut reasons: Vec<String> = Vec::new();
            if let Some(text) = texto {
                msg.texto = text;
                reasons.push("texto actualizado".to_string());
            }
            if let Some(priority) = prioridad {
                if priority != msg.prioridad {
                    msg.prioridad = priority;
                    reasons.push(format!("prioridad {}", priority));
                }
            }
            if reasons.is_empty() {
                reasons.push("sin cambios".to_string());
            }
            msg.actualizado_s = now_s;
            msg.motivo = Some(reasons.join("; "));
        }
        self.sort_and_renumber();
        let msg = self.get_cloned_by_id(&id)?;
        let reason = msg.motivo.clone().unwrap_or_default();
        self.record_event(&msg, Accion::Actualizado, &reason, now_s);
        Ok(msg)
    }

    // ── Delete ────────────────────────────────────────────────────────────

    /// Deletes a queued message from the queue while recording an `eliminado`
    /// entry in the audit history.
    ///
    /// Errors: [`ErrorCola::MensajeDesconocido`],
    /// [`ErrorCola::MensajeYaConsumido`], and [`ErrorCola::MensajeNoEditable`].
    pub fn borrar(&mut self, id: &str, now_s: u64) -> Result<Mensaje, ErrorCola> {
        let idx = self.find_editable_index(id)?;
        let mut msg = self
            .mensajes
            .get(idx)
            .cloned()
            .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })?;
        self.mensajes.remove(idx);
        msg.estado = EstadoMensaje::Cancelado;
        msg.posicion = 0;
        msg.actualizado_s = now_s;
        msg.motivo = Some("borrado de la cola".to_string());
        self.renumber();
        self.record_event(&msg, Accion::Eliminado, "borrado de la cola", now_s);
        Ok(msg)
    }

    // ── Redirect ("steer") ────────────────────────────────────────────────

    /// Redirects ("steers") a queued message to the front of the queue with an
    /// updated priority.
    ///
    /// Preserves ID, session, text, and creation timestamp; only priority,
    /// steered flag, queue position, and reason change.
    ///
    /// Errors: [`ErrorCola::MensajeDesconocido`],
    /// [`ErrorCola::MensajeYaConsumido`], and [`ErrorCola::MensajeNoEditable`].
    pub fn redirigir(&mut self, id: &str, priority: i32, now_s: u64) -> Result<Mensaje, ErrorCola> {
        let idx = self.find_editable_index(id)?;
        {
            let msg = self
                .mensajes
                .get_mut(idx)
                .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })?;
            msg.prioridad = priority;
            msg.dirigido = true;
            msg.actualizado_s = now_s;
            msg.motivo = Some(format!("redirigido al frente (prioridad {})", priority));
        }
        self.sort_and_renumber();
        let msg = self.get_cloned_by_id(id)?;
        let reason = msg.motivo.clone().unwrap_or_default();
        self.record_event(&msg, Accion::Redirigido, &reason, now_s);
        Ok(msg)
    }

    // ── Consume / Fail / Cancel ───────────────────────────────────────────

    /// Consumes (delivers) the first queued message for `session`.
    ///
    /// Transitions the message to `Consumido` while preserving its record so
    /// subsequent mutations return [`ErrorCola::MensajeYaConsumido`] rather
    /// than "not found".
    ///
    /// Errors: [`ErrorCola::SesionDesconocida`] and [`ErrorCola::ColaVacia`].
    pub fn consumir(&mut self, session: &str, now_s: u64) -> Result<Mensaje, ErrorCola> {
        if !self.sesion_existe(session) {
            return Err(ErrorCola::SesionDesconocida {
                sesion: session.to_string(),
            });
        }
        let idx = self
            .mensajes
            .iter()
            .position(|m| m.sesion == session && m.estado == EstadoMensaje::Encolado)
            .ok_or(ErrorCola::ColaVacia)?;
        let reason = format!("entregado a la sesión {}", session);
        let msg = {
            let slot = self.mensajes.get_mut(idx).ok_or(ErrorCola::ColaVacia)?;
            slot.estado = EstadoMensaje::Consumido;
            slot.posicion = 0;
            slot.actualizado_s = now_s;
            slot.motivo = Some(reason.clone());
            slot.clone()
        };
        self.renumber();
        self.record_event(&msg, Accion::Consumido, &reason, now_s);
        Ok(msg)
    }

    /// Marks message delivery as failed, storing `reason`.
    pub fn fallar(&mut self, id: &str, reason: &str, now_s: u64) -> Result<Mensaje, ErrorCola> {
        self.transition_state(id, EstadoMensaje::Fallido, reason, Accion::Fallido, now_s)
    }

    /// Cancels a queued message without delivering it (record preserved).
    pub fn cancelar(&mut self, id: &str, reason: &str, now_s: u64) -> Result<Mensaje, ErrorCola> {
        self.transition_state(
            id,
            EstadoMensaje::Cancelado,
            reason,
            Accion::Cancelado,
            now_s,
        )
    }

    /// Transitions an editable message to a terminal state (`Fallido`/`Cancelado`).
    fn transition_state(
        &mut self,
        id: &str,
        state: EstadoMensaje,
        reason: &str,
        action: Accion,
        now_s: u64,
    ) -> Result<Mensaje, ErrorCola> {
        let idx = self.find_editable_index(id)?;
        let msg = {
            let slot = self
                .mensajes
                .get_mut(idx)
                .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })?;
            slot.estado = state;
            slot.posicion = 0;
            slot.actualizado_s = now_s;
            slot.motivo = Some(reason.to_string());
            slot.clone()
        };
        self.renumber();
        self.record_event(&msg, action, reason, now_s);
        Ok(msg)
    }

    // ── Internals ─────────────────────────────────────────────────────────

    /// Locates the index of an active (editable) message, returning typed
    /// errors when the ID is missing or already in a terminal state.
    fn find_editable_index(&self, id: &str) -> Result<usize, ErrorCola> {
        let idx = self
            .mensajes
            .iter()
            .position(|m| m.id == id)
            .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })?;
        let state = self
            .mensajes
            .get(idx)
            .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })?
            .estado;
        if state == EstadoMensaje::Consumido {
            return Err(ErrorCola::MensajeYaConsumido { id: id.to_string() });
        }
        if state.es_terminal() {
            return Err(ErrorCola::MensajeNoEditable {
                id: id.to_string(),
                estado: state,
            });
        }
        Ok(idx)
    }

    /// Clones a message by ID or returns [`ErrorCola::MensajeDesconocido`].
    fn get_cloned_by_id(&self, id: &str) -> Result<Mensaje, ErrorCola> {
        self.buscar(id)
            .cloned()
            .ok_or_else(|| ErrorCola::MensajeDesconocido { id: id.to_string() })
    }

    /// Sorts the queue by priority/steering/arrival and renumbers active positions.
    fn sort_and_renumber(&mut self) {
        self.mensajes.sort_by(cmp_messages);
        self.renumber();
    }

    /// Assigns 1-based positions to queued messages and `0` to terminal ones.
    fn renumber(&mut self) {
        let mut position = 0usize;
        for msg in self.mensajes.iter_mut() {
            if msg.estado == EstadoMensaje::Encolado {
                position += 1;
                msg.posicion = position;
            } else {
                msg.posicion = 0;
            }
        }
    }

    /// Appends an event to the bounded audit history.
    fn record_event(&mut self, msg: &Mensaje, action: Accion, reason: &str, now_s: u64) {
        self.secuencia += 1;
        self.historial.push(Evento {
            seq: self.secuencia,
            mensaje_id: msg.id.clone(),
            sesion: msg.sesion.clone(),
            accion: action,
            motivo: reason.to_string(),
            momento_s: now_s,
        });
        // MEASURED (2026-12-12, audit): unbounded history grew RSS in long
        // sessions until Android's lmkd killed the daemon. Trim the oldest
        // history entries past the cap, but never cap `self.mensajes` since
        // dropping undelivered messages would lose user data.
        const MAX_HISTORY: usize = 10_000;
        if self.historial.len() > MAX_HISTORY {
            let excess = self.historial.len() - MAX_HISTORY;
            self.historial.drain(..excess);
        }
    }

    // ── Thin I/O & Serialization ──────────────────────────────────────────

    /// Returns the queue **info update** payload.
    ///
    /// MEASURED: the outbound queue is read from `messages_in_queued`
    /// (`docs/RE_ACP.md:331`).
    pub fn info(&self) -> Value {
        let queued: Vec<Value> = self
            .mensajes
            .iter()
            .filter(|m| m.estado == EstadoMensaje::Encolado)
            .map(Mensaje::a_json)
            .collect();
        json!({
            "ok": true,
            "messages_in_queued": queued,
            "total": queued.len(),
            "sessions": self.sesiones,
        })
    }

    /// Saves the queue to a JSON file **atomically** with symlink hardening.
    ///
    /// Writes to a staging file in the same directory, calls `fsync`, and
    /// atomically renames over the destination so readers see either the old
    /// or the new snapshot—never a partial file.
    ///
    /// # Errors
    ///
    /// Returns a typed [`ErrorEcs`] (`Directorio`, `Creacion`, `Escritura`,
    /// `Sincronizacion`, `Renombrado`, or `Formato`).
    pub fn guarda(&self, path: &Path) -> Result<(), ErrorEcs> {
        let text = serde_json::to_string_pretty(self).map_err(|e| ErrorEcs::Formato {
            ruta: path.display().to_string(),
            detalle: e.to_string(),
        })?;
        write_atomic(path, text.as_bytes())
    }

    /// Loads a queue from a JSON file. A missing file yields an empty queue.
    ///
    /// Hardening: opens with `O_NOFOLLOW` on Unix so a symlink at `path`
    /// fails with [`ErrorEcs::Simbolo`] instead of reading the link target.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorEcs::Lectura`], [`ErrorEcs::Simbolo`], or
    /// [`ErrorEcs::Formato`].
    pub fn carga(path: &Path) -> Result<Cola, ErrorEcs> {
        let mut opts = OpenOptions::new();
        opts.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW);
        }
        let mut file = match opts.open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Cola::nueva()),
            Err(e) if is_symlink_error(&e) => {
                return Err(ErrorEcs::Simbolo {
                    ruta: path.display().to_string(),
                })
            }
            Err(e) => {
                return Err(ErrorEcs::Lectura {
                    ruta: path.display().to_string(),
                    causa: e,
                })
            }
        };
        let mut text = String::new();
        file.read_to_string(&mut text)
            .map_err(|e| ErrorEcs::Lectura {
                ruta: path.display().to_string(),
                causa: e,
            })?;
        serde_json::from_str(&text).map_err(|e| ErrorEcs::Formato {
            ruta: path.display().to_string(),
            detalle: e.to_string(),
        })
    }

    /// Publishes unseen history events (`seq > since_seq`) to `bus` and
    /// returns how many events were published.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorEcs::Bus`] if the bus rejects an event.
    pub fn publica(&self, bus: &mut dyn BusEventos, since_seq: u64) -> Result<usize, ErrorEcs> {
        let mut published = 0usize;
        for event in self.historial.iter().filter(|e| e.seq > since_seq) {
            bus.registra(event)?;
            published += 1;
        }
        Ok(published)
    }

    /// Serializes the **complete** internal queue state to JSON for persistence.
    ///
    /// MEASURED (2026-11-28): [`Mensaje::a_json`] emits the public API view
    /// (omitting internal fields like `dirigido` and `llegada`), whereas full
    /// persistence must preserve steering flags and stable arrival order.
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

    /// Restores full queue state from a persistence JSON snapshot.
    ///
    /// Returns `String` errors (persistence/I/O boundary) rather than domain
    /// [`ErrorCola`] values.
    pub fn desde_json(v: &Value) -> Result<Cola, String> {
        let read_field = |key: &str| v.get(key).cloned().unwrap_or(Value::Null);
        let mensajes: Vec<Mensaje> = serde_json::from_value(read_field("mensajes"))
            .map_err(|e| format!("cola: mensajes ilegibles: {e}"))?;
        let sesiones: Vec<String> = serde_json::from_value(read_field("sesiones"))
            .map_err(|e| format!("cola: sesiones ilegibles: {e}"))?;
        let historial: Vec<Evento> = serde_json::from_value(read_field("historial"))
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

// ── Hardened Disk I/O (zero `unsafe`) ─────────────────────────────────────

/// Queue file permissions on Unix: owner read/write only (`0600`), since the
/// queue stores message text.
#[cfg(unix)]
const QUEUE_FILE_MODE: u32 = 0o600;

/// Monotonic counter ensuring unique staging filenames per write.
static STAGING_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Returns `true` if the I/O error indicates the path is a symbolic link.
///
/// MEASURED: with `O_NOFOLLOW`, `open(2)` fails with `ELOOP` when the final
/// path component is a symlink
/// (<https://www.man7.org/linux/man-pages/man2/open.2.html>).
///
/// `ErrorKind::FilesystemLoop` is still unstable
/// (<https://github.com/rust-lang/rust/issues/130188>), so we compare the raw
/// OS error directly.
#[cfg(unix)]
fn is_symlink_error(err: &std::io::Error) -> bool {
    err.raw_os_error() == Some(libc::ELOOP)
}

/// Outside Unix, `O_NOFOLLOW` is unavailable so symlinks are not detected here.
#[cfg(not(unix))]
fn is_symlink_error(_err: &std::io::Error) -> bool {
    false
}

/// Generates a unique staging path in the **same directory** as `path`
/// (required for atomic POSIX `rename` on the same filesystem).
fn staging_path_for(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "queue".to_string());
    let unique = STAGING_COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    let dir = parent_dir_of(path);
    dir.join(format!(".{}.{}.{}.tmp", name, std::process::id(), unique))
}

/// Returns the parent directory of `path`, or `"."` if it has none.
fn parent_dir_of(path: &Path) -> &Path {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}

/// Writes `content` to `path` **atomically** with symlink hardening (zero
/// `unsafe`).
///
/// Pattern: staging file in the same directory (`O_CREAT|O_EXCL`, `O_NOFOLLOW`,
/// mode `0600` on Unix) → `fsync` → atomic `rename` → best-effort directory
/// `fsync` on Unix. On any failure before `rename`, the staging file is removed
/// and the destination remains untouched.
///
/// # Errors
///
/// Returns the matching [`ErrorEcs`] variant and underlying cause.
fn write_atomic(path: &Path, content: &[u8]) -> Result<(), ErrorEcs> {
    let dir = parent_dir_of(path);
    fs::create_dir_all(dir).map_err(|e| ErrorEcs::Directorio {
        ruta: dir.display().to_string(),
        causa: e,
    })?;
    let staging = staging_path_for(path);
    let result = (|| -> Result<(), ErrorEcs> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(QUEUE_FILE_MODE);
            opts.custom_flags(libc::O_NOFOLLOW);
        }
        let mut file = opts.open(&staging).map_err(|e| ErrorEcs::Creacion {
            ruta: staging.display().to_string(),
            causa: e,
        })?;
        file.write_all(content).map_err(|e| ErrorEcs::Escritura {
            ruta: staging.display().to_string(),
            causa: e,
        })?;
        file.sync_all().map_err(|e| ErrorEcs::Sincronizacion {
            ruta: staging.display().to_string(),
            causa: e,
        })?;
        fs::rename(&staging, path).map_err(|e| ErrorEcs::Renombrado {
            ruta: path.display().to_string(),
            causa: e,
        })
    })();
    if result.is_err() {
        // Never leave an orphaned staging file behind.
        let _ = fs::remove_file(&staging);
        return result;
    }
    // Durability: `rename` updates the parent directory; syncing it prevents a
    // power loss from reverting to the old entry. Best-effort since the rename
    // has already succeeded.
    #[cfg(unix)]
    {
        if let Ok(dir_file) = fs::File::open(dir) {
            let _ = dir_file.sync_all();
        }
    }
    result
}

// ── Event Bus Adapter ─────────────────────────────────────────────────────

/// Outbound event sink for queue changes.
///
/// Intentionally a single-method trait so the root crate can wire it onto the
/// existing bus (`service_bus.rs` or `board.rs`) without modifying this module.
pub trait BusEventos {
    /// Records an event emitted by the queue.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorEcs::Bus`] if the bus fails to record the event (wrapped
    /// with [`ErrorEcs::bus`]).
    fn registra(&mut self, event: &Evento) -> Result<(), ErrorEcs>;
}

/// In-memory event bus collecting events in order (for tests and inspection).
#[derive(Clone, Debug, Default)]
pub struct BusEnMemoria {
    /// Recorded events in publication order.
    pub eventos: Vec<Evento>,
}

impl BusEventos for BusEnMemoria {
    fn registra(&mut self, event: &Evento) -> Result<(), ErrorEcs> {
        self.eventos.push(event.clone());
        Ok(())
    }
}

/// File-backed event bus appending one NDJSON event per line.
///
/// Hardening: on Unix, opens with `O_NOFOLLOW` (symlinks return
/// [`ErrorEcs::Simbolo`]) and creates the journal with `0600` permissions.
#[derive(Clone, Debug)]
pub struct BusNdjson {
    /// Path to the NDJSON journal file.
    pub ruta: PathBuf,
}

impl BusNdjson {
    /// Creates an NDJSON journal bus writing to `path`.
    pub fn new(path: &Path) -> Self {
        BusNdjson {
            ruta: path.to_path_buf(),
        }
    }
}

impl BusEventos for BusNdjson {
    fn registra(&mut self, event: &Evento) -> Result<(), ErrorEcs> {
        let dir = parent_dir_of(&self.ruta);
        fs::create_dir_all(dir).map_err(|e| ErrorEcs::Directorio {
            ruta: dir.display().to_string(),
            causa: e,
        })?;
        let mut opts = OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(QUEUE_FILE_MODE);
            opts.custom_flags(libc::O_NOFOLLOW);
        }
        let mut file = match opts.open(&self.ruta) {
            Ok(f) => f,
            Err(e) if is_symlink_error(&e) => {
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
        let line = serde_json::to_string(event).map_err(|e| ErrorEcs::Formato {
            ruta: self.ruta.display().to_string(),
            detalle: e.to_string(),
        })?;
        writeln!(file, "{}", line).map_err(|e| ErrorEcs::Escritura {
            ruta: self.ruta.display().to_string(),
            causa: e,
        })
    }
}

// ── Opt-In Capabilities ───────────────────────────────────────────────────

/// Capabilities declared by the client during initialization.
///
/// MEASURED: capabilities are **opt-in**; the agent only advertises what the
/// client requests (`docs/RE_ACP.md:320`). This module keeps its own capability
/// set to avoid depending on `subagentes.rs`; the root crate populates both
/// from the same `initialize` `_meta` object.
#[derive(Clone, Debug, Default)]
pub struct Capacidades {
    declaradas: BTreeSet<String>,
}

impl Capacidades {
    /// Creates an empty capability set (advertises nothing).
    pub fn nueva() -> Self {
        Capacidades::default()
    }

    /// Declares a capability. Returns `false` if it was already present.
    pub fn declara(&mut self, capability: &str) -> bool {
        self.declaradas.insert(capability.to_string())
    }

    /// Returns `true` if the client declared `capability`.
    pub fn pide(&self, capability: &str) -> bool {
        self.declaradas.contains(capability)
    }

    /// Returns all declared capabilities in sorted order.
    pub fn declaradas(&self) -> Vec<String> {
        self.declaradas.iter().cloned().collect()
    }

    /// Parses capability declarations from an ACP `_meta` JSON object.
    ///
    /// Supports both flag-per-key (`{"mdaemon/queue": true}`) and array form
    /// (`{"capacidades": ["mdaemon/queue"]}` or `"capabilities"`).
    pub fn desde_meta(meta: &Value) -> Self {
        let mut caps = Capacidades::nueva();
        if let Some(obj) = meta.as_object() {
            for (key, value) in obj {
                if key == "capacidades" || key == "capabilities" {
                    if let Some(list) = value.as_array() {
                        for entry in list {
                            if let Some(s) = entry.as_str() {
                                caps.declara(s);
                            }
                        }
                    }
                } else if value.as_bool() == Some(true) {
                    caps.declara(key);
                }
            }
        }
        caps
    }
}

// ── Extensions (registered by root) ───────────────────────────────────────

/// Returns the extension methods exposed by this module as `(method, summary)`
/// pairs.
///
/// The root crate maps these into `protocol_acp::Extension { namespace:
/// "mdaemon", .. }` (see `rust-core/src/protocol_acp.rs`), keeping this module
/// decoupled from crate-internal protocol types.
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

/// Returns the methods advertised to a client that declared
/// [`CAPACIDAD_COLA`]; returns an empty list otherwise.
pub fn anuncios(capabilities: &Capacidades) -> Vec<(&'static str, &'static str)> {
    if capabilities.pide(CAPACIDAD_COLA) {
        extensiones()
    } else {
        Vec::new()
    }
}

// ── Dispatcher (thin JSON layer for the root crate) ───────────────────────

/// Supported dispatcher action names.
pub const ACCIONES: &[&str] = &["listar", "encolar", "actualizar", "borrar", "redirigir"];

/// Executes a queue action from JSON parameters and returns a JSON payload
/// (`{"ok": true, ...}`) or a typed [`ErrorCola`].
///
/// The root crate wires this directly to `mdaemon/queue/*` or an MCP tool.
pub fn opera(
    queue: &mut Cola,
    action: &str,
    params: &Value,
    now_s: u64,
) -> Result<Value, ErrorCola> {
    match action {
        "listar" => {
            let filter = filter_from_json(params);
            let list = queue.listar(&filter)?;
            let messages: Vec<Value> = list.iter().map(Mensaje::a_json).collect();
            Ok(json!({
                "ok": true,
                "messages_in_queued": messages,
                "total": list.len(),
            }))
        }
        "encolar" => {
            let req = enqueue_request_from_json(params)?;
            let msg = queue.encolar(req, now_s)?;
            Ok(json!({ "ok": true, "message": msg.a_json() }))
        }
        "actualizar" => {
            let req = update_request_from_json(params)?;
            let msg = queue.actualizar(req, now_s)?;
            Ok(json!({ "ok": true, "message": msg.a_json() }))
        }
        "borrar" => {
            let id = required_str(params, "id")?;
            let msg = queue.borrar(&id, now_s)?;
            Ok(json!({ "ok": true, "message": msg.a_json() }))
        }
        "redirigir" => {
            let id = required_str(params, "id")?;
            let priority = params.get("priority").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let msg = queue.redirigir(&id, priority, now_s)?;
            Ok(json!({ "ok": true, "message": msg.a_json() }))
        }
        other => Err(ErrorCola::AccionDesconocida {
            accion: other.to_string(),
        }),
    }
}

/// Reads an optional string field from JSON parameters.
fn optional_str(params: &Value, field: &str) -> Option<String> {
    params.get(field).and_then(|v| v.as_str()).map(String::from)
}

/// Reads a required string field from JSON parameters.
fn required_str(params: &Value, field: &str) -> Result<String, ErrorCola> {
    optional_str(params, field).ok_or_else(|| ErrorCola::PeticionIncompleta {
        campo: field.to_string(),
    })
}

/// Parses a listing filter from JSON parameters.
fn filter_from_json(params: &Value) -> FiltroCola {
    FiltroCola {
        sesion: optional_str(params, "session_id"),
        limite: params.get("limit").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
    }
}

/// Parses an enqueue request from JSON parameters.
fn enqueue_request_from_json(params: &Value) -> Result<PeticionEncolar, ErrorCola> {
    Ok(PeticionEncolar {
        sesion: required_str(params, "session_id")?,
        texto: required_str(params, "text")?,
        prioridad: params.get("priority").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        id: optional_str(params, "id"),
    })
}

/// Parses an update request from JSON parameters.
fn update_request_from_json(params: &Value) -> Result<PeticionActualizar, ErrorCola> {
    Ok(PeticionActualizar {
        id: required_str(params, "id")?,
        texto: optional_str(params, "text"),
        prioridad: params
            .get("priority")
            .and_then(|v| v.as_i64())
            .map(|v| v as i32),
    })
}

/// Returns the current Unix epoch timestamp in seconds.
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

    /// Builds a single-session queue preloaded with three messages.
    fn sample_queue() -> Cola {
        let mut queue = Cola::con_sesiones(&["s1"]);
        queue
            .encolar(PeticionEncolar::nueva("s1", "hello"), 10)
            .unwrap();
        queue
            .encolar(PeticionEncolar::nueva("s1", "how are you"), 20)
            .unwrap();
        queue
            .encolar(PeticionEncolar::nueva("s1", "goodbye"), 30)
            .unwrap();
        queue
    }

    #[test]
    fn enqueue_and_list_preserve_order() {
        let queue = sample_queue();
        let list = queue.listar(&FiltroCola::default()).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].texto, "hello");
        assert_eq!(list[1].texto, "how are you");
        assert_eq!(list[2].texto, "goodbye");
        // Active positions are 1, 2, 3 in queue order.
        assert_eq!(list[0].posicion, 1);
        assert_eq!(list[2].posicion, 3);
        assert_eq!(queue.total(), 3);
    }

    #[test]
    fn priority_orders_enqueued_messages() {
        let mut queue = Cola::con_sesiones(&["s1"]);
        queue
            .encolar(PeticionEncolar::nueva("s1", "normal"), 1)
            .unwrap();
        queue
            .encolar(PeticionEncolar::nueva("s1", "urgent").con_prioridad(9), 2)
            .unwrap();
        let list = queue.listar(&FiltroCola::default()).unwrap();
        assert_eq!(list[0].texto, "urgent");
        assert_eq!(list[1].texto, "normal");
    }

    #[test]
    fn update_preserves_message_identity() {
        let mut queue = sample_queue();
        let id = queue.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        let updated = queue
            .actualizar(
                PeticionActualizar::nueva(&id).con_texto("hello again"),
                50,
            )
            .unwrap();
        // Message remains in the queue with its original ID, session, and creation time.
        assert_eq!(updated.id, id);
        assert_eq!(updated.sesion, "s1");
        assert_eq!(updated.texto, "hello again");
        assert_eq!(
            updated.creado_s, 10,
            "creation timestamp must be preserved"
        );
        let list = queue.listar(&FiltroCola::default()).unwrap();
        assert_eq!(list.len(), 3);
        assert!(list.iter().any(|m| m.id == id && m.texto == "hello again"));
    }

    #[test]
    fn delete_removes_from_queue_but_leaves_history_trace() {
        let mut queue = sample_queue();
        let id = queue.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        let deleted = queue.borrar(&id, 40).unwrap();
        assert_eq!(deleted.id, id);
        // 1) No longer present in the queue.
        assert!(queue.buscar(&id).is_none());
        let list = queue.listar(&FiltroCola::default()).unwrap();
        assert_eq!(list.len(), 2);
        assert!(!list.iter().any(|m| m.id == id));
        // 2) Recorded in history with its reason.
        let event = queue
            .historial()
            .iter()
            .find(|e| e.mensaje_id == id && e.accion == Accion::Eliminado)
            .expect("deletion must leave a trace in history");
        assert_eq!(event.motivo, "borrado de la cola");
    }

    #[test]
    fn steer_moves_message_to_front_without_losing_fields() {
        let mut queue = sample_queue();
        let id = queue.listar(&FiltroCola::default()).unwrap()[2].id.clone();
        let before = queue.buscar(&id).cloned().unwrap();
        let steered = queue.redirigir(&id, 5, 60).unwrap();
        // Original identity, session, text, and creation time stay intact.
        assert_eq!(steered.id, before.id);
        assert_eq!(steered.sesion, before.sesion);
        assert_eq!(steered.texto, before.texto);
        assert_eq!(steered.creado_s, before.creado_s);
        // Priority, steered flag, and queue position update.
        assert_eq!(steered.prioridad, 5);
        assert!(steered.dirigido);
        assert_eq!(steered.posicion, 1);
        let list = queue.listar(&FiltroCola::default()).unwrap();
        assert_eq!(list[0].id, id);
        assert_eq!(list.len(), 3, "all messages must remain present");
    }

    #[test]
    fn duplicate_message_returns_typed_error() {
        let mut queue = sample_queue();
        let id = queue.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        let err = queue
            .encolar(PeticionEncolar::nueva("s1", "other").con_id(&id), 70)
            .unwrap_err();
        assert_eq!(err, ErrorCola::MensajeDuplicado { id: id.clone() });
        assert_eq!(err.code(), "duplicado");
    }

    #[test]
    fn unknown_session_returns_typed_error() {
        let mut queue = Cola::con_sesiones(&["s1"]);
        let err = queue
            .encolar(PeticionEncolar::nueva("s9", "hello"), 80)
            .unwrap_err();
        assert_eq!(
            err,
            ErrorCola::SesionDesconocida {
                sesion: "s9".into()
            }
        );
        assert_eq!(err.code(), "sesion_inexistente");
        // Listing for an unknown session returns the same error code.
        let filter = FiltroCola {
            sesion: Some("s9".to_string()),
            limite: 0,
        };
        assert_eq!(
            queue.listar(&filter).unwrap_err().code(),
            "sesion_inexistente"
        );
    }

    #[test]
    fn empty_queue_returns_typed_error() {
        let queue = Cola::con_sesiones(&["s1"]);
        let err = queue.listar(&FiltroCola::default()).unwrap_err();
        assert_eq!(err, ErrorCola::ColaVacia);
        assert_eq!(err.code(), "cola_vacia");
        // Peeking the next message on an empty queue also returns ColaVacia.
        assert_eq!(queue.siguiente("s1").unwrap_err(), ErrorCola::ColaVacia);
    }

    #[test]
    fn consumed_message_returns_typed_error_on_mutation() {
        let mut queue = sample_queue();
        let id = queue.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        let consumed = queue.consumir("s1", 90).unwrap();
        assert_eq!(consumed.id, id);
        assert_eq!(consumed.estado, EstadoMensaje::Consumido);
        // Modifying after delivery yields MensajeYaConsumido.
        let err = queue
            .actualizar(PeticionActualizar::nueva(&id), 91)
            .unwrap_err();
        assert_eq!(err, ErrorCola::MensajeYaConsumido { id: id.clone() });
        assert_eq!(err.code(), "ya_consumido");
        // Deleting and steering are also rejected.
        assert_eq!(queue.borrar(&id, 92).unwrap_err().code(), "ya_consumido");
        assert_eq!(
            queue.redirigir(&id, 1, 93).unwrap_err().code(),
            "ya_consumido"
        );
    }

    #[test]
    fn history_explains_each_state_change() {
        let mut queue = sample_queue();
        let id = queue.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        queue
            .actualizar(PeticionActualizar::nueva(&id).con_texto("updated"), 100)
            .unwrap();
        queue.redirigir(&id, 3, 110).unwrap();
        queue.consumir("s1", 120).unwrap();
        let events: Vec<&Evento> = queue
            .historial()
            .iter()
            .filter(|e| e.mensaje_id == id)
            .collect();
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].accion, Accion::Encolado);
        assert_eq!(events[1].accion, Accion::Actualizado);
        assert!(events[1].motivo.contains("texto"));
        assert_eq!(events[2].accion, Accion::Redirigido);
        assert!(events[2].motivo.contains("prioridad 3"));
        assert_eq!(events[3].accion, Accion::Consumido);
        // Sequence numbers strictly increase.
        assert!(events[0].seq < events[1].seq && events[1].seq < events[3].seq);
    }

    #[test]
    fn queue_save_and_load_round_trip() {
        let queue = sample_queue();
        let path = std::env::temp_dir().join(format!("md-queue-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        queue.guarda(&path).unwrap();
        let loaded = Cola::carga(&path).unwrap();
        let list = loaded.listar(&FiltroCola::default()).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].texto, "hello");
        assert_eq!(loaded.sesiones(), &["s1".to_string()]);
        // A missing file loads as an empty queue rather than an error.
        let missing_path = std::env::temp_dir().join("md-queue-does-not-exist.json");
        let _ = fs::remove_file(&missing_path);
        assert_eq!(Cola::carga(&missing_path).unwrap().total(), 0);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn atomic_save_leaves_no_stray_staging_files() {
        // MEASURED: staging (`create_new`) + `fsync` + `rename` ensures no
        // partial file is visible and no staging file remains afterward.
        let dir = std::env::temp_dir().join(format!("md-queue-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("queue.json");
        let queue = sample_queue();
        queue.guarda(&path).unwrap();
        // 1) Destination exists with valid serialized queue JSON.
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("mensajes"));
        // 2) No staging files remain in the directory.
        let leftovers: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n != "queue.json")
            .collect();
        assert!(leftovers.is_empty(), "leftover staging files: {:?}", leftovers);
        // 3) Saving again replaces the file cleanly without failing or duplicating.
        queue.guarda(&path).unwrap();
        assert_eq!(Cola::carga(&path).unwrap().total(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_is_not_followed_on_save_or_load() {
        // MEASURED: with `O_NOFOLLOW`, `open(2)` fails with `ELOOP` when the
        // final path component is a symbolic link.
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("md-queue-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.json");
        fs::write(
            &victim,
            "{\"mensajes\":[],\"sesiones\":[],\"historial\":[],\"contador\":0,\"secuencia\":0}",
        )
        .unwrap();
        let link = dir.join("queue.json");
        let _ = fs::remove_file(&link);
        symlink(&victim, &link).unwrap();

        // 1) Loading through a symlink returns a typed error without reading the victim.
        let err = Cola::carga(&link).unwrap_err();
        assert_eq!(err.code(), "simbolo");

        // 2) Saving over a symlink replaces the link via `rename` without writing to the victim.
        let queue = sample_queue();
        queue.guarda(&link).unwrap();
        let victim_after = fs::read_to_string(&victim).unwrap();
        assert!(
            !victim_after.contains("hello"),
            "must not write through symlink"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn journal_refuses_symlink_target() {
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("md-queue-journal-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.ndjson");
        fs::write(&victim, "").unwrap();
        let link = dir.join("journal.ndjson");
        let _ = fs::remove_file(&link);
        symlink(&victim, &link).unwrap();
        let mut bus = BusNdjson::new(&link);
        let queue = sample_queue();
        let err = queue.publica(&mut bus, 0).unwrap_err();
        assert_eq!(err.code(), "simbolo");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn errors_are_typed_with_stable_codes() {
        // C-GOOD-ERR: library errors implement Error and Display.
        let err = ErrorCola::ColaVacia;
        assert_eq!(err.code(), "cola_vacia");
        assert!(!err.to_string().is_empty());
        let as_error: &dyn std::error::Error = &err;
        assert!(!as_error.to_string().is_empty());
        // I/O errors also expose their underlying cause via `source()`.
        let io_err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "permission denied");
        let ecs = ErrorEcs::Lectura {
            ruta: "/x".to_string(),
            causa: io_err,
        };
        assert_eq!(ecs.code(), "lectura");
        assert!(!ecs.to_string().is_empty());
        // Call `source` fully qualified to avoid importing the trait in the test.
        assert!(std::error::Error::source(&ecs).is_some());
    }

    #[test]
    fn changes_publish_incrementally_to_bus() {
        let queue = sample_queue();
        let mut bus = BusEnMemoria::default();
        let published = queue.publica(&mut bus, 0).unwrap();
        assert_eq!(published, 3);
        assert_eq!(bus.eventos.len(), 3);
        assert_eq!(bus.eventos[0].accion, Accion::Encolado);
        // Publishing again from the latest sequence emits nothing.
        let none = queue.publica(&mut bus, 3).unwrap();
        assert_eq!(none, 0);
        assert_eq!(bus.eventos.len(), 3);
    }

    #[test]
    fn queue_info_returns_only_queued_messages() {
        let mut queue = sample_queue();
        let id = queue.listar(&FiltroCola::default()).unwrap()[0].id.clone();
        queue.consumir("s1", 130).unwrap();
        let info = queue.info();
        assert_eq!(info["ok"], json!(true));
        let queued = info["messages_in_queued"].as_array().unwrap();
        assert_eq!(queued.len(), 2);
        // Consumed message leaves active info but remains searchable by ID.
        assert!(!queued.iter().any(|m| m["id"] == json!(id)));
        assert!(queue.buscar(&id).is_some());
    }

    #[test]
    fn dispatcher_handles_all_five_actions() {
        let mut queue = Cola::con_sesiones(&["s1"]);
        let enqueued = opera(
            &mut queue,
            "encolar",
            &json!({"session_id": "s1", "text": "hello"}),
            200,
        )
        .unwrap();
        let id = enqueued["message"]["id"].as_str().unwrap().to_string();
        let updated = opera(
            &mut queue,
            "actualizar",
            &json!({"id": id, "text": "hello2"}),
            201,
        )
        .unwrap();
        assert_eq!(updated["message"]["text"], json!("hello2"));
        let steered = opera(
            &mut queue,
            "redirigir",
            &json!({"id": id, "priority": 7}),
            202,
        )
        .unwrap();
        assert_eq!(steered["message"]["priority"], json!(7));
        let listed = opera(&mut queue, "listar", &json!({}), 203).unwrap();
        assert_eq!(listed["total"], json!(1));
        let deleted = opera(&mut queue, "borrar", &json!({"id": id}), 204).unwrap();
        assert_eq!(deleted["ok"], json!(true));
        // Unknown action and missing required field return typed errors.
        assert_eq!(
            opera(&mut queue, "unknown_action", &json!({}), 205)
                .unwrap_err()
                .code(),
            "accion_desconocida"
        );
        assert_eq!(
            opera(&mut queue, "borrar", &json!({}), 206)
                .unwrap_err()
                .code(),
            "peticion_incompleta"
        );
    }

    #[test]
    fn queue_is_not_advertised_without_client_opt_in() {
        // MEASURED: opt-in is mutual (`docs/RE_ACP.md:320`).
        let empty = Capacidades::nueva();
        assert!(anuncios(&empty).is_empty());
        let mut declared = Capacidades::nueva();
        assert!(declared.declara(CAPACIDAD_COLA));
        let advertised = anuncios(&declared);
        assert_eq!(advertised.len(), 5);
        assert!(advertised.iter().any(|(m, _)| *m == "queue/steer"));
    }

    #[test]
    fn extensions_match_actions_without_duplicates() {
        let exts = extensiones();
        assert_eq!(exts.len(), ACCIONES.len());
        let names: Vec<&str> = exts.iter().map(|(m, _)| *m).collect();
        assert!(names.contains(&"queue/list"));
        assert!(names.contains(&"queue/enqueue"));
        assert!(names.contains(&"queue/update"));
        assert!(names.contains(&"queue/delete"));
        assert!(names.contains(&"queue/steer"));
        // Every method name must be unique.
        let mut sorted = names.clone();
        sorted.sort();
        let before = sorted.len();
        sorted.dedup();
        assert_eq!(before, sorted.len());
    }
}
