fn signal_executable_idle(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SignalExecutableIdleRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SignalExecutableIdleResponse, PortError>
{
    let conversation_id = match request.conversation_id {
        Some(serde_json::Value::String(s)) if !s.is_empty() => s,
        _ => {
            return Err(PortError {
                message: "invalid_argument: cascade_id is required".to_string(),
            })
        }
    };
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::SignalExecutableIdleResponse {})
}
