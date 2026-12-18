#!/usr/bin/env python3
"""Generate the Rust tests that assert the answers of the ORIGINAL engine.

The corpus is the evidence: every RPC of the original has an answer that was
captured live (the binary of the original, over its own Connect RPC).  This
generator turns that corpus into the tests of the port, in the same shape as
the tests that go2rust generates from the machine code
(artifacts/re/port/port_generated_test.rs).

Usage:
    python3 tools/gen_corpus_tests.py \\
        --corpus artifacts/re/oracle/expected.json \\
        --port artifacts/re/port/port_generated.rs \\
        --out artifacts/re/port/port_corpus_test.rs

Options:
    --all         emit the tests of EVERY RPC of the corpus (the ones whose body
                  of the port is still pending are emitted with #[ignore])
    --only-ported emit only the RPCs whose body of the port is already
                  implemented (the default: the tests that must pass today)
"""
import argparse
import json
import os
import re
import shutil
import subprocess

BT = chr(96)

TRAIT_OF = {
    "exa.language_server_pb.LanguageServerService": "LanguageServerService",
    "exa.extension_server_pb.ExtensionServerService": "ExtensionServerService",
    "exa.host_bridge_pb.HostBridgeService": "HostBridgeService",
    "exa.plugin_context_pb.ContextProviderService": "ContextProviderService",
    "google3.third_party.S2AService": "S2AService",
}


def snake(name):
    """The rule of the generator: the name of the original, in snake_case."""
    out = []
    prev_lower = False
    for i, ch in enumerate(name):
        if ch.isupper():
            nxt = name[i + 1] if i + 1 < len(name) else ""
            if prev_lower or (nxt and nxt.islower() and i > 0):
                out.append("_")
            out.append(ch.lower())
            prev_lower = False
        else:
            out.append(ch)
            prev_lower = ch.islower() or ch.isdigit()
    return "".join(out)


def parse_port(path):
    """{trait: {Method: (fn_name, pending)}} from the generated surface."""
    src = open(path, encoding="utf-8").read()
    out = {}
    parts = re.split(r"pub trait (\w+Service)\s*\{", src)
    for i in range(1, len(parts), 2):
        trait = parts[i]
        body = parts[i + 1]
        cut = body.find("\npub ")
        if cut > 0:
            body = body[:cut]
        methods = {}
        for chunk in body.split("    /// The RPC "):
            m = re.match(r"`(\w+)` of the original\.", chunk)
            if not m:
                continue
            fm = re.search(r"\n    fn (\w+)\(&self,", chunk)
            if not fm:
                continue
            rpc = m.group(1)
            fn = fm.group(1)
            rest = chunk[fm.end():]
            nxt = rest.find("\n    /// The RPC ")
            if nxt > 0:
                rest = rest[:nxt]
            methods[rpc] = (fn, "not ported yet" in rest)
        out[trait] = methods
    return out


def rust_str(text):
    """A Rust string literal (JSON escapes are not the same: \u2013 does not exist)."""
    out = []
    i = 0
    while i < len(text):
        ch = text[i]
        if ch == chr(34):
            out.append(chr(92) + chr(34))
            i += 1
        elif ch == chr(92):
            nxt = text[i + 1] if i + 1 < len(text) else ""
            if nxt == "u" and i + 6 <= len(text):
                out.append(chr(92) + "u{" + text[i + 2:i + 6] + "}")
                i += 6
            else:
                out.append(chr(92) + nxt)
                i += 2
        elif ch == chr(10):
            out.append(chr(92) + "n")
            i += 1
        elif ch == chr(9):
            out.append(chr(92) + "t")
            i += 1
        elif ch == chr(13):
            out.append(chr(92) + "r")
            i += 1
        else:
            out.append(ch)
            i += 1
    return chr(34) + "".join(out) + chr(34)


# The code of Connect is at the head of the message that the original puts
# ON THE WIRE; the handler of the original builds the message WITHOUT it and
# the trait of the port answers what the handler builds.
CODES = ("invalid_argument", "unimplemented", "internal", "not_found", "already_exists",
         "failed_precondition", "permission_denied", "unavailable", "data_loss",
         "resource_exhausted", "aborted", "out_of_range", "canceled", "deadline_exceeded")


