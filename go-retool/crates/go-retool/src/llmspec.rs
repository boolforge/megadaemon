//! The SPEC BUNDLE of the PARASITE: the whole spec of every RPC that the
//! port has pending, assembled from the machine code of the original.
//!
//! The port of the original needs 5,551 functions of its own code, and the
//! main agent does not have the tokens to write them one by one.  The
//! parasite solves it: an external (and free) LLM writes the body of a
//! function from the spec of its machine code.  This module builds that spec.
//!
//! For every pending RPC the bundle carries:
//!
//! * the FULL disassembly of the handler (every instruction, with its
//!   address and its exact bytes): the part that did not exist before;
//! * the callees (the Go functions that the handler calls);
//! * the literals that it builds, with their EXACT bytes and their length;
//! * the request and the response (the names of the messages of the
//!   protobuf and the layout of their fields: name, number, type and
//!   offset);
//! * the EXACT Rust signature that the body has to implement, copied from
//!   the generated trait, and the stub message that the current body
//!   returns.
//!
//! It is written with the tools of the crate only (no new dependency) and it
//! is DETERMINISTIC: the CI regenerates it and compares it byte by byte.

use crate::contract::Context;
use crate::dataflow;
use crate::descriptor::{self, Message};
use crate::handlers::{self, Insn, Map};
use crate::protodesc;
use crate::queue;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

/// The cap of the instructions that the spec bundle reads per function.
///
/// The evidence of the handlers stops at 512 instructions (the code of a
/// handler is short), but the spec bundle has to carry the WHOLE function:
/// the LLM cannot guess the part that is missing.
const MAX_INSNS_SPEC: usize = 4096;

/// The number of instructions of a whole function of the original.
///
/// The size of a function of Go is exact (the pclntab knows where it ends),
/// and every instruction of AArch64 is four bytes, so the count is exact.
pub fn count_of(size: u64) -> usize {
    if size == 0 {
        16
    } else {
        ((size as usize) / 4).clamp(1, MAX_INSNS_SPEC)
    }
}

/// The bundle of the spec of every pending RPC of the port.
pub fn build(ctx: &Context, rizin: &str, binary: &Path, data: &[u8]) -> Result<Value, String> {
    // THE PENDING RPCs: the ones that the engine of the original serves and
    // that the port has not written yet (the same list that the queue of the
    // port carries).
    let pending: Vec<&handlers::Target> = ctx
        .targets
        .iter()
        .filter(|t| t.kind == handlers::Kind::Served)
        .collect();
    // THE BLOCKS: the whole function of every handler.
    let blocks: Vec<(u64, usize)> = pending.iter().map(|t| (t.va, count_of(t.size))).collect();
    let insns = handlers::disassemble(rizin, binary, &blocks)?;
    let names = handlers::names_by_address(&ctx.export);
    let messages = queue::messages_of(&ctx.descriptors);
    // THE ANCHOR of the layouts (the header of the generated struct of a
    // message), measured from the accesses of the handlers.
    let flow = queue::dataflow(&ctx.descriptors, &ctx.raw_types, &ctx.targets, &insns);
    let header = flow
        .get("header")
        .and_then(|v| v.as_u64())
        .unwrap_or(dataflow::HEADER_CANDIDATES[0]);
    let mut rows: Vec<Value> = Vec::new();
    for target in &pending {
        let block = insns.get(&target.va).cloned().unwrap_or_default();
        let scan = handlers::scan_of(&block, &ctx.map, data);
        let literals = handlers::literals_detailed(&scan, &ctx.map, data);
        let mut callees: Vec<String> = Vec::new();
        for (_, callee) in &scan.calls {
            let name = names
                .get(callee)
                .cloned()
                .unwrap_or_else(|| format!("{callee:#x}"));
            if !callees.contains(&name) {
                callees.push(name);
            }
        }
        let key = format!(
            "{}/{}",
            handlers::trait_name(&target.service),
            target.method
        );
        let (raw_request, raw_response) = ctx.raw_types.get(&key).cloned().unwrap_or_default();
        let (rust_request, rust_response) = ctx.types.get(&key).cloned().unwrap_or_default();
        let flow_row = flow
            .get("rows")
            .and_then(|v| v.as_array())
            .and_then(|rows| {
                rows.iter().find(|row| {
                    row.get("method").and_then(|v| v.as_str()) == Some(target.method.as_str())
                })
            })
            .cloned()
            .unwrap_or(Value::Null);
        rows.push(json!({
            "service": target.service,
            "method": target.method,
            "trait": handlers::trait_name(&target.service),
            "fn_name": protodesc::snake(&target.method),
            "symbol": target.symbol,
            "file": target.file,
            "line": target.line,
            "bytes": target.size,
            "va": format!("{:#x}", target.va),
            "instructions": block.len(),
            "disassembly": disassembly_text(&block, &ctx.map, data),
            "callees": callees,
            "literals": literals_json(&literals),
            "request": message_json(&messages, &raw_request, &rust_request, header),
            "response": message_json(&messages, &raw_response, &rust_response, header),
            "signature": handlers::signature_of(&ctx.types, &target.service, &target.method),
            "stub_message": format!(
                "not ported yet: the original does it at {}:{}",
                target.file, target.line
            ),
            "reads": flow_row.get("reads").cloned().unwrap_or(Value::Array(vec![])),
            "writes": flow_row.get("writes").cloned().unwrap_or(Value::Array(vec![])),
        }));
    }
    Ok(json!({
        "tasks": rows.len(),
        "generator": "go2rust --llm-spec (rizin 0.9.1 reads the machine code of the original)",
        "rows": rows,
    }))
}

