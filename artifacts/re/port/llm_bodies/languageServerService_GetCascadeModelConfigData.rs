fn get_cascade_model_config_data(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeModelConfigDataRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::CascadeModelConfigData, PortError> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::CascadeModelConfigData {
            client_model_configs: Vec::new(),
            client_model_sorts: Vec::new(),
            default_override_model_config: None,
            battle_mode_model_configs: Vec::new(),
            battle_mode_model_sorts: Vec::new(),
            error_message: None,
        },
    )
}
