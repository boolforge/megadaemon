//! md-agente-entrega -- the delivery of a block of work from an AGENT to root.
//!
//! WHAT IT REPLACES
//! ----------------
//! `tools/agente-entrega.sh` (30 lines of shell) with the SAME arguments, the
//! SAME text and the SAME files written.
//!
//! THE FLEET PROTOCOL (2026-11-22, see docs/PROTOCOLO_FLOCKA.md)
//! ---------------------------------------------------------------
//! 1. The agent works on HIS branch (never main) and HIS worktree.
//! 2. Commit in SMALL blocks (each file/function = one commit).
//! 3. DOES NOT compile, DOES NOT test, DOES NOT push to main: root does it
//!    (the sandbox is 3 GB and parallel builds die from OOM).
//! 4. Publish the SHA and the affected files in docs/COORDINATION.md.
//!
//! USE: md-agente-entrega "<message>" [file...]

use megadaemon_herramientas::para;

use std::process::Command;

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let msg = args.first().cloned().unwrap_or_default();
    let ficheros: Vec<String> = args.iter().skip(1).cloned().collect();

    // The root of the repository (the worktree of the agent).
    let raiz = raiz_del_repo();
    let rama = git(&raiz, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let sha = git(&raiz, &["rev-parse", "--short", "HEAD"]);

    // The line of the board (the same text of the shell).
    let mut linea = String::new();
    linea.push('\n');
    linea.push_str(&format!("### Entrega de `{}` — {}\n", rama, para::ahora_utc()));
    linea.push_str(&msg);
    linea.push('\n');
    if !ficheros.is_empty() {
        linea.push_str(&format!("- ficheros: {}\n", ficheros.join(" ")));
    }
    linea.push_str(&format!("- rama: `{}` · SHA: `{}`\n", rama, sha));
    linea.push_str("- **NO compilado aqui**: lo compila y testea el root (sandbox de 3 GB).\n");

    let tablero = raiz.join("docs/COORDINATION.md");
    if let Some(parent) = tablero.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let escritura = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tablero);
    match escritura {
        Ok(mut f) => {
            use std::io::Write;
            if f.write_all(linea.as_bytes()).is_err() {
                return 1;
            }
        }
        Err(_) => {
            return 1;
        }
    }

    println!("entrega registrada en docs/COORDINATION.md");
    println!("rama: {}", rama);
    println!("sha:  {}", sha);
    println!("ficheros: {}", ficheros.join(" "));
    0
}

/// The root of the worktree.
///
/// The shell used `git rev-parse --show-toplevel` and, when git could not
/// answer, the current directory (the tool writes there).
fn raiz_del_repo() -> std::path::PathBuf {
    let salida = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output();
    let raiz = match salida {
        Ok(o) if o.status.success() => {
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        }
        _ => ".".to_string(),
    };
    let ruta = std::path::PathBuf::from(if raiz.is_empty() { ".".to_string() } else { raiz });
    if !ruta.is_dir() {
        return std::path::PathBuf::from(".");
    }
    ruta
}

/// A question to git (the answer without the trailing newline).
fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let salida = Command::new("git").args(args).current_dir(dir).output();
    match salida {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim_end_matches('\n').to_string(),
        Err(_) => String::new(),
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_raiz_del_repo_es_un_directorio() {
        let r = raiz_del_repo();
        assert!(r.is_dir(), "the root of the worktree must be a directory");
    }
}
