//! `md-core` — the thin binary of the port of `core/`.
//!
//! It is the SAME dispatcher that the table of `rust-core/src/main.rs` will
//! use (`megadaemon-core core <subcommand>`): this binary only exists so
//! that the port can be run, measured and tested BEFORE the table of
//! `main.rs` is touched by the integrator.
//!
//! It prints one JSON object per invocation and it exits with 0 when it
//! worked and 1 when it did not.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match megadaemon_core::core_cli::dispatch(&args) {
        Some(0) => ExitCode::SUCCESS,
        Some(_) => ExitCode::FAILURE,
        None => {
            eprintln!("{}", megadaemon_core::core_cli::USAGE);
            ExitCode::FAILURE
        }
    }
}
