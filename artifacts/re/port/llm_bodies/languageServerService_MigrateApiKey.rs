fn migrate_api_key(
    &self,
    request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::MigrateApiKeyRequest,
) -> Result<
    crate::antigravity_rpc::contract::google_cloud_aiplatform_master::MigrateApiKeyResponse,
    PortError,
> {
    Ok(MigrateApiKeyResponse {
        session_token: Some(serde_json::Value::String("8".to_string())),
    })
}
