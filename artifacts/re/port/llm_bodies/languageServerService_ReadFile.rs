fn read_file(
    &self,
    request: crate::antigravity_rpc::contract::antigravity_localharness::ReadFileRequest,
) -> Result<crate::antigravity_rpc::contract::antigravity_localharness::ReadFileResponse, PortError>
{
    let path = request
        .path
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let file_size_limit: i64 = 20 * 1024 * 1024;
    let path_obj = match google3::third_party::jetski::fs::fs::PathFromURIStringAndFS(&path) {
        Ok(p) => p,
        Err(e) => {
            return Err(PortError {
                message: format!("{}", e),
            })
        }
    };
    let stat_result = path_obj.Stat();
    let size = match stat_result {
        Ok(s) => s,
        Err(e) => {
            return Err(PortError {
                message: format!("{}", e),
            })
        }
    };
    if size > file_size_limit {
        let size_mb = size / (1024 * 1024);
        return Err(PortError {
            message: format!("file size ({} MB) exceeds 20MB display limit", size_mb),
        });
    }
    let content_bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) => {
            return Err(PortError {
                message: format!("{}", e),
            })
        }
    };
    Ok(ReadFileResponse {
        content: Some(serde_json::Value::String(base64::encode(&content_bytes))),
        truncated: Some("false".to_string()),
    })
}
