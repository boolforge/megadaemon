fn set_user_info(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SetUserInfoRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SetUserInfoResponse, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::SetUserInfoResponse {
            user_settings: request.user_settings,
        },
    )
}
