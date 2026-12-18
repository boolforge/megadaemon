/// The RPC `AcceptTermsOfService` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_accept_terms_of_service(
    engine: &Engine,
    request: AcceptTermsOfServiceRequest,
) -> Result<AcceptTermsOfServiceResponse, PortError> {
    Err(PortError {
        message: "AcceptTermsOfService is deprecated and no longer supported".to_string(),
    })
}

/// The RPC `AcknowledgeCascadeCodeEdit` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_acknowledge_cascade_code_edit(
    engine: &Engine,
    request: AcknowledgeCascadeCodeEditRequest,
) -> Result<AcknowledgeCascadeCodeEditResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::AcknowledgeCascadeCodeEditResponse {})
}

/// The RPC `AcknowledgeCodeActionStep` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_acknowledge_code_action_step(
    engine: &Engine,
    request: AcknowledgeCodeActionStepRequest,
) -> Result<AcknowledgeCodeActionStepResponse, PortError> {
    Ok(AcknowledgeCodeActionStepResponse {})
}

/// The RPC `AddTrackedWorkspace` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_add_tracked_workspace(
    engine: &Engine,
    request: AddTrackedWorkspaceRequest,
) -> Result<AddTrackedWorkspaceResponse, PortError> {
    let _ = request;
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::AddTrackedWorkspaceResponse {})
}

/// The RPC `ApplyUpdate` of the original (hostBridgeService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_apply_update(
    engine: &Engine,
    request: ApplyUpdateRequest,
) -> Result<ApplyUpdateResponse, PortError> {
    Err(PortError {
        message: format!("ApplyUpdate: the host rejected the request: @"),
    })
}

/// The RPC `CancelCascadeInvocation` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_cancel_cascade_invocation(
    engine: &Engine,
    request: CancelCascadeInvocationRequest,
) -> Result<CancelCascadeInvocationResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::CancelCascadeInvocationResponse {})
}

/// The RPC `CheckDevToolsActivePort` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_check_dev_tools_active_port(
    engine: &Engine,
    request: CheckDevToolsActivePortRequest,
) -> Result<CheckDevToolsActivePortResponse, PortError> {
    let home = match std::env::var("HOME") {
        Ok(h) => h,
        Err(_) => {
            return Err(PortError {
                message: "failed to get user home directory".to_string(),
            })
        }
    };
    let p1 = std::path::Path::new(&home)
        .join(".config")
        .join("google-chrome")
        .join("DevToolsActivePort");
    let p2 = std::path::Path::new(&home)
        .join(".config")
        .join("chromium")
        .join("DevToolsActivePort");
    for path in [p1, p2] {
        if let Ok(content) = std::fs::read_to_string(&path) {
            let first_line = content.lines().next().unwrap_or("").trim().to_string();
            if !first_line.is_empty() {
                return Ok(crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortResponse {
                        exists: Some(first_line),
                    });
            }
        }
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortResponse {
            exists: None,
        },
    )
}

/// The RPC `CheckoutCommit` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_checkout_commit(
    engine: &Engine,
    request: CheckoutCommitRequest,
) -> Result<CheckoutCommitResponse, PortError> {
    let commit_id = request
        .commit_id
        .as_ref()
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if commit_id.is_empty() {
        return Err(PortError {
            message: "commit_id is required".to_string(),
        });
    }
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::CheckoutCommitResponse {})
}

/// The RPC `CheckoutWorktree` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_checkout_worktree(
    engine: &Engine,
    request: CheckoutWorktreeRequest,
) -> Result<CheckoutWorktreeResponse, PortError> {
    let worktree_uri = match request.worktree_dir_uri {
        Some(ref v) => match v.as_str() {
            Some(s) => s,
            None => {
                return Err(PortError {
                    message: format!("failed to parse worktree dir uri: {}", v),
                })
            }
        },
        None => {
            return Err(PortError {
                message: format!(
                    "failed to parse worktree dir uri: {}",
                    serde_json::Value::Null
                ),
            })
        }
    };
    Ok(CheckoutWorktreeResponse {
        success: None,
        error_message: None,
        summary: None,
        diff_patch: None,
    })
}

/// The RPC `CloseTerminal` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_close_terminal(
    engine: &Engine,
    request: CloseTerminalRequest,
) -> Result<CloseTerminalResponse, PortError> {
    Ok(CloseTerminalResponse {})
}

/// The RPC `CogCommit` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_cog_commit(
    engine: &Engine,
    request: CogCommitRequest,
) -> Result<CogCommitResponse, PortError> {
    Err(PortError {
        message: "Cog is not supported on this platform".to_string(),
    })
}

/// The RPC `CogSquash` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_cog_squash(
    engine: &Engine,
    request: CogSquashRequest,
) -> Result<CogSquashResponse, PortError> {
    Err(PortError {
        message: "Cog is not supported on this platform".to_string(),
    })
}

/// The RPC `CogSync` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_cog_sync(
    engine: &Engine,
    request: CogSyncRequest,
) -> Result<CogSyncResponse, PortError> {
    Err(PortError {
        message: "Cog is not supported on this platform".to_string(),
    })
}

/// The RPC `CogUpload` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_cog_upload(
    engine: &Engine,
    request: CogUploadRequest,
) -> Result<CogUploadResponse, PortError> {
    Err(PortError {
        message: "Cog is not supported on this platform".to_string(),
    })
}

/// The RPC `CompleteMcpOAuth` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_complete_mcp_o_auth(
    engine: &Engine,
    request: CompleteMcpOAuthRequest,
) -> Result<CompleteMcpOAuthResponse, PortError> {
    Err(PortError {
        message: "mcp manager not initialized".to_string(),
    })
}

/// The RPC `CopyBuiltinWorkflowToWorkspace` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_copy_builtin_workflow_to_workspace(
    engine: &Engine,
    request: CopyBuiltinWorkflowToWorkspaceRequest,
) -> Result<CopyBuiltinWorkflowToWorkspaceResponse, PortError> {
    Err(PortError {
        message: "deprecated".to_string(),
    })
}

/// The RPC `CreateCitcWorkspace` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_create_citc_workspace(
    engine: &Engine,
    request: CreateCitcWorkspaceRequest,
) -> Result<CreateCitcWorkspaceResponse, PortError> {
    Err(PortError {
        message: "CreateCitcWorkspace is not available in external builds".to_string(),
    })
}

