//! The emergency tool of the phone, in Rust.
//!
//! WHY (measured 2026-12-07 on the boss's phone): the daemon died, the tunnel
//! answered 502 because the origin refused, and the only way in was the LAN.
//! The shell one-liner is 2,657 lines and cannot run without the stack it
//! installs.  This tool does NOT depend on the daemon: that is the point.
//!
//! WHAT IT REUSES: megadaemon-rescate (the release through the API, the
//! download with retries and a .part, the checksum verified BEFORE any write,
//! the atomic install that keeps the .prev, the journal).  What it adds: the
//! START, the repairs, the deep diagnosis, the report and the prompt.
//!
//! THE USES (one binary, one command each):
//!   recover     install the release, start the stack, verify /health, and if
//!               it does not answer take the stuck stack down BY PID and retry
//!   reinstall   the same, but removing the binaries first (the state stays)
//!   repair      stale locks, orphan cloudflared, permissions, a stuck stack
//!   provide     put in the prefix what is missing (itself, the watchdog)
//!   enable      adb over TCP as root, or sshd as root
//!   update      recover + self-update
//!   analyze     read the journal and the logs and summarize them
//!   diagnose    the quick state;  deep  the full one
//!   prompt      write the versioned, date-coded report AND the prompt to
//!               send back (both ways: the file and the text)
//!   clean       temp files, old .prev, old logs, caches
//!   self-update replace itself with the newest published binary and re-exec
//!
//! EXIT CODES: 0 = done; 1 = done with warnings; 2 = failure.

use megadaemon_oneliner::{keys, redact, seek, Insight, Keyless, UreqTransport};
use megadaemon_rescate::{checksum, install, journal, net, release};
use std::io::Write;

mod extra;
pub mod pc;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The version of this binary (it goes into the report).
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Where the daemon lives on the phone.
const DEFAULT_INSTALL: &str = "/data/adb/megadaemon";
/// Where the state lives on the phone.
const DEFAULT_STATE: &str = "/data/adb/megadaemon/state";
/// The legacy prefix of the phone (the one the shell of deploy/ used).
const DEFAULT_PREFIX: &str = "/data/local/tmp/megadaemon";
/// Where Magisk runs the services of the phone.
const DEFAULT_SERVICE_D: &str = "/data/adb/service.d";
/// The repository that publishes the releases (PUBLIC: no credential needed).
const DEFAULT_REPO: &str = "boolforge/megadaemon";
/// The port of the cockpit.
const DEFAULT_PORT: u16 = 9090;
/// The supervisor of the stack (it starts the daemon and keeps it alive).
const SUPERVISOR: &str = "/data/adb/service.d/99-megadaemon.sh";
/// How long the daemon has to answer /health after a start.
const START_DEADLINE_S: u64 = 120;
/// The asset of this tool.
const ASSET_ONELINER: &str = "mdtools-arm64";

/// The asset of the daemon for this platform.
fn asset_daemon() -> &'static str {
    if cfg!(target_os = "android") {
        "megadaemon-core-android-arm64"
    } else if cfg!(target_arch = "aarch64") {
        "megadaemon-core-linux-arm64"
    } else {
        "megadaemon-core-linux-x86_64"
    }
}

/// One line on the terminal (the phone has a small screen).
fn say(step: &str, text: &str) {
    println!("[{step}] {text}");
    let _ = std::io::stdout().flush();
}

/// One line in the journal (one JSON line per operation).
fn record(state: &Path, step: &str, ok: bool, detail: &str) {
    let entry = journal::JournalEntry {
        ts: journal::now_epoch(),
        step: step.to_string(),
        ok,
        detail: detail.to_string(),
    };
    let _ = journal::append(&state.join("oneliner.log"), &entry);
}

/// The body of /health, or the reason why it does not answer.
fn health(port: u16, timeout: Duration) -> Result<String, String> {
    net::get_text(
        &format!("http://127.0.0.1:{port}/health"),
        None,
        "*/*",
        timeout,
        0,
    )
}

/// A file as text (empty when it cannot be read).
fn leer(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The last n lines of a file.
fn cola(path: &Path, n: usize) -> String {
    let t = leer(path);
    let lines: Vec<&str> = t.lines().collect();
    let desde = lines.len().saturating_sub(n);
    lines[desde..].join("\n")
}

/// Runs a command and returns its stdout when it worked.
fn sh(cmd: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(cmd).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The date code of the report (UTC).
fn fecha() -> String {
    sh("/system/bin/date", &["-u", "+%Y%m%dT%H%M%SZ"])
        .or_else(|| sh("date", &["-u", "+%Y%m%dT%H%M%SZ"]))
        .unwrap_or_else(|| "sin-fecha".to_string())
}

/// The free space of a path in KiB (None when df does not answer).
fn espacio(path: &Path) -> Option<u64> {
    let txt = sh("/system/bin/df", &["-k", &path.to_string_lossy()])
        .or_else(|| sh("df", &["-k", &path.to_string_lossy()]))?;
    let ultima = txt.lines().last()?;
    ultima.split_whitespace().nth(3)?.parse().ok()
}

/// The PIDs whose complete argv contains the needle (read from /proc).
///
/// It is used to take down a supervisor or a daemon that is STUCK: the
/// measured failure of 2026-12-07 was a supervisor alive and blocked in the
/// auto-update of a binary that listened and never answered.
fn pids_de(needle: &str) -> Vec<i32> {
    let mut out = Vec::new();
    let Ok(entradas) = std::fs::read_dir("/proc") else {
        return out;
    };
    for e in entradas.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else {
            continue;
        };
        let Ok(cmd) = std::fs::read(e.path().join("cmdline")) else {
            continue;
        };
        let texto = String::from_utf8_lossy(&cmd).replace('\0', " ");
        if texto.contains(needle) {
            out.push(pid);
        }
    }
    out
}

/// Kills by PID (never by name: pkill -f is forbidden on this phone).
fn matar(pids: &[i32]) -> usize {
    let mut n = 0;
    for pid in pids {
        if std::process::Command::new("/system/bin/kill")
            .arg("-9")
            .arg(pid.to_string())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            n += 1;
        }
    }
    n
}

/// One harvested key: the provider, its fingerprint (sha16) and where it came from.
///
/// The VALUE never leaves this process: it goes only into the HTTP request to
/// the provider, and what is printed and journaled is the fingerprint.
struct Clave {
    proveedor: String,
    huella: String,
    origen: String,
    valor: String,
}

/// The places where a key of a provider can be.
fn sitios_de(proveedor: &str) -> (Vec<String>, Vec<String>) {
    let envs: Vec<String> = match proveedor {
        "google" => vec!["GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_GENAI_API_KEY"],
        "openrouter" => vec!["OPENROUTER_API_KEY"],
        "openai" => vec!["OPENAI_API_KEY"],
        "minimax" => vec!["MINIMAX_API_KEY"],
        "anthropic" => vec!["ANTHROPIC_API_KEY"],
        _ => vec![],
    }
    .into_iter()
    .map(String::from)
    .collect();
    let archivos: Vec<String> = [
        "/data/adb/megadaemon/state",
        "/data/adb/megadaemon/md-secrets",
        "/data/adb/megadaemon/.secrets",
        "/sdcard/megadaemon",
        "/data/data/com.termux/files/home/.config/megadaemon",
    ]
    .iter()
    .map(|d| format!("{d}/{proveedor}.key"))
    .collect();
    (envs, archivos)
}

