//! I/O and system utilities **without dependencies** on the rest of the crate.
//!
//! WHY THIS MODULE EXISTS
//! --------------------------
//! `backup_inventory` (the inventory engine) drags ~25 modules from the crate
//! (adb, DEX, kiosk, llamadas, portapapeles…). `backup_apps` (el motor de
//! backup) only needs **three** things from it: lower the I/O priority,
//! read the loadavg and extract bytes from the CSPRNG.
//!
//! MEASURED 2026-11-22: con esas tres funciones dentro de `backup_inventory`,
//! el binario `md-backup` para ARM64 **no se podía compilar** en un contenedor
//! 3 GB: rustc asks for ~2.2 GB for the entire crate and the OOM killer kills it
//! (6 SIGKILL measured). Outputting them to this module, the same binary is compiled
//! with a peak of ~400 MB.
//!
//! ⇒ **Single source of truth**: functions live here and
//! `backup_inventory` re-exports them (`pub use`), so your public API does not
//! cambia y nadie se rompe.

/// Lowers the I/O priority of the current process.
///
/// * `nice`: prioridad de CPU (0 = normal, 19 = la más baja).
/// * `ionice_class`: 1 = realtime, 2 = best-effort, 3 = idle (la más baja).
///
/// It applies to the **process itself**: scanning never competes with the user.
pub fn apply_io_limits(nice: i32, ionice_class: u8) -> String {
    let mut notes = Vec::new();
    // The two priorities are applied by the common crate border (`crate::sys`):
    // there lives the only `unsafe` and the detail of the I/O syscall.
    let p = crate::sys::bajar_prioridad(nice, ionice_class).unwrap_or(crate::sys::Prioridad {
        nice_ok: false,
        ionice_ok: false,
        ionice_soportado: false,
    });
    notes.push(format!(
        "nice={} ({})",
        nice,
        if p.nice_ok { "ok" } else { "no aplicado" }
    ));
    if p.ionice_soportado {
        let class = (ionice_class as i32).clamp(0, 3);
        notes.push(format!(
            "ionice_class={} ({})",
            class,
            if p.ionice_ok { "ok" } else { "no aplicado" }
        ));
    }
    notes.join(" ")
}

/// Carga del sistema (1 min, 5 min, 15 min).
pub fn loadavg_tuple(loadavg: &str) -> (f64, f64, f64) {
    let mut it = loadavg.split_whitespace();
    let a = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let b = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let c = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    (a, b, c)
}

/// Bytes aleatorios (CSPRNG del sistema).
pub fn random_bytes(n: usize) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; n];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut out)
        .map_err(|_| "no se puede leer del CSPRNG del sistema".to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_loadavg_se_parsea_en_tres_numeros() {
        let (a, b, c) = loadavg_tuple("0.52 0.58 0.59 1/234 5678");
        assert!((a - 0.52).abs() < 1e-9);
        assert!((b - 0.58).abs() < 1e-9);
        assert!((c - 0.59).abs() < 1e-9);
    }

    #[test]
    fn un_loadavg_roto_no_panica() {
        let (a, b, c) = loadavg_tuple("");
        assert_eq!((a, b, c), (0.0, 0.0, 0.0));
    }

    #[test]
    fn el_csprng_devuelve_los_bytes_pedidos() {
        let v = random_bytes(32).expect("csprng");
        assert_eq!(v.len(), 32);
        // It cannot be all zeros with practically zero probability.
        assert!(v.iter().any(|b| *b != 0));
    }
}