/// The RPC `CreateWorktree` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_create_worktree(
    engine: &Engine,
    request: CreateWorktreeRequest,
) -> Result<CreateWorktreeResponse, PortError> {
    if request.repo_path.is_some() {
        return Err(PortError {
            message: "got CreateWorktreeRequest with deprecated repo_path field".to_string(),
        });
    }
    let response = CreateWorktreeResponse {
        worktree_dir_uri: None,
        worktree_name: None,
    };
    Ok(response)
}

/// The RPC `DeleteCascadeMemory` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_delete_cascade_memory(
    engine: &Engine,
    request: DeleteCascadeMemoryRequest,
) -> Result<DeleteCascadeMemoryResponse, PortError> {
    Err(PortError {
        message: "deprecated".to_string(),
    })
}

/// The RPC `DeleteCascadeTrajectory` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_delete_cascade_trajectory(
    engine: &Engine,
    request: DeleteCascadeTrajectoryRequest,
) -> Result<DeleteCascadeTrajectoryResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::DeleteCascadeTrajectoryResponse {})
}

/// The RPC `DeleteQueuedUserInputStep` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_delete_queued_user_input_step(
    engine: &Engine,
    request: DeleteQueuedUserInputStepRequest,
) -> Result<DeleteQueuedUserInputStepResponse, PortError> {
    Err(PortError {
        message: "deprecated".to_string(),
    })
}

/// The RPC `DetectBattleModeAutoTrigger` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_detect_battle_mode_auto_trigger(
    engine: &Engine,
    request: DetectBattleModeAutoTriggerRequest,
) -> Result<DetectBattleModeAutoTriggerResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::DetectBattleModeAutoTriggerResponse {
            target_battle_n: None,
            trigger_tag: None,
            banner_text: None,
        },
    )
}

/// The RPC `DisconnectMcpOAuth` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_disconnect_mcp_o_auth(
    engine: &Engine,
    request: DisconnectMcpOAuthRequest,
) -> Result<DisconnectMcpOAuthResponse, PortError> {
    Err(PortError {
        message: "mcp manager not initialized".to_string(),
    })
}

/// The RPC `DumpFlightRecorder` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_dump_flight_recorder(
    engine: &Engine,
    request: DumpFlightRecorderRequest,
) -> Result<DumpFlightRecorderResponse, PortError> {
    Err(PortError {
        message: "failed to dump flight recorder".to_string(),
    })
}

/// The RPC `DumpPprof` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_dump_pprof(
    engine: &Engine,
    request: DumpPprofRequest,
) -> Result<DumpPprofResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::DumpPprofResponse {})
}

/// The RPC `EliminateBattleModeArm` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_eliminate_battle_mode_arm(
    engine: &Engine,
    request: EliminateBattleModeArmRequest,
) -> Result<EliminateBattleModeArmResponse, PortError> {
    let id = request
        .eliminated_conversation_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PortError {
            message: "eliminated_conversation_id is required".to_string(),
        })?;
    Err(PortError {
        message: format!("eliminated_conversation_id is required: {}", id),
    })
}

/// The RPC `Exit` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_exit(
    engine: &Engine,
    request: ExitRequest,
) -> Result<ExitResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::ExitResponse {})
}

/// The RPC `FigAmend` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_fig_amend(
    engine: &Engine,
    request: FigAmendRequest,
) -> Result<FigAmendResponse, PortError> {
    Err(PortError {
        message: "Fig is not supported on this platform".to_string(),
    })
}

/// The RPC `FigCommit` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_fig_commit(
    engine: &Engine,
    request: FigCommitRequest,
) -> Result<FigCommitResponse, PortError> {
    Err(PortError {
        message: "Fig is not supported on this platform".to_string(),
    })
}

/// The RPC `FigSync` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_fig_sync(
    engine: &Engine,
    request: FigSyncRequest,
) -> Result<FigSyncResponse, PortError> {
    Err(PortError {
        message: "Fig is not supported on this platform".to_string(),
    })
}

/// The RPC `FigUpload` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_fig_upload(
    engine: &Engine,
    request: FigUploadRequest,
) -> Result<FigUploadResponse, PortError> {
    Err(PortError {
        message: "Fig is not supported on this platform".to_string(),
    })
}

/// The RPC `ForceBackgroundResearchRefresh` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_force_background_research_refresh(
    engine: &Engine,
    request: ForceBackgroundResearchRefreshRequest,
) -> Result<ForceBackgroundResearchRefreshResponse, PortError> {
    Err(PortError {
        message: "background research not implemented".to_string(),
    })
}

/// The RPC `ForceStopCascadeTree` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_force_stop_cascade_tree(
    engine: &Engine,
    request: ForceStopCascadeTreeRequest,
) -> Result<ForceStopCascadeTreeResponse, PortError> {
    Ok(ForceStopCascadeTreeResponse {
        stopped_conversation_ids: vec![],
    })
}

/// The RPC `GenerateSkillInstallationCL` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_generate_skill_installation_c_l(
    engine: &Engine,
    request: GenerateSkillInstallationCLRequest,
) -> Result<GenerateSkillInstallationCLResponse, PortError> {
    Err(PortError {
        message: "GenerateSkillInstallationCL is only available in Google environments".to_string(),
    })
}

/// The RPC `GetAllCascadeTrajectories` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_all_cascade_trajectories(
    engine: &Engine,
    request: GetAllCascadeTrajectoriesRequest,
) -> Result<GetAllCascadeTrajectoriesResponse, PortError> {
    Ok(GetAllCascadeTrajectoriesResponse {
        trajectory_summaries: Vec::new(),
    })
}

/// The RPC `GetAllCustomAgentConfigs` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_all_custom_agent_configs(
    engine: &Engine,
    request: GetAllCustomAgentConfigsRequest,
) -> Result<GetAllCustomAgentConfigsResponse, PortError> {
    Err(PortError {
        message: "deprecated".to_string(),
    })
}

/// The RPC `GetAllSkills` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_all_skills(
    engine: &Engine,
    request: GetAllSkillsRequest,
) -> Result<GetAllSkillsResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::GetAllSkillsResponse { skills: vec![] })
}

/// The RPC `GetAllWorkflows` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_all_workflows(
    engine: &Engine,
    request: GetAllWorkflowsRequest,
) -> Result<GetAllWorkflowsResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetAllWorkflowsResponse {
            workflows: Vec::new(),
        },
    )
}

