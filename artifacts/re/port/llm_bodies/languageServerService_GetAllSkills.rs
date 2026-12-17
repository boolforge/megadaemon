fn get_all_skills(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetAllSkillsRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetAllSkillsResponse, PortError> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::GetAllSkillsResponse { skills: vec![] })
}
