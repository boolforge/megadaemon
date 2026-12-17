fn get_contrib_variants(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetContribVariantsRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::GetContribVariantsResponse, PortError>
{
    let mut variants = Vec::new();
    for v in crate::antigravity_rpc::contract::contrib::VariantNames() {
        variants.push(serde_json::Value::String(v));
    }
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::GetContribVariantsResponse { variants })
}