/// Harvests the keys of the providers: the environment first, then the files.
fn cosechar() -> Vec<Clave> {
    let mut out = Vec::new();
    let _ = &out;
    for proveedor in ["google", "openrouter", "openai", "minimax", "anthropic"] {
        let (envs, archivos) = sitios_de(proveedor);
        let mut encontrado: Option<(String, String)> = None;
        for e in &envs {
            if let Ok(v) = std::env::var(e) {
                if !v.trim().is_empty() {
                    encontrado = Some((v.trim().to_string(), format!("env {e}")));
                    break;
                }
            }
        }
        if encontrado.is_none() {
            for a in &archivos {
                if let Ok(v) = std::fs::read_to_string(a) {
                    if !v.trim().is_empty() {
                        encontrado = Some((v.trim().to_string(), a.clone()));
                        break;
                    }
                }
            }
        }
        if let Some((valor, origen)) = encontrado {
            let huella = checksum::sha256_bytes(valor.as_bytes());
            out.push(Clave {
                proveedor: proveedor.to_string(),
                huella: huella[..16.min(huella.len())].to_string(),
                origen,
                valor,
            });
        }
    }
    out
}

/// The roots where a key can be, and how deep the scan goes.
///
/// The scan is BOUNDED on purpose (depth, number of files and size): an
/// emergency tool cannot hang walking /data.
const RAICES: &[&str] = &[
    "/data/adb/megadaemon/state",
    "/data/adb/megadaemon/md-secrets",
    "/data/adb/megadaemon/.secrets",
    "/data/adb/megadaemon",
    "/sdcard/megadaemon",
    "/sdcard/Download",
    "/data/data/com.termux/files/home",
    "/data/local/tmp",
];
const PROFUNDIDAD: usize = 4;
const MAX_FICHEROS: usize = 3000;
const MAX_BYTES: u64 = 64 * 1024;

/// The keywords that tell which provider a key belongs to.
const PROVEEDORES: &[&str] = &[
    "openrouter",
    "gemini",
    "google",
    "openai",
    "anthropic",
    "minimax",
    "deepseek",
    "groq",
    "mistral",
    "xai",
];

/// The provider of a path or of a JSON key path (None when it is not ours).
fn clasificar(texto: &str) -> Option<String> {
    let t = texto.to_lowercase();
    for p in PROVEEDORES {
        if t.contains(p) {
            return Some(match *p {
                "gemini" | "google" => "google".to_string(),
                otro => otro.to_string(),
            });
        }
    }
    None
}

/// The fingerprint (sha16) of a value: what is printed and journaled.
fn huella_de(valor: &str) -> String {
    let h = checksum::sha256_bytes(valor.as_bytes());
    h[..16.min(h.len())].to_string()
}

/// Walks a JSON tree looking for fields that carry a key of a provider.
fn recoger_json(valor: &serde_json::Value, camino: &str, salida: &mut Vec<Clave>) {
    match valor {
        serde_json::Value::Object(mapa) => {
            for (k, v) in mapa {
                let nuevo = format!("{camino}/{k}");
                let es_campo_de_clave = ["api_key", "apikey", "token", "secret", "key"]
                    .iter()
                    .any(|c| k.to_lowercase().contains(c));
                if es_campo_de_clave {
                    if let Some(s) = v.as_str() {
                        let s = s.trim();
                        if !s.is_empty() && s.len() < 400 && !s.contains(' ') {
                            if let Some(p) = clasificar(&nuevo) {
                                salida.push(Clave {
                                    proveedor: p,
                                    huella: huella_de(s),
                                    origen: nuevo.clone(),
                                    valor: s.to_string(),
                                });
                            }
                        }
                    }
                }
                recoger_json(v, &nuevo, salida);
            }
        }
        serde_json::Value::Array(lista) => {
            for (i, v) in lista.iter().enumerate() {
                recoger_json(v, &format!("{camino}[{i}]"), salida);
            }
        }
        _ => {}
    }
}

/// The scan of the filesystem: key-like files and JSON configs with a key.
///
/// It finds what the fixed list does not: the store of the daemon, the config
/// of an installed app, a key dropped in /sdcard/Download.
fn escanear(o: &Opts) -> Vec<Clave> {
    let mut salida = Vec::new();
    let mut vistos = 0usize;
    let mut raices: Vec<PathBuf> = RAICES.iter().map(PathBuf::from).collect();
    // The directories of THIS run always go first: the bank (and a phone with
    // another prefix) must be scanned too (MEASURED by the bank: with a
    // custom --state-dir the harvest found nothing).
    raices.insert(0, o.state_dir.clone());
    raices.insert(1, o.install_dir.clone());
    let mut pila: Vec<(PathBuf, usize)> = raices.into_iter().map(|r| (r, 0)).collect();
    while let Some((dir, nivel)) = pila.pop() {
        if nivel > PROFUNDIDAD || vistos > MAX_FICHEROS {
            continue;
        }
        let Ok(entradas) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entradas.flatten() {
            vistos += 1;
            if vistos > MAX_FICHEROS {
                break;
            }
            let ruta = e.path();
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                pila.push((ruta, nivel + 1));
                continue;
            }
            if m.len() > MAX_BYTES {
                continue;
            }
            let nombre = ruta
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let nombre_min = nombre.to_lowercase();
            let parece_clave = ["key", "token", "secret", "credential", "api"]
                .iter()
                .any(|k| nombre_min.contains(k));
            let es_json = nombre_min.ends_with(".json");
            if !parece_clave && !es_json {
                continue;
            }
            let Ok(contenido) = std::fs::read_to_string(&ruta) else {
                continue;
            };
            if parece_clave {
                let v = contenido.trim();
                if !v.is_empty() && v.len() < 400 && !v.contains(' ') && !v.contains('\n') {
                    if let Some(p) = clasificar(&ruta.to_string_lossy()) {
                        salida.push(Clave {
                            proveedor: p,
                            huella: huella_de(v),
                            origen: ruta.display().to_string(),
                            valor: v.to_string(),
                        });
                    }
                }
            }
            if es_json {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&contenido) {
                    recoger_json(&v, &ruta.display().to_string(), &mut salida);
                }
            }
        }
    }
    salida
}

/// Everything it knows: the environment, the fixed files and the scan.
fn cosechar_todo(o: &Opts) -> Vec<Clave> {
    let mut todo = cosechar();
    for c in escanear(o) {
        if !todo.iter().any(|x| x.proveedor == c.proveedor && x.huella == c.huella) {
            todo.push(c);
        }
    }
    todo
}

/// A keyless endpoint that answers on this machine or on the gateway of the LAN.
///
/// It returns the WHOLE url of the endpoint (with its path) and the
/// protocol that it speaks.
fn detectar_keyless() -> Option<(String, &'static str)> {
    for base in [
        "http://127.0.0.1:11434",
        "http://127.0.0.1:1234",
        "http://127.0.0.1:8000",
        "http://127.0.0.1:8080",
        "http://192.168.1.1:11434",
    ] {
        if net::get_text(&format!("{base}/api/tags"), None, "*/*", Duration::from_secs(3), 0).is_ok() {
            return Some((format!("{base}/api/generate"), "ollama"));
        }
        if net::get_text(&format!("{base}/v1/models"), None, "*/*", Duration::from_secs(3), 0).is_ok() {
            return Some((format!("{base}/chat/completions"), "openai"));
        }
    }
    None
}

/// A POST of JSON with headers; the body of the answer as text.
fn post_json(url: &str, cabeceras: &[(&str, &str)], cuerpo: &str) -> Result<String, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .http_status_as_error(false)
        .build();
    let agente = ureq::Agent::new_with_config(config);
    let mut peticion = agente.post(url).header("Content-Type", "application/json");
    for (nombre, valor) in cabeceras {
        peticion = peticion.header(*nombre, *valor);
    }
    let resp = peticion.send(cuerpo.as_bytes()).map_err(|e| format!("{e}"))?;
    let estado = resp.status().as_u16();
    let mut cuerpo = resp.into_body();
    let texto = cuerpo.read_to_string().map_err(|e| format!("{e}"))?;
    if estado >= 300 {
        return Err(format!("HTTP {estado}: {}", texto.chars().take(400).collect::<String>()));
    }
    Ok(texto)
}

