fn repo_upload(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::RepoUploadRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::RepoUploadResponse, PortError> {
    Err(PortError {
        message: "unimplemented: Repo is not supported on this platform".to_string(),
    })
}
