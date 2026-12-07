//! Modelo de datos del estado de autenticación (`AuthResult`) y del tier.
//!
//! VERIFICACIÓN DEL LAYOUT
//! -----------------------
//! El `AuthResult` real del binario mide **168 bytes** (`0xA8`) y sus campos
//! They are at fixed offsets. It's not a guess: it comes from three sources
//! independientes que se cruzaron (informe `LS_AUTH_ANALYSIS.md` §11):
//!
//! 1. El `runtime._type` de `*AuthResult` (**0x8ddad20**): `Size_ = 0xA8` y su
//!    slice `Fields` (+56) con la tabla de offsets.
//! 2. Los *getters* generados (`GetHasValidAuth`, `GetUiMessage`, …), cada uno
//!    leyendo exactamente su offset.
//! 3. `(*AuthResult).Reset` (**0x5b36380**), que hace `memclr` de 164 B
//!    (168 − 4 del `sizeCache` final).
//!
//! ```text
//! | Offset | Campo           | Tipo Go                    |
//! |--------|-----------------|----------------------------|
//! | 0x00   | state           | protoimpl.MessageState (8) |
//! | 0x08   | has_valid_auth  | bool                       |
//! | 0x10   | ui_message      | string (16 B)              |
//! | 0x20   | is_gcp_tos      | bool                       |
//! | 0x28   | project_id      | string (16 B)              |
//! | 0x38   | location        | string (16 B)              |
//! | 0x48   | failure_details | interfaz (oneof, 16 B)    |
//! | 0x58   | granted_scopes  | []string (24 B)            |
//! | 0x70   | wif_provider    | string (16 B)              |
//! | 0x80   | auth_mode       | int32                      |
//! | 0x88   | unknown_fields  | []byte (24 B)              |
//! | 0xA0   | size_cache      | int32                      |
//! ```
//!
//! La cabecera protobuf **no** va al principio: `MessageState` ocupa los
//! primeros 8 B y `sizeCache`/`unknownFields` van **al final**. (La hipótesis
//! de una cabecera de 40 B era falsa.)
//!
//! THE “REGION-BYPASS” PATCH TOUCH THIS FIELD
//! -----------------------------------------
//! The analyzed binary is the **patched** LS of the region-bypass APK of the
//! etiqueta v2.4.1 (`sha256 = f25135e4…0ff27`, idéntico al `.so` de ese APK).
//! Compared to vanilla of the same version, it differs by **15 bytes** in 4 sections,
//! and the 3 points rewrite the same instruction:
//!
//! ```text
//! LDRB wN, [x0, #8]   ->   MOV wN, #1
//! ```
//!
//! El punto relevante está en `(*PersonalAuthValidator).Validate`
//! (validator.go:79), sobre el `AuthResult` que devuelve
//! `ValidateAndOnboardAccount`:
//!
//! ```text
//! 0x070e5b50  ldrb w3, [x0, #8]   ; vanilla: w3 = AuthResult.HasValidAuth
//! 0x070e5b54  tbz  w3, #0, ...   ; vanilla: si !HasValidAuth -> error
//! 0x070e5b50  mov  w3, #1         ; parche: forzar el flag
//! 0x070e5b54  strb w3, [x0, #8]   ; parche: HasValidAuth = true
//! ```
//!
//! ⇒ El parche hace que el LS acepte como autenticado un `AuthResult` que el
//! backend marcó con `has_valid_auth = false`. Esta reimplementación
//! reproduces **behavior of vanilla** (does not disguise authentication);
//! "bypass" mode is an explicit decision of the user.
//!
//! Los otros dos puntos (0x05353a7c, `grpc/internal/buffer.(*Unbounded[…]).Load`;
//! 0x06ce96f4, `completion_provider.(*DocumentCacheState).CheckAndUpdateRefreshStateForStart`)
//! They are collaterals of the same generic pattern. In LS v2.11.0 the patch
//! equivalent is 7 bytes at a single point, 0x0656dfbc, in the SAME function
//! `(*PersonalAuthValidator).Validate`: el objetivo es estable entre versiones.
//!
//! TAGS PROTO
//! ----------
//! `has_valid_auth = 1`, `ui_message = 2`, `is_gcp_tos = 3`, `project_id = 11`,
//! `location = 12`, `failure_details = 13` (oneof), `granted_scopes = 14`,
//! `wif_provider = 15`, `auth_mode = 16`.

