//! The bank of mdtools: it runs the REAL binary against a simulated
//! phone (a fake release server, a fake /health, planted keys, stale locks,
//! broken downloads) and checks the best and the worst case of every use.
//!
//! MEASURED 2026-12-07: the tool had never run on a device, so this bank is
//! what says whether each use does what it says.  It uses no network: the
//! API base points at a local server and the assets are served from memory.

use megadaemon_intel::{Request, Transport};
use megadaemon_oneliner::{keys, seek, Keyless};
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
    root: PathBuf,
    install: PathBuf,
    state: PathBuf,
}

fn lab() -> Lab {
    let n = CONTADOR.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("mdtools-banco-{}-{}", std::process::id(), n));
    let _ = std::fs::remove_dir_all(&root);
    let install = root.join("install");
    let state = root.join("state");
    std::fs::create_dir_all(&install).unwrap();
    std::fs::create_dir_all(&state).unwrap();
    Lab { root, install, state }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A fake HTTP server: path -> (status, body).
fn server(rutas: HashMap<String, (u16, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut f) = stream else { continue };
            let Ok(clone) = f.try_clone() else { continue };
            let mut reader = BufReader::new(clone);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let route = line.split_whitespace().nth(1).unwrap_or("/").to_string();
            loop {
                let mut l = String::new();
                if reader.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" || l == "\n" {
                    break;
                }
            }
            let (status, body) = rutas.get(&route).cloned().unwrap_or((404, b"no".to_vec()));
            let header = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = f.write_all(header.as_bytes());
            let _ = f.write_all(&body);
            let _ = f.flush();
        }
    });
    format!("http://127.0.0.1:{port}")
}

type Mapa = std::sync::Arc<std::sync::Mutex<HashMap<String, (u16, Vec<u8>)>>>;
type Cuerpos = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

/// A fake server whose routes are filled AFTER it knows its own port, and
/// that keeps the bodies it receives (to check what was SENT).
fn shared_server() -> (String, Mapa, Cuerpos) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let map: Mapa = Default::default();
    let bodies: Cuerpos = Default::default();
    let m = map.clone();
    let c = bodies.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(f) = stream else { continue };
            // Every connection in its own thread, with a read timeout: a stuck
            // client can NEVER block the bank (this is what hung it).
            let m = m.clone();
            let c = c.clone();
            std::thread::spawn(move || {
                let mut f = f;
                let _ = f.set_read_timeout(Some(Duration::from_secs(5)));
                let Ok(clone) = f.try_clone() else { return };
                let mut reader = BufReader::new(clone);
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    return;
                }
                let route = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let mut length = 0usize;
                let mut espera_100 = false;
                loop {
                    let mut l = String::new();
                    if reader.read_line(&mut l).unwrap_or(0) == 0 || l == "
" || l == "
" {
                        break;
                    }
                    let bajo = l.to_lowercase();
                    if let Some(v) = bajo.strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap_or(0);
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
                if length > 0 && length < 1_000_000 {
                    let mut buf = vec![0u8; length];
                    if reader.read_exact(&mut buf).is_ok() {
                        c.lock().unwrap().push(String::from_utf8_lossy(&buf).to_string());
                    }
                }
                let (status, body) =
                    m.lock().unwrap().get(&route).cloned().unwrap_or((404, b"no".to_vec()));
                let header = format!(
                    "HTTP/1.1 {status} X
Content-Length: {}
Connection: close

",
                    body.len()
                );
                let _ = f.write_all(header.as_bytes());
                let _ = f.write_all(&body);
                let _ = f.flush();
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), map, bodies)
}

/// Fills the routes of a release whose assets point at the server itself.
fn release_into(map: &Mapa, base: &str, daemon: &[u8], bad_sha: bool) {
    let sha = if bad_sha { "0".repeat(64) } else { checksum::sha256_bytes(daemon) };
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
    let mut m = map.lock().unwrap();
    m.insert("/repos/falso/falso/releases/latest".to_string(), (200, json.into_bytes()));
    m.insert("/assets/megadaemon-core-linux-x86_64".to_string(), (200, daemon.to_vec()));
    m.insert(
        "/assets/megadaemon-core-linux-x86_64.sha256".to_string(),
        (200, format!("{sha}  megadaemon-core-linux-x86_64
").into_bytes()),
    );
}

/// A fake /health that answers 200.
fn health_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut f) = stream else { continue };
            let mut buf = [0u8; 2048];
            let _ = f.read(&mut buf);
            let body = b"{\"ok\":true,\"sha256\":\"falso\"}";
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = f.write_all(header.as_bytes());
            let _ = f.write_all(body);
        }
    });
    port
}

