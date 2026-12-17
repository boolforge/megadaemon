fn get_unleash_data(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetUnleashDataRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetUnleashDataResponse, PortError> {
    let metadata = crate::third_party::jetski::language_server::metadata_provider::metadata_provider::get_metadata(request.metadata.clone());
    let unleash_wrapper_factory =
        crate::third_party::jetski::unleash::unleash::UnleashWrapperFactory {};
    let unleash_wrapper = unleash_wrapper_factory.new_unleash_wrapper();
    let experiment_config = unleash_wrapper.get_experiment_config();
    Ok(GetUnleashDataResponse {
        context: metadata,
        experiment_config: Some(experiment_config),
    })
}