/// The RPC `GetBattleWorktreeDiff` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_battle_worktree_diff(
    engine: &Engine,
    request: GetBattleWorktreeDiffRequest,
) -> Result<GetBattleWorktreeDiffResponse, PortError> {
    let parent_uri = request
        .parent_workspace_uri
        .and_then(|v| v.as_str().map(|s| s.to_string()));
    let parent_workspace_uri = match parent_uri {
        Some(uri) => uri,
        None => {
            return Err(PortError {
                message: "failed to parse parent_workspace_uri".to_string(),
            })
        }
    };
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetBattleWorktreeDiffResponse {
            file_changes: vec![],
        },
    )
}

/// The RPC `GetCascadeMemories` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_cascade_memories(
    engine: &Engine,
    request: GetCascadeMemoriesRequest,
) -> Result<GetCascadeMemoriesResponse, PortError> {
    Err(PortError {
        message: "deprecated".to_string(),
    })
}

/// The RPC `GetCascadeModelConfigData` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_cascade_model_config_data(
    engine: &Engine,
    request: GetCascadeModelConfigDataRequest,
) -> Result<CascadeModelConfigData, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::CascadeModelConfigData {
            client_model_configs: Vec::new(),
            client_model_sorts: Vec::new(),
            default_override_model_config: None,
            battle_mode_model_configs: Vec::new(),
            battle_mode_model_sorts: Vec::new(),
            error_message: None,
        },
    )
}

/// The RPC `GetCascadeModelConfigs` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_cascade_model_configs(
    engine: &Engine,
    request: GetCascadeModelConfigsRequest,
) -> Result<GetCascadeModelConfigsResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_api_server_pb::GetCascadeModelConfigsResponse {
            client_model_configs: Vec::new(),
            client_model_sorts: Vec::new(),
            default_override_model_config: None,
        },
    )
}

/// The RPC `GetCascadeTrajectorySteps` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_cascade_trajectory_steps(
    engine: &Engine,
    request: GetCascadeTrajectoryStepsRequest,
) -> Result<GetCascadeTrajectoryStepsResponse, PortError> {
    let _ = request;
    Err(PortError {
        message: "@".to_string(),
    })
}

/// The RPC `GetChangelistStatus` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_changelist_status(
    engine: &Engine,
    request: GetChangelistStatusRequest,
) -> Result<GetChangelistStatusResponse, PortError> {
    let _ = request;
    Err(PortError {
        message: "@".to_string(),
    })
}

/// The RPC `GetCodeValidationStates` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_code_validation_states(
    engine: &Engine,
    request: GetCodeValidationStatesRequest,
) -> Result<GetCodeValidationStatesResponse, PortError> {
    let cascade_id = request
        .cascade_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .ok_or_else(|| PortError {
            message: "trajectory not found".to_string(),
        })?;
    Err(PortError {
        message: "trajectory not found".to_string(),
    })
}

/// The RPC `GetCommandModelConfigs` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_command_model_configs(
    engine: &Engine,
    request: GetCommandModelConfigsRequest,
) -> Result<GetCommandModelConfigsResponse, PortError> {
    Err(PortError {
        message: "unimplemented".to_string(),
    })
}

/// The RPC `GetConversationMetadata` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_conversation_metadata(
    engine: &Engine,
    request: GetConversationMetadataRequest,
) -> Result<GetConversationMetadataResponse, PortError> {
    let conversation_id = match request.conversation_id {
        Some(serde_json::Value::String(s)) => s,
        _ => {
            return Err(PortError {
                message: "conversation_id is required".to_string(),
            })
        }
    };
    if conversation_id.is_empty() {
        return Err(PortError {
            message: "conversation_id is required".to_string(),
        });
    }
    Err(PortError {
        message: format!("conversation_id is required"),
    })
}

/// The RPC `GetCustomizationStates` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_customization_states(
    engine: &Engine,
    request: GetCustomizationStatesRequest,
) -> Result<GetCustomizationStatesResponse, PortError> {
    Ok(GetCustomizationStatesResponse { states: vec![] })
}

/// The RPC `GetDebugDiagnostics` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_debug_diagnostics(
    engine: &Engine,
    request: GetDebugDiagnosticsRequest,
) -> Result<GetDebugDiagnosticsResponse, PortError> {
    Ok(GetDebugDiagnosticsResponse {
        language_server_diagnostics: None,
    })
}

/// The RPC `GetJJWorktrees` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_j_j_worktrees(
    engine: &Engine,
    request: GetJJWorktreesRequest,
) -> Result<GetJJWorktreesResponse, PortError> {
    Err(PortError {
        message: "GetJJWorktrees is not available in external builds".to_string(),
    })
}

/// The RPC `GetKnowledgeItems` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_knowledge_items(
    engine: &Engine,
    request: GetKnowledgeItemsRequest,
) -> Result<GetKnowledgeItemsResponse, PortError> {
    Err(PortError {
        message: "GetKnowledgeItems is deprecated".to_string(),
    })
}

/// The RPC `GetMcpServerStates` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_mcp_server_states(
    engine: &Engine,
    request: GetMcpServerStatesRequest,
) -> Result<GetMcpServerStatesResponse, PortError> {
    Ok {
        states: vec![],
        is_loading: None,
    }
}

/// The RPC `GetMcpServerTemplates` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_mcp_server_templates(
    engine: &Engine,
    request: GetMcpServerTemplatesRequest,
) -> Result<GetMcpServerTemplatesResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_api_server_pb::GetMcpServerTemplatesResponse {
            templates: Vec::new(),
        },
    )
}

/// The RPC `GetMendelFlags` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_mendel_flags(
    engine: &Engine,
    request: GetMendelFlagsRequest,
) -> Result<GetMendelFlagsResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetMendelFlagsResponse {
            experiment_config: None,
            webrtc_mesh_ready: None,
        },
    )
}

/// The RPC `GetModelResponse` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_model_response(
    engine: &Engine,
    request: GetModelResponseRequest,
) -> Result<GetModelResponseResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetModelResponseResponse {
            response: None,
        },
    )
}

/// The RPC `GetModelStatuses` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_model_statuses(
    engine: &Engine,
    request: GetModelStatusesRequest,
) -> Result<GetModelStatusesResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_api_server_pb::GetModelStatusesResponse {
            model_status_infos: Vec::new(),
        },
    )
}

/// The RPC `GetProfileData` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_profile_data(
    engine: &Engine,
    request: GetProfileDataRequest,
) -> Result<GetProfileDataResponse, PortError> {
    Ok(GetProfileDataResponse {
        profile_picture_url: Some(serde_json::Value::String("8".to_string())),
    })
}