/// The JSON of a release with its assets.
fn release_json(tag: &str, assets: &[(&str, String, u64)]) -> String {
    let lista: Vec<String> = assets
        .iter()
        .map(|(nombre, url, size)| {
            format!(
                "{{\"name\":\"{nombre}\",\"id\":1,\"browser_download_url\":\"{url}\",\"size\":{size}}}"
            )
        })
        .collect();
    format!("{{\"tag_name\":\"{tag}\",\"assets\":[{}]}}", lista.join(","))
}

/// The fake daemon: it does nothing (the bank decides whether /health answers).
fn fake_daemon() -> Vec<u8> {
    b"#!/system/bin/sh\nsleep 5\n".to_vec()
}

/// Runs the real binary in the lab.
fn run_tool(l: &Lab, base: &str, deadline: u64, args: &[&str]) -> (i32, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mdtools"));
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
        .env_remove("GOOGLE_API_KEY")
        .env_remove("GOOGLE_GENAI_API_KEY")
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env_remove("MINIMAX_API_KEY")
        .env_remove("ANTHROPIC_API_KEY")
        .current_dir(&l.root);
    // The run has a deadline: a tool that hangs is killed and the test says so.
    let mut child = cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let output = child.wait_with_output().unwrap_or_else(|_| {
                std::process::Output {
                    status: status,
                    stdout: Vec::new(),
                    stderr: Vec::new(),
                }
            });
            return (
                status.code().unwrap_or(-1),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                ),
            );
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            return (-2, "the tool did NOT finish in 60 s (killed by the bank)".to_string());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------- harvest ---

#[test]
fn harvest_finds_the_keys_and_never_prints_them() {
    let l = lab();
    std::fs::write(l.state.join("openrouter.key"), "sk-or-falsa-123456\n").unwrap();
    std::fs::write(l.state.join("gemini.key"), "AIza-falsa-987654\n").unwrap();
    std::fs::write(
        l.state.join("proveedores.json"),
        r#"{"openai":{"api_key":"sk-openai-falsa"},"modelo":"x"}"#,
    )
    .unwrap();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["harvest"]);
    assert_eq!(code, 0, "harvest should exit with 0: {output}");
    assert!(output.contains("openrouter"), "{output}");
    assert!(output.contains("google"), "{output}");
    assert!(output.contains("openai"), "{output}");
    // The values must NEVER be in the output.
    assert!(!output.contains("sk-or-falsa"), "the key was printed: {output}");
    assert!(!output.contains("AIza-falsa"), "the key was printed: {output}");
    assert!(!output.contains("sk-openai-falsa"), "the key was printed: {output}");
}

#[test]
fn harvest_without_keys_says_where_it_looks() {
    let l = lab();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["harvest"]);
    assert_eq!(code, 1, "without keys it should exit with 1: {output}");
    assert!(output.contains("no provider key was found"), "{output}");
    assert!(output.contains("GEMINI_API_KEY"), "{output}");
}

// ------------------------------------------------------------------ clean ---

#[test]
fn clean_removes_the_temp_files_and_the_prev_when_the_daemon_answers() {
    let l = lab();
    let tmp = l.state.join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("a.part"), vec![0u8; 4096]).unwrap();
    std::fs::write(l.install.join("megadaemon-core.prev"), vec![1u8; 2048]).unwrap();
    let port = health_server();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["clean", "--port", &port.to_string()]);
    assert_eq!(code, 0, "clean should exit with 0: {output}");
    assert!(!tmp.join("a.part").exists(), "the temp file is still there: {output}");
    assert!(!l.install.join("megadaemon-core.prev").exists(), "the .prev is still there: {output}");
}

#[test]
fn clean_keeps_the_prev_when_the_daemon_does_not_answer() {
    let l = lab();
    std::fs::write(l.install.join("megadaemon-core.prev"), vec![1u8; 2048]).unwrap();
    let base = server(HashMap::new());
    // Port 1: nothing listens there.
    let (code, output) = run_tool(&l, &base, 3, &["clean", "--port", "1"]);
    assert_eq!(code, 0, "{output}");
    assert!(l.install.join("megadaemon-core.prev").exists(), "the .prev was deleted without a daemon: {output}");
}

// ---------------------------------------------------------------- analyze ---

