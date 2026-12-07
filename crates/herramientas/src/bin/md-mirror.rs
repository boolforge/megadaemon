// ! md-mirror -- the CONSTANT MIRRORS of the repository.
//!
// ! WHAT IT DOES
//! -------------
// !   1. pushes main and EVERY TAG to each mirror (GitLab, Codeberg, Gitea);
// !   2. says which mirror is BEHIND (and by how much) and which one DIVERGED.
//!
// ! WHY (the private-repository lane, 2026-12-04)
//! --------------------------------------------
// !   * the repository is going PRIVATE: the public URL of the releases stops
//! ```text
// !     working for anybody without a token;
//! ```
// !   * a mirror that is CONSTANT is the way to keep a public copy of the
//! ```text
// !     code without giving up the private development repository;
//! ```
// !   * a mirror that is BEHIND is worse than no mirror: it is a trap for the
//! ```text
// !     reader who downloads an old binary believing it is the new one.  S.W.
// !     the check is part of the same tool and it FAILS when a mirror is
//!     behind.
//! ```
//!
// ! THE TOKEN (not negotiable)
//! --------------------------
// !   * it NEVER goes to the argv (it would be visible in ps);
// !   * it NEVER goes to a log;
// !   * it is read from a 0600 file by an askpass script (0700) that git
//! ```text
// !     calls: the URL of the remote has NO credential in it.
//! ```
//!
// ! THE ENVIRONMENTS (the secrets of the CI):
//!
//!   MD_MIRROR_<NAME>_URL      the URL of the remote (no credential in it)
//!   MD_MIRROR_<NAME>_TOKEN    the token (the file with it: MD_MIRROR_TOKEN_FILE)
// !   MD_MIRROR_NAMES the names, separated by spaces (default: all)
//!
// ! A remote without a token is skipped: a PUBLIC mirror does not need one.
//!
// ! THE USE:
//!
// !   md-mirror --push # push main + the tags, then check
// !   md-mirror --check # only check (what is behind)
//!   md-mirror --push gitlab
//!
// ! EXIT: 0 = every mirror is up to date; 1 = a mirror is behind or diverged.

use megadaemon_herramientas::proc::{run_in, Output};
use std::path::{Path, PathBuf};
use std::process::Command;

// / The help (the header of the tool).
const HELP: &str = "\
===========================================================================
tools/mirror.sh -- the CONSTANT MIRRORS of the repository.
===========================================================================

WHAT IT DOES
------------
  1. pushes `main` and EVERY TAG to each mirror (GitLab, Codeberg, Gitea);
  2. says which mirror is BEHIND (and by how much) and which one DIVERGED.

WHY (the private-repository lane, 2026-12-04)
-------------------------------------------
  * the repository is going PRIVATE: the public URL of the releases stops
    working for anybody without a token;
  * a mirror that is CONSTANT is the way to keep a public copy of the
    code without giving up the private development repository;
  * a mirror that is BEHIND is worse than no mirror: it is a trap for the
    reader who downloads an old binary believing it is the new one.  So the
    check is part of the same script and it FAILS when a mirror is behind.

THE TOKEN (not negotiable)
-------------------------
  * it NEVER goes to the argv (it would be visible in `ps`);
  * it NEVER goes to a log;
  * it is read from a 0600 file by an askpass script (0600) that git
    calls: the URL of the remote has NO credential in it.

THE ENVIRONMENTS (the secrets of the CI):

  MD_MIRROR_<NAME>_URL      the URL of the remote (no credential in it)
  MD_MIRROR_<NAME>_TOKEN    the token (the file with it: MD_MIRROR_TOKEN_FILE)
  MD_MIRROR_NAMES           the names, separated by spaces (default: all)

A remote without a token is skipped: a PUBLIC mirror does not need one.

THE USE:

  tools/mirror.sh --push     # push main + the tags, then check
  tools/mirror.sh --check    # only check (what is behind)
  tools/mirror.sh --push gitlab

