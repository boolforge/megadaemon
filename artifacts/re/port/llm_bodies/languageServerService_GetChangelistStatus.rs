fn get_changelist_status(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetChangelistStatusRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetChangelistStatusResponse, PortError>
{
    let _ = request;
    Err(PortError {
        message: "@".to_string(),
    })
}
