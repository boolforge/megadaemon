// ! The admission of a key: what is checked BEFORE using it and what scope
// ! concede.
//!
// ! # ORIGIN (direct port, MIT)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `ximatai/codexone` | `rust/execution/src/admission.rs` | `Key` / `KeyPolicy` / `KeyLimits` / `checked_key` / `authenticate` |
//! | `ximatai/codexone` | `rust/execution/src/model.rs` | `valid_id` / `valid_model` / `check_time` / `MAX_AMOUNT` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
// ! # THAT IS TRANSPLANT (the idea, not the file)
//!
// ! 1. A key is CHECKED before being valid: id and principal with form
//!    (alfanumerico y `-._`, 64 bytes como maximo), revision en 1..=1.000.000,
// !    valid instants and limits in 1..=1,000,000,000,000.
//! 2. Si ALGO de eso no cuadra, el fallo es `almacen no disponible` (el
//!    registro esta corrupto), NO `no autorizado`: son dos cosas distintas y
// !    confusing them hides a broken piece of information.
//! 3. Una clave deshabilitada o archivada es `no autorizada`.
//! 4. Una clave caducada es `caducada`: un tercer motivo, para que quien llama
// !    can replace it.
// ! 5. Politics is translated into the SCOPE that is granted to it: models, vision,
// !    image generation, images by model and reasoning efforts.
//!
// ! # ADAPTATIONS (because it is not a copy)
//!
//! * SQLite (`rusqlite`) fuera: aqui solo se comprueba la clave ya leida; el
// !   warehouse belongs to the caller.
//! * `ExecutionError` del upstream -> `ErrorClave` con tres casos y su
// !   message.
//! * `Nullable<T>` (que distingue `null` de ausente) se conserva como
//!   `Anulable<T>`.

use serde::Deserialize;
use std::collections::HashMap;

// / The limit of any amount (instants, limits, tokens).
pub const MAX_CANTIDAD: i64 = 1_000_000_000_000;
// / The revision limit of a key.
pub const MAX_REVISION: i64 = 1_000_000;
// / The limit of the length of an id.
pub const MAX_ID: usize = 64;
// / The maximum length of a model name.
pub const MAX_MODELO: usize = 128;

// / Why a key is rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorClave {
    // / The registry is corrupt or incomplete: the store did not serve a key
    // /usable (not the same as an unauthorized key).
    AlmacenNoDisponible,
    // / The key is invalid: it is disabled, archived or does not exist.
    NoAutorizada,
    // / The key has expired.
    Caducada,
}

impl ErrorClave {
    // / The reason, in text.
    # [must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AlmacenNoDisponible => "almacen no disponible",
            Self::NoAutorizada => "no autorizada",
            Self::Caducada => "caducada",
        }
    }
}

/// Un valor que puede venir `null` o ausente (y se distinguen).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(transparent)]
pub struct Anulable<T>(pub Option<T>);

// / The default image list: empty, but present.
fn lista_imagenes_vacia() -> Anulable<Vec<String>> {
    Anulable(Some(Vec::new()))
}

// / The key, as stored by the warehouse.
#[derive(Debug, Clone, Deserialize)]
# [serde(rename_all = "camelCase")]
pub struct Clave {
    /// Su id.
    pub id: String,
    // / Who uses it.
    pub principal: String,
    // / Your review (goes up when policy changes).
    pub revision: i64,
    // / If enabled.
    pub enabled: bool,
    // / When expires (epoch, seconds).
    pub expires_at_unix_seconds: Option<i64>,
    // / When archived (epoch, seconds).
    pub archived_at_unix_seconds: Option<i64>,
    // / His politics.
    pub policy: PoliticaClave,
}

