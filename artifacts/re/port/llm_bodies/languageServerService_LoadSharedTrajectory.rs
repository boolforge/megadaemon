fn load_shared_trajectory(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::LoadSharedTrajectoryRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::LoadSharedTrajectoryResponse, PortError>
{
    let path = request
        .path
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .ok_or_else(|| PortError {
            message: "invalid_argument: path is required".to_string(),
        })?;

    if path.is_empty() {
        return Err(PortError {
            message: "path is required".to_string(),
        });
    }

    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::LoadSharedTrajectoryResponse {
            cascade_id: Some(serde_json::Value::String(path)),
        },
    )
}
