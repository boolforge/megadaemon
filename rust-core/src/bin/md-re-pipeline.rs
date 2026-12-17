//! md-re-pipeline -- the pipeline of reverse engineering of Android artifacts.
//!
//! USE: md-re-pipeline <artifact> | --drive <file-id> [--buscar TERM] [--markdown]
//!               [--publicar [--state-dir D]]
//!
//! It detects what the artifact is (DEX, APK, JAR, OAT, VDEX, ART, ELF, ZIP),
//! runs the stages that make sense for that type and prints the report.
//! With --buscar it also decompiles the classes whose name matches.
//!
//! With --drive it takes the artifact from Google Drive (the installed app of
//! the phone lives there): the download is native and it uses the credential
//! of the owner (the one of the state directory).

use megadaemon_core::re_pipeline;
use std::path::PathBuf;

/// The usage of the binary (one language in the whole daemon: English).
const USO: &str =
    "usage: md-re-pipeline <artifact> | --drive <file-id> [--buscar TERM] [--markdown] [--publicar [--state-dir DIR]]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USO}");
        return;
    }
    let mut ruta: Option<PathBuf> = None;
    let mut buscar: Option<String> = None;
    let mut md = false;
    let mut publicar = false;
    let mut state_dir: Option<String> = None;
    let mut drive_id: Option<String> = None;
    let mut drive_name: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--drive" => {
                i += 1;
                drive_id = args.get(i).cloned();
            }
            "--drive-name" => {
                i += 1;
                drive_name = args.get(i).cloned();
            }
            "--buscar" => {
                i += 1;
                buscar = args.get(i).cloned();
            }
            "--markdown" => md = true,
            "--publicar" => publicar = true,
            "--state-dir" => {
                i += 1;
                state_dir = args.get(i).cloned();
            }
            otro => ruta = Some(PathBuf::from(otro)),
        }
        i += 1;
    }
    // The artifact can come from Google Drive (the installed app of the
    // phone): the download is native and it uses the credential of the state
    // directory.
    if let Some(pattern) = drive_name {
        let sd = state_dir
            .clone()
            .unwrap_or_else(|| megadaemon_core::state_dir::state_dir());
        let found =
            megadaemon_core::drive_native::buscar_por_nombre(&pattern, Some(&sd))
                .unwrap_or_else(|e| {
                    eprintln!("md-re-pipeline: the search of {pattern} in Drive failed: {e}");
                    std::process::exit(1);
                });
        // The NEWEST one: the backups of the phone rotate every day.
        match found.iter().max_by(|a, b| a.3.cmp(&b.3)) {
            Some((id, name, size, created)) => {
                eprintln!(
                    "md-re-pipeline: the artifact of Drive is {name} ({size} bytes, {created}): {id}"
                );
                drive_id = Some(id.clone());
            }
            None => {
                eprintln!("md-re-pipeline: Drive has no file named {pattern}");
                std::process::exit(1);
            }
        }
    }
    if let Some(id) = drive_id {
        let sd = state_dir
            .clone()
            .unwrap_or_else(|| megadaemon_core::state_dir::state_dir());
        let dest = std::env::temp_dir().join(format!("md-re-pipeline-{id}"));
        match megadaemon_core::drive_native::download_file(&id, &dest, Some(&sd)) {
            Ok(bytes) => {
                eprintln!("md-re-pipeline: the artifact of Drive {id} is here ({bytes} bytes)");
                ruta = Some(dest);
            }
            Err(e) => {
                eprintln!("md-re-pipeline: the download of {id} failed: {e}");
                std::process::exit(1);
            }
        }
    }
    let Some(ruta) = ruta else {
        eprintln!("{USO}");
        std::process::exit(2);
    };
    match re_pipeline::ejecutar(&ruta, buscar.as_deref()) {
        Ok(informe) => {
            if md {
                println!("{}", informe.markdown());
            } else {
                println!("{{\"ruta\":\"{}\",\"tipo\":\"{}\",\"bytes\":{},\"sha256\":\"{}\",\"hallazgos\":{}}}",
                    informe.ruta.replace('"', "'"),
                    informe.tipo,
                    informe.bytes,
                    informe.sha256,
                    informe.hallazgos.len());
                for h in &informe.hallazgos {
                    println!("  [{}] {} :: {}", h.etapa, h.que, h.detalle);
                }
                if publicar {
                    match re_pipeline::publicar(&informe, state_dir.as_deref()) {
                        Ok(msg) => println!("::notice::{msg}"),
                        Err(e) => {
                            eprintln!("md-re-pipeline: {e}");
                            std::process::exit(1);
                        }
                    }
                }
            }
        }
        Err(e) => {
            eprintln!("md-re-pipeline: {e}");
            std::process::exit(1);
        }
    }
}
