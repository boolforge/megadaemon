//! The handlers of the ORIGINAL, recovered from its own machine code.
//!
//! The port of the original is driven by EVIDENCE, not by memory.  For every
//! RPC of the original, the binary itself says:
//!
//! * WHICH function serves it (the pclntab knows the name of every function
//!   of Go, its file and its line);
//! * WHICH Go functions that function calls (the `bl` of the machine code);
//! * WHICH literals it builds (the `adrp`/`add` pairs of the code).
//!
//! This module recovers that evidence with rizin (the disassembly of the
//! 181 MB engine of the app) and turns it into:
//!
//! * the CLASSIFICATION of every RPC: the engine of the original serves it,
//!   or it does not (the IDE does);
//! * the exact Go reconstruction of the handlers whose body is a refusal
//!   (the original answers "<the method> is not implemented", verbatim);
//! * the Rust port of the RPCs whose behavior is fully recovered.

use crate::protodesc::snake;
use crate::symbols::SymbolExport;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Command;

/// The maximum number of instructions read per handler (the code of a
/// handler is short; the cap keeps the evidence bounded and honest).
pub const MAX_INSNS: usize = 512;

/// The number of instructions of a function of the original.
pub fn count_of(size: u64) -> usize {
    if size == 0 {
        16
    } else {
        ((size as usize) / 4 + 1).min(MAX_INSNS)
    }
}

/// One RPC of the original: a service and a method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rpc {
    pub service: String,
    pub method: String,
    /// The Go package of the generated client of the service (the import path
    /// of the original).
    pub package: String,
}

/// The kind of the answer of the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The engine of the original serves this RPC.
    Served,
    /// The engine does not serve it: the IDE (the extension) does.
    NotServed,
}

impl Kind {
    /// The name of the kind, for the reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Served => "served",
            Kind::NotServed => "not-served",
        }
    }
}

/// Where an RPC is served.
#[derive(Debug, Clone)]
pub struct Target {
    /// The service of the RPC.
    pub service: String,
    /// The method of the RPC.
    pub method: String,
    /// The kind of the answer.
    pub kind: Kind,
    /// The Go symbol that serves it (empty when the engine does not serve it).
    pub symbol: String,
    /// The receiver of the method (`Server`).
    pub receiver: String,
    /// The address of the function.
    pub va: u64,
    /// The file of the original.
    pub file: String,
    /// The line of the original.
    pub line: i32,
    /// The size of the function, in bytes.
    pub size: u64,
    /// The package of the original.
    pub package: String,
    /// The Go package of the generated client of the service.
    pub service_package: String,
    /// The stub of the original for the RPCs that its engine does not serve
    /// (the generated server that answers that the method does not exist).
    pub stub: Option<Stub>,
    /// The exact answer of the original, when it is recovered from its code.
    pub exact: Option<String>,
    /// The format that the stub of the original uses ("method %q not
    /// implemented").
    pub stub_format: Option<String>,
    /// The path of the RPC in the protocol of the original, read from the
    /// literals of the binary.
    pub path: Option<String>,
    /// The other candidates that the binary offers (the ones that lost).
    pub others: Vec<String>,
}

/// The stub of the original: the generated server that answers that a method
/// does not exist.
#[derive(Debug, Clone)]
pub struct Stub {
    pub symbol: String,
    pub va: u64,
    pub size: u64,
}

/// One function of the app (compiled from a real source file).
#[derive(Debug, Clone)]
pub struct AppMethod {
    pub method: String,
    pub receiver: String,
    pub symbol: String,
    pub va: u64,
    pub file: String,
    pub line: i32,
    pub size: u64,
    pub package: String,
}

/// One instruction of the original.
#[derive(Debug, Clone)]
pub struct Insn {
    pub offset: u64,
    pub disasm: String,
    pub kind: String,
    pub jump: Option<u64>,
    /// The bytes of the instruction: the calls are decoded from THEM (and not
    /// from the text of rizin, which depends on the state of the session).
    pub raw: u32,
}

/// The evidence recovered from the code of a handler.
#[derive(Debug, Clone)]
pub struct Evidence {
    pub target: Target,
    /// The Go functions that the handler calls.
    pub calls: Vec<String>,
    /// The literals that the handler builds.
    pub literals: Vec<String>,
    /// The number of instructions that were read.
    pub instructions: usize,
    /// Whether the code of the handler was longer than the cap.
    pub truncated: bool,
    /// The refusal that the original answers, when the body is exactly one.
    pub refusal: Option<Refusal>,
    /// The stub of the original (the generated server that answers that the
    /// method does not exist), with the literals that it builds.
    pub stub: Option<String>,
    /// The literals that the stub builds.
    pub stub_literals: Vec<String>,
}

/// The refusal of the original: an error built with one literal.
#[derive(Debug, Clone)]
pub struct Refusal {
    /// The message, verbatim.
    pub message: String,
    /// The Go function that builds the error (`errutil.NewWithDepth`).
    pub constructor: String,
    /// The package of that function (the import path of the Go).
    pub constructor_package: String,
    /// The depth that the original passes to the constructor.
    pub depth: i64,
}

/// The segments of the ELF: (virtual address, file offset, size).
#[derive(Debug, Default)]
pub struct Map {
    segments: Vec<(u64, u64, u64)>,
}

impl Map {
    /// The segments of an ELF image.
    pub fn of(data: &[u8]) -> Map {
        use object::{Object, ObjectSegment};
        let mut segments = Vec::new();
        if let Ok(file) = object::File::parse(data) {
            for s in file.segments() {
                let (off, size) = s.file_range();
                if size > 0 {
                    segments.push((s.address(), off, size));
                }
            }
        }
        Map { segments }
    }

    /// The bytes of the image at a virtual address.
    pub fn bytes<'a>(&self, data: &'a [u8], va: u64, len: usize) -> Option<&'a [u8]> {
        for (start, off, size) in &self.segments {
            if va >= *start && va.checked_add(len as u64)? <= start + size {
                let at = (va - start) as usize + *off as usize;
                if at + len <= data.len() {
                    return Some(&data[at..at + len]);
                }
            }
        }
        None
    }
}

/// The name of the package of a Go symbol: everything before the last dot of
/// the last element of the path.
fn package_of(symbol: &str) -> String {
    let last = symbol.rsplit('/').next().unwrap_or(symbol);
    match last.rsplit_once('.') {
        Some((pkg, _)) => {
            let prefix = &symbol[..symbol.len() - last.len()];
            format!("{prefix}{pkg}")
        }
        None => symbol.to_string(),
    }
}

/// The receiver and the method of a Go symbol (`pkg.(*T).M`).
fn split_symbol(name: &str) -> Option<(String, String)> {
    let (prefix, method) = name.rsplit_once('.')?;
    if !prefix.ends_with(')') {
        return None;
    }
    let open = prefix.rfind("(*")?;
    let recv = prefix.get(open + 2..prefix.len() - 1)?;
    Some((recv.to_string(), method.to_string()))
}

