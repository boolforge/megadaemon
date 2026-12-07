//! The balances of the suppliers: each one with its lock, and the clock that
//! It refreshes them without gusts.
//!
//! # ORIGEN (puerto directo, MIT)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `mizaawa/ZakoProxyCLI` | `src/providers/balances.rs` | `SessionLocks` / `run_balance_refresh` / `balance_timer` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # THAT IS TRANSPLANT (the idea, not the file)
//!
//! 1. ONE single-use credential cannot be used at the same time from two sites:
//! That's why there is a lock PER SUPPLIER and not a global one (a global lock
//! would serialize providers that do not interfere with each other).
//! 2. The lock FORGET by itself: if no one has it, it does not take up memory (the
//!    upstream usa `Weak` para exactamente eso).
//! 3. The balance refresher is a CLOCK: an immediate pass when starting and
//! then one every five minutes.
//! 4. Lost ticks are SKIPPED (no recovery burst): if the
//! The process was stopped for two hours, when it came back it made ONE pass, no
//!    ochenta.
//!
//! # ADAPTATIONS (because it is not a copy)
//!
//! * `tokio::sync::Mutex` (async) -> `std::sync::Mutex` (sincrono) con la
//!   API de cierre (`con_candado`): el candado se usa dentro de un ambito y no
//! It leaves the daemon with the lock taken.
//! * `tokio::time::interval` con `MissedTickBehavior::Skip` -> `RelojRefresco`,
//! that does the SAME calculation with arithmetic and without a wall clock.
//! * The async loop that refreshes in parallel (3 at a time) stays in the
//! caller: here only politics remains (who is refreshed and when).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

/// How often are the balances refreshed (5 minutes).
pub const PERIODO_REFRESCO: Duration = Duration::from_secs(5 * 60);

/// Credential locks: one PER SUPPLIER, not a global one.
///
/// El candado se guarda con `Weak`: cuando nadie lo tiene, la entrada
/// It disappears on its own (no need to clean it by hand).
#[derive(Debug, Default)]
pub struct CierresSesion {
    gates: Mutex<HashMap<String, Weak<Mutex<()>>>>,
}

impl CierresSesion {
    /// Un conjunto de candados vacio.
    #[must_use]
    pub fn nuevo() -> Self {
        Self {
            gates: Mutex::new(HashMap::new()),
        }
    }

    /// The padlock of an identifier (or a new one), without picking it up.
    fn gate(&self, id: &str) -> Arc<Mutex<()>> {
        let mut gates = self.gates.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(gate) = gates.get(id).and_then(Weak::upgrade) {
            return gate;
        }
        // The entries that no one already has are cleaned.
        gates.retain(|_, gate| gate.strong_count() != 0);
        let gate = Arc::new(Mutex::new(()));
        gates.insert(id.to_owned(), Arc::downgrade(&gate));
        gate
    }

    /// Usa el candado de un identificador: `None` si otro lo tiene ahora.
    ///
    /// El candado se suelta al terminar `f`: nunca sale del daemon cogido.
    pub fn con_candado<T>(&self, id: &str, f: impl FnOnce() -> T) -> Option<T> {
        let gate = self.gate(id);
        // The padlock is released BEFORE the gate: if not, the guard lives longer than
        // the Arc that lent it.
        let resultado = match gate.try_lock() {
            Ok(guard) => {
                let _guard = guard;
                Some(f())
            }
            Err(std::sync::TryLockError::Poisoned(p)) => {
                // The previous thread panicked with the lock taken: it continues.
                let _guard = p.into_inner();
                Some(f())
            }
            Err(std::sync::TryLockError::WouldBlock) => None,
        };
        resultado
    }

    /// Use the lock on a handle, WAITING for it to release.
    pub fn con_candado_bloqueando<T>(&self, id: &str, f: impl FnOnce() -> T) -> T {
        let gate = self.gate(id);
        let _guard = gate.lock().unwrap_or_else(PoisonError::into_inner);
        f()
    }

    /// If the lock of an identifier is free right now.
    pub fn esta_libre(&self, id: &str) -> bool {
        let gate = self.gate(id);
        let resultado = match gate.try_lock() {
            Ok(guard) => {
                let _guard = guard;
                true
            }
            Err(std::sync::TryLockError::Poisoned(p)) => {
                drop(p.into_inner());
                true
            }
            Err(std::sync::TryLockError::WouldBlock) => false,
        };
        resultado
    }

    /// How many tickets are left with the lock alive?
    #[must_use]
    pub fn entradas(&self) -> usize {
        let gates = self.gates.lock().unwrap_or_else(PoisonError::into_inner);
        gates.values().filter(|g| g.strong_count() != 0).count()
    }
}

/// The refreshment clock: one immediate pass and then one each period.
///
/// LOST ticks are skipped: when returning from a long stop a
/// single pass (that of the next programmed instant), not one for each tick
/// What happened while the process was stopped.
#[derive(Debug, Clone)]
pub struct RelojRefresco {
    anchor: Instant,
    periodo: Duration,
    servido: Option<u64>,
}

