fn send_all_queued_messages(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SendAllQueuedMessagesRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SendAllQueuedMessagesResponse, PortError>
{
    Err(PortError {
        message: "deprecated".to_string(),
    })
}
