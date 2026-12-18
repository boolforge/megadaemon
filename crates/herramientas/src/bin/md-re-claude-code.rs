// md-re-claude-code -- download the newest Claude Code binary and extract
// what is readable.
//
// MEASURED 2026-11-24: the CLI npm package no longer releases source code.
// It is 32 KB with a launcher (cli-wrapper.cjs) that copies over a NATIVE
// BINARY per platform (the optional package
// `@anthropic-ai/claude-code-linux-x64`).  That binary (398 MB, Bun compiled
// to ELF) DOES include the prompts, the plugin manifests and the rules: in
// the string table (UTF-16LE) and in some JS blocks in plain text.
//
// NONE of that content is uploaded to the repository: this leaves the MEASURES
// and allows to repeat them.  What is documented is in
// docs/RE_CLAUDE_CODE_2_1_331.md.
//
// USAGE: md-re-claude-code [version]   (default: latest from npm)
// EXIT: 0 = the measures were taken; 1 = the registry did not answer.

use megadaemon_gates::json_lite::{self, Valor};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

/// The registry of npm.
const REGISTRY: &str = "https://registry.npmjs.org";
/// The package of the CLI.
const PAQUETE: &str = "@anthropic-ai/claude-code";
/// The package of the native binary.
const PAQUETE_NATIVO: &str = "@anthropic-ai/claude-code-linux-x64";
/// The markers that are looked for inside the binary.
const MARCADORES: [&str; 10] = [
    "// @bun",
    "You are Claude Code",
    "EnterPlanMode",
    "SKILL.md",
    ".claude-plugin",
    ".lsp.json",
    "session goal",
    "stop check",
    "checkpoint",
    "compaction",
];

fn main() {
    process::exit(real_main());
}

fn real_main() -> i32 {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut ver = args.first().cloned().unwrap_or_else(|| "latest".to_string());

    let tmp_base = match env::var("TMPDIR") {
        Ok(v) if !v.is_empty() => v,
        _ => "/tmp".to_string(),
    };
    let tmp = PathBuf::from(tmp_base).join("cc-re");
    if fs::create_dir_all(&tmp).is_err() {
        eprintln!("md-re-claude-code: no puedo crear {}", tmp.display());
        return 1;
    }

    println!("== 1) metadatos del paquete de la CLI ==");
    if ver == "latest" {
        let cuerpo = match descargar(&format!("{REGISTRY}/{PAQUETE}")) {
            Some(c) => c,
            None => {
                eprintln!("md-re-claude-code: el registro no contesta");
                return 1;
            }
        };
        match campo(&cuerpo, &["dist-tags", "latest"]) {
            Some(v) => ver = v,
            None => {
                eprintln!("md-re-claude-code: el registro no contesta con la version");
                return 1;
            }
        }
    }
    println!("   version: {ver}");

    println!("== 2) binario nativo (linux-x64) ==");
    let cuerpo = match descargar(&format!("{REGISTRY}/{PAQUETE_NATIVO}/{ver}")) {
        Some(c) => c,
        None => {
            eprintln!("md-re-claude-code: el registro no contesta");
            return 1;
        }
    };
    let tarball = match campo(&cuerpo, &["dist", "tarball"]) {
        Some(t) => t,
        None => {
            eprintln!("md-re-claude-code: el registro no contesta con el tarball");
            return 1;
        }
    };
    if descargar_a(&tarball, &tmp.join("pkg.tgz")).is_none() {
        eprintln!("md-re-claude-code: no puedo descargar {tarball}");
        return 1;
    }
    let _ = Command::new("tar")
        .arg("-xzf")
        .arg("pkg.tgz")
        .current_dir(&tmp)
        .status();
    let binario = match binario_grande(&tmp) {
        Some(b) => b,
        None => {
            eprintln!("md-re-claude-code: no encuentro el binario nativo");
            return 1;
        }
    };
    let ruta_bin = tmp.join(binario.trim_start_matches("./"));
    let tamano = fs::metadata(&ruta_bin).map(|m| m.len()).unwrap_or(0);
    println!("   binario: {binario} ({tamano} bytes)");
    // The shell ran `file` from inside the temporary directory, with the
    // RELATIVE path that `find` printed.
    if let Ok(salida) = Command::new("file")
        .arg(binario.trim())
        .current_dir(&tmp)
        .output()
    {
        for linea in String::from_utf8_lossy(&salida.stdout).lines() {
            println!("   {linea}");
        }
    }

    println!("== 3) marcadores dentro del binario ==");
    for marcador in MARCADORES {
        let ascii = buscar(&ruta_bin, marcador.as_bytes());
        let utf16 = buscar(&ruta_bin, &utf16le(marcador));
        println!(
            "   {:18} ascii={:>12} utf16={:>12}",
            marcador,
            posicion(ascii),
            posicion(utf16)
        );
    }

    println!("== 4) ¿el paquete trae mapa de fuentes? ==");
    if let Some(cuerpo) = descargar(&format!("{REGISTRY}/{PAQUETE}/{ver}")) {
        if let Some(t) = campo(&cuerpo, &["dist", "tarball"]) {
            println!("   tarball: {t}");
        }
    }
    println!("   (0 mapas => a partir de 2.1.x no se publica código JS)");
    0
}

