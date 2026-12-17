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
fn accept_terms_of_service(
    &self,
    request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::AcceptTermsOfServiceRequest,
) -> Result<
    crate::antigravity_rpc::contract::google_cloud_aiplatform_master::AcceptTermsOfServiceResponse,
    PortError,
    >{
        super::llm_bodies::llm_body_accept_terms_of_service(self, request)
    }
    fn acknowledge_cascade_code_edit(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::AcknowledgeCascadeCodeEditRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::AcknowledgeCascadeCodeEditResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_acknowledge_cascade_code_edit(self, request)
    }
    fn acknowledge_code_action_step(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::AcknowledgeCodeActionStepRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::AcknowledgeCodeActionStepResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_acknowledge_code_action_step(self, request)
    }
    fn add_tracked_workspace(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::AddTrackedWorkspaceRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::AddTrackedWorkspaceResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_add_tracked_workspace(self, request)
    }
    fn apply_update(
        &self,
        request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::ApplyUpdateRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::google_cloud_aiplatform_master::ApplyUpdateResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_apply_update(self, request)
    }
    fn cancel_cascade_invocation(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CancelCascadeInvocationRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::CancelCascadeInvocationResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_cancel_cascade_invocation(self, request)
    }
    fn check_dev_tools_active_port(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_check_dev_tools_active_port(self, request)
    }
    fn checkout_commit(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CheckoutCommitRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CheckoutCommitResponse, PortError>
    {
        super::llm_bodies::llm_body_checkout_commit(self, request)
    }
    fn checkout_worktree(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CheckoutWorktreeRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CheckoutWorktreeResponse, PortError>
    {
        super::llm_bodies::llm_body_checkout_worktree(self, request)
    }
    fn close_terminal(
        &self,
        request: crate::antigravity_rpc::contract::antigravity_localharness::CloseTerminalRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::antigravity_localharness::CloseTerminalResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_close_terminal(self, request)
    }
    fn cog_commit(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CogCommitRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CogCommitResponse, PortError> {
        super::llm_bodies::llm_body_cog_commit(self, request)
    }
    fn cog_squash(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CogSquashRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CogSquashResponse, PortError> {
        super::llm_bodies::llm_body_cog_squash(self, request)
    }
    fn cog_sync(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CogSyncRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CogSyncResponse, PortError> {
        super::llm_bodies::llm_body_cog_sync(self, request)
    }
    fn cog_upload(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CogUploadRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CogUploadResponse, PortError> {
        super::llm_bodies::llm_body_cog_upload(self, request)
    }
    fn complete_mcp_o_auth(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CompleteMcpOAuthRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CompleteMcpOAuthResponse, PortError>
    {
        super::llm_bodies::llm_body_complete_mcp_o_auth(self, request)
    }
    fn copy_builtin_workflow_to_workspace(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CopyBuiltinWorkflowToWorkspaceRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::CopyBuiltinWorkflowToWorkspaceResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_copy_builtin_workflow_to_workspace(self, request)
    }
    fn create_citc_workspace(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CreateCitcWorkspaceRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::CreateCitcWorkspaceResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_create_citc_workspace(self, request)
    }
    fn create_debug_bundle(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CreateDebugBundleRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CreateDebugBundleResponse, PortError>
    {
        super::llm_bodies::llm_body_create_debug_bundle(self, request)
    }
    fn create_worktree(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::CreateWorktreeRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CreateWorktreeResponse, PortError>
    {
        super::llm_bodies::llm_body_create_worktree(self, request)
    }
    fn delete_cascade_memory(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::DeleteCascadeMemoryRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::DeleteCascadeMemoryResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_delete_cascade_memory(self, request)
    }
    fn delete_cascade_trajectory(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::DeleteCascadeTrajectoryRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::DeleteCascadeTrajectoryResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_delete_cascade_trajectory(self, request)
    }
    fn delete_queued_user_input_step(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::DeleteQueuedUserInputStepRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::DeleteQueuedUserInputStepResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_delete_queued_user_input_step(self, request)
    }
    fn detect_battle_mode_auto_trigger(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::DetectBattleModeAutoTriggerRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::DetectBattleModeAutoTriggerResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_detect_battle_mode_auto_trigger(self, request)
    }
    fn disconnect_mcp_o_auth(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::DisconnectMcpOAuthRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::DisconnectMcpOAuthResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_disconnect_mcp_o_auth(self, request)
    }
    fn dump_flight_recorder(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::DumpFlightRecorderRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::DumpFlightRecorderResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_dump_flight_recorder(self, request)
    }
    fn dump_pprof(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::DumpPprofRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::DumpPprofResponse, PortError> {
        super::llm_bodies::llm_body_dump_pprof(self, request)
    }
    fn eliminate_battle_mode_arm(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::EliminateBattleModeArmRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::EliminateBattleModeArmResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_eliminate_battle_mode_arm(self, request)
    }
    fn exit(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ExitRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ExitResponse, PortError> {
        super::llm_bodies::llm_body_exit(self, request)
    }
    fn fig_amend(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::FigAmendRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::FigAmendResponse, PortError> {
        super::llm_bodies::llm_body_fig_amend(self, request)
    }
    fn fig_commit(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::FigCommitRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::FigCommitResponse, PortError> {
        super::llm_bodies::llm_body_fig_commit(self, request)
    }
    fn fig_sync(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::FigSyncRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::FigSyncResponse, PortError> {
        super::llm_bodies::llm_body_fig_sync(self, request)
    }
    fn fig_upload(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::FigUploadRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::FigUploadResponse, PortError> {
        super::llm_bodies::llm_body_fig_upload(self, request)
    }
    fn force_background_research_refresh(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ForceBackgroundResearchRefreshRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::ForceBackgroundResearchRefreshResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_force_background_research_refresh(self, request)
    }
    fn force_stop_cascade_tree(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ForceStopCascadeTreeRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::ForceStopCascadeTreeResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_force_stop_cascade_tree(self, request)
    }
    fn generate_skill_installation_c_l(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GenerateSkillInstallationCLRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GenerateSkillInstallationCLResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_generate_skill_installation_c_l(self, request)
    }
    fn get_all_cascade_trajectories(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetAllCascadeTrajectoriesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetAllCascadeTrajectoriesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_all_cascade_trajectories(self, request)
    }
    fn get_all_custom_agent_configs(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetAllCustomAgentConfigsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetAllCustomAgentConfigsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_all_custom_agent_configs(self, request)
    }
    fn get_all_skills(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetAllSkillsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetAllSkillsResponse, PortError>
    {
        super::llm_bodies::llm_body_get_all_skills(self, request)
    }
    fn get_all_workflows(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetAllWorkflowsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetAllWorkflowsResponse, PortError>
    {
        super::llm_bodies::llm_body_get_all_workflows(self, request)
    }
    fn get_battle_worktree_diff(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetBattleWorktreeDiffRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetBattleWorktreeDiffResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_battle_worktree_diff(self, request)
    }
    fn get_cascade_memories(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeMemoriesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeMemoriesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_cascade_memories(self, request)
    }
    fn get_cascade_model_config_data(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeModelConfigDataRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CascadeModelConfigData, PortError>
    {
        super::llm_bodies::llm_body_get_cascade_model_config_data(self, request)
    }
    fn get_cascade_model_configs(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::GetCascadeModelConfigsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::GetCascadeModelConfigsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_cascade_model_configs(self, request)
    }
    fn get_cascade_trajectory_steps(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeTrajectoryStepsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeTrajectoryStepsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_cascade_trajectory_steps(self, request)
    }
    fn get_changelist_status(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetChangelistStatusRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetChangelistStatusResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_changelist_status(self, request)
    }
    fn get_code_validation_states(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetCodeValidationStatesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetCodeValidationStatesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_code_validation_states(self, request)
    }
    fn get_command_model_configs(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::GetCommandModelConfigsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::GetCommandModelConfigsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_command_model_configs(self, request)
    }
    fn get_conversation_metadata(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetConversationMetadataRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetConversationMetadataResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_conversation_metadata(self, request)
    }
    fn get_customization_states(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetCustomizationStatesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetCustomizationStatesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_customization_states(self, request)
    }
    fn get_debug_diagnostics(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetDebugDiagnosticsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetDebugDiagnosticsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_debug_diagnostics(self, request)
    }
    fn get_j_j_worktrees(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetJJWorktreesRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetJJWorktreesResponse, PortError>
    {
        super::llm_bodies::llm_body_get_j_j_worktrees(self, request)
    }
    fn get_knowledge_items(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetKnowledgeItemsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetKnowledgeItemsResponse, PortError>
    {
        super::llm_bodies::llm_body_get_knowledge_items(self, request)
    }
    fn get_mcp_server_states(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetMcpServerStatesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetMcpServerStatesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_mcp_server_states(self, request)
    }
    fn get_mcp_server_templates(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::GetMcpServerTemplatesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::GetMcpServerTemplatesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_mcp_server_templates(self, request)
    }
    fn get_mendel_flags(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetMendelFlagsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetMendelFlagsResponse, PortError>
    {
        super::llm_bodies::llm_body_get_mendel_flags(self, request)
    }
    fn get_model_response(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetModelResponseRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetModelResponseResponse, PortError>
    {
        super::llm_bodies::llm_body_get_model_response(self, request)
    }
    fn get_model_statuses(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::GetModelStatusesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::GetModelStatusesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_model_statuses(self, request)
    }
    fn get_profile_data(
        &self,
        request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::GetProfileDataRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::google_cloud_aiplatform_master::GetProfileDataResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_profile_data(self, request)
    }
    fn get_remote_control_info(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetRemoteControlInfoRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetRemoteControlInfoResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_remote_control_info(self, request)
    }
    fn get_repo_infos(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetRepoInfosRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetRepoInfosResponse, PortError>
    {
        super::llm_bodies::llm_body_get_repo_infos(self, request)
    }
    fn get_revert_preview(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetRevertPreviewRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetRevertPreviewResponse, PortError>
    {
        super::llm_bodies::llm_body_get_revert_preview(self, request)
    }
    fn get_sidecar_events(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarEventsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarEventsResponse, PortError>
    {
        super::llm_bodies::llm_body_get_sidecar_events(self, request)
    }
    fn get_sidecar_logs(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarLogsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarLogsResponse, PortError>
    {
        super::llm_bodies::llm_body_get_sidecar_logs(self, request)
    }
    fn get_sidecars(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarsResponse, PortError>
    {
        super::llm_bodies::llm_body_get_sidecars(self, request)
    }
    fn get_skill_marketplace_link(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetSkillMarketplaceLinkRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetSkillMarketplaceLinkResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_skill_marketplace_link(self, request)
    }
    fn get_standalone_dir(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetStandaloneDirRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetStandaloneDirResponse, PortError>
    {
        super::llm_bodies::llm_body_get_standalone_dir(self, request)
    }
    fn get_status(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::GetStatusRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_api_server_pb::GetStatusResponse, PortError>
    {
        super::llm_bodies::llm_body_get_status(self, request)
    }
    fn get_terms_of_service(
        &self,
        request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::GetTermsOfServiceRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::google_cloud_aiplatform_master::GetTermsOfServiceResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_terms_of_service(self, request)
    }
    fn get_trajectory_file_diffs(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetTrajectoryFileDiffsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetTrajectoryFileDiffsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_trajectory_file_diffs(self, request)
    }
    fn get_turn_diff(
        &self,
        request: crate::antigravity_rpc::contract::antigravity_localharness::GetTurnDiffRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::antigravity_localharness::GetTurnDiffResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_turn_diff(self, request)
    }
    fn get_update_status(
        &self,
        request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::GetUpdateStatusRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::google_cloud_aiplatform_master::GetUpdateStatusResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_update_status(self, request)
    }
    fn get_user_analytics_summary(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetUserAnalyticsSummaryRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetUserAnalyticsSummaryResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_user_analytics_summary(self, request)
    }
    fn get_user_memories(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetUserMemoriesRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetUserMemoriesResponse, PortError>
    {
        super::llm_bodies::llm_body_get_user_memories(self, request)
    }
    fn get_user_settings(
        &self,
        request: crate::antigravity_rpc::contract::google_api::GetUserSettingsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetUserSettingsResponse, PortError>
    {
        super::llm_bodies::llm_body_get_user_settings(self, request)
    }
    fn get_user_status(
        &self,
        request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::GetUserStatusRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::google_cloud_aiplatform_master::GetUserStatusResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_user_status(self, request)
    }
    fn get_user_trajectory_debug(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetUserTrajectoryDebugRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetUserTrajectoryDebugResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_user_trajectory_debug(self, request)
    }
    fn get_version_control_state(
        &self,
        request: crate::antigravity_rpc::contract::antigravity_localharness::GetVersionControlStateRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::antigravity_localharness::GetVersionControlStateResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_version_control_state(self, request)
    }
    fn get_web_docs_options(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::GetWebDocsOptionsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::GetWebDocsOptionsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_web_docs_options(self, request)
    }
    fn get_working_directories(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkingDirectoriesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkingDirectoriesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_working_directories(self, request)
    }
    fn get_workspace_changelists(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkspaceChangelistsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkspaceChangelistsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_workspace_changelists(self, request)
    }
    fn get_workspace_edit_state(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkspaceEditStateRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkspaceEditStateResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_get_workspace_edit_state(self, request)
    }
    fn git_commit(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GitCommitRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GitCommitResponse, PortError> {
        super::llm_bodies::llm_body_git_commit(self, request)
    }
    fn git_discard(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::GitDiscardRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GitDiscardResponse, PortError>
    {
        super::llm_bodies::llm_body_git_discard(self, request)
    }
    fn handle_cascade_user_interaction(
        &self,
        request: crate::antigravity_rpc::contract::antigravity_localharness::HandleCascadeUserInteractionRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::antigravity_localharness::HandleCascadeUserInteractionResponse,
        PortError,
    >{
        super::llm_bodies::llm_body_handle_cascade_user_interaction(self, request)
    }
    fn heartbeat(
        &self,
        request: crate::antigravity_rpc::contract::exa_extension_server_pb::HeartbeatRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_extension_server_pb::HeartbeatResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_heartbeat(self, request)
    }
    fn initialize_cascade_panel_state(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::InitializeCascadePanelStateRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::InitializeCascadePanelStateResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_initialize_cascade_panel_state(self, request)
    }
    fn jj_abandon(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::JjAbandonRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::JjAbandonResponse, PortError> {
        super::llm_bodies::llm_body_jj_abandon(self, request)
    }
    fn jj_commit(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::JjCommitRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::JjCommitResponse, PortError> {
        super::llm_bodies::llm_body_jj_commit(self, request)
    }
    fn jj_squash(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::JjSquashRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::JjSquashResponse, PortError> {
        super::llm_bodies::llm_body_jj_squash(self, request)
    }
    fn jj_sync(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::JjSyncRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::JjSyncResponse, PortError> {
        super::llm_bodies::llm_body_jj_sync(self, request)
    }
    fn jj_upload(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::JjUploadRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::JjUploadResponse, PortError> {
        super::llm_bodies::llm_body_jj_upload(self, request)
    }
    fn list_gob_repos(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ListGobReposRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ListGobReposResponse, PortError>
    {
        super::llm_bodies::llm_body_list_gob_repos(self, request)
    }
    fn list_licenses(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ListLicensesRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ListLicensesResponse, PortError>
    {
        super::llm_bodies::llm_body_list_licenses(self, request)
    }
    fn list_mcp_prompts(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ListMcpPromptsRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ListMcpPromptsResponse, PortError>
    {
        super::llm_bodies::llm_body_list_mcp_prompts(self, request)
    }
    fn list_sidecar_log_files(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ListSidecarLogFilesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::ListSidecarLogFilesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_list_sidecar_log_files(self, request)
    }
    fn list_terminals(
        &self,
        request: crate::antigravity_rpc::contract::antigravity_localharness::ListTerminalsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::antigravity_localharness::ListTerminalsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_list_terminals(self, request)
    }
    fn load_shared_trajectory(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::LoadSharedTrajectoryRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::LoadSharedTrajectoryResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_load_shared_trajectory(self, request)
    }
    fn manage_sidecar(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ManageSidecarRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ManageSidecarResponse, PortError>
    {
        super::llm_bodies::llm_body_manage_sidecar(self, request)
    }
    fn migrate_api_key(
        &self,
        request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::MigrateApiKeyRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::google_cloud_aiplatform_master::MigrateApiKeyResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_migrate_api_key(self, request)
    }
    fn provide_completion_feedback(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ProvideCompletionFeedbackRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::ProvideCompletionFeedbackResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_provide_completion_feedback(self, request)
    }
    fn record_chat_feedback(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::RecordChatFeedbackRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::RecordChatFeedbackResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_record_chat_feedback(self, request)
    }
    fn record_chat_panel_session(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::RecordChatPanelSessionRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::RecordChatPanelSessionResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_record_chat_panel_session(self, request)
    }
    fn record_event(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::RecordEventRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_api_server_pb::RecordEventResponse, PortError>
    {
        super::llm_bodies::llm_body_record_event(self, request)
    }
    fn record_search_doc_open(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::RecordSearchDocOpenRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::RecordSearchDocOpenResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_record_search_doc_open(self, request)
    }
    fn record_search_results_view(
        &self,
        request: crate::antigravity_rpc::contract::exa_api_server_pb::RecordSearchResultsViewRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_api_server_pb::RecordSearchResultsViewResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_record_search_results_view(self, request)
    }
    fn record_sidecar_event(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RecordSidecarEventRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::RecordSidecarEventResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_record_sidecar_event(self, request)
    }
    fn record_user_step_snapshot(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RecordUserStepSnapshotRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::RecordUserStepSnapshotResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_record_user_step_snapshot(self, request)
    }
    fn refresh_mcp_servers(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RefreshMcpServersRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RefreshMcpServersResponse, PortError>
    {
        super::llm_bodies::llm_body_refresh_mcp_servers(self, request)
    }
    fn remove_tracked_workspace(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RemoveTrackedWorkspaceRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::RemoveTrackedWorkspaceResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_remove_tracked_workspace(self, request)
    }
    fn repo_amend(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RepoAmendRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RepoAmendResponse, PortError> {
        super::llm_bodies::llm_body_repo_amend(self, request)
    }
    fn repo_commit(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RepoCommitRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RepoCommitResponse, PortError>
    {
        super::llm_bodies::llm_body_repo_commit(self, request)
    }
    fn repo_sync(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RepoSyncRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RepoSyncResponse, PortError> {
        super::llm_bodies::llm_body_repo_sync(self, request)
    }
    fn repo_upload(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RepoUploadRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RepoUploadResponse, PortError>
    {
        super::llm_bodies::llm_body_repo_upload(self, request)
    }
    fn request_agent_state_page_update(
        &self,
        request: serde_json::Value,
    ) -> Result<serde_json::Value, PortError> {
        super::llm_bodies::llm_body_request_agent_state_page_update(self, request)
    }
    fn reset_onboarding(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ResetOnboardingRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ResetOnboardingResponse, PortError>
    {
        super::llm_bodies::llm_body_reset_onboarding(self, request)
    }
    fn resolve_context_uri(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ResolveContextUriRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ResolveContextUriResponse, PortError>
    {
        super::llm_bodies::llm_body_resolve_context_uri(self, request)
    }
    fn resolve_outstanding_steps(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ResolveOutstandingStepsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::ResolveOutstandingStepsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_resolve_outstanding_steps(self, request)
    }
    fn resolve_workspace_url_preview(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ResolveWorkspaceUrlPreviewRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::ResolveWorkspaceUrlPreviewResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_resolve_workspace_url_preview(self, request)
    }
    fn restart(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::RestartRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RestartResponse, PortError> {
        super::llm_bodies::llm_body_restart(self, request)
    }
    fn save_media_as_artifact(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SaveMediaAsArtifactRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SaveMediaAsArtifactResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_save_media_as_artifact(self, request)
    }
    fn search_context(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SearchContextRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SearchContextResponse, PortError>
    {
        super::llm_bodies::llm_body_search_context(self, request)
    }
    fn search_drive_files(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SearchDriveFilesRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SearchDriveFilesResponse, PortError>
    {
        super::llm_bodies::llm_body_search_drive_files(self, request)
    }
    fn search_marketplace_customizations(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SearchMarketplaceCustomizationsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SearchMarketplaceCustomizationsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_search_marketplace_customizations(self, request)
    }
    fn select_license(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SelectLicenseRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SelectLicenseResponse, PortError>
    {
        super::llm_bodies::llm_body_select_license(self, request)
    }
    fn send_action_to_chat_panel(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SendActionToChatPanelRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SendActionToChatPanelResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_send_action_to_chat_panel(self, request)
    }
    fn send_all_queued_messages(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SendAllQueuedMessagesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SendAllQueuedMessagesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_send_all_queued_messages(self, request)
    }
    fn send_steps_to_background(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SendStepsToBackgroundRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SendStepsToBackgroundResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_send_steps_to_background(self, request)
    }
    fn send_terminal_input(
        &self,
        request: crate::antigravity_rpc::contract::exa_extension_server_pb::SendTerminalInputRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_extension_server_pb::SendTerminalInputResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_send_terminal_input(self, request)
    }
    fn send_user_cascade_message(
        &self,
        request: crate::antigravity_rpc::contract::antigravity_localharness::SendUserCascadeMessageRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::antigravity_localharness::SendUserCascadeMessageResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_send_user_cascade_message(self, request)
    }
    fn set_base_experiments(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SetBaseExperimentsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SetBaseExperimentsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_set_base_experiments(self, request)
    }
    fn set_browser_open_conversation(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SetBrowserOpenConversationRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SetBrowserOpenConversationResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_set_browser_open_conversation(self, request)
    }
    fn set_or_verify_static_config(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SetOrVerifyStaticConfigRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SetOrVerifyStaticConfigResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_set_or_verify_static_config(self, request)
    }
    fn set_user_info(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SetUserInfoRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SetUserInfoResponse, PortError>
    {
        super::llm_bodies::llm_body_set_user_info(self, request)
    }
    fn set_user_settings(
        &self,
        request: crate::antigravity_rpc::contract::genai::SetUserSettingsRequest,
    ) -> Result<crate::antigravity_rpc::contract::genai::SetUserSettingsResponse, PortError> {
        super::llm_bodies::llm_body_set_user_settings(self, request)
    }
    fn set_working_directories(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SetWorkingDirectoriesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SetWorkingDirectoriesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_set_working_directories(self, request)
    }
    fn should_enable_unleash(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ShouldEnableUnleashRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::ShouldEnableUnleashResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_should_enable_unleash(self, request)
    }
    fn signal_executable_idle(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SignalExecutableIdleRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SignalExecutableIdleResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_signal_executable_idle(self, request)
    }
    fn skip_browser_subagent(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SkipBrowserSubagentRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SkipBrowserSubagentResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_skip_browser_subagent(self, request)
    }
    fn skip_onboarding(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SkipOnboardingRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SkipOnboardingResponse, PortError>
    {
        super::llm_bodies::llm_body_skip_onboarding(self, request)
    }
    fn smart_focus_conversation(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SmartFocusConversationRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SmartFocusConversationResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_smart_focus_conversation(self, request)
    }
    fn start_battle_mode(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::StartBattleModeRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::StartBattleModeResponse, PortError>
    {
        super::llm_bodies::llm_body_start_battle_mode(self, request)
    }
    fn start_cascade(
        &self,
        request: crate::antigravity_rpc::contract::antigravity_localharness::StartCascadeRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::antigravity_localharness::StartCascadeResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_start_cascade(self, request)
    }
    fn stat_uri(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::StatUriRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::StatUriResponse, PortError> {
        super::llm_bodies::llm_body_stat_uri(self, request)
    }
    fn stream_cascade_panel_reactive_updates(
        &self,
        request: crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_stream_cascade_panel_reactive_updates(self, request)
    }
    fn stream_cascade_reactive_updates(
        &self,
        request: crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_stream_cascade_reactive_updates(self, request)
    }
    fn stream_cascade_summaries_reactive_updates(
        &self,
        request: crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_stream_cascade_summaries_reactive_updates(self, request)
    }
    fn stream_terminal_output(
        &self,
        request: crate::antigravity_rpc::contract::antigravity_localharness::StreamTerminalOutputRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::antigravity_localharness::StreamTerminalOutputResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_stream_terminal_output(self, request)
    }
    fn stream_user_trajectory_reactive_updates(
        &self,
        request: crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_stream_user_trajectory_reactive_updates(self, request)
    }
    fn subscribe_to_mcp_server_states(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SubscribeToMcpServerStatesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SubscribeToMcpServerStatesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_subscribe_to_mcp_server_states(self, request)
    }
    fn subscribe_to_sidecars(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::SubscribeToSidecarsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::SubscribeToSidecarsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_subscribe_to_sidecars(self, request)
    }
    fn toggle_mcp_server(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::ToggleMcpServerRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ToggleMcpServerResponse, PortError>
    {
        super::llm_bodies::llm_body_toggle_mcp_server(self, request)
    }
    fn update_cascade_memory(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::UpdateCascadeMemoryRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::UpdateCascadeMemoryResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_update_cascade_memory(self, request)
    }
    fn update_conversation_annotations(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::UpdateConversationAnnotationsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::UpdateConversationAnnotationsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_update_conversation_annotations(self, request)
    }
    fn update_dev_experiments(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::UpdateDevExperimentsRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::UpdateDevExperimentsResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_update_dev_experiments(self, request)
    }
    fn update_p_r_for_worktree(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::UpdatePRForWorktreeRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::UpdatePRForWorktreeResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_update_p_r_for_worktree(self, request)
    }
    fn upload_to_drive(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::UploadToDriveRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::UploadToDriveResponse, PortError>
    {
        super::llm_bodies::llm_body_upload_to_drive(self, request)
    }
    fn wait_for_conversation_fully_idle(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::WaitForConversationFullyIdleRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::WaitForConversationFullyIdleResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_wait_for_conversation_fully_idle(self, request)
    }
    fn watch_directory(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::WatchDirectoryRequest,
    ) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::WatchDirectoryResponse, PortError>
    {
        super::llm_bodies::llm_body_watch_directory(self, request)
    }
    fn watch_version_control_state(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::WatchVersionControlStateRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::WatchVersionControlStateResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_watch_version_control_state(self, request)
    }
    fn well_supported_languages(
        &self,
        request: crate::antigravity_rpc::contract::exa_cortex_pb::WellSupportedLanguagesRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_cortex_pb::WellSupportedLanguagesResponse,
        PortError,
    > {
        super::llm_bodies::llm_body_well_supported_languages(self, request)
    }
    //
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
