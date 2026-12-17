fn get_standalone_dir(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetStandaloneDirRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetStandaloneDirResponse, PortError> {
    Err(PortError {
        message: "failed to get app data dir".to_string(),
    })
}
