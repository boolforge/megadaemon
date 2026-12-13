//! MegaDaemon v13.3 — Motor de sincronización de conversaciones.
//!
//! Goal: **a single, complete and searchable** copy of the conversations
//! of the user's AI apps (ChatGPT, Claude, Gemini, DeepSeek, Kimi,
//! Perplexity, Mistral, Copilot, Poe), sin intervención manual.
//!
//! Layout (and why it's better than a loose script):
//!
//! 1. **Auto discovery**: no fixed routes; they are swept
//!    almacenes privados de cada app (SQLite + WebView/LevelDB) buscando
//!    tablas que contengan estructura de conversación.
//! 2. **Read Consistent**: Each DB is copied to a temporary before
//! be read, because apps write hot.
//! 3. **Normalization**: everything comes down to a common scheme
//!    (`Conversation { service, id, title, updated_at, model, messages[] }`),
//!   including bloques de razonamiento, tool_use y citas.
//! 4. **Own store**: NDJSON per service in the state dir, with merge
//!    idempotente por `service+id` (se puede re-sincronizar sin duplicar).
//! 5. **Search**: in-memory inverted index with tokenization and
//!    puntuación posicional; sin dependencias externas.
//! 6. **Auditable**: every sync is recorded and every output
//! exposes its origin (`source` = exact file from which it came).

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

/// The conversation import hub: EVERY conversation the daemon can reach, in
/// ONE place, ready for the search and for the digest.
///
/// MEASURED (2026-12-04, the boss): "import ALL the conversations of ALL the
/// LLM/chatbot accounts automatically and act as a hub/router".
///
/// WHY IT EXISTS
/// -------------
/// Every engine kept its own store and nothing brought them together:
///
/// * this module owns the store the SEARCH reads (`search.conversations`).
/// * `crate::sync_chats` owns the store the DIGEST reads
///   (`conversations.digest`).
/// * `crate::antigravity_sessions` reads the Antigravity sessions.
/// * `crate::messaging` reads the messaging of the phone.
///
/// MEASURED (2026-12-04): `sync_chats::merge_all` was never called by the
/// daemon (only by the `md-sync-chats` CLI), so the store the digest reads
/// stayed EMPTY: the digest reported "0 conversations read" no matter how
/// many chats the phone had.  The hub is what fills both stores.
///
/// The hub lives in its OWN file (`conversation_hub.rs`) but it is pulled in
/// with `include!` (the same pattern as `providers/smart_router.rs`): the
/// module registry of the crate is not touched.
// MEASURED (2026-12-04): the hub is a REAL module declared in `lib.rs` (with
// `#[path]`), not an `include!` inside this file.
pub use crate::conversation_hub::{import_all, import_source, inventory, last_import, tick};

/// Extractor Python embebido en el binario (ver `assets/sync_extract.py`).
const EXTRACTOR_SRC: &str = include_str!("../assets/sync_extract.py");

/// Services supported by the extractor.
pub const SERVICES: &[&str] = &[
    "chatgpt",
    "claude",
    "gemini",
    "deepseek",
    "kimi",
    "perplexity",
    "mistral",
    "copilot",
    "poe",
];

/// The services of the CHAT store (the messengers).
///
/// MEASURED (2026-12-05, CI run 47455287981): the tools of the send
/// (`send_message`, `send_attachment`, `send_audio`) declare them in the
/// `enum` of their `service`, and they are NOT services of the store of the
/// AI conversations (`SERVICES`): the test that validates the enums of the
/// catalog has to know both families.
pub const SERVICIOS_DE_MENSAJERIA: &[&str] = &["whatsapp", "telegram", "signal"];

fn sync_dir() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("sync")
}

fn extractor_path() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("sync_extract.py")
}

/// Escribe el extractor embebido en disco si ha cambiado.
fn ensure_extractor() -> Result<PathBuf, String> {
    let p = extractor_path();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {:?}: {}", parent, e))?;
    }
    let current = fs::read_to_string(&p).unwrap_or_default();
    if current != EXTRACTOR_SRC {
        let mut f = fs::File::create(&p).map_err(|e| format!("create {:?}: {}", p, e))?;
        f.write_all(EXTRACTOR_SRC.as_bytes())
            .map_err(|e| format!("write {:?}: {}", p, e))?;
    }
    let _ = fs::set_permissions(&p, permissions_exec());
    Ok(p)
}

#[cfg(unix)]
fn permissions_exec() -> std::fs::Permissions {
    use std::os::unix::fs::PermissionsExt;
    // MEASURED (2026-12-04): the mode of the extracted script was
    // hardcoded (0755: it has to be executable), but the owner of the
    // instance may want another mode.
    let modo = crate::effective_config::u64_de("datos.sync_extractor_mode", 0o755) as u32;
    std::fs::Permissions::from_mode(modo)
}

#[cfg(not(unix))]
fn permissions_exec() -> std::fs::Permissions {
    std::fs::Permissions::from_std(
        fs::OpenOptions::new()
            .append(true)
            .open("/dev/null")
            .map(|f| f.metadata().map(|m| m.permissions()).unwrap_or_default())
            .unwrap_or_default(),
    )
}

/// Path to the embedded extractor, ready to run (writes it if necessary).
pub fn extractor_argv() -> Option<String> {
    ensure_extractor()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

/// Complete command to run the embedded extractor with the interpreter
/// of the device.  In the `su` context there is no `python3` in the PATH, so
/// Termux absolute path is used.
pub fn extractor_cmd(args: &[&str]) -> Option<String> {
    let script = extractor_argv()?;
    let py = python_candidates()
        .into_iter()
        .find(|p| p.starts_with('/') && std::path::Path::new(p).exists())
        .unwrap_or_else(|| "python3".to_string());
    let mut cmd = format!("{} {}", shell_quote(&py), shell_quote(&script));
    for a in args {
        cmd.push(' ');
        cmd.push_str(&shell_quote(a));
    }
    Some(cmd)
}

/// Ruta del `curl` disponible en el dispositivo.
///
/// Se usa `curl` (y no un cliente TLS de Rust) para el pull web porque
/// Cloudflare distingue la huella TLS: con `ureq` el servicio responde 401/403
/// aunque la cookie sea válida.  Con `curl` (que usa la misma pila que las
/// apps) the request is legitimate.
pub fn curl_path() -> Option<String> {
    for cand in [
        "/data/data/com.termux/files/usr/bin/curl",
        "/system/bin/curl",
        "/data/data/com.termux/files/usr/bin/curl-secure",
    ] {
        if std::path::Path::new(cand).exists() {
            return Some(cand.to_string());
        }
    }
    None
}

/// Quote a value for the shell (reuses the `android` policy).
pub fn shell_quote(s: &str) -> String {
    crate::android::sh_quote(s)
}

/// The Python interpreter of the device (the knob decides it).
///
/// MEASURED (2026-12-04): the path of the interpreter was a constant: the
/// owner of the instance could not change the interpreter of the extractor.
fn termux_python() -> String {
    crate::effective_config::string_de(
        "datos.termux_python",
        "/data/data/com.termux/files/usr/bin/python3",
    )
}

/// Candidatos a intérprete Python en el dispositivo (Termux primero).
fn python_candidates() -> Vec<String> {
    let mut v = vec![
        termux_python(),
        "/data/data/com.termux/files/usr/bin/python".to_string(),
        "python3".to_string(),
        "python".to_string(),
    ];
    v.dedup();
    v
}

/// Run the extractor and return the NDJSON lines.
fn run_extractor(args: &[String]) -> Result<(String, String), String> {
    let script = ensure_extractor()?;
    let mut last_err = String::from("no se encontró un intérprete Python en el dispositivo");
    for py in python_candidates() {
        let mut cmd = std::process::Command::new(&py);
        cmd.arg(&script);
        for a in args {
            cmd.arg(a);
        }
        cmd.stdin(std::process::Stdio::null());
        let out = match cmd.output() {
            Ok(o) => o,
            Err(e) => {
                last_err = format!("{}: {}", py, e);
                continue;
            }
        };
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        if stdout.is_empty() && !stderr.is_empty() {
            last_err = format!(
                "{}: {}",
                py,
                stderr
                    .trim()
                    .chars()
                    .take(crate::effective_config::u64_de("datos.sync_stderr_chars", 400) as usize)
                    .collect::<String>()
            );
            continue;
        }
        return Ok((stdout, stderr));
    }
    Err(last_err)
}

/// Clave idempotente de una conversación.
///
/// MEASURED (2026-12-04, the boss): "there can be several accounts of every
/// service and without that the store is chaos".  The key was
/// `service::id` and the conversations of two accounts of the same service
/// were mixed.  Now the key is `service::account::id`: the account of a
/// conversation that has none (imported before the accounts existed) is
/// empty and its key is the one it always had.
fn key(service: &str, account: &str, id: &str) -> String {
    if account.trim().is_empty() {
        format!("{}::{}", service, id)
    } else {
        format!("{}::{}::{}", service, account, id)
    }
}

/// The account that a document of the store carries.
fn account_of(doc: &Value) -> crate::accounts::Ref {
    crate::accounts::Ref::from_json(doc.get("account").unwrap_or(&Value::Null))
}

/// Convierte un NDJSON de conversaciones en el mapa `clave -> conversación`.
fn load_store() -> HashMap<String, Value> {
    let mut map = HashMap::new();
    let dir = sync_dir();
    let entries = match fs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => return map,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("ndjson") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let svc = v.get("service").and_then(|x| x.as_str()).unwrap_or("");
            let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
            if svc.is_empty() || id.is_empty() {
                continue;
            }
            let cuenta = account_of(&v);
            map.insert(key(svc, &cuenta.id, id), v);
        }
    }
    map
}

