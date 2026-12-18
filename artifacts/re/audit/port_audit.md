# The audit of the bodies of the parasite

THE SUBJECT: the 154 bodies that the free external LLMs wrote
(`rust-core/src/antigravity_port/llm_bodies.rs`) against the answer that the
ORIGINAL engine gave, captured live (`artifacts/re/oracle/expected.json`).

THE VERDICT: **89 of 154 reproduce the answer of the original VERBATIM** and
64 do not (one of them cannot: the original panics).

## The method (independent of the one that wrote the bodies)

1. The truth is the ORACLE CORPUS: the answer that the original engine
   gave, captured live under qemu-user. The request of the capture is
   EMPTY, so the audit calls every body with an empty request.
2. Every body is CALLED (the port is compiled and the answer of the body
   is compared with the corpus). The comparison of the answered RPCs is
   done ON THE WIRE: the defaults of proto3 are not bytes.
3. The free tiers are the ADVERSARIAL REVIEWERS: each one reads the body
   and the answer of the original and answers YES/NO with the line to
   change.

## The totals

| Metric | Value |
|---|---|
| Bodies audited | 154 |
| Reproduce the original verbatim | 89 |
| Do NOT reproduce it | 64 |
| No equivalence possible (the original panics) | 1 |
| Reviewed by a free tier | 60 |
| The reviewers said NO | 22 |
| The reviewers said YES | 15 |

## The classes of the defects

| Class | Bodies | What it is |
|---|---|---|
| a-different-message | 23 | the message is NOT the message of the original |
| different-fields | 15 | the fields of the answer are NOT the fields of the original |
| answers-where-the-original-refuses | 14 | the body ANSWERS where the original REFUSES |
| refuses-where-the-original-answers | 12 | the body REFUSES where the original ANSWERS |
| the-original-panics | 1 | the original PANICS: there is no answer to reproduce |

## What the audit found about the BUILD (the port did NOT compile)

The bodies were not only wrong in their answers: the file of the port did
NOT compile at the commit that was audited (5c29d89b144b). The five errors:

| Error | Where | Cause |
|---|---|---|
| E0425 | `metadata_rpcs.rs:870` | the delegation called a body that was not written |
| E0425 | `llm_bodies.rs:2309` | the wire shortened `serde_json::Value` to `Value` and no import was written |
| E0559 | `llm_bodies.rs:1170` | the body built `Ok { ... }` without the type of the response |
| E0609 | `llm_bodies.rs:1508` | the body read `engine.router`, a field that the engine does not have |
| E0277 | `llm_bodies.rs:2880` | the verb %v became {} and the type of the request does not implement Display |

THE ROOT CAUSE OF THE FIRST ONE: the scan of the methods that the port
has BY HAND (`existing_methods`) did not see the
methods that are declared `pub(super) fn`, so the wire
emitted four bodies that duplicated the ones by hand (E0201), and the
file was patched BY HAND to remove them, which left a delegation
without its body (E0425).

## How to reproduce EVERY verdict

~~~sh
cd rust-core && cargo test --offline --test port_audit
cd rust-core && cargo test --offline --test port_conformance
go2rust --llm-wire --bodies-dir artifacts/re/port/llm_bodies --out rust-core/src/antigravity_port
python3 artifacts/re/audit/port_audit.py   (the report and the test are regenerated)
~~~

The test that the CI runs (`rust-core/tests/port_audit.rs`) has one test
per body: the one that is NOT ignored is the proof that the body
reproduces the answer of the original, and the one that is ignored names
the defect of that body (the diff that fixes it is in the JSON report).

## The bodies that do NOT reproduce the answer of the original

### a-different-message (23)

- `rust-core/src/antigravity_port/llm_bodies.rs:289` (llm_body_checkout_commit) — CheckoutCommit
  - the original: {"type": "err", "message": "invalid_argument: workspace_uri is required"}
  - the port: "commit_id is required"
  - the reviewer (gemini): NO — LINE:     let commit_id = request; ->