// / The politics of a key.
#[derive(Debug, Clone, Deserialize)]
# [serde(rename_all = "camelCase")]
pub struct PoliticaClave {
    /// Los modelos que puede usar (`None` = todos).
    #[serde(default)]
    pub models: Anulable<Vec<String>>,
    // / Whether it supports image input.
    #[serde(default)]
    pub vision_input: bool,
    // / Yes, it supports image generation.
    #[serde(default)]
    pub image_generation: bool,
    // / The image models you can use.
    # [serde(default = "empty_image_list")]
    pub image_models: Anulable<Vec<String>>,
    // / Reasoning efforts by model.
    #[serde(default)]
    pub reasoning_efforts: Option<HashMap<String, Vec<String>>>,
    // / Its limits.
    pub limits: LimitesClave,
}

// / The limits of a key.
#[derive(Debug, Clone, Deserialize)]
# [serde(rename_all = "camelCase")]
pub struct LimitesClave {
    // / How many active executions it supports.
    pub active: Anulable<i64>,
    // / How many tokens it supports.
    pub tokens: Option<i64>,
}

// / The scope granted to a supported key.
#[derive(Debug, Clone, PartialEq)]
pub struct AmbitoClave {
    /// Los modelos que puede usar (`None` = todos).
    pub models: Option<Vec<String>>,
    // / Whether it supports image input.
    pub vision_input: bool,
    // / Yes, it supports image generation.
    pub image_generation: bool,
    // / The image models you can use.
    pub image_models: Option<Vec<String>>,
    // / Reasoning efforts by model.
    pub reasoning_efforts: Option<HashMap<String, Vec<String>>>,
}

/// Un texto con forma de id: alfanumerico y `-._`, hasta 64 bytes.
# [must_use]
pub fn id_valido(valor: &str) -> bool {
    texto_valido(valor, MAX_ID)
        && valor
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
}

/// Un texto con forma de modelo: alfanumerico y `-./:_`, hasta 128 bytes.
# [must_use]
pub fn modelo_valido(valor: &str) -> bool {
    texto_valido(valor, MAX_MODELO)
        && valor
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-./:_".contains(&b))
}

// / A non-empty text, without nulls, of limited length.
# [must_use]
pub fn texto_valido(valor: &str, max: usize) -> bool {
    !valor.is_empty() && valor.len() <= max && !valor.as_bytes().contains(&0)
}

/// Un instante utilizable (1..=`MAX_CANTIDAD`).
# [must_use]
pub fn instante_valido(instante: i64) -> bool {
    (1..=MAX_CANTIDAD).contains(&instante)
}

// / Checks the key and returns the scope granted to it.
///
// /* form of id/principal, revision, times and limits: if something doesn't add up,
///   el registro esta corrupto -> `AlmacenNoDisponible`;
/// * deshabilitada o archivada -> `NoAutorizada`;
/// * caducada -> `Caducada`.
pub fn comprobar_clave(clave: &Clave, ahora: i64) -> Result<AmbitoClave, ErrorClave> {
    if !id_valido(&clave.id)
        || !id_valido(&clave.principal)
        || !(1..=MAX_REVISION).contains(&clave.revision)
        || clave
            .expires_at_unix_seconds
            .is_some_and(|t| !instante_valido(t))
        || clave
            .archived_at_unix_seconds
            .is_some_and(|t| t <= 0 || clave.enabled)
        || [clave.policy.limits.active.0, clave.policy.limits.tokens]
            .into_iter()
            .flatten()
            .any(|limite| !(1..=MAX_CANTIDAD).contains(&limite))
    {
        return Err(ErrorClave::AlmacenNoDisponible);
    }
    if !clave.enabled || clave.archived_at_unix_seconds.is_some() {
        return Err(ErrorClave::NoAutorizada);
    }
    if clave.expires_at_unix_seconds.is_some_and(|t| ahora >= t) {
        return Err(ErrorClave::Caducada);
    }
    Ok(ambito(clave))
}

