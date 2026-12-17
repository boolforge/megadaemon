fn setup_university_sandbox(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SetupUniversitySandboxRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::SetupUniversitySandboxResponse,
    PortError,
> {
    let base_dir = crate::antigravity_rpc::contract::exa_cortex_pb::universitySandboxDirectory()?;
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::SetupUniversitySandboxResponse {
            base_directory: Some(serde_json::Value::String(base_dir)),
        },
    )
}
