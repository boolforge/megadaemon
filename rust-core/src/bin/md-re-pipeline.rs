//! md-re-pipeline -- the pipeline of reverse engineering of Android artifacts.
//!
//! USE: md-re-pipeline <artifact> [--buscar TERM] [--markdown] [--publicar [--state-dir D]]
//!
//! It detects what the artifact is (DEX, APK, JAR, OAT, VDEX, ART, ELF, ZIP),
//! runs the stages that make sense for that type and prints the report.
//! With --buscar it also decompiles the classes whose name matches.

use megadaemon_core::re_pipeline;
use std::path::PathBuf;

/// The usage of the binary (one language in the whole daemon: English).
const USO: &str =
    "usage: md-re-pipeline <artifact> [--buscar TERM] [--markdown] [--publicar [--state-dir DIR]]";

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
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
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
