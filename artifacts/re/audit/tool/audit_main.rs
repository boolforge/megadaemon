use port_audit_harness::antigravity_rpc::LanguageServerService;
use port_audit_harness::antigravity_port::engine::Engine;
use serde_json::json;

fn main() {
    let engine = Engine::new();
    let mut out: Vec<serde_json::Value> = Vec::new();
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::accept_terms_of_service(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AcceptTermsOfService", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AcceptTermsOfService", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AcceptTermsOfService", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::acknowledge_cascade_code_edit(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AcknowledgeCascadeCodeEdit", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AcknowledgeCascadeCodeEdit", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AcknowledgeCascadeCodeEdit", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::acknowledge_code_action_step(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AcknowledgeCodeActionStep", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AcknowledgeCodeActionStep", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AcknowledgeCodeActionStep", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::add_tracked_workspace(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AddTrackedWorkspace", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AddTrackedWorkspace", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/AddTrackedWorkspace", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::apply_update(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ApplyUpdate", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ApplyUpdate", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ApplyUpdate", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::cancel_cascade_invocation(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CancelCascadeInvocation", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CancelCascadeInvocation", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CancelCascadeInvocation", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::check_dev_tools_active_port(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CheckDevToolsActivePort", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CheckDevToolsActivePort", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CheckDevToolsActivePort", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::checkout_commit(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CheckoutCommit", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CheckoutCommit", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CheckoutCommit", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::checkout_worktree(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CheckoutWorktree", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CheckoutWorktree", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CheckoutWorktree", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::close_terminal(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CloseTerminal", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CloseTerminal", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CloseTerminal", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::cog_commit(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogCommit", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogCommit", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogCommit", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::cog_squash(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogSquash", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogSquash", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogSquash", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::cog_sync(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogSync", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogSync", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogSync", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::cog_upload(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogUpload", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogUpload", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CogUpload", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::complete_mcp_o_auth(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CompleteMcpOAuth", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CompleteMcpOAuth", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CompleteMcpOAuth", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::copy_builtin_workflow_to_workspace(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CopyBuiltinWorkflowToWorkspace", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CopyBuiltinWorkflowToWorkspace", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CopyBuiltinWorkflowToWorkspace", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::create_citc_workspace(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CreateCitcWorkspace", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CreateCitcWorkspace", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CreateCitcWorkspace", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::create_worktree(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CreateWorktree", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CreateWorktree", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/CreateWorktree", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::delete_cascade_memory(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DeleteCascadeMemory", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DeleteCascadeMemory", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DeleteCascadeMemory", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::delete_cascade_trajectory(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DeleteCascadeTrajectory", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DeleteCascadeTrajectory", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DeleteCascadeTrajectory", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::delete_queued_user_input_step(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DeleteQueuedUserInputStep", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DeleteQueuedUserInputStep", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DeleteQueuedUserInputStep", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::detect_battle_mode_auto_trigger(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DetectBattleModeAutoTrigger", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DetectBattleModeAutoTrigger", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DetectBattleModeAutoTrigger", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::disconnect_mcp_o_auth(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DisconnectMcpOAuth", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DisconnectMcpOAuth", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DisconnectMcpOAuth", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::dump_flight_recorder(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DumpFlightRecorder", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DumpFlightRecorder", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DumpFlightRecorder", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::dump_pprof(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DumpPprof", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DumpPprof", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/DumpPprof", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::eliminate_battle_mode_arm(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/EliminateBattleModeArm", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/EliminateBattleModeArm", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/EliminateBattleModeArm", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::exit(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/Exit", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/Exit", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/Exit", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::fig_amend(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigAmend", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigAmend", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigAmend", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::fig_commit(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigCommit", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigCommit", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigCommit", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::fig_sync(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigSync", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigSync", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigSync", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::fig_upload(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigUpload", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigUpload", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/FigUpload", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::force_background_research_refresh(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ForceBackgroundResearchRefresh", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ForceBackgroundResearchRefresh", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ForceBackgroundResearchRefresh", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::force_stop_cascade_tree(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ForceStopCascadeTree", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ForceStopCascadeTree", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ForceStopCascadeTree", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::generate_skill_installation_c_l(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GenerateSkillInstallationCL", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GenerateSkillInstallationCL", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GenerateSkillInstallationCL", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_all_cascade_trajectories(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllCascadeTrajectories", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllCascadeTrajectories", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllCascadeTrajectories", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_all_custom_agent_configs(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllCustomAgentConfigs", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllCustomAgentConfigs", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllCustomAgentConfigs", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_all_skills(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllSkills", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllSkills", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllSkills", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_all_workflows(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllWorkflows", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllWorkflows", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetAllWorkflows", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_battle_worktree_diff(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetBattleWorktreeDiff", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetBattleWorktreeDiff", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetBattleWorktreeDiff", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_cascade_memories(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeMemories", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeMemories", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeMemories", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_cascade_model_config_data(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeModelConfigData", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeModelConfigData", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeModelConfigData", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_cascade_model_configs(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeModelConfigs", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeModelConfigs", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeModelConfigs", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_cascade_trajectory_steps(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeTrajectorySteps", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeTrajectorySteps", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCascadeTrajectorySteps", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_changelist_status(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetChangelistStatus", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetChangelistStatus", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetChangelistStatus", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_code_validation_states(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCodeValidationStates", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCodeValidationStates", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCodeValidationStates", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_command_model_configs(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCommandModelConfigs", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCommandModelConfigs", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCommandModelConfigs", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_conversation_metadata(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetConversationMetadata", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetConversationMetadata", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetConversationMetadata", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_customization_states(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCustomizationStates", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCustomizationStates", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetCustomizationStates", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_debug_diagnostics(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetDebugDiagnostics", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetDebugDiagnostics", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetDebugDiagnostics", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_j_j_worktrees(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetJJWorktrees", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetJJWorktrees", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetJJWorktrees", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_knowledge_items(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetKnowledgeItems", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetKnowledgeItems", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetKnowledgeItems", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_mcp_server_states(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetMcpServerStates", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetMcpServerStates", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetMcpServerStates", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_mcp_server_templates(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetMcpServerTemplates", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetMcpServerTemplates", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetMcpServerTemplates", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_mendel_flags(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetMendelFlags", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetMendelFlags", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetMendelFlags", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_model_response(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetModelResponse", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetModelResponse", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetModelResponse", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_model_statuses(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetModelStatuses", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetModelStatuses", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetModelStatuses", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_profile_data(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetProfileData", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetProfileData", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetProfileData", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_remote_control_info(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetRemoteControlInfo", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetRemoteControlInfo", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetRemoteControlInfo", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_repo_infos(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetRepoInfos", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetRepoInfos", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetRepoInfos", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_revert_preview(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetRevertPreview", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetRevertPreview", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetRevertPreview", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_sidecar_events(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSidecarEvents", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSidecarEvents", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSidecarEvents", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_sidecar_logs(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSidecarLogs", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSidecarLogs", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSidecarLogs", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_sidecars(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSidecars", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSidecars", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSidecars", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_skill_marketplace_link(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSkillMarketplaceLink", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSkillMarketplaceLink", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetSkillMarketplaceLink", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_status(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetStatus", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetStatus", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetStatus", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_terms_of_service(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetTermsOfService", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetTermsOfService", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetTermsOfService", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_trajectory_file_diffs(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetTrajectoryFileDiffs", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetTrajectoryFileDiffs", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetTrajectoryFileDiffs", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_update_status(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUpdateStatus", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUpdateStatus", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUpdateStatus", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_user_analytics_summary(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserAnalyticsSummary", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserAnalyticsSummary", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserAnalyticsSummary", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_user_memories(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserMemories", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserMemories", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserMemories", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_user_settings(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserSettings", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserSettings", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserSettings", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_user_trajectory_debug(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserTrajectoryDebug", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserTrajectoryDebug", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetUserTrajectoryDebug", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_version_control_state(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetVersionControlState", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetVersionControlState", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetVersionControlState", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_web_docs_options(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWebDocsOptions", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWebDocsOptions", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWebDocsOptions", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_working_directories(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWorkingDirectories", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWorkingDirectories", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWorkingDirectories", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_workspace_changelists(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWorkspaceChangelists", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWorkspaceChangelists", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWorkspaceChangelists", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::get_workspace_edit_state(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWorkspaceEditState", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWorkspaceEditState", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GetWorkspaceEditState", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::git_commit(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GitCommit", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GitCommit", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GitCommit", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::git_discard(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GitDiscard", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GitDiscard", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/GitDiscard", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::handle_cascade_user_interaction(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/HandleCascadeUserInteraction", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/HandleCascadeUserInteraction", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/HandleCascadeUserInteraction", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::heartbeat(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/Heartbeat", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/Heartbeat", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/Heartbeat", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::initialize_cascade_panel_state(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/InitializeCascadePanelState", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/InitializeCascadePanelState", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/InitializeCascadePanelState", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::jj_abandon(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjAbandon", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjAbandon", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjAbandon", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::jj_commit(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjCommit", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjCommit", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjCommit", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::jj_squash(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjSquash", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjSquash", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjSquash", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::jj_sync(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjSync", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjSync", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjSync", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::jj_upload(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjUpload", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjUpload", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/JjUpload", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::list_gob_repos(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListGobRepos", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListGobRepos", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListGobRepos", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::list_licenses(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListLicenses", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListLicenses", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListLicenses", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::list_mcp_prompts(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListMcpPrompts", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListMcpPrompts", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListMcpPrompts", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::list_sidecar_log_files(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListSidecarLogFiles", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListSidecarLogFiles", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListSidecarLogFiles", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::list_terminals(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListTerminals", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListTerminals", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ListTerminals", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::load_shared_trajectory(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/LoadSharedTrajectory", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/LoadSharedTrajectory", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/LoadSharedTrajectory", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::manage_sidecar(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ManageSidecar", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ManageSidecar", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ManageSidecar", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::migrate_api_key(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/MigrateApiKey", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/MigrateApiKey", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/MigrateApiKey", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::provide_completion_feedback(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ProvideCompletionFeedback", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ProvideCompletionFeedback", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ProvideCompletionFeedback", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::record_chat_feedback(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordChatFeedback", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordChatFeedback", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordChatFeedback", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::record_chat_panel_session(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordChatPanelSession", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordChatPanelSession", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordChatPanelSession", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::record_event(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordEvent", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordEvent", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordEvent", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::record_search_doc_open(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordSearchDocOpen", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordSearchDocOpen", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordSearchDocOpen", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::record_search_results_view(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordSearchResultsView", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordSearchResultsView", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordSearchResultsView", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::record_sidecar_event(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordSidecarEvent", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordSidecarEvent", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordSidecarEvent", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::record_user_step_snapshot(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordUserStepSnapshot", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordUserStepSnapshot", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RecordUserStepSnapshot", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::refresh_mcp_servers(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RefreshMcpServers", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RefreshMcpServers", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RefreshMcpServers", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::remove_tracked_workspace(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RemoveTrackedWorkspace", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RemoveTrackedWorkspace", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RemoveTrackedWorkspace", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::repo_amend(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoAmend", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoAmend", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoAmend", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::repo_commit(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoCommit", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoCommit", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoCommit", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::repo_sync(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoSync", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoSync", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoSync", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::repo_upload(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoUpload", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoUpload", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RepoUpload", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::request_agent_state_page_update(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RequestAgentStatePageUpdate", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RequestAgentStatePageUpdate", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/RequestAgentStatePageUpdate", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::reset_onboarding(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResetOnboarding", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResetOnboarding", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResetOnboarding", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::resolve_context_uri(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResolveContextUri", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResolveContextUri", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResolveContextUri", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::resolve_outstanding_steps(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResolveOutstandingSteps", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResolveOutstandingSteps", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResolveOutstandingSteps", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::resolve_workspace_url_preview(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResolveWorkspaceUrlPreview", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResolveWorkspaceUrlPreview", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ResolveWorkspaceUrlPreview", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::restart(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/Restart", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/Restart", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/Restart", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::save_media_as_artifact(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SaveMediaAsArtifact", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SaveMediaAsArtifact", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SaveMediaAsArtifact", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::search_context(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SearchContext", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SearchContext", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SearchContext", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::search_drive_files(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SearchDriveFiles", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SearchDriveFiles", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SearchDriveFiles", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::search_marketplace_customizations(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SearchMarketplaceCustomizations", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SearchMarketplaceCustomizations", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SearchMarketplaceCustomizations", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::select_license(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SelectLicense", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SelectLicense", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SelectLicense", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::send_action_to_chat_panel(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendActionToChatPanel", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendActionToChatPanel", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendActionToChatPanel", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::send_all_queued_messages(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendAllQueuedMessages", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendAllQueuedMessages", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendAllQueuedMessages", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::send_steps_to_background(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendStepsToBackground", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendStepsToBackground", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendStepsToBackground", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::send_terminal_input(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendTerminalInput", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendTerminalInput", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendTerminalInput", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::send_user_cascade_message(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendUserCascadeMessage", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendUserCascadeMessage", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SendUserCascadeMessage", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::set_base_experiments(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetBaseExperiments", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetBaseExperiments", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetBaseExperiments", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::set_browser_open_conversation(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetBrowserOpenConversation", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetBrowserOpenConversation", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetBrowserOpenConversation", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::set_or_verify_static_config(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetOrVerifyStaticConfig", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetOrVerifyStaticConfig", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetOrVerifyStaticConfig", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::set_user_info(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetUserInfo", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetUserInfo", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetUserInfo", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::set_user_settings(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetUserSettings", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetUserSettings", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetUserSettings", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::set_working_directories(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetWorkingDirectories", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetWorkingDirectories", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SetWorkingDirectories", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::should_enable_unleash(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ShouldEnableUnleash", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ShouldEnableUnleash", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ShouldEnableUnleash", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::signal_executable_idle(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SignalExecutableIdle", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SignalExecutableIdle", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SignalExecutableIdle", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::skip_browser_subagent(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SkipBrowserSubagent", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SkipBrowserSubagent", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SkipBrowserSubagent", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::skip_onboarding(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SkipOnboarding", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SkipOnboarding", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SkipOnboarding", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::smart_focus_conversation(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SmartFocusConversation", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SmartFocusConversation", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SmartFocusConversation", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::start_battle_mode(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StartBattleMode", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StartBattleMode", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StartBattleMode", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::start_cascade(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StartCascade", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StartCascade", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StartCascade", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::stream_cascade_panel_reactive_updates(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamCascadePanelReactiveUpdates", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamCascadePanelReactiveUpdates", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamCascadePanelReactiveUpdates", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::stream_cascade_reactive_updates(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamCascadeReactiveUpdates", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamCascadeReactiveUpdates", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamCascadeReactiveUpdates", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::stream_cascade_summaries_reactive_updates(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamCascadeSummariesReactiveUpdates", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamCascadeSummariesReactiveUpdates", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamCascadeSummariesReactiveUpdates", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::stream_terminal_output(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamTerminalOutput", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamTerminalOutput", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamTerminalOutput", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::stream_user_trajectory_reactive_updates(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamUserTrajectoryReactiveUpdates", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamUserTrajectoryReactiveUpdates", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/StreamUserTrajectoryReactiveUpdates", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::subscribe_to_mcp_server_states(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SubscribeToMcpServerStates", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SubscribeToMcpServerStates", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SubscribeToMcpServerStates", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::subscribe_to_sidecars(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SubscribeToSidecars", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SubscribeToSidecars", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/SubscribeToSidecars", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::toggle_mcp_server(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ToggleMcpServer", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ToggleMcpServer", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/ToggleMcpServer", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::update_cascade_memory(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdateCascadeMemory", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdateCascadeMemory", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdateCascadeMemory", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::update_conversation_annotations(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdateConversationAnnotations", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdateConversationAnnotations", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdateConversationAnnotations", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::update_dev_experiments(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdateDevExperiments", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdateDevExperiments", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdateDevExperiments", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::update_p_r_for_worktree(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdatePRForWorktree", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdatePRForWorktree", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UpdatePRForWorktree", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::upload_to_drive(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UploadToDrive", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UploadToDrive", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/UploadToDrive", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::wait_for_conversation_fully_idle(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/WaitForConversationFullyIdle", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/WaitForConversationFullyIdle", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/WaitForConversationFullyIdle", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::watch_version_control_state(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/WatchVersionControlState", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/WatchVersionControlState", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/WatchVersionControlState", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LanguageServerService::well_supported_languages(&engine, Default::default())
        }));
        let v = match r {
            Ok(Ok(response)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/WellSupportedLanguages", "kind": "ok", "value": serde_json::to_value(&response).unwrap()}),
            Ok(Err(e)) => json!({"rpc": "exa.language_server_pb.LanguageServerService/WellSupportedLanguages", "kind": "err", "message": e.message}),
            Err(_) => json!({"rpc": "exa.language_server_pb.LanguageServerService/WellSupportedLanguages", "kind": "panic", "message": "the body PANICKED"}),
        };
        out.push(v);
    }
    println!("{}", serde_json::to_string(&out).unwrap());
}
