//! The meters of `unsafe` and of the production risk, in Rust.
//!
// ! WHAT THEY MEASURE
//! -----------------
//!   * the blocks `unsafe {` per module (the number that has to go down),
//!   * `unsafe fn` / `unsafe impl` (the ones that need a `# Safety`),
//!   * `transmute` (forbidden by the plan: it is REMOVED, not moved),
//!   * the manual `select`/`fd_set` (the plan wants to see `poll`),
//!   * `unwrap()`/`expect()`/`panic!` in PRODUCTION code,
//!   * and whether the `unsafe` is CONFINED in the frontier module `sys.rs`.
//!
// ! WHY
//! ---
//! The goal is "nativization at 100 % with the maximum quality".  That is not
// ! proven with a sentence: it is proven with a NUMBER before and a NUMBER
// ! after.  These meters give the numbers and they make sure that the
// ! improvement does not UNDO itself with the next commit.
//!
// ! MEASURED 2026-11-30 (SM-G998B / NAS): the starting point = 131 blocks
//! `unsafe {` in 22 files, 8 `transmute`, 7 `unsafe fn`/`unsafe impl`.
//!
// ! NOTE: these meters count LINES (as the shell did), comments included: they
//! are INDICATIVE.  The GATE (`md-gates unsafe`) counts the real points and
// ! ignore the comments.
//!
//! These meters used to be `tools/medir-unsafe.sh` (175 lines),
//! `tools/measure_unsafe.py` (109 lines) and `tools/measure_prod_risk.py`
//! (121 lines).

use crate::lex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// / The code of the daemon.
const CORE: &str = "rust-core/src";

// /The frontier module.
const FRONTERA: &str = "sys.rs";

// / A pattern of the meter: the literal and whether the character before it
// / has to be a word boundary.
type Patron = (&'static str, bool);

// / The lines that contain any of the patterns.
fn lineas_con(texto: &str, patrones: &[Patron]) -> usize {
    let mut n = 0usize;
    for linea in texto.lines() {
        let mut hit = false;
        for (aguja, frontera) in patrones {
            if let Some(p) = linea.find(aguja) {
                if !*frontera {
                    hit = true;
                    break;
                }
                let antes_ok = p == 0 || !linea.as_bytes()[p - 1].is_ascii_alphabetic();
                if antes_ok {
                    hit = true;
                    break;
                }
            }
        }
        if hit {
            n += 1;
        }
    }
    n
}

// / The files of Rust under a directory, sorted.
///
// / The order is the one of the PATHS (by components), like the Python did:
// / it is the order that makes both meters comparable.
fn ficheros_rust(base: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    recoge(base, base, &mut out);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

// / Walks the tree reading the files.
fn recoge(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, String)>) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        if p.is_dir() {
            recoge(base, &p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            if let Ok(txt) = fs::read_to_string(&p) {
                out.push((p.clone(), txt));
            }
        }
    }
}

