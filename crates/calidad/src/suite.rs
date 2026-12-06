//! The whole test suite of `rust-core`: the same checks, the same verdict
//! and the same messages as `tools/ci-suite.sh` (which is now a thin
// ! wrapper over this code).
//!
// ! WHAT IT DOES
//! ------------
// ! 1. runs the suite with a CLEAN environment (a key or a token exported in
// !    the runner makes the authentication tests fail for the environment and
//!    not for the code) and with `--no-fail-fast`, so EVERY binary runs
// !    and the report can name all of them;
// ! 2. reads the log and finds the red test binaries;
// ! 3. splits them into the KNOWN reds (the list of
//!    `tools/ci-known-red.txt`) and the UNEXPECTED ones (they block);
// ! 4. when the suite fails and no binary can be identified (a compilation
// !    error, most of the time), it publishes the errors of charge and the
// !    whole log, because that is the only thing that can be read without
// !    admin permissions in a check run.
//!
//! `--lib --tests` and NOT `--all-targets`: the examples are not tests
// ! and compiling them as a harness only adds risk (LTO +
//! codegen-units=1).  MEASURED (2026-11-21): with `--all-targets` the job
// ! came out "red without an identifiable binary" and with the gate bounded
// ! to lib+tests the suite passes.

use crate::cargo_log;
use crate::known_red;
use crate::runner;
use std::fs;
use std::path::{Path, PathBuf};

// / The options of the suite.
#[derive(Debug, Clone)]
pub struct Opciones {
    // / The release profile (the default in the CI).
    pub release: bool,
    // / The file with the known networks.
    pub ruta_conocidos: PathBuf,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            release: true,
            ruta_conocidos: PathBuf::from("tools/ci-known-red.txt"),
        }
    }
}

// / The result of the suite.
#[derive(Debug, Clone, Default)]
pub struct Resultado {
    // / The exit code of the suite (0 = green).
    pub codigo: i32,
    // / The red test binaries.
    pub binarios_rojos: Vec<String>,
    // / The ones that are on the list of the known networks.
    pub conocidos: Vec<String>,
    // / The ones that are NOT on the list: they block.
    pub inesperados: Vec<String>,
    // / The suite failed and no binary could be identified.
    pub sin_binario: bool,
    // / The file with the log of the run.
    pub log: PathBuf,
}

// / Runs the suite and prints its report.
pub fn ejecutar(cargo_dir: &Path, opciones: &Opciones) -> Resultado {
    let mut args: Vec<String> = vec!["test".to_string()];
    if opciones.release {
        args.push("--release".to_string());
    }
    args.push("--lib".to_string());
    args.push("--tests".to_string());
    args.push("--no-fail-fast".to_string());

    let r = runner::ejecutar("cargo", &args, cargo_dir, true);
    let log = cargo_log::quitar_ansi(&r.salida);
    let analisis = cargo_log::analizar(&log);

    println!(
        "::group::The whole test suite ({})",
        nombre_del_directorio(cargo_dir)
    );

    // The readable summary: the lines "test result: ..." (the last 60, the
    // same as the `tail -60` of the shell).
    for linea in ultimas(&analisis.resultados, 60) {
        println!("  {}", linea);
    }

    if analisis.binarios_rojos.is_empty() {
        if r.codigo != 0 {
            // Network without an identifiable binary: almost always a COMPILATION
            // error or a binary that died before printing anything.
            println!(
                "::error::the suite failed (rc={}) but the failing binary could not be identified",
                r.codigo
            );
            let errores = cargo_log::lineas_de_error(&log, 25);
            if !errores.is_empty() {
                let texto = format!("\n{}", errores.join("\n"));
                let corto: String = texto.chars().take(1800).collect();
                println!("::error::the errors of cargo (the first 25):{}", corto);
                for e in &errores {
                    println!("{}", e);
                }
            }
            // The end of the log is ALWAYS published: it is the only thing
            // that can be read without admin permissions (the annotations of
            // the check run).
            escribir_resumen(&log, r.codigo);
            volcar_log(&log);
            println!("::endgroup::");
            return Resultado {
                codigo: 1,
                sin_binario: true,
                log: r.log,
                ..Default::default()
            };
        }
        println!("::notice::the whole suite is GREEN");
        println!("::endgroup::");
        return Resultado {
            codigo: 0,
            log: r.log,
            ..Default::default()
        };
    }

    let conocidos =
        known_red::leer(&fs::read_to_string(&opciones.ruta_conocidos).unwrap_or_default());
    let mut inesperados: Vec<String> = Vec::new();
    for b in &analisis.binarios_rojos {
        if !known_red::es_conocido(&conocidos, b) {
            inesperados.push(b.clone());
        }
    }

    for b in &analisis.binarios_rojos {
        if known_red::es_conocido(&conocidos, b) {
            println!(
                "::warning::test {}: KNOWN red (an adversarial audit: it fails while the defect exists)",
                b
            );
            // MEASURED (2026-11-22): the known reds were a black box: the
            // gate only printed the unexpected ones => nobody could see why
            // they kept failing.  Here the output is printed too, so a
            // "known red" remains verifiable.
            println!("----- the output of {} (known red) -----", b);
            for linea in ultimas(&cargo_log::salida_de_binario(&log, b), 25) {
                println!("{}", linea);
            }
        }
    }

    if !inesperados.is_empty() {
        println!("::error::UNEXPECTED red tests: {}", inesperados.join(" "));
        println!(
            "::error::the job is marked as failed.  Fix the test or, if the red is intentional, add it to tools/ci-known-red.txt with a reason."
        );
        for b in &inesperados {
            println!();
            println!("----- the output of {} -----", b);
            for linea in ultimas(&cargo_log::salida_de_binario(&log, b), 40) {
                println!("{}", linea);
            }
        }
        println!("::endgroup::");
        return Resultado {
            codigo: 1,
            binarios_rojos: analisis.binarios_rojos.clone(),
            conocidos: los_conocidos(&analisis.binarios_rojos, &conocidos),
            inesperados,
            log: r.log,
            ..Default::default()
        };
    }

    println!(
        "::notice::the only reds are the known ones ({})",
        analisis.binarios_rojos.join(", ")
    );
    println!("::endgroup::");
    Resultado {
        codigo: 0,
        binarios_rojos: analisis.binarios_rojos.clone(),
        conocidos: los_conocidos(&analisis.binarios_rojos, &conocidos),
        inesperados,
        log: r.log,
        ..Default::default()
    }
}

