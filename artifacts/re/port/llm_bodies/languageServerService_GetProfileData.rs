fn get_profile_data(
    &self,
    request: crate::antigravity_rpc::contract::google_cloud_aiplatform_master::GetProfileDataRequest,
) -> Result<
    crate::antigravity_rpc::contract::google_cloud_aiplatform_master::GetProfileDataResponse,
    PortError,
> {
    Ok(GetProfileDataResponse {
        profile_picture_url: Some(serde_json::Value::String("8".to_string())),
    })
}
