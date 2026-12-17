fn get_user_analytics_summary(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::GetUserAnalyticsSummaryRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::GetUserAnalyticsSummaryResponse,
    PortError,
> {
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::GetUserAnalyticsSummaryResponse {
            completion_statistics: None,
            completions_by_day: Vec::new(),
            completions_by_language: Vec::new(),
            chats_by_model: Vec::new(),
        },
    )
}
