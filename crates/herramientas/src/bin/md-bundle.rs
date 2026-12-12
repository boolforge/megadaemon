// ! md-bundle -- the META BUILD: one artifact with EVERYTHING inside.
//!
// ! WHY
//! ---
// ! The owner asked (2026-11-25) that "the megadaemon itself updates
// ! EVERYTHING and it is self-contained and the meta build has everything
//! inside".
//!
// ! There are two complementary layers:
// !   * self-contained: the binary carries the stack inside (supervisor,
//! ```text
//!     keeper, scripts and Web UI) and reconciles it alone => offline
// !     self-repair, without network (the stack module).
//! ```
// !   * meta build: a .tar.gz with the binary + the stack + a manifest.json
//! ```text
//!     with the SHA-256 of every file => a COMPLETE install and update in
// !     one go, verifiable (the bundle module).
//! ```
//!
// ! USE:
//! ```text
//!     md-bundle <binario> <salida.tar.gz> [prefijo] [mddoctor] [coronel] [drive-oauth]
//! ```
//!
//! <mddoctor> is the forensics binary ALREADY COMPILED for the architecture
// ! of the daemon (the CI passes dist/mddoctor-android-arm64).  Without it,
// ! the one of the host is compiled, which does NOT run on a phone: that is
// ! why it is CHECKED that the embedded binary has the same architecture as
// ! the daemon.
//!
// ! The manifest uses RELATIVE destinations to the prefix of the install:
//!   prefix/<file>   -> <prefix>/<file>
//!   service/<file>  -> <parent of the prefix>/service.d/<file>

use megadaemon_herramientas::json::Json;
use megadaemon_herramientas::sha::sha256_file;
use std::path::{Path, PathBuf};
use std::process::Command;

// / The files of the stack (the same ones the daemon carries inside).
// /
// / F-03 (2026-12-11): the `.rust.sh` launchers are the ones that go to
// / `service.d` (they are the source of truth: the daemon reconciles the
// / same content); the legacy shell monoliths travel as the FALLBACK in the
// / prefix.  The bundle used to install the legacy supervisor (88 KB) in
// / `service.d` and the daemon rewrote it 10 minutes later: the "supervisor
// / changed and restarted" on every boot.
const STACK: [&str; 9] = [
    "99-megadaemon.rust.sh",
    "99-megadaemon.sh",
    "97-megadaemon-keeper.rust.sh",
    "97-megadaemon-keeper.sh",
    "98-cloudflared.rust.sh",
    "98-cloudflared.sh",
    "91-adb-tcp.sh",
    "antigravity-task-runner.sh",
    "antigravity-task-supervisor.sh",
];

