fn get_all_workflows(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetAllWorkflowsRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetAllWorkflowsResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetAllWorkflowsResponse {
            workflows: Vec::new(),
        },
    )
}