impl RelojRefresco {
    /// Un reloj que empieza en `ancla` y cada `periodo`.
    ///
    /// El primer tick es INMEDIATO (en el ancla).
    #[must_use]
    pub fn nuevo(ancla: Instant, periodo: Duration) -> Self {
        Self {
            anchor: ancla,
            periodo,
            servido: None,
        }
    }

    /// The default clock: five minutes from now.
    #[must_use]
    pub fn por_defecto() -> Self {
        Self::nuevo(Instant::now(), PERIODO_REFRESCO)
    }

    /// El instante del tick que se serviria ahora (el programado, no `ahora`).
    #[must_use]
    pub fn instante_programado(&self, ahora: Instant) -> Instant {
        match self.servido {
            None => self.anchor,
            Some(_) => {
                let p = self.periodo.as_nanos().max(1);
                let pasado = ahora.saturating_duration_since(self.anchor).as_nanos();
                let k = u64::try_from(pasado / p).unwrap_or(u64::MAX);
                self.instante(k)
            }
        }
    }

    /// Si toca un tick en `ahora`.
    #[must_use]
    pub fn toca(&self, ahora: Instant) -> bool {
        match self.servido {
            None => true,
            Some(k) => self.instante(k + 1) <= ahora,
        }
    }

    /// Sirve el tick: devuelve el instante servido, o `None` si todavia no
    /// tocaba.
    pub fn tick(&mut self, ahora: Instant) -> Option<Instant> {
        if !self.toca(ahora) {
            return None;
        }
        let servido = match self.servido {
            None => 0,
            Some(_) => {
                let p = self.periodo.as_nanos().max(1);
                let pasado = ahora.saturating_duration_since(self.anchor).as_nanos();
                u64::try_from(pasado / p).unwrap_or(u64::MAX)
            }
        };
        let instante = self.instante(servido);
        self.servido = Some(servido);
        Some(instante)
    }

    fn instante(&self, k: u64) -> Instant {
        let k32 = u32::try_from(k).unwrap_or(u32::MAX);
        self.anchor + self.periodo.saturating_mul(k32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn las_credenciales_de_un_solo_uso_se_serializan_por_proveedor() {
        let cierres = Arc::new(CierresSesion::nuevo());
        let (listo_tx, listo_rx) = mpsc::channel();
        let (suelta_tx, suelta_rx) = mpsc::channel();

        // A thread "uses" the site-a credential and has it.
        let c2 = Arc::clone(&cierres);
        let h = std::thread::spawn(move || {
            c2.con_candado("sitio-a", || {
                let _ = listo_tx.send(());
                let _ = suelta_rx.recv();
            });
        });
        listo_rx.recv().expect("el hilo cogio el candado");

        // The same identifier is busy...
        assert!(
            cierres.con_candado("sitio-a", || ()).is_none(),
            "sitio-a deberia estar ocupado"
        );
        // ...but another identifier NOT: there is no global lock.
        assert!(
            cierres.con_candado("sitio-b", || 7).is_some(),
            "sitio-b deberia estar libre"
        );
        assert!(!cierres.esta_libre("sitio-a"));
        assert!(cierres.esta_libre("sitio-b"));

        // When released, it can be used again.
        let _ = suelta_tx.send(());
        h.join().expect("el hilo termino");
        assert_eq!(cierres.con_candado("sitio-a", || 1), Some(1));
    }

    #[test]
    fn el_candado_olvidado_no_ocupa_memoria() {
        let cierres = CierresSesion::nuevo();
        assert_eq!(cierres.con_candado("sitio-a", || ()), Some(()));
        // Nobody has it: the live input is forgotten upon next use.
        assert_eq!(cierres.con_candado("sitio-b", || ()), Some(()));
        assert_eq!(cierres.entradas(), 0);
    }

    #[test]
    fn el_reloj_pasa_inmediato_y_luego_cada_cinco_minutos_sin_rafaga() {
        let inicio = Instant::now();
        let mut reloj = RelojRefresco::nuevo(inicio, Duration::from_secs(300));
        // La primera pasada es inmediata.
        assert_eq!(reloj.tick(inicio), Some(inicio));
        // A los 299 segundos todavia no toca.
        let a299 = inicio + Duration::from_secs(299);
        assert!(!reloj.toca(a299));
        assert_eq!(reloj.tick(a299), None);
        // A los 300, si.
        let a300 = inicio + Duration::from_secs(300);
        assert!(reloj.toca(a300));
        assert_eq!(reloj.tick(a300), Some(a300));
        // After a long stop, ONE pass is made (the one at the instant
        // scheduled next), not one for each lost tick.
        let a1201 = inicio + Duration::from_secs(1201);
        assert!(reloj.toca(a1201));
        assert_eq!(reloj.tick(a1201), Some(inicio + Duration::from_secs(1200)));
        // And there is no gust: the next one is at 1500.
        assert!(!reloj.toca(a1201));
        assert_eq!(reloj.tick(a1201), None);
    }
}