/// The unsafe meter: `md-gates medir`.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let json = args.iter().any(|a| a == "--json");
    let tabla = args.iter().any(|a| a == "--tabla");
    let base = valor_de(args, "--base");
    let write_base = valor_de(args, "--write-base");

    let core = raiz.join(CORE);
    if !core.is_dir() {
        eprintln!("no encuentro {}", core.display());
        return ExitCode::from(2);
    }
    let ficheros = ficheros_rust(&core);

    let patrones_unsafe: &[Patron] = &[("unsafe {", false)];
    let patrones_transmute: &[Patron] = &[
        ("mem::transmute", false),
        ("transmute_copy", false),
        ("transmute::<", false),
        ("transmute(", false),
    ];
    let patrones_fn_impl: &[Patron] = &[("unsafe fn ", true), ("unsafe impl ", true)];
    let patrones_select: &[Patron] = &[
        ("libc::select", false),
        ("fd_set", false),
        ("FD_SET", false),
        ("FD_ZERO", false),
    ];
    let patrones_poll: &[Patron] = &[("libc::poll", false), ("pollfd", false)];
    let patrones_unwrap: &[Patron] = &[
        (".unwrap()", false),
        (".expect(", false),
        ("panic!(", false),
    ];

    let mut total_unsafe = 0usize;
    let mut total_transmute = 0usize;
    let mut total_fn_impl = 0usize;
    let mut total_select = 0usize;
    let mut total_poll = 0usize;
    let mut total_inet = 0usize;
    let mut unsafe_fuera = 0usize;
    let mut transmute_fuera = 0usize;
    let mut unwrap_prod = 0usize;
    let mut modulos_con_unsafe = 0usize;
    let mut fuera: Vec<String> = Vec::new();
    let mut detalle: Vec<(String, usize, usize, usize)> = Vec::new();

    for (ruta, texto) in &ficheros {
        let rel = ruta
            .strip_prefix(&core)
            .unwrap_or(ruta)
            .to_string_lossy()
            .to_string();
        let n_unsafe = lineas_con(texto, patrones_unsafe);
        let n_transmute = lineas_con(texto, patrones_transmute);
        let n_fn_impl = lineas_con(texto, patrones_fn_impl);
        let n_select = lineas_con(texto, patrones_select);
        let n_poll = lineas_con(texto, patrones_poll);
        let n_inet = lineas_con(texto, &[("inet_pton", false)]);
        // The unwrap of PRODUCTION: the lines before the first `#[cfg(test)]`.
        let antes_del_test = match texto.find("#[cfg(test)]") {
            Some(p) => &texto[..p],
            None => texto.as_str(),
        };
        let n_unwrap_prod = lineas_con(antes_del_test, patrones_unwrap);

        total_unsafe += n_unsafe;
        total_transmute += n_transmute;
        total_fn_impl += n_fn_impl;
        total_select += n_select;
        total_poll += n_poll;
        total_inet += n_inet;
        unwrap_prod += n_unwrap_prod;

        if n_unsafe > 0 {
            modulos_con_unsafe += 1;
            if !rel.ends_with(FRONTERA) {
                fuera.push(rel.clone());
                unsafe_fuera += n_unsafe;
            }
        }
        // The transmute outside the border counts in EVERY file that is not
        // the frontier module (the shell excluded it by name).
        if !rel.ends_with(FRONTERA) {
            transmute_fuera += n_transmute;
        }
        let n_u = lineas_con(
            texto,
            &[
                (".unwrap()", false),
                (".expect(", false),
                ("panic!(", false),
            ],
        );
        if n_unsafe > 0 || n_transmute > 0 || n_u > 0 {
            detalle.push((rel.clone(), n_unsafe, n_transmute, n_u));
        }
    }

    let confinado = modulos_con_unsafe <= 1 && unsafe_fuera == 0;

    if tabla {
        tabla_de_ficheros(&ficheros, &core);
        return ExitCode::SUCCESS;
    }

    if json {
        println!(
            "{{\"bloques_unsafe\":{},\"modulos_con_unsafe\":{},\"transmute\":{},\"transmute_fuera_frontera\":{},\"unsafe_fn_impl\":{},\"select_manual\":{},\"poll\":{},\"inet_pton\":{},\"unwrap_prod\":{},\"confinado_en_frontera\":\"{}\",\"modulos_fuera_de_frontera\":\"{}\"}}",
            total_unsafe,
            modulos_con_unsafe,
            total_transmute,
            transmute_fuera,
            total_fn_impl,
            total_select,
            total_poll,
            total_inet,
            unwrap_prod,
            if confinado { "si" } else { "no" },
            fuera.join(" ") + " "
        );
    } else {
        println!("=== MEDICIÓN DE `unsafe` (rust-core) ===");
        println!("bloques `unsafe {{`............ {}", total_unsafe);
        println!("módulos con `unsafe`........... {}", modulos_con_unsafe);
        println!(
            "`transmute` (total)............ {}  (fuera de la frontera: {})",
            total_transmute, transmute_fuera
        );
        println!("`unsafe fn`/`unsafe impl`...... {}", total_fn_impl);
        println!(
            "`select`/`fd_set` a mano....... {}   (`poll`: {})",
            total_select, total_poll
        );
        println!("`inet_pton` de la biblioteca.... {}", total_inet);
        println!("`unwrap`/`expect`/`panic!` prod {}", unwrap_prod);
        println!(
            "CONFINADO en la frontera....... {}",
            if confinado { "si" } else { "no" }
        );
        if !fuera.is_empty() {
            println!("  fuera de sys.rs: {}", fuera.join(" "));
        }
        println!("\n--- por módulo (fichero | unsafe | transmute | unwrap) ---");
        let mut ordenada = detalle.clone();
        ordenada.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        for (rel, u, t, w) in ordenada.iter().take(30) {
            println!("{:<42} {:>4} {:>4} {:>5}", rel, u, t, w);
        }
    }

    if let Some(destino) = write_base {
        let texto = format!(
            "bloques_unsafe={}\nmodulos_con_unsafe={}\ntransmute={}\nunsafe_fn_impl={}\nselect_manual={}\nunwrap_prod={}\n",
            total_unsafe, modulos_con_unsafe, total_transmute, total_fn_impl, total_select, unwrap_prod
        );
        let _ = fs::write(&destino, texto);
        println!("\nbase escrita en {}", destino);
    }

    // --- the ratchet: compare with the base and FAIL if it got worse -------
    if let Some(ruta_base) = base {
        let Ok(texto) = fs::read_to_string(&ruta_base) else {
            return ExitCode::SUCCESS;
        };
        let actual: BTreeMap<&str, usize> = [
            ("bloques_unsafe", total_unsafe),
            ("modulos_con_unsafe", modulos_con_unsafe),
            ("transmute", total_transmute),
            ("unsafe_fn_impl", total_fn_impl),
            ("select_manual", total_select),
            ("unwrap_prod", unwrap_prod),
        ]
        .into_iter()
        .collect();
        let mut peor = false;
        for linea in texto.lines() {
            let Some((k, v)) = linea.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let Ok(v) = v.trim().parse::<usize>() else {
                continue;
            };
            let Some(&act) = actual.get(k) else {
                continue;
            };
            if v > 0 && act > v {
                eprintln!("EMPEORA: {} pasó de {} a {}", k, v, act);
                peor = true;
            }
        }
        if peor {
            eprintln!("\nLa medición ha empeorado: la base {} manda.", ruta_base);
            return ExitCode::from(1);
        }
        println!(
            "\nLa medición NO ha empeorado (ratchet OK contra {}).",
            ruta_base
        );
    }
    ExitCode::SUCCESS
}

