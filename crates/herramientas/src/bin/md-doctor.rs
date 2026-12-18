// md-doctor -- the native twin of `deploy/md-doctor.sh`.
//
// WHAT IT REPLACES
// ----------------
// The shim of the phone that installs the latest forensics and runs the
// native `mddoctor` to audit, recover and repair.
//
// THE CONTRACT
// ------------
// The SAME arguments, the SAME stdout, the SAME stderr, the SAME exit code
// and the SAME files written, byte for byte.  The proof is the differential
// test of `crates/herramientas/tests/diferencial_deploy.rs`, which runs
// this binary and the shell with the same fake inputs (a fake forensics, a
// fake curl, a fake repository) and compares the bytes.
//
// THE BUGS THAT THE TWIN KEEPS (they are part of the behavior)
// --------------------------------------------------------------
// The twin reproduces the behavior of the shell EXACTLY, and the shell has
// three defects that the test proves and that the report names:
//
//   1. the notes of the download are captured with the path (the function
//      prints them to its stdout, which the caller captures), so the path
//      of the downloaded forensics is polluted and never works,
//   2. the code of the steps that run through a pipe is the code of `sed`
//      (always 0), so the "worst of all" of the summary is always 0 and
//      the shim always ends with 0,
//   3. the step that runs the forensics is the one that decides the code of
//      the exit, but its code is the code of the pipe.
//
// USAGE: md-doctor [--solo-auditar|--solo] [--pc] [--json] [--espera N]

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

/// The counter of the temporary files of the merged output.
static CONTADOR: AtomicU64 = AtomicU64::new(1);

/// The help of the tool: the header of the script (the lines 2 to 40 with
/// the leading "# " removed, exactly like the `sed` of the shell).
const AYUDA: &str = r###"=============================================================================
md-doctor.sh — THE SHIM: install the latest of the latest and run the
most robust forensic tool out there (mddoctor) for
               AUDITAR, RECUPERAR, REPARAR, ACTUALIZAR y CORREGIR.

sh deploy/md-doctor.sh # on mobile (root)
sh deploy/md-doctor.sh --pc # from PC (by adb)
sh deploy/md-doctor.sh --audit-only # DOES NOT touch anything: maximum diagnostic
  sh deploy/md-doctor.sh --json           # salida en JSON
sh deploy/md-doctor.sh --wait 10 # more margin for /health

-----------------------------------------------------------------------------
WHY A SHIM AND NOT ANOTHER AUDIT SCRIPT
-----------------------------------------------------------------------------
  La lógica de verdad ya es NATIVA: `mddoctor` (crate `megadaemon-forense`,
  `crates/forense`, sin dependencias y `no_std`) tiene los modos
  `doctor`, `salud`, `entorno`, `scan`, `repair`, `reconectar`, `recover` y
  `todo`.  Este fichero NO reimplementa nada: se limita a
1) leave the most recent installed (the forensic + the daemon), and
2) call the tool with the correct flags.
Its own work: solving WHERE the binary is (the bundle meta leaves it
  en `<prefijo>/bin/mddoctor`), instalarlo si falta (release o build local)
  y encadenar el diagnóstico de la RED desde el PC (`tools/md_doctor.py`).

-----------------------------------------------------------------------------
GARANTÍAS
-----------------------------------------------------------------------------
  * No imprime NINGUNA credencial (la clave sale como `sha16`).
  * `--solo-auditar` NO toca nada: es un informe puro.
* A failed step does NOT cut the shim: it is noted and followed (the code of
final output is the WORST of all).
* Forensics is checked BY VALUE (sha256) when downloaded.
=============================================================================

set -u

-----------------------------------------------------------------------------
AJUSTES
-----------------------------------------------------------------------------
"###;

/// The repository of the releases.
const REPO: &str = "boolforge/megadaemon";

fn main() {
    std::process::exit(real_main());
}

/// The root of the repository (the environment wins: the differential test
/// points it at the fake repository of the sandbox).
fn raiz() -> PathBuf {
    if let Ok(v) = env::var("MEGADAEMON_REPO") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    megadaemon_herramientas::repo::root()
}

/// A note of the report (the stdout).
fn nota(mensaje: &str) {
    println!("    {mensaje}");
}

/// The header of a step (the stdout).
fn paso(mensaje: &str) {
    println!();
    println!("=== {mensaje} ===");
}

/// A warning (the stderr).
fn fallo(mensaje: &str) {
    eprintln!("    [AVISO] {mensaje}");
}

