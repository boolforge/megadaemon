// md-levantar-instancia -- leave the local instance standing.
//
// THE NATIVE PORT of `tools/levantar_instancia.sh` (168 lines).
//
// The runbook (`docs/RUNBOOK_PRODUCCION.md`) explains WHY; this is the HOW
// in an order.  Everything is verifiable: each step says what it checked and
// what has to come out.
//
// THE USAGE (the same as the script)
// ----------------------------------
//   md-levantar-instancia diagnosis  # what is good and what is missing
//   md-levantar-instancia mobile      # download the ARM64, verify it, upload
//     md-levantar-instancia mobile --bin <path> --serial <adb-serial>
//   md-levantar-instancia relay        # the steps of the relay of the PC
//
// MEASURED (2026-11-21):
// * the 403 of the swarm is NOT an "expired key": the daemon looks for its
//   key in /data/user/0/com.agy/files/megadaemon/state and the installer
//   leaves it at /data/local/tmp/megadaemon/state;
// * the quick tunnel of the phone died from NXDOMAIN => there is no public
//   channel;
// * the sandbox of the swarm is ONLY egress => the relay lives in the PC;
// * `phone_finalize.sh` was the only glue, but it had the release FIXED to
//   a retired binary => now it uses the latest one (and it does not depend
//   on curl).

use megadaemon_herramientas::proc;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The API of the releases of GitHub.
const RELEASES_API: &str = "https://api.github.com/repos/boolforge/megadaemon/releases/latest";

/// The asset ARM64 (the one that lives in the phone).
const ASSET: &str = "megadaemon-core-android-arm64";

fn main() {
    let args: Vec<String> = env::args().collect();
    let programa = args
        .first()
        .cloned()
        .unwrap_or_else(|| "md-levantar-instancia".to_string());
    let repo = raiz_del_repo();
    let work = PathBuf::from(env::var("TMPDIR").unwrap_or_else(|_| "/tmp".to_string()))
        .join("md-instancia");
    let _ = fs::create_dir_all(&work);

    let comando = args.get(1).map(|s| s.as_str()).unwrap_or("diagnostico");
    match comando {
        "diagnostico" => diagnostico(&repo, &work),
        "movil" => movil(&repo, &work, &args[2..]),
        "relay" => relay(&repo),
        _ => {
            eprintln!("uso: {programa} {{diagnostico|movil|relay}}");
            std::process::exit(2);
        }
    }
}

