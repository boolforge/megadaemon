//! `clave` — the **synchronization of the API key** of the mobile.
//!
//! WHY THIS MODULE EXISTS
//! -----------------------
//! MEASURED (2026-11-22): the key of the PC and the key of the mobile were
//! **desynchronized** (the supervisor started the daemon with an old key) and the
//! fleet went **hours** without being able to talk to the phone: `/health` was
//! still answering 200 but `/mcp` answered 403 "API key invalida".
//!
//! WHAT IT DOES
//! -------------
//! 1. looks for the key in the **known** places of the mobile (the state dir of
//!    the daemon, the state dir of the app, the legacy prefix);
//! 2. leaves it in the state dir that the daemon really reads (0600);
//! 3. prints the **fingerprint** (FNV-1a 64), never the key.
//!
//! THE SECRET NEVER TRAVELS
//! ------------------------
//! The key is only ever read from a **file** (never from an argument, never from
//! the environment of a child process) and only its fingerprint is published.
//! The copies are written **atomically** and with mode 0600.

use std::path::{Path, PathBuf};

/// The places where the key of the mobile can be (in order of preference).
pub fn rutas_candidatas(cfg: &crate::mobile::instalador::Config) -> Vec<PathBuf> {
    let mut v = vec![Path::new(&cfg.state_dir).join("megadaemon_api.key")];
    v.push(
        Path::new(&cfg.prefijo)
            .join("state")
            .join("megadaemon_api.key"),
    );
    v.push(PathBuf::from(
        "/data/local/tmp/megadaemon/state/megadaemon_api.key",
    ));
    v.push(PathBuf::from(
        "/data/user/0/com.agy/files/megadaemon/state/megadaemon_api.key",
    ));
    v.push(PathBuf::from(
        "/data/data/com.agy/files/megadaemon/state/megadaemon_api.key",
    ));
    v
}

/// The result of the synchronization.
#[derive(Debug, Clone)]
pub struct ResultadoClave {
    /// The fingerprint of the key (FNV-1a 64): **not** the key.
    pub huella: String,
    /// Where the key was found.
    pub origen: PathBuf,
    /// Where it was written.
    pub destino: PathBuf,
    /// Was the copy written (or was it already there)?
    pub escrito: bool,
}

impl ResultadoClave {
    /// The JSON of the result (the key is **not** in it).
    pub fn a_json(&self) -> serde_json::Value {
        use serde_json::json;
        json!({
            "ok": true,
            "huella": self.huella,
            "origen": self.origen.to_string_lossy(),
            "destino": self.destino.to_string_lossy(),
            "escrito": self.escrito,
        })
    }
}

/// The fingerprint of a key (FNV-1a 64), **never** the key itself.
///
/// The engine that already exists is reused: [`crate::api_key::fingerprint`].
pub fn huella(clave: &str) -> String {
    crate::api_key::fingerprint(clave)
}

/// Reads the key of the mobile from the first place that has it.
pub fn leer(cfg: &crate::mobile::instalador::Config) -> Option<(PathBuf, String)> {
    for ruta in rutas_candidatas(cfg) {
        let Ok(texto) = std::fs::read_to_string(&ruta) else {
            continue;
        };
        let clave = texto.trim().to_string();
        if clave.is_empty() {
            continue;
        }
        return Some((ruta, clave));
    }
    None
}

/// Synchronizes the key of the mobile.
///
/// IDEMPOTENT: if the destination already holds that exact content, nothing is
/// written ([`ResultadoClave::escrito`] is `false`) and the report says so.
pub fn sincronizar(cfg: &crate::mobile::instalador::Config) -> Result<ResultadoClave, String> {
    let (origen, clave) =
        leer(cfg).ok_or_else(|| "no hay ninguna API key en los sitios conocidos".to_string())?;
    let destino = Path::new(&cfg.state_dir).join("megadaemon_api.key");

    let modo_ok = {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(&destino)
                .map(|m| (m.permissions().mode() & 0o777) == 0o600)
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            true
        }
    };
    let ya_esta = modo_ok
        && std::fs::read_to_string(&destino)
            .map(|t| t.trim() == clave.as_str())
            .unwrap_or(false);
    let escrito = if ya_esta {
        false
    } else {
        crate::util_fs::write_atomic(&destino, clave.as_bytes(), 0o600)?;
        true
    };

    Ok(ResultadoClave {
        huella: huella(&clave),
        origen,
        destino,
        escrito,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn config_de_prueba(raiz: &Path) -> crate::mobile::instalador::Config {
        crate::mobile::instalador::Config {
            prefijo: raiz.join("megadaemon").to_string_lossy().to_string(),
            state_dir: raiz.join("megadaemon/state").to_string_lossy().to_string(),
            service_d: raiz.join("service.d").to_string_lossy().to_string(),
            android: true,
            puerto: 9090,
        }
    }

    #[test]
    fn la_huella_no_es_la_clave() {
        let clave = "mdk_live_0123456789abcdef";
        let h = huella(clave);
        assert_ne!(h, clave);
        assert_eq!(h.len(), 16);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(h, huella(clave), "the fingerprint is stable");
    }

    #[test]
    fn sincronizar_escribe_el_fichero_con_0600() {
        let d = std::env::temp_dir().join(format!("md-clave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let cfg = config_de_prueba(&d);
        std::fs::create_dir_all(&d.join("megadaemon/state")).expect("mkdir");
        std::fs::write(
            d.join("megadaemon/state/megadaemon_api.key"),
            "mdk_live_0123456789abcdef",
        )
        .expect("write");

        let r = sincronizar(&cfg).expect("sync");
        assert!(r.escrito);
        assert_eq!(r.huella, huella("mdk_live_0123456789abcdef"));
        let destino = d.join("megadaemon/state/megadaemon_api.key");
        let modo = std::fs::metadata(&destino)
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(modo & 0o777, 0o600, "the key file must be private");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sincronizar_dos_veces_no_escribe_dos_veces() {
        let d = std::env::temp_dir().join(format!("md-clave2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let cfg = config_de_prueba(&d);
        std::fs::create_dir_all(&d.join("megadaemon/state")).expect("mkdir");
        std::fs::write(
            d.join("megadaemon/state/megadaemon_api.key"),
            "mdk_live_0123456789abcdef",
        )
        .expect("write");
        let primero = sincronizar(&cfg).expect("sync");
        let segundo = sincronizar(&cfg).expect("sync");
        let _ = std::fs::remove_dir_all(&d);
        assert!(primero.escrito);
        assert!(!segundo.escrito, "the second run must be a no-op");
        assert_eq!(primero.huella, segundo.huella);
    }

    #[test]
    fn sin_clave_en_lugar_ninguno_es_un_error_y_no_un_cero() {
        let d = std::env::temp_dir().join(format!("md-clave3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let cfg = config_de_prueba(&d);
        std::fs::create_dir_all(&d.join("megadaemon/state")).expect("mkdir");
        let r = sincronizar(&cfg);
        let _ = std::fs::remove_dir_all(&d);
        assert!(r.is_err(), "there is no key: it is an error, not a success");
    }
}
