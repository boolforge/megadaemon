//! go2rust -- the protobuf contract of a Go binary, converted to Rust.
//!
//! USE: go2rust <binary> [--out generated.rs] [--package <prefix>]
//!
//! It extracts the descriptors that the binary embeds (the generated Go
//! files hold the serialized FileDescriptorProto of every .proto) and emits
//! the Rust of the contract: one module per package, one struct per message.

use go_retool::protodesc;
use std::process;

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
    // The INTERFACE of the original: the services and their RPC methods.
    let services = protodesc::extract_services(&data);
    let methods: usize = services.iter().map(|s| s.methods.len()).sum();
    let traits = protodesc::services_to_rust(&services);
    eprintln!(
        "go2rust: {} services, {} RPC methods of the original",
        services.len(),
        methods
    );
    let completo = format!("{rust}
{traits}");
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
        rust.len()
    );
}
