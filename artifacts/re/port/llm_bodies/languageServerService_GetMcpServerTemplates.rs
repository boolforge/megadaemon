fn get_mcp_server_templates(
    &self,
    request: crate::antigravity_rpc::contract::exa_api_server_pb::GetMcpServerTemplatesRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_api_server_pb::GetMcpServerTemplatesResponse,
    PortError,
> {
    Ok(
        crate::antigravity_rpc::contract::exa_api_server_pb::GetMcpServerTemplatesResponse {
            templates: Vec::new(),
        },
    )
}
