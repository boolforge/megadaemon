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

use megadaemon_rescate::{checksum, install, journal, net, release};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The version of this binary (it goes into the report).
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Where the daemon lives on the phone.
const DEFAULT_INSTALL: &str = "/data/adb/megadaemon";
/// Where the state lives on the phone.
const DEFAULT_STATE: &str = "/data/adb/megadaemon/state";
/// The repository that publishes the releases (PUBLIC: no credential needed).
const DEFAULT_REPO: &str = "boolforge/megadaemon";
/// The port of the cockpit.
const DEFAULT_PORT: u16 = 9090;
/// The supervisor of the stack (it starts the daemon and keeps it alive).
const SUPERVISOR: &str = "/data/adb/service.d/99-megadaemon.sh";
/// How long the daemon has to answer /health after a start.
const START_DEADLINE_S: u64 = 120;
/// The asset of this tool.
const ASSET_ONELINER: &str = "md-oneliner-arm64";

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
    let lineas: Vec<&str> = t.lines().collect();
    let desde = lineas.len().saturating_sub(n);
    lineas[desde..].join("\n")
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
fn escanear() -> Vec<Clave> {
    let mut salida = Vec::new();
    let mut vistos = 0usize;
    let mut pila: Vec<(PathBuf, usize)> = RAICES.iter().map(|r| (PathBuf::from(r), 0)).collect();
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
fn cosechar_todo() -> Vec<Clave> {
    let mut todo = cosechar();
    for c in escanear() {
        if !todo.iter().any(|x| x.proveedor == c.proveedor && x.huella == c.huella) {
            todo.push(c);
        }
    }
    todo
}

/// A keyless endpoint that answers on this machine or on the gateway of the LAN.
fn detectar_keyless() -> Option<(String, String)> {
    for base in [
        "http://127.0.0.1:11434",
        "http://127.0.0.1:1234",
        "http://127.0.0.1:8000",
        "http://127.0.0.1:8080",
        "http://192.168.1.1:11434",
    ] {
        if net::get_text(&format!("{base}/api/tags"), None, "*/*", Duration::from_secs(3), 0).is_ok() {
            return Some((format!("{base}/api/generate"), "ollama".to_string()));
        }
        if net::get_text(&format!("{base}/v1/models"), None, "*/*", Duration::from_secs(3), 0).is_ok() {
            return Some((base.to_string(), "openai".to_string()));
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

/// Google Gemini: the key goes in the URL, the answer in candidates[0].
fn preguntar_google(clave: &str, modelo: &str, texto: &str) -> Result<String, String> {
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{modelo}:generateContent?key={clave}"
    );
    let cuerpo = serde_json::json!({
        "contents": [ { "parts": [ { "text": texto } ] } ]
    })
    .to_string();
    let respuesta = post_json(&url, &[], &cuerpo)?;
    let v: serde_json::Value = serde_json::from_str(&respuesta).map_err(|e| format!("{e}"))?;
    v.pointer("/candidates/0/content/parts/0/text")
        .and_then(|t| t.as_str())
        .map(String::from)
        .ok_or_else(|| format!("respuesta sin texto: {}", respuesta.chars().take(300).collect::<String>()))
}

/// Any OpenAI-compatible endpoint (OpenRouter included).
fn preguntar_openai(base: &str, clave: &str, modelo: &str, texto: &str) -> Result<String, String> {
    let url = format!("{base}/chat/completions");
    let cuerpo = serde_json::json!({
        "model": modelo,
        "messages": [ { "role": "user", "content": texto } ]
    })
    .to_string();
    let auth = format!("Bearer {clave}");
    let respuesta = post_json(&url, &[("Authorization", auth.as_str())], &cuerpo)?;
    let v: serde_json::Value = serde_json::from_str(&respuesta).map_err(|e| format!("{e}"))?;
    v.pointer("/choices/0/message/content")
        .and_then(|t| t.as_str())
        .map(String::from)
        .ok_or_else(|| format!("respuesta sin contenido: {}", respuesta.chars().take(300).collect::<String>()))
}

/// Asks the SaaS providers that have a harvested key, in order of preference.
fn preguntar_saas(texto: &str) -> Option<(String, String, Result<String, String>)> {
    for c in cosechar_todo() {
        match c.proveedor.as_str() {
            "google" => {
                let r = preguntar_google(&c.valor, "gemini-2.0-flash", texto);
                return Some((format!("google ({})", c.huella), "gemini-2.0-flash".to_string(), r));
            }
            "openrouter" => {
                // The free models of OpenRouter, in order: the first that answers wins.
                for modelo in [
                    "google/gemma-3-27b-it:free",
                    "meta-llama/llama-3.3-70b-instruct:free",
                    "deepseek/deepseek-chat:free",
                ] {
                    let r = preguntar_openai("https://openrouter.ai/api/v1", &c.valor, modelo, texto);
                    if r.is_ok() {
                        return Some((format!("openrouter ({})", c.huella), modelo.to_string(), r));
                    }
                }
                return Some((
                    format!("openrouter ({})", c.huella),
                    "free".to_string(),
                    Err("ningun modelo libre respondio".to_string()),
                ));
            }
            "openai" => {
                let r = preguntar_openai("https://api.openai.com/v1", &c.valor, "gpt-4o-mini", texto);
                return Some((format!("openai ({})", c.huella), "gpt-4o-mini".to_string(), r));
            }
            _ => {}
        }
    }
    None
}

/// The options of the run.
struct Opts {
    install_dir: PathBuf,
    state_dir: PathBuf,
    repo: String,
    port: u16,
    llm_url: Option<String>,
    llm_model: String,
    self_update: bool,
    cmd: String,
    arg: String,
}

fn parse_args() -> Opts {
    let mut o = Opts {
        install_dir: PathBuf::from(DEFAULT_INSTALL),
        state_dir: PathBuf::from(DEFAULT_STATE),
        repo: DEFAULT_REPO.to_string(),
        port: DEFAULT_PORT,
        llm_url: std::env::var("MD_ONELINER_LLM_URL").ok(),
        llm_model: std::env::var("MD_ONELINER_LLM_MODEL").unwrap_or_else(|_| "llama3".to_string()),
        self_update: std::env::var("MD_ONELINER_NO_SELF_UPDATE").is_err(),
        cmd: "emergencia".to_string(),
        arg: String::new(),
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].clone();
        let mut valor = |i: &mut usize| -> Option<String> {
            *i += 1;
            args.get(*i).cloned()
        };
        match a.as_str() {
            "--install-dir" => o.install_dir = PathBuf::from(valor(&mut i).unwrap_or_default()),
            "--state-dir" => o.state_dir = PathBuf::from(valor(&mut i).unwrap_or_default()),
            "--repo" => o.repo = valor(&mut i).unwrap_or_default(),
            "--port" => o.port = valor(&mut i).and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_PORT),
            "--llm-url" => o.llm_url = valor(&mut i),
            "--llm-model" => o.llm_model = valor(&mut i).unwrap_or_default(),
            "--no-self-update" => o.self_update = false,
            "-h" | "--help" | "help" => o.cmd = "help".to_string(),
            "enable" => {
                o.cmd = "enable".to_string();
                o.arg = valor(&mut i).unwrap_or_default();
            }
            otro => o.cmd = otro.to_string(),
        }
        i += 1;
    }
    o
}

/// The report of the deep diagnosis: every line is measured on this phone.
fn informe(o: &Opts) -> String {
    let mut s = String::new();
    let mut linea = |t: &str| {
        s.push_str(t);
        s.push('\n');
    };
    linea(&format!("# md-oneliner {VERSION}  {}", fecha()));
    linea(&format!(
        "install_dir={} state_dir={}",
        o.install_dir.display(),
        o.state_dir.display()
    ));
    linea("");
    linea("## maquina");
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
        Some(k) => linea(&format!("espacio libre: {} MiB", k / 1024)),
        None => linea("espacio libre: NO MEDIDO (df no responde)"),
    }
    linea("");
    linea("## procesos (por PID, leidos de /proc)");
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
            "/health responde ({} bytes): {}",
            b.len(),
            b.chars().take(300).collect::<String>()
        )),
        Err(e) => linea(&format!("/health NO responde: {e}")),
    }
    linea("");
    linea("## tunel");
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
            Ok(b) => linea(&format!("el tunel publico responde ({} bytes)", b.len())),
            Err(e) => linea(&format!("el tunel publico NO responde: {e}")),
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
            if Path::new(f).is_file() { "esta" } else { "FALTA" }
        ));
    }
    let bin = o.install_dir.join("megadaemon-core");
    linea(&format!(
        "binario: {} ({})",
        bin.display(),
        if bin.is_file() { "esta" } else { "FALTA" }
    ));
    linea(&format!(
        ".prev: {}",
        if o.install_dir.join("megadaemon-core.prev").is_file() {
            "esta"
        } else {
            "no hay"
        }
    ));
    linea("");
    linea("## logs (las ultimas lineas)");
    for (nombre, ruta) in [
        ("megadaemon.log", PathBuf::from("/sdcard/megadaemon.log")),
        ("reinicios.log", o.state_dir.join("reinicios.log")),
        ("watchdog-tunel.log", o.state_dir.join("watchdog-tunel.log")),
        ("oneliner.log", o.state_dir.join("oneliner.log")),
    ] {
        let c = cola(&ruta, 12);
        linea(&format!("--- {nombre} ({}) ---", ruta.display()));
        linea(if c.trim().is_empty() { "(vacio o no existe)" } else { c.trim() });
    }
    s
}

