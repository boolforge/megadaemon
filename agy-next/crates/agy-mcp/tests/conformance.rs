//! The conformance of the MCP server: the matrix of the JSON-RPC 2.0 that the
//! server answers, and the policy of the tools that touch the machine.
//!
//! The judge is INDEPENDENT: the answers are validated with the strict reader
//! of the testkit (not with the parser of the workspace), so a parser that is
//! wrong cannot certify itself.

use agy_mcp::handle_request;
use agy_testkit::{check, json_valid, temp_dir, write};

/// A field of the answer, by its path ("error.code"): the reader of the
/// workspace reads the TOP level, so the path walks the levels one by one.
fn field(response: &str, path: &str) -> Option<String> {
    let mut current = response.to_string();
    for part in path.split('.') {
        let raw = agy_core::json_get_value_raw(&current, part)?;
        current = raw.to_string();
    }
    Some(current.trim_matches('"').to_string())
}

/// The error code of an answer.
fn error_code(response: &str) -> i32 {
    field(response, "error.code")
        .and_then(|c| c.trim().parse::<i32>().ok())
        .unwrap_or(0)
}

/// The id of an answer (without the quotes, if it is a string).
fn id_of(response: &str) -> String {
    agy_core::json_get_raw(response, "id")
        .unwrap_or("null")
        .to_string()
}

/// The text of the tool result (it lives inside the array of the content).
fn tool_text(response: &str) -> String {
    let result = agy_core::json_get_value_raw(response, "result").unwrap_or("{}");
    let content = agy_core::json_get_value_raw(result, "content").unwrap_or("[]");
    let marker = "\"text\":";
    let at = content.find(marker).unwrap_or(0);
    let rest = content[at + marker.len()..].trim_start();
    if !rest.starts_with('"') {
        return String::new();
    }
    let bytes = rest.as_bytes();
    let mut i = 1usize;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            break;
        }
        i += 1;
    }
    rest[1..i].to_string()
}

/// The initialization announces the protocol and the server.
#[test]
fn the_initialization_announces_the_protocol_and_the_server() {
    let response = handle_request(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
        .expect("the server must answer");
    assert!(
        json_valid(&response),
        "the answer is not valid JSON: {response}"
    );
    assert!(response.contains("2024-11-05"), "{response}");
    assert!(response.contains("agy-next-mcp"), "{response}");
    assert_eq!(id_of(&response), "1");
}

/// The list of the tools announces the four of them.
#[test]
fn the_list_of_the_tools_announces_the_four_of_them() {
    let response = handle_request(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
        .expect("the server must answer");
    assert!(
        json_valid(&response),
        "the answer is not valid JSON: {response}"
    );
    for tool in ["sys_info", "read_file", "run_cmd", "audit_dir"] {
        assert!(
            response.contains(tool),
            "the tool {tool} is not announced: {response}"
        );
    }
}

/// The id comes back EXACTLY as it came (a number, a string, null, a big
/// number, a float) and the answer is always valid JSON.
#[test]
fn the_id_comes_back_the_way_it_came() {
    let cases = [
        (r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#, "1"),
        (r#"{"jsonrpc":"2.0","id":0,"method":"tools/list"}"#, "0"),
        (r#"{"jsonrpc":"2.0","id":-42,"method":"tools/list"}"#, "-42"),
        (
            r#"{"jsonrpc":"2.0","id":9007199254740991,"method":"tools/list"}"#,
            "9007199254740991",
        ),
        (r#"{"jsonrpc":"2.0","id":3.5,"method":"tools/list"}"#, "3.5"),
        (
            r#"{"jsonrpc":"2.0","id":"abc","method":"tools/list"}"#,
            "abc",
        ),
        (
            r#"{"jsonrpc":"2.0","id":null,"method":"tools/list"}"#,
            "null",
        ),
    ];
    for (request, expected) in cases {
        let response = handle_request(request).expect("the server must answer");
        assert!(
            json_valid(&response),
            "the answer of {request} is not valid JSON: {response}"
        );
        assert_eq!(
            id_of(&response),
            expected,
            "the id of {request} came back wrong: {response}"
        );
    }
}

/// A NOTIFICATION (a request without an id) never gets an answer.
#[test]
fn a_notification_gets_no_answer() {
    let cases = [
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/canceled","params":{"id":7}}"#,
        r#"{"jsonrpc":"2.0","method":"tools/list"}"#,
    ];
    for request in cases {
        assert_eq!(
            handle_request(request),
            None,
            "the notification {request} got an answer"
        );
    }
}

/// The empty line is not a request.
#[test]
fn the_empty_line_is_not_a_request() {
    assert_eq!(handle_request(""), None);
    assert_eq!(handle_request("   "), None);
    assert_eq!(handle_request("\t\n"), None);
}

/// A line that is not a JSON object is a parse error.
#[test]
fn a_line_that_is_not_json_is_a_parse_error() {
    for request in ["not json", "[1,2,3]", "42", "{\"broken\":", "{"] {
        let response = handle_request(request).expect("the server must answer");
        assert!(
            json_valid(&response),
            "the answer is not valid JSON: {response}"
        );
        assert_eq!(
            error_code(&response),
            -32700,
            "the answer of {request}: {response}"
        );
    }
}

/// A request without a method is an invalid request.
#[test]
fn a_request_without_a_method_is_an_invalid_request() {
    let response = handle_request(r#"{"jsonrpc":"2.0","id":5}"#).expect("the server must answer");
    assert!(json_valid(&response));
    assert_eq!(error_code(&response), -32600, "{response}");
}

/// A method that does not exist is the method-not-found.
#[test]
fn a_method_that_does_not_exist_is_the_method_not_found() {
    let response = handle_request(r#"{"jsonrpc":"2.0","id":6,"method":"nope/nope"}"#)
        .expect("the server must answer");
    assert!(json_valid(&response));
    assert_eq!(error_code(&response), -32601, "{response}");
}

/// A tool that does not exist is the invalid params.
#[test]
fn a_tool_that_does_not_exist_is_the_invalid_params() {
    let response = handle_request(
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"ghost_tool","arguments":{}}}"#,
    )
    .expect("the server must answer");
    assert!(json_valid(&response));
    assert_eq!(error_code(&response), -32602, "{response}");
}

/// The call of a tool without a name is the invalid params.
#[test]
fn the_call_of_a_tool_without_a_name_is_the_invalid_params() {
    let response = handle_request(r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{}}"#)
        .expect("the server must answer");
    assert!(json_valid(&response));
    assert_eq!(error_code(&response), -32602, "{response}");
}

/// The telemetry of the host.
#[test]
fn the_telemetry_of_the_host() {
    let response = handle_request(
        r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"sys_info","arguments":{}}}"#,
    )
    .expect("the server must answer");
    assert!(json_valid(&response), "{response}");
    let text = agy_testkit::unescape(&tool_text(&response)).unwrap_or_default();
    assert!(text.contains("\"os\""), "{text}");
    assert!(text.contains("\"arch\""), "{text}");
}

/// The tools that touch the machine respect the policy: the sandbox and the
/// confirmation.  (The environment is set here: the tests of a binary run in
/// parallel and the environment is global.)
#[test]
fn the_tools_that_touch_the_machine_respect_the_policy() {
    let dir = temp_dir("sandbox");
    let file = dir.join("hello.txt");
    write(&file, "inside the sandbox");
    std::env::set_var("AGY_SANDBOX", &dir);

    let inside = handle_request(&format!(
        r#"{{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{{"name":"read_file","arguments":{{"path":"{}"}}}}}}"#,
        file.display()
    ))
    .expect("the server must answer");
    assert!(json_valid(&inside), "{inside}");
    assert!(
        tool_text(&inside).contains("inside the sandbox"),
        "{}",
        tool_text(&inside)
    );

    let outside = handle_request(
        r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"read_file","arguments":{"path":"/etc/hostname"}}}"#,
    )
    .expect("the server must answer");
    assert!(json_valid(&outside), "{outside}");
    assert!(
        tool_text(&outside).contains("outside the sandbox"),
        "the file outside the sandbox was read: {}",
        tool_text(&outside)
    );

    let without_confirm = handle_request(
        r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"run_cmd","arguments":{"cmd":"echo danger"}}}"#,
    )
    .expect("the server must answer");
    assert!(json_valid(&without_confirm), "{without_confirm}");
    assert!(
        tool_text(&without_confirm).contains("needs_confirm"),
        "the command ran without the confirmation: {}",
        tool_text(&without_confirm)
    );

    let with_confirm = handle_request(
        r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"run_cmd","arguments":{"cmd":"echo allowed","confirm":true}}}"#,
    )
    .expect("the server must answer");
    assert!(json_valid(&with_confirm), "{with_confirm}");
    assert!(
        tool_text(&with_confirm).contains("allowed"),
        "{}",
        tool_text(&with_confirm)
    );
}

