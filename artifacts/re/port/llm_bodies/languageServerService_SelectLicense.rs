fn select_license(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SelectLicenseRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SelectLicenseResponse, PortError> {
    Err(PortError {
        message: format!(
            "failed to select license: {}",
            request.user_tier.unwrap_or_default()
        ),
    })
}
