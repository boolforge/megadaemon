fn get_user_trajectory_debug(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetUserTrajectoryDebugRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetUserTrajectoryDebugResponse,
    PortError,
> {
    Err(PortError {
        message: "trajectory manager not initialized".to_string(),
    })
}
