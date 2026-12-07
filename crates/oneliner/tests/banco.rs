//! The bank of md-oneliner: it runs the REAL binary against a simulated
//! phone (a fake release server, a fake /health, planted keys, stale locks,
//! broken downloads) and checks the best and the worst case of every use.
//!
//! MEASURED 2026-12-07: the tool had never run on a device, so this bank is
//! what says whether each use does what it says.  It uses no network: the
//! API base points at a local server and the assets are served from memory.

use megadaemon_rescate::checksum;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static CONTADOR: AtomicUsize = AtomicUsize::new(0);

/// A simulated phone: the root, the install dir and the state dir.
struct Lab {
    raiz: PathBuf,
    install: PathBuf,
    state: PathBuf,
}

fn lab() -> Lab {
    let n = CONTADOR.fetch_add(1, Ordering::SeqCst);
    let raiz = std::env::temp_dir().join(format!("md-oneliner-banco-{}-{}", std::process::id(), n));
    let _ = std::fs::remove_dir_all(&raiz);
    let install = raiz.join("install");
    let state = raiz.join("state");
    std::fs::create_dir_all(&install).unwrap();
    std::fs::create_dir_all(&state).unwrap();
    Lab { raiz, install, state }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.raiz);
    }
}

/// A fake HTTP server: path -> (status, body).
fn servidor(rutas: HashMap<String, (u16, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let puerto = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for flujo in listener.incoming() {
            let Ok(mut f) = flujo else { continue };
            let Ok(clon) = f.try_clone() else { continue };
            let mut lector = BufReader::new(clon);
            let mut linea = String::new();
            if lector.read_line(&mut linea).is_err() {
                continue;
            }
            let ruta = linea.split_whitespace().nth(1).unwrap_or("/").to_string();
            loop {
                let mut l = String::new();
                if lector.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" || l == "\n" {
                    break;
                }
            }
            let (estado, cuerpo) = rutas.get(&ruta).cloned().unwrap_or((404, b"no".to_vec()));
            let cabecera = format!(
                "HTTP/1.1 {estado} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                cuerpo.len()
            );
            let _ = f.write_all(cabecera.as_bytes());
            let _ = f.write_all(&cuerpo);
            let _ = f.flush();
        }
    });
    format!("http://127.0.0.1:{puerto}")
}

type Mapa = std::sync::Arc<std::sync::Mutex<HashMap<String, (u16, Vec<u8>)>>>;
type Cuerpos = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

/// A fake server whose routes are filled AFTER it knows its own port, and
/// that keeps the bodies it receives (to check what was SENT).
fn servidor_compartido() -> (String, Mapa, Cuerpos) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let puerto = listener.local_addr().unwrap().port();
    let mapa: Mapa = Default::default();
    let cuerpos: Cuerpos = Default::default();
    let m = mapa.clone();
    let c = cuerpos.clone();
    std::thread::spawn(move || {
        for flujo in listener.incoming() {
            let Ok(f) = flujo else { continue };
            // Every connection in its own thread, with a read timeout: a stuck
            // client can NEVER block the bank (this is what hung it).
            let m = m.clone();
            let c = c.clone();
            std::thread::spawn(move || {
                let mut f = f;
                let _ = f.set_read_timeout(Some(Duration::from_secs(5)));
                let Ok(clon) = f.try_clone() else { return };
                let mut lector = BufReader::new(clon);
                let mut linea = String::new();
                if lector.read_line(&mut linea).is_err() {
                    return;
                }
                let ruta = linea.split_whitespace().nth(1).unwrap_or("/").to_string();
                let mut largo = 0usize;
                let mut espera_100 = false;
                loop {
                    let mut l = String::new();
                    if lector.read_line(&mut l).unwrap_or(0) == 0 || l == "
" || l == "
" {
                        break;
                    }
                    let bajo = l.to_lowercase();
                    if let Some(v) = bajo.strip_prefix("content-length:") {
                        largo = v.trim().parse().unwrap_or(0);
                    }
                    if bajo.starts_with("expect:") {
                        espera_100 = true;
                    }
                }
                // MEASURED: ureq sends "Expect: 100-continue" and waits; without
                // this answer the body never arrives and the bank saw no body.
                if espera_100 {
                    let _ = f.write_all(b"HTTP/1.1 100 Continue

");
                    let _ = f.flush();
                }
                if largo > 0 && largo < 1_000_000 {
                    let mut buf = vec![0u8; largo];
                    if lector.read_exact(&mut buf).is_ok() {
                        c.lock().unwrap().push(String::from_utf8_lossy(&buf).to_string());
                    }
                }
                let (estado, cuerpo) =
                    m.lock().unwrap().get(&ruta).cloned().unwrap_or((404, b"no".to_vec()));
                let cabecera = format!(
                    "HTTP/1.1 {estado} X
Content-Length: {}
Connection: close

",
                    cuerpo.len()
                );
                let _ = f.write_all(cabecera.as_bytes());
                let _ = f.write_all(&cuerpo);
                let _ = f.flush();
            });
        }
    });
    (format!("http://127.0.0.1:{puerto}"), mapa, cuerpos)
}

