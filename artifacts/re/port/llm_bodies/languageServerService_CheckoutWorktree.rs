fn checkout_worktree(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CheckoutWorktreeRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CheckoutWorktreeResponse, PortError> {
    let worktree_uri = match request.worktree_dir_uri {
        Some(ref v) => match v.as_str() {
            Some(s) => s,
            None => {
                return Err(PortError {
                    message: format!("failed to parse worktree dir uri: {}", v),
                })
            }
        },
        None => {
            return Err(PortError {
                message: format!(
                    "failed to parse worktree dir uri: {}",
                    serde_json::Value::Null
                ),
            })
        }
    };
    Ok(CheckoutWorktreeResponse {
        success: None,
        error_message: None,
        summary: None,
        diff_patch: None,
    })
}
