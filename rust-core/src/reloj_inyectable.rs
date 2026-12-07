//! MegaDaemon v13.4 — Injectable Clock: Wall and Monotonic are not the same.
//!
//! What it brings: the distinction between **wall clock** (the time the system tells)
//! and **monotonic clock** (the time that has actually passed). On a mobile, a
//! wall clock can advance hours while the process is asleep
//! (hibernacion), puede saltar atras (NTP/RTC) y puede avanzar mas de lo
//! fair. Without that distinction, a persistent deadline is left waiting.
//! indefinidamente o se cumple antes de tiempo.
//!
//! De donde sale (puerto): `Jacksunwei/agy-companion`,
//! `crates/companion-core/src/update_policy.rs` (`Clock`, `SystemClock`,
//! `FakeClock`, `UpdateScheduler`, `ClockObservation`). Alli el reloj es
//! **inyectable** (`FakeClock` con `advance_awake` y `sleep_unix`) para que
//! the update policy is tested without waiting and a test can be simulated
//! hibernacion.
//!
//! Donde se usa en el daemon: `crate::self_update` (el planificador de
//! actualizaciones) y `crate::task_scheduler` (los plazos del journal).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; los
//! Identifiers are in English and the doc comments are in Spanish.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Tolerance when comparing the wall clock with the monotonic clock (1 ms).
pub const CLOCK_TOLERANCE_MS: u64 = 1;

/// Time source. Everything that depends on time is taken from here, so that
/// se pueda probar sin esperar.
pub trait Clock {
    /// Wall clock milliseconds (can jump).
    fn wall_now_ms(&self) -> u64;
    /// Monotone elapsed time from a fixed origin (does not jump).
    fn mono_now(&self) -> Duration;
}

/// El reloj de verdad.
#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    /// Creates the clock with the current instant as the monotone origin.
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

    /// Fake clock with the two clocks where you want.
    #[must_use]
    pub fn with_mono(initial_wall_ms: u64, initial_mono: Duration) -> Self {
        Self {
            state: Mutex::new(FakeState {
                wall_ms: initial_wall_ms,
                mono: initial_mono,
            }),
        }
    }

    /// The process has been awake: both clocks advance.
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

/// What has happened between two clock readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockObservation {
    /// Time has passed as usual.
    Normal,
    /// The wall clock has advanced more than real time: the process was
    /// asleep (hibernation) or the clock has jumped.
    Slept {
        /// Cuanto ha avanzado el reloj de muro de mas.
        wall_delta_ms: u64,
    },
    /// The wall clock has gone backwards: what was saved in the future
    /// puede quedarse esperando horas.
    JumpedBackwards {
        /// Cuanto ha retrocedido el reloj de muro.
        wall_delta_ms: u64,
    },
}

/// It compares two clock readings and says what has happened.
///
/// - If the wall clock has advanced **more** than the monotonic, the process has
/// been asleep or the clock has jumped forward.
/// - If the wall clock has gone **back**, there is a jump back.
/// - In any other case, time has passed normally.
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

/// It re-anchors a persistent period that has been left in the future by a jump of
/// reloj.
///
/// Devuelve el plazo corregido **en el reloj monotonico**, o `None` si el
/// deadline was not in the future and there is nothing to correct. Without this, a
/// jumping back from the clock leaves the daemon waiting until the clock
/// recover, which can take hours.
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
