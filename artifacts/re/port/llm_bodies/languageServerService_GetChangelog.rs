fn get_changelog(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetChangelogRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetChangelogResponse, PortError> {
    let version = request
        .version
        .as_ref()
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let parsed =
        crate::antigravity_rpc::contract::exa_cortex_pb::parse_version(version).map_err(|e| {
            PortError {
                message: e.to_string(),
            }
        })?;
    let base_dir =
        crate::antigravity_rpc::contract::exa_cortex_pb::changelog_base_dir().map_err(|e| {
            PortError {
                message: e.to_string(),
            }
        })?;
    let filename = format!("changelog_{}.{}.md", parsed.0, parsed.1);
    let path = std::path::Path::new(&base_dir).join(filename);
    let path_str = path.to_str().ok_or_else(|| PortError {
        message: "failed to convert path to string".to_string(),
    })?;
    if !std::path::Path::new(path_str).exists() {
        let download_url = format!(
            "https://storage.googleapis.com/exa-downloads/changelogs/changelog_{}.{}.md",
            parsed.0, parsed.1
        );
        let content = crate::antigravity_rpc::contract::exa_cortex_pb::download_file(&download_url)
            .map_err(|e| PortError {
                message: e.to_string(),
            })?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| PortError {
                message: e.to_string(),
            })?;
        }
        std::fs::write(&path, content).map_err(|e| PortError {
            message: e.to_string(),
        })?;
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetChangelogResponse {
            path: Some(serde_json::Value::String(path_str.to_string())),
        },
    )
}
