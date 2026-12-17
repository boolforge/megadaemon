fn send_user_cascade_message(
    &self,
    request: crate::antigravity_rpc::contract::antigravity_localharness::SendUserCascadeMessageRequest,
) -> Result<
    crate::antigravity_rpc::contract::antigravity_localharness::SendUserCascadeMessageResponse,
    PortError,
> {
    Err(PortError {
        message: format!("Received SendUserCascadeMessageRequest: {:?}", request),
    })
}
