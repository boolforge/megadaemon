//! go2rust -- the contract AND the interface of a Go binary, converted to Rust.
//!
//! USE: go2rust <binary> [--out generated.rs] [--package <prefix>]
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
//! The generated methods have a default body that refuses to lie: they name
//! the Go function that is still missing.  The surface is complete; the
//! behavior is filled in, one RPC at a time, against the original.

use go_retool::container::scan_container;
use go_retool::pclntab::ParseOptions;
use go_retool::protodesc;
use go_retool::symbols::build_export;
use go_retool::parse_go118_plus;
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