/// The root of the repository (the parent of the crate of this tool).
fn raiz_del_repo() -> PathBuf {
    let manifiesto = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifiesto
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The headline of the tool.
fn say(texto: &str) {
    println!("\u{1b}[1m[instancia]\u{1b}[0m {texto}");
}

/// A step that went well.
fn ok(texto: &str) {
    println!("  \u{2713} {texto}");
}

/// A step that is not a problem (yet).
fn warn(texto: &str) {
    println!("  ! {texto}");
}

/// A step that failed: the run stops here.
fn die(texto: &str) -> ! {
    eprintln!("  \u{2717} {texto}");
    std::process::exit(1);
}

/// The four checks of the diagnosis.
fn diagnostico(repo: &Path, work: &Path) {
    say("1/4 release publicado");
    let tag = latest_tag(work);
    match &tag {
        Some(t) => ok(&format!("último release: {t}")),
        None => warn("no se pudo consultar la API de GitHub"),
    }

    say("2/4 artefacto ARM64 y su sha256");
    if let Some(t) = &tag {
        let (url_bin, url_sha) = urls_del_artefacto(t);
        if descargar(&url_bin, &work.join(ASSET)).is_ok()
            && descargar(&url_sha, &work.join(format!("{ASSET}.sha256"))).is_ok()
        {
            chmod(&work.join(ASSET), 0o755);
            if puerta_de_aceptacion(repo, &work.join(ASSET)) {
                ok(&format!("artefacto listo en {}/{}", work.display(), ASSET));
            } else {
                die("el artefacto NO pasa la puerta de aceptación: no lo subas");
            }
        } else {
            warn("no se pudo descargar el release (¿sin red?)");
        }
    }

    say("3/4 canal desde el móvil");
    let url = url_del_tunel(work);
    match url {
        Some(u) => {
            let code = estado_del_tunel(&u);
            match code.as_str() {
                "200" => ok(&format!("el túnel del móvil responde 200 en {u}")),
                "403" | "401" => warn(&format!(
                    "el túnel responde {code}: llega el daemon ⇒ es la CREDENCIAL (ver §2.2 del runbook)"
                )),
                "530" => warn("el túnel responde 530: el relay vive pero el MÓVIL no está conectado"),
                "000" => warn(
                    "el túnel responde 000: no resuelve o no hay ruta (¿el cloudflared del móvil está muerto?)",
                ),
                _ => warn(&format!("el túnel responde {code}")),
            }
        }
        None => warn("no se encontró la URL del túnel (state/tunnel.url en el móvil)"),
    }

    say("4/4 ¿tienes adb y un móvil?");
    if proc::which("adb").is_some() {
        let devs = dispositivos_adb();
        if devs.is_empty() {
            warn("adb no ve ningún móvil en estado 'device'");
        } else {
            ok(&format!("adb ve: {devs}"));
        }
    } else {
        warn("no hay 'adb' (instala platform-tools) ⇒ los pasos del móvil los hace otro");
    }

    println!();
    println!("  PASOS QUE QUEDAN (en el móvil, con root):");
    println!("    su -mm -c 'sh /data/local/tmp/megadaemon/phone_finalize.sh'");
    println!("      (credencial + binario oficial + CSC legal + reinicio + túnel + mediciones)");
    println!("  Y en el PC, para la URL estable:");
    println!(
        "    sudo crates/pc/target/release/md-relay diagnose && sudo crates/pc/target/release/md-relay install"
    );
}

/// The download of the ARM64 and its push to the phone.
fn movil(repo: &Path, work: &Path, args: &[String]) {
    // The script read `--bin` and never used it (the asset comes from the
    // release): the flag is still accepted.
    let mut _bin = String::new();
    let mut serial = String::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--bin" => {
                _bin = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--serial" => {
                serial = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            _ => i += 1,
        }
    }

    say("descargando el último release");
    let Some(tag) = latest_tag(work) else {
        die("no se pudo resolver el último release");
    };
    ok(&format!("release {tag}"));
    let (url_bin, url_sha) = urls_del_artefacto(&tag);
    if descargar(&url_bin, &work.join(ASSET)).is_err() {
        die(&format!("no se pudo descargar {ASSET}"));
    }
    if descargar(&url_sha, &work.join(format!("{ASSET}.sha256"))).is_err() {
        die("no se pudo descargar el .sha256");
    }
    chmod(&work.join(ASSET), 0o755);
    say("puerta de aceptación");
    if !puerta_de_aceptacion(repo, &work.join(ASSET)) {
        die("el artefacto NO vale: no se sube");
    }
    say("subiendo al móvil");
    let push = pc_bin(repo, "md-push");
    let mut argumentos = vec!["--bin".to_string(), work.join(ASSET).to_string_lossy().to_string()];
    if !serial.is_empty() {
        argumentos.push("--serial".to_string());
        argumentos.push(serial);
    }
    let referencias: Vec<&str> = argumentos.iter().map(|s| s.as_str()).collect();
    let salida = Command::new(&push)
        .args(&referencias)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !salida {
        die("el push falló (¿adb? ¿root? ¿el móvil saturado?)");
    }
    ok("binario subido; falta el paso 0 de la credencial (phone_finalize.sh)");
    println!();
    println!("  SIGUIENTE (en el móvil, con root) — credencial + CSC legal + túnel:");
    println!("    su -mm -c 'sh /data/local/tmp/megadaemon/phone_finalize.sh'");
    println!("  y comprueba:");
    println!(
        "    su -mm -c 'curl -s -o /dev/null -w \"%{{http_code}}\\n\" http://127.0.0.1:9090/health'   # 200"
    );
}

/// The relay of the PC (the stable URL for the agents).
fn relay(repo: &Path) {
    say("relay del PC (URL estable para los agentes)");
    let uid = proc::run("id", &["-u"])
        .map(|o| o.stdout.trim().to_string())
        .unwrap_or_default();
    if uid != "0" {
        warn("hace falta root (sudo) para instalar caddy y el certificado");
    }
    say("diagnóstico");
    let md_relay = pc_bin(repo, "md-relay");
    let _ = Command::new(&md_relay).arg("diagnose").status();
    println!("  Si el diagnóstico dice que el móvil no aparece por el beacon LAN:");
    println!("    export MEGADAEMON_PHONE_IP=<ip-del-móvil>");
    println!("  y luego:");
    println!("    sudo crates/pc/target/release/md-relay install");
    println!("  (necesita el token de DuckDNS en ~/.mavis/duckdns.token, 0600)");
}

