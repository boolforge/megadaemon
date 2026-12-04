//! The conversations of Telegram: taken from the device, in clear, and put
//! into the conversation store.
//!
//! WHICH CLIENTS
//! -------------
//! The daemon reads the WHOLE family of clients of Telegram that the owner
//! has installed.  The clients are NOT a fixed list: the directories of the
//! device are listed and the database of every package that has one is
//! found, so a fork that nobody knew (Nagram X, re_telegram, Nekochat, ...)
//! is read like the official one.
//!
//!   * the official client of Telegram for Android
//!     (`org.telegram.messenger`): the database is `files/cache4.db`
//!     (+ `-wal`, `-shm`), a SQLite IN CLEAR with about 120 tables.  The
//!     text of the messages is NOT in a column: it is inside the BLOB
//!     `data` of `messages_v2`, a `TLRPC.Message` serialized in TL (see
//!     `telegram_tl`).
//!   * the forks of that engine (Nagram, Nagram X, Nekogram, Nekochat,
//!     re_telegram, ...): the same database and the same schema.
//!   * AyuGram (`com.radolyn.ayugram`): it has its own Room database
//!     (`databases/ayu-data*`) with the text of the messages IN CLEAR.
//!   * Telegram X (`org.telegram.x`): the database of TDLib is ENCRYPTED.
//!     It is only read when its key is available; otherwise the report says
//!     so and NOTHING is invented.
//!
//! The engine of a database is decided by its SCHEMA (the introspection of
//! the real tables), not by the name of the package.
//!
//! THE CURSOR
//! ----------
//! One cursor per chat: the first import reads the NEWEST messages of every
//! chat (a conversation whose last message is of 2023 is useless), and the
//! next ones read only what is newer than the cursor of that chat.
//!
//! THE ATTACHMENTS
//! ----------------
//! The media of the messages lives in the media directory of the package
//! (`/storage/emulated/0/Android/media/<package>`).  The file of a message
//! is found by the local identifier that the client writes inside the BLOB
//! of the media, so the attachment is attached to ITS message and not to
//! another one.
//!
//! Nothing is translated: the text of every message is stored as it is.

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The magic of a SQLite file.
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

/// The messages the first import reads of EVERY chat (the newest ones).
pub const NEWEST_PER_CHAT: usize = 200;

/// The engine that writes the database of a client.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motor {
    /// The engine of Telegram for Android (the official client and its
    /// forks): the text of the messages is inside a BLOB of TL.
    #[default]
    TgAndroid,
    /// The Room database of AyuGram (and any fork that keeps the text in a
    /// clear column): the text is in clear.
    AyuGram,
    /// The database of TDLib (Telegram X): it is encrypted.
    Tdlib,
}

impl Motor {
    /// The stable name of the engine.
    pub fn as_str(&self) -> &'static str {
        match self {
            Motor::TgAndroid => "tg_android",
            Motor::AyuGram => "ayugram_room",
            Motor::Tdlib => "tdlib",
        }
    }
}

/// One client of the family of Telegram that the daemon knows about.
///
/// The list is only a HINT: the device can have more clients (forks) and
/// they are discovered by their database.
#[derive(Clone, Copy, Debug)]
pub struct Cliente {
    /// The service in the store.
    pub servicio: &'static str,
    /// The package of the app.
    pub paquete: &'static str,
    /// The engine that writes the database.
    pub motor: Motor,
}

impl Cliente {
    /// The directory of the app in the device.
    pub fn base(&self) -> String {
        format!("{}/{}", raiz_datos(), self.paquete)
    }
}

/// The root of the data of the apps of the device.
///
/// MEASURED (2026-12-04): it is `/data/data` on the phone.  The
/// environment variable exists so the tests can point the extractor at a
/// temporary tree instead of the real device.
fn raiz_datos() -> String {
    std::env::var("MD_TELEGRAM_DATA_ROOT").unwrap_or_else(|_| "/data/data".to_string())
}

/// The clients the daemon knows about.
///
/// MEASURED (2026-12-04, the phone): the owner has the official client,
/// Nagram X (`fork.risin42.nagramx`), `nep.timeline.re_telegram` and
/// `app.auriel.realm.nekochat`, plus AyuGram and Telegram X in other
/// devices.  Every one of them uses the engine of Telegram for Android
/// except AyuGram (its own Room) and Telegram X (TDLib).
pub const CLIENTES: &[Cliente] = &[
    Cliente {
        servicio: "telegram",
        paquete: "org.telegram.messenger",
        motor: Motor::TgAndroid,
    },
    Cliente {
        servicio: "telegram",
        paquete: "fork.risin42.nagramx",
        motor: Motor::TgAndroid,
    },
    Cliente {
        servicio: "telegram",
        paquete: "nep.timeline.re_telegram",
        motor: Motor::TgAndroid,
    },
    Cliente {
        servicio: "telegram",
        paquete: "app.auriel.realm.nekochat",
        motor: Motor::TgAndroid,
    },
    Cliente {
        servicio: "telegram",
        paquete: "nu.gpu.nagram",
        motor: Motor::TgAndroid,
    },
    Cliente {
        servicio: "telegram",
        paquete: "tw.nekomimi.nekogram",
        motor: Motor::TgAndroid,
    },
    Cliente {
        servicio: "telegram",
        paquete: "tw.nekomimi.nekogram.beta",
        motor: Motor::TgAndroid,
    },
    Cliente {
        servicio: "telegram",
        paquete: "com.radolyn.ayugram",
        motor: Motor::AyuGram,
    },
    Cliente {
        servicio: "telegram",
        paquete: "org.telegram.x",
        motor: Motor::Tdlib,
    },
];

// ─────────────────────────────────────────────────────────────────────────────
// The state directory: the cursors and the copies of the databases.
// ─────────────────────────────────────────────────────────────────────────────

/// The directory of the work files (0600, under the state directory).
fn dir_trabajo() -> PathBuf {
    let d = PathBuf::from(format!("{}/telegram", crate::cockpit_server::state_dir()));
    let _ = std::fs::create_dir_all(&d);
    d
}

/// The file with the cursors and the marks of the last import.
fn cursor_path() -> PathBuf {
    dir_trabajo().join("cursor.json")
}

/// The cursor of every chat: the date of the newest message read.
pub type Cursores = BTreeMap<i64, i64>;

