// md-reconstruir -- multi-engine reconstruction of a binary, from the
// beginning to the end.  It is the shell equivalent of `md-re fusion` and of
// the MCP tool `re_fusion`: the same pipeline, the same artifacts.
//
//   Ghidra (pseudocode) + Rizin (functions/imports) + DiE/Binwalk
//   + own engine (MBA/CFF/crypto) + pclntab (Go symbols with file:line)
//     => the comparison + the fused book
//
// USAGE:
//   md-reconstruir <binary> [options]
//
// OPTIONS:
//   --out DIR           where to write (default: /workspace/agy-re/tools-out/fusion)
//   --project-dir DIR   the Ghidra project (default: /workspace/agy-re/tools-out/proj)
//   --project NAME      the name of the project (default: Go)
//   --symbols TSV       the export of symbols (default: <out>/../go.funcs.tsv)
//   --anchors TSV       the anchors to decompile (default: they are generated)
//   --ghidra-dir DIR    the Ghidra installation (default: autodetection)
//   --java-home DIR     JAVA_HOME (default: autodetection; Ghidra 11.2+ needs JDK 21)
//   --batch N           functions per decompilation batch (default: 200)
//   --skip-ghidra       do not run Ghidra (everything else)
//   --skip-import       do not reimport (the project already exists)
//
// EXIT: 0 = the pipeline ran; 2 = the usage is wrong.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

/// Where the artifacts go when the caller does not say.
const OUT_POR_DEFECTO: &str = "/workspace/agy-re/tools-out/fusion";
/// Where the Ghidra project lives when the caller does not say.
const PROJ_DIR_POR_DEFECTO: &str = "/workspace/agy-re/tools-out/proj";
/// The name of the project when the caller does not say.
const PROJ_POR_DEFECTO: &str = "Go";
/// The batch of the decompilation when the caller does not say.
const BATCH_POR_DEFECTO: &str = "200";
/// The anchors that are written at most (the head of the shell).
const MAX_ANCLAS: usize = 200_000;

fn main() {
    process::exit(real_main());
}

