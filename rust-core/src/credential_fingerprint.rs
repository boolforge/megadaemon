// ! Credential fingerprint with salt: identify an account without saving the password.
//!
// ! SOURCE (direct port): BarryAllen53/barry-harness,
//! crates/bh-auth/src/fingerprint.rs, simbolos FingerprintSalt, load_or_create,
// ! account_fingerprint and compatible_fingerprint.
// ! Upstream license: MIT (LICENSE file in the root of the repo).
// ! Declared destination module: rust-core/src/api_key.rs (destination not yet
// ! had an owner in the bell).
//!
// ! The idea behind it: a credential is identified by a salty fingerprint
// ! (SHA-256 truncated), never by the clear key. Furthermore, the salt is loaded or
// ! is created: if the file is damaged or unreadable, another one is generated and the daemon
// ! still works (recoverable failure, not boot failure).
//!
// ! Daemon conventions: names and documentation in Spanish, without panics,
// ! and with unit testing.

use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};

// /Length of the salt in bytes.
pub const LONGITUD_SAL: usize = 32;

// / Length of the fingerprint in bytes (returned in hexadecimal: 24 characters).
pub const BYTES_HUELLA: usize = 12;

// / Exit the credentials catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalHuella([u8; LONGITUD_SAL]);

impl SalHuella {
    // / Create a new salt with system entropy.
    pub fn nueva() -> SalHuella {
        let mut bytes = [0_u8; LONGITUD_SAL];
        let rng = SystemRandom::new();
        // If the system does not give entropy, it is left with the salt of zeros: the
        // daemon keeps starting and the warning is given by the caller.
        let _ = rng.fill(&mut bytes);
        SalHuella(bytes)
    }

    // / Loads the salt from the disk and, if there is none or is damaged, generates another one.
    ///
    // / Returns the salt and if it had to be regenerated: a damaged file will not
    // / is a hard failure, it only changes the footprint of the accounts.
    pub fn carga_o_crea(ruta: &std::path::Path) -> (SalHuella, bool) {
        match std::fs::read(ruta) {
            Ok(bytes) => match <[u8; LONGITUD_SAL]>::try_from(bytes.as_slice()) {
                Ok(sal) => (SalHuella(sal), false),
                Err(_) => (SalHuella::nueva(), true),
            },
            Err(_) => {
                let sal = SalHuella::nueva();
                let _ = escribe_sal(ruta, &sal);
                (sal, true)
            }
        }
    }

    // / Salt bytes.
    pub fn bytes(&self) -> &[u8; LONGITUD_SAL] {
        &self.0
    }
}

fn escribe_sal(ruta: &std::path::Path, sal: &SalHuella) -> std::io::Result<()> {
    if let Some(directorio) = ruta.parent() {
        std::fs::create_dir_all(directorio)?;
    }
    std::fs::write(ruta, sal.0)
}

// / What kind of credential is being identified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaseCredencial {
    // / Credential with account token (OAuth).
    Cuenta,
    // /API key credential.
    ClaveApi,
    // / Credential-free service (URL only).
    SinClave,
}

// / Fingerprint of an account credential.
///
// / Returns None when there is no data to identify the account (for example
// / example a token without an account identifier).
pub fn huella_cuenta(
    sal: &SalHuella,
    proveedor: &str,
    cuenta: &str,
    clase: ClaseCredencial,
) -> Option<String> {
    if cuenta.trim().is_empty() {
        return None;
    }
    let mut contexto = Vec::new();
    contexto.extend_from_slice(b"megadaemon-cuenta\0");
    contexto.extend_from_slice(proveedor.as_bytes());
    contexto.push(0);
    contexto.extend_from_slice(cuenta.as_bytes());
    contexto.push(0);
    contexto.extend_from_slice(clase.as_str().as_bytes());
    Some(resumen_corto(&contexto, sal))
}

// / Fingerprint of a compatible endpoint (provider, URL and optional key).
pub fn huella_compatible(
    sal: &SalHuella,
    proveedor: &str,
    url_base: &str,
    clave: Option<&str>,
) -> String {
    let mut contexto = Vec::new();
    contexto.extend_from_slice(b"megadaemon-compatible\0");
    contexto.extend_from_slice(proveedor.as_bytes());
    contexto.push(0);
    contexto.extend_from_slice(url_base.as_bytes());
    contexto.push(0);
    match clave {
        Some(clave) => {
            contexto.extend_from_slice(b"api_key\0");
            contexto.extend_from_slice(clave.as_bytes());
        }
        None => contexto.extend_from_slice(b"sin_clave"),
    }
    resumen_corto(&contexto, sal)
}

