//! MegaDaemon v13.4 — Lease de tarea: una operacion en vuelo no es una tarea ociosa.
//!
//! Qué trae: un **lease** (reserva) por operacion en vuelo. Mientras hay una
//! operacion dentro, la tarea NO esta ociosa: el planificador no la puede
//! reciclar ni darla por perdida. Al soltar el lease (tambien si la operacion
//! se cancela o entra en panic) el reloj de inactividad vuelve a correr.
//!
//! De donde sale (puerto): `CeraCharlesCC/chatgpt-exec-mcp`, `src/session.rs`
//! (`Session`, `SessionLease`, `TerminalDelivery`, `lease()`). Alli el
//! `Drop` de `SessionLease` es lo que devuelve la sesion al mapa: es el patron
//! completo, no un contador manual que se pueda olvidar.
//!
//! Donde se usa en el daemon: `crate::task_scheduler` (una tarea en vuelo
//! bloqueada no se recoge por el barredor de ociosas) y `crate::agent_motor`.
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; los
//! identificadores van en ingles y los doc comments en espanol.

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
    /// Crea el estado de una tarea con el identificador dado.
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

    /// Marca la tarea como usada ahora: reinicia el reloj de inactividad.
    pub fn touch(&self) {
        if let Ok(mut last_used) = self.last_used.lock() {
            *last_used = Instant::now();
        }
    }

    /// ¿Hay alguna operacion en vuelo? Si la hay, la tarea no es reciclable.
    #[must_use]
    pub fn has_active_operations(&self) -> bool {
        self.active_operations.load(Ordering::SeqCst) != 0
    }

    /// Cuanto lleva la tarea sin tocarse. Un mutex envenenado cuenta como
    /// "recien tocada": es mejor no reciclar de mas que reciclar de menos.
    #[must_use]
    pub fn idle_for(&self) -> Duration {
        self.last_used
            .lock()
            .map(|last_used| last_used.elapsed())
            .unwrap_or_default()
    }

    /// Toma un lease: la tarea pasa a estar ocupada mientras el lease exista.
    #[must_use]
    pub fn lease(self: &Arc<Self>) -> TaskLease {
        self.active_operations.fetch_add(1, Ordering::SeqCst);
        self.touch();
        TaskLease {
            state: Arc::clone(self),
        }
    }
}

/// Reserva de una operacion en vuelo. Al soltarla, la tarea vuelve a estar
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
        // El reloj de inactividad vuelve a correr aunque la operacion se haya
        // cancelado: el Drop es la garantia, no una cuenta atras.
        self.state.touch();
        // El contador nunca baja de cero: un lease se crea solo tras
        // incrementarlo, asi que cada Drop tiene su incremento delante.
        self.state.active_operations.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Entrega terminal de una sesion: lo que se entrega cuando ya no hay mas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalDelivery {
    /// Error de captura, si lo hubo.
    pub capture_error: Option<String>,
    /// Referencia a la salida capturada.
    pub output_ref: Option<String>,
}

/// Hueco donde se guarda la entrega terminal de una sesion.
///
/// La entrega se registra **una vez**: una entrega ya registrada no se pisa
/// (si no, un error posterior taparia el resultado bueno), y se **toma una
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
    /// (es decir, si el hueco estaba vacio).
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

    /// Toma la entrega y deja el hueco vacio: la entrega se gasta una vez.
    #[must_use]
    pub fn take(&self) -> Option<TerminalDelivery> {
        let mut slot = self.slot.lock().ok()?;
        slot.take()
    }

    /// Consulta la entrega sin tomarla.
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
