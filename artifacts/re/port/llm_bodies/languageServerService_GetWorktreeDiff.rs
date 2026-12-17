fn get_worktree_diff(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetWorktreeDiffRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetWorktreeDiffResponse, PortError> {
    let uri_val = request.worktree_dir_uri.okize().ok_or_else(|| PortError {
        message: "failed to parse worktree_dir_uri".to_string(),
    })?;
    let path = crate::antigravity_rpc::contract::fs::PathFromURIStringAndFS(uri_val, None)
        .map_err(|e| PortError {
            message: format!("failed to get local path for worktree: {}", e),
        })?;
    let local_path = path.LocalPath().map_err(|e| PortError {
        message: format!("failed to get local path for worktree: {}", e),
    })?;
    let diff = crate::antigravity_rpc::contract::git_utils::GenerateGitWorktreeDiff(local_path)
        .map_err(|e| PortError {
            message: format!("{}", e),
        })?;
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetWorktreeDiffResponse {
            diff_patch: Some(serde_json::Value::String(diff)),
            summary: None,
        },
    )
}