/// The URLs of the asset and of its sha256.
fn urls_del_artefacto(tag: &str) -> (String, String) {
    let base = format!("https://github.com/boolforge/megadaemon/releases/download/{tag}");
    (format!("{base}/{ASSET}"), format!("{base}/{ASSET}.sha256"))
}

/// The tag of the latest release (the `grep` and the `sed` of the shell).
fn latest_tag(work: &Path) -> Option<String> {
    let destino = work.join("rel.json");
    if descargar_silencioso(RELEASES_API, &destino).is_err() {
        return None;
    }
    let texto = fs::read_to_string(&destino).ok()?;
    for linea in texto.lines() {
        let Some(encontrado) = coincidencia_de_tag(linea) else {
            continue;
        };
        return Some(sed_del_tag(&encontrado));
    }
    None
}

/// The match of `grep -oE '"tag_name"[[:space:]]*:[[:space:]]*"[^"]+"'`.
fn coincidencia_de_tag(linea: &str) -> Option<String> {
    const CLAVE: &str = "\"tag_name\"";
    let pos = linea.find(CLAVE)?;
    let resto = &linea[pos + CLAVE.len()..];
    let resto = resto.trim_start();
    let resto = resto.strip_prefix(':')?.trim_start();
    let resto = resto.strip_prefix('"')?;
    let fin = resto.find('"')?;
    let valor = &resto[..fin];
    Some(format!("{CLAVE}: \"{valor}\""))
}

/// The `sed 's/.*"\(v[^"]*\)"/\1/'` of the shell.
///
/// The greedy `.*` takes the LAST quote that is followed by a `v`: when
/// the tag does not start with a `v` the match does not happen and the
/// line is printed as it is.
fn sed_del_tag(m: &str) -> String {
    let caracteres: Vec<char> = m.chars().collect();
    let mut ultimo: Option<usize> = None;
    for (i, c) in caracteres.iter().enumerate() {
        if *c == '"' && i + 1 < caracteres.len() && caracteres[i + 1] == 'v' {
            ultimo = Some(i);
        }
    }
    match ultimo {
        Some(i) => {
            let cola: String = caracteres[i + 1..].iter().collect();
            match cola.find('"') {
                Some(f) => cola[..f].to_string(),
                None => cola,
            }
        }
        None => m.to_string(),
    }
}

