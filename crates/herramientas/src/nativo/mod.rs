//! The native bodies of the scripts that the parasite wrote.
//!
//! A body is a file of its own (crates/herramientas/bodies/): the parasite
//! writes it and the differential gate admits it (the original and the body
//! are compared byte by byte with the same fake inputs).

pub mod git_commit_retry;
