//! `megadaemon_rescate` — the NATIVE rescue of MegaDaemon.
//!
// ! WHAT THIS IS
//! ------------
//! The rescue used to be a shell script (`deploy/md-rescate.sh`) that the
// ! Web UI runs.  This crate is the same operation in Rust, with ONE rule
// ! that the shell could not have:
//!
// !   **THE BINARY IN SERVICE IS NEVER TOUCHED UNTIL THE NEW ONE HAS PROVEN
// !   THAT IT WORKS.**
//!
// ! The flow is:
//!
// !   1. DIAGNOSE — read-only: directories, binary in service, live daemon,
// !                   tunnel and free space.  Nothing is written.
// !   2. DOWNLOAD — the latest release of the repository, the binary and
//!                   its `.sha256`, into `<state>/tmp`, with retries.
// !   3. VERIFY — the SHA-256 of the download must match the published
// !                   one.  If it does not, NOTHING is installed.
// !   4. TEST — the DOWNLOADED binary is started in a sandbox (its own
// !                   state directory and a free port) and must answer
//!                   `/health` with 200 and with the SHA-256 of the file.
// !                   If the test fails, the binary in service is left alone.
// !   5. INSTALL — only when 3 and 4 passed: the current binary is copied
//!                   to `megadaemon-core.prev` and the new one is written
//!                   to `megadaemon-core.new` and renamed (atomic).
//!   6. RESTART    — only with `--restart` (the boss asks for a confirmation
// !                   for everything that restarts the phone).
//!   7. JOURNAL    — one JSON line per operation in `<state>/rescate.log`.
//!
//! THE RULE OF THE REPO: **inconclusive => nothing is touched**.  Every
// ! doubt (a checksum that does not match, a test that cannot be run, a
// ! daemon that answers something unexpected) stops the operation BEFORE the
//! binary in service is touched.
//!
// ! WHAT IS PURE AND WHAT IS NOT
//! ----------------------------
// ! The decisions (the checksum, the choice of the asset, the verdict of the
// ! test, the state of each step, the journal lines) live in pure functions
// ! with NO network and NO clock of their own: they are covered by the unit
//! tests of `src/tests.rs`.  The impure part (the network, the files, the
// ! processes) is a thin layer on top of them.

#![warn(missing_docs)]

pub mod checksum;
pub mod config;
pub mod decision;
pub mod diag;
pub mod health;
pub mod install;
pub mod journal;
pub mod net;
pub mod probe;
pub mod release;
pub mod smoke;
pub mod steps;

# [cfg(test)]
mod tests;

pub use checksum::Verification as ChecksumVerification;
pub use checksum::{parse_checksum, sha256_bytes, sha256_file, Checksum};
pub use config::{Cli, CliError, Config};
pub use decision::{decide, Decision, Smoke, Verification};
pub use health::{parse_health, HealthInfo};
pub use install::{install_atomically, rollback_to_prev};
pub use journal::JournalEntry;
pub use release::{choose_assets, parse_release, Asset, Release};
pub use steps::{Step, StepLog, StepStatus};
