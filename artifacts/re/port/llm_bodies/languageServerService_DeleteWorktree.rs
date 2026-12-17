fn delete_worktree(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::DeleteWorktreeRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::DeleteWorktreeResponse, PortError> {
    let worktree_dir_uri = request
        .worktree_dir_uri
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let repo_uri = request
        .repo_uri
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let path =
        match crate::antigravity_rpc::contract::fs::PathFromURIStringAndFS(&worktree_dir_uri, None)
        {
            Ok(p) => p,
            Err(e) => {
                return Err(PortError {
                    message: format!("failed to parse worktree dir uri: {}", e),
                });
            }
        };
    let local_path = path.LocalPath();
    let ws_uri = self.canonicalWorkspaceURI(&repo_uri);
    self.terminal_manager.CloseAllForWorkspace(&ws_uri);
    if let Err(e) =
        crate::antigravity_rpc::contract::git_utils::RemoveWorktree(&ws_uri, &local_path)
    {
        return Ok(
            crate::antigravity_rpc::contract::exa_cortex_pb::DeleteWorktreeResponse {
                success: Some(false),
                error_message: Some(serde_json::Value::String(e.to_string())),
            },
        );
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::DeleteWorktreeResponse {
            success: Some(true),
            error_message: None,
        },
    )
}