/// Whether the file is there and can be run.
fn ejecutable(ruta: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(ruta) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// The path of a program of the PATH (the `command -v` of the shell).
fn en_el_path(programa: &str) -> Option<String> {
    let path = env::var("PATH").ok()?;
    for dir in path.split(':') {
        if dir.is_empty() {
            continue;
        }
        let p = Path::new(dir).join(programa);
        if ejecutable(&p) {
            return Some(p.to_string_lossy().to_string());
        }
    }
    None
}

/// The state of the shim.
struct Shim {
    /// The root of the repository.
    raiz: PathBuf,
    /// The prefix of the installation.
    prefijo: String,
    /// The margin for the health check.
    espera: String,
    /// The audit only (it touches nothing).
    solo_auditar: bool,
    /// The mode from the PC.
    modo_pc: bool,
    /// The answer in JSON.
    salida_json: bool,
    /// The forensics that runs.
    mddoctor: String,
    /// The worst code of the steps.
    peor_rc: i32,
}

fn real_main() -> i32 {
    let argumentos: Vec<String> = env::args().skip(1).collect();
    let mut prefijo = variable("MEGADAEMON_PREFIX", "/data/local/tmp/megadaemon");
    if prefijo.is_empty() {
        prefijo = "/data/local/tmp/megadaemon".to_string();
    }
    let mut espera = variable("MD_ESPERA", "3");
    if espera.is_empty() {
        espera = "3".to_string();
    }
    let mut solo_auditar = false;
    let mut modo_pc = false;
    let mut salida_json = false;

    // The arguments (the order of the shell).
    let mut i = 0usize;
    while i < argumentos.len() {
        match argumentos[i].as_str() {
            "--solo-auditar" | "--solo" => solo_auditar = true,
            "--pc" => modo_pc = true,
            "--json" => salida_json = true,
            "--espera" => {
                // The shell shifts here and the value is the next argument
                // (or the default when there is none).
                i += 1;
                espera = argumentos.get(i).cloned().unwrap_or_default();
                if espera.is_empty() {
                    espera = "3".to_string();
                }
            }
            arg if arg.starts_with("--espera=") => {
                espera = arg["--espera=".len()..].to_string();
            }
            "-h" | "--help" => {
                print!("{AYUDA}");
                let _ = std::io::stdout().flush();
                return 0;
            }
            otro => fallo(&format!("opción desconocida: {otro} (mira --help)")),
        }
        i += 1;
    }

    let mut shim = Shim {
        raiz: raiz(),
        prefijo,
        espera,
        solo_auditar,
        modo_pc,
        salida_json,
        mddoctor: String::new(),
        peor_rc: 0,
    };

    // 0) The environment.
    let movil = es_movil();
    let root = es_root();
    let adb = en_el_path("adb").is_some();
    let arq = arquitectura();
    paso("0. ENTORNO");
    nota(&format!(
        "movil: {movil}   root: {root}   arq: {arq}   adb: {adb}"
    ));
    let modo = if shim.solo_auditar {
        "solo-auditar"
    } else {
        "reparar+recuperar"
    };
    nota(&format!(
        "prefijo: {}   espera: {}s   modo: {modo}",
        shim.prefijo, shim.espera
    ));

    // 1) Install the latest of the latest.
    paso("1. INSTALAR (forense + daemon)");
    shim.mddoctor = instalar_forense(&mut shim);
    if shim.mddoctor.is_empty() {
        fallo("NO HAY FORENSE: no se puede auditar (se continúa con el resto)");
    } else {
        let ver = version_de(&shim.mddoctor);
        if ver.is_empty() {
            nota("forense: version desconocida");
        } else {
            nota(&format!("forense: {ver}"));
        }
    }

    // 1.b) The daemon (the release that installs the bundle with rollback).
    if !shim.solo_auditar {
        let mdo = shim.raiz.join("deploy/mdo.sh");
        let oneliner = shim.raiz.join("deploy/megadaemon-oneliner.sh");
        if movil && mdo.is_file() {
            paso("1.b. ACTUALIZAR EL DAEMON (última release, atómico con rollback)");
            let mut cmd = Command::new("sh");
            cmd.arg(&mdo);
            ejecutar_indentado(cmd);
            shim.acumula(0);
            // The bundle may bring the forensics to another place.
            if let Some(nuevo) = buscar_mddoctor(&shim) {
                if !nuevo.is_empty() && nuevo != shim.mddoctor {
                    shim.mddoctor = nuevo;
                }
            }
        } else if shim.modo_pc && oneliner.is_file() {
            paso("1.b. ACTUALIZAR EL DAEMON desde el PC (por adb)");
            let mut cmd = Command::new("sh");
            cmd.arg(&oneliner).arg("--pc");
            ejecutar_indentado(cmd);
            shim.acumula(0);
        } else {
            nota(&format!(
                "no se actualiza el daemon aquí (móvil={movil} modo_pc={}): se audita el estado actual",
                shim.modo_pc
            ));
        }
    }

    // 2) The forensic audit.
    if !shim.mddoctor.is_empty() {
        paso("2. AUDITAR + RECUPERAR + REPARAR (mddoctor todo)");
        let mut cmd = Command::new(&shim.mddoctor);
        cmd.arg("todo");
        if !shim.solo_auditar {
            cmd.arg("--apply");
        }
        cmd.arg("--espera").arg(&shim.espera);
        if shim.salida_json {
            cmd.arg("--json");
        }
        ejecutar_indentado(cmd);
        shim.acumula(0);
        // 2.b) The kit of the channels (root, on the phone).
        let channels = shim.raiz.join("deploy/recover_channels.sh");
        if movil && root && channels.is_file() {
            paso("2.b. KIT DE CANALES (root, en el móvil)");
            let mut cmd = Command::new("sh");
            cmd.arg(&channels);
            ejecutar_indentado(cmd);
            shim.acumula(0);
        }
    } else {
        paso("2. AUDITORÍA");
        fallo("sin forense: no hay auditoría");
    }

    // 3) From the PC: the whole chain.
    if shim.modo_pc || !movil {
        let doctor_py = shim.raiz.join("tools/md_doctor.py");
        if doctor_py.is_file() && en_el_path("python3").is_some() {
            paso("3. LA CADENA COMPLETA (móvil · red · relay · credencial)");
            let mut cmd = Command::new("python3");
            cmd.arg(&doctor_py);
            if shim.salida_json {
                cmd.arg("--json");
            }
            ejecutar_indentado(cmd);
            shim.acumula(0);
        }
        let recuperar = shim.raiz.join("deploy/phone-recover-from-pc.sh");
        if adb && recuperar.is_file() {
            if adb_lista_un_dispositivo() {
                paso("3.b. RECUPERACIÓN DESDE EL PC (adb)");
                let mut cmd = Command::new("sh");
                cmd.arg(&recuperar);
                ejecutar_indentado(cmd);
                shim.acumula(0);
            } else {
                nota("adb no ve ningun movil listo (offline o sin permiso): se omite");
            }
        }
    }

    // 4) The summary.
    paso("4. RESUMEN");
    match shim.peor_rc {
        0 => nota("TODO VERDE (0)"),
        1 => nota("hay AVISOS (1)"),
        2 => nota(" hay CRITICOS (2): mira el informe de arriba"),
        otro => nota(&format!("codigo {otro} (3 = uso incorrecto)")),
    }
    nota(&format!(
        "para el detalle: mddoctor todo --json --espera {}",
        shim.espera
    ));
    shim.peor_rc
}

impl Shim {
    /// The worst code of the steps (the shell's `acumula`).
    fn acumula(&mut self, codigo: i32) {
        if codigo > self.peor_rc {
            self.peor_rc = codigo;
        }
    }
}

/// A variable of the environment with the default of the shell.
fn variable(nombre: &str, defecto: &str) -> String {
    match env::var(nombre) {
        Ok(v) if !v.is_empty() => v,
        _ => defecto.to_string(),
    }
}

/// Whether the machine is a phone (`/data/adb`, `/system/build.prop` or
/// `ANDROID_ROOT`).
fn es_movil() -> bool {
    Path::new("/data/adb").is_dir()
        || Path::new("/system/build.prop").is_file()
        || env::var("ANDROID_ROOT").map(|v| !v.is_empty()).unwrap_or(false)
}

/// Whether the process is the root.
fn es_root() -> bool {
    let salida = Command::new("id")
        .arg("-u")
        .stderr(Stdio::null())
        .output();
    match salida {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim() == "0",
        _ => false,
    }
}

/// The architecture of the machine.
fn arquitectura() -> String {
    let salida = Command::new("uname").arg("-m").stderr(Stdio::null()).output();
    match salida {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .trim_end_matches('\n')
            .to_string(),
        _ => "?".to_string(),
    }
}

/// Where the forensics is (the first candidate that is there and that can
/// run, or the one of the PATH).
fn buscar_mddoctor(shim: &Shim) -> Option<String> {
    let raiz = shim.raiz.display().to_string();
    let candidatos = [
        env::var("MDDOCTOR").unwrap_or_default(),
        format!("{}/bin/mddoctor", shim.prefijo),
        format!("{raiz}/dist/mddoctor-rust-android-arm64"),
        format!("{raiz}/dist/mddoctor-rust-host"),
        format!("{raiz}/dist/mddoctor-android-arm64"),
        format!("{raiz}/dist/mddoctor"),
        format!("{raiz}/tools/mddoctor"),
    ];
    for c in candidatos {
        if c.is_empty() {
            continue;
        }
        let p = Path::new(&c);
        if !p.is_file() {
            continue;
        }
        if !ejecutable(p) {
            continue;
        }
        return Some(c);
    }
    en_el_path("mddoctor")
}

/// The version of the forensics (the first line of `--version`).
fn version_de(binario: &str) -> String {
    let salida = Command::new(binario)
        .arg("--version")
        .stderr(Stdio::null())
        .output();
    match salida {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .to_string(),
        Err(_) => String::new(),
    }
}

/// Installs the forensics and returns its path ("" when there is none).
fn instalar_forense(shim: &mut Shim) -> String {
    if let Some(p) = buscar_mddoctor(shim) {
        nota(&format!("forense: {p}"));
        return p;
    }
    nota("no hay forense instalado: se intenta construirlo");
    let mut binario = String::new();
    // The build of the forensics of the repository.
    if en_el_path("cargo").is_some() && shim.raiz.join("crates/forense").is_dir() {
        let mut cmd = Command::new("sh");
        cmd.arg(shim.raiz.join("tools/build-forense.sh"))
            .current_dir(&shim.raiz)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(estado) = cmd.status() {
            if estado.success() {
                binario = buscar_mddoctor(shim).unwrap_or_default();
                if !binario.is_empty() {
                    nota(&format!("forense compilado: {binario}"));
                }
            }
        }
    }
    if binario.is_empty() {
        binario = descargar_mddoctor(shim).unwrap_or_default();
    }
    if !binario.is_empty() {
        nota(&format!("forense descargado: {binario}"));
    }
    binario
}

/// Downloads the forensics of the latest release and verifies it by value.
///
/// The value that it returns is the STDOUT of the function of the shell, and
/// that stdout carries the notes of the download: the path of the downloaded
/// forensics is polluted with them (the defect that the shell has).
fn descargar_mddoctor(shim: &Shim) -> Option<String> {
    if en_el_path("curl").is_none() {
        fallo("sin curl: no puedo descargar el forense");
        return None;
    }
    if en_el_path("sha256sum").is_none() {
        fallo("sin sha256sum: no puedo verificar el forense");
        return None;
    }
    // The temporary file (the `mktemp` of the shell, with its fallback).
    let tmp = match Command::new("mktemp").stderr(Stdio::null()).output() {
        Ok(o) if o.status.success() => {
            let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if t.is_empty() {
                format!("/tmp/mddoctor.{}", std::process::id())
            } else {
                t
            }
        }
        _ => format!("/tmp/mddoctor.{}", std::process::id()),
    };
    // The tag of the latest release.
    let url_api = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let salida = Command::new("curl")
        .args(["-fsSL", "--retry", "2", "--max-time", "20"])
        .arg(&url_api)
        .stderr(Stdio::null())
        .output();
    let cuerpo = match salida {
        Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
        Err(_) => String::new(),
    };
    let tag = primer_tag(&cuerpo);
    if tag.is_empty() {
        fallo("no se pudo resolver la última release");
        let _ = fs::remove_file(&tmp);
        return None;
    }
    let url = if arquitectura() == "aarch64" {
        format!("https://github.com/{REPO}/releases/download/{tag}/mddoctor-android-arm64")
    } else {
        format!("https://github.com/{REPO}/releases/download/{tag}/mddoctor")
    };
    // The notes of the function go to its stdout, and the caller captures
    // them with the path: this is the defect of the shell.
    let mut capturado = format!("    descargando el forense de {tag}\n");
    let descarga = Command::new("curl")
        .args(["-fsSL", "--retry", "3", "--max-time", "60"])
        .arg(&url)
        .arg("-o")
        .arg(&tmp)
        .output();
    let ok = match descarga {
        Ok(o) => o.status.success(),
        Err(_) => false,
    };
    if !ok {
        fallo(&format!("fallo la descarga de {url}"));
        let _ = fs::remove_file(&tmp);
        return None;
    }
    let hash = Command::new("curl")
        .args(["-fsSL", "--retry", "2", "--max-time", "20"])
        .arg(format!("{url}.sha256"))
        .arg("-o")
        .arg(format!("{tmp}.sha256"))
        .stderr(Stdio::null())
        .status();
    match hash {
        Ok(estado) if estado.success() => {
            let verifica = Command::new("sha256sum")
                .arg("-c")
                .arg(format!("{tmp}.sha256"))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            match verifica {
                Ok(estado) if estado.success() => capturado.push_str("    sha256: OK\n"),
                _ => {
                    fallo("sha256: NO CUADRA (descartado)");
                    let _ = fs::remove_file(&tmp);
                    let _ = fs::remove_file(format!("{tmp}.sha256"));
                    return None;
                }
            }
        }
        _ => capturado.push_str("    sin .sha256 publicado: se usa sin verificar (aviso)\n"),
    }
    let _ = Command::new("chmod").arg("755").arg(&tmp).status();
    capturado.push_str(&tmp);
    Some(capturado)
}

/// The tag of the release (the `sed` of the shell: the LAST `"tag_name"` of
/// the line, and the first line that matches).
fn primer_tag(cuerpo: &str) -> String {
    for linea in cuerpo.lines() {
        let Some(ultimo) = linea.rfind("\"tag_name\"") else {
            continue;
        };
        let resto = &linea[ultimo + "\"tag_name\"".len()..];
        let trimmed = resto.trim_start_matches([' ', '\t']);
        let Some(tras_colon) = trimmed.strip_prefix(':') else {
            continue;
        };
        let trimmed = tras_colon.trim_start_matches([' ', '\t']);
        let Some(concomillas) = trimmed.strip_prefix('"') else {
            continue;
        };
        let Some(cierre) = concomillas.find('"') else {
            continue;
        };
        return concomillas[..cierre].to_string();
    }
    String::new()
}

/// Whether `adb devices` sees a phone that is ready.
fn adb_lista_un_dispositivo() -> bool {
    let salida = Command::new("adb")
        .arg("devices")
        .stderr(Stdio::null())
        .output();
    match salida {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .any(|l| l.ends_with("device")),
        Err(_) => false,
    }
}

/// Runs a program and prints its output (stdout and stderr merged) with the
/// four spaces of the `sed 's/^/    /'` of the shell.
fn ejecutar_indentado(mut cmd: Command) {
    let id = CONTADOR.fetch_add(1, Ordering::Relaxed);
    let ruta = env::temp_dir().join(format!("md-doctor-{}-{id}", std::process::id()));
    let salida = match fs::File::create(&ruta) {
        Ok(f) => match f.try_clone() {
            Ok(f2) => {
                cmd.stdout(Stdio::from(f)).stderr(Stdio::from(f2));
                let _ = cmd.status();
                Some(fs::read(&ruta).unwrap_or_default())
            }
            Err(_) => None,
        },
        Err(_) => None,
    };
    let _ = fs::remove_file(&ruta);
    let Some(datos) = salida else { return };
    let texto = String::from_utf8_lossy(&datos).to_string();
    let mut partes: Vec<&str> = texto.split('\n').collect();
    let ultimo = partes.pop().unwrap_or("");
    let mut salida = String::new();
    for parte in partes {
        salida.push_str("    ");
        salida.push_str(parte);
        salida.push('\n');
    }
    if !ultimo.is_empty() {
        salida.push_str("    ");
        salida.push_str(ultimo);
    }
    let _ = std::io::stdout().write_all(salida.as_bytes());
    let _ = std::io::stdout().flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_primer_tag_es_el_ultimo_de_la_linea() {
        let cuerpo = "{\"tag_name\": \"v1\", \"tag_name\": \"v2\"}";
        assert_eq!(primer_tag(cuerpo), "v2");
        assert_eq!(primer_tag("{\"name\": \"x\"}"), "");
    }

    #[test]
    fn la_ayuda_es_el_cabecero_del_script() {
        assert!(AYUDA.contains("md-doctor.sh"));
        assert!(!AYUDA.starts_with('#'));
    }
}
