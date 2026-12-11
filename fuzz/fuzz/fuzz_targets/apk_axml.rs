#![no_main]
//! Fuzz target: the parsers of the binary manifest (AXML) of an APK.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = megadaemon_core::apk_inventory::manifest_axml(data);
    let _ = megadaemon_core::format_oracle::parse_axml(data);
});
