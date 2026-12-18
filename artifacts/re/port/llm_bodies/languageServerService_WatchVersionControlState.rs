fn watch_version_control_state(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::WatchVersionControlStateRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::WatchVersionControlStateResponse,
    PortError,
> {
    let uri = match request.workspace_uri {
        Some(ref v) => match v.as_str() {
            Some(s) => s.to_string(),
            None => {
                return Err(PortError {
                    message: "invalid_argument: workspace_uri is required".to_string(),
                });
            }
        },
        None => {
            return Err(PortError {
                message: "invalid_argument: workspace_uri is required".to_string(),
            });
        }
    };
    if uri.is_empty() {
        return Err(PortError {
            message: "invalid_argument: workspace_uri is required".to_string(),
        });
    }
    Ok(WatchVersionControlStateResponse { state: None })
}
