fn jj_sync(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::JjSyncRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::JjSyncResponse, PortError> {
    Err(PortError {
        message: "unimplemented: jj is not supported on this platform".to_string(),
    })
}
