fn get_code_validation_states(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetCodeValidationStatesRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetCodeValidationStatesResponse,
    PortError,
> {
    let cascade_id = request
        .cascade_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .ok_or_else(|| PortError {
            message: "trajectory not found".to_string(),
        })?;
    Err(PortError {
        message: "trajectory not found".to_string(),
    })
}
