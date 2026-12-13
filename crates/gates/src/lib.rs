// ! The gates of MegaDaemon, as a LIBRARY.
//!
//! WHY A SEPARATE CRATE (and not a module of `rust-core`)
//! -------------------------------------------------------
// ! The gates run BEFORE the big crate compiles: they are the thing that
// ! catches the mistakes in seconds instead of 20 minutes later.  So they live
// ! in their own crate with NO dependencies: it builds in seconds, it needs no
// ! network and it cannot break because a dependency of the daemon changed.
//!
//! USAGE
//! -----
// !     md-gates lang [--catalog] [--informs] [--lang en] [--file
// !                   [--language-blocks]
//!
//! WHAT `lang` CHECKS
//! ------------------
// ! 1. **CJK / Hangul / Cyrillic** in the sources: they have no place in a
// !    Latin interface (MEASURED 2026-11-27: the UI of the boss showed
// !    Chinese characters inside a Spanish sentence).
// ! 2. **Mojibake**: UTF-8 read as Latin-1 (the accented characters come out
// !    as two strange glyphs): broken text.
// ! 3. **The language of the comments**: they go to the language of the
// !    project.  The detection is a PROFILE (a list of words), so a new
// !    language is a new profile and not a new "if spanish" in the code.
//! 4. **The i18n catalogs**: the same keys and the same `{...}` placeholders.
//! 5. **The keys the code uses** exist in `i18n/en.json`.

pub mod aprobacion_estado;
pub mod aprobaciones;
pub mod arnes;
pub mod autotest;
pub mod escapes;
pub mod estado;
pub mod higiene;
pub mod incertidumbre;
pub mod json_lite;
pub mod lang;
// The gate of English: how much of EVERY part of the project (code,
// documentation, configuration, web, logs, workflows) is not in American
// English.  It is what MegaDaemon and the CI use to measure the distance to
// the goal of 100% American English.
pub mod ingles;
pub mod lex;
pub mod medir;
pub mod mod_duplicados;
pub mod modulos;
pub mod plan_gate;
pub mod nativo;
pub mod propietario;
pub mod python_ratchet;
pub mod knobs;
pub mod sintaxis;
pub mod tests_vivos;
pub mod tipos;
pub mod ui;
pub mod ui_textos;
pub mod unsafe_gate;
pub mod yaml;
pub mod secretos;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// / A finding of the gate.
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
        "estado" => cmd_estado(&args[1..]),
        "ui-textos" => ui_textos::main(&args[1..], &raiz_repo()),
        "python" => python_ratchet::cmd(&args[1..], &raiz_repo()),
        "modulos" => modulos::cmd(&args[1..], &raiz_repo()),
        "higiene" => higiene::cmd(&args[1..], &raiz_repo()),
        "escapes" => escapes::cmd(&args[1..], &raiz_repo()),
        "knobs" => knobs::cmd(&args[1..], &raiz_repo()),
        "unsafe" => unsafe_gate::cmd(&args[1..], &raiz_repo()),
        "nativo" => nativo::cmd(&args[1..], &raiz_repo()),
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
    println!("md-gates lang [--catalogo] [--informa] [--lang en] [--fichero X] [--idioma-bloquea]");
    println!("md-gates estado [state|reference]   (el inventario y las reglas del arbol)");
    println!("md-gates ui-textos [--informa] [--self-test] [--fichero X]");
    println!("md-gates python [--medir] [--self-test]   (the ratchet of Python)");
    println!("md-gates modulos [dir] [--self-test]        (every module declaration resolves)");
    println!("md-gates higiene [dir]                    (nothing declared twice, nothing undeclared)");
    println!(
        "md-gates escapes [--update]                (the ratchet of the escapes of the dead code)"
    );
    println!(
        "md-gates knobs [--medir]                   (how many documented knobs are really read)"
    );
    println!("md-gates unsafe [--print|--update]        (the ratchet of the unsafe)");
    println!(
        "md-gates nativo                           (the meter and the gate of the nativization)"
    );
    println!(
        "md-gates arnes                           (no harness copies a module of the library)"
    );
    println!("md-gates tipos                           (the type bank of the frontier)");
    println!(
        "md-gates secretos                         (no credential-shaped literal in the tree)"
    );
    println!("md-gates propietario                     (document yes, copy no)");
    println!("md-gates ui                              (the static checks of the cockpit UI)");
    println!("md-gates sintaxis                        (every .rs is parsed with rustfmt)");
    println!("md-gates mod-duplicados [dir]         (no module declared twice at the same level)");
    println!("md-gates tests-vivos                      (no crate with its tests commented out)");
    println!("md-gates yaml <fichero.yml>...           (the linter of the workflows)");
    println!("md-gates lex [--check] [ruta...]         (what is CODE and what is TEXT)");
    println!("md-gates medir [--json|--tabla]           (the meters of the unsafe)");
    println!(
        "md-gates riesgo                          (the unwrap of production against the tests)"
    );
    println!(
        "md-gates self-test                       (a gate that always passes is a broken gate)"
    );
}

/// The root of the repository: it walks up until it finds `.git`.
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
        .to_string()
}

fn trunc(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n).collect();
    out.push('…');
    out
}