/// The options of the run.
struct Opts {
    install_dir: PathBuf,
    state_dir: PathBuf,
    /// The prefix of the phone (the legacy one, the one the shell used).
    prefix: PathBuf,
    /// Where the services of Magisk live.
    service_d: PathBuf,
    repo: String,
    port: u16,
    llm_url: Option<String>,
    llm_model: String,
    self_update: bool,
    cmd: String,
    arg: String,
    arg2: String,
    arg3: String,
    /// The expected checksum (SHA-256 or SHA-16).
    sha: String,
    /// The binary to install.
    bin: String,
    /// Where to install it.
    dest: String,
    /// The MCP endpoint (empty: the local one).
    mcp_url: String,
    /// The base of the daemon (empty: the local one).
    base_url: String,
    /// The legacy tunnel (8765) is wanted.
    legacy_tunnel: bool,
    /// Do not start anything (the install only).
    no_start: bool,
    /// Do not install the official binary (the diagnosis only).
    no_install: bool,
    /// Restart the daemon after the install.
    restart: bool,
}

fn parse_args() -> Opts {
    let mut o = Opts {
        install_dir: PathBuf::from(DEFAULT_INSTALL),
        state_dir: PathBuf::from(DEFAULT_STATE),
        prefix: PathBuf::from(DEFAULT_PREFIX),
        service_d: PathBuf::from(DEFAULT_SERVICE_D),
        repo: DEFAULT_REPO.to_string(),
        port: DEFAULT_PORT,
        llm_url: std::env::var("MD_ONELINER_LLM_URL").ok(),
        llm_model: std::env::var("MD_ONELINER_LLM_MODEL").unwrap_or_else(|_| "llama3".to_string()),
        self_update: std::env::var("MD_ONELINER_NO_SELF_UPDATE").is_err(),
        cmd: "emergencia".to_string(),
        arg: String::new(),
        arg2: String::new(),
        arg3: String::new(),
        sha: String::new(),
        bin: String::new(),
        dest: String::new(),
        mcp_url: String::new(),
        base_url: String::new(),
        legacy_tunnel: false,
        no_start: false,
        no_install: false,
        restart: true,
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    // The FIRST word is the verb: the words that come after it belong to the
    // verb (the PC tools: "relay install", "install build-arm64").
    let mut verbo: Option<String> = None;
    while i < args.len() {
        let a = args[i].clone();
        let valor = |i: &mut usize| -> Option<String> {
            *i += 1;
            args.get(*i).cloned()
        };
        // The same, but it does NOT swallow a flag: the words of a use are
        // the ones that are not flags.
        let palabra = |i: &mut usize| -> Option<String> {
            let nxt = args.get(*i + 1)?;
            if nxt.starts_with("--") {
                return None;
            }
            *i += 1;
            Some(nxt.clone())
        };
        match a.as_str() {
            "--install-dir" => o.install_dir = PathBuf::from(valor(&mut i).unwrap_or_default()),
            "--state-dir" => o.state_dir = PathBuf::from(valor(&mut i).unwrap_or_default()),
            "--prefix" => o.prefix = PathBuf::from(valor(&mut i).unwrap_or_default()),
            "--service-d" => o.service_d = PathBuf::from(valor(&mut i).unwrap_or_default()),
            "--repo" => o.repo = valor(&mut i).unwrap_or_default(),
            "--port" => o.port = valor(&mut i).and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_PORT),
            "--llm-url" => o.llm_url = valor(&mut i),
            "--llm-model" => o.llm_model = valor(&mut i).unwrap_or_default(),
            "--no-self-update" => o.self_update = false,
            "--sha16" | "--sha" | "--sha256" => o.sha = valor(&mut i).unwrap_or_default(),
            "--bin" => o.bin = valor(&mut i).unwrap_or_default(),
            "--dest" => o.dest = valor(&mut i).unwrap_or_default(),
            "--mcp-url" => o.mcp_url = valor(&mut i).unwrap_or_default(),
            "--base-url" => o.base_url = valor(&mut i).unwrap_or_default(),
            "--legacy-tunnel" => o.legacy_tunnel = true,
            "--no-start" => o.no_start = true,
            "--no-install" => o.no_install = true,
            "--no-restart" => o.restart = false,
            "-h" | "--help" | "help" => o.cmd = "help".to_string(),
            "enable" => {
                o.cmd = "enable".to_string();
                o.arg = valor(&mut i).unwrap_or_default();
                verbo = Some("enable".to_string());
            }
            "mcp" => {
                o.cmd = "mcp".to_string();
                o.arg = palabra(&mut i).unwrap_or_default();
                o.arg2 = palabra(&mut i).unwrap_or_default();
                o.arg3 = palabra(&mut i).unwrap_or_default();
                verbo = Some("mcp".to_string());
            }
            "pending" => {
                o.cmd = "pending".to_string();
                o.arg = palabra(&mut i).unwrap_or_default();
                verbo = Some("pending".to_string());
            }
            otro => {
                if verbo.is_none() {
                    o.cmd = otro.to_string();
                    verbo = Some(otro.to_string());
                }
            }
        }
        i += 1;
    }
    o
}

/// The report of the deep diagnosis: every line is measured on this phone.
fn report(o: &Opts) -> String {
    let mut s = String::new();
    let mut linea = |t: &str| {
        s.push_str(t);
        s.push('\n');
    };
    linea(&format!("# mdtools {VERSION}  {}", fecha()));
    linea(&format!(
        "install_dir={} state_dir={}",
        o.install_dir.display(),
        o.state_dir.display()
    ));
    linea("");
    linea("## machine");
    linea(&format!("loadavg: {}", leer(Path::new("/proc/loadavg")).trim()));
    linea(&format!("uptime: {}", leer(Path::new("/proc/uptime")).trim()));
    for clave in ["MemTotal", "MemAvailable", "SwapFree"] {
        for l in leer(Path::new("/proc/meminfo")).lines() {
            if l.starts_with(clave) {
                linea(l);
            }
        }
    }
    match espacio(&o.install_dir) {
        Some(k) => linea(&format!("free space: {} MiB", k / 1024)),
        None => linea("free space: NOT MEASURED (df does not answer)"),
    }
    linea("");
    linea("## processes (by PID, read from /proc)");
    for (nombre, aguja) in [
        ("supervisor", "99-megadaemon.sh"),
        ("keeper", "97-megadaemon-keeper.sh"),
        ("daemon", "megadaemon-core"),
        ("cloudflared", "cloudflared"),
        ("watchdog", "md-watchdog-tunel"),
    ] {
        linea(&format!("{nombre}: {:?}", pids_de(aguja)));
    }
    linea("");
    linea("## daemon");
    match health(o.port, Duration::from_secs(5)) {
        Ok(b) => linea(&format!(
            "/health answers ({} bytes): {}",
            b.len(),
            b.chars().take(300).collect::<String>()
        )),
        Err(e) => linea(&format!("/health NO answers: {e}")),
    }
    linea("");
    linea("## tunnel");
    let url = leer(&o.state_dir.join("tunnel.url"));
    linea(&format!("tunnel.url: {}", url.trim()));
    if !url.trim().is_empty() {
        match net::get_text(
            &format!("{}/health", url.trim()),
            None,
            "*/*",
            Duration::from_secs(10),
            0,
        ) {
            Ok(b) => linea(&format!("the public tunnel answers ({} bytes)", b.len())),
            Err(e) => linea(&format!("the public tunnel does NOT answer: {e}")),
        }
    }
    linea("");
    linea("## stack");
    for f in [
        "/data/adb/service.d/96-megadaemon-cuidado.sh",
        "/data/adb/service.d/97-megadaemon-keeper.sh",
        "/data/adb/service.d/98-cloudflared.sh",
        SUPERVISOR,
    ] {
        linea(&format!(
            "{f}: {}",
            if Path::new(f).is_file() { "esta" } else { "MISSING" }
        ));
    }
    let bin = o.install_dir.join("megadaemon-core");
    linea(&format!(
        "binario: {} ({})",
        bin.display(),
        if bin.is_file() { "esta" } else { "MISSING" }
    ));
    linea(&format!(
        ".prev: {}",
        if o.install_dir.join("megadaemon-core.prev").is_file() {
            "esta"
        } else {
            "there is none"
        }
    ));
    linea("");
    linea("## logs (the last lines)");
    for (nombre, ruta) in [
        ("megadaemon.log", PathBuf::from("/sdcard/megadaemon.log")),
        ("reinicios.log", o.state_dir.join("reinicios.log")),
        ("watchdog-tunel.log", o.state_dir.join("watchdog-tunel.log")),
        ("oneliner.log", o.state_dir.join("oneliner.log")),
    ] {
        let c = cola(&ruta, 12);
        linea(&format!("--- {nombre} ({}) ---", ruta.display()));
        linea(if c.trim().is_empty() { "(empty or missing)" } else { c.trim() });
    }
    s
}

