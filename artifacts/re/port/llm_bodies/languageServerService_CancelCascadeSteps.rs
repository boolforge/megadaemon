fn cancel_cascade_steps(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CancelCascadeStepsRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CancelCascadeStepsResponse, PortError>
{
    Ok(&self.cancel_cascade_steps(&request)?)
}
