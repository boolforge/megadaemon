//! The gates of MegaDaemon, as a LIBRARY.
//!
//! WHY A SEPARATE CRATE (and not a module of `rust-core`)
//! -------------------------------------------------------
//! The gates run BEFORE the big crate compiles: they catch mistakes in seconds
//! instead of 20 minutes later. So they live in their own zero-dependency crate
//! that builds offline in seconds and cannot break because of daemon dependency
//! changes.
//!
//! USAGE
//! -----
//!     md-gates lang [--catalogo] [--informa] [--lang en] [--fichero X]
//!                   [--idioma-bloquea]
//!     md-gates audit-en [--path X] [--kind ...] [--list] [--json]
//!     md-gates rename-plan <old> <new> [--path X] [--apply] [--verify]
//!     md-gates fix-docs [--path X] [--apply] [--json]
//!
//! WHAT `lang` CHECKS
//! ------------------
//! 1. **CJK / Hangul / Cyrillic** in sources: forbidden in a Latin UI
//!    (allowlist in `crates/gates/cjk-allowlist.txt`).
//! 2. **Mojibake**: UTF-8 mis-decoded as Latin-1.
//! 3. **Comment language**: checked against the target project language
//!    profile (`en`) with exact 1-based line numbers.
//! 4. **i18n catalogs**: key parity and `{placeholder}` parity across locales.
//! 5. **i18n keys used in Rust code**: verified against `i18n/en.json`.

pub mod aprobacion_estado;
pub mod aprobaciones;
pub mod arnes;
pub mod audit_en;
// The differential gate: the admission of the bodies that the free LLMs write.
pub mod diferencial;
pub mod autotest;
pub mod escapes;
pub mod estado;
pub mod higiene;
pub mod incertidumbre;
pub mod json_lite;
pub mod lang;
// The English coverage gate across code, documentation, configuration, web,
// logs, and workflows.
pub mod ingles;
pub mod knobs;
pub mod lex;
pub mod medir;
pub mod mod_duplicados;
pub mod precommit;
pub mod modulos;
pub mod nativo;
pub mod plan_gate;
pub mod propietario;
pub mod python_ratchet;
pub mod secretos;
pub mod sintaxis;
pub mod tests_vivos;
pub mod tipos;
pub mod ui;
pub mod ui_textos;
pub mod unsafe_gate;
pub mod walk;
pub mod yaml;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// A finding of the language gate.
struct Hallazgo {
    fichero: String,
    linea: usize,
    clase: &'static str,
    detalle: String,
}

pub fn main_como_binario() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
        return ExitCode::from(2);
    }
    match args[0].as_str() {
        "lang" => cmd_lang(&args[1..]),
        "audit-en" => audit_en::cmd_audit(&args[1..], &raiz_repo()),
        "rename-plan" => audit_en::cmd_rename_plan(&args[1..], &raiz_repo()),
        "fix-docs" => audit_en::cmd_fix_docs(&args[1..], &raiz_repo()),
        "estado" => cmd_estado(&args[1..]),
        "ui-textos" => ui_textos::main(&args[1..], &raiz_repo()),
        "python" => python_ratchet::cmd(&args[1..], &raiz_repo()),
        "modulos" => modulos::cmd(&args[1..], &raiz_repo()),
        "higiene" => higiene::cmd(&args[1..], &raiz_repo()),
        "escapes" => escapes::cmd(&args[1..], &raiz_repo()),
        "knobs" => knobs::cmd(&args[1..], &raiz_repo()),
        "unsafe" => unsafe_gate::cmd(&args[1..], &raiz_repo()),
        "nativo" => nativo::cmd(&args[1..], &raiz_repo()),
        "diferencial" => diferencial::cmd(&args[1..], &raiz_repo()),
        "ingles" => ingles::cmd(&args[1..], &raiz_repo()),
        "arnes" => arnes::cmd(&args[1..], &raiz_repo()),
        "ui" => ui::cmd(&args[1..], &raiz_repo()),
        "yaml" => yaml::cmd(&args[1..], &raiz_repo()),
        "lex" => lex::cmd(&args[1..], &raiz_repo()),
        "self-test" => autotest::cmd(&args[1..], &raiz_repo()),
        "tipos" => tipos::cmd(&args[1..], &raiz_repo()),
        "sintaxis" => sintaxis::cmd(&args[1..], &raiz_repo()),
        "mod-duplicados" => mod_duplicados::cmd(&args[1..], &raiz_repo()),
        "tests-vivos" => tests_vivos::cmd(&args[1..], &raiz_repo()),
        "propietario" => propietario::cmd(&args[1..], &raiz_repo()),
        "secretos" => secretos::cmd(&args[1..], &raiz_repo()),
        "pre-commit" => precommit::cmd(&args[1..], &raiz_repo()),
        "install-hooks" => precommit::instalar(&raiz_repo()),
        "medir" => medir::cmd(&args[1..], &raiz_repo()),
        "riesgo" => medir::cmd_riesgo(&args[1..], &raiz_repo()),
        "-h" | "--help" | "help" => {
            usage();
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("subcomando desconocido: {}", other);
            usage();
            ExitCode::from(2)
        }
    }
}

