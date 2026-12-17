fn get_cascade_trajectory_steps(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeTrajectoryStepsRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeTrajectoryStepsResponse,
    PortError,
> {
    let _ = request;
    Err(PortError {
        message: "@".to_string(),
    })
}
