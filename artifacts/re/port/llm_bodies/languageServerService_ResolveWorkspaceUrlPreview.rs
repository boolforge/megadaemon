fn resolve_workspace_url_preview(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ResolveWorkspaceUrlPreviewRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::ResolveWorkspaceUrlPreviewResponse,
    PortError,
> {
    let url = request
        .url
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    if url.is_empty() {
        return Err(PortError {
            message: "URL cannot be empty".to_string(),
        });
    }
    Ok(ResolveWorkspaceUrlPreviewResponse {
        title: Some(serde_json::Value::String(url)),
        resource_type: Some(1),
    })
}
