fn record_sidecar_event(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::RecordSidecarEventRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RecordSidecarEventResponse, PortError>
{
    Err(PortError {
        message: "failed to record sidecar event".to_string(),
    })
}
