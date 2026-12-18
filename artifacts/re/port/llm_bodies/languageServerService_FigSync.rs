fn fig_sync(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::FigSyncRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::FigSyncResponse, PortError> {
    Err(PortError {
        message: "unimplemented: Fig is not supported on this platform".to_string(),
    })
}
