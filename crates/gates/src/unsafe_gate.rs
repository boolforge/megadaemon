//! The `unsafe` ratchet, in Rust.
//!
// ! WHAT IT CHECKS
//! --------------
//! 1. **RATCHET**: no file outside its frontier may GROW its `unsafe`.  The
//!    ceiling of each file is in `tools/unsafe-ceiling.tsv`.  When an owner
// !    migrates its file, the ceiling goes DOWN: the number may only go down.
//! 2. **REGISTERED EXCEPTIONS**: every file with `unsafe` outside the
// !    frontier has to be in the ceiling (with its owner).  There is no
//!    `unsafe` "of contraband".
// ! 3. **WARNINGS** (they do not break the build, but they are printed):
//!    `transmute`, `unsafe fn` or `unsafe impl` outside the frontier.  Each
// !    one says WHO owns it, so the next one that touches it knows what to do.
//! 4. **THE `// Safety:` NOTE**: every `unsafe fn` (that is not an FFI
//!    declaration) carries its invariant written next to it.
//!
// ! WHY A RATCHET AND NOT AN ABSOLUTE "OK/FAIL"
//! ------------------------------------------
//! `signing.rs`, `inject.rs` and the satellite crates have the `unsafe` of
// ! OTHER owners.  An absolute zero would block their migrations and, worse,
// ! any legitimate change.  The ratchet forces every migration to lower the
//! ceiling.
//!
//! This module used to be `tools/unsafe_gate.py` (234 lines) + its shell
//! wrapper `tools/check-unsafe.sh` (20 lines).

use crate::lex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// / The roots of Rust code that are scanned.
const RAICES: [&str; 2] = ["rust-core/src", "crates"];

// / The file with the ceilings.
const TECHO: &str = "tools/unsafe-ceiling.tsv";

/// A file with `unsafe` in it.
struct Fila {
    rel: String,
    bloques: usize,
    fns: usize,
    impls: usize,
    transmute: usize,
    puntos: usize,
    frontera: bool,
}

/// Is this file the FRONTIER of its crate (`sys.rs` or `sys/`)?
///
/// The frontier is where the `unsafe` of a crate lives: that is the place
// / where it is allowed.
fn es_frontera(rel: &str) -> bool {
    rel.ends_with("sys.rs") || rel.contains("/sys/")
}

// / The files of Rust under a root, sorted.
fn ficheros_rust(raiz: &Path, base: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let dir = raiz.join(base);
    recoge(&dir, &mut out);
    out.sort();
    out
}

/// Walks a directory looking for `.rs` files.
fn recoge(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        if p.is_dir() {
            let nombre = e.file_name().to_string_lossy().to_string();
            if nombre == "target" || nombre == ".git" {
                continue;
            }
            recoge(&p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// Reads the ceilings: file -> points.
fn cargar_techo(raiz: &Path) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    let Ok(texto) = fs::read_to_string(raiz.join(TECHO)) else {
        return out;
    };
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let mut partes = l.split('\t');
        let Some(ruta) = partes.next() else {
            continue;
        };
        let Some(puntos) = partes.next().and_then(|p| p.trim().parse::<usize>().ok()) else {
            continue;
        };
        out.insert(ruta.to_string(), puntos);
    }
    out
}

/// True if the line (trimmed) declares an `unsafe fn`.
fn declara_unsafe_fn(linea: &str) -> bool {
    let mut t = linea.trim_start();
    if let Some(r) = t.strip_prefix("pub") {
        t = match r.strip_prefix('(') {
            Some(rest) => match rest.find(')') {
                Some(p) => rest[p + 1..].trim_start(),
                None => return false,
            },
            None => {
                if !r.starts_with(|c: char| c.is_whitespace()) {
                    return false;
                }
                r.trim_start()
            }
        };
    }
    let Some(rest) = t.strip_prefix("unsafe") else {
        return false;
    };
    if !rest.starts_with(|c: char| c.is_whitespace()) {
        return false;
    }
    let rest = rest.trim_start();
    match rest.strip_prefix("fn") {
        Some(r) => match r.as_bytes().first() {
            None => true,
            Some(c) => !lex::es_palabra(*c),
        },
        None => false,
    }
}

/// The `unsafe fn` declarations of a file: (line, is it an FFI declaration).
///
/// An FFI declaration (it ends in `;`) does not carry the note: its contract
/// is in the `extern` block.
fn declaraciones_unsafe_fn(limpio: &str) -> Vec<(usize, bool)> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    for (n, linea) in limpio.split('\n').enumerate() {
        if declara_unsafe_fn(linea) {
            // The text after the declaration, up to the first blank line.
            let despues = &limpio[offset + linea.len()..];
            let resto = despues.split("\n\n").next().unwrap_or("");
            let seis: String = resto.split('\n').take(6).collect::<Vec<_>>().join("\n");
            out.push((n + 1, seis.contains(';')));
        }
        offset += linea.len() + 1;
    }
    out
}

