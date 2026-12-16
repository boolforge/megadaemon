//! md-agy-parity -- the parity between the installed Antigravity and the native implementation.
//!
//! USE: md-agy-parity [--markdown] [--publicar [--state-dir DIR]]
//!
//! It prints the matrix of the features of the app installed on the phone
//! against the tools that the daemon publishes, and with --publicar it writes
//! the report, appends the line to the manifest and uploads it to Drive.

use megadaemon_core::antigravity_parity;
use std::io::Write;
use std::path::PathBuf;

/// The usage of the binary (one language in the whole daemon: English).
const USO: &str = "usage: md-agy-parity [--markdown] [--publicar [--state-dir DIR]]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USO}");
        return;
    }
    let md = args.iter().any(|a| a == "--markdown");
    let want_publish = args.iter().any(|a| a == "--publicar");
    let state_dir = args
        .iter()
        .position(|a| a == "--state-dir")
        .and_then(|i| args.get(i + 1))
        .cloned();

    if md {
        print!("{}", antigravity_parity::markdown());
    } else {
        println!("{}", antigravity_parity::compare());
    }
    if !want_publish {
        return;
    }

    // THE REPORT ON DISK (the artifact rule: one line per artifact).
    let texto = antigravity_parity::markdown();
    let dir = PathBuf::from("artifacts").join("re").join("agy-parity");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("md-agy-parity: {}: {e}", dir.display());
        std::process::exit(1);
    }
    let ruta = dir.join("informe.md");
    if let Err(e) = std::fs::write(&ruta, &texto) {
        eprintln!("md-agy-parity: {}: {e}", ruta.display());
        std::process::exit(1);
    }
    let bytes = texto.as_bytes();
    let sha = megadaemon_core::apk_deobfuscator::sha256_hex(bytes);
    let linea = format!(
        "{{\"path\":\"{}\",\"sha256\":\"{}\",\"bytes\":{},\"producer\":\"md-agy-parity\",\"inputs\":[{{\"path\":\"module:antigravity_parity\",\"sha256\":\"{}\"}}],\"timestamp\":{},\"reason\":\"the parity between the installed Antigravity and the native implementation\",\"forensic\":true}}",
        ruta.display(),
        sha,
        bytes.len(),
        sha,
        megadaemon_core::google_auth::now_secs()
    );
    let manifiesto = PathBuf::from("artifacts").join("MANIFEST.ndjson");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&manifiesto)
    {
        let _ = writeln!(f, "{linea}");
    }

    // THE UPLOAD TO GOOGLE DRIVE (the credential of the owner).
    let sd = state_dir.unwrap_or_else(|| megadaemon_core::state_dir::state_dir());
    match megadaemon_core::drive_native::ensure_folder("MegaDaemon", "", Some(&sd)) {
        Ok(raiz) => match megadaemon_core::drive_native::ensure_folder("re", &raiz, Some(&sd)) {
            Ok(carpeta) => {
                match megadaemon_core::drive_native::upload_path(
                    &ruta,
                    "paridad-antigravity.md",
                    &carpeta,
                    Some(&sd),
                ) {
                    Ok(up) => println!("::notice::the parity report was uploaded to Drive: {up:?}"),
                    Err(e) => {
                        eprintln!("md-agy-parity: the upload failed: {e}");
                        std::process::exit(1);
                    }
                }
            }
            Err(e) => {
                eprintln!("md-agy-parity: the folder could not be created: {e}");
                std::process::exit(1);
            }
        },
        Err(e) => {
            eprintln!("md-agy-parity: Drive is not available: {e}");
            std::process::exit(1);
        }
    }
}
