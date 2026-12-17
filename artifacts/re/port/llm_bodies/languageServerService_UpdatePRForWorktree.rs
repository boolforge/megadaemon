fn update_p_r_for_worktree(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::UpdatePRForWorktreeRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::UpdatePRForWorktreeResponse, PortError>
{
    let _ = request;
    Err(PortError {
        message: "failed to update pull request".to_string(),
    })
}
