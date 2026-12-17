fn fetch_user_info(&self, request: crate::antigravity_rpc::contract::genai::FetchUserInfoRequest) -> Result<crate::antigravity_rpc::contract::genai::FetchUserInfoResponse, PortError> {

Ok {
    let tag = serde_json::Value::String("0".to_string());
    Ok(FetchUserInfoResponse {
        user_settings: None,
        user_tags: vec![tag],
        region_code: None,
    })
}
}
