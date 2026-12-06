// ! md-diagconn4agent -- THE COLONEL by MegaDaemon.
//!
// ! WHAT IT DOES
//! -------------
// ! Four modes (the first one that appears is the one that runs):
//!
//!   `scan`      READ ONLY: the diagnosis (the forensic core) and the
// !                census of the processes of the stack.  It changes NOTHING.
//!   `restaurar` the whole plan: diagnose, STOP (the keeper first), clean,
//!                start one of each role and VERIFY.  Without `--aplicar`
// !                it says what it would do and touches nothing.
//!   `informe`   writes the report for the other agent and nothing else.
//!   `todo`      the three, in this order, and one verdict at the end.
//!
// ! WHAT IT LEAVES
//! --------------
//!   * `diagconn4agent-<YYYYMMDD-HHMMSS>-formateado.txt` in the state dir
// !     (and a copy in the sdcard, to pull it without root): the COMPLETE
// !     LOG, the PARSED CREDENTIALS and the diagnosis.
//!
// ! USE
//! ---
//! ```text
//! md-diagconn4agent scan
// ! md-diagconn4agent restore --apply
// ! md-diagconn4agent report
// ! md-diagconn4agent all --apply
//! ```
//!
// ! EXIT CODES
//! -----------------
// !   0 = everything OK · 1 = there are warnings · 2 = there are critical findings · 3 = use.

use mddoctor_forense::config::Config;
use mddoctor_forense::hallazgo::Informe;
use megadaemon_coronel::informe;
use megadaemon_coronel::plan::{self, Opciones};
use std::path::PathBuf;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut modo = "todo".to_string();
    let mut opciones = Opciones::default();
    let mut prefijo: Option<String> = None;
    let mut servicio: Option<String> = None;
    let mut estado: Option<String> = None;
    let mut salida: Option<PathBuf> = None;
    let mut copia: Option<PathBuf> = None;
    let mut json = false;

    let mut i = 0usize;
    while i < argv.len() {
        match argv[i].as_str() {
            "scan" | "restaurar" | "informe" | "todo" => modo = argv[i].clone(),
            "--aplicar" => opciones.aplicar = true,
            "--json" => json = true,
            "--sin-contenido" => opciones.con_contenido = false,
            "--prefijo" | "--servicio" | "--estado" | "--salida" | "--copia" | "--max-bytes" => {
                i += 1;
                if i >= argv.len() {
                    eprintln!("{} needs a value", argv[i - 1]);
                    std::process::exit(3);
                }
                let v = argv[i].clone();
                match argv[i - 1].as_str() {
                    "--prefijo" => prefijo = Some(v),
                    "--servicio" => servicio = Some(v),
                    "--estado" => estado = Some(v),
                    "--salida" => salida = Some(PathBuf::from(v)),
                    "--copia" => copia = Some(PathBuf::from(v)),
                    "--max-bytes" => {
                        opciones.max_bytes = v.parse::<u64>().unwrap_or(opciones.max_bytes)
                    }
                    _ => {}
                }
            }
            "-h" | "--help" => {
                println!("{}", AYUDA);
                return;
            }
            otro => {
                eprintln!("unknown argument: {}", otro);
                eprintln!("{}", AYUDA);
                std::process::exit(3);
            }
        }
        i += 1;
    }
    opciones.salida = salida.clone();

    // MEASURED (2026-12-06): giving ONLY one of the three paths (for
    // example --state) must not be ignored: the ones that were not given
    // come from the environment.  Before, with a single path, the WHOLE
    // environment was used and the report came out empty (0 files) without
    // saying anything.
    let base = Config::del_entorno();
    let cfg = Config::nueva(
        prefijo.as_deref().unwrap_or(&base.prefijo),
        servicio.as_deref().unwrap_or(&base.service_d),
        estado.as_deref().unwrap_or(&base.state_dir),
    );
    let raiz = PathBuf::from(&cfg.state_dir);

    let mut extras: Vec<(String, String)> = Vec::new();
    let mut informe_diag: Informe = Informe::nuevo();
    let mut rc = 0i32;

    if modo == "scan" || modo == "todo" || modo == "restaurar" {
        let censo = plan::texto_censo("/proc");
        extras.push(("CENSO DE LOS PROCESOS DEL STACK".to_string(), censo));
        if modo == "scan" {
            informe_diag = plan::diagnosticar(&cfg, opciones.espera_ms);
            let veredicto = plan::peor(&informe_diag);
            if json {
                println!(
                    "{}",
                    informe_diag.json("md-diagconn4agent", "1", &cfg.prefijo, 0)
                );
            } else {
                print!("{}", informe_diag.tabla());
            }
            std::process::exit(veredicto.codigo());
        }
    }

    if modo == "restaurar" || modo == "todo" {
        let resultado = plan::restaurar(&cfg, &opciones);
        extras.push(("DIAGNOSTICO Y FASES".to_string(), resultado.informe_texto()));
        informe_diag = resultado.informe;
        if !resultado.ok {
            rc = 2;
        } else {
            rc = plan::peor(&informe_diag).codigo();
        }
    }

    if modo == "informe" || modo == "todo" {
        let extras_ref: Vec<(String, String)> = extras.clone();
        match informe::escribir(&raiz, salida.as_deref(), copia.as_deref(), &extras_ref, &opciones) {
            Ok((ruta, ficheros, credenciales)) => {
                println!(
                    "{} · {} file(s) · {} credential(s)",
                    ruta.display(),
                    ficheros,
                    credenciales
                );
            }
            Err(e) => {
                eprintln!("the report could not be written: {}", e);
                rc = 2;
            }
        }
    }

    if !json && modo != "scan" {
        for (titulo, cuerpo) in &extras {
            println!("--- {} ---", titulo);
            println!("{}", cuerpo);
        }
    }
    std::process::exit(rc);
}

// / The help.
const AYUDA: &str = "md-diagconn4agent -- el coronel: diagnostico, restauracion e informe

    md-diagconn4agent scan           # solo lectura: diagnostico y censo
    md-diagconn4agent restaurar      # el plan completo (--aplicar lo cambia)
    md-diagconn4agent informe        # solo el informe para el agente
    md-diagconn4agent todo           # los tres (por defecto)

    --aplicar            aplicar las reparaciones (sin esto solo informa)
    --prefijo DIR        el prefijo de la instalacion
    --servicio DIR       el directorio de service.d
    --estado DIR         el directorio de estado
    --salida FILE        donde se escribe el informe
    --copia FILE         la copia para el sdcard
    --max-bytes N        el tope del contenido de UN fichero
    --sin-contenido      el informe sin el log completo
    --json               el diagnostico en JSON
";
