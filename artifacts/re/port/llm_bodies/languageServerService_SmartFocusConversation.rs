fn smart_focus_conversation(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SmartFocusConversationRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::SmartFocusConversationResponse,
    PortError,
> {
    let _ = request;
    Err(PortError {
        message: "extension server client not available".to_string(),
    })
}
