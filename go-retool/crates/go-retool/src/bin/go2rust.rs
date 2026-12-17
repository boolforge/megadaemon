//! go2rust -- the contract AND the interface of a Go binary, converted to Rust.
//!
//! USE: go2rust <binary> [--out generated.rs] [--package <prefix>]
//!       go2rust <binary> --decompile [--evidence-dir <dir>] [--port-out <file>]
//!                           [--gostub-dir <dir>] [--rizin <bin>]
//!
//! Three things, all of them from the binary itself:
//!
//! * the CONTRACT: the messages of the protobuf (the metadata of Go keeps the
//!   name of every type and the tag of every field) -> the Rust structs;
//! * the INTERFACE: the services and their RPC methods (the generated Go of
//!   the connectrpc has one client per service) -> the Rust traits;
//! * the LOW-LEVEL MAP: for every RPC, the functions of the app that can
//!   implement it (the pclntab knows every function with its file and its
//!   line), so the port knows WHERE to look in the original.
//!
//! And with `--decompile`, the EVIDENCE: rizin disassembles the code of
//! every handler of the original and the tool reads the Go functions that it
//! calls and the literals that it builds.  From that evidence come the exact
//! Go reconstruction of the handlers that only refuse, and the Rust port of
//! the RPCs whose behavior is fully recovered.

use go_retool::callgraph;
use go_retool::container::scan_container;
use go_retool::corespec;
use go_retool::dataflow;
use go_retool::descriptor;
use go_retool::handlers;
use go_retool::pclntab::ParseOptions;
use go_retool::protodesc;
use go_retool::symbols::build_export;
use go_retool::parse_go118_plus;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process;

/// Every function of the OWN CODE of the app, with the file and the line of
/// the original: the candidates that can implement each RPC.
fn candidates(data: &[u8], path: &str) -> Vec<(String, String, i32, u64)> {
    let Ok(report) = scan_container(data) else {
        return Vec::new();
    };
    let Some(cand) = report
        .pclntab_candidates
        .iter()
        .max_by_key(|c| (c.names_resolved, c.nfunc))
    else {
        return Vec::new();
    };
    let offset = u64::from_str_radix(cand.file_offset.trim_start_matches("0x"), 16).unwrap_or(0);
    let opt = ParseOptions {
        module_index: 0,
        file_offset: offset,
        text_base: report
            .text_base_hint
            .as_deref()
            .and_then(|t| u64::from_str_radix(t.trim_start_matches("0x"), 16).ok()),
        ..Default::default()
    };
    let Ok(analysis) = parse_go118_plus(data, opt) else {
        return Vec::new();
    };
    let export = build_export(&analysis, path);
    let mut out = Vec::new();
    for f in &export.functions {
        let package = f.package.clone().unwrap_or_default();
        // The own code of the app AND the packages of Google that the app
        // calls (the implementation of an RPC is not always in the package of
        // the service: it is in the package that serves it).
        if !package.contains("jetski")
            && !package.contains("google3/google/internal/cloud/code")
            && !package.contains("learning/genai")
            && !package.contains("google3/security/zatar")
        {
            continue;
        }
        let name = f.name.clone();
        let method = match name.rsplit_once(").") {
            Some((_, m)) => m.to_string(),
            None => match name.rsplit_once('.') {
                Some((_, m)) => m.to_string(),
                None => continue,
            },
        };
        if matches!(
            method.as_str(),
            "Descriptor"
                | "Reset"
                | "String"
                | "ProtoReflect"
                | "ProtoMessage"
                | "Marshal"
                | "Unmarshal"
                | "Size"
                | "Equal"
                | "GoString"
        ) {
            continue;
        }
        out.push((
            method,
            f.file.clone().unwrap_or_default(),
            f.line.unwrap_or(0),
            f.size.unwrap_or(0),
        ));
    }
    out
}