/// The RPC `GetRemoteControlInfo` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_remote_control_info(
    engine: &Engine,
    request: GetRemoteControlInfoRequest,
) -> Result<GetRemoteControlInfoResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetRemoteControlInfoResponse {
            enabled: None,
            instance_id: None,
            companion_origin: None,
        },
    )
}

/// The RPC `GetRepoInfos` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_repo_infos(
    engine: &Engine,
    request: GetRepoInfosRequest,
) -> Result<GetRepoInfosResponse, PortError> {
    let mut repos = Vec::new();
    for uri in &request.repo_uris {
        if let Some(uri_str) = uri.as_str() {
            repos.push(serde_json::json!({
                "uri": uri_str,
                "exists": true
            }));
        }
    }
    Ok(GetRepoInfosResponse { repos })
}

/// The RPC `GetRevertPreview` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_revert_preview(
    engine: &Engine,
    request: GetRevertPreviewRequest,
) -> Result<GetRevertPreviewResponse, PortError> {
    let cascade_id = request
        .cascade_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PortError {
            message: "cascade_id is required".to_string(),
        })?;

    Err(PortError {
        message: format!("cascade_id is required: @"),
    })
}

/// The RPC `GetSidecarEvents` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_sidecar_events(
    engine: &Engine,
    request: GetSidecarEventsRequest,
) -> Result<GetSidecarEventsResponse, PortError> {
    Err(PortError {
        message: "failed to get sidecar events".to_string(),
    })
}

/// The RPC `GetSidecarLogs` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_sidecar_logs(
    engine: &Engine,
    request: GetSidecarLogsRequest,
) -> Result<GetSidecarLogsResponse, PortError> {
    Err(PortError {
        message: "sidecar manager not initialized".to_string(),
    })
}

/// The RPC `GetSidecars` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_sidecars(
    engine: &Engine,
    request: GetSidecarsRequest,
) -> Result<GetSidecarsResponse, PortError> {
    Err(PortError {
        message: "sidecar manager not initialized".to_string(),
    })
}

/// The RPC `GetSkillMarketplaceLink` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_skill_marketplace_link(
    engine: &Engine,
    request: GetSkillMarketplaceLinkRequest,
) -> Result<GetSkillMarketplaceLinkResponse, PortError> {
    Err(PortError {
        message: "GetSkillMarketplaceLink is only available in Google environments".to_string(),
    })
}

/// The RPC `GetStatus` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_status(
    engine: &Engine,
    request: GetStatusRequest,
) -> Result<GetStatusResponse, PortError> {
    let mut val = serde_json::Map::new();
    val.insert(
        "status".to_string(),
        serde_json::Value::String("0".to_string()),
    );
    Ok(
        crate::antigravity_rpc::contract::exa_api_server_pb::GetStatusResponse {
            status: Some(serde_json::Value::Object(val)),
        },
    )
}

/// The RPC `GetTermsOfService` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_terms_of_service(
    engine: &Engine,
    request: GetTermsOfServiceRequest,
) -> Result<GetTermsOfServiceResponse, PortError> {
    Err(PortError {
        message: "GetTermsOfService is deprecated and no longer supported".to_string(),
    })
}

/// The RPC `GetTrajectoryFileDiffs` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_trajectory_file_diffs(
    engine: &Engine,
    request: GetTrajectoryFileDiffsRequest,
) -> Result<GetTrajectoryFileDiffsResponse, PortError> {
    let conversation_id = request
        .conversation_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let file_uris: Vec<String> = request
        .file_uris
        .into_iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect();
    Err(PortError {
        message: format!("trajectory not found for conversation {}", conversation_id),
    })
}

/// The RPC `GetTurnDiff` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_turn_diff(
    engine: &Engine,
    request: GetTurnDiffRequest,
) -> Result<GetTurnDiffResponse, PortError> {
    let conv_id = request
        .conversation_id
        .as_ref()
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let backend = engine
        .router
        .backend_for_conversation(conv_id)
        .map_err(|e| PortError {
            message: e.to_string(),
        })?;
    backend.get_turn_diff(request)
}

/// The RPC `GetUpdateStatus` of the original (hostBridgeService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_update_status(
    engine: &Engine,
    request: GetUpdateStatusRequest,
) -> Result<GetUpdateStatusResponse, PortError> {
    Err(PortError {
        message: format!("GetUpdateStatus: the host failed to answer: @"),
    })
}

/// The RPC `GetUserAnalyticsSummary` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_user_analytics_summary(
    engine: &Engine,
    request: GetUserAnalyticsSummaryRequest,
) -> Result<GetUserAnalyticsSummaryResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetUserAnalyticsSummaryResponse {
            completion_statistics: None,
            completions_by_day: Vec::new(),
            completions_by_language: Vec::new(),
            chats_by_model: Vec::new(),
        },
    )
}

/// The RPC `GetUserMemories` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_user_memories(
    engine: &Engine,
    request: GetUserMemoriesRequest,
) -> Result<GetUserMemoriesResponse, PortError> {
    Err(PortError {
        message: "deprecated".to_string(),
    })
}

/// The RPC `GetUserSettings` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_user_settings(
    engine: &Engine,
    request: GetUserSettingsRequest,
) -> Result<GetUserSettingsResponse, PortError> {
    Err(PortError {
        message: "unimplemented".to_string(),
    })
}

/// The RPC `GetUserTrajectoryDebug` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_user_trajectory_debug(
    engine: &Engine,
    request: GetUserTrajectoryDebugRequest,
) -> Result<GetUserTrajectoryDebugResponse, PortError> {
    Err(PortError {
        message: "trajectory manager not initialized".to_string(),
    })
}

/// The RPC `GetVersionControlState` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_version_control_state(
    engine: &Engine,
    request: GetVersionControlStateRequest,
) -> Result<GetVersionControlStateResponse, PortError> {
    Ok(GetVersionControlStateResponse {
        state: Some(serde_json::json!({
            "status": "0"
        })),
    })
}

/// The RPC `GetWebDocsOptions` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_web_docs_options(
    engine: &Engine,
    request: GetWebDocsOptionsRequest,
) -> Result<GetWebDocsOptionsResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_api_server_pb::GetWebDocsOptionsResponse {
            options: vec![],
        },
    )
}

/// The RPC `GetWorkingDirectories` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_working_directories(
    engine: &Engine,
    request: GetWorkingDirectoriesRequest,
) -> Result<GetWorkingDirectoriesResponse, PortError> {
    let mut directories = Vec::new();
    directories.push(serde_json::Value::String("@".to_string()));
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkingDirectoriesResponse {
            directories,
        },
    )
}

