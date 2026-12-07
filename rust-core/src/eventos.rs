// ! Live event bus (the daemon's broadcast).
//!
// ! WHY THIS EXISTS (MEASURED 2026-12-01)
//! -------------------------------------
// ! The Web UI used to POLL: every view asked the daemon for its data, and
// ! the instrumentation panel only learned that something had changed when
// ! the user reloaded it.  That is exactly why the panel used to LIE: the
// ! automatic cycle re-applied a piece the boss had just switched off, and
// ! the UI kept showing the old state until the next poll.
//!
// ! This module is the daemon side of the fix: a tiny broadcast bus.
//!   * [`publicar`] pushes an event to every live subscriber.
//!   * [`suscribir`] hands a subscriber its own receiver.
//!
//! It is deliberately dependency free (`std::sync::mpsc`).  The daemon runs
// ! on a phone with a tiny CPU budget (MEASURED: the mobile runs with
//! load1=21) and the build must stay `--offline`, so adding a runtime just
// ! to fan out a few JSON frames is not an option.
//!
//! WHY NOT `tokio::sync::broadcast`?
//! --------------------------------
//! `tokio` is an OPTIONAL dependency here (feature `ssh`) and the HTTP
//! server is hand written on `std::net::TcpListener` (see
//! `cockpit_server.rs`).  `std::sync::mpsc` gives the same semantics we
// ! need (many producers, many consumers, dead consumers dropped) with zero
// ! new dependencies and zero extra threads.
//!
//! PAYLOAD FORMAT
//! --------------
//! A published event is already an SSE frame body
//! (`event: <name>\ndata: <json>\n\n`), so the HTTP layer only has to write
// ! bytes on the wire.

use serde_json::Value;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};

// / One subscriber: a sender kept alive by the bus.
type Suscriptor = Sender<String>;

// / The live subscribers.
fn suscriptores() -> &'static Mutex<Vec<Suscriptor>> {
    static S: OnceLock<Mutex<Vec<Suscriptor>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

// / Publishes an event to every live subscriber.
///
/// Dead subscribers (the browser closed the tab) are dropped: their `send`
// / fails, and keeping them would grow the list forever.
pub fn publicar(evento: &str, cuerpo: &Value) {
    let datos = match serde_json::to_string(cuerpo) {
        Ok(s) => s,
        // A value that cannot be serialized is not worth breaking the bus.
        Err(_) => return,
    };
    let marco = format!("event: {evento}\ndata: {datos}\n\n");
    let mut v = suscriptores().lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|s| s.send(marco.clone()).is_ok());
}

// / Subscribes to the events.
///
/// The returned receiver blocks in `recv_timeout`, so the caller can mix
// / "wait for an event" with "every N seconds, check the log file".
pub fn suscribir() -> Receiver<String> {
    let (tx, rx) = channel();
    let mut v = suscriptores().lock().unwrap_or_else(|e| e.into_inner());
    v.push(tx);
    rx
}

// / How many subscribers are listening right now (for the diagnostics panel).
pub fn n_suscriptores() -> usize {
    suscriptores()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len()
}

# [cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    # [test]
    fn un_suscriptor_recibe_lo_que_se_publica() {
        let rx = suscribir();
        publicar("prueba", &json!({"n": 1}));
        let marco = rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("evento");
        assert!(marco.starts_with("event: prueba\ndata: "), "{marco}");
        assert!(marco.ends_with("\n\n"), "{marco}");
        assert!(marco.contains("\"n\":1"), "{marco}");
    }

    # [test]
    fn dos_suscriptores_reciben_lo_mismo() {
        let a = suscribir();
        let b = suscribir();
        publicar("x", &json!({}));
        assert!(a.recv_timeout(std::time::Duration::from_secs(2)).is_ok());
        assert!(b.recv_timeout(std::time::Duration::from_secs(2)).is_ok());
    }

    // / A subscriber whose browser is gone must not break the bus.
    ///
    // / MEASURED (2026-12-01): this test does NOT assert on the global
    // / subscriber COUNT: the tests run in parallel, so another test can
    // / subscribe in between and the count would be a coin flip (a flaky
    // / test is worse than no test).
    # [test]
    fn un_suscriptor_muerto_no_rompe_el_bus() {
        let rx = suscribir();
        drop(rx); // the "browser" closed
        publicar("x", &json!({})); // the send to the dead one fails
                                   // The bus still works for everyone else.
        let rx2 = suscribir();
        publicar("y", &json!({"ok": true}));
        let marco = rx2
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("evento");
        assert!(marco.contains("\"ok\":true"), "{marco}");
    }
}
