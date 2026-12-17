//! The MACHINE-SPEC of the core of the original.
//!
//! WHY
//! ---
//! The port of the original is written from the machine code of the engine:
//! the agent that writes the body of a function needs the TEXT of that code,
//! the functions that it calls, the literals that it builds, the types of the
//! contract that it touches and the callers that need it.  None of that was
//! in the tree: the evidence of the core (`core.json`) carried the COUNT of
//! the instructions, the names of the calls and the literals, but not the
//! instructions themselves.
//!
//! WHAT IT GIVES
//! -------------
//! One row per function of the work list of the port
//! (`artifacts/re/graph/port_worklist.tsv`, the ORDER of the port), with:
//!
//! * the FULL disassembly of the function: the text of rizin, every
//!   instruction with its address;
//! * the callees, with their names (a `bl` of AArch64 carries the offset of
//!   the callee, so the edges are read with arithmetic over the text);
//! * the literals, with their EXACT bytes and their length (a string of Go
//!   is a PAIR: the pointer and the length travel together);
//! * the types of the contract that the function touches, with the fields
//!   that it reads and the ones that it writes (the layout of the struct
//!   comes from the descriptor that the binary carries);
//! * the callers: the reverse edges of the call graph, the ones that say
//!   WHICH behaviour of the function matters.
//!
//! DETERMINISM
//! -----------
//! The bundle is the same in every run: the script of rizin is built from
//! the addresses in the same order every time, the session of rizin is fresh
//! and the text of the instructions carries no name of a flag (the name of a
//! flag depends on the state of the session).

use crate::callgraph::CallGraph;
use crate::dataflow;
use crate::descriptor;
use crate::handlers::{Insn, Map, Scan};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

/// One function of the work list of the port.
#[derive(Debug, Clone)]
pub struct WorkItem {
    /// The package of the original.
    pub package: String,
    /// The name of the function (the whole Go symbol).
    pub name: String,
    /// The file of the original.
    pub file: String,
    /// The line of the original.
    pub line: i32,
    /// The size of the function, in bytes.
    pub bytes: u64,
    /// The distance from the handler of the RPC (1 = called by a handler).
    pub distance: u32,
}

/// One literal of Go, with its exact bytes.
#[derive(Debug, Clone)]
pub struct Literal {
    /// The address of the bytes of the literal.
    pub va: u64,
    /// The length of the literal (the second half of the pair of Go).
    pub length: u64,
    /// The bytes themselves, verbatim.
    pub bytes: Vec<u8>,
    /// The text of the literal, when every byte is printable.
    pub text: Option<String>,
}

/// One field of the contract that a function touches.
#[derive(Debug, Clone)]
pub struct Field {
    /// The type of the contract that declares the field.
    pub type_name: String,
    /// The name of the field.
    pub field: String,
    /// The offset of the field in the struct of Go.
    pub offset: u64,
    /// Whether the function reads the field or writes it.
    pub access: &'static str,
}

/// The spec of one function of the core.
#[derive(Debug, Clone)]
pub struct Row {
    /// The name of the function (the whole Go symbol).
    pub name: String,
    /// The package of the original.
    pub package: String,
    /// The file of the original.
    pub file: String,
    /// The line of the original.
    pub line: i32,
    /// The size of the function, in bytes.
    pub size: u64,
    /// The address of the function.
    pub va: u64,
    /// The distance from the handler of the RPC.
    pub distance: u32,
    /// The FULL text of the disassembly (one instruction per line).
    pub disassembly: String,
    /// The number of instructions that were read.
    pub instructions: usize,
    /// The functions that it calls, with their names.
    pub callees: Vec<String>,
    /// The number of the INDIRECT calls (the dispatch of the interfaces of
    /// Go: the address of the callee is in a register, so the arithmetic of
    /// the call graph does not see it).
    pub indirect_calls: usize,
    /// The literals that it builds, with their exact bytes.
    pub literals: Vec<Literal>,
    /// The types of the contract that it touches.
    pub types: Vec<String>,
    /// The fields of the contract that it reads and the ones that it writes.
    pub fields: Vec<Field>,
    /// The functions that call it (the reverse edges of the call graph).
    pub callers: Vec<String>,
}

