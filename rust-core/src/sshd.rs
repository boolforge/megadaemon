//! Servidor SSH nativo de MegaDaemon (v13.4).
//!
//! Objective: to be able to manage the daemon from anywhere (the "harness"
//! remoto) sin depender de herramientas externas: **todo en Rust**, con `russh`
//! as SSH engine and existing modules (`android`, `sync`, `apk_inventory`,
//! `repo_updates`, ...) como backend.
//!
//! ── Dos capas bien separadas ───────────────────────────────────────────────
//!
//! 1. **Intérprete de comandos** (`dispatch`) — Rust puro, siempre disponible,
//! without network and testable.  It is the grammar that is exposed to the SSH client and
//! it also serves as an internal API for the rest of the daemon.
//! 2. **Network server** (`run`) — only with the `ssh` feature.  Accept
//! connections, authenticate (publickey and/or password) and channel each line
//!    recibida hacia `dispatch`.
//!
//! The shell being executed is NOT a system shell: it is this interpreter.
//! Nothing is executed that is not in the grammar, except the `exec` command,
//! that is explicit, auditable and goes through the destructive policy of
//! `android::root_exec_tool`.
//!
//! ── Gramática de comandos (v1) ─────────────────────────────────────────────
//!
//! ```text
//! help                                 esta ayuda
//! status | health daemon and SSH server status
//! metrics                              contadores + almacén de sincronización
//! sync [all|claude|deepseek|kimi|...]  sincroniza los extractores
//! search <text> full-text search in the warehouse
//! list [servicio]                      lista conversaciones
//! overview                             resumen del dispositivo (root)
//! exec [--confirm] <comando>           ejecuta una orden como root
//! apk [list|analyze <ruta>]            inventario de APK
//! repos [status|plan]                  estado / plan de actualización
//! tasks [list|stats]                   tareas programadas
//! alerts [list|status]                 alertas
//! quit logs out
//! ```
//!
//! Ejemplos:
//!
//! ```text
//! sync claude
//! search "conversación con espacio"
//! exec ls -la /data
//! ```

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

// ========================================================================= //
// Constantes
// ========================================================================= //

/// Maximum simultaneous connections to the SSH server.
///
/// MEASURED (2026-12-08): the cap is the one of the hardened policy
/// (`sshd_policy::MAX_SESSIONS`): one source of truth, so the check at the
/// accept and the guard of the sessions never disagree.
pub const MAX_SESSIONS: usize = crate::sshd_policy::MAX_SESSIONS;
/// Maximum inactivity time for a session (15 minutes).
///
/// MEASURED (2026-12-08): the policy of the recovery server owns it (this
/// module used 30 minutes).
pub const IDLE_TIMEOUT_SECS: u64 = crate::sshd_policy::IDLE_TIMEOUT.as_secs();
/// Default port of the SSH server.
pub const DEFAULT_PORT: u16 = 2222;
/// Host key file name (Ed25519).
pub const HOST_KEY_FILE: &str = "ssh_host_ed25519";
/// Name of the authorized key file.
pub const AUTHORIZED_KEYS_FILE: &str = "authorized_keys";
/// Name of the audit file (JSON Lines).
pub const AUDIT_FILE: &str = "ssh_audit.ndjson";
/// Environment variable with the access password (optional).
pub const PASSWORD_ENV: &str = "MEGADAEMON_SSH_PASSWORD";
/// Cuántas conexiones recientes recuerda `status()`.
#[cfg(feature = "ssh")]
const LAST_CONNECTIONS: usize = 16;
/// Timeout por defecto de `exec` (ms).
const EXEC_TIMEOUT_MS: u64 = 30_000;
/// Tope de salida de `exec` (caracteres).
const EXEC_MAX_CHARS: usize = 64 * 1024;

// ========================================================================= //
// Global Server Status
// ========================================================================= //

/// SSH server live status (counters and recent connections).
struct Runtime {
    /// Time at which the server started (`None` if it never started).
    started_at: Mutex<Option<Instant>>,
    /// Puerto real de escucha.
    port: Mutex<u16>,
    /// Are we listening right now?
    listening: AtomicBool,
    /// Conexiones activas.
    sessions: AtomicU32,
    /// Connections accepted from boot.
    connections_total: AtomicU64,
    /// Commands executed from boot.
    commands_total: AtomicU64,
    /// Últimas conexiones (para `status()`).
    last_connections: Mutex<VecDeque<Value>>,
}

fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| Runtime {
        started_at: Mutex::new(None),
        port: Mutex::new(DEFAULT_PORT),
        listening: AtomicBool::new(false),
        sessions: AtomicU32::new(0),
        connections_total: AtomicU64::new(0),
        commands_total: AtomicU64::new(0),
        last_connections: Mutex::new(VecDeque::new()),
    })
}

/// Segundos transcurridos desde UNIX epoch.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ========================================================================= //
// Rutas de estado
// ========================================================================= //

/// Directorio de estado de megadaemon.
fn state_dir() -> String {
    crate::cockpit_server::state_dir()
}

/// Host key file path.
pub fn host_key_path() -> PathBuf {
    PathBuf::from(state_dir()).join(HOST_KEY_FILE)
}

/// Path to the authorized key file.
pub fn authorized_keys_path() -> PathBuf {
    PathBuf::from(state_dir()).join(AUTHORIZED_KEYS_FILE)
}

/// Audit file path.
pub fn audit_path() -> PathBuf {
    PathBuf::from(state_dir()).join(AUDIT_FILE)
}

// ========================================================================= //
// base64 + huellas (sin dependencias externas)
// ========================================================================= //

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Codifica en base64 estándar (con relleno `=`).
fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(B64_ALPHABET[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHABET[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHABET[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Decodifica base64 estándar (ignora espacios y relleno).
fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    let mut out: Vec<u8> = Vec::with_capacity(s.len() * 3 / 4);
    for c in s.chars() {
        if c == '=' {
            break;
        }
        if c.is_whitespace() {
            continue;
        }
        let v: u32 = match c {
            'A'..='Z' => c as u32 - 'A' as u32,
            'a'..='z' => c as u32 - 'a' as u32 + 26,
            '0'..='9' => c as u32 - '0' as u32 + 52,
            '+' => 62,
            '/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
            acc &= if bits == 0 { 0 } else { (1u32 << bits) - 1 };
        }
    }
    Some(out)
}

/// Huella SHA256 estilo OpenSSH (`SHA256:base64`) sobre el *blob* público.
///
/// OpenSSH calculates the SHA256 on the entire public key blob as follows:
/// como aparece en el fichero `authorized_keys` (tipo + datos, en base64), sin
/// the prefix length that the protocol uses in messages.
fn fingerprint_blob(blob: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(blob);
    format!("SHA256:{}", b64_encode(&digest).trim_end_matches('='))
}

// ========================================================================= //
// Claves autorizadas
// ========================================================================= //

/// An authorized key, already analyzed.
struct AuthorizedKey {
    /// Tipo de clave (`ssh-ed25519`, `ssh-rsa`, ...).
    key_type: String,
    /// Huella SHA256 estilo OpenSSH.
    fingerprint: String,
    /// Line comment (optional).
    comment: String,
}

/// ¿El token parece el *tipo* de clave SSH?
fn is_key_type(token: &str) -> bool {
    token.starts_with("ssh-")
        || token.starts_with("ecdsa-")
        || token.starts_with("sk-")
        || token.starts_with("rsa-sha2-")
        || token.starts_with("webauthn-")
        || token.starts_with("x509v3-")
}

/// Splits a line into tokens respecting single and double quotes.
fn split_quoted(line: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut pending = false;
    for ch in line.chars() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else {
                    cur.push(ch);
                }
            }
            None => {
                if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                    pending = true;
                } else if ch.is_whitespace() {
                    if pending {
                        tokens.push(std::mem::take(&mut cur));
                        pending = false;
                    }
                } else {
                    cur.push(ch);
                    pending = true;
                }
            }
        }
    }
    if pending {
        tokens.push(cur);
    }
    tokens
}

