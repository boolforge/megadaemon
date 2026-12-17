//! The QUEUE of the port: the data flow of every handler (the fields of the
//! request that it reads and the fields of the response that it writes) and
//! the small tasks that are left, with the whole spec that each one needs.
//!
//! It lives in the library so that the evidence, the queue and the spec
//! bundle of the parasite are built from the SAME reading of the original.

use crate::dataflow;
use crate::descriptor::{FileDescriptor, Message};
use crate::handlers;
use std::collections::HashMap;

/// Every message of the contract, by its full name (and by its own name:
/// the package of the type and the package of the file that declares it can
/// differ).
pub fn messages_of(descriptors: &[FileDescriptor]) -> HashMap<String, &Message> {
    let mut messages: HashMap<String, &Message> = HashMap::new();
    for f in descriptors {
        for m in &f.messages {
            messages
                .entry(format!("{}.{}", f.package, m.name))
                .or_insert(m);
            // The name of the message alone: the package of the type and
            // the package of the file that declares it can differ.
            messages.entry(m.name.clone()).or_insert(m);
            for nested in &m.nested {
                let flat = format!("{}{}", m.name, nested.name);
                messages
                    .entry(format!("{}.{}.{}", f.package, m.name, nested.name))
                    .or_insert(nested);
                messages.entry(flat).or_insert(nested);
            }
        }
    }
    messages
}

/// The DATA FLOW of every handler: the fields of the request that it reads
/// and the fields of the response that it writes.
///
/// It is the spec that the port is written against: the getters of the
/// original are inlined by the compiler, so only the offset of the field
/// survives in the machine code, and the layout of the struct is computed
/// from the descriptor that the binary carries.
pub fn dataflow(
    descriptors: &[FileDescriptor],
    raw_types: &HashMap<String, (String, String)>,
    targets: &[handlers::Target],
    insns: &HashMap<u64, Vec<handlers::Insn>>,
) -> serde_json::Value {
    // Every message of the contract, by its full name.
    let messages = messages_of(descriptors);
    // The accesses of every handler.
    let mut rows: Vec<serde_json::Value> = Vec::new();
    let mut samples: Vec<(Vec<(String, u64)>, Vec<u64>)> = Vec::new();
    for t in targets {
        if t.kind != handlers::Kind::Served {
            continue;
        }
        let key = format!("{}/{}", handlers::trait_name(&t.service), t.method);
        let Some((request, response)) = raw_types.get(&key) else {
            continue;
        };
        let block = insns.get(&t.va).cloned().unwrap_or_default();
        let (reads, writes) = dataflow::accesses(&block);
        let request_message = dataflow::lookup(&messages, request);
        let response_message = dataflow::lookup(&messages, response);
        let request_layout = request_message
            .map(|m| dataflow::layout(m, dataflow::HEADER_CANDIDATES[0]))
            .unwrap_or_default();
        let response_layout = response_message
            .map(|m| dataflow::layout(m, dataflow::HEADER_CANDIDATES[0]))
            .unwrap_or_default();
        samples.push((request_layout.clone(), reads.clone()));
        samples.push((response_layout.clone(), writes.clone()));
        rows.push(serde_json::json!({
            "service": t.service,
            "method": t.method,
            "request": request,
            "response": response,
            "reads": reads,
            "writes": writes,
        }));
    }
    // The anchor of the layouts: the header of the generated struct is the
    // same for every message, and the offsets that the handlers use say
    // which one it is.
    let mut votes: HashMap<u64, usize> = HashMap::new();
    for (layout, offsets) in &samples {
        for header in dataflow::HEADER_CANDIDATES {
            let shifted: Vec<(String, u64)> = layout
                .iter()
                .map(|(name, at)| (name.clone(), at + header))
                .collect();
            let hits = offsets
                .iter()
                .filter(|offset| dataflow::field_at(&shifted, **offset).is_some())
                .count();
            *votes.entry(header).or_insert(0) += hits;
        }
    }
    let mut best_header = dataflow::HEADER_CANDIDATES[0];
    let mut best_hits = 0usize;
    for (header, hits) in &votes {
        if *hits > best_hits {
            best_hits = *hits;
            best_header = *header;
        }
    }
    // The names of the fields, with the anchor that was measured.
    let mut out_rows: Vec<serde_json::Value> = Vec::new();
    for row in &rows {
        let request = row["request"].as_str().unwrap_or_default();
        let response = row["response"].as_str().unwrap_or_default();
        let request_message = dataflow::lookup(&messages, request);
        let response_message = dataflow::lookup(&messages, response);
        let request_layout = request_message
            .map(|m| dataflow::layout(m, best_header))
            .unwrap_or_default();
        let response_layout = response_message
            .map(|m| dataflow::layout(m, best_header))
            .unwrap_or_default();
        let reads: Vec<u64> = row["reads"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_u64()).collect())
            .unwrap_or_default();
        let writes: Vec<u64> = row["writes"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_u64()).collect())
            .unwrap_or_default();
        let read_names: Vec<String> = reads
            .iter()
            .filter_map(|offset| {
                dataflow::field_at(&request_layout, *offset).map(|s| s.to_string())
            })
            .collect();
        let write_names: Vec<String> = writes
            .iter()
            .filter_map(|offset| {
                dataflow::field_at(&response_layout, *offset).map(|s| s.to_string())
            })
            .collect();
        out_rows.push(serde_json::json!({
            "service": row["service"],
            "method": row["method"],
            "request": request,
            "response": response,
            "reads": read_names,
            "writes": write_names,
            "reads_offsets": reads,
            "writes_offsets": writes,
            "reads_unmatched": reads.len() - read_names.len(),
            "writes_unmatched": writes.len() - write_names.len(),
        }));
    }
    serde_json::json!({
        "header": best_header,
        "matched": best_hits,
        "rows": out_rows,
    })
}