/// The summary of the bundle: the numbers that the report quotes.
#[derive(Debug, Clone)]
pub struct Summary {
    /// The number of the functions of the work list.
    pub functions: usize,
    /// The number of the functions whose disassembly was read.
    pub with_disassembly: usize,
    /// The number of the functions whose disassembly is EMPTY.
    pub without_disassembly: usize,
    /// The number of the instructions of the whole bundle.
    pub instructions: usize,
    /// The mean of the instructions per function.
    pub mean: usize,
    /// The median of the instructions per function.
    pub median: usize,
    /// The bytes of the code of the whole bundle.
    pub bytes: u64,
    /// The functions of the work list that the binary does not carry.
    pub unresolved: Vec<(WorkItem, String)>,
    /// The number of the callees that carry a name.
    pub named_callees: usize,
    /// The number of the callees that do NOT carry a name (an address).
    pub unnamed_callees: usize,
    /// The anchor of the layouts of the structs of the contract (the header
    /// of the generated struct of a message, measured with the offsets that
    /// the whole core touches).
    pub header: u64,
    /// The number of the literals of the whole bundle.
    pub literals: usize,
    /// The number of the types that the core touches.
    pub types: usize,
    /// The number of the fields that the core reads and the ones that it
    /// writes.
    pub fields: usize,
    /// The number of the reverse edges of the call graph.
    pub callers: usize,
    /// The number of the INDIRECT calls of the whole core.
    pub indirect_calls: usize,
}

/// Reads the work list of the port (the TSV that the call graph writes).
///
/// The order of the file IS the order of the port, so it is kept as it is.
pub fn read_worklist(path: &Path) -> Result<Vec<WorkItem>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("the work list {} could not be read: {e}", path.display()))?;
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 6 {
            return Err(format!(
                "the work list {} has a malformed line {}: {line}",
                path.display(),
                index + 1
            ));
        }
        out.push(WorkItem {
            package: cols[0].to_string(),
            name: cols[1].to_string(),
            file: cols[2].to_string(),
            line: cols[3].parse().unwrap_or(0),
            bytes: cols[4].parse().unwrap_or(0),
            distance: cols[5].parse().unwrap_or(0),
        });
    }
    Ok(out)
}

/// Resolves every item of the work list to a function of the call graph.
///
/// The work list carries the identity of the function (its name, its file,
/// its line and its size) and the graph knows the address of every function
/// of the original, so the address of an item is the one of the function
/// with the same identity.  The items that do not resolve are returned with
/// the reason, so the report says WHICH function is missing and WHY.
pub fn resolve(
    items: &[WorkItem],
    graph: &CallGraph,
) -> (Vec<Option<usize>>, Vec<(WorkItem, String)>) {
    let mut exact: HashMap<(String, String, i32, u64), usize> = HashMap::new();
    let mut by_file: HashMap<(String, String, u64), usize> = HashMap::new();
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, f) in graph.functions.iter().enumerate() {
        exact
            .entry((f.name.clone(), f.file.clone(), f.line, f.size))
            .or_insert(index);
        by_file
            .entry((f.name.clone(), f.file.clone(), f.size))
            .or_insert(index);
        by_name.entry(f.name.clone()).or_default().push(index);
    }
    let mut resolved: Vec<Option<usize>> = Vec::new();
    let mut unresolved = Vec::new();
    for item in items {
        let key = (item.name.clone(), item.file.clone(), item.line, item.bytes);
        if let Some(index) = exact.get(&key) {
            resolved.push(Some(*index));
            continue;
        }
        let key = (item.name.clone(), item.file.clone(), item.bytes);
        if let Some(index) = by_file.get(&key) {
            resolved.push(Some(*index));
            continue;
        }
        let candidates = by_name
            .get(&item.name)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
        if candidates.len() == 1 {
            resolved.push(Some(candidates[0]));
            continue;
        }
        let reason = if candidates.is_empty() {
            "the binary carries no function with that name".to_string()
        } else {
            format!(
                "the binary carries {} functions with that name and none of them is the one of the work list",
                candidates.len()
            )
        };
        unresolved.push((item.clone(), reason));
    }
    (resolved, unresolved)
}

