fn search_drive_files(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SearchDriveFilesRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SearchDriveFilesResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::SearchDriveFilesResponse {
            files: Vec::new(),
        },
    )
}