/// Reads the cursors of the last import.
pub fn leer_cursores() -> Cursores {
    let v = std::fs::read_to_string(cursor_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or(Value::Null);
    let mut out: Cursores = BTreeMap::new();
    if let Some(m) = v["cursors"].as_object() {
        for (k, val) in m {
            if let (Ok(id), Some(ts)) = (k.parse::<i64>(), val.as_i64()) {
                out.insert(id, ts);
            }
        }
    }
    out
}

/// Whether the cursor was written by the current mode (the newest messages
/// of every chat).  A cursor of another mode makes the next run a first run.
fn cursor_es_reciente() -> bool {
    std::fs::read_to_string(cursor_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["modo"].as_str().map(|m| m == "recientes"))
        .unwrap_or(false)
}

/// Reads the marks of the sources of the last import.
fn leer_marcas() -> BTreeMap<String, String> {
    let v = std::fs::read_to_string(cursor_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or(Value::Null);
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    if let Some(m) = v["marcas"].as_object() {
        for (k, val) in m {
            if let Some(s) = val.as_str() {
                out.insert(k.clone(), s.to_string());
            }
        }
    }
    out
}

/// Saves the cursors and the marks of the last import.
fn guardar_cursores(cursores: &Cursores, marcas: &BTreeMap<String, String>, chats: usize) {
    let mapa: serde_json::Map<String, Value> = cursores
        .iter()
        .map(|(id, ts)| (id.to_string(), json!(ts)))
        .collect();
    let marcas_json: serde_json::Map<String, Value> = marcas
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    let v = json!({
        "modo": "recientes",
        "chats": chats,
        "cursors": Value::Object(mapa),
        "marcas": Value::Object(marcas_json),
    });
    let _ = std::fs::write(cursor_path(), v.to_string());
}

/// `(mtime, bytes)` of a file.
///
/// MEASURED (2026-12-04): the mtime is in NANOSECONDS: with seconds the
/// mark of a database that grew inside the same second did not change and
/// the import was skipped with new messages inside.
fn marca_de(path: &Path) -> (u64, u64) {
    match std::fs::metadata(path) {
        Ok(m) => (
            m.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0),
            m.len(),
        ),
        Err(_) => (0, 0),
    }
}

/// The mark of a source: the database AND its WAL (the newest messages live
/// in the WAL, so a database whose main file has not changed can still have
/// new messages).
fn marca_fuente(db: &Path) -> String {
    let (m, b) = marca_de(db);
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    let (mw, bw) = marca_de(&wal);
    format!("{}:{}:{}:{}", m, b, mw, bw)
}

// ─────────────────────────────────────────────────────────────────────────────
// The device: which clients are installed and where their database is.
// ─────────────────────────────────────────────────────────────────────────────

/// The names of the entries of a directory (read-only).
///
/// The daemon reads the filesystem of the phone directly; when it cannot
/// (the permissions of another app) it asks the root shell of the device,
/// which is what the owner asked for: a READ-ONLY look at the directories.
fn listar(dir: &Path, con_raiz: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(entradas) = std::fs::read_dir(dir) {
        for e in entradas.flatten() {
            out.push(e.file_name().to_string_lossy().to_string());
        }
        out.sort();
        return out;
    }
    if !con_raiz {
        // The root shell is NOT asked for every package of the device: it
        // costs a process per directory.
        return out;
    }
    let script = format!(
        "ls -1 {} 2>/dev/null",
        crate::android::sh_quote(&dir.display().to_string())
    );
    let r = crate::android::root_exec(&script, 20_000, 200_000);
    for linea in r.stdout.lines() {
        let nombre = linea.trim();
        if !nombre.is_empty() {
            out.push(nombre.to_string());
        }
    }
    out.sort();
    out
}

/// The packages of the device that can have a database of Telegram.
///
/// The known clients come first and then EVERY installed package: the forks
/// are not a list that somebody has to maintain, they are discovered.
fn descubrir_paquetes() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let anadir = |nombre: String, out: &mut Vec<String>| {
        if !nombre.is_empty() && !out.contains(&nombre) {
            out.push(nombre);
        }
    };
    for c in CLIENTES {
        anadir(c.paquete.to_string(), &mut out);
    }
    let raiz = PathBuf::from(raiz_datos());
    let mut nombres = listar(&raiz, false);
    if nombres.is_empty() {
        // The daemon without permissions on the data of the apps: the root
        // shell of the device is asked (one call, not one per package).
        nombres = listar(&raiz, true);
    }
    for nombre in nombres {
        // A package of Android has a dot in its name.
        if !nombre.contains('.') {
            continue;
        }
        anadir(nombre, &mut out);
    }
    out
}

/// The candidate databases of a package, in the order they are tried.
///
/// The NAMES are only a PREFERENCE: the schema of the copy is what decides
/// whether a file is the database of a client of Telegram.
fn candidatas_de(paquete: &str, con_raiz: bool) -> Vec<PathBuf> {
    let base = PathBuf::from(raiz_datos()).join(paquete);
    let mut out: Vec<PathBuf> = Vec::new();
    // The database of the engine of Telegram for Android.
    for dir in ["files", "cache", "databases"] {
        for nombre in listar(&base.join(dir), con_raiz) {
            if nombre == "cache4.db" || (nombre.starts_with("cache") && nombre.ends_with(".db")) {
                let ruta = base.join(dir).join(&nombre);
                if es_sqlite(&ruta) {
                    out.push(ruta);
                }
            }
        }
    }
    // The Room database of AyuGram.
    for nombre in listar(&base.join("databases"), con_raiz) {
        if nombre.starts_with("ayu-data") {
            let ruta = base.join("databases").join(&nombre);
            if es_sqlite(&ruta) {
                out.push(ruta);
            }
        }
    }
    // The database of TDLib (Telegram X): one directory per account.
    for nombre in listar(&base.join("files"), con_raiz) {
        if !nombre.starts_with("tdlib") {
            continue;
        }
        let dir = base.join("files").join(&nombre);
        for fichero in listar(&dir, con_raiz) {
            if fichero == "db.sqlite" {
                let ruta = dir.join(&fichero);
                if es_sqlite(&ruta) {
                    out.push(ruta);
                }
            }
        }
    }
    out
}

/// Whether a file is a SQLite database (the header is checked).
fn es_sqlite(ruta: &Path) -> bool {
    let mut head = [0u8; 16];
    match std::fs::File::open(ruta) {
        Ok(mut f) => f.read_exact(&mut head).is_ok() && head == *SQLITE_MAGIC,
        Err(_) => false,
    }
}

