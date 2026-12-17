fn get_remote_control_info(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetRemoteControlInfoRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetRemoteControlInfoResponse, PortError>
{
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetRemoteControlInfoResponse {
            enabled: None,
            instance_id: None,
            companion_origin: None,
        },
    )
}
