fn create_directory(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CreateDirectoryRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CreateDirectoryResponse, PortError> {
    let uri = request
        .uri
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .ok_or_else(|| PortError {
            message: "failed to parse uri".to_string(),
        })?;
    let path = crate::antigravity_rpc::contract::fs::PathFromURIStringAndFS(&uri, &self.fs)
        .map_err(|e| PortError {
            message: format!("failed to parse uri: {}", e),
        })?;
    path.MkdirAll().map_err(|e| PortError {
        message: format!("failed to create directory: {}", e),
    })?;
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::CreateDirectoryResponse {})
}
