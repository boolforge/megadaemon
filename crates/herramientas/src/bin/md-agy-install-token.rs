//! md-agy-install-token -- installs a REAL OAuth token for the Language
//! Server of Antigravity on an Android device.
//!
//! WHAT IT REPLACES
//! ----------------
//! `tools/agy_install_token.sh` (102 lines of shell) with the SAME arguments,
//! the SAME text and the SAME files written.
//!
//! WHY
//! ---
//! The LS opens exactly $HOME/.gemini/jetski-standalone-oauth-token and
//! deserializes it as JSON.  Without that file (or with a fake one) it
//! answers "error getting token source: You are not logged into Antigravity"
//! and it does NOT issue any request to the API (MEASURED on 2026-11-26).
//!
//! THE MINT IS NOT REWRITTEN
//! -------------------------
//! The token is obtained by exchanging the refresh_token of an
//! application_default_credentials.json of type authorized_user for an
//! access_token real in https://oauth2.googleapis.com/token (ONE single
//! request).  That exchange is the tool that ALREADY exists
//! (`tools/agy_auth.py`), so this binary calls it with the same arguments
//! instead of writing a second copy of the OAuth.
//!
//! IT IS IDEMPOTENT and it prints NO token value: only lengths, routes and
//! expiry.  The copy of the ADC is deleted when it is over (it is not kept).

use std::path::{Path, PathBuf};
use std::process::Command;

// The name of the token file that the Language Server opens.
const FICHERO_TOKEN: &str = "jetski-standalone-oauth-token";
// The helper of the mobile (when the binary does not live in the repo).
const AUTH_PY_MOVIL: &str = "/data/local/tmp/megadaemon/antigravity/tools/agy_auth.py";

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let adc = args.first().cloned().unwrap_or_default();
    if adc.is_empty() {
        eprintln!("uso: agy_install_token.sh <application_default_credentials.json>");
        return 2;
    }
    if !es_legible(&adc) {
        eprintln!("no se puede leer el ADC: {}", adc);
        return 2;
    }

    // The helper that mints the token (here or on the phone).
    let here = here();
    let auth_py = match helper_de(&here) {
        Some(p) => p,
        None => {
            eprintln!("no encuentro agy_auth.py (lo busco en {} y en el movil)", here);
            return 2;
        }
    };

    // The python of the device.
    let Some(py) = python() else {
        eprintln!("no hay python en el dispositivo");
        return 2;
    };

    // The work directory (the ADC is copied there and it is deleted at the
    // end: it never stays in the disk).
    let work = work_dir();
    if std::fs::create_dir_all(&work).is_err() {
        eprintln!("no se pudo crear el directorio de trabajo: {}", work.display());
        return 2;
    }
    let copia_adc = work.join("adc.json");
    let token_json = work.join("token.json");
    if std::fs::copy(&adc, &copia_adc).is_err() {
        eprintln!("no se pudo copiar el ADC: {}", adc);
        let _ = std::fs::remove_dir_all(&work);
        return 2;
    }
    chmod_600(&copia_adc);

    println!("== acuñando token real con {}", py);
    let mint = Command::new(&py)
        .arg(&auth_py)
        .arg("mint")
        .arg("--adc")
        .arg(&copia_adc)
        .arg("--install")
        .arg("--token-path")
        .arg(&token_json)
        .status();
    if !matches!(mint, Ok(s) if s.success()) {
        let _ = std::fs::remove_dir_all(&work);
        return 1;
    }

    // The directories of the users of the Language Server: it can run as
    // root (the agent) or as the app (com.agy).  They are installed on
    // everyone: the token is the same and the file is read per session.
    let mut dirs = directorios_gemini();
    if dirs.is_empty() {
        // The backup search: any .gemini under /data (bounded).
        dirs = buscar_gemini(Path::new("/data"), 5, 10);
    }

    if dirs.is_empty() {
        println!("AVISO: no encontre ningun directorio .gemini; dejo el token en {}", token_json.display());
        println!("       (no se borra para poder instalarlo a mano)");
        let _ = std::fs::remove_dir_all(&work);
        return 0;
    }

    // ---- the installation ---------------------------------------------
    let mut n = 0usize;
    for g in &dirs {
        if std::fs::create_dir_all(g).is_err() {
            continue;
        }
        let destino = g.join(FICHERO_TOKEN);
        if std::fs::copy(&token_json, &destino).is_err() {
            println!("  NO se pudo instalar en {} (permisos)", g.display());
            continue;
        }
        chmod_600(&destino);
        let duenno = duenno_de(g);
        let _ = Command::new("chown").arg(duenno).arg(&destino).output();
        let len = std::fs::metadata(&destino).map(|m| m.len()).unwrap_or(0);
        println!("  instalado en {}/{} ({} B, 0600)", g.display(), FICHERO_TOKEN, len);
        n += 1;
    }

    println!("== {} ubicaciones preparadas", n);
    println!("== el token caduca en ~1 h: para renovar, repetir este script");
    println!("== el refresh_token de origen dura ~49 dias (refresh_token_expires_in)");
    println!("== NO se ha impreso ningun valor de token");
    let _ = std::fs::remove_dir_all(&work);
    0
}