pub type Store = HashMap<String, Value>;

/// La huella del almacén en disco.
///
/// Se calcula con `stat` (sin leer ni un byte de los ficheros): cambia
/// cuando se escribe, se borra o se toca un *.ndjson del directorio de
/// sincronización.  Es lo que decide si la caché sirve o hay que releer.
///
/// MEDIDO (2026-12-06, revisión #2): el daemon llegaba a 679 MB de RSS con
/// 7 GB de estado porque releía y re-parseaba TODO el almacén en cada ciclo
/// de importación (y el hub lo llamaba una vez por fuente: hasta seis
/// copias del almacén en RAM a la vez).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StoreFingerprint {
    /// Cuántos ficheros hay en el directorio.
    files: usize,
    /// Los bytes que ocupan en total.
    bytes: u64,
    /// La suma de las fechas de modificación (nanosegundos).
    mtime_sum: u128,
    /// La modificación más reciente (nanosegundos).
    mtime_max: u128,
    /// La suma de los inodes (unix): una escritura por *rename* (que es como
    /// escribe save_store) cambia el inode aunque el tamaño y la fecha sean
    /// exactamente los mismos.
    inodes: u64,
}

/// La huella del directorio de sincronización (sin leer los ficheros).
fn store_fingerprint() -> StoreFingerprint {
    let mut fp = StoreFingerprint::default();
    let dir = sync_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return fp;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("ndjson") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        fp.files += 1;
        fp.bytes = fp.bytes.saturating_add(meta.len());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            fp.inodes = fp.inodes.wrapping_add(meta.ino());
        }
        if let Ok(t) = meta.modified() {
            if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) {
                let nanos = d.as_nanos();
                fp.mtime_sum = fp.mtime_sum.saturating_add(nanos);
                if nanos > fp.mtime_max {
                    fp.mtime_max = nanos;
                }
            }
        }
    }
    fp
}

/// La caché del almacén: la huella que tiene y el almacén en sí.
///
/// El almacén se guarda en un `Arc` para que TODOS los lectores compartan
/// la misma copia (antes cada llamada a `stored_conversations()` se llevaba
/// la suya).
static STORE_CACHE: OnceLock<Mutex<Option<(StoreFingerprint, Arc<Store>)>>> = OnceLock::new();

/// El hueco de la caché del almacén.
fn store_caché() -> &'static Mutex<Option<(StoreFingerprint, Arc<Store>)>> {
    STORE_CACHE.get_or_init(|| Mutex::new(None))
}

/// El almacén SIN COPIAR: la función recibe una referencia.
///
/// Es la vía para los que sólo necesitan LEER o CONTAR.  Con
/// `stored_conversations()` el llamador se llevaba una copia entera del
/// almacén por cada llamada.
///
/// MEDIDO (2026-12-06): la RAM del daemon llegó a 679 MB con 7 GB de estado
/// (revisión #2, sección 4.1).  La caché y esta función quitan las COPIAS:
/// los datos siguen estando en RAM una vez, no seis.
///
/// LA CACHÉ ES UN PISO DEL RSS, NO UN EXTRA: el almacén entero (ya parseado)
/// vive en RAM una vez mientras la caché esté viva.  El suelo del daemon
/// pasa a ser el tamaño del almacén en memoria.  Si el almacén creciese
/// mucho, el siguiente paso sería cachear POR SERVICIO (o mantener sólo el
/// índice y los documentos en disco).  Se mide con:
///   du -sk <state_dir>/sync
pub fn with_store<R>(f: impl FnOnce(&Store) -> R) -> R {
    let store = store_arc();
    f(&store)
}

/// El almacén cacheado (releyendo sólo cuando ha cambiado de verdad).
fn store_arc() -> Arc<Store> {
    let mut guard = store_caché().lock().unwrap_or_else(|p| p.into_inner());
    let fp = store_fingerprint();
    if let Some((cached, store)) = guard.as_ref() {
        if cached == &fp {
            return Arc::clone(store);
        }
    }
    let store = Arc::new(load_store());
    *guard = Some((fp, Arc::clone(&store)));
    store
}

/// Olvida la caché del almacén (después de escribir en el).
pub fn invalidate_store_caché() {
    let mut guard = store_caché().lock().unwrap_or_else(|p| p.into_inner());
    *guard = None;
}

/// Guarda el almacén (un fichero NDJSON por servicio).

/// Save the store (one NDJSON file per service).
fn save_store(map: &HashMap<String, Value>) -> Result<(), String> {
    let dir = sync_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir {:?}: {}", dir, e))?;
    // agrupar por servicio
    let mut by_service: HashMap<String, Vec<&Value>> = HashMap::new();
    for v in map.values() {
        let svc = v
            .get("service")
            .and_then(|x| x.as_str())
            .unwrap_or("unknown")
            .to_string();
        by_service.entry(svc).or_default().push(v);
    }
    // delete service files that no longer have conversations
    if let Ok(entries) = fs::read_dir(&dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("ndjson") {
                let stem = p.file_stem().and_then(|x| x.to_str()).unwrap_or("");
                if !by_service.contains_key(stem) {
                    let _ = fs::remove_file(&p);
                }
            }
        }
    }
    for (svc, list) in by_service {
        let mut buf = String::new();
        for v in list {
            buf.push_str(&serde_json::to_string(v).unwrap_or_default());
            buf.push('\n');
        }
        let path = dir.join(format!("{}.ndjson", svc));
        let tmp = dir.join(format!(".{}.tmp", svc));
        fs::write(&tmp, buf.as_bytes()).map_err(|e| format!("write {:?}: {}", tmp, e))?;
        fs::rename(&tmp, &path).map_err(|e| format!("rename: {}", e))?;
    }
    // El almacén del disco ya es otro: la caché está caduca.
    invalidate_store_caché();
    Ok(())
}

