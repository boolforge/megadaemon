fn search_context(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SearchContextRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SearchContextResponse, PortError> {
    let provider_id = match request.provider_id {
        Some(val) => match val.as_str() {
            Some(s) => s.to_string(),
            None => {
                return Err(PortError {
                    message: "invalid_argument: provider_id is required".to_string(),
                })
            }
        },
        None => {
            return Err(PortError {
                message: "invalid_argument: provider_id is required".to_string(),
            })
        }
    };
    if provider_id.is_empty() {
        return Err(PortError {
            message: "invalid_argument: provider_id is required".to_string(),
        });
    }
    Err(PortError {
        message: "invalid_argument: provider_id is required".to_string(),
    })
}
