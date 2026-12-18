// md-extraer-ghidra-script -- extract the GhidraScript embedded in
// rust-core/src/ghidra.rs (MD_GHIDRA_SCRIPT) to
// tools/ghidra-scripts/MdGhidra.java.
//
// The ONLY SOURCE is the Rust module: the script used per line of commands
// is never desynchronized from the one that `md-ghidra` uses.
//
// EXIT: 0 = the Java file is up to date (written, or already identical);
// 1 = the script was not found in the module.

use std::fs;
use std::path::{Path, PathBuf};
use std::process;

fn main() {
    let codigo = real_main();
    process::exit(codigo);
}

fn real_main() -> i32 {
    let raiz = match repo_root("rust-core/src/ghidra.rs") {
        Some(r) => r,
        None => {
            eprintln!("md-extraer-ghidra-script: no encuentro la raiz del repositorio");
            return 1;
        }
    };
    let src = raiz.join("rust-core/src/ghidra.rs");
    let dir_dst = raiz.join("tools/ghidra-scripts");
    let dst = dir_dst.join("MdGhidra.java");
    if fs::create_dir_all(&dir_dst).is_err() {
        eprintln!(
            "md-extraer-ghidra-script: no puedo crear {}",
            dir_dst.display()
        );
        return 1;
    }

    let texto = match fs::read_to_string(&src) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("md-extraer-ghidra-script: {}: {}", src.display(), e);
            return 1;
        }
    };

    let java = match extraer_script(&texto) {
        Some(j) => j,
        None => {
            eprintln!("no encuentro MD_GHIDRA_SCRIPT en {}", src.display());
            return 1;
        }
    };

    let viejo = fs::read_to_string(&dst).ok();
    if viejo.as_deref() == Some(java.as_str()) {
        println!("sin cambios: {}", dst.display());
        return 0;
    }
    match fs::write(&dst, java.as_bytes()) {
        Ok(_) => {
            println!("escrito: {} {} bytes", dst.display(), java.chars().count());
            0
        }
        Err(e) => {
            eprintln!("md-extraer-ghidra-script: {}: {}", dst.display(), e);
            1
        }
    }
}

/// Extracts the body of the raw string of MD_GHIDRA_SCRIPT.
///
/// The Python of the script searched with
/// `MD_GHIDRA_SCRIPT[^=]*=\s*r#"(.*?)"#;` and, when that found nothing,
/// with `MD_GHIDRA_SCRIPT[^=]*=\s*r"(.*?)";` (both with DOTALL).
fn extraer_script(texto: &str) -> Option<String> {
    if let Some(cuerpo) = buscar(texto, "\"#;") {
        return Some(cuerpo);
    }
    buscar(texto, "\";")
}

/// Searches the raw string that follows the constant.
///
/// `cierre` is the sequence that closes the raw string ("\"#;" or "\";").
fn buscar(texto: &str, cierre: &str) -> Option<String> {
    let bytes = texto.as_bytes();
    let marcador = b"MD_GHIDRA_SCRIPT";
    let mut desde = 0usize;
    while let Some(pos) = encontrar(&bytes[marcador.len()..], marcador, desde) {
        let inicio_constante = pos + marcador.len();
        // `[^=]*`: the name of the constant up to the equal sign.
        let mut i = inicio_constante;
        while i < bytes.len() && bytes[i] != b'=' {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        i += 1;
        // `\s*`: the spaces between the equal sign and the raw string.
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        // `r#"` or `r"`.
        if bytes[i..].starts_with(b"r#\"") {
            let cuerpo = i + 3;
            let fin = match encontrar(&bytes[cuerpo..], cierre.as_bytes(), 0) {
                Some(f) => cuerpo + f,
                None => {
                    desde = inicio_constante;
                    continue;
                }
            };
            return Some(texto[cuerpo..fin].to_string());
        }
        if bytes[i..].starts_with(b"r\"") {
            let cuerpo = i + 2;
            let fin = match encontrar(&bytes[cuerpo..], cierre.as_bytes(), 0) {
                Some(f) => cuerpo + f,
                None => {
                    desde = inicio_constante;
                    continue;
                }
            };
            return Some(texto[cuerpo..fin].to_string());
        }
        desde = inicio_constante;
    }
    None
}

/// The position of `aguja` inside `pila` from `desde` onwards.
fn encontrar(pila: &[u8], aguja: &[u8], desde: usize) -> Option<usize> {
    if desde >= pila.len() || aguja.is_empty() || aguja.len() > pila.len() {
        return None;
    }
    (desde..=pila.len() - aguja.len()).find(|&i| &pila[i..i + aguja.len()] == aguja)
}

/// The root of the repository: the ancestor that holds the marker.
fn repo_root(marcador: &str) -> Option<PathBuf> {
    let mut inicios: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            inicios.push(dir.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        inicios.push(cwd);
    }
    for inicio in inicios {
        let mut dir: &Path = inicio.as_path();
        for _ in 0..8 {
            if dir.join(marcador).exists() {
                return Some(dir.to_path_buf());
            }
            match dir.parent() {
                Some(p) => dir = p,
                None => break,
            }
        }
    }
    None
}
