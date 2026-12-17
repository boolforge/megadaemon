fn discard_file_changes(&self, request: crate::antigravity_rpc::contract::exa_cortex_pb::DiscardFileChangesRequest) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::DiscardFileChangesResponse, PortError> {

if request.uris.is_empty() {
    return Err(PortError {
        message: "uris list is required".to_string(),
    });
}
Ok(crate::antigravity_rpc::contract::exa_cortex_pb::DiscardFileChangesResponse {})
}
}