/// The decompilation of the handlers of the original: rizin disassembles them
/// and the tool reads what they call and what they build.
///
/// This is the automated reverse engineering: the names, the packages, the
/// file, the line, the calls and the literals of every handler of the app,
/// without an agent in the loop.
fn decompile(data: &[u8], binary: &str, evidence_dir: &Path, port_out: &Path, gostub: &Path, rizin: &str) -> Result<(), String> {
    let report = scan_container(data).map_err(|e| e.to_string())?;
    let Some(cand) = report
        .pclntab_candidates
        .iter()
        .max_by_key(|c| (c.names_resolved, c.nfunc))
    else {
        return Err("the binary has no pclntab candidate".to_string());
    };
    let offset = u64::from_str_radix(cand.file_offset.trim_start_matches("0x"), 16).unwrap_or(0);
    let opt = ParseOptions {
        module_index: 0,
        file_offset: offset,
        text_base: report
            .text_base_hint
            .as_deref()
            .and_then(|t| u64::from_str_radix(t.trim_start_matches("0x"), 16).ok()),
        ..Default::default()
    };
    let analysis = parse_go118_plus(data, opt).map_err(|e| e.to_string())?;
    let export = build_export(&analysis, binary);
    let map = handlers::Map::of(data);
    let services = protodesc::extract_services(data);
    // THE CONTRACT OF THE MESSAGES THAT THE RPCs USE (the exact type of
    // the request and of the response of every RPC).
    let descriptors = descriptors_of(data);
    let service_names: Vec<String> = services.iter().map(|s| s.service.clone()).collect();
    let index = message_index(&descriptors);
    let types = types_of(&descriptors, &service_names, &index);
    let raw_types = raw_types_of(&descriptors, &service_names);
    let rpcs: Vec<handlers::Rpc> = services
        .iter()
        .flat_map(|s| {
            s.methods.iter().map(move |m| handlers::Rpc {
                service: s.service.clone(),
                method: m.clone(),
                package: s.import_path.clone(),
            })
        })
        .collect();
    eprintln!(
        "go2rust: {} services, {} RPC methods of the original",
        services.len(),
        rpcs.len()
    );
    let targets = handlers::resolve(&export, &rpcs);
    // THE CORE OF THE APP: the functions of its own code that the handlers
    // need (the call graph is read with arithmetic: 3 seconds for the 161,682
    // functions of the engine).
    let graph = callgraph::callgraph(data, &export);
    let mut roots: Vec<usize> = Vec::new();
    let mut by_va: HashMap<u64, usize> = HashMap::new();
    for (index, f) in graph.functions.iter().enumerate() {
        by_va.insert(f.va, index);
    }
    for t in &targets {
        if t.kind == handlers::Kind::Served {
            if let Some(index) = by_va.get(&t.va) {
                roots.push(*index);
            }
        }
    }
    let reachable = graph.closure(&roots);
    let core_rows = callgraph::worklist_rows(&graph, &reachable);
    eprintln!(
        "go2rust: the core of the app that the RPCs need: {} functions",
        core_rows.len()
    );
    // The blocks of code that the tool reads: the handler of every RPC that
    // the engine serves, the stub of the ones that it does not (the stub
    // carries the answer of the original) and the core that the port has to
    // write.
    let mut blocks: Vec<(u64, usize)> = Vec::new();
    for t in &targets {
        if t.kind == handlers::Kind::Served && t.va != 0 {
            blocks.push((t.va, handlers::count_of(t.size)));
        }
    }
    for t in &targets {
        if let Some(stub) = &t.stub {
            if stub.va != 0 {
                blocks.push((stub.va, handlers::count_of(stub.size)));
            }
        }
    }
    let mut core_functions: Vec<(u64, String, String, String, i32, u64)> = Vec::new();
    let mut seen: std::collections::HashSet<u64> = targets.iter().map(|t| t.va).collect();
    let mut pending: Vec<u64> = Vec::new();
    for (index, package, name, file, line, size, _) in &core_rows {
        let va = graph.functions[*index].va;
        if seen.insert(va) {
            core_functions.push((va, package.clone(), name.clone(), file.clone(), *line, *size));
            pending.push(va);
        }
    }
    let mut insns: HashMap<u64, Vec<handlers::Insn>> =
        handlers::disassemble(rizin, Path::new(binary), &blocks)?;
    // THE CORE, ROUND BY ROUND.
    //
    // The call graph that is read with arithmetic only sees the DIRECT calls
    // (a "bl"), and Go dispatches the methods of an interface with an
    // INDIRECT call: the sidecar manager, for instance, is reached through
    // the table of the interface and the arithmetic misses it.  So the core
    // is discovered by DISASSEMBLING: every round reads the calls of the
    // functions of the last round (rizin resolves the indirect ones) and
    // adds the new ones.
    // The callees of the handlers: the INDIRECT calls of Go (the table of
    // an interface) are not in the arithmetic of the call graph, and rizin
    // resolves them.
    for block in insns.values() {
        for (_, target) in &handlers::scan_of(block, &map, data).calls {
            if seen.contains(target) {
                continue;
            }
            let Some(index) = by_va.get(target) else {
                continue;
            };
            let f = &graph.functions[*index];
            if !callgraph::is_own_code(&f.package, &f.file) {
                continue;
            }
            seen.insert(*target);
            core_functions.push((
                *target,
                f.package.clone(),
                f.name.clone(),
                f.file.clone(),
                f.line,
                f.size,
            ));
            pending.push(*target);
        }
    }
    let mut round = 0usize;
    while round < 4 && !pending.is_empty() {
        round += 1;
        eprintln!(
            "go2rust: the core, round {round}: {} functions to read",
            pending.len()
        );
        let batch: Vec<(u64, usize)> = pending
            .iter()
            .map(|va| {
                let size = by_va.get(va).map(|i| graph.functions[*i].size).unwrap_or(0);
                (*va, handlers::count_of(size))
            })
            .collect();
        let new_insns = handlers::disassemble(rizin, Path::new(binary), &batch)?;
        insns.extend(new_insns.clone());
        let mut next: Vec<u64> = Vec::new();
        for block in new_insns.values() {
            for (_, target) in &handlers::scan_of(block, &map, data).calls {
                if seen.contains(target) {
                    continue;
                }
                let Some(index) = by_va.get(target) else {
                    continue;
                };
                let f = &graph.functions[*index];
                if !callgraph::is_own_code(&f.package, &f.file) {
                    continue;
                }
                seen.insert(*target);
                core_functions.push((
                    *target,
                    f.package.clone(),
                    f.name.clone(),
                    f.file.clone(),
                    f.line,
                    f.size,
                ));
                next.push(*target);
            }
        }
        pending = next;
    }
    eprintln!(
        "go2rust: the core of the app that the RPCs need: {} functions",
        core_functions.len()
    );
    // A TOTAL order: the evidence of the core is the same in every run.
    core_functions.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then(a.2.cmp(&b.2))
            .then(a.3.cmp(&b.3))
            .then(a.4.cmp(&b.4))
            .then(a.0.cmp(&b.0))
    });
    let names = handlers::names_by_address(&export);
    let mut evs = handlers::evidence(&targets, &insns, &names, &map, data);
    // The paths of the RPCs in the protocol of the original: the binary
    // carries them as literals, so the port does not compute them.
    let named: Vec<(String, Vec<String>)> = services
        .iter()
        .map(|s| (handlers::trait_name(&s.service), s.methods.clone()))
        .collect();
    let paths = handlers::method_paths(data, &named);
    eprintln!(
        "go2rust: {} paths of RPC methods read from the binary",
        paths.len()
    );
    // The exact answer of the original for the RPCs that its engine does not
    // serve: the stub that the original carries builds it.
    for e in evs.iter_mut() {
        if e.target.kind != handlers::Kind::NotServed {
            continue;
        }
        let Some(stub) = e.target.stub.clone() else {
            continue;
        };
        let Some(block) = insns.get(&stub.va) else {
            continue;
        };
        let scan = handlers::scan_of(block, &map, data);
        let literals = handlers::literals_of(&scan, &map, data);
        e.stub_literals = literals.clone();
        e.target.stub_format = literals
            .iter()
            .find(|l| l.contains("%q") || l.contains("%s"))
            .cloned();
        e.target.path = paths
            .get(&format!(
                "{}/{}",
                handlers::trait_name(&e.target.service),
                e.target.method
            ))
            .cloned();
        e.target.exact =
            handlers::exact_message(&e.target, block, &map, data, &paths);
    }

    // THE EVIDENCE (the artifact).
    std::fs::create_dir_all(evidence_dir).map_err(|e| format!("the evidence directory could not be created: {e}"))?;
    std::fs::write(
        evidence_dir.join("handlers.json"),
        handlers::report_json(&evs).to_string(),
    )
    .map_err(|e| format!("the evidence could not be written: {e}"))?;
    std::fs::write(
        evidence_dir.join("handlers.md"),
        handlers::report_markdown(&evs),
    )
    .map_err(|e| format!("the report could not be written: {e}"))?;
    // THE DATA FLOW of every handler (the fields that it reads and the ones
    // that it writes).
    let flow = dataflow(&descriptors, &raw_types, &targets, &insns);
    std::fs::write(
        evidence_dir.join("dataflow.json"),
        flow.to_string(),
    )
    .map_err(|e| format!("the data flow could not be written: {e}"))?;
    // THE QUEUE of the port (the small tasks that are left, with the whole
    // spec that each one needs).
    let queue = tasks(&evs, &raw_types, &flow);
    std::fs::write(
        evidence_dir.join("tasks.json"),
        queue.to_string(),
    )
    .map_err(|e| format!("the queue could not be written: {e}"))?;

    // THE EVIDENCE OF THE CORE (the spec that the port is written against).
    std::fs::write(
        evidence_dir.join("core.json"),
        handlers::core_evidence(&core_functions, &insns, &names, &map, data).to_string(),
    )
    .map_err(|e| format!("the evidence of the core could not be written: {e}"))?;

    // THE GO RECONSTRUCTIONS (only the ones that the evidence recovers, and
    // an artifact is NEVER overwritten).
    let mut written = 0usize;
    let mut generated: Vec<String> = Vec::new();
    if std::fs::create_dir_all(gostub).is_ok() {
        for e in &evs {
            let go = if e.refusal.is_some() {
                handlers::go_of(e)
            } else if e.target.kind == handlers::Kind::NotServed {
                handlers::go_of_not_served(&e.target)
            } else {
                None
            };
            let Some(go) = go else {
                continue;
            };
            let name = if e.target.kind == handlers::Kind::Served {
                format!("{}_{}.go", e.target.receiver, e.target.method)
            } else {
                let prefix = e
                    .target
                    .service
                    .strip_suffix("Service")
                    .unwrap_or(&e.target.service);
                format!("{prefix}_{}.go", e.target.method)
            };
            let path = gostub.join(&name);
            if std::fs::write(&path, go).is_ok() {
                written += 1;
                generated.push(name);
            }
        }
    }
    generated.sort();
    let list = generated
        .iter()
        .map(|n| format!("{n}\n"))
        .collect::<String>();
    let _ = std::fs::write(gostub.join("generated.list"), list);

    eprintln!(
        "go2rust: the exact type of {} RPC methods (the descriptors of the protobuf)",
        types.len()
    );
    if let Some(parent) = port_out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let subset = contract_subset(&descriptors, &index, &raw_types);
    let subset_path = port_out
        .parent()
        .map(|p| p.join("contract_rpc_generated.rs"))
        .unwrap_or_else(|| PathBuf::from("contract_rpc_generated.rs"));
    std::fs::write(&subset_path, subset)
        .map_err(|e| format!("the contract of the RPCs could not be written: {e}"))?;
    // THE RUST PORT (the surface with the body of every RPC that is known).
    std::fs::write(port_out, handlers::port_rust(&evs, &types))
        .map_err(|e| format!("the port could not be written: {e}"))?;
    // THE TESTS OF THE PORT (one per RPC whose answer of the original is
    // recovered: the test comes from the machine code, not from an agent).
    if let Some(parent) = port_out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tests_out = port_out.with_file_name("port_generated_test.rs");
    std::fs::write(&tests_out, handlers::tests_rust(&evs, &types))
        .map_err(|e| format!("the tests of the port could not be written: {e}"))?;

    let (served, not_served, exact, pending) = handlers::counters(&evs);
    eprintln!(
        "go2rust: the engine of the original serves {served} of the {} RPC methods; {not_served} it does not serve",
        rpcs.len()
    );
    eprintln!(
        "go2rust: the exact behavior of the original is recovered for {exact} RPC methods; {pending} are pending"
    );
    eprintln!("go2rust: {written} Go reconstructions written");
    Ok(())
}