/// The script of rizin that reads every block, in the order of the address.
///
/// MEASURED (rizin 0.9.1): the JSON of a disassembly (`pdj`) comes back
/// BROKEN when the code has a branch that goes backwards: 5,512 of the 6,225
/// functions of the core have at least one instruction marked as "invalid"
/// and the addresses go out of sync after it.  The TEXT is the one that is
/// read: it is complete and it is the same in every run.
///
/// The session is told to print the plain text: no color, no UTF8 arrows of
/// the flow, no comment of the memory and no name of a flag (the name of a
/// flag depends on the state of the session, and the state of the session
/// must not leak into the artifact).
pub fn script_of(blocks: &[(u64, u64)]) -> String {
    let mut script = String::new();
    script.push_str("e scr.utf8=false\n");
    script.push_str("e asm.comments=false\n");
    script.push_str("e asm.flags=false\n");
    script.push_str("e asm.lines=false\n");
    for (va, size) in blocks {
        script.push_str(&format!("echo ====MD:{va:#x}\n"));
        script.push_str(&format!("pD {} @ {va:#x}\n", (*size).max(4)));
        script.push_str("echo ====END\n");
    }
    script
}

/// Runs rizin ONCE and reads the text of every block.
///
/// One session for the WHOLE bundle: loading the 181 MB of the engine takes
/// 7.7 seconds, so one session per function would pay it 5,465 times.
/// The output is read as it comes, so the memory does not hold the 160 MB
/// of the text of rizin.
pub fn disassemble(
    rizin: &str,
    binary: &Path,
    blocks: &[(u64, u64)],
) -> Result<HashMap<u64, Vec<Insn>>, String> {
    let script_path = std::env::temp_dir().join("md-go2rust-corespec-rizin.txt");
    std::fs::write(&script_path, script_of(blocks))
        .map_err(|e| format!("the script of rizin could not be written: {e}"))?;
    let mut child = Command::new(rizin)
        .args(["-q", "-e", "scr.color=0", "-i"])
        .arg(&script_path)
        .arg(binary)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("rizin did not run: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("rizin did not open its output")?;
    let mut out: HashMap<u64, Vec<Insn>> = HashMap::new();
    let mut current: Option<u64> = None;
    let mut block: Vec<Insn> = Vec::new();
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        if let Some(rest) = line.strip_prefix("====MD:") {
            current = u64::from_str_radix(rest.trim().trim_start_matches("0x"), 16).ok();
            block.clear();
            continue;
        }
        if line.trim() == "====END" {
            if let Some(va) = current {
                out.insert(va, std::mem::take(&mut block));
            }
            current = None;
            block.clear();
            continue;
        }
        if current.is_some() {
            if let Some(insn) = parse_line(&line) {
                block.push(insn);
            }
        }
    }
    let _ = child.wait();
    Ok(out)
}

/// One line of the text of rizin: the address and the instruction.
fn parse_line(line: &str) -> Option<Insn> {
    let line = line.trim_start();
    let rest = line.strip_prefix("0x")?;
    let (address, text) = rest.split_once(char::is_whitespace)?;
    let va = u64::from_str_radix(address, 16).ok()?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let kind = match text.split_once(char::is_whitespace) {
        Some((mnemonic, _)) => mnemonic.to_string(),
        None => text.to_string(),
    };
    Some(Insn {
        offset: va,
        disasm: text.to_string(),
        kind,
        jump: None,
        raw: 0,
    })
}

