fn generate_commit_message(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GenerateCommitMessageRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GenerateCommitMessageResponse, PortError>
{
    let repo_root = request
        .repo_root
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "0".to_string());
    let delta = self.get_git_root_file_delta(repo_root)?;
    let metadata =
        crate::antigravity_rpc::contract::metadata_provider::get_metadata(request.metadata)?;
    let commit_message =
        crate::antigravity_rpc::contract::commit_messages::generate_commit_message(
            delta,
            metadata,
            request.plan_info,
        )?;
    Ok(GenerateCommitMessageResponse {
        commit_message: Some(serde_json::json!(commit_message)),
    })
}