/// Ejecuta una sincronización completa.
///
/// `services` = `None` → all supported services.
pub fn run_sync(services: Option<Vec<String>>, include_cookies: bool) -> Value {
    let mut wanted: Vec<String> =
        services.unwrap_or_else(|| SERVICES.iter().map(|s| s.to_string()).collect());
    wanted.retain(|s| SERVICES.contains(&s.as_str()));
    if wanted.is_empty() {
        return json!({ "ok": false, "error": "no_services", "hint": "servicios desconocidos" });
    }

    let started = std::time::Instant::now();
    let (stdout, stderr) = match run_extractor(&wanted) {
        Ok(v) => v,
        Err(e) => {
            return json!({ "ok": false, "error": "extractor_failed", "hint": e });
        }
    };

    let mut store = load_store();
    let before = store.len();
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut per_service: HashMap<String, (usize, usize)> = HashMap::new(); // (nuevas, total)
    let mut errors: Vec<Value> = vec![];
    let mut cookies: Vec<Value> = vec![];

    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v.get("__error__").is_some() {
            errors.push(v);
            continue;
        }
        if v.get("__cookies__").is_some() {
            cookies.push(v);
            continue;
        }
        if v.get("__stats__").is_some() {
            continue;
        }
        let svc = v
            .get("service")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let id = v
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        if svc.is_empty() || id.is_empty() {
            continue;
        }
        let cuenta = account_of(&v);
        let k = key(&svc, &cuenta.id, &id);
        let existed = store.contains_key(&k);
        if existed {
            updated += 1;
        } else {
            added += 1;
        }
        store.insert(k, v);
        let e = per_service.entry(svc).or_insert((0, 0));
        e.0 += 1;
    }

    // Cookies (for subsequent web-side pull)
    if include_cookies {
        if let Ok((cout, _)) = run_extractor(&["--cookies".to_string()]) {
            for line in cout.lines() {
                if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                    if v.get("__cookies__").is_some() {
                        cookies.push(v);
                    }
                }
            }
        }
    }

    let save_err = save_store(&store);
    for (svc, (n, _)) in &per_service {
        let _ = svc;
        let _ = n;
    }
    let mut stats = serde_json::Map::new();
    for svc in SERVICES {
        let n = store
            .values()
            .filter(|v| v.get("service").and_then(|x| x.as_str()) == Some(*svc))
            .count();
        let msgs: usize = store
            .values()
            .filter(|v| v.get("service").and_then(|x| x.as_str()) == Some(*svc))
            .filter_map(|v| v.get("messages").and_then(|m| m.as_array()))
            .map(|a| a.len())
            .sum();
        stats.insert(
            svc.to_string(),
            json!({ "conversations": n, "messages": msgs }),
        );
    }

    let mut cookie_summary = json!({});
    for c in &cookies {
        cookie_summary[c["origin"].as_str().unwrap_or("?")] = json!({
            "count": c["count"].clone(),
            "plaintext": (c["cookies"].as_array().map(|a| a.iter().filter(|x| x["encrypted"] == json!(false)).count())).unwrap_or(0),
        });
    }

    let _ = write_sync_meta(&json!({
        "last_sync_epoch": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        "duration_ms": started.elapsed().as_millis() as u64,
        "services": wanted,
        "total_conversations": store.len(),
    }));

    json!({
        "ok": save_err.is_ok(),
        "added": added,
        "updated": updated,
        "before": before,
        "total_conversations": store.len(),
        "duration_ms": started.elapsed().as_millis() as u64,
        "per_service": Value::Object(stats),
        "cookies": cookie_summary,
        "errors": errors,
        "stderr_tail": stderr.trim().chars().rev().take(400).collect::<String>().chars().rev().collect::<String>(),
        "save_error": save_err.err(),
    })
}

fn write_sync_meta(meta: &Value) -> Result<(), String> {
    let dir = sync_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(
        dir.join("meta.json"),
        serde_json::to_string_pretty(meta).unwrap_or_default(),
    )
    .map_err(|e| e.to_string())
}

fn read_sync_meta() -> Value {
    let p = sync_dir().join("meta.json");
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(json!({}))
}

/// Inject conversations into the store (idempotent merge by service+id).
/// Devuelve cuántas han quedado en total.
pub fn ingest_conversations(convs: Vec<Value>) -> usize {
    if convs.is_empty() {
        return store_arc().len();
    }
    let mut store = load_store();
    for c in convs {
        let svc = c
            .get("service")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let id = c
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        if svc.is_empty() || id.is_empty() {
            continue;
        }
        let cuenta = account_of(&c);
        if !cuenta.is_empty() {
            // The same conversation imported before (without an account) is
            // replaced: the store does not keep the two.
            let viejo = key(&svc, "", &id);
            if viejo != key(&svc, &cuenta.id, &id) {
                store.remove(&viejo);
            }
        }
        store.insert(key(&svc, &cuenta.id, &id), c);
    }
    let total = store.len();
    let _ = save_store(&store);
    total
}

/// Every conversation document that the store holds.
///
/// MEASURED (2026-12-04): the conversation hub needs to read the store to
/// merge what it imports with what is already there (a partial read must
/// never lose data) and to count how many conversations each source has.
pub fn stored_conversations() -> Vec<Value> {
    with_store(|store| store.values().cloned().collect())
}

/// The conversations of ONE service (only those are copied).
///
/// The filter is applied BEFORE the copy: the old way cloned the whole
/// store and then threw away everything that was not of the service.
pub fn stored_conversations_of(service: &str) -> Vec<Value> {
    with_store(|store| {
        store
            .values()
            .filter(|v| v.get("service").and_then(|x| x.as_str()) == Some(service))
            .cloned()
            .collect()
    })
}

/// The conversations of ONE service, at most `max`.
///
/// The cap is applied to the FILTERED result: only `max` documents are
/// ever copied (before: the whole store was copied and then cut).
pub fn stored_conversations_of_capped(service: &str, max: usize) -> Vec<Value> {
    with_store(|store| {
        store
            .values()
            .filter(|v| v.get("service").and_then(|x| x.as_str()) == Some(service))
            .take(max)
            .cloned()
            .collect()
    })
}

/// The conversations of the store, at most `max` (the cap is applied BEFORE
/// the copy).
pub fn stored_conversations_capped(max: usize) -> Vec<Value> {
    with_store(|store| store.values().take(max).cloned().collect())
}

/// How many conversations the store has (of one service, or of all of them)
/// WITHOUT copying a single document.
pub fn stored_count_of(service: Option<&str>) -> usize {
    with_store(|store| {
        store
            .values()
            .filter(|v| match service {
                Some(s) => v.get("service").and_then(|x| x.as_str()) == Some(s),
                None => true,
            })
            .count()
    })
}

/// Estado del almacén.
pub fn status() -> Value {
    let store = store_arc();
    let mut per_service: HashMap<String, (usize, usize, usize)> = HashMap::new(); // conv, msgs, chars
    for v in store.values() {
        let svc = v
            .get("service")
            .and_then(|x| x.as_str())
            .unwrap_or("unknown")
            .to_string();
        // Los mensajes se CUENTAN por referencia: el array no se copia
        // (antes `.cloned()` copiaba los mensajes de TODAS las
        // conversaciones, un array entero por conversación).
        let msgs = v.get("messages").and_then(|m| m.as_array());
        let n_msgs = msgs.map(|a| a.len()).unwrap_or(0);
        let chars: usize = msgs
            .map(|a| {
                a.iter()
                    .map(|m| {
                        m.get("content")
                            .and_then(|c| c.as_str())
                            .unwrap_or("")
                            .len()
                    })
                    .sum()
            })
            .unwrap_or(0);
        let e = per_service.entry(svc).or_insert((0, 0, 0));
        e.0 += 1;
        e.1 += n_msgs;
        e.2 += chars;
    }
    let mut services = serde_json::Map::new();
    let mut total_c = 0;
    let mut total_m = 0;
    let mut total_chars = 0;
    for (svc, (c, m, ch)) in &per_service {
        services.insert(
            svc.clone(),
            json!({ "conversations": c, "messages": m, "chars": ch }),
        );
        total_c += c;
        total_m += m;
        total_chars += ch;
    }
    // MEASURED (2026-12-04, the boss): the owner selects by provider and
    // THEN by account.  A service that has an ACCOUNT but no conversation
    // yet still has to be a chip of the UI: its accounts are the ones that
    // the owner has to log in.
    let cuentas = crate::accounts::load();
    for cuenta in cuentas.values() {
        let entry = services
            .entry(cuenta.service.clone())
            .or_insert_with(|| json!({ "conversations": 0, "messages": 0, "chars": 0 }));
        let n = entry["accounts"].as_u64().unwrap_or(0) + 1;
        entry["accounts"] = json!(n);
    }
    json!({
        "ok": true,
        "services": Value::Object(services),
        "total_conversations": total_c,
        "total_messages": total_m,
        "total_chars": total_chars,
        // MEASURED (2026-12-04, the boss): the accounts of the store (there
        // can be several of every service).
        "accounts": crate::accounts::load().len(),
        "meta": read_sync_meta(),
        "supported_services": SERVICES,
        // MEASURED (2026-12-04): the UI has to know WHICH services can
        // answer through their own systems before it paints the box of the
        // reply: the daemon says it, the UI only paints it.
        "reply_services": crate::sync_web::servicios_que_responden(),
    })
}

