fn delete_file_or_directory(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::DeleteFileOrDirectoryRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::DeleteFileOrDirectoryResponse, PortError>
{
    let uri = request
        .uri
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .ok_or_else(|| PortError {
            message: "failed to parse uri".to_string(),
        })?;

    let path = crate::antigravity_rpc::contract::fs::PathFromURIStringAndFS(&uri).map_err(|e| {
        PortError {
            message: format!("failed to parse uri: {}", e),
        }
    })?;

    path.RemoveAll().map_err(|e| PortError {
        message: format!("failed to delete file or directory ({})", e),
    })?;

    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::DeleteFileOrDirectoryResponse {})
}