/// The RPC `GetWorkspaceChangelists` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_workspace_changelists(
    engine: &Engine,
    request: GetWorkspaceChangelistsRequest,
) -> Result<GetWorkspaceChangelistsResponse, PortError> {
    let mut workspaces = Vec::new();
    for uri in request.workspace_uris {
        if let Some(s) = uri.as_str() {
            let mut resolved = s.to_string();
            if resolved.starts_with('@') {
                // resolveWorkspaceURI logic placeholder or pass through
            }
            workspaces.push(serde_json::json!({
                "uri": resolved,
            }));
        }
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkspaceChangelistsResponse {
            workspaces,
        },
    )
}

/// The RPC `GetWorkspaceEditState` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_get_workspace_edit_state(
    engine: &Engine,
    request: GetWorkspaceEditStateRequest,
) -> Result<GetWorkspaceEditStateResponse, PortError> {
    Ok(GetWorkspaceEditStateResponse {
        workspace_edits: Vec::new(),
    })
}

/// The RPC `GitCommit` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_git_commit(
    engine: &Engine,
    request: GitCommitRequest,
) -> Result<GitCommitResponse, PortError> {
    if request
        .message
        .as_ref()
        .map_or(true, |v| v.as_str().map_or(false, |s| s.is_empty()))
    {
        return Err(PortError {
            message: "message is required".to_string(),
        });
    }
    Err(PortError {
        message: "not implemented".to_string(),
    })
}

/// The RPC `GitDiscard` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_git_discard(
    engine: &Engine,
    request: GitDiscardRequest,
) -> Result<GitDiscardResponse, PortError> {
    let uris = &request.uris;
    if uris.is_empty() {
        return Err(PortError {
            message: "uris list is required".to_string(),
        });
    }
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::GitDiscardResponse {})
}

/// The RPC `HandleCascadeUserInteraction` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_handle_cascade_user_interaction(
    engine: &Engine,
    request: HandleCascadeUserInteractionRequest,
) -> Result<HandleCascadeUserInteractionResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::antigravity_localharness::HandleCascadeUserInteractionResponse {})
}

/// The RPC `Heartbeat` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_heartbeat(
    engine: &Engine,
    request: HeartbeatRequest,
) -> Result<HeartbeatResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_extension_server_pb::HeartbeatResponse {})
}

/// The RPC `InitializeCascadePanelState` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_initialize_cascade_panel_state(
    engine: &Engine,
    request: InitializeCascadePanelStateRequest,
) -> Result<InitializeCascadePanelStateResponse, PortError> {
    Err(PortError {
        message: "unimplemented".to_string(),
    })
}

/// The RPC `JjAbandon` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_jj_abandon(
    engine: &Engine,
    request: JjAbandonRequest,
) -> Result<JjAbandonResponse, PortError> {
    Err(PortError {
        message: "jj is not supported on this platform".to_string(),
    })
}

/// The RPC `JjCommit` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_jj_commit(
    engine: &Engine,
    request: JjCommitRequest,
) -> Result<JjCommitResponse, PortError> {
    Err(PortError {
        message: "jj is not supported on this platform".to_string(),
    })
}

/// The RPC `JjSquash` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_jj_squash(
    engine: &Engine,
    request: JjSquashRequest,
) -> Result<JjSquashResponse, PortError> {
    Err(PortError {
        message: "jj is not supported on this platform".to_string(),
    })
}

/// The RPC `JjSync` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_jj_sync(
    engine: &Engine,
    request: JjSyncRequest,
) -> Result<JjSyncResponse, PortError> {
    Err(PortError {
        message: "jj is not supported on this platform".to_string(),
    })
}

/// The RPC `JjUpload` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_jj_upload(
    engine: &Engine,
    request: JjUploadRequest,
) -> Result<JjUploadResponse, PortError> {
    Err(PortError {
        message: "jj is not supported on this platform".to_string(),
    })
}

/// The RPC `ListGobRepos` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_list_gob_repos(
    engine: &Engine,
    request: ListGobReposRequest,
) -> Result<ListGobReposResponse, PortError> {
    Err(PortError {
        message: "ListGobRepos is not supported in external builds".to_string(),
    })
}

/// The RPC `ListLicenses` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_list_licenses(
    engine: &Engine,
    request: ListLicensesRequest,
) -> Result<ListLicensesResponse, PortError> {
    Err(PortError {
        message: format!("failed to fetch licenses: {}", "not implemented"),
    })
}

/// The RPC `ListMcpPrompts` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_list_mcp_prompts(
    engine: &Engine,
    request: ListMcpPromptsRequest,
) -> Result<ListMcpPromptsResponse, PortError> {
    Err(PortError {
        message: "mcp manager not initialized".to_string(),
    })
}

/// The RPC `ListSidecarLogFiles` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_list_sidecar_log_files(
    engine: &Engine,
    request: ListSidecarLogFilesRequest,
) -> Result<ListSidecarLogFilesResponse, PortError> {
    let sidecar_id = request
        .sidecar_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    Err(PortError {
        message: format!("failed to list sidecar log files: @"),
    })
}

/// The RPC `ListTerminals` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_list_terminals(
    engine: &Engine,
    request: ListTerminalsRequest,
) -> Result<ListTerminalsResponse, PortError> {
    let _ = request;
    Ok(
        crate::antigravity_rpc::contract::antigravity_localharness::ListTerminalsResponse {
            terminals: Vec::new(),
        },
    )
}

/// The RPC `LoadSharedTrajectory` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_load_shared_trajectory(
    engine: &Engine,
    request: LoadSharedTrajectoryRequest,
) -> Result<LoadSharedTrajectoryResponse, PortError> {
    let path = request
        .path
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .ok_or_else(|| PortError {
            message: "path is required".to_string(),
        })?;

    if path.is_empty() {
        return Err(PortError {
            message: "path is required".to_string(),
        });
    }

    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::LoadSharedTrajectoryResponse {
            cascade_id: Some(serde_json::Value::String(path)),
        },
    )
}

/// The RPC `ManageSidecar` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_manage_sidecar(
    engine: &Engine,
    request: ManageSidecarRequest,
) -> Result<ManageSidecarResponse, PortError> {
    Err(PortError {
        message: "failed to disable sidecar".to_string(),
    })
}

/// The RPC `MigrateApiKey` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_migrate_api_key(
    engine: &Engine,
    request: MigrateApiKeyRequest,
) -> Result<MigrateApiKeyResponse, PortError> {
    Ok(MigrateApiKeyResponse {
        session_token: Some(serde_json::Value::String("8".to_string())),
    })
}

