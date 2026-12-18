fn get_mcp_server_states(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetMcpServerStatesRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetMcpServerStatesResponse, PortError>
{
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::GetMcpServerStatesResponse {
        states: vec![],
        is_loading: None,
    })
}