/// Analiza un fichero `authorized_keys` en formato OpenSSH.
fn parse_authorized_keys(text: &str) -> Vec<AuthorizedKey> {
    let mut out: Vec<AuthorizedKey> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Directives (@cert-authority, @revoked) are not access keys.
        if line.starts_with('@') {
            continue;
        }
        let tokens = split_quoted(line);
        let Some(idx) = tokens.iter().position(|t| is_key_type(t)) else {
            continue;
        };
        let key_type = tokens[idx].clone();
        let Some(encoded) = tokens.get(idx + 1) else {
            continue;
        };
        let Some(blob) = b64_decode(encoded) else {
            continue;
        };
        if blob.is_empty() {
            continue;
        }
        let comment = tokens[idx + 2..].join(" ");
        out.push(AuthorizedKey {
            key_type,
            fingerprint: fingerprint_blob(&blob),
            comment,
        });
    }
    out
}

/// Read and analyze the authorized keys of the megadaemon state.
fn load_authorized_keys() -> Vec<AuthorizedKey> {
    let path = authorized_keys_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    parse_authorized_keys(&text)
}

// ========================================================================= //
// Auditoría
// ========================================================================= //

/// Registra un evento de auditoría en `<state_dir>/ssh_audit.ndjson`.
///
/// Each line is timestamped, peer and (when applicable) the command.
pub fn audit_event(event: &str, peer: &str, extra: Value) {
    let dir = state_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = audit_path();
    let mut line = json!({
        "ts": now_secs(),
        "event": event,
        "peer": peer,
    });
    if let (Some(obj), Some(details)) = (line.as_object_mut(), extra.as_object()) {
        for (k, v) in details {
            obj.insert(k.clone(), v.clone());
        }
    }
    let Ok(text) = serde_json::to_string(&line) else {
        return;
    };
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = f.write_all(format!("{}\n", text).as_bytes());
    }
}

/// Records the execution of a command (with its peer and its result).
pub fn audit_command(peer: &str, user: &str, command: &str, ok: bool) {
    runtime().commands_total.fetch_add(1, Ordering::Relaxed);
    audit_event(
        "command",
        peer,
        json!({ "user": user, "command": command, "ok": ok }),
    );
}

/// Recuerda una conexión en el historial de `status()`.
#[cfg(feature = "ssh")]
fn remember_connection(record: Value) {
    let rt = runtime();
    if let Ok(mut last) = rt.last_connections.lock() {
        last.push_back(record);
        while last.len() > LAST_CONNECTIONS {
            last.pop_front();
        }
    }
}

// ========================================================================= //
// Public API: Status and Access Preparation
// ========================================================================= //

/// Authentication methods currently enabled.
///
/// MEASURED (2026-12-08): the hardened policy NEVER offers the password (nor
/// the keyboard-interactive): the only method that enters is the public key.
/// The environment variable of the old password survives as a constant, but
/// nothing reads it: the method is not even in the MethodSet of the engine.
pub fn enabled_methods() -> Vec<&'static str> {
    crate::sshd_policy::SshPolicy::from_env().auth_methods()
}

/// SSH server status and access configuration.
///
/// Siempre disponible (con o sin feature `ssh`).
pub fn status() -> Value {
    let rt = runtime();
    let ak = authorized_keys_path();
    let hk = host_key_path();
    let started = rt.started_at.lock().ok().and_then(|g| *g);
    let uptime = started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
    let port = rt.port.lock().map(|p| *p).unwrap_or(DEFAULT_PORT);
    let last = rt
        .last_connections
        .lock()
        .map(|g| g.iter().cloned().collect::<Vec<Value>>())
        .unwrap_or_default();
    json!({
        "ok": true,
        "feature_enabled": cfg!(feature = "ssh"),
        "port": port,
        "listening": rt.listening.load(Ordering::Relaxed),
        "authorized_keys_present": ak.exists(),
        "host_key_present": hk.exists(),
        "methods": enabled_methods(),
        "sessions": rt.sessions.load(Ordering::Relaxed),
        "uptime": uptime,
        "last_connections": last,
    })
}

/// Installs (or regenerates) the host key and returns its public fingerprint.
///
/// The fingerprint is used for the user to compare it with the one shown on the
/// cliente SSH (`ssh-keygen -lf`), de forma que detecte un hombre en medio.
/// The private key is never printed.
pub fn install_host_key() -> Value {
    let path = host_key_path();
    let existed = path.exists();
    #[cfg(feature = "ssh")]
    {
        match ssh_impl::load_or_create_host_key() {
            Ok(key) => {
                let fingerprint = ssh_impl::host_key_fingerprint(&key);
                let public = ssh_impl::host_key_public_line(&key);
                json!({
                    "ok": true,
                    "feature_enabled": true,
                    "created": !existed,
                    "path": path.to_string_lossy(),
                    "public_key": public,
                    "fingerprint": fingerprint,
                    "hint": "verify the fingerprint with: ssh-keygen -lf <(ssh-keygen -y -f <host_key>)",
                })
            }
            Err(e) => json!({
                "ok": false,
                "feature_enabled": true,
                "path": path.to_string_lossy(),
                "error": e,
            }),
        }
    }
    #[cfg(not(feature = "ssh"))]
    {
        json!({
            "ok": false,
            "feature_enabled": false,
            "created": false,
            "path": path.to_string_lossy(),
            "host_key_present": existed,
            "error": "ssh feature not compiled: rebuild with --features ssh to generate the host key",
        })
    }
}

/// Lists the authorized keys with their fingerprint (for the user to verify).
pub fn authorized_keys_status() -> Value {
    let path = authorized_keys_path();
    let present = path.exists();
    let keys = load_authorized_keys();
    let items: Vec<Value> = keys
        .iter()
        .map(|k| {
            json!({
                "type": k.key_type,
                "fingerprint": k.fingerprint,
                "comment": k.comment,
            })
        })
        .collect();
    json!({
        "ok": true,
        "path": path.to_string_lossy(),
        "present": present,
        "count": keys.len(),
        "keys": items,
        "methods": enabled_methods(),
        "hint": if keys.is_empty() {
            "copia tu clave pública (ssh-ed25519 AAAA... usuario@host) en este fichero"
        } else {
            "las huellas deben coincidir con las de tu cliente SSH"
        },
    })
}