/// The RPC `ProvideCompletionFeedback` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_provide_completion_feedback(
    engine: &Engine,
    request: ProvideCompletionFeedbackRequest,
) -> Result<ProvideCompletionFeedbackResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::ProvideCompletionFeedbackResponse {})
}

/// The RPC `RecordChatFeedback` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_record_chat_feedback(
    engine: &Engine,
    request: RecordChatFeedbackRequest,
) -> Result<RecordChatFeedbackResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_api_server_pb::RecordChatFeedbackResponse {})
}

/// The RPC `RecordChatPanelSession` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_record_chat_panel_session(
    engine: &Engine,
    request: RecordChatPanelSessionRequest,
) -> Result<RecordChatPanelSessionResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_api_server_pb::RecordChatPanelSessionResponse {})
}

/// The RPC `RecordEvent` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_record_event(
    engine: &Engine,
    request: RecordEventRequest,
) -> Result<RecordEventResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_api_server_pb::RecordEventResponse {})
}

/// The RPC `RecordSearchDocOpen` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_record_search_doc_open(
    engine: &Engine,
    request: RecordSearchDocOpenRequest,
) -> Result<RecordSearchDocOpenResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_api_server_pb::RecordSearchDocOpenResponse {})
}

/// The RPC `RecordSearchResultsView` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_record_search_results_view(
    engine: &Engine,
    request: RecordSearchResultsViewRequest,
) -> Result<RecordSearchResultsViewResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_api_server_pb::RecordSearchResultsViewResponse {})
}

/// The RPC `RecordSidecarEvent` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_record_sidecar_event(
    engine: &Engine,
    request: RecordSidecarEventRequest,
) -> Result<RecordSidecarEventResponse, PortError> {
    Err(PortError {
        message: "failed to record sidecar event".to_string(),
    })
}

/// The RPC `RecordUserStepSnapshot` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_record_user_step_snapshot(
    engine: &Engine,
    request: RecordUserStepSnapshotRequest,
) -> Result<RecordUserStepSnapshotResponse, PortError> {
    Err(PortError {
        message: "unimplemented".to_string(),
    })
}

/// The RPC `RefreshMcpServers` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_refresh_mcp_servers(
    engine: &Engine,
    request: RefreshMcpServersRequest,
) -> Result<RefreshMcpServersResponse, PortError> {
    Ok(RefreshMcpServersResponse {})
}

/// The RPC `RemoveTrackedWorkspace` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_remove_tracked_workspace(
    engine: &Engine,
    request: RemoveTrackedWorkspaceRequest,
) -> Result<RemoveTrackedWorkspaceResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::RemoveTrackedWorkspaceResponse {})
}

/// The RPC `RepoAmend` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_repo_amend(
    engine: &Engine,
    request: RepoAmendRequest,
) -> Result<RepoAmendResponse, PortError> {
    Err(PortError {
        message: "Repo is not supported on this platform".to_string(),
    })
}

/// The RPC `RepoCommit` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_repo_commit(
    engine: &Engine,
    request: RepoCommitRequest,
) -> Result<RepoCommitResponse, PortError> {
    Err(PortError {
        message: "Repo is not supported on this platform".to_string(),
    })
}

/// The RPC `RepoSync` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_repo_sync(
    engine: &Engine,
    request: RepoSyncRequest,
) -> Result<RepoSyncResponse, PortError> {
    Err(PortError {
        message: "Repo is not supported on this platform".to_string(),
    })
}

/// The RPC `RepoUpload` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_repo_upload(
    engine: &Engine,
    request: RepoUploadRequest,
) -> Result<RepoUploadResponse, PortError> {
    Err(PortError {
        message: "Repo is not supported on this platform".to_string(),
    })
}

/// The RPC `RequestAgentStatePageUpdate` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_request_agent_state_page_update(
    engine: &Engine,
    request: Value,
) -> Result<Value, PortError> {
    Ok(serde_json::json!({}))
}

/// The RPC `ResetOnboarding` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_reset_onboarding(
    engine: &Engine,
    request: ResetOnboardingRequest,
) -> Result<ResetOnboardingResponse, PortError> {
    Err(PortError {
        message: "ResetOnboarding is deprecated and no longer supported".to_string(),
    })
}

/// The RPC `ResolveContextUri` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_resolve_context_uri(
    engine: &Engine,
    request: ResolveContextUriRequest,
) -> Result<ResolveContextUriResponse, PortError> {
    if request.uri.is_none() {
        return Err(PortError {
            message: "uri is required".to_string(),
        });
    }
    Ok(ResolveContextUriResponse {
        ok: Some("false".to_string()),
        reason: Some(serde_json::Value::String("uri is required".to_string())),
        item: None,
    })
}

/// The RPC `ResolveOutstandingSteps` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_resolve_outstanding_steps(
    engine: &Engine,
    request: ResolveOutstandingStepsRequest,
) -> Result<ResolveOutstandingStepsResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::ResolveOutstandingStepsResponse {})
}

/// The RPC `ResolveWorkspaceUrlPreview` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_resolve_workspace_url_preview(
    engine: &Engine,
    request: ResolveWorkspaceUrlPreviewRequest,
) -> Result<ResolveWorkspaceUrlPreviewResponse, PortError> {
    let url = request
        .url
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    if url.is_empty() {
        return Err(PortError {
            message: "URL cannot be empty".to_string(),
        });
    }
    Ok(ResolveWorkspaceUrlPreviewResponse {
        title: Some(serde_json::Value::String(url)),
        resource_type: Some(1),
    })
}

/// The RPC `Restart` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_restart(
    engine: &Engine,
    request: RestartRequest,
) -> Result<RestartResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::RestartResponse {})
}

/// The RPC `SaveMediaAsArtifact` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_save_media_as_artifact(
    engine: &Engine,
    request: SaveMediaAsArtifactRequest,
) -> Result<SaveMediaAsArtifactResponse, PortError> {
    Err(PortError {
        message: "attaching by local path is not allowed over remote control".to_string(),
    })
}

/// The RPC `SearchContext` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_search_context(
    engine: &Engine,
    request: SearchContextRequest,
) -> Result<SearchContextResponse, PortError> {
    let provider_id = match request.provider_id {
        Some(val) => match val.as_str() {
            Some(s) => s.to_string(),
            None => {
                return Err(PortError {
                    message: "provider_id is required".to_string(),
                })
            }
        },
        None => {
            return Err(PortError {
                message: "provider_id is required".to_string(),
            })
        }
    };
    if provider_id.is_empty() {
        return Err(PortError {
            message: "provider_id is required".to_string(),
        });
    }
    Err(PortError {
        message: "provider_id is required".to_string(),
    })
}

