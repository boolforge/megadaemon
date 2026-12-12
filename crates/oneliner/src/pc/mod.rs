//! The tooling of MegaDaemon from the PC: the installer, the relay and
//! the push of the binary.
//!
//! WHY A CRATE OF ITS OWN
//! -----------------------
//! These jobs belong to NEITHER of the two homes that are proven:
//!
//!   * `crates/oneliner` is the tool of the PHONE: it has to stay small
//!     (it is downloaded to a phone whose daemon is dead) and it must not
//!     depend on the daemon.
//!   * `crates/rescate` is the rescue of the BINARY of the daemon: it
//!     downloads it, verifies it and rolls it back.
//!
//! The installer, the relay and the push talk to the phone with `adb`,
//! write files in `/etc`, reload a system service and resolve a domain:
//! none of that belongs on the phone, and none of it belongs in the rescue.
//! So they live here, in a crate of their own that never reaches the device.
//!
//! THE RULES (the same for the three tools)
//! ----------------------------------------
//!   * A FAILURE NEVER EXITS 0.  The shell of `deploy/relay-pc.sh` ended
//!     with 0 even with the domain broken, and the shell of
//!     `deploy/deploy-arm64.sh` ended with 0 even with the daemon dead.
//!   * A SECRET IS NEVER IN THE ARGV NOR IN THE LOG: the DuckDNS token is
//!     read from a file with mode 0600 and only its SHA-16 is printed.
//!   * IDEMPOTENT: running it twice leaves the same state.

pub mod install;
pub mod push;
pub mod relay;
pub mod rescue;

use megadaemon_herramientas::proc;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The version of these tools.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The prefix of the phone.
pub const PREFIX: &str = "/data/local/tmp/megadaemon";

/// The repository that publishes the releases.
pub const REPO: &str = "boolforge/megadaemon";

/// One line on the terminal.
pub fn say(step: &str, text: &str) {
    println!("[{step}] {text}");
}

/// One line of warning.
pub fn warn(step: &str, text: &str) {
    eprintln!("[{step}] {text}");
}

/// The options of the tools: a flag with a value and a flag without one.
pub struct Args {
    /// The pairs of flag and value.
    pub vals: Vec<(String, String)>,
    /// The flags that are alone.
    pub flags: Vec<String>,
    /// The words that are not flags.
    pub words: Vec<String>,
}

impl Args {
    /// Reads the command line.
    pub fn from(argv: &[String]) -> Args {
        let mut vals = Vec::new();
        let mut flags = Vec::new();
        let mut words = Vec::new();
        let mut i = 0;
        while i < argv.len() {
            let a = argv[i].clone();
            if let Some(name) = a.strip_prefix("--") {
                if let Some((n, v)) = name.split_once('=') {
                    vals.push((n.to_string(), v.to_string()));
                } else if i + 1 < argv.len() && !argv[i + 1].starts_with("--") {
                    vals.push((name.to_string(), argv[i + 1].clone()));
                    i += 1;
                } else {
                    flags.push(name.to_string());
                }
            } else {
                words.push(a);
            }
            i += 1;
        }
        Args { vals, flags, words }
    }

    /// The value of a flag (the empty one when it is not there).
    pub fn val(&self, name: &str) -> String {
        self.vals
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    /// Whether a flag is there.
    pub fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name) || self.vals.iter().any(|(n, _)| n == name)
    }

    /// The first word (the use of the tool).
    pub fn word(&self, n: usize) -> String {
        self.words.get(n).cloned().unwrap_or_default()
    }
}

/// Runs `adb` and returns its stdout (None when it fails).
pub fn adb(args: &[&str]) -> Option<String> {
    let out = proc::run("adb", args)?;
    if !out.ok() {
        return None;
    }
    Some(out.stdout.trim().to_string())
}

/// Whether `adb` is installed.
pub fn adb_esta() -> bool {
    proc::which("adb").is_some()
}

/// The serial of the phone (the first one in state `device`).
pub fn serial(explicito: &str) -> Option<String> {
    if !explicito.is_empty() {
        return Some(explicito.to_string());
    }
    let out = proc::run("adb", &["devices"])?;
    for line in out.stdout.lines().skip(1) {
        let mut campos = line.split_whitespace();
        let Some(s) = campos.next() else { continue };
        let estado = campos.next().unwrap_or("");
        if estado == "device" {
            return Some(s.to_string());
        }
    }
    None
}

/// An HTTP request: the status and the body.
///
/// A status of 0 means THERE WAS NO ANSWER (the connection failed).
pub fn http(
    metodo: &str,
    url: &str,
    body: Option<&str>,
    cabeceras: &[(&str, &str)],
    timeout_s: u64,
) -> (u32, String) {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_s)))
        .http_status_as_error(false)
        .build();
    let agente = ureq::Agent::new_with_config(config);
    let respuesta = if metodo == "POST" {
        let mut peticion = agente.post(url);
        for (name, value) in cabeceras {
            peticion = peticion.header(*name, *value);
        }
        peticion.send(body.unwrap_or("").as_bytes())
    } else {
        let mut peticion = agente.get(url);
        for (name, value) in cabeceras {
            peticion = peticion.header(*name, *value);
        }
        peticion.call()
    };
    match respuesta {
        Ok(r) => {
            let estado = r.status().as_u16() as u32;
            let mut b = r.into_body();
            let texto = b.read_to_string().unwrap_or_default();
            (estado, texto)
        }
        Err(_) => (0, String::new()),
    }
}

