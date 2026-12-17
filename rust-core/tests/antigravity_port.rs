//! The port of the original: the answers that the machine code of the
//! original gives, checked against the evidence that was recovered from it.
//!
//! The test does NOT compare code with code: it checks that the native port
//! answers, verbatim, what the original answers.  The strings come from the
//! binary of the original (the 181 MB of the engine of Antigravity), read by
//! `go2rust --decompile` with rizin.

use megadaemon_core::antigravity_rpc::{
    ContextProviderService, ExtensionServerService, LanguageServerService, PortError,
};

/// The original, with the default body of every method: the one that the
/// evidence of the original gives.
struct Original;

impl LanguageServerService for Original {}
impl ExtensionServerService for Original {}
impl ContextProviderService for Original {}

#[test]
fn a_refusal_answers_what_the_original_answers_verbatim() {
    let error: PortError = LanguageServerService::add_to_browser_whitelist(
        &Original,
        serde_json::Value::Null,
    )
    .unwrap_err();
    assert_eq!(error.message, "AddToBrowserWhitelist is not implemented");
}

#[test]
fn an_rpc_that_the_engine_does_not_serve_answers_what_its_stub_answers() {
    let error: PortError =
        ExtensionServerService::open_setting(&Original, serde_json::Value::Null).unwrap_err();
    assert_eq!(
        error.message,
        "method \"/exa.extension_server_pb.ExtensionServerService/OpenSetting\" not implemented"
    );
}

#[test]
fn the_path_of_the_protocol_is_the_one_that_the_binary_carries() {
    let error: PortError =
        ContextProviderService::probe(&Original, serde_json::Value::Null).unwrap_err();
    assert_eq!(
        error.message,
        "method \"/exa.plugin_context_pb.ContextProviderService/Probe\" not implemented"
    );
}

#[test]
fn a_pending_rpc_does_not_lie: it_names_the_function_of_the_original() {
    let error: PortError =
        LanguageServerService::get_update_status(&Original, serde_json::Value::Null).unwrap_err();
    assert!(
        error
            .message
            .starts_with("not ported yet: the original does it at "),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("rpcs_update_external.go:48"),
        "{}",
        error.message
    );
}

#[test]
fn the_surface_of_the_port_is_the_surface_of_the_original() {
    // The generated port carries the surface of the original: five services
    // and 391 RPC methods.  The test reads the artifact, so a port that
    // loses a service or a method does NOT pass.
    let port = std::fs::read_to_string("../artifacts/re/port/port_generated.rs")
        .expect("the generated port of the original");
    let traits = port.lines().filter(|l| l.starts_with("pub trait ")).count();
    let methods = port
        .lines()
        .filter(|l| l.trim_start().starts_with("fn ") && l.contains("(&self, request: Value)"))
        .count();
    assert_eq!(traits, 5, "the original has five services");
    assert_eq!(methods, 391, "the original has 391 RPC methods");
}