/// The disassembly of a function, as TEXT: every instruction with its address
/// and with its exact bytes.
pub fn disassembly_text(insns: &[Insn], map: &Map, data: &[u8]) -> String {
    let mut out = String::new();
    for insn in insns {
        let bytes = match map.bytes(data, insn.offset, 4) {
            Some(bytes) => bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<Vec<String>>()
                .join(""),
            None => String::new(),
        };
        out.push_str(&format!(
            "0x{:08x}  {bytes:<8}  {}\n",
            insn.offset, insn.disasm
        ));
    }
    out
}

/// The literals of the original, with their EXACT bytes and their length.
fn literals_json(literals: &[handlers::Literal]) -> Vec<Value> {
    literals
        .iter()
        .map(|literal| {
            json!({
                "text": literal.text,
                "len": literal.len,
                // The machine code also builds fragments (the length of a
                // string, a digit): they are not whole literals.
                "whole": literal.len > 3,
                "bytes": literal
                    .bytes
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<Vec<String>>()
                    .join(" "),
                "va": format!("{:#x}", literal.va),
            })
        })
        .collect()
}

/// A message of the contract: its name, its Rust path and the layout of its
/// fields (the name, the number, the type and the offset of every one).
fn message_json(messages: &HashMap<String, &Message>, raw: &str, rust: &str, header: u64) -> Value {
    let Some(message) = dataflow::lookup(messages, raw) else {
        return json!({
            "name": raw,
            "rust": rust,
            "fields": [],
        });
    };
    let layout = dataflow::layout(message, header);
    let mut fields: Vec<Value> = Vec::new();
    for field in &message.fields {
        let offset = layout
            .iter()
            .find(|(name, _)| name == &field.name)
            .map(|(_, at)| *at)
            .unwrap_or(0);
        fields.push(json!({
            "name": field.name,
            "number": field.number,
            "type": descriptor::kind_name(field.kind),
            "type_name": field.type_name,
            "repeated": field.label == 3,
            "offset": offset,
            "rust": descriptor::rust_kind(field),
        }));
    }
    json!({
        "name": raw,
        "rust": rust,
        "fields": fields,
    })
}
