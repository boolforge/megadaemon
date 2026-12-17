fn get_version_control_state(
    &self,
    request: crate::antigravity_rpc::contract::antigravity_localharness::GetVersionControlStateRequest,
) -> Result<
    crate::antigravity_rpc::contract::antigravity_localharness::GetVersionControlStateResponse,
    PortError,
> {
    Ok(GetVersionControlStateResponse {
        state: Some(serde_json::json!({
            "status": "0"
        })),
    })
}