use serde::{Deserialize, Serialize};

/// Tamaño del `AuthResult` real en el binario, en bytes.
///
/// `Size_ = 0xA8` en el `runtime._type` (0x8ddad20); confirmado además por el
/// `memclr` de 164 B de `(*AuthResult).Reset` (0x5b36380).
pub const AUTH_RESULT_SIZE: usize = 168;

/// Offset del booleano `has_valid_auth` dentro del `AuthResult`.
///
/// `GetHasValidAuth` (0x5b36560) lee `ldrb w0,[x0,#8]` ⇒ offset 8.
pub const HAS_VALID_AUTH_OFFSET: usize = 0x08;

/// Layout verificado del `AuthResult`: (nombre, offset, tamaño) de los 12
/// campos, en el orden real en memoria.
///
/// It is the same table that the report documents (§11) and that
/// `reference/ls_auth_contract.json` fija como contrato. Se declara aquí
/// to make the Rust module **self-contained** - the provenance lives together
/// to code, not in a document that can be desynchronized.
pub const AUTH_RESULT_LAYOUT: [(&str, u16, u16); 12] = [
    ("state", 0x00, 8),
    ("has_valid_auth", 0x08, 1),
    ("ui_message", 0x10, 16),
    ("is_gcp_tos", 0x20, 1),
    ("project_id", 0x28, 16),
    ("location", 0x38, 16),
    ("failure_details", 0x48, 16),
    ("granted_scopes", 0x58, 24),
    ("wif_provider", 0x70, 16),
    ("auth_mode", 0x80, 4),
    ("unknown_fields", 0x88, 24),
    ("size_cache", 0xA0, 4),
];

/// Los **12** sitios del binario que escriben `has_valid_auth`.
///
/// Verificado por un barrido exhaustivo de las instrucciones `STRB [Xn,#8]`
/// de todo `.text` (645 546 `ADRP` revisados): 21 candidatos en el área de
/// auth, of which 12 are real writers and 9 false positives
/// (longitud de `string` de 16 B, stores a la pila, otro mensaje).
///
/// `buildErrorResp` **no** está: su `AuthResult` nace a cero y por tanto
/// `has_valid_auth` queda en `false` sin escribir nada.
pub const HAS_VALID_AUTH_WRITERS: [u64; 12] = [
    0x70f9514, // (*Server).GetAuthStatus
    0x70fae5c, // (*Server).cliSessionAuthResult
    0x70e1748, // (*GatewayAuthClient) stub 1
    0x70e1798, // (*GatewayAuthClient) stub 2
    0x70e18a8, // (*GatewayAuthClient) stub 3
    0x70e1918, // (*GatewayAuthClient) stub 4
    0x70e4234, // (*AuthClient).ValidateProject
    0x70e527c, // (*AuthClient).SelectLicense
    0x70e59f4, // (*InternalAuthValidator).Validate
    0x70e5b54, // (*PersonalAuthValidator).Validate
    0x70e5d68, // (*EnterpriseAuthValidator).Validate
    0x70e62c0, // ValidateAndOnboardAccount
];

/// Modo de autenticación que el LS publica en `auth_mode` (campo 16).
///
/// VERIFIED against the proto descriptor embedded in the binary, not against
/// nombres de símbolos: el enum vive como bytes en el `FileDescriptorProto`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuthMode {
    /// 0 — the LS doesn't know (or won't tell) what mode it is in.
    #[default]
    Unspecified = 0,
    /// 1 — personal account of the end user.
    PersonalConsumer = 1,
    /// 2 — organización con licencia de empresa.
    BusinessLicensedEnterprise = 2,
    /// 3 — "Agent Platform" with pay per use.
    ///
    /// An earlier version of the report assigned a 5 to this mode: it is a
    /// error, el 5 es `EnterpriseGateway` (lo que escriben los stubs de
    /// `(*GatewayAuthClient)`).
    BusinessAgentPlatformPayGo = 3,
    /// 4 — autenticación por clave de API de Gemini.
    GeminiApiKey = 4,
    /// 5 — proxy corporativo (Enterprise Gateway) en medio del camino.
    EnterpriseGateway = 5,
}

