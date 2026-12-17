//! The call graph of a Go binary, read from its machine code.
//!
//! WHY
//! ---
//! The port of the original needs to know what a handler DEPENDS on: the
//! functions that it calls and the functions that THOSE call.  The Go
//! metadata knows every function of the binary (its name, its file and its
//! line) and the machine code knows the calls: a `bl` of AArch64 carries
//! the offset of the callee, so the whole graph is read with arithmetic over
//! the text (no decompiler, no seconds per function).
//!
//! WHAT IT GIVES
//! -------------
//! The WORK LIST of the port: the functions of the own code of the app that
//! the RPCs need, with the file and the line of the original.  It is
//! generated, so it cannot drift away from the binary.

use crate::handlers::Map;
use crate::symbols::SymbolExport;
use std::collections::{HashMap, HashSet, VecDeque};

/// One function of the original.
#[derive(Debug, Clone)]
pub struct Function {
    pub va: u64,
    pub size: u64,
    pub name: String,
    pub package: String,
    pub file: String,
    pub line: i32,
}

/// The call graph of the binary.
pub struct CallGraph {
    /// The functions, sorted by address.
    pub functions: Vec<Function>,
    /// The callees of every function (the indexes of the functions).
    pub calls: Vec<Vec<usize>>,
}

impl CallGraph {
    /// The index of the function that contains an address.
    fn index_of(&self, va: u64) -> Option<usize> {
        let mut low = 0usize;
        let mut high = self.functions.len();
        while low < high {
            let mid = (low + high) / 2;
            let f = &self.functions[mid];
            if va < f.va {
                high = mid;
            } else if va >= f.va + f.size.max(1) {
                low = mid + 1;
            } else {
                return Some(mid);
            }
        }
        None
    }

    /// The functions that the given ones reach (the closure, with the
    /// distance from the root).
    pub fn closure(&self, roots: &[usize]) -> HashMap<usize, u32> {
        let mut seen: HashMap<usize, u32> = HashMap::new();
        let mut queue: VecDeque<(usize, u32)> = VecDeque::new();
        for r in roots {
            if seen.insert(*r, 0).is_none() {
                queue.push_back((*r, 0));
            }
        }
        while let Some((index, distance)) = queue.pop_front() {
            if let Some(callees) = self.calls.get(index) {
                for c in callees {
                    if !seen.contains_key(c) {
                        seen.insert(*c, distance + 1);
                        queue.push_back((*c, distance + 1));
                    }
                }
            }
        }
        seen
    }
}

/// The call graph of a Go binary, read from its machine code.
///
/// The functions come from the pclntab (the metadata of Go knows the name,
/// the file and the line of every one of them) and the edges come from the
/// `bl` of AArch64.
pub fn callgraph(data: &[u8], export: &SymbolExport) -> CallGraph {
    let map = Map::of(data);
    let mut functions: Vec<Function> = Vec::new();
    for f in &export.functions {
        let va = u64::from_str_radix(f.va.trim_start_matches("0x"), 16).unwrap_or(0);
        if va == 0 {
            continue;
        }
        functions.push(Function {
            va,
            size: f.size.unwrap_or(0),
            name: f.name.clone(),
            package: f.package.clone().unwrap_or_default(),
            file: f.file.clone().unwrap_or_default(),
            line: f.line.unwrap_or(0),
        });
    }
    functions.sort_by_key(|f| f.va);
    let mut graph = CallGraph {
        functions,
        calls: Vec::new(),
    };
    let mut calls: Vec<Vec<usize>> = Vec::with_capacity(graph.functions.len());
    for (index, f) in graph.functions.iter().enumerate() {
        let mut callees: Vec<usize> = Vec::new();
        if f.size >= 4 {
            if let Some(bytes) = map.bytes(data, f.va, f.size as usize) {
                for (offset, chunk) in bytes.chunks_exact(4).enumerate() {
                    let insn = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                    // bl: the top six bits are 100101.
                    if insn >> 26 != 0b100101 {
                        continue;
                    }
                    let imm = (insn & 0x03ff_ffff) as i32;
                    let imm = (imm << 6) >> 6;
                    let pc = f.va + (offset as u64) * 4;
                    let target = pc.wrapping_add((imm as i64 as u64) & 0xffff_ffff_ffff_fffc);
                    if let Some(callee) = graph.index_of(target) {
                        if callee != index && !callees.contains(&callee) {
                            callees.push(callee);
                        }
                    }
                }
            }
        }
        let _ = index;
        calls.push(callees);
    }
    graph.calls = calls;
    graph
}