/// Fills the routes of a release whose assets point at the server itself.
fn release_en(mapa: &Mapa, base: &str, daemon: &[u8], sha_malo: bool) {
    let sha = if sha_malo { "0".repeat(64) } else { checksum::sha256_bytes(daemon) };
    let json = release_json(
        "vbanco",
        &[
            (
                "megadaemon-core-linux-x86_64",
                format!("{base}/assets/megadaemon-core-linux-x86_64"),
                daemon.len() as u64,
            ),
            (
                "megadaemon-core-linux-x86_64.sha256",
                format!("{base}/assets/megadaemon-core-linux-x86_64.sha256"),
                65,
            ),
        ],
    );
    let mut m = mapa.lock().unwrap();
    m.insert("/repos/falso/falso/releases/latest".to_string(), (200, json.into_bytes()));
    m.insert("/assets/megadaemon-core-linux-x86_64".to_string(), (200, daemon.to_vec()));
    m.insert(
        "/assets/megadaemon-core-linux-x86_64.sha256".to_string(),
        (200, format!("{sha}  megadaemon-core-linux-x86_64
").into_bytes()),
    );
}

/// A fake /health that answers 200.
fn servidor_salud() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let puerto = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for flujo in listener.incoming() {
            let Ok(mut f) = flujo else { continue };
            let mut buf = [0u8; 2048];
            let _ = f.read(&mut buf);
            let cuerpo = b"{\"ok\":true,\"sha256\":\"falso\"}";
            let cabecera = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                cuerpo.len()
            );
            let _ = f.write_all(cabecera.as_bytes());
            let _ = f.write_all(cuerpo);
        }
    });
    puerto
}

/// The JSON of a release with its assets.
fn release_json(tag: &str, activos: &[(&str, String, u64)]) -> String {
    let lista: Vec<String> = activos
        .iter()
        .map(|(nombre, url, tam)| {
            format!(
                "{{\"name\":\"{nombre}\",\"id\":1,\"browser_download_url\":\"{url}\",\"size\":{tam}}}"
            )
        })
        .collect();
    format!("{{\"tag_name\":\"{tag}\",\"assets\":[{}]}}", lista.join(","))
}

/// The fake daemon: it does nothing (the bank decides whether /health answers).
fn daemon_falso() -> Vec<u8> {
    b"#!/system/bin/sh\nsleep 5\n".to_vec()
}

