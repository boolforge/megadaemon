fn get_turn_diff(
    &self,
    request: crate::antigravity_rpc::contract::antigravity_localharness::GetTurnDiffRequest,
) -> Result<
    crate::antigravity_rpc::contract::antigravity_localharness::GetTurnDiffResponse,
    PortError,
> {
    let conv_id = request
        .conversation_id
        .as_ref()
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let backend = self
        .router
        .backend_for_conversation(conv_id)
        .map_err(|e| PortError {
            message: e.to_string(),
        })?;
    backend.get_turn_diff(request)
}
