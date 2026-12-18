//! The gate of the wire: the bodies that the parasite writes have to
//! COMPILE and the ones that the port has by hand have to WIN.

use go_retool::wire;
use std::fs;
use std::path::PathBuf;

fn temp_port_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("md-wire-test-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("the folder of the test");
    dir
}

#[test]
fn the_method_of_the_engine_that_the_port_has_by_hand_is_seen() {
    // MEASURED (the audit of the port, 2026-12-18): the method was
    // declared pub(super) fn and the scanner did not see it: the wire
    // emitted its body AGAIN (E0201: duplicate definitions).
    let dir = temp_port_dir("by-hand");
    let source = "impl Engine {\n    pub(super) fn get_standalone_dir(&self, request: u8) -> u8 { 0 }\n}\n";
    fs::write(dir.join("files.rs"), source).expect("the file of the test");
    let taken = wire::existing_methods(&dir, &["llm_bodies.rs"]);
    assert!(
        taken.contains("get_standalone_dir"),
        "the method by hand was not seen: {:?}",
        taken
    );
}

#[test]
fn the_delegations_that_the_parasite_generated_are_not_methods_by_hand() {
    // The block between the sentinels is GENERATED: a method that is
    // there is not a method that the port has by hand.
    let block = "    fn accept_terms_of_service(&self, request: u8) -> u8 { 0 }\n    // >>> BEGIN GENERATED PORT BODIES (the parasite: the free LLMs) >>>\n    fn cog_commit(&self, request: u8) -> u8 { 0 }\n    // <<< END GENERATED PORT BODIES <<<\n    fn validate_project(&self, request: u8) -> u8 { 0 }\n";
    let stripped = wire::strip_generated(block);
    assert!(!stripped.contains("cog_commit"));
    assert!(stripped.contains("accept_terms_of_service"));
    assert!(stripped.contains("validate_project"));
}

#[test]
fn the_type_that_is_not_of_the_contract_keeps_its_full_path() {
    // MEASURED (the audit of the port, 2026-12-18): the short name of a
    // type that the file does not import did not compile (E0425).
    assert_eq!(
        wire::type_in_scope("serde_json::Value"),
        "serde_json::Value"
    );
    assert_eq!(
        wire::type_in_scope(
            "crate::antigravity_rpc::contract::exa_cortex_pb::GetMcpServerStatesResponse"
        ),
        "GetMcpServerStatesResponse"
    );
}

#[test]
fn the_body_that_names_a_crate_that_the_port_does_not_have_is_not_admitted() {
    // MEASURED (the audit of the port, 2026-12-18): the body of
    // CreateDebugBundle built the name with chrono::Utc and the crate of
    // the port does not depend on chrono (E0433).
    let missing = wire::missing_crates("let now = chrono::Utc::now().format(\"%Y\");");
    assert_eq!(missing, vec!["chrono".to_string()]);
    assert!(wire::missing_crates("serde_json::json!({})").is_empty());
}

#[test]
fn the_body_that_reads_a_field_of_the_engine_that_the_port_does_not_have_is_not_admitted() {
    // MEASURED (the audit of the port, 2026-12-18): the body of
    // GetTurnDiff read the field router of the engine and the engine does
    // not have it (E0609).
    let dir = temp_port_dir("fields");
    let source = "pub struct Engine {\n    pub metadata: u8,\n    pub mode: String,\n}\n";
    fs::write(dir.join("engine.rs"), source).expect("the file of the test");
    let fields = wire::engine_fields(&dir);
    assert!(fields.contains("metadata"));
    assert!(fields.contains("mode"));
    let unknown =
        wire::unknown_engine_fields("let b = self\n    .router\n    .backend();", &fields);
    assert_eq!(unknown, vec!["router".to_string()]);
    assert!(wire::unknown_engine_fields("let m = self.metadata.get_one();", &fields).is_empty());
}

#[test]
fn the_verb_of_go_v_is_the_debug_of_rust() {
    // MEASURED (the audit of the port, 2026-12-18): the %v became {}, but
    // the types of the contract derive Debug and NOT Display (E0277).
    assert_eq!(
        wire::repair_verbs("Received StartCascadeRequest: %v"),
        "Received StartCascadeRequest: {:?}"
    );
    assert_eq!(wire::repair_verbs("id is %s"), "id is {}");
}