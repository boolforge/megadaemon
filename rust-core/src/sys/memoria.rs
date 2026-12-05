//! **Reserva de memoria** del daemon (`mlock`).
//!
//! MEASURED (2026-12-05, el móvil del jefe): con el swap al 79 % y la carga en
//! 27-43, el daemon podía quedarse sin memoria justo para lo crítico (la API y
//! la publicación del canal, que es lo único que devuelve el móvil).  Esta
//! reserva son N MB **reales** (tocados) y **no intercambiables** (`mlock`):
//! el daemon siempre puede responder y publicar.
//!
//! No se libera sola: el guardián ya alivia la presión parando el motor (lo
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
/// proceso— la memoria sigue reservada y tocada, pero es intercambiable).
pub fn reservar(bytes: usize) -> bool {
    let mut g = match RESERVA.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    if g.is_some() {
        return true;
    }
    let mut v: Vec<u8> = vec![0u8; bytes];
    // Tocarla: si no, el kernel no le da páginas reales hasta que se usa.
    for i in (0..bytes).step_by(4096) {
        v[i] = 1;
    }
    // Safety: `v` es un bloque contiguo y vivo durante la llamada; `mlock`
    // sólo lo fija (no lo libera ni lo mueve).
    let fijada = unsafe { mlock(v.as_ptr() as *const c_void, bytes) } == 0;
    *g = Some(v);
    fijada
}

/// Suelta la reserva y devuelve los bytes liberados.
pub fn liberar() -> usize {
    let mut g = match RESERVA.lock() {
        Ok(g) => g,
        Err(_) => return 0,
    };
    match g.take() {
        Some(v) => {
            // Safety: el mismo bloque que se fijó, y su longitud.
            unsafe { munlock(v.as_ptr() as *const c_void, v.len()) };
            v.len()
        }
        None => 0,
    }
}

/// El estado de la reserva: (bytes, hay reserva).
pub fn estado() -> (usize, bool) {
    match RESERVA.lock() {
        Ok(g) => match g.as_ref() {
            Some(v) => (v.len(), true),
            None => (0, false),
        },
        Err(_) => (0, false),
    }
}