/// The audit of a directory.
#[test]
fn the_audit_of_a_directory() {
    let dir = temp_dir("audit-mcp");
    write(&dir.join("a.rs"), "fn main() {}");
    let response = handle_request(&format!(
        r#"{{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{{"name":"audit_dir","arguments":{{"path":"{}"}}}}}}"#,
        dir.display()
    ))
    .expect("the server must answer");
    assert!(json_valid(&response), "{response}");
    assert!(
        tool_text(&response).contains("total_files"),
        "{}",
        tool_text(&response)
    );
}

/// The server NEVER panics and NEVER answers with something that is not
/// JSON, whatever the line is.
#[test]
fn the_server_never_panics_and_never_answers_with_something_that_is_not_json() {
    check(1500, |rng, _| {
        let line = rng.string(64);
        if let Some(response) = handle_request(&line) {
            if !json_valid(&response) {
                return Err(format!(
                    "the answer of {line:?} is not valid JSON: {response}"
                ));
            }
        }
        let line = rng.json_line();
        if let Some(response) = handle_request(&line) {
            if !json_valid(&response) {
                return Err(format!(
                    "the answer of {line:?} is not valid JSON: {response}"
                ));
            }
        }
        Ok(())
    });
}

/// A very long line does not hang the server.
#[test]
fn a_very_long_line_does_not_hang_the_server() {
    let line = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{{"x":"{}"}}}}"#,
        "y".repeat(200_000)
    );
    let response = handle_request(&line).expect("the server must answer");
    assert!(
        json_valid(&response),
        "the answer of the long line is not valid JSON"
    );
}

/// The unicode in the method is escaped in the answer.
#[test]
fn the_unicode_in_the_method_is_escaped() {
    let response = handle_request(r#"{"jsonrpc":"2.0","id":16,"method":"método/😠"}"#)
        .expect("the server must answer");
    assert!(json_valid(&response), "{response}");
    assert_eq!(error_code(&response), -32601, "{response}");
}
