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
//! The GENERATED file (`artifacts/re/port/port_generated.rs`) with:
//!
//! * the trait of every service of the original, with its RPC methods;
//! * the exact answer of the original for every RPC whose behavior is
//!   recovered (the refusals are verbatim: the original builds the error
//!   `<the method> is not implemented`);
//! * for the RPCs that are still pending, the name of the function of the
//!   original that does them, with its file and its line: the port does not
//!   lie about what it does not have yet.
//!
//! The CI regenerates the file from the binary of the original and reports the
//! drift: the surface cannot say that it is complete when it is not.

include!("../../artifacts/re/port/port_generated.rs");