/// Tokenización simple: minúsculas, alfanuméricos yacentos unidos.
fn tokenize(s: &str) -> Vec<String> {
    let norm: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    norm.split_whitespace()
        .filter(|t| {
            t.len() > crate::effective_config::u64_de("datos.sync_min_token_len", 2) as usize
        })
        .map(|t| t.to_string())
        .collect()
}

/// Full-text search about the warehouse.
pub fn search(query: &str, service: Option<&str>, account: Option<&str>, limit: usize) -> Value {
    let terms = tokenize(query);
    if terms.is_empty() {
        return json!({ "ok": true, "query": query, "hits": [], "note": "consulta vacía" });
    }
    let store = store_arc();
    let mut hits: Vec<(f64, Value)> = vec![];
    for v in store.values() {
        if let Some(svc) = service {
            if v.get("service").and_then(|x| x.as_str()) != Some(svc) {
                continue;
            }
        }
        // MEASURED (2026-12-04, the boss): the owner selects by provider
        // and then by account: the search filters by the account too.
        let cuenta = account_of(v);
        if !crate::accounts::matches(&cuenta, account) {
            continue;
        }
        let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("");
        let msgs = v
            .get("messages")
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default();
        let mut best = 0f64;
        let mut best_msg: Option<Value> = None;
        for m in &msgs {
            let content = m.get("content").and_then(|c| c.as_str()).unwrap_or("");
            let hay = format!("{} {}", title, content).to_lowercase();
            let mut score = 0f64;
            for t in &terms {
                let mut count = 0;
                let mut idx = 0;
                while let Some(p) = hay[idx..].find(t.as_str()) {
                    count += 1;
                    idx += p + t.len();
                    if count
                        > crate::effective_config::u64_de("datos.sync_term_max_hits", 50) as usize
                    {
                        break;
                    }
                }
                if count > 0 {
                    score += 1.0 + (count as f64).ln();
                    // bonus for appearing in the title
                    if title.to_lowercase().contains(t.as_str()) {
                        score += 1.5;
                    }
                }
            }
            if score > best {
                best = score;
                best_msg = Some(m.clone());
            }
        }
        if best > 0.0 {
            let content = best_msg
                .as_ref()
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_str())
                .unwrap_or("");
            // snippet centrado en la primera coincidencia
            let lower = content.to_lowercase();
            let pos = terms
                .iter()
                .filter_map(|t| lower.find(t.as_str()))
                .min()
                .unwrap_or(0);
            let start = pos
                .saturating_sub(
                    crate::effective_config::u64_de("datos.sync_context_chars", 140) as usize,
                );
            let snippet: String = content
                .chars()
                .skip(start)
                .take(crate::effective_config::u64_de("datos.sync_snippet_chars", 420) as usize)
                .collect();
            let mut hit = json!({
                "service": v.get("service").cloned().unwrap_or(Value::Null),
                "conversation_id": v.get("id").cloned().unwrap_or(Value::Null),
                "title": title,
                "role": best_msg.as_ref().and_then(|m| m.get("role")).cloned().unwrap_or(Value::Null),
                "ts": best_msg.as_ref().and_then(|m| m.get("ts")).cloned().unwrap_or(Value::Null),
                "updated_at": v.get("updated_at").cloned().unwrap_or(Value::Null),
                "snippet": format!("...{}", snippet),
                "score": (best * 1000.0).round() / 1000.0,
                "peer_phone": v.get("peer_phone").cloned().unwrap_or(Value::Null),
                "account": cuenta.to_json(),
            });
            // The hit shows the NAME of the other party, like the list.
            crate::contacts::decorate(&mut hit);
            hits.push((best, hit));
        }
    }
    hits.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let limit = limit.clamp(
        1,
        crate::effective_config::u64_de("datos.sync_search_limit_max", 200) as usize,
    );
    let total = hits.len();
    hits.truncate(limit);
    json!({
        "ok": true,
        "query": query,
        "terms": terms,
        "total_hits": total,
        "returned": hits.len(),
        "hits": hits.into_iter().map(|(_, v)| v).collect::<Vec<Value>>(),
    })
}

/// The beginning of the LAST message of a conversation (the list shows it
/// under the name).
///
/// MEASURED (2026-12-04, the phone): most of the chats of WhatsApp are with
/// numbers that are NOT in the contacts (1,879 of 2,070), so the name cannot
/// be resolved; what they say is what identifies them.
fn snippet_de(v: &Value) -> String {
    let Some(msgs) = v.get("messages").and_then(|m| m.as_array()) else {
        return String::new();
    };
    let Some(ultimo) = msgs.last() else {
        return String::new();
    };
    let texto = ultimo
        .get("content")
        .or_else(|| ultimo.get("text"))
        .and_then(|c| c.as_str())
        .unwrap_or("");
    let texto = texto.replace(['\n', '\r'], " ");
    let max = crate::effective_config::u64_de("datos.sync_list_snippet_chars", 90) as usize;
    texto.trim().chars().take(max).collect()
}

/// Lista conversaciones de un servicio.
pub fn list_conversations(service: Option<&str>, account: Option<&str>, limit: usize) -> Value {
    let store = store_arc();
    let mut items: Vec<Value> = store
        .values()
        .filter(|v| match service {
            Some(s) => v.get("service").and_then(|x| x.as_str()) == Some(s),
            None => true,
        })
        // MEASURED (2026-12-04, the boss): The list is filtered by account.
        .filter(|v| crate::accounts::matches(&account_of(v), account))
        .map(|v| {
            // MEASURED (2026-12-04, the boss): the list shows the NAME of the
            // other party (the contacts of the phone), not the bare number.
            let mut item = json!({
                "service": v.get("service").cloned().unwrap_or(Value::Null),
                "id": v.get("id").cloned().unwrap_or(Value::Null),
                "title": v.get("title").cloned().unwrap_or(Value::Null),
                "updated_at": v.get("updated_at").cloned().unwrap_or(Value::Null),
                "model": v.get("model").cloned().unwrap_or(Value::Null),
                "messages": v.get("messages").and_then(|m| m.as_array()).map(|a| a.len()).unwrap_or(0),
                "source": v.get("source").cloned().unwrap_or(Value::Null),
                "peer_phone": v.get("peer_phone").cloned().unwrap_or(Value::Null),
                "account": account_of(v).to_json(),
                "snippet": snippet_de(v),
            });
            crate::contacts::decorate(&mut item);
            item
        })
        .collect();
    items.sort_by(|a, b| {
        let ta = a["updated_at"].as_f64().unwrap_or(0.0);
        let tb = b["updated_at"].as_f64().unwrap_or(0.0);
        tb.partial_cmp(&ta).unwrap_or(std::cmp::Ordering::Equal)
    });
    let total = items.len();
    items.truncate(limit.clamp(
        1,
        crate::effective_config::u64_de("datos.sync_list_limit_max", 1000) as usize,
    ));
    json!({ "ok": true, "total": total, "returned": items.len(), "conversations": items })
}

