fn stream_cascade_summaries_reactive_updates(
    &self,
    request: crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesResponse,
    PortError,
> {
    Err(PortError {
        message: "Summaries reactive state is deprecated".to_string(),
    })
}
