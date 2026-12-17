fn complete_mcp_o_auth(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CompleteMcpOAuthRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CompleteMcpOAuthResponse, PortError> {
    Err(PortError {
        message: "mcp manager not initialized".to_string(),
    })
}
