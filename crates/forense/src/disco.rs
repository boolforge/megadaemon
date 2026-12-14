// ! DISK FORENSICS: what is consuming storage space.
//!
// ! MEASURED (2026-11-27, C): the scan descended 4 levels and stopped at
//! `prof > 3`, capping results at 32 large files. We replicate the EXACT
// ! depth limit and cap here because scan time delays daemon diagnostics.

extern crate alloc;

use crate::hallazgo::{Informe, Veredicto};
use crate::sys;
use crate::util;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Maximum number of large files tracked (matching C's `MAXG`).
pub const MAX_GRANDES: usize = 32;

// / A large file entry.
#[derive(Debug, Clone)]
pub struct Grande {
    // / File path.
    pub ruta: String,
    /// File size in bytes.
    pub bytes: u64,
}

// / Directory scan summary.
#[derive(Debug, Clone, Default)]
pub struct Escaneo {
    // / Number of regular files visited.
    pub ficheros: usize,
    // / Total size in bytes.
    pub total: u64,
    // / Number of files older than 30 days.
    pub viejos: usize,
    // / Largest files (sorted descending by size).
    pub grandes: Vec<Grande>,
}

// / Scans a directory up to 4 levels deep.
///
/// C walked recursively with `lstat` (no symlink traversal) and stopped at
/// `prof > 3`. The depth limit protects the daemon: an unbounded `find` over
/// a full Android `/data` partition can take minutes.
pub fn escanear(dir: &str, prof: u32) -> Escaneo {
    let mut r = Escaneo::default();
    escanear_en(dir, prof, &mut r);
    // Sort by size (descending): C used inline insertion sort.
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

// / Current Unix timestamp in seconds.
pub fn ahora_epoch() -> i64 {
    sys::ahora()
}

/// Emits disk forensic findings (matching C's `forense` function).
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