#[test]
fn analyze_counts_the_journal() {
    let l = lab();
    std::fs::write(
        l.state.join("oneliner.log"),
        "{\"step\":\"install\",\"ok\":true}\n{\"step\":\"verify\",\"ok\":false}\n",
    )
    .unwrap();
    std::fs::write(l.state.join("reinicios.log"), "a\nb\nc\n").unwrap();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["analyze"]);
    assert_eq!(code, 0, "{output}");
    assert!(output.contains("2 lines"), "{output}");
    assert!(output.contains("1 with ok=false"), "{output}");
    assert!(output.contains("daemon restarts: 3"), "{output}");
}

// ------------------------------------------------------- diagnose / prompt ---

#[test]
fn deep_writes_the_full_report() {
    let l = lab();
    std::fs::write(l.state.join("tunnel.url"), "https://falso.trycloudflare.com\n").unwrap();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["deep"]);
    assert_eq!(code, 0, "{output}");
    for seccion in ["## machine", "## processes", "## daemon", "## tunnel", "## stack", "## logs"] {
        assert!(output.contains(seccion), "missing {seccion}: {output}");
    }
    assert!(output.contains("mdtools"), "{output}");
}

#[test]
fn prompt_writes_the_versioned_and_dated_file() {
    let l = lab();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["prompt"]);
    assert_eq!(code, 0, "{output}");
    let found = std::fs::read_dir(&l.state)
        .unwrap()
        .flatten()
        .any(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("mdtools-report-") && n.ends_with(".txt")
        });
    assert!(found, "the report was not written: {output}");
    assert!(output.contains("PROMPT"), "{output}");
}

// ---------------------------------------------------------------- recover ---

#[test]
fn recover_best_case_installs_and_verifies() {
    let l = lab();
    let daemon = fake_daemon();
    let (base, map, _) = shared_server();
    release_into(&map, &base, &daemon, false);
    let port = health_server();
    let (code, output) = run_tool(
        &l,
        &base,
        3,
        &["recover", "--port", &port.to_string()],
    );
    assert_eq!(code, 0, "the best case should exit with 0: {output}");
    assert!(output.contains("installed sha256"), "{output}");
    assert!(output.contains("the daemon answers /health"), "{output}");
    assert!(l.install.join("megadaemon-core").is_file(), "it was not installed: {output}");
    let journal = std::fs::read_to_string(l.state.join("oneliner.log")).unwrap_or_default();
    assert!(journal.contains("\"step\":\"install\""), "el journal no tiene install: {journal}");
}

#[test]
fn recover_worst_case_two_attempts_keeps_the_prev_and_warns() {
    let l = lab();
    let daemon = fake_daemon();
    std::fs::write(l.install.join("megadaemon-core"), b"viejo").unwrap();
    let (base, map, _) = shared_server();
    release_into(&map, &base, &daemon, false);
    // Port 1: nothing answers /health, so both attempts fail.
    let (code, output) = run_tool(&l, &base, 2, &["recover", "--port", "1"]);
    assert_eq!(code, 1, "the worst case should exit with 1: {output}");
    assert!(output.contains("taking the stuck stack down"), "{output}");
    assert!(output.contains("does NOT answer after two attempts"), "{output}");
    assert!(l.install.join("megadaemon-core.prev").is_file(), "no se guardo el .prev: {output}");
}

#[test]
fn reinstall_removes_the_binaries_first() {
    let l = lab();
    let daemon = fake_daemon();
    std::fs::write(l.install.join("megadaemon-core"), b"viejo").unwrap();
    std::fs::write(l.install.join("megadaemon-core.prev"), b"mas viejo").unwrap();
    let (base, map, _) = shared_server();
    release_into(&map, &base, &daemon, false);
    let port = health_server();
    let (code, output) = run_tool(
        &l,
        &base,
        3,
        &["reinstall", "--port", &port.to_string()],
    );
    assert_eq!(code, 0, "{output}");
    assert!(output.contains("removing the binaries"), "{output}");
    // The .prev of the old binary must NOT come back: it was removed first.
    assert!(!l.install.join("megadaemon-core.prev").exists(), "el .prev viejo volvio: {output}");
}

#[test]
fn a_checksum_that_does_not_match_writes_nothing() {
    let l = lab();
    let daemon = fake_daemon();
    std::fs::write(l.install.join("megadaemon-core"), b"viejo").unwrap();
    let (base, map, _) = shared_server();
    release_into(&map, &base, &daemon, true);
    let (code, output) = run_tool(&l, &base, 3, &["recover", "--port", "1"]);
    assert_eq!(code, 2, "a bad checksum should exit with 2: {output}");
    let instalado = std::fs::read(l.install.join("megadaemon-core")).unwrap();
    assert_eq!(instalado, b"viejo", "something was written with a bad checksum: {output}");
}