/// Runs the real binary in the lab.
fn ejecutar(l: &Lab, base: &str, deadline: u64, args: &[&str]) -> (i32, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_md-oneliner"));
    cmd.args(args)
        .arg("--install-dir")
        .arg(&l.install)
        .arg("--state-dir")
        .arg(&l.state)
        .arg("--repo")
        .arg("falso/falso")
        .env("MD_ONELINER_API_BASE", base)
        .env("MD_ONELINER_DEADLINE_S", deadline.to_string())
        .env("MD_ONELINER_NO_SELF_UPDATE", "1")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GEMINI_API_KEY")
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .current_dir(&l.raiz);
    // The run has a deadline: a tool that hangs is killed and the test says so.
    let mut hijo = cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let limite = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        if let Ok(Some(estado)) = hijo.try_wait() {
            let salida = hijo.wait_with_output().unwrap_or_else(|_| {
                std::process::Output {
                    status: estado,
                    stdout: Vec::new(),
                    stderr: Vec::new(),
                }
            });
            return (
                estado.code().unwrap_or(-1),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&salida.stdout),
                    String::from_utf8_lossy(&salida.stderr)
                ),
            );
        }
        if std::time::Instant::now() > limite {
            let _ = hijo.kill();
            return (-2, "the tool did NOT finish in 60 s (killed by the bank)".to_string());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The release of the bank: the daemon and its checksum, served from memory.
fn release_falsa(base: &str, daemon: &[u8], sha_malo: bool) -> HashMap<String, (u16, Vec<u8>)> {
    let mut rutas = HashMap::new();
    let sha = if sha_malo {
        "0".repeat(64)
    } else {
        checksum::sha256_bytes(daemon)
    };
    let json = release_json(
        "vbanco",
        &[
            (
                "megadaemon-core-linux-x86_64",
                format!("{base}/assets/megadaemon-core-linux-x86_64"),
                daemon.len() as u64,
            ),
            (
                "megadaemon-core-linux-x86_64.sha256",
                format!("{base}/assets/megadaemon-core-linux-x86_64.sha256"),
                65,
            ),
        ],
    );
    rutas.insert(
        "/repos/falso/falso/releases/latest".to_string(),
        (200, json.into_bytes()),
    );
    rutas.insert(
        "/assets/megadaemon-core-linux-x86_64".to_string(),
        (200, daemon.to_vec()),
    );
    rutas.insert(
        "/assets/megadaemon-core-linux-x86_64.sha256".to_string(),
        (200, format!("{sha}  megadaemon-core-linux-x86_64\n").into_bytes()),
    );
    rutas
}

// ---------------------------------------------------------------- harvest ---

#[test]
fn harvest_encuentra_las_claves_y_nunca_las_imprime() {
    let l = lab();
    std::fs::write(l.state.join("openrouter.key"), "sk-or-falsa-123456\n").unwrap();
    std::fs::write(l.state.join("gemini.key"), "AIza-falsa-987654\n").unwrap();
    std::fs::write(
        l.state.join("proveedores.json"),
        r#"{"openai":{"api_key":"sk-openai-falsa"},"modelo":"x"}"#,
    )
    .unwrap();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["harvest"]);
    assert_eq!(codigo, 0, "harvest deberia salir con 0: {salida}");
    assert!(salida.contains("openrouter"), "{salida}");
    assert!(salida.contains("google"), "{salida}");
    assert!(salida.contains("openai"), "{salida}");
    // The values must NEVER be in the output.
    assert!(!salida.contains("sk-or-falsa"), "la clave se imprimio: {salida}");
    assert!(!salida.contains("AIza-falsa"), "la clave se imprimio: {salida}");
    assert!(!salida.contains("sk-openai-falsa"), "la clave se imprimio: {salida}");
}

#[test]
fn harvest_sin_claves_dice_donde_busca() {
    let l = lab();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["harvest"]);
    assert_eq!(codigo, 1, "sin claves deberia salir con 1: {salida}");
    assert!(salida.contains("no se encontro"), "{salida}");
    assert!(salida.contains("GEMINI_API_KEY"), "{salida}");
}

// ------------------------------------------------------------------ clean ---

