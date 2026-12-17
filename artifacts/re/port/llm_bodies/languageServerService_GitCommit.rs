fn git_commit(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GitCommitRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GitCommitResponse, PortError> {
    if request
        .message
        .as_ref()
        .map_or(true, |v| v.as_str().map_or(false, |s| s.is_empty()))
    {
        return Err(PortError {
            message: "message is required".to_string(),
        });
    }
    Err(PortError {
        message: "not implemented".to_string(),
    })
}
