fn get_trajectory_file_diffs(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetTrajectoryFileDiffsRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetTrajectoryFileDiffsResponse,
    PortError,
> {
    let conversation_id = request
        .conversation_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let file_uris: Vec<String> = request
        .file_uris
        .into_iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect();
    Err(PortError {
        message: format!("trajectory not found for conversation {}", conversation_id),
    })
}
