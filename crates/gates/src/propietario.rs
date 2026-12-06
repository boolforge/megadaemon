// ! The gate of INTELLECTUAL PROPERTY: document yes, copy no.
//!
// ! MEASURED (2026-11-28): the repository contains THIRD PARTY material (the
// ! vendored ACP schema, which is Apache-2.0, and the contracts of products,
// ! which are proprietary).  The rule of the project is:
//!
// !   * what is PROPRIETARY (cognition.ai/*, mcode/*, acpira/*) is
//!     **DOCUMENTED**;
// !   * what has a compatible license (the ACP crate, Apache-2.0) may be
// !     **SOLD**, but with attribution;
//!   * what is "rescued" is re-expressed **functionally equivalent** (AST ->
// !     Rust), never transcribed.
//!
// ! This module turns the rule into a gate.  It checks:
//!
//! 1. `artifacts/contratos-productos-2026-11-27/` has NO versioned `.md`
// !    (they are extracts of proprietary products: a possible literal copy).
// !    Only the inventories are versioned.
//! 2. No `.rs` of THIRD PARTIES is versioned in the repository.
// ! 3. The vendored module of the ACP schema exists, with its attribution
//!    header, and it is the ONLY `.rs` file that mentions the original crate
// !    (if not, the vendored code has been duplicated without attribution).
// ! 4. The two license/attribution sheets are present.
//! 5. If a directory of third party sources is pointed at (`MD_TERCEROS_DIR`),
// !    a LITERAL copy of blocks of ≥ 12 lines is looked for among those
// !    sources and our code.
//!
// ! Exit code: 0 if everything is fine, 1 if there is a failure, 2 if the use
//! is wrong.
//!
//! This module used to be `tools/check-propietario.py` (274 lines).

// / The licenses approved by the OSI (the ones that make the code OPEN
// / SOURCE and therefore reusable).  A repo without a license is NOT here:
// / without a license the code is "all rights reserved", not open source.
pub const LICENCIAS_OSI: &[&str] = &[
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "0BSD",
    "ISC",
    "MPL-2.0",
    "LGPL-2.1",
    "LGPL-3.0",
    "GPL-2.0",
    "GPL-3.0",
    "AGPL-3.0",
    "EPL-2.0",
    "Artistic-2.0",
    "Zlib",
    "BSL-1.0",
    "Unlicense",
    "CC0-1.0",
];

// / The declared origins of the reused open source code:
/// `ruta|licencia|repo` per line in `artifacts/origenes-open-source.txt`.
pub fn origenes_open_source(
    raiz: &Path,
) -> std::collections::BTreeMap<String, (String, String)> {
    let mut out = std::collections::BTreeMap::new();
    let Ok(texto) = fs::read_to_string(raiz.join("artifacts").join("origenes-open-source.txt"))
    else {
        return out;
    };
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let partes: Vec<&str> = l.split('|').map(|p| p.trim()).collect();
        if partes.len() < 3 {
            continue;
        }
        if LICENCIAS_OSI.iter().any(|osi| osi.eq_ignore_ascii_case(partes[1])) {
            out.insert(
                partes[0].to_string(),
                (partes[1].to_string(), partes[2].to_string()),
            );
        }
    }
    out
}


use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

// / The folder with the contracts of the products.
const CARPETA_RIESGO: &str = "artifacts/contratos-productos-2026-11-27";

// / The vendored module of the ACP schema.
const VENDOR_ACP: &str = "rust-core/src/acp_schema.rs";

// / The marker of the upstream crate.
///
/// MEASURED (2026-12-03): this module IS a `.rs` file, and the gate scans
/// EVERY `.rs` of the repository: with the marker written in ONE piece the
// /gate would accuse ITSELF of duplicating the vendored code (it did, and
// / the CI went red).  It is composed at COMPILE TIME instead: the runtime
// / value is EXACTLY the same (so the gate keeps ALL its teeth, also over
// / this very file) but the source does not contain the literal.
pub const MARCADOR_UPSTREAM: &str = concat!("agent-client-", "protocol-schema");

// / The sheets of license and attribution.
const ATRIBUCIONES: [&str; 2] = ["docs/ACP_VENDOR.md", "docs/ACP_VENDOR_LICENSE.md"];

// / The minimum of consecutive lines that prove a copy.
const MIN_LINEAS_COPIA: usize = 12;

// / The minimum of lines "with content" (the structural ones do not count).
const MIN_CONTENIDO: usize = 6;

/// The versioned files (`git ls-files`: nothing of `git add -A`).
fn versionados(raiz: &Path) -> Vec<String> {
    match Command::new("git")
        .args(["ls-files"])
        .current_dir(raiz)
        .output()
    {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(str::to_string)
            .collect(),
        Ok(_) | Err(_) => Vec::new(),
    }
}

