fn repo_amend(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::RepoAmendRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RepoAmendResponse, PortError> {
    Err(PortError {
        message: "Repo is not supported on this platform".to_string(),
    })
}
