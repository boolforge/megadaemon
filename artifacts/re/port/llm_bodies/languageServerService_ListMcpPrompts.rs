fn list_mcp_prompts(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ListMcpPromptsRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ListMcpPromptsResponse, PortError> {
    Err(PortError {
        message: "mcp manager not initialized".to_string(),
    })
}
