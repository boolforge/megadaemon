//! md-megalint: lints every workflow of the repository.
//!
//! The arguments are FILES or DIRECTORIES: a directory brings its `.yml`
//! and `.yaml` files (see `megadaemon_megalint::rutas`).  With no
//! arguments it lints `.github/workflows/`.
//!
//! Exit code: 0 when there is no error, 1 when there is one, 2 when there
//! is no workflow to lint.  A workflow that CANNOT be read is an error: the
//! gate cannot be fooled with a path that does not exist.

use megadaemon_megalint::{lintar, rutas, tiene_errores, Hallazgo};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let argumentos = if argumentos.is_empty() {
        vec![".github/workflows".to_string()]
    } else {
        argumentos
    };
    let ficheros = rutas(&argumentos);
    if ficheros.is_empty() {
        eprintln!("no workflow to lint");
        return ExitCode::from(2);
    }
    let mut hallazgos: Vec<Hallazgo> = Vec::new();
    let mut ilegibles: Vec<String> = Vec::new();
    for f in &ficheros {
        let Ok(texto) = std::fs::read_to_string(Path::new(f)) else {
            eprintln!("{}: cannot be read", f.display());
            ilegibles.push(f.display().to_string());
            continue;
        };
        hallazgos.extend(lintar(&f.display().to_string(), &texto));
    }
    for h in &hallazgos {
        println!(
            "{}:{}: [{}] {} ({})",
            h.fichero, h.linea, h.severidad, h.mensaje, h.regla
        );
    }
    let errores = hallazgos.iter().filter(|h| h.severidad == "error").count()
        + ilegibles.len();
    println!(
        "megalint: {} finding(s), {} error(s) in {} file(s)",
        hallazgos.len(),
        errores,
        ficheros.len()
    );
    if ilegibles.is_empty() && !tiene_errores(&hallazgos) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
