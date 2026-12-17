fn revert_to_cascade_step(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::RevertToCascadeStepRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RevertToCascadeStepResponse, PortError>
{
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::RevertToCascadeStepResponse {
            metadata:
                crate::antigravity_rpc::contract::exa_cortex_pb::metadata_provider::GetMetadata(),
        },
    )
}
