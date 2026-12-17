fn get_revision_artifact(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetRevisionArtifactRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetRevisionArtifactResponse, PortError>
{
    let repo_path_uri = match request.repo_path_uri {
        Some(ref v) => match v.as_str() {
            Some(s) => s,
            None => {
                return Err(PortError {
                    message: "repo_path_uri is required".to_string(),
                })
            }
        },
        None => {
            return Err(PortError {
                message: "repo_path_uri is required".to_string(),
            })
        }
    };
    if repo_path_uri.is_empty() {
        return Err(PortError {
            message: "repo_path_uri is required".to_string(),
        });
    }
    let path =
        crate::antigravity_rpc::fs::PathFromURIStringAndFS(repo_path_uri, None).map_err(|e| {
            PortError {
                message: format!("the host failed to answer: {}", e),
            }
        })?;
    let repo = crate::antigravity_rpc::vcs::GetRepositoryForDir(&path).map_err(|e| PortError {
        message: format!("the host failed to answer: {}", e),
    })?;
    let base_commit = request
        .base_commit
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let patch = repo
        .GetPatchStringShellWithOptions(&base_commit, "@")
        .map_err(|e| PortError {
            message: format!("the host failed to answer: {}", e),
        })?;
    let stats =
        crate::antigravity_rpc::language_server::computePatchStats(&patch).map_err(|e| {
            PortError {
                message: format!("the host failed to answer: {}", e),
            }
        })?;
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetRevisionArtifactResponse {
            stats: Some(serde_json::to_value(stats).unwrap_or_default()),
            patch: Some(serde_json::Value::String(patch)),
        },
    )
}
