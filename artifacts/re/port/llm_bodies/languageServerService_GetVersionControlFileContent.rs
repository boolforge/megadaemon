fn get_version_control_file_content(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetVersionControlFileContentRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetVersionControlFileContentResponse,
    PortError,
> {
    let uri = request
        .uri
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let commit_id = request
        .commit_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let staged = request.staged.unwrap_or_default();

    let path = match crate::third_party::jetski::fs::fs::PathFromURIStringAndFS(&uri, &self.fs) {
        Ok(p) => p,
        Err(e) => {
            return Err(PortError {
                message: e.to_string(),
            })
        }
    };

    let repo_root = match crate::third_party::jetski::vcs::vcs::GetVcsAndRepoRootFromPath(&path) {
        Ok((_, r)) => r,
        Err(e) => {
            return Err(PortError {
                message: e.to_string(),
            })
        }
    };

    let driver = crate::third_party::jetski::language_server::vcsdriver::GitDriver::new(repo_root);
    let content_bytes = match driver.ReadFileAtCommit(&path, &commit_id, staged) {
        Ok(b) => b,
        Err(e) => {
            return Err(PortError {
                message: e.to_string(),
            })
        }
    };

    Ok(GetVersionControlFileContentResponse {
        content: Some(serde_json::Value::String(
            String::from_utf8_lossy(&content_bytes).to_string(),
        )),
    })
}
