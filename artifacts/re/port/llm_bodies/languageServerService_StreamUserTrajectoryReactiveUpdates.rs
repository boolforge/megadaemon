fn stream_user_trajectory_reactive_updates(
    &self,
    request: crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_reactive_component_pb::StreamReactiveUpdatesResponse,
    PortError,
> {
    Err(PortError {
        message: "unimplemented: user trajectory reactive updates are deprecated".to_string(),
    })
}
