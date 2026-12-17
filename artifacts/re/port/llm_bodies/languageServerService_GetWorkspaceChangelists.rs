fn get_workspace_changelists(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkspaceChangelistsRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkspaceChangelistsResponse,
    PortError,
> {
    let mut workspaces = Vec::new();
    for uri in request.workspace_uris {
        if let Some(s) = uri.as_str() {
            let mut resolved = s.to_string();
            if resolved.starts_with('@') {
                // resolveWorkspaceURI logic placeholder or pass through
            }
            workspaces.push(serde_json::json!({
                "uri": resolved,
            }));
        }
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetWorkspaceChangelistsResponse {
            workspaces,
        },
    )
}