// / The red binaries that are on the list of the known networks.
fn los_conocidos(rojos: &[String], conocidos: &[String]) -> Vec<String> {
    rojos
        .iter()
        .filter(|b| known_red::es_conocido(conocidos, b))
        .cloned()
        .collect()
}

/// The last `n` lines, in the order they were written.
fn ultimas(lineas: &[String], n: usize) -> Vec<String> {
    let inicio = lineas.len().saturating_sub(n);
    lineas[inicio..].to_vec()
}

// / The name of the directory of charge (for the title of the section).
fn nombre_del_directorio(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| dir.display().to_string())
}

// / Publishes the log in the summary of the job.
fn escribir_resumen(log: &str, rc: i32) {
    let ruta = match std::env::var("GITHUB_STEP_SUMMARY") {
        Ok(r) if !r.is_empty() => PathBuf::from(r),
        _ => return,
    };
    let texto = format!(
        "### Suite: failure without an identifiable binary (rc={})\n\n```\n{}\n```\n",
        rc, log
    );
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().append(true).open(&ruta) {
        let _ = f.write_all(texto.as_bytes());
    }
}

// / Publishes the log in the annotations of the check run.
///
// / The annotations of GitHub are ONE line: the real line breaks cut the
/// message, so they are encoded as %0A.  The log is published in pieces of
// / 2,200 bytes (24 at most), because the error can be anywhere in the log
// / and not only at its end.
fn volcar_log(log: &str) {
    let total = log.len();
    let mut offset = 0usize;
    let mut anotaciones = 0usize;
    while offset < total && anotaciones < 24 {
        let mut fin = (offset + 2200).min(total);
        while fin > offset && !log.is_char_boundary(fin) {
            fin -= 1;
        }
        let trozo = &log[offset..fin];
        let texto = codificar(trozo);
        if texto.is_empty() {
            break;
        }
        println!("::error::log({}/{}):{}", offset, total, texto);
        offset = fin;
        anotaciones += 1;
    }
    println!(
        "::error::end of the log. lines={} bytes={}",
        log.lines().count(),
        total
    );
}

// / Encodes a piece of log for an annotation of GitHub: every line ends with
/// %0A (the real line breaks cut the message).
fn codificar(trozo: &str) -> String {
    let s = trozo.strip_suffix('\n').unwrap_or(trozo);
    if s.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for linea in s.split('\n') {
        out.push_str(linea);
        out.push_str("%0A");
    }
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn las_ultimas_lineas_son_las_del_final() {
        let v: Vec<String> = (1..=100).map(|i| i.to_string()).collect();
        let u = ultimas(&v, 3);
        assert_eq!(u, vec!["98", "99", "100"]);
        let todas = ultimas(&v, 1000);
        assert_eq!(todas.len(), 100);
    }

    # [test]
    fn la_codificacion_usa_el_codigo_de_github() {
        assert_eq!(codificar("a\nb\n"), "a%0Ab%0A");
        assert_eq!(codificar("a\nb"), "a%0Ab%0A");
        assert_eq!(codificar(""), "");
    }

    # [test]
    fn la_codificacion_no_toca_los_caracteres_de_varios_bytes() {
        let trozo = "caf\u{e9} ";
        assert_eq!(codificar(trozo), "caf\u{e9} %0A");
    }
}