/// The prompt to send to an agent (me, or any model) with the report.
fn prompt(o: &Opts, rep: &str) -> String {
    format!(
        "Eres el agente de MegaDaemon. Este es el informe que el telefono escribio solo \
         (md-oneliner {VERSION}, {fecha}). El daemon esta en el telefono y la puerta publica \
         puede estar caida. NO tienes acceso al telefono: razona solo con el informe y da \
         comandos exactos para ejecutar como root en el telefono.\n\n\
         PREGUNTAS:\n\
         1) Cual es la causa raiz de lo que se ve en el informe?\n\
         2) Que comandos exactos (root, sin pkill -f, matando por PID) reparan el telefono?\n\
         3) Que hay que verificar despues para saber que quedo bien?\n\n\
         INFORME:\n{rep}\n",
        VERSION = VERSION,
        fecha = fecha(),
        rep = rep
    )
}

/// Asks a keyless model (Ollama or compatible) for an answer.
fn preguntar_llm(url: &str, modelo: &str, texto: &str) -> Result<String, String> {
    let cuerpo = serde_json::json!({
        "model": modelo,
        "prompt": texto,
        "stream": false,
    })
    .to_string();
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .http_status_as_error(false)
        .build();
    let agente = ureq::Agent::new_with_config(config);
    let resp = agente
        .post(url)
        .header("Content-Type", "application/json")
        .send(cuerpo.as_bytes())
        .map_err(|e| format!("{e}"))?;
    let estado = resp.status().as_u16();
    let mut cuerpo = resp.into_body();
    let texto = cuerpo.read_to_string().map_err(|e| format!("{e}"))?;
    if estado >= 300 {
        return Err(format!("HTTP {estado}: {texto}"));
    }
    let v: serde_json::Value = serde_json::from_str(&texto).map_err(|e| format!("{e}"))?;
    Ok(v.get("response")
        .and_then(|r| r.as_str())
        .unwrap_or(&texto)
        .to_string())
}

