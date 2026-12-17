fn get_all_rules(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetAllRulesRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetAllRulesResponse, PortError> {
    let manager = self.create_customization_manager(&request);
    let rules = manager.get_rules_list(&request)?;
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::GetAllRulesResponse { memories: rules })
}
