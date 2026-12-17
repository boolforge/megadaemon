fn stream_terminal_output(
    &self,
    request: crate::antigravity_rpc::contract::antigravity_localharness::StreamTerminalOutputRequest,
) -> Result<
    crate::antigravity_rpc::contract::antigravity_localharness::StreamTerminalOutputResponse,
    PortError,
> {
    let terminal_id = request
        .terminal_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .ok_or_else(|| PortError {
            message: "terminal_id is required".to_string(),
        })?;
    let _resume_offset = request.resume_offset.unwrap_or(0);
    Err(PortError {
        message: format!("terminal not found: {}", terminal_id),
    })
}
