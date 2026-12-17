fn get_sidecars(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarsRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetSidecarsResponse, PortError> {
    Err(PortError {
        message: "sidecar manager not initialized".to_string(),
    })
}
