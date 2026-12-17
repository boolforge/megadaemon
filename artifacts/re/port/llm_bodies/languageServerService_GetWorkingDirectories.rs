fn get_working_directories(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkingDirectoriesRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkingDirectoriesResponse, PortError>
{
    let mut directories = Vec::new();
    directories.push(serde_json::Value::String("@".to_string()));
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkingDirectoriesResponse {
            directories,
        },
    )
}
