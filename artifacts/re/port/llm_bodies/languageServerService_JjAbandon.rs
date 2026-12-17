fn jj_abandon(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::JjAbandonRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::JjAbandonResponse, PortError> {
    Err(PortError {
        message: "jj is not supported on this platform".to_string(),
    })
}
