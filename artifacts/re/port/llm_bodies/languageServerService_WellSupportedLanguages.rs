fn well_supported_languages(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::WellSupportedLanguagesRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::WellSupportedLanguagesResponse,
    PortError,
> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::WellSupportedLanguagesResponse {
            languages: vec![],
        },
    )
}
