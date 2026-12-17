fn get_sidecar_events(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarEventsRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarEventsResponse, PortError> {
    Err(PortError {
        message: "failed to get sidecar events".to_string(),
    })
}
