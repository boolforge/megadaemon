//! The native `tools/git-commit-retry.sh`: the commit with the retries.
//!
//! The body is the one of the parasite and it was admitted by the
//! differential gate (the original and the body are compared byte by byte).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = megadaemon_herramientas::nativo::git_commit_retry::main(&args);
    std::process::exit(code);
}
