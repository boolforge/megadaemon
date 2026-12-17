fn get_debug_diagnostics(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetDebugDiagnosticsRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetDebugDiagnosticsResponse, PortError>
{
    Ok(GetDebugDiagnosticsResponse {
        language_server_diagnostics: None,
    })
}