/// Copies a file with 0600 permissions.
fn copiar(origen: &Path, destino: &Path) -> Result<u64, String> {
    let datos = std::fs::read(origen).map_err(|e| format!("{}: {}", origen.display(), e))?;
    std::fs::write(destino, &datos).map_err(|e| format!("{}: {}", destino.display(), e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(destino, std::fs::Permissions::from_mode(0o600));
    }
    Ok(datos.len() as u64)
}

/// Copies a database WITH its WAL and its SHM.
///
/// The WAL is not optional: the newest messages of the client live there
/// until the checkpoint, so a copy without it loses the last messages.
fn copiar_con_wal(origen: &Path, destino: &Path) -> Result<u64, String> {
    let bytes = match copiar(origen, destino) {
        Ok(b) => b,
        Err(e) => {
            // The daemon without permissions on the data of the app: the root
            // shell of the device copies it.
            let script = format!(
                "cat {} > {} 2>/dev/null",
                crate::android::sh_quote(&origen.display().to_string()),
                crate::android::sh_quote(&destino.display().to_string())
            );
            let _ = crate::android::root_exec(&script, 300_000, 200_000);
            let bytes = std::fs::metadata(destino).map(|m| m.len()).unwrap_or(0);
            if bytes == 0 {
                return Err(e);
            }
            bytes
        }
    };
    for sufijo in ["-wal", "-shm"] {
        let o = PathBuf::from(format!("{}{}", origen.display(), sufijo));
        if o.is_file() {
            let _ = copiar(
                &o,
                &PathBuf::from(format!("{}{}", destino.display(), sufijo)),
            );
        }
    }
    Ok(bytes)
}

// ─────────────────────────────────────────────────────────────────────────────
// The media of the messages.
// ─────────────────────────────────────────────────────────────────────────────

/// The root of the media of the apps of the device.
///
/// MEASURED (2026-12-04, the phone): it is `/storage/emulated/0/Android/media`
/// and every package has its own directory there.  The environment variable
/// exists so the tests can point the extractor at a temporary tree.
fn raiz_media() -> String {
    std::env::var("MD_TELEGRAM_MEDIA_ROOT")
        .unwrap_or_else(|_| "/storage/emulated/0/Android/media".to_string())
}

/// The directory of the media of a package.
fn dir_media(paquete: &str) -> PathBuf {
    PathBuf::from(format!("{}/{}", raiz_media(), paquete))
}

/// The local identifier of a file of the media.
///
/// The client names the media `<volume>_<local id>.<extension>` (for
/// example `-2147483648_1234567890.jpg`): the local identifier is the last
/// number of the name.
fn id_local(nombre: &str) -> Option<i64> {
    let sin_extension = match nombre.rfind('.') {
        Some(i) if i > 0 => &nombre[..i],
        _ => nombre,
    };
    let mut id: Option<i64> = None;
    for parte in sin_extension.split('_') {
        if let Ok(n) = parte.parse::<i64>() {
            if n > 0 {
                id = Some(n);
            }
        }
    }
    id
}

/// The files of the media of a package, by local identifier.
///
/// MEASURED (2026-12-04, the phone): the media of the official client and
/// of Nagram X is ONE LEVEL DEEPER than the package: the files are in
/// "<package>/Telegram/Telegram Images/..." and the index that only looked
/// at the package found NOTHING (so no Telegram message had ever been
/// attached to its media).  The index walks the tree.
fn indice_media(paquete: &str) -> BTreeMap<i64, PathBuf> {
    let mut out: BTreeMap<i64, PathBuf> = BTreeMap::new();
    let dir = dir_media(paquete);
    let mut pendientes: Vec<(PathBuf, usize)> = vec![(dir, 0)];
    while let Some((d, nivel)) = pendientes.pop() {
        if nivel > 3 {
            continue;
        }
        for nombre in listar(&d, false) {
            let ruta = d.join(&nombre);
            if ruta.is_dir() {
                pendientes.push((ruta, nivel + 1));
                continue;
            }
            if !ruta.is_file() {
                continue;
            }
            if let Some(id) = id_local(&nombre) {
                out.entry(id).or_insert(ruta);
            }
        }
    }
    out
}

/// The attachments of a message: the files of the media whose local
/// identifier is written inside the BLOB of the media.
///
/// The BLOB is scanned (the local identifier is a `long` of the
/// serialization of TL) and the identifiers that are NOT of the media are
/// ignored, so a file is only attached to the message that owns it.
///
/// The file is copied into the vault of the attachments (content addressed):
/// the route serves it from there and it survives the cleanup of the app.
/// The copy has a budget: the media of a client can be many gigabytes.
fn adjuntos(
    blob: &[u8],
    indice: &BTreeMap<i64, PathBuf>,
    service: &str,
    conversacion: &str,
    mensaje: &str,
    presupuesto: &mut u64,
) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    if indice.is_empty() || blob.len() < 8 {
        return out;
    }
    let mut vistos: BTreeSet<i64> = BTreeSet::new();
    for pos in 0..=blob.len().saturating_sub(8) {
        let mut a = [0u8; 8];
        a.copy_from_slice(&blob[pos..pos + 8]);
        let id = i64::from_le_bytes(a);
        let Some(ruta) = indice.get(&id) else {
            continue;
        };
        if !vistos.insert(id) {
            continue;
        }
        let bytes = std::fs::metadata(ruta).map(|m| m.len()).unwrap_or(0);
        let nombre = ruta
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let mime = crate::attachments_vault::mime_de_extension(&nombre);
        let mut adjunto = json!({
            "path": ruta.display().to_string(),
            "name": nombre.clone(),
            "bytes": bytes,
            "mime": mime,
            "sha256": "",
            "vault": false,
        });
        if *presupuesto > 0 {
            if let Ok(v) = crate::attachments_vault::ingesta_fichero(
                ruta,
                service,
                conversacion,
                mensaje,
                &nombre,
                mime,
            ) {
                *presupuesto = presupuesto.saturating_sub(bytes);
                adjunto = v;
            }
        }
        out.push(adjunto);
        if out.len() >= 8 {
            break;
        }
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────────
// The schema: discovered by introspection, never assumed.
// ─────────────────────────────────────────────────────────────────────────────

/// The schema of the database of a client.
#[derive(Clone, Debug, Default)]
pub struct Esquema {
    /// The engine that wrote the database.
    pub motor: Motor,
    /// The table of the messages.
    pub tabla_mensajes: String,
    /// The column of the identifier of the message.
    pub col_id: String,
    /// The column of the chat (the peer).
    pub col_chat: String,
    /// The column of the date.
    pub col_fecha: String,
    /// The column of the BLOB of the message (the official engine) or of the
    /// text in clear (AyuGram).
    pub col_datos: String,
    /// The column of the media of the message (when there is one).
    pub col_media: Option<String>,
    /// The column that says whether the message was sent by this device.
    pub col_salida: Option<String>,
    /// The column of the caption of the media (only AyuGram has one).
    pub col_leyenda: Option<String>,
    /// `true` when the text is in a clear column and not in a BLOB.
    pub texto_en_claro: bool,
    /// The table of the chats (the groups and the channels).
    pub tabla_chats: Option<String>,
    /// The column of the title of the chat.
    pub col_titulo: Option<String>,
    /// The table of the users.
    pub tabla_usuarios: Option<String>,
    /// The column of the name of the user.
    pub col_nombre: Option<String>,
    /// The table of the dialogs (the list of chats of the app).
    pub tabla_dialogos: Option<String>,
}

/// An identifier of SQL, quoted.
fn ident(nombre: &str) -> String {
    format!("\"{}\"", nombre.replace('"', "\"\""))
}

/// The tables of a database.
fn tablas(conn: &rusqlite::Connection) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let Ok(mut stmt) = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'") else {
        return out;
    };
    if let Ok(filas) = stmt.query_map([], |row| row.get::<_, String>(0)) {
        for f in filas.flatten() {
            out.push(f);
        }
    }
    out
}

/// The columns of a table: the name and the type.
fn columnas(conn: &rusqlite::Connection, tabla: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info({})", ident(tabla))) else {
        return out;
    };
    if let Ok(filas) = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(1)?, row.get::<_, String>(2)?))
    }) {
        for f in filas.flatten() {
            out.push(f);
        }
    }
    out
}

/// The first column of `cols` that is one of `candidatas`.
fn primera(cols: &[(String, String)], candidatas: &[&str]) -> Option<String> {
    candidatas
        .iter()
        .find(|c| cols.iter().any(|(x, _)| x.eq_ignore_ascii_case(c)))
        .map(|c| c.to_string())
}

