fn force_stop_cascade_tree(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ForceStopCascadeTreeRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ForceStopCascadeTreeResponse, PortError>
{
    Ok(ForceStopCascadeTreeResponse {
        stopped_conversation_ids: vec![],
    })
}
