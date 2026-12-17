fn should_enable_unleash(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ShouldEnableUnleashRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ShouldEnableUnleashResponse, PortError>
{
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::ShouldEnableUnleashResponse {
            should_enable: Some("0".to_string()),
        },
    )
}
