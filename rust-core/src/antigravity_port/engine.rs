//! The implementation of the port: the state of the engine of the
//! original and the bodies of the RPCs that the evidence allows to write.
//!
//! The bodies of the handlers are transcribed from the machine code of the
//! original (the evidence of every handler is in
//! `artifacts/re/evidence/handlers.json`): the condition of each branch
//! and the message of each error are the ones of the original.

use crate::antigravity_rpc::contract::exa_cortex_pb::{
    GetGrantedScopesRequest, GetGrantedScopesResponse, ValidateProjectRequest,
    ValidateProjectResponse,
};
use crate::antigravity_rpc::{LanguageServerService, PortError};

use super::language_server::auth_client_unavailable;

/// The auth client of the original (the interface that the handlers of the
/// language server use).
///
/// MEASURED (the machine code of the original): the handlers read the client
/// from the server (the field at the offset 0x3d8) and, when it is nil, they
/// answer with the error of `authClientUnavailableError`; when it is
/// there, they call its method through the table of the interface.
pub trait AuthClient {
    /// `ValidateProject` of the original.
    fn validate_project(
        &self,
        request: ValidateProjectRequest,
    ) -> Result<ValidateProjectResponse, PortError>;

    /// `GetGrantedScopes` of the original.
    fn get_granted_scopes(
        &self,
        request: GetGrantedScopesRequest,
    ) -> Result<GetGrantedScopesResponse, PortError>;
}

/// The state of the engine of the original.
#[derive(Default)]
pub struct Engine {
    /// The metadata of the app (`metadata_provider.GetMetadata`).
    pub metadata: super::metadata::MetadataProvider,
    /// The auth client of the original: when it is not there, the handlers
    /// answer with the error of `authClientUnavailableError`.
    pub auth_client: Option<Box<dyn AuthClient>>,
    /// The mode of the session ("antigravity-hub", "cli", "standalone" or
    /// "stubby-auth"): it is the argument of the error of the auth client.
    pub mode: String,
}

impl Engine {
    /// An engine with no metadata and no auth client.
    pub fn new() -> Self {
        Self {
            metadata: super::metadata::MetadataProvider::new(),
            auth_client: None,
            mode: String::new(),
        }
    }

    /// The error of the original when the auth client is not there.
    pub fn auth_error(&self) -> String {
        auth_client_unavailable(&self.mode)
    }
}

impl LanguageServerService for Engine {
    /// MEASURED (the machine code of the original, `rpcs_project.go`):
    /// the handler reads the auth client of the server and, when it is nil,
    /// it answers with the error of `authClientUnavailableError`; when
    /// it is there, it calls `ValidateProject` of it.
    fn validate_project(
        &self,
        request: ValidateProjectRequest,
    ) -> Result<ValidateProjectResponse, PortError> {
        match &self.auth_client {
            None => Err(PortError {
                message: auth_client_unavailable(&self.mode),
            }),
            Some(client) => client.validate_project(request),
        }
    }

    /// MEASURED (the machine code of the original): the same shape as
    /// `ValidateProject`, with `GetGrantedScopes`.
    fn get_granted_scopes(
        &self,
        request: GetGrantedScopesRequest,
    ) -> Result<GetGrantedScopesResponse, PortError> {
        match &self.auth_client {
            None => Err(PortError {
                message: auth_client_unavailable(&self.mode),
            }),
            Some(client) => client.get_granted_scopes(request),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Engine;
    use crate::antigravity_rpc::LanguageServerService;

    /// The error of the original, verbatim, with the mode of the session.
    const MESSAGE: &str = "auth client is not initialized for cli: interactive auth is only supported in antigravity-hub mode and is unavailable in cli, standalone, or stubby-auth modes";

    #[test]
    fn the_rpc_that_needs_the_auth_client_answers_the_error_of_the_original() {
        let engine = Engine {
            mode: "cli".to_string(),
            ..Engine::new()
        };
        let error = LanguageServerService::validate_project(&engine, Default::default())
            .expect_err("the auth client is not there");
        assert_eq!(error.message, MESSAGE);
    }

    #[test]
    fn the_rpc_that_needs_the_scopes_answers_the_error_of_the_original() {
        let engine = Engine {
            mode: "cli".to_string(),
            ..Engine::new()
        };
        let error = LanguageServerService::get_granted_scopes(&engine, Default::default())
            .expect_err("the auth client is not there");
        assert_eq!(error.message, MESSAGE);
    }
}
