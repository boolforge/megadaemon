fn list_context_providers(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::ListContextProvidersRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::ListContextProvidersResponse, PortError>
{
    let mut response =
        crate::antigravity_rpc::contract::exa_cortex_pb::ListContextProvidersResponse::default();
    self.ensurePluginsWatcher()?;
    response.providers = self.discoverContextProviders()?;
    Ok(response)
}
