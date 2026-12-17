fn start_battle_mode(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::StartBattleModeRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::StartBattleModeResponse, PortError> {
    for path in &request.agent_paths {
        println!("Received StartBattleModeRequest: {}", path);
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::StartBattleModeResponse {
            children_conversation_ids: Vec::new(),
            start_step_index: None,
        },
    )
}
