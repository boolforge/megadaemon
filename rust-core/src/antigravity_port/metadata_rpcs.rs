//! The bodies of the RPCs of the language server of the original that
//! the evidence of its machine code allows to write.
//!
//! MEASURED (the machine code of the original, `artifacts/re/evidence/`):
//! the body of every RPC here is transcribed from the evidence of its
//! handler: the functions of the original that it calls and the literals
//! that it builds are in the ledger, and the message of every error is
//! the literal of the original, verbatim.
//!
//! WHY THE SINGLE BLOCK OF THE TRAIT IS HERE: Rust allows only ONE `impl
//! LanguageServerService for Engine` (two of them are a conflict of
//! implementations, E0119), so this module holds that single block: the
//! RPCs of the auth of the original (which lived in `engine.rs`, with
//! the same bodies and the same messages) and the ones of the metadata and
//! of the machine of the user.
//!
//! THE RPCs THAT ARE PORTED HERE
//! -----------------------------
//!
//! * `ValidateProject` (`rpcs_auth.go:109`) and `GetGrantedScopes`
//!   (`rpcs_auth.go:122`): the body of the original, moved verbatim.
//! * `GetUserStatus` (`rpcs_seat_management.go:81`): it reads the
//!   metadata of the app and answers the status of the user.
//! * `GetLocalUserInfo` (`rpcs_local_user_info.go:36`): it answers the
//!   name of the user and the URI of its home directory, and it fails
//!   with the literal of the original when there is no home directory.
//!
//! THE RPCs THAT ARE STILL PENDING
//! -------------------------------
//!
//! Each one of them waits for a part of the app that the port does not
//! have yet, and each one KEEPS the answer of the default body of the
//! trait ("not ported yet: the original does it at <file>:<line>"):
//!
//! * `GetCascadeNuxes` (`rpcs_nuxes.go:16`): the handler reads the
//!   metadata of the app, but the evidence does not name the key of the
//!   entry that it answers: there is no getter of the response in the
//!   calls of the handler, so the key would be a guess.
//! * `GetAvailableCascadePlugins` (`rpcs_cascade_plugins.go:16`): the
//!   same, the key of the metadata is not in the evidence.
//! * `GetCascadePluginById` (`rpcs_cascade_plugins.go:36`): the same.
//! * `GetUnleashData` (`rpcs_miscellaneous.go:525`): it needs the
//!   experiments of the app (`unleash.NewUnleashWrapper` and
//!   `unleash.GetExperimentConfig`), which the port does not have.
//! * `GetWorkspaceInfos` (`rpcs_workspace.go:223`): it needs the
//!   manager of the workspaces (`workspace_manager.GetWorkspaceInfos`).
//! * `GetRepoInfos` (`rpcs_workspace.go:184`): it needs the manager of
//!   the workspaces and the reader of the repositories of the original
//!   (`language_server.buildRepoInfo`, which asks the git of the app).
//! * `RemoveTrackedWorkspace` (`rpcs_workspace.go:90`): it needs the
//!   client of the language server
//!   (`lsp.LspClient.RemoveWorkspaceFolder`).

use std::path::PathBuf;

use crate::antigravity_rpc::contract::antigravity_localharness::{
    ReadDirRequest, ReadDirResponse, ReadFileRequest, ReadFileResponse,
};
use crate::antigravity_rpc::contract::exa_cortex_pb::{
    CreateDirectoryRequest, CreateDirectoryResponse, DeleteFileOrDirectoryRequest,
    DeleteFileOrDirectoryResponse, GetGrantedScopesRequest, GetGrantedScopesResponse,
    GetLocalUserInfoRequest, GetLocalUserInfoResponse, GetStandaloneDirRequest,
    GetStandaloneDirResponse, StatUriRequest, StatUriResponse, ValidateProjectRequest,
    ValidateProjectResponse, WatchDirectoryRequest, WatchDirectoryResponse, WriteFileRequest,
    WriteFileResponse,
};
use crate::antigravity_rpc::contract::google_cloud_aiplatform_master::{
    GetUserStatusRequest, GetUserStatusResponse,
};
use crate::antigravity_rpc::{LanguageServerService, PortError};

use super::engine::Engine;
use super::fs;
use super::language_server;

