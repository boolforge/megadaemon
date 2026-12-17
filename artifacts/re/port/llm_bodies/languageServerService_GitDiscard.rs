fn git_discard(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GitDiscardRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GitDiscardResponse, PortError> {
    let uris = &request.uris;
    if uris.is_empty() {
        return Err(PortError {
            message: "uris list is required".to_string(),
        });
    }
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::GitDiscardResponse {})
}
