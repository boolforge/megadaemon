fn list_terminals(
    &self,
    request: crate::antigravity_rpc::contract::antigravity_localharness::ListTerminalsRequest,
) -> Result<
    crate::antigravity_rpc::contract::antigravity_localharness::ListTerminalsResponse,
    PortError,
> {
    let _ = request;
    Ok(
        crate::antigravity_rpc::contract::antigravity_localharness::ListTerminalsResponse {
            terminals: Vec::new(),
        },
    )
}