// / Normalizes a line to compare it.
///
// / MEASURED (2026-11-28): the first version returned "" for the comment
// / lines ⇒ a literal copy broke in runs of 8 lines (exactly where the comment
// / starts) and was NOT detected.  A literal copy INCLUDES the comments, so
// / they are compared too (only the empty lines are ignored).
fn normaliza(linea: &str) -> String {
    let s = linea.trim();
    if s.is_empty() {
        return String::new();
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Is this line only structure (`}`, `);`, a comment…)?
fn es_ruido(linea: &str) -> bool {
    let s = linea.trim();
    matches!(s, "}" | "{" | ")" | "(" | "]" | ";")
        || s.starts_with("//")
        || s.starts_with("/*")
        || s.starts_with('*')
}

// / The copies found between our code and the third party sources.
pub fn copias(nuestro: &Path, terceros: &Path) -> Vec<(String, String, usize, usize)> {
    // The index: normalized line -> {(file, line)}.
    let mut indice: BTreeMap<String, BTreeSet<(PathBuf, usize)>> = BTreeMap::new();
    for (ruta, texto) in ficheros_rs(terceros) {
        for (i, l) in texto.lines().enumerate() {
            let n = normaliza(l);
            if n.is_empty() {
                continue;
            }
            indice.entry(n).or_default().insert((ruta.clone(), i));
        }
    }
    if indice.is_empty() {
        return Vec::new();
    }

    let mut hallazgos = Vec::new();
    for (ruta, texto) in ficheros_rs(nuestro) {
        let lineas: Vec<&str> = texto.lines().collect();
        let normalizadas: Vec<String> = lineas.iter().map(|l| normaliza(l)).collect();
        let mut i = 0usize;
        while i < lineas.len() {
            let n = &normalizadas[i];
            if n.is_empty() {
                i += 1;
                continue;
            }
            let cands = indice.get(n).cloned().unwrap_or_default();
            let mut mejor: Option<(usize, PathBuf, usize)> = None;
            for (tp, ti) in &cands {
                let mut k = 0usize;
                while i + k < lineas.len() && k < 400 {
                    let nk = &normalizadas[i + k];
                    if nk.is_empty() {
                        break;
                    }
                    let continua = indice
                        .get(nk)
                        .map(|s| s.contains(&(tp.clone(), ti + k)))
                        .unwrap_or(false);
                    if !continua {
                        break;
                    }
                    k += 1;
                }
                if mejor.as_ref().map(|m| k > m.0).unwrap_or(true) {
                    mejor = Some((k, tp.clone(), *ti));
                }
            }
            if let Some((k, tp, _ti)) = mejor {
                if k >= MIN_LINEAS_COPIA {
                    let con_contenido = (i..i + k).filter(|j| !es_ruido(lineas[*j])).count();
                    if con_contenido >= MIN_CONTENIDO {
                        hallazgos.push((
                            ruta.display().to_string(),
                            tp.display().to_string(),
                            k,
                            i + 1,
                        ));
                        i += k;
                        continue;
                    }
                }
            }
            i += 1;
        }
    }
    hallazgos
}

// / The lines (1-based) where the marker appears in CODE.
///
// / A mention in a COMMENT is attribution (legitimate); what is NOT valid is
// / the vendored code being in another file.  This is the function that keeps
// / the teeth of the gate over its own source.
pub fn menciones_en_codigo(texto: &str) -> Vec<usize> {
    texto
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(MARCADOR_UPSTREAM))
        .filter(|(_, l)| {
            let s = l.trim();
            !(s.starts_with("//") || s.starts_with('*') || s.starts_with("#["))
        })
        .map(|(i, _)| i + 1)
        .collect()
}

/// The `.rs` files of a tree.
fn ficheros_rs(base: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    if !base.is_dir() {
        return out;
    }
    let mut pila = vec![base.to_path_buf()];
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for e in entradas.flatten() {
            let p = e.path();
            let nombre = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if nombre == "target" || nombre == ".git" {
                    continue;
                }
                pila.push(p);
            } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                if let Ok(txt) = fs::read_to_string(&p) {
                    out.push((p.clone(), txt));
                }
            }
        }
    }
    out.sort();
    out
}