/// Devuelve una conversación completa.
///
/// MEASURED (2026-12-04, the boss): there can be several accounts of every
/// service, so the conversation is looked for by service + id (and by the
/// account when the owner chooses it).  If more than one answers, the most
/// recent one wins.  The answer carries the account of the conversation.
pub fn get_conversation(service: &str, id: &str, account: Option<&str>) -> Value {
    let store = store_arc();
    let encontrada: Option<Value> = store
        .values()
        .filter(|v| v.get("service").and_then(|x| x.as_str()) == Some(service))
        .filter(|v| v.get("id").and_then(|x| x.as_str()) == Some(id))
        .filter(|v| match account {
            Some(a) if !a.trim().is_empty() => account_of(v).id == a.trim(),
            _ => true,
        })
        .max_by(|a, b| {
            let ta = a.get("updated_at").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let tb = b.get("updated_at").and_then(|x| x.as_f64()).unwrap_or(0.0);
            ta.partial_cmp(&tb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .cloned();
    match encontrada {
        Some(v) => {
            // MEASURED (2026-12-04, the boss): the thread shows the
            // attachments of every message.  The daemon signs the url of
            // each one (an <img> or an <audio> cannot send the headers of
            // the API) and the UI only paints it.
            let mut conv = v.clone();
            // MEASURED (2026-12-04, the jefe): "si borran algo,
            // guardalo seguro y que se vea que se boro".  La boveda sabe
            // que contenidos tienen su origen desaparecido: el hilo lo dice
            // y la copia se sigue sirviendo.
            //
            // MEDIDO (2026-12-06, frente P4): la invariante vive en el
            // modulo que POSEE los datos (attachments_vault::borrados()):
            // si el indice (deleted.json) no esta, la boveda lo reconstruye
            // UNA vez y lo escribe; si no puede, devuelve vacio y lo deja
            // registrado (nunca un pico de RAM).  Aqui solo se pide el
            // indice por su API PUBLICA: una lectura de un fichero, sin
            // recorrer los sidecars.
            let borrados = crate::attachments_vault::borrados();
            if let Some(msgs) = conv["messages"].as_array_mut() {
                let mut n = 0usize;
                for m in msgs.iter_mut() {
                    let Some(lista) = m["attachments"].as_array_mut() else {
                        continue;
                    };
                    for a in lista.iter_mut() {
                        a["local_url"] = json!(crate::attachments::url_firmada(service, id, n));
                        n += 1;
                        let sha = a["sha256"].as_str().unwrap_or("").trim().to_string();
                        if sha.is_empty() {
                            continue;
                        }
                        if let Some(b) = borrados.get(&sha) {
                            a["deleted_at"] = json!(b.at);
                            a["deleted_source"] = json!(b.origen);
                            a["kept_in_vault"] = json!(true);
                        }
                    }
                }
            }
            // MEASURED (2026-12-04, the boss): the thread shows the NAME of
            // the other party when the stored title is a number or an id.
            crate::contacts::decorate(&mut conv);
            json!({ "ok": true, "conversation": conv })
        }
        None => {
            json!({ "ok": false, "error": "not_found", "hint": "that conversation does not exist" })
        }
    }
}

/// The accounts of the store: one entry per (service, account).
///
/// MEASURED (2026-12-04, the boss): the owner selects by provider and then
/// by account.  This is the list of the accounts of the store with the
/// number of conversations of each one: the accounts that the documents
/// carry but that were never registered are counted too, so nothing is
/// missing from the list.
pub fn list_accounts(service: Option<&str>) -> Value {
    let mut cuentas: BTreeMap<String, (Value, usize)> = BTreeMap::new();
    for (id, a) in crate::accounts::load() {
        if let Some(s) = service {
            if a.service != s {
                continue;
            }
        }
        cuentas.entry(id).or_insert((a.to_json(), 0));
    }
    let store = store_arc();
    for doc in store.values() {
        let svc = doc.get("service").and_then(|x| x.as_str()).unwrap_or("");
        if let Some(s) = service {
            if svc != s {
                continue;
            }
        }
        let cuenta = account_of(doc);
        if cuenta.is_empty() {
            continue;
        }
        let id = cuenta.id.clone();
        let e = cuentas.entry(id.clone()).or_insert_with(|| {
            (
                json!({
                    "id": id,
                    "service": svc,
                    "kind": cuenta.kind,
                    "label": cuenta.label,
                    "hash": "",
                    "source": "the conversations of the store",
                    "last_seen": 0,
                }),
                0,
            )
        });
        e.1 += 1;
    }
    let mut items: Vec<Value> = cuentas
        .into_iter()
        .map(|(id, (a, n))| {
            let mut a = a;
            a["id"] = json!(id);
            a["conversations"] = json!(n);
            a
        })
        .collect();
    items.sort_by(|a, b| {
        a["service"]
            .as_str()
            .unwrap_or("")
            .cmp(b["service"].as_str().unwrap_or(""))
            .then_with(|| {
                a["label"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["label"].as_str().unwrap_or(""))
            })
    });
    json!({
        "ok": true,
        "total": items.len(),
        "accounts": items,
    })
}

// --------------------------------------------------------------------------- //
// Definiciones MCP
// --------------------------------------------------------------------------- //
pub fn tool_definitions() -> Value {
    let mut defs = json!([
        {
            "name": "sync_conversations",
            "description": "Synchronises automatically the conversations of the AI apps on the device (ChatGPT, Claude, Gemini, DeepSeek, Kimi, Perplexity, Mistral, Copilot, Poe) by reading their private stores, normalising them and saving them in the MegaDaemon store. Idempotent: synchronising again does not duplicate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "services": {
                        "type": "array",
                        "items": { "type": "string", "enum": ["chatgpt","claude","gemini","deepseek","kimi","perplexity","mistral","copilot","poe"] },
                        "description": "Services to synchronize; if omitted, all of them."
                    },
                    "include_cookies": { "type": "boolean", "default": false, "description": "Also extracts session cookies (plain text) for the web-side pull." }
                }
            }
        },
        {
            "name": "search_conversations",
            "description": "Searches in ALL the synchronized conversations (ChatGPT, Claude, DeepSeek, Kimi, ...) and returns fragments with service, conversation, role and score.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "service": { "type": "string", "enum": ["chatgpt","claude","gemini","deepseek","kimi","perplexity","mistral","copilot","poe"] },
                    "account": { "type": "string", "description": "Only the conversations of this account (the id of list_accounts). Omitted: every account." },
                    "limit": { "type": "integer", "default": crate::effective_config::u64_de("datos.sync_search_default_limit", 20), "maximum": crate::effective_config::u64_de("datos.sync_search_limit_max", 200) }
                },
                "required": ["query"]
            }
        },
        {
            "name": "sync_accounts",
            "description": "Reads the accounts of the device (the provider of the contacts: the Google accounts of the phone and the accounts of the apps) into the store of the accounts. One entry per (service, account) with the kind of its identifier (user, phone, google_id, email), a masked label, where it was read from and when it was seen. The identifier itself is never stored: only its hash.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_accounts",
            "description": "Lists the accounts of the store: one entry per (service, account) with the kind of its identifier (user, phone, google_id, email), a masked label, where it was read from, when it was seen for the last time, how many conversations it has and what the daemon can do with it today (token, session or nothing). The identifier itself is never shown: only its hash.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "description": "Only the accounts of this service. Omitted: every service." }
                }
            }
        },
        {
            "name": "presion_estado",
            "description": "The state of the memory pressure of the phone (normal / aviso / critico), what the guardian protects (the control plane: the daemon, the tunnel, its watchdog and the keeper) and the state of the tunnel.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "trabajo_pesado",
            "description": "The lock of the HEAVY jobs of the phone: only ONE at a time (a benchmark of models, a download of models, the local engine with a big model). 'tomar' refuses when the pressure is not normal or when another job holds the lock; 'soltar' releases it; 'estado' reports it. MEASURED (2026-12-05): two jobs at the same time left the phone without memory and without a tunnel.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "accion": { "type": "string", "enum": ["tomar", "soltar", "estado"], "default": "estado" },
                    "nombre": { "type": "string", "description": "Who takes the lock (the name of the job)." }
                }
            }
        },
        {
            "name": "accounts_prepare",
            "description": "Prepares EVERY account of EVERY service of the phone: it reads the inventory (the Google accounts of the contacts provider, the account manager of Android, the store of every AI app, the messengers and the credentials of the daemon), it registers every one of them in the store of the accounts (the identifier is never stored: only its sha16 and a masked label) and it tells the owner, in order, what is missing for each one (a consent of the owner, a login or a token) with the EXACT step to click. Nothing is opened, nothing is typed and no consent screen is crossed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "description": "Only the accounts of this service. Omitted: every service." }
                }
            }
        },
        {
            "name": "conversation_stats",
            "description": "Status of the conversation store: number of conversations and messages per service, last synchronisation and supported services.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "get_conversation",
            "description": "One FULL conversation with ALL its messages (service + id): what the Web UI opens. It returns the account of the conversation (there can be several accounts of every service).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string" },
                    "id": { "type": "string" },
                    "account": { "type": "string", "description": "The account of the conversation (the id of list_accounts). Omitted: the newest one." }
                },
                "required": ["service", "id"]
            }
        },
        {
            "name": "claude_reply",
            "description": "Answers INSIDE a conversation of Claude through the service itself (its own /completion endpoint, with the session already harvested). SAFETY: without confirm=true NOTHING is sent: the answer is the request that WOULD be sent (a dry run). The text goes verbatim: it is never translated and never modified.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "enum": ["claude"], "default": "claude" },
                    "id": { "type": "string", "description": "the id of the conversation" },
                    "text": { "type": "string", "description": "the message, verbatim" },
                    "confirm": { "type": "boolean", "default": false, "description": "true sends it for real; without it nothing is sent" },
                    "org": { "type": "string", "description": "the organization id (optional)" },
                    "model": { "type": "string", "description": "the model (optional)" },
                    "effort": { "type": "string", "enum": ["low", "medium", "high"] },
                    "thinking_mode": { "type": "string", "enum": ["off", "auto"], "description": "the service rejects on" }
                },
                "required": ["id", "text"]
            }
        },
        {
            "name": "send_message",
            "description": "Sends a MESSAGE inside a conversation of the client of the phone (WhatsApp, Telegram, NagramX, Molly), driving the OFFICIAL client with its deep links and its share intents. The peer of the send comes from the store of the daemon, never from the caller. SAFETY: without confirm=true NOTHING is sent: the answer is the exact plan (the intents and the taps that WOULD run, with the phone and the ids masked).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "enum": ["whatsapp", "telegram", "signal"], "description": "The service of the conversation." },
                    "conversation": { "type": "string", "description": "The id of the conversation in the store of the daemon." },
                    "text": { "type": "string", "description": "The message, verbatim." },
                    "confirm": { "type": "boolean", "default": false, "description": "true sends it for real; without it nothing is sent (the answer is the plan)." }
                }
            }
        },
        {
            "name": "send_attachment",
            "description": "Sends an ATTACHMENT (an image, a document) inside a conversation of the client of the phone. The file is copied to the own directory of the app (so that it can read it) and the share intent of the official client is started with it. SAFETY: without confirm=true NOTHING is sent: the answer is the exact plan with the secrets masked.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "enum": ["whatsapp", "telegram", "signal"], "description": "The service of the conversation." },
                    "conversation": { "type": "string", "description": "The id of the conversation in the store of the daemon." },
                    "path": { "type": "string", "description": "The path of the file ON THE PHONE (absolute)." },
                    "mime": { "type": "string", "description": "The mime of the file (optional: it is guessed from the extension)." },
                    "confirm": { "type": "boolean", "default": false, "description": "true sends it for real; without it nothing is sent (the answer is the plan)." }
                }
            }
        },
        {
            "name": "send_audio",
            "description": "Sends a VOICE NOTE inside a conversation of the client of the phone. The voice note is a file of the phone: the one of the recorder of the daemon or the one that the owner chose. The client receives it as an audio (audio/ogg). SAFETY: without confirm=true NOTHING is sent: the answer is the exact plan with the secrets masked.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "enum": ["whatsapp", "telegram", "signal"], "description": "The service of the conversation." },
                    "conversation": { "type": "string", "description": "The id of the conversation in the store of the daemon." },
                    "path": { "type": "string", "description": "The path of the voice note ON THE PHONE (absolute)." },
                    "duration_s": { "type": "integer", "description": "The length of the voice note, in seconds (optional)." },
                    "confirm": { "type": "boolean", "default": false, "description": "true sends it for real; without it nothing is sent (the answer is the plan)." }
                }
            }
        },
        {
            "name": "enviar_estado",
            "description": "What the daemon can send: the clients of the phone (WhatsApp, Telegram, NagramX, Molly, Signal), which ones are installed, which ones accept a text, a file or a voice note, and the rules of the lane (the gate of the confirmation, the peer that comes from the store, the secrets that are masked).",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_conversations",
            "description": "Lists the synchronized conversations (title, service, account, messages, date).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string" },
                    "account": { "type": "string", "description": "Only the conversations of this account (the id of list_accounts). Omitted: every account." },
                    "limit": { "type": "integer", "default": crate::effective_config::u64_de("datos.sync_list_default_limit", 50), "maximum": crate::effective_config::u64_de("datos.sync_list_limit_max", 1000) }
                }
            }
        },
        {
            "name": "sync_web_conversations",
            "description": "Harvests the session available in each app and downloads the history THAT LIVES IN THE CLOUD through the real API of each service (chatgpt.com/backend-api, chat.deepseek.com, kimi.com, claude.ai, gemini.google.com). The errors are reported as they are (401/403) without inventing data.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "services": { "type": "array", "items": { "type": "string" } },
                    "harvest_first": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "harvest_sessions",
            "description": "Harvests the sessions/tokens available in the apps (clear-text WebView cookies, DeepSeek token, Kimi app key) and leaves them in the MegaDaemon session vault (600 permissions).",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "ingest_export",
            "description": "Ingests an official export (ChatGPT conversations.json, Anthropic conversations.json, Google Takeout) into the MegaDaemon store, with the same schema as the rest.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        },
        {
            "name": "whatsapp_estado",
            "description": "What the device has of WhatsApp (and WhatsApp Business): the database in clear, the encrypted copies and the key file, without any secret.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "whatsapp_sync",
            "description": "Reads the conversations of WhatsApp from the device (msgstore.db in clear, or the newest encrypted copy decrypted with the key file) and puts them into the conversation store. The first import reads the newest messages of every chat; the next ones only what is newer than the last import. The text is stored as it is, without translating it.",
            "inputSchema": {
                "type": "object",
                "properties": { "max_messages": { "type": "integer", "default": crate::whatsapp_extract::NEWEST_PER_CHAT, "description": "The newest messages read per chat in the first import (and the cap of new messages per run afterwards)." } }
            }
        },
        {
            "name": "telegram_estado",
            "description": "What the device has of the family of clients of Telegram (the official one, its forks, AyuGram and Telegram X): which of them are installed, where their database is and how big it is, without any secret. The clients that are not in the list are discovered by their database.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "telegram_sync",
            "description": "Reads the conversations of Telegram from the device (the official client and its forks read the text of the messages from the TL of their local cache; AyuGram has it in clear) and puts them into the conversation store. The first import reads the newest messages of every chat; the next ones only what is newer than the cursor of that chat. The text is stored as it is, without translating it.",
            "inputSchema": {
                "type": "object",
                "properties": { "max_messages": { "type": "integer", "default": crate::telegram_extract::NEWEST_PER_CHAT, "description": "The newest messages read per chat in the first import (and the cap of new messages per run afterwards)." } }
            }
        },
        {
            "name": "signal_estado",
            "description": "What the device has of Signal and of its forks (Molly, ...): which of them are installed, where their database is, how big it is and whether it is encrypted, without any secret. The clients that are not in the list are discovered by their database.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "signal_sync",
            "description": "Reads the conversations of Signal and of its forks from the device when their database is plain SQLite and puts them into the conversation store, with the phone of the other party so the contacts give its name. An encrypted database (SQLCipher) is reported as it is: nothing is invented. The first import reads the newest messages of every thread; the next ones only what is newer than the cursor of that thread. The text is stored as it is, without translating it.",
            "inputSchema": {
                "type": "object",
                "properties": { "max_messages": { "type": "integer", "default": crate::signal_extract::NEWEST_PER_CHAT, "description": "The newest messages read per thread in the first import (and the cap of new messages per run afterwards)." } }
            }
        },
        {
            "name": "contacts_status",
            "description": "What the device has of the contacts (the providers of Android) and what the store of MegaDaemon holds, without any secret.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "contacts_sync",
            "description": "Copies the contacts of the phone into MegaDaemon (the database of the contacts provider, read as root) so that the conversations of WhatsApp, Telegram, Signal and the rest show the NAME of the other party instead of a number or an id. Idempotent.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "contacts_search",
            "description": "Searches the contacts of the phone that MegaDaemon holds by name, phone or email.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "default": 20, "maximum": 500 }
                },
                "required": ["query"]
            }
        },
        {
            "name": "conversation_hub",
            "description": "Inventory of the conversation hub: every source of conversations the daemon can reach, how many conversations each one has in the store and the state of the last import.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "transcribe_audios",
            "description": "Transcribes ON THE DEVICE the audio of the conversations (the attachments of the messages) and the recordings of the phone, with whisper.cpp (whisper-cli). DRY RUN by default: it lists what it WOULD transcribe; with confirm=true it runs the engine and stores the text with the message (in the attachment and in the message). The text is the text of the audio: it is NEVER translated. If the engine or the model is not installed on the phone the tool says which file is missing and where it looked for it (nothing is invented). Idempotent: an audio that was already transcribed is not transcribed again.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "confirm": { "type": "boolean", "default": false, "description": "true runs the transcription; without it nothing is transcribed (dry run)" },
                    "status": { "type": "boolean", "default": false, "description": "only the status of the engine (what is installed, what is pending)" },
                    "limit": { "type": "integer", "default": crate::effective_config::u64_de("conversations.transcribe_max_per_run", 1), "description": "the maximum number of files of this run" },
                    "include_recordings": { "type": "boolean", "default": true, "description": "also transcribe the recordings of the phone" }
                }
            }
        },
        {
            "name": "attachments_list",
            "description": "Lists the attachments of a conversation and of a message (the image, the audio and the files of every message), with the signed url of each one. The url is the route that serves the bytes with the ranges that a player needs to seek.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "description": "The service of the conversation (whatsapp, telegram, ...)." },
                    "id": { "type": "string", "description": "The identifier of the conversation." },
                    "message": { "type": "string", "description": "Only the attachments of this message (optional)." }
                },
                "required": ["service", "id"]
            }
        },
        {
            "name": "attachments_vault",
            "description": "The state of the vault of the attachments (every file is addressed by its SHA-256, with a sidecar that says the conversations and the messages it belongs to) and the attachments of a conversation.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "description": "The service of the conversation (optional: all of them)." },
                    "id": { "type": "string", "description": "The identifier of the conversation (optional: all of them)." }
                }
            }
        },
        {
            "name": "attachments_sync",
            "description": "Copies CONTINUOUSLY the media of the apps (WhatsApp, every client of Telegram, Signal, Molly and the recordings of the phone) into the vault of the attachments, addressed by its content: the same file is never duplicated and the copy is idempotent. DRY RUN by default: it says what it WOULD copy; with confirm=true it copies (the budget of the run caps the bytes and the files). It also NOTICES the files that disappeared from the device: the copy stays in the vault and the sidecar gets the moment of the deletion and the place where the file was.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "confirm": { "type": "boolean", "default": false, "description": "true copies; without it nothing is copied (dry run)" },
                    "max_bytes": { "type": "integer", "default": crate::effective_config::u64_de("conversations.attachments_sync_max_bytes", 268435456), "description": "The bytes that this run may write in the vault." },
                    "max_files": { "type": "integer", "default": crate::effective_config::u64_de("conversations.attachments_sync_max_files", 500), "description": "The files that this run may write in the vault." },
                    "include_recordings": { "type": "boolean", "default": true, "description": "Also copy the recordings of the phone." },
                    "detect_deleted": { "type": "boolean", "default": true, "description": "Notice the files that disappeared from the device." }
                }
            }
        },
        {
            "name": "attachments_deleted",
            "description": "Lists the attachments whose ORIGINAL was deleted from the device (the app cleaned it, the owner deleted it or the chat was emptied). The copy stays in the vault: MegaDaemon keeps it and the thread of the conversation says so.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "default": 50, "maximum": 500 },
                    "service": { "type": "string", "description": "Only the deletions of this service." },
                    "conversation": { "type": "string", "description": "Only the deletions of this conversation." }
                }
            }
        },
        {
            "name": "import_conversations",
            "description": "Imports the conversations of every source the daemon can reach into the conversation store, so the search finds them and the digest reads them. Idempotent: importing twice does not duplicate anything. The sources that need the network are only used when they are asked for by name.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string", "description": "Import only this source (sync_store, chat_store, antigravity_sessions, messaging_snapshots, whatsapp, telegram, exports, drive, web_versions)." },
                    "include_network": { "type": "boolean", "default": false, "description": "Also runs the sources that need the network (Drive)." }
                }
            }
        }
    ]);
    // MEASURED (2026-12-04, the boss): the web versions of the services are
    // tools too (web_open, web_eval, web_send, web_login, web_flow,
    // web_recipes, web_status).  They live in their own file (and in their
    // own crate) because they speak a protocol, not because of the
    // conversations.
    if let Some(list) = defs.as_array_mut() {
        if let Some(web) = crate::web_cdp::tool_definitions().as_array() {
            list.extend(web.clone());
        }
    }
    defs
}

