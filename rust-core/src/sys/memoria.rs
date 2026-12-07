//! **Reserva de memoria** del daemon (`mlock`).
//!
//! MEASURED (2026-12-05, el móvil del jefe): con el swap al 79 % y la carga en
//! 27-43, the daemon could run out of memory just for what is critical (the API and
//! the publication of the channel, which is the only thing that the mobile returns).  This
//! reserva son N MB **reales** (tocados) y **no intercambiables** (`mlock`):
//! the daemon can always reply and post.
//!
//! It does not release on its own: the guardian already relieves the pressure by stopping the engine (which
//! sacrificable).  La reserva se suelta a mano con la tool `memoria_reserva`.

use std::ffi::c_void;
use std::sync::Mutex;

extern "C" {
    fn mlock(addr: *const c_void, len: usize) -> i32;
    fn munlock(addr: *const c_void, len: usize) -> i32;
}

/// La reserva viva (el `Vec` mantiene el bloque; `mlock` lo fija).
static RESERVA: Mutex<Option<Vec<u8>>> = Mutex::new(None);

/// Reserva `bytes` de memoria real y la fija con `mlock`.
///
/// Devuelve `true` si además quedó fijada (si `mlock` falla —límite del
/// process—the memory is still reserved and touched, but it is interchangeable).
pub fn reservar(bytes: usize) -> bool {
    let mut g = match RESERVA.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    if g.is_some() {
        return true;
    }
    let mut v: Vec<u8> = vec![0u8; bytes];
    // Touch it: If not, the kernel doesn't give it real pages until it's used.
    for i in (0..bytes).step_by(4096) {
        v[i] = 1;
    }
    // Safety: `v` es un bloque contiguo y vivo durante la llamada; `mlock`
    // sólo lo fija (no lo libera ni lo mueve).
    let fijada = unsafe { mlock(v.as_ptr() as *const c_void, bytes) } == 0;
    *g = Some(v);
    fijada
}

/// Release the reservation and return the released bytes.
pub fn liberar() -> usize {
    let mut g = match RESERVA.lock() {
        Ok(g) => g,
        Err(_) => return 0,
    };
    match g.take() {
        Some(v) => {
            // Safety: the same block that was set, and its length.
            unsafe { munlock(v.as_ptr() as *const c_void, v.len()) };
            v.len()
        }
        None => 0,
    }
}

/// The status of the reservation: (bytes, there is a reservation).
pub fn estado() -> (usize, bool) {
    match RESERVA.lock() {
        Ok(g) => match g.as_ref() {
            Some(v) => (v.len(), true),
            None => (0, false),
        },
        Err(_) => (0, false),
    }
}