/// The RPC `SearchDriveFiles` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_search_drive_files(
    engine: &Engine,
    request: SearchDriveFilesRequest,
) -> Result<SearchDriveFilesResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::SearchDriveFilesResponse {
            files: Vec::new(),
        },
    )
}

/// The RPC `SearchMarketplaceCustomizations` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_search_marketplace_customizations(
    engine: &Engine,
    request: SearchMarketplaceCustomizationsRequest,
) -> Result<SearchMarketplaceCustomizationsResponse, PortError> {
    Err(PortError {
        message: "SearchMarketplaceCustomizations is only available in Google environments"
            .to_string(),
    })
}

/// The RPC `SelectLicense` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_select_license(
    engine: &Engine,
    request: SelectLicenseRequest,
) -> Result<SelectLicenseResponse, PortError> {
    Err(PortError {
        message: format!(
            "failed to select license: {}",
            request.user_tier.unwrap_or_default()
        ),
    })
}

/// The RPC `SendActionToChatPanel` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_send_action_to_chat_panel(
    engine: &Engine,
    request: SendActionToChatPanelRequest,
) -> Result<SendActionToChatPanelResponse, PortError> {
    Err(PortError {
        message: "SendActionToChatPanel is deprecated and unimplemented".to_string(),
    })
}

/// The RPC `SendAllQueuedMessages` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_send_all_queued_messages(
    engine: &Engine,
    request: SendAllQueuedMessagesRequest,
) -> Result<SendAllQueuedMessagesResponse, PortError> {
    Err(PortError {
        message: "deprecated".to_string(),
    })
}

/// The RPC `SendStepsToBackground` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_send_steps_to_background(
    engine: &Engine,
    request: SendStepsToBackgroundRequest,
) -> Result<SendStepsToBackgroundResponse, PortError> {
    Err(PortError {
        message: "SendStepsToBackground is deprecated and unimplemented".to_string(),
    })
}

/// The RPC `SendTerminalInput` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_send_terminal_input(
    engine: &Engine,
    request: SendTerminalInputRequest,
) -> Result<SendTerminalInputResponse, PortError> {
    Err(PortError {
        message: "input_stream_id is required".to_string(),
    })
}

/// The RPC `SendUserCascadeMessage` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_send_user_cascade_message(
    engine: &Engine,
    request: SendUserCascadeMessageRequest,
) -> Result<SendUserCascadeMessageResponse, PortError> {
    Err(PortError {
        message: format!("Received SendUserCascadeMessageRequest: {:?}", request),
    })
}

/// The RPC `SetBaseExperiments` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_set_base_experiments(
    engine: &Engine,
    request: SetBaseExperimentsRequest,
) -> Result<SetBaseExperimentsResponse, PortError> {
    let _ = request;
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::SetBaseExperimentsResponse {})
}

/// The RPC `SetBrowserOpenConversation` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_set_browser_open_conversation(
    engine: &Engine,
    request: SetBrowserOpenConversationRequest,
) -> Result<SetBrowserOpenConversationResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::SetBrowserOpenConversationResponse {})
}

/// The RPC `SetOrVerifyStaticConfig` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_set_or_verify_static_config(
    engine: &Engine,
    request: SetOrVerifyStaticConfigRequest,
) -> Result<SetOrVerifyStaticConfigResponse, PortError> {
    Err(PortError {
        message: "SetOrVerifyStaticConfig is deprecated and unimplemented".to_string(),
    })
}

/// The RPC `SetUserInfo` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_set_user_info(
    engine: &Engine,
    request: SetUserInfoRequest,
) -> Result<SetUserInfoResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::SetUserInfoResponse {
            user_settings: request.user_settings,
        },
    )
}

/// The RPC `SetUserSettings` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_set_user_settings(
    engine: &Engine,
    request: SetUserSettingsRequest,
) -> Result<SetUserSettingsResponse, PortError> {
    Err(PortError {
        message: "unimplemented".to_string(),
    })
}

/// The RPC `SetWorkingDirectories` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_set_working_directories(
    engine: &Engine,
    request: SetWorkingDirectoriesRequest,
) -> Result<SetWorkingDirectoriesResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::SetWorkingDirectoriesResponse {})
}

/// The RPC `ShouldEnableUnleash` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_should_enable_unleash(
    engine: &Engine,
    request: ShouldEnableUnleashRequest,
) -> Result<ShouldEnableUnleashResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::ShouldEnableUnleashResponse {
            should_enable: Some("0".to_string()),
        },
    )
}

/// The RPC `SignalExecutableIdle` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_signal_executable_idle(
    engine: &Engine,
    request: SignalExecutableIdleRequest,
) -> Result<SignalExecutableIdleResponse, PortError> {
    let conversation_id = match request.conversation_id {
        Some(serde_json::Value::String(s)) if !s.is_empty() => s,
        _ => {
            return Err(PortError {
                message: "cascade_id is required".to_string(),
            })
        }
    };
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::SignalExecutableIdleResponse {})
}

/// The RPC `SkipBrowserSubagent` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_skip_browser_subagent(
    engine: &Engine,
    request: SkipBrowserSubagentRequest,
) -> Result<SkipBrowserSubagentResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::SkipBrowserSubagentResponse {})
}

/// The RPC `SkipOnboarding` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_skip_onboarding(
    engine: &Engine,
    request: SkipOnboardingRequest,
) -> Result<SkipOnboardingResponse, PortError> {
    Err(PortError {
        message: "SkipOnboarding is deprecated and no longer supported".to_string(),
    })
}

/// The RPC `SmartFocusConversation` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_smart_focus_conversation(
    engine: &Engine,
    request: SmartFocusConversationRequest,
) -> Result<SmartFocusConversationResponse, PortError> {
    let _ = request;
    Err(PortError {
        message: "extension server client not available".to_string(),
    })
}

/// The RPC `StartBattleMode` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_start_battle_mode(
    engine: &Engine,
    request: StartBattleModeRequest,
) -> Result<StartBattleModeResponse, PortError> {
    for path in &request.agent_paths {
        println!("Received StartBattleModeRequest: {}", path);
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::StartBattleModeResponse {
            children_conversation_ids: Vec::new(),
            start_step_index: None,
        },
    )
}