/// The first column of `cols` whose name contains one of `patrones`.
fn primera_por_patron(cols: &[(String, String)], patrones: &[&str]) -> Option<String> {
    cols.iter()
        .find(|(c, _)| {
            let l = c.to_lowercase();
            patrones.iter().any(|p| l.contains(p))
        })
        .map(|(c, _)| c.clone())
}

/// The type of a column, in lower case.
fn tipo_de(cols: &[(String, String)], nombre: &str) -> String {
    cols.iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(nombre))
        .map(|(_, t)| t.to_lowercase())
        .unwrap_or_default()
}

/// The engine of a database, decided by its SCHEMA.
///
/// The engine is NOT decided by the name of the package: a fork of the
/// official client writes the same tables and the engine is the same.
pub fn detectar_motor(conn: &rusqlite::Connection) -> Option<Motor> {
    let tablas = tablas(conn);
    let tabla = ["messages_v2", "messages", "message"]
        .iter()
        .find(|t| tablas.iter().any(|x| x == *t))?;
    let cols = columnas(conn, tabla);
    // The text inside a BLOB: the engine of Telegram for Android.
    if let Some(c) = primera(&cols, &["data", "message_data", "blob"]) {
        if tipo_de(&cols, &c).contains("blob") {
            return Some(Motor::TgAndroid);
        }
    }
    // The text in a clear column: the Room of AyuGram.
    if let Some(c) = primera(&cols, &["text", "message", "message_text", "text_message", "body"]) {
        let tipo = tipo_de(&cols, &c);
        if tipo.contains("text") || tipo.is_empty() {
            return Some(Motor::AyuGram);
        }
    }
    // The content of TDLib.
    if let Some(c) = primera(&cols, &["content"]) {
        if tipo_de(&cols, &c).contains("text") {
            return Some(Motor::Tdlib);
        }
    }
    None
}

/// Discovers the schema of the database of a client.
///
/// The schema of the official client changed between versions (`messages`
/// became `messages_v2`), so the tables and the columns are looked for.
pub fn descubrir_esquema(conn: &rusqlite::Connection, motor: Motor) -> Result<Esquema, String> {
    let tablas = tablas(conn);
    let mut esquema = Esquema {
        motor,
        ..Esquema::default()
    };
    match motor {
        Motor::TgAndroid => {
            esquema.tabla_mensajes = ["messages_v2", "messages"]
                .iter()
                .find(|t| tablas.iter().any(|x| x == *t))
                .ok_or_else(|| "there is no table of messages in this database".to_string())?
                .to_string();
            let cols = columnas(conn, &esquema.tabla_mensajes);
            esquema.col_id = primera(&cols, &["mid", "id", "msg_id", "message_id"])
                .ok_or_else(|| "the table of messages has no identifier column".to_string())?;
            esquema.col_chat = primera(&cols, &["uid", "peer_id", "chat_id", "dialog_id"])
                .ok_or_else(|| "the table of messages has no chat column".to_string())?;
            esquema.col_fecha =
                primera(&cols, &["date", "msg_date", "timestamp", "time", "message_date"])
                    .ok_or_else(|| "the table of messages has no date column".to_string())?;
            esquema.col_datos = primera(&cols, &["data", "message_data", "blob"])
                .ok_or_else(|| "the table of messages has no data column".to_string())?;
            esquema.col_media = primera(&cols, &["media"]);
            esquema.col_salida = primera(&cols, &["out", "is_outgoing", "outgoing"]);
            esquema.texto_en_claro = false;
        }
        Motor::AyuGram => {
            esquema.tabla_mensajes = [
                "messages",
                "messages_v2",
                "ayu_messages",
                "saved_messages",
                "message",
            ]
            .iter()
            .find(|t| tablas.iter().any(|x| x == *t))
            .ok_or_else(|| "there is no table of messages in this database".to_string())?
                .to_string();
            let cols = columnas(conn, &esquema.tabla_mensajes);
            esquema.col_datos = primera(&cols, &["text", "message", "message_text", "text_message", "body"])
                .or_else(|| primera_por_patron(&cols, &["text", "message"]))
                .ok_or_else(|| "the table of messages has no text column".to_string())?;
            esquema.col_leyenda = primera(&cols, &["caption", "media_caption", "caption_text"]);
            esquema.col_id = primera(&cols, &["message_id", "mid", "id", "msg_id"])
                .ok_or_else(|| "the table of messages has no identifier column".to_string())?;
            esquema.col_chat = primera(&cols, &["chat_id", "peer_id", "dialog_id", "chat"])
                .ok_or_else(|| "the table of messages has no chat column".to_string())?;
            esquema.col_fecha =
                primera(&cols, &["date", "message_date", "timestamp", "date_created", "time"])
                    .ok_or_else(|| "the table of messages has no date column".to_string())?;
            esquema.col_media = primera(&cols, &["media", "media_path", "file_path"]);
            esquema.col_salida = primera(&cols, &["is_outgoing", "out", "outgoing", "is_out"]);
            esquema.texto_en_claro = true;
        }
        Motor::Tdlib => {
            // The schema of TDLib is NOT known (it is the database of the
            // engine, not of the app): the same discovery is used.
            esquema.tabla_mensajes = ["messages", "message"]
                .iter()
                .find(|t| tablas.iter().any(|x| x == *t))
                .ok_or_else(|| "there is no table of messages in this database".to_string())?
                .to_string();
            let cols = columnas(conn, &esquema.tabla_mensajes);
            esquema.col_id = primera(&cols, &["id", "message_id", "mid"])
                .ok_or_else(|| "the table of messages has no identifier column".to_string())?;
            esquema.col_chat = primera(&cols, &["chat_id", "peer_id", "dialog_id"])
                .ok_or_else(|| "the table of messages has no chat column".to_string())?;
            esquema.col_fecha = primera(&cols, &["date", "message_date", "timestamp", "time"])
                .ok_or_else(|| "the table of messages has no date column".to_string())?;
            esquema.col_datos = primera(&cols, &["content", "text", "message"])
                .ok_or_else(|| "the table of messages has no content column".to_string())?;
            esquema.col_salida = primera(&cols, &["is_outgoing", "out", "outgoing"]);
            esquema.texto_en_claro = true;
        }
    }
    // The tables of the names (they are in clear in the official client).
    esquema.tabla_chats = ["chats", "chat"]
        .iter()
        .find(|t| tablas.iter().any(|x| x == *t))
        .map(|t| t.to_string());
    esquema.tabla_usuarios = ["users", "user"]
        .iter()
        .find(|t| tablas.iter().any(|x| x == *t))
        .map(|t| t.to_string());
    esquema.tabla_dialogos = ["dialogs", "dialog"]
        .iter()
        .find(|t| tablas.iter().any(|x| x == *t))
        .map(|t| t.to_string());
    if let Some(t) = esquema.tabla_chats.clone() {
        esquema.col_titulo = primera(&columnas(conn, &t), &["name", "title", "chat_name"]);
    }
    if let Some(t) = esquema.tabla_usuarios.clone() {
        esquema.col_nombre = primera(&columnas(conn, &t), &["name", "title", "first_name"]);
    }
    Ok(esquema)
}