impl ClaseCredencial {
    // / Stable name of the class.
    pub fn as_str(&self) -> &'static str {
        match self {
            ClaseCredencial::Cuenta => "cuenta",
            ClaseCredencial::ClaveApi => "clave_api",
            ClaseCredencial::SinClave => "sin_clave",
        }
    }
}

fn resumen_corto(contexto: &[u8], sal: &SalHuella) -> String {
    let mut contexto_con_sal = Vec::with_capacity(contexto.len() + LONGITUD_SAL);
    contexto_con_sal.extend_from_slice(sal.bytes());
    contexto_con_sal.extend_from_slice(contexto);
    let resumen = digest::digest(&digest::SHA256, &contexto_con_sal);
    let mut hex = String::with_capacity(BYTES_HUELLA * 2);
    for byte in resumen.as_ref().iter().take(BYTES_HUELLA) {
        hex.push_str(&format!("{:02x}", byte));
    }
    hex
}

# [cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn ruta_temporal(nombre: &str) -> PathBuf {
        let mut ruta = std::env::current_dir().expect("directorio actual");
        ruta.push(format!("test_sal_{}", nombre));
        ruta
    }

    # [test]
    fn la_sal_se_crea_sin_fichero_y_se_vuelve_a_leer() {
        let ruta = ruta_temporal("crear");
        let _ = std::fs::remove_file(&ruta);
        let (sal, regenerada) = SalHuella::carga_o_crea(&ruta);
        assert!(regenerada);
        assert_eq!(sal.bytes().len(), LONGITUD_SAL);
        let (sal2, regenerada2) = SalHuella::carga_o_crea(&ruta);
        assert!(!regenerada2, "la segunda vez ya existe y no se regenera");
        assert_eq!(sal, sal2);
        let _ = std::fs::remove_file(&ruta);
    }

    # [test]
    fn una_sal_danada_se_regenera_sin_tirar_el_daemon() {
        let ruta = ruta_temporal("danada");
        std::fs::write(&ruta, b"basura").expect("fichero danado");
        let (sal, regenerada) = SalHuella::carga_o_crea(&ruta);
        assert!(regenerada, "una sal danada se regenera");
        assert_eq!(sal.bytes().len(), LONGITUD_SAL);
        let _ = std::fs::remove_file(&ruta);
    }

    # [test]
    fn la_huella_es_estable_para_la_misma_credencial() {
        let sal = SalHuella::nueva();
        let a = huella_cuenta(&sal, "openai", "cuenta-1", ClaseCredencial::Cuenta);
        let b = huella_cuenta(&sal, "openai", "cuenta-1", ClaseCredencial::Cuenta);
        assert_eq!(a, b);
        assert_eq!(a.expect("huella").len(), BYTES_HUELLA * 2);
    }

    # [test]
    fn una_sal_distinta_cambia_la_huella() {
        let a = huella_cuenta(
            &SalHuella::nueva(),
            "openai",
            "cuenta-1",
            ClaseCredencial::Cuenta,
        );
        let b = huella_cuenta(
            &SalHuella::nueva(),
            "openai",
            "cuenta-1",
            ClaseCredencial::Cuenta,
        );
        assert_ne!(a, b, "sin la misma sal las huellas no son comparables");
    }

    # [test]
    fn sin_dato_de_cuenta_no_hay_huella() {
        let sal = SalHuella::nueva();
        assert!(huella_cuenta(&sal, "openai", "  ", ClaseCredencial::Cuenta).is_none());
    }

    # [test]
    fn la_clave_y_el_endpoint_dan_huellas_distintas() {
        let sal = SalHuella::nueva();
        let con_clave =
            huella_compatible(&sal, "anthropic", "https://api.ejemplo", Some("secreto"));
        let sin_clave = huella_compatible(&sal, "anthropic", "https://api.ejemplo", None);
        let otro_url =
            huella_compatible(&sal, "anthropic", "https://otro.ejemplo", Some("secreto"));
        assert_ne!(con_clave, sin_clave);
        assert_ne!(con_clave, otro_url);
        assert!(
            !con_clave.contains("secreto"),
            "la huella no filtra la clave"
        );
    }
}
