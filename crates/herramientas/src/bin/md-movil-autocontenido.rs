// ! md-movil-autocontenido -- the one-liner of the phone WITH THE PACKAGE
//! INSIDE.
//!
// ! What it does: it builds ONE executable file that carries inside (compressed)
// ! the package of the phone (the ARM64 daemon, the forensics core, the Magisk
// ! stack) and the two scripts that install it.  It is the idea of ​​the .run
// ! installer of the NVIDIA drivers: you download ONE file and it unpacks
//! itself.
//!
// ! WHY (MEASURED 2026-11-30, the phone): the normal install is THREE steps of
// ! network (the script of the raw, the bundle and its sha256).  With any of
// ! the three down, the phone stays without a daemon.  With this file: ONE
// ! download and ZERO network after it, and the exact content that was
// ! proven (the sha256 is written inside and it is checked when it is
//! extracted).
//!
// ! USE:
//! ```text
//!     md-movil-autocontenido dist/megadaemon-movil.tar.gz \
//!                                    dist/megadaemon-movil-autocontenido.sh
//! ```
//!
// ! (the CI does it this way and publishes it as an asset of the release)
//!
// ! The file that comes out:
// !   * a POSIX-sh header (it extracts the payload, it verifies it and it
//! ```text
// !     calls the installer with --bundle-dir: without resolving the release
// !     and without downloading);
//! ```
// !   * behind, pasted, the payload (a tar.gz with pkg/ and md/).

