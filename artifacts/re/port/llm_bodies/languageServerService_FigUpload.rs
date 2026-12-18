fn fig_upload(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::FigUploadRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::FigUploadResponse, PortError> {
    Err(PortError {
        message: "unimplemented: Fig is not supported on this platform".to_string(),
    })
}