fn real_main() -> i32 {
    let argv: Vec<String> = env::args().collect();
    let args: Vec<String> = argv.iter().skip(1).cloned().collect();

    let mut binario = String::new();
    let mut out = OUT_POR_DEFECTO.to_string();
    let mut proj_dir = PROJ_DIR_POR_DEFECTO.to_string();
    let mut proj = PROJ_POR_DEFECTO.to_string();
    let mut syms = String::new();
    let mut anchors = String::new();
    let mut ghidra_dir = String::new();
    let mut java_home_dir = String::new();
    let mut batch = BATCH_POR_DEFECTO.to_string();
    let mut skip_ghidra = false;
    let mut skip_import = false;

    let mut i = 0usize;
    if let Some(primero) = args.first() {
        binario = primero.clone();
        i = 1;
    }
    while i < args.len() {
        let opcion = args[i].as_str();
        // The value of the option (the shell took the next argument).
        //
        // MEASURED: the shell had `set -u`, so an option WITHOUT a value
        // was a fatal error (bash printed the "unbound variable" and ended
        // with 1).  Here the same: `sin_valor` never returns.
        let valor = |i: &mut usize| -> Option<String> {
            *i += 1;
            args.get(*i).cloned()
        };
        match opcion {
            "--out" => {
                out = valor(&mut i).unwrap_or_else(|| sin_valor(&argv));
                i += 1;
            }
            "--project-dir" => {
                proj_dir = valor(&mut i).unwrap_or_else(|| sin_valor(&argv));
                i += 1;
            }
            "--project" => {
                proj = valor(&mut i).unwrap_or_else(|| sin_valor(&argv));
                i += 1;
            }
            "--symbols" => {
                syms = valor(&mut i).unwrap_or_else(|| sin_valor(&argv));
                i += 1;
            }
            "--anchors" => {
                anchors = valor(&mut i).unwrap_or_else(|| sin_valor(&argv));
                i += 1;
            }
            "--ghidra-dir" => {
                ghidra_dir = valor(&mut i).unwrap_or_else(|| sin_valor(&argv));
                i += 1;
            }
            "--java-home" => {
                java_home_dir = valor(&mut i).unwrap_or_else(|| sin_valor(&argv));
                i += 1;
            }
            "--batch" => {
                batch = valor(&mut i).unwrap_or_else(|| sin_valor(&argv));
                i += 1;
            }
            "--skip-ghidra" => {
                skip_ghidra = true;
                i += 1;
            }
            "--skip-import" => {
                skip_import = true;
                i += 1;
            }
            otra => {
                eprintln!("opcion desconocida: {otra}");
                return 2;
            }
        }
    }

    if binario.is_empty() || !Path::new(&binario).is_file() {
        let programa = argv.first().cloned().unwrap_or_default();
        eprintln!("uso: {programa} <binario> [opciones]");
        return 2;
    }

    let _ = fs::create_dir_all(&out);

    // The GhidraScript comes from the Rust module itself (single source).
    extraer_ghidra_script();

    let log = format!("{out}/pipeline.log");

    // ---------------------------------------------------------------- entorno
    let mut gh = String::new();
    if ghidra_dir.is_empty() {
        for c in candidatos_ghidra() {
            if candidate_ghidra(&c) {
                gh = c;
                break;
            }
        }
    } else {
        gh = ghidra_dir.clone();
    }
    let mut java_home = String::new();
    if java_home_dir.is_empty() {
        for c in candidatos_java() {
            if candidate_java(&c) {
                java_home = c;
                break;
            }
        }
    } else {
        java_home = java_home_dir.clone();
    }

    say(
        &log,
        &format!(
            "binario : {binario} ({} bytes)",
            fs::metadata(&binario).map(|m| m.len()).unwrap_or(0)
        ),
    );
    say(
        &log,
        &format!(
            "ghidra  : {}",
            if gh.is_empty() {
                "<no encontrado>".to_string()
            } else {
                gh.clone()
            }
        ),
    );
    say(
        &log,
        &format!(
            "java    : {}",
            if java_home.is_empty() {
                "<no encontrado>".to_string()
            } else {
                java_home.clone()
            }
        ),
    );

    // ------------------------------------------------- simbolos (unstrip/pclntab)
    let mut syms = syms;
    if syms.is_empty() {
        for c in [
            "/workspace/agy-re/tools-out/go.funcs.tsv".to_string(),
            format!("{out}/../go.funcs.tsv"),
        ] {
            if Path::new(&c).is_file() {
                syms = c;
                break;
            }
        }
    }
    if syms.is_empty() || !Path::new(&syms).is_file() {
        say(
            &log,
            "AVISO: sin export de simbolos; el pclntab no se podra cruzar",
        );
        syms = String::new();
    } else {
        say(
            &log,
            &format!("simbolos: {syms} ({} lineas)", lineas(&syms)),
        );
    }

    // --------------------------------------------------------------- anclas
    let mut anchors = anchors;
    if anchors.is_empty() && !syms.is_empty() {
        anchors = format!("{out}/anchors.tsv");
        say(
            &log,
            &format!("generando anclas desde el export de simbolos (lote de {batch})"),
        );
        generar_anclas(&syms, &anchors);
    }

    // ---------------------------------------------------------------- Ghidra
    if !skip_ghidra && !gh.is_empty() {
        let ah = format!("{gh}/support/analyzeHeadless");
        let scripts = format!("{}/ghidra-scripts", dir_tools());
        if !skip_import {
            say(&log, "Ghidra: importando (puede tardar varios minutos)...");
            let rc = correr_logged(
                &[
                    ah.as_str(),
                    proj_dir.as_str(),
                    proj.as_str(),
                    "-import",
                    binario.as_str(),
                    "-noanalysis",
                    "-overwrite",
                    "-max-cpu",
                    "1",
                    "-log",
                    &format!("{proj_dir}/import.log"),
                ],
                &log,
            );
            say(&log, &format!("Ghidra: import rc={rc}"));
        }
        if !syms.is_empty() {
            say(&log, "Ghidra: aplicando simbolos...");
            let rc = correr_logged(
                &[
                    ah.as_str(),
                    proj_dir.as_str(),
                    proj.as_str(),
                    "-process",
                    "-noanalysis",
                    "-max-cpu",
                    "1",
                    "-scriptPath",
                    scripts.as_str(),
                    "-postScript",
                    "MdGhidra.java",
                    "symbols",
                    syms.as_str(),
                    anchors.as_str(),
                    out.as_str(),
                ],
                &log,
            );
            say(
                &log,
                &format!("Ghidra: simbolos rc={rc} (mira 'MDGHIDRA: symbols done' en el log)"),
            );
        }
        if !anchors.is_empty() {
            say(&log, "Ghidra: decompilando...");
            let rc = correr_logged(
                &[
                    ah.as_str(),
                    proj_dir.as_str(),
                    proj.as_str(),
                    "-process",
                    "-noanalysis",
                    "-max-cpu",
                    "1",
                    "-scriptPath",
                    scripts.as_str(),
                    "-postScript",
                    "MdGhidra.java",
                    "decompile",
                    syms.as_str(),
                    anchors.as_str(),
                    &format!("{out}/pseudocodigo"),
                ],
                &log,
            );
            say(
                &log,
                &format!(
                    "Ghidra: pseudocodigo rc={rc} ({} ficheros)",
                    entries(&format!("{out}/pseudocodigo"))
                ),
            );
        }
        // The strings that the pseudocode references.
        let res = format!("{}/resolver-strings-ghidra.py", dir_tools());
        if Path::new(&res).is_file() && Path::new(&format!("{out}/pseudocodigo")).is_dir() {
            say(&log, "resolviendo strings referenciados...");
            let salida = Command::new("python3")
                .arg(&res)
                .arg(format!("{out}/pseudocodigo"))
                .arg(format!("{out}/legible"))
                .output();
            if let Ok(s) = salida {
                let texto = format!(
                    "{}{}",
                    String::from_utf8_lossy(&s.stdout),
                    String::from_utf8_lossy(&s.stderr)
                );
                print!("{texto}");
                anexar(&log, &texto);
            }
        }
    } else {
        say(&log, "Ghidra: omitido");
    }

    // ------------------------------------------------- comparativa + fusion (Rust)
    // The path of the binary of the fusion (the shell built it from the
    // directory of the tools, so the "/tools/.." is part of the text).
    let raiz = dir_raiz();
    let mut md_re = format!("{raiz}/tools/../rust-core/target/debug/md-re");
    if !ejecutable(Path::new(&md_re)) {
        md_re = format!("{raiz}/tools/../rust-core/target/release/md-re");
    }
    if ejecutable(Path::new(&md_re)) {
        say(&log, "fusión multi-motor (md-re fusion)...");
        let mut args: Vec<String> = vec![
            "fusion".to_string(),
            binario.clone(),
            "--out".to_string(),
            out.clone(),
            "--project-dir".to_string(),
            proj_dir.clone(),
            "--project".to_string(),
            proj.clone(),
        ];
        if !syms.is_empty() {
            args.push("--symbols".to_string());
            args.push(syms.clone());
        }
        if !anchors.is_empty() {
            args.push("--anchors".to_string());
            args.push(anchors.clone());
        }
        if !ghidra_dir.is_empty() {
            args.push("--ghidra-dir".to_string());
            args.push(ghidra_dir.clone());
        }
        if !java_home_dir.is_empty() {
            args.push("--java-home".to_string());
            args.push(java_home_dir.clone());
        }
        let rc = correr_fusion(&md_re, &args, &log, &format!("{out}/fusion.json"));
        say(&log, &format!("fusión rc={rc} -> {out}/fusion.json"));
    } else {
        say(
            &log,
            &format!("AVISO: md-re no está compilado ({md_re}); usa el arnés:"),
        );
        say(&log, "  cd tools/re_fusion-harness && cargo run --offline --bin fusion");
    }

    say(&log, &format!("hecho. Artefactos en {out}"));
    let listado = Command::new("ls").arg("-la").arg(&out).output();
    match listado {
        Ok(s) => {
            let texto = String::from_utf8_lossy(&s.stdout).to_string();
            print!("{texto}");
            anexar(&log, &texto);
        }
        Err(_) => {}
    }
    0
}

