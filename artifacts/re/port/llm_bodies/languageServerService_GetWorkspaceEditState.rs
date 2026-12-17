fn get_workspace_edit_state(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkspaceEditStateRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkspaceEditStateResponse, PortError>
{
    Ok(GetWorkspaceEditStateResponse {
        workspace_edits: Vec::new(),
    })
}
