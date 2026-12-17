fn get_sidecar_logs(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarLogsRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarLogsResponse, PortError> {
    Err(PortError {
        message: "sidecar manager not initialized".to_string(),
    })
}