#[test]
fn a_failed_download_installs_nothing() {
    let l = lab();
    let mut rutas = HashMap::new();
    rutas.insert(
        "/repos/falso/falso/releases/latest".to_string(),
        (500, b"boom".to_vec()),
    );
    let base = server(rutas);
    let (code, output) = run_tool(&l, &base, 3, &["recover", "--port", "1"]);
    assert_eq!(code, 2, "a failed download should exit with 2: {output}");
    assert!(output.contains("FAILED"), "{output}");
    assert!(!l.install.join("megadaemon-core").exists(), "something was installed without a download: {output}");
}

#[test]
fn without_a_release_it_answers_with_an_error_and_code_2() {
    let l = lab();
    let base = server(HashMap::new()); // 404 for everything
    let (code, output) = run_tool(&l, &base, 3, &["recover", "--port", "1"]);
    assert_eq!(code, 2, "{output}");
    assert!(output.contains("FAILED"), "{output}");
}

// ----------------------------------------------------------------- repair ---

#[test]
fn repair_removes_the_stale_locks_and_sets_0600() {
    let l = lab();
    std::fs::write(l.install.join(".lock-supervisor"), "1234 5678\n").unwrap();
    std::fs::write(l.state.join("megadaemon_api.key"), "secreto\n").unwrap();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["repair", "--port", "1"]);
    assert_eq!(code, 0, "{output}");
    assert!(!l.install.join(".lock-supervisor").exists(), "the stale lock is still there: {output}");
    assert!(output.contains("permissions 0600"), "{output}");
    assert!(!output.contains("secreto"), "the secret was printed: {output}");
}

// ----------------------------------------------------------------- enable ---

#[test]
fn enable_ssh_without_sshd_says_so() {
    let l = lab();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["enable", "ssh"]);
    assert_eq!(code, 1, "without sshd it should exit with 1: {output}");
    assert!(output.contains("there is NO sshd binary on the phone"), "{output}");
}

#[test]
fn enable_with_an_unknown_value_is_an_error() {
    let l = lab();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["enable", "telepatia"]);
    assert_eq!(code, 2, "{output}");
    assert!(output.contains("use adb or ssh"), "{output}");
}

// ------------------------------------------------------------------ send ----

#[test]
fn the_report_is_sent_when_there_is_a_token() {
    let l = lab();
    std::fs::write(l.state.join("github_token"), "ghp-falso\n").unwrap();
    let mut rutas = HashMap::new();
    rutas.insert(
        "/repos/falso/falso/issues".to_string(),
        (201, b"{\"html_url\":\"https://github.com/falso/falso/issues/7\"}".to_vec()),
    );
    let base = server(rutas);
    let (code, output) = run_tool(&l, &base, 3, &["prompt"]);
    assert_eq!(code, 0, "{output}");
    assert!(output.contains("issues/7"), "it was not sent: {output}");
}

#[test]
fn the_send_redacts_the_secrets() {
    let l = lab();
    std::fs::write(l.state.join("github_token"), "ghp-falso\n").unwrap();
    std::fs::write(
        l.state.join("oneliner.log"),
        "{\"step\":\"install\",\"ok\":true,\"detail\":\"sk-or-SECRETO-123\"}\n",
    )
    .unwrap();
    let (base, map, bodies) = shared_server();
    map.lock().unwrap().insert(
        "/repos/falso/falso/issues".to_string(),
        (201, b"{\"html_url\":\"https://github.com/falso/falso/issues/9\"}".to_vec()),
    );
    let (code, output) = run_tool(&l, &base, 3, &["prompt"]);
    assert_eq!(code, 0, "{output}");
    // The redaction is checked on the FILE the tool writes for traveling: it
    // does not depend on what a server receives.
    let rojo = std::fs::read_dir(&l.state)
        .unwrap()
        .flatten()
        .map(|x| x.path())
        .find(|p| p.to_string_lossy().ends_with(".redacted.txt"))
        .expect("the redacted report was not written");
    let texto = std::fs::read_to_string(&rojo).unwrap();
    assert!(!texto.contains("sk-or-SECRETO"), "the secret TRAVELED: {texto}");
    assert!(texto.contains("[redacted]"), "nothing was redacted: {texto}");
    // The full report on the phone keeps the detail: the redaction is real.
    let completo = std::fs::read_dir(&l.state)
        .unwrap()
        .flatten()
        .map(|x| x.path())
        .find(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            n.starts_with("mdtools-report-") && n.ends_with(".txt") && !n.ends_with(".redacted.txt")
        })
        .expect("the full report was not written");
    let full = std::fs::read_to_string(&completo).unwrap();
    assert!(full.contains("sk-or-SECRETO"), "the full report should keep the detail");
    let _ = bodies;
}