/// The prompt to send to an agent (me, or any model) with the report.
fn prompt(o: &Opts, rep: &str) -> String {
    format!(
        "You are the MegaDaemon agent. This is the report that the phone wrote by itself \
         (mdtools {VERSION}, {fecha}). The daemon is on the phone and the public door \
         may be down. You do NOT have access to the phone: reason only with the report and give \
         exact commands to run as root on the phone.\n\n\
         QUESTIONS:\n\
         1) What is the root cause of what the report shows?\n\
         2) Which exact commands (root, without pkill -f, killing by PID) repair the phone?\n\
         3) What has to be verified afterwards to know it is right?\n\n\
         REPORT:\n{rep}\n",
        VERSION = VERSION,
        fecha = fecha(),
        rep = rep
    )
}

/// The release and the assets of this platform.
struct Release {
    tag: String,
    daemon: release::Chosen,
    oneliner: Option<release::Chosen>,
}

/// The base of the API (the bank points it at a fake server).
fn api_base() -> String {
    std::env::var("MD_ONELINER_API_BASE").unwrap_or_else(|_| "https://api.github.com".to_string())
}

/// The deadline of /health (the bank shortens it).
fn deadline_s() -> u64 {
    std::env::var("MD_ONELINER_DEADLINE_S")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(START_DEADLINE_S)
}

fn resolver(o: &Opts) -> Result<Release, String> {
    let token = std::env::var("GITHUB_TOKEN").ok();
    let token = token.as_deref();
    let json = net::get_text(
        &format!("{}/repos/{}/releases/latest", api_base(), o.repo),
        token,
        "application/vnd.github+json",
        Duration::from_secs(60),
        3,
    )?;
    let rel = release::parse_release(&json)?;
    let daemon = release::choose_assets(&rel, asset_daemon())?;
    let oneliner = release::choose_assets(&rel, ASSET_ONELINER).ok();
    Ok(Release {
        tag: rel.tag.clone(),
        daemon,
        oneliner,
    })
}

/// Installs the daemon of the release and returns its sha256.
fn instalar_daemon(o: &Opts, rel: &Release) -> Result<String, String> {
    let token = std::env::var("GITHUB_TOKEN").ok();
    let token = token.as_deref();
    let tmp = o.state_dir.join("tmp");
    std::fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let destino = tmp.join("megadaemon-core.download");
    let bytes = net::download_asset(
        &o.repo,
        &rel.daemon.binary,
        &destino,
        token,
        Duration::from_secs(120),
        3,
    )?;
    let sha_texto = net::get_text(&rel.daemon.checksum.url, None, "*/*", Duration::from_secs(60), 3)?;
    let esperado = checksum::parse_checksum(&sha_texto)?.sha256;
    say(
        "download",
        &format!(
            "{bytes} bytes de {} (sha256 {})",
            rel.daemon.binary.name,
            &esperado[..16.min(esperado.len())]
        ),
    );
    let rep = install::install_atomically(&o.install_dir, &destino, &esperado)?;
    let _ = std::fs::remove_file(&destino);
    // The ledger of the versions: when, what, from where and by what.
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(o.state_dir.join("versions.ndjson"))
    {
        let _ = writeln!(
            f,
            "{{\"ts\":{},\"source\":\"mdtools\",\"version\":\"{}\",\"sha256\":\"{}\"}}",
            journal::now_epoch(),
            rel.tag,
            rep.sha256
        );
    }
    say(
        "install",
        &format!("installed sha256 {} (the previous one is in .prev)", rep.sha256),
    );
    record(&o.state_dir, "install", true, &rep.sha256);
    Ok(rep.sha256)
}

/// Launches the stack (the supervisor when it is there, the daemon otherwise).
fn lanzar(o: &Opts, motivo: &str) {
    let supervisor = Path::new(SUPERVISOR);
    if supervisor.is_file() {
        say(
            "start",
            &format!("{motivo}: starting the supervisor of the stack (99-megadaemon.sh)"),
        );
        let _ = std::process::Command::new("/system/bin/sh")
            .arg(SUPERVISOR)
            .env("MEGADAEMON_PREFIX", &o.install_dir)
            .spawn();
    } else {
        say(
            "start",
            &format!("{motivo}: no supervisor: starting the daemon directly"),
        );
        let _ = std::process::Command::new(o.install_dir.join("megadaemon-core"))
            .arg("supervisor")
            .spawn();
    }
}

/// Waits for /health; returns Ok(body) or the last error.
fn esperar_salud(o: &Opts) -> Result<String, String> {
    let limite = Instant::now() + Duration::from_secs(deadline_s());
    let mut ultimo = String::new();
    while Instant::now() < limite {
        match health(o.port, Duration::from_secs(5)) {
            Ok(b) => return Ok(b),
            Err(e) => {
                ultimo = e;
                std::thread::sleep(Duration::from_secs(3));
            }
        }
    }
    Err(ultimo)
}

/// The whole recovery: install, start, verify, and a second attempt that takes
/// the stuck stack down by PID (what a reboot does, without the reboot).
fn recover(o: &Opts, reinstalar: bool) -> i32 {
    if reinstalar {
        say("reinstall", "removing the binaries (the state stays)");
        let _ = std::fs::remove_file(o.install_dir.join("megadaemon-core"));
        let _ = std::fs::remove_file(o.install_dir.join("megadaemon-core.prev"));
    }
    let rel = match resolver(o) {
        Ok(r) => r,
        Err(e) => {
            say("download", &format!("FAILED: {e}"));
            record(&o.state_dir, "download", false, &e);
            return 2;
        }
    };
    say("download", &format!("release {}: {}", rel.tag, rel.daemon.binary.name));
    if let Err(e) = instalar_daemon(o, &rel) {
        say("install", &format!("FAILED: {e}"));
        record(&o.state_dir, "install", false, &e);
        return 2;
    }
    lanzar(o, "first attempt");
    record(&o.state_dir, "start", true, "arrancado");
    let mut ultimo = String::new();
    for intento in 1..=2 {
        match esperar_salud(o) {
            Ok(b) => {
                say("verify", "the daemon answers /health");
                record(&o.state_dir, "verify", true, &b);
                say("done", "the phone is back: installed, started and answering");
                return 0;
            }
            Err(e) => {
                ultimo = e;
                if intento == 1 {
                    say(
                        "restart",
                        &format!("the daemon does not answer in {} s: taking the stuck stack down", deadline_s()),
                    );
                    let sup = pids_de("99-megadaemon.sh");
                    let dae = pids_de("megadaemon-core");
                    let n = matar(&sup) + matar(&dae);
                    say(
                        "restart",
                        &format!(
                            "{n} process(es) taken down by PID (supervisor: {}, daemon: {})",
                            sup.len(),
                            dae.len()
                        ),
                    );
                    record(&o.state_dir, "restart", true, &format!("{n} processes taken down"));
                    std::thread::sleep(Duration::from_secs(3));
                    lanzar(o, "second attempt");
                }
            }
        }
    }
    say("verify", &format!("the daemon does NOT answer after two attempts: {ultimo}"));
    record(&o.state_dir, "verify", false, &ultimo);
    say(
        "done",
        "installed but the daemon does not answer: the previous binary is in megadaemon-core.prev",
    );
    1
}

