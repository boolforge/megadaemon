fn get_local_user_info(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetLocalUserInfoRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetLocalUserInfoResponse, PortError> {
    let home_dir = crate::antigravity_rpc::fs::local::home_dir().map_err(|_| PortError {
        message: "failed to get home directory".to_string(),
    })?;
    let home_dir_uri = home_dir.uri();
    let username = crate::antigravity_rpc::language_server::local_username().ok();
    Ok(GetLocalUserInfoResponse {
        username,
        home_dir_uri: Some(serde_json::Value::String(home_dir_uri)),
        machine_type: None,
    })
}