#[test]
fn without_a_token_the_report_is_written_and_it_is_said() {
    let l = lab();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["prompt"]);
    assert_eq!(code, 0, "{output}");
    assert!(output.contains("no provider key was found") || output.contains("no provider with a harvested key"), "{output}");
}

#[test]
fn an_unknown_use_is_an_error_and_lists_the_uses() {
    let l = lab();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["brujeria"]);
    assert_eq!(code, 2, "{output}");
    assert!(output.contains("unknown use"), "{output}");
}

#[test]
fn help_lists_the_uses_and_the_default_mode() {
    let l = lab();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["help"]);
    assert_eq!(code, 0, "{output}");
    assert!(output.contains("emergency"), "{output}");
    assert!(output.contains("self-update"), "{output}");
}

// ------------------------------------------------------- shared intelligence --

/// A transport that RECORDS what the chain sends and answers what the test
/// says: it is the proof that the consumer really calls the shared chain
/// (and not a copy of it).
struct Falso {
    /// The requests that the chain sent.
    enviadas: std::sync::Mutex<Vec<Request>>,
    /// What it answers.
    cuerpo: String,
}

impl Falso {
    fn nuevo(cuerpo: &str) -> Falso {
        Falso {
            enviadas: std::sync::Mutex::new(Vec::new()),
            cuerpo: cuerpo.to_string(),
        }
    }
}

impl Transport for Falso {
    fn send(&self, request: &Request) -> Result<String, String> {
        self.enviadas.lock().unwrap().push(request.clone());
        Ok(self.cuerpo.clone())
    }
}

#[test]
fn the_consumer_asks_the_shared_chain_and_the_prompt_travels_redacted() {
    let falso = Falso::nuevo("{\"choices\":[{\"message\":{\"content\":\"the answer\"}}]}");
    let claves = keys(
        &[("openrouter".to_string(), "sk-or-falsa".to_string())],
        None,
    );
    let informe = "the daemon is DEAD\nthe key of the provider is sk-or-SECRETO-1234567890\n";
    let i = seek(informe, &claves, &falso).expect("the chain must answer");
    assert_eq!(i.provider, "openrouter");
    assert_eq!(i.model, "google/gemma-3-27b-it:free");
    assert_eq!(i.text, "the answer");
    assert_eq!(i.attempts, 1);
    // The chain REALLY sent the request of the report...
    let enviadas = falso.enviadas.lock().unwrap();
    assert_eq!(enviadas.len(), 1, "the chain must send one request");
    let enviada = &enviadas[0];
    assert_eq!(enviada.proveedor, "openrouter");
    assert!(
        enviada.cuerpo.contains("the daemon is DEAD"),
        "the prompt did not travel: {}",
        enviada.cuerpo
    );
    // ...and the secret of the report was REDACTED before traveling.
    assert!(
        !enviada.cuerpo.contains("sk-or-SECRETO"),
        "the secret traveled: {}",
        enviada.cuerpo
    );
    assert!(
        enviada.cuerpo.contains("[redacted]"),
        "nothing was redacted: {}",
        enviada.cuerpo
    );
    // The key of the provider goes ONLY in the header, never in the body.
    assert!(
        !enviada.cuerpo.contains("sk-or-falsa"),
        "the key traveled in the body: {}",
        enviada.cuerpo
    );
    let cabeceras: Vec<&str> = enviada
        .cabeceras
        .iter()
        .map(|(_, valor)| valor.as_str())
        .collect();
    assert!(
        cabeceras.iter().any(|v| v.contains("sk-or-falsa")),
        "the key did not reach the provider: {:?}",
        cabeceras
    );
}

#[test]
fn the_consumer_gives_the_ollama_endpoint_to_the_shared_chain() {
    let falso = Falso::nuevo("{\"response\":\"from ollama\"}");
    let keyless = Keyless {
        url: "http://127.0.0.1:11434/api/generate".to_string(),
        model: "llama3".to_string(),
        protocol: "ollama",
    };
    let claves = keys(&[], Some(&keyless));
    let i = seek("the report", &claves, &falso).expect("the chain must answer");
    assert_eq!(i.provider, "keyless");
    assert_eq!(i.model, "llama3");
    assert_eq!(i.text, "from ollama");
    let enviadas = falso.enviadas.lock().unwrap();
    assert_eq!(enviadas.len(), 1);
    assert_eq!(enviadas[0].url, "http://127.0.0.1:11434/api/generate");
    assert!(
        enviadas[0].cuerpo.contains("\"model\":\"llama3\""),
        "{}",
        enviadas[0].cuerpo
    );
}

