//! The parser of the bodies of the parasite.

use go_retool::wire;
use std::path::Path;

#[test]
fn the_body_of_a_formatted_candidate_is_parsed() {
    let text = "fn add_tracked_workspace(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::AddTrackedWorkspaceRequest,
) -> Result<crate::antigravity_rpc::contract::exa_cortex_pb::AddTrackedWorkspaceResponse, PortError>
{
    let _ = request;
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::AddTrackedWorkspaceResponse {})
}
";
    let body = wire::parse_body(text, Path::new("languageServerService_AddTrackedWorkspace.rs"))
        .expect("the body has to be parsed");
    assert_eq!(body.fn_name, "add_tracked_workspace");
    assert_eq!(
        body.request,
        "crate::antigravity_rpc::contract::exa_cortex_pb::AddTrackedWorkspaceRequest"
    );
    assert_eq!(
        body.response,
        "crate::antigravity_rpc::contract::exa_cortex_pb::AddTrackedWorkspaceResponse"
    );
    assert_eq!(body.service, "languageServerService");
    assert_eq!(body.method, "AddTrackedWorkspace");
}

#[test]
fn the_body_of_a_wrapped_signature_is_parsed() {
    let text = "fn check_dev_tools_active_port(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortResponse,
    PortError,
> {
    Ok(crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortResponse {})
}
";
    let body = wire::parse_body(text, Path::new("languageServerService_CheckDevToolsActivePort.rs"))
        .expect("the body has to be parsed");
    assert_eq!(body.fn_name, "check_dev_tools_active_port");
    assert_eq!(
        body.request,
        "crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortRequest"
    );
    assert_eq!(
        body.response,
        "crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortResponse"
    );
}
