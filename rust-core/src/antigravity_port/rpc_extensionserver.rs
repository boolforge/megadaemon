//! The RPCs of the service `ExtensionServerService` of the original that the parasite
//! ported: the bodies were written by a free external LLM from the machine
//! code of the original (the spec of every handler).
//!
//! Rust allows only ONE impl of a trait for a type (E0119), so this module
//! holds the single block of the service of the original.

use crate::antigravity_rpc::PortError;

use super::engine::Engine;

impl crate::antigravity_rpc::ExtensionServerService for Engine {
    fn heartbeat(
        &self,
        request: crate::antigravity_rpc::contract::exa_extension_server_pb::HeartbeatRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_extension_server_pb::HeartbeatResponse,
        PortError,
    > {
        Engine::heartbeat(self, request)
    }
    fn send_terminal_input(
        &self,
        request: crate::antigravity_rpc::contract::exa_extension_server_pb::SendTerminalInputRequest,
    ) -> Result<
        crate::antigravity_rpc::contract::exa_extension_server_pb::SendTerminalInputResponse,
        PortError,
    > {
        Engine::send_terminal_input(self, request)
    }
}