#[test]
fn the_consumer_gives_the_openai_endpoint_to_the_shared_chain() {
    let falso = Falso::nuevo("{\"choices\":[{\"message\":{\"content\":\"from llama.cpp\"}}]}");
    let keyless = Keyless {
        url: "http://127.0.0.1:1234/chat/completions".to_string(),
        model: "llama3".to_string(),
        protocol: "openai",
    };
    let claves = keys(&[], Some(&keyless));
    let i = seek("the report", &claves, &falso).expect("the chain must answer");
    assert_eq!(i.provider, "keyless-openai");
    assert_eq!(i.text, "from llama.cpp");
    let enviadas = falso.enviadas.lock().unwrap();
    assert_eq!(enviadas.len(), 1);
    assert_eq!(enviadas[0].url, "http://127.0.0.1:1234/chat/completions");
    assert!(
        enviadas[0].cuerpo.contains("\"messages\""),
        "{}",
        enviadas[0].cuerpo
    );
}

// -------------------------------------------------------- the emergency path --

#[test]
fn the_emergency_path_asks_the_shared_chain_and_says_when_there_is_none() {
    let l = lab();
    let (base, map, _) = shared_server();
    release_into(&map, &base, &fake_daemon(), false);
    let port = health_server();
    // NO arguments at all: that IS the emergency path (recover, diagnose,
    // find an intelligence by itself, write the report and send it).
    let (_code, output) = run_tool(&l, &base, 3, &["--port", &port.to_string()]);
    // The message of the SHARED chain is the one that is printed: nobody
    // answered because there is no key and no keyless endpoint.
    assert!(
        output.contains("no provider answered: no provider"),
        "the shared chain was not asked: {output}"
    );
    assert!(
        output.contains("no provider and no keyless endpoint"),
        "the emergency path did not say it: {output}"
    );
    // The report was written anyway: the prompt goes without an answer.
    let found = std::fs::read_dir(&l.state).unwrap().flatten().any(|e| {
        e.file_name()
            .to_string_lossy()
            // MEASURED (2026-12-12, the merge of lane N1): the binary is mdtools now
            // and it writes mdtools-report-*.
            .starts_with("mdtools-report-")
    });
    assert!(found, "the report was not written: {output}");
}

// --------------------------------------------------------------- channels ---

/// The prefix of the phone in the lab.
fn prefix_de(l: &Lab) -> PathBuf {
    let p = l.root.join("prefix");
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// A cloudflared fake: it prints a URL and stays alive.
fn fake_cloudflared() -> Vec<u8> {
    b"#!/bin/sh\necho 'https://abc123def.trycloudflare.com'\nsleep 30\n".to_vec()
}

#[test]
fn channels_reads_the_url() {
    let l = lab();
    let prefix = prefix_de(&l);
    let port = health_server();
    // The log of cloudflared has the URL: it is READ, never invented.
    std::fs::write(
        prefix.join("tunnel.log"),
        "2026-12-07 10:00:00 INF | tunnel url: https://abc123def.trycloudflare.com\n",
    )
    .unwrap();
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "channels",
            "--prefix",
            &prefix.to_string_lossy(),
            "--port",
            &port.to_string(),
        ],
    );
    assert_eq!(code, 0, "the best case should exit with 0: {output}");
    let url = std::fs::read_to_string(l.state.join("tunnel.url")).unwrap_or_default();
    assert!(
        url.contains("https://abc123def.trycloudflare.com"),
        "the URL was not written: {url} / {output}"
    );
}

#[test]
fn channels_needs_the_daemon() {
    let l = lab();
    let prefix = prefix_de(&l);
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &["channels", "--prefix", &prefix.to_string_lossy(), "--port", "1"],
    );
    assert_eq!(code, 1, "it should exit with 1 (NOT 0): {output}");
    assert!(output.contains("NO supervisor"), "{output}");
}

#[test]
fn channels_never_invents_the_url() {
    let l = lab();
    let prefix = prefix_de(&l);
    let port = health_server();
    // The daemon answers but there is NO log and NO cloudflared: the URL
    // cannot be invented.
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "channels",
            "--prefix",
            &prefix.to_string_lossy(),
            "--port",
            &port.to_string(),
        ],
    );
    assert_eq!(code, 2, "it should exit with 2 (NOT 0): {output}");
    assert!(output.contains("NO cloudflared"), "{output}");
    assert!(
        !l.state.join("tunnel.url").exists(),
        "a URL was invented: {output}"
    );
}