/// The literals that the code of a function builds, with their EXACT bytes.
///
/// A string of Go is a PAIR: the pointer and the length travel together, so
/// the length is the one that the code moves into the register that is NEXT
/// to the one of the pointer.  The bytes are read from the binary itself,
/// so they are the bytes of the original and not a transcription.
pub fn literals_of(scan: &Scan, map: &Map, data: &[u8]) -> Vec<Literal> {
    let mut out: Vec<Literal> = Vec::new();
    for (index, reg, va) in &scan.pointers {
        let length = scan
            .lengths
            .iter()
            .filter(|(j, r, v)| {
                *j != *index
                    && (*r == *reg + 1 || *r + 1 == *reg)
                    && *v > 0
                    && *v <= 4096
                    && j.abs_diff(*index) <= 4
            })
            .min_by_key(|(j, _, _)| j.abs_diff(*index))
            .map(|(_, _, v)| *v);
        if let Some(length) = length {
            push_literal(&mut out, map, data, *va, length);
        }
    }
    // The strings that live in a global (the header of a Go string is a
    // pointer and its length, one after the other).
    for at in &scan.globals {
        let Some(header) = map.bytes(data, *at, 16) else {
            continue;
        };
        let pointer = u64::from_le_bytes(header[0..8].try_into().unwrap_or([0; 8]));
        let length = u64::from_le_bytes(header[8..16].try_into().unwrap_or([0; 8]));
        if pointer == 0 || length == 0 || length > 4096 {
            continue;
        }
        push_literal(&mut out, map, data, pointer, length);
    }
    out
}

/// Adds a literal to the list, without repeating it.
fn push_literal(out: &mut Vec<Literal>, map: &Map, data: &[u8], va: u64, length: u64) {
    if out.iter().any(|l| l.va == va && l.length == length) {
        return;
    }
    let Some(bytes) = map.bytes(data, va, length as usize) else {
        return;
    };
    let printable = bytes
        .iter()
        .all(|b| (0x20..0x7f).contains(b) || *b == b'\n' || *b == b'\t');
    let text = if printable {
        Some(String::from_utf8_lossy(bytes).to_string())
    } else {
        None
    };
    out.push(Literal {
        va,
        length,
        bytes: bytes.to_vec(),
        text,
    });
}

/// The contract of the original: the messages of the protobuf, by their name.
///
/// The descriptors that the binary carries are the FULL contract (494 files,
/// 12,967 messages): the name of every message and the name of every field
/// are in them.
pub struct Contract {
    /// The messages, by their full name (`.package.Name`) and by their name.
    pub messages: HashMap<String, descriptor::Message>,
    /// The full name of every message, by its bare name.
    pub full: HashMap<String, String>,
    /// The types of the request and of the response of every RPC method,
    /// with the service that declares it.
    pub rpc: HashMap<String, Vec<(String, String, String)>>,
}

impl Contract {
    /// Reads the contract of the descriptors of the binary.
    pub fn of(files: &[descriptor::FileDescriptor]) -> Contract {
        let mut messages: HashMap<String, descriptor::Message> = HashMap::new();
        let mut full: HashMap<String, String> = HashMap::new();
        let mut rpc: HashMap<String, Vec<(String, String, String)>> = HashMap::new();
        for file in files {
            for message in &file.messages {
                let name = format!(".{}.{}", file.package, message.name);
                messages.entry(name.clone()).or_insert_with(|| message.clone());
                messages
                    .entry(message.name.clone())
                    .or_insert_with(|| message.clone());
                full.entry(message.name.clone())
                    .or_insert_with(|| name.clone());
                for nested in &message.nested {
                    let flat = format!("{}{}", message.name, nested.name);
                    let nested_name = format!(".{}.{}", file.package, flat);
                    messages
                        .entry(nested_name.clone())
                        .or_insert_with(|| nested.clone());
                    messages
                        .entry(flat.clone())
                        .or_insert_with(|| nested.clone());
                    full.entry(flat.clone())
                        .or_insert_with(|| nested_name.clone());
                }
            }
            for service in &file.services {
                for method in &service.methods {
                    rpc.entry(method.name.clone()).or_default().push((
                        service.name.clone(),
                        method.input_type.clone(),
                        method.output_type.clone(),
                    ));
                }
            }
        }
        Contract {
            messages,
            full,
            rpc,
        }
    }

    /// The message of a type, by the name that the code carries.
    pub fn message(&self, type_name: &str) -> Option<&descriptor::Message> {
        let bare = type_name.trim_start_matches('.');
        if let Some(message) = self.messages.get(bare) {
            return Some(message);
        }
        let last = bare.rsplit('.').next().unwrap_or(bare);
        self.messages.get(last)
    }
}

