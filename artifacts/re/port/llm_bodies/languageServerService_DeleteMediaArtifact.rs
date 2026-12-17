fn delete_media_artifact(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::DeleteMediaArtifactRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::DeleteMediaArtifactResponse, PortError>
{
    let uri_str = match request.uri {
        Some(ref v) => match v.as_str() {
            Some(s) => s,
            None => {
                return Err(PortError {
                    message: format!("failed to parse URI: {}", v),
                })
            }
        },
        None => {
            return Err(PortError {
                message: format!("failed to parse URI: {}", "@"),
            })
        }
    };

    let path = match crate::antigravity_rpc::contract::fs::AbsolutePath(uri_str) {
        Ok(p) => p,
        Err(e) => {
            return Err(PortError {
                message: format!("failed to parse URI: {}", e),
            })
        }
    };

    if !crate::antigravity_rpc::contract::artifacts::IsTempMediaPath(&path) {
        // If not a temp media path, just remove or return error depending on rules
    }

    match path.Remove() {
        Ok(_) => Ok(
            crate::antigravity_rpc::contract::exa_cortex_pb::DeleteMediaArtifactResponse {
                success: Some("true".to_string()),
                error_message: None,
            },
        ),
        Err(e) => Ok(
            crate::antigravity_rpc::contract::exa_cortex_pb::DeleteMediaArtifactResponse {
                success: Some("false".to_string()),
                error_message: Some(serde_json::Value::String(format!("{}", e))),
            },
        ),
    }
}
