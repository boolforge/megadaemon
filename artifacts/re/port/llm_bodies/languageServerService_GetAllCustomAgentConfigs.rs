fn get_all_custom_agent_configs(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetAllCustomAgentConfigsRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetAllCustomAgentConfigsResponse,
    PortError,
> {
    Err(PortError {
        message: "deprecated".to_string(),
    })
}