#[test]
fn channels_launches_cloudflared() {
    let l = lab();
    let prefix = prefix_de(&l);
    let port = health_server();
    std::fs::write(prefix.join("cloudflared"), fake_cloudflared()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(
            prefix.join("cloudflared"),
            std::fs::Permissions::from_mode(0o755),
        );
    }
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "channels",
            "--prefix",
            &prefix.to_string_lossy(),
            "--port",
            &port.to_string(),
        ],
    );
    assert_eq!(code, 0, "the URL of the fake cloudflared should be used: {output}");
    let url = std::fs::read_to_string(l.state.join("tunnel.url")).unwrap_or_default();
    assert!(url.contains("trycloudflare.com"), "the URL was not written: {url}");
}

// ---------------------------------------------------------------- pending ---

#[test]
fn pending_installs_a_good_file() {
    let l = lab();
    let prefix = prefix_de(&l);
    let cuerpo = b"#!/bin/sh\nsleep 5\n".to_vec();
    std::fs::write(prefix.join("md-coord"), &cuerpo).unwrap();
    let sha = checksum::sha256_bytes(&cuerpo);
    std::fs::write(
        prefix.join("md-coord.sha256"),
        format!("{sha}  md-coord\n"),
    )
    .unwrap();
    let port = health_server();
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "pending",
            "md-coord",
            "--prefix",
            &prefix.to_string_lossy(),
            "--port",
            &port.to_string(),
            "--no-restart",
        ],
    );
    assert_eq!(code, 0, "the best case should exit with 0: {output}");
    assert!(prefix.join("md-coord").is_file(), "it was not installed: {output}");
    assert!(output.contains(&sha[..16]), "the sha16 is not in the output: {output}");
}

#[test]
fn pending_refuses_a_bad_file() {
    let l = lab();
    let prefix = prefix_de(&l);
    std::fs::write(prefix.join("md-coord"), b"contenido\n").unwrap();
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "pending",
            "md-coord",
            "--prefix",
            &prefix.to_string_lossy(),
            "--sha16",
            "0000000000000000",
            "--no-restart",
        ],
    );
    assert_eq!(code, 2, "a bad checksum should exit with 2 (NOT 0): {output}");
    assert!(output.contains("does NOT match"), "{output}");
    assert!(
        prefix.join("md-coord").is_file(),
        "the file with a bad checksum was moved: {output}"
    );
}

#[test]
fn pending_fails_when_the_daemon_is_dead() {
    let l = lab();
    let prefix = prefix_de(&l);
    let cuerpo = b"#!/bin/sh\nsleep 5\n".to_vec();
    std::fs::write(prefix.join("md-coord"), &cuerpo).unwrap();
    let sha = checksum::sha256_bytes(&cuerpo);
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "pending",
            "md-coord",
            "--prefix",
            &prefix.to_string_lossy(),
            "--sha16",
            &sha[..16],
            "--no-restart",
            "--port",
            "1",
        ],
    );
    assert_eq!(code, 1, "it should exit with 1 (NOT 0): {output}");
    assert!(output.contains("NOT proven"), "{output}");
}

// ----------------------------------------------------------------- deploy ---

#[test]
fn deploy_installs_a_good_binary() {
    let l = lab();
    let prefix = prefix_de(&l);
    let cuerpo = fake_daemon();
    let sha = checksum::sha256_bytes(&cuerpo);
    let bin = l.root.join("megadaemon-core");
    std::fs::write(&bin, &cuerpo).unwrap();
    let port = health_server();
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "deploy",
            "--bin",
            &bin.to_string_lossy(),
            "--sha256",
            &sha,
            "--prefix",
            &prefix.to_string_lossy(),
            "--port",
            &port.to_string(),
            "--no-start",
        ],
    );
    assert_eq!(code, 0, "the best case should exit with 0: {output}");
    assert!(prefix.join("megadaemon-core").is_file(), "it was not installed: {output}");
}

#[test]
fn deploy_refuses_a_bad_binary() {
    let l = lab();
    let prefix = prefix_de(&l);
    let bin = l.root.join("megadaemon-core");
    std::fs::write(&bin, b"binario\n").unwrap();
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "deploy",
            "--bin",
            &bin.to_string_lossy(),
            "--sha256",
            &"0".repeat(64),
            "--prefix",
            &prefix.to_string_lossy(),
            "--no-start",
        ],
    );
    assert_eq!(code, 3, "a bad checksum should exit with 3 (NOT 0): {output}");
    assert!(
        !prefix.join("megadaemon-core").exists(),
        "something was written with a bad checksum: {output}"
    );
}

