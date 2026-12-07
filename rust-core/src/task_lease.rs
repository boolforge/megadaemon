//! MegaDaemon v13.4 — Lease de tarea: una operacion en vuelo no es una tarea ociosa.
//!
//! What it brings: a **lease** (reserve) per flight operation. While there is a
//! operation inside, the task is NOT idle: the scheduler cannot
//! recycle or give it up for lost. When releasing the lease (also if the operation
//! cancels or panics) the idle clock starts running again.
//!
//! De donde sale (puerto): `CeraCharlesCC/chatgpt-exec-mcp`, `src/session.rs`
//! (`Session`, `SessionLease`, `TerminalDelivery`, `lease()`). Alli el
//! `Drop` from `SessionLease` is what returns the session to the map: it is the pattern
//! complete, not a manual counter that can be forgotten.
//!
//! Where used in the daemon: `crate::task_scheduler` (an in-flight task
//! bloqueada no se recoge por el barredor de ociosas) y `crate::agent_motor`.
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; los
//! Identifiers are in English and the doc comments are in Spanish.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Estado compartido de una tarea o sesion viva.
#[derive(Debug)]
pub struct TaskState {
    id: String,
    active_operations: AtomicUsize,
    last_used: Mutex<Instant>,
}

impl TaskState {
    /// Creates the status of a task with the given identifier.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            id: id.into(),
            active_operations: AtomicUsize::new(0),
            last_used: Mutex::new(Instant::now()),
        })
    }

    /// Identificador de la tarea.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Mark the task as used now: reset the inactivity clock.
    pub fn touch(&self) {
        if let Ok(mut last_used) = self.last_used.lock() {
            *last_used = Instant::now();
        }
    }

    /// Are there any operations in flight? If there is, the task is not recyclable.
    #[must_use]
    pub fn has_active_operations(&self) -> bool {
        self.active_operations.load(Ordering::SeqCst) != 0
    }

    /// How long does the task last without being touched? A poisoned mutex counts as
    /// "recien tocada": es mejor no reciclar de mas que reciclar de menos.
    #[must_use]
    pub fn idle_for(&self) -> Duration {
        self.last_used
            .lock()
            .map(|last_used| last_used.elapsed())
            .unwrap_or_default()
    }

    /// Take a lease: the task becomes busy as long as the lease exists.
    #[must_use]
    pub fn lease(self: &Arc<Self>) -> TaskLease {
        self.active_operations.fetch_add(1, Ordering::SeqCst);
        self.touch();
        TaskLease {
            state: Arc::clone(self),
        }
    }
}

/// Reservation of an in-flight operation. When you release it, the task returns to
/// disponible (tambien si se cancela).
#[derive(Debug)]
pub struct TaskLease {
    state: Arc<TaskState>,
}

impl TaskLease {
    /// Identificador de la tarea reservada.
    #[must_use]
    pub fn id(&self) -> &str {
        self.state.id()
    }
}

impl Drop for TaskLease {
    fn drop(&mut self) {
        // The inactivity clock starts running again even if the operation has been completed.
        // canceled: the Drop is the guarantee, not a countdown.
        self.state.touch();
        // The counter never drops below zero: a lease is created only after
        // increase it, so each Drop has its increment in front of it.
        self.state.active_operations.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Terminal delivery of a session: what is delivered when there is no more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalDelivery {
    /// Error de captura, si lo hubo.
    pub capture_error: Option<String>,
    /// Referencia a la salida capturada.
    pub output_ref: Option<String>,
}

/// Space where the terminal delivery of a session is saved.
///
/// The delivery is recorded **once**: a delivery already recorded is not stepped on
/// (if not, a subsequent error would cover up the good result), and **a
/// vez**: quien la toma se la lleva.
#[derive(Debug, Default)]
pub struct DeliverySlot {
    slot: Mutex<Option<TerminalDelivery>>,
}

impl DeliverySlot {
    /// Crea un hueco vacio.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registra la entrega terminal. Devuelve `true` si se ha registrado
    /// (that is, if the hole was empty).
    pub fn record(&self, delivery: TerminalDelivery) -> bool {
        let Ok(mut slot) = self.slot.lock() else {
            return false;
        };
        if slot.is_some() {
            return false;
        }
        *slot = Some(delivery);
        true
    }

    /// Take the delivery and leave the slot empty: the delivery is spent once.
    #[must_use]
    pub fn take(&self) -> Option<TerminalDelivery> {
        let mut slot = self.slot.lock().ok()?;
        slot.take()
    }

    /// Check the delivery without taking it.
    #[must_use]
    pub fn peek(&self) -> Option<TerminalDelivery> {
        self.slot.lock().ok().and_then(|slot| slot.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lease_keeps_the_task_busy_until_it_is_dropped() {
        let state = TaskState::new("tarea-1");
        assert!(!state.has_active_operations());

        let lease = state.lease();
        assert!(state.has_active_operations());
        assert_eq!(lease.id(), "tarea-1");

        drop(lease);
        assert!(!state.has_active_operations());
    }

    #[test]
    fn dropping_the_lease_restarts_the_idle_clock() {
        let state = TaskState::new("tarea-2");
        std::thread::sleep(Duration::from_millis(50));
        let before = state.idle_for();
        assert!(
            before >= Duration::from_millis(40),
            "el reloj deberia haber corrido"
        );

        let lease = state.lease();
        std::thread::sleep(Duration::from_millis(50));
        assert!(state.idle_for() >= Duration::from_millis(40));

        drop(lease);
        let after = state.idle_for();
        assert!(
            after < before,
            "soltar el lease tiene que reiniciar el reloj: before={before:?} after={after:?}"
        );
    }

    #[test]
    fn two_leases_keep_the_task_busy_until_both_are_dropped() {
        let state = TaskState::new("tarea-3");
        let first = state.lease();
        let second = state.lease();
        drop(first);
        assert!(state.has_active_operations(), "queda un lease en vuelo");
        drop(second);
        assert!(!state.has_active_operations());
    }

    #[test]
    fn the_delivery_is_taken_once_and_the_first_record_wins() {
        let slot = DeliverySlot::new();
        let good = TerminalDelivery {
            capture_error: None,
            output_ref: Some("salida-1".to_string()),
        };
        let late = TerminalDelivery {
            capture_error: Some("error posterior".to_string()),
            output_ref: None,
        };

        assert!(slot.record(good.clone()));
        assert!(
            !slot.record(late.clone()),
            "una entrega ya registrada no se pisa"
        );
        assert_eq!(slot.peek(), Some(good.clone()));

        assert_eq!(slot.take(), Some(good));
        assert_eq!(slot.take(), None, "la entrega se gasta una vez");
        assert!(
            slot.record(late),
            "tras tomar, el hueco vuelve a estar vacio"
        );
    }
}