/// The receiver of a Go symbol (`pkg.(*Server).Method` -> `Server`).
pub fn receiver_of(symbol: &str) -> Option<String> {
    let (prefix, _) = symbol.rsplit_once('.')?;
    if !prefix.ends_with(')') {
        return None;
    }
    let open = prefix.rfind("(*")?;
    let receiver = prefix.get(open + 2..prefix.len() - 1)?;
    if receiver.is_empty() {
        return None;
    }
    Some(receiver.to_string())
}

/// The types of the contract that a function touches.
///
/// Go spells the receiver of a method in the name of the function, so the
/// types are in the name of the function and in the names of the functions
/// that it calls.  A handler of an RPC also touches the types of its
/// request and of its response.
pub fn types_of(name: &str, callees: &[String], contract: &Contract) -> Vec<String> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(receiver) = receiver_of(name) {
        candidates.push(receiver);
    }
    for callee in callees {
        if let Some(receiver) = receiver_of(callee) {
            candidates.push(receiver);
        }
    }
    // The types of the request and of the response of the RPC that the
    // function serves (the name of a method of a service is the one that
    // the contract carries).
    //
    // MEASURED: 504 of the 780 names of the methods of the contract are
    // declared by MORE THAN ONE service, so the service that matches the
    // receiver of the function is the one that is kept (a client is never
    // the server of a service).
    if let Some((_, method)) = name.rsplit_once('.') {
        if let Some(pairs) = contract.rpc.get(method) {
            let receiver = receiver_of(name).unwrap_or_default();
            let mut chosen: Vec<&(String, String, String)> = Vec::new();
            for pair in pairs {
                if receiver.is_empty()
                    || receiver == "Server"
                    || service_matches(&pair.0, &receiver)
                {
                    chosen.push(pair);
                }
            }
            if chosen.is_empty() {
                chosen.push(&pairs[0]);
            }
            for (_, input, output) in chosen {
                candidates.push(input.clone());
                candidates.push(output.clone());
            }
        }
    }
    let mut out: Vec<String> = Vec::new();
    for candidate in candidates {
        let bare = candidate.trim_start_matches('.').to_string();
        let Some(message) = contract.message(&bare) else {
            continue;
        };
        let full = contract
            .full
            .get(&message.name)
            .cloned()
            .unwrap_or_else(|| message.name.clone());
        if !out.contains(&full) {
            out.push(full);
        }
    }
    out.sort();
    out
}

/// Whether the receiver of a function is the one of the service that
/// declares the method (`ExtensionServer` for `ExtensionServerService`).
fn service_matches(service: &str, receiver: &str) -> bool {
    service
        .to_lowercase()
        .starts_with(&receiver.to_lowercase())
}

/// The anchor of the layouts of the structs of the contract.
///
/// MEASURED (the generated Go of Google): the header of the struct of a
/// message is the same for every message (the state, the size cache and the
/// unknown fields), so the offsets that the code uses say which one it is.
/// The votes are counted in a `BTreeMap`, so the winner does not depend on
/// the order of a hash map.
pub fn header_of(samples: &[(descriptor::Message, Vec<u64>)]) -> u64 {
    let mut votes: BTreeMap<u64, usize> = BTreeMap::new();
    for (message, offsets) in samples {
        for header in dataflow::HEADER_CANDIDATES {
            let layout = dataflow::layout(message, header);
            let hits = offsets
                .iter()
                .filter(|offset| dataflow::field_at(&layout, **offset).is_some())
                .count();
            *votes.entry(header).or_insert(0) += hits;
        }
    }
    votes
        .iter()
        .max_by_key(|(header, hits)| (**hits, std::cmp::Reverse(**header)))
        .map(|(header, _)| *header)
        .unwrap_or(dataflow::HEADER_CANDIDATES[0])
}

