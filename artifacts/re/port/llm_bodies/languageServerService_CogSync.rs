fn cog_sync(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CogSyncRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CogSyncResponse, PortError> {
    Err(PortError {
        message: "unimplemented: Cog is not supported on this platform".to_string(),
    })
}
