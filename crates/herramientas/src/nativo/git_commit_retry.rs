//! The native body of the script `tools/git-commit-retry.sh`.
//!
//! THE BODY is the file of the parasite: the FREE tiers wrote it and the
//! differential gate (crates/gates) admitted it.  The admission is
//! MECHANICAL: the original script and this body were run with the same fake
//! inputs (the same temporary directory, the same fake PATH, the same fake
//! HOME) and their stdout, their stderr and their exit code were compared
//! byte by byte.
//!
//! THE SCRIPT STAYS: the integration of the repository is central, so the
//! shell is not deleted (it is the fallback until the mobile proves the
//! native path).

use std::fs;
use std::process::Command;

// THE BODY (the file of the parasite, verbatim).
include!("../../bodies/git-commit-retry.rs");

/// The entry point of the binary: the body of the script.
///
/// The arguments are the ones of the shell: the first one is the message of
/// the commit and the rest are the paths that are added.
pub fn main(args: &[String]) -> i32 {
    run(args)
}
