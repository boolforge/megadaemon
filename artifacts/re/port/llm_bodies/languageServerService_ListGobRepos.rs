fn list_gob_repos(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ListGobReposRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ListGobReposResponse, PortError> {
    Err(PortError {
        message: "ListGobRepos is not supported in external builds".to_string(),
    })
}