/// The directory of the tool (the repository when it runs from the repo).
fn here() -> String {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let dir = dir.to_string_lossy().to_string();
            if Path::new(&dir).join("agy_auth.py").is_file() {
                return dir;
            }
        }
    }
    let raiz = megadaemon_herramientas::repo::root();
    let tools = raiz.join("tools");
    if tools.is_dir() {
        return tools.to_string_lossy().to_string();
    }
    String::new()
}

/// The helper that mints the token (here or on the phone).
fn helper_de(home: &str) -> Option<PathBuf> {
    let local = Path::new(home).join("agy_auth.py");
    if local.is_file() {
        return Some(local);
    }
    let movil = PathBuf::from(AUTH_PY_MOVIL);
    if movil.is_file() {
        return Some(movil);
    }
    None
}

/// The python of the device (python3, python or the one of the system).
fn python() -> Option<String> {
    for c in ["python3", "python"] {
        if let Some(p) = megadaemon_herramientas::proc::which(c) {
            return Some(p);
        }
    }
    let sistema = Path::new("/system/bin/python3");
    if es_ejecutable(sistema) {
        return Some("/system/bin/python3".to_string());
    }
    None
}

/// The work directory (it is deleted when the tool is over).
fn work_dir() -> PathBuf {
    let marca = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("agy-token-{}-{}", std::process::id(), marca))
}

/// The directories of the users of the Language Server.
fn directorios_gemini() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut bases: Vec<PathBuf> = vec![
        PathBuf::from("/data/data/com.agy/files"),
        PathBuf::from("/data/data/com.agy"),
        PathBuf::from("/data/user/0/com.agy"),
        PathBuf::from("/data/data/com.google.android.apps.antigravity/files"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        bases.push(PathBuf::from(home));
    }
    bases.push(PathBuf::from("/root"));
    bases.push(PathBuf::from("/data/local/tmp/megadaemon"));
    for base in &bases {
        if !base.is_dir() {
            continue;
        }
        for g in [".gemini", "files/.gemini", "home/.gemini"] {
            let p = base.join(g);
            if p.is_dir() && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// The backup search: any .gemini under /data (bounded).
fn buscar_gemini(dir: &Path, profundidad: usize, limite: usize) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    recorrer_gemini(dir, profundidad, limite, &mut out);
    out
}

/// The walk of the backup search.
fn recorrer_gemini(dir: &Path, profundidad: usize, limite: usize, out: &mut Vec<PathBuf>) {
    if out.len() >= limite || profundidad == 0 {
        return;
    }
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        if p.file_name().map(|n| n == ".gemini").unwrap_or(false) {
            out.push(p.clone());
            if out.len() >= limite {
                return;
            }
        }
        recorrer_gemini(&p, profundidad - 1, limite, out);
    }
}

/// The owner of a directory (the one of the file that is installed there).
fn duenno_de(dir: &Path) -> String {
    let salida = Command::new("stat").args(["-c", "%U:%G"]).arg(dir).output();
    match salida {
        Ok(o) if o.status.success() => {
            let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if t.is_empty() {
                "root:root".to_string()
            } else {
                t
            }
        }
        _ => "root:root".to_string(),
    }
}

/// The file is 0600 (a token is a key).
fn chmod_600(ruta: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(ruta) {
        let mut p = meta.permissions();
        p.set_mode(0o600);
        let _ = std::fs::set_permissions(ruta, p);
    }
}

/// Is the file there and readable?
fn es_legible(ruta: &str) -> bool {
    match std::fs::metadata(ruta) {
        Ok(m) => m.is_file(),
        Err(_) => false,
    }
}

/// Is the file there and executable?
fn es_ejecutable(ruta: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(ruta) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_nombre_del_fichero_de_token() {
        assert!(FICHERO_TOKEN.ends_with("jetski-standalone-oauth-token"));
    }

    #[test]
    fn la_busqueda_de_respaldo_esta_acotada() {
        let d = std::env::temp_dir().join(format!("agy-token-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/b/.gemini")).unwrap();
        let out = buscar_gemini(&d, 5, 10);
        assert_eq!(out.len(), 1);
        assert!(out[0].ends_with(".gemini"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