// ─────────────────────────────────────────────────────────────────────────────
// Reading the conversations.
// ─────────────────────────────────────────────────────────────────────────────

/// What one read produced.
#[derive(Clone, Debug, Default)]
pub struct Lectura {
    /// The conversations, in the schema of the store.
    pub conversaciones: Vec<Value>,
    /// The new cursor of every chat.
    pub cursores: Cursores,
    /// How many messages were read.
    pub leidos: usize,
    /// How many messages were skipped (their BLOB could not be read).
    pub omitidos: usize,
    /// How many messages had no text (a sticker, a message of the service).
    pub sin_texto: usize,
    /// How many messages were read with the identifier validated against
    /// the row.
    pub exactos: usize,
    /// How many messages had an attachment of the media.
    pub con_adjuntos: usize,
}

/// A value of SQLite as an integer.
fn a_i64(v: &rusqlite::types::Value) -> Option<i64> {
    match v {
        rusqlite::types::Value::Integer(n) => Some(*n),
        rusqlite::types::Value::Real(f) => Some(*f as i64),
        rusqlite::types::Value::Text(t) => t.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// A value of SQLite as text.
fn a_texto(v: &rusqlite::types::Value) -> String {
    match v {
        rusqlite::types::Value::Text(t) => t.clone(),
        rusqlite::types::Value::Integer(n) => n.to_string(),
        rusqlite::types::Value::Real(f) => f.to_string(),
        rusqlite::types::Value::Blob(b) => String::from_utf8_lossy(b).to_string(),
        rusqlite::types::Value::Null => String::new(),
    }
}

/// A value of SQLite as bytes (the BLOB of the message).
fn a_bytes(v: &rusqlite::types::Value) -> &[u8] {
    match v {
        rusqlite::types::Value::Blob(b) => b.as_slice(),
        rusqlite::types::Value::Text(t) => t.as_bytes(),
        _ => &[],
    }
}

/// The chats of the database.
fn lista_chats(conn: &rusqlite::Connection, esquema: &Esquema) -> Vec<i64> {
    let mut out: BTreeSet<i64> = BTreeSet::new();
    let sql = format!(
        "SELECT DISTINCT {} FROM {}",
        ident(&esquema.col_chat),
        ident(&esquema.tabla_mensajes)
    );
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(filas) = stmt.query_map([], |row| row.get::<_, i64>(0)) {
            for f in filas.flatten() {
                out.insert(f);
            }
        }
    }
    // The dialogs of the app: a chat with no message still exists.
    if let Some(tabla) = &esquema.tabla_dialogos {
        let cols = columnas(conn, tabla);
        if let Some(did) = primera(&cols, &["did", "dialog_id", "peer_id", "uid", "id"]) {
            let sql = format!("SELECT {} FROM {}", ident(&did), ident(tabla));
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(filas) = stmt.query_map([], |row| row.get::<_, i64>(0)) {
                    for f in filas.flatten() {
                        out.insert(f);
                    }
                }
            }
        }
    }
    out.into_iter().collect()
}

/// The name stored by the client for a user (`first;;;last`).
///
/// MEASURED (2026-12-04, the phone, Nagram X): `users.name` is ALWAYS two
/// parts joined by `;;;` (18,152 rows, none with three), so the raw value is
/// split and joined again instead of being shown as it is stored.
fn nombre_de_usuario(raw: &str) -> String {
    raw.split(";;;")
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<&str>>()
        .join(" ")
}

/// The titles of the chats (the names of the users and of the groups are in
/// clear in the official client).
fn titulos(conn: &rusqlite::Connection, esquema: &Esquema) -> BTreeMap<i64, String> {
    let mut out: BTreeMap<i64, String> = BTreeMap::new();
    // The groups and the channels: the title of the chat.
    if let (Some(tabla), Some(col)) = (&esquema.tabla_chats, &esquema.col_titulo) {
        let cols = columnas(conn, tabla);
        if let Some(id_col) = primera(&cols, &["uid", "id", "user_id", "chat_id"]) {
            let sql = format!(
                "SELECT {}, {} FROM {}",
                ident(&id_col),
                ident(col),
                ident(tabla)
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(filas) = stmt.query_map([], |row| {
                    let id = row.get::<_, i64>(0)?;
                    let name = row.get::<_, Option<String>>(1)?;
                    Ok((id, name))
                }) {
                    for (id, name) in filas.flatten() {
                        let name = name.unwrap_or_default();
                        if name.trim().is_empty() {
                            continue;
                        }
                        // MEASURED (2026-12-04, the phone): `messages_v2.uid` is
                        // NEGATIVE for a group or a channel and `chats.uid`
                        // keeps the same id as POSITIVE (62 of 62 on the
                        // official client, 0 by the exact uid): the title is
                        // indexed by the id, by its absolute value and by its
                        // NEGATIVE, because the chat is looked up with the uid
                        // of the MESSAGES.  A group stops being a number.
                        out.insert(id.abs(), name.clone());
                        out.insert(-id, name.clone());
                        out.entry(id).or_insert(name);
                    }
                }
            }
        }
    }
    // The contacts the owner saved in Telegram: the first and the last name.
    //
    // MEASURED (2026-12-04, the boss): the conversations showed ids and raw
    // names; the name the owner saved in the app is a NAME and wins over
    // the raw one of the table of the users.
    {
        let sql = "SELECT uid, fname, sname FROM user_contacts_v7";
        if let Ok(mut stmt) = conn.prepare(sql) {
            if let Ok(filas) = stmt.query_map([], |row| {
                let id = row.get::<_, i64>(0)?;
                let fname = row.get::<_, Option<String>>(1)?;
                let sname = row.get::<_, Option<String>>(2)?;
                Ok((id, fname, sname))
            }) {
                for (id, fname, sname) in filas.flatten() {
                    let nombre = format!(
                        "{} {}",
                        fname.unwrap_or_default(),
                        sname.unwrap_or_default()
                    );
                    let nombre = nombre.trim();
                    if !nombre.is_empty() {
                        out.insert(id, nombre.to_string());
                    }
                }
            }
        }
    }
    // The rest of the users: `first;;;last`.
    if let (Some(tabla), Some(col)) = (&esquema.tabla_usuarios, &esquema.col_nombre) {
        let cols = columnas(conn, tabla);
        if let Some(id_col) = primera(&cols, &["uid", "id", "user_id", "chat_id"]) {
            let sql = format!(
                "SELECT {}, {} FROM {}",
                ident(&id_col),
                ident(col),
                ident(tabla)
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(filas) = stmt.query_map([], |row| {
                    let id = row.get::<_, i64>(0)?;
                    let name = row.get::<_, Option<String>>(1)?;
                    Ok((id, name))
                }) {
                    for (id, name) in filas.flatten() {
                        let nombre = nombre_de_usuario(&name.unwrap_or_default());
                        if !nombre.is_empty() {
                            out.entry(id).or_insert(nombre);
                        }
                    }
                }
            }
        }
    }
    out
}

