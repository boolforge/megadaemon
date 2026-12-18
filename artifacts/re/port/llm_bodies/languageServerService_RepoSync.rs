fn repo_sync(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::RepoSyncRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RepoSyncResponse, PortError> {
    Err(PortError {
        message: "unimplemented: Repo is not supported on this platform".to_string(),
    })
}
