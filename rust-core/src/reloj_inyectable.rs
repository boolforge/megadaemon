//! MegaDaemon v13.4 — Reloj inyectable: el muro y el monotonico no son lo mismo.
//!
//! Qué trae: la distincion entre **reloj de muro** (la hora que dice el sistema)
//! y **reloj monotonico** (el tiempo que realmente ha pasado). En un movil, un
//! reloj de muro puede avanzar horas mientras el proceso esta dormido
//! (hibernacion), puede saltar atras (NTP/RTC) y puede avanzar mas de lo
//! justo. Sin esa distincion, un plazo persistido se queda esperando
//! indefinidamente o se cumple antes de tiempo.
//!
//! De donde sale (puerto): `Jacksunwei/agy-companion`,
//! `crates/companion-core/src/update_policy.rs` (`Clock`, `SystemClock`,
//! `FakeClock`, `UpdateScheduler`, `ClockObservation`). Alli el reloj es
//! **inyectable** (`FakeClock` con `advance_awake` y `sleep_unix`) para que
//! la politica de actualizaciones se pruebe sin esperar y se pueda simular una
//! hibernacion.
//!
//! Donde se usa en el daemon: `crate::self_update` (el planificador de
//! actualizaciones) y `crate::task_scheduler` (los plazos del journal).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; los
//! identificadores van en ingles y los doc comments en espanol.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Tolerancia al comparar el reloj de muro con el monotonico (1 ms).
pub const CLOCK_TOLERANCE_MS: u64 = 1;

/// Fuente de tiempo. Todo lo que dependa del tiempo la toma de aqui, para que
/// se pueda probar sin esperar.
pub trait Clock {
    /// Milisegundos del reloj de muro (puede saltar).
    fn wall_now_ms(&self) -> u64;
    /// Tiempo monotono transcurrido desde un origen fijo (no salta).
    fn mono_now(&self) -> Duration;
}

/// El reloj de verdad.
#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    /// Crea el reloj con el instante actual como origen monotono.
    #[must_use]
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn wall_now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0)
    }

    fn mono_now(&self) -> Duration {
        self.origin.elapsed()
    }
}

/// Estado del reloj de mentira.
#[derive(Debug)]
struct FakeState {
    wall_ms: u64,
    mono: Duration,
}

/// Reloj de mentira: doble (muro + monotonico) y controlable.
#[derive(Debug)]
pub struct FakeClock {
    state: Mutex<FakeState>,
}

impl FakeClock {
    /// Reloj de mentira con el reloj de muro en `initial_wall_ms` y el
    /// monotonico a cero.
    #[must_use]
    pub fn new(initial_wall_ms: u64) -> Self {
        Self::with_mono(initial_wall_ms, Duration::ZERO)
    }

    /// Reloj de mentira con los dos relojes donde se quiere.
    #[must_use]
    pub fn with_mono(initial_wall_ms: u64, initial_mono: Duration) -> Self {
        Self {
            state: Mutex::new(FakeState {
                wall_ms: initial_wall_ms,
                mono: initial_mono,
            }),
        }
    }

    /// El proceso ha estado despierto: avanzan los dos relojes.
    pub fn advance_awake(&self, delta: Duration) {
        if let Ok(mut state) = self.state.lock() {
            state.wall_ms = state.wall_ms.saturating_add(duration_to_ms(delta));
            state.mono = state.mono.saturating_add(delta);
        }
    }

    /// El proceso ha estado dormido (hibernacion, `CLOCK_UPTIME_RAW`): el
    /// reloj de muro avanza y el monotonico **no**.
    pub fn sleep_unix(&self, delta: Duration) {
        if let Ok(mut state) = self.state.lock() {
            state.wall_ms = state.wall_ms.saturating_add(duration_to_ms(delta));
        }
    }

    /// Salto del reloj de muro (correccion NTP, CMOS, cambio de zona).
    pub fn set_wall_ms(&self, wall_ms: u64) {
        if let Ok(mut state) = self.state.lock() {
            state.wall_ms = wall_ms;
        }
    }
}

impl Default for FakeClock {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Clock for FakeClock {
    fn wall_now_ms(&self) -> u64 {
        self.state.lock().map(|state| state.wall_ms).unwrap_or(0)
    }