EXIT: 0 = every mirror is up to date; 1 = a mirror is behind or diverged.
===========================================================================
";

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let mut accion = "check".to_string();
    let mut filtros: Vec<String> = Vec::new();
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--push" => accion = "push".to_string(),
            "--check" => accion = "check".to_string(),
            "-h" | "--help" => {
                print!("{}", HELP);
                return 0;
            }
            otra => filtros.push(otra.to_string()),
        }
    }

    let raiz = match raiz_repo() {
        Some(r) => r,
        None => {
            eprintln!("no se encuentra la raiz del repositorio (usa MD_MIRROR_ROOT)");
            return 2;
        }
    };

    let nombres: Vec<String> = match std::env::var("MD_MIRROR_NAMES") {
        Ok(v) if !v.trim().is_empty() => v.split_whitespace().map(String::from).collect(),
        _ => vec!["gitlab".into(), "codeberg".into(), "gitea".into()],
    };
    let usuario = std::env::var("MD_MIRROR_USER").unwrap_or_else(|_| "oauth2".to_string());

    // The askpass (0700): git calls it when the remote asks for a credential.
    let workdir = std::env::var("MD_MIRROR_WORKDIR")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("TMPDIR").ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "/tmp".to_string());
    let asks = PathBuf::from(&workdir).join(format!(".md-mirror-askpass.{}", std::process::id()));
    let _guard = AskpassGuard { ruta: asks.clone() };

    let mut chequeos = 0usize;
    let mut fallos = 0usize;

    // --- the check --------------------------------------------------------
    for nombre in &nombres {
        if !pasa_filtro(nombre, &filtros) {
            continue;
        }
        let url = url_de(nombre);
        if url.is_empty() {
            println!("[{}] sin URL: se salta (el dueño no lo ha declarado)", nombre);
            continue;
        }
        chequeos += 1;
        let local = match git(&raiz, &["rev-parse", "HEAD"]) {
            Some(o) if o.ok() => o.stdout.trim().to_string(),
            _ => String::new(),
        };
        if local.is_empty() {
            println!(
                "[{}] no se puede comprobar: este repositorio no tiene commits",
                nombre
            );
            fallos += 1;
            continue;
        }
        let remoto = sha_de(&raiz, &url, "refs/heads/main");
        if remoto.is_empty() {
            println!(
                "[{}] el mirror NO tiene la rama main (todavía no se ha empujado)",
                nombre
            );
            fallos += 1;
            continue;
        }
        if remoto == local {
            println!("[{}] al día ({})", nombre, corto(&local));
            continue;
        }
        // Behind or diverged?
        if ancestro(&raiz, &remoto, &local) {
            let atras = commits_de(&raiz, &remoto, &local);
            println!(
                "[{}] ATRASADO: {} commit(s) (tiene {}, hay {})",
                nombre,
                atras,
                corto(&remoto),
                corto(&local)
            );
            fallos += 1;
        } else {
            println!(
                "[{}] DIVERGIDO: el mirror tiene {} y este repositorio {} (NO es un antepasado): hay que resolverlo a mano",
                nombre,
                corto(&remoto),
                corto(&local)
            );
            fallos += 1;
        }
    }

    // --- the push -----------------------------------------------------------------------
    if accion == "push" {
        // The askpass is prepared once: the token of each mirror is exported
        // before its own push (the file it reads changes with the mirror).
        let algun_token = ["gitlab", "codeberg", "gitea"]
            .iter()
            .any(|n| !token_file_de(n).is_empty());
        if algun_token {
            let tf = token_file_de("gitlab");
            preparar_askpass(&asks, &tf);
        }
        for nombre in &nombres {
            if !pasa_filtro(nombre, &filtros) {
                continue;
            }
            let url = url_de(nombre);
            if url.is_empty() {
                continue;
            }
            let tf = token_file_de(nombre);
            if !tf.is_empty() && Path::new(&tf).is_file() {
                std::env::set_var("MD_MIRROR_TOKEN_FILE", &tf);
            }
            println!("[{}] empujando main y las etiquetas...", nombre);
            // NEVER --force: the hard rule of the repository is not to
            // rewrite main.  If the mirror diverges, the push fails and the
            // check says it.
            let main = git_push(&raiz, &url, "refs/heads/main:refs/heads/main", &asks, &usuario);
            if !main.ok() {
                println!(
                    "[{}] el push de main FALLÓ (¿divergido?): el espejo queda ATRASADO",
                    nombre
                );
            }
            let n_tags = git(&raiz, &["tag"])
                .map(|o| o.stdout.lines().filter(|l| !l.trim().is_empty()).count())
                .unwrap_or(0);
            if n_tags > 0 {
                println!("[{}] empujando {} etiqueta(s)...", nombre, n_tags);
                let tags = git_push(&raiz, &url, "refs/tags/*:refs/tags/*", &asks, &usuario);
                if !tags.ok() {
                    println!("[{}] el push de las etiquetas FALLÓ", nombre);
                }
            }
        }
    }

    if fallos > 0 {
        println!(
            "RESULTADO: {} espejo(s) con problema (de {} revisados)",
            fallos, chequeos
        );
        return 1;
    }
    println!("RESULTADO: todos los espejos están al día");
    0
}

