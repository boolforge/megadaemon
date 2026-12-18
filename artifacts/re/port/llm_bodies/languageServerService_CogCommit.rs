fn cog_commit(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CogCommitRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CogCommitResponse, PortError> {
    Err(PortError {
        message: "unimplemented: Cog is not supported on this platform".to_string(),
    })
}
