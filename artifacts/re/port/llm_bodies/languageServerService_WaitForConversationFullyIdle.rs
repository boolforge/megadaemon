fn wait_for_conversation_fully_idle(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::WaitForConversationFullyIdleRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::WaitForConversationFullyIdleResponse,
    PortError,
> {
    if request.conversation_id.is_none() {
        return Err(PortError {
            message: "invalid_argument: conversation_id is required".to_string(),
        });
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::WaitForConversationFullyIdleResponse {
            timed_out: None,
        },
    )
}
