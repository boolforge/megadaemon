//! The bank of the tools of the PC: the installer, the relay and the push.
//!
//! It uses NO network: the API of GitHub, the API of the public IP and the
//! API of DuckDNS point at a fake server, and `adb` is a fake that
//! writes down every call (so the bank can prove that the push did NOT
//! happen when the checksum did not match).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static CONTADOR: AtomicUsize = AtomicUsize::new(0);

/// The lab of a test: the root, the fake adb and its log.
struct Lab {
    root: PathBuf,
    bin: PathBuf,
    log: PathBuf,
}

impl Lab {
    fn new() -> Lab {
        let n = CONTADOR.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("md-movil-banco-{}-{}", std::process::id(), n));
        let _ = std::fs::remove_dir_all(&root);
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = root.join("adb.log");
        let fake = bin.join("adb");
        let body = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n\
             case \"$1\" in\n  devices)\n    echo 'List of devices attached'\n    echo 'R5CT30XXXXX\tdevice'\n    ;;\n  push) echo '1 file pushed' ;;\n  forward) echo '9090' ;;\n  shell) echo 'ok' ;;\nesac\nexit 0\n",
            log.display()
        );
        std::fs::write(&fake, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755));
        }
        Lab { root, bin, log }
    }

    /// The calls that the fake adb received.
    fn calls(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A fake HTTP server: the route -> (status, body).
fn server(routes: HashMap<String, (u16, Vec<u8>)>) -> String {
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
            // The route is the path WITHOUT the query string.
            let route = line
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .split('?')
                .next()
                .unwrap_or("/")
                .to_string();
            loop {
                let mut l = String::new();
                if reader.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" || l == "\n" {
                    break;
                }
            }
            let (status, body) = routes.get(&route).cloned().unwrap_or((404, b"no".to_vec()));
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

/// The routes of a fake server (shared with its thread).
type Routes = std::sync::Arc<std::sync::Mutex<HashMap<String, (u16, Vec<u8>)>>>;

/// A fake HTTP server whose routes are filled AFTER it knows its own port
/// (the release of the fake repository points at the server itself).
fn shared_server() -> (String, Routes) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let routes: Routes = Default::default();
    let m = routes.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut f) = stream else { continue };
            let Ok(clone) = f.try_clone() else { continue };
            let mut reader = BufReader::new(clone);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let route = line
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .split('?')
                .next()
                .unwrap_or("/")
                .to_string();
            loop {
                let mut l = String::new();
                if reader.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" || l == "\n" {
                    break;
                }
            }
            let (status, body) = m
                .lock()
                .unwrap()
                .get(&route)
                .cloned()
                .unwrap_or((404, b"no".to_vec()));
            let header = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = f.write_all(header.as_bytes());
            let _ = f.write_all(&body);
            let _ = f.flush();
        }
    });
    (format!("http://127.0.0.1:{port}"), routes)
}

/// Puts a route in the map of a fake server.
fn put_route(routes: &Routes, ruta: &str, estado: u16, body: &[u8]) {
    routes
        .lock()
        .unwrap()
        .insert(ruta.to_string(), (estado, body.to_vec()));
}

/// A fake /health that answers 200.
fn health_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut f) = stream else { continue };
            let mut buf = [0u8; 2048];
            let _ = std::io::Read::read(&mut f, &mut buf);
            let body = b"{\"ok\":true}";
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

