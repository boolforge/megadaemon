// ! The forensic archiver of ChatGPT.
//!
// ! WHY THIS MODULE EXISTS
//! ----------------------
// ! The daemon already synchronizes the conversations of ChatGPT
//! (`crate::sync_web`), but it NORMALIZES them: the `mapping` of the
//! conversation is flattened into a list ordered by `create_time`, the nodes
// ! Without a message are dropped, the non-textual parts of the content are
// ! reduced to a descriptor, and the raw JSON of the answer is never written.
//!
// ! A normalizer is the right thing for a search engine and the wrong thing
// ! for an archive.  An archive keeps the original bytes, the tree of the
// ! messages with its alternative branches, the multimodal metadata and every
// ! attachment, and it can PROVE what it stores: a hash per file.
//!
// ! WHAT IT DOES
//! ------------
//! 1. `archivar`: it walks the real endpoints of the web of ChatGPT, writes
// !    the RAW bytes of every answer to disk BEFORE parsing them, and derives
// !    from them the tree, the readable formats and the attachments.
//! 2. `verificar`: it recomputes the hashes and compares them with the
//!    manifest.
//! 3. `indexar`: it rebuilds the manifest (and the trees) from the raw files.
//! 4. `informe` and `estado`: the summary of the archive.
//!
// ! THE TRANSPORT
//! -------------
//! The `curl` of the device, like the rest of the web layer
//! (`crate::sync_web`): Cloudflare answers 401/403 to the clients whose TLS
// ! fingerprint is not the one of a browser.  The BODY travels to a FILE
//! (`curl --output`), never through a `String` of Rust: the bytes that are
// ! archived are the bytes that arrived, not the bytes that survived a loss
//! conversion.
//!
// ! THE SESSION
//! -----------
//! The session harvested by the daemon (`crate::sync_web::harvest_sessions`):
// ! the cookies of the WebView of the app or of the browser.  There is NO
// ! invented OAuth here: a Google token is not a credential of ChatGPT, and
//! the endpoints of `/backend-api` are internal endpoints of the web, without
//! a public contract.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

// / The service this archiver belongs to.
pub const SERVICIO: &str = "chatgpt";

// / Where the answers come from.
///
// / IMPORTANT: these are INTERNAL endpoints of the ChatGPT website.  They are
// / not a public API of OpenAI: they have no contract, no SLA, and the edge of
// / Cloudflare may answer 403 even with a valid cookie.
pub const ORIGEN: &str = "chatgpt.com/backend-api (internal endpoint, no public contract)";

// / The endpoint of the list of conversations.
const LISTADO: &str = "https://chatgpt.com/backend-api/conversations";

// / The prefix of the endpoint of one conversation.
const CONVERSACION: &str = "https://chatgpt.com/backend-api/conversation";

// / The user agent of the web layer (the knob decides it).
fn agente() -> String {
    crate::effective_config::string_de(
        "conversations.user_agent",
        "Mozilla/5.0 (Linux; Android 14; SM-G998B) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36",
    )
}

// -------------------------------------------------------------------------- //
// The options of one run
// -------------------------------------------------------------------------- //

// / The options of one archive run.
#[derive(Clone, Debug)]
pub struct Opciones {
    // / The root of the archive.
    pub out: PathBuf,
    // / How many conversations (0 means all of them).
    pub limite: usize,
    // / Whether the attachments are downloaded.
    pub adjuntos: bool,
    // / How many conversations are downloaded at the same time.
    pub hilos: usize,
    // / The journal of the archive is honored (the exact summary).
    pub reanudar: bool,
    // / The timeout of one request, in milliseconds.
    pub timeout_ms: u64,
    // / The cap of one attachment, in bytes (0 means NO cap at all).
    pub max_attachment_bytes: u64,
    // / The level of zstd of the stored files (22 is the maximum).
    pub compresion_nivel: i32,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            out: raiz(),
            limite: 0,
            adjuntos: crate::effective_config::forense::chatgpt_adjuntos(),
            hilos: crate::effective_config::forense::chatgpt_hilos() as usize,
            reanudar: true,
            timeout_ms: crate::effective_config::forense::chatgpt_timeout_ms(),
            max_attachment_bytes: crate::effective_config::forense::chatgpt_max_attachment_bytes(),
            compresion_nivel: crate::effective_config::forense::chatgpt_compresion_nivel() as i32,
        }
    }
}

// -------------------------------------------------------------------------- //
// The directories of the archive
// -------------------------------------------------------------------------- //

// / The root of the archive of ChatGPT.
pub fn raiz() -> PathBuf {
    PathBuf::from(crate::state_dir::state_dir())
        .join("forense")
        .join(SERVICIO)
}

fn dir_raw(d: &Path) -> PathBuf {
    d.join("raw")
}

fn dir_indice(d: &Path) -> PathBuf {
    dir_raw(d).join("index")
}

fn dir_conversaciones(d: &Path) -> PathBuf {
    dir_raw(d).join("conversations")
}

fn dir_arbol(d: &Path) -> PathBuf {
    d.join("tree")
}

fn dir_adjuntos(d: &Path) -> PathBuf {
    d.join("attachments")
}

fn dir_derivados(d: &Path) -> PathBuf {
    d.join("derived")
}

fn ruta_manifiesto(d: &Path) -> PathBuf {
    d.join("manifest.json")
}

fn ruta_manifiesto_sha(d: &Path) -> PathBuf {
    d.join("manifest.sha256")
}

fn ruta_diario(d: &Path) -> PathBuf {
    d.join("state.ndjson")
}

// -------------------------------------------------------------------------- //
// The transportation
// -------------------------------------------------------------------------- //

// / The transport of the archiver: a GET that leaves the BODY in a file.
pub trait Transporte: Send + Sync {
    /// Downloads the URL into `dest` and returns the HTTP status.
    ///
    // / The bytes of the body must be written VERBATIM: the archive is a
    /// proof, and a body that went through a `String` of Rust is not a proof.
    fn descargar(&self, url: &str, cookie: &str, bearer: &str, dest: &Path) -> Result<u16, String>;
}

/// The real transport: the `curl` of the device.
#[derive(Clone, Debug)]
pub struct TransporteCurl {
    // / The timeout of one request, in milliseconds.
    pub timeout_ms: u64,
}

impl Default for TransporteCurl {
    fn default() -> Self {
        TransporteCurl {
            timeout_ms: crate::effective_config::forense::chatgpt_timeout_ms(),
        }
    }
}

impl Transporte for TransporteCurl {
    fn descargar(&self, url: &str, cookie: &str, bearer: &str, dest: &Path) -> Result<u16, String> {
        let curl = binario_curl().ok_or_else(|| "there is no curl in the device".to_string())?;
        let segundos = (self.timeout_ms / 1000).max(1).to_string();
        let mut args: Vec<String> = vec![
            "-s".to_string(),
            "--compressed".to_string(),
            "-m".to_string(),
            segundos,
            "--output".to_string(),
            dest.to_string_lossy().to_string(),
            "-w".to_string(),
            "%{http_code}".to_string(),
            "-H".to_string(),
            format!("User-Agent: {}", agente()),
            "-H".to_string(),
            "Accept: application/json, text/plain, */*".to_string(),
        ];
        if !cookie.is_empty() {
            args.push("-H".to_string());
            args.push(format!("Cookie: {}", cookie));
        }
        if !bearer.is_empty() {
            args.push("-H".to_string());
            args.push(format!("Authorization: Bearer {}", bearer));
        }
        args.push(url.to_string());

        let (texto, status_proceso) = if hay_su() {
            // The blessed path of the daemon: the command runs as root.
            let linea = format!(
                "{} {}",
                crate::android::sh_quote(&curl),
                args.iter()
                    .map(|a| crate::android::sh_quote(a))
                    .collect::<Vec<String>>()
                    .join(" ")
            );
            let r = crate::android::root_exec(&linea, self.timeout_ms + 5_000, 1024);
            if r.timed_out {
                return Err("timeout".to_string());
            }
            (r.stdout, r.code)
        } else {
            let salida = Command::new(&curl)
                .args(&args)
                .output()
                .map_err(|e| format!("curl could not be executed: {}", e))?;
            (
                String::from_utf8_lossy(&salida.stdout).to_string(),
                salida.status.code(),
            )
        };

        let limpio = texto.trim().to_string();
        let status = limpio.parse::<u16>().unwrap_or(0);
        if status == 0 {
            // The status never arrived: the answer of curl is the error, with
            // the secrets removed (a cookie never reaches a log).
            let limpio = megadaemon_webhttp::redact(&limpio, &[cookie, bearer]);
            let status_texto = match status_proceso {
                Some(c) => format!("curl exited with {}", c),
                None => "curl was killed".to_string(),
            };
            return Err(format!("{}: {}", status_texto, limpio));
        }
        Ok(status)
    }
}

