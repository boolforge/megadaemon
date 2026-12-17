//! The port of the ORIGINAL: the RPCs of the engine of Antigravity, served
//! by Rust.
//!
//! WHY
//! ---
//! The original is a BINARY: there is no Rust to read.  The surface of its
//! services (5 services, 391 RPC methods) and the answer of every handler are
//! recovered from its own machine code: `go2rust --decompile` reads the
//! pclntab (the name, the file and the line of every function of Go) and
//! rizin (the calls and the literals that every handler builds).
//!
//! WHAT IS HERE
//! ------------
//! * `contract`: the messages that the RPCs use, with their fields (the
//!   descriptors of the protobuf of the original, read from its binary);
//! * `port`: the trait of every service of the original, with the EXACT
//!   type of its request and of its response, and the exact body of every RPC
//!   whose behavior is recovered.
//!
//! The bodies do not lie: an RPC whose answer of the original is recovered
//! returns EXACTLY that answer, and an RPC that is still pending returns an
//! error that names the function of the original that does it, with its file
//! and its line.
//!
//! The CI regenerates both files from the binary of the original and reports
//! the drift: the surface cannot say that it is complete when it is not.

/// The contract of the messages that the RPCs of the original use.
pub mod contract {
    include!("../../artifacts/re/contract/contract_rpc_generated.rs");
}

/// The port: the surface of the original with the bodies that are recovered.
pub mod port {
    include!("../../artifacts/re/port/port_generated.rs");
}

pub use contract::*;
pub use port::*;