/// Runs a tool of the crate in the lab.
fn run(l: &Lab, args: &[&str], env: &[(&str, &str)]) -> (i32, String) {
    // MEASURED (2026-12-13, the job `oneliner` of the CI and the local bank):
    // the tool SELF-UPDATES on every run unless `MD_ONELINER_NO_SELF_UPDATE`
    // is set, and this bank did not set it.  The first test that reached the
    // REAL GitHub API downloaded the published `mdtools-arm64` (ARM64,
    // 2,181,904 B) and renamed it over the x86_64 binary under test: every
    // later spawn died with "Exec format error" (and with EACCES before,
    // because `/system/bin/chmod` does not exist outside Android).  The bank
    // uses NO network, so the self-update is off here; the product now refuses
    // a binary of another machine (see `self_update`).
    //
    // The exec bit is restored anyway: a cache that loses it is an artifact of
    // the runner, not of the product.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(args[0]) {
            if meta.permissions().mode() & 0o111 == 0 {
                let _ = std::fs::set_permissions(
                    args[0],
                    std::fs::Permissions::from_mode(0o755),
                );
            }
        }
    }
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..])
        .env("PATH", format!("{}:{}", l.bin.display(), std::env::var("PATH").unwrap_or_default()))
        .env("MD_ONELINER_NO_SELF_UPDATE", "1")
        .env_remove("GITHUB_TOKEN")
        .env_remove("DUCKDNS_TOKEN")
        .env_remove("MEGADAEMON_DOMAIN")
        .env_remove("MEGADAEMON_PHONE_IP")
        .current_dir(&l.root);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap_or_else(|e| {
        // MEASURED (2026-12-13, the job oneliner of the CI): four tests died
        // here with EACCES and then with ENOEXEC while eight sibling tests
        // spawned the SAME path.  The diagnostic says what the path really is
        // (it is what found the self-update; see the comment of `run`).
        let meta = std::fs::metadata(args[0]).ok();
        let head: Vec<u8> = std::fs::read(args[0])
            .map(|v| v.into_iter().take(8).collect())
            .unwrap_or_default();
        panic!(
            "the tool {} could not be spawned: {e} (size={:?}, first bytes={:?}, cwd={:?})",
            args[0],
            meta.map(|m| m.len()),
            head,
            l.root
        );
    });
    (
        out.status.code().unwrap_or(-1),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

// ----------------------------------------------------------------- md-push ---

#[test]
fn push_checks_the_checksum_first() {
    let l = Lab::new();
    let bin = l.root.join("megadaemon-core");
    std::fs::write(&bin, b"contenido\n").unwrap();
    std::fs::write(
        l.root.join("megadaemon-core.sha256"),
        format!("{}  megadaemon-core\n", "0".repeat(64)),
    )
    .unwrap();
    let (code, output) = run(
        &l,
        &[
            env!("CARGO_BIN_EXE_mdtools"),
            "push",
            "--bin",
            &bin.to_string_lossy(),
            "--port",
            "1",
        ],
        &[],
    );
    assert_eq!(code, 1, "a bad checksum should exit with 1: {output}");
    assert!(output.contains("does NOT match"), "{output}");
    let calls = l.calls();
    assert!(
        !calls.contains("push"),
        "the binary was pushed with a bad checksum: {calls}"
    );
}

#[test]
fn push_fails_when_the_daemon_is_dead() {
    let l = Lab::new();
    let bin = l.root.join("megadaemon-core");
    std::fs::write(&bin, b"contenido\n").unwrap();
    let (code, output) = run(
        &l,
        &[
            env!("CARGO_BIN_EXE_mdtools"),
            "push",
            "--bin",
            &bin.to_string_lossy(),
            "--port",
            "1",
        ],
        &[],
    );
    assert_eq!(code, 1, "a dead daemon should exit with 1 (NOT 0): {output}");
    assert!(output.contains("the push FAILED"), "{output}");
    // The +x bit happens BEFORE the restart: that was the cause of the 502.
    let calls = l.calls();
    let chmod = calls.find("chmod 755").unwrap_or(0);
    let kill = calls.find("pidof megadaemon-core").unwrap_or(usize::MAX);
    assert!(chmod < kill, "the chmod came after the kill: {calls}");
}

#[test]
fn push_reports_the_phone() {
    let l = Lab::new();
    let bin = l.root.join("megadaemon-core");
    std::fs::write(&bin, b"contenido\n").unwrap();
    let port = health_server();
    let (code, output) = run(
        &l,
        &[
            env!("CARGO_BIN_EXE_mdtools"),
            "push",
            "--bin",
            &bin.to_string_lossy(),
            "--port",
            &port.to_string(),
        ],
        &[],
    );
    assert_eq!(code, 0, "the best case should exit with 0: {output}");
    assert!(output.contains("the phone is serving"), "{output}");
    let calls = l.calls();
    assert!(calls.contains("push"), "the push did NOT happen: {calls}");
}

// ----------------------------------------------------------- md-install ---

#[test]
fn build_needs_the_ndk() {
    let l = Lab::new();
    let (code, output) = run(
        &l,
        &[
            env!("CARGO_BIN_EXE_mdtools"),
            "install",
            "build-arm64",
            "--ndk",
            "/opt/ndk/does-not-exist",
        ],
        &[],
    );
    assert_eq!(code, 1, "it should exit with 1 (NOT 0): {output}");
    assert!(output.contains("there is NO clang of the NDK"), "{output}");
}

#[test]
fn install_needs_the_checksum() {
    let l = Lab::new();
    let mut routes = HashMap::new();
    let json = r#"{"tag_name":"vtest","assets":[{"name":"mdtools-arm64","browser_download_url":"http://127.0.0.1:1/assets/mdtools-arm64"}]}"#;
    routes.insert(
        "/repos/falso/falso/releases/latest".to_string(),
        (200, json.as_bytes().to_vec()),
    );
    let base = server(routes);
    let (code, output) = run(
        &l,
        &[env!("CARGO_BIN_EXE_mdtools"), "install", "--repo", "falso/falso"],
        &[("MD_MOVIL_GITHUB_API", base.as_str())],
    );
    assert_eq!(code, 2, "it should exit with 2 (NOT 0): {output}");
    assert!(output.contains("does NOT publish"), "{output}");
    let calls = l.calls();
    assert!(
        !calls.contains("push"),
        "something was pushed without a checksum: {calls}"
    );
}

#[test]
fn install_refuses_a_bad_checksum() {
    let l = Lab::new();
    let (base, routes) = shared_server();
    let body = b"el binario".to_vec();
    let json = release_falsa(&base, &body);
    put_route(&routes, "/repos/falso/falso/releases/latest", 200, json.as_bytes());
    put_route(&routes, "/assets/bin", 200, &body);
    put_route(
        &routes,
        "/assets/sha",
        200,
        format!("{}  mdtools-arm64\n", "0".repeat(64)).as_bytes(),
    );
    let json2 = json.replace("http://127.0.0.1:1", &base);
    let mut rutas2 = HashMap::new();
    rutas2.insert(
        "/repos/falso/falso/releases/latest".to_string(),
        (200, json2.as_bytes().to_vec()),
    );
    let base2 = server(rutas2);
    // The assets are served by the FIRST server (its routes are the ones of
    // the assets), the API by the second one.
    let (code, output) = run(
        &l,
        &[env!("CARGO_BIN_EXE_mdtools"), "install", "--repo", "falso/falso"],
        &[("MD_MOVIL_GITHUB_API", base2.as_str())],
    );
    assert_eq!(code, 2, "it should exit with 2 (NOT 0): {output}");
    assert!(output.contains("does NOT match"), "{output}");
    let calls = l.calls();
    assert!(
        !calls.contains("push"),
        "something was pushed with a bad checksum: {calls}"
    );
}

// --------------------------------------------------------------- md-relay ---

#[test]
fn relay_needs_the_token() {
    let l = Lab::new();
    let (code, output) = run(
        &l,
        &[env!("CARGO_BIN_EXE_mdtools"), "relay", "install", "--token-file", "/does/not/exist"],
        &[],
    );
    assert_eq!(code, 1, "it should exit with 1 (NOT 0): {output}");
    assert!(output.contains("NO token of DuckDNS"), "{output}");
}

#[test]
fn relay_fails_when_the_domain_is_dead() {
    // THIS is the lie of the shell: relay-pc.sh ended with 0 even when the
    // domain did not resolve.
    let l = Lab::new();
    let token = l.root.join("duckdns.token");
    std::fs::write(&token, "token-de-prueba\n").unwrap();
    let mut routes = HashMap::new();
    routes.insert(
        "/update".to_string(),
        (200, b"OK".to_vec()),
    );
    routes.insert("/".to_string(), (200, b"1.2.3.4".to_vec()));
    let base = server(routes);
    let (code, output) = run(
        &l,
        &[
            env!("CARGO_BIN_EXE_mdtools"),
            "relay",
            "install",
            "--domain",
            "no-such-domain.invalid",
            "--token-file",
            &token.to_string_lossy(),
        ],
        &[
            ("MD_MOVIL_DUCKDNS", base.as_str()),
            ("MD_MOVIL_IPIFY", base.as_str()),
            ("MD_MOVIL_RELAY_BASE", base.as_str()),
        ],
    );
    assert_eq!(code, 1, "it should exit with 1 (NOT 0): {output}");
    assert!(output.contains("does NOT resolve"), "{output}");
}

#[test]
fn relay_hides_the_token() {
    let l = Lab::new();
    let token = l.root.join("duckdns.token");
    std::fs::write(&token, "token-secreto-de-duckdns\n").unwrap();
    let (code, output) = run(
        &l,
        &[
            env!("CARGO_BIN_EXE_mdtools"),
            "relay",
            "diagnose",
            "--token-file",
            &token.to_string_lossy(),
        ],
        &[("MD_MOVIL_IPIFY", "http://127.0.0.1:1")],
    );
    // The diagnosis of a phone that does not answer is a failure, but the
    // token must NEVER be printed.
    assert!(!output.contains("token-secreto-de-duckdns"), "the token was PRINTED: {output}");
    assert!(output.contains("sha16"), "the fingerprint is not in the output: {output}");
    let _ = code;
}

// ----------------------------------------------------------- md-rescue ---

/// The release of the fake repository (the assets point at the fake server).
fn release_falsa(base: &str, binario: &[u8]) -> String {
    let sha = megadaemon_herramientas::sha::sha256_hex(binario);
    format!(
        r#"{{"tag_name":"vtest","assets":[{{"name":"mdtools-arm64","browser_download_url":"{base}/assets/bin"}},{{"name":"mdtools-arm64.sha256","browser_download_url":"{base}/assets/sha"}}]}}"#
    )
}

#[test]
fn rescue_recovers_and_verifies() {
    let l = Lab::new();
    let body = b"el binario del movil\n".to_vec();
    let sha = megadaemon_herramientas::sha::sha256_hex(&body);
    let (base, routes) = shared_server();
    // The release points at ITSELF (the same fake server).
    let json = release_falsa(&base, &body);
    put_route(&routes, "/repos/falso/falso/releases/latest", 200, json.as_bytes());
    put_route(&routes, "/assets/bin", 200, &body);
    put_route(
        &routes,
        "/assets/sha",
        200,
        format!("{sha}  mdtools-arm64\n").as_bytes(),
    );
    put_route(
        &routes,
        "/resolve",
        200,
        br#"{"Answer":[{"name":"mdtmfnc.duckdns.org","type":1,"data":"1.2.3.4"}]}"#,
    );
    put_route(&routes, "/health", 200, b"{\"ok\":true}");
    let puerto = health_server();
    let (code, output) = run(
        &l,
        &[
            env!("CARGO_BIN_EXE_mdtools"),
            "rescue",
            "--repo",
            "falso/falso",
            "--port",
            &puerto.to_string(),
        ],
        &[
            ("MD_MOVIL_GITHUB_API", base.as_str()),
            ("MD_MOVIL_DOH", base.as_str()),
            ("MD_MOVIL_RELAY_BASE", base.as_str()),
        ],
    );
    assert_eq!(code, 0, "the best case should exit with 0: {output}");
    assert!(output.contains("the sha256 is verified"), "{output}");
    assert!(output.contains("the stable door is open"), "{output}");
    let calls = l.calls();
    assert!(calls.contains("push"), "the tool was not pushed: {calls}");
    assert!(
        calls.contains("mdtools recover"),
        "the recovery did NOT run on the phone: {calls}"
    );
}

#[test]
fn rescue_needs_the_checksum() {
    let l = Lab::new();
    let mut routes = HashMap::new();
    let json = r#"{"tag_name":"vtest","assets":[{"name":"mdtools-arm64","browser_download_url":"http://127.0.0.1:1/assets/bin"}]}"#;
    routes.insert(
        "/repos/falso/falso/releases/latest".to_string(),
        (200, json.as_bytes().to_vec()),
    );
    let base = server(routes);
    let (code, output) = run(
        &l,
        &[env!("CARGO_BIN_EXE_mdtools"), "rescue", "--repo", "falso/falso"],
        &[("MD_MOVIL_GITHUB_API", base.as_str())],
    );
    assert_eq!(code, 2, "it should exit with 2 (NOT 0): {output}");
    assert!(output.contains("does NOT publish"), "{output}");
    let calls = l.calls();
    assert!(
        !calls.contains("push"),
        "something was pushed without a checksum: {calls}"
    );
}

#[test]
fn rescue_fails_when_the_phone_is_dead() {
    let l = Lab::new();
    let body = b"el binario del movil\n".to_vec();
    let sha = megadaemon_herramientas::sha::sha256_hex(&body);
    let (base, routes) = shared_server();
    let json = release_falsa(&base, &body);
    put_route(&routes, "/repos/falso/falso/releases/latest", 200, json.as_bytes());
    put_route(&routes, "/assets/bin", 200, &body);
    put_route(
        &routes,
        "/assets/sha",
        200,
        format!("{sha}  mdtools-arm64\n").as_bytes(),
    );
    // Port 1: nothing answers /health on the phone.
    let (code, output) = run(
        &l,
        &[
            env!("CARGO_BIN_EXE_mdtools"),
            "rescue",
            "--repo",
            "falso/falso",
            "--port",
            "1",
        ],
        &[
            ("MD_MOVIL_GITHUB_API", base.as_str()),
            ("MD_MOVIL_DOH", base.as_str()),
            ("MD_MOVIL_RELAY_BASE", base.as_str()),
        ],
    );
    assert_eq!(code, 2, "a dead phone should exit with 2 (NOT 0): {output}");
    assert!(output.contains("/health answered 0"), "{output}");
}

// ---------------------------------------------------------- the self-update ---

/// The ELF machine of a file (`None` when the file is not an ELF).
fn machine_of(path: &std::path::Path) -> Option<u16> {
    let mut head = [0u8; 20];
    let mut f = std::fs::File::open(path).ok()?;
    std::io::Read::read_exact(&mut f, &mut head).ok()?;
    if &head[0..4] != b"\x7fELF" {
        return None;
    }
    let pair = [head[18], head[19]];
    Some(if head[5] == 2 {
        u16::from_be_bytes(pair)
    } else {
        u16::from_le_bytes(pair)
    })
}

/// The tool NEVER replaces itself with a binary of another machine.
///
/// MEASURED (2026-12-13): before the fix, the tool downloaded the published
/// `mdtools-arm64` on an x86_64 host and renamed it over itself, and the bank
/// of the PC tools died with "Exec format error".  The fake release publishes
/// a binary whose ELF machine is one bit away from the one of the binary under
/// test (so it can never be ours) with its REAL checksum: on a machine that is
/// not aarch64 the name of the asset refuses it before the download, on
/// aarch64 the ELF header refuses it after the download.  Either way the
/// binary under test must come out untouched.
#[test]
fn the_self_update_never_installs_a_binary_of_another_machine() {
    let l = Lab::new();
    let bin_path = env!("CARGO_BIN_EXE_mdtools");
    let mine = machine_of(std::path::Path::new(bin_path)).expect("the binary under test is an ELF");
    let mut head = [0u8; 20];
    head[0..4].copy_from_slice(b"\x7fELF");
    head[4] = 2;
    head[5] = 1;
    head[6] = 1;
    head[18..20].copy_from_slice(&(mine ^ 1).to_le_bytes());
    let body = head.to_vec();
    let sha = megadaemon_herramientas::sha::sha256_hex(&body);
    let (base, routes) = shared_server();
    // The resolver of the tool also wants the daemon of this platform: the
    // fake release publishes the three names (android-arm64, linux-arm64 and
    // linux-x86_64), so the test is the same on every machine.
    let json = format!(
        r#"{{"tag_name":"vtest","assets":[
{{"name":"mdtools-arm64","browser_download_url":"{base}/assets/bin"}},
{{"name":"mdtools-arm64.sha256","browser_download_url":"{base}/assets/sha"}},
{{"name":"megadaemon-core-android-arm64","browser_download_url":"{base}/assets/bin"}},
{{"name":"megadaemon-core-android-arm64.sha256","browser_download_url":"{base}/assets/sha"}},
{{"name":"megadaemon-core-linux-arm64","browser_download_url":"{base}/assets/bin"}},
{{"name":"megadaemon-core-linux-arm64.sha256","browser_download_url":"{base}/assets/sha"}},
{{"name":"megadaemon-core-linux-x86_64","browser_download_url":"{base}/assets/bin"}},
{{"name":"megadaemon-core-linux-x86_64.sha256","browser_download_url":"{base}/assets/sha"}}]}}"#
    );
    put_route(&routes, "/repos/falso/falso/releases/latest", 200, json.as_bytes());
    put_route(&routes, "/assets/bin", 200, &body);
    put_route(&routes, "/assets/sha", 200, format!("{sha}  mdtools-arm64\n").as_bytes());
    let before = std::fs::read(bin_path).unwrap();
    let (code, output) = run(
        &l,
        &[bin_path, "self-update", "--repo", "falso/falso"],
        &[("MD_ONELINER_API_BASE", base.as_str())],
    );
    assert!(
        output.contains("for another machine"),
        "the tool did NOT refuse the binary of another machine: {output}"
    );
    assert_ne!(code, 0, "a refused self-update cannot exit with 0: {output}");
    let after = std::fs::read(bin_path).unwrap();
    assert!(
        before == after,
        "the tool replaced ITSELF with a binary of another machine"
    );
}
