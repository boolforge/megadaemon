#![no_main]
//! Fuzz target: the index of the stores (JSON that arrives from the network).
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let _ = megadaemon_core::store_manager::parse_index("fuzz", &text);
});
