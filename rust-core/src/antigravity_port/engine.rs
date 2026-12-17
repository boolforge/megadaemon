//! The state of the engine of the original: the object that its RPCs
//! serve.
//!
//! The bodies of the RPCs are transcribed from the machine code of the
//! original (the evidence of every handler is in
//! `artifacts/re/evidence/handlers.json`): the condition of each branch
//! and the message of each error are the ones of the original.
//!
//! WHERE THE BODIES LIVE: Rust allows only ONE `impl LanguageServerService
//! for Engine` (two of them are a conflict of implementations, E0119), so
//! that single block lives in the module `metadata_rpcs`: the RPCs of the
//! auth of the original (which lived here) and the ones of the metadata and
//! of the machine of the user.

use std::path::PathBuf;

use crate::antigravity_rpc::contract::exa_cortex_pb::{
    GetGrantedScopesRequest, GetGrantedScopesResponse, ValidateProjectRequest,
    ValidateProjectResponse,
};
use crate::antigravity_rpc::PortError;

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
    /// The app data dir of the app: the directory where the app keeps its
    /// data (the `fs.AppDataDir` of the original).
    ///
    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_miscellaneous.go:144`):
    /// the handler of `GetStandaloneDir` joins the app data dir with
    /// "scratch" and answers with the display string of the path; when the
    /// app data dir is NOT there it answers with the error "failed to get
    /// app data dir".  The original keeps the directory in its filesystem
    /// (`fs.AppDataDir`), so the port keeps it in the engine.
    pub app_data_dir: Option<PathBuf>,
}

impl Engine {
    /// An engine with no metadata and no auth client.
    pub fn new() -> Self {
        Self {
            metadata: super::metadata::MetadataProvider::new(),
            auth_client: None,
            mode: String::new(),
            app_data_dir: None,
        }
    }

    /// The error of the original when the auth client is not there.
    pub fn auth_error(&self) -> String {
        auth_client_unavailable(&self.mode)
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