/// Despacha las herramientas de sync.
pub fn dispatch(name: &str, args: &Value) -> Option<Value> {
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let n = |k: &str| args.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let b = |k: &str| args.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    match name {
        "sync_conversations" => {
            let services = args.get("services").and_then(|v| v.as_array()).map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect::<Vec<String>>()
            });
            Some(run_sync(services, b("include_cookies")))
        }
        "search_conversations" => {
            let svc = s("service");
            let cuenta = s("account");
            Some(search(
                &s("query"),
                if svc.is_empty() {
                    None
                } else {
                    Some(svc.as_str())
                },
                if cuenta.is_empty() {
                    None
                } else {
                    Some(cuenta.as_str())
                },
                if n("limit") == 0 {
                    crate::effective_config::u64_de("datos.sync_search_default_limit", 20) as usize
                } else {
                    n("limit")
                },
            ))
        }
        "conversation_stats" => Some(status()),
        "sync_accounts" => Some(crate::device_accounts::leer()),
        "list_accounts" => {
            let svc = s("service");
            Some(list_accounts(if svc.is_empty() {
                None
            } else {
                Some(svc.as_str())
            }))
        }
        // The plan of the owner: what is missing for every account of
        // every service and the exact step to click.
        "presion_estado" => Some(crate::presion::tool_estado()),
        "memoria_diagnostico" => Some(crate::memoria_diagnostico::informe()),
        "memoria_reserva" => {
            let (bytes, hay) = crate::sys::memoria::estado();
            if s("accion") == "liberar" {
                let liberados = crate::sys::memoria::liberar();
                Some(
                    serde_json::json!({ "ok": true, "accion": "liberar", "bytes_liberados": liberados }),
                )
            } else {
                Some(serde_json::json!({
                    "ok": true,
                    "bytes": bytes,
                    "reservada": hay,
                    "mb": bytes / (1024 * 1024),
                    "ayuda": "accion=liberar la suelta",
                }))
            }
        }
        "trabajo_pesado" => Some(crate::presion::trabajo_pesado(&s("accion"), &s("nombre"))),
        "accounts_prepare" => {
            let svc = s("service");
            Some(crate::device_accounts::prepare(if svc.is_empty() {
                None
            } else {
                Some(svc.as_str())
            }))
        }
        "attachments_list" => {
            let id = if s("id").is_empty() {
                s("conversation")
            } else {
                s("id")
            };
            Some(crate::attachments::lista(&s("service"), &id, &s("message")))
        }
        "attachments_vault" => {
            let id = if s("id").is_empty() {
                s("conversation")
            } else {
                s("id")
            };
            Some(crate::attachments::boveda(&s("service"), &id))
        }
        "attachments_sync" => Some(crate::attachments_sync::tool(args)),
        "attachments_deleted" => Some(crate::attachments_sync::tool_borrados(args)),
        "whatsapp_estado" => Some(crate::whatsapp_extract::estado()),
        "whatsapp_sync" => Some(crate::whatsapp_extract::extraer(
            if n("max_messages") == 0 {
                crate::whatsapp_extract::NEWEST_PER_CHAT
            } else {
                n("max_messages")
            },
        )),
        "telegram_estado" => Some(crate::telegram_extract::estado()),
        "telegram_sync" => Some(crate::telegram_extract::extraer(
            if n("max_messages") == 0 {
                crate::telegram_extract::NEWEST_PER_CHAT
            } else {
                n("max_messages")
            },
        )),
        "signal_estado" => Some(crate::signal_extract::estado()),
        "signal_sync" => Some(crate::signal_extract::extraer(if n("max_messages") == 0 {
            crate::signal_extract::NEWEST_PER_CHAT
        } else {
            n("max_messages")
        })),
        // The lane of Gmail: the mail of EVERY account of the owner (one
        // token per account, in the vault of the instance).
        "gmail_accounts" => Some(crate::gmail::accounts()),
        // The plan of the consent: the accounts that have a token and the
        // ones that need the consent, with the exact URL of the loopback.
        "gmail_consent_plan" => Some(crate::gmail::consent_plan()),
        "gmail_messages" => Some(crate::gmail::messages(
            &s("account"),
            &s("q"),
            &s("label"),
            if n("max_results") == 0 {
                crate::effective_config::u64_de("gmail.messages_default_limit", 20) as usize
            } else {
                n("max_results")
            },
            &s("page_token"),
        )),
        "gmail_message" => Some(crate::gmail::message(&s("account"), &s("id"))),
        "gmail_search" => Some(crate::gmail::search(
            &s("query"),
            &s("account"),
            if n("max_results") == 0 {
                crate::effective_config::u64_de("gmail.search_default_limit", 20) as usize
            } else {
                n("max_results")
            },
            b("local"),
        )),
        "gmail_sync" => Some(crate::gmail::sync(
            &s("account"),
            if n("max_messages") == 0 {
                crate::effective_config::u64_de("gmail.sync_default_limit", 50) as usize
            } else {
                n("max_messages")
            },
        )),
        "gmail_consent" => {
            let codigo = s("code");
            Some(crate::gmail::consent(
                &s("account"),
                if codigo.is_empty() {
                    None
                } else {
                    Some(codigo.as_str())
                },
            ))
        }
        "contacts_status" => Some(crate::contacts::status()),
        "contacts_sync" => Some(crate::contacts::import()),
        "contacts_search" => Some(crate::contacts::search(
            &s("query"),
            if n("limit") == 0 { 20 } else { n("limit") },
        )),
        "get_conversation" => {
            // MEASURED (2026-12-04, CI): the catalog declared `get_conversation`
            // TWICE (the policy of the harness forbids duplicated names: a client
            // cannot know which one to run) and the second arm was unreachable.
            // One tool, one arm: `id` or `conversation_id`.
            let id = if s("id").is_empty() {
                s("conversation_id")
            } else {
                s("id")
            };
            let cuenta = s("account");
            Some(get_conversation(
                &s("service"),
                &id,
                if cuenta.is_empty() {
                    None
                } else {
                    Some(cuenta.as_str())
                },
            ))
        }
        "claude_reply" => Some(crate::sync_web::service_reply(args)),
        // MEASURED (2026-12-04, lane enviar): the daemon sends through the
        // OFFICIAL client of the phone.  Without confirm=true NOTHING is
        // sent: the answer is the plan of the intents and the taps.
        "send_message" => Some(crate::enviar::send_message(args)),
        "send_attachment" => Some(crate::enviar::send_attachment(args)),
        "send_audio" => Some(crate::enviar::send_audio(args)),
        "enviar_estado" => Some(crate::enviar::estado()),
        "list_conversations" => {
            let svc = s("service");
            let cuenta = s("account");
            Some(list_conversations(
                if svc.is_empty() {
                    None
                } else {
                    Some(svc.as_str())
                },
                if cuenta.is_empty() {
                    None
                } else {
                    Some(cuenta.as_str())
                },
                if n("limit") == 0 {
                    crate::effective_config::u64_de("datos.sync_list_default_limit", 50) as usize
                } else {
                    n("limit")
                },
            ))
        }
        "sync_web_conversations" => {
            if b("harvest_first") {
                let _ = crate::sync_web::harvest_sessions();
            }
            let services = args.get("services").and_then(|v| v.as_array()).map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect::<Vec<String>>()
            });
            Some(crate::sync_web::web_pull(services))
        }
        "harvest_sessions" => Some(crate::sync_web::harvest_sessions()),
        "ingest_export" => Some(crate::sync_web::ingest_export(&s("path"))),
        "conversation_hub" => Some(crate::conversation_hub::inventory()),
        "transcribe_audios" => Some(crate::transcripcion::tool(args)),
        "import_conversations" => {
            let source = s("source");
            if source.is_empty() {
                let mut opts = crate::conversation_hub::default_options();
                opts.include_network = b("include_network");
                Some(crate::conversation_hub::import_all(&opts))
            } else {
                Some(crate::conversation_hub::import_source(&source))
            }
        }
        // MEASURED (2026-12-04): the web versions (web_open, web_eval,
        // web_send, web_login, web_flow, web_recipes, web_status) are the
        // last of the chain: the other registries keep their names.
        _ => crate::web_cdp::dispatch(name, args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokeniza_sin_puntuacion() {
        let t = tokenize("¿Cómo estás, Gemini 2.5?");
        assert!(t.contains(&"cómo".to_string()));
        assert!(t.contains(&"estás".to_string()));
        assert!(t.contains(&"gemini".to_string()));
        assert!(!t.iter().any(|x| x == "2.5"));
    }

    #[test]
    fn la_clave_de_almacen_es_unica_por_servicio_y_cuenta() {
        // Without an account the key is the one of always; with an account,
        // the one of the account (two accounts never mix).
        assert_ne!(key("chatgpt", "", "x"), key("claude", "", "x"));
        assert_eq!(key("kimi", "", "abc"), "kimi::abc");
        assert_eq!(key("kimi", "c1", "abc"), "kimi::c1::abc");
        assert_ne!(key("kimi", "c1", "abc"), key("kimi", "c2", "abc"));
    }

    #[test]
    fn todas_las_herramientas_de_sync_declaran_servicios_validos() {
        let defs = tool_definitions();
        for d in defs.as_array().unwrap() {
            if let Some(props) = d["inputSchema"]["properties"].as_object() {
                if let Some(svc) = props.get("service") {
                    if let Some(en) = svc.get("enum").and_then(|e| e.as_array()) {
                        for e in en {
                            let name = e.as_str().unwrap();
                            assert!(
                                SERVICES.contains(&name) || SERVICIOS_DE_MENSAJERIA.contains(&name),
                                "servicio desconocido: {}",
                                name
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn el_extractor_va_embebido_y_no_vacio() {
        assert!(EXTRACTOR_SRC.len() > 5000);
        assert!(EXTRACTOR_SRC.contains("extract_claude"));
        assert!(EXTRACTOR_SRC.contains("extract_deepseek"));
        assert!(EXTRACTOR_SRC.contains("extract_kimi"));
        assert!(EXTRACTOR_SRC.contains("extract_chatgpt"));
    }

    #[test]
    fn la_busqueda_ignora_consultas_vacias() {
        let r = search("   ", None, None, 10);
        assert_eq!(r["hits"].as_array().unwrap().len(), 0);
        assert_eq!(r["ok"], json!(true));
    }
}
