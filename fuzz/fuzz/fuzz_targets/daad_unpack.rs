#![no_main]
//! Fuzz target: the unpackers of the DDA containers (ZIP, GZIP, +3DOS, ...).
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = megadaemon_core::daad_unpack::unpack_recursive(data, "fuzz.bin", 3);
    let _ = megadaemon_core::daad_unpack::extract_zip(data);
    let _ = megadaemon_core::daad_unpack::extract_gzip(data, "fuzz.gz");
    let _ = megadaemon_core::daad_unpack::peel_plus3dos(data, "fuzz.d88");
});