#[test]
fn clean_borra_los_temporales_y_el_prev_cuando_el_daemon_responde() {
    let l = lab();
    let tmp = l.state.join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("a.part"), vec![0u8; 4096]).unwrap();
    std::fs::write(l.install.join("megadaemon-core.prev"), vec![1u8; 2048]).unwrap();
    let puerto = servidor_salud();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["clean", "--port", &puerto.to_string()]);
    assert_eq!(codigo, 0, "clean deberia salir con 0: {salida}");
    assert!(!tmp.join("a.part").exists(), "el temporal sigue: {salida}");
    assert!(!l.install.join("megadaemon-core.prev").exists(), "el .prev sigue: {salida}");
}

#[test]
fn clean_no_toca_el_prev_cuando_el_daemon_no_responde() {
    let l = lab();
    std::fs::write(l.install.join("megadaemon-core.prev"), vec![1u8; 2048]).unwrap();
    let base = servidor(HashMap::new());
    // Port 1: nothing listens there.
    let (codigo, salida) = ejecutar(&l, &base, 3, &["clean", "--port", "1"]);
    assert_eq!(codigo, 0, "{salida}");
    assert!(l.install.join("megadaemon-core.prev").exists(), "el .prev se borro sin daemon: {salida}");
}

// ---------------------------------------------------------------- analyze ---

#[test]
fn analyze_cuenta_el_journal() {
    let l = lab();
    std::fs::write(
        l.state.join("oneliner.log"),
        "{\"step\":\"install\",\"ok\":true}\n{\"step\":\"verify\",\"ok\":false}\n",
    )
    .unwrap();
    std::fs::write(l.state.join("reinicios.log"), "a\nb\nc\n").unwrap();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["analyze"]);
    assert_eq!(codigo, 0, "{salida}");
    assert!(salida.contains("2 lineas"), "{salida}");
    assert!(salida.contains("1 con ok=false"), "{salida}");
    assert!(salida.contains("daemon restarts: 3"), "{salida}");
}

// ------------------------------------------------------- diagnose / prompt ---

#[test]
fn deep_escribe_el_informe_completo() {
    let l = lab();
    std::fs::write(l.state.join("tunnel.url"), "https://falso.trycloudflare.com\n").unwrap();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["deep"]);
    assert_eq!(codigo, 0, "{salida}");
    for seccion in ["## machine", "## procesos", "## daemon", "## tunnel", "## stack", "## logs"] {
        assert!(salida.contains(seccion), "falta {seccion}: {salida}");
    }
    assert!(salida.contains("md-oneliner"), "{salida}");
}

#[test]
fn prompt_escribe_el_fichero_versionado_y_con_fecha() {
    let l = lab();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["prompt"]);
    assert_eq!(codigo, 0, "{salida}");
    let there are = std::fs::read_dir(&l.state)
        .unwrap()
        .flatten()
        .any(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("md-oneliner-informe-") && n.ends_with(".txt")
        });
    assert!(there are, "no se escribio el informe: {salida}");
    assert!(salida.contains("PROMPT"), "{salida}");
}

// ---------------------------------------------------------------- recover ---

#[test]
fn recover_mejor_caso_instala_y_verifica() {
    let l = lab();
    let daemon = daemon_falso();
    let (base, mapa, _) = servidor_compartido();
    release_en(&mapa, &base, &daemon, false);
    let puerto = servidor_salud();
    let (codigo, salida) = ejecutar(
        &l,
        &base,
        3,
        &["recover", "--port", &puerto.to_string()],
    );
    assert_eq!(codigo, 0, "el mejor caso deberia salir con 0: {salida}");
    assert!(salida.contains("instalado sha256"), "{salida}");
    assert!(salida.contains("the daemon answers /health"), "{salida}");
    assert!(l.install.join("megadaemon-core").is_file(), "no se instalo: {salida}");
    let journal = std::fs::read_to_string(l.state.join("oneliner.log")).unwrap_or_default();
    assert!(journal.contains("\"step\":\"install\""), "el journal no tiene install: {journal}");
}

