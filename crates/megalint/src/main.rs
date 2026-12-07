//! md-megalint: lints every workflow of the repository.

use megadaemon_megalint::{lintar, tiene_errores};
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ficheros: Vec<String> = if args.is_empty() {
        std::fs::read_dir(".github/workflows")
            .map(|d| {
                d.flatten()
                    .map(|e| e.path().to_string_lossy().to_string())
                    .filter(|p| p.ends_with(".yml") || p.ends_with(".yaml"))
                    .collect()
            })
            .unwrap_or_default()
    } else {
        args
    };
    if ficheros.is_empty() {
        eprintln!("no workflow to lint");
        std::process::exit(2);
    }
    let mut total = 0usize;
    let mut errores = 0usize;
    for f in &ficheros {
        let Ok(texto) = std::fs::read_to_string(Path::new(f)) else {
            eprintln!("{f}: cannot be read");
            continue;
        };
        let hallazgos = lintar(f, &texto);
        for h in &hallazgos {
            total += 1;
            if h.severidad == "error" {
                errores += 1;
            }
            println!("{}:{}: [{}] {} ({})", h.fichero, h.linea, h.severidad, h.mensaje, h.regla);
        }
    }
    println!("megalint: {total} finding(s), {errores} error(s) in {} file(s)", ficheros.len());
    if tiene_errores(&[]) || errores > 0 {
        std::process::exit(1);
    }
}
