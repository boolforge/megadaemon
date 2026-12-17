fn checkout_commit(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CheckoutCommitRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CheckoutCommitResponse, PortError> {
    let commit_id = request
        .commit_id
        .as_ref()
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if commit_id.is_empty() {
        return Err(PortError {
            message: "commit_id is required".to_string(),
        });
    }
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::CheckoutCommitResponse {})
}