#[test]
fn recover_peor_caso_dos_intentos_deja_el_prev_y_avisa() {
    let l = lab();
    let daemon = daemon_falso();
    std::fs::write(l.install.join("megadaemon-core"), b"viejo").unwrap();
    let (base, mapa, _) = servidor_compartido();
    release_en(&mapa, &base, &daemon, false);
    // Port 1: nothing answers /health, so both attempts fail.
    let (codigo, salida) = ejecutar(&l, &base, 2, &["recover", "--port", "1"]);
    assert_eq!(codigo, 1, "el peor caso deberia salir con 1: {salida}");
    assert!(salida.contains("tumbo el stack atascado"), "{salida}");
    assert!(salida.contains("NO responde tras dos intentos"), "{salida}");
    assert!(l.install.join("megadaemon-core.prev").is_file(), "no se guardo el .prev: {salida}");
}

#[test]
fn reinstall_quita_los_binarios_antes() {
    let l = lab();
    let daemon = daemon_falso();
    std::fs::write(l.install.join("megadaemon-core"), b"viejo").unwrap();
    std::fs::write(l.install.join("megadaemon-core.prev"), b"mas viejo").unwrap();
    let (base, mapa, _) = servidor_compartido();
    release_en(&mapa, &base, &daemon, false);
    let puerto = servidor_salud();
    let (codigo, salida) = ejecutar(
        &l,
        &base,
        3,
        &["reinstall", "--port", &puerto.to_string()],
    );
    assert_eq!(codigo, 0, "{salida}");
    assert!(salida.contains("quitando los binarios"), "{salida}");
    // The .prev of the old binary must NOT come back: it was removed first.
    assert!(!l.install.join("megadaemon-core.prev").exists(), "el .prev viejo volvio: {salida}");
}

#[test]
fn checksum_que_no_cuadra_no_escribe_nada() {
    let l = lab();
    let daemon = daemon_falso();
    std::fs::write(l.install.join("megadaemon-core"), b"viejo").unwrap();
    let (base, mapa, _) = servidor_compartido();
    release_en(&mapa, &base, &daemon, true);
    let (codigo, salida) = ejecutar(&l, &base, 3, &["recover", "--port", "1"]);
    assert_eq!(codigo, 2, "un checksum malo deberia salir con 2: {salida}");
    let instalado = std::fs::read(l.install.join("megadaemon-core")).unwrap();
    assert_eq!(instalado, b"viejo", "se escribio algo con un checksum malo: {salida}");
}

#[test]
fn descarga_fallida_no_instala_nada() {
    let l = lab();
    let mut rutas = HashMap::new();
    rutas.insert(
        "/repos/falso/falso/releases/latest".to_string(),
        (500, b"boom".to_vec()),
    );
    let base = servidor(rutas);
    let (codigo, salida) = ejecutar(&l, &base, 3, &["recover", "--port", "1"]);
    assert_eq!(codigo, 2, "una descarga fallida deberia salir con 2: {salida}");
    assert!(salida.contains("FAILED"), "{salida}");
    assert!(!l.install.join("megadaemon-core").exists(), "se instalo algo sin descarga: {salida}");
}

#[test]
fn sin_release_responde_con_error_y_codigo_2() {
    let l = lab();
    let base = servidor(HashMap::new()); // 404 for everything
    let (codigo, salida) = ejecutar(&l, &base, 3, &["recover", "--port", "1"]);
    assert_eq!(codigo, 2, "{salida}");
    assert!(salida.contains("FAILED"), "{salida}");
}

// ----------------------------------------------------------------- repair ---