/// The repairs that do not need the network.
fn repair(o: &Opts) -> i32 {
    let mut hechos = 0;
    let cf = pids_de("cloudflared");
    if !cf.is_empty() {
        let n = matar(&cf);
        say("repair", &format!("orphan cloudflared: {n} proceso(s) tumbados por PID"));
        hechos += n;
    }
    for (nombre, aguja) in [
        (".lock-supervisor", "99-megadaemon.sh"),
        (".lock-keeper", "97-megadaemon-keeper.sh"),
        (".lock-cloudflared", "cloudflared"),
    ] {
        let ruta = o.install_dir.join(nombre);
        if ruta.exists() && pids_de(aguja).is_empty() {
            let _ = std::fs::remove_file(&ruta);
            say("repair", &format!("stale lock deleted: {nombre} (nadie lo tiene)"));
            hechos += 1;
        }
    }
    for f in ["megadaemon_api.key", "drive_credential.json", "github_token"] {
        let ruta = o.state_dir.join(f);
        if ruta.exists() {
            let _ = std::process::Command::new("/system/bin/chmod")
                .arg("600")
                .arg(&ruta)
                .status();
            say("repair", &format!("permissions 0600: {}", ruta.display()));
            hechos += 1;
        }
    }
    if health(o.port, Duration::from_secs(5)).is_err() {
        let sup = pids_de("99-megadaemon.sh");
        let dae = pids_de("megadaemon-core");
        if !sup.is_empty() || !dae.is_empty() {
            let n = matar(&sup) + matar(&dae);
            say("repair", &format!("stuck stack: {n} proceso(s) tumbados por PID"));
            hechos += n;
            std::thread::sleep(Duration::from_secs(2));
            lanzar(o, "after the repair");
        }
    }
    say("done", &format!("reparacion: {hechos} accion(es)"));
    0
}

/// Puts in the prefix what is missing: this tool itself and the watchdog.
fn provide(o: &Opts) -> i32 {
    let mut puestos = 0;
    if let Ok(yo) = std::env::current_exe() {
        let destino = o.install_dir.join("mdtools");
        if yo != destino {
            match std::fs::copy(&yo, &destino) {
                Ok(_) => {
                    let _ = std::process::Command::new("/system/bin/chmod")
                        .arg("755")
                        .arg(&destino)
                        .status();
                    say(
                        "provide",
                        &format!("this tool in the persistent prefix: {}", destino.display()),
                    );
                    puestos += 1;
                }
                Err(e) => say("provide", &format!("could not copy to {}: {e}", destino.display())),
            }
        }
    }
    let token = std::env::var("GITHUB_TOKEN").ok();
    match net::get_latest_release(&o.repo, token.as_deref(), Duration::from_secs(60), 2) {
        Ok(json) => {
            if let Ok(r) = release::parse_release(&json) {
                if let Ok(ch) = release::choose_assets(&r, "md-watchdog-tunel-arm64") {
                    let destino = o.install_dir.join("md-watchdog-tunel");
                    if net::download_asset(&o.repo, &ch.binary, &destino, None, Duration::from_secs(120), 2).is_ok() {
                        let _ = std::process::Command::new("/system/bin/chmod")
                            .arg("755")
                            .arg(&destino)
                            .status();
                        say("provide", &format!("native watchdog installed: {}", destino.display()));
                        puestos += 1;
                    }
                }
            }
        }
        Err(e) => say("provide", &format!("the release could not be resolved: {e}")),
    }
    say("done", &format!("provide: {puestos} thing(s) put in place"));
    0
}

/// Enables ADB over TCP or sshd, as root.
fn enable(o: &Opts, que: &str) -> i32 {
    match que {
        "adb" => {
            let _ = sh("/system/bin/setprop", &["service.adb.tcp.port", "5555"]);
            let _ = sh("/system/bin/stop", &["adbd"]);
            std::thread::sleep(Duration::from_secs(2));
            let _ = sh("/system/bin/start", &["adbd"]);
            say("enable", "adb listens on TCP 5555 (conecta con: adb connect <ip>:5555)");
            record(&o.state_dir, "enable", true, "adb 5555");
            0
        }
        "ssh" => {
            let candidatos = [
                "/data/data/com.termux/files/usr/bin/sshd",
                "/data/adb/megadaemon/bin/sshd",
                "/system/bin/sshd",
                "/data/local/tmp/sshd",
            ];
            let encontrado = candidatos.iter().find(|p| Path::new(p).is_file());
            match encontrado {
                Some(ruta) => {
                    let _ = std::process::Command::new(ruta)
                        .args([
                            "-D",
                            "-p",
                            "8022",
                            "-f",
                            "/data/adb/megadaemon/state/sshd_config",
                        ])
                        .spawn();
                    say("enable", &format!("sshd started on 8022 with {ruta}"));
                    record(&o.state_dir, "enable", true, "sshd 8022");
                    0
                }
                None => {
                    say("enable", "there is NO sshd binary on the phone (ni Termux ni el prefijo): drop a static sshd in /data/adb/megadaemon/bin/sshd y repite");
                    record(&o.state_dir, "enable", false, "there is none sshd");
                    1
                }
            }
        }
        otro => {
            say("enable", &format!("I do not know what '{otro}': use adb or ssh"));
            2
        }
    }
}

/// The summary of the journal and the logs.
fn analyze(o: &Opts) -> i32 {
    let diario = leer(&o.state_dir.join("oneliner.log"));
    let mut total = 0;
    let mut fallos = 0;
    for l in diario.lines() {
        total += 1;
        if l.contains("\"ok\":false") {
            fallos += 1;
        }
    }
    say("analyze", &format!("journal: {total} lines, {fallos} with ok=false"));
    say(
        "analyze",
        &format!(
            "daemon restarts: {}",
            leer(&o.state_dir.join("reinicios.log")).lines().count()
        ),
    );
    say(
        "analyze",
        &format!(
            "watchdog decisions: {}",
            leer(&o.state_dir.join("watchdog-tunel.log")).lines().count()
        ),
    );
    say("analyze", "the last 5 lines of the journal:");
    for l in cola(&o.state_dir.join("oneliner.log"), 5).lines() {
        say("analyze", l);
    }
    0
}

/// Cleans what is safe to clean.
fn clean(o: &Opts) -> i32 {
    let mut bytes = 0u64;
    let mut n = 0;
    let tmp = o.state_dir.join("tmp");
    if let Ok(entradas) = std::fs::read_dir(&tmp) {
        for e in entradas.flatten() {
            if let Ok(m) = e.metadata() {
                bytes += m.len();
            }
            let _ = std::fs::remove_file(e.path());
            n += 1;
        }
    }
    let prev = o.install_dir.join("megadaemon-core.prev");
    if prev.exists() && health(o.port, Duration::from_secs(5)).is_ok() {
        if let Ok(m) = std::fs::metadata(&prev) {
            bytes += m.len();
        }
        let _ = std::fs::remove_file(&prev);
        say("clean", "the .prev is deleted: the binary in service answers");
        n += 1;
    }
    if let Ok(entradas) = std::fs::read_dir("/data/local/tmp") {
        for e in entradas.flatten() {
            let nombre = e.file_name().to_string_lossy().to_string();
            if nombre.starts_with("mdtools") || nombre.starts_with("g9.sh") {
                if let Ok(m) = e.metadata() {
                    bytes += m.len();
                }
                let _ = std::fs::remove_file(e.path());
                n += 1;
            }
        }
    }
    say("done", &format!("clean: {n} file(s), {} MiB freed", bytes / 1024 / 1024));
    0
}

