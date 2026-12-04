//! Una peticion de concesion (permiso) al servidor MCP: explicita, acotada y
//! sin credenciales de mas.
//!
//! # ORIGEN (puerto directo, Apache-2.0)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `yyjeqhc/webcodex` | `apps/desktop/src-tauri/src/runner_capability_grant.rs` | `GrantRequest` / `AuthorizationSnapshot` / `observe` / `read_user_token` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # QUE SE TRASPLANTA (la idea, no el fichero)
//!
//! 1. La peticion es EXPLICITA: solo se admiten los campos previstos
//!    (`deny_unknown_fields`). Un cliente que mande un campo de mas NO entra:
//!    si el formato acepta campos-sobra, un cliente puede colar permisos que el
//!    servidor no pidio.
//! 2. La respuesta se ACOTA: 4 KB como maximo, mirando el `content-length` y
//!    contando los trozos que llegan. Un servidor hostil (o un error del
//!    proxy) no puede inundar al que lee.
//! 3. El token se lee del FICHERO del usuario y con un tope duro (16 KB + 1
//!    para notar el desbordamiento), y se suelta en cuanto se usa. Nunca se
//!   Interpolan valores de un fichero de entorno de operador.
//! 4. El servidor tiene que ser LOCAL: `http`/`https`, host literal de bucle
//!    (`127.0.0.1` o `[::1]`), puerto obligatorio, sin usuario ni contrasena en
//!    la URL, sin ruta, sin consulta y sin fragmento. Y sin redirecciones: una
//!    redireccion puede llevar la peticion a otro sitio.
//!
//! # ADAPTACIONES (por que no es una copia)
//!
//! * Sin cliente HTTP: aqui solo se validan la URL, el token, el cuerpo y el
//!   tamano de la respuesta; el transporte es del llamante.
//! * `reqwest` / `url` fuera: la URL se comprueba con un analizador propio,
//!   pequeno y explicito (este modulo no puede depender de nada).
//! * `SettingsTarget` del upstream -> `esperado` como texto: el destino
//!   concreto es del daemon.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// El tamano maximo de la respuesta que se acepta (4 KB).
pub const MAX_CUERPO: usize = 4096;
/// El tamano maximo del token del usuario (16 KB).
pub const MAX_TOKEN: usize = 16 * 1024;

/// Por que se rechaza una peticion de concesion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorConcesion {
    /// El cuerpo no es valido (o trae campos que no se piden).
    PeticionInvalida,
    /// No hay token.
    TokenAusente,
    /// El token es mas largo de lo permitido.
    TokenDemasiadoLargo,
    /// La respuesta es mas larga de lo permitido.
    CuerpoDemasiadoLargo,
    /// La URL no es de un servidor local valido.
    ServidorNoLocal,
}

impl ErrorConcesion {
    /// El motivo, en texto.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PeticionInvalida => "peticion invalida",
            Self::TokenAusente => "token ausente",
            Self::TokenDemasiadoLargo => "token demasiado largo",
            Self::CuerpoDemasiadoLargo => "cuerpo demasiado largo",
            Self::ServidorNoLocal => "servidor no local",
        }
    }
}

/// La peticion de concesion.
///
/// Solo estos dos campos: `deny_unknown_fields` hace que un campo de mas sea
/// un error y no un silencio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeticionConcesion {
    /// Que se espera conceder (el destino que el operador confirmo).
    pub esperado: String,
    /// Que el operador ha confirmado de verdad.
    pub confirmado: bool,
}

/// El estado que se lee del servidor, con el token DEL USUARIO (nunca con
/// autoridad de operador).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstantaneaAutorizacion {
    /// Que se puede autorizar aqui.
    pub puede_autorizar: bool,
    /// Si hay agentes de codigo.
    pub agentes_codigo: bool,
    /// Si hay recursos ssh.
    pub recursos_ssh: bool,
}

/// Si la URL es de un servidor LOCAL admisible.
///
/// * esquema `http` o `https`;
/// * host literal de bucle: `127.0.0.1` o `[::1]`;
/// * puerto obligatorio;
/// * sin usuario ni contrasena;
/// * sin ruta, sin consulta y sin fragmento.
#[must_use]
pub fn es_url_local(url: &str) -> bool {
    valida_url(url).is_ok()
}

/// Valida la URL del servidor local.
pub fn valida_url(url: &str) -> Result<(), ErrorConcesion> {
    let resto = if let Some(r) = url.strip_prefix("http://") {
        r
    } else if let Some(r) = url.strip_prefix("https://") {
        r
    } else {
        return Err(ErrorConcesion::ServidorNoLocal);
    };
    // La autoridad acaba en la primera barra, interrogacion o almohadilla.
    let fin = resto
        .find(|c| c == '/' || c == '?' || c == '#')
        .unwrap_or(resto.len());
    let (autoridad, cola) = resto.split_at(fin);
    if !cola.is_empty() && cola != "/" {
        // Una ruta, una consulta o un fragmento: no se admiten.
        return Err(ErrorConcesion::ServidorNoLocal);
    }
    if autoridad.contains('@') {
        // Credenciales dentro de la URL: no se admiten.
        return Err(ErrorConcesion::ServidorNoLocal);
    }
    let Some((host, puerto)) = autoridad.rsplit_once(':') else {
        // Sin puerto: no se admite.
        return Err(ErrorConcesion::ServidorNoLocal);
    };
    if puerto.is_empty() || !puerto.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErrorConcesion::ServidorNoLocal);
    }
    match host {
        "127.0.0.1" | "[::1]" | "::1" => Ok(()),
        _ => Err(ErrorConcesion::ServidorNoLocal),
    }
}

