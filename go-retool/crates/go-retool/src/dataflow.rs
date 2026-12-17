//! The data flow of the handlers: the fields of the request that they
//! read and the fields of the response that they write.
//!
//! WHY
//! ---
//! The port needs the NAME of the field that a handler checks (its getters
//! are inlined by the compiler, so only the OFFSET of the field survives in
//! the machine code) and the name of the field that the response is built
//! with (the same: the stores are at the offset of the field).
//!
//! The layout of the Go struct of a message is computed from the descriptor
//! that the binary carries: the fields come in the order of the descriptor
//! and each one has the size and the alignment of its type.  The header of
//! the generated struct (the state, the size cache and the unknown fields)
//! is the same for every message, and it is ANCHORED by the offsets that the
//! handlers themselves use: the tool tries the candidate anchors and keeps the
//! one that explains the most accesses.
//!
//! With that, the spec of every handler is machine generated: "it reads A, B
//! and it writes C".

use crate::descriptor::{self, Field, Message};
use std::collections::HashMap;

/// The header of the generated struct of a message: the state (16 bytes), the
/// size cache (4) and the unknown fields (24), rounded up to the alignment of
/// the struct.
pub const HEADER_CANDIDATES: [u64; 6] = [40, 48, 56, 64, 32, 24];

/// The size and the alignment of a field of a message, by the kind of the
/// field of the descriptor.
///
/// MEASURED (the generated Go of Google, `protoc-gen-go`): a message is
/// a pointer (8), a string is 16, the bytes and the repeated fields are 24
/// (a slice), the maps are 8 (a pointer), the 64 bits are 8 and the rest
/// are 4.
pub fn size_and_alignment(kind: i32, repeated: bool, is_map: bool) -> (u64, u64) {
    if is_map {
        return (8, 8);
    }
    if repeated {
        return (24, 8);
    }
    match kind {
        1 | 13 | 14 => (4, 4),  // int32, enum, sfixed32
        2 => (8, 8),           // int64
        3 => (8, 8),           // uint64
        4 => (4, 4),           // uint32
        5 => (4, 4),           // fixed32
        6 => (8, 8),           // fixed64
        7 => (8, 8),           // sfixed64
        8 => (16, 8),          // string
        9 | 10 | 11 => (8, 8), // message, group, bytes
        12 => (8, 8),          // double
        15 => (4, 4),          // float
        _ => (8, 8),
    }
}

/// The layout of the Go struct of a message: the offset of every field.
///
/// The order is the order of the descriptor and the offsets follow the rules
/// of the language: every field is aligned to its own alignment.
pub fn layout(message: &Message, header: u64) -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = Vec::new();
    let mut at = header;
    for field in &message.fields {
        let (size, alignment) = size_and_alignment(field.kind, is_repeated(field), is_map(field));
        if alignment > 0 {
            at = align_up(at, alignment);
        }
        out.push((field.name.clone(), at));
        at += size;
    }
    out
}

/// Rounds a value up to a multiple of the alignment.
fn align_up(value: u64, alignment: u64) -> u64 {
    if alignment == 0 {
        return value;
    }
    let rest = value % alignment;
    if rest == 0 {
        value
    } else {
        value + (alignment - rest)
    }
}

/// Whether the field is repeated.
pub fn is_repeated(field: &Field) -> bool {
    field.label == 3
}

/// Whether the field is a map (a repeated message with the map entry options).
pub fn is_map(field: &Field) -> bool {
    is_repeated(field) && field.type_name.ends_with("Entry")
}

/// The access that the machine code does on a field: a read (a load) or a
/// write (a store).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    /// The handler reads the field.
    Read,
    /// The handler writes the field.
    Write,
}

/// The accesses of a handler: the offsets that it reads and the offsets that
/// it writes.
///
/// MEASURED (the machine code of the original): the loads of the request and
/// the stores of the response use the offset of the field in the struct, with
/// the scale of the size of the access (a 64 bits register scales by 8).
pub fn accesses(insns: &[crate::handlers::Insn]) -> (Vec<u64>, Vec<u64>) {
    let mut reads: Vec<u64> = Vec::new();
    let mut writes: Vec<u64> = Vec::new();
    for insn in insns {
        let (mnemonic, operands) = split(&insn.disasm);
        let scale = match mnemonic {
            "ldr" | "str" => 8,
            "ldrh" | "strh" => 2,
            "ldrb" | "strb" => 1,
            _ => continue,
        };
        // The memory operand: "[xB, #imm]" or "[xB]".
        let Some(open) = operands.find('[') else {
            continue;
        };
        let Some(close) = operands.rfind(']') else {
            continue;
        };
        let inner = &operands[open + 1..close];
        let mut parts = inner.split(',');
        let _base = parts.next();
        let Some(offset_text) = parts.next() else {
            continue;
        };
        let offset_text = offset_text.trim().trim_start_matches('#');
        let Some(offset) = parse_number(offset_text) else {
            continue;
        };
        let offset = offset * scale;
        match mnemonic {
            "ldr" => {
                if !reads.contains(&offset) {
                    reads.push(offset);
                }
            }
            _ => {
                if !writes.contains(&offset) {
                    writes.push(offset);
                }
            }
        }
    }
    (reads, writes)
}

/// The mnemonic and the operands of a disassembly.
fn split(text: &str) -> (&str, &str) {
    let text = text.trim();
    match text.split_once(char::is_whitespace) {
        Some((m, o)) => (m, o),
        None => (text, ""),
    }
}

/// A number of an operand (hexadecimal or decimal).
fn parse_number(text: &str) -> Option<u64> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix("0x") {
        return u64::from_str_radix(hex, 16).ok();
    }
    text.parse::<u64>().ok()
}

/// The name of the field at an offset, if the layout has one.
pub fn field_at(layout: &[(String, u64)], offset: u64) -> Option<&str> {
    layout
        .iter()
        .find(|(_, at)| *at == offset)
        .map(|(name, _)| name.as_str())
}

/// The anchor of the layouts that explains the most accesses.
///
/// MEASURED: the header of the generated struct of a message is the same for
/// every message, so the anchor is the same for the request and for the
/// response.
pub fn anchor_of(
    candidates: &[(&[(String, u64)], &[u64])],
) -> u64 {
    let mut best = HEADER_CANDIDATES[0];
    let mut best_hits = 0usize;
    for header in HEADER_CANDIDATES {
        let mut hits = 0usize;
        for (layout, offsets) in candidates {
            for offset in *offsets {
                if layout.iter().any(|(_, at)| *at == *offset) {
                    hits += 1;
                }
            }
        }
        if hits > best_hits {
            best_hits = hits;
            best = header;
        }
    }
    best
}
/// The message of a type, by the name that the descriptors carry.
///
/// The name of a type and the package of the file that declares it can
/// differ (the proto of the language server declares its messages in the
/// package of the cortex), so the message is also looked up by its own name.
pub fn lookup<'a>(
    messages: &'a HashMap<String, &'a descriptor::Message>,
    type_name: &str,
) -> Option<&'a descriptor::Message> {
    let bare = type_name.trim_start_matches('.');
    let last = bare.rsplit('.').next().unwrap_or(bare);
    if let Some(message) = messages.get(bare) {
        return Some(*message);
    }
    if let Some(message) = messages.get(last) {
        return Some(*message);
    }
    // The nested messages are flattened: OuterInner.
    let flat: String = bare
        .split('.')
        .skip(1)
        .collect::<Vec<_>>()
        .concat();
    messages.get(&flat).copied()
}