/// The phone of every user the client knows.
///
/// MEASURED (2026-12-04, the phone): the phone lives in `user_phones_v7`
/// (`key`, `phone`, `sphone`) and the uid in `user_contacts_v7` (`key`,
/// `uid`), joined by the `key`; some schemas also have `users.phone`.  The
/// hub resolves the NAME of the contact of the phone with it, so a chat
/// that only has an id stops being a number.
fn telefonos(conn: &rusqlite::Connection, esquema: &Esquema) -> BTreeMap<i64, String> {
    let mut por_key: BTreeMap<String, i64> = BTreeMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT key, uid FROM user_contacts_v7") {
        if let Ok(filas) = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        }) {
            for (k, uid) in filas.flatten() {
                por_key.insert(k, uid);
            }
        }
    }
    let mut out: BTreeMap<i64, String> = BTreeMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT key, phone FROM user_phones_v7") {
        if let Ok(filas) = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        }) {
            for (k, phone) in filas.flatten() {
                let phone = phone.unwrap_or_default();
                let phone = phone.trim();
                if phone.is_empty() {
                    continue;
                }
                if let Some(uid) = por_key.get(&k) {
                    out.entry(*uid).or_insert_with(|| phone.to_string());
                }
            }
        }
    }
    // Some schemas keep the phone in the table of the users.
    if let Some(tabla) = &esquema.tabla_usuarios {
        let cols = columnas(conn, tabla);
        if let (Some(id_col), Some(phone_col)) = (
            primera(&cols, &["uid", "id", "user_id"]),
            primera(&cols, &["phone", "phone_number"]),
        ) {
            let sql = format!(
                "SELECT {}, {} FROM {}",
                ident(&id_col),
                ident(&phone_col),
                ident(tabla)
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(filas) = stmt.query_map([], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
                }) {
                    for (id, phone) in filas.flatten() {
                        let phone = phone.unwrap_or_default();
                        let phone = phone.trim();
                        if !phone.is_empty() {
                            out.entry(id).or_insert_with(|| phone.to_string());
                        }
                    }
                }
            }
        }
    }
    out
}

/// The SQL of the messages of a chat.
///
/// Without a cursor the NEWEST `max` messages of the chat are read (the
/// first import); with a cursor only what is NEWER than it.
fn sql_mensajes(
    esquema: &Esquema,
    chat: i64,
    cursor: Option<i64>,
    max: usize,
) -> (String, Vec<i64>) {
    let t = ident(&esquema.tabla_mensajes);
    let id = ident(&esquema.col_id);
    let fecha = ident(&esquema.col_fecha);
    let chat_col = ident(&esquema.col_chat);
    let datos = ident(&esquema.col_datos);
    let salida = match &esquema.col_salida {
        Some(c) => ident(c),
        None => "0".to_string(),
    };
    let leyenda = match &esquema.col_leyenda {
        Some(c) => ident(c),
        None => "NULL".to_string(),
    };
    let media = match &esquema.col_media {
        Some(c) => ident(c),
        None => "NULL".to_string(),
    };
    match cursor {
        Some(c) => (
            format!(
                "SELECT {id}, {fecha}, {salida}, {datos}, {leyenda}, {media} FROM {t} \
                 WHERE {chat_col} = ?1 AND {fecha} > ?2 ORDER BY {fecha} ASC LIMIT ?3"
            ),
            vec![chat, c, max as i64],
        ),
        None => (
            format!(
                "SELECT {id}, {fecha}, {salida}, {datos}, {leyenda}, {media} FROM ( \
                 SELECT {id}, {fecha}, {salida}, {datos}, {leyenda}, {media}, \
                 ROW_NUMBER() OVER (PARTITION BY {chat_col} ORDER BY {fecha} DESC) AS rn \
                 FROM {t} WHERE {chat_col} = ?1) WHERE rn <= ?2 ORDER BY {fecha} ASC"
            ),
            vec![chat, max as i64],
        ),
    }
}

/// The account of the device for Telegram (its own phone).
///
/// MEASURED (2026-12-04, the phone): the cache of the client of Telegram
/// has no table with the phone of the account (the shared preferences only
/// have the country): the own phone cannot be read.  The account is then
/// recorded as "not read" and the source says where it was looked for.
fn cuenta_propia(conn: &rusqlite::Connection) -> crate::accounts::Ref {
    if let Ok(mut stmt) = conn.prepare("SELECT value FROM settings WHERE key = 'phone' LIMIT 1") {
        if let Ok(filas) = stmt.query_map([], |r| r.get::<_, Option<String>>(0)) {
            for valor in filas.flatten().flatten() {
                let valor = valor.trim().to_string();
                if !valor.is_empty() {
                    return crate::accounts::register(
                        "telegram",
                        crate::accounts::Kind::Phone,
                        &valor,
                        "telegram/cache.db:settings.phone",
                    );
                }
            }
        }
    }
    crate::accounts::unread(
        "telegram",
        crate::accounts::Kind::Phone,
        "telegram/cache.db (the own phone is not in the store of this version)",
    )
}

/// Reads the conversations of an open database.
///
/// `cursores` is the cursor of every chat of the last import: the chats
/// that are not in it are read from their newest messages.
pub fn leer_conversaciones(
    conn: &rusqlite::Connection,
    esquema: &Esquema,
    cursores: &Cursores,
    max_mensajes: usize,
) -> Result<Lectura, String> {
    leer_conversaciones_con_media(conn, esquema, cursores, max_mensajes, &BTreeMap::new())
}