    fn mono_now(&self) -> Duration {
        self.state
            .lock()
            .map(|state| state.mono)
            .unwrap_or_default()
    }
}

fn duration_to_ms(delta: Duration) -> u64 {
    u64::try_from(delta.as_millis()).unwrap_or(u64::MAX)
}

/// Lo que ha pasado entre dos lecturas del reloj.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockObservation {
    /// El tiempo ha pasado como de costumbre.
    Normal,
    /// El reloj de muro ha avanzado mas que el tiempo real: el proceso estaba
    /// dormido (hibernacion) o el reloj ha dado un salto.
    Slept {
        /// Cuanto ha avanzado el reloj de muro de mas.
        wall_delta_ms: u64,
    },
    /// El reloj de muro ha ido hacia atras: lo que se guardo en el futuro
    /// puede quedarse esperando horas.
    JumpedBackwards {
        /// Cuanto ha retrocedido el reloj de muro.
        wall_delta_ms: u64,
    },
}

/// Compara dos lecturas del reloj y dice que ha pasado.
///
/// - Si el reloj de muro ha avanzado **mas** que el monotonic, el proceso ha
///   estado dormido o el reloj ha saltado hacia delante.
/// - Si el reloj de muro ha ido **atras**, hay un salto hacia atras.
/// - En cualquier otro caso, el tiempo ha pasado normal.
#[must_use]
pub fn observe(
    prev_wall_ms: u64,
    prev_mono: Duration,
    wall_now_ms: u64,
    mono_now: Duration,
) -> ClockObservation {
    if wall_now_ms < prev_wall_ms {
        return ClockObservation::JumpedBackwards {
            wall_delta_ms: prev_wall_ms - wall_now_ms,
        };
    }
    let wall_delta_ms = wall_now_ms - prev_wall_ms;
    let mono_delta_ms = duration_to_ms(mono_now.saturating_sub(prev_mono));
    if wall_delta_ms > mono_delta_ms.saturating_add(CLOCK_TOLERANCE_MS) {
        ClockObservation::Slept {
            wall_delta_ms: wall_delta_ms - mono_delta_ms,
        }
    } else {
        ClockObservation::Normal
    }
}

/// Reancla un plazo persistido que ha quedado en el futuro por un salto de
/// reloj.
///
/// Devuelve el plazo corregido **en el reloj monotonico**, o `None` si el
/// plazo no estaba en el futuro y no hay nada que corregir. Sin esto, un
/// salto hacia atras del reloj deja al daemon esperando hasta que el reloj
/// recupere, que puede tardar horas.
#[must_use]
pub fn clamp_future_deadline(
    deadline_wall_ms: u64,
    wall_now_ms: u64,
    mono_now: Duration,
) -> Option<Duration> {
    if deadline_wall_ms <= wall_now_ms {
        return None;
    }
    let remaining_ms = deadline_wall_ms - wall_now_ms;
    Some(mono_now.saturating_add(Duration::from_millis(remaining_ms)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn awake_time_moves_both_clocks() {
        let clock = FakeClock::new(1_000);
        clock.advance_awake(Duration::from_millis(500));
        assert_eq!(clock.wall_now_ms(), 1_500);
        assert_eq!(clock.mono_now(), Duration::from_millis(500));
    }

    #[test]
    fn sleep_moves_only_the_wall_clock() {
        let clock = FakeClock::new(1_000);
        clock.sleep_unix(Duration::from_secs(3_600));
        assert_eq!(clock.wall_now_ms(), 1_000 + 3_600_000);
        assert_eq!(
            clock.mono_now(),
            Duration::ZERO,
            "el reloj monotonico no avanza con el proceso dormido"
        );
    }

    #[test]
    fn a_sleep_is_observed_as_such() {
        let observation = observe(0, Duration::ZERO, 3_600_000, Duration::ZERO);
        assert_eq!(
            observation,
            ClockObservation::Slept {
                wall_delta_ms: 3_600_000
            }
        );
    }

    #[test]
    fn a_backwards_jump_is_observed_as_such() {
        let observation = observe(
            10_000,
            Duration::from_secs(1),
            9_000,
            Duration::from_secs(2),
        );
        assert_eq!(
            observation,
            ClockObservation::JumpedBackwards {
                wall_delta_ms: 1_000
            }
        );
    }

    #[test]
    fn normal_time_is_observed_as_normal() {
        let observation = observe(1_000, Duration::from_secs(1), 2_000, Duration::from_secs(2));
        assert_eq!(observation, ClockObservation::Normal);
    }

    #[test]
    fn a_future_deadline_is_reanchored_on_the_monotonic_clock() {
        let clamped = clamp_future_deadline(10_000, 6_000, Duration::from_secs(30));
        assert_eq!(clamped, Some(Duration::from_secs(34)));
    }

    #[test]
    fn a_deadline_in_the_past_needs_no_clamp() {
        assert_eq!(
            clamp_future_deadline(5_000, 6_000, Duration::from_secs(30)),
            None
        );
    }
}