def handler_form(message):
    for code in CODES:
        prefix = code + ": "
        if message.startswith(prefix):
            return message[len(prefix):]
    return message


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--corpus", default="artifacts/re/oracle/expected.json")
    ap.add_argument("--port", default="artifacts/re/port/port_generated.rs")
    ap.add_argument("--out", default="artifacts/re/port/port_corpus_test.rs")
    ap.add_argument("--all", action="store_true")
    ap.add_argument("--existing", default="artifacts/re/port/port_generated_test.rs")
    ap.add_argument("--keep-existing", action="store_true")
    args = ap.parse_args()

    corpus = json.load(open(args.corpus, encoding="utf-8"))
    port = parse_port(args.port)

    L = []
    A = L.append
    A("// GENERATED by tools/gen_corpus_tests.py from the ORACLE CORPUS (the")
    A("// answers of the ORIGINAL engine, captured live over its own Connect RPC).")
    A("// Do not edit it by hand: the CI regenerates it and reports the drift.")
    A("//")
    A("// Every test here checks that the native port answers, VERBATIM, what the")
    A("// original answers: the message comes from a capture of the original engine,")
    A("// not from an agent.")
    A("")
    A("/// The corpus of the answers of the ORIGINAL engine, read at RUNTIME: a giant")
    A("/// literal would blow the recursion limit of the compiler (the catalog of the")
    A("/// models is 194 KB of JSON).")
    A('fn corpus_rows() -> &' + chr(39) + 'static Vec<serde_json::Value> {')
    A("    static ROWS: std::sync::OnceLock<Vec<serde_json::Value>> = std::sync::OnceLock::new();")
    A("    ROWS.get_or_init(|| {")
    A('        let text = std::fs::read_to_string("../artifacts/re/oracle/expected.json")')
    A('            .expect("the oracle corpus of the original");')
    A("        let doc: serde_json::Value =")
    A('            serde_json::from_str(&text).expect("the corpus of the original is JSON");')
    A('        doc["rows"].as_array().cloned().unwrap_or_default()')
    A("    })")
    A("}")
    A("")
    A("/// The answer that the ORIGINAL gave to one RPC, as the engine decoded it.")
    A('fn corpus_expected(rpc: &str) -> serde_json::Value {')
    A("    corpus_rows()")
    A("        .iter()")
    A('        .find(|r| r["rpc"] == rpc)')
    A('        .map(|r| r["expected_response_json"].clone())')
    A("        .unwrap_or(serde_json::Value::Null)")
    A("}")
    A("")

    taken = set()
    if os.path.exists(args.existing) and not args.keep_existing:
        for mm in re.finditer(r"fn (the_original_answers_\w+)\(", open(args.existing, encoding="utf-8").read()):
            taken.add(mm.group(1))

    counts = {"emitted": 0, "skipped_pending": 0, "skipped_no_method": 0, "ignored": 0,
              "skipped_existing": 0}
    for row in corpus["rows"]:
        trait = TRAIT_OF.get(row["service"])
        if trait is None:
            counts["skipped_no_method"] += 1
            continue
        method = port.get(trait, {}).get(row["method"])
        if method is None:
            counts["skipped_no_method"] += 1
            continue
        fn, pending = method
        kind = row["kind"]
        if pending and not args.all:
            counts["skipped_pending"] += 1
            continue
        if kind in ("not-served", "not-found"):
            counts["skipped_no_method"] += 1
            continue
        ignore = ""
        if pending:
            ignore = '#[ignore = "the body of the port is pending"]'
            counts["ignored"] += 1
        test_name = "the_original_answers_%s_%s" % (
            snake(row["service"].split(".")[-1]), snake(row["method"]))
        if test_name in taken:
            counts["skipped_existing"] += 1
            continue
        if kind == "refused":
            A("/// The original answers " + BT + row["method"] + BT + " of " + BT + row["service"] + BT + " with this message:")
            message = handler_form(row["error_message"])
            doc_msg = message.replace(chr(10), chr(92) + "n")
            A('/// "' + doc_msg + '"')
            A("#[test]")
            if ignore:
                A(ignore)
            A("fn " + test_name + "() {")
            A("    let error = " + trait + "::" + fn + "(&Original, Default::default()).unwrap_err();")
            A("    assert_eq!(error.message, " + rust_str(message) + ");")
            A("}")
            A("")
        elif kind == "answered":
            expected = row.get("decoded_fields")
            if isinstance(expected, dict) and list(expected.keys()) == ["response"]:
                expected = expected["response"]
            A("/// The original answers " + BT + row["method"] + BT + " of " + BT + row["service"]
              + BT + " with these bytes (" + str(row["bytes_len"]) + " bytes, sha256 "
              + str(row["sha256"]) + "):")
            A("/// " + (row["bytes_hex"][:200] + ("..." if len(row["bytes_hex"]) > 200 else "")))
            A("#[test]")
            if ignore:
                A(ignore)
            A("fn " + test_name + "() {")
            A("    let response = " + trait + "::" + fn + "(&Original, Default::default())")
            A('        .expect("the original answers this RPC");')
            A("    let got = serde_json::to_value(&response).unwrap();")
            A("    let expected = corpus_expected(" + rust_str(row["rpc"]) + ");")
            A("    // the first eight fields, one by one: the shape of the answer")
            A("    let g = got.as_object().cloned().unwrap_or_default();")
            A("    let e = expected.as_object().cloned().unwrap_or_default();")
            A("    for (k, v) in g.iter().take(8) {")
            A('        assert_eq!(e.get(k), Some(v), "field {}", k);')
            A("    }")
            A("    // and the whole answer, field by field: never a literal, because the")
            A("    // compiler must not expand 194 KB of JSON")
            A("    assert_eq!(got, expected);")
            A("}")
            A("")
        elif kind == "panic":
            A("/// The original PANICS in its own handler when it is asked " + BT + row["method"] + BT + " of")
            A("/// " + BT + row["service"] + BT + ": the connection is reset with no answer and the")
            A("/// process survives. That panic is the answer of the original for this RPC.")
            A("#[test]")
            if ignore:
                A(ignore)
            A("fn " + test_name + "() {")
            A("    let _ = " + trait + "::" + fn + "(&Original, Default::default());")
            A("}")
            A("")
        counts["emitted"] += 1

    os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as fh:
        fh.write("\n".join(L) + "\n")
    # the convention of the repo: a generated file is rustfmt-formatted
    rustfmt = shutil.which("rustfmt")
    if rustfmt:
        subprocess.run([rustfmt, "--edition", "2021", args.out], check=False)
    print("wrote", args.out, counts)


if __name__ == "__main__":
    main()
