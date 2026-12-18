fn get_conversation_metadata(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetConversationMetadataRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetConversationMetadataResponse,
    PortError,
> {
    let conversation_id = match request.conversation_id {
        Some(serde_json::Value::String(s)) => s,
        _ => {
            return Err(PortError {
                message: "invalid_argument: conversation_id is required".to_string(),
            })
        }
    };
    if conversation_id.is_empty() {
        return Err(PortError {
            message: "conversation_id is required".to_string(),
        });
    }
    Err(PortError {
        message: format!("conversation_id is required"),
    })
}
