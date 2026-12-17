fn request_agent_state_page_update(
    &self,
    request: serde_json::Value,
) -> Result<serde_json::Value, PortError> {
    Ok(serde_json::json!({}))
}
