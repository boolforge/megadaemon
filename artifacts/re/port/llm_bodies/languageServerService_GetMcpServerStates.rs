fn get_mcp_server_states(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetMcpServerStatesRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetMcpServerStatesResponse, PortError>
{
    Ok {
        states: vec![],
        is_loading: None,
    }
}
