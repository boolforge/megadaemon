fn list_licenses(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ListLicensesRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ListLicensesResponse, PortError> {
    Err(PortError {
        message: format!("failed to fetch licenses: {}", "not implemented"),
    })
}