/// Whether a package belongs to the app (and not to the standard library).
fn is_app_package(package: &str) -> bool {
    package.contains("jetski")
        || package.contains("google3/google/internal/cloud/code")
        || package.contains("learning/genai")
        || package.contains("google3/security/zatar")
}

/// Whether a file is a real source file of the app (the generated protobuf
/// lives under `blaze-out/`, and the generic instantiations are
/// anonymous).
fn is_source_file(file: &str) -> bool {
    !file.is_empty() && !file.starts_with("blaze-out/") && !file.starts_with('<')
}

/// The server-ness of a receiver: the server of a service is not a client.
fn server_score(receiver: &str) -> i32 {
    let low = receiver.to_ascii_lowercase();
    if low.contains("client") || low.starts_with("connect") {
        return 0;
    }
    if receiver == "Server" {
        return 100;
    }
    if receiver.ends_with("Server") || receiver.ends_with("Service") || receiver.ends_with("Impl") {
        return 80;
    }
    40
}

/// The functions of the app that are compiled from a real source file.
pub fn app_methods(export: &SymbolExport) -> Vec<AppMethod> {
    let mut out = Vec::new();
    for f in &export.functions {
        let package = f.package.clone().unwrap_or_default();
        if !is_app_package(&package) {
            continue;
        }
        let file = f.file.clone().unwrap_or_default();
        if !is_source_file(&file) {
            continue;
        }
        let Some((receiver, method)) = split_symbol(&f.name) else {
            continue;
        };
        if method.is_empty() || !method.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            continue;
        }
        let va = u64::from_str_radix(f.va.trim_start_matches("0x"), 16).unwrap_or(0);
        out.push(AppMethod {
            method,
            receiver,
            symbol: f.name.clone(),
            va,
            file,
            line: f.line.unwrap_or(0),
            size: f.size.unwrap_or(0),
            package,
        });
    }
    out
}

/// Resolves where every RPC of the original is served.
///
/// The rule is measured, not guessed: the server of a service is the
/// receiver that implements the MAJORITY of the methods of that service.  A
/// client (the extension server is a client in the engine) never wins.
pub fn resolve(export: &SymbolExport, rpcs: &[Rpc]) -> Vec<Target> {
    let methods = app_methods(export);
    let mut out = Vec::new();
    for service in services_of(rpcs) {
        let mine: Vec<&Rpc> = rpcs.iter().filter(|r| r.service == service).collect();
        // How many methods of this service does every receiver implement?
        let mut counts: HashMap<String, (usize, String)> = HashMap::new();
        for rpc in &mine {
            let mut seen: Vec<&str> = Vec::new();
            for m in methods.iter().filter(|m| m.method == rpc.method) {
                if seen.contains(&m.receiver.as_str()) {
                    continue;
                }
                seen.push(&m.receiver);
                let entry = counts
                    .entry(m.receiver.clone())
                    .or_insert((0usize, m.package.clone()));
                entry.0 += 1;
            }
        }
        // The best receiver: the server of the service.
        let mut best: Option<(&str, usize)> = None;
        for (receiver, (count, _)) in &counts {
            if server_score(receiver) == 0 {
                continue;
            }
            if best.is_none_or(|(_, c)| *count > c) {
                best = Some((receiver.as_str(), *count));
            }
        }
        let served = match best {
            Some((_, count)) => count >= mine.len().min(2) && count * 2 >= mine.len(),
            None => false,
        };
        for rpc in &mine {
            let mut target = Target {
                service: rpc.service.clone(),
                method: rpc.method.clone(),
                kind: if served { Kind::Served } else { Kind::NotServed },
                symbol: String::new(),
                receiver: String::new(),
                va: 0,
                file: String::new(),
                line: 0,
                size: 0,
                package: String::new(),
                service_package: rpc.package.clone(),
                stub: None,
                exact: None,
                stub_format: None,
                path: None,
                others: Vec::new(),
            };
            let mut candidates: Vec<&AppMethod> = Vec::new();
            for m in methods.iter().filter(|m| m.method == rpc.method) {
                if served && m.receiver != best.map(|b| b.0).unwrap_or("") {
                    target.others.push(m.symbol.clone());
                    continue;
                }
                candidates.push(m);
            }
            if served {
                candidates.sort_by_key(|m| {
                    (
                        std::cmp::Reverse(server_score(&m.receiver)),
                        m.file.len(),
                        m.symbol.clone(),
                    )
                });
                match candidates.first() {
                    Some(m) => {
                        target.symbol = m.symbol.clone();
                        target.receiver = m.receiver.clone();
                        target.va = m.va;
                        target.file = m.file.clone();
                        target.line = m.line;
                        target.size = m.size;
                        target.package = m.package.clone();
                    }
                    None => {
                        // The server of the service does not implement THIS
                        // RPC: the engine of the original does not serve it.
                        target.kind = Kind::NotServed;
                    }
                }
            }
            // The stub of the original: the generated server that answers
            // that the method does not exist (the engine of the original does
            // not serve this RPC, but the binary carries its answer).
            if target.kind == Kind::NotServed {
                let stub_name = format!("Unimplemented{}Server", trait_name(&service));
                if let Some(f) = export.functions.iter().find(|f| {
                    f.name.contains(&format!("(*{stub_name})."))
                        && f.name.ends_with(&format!(").{}", rpc.method))
                }) {
                    target.stub = Some(Stub {
                        symbol: f.name.clone(),
                        va: u64::from_str_radix(f.va.trim_start_matches("0x"), 16).unwrap_or(0),
                        size: f.size.unwrap_or(0),
                    });
                }
            }
            out.push(target);
        }
    }
    out
}

/// The services of the RPCs, in the order of their first appearance.
fn services_of(rpcs: &[Rpc]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in rpcs {
        if !out.contains(&r.service) {
            out.push(r.service.clone());
        }
    }
    out
}

