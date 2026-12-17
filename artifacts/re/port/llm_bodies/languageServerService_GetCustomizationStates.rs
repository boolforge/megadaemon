fn get_customization_states(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetCustomizationStatesRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetCustomizationStatesResponse,
    PortError,
> {
    Ok(GetCustomizationStatesResponse { states: vec![] })
}