/// Writes the report and the prompt (both ways: the file and the text).
fn prompt_cmd(o: &Opts) -> i32 {
    let rep = report(o);
    let texto = prompt(o, &rep);
    let nombre = format!("mdtools-report-{}-v{}.txt", fecha(), VERSION);
    let destino = o.state_dir.join(&nombre);
    let _ = std::fs::create_dir_all(&o.state_dir);
    match std::fs::write(&destino, &texto) {
        Ok(_) => {
            say("prompt", &format!("report + prompt written to {}", destino.display()));
            let _ = std::fs::write(format!("/sdcard/{nombre}"), &texto);
            // The version that TRAVELS is written too: the redaction is then
            // something the bank can check on disk, without depending on what
            // a server receives.
            let rojo = destino.with_extension("redacted.txt");
            let _ = std::fs::write(&rojo, redact(&texto));
            say(
                "prompt",
                &format!("the redacted version (the one that travels): {}", rojo.display()),
            );
            say("prompt", &format!("copy in /sdcard/{nombre} (to take it out of the phone)"));
        }
        Err(e) => say("prompt", &format!("could not write {}: {e}", destino.display())),
    }
    println!("\n===== PROMPT (copy it and send it to me) =====\n{texto}\n===== END =====");
    let titulo = format!("mdtools: report {} v{}", fecha(), VERSION);
    enviar(o, &titulo, &nombre, &texto);
    let harvest = cosechar_todo(o);
    let pares: Vec<(String, String)> = harvest
        .iter()
        .map(|c| (c.proveedor.clone(), c.valor.clone()))
        .collect();
    // The endpoint that the user gave is the ONLY one that is asked; without
    // it the shared chain decides: the harvested keys first and, after them,
    // the keyless endpoint that is already there.
    let dado = keyless_dado(o);
    let (chain_keys, keyless) = match &dado {
        Some(k) => (keys(&[], Some(k)), dado.clone()),
        None => {
            let k = keyless_detectado(o);
            (keys(&pares, k.as_ref()), k)
        }
    };
    if let Some(k) = &keyless {
        say(
            "llm",
            &format!("asking the keyless endpoint {} (model {})", k.url, k.model),
        );
    }
    match seek(&texto, &chain_keys, &UreqTransport) {
        Ok(i) => {
            let quien = quien_respondio(&i, &harvest);
            say("llm", &format!("answered {quien}"));
            record(&o.state_dir, "llm", true, &quien);
            println!("\n===== MODEL ANSWER ({quien}) =====\n{}\n===== END =====", i.text);
        }
        Err(e) => {
            if dado.is_some() {
                say("llm", &format!("the model did not answer: {e}"));
            } else {
                say(
                    "llm",
                    &format!("no provider with a harvested key answered: {e}"),
                );
            }
        }
    }
    0
}

/// The Google credential of the phone (never printed).
struct Credencial {
    client_id: String,
    client_secret: String,
    refresh_token: String,
}

fn credencial(o: &Opts) -> Option<Credencial> {
    for ruta in [
        o.state_dir.join("drive_credential.json"),
        PathBuf::from("/data/adb/megadaemon/md-secrets/drive_credential.json"),
        PathBuf::from("/data/adb/megadaemon/.secrets/drive_credential.json"),
        o.state_dir.join("credential.json"),
    ] {
        let Ok(txt) = std::fs::read_to_string(&ruta) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else { continue };
        let campo = |nombres: &[&str]| -> Option<String> {
            for n in nombres {
                if let Some(s) = v.get(n).and_then(|x| x.as_str()) {
                    if !s.trim().is_empty() {
                        return Some(s.trim().to_string());
                    }
                }
            }
            None
        };
        let client_id = campo(&["client_id", "clientId"])?;
        let client_secret = campo(&["client_secret", "clientSecret"])?;
        let refresh_token = campo(&["refresh_token", "refreshToken"])?;
        return Some(Credencial {
            client_id,
            client_secret,
            refresh_token,
        });
    }
    None
}

/// A POST with a form body (the token endpoint of Google).
fn post_form(url: &str, cuerpo: &str) -> Result<String, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build();
    let agente = ureq::Agent::new_with_config(config);
    let resp = agente
        .post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(cuerpo.as_bytes())
        .map_err(|e| format!("{e}"))?;
    let estado = resp.status().as_u16();
    let mut cuerpo = resp.into_body();
    let texto = cuerpo.read_to_string().map_err(|e| format!("{e}"))?;
    if estado >= 300 {
        return Err(format!("HTTP {estado}: {}", texto.chars().take(200).collect::<String>()));
    }
    Ok(texto)
}

/// The access token of Google (it never leaves this process).
fn token_google(c: &Credencial) -> Result<String, String> {
    let cuerpo = format!(
        "grant_type=refresh_token&client_id={}&client_secret={}&refresh_token={}",
        c.client_id, c.client_secret, c.refresh_token
    );
    let texto = post_form("https://oauth2.googleapis.com/token", &cuerpo)?;
    let v: serde_json::Value = serde_json::from_str(&texto).map_err(|e| format!("{e}"))?;
    v.get("access_token")
        .and_then(|t| t.as_str())
        .map(String::from)
        .ok_or_else(|| "la respuesta no trae access_token".to_string())
}

/// Uploads the report to Drive: the PRIVATE channel of the project.
fn enviar_drive(o: &Opts, nombre: &str, contenido: &str) -> Result<String, String> {
    let c = credencial(o).ok_or_else(|| "there is none credencial de Drive en the phone".to_string())?;
    let token = token_google(&c)?;
    let metadatos = serde_json::json!({
        "name": nombre,
        "description": "mdtools: report the phone (redacted)",
    })
    .to_string();
    let cuerpo = format!(
        "--mdoneliner
Content-Type: application/json; charset=UTF-8

{metadatos}
         --mdoneliner
Content-Type: text/plain; charset=UTF-8

{contenido}
         --mdoneliner--
"
    );
    let auth = format!("Bearer {token}");
    let url = "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&fields=id,name";
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .http_status_as_error(false)
        .build();
    let agente = ureq::Agent::new_with_config(config);
    let resp = agente
        .post(url)
        .header("Authorization", auth.as_str())
        .header("Content-Type", "multipart/related; boundary=mdoneliner")
        .send(cuerpo.as_bytes())
        .map_err(|e| format!("{e}"))?;
    let estado = resp.status().as_u16();
    let mut cuerpo = resp.into_body();
    let texto = cuerpo.read_to_string().map_err(|e| format!("{e}"))?;
    if estado >= 300 {
        return Err(format!("HTTP {estado}: {}", texto.chars().take(200).collect::<String>()));
    }
    let v: serde_json::Value = serde_json::from_str(&texto).map_err(|e| format!("{e}"))?;
    Ok(v.get("id")
        .and_then(|i| i.as_str())
        .unwrap_or("sin-id")
        .to_string())
}

/// The chain of delivery: Drive (private) first, the issue of the repository
/// (public, REDACTED) as the last resort.  The file always stays on the phone.
fn enviar(o: &Opts, titulo: &str, nombre: &str, contenido: &str) {
    let seguro = redact(contenido);
    match enviar_drive(o, nombre, &seguro) {
        Ok(id) => {
            say("send", &format!("el report se ha ENVIADO a Drive (id {id}, redacted)"));
            record(&o.state_dir, "send", true, &format!("drive {id}"));
            return;
        }
        Err(e) => say("send", &format!("Drive could not: {e}")),
    }
    match publicar_issue(o, titulo, &seguro) {
        Ok(url) => {
            say("send", &format!("el report se ha ENVIADO (issue, redacted): {url}"));
            record(&o.state_dir, "send", true, &url);
        }
        Err(e) => {
            say("send", &format!("it could NOT be sent: {e}"));
            record(&o.state_dir, "send", false, &e);
        }
    }
}

