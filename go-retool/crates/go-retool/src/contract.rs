//! The CONTRACT of the original: the descriptors of the protobuf that its
//! binary carries, the exact type of the request and of the response of
//! every RPC, and the context that every tool of the port builds from the
//! binary.
//!
//! It lives in the library (and not in the binary) so that the evidence, the
//! queue of the port and the spec bundle of the parasite read the original
//! the SAME way: one source of truth, one place to fix.

use crate::container::scan_container;
use crate::descriptor::{self, FileDescriptor};
use crate::handlers::{self, Map, Rpc, Target};
use crate::pclntab::ParseOptions;
use crate::protodesc;
use crate::symbols::{build_export, SymbolExport};
use std::collections::HashMap;

/// Everything that is read from the binary of the original.
pub struct Context {
    /// Every function of the binary, with its file and its line.
    pub export: SymbolExport,
    /// The services of the original, with the methods of every one.
    pub services: Vec<protodesc::Service>,
    /// The descriptors of the protobuf: the FULL contract of the original.
    pub descriptors: Vec<FileDescriptor>,
    /// Where every message of the contract lives (the file that declares it
    /// and the name that it has in Rust).
    pub index: HashMap<String, (usize, String)>,
    /// The Rust type of the request and of the response of every RPC.
    pub types: HashMap<String, (String, String)>,
    /// The name of the request and of the response of every RPC, as the
    /// descriptors carry them.
    pub raw_types: HashMap<String, (String, String)>,
    /// Every RPC of the original, with the function of the app that serves
    /// it (and the candidates that lost).
    pub targets: Vec<Target>,
    /// The segments of the ELF: the bytes at an address.
    pub map: Map,
}

impl Context {
    /// Reads the original: its functions, its contract and its RPCs.
    ///
    /// It is the preamble of every mode that reads the binary, so all of them
    /// resolve the RPCs of the original in exactly the same way.
    pub fn of(data: &[u8], binary: &str) -> Result<Context, String> {
        let report = scan_container(data).map_err(|e| e.to_string())?;
        let Some(cand) = report
            .pclntab_candidates
            .iter()
            .max_by_key(|c| (c.names_resolved, c.nfunc))
        else {
            return Err("the binary has no pclntab candidate".to_string());
        };
        let offset =
            u64::from_str_radix(cand.file_offset.trim_start_matches("0x"), 16).unwrap_or(0);
        let opt = ParseOptions {
            module_index: 0,
            file_offset: offset,
            text_base: report
                .text_base_hint
                .as_deref()
                .and_then(|t| u64::from_str_radix(t.trim_start_matches("0x"), 16).ok()),
            ..Default::default()
        };
        let analysis = crate::parse_go118_plus(data, opt).map_err(|e| e.to_string())?;
        let export = build_export(&analysis, binary);
        let map = Map::of(data);
        let services = protodesc::extract_services(data);
        let descriptors = descriptors_of(data);
        let service_names: Vec<String> = services.iter().map(|s| s.service.clone()).collect();
        let index = message_index(&descriptors);
        let types = types_of(&descriptors, &service_names, &index);
        let raw_types = raw_types_of(&descriptors, &service_names);
        let rpcs: Vec<Rpc> = services
            .iter()
            .flat_map(|s| {
                s.methods.iter().map(move |m| Rpc {
                    service: s.service.clone(),
                    method: m.clone(),
                    package: s.import_path.clone(),
                })
            })
            .collect();
        let targets = handlers::resolve(&export, &rpcs);
        Ok(Context {
            export,
            services,
            descriptors,
            index,
            types,
            raw_types,
            targets,
            map,
        })
    }

    /// The number of RPC methods of the original.
    pub fn methods(&self) -> usize {
        self.services.iter().map(|s| s.methods.len()).sum()
    }
}

/// The descriptors of the protobuf that the binary carries: the FULL contract
/// of the original.
///
/// The generated Go of Google writes the FileDescriptorProto of every .proto
/// as a byte literal inside the binary, and the FIRST field of it is the name
/// of the file (which ends with ".proto"), so the contract is found by that
/// pattern and read with the decoder of the wire format.
pub fn descriptors_of(data: &[u8]) -> Vec<FileDescriptor> {
    let mut files: Vec<FileDescriptor> = Vec::new();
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

/// Where every message of the contract lives: the file that declares it and
/// the name that it has in Rust (the nested ones are flattened).
pub fn message_index(files: &[FileDescriptor]) -> HashMap<String, (usize, String)> {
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

/// The Rust type of the request and of the response of every RPC, read from
/// the descriptors.
pub fn types_of(
    files: &[FileDescriptor],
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

/// The name of the request and of the response of every RPC, with the names
/// that the descriptors carry (not the Rust paths).
pub fn raw_types_of(
    files: &[FileDescriptor],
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

/// The Rust path of a type of the contract, with the package of the file that
/// declares it (the name of the type and the package of its file can differ).
pub fn rust_path_of(
    name: &str,
    files: &[FileDescriptor],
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
    let Some((file, rust_name)) = index.get(&full).or_else(|| index.get(last)) else {
        return "serde_json::Value".to_string();
    };
    let module = files[*file].package.replace('.', "_");
    format!("crate::antigravity_rpc::contract::{module}::{rust_name}")
}