/// The indexes of the functions of a list of symbols.
pub fn indexes_of(graph: &CallGraph, names: &HashSet<String>) -> Vec<usize> {
    graph
        .functions
        .iter()
        .enumerate()
        .filter(|(_, f)| names.contains(&f.name))
        .map(|(i, _)| i)
        .collect()
}

/// Whether a function is the OWN CODE of the app (the part that the port
/// has to write in Rust).
///
/// The generated protobuf (the packages ~BQ~_go_proto~BQ~ and the sources under
/// ~BQ~blaze-out/~BQ~) is NOT own code: the contract of the original is
/// already generated from it, so it is not part of the work list.
pub fn is_own_code(package: &str, file: &str) -> bool {
    let generated = package.ends_with("_go_proto")
        || package.ends_with("_go_grpc")
        || package.ends_with("_go_proto_connect")
        || package.ends_with("_go_proto_stdiorpc")
        || file.starts_with("blaze-out/")
        // The runtime and the standard library of Go are not ours to port:
        // the generic instantiations carry the name of the types of the app
        // in their mangled name, so the file is what tells them apart.
        || file.starts_with("third_party/go/")
        || file.starts_with('<');
    if generated {
        return false;
    }
    package.contains("jetski")
        || package.starts_with("learning/genai")
        || package.contains("google3/google/internal/cloud/code")
        || package.contains("google3/security/zatar")
}

/// The work list of the port: the functions of the own code of the app that
/// the RPCs reach, grouped by package.
///
/// It is the list of what has to be written in Rust, with the file and the
/// line of the original for every item.
pub fn worklist(
    graph: &CallGraph,
    _roots: &[usize],
    reachable: &HashMap<usize, u32>,
) -> Vec<(String, usize, u64)> {
    let mut out: HashMap<String, (usize, u64)> = HashMap::new();
    for (index, _) in reachable {
        let f = &graph.functions[*index];
        if !is_own_code(&f.package, &f.file) {
            continue;
        }
        let entry = out.entry(f.package.clone()).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += f.size;
    }
    let mut list: Vec<(String, usize, u64)> = out
        .into_iter()
        .map(|(package, (count, bytes))| (package, count, bytes))
        .collect();
    list.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    list
}

/// The rows of the work list: one line per function of the own code that
/// the RPCs reach.
pub fn worklist_rows(
    graph: &CallGraph,
    reachable: &HashMap<usize, u32>,
) -> Vec<(usize, String, String, String, i32, u64, u32)> {
    let mut rows: Vec<(usize, String, String, String, i32, u64, u32)> = Vec::new();
    for (index, distance) in reachable {
        let f = &graph.functions[*index];
        if !is_own_code(&f.package, &f.file) {
            continue;
        }
        rows.push((
            *index,
            f.package.clone(),
            f.name.clone(),
            f.file.clone(),
            f.line,
            f.size,
            *distance,
        ));
    }
    // A TOTAL order: the rows with the same name (the closures of the same
    // function) are ordered by their file, their line and their distance, so
    // the work list is the same in every run.
    rows.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then(a.2.cmp(&b.2))
            .then(a.3.cmp(&b.3))
            .then(a.4.cmp(&b.4))
            .then(a.5.cmp(&b.5))
            .then(a.6.cmp(&b.6))
    });
    rows
}

/// The work of every RPC: how many functions of the own code of the app it
/// needs, and how many it calls DIRECTLY.
///
/// It is the order of the port: the RPCs that need one function are the
/// quick wins, and the ones that need hundreds are the deep ones.
pub fn work_of_rpc(
    graph: &CallGraph,
    root: usize,
    reachable: &HashMap<usize, u32>,
) -> (usize, usize) {
    let mut own = 0usize;
    let mut direct = 0usize;
    for (index, _) in reachable {
        let f = &graph.functions[*index];
        if !is_own_code(&f.package, &f.file) {
            continue;
        }
        own += 1;
        if *index != root && reachable.get(index) == Some(&1) {
            direct += 1;
        }
    }
    (own, direct)
}
