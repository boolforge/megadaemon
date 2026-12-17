fn start_cascade(
    &self,
    request: crate::antigravity_rpc::contract::antigravity_localharness::StartCascadeRequest,
) -> Result<
    crate::antigravity_rpc::contract::antigravity_localharness::StartCascadeResponse,
    PortError,
> {
    Err(PortError {
        message: format!("Received StartCascadeRequest: %v", request),
    })
}
