fn list_sidecar_log_files(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ListSidecarLogFilesRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ListSidecarLogFilesResponse, PortError>
{
    let sidecar_id = request
        .sidecar_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    Err(PortError {
        message: format!("failed to list sidecar log files: @"),
    })
}