fn usage() {
    println!("md-gates lang [--catalogo] [--informa] [--lang en] [--fichero X] [--crate DIR] [--idioma-bloquea]");
    println!("md-gates audit-en [--path DIR] [--kind K] [--top N] [--list] [--json] [--ratchet F] [--lower-ceiling F]");
    println!("md-gates rename-plan <old> <new> [--path DIR] [--apply] [--include-comments] [--verify] [--json]");
    println!("md-gates fix-docs [--path DIR] [--apply] [--json]");
    println!("md-gates estado [state|reference]   (tree inventory and rules)");
    println!("md-gates ui-textos [--informa] [--self-test] [--fichero X]");
    println!("md-gates python [--medir] [--self-test]   (Python line ratchet)");
    println!("md-gates modulos [dir] [--self-test]        (every module declaration resolves)");
    println!("md-gates higiene [dir]                    (nothing declared twice, nothing undeclared)");
    println!(
        "md-gates escapes [--update]                (dead-code allow/expect ratchet)"
    );
    println!(
        "md-gates knobs [--medir]                   (documented vs. actually read knobs)"
    );
    println!("md-gates unsafe [--print|--update]        (unsafe boundary ratchet)");
    println!(
        "md-gates nativo                           (shell nativization meter and gate)"
    );
    println!(
        "md-gates diferencial --spec <file>      (the admission of the bodies: the original"
    );
    println!(
        "                            and the Rust body, byte by byte)"
    );
    println!(
        "md-gates ingles [--json]                  (American English coverage across all parts)"
    );
    println!(
        "md-gates arnes                           (no test harness copies a library module)"
    );
    println!("md-gates tipos                           (frontier type check bank)");
    println!(
        "md-gates secretos                         (no credential-shaped literal in the tree)"
    );
    println!("md-gates propietario                     (document yes, copy no)");
    println!("md-gates ui                              (static checks of cockpit UI)");
    println!("md-gates sintaxis                        (every .rs parsed with rustfmt)");
    println!("md-gates mod-duplicados [dir]         (no module declared twice at the same level)");
    println!("md-gates tests-vivos                      (no crate with commented-out tests)");
    println!("md-gates yaml <file.yml>...              (workflow YAML linter)");
    println!("md-gates lex [--check] [path...]         (Rust code vs. comment/string lexer)");
    println!("md-gates medir [--json|--tabla]           (unsafe usage meters)");
    println!(
        "md-gates riesgo                          (production vs. test unwrap/panic counts)"
    );
    println!(
        "md-gates self-test                       (verify every gate detects its target fault)"
    );
}

/// Resolves the repository root: uses `MEGADAEMON_REPO` or walks up to `.git`.
fn raiz_repo() -> PathBuf {
    if let Ok(dir) = std::env::var("MEGADAEMON_REPO") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return p;
        }
    }
    let mut dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    loop {
        if dir.join(".git").exists() {
            return dir;
        }
        match dir.parent() {
            Some(p) => dir = p.to_path_buf(),
            None => break,
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn rel(raiz: &Path, f: &Path) -> String {
    f.strip_prefix(raiz)
        .unwrap_or(f)
        .to_string_lossy()
        .replace('\\', "/")
}

fn trunc(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n).collect();
    out.push('…');
    out
}

/// Walks git-tracked repository files checked by `md-gates lang`, excluding
/// build outputs, untracked local files, and third-party corpora (with an
/// ignore-aware filesystem fallback when `.git` is unavailable).
fn recorrer(raiz: &Path) -> Vec<PathBuf> {
    let opts = walk::WalkOptions {
        extensions: &["rs", "py", "sh", "html", "js", "css", "md"],
        excluded_dirs: audit_en::AUDIT_EXCLUDED_DIRS,
        excluded_prefixes: audit_en::AUDIT_EXCLUDED_PREFIXES,
        include_hidden_workflows: false,
        include_gitignore_file: false,
        respect_git: true,
    };
    walk::discover_files(raiz, &opts)
}

/// Files explicitly permitted to contain CJK / Cyrillic / mojibake fixtures.
///
/// The list is explicit and justified in `crates/gates/cjk-allowlist.txt`.
fn cargar_excepciones_cjk(raiz: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let ruta = raiz.join("crates").join("gates").join("cjk-allowlist.txt");
    let Ok(texto) = fs::read_to_string(ruta) else {
        return out;
    };
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let ruta_rel = l.split('|').next().unwrap_or("").trim();
        if !ruta_rel.is_empty() {
            out.insert(ruta_rel.to_string());
        }
    }
    out
}

