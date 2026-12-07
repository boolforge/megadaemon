// ! Build daemon script: embeds the frida-gum payload.
//
// ! MEASURED (2026-11-24): the payload was an ISOLATED crate ⇒ two builds and the
// ! mobile had to download it from a separate Release.  Now the Android job
// ! compile the payload FIRST and pass it here through the environment variable
//! `MEGADAEMON_PAYLOAD_PATH`; este build script lo copia a `OUT_DIR` y
//! publica `MEGADAEMON_PAYLOAD_BIN` ⇒ `include_bytes!` lo mete en el
// ! daemon binary (single artifact, no network when installing).
//!
// ! If the variable is not there (local development build), a
//! fichero VACIO: el binario compila igual y `instalar()` cae al respaldo
// ! to download the Release asset.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=MEGADAEMON_PAYLOAD_PATH");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let destino = out.join("hooks_payload.so");
    let fuente = std::env::var("MEGADAEMON_PAYLOAD_PATH")
        .ok()
        .map(PathBuf::from);
    match fuente {
        Some(p) if p.is_file() => {
            // MEASURED (2026-11-25): el payload crudo son 3,12 MiB (7,6 % del
            // daemon binary).  It is COMPRESSED before embedding: the
            // daemon unzips it when installing (the .so that ends in the
            // mobile is EXACTLY the same, byte for byte).
            let crudo = std::fs::read(&p).expect("leer el payload");
            let comprimido = zstd::bulk::compress(&crudo, 19).expect("comprimir el payload");
            std::fs::write(&destino, &comprimido).expect("escribir el payload comprimido");
            println!(
                "cargo:warning=payload de frida-gum embebido ({} B crudo -> {} B comprimido, -{}%)",
                crudo.len(),
                comprimido.len(),
                100 - (comprimido.len() * 100 / crudo.len().max(1))
            );
        }
        _ => {
            // Development build: empty payload (the daemon will download it from
            // Release when necessary).
            std::fs::write(&destino, b"").expect("crear el payload vacio");
            println!("cargo:warning=sin payload de frida-gum embebido (build de desarrollo)");
        }
    }
    // The name says it: what is embedded is COMPRESSED (the daemon does it
    // unzip when installing).
    println!(
        "cargo:rustc-env=MEGADAEMON_PAYLOAD_BIN={}",
        destino.display()
    );
}