// / The filter (the names the owner asked for).  WITHOUT a filter every
// / mirror is checked: an empty filter must not skip everything.
fn pasa_filtro(nombre: &str, filtros: &[String]) -> bool {
    if filtros.is_empty() {
        return true;
    }
    filtros.iter().any(|f| f == nombre)
}

// / The short SHA (7 characters): what a human reads.
fn corto(sha: &str) -> String {
    sha.chars().take(7).collect()
}

// / The URL of a mirror (without any credentials in it).
fn url_de(nombre: &str) -> String {
    let clave = format!("MD_MIRROR_{}_URL", nombre.to_uppercase());
    std::env::var(clave).unwrap_or_default()
}

// / The file of the token of a mirror (empty if it has none).
fn token_file_de(nombre: &str) -> String {
    let clave = format!("MD_MIRROR_{}_TOKEN_FILE", nombre.to_uppercase());
    match std::env::var(clave) {
        Ok(v) if !v.is_empty() => v,
        _ => std::env::var("MD_MIRROR_TOKEN_FILE").unwrap_or_default(),
    }
}

// / The root of the repository (where the git commands run).
fn raiz_repo() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("MD_MIRROR_ROOT") {
        if !v.is_empty() {
            return Some(PathBuf::from(v));
        }
    }
    let mut desde = std::env::current_dir().ok()?;
    loop {
        if es_raiz(&desde) {
            return Some(desde);
        }
        if !desde.pop() {
            break;
        }
    }
    // The binary itself lives in crates/herramientas/: the root is above it.
    if let Ok(exe) = std::env::current_exe() {
        let mut desde = exe;
        while desde.pop() {
            if es_raiz(&desde) {
                return Some(desde);
            }
            if !desde.pop() {
                break;
            }
        }
    }
    None
}

// /Whether a directory is the root of the repository.
fn es_raiz(dir: &Path) -> bool {
    dir.join(".git").exists() || dir.join("tools").join("nativo-allowlist.txt").is_file()
}

// / Runs a git command in the root and reads its answer.
fn git(raiz: &Path, args: &[&str]) -> Option<Output> {
    run_in(raiz, "git", args)
}

// / The SHA of a ref in a remote (empty if the remote does not have it).
fn sha_de(raiz: &Path, url: &str, refspec: &str) -> String {
    let o = match run_in(raiz, "git", &["ls-remote", url, refspec]) {
        Some(o) => o,
        None => return String::new(),
    };
    if !o.ok() {
        return String::new();
    }
    o.stdout
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .next()
        .unwrap_or("")
        .to_string()
}

// / Whether a commit is an ancestor of another one.
fn ancestro(raiz: &Path, ancestro: &str, descendiente: &str) -> bool {
    match run_in(
        raiz,
        "git",
        &["merge-base", "--is-ancestor", ancestro, descendiente],
    ) {
        Some(o) => o.ok(),
        None => false,
    }
}

