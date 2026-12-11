#![no_main]
//! Fuzz target: the TWO parsers of DEX of the daemon.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // The strict one (rust-core/src/dex_decompile.rs).
    let _ = megadaemon_core::dex_decompile::DexFile::parse(data);
    // The tolerant one (rust-core/src/apk_deobfuscator.rs).
    let _ = megadaemon_core::apk_deobfuscator::DexFile::parse(data);
});