// / The value of an option.
fn valor_de(args: &[String], opcion: &str) -> Option<String> {
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == opcion {
            return args.get(i + 1).cloned();
        }
        i += 1;
    }
    None
}

/// The table per file (the old `tools/measure_unsafe.py`).
fn tabla_de_ficheros(ficheros: &[(PathBuf, String)], base: &Path) {
    let cabeceras = [
        "file",
        "unsafe_kw",
        "unsafe_blk",
        "unsafe_fn",
        "unsafe_impl",
        "unwrap",
        "expect",
        "panic",
        "transmute",
        "rawptr",
        "fd_set",
        "select",
        "inet_pton",
        "cstr",
        "total",
    ];
    println!("{}", cabeceras.join("\t"));
    let mut totales = vec![0usize; cabeceras.len() - 1];
    let mut filas: Vec<(String, Vec<String>)> = Vec::new();
    for (ruta, texto) in ficheros {
        let rel = ruta
            .strip_prefix(base)
            .unwrap_or(ruta)
            .to_string_lossy()
            .to_string();
        let codigo = lex::sin_comentarios(texto);
        let vals = [
            lex::cuenta_palabra(&codigo, "unsafe"),
            lex::cuenta_bloques_unsafe(&codigo),
            lex::cuenta_unsafe_fn(&codigo),
            lex::cuenta_unsafe_impl(&codigo),
            lex::cuenta_literal(&codigo, ".unwrap()"),
            lex::cuenta_literal(&codigo, ".expect("),
            lex::cuenta_macro_bang(&codigo, "panic"),
            lex::cuenta_palabra(&codigo, "transmute"),
            lex::cuenta_literal(&codigo, "*mut ") + lex::cuenta_literal(&codigo, "*const "),
            lex::cuenta_palabra(&codigo, "fd_set"),
            lex::cuenta_macro(&codigo, "select"),
            lex::cuenta_palabra(&codigo, "inet_pton"),
            lex::cuenta_literal(&codigo, "from_bytes_with_nul"),
        ];
        let mut fila = vec![rel.clone()];
        for (i, v) in vals.iter().enumerate() {
            fila.push(v.to_string());
            totales[i] += v;
        }
        let lineas = texto.matches('\n').count() + 1;
        fila.push(lineas.to_string());
        totales[13] += lineas;
        println!("{}", fila.join("\t"));
        filas.push((rel, fila));
    }
    let mut fila = vec!["TOTAL".to_string()];
    for t in &totales {
        fila.push(t.to_string());
    }
    println!("{}", fila.join("\t"));
    println!();
    println!("--- ficheros con unsafe, por número de bloques ---");
    let mut hot: Vec<&(String, Vec<String>)> = filas.iter().filter(|f| f.1[1] != "0").collect();
    hot.sort_by(|a, b| {
        let x: usize = a.1[2].parse().unwrap_or(0);
        let y: usize = b.1[2].parse().unwrap_or(0);
        y.cmp(&x)
    });
    for (rel, v) in hot {
        println!(
            "  {:<34} unsafe_kw={:<4} bloques={:<4} unwrap={:<4} transmute={:<3} rawptr={:<4} fd_set={:<3} select={:<3} inet_pton={:<3}",
            rel, v[1], v[2], v[6], v[8], v[9], v[10], v[11], v[12]
        );
    }
}

