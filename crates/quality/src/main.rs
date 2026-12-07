//! The thin binary of the crate `megadaemon-quality`.
//!
// ! The whole logic lives in the library (so the tests can use it and the
// ! daemon could call it in process, the same way it calls the gates).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    megadaemon_quality::main_como_binario(&args)
}