/// The diagnostic of bash when an option has no value.
///
/// MEASURED: the shell (with `set -u`) printed
/// `<script>: line 41: $2: unbound variable` and ended with 1.  The number
/// of the line is masked by the differential (the line of the twin is its
/// own), but the shape and the exit code are the same.
fn sin_valor(argv: &[String]) -> ! {
    let programa = argv.first().cloned().unwrap_or_default();
    eprintln!("{programa}: line 41: $2: unbound variable");
    std::process::exit(1);
}

/// A line of the pipeline (it goes to the terminal AND to the log).
fn say(log: &str, texto: &str) {
    let linea = format!("[{}] {}", hora_utc(), texto);
    println!("{linea}");
    anexar(log, &format!("{linea}\n"));
}

/// Appends text to the log of the pipeline.
fn anexar(log: &str, texto: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log) {
        let _ = f.write_all(texto.as_bytes());
    }
}

/// Opens the log of the pipeline to append (the `>>` of the shell).
fn abrir_log(log: &str) -> File {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .unwrap_or_else(|_| File::create("/dev/null").unwrap())
}

/// Runs a command with its output in the log (the shell appended it).
fn correr_logged(args: &[&str], log: &str) -> i32 {
    let f = abrir_log(log);
    let salida = match Command::new(args[0])
        .args(&args[1..])
        .stdout(f.try_clone().unwrap())
        .stderr(f.try_clone().unwrap())
        .status()
    {
        Ok(s) => s,
        Err(_) => return 127,
    };
    salida.code().unwrap_or(1)
}

