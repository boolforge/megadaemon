fn skip_onboarding(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SkipOnboardingRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SkipOnboardingResponse, PortError> {
    Err(PortError {
        message: "SkipOnboarding is deprecated and no longer supported".to_string(),
    })
}
