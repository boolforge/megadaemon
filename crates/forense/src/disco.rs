// ! DISK FORENSIC: what is eating space.
//!
// ! MEASURED (2026-11-27, C): the scan went down 4 levels and stopped there
//! (`prof > 3`), con un tope de 32 ficheros grandes.  Se replica EXACTO:
// ! the same depth limit and the same top, because the time of
// ! scanning is daemon time stopped.

extern crate alloc;

use crate::hallazgo::{Informe, Veredicto};
use crate::sys;
use crate::util;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Cuántos ficheros grandes se guardan (el `MAXG` del C).
pub const MAX_GRANDES: usize = 32;

// / A large file.
#[derive(Debug, Clone)]
pub struct Grande {
    // / The route.
    pub ruta: String,
    /// El tamaño en bytes.
    pub bytes: u64,
}

// / The scan result.
#[derive(Debug, Clone, Default)]
pub struct Escaneo {
    // / How many files were viewed.
    pub ficheros: usize,
    // / The total in bytes.
    pub total: u64,
    // / How many are more than 30 days old.
    pub viejos: usize,
    // / The largest files (ordered from largest to smallest).
    pub grandes: Vec<Grande>,
}

// / Scans a directory (up to 4 levels deep).
///
/// El C era recursivo con `lstat` (no seguía enlaces simbólicos) y paraba
/// en `prof > 3`.  El límite de profundidad protege al daemon: un
/// `find` sin tope en un móvil con `/data` lleno puede tardar minutos.
pub fn escanear(dir: &str, prof: u32) -> Escaneo {
    let mut r = Escaneo::default();
    escanear_en(dir, prof, &mut r);
    // Sort by size (descending): C did an inline insert.
    let mut i = 1;
    while i < r.grandes.len() {
        let t = r.grandes[i].clone();
        let mut j = i as i64 - 1;
        while j >= 0 && r.grandes[j as usize].bytes < t.bytes {
            r.grandes[j as usize + 1] = r.grandes[j as usize].clone();
            j -= 1;
        }
        r.grandes[(j + 1) as usize] = t;
        i += 1;
    }
    r
}

fn escanear_en(dir: &str, prof: u32, r: &mut Escaneo) {
    if prof > 3 {
        return;
    }
    let ahora = ahora_epoch();
    for e in util::listar(dir) {
        let p = format!("{dir}/{e}");
        let Some(st) = util::stat(&p) else {
            continue;
        };
        if st.es_dir {
            escanear_en(&p, prof + 1, r);
            continue;
        }
        if !st.es_reg {
            continue;
        }
        r.ficheros += 1;
        r.total = r.total.saturating_add(st.tam);
        if ahora - st.mtime > 30 * 86400 {
            r.viejos += 1;
        }
        if r.grandes.len() < MAX_GRANDES {
            let ruta = crate::hallazgo::corta(&p, 150);
            r.grandes.push(Grande {
                ruta,
                bytes: st.tam,
            });
        }
    }
}

// / The current instant (epoch, seconds).
pub fn ahora_epoch() -> i64 {
    sys::ahora()
}

/// Los hallazgos del forense de disco (la función `forense` del C).
pub fn forense(informe: &mut Informe, dir: &str) {
    let e = escanear(dir, 0);
    let v = format!(
        "{} ficheros, {} KiB, {} de mas de 30 dias",
        e.ficheros,
        e.total / 1024,
        e.viejos
    );
    informe.add(
        "forense-estado",
        &v,
        if e.ficheros > 0 {
            Veredicto::Ok
        } else {
            Veredicto::Aviso
        },
        "contenido del directorio de estado",
    );
    for (i, g) in e.grandes.iter().take(3).enumerate() {
        let k = format!("fichero-grande-{}", i + 1);
        let val = format!(
            "{} KiB  {}",
            g.bytes / 1024,
            &g.ruta[..g.ruta.len().min(180)]
        );
        informe.add(&k, &val, Veredicto::Ok, "ocupa espacio");
    }
}