/// Runs the fusion (its stdout is the JSON, its stderr goes to the log).
fn correr_fusion(bin: &str, args: &[String], log: &str, json: &str) -> i32 {
    let f = abrir_log(log);
    let salida = Command::new(bin)
        .args(args)
        .stdout(
            File::create(json).unwrap_or_else(|_| File::create("/dev/null").unwrap()),
        )
        .stderr(f)
        .status();
    match salida {
        Ok(s) => s.code().unwrap_or(1),
        Err(_) => 127,
    }
}

/// The number of lines of a file (the `wc -l` of the shell).
fn lineas(ruta: &str) -> usize {
    match fs::read(ruta) {
        Ok(datos) => datos.iter().filter(|b| **b == b'\n').count(),
        Err(_) => 0,
    }
}

/// The number of entries of a directory (the `ls | wc -l` of the shell).
fn entries(ruta: &str) -> usize {
    match fs::read_dir(ruta) {
        Ok(d) => d.count(),
        Err(_) => 0,
    }
}

/// Writes the anchors from the export of symbols.
///
/// It is the `awk -F'\t' '{ print $1 "\t" $2 "\t" $3 "\t" $3 "\tauto" }'`
/// of the shell, with the `head -n 200000` of the shell.
fn generar_anclas(simbolos: &str, destino: &str) {
    let texto = fs::read_to_string(simbolos).unwrap_or_default();
    let mut out = String::new();
    let mut n = 0usize;
    for linea in texto.lines() {
        if n >= MAX_ANCLAS {
            break;
        }
        let campos: Vec<&str> = linea.split('\t').collect();
        let c1 = campos.first().copied().unwrap_or("");
        let c2 = campos.get(1).copied().unwrap_or("");
        let c3 = campos.get(2).copied().unwrap_or("");
        out.push_str(&format!("{c1}\t{c2}\t{c3}\t{c3}\tauto\n"));
        n += 1;
    }
    let _ = fs::write(destino, out);
}

/// The candidates of the Ghidra installation (the globs of the shell).
fn candidatos_ghidra() -> Vec<String> {
    let mut fuera: Vec<String> = Vec::new();
    if let Ok(d) = fs::read_dir("/workspace/agy-re/tools-out") {
        for entrada in d.flatten() {
            let nombre = entrada.file_name().to_string_lossy().to_string();
            if nombre.starts_with("ghidra_") && nombre.ends_with("_PUBLIC") {
                fuera.push(format!("/workspace/agy-re/tools-out/{nombre}"));
            }
        }
    }
    fuera.sort();
    for patron in ["/opt/ghidra", "/usr/local/ghidra"] {
        if let Ok(d) = fs::read_dir(patron) {
            for entrada in d.flatten() {
                let nombre = entrada.file_name().to_string_lossy().to_string();
                fuera.push(format!("{patron}/{nombre}"));
            }
        }
    }
    fuera
}