impl AuthMode {
    /// Returns the name of the enum as it appears in the proto descriptor.
    pub fn as_str(self) -> &'static str {
        match self {
            AuthMode::Unspecified => "AUTH_MODE_UNSPECIFIED",
            AuthMode::PersonalConsumer => "AUTH_MODE_PERSONAL_CONSUMER",
            AuthMode::BusinessLicensedEnterprise => "AUTH_MODE_BUSINESS_LICENSED_ENTERPRISE",
            AuthMode::BusinessAgentPlatformPayGo => "AUTH_MODE_BUSINESS_AGENT_PLATFORM_PAYGO",
            AuthMode::GeminiApiKey => "AUTH_MODE_GEMINI_API_KEY",
            AuthMode::EnterpriseGateway => "AUTH_MODE_ENTERPRISE_GATEWAY",
        }
    }

    /// Convierte un entero (el valor que llega por protobuf) en `AuthMode`.
    ///
    /// Los valores desconocidos se mapean a `Unspecified` en vez de fallar:
    /// a newer LS that adds a value should not bring down the daemon.
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => AuthMode::PersonalConsumer,
            2 => AuthMode::BusinessLicensedEnterprise,
            3 => AuthMode::BusinessAgentPlatformPayGo,
            4 => AuthMode::GeminiApiKey,
            5 => AuthMode::EnterpriseGateway,
            _ => AuthMode::Unspecified,
        }
    }
}

/// Authentication state that the LS returns to the application.
///
/// Es el tipo que el IDE consume por el RPC `GetAuthStatus`
/// (`rpcs_auth.go:15`, VA real **0x70f93c0**).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthResult {
    /// `has_valid_auth` — el booleano que decide si se pinta el prompt de
    /// login.
    ///
    /// VERIFICADO: lo escriben **12** sitios del propio LS (no se decodifica:
    /// is *built*). On the error path you never write: it remains in
    /// `false` porque el struct acaba de salir de `runtime.newobject`.
    #[serde(default)]
    pub has_valid_auth: bool,

    /// `ui_message` — texto libre que la app puede pintar.
    #[serde(default)]
    pub ui_message: String,

    /// `is_gcp_tos` — el usuario aceptó los Términos de Servicio de Google
    /// Cloud.
    ///
    /// Se copia de `OAuthTokenInfo.IsGcpTos` (offset +0x40 de ese mensaje:
    /// `ldrb w3,[x0,0x40]` en 0x70f94dc).
    #[serde(default)]
    pub is_gcp_tos: bool,

    /// `project_id` — el `cloudaicompanion_project` del backend.
    #[serde(default)]
    pub project_id: String,

    /// `location` — la región del proyecto.
    #[serde(default)]
    pub location: String,

    /// `failure_details` — el `oneof` con el motivo del fallo (vacío si el
    /// resultado es válido).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_details: Option<crate::ls_auth::failure::FailureDetails>,

    /// `granted_scopes` — los scopes OAuth concedidos.
    #[serde(default)]
    pub granted_scopes: Vec<String>,

    /// `wif_provider` — proveedor de credenciales de workstation, si aplica.
    #[serde(default)]
    pub wif_provider: String,

    /// `auth_mode` — el modo de autenticación resuelto.
    #[serde(default)]
    pub auth_mode: AuthMode,
}

/// Nivel de servicio del usuario (`UserTier`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tier {
    /// Identificador del tier (p. ej. `"free-tier"`).
    pub id: String,
    /// Nombre legible del tier.
    pub name: String,
    /// `uses_gcp_tos`: el tier obliga a aceptar los TOS de Google Cloud.
    ///
    /// CRUCE SEMÁNTICO VERIFICADO: `AuthResult.is_gcp_tos` ↔
    /// `UserTier.uses_gcp_tos` ⇒ es el mismo dato, del backend al estado.
    #[serde(default)]
    pub uses_gcp_tos: bool,
    /// Si el tier concede acceso al servicio.
    #[serde(default)]
    pub allowed: bool,
}

