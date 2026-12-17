fn get_model_statuses(
    &self,
    request: crate::antigravity_rpc::contract::exa_api_server_pb::GetModelStatusesRequest,
) -> Result<crate::antigravity_rpc::contract::exa_api_server_pb::GetModelStatusesResponse, PortError>
{
    Ok(
        crate::antigravity_rpc::contract::exa_api_server_pb::GetModelStatusesResponse {
            model_status_infos: Vec::new(),
        },
    )
}