/// The URL of the tunnel (the file of the state, or the log of cloudflared).
fn url_del_tunel(work: &Path) -> Option<String> {
    if let Ok(texto) = fs::read_to_string(work.join("tunnel.url")) {
        let t = texto.trim_end_matches('\n');
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    let log = fs::read_to_string(work.join("cloudflared.log")).ok()?;
    for linea in log.lines() {
        if let Some(url) = coincide_tunel(linea) {
            return Some(url);
        }
    }
    None
}

/// The match of `grep -oE 'https://[a-z0-9-]+\.trycloudflare\.com'`.
fn coincide_tunel(linea: &str) -> Option<String> {
    let inicio = linea.find("https://")?;
    let resto = &linea[inicio + 8..];
    let fin = resto
        .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
        .unwrap_or(resto.len());
    let host = &resto[..fin];
    if host.is_empty() {
        return None;
    }
    if !linea[inicio + 8 + fin..].starts_with(".trycloudflare.com") {
        return None;
    }
    Some(format!("https://{host}.trycloudflare.com"))
}

/// The status of the tunnel.
///
/// The shell did `curl ... || echo 000`: curl ALREADY prints its own
/// `000` when there is no connection, so the captured text was `000000`
/// and the generic message was used.  This keeps that behavior.
fn estado_del_tunel(url: &str) -> String {
    let destino = format!("{}/health", url.trim_end_matches('/'));
    match Command::new("curl")
        .args(["-s", "-o", "/dev/null", "-w", "%{http_code}", "--max-time", "15"])
        .arg(&destino)
        .output()
    {
        Ok(s) if s.status.success() => {
            String::from_utf8_lossy(&s.stdout).trim().to_string()
        }
        Ok(s) => {
            let propio = String::from_utf8_lossy(&s.stdout).trim().to_string();
            format!("{propio}000")
        }
        Err(_) => "000000".to_string(),
    }
}

/// The serials that `adb devices` sees in the state `device`.
fn dispositivos_adb() -> String {
    let Some(salida) = proc::run("adb", &["devices"]) else {
        return String::new();
    };
    let mut fuera = String::new();
    for (i, linea) in salida.stdout.lines().enumerate() {
        if i == 0 {
            continue;
        }
        let campos: Vec<&str> = linea.split_whitespace().collect();
        if campos.len() >= 2 && campos[1] == "device" {
            fuera.push_str(campos[0]);
            fuera.push(' ');
        }
    }
    fuera
}

/// Downloads a file (with curl, or with python3 when there is no curl).
fn descargar(url: &str, destino: &Path) -> Result<(), String> {
    if proc::which("curl").is_some() {
        let salida = Command::new("curl")
            .args(["-fsSL", "-o"])
            .arg(destino)
            .arg(url)
            .output()
            .map_err(|e| format!("{e}"))?;
        if !salida.status.success() {
            let err = String::from_utf8_lossy(&salida.stderr).trim().to_string();
            return Err(format!("curl: {err}"));
        }
        return Ok(());
    }
    let script = "import sys,urllib.request as u; open(sys.argv[2],'wb').write(u.urlopen(sys.argv[1],timeout=120).read())";
    let salida = Command::new("python3")
        .args(["-c", script])
        .arg(url)
        .arg(destino)
        .output()
        .map_err(|e| format!("{e}"))?;
    if !salida.status.success() {
        let err = String::from_utf8_lossy(&salida.stderr).trim().to_string();
        return Err(format!("python3: {err}"));
    }
    Ok(())
}

/// The download whose errors do NOT reach the screen.
fn descargar_silencioso(url: &str, destino: &Path) -> Result<(), String> {
    let salida = Command::new("curl")
        .args(["-fsSL", "-o"])
        .arg(destino)
        .arg(url)
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("{e}"))?;
    if !salida.status.success() {
        return Err("curl failed".to_string());
    }
    Ok(())
}

/// The gate of the release (it stays in the shell: it is CI infrastructure).
fn puerta_de_aceptacion(repo: &Path, artefacto: &Path) -> bool {
    let script = repo.join("tools/acceptance_release.sh");
    Command::new("bash")
        .arg(&script)
        .arg(artefacto)
        .arg("arm64")
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// The path of a tool of the PC (it is built when it is not there).
fn pc_bin(repo: &Path, nombre: &str) -> PathBuf {
    let binario = repo.join("crates/pc/target/release").join(nombre);
    if !es_ejecutable(&binario) {
        let manifiesto = repo.join("crates/pc/Cargo.toml");
        let _ = Command::new("cargo")
            .args(["build", "--release", "--manifest-path"])
            .arg(&manifiesto)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .status();
    }
    binario
}

/// Whether a file can be run.
fn es_ejecutable(ruta: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(ruta) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// Changes the mode of a file.
fn chmod(ruta: &Path, modo: u32) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(m) = fs::metadata(ruta) {
        let mut p = m.permissions();
        p.set_mode(modo);
        let _ = fs::set_permissions(ruta, p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_tag_se_lee_de_la_linea() {
        let linea = "  \"tag_name\": \"v13.4.0\",";
        let m = coincidencia_de_tag(linea).unwrap();
        assert_eq!(sed_del_tag(&m), "v13.4.0");
    }

    #[test]
    fn un_tag_sin_v_se_imprime_como_estaba() {
        let linea = "  \"tag_name\": \"13.4.0\",";
        let m = coincidencia_de_tag(linea).unwrap();
        assert_eq!(sed_del_tag(&m), "\"tag_name\": \"13.4.0\"");
    }

    #[test]
    fn la_url_del_tunel_se_acepta() {
        assert_eq!(
            coincide_tunel("x https://abc-def.trycloudflare.com y").as_deref(),
            Some("https://abc-def.trycloudflare.com")
        );
        assert_eq!(coincide_tunel("https://otro.example.com"), None);
    }
}