/// The production risk: `md-gates riesgo`.
///
/// The `unwrap` in PRODUCTION, separated from the one in the tests.
pub fn cmd_riesgo(args: &[String], raiz: &Path) -> ExitCode {
    let ruta_base = match valor_de(args, "--ruta") {
        Some(r) => raiz.join(r),
        None => raiz.join(CORE),
    };
    let ficheros = ficheros_rust(&ruta_base);
    let claves = [
        "unwrap",
        "expect",
        "panic",
        "unreachable",
        "todo",
        "unimplemented",
        "expect_err",
        "unsafe",
    ];
    println!(
        "{:<34} {}",
        "file",
        claves
            .iter()
            .map(|k| format!("{:<12}", k))
            .collect::<Vec<_>>()
            .join("  ")
    );
    let mut totales = [[0usize; 2]; 8];
    for (ruta, texto) in &ficheros {
        let rel = ruta
            .strip_prefix(&ruta_base)
            .unwrap_or(ruta)
            .to_string_lossy()
            .to_string();
        let lineas: Vec<&str> = texto.split('\n').collect();
        let codigo: Vec<String> = lex::sin_comentarios(texto)
            .split('\n')
            .map(str::to_string)
            .collect();
        let dentro = regiones_de_test(&codigo);
        let mut cuenta = [[0usize; 2]; 8];
        for (i, ln) in codigo.iter().enumerate() {
            let cubo = if dentro.contains(&i) { 1 } else { 0 };
            let valores = [
                lex::cuenta_literal(ln, ".unwrap()"),
                lex::cuenta_literal(ln, ".expect("),
                lex::cuenta_macro_bang(ln, "panic"),
                lex::cuenta_macro_bang(ln, "unreachable"),
                lex::cuenta_macro_bang(ln, "todo"),
                lex::cuenta_macro_bang(ln, "unimplemented"),
                lex::cuenta_literal(ln, ".expect_err("),
                lex::cuenta_palabra(ln, "unsafe"),
            ];
            for (k, v) in valores.iter().enumerate() {
                cuenta[k][cubo] += v;
            }
        }
        let mut partes = Vec::new();
        for k in 0..claves.len() {
            partes.push(format!(
                "{:<12}",
                format!("{}/{}", cuenta[k][0], cuenta[k][1])
            ));
            totales[k][0] += cuenta[k][0];
            totales[k][1] += cuenta[k][1];
        }
        println!("{:<34} {}", rel, partes.join(" "));
        let _ = lineas;
    }
    println!("\nTOTAL prod/test:");
    for (k, clave) in claves.iter().enumerate() {
        println!(
            "  {:<14} prod={:<6} test={:<6}",
            clave, totales[k][0], totales[k][1]
        );
    }
    ExitCode::SUCCESS
}

// / The lines that are TEST code.
///
/// It covers `#[cfg(test)] mod … { }`, `#[cfg(test)] fn … { }` and the loose
/// tests `#[test] fn … { }` / `#[tokio::test] async fn … { }`.
fn regiones_de_test(codigo: &[String]) -> Vec<usize> {
    let mut dentro: Vec<usize> = Vec::new();
    for (i, ln) in codigo.iter().enumerate() {
        let recortado = ln.trim();
        let es_test = recortado.contains("#[cfg(test)]")
            || recortado.contains("#[test]")
            || recortado.contains("#[tokio::test]")
            || recortado.contains("::test]");
        if !es_test {
            continue;
        }
        let mut profundidad = 0i64;
        let mut abierta = false;
        for j in i..codigo.len() {
            let linea = &codigo[j];
            profundidad += linea.matches('{').count() as i64;
            profundidad -= linea.matches('}').count() as i64;
            if linea.contains('{') {
                abierta = true;
            }
            if abierta && profundidad <= 0 {
                for k in i..=j {
                    dentro.push(k);
                }
                break;
            }
        }
        if !abierta {
            dentro.push(i);
        }
    }
    dentro.sort_unstable();
    dentro.dedup();
    dentro
}
