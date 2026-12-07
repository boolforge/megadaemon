//! A grant (permission) request to the MCP server: explicit, limited and
//! sin credenciales de mas.
//!
//! # ORIGEN (puerto directo, Apache-2.0)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `yyjeqhc/webcodex` | `apps/desktop/src-tauri/src/runner_capability_grant.rs` | `GrantRequest` / `AuthorizationSnapshot` / `observe` / `read_user_token` |
//!
//! The attribution is in `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # THAT IS TRANSPLANT (the idea, not the file)
//!
//! 1. The request is EXPLICIT: only the provided fields are allowed
//!    (`deny_unknown_fields`). Un cliente que mande un campo de mas NO entra:
//! If the format accepts extra-fields, a client can sneak in permissions that the
//!    servidor no pidio.
//! 2. La respuesta se ACOTA: 4 KB como maximo, mirando el `content-length` y
//! counting the pieces that arrive. A hostile server (or server error)
//! proxy) cannot flood the reader.
//! 3. The token is read from the user's FILE and with a hard limit (16 KB + 1
//! to notice the overflow), and it releases as soon as it is used. I never know
//! They interpolate values ​​from an operator environment file.
//! 4. Server has to be LOCAL: `http`/`https`, loop literal host
//!    (`127.0.0.1` o `[::1]`), puerto obligatorio, sin usuario ni contrasena en
//! the URL, without path, without query and without fragment. And without redirects: a
//! redirection can take the request to another site.
//!
//! # ADAPTATIONS (because it is not a copy)
//!
//! * Without HTTP client: only the URL, token, body and name are validated here.
//! response size; transportation is the caller's.
//! * `reqwest` / `url` fuera: la URL se comprueba con un analizador propio,
//! small and explicit (this module cannot depend on anything).
//! * `SettingsTarget` del upstream -> `esperado` como texto: el destino
//!   concreto es del daemon.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The maximum size of the response that is accepted (4 KB).
pub const MAX_CUERPO: usize = 4096;
/// The maximum size of the user's token (16 KB).
pub const MAX_TOKEN: usize = 16 * 1024;

/// Why is a concession request rejected?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorConcesion {
    /// The body is not valid (or has fields that are not requested).
    PeticionInvalida,
    /// No hay token.
    TokenAusente,
    /// El token es mas largo de lo permitido.
    TokenDemasiadoLargo,
    /// La respuesta es mas larga de lo permitido.
    CuerpoDemasiadoLargo,
    /// The URL is not from a valid local server.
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
    /// What is expected to be granted (the destination that the operator confirmed).
    pub esperado: String,
    /// Which the operator has really confirmed.
    pub confirmado: bool,
}

/// The state that is read from the server, with the USER token (never with
/// autoridad de operador).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstantaneaAutorizacion {
    /// Which can be authorized here.
    pub puede_autorizar: bool,
    /// Si hay agentes de codigo.
    pub agentes_codigo: bool,
    /// Si hay recursos ssh.
    pub recursos_ssh: bool,
}

/// If the URL is from an allowable LOCAL server.
///
/// * esquema `http` o `https`;
/// * host literal de bucle: `127.0.0.1` o `[::1]`;
/// * puerto obligatorio;
/// * without username or password;
/// * sin ruta, sin consulta y sin fragmento.
#[must_use]
pub fn es_url_local(url: &str) -> bool {
    valida_url(url).is_ok()
}

/// Validate the local server URL.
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
        .find(|c| ['/', '?', '#'].contains(&c))
        .unwrap_or(resto.len());
    let (autoridad, cola) = resto.split_at(fin);
    if !cola.is_empty() && cola != "/" {
        // A route, a query, or a fragment: not supported.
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

/// Read the user's token: it must be there and not exceed the limit.
///
/// The content is passed in its entirety (the caller has already read it with its own limit);
/// Here you check the size and that it is not blank.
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

/// Read the body of the response, with the size cap.
///
/// The `content_length` is looked at before (if it says it and it is too much, it is cut
/// unread) and the pieces are counted as they arrive.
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

/// If one more piece fits on the top.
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
    fn only_local_servers_with_port() {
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
