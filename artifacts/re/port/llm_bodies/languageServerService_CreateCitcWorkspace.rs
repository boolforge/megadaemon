fn create_citc_workspace(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CreateCitcWorkspaceRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CreateCitcWorkspaceResponse, PortError>
{
    Err(PortError {
        message: "CreateCitcWorkspace is not available in external builds".to_string(),
    })
}
