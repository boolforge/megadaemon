//! The properties of the core: the escaping, the JSON reader and the parser
//! under the inputs that break them.
//!
//! Every property runs over thousands of generated cases (the counters of the
//! harness make the size of the suite measurable) and every failure reports
//! the SEED of its counterexample.

use agy_core::{json_escape, json_get_raw};
use agy_testkit::{check, unescape};

/// The escaping is reversible: what goes in comes out.
#[test]
fn the_json_escaping_is_reversible() {
    check(2000, |rng, _| {
        let original = rng.string(64);
        let escaped = json_escape(&original);
        let literal = escaped
            .strip_prefix(chr(0x22))
            .and_then(|s| s.strip_suffix(chr(0x22)))
            .unwrap_or("");
        match unescape(literal) {
            Some(back) if back == original => Ok(()),
            Some(back) => Err(format!(
                "the round trip changed the text: {original:?} -> {back:?}"
            )),
            None => Err(format!(
                "the escaped text is not a JSON literal: {escaped:?}"
            )),
        }
    });
}

/// The escaped text never carries a raw control character.
#[test]
fn the_escaped_text_has_no_raw_control_character() {
    check(2000, |rng, _| {
        let original = rng.string(64);
        let escaped = json_escape(&original);
        let inner = &escaped[1..escaped.len() - 1];
        if let Some(bad) = inner.chars().find(|c| (*c as u32) < 0x20) {
            return Err(format!(
                "the control character {bad:?} survived: {escaped:?}"
            ));
        }
        Ok(())
    });
}

/// The escaped text is always a quoted string.
#[test]
fn the_escaped_text_is_always_quoted() {
    check(2000, |rng, _| {
        let escaped = json_escape(&rng.string(32));
        if !escaped.starts_with(chr(0x22)) || !escaped.ends_with(chr(0x22)) || escaped.len() < 2 {
            return Err(format!(
                "the escaped text is not a quoted string: {escaped:?}"
            ));
        }
        Ok(())
    });
}

/// The escaping never panics, whatever the bytes are.
#[test]
fn the_escaping_never_panics() {
    check(2000, |rng, _| {
        let raw = rng.bytes(64);
        let text = String::from_utf8_lossy(&raw);
        let escaped = json_escape(&text);
        if escaped.len() < text.len() + 2 {
            return Err(format!(
                "the escaped text is shorter than the original: {escaped:?}"
            ));
        }
        Ok(())
    });
}

/// The reader NEVER panics, whatever the bytes are (the fuzz of the parser).
#[test]
fn the_json_reader_never_panics() {
    check(3000, |rng, _| {
        let raw = rng.bytes(96);
        let text = String::from_utf8_lossy(&raw);
        for key in ["id", "method", "params", "name", "arguments", "", "\""] {
            let _ = json_get_raw(&text, key);
        }
        Ok(())
    });
}

/// What the reader returns is always a piece of the input.
#[test]
fn the_json_reader_returns_a_piece_of_the_input() {
    check(2000, |rng, _| {
        let text = rng.json_line();
        for key in ["k0", "k1", "k2", "k3", "k4", "k5", "nope"] {
            if let Some(value) = json_get_raw(&text, key) {
                if !text.contains(value) {
                    return Err(format!(
                        "the value {value:?} is not a piece of the input {text:?}"
                    ));
                }
            }
        }
        Ok(())
    });
}

/// The reader finds the value of a key of the TOP level, whatever the order
/// of the keys is and even when another value CONTAINS the name of the key.
#[test]
fn the_json_reader_reads_the_top_level() {
    check(2000, |rng, _| {
        let (text, expected) = rng.json_line_with_expected();
        for (key, value) in expected {
            match json_get_raw(&text, &key) {
                Some(found) => {
                    let wanted = value;
                    if found != wanted {
                        return Err(format!(
                            "the key {key:?} returned {found:?} instead of {wanted:?} in {text:?}"
                        ));
                    }
                }
                None => {
                    return Err(format!("the key {key:?} was not found in {text:?}"));
                }
            }
        }
        Ok(())
    });
}

/// A key that only appears INSIDE a value is not a key.
#[test]
fn a_key_inside_a_value_is_not_a_key() {
    let cases = [
        (r#"{"x":"id","id":5}"#, "id", "5"),
        (r#"{"x":{"id":9},"id":5}"#, "id", "5"),
        (
            r#"{"a":["method"],"method":"tools/list"}"#,
            "method",
            "tools/list",
        ),
    ];
    for (json, key, expected) in cases {
        let found = json_get_raw(json, key).unwrap_or("<none>");
        assert_eq!(
            found, expected,
            "the key {key:?} of {json:?} was read wrong"
        );
    }
}

/// The reader reads every kind of value.
#[test]
fn the_json_reader_reads_every_kind_of_value() {
    let cases = [
        (r#"{"n":42}"#, "n", "42"),
        (r#"{"n":-7}"#, "n", "-7"),
        (r#"{"n":3.5}"#, "n", "3.5"),
        (r#"{"b":true}"#, "b", "true"),
        (r#"{"z":null}"#, "z", "null"),
        (r#"{"s":"text"}"#, "s", "text"),
        (r#"{"o":{"k":1}}"#, "o", "{\"k\":1}"),
        (r#"{"l":[1,2]}"#, "l", "[1,2]"),
    ];
    for (json, key, expected) in cases {
        let found = json_get_raw(json, key).unwrap_or("<none>");
        assert_eq!(
            found, expected,
            "the key {key:?} of {json:?} was read wrong"
        );
    }
}

/// The reader of a key that is not there returns nothing (and does not panic
/// with the keys that are prefixes of others).
#[test]
fn the_json_reader_says_no_when_there_is_no_key() {
    assert_eq!(json_get_raw(r#"{"a":1}"#, "b"), None);
    assert_eq!(json_get_raw("", "a"), None);
    assert_eq!(json_get_raw("{", "a"), None);
    assert_eq!(json_get_raw(r#"{"a":1}"#, ""), None);
}

/// The reader of a nested object returns the WHOLE object, with the braces.
#[test]
fn the_json_reader_returns_the_whole_nested_value() {
    let json = r#"{"p":{"a":{"b":1},"c":2},"q":3}"#;
    assert_eq!(json_get_raw(json, "p"), Some(r#"{"a":{"b":1},"c":2}"#));
    assert_eq!(json_get_raw(json, "q"), Some("3"));
}

/// A property that counts the cases: the size of the suite is measurable.
#[test]
fn the_suite_counts_its_cases() {
    let cases = agy_testkit::cases_run();
    assert!(
        cases > 1000,
        "the suite must run thousands of cases: {cases}"
    );
}

/// A char from a code point.
fn chr(cp: u32) -> char {
    agy_testkit::ch(cp)
}