/// Respuesta de tier/entitlement del backend.
///
/// Es la parte de `UserTier` que el LS consume para decidir validez y para
/// rellenar el `AuthResult`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserTierResponse {
    /// The user's tier.
    #[serde(default)]
    pub current_tier: Option<Tier>,
    /// Tiers que NO dan acceso.
    ///
    /// CRUCE SEMÁNTICO VERIFICADO: `AuthResult.ineligible` ↔
    /// `LoadCodeAssistResponse.ineligible_tiers` ⇒ el backend es el que
    /// produces the auth status "ineligible" reason.
    #[serde(default)]
    pub ineligible_tiers: Vec<Tier>,
    /// Tiers que SÍ dan acceso.
    #[serde(default)]
    pub allowed_tiers: Vec<Tier>,
    /// El proyecto (`cloudaicompanion_project`).
    #[serde(default)]
    pub project_id: String,
    /// The project region.
    #[serde(default)]
    pub location: String,
    /// `google.rpc.Status` de validación del proyecto: si tiene error, el
    /// proyecto no vale.
    #[serde(default)]
    pub project_validation_error: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_result_size_is_the_verified_one() {
        assert_eq!(AUTH_RESULT_SIZE, 168);
        assert_eq!(HAS_VALID_AUTH_OFFSET, 8);
    }

    #[test]
    fn layout_table_matches_the_binary() {
        assert_eq!(AUTH_RESULT_LAYOUT.len(), 12);
        assert_eq!(AUTH_RESULT_LAYOUT[0].0, "state");
        assert_eq!(AUTH_RESULT_LAYOUT[1].0, "has_valid_auth");
        assert_eq!(AUTH_RESULT_LAYOUT[1].1, 0x08);
        assert_eq!(AUTH_RESULT_LAYOUT[11].0, "size_cache");
        assert_eq!(AUTH_RESULT_LAYOUT[11].1, 0xA0);
        // El último campo acaba en 0xA4 y el struct se rellena a 0xA8.
        let end = AUTH_RESULT_LAYOUT[11].1 as usize + AUTH_RESULT_LAYOUT[11].2 as usize;
        assert_eq!(end, 0xA4);
        assert_eq!(end + 4, AUTH_RESULT_SIZE);
        // The fields do not overlap and are in increasing order.
        for w in AUTH_RESULT_LAYOUT.windows(2) {
            assert!(
                (w[0].1 as usize + w[0].2 as usize) <= w[1].1 as usize,
                "{} se solapa con {}",
                w[0].0,
                w[1].0
            );
        }
    }

    #[test]
    fn there_are_twelve_has_valid_auth_writers() {
        assert_eq!(HAS_VALID_AUTH_WRITERS.len(), 12);
        let mut sorted = HAS_VALID_AUTH_WRITERS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 12, "hay VAs duplicados");
        assert_eq!(sorted[0], 0x70e1748);
        assert_eq!(sorted[11], 0x70fae5c);
    }

    #[test]
    fn auth_mode_names_match_the_descriptor() {
        assert_eq!(AuthMode::Unspecified.as_str(), "AUTH_MODE_UNSPECIFIED");
        assert_eq!(
            AuthMode::PersonalConsumer.as_str(),
            "AUTH_MODE_PERSONAL_CONSUMER"
        );
        assert_eq!(
            AuthMode::BusinessLicensedEnterprise.as_str(),
            "AUTH_MODE_BUSINESS_LICENSED_ENTERPRISE"
        );
        assert_eq!(
            AuthMode::BusinessAgentPlatformPayGo.as_str(),
            "AUTH_MODE_BUSINESS_AGENT_PLATFORM_PAYGO"
        );
        assert_eq!(AuthMode::GeminiApiKey.as_str(), "AUTH_MODE_GEMINI_API_KEY");
        assert_eq!(
            AuthMode::EnterpriseGateway.as_str(),
            "AUTH_MODE_ENTERPRISE_GATEWAY"
        );
    }

    #[test]
    fn auth_mode_values_are_stable() {
        // The value 5 is ENTERPRISE_GATEWAY (what the stubs of the
        // gateway), NO pay-go: es una corrección documentada.
        assert_eq!(AuthMode::EnterpriseGateway as i32, 5);
        assert_eq!(AuthMode::BusinessAgentPlatformPayGo as i32, 3);
        assert_eq!(AuthMode::from_i32(5), AuthMode::EnterpriseGateway);
        assert_eq!(AuthMode::from_i32(99), AuthMode::Unspecified);
    }

    #[test]
    fn auth_result_roundtrips_through_json() {
        let r = AuthResult {
            has_valid_auth: true,
            ui_message: "hola".into(),
            is_gcp_tos: true,
            project_id: "p".into(),
            location: "us-central1".into(),
            auth_mode: AuthMode::PersonalConsumer,
            ..Default::default()
        };
        let js = serde_json::to_string(&r).expect("serializa");
        let back: AuthResult = serde_json::from_str(&js).expect("deserializa");
        assert_eq!(r, back);
    }
}