// ===========================================================================
// THE INVENTORY OF THE state/ AND reference/ TREES
// ===========================================================================

/// The inventory of a tree (`state` by default) and its rules.
///
/// MEASURED (2026-12-01): the `state/` of the repo is the RUNTIME OUTPUT of
// / the daemon committed to git (the board, the journals, the grammars, the
// /registries).  That grows the repo on every run, produces merge conflicts
// / that nobody can resolve (a SQLite file) and puts the place where the
// / credentials live in the history.  The inventory says what is there and the
// /rules say what has to be true.
fn cmd_estado(args: &[String]) -> ExitCode {
    let raiz = raiz_repo();
    let arbol = args.first().map(|s| s.as_str()).unwrap_or("state");
    let entradas = estado::inventariar(&raiz, arbol);
    if entradas.is_empty() {
        println!("::notice::no hay arbol {:?} en el repo", arbol);
        return ExitCode::SUCCESS;
    }
    let tracked = estado::ficheros_tracked(&raiz);
    let ignorado = estado::leer_gitignore(&raiz);

    // The inventory: the tree, what each file is and how big it is.
    let mut por_clase: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    for e in &entradas {
        let c = por_clase.entry(e.clase.etiqueta()).or_insert((0, 0));
        c.0 += 1;
        c.1 += e.bytes;
    }
    println!("INVENTARIO de {}/ ({} ficheros)", arbol, entradas.len());
    for e in &entradas {
        println!(
            "  {:<46} {:>9} B {:>6} lineas  {:<10} version {}",
            e.ruta,
            e.bytes,
            e.lineas,
            e.clase.etiqueta(),
            e.version.clone().unwrap_or_else(|| "-".to_string())
        );
    }
    println!("  --- por clase ---");
    for (clase, (n, bytes)) in &por_clase {
        println!("  {:<12} {:>4} fichero(s) {:>10} B", clase, n, bytes);
    }

    // The rules.
    let hallazgos = estado::comprobar(&raiz, &entradas, &tracked, &ignorado);
    let graves = hallazgos.iter().filter(|h| h.grave).count();
    for h in &hallazgos {
        println!(
            "::{} file={}::{}: {}",
            if h.grave { "error" } else { "warning" },
            h.ruta,
            h.clase,
            h.detalle
        );
    }
    println!(
        "::notice::{}/: {} fichero(s) · {} aviso(s) · {} grave(s)",
        arbol,
        entradas.len(),
        hallazgos.len() - graves,
        graves
    );
    if graves > 0 {
        println!("ARBOL {} ROTO: {} grave(s)", arbol, graves);
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

// ===========================================================================
// THE LANGUAGE GATE
// ===========================================================================

fn cmd_lang(args: &[String]) -> ExitCode {
    let mut solo_informa = false;
    let mut ficheros: Vec<String> = Vec::new();
    let mut crate_dirs: Vec<String> = Vec::new();
    let mut idioma = lang::IDIOMA_PROYECTO.to_string();
    let mut valida_catalogos = false;
    let mut bloquea_idioma = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--informa" => solo_informa = true,
            "--catalogo" | "--catalogos" => valida_catalogos = true,
            "--idioma-bloquea" | "--idioma-bloqueante" => bloquea_idioma = true,
            "--lang" | "--idioma" => {
                i += 1;
                idioma = args.get(i).cloned().unwrap_or_default();
            }
            "--fichero" => {
                i += 1;
                if let Some(f) = args.get(i) {
                    ficheros.push(f.clone());
                }
            }
            "--crate" | "--path" => {
                i += 1;
                if let Some(d) = args.get(i) {
                    crate_dirs.push(d.clone());
                }
            }
            "-h" | "--help" => {
                println!(
                    "md-gates lang [--informa] [--fichero X] [--crate DIR] [--lang en] [--catalogo] [--idioma-bloquea]"
                );
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("opcion desconocida: {}", other);
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    if lang::perfil(&idioma).is_none() {
        eprintln!(
            "idioma desconocido: {} (conocidos: {:?})",
            idioma,
            lang::PERFILES.iter().map(|p| p.codigo).collect::<Vec<_>>()
        );
        return ExitCode::from(2);
    }

    let raiz = raiz_repo();
    let mut hallazgos: Vec<Hallazgo> = Vec::new();

    // 1) Validate i18n catalogs and referenced keys.
    if valida_catalogos {
        let rc = validar_catalogos(&raiz);
        if rc != ExitCode::SUCCESS {
            return rc;
        }
    }

    let parcial = !ficheros.is_empty() || !crate_dirs.is_empty();
    let objetivos: Vec<PathBuf> = if !ficheros.is_empty() {
        ficheros
            .iter()
            .map(|f| {
                let p = PathBuf::from(f);
                if p.is_absolute() { p } else { raiz.join(p) }
            })
            .collect()
    } else if !crate_dirs.is_empty() {
        let mut out = Vec::new();
        for d in &crate_dirs {
            let p = PathBuf::from(d);
            let target = if p.is_absolute() { p } else { raiz.join(p) };
            out.extend(recorrer(&target));
        }
        out.sort();
        out.dedup();
        out
    } else {
        recorrer(&raiz)
    };

    // 2) CJK / mojibake and British spellings.
    // Files whose work involves CJK/mojibake fixtures are explicitly listed in
    // `crates/gates/cjk-allowlist.txt`.
    let excepciones = cargar_excepciones_cjk(&raiz);
    let mut n_ficheros = 0usize;
    for f in &objetivos {
        let Ok(txt) = fs::read_to_string(f) else {
            continue;
        };
        n_ficheros += 1;
        let rel_f = rel(&raiz, f);
        if excepciones.contains(&rel_f) {
            continue;
        }
        for (n, linea) in txt.lines().enumerate() {
            if lang::tiene_cjk(linea) {
                hallazgos.push(Hallazgo {
                    fichero: rel_f.clone(),
                    linea: n + 1,
                    clase: "cjk",
                    detalle: "caracteres CJK/cirilicos".to_string(),
                });
            } else if lang::tiene_mojibake(linea) {
                hallazgos.push(Hallazgo {
                    fichero: rel_f.clone(),
                    linea: n + 1,
                    clase: "mojibake",
                    detalle: "texto roto (mojibake)".to_string(),
                });
            }
        }
        for (n, br, us) in lang::britanismos(&txt) {
            hallazgos.push(Hallazgo {
                fichero: rel_f.clone(),
                linea: n,
                clase: "britanico",
                detalle: format!("{} -> {} (American English)", br, us),
            });
        }
    }

    // 3) Source comments must match the project language (`en`).
    let mut n_comentarios = 0usize;
    for f in &objetivos {
        let ext = f.extension().and_then(|x| x.to_str()).unwrap_or("");
        if !matches!(ext, "rs" | "py" | "sh") {
            continue;
        }
        let Ok(txt) = fs::read_to_string(f) else {
            continue;
        };
        let comentarios = match ext {
            "rs" => lang::comentarios_rust(&txt),
            "py" => lang::comentarios_python(&txt),
            _ => lang::comentarios_shell(&txt),
        };
        for (n, c) in comentarios {
            n_comentarios += 1;
            let detectado = lang::detectar(&c);
            let es_esperado = match (detectado, idioma.as_str()) {
                (lang::Idioma::En, "en") => true,
                (lang::Idioma::Es, "es") => true,
                _ => false,
            };
            if !es_esperado && detectado != lang::Idioma::Otro {
                hallazgos.push(Hallazgo {
                    fichero: rel(&raiz, f),
                    linea: n,
                    clase: "idioma",
                    detalle: format!(
                        "comentario en {} (el proyecto esta en {}): {}",
                        detectado.codigo(),
                        idioma,
                        trunc(&c, 90)
                    ),
                });
            }
        }
    }

    if hallazgos.is_empty() {
        println!(
            "::notice::idioma OK en {} fichero(s) · {} comentario(s) revisados · idioma del proyecto: {}",
            n_ficheros, n_comentarios, idioma
        );
        return ExitCode::SUCCESS;
    }

    let graves: Vec<&Hallazgo> = hallazgos
        .iter()
        .filter(|h| {
            (h.clase != "idioma" && h.clase != "britanico") || bloquea_idioma
        })
        .collect();
    let avisos = hallazgos.len() - graves.len();
    const MAXIMO: usize = 100;
    let mut por_crate: BTreeMap<String, usize> = BTreeMap::new();
    let mut por_clase: BTreeMap<&str, usize> = BTreeMap::new();
    for h in &hallazgos {
        *por_crate.entry(grupo_de(&h.fichero)).or_insert(0) += 1;
        *por_clase.entry(h.clase).or_insert(0) += 1;
    }
    println!("::notice::desglose por grupo (los mas pendientes primero):");
    let mut grupos: Vec<(&String, &usize)> = por_crate.iter().collect();
    grupos.sort_by(|a, b| b.1.cmp(a.1));
    for (g, n) in grupos.iter().take(20) {
        println!("::notice::  {:<28} {:>6}", g, n);
    }
    for (c, n) in &por_clase {
        println!("::notice::clase {}: {}", c, n);
    }
    for h in hallazgos.iter() {
        let nivel = if (h.clase == "idioma" || h.clase == "britanico") && !bloquea_idioma {
            "warning"
        } else {
            "error"
        };
        println!(
            "::{} file={}::{} (linea {}): {}",
            nivel, h.fichero, h.clase, h.linea, h.detalle
        );
    }
    let _ = MAXIMO;
    println!(
        "::notice::{} hallazgo(s) ({} grave(s), {} aviso(s)) · {} fichero(s) · {} comentario(s) revisados · idioma del proyecto: {}",
        hallazgos.len(),
        graves.len(),
        avisos,
        n_ficheros,
        n_comentarios,
        idioma
    );
    if solo_informa {
        return ExitCode::SUCCESS;
    }
    // Ratchet check against `tools/idioma-techo.txt` (only when scanning the
    // full repository, never for partial `--fichero` / `--crate` runs).
    if !parcial {
        if let Some((subidas, bajar)) = comprobar_ratchet_idioma(&raiz, &por_clase) {
            for (clase, techo, real) in &subidas {
                println!(
                    "::error::RATCHET DEL IDIOMA ROTO: {} tiene {} y su techo es {} (el idioma solo puede bajar)",
                    clase, real, techo
                );
            }
            for (clase, techo, real) in &bajar {
                println!(
                    "::warning::{}: {} de {} → baja el techo en tools/idioma-techo.txt",
                    clase, real, techo
                );
            }
            if !subidas.is_empty() {
                return ExitCode::from(1);
            }
        }
    }
    if graves.is_empty() {
        println!(
            "IDIOMA DEL PROYECTO: {} comentario(s) en español todavia (aviso, no bloquea)",
            avisos
        );
        return ExitCode::SUCCESS;
    }
    println!(
        "IDIOMA ROTO en {} fichero(s) - el idioma del proyecto es {}",
        {
            let mut s: BTreeSet<&str> = BTreeSet::new();
            for h in &graves {
                s.insert(h.fichero.as_str());
            }
            s.len()
        },
        idioma
    );
    ExitCode::from(1)
}

/// Returns the reporting group (crate or top-level area) for a relative path.
fn grupo_de(fichero: &str) -> String {
    let partes: Vec<&str> = fichero.split('/').collect();
    match partes.as_slice() {
        ["crates", c, ..] => format!("crates/{}", c),
        ["rust-core", "src", m, ..] => format!("rust-core/src/{} (módulo)", m),
        ["rust-core", "src", ..] => "rust-core/src (raíz)".to_string(),
        [raiz, ..] => (*raiz).to_string(),
        [] => "(raíz)".to_string(),
    }
}

/// Checks current language finding counts against `tools/idioma-techo.txt`.
///
/// Returns `(regressions, lowerable)`: classes exceeding their ceiling (error)
/// and classes strictly below their ceiling (warning to lower the ceiling).
fn comprobar_ratchet_idioma(
    raiz: &Path,
    por_clase: &BTreeMap<&str, usize>,
) -> Option<(Vec<(String, usize, usize)>, Vec<(String, usize, usize)>)> {
    let ruta = raiz.join("tools").join("idioma-techo.txt");
    let texto = fs::read_to_string(&ruta).ok()?;
    let mut subidas = Vec::new();
    let mut bajar = Vec::new();
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let mut it = l.split('|');
        let clase = it.next()?.trim().to_string();
        let techo: usize = it.next()?.trim().parse().ok()?;
        let real = por_clase.get(clase.as_str()).copied().unwrap_or(0);
        if real > techo {
            subidas.push((clase, techo, real));
        } else if real < techo {
            bajar.push((clase, techo, real));
        }
    }
    Some((subidas, bajar))
}

// / Validates the i18n catalogs: the same keys as the base and the same
/// placeholders.
fn validar_catalogos(raiz: &Path) -> ExitCode {
    let dir = raiz.join("i18n");
    if !dir.is_dir() {
        println!("::notice::no hay directorio i18n: gate de catalogos omitido");
        return ExitCode::SUCCESS;
    }
    let base = dir.join("en.json");
    let Ok(texto) = fs::read_to_string(&base) else {
        println!("::error::no existe i18n/en.json (el idioma base)");
        return ExitCode::from(1);
    };
    let cat_base = match lang::parsear_catalogo(&texto) {
        Ok(c) => c,
        Err(e) => {
            println!("::error file=i18n/en.json::{}", e);
            return ExitCode::from(1);
        }
    };
    let mut errores = 0usize;
    let mut locales = Vec::new();
    if let Ok(entradas) = fs::read_dir(&dir) {
        for e in entradas.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            if p.file_name().and_then(|x| x.to_str()) == Some("en.json") {
                continue;
            }
            locales.push(p);
        }
    }
    locales.sort();
    for p in &locales {
        let nombre = p.file_name().and_then(|x| x.to_str()).unwrap_or("?");
        let texto = match fs::read_to_string(p) {
            Ok(t) => t,
            Err(e) => {
                println!("::error file=i18n/{}::{}", nombre, e);
                errores += 1;
                continue;
            }
        };
        let cat = match lang::parsear_catalogo(&texto) {
            Ok(c) => c,
            Err(e) => {
                println!("::error file=i18n/{}::{}", nombre, e);
                errores += 1;
                continue;
            }
        };
        let d = lang::comparar_catalogos(&cat_base, &cat);
        for k in &d.faltan {
            println!("::error file=i18n/{}::falta la clave {:?}", nombre, k);
            errores += 1;
        }
        for k in &d.sobran {
            println!(
                "::error file=i18n/{}::la clave {:?} no existe en en.json",
                nombre, k
            );
            errores += 1;
        }
        for (k, hb, hd) in &d.huecos_distintos {
            println!(
                "::error file=i18n/{}::la clave {:?} tiene huecos distintos: base {:?} vs destino {:?}",
                nombre, k, hb, hd
            );
            errores += 1;
        }
        println!(
            "::notice::i18n/{}: {} clave(s) · {} falta(s)",
            nombre,
            cat.len(),
            d.faltan.len()
        );
    }
    println!(
        "::notice::catalogos i18n: {} base · {} locale(s) · {} error(es)",
        cat_base.len(),
        locales.len(),
        errores
    );
    // The keys the CODE uses have to exist in the base catalog.
    errores += validar_claves_usadas(raiz, &cat_base);
    if errores > 0 {
        println!("CATALOGOS i18n ROTOS: {} error(es)", errores);
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

// / The i18n keys that the code uses have to exist in the base catalog.
///
/// Without this, a `t("routes.get.api.v2.nuevo")` with a typo becomes the key
// / itself on screen (the text never shows) and nobody notices.
fn validar_claves_usadas(raiz: &Path, cat_base: &lang::Catalogo) -> usize {
    let mut errores = 0usize;
    let mut n_claves = 0usize;
    let mut n_ficheros = 0usize;
    for f in recorrer(raiz) {
        if f.extension().and_then(|x| x.to_str()) != Some("rs") {
            continue;
        }
        let Ok(txt) = fs::read_to_string(&f) else {
            continue;
        };
        n_ficheros += 1;
        for (n, clave) in lang::claves_i18n(&txt) {
            n_claves += 1;
            if !cat_base.contains_key(&clave) {
                println!(
                    "::error file={}::la clave i18n {:?} no existe en i18n/en.json (linea {})",
                    rel(raiz, &f),
                    clave,
                    n
                );
                errores += 1;
            }
        }
    }
    println!(
        "::notice::claves i18n en el codigo: {} revisada(s) en {} fichero(s) · {} error(es)",
        n_claves, n_ficheros, errores
    );
    errores
}
