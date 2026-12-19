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
use go_retool::contract;
use go_retool::corespec;
use go_retool::container::scan_container;
use go_retool::descriptor;
use go_retool::handlers;
use go_retool::llmspec;
use go_retool::nativespec;
use go_retool::pclntab::ParseOptions;
use go_retool::protodesc;
use go_retool::plan;
use go_retool::queue;
use go_retool::symbols::build_export;
use go_retool::wire;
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
    let descriptors = contract::descriptors_of(data);
    let service_names: Vec<String> = services.iter().map(|s| s.service.clone()).collect();
    let index = contract::message_index(&descriptors);
    let types = contract::types_of(&descriptors, &service_names, &index);
    let raw_types = contract::raw_types_of(&descriptors, &service_names);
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
    let flow = queue::dataflow(&descriptors, &raw_types, &targets, &insns);
    std::fs::write(
        evidence_dir.join("dataflow.json"),
        flow.to_string(),
    )
    .map_err(|e| format!("the data flow could not be written: {e}"))?;
    // THE QUEUE of the port (the small tasks that are left, with the whole
    // spec that each one needs).
    let tasks_doc = queue::tasks(&evs, &raw_types, &flow);
    std::fs::write(
        evidence_dir.join("tasks.json"),
        tasks_doc.to_string(),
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("       go2rust <binary> --core-spec [--out <file>] [--queue-out <file>]");
        println!("                       [--worklist <file>] [--rizin <bin>]");
        usage();
        if args.is_empty() {
            process::exit(2);
        }
        return;
    }
    // THE SPEC OF THE NATIVIZATION does not need the binary either: it
    // reads the scripts of the repository.
    if args.iter().any(|a| a == "--nativo-spec") {
        if let Err(e) = nativo_spec(&args) {
            eprintln!("go2rust: the spec of the nativization failed: {e}");
            process::exit(1);
        }
        return;
    }
    // THE PLAN does not need the binary: it reads the spec bundle.
    if args.iter().any(|a| a == "--llm-plan") {
        if let Err(e) = llm_plan(&args) {
            eprintln!("go2rust: the plan of the parasite failed: {e}");
            process::exit(1);
        }
        return;
    }
    // THE WIRE does not need the binary either: it reads the bodies.
    if args.iter().any(|a| a == "--llm-wire") {
        if let Err(e) = llm_wire(&args) {
            eprintln!("go2rust: the wire of the parasite failed: {e}");
            process::exit(1);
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
    let mut spec_out = PathBuf::from("artifacts/re/evidence/llm_spec.json");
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
            "--spec-out" => {
                i += 1;
                spec_out = PathBuf::from(args.get(i).cloned().unwrap_or_default());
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
        let descriptors = contract::descriptors_of(&data);
        let index = contract::message_index(&descriptors);
        let types = contract::types_of(&descriptors, &names, &index);
        let raw = contract::raw_types_of(&descriptors, &names);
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
    if args.iter().any(|a| a == "--llm-spec") {
        if let Err(e) = llm_spec(&data, binary, &rizin, &spec_out) {
            eprintln!("go2rust: the spec bundle of the parasite failed: {e}");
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


/// The help of the tool.
fn usage() {
    println!("usage: go2rust <binary> [--out generated.rs] [--package <prefix>]");
    println!("       go2rust <binary> --decompile [--evidence-dir <dir>] [--port-out <file>]");
    println!("                       [--gostub-dir <dir>] [--rizin <bin>]");
    println!("       go2rust <binary> --contract [--out-dir <dir>]");
    println!("       go2rust <binary> --subset [--out-dir <dir>]");
    println!("       go2rust <binary> --callgraph [--out-dir <dir>]");
    println!("       go2rust <binary> --llm-spec [--spec-out <file>] [--rizin <bin>]");
    println!("       go2rust --llm-plan [--spec <file>] [--out-dir <dir>] [--report <file>]");
    println!("                       [--workers N] [--force] [--limit N] [--provider <name>]");
    println!("                       [--model <name>] [--timeout N] [--budget-seconds N]");
    println!("                       [--retries N] (the tries of a task whose call failed)");
    println!("                       [--corpus <file>] (the expected answer of the original)");
    println!("                       [--core] (the plan over the CORE of the app)");
    println!("                       [--queue <file>] (the order of the work of the core)");
    println!("                       [--providers <a,b>] (an alias of --provider)");
    println!("       go2rust --nativo-spec --script <path>[,<path>...] [--out <file>]");
    println!("                       [--scenarios-dir <dir>]");
    println!("       go2rust --llm-wire --bodies-dir <dir> [--out-rust <file>]");
    println!("                       [--out-overrides <file>] [--contract <file>] [--spec <file>]");
    println!("                       [--port-dir <dir>] (the bodies that are written by hand)");
    println!("                       [--examples N]");
    println!();
    println!("THE PARASITE (the lever of the port):");
    println!("  --llm-spec  writes the spec bundle of every pending RPC: the");
    println!("              disassembly of the original, the callees, the literals");
    println!("              with their exact bytes, the layout of the messages of");
    println!("              the protobuf and the exact Rust signature.");
    println!("  --llm-plan  sends that bundle to the FREE external LLMs (Google AI");
    println!("              Studio, Groq, OpenRouter, Cerebras, Mistral, NVIDIA and");
    println!("              Pollinations) and writes the bodies that they answer.");
    println!("  --llm-wire  turns the candidate bodies into the Rust file that the");
    println!("              port compiles and into the lines of the overrides of the");
    println!("              ONE impl of the trait of every service.");
}

/// The SPEC BUNDLE of the parasite: the whole spec of every pending RPC.
///
/// It is the input of the offload: an external LLM reads the machine code of
/// the original and writes the body of the Rust function.
fn llm_spec(data: &[u8], binary: &str, rizin: &str, out: &Path) -> Result<(), String> {
    let ctx = contract::Context::of(data, binary)?;
    let bundle = llmspec::build(&ctx, rizin, Path::new(binary), data)?;
    let text = serde_json::to_string(&bundle).map_err(|e| e.to_string())?;
    // An artifact is NEVER overwritten.
    let target = plan::free_path(out)?;
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&target, text.as_bytes())
        .map_err(|e| format!("the spec bundle could not be written: {e}"))?;
    let rows = bundle
        .get("rows")
        .and_then(|v| v.as_array())
        .map(|rows| rows.len())
        .unwrap_or(0);
    eprintln!(
        "go2rust: the spec bundle of the parasite: {rows} RPC methods, {} bytes, {}",
        text.len(),
        target.display()
    );
    Ok(())
}

/// The PLAN of the parasite: the bodies of the pending RPCs, written by the
/// free external LLMs.
fn llm_plan(args: &[String]) -> Result<(), String> {
    // THE CORE: the plan over the functions of the core of the app (the
    // bundle of the core has another shape and the queue says the order).
    let core = has_flag(args, "--core");
    let spec = PathBuf::from(flag(args, "--spec").unwrap_or_else(|| {
        if core {
            "artifacts/re/evidence/core_spec.json".to_string()
        } else {
            "artifacts/re/evidence/llm_spec.json".to_string()
        }
    }));
    let queue = flag(args, "--queue").map(PathBuf::from).or_else(|| {
        if core {
            Some(PathBuf::from("artifacts/re/graph/core_queue.tsv"))
        } else {
            None
        }
    });
    let out_dir = PathBuf::from(
        flag(args, "--out-dir").unwrap_or_else(|| "artifacts/re/port".to_string()),
    );
    let options = plan::Options {
        workers: flag_usize(args, "--workers").unwrap_or(4),
        force: has_flag(args, "--force"),
        limit: flag_usize(args, "--limit"),
        provider: flag(args, "--provider").or_else(|| flag(args, "--providers")),
        model: flag(args, "--model"),
        timeout_secs: flag_usize(args, "--timeout").unwrap_or(180) as u64,
        budget_secs: flag_usize(args, "--budget-seconds").map(|v| v as u64),
        examples: flag_usize(args, "--examples").unwrap_or(3),
        retries: flag_usize(args, "--retries").unwrap_or(5),
        queue,
        corpus: flag(args, "--corpus").map(PathBuf::from),
        feedback: flag(args, "--feedback").map(PathBuf::from),
    };
    let report = plan::run(&spec, &out_dir, &options)?;
    // THE REPORT: what every provider answered (never overwritten).
    let report_path = flag(args, "--report")
        .map(PathBuf::from)
        .unwrap_or_else(|| out_dir.join("llm_report.json"));
    let target = plan::free_path(&report_path)?;
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    std::fs::write(&target, text.as_bytes())
        .map_err(|e| format!("the report could not be written: {e}"))?;
    let totals = report.get("totals").cloned().unwrap_or_default();
    eprintln!(
        "go2rust: the parasite: {} bodies, {} errors, {} skipped, {} of them parse as Rust",
        totals
            .get("ok")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        totals
            .get("errors")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        totals
            .get("skipped")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        totals
            .get("rust_ok")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
    );
    eprintln!("go2rust: the report of the parasite: {}", target.display());
    Ok(())
}

/// The WIRE of the parasite: the candidate bodies become the Rust file that
/// the port compiles and the lines of the overrides of the trait.
fn llm_wire(args: &[String]) -> Result<(), String> {
    let bodies_dir = PathBuf::from(
        flag(args, "--bodies-dir")
            .ok_or("--llm-wire needs --bodies-dir (the folder with the bodies)")?,
    );
    // THE DIRECTORY of the generated file (the CI passes --out with the
    // directory of the module of the port).
    let out_dir = flag(args, "--out").map(PathBuf::from);
    let options = wire::Options {
        bodies_dir,
        out_rust: flag(args, "--out-rust")
            .map(PathBuf::from)
            .or_else(|| {
                out_dir
                    .as_ref()
                    .map(|dir| dir.join("llm_bodies.rs"))
            })
            .unwrap_or_else(|| PathBuf::from("rust-core/src/antigravity_port/llm_bodies.rs")),
        out_overrides: flag(args, "--out-overrides")
            .map(PathBuf::from)
            .or_else(|| {
                out_dir
                    .as_ref()
                    .map(|dir| dir.join("llm_overrides.rs"))
            })
            .unwrap_or_else(|| PathBuf::from("artifacts/re/port/llm_overrides.rs")),
        contract: PathBuf::from(flag(args, "--contract").unwrap_or_else(|| {
            "artifacts/re/contract/contract_rpc_generated.rs".to_string()
        })),
        spec: PathBuf::from(flag(args, "--spec").unwrap_or_else(|| {
            "artifacts/re/evidence/llm_spec.json".to_string()
        })),
        port_dir: PathBuf::from(
            flag(args, "--port-dir")
                .unwrap_or_else(|| "rust-core/src/antigravity_port".to_string()),
        ),
    };
    let report = wire::run(&options)?;
    let report_path = flag(args, "--wire-report")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("artifacts/re/port/llm_wire_report.json"));
    let target = plan::free_path(Path::new(&report_path))?;
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    std::fs::write(&target, text.as_bytes())
        .map_err(|e| format!("the report of the wire could not be written: {e}"))?;
    let warnings = report
        .get("warnings")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    eprintln!(
        "go2rust: the wire: {} bodies wired, {} warnings, the Rust is {} and the overrides are {}",
        report.get("bodies").and_then(|v| v.as_u64()).unwrap_or(0),
        warnings,
        options.out_rust.display(),
        options.out_overrides.display()
    );
    Ok(())
}

/// The value of a flag (the one that follows it).
fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

/// The number of a flag.
fn flag_usize(args: &[String], name: &str) -> Option<usize> {
    flag(args, name).and_then(|value| value.trim().parse().ok())
}

/// Whether a flag is there.
fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}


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
    let descriptors = contract::descriptors_of(data);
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

// ===========================================================================
// THE SPEC OF THE NATIVIZATION
// ===========================================================================

/// The SPEC of the scripts that have to become native.
///
/// It is the input of the parasite of the nativization: the free external
/// LLMs read this spec (and NOT the original script) and they write the Rust
/// body of every script.  The admission of the body is the differential
/// gate (crates/gates), which runs the original and the body with the same
/// fake inputs.
fn nativo_spec(args: &[String]) -> Result<(), String> {
    let raiz = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut scripts: Vec<String> = Vec::new();
    let mut out = PathBuf::from("nativizacion/spec/scripts.json");
    let mut scenarios_dir: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--script" => {
                i += 1;
                if let Some(value) = args.get(i) {
                    for parte in value.split(',') {
                        let parte = parte.trim();
                        if !parte.is_empty() {
                            scripts.push(parte.to_string());
                        }
                    }
                }
            }
            "--out" => {
                i += 1;
                out = args.get(i).map(PathBuf::from).unwrap_or(out);
            }
            "--scenarios-dir" => {
                i += 1;
                scenarios_dir = args.get(i).map(PathBuf::from);
            }
            "--nativo-spec" => {
                // The mode itself: it is not an option of the mode.
            }
            other => {
                eprintln!("go2rust: unknown option of --nativo-spec: {other}");
                return Err(format!("unknown option {other}"));
            }
        }
        i += 1;
    }
    if scripts.is_empty() {
        return Err("--nativo-spec needs --script <path> (the scripts of the wave)".to_string());
    }
    let bundle = nativespec::bundle(&raiz, &scripts, scenarios_dir.as_deref())?;
    let text = serde_json::to_string_pretty(&bundle).map_err(|e| e.to_string())?;
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("the directory of the spec could not be created: {e}"))?;
    }
    std::fs::write(&out, text.as_bytes())
        .map_err(|e| format!("the spec could not be written: {e}"))?;
    eprintln!(
        "go2rust: the spec of the nativization: {} scripts, {} bytes, {}",
        scripts.len(),
        text.len(),
        out.display()
    );
    Ok(())
}

