//! The gate of English: how much of the project is NOT in American English,
//! measured BY PART (code, documentation, configuration, web, logs,
//! workflows) so that both MegaDaemon and the CI can see the distance to the
//! goal of 100% American English.
//!
//! WHY (the boss, 2026-12-07): the language ratchet only counted the
//! COMMENTS of .rs/.py/.sh.  The rest (documentation, configuration, the web
//! UI, the logs) was invisible, so nobody could say how far the repository is
//! from being 100% American English.

use crate::lang;
use std::fs;
use std::path::{Path, PathBuf};

/// One part of the project and its numbers.
pub struct Parte {
    /// The name of the part.
    pub nombre: &'static str,
    /// The lines that were read.
    pub lineas: usize,
    /// The lines that are NOT in English.
    pub no_ingles: usize,
    /// The files that were read.
    pub ficheros: usize,
}

/// The part a file belongs to (None when it is not text we measure).
fn parte_de(ruta: &Path) -> Option<&'static str> {
    let nombre = ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let ruta_txt = ruta.to_string_lossy().to_string();
    if ruta_txt.contains("/.git/") || ruta_txt.contains("/target/") {
        return None;
    }
    if ruta_txt.contains(".github/workflows") {
        return Some("workflows");
    }
    let ext = ruta.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let parte = match ext.as_str() {
        "rs" | "py" | "sh" | "c" | "h" | "js" | "ts" => "code",
        "md" | "txt" | "rst" => "documentation",
        "toml" | "yml" | "yaml" | "json" | "ini" | "cfg" | "conf" => "configuration",
        "html" | "css" => "web",
        "log" | "ndjson" | "tsv" => "logs",
        _ => {
            if nombre.ends_with(".gitignore") {
                "configuration"
            } else {
                return None;
            }
        }
    };
    Some(parte)
}

/// Whether a line is not in English: the detector of the repository says so.
///
/// It UNDERCOUNTS on purpose: a short or technical line that the detector
/// cannot classify is not counted, so the number is a floor, never a ceiling.
fn no_ingles(linea: &str) -> bool {
    let t = linea.trim();
    if t.len() < 3 {
        return false;
    }
    matches!(lang::detectar(t), lang::Idioma::Es)
}

/// The parts, in the order they are printed.
pub const PARTES: [&str; 6] = [
    "code",
    "documentation",
    "configuration",
    "web",
    "logs",
    "workflows",
];

/// Measures every part of the project under `raiz`.
pub fn analizar(raiz: &Path) -> Vec<Parte> {
    let mut partes: Vec<Parte> = PARTES
        .iter()
        .map(|n| Parte {
            nombre: n,
            lineas: 0,
            no_ingles: 0,
            ficheros: 0,
        })
        .collect();
    let mut pila: Vec<PathBuf> = vec![raiz.to_path_buf()];
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for e in entradas.flatten() {
            let ruta = e.path();
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                let nombre = e.file_name().to_string_lossy().to_string();
                if nombre == ".git" || nombre == "target" || nombre == "node_modules" {
                    continue;
                }
                pila.push(ruta);
                continue;
            }
            if m.len() > 4 * 1024 * 1024 {
                continue;
            }
            let Some(nombre_parte) = parte_de(&ruta) else {
                continue;
            };
            let Ok(texto) = fs::read_to_string(&ruta) else {
                continue;
            };
            let Some(parte) = partes.iter_mut().find(|p| p.nombre == nombre_parte) else {
                continue;
            };
            parte.ficheros += 1;
            for l in texto.lines() {
                parte.lineas += 1;
                if no_ingles(l) {
                    parte.no_ingles += 1;
                }
            }
        }
    }
    partes
}

/// The ratchet of every part: the ceilings live in tools/ingles-techo.txt and
/// can only go DOWN.  A part over its ceiling is an error; a part under it
/// asks for the ceiling to be lowered.
fn techos(raiz: &Path) -> Vec<(String, usize)> {
    let ruta = raiz.join("tools/ingles-techo.txt");
    let Ok(texto) = fs::read_to_string(ruta) else {
        return Vec::new();
    };
    texto
        .lines()
        .filter(|l| !l.trim_start().starts_with('#') && l.contains('|'))
        .filter_map(|l| {
            let mut it = l.split('|');
            let nombre = it.next()?.trim().to_string();
            let valor = it.next()?.trim().parse::<usize>().ok()?;
            Some((nombre, valor))
        })
        .collect()
}

/// The subcommand: it prints the table and applies the ratchet.
pub fn cmd(_args: &[String], raiz: &Path) -> std::process::ExitCode {
    let partes = analizar(raiz);
    print!("{}", tabla(&partes));
    let techos = techos(raiz);
    let mut roto = false;
    let mut bajar = false;
    for p in &partes {
        if let Some((_, techo)) = techos.iter().find(|(n, _)| n == p.nombre) {
            if p.no_ingles > *techo {
                println!("::error::ingles: {} tiene {} y su techo es {}", p.nombre, p.no_ingles, techo);
                roto = true;
            } else if p.no_ingles < *techo {
                println!("::warning::ingles: {} tiene {} de {} -> baja el techo en tools/ingles-techo.txt", p.nombre, p.no_ingles, techo);
                bajar = true;
            }
        }
    }
    let total: usize = partes.iter().map(|p| p.no_ingles).sum();
    println!("ingles: {} lineas fuera del ingles (el suelo: las cortas no se cuentan)", total);
    if roto {
        return std::process::ExitCode::from(1);
    }
    let _ = bajar;
    std::process::ExitCode::SUCCESS
}

/// The table of the report.
pub fn tabla(partes: &[Parte]) -> String {
    let mut s = String::new();
    s.push_str("part              files     lines   not-english      %\n");
    let mut tl = 0usize;
    let mut tn = 0usize;
    for p in partes {
        let pct = if p.lineas > 0 {
            (p.no_ingles as f64) * 100.0 / (p.lineas as f64)
        } else {
            0.0
        };
        s.push_str(&format!(
            "{:<16} {:>7} {:>9} {:>12} {:>6.2}%\n",
            p.nombre, p.ficheros, p.lineas, p.no_ingles, pct
        ));
        tl += p.lineas;
        tn += p.no_ingles;
    }
    let pct = if tl > 0 {
        (tn as f64) * 100.0 / (tl as f64)
    } else {
        0.0
    };
    s.push_str(&format!(
        "{:<16} {:>7} {:>9} {:>12} {:>6.2}%\n",
        "TOTAL", partes.iter().map(|p| p.ficheros).sum::<usize>(), tl, tn, pct
    ));
    s
}
