fn save_media_as_artifact(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::SaveMediaAsArtifactRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::SaveMediaAsArtifactResponse, PortError>
{
    Err(PortError {
        message: "attaching by local path is not allowed over remote control".to_string(),
    })
}