// / The scope granted by the key policy.
# [must_use]
pub fn ambito(clave: &Clave) -> AmbitoClave {
    AmbitoClave {
        models: clave.policy.models.0.clone(),
        vision_input: clave.policy.vision_input,
        image_generation: clave.policy.image_generation,
        image_models: clave.policy.image_models.0.clone(),
        reasoning_efforts: clave.policy.reasoning_efforts.clone(),
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    fn clave() -> Clave {
        Clave {
            id: "clave-1".to_string(),
            principal: "equipo".to_string(),
            revision: 3,
            enabled: true,
            expires_at_unix_seconds: Some(10_000),
            archived_at_unix_seconds: None,
            policy: PoliticaClave {
                models: Anulable(Some(vec!["gpt-5".to_string()])),
                vision_input: true,
                image_generation: false,
                image_models: Anulable(Some(vec![])),
                reasoning_efforts: None,
                limits: LimitesClave {
                    active: Anulable(Some(4)),
                    tokens: Some(1_000_000),
                },
            },
        }
    }

    # [test]
    fn una_clave_valida_da_su_ambito() {
        let c = clave();
        let a = comprobar_clave(&c, 1_000).expect("la clave vale");
        assert_eq!(a.models, Some(vec!["gpt-5".to_string()]));
        assert!(a.vision_input);
        assert!(!a.image_generation);
        assert_eq!(a.image_models, Some(vec![]));
    }

    # [test]
    fn deshabilitada_o_archivada_es_no_autorizada() {
        let mut c = clave();
        c.enabled = false;
        assert_eq!(comprobar_clave(&c, 1_000), Err(ErrorClave::NoAutorizada));
        let mut c = clave();
        c.archived_at_unix_seconds = Some(500);
        // Archived and enabled at the same time: the record contradicts itself.
        assert_eq!(
            comprobar_clave(&c, 1_000),
            Err(ErrorClave::AlmacenNoDisponible)
        );
        // Truly Archived (Disabled): Unauthorized.
        c.enabled = false;
        assert_eq!(comprobar_clave(&c, 1_000), Err(ErrorClave::NoAutorizada));
    }

    # [test]
    fn caducada_es_un_motivo_distinto() {
        let c = clave();
        assert_eq!(comprobar_clave(&c, 10_000), Err(ErrorClave::Caducada));
        assert_eq!(comprobar_clave(&c, 9_999).is_ok(), true);
    }

    # [test]
    fn un_registro_corrupto_no_es_una_clave_no_autorizada() {
        let mut c = clave();
        c.id = "no vale".to_string();
        assert_eq!(
            comprobar_clave(&c, 1_000),
            Err(ErrorClave::AlmacenNoDisponible)
        );
        let mut c = clave();
        c.revision = 0;
        assert_eq!(
            comprobar_clave(&c, 1_000),
            Err(ErrorClave::AlmacenNoDisponible)
        );
        let mut c = clave();
        c.policy.limits.tokens = Some(0);
        assert_eq!(
            comprobar_clave(&c, 1_000),
            Err(ErrorClave::AlmacenNoDisponible)
        );
        let mut c = clave();
        c.policy.limits.active = Anulable(Some(MAX_CANTIDAD + 1));
        assert_eq!(
            comprobar_clave(&c, 1_000),
            Err(ErrorClave::AlmacenNoDisponible)
        );
        let mut c = clave();
        c.expires_at_unix_seconds = Some(0);
        assert_eq!(
            comprobar_clave(&c, 1_000),
            Err(ErrorClave::AlmacenNoDisponible)
        );
    }

    # [test]
    fn las_formas_de_id_y_de_modelo() {
        assert!(id_valido("clave-1"));
        assert!(id_valido("a.b_c"));
        assert!(!id_valido(""));
        assert!(!id_valido("con espacio"));
        assert!(!id_valido(&"a".repeat(MAX_ID + 1)));
        assert!(modelo_valido("openai/gpt-5"));
        assert!(!modelo_valido("con espacio"));
        assert!(instante_valido(1));
        assert!(!instante_valido(0));
        assert!(!instante_valido(MAX_CANTIDAD + 1));
        assert_eq!(ErrorClave::Caducada.as_str(), "caducada");
    }
}