/// The fields of the contract that a function reads and the ones that it
/// writes.
pub fn fields_of(
    types: &[String],
    contract: &Contract,
    header: u64,
    reads: &[u64],
    writes: &[u64],
) -> Vec<Field> {
    let mut out: Vec<Field> = Vec::new();
    for type_name in types {
        let Some(message) = contract.message(type_name) else {
            continue;
        };
        let layout = dataflow::layout(message, header);
        for offset in reads {
            if let Some(field) = dataflow::field_at(&layout, *offset) {
                out.push(Field {
                    type_name: type_name.clone(),
                    field: field.to_string(),
                    offset: *offset,
                    access: "read",
                });
            }
        }
        for offset in writes {
            if let Some(field) = dataflow::field_at(&layout, *offset) {
                out.push(Field {
                    type_name: type_name.clone(),
                    field: field.to_string(),
                    offset: *offset,
                    access: "write",
                });
            }
        }
    }
    out.sort_by(|a, b| {
        a.offset
            .cmp(&b.offset)
            .then(a.type_name.cmp(&b.type_name))
            .then(a.field.cmp(&b.field))
            .then(a.access.cmp(b.access))
    });
    out.dedup_by(|a, b| {
        a.offset == b.offset
            && a.type_name == b.type_name
            && a.field == b.field
            && a.access == b.access
    });
    out
}

/// The callers of every function of the graph: the reverse edges.
pub fn callers_of(graph: &CallGraph) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); graph.functions.len()];
    for (index, callees) in graph.calls.iter().enumerate() {
        for callee in callees {
            if *callee < out.len() {
                out[*callee].push(index);
            }
        }
    }
    out
}

/// The spec of the whole core: one row per function of the work list.
pub struct Spec {
    /// The rows, in the order of the work list.
    pub rows: Vec<Row>,
    /// The summary of the bundle.
    pub summary: Summary,
}

