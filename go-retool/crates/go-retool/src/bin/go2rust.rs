//! go2rust -- the contract AND the interface of a Go binary, converted to Rust.
//!
//! USE: go2rust <binary> [--out generated.rs] [--package <prefix>]
//!
//! It does three things, all of them from the binary itself:
//!
//! * the CONTRACT: the messages of the protobuf (the metadata of Go keeps the
//!   name of every type and the tag of every field) -> the Rust structs;
//! * the INTERFACE: the services and their RPC methods (the generated Go of
//!   the connectrpc has one client per service) -> the Rust traits;
//! * the LOW-LEVEL MAP: the file and the line of the original where each RPC
//!   is implemented (the pclntab knows it), so every generated method says
//!   WHICH Go function it replaces.
//!
//! The generated methods have a default body that refuses to lie: they name
//! the Go handler that is missing.  The surface is complete; the behavior is
//! filled in, one RPC at a time, against the original.

use go_retool::container::scan_container;
use go_retool::pclntab::ParseOptions;
use go_retool::protodesc;
use go_retool::symbols::build_export;
use go_retool::parse_go118_plus;
use std::process;

/// The Go handler of an RPC: the service, the method, the file, the line and
/// the size of the original function.
fn handlers(data: &[u8], path: &str) -> Vec<(String, String, String, i32, u64)> {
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
        // The implementation of a service: the receiver is the service.
        if !f.name.contains("Service).") && !f.name.contains("ServiceClient).") {
            continue;
        }
        let Some((receiver, method)) = f.name.rsplit_once(").") else {
            continue;
        };
        let service = match receiver.rsplit_once("(*") {
            Some((_, s)) => s.to_string(),
            None => receiver.to_string(),
        };
        // The client of the connectrpc: the service is the same one.
        let service = service
            .strip_suffix("Client")
            .unwrap_or(&service)
            .to_string();
        if !service.ends_with("Service") {
            continue;
        }
        // Only the own code of the app, and only the RPC methods: the
        // boilerplate of the protobuf (Descriptor, Reset, String, ...) is on
        // the messages, not on the services.
        let package = f.package.clone().unwrap_or_default();
        if !package.contains("jetski") {
            continue;
        }
        if matches!(
            method,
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
            service,
            method.to_string(),
            f.file.clone().unwrap_or_default(),
            f.line.unwrap_or(0),
            f.size.unwrap_or(0),
        ));
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("usage: go2rust <binary> [--out generated.rs] [--package <prefix>]");
        if args.is_empty() {
            process::exit(2);
        }
        return;
    }
    let binary = &args[0];
    let mut out = String::new();
    let mut prefix: Option<String> = None;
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
    let (mut files, associated) = protodesc::extract_from_metadata(&data, 64 * 1024);
    eprintln!("go2rust: {} types, {} fields associated", files.len(), associated);
    if let Some(p) = &prefix {
        files.retain(|f| f.package.starts_with(p.as_str()));
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let messages: usize = files.iter().map(|f| f.messages.len()).sum();
    let rust = protodesc::to_rust(&files);

    // The interface with the LOW-LEVEL MAP (the Go handler of every RPC).
    let services = protodesc::extract_services(&data);
    let methods: usize = services.iter().map(|s| s.methods.len()).sum();
    let map = handlers(&data, binary);
    let traits = protodesc::services_to_rust_mapped(&services, &map);
    eprintln!(
        "go2rust: {} services, {} RPC methods of the original, {} handlers mapped",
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
