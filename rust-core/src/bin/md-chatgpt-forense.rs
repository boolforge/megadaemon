//! md-chatgpt-forense: the CLI of the forensic archiver of ChatGPT.
//!
//! It archives the conversations of the account with the RAW bytes, the tree
//! of the messages, the alternative branches, the multimodal metadata and the
//! attachments, and it can verify afterwards that nothing changed.
//!
//! Uso:
//!     md-chatgpt-forense archive [--out DIR] [--limit N] [--no-attachments]
//!                                 [--concurrency N] [--no-resume] [--json]
//!     md-chatgpt-forense verify  DIR [--json]
//!     md-chatgpt-forense index   DIR [--json]
//!     md-chatgpt-forense report  DIR [--format md|html|json] [--json]
//!     md-chatgpt-forense status  [DIR] [--json]
//!
//! El archivo vive en el estado de la instancia (forense/chatgpt).  El
//! binario NUNCA escribe en el almacen del sync: el archivo forense es
//! aditivo.
//!
//! Sin movil (en el sandbox) los comandos responden con el estado real
//! ("sin acceso") en vez de inventar datos.

use megadaemon_core::chatgpt_forense as forense;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::ExitCode;

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let mut i = 0;
    while i < args.len() {
        if args[i] == name && i + 1 < args.len() {
            return Some(args[i + 1].clone());
        }
        if let Some(v) = args[i].strip_prefix(&format!("{}=", name)) {
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

fn has(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

fn usage() -> &'static str {
    "uso: md-chatgpt-forense <archive|verify|index|report|status> [DIR] [--out DIR] [--limit N] [--no-attachments] [--concurrency N] [--no-resume] [--format md|html|json] [--json]"
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("{}", usage());
        return ExitCode::from(2);
    }
    let cmd = args[1].clone();
    let json_out = has("--json");

    let valor: Value = match cmd.as_str() {
        "archive" => {
            let mut opts = forense::Opciones::default();
            if let Some(out) = arg("--out").or_else(|| arg("--out-dir")) {
                opts.out = PathBuf::from(out);
            }
            if let Some(limite) = arg("--limit").or_else(|| arg("--limite")) {
                opts.limite = limite.parse().unwrap_or(0);
            }
            if let Some(hilos) = arg("--concurrency").or_else(|| arg("--hilos")) {
                opts.hilos = hilos.parse().unwrap_or(opts.hilos);
            }
            if has("--no-attachments") {
                opts.adjuntos = false;
            }
            if has("--no-resume") {
                opts.reanudar = false;
            }
            forense::archivar_real(&opts)
        }
        "verify" => {
            let Some(dir) = arg("--dir").or_else(|| positional(&args, 2)) else {
                eprintln!("{}", usage());
                return ExitCode::from(2);
            };
            forense::verificar(&PathBuf::from(dir))
        }
        "index" => {
            let Some(dir) = arg("--dir").or_else(|| positional(&args, 2)) else {
                eprintln!("{}", usage());
                return ExitCode::from(2);
            };
            forense::indexar(&PathBuf::from(dir))
        }
        "report" => {
            let Some(dir) = arg("--dir").or_else(|| positional(&args, 2)) else {
                eprintln!("{}", usage());
                return ExitCode::from(2);
            };
            let formato = arg("--format")
                .or_else(|| arg("--formato"))
                .unwrap_or_else(|| "md".into());
            forense::informe(&PathBuf::from(dir), &formato)
        }
        "status" => {
            let dir = arg("--dir")
                .or_else(|| positional(&args, 2))
                .map(PathBuf::from)
                .unwrap_or_else(forense::raiz);
            forense::estado(&dir)
        }
        _ => {
            eprintln!("{}", usage());
            return ExitCode::from(2);
        }
    };

    if json_out {
        println!("{}", serde_json::to_string_pretty(&valor).unwrap_or_default());
    } else {
        print_texto(&valor, &cmd);
    }
    if valor["ok"] == json!(false) {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

/// The first argument that is not a flag nor the name of the command.
fn positional(args: &[String], desde: usize) -> Option<String> {
    let mut i = desde;
    while i < args.len() {
        if !args[i].starts_with('-') {
            return Some(args[i].clone());
        }
        i += 1;
    }
    None
}

fn print_texto(valor: &Value, cmd: &str) {
    match cmd {
        "archive" => {
            println!(
                "archivo: {} ({} conversacion/es, {} nodo/s, {} rama/s, {} adjunto/s)",
                valor["archive"],
                valor["conversations"],
                valor["nodes"],
                valor["branches"],
                valor["attachments"]
            );
            println!(
                "  nuevos={} reutilizados={} bytes={} elapsed={} ms",
                valor["archived"],
                valor["reused"],
                valor["raw_bytes"],
                valor["elapsed_ms"]
            );
            if let Some(errs) = valor["errors"].as_array() {
                for e in errs {
                    println!("  error: {}", e["errors"][0]["error"]);
                }
            }
        }
        "verify" => {
            println!(
                "verificacion: {} conversacion/es, {} correctas, {} incorrectas",
                valor["conversations"],
                valor["verified"],
                valor["bad"].as_array().map(|b| b.len()).unwrap_or(0)
            );
            if let Some(bad) = valor["bad"].as_array() {
                for b in bad {
                    println!(
                        "  {}: {} (esperado {}, obtenido {})",
                        b["id"], b["file"], b["expected"], b["got"]
                    );
                }
                }
        }
        "index" => {
            println!(
                "reindexado: {} conversacion/es, {} nodo/s, {} rama/s",
                valor["conversations"], valor["nodes"], valor["branches"]
            );
        }
        "report" => {
            let texto = valor["text"].as_str().unwrap_or("");
            if texto.is_empty() {
                println!(
                    "archivo: {} conversacion/es, {} nodo/s, {} rama/s, {} adjunto/s",
                    valor["conversations"],
                    valor["nodes"],
                    valor["branches"],
                    valor["attachments"]
                );
            } else {
                print!("{}", texto);
            }
        }
        "status" => {
            println!(
                "estado: {} conversacion/es ({} archivadas, {} con error)",
                valor["conversations"], valor["archived"], valor["errors"]
            );
            println!("  diario: {}", valor["journal"]);
        }
        _ => {
            println!("{}", serde_json::to_string_pretty(valor).unwrap_or_default());
        }
    }
}