#[test]
fn repair_borra_los_cerrojos_obsoletos_y_pone_0600() {
    let l = lab();
    std::fs::write(l.install.join(".lock-supervisor"), "1234 5678\n").unwrap();
    std::fs::write(l.state.join("megadaemon_api.key"), "secreto\n").unwrap();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["repair", "--port", "1"]);
    assert_eq!(codigo, 0, "{salida}");
    assert!(!l.install.join(".lock-supervisor").exists(), "el cerrojo obsoleto sigue: {salida}");
    assert!(salida.contains("permisos 0600"), "{salida}");
    assert!(!salida.contains("secreto"), "el secreto se imprimio: {salida}");
}

// ----------------------------------------------------------------- enable ---

#[test]
fn enable_ssh_sin_sshd_lo_dice() {
    let l = lab();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["enable", "ssh"]);
    assert_eq!(codigo, 1, "sin sshd deberia salir con 1: {salida}");
    assert!(salida.contains("NO there are binario de sshd"), "{salida}");
}

#[test]
fn enable_con_un_valor_desconocido_es_error() {
    let l = lab();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["enable", "telepatia"]);
    assert_eq!(codigo, 2, "{salida}");
    assert!(salida.contains("use adb or ssh"), "{salida}");
}

// ------------------------------------------------------------------ send ----

#[test]
fn el_informe_se_envia_cuando_there are_token() {
    let l = lab();
    std::fs::write(l.state.join("github_token"), "ghp-falso\n").unwrap();
    let mut rutas = HashMap::new();
    rutas.insert(
        "/repos/falso/falso/issues".to_string(),
        (201, b"{\"html_url\":\"https://github.com/falso/falso/issues/7\"}".to_vec()),
    );
    let base = servidor(rutas);
    let (codigo, salida) = ejecutar(&l, &base, 3, &["prompt"]);
    assert_eq!(codigo, 0, "{salida}");
    assert!(salida.contains("issues/7"), "no se envio: {salida}");
}

#[test]
fn el_envio_redacta_los_secretos() {
    let l = lab();
    std::fs::write(l.state.join("github_token"), "ghp-falso\n").unwrap();
    std::fs::write(
        l.state.join("oneliner.log"),
        "{\"step\":\"install\",\"ok\":true,\"detail\":\"sk-or-SECRETO-123\"}\n",
    )
    .unwrap();
    let (base, mapa, cuerpos) = servidor_compartido();
    mapa.lock().unwrap().insert(
        "/repos/falso/falso/issues".to_string(),
        (201, b"{\"html_url\":\"https://github.com/falso/falso/issues/9\"}".to_vec()),
    );
    let (codigo, salida) = ejecutar(&l, &base, 3, &["prompt"]);
    assert_eq!(codigo, 0, "{salida}");
    let enviado = cuerpos.lock().unwrap().join("\n");
    assert!(!enviado.contains("sk-or-SECRETO"), "el secreto VIAJO: {enviado}");
    assert!(enviado.contains("[redacted]"), "no se redacto nada: {enviado}");
    assert!(salida.contains("issues/9"), "no se envio: {salida}");
}

#[test]
fn sin_token_el_informe_se_escribe_y_se_dice() {
    let l = lab();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["prompt"]);
    assert_eq!(codigo, 0, "{salida}");
    assert!(salida.contains("there is none ninguna clave de proveedor") || salida.contains("ningun proveedor"), "{salida}");
}

#[test]
fn un_uso_desconocido_es_error_y_lista_los_usos() {
    let l = lab();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["brujeria"]);
    assert_eq!(codigo, 2, "{salida}");
    assert!(salida.contains("unknown use"), "{salida}");
}

#[test]
fn help_lista_los_usos_y_el_modo_por_defecto() {
    let l = lab();
    let base = servidor(HashMap::new());
    let (codigo, salida) = ejecutar(&l, &base, 3, &["help"]);
    assert_eq!(codigo, 0, "{salida}");
    assert!(salida.contains("emergencia"), "{salida}");
    assert!(salida.contains("self-update"), "{salida}");
}
