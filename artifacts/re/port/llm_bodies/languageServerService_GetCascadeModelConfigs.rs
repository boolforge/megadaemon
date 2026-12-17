fn get_cascade_model_configs(
    &self,
    request: crate::antigravity_rpc::contract::exa_api_server_pb::GetCascadeModelConfigsRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_api_server_pb::GetCascadeModelConfigsResponse,
    PortError,
> {
    Ok(
        crate::antigravity_rpc::contract::exa_api_server_pb::GetCascadeModelConfigsResponse {
            client_model_configs: Vec::new(),
            client_model_sorts: Vec::new(),
            default_override_model_config: None,
        },
    )
}