- `rust-core/src/antigravity_port/llm_bodies.rs:442` (llm_body_complete_mcp_o_auth) — CompleteMcpOAuth
  - the original: {"type": "err", "message": "server  not found"}
  - the port: "mcp manager not initialized"
  - the reviewer (gemini): NO — LINE:         message: "server  not found".
- `rust-core/src/antigravity_port/llm_bodies.rs:596` (llm_body_disconnect_mcp_o_auth) — DisconnectMcpOAuth
  - the original: {"type": "err", "message": "server  not found"}
  - the port: "mcp manager not initialized"
  - the reviewer (minimax): NO — LINE:         message: "server  not found".to_string(),
- `rust-core/src/antigravity_port/llm_bodies.rs:614` (llm_body_dump_flight_recorder) — DumpFlightRecorder
  - the original: {"type": "err", "message": "failed to dump flight recorder: flight recorder not initialized"}
  - the port: "failed to dump flight recorder"
  - the reviewer (minimax): NO — LINE:         message: "failed to dump flight recorder: flight recorder not initialized".to_string(),
- `rust-core/src/antigravity_port/llm_bodies.rs:648` (llm_body_eliminate_battle_mode_arm) — EliminateBattleModeArm
  - the original: {"type": "err", "message": "invalid_argument: source_conversation_id is required"}
  - the port: "eliminated_conversation_id is required"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:889` (llm_body_get_battle_worktree_diff) — GetBattleWorktreeDiff
  - the original: {"type": "err", "message": "invalid_argument: failed to parse arm_workspace_uri: uri: \"\": unknown uri scheme"}
  - the port: "failed to parse parent_workspace_uri"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:985` (llm_body_get_cascade_trajectory_steps) — GetCascadeTrajectorySteps
  - the original: {"type": "err", "message": "trajectory not found"}
  - the port: "@"
  - the reviewer (minimax): NO — LINE: message: "@".to_string(), → message: "trajectory not found".to_string(),
- `rust-core/src/antigravity_port/llm_bodies.rs:1475` (llm_body_get_trajectory_file_diffs) — GetTrajectoryFileDiffs
  - the original: {"type": "err", "message": "invalid_argument: conversation_id is required"}
  - the port: "trajectory not found for conversation "
- `rust-core/src/antigravity_port/llm_bodies.rs:1709` (llm_body_git_commit) — GitCommit
  - the original: {"type": "err", "message": "invalid_argument: workspace_uri is required"}
  - the port: "message is required"
- `rust-core/src/antigravity_port/llm_bodies.rs:1736` (llm_body_git_discard) — GitDiscard
  - the original: {"type": "err", "message": "invalid_argument: workspace_uri is required"}
  - the port: "uris list is required"
- `rust-core/src/antigravity_port/llm_bodies.rs:1898` (llm_body_list_gob_repos) — ListGobRepos
  - the original: {"type": "err", "message": "internal: failed to list GoB repos: ListGobRepos is not supported in external builds"}
  - the port: "ListGobRepos is not supported in external builds"
- `rust-core/src/antigravity_port/llm_bodies.rs:1916` (llm_body_list_licenses) — ListLicenses
  - the original: {"type": "err", "message": "internal: failed to fetch licenses: failed to FetchLicenses: error getting token source: You are not logged into Antigravity."}
  - the port: "failed to fetch licenses: not implemented"
- `rust-core/src/antigravity_port/llm_bodies.rs:1952` (llm_body_list_sidecar_log_files) — ListSidecarLogFiles
  - the original: {"type": "err", "message": "internal: failed to list sidecar log files: open /workspace/scratch/agyhome/.gemini/antigravity-app/sidecar_data/logs: no such file or directory"}
  - the port: "failed to list sidecar log files: @"
- `rust-core/src/antigravity_port/llm_bodies.rs:2028` (llm_body_manage_sidecar) — ManageSidecar
  - the original: {"type": "err", "message": "invalid_argument: invalid action"}
  - the port: "failed to disable sidecar"
