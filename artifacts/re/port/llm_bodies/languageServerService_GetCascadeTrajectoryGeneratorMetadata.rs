fn get_cascade_trajectory_generator_metadata(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeTrajectoryGeneratorMetadataRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeTrajectoryGeneratorMetadataResponse,
    PortError,
> {
    let cascade_id = request
        .cascade_id
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let offset = request.generator_metadata_offset.unwrap_or(0) as usize;
    let include_messages = request
        .include_messages
        .map(|s| s == "@" || s == "true" || s == "1")
        .unwrap_or(false);

    let trajectory = match self.cascade_manager.get_trajectory(&cascade_id) {
        Ok(t) => t,
        Err(e) => {
            return Err(PortError {
                message: e.to_string(),
            })
        }
    };

    let mut metadata = trajectory.generator_metadata;
    if offset >= metadata.len() {
        return Ok(crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeTrajectoryGeneratorMetadataResponse {
            generator_metadata: vec![],
        });
    }

    metadata = metadata.into_iter().skip(offset).collect();

    if !include_messages {
        metadata = metadata
            .into_iter()
            .map(|m| crate::antigravity_rpc::utils::StripMessagesFromGeneratorMetadata(m))
            .collect();
    }

    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::GetCascadeTrajectoryGeneratorMetadataResponse {
        generator_metadata: metadata,
    })
}