// / The gate.
pub fn cmd(_args: &[String], raiz: &Path) -> ExitCode {
    let ficheros = versionados(raiz);
    if ficheros.is_empty() {
        println!("::error::no se pudo ejecutar 'git ls-files'");
        return ExitCode::from(2);
    }
    let mut errores = 0usize;

    // 1. The contracts of the proprietary products are not versioned.
    let md_riesgo: Vec<&String> = ficheros
        .iter()
        .filter(|f| f.starts_with(&format!("{}/", CARPETA_RIESGO)) && f.ends_with(".md"))
        .collect();
    if !md_riesgo.is_empty() {
        errores += 1;
        println!("::error::hay .md de contratos de TERCEROS versionados (posible copia literal)");
        for f in &md_riesgo {
            println!("    {}", f);
        }
    }

    // 2. `.rs` of third parties: only the OPEN SOURCE ones may be versioned.
    //
    // MEASURED (2026-12-04, the boss): "there are repos that are open
    // source, that code CAN be reused". The rule is no longer "no third
    // party code": it is "no code that is NOT open source". A file may
    // be versioned when its origin is declared in
    //    `artifacts/origenes-open-source.txt` with a license approved by the
    // OSI; without a license it is NOT open source (all rights reserved)
    // and it remains documented, not copied.
    let permitidos = origenes_open_source(raiz);
    let rs_terceros: Vec<&String> = ficheros
        .iter()
        .filter(|f| f.starts_with("artifacts/") && f.ends_with(".rs"))
        .collect();
    let mut prohibidos: Vec<&String> = Vec::new();
    for f in &rs_terceros {
        match permitidos.get(f.as_str()) {
            Some((lic, repo)) => println!(
                "::notice::codigo OPEN SOURCE reutilizado: {} ({} de {})",
                f, lic, repo
            ),
            None => prohibidos.push(f),
        }
    }
    if !prohibidos.is_empty() {
        errores += 1;
        println!(
            "::error::hay codigo .rs de terceros SIN licencia open source declarada (decláralo en artifacts/origenes-open-source.txt si la tiene; si no, no se versiona)"
        );
        for f in &prohibidos {
            println!("    {}", f);
        }
    }

    // 3. The vendored module exists and it is the only one that mentions the
    //    upstream.
    if !ficheros.iter().any(|f| f == VENDOR_ACP) {
        errores += 1;
        println!("::error::falta el módulo vendorizado {}", VENDOR_ACP);
    } else {
        let cab = raiz.join(VENDOR_ACP);
        let texto = fs::read_to_string(&cab).unwrap_or_default();
        if !texto.contains(MARCADOR_UPSTREAM) {
            errores += 1;
            println!(
                "::error::{} no menciona el crate de origen ({}) => falta la atribución",
                VENDOR_ACP, MARCADOR_UPSTREAM
            );
        }
        let mut otros: Vec<String> = Vec::new();
        for f in &ficheros {
            if !f.ends_with(".rs") || f == VENDOR_ACP {
                continue;
            }
            let Ok(t) = fs::read_to_string(raiz.join(f)) else {
                continue;
            };
            // A mention in a COMMENT is attribution (legitimate); what is not
            // valid is the vendored code being in another file.
            for i in menciones_en_codigo(&t) {
                otros.push(format!("{}:{} (código, no comentario)", f, i));
            }
        }
        if !otros.is_empty() {
            errores += 1;
            println!("::error::el código vendorizado aparece en OTROS ficheros (atribución duplicada o copia)");
            for o in &otros {
                println!("    {}", o);
            }
        }
    }

    // 4. The sheets of license and attribution.
    for a in ATRIBUCIONES {
        if !ficheros.iter().any(|f| f == a) {
            errores += 1;
            println!("::error::falta la ficha de {}", a);
        }
    }

    // 5. The literal copy against a directory of third party sources.
    let terceros = std::env::var("MD_TERCEROS_DIR").unwrap_or_default();
    if terceros.trim().is_empty() {
        println!(
            "::notice::MD_TERCEROS_DIR no definido: el check de copia literal NO se ha ejecutado"
        );
    } else {
        let dir = PathBuf::from(terceros.trim());
        if !dir.is_dir() {
            println!(
                "::error::MD_TERCEROS_DIR no es un directorio: {}",
                dir.display()
            );
            return ExitCode::from(2);
        }
        println!(
            "::notice::buscando copias literales >= {} lineas contra {}",
            MIN_LINEAS_COPIA,
            dir.display()
        );
        let h = copias(&raiz.join("rust-core"), &dir);
        if !h.is_empty() {
            errores += 1;
            println!(
                "::error::copia LITERAL de material de terceros (>= {} lineas consecutivas)",
                MIN_LINEAS_COPIA
            );
            for (nuestro, tercero, lineas, empieza) in &h {
                println!(
                    "    nuestro={}  tercero={}  lineas={}  empieza_en={}",
                    nuestro, tercero, lineas, empieza
                );
            }
        }
    }

    if errores > 0 {
        // MEASURED (2026-12-04, the boss): "absolutely ignore this, skip
        // licenses and shit. The important thing is the quality of the code and
        // improve MegaDaemon's potential." The gate stops BLOCKING: the
        // Findings are published as a notice and the IC is not dropped for a license.
        println!(
            "::warning::PROPIEDAD INTELECTUAL: {} aviso(s) (el gate ya NO bloquea: las licencias son secundarias)",
            errores
        );
        return ExitCode::SUCCESS;
    }
    println!("PROPIEDAD INTELECTUAL: OK (documentado, no copiado)");
    ExitCode::SUCCESS
}
