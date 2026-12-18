// ! The native tools of the development flow of MegaDaemon.
//!
// ! WHAT THIS CRATE IS
//! ------------------
// ! MEASURED (2026-12-04): the development flow of MegaDaemon was written in
// ! shell and in Python.  The gate of the nativization says that the shell may
// ! only SHRINK and the ratchet of Python says the same about the Python, so
// ! the scripts that the flow really uses (the CI, the release, the device,
// ! the mirrors) become binaries of this crate.
//!
// ! The tools keep the BEHAVIOR and the EXIT CODES of the scripts they
// ! replace: the CI, the workflows and the docs call them the same way.
//!
// ! ZERO external dependencies (except the gates crate, which has none
// ! either): a tool that the CI runs has to build in seconds and offline, in
// ! a job with no registry cache.

pub mod base64;
pub mod json;
pub mod mcp;
pub mod md5;// The native bodies of the scripts that the parasite wrote.
pub mod nativo;
pub mod net;
pub mod para;
pub mod proc;
pub mod repo;
pub mod sha;
pub mod shell;
pub mod subida;

// / The version of the tools (printed by the tools that report it).
pub const VERSION: &str = "1.0.0";