- `rust-core/src/antigravity_port/llm_bodies.rs:2334` (llm_body_resolve_context_uri) — ResolveContextUri
  - the original: {"type": "err", "message": "invalid_argument: provider_id is required"}
  - the port: "uri is required"
- `rust-core/src/antigravity_port/llm_bodies.rs:2375` (llm_body_resolve_workspace_url_preview) — ResolveWorkspaceUrlPreview
  - the original: {"type": "err", "message": "invalid_argument: either URL or Document ID must be provided"}
  - the port: "URL cannot be empty"
- `rust-core/src/antigravity_port/llm_bodies.rs:2419` (llm_body_save_media_as_artifact) — SaveMediaAsArtifact
  - the original: {"type": "err", "message": "media is required"}
  - the port: "attaching by local path is not allowed over remote control"
- `rust-core/src/antigravity_port/llm_bodies.rs:2589` (llm_body_send_terminal_input) — SendTerminalInput
  - the original: {"type": "err", "message": "not_found: terminal  not found"}
  - the port: "input_stream_id is required"
- `rust-core/src/antigravity_port/llm_bodies.rs:2607` (llm_body_send_user_cascade_message) — SendUserCascadeMessage
  - the original: {"type": "err", "message": "invalid_argument: conversation id is required"}
  - the port: "Received SendUserCascadeMessageRequest: SendUserCascadeMessageRequest { cascade_id: None, message_text: None, items: [], delivery_strategy: None, continue_execution: None, config_overrides: None, media: [] }"
- `rust-core/src/antigravity_port/llm_bodies.rs:2852` (llm_body_start_cascade) — StartCascade
  - the original: {"type": "err", "message": "invalid_argument: CortexTrajectorySource is unspecified"}
  - the port: "Received StartCascadeRequest: StartCascadeRequest { initial_prompt: None, items: [], workspace_uris: [], environment: None, force_third_party_routing: None, config_overrides: None, project_id: None, ace_vm_id: None, med
- `rust-core/src/antigravity_port/llm_bodies.rs:2924` (llm_body_stream_terminal_output) — StreamTerminalOutput
  - the original: {"type": "err", "message": "not_found: terminal  not found"}
  - the port: "terminal_id is required"
- `rust-core/src/antigravity_port/llm_bodies.rs:3005` (llm_body_toggle_mcp_server) — ToggleMcpServer
  - the original: {"type": "err", "message": "server \"\" not found in config"}
  - the port: "("
- `rust-core/src/antigravity_port/llm_bodies.rs:3079` (llm_body_update_p_r_for_worktree) — UpdatePRForWorktree
  - the original: {"type": "err", "message": "failed to update pull request: failed to get current branch: exit status 128"}
  - the port: "failed to update pull request"

### different-fields (15)

