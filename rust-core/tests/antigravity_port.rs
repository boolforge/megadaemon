//! The port of the original: the answers that the machine code of the
//! original gives, checked against the evidence that was recovered from it.
//!
//! The file `artifacts/re/port/port_generated_test.rs` is INCLUDED here:
//! it holds one test per RPC whose answer of the original is recovered, and
//! every one of them comes from the binary of the original (the 181 MB of the
//! engine of Antigravity), read by `go2rust --decompile` with rizin.
//! The native port cannot drift away from the original without a test going
//! red.

use megadaemon_core::antigravity_rpc::{
    ContextProviderService, ExtensionServerService, HostBridgeService, LanguageServerService,
    PortError, S2AService,
};

/// The original, with the default body of every method: the one that the
/// evidence of the original gives.
struct Original;

impl LanguageServerService for Original {}
impl ExtensionServerService for Original {}
impl ContextProviderService for Original {}
impl HostBridgeService for Original {}
impl S2AService for Original {}

#[test]
fn a_pending_rpc_does_not_lie_and_names_the_function_of_the_original() {
    let error: PortError =
        LanguageServerService::get_update_status(&Original, Default::default()).unwrap_err();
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
        .filter(|l| l.trim_start().starts_with("fn ") && l.contains("(&self, request:"))
        .count();
    assert_eq!(traits, 5, "the original has five services");
    assert_eq!(methods, 391, "the original has 391 RPC methods");
}

include!("../../artifacts/re/port/port_generated_test.rs");

/// The file `artifacts/re/port/port_corpus_test.rs` is INCLUDED here too:
/// it holds one test per RPC whose answer of the ORIGINAL was captured LIVE
/// (the oracle corpus, `artifacts/re/oracle/expected.json`).  The port cannot
/// drift away from the original without one of these tests going red.
include!("../../artifacts/re/port/port_corpus_test.rs");
