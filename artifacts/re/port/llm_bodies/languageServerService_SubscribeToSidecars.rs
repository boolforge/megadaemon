fn subscribe_to_sidecars(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SubscribeToSidecarsRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SubscribeToSidecarsResponse, PortError>
{
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::SubscribeToSidecarsResponse {
            sidecars: Vec::new(),
        },
    )
}