- `rust-core/src/antigravity_port/llm_bodies.rs:853` (llm_body_get_all_skills) — GetAllSkills
  - the original: {"type": "ok", "value": {"skills": [{"path": "/workspace/scratch/agyhome/.gemini/antigravity-app/builtin/skills/agy-customizations/SKILL.md", "name": "agy-customizations", "description": "Comprehensive guide and referenc
  - the port: "{\"skills\": []}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:938` (llm_body_get_cascade_model_config_data) — GetCascadeModelConfigData
  - the original: {"type": "ok", "value": {"errorMessage": "failed to get load code assist response: error getting token source: You are not logged into Antigravity."}}
  - the port: "{\"battleModeModelConfigs\": [], \"battleModeModelSorts\": [], \"clientModelConfigs\": [], \"clientModelSorts\": [], \"defaultOverrideModelConfig\": null, \"errorMessage\": null}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:1096` (llm_body_get_customization_states) — GetCustomizationStates
  - the original: {"type": "ok", "value": {"states": [{"type": "REFRESH_CUSTOMIZATION_TYPE_SKILL", "name": "agy-customizations", "path": "/workspace/scratch/agyhome/.gemini/antigravity-app/builtin/skills/agy-customizations/SKILL.md", "sco
  - the port: "{\"states\": []}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:1112` (llm_body_get_debug_diagnostics) — GetDebugDiagnostics
  - the original: {"type": "ok", "value": {"languageServerDiagnostics": {"logs": ["I1217 22:29:50.279881       1 server.go:1624] Starting language server process with pid 190604\n", "I1217 22:29:50.297944       1 server.go:477] Setting GO
  - the port: "{\"languageServerDiagnostics\": null}"
  - the reviewer (minimax): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:1207` (llm_body_get_mendel_flags) — GetMendelFlags
  - the original: {"type": "ok", "value": {"experimentConfig": {}, "webrtcMeshReady": false}}
  - the port: "{\"experimentConfig\": null, \"webrtcMeshReady\": null}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:1286` (llm_body_get_remote_control_info) — GetRemoteControlInfo
  - the original: {"type": "ok", "value": {"instanceId": "b2d85d38-a281-4401-b2e4-18fd5c4580ab-v1", "companionOrigin": "https://antigravity.google.com"}}
  - the port: "{\"companionOrigin\": null, \"enabled\": null, \"instanceId\": null}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:1432` (llm_body_get_status) — GetStatus
  - the original: {"type": "ok", "value": {}}
  - the port: "{\"status\": {\"status\": \"0\"}}"
- `rust-core/src/antigravity_port/llm_bodies.rs:1597` (llm_body_get_version_control_state) — GetVersionControlState
  - the original: {"type": "ok", "value": {}}
  - the port: "{\"state\": {\"status\": \"0\"}}"
- `rust-core/src/antigravity_port/llm_bodies.rs:1637` (llm_body_get_working_directories) — GetWorkingDirectories
  - the original: {"type": "ok", "value": {}}
  - the port: "{\"directories\": [\"@\"]}"
- `rust-core/src/antigravity_port/llm_bodies.rs:1691` (llm_body_get_workspace_edit_state) — GetWorkspaceEditState
  - the original: {"type": "ok", "value": {"workspaceEdits": [{}]}}
  - the port: "{\"workspaceEdits\": []}"
- `rust-core/src/antigravity_port/llm_bodies.rs:1774` (llm_body_heartbeat) — Heartbeat
  - the original: {"type": "ok", "value": {"lastExtensionHeartbeat": "2026-12-17T22:31:53.604279098Z"}}
  - the port: "{}"
- `rust-core/src/antigravity_port/llm_bodies.rs:1974` (llm_body_list_terminals) — ListTerminals
  - the original: {"type": "ok", "value": {"terminals": [{"terminalId": "ada60ff0-e148-4c1c-b0ed-41962d912878", "pid": 191079, "title": "sh", "cwd": "/run/csi/mount-root/nas/eab0d61a99b6696edb3d2aff87b585e8/scratch/agyhome", "createdAt": 
  - the port: "{\"terminals\": []}"
- `rust-core/src/antigravity_port/llm_bodies.rs:2046` (llm_body_migrate_api_key) — MigrateApiKey
  - the original: {"type": "ok", "value": {}}
  - the port: "{\"session_token\": \"8\"}"
- `rust-core/src/antigravity_port/llm_bodies.rs:2731` (llm_body_should_enable_unleash) — ShouldEnableUnleash
  - the original: {"type": "ok", "value": {"shouldEnable": true}}
  - the port: "{\"shouldEnable\": \"0\"}"
- `rust-core/src/antigravity_port/llm_bodies.rs:3177` (llm_body_well_supported_languages) — WellSupportedLanguages
  - the original: {"type": "ok", "value": {"languages": ["LANGUAGE_C", "LANGUAGE_COFFEESCRIPT", "LANGUAGE_CPP", "LANGUAGE_CSHARP", "LANGUAGE_CSS", "LANGUAGE_CUDACPP", "LANGUAGE_GO", "LANGUAGE_HCL", "LANGUAGE_HTML", "LANGUAGE_JAVA", "LANGU
  - the port: "{\"languages\": []}"

### answers-where-the-original-refuses (14)

- `rust-core/src/antigravity_port/llm_bodies.rs:176` (llm_body_acknowledge_code_action_step) — AcknowledgeCodeActionStep
  - the original: {"type": "err", "message": "run state not found"}
  - the port: "OK {}"
  - the reviewer (gemini): NO — LINE:     Ok(Acknowledge
- `rust-core/src/antigravity_port/llm_bodies.rs:227` (llm_body_cancel_cascade_invocation) — CancelCascadeInvocation
  - the original: {"type": "err", "message": "invalid_argument: conversation id is required"}
  - the port: "OK {}"
  - the reviewer (gemini): NO — LINE:     Ok(crate::ant
- `rust-core/src/antigravity_port/llm_bodies.rs:354` (llm_body_close_terminal) — CloseTerminal
  - the original: {"type": "err", "message": "not_found: terminal  not found"}
  - the port: "OK {}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:497` (llm_body_create_worktree) — CreateWorktree
  - the original: {"type": "err", "message": "fatal: not a git repository (or any parent up to mount point /run/csi/mount-root/nas)\nStopping at filesystem boundary (GIT_DISCOVERY_ACROSS_FILESYSTEM not set).: exit status 128"}
  - the port: "OK {\"worktreeDirUri\": null, \"worktreeName\": null}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:540` (llm_body_delete_cascade_trajectory) — DeleteCascadeTrajectory
  - the original: {"type": "err", "message": "invalid_argument: conversation id is required"}
  - the port: "OK {}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:779` (llm_body_force_stop_cascade_tree) — ForceStopCascadeTree
  - the original: {"type": "err", "message": "invalid_argument: conversation id is required"}
  - the port: "OK {\"stoppedConversationIds\": []}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:1228` (llm_body_get_model_response) — GetModelResponse
  - the original: {"type": "err", "message": "failed to get load code assist response: error getting token source: You are not logged into Antigravity."}
  - the port: "OK {\"response\": null}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:1268` (llm_body_get_profile_data) — GetProfileData
  - the original: {"type": "err", "message": "internal: error getting token source: You are not logged into Antigravity."}
  - the port: "OK {\"profilePictureUrl\": \"8\"}"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:1617` (llm_body_get_web_docs_options) — GetWebDocsOptions
  - the original: {"type": "err", "message": "error getting token source: You are not logged into Antigravity."}
  - the port: "OK {\"options\": []}"
- `rust-core/src/antigravity_port/llm_bodies.rs:1758` (llm_body_handle_cascade_user_interaction) — HandleCascadeUserInteraction
  - the original: {"type": "err", "message": "invalid_argument: conversation id is required"}
  - the port: "OK {}"
- `rust-core/src/antigravity_port/llm_bodies.rs:2300` (llm_body_request_agent_state_page_update) — RequestAgentStatePageUpdate
  - the original: {"type": "err", "message": "invalid_argument: conversation id is required"}
  - the port: "OK {}"
- `rust-core/src/antigravity_port/llm_bodies.rs:2475` (llm_body_search_drive_files) — SearchDriveFiles
  - the original: {"type": "err", "message": "unimplemented: SearchDriveFiles is not supported in this environment"}
  - the port: "OK {\"files\": []}"
- `rust-core/src/antigravity_port/llm_bodies.rs:2677` (llm_body_set_user_info) — SetUserInfo
  - the original: {"type": "err", "message": "internal: error getting token source: You are not logged into Antigravity."}
  - the port: "OK {\"userSettings\": null}"
- `rust-core/src/antigravity_port/llm_bodies.rs:2828` (llm_body_start_battle_mode) — StartBattleMode
  - the original: {"type": "err", "message": "invalid_argument: no arms requested"}
  - the port: "OK {\"childrenConversationIds\": [], \"startStepIndex\": null}"

### refuses-where-the-original-answers (12)

- `rust-core/src/antigravity_port/llm_bodies.rs:209` (llm_body_apply_update) — ApplyUpdate
  - the original: {"type": "ok", "value": {}}
  - the port: "ERR ApplyUpdate: the host rejected the request: @"
  - the reviewer (gemini): NO — LINE:     Ok(ApplyUpdateResponse
- `rust-core/src/antigravity_port/llm_bodies.rs:315` (llm_body_checkout_worktree) — CheckoutWorktree
  - the original: {"type": "ok", "value": {"errorMessage": "failed to parse worktree dir uri: uri: \"\": unknown uri scheme"}}
  - the port: "ERR failed to parse worktree dir uri: null"
  - the reviewer (gemini): NO — LINE:         None => { return Err(PortError
- `rust-core/src/antigravity_port/llm_bodies.rs:1004` (llm_body_get_changelist_status) — GetChangelistStatus
  - the original: {"type": "ok", "value": {}}
  - the port: "ERR @"
  - the reviewer (none): UNREADABLE
- `rust-core/src/antigravity_port/llm_bodies.rs:1359` (llm_body_get_sidecar_events) — GetSidecarEvents
  - the original: {"type": "ok", "value": {"events": [{"timestampMs": "1797545852305"}, {"timestampMs": "1797545852394"}, {"timestampMs": "1797545852402"}, {"timestampMs": "1797545852467"}, {"timestampMs": "1797546050975"}, {"timestampMs"
  - the port: "ERR failed to get sidecar events"
- `rust-core/src/antigravity_port/llm_bodies.rs:1377` (llm_body_get_sidecar_logs) — GetSidecarLogs
  - the original: {"type": "ok", "value": {}}
  - the port: "ERR sidecar manager not initialized"
- `rust-core/src/antigravity_port/llm_bodies.rs:1395` (llm_body_get_sidecars) — GetSidecars
  - the original: {"type": "ok", "value": {}}
  - the port: "ERR sidecar manager not initialized"
- `rust-core/src/antigravity_port/llm_bodies.rs:1502` (llm_body_get_update_status) — GetUpdateStatus
  - the original: {"type": "ok", "value": {}}
  - the port: "ERR GetUpdateStatus: the host failed to answer: @"
- `rust-core/src/antigravity_port/llm_bodies.rs:1579` (llm_body_get_user_trajectory_debug) — GetUserTrajectoryDebug
  - the original: {"type": "ok", "value": {"mainline": [{"trajectory": {"trajectoryId": "2852ec89-3971-4890-beae-92d67b2e075e", "cascadeId": "9a2823bf-9716-46d9-889e-bdaf67bfae9a", "trajectoryType": "CORTEX_TRAJECTORY_TYPE_USER_MAINLINE",
  - the port: "ERR trajectory manager not initialized"
- `rust-core/src/antigravity_port/llm_bodies.rs:1934` (llm_body_list_mcp_prompts) — ListMcpPrompts
  - the original: {"type": "ok", "value": {}}
  - the port: "ERR mcp manager not initialized"
- `rust-core/src/antigravity_port/llm_bodies.rs:2160` (llm_body_record_sidecar_event) — RecordSidecarEvent
  - the original: {"type": "ok", "value": {}}
  - the port: "ERR failed to record sidecar event"
- `rust-core/src/antigravity_port/llm_bodies.rs:2514` (llm_body_select_license) — SelectLicense
  - the original: {"type": "ok", "value": {"authResult": {"hasValidAuth": true, "isGcpTos": true}}}
  - the port: "ERR failed to select license: null"
- `rust-core/src/antigravity_port/llm_bodies.rs:2967` (llm_body_subscribe_to_mcp_server_states) — SubscribeToMcpServerStates
  - the original: {"type": "ok", "value": {}}
  - the port: "ERR @"

### the-original-panics (1)

- `rust-core/src/antigravity_port/llm_bodies.rs:2064` (llm_body_provide_completion_feedback) — ProvideCompletionFeedback
  - the original: {"type": "panic-original", "message": "the engine panicked inside its own HTTP/2 handler: the connection was reset with no response (curl exit 92). The process survives; the answer of the original is a panic, not a messa
  - the port: "ok"

## The MANIFEST

The lines of `artifacts/MANIFEST.ndjson` for the two artifacts of this audit
are at the end of that file (the format of the repository: one JSON
line per artifact, with its sha256, its producer and its reason).

