fn resolve_context_uri(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ResolveContextUriRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ResolveContextUriResponse, PortError> {
    if request.uri.is_none() {
        return Err(PortError {
            message: "uri is required".to_string(),
        });
    }
    Ok(ResolveContextUriResponse {
        ok: Some("false".to_string()),
        reason: Some(serde_json::Value::String("uri is required".to_string())),
        item: None,
    })
}