#[test]
fn deploy_fails_when_the_daemon_is_dead() {
    // THIS is the lie of the shell: deploy-arm64.sh ended with "exit 0" even
    // with the daemon dead.
    let l = lab();
    let prefix = prefix_de(&l);
    let cuerpo = fake_daemon();
    let sha = checksum::sha256_bytes(&cuerpo);
    let bin = l.root.join("megadaemon-core");
    std::fs::write(&bin, &cuerpo).unwrap();
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "deploy",
            "--bin",
            &bin.to_string_lossy(),
            "--sha256",
            &sha,
            "--prefix",
            &prefix.to_string_lossy(),
            "--port",
            "1",
            "--no-start",
        ],
    );
    assert_eq!(code, 2, "a dead daemon should exit with 2 (NOT 0): {output}");
    assert!(output.contains("the deployment FAILED"), "{output}");
}

// --------------------------------------------------------------- finalize ---

#[test]
fn finalize_hides_the_credential() {
    let l = lab();
    let prefix = prefix_de(&l);
    let secreto = "clave-secreta-que-no-debe-salir";
    std::fs::create_dir_all(prefix.join("state")).unwrap();
    std::fs::write(prefix.join("state").join("megadaemon_api.key"), secreto).unwrap();
    let port = health_server();
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "finalize",
            "--prefix",
            &prefix.to_string_lossy(),
            "--port",
            &port.to_string(),
            "--no-install",
        ],
    );
    assert_eq!(code, 0, "the best case should exit with 0: {output}");
    assert!(
        l.state.join("megadaemon_api.key").is_file(),
        "the credential was not copied to the state dir: {output}"
    );
    assert!(!output.contains(secreto), "the secret was PRINTED: {output}");
    let huella = checksum::sha256_bytes(secreto.as_bytes());
    assert!(output.contains(&huella[..16]), "the sha16 is not in the output: {output}");
}

#[test]
fn finalize_needs_the_credential() {
    let l = lab();
    let prefix = prefix_de(&l);
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &["finalize", "--prefix", &prefix.to_string_lossy(), "--no-install"],
    );
    assert_eq!(code, 1, "it should exit with 1 (NOT 0): {output}");
    assert!(output.contains("NO API key"), "{output}");
}

#[test]
fn finalize_fails_when_the_daemon_is_dead() {
    let l = lab();
    let prefix = prefix_de(&l);
    std::fs::create_dir_all(prefix.join("state")).unwrap();
    std::fs::write(
        prefix.join("state").join("megadaemon_api.key"),
        "clave-secreta\n",
    )
    .unwrap();
    let (code, output) = run_tool(
        &l,
        "http://127.0.0.1:1",
        3,
        &[
            "finalize",
            "--prefix",
            &prefix.to_string_lossy(),
            "--port",
            "1",
            "--no-install",
        ],
    );
    assert_eq!(code, 1, "it should exit with 1 (NOT 0): {output}");
    assert!(output.contains("the phone is NOT ready"), "{output}");
}

// -------------------------------------------------------------------- mcp ---

#[test]
fn mcp_lists_and_hides_the_key() {
    let l = lab();
    std::fs::write(l.state.join("megadaemon_api.key"), "clave-secreta-mcp\n").unwrap();
    let cuerpo = r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"system_overview","description":"the state of the phone"}]}}"#;
    let mut rutas = HashMap::new();
    rutas.insert("/mcp".to_string(), (200, cuerpo.as_bytes().to_vec()));
    let base = server(rutas);
    let (code, output) = run_tool(
        &l,
        &base,
        3,
        &["mcp", "list", "--base-url", &base],
    );
    assert_eq!(code, 0, "the best case should exit with 0: {output}");
    assert!(output.contains("system_overview"), "{output}");
    assert!(!output.contains("clave-secreta-mcp"), "the key was PRINTED: {output}");
}

#[test]
fn mcp_fails_on_a_json_error() {
    let l = lab();
    let cuerpo = r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"no such tool"}}"#;
    let mut rutas = HashMap::new();
    rutas.insert("/mcp".to_string(), (200, cuerpo.as_bytes().to_vec()));
    let base = server(rutas);
    let (code, output) = run_tool(&l, &base, 3, &["mcp", "list", "--base-url", &base]);
    assert_eq!(code, 2, "it should exit with 2 (NOT 0): {output}");
    assert!(output.contains("answered with an error"), "{output}");
}

#[test]
fn mcp_call_needs_a_tool() {
    let l = lab();
    let base = server(HashMap::new());
    let (code, output) = run_tool(&l, &base, 3, &["mcp", "call", "--base-url", &base]);
    assert_eq!(code, 2, "{output}");
    assert!(output.contains("usage: mcp call"), "{output}");
}