/// The QUEUE of the port: one small task per piece that is left, with the
/// whole spec that the work needs.
///
/// It is the file that the work is offloaded with: every task carries the
/// evidence of the original (its file and its line, the functions that it
/// calls, the literals that it builds and the fields that it reads and
/// writes), so nobody has to guess anything to write it.
pub fn tasks(
    evs: &[handlers::Evidence],
    raw_types: &HashMap<String, (String, String)>,
    flow: &serde_json::Value,
) -> serde_json::Value {
    let flows: HashMap<String, &serde_json::Value> = flow
        .get("rows")
        .and_then(|rows| rows.as_array())
        .map(|rows| {
            let mut out: HashMap<String, &serde_json::Value> = HashMap::new();
            for row in rows {
                let key = format!(
                    "{}/{}",
                    row["method"].as_str().unwrap_or_default(),
                    row["method"].as_str().unwrap_or_default()
                );
                let _ = key;
                out.insert(
                    format!("{}", row["method"].as_str().unwrap_or_default()),
                    row,
                );
            }
            out
        })
        .unwrap_or_default();
    let mut queue: Vec<serde_json::Value> = Vec::new();
    for e in evs {
        if e.target.kind != handlers::Kind::Served {
            continue;
        }
        let key = format!(
            "{}/{}",
            handlers::trait_name(&e.target.service),
            e.target.method
        );
        let types = raw_types.get(&key);
        let row = flows.get(&e.target.method);
        let literals: Vec<String> = e.literals.iter().filter(|l| l.len() > 3).cloned().collect();
        let reads = row
            .and_then(|r| r.get("reads"))
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default();
        let writes = row
            .and_then(|r| r.get("writes"))
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default();
        queue.push(serde_json::json!({
            "kind": "rpc",
            "service": e.target.service,
            "method": e.target.method,
            "symbol": e.target.symbol,
            "file": e.target.file,
            "line": e.target.line,
            "bytes": e.target.size,
            "request": types.map(|t| t.0.clone()).unwrap_or_default(),
            "response": types.map(|t| t.1.clone()).unwrap_or_default(),
            "calls": e.calls,
            "literals": literals,
            "reads": reads,
            "writes": writes,
            "state": "pending",
        }));
    }
    serde_json::json!({ "tasks": queue.len(), "rows": queue })
}
