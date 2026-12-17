fn get_repo_infos(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetRepoInfosRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetRepoInfosResponse, PortError> {
    let mut repos = Vec::new();
    for uri in &request.repo_uris {
        if let Some(uri_str) = uri.as_str() {
            repos.push(serde_json::json!({
                "uri": uri_str,
                "exists": true
            }));
        }
    }
    Ok(GetRepoInfosResponse { repos })
}
