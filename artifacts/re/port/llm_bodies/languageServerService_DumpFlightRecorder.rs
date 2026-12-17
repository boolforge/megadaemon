fn dump_flight_recorder(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::DumpFlightRecorderRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::DumpFlightRecorderResponse, PortError>
{
    Err(PortError {
        message: "failed to dump flight recorder".to_string(),
    })
}
