fn eliminate_battle_mode_arm(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::EliminateBattleModeArmRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::EliminateBattleModeArmResponse,
    PortError,
> {
    let id = request
        .eliminated_conversation_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PortError {
            message: "eliminated_conversation_id is required".to_string(),
        })?;
    Err(PortError {
        message: format!("eliminated_conversation_id is required: {}", id),
    })
}