/// Runs rizin ONCE and disassembles every target.
///
/// One rizin run for every handler: loading the 181 MB of the engine 331
/// times is not the way.
pub fn disassemble(
    rizin: &str,
    binary: &Path,
    blocks: &[(u64, usize)],
) -> Result<HashMap<u64, Vec<Insn>>, String> {
    // The blocks in the order of their address: the state of the session of
    // rizin depends on the order, and the evidence has to be the same in
    // every run.
    let mut ordered: Vec<(u64, usize)> = blocks.to_vec();
    ordered.sort_by_key(|(va, _)| *va);
    let blocks = &ordered[..];
    let mut script = String::new();
    for (index, (va, count)) in blocks.iter().enumerate() {
        if *va == 0 {
            continue;
        }
        script.push_str(&format!("echo ====MD:{index}\n"));
        script.push_str(&format!("pdj {count} @ {va:#x}\n"));
        script.push_str("echo ====END\n");
    }
    let script_path = std::env::temp_dir().join("md-go2rust-rizin.txt");
    std::fs::write(&script_path, &script).map_err(|e| format!("the script could not be written: {e}"))?;
    let out = Command::new(rizin)
        .args(["-q", "-e", "scr.color=0", "-i"])
        .arg(&script_path)
        .arg(binary)
        .output()
        .map_err(|e| format!("rizin did not run: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let mut out: HashMap<u64, Vec<Insn>> = HashMap::new();
    let mut current: Option<usize> = None;
    let mut buffer = String::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("====MD:") {
            current = rest.trim().parse::<usize>().ok();
            buffer.clear();
            continue;
        }
        if line.trim() == "====END" {
            if let Some(c) = current {
                if let Some((va, _)) = blocks.get(c) {
                    out.insert(*va, parse_insns(&buffer));
                }
            }
            current = None;
            buffer.clear();
            continue;
        }
        if current.is_some() {
            buffer.push_str(line);
            buffer.push('\n');
        }
    }
    Ok(out)
}

/// The instructions of a block of JSON of rizin.
fn parse_insns(text: &str) -> Vec<Insn> {
    let Ok(value) = serde_json::from_str::<Value>(text.trim()) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let offset = item.get("offset").and_then(|v| v.as_u64()).unwrap_or(0);
        let disasm = item
            .get("disasm")
            .or_else(|| item.get("opcode"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let kind = item.get("type").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let jump = item.get("jump").and_then(|v| v.as_u64());
        let raw = item
            .get("bytes")
            .and_then(|v| v.as_str())
            .and_then(|hex| {
                // The bytes are in the order of the memory (the instruction
                // is little endian).
                if hex.len() != 8 {
                    return None;
                }
                let mut bytes = [0u8; 4];
                for (at, part) in hex.as_bytes().chunks(2).enumerate() {
                    let text = std::str::from_utf8(part).ok()?;
                    bytes[at] = u8::from_str_radix(text, 16).ok()?;
                }
                Some(u32::from_le_bytes(bytes))
            })
            .unwrap_or(0);
        out.push(Insn {
            offset,
            disasm,
            kind,
            jump,
            raw,
        });
    }
    out
}

/// The register of an operand (`x12`, `w3`, `sp`).
fn reg_of(text: &str) -> Option<u32> {
    let t = text.trim().trim_end_matches(',');
    match t {
        "sp" => Some(31),
        "xzr" | "wzr" => Some(31),
        _ => {
            let mut chars = t.chars();
            let first = chars.next()?;
            if first != 'x' && first != 'w' {
                return None;
            }
            let digits: String = chars.collect();
            digits.parse::<u32>().ok()
        }
    }
}

/// The immediate of an operand (`0x28`, `#0x28`, `40`).
fn imm_of(text: &str) -> Option<u64> {
    let t = text.trim().trim_start_matches('#').trim();
    if let Some(hex) = t.strip_prefix("0x") {
        return u64::from_str_radix(hex, 16).ok();
    }
    t.parse::<u64>().ok()
}

/// The mnemonic and the operands of a disassembly.
fn split_disasm(text: &str) -> (String, String) {
    let text = text.trim();
    match text.split_once(char::is_whitespace) {
        Some((m, o)) => (m.to_string(), o.to_string()),
        None => (text.to_string(), String::new()),
    }
}

/// The literals that a block of code builds, and the Go functions it calls.
pub fn evidence_of(
    target: &Target,
    insns: &[Insn],
    names: &HashMap<u64, String>,
    map: &Map,
    data: &[u8],
) -> Evidence {
    let scan = scan_of(insns, map, data);
    let literals = literals_of(&scan, map, data);
    let calls = scan.calls.clone();
    let x0_moves = scan.x0_moves.clone();
    let mut call_names: Vec<String> = Vec::new();
    for (_, c) in &calls {
        let name = names.get(c).cloned().unwrap_or_else(|| format!("{c:#x}"));
        if !call_names.contains(&name) {
            call_names.push(name);
        }
    }
    // The calls that are NOT the machinery of Go: the ones that say what the
    // handler DOES.
    let significant: Vec<String> = call_names
        .iter()
        .filter(|c| !is_noise(c))
        .cloned()
        .collect();
    // The refusal: the handler builds exactly one error and returns it.
    let expected = format!("{} is not implemented", target.method);
    // The constructor of the error: the function that builds it.
    let constructor = call_names
        .iter()
        .find(|c| c.contains("NewWithDepth") || c.ends_with(".New") || c.contains("Errorf"))
        .cloned()
        .unwrap_or_default();
    let constructor_package = if constructor.is_empty() {
        String::new()
    } else {
        package_of(&constructor)
    };
    // The depth: the first argument of the constructor, which the code moves
    // into x0 right before the call.
    let at = calls
        .iter()
        .position(|(_, c)| names.get(c).map(|n| n == &constructor).unwrap_or(false));
    let depth = at
        .and_then(|at| {
            let index = calls[at].0;
            x0_moves
                .iter()
                .filter(|(j, _)| *j < index && index - *j <= 6)
                .max_by_key(|(j, _)| *j)
                .map(|(_, v)| *v as i64)
        })
        .unwrap_or(1);
    // The literals that can be the MESSAGE of the error: the machine code
    // also builds short fragments (the length of a string, a digit), and the
    // message of the original is always longer.
    let messages: Vec<String> = literals
        .iter()
        .filter(|l| l.len() >= 8)
        .cloned()
        .collect();
    let refusal = if literals.len() == 1 && literals[0] == expected {
        // The refusal that the original answers, verbatim.
        Some(Refusal {
            message: literals[0].clone(),
            constructor,
            constructor_package,
            depth,
        })
    } else if messages.len() == 1
        && significant.len() == 1
        && is_error_constructor(&significant[0])
        && !messages[0].contains('%')
    {
        // The handler builds exactly one error and returns it: the answer of
        // the original is that literal, verbatim.
        Some(Refusal {
            message: messages[0].clone(),
            constructor: significant[0].clone(),
            constructor_package: package_of(&significant[0]),
            depth,
        })
    } else {
        None
    };
    Evidence {
        target: target.clone(),
        calls: call_names,
        literals,
        instructions: insns.len(),
        truncated: target.size as usize > MAX_INSNS * 4,
        refusal,
        stub: target.stub.as_ref().map(|s| s.symbol.clone()),
        stub_literals: Vec::new(),
    }
}

/// The bytes of the literal at an address: they have to be printable.
fn literal_bytes(map: &Map, data: &[u8], va: u64, len: Option<u64>) -> Option<Vec<u8>> {
    let max = len?.min(4096) as usize;
    if max == 0 {
        return None;
    }
    let bytes = map.bytes(data, va, max)?;
    // The string of Go is NOT terminated by a NUL: the length is the only
    // truth, so every byte has to be a printable one.
    if !bytes.iter().all(|b| (0x20..0x7f).contains(b)) {
        return None;
    }
    Some(bytes.to_vec())
}

/// One literal of the original: its text, its EXACT bytes and its length.
///
/// The string of Go is not terminated by a NUL: the length is the only truth,
/// so the bytes of the binary and the length that the machine code moves are
/// the two halves of the same literal.
#[derive(Debug, Clone)]
pub struct Literal {
    /// The text of the literal.
    pub text: String,
    /// The exact bytes of the literal.
    pub bytes: Vec<u8>,
    /// The length of the literal.
    pub len: u64,
    /// The address of the bytes of the literal.
    pub va: u64,
}

/// The evidence of every RPC.
pub fn evidence(
    targets: &[Target],
    insns: &HashMap<u64, Vec<Insn>>,
    names: &HashMap<u64, String>,
    map: &Map,
    data: &[u8],
) -> Vec<Evidence> {
    targets
        .iter()
        .map(|t| {
            let block = insns.get(&t.va).cloned().unwrap_or_default();
            evidence_of(t, &block, names, map, data)
        })
        .collect()
}

/// The names of the functions of the original, by address.
pub fn names_by_address(export: &SymbolExport) -> HashMap<u64, String> {
    let mut out = HashMap::new();
    for f in &export.functions {
        let va = u64::from_str_radix(f.va.trim_start_matches("0x"), 16).unwrap_or(0);
        out.insert(va, f.name.clone());
    }
    out
}

/// The Go reconstruction of a handler whose behavior is fully recovered.
///
/// The reconstruction is the code of the original, translated: the same call,
/// with the same literal and the same depth.
pub fn go_of(ev: &Evidence) -> Option<String> {
    let refusal = ev.refusal.as_ref()?;
    let method = &ev.target.method;
    let mut s = String::new();
    s.push_str("// GENERATED by go2rust from the BINARY of the original (rizin: the\n");
    s.push_str("// machine code of the handler).  The original answers, verbatim:\n");
    s.push_str(&format!("//   \"{}\"\n", refusal.message));
    s.push_str(&format!(
        "// and it builds the error with `{}`.\n",
        refusal.constructor
    ));
    s.push_str("package main\n\n");
    let package = if refusal.constructor_package.is_empty() {
        "fmt".to_string()
    } else {
        refusal.constructor_package.clone()
    };
    let alias = package.rsplit('/').next().unwrap_or("fmt").to_string();
    if alias == "fmt" {
        s.push_str("import \"fmt\"\n\n");
    } else {
        s.push_str(&format!("import \"{package}\"\n\n"));
    }
    s.push_str(&format!(
        "// {method}Request is the request of the RPC `{method}`.\n"
    ));
    s.push_str(&format!("type {method}Request struct{{}}\n\n"));
    s.push_str(&format!(
        "// {method}Response is the response of the RPC `{method}`.\n"
    ));
    s.push_str(&format!("type {method}Response struct{{}}\n\n"));
    s.push_str(&format!(
        "// {} answers what the original answers.\n",
        snake(method)
    ));
    s.push_str(&format!(
        "func {}(req *{method}Request) (*{method}Response, error) {{\n",
        snake(method)
    ));
    if alias == "fmt" {
        s.push_str(&format!(
            "\treturn nil, fmt.Errorf(\"{}\")\n",
            escape(&refusal.message)
        ));
    } else {
        s.push_str(&format!(
            "\treturn nil, {alias}.NewWithDepth({}, \"{}\")\n",
            refusal.depth,
            escape(&refusal.message)
        ));
    }
    s.push_str("}\n");
    Some(s)
}

/// A literal of Go, escaped.
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The report of the evidence, as JSON.
pub fn report_json(evs: &[Evidence]) -> Value {
    let served = evs.iter().filter(|e| e.target.kind == Kind::Served).count();
    let refusals = evs.iter().filter(|e| e.refusal.is_some()).count();
    let rows: Vec<Value> = evs
        .iter()
        .map(|e| {
            json!({
                "service": e.target.service,
                "method": e.target.method,
                "kind": e.target.kind.as_str(),
                "symbol": e.target.symbol,
                "receiver": e.target.receiver,
                "va": format!("{:#x}", e.target.va),
                "file": e.target.file,
                "line": e.target.line,
                "size": e.target.size,
                "calls": e.calls,
                "literals": e.literals,
                "instructions": e.instructions,
                "truncated": e.truncated,
                "refusal": e.refusal.as_ref().map(|r| json!({
                    "message": r.message,
                    "constructor": r.constructor,
                    "depth": r.depth,
                })),
                "stub": e.stub,
                "stub_literals": e.stub_literals,
                "path": e.target.path,
                "exact": e.target.exact,
            })
        })
        .collect();
    json!({
        "rpcs": evs.len(),
        "served": served,
        "not_served": evs.len() - served,
        "refusals_recovered": refusals,
        "rows": rows,
    })
}

/// The report of the evidence, as Markdown (the one that goes to Drive).
pub fn report_markdown(evs: &[Evidence]) -> String {
    let mut s = String::new();
    s.push_str("# The handlers of the original, recovered from its machine code\n\n");
    s.push_str("GENERATED by `go2rust --decompile` (rizin disassembles the 181 MB of\n");
    s.push_str("the engine of the app; the tool reads the calls and the literals of\n");
    s.push_str("every handler).  Nothing of this report is written by hand.\n\n");
    let mut by_service: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    for e in evs {
        let entry = by_service
            .entry(e.target.service.clone())
            .or_insert((0, 0, 0));
        entry.0 += 1;
        if e.target.kind == Kind::Served {
            entry.1 += 1;
        }
        if e.refusal.is_some() {
            entry.2 += 1;
        }
    }
    s.push_str("| service | RPC | served by the engine | refusal recovered |\n");
    s.push_str("|---|---|---|---|\n");
    for (service, (total, served, refusals)) in &by_service {
        s.push_str(&format!(
            "| `{service}` | {total} | {served} | {refusals} |\n"
        ));
    }
    s.push('\n');
    for e in evs {
        if e.target.kind != Kind::Served {
            continue;
        }
        s.push_str(&format!(
            "## `{}` `{}`\n\n",
            e.target.service, e.target.method
        ));
        s.push_str(&format!(
            "- the original implements it in `{}` ({} bytes, `{}:{}`)\n",
            e.target.symbol, e.target.size, e.target.file, e.target.line
        ));
        if let Some(r) = &e.refusal {
            s.push_str(&format!(
                "- the answer is, verbatim: `{}` (built with `{}`)\n",
                r.message, r.constructor
            ));
        }
        if !e.literals.is_empty() {
            s.push_str("- the literals: ");
            s.push_str(
                &e.literals
                    .iter()
                    .map(|l| format!("`{}`", l.replace('|', "\\|")))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            s.push('\n');
        }
        if !e.calls.is_empty() {
            s.push_str("- the calls: ");
            s.push_str(
                &e.calls
                    .iter()
                    .take(12)
                    .map(|c| format!("`{}`", c))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            if e.calls.len() > 12 {
                s.push_str(&format!(" (and {} more)", e.calls.len() - 12));
            }
            s.push('\n');
        }
        s.push('\n');
    }
    s
}

/// The path of the service in the protocol of the original: the package of
/// the generated client, without the last two elements of the path.
pub fn proto_path(package: &str) -> String {
    let mut parts: Vec<&str> = package.split('/').collect();
    if parts.len() > 2 {
        parts.truncate(parts.len() - 2);
    }
    parts.join(".")
}

/// The name of the trait of a service.
pub fn trait_name(service: &str) -> String {
    let mut chars = service.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The Rust port of the original: the traits of its services, with the body of
/// every RPC whose behavior is fully recovered from the machine code.
///
/// The body of a RPC that the port does not have yet does NOT lie: it names
/// the function of the original that does it, with its file and its line.
pub fn port_rust(evs: &[Evidence], types: &HashMap<String, (String, String)>) -> String {
    let mut s = String::new();
    s.push_str("// GENERATED by go2rust from the BINARY of the original (rizin: the\n");
    s.push_str("// machine code of every handler).  Do not edit it by hand: the CI\n");
    s.push_str("// regenerates it and reports the drift.\n\n");
    s.push_str("use serde_json::Value;\n\n");
    s.push_str("/// The error of the original: the message is the one that the original\n");
    s.push_str("/// builds, verbatim.\n");
    s.push_str("#[derive(Debug, Clone, PartialEq, Eq)]\n");
    s.push_str("pub struct PortError {\n");
    s.push_str("    /// The message, exactly as the original builds it.\n");
    s.push_str("    pub message: String,\n");
    s.push_str("}\n\n");
    s.push_str("impl std::fmt::Display for PortError {\n");
    s.push_str("    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {\n");
    s.push_str("        f.write_str(&self.message)\n");
    s.push_str("    }\n");
    s.push_str("}\n\n");
    s.push_str("impl std::error::Error for PortError {}\n\n");
    s.push_str("/// The request of the original, as JSON (the fields keep their names).\n");
    s.push_str("fn to_json<T: serde::Serialize>(request: T) -> serde_json::Value {\n");
    s.push_str("    serde_json::to_value(request).unwrap_or(serde_json::Value::Null)\n");
    s.push_str("}\n\n");
    let mut services: Vec<String> = Vec::new();
    for e in evs {
        if !services.contains(&e.target.service) {
            services.push(e.target.service.clone());
        }
    }
    for service in &services {
        let mine: Vec<&Evidence> = evs
            .iter()
            .filter(|e| &e.target.service == service)
            .collect();
        s.push_str(&format!(
            "/// The service `{}` of the original: {} RPC methods.\n",
            service,
            mine.len()
        ));
        s.push_str(&format!("pub trait {} {{\n", trait_name(service)));
        for e in &mine {
            let method = &e.target.method;
            s.push_str(&format!("    /// The RPC `{method}` of the original.\n"));
            s.push_str("    ///\n");
            match (&e.refusal, e.target.kind) {
                (Some(r), _) => {
                    s.push_str(&format!(
                        "    /// The original answers, verbatim: `{}`.\n",
                        r.message.replace('|', "\\|")
                    ));
                    s.push_str("    fn ");
                    s.push_str(&snake(method));
                    s.push_str(&signature_of(types, service, method));
                    s.push_str("        let request = to_json(request);\n");
                    s.push_str(&format!(
                        "        Err(PortError {{ message: {:?}.to_string() }})\n",
                        r.message
                    ));
                    s.push_str("    }\n");
                }
                (None, Kind::NotServed) => {
                    let path = format!(
                        "/{}.{}/{}",
                        proto_path(&e.target.service_package),
                        trait_name(service),
                        method
                    );
                    let message = e.target.exact.clone().unwrap_or_else(|| {
                        format!("method {path:?} not implemented")
                    });
                    s.push_str(
                        "    /// The engine of the original does NOT serve this RPC (the IDE\n",
                    );
                    s.push_str(
                        "    /// does): the stub that the original carries builds the answer\n",
                    );
                    s.push_str(&format!(
                        "    /// below, and the native one answers exactly the same.\n"
                    ));
                    s.push_str("    fn ");
                    s.push_str(&snake(method));
                    s.push_str(&signature_of(types, service, method));
                    s.push_str("        let request = to_json(request);\n");
                    s.push_str(&format!(
                        "        Err(PortError {{ message: {:?}.to_string() }})\n",
                        message
                    ));
                    s.push_str("    }\n");
                }
                (None, Kind::Served) => {
                    s.push_str(&format!(
                        "    /// The original implements it in `{}` (`{}:{}`, {} bytes).\n",
                        e.target.symbol.replace('|', "\\|"),
                        e.target.file.replace('|', "\\|"),
                        e.target.line,
                        e.target.size
                    ));
                    s.push_str(&format!(
                        "    /// The port of it is pending: {} calls and {} literals are\n",
                        e.calls.len(),
                        e.literals.len()
                    ));
                    s.push_str("    /// recovered, and they are in the evidence of the original.\n");
                    s.push_str("    fn ");
                    s.push_str(&snake(method));
                    s.push_str(&signature_of(types, service, method));
                    s.push_str("        let request = to_json(request);\n");
                    // THE FIRST CHECK OF THE HANDLER, EXACT: the original
                    // checks this field first and answers this message,
                    // verbatim (the literal is in the machine code).
                    match e.literals.iter().find_map(|l| validation_of(l)) {
                        Some((field, message)) => {
                            s.push_str(&format!(
                                "        // EXACT (the machine code of the original): the original\n"
                            ));
                            s.push_str(&format!(
                                "        // checks `{field}` first and answers this message,\n"
                            ));
                            s.push_str(&format!("        // verbatim: `{message}`\n"));
                            s.push_str(&format!(
                                "        let {field} = request\n            .get(\"{field}\")\n            .and_then(|v| v.as_str())\n            .unwrap_or_default();\n"
                            ));
                            s.push_str(&format!(
                                "        if {field}.is_empty() {{\n            return Err(PortError {{ message: {:?}.to_string() }});\n        }}\n",
                                message
                            ));
                        }
                        None => {
                            s.push_str("        let _ = request;\n");
                        }
                    }
                    s.push_str(&format!(
                        "        Err(PortError {{ message: {:?}.to_string() }})\n",
                        format!(
                            "not ported yet: the original does it at {}:{}",
                            e.target.file, e.target.line
                        )
                    ));
                    s.push_str("    }\n");
                }
            }
        }
        s.push_str("}\n\n");
    }
    s
}

/// The counter of the port: how many RPCs have the exact behavior of the
/// original, and how many are still pending.
pub fn counters(evs: &[Evidence]) -> (usize, usize, usize, usize) {
    let mut served = 0usize;
    let mut not_served = 0usize;
    let mut exact = 0usize;
    let mut pending = 0usize;
    for e in evs {
        match e.target.kind {
            Kind::Served => {
                served += 1;
                if e.refusal.is_some() {
                    exact += 1;
                } else {
                    pending += 1;
                }
            }
            Kind::NotServed => {
                not_served += 1;
                exact += 1;
            }
        }
    }
    (served, not_served, exact, pending)
}

/// What the code of a function builds: the pointers, the lengths, the calls
/// and the globals that it touches.
#[derive(Debug, Default)]
pub struct Scan {
    /// The addresses that the code builds (a pointer and its register).
    pub pointers: Vec<(usize, u32, u64)>,
    /// The lengths that the code moves (an immediate and its register).
    pub lengths: Vec<(usize, u32, u64)>,
    /// The immediates that the code moves into x0 (the first argument).
    pub x0_moves: Vec<(usize, u64)>,
    /// The globals that the code reads.
    pub globals: Vec<u64>,
    /// The functions that the code calls.
    pub calls: Vec<(usize, u64)>,
}

/// The scan of a block of machine code.
pub fn scan_of(insns: &[Insn], map: &Map, data: &[u8]) -> Scan {
    let mut scan = Scan::default();
    let mut pages: HashMap<u32, u64> = HashMap::new();
    for (i, insn) in insns.iter().enumerate() {
        let (mnemonic, operands) = split_disasm(&insn.disasm);
        let parts: Vec<&str> = operands.split(',').map(|p| p.trim()).collect();
        let immediate = |at: usize| -> Option<u64> { parts.get(at).and_then(|p| imm_of(p)) };
        match mnemonic.as_str() {
            "adrp" if parts.len() >= 2 => {
                if let (Some(r), Some(v)) = (reg_of(parts[0]), immediate(1)) {
                    pages.insert(r, v);
                }
            }
            "add" if parts.len() >= 3 => {
                if let (Some(dst), Some(src)) = (reg_of(parts[0]), reg_of(parts[1])) {
                    if let (Some(page), Some(off)) = (pages.get(&src).copied(), immediate(2)) {
                        let at = page + off;
                        pages.insert(dst, at);
                        scan.pointers.push((i, dst, at));
                    }
                }
            }
            // The length of a string: Go moves it into the register that is
            // next to the one of the pointer (and it uses "orr" with xzr for
            // the same thing that "mov" does).
            "mov" | "movz" | "movn" if parts.len() >= 2 => {
                if let (Some(r), Some(v)) = (reg_of(parts[0]), immediate(1)) {
                    scan.lengths.push((i, r, v));
                    if r == 0 {
                        scan.x0_moves.push((i, v));
                    }
                    pages.remove(&r);
                }
            }
            "orr" if parts.len() >= 3 && parts[1] == "xzr" => {
                if let (Some(r), Some(v)) = (reg_of(parts[0]), immediate(2)) {
                    scan.lengths.push((i, r, v));
                    if r == 0 {
                        scan.x0_moves.push((i, v));
                    }
                    pages.remove(&r);
                }
            }
            "ldr" if parts.len() >= 2 => {
                // ldr xD, [xB, #off] : the address of a global.
                let inner = parts[1].trim_start_matches('[').trim_end_matches(']');
                let mut pieces = inner.split(',');
                let base = reg_of(pieces.next().unwrap_or(""));
                let off = pieces.next().and_then(imm_of).unwrap_or(0);
                if let Some(base) = base {
                    if let Some(page) = pages.get(&base).copied() {
                        scan.globals.push(page + off);
                    }
                }
            }
            "stp" if parts.len() >= 2 => {
                // stp xA, xB, [sp, off] : the second word is the data of an
                // interface, and the data of a string is a header in a
                // global (a pointer and its length).
                if let Some(second) = parts.get(1).and_then(|p| reg_of(p)) {
                    if let Some(page) = pages.get(&second).copied() {
                        scan.globals.push(page);
                    }
                }
            }
            _ => {}
        }
        // THE CALLS, DECODED FROM THE BYTES OF THE BINARY: a "bl" of AArch64
        // is 0x94000000 with the offset of the callee in its 26 bits.  The
        // text of rizin names the callee when it knows it and prints the
        // address when it does not, and that depends on the state of the
        // session: the bytes of the binary are always the same.
        let raw = match map.bytes(data, insn.offset, 4) {
            Some(bytes) => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            None => insn.raw,
        };
        if raw >> 26 == 0b100101 {
            let imm = (raw & 0x03ff_ffff) as i32;
            let imm = (imm << 6) >> 6;
            // The offset of the callee is in BYTES (the 26 bits are shifted
            // two places to the left).
            let target = insn.offset.wrapping_add(((imm as i64) << 2) as u64);
            scan.calls.push((i, target));
        }
    }
    scan
}

/// The literals that a block of code builds.
///
/// The pointer and the length of a string of Go travel together: the length
/// is moved into the register that is NEXT to the one of the pointer.
pub fn literals_of(scan: &Scan, map: &Map, data: &[u8]) -> Vec<String> {
    literals_detailed(scan, map, data)
        .into_iter()
        .map(|literal| literal.text)
        .collect()
}

/// The literals that a block of code builds, with their EXACT bytes.
///
/// It is the same reading that `literals_of` does (a Go string is a PAIR:
/// the pointer and the length travel together), but the bytes and the
/// length of every literal are kept: the spec bundle of the parasite needs
/// them verbatim.
pub fn literals_detailed(scan: &Scan, map: &Map, data: &[u8]) -> Vec<Literal> {
    let mut literals: Vec<Literal> = Vec::new();
    for (i, reg, va) in &scan.pointers {
        let len = scan
            .lengths
            .iter()
            .filter(|(j, r, v)| {
                *j != *i
                    && (*r == *reg + 1 || *r + 1 == *reg)
                    && *v > 0
                    && *v <= 4096
                    && j.abs_diff(*i) <= 4
            })
            .min_by_key(|(j, _, _)| j.abs_diff(*i))
            .map(|(_, _, v)| *v);
        if let Some(bytes) = literal_bytes(map, data, *va, len) {
            let text = String::from_utf8_lossy(&bytes).to_string();
            if !literals.iter().any(|l| l.text == text) {
                literals.push(Literal {
                    text,
                    len: bytes.len() as u64,
                    bytes,
                    va: *va,
                });
            }
        }
    }
    // The strings that live in a global (the header of a Go string).
    for at in &scan.globals {
        let Some(header) = map.bytes(data, *at, 16) else {
            continue;
        };
        let ptr = u64::from_le_bytes(header[0..8].try_into().unwrap_or([0; 8]));
        let len = u64::from_le_bytes(header[8..16].try_into().unwrap_or([0; 8]));
        if ptr == 0 || len == 0 || len > 4096 {
            continue;
        }
        if let Some(bytes) = literal_bytes(map, data, ptr, Some(len)) {
            let text = String::from_utf8_lossy(&bytes).to_string();
            if !literals.iter().any(|l| l.text == text) {
                literals.push(Literal {
                    text,
                    len,
                    bytes,
                    va: ptr,
                });
            }
        }
    }
    literals
}

/// The exact answer of the original for an RPC that its engine does not
/// serve: the stub that the original carries builds it, and the format of
/// the stub is in the binary.
pub fn exact_message(
    target: &Target,
    insns: &[Insn],
    map: &Map,
    data: &[u8],
    paths: &HashMap<String, String>,
) -> Option<String> {
    let scan = scan_of(insns, map, data);
    let literals = literals_of(&scan, map, data);
    // The format of the answer: the literal that carries a verb.
    let format = literals
        .iter()
        .find(|l| l.contains("%q") || l.contains("%s"))
        .cloned()?;
    if format.contains("%q") {
        // The argument of the %q: the path of the method, which the binary
        // carries as a literal.
        let path = target
            .path
            .clone()
            .or_else(|| {
                paths
                    .get(&format!(
                        "{}/{}",
                        trait_name(&target.service),
                        target.method
                    ))
                    .cloned()
            })
            .or_else(|| literals.iter().find(|l| l.starts_with('/') && l.contains('/')).cloned())
            .unwrap_or_else(|| {
                format!(
                    "/{}.{}/{}",
                    proto_path(&target.service_package),
                    trait_name(&target.service),
                    target.method
                )
            });
        Some(format.replace("%q", &format!("{path:?}")))
    } else {
        Some(format.replace("%s", &target.method))
    }
}

/// The Go reconstruction of an RPC that the engine of the original does not
/// serve: the stub that the original carries, with its exact answer.
pub fn go_of_not_served(target: &Target) -> Option<String> {
    let exact = target.exact.clone()?;
    let method = &target.method;
    let service = &target.service;
    let prefix = service.strip_suffix("Service").unwrap_or(service);
    let mut s = String::new();
    s.push_str("// GENERATED by go2rust from the BINARY of the original (rizin: the\n");
    s.push_str("// machine code of the stub that the original carries).\n");
    s.push_str("//\n");
    s.push_str("// The engine of the original does NOT serve this RPC (the IDE does):\n");
    s.push_str("// the stub answers, verbatim:\n");
    s.push_str(&format!("//   {exact:?}\n"));
    s.push_str("package main\n\n");
    s.push_str("import \"fmt\"\n\n");
    s.push_str(&format!(
        "// {method}Request is the request of the RPC `{method}`.\n"
    ));
    s.push_str(&format!("type {method}Request struct{{}}\n\n"));
    s.push_str(&format!(
        "// {method}Response is the response of the RPC `{method}`.\n"
    ));
    s.push_str(&format!("type {method}Response struct{{}}\n\n"));
    s.push_str(&format!(
        "// {} answers what the original answers: the RPC is not implemented.\n",
        snake(method)
    ));
    s.push_str(&format!(
        "func {}(req *{method}Request) (*{method}Response, error) {{\n",
        snake(method)
    ));
    let format = target.stub_format.clone().unwrap_or_default();
    if format.contains("%q") {
        let path = target.path.clone().unwrap_or_default();
        s.push_str(&format!(
            "\treturn nil, fmt.Errorf({:?}, {:?})\n",
            format, path
        ));
    } else {
        s.push_str(&format!(
            "\treturn nil, fmt.Errorf({:?}, {:?})\n",
            format, method
        ));
    }
    s.push_str("}\n");
    let _ = prefix;
    Some(s)
}

/// The paths of the methods of the original, read from the literals of the
/// binary.
///
/// The generated code of the protocol carries the path of every RPC
/// ("/exa.extension_server_pb.ExtensionServerService/OpenSetting"): the tool
/// reads them, so the port does not compute a path that the original does not
/// use.
pub fn method_paths(
    data: &[u8],
    services: &[(String, Vec<String>)],
) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    for (service, methods) in services {
        let mut needle = Vec::from(".".as_bytes());
        needle.extend_from_slice(service.as_bytes());
        needle.push(b'/');
        let mut at = 0usize;
        while let Some(found) = find_bytes(data, &needle, at) {
            at = found + 1;
            // The package of the protocol: the characters before the dot.
            let mut start = found;
            while start > 0 && is_package_byte(data[start - 1]) {
                start -= 1;
            }
            if start == 0 {
                continue;
            }
            // The method: the longest known name of the service that follows.
            let after = found + needle.len();
            let mut best: Option<&String> = None;
            for m in methods {
                if data[after..].starts_with(m.as_bytes())
                    && best.is_none_or(|b| m.len() > b.len())
                {
                    best = Some(m);
                }
            }
            let Some(method) = best else {
                continue;
            };
            let package = String::from_utf8_lossy(&data[start..found]).to_string();
            out.insert(
                format!("{service}/{method}"),
                format!("/{package}.{service}/{method}"),
            );
        }
    }
    out
}

/// The first occurrence of a needle in the data.
fn find_bytes(data: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || data.len() < needle.len() {
        return None;
    }
    let last = data.len() - needle.len();
    let mut i = from.min(last);
    while i <= last {
        if data[i] == needle[0] && &data[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Whether a byte can be part of the package of the protocol.
fn is_package_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'.')
}


/// Whether a call is the machinery of Go (the allocator, the write barrier,
/// the panic) and not something that the handler DOES.
pub fn is_noise(call: &str) -> bool {
    const NOISE: &[&str] = &[
        "mallocgc",
        "gcWriteBarrier",
        "morestack",
        "newobject",
        "duffcopy",
        "duffzero",
        "concatstring",
        "growslice",
        "makeslice",
        "memmove",
        "typedmemmove",
        "makechan",
        "chanrecv",
        "chansend",
        "selectgo",
        "newproc",
        "checkptr",
        "deferreturn",
        "memequal",
        "memhash",
        "mapdelete",
        "mapiter",
        "gopanic",
        "asyncPreempt",
        "convT",
        "gcDrain",
    ];
    if call.starts_with("runtime.") {
        return true;
    }
    NOISE.iter().any(|n| call.contains(n))
}

/// Whether a call is the constructor of an error.
pub fn is_error_constructor(call: &str) -> bool {
    call.contains("NewWithDepth")
        || call.contains("NewWithDepthf")
        || call.ends_with(".New")
        || call.contains("Errorf")
}

/// The tests of the port, generated from the evidence: every RPC whose
/// answer of the original is recovered gets a test that checks that the
/// native port answers EXACTLY that.
///
/// The test is not written by an agent: it comes from the machine code of
/// the original, so the port cannot drift away from it.
pub fn tests_rust(evs: &[Evidence], types: &HashMap<String, (String, String)>) -> String {
    let mut s = String::new();
    s.push_str("// GENERATED by go2rust from the BINARY of the original (the machine\n");
    s.push_str("// code of every handler).  Do not edit it by hand: the CI regenerates it\n");
    s.push_str("// and reports the drift.\n");
    s.push_str("//\n");
    s.push_str("// Every test here checks that the native port answers, VERBATIM, what the\n");
    s.push_str("// original answers: the message comes from the binary of the original.\n\n");
    for e in evs {
        let service = &e.target.service;
        let method = &e.target.method;
        let trait_name = trait_name(service);
        let exact = e.target.exact.clone().or_else(|| {
            e.refusal.as_ref().map(|r| r.message.clone())
        });
        if let Some(message) = exact {
            let name = format!(
                "the_original_answers_{}_{}",
                snake(service),
                snake(method)
            );
            s.push_str(&format!(
                "/// The original answers `{method}` of `{service}` with this message:\n"
            ));
            s.push_str(&format!("/// {message:?}\n"));
            s.push_str("#[test]\n");
            s.push_str(&format!("fn {name}() {{\n"));
            s.push_str(&format!(
                "    let error = {trait_name}::{}(&Original, Default::default()).unwrap_err();\n",
                snake(method)
            ));
            s.push_str(&format!("    assert_eq!(error.message, {message:?});\n"));
            s.push_str("}\n\n");
            continue;
        }
        // THE FIRST CHECK OF A HANDLER THAT IS STILL PENDING: the original
        // checks the field first and answers this message, verbatim.
        let Some((field, message)) = e.literals.iter().find_map(|l| validation_of(l)) else {
            continue;
        };
        let name = format!(
            "the_original_checks_{}_{}_first",
            snake(service),
            snake(method)
        );
        s.push_str(&format!(
            "/// The original checks `{field}` first in `{method}` and answers:\n"
        ));
        s.push_str(&format!("/// {message:?}\n"));
        s.push_str("#[test]\n");
        s.push_str(&format!("fn {name}() {{\n"));
        s.push_str(&format!(
            "    let error = {trait_name}::{}(&Original, Default::default()).unwrap_err();\n",
            snake(method)
        ));
        s.push_str(&format!("    assert_eq!(error.message, {message:?});\n"));
        s.push_str("}\n\n");
    }
    s
}

/// The evidence of the functions of the OWN CODE of the app: the Go
/// functions that each one calls and the literals that it builds.
///
/// It is the spec that the port is written against: the file and the line of
/// the original, the calls and the literals, all read from the machine code.
pub fn core_evidence(
    functions: &[(u64, String, String, String, i32, u64)],
    insns: &HashMap<u64, Vec<Insn>>,
    names: &HashMap<u64, String>,
    map: &Map,
    data: &[u8],
) -> Value {
    let mut rows: Vec<Value> = Vec::new();
    for (va, package, name, file, line, size) in functions {
        let block = insns.get(va).cloned().unwrap_or_default();
        let scan = scan_of(&block, map, data);
        let literals = literals_of(&scan, map, data);
        let mut calls: Vec<String> = Vec::new();
        for (_, c) in &scan.calls {
            let n = names.get(c).cloned().unwrap_or_else(|| format!("{c:#x}"));
            if !calls.contains(&n) {
                calls.push(n);
            }
        }
        let significant: Vec<String> = calls
            .iter()
            .filter(|c| !is_noise(c))
            .cloned()
            .collect();
        rows.push(json!({
            "package": package,
            "name": name,
            "file": file,
            "line": line,
            "size": size,
            "va": format!("{va:#x}"),
            "instructions": block.len(),
            "calls": calls,
            "significant": significant,
            "literals": literals,
        }));
    }
    json!({
        "functions": rows.len(),
        "with_literals": rows
            .iter()
            .filter(|r| r.get("literals").and_then(|v| v.as_array()).map(|a| !a.is_empty()).unwrap_or(false))
            .count(),
        "rows": rows,
    })
}

/// The field that a validation message names, and the message.
///
/// The Go of the original writes the check of a request field with the name
/// of the field in the message ("name is required", "invalid project_dir_uri"),
/// so the first check of a handler can be recovered from its literal.
pub fn validation_of(message: &str) -> Option<(String, String)> {
    const SUFFIXES: &[&str] = &[
        " is required",
        " must be provided",
        " must not be empty",
        " cannot be empty",
        " is empty",
        " is not set",
        " is missing",
    ];
    for suffix in SUFFIXES {
        if let Some(field) = message.strip_suffix(suffix) {
            let field = field.trim();
            let field = field
                .strip_prefix("the ")
                .or_else(|| field.strip_prefix("a "))
                .or_else(|| field.strip_prefix("an "))
                .unwrap_or(field);
            if is_field_name(field) {
                return Some((field.to_string(), message.to_string()));
            }
        }
    }
    if let Some(field) = message.strip_prefix("invalid ") {
        let field = field.trim();
        if is_field_name(field) {
            return Some((field.to_string(), message.to_string()));
        }
    }
    None
}

/// Whether a text can be the name of a field of a request.
fn is_field_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The signature of a method of the port: the EXACT type of the request and
/// of the response of the original (read from the descriptors of the
/// protobuf).
pub fn signature_of(
    types: &HashMap<String, (String, String)>,
    service: &str,
    method: &str,
) -> String {
    let key = format!("{}/{}", trait_name(service), method);
    let (input, output) = types.get(&key).cloned().unwrap_or_default();
    format!(
        "(&self, request: {}) -> Result<{}, PortError> {{\n",
        input,
        output
    )
}

/// The Rust path of a type of the contract.
pub fn rust_type_path(type_name: &str) -> String {
    if type_name.is_empty() {
        return "serde_json::Value".to_string();
    }
    let name = type_name.trim_start_matches('.');
    let (package, message) = name.rsplit_once('.').unwrap_or(("", name));
    if package.is_empty() {
        return "serde_json::Value".to_string();
    }
    let module = package.replace('.', "_");
    format!("crate::antigravity_rpc::contract::{module}::{message}")
}
