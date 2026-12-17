fn stat_uri(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::StatUriRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::StatUriResponse, PortError> {
    Err(PortError {
        message: "failed to stat uri".to_string(),
    })
}
