fn send_terminal_input(
    &self,
    request: crate::antigravity_rpc::contract::exa_extension_server_pb::SendTerminalInputRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_extension_server_pb::SendTerminalInputResponse,
    PortError,
> {
    Err(PortError {
        message: "input_stream_id is required".to_string(),
    })
}
