fn create_debug_bundle(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CreateDebugBundleRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CreateDebugBundleResponse, PortError> {
    let now = chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();
    let bundle_name = format!("_debug_bundles/debug_bundle_{}.zip", now);
    Ok(CreateDebugBundleResponse {
        bundle_uri: Some(serde_json::json!(bundle_name)),
    })
}
