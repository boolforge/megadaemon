//! Los saldos de los proveedores: cada uno con su candado, y el reloj que
//! los refresca sin rafagas.
//!
//! # ORIGEN (puerto directo, MIT)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `mizaawa/ZakoProxyCLI` | `src/providers/balances.rs` | `SessionLocks` / `run_balance_refresh` / `balance_timer` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # QUE SE TRASPLANTA (la idea, no el fichero)
//!
//! 1. UNA credencial de un solo uso no se puede usar a la vez desde dos sitios:
//!    por eso hay un candado POR PROVEEDOR y no uno global (un candado global
//!    serializaria proveedores que no se estorban entre si).
//! 2. El candado se OLVIDA solo: si nadie lo tiene, no ocupa memoria (el
//!    upstream usa `Weak` para exactamente eso).
//! 3. El refresco de saldos es un RELOJ: una pasada immediata al arrancar y
//!    luego una cada cinco minutos.
//! 4. Los ticks perdidos SE SALTAN (no hay rafaga de recuperacion): si el
//!    proceso estuvo parado dos horas, al volver se hace UNA pasada, no
//!    ochenta.
//!
//! # ADAPTACIONES (por que no es una copia)
//!
//! * `tokio::sync::Mutex` (async) -> `std::sync::Mutex` (sincrono) con la
//!   API de cierre (`con_candado`): el candado se usa dentro de un ambito y no
//!   se sale del daemon con el candado cogido.
//! * `tokio::time::interval` con `MissedTickBehavior::Skip` -> `RelojRefresco`,
//!   que hace el MISMO calculo con aritmetica y sin reloj de pared.
//! * El bucle async que refresca en paralelo (3 a la vez) se queda en el
//!   llamante: aqui solo queda la politica (a quien se refresca y cuando).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

/// Cada cuanto se refrescan los saldos (5 minutos).
pub const PERIODO_REFRESCO: Duration = Duration::from_secs(5 * 60);

/// Los candados de credenciales: uno POR PROVEEDOR, no uno global.
///
/// El candado se guarda con `Weak`: cuando nadie lo tiene, la entrada
/// desaparece sola (no hace falta limpiarla a mano).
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

    /// El candado de un identificador (o uno nuevo), sin cogerlo.
    fn gate(&self, id: &str) -> Arc<Mutex<()>> {
        let mut gates = self.gates.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(gate) = gates.get(id).and_then(Weak::upgrade) {
            return gate;
        }
        // Se limpian las entradas que ya no tiene nadie.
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
        // El candado se suelta ANTES que el gate: si no, el guard vive mas que
        // el Arc que lo presto.
        let resultado = match gate.try_lock() {
            Ok(guard) => {
                let _guard = guard;
                Some(f())
            }
            Err(std::sync::TryLockError::Poisoned(p)) => {
                // El hilo anterior panic con el candado cogido: se sigue.
                let _guard = p.into_inner();
                Some(f())
            }
            Err(std::sync::TryLockError::WouldBlock) => None,
        };
        resultado
    }

    /// Usa el candado de un identificador, ESPERANDO a que se libere.
    pub fn con_candado_bloqueando<T>(&self, id: &str, f: impl FnOnce() -> T) -> T {
        let gate = self.gate(id);
        let _guard = gate.lock().unwrap_or_else(PoisonError::into_inner);
        f()
    }

    /// Si el candado de un identificador esta libre ahora mismo.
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

    /// Cuantas entradas quedan con el candado vivo.
    #[must_use]
    pub fn entradas(&self) -> usize {
        let gates = self.gates.lock().unwrap_or_else(PoisonError::into_inner);
        gates.values().filter(|g| g.strong_count() != 0).count()
    }
}

/// El reloj del refresco: una pasada immediata y luego una cada periodo.
///
/// Los ticks PERDIDOS se saltan: al volver de una parada larga se hace una
/// sola pasada (la del instante programado siguiente), no una por cada tick
/// que paso mientras el proceso estaba parado.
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

    /// El reloj por defecto: cinco minutos desde ahora.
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

        // Un hilo "usa" la credencial de sitio-a y la tiene cogida.
        let c2 = Arc::clone(&cierres);
        let h = std::thread::spawn(move || {
            c2.con_candado("sitio-a", || {
                let _ = listo_tx.send(());
                let _ = suelta_rx.recv();
            });
        });
        listo_rx.recv().expect("el hilo cogio el candado");

        // El mismo identificador esta ocupado...
        assert!(
            cierres.con_candado("sitio-a", || ()).is_none(),
            "sitio-a deberia estar ocupado"
        );
        // ...pero otro identificador NO: no hay un candado global.
        assert!(
            cierres.con_candado("sitio-b", || 7).is_some(),
            "sitio-b deberia estar libre"
        );
        assert!(!cierres.esta_libre("sitio-a"));
        assert!(cierres.esta_libre("sitio-b"));

        // Al soltarlo, se puede volver a usar.
        let _ = suelta_tx.send(());
        h.join().expect("el hilo termino");
        assert_eq!(cierres.con_candado("sitio-a", || 1), Some(1));
    }

    #[test]
    fn el_candado_olvidado_no_ocupa_memoria() {
        let cierres = CierresSesion::nuevo();
        assert_eq!(cierres.con_candado("sitio-a", || ()), Some(()));
        // Nadie lo tiene: la entrada viva se olvida al siguiente uso.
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
        // Tras una parada larga se hace UNA pasada (la del instante
        // programado siguiente), no una por cada tick perdido.
        let a1201 = inicio + Duration::from_secs(1201);
        assert!(reloj.toca(a1201));
        assert_eq!(reloj.tick(a1201), Some(inicio + Duration::from_secs(1200)));
        // Y no hay rafaga: el siguiente es a los 1500.
        assert!(!reloj.toca(a1201));
        assert_eq!(reloj.tick(a1201), None);
    }
}
