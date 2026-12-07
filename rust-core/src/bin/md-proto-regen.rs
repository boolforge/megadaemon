//! `md-proto-regen` — extrae los descriptores protobuf embebidos en un
//! binario Go y escribe un manifiesto TSV.
//!
//! ```text
//! md-proto-regen <binario> [manifiesto.tsv]
//! ```
//!
//! The entire binary is read into memory and its segments are traversed.
//! `PT_LOAD` de sólo lectura buscando los `FileDescriptorProto` que
//! `protoc-gen-go` guarda como constantes de cadena en `.rodata`.
//!
//! See `rust-core/src/proto_regen.rs` for the algorithm and measurements.
//!
//! ⚠️ This binary **has not been compiled** in the sandbox where it was written
//! (the crate weighs +200 modules and linking it in 3 GB is an OOM). compiles it
//! y testea el root.

use megadaemon_core::proto_regen;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("uso: md-proto-regen <binario> [manifiesto.tsv]");
        return ExitCode::from(2);
    }
    let binario = std::path::Path::new(&args[1]);
    let manifiesto = args
        .get(2)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("descriptores.tsv"));

    match proto_regen::escribir_manifiesto(binario, &manifiesto) {
        Ok(n) => {
            println!("descriptores extraidos: {n}");
            println!("manifiesto: {}", manifiesto.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("md-proto-regen: {e}");
            ExitCode::FAILURE
        }
    }
}
