// The runner of the audit: it calls every body of the parasite and it
// prints the answer of each one (the JSON that the verdict compares
// with the corpus of the original).
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../audit_main.rs"));
