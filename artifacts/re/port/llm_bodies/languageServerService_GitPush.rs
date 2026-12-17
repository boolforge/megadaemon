fn git_push(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GitPushRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GitPushResponse, PortError> {
    let driver = self.git_driver_for_workspace(request.workspace_uri.clone())?;
    let res = driver.push()?;
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GitPushResponse {
            review_url: res.review_url,
            remote_kind: res.remote_kind,
            transport: res.transport,
            push_mode: res.push_mode,
        },
    )
}