// ========================================================================= //
// Intérprete de comandos (Rust puro, sin red)
// ========================================================================= //

/// Tokenizes a command line respecting single and double quotes.
///
/// Ejemplo: `search "palabra con espacio"` → `["search", "palabra con espacio"]`.
pub fn tokenize(line: &str) -> Vec<String> {
    split_quoted(line)
}

/// Does the line ask to log out?
pub fn is_quit(line: &str) -> bool {
    let tokens = tokenize(line);
    match tokens.first() {
        Some(t) => {
            let t = t.to_ascii_lowercase();
            t == "quit" || t == "exit"
        }
        None => false,
    }
}

/// Serializa un `Value` como JSON legible (con fallback a `to_string`).
fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// Executes a grammar command and returns the response in plain text.
///
/// It is the **only** gateway to the SSH shell: anything that doesn't
/// is in the grammar it responds with "unknown" and does not execute anything.
pub fn dispatch(line: &str) -> String {
    let tokens = tokenize(line);
    if tokens.is_empty() {
        return String::new();
    }
    let command = tokens[0].to_ascii_lowercase();
    let args: Vec<String> = tokens[1..].to_vec();
    match command.as_str() {
        "help" | "?" | "h" => help_text(),
        "status" | "health" => pretty(&status()),
        "metrics" => pretty(&metrics()),
        "sync" => cmd_sync(&args),
        "search" => cmd_search(&args),
        "list" | "ls" => cmd_list(&args),
        "overview" => cmd_overview(),
        "exec" => cmd_exec(&args),
        "apk" => cmd_apk(&args),
        "repos" => cmd_repos(&args),
        "tasks" => cmd_tasks(&args),
        "alerts" => cmd_alerts(&args),
        "quit" | "exit" => "Hasta luego.\n".to_string(),
        other => format!(
            "error: comando desconocido: '{}'. Escribe 'help' para ver la lista.",
            other
        ),
    }
}

/// Texto de ayuda.
fn help_text() -> String {
    let services = crate::sync::SERVICES.join(", ");
    format!(
        "MegaDaemon SSH · intérprete de comandos v13.4\n\
         \n\
         Comandos:\n\
         \x20 help                            esta ayuda\n\
         \x20 status | health                 estado del demonio y del servidor SSH\n\
         \x20 metrics                         contadores y almacén de sincronización\n\
         \x20 sync [all|<servicio>...]        sincroniza los extractores\n\
         \x20 search <texto>                  busca en el almacén de conversaciones\n\
         \x20 list [servicio]                 lista conversaciones (opcional: un servicio)\n\
         \x20 overview                        resumen del dispositivo (root)\n\
         \x20 exec [--confirm] <comando>      ejecuta una orden como root (auditada)\n\
         \x20 apk [list|analyze <ruta>]       inventario de APK\n\
         \x20 repos [status|plan]             estado / plan de actualización de repos\n\
         \x20 tasks [list|stats]              tareas programadas\n\
         \x20 alerts [list|status]            alertas activas\n\
         \x20 quit                            cierra la sesión\n\
         \n\
         Servicios soportados por sync: {}\n\
         \n\
         Ejemplos:\n\
         \x20 sync claude\n\
         \x20 search \"conversación con espacio\"\n\
         \x20 exec ls -la /data\n",
        services
    )
}

/// Métricas agregadas del daemon.
fn metrics() -> Value {
    let rt = runtime();
    let started = rt.started_at.lock().ok().and_then(|g| *g);
    let uptime = started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
    let sync = crate::sync::status();
    json!({
        "ok": true,
        "uptime": uptime,
        "sessions": rt.sessions.load(Ordering::Relaxed),
        "connections_total": rt.connections_total.load(Ordering::Relaxed),
        "commands_total": rt.commands_total.load(Ordering::Relaxed),
        "sync": {
            "total_conversations": sync.get("total_conversations").cloned().unwrap_or(Value::Null),
            "total_messages": sync.get("total_messages").cloned().unwrap_or(Value::Null),
            "total_chars": sync.get("total_chars").cloned().unwrap_or(Value::Null),
            "services": sync.get("services").cloned().unwrap_or(Value::Null),
        },
    })
}

/// `sync [all|<servicio>...]`
fn cmd_sync(args: &[String]) -> String {
    let wanted: Vec<String> = args
        .iter()
        .map(|a| a.to_ascii_lowercase())
        .filter(|a| !a.starts_with('-'))
        .collect();
    if wanted.is_empty() || wanted.iter().any(|w| w == "all") {
        return pretty(&crate::sync::run_sync(None, false));
    }
    let selected: Vec<String> = wanted
        .iter()
        .filter(|s| crate::sync::SERVICES.contains(&s.as_str()))
        .cloned()
        .collect();
    if selected.is_empty() {
        return pretty(&json!({
            "ok": false,
            "error": "servicio_desconocido",
            "hint": "use 'sync all' or a supported service",
            "supported": crate::sync::SERVICES,
        }));
    }
    pretty(&crate::sync::run_sync(Some(selected), false))
}

/// `search <texto>`
fn cmd_search(args: &[String]) -> String {
    let query = args.join(" ");
    if query.trim().is_empty() {
        return pretty(&json!({
            "ok": false,
            "error": "consulta_vacia",
            "hint": "uso: search <texto>",
        }));
    }
    pretty(&crate::sync::search(&query, None, None, 20))
}

/// `list [servicio]`
fn cmd_list(args: &[String]) -> String {
    let service = args.first().map(|s| s.to_ascii_lowercase());
    if let Some(svc) = service.as_ref() {
        if !crate::sync::SERVICES.contains(&svc.as_str()) {
            return pretty(&json!({
                "ok": false,
                "error": "servicio_desconocido",
                "hint": "use 'list' or a supported service",
                "supported": crate::sync::SERVICES,
            }));
        }
    }
    pretty(&crate::sync::list_conversations(
        service.as_deref(),
        None,
        50,
    ))
}

/// `overview` — resumen del dispositivo.
fn cmd_overview() -> String {
    pretty(&crate::android::system_overview())
}

/// `exec [--confirm] <comando>` — ejecución root explícita y auditable.
fn cmd_exec(args: &[String]) -> String {
    let mut confirm = false;
    let mut rest: &[String] = args;
    if let Some(first) = args.first() {
        if first == "--confirm" || first == "-y" {
            confirm = true;
            rest = &args[1..];
        }
    }
    let command = rest.join(" ");
    if command.trim().is_empty() {
        return pretty(&json!({
            "ok": false,
            "error": "comando_vacio",
            "hint": "uso: exec [--confirm] <comando>",
        }));
    }
    let res =
        crate::android::root_exec_tool(&command, EXEC_TIMEOUT_MS, EXEC_MAX_CHARS, confirm, false);
    let exit = res
        .pointer("/result/exit_code")
        .cloned()
        .unwrap_or(Value::Null);
    pretty(&json!({
        "ok": res.get("ok").cloned().unwrap_or(Value::Bool(false)),
        "command": command,
        "exit": exit,
        "exit_code": exit,
        "error": res.get("error").cloned().unwrap_or(Value::Null),
        "hint": res.get("hint").cloned().unwrap_or(Value::Null),
        "result": res.get("result").cloned().unwrap_or(Value::Null),
    }))
}