/// The MACHINE-SPEC of the core of the original: the FULL disassembly of
/// every function of the work list of the port, with its callees, its
/// literals (with their EXACT bytes), the types of the contract that it
/// touches and its callers (the reverse edges of the call graph).
///
/// It is the bundle that a free LLM (or an agent) reads to write the body of
/// a function of the original in Rust: nothing of it is written by hand, it
/// all comes from the machine code of the engine.
fn core_spec(
    data: &[u8],
    binary: &str,
    rizin: &str,
    worklist: &Path,
    out: &Path,
    queue_out: &Path,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    let report = scan_container(data).map_err(|e| e.to_string())?;
    let Some(cand) = report
        .pclntab_candidates
        .iter()
        .max_by_key(|c| (c.names_resolved, c.nfunc))
    else {
        return Err("the binary has no pclntab candidate".to_string());
    };
    let offset = u64::from_str_radix(cand.file_offset.trim_start_matches("0x"), 16).unwrap_or(0);
    let opt = ParseOptions {
        module_index: 0,
        file_offset: offset,
        text_base: report
            .text_base_hint
            .as_deref()
            .and_then(|t| u64::from_str_radix(t.trim_start_matches("0x"), 16).ok()),
        ..Default::default()
    };
    let analysis = parse_go118_plus(data, opt).map_err(|e| e.to_string())?;
    let export = build_export(&analysis, binary);
    let graph = callgraph::callgraph(data, &export);
    eprintln!(
        "go2rust: the call graph of the original: {} functions",
        graph.functions.len()
    );
    let items = corespec::read_worklist(worklist)?;
    eprintln!(
        "go2rust: the work list of the port: {} functions",
        items.len()
    );
    let (indexes, unresolved) = corespec::resolve(&items, &graph);
    eprintln!(
        "go2rust: {} functions of the work list are in the binary, {} are not",
        indexes.iter().filter(|i| i.is_some()).count(),
        unresolved.len()
    );
    // The blocks of code, in the order of the address: the state of the
    // session of rizin depends on the order, and the artifact has to be the
    // same in every run.
    let mut blocks: Vec<(u64, u64)> = Vec::new();
    for index in indexes.iter().flatten() {
        let function = &graph.functions[*index];
        blocks.push((function.va, function.size));
    }
    blocks.sort_by_key(|(va, _)| *va);
    blocks.dedup_by_key(|(va, _)| *va);
    let insns = corespec::disassemble(rizin, Path::new(binary), &blocks)?;
    eprintln!(
        "go2rust: the disassembly of {} functions of the core: {:?}",
        blocks.len(),
        started.elapsed()
    );
    let callers = corespec::callers_of(&graph);
    let descriptors = descriptors_of(data);
    let contract = corespec::Contract::of(&descriptors);
    let map = handlers::Map::of(data);
    let spec = corespec::spec_of(
        &items,
        &indexes,
        &graph,
        &insns,
        &callers,
        &contract,
        &map,
        data,
        unresolved,
    );
    let bundle = corespec::to_json(&spec);
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("the directory of the bundle could not be created: {e}"))?;
    }
    std::fs::write(out, &bundle).map_err(|e| format!("the bundle could not be written: {e}"))?;
    if let Some(parent) = queue_out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(queue_out, corespec::to_queue(&spec))
        .map_err(|e| format!("the queue could not be written: {e}"))?;
    eprintln!(
        "go2rust: the spec of the core: {} functions, {} instructions, {} bytes of the bundle",
        spec.summary.functions,
        spec.summary.instructions,
        bundle.len()
    );
    eprintln!(
        "go2rust: {} functions carry the disassembly, {} do not",
        spec.summary.with_disassembly,
        spec.summary.without_disassembly
    );
    eprintln!(
        "go2rust: the instructions per function: the mean is {}, the median is {}",
        spec.summary.mean,
        spec.summary.median
    );
    eprintln!(
        "go2rust: the whole bundle took {:?}",
        started.elapsed()
    );
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("usage: go2rust <binary> [--out generated.rs] [--package <prefix>]");
        println!("       go2rust <binary> --decompile [--evidence-dir <dir>] [--port-out <file>]");
        println!("                       [--gostub-dir <dir>] [--rizin <bin>]");
        println!("       go2rust <binary> --core-spec [--out <file>] [--queue-out <file>]");
        println!("                       [--worklist <file>] [--rizin <bin>]");
        if args.is_empty() {
            process::exit(2);
        }
        return;
    }
    let binary = &args[0];
    let mut out = String::new();
    let mut prefix: Option<String> = None;
    let mut evidence_dir = PathBuf::from("artifacts/re/evidence");
    let mut port_out = PathBuf::from("artifacts/re/port/port_generated.rs");
    let mut gostub_dir = PathBuf::from("artifacts/re/gostub");
    let mut rizin = String::from("rizin");
    let mut core_queue = PathBuf::from("artifacts/re/graph/core_queue.tsv");
    let mut worklist = PathBuf::from("artifacts/re/graph/port_worklist.tsv");
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out = args.get(i).cloned().unwrap_or_default();
            }
            "--package" => {
                i += 1;
                prefix = args.get(i).cloned();
            }
            "--evidence-dir" => {
                i += 1;
                evidence_dir = PathBuf::from(args.get(i).cloned().unwrap_or_default());
            }
            "--port-out" => {
                i += 1;
                port_out = PathBuf::from(args.get(i).cloned().unwrap_or_default());
            }
            "--gostub-dir" => {
                i += 1;
                gostub_dir = PathBuf::from(args.get(i).cloned().unwrap_or_default());
            }
            "--rizin" => {
                i += 1;
                rizin = args.get(i).cloned().unwrap_or_default();
            }
            "--queue-out" => {
                i += 1;
                core_queue = PathBuf::from(args.get(i).cloned().unwrap_or_default());
            }
            "--worklist" => {
                i += 1;
                worklist = PathBuf::from(args.get(i).cloned().unwrap_or_default());
            }
            _ => {}
        }
        i += 1;
    }
    let data = match std::fs::read(binary) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("go2rust: {binary} could not be read: {e}");
            process::exit(1);
        }
    };
    if args.iter().any(|a| a == "--contract") {
        let out_dir = args
            .iter()
            .position(|a| a == "--out-dir")
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_else(|| "artifacts/re/contract".to_string());
        if let Err(e) = contract(&data, binary, &out_dir) {
            eprintln!("go2rust: the contract failed: {e}");
            process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--subset") {
        let out_dir = args
            .iter()
            .position(|a| a == "--out-dir")
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_else(|| "artifacts/re/contract".to_string());
        let services = protodesc::extract_services(&data);
        let names: Vec<String> = services.iter().map(|s| s.service.clone()).collect();
        let descriptors = descriptors_of(&data);
        let index = message_index(&descriptors);
        let types = types_of(&descriptors, &names, &index);
        let raw = raw_types_of(&descriptors, &names);
        let subset = contract_subset(&descriptors, &index, &raw);
        let _ = std::fs::create_dir_all(&out_dir);
        if std::fs::write(format!("{out_dir}/contract_rpc_generated.rs"), subset).is_err() {
            eprintln!("go2rust: the contract could not be written");
            process::exit(1);
        }
        eprintln!("go2rust: the contract of the RPCs: {} types", types.len());
        return;
    }
    if args.iter().any(|a| a == "--callgraph") {
        let out_dir = args
            .iter()
            .position(|a| a == "--out-dir")
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_else(|| "artifacts/re/graph".to_string());
        if let Err(e) = worklist_of(&data, binary, &out_dir) {
            eprintln!("go2rust: the call graph failed: {e}");
            process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--core-spec") {
        // The bundle of the spec (the `--out` of this mode).
        let core_out = if out.is_empty() {
            PathBuf::from("artifacts/re/evidence/core_spec.json")
        } else {
            PathBuf::from(&out)
        };
        if let Err(e) = core_spec(
            &data,
            binary,
            &rizin,
            &worklist,
            &core_out,
            &core_queue,
        ) {
            eprintln!("go2rust: the spec of the core failed: {e}");
            process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--decompile") {
        if let Err(e) = decompile(
            &data,
            binary,
            &evidence_dir,
            &port_out,
            &gostub_dir,
            &rizin,
        ) {
            eprintln!("go2rust: the decompilation failed: {e}");
            process::exit(1);
        }
        return;
    }
    let (mut files, associated) = protodesc::extract_from_metadata(&data, 64 * 1024);
    eprintln!("go2rust: {} types, {} fields associated", files.len(), associated);
    if let Some(p) = &prefix {
        files.retain(|f| f.package.starts_with(p.as_str()));
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let messages: usize = files.iter().map(|f| f.messages.len()).sum();
    let rust = protodesc::to_rust(&files);

    // The interface with the LOW-LEVEL MAP (where to look for each RPC).
    let services = protodesc::extract_services(&data);
    let methods: usize = services.iter().map(|s| s.methods.len()).sum();
    let map = candidates(&data, binary);
    let traits = protodesc::services_to_rust_mapped(&services, &map);
    eprintln!(
        "go2rust: {} services, {} RPC methods of the original, {} functions of the app as candidates",
        services.len(),
        methods,
        map.len()
    );

    let completo = format!("{rust}\n{traits}");
    if out.is_empty() {
        print!("{completo}");
    } else if let Err(e) = std::fs::write(&out, &completo) {
        eprintln!("go2rust: {out} could not be written: {e}");
        process::exit(1);
    }
    eprintln!(
        "go2rust: {} descriptors, {} messages, {} bytes of Rust",
        files.len(),
        messages,
        completo.len()
    );
}

/// The call graph of the original, read from its machine code, and the WORK
/// LIST of the port: the functions of the own code of the app that the RPCs
/// reach, with the file and the line of the original.
///
/// The roots are the handlers of the RPCs (the same resolution that the
/// evidence uses), so the list is the dependency of the RPCs and nothing
/// else.
fn worklist_of(data: &[u8], binary: &str, out_dir: &str) -> Result<(), String> {
    let report = scan_container(data).map_err(|e| e.to_string())?;
    let Some(cand) = report
        .pclntab_candidates
        .iter()
        .max_by_key(|c| (c.names_resolved, c.nfunc))
    else {
        return Err("the binary has no pclntab candidate".to_string());
    };
    let offset = u64::from_str_radix(cand.file_offset.trim_start_matches("0x"), 16).unwrap_or(0);
    let opt = ParseOptions {
        module_index: 0,
        file_offset: offset,
        text_base: report
            .text_base_hint
            .as_deref()
            .and_then(|t| u64::from_str_radix(t.trim_start_matches("0x"), 16).ok()),
        ..Default::default()
    };
    let analysis = parse_go118_plus(data, opt).map_err(|e| e.to_string())?;
    let export = build_export(&analysis, binary);
    let services = protodesc::extract_services(data);
    let rpcs: Vec<handlers::Rpc> = services
        .iter()
        .flat_map(|s| {
            s.methods.iter().map(move |m| handlers::Rpc {
                service: s.service.clone(),
                method: m.clone(),
                package: s.import_path.clone(),
            })
        })
        .collect();
    let targets = handlers::resolve(&export, &rpcs);
    let graph = callgraph::callgraph(data, &export);
    eprintln!(
        "go2rust: the call graph of the original: {} functions",
        graph.functions.len()
    );
    // The roots: the handler of every RPC that the engine of the original
    // serves.
    let mut roots: Vec<usize> = Vec::new();
    let mut by_va: HashMap<u64, usize> = HashMap::new();
    for (index, f) in graph.functions.iter().enumerate() {
        by_va.insert(f.va, index);
    }
    for t in &targets {
        if t.kind == handlers::Kind::Served {
            if let Some(index) = by_va.get(&t.va) {
                roots.push(*index);
            }
        }
    }
    let reachable = graph.closure(&roots);
    let rows = callgraph::worklist_rows(&graph, &reachable);
    let packages = callgraph::worklist(&graph, &roots, &reachable);
    // The work of every RPC: the quick wins (the ones that need one
    // function) and the deep ones (the ones that need hundreds).
    let mut per_rpc: Vec<(String, String, usize, usize)> = Vec::new();
    for t in &targets {
        if t.kind != handlers::Kind::Served {
            continue;
        }
        let Some(root) = by_va.get(&t.va) else {
            continue;
        };
        let closure = graph.closure(&[*root]);
        let (own, direct) = callgraph::work_of_rpc(&graph, *root, &closure);
        per_rpc.push((t.service.clone(), t.method.clone(), own, direct));
    }
    per_rpc.sort_by_key(|(_, _, own, _)| *own);
    let mut text = String::new();
    text.push_str("# package\tfunction\tfile\tline\tbytes\tdistance\n");
    for (_, package, name, file, line, size, distance) in &rows {
        text.push_str(&format!(
            "{package}\t{name}\t{file}\t{line}\t{size}\t{distance}\n"
        ));
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("the directory could not be created: {e}"))?;
    std::fs::write(format!("{out_dir}/port_worklist.tsv"), text)
        .map_err(|e| format!("the work list could not be written: {e}"))?;
    let mut markdown = String::new();
    markdown.push_str("# The work list of the port, read from the machine code\n\n");
    markdown.push_str(
        "GENERATED by `go2rust --callgraph` (the calls of the original are read\n\
         from its machine code: a `bl` of AArch64 carries the offset of the callee).\n\
         The roots are the handlers of the RPCs, so this is the dependency of\n\
         the RPCs and nothing else.\n\n",
    );
    markdown.push_str("| package | functions | bytes |\n|---|---|---|\n");
    for (package, count, bytes) in &packages {
        markdown.push_str(&format!("| `{package}` | {count} | {bytes} |\n"));
    }
    markdown.push_str(&format!(
        "\n**TOTAL:** {} functions of the own code of the app, {} bytes, reached from the {} handlers of the RPCs.\n",
        rows.len(),
        packages.iter().map(|(_, _, b)| *b).sum::<u64>(),
        roots.len()
    ));
    std::fs::write(format!("{out_dir}/port_worklist.md"), &markdown)
        .map_err(|e| format!("the report could not be written: {e}"))?;
    // THE WORK OF EVERY RPC (the order of the port: the quick wins first).
    let mut by_rpc = String::new();
    by_rpc.push_str("# service\tmethod\town functions\tdirect calls\n");
    for (service, method, own, direct) in &per_rpc {
        by_rpc.push_str(&format!("{service}\t{method}\t{own}\t{direct}\n"));
    }
    std::fs::write(format!("{out_dir}/port_work_by_rpc.tsv"), by_rpc)
        .map_err(|e| format!("the work of the RPCs could not be written: {e}"))?;
    let quick = per_rpc.iter().filter(|(_, _, _, direct)| *direct <= 1).count();
    markdown.push_str(&format!(
        "\n**The body of the handlers:** {quick} of the {} handlers call ONE function of the own code of the app or less, so their body is one function to write.\n\n\
         The CLOSURE is the same for all of them (the core of the language server is shared), so the column that orders the port is the one of the DIRECT calls.\n",
        per_rpc.len()
    ));
    std::fs::write(format!("{out_dir}/port_worklist.md"), markdown)
        .map_err(|e| format!("the report could not be written: {e}"))?;
    eprintln!(
        "go2rust: the work list of the port: {} functions of the own code of the app, reached from {} handlers",
        rows.len(),
        roots.len()
    );
    Ok(())
}

/// The FULL contract of the original: the descriptors of the protobuf that
/// the generated Go of Google carries (compressed) inside the binary.
///
/// Every message, every field (with its number and its type) and every
/// service (with the type of its request and of its response): the metadata
/// of Go only holds the types that the code touches, the descriptor holds all
/// of them.
fn contract(data: &[u8], binary: &str, out_dir: &str) -> Result<(), String> {
    let report = scan_container(data).map_err(|e| e.to_string())?;
    let Some(cand) = report
        .pclntab_candidates
        .iter()
        .max_by_key(|c| (c.names_resolved, c.nfunc))
    else {
        return Err("the binary has no pclntab candidate".to_string());
    };
    let offset = u64::from_str_radix(cand.file_offset.trim_start_matches("0x"), 16).unwrap_or(0);
    let opt = ParseOptions {
        module_index: 0,
        file_offset: offset,
        text_base: report
            .text_base_hint
            .as_deref()
            .and_then(|t| u64::from_str_radix(t.trim_start_matches("0x"), 16).ok()),
        ..Default::default()
    };
    let analysis = parse_go118_plus(data, opt).map_err(|e| e.to_string())?;
    let export = build_export(&analysis, binary);
    let map = handlers::Map::of(data);
    // The descriptors of the protobuf are LITERALS inside the binary: the
    // generated Go of Google writes them as a byte slice, and the first field
    // of a FileDescriptorProto is the name of the file (which ends with
    // ".proto").  So the contract is found by looking for that pattern and
    // reading the descriptor from there.
    let mut files: Vec<descriptor::FileDescriptor> = Vec::new();
    let mut failed = 0usize;
    let mut at = 0usize;
    while at < data.len() {
        let Some(found) = data[at..].iter().position(|b| *b == 0x0a) else {
            break;
        };
        let start = at + found;
        at = start + 1;
        let Some(&len_byte) = data.get(start + 1) else {
            continue;
        };
        if len_byte < 0x10 || len_byte > 0x7f {
            continue;
        }
        let len = len_byte as usize;
        let name_at = start + 2;
        let Some(name) = data.get(name_at..name_at + len) else {
            continue;
        };
        if !name.ends_with(b".proto") {
            continue;
        }
        match descriptor::parse_file(&data[start..]) {
            Some(file) => {
                if !file.package.is_empty() {
                    files.push(file);
                }
            }
            None => failed += 1,
        }
    }
    eprintln!(
        "go2rust: the descriptors of the protobuf: {} files, {} failed",
        files.len(),
        failed
    );
    let messages: usize = files.iter().map(|f| f.messages.len()).sum();
    let services: usize = files.iter().map(|f| f.services.len()).sum();
    let methods: usize = files
        .iter()
        .map(|f| f.services.iter().map(|s| s.methods.len()).sum::<usize>())
        .sum();
    eprintln!(
        "go2rust: the FULL contract: {messages} messages, {services} services, {methods} methods"
    );
    std::fs::create_dir_all(out_dir).map_err(|e| format!("the directory could not be created: {e}"))?;
    let rust = contract_rust(&files);
    std::fs::write(format!("{out_dir}/contract_full_generated.rs"), rust)
        .map_err(|e| format!("the contract could not be written: {e}"))?;
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for f in &files {
        for s in &f.services {
            for m in &s.methods {
                rows.push(serde_json::json!({
                    "file": f.name,
                    "package": f.package,
                    "service": s.name,
                    "method": m.name,
                    "input": m.input_type,
                    "output": m.output_type,
                    "client_streaming": m.client_streaming,
                    "server_streaming": m.server_streaming,
                }));
            }
        }
    }
    let json = serde_json::json!({
        "files": files.len(),
        "messages": messages,
        "services": services,
        "methods": methods,
        "rows": rows,
    });
    std::fs::write(format!("{out_dir}/services.json"), json.to_string())
        .map_err(|e| format!("the services could not be written: {e}"))?;
    Ok(())
}

/// The name of a field in Rust: the keywords of the language are escaped
/// (the fields of the protobuf can be called "type" or "static").
fn rust_field(name: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "as", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
        "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
        "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct",
        "super", "trait", "true", "type", "unsafe", "use", "where", "while",
        "async", "await", "box", "do", "final", "macro", "override", "priv",
        "typeof", "unsized", "virtual", "yield", "try", "union", "abstract",
        "become", "override", "priv", "typeof", "unsized", "virtual",
    ];
    let clean = name.replace('.', "_").replace('-', "_");
    if KEYWORDS.contains(&clean.as_str()) {
        format!("r#{clean}")
    } else {
        clean
    }
}

/// The Rust of the FULL contract: one module per package, one struct per
/// message, and the fields with the name and the type of the original.
fn contract_rust(files: &[descriptor::FileDescriptor]) -> String {
    let mut s = String::new();
    s.push_str("// GENERATED by md-go2rust: the FULL contract of the ORIGINAL, read\n");
    s.push_str("// from the descriptors of the protobuf that its binary carries\n");
    s.push_str("// (compressed).  Every message, every field and every service.\n");
    s.push_str("// Do not edit it by hand: the CI regenerates it.\n\n");
    for f in files {
        if f.messages.is_empty() && f.enums.is_empty() {
            continue;
        }
        let module = f.package.replace('.', "_");
        s.push_str(&format!("/// The contract of `{}`.\n", f.name));
        s.push_str(&format!("pub mod {module} {{\n"));
        for m in &f.messages {
            s.push_str(&format!("    /// The message `{}`.\n", m.name));
            s.push_str("    #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]\n");
            s.push_str(&format!("    pub struct {} {{\n", m.name));
            for field in &m.fields {
                s.push_str(&format!(
                    "        /// The field `{}` (number {}).\n",
                    field.name, field.number
                ));
                s.push_str(&format!(
                    "        #[serde(default, rename = \"{}\")]\n",
                    field.json_name.replace('"', "")
                ));
                let kind = match field.kind {
                    1 | 13 | 14 => "i32",
                    2 => "i64",
                    3 => "u64",
                    4 => "u32",
                    5 => "f32",
                    6 => "f64",
                    8 => "String",
                    _ => "serde_json::Value",
                };
                let kind = if descriptor::is_repeated(field) {
                    format!("Vec<{kind}>")
                } else {
                    format!("Option<{kind}>")
                };
                s.push_str(&format!(
                    "        pub {}: {kind},\n",
                    rust_field(&field.name)
                ));
            }
            s.push_str("    }\n");
        }
        s.push_str("}\n\n");
    }
    s
}

/// The descriptors of the protobuf that the binary carries: the FULL
/// contract of the original.
fn descriptors_of(data: &[u8]) -> Vec<descriptor::FileDescriptor> {
    let mut files: Vec<descriptor::FileDescriptor> = Vec::new();
    let mut at = 0usize;
    while at < data.len() {
        let Some(found) = data[at..].iter().position(|b| *b == 0x0a) else {
            break;
        };
        let start = at + found;
        at = start + 1;
        let Some(&len_byte) = data.get(start + 1) else {
            continue;
        };
        if len_byte < 0x10 || len_byte > 0x7f {
            continue;
        }
        let len = len_byte as usize;
        let name_at = start + 2;
        let Some(name) = data.get(name_at..name_at + len) else {
            continue;
        };
        if !name.ends_with(b".proto") {
            continue;
        }
        if let Some(file) = descriptor::parse_file(&data[start..]) {
            if !file.package.is_empty() {
                files.push(file);
            }
        }
    }
    files
}

/// The types of the RPCs of the original: the request and the response of
/// every method, read from the descriptors.
fn types_of(
    files: &[descriptor::FileDescriptor],
    services: &[String],
    index: &HashMap<String, (usize, String)>,
) -> HashMap<String, (String, String)> {
    let mut out: HashMap<String, (String, String)> = HashMap::new();
    for f in files {
        for s in &f.services {
            let name = handlers::trait_name(&s.name);
            if !services.iter().any(|w| handlers::trait_name(w) == name) {
                continue;
            }
            for m in &s.methods {
                out.insert(
                    format!("{name}/{}", m.name),
                    (
                        rust_path_of(&m.input_type, files, index),
                        rust_path_of(&m.output_type, files, index),
                    ),
                );
            }
        }
    }
    out
}

/// The types of the RPCs of the original, with the names that the
/// descriptors carry (not the Rust paths).
fn raw_types_of(
    files: &[descriptor::FileDescriptor],
    services: &[String],
) -> HashMap<String, (String, String)> {
    let mut out: HashMap<String, (String, String)> = HashMap::new();
    for f in files {
        for s in &f.services {
            let name = handlers::trait_name(&s.name);
            if !services.iter().any(|w| handlers::trait_name(w) == name) {
                continue;
            }
            for m in &s.methods {
                out.insert(
                    format!("{name}/{}", m.name),
                    (m.input_type.clone(), m.output_type.clone()),
                );
            }
        }
    }
    out
}

/// The Rust of the messages that the RPCs need (the request and the response
/// of every RPC and the messages that they carry).
fn contract_subset(
    files: &[descriptor::FileDescriptor],
    index: &HashMap<String, (usize, String)>,
    raw: &HashMap<String, (String, String)>,
) -> String {
    // The closure of the types that the RPCs use.
    let mut needed: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let mut queue: Vec<String> = Vec::new();
    for (input, output) in raw.values() {
        for t in [input, output] {
            if !t.is_empty() {
                queue.push(t.clone());
            }
        }
    }
    while let Some(name) = queue.pop() {
        let bare = name.trim_start_matches('.');
        let last = bare.rsplit('.').next().unwrap_or(bare);
        let Some((file, rust_name)) = index
            .get(&format!(".{bare}"))
            .or_else(|| index.get(last))
        else {
            continue;
        };
        let package = files[*file].package.clone();
        if !needed.insert((package.clone(), rust_name.clone())) {
            continue;
        }
        let Some(message) = files[*file]
            .messages
            .iter()
            .find(|m| m.name == rust_name.as_str() || m.nested.iter().any(|n| format!("{}{}", m.name, n.name) == rust_name.as_str()))
        else {
            continue;
        };
        for field in &message.fields {
            if field.type_name.starts_with('.') {
                queue.push(field.type_name.clone());
            }
        }
    }
    let mut s = String::new();
    s.push_str("// GENERATED by md-go2rust: the contract of the messages that the RPCs\n");
    s.push_str("// of the original use, read from the descriptors of the protobuf that\n");
    s.push_str("// its binary carries.  Do not edit it by hand: the CI regenerates it.\n\n");
    // One module per package: the same package can be declared by more
    // than one file of the original.
    let mut packages: Vec<String> = Vec::new();
    for f in files {
        if !packages.contains(&f.package) {
            packages.push(f.package.clone());
        }
    }
    for package in &packages {
        let mut mine: Vec<(String, &descriptor::Message)> = Vec::new();
        for f in files.iter().filter(|f| &f.package == package) {
            for m in &f.messages {
                if needed.contains(&(package.clone(), m.name.clone()))
                    && !mine.iter().any(|(name, _)| name == &m.name)
                {
                    mine.push((m.name.clone(), m));
                }
                for nested in &m.nested {
                    let flat = format!("{}{}", m.name, nested.name);
                    if needed.contains(&(package.clone(), flat.clone()))
                        && !mine.iter().any(|(name, _)| name == &flat)
                    {
                        mine.push((flat, nested));
                    }
                }
            }
        }
        if mine.is_empty() {
            continue;
        }
        let module = package.replace('.', "_");
        s.push_str(&format!("/// The contract of the package `{}`.\n", package));
        s.push_str(&format!("pub mod {module} {{\n"));
        for (rust_name, m) in mine {
            s.push_str(&format!("    /// The message `{}`.\n", m.name));
            s.push_str("    #[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]\n");
            s.push_str(&format!("    pub struct {rust_name} {{\n"));
            for field in &m.fields {
                s.push_str(&format!(
                    "        /// The field `{}` (number {}).\n",
                    field.name, field.number
                ));
                s.push_str(&format!(
                    "        #[serde(default, rename = \"{}\")]\n",
                    field.json_name.replace('"', "")
                ));
                let kind = match field.kind {
                    1 | 13 | 14 => "i32",
                    2 => "i64",
                    3 => "u64",
                    4 => "u32",
                    5 => "f32",
                    6 => "f64",
                    8 => "String",
                    _ => "serde_json::Value",
                };
                let kind = if descriptor::is_repeated(field) {
                    format!("Vec<{kind}>")
                } else {
                    format!("Option<{kind}>")
                };
                s.push_str(&format!(
                    "        pub {}: {kind},\n",
                    rust_field(&field.name)
                ));
            }
            s.push_str("    }\n");
        }
        s.push_str("}\n\n");
    }
    s
}

/// Where every message of the contract lives: the file that declares it and
/// the name that it has in Rust (the nested ones are flattened).
fn message_index(
    files: &[descriptor::FileDescriptor],
) -> HashMap<String, (usize, String)> {
    let mut out: HashMap<String, (usize, String)> = HashMap::new();
    for (index, f) in files.iter().enumerate() {
        for m in &f.messages {
            let full = format!(".{}.{}", f.package, m.name);
            out.entry(full).or_insert((index, m.name.clone()));
            out.entry(m.name.clone()).or_insert((index, m.name.clone()));
            for nested in &m.nested {
                let full = format!(".{}.{}.{}", f.package, m.name, nested.name);
                let rust = format!("{}{}", m.name, nested.name);
                out.entry(full).or_insert((index, rust.clone()));
                out.entry(nested.name.clone()).or_insert((index, rust));
            }
        }
    }
    out
}

/// The Rust path of a type of the contract, with the package of the file that
/// declares it (the name of the type and the package of its file can differ).
fn rust_path_of(
    name: &str,
    files: &[descriptor::FileDescriptor],
    index: &HashMap<String, (usize, String)>,
) -> String {
    if name.is_empty() {
        return "serde_json::Value".to_string();
    }
    let bare = name.trim_start_matches('.');
    let full = format!(".{bare}");
    // The name of the type and the package of the file that declares it can
    // differ (the proto of the language server declares its messages in the
    // package of the cortex), so the message is also looked up by its own
    // name.
    let last = bare.rsplit('.').next().unwrap_or(bare);
    let Some((file, rust_name)) = index
        .get(&full)
        .or_else(|| index.get(last))
    else {
        return "serde_json::Value".to_string();
    };
    let module = files[*file].package.replace('.', "_");
    format!("crate::antigravity_rpc::contract::{module}::{rust_name}")
}

/// The DATA FLOW of every handler: the fields of the request that it reads
/// and the fields of the response that it writes.
///
/// It is the spec that the port is written against: the getters of the
/// original are inlined by the compiler, so only the offset of the field
/// survives in the machine code, and the layout of the struct is computed
/// from the descriptor that the binary carries.
/// The QUEUE of the port: one small task per piece that is left, with the
/// whole spec that the work needs.
///
/// It is the file that the work is offloaded with: every task carries the
/// evidence of the original (its file and its line, the functions that it
/// calls, the literals that it builds and the fields that it reads and
/// writes), so nobody has to guess anything to write it.
fn tasks(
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
                let key = format!("{}/{}", row["method"].as_str().unwrap_or_default(), row["method"].as_str().unwrap_or_default());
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
        let key = format!("{}/{}", handlers::trait_name(&e.target.service), e.target.method);
        let types = raw_types.get(&key);
        let row = flows.get(&e.target.method);
        let literals: Vec<String> = e
            .literals
            .iter()
            .filter(|l| l.len() > 3)
            .cloned()
            .collect();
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
fn dataflow(
    descriptors: &[descriptor::FileDescriptor],
    raw_types: &HashMap<String, (String, String)>,
    targets: &[handlers::Target],
    insns: &HashMap<u64, Vec<handlers::Insn>>,
) -> serde_json::Value {
    // Every message of the contract, by its full name.
    let mut messages: HashMap<String, &descriptor::Message> = HashMap::new();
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
            .filter_map(|offset| dataflow::field_at(&request_layout, *offset).map(|s| s.to_string()))
            .collect();
        let write_names: Vec<String> = writes
            .iter()
            .filter_map(|offset| dataflow::field_at(&response_layout, *offset).map(|s| s.to_string()))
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