// /The files of the Web UI.
const WEB: [&str; 3] = ["cockpit_v2.html", "webui_v2.css", "cockpit_template.html"];

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("uso: md-bundle <binario> <salida.tar.gz> [prefijo] [mddoctor] [coronel]");
        return 1;
    }
    let binario = PathBuf::from(&args[0]);
    let salida = PathBuf::from(&args[1]);
    // An empty argument is the same as no argument (the :- of the shell).
    let prefijo = match args.get(2) {
        Some(v) if !v.is_empty() => v.clone(),
        _ => "/data/adb/megadaemon".to_string(),
    };
    let mddoctor = args.get(3).cloned().unwrap_or_default();
    // The COLONEL (the commander): it restores the system and writes the
    // report for the other agent.  It travels in the bundle so that the
    // one-liner does NOT grow a single line (the nativization ratchet has
    // ZERO slack: MEASURED 2026-12-06).
    let coronel = args.get(4).cloned().unwrap_or_default();
    // The NATIVE Drive Credential Renewer (MEASURED 2026-12-07):
    // `md-drive-oauth` (crate `crates/drive-oauth`) sustituye al script
    // `tools/renovar-drive.sh`, que ya no existe.  Viaja en el bundle para
    // that the mobile has it WITHOUT any shell script growing a line
    // (the nativization ratchet has ZERO slack).
    let drive_oauth = args.get(5).cloned().unwrap_or_default();

    let Some(raiz) = raiz_repo() else {
        eprintln!("no se encuentra la raiz del repositorio");
        return 1;
    };

    println!("== bundle meta: {}", salida.display());
    let stage = match crea_stage() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("no se pudo crear el temporal: {}", e);
            return 1;
        }
    };
    let _guard = StageGuard {
        ruta: stage.clone(),
    };

    for d in ["deploy", "web", "bin"] {
        if let Err(e) = std::fs::create_dir_all(stage.join(d)) {
            eprintln!("no se pudo crear {}: {}", d, e);
            return 1;
        }
    }

    // 1) The binary.
    if let Err(e) = copiar(&binario, &stage.join("bin").join("megadaemon-core")) {
        eprintln!("no se pudo copiar el binario: {}", e);
        return 1;
    }
    chmod(&stage.join("bin").join("megadaemon-core"), 0o755);

    // The forensics core (mddoctor).  MEASURED 2026-11-27: without it the
    // bundle carried the binary COMPILED IN THE HOST (x86-64) and the phone
    // downloaded an executable it cannot run: the "online -> root" link was
    // broken.  Now the binary already compiled for the architecture of the
    // daemon is used (the CI passes it as the 4th argument) and, without
    // it, the one of the host is compiled BUT it is only embedded when its
    // architecture is the same as the one of the daemon.
    let destino_mddoctor = stage.join("bin").join("mddoctor");
    if !mddoctor.is_empty() && Path::new(&mddoctor).is_file() {
        if let Err(e) = copiar(Path::new(&mddoctor), &destino_mddoctor) {
            eprintln!("no se pudo copiar el mddoctor: {}", e);
            return 1;
        }
    } else if !destino_mddoctor.exists() {
        // The host build (the same as the shell did).
        // MEASURED (2026-12-12, the audit): the exit code was discarded and the
        // bundle then shipped whatever tools/mddoctor was on disk (stale or
        // missing) with rc=0.  The CI passes the binary as the 4th argument,
        // so this fallback is not taken there and failing loudly is safe.
        let salida = Command::new("sh")
            .arg(raiz.join("tools").join("build-mddoctor.sh"))
            .current_dir(&raiz)
            .output();
        match salida {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                eprintln!(
                    "the build of mddoctor failed ({}): {}",
                    o.status,
                    String::from_utf8_lossy(&o.stderr).trim()
                );
                return 1;
            }
            Err(err) => {
                eprintln!("the build of mddoctor could not be run: {err}");
                return 1;
            }
        }
        let host = raiz.join("tools").join("mddoctor");
        if host.is_file() {
            if let Err(err) = copiar(&host, &destino_mddoctor) {
                eprintln!("the mddoctor of the host could not be copied: {err}");
                return 1;
            }
        } else {
            eprintln!(
                "the build of mddoctor did not leave the binary in {}",
                host.display()
            );
            return 1;
        }
    }
    // The colonel (if the CI built it for this architecture).
    let destino_coronel = stage.join("bin").join("md-diagconn4agent");
    if !coronel.is_empty() && Path::new(&coronel).is_file() {
        if let Err(e) = copiar(Path::new(&coronel), &destino_coronel) {
            eprintln!("no se pudo copiar el coronel: {}", e);
            return 1;
        }
        chmod(&destino_coronel, 0o755);
    }
    // The Drive renewer (if the IC compiled it for ARM64).
    let destino_drive = stage.join("bin").join("md-drive-oauth");
    if !drive_oauth.is_empty() && Path::new(&drive_oauth).is_file() {
        if let Err(e) = copiar(Path::new(&drive_oauth), &destino_drive) {
            eprintln!("no se pudo copiar el renovador de Drive: {}", e);
            return 1;
        }
        chmod(&destino_drive, 0o755);
    }

    if destino_mddoctor.exists() {
        let a_bin = arquitectura(&binario);
        let a_doc = arquitectura(&destino_mddoctor);
        if !a_doc.is_empty() && a_doc != a_bin {
            println!(
                "bundle: AVISO - el mddoctor ({}) NO es de la arquitectura del daemon ({}): no se embebe",
                a_doc, a_bin
            );
            let _ = std::fs::remove_file(&destino_mddoctor);
        } else {
            chmod(&destino_mddoctor, 0o755);
            println!("bundle: mddoctor embebido (arquitectura {})", a_doc);
        }
    }

    // 2) The stack (the same files the daemon carries inside).
    for f in STACK {
        let origen = raiz.join("deploy").join(f);
        let destino = stage.join("deploy").join(f);
        if let Err(e) = copiar(&origen, &destino) {
            eprintln!("bundle: falta deploy/{}: {}", f, e);
            return 1;
        }
        chmod(&destino, 0o755);
    }
    for f in WEB {
        let origen = raiz.join("web").join(f);
        let destino = stage.join("web").join(f);
        if let Err(e) = copiar(&origen, &destino) {
            eprintln!("bundle: falta web/{}: {}", f, e);
            return 1;
        }
        chmod(&destino, 0o644);
    }

    // 3) The manifest: the SHA-256 of EVERY file + its destination.
    let miembros: Vec<(&str, &str, u32)> = vec![
        ("bin/megadaemon-core", "prefijo/megadaemon-core", 0o755),
        // The forensics core in C: 26 KB, without dependencies, and it
        // works even when the daemon is broken.  It goes to the prefix so
        // that the phone always has it.
        ("bin/mddoctor", "prefijo/mddoctor", 0o755),
        // The colonel: the commander who restores the system and writes the
        // report for the other agent.  If it is not there, the bundle does
        // don't carry it (the loop warns) and the phone keeps working.
        ("bin/md-diagconn4agent", "prefijo/md-diagconn4agent", 0o755),
        // The NATIVE renewer of the Drive credential (2026-12-07):
        // replaces tools/renovar-drive.sh (which no longer exists).
        ("bin/md-drive-oauth", "prefijo/md-drive-oauth", 0o755),
        // F-03 (2026-12-11): the launcher of record goes to `service.d` and
        // the legacy monolith travels to the prefix as the fallback (the
        // launcher execs it when the binary is not there).
        (
            "deploy/99-megadaemon.rust.sh",
            "servicio/99-megadaemon.sh",
            0o755,
        ),
        (
            "deploy/99-megadaemon.sh",
            "prefijo/99-megadaemon.sh.completo",
            0o755,
        ),
        (
            "deploy/97-megadaemon-keeper.rust.sh",
            "servicio/97-megadaemon-keeper.sh",
            0o755,
        ),
        (
            "deploy/97-megadaemon-keeper.sh",
            "prefijo/97-megadaemon-keeper.sh.completo",
            0o755,
        ),
        (
            "deploy/98-cloudflared.rust.sh",
            "servicio/98-cloudflared.sh",
            0o755,
        ),
        (
            "deploy/98-cloudflared.sh",
            "prefijo/98-cloudflared.sh.completo",
            0o755,
        ),
        ("deploy/91-adb-tcp.sh", "servicio/91-adb-tcp.sh", 0o755),
        (
            "deploy/antigravity-task-runner.sh",
            "prefijo/antigravity-task-runner.sh",
            0o755,
        ),
        (
            "deploy/antigravity-task-supervisor.sh",
            "prefijo/antigravity-task-supervisor.sh",
            0o755,
        ),
        ("web/cockpit_v2.html", "prefijo/web/cockpit_v2.html", 0o644),
        ("web/webui_v2.css", "prefijo/web/webui_v2.css", 0o644),
        (
            "web/cockpit_template.html",
            "prefijo/web/cockpit_template.html",
            0o644,
        ),
    ];

    let mut build = "desconocido".to_string();
    if let Ok(s) = sha256_file(&binario.to_string_lossy()) {
        build = s.chars().take(7).collect();
    }

    let mut lista: Vec<Json> = Vec::new();
    for (origen, destino, modo) in &miembros {
        let p = stage.join(origen);
        if !p.is_file() {
            eprintln!("AVISO: falta {} en el bundle", origen);
            continue;
        }
        let sha = sha256_file(&p.to_string_lossy()).unwrap_or_default();
        let bytes = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        lista.push(Json::Obj(vec![
            ("origen".to_string(), Json::s(origen)),
            ("destino".to_string(), Json::s(destino)),
            ("modo".to_string(), Json::Int(*modo as i64)),
            ("sha256".to_string(), Json::owned(sha)),
            ("bytes".to_string(), Json::Int(bytes as i64)),
        ]));
    }

    let manifiesto = Json::Obj(vec![
        ("version".to_string(), Json::Int(1)),
        ("build".to_string(), Json::owned(build.clone())),
        ("prefijo".to_string(), Json::owned(prefijo)),
        ("ficheros".to_string(), Json::Arr(lista.clone())),
    ]);
    if let Err(e) = std::fs::write(stage.join("manifest.json"), manifiesto.pretty_indent(2)) {
        eprintln!("no se pudo escribir el manifiesto: {}", e);
        return 1;
    }
    println!("   manifiesto: {} ficheros, build {}", lista.len(), build);

    // 4) Pack it (reproducible: fixed mtime and stable order).
    let tar = Command::new("tar")
        .arg("--sort=name")
        .arg("--mtime=UTC 2020-01-01")
        .arg("--owner=0")
        .arg("--group=0")
        .arg("--numeric-owner")
        .arg("-czf")
        .arg(&salida)
        .arg("-C")
        .arg(&stage)
        .args(["manifest.json", "bin", "deploy", "web"])
        .output();
    match tar {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            eprint!("{}", String::from_utf8_lossy(&o.stderr));
            return 1;
        }
        Err(e) => {
            eprintln!("no se pudo ejecutar tar: {}", e);
            return 1;
        }
    }

    let bytes = std::fs::metadata(&salida).map(|m| m.len()).unwrap_or(0);
    println!("   bundle: {} B", bytes);
    let sha = sha256_file(&salida.to_string_lossy()).unwrap_or_default();
    let linea = format!("   sha256: {}", sha);
    let _ = std::fs::write(
        format!("{}.sha256", salida.display()),
        format!("{}\n", linea),
    );
    println!("{}", linea);
    0
}