/// Builds the spec of the core.
///
/// The rows are in the order of the work list (the order of the port) and
/// the disassembly that was read is the one of rizin, verbatim.
pub fn spec_of(
    items: &[WorkItem],
    indexes: &[Option<usize>],
    graph: &CallGraph,
    insns: &HashMap<u64, Vec<Insn>>,
    callers: &[Vec<usize>],
    contract: &Contract,
    map: &Map,
    data: &[u8],
    unresolved: Vec<(WorkItem, String)>,
) -> Spec {
    // The names of the functions of the original, by address.
    let mut names: HashMap<u64, String> = HashMap::new();
    for f in &graph.functions {
        names.insert(f.va, f.name.clone());
    }
    let mut rows: Vec<Row> = Vec::new();
    // The samples for the anchor of the layouts: the message of the contract
    // and the offsets that the code touches.
    let mut samples: Vec<(descriptor::Message, Vec<u64>)> = Vec::new();
    // The pending rows: the fields need the anchor, which is measured with
    // the whole core.
    let mut pending: Vec<(usize, Vec<String>, Vec<u64>, Vec<u64>)> = Vec::new();
    for (item, index) in items.iter().zip(indexes.iter()) {
        // The functions that the binary does not carry are reported, not
        // faked: a row without code would be a lie.
        let Some(index) = index else {
            continue;
        };
        let function = &graph.functions[*index];
        let block = insns.get(&function.va).cloned().unwrap_or_default();
        let scan = crate::handlers::scan_of(&block, map, data);
        let literals = literals_of(&scan, map, data);
        let mut callees: Vec<String> = Vec::new();
        for (_, target) in &scan.calls {
            let name = match names.get(target) {
                Some(name) => name.clone(),
                None => format!("{target:#x}"),
            };
            if !callees.contains(&name) {
                callees.push(name);
            }
        }
        // The indirect calls: the dispatch of the interfaces of Go.  The
        // arithmetic of the call graph does not see them (the address of the
        // callee is in a register), but the porter sees them in the text of
        // the disassembly.
        let indirect_calls = block
            .iter()
            .filter(|i| i.kind == "blr" || i.kind == "br")
            .count();
        let types = types_of(&function.name, &callees, contract);
        let (reads, writes) = dataflow::accesses(&block);
        let mut caller_names: Vec<String> = callers
            .get(*index)
            .map(|list| list.iter().map(|c| graph.functions[*c].name.clone()).collect())
            .unwrap_or_default();
        caller_names.sort();
        caller_names.dedup();
        rows.push(Row {
            name: function.name.clone(),
            package: function.package.clone(),
            file: function.file.clone(),
            line: function.line,
            size: function.size,
            va: function.va,
            distance: item.distance,
            disassembly: block
                .iter()
                .map(|i| format!("{:#010x} {}", i.offset, i.disasm))
                .collect::<Vec<_>>()
                .join("\n"),
            instructions: block.len(),
            callees,
            indirect_calls,
            literals,
            types: types.clone(),
            fields: Vec::new(),
            callers: caller_names,
        });
        for type_name in &types {
            if let Some(message) = contract.message(type_name) {
                samples.push((message.clone(), reads.clone()));
                samples.push((message.clone(), writes.clone()));
            }
        }
        pending.push((rows.len() - 1, types, reads, writes));
    }
    // The anchor of the layouts of the structs (measured with the offsets
    // that the whole core touches).
    let header = header_of(&samples);
    for (row, types, reads, writes) in pending {
        rows[row].fields = fields_of(&types, contract, header, &reads, &writes);
    }
    // The summary of the bundle.
    let mut counts: Vec<usize> = rows.iter().map(|r| r.instructions).collect();
    counts.sort_unstable();
    let instructions: usize = counts.iter().sum();
    let median = if counts.is_empty() {
        0
    } else if counts.len() % 2 == 0 {
        (counts[counts.len() / 2 - 1] + counts[counts.len() / 2]) / 2
    } else {
        counts[counts.len() / 2]
    };
    let mean = if rows.is_empty() {
        0
    } else {
        instructions / rows.len()
    };
    let with_disassembly = rows.iter().filter(|r| !r.disassembly.is_empty()).count();
    let named_callees = rows
        .iter()
        .map(|r| r.callees.iter().filter(|c| !c.starts_with("0x")).count())
        .sum();
    let unnamed_callees = rows
        .iter()
        .map(|r| r.callees.iter().filter(|c| c.starts_with("0x")).count())
        .sum();
    let summary = Summary {
        functions: rows.len(),
        with_disassembly,
        without_disassembly: rows.len() - with_disassembly,
        instructions,
        mean,
        median,
        bytes: rows.iter().map(|r| r.size).sum(),
        unresolved,
        named_callees,
        unnamed_callees,
        header,
        literals: rows.iter().map(|r| r.literals.len()).sum(),
        types: rows.iter().map(|r| r.types.len()).sum(),
        fields: rows.iter().map(|r| r.fields.len()).sum(),
        callers: rows.iter().map(|r| r.callers.len()).sum(),
        indirect_calls: rows.iter().map(|r| r.indirect_calls).sum(),
    };
    Spec { rows, summary }
}

