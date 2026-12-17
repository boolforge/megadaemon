fn get_status(
    &self,
    request: crate::antigravity_rpc::contract::exa_api_server_pb::GetStatusRequest,
) -> Result<crate::antigravity_rpc::contract::exa_api_server_pb::GetStatusResponse, PortError> {
    let mut val = serde_json::Map::new();
    val.insert(
        "status".to_string(),
        serde_json::Value::String("0".to_string()),
    );
    Ok(
        crate::antigravity_rpc::contract::exa_api_server_pb::GetStatusResponse {
            status: Some(serde_json::Value::Object(val)),
        },
    )
}