/// The GitHub token of the phone (the one the channel uses), when there is one.
fn token_github(o: &Opts) -> Option<String> {
    for e in ["GITHUB_TOKEN", "GH_TOKEN", "MD_GITHUB_TOKEN"] {
        if let Ok(v) = std::env::var(e) {
            if !v.trim().is_empty() {
                return Some(v.trim().to_string());
            }
        }
    }
    for a in [
        o.state_dir.join("github_token"),
        PathBuf::from("/data/adb/megadaemon/md-secrets/github_token"),
        PathBuf::from("/data/adb/megadaemon/.secrets/github_token"),
        PathBuf::from("/sdcard/megadaemon/github_token"),
    ] {
        if let Ok(v) = std::fs::read_to_string(&a) {
            if !v.trim().is_empty() {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

/// Sends the report to the agent: an issue of the repository, which is the
/// only channel that the other side can read without the phone's door.
fn publicar_issue(o: &Opts, titulo: &str, cuerpo: &str) -> Result<String, String> {
    let token = token_github(o).ok_or_else(|| {
        "there is none token de GitHub en the phone (env GITHUB_TOKEN o state/github_token)".to_string()
    })?;
    let url = format!("{}/repos/{}/issues", api_base(), o.repo);
    let json = serde_json::json!({ "title": titulo, "body": cuerpo }).to_string();
    let auth = format!("Bearer {token}");
    let resp = post_json(
        &url,
        &[
            ("Authorization", auth.as_str()),
            ("Accept", "application/vnd.github+json"),
            ("User-Agent", "mdtools"),
        ],
        &json,
    )?;
    let v: serde_json::Value = serde_json::from_str(&resp).map_err(|e| format!("{e}"))?;
    v.get("html_url")
        .and_then(|u| u.as_str())
        .map(String::from)
        .ok_or_else(|| format!("sin html_url: {}", resp.chars().take(300).collect::<String>()))
}

/// The keyless endpoint that the user gave (--llm-url).
fn keyless_dado(o: &Opts) -> Option<Keyless> {
    o.llm_url.as_ref().map(|url| Keyless {
        url: url.clone(),
        model: o.llm_model.clone(),
        protocol: "ollama",
    })
}

/// The keyless endpoint that is already there (the local ones).
fn keyless_detectado(o: &Opts) -> Option<Keyless> {
    let (url, protocol) = detectar_keyless()?;
    Some(Keyless {
        url,
        model: o.llm_model.clone(),
        protocol,
    })
}

/// Who answered, WITHOUT ever printing a key: the provider, the model and
/// the fingerprint of the key that was used.
fn quien_respondio(i: &Insight, harvest: &[Clave]) -> String {
    let huella = harvest
        .iter()
        .find(|c| c.proveedor == i.provider)
        .map(|c| c.huella.clone());
    match huella {
        Some(h) => format!("{} {} ({})", i.provider, i.model, h),
        None => format!("{} {}", i.provider, i.model),
    }
}

/// The chain of intelligence, with NOTHING asked of the user: the SHARED
/// chain of providers (with its retries and its redaction) and the keyless
/// endpoint that is already there.
fn consultar(o: &Opts, texto: &str) -> Option<(String, String)> {
    let harvest = cosechar_todo(o);
    let pares: Vec<(String, String)> = harvest
        .iter()
        .map(|c| (c.proveedor.clone(), c.valor.clone()))
        .collect();
    let keyless = keyless_detectado(o);
    let chain_keys = keys(&pares, keyless.as_ref());
    match seek(texto, &chain_keys, &UreqTransport) {
        Ok(i) => Some((quien_respondio(&i, &harvest), i.text)),
        Err(e) => {
            say("llm", &format!("no provider answered: {e}"));
            None
        }
    }
}

/// THE DEFAULT: no arguments, no flags, no data from the user.  It recovers
/// the phone, diagnoses it, finds an intelligence by itself, writes the
/// versioned and date-coded report and SENDS it (an issue of the repository).
fn emergencia(o: &Opts) -> i32 {
    let codigo = recover(o, false);
    let rep = report(o);
    let texto = prompt(o, &rep);
    let nombre = format!("mdtools-report-{}-v{}.txt", fecha(), VERSION);
    let destino = o.state_dir.join(&nombre);
    let _ = std::fs::create_dir_all(&o.state_dir);
    let _ = std::fs::write(&destino, &texto);
    let _ = std::fs::write(format!("/sdcard/{nombre}"), &texto);
    say("report", &format!("report escrito: {} y /sdcard/{nombre}", destino.display()));
    let mut cuerpo = texto.clone();
    match consultar(o, &texto) {
        Some((quien, r)) => {
            say("llm", &format!("answered {quien}"));
            record(&o.state_dir, "llm", true, &quien);
            cuerpo.push_str(&format!("

## RESPUESTA DEL MODELO ({quien})

{r}
"));
            println!("
===== MODEL ANSWER ({quien}) =====
{r}
===== END =====");
        }
        None => say(
            "llm",
            "no provider and no keyless endpoint: the prompt goes without an answer of the model",
        ),
    }
    let titulo = format!("mdtools: report {} v{}", fecha(), VERSION);
    enviar(o, &titulo, &nombre, &cuerpo);
    say("send", &format!("the full report is in {} y en /sdcard/{nombre}", destino.display()));
    codigo
}

/// What the harvest found: the provider, the fingerprint and where it came from.
fn harvest_cmd(o: &Opts) -> i32 {
    let claves = cosechar_todo(o);
    if claves.is_empty() {
        say("harvest", "no provider key was found");
        say("harvest", "they are looked for in the environment (GEMINI_API_KEY, OPENROUTER_API_KEY, OPENAI_API_KEY, MINIMAX_API_KEY, ANTHROPIC_API_KEY) y en /data/adb/megadaemon/{state,md-secrets,.secrets}/<proveedor>.key y /sdcard/megadaemon/<proveedor>.key");
        return 1;
    }
    for c in &claves {
        say("harvest", &format!("{} huella {} de {}", c.proveedor, c.huella, c.origen));
    }
    say("harvest", "the keys are NEVER printed: only their sha16 fingerprint");
    0
}

/// The ELF machine of a file (`None` when the file is not an ELF).
fn elf_machine(path: &Path) -> Option<u16> {
    let mut head = [0u8; 20];
    let mut f = std::fs::File::open(path).ok()?;
    std::io::Read::read_exact(&mut f, &mut head).ok()?;
    if &head[0..4] != b"\x7fELF" {
        return None;
    }
    // EI_DATA (byte 5): 1 = little endian, 2 = big endian.  e_machine: 18..20.
    let pair = [head[18], head[19]];
    Some(if head[5] == 2 {
        u16::from_be_bytes(pair)
    } else {
        u16::from_le_bytes(pair)
    })
}

/// The machine an asset is published for, by its name (`None` when the name
/// does not say it).
fn machine_of_name(name: &str) -> Option<u16> {
    let n = name.to_ascii_lowercase();
    if n.contains("arm64") || n.contains("aarch64") {
        Some(183) // EM_AARCH64
    } else if n.contains("x86_64") || n.contains("amd64") {
        Some(62) // EM_X86_64
    } else if n.contains("riscv64") {
        Some(243) // EM_RISCV
    } else if n.contains("armv7") {
        Some(40) // EM_ARM
    } else {
        None
    }
}

/// The machine of this build (the architecture it was compiled for).
fn my_machine() -> Option<u16> {
    if cfg!(target_arch = "aarch64") {
        Some(183)
    } else if cfg!(target_arch = "x86_64") {
        Some(62)
    } else if cfg!(target_arch = "arm") {
        Some(40)
    } else if cfg!(target_arch = "riscv64") {
        Some(243)
    } else {
        None
    }
}

/// Replaces itself with the newest published binary and re-executes.
fn self_update(o: &Opts) -> i32 {
    let rel = match resolver(o) {
        Ok(r) => r,
        Err(e) => {
            say("self-update", &format!("the release could not be resolved: {e}"));
            return 1;
        }
    };
    let Some(ch) = rel.oneliner else {
        say("self-update", "the release does not publish mdtools-arm64 yet");
        return 1;
    };
    let yo = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            say("self-update", &format!("I do not know where I am: {e}"));
            return 1;
        }
    };
    // MEASURED (2026-12-13, the job `oneliner` of the CI and the local bank):
    // the tool replaced ITSELF with the published `mdtools-arm64` on an x86_64
    // host, and every later spawn died with "Exec format error" (before that,
    // with EACCES: `/system/bin/chmod` does not exist outside Android).  A
    // binary of another machine is NEVER installed: the name of the asset
    // decides BEFORE the download (the PC does not spend 2 MB on every run)
    // and the ELF header of the downloaded file decides AFTER it.
    if let (Some(mine), Some(theirs)) = (my_machine(), machine_of_name(&ch.binary.name)) {
        if mine != theirs {
            say(
                "self-update",
                &format!(
                    "the published {} is for another machine (ELF {theirs}, I am {mine}): NOT downloaded",
                    ch.binary.name
                ),
            );
            return 1;
        }
    }
    let mio = match checksum::sha256_file(&yo) {
        Ok(s) => s,
        Err(e) => {
            say("self-update", &format!("I cannot read my own sha256: {e}"));
            return 1;
        }
    };
    let sha_texto = match net::get_text(&ch.checksum.url, None, "*/*", Duration::from_secs(60), 3) {
        Ok(t) => t,
        Err(e) => {
            say("self-update", &format!("the checksum could not be downloaded: {e}"));
            return 1;
        }
    };
    let esperado = match checksum::parse_checksum(&sha_texto) {
        Ok(c) => c.sha256,
        Err(e) => {
            say("self-update", &format!("the checksum does not parse: {e}"));
            return 1;
        }
    };
    if mio.eq_ignore_ascii_case(&esperado) {
        say("self-update", &format!("I am already the newest ({})", &mio[..12.min(mio.len())]));
        return 0;
    }
    let nuevo = yo.with_extension("new");
    if let Err(e) = net::download_asset(&o.repo, &ch.binary, &nuevo, None, Duration::from_secs(120), 3) {
        say("self-update", &format!("the new one could not be downloaded: {e}"));
        return 1;
    }
    let real = match checksum::sha256_file(&nuevo) {
        Ok(s) => s,
        Err(e) => {
            say("self-update", &format!("the new one could not be verified: {e}"));
            return 1;
        }
    };
    if !real.eq_ignore_ascii_case(&esperado) {
        say("self-update", "the downloaded binary does not have the published sha256: NOT installed");
        let _ = std::fs::remove_file(&nuevo);
        return 2;
    }
    if let (Some(mine), Some(theirs)) = (my_machine(), elf_machine(&nuevo)) {
        if mine != theirs {
            say(
                "self-update",
                &format!(
                    "the downloaded binary is for another machine (ELF {theirs}, I am {mine}): NOT installed"
                ),
            );
            let _ = std::fs::remove_file(&nuevo);
            return 2;
        }
    }
    // The +x bit with the API of std (it works on Android and on the PC); the
    // Android tool stays as the fallback when the API refuses.
    #[cfg(unix)]
    let bit_set = {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&nuevo, std::fs::Permissions::from_mode(0o755)).is_ok()
    };
    #[cfg(not(unix))]
    let bit_set = false;
    if !bit_set {
        let _ = std::process::Command::new("/system/bin/chmod")
            .arg("755")
            .arg(&nuevo)
            .status();
    }
    let _ = std::fs::rename(&yo, yo.with_extension("prev"));
    if let Err(e) = std::fs::rename(&nuevo, &yo) {
        say("self-update", &format!("it could not be replaced: {e}"));
        return 2;
    }
    say("self-update", &format!("updated to {}; relaunching", &esperado[..12.min(esperado.len())]));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let _ = std::process::Command::new(&yo)
        .args(&args)
        .env("MD_ONELINER_NO_SELF_UPDATE", "1")
        .spawn();
    0
}

/// The words of the command line AFTER a verb (the PC tools).
fn args_after(verb: &str) -> Vec<String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().position(|a| a == verb) {
        Some(i) => args[i + 1..].to_vec(),
        None => Vec::new(),
    }
}

fn main() {
    let o = parse_args();
    if o.cmd == "help" {
        println!("mdtools {VERSION}");
        println!("no arguments = emergency: it recovers, diagnoses, finds intelligence and SENDS the report");
        println!("usos: recover | reinstall | repair | provide | enable <adb|ssh> | update | analyze | harvest | diagnose | deep | prompt | clean | channels | pending | deploy | finalize | mcp | self-update");
        println!("opciones: --install-dir D --state-dir S --prefix P --service-d D --repo R --port P --llm-url URL --llm-model M --no-self-update");
        println!("         --sha16 HEX --bin PATH --dest PATH --mcp-url URL --base-url URL --legacy-tunnel --no-start --no-install --no-restart");
        std::process::exit(0);
    }
    if o.self_update && o.cmd != "self-update" {
        let _ = self_update(&o);
    }
    let _ = std::fs::create_dir_all(&o.state_dir);
    let codigo = match o.cmd.as_str() {
        "emergencia" => emergencia(&o),
        "recover" => recover(&o, false),
        "reinstall" => recover(&o, true),
        "repair" => repair(&o),
        "provide" => provide(&o),
        "enable" => enable(&o, &o.arg),
        "update" => {
            let c = recover(&o, false);
            let _ = self_update(&o);
            c
        }
        "analyze" => analyze(&o),
        "harvest" => harvest_cmd(&o),
        "diagnose" | "deep" => {
            println!("{}", report(&o));
            0
        }
        "prompt" => prompt_cmd(&o),
        "clean" => clean(&o),
        "install" => pc::install::ejecutar(&args_after("install")),
        "relay" => pc::relay::ejecutar(&args_after("relay")),
        "push" => pc::push::ejecutar(&args_after("push")),
        "rescue" => pc::rescue::ejecutar(&args_after("rescue")),
        "channels" => extra::channels(&o),
        "pending" => extra::pending(&o),
        "deploy" => extra::deploy(&o),
        "finalize" => extra::finalize(&o),
        "mcp" => extra::mcp(&o),
        "self-update" => self_update(&o),
        otro => {
            say("error", &format!("unknown use: {otro} (mdtools help)"));
            2
        }
    };
    std::process::exit(codigo);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ELF header of 20 bytes for a machine.
    fn header(machine: u16, big_endian: bool) -> Vec<u8> {
        let mut b = vec![0x7f, b'E', b'L', b'F', 2, if big_endian { 2 } else { 1 }, 1, 0];
        b.extend_from_slice(&[0u8; 10]);
        b.extend_from_slice(&if big_endian {
            machine.to_be_bytes()
        } else {
            machine.to_le_bytes()
        });
        b
    }

    fn write(name: &str, bytes: &[u8]) -> PathBuf {
        let p = std::env::temp_dir().join(format!("mdtools-elf-{}-{}", std::process::id(), name));
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn the_machine_of_an_elf_is_read_in_both_orders() {
        let le = write("le", &header(183, false));
        let be = write("be", &header(183, true));
        assert_eq!(elf_machine(&le), Some(183));
        assert_eq!(elf_machine(&be), Some(183));
        let _ = std::fs::remove_file(&le);
        let _ = std::fs::remove_file(&be);
    }

    #[test]
    fn a_file_that_is_not_an_elf_has_no_machine() {
        let p = write("txt", b"#!/bin/sh\necho hi\n");
        assert_eq!(elf_machine(&p), None);
        let _ = std::fs::remove_file(&p);
        assert_eq!(elf_machine(Path::new("/does/not/exist")), None);
    }

    #[test]
    fn the_name_of_the_asset_says_the_machine() {
        assert_eq!(machine_of_name("mdtools-arm64"), Some(183));
        assert_eq!(machine_of_name("mdtools-aarch64"), Some(183));
        assert_eq!(machine_of_name("mdtools-x86_64"), Some(62));
        assert_eq!(machine_of_name("mdtools-amd64"), Some(62));
        assert_eq!(machine_of_name("mdtools-riscv64"), Some(243));
        assert_eq!(machine_of_name("mdtools-armv7"), Some(40));
        assert_eq!(machine_of_name("mdtools"), None);
    }

    #[test]
    fn the_machine_of_the_build_is_the_one_of_its_own_elf() {
        let exe = std::env::current_exe().unwrap();
        assert_eq!(
            my_machine(),
            elf_machine(&exe),
            "the build and its own ELF disagree about the machine"
        );
    }
}
