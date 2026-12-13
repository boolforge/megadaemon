// ! The whole quality check: the steps, the verdict and the exit code.
//!
// ! THE ORDER OF THE JOB
//! --------------------
//! The steps run in the order of the `quality` job of the CI, and the run
// ! STOPS at the first blocking failure (the shell stopped too, because
//! every step was a step of the job).  `--no-fail-fast` runs all of them
// ! and reports all the failures: it costs the minutes of the runner, so it
// ! is the option for a local run and for a diagnosis.

use crate::gates;
use crate::known_red;
use crate::runner;
use crate::steps;
use crate::suite;
use crate::verdict::{Estado, Resultado, Veredicto};
use crate::Opciones;
use std::path::Path;
use std::process::ExitCode;

// / The result of a step, with what the suite found.
struct Salida {
    estado: Estado,
    codigo: i32,
    detalle: String,
    conocidos: Vec<String>,
    inesperados: Vec<String>,
    sin_binario: bool,
}

impl Salida {
    fn nuevo(estado: Estado, codigo: i32) -> Self {
        Salida {
            estado,
            codigo,
            detalle: String::new(),
            conocidos: Vec::new(),
            inesperados: Vec::new(),
            sin_binario: false,
        }
    }
}

// / The whole quality check: runs the steps and prints the verdict.
pub fn comando_todo(raiz: &Path, opciones: &Opciones) -> ExitCode {
    let veredicto = ejecutar(raiz, opciones);
    println!();
    print!("{}", veredicto.informe());
    ExitCode::from(veredicto.codigo())
}

/// Only the suite of `rust-core` (what `tools/ci-suite.sh` runs).
pub fn comando_suite(raiz: &Path, opciones: &Opciones) -> ExitCode {
    let cargo_dir = match &opciones.cargo_dir {
        Some(d) if d.is_absolute() => d.clone(),
        Some(d) => raiz.join(d),
        None => raiz.join("rust-core"),
    };
    if !cargo_dir.is_dir() {
        println!(
            "::error::the cargo directory does not exist: {}",
            cargo_dir.display()
        );
        return ExitCode::from(2);
    }
    let opciones_suite = suite::Opciones {
        release: opciones.release,
        ruta_conocidos: known_red::ruta_de_entorno(raiz),
    };
    let resultado = suite::ejecutar(&cargo_dir, &opciones_suite);
    ExitCode::from(if resultado.codigo == 0 { 0u8 } else { 1u8 })
}

// / Prints the steps and their commands (without running anything).
pub fn comando_pasos(raiz: &Path) -> ExitCode {
    println!("the steps of the quality check (the blocking ones fail the job):");
    for paso in steps::pasos(raiz) {
        println!();
        println!("  {:<18} {}", paso.id, paso.comando());
        println!("  {:<18} {}", "", paso.titulo);
        println!(
            "  {:<18} {}",
            "",
            if paso.bloquea {
                "it blocks the job"
            } else {
                "it does NOT block the job"
            }
        );
    }
    println!();
    ExitCode::SUCCESS
}

// / Runs the steps of the quality check.
pub fn ejecutar(raiz: &Path, opciones: &Opciones) -> Veredicto {
    let mut veredicto = Veredicto::default();
    for paso in steps::pasos(raiz) {
        if opciones.comando == crate::Comando::SinSuite
            && matches!(paso.accion, steps::Accion::Suite { .. })
        {
            println!("::notice::the suite is skipped here: it runs in the job quality-suite");
            continue;
        }
        let salida = ejecutar_paso(raiz, &paso, opciones);
        veredicto.conocidos.extend(salida.conocidos.clone());
        veredicto.inesperados.extend(salida.inesperados.clone());
        veredicto.sin_binario = veredicto.sin_binario || salida.sin_binario;
        veredicto.pasos.push(Resultado {
            id: paso.id.clone(),
            titulo: paso.titulo.clone(),
            estado: salida.estado,
            codigo: salida.codigo,
            detalle: salida.detalle,
        });
        if salida.estado == Estado::Falla && opciones.fail_fast {
            break;
        }
    }
    veredicto
}

// / Runs one step.
fn ejecutar_paso(raiz: &Path, paso: &steps::Paso, opciones: &Opciones) -> Salida {
    match &paso.accion {
        steps::Accion::Cargo { dir, args, limpio } => {
            println!("::group::{}", paso.titulo);
            let r = runner::ejecutar("cargo", args, dir, *limpio);
            print!("{}", r.salida);
            println!("::endgroup::");
            if r.ok() {
                return Salida::nuevo(Estado::Pasa, 0);
            }
            if paso.bloquea {
                let mut s = Salida::nuevo(Estado::Falla, r.codigo);
                s.detalle = format!("cargo exited with {}", r.codigo);
                return s;
            }
            println!(
                "::warning::{} failed (it does not block)",
                paso.comando()
                    .split("  (in")
                    .next()
                    .unwrap_or("the command")
            );
            let mut s = Salida::nuevo(Estado::Avisa, r.codigo);
            s.detalle = format!("cargo exited with {}", r.codigo);
            s
        }
        steps::Accion::Suite { dir } => {
            let opciones_suite = suite::Opciones {
                release: opciones.release,
                ruta_conocidos: known_red::ruta_de_entorno(raiz),
            };
            let r = suite::ejecutar(dir, &opciones_suite);
            let mut s = if r.codigo == 0 {
                Salida::nuevo(Estado::Pasa, 0)
            } else {
                Salida::nuevo(Estado::Falla, r.codigo)
            };
            let inesperados = r.inesperados.clone();
            s.conocidos = r.conocidos;
            s.inesperados = r.inesperados;
            s.sin_binario = r.sin_binario;
            if !inesperados.is_empty() {
                s.detalle = format!("unexpected red: {}", inesperados.join(" "));
            } else if r.sin_binario {
                s.detalle = "the failing binary could not be identified".to_string();
            }
            s
        }
        steps::Accion::Gate { nombre, args } => {
            println!("::group::{}", paso.titulo);
            let bin = gates::buscar(raiz);
            let salida = match bin {
                Some(ruta) => {
                    let programa = ruta.to_string_lossy().to_string();
                    // The subcommand is the FIRST argument of the gates.
                    let mut argumentos: Vec<String> = vec![nombre.clone()];
                    argumentos.extend(args.iter().cloned());
                    let r = runner::ejecutar(&programa, &argumentos, raiz, false);
                    print!("{}", r.salida);
                    if r.ok() {
                        Salida::nuevo(Estado::Pasa, 0)
                    } else {
                        let mut s = Salida::nuevo(Estado::Falla, r.codigo);
                        s.detalle = format!("the gate {} exited with {}", nombre, r.codigo);
                        s
                    }
                }
                None => {
                    println!("::error::the gates binary (md-gates) was not found.");
                    println!(
                        "::error::build it with: {}",
                        gates::comando_de_construccion(raiz)
                    );
                    let mut s = Salida::nuevo(Estado::Falla, 127);
                    s.detalle = "md-gates was not found".to_string();
                    s
                }
            };
            println!("::endgroup::");
            salida
        }
    }
}