/// `apk [list|analyze <ruta>]`
fn cmd_apk(args: &[String]) -> String {
    let sub = args
        .first()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "list".to_string());
    let path = args.get(1).cloned().unwrap_or_default();
    match sub.as_str() {
        "list" | "" => {
            let inventory = crate::apk_inventory::inventory(50);
            pretty(&json!({
                "ok": inventory.get("ok").cloned().unwrap_or(Value::Bool(false)),
                "subcommand": "list",
                "inventory": inventory,
            }))
        }
        "analyze" => {
            if path.trim().is_empty() {
                return pretty(&json!({
                    "ok": false,
                    "error": "ruta_vacia",
                    "hint": "uso: apk analyze <ruta>",
                }));
            }
            let analysis = crate::apk_inventory::analyze_apk(&path);
            pretty(&json!({
                "ok": analysis.get("ok").cloned().unwrap_or(Value::Bool(false)),
                "subcommand": "analyze",
                "path": path,
                "analysis": analysis,
            }))
        }
        other => pretty(&json!({
            "ok": false,
            "error": "subcomando_desconocido",
            "hint": "uso: apk [list|analyze <ruta>]",
            "subcommand": other,
        })),
    }
}

/// `repos [status|plan]`
fn cmd_repos(args: &[String]) -> String {
    let sub = args
        .first()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "status".to_string());
    match sub.as_str() {
        "status" => pretty(&crate::repo_updates::status()),
        "plan" => pretty(&crate::repo_updates::plan(None)),
        other => pretty(&json!({
            "ok": false,
            "error": "subcomando_desconocido",
            "hint": "uso: repos [status|plan]",
            "subcommand": other,
        })),
    }
}

/// `tasks [list|stats]`
fn cmd_tasks(args: &[String]) -> String {
    let sub = args
        .first()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "list".to_string());
    match sub.as_str() {
        "list" | "" => pretty(&crate::task_scheduler::list_json()),
        "stats" => pretty(&crate::task_scheduler::stats()),
        other => pretty(&json!({
            "ok": false,
            "error": "subcomando_desconocido",
            "hint": "uso: tasks [list|stats]",
            "subcommand": other,
        })),
    }
}

/// `alerts [list|status]`
fn cmd_alerts(args: &[String]) -> String {
    let sub = args
        .first()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "list".to_string());
    match sub.as_str() {
        "list" | "" => pretty(&crate::alerts::list(None, false, 50)),
        "status" => pretty(&crate::alerts::status()),
        other => pretty(&json!({
            "ok": false,
            "error": "subcomando_desconocido",
            "hint": "uso: alerts [list|status]",
            "subcommand": other,
        })),
    }
}

/// Does a command response indicate success?
#[cfg_attr(not(feature = "ssh"), allow(dead_code))]
fn response_ok(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    if t.starts_with("error:") {
        return false;
    }
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        if let Some(ok) = v.get("ok").and_then(|b| b.as_bool()) {
            return ok;
        }
    }
    true
}

// ========================================================================= //
// Servidor SSH de red (feature `ssh`)
// ========================================================================= //

#[cfg(feature = "ssh")]
mod ssh_impl {
    use super::*;
    use crate::sshd_audit;
    use crate::sshd_channels;
    use crate::sshd_policy::{AuthMethod, AuthOutcome, CommandDecision, Guard, Role};
    use russh::keys::key::safe_rng;
    use russh::keys::ssh_key::LineEnding;
    use russh::keys::{Algorithm, PrivateKey};
    use russh::server::{
        Auth, ChannelOpenHandle, Config, Msg, Server as _, Session, VerifiedPublicKey,
    };
    use russh::{Channel, ChannelId};
    use std::net::SocketAddr;
    use std::path::Path;
    use std::sync::Arc;
    use tokio::net::TcpListener;
    use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

    /// Banner del shell.
    const BANNER: &str =
        "MegaDaemon SSH v13.4 · intérprete de comandos (escribe 'help' para la lista, 'quit' para salir)\r\n";
    /// Prompt del shell.
    const PROMPT: &str = "megadaemon> ";

    // ───────────────────────────────────────────────────────────────────── //
    // Clave de host
    // ───────────────────────────────────────────────────────────────────── //

    /// Carga la clave de host; si no existe, la genera (Ed25519, 0600).
    pub fn load_or_create_host_key() -> Result<PrivateKey, String> {
        let path = host_key_path();
        if path.exists() {
            return russh::keys::load_secret_key(&path, None)
                .map_err(|e| format!("no se pudo leer la clave de host {:?}: {}", path, e));
        }
        let key = generate_host_key()?;
        save_host_key(&key)?;
        Ok(key)
    }

    /// Generate a brand new Ed25519 host key.
    fn generate_host_key() -> Result<PrivateKey, String> {
        // MEASURED (2026-12-07): russh 0.66 uses ssh-key 0.7, whose
        // `rand_core` does not ship `OsRng` anymore; the CSPRNG of the
        // library (`russh::keys::key::safe_rng`) replaces it.
        let mut rng = safe_rng();
        PrivateKey::random(&mut rng, Algorithm::Ed25519)
            .map_err(|e| format!("no se pudo generar la clave de host: {}", e))
    }