/// Reads the conversations of an open database, with the media of the
/// package.
///
/// `media` is the index of the files of the media of the package (by their
/// local identifier): the attachment of a message is the file whose local
/// identifier is written inside the BLOB of its media.
pub fn leer_conversaciones_con_media(
    conn: &rusqlite::Connection,
    esquema: &Esquema,
    cursores: &Cursores,
    max_mensajes: usize,
    media: &BTreeMap<i64, PathBuf>,
) -> Result<Lectura, String> {
    // MEASURED (2026-12-04, the boss): every conversation carries its
    // account: the account of the device for Telegram.
    let cuenta = cuenta_propia(conn);
    let mut lectura = Lectura::default();
    let chats = lista_chats(conn, esquema);
    let titulos = titulos(conn, esquema);
    let telefonos = telefonos(conn, esquema);
    // The budget of the copy into the vault of the attachments.
    let mut presupuesto = crate::attachments_vault::MAX_BYTES_POR_IMPORT;
    for chat in chats {
        let cursor = cursores.get(&chat).copied();
        let conversacion = format!("telegram:chat_{}", chat);
        let (sql, params) = sql_mensajes(esquema, chat, cursor, max_mensajes);
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let filas = stmt
            .query_map(rusqlite::params_from_iter(params.iter()), |row| {
                Ok((
                    row.get::<_, rusqlite::types::Value>(0)?,
                    row.get::<_, rusqlite::types::Value>(1)?,
                    row.get::<_, rusqlite::types::Value>(2)?,
                    row.get::<_, rusqlite::types::Value>(3)?,
                    row.get::<_, rusqlite::types::Value>(4)?,
                    row.get::<_, rusqlite::types::Value>(5)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut mensajes: Vec<Value> = Vec::new();
        let mut ultimo = cursor.unwrap_or(0);
        for f in filas.flatten() {
            let (id_v, fecha_v, salida_v, datos_v, leyenda_v, media_v) = f;
            let Some(id) = a_i64(&id_v) else {
                continue;
            };
            let Some(fecha) = a_i64(&fecha_v) else {
                continue;
            };
            let (texto, exacto) = if esquema.texto_en_claro {
                (a_texto(&datos_v), false)
            } else {
                match crate::telegram_tl::leer_mensaje(a_bytes(&datos_v), id as i32, fecha as i32) {
                    Some(m) => (m.texto, m.lectura == crate::telegram_tl::Lectura::Exacta),
                    None => {
                        // The BLOB could not be read: the message is counted
                        // and it is NOT invented.
                        lectura.omitidos += 1;
                        continue;
                    }
                }
            };
            let leyenda = a_texto(&leyenda_v);
            let contenido = if texto.trim().is_empty() {
                leyenda.clone()
            } else {
                texto
            };
            if contenido.trim().is_empty() {
                // A sticker, a message of the service: there is no text.
                lectura.sin_texto += 1;
                continue;
            }
            if exacto {
                lectura.exactos += 1;
            }
            let rol = match a_i64(&salida_v) {
                Some(0) => "them",
                Some(_) => "me",
                None => "them",
            };
            let mut msg = json!({
                "id": format!("{}:{}", chat, id),
                "role": rol,
                "content": contenido,
                "ts": fecha as f64,
                "kind": "text",
                "verified": true,
            });
            if !leyenda.trim().is_empty() && leyenda != contenido {
                // The caption of the media, when the client keeps it apart.
                msg["caption"] = json!(leyenda);
            }
            // The attachments: the files of the media of this message.
            let mid = format!("{}:{}", chat, id);
            let archivos = adjuntos(
                a_bytes(&media_v),
                media,
                "telegram",
                &conversacion,
                &mid,
                &mut presupuesto,
            );
            if !archivos.is_empty() {
                msg["attachments"] = json!(archivos);
                lectura.con_adjuntos += 1;
            }
            mensajes.push(msg);
            lectura.leidos += 1;
            if fecha > ultimo {
                ultimo = fecha;
            }
        }
        if mensajes.is_empty() {
            continue;
        }
        let titulo = titulos.get(&chat).cloned().unwrap_or_else(|| chat.to_string());
        let telefono = telefonos.get(&chat).cloned().unwrap_or_default();
        lectura.conversaciones.push(json!({
            "service": "telegram",
            "id": format!("telegram:chat_{}", chat),
            "account": cuenta.to_json(),
            "title": titulo,
            "updated_at": ultimo as f64,
            "model": "",
            "messages": mensajes,
            "source": "",
            "origin": "local_db",
            "access": "completo",
            "hub_source": "telegram",
            "note": "",
            "peer_phone": telefono,
        }));
        lectura.cursores.insert(chat, ultimo);
    }
    Ok(lectura)
}

/// Merges the conversations read now with the ones already in the store (by
/// the identifier of the message) and writes them.
fn fusionar(nuevas: Vec<Value>) -> usize {
    let existentes = crate::sync::stored_conversations();
    let mut por_clave: BTreeMap<String, Value> = BTreeMap::new();
    for c in existentes {
        let svc = c["service"].as_str().unwrap_or("").to_string();
        let id = c["id"].as_str().unwrap_or("").to_string();
        if svc == "telegram" {
            por_clave.insert(format!("{}|{}", svc, id), c);
        }
    }
    let mut salida: Vec<Value> = Vec::new();
    for mut c in nuevas {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let clave = format!("telegram|{}", id);
        if let Some(prev) = por_clave.get(&clave) {
            let mut vistos: BTreeMap<String, Value> = BTreeMap::new();
            for m in prev["messages"].as_array().cloned().unwrap_or_default() {
                vistos.insert(m["id"].as_str().unwrap_or("").to_string(), m);
            }
            for m in c["messages"].as_array().cloned().unwrap_or_default() {
                vistos.insert(m["id"].as_str().unwrap_or("").to_string(), m);
            }
            let mut msgs: Vec<Value> = vistos.into_values().collect();
            msgs.sort_by(|a, b| {
                a["ts"]
                    .as_f64()
                    .unwrap_or(0.0)
                    .partial_cmp(&b["ts"].as_f64().unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            c["messages"] = json!(msgs);
            let prev_ts = prev["updated_at"].as_f64().unwrap_or(0.0);
            let nuevo_ts = c["updated_at"].as_f64().unwrap_or(0.0);
            if prev_ts > nuevo_ts {
                c["updated_at"] = json!(prev_ts);
            }
            if c["title"].as_str().unwrap_or("").trim().is_empty() {
                c["title"] = prev["title"].clone();
            }
            if c["peer_phone"].as_str().unwrap_or("").trim().is_empty() {
                c["peer_phone"] = prev["peer_phone"].clone();
            }
        }
        salida.push(c);
    }
    crate::sync::ingest_conversations(salida)
}

/// What the device has of one package (no secrets).
fn estado_paquete(paquete: &str, con_raiz: bool) -> Value {
    let base = format!("{}/{}", raiz_datos(), paquete);
    let instalado = Path::new(&base).is_dir();
    let dbs: Vec<Value> = candidatas_de(paquete, con_raiz)
        .iter()
        .map(|p| {
            json!({
                "path": p.display().to_string(),
                "bytes": std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
                "wal": PathBuf::from(format!("{}-wal", p.display())).is_file(),
            })
        })
        .collect();
    json!({
        "package": paquete,
        "installed": instalado,
        "databases": dbs,
        "media_dir": dir_media(paquete).display().to_string(),
    })
}

/// What the device has: the state of the extraction (no secrets).
pub fn estado() -> Value {
    let mut clientes: Vec<Value> = CLIENTES
        .iter()
        .map(|c| {
            let mut v = estado_paquete(c.paquete, true);
            v["service"] = json!(c.servicio);
            v["engine"] = json!(c.motor.as_str());
            v
        })
        .collect();
    // The clients that were discovered (the forks that nobody knew).
    let conocidos: Vec<String> = CLIENTES.iter().map(|c| c.paquete.to_string()).collect();
    for paquete in descubrir_paquetes() {
        if conocidos.contains(&paquete) {
            continue;
        }
        let mut v = estado_paquete(&paquete, false);
        if v["databases"].as_array().map(|d| d.is_empty()).unwrap_or(true) {
            continue;
        }
        v["service"] = json!("telegram");
        v["engine"] = json!("desconocido");
        clientes.push(v);
    }
    let cursores = leer_cursores();
    json!({
        "ok": true,
        "clients": clientes,
        "cursors": cursores.len(),
        "cursor_last": cursores.values().copied().max().unwrap_or(0),
        "work_dir": dir_trabajo().to_string_lossy(),
    })
}

/// Extracts the conversations of every client installed.
///
/// The first run reads the NEWEST messages of every chat; the next ones read
/// only what is newer than the cursor of that chat.
pub fn extraer(max_mensajes: usize) -> Value {
    let max = max_mensajes.max(1);
    let dir = dir_trabajo();
    // The temporaries of a run that died are removed (they are ours).
    let _ = crate::attachments_vault::limpia_temporales();
    let mut cursores = leer_cursores();
    let mut marcas = leer_marcas();
    let recientes = cursor_es_reciente();
    let mut informe: Vec<Value> = Vec::new();
    let mut total_chats = 0usize;
    let mut total_mensajes = 0usize;
    let mut total_omitidos = 0usize;
    let mut total_adjuntos = 0usize;
    let mut conversaciones: Vec<Value> = Vec::new();
    let conocidos: Vec<String> = CLIENTES.iter().map(|c| c.paquete.to_string()).collect();
    for paquete in descubrir_paquetes() {
        let candidatas = candidatas_de(&paquete, conocidos.contains(&paquete));
        if candidatas.is_empty() {
            // The package is not a client of Telegram: it is not an error.
            continue;
        }
        let mut leido = false;
        for origen in candidatas.iter() {
            let marca = marca_fuente(origen);
            if recientes && marcas.get(&paquete).map(|m| m == &marca).unwrap_or(false) {
                // Nothing changed since the last import: the database is not
                // copied (it can be hundreds of megabytes) and not read.
                informe.push(json!({
                    "service": "telegram",
                    "package": paquete,
                    "ok": true,
                    "unchanged": true,
                    "source": origen.display().to_string(),
                }));
                leido = true;
                break;
            }
            let destino = dir.join("telegram.db");
            let _ = std::fs::remove_file(&destino);
            if let Err(e) = copiar_con_wal(origen, &destino) {
                informe.push(json!({
                    "service": "telegram",
                    "package": paquete,
                    "ok": false,
                    "error": e,
                }));
                continue;
            }
            let conn = match rusqlite::Connection::open_with_flags(
                &destino,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            ) {
                Ok(c) => c,
                Err(e) => {
                    informe.push(json!({
                        "service": "telegram",
                        "package": paquete,
                        "ok": false,
                        "error": format!("open: {}", e),
                    }));
                    continue;
                }
            };
            let motor = match detectar_motor(&conn) {
                Some(m) => m,
                None => {
                    // This file is not the database of a client of Telegram
                    // (it can be another SQLite of the app): the next one is
                    // tried and NOTHING is invented.
                    informe.push(json!({
                        "service": "telegram",
                        "package": paquete,
                        "ok": false,
                        "skipped": true,
                        "source": origen.display().to_string(),
                        "error": "this database is not the one of a client of Telegram",
                    }));
                    continue;
                }
            };
            let esquema = match descubrir_esquema(&conn, motor) {
                Ok(e) => e,
                Err(e) => {
                    informe.push(json!({
                        "service": "telegram",
                        "package": paquete,
                        "ok": false,
                        "skipped": true,
                        "source": origen.display().to_string(),
                        "error": e,
                    }));
                    continue;
                }
            };
            let cursores_cliente: Cursores = if recientes {
                cursores.clone()
            } else {
                Cursores::new()
            };
            let media = indice_media(&paquete);
            match leer_conversaciones_con_media(&conn, &esquema, &cursores_cliente, max, &media) {
                Ok(lectura) => {
                    let chats = lectura.conversaciones.len();
                    let mensajes = lectura.leidos;
                    for c in lectura.conversaciones.into_iter() {
                        let mut c = c;
                        c["source"] = json!(format!("{}:{}", paquete, origen.display()));
                        c["note"] = json!(nota_cliente(motor));
                        conversaciones.push(c);
                    }
                    for (chat, ts) in lectura.cursores {
                        let prev = cursores.get(&chat).copied().unwrap_or(0);
                        if ts > prev {
                            cursores.insert(chat, ts);
                        }
                    }
                    marcas.insert(paquete.clone(), marca);
                    total_chats += chats;
                    total_mensajes += mensajes;
                    total_omitidos += lectura.omitidos;
                    total_adjuntos += lectura.con_adjuntos;
                    informe.push(json!({
                        "service": "telegram",
                        "package": paquete,
                        "engine": motor.as_str(),
                        "ok": true,
                        "source": origen.display().to_string(),
                        "schema": {
                            "table": esquema.tabla_mensajes,
                            "id": esquema.col_id,
                            "chat": esquema.col_chat,
                            "date": esquema.col_fecha,
                            "data": esquema.col_datos,
                            "clear_text": esquema.texto_en_claro,
                        },
                        "chats_read": chats,
                        "messages_read": mensajes,
                        "messages_skipped": lectura.omitidos,
                        "messages_without_text": lectura.sin_texto,
                        "messages_id_matched": lectura.exactos,
                        "messages_with_attachments": lectura.con_adjuntos,
                        "media_files": media.len(),
                    }));
                    leido = true;
                    break;
                }
                Err(e) => {
                    informe.push(json!({
                        "service": "telegram",
                        "package": paquete,
                        "ok": false,
                        "error": e,
                    }));
                    continue;
                }
            }
        }
        if !leido {
            let hubo_error = informe
                .iter()
                .any(|i| i["package"].as_str() == Some(paquete.as_str()) && i["ok"] == json!(false));
            if hubo_error {
                continue;
            }
            informe.push(json!({
                "service": "telegram",
                "package": paquete,
                "ok": false,
                "error": "the database of this client could not be read",
            }));
        }
    }
    // The work files are removed: the copy of the database is not kept.
    for nombre in ["telegram.db", "telegram.db-wal", "telegram.db-shm"] {
        let _ = std::fs::remove_file(dir.join(nombre));
    }
    let total = fusionar(conversaciones);
    guardar_cursores(&cursores, &marcas, cursores.len());
    json!({
        "ok": true,
        "clients": informe,
        "chats_read": total_chats,
        "messages_read": total_mensajes,
        "messages_skipped": total_omitidos,
        "messages_with_attachments": total_adjuntos,
        "store_total": total,
        "cursors": cursores.len(),
    })
}

/// The note of a client in the conversation.
fn nota_cliente(motor: Motor) -> String {
    match motor {
        Motor::TgAndroid => {
            "Telegram (the text comes from the TL of the local cache of the client)".to_string()
        }
        Motor::AyuGram => "Telegram (the text is in clear in the database of AyuGram)".to_string(),
        Motor::Tdlib => "Telegram (the database of TDLib)".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_indice_del_media_encuentra_los_ficheros_de_un_nivel_mas_profundo() {
        // MEASURED (2026-12-04, the phone): the media of the official client
        // and of Nagram X is in "<package>/Telegram/Telegram Images/...": the
        // index that only looked at the package found NOTHING.
        let dir = std::env::temp_dir().join(format!("md-tg-media-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("org.telegram.messenger/Telegram/Telegram Images");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("-5789761909996327161_121.jpg"), b"x").unwrap();
        std::env::set_var("MD_TELEGRAM_MEDIA_ROOT", &dir);
        let indice = indice_media("org.telegram.messenger");
        assert_eq!(indice.len(), 1, "the file one level deeper is found");
        assert!(
            indice.get(&121).is_some(),
            "the local identifier of the file is its index"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