use megadaemon_herramientas::sha::{sha256_file, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let bundle = args.first().cloned().unwrap_or_default();
    let salida = args.get(1).cloned().unwrap_or_default();
    let sed = args.get(2).cloned().unwrap_or_default();

    if bundle.is_empty() || salida.is_empty() {
        eprintln!("uso: md-movil-autocontenido <bundle.tar.gz> <salida.sh>");
        return 2;
    }
    let bundle = PathBuf::from(&bundle);
    if !bundle.is_file() {
        eprintln!("ERROR: no existe el bundle: {}", bundle.display());
        return 2;
    }
    // The ABSOLUTE path: the tar runs inside another directory.
    let bundle = match bundle.canonicalize() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("ERROR: no existe el bundle: {}", e);
            return 2;
        }
    };

    let Some(raiz) = raiz_repo() else {
        eprintln!("no se encuentra la raiz del repositorio");
        return 2;
    };
    let plantilla = raiz.join("tools").join("megadaemon-movil-autocontenido.sh.in");
    if !plantilla.is_file() {
        eprintln!("ERROR: no existe la plantilla: {}", plantilla.display());
        return 2;
    }

    let work = match crea_work() {
        Ok(w) => w,
        Err(e) => {
            eprintln!("ERROR: no se pudo crear el temporal: {}", e);
            return 2;
        }
    };
    let _guard = WorkGuard { ruta: work.clone() };
    for d in ["pkg", "md"] {
        if let Err(e) = std::fs::create_dir_all(work.join(d)) {
            eprintln!("ERROR: no se pudo crear el temporal: {}", e);
            return 2;
        }
    }

    // --- the package (what the bundle brings) -------------------------------
    // The bundle is extracted with tar xzf -: the tar of toybox (Android)
    // does NOT accept -C with a path that does not exist yet, so it is
    // extracted here and it is copied afterwards.
    let salida_tar = Command::new("tar")
        .arg("xzf")
        .arg(&bundle)
        .current_dir(work.join("pkg"))
        .output();
    match salida_tar {
        Ok(o) if o.status.success() => {}
        Ok(_) => {
            eprintln!("ERROR: no se pudo extraer el bundle: {}", bundle.display());
            return 2;
        }
        Err(e) => {
            eprintln!("ERROR: no se pudo extraer el bundle: {}", e);
            return 2;
        }
    }
    if !work.join("pkg").join("bin").join("megadaemon-core").is_file() {
        eprintln!("ERROR: el bundle no trae bin/megadaemon-core");
        return 2;
    }

    // --- the two scripts ----------------------------------------------------
    if let Err(e) = std::fs::copy(
        raiz.join("deploy").join("megadaemon-oneliner.sh"),
        work.join("md").join("oneliner.sh"),
    ) {
        eprintln!("ERROR: no se pudo copiar el oneliner: {}", e);
        return 2;
    }
    if let Err(e) = std::fs::copy(
        raiz.join("tools").join("megadaemon-movil.sh"),
        work.join("md").join("movil.sh"),
    ) {
        eprintln!("ERROR: no se pudo copiar el movil.sh: {}", e);
        return 2;
    }
    // The 3rd argument is a sed script that is applied to the two scripts
    // (the BANK uses it: it rewrites the paths of the phone for the ones of
    // the laboratory; and it serves for any punctual rewrite).
    if !sed.is_empty() && Path::new(&sed).is_file() {
        for f in ["oneliner.sh", "movil.sh"] {
            let ruta = work.join("md").join(f);
            let nueva = work.join("md").join(format!("{}.n", f));
            let o = Command::new("sed")
                .arg("-f")
                .arg(&sed)
                .arg(&ruta)
                .output();
            match o {
                Ok(o) if o.status.success() => {
                    if std::fs::write(&nueva, &o.stdout).is_err() {
                        eprintln!("ERROR: no se pudo aplicar el sed a {}", f);
                        return 2;
                    }
                    let _ = std::fs::remove_file(&ruta);
                    if std::fs::rename(&nueva, &ruta).is_err() {
                        eprintln!("ERROR: no se pudo aplicar el sed a {}", f);
                        return 2;
                    }
                }
                _ => {
                    eprintln!("ERROR: no se pudo aplicar el sed a {}", f);
                    return 2;
                }
            }
        }
    }
    chmod(&work.join("md").join("oneliner.sh"), 0o755);
    chmod(&work.join("md").join("movil.sh"), 0o755);

    // --- the payload (a tar.gz with everything) ----------------------------
    let payload = work.join("payload.tar.gz");
    let o = Command::new("tar")
        .arg("czf")
        .arg(&payload)
        .arg("pkg")
        .arg("md")
        .current_dir(&work)
        .output();
    match o {
        Ok(o) if o.status.success() => {}
        _ => {
            eprintln!("ERROR: no se pudo armar el payload");
            return 2;
        }
    }
    let pb = std::fs::metadata(&payload).map(|m| m.len()).unwrap_or(0);
    let ps = sha256_file(&payload.to_string_lossy()).unwrap_or_default();
    if ps.is_empty() {
        eprintln!("ERROR: no hay sha256sum: no se puede verificar el payload");
        return 2;
    }

    // --- the header with the data of the payload ----------------------------
    let plantilla_txt = match std::fs::read_to_string(&plantilla) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("ERROR: no se puede leer la plantilla: {}", e);
            return 2;
        }
    };
    let cabecera = plantilla_txt
        .lines()
        .map(|l| {
            if l.starts_with("#PAYLOAD_BYTES=0") {
                format!("#PAYLOAD_BYTES={}", pb)
            } else if l.starts_with("#PAYLOAD_SHA256=\"\"") {
                format!("#PAYLOAD_SHA256=\"{}\"", ps)
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<String>>()
        .join("\n")
        + "\n";
    if !cabecera.contains(&format!("#PAYLOAD_BYTES={}", pb)) {
        eprintln!(
            "ERROR: la cabecera no quedo bien (no aparece #PAYLOAD_BYTES={})",
            pb
        );
        return 2;
    }
    if !cabecera.contains(&format!("#PAYLOAD_SHA256=\"{}\"", ps)) {
        eprintln!("ERROR: la cabecera no quedo bien (no aparece el sha256)");
        return 2;
    }

    // --- the final file: the header + the payload ---------------------------
    if let Some(dir) = Path::new(&salida).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut final_file = match std::fs::File::create(&salida) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("ERROR: no se pudo escribir {}", salida);
            let _ = e;
            return 2;
        }
    };
    use std::io::Write;
    if final_file.write_all(cabecera.as_bytes()).is_err() {
        eprintln!("ERROR: no se pudo escribir {}", salida);
        return 2;
    }
    let mut datos = Vec::new();
    if let Ok(mut f) = std::fs::File::open(&payload) {
        if f.read_to_end(&mut datos).is_err() {
            eprintln!("ERROR: no se pudo leer el payload");
            return 2;
        }
    }
    if final_file.write_all(&datos).is_err() {
        eprintln!("ERROR: no se pudo escribir {}", salida);
        return 2;
    }
    drop(final_file);
    chmod(Path::new(&salida), 0o755);

    let sha_salida = sha256_file(&salida).unwrap_or_default();
    let _ = std::fs::write(format!("{}.sha256", salida), format!("{}\n", sha_salida));

    let total = std::fs::metadata(&salida).map(|m| m.len()).unwrap_or(0);
    let ficheros = Command::new("tar")
        .arg("tzf")
        .arg(&payload)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().count())
        .unwrap_or(0);
    println!("autocontenido: {}", salida);
    println!("  total:    {} B", total);
    println!("  payload:  {} B (sha256 {})", pb, ps);
    println!("  ficheros: {} dentro del payload", ficheros);
    0
}