    /// Save the host key in OpenSSH format with 0600 permissions.
    fn save_host_key(key: &PrivateKey) -> Result<(), String> {
        let path = host_key_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {:?}: {}", parent, e))?;
        }
        let pem = key
            .to_openssh(LineEnding::LF)
            .map_err(|e| format!("no se pudo serializar la clave de host: {}", e))?;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts
            .open(&path)
            .map_err(|e| format!("no se pudo escribir {:?}: {}", path, e))?;
        use std::io::Write;
        f.write_all(pem.as_bytes())
            .map_err(|e| format!("no se pudo escribir {:?}: {}", path, e))?;
        // The public key is saved separately for the user to verify.
        let pub_line = host_key_public_line(key);
        let _ = std::fs::write(path.with_extension("pub"), pub_line);
        Ok(())
    }

    /// Host key `authorized_keys` line.
    pub fn host_key_public_line(key: &PrivateKey) -> String {
        key.public_key()
            .to_openssh()
            .unwrap_or_else(|_| String::new())
    }

    /// Huella OpenSSH de la clave de host.
    ///
    /// It is calculated on the blob as it appears on the line
    /// `authorized_keys`, que es exactamente lo que muestra `ssh-keygen -lf`.
    pub fn host_key_fingerprint(key: &PrivateKey) -> String {
        fingerprint_of_line(&host_key_public_line(key))
    }

    /// Extrae la huella de una línea `authorized_keys` (`tipo base64 comentario`).
    fn fingerprint_of_line(line: &str) -> String {
        match line.split_whitespace().nth(1) {
            Some(b64) => match b64_decode(b64) {
                Some(blob) => fingerprint_blob(&blob),
                None => String::new(),
            },
            None => String::new(),
        }
    }

    // ───────────────────────────────────────────────────────────────────── //
    // Server configuration
    // ───────────────────────────────────────────────────────────────────── //

    /// Build the russh configuration with the methods enabled.
    fn build_config(host_key: PrivateKey) -> Config {
        // MEASURED (2026-12-07): `MethodSet` is not a bitmask anymore, it
        // is an ORDERED LIST of methods (`push` moves an existing method to
        // the end), so the enabled methods are pushed one by one.
        //
        // MEASURED (2026-12-08): the hardened policy NEVER offers the
        // password (nor the keyboard-interactive): the password is not even
        // in the MethodSet, so a client that asks for it is refused by the
        // engine BEFORE this handler sees it.
        let mut methods = russh::MethodSet::empty();
        methods.push(russh::MethodKind::PublicKey);
        Config {
            // MEASURED (2026-12-07): `SshId::Standard` takes a
            // `Cow<str>` in russh 0.66 (it took an owned `String` in
            // 0.49), so the identifier is built as an owned `Cow`.
            server_id: russh::SshId::Standard(
                format!("SSH-2.0-MegaDaemon_{}", env!("CARGO_PKG_VERSION")).into(),
            ),
            methods,
            keys: vec![host_key],
            // MEASURED (2026-12-08): the idle timeout is the one of the
            // policy (15 minutes), not a second number in this module.
            inactivity_timeout: Some(crate::sshd_policy::IDLE_TIMEOUT),
            auth_rejection_time: std::time::Duration::from_secs(3),
            auth_rejection_time_initial: Some(std::time::Duration::from_secs(0)),
            ..Default::default()
        }
    }

    // ───────────────────────────────────────────────────────────────────── //
    // Manejador de sesión
    // ───────────────────────────────────────────────────────────────────── //

    /// Estado de una conexión SSH en curso.
    pub struct SshHandler {
        /// Dirección del_peer (ip:puerto).
        peer: String,
        /// The IP of the peer (without the port): the bans and the limits of
        /// the policy are counted per IP.
        peer_ip: String,
        /// The guard of the policy (the bans, the limits, the roles).
        guard: Arc<Guard>,
        /// The channel of the connection (`loopback`, `lan` or `tunnel`).
        channel: &'static str,
        /// The role of the key that entered (it decides the grammar).
        role: Role,
        /// The identity of the key (`sha16`), never the key itself.
        sha16: String,
        /// User requested by the client.
        user: String,
        /// Método de autenticación usado.
        auth_method: String,
        /// Shell input buffer (raw bytes).
        input: Vec<u8>,
        /// Channel to send complete lines to the shell.
        shell_tx: Option<UnboundedSender<String>>,
        /// Commands executed in this session.
        commands: u32,
        /// The slot of the UNAUTHENTICATED connection is held.
        unauth_slot: bool,
        /// The slot of the authenticated session is held.
        session_slot: bool,
    }

    impl SshHandler {
        /// Create a handler for an incoming connection.
        ///
        /// MEASURED (2026-12-08): the guard travels with the connection: it
        /// decides the role of the key, the limits and the bans.
        pub fn new(
            peer_addr: Option<SocketAddr>,
            guard: Arc<Guard>,
            channel: &'static str,
        ) -> Self {
            let peer_ip = peer_addr.map(|p| p.ip().to_string()).unwrap_or_default();
            SshHandler {
                peer: peer_addr
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "desconocido".to_string()),
                peer_ip,
                guard,
                channel,
                // MEASURED (2026-12-08): until a key is authorized the role
                // is the RESTRICTED one: the policy decides it later.
                role: Role::Restricted,
                sha16: String::new(),
                user: String::new(),
                auth_method: String::new(),
                input: Vec::new(),
                shell_tx: None,
                commands: 0,
                unauth_slot: true,
                session_slot: false,
            }
        }

        /// Records an event in the redacting audit of the policy.
        ///
        /// MEASURED (2026-12-08): the audit of the lane writes the reason,
        /// the identity of the key (`sha16`) and the command WITH ITS SECRETS
        /// REDACTED; the legacy audit of this module wrote the raw command.
        fn audit_policy(&self, event: sshd_audit::Event) {
            let audit = sshd_audit::Audit::new(Path::new(&state_dir()));
            audit.record(&event);
        }
    }

    impl Drop for SshHandler {
        /// The slots of the guard are freed when the connection ends.
        ///
        /// A connection that was never authenticated frees the slot of the
        /// UNAUTHENTICATED connections; an authenticated one frees the slot
        /// of the sessions.  Without this, a client that connects and
        /// disappears would eat one of the three slots forever.
        fn drop(&mut self) {
            if self.session_slot {
                self.guard.session_close();
            } else if self.unauth_slot {
                self.guard.connection_closed();
            }
        }
    }

    /// Implementation of `russh::server::Handler`.
    ///
    /// MEASURED (2026-12-07): russh 0.66 dropped `#[async_trait]` and declares
    /// the callbacks with native `async fn` in traits (RPITIT), so the methods
    /// below are plain `async fn` instead of the "unsweetened"
    /// `Pin<Box<dyn Future + Send + 'async_trait>>` of russh 0.49. The
    /// behavior of the server is unchanged; only the signature moved.
    impl russh::server::Handler for SshHandler {
        type Error = russh::Error;

        async fn auth_publickey(
            &mut self,
            user: &str,
            key: VerifiedPublicKey<'_>,
        ) -> Result<Auth, Self::Error> {
            // MEASURED (2026-12-07): russh 0.66 hands the handler a
            // `VerifiedPublicKey` (the signature is already verified) instead
            // of a plain `&PublicKey`; the key itself is in its `public_key`
            // field.
            //
            // MEASURED (2026-12-08): the POLICY decides, not the fingerprint
            // of the old code: the role comes from the authorized keys file
            // (NEVER from the client) and the key is compared by its blob.
            let line = key
                .public_key
                .to_openssh()
                .unwrap_or_else(|_| String::new());
            match self.guard.authorize_key_line(&self.peer_ip, user, &line) {
                AuthOutcome::Accept { role, sha16 } => {
                    self.role = role;
                    self.sha16 = sha16;
                    self.user = user.to_string();
                    self.auth_method = "publickey".to_string();
                    Ok(Auth::Accept)
                }
                AuthOutcome::Reject { reason } => {
                    // The slot of the unauthenticated connection is freed
                    // here (the failure is registered in the ban list).
                    self.unauth_slot = false;
                    let ban = self.guard.auth_failure(&self.peer_ip);
                    audit_event(
                        "auth_failed",
                        &self.peer,
                        json!({
                            "user": user,
                            "method": "publickey",
                            "reason": reason.code(),
                            "banned": ban.is_some(),
                        }),
                    );
                    self.audit_policy(
                        sshd_audit::Event::connection(self.channel, &self.peer, "reject")
                            .with_reason(reason.code())
                            .with_user(user),
                    );
                    Ok(Auth::reject())
                }
            }
        }

        async fn auth_password(
            &mut self,
            user: &str,
            _password: &str,
        ) -> Result<Auth, Self::Error> {
            // MEASURED (2026-12-08): the password is NEVER accepted: the
            // method is not even offered by the engine, and a client that
            // asks for it anyway is refused by the policy.
            let _ = self.guard.method_decision(AuthMethod::Password);
            self.unauth_slot = false;
            let _ = self.guard.auth_failure(&self.peer_ip);
            audit_event(
                "auth_failed",
                &self.peer,
                json!({ "user": user, "method": "password", "reason": "password_not_allowed" }),
            );
            self.audit_policy(
                sshd_audit::Event::connection(self.channel, &self.peer, "reject")
                    .with_reason("password_not_allowed")
                    .with_user(user),
            );
            Ok(Auth::reject())
        }

        async fn auth_succeeded(&mut self, _session: &mut Session) -> Result<(), Self::Error> {
            // MEASURED (2026-12-08): the session takes a slot of the guard
            // (the hard cap of the sessions) and the ONE-TIME token of the
            // tunnel is consumed HERE: it is used once and it is deleted.
            self.unauth_slot = false;
            if let Err(reason) = self.guard.auth_success() {
                audit_event("rejected", &self.peer, json!({ "reason": reason.code() }));
                self.audit_policy(
                    sshd_audit::Event::connection(self.channel, &self.peer, "reject")
                        .with_reason(reason.code())
                        .with_user(&self.user),
                );
                return Err(russh::Error::Disconnect);
            }
            self.session_slot = true;
            if self
                .user
                .starts_with(crate::sshd_policy::TUNNEL_USER_PREFIX)
                && !self.guard.consume_tunnel_token(&self.user)
            {
                audit_event(
                    "auth_failed",
                    &self.peer,
                    json!({ "user": self.user, "reason": "tunnel_token_invalid" }),
                );
                self.audit_policy(
                    sshd_audit::Event::connection(self.channel, &self.peer, "reject")
                        .with_reason("tunnel_token_invalid")
                        .with_user(&self.user),
                );
                return Err(russh::Error::Disconnect);
            }
            audit_event(
                "connect",
                &self.peer,
                json!({
                    "user": self.user,
                    "method": self.auth_method,
                    "key_sha16": self.sha16,
                }),
            );
            self.audit_policy(
                sshd_audit::Event::connection(self.channel, &self.peer, "accept")
                    .with_key(&self.sha16)
                    .with_user(&self.user),
            );
            remember_connection(json!({
                "ts": now_secs(),
                "peer": self.peer,
                "user": self.user,
                "method": self.auth_method,
                "key_sha16": self.sha16,
            }));
            Ok(())
        }

        async fn channel_open_session(
            &mut self,
            _channel: Channel<Msg>,
            reply: ChannelOpenHandle,
            _session: &mut Session,
        ) -> Result<(), Self::Error> {
            // MEASURED (2026-12-07): russh 0.66 hands the handler a
            // `ChannelOpenHandle`; dropping it WITHOUT calling `accept`
            // rejects the channel with "administratively prohibited", so the
            // acceptance that russh 0.49 expressed as `Ok(true)` is now an
            // explicit `accept().await`.
            reply.accept().await;
            Ok(())
        }

        async fn shell_request(
            &mut self,
            channel: ChannelId,
            session: &mut Session,
        ) -> Result<(), Self::Error> {
            session.channel_success(channel)?;
            let handle = session.handle();
            let (tx, mut rx) = unbounded_channel::<String>();
            self.shell_tx = Some(tx);
            let peer = self.peer.clone();
            let user = self.user.clone();
            // MEASURED (2026-12-08): the guard and the role travel into the
            // task: the grammar of the role decides if the command runs.
            let guard = self.guard.clone();
            let role = self.role;
            let sha16 = self.sha16.clone();
            let chan = self.channel;
            tokio::spawn(async move {
                // MEASURED (2026-12-07): `Handle::data` takes
                // `impl Into<bytes::Bytes>` in russh 0.66 (it took a
                // `CryptoVec` in 0.49). `&'static str` and `String` both
                // convert into `Bytes`, so no new dependency is needed.
                let _ = handle.data(channel, BANNER).await;
                let _ = handle.data(channel, PROMPT).await;
                while let Some(line) = rx.recv().await {
                    let quit = is_quit(&line);
                    // MEASURED (2026-12-08): a restricted key only reads: the
                    // allowlist of its role decides, not the dispatcher.
                    let mut out = match guard.check_command(role, &line) {
                        CommandDecision::Allow => dispatch(&line),
                        CommandDecision::Deny { reason } => {
                            format!("denegado por la politica: {}", reason)
                        }
                    };
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    let ok = response_ok(&out);
                    if quit {
                        out.push_str("Hasta luego.\n");
                    } else {
                        out.push_str(PROMPT);
                    }
                    let _ = handle.data(channel, out).await;
                    // The legacy audit (with the command REDACTED) and the
                    // audit of the policy (with the identity of the key).
                    audit_command(&peer, &user, &sshd_audit::redact(&line), ok);
                    let audit = sshd_audit::Audit::new(Path::new(&state_dir()));
                    audit.record(
                        &sshd_audit::Event::command(
                            chan,
                            &peer,
                            if ok { "allow" } else { "deny" },
                            &line,
                        )
                        .with_user(&user)
                        .with_key(&sha16),
                    );
                    if quit {
                        let _ = handle.exit_status_request(channel, 0).await;
                        let _ = handle.eof(channel).await;
                        let _ = handle.close(channel).await;
                        break;
                    }
                }
            });
            Ok(())
        }

        async fn exec_request(
            &mut self,
            channel: ChannelId,
            data: &[u8],
            session: &mut Session,
        ) -> Result<(), Self::Error> {
            let command = String::from_utf8_lossy(data).trim().to_string();
            // MEASURED (2026-12-08): the allowlist of the role decides if the
            // command runs, exactly like in the interactive shell.
            let (out, ok) = match self.guard.check_command(self.role, &command) {
                CommandDecision::Allow => {
                    let out = dispatch(&command);
                    let ok = response_ok(&out);
                    (out, ok)
                }
                CommandDecision::Deny { reason } => {
                    (format!("denegado por la politica: {}", reason), false)
                }
            };
            self.commands += 1;
            session.channel_success(channel)?;
            let handle = session.handle();
            let mut payload = out;
            if !payload.is_empty() && !payload.ends_with('\n') {
                payload.push('\n');
            }
            let _ = handle.data(channel, payload).await;
            let _ = handle
                .exit_status_request(channel, if ok { 0 } else { 1 })
                .await;
            let _ = handle.eof(channel).await;
            let _ = handle.close(channel).await;
            // The legacy audit (with the command REDACTED) and the audit of
            // the policy (with the identity of the key).
            audit_command(&self.peer, &self.user, &sshd_audit::redact(&command), ok);
            self.audit_policy(
                sshd_audit::Event::command(
                    self.channel,
                    &self.peer,
                    if ok { "allow" } else { "deny" },
                    &command,
                )
                .with_user(&self.user)
                .with_key(&self.sha16),
            );
            Ok(())
        }

        async fn data(
            &mut self,
            _channel: ChannelId,
            data: &[u8],
            _session: &mut Session,
        ) -> Result<(), Self::Error> {
            if let Some(tx) = self.shell_tx.clone() {
                self.input.extend_from_slice(data);
                while let Some(pos) = self.input.iter().position(|b| *b == b'\n' || *b == b'\r') {
                    let raw: Vec<u8> = self.input.drain(..=pos).collect();
                    let line = String::from_utf8_lossy(&raw)
                        .trim_end_matches(['\r', '\n'])
                        .to_string();
                    let _ = tx.send(line);
                }
            }
            Ok(())
        }
    }

    /// Russh server: create one handle per connection.
    pub struct SshDaemon {
        /// The guard of the policy (it travels to every connection).
        guard: Arc<Guard>,
        /// The channel of the listener (it is written in the audit).
        channel: &'static str,
    }

    impl russh::server::Server for SshDaemon {
        type Handler = SshHandler;

        fn new_client(&mut self, peer_addr: Option<SocketAddr>) -> Self::Handler {
            SshHandler::new(peer_addr, self.guard.clone(), self.channel)
        }
    }

    /// Start the SSH server.
    ///
    /// MEASURED (2026-12-08): the POLICY decides what is served: the kill
    /// switch, the channels (the loopback, the LAN and the tunnel) and the
    /// limits.  The guard FAILS CLOSED: without a private `authorized_keys`
    /// file the server does not start at all, and the password is never
    /// offered (only the public key enters).
    pub async fn run(port: u16, bind: &str) -> Result<(), String> {
        let policy = crate::sshd_policy::SshPolicy::from_env();
        if !policy.enabled {
            return Err(
                "el servidor SSH esta apagado por la politica (MEGADAEMON_SSH=0)".to_string(),
            );
        }
        let state = state_dir();
        let state_path = Path::new(&state);
        // The guard fails closed: it checks the authorized keys file (it
        // must exist, it must be private and it must not be a symlink).
        let guard = Arc::new(
            Guard::new(policy.clone(), state_path)
                .map_err(|e| format!("el preflight de la politica fallo: {}", e.message()))?,
        );
        let plan = sshd_channels::plan(
            &policy,
            state_path,
            sshd_channels::device_ipv4(),
            now_secs(),
        );
        let lan_enabled = plan
            .iter()
            .any(|c| c.enabled && c.channel == sshd_channels::Channel::Lan);
        // The channels that are ON: the loopback always, the LAN and the
        // tunnel when the policy turns them on.  The bind of the caller is
        // honored ONLY when the policy allows it (the wildcard needs the
        // LAN channel explicitly enabled).
        let mut endpoints: Vec<(&'static str, String, u16)> = Vec::new();
        for c in plan.iter().filter(|c| c.enabled) {
            let b = if c.bind.is_empty() {
                sshd_channels::LOOPBACK.to_string()
            } else {
                c.bind.clone()
            };
            let p = if c.channel == sshd_channels::Channel::Tunnel {
                c.port
            } else {
                port
            };
            endpoints.push((c.channel.name(), b, p));
        }
        if sshd_channels::bind_is_allowed(bind, lan_enabled)
            && !endpoints.iter().any(|(_, b, _)| b == bind)
        {
            endpoints.push(("custom", bind.to_string(), port));
        }
        if endpoints.is_empty() {
            return Err("ningun canal de la politica esta habilitado".to_string());
        }

        let host_key = load_or_create_host_key()?;
        let config = Arc::new(build_config(host_key));

        let rt = runtime();
        if let Ok(mut started) = rt.started_at.lock() {
            *started = Some(Instant::now());
        }
        rt.listening.store(true, Ordering::Relaxed);
        audit_event(
            "listen",
            &bind.to_string(),
            json!({
                "port": port,
                "methods": enabled_methods(),
                "channels": endpoints
                    .iter()
                    .map(|(n, b, p)| json!({ "channel": n, "bind": b, "port": p }))
                    .collect::<Vec<_>>(),
            }),
        );

        // One listener per channel of the plan.
        let mut tasks = tokio::task::JoinSet::new();
        for (channel, b, p) in endpoints {
            let listener = TcpListener::bind((b.as_str(), p))
                .await
                .map_err(|e| format!("no se pudo escuchar en {}:{}: {}", b, p, e))?;
            let local = listener
                .local_addr()
                .map_err(|e| format!("no se pudo leer la direccion local: {}", e))?;
            if let Ok(mut lp) = rt.port.lock() {
                *lp = local.port();
            }
            let config = config.clone();
            let guard = guard.clone();
            let mut daemon = SshDaemon {
                guard: guard.clone(),
                channel,
            };
            tasks.spawn(async move {
                loop {
                    let accepted = listener.accept().await;
                    let (socket, peer) = match accepted {
                        Ok(v) => v,
                        Err(e) => {
                            audit_event("accept_error", "", json!({ "error": e.to_string() }));
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                            continue;
                        }
                    };

                    let active = rt.sessions.load(Ordering::Relaxed) as usize;
                    if active >= MAX_SESSIONS {
                        audit_event(
                            "rejected",
                            &peer.to_string(),
                            json!({ "reason": "max_sessions", "limit": MAX_SESSIONS }),
                        );
                        drop(socket);
                        continue;
                    }

                    let peer_ip = peer.ip().to_string();
                    // MEASURED (2026-12-08): the bans and the limit of the
                    // UNAUTHENTICATED connections are checked BEFORE the
                    // handshake.  The slot is freed by the handler when the
                    // connection dies without having authenticated.
                    if let Err(reason) = guard.open_connection(&peer_ip) {
                        audit_event(
                            "rejected",
                            &peer.to_string(),
                            json!({ "reason": reason.code() }),
                        );
                        drop(socket);
                        continue;
                    }

                    rt.sessions.fetch_add(1, Ordering::Relaxed);
                    rt.connections_total.fetch_add(1, Ordering::Relaxed);
                    let config = config.clone();
                    let handler = daemon.new_client(Some(peer));
                    tokio::spawn(async move {
                        if let Ok(session) =
                            russh::server::run_stream(config, socket, handler).await
                        {
                            let _ = session.await;
                        }
                        rt.sessions.fetch_sub(1, Ordering::Relaxed);
                    });
                }
            });
        }
        // The server lives until the process dies: the first listener that
        // ends ends it.
        while let Some(res) = tasks.join_next().await {
            if let Err(e) = res {
                audit_event("listener_error", "", json!({ "error": e.to_string() }));
            }
        }
        Ok(())
    }
}