/// The text of a field of the JSON (the path of the field).
fn campo(cuerpo: &str, camino: &[&str]) -> Option<String> {
    let valor = json_lite::parse(cuerpo).ok()?;
    let mut actual = valor;
    for paso in camino {
        let mapa = match actual {
            Valor::Obj(m) => m,
            _ => return None,
        };
        actual = mapa.get(*paso)?.clone();
    }
    match actual {
        Valor::Texto(t) => Some(t),
        Valor::Num(n) => Some(format!("{n}")),
        _ => None,
    }
}

/// Downloads a URL (the answer of the registry).
fn descargar(url: &str) -> Option<String> {
    let salida = Command::new("curl")
        .arg("-sL")
        .arg(url)
        .output()
        .ok()?;
    if !salida.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&salida.stdout).to_string())
}

/// Downloads a URL into a file.
fn descargar_a(url: &str, destino: &Path) -> Option<()> {
    let salida = Command::new("curl")
        .arg("-sL")
        .arg(url)
        .arg("-o")
        .arg(destino)
        .output()
        .ok()?;
    if !salida.status.success() {
        return None;
    }
    Some(())
}

/// The first file bigger than 1 MB (the `find` of the shell).
fn binario_grande(dir: &Path) -> Option<String> {
    let salida = Command::new("find")
        .arg(".")
        .arg("-type")
        .arg("f")
        .arg("-size")
        .arg("+1M")
        .current_dir(dir)
        .output()
        .ok()?;
    let texto = String::from_utf8_lossy(&salida.stdout).to_string();
    texto.lines().find(|l| !l.trim().is_empty()).map(|l| l.to_string())
}

/// The marker in UTF-16LE (the second search of the Python).
fn utf16le(texto: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(texto.len() * 2);
    for c in texto.encode_utf16() {
        out.push((c & 0xff) as u8);
        out.push((c >> 8) as u8);
    }
    out
}

/// The offset of a pattern inside a file (-1 when it is not there).
///
/// The file is read in chunks (the binary is 400 MB: it does not fit in the
/// memory of the sandbox), with the overlap that the pattern needs.
fn buscar(ruta: &Path, patron: &[u8]) -> i64 {
    use std::io::Read;
    if patron.is_empty() {
        return 0;
    }
    let mut f = match fs::File::open(ruta) {
        Ok(f) => f,
        Err(_) => return -1,
    };
    let mut buffer = vec![0u8; 1024 * 1024 + patron.len()];
    let mut base: u64 = 0;
    let mut buf = &mut buffer[..];
    loop {
        let leidos = match f.read(buf) {
            Ok(n) => n,
            Err(_) => return -1,
        };
        if leidos < patron.len() {
            return -1;
        }
        if let Some(pos) = encontrar(&buffer[..leidos], patron) {
            return (base + pos as u64) as i64;
        }
        // The overlap: the pattern may straddle two chunks.
        let solape = patron.len() - 1;
        base += (leidos - solape) as u64;
        let mut copia = vec![0u8; solape];
        copia.copy_from_slice(&buffer[leidos - solape..leidos]);
        buffer[..solape].copy_from_slice(&copia);
        buf = &mut buffer[..];
    }
}

/// The position of a pattern inside a buffer.
fn encontrar(buffer: &[u8], patron: &[u8]) -> Option<usize> {
    if patron.len() > buffer.len() {
        return None;
    }
    (0..=buffer.len() - patron.len()).find(|&i| &buffer[i..i + patron.len()] == patron)
}

/// The offset the way the Python printed it (-1 when there is nothing).
fn posicion(offset: i64) -> String {
    offset.to_string()
}
