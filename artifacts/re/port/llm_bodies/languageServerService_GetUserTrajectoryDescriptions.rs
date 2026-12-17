fn get_user_trajectory_descriptions(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetUserTrajectoryDescriptionsRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetUserTrajectoryDescriptionsResponse,
    PortError,
> {
    let manager = self.get_implicit_trajectory_manager();
    let Some(workspace_id) = &self.workspace_id else {
        return Err(PortError {
            message: "failed to get trajectory key to id map".to_string(),
        });
    };
    let key_to_id = manager
        .get_user_trajectory_key_to_id_map(workspace_id)
        .map_err(|_| PortError {
            message: "failed to get trajectory key to id map".to_string(),
        })?;
    let active_trajectories = manager.get_active_trajectories_by_workspace(workspace_id);
    let mut trajectories = Vec::new();
    for traj in active_trajectories {
        let mut obj = serde_json::Map::new();
        let cascade_id = traj.cascade_id();
        let trajectory_id = traj.trajectory_id();
        obj.insert("id".to_string(), serde_json::Value::String(trajectory_id));
        obj.insert(
            "cascadeId".to_string(),
            serde_json::Value::String(cascade_id),
        );
        if let Some(key) = key_to_id.get(&trajectory_id) {
            obj.insert("key".to_string(), serde_json::Value::String(key.clone()));
        }
        trajectories.push(serde_json::Value::Object(obj));
    }
    Ok(GetUserTrajectoryDescriptionsResponse { trajectories })
}