/// The RPC `StartCascade` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_start_cascade(
    engine: &Engine,
    request: StartCascadeRequest,
) -> Result<StartCascadeResponse, PortError> {
    Err(PortError {
        message: format!("Received StartCascadeRequest: {}", request),
    })
}

/// The RPC `StreamCascadePanelReactiveUpdates` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_stream_cascade_panel_reactive_updates(
    engine: &Engine,
    request: StreamReactiveUpdatesRequest,
) -> Result<StreamReactiveUpdatesResponse, PortError> {
    Err(PortError {
        message: "unimplemented".to_string(),
    })
}

/// The RPC `StreamCascadeReactiveUpdates` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_stream_cascade_reactive_updates(
    engine: &Engine,
    request: StreamReactiveUpdatesRequest,
) -> Result<StreamReactiveUpdatesResponse, PortError> {
    Err(PortError {
        message: "reactive state is deprecated".to_string(),
    })
}

/// The RPC `StreamCascadeSummariesReactiveUpdates` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_stream_cascade_summaries_reactive_updates(
    engine: &Engine,
    request: StreamReactiveUpdatesRequest,
) -> Result<StreamReactiveUpdatesResponse, PortError> {
    Err(PortError {
        message: "Summaries reactive state is deprecated".to_string(),
    })
}

/// The RPC `StreamTerminalOutput` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_stream_terminal_output(
    engine: &Engine,
    request: StreamTerminalOutputRequest,
) -> Result<StreamTerminalOutputResponse, PortError> {
    let terminal_id = request
        .terminal_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .ok_or_else(|| PortError {
            message: "terminal_id is required".to_string(),
        })?;
    let _resume_offset = request.resume_offset.unwrap_or(0);
    Err(PortError {
        message: format!("terminal not found: {}", terminal_id),
    })
}

/// The RPC `StreamUserTrajectoryReactiveUpdates` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_stream_user_trajectory_reactive_updates(
    engine: &Engine,
    request: StreamReactiveUpdatesRequest,
) -> Result<StreamReactiveUpdatesResponse, PortError> {
    Err(PortError {
        message: "user trajectory reactive updates are deprecated".to_string(),
    })
}

/// The RPC `SubscribeToMcpServerStates` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_subscribe_to_mcp_server_states(
    engine: &Engine,
    request: SubscribeToMcpServerStatesRequest,
) -> Result<SubscribeToMcpServerStatesResponse, PortError> {
    Err(PortError {
        message: "@".to_string(),
    })
}

/// The RPC `SubscribeToSidecars` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_subscribe_to_sidecars(
    engine: &Engine,
    request: SubscribeToSidecarsRequest,
) -> Result<SubscribeToSidecarsResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::SubscribeToSidecarsResponse {
            sidecars: Vec::new(),
        },
    )
}

/// The RPC `ToggleMcpServer` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_toggle_mcp_server(
    engine: &Engine,
    request: ToggleMcpServerRequest,
) -> Result<ToggleMcpServerResponse, PortError> {
    let _ = request;
    Err(PortError {
        message: "(".to_string(),
    })
}

/// The RPC `UpdateCascadeMemory` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_update_cascade_memory(
    engine: &Engine,
    request: UpdateCascadeMemoryRequest,
) -> Result<UpdateCascadeMemoryResponse, PortError> {
    Err(PortError {
        message: "deprecated".to_string(),
    })
}

/// The RPC `UpdateConversationAnnotations` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_update_conversation_annotations(
    engine: &Engine,
    request: UpdateConversationAnnotationsRequest,
) -> Result<UpdateConversationAnnotationsResponse, PortError> {
    if request.cascade_id.is_none() && request.cascade_ids.is_empty() {
        return Err(PortError {
            message: "cascade_id or cascade_ids is required".to_string(),
        });
    }
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::UpdateConversationAnnotationsResponse {})
}

/// The RPC `UpdateDevExperiments` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_update_dev_experiments(
    engine: &Engine,
    request: UpdateDevExperimentsRequest,
) -> Result<UpdateDevExperimentsResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::UpdateDevExperimentsResponse {})
}

/// The RPC `UpdatePRForWorktree` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_update_p_r_for_worktree(
    engine: &Engine,
    request: UpdatePRForWorktreeRequest,
) -> Result<UpdatePRForWorktreeResponse, PortError> {
    let _ = request;
    Err(PortError {
        message: "failed to update pull request".to_string(),
    })
}

/// The RPC `UploadToDrive` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_upload_to_drive(
    engine: &Engine,
    request: UploadToDriveRequest,
) -> Result<UploadToDriveResponse, PortError> {
    Err(PortError {
        message: "UploadToDrive is not available in external builds".to_string(),
    })
}

/// The RPC `WaitForConversationFullyIdle` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_wait_for_conversation_fully_idle(
    engine: &Engine,
    request: WaitForConversationFullyIdleRequest,
) -> Result<WaitForConversationFullyIdleResponse, PortError> {
    if request.conversation_id.is_none() {
        return Err(PortError {
            message: "conversation_id is required".to_string(),
        });
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::WaitForConversationFullyIdleResponse {
            timed_out: None,
        },
    )
}

/// The RPC `WatchVersionControlState` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_watch_version_control_state(
    engine: &Engine,
    request: WatchVersionControlStateRequest,
) -> Result<WatchVersionControlStateResponse, PortError> {
    let uri = match request.workspace_uri {
        Some(ref v) => match v.as_str() {
            Some(s) => s.to_string(),
            None => {
                return Err(PortError {
                    message: "workspace_uri is required".to_string(),
                });
            }
        },
        None => {
            return Err(PortError {
                message: "workspace_uri is required".to_string(),
            });
        }
    };
    if uri.is_empty() {
        return Err(PortError {
            message: "workspace_uri is required".to_string(),
        });
    }
    Ok(WatchVersionControlStateResponse { state: None })
}

/// The RPC `WellSupportedLanguages` of the original (languageServerService).
///
/// The body was written by a free external LLM from the machine code
/// of the original (the spec of the handler).
///
/// It is a FREE FUNCTION (not a method of the engine): the name
/// cannot collide with the one of a method and a body that calls
/// itself is impossible by construction.

pub(super) fn llm_body_well_supported_languages(
    engine: &Engine,
    request: WellSupportedLanguagesRequest,
) -> Result<WellSupportedLanguagesResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::WellSupportedLanguagesResponse {
            languages: vec![],
        },
    )
}
