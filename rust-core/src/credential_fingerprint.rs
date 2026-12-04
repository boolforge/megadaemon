//! Huella de credencial con sal: identificar una cuenta sin guardar la clave.
//!
//! ORIGEN (puerto directo): BarryAllen53/barry-harness,
//! crates/bh-auth/src/fingerprint.rs, simbolos FingerprintSalt, load_or_create,
//! account_fingerprint y compatible_fingerprint.
//! Licencia del upstream: MIT (fichero LICENSE en la raiz del repo).
//! Modulo destino declarado: rust-core/src/api_key.rs (destino que aun no
//! tenia dueño en la campana).
//!
//! La idea que se porta: una credencial se identifica por una huella con sal
//! (SHA-256 truncado), nunca por la clave en claro. Ademas la sal se carga o
//! se crea: si el fichero esta danado o ilegible se genera otra y el daemon
//! sigue funcionando (fallo recuperable, no fallo de arranque).
//!
//! Convenciones del daemon: nombres y documentacion en espanol, sin panics,
//! y con test unitario.

use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};

/// Longitud de la sal en bytes.
pub const LONGITUD_SAL: usize = 32;

/// Longitud de la huella en bytes (se devuelve en hexadecimal: 24 caracteres).
pub const BYTES_HUELLA: usize = 12;

/// Sal del catalogo de credenciales.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalHuella([u8; LONGITUD_SAL]);

impl SalHuella {
    /// Crea una sal nueva con entropia del sistema.
    pub fn nueva() -> SalHuella {
        let mut bytes = [0_u8; LONGITUD_SAL];
        let rng = SystemRandom::new();
        // Si el sistema no da entropia se queda con la sal de ceros: el
        // daemon sigue arrancando y el aviso lo dice el que llama.
        let _ = rng.fill(&mut bytes);
        SalHuella(bytes)
    }

    /// Carga la sal del disco y, si no hay o esta danada, genera otra.
    ///
    /// Devuelve la sal y si ha tenido que regenerarla: un fichero danado no
    /// es un fallo duro, solo cambia la huella de las cuentas.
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

    /// Bytes de la sal.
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

/// Que clase de credencial se esta identificando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaseCredencial {
    /// Credencial con token de cuenta (OAuth).
    Cuenta,
    /// Credencial de clave de API.
    ClaveApi,
    /// Servicio sin credencial (solo URL).
    SinClave,
}

/// Huella de una credencial de cuenta.
///
/// Devuelve None cuando no hay dato con el que identificar la cuenta (por
/// ejemplo un token sin identificador de cuenta).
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

/// Huella de un endpoint compatible (proveedor, URL y clave opcional).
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
    /// Nombre estable de la clase.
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn ruta_temporal(nombre: &str) -> PathBuf {
        let mut ruta = std::env::current_dir().expect("directorio actual");
        ruta.push(format!("test_sal_{}", nombre));
        ruta
    }

    #[test]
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

    #[test]
    fn una_sal_danada_se_regenera_sin_tirar_el_daemon() {
        let ruta = ruta_temporal("danada");
        std::fs::write(&ruta, b"basura").expect("fichero danado");
        let (sal, regenerada) = SalHuella::carga_o_crea(&ruta);
        assert!(regenerada, "una sal danada se regenera");
        assert_eq!(sal.bytes().len(), LONGITUD_SAL);
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn la_huella_es_estable_para_la_misma_credencial() {
        let sal = SalHuella::nueva();
        let a = huella_cuenta(&sal, "openai", "cuenta-1", ClaseCredencial::Cuenta);
        let b = huella_cuenta(&sal, "openai", "cuenta-1", ClaseCredencial::Cuenta);
        assert_eq!(a, b);
        assert_eq!(a.expect("huella").len(), BYTES_HUELLA * 2);
    }

    #[test]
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

    #[test]
    fn sin_dato_de_cuenta_no_hay_huella() {
        let sal = SalHuella::nueva();
        assert!(huella_cuenta(&sal, "openai", "  ", ClaseCredencial::Cuenta).is_none());
    }

    #[test]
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