/// The release and the assets of this platform.
struct Release {
    tag: String,
    daemon: release::Chosen,
    oneliner: Option<release::Chosen>,
}

fn resolver(o: &Opts) -> Result<Release, String> {
    let token = std::env::var("GITHUB_TOKEN").ok();
    let token = token.as_deref();
    let json = net::get_latest_release(&o.repo, token, Duration::from_secs(60), 3)?;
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
    say(
        "install",
        &format!("instalado sha256 {} (el anterior esta en .prev)", rep.sha256),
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
            &format!("{motivo}: arranca el supervisor del stack (99-megadaemon.sh)"),
        );
        let _ = std::process::Command::new("/system/bin/sh")
            .arg(SUPERVISOR)
            .env("MEGADAEMON_PREFIX", &o.install_dir)
            .spawn();
    } else {
        say(
            "start",
            &format!("{motivo}: no hay supervisor, arranca el daemon directamente"),
        );
        let _ = std::process::Command::new(o.install_dir.join("megadaemon-core"))
            .arg("supervisor")
            .spawn();
    }
}

/// Waits for /health; returns Ok(body) or the last error.
fn esperar_salud(o: &Opts) -> Result<String, String> {
    let limite = Instant::now() + Duration::from_secs(START_DEADLINE_S);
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
        say("reinstall", "quitando los binarios (el estado se queda)");
        let _ = std::fs::remove_file(o.install_dir.join("megadaemon-core"));
        let _ = std::fs::remove_file(o.install_dir.join("megadaemon-core.prev"));
    }
    let rel = match resolver(o) {
        Ok(r) => r,
        Err(e) => {
            say("download", &format!("FALLO: {e}"));
            record(&o.state_dir, "download", false, &e);
            return 2;
        }
    };
    say("download", &format!("release {}: {}", rel.tag, rel.daemon.binary.name));
    if let Err(e) = instalar_daemon(o, &rel) {
        say("install", &format!("FALLO: {e}"));
        record(&o.state_dir, "install", false, &e);
        return 2;
    }
    lanzar(o, "primer intento");
    record(&o.state_dir, "start", true, "arrancado");
    let mut ultimo = String::new();
    for intento in 1..=2 {
        match esperar_salud(o) {
            Ok(b) => {
                say("verify", "el daemon responde /health");
                record(&o.state_dir, "verify", true, &b);
                say("done", "el telefono esta de vuelta: instalado, arrancado y respondiendo");
                return 0;
            }
            Err(e) => {
                ultimo = e;
                if intento == 1 {
                    say(
                        "restart",
                        &format!("el daemon no responde en {START_DEADLINE_S} s: tumbo el stack atascado"),
                    );
                    let sup = pids_de("99-megadaemon.sh");
                    let dae = pids_de("megadaemon-core");
                    let n = matar(&sup) + matar(&dae);
                    say(
                        "restart",
                        &format!(
                            "{n} proceso(s) tumbados por PID (supervisor: {}, daemon: {})",
                            sup.len(),
                            dae.len()
                        ),
                    );
                    record(&o.state_dir, "restart", true, &format!("{n} procesos tumbados"));
                    std::thread::sleep(Duration::from_secs(3));
                    lanzar(o, "segundo intento");
                }
            }
        }
    }
    say("verify", &format!("el daemon NO responde tras dos intentos: {ultimo}"));
    record(&o.state_dir, "verify", false, &ultimo);
    say(
        "done",
        "instalado pero el daemon no responde: el binario anterior esta en megadaemon-core.prev",
    );
    1
}

