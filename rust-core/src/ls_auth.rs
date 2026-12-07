//! `ls_auth` — reimplementación en Rust de la semántica de autenticación del
//! **Language Server de Antigravity** (`liblanguage_server.so`).
//!
//! WHAT IS THIS MODULE
//! ------------------
//! Antigravity's Language Server (LS) is a Go binary from Google
//! (ELF64 aarch64 PIE, stripped) exposing an RPC Connect
//! (`exa.language_server_pb.LanguageServerService`, 331 métodos) y que, entre
//! Other things, it maintains the **authentication state** that the IDE consumes
//! mediante `GetAuthStatus`.
//!
//! This module is the **portable reimplementation** of that state: the types,
//! the decision rule and backend error classification. No
//! depende del `.so` original, no habla con la red y no tiene estado global:
//! is a pure library, designed so that the rest of MegaDaemon (engine,
//! MCP, cockpit) can reason about "is the user authenticated?" without
//! adivinar.
//!
//! WHY IT EXISTS (and why it is verified like this)
//! ----------------------------------------------
//! Each rule in this module comes from a **disassembly check**
//! about the actual binary, not from an assumption or documentation:
//!
//! * El layout del `AuthResult` (168 B, `has_valid_auth` en el offset 8) sale
//!   de tres fuentes independientes: el `runtime._type` (0x8ddad20), los
//!   *getters* generados y `(*AuthResult).Reset`.
//! * Los **12** sitios que escriben `has_valid_auth` salen de un barrido
//!   exhaustivo de `STRB [Xn,#8]` sobre todo `.text` (21 candidatos en el
//!   área de auth: 12 reales, 9 falsos positivos documentados).
//! * Las **7** variantes del `oneof` `failure_details` se identifican por su
//! *itab* (0x8f12448 … 0x8f12508) and by its build points.
//! * The **terminal rejection** rule exits the disassembly of
//!   `isTerminalCredentialRejection` (0x70e1c10).
//! * The construction of **URLs** comes out of the disassembly of
//!   `constructCodeAssistEndpoint` (0x66c6680).
//!
//! El informe completo con las citas `fichero:línea` está en
//! `docs/LS_AUTH_ANALYSIS.md` (copia en `/workspace/out/`).
//!
//! WHAT IS AND WHAT IS NOT VERIFIED
//! ----------------------------------------
//! * **Verificado**: layout, escritores, variantes, regla terminal vs
//!   transitoria, formato de URL, valor del prefijo `v1internal`, enum
//!   `AuthMode`, y el **slot 2** (`0x28`) de la interfaz `AuthProvider` como
//!   `GetEndpointURL` (reconstruidos los 7 *itabs* de proveedor; ver
//!   `ls_auth/endpoint.rs`).
//! * **Verificado en la v5**: las ramas `project_required` y
//!   `license_required` **no** escriben `ui_message` (offset `0x10`): sólo
//!   `failure_details` (`0x48`) y `granted_scopes` (`0x50`/`0x58`/`0x68`).
//! * **UNVERIFIED** (marked as such in the code): the exact text that
//!   el usuario vería en `project_required`/`license_required`, que **no
//! is in the binary** because of the above; and the entry point of the app
//!   cliente que consume el `AuthResult` (fuera de este `.so`).
//!
//! REGLAS
//! ------
//! * **Cero dependencias**: el núcleo no usa nada fuera de `std` (+ `serde`
//! only for public types, which are serialized directly in the APIs
//!   JSON del daemon).
//! * **Cero red, cero ficheros, cero estado global**: todo es puro y
//!   testeable.
//! * **Sin panics**: las funciones que pueden fallar devuelven `Result`; las
//! that cannot fail return an explicit default value. There is no
//!   `unwrap()` ni `expect()` fuera de los tests.
//!
//! USO TYPICO
//! ----------
//! ```no_run
//! use megadaemon_core::ls_auth::{self, AuthMode, UserTierResponse};
//!
//! let resp = UserTierResponse {
//!     current_tier: Some(ls_auth::Tier { id: "free".into(), name: "Free".into(), uses_gcp_tos: true, allowed: true }),
//!     allowed_tiers: vec![ls_auth::Tier { id: "free".into(), name: "Free".into(), uses_gcp_tos: true, allowed: true }],
//!     ineligible_tiers: vec![],
//!     project_id: "proj".into(),
//!     location: "us-central1".into(),
//!     project_validation_error: String::new(),
//! };
//! let outcome = ls_auth::validate_tier_response(&resp);
//! assert!(outcome.valid);
//! assert_eq!(outcome.result().auth_mode, AuthMode::PersonalConsumer);
//! ```

pub mod decision;
pub mod endpoint;
pub mod failure;
pub mod model;
pub mod terminal;

pub use decision::{validate_tier_response, Outcome};
pub use endpoint::{
    endpoint_url, method_from_url, resource_url, BackendMethod, V1_INTERNAL_PREFIX,
};
pub use failure::{FailureDetails, FailureKind, FailureVariant, FAILURE_VARIANTS};
pub use model::{AuthMode, AuthResult, Tier, UserTierResponse, AUTH_RESULT_SIZE};
pub use terminal::{
    is_terminal_credential_rejection, BackendError, TerminalRejection, INVALID_GRANT_REASON,
};