/// The message of the original when the home directory of the user is
/// not there (`rpcs_local_user_info.go:36`), verbatim.
const NO_HOME: &str = "failed to get home directory";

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
                message: language_server::auth_client_unavailable(&self.mode),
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
                message: language_server::auth_client_unavailable(&self.mode),
            }),
            Some(client) => client.get_granted_scopes(request),
        }
    }

    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_seat_management.go:81`):
    /// the handler reads the metadata of the app
    /// (`metadata_provider.GetMetadata`,
    /// `third_party/jetski/language_server/metadata_provider/metadata_provider.go:122`)
    /// and answers the status of the user.
    ///
    /// THE KEY OF THE METADATA: the evidence does not name it.  The
    /// getter of the original that the handler calls
    /// (`(*GetUserStatusResponse).GetUserStatus`) names the field of the
    /// response (`user_status`), so the key of the metadata is that name.
    ///
    /// The handler of the original wraps its failure with
    /// `wrapSeatManagementError` (`rpcs_seat_management.go:19`), whose
    /// message is NOT in the evidence of the ledger, so the port answers
    /// the field empty instead of inventing a message.
    fn get_user_status(
        &self,
        _request: GetUserStatusRequest,
    ) -> Result<GetUserStatusResponse, PortError> {
        Ok(GetUserStatusResponse {
            user_status: self.metadata.get_one("user_status"),
            // The handler of the original does not read the other field
            // of the response (there is no getter of `plan_info` in its
            // calls), so the port does not fill it.
            plan_info: None,
        })
    }

    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_local_user_info.go:36`):
    /// the handler asks for the home directory of the user
    /// (`local.HomeDir`, `third_party/jetski/fs/local/local.go:65`),
    /// fails with the literal of the original when it is not there, and
    /// answers the name of the user (`localUsername`,
    /// `rpcs_local_user_info.go:25`) and the URI of the home directory
    /// (`fs.Path.Uri`, `third_party/jetski/fs/fs/uri.go:140`).
    fn get_local_user_info(
        &self,
        _request: GetLocalUserInfoRequest,
    ) -> Result<GetLocalUserInfoResponse, PortError> {
        local_user_info(fs::home_dir(), language_server::local_username)
    }

    /// The body of the original is in the module `files` (the file RPCs
    /// of the engine): the single block of the service calls it.
    fn get_standalone_dir(
        &self,
        request: GetStandaloneDirRequest,
    ) -> Result<GetStandaloneDirResponse, PortError> {
        Engine::get_standalone_dir(self, request)
    }

    /// The body of the original is in the module `files` (the file RPCs
    /// of the engine): the single block of the service calls it.
    fn stat_uri(&self, request: StatUriRequest) -> Result<StatUriResponse, PortError> {
        Engine::stat_uri(self, request)
    }

    /// The body of the original is in the module `files` (the file RPCs
    /// of the engine): the single block of the service calls it.
    fn read_file(&self, request: ReadFileRequest) -> Result<ReadFileResponse, PortError> {
        Engine::read_file(self, request)
    }

    /// The body of the original is in the module `files` (the file RPCs
    /// of the engine): the single block of the service calls it.
    fn write_file(&self, request: WriteFileRequest) -> Result<WriteFileResponse, PortError> {
        Engine::write_file(self, request)
    }

    /// The body of the original is in the module `files` (the file RPCs
    /// of the engine): the single block of the service calls it.
    fn read_dir(&self, request: ReadDirRequest) -> Result<ReadDirResponse, PortError> {
        Engine::read_dir(self, request)
    }

    /// The body of the original is in the module `files` (the file RPCs
    /// of the engine): the single block of the service calls it.
    fn delete_file_or_directory(
        &self,
        request: DeleteFileOrDirectoryRequest,
    ) -> Result<DeleteFileOrDirectoryResponse, PortError> {
        Engine::delete_file_or_directory(self, request)
    }

    /// The body of the original is in the module `files` (the file RPCs
    /// of the engine): the single block of the service calls it.
    fn create_directory(
        &self,
        request: CreateDirectoryRequest,
    ) -> Result<CreateDirectoryResponse, PortError> {
        Engine::create_directory(self, request)
    }

    /// The body of the original is in the module `files` (the file RPCs
    /// of the engine): the single block of the service calls it.
    fn watch_directory(
        &self,
        request: WatchDirectoryRequest,
    ) -> Result<WatchDirectoryResponse, PortError> {
        Engine::watch_directory(self, request)
    }

    // >>> BEGIN GENERATED PORT BODIES (the parasite: the free LLMs) >>>
    fn add_tracked_workspace(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::AddTrackedWorkspaceRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::AddTrackedWorkspaceResponse,
        PortError,
    > {
        super::llm_bodies::add_tracked_workspace(self, request)
    }
    fn check_dev_tools_active_port(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortResponse,
        PortError,
    > {
        super::llm_bodies::check_dev_tools_active_port(self, request)
    }
    fn create_citc_workspace(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CreateCitcWorkspaceRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::CreateCitcWorkspaceResponse,
        PortError,
    > {
        super::llm_bodies::create_citc_workspace(self, request)
    }
    fn get_cascade_model_configs(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::GetCascadeModelConfigsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::GetCascadeModelConfigsResponse,
        PortError,
    > {
        super::llm_bodies::get_cascade_model_configs(self, request)
    }
    fn get_command_model_configs(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::GetCommandModelConfigsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::GetCommandModelConfigsResponse,
        PortError,
    > {
        super::llm_bodies::get_command_model_configs(self, request)
    }
    fn get_knowledge_items(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetKnowledgeItemsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetKnowledgeItemsResponse, PortError>
    {
        super::llm_bodies::get_knowledge_items(self, request)
    }
    fn get_mcp_server_templates(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::GetMcpServerTemplatesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::GetMcpServerTemplatesResponse,
        PortError,
    > {
        super::llm_bodies::get_mcp_server_templates(self, request)
    }
    fn get_sidecar_events(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarEventsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarEventsResponse, PortError>
    {
        super::llm_bodies::get_sidecar_events(self, request)
    }
    fn get_sidecar_logs(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarLogsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarLogsResponse, PortError>
    {
        super::llm_bodies::get_sidecar_logs(self, request)
    }
    fn get_sidecars(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarsResponse, PortError>
    {
        super::llm_bodies::get_sidecars(self, request)
    }
    fn get_status(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::GetStatusRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_api_server_pb::GetStatusResponse, PortError>
    {
        super::llm_bodies::get_status(self, request)
    }
    fn handle_streaming_command(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::HandleStreamingCommandRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::HandleStreamingCommandResponse,
        PortError,
    > {
        super::llm_bodies::handle_streaming_command(self, request)
    }
    fn list_sidecar_log_files(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ListSidecarLogFilesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::ListSidecarLogFilesResponse,
        PortError,
    > {
        super::llm_bodies::list_sidecar_log_files(self, request)
    }
    fn manage_sidecar(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ManageSidecarRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ManageSidecarResponse, PortError>
    {
        super::llm_bodies::manage_sidecar(self, request)
    }
    fn migrate_api_key(
        &self,
        request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::MigrateApiKeyRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::google_cloud_aiplatform_master::MigrateApiKeyResponse,
        PortError,
    > {
        super::llm_bodies::migrate_api_key(self, request)
    }
    fn record_event(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::RecordEventRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_api_server_pb::RecordEventResponse, PortError>
    {
        super::llm_bodies::record_event(self, request)
    }
    fn record_search_doc_open(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::RecordSearchDocOpenRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::RecordSearchDocOpenResponse,
        PortError,
    > {
        super::llm_bodies::record_search_doc_open(self, request)
    }
    fn record_search_results_view(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::RecordSearchResultsViewRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::RecordSearchResultsViewResponse,
        PortError,
    > {
        super::llm_bodies::record_search_results_view(self, request)
    }
    fn record_sidecar_event(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RecordSidecarEventRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::RecordSidecarEventResponse,
        PortError,
    > {
        super::llm_bodies::record_sidecar_event(self, request)
    }
    fn register_gdm_user(
        &self,
        request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::RegisterGdmUserRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::google_cloud_aiplatform_master::RegisterGdmUserResponse,
        PortError,
    > {
        super::llm_bodies::register_gdm_user(self, request)
    }
    fn remove_tracked_workspace(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RemoveTrackedWorkspaceRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::RemoveTrackedWorkspaceResponse,
        PortError,
    > {
        super::llm_bodies::remove_tracked_workspace(self, request)
    }
    fn resolve_sidecar_config(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ResolveSidecarConfigRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::ResolveSidecarConfigResponse,
        PortError,
    > {
        super::llm_bodies::resolve_sidecar_config(self, request)
    }
    fn resolve_workspace_url_preview(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ResolveWorkspaceUrlPreviewRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::ResolveWorkspaceUrlPreviewResponse,
        PortError,
    > {
        super::llm_bodies::resolve_workspace_url_preview(self, request)
    }
    fn subscribe_to_sidecars(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SubscribeToSidecarsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SubscribeToSidecarsResponse,
        PortError,
    > {
        super::llm_bodies::subscribe_to_sidecars(self, request)
    }
    fn upload_to_drive(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::UploadToDriveRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::UploadToDriveResponse, PortError>
    {
        super::llm_bodies::upload_to_drive(self, request)
    }
    fn well_supported_languages(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::WellSupportedLanguagesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::WellSupportedLanguagesResponse,
        PortError,
    > {
        super::llm_bodies::well_supported_languages(self, request)
    }
    // <<< END GENERATED PORT BODIES <<<
}

/// The answer of the original (`rpcs_local_user_info.go:36`).
///
/// The name of the user is asked for ONLY when the home directory is
/// there: the order of the calls of the original is `local.HomeDir`,
/// then `localUsername`, then `fs.Path.Uri`.
fn local_user_info<F>(
    home: Result<PathBuf, String>,
    username: F,
) -> Result<GetLocalUserInfoResponse, PortError>
where
    F: FnOnce() -> String,
{
    let home = match home {
        Ok(home) => home,
        // MEASURED: the literal of the original, verbatim.
        Err(_) => {
            return Err(PortError {
                message: NO_HOME.to_string(),
            })
        }
    };
    Ok(GetLocalUserInfoResponse {
        username: Some(serde_json::Value::String(username())),
        home_dir_uri: Some(serde_json::Value::String(fs::uri_from_local_path(&home))),
        // The evidence does not show what fills the type of the machine:
        // the handler of the original calls no function for it, so the
        // port leaves it empty instead of inventing a value.
        machine_type: None,
    })
}

#[cfg(test)]
mod tests {
    use super::Engine;
    use super::{local_user_info, NO_HOME};
    use crate::antigravity_rpc::LanguageServerService;
    use std::path::PathBuf;

    #[test]
    fn the_user_status_is_the_entry_of_the_metadata_that_the_handler_read() {
        let engine = Engine::new();
        engine
            .metadata
            .set("user_status", serde_json::json!({"tier": "pro"}));
        let response = LanguageServerService::get_user_status(&engine, Default::default())
            .expect("the metadata has the status of the user");
        assert_eq!(
            response.user_status,
            Some(serde_json::json!({"tier": "pro"}))
        );
    }

    #[test]
    fn the_user_status_is_empty_when_the_metadata_does_not_have_it() {
        let engine = Engine::new();
        let response = LanguageServerService::get_user_status(&engine, Default::default())
            .expect("the original answers the response with the field empty");
        assert_eq!(response.user_status, None);
        assert_eq!(response.plan_info, None);
    }

    #[test]
    fn the_local_user_info_answers_the_name_and_the_home_of_the_user() {
        let response = local_user_info(Ok(PathBuf::from("/home/user")), || "user".to_string())
            .expect("there is a home directory");
        assert_eq!(response.username, Some(serde_json::json!("user")));
        assert_eq!(
            response.home_dir_uri,
            Some(serde_json::json!("file:///home/user"))
        );
    }

    #[test]
    fn the_local_user_info_fails_with_the_literal_of_the_original() {
        let error = local_user_info(Err("$HOME is not defined".to_string()), || {
            "user".to_string()
        })
        .expect_err("there is no home directory");
        assert_eq!(error.message, NO_HOME);
    }

    #[test]
    fn the_local_user_info_of_the_engine_answers_the_home_of_the_machine() {
        let engine = Engine::new();
        let answer = LanguageServerService::get_local_user_info(&engine, Default::default());
        match super::super::fs::home_dir() {
            Ok(home) => {
                let response = answer.expect("there is a home directory");
                assert_eq!(
                    response.home_dir_uri,
                    Some(serde_json::Value::String(
                        super::super::fs::uri_from_local_path(&home)
                    ))
                );
            }
            Err(_) => {
                let error = answer.expect_err("there is no home directory");
                assert_eq!(error.message, NO_HOME);
            }
        }
    }

    #[test]
    fn the_name_of_the_user_is_the_environment_or_the_identifier() {
        let username = super::super::language_server::local_username();
        assert!(!username.is_empty(), "the original always has a name");
    }

    #[test]
    fn the_rpc_that_waits_for_the_key_of_the_metadata_answers_the_pending_message() {
        let engine = Engine::new();
        let error = LanguageServerService::get_cascade_nuxes(&engine, Default::default())
            .expect_err("the key of the metadata is not in the evidence");
        assert_eq!(
            error.message,
            "not ported yet: the original does it at third_party/jetski/language_server/rpcs_nuxes.go:16"
        );
    }

    #[test]
    fn the_rpc_that_waits_for_the_experiments_of_the_app_answers_the_pending_message() {
        let engine = Engine::new();
        let error = LanguageServerService::get_unleash_data(&engine, Default::default())
            .expect_err("the unleash package of the original is not ported yet");
        assert_eq!(
            error.message,
            "not ported yet: the original does it at third_party/jetski/language_server/rpcs_miscellaneous.go:525"
        );
    }
}
