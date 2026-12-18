fn upload_to_drive(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::UploadToDriveRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::UploadToDriveResponse, PortError> {
    Err(PortError {
        message: "unimplemented: UploadToDrive is not available in external builds".to_string(),
    })
}
