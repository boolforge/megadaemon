fn watch_directory(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::WatchDirectoryRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::WatchDirectoryResponse, PortError> {
    if request.uris.is_empty() {
        return Err(PortError {
            message: "no URIs provided to watch".to_string(),
        });
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::WatchDirectoryResponse {
            uri: request.uris,
        },
    )
}
