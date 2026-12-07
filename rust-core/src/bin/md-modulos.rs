//! md-modulos: the resurrected modules from the command line.
//!
//! MEASURED (2026-12-06): 73 modules of the daemon were declared and never
//! used. They are now alive in `megadaemon_core::modulos_vivos` and this
//! binary is the door for the shell (the agent has the same door through the
//! MCP tool `modulos_vivos`).
//!
//! USAGE
//! -----
//!     md-modulos catalogo
//!     md-modulos <modulo> <operacion> [json]
//!
//! The `json` argument is the object of the arguments of the operation:
//!     md-modulos json_repair reparar '{"json":"{\"a\":1,}"}'

use megadaemon_core::modulos_vivos;
use serde_json::{json, Value};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
        return ExitCode::from(2);
    }
    if args[0] == "catalogo" {
        let texto = serde_json::to_string_pretty(&modulos_vivos::catalogo()).unwrap_or_default();
        println!("{}", texto);
        return ExitCode::SUCCESS;
    }
    if args.len() < 2 {
        usage();
        return ExitCode::from(2);
    }
    let modulo = args[0].clone();
    let operacion = args[1].clone();
    let argumentos: Value = if args.len() > 2 {
        match serde_json::from_str(&args[2]) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("md-modulos: the arguments are not JSON: {}", e);
                return ExitCode::from(2);
            }
        }
    } else {
        json!({})
    };
    match modulos_vivos::despachar(&modulo, &operacion, &argumentos) {
        Some(r) => {
            let ok = r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            let texto = serde_json::to_string_pretty(&r).unwrap_or_default();
            println!("{}", texto);
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        None => {
            eprintln!("md-modulos: there is no module called '{}'", modulo);
            eprintln!("  ask for 'catalogo' to see the {} modules", modulos_vivos::CATALOGO.len());
            ExitCode::from(2)
        }
    }
}

fn usage() {
    eprintln!("md-modulos catalogo");
    eprintln!("md-modulos <modulo> <operacion> [json]");
    eprintln!(
        "  the modules that write need the knob modulos_vivos.permitir_escrituras=true"
    );
}