// / The files the gate walks.
fn patrones_fichero(p: &Path) -> bool {
    let s = p.to_string_lossy();
    let Some(ext) = p.extension().and_then(|x| x.to_str()) else {
        return false;
    };
    if s.contains("/target/") || s.contains("/.git/") || s.contains("/artifacts/") {
        return false;
    }
    if s.contains("/vendor/") || s.contains("/node_modules/") || s.contains("/docs/corpus/") {
        return false;
    }
    matches!(ext, "rs" | "py" | "sh" | "html" | "js" | "css" | "md")
}

// / Walks the repository and returns the files to check.
fn recorrer(raiz: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut pila = vec![raiz.to_path_buf()];
    let mut visits = 0usize;
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for e in entradas.flatten() {
            visits += 1;
            if visits > 200_000 {
                return out;
            }
            let p = e.path();
            let nombre = e.file_name().to_string_lossy().to_string();
            if nombre.starts_with('.') && nombre != "." {
                continue;
            }
            if p.is_dir() {
                match nombre.as_str() {
                    // MEASURED (2026-12-04): the material of THIRD PARTIES is
                    // not ours to translate (the RE corpus, its tooling and
                    // its sources): the same criterion as the syntax and
                    // Python gates.
                    "target" | "artifacts" | "vendor" | "node_modules" | "state" | "corpus"
                    | "daad" | "lto-decomp" | "reference" | "re_pipeline" | "core"
                    | "go-retool" => {
                        continue
                    }
                    _ => pila.push(p),
                }
                continue;
            }
            if patrones_fichero(&p) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

// / The files that may contain CJK / mojibake (the fixtures of the detectors,
// / the RE tooling that works with CJK strings and the documents that name
/// foreign projects).
///
/// The list is EXPLICIT and justified: `crates/gates/cjk-allowlist.txt`.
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
            "-h" | "--help" => {
                println!(
                    "md-gates lang [--informa] [--fichero X] [--lang en] [--catalogo] [--idioma-bloquea]"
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

    // 1) The i18n catalogs.
    if valida_catalogos {
        let rc = validar_catalogos(&raiz);
        if rc != ExitCode::SUCCESS {
            return rc;
        }
    }

    let objetivos: Vec<PathBuf> = if !ficheros.is_empty() {
        ficheros.iter().map(PathBuf::from).collect()
    } else {
        recorrer(&raiz)
    };

    // 2) CJK / mojibake: what the old gate did (and what has to keep being
    // done in ANY language).
    //
    // There are files where those characters ARE the work (the fixtures
    // of the detectors, the RE tooling that studies CJK strings, the
    // documents that name foreign projects): they are in the allowlist,
    // one by one, with a reason.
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
        // MEASURED (2026-12-04, the boss): "convert ALL to American
        // English". The gate only knew Spanish, so a British spelling
        // passed as English and the repository ended up with two Englishes.
        for (n, br, us) in lang::britanismos(&txt) {
            hallazgos.push(Hallazgo {
                fichero: rel_f.clone(),
                linea: n,
                clase: "britanico",
                detalle: format!("{} -> {} (American English)", br, us),
            });
        }
    }

    // 3) The language of the COMMENTS must be the language of the project.
    //
    // The comments go to the language of the code; the texts the boss
    // reads (strings) are product and are localized with the i18n
    // catalog, not with the gate.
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
            _ => lang::comentarios_hash(&txt),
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

    // MEASURED (2026-12-01): the repository is MID-MIGRATION (the comments of
    // the tools, the corpus and the old scripts are still in Spanish), so the
    // language findings are a WARNING with the count published: the
    // migration advances in batches and the progress has to be visible.  The
    // CJK/mojibake findings (corrupted text) and the catalogs BLOCK, because
    // Those are already clean.
    // MEASURED (2026-12-04): the Spanish comments AND the British spellings
    // are a WARNING with a RATCHET (the migration cannot go back, but a
    // batch that is still pending does not break the build); the CJK and
    // the mojibake (corrupted text) BLOCK, because those are already clean.
    let graves: Vec<&Hallazgo> = hallazgos
        .iter()
        .filter(|h| {
            (h.clase != "idioma" && h.clase != "britanico") || bloquea_idioma
        })
        .collect();
    let avisos = hallazgos.len() - graves.len();
    // MEASURED (2026-12-04, the boss): the gate printed the FIRST 100 findings
    // and said "and N more": with 22,000 findings that hid everything that
    // was not in the first hundred files.  Now it prints ALL of them (the
    // log is the record) and, before, a summary by crate so the migration can
    // be planned.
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
    // MEASURED (2026-12-04, the boss): "improve massively the gate".  a gate
    // that only counts does not force anything: the count has to be a
    // RATCHET.  The ceilings live in `tools/idioma-techo.txt` and can only
    // go DOWN: going above one is an ERROR (the migration cannot go back).
    if !ficheros.is_empty() {
        // Con `--fichero` se mide una parte: el ratchet no aplica.
    } else if let Some((subidas, bajar)) = comprobar_ratchet_idioma(&raiz, &por_clase) {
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

// / The group of a path: the crate or the area it belongs to.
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

/// The ratchet of the language: the ceilings of `tools/idioma-techo.txt`.
///
/// Returns `(subidas, bajar)`: the classes that went OVER their ceiling (an
// / error) and the ones that went under (a warning: the ceiling has to go
// / down with them).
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
