fn create_worktree(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CreateWorktreeRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CreateWorktreeResponse, PortError> {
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