/// The bundle of the spec, as JSON.
///
/// The document is written by hand (and not with a map of a hash), so the
/// order of the keys is the one of the reader and the artifact is the same
/// in every run.
pub fn to_json(spec: &Spec) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"functions\": {},\n", spec.summary.functions));
    out.push_str(&format!(
        "  \"with_disassembly\": {},\n",
        spec.summary.with_disassembly
    ));
    out.push_str(&format!(
        "  \"without_disassembly\": {},\n",
        spec.summary.without_disassembly
    ));
    out.push_str(&format!("  \"instructions\": {},\n", spec.summary.instructions));
    out.push_str(&format!("  \"instructions_mean\": {},\n", spec.summary.mean));
    out.push_str(&format!(
        "  \"instructions_median\": {},\n",
        spec.summary.median
    ));
    out.push_str(&format!("  \"bytes\": {},\n", spec.summary.bytes));
    out.push_str(&format!(
        "  \"named_callees\": {},\n",
        spec.summary.named_callees
    ));
    out.push_str(&format!(
        "  \"unnamed_callees\": {},\n",
        spec.summary.unnamed_callees
    ));
    out.push_str(&format!("  \"header\": {},\n", spec.summary.header));
    out.push_str(&format!(
        "  \"literals\": {},\n",
        spec.summary.literals
    ));
    out.push_str(&format!("  \"types\": {},\n", spec.summary.types));
    out.push_str(&format!("  \"fields\": {},\n", spec.summary.fields));
    out.push_str(&format!("  \"callers\": {},\n", spec.summary.callers));
    out.push_str(&format!(
        "  \"indirect_calls\": {},\n",
        spec.summary.indirect_calls
    ));
    out.push_str("  \"unresolved\": [");
    for (index, (item, reason)) in spec.summary.unresolved.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "\n    {{\"name\": {}, \"reason\": {}}}",
            quote(&item.name),
            quote(reason)
        ));
    }
    if !spec.summary.unresolved.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("],\n");
    out.push_str("  \"rows\": [\n");
    for (index, row) in spec.rows.iter().enumerate() {
        if index > 0 {
            out.push_str(",\n");
        }
        out.push_str("    {");
        out.push_str(&format!("\"name\": {}, ", quote(&row.name)));
        out.push_str(&format!("\"package\": {}, ", quote(&row.package)));
        out.push_str(&format!("\"file\": {}, ", quote(&row.file)));
        out.push_str(&format!("\"line\": {}, ", row.line));
        out.push_str(&format!("\"size\": {}, ", row.size));
        out.push_str(&format!("\"va\": {}, ", quote(&format!("{:#x}", row.va))));
        out.push_str(&format!("\"distance\": {}, ", row.distance));
        out.push_str(&format!("\"instructions\": {}, ", row.instructions));
        out.push_str(&format!("\"indirect_calls\": {}, ", row.indirect_calls));
        out.push_str(&format!("\"callees\": {}", list(&row.callees)));
        out.push_str(&format!(", \"literals\": {}", literals_json(&row.literals)));
        out.push_str(&format!(", \"types\": {}", list(&row.types)));
        out.push_str(&format!(", \"fields\": {}", fields_json(&row.fields)));
        out.push_str(&format!(", \"callers\": {}", list(&row.callers)));
        out.push_str(&format!(", \"disassembly\": {}", quote(&row.disassembly)));
        out.push('}');
    }
    out.push_str("\n  ]\n}\n");
    out
}

/// The queue of the port: one line per function, in the order of the work
/// list, with the cost (the bytes and the callees) and the benefit (the
/// distance from the handler of the RPC and the callers).
pub fn to_queue(spec: &Spec) -> String {
    let mut out = String::new();
    out.push_str("# package\tfunction\tfile\tline\tbytes\tinstructions\tcallees\tcallers\tdistance\n");
    for row in &spec.rows {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            row.package,
            row.name,
            row.file,
            row.line,
            row.size,
            row.instructions,
            row.callees.len(),
            row.callers.len(),
            row.distance
        ));
    }
    out
}

/// A string of JSON, with its quotes.
fn quote(text: &str) -> String {
    json!(text).to_string()
}

/// A list of strings, as JSON.
fn list(items: &[String]) -> String {
    let mut out = String::from("[");
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&quote(item));
    }
    out.push(']');
    out
}

/// The literals of a row, as JSON.
fn literals_json(literals: &[Literal]) -> String {
    let mut out = String::from("[");
    for (index, literal) in literals.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let mut hex = String::with_capacity(literal.bytes.len() * 2);
        for byte in &literal.bytes {
            hex.push_str(&format!("{byte:02x}"));
        }
        out.push_str(&format!(
            "{{\"va\": {}, \"length\": {}, \"bytes\": {}, \"text\": {}}}",
            quote(&format!("{:#x}", literal.va)),
            literal.length,
            quote(&hex),
            match &literal.text {
                Some(text) => quote(text),
                None => "null".to_string(),
            }
        ));
    }
    out.push(']');
    out
}

/// The fields of a row, as JSON.
fn fields_json(fields: &[Field]) -> String {
    let mut out = String::from("[");
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"type\": {}, \"field\": {}, \"offset\": {}, \"access\": {}}}",
            quote(&field.type_name),
            quote(&field.field),
            field.offset,
            quote(field.access)
        ));
    }
    out.push(']');
    out
}