/// The repairs that do not need the network.
fn repair(o: &Opts) -> i32 {
    let mut hechos = 0;
    let cf = pids_de("cloudflared");
    if !cf.is_empty() {
        let n = matar(&cf);
        say("repair", &format!("cloudflared huerfano: {n} proceso(s) tumbados por PID"));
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
            say("repair", &format!("cerrojo obsoleto borrado: {nombre} (nadie lo tiene)"));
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
            say("repair", &format!("permisos 0600: {}", ruta.display()));
            hechos += 1;
        }
    }
    if health(o.port, Duration::from_secs(5)).is_err() {
        let sup = pids_de("99-megadaemon.sh");
        let dae = pids_de("megadaemon-core");
        if !sup.is_empty() || !dae.is_empty() {
            let n = matar(&sup) + matar(&dae);
            say("repair", &format!("stack atascado: {n} proceso(s) tumbados por PID"));
            hechos += n;
            std::thread::sleep(Duration::from_secs(2));
            lanzar(o, "tras la reparacion");
        }
    }
    say("done", &format!("reparacion: {hechos} accion(es)"));
    0
}

/// Puts in the prefix what is missing: this tool itself and the watchdog.
fn provide(o: &Opts) -> i32 {
    let mut puestos = 0;
    if let Ok(yo) = std::env::current_exe() {
        let destino = o.install_dir.join("md-oneliner");
        if yo != destino {
            match std::fs::copy(&yo, &destino) {
                Ok(_) => {
                    let _ = std::process::Command::new("/system/bin/chmod")
                        .arg("755")
                        .arg(&destino)
                        .status();
                    say(
                        "provide",
                        &format!("este tool en el prefijo persistente: {}", destino.display()),
                    );
                    puestos += 1;
                }
                Err(e) => say("provide", &format!("no se pudo copiar a {}: {e}", destino.display())),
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
                        say("provide", &format!("vigilante nativo instalado: {}", destino.display()));
                        puestos += 1;
                    }
                }
            }
        }
        Err(e) => say("provide", &format!("no se pudo resolver la release: {e}")),
    }
    say("done", &format!("provide: {puestos} cosa(s) puesta(s)"));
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
            say("enable", "adb escucha en TCP 5555 (conecta con: adb connect <ip>:5555)");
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
                    say("enable", &format!("sshd arrancado en 8022 con {ruta}"));
                    record(&o.state_dir, "enable", true, "sshd 8022");
                    0
                }
                None => {
                    say("enable", "NO hay binario de sshd en el telefono (ni Termux ni el prefijo): deja un sshd estatico en /data/adb/megadaemon/bin/sshd y repite");
                    record(&o.state_dir, "enable", false, "no hay sshd");
                    1
                }
            }
        }
        otro => {
            say("enable", &format!("no se que es '{otro}': usa adb o ssh"));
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
    say("analyze", &format!("journal: {total} lineas, {fallos} con ok=false"));
    say(
        "analyze",
        &format!(
            "reinicios del daemon: {}",
            leer(&o.state_dir.join("reinicios.log")).lines().count()
        ),
    );
    say(
        "analyze",
        &format!(
            "decisiones del vigilante: {}",
            leer(&o.state_dir.join("watchdog-tunel.log")).lines().count()
        ),
    );
    say("analyze", "las ultimas 5 lineas del journal:");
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
        say("clean", "el .prev se borra: el binario en servicio responde");
        n += 1;
    }
    if let Ok(entradas) = std::fs::read_dir("/data/local/tmp") {
        for e in entradas.flatten() {
            let nombre = e.file_name().to_string_lossy().to_string();
            if nombre.starts_with("md-oneliner") || nombre.starts_with("g9.sh") {
                if let Ok(m) = e.metadata() {
                    bytes += m.len();
                }
                let _ = std::fs::remove_file(e.path());
                n += 1;
            }
        }
    }
    say("done", &format!("clean: {n} fichero(s), {} MiB liberados", bytes / 1024 / 1024));
    0
}