// ========================================================================= //
// Public API: Server Boot
// ========================================================================= //

/// Start the native SSH server (requires the `ssh` feature).
#[cfg(feature = "ssh")]
pub async fn run(port: u16, bind: &str) -> Result<(), String> {
    ssh_impl::run(port, bind).await
}

/// Without the `ssh` feature there is no network server: it says so clearly.
#[cfg(not(feature = "ssh"))]
pub async fn run(_port: u16, _bind: &str) -> Result<(), String> {
    Err(
        "ssh feature no compilada: recompila con --features ssh para habilitar el servidor SSH"
            .to_string(),
    )
}

/// **Synchronous** version of [`run`], for the binary
/// (`megadaemon-core sshd <port>`).
///
/// `main.rs` calls it from a synchronous `main()`, so here an own tokio
/// runtime is built and it hangs until the server terminates.
#[cfg(feature = "ssh")]
pub fn run_sync(port: u16, bind: &str) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("no se pudo crear el runtime de tokio: {}", e))?;
    rt.block_on(run(port, bind))
}

/// Without the `ssh` feature there is no network server: it says so clearly.
#[cfg(not(feature = "ssh"))]
pub fn run_sync(_port: u16, _bind: &str) -> Result<(), String> {
    Err(
        "ssh feature no compilada: recompila con --features ssh para habilitar el servidor SSH"
            .to_string(),
    )
}