// / The e_machine of an ELF (the offset 18, 2 bytes little endian): 183 =
// /aarch64, 62 = x86-64.  Empty when the file is not an ELF.
fn arquitectura(fichero: &Path) -> String {
    let Ok(datos) = std::fs::read(fichero) else {
        return String::new();
    };
    if datos.len() < 19 {
        return String::new();
    }
    datos[18].to_string()
}

/// Copies a file.
fn copiar(origen: &Path, destino: &Path) -> std::io::Result<()> {
    std::fs::copy(origen, destino)?;
    Ok(())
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
    #[cfg(not(unix))]
    {
        let _ = (fichero, modo);
    }
}

// / A temporary directory for the stage.
fn crea_stage() -> std::io::Result<PathBuf> {
    let base = std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".to_string());
    for n in 0..1000 {
        let p = PathBuf::from(&base).join(format!("md-bundle-{}-{}", std::process::id(), n));
        if std::fs::create_dir(&p).is_ok() {
            return Ok(p);
        }
    }
    Err(std::io::Error::other("no se pudo crear el temporal"))
}

// / Removes the stage when the tool ends.
struct StageGuard {
    ruta: PathBuf,
}

impl Drop for StageGuard {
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
    dir.join("deploy").join("99-megadaemon.sh").is_file()
        && dir.join("web").join("cockpit_v2.html").is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_arquitectura_de_un_elf() {
        // An ELF header with e_machine = 183 (aarch64) at the offset 18.
        let mut datos = vec![0u8; 64];
        datos[0] = 0x7f;
        datos[1] = b'E';
        datos[18] = 183;
        let ruta = std::env::temp_dir().join(format!("md-bundle-test-{}", std::process::id()));
        std::fs::write(&ruta, &datos).unwrap();
        assert_eq!(arquitectura(&ruta), "183");
        datos[18] = 62;
        std::fs::write(&ruta, &datos).unwrap();
        assert_eq!(arquitectura(&ruta), "62");
        std::fs::remove_file(&ruta).unwrap();
    }

    #[test]
    fn un_fichero_que_no_existe_no_tiene_arquitectura() {
        assert_eq!(arquitectura(Path::new("/no/existe/nada")), "");
    }

    #[test]
    fn un_fichero_corto_no_tiene_arquitectura() {
        let ruta = std::env::temp_dir().join(format!("md-bundle-corto-{}", std::process::id()));
        std::fs::write(&ruta, b"abc").unwrap();
        assert_eq!(arquitectura(&ruta), "");
        std::fs::remove_file(&ruta).unwrap();
    }
}