/// An HTTP GET that returns the BODY AS BYTES (a binary download).
///
/// A status of 0 means THERE WAS NO ANSWER.
pub fn http_bytes(url: &str, timeout_s: u64) -> (u32, Vec<u8>) {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_s)))
        .http_status_as_error(false)
        .build();
    let agente = ureq::Agent::new_with_config(config);
    match agente.get(url).call() {
        Ok(r) => {
            let estado = r.status().as_u16() as u32;
            let mut b = r.into_body();
            let bytes = b.read_to_vec().unwrap_or_default();
            (estado, bytes)
        }
        Err(_) => (0, Vec::new()),
    }
}

/// The fingerprint of a secret (16 hexadecimal characters).
pub fn sha16(texto: &str) -> String {
    megadaemon_herramientas::sha::sha16(texto)
}

/// The SHA-256 of a file (hexadecimal).
pub fn sha256_de(path: &Path) -> Option<String> {
    megadaemon_herramientas::sha::sha256_file(&path.to_string_lossy()).ok()
}

/// The first hexadecimal token of a `.sha256` file.
pub fn sha_de_fichero(texto: &str) -> String {
    texto
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split_whitespace().next().unwrap_or("").to_string())
        .unwrap_or_default()
}

/// Writes a file with mode 0600 (the secrets live there).
pub fn escribir_secreto(path: &Path, contenido: &str) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    use std::io::Write;
    f.write_all(contenido.as_bytes())?;
    f.flush()
}

/// Writes a file with mode 0644 (the configuration of a proxy).
pub fn escribir_config(path: &Path, contenido: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, contenido)
}

/// Whether a host resolves (the DNS of the relay).
pub fn resuelve(host: &str) -> Option<String> {
    use std::net::ToSocketAddrs;
    match (host, 0u16).to_socket_addrs() {
        Ok(mut it) => it.next().map(|a| a.ip().to_string()),
        Err(_) => None,
    }
}

/// The folder that holds the release assets.
pub fn dist() -> PathBuf {
    PathBuf::from("dist")
}

/// The release of the repository: the tag, the URL of the binary and the URL
/// of its checksum.
///
/// The tag is resolved by the API (there is no @BT@latest@BT@ tag: the tags
/// are @BT@v<sha>@BT@) and the checksum is the one that the release
/// publishes, never a constant of this file.
pub fn release_assets(repo: &str, api: &str, activo: &str) -> Result<(String, String, String), String> {
    let (code, body) = http(
        "GET",
        &format!("{api}/repos/{repo}/releases/latest"),
        None,
        &[("Accept", "application/vnd.github+json")],
        30,
    );
    if code != 200 {
        return Err(format!("the release could NOT be resolved (HTTP {code})"));
    }
    let json: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("the answer is not JSON: {e}"))?;
    let tag = json
        .get("tag_name")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_string();
    let vacio = Vec::new();
    let assets = json
        .get("assets")
        .and_then(|a| a.as_array())
        .unwrap_or(&vacio);
    let url_de = |name: &str| -> Option<String> {
        assets
            .iter()
            .find(|a| a.get("name").and_then(|n| n.as_str()) == Some(name))
            .and_then(|a| a.get("browser_download_url"))
            .and_then(|u| u.as_str())
            .map(String::from)
    };
    let binary = url_de(activo)
        .ok_or_else(|| format!("the release {tag} does NOT publish {activo}"))?;
    let checksum = url_de(&format!("{activo}.sha256")).ok_or_else(|| {
        format!("the release {tag} does NOT publish {activo}.sha256: nothing is installed")
    })?;
    Ok((tag, binary, checksum))
}

/// The A record of a domain, asked over DNS over HTTPS.
///
/// It is the PROOF that the domain points where it has to point: DuckDNS
/// answers "OK" even when the subdomain does not exist in the account.
pub fn registro_a(dominio: &str, base: &str) -> Option<String> {
    let (code, body) = http(
        "GET",
        &format!("{base}/resolve?name={dominio}&type=A"),
        None,
        &[("Accept", "application/dns-json")],
        15,
    );
    if code != 200 {
        return None;
    }
    let json: serde_json::Value = serde_json::from_str(&body).ok()?;
    let respuestas = json.get("Answer")?.as_array()?;
    for r in respuestas {
        let tipo = r.get("type").and_then(|t| t.as_u64()).unwrap_or(0);
        let datos = r.get("data").and_then(|d| d.as_str()).unwrap_or("");
        if tipo == 1 && !datos.is_empty() {
            return Some(datos.to_string());
        }
    }
    None
}

