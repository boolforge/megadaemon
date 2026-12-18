fn get_revert_preview(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetRevertPreviewRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetRevertPreviewResponse, PortError> {
    let cascade_id = request
        .cascade_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PortError {
            message: "invalid_argument: cascade_id is required".to_string(),
        })?;

    Err(PortError {
        message: format!("cascade_id is required: @"),
    })
}
