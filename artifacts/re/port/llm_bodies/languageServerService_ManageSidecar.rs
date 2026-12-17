fn manage_sidecar(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ManageSidecarRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ManageSidecarResponse, PortError> {
    Err(PortError {
        message: "failed to disable sidecar".to_string(),
    })
}
