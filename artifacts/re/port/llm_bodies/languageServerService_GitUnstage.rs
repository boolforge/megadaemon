fn git_unstage(&self, request: crate::antigravity_rpc::contract::exa_cortex_pb::GitUnstageRequest) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GitUnstageResponse, PortError> {

if request.uris.is_empty() {
        return Err(PortError {
            message: "uris list is required".to_string(),
        });
    }
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::GitUnstageResponse {})
}
}