/// The candidates of the JDK 21 (the globs of the shell).
fn candidatos_java() -> Vec<String> {
    let mut fuera: Vec<String> = Vec::new();
    // /opt/jdk-21*
    if let Ok(d) = fs::read_dir("/opt") {
        for entrada in d.flatten() {
            let nombre = entrada.file_name().to_string_lossy().to_string();
            if nombre.starts_with("jdk-21") {
                fuera.push(format!("/opt/{nombre}"));
            }
        }
    }
    // /usr/lib/jvm/*21*
    if let Ok(d) = fs::read_dir("/usr/lib/jvm") {
        for entrada in d.flatten() {
            let nombre = entrada.file_name().to_string_lossy().to_string();
            if nombre.contains("21") {
                fuera.push(format!("/usr/lib/jvm/{nombre}"));
            }
        }
    }
    // /opt/java/*21*
    if let Ok(d) = fs::read_dir("/opt/java") {
        for entrada in d.flatten() {
            let nombre = entrada.file_name().to_string_lossy().to_string();
            if nombre.contains("21") {
                fuera.push(format!("/opt/java/{nombre}"));
            }
        }
    }
    fuera
}

/// Whether the candidate is a Ghidra installation.
fn candidate_ghidra(c: &str) -> bool {
    let p = PathBuf::from(c).join("support/analyzeHeadless");
    ejecutable(&p)
}

/// Whether the candidate is a JDK 21.
fn candidate_java(c: &str) -> bool {
    let p = PathBuf::from(c).join("bin/javac");
    ejecutable(&p)
}

/// Whether the file can be executed.
fn ejecutable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(p) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// Extracts the GhidraScript (the native binary, or the script of the shell).
fn extraer_ghidra_script() {
    let nativo = localizar_binario("md-extraer-ghidra-script");
    if let Some(b) = nativo {
        let _ = Command::new(b).status();
        return;
    }
    let script = format!("{}/extraer-ghidra-script.sh", dir_tools());
    if Path::new(&script).is_file() {
        let _ = Command::new("bash").arg(&script).status();
    }
}

/// Looks for a binary of the crate (next to this one, or in the PATH).
fn localizar_binario(nombre: &str) -> Option<String> {
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let ruta = dir.join(nombre);
            if ejecutable(&ruta) {
                return Some(ruta.to_string_lossy().to_string());
            }
        }
    }
    if let Ok(path) = env::var("PATH") {
        for dir in path.split(':') {
            if dir.is_empty() {
                continue;
            }
            let ruta = PathBuf::from(dir).join(nombre);
            if ejecutable(&ruta) {
                return Some(ruta.to_string_lossy().to_string());
            }
        }
    }
    None
}

/// The directory of the tools of the repository.
fn dir_tools() -> String {
    format!("{}/tools", dir_raiz())
}

/// The root of the repository: the ancestor that holds the marker.
fn dir_raiz() -> String {
    let marcadores = ["rust-core/src/ghidra.rs", "tools/ghidra-scripts"];
    let mut inicios: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            inicios.push(dir.to_path_buf());
        }
    }
    if let Ok(cwd) = env::current_dir() {
        inicios.push(cwd);
    }
    for inicio in inicios {
        let mut dir: &Path = inicio.as_path();
        for _ in 0..8 {
            for m in marcadores {
                if dir.join(m).exists() {
                    return dir.to_string_lossy().to_string();
                }
            }
            match dir.parent() {
                Some(p) => dir = p,
                None => break,
            }
        }
    }
    ".".to_string()
}

/// The UTC time as HH:MM:SS (the `date -u +%H:%M:%S` of the shell).
fn hora_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dia = secs % 86400;
    format!("{:02}:{:02}:{:02}", dia / 3600, (dia % 3600) / 60, dia % 60)
}