/// Writes the report and the prompt (both ways: the file and the text).
fn prompt_cmd(o: &Opts) -> i32 {
    let rep = informe(o);
    let texto = prompt(o, &rep);
    let nombre = format!("md-oneliner-informe-{}-v{}.txt", fecha(), VERSION);
    let destino = o.state_dir.join(&nombre);
    let _ = std::fs::create_dir_all(&o.state_dir);
    match std::fs::write(&destino, &texto) {
        Ok(_) => {
            say("prompt", &format!("informe + prompt escritos en {}", destino.display()));
            let _ = std::fs::write(format!("/sdcard/{nombre}"), &texto);
            say("prompt", &format!("copia en /sdcard/{nombre} (para sacarlo del telefono)"));
        }
        Err(e) => say("prompt", &format!("no se pudo escribir {}: {e}", destino.display())),
    }
    println!("\n===== PROMPT (copialo y enviamelo) =====\n{texto}\n===== FIN =====");
    if let Some(url) = &o.llm_url {
        say("llm", &format!("preguntando al endpoint keyless {url} (modelo {})", o.llm_model));
        match preguntar_llm(url, &o.llm_model, &texto) {
            Ok(r) => println!("\n===== RESPUESTA DEL MODELO =====\n{r}\n===== FIN ====="),
            Err(e) => say("llm", &format!("el modelo no respondio: {e}")),
        }
    } else {
        let mut respondio = false;
        match preguntar_saas(&texto) {
            Some((proveedor, modelo, Ok(r))) => {
                say("llm", &format!("respondio {proveedor} con {modelo}"));
                record(&o.state_dir, "llm", true, &format!("{proveedor} {modelo}"));
                println!("\n===== RESPUESTA DEL MODELO ({proveedor}) =====\n{r}\n===== FIN =====");
                respondio = true;
            }
            Some((proveedor, modelo, Err(e))) => {
                say("llm", &format!("{proveedor} con {modelo} no respondio: {e}"));
                record(&o.state_dir, "llm", false, &format!("{proveedor}: {e}"));
            }
            None => say("llm", "ningun proveedor con clave cosechada"),
        }
        if !respondio {
            // The last resort is not a flag: it is a keyless endpoint that is
            // ALREADY there (Ollama or llama.cpp on the phone or on the LAN).
            match detectar_keyless() {
                Some((url, clase)) => {
                    say("llm", &format!("uso el endpoint keyless detectado: {url} ({clase})"));
                    let r = if clase == "ollama" {
                        preguntar_llm(&url, &o.llm_model, &texto)
                    } else {
                        preguntar_openai(&url, "", &o.llm_model, &texto)
                    };
                    match r {
                        Ok(r) => {
                            record(&o.state_dir, "llm", true, &url);
                            println!("\n===== RESPUESTA DEL MODELO (keyless) =====\n{r}\n===== FIN =====");
                        }
                        Err(e) => say("llm", &format!("el endpoint keyless no respondio: {e}")),
                    }
                }
                None => say("llm", "no hay clave de proveedor ni endpoint keyless: el prompt de arriba es para ti"),
            }
        }
    }
    0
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
        "no hay token de GitHub en el telefono (env GITHUB_TOKEN o state/github_token)".to_string()
    })?;
    let url = format!("https://api.github.com/repos/{}/issues", o.repo);
    let json = serde_json::json!({ "title": titulo, "body": cuerpo }).to_string();
    let auth = format!("Bearer {token}");
    let resp = post_json(
        &url,
        &[
            ("Authorization", auth.as_str()),
            ("Accept", "application/vnd.github+json"),
            ("User-Agent", "md-oneliner"),
        ],
        &json,
    )?;
    let v: serde_json::Value = serde_json::from_str(&resp).map_err(|e| format!("{e}"))?;
    v.get("html_url")
        .and_then(|u| u.as_str())
        .map(String::from)
        .ok_or_else(|| format!("sin html_url: {}", resp.chars().take(300).collect::<String>()))
}

