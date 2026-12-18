fn cog_upload(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CogUploadRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CogUploadResponse, PortError> {
    Err(PortError {
        message: "unimplemented: Cog is not supported on this platform".to_string(),
    })
}
