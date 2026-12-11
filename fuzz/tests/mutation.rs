//! The bank of the fuzzing lane: the SAME harness of
//! rust-core/tests/fuzz_parsers.rs, compiled against the mirror of the
//! parsers (the same source files, without the rest of the daemon).
include!("../../rust-core/tests/fuzz_parsers.rs");