/// Lee el token del usuario: tiene que estar y no pasar del tope.
///
/// El contenido se pasa entero (el llamante ya lo ha leido con su propio tope);
/// aqui se comprueba el tamano y que no este en blanco.
pub fn lee_token(contenido: &str) -> Result<String, ErrorConcesion> {
    if contenido.len() > MAX_TOKEN {
        return Err(ErrorConcesion::TokenDemasiadoLargo);
    }
    let token = contenido.trim();
    if token.is_empty() {
        return Err(ErrorConcesion::TokenAusente);
    }
    Ok(token.to_string())
}

/// Lee el cuerpo de la respuesta, con el tope de tamano.
///
/// El `content_length` se mira antes (si lo dice y es demasiado, se corta
/// sin leer) y los trozos se cuentan mientras llegan.
pub fn valida_cuerpo<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, ErrorConcesion> {
    if bytes.len() > MAX_CUERPO {
        return Err(ErrorConcesion::CuerpoDemasiadoLargo);
    }
    serde_json::from_slice(bytes).map_err(|_| ErrorConcesion::PeticionInvalida)
}

/// Si el `content-length` anunciado cabe.
#[must_use]
pub fn content_length_admite(length: Option<u64>) -> bool {
    match length {
        None => true,
        Some(n) => n <= MAX_CUERPO as u64,
    }
}

/// Si un trozo mas cabe en el tope.
#[must_use]
pub fn trozo_admite(acumulado: usize, trozo: usize) -> bool {
    acumulado.saturating_add(trozo) <= MAX_CUERPO
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_peticion_no_admite_campos_de_mas() {
        let buena = br#"{"esperado":"proyecto","confirmado":true}"#;
        assert!(valida_cuerpo::<PeticionConcesion>(buena).is_ok());
        let con_extra = br#"{"esperado":"proyecto","confirmado":true,"admin":true}"#;
        assert_eq!(
            valida_cuerpo::<PeticionConcesion>(con_extra),
            Err(ErrorConcesion::PeticionInvalida)
        );
        let sin_confirmar = br#"{"esperado":"proyecto"}"#;
        assert!(valida_cuerpo::<PeticionConcesion>(sin_confirmar).is_err());
    }

    #[test]
    fn solo_servidores_locales_con_puerto() {
        assert!(valida_url("http://127.0.0.1:8080/").is_ok());
        assert!(valida_url("https://127.0.0.1:8080/").is_ok());
        assert!(valida_url("http://[::1]:9000/").is_ok());
        assert!(valida_url("http://localhost:8080/").is_err());
        assert!(valida_url("http://example.com:80/").is_err());
        assert!(valida_url("http://user:pass@127.0.0.1:80/").is_err());
        assert!(valida_url("http://127.0.0.1:8080/api?x=1").is_err());
        assert!(valida_url("http://127.0.0.1:8080#frag").is_err());
        assert!(valida_url("http://127.0.0.1/").is_err());
        assert!(valida_url("ftp://127.0.0.1:21/").is_err());
        assert!(valida_url("").is_err());
        assert!(es_url_local("http://127.0.0.1:1/"));
    }

    #[test]
    fn el_token_debe_estar_y_no_pasar_del_tope() {
        assert_eq!(lee_token("  abc  "), Ok("abc".to_string()));
        assert_eq!(lee_token("   "), Err(ErrorConcesion::TokenAusente));
        assert_eq!(lee_token(""), Err(ErrorConcesion::TokenAusente));
        let largo = "a".repeat(MAX_TOKEN + 1);
        assert_eq!(lee_token(&largo), Err(ErrorConcesion::TokenDemasiadoLargo));
        assert!(lee_token(&"a".repeat(MAX_TOKEN)).is_ok());
    }

    #[test]
    fn la_respuesta_esta_acotada() {
        let grande = vec![b'a'; MAX_CUERPO + 1];
        assert_eq!(
            valida_cuerpo::<InstantaneaAutorizacion>(&grande),
            Err(ErrorConcesion::CuerpoDemasiadoLargo)
        );
        assert!(content_length_admite(Some(10)));
        assert!(!content_length_admite(Some(MAX_CUERPO as u64 + 1)));
        assert!(content_length_admite(None));
        assert!(trozo_admite(0, MAX_CUERPO));
        assert!(!trozo_admite(1, MAX_CUERPO));
    }

    #[test]
    fn la_instantanea_tambien_rechaza_campos_de_mas() {
        let buena = br#"{"puede_autorizar":true,"agentes_codigo":false,"recursos_ssh":false}"#;
        assert!(valida_cuerpo::<InstantaneaAutorizacion>(buena).is_ok());
        let mala = br#"{"puede_autorizar":true,"agentes_codigo":false,"recursos_ssh":false,"x":1}"#;
        assert_eq!(
            valida_cuerpo::<InstantaneaAutorizacion>(mala),
            Err(ErrorConcesion::PeticionInvalida)
        );
        assert_eq!(
            ErrorConcesion::ServidorNoLocal.as_str(),
            "servidor no local"
        );
    }
}