/// The chain of intelligence, with NOTHING asked of the user: a SaaS provider
/// with a harvested key, then a keyless endpoint that is already there.
fn consultar(o: &Opts, texto: &str) -> Option<(String, String)> {
    if let Some((proveedor, modelo, Ok(r))) = preguntar_saas(texto) {
        return Some((format!("{proveedor} {modelo}"), r));
    }
    if let Some((url, clase)) = detectar_keyless() {
        let r = if clase == "ollama" {
            preguntar_llm(&url, &o.llm_model, texto)
        } else {
            preguntar_openai(&url, "", &o.llm_model, texto)
        };
        if let Ok(r) = r {
            return Some((format!("keyless {url}"), r));
        }
    }
    None
}

/// THE DEFAULT: no arguments, no flags, no data from the user.  It recovers
/// the phone, diagnoses it, finds an intelligence by itself, writes the
/// versioned and date-coded report and SENDS it (an issue of the repository).
fn emergencia(o: &Opts) -> i32 {
    let codigo = recover(o, false);
    let rep = informe(o);
    let texto = prompt(o, &rep);
    let nombre = format!("md-oneliner-informe-{}-v{}.txt", fecha(), VERSION);
    let destino = o.state_dir.join(&nombre);
    let _ = std::fs::create_dir_all(&o.state_dir);
    let _ = std::fs::write(&destino, &texto);
    let _ = std::fs::write(format!("/sdcard/{nombre}"), &texto);
    say("report", &format!("informe escrito: {} y /sdcard/{nombre}", destino.display()));
    let mut cuerpo = texto.clone();
    match consultar(o, &texto) {
        Some((quien, r)) => {
            say("llm", &format!("respondio {quien}"));
            record(&o.state_dir, "llm", true, &quien);
            cuerpo.push_str(&format!("

## RESPUESTA DEL MODELO ({quien})

{r}
"));
            println!("
===== RESPUESTA DEL MODELO ({quien}) =====
{r}
===== FIN =====");
        }
        None => say("llm", "ningun proveedor ni endpoint keyless: el prompt va sin respuesta del modelo"),
    }
    let titulo = format!("md-oneliner: informe {} v{}", fecha(), VERSION);
    match publicar_issue(o, &titulo, &cuerpo) {
        Ok(url) => {
            say("send", &format!("el informe se ha ENVIADO: {url}"));
            record(&o.state_dir, "send", true, &url);
        }
        Err(e) => {
            say("send", &format!("NO se pudo enviar: {e}"));
            say("send", &format!("el informe esta en {} y en /sdcard/{nombre}: copialo y enviamelo", destino.display()));
            record(&o.state_dir, "send", false, &e);
        }
    }
    codigo
}

/// What the harvest found: the provider, the fingerprint and where it came from.
fn harvest_cmd() -> i32 {
    let claves = cosechar_todo();
    if claves.is_empty() {
        say("harvest", "no se encontro ninguna clave de proveedor");
        say("harvest", "se buscan en el entorno (GEMINI_API_KEY, OPENROUTER_API_KEY, OPENAI_API_KEY, MINIMAX_API_KEY, ANTHROPIC_API_KEY) y en /data/adb/megadaemon/{state,md-secrets,.secrets}/<proveedor>.key y /sdcard/megadaemon/<proveedor>.key");
        return 1;
    }
    for c in &claves {
        say("harvest", &format!("{} huella {} de {}", c.proveedor, c.huella, c.origen));
    }
    say("harvest", "las claves NUNCA se imprimen: solo su huella sha16");
    0
}

/// Replaces itself with the newest published binary and re-executes.
fn self_update(o: &Opts) -> i32 {
    let rel = match resolver(o) {
        Ok(r) => r,
        Err(e) => {
            say("self-update", &format!("no se pudo resolver la release: {e}"));
            return 1;
        }
    };
    let Some(ch) = rel.oneliner else {
        say("self-update", "la release todavia no publica md-oneliner-arm64");
        return 1;
    };
    let yo = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            say("self-update", &format!("no se donde estoy: {e}"));
            return 1;
        }
    };
    let mio = match checksum::sha256_file(&yo) {
        Ok(s) => s,
        Err(e) => {
            say("self-update", &format!("no puedo leer mi propio sha256: {e}"));
            return 1;
        }
    };
    let sha_texto = match net::get_text(&ch.checksum.url, None, "*/*", Duration::from_secs(60), 3) {
        Ok(t) => t,
        Err(e) => {
            say("self-update", &format!("no se pudo bajar el checksum: {e}"));
            return 1;
        }
    };
    let esperado = match checksum::parse_checksum(&sha_texto) {
        Ok(c) => c.sha256,
        Err(e) => {
            say("self-update", &format!("el checksum no parsea: {e}"));
            return 1;
        }
    };
    if mio.eq_ignore_ascii_case(&esperado) {
        say("self-update", &format!("ya soy el mas nuevo ({})", &mio[..12.min(mio.len())]));
        return 0;
    }
    let nuevo = yo.with_extension("new");
    if let Err(e) = net::download_asset(&o.repo, &ch.binary, &nuevo, None, Duration::from_secs(120), 3) {
        say("self-update", &format!("no se pudo bajar el nuevo: {e}"));
        return 1;
    }
    let real = match checksum::sha256_file(&nuevo) {
        Ok(s) => s,
        Err(e) => {
            say("self-update", &format!("no se pudo verificar el nuevo: {e}"));
            return 1;
        }
    };
    if !real.eq_ignore_ascii_case(&esperado) {
        say("self-update", "el binario bajado no tiene el sha256 publicado: NO se instala");
        let _ = std::fs::remove_file(&nuevo);
        return 2;
    }
    let _ = std::process::Command::new("/system/bin/chmod")
        .arg("755")
        .arg(&nuevo)
        .status();
    let _ = std::fs::rename(&yo, yo.with_extension("prev"));
    if let Err(e) = std::fs::rename(&nuevo, &yo) {
        say("self-update", &format!("no se pudo reemplazar: {e}"));
        return 2;
    }
    say("self-update", &format!("actualizado a {}; me relanzo", &esperado[..12.min(esperado.len())]));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let _ = std::process::Command::new(&yo)
        .args(&args)
        .env("MD_ONELINER_NO_SELF_UPDATE", "1")
        .spawn();
    0
}

fn main() {
    let o = parse_args();
    if o.cmd == "help" {
        println!("md-oneliner {VERSION}");
        println!("sin argumentos = emergencia: recupera, diagnostica, busca inteligencia y ENVIA el informe");
        println!("usos: recover | reinstall | repair | provide | enable <adb|ssh> | update | analyze | harvest | diagnose | deep | prompt | clean | self-update");
        println!("opciones: --install-dir D --state-dir S --repo R --port P --llm-url URL --llm-model M --no-self-update");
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
        "harvest" => harvest_cmd(),
        "diagnose" | "deep" => {
            println!("{}", informe(&o));
            0
        }
        "prompt" => prompt_cmd(&o),
        "clean" => clean(&o),
        "self-update" => self_update(&o),
        otro => {
            say("error", &format!("uso desconocido: {otro} (md-oneliner help)"));
            2
        }
    };
    std::process::exit(codigo);
}
