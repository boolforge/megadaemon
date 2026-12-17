fn disconnect_mcp_o_auth(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::DisconnectMcpOAuthRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::DisconnectMcpOAuthResponse, PortError>
{
    Err(PortError {
        message: "mcp manager not initialized".to_string(),
    })
}