// / The gate.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let solo_inventario = args.iter().any(|a| a == "--print");
    let actualizar = args.iter().any(|a| a == "--update");

    // --- the inventory ----------------------------------------------------
    let mut filas: Vec<Fila> = Vec::new();
    for base in RAICES {
        for f in ficheros_rust(raiz, base) {
            let Ok(crudo) = fs::read_to_string(&f) else {
                continue;
            };
            let codigo = lex::sin_comentarios(&crudo);
            let bloques = lex::cuenta_bloques_unsafe(&codigo);
            let fns = lex::cuenta_unsafe_fn(&codigo);
            let impls = lex::cuenta_unsafe_impl(&codigo);
            let transmute = lex::cuenta_transmute(&codigo);
            let puntos = bloques + fns + impls;
            if puntos == 0 && transmute == 0 {
                continue;
            }
            let rel = f
                .strip_prefix(raiz)
                .unwrap_or(&f)
                .to_string_lossy()
                .to_string();
            let frontera = es_frontera(&rel);
            filas.push(Fila {
                rel,
                bloques,
                fns,
                impls,
                transmute,
                puntos,
                frontera,
            });
        }
    }

    println!("== inventario de `unsafe` (todos los crates) ==");
    println!(
        "{:<44} {:<8} {:<8} {:<6} {:<10} {}",
        "fichero", "bloques", "fn/impl", "transm", "puntos", "frontera"
    );
    for f in &filas {
        println!(
            "{:<44} {:<8} {:<8} {:<6} {:<10} {}",
            f.rel,
            f.bloques,
            f.fns + f.impls,
            f.transmute,
            f.puntos,
            if f.frontera { "SI" } else { "no" }
        );
    }
    let fuera: Vec<&Fila> = filas.iter().filter(|f| !f.frontera).collect();
    println!(
        "TOTAL: {} ficheros con `unsafe` · {} fuera de la frontera · {} puntos fuera",
        filas.len(),
        fuera.len(),
        fuera.iter().map(|f| f.puntos).sum::<usize>()
    );

    if solo_inventario {
        return ExitCode::SUCCESS;
    }

    if actualizar {
        let cabecera = [
            "# Techo de `unsafe` por fichero — RATCHET",
            "#",
            "# El gate (md-gates unsafe) falla si un fichero de esta lista CRECE",
            "# su numero de puntos de `unsafe`.  Las lineas con `>` son excepciones",
            "# REGISTRADAS (fichero con `unsafe` fuera de la frontera): se permite su",
            "# estado actual, pero no que crezca.",
            "#",
            "# MEASURED el 2026-11-30 (rama rama/sys-boundary-2026-11-30):",
            "#   rust-core/src: 121 ocurrencias / 81 bloques (antes de la frontera)",
            "#   ahora: todo el `unsafe` de rust-core vive en src/sys/ (44 bloques)",
            "#   y en las fronteras de los crates satelite (movil/sys.rs, crates/*/src/sys.rs)",
            "#",
            "#fichero\tpuntos\tdueño",
            "",
        ]
        .join("\n");
        let mut texto = cabecera;
        for f in &fuera {
            texto.push_str(&format!(
                "{}\t{}\t(migrar a la frontera: ver docs/AUDIT_UNSAFE_FRONTERA.md)\n",
                f.rel, f.puntos
            ));
        }
        let ruta = raiz.join(TECHO);
        let _ = fs::write(&ruta, texto);
        println!("\nTecho reescrito: {}", TECHO);
        return ExitCode::SUCCESS;
    }

    // --- the ratchet ------------------------------------------------------
    let techo = cargar_techo(raiz);
    let mut problemas: Vec<String> = Vec::new();
    let mut avisos: Vec<String> = Vec::new();

    for f in &fuera {
        match techo.get(&f.rel) {
            None => problemas.push(format!(
                "{} tiene {} puntos de `unsafe` y NO está en el techo ({}): registralo o migralo a la frontera",
                f.rel, f.puntos, TECHO
            )),
            Some(limite) if f.puntos > *limite => {
                problemas.push(format!("{} CRECE: {} puntos > techo {}", f.rel, f.puntos, limite))
            }
            _ => {}
        }
        if f.transmute > 0 {
            avisos.push(format!(
                "{} usa transmute ({}): sólo dentro de la frontera (si es `signing.rs`, es la pista del dueño \"Firma Rust\")",
                f.rel, f.transmute
            ));
        }
        if f.fns > 0 {
            avisos.push(format!(
                "{} declara {} `unsafe fn`: sólo dentro de la frontera",
                f.rel, f.fns
            ));
        }
        if f.impls > 0 {
            avisos.push(format!(
                "{} declara {} `unsafe impl`: sólo dentro de la frontera",
                f.rel, f.impls
            ));
        }
    }

    // --- the `// Safety:` note of every `unsafe fn` ------------------------
    for f in &filas {
        let ruta = raiz.join(&f.rel);
        let Ok(crudo) = fs::read_to_string(&ruta) else {
            continue;
        };
        let limpio = lex::sin_comentarios(&crudo);
        let lineas: Vec<&str> = crudo.split('\n').collect();
        for (linea, es_ffi) in declaraciones_unsafe_fn(&limpio) {
            if es_ffi {
                continue;
            }
            let ini = linea.saturating_sub(13);
            let fin = (linea + 40).min(lineas.len());
            let ventana = lineas[ini..fin].join("\n").to_lowercase();
            if !ventana.contains("safety") {
                problemas.push(format!(
                    "{}:{} es `unsafe fn` y no tiene su nota `// Safety:` (la directiva: bloque `unsafe {{ }}` explicito + invariante al lado)",
                    f.rel, linea
                ));
            }
        }
    }

    println!();
    if !avisos.is_empty() {
        println!("AVISOS (no rompen el build, pero hay que saberlos):");
        for a in &avisos {
            println!("  - {}", a);
        }
        println!();
    }
    if !problemas.is_empty() {
        println!("FALLA el ratchet del `unsafe`:");
        for p in &problemas {
            println!("  - {}", p);
        }
        println!();
        println!(
            "Cómo se arregla: (a) baja el `unsafe` a la frontera de su crate (`sys.rs` + `sys/`), o (b) si el fichero ya está migrado, baja su techo en {}.",
            TECHO
        );
        return ExitCode::from(1);
    }
    println!("OK: el `unsafe` no crece, y todo el que queda fuera de la frontera está registrado con su techo.");
    ExitCode::SUCCESS
}