// ========================================================================= //
// Tests (sin red)
// ========================================================================= //

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_devuelve_la_ayuda() {
        let out = dispatch("help");
        assert!(
            out.contains("help"),
            "la ayuda debe mencionar 'help': {}",
            out
        );
        assert!(
            out.contains("exec"),
            "la ayuda debe mencionar 'exec': {}",
            out
        );
    }

    #[test]
    fn status_devuelve_json_valido_con_ok() {
        let out = dispatch("status");
        let v: Value = serde_json::from_str(&out).expect("status debe devolver JSON válido");
        assert_eq!(v.get("ok").and_then(|b| b.as_bool()), Some(true));
        assert!(v.get("feature_enabled").is_some());
        assert!(v.get("methods").is_some());
    }

    #[test]
    fn health_es_alias_de_status() {
        let v: Value = serde_json::from_str(&dispatch("health")).unwrap();
        assert_eq!(v.get("ok").and_then(|b| b.as_bool()), Some(true));
    }

    #[test]
    fn exec_devuelve_el_codigo_de_salida() {
        let out = dispatch("exec ls");
        assert!(out.contains("exit"), "exec debe informar del exit: {}", out);
        let v: Value = serde_json::from_str(&out).expect("exec debe devolver JSON válido");
        assert!(v.get("exit").is_some());
        assert!(v.get("command").is_some());
    }

    #[test]
    fn comando_desconocido_no_ejecuta_nada() {
        let out = dispatch("esto_no_existe");
        assert!(
            out.contains("desconocido"),
            "un comando desconocido debe avisar: {}",
            out
        );
        // It shouldn't look like actual running JSON.
        assert!(!out.contains("\"exit\""), "no debe ejecutar nada: {}", out);
    }

    #[test]
    fn comillas_simples_se_tokenizan_bien() {
        let toks = tokenize("search \"palabra con espacio\"");
        assert_eq!(toks.len(), 2);
        assert_eq!(toks[0], "search");
        assert_eq!(toks[1], "palabra con espacio");

        let toks2 = tokenize("search 'palabra con espacio'");
        assert_eq!(toks2, vec!["search", "palabra con espacio"]);
    }

    #[test]
    fn search_conserva_el_texto_con_espacios() {
        let out = dispatch("search \"palabra con espacio\"");
        assert!(
            out.contains("palabra con espacio"),
            "search debe devolver la consulta: {}",
            out
        );
        let v: Value = serde_json::from_str(&out).expect("search debe devolver JSON válido");
        assert_eq!(
            v.get("query").and_then(|q| q.as_str()),
            Some("palabra con espacio")
        );
    }

    #[test]
    fn lista_de_comandos_cubierta() {
        // Each command in the grammar must answer something (nothing "unknown").
        // Note: `overview` and `exec` are not tested here because they launch processes
        // as root (the "exec ls" requirement is covered separately).
        for cmd in [
            "help",
            "status",
            "health",
            "metrics",
            "list",
            "apk list",
            "repos status",
            "tasks list",
            "alerts list",
            "quit",
        ] {
            let out = dispatch(cmd);
            assert!(
                !out.contains("desconocido"),
                "'{}' debe estar en la gramática: {}",
                cmd,
                out
            );
        }
    }

    #[test]
    fn sync_con_servicio_desconocido_avisa() {
        let out = dispatch("sync no-existe");
        assert!(out.contains("servicio_desconocido"), "{}", out);
    }

    #[test]
    fn exec_sin_comando_avisa() {
        let out = dispatch("exec");
        assert!(out.contains("comando_vacio"), "{}", out);
    }

    #[test]
    fn estado_publico_informa_de_la_feature() {
        let v = status();
        assert_eq!(v.get("ok").and_then(|b| b.as_bool()), Some(true));
        assert_eq!(
            v.get("feature_enabled").and_then(|b| b.as_bool()),
            Some(cfg!(feature = "ssh"))
        );
        assert!(v.get("sessions").is_some());
        assert!(v.get("uptime").is_some());
        assert!(v.get("last_connections").is_some());
    }

    #[test]
    fn huella_open_ssh_estable() {
        // The OpenSSH test vector: fingerprint must be "SHA256:" + base64.
        let fp = fingerprint_blob(&[1, 2, 3]);
        assert!(fp.starts_with("SHA256:"));
        assert!(!fp.contains('='));
    }

    #[test]
    fn base64_ida_y_vuelve() {
        let data = b"megadaemon";
        let enc = b64_encode(data);
        assert_eq!(b64_decode(&enc).unwrap(), data.to_vec());
        assert!(b64_decode("no-base64!!").is_none());
    }

    #[test]
    fn claves_autorizadas_se_parsean() {
        // Example public key ed25519 (only the form is used, not the validity).
        let sample = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB2xJ8uY1m0Q9kZ1nJ5t0Yk3nJ5t0Yk3nJ5t0Yk3n user@host";
        let keys = parse_authorized_keys(sample);
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].key_type, "ssh-ed25519");
        assert!(keys[0].fingerprint.starts_with("SHA256:"));
        assert_eq!(keys[0].comment, "user@host");
    }

    #[test]
    fn estado_de_claves_autorizadas_es_json() {
        let v = authorized_keys_status();
        assert_eq!(v.get("ok").and_then(|b| b.as_bool()), Some(true));
        assert!(v.get("keys").is_some());
        assert!(v.get("count").is_some());
    }

    #[test]
    fn install_host_key_informa_segun_la_feature() {
        let v = install_host_key();
        assert!(v.get("ok").is_some());
        assert_eq!(
            v.get("feature_enabled").and_then(|b| b.as_bool()),
            Some(cfg!(feature = "ssh"))
        );
    }

    #[test]
    fn quit_cierra_la_sesion() {
        assert!(is_quit("quit"));
        assert!(is_quit("exit"));
        assert!(!is_quit("status"));
        assert!(!is_quit(""));
    }
}