/// The `curl` of the device, or the one of the host.
fn binario_curl() -> Option<String> {
    if let Some(p) = crate::sync::curl_path() {
        return Some(p);
    }
    for cand in ["/usr/bin/curl", "/usr/local/bin/curl", "/bin/curl"] {
        if Path::new(cand).exists() {
            return Some(cand.to_string());
        }
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in path.split(':') {
            let p = Path::new(dir).join("curl");
            if p.exists() {
                return Some(p.to_string_lossy().to_string());
            }
        }
    }
    None
}

// / Whether the daemon runs its commands as root (the phone).
fn hay_su() -> bool {
    ["system/bin/su", "system/xbin/su", "sbin/su"]
        .iter()
        .any(|c| Path::new(&format!("/{}", c)).exists())
}

// -------------------------------------------------------------------------- //
// The session
// -------------------------------------------------------------------------- //

// / The session that authenticates a service.
#[derive(Clone, Debug, Default)]
pub struct Sesion {
    // /The cookie of the session.
    pub cookie: String,
    // / The bearer of the session, when the service uses one.
    pub bearer: String,
    // / Where the session was harvested.
    pub source: String,
}

// / The harvested session of ChatGPT (the cookies of the WebView or the browser).
///
// / MEASURED (2026-12-06): the vault of the web layer already holds it; this
// / function only reads it.  There is NO OAuth here: a Google token is not a
/// credential of ChatGPT.
pub fn sesion_cosechada() -> Option<Sesion> {
    let boveda = crate::sync_web::load_vault();
    let s = boveda.into_iter().find(|s| s.service == SERVICIO)?;
    Some(Sesion {
        cookie: s.cookie,
        bearer: s.bearer,
        source: s.source,
    })
}

// -------------------------------------------------------------------------- //
// Small helpers
// -------------------------------------------------------------------------- //

// / The SHA-256 of the bytes, in hexadecimal.
pub fn sha256_hex(datos: &[u8]) -> String {
    let digest = Sha256::digest(datos);
    hex(&digest)
}

// / The SHA-256 of a file, in hexadecimal.
pub fn sha256_archivo(ruta: &Path) -> Option<String> {
    let bytes = fs::read(ruta).ok()?;
    Some(sha256_hex(&bytes))
}

fn hex(datos: &[u8]) -> String {
    let mut out = String::with_capacity(datos.len() * 2);
    for b in datos {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn ahora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn bloquear<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    }
}

// / Writes a file atomically: a temporary file and a rename.
fn escribir_atomico(destino: &Path, datos: &[u8]) -> Result<(), String> {
    if let Some(padre) = destino.parent() {
        fs::create_dir_all(padre).map_err(|e| format!("{}: {}", padre.display(), e))?;
    }
    let temporal = destino.with_extension("tmp");
    {
        let mut f =
            fs::File::create(&temporal).map_err(|e| format!("{}: {}", temporal.display(), e))?;
        f.write_all(datos)
            .map_err(|e| format!("{}: {}", temporal.display(), e))?;
        f.sync_all().ok();
    }
    fs::rename(&temporal, destino).map_err(|e| format!("{}: {}", destino.display(), e))?;
    Ok(())
}

// / A file name that cannot escape the directory of the archive.
///
// / The name of an attachment comes from the server: it may hold a path, a
// / null byte or a name of 4 KB.  The local name is built from safe
// / characters only, and the hash of the content goes before it (two files
// / with the same name never collide).
pub fn nombre_seguro(nombre: &str) -> String {
    let mut out = String::new();
    let mut puntos = 0usize;
    for c in nombre.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
            puntos = 0;
        } else if c == '.' {
            // MEASURED (2026-12-06, CI): followed points are
            // quedaban DOS seguidos ('.._.._etc_passwd') => el nombre podia
            // contain '..' and a route with '..' could still go up.  Now
            // Only ONE point in a row is accepted.
            puntos += 1;
            if puntos == 1 {
                out.push('.');
            }
        } else {
            out.push('_');
            puntos = 0;
        }
    }
    let out = out.trim_matches('.').to_string();
    let out: String = out.chars().take(96).collect();
    if out.is_empty() {
        "file".to_string()
    } else {
        out
    }
}

// / A suffix that makes the temporary file of a download UNIQUE.
///
// / MEASURED (2026-12-06, CI): two conversations can carry the SAME
// / attachment, and the pool of threads downloads them at the same time: with
// / a temporary name that only depended on the URL, one thread renamed the
/// file and the other found it gone (empty hash => panic).  The suffix is the
// / process id and a counter: no dependency and no clock.
fn sufijo_unico() -> String {
    static CONTADOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{}-{}", std::process::id(), n)
}

// -------------------------------------------------------------------------- //
// The tree of the messages
// -------------------------------------------------------------------------- //