// / Changes the mode of a file.
fn chmod(fichero: &Path, modo: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(md) = std::fs::metadata(fichero) {
            let mut p = md.permissions();
            p.set_mode(modo);
            let _ = std::fs::set_permissions(fichero, p);
        }
    }
    # [cfg(not(unix))]
    {
        let _ = (fichero, modo);
    }
}

/// A temporary directory.
fn crea_work() -> std::io::Result<PathBuf> {
    let base = std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".to_string());
    for n in 0..1000 {
        let p = PathBuf::from(&base).join(format!("md-auto-{}-{}", std::process::id(), n));
        if std::fs::create_dir(&p).is_ok() {
            return Ok(p);
        }
    }
    Err(std::io::Error::other("no se pudo crear el temporal"))
}

// / Removes the temporary directory when the tool ends.
struct WorkGuard {
    ruta: PathBuf,
}

impl Drop for WorkGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.ruta);
    }
}

// /The root of the repository.
fn raiz_repo() -> Option<PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        let mut d = cwd;
        loop {
            if es_raiz(&d) {
                return Some(d);
            }
            if !d.pop() {
                break;
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut d = exe;
        while d.pop() {
            if es_raiz(&d) {
                return Some(d);
            }
            if !d.pop() {
                break;
            }
        }
    }
    None
}

// /Whether a directory is the root of the repository.
fn es_raiz(dir: &Path) -> bool {
    dir.join("deploy").join("megadaemon-oneliner.sh").is_file()
        && dir.join("tools").join("megadaemon-movil-autocontenido.sh.in").is_file()
}

// / The hash of a file, read in chunks (it can be big).
pub fn sha_de_fichero(ruta: &Path) -> String {
    let mut h = Sha256::new();
    if let Ok(mut f) = std::fs::File::open(ruta) {
        let mut buf = vec![0u8; 1 << 20];
        loop {
            match f.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => h.update(&buf[..n]),
                Err(_) => break,
            }
        }
    }
    megadaemon_herramientas::sha::hex(&h.finalize())
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn un_directorio_que_no_existe_no_es_el_raiz() {
        // The tool looks for the template of the header in the repository.
        assert!(!es_raiz(Path::new("/no/existe")));
    }

    # [test]
    fn la_cabecera_cambia_los_dos_datos() {
        let texto = "#PAYLOAD_BYTES=0\n#PAYLOAD_SHA256=\"\"\nresto\n";
        let cabecera: String = texto
            .lines()
            .map(|l| {
                if l.starts_with("#PAYLOAD_BYTES=0") {
                    "#PAYLOAD_BYTES=1234".to_string()
                } else if l.starts_with("#PAYLOAD_SHA256=\"\"") {
                    "#PAYLOAD_SHA256=\"abc\"".to_string()
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<String>>()
            .join("\n")
            + "\n";
        assert!(cabecera.contains("#PAYLOAD_BYTES=1234"));
        assert!(cabecera.contains("#PAYLOAD_SHA256=\"abc\""));
        assert!(cabecera.ends_with("resto\n"));
    }
}