// / The number of commits that the local has and the remote does not.
fn commits_de(raiz: &Path, remoto: &str, local: &str) -> String {
    let rango = format!("{}..{}", remoto, local);
    match run_in(raiz, "git", &["rev-list", "--count", &rango]) {
        Some(o) if o.ok() => o.stdout.trim().to_string(),
        _ => "?".to_string(),
    }
}

// / The push to a mirror (the output is indented, as the script did).
fn git_push(raiz: &Path, url: &str, refspec: &str, asks: &Path, usuario: &str) -> Output {
    let mut cmd = Command::new("git");
    cmd.arg("push").arg(url).arg(refspec);
    cmd.current_dir(raiz);
    if asks.exists() {
        cmd.env("GIT_ASKPASS", asks);
        cmd.env("MD_MIRROR_USER", usuario);
        cmd.env("GIT_TERMINAL_PROMPT", "0");
    }
    let salida = cmd.output();
    match salida {
        Ok(s) => {
            let mut texto = String::from_utf8_lossy(&s.stdout).to_string();
            texto.push_str(&String::from_utf8_lossy(&s.stderr));
            for linea in texto.lines() {
                println!("  {}", linea);
            }
            Output {
                code: s.status.code().unwrap_or(-1),
                stdout: texto,
                stderr: String::new(),
            }
        }
        Err(e) => {
            println!("  {}", e);
            Output {
                code: -1,
                stdout: String::new(),
                stderr: e.to_string(),
            }
        }
    }
}

// / Writes the askpass script (0700) that git calls for the credential.
fn preparar_askpass(ruta: &Path, token_file: &str) {
    if token_file.is_empty() || !Path::new(token_file).is_file() {
        return;
    }
    let guion = "#!/bin/sh\ncase \"$1\" in\n  *Username*) printf '%s\\n' \"$MD_MIRROR_USER\" ;;\n  *) cat \"$MD_MIRROR_TOKEN_FILE\" 2>/dev/null ;;\nesac\n";
    let mut opciones = std::fs::OpenOptions::new();
    opciones.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.mode(0o700);
    }
    let mut f = match opciones.open(ruta) {
        Ok(f) => f,
        Err(_) => return,
    };
    use std::io::Write;
    let _ = f.write_all(guion.as_bytes());
}

// / Removes the askpass when the tool ends (also when it fails).
struct AskpassGuard {
    ruta: PathBuf,
}

impl Drop for AskpassGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.ruta);
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_corto_parte_siete_caracteres() {
        assert_eq!(corto("0123456789abcdef"), "0123456");
        assert_eq!(corto("abc"), "abc");
    }

    # [test]
    fn el_filtro_vacio_no_tapa_nada() {
        assert!(pasa_filtro("gitlab", &[]));
        assert!(!pasa_filtro("gitlab", &["gitea".to_string()]));
        assert!(pasa_filtro("gitlab", &["gitea".to_string(), "gitlab".to_string()]));
    }

    # [test]
    fn la_url_se_busca_con_el_nombre_en_mayusculas() {
        std::env::set_var("MD_MIRROR_GITLAB_URL", "https://gitlab.com/x/y.git");
        assert_eq!(url_de("gitlab"), "https://gitlab.com/x/y.git");
        assert_eq!(url_de("codeberg"), "");
        std::env::remove_var("MD_MIRROR_GITLAB_URL");
    }

    # [test]
    fn el_fichero_del_token_cae_al_comun() {
        std::env::set_var("MD_MIRROR_TOKEN_FILE", "/tmp/comun");
        std::env::remove_var("MD_MIRROR_CODEBERG_TOKEN_FILE");
        assert_eq!(token_file_de("codeberg"), "/tmp/comun");
        std::env::set_var("MD_MIRROR_CODEBERG_TOKEN_FILE", "/tmp/codeberg");
        assert_eq!(token_file_de("codeberg"), "/tmp/codeberg");
        std::env::remove_var("MD_MIRROR_TOKEN_FILE");
        std::env::remove_var("MD_MIRROR_CODEBERG_TOKEN_FILE");
    }
}
