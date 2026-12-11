//! The lock that keeps the Drive publications of the daemon SERIAL.
//!
//! MEASURED (2026-12-11, the phone): `diagnostico-drive` and `telemetria-drive`
//! published at the same time and the CPU went to 194 % (two threads at ~97 %
//! each), the phone reached 76 C and the daemon died every ~25 s.  Both
//! workers publish to Drive, so they share ONE lock: only one of them uploads
//! at a time, and the other one waits.
//!
//! The guard is taken for the duration of ONE publication and released
//! before the worker sleeps: the lock is never held while another lock is
//! taken, so it cannot deadlock.

use std::sync::{Mutex, MutexGuard, OnceLock};

/// The one lock of the process (a `OnceLock` so it is created on first use).
static LOCK: OnceLock<Mutex<()>> = OnceLock::new();

/// The lock itself.
fn candado() -> &'static Mutex<()> {
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Takes the Drive publication lock.
///
/// The returned guard releases the lock when it is dropped.  A poisoned lock
/// (the holder panicked) is recovered instead of propagating the panic: the
/// next publication has to be able to run.
pub fn take() -> MutexGuard<'static, ()> {
    match candado().lock() {
        Ok(g) => g,
        Err(envenenado) => envenenado.into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_candado_es_exclusivo() {
        let a = take();
        // A second holder cannot enter while the first one is inside.
        let otro = candado().try_lock();
        assert!(otro.is_err(), "the lock must be exclusive");
        drop(a);
        assert!(candado().try_lock().is_ok(), "the lock must be free again");
    }

    #[test]
    fn un_candado_envenenado_no_impide_publicar() {
        let g = take();
        // Poison the mutex on purpose: the holder panics.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _g = g;
            panic!("boom");
        }));
        assert!(r.is_err(), "the panic must have happened");
        // The next holder gets the lock (recovered) instead of a panic.
        let _g = take();
    }
}
