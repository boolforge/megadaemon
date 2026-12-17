fn get_user_memories(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetUserMemoriesRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetUserMemoriesResponse, PortError> {
    Err(PortError {
        message: "deprecated".to_string(),
    })
}
