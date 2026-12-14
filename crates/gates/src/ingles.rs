//! American English coverage gate across every part of the repository
//! (code, documentation, configuration, web, logs, and workflows).
//!
//! Uses git-tracked, ignore-aware discovery via [`crate::walk`] so local
//! untracked files, build directories (`target/`, `target-test/`), and
//! third-party corpora (`artifacts/`, `vendor/`) never pollute measurements or
//! stall scanning.

use crate::lang;
use crate::walk::{self, WalkOptions};
use std::fs;
use std::path::Path;

/// One measured part of the repository.
pub struct Parte {
    /// Part name (`code`, `documentation`, `configuration`, `web`, `logs`, `workflows`).
    pub nombre: &'static str,
    /// Total lines scanned.
    pub lineas: usize,
    /// Lines detected as non-English.
    pub no_ingles: usize,
    /// Files scanned.
    pub ficheros: usize,
}

/// Maps a file path to its measured part (`None` when not a text asset we track).
fn parte_de(ruta: &Path) -> Option<&'static str> {
    let nombre = ruta
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let ruta_txt = ruta.to_string_lossy().replace('\\', "/");
    if ruta_txt.contains("/.git/") || ruta_txt.contains("/target/") {
        return None;
    }
    if ruta_txt.contains(".github/workflows") {
        return Some("workflows");
    }
    let ext = ruta
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_default();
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

/// Returns `true` if a line is classified as non-English (Spanish).
fn no_ingles(linea: &str) -> bool {
    let t = linea.trim();
    if t.len() < 3 {
        return false;
    }
    matches!(lang::detectar(t), lang::Idioma::Es)
}

/// Parts in canonical display order.
pub const PARTES: [&str; 6] = [
    "code",
    "documentation",
    "configuration",
    "web",
    "logs",
    "workflows",
];

/// Measures every part of the repository under `raiz`.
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

    let opts = WalkOptions {
        extensions: &[
            "rs", "py", "sh", "c", "h", "js", "ts", "md", "txt", "rst", "toml", "yml", "yaml",
            "json", "ini", "cfg", "conf", "html", "css", "log", "ndjson", "tsv",
        ],
        excluded_dirs: walk::DEFAULT_EXCLUDED_DIRS,
        excluded_prefixes: &["docs/corpus/"],
        include_hidden_workflows: true,
        include_gitignore_file: true,
        respect_git: true,
    };

    for ruta in walk::discover_files(raiz, &opts) {
        let Ok(m) = fs::metadata(&ruta) else {
            continue;
        };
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
    partes
}

/// Loads per-part ceilings from `tools/ingles-techo.txt` when present.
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

/// CLI entrypoint: `md-gates ingles [--json]`.
pub fn cmd(args: &[String], raiz: &Path) -> std::process::ExitCode {
    let json = args.iter().any(|a| a == "--json");
    let partes = analizar(raiz);
    if json {
        let total_files: usize = partes.iter().map(|p| p.ficheros).sum();
        let total_lines: usize = partes.iter().map(|p| p.lineas).sum();
        let total_non_en: usize = partes.iter().map(|p| p.no_ingles).sum();
        print!("{{\"parts\":[");
        for (i, p) in partes.iter().enumerate() {
            if i > 0 {
                print!(",");
            }
            print!(
                "{{\"part\":\"{}\",\"files\":{},\"lines\":{},\"not_english\":{}}}",
                p.nombre, p.ficheros, p.lineas, p.no_ingles
            );
        }
        println!(
            "],\"total_files\":{},\"total_lines\":{},\"total_not_english\":{}}}",
            total_files, total_lines, total_non_en
        );
    } else {
        print!("{}", tabla(&partes));
    }
    let techos = techos(raiz);
    let mut roto = false;
    for p in &partes {
        if let Some((_, techo)) = techos.iter().find(|(n, _)| n == p.nombre) {
            if p.no_ingles > *techo {
                println!(
                    "::error::ingles: {} tiene {} y su techo es {}",
                    p.nombre, p.no_ingles, techo
                );
                roto = true;
            } else if p.no_ingles < *techo {
                println!(
                    "::warning::ingles: {} tiene {} de {} -> baja el techo en tools/ingles-techo.txt",
                    p.nombre, p.no_ingles, techo
                );
            }
        }
    }
    if !json {
        let total: usize = partes.iter().map(|p| p.no_ingles).sum();
        println!(
            "ingles: {} lineas fuera del ingles (el suelo: las cortas no se cuentan)",
            total
        );
    }
    if roto {
        return std::process::ExitCode::from(1);
    }
    std::process::ExitCode::SUCCESS
}

/// Formats the coverage table.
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
        "TOTAL",
        partes.iter().map(|p| p.ficheros).sum::<usize>(),
        tl,
        tn,
        pct
    ));
    s
}
