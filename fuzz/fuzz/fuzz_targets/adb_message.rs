#![no_main]
//! Fuzz target: the protocol of ADB (the bytes that arrive from the device).
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = megadaemon_core::adb_client::Message::decode(data);
});
