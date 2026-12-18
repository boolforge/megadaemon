fn repo_commit(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::RepoCommitRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RepoCommitResponse, PortError> {
    Err(PortError {
        message: "unimplemented: Repo is not supported on this platform".to_string(),
    })
}
