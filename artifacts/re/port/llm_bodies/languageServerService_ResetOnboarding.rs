fn reset_onboarding(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ResetOnboardingRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ResetOnboardingResponse, PortError> {
    Err(PortError {
        message: "ResetOnboarding is deprecated and no longer supported".to_string(),
    })
}