// / Builds the tree of the messages of a conversation.
///
// / This is the part that the normalizer of the web layer loses: the nodes
// / without a message (the placeholders of the regenerations), the edges
/// `parent`/`children`, the alternative branches, the whole object of the
// / non textual parts and the metadata of the message.
///
// / The RAW answer is the truth; this tree is an index of it.  Every field of
// / the message is copied as it is, never rebuilt.
pub fn construir_arbol(conversacion: &Value) -> Value {
    let mapping = conversacion
        .get("mapping")
        .and_then(|m| m.as_object())
        .cloned()
        .unwrap_or_default();

    let mut ids: Vec<String> = mapping.keys().cloned().collect();
    ids.sort();

    let actual = conversacion
        .get("current_node")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let camino = camino_principal(&mapping, actual.as_deref());
    let en_camino: BTreeSet<String> = camino.iter().cloned().collect();

    let mut nodos: Vec<Value> = Vec::new();
    let mut con_mensaje = 0usize;
    let mut nulos = 0usize;
    let mut puntos_de_rama = 0usize;
    let mut alternativas = 0usize;

    for id in &ids {
        let nodo = match mapping.get(id.as_str()) {
            Some(n) => n,
            None => continue,
        };
        let padre = nodo
            .get("parent")
            .and_then(|p| p.as_str())
            .map(|s| s.to_string());
        let hijos: Vec<String> = nodo
            .get("children")
            .and_then(|c| c.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|c| c.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        if hijos.len() > 1 {
            puntos_de_rama += 1;
        }
        // A node is an ALTERNATIVE when its parent has more than one child
        // and it is not the one of the main path.
        let es_alternativa = match &padre {
            Some(p) => {
                let hermanos = mapping
                    .get(p.as_str())
                    .and_then(|n| n.get("children"))
                    .and_then(|c| c.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                hermanos > 1 && !en_camino.contains(id)
            }
            None => false,
        };
        if es_alternativa {
            alternativas += 1;
        }

        let mensaje = nodo.get("message").cloned().unwrap_or(Value::Null);
        let tiene = !mensaje.is_null();
        if tiene {
            con_mensaje += 1;
        } else {
            nulos += 1;
        }
        let rol = mensaje
            .get("author")
            .and_then(|a| a.get("role"))
            .and_then(|r| r.as_str())
            .map(|s| s.to_string());
        let ts = mensaje
            .get("create_time")
            .and_then(|t| t.as_f64())
            .unwrap_or(0.0);
        let tipo = mensaje
            .get("content")
            .and_then(|c| c.get("content_type"))
            .and_then(|t| t.as_str())
            .map(|s| s.to_string());
        let partes = mensaje
            .get("content")
            .and_then(|c| c.get("parts"))
            .cloned()
            .unwrap_or(Value::Array(Vec::new()));
        let meta_mensaje = mensaje.get("metadata").cloned().unwrap_or(Value::Null);
        let meta_contenido = mensaje
            .get("content")
            .and_then(|c| c.get("metadata"))
            .cloned()
            .unwrap_or(Value::Null);
        let estado = mensaje
            .get("status")
            .and_then(|s| s.as_str())
            .map(|s| s.to_string());

        nodos.push(json!({
            "id": id,
            "parent": padre,
            "children": hijos,
            "has_message": tiene,
            "message": mensaje,
            "role": rol,
            "create_time": ts,
            "content_type": tipo,
            "parts": partes,
            "attachments": adjuntos_de_mensaje(&mensaje),
            "metadata": meta_mensaje,
            "content_metadata": meta_contenido,
            "status": estado,
            "is_main_path": en_camino.contains(id),
            "is_alternative": es_alternativa,
        }));
    }

    json!({
        "id": conversacion.get("id").and_then(|v| v.as_str()).unwrap_or(""),
        "title": conversacion.get("title").and_then(|v| v.as_str()).unwrap_or(""),
        "create_time": conversacion.get("create_time").and_then(|v| v.as_f64()).unwrap_or(0.0),
        "update_time": conversacion.get("update_time").and_then(|v| v.as_f64()).unwrap_or(0.0),
        "current_node": actual,
        "default_model_slug": conversacion.get("default_model_slug").cloned().unwrap_or(Value::Null),
        "moderation_results": conversacion.get("moderation_results").cloned().unwrap_or(Value::Null),
        "root": camino.first().cloned().unwrap_or_default(),
        "main_path": camino,
        "stats": {
            "nodes": nodos.len(),
            "with_message": con_mensaje,
            "null_message": nulos,
            "branch_points": puntos_de_rama,
            "alternatives": alternativas,
        },
        "nodes": nodos,
    })
}

// / The attachments of one message, with the original object of the part.
///
// / MEASURED (2026-12-06): the parts of the content are NOT only text: an
/// image is an object with its `content_type` and its `asset_pointer`, and
// / the metadata of the content carries the name, the size and the type of
// /every file.  The normalizer of the web layer kept the descriptor and
// / dropped the object; here both are kept.
fn adjuntos_de_mensaje(mensaje: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let partes = mensaje
        .get("content")
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .cloned()
        .unwrap_or_default();
    let meta = mensaje
        .get("content")
        .and_then(|c| c.get("metadata"))
        .and_then(|m| m.get("attachments"))
        .and_then(|a| a.as_object())
        .cloned()
        .unwrap_or_default();
    for p in &partes {
        if p.is_string() {
            continue;
        }
        let tipo = p.get("content_type").and_then(|t| t.as_str()).unwrap_or("");
        if tipo.is_empty() || tipo == "text" {
            continue;
        }
        let puntero = p
            .get("asset_pointer")
            .and_then(|a| a.as_str())
            .unwrap_or("")
            .to_string();
        let info = meta.get(puntero.as_str());
        out.push(json!({
            "pointer": puntero,
            "content_type": tipo,
            "name": info.and_then(|i| i.get("file_name")).and_then(|n| n.as_str()).unwrap_or(""),
            "mime": info.and_then(|i| i.get("mime_type")).and_then(|m| m.as_str()).unwrap_or(""),
            "size": info.and_then(|i| i.get("file_size")).and_then(|s| s.as_i64()).unwrap_or(0),
            "part": p.clone(),
        }));
    }
    out
}

// / The main path of the messages: from the root to where the conversation is.
///
/// When the conversation says where it is (`current_node`), THAT is the truth
// / and the path is walked backwards through the parents.  Otherwise the path
// / follows the last child of every node.  Either way the path is DERIVED: the
// / truth is the set of edges, and the alternatives are kept beside it.
fn camino_principal(mapping: &Map<String, Value>, actual: Option<&str>) -> Vec<String> {
    if let Some(a) = actual {
        if mapping.contains_key(a) {
            let mut camino = vec![a.to_string()];
            let mut aqui = a.to_string();
            while let Some(p) = mapping
                .get(&aqui)
                .and_then(|n| n.get("parent"))
                .and_then(|p| p.as_str())
            {
                if camino.iter().any(|c| c == p) {
                    break;
                }
                camino.push(p.to_string());
                aqui = p.to_string();
            }
            camino.reverse();
            return camino;
        }
    }
    let raiz = mapping
        .iter()
        .find(|(_, n)| match n.get("parent").and_then(|p| p.as_str()) {
            Some(p) => !mapping.contains_key(p),
            None => true,
        })
        .map(|(k, _)| k.clone());
    let Some(mut aqui) = raiz else {
        return Vec::new();
    };
    let mut camino = vec![aqui.clone()];
    let mut vistas: BTreeSet<String> = BTreeSet::new();
    vistas.insert(aqui.clone());
    loop {
        let hijos: Vec<String> = mapping
            .get(&aqui)
            .and_then(|n| n.get("children"))
            .and_then(|c| c.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|c| c.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let Some(siguiente) = hijos.last() else {
            break;
        };
        if !vistas.insert(siguiente.clone()) {
            break;
        }
        camino.push(siguiente.clone());
        aqui = siguiente.clone();
    }
    camino
}

// -------------------------------------------------------------------------- //
// The derived formats
// -------------------------------------------------------------------------- //

// / The readable Markdown of a tree.
pub fn a_markdown(arbol: &Value) -> String {
    let mut out = String::new();
    let titulo = arbol.get("title").and_then(|t| t.as_str()).unwrap_or("");
    out.push_str(&format!("# {}\n\n", titulo));
    out.push_str(&format!(
        "- conversation: `{}`\n",
        arbol.get("id").and_then(|v| v.as_str()).unwrap_or("")
    ));
    let stats = arbol.get("stats").cloned().unwrap_or(Value::Null);
    out.push_str(&format!(
        "- nodes: {} (with message: {}, without message: {})\n",
        stats["nodes"], stats["with_message"], stats["null_message"]
    ));
    out.push_str(&format!(
        "- branch points: {}, alternative branches: {}\n\n",
        stats["branch_points"], stats["alternatives"]
    ));

    let nodos = arbol
        .get("nodes")
        .and_then(|n| n.as_array())
        .cloned()
        .unwrap_or_default();

    out.push_str("## Main path\n\n");
    for nodo in nodos
        .iter()
        .filter(|n| n["is_main_path"] == Value::Bool(true))
    {
        out.push_str(&encabezado(nodo));
        for parte in nodo["parts"].as_array().cloned().unwrap_or_default() {
            if let Some(t) = parte.as_str() {
                out.push_str(t);
                out.push_str("\n\n");
            } else {
                let nombre = parte
                    .get("asset_pointer")
                    .and_then(|p| p.as_str())
                    .unwrap_or("attachment");
                out.push_str(&format!("*[attachment: {}]*\n\n", nombre));
            }
        }
        let adjuntos = nodo["attachments"].as_array().cloned().unwrap_or_default();
        if !adjuntos.is_empty() {
            out.push_str("Attachments:\n\n");
            for a in &adjuntos {
                out.push_str(&format!(
                    "- `{}` ({}, {} bytes)\n",
                    a["name"].as_str().unwrap_or(""),
                    a["mime"].as_str().unwrap_or(""),
                    a["size"]
                ));
            }
            out.push('\n');
        }
    }

    let alternativas: Vec<&Value> = nodos
        .iter()
        .filter(|n| n["is_alternative"] == Value::Bool(true))
        .collect();
    if !alternativas.is_empty() {
        out.push_str("## Alternative branches\n\n");
        for nodo in alternativas {
            out.push_str(&format!(
                "- branch under `{}`: {}\n",
                nodo["parent"].as_str().unwrap_or(""),
                nodo["role"].as_str().unwrap_or("placeholder")
            ));
        }
    }
    out
}

fn encabezado(nodo: &Value) -> String {
    let rol = nodo["role"].as_str().unwrap_or("unknown");
    let ts = nodo["create_time"].as_f64().unwrap_or(0.0);
    let etiqueta = if nodo["has_message"] == Value::Bool(true) {
        rol.to_string()
    } else {
        format!("{} (no message)", rol)
    };
    format!("### {} ({})\n\n", etiqueta, ts)
}

// / The readable HTML of a tree.
pub fn a_html(arbol: &Value) -> String {
    let mut out = String::new();
    out.push_str("<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>");
    out.push_str(&escapar(
        arbol.get("title").and_then(|t| t.as_str()).unwrap_or(""),
    ));
    out.push_str("</title></head><body>\n<h1>");
    out.push_str(&escapar(
        arbol.get("title").and_then(|t| t.as_str()).unwrap_or(""),
    ));
    out.push_str("</h1>\n");
    let nodos = arbol
        .get("nodes")
        .and_then(|n| n.as_array())
        .cloned()
        .unwrap_or_default();
    for nodo in nodos
        .iter()
        .filter(|n| n["is_main_path"] == Value::Bool(true))
    {
        out.push_str(&format!(
            "<h2>{} <small>{}</small></h2>\n",
            escapar(nodo["role"].as_str().unwrap_or("unknown")),
            nodo["create_time"]
        ));
        for parte in nodo["parts"].as_array().cloned().unwrap_or_default() {
            if let Some(t) = parte.as_str() {
                out.push_str(&format!("<p>{}</p>\n", escapar(t)));
            }
        }
    }
    out.push_str("</body></html>\n");
    out
}

fn escapar(texto: &str) -> String {
    texto
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// -------------------------------------------------------------------------- //
// The archive
// -------------------------------------------------------------------------- //

// / Archives the conversations of ChatGPT with the given transport.
///
// / The transport and the session are parameters: the tests drive the archive
/// with a fake transport (no network) and the daemon uses the `curl` of the
// / device and the harvested session.
pub fn archivar(opts: &Opciones, transporte: &dyn Transporte, sesion: Option<&Sesion>) -> Value {
    let inicio = Instant::now();
    let Some(sesion) = sesion else {
        return json!({
            "ok": false,
            "status": "error",
            "error": "there is no harvested session for chatgpt",
            "conversations": 0,
            "elapsed_ms": 0,
        });
    };
    let dir = opts.out.clone();
    for d in [
        dir_indice(&dir),
        dir_conversaciones(&dir),
        dir_arbol(&dir),
        dir_adjuntos(&dir),
        dir_derivados(&dir),
    ] {
        if let Err(e) = fs::create_dir_all(&d) {
            return json!({
                "ok": false,
                "status": "error",
                "error": format!("{}: {}", d.display(), e),
                "conversations": 0,
                "elapsed_ms": 0,
            });
        }
    }

    // 1. The list of conversations (the raw pages are written before they
    // are parsed, and they are part of the archive).
    let (items, error) = listar(&dir, transporte, sesion);
    if let Some(e) = error {
        return json!({
            "ok": false,
            "status": "error",
            "error": e,
            "conversations": 0,
            "elapsed_ms": inicio.elapsed().as_millis() as u64,
        });
    }

    // 2. The journal of the archive: the exact summary.
    let diario = if opts.reanudar {
        leer_diario(&dir)
    } else {
        BTreeMap::new()
    };

    // 3. The conversations, with a bounded pool of threads.
    let cola = Mutex::new(
        items
            .into_iter()
            .take(if opts.limite == 0 {
                usize::MAX
            } else {
                opts.limite
            })
            .collect::<Vec<Value>>(),
    );
    let filas = Mutex::new(Vec::<Value>::new());
    let candado_diario = Mutex::new(());
    let hilos = opts.hilos.clamp(1, 16);
    std::thread::scope(|s| {
        for _ in 0..hilos {
            s.spawn(|| loop {
                let siguiente = { bloquear(&cola).pop() };
                let Some(item) = siguiente else {
                    break;
                };
                let fila = archivar_una(&item, opts, transporte, sesion, &diario);
                {
                    let _guardia = bloquear(&candado_diario);
                    let _ = escribir_diario(&dir, &fila);
                }
                bloquear(&filas).push(fila);
            });
        }
    });

    let mut filas = bloquear(&filas);
    filas.sort_by(|a, b| {
        a["id"]
            .as_str()
            .unwrap_or("")
            .cmp(b["id"].as_str().unwrap_or(""))
    });

    // 4. The manifest and its hash.
    let (sha_manifiesto, bytes_manifiesto) = match escribir_manifiesto(&dir, &filas) {
        Ok(v) => v,
        Err(e) => {
            return json!({
                "ok": false,
                "status": "error",
                "error": e,
                "conversations": filas.len(),
                "elapsed_ms": inicio.elapsed().as_millis() as u64,
            })
        }
    };

    let nuevas = filas.iter().filter(|f| f["status"] == json!("ok")).count();
    let reutilizadas = filas.iter().filter(|f| f["reused"] == json!(true)).count();
    let errores: Vec<Value> = filas
        .iter()
        .filter(|f| f["status"] != json!("ok"))
        .cloned()
        .collect();
    let adjuntos = filas
        .iter()
        .map(|f| f["attachments"].as_array().map(|a| a.len()).unwrap_or(0))
        .sum::<usize>();
    let adjuntos_ok = filas
        .iter()
        .flat_map(|f| f["attachments"].as_array().cloned().unwrap_or_default())
        .filter(|a| a["status"] == json!("ok"))
        .count();

    json!({
        "ok": errores.is_empty(),
        "status": if errores.is_empty() { "ok" } else { "partial" },
        "service": SERVICIO,
        "source": ORIGEN,
        "archive": dir.to_string_lossy(),
        "conversations": filas.len(),
        "archived": nuevas,
        "reused": reutilizadas,
        "attachments": adjuntos,
        "attachments_ok": adjuntos_ok,
        "nodes": filas
            .iter()
            .map(|f| f["nodes"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        "branches": filas
            .iter()
            .map(|f| f["branches"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        "raw_bytes": filas
            .iter()
            .map(|f| f["raw_bytes"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        "manifest_sha256": sha_manifiesto,
        "manifest_bytes": bytes_manifiesto,
        "errors": errores,
        "elapsed_ms": inicio.elapsed().as_millis() as u64,
    })
}

// / Archives the conversations with the transport of the device.
pub fn archivar_real(opts: &Opciones) -> Value {
    let transporte = TransporteCurl {
        timeout_ms: opts.timeout_ms,
    };
    let sesion = sesion_cosechada();
    archivar(opts, &transporte, sesion.as_ref())
}

// / The list of the conversations of the account.
fn listar(
    dir: &Path,
    transporte: &dyn Transporte,
    sesion: &Sesion,
) -> (Vec<Value>, Option<String>) {
    let mut items: Vec<Value> = Vec::new();
    let mut offset = 0usize;
    let mut paginas = 0usize;
    let max_paginas = crate::effective_config::forense::chatgpt_max_paginas() as usize;
    let limite_pagina = crate::effective_config::forense::chatgpt_page_limit() as usize;
    while paginas < max_paginas {
        let url = format!("{}?offset={}&limit={}", LISTADO, offset, limite_pagina);
        let destino = dir_indice(dir).join(format!("{:08}.json", offset));
        let status = match transporte.descargar(&url, &sesion.cookie, &sesion.bearer, &destino) {
            Ok(s) => s,
            Err(e) => {
                return (
                    Vec::new(),
                    Some(format!("the list of conversations failed: {}", e)),
                )
            }
        };
        if status != 200 {
            return (Vec::new(), Some(format!("HTTP {} in {}", status, url)));
        }
        let bytes = match fs::read(&destino) {
            Ok(b) => b,
            Err(e) => return (Vec::new(), Some(e.to_string())),
        };
        let valor: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(e) => {
                return (
                    Vec::new(),
                    Some(format!("the answer of the list is not JSON: {}", e)),
                )
            }
        };
        let total = valor.get("total").and_then(|t| t.as_i64()).unwrap_or(0);
        let lista = valor
            .get("items")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default();
        if lista.is_empty() {
            break;
        }
        let cuantos = lista.len();
        items.extend(lista);
        offset += cuantos;
        paginas += 1;
        if total > 0 && offset as i64 >= total {
            break;
        }
    }
    (items, None)
}

// / Archives ONE conversation: the raw bytes, the tree, the derived formats and
// /the attachments.
fn archivar_una(
    item: &Value,
    opts: &Opciones,
    transporte: &dyn Transporte,
    sesion: &Sesion,
    diario: &BTreeMap<String, Value>,
) -> Value {
    let id = item
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let titulo = item
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let update_time = item
        .get("update_time")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    if id.is_empty() {
        return json!({
            "id": "",
            "status": "error",
            "errors": [{"error": "the conversation has no id"}],
        });
    }
    // The exact summary: the conversation is already in the archive with the
    // same update_time AND the same bytes on disk.
    if opts.reanudar {
        if let Some(prev) = diario.get(&id) {
            let mismo = prev.get("update_time").and_then(|v| v.as_f64()) == Some(update_time);
            let ok_previo = prev.get("status").and_then(|s| s.as_str()) == Some("ok");
            if mismo && ok_previo {
                let ruta_previa = prev.get("raw_path").and_then(|v| v.as_str()).unwrap_or("");
                let guardado = prev
                    .get("stored_sha256")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let previa = opts.out.join(ruta_previa);
                if let Some(actual) = sha256_archivo(&previa) {
                    if actual == guardado {
                        let mut fila = prev.clone();
                        fila["reused"] = json!(true);
                        return fila;
                    }
                }
            }
        }
    }

    let url = format!("{}/{}", CONVERSACION, id);
    // The body lands in a TEMPORARY file: the transport writes the bytes
    // verbatim, and only then they are stored (compressed) with their hash.
    let bruto = dir_conversaciones(&opts.out).join(format!(".{}.body", id));
    let status = match transporte.descargar(&url, &sesion.cookie, &sesion.bearer, &bruto) {
        Ok(s) => s,
        Err(e) => {
            let _ = fs::remove_file(&bruto);
            return json!({
                "id": id,
                "title": titulo,
                "update_time": update_time,
                "status": "error",
                "errors": [{"error": e, "url": url}],
            });
        }
    };
    if status != 200 {
        let _ = fs::remove_file(&bruto);
        return json!({
            "id": id,
            "title": titulo,
            "update_time": update_time,
            "status": "error",
            "errors": [{
                "error": format!("HTTP {} in {}", status, url),
                "http_status": status,
                "url": url,
            }],
        });
    }

    let bytes = match fs::read(&bruto) {
        Ok(b) => b,
        Err(e) => {
            let _ = fs::remove_file(&bruto);
            return json!({
                "id": id,
                "title": titulo,
                "update_time": update_time,
                "status": "error",
                "errors": [{"error": e.to_string(), "url": url}],
            });
        }
    };
    let _ = fs::remove_file(&bruto);
    // The raw bytes are stored (compressed when it helps) and their hash is
    // computed BEFORE anything is derived from them.
    let (ruta_rel, sha, bytes_original, sha_stored, bytes_stored, compresion) =
        match guardar_crud(&opts.out, &bytes, &id, opts.compresion_nivel) {
            Ok(v) => v,
            Err(e) => {
                return json!({
                    "id": id,
                    "title": titulo,
                    "update_time": update_time,
                    "status": "error",
                    "errors": [{"error": e, "url": url}],
                });
            }
        };
    let valor: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => {
            return json!({
                "id": id,
                "title": titulo,
                "update_time": update_time,
                "raw_path": format!("raw/conversations/{}.json", id),
                "raw_sha256": sha,
                "raw_bytes": bytes.len(),
                "status": "error",
                "errors": [{
                    "error": format!("the answer of the conversation is not JSON: {}", e),
                    "url": url,
                }],
            })
        }
    };

    // The tree: the raw answer is the truth, the tree is its index.
    let arbol = construir_arbol(&valor);
    let texto_arbol = serde_json::to_string_pretty(&arbol).unwrap_or_default();
    let _ = escribir_atomico(
        &dir_arbol(&opts.out).join(format!("{}.json", id)),
        texto_arbol.as_bytes(),
    );
    let _ = escribir_atomico(
        &dir_derivados(&opts.out).join(format!("{}.md", id)),
        a_markdown(&arbol).as_bytes(),
    );
    let _ = escribir_atomico(
        &dir_derivados(&opts.out).join(format!("{}.html", id)),
        a_html(&arbol).as_bytes(),
    );

    // The attachments.
    let mut adjuntos: Vec<Value> = Vec::new();
    if opts.adjuntos {
        let nodos = arbol
            .get("nodes")
            .and_then(|n| n.as_array())
            .cloned()
            .unwrap_or_default();
        for nodo in &nodos {
            for adjunto in nodo["attachments"].as_array().cloned().unwrap_or_default() {
                let fila = descargar_adjunto(
                    &adjunto,
                    transporte,
                    sesion,
                    &dir_adjuntos(&opts.out),
                    opts.max_attachment_bytes,
                );
                adjuntos.push(fila);
            }
        }
    }

    let stats = arbol.get("stats").cloned().unwrap_or(Value::Null);
    json!({
        "id": id,
        "title": titulo,
        "update_time": update_time,
        "raw_path": ruta_rel,
        "raw_sha256": sha,
        "raw_bytes": bytes_original,
        "stored_sha256": sha_stored,
        "stored_bytes": bytes_stored,
        "compression": compresion,
        "tree_path": format!("tree/{}.json", id),
        "derived": [format!("derived/{}.md", id), format!("derived/{}.html", id)],
        "nodes": stats["nodes"].clone(),
        "branches": stats["alternatives"].clone(),
        "attachments": adjuntos,
        "status": "ok",
        "reused": false,
    })
}

// / The URLs where an attachment may live.
///
// / NOT VERIFIED: the exact URL of a file of the web was not measured against
// / a live session (the archiver had no account).  The two candidates are tried
// / in that order and the one that answered 200 is recorded in the manifest, so
// / the archive says WHERE every byte came from.
fn urls_de_adjunto(puntero: &str) -> Vec<String> {
    if puntero.starts_with("http://") || puntero.starts_with("https://") {
        return vec![puntero.to_string()];
    }
    let id = puntero.strip_prefix("file-service://").unwrap_or(puntero);
    let id = id.trim_start_matches('/');
    vec![
        format!("https://chatgpt.com/backend-api/files/{}/download", id),
        format!("https://files.oaiusercontent.com/{}", id),
    ]
}

// / The cap of the decompressed bytes of one stored file.
const TOPE_DESCOMPRESION: usize = 256 * 1024 * 1024;

// / Stores the raw body of a conversation and returns its proof.
///
// / The bytes are stored COMPRESSED (zstd, the level of the knob) when that
// / helps, and plain when it does not.  The hash of the ORIGINAL bytes is what
// / goes to the manifest: the archive can always give back the exact bytes
// / that the server sent, and the hash proves it.
///
// / Returns (relative path, sha256 of the original bytes, original size,
// / sha256 of the stored file, stored size, compression).
fn guardar_crud(
    dir: &Path,
    bytes: &[u8],
    id: &str,
    nivel: i32,
) -> Result<(String, String, u64, String, u64, String), String> {
    let sha = sha256_hex(bytes);
    let total = bytes.len() as u64;
    let sha_stored = sha.clone();
    let comprimido = crate::zstd::comprimir(bytes, nivel).ok();
    match comprimido {
        Some(c) if c.len() < bytes.len() => {
            let ruta = dir_conversaciones(dir).join(format!("{}.json.zst", id));
            escribir_atomico(&ruta, &c)?;
            Ok((
                format!("raw/conversations/{}.json.zst", id),
                sha,
                total,
                sha256_hex(&c),
                c.len() as u64,
                format!("zstd-{}", nivel),
            ))
        }
        _ => {
            let ruta = dir_conversaciones(dir).join(format!("{}.json", id));
            escribir_atomico(&ruta, bytes)?;
            Ok((
                format!("raw/conversations/{}.json", id),
                sha,
                total,
                sha_stored,
                total,
                "none".to_string(),
            ))
        }
    }
}

// / Reads the ORIGINAL bytes of a stored raw file (decompressing it if it was
/// stored compressed).
fn leer_crud(dir: &Path, ruta_rel: &str) -> Result<Vec<u8>, String> {
    let bytes = fs::read(dir.join(ruta_rel)).map_err(|e| format!("{}: {}", ruta_rel, e))?;
    if ruta_rel.ends_with(".zst") {
        crate::zstd::descomprimir(&bytes, TOPE_DESCOMPRESION)
    } else {
        Ok(bytes)
    }
}

// / Downloads ONE attachment and records where it came from.
fn descargar_adjunto(
    adjunto: &Value,
    transporte: &dyn Transporte,
    sesion: &Sesion,
    dir: &Path,
    max_bytes: u64,
) -> Value {
    let puntero = adjunto
        .get("pointer")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let nombre = nombre_seguro(
        adjunto
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("file"),
    );
    let mut intentos: Vec<Value> = Vec::new();
    for url in urls_de_adjunto(&puntero) {
        // MEASURED (2026-12-06, CI): the temporary carried ONLY the hash of the
        // URL => dos conversaciones con el MISMO adjunto (o dos hilos con la
        // same URL) shared the temporary one: one renamed it and the other
        // encontraba el fichero vanished => hash vacio y `&hash[..16]` fuera
        // range (panic).  The temporary now has a UNICO suffix.
        let temporal = dir.join(format!(
            ".tmp-{}-{}",
            &sha256_hex(url.as_bytes())[..16],
            sufijo_unico()
        ));
        match transporte.descargar(&url, &sesion.cookie, &sesion.bearer, &temporal) {
            Ok(200) => {
                let bytes = fs::metadata(&temporal).map(|m| m.len()).unwrap_or(0);
                if max_bytes > 0 && bytes > max_bytes {
                    let _ = fs::remove_file(&temporal);
                    intentos.push(json!({
                        "url": url,
                        "http_status": 200,
                        "error": format!("the attachment is bigger than the cap of {} bytes", max_bytes),
                    }));
                    continue;
                }
                let hash = sha256_archivo(&temporal).unwrap_or_default();
                if hash.len() < 16 {
                    // MEASURED (2026-12-06, CI): a file that cannot be read
                    // It is a MISTAKE with its reason, never a panic due to a power outage
                    // chain.
                    let _ = fs::remove_file(&temporal);
                    intentos.push(json!({
                        "url": url,
                        "http_status": 200,
                        "error": "the attachment could not be read",
                    }));
                    continue;
                }
                let destino = dir.join(format!("{}__{}", &hash[..16], nombre));
                if fs::rename(&temporal, &destino).is_err() {
                    let _ = fs::remove_file(&temporal);
                    intentos.push(json!({
                        "url": url,
                        "http_status": 200,
                        "error": "the attachment could not be stored",
                    }));
                    continue;
                }
                return json!({
                    "pointer": puntero,
                    "name": nombre,
                    "mime": adjunto.get("mime").and_then(|v| v.as_str()).unwrap_or(""),
                    "declared_size": adjunto.get("size").and_then(|v| v.as_i64()).unwrap_or(0),
                    "bytes": bytes,
                    "sha256": hash,
                    "local_path": format!("attachments/{}__{}", &hash[..16], nombre),
                    "source_url": url,
                    "status": "ok",
                });
            }
            Ok(status) => {
                let _ = fs::remove_file(&temporal);
                intentos.push(json!({"url": url, "http_status": status}));
            }
            Err(e) => {
                let _ = fs::remove_file(&temporal);
                intentos.push(json!({"url": url, "error": e}));
            }
        }
    }
    json!({
        "pointer": puntero,
        "name": nombre,
        "status": "error",
        "attempts": intentos,
    })
}

// --------------------------------------------------------------------------
// The manifest and the journal
// --------------------------------------------------------------------------

// / Writes the manifest of the archive and its hash.
fn escribir_manifiesto(dir: &Path, filas: &[Value]) -> Result<(String, u64), String> {
    let manifiesto = json!({
        "version": 1,
        "service": SERVICIO,
        "source": ORIGEN,
        "generated_at": ahora(),
        "conversations": filas,
    });
    let texto = serde_json::to_string_pretty(&manifiesto).map_err(|e| e.to_string())?;
    let bytes = texto.as_bytes();
    escribir_atomico(&ruta_manifiesto(dir), bytes)?;
    let sha = sha256_hex(bytes);
    escribir_atomico(
        &ruta_manifiesto_sha(dir),
        format!("{}  manifest.json\n", sha).as_bytes(),
    )?;
    Ok((sha, bytes.len() as u64))
}

fn leer_manifiesto(dir: &Path) -> Option<Value> {
    let texto = fs::read_to_string(ruta_manifiesto(dir)).ok()?;
    serde_json::from_str::<Value>(&texto).ok()
}

// / The journal of the archive: one line per finished conversation.
fn leer_diario(dir: &Path) -> BTreeMap<String, Value> {
    let mut out: BTreeMap<String, Value> = BTreeMap::new();
    let Ok(texto) = fs::read_to_string(ruta_diario(dir)) else {
        return out;
    };
    for linea in texto.lines() {
        let Ok(v) = serde_json::from_str::<Value>(linea) else {
            continue;
        };
        let Some(id) = v.get("id").and_then(|i| i.as_str()) else {
            continue;
        };
        out.insert(id.to_string(), v);
    }
    out
}

fn escribir_diario(dir: &Path, fila: &Value) -> Result<(), String> {
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(ruta_diario(dir))
        .map_err(|e| format!("{}: {}", ruta_diario(dir).display(), e))?;
    let mut linea = fila.clone();
    linea["ts"] = json!(ahora());
    let texto = serde_json::to_string(&linea).map_err(|e| e.to_string())?;
    writeln!(f, "{}", texto).map_err(|e| e.to_string())
}

// --------------------------------------------------------------------------
// The verification, the reindex and the reports
// --------------------------------------------------------------------------

// / Recomputes the hashes of the archive and compares them with the manifest.
///
// / This is the PROOF of the archive: a file that was changed after it was
// / archived does not match its hash, and the report names it.
pub fn verificar(dir: &Path) -> Value {
    let Some(manifiesto) = leer_manifiesto(dir) else {
        return json!({
            "ok": false,
            "status": "error",
            "error": "there is no manifest in the archive",
            "conversations": 0,
            "bad": [],
        });
    };
    let filas = manifiesto
        .get("conversations")
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    let mut buenos = 0u64;
    let mut malos: Vec<Value> = Vec::new();
    for fila in &filas {
        let id = fila.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let ruta_rel = fila.get("raw_path").and_then(|v| v.as_str()).unwrap_or("");
        let esperado = fila
            .get("raw_sha256")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        // The stored file is checked against its own hash, and the ORIGINAL
        // bytes are checked against the hash of the manifest: a compressed
        // file is decompressed and hashed too.
        let almacenado = fila
            .get("stored_sha256")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let almacenado = if almacenado.is_empty() {
            esperado
        } else {
            almacenado
        };
        match sha256_archivo(&dir.join(ruta_rel)) {
            Some(sha) if sha == almacenado => {}
            Some(sha) => malos.push(json!({
                "id": id,
                "file": ruta_rel,
                "expected": almacenado,
                "got": sha,
            })),
            None => malos.push(json!({
                "id": id,
                "file": ruta_rel,
                "expected": almacenado,
                "got": Value::Null,
                "error": "the file is missing",
            })),
        }
        match leer_crud(dir, ruta_rel) {
            Ok(original) => {
                let sha_original = sha256_hex(&original);
                if sha_original == esperado {
                    buenos += 1;
                } else {
                    malos.push(json!({
                        "id": id,
                        "file": ruta_rel,
                        "expected": esperado,
                        "got": sha_original,
                        "error": "the stored bytes are not the archived ones",
                    }));
                }
            }
            Err(e) => malos.push(json!({
                "id": id,
                "file": ruta_rel,
                "expected": esperado,
                "got": Value::Null,
                "error": e,
            })),
        }
        for adjunto in fila["attachments"].as_array().cloned().unwrap_or_default() {
            if adjunto["status"] != json!("ok") {
                continue;
            }
            let rel = adjunto
                .get("local_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let esperado = adjunto.get("sha256").and_then(|v| v.as_str()).unwrap_or("");
            match sha256_archivo(&dir.join(rel)) {
                Some(sha) if sha == esperado => {}
                Some(sha) => malos.push(json!({
                    "id": id,
                    "file": rel,
                    "expected": esperado,
                    "got": sha,
                })),
                None => malos.push(json!({
                    "id": id,
                    "file": rel,
                    "expected": esperado,
                    "got": Value::Null,
                    "error": "the file is missing",
                })),
            }
        }
    }
    let sha_manifiesto = sha256_archivo(&ruta_manifiesto(dir)).unwrap_or_default();
    let esperado_manifiesto = fs::read_to_string(ruta_manifiesto_sha(dir))
        .unwrap_or_default()
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_string();
    let manifiesto_ok = !esperado_manifiesto.is_empty() && esperado_manifiesto == sha_manifiesto;
    json!({
        "ok": malos.is_empty() && manifiesto_ok,
        "status": if malos.is_empty() && manifiesto_ok { "ok" } else { "error" },
        "conversations": filas.len(),
        "verified": buenos,
        "bad": malos,
        "manifest_sha256": sha_manifiesto,
        "manifest_sha256_expected": esperado_manifiesto,
        "manifest_sha256_ok": manifiesto_ok,
    })
}

// / Rebuilds the manifest (and the trees) from the raw files of the archive.
///
// / It is the tool of the RECOVERY: when the manifest is lost, the truth is in
// / the raw files, and the index can be rebuilt from them.
pub fn indexar(dir: &Path) -> Value {
    let dir_conv = dir_conversaciones(dir);
    let mut filas: Vec<Value> = Vec::new();
    let mut errores: Vec<Value> = Vec::new();
    let entradas = match fs::read_dir(&dir_conv) {
        Ok(e) => e,
        Err(e) => {
            return json!({
                "ok": false,
                "status": "error",
                "error": format!("{}: {}", dir_conv.display(), e),
                "conversations": 0,
            })
        }
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        let nombre = entrada.file_name().to_string_lossy().to_string();
        if !(nombre.ends_with(".json") || nombre.ends_with(".json.zst")) {
            continue;
        }
        let id = nombre
            .trim_end_matches(".zst")
            .trim_end_matches(".json")
            .to_string();
        let ruta_rel = format!("raw/conversations/{}", nombre);
        let bytes = match leer_crud(dir, &ruta_rel) {
            Ok(b) => b,
            Err(e) => {
                errores.push(json!({"id": id, "error": e}));
                continue;
            }
        };
        let sha = sha256_hex(&bytes);
        let sha_stored = sha256_archivo(&ruta).unwrap_or_default();
        let bytes_stored = fs::metadata(&ruta).map(|m| m.len()).unwrap_or(0);
        let valor: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(e) => {
                errores.push(json!({
                    "id": id,
                    "error": format!("the raw file is not JSON: {}", e),
                }));
                continue;
            }
        };
        let arbol = construir_arbol(&valor);
        let texto = serde_json::to_string_pretty(&arbol).unwrap_or_default();
        let _ = escribir_atomico(
            &dir_arbol(dir).join(format!("{}.json", id)),
            texto.as_bytes(),
        );
        let stats = arbol.get("stats").cloned().unwrap_or(Value::Null);
        let adjuntos: Vec<Value> = arbol
            .get("nodes")
            .and_then(|n| n.as_array())
            .cloned()
            .unwrap_or_default()
            .iter()
            .flat_map(|n| n["attachments"].as_array().cloned().unwrap_or_default())
            .map(|a| {
                json!({
                    "pointer": a["pointer"].clone(),
                    "name": a["name"].clone(),
                    "mime": a["mime"].clone(),
                    "status": "unknown",
                    "note": "the reindex cannot know where the file was stored",
                })
            })
            .collect();
        filas.push(json!({
            "id": id,
            "title": arbol["title"].clone(),
            "update_time": arbol["update_time"].clone(),
            "raw_path": ruta_rel,
            "raw_sha256": sha,
            "raw_bytes": bytes.len(),
            "stored_sha256": sha_stored,
            "stored_bytes": bytes_stored,
            "compression": if ruta_rel.ends_with(".zst") { "zstd" } else { "none" },
            "tree_path": format!("tree/{}.json", id),
            "nodes": stats["nodes"].clone(),
            "branches": stats["alternatives"].clone(),
            "attachments": adjuntos,
            "status": "ok",
        }));
    }
    filas.sort_by(|a, b| {
        a["id"]
            .as_str()
            .unwrap_or("")
            .cmp(b["id"].as_str().unwrap_or(""))
    });
    let (sha_manifiesto, bytes_manifiesto) = match escribir_manifiesto(dir, &filas) {
        Ok(v) => v,
        Err(e) => {
            return json!({
                "ok": false,
                "status": "error",
                "error": e,
                "conversations": filas.len(),
            })
        }
    };
    json!({
        "ok": errores.is_empty(),
        "status": if errores.is_empty() { "ok" } else { "partial" },
        "conversations": filas.len(),
        "nodes": filas
            .iter()
            .map(|f| f["nodes"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        "branches": filas
            .iter()
            .map(|f| f["branches"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        "manifest_sha256": sha_manifiesto,
        "manifest_bytes": bytes_manifiesto,
        "errors": errores,
    })
}

// / The summary of the archive, in the wanted format.
pub fn informe(dir: &Path, formato: &str) -> Value {
    let manifiesto = leer_manifiesto(dir);
    let filas = manifiesto
        .as_ref()
        .and_then(|m| m.get("conversations"))
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    let nodos: u64 = filas.iter().map(|f| f["nodes"].as_u64().unwrap_or(0)).sum();
    let ramas: u64 = filas
        .iter()
        .map(|f| f["branches"].as_u64().unwrap_or(0))
        .sum();
    let adjuntos: usize = filas
        .iter()
        .map(|f| f["attachments"].as_array().map(|a| a.len()).unwrap_or(0))
        .sum();
    let bytes: u64 = filas
        .iter()
        .map(|f| f["raw_bytes"].as_u64().unwrap_or(0))
        .sum();
    let resumen = json!({
        "service": SERVICIO,
        "source": ORIGEN,
        "archive": dir.to_string_lossy(),
        "conversations": filas.len(),
        "nodes": nodos,
        "branches": ramas,
        "attachments": adjuntos,
        "raw_bytes": bytes,
        "generated_at": manifiesto
            .as_ref()
            .and_then(|m| m.get("generated_at"))
            .cloned()
            .unwrap_or(Value::Null),
    });
    let texto = match formato {
        "html" => format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>chatgpt archive</title></head><body><h1>chatgpt archive</h1><ul><li>conversations: {}</li><li>nodes: {}</li><li>alternative branches: {}</li><li>attachments: {}</li><li>raw bytes: {}</li></ul></body></html>\n",
            filas.len(), nodos, ramas, adjuntos, bytes
        ),
        "md" => format!(
            "# chatgpt archive\n\n- conversations: {}\n- nodes: {}\n- alternative branches: {}\n- attachments: {}\n- raw bytes: {}\n",
            filas.len(), nodos, ramas, adjuntos, bytes
        ),
        _ => String::new(),
    };
    let mut out = resumen;
    out["format"] = json!(formato);
    out["text"] = json!(texto);
    out
}

// / The state of the archive: the journal and the counts.
pub fn estado(dir: &Path) -> Value {
    let diario = leer_diario(dir);
    let ok = diario
        .values()
        .filter(|f| f.get("status").and_then(|s| s.as_str()) == Some("ok"))
        .count();
    let errores = diario.len() - ok;
    let ultimo = diario
        .values()
        .filter_map(|f| f.get("update_time").and_then(|v| v.as_f64()))
        .fold(0.0f64, f64::max);
    json!({
        "service": SERVICIO,
        "archive": dir.to_string_lossy(),
        "journal": ruta_diario(dir).to_string_lossy(),
        "conversations": diario.len(),
        "archived": ok,
        "errors": errores,
        "last_update_time": ultimo,
        "has_manifest": ruta_manifiesto(dir).exists(),
    })
}

// --------------------------------------------------------------------------
// The tests of the module
// --------------------------------------------------------------------------

# [cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // / A conversation with the shapes that the normalizer loses: a node
    // / without a message, a node with two children (an alternative branch),
    // / a non textual part with its metadata and a tool role.
    fn fixture() -> Value {
        json!({
            "title": "forensic test",
            "create_time": 1700000000.0,
            "update_time": 1700000100.0,
            "current_node": "n4",
            "default_model_slug": "gpt-4o",
            "mapping": {
                "n1": {
                    "id": "n1",
                    "message": {
                        "id": "m1",
                        "author": {"role": "user", "name": null},
                        "create_time": 1700000000.0,
                        "content": {
                            "content_type": "text",
                            "parts": ["hello"],
                            "metadata": {}
                        },
                        "status": "finished_successfully",
                        "metadata": {"model_slug": "gpt-4o", "is_visually_hidden_from_conversation": false}
                    },
                    "parent": null,
                    "children": ["n2", "n3"]
                },
                "n2": {
                    "id": "n2",
                    "message": {
                        "id": "m2",
                        "author": {"role": "assistant"},
                        "create_time": 1700000010.0,
                        "content": {
                            "content_type": "text",
                            "parts": ["first answer"],
                            "metadata": {}
                        },
                        "status": "finished_successfully",
                        "metadata": {"model_slug": "gpt-4o", "request_id": "req-1"}
                    },
                    "parent": "n1",
                    "children": ["n4"]
                },
                "n3": {
                    "id": "n3",
                    "message": {
                        "id": "m3",
                        "author": {"role": "assistant"},
                        "create_time": 1700000005.0,
                        "content": {
                            "content_type": "text",
                            "parts": ["the alternative answer"],
                            "metadata": {}
                        },
                        "status": "finished_successfully"
                    },
                    "parent": "n1",
                    "children": []
                },
                "n4": {
                    "id": "n4",
                    "message": {
                        "id": "m4",
                        "author": {"role": "tool"},
                        "create_time": 1700000020.0,
                        "content": {
                            "content_type": "multimodal_text",
                            "parts": [
                                {"content_type": "image_asset_pointer", "asset_pointer": "file-service://file-ABC"},
                                "and the text"
                            ],
                            "metadata": {
                                "attachments": {
                                    "file-service://file-ABC": {
                                        "file_name": "photo.png",
                                        "mime_type": "image/png",
                                        "file_size": 1234
                                    }
                                }
                            }
                        },
                        "status": "finished_successfully",
                        "metadata": {"model_slug": "gpt-4o", "is_visually_hidden_from_conversation": false}
                    },
                    "parent": "n2",
                    "children": []
                },
                "n5": {
                    "id": "n5",
                    "message": null,
                    "parent": "n4",
                    "children": []
                }
            }
        })
    }

    # [test]
    fn el_arbol_conserva_los_nodos_sin_mensaje() {
        let arbol = construir_arbol(&fixture());
        let nulos = arbol["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["has_message"] == json!(false))
            .count();
        assert_eq!(nulos, 1, "the node without a message must be kept");
        assert_eq!(arbol["stats"]["null_message"], 1);
    }

    # [test]
    fn el_arbol_conserva_las_ramas_alternativas() {
        let arbol = construir_arbol(&fixture());
        assert_eq!(arbol["stats"]["branch_points"], 1, "n1 has two children");
        assert_eq!(arbol["stats"]["alternatives"], 1, "n3 is the alternative");
        let alternativa = arbol["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == json!("n3"))
            .unwrap();
        assert_eq!(alternativa["is_alternative"], json!(true));
        assert_eq!(alternativa["parent"], json!("n1"));
    }

    # [test]
    fn el_arbol_conserva_el_camino_principal_hasta_el_nodo_actual() {
        let arbol = construir_arbol(&fixture());
        assert_eq!(arbol["main_path"], json!(["n1", "n2", "n4"]));
    }

    # [test]
    fn el_arbol_conserva_el_objeto_de_la_parte_y_el_metadata() {
        let arbol = construir_arbol(&fixture());
        let nodo = arbol["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == json!("n4"))
            .unwrap();
        let partes = nodo["parts"].as_array().unwrap();
        assert_eq!(partes.len(), 2);
        // The part is the ORIGINAL object, not a descriptor.
        assert_eq!(partes[0]["asset_pointer"], json!("file-service://file-ABC"));
        assert_eq!(partes[0]["content_type"], json!("image_asset_pointer"));
        // The metadata of the content is not lost.
        assert_eq!(
            nodo["content_metadata"]["attachments"]["file-service://file-ABC"]["file_name"],
            json!("photo.png")
        );
        // The metadata of the message is not lost either.
        assert_eq!(nodo["metadata"]["model_slug"], json!("gpt-4o"));
        // The attachment carries the object of the part.
        let adjunto = &nodo["attachments"].as_array().unwrap()[0];
        assert_eq!(adjunto["name"], json!("photo.png"));
        assert_eq!(adjunto["mime"], json!("image/png"));
        assert_eq!(adjunto["size"], json!(1234));
        assert_eq!(
            adjunto["part"]["asset_pointer"],
            json!("file-service://file-ABC")
        );
    }

    # [test]
    fn el_arbol_no_filtra_los_roles_del_sistema() {
        let arbol = construir_arbol(&fixture());
        let roles: Vec<&str> = arbol["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| n["role"].as_str())
            .collect();
        assert!(roles.contains(&"tool"), "the tool role must be kept");
    }

    # [test]
    fn el_markdown_derivable_muestra_el_camino_y_las_ramas() {
        let arbol = construir_arbol(&fixture());
        let md = a_markdown(&arbol);
        assert!(md.contains("hello"));
        assert!(md.contains("first answer"));
        assert!(md.contains("Alternative branches"));
        assert!(md.contains("photo.png"));
    }

    # [test]
    fn el_nombre_seguro_no_puede_salir_del_directorio() {
        let nombre = nombre_seguro("../../etc/passwd");
        assert!(!nombre.contains('/'));
        assert!(!nombre.contains(".."));
        assert!(nombre.ends_with("passwd"));
        assert_eq!(nombre_seguro(""), "file");
        assert_eq!(nombre_seguro("..."), "file");
    }

    # [test]
    fn el_sha256_es_el_de_una_fuente_conocida() {
        // The SHA-256 of the empty string.
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
