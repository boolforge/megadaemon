//! The conversations of WhatsApp (and WhatsApp Business): taken from the
//! device, in clear or decrypted, and put into the conversation store.
//!
//! MEASURED (2026-12-04, the boss): "there should be many more through
//! WhatsApp (find the way to pull all the conversations automatically, the
//! way to decrypt or instrument the WhatsApp binary, etc)".
//!
//! Two paths, depending on what the device has:
//!
//!   1. `msgstore.db` in clear (SQLite): it is copied with its WAL and read.
//!   2. `msgstore.db.crypt14` / `.crypt15`: it is decrypted with the `key`
//!      file (AES-256 in CTR mode, which is the one GCM uses) and the
//!      resulting SQLite is read.
//!
//! The layout of the encrypted copy (where the key is, where the nonce is and
//! how many bytes of header the file has) is NOT assumed: it is DISCOVERED by
//! trying combinations until the first decrypted block is the SQLite header,
//! so it does not depend on the version of WhatsApp.  The authentication tag
//! of GCM is not checked: with another key the result is not SQLite and it is
//! discarded.
//!
//! Nothing is translated: the text of every message is stored as it is.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The magic of a SQLite file.
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

/// The directories of the apps (the package of WhatsApp and the one of
/// WhatsApp Business).
const APPS: &[(&str, &str)] = &[
    ("whatsapp", "com.whatsapp"),
    ("whatsapp_business", "com.whatsapp.w4b"),
];

/// The messages the first import reads of EVERY chat (the newest ones).
///
/// MEASURED (2026-12-04, the phone): the first import read the oldest 5,000
/// messages of the whole database, spread over 117 chats: a conversation
/// with its messages of 2024 is useless.  The cap is now per chat.
pub const NEWEST_PER_CHAT: usize = 200;

// ─────────────────────────────────────────────────────────────────────────────
// AES-256 (FIPS-197): only the encryption of one block, which is what the
// keystream of CTR needs.  No new dependency: `ring` does not expose the raw
// block cipher.
// ─────────────────────────────────────────────────────────────────────────────

/// Multiplication in GF(2^8) with the polynomial of the AES (0x11b).
fn gmul(a: u8, b: u8) -> u8 {
    let mut a = a;
    let mut b = b;
    let mut p = 0u8;
    for _ in 0..8 {
        if b & 1 != 0 {
            p ^= a;
        }
        let hi = a & 0x80;
        a <<= 1;
        if hi != 0 {
            a ^= 0x1b;
        }
        b >>= 1;
    }
    p
}

/// The S-box of the AES, built from its definition (the inverse in GF(2^8)
/// and the affine map), so it cannot be wrong by a typo in a table.
fn sbox() -> &'static [u8; 256] {
    static S: OnceLock<[u8; 256]> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = [0u8; 256];
        for (i, slot) in s.iter_mut().enumerate() {
            let mut inv = 0u8;
            if i != 0 {
                // a^254 is the inverse of a in GF(2^8) (Fermat).
                inv = 1;
                let mut base = i as u8;
                let mut exp = 254u32;
                while exp > 0 {
                    if exp & 1 == 1 {
                        inv = gmul(inv, base);
                    }
                    base = gmul(base, base);
                    exp >>= 1;
                }
            }
            *slot = inv
                ^ inv.rotate_left(1)
                ^ inv.rotate_left(2)
                ^ inv.rotate_left(3)
                ^ inv.rotate_left(4)
                ^ 0x63;
        }
        s
    })
}

/// The expansion of the key of AES-256 (60 words of 4 bytes).
fn expansion_clave(key: &[u8; 32]) -> [[u8; 4]; 60] {
    let s = sbox();
    let mut w = [[0u8; 4]; 60];
    for (i, word) in w.iter_mut().enumerate().take(8) {
        *word = [key[4 * i], key[4 * i + 1], key[4 * i + 2], key[4 * i + 3]];
    }
    let mut rcon = 1u8;
    for i in 8..60 {
        let mut temp = w[i - 1];
        if i % 8 == 0 {
            temp = [temp[1], temp[2], temp[3], temp[0]];
            temp = [
                s[temp[0] as usize],
                s[temp[1] as usize],
                s[temp[2] as usize],
                s[temp[3] as usize],
            ];
            temp[0] ^= rcon;
            rcon = gmul(rcon, 2);
        } else if i % 8 == 4 {
            temp = [
                s[temp[0] as usize],
                s[temp[1] as usize],
                s[temp[2] as usize],
                s[temp[3] as usize],
            ];
        }
        for j in 0..4 {
            w[i][j] = w[i - 8][j] ^ temp[j];
        }
    }
    w
}

/// AES-256 with the key schedule expanded ONCE: the keystream of CTR needs
/// millions of blocks and expanding the key on every one made a test take
/// 90 seconds.
pub struct Aes256 {
    w: [[u8; 4]; 60],
}

impl Aes256 {
    /// Expands the key.
    pub fn new(key: &[u8; 32]) -> Self {
        Aes256 {
            w: expansion_clave(key),
        }
    }

    /// The encryption of ONE block.
    pub fn bloque(&self, bloque: &[u8; 16]) -> [u8; 16] {
        let s = sbox();
        let w = &self.w;
        let mut st = *bloque;
        let add = |st: &mut [u8; 16], ronda: usize| {
            for c in 0..4 {
                for r in 0..4 {
                    st[c * 4 + r] ^= w[ronda * 4 + c][r];
                }
            }
        };
        add(&mut st, 0);
        for ronda in 1..14 {
            for b in st.iter_mut() {
                *b = s[*b as usize];
            }
            let prev = st;
            for c in 0..4 {
                for r in 0..4 {
                    st[c * 4 + r] = prev[((c + r) % 4) * 4 + r];
                }
            }
            for c in 0..4 {
                let a = [st[c * 4], st[c * 4 + 1], st[c * 4 + 2], st[c * 4 + 3]];
                st[c * 4] = gmul(a[0], 2) ^ gmul(a[1], 3) ^ a[2] ^ a[3];
                st[c * 4 + 1] = a[0] ^ gmul(a[1], 2) ^ gmul(a[2], 3) ^ a[3];
                st[c * 4 + 2] = a[0] ^ a[1] ^ gmul(a[2], 2) ^ gmul(a[3], 3);
                st[c * 4 + 3] = gmul(a[0], 3) ^ a[1] ^ a[2] ^ gmul(a[3], 2);
            }
            add(&mut st, ronda);
        }
        for b in st.iter_mut() {
            *b = s[*b as usize];
        }
        let prev = st;
        for c in 0..4 {
            for r in 0..4 {
                st[c * 4 + r] = prev[((c + r) % 4) * 4 + r];
            }
        }
        add(&mut st, 14);
        st
    }
}

/// The encryption of one block with a key (it expands the key every time:
/// for one block, or for the probe).
pub fn aes256_bloque(key: &[u8; 32], bloque: &[u8; 16]) -> [u8; 16] {
    Aes256::new(key).bloque(bloque)
}

/// One block of the keystream of AES-256-CTR with a 12-byte nonce (the one
/// GCM uses: the data starts at the counter 2, because 1 is the tag).
///
/// It is public because the media of the messages is discovered with the
/// same rule (`crate::whatsapp_media`).
pub fn bloque_keystream(aes: &Aes256, nonce: &[u8; 12], contador: u32) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..12].copy_from_slice(nonce);
    b[12..].copy_from_slice(&contador.to_be_bytes());
    aes.bloque(&b)
}

/// Decrypts `datos` with AES-256-CTR (the counter starts at `contador`).
pub fn ctr_descifrar(aes: &Aes256, nonce: &[u8; 12], datos: &[u8], contador: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(datos.len());
    let mut c = contador;
    for trozo in datos.chunks(16) {
        let ks = bloque_keystream(aes, nonce, c);
        for (i, b) in trozo.iter().enumerate() {
            out.push(b ^ ks[i]);
        }
        c = c.wrapping_add(1);
    }
    out
}

/// Where the 12-byte nonce comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrigenNonce {
    /// At an offset of the `key` file.
    Clave(usize),
    /// At an offset of the encrypted file (its header).
    Fichero(usize),
    /// Twelve zero bytes.
    Ceros,
}

/// The layout of an encrypted copy of WhatsApp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Offset of the 32-byte key inside the `key` file.
    pub clave: usize,
    /// Where the nonce is.
    pub nonce: OrigenNonce,
    /// Bytes of header before the ciphertext.
    pub cabecera: usize,
    /// The first counter of the data.
    pub contador: u32,
}

/// The nonce of a layout.
fn nonce_de(layout: &Layout, clave: &[u8], db: &[u8]) -> Option<[u8; 12]> {
    let mut n = [0u8; 12];
    match layout.nonce {
        OrigenNonce::Clave(o) => {
            if o + 12 > clave.len() {
                return None;
            }
            n.copy_from_slice(&clave[o..o + 12]);
        }
        OrigenNonce::Fichero(o) => {
            if o + 12 > db.len() {
                return None;
            }
            n.copy_from_slice(&db[o..o + 12]);
        }
        OrigenNonce::Ceros => {}
    }
    Some(n)
}

/// The key of a layout.
///
/// It is public because the media of the messages is decrypted with the
/// same rule (`crate::whatsapp_media`).
pub fn clave_de(layout: &Layout, clave: &[u8]) -> Option<[u8; 32]> {
    if layout.clave + 32 > clave.len() {
        return None;
    }
    let mut k = [0u8; 32];
    k.copy_from_slice(&clave[layout.clave..layout.clave + 32]);
    Some(k)
}

/// DISCOVERS the layout of an encrypted copy: it tries every window of the
/// `key` file as the AES key, every nonce (of the key file, of the header of
/// the file or zeros) and every length of header until the first decrypted
/// block is the header of SQLite.
pub fn descubrir_layout(clave: &[u8], db: &[u8]) -> Option<Layout> {
    if clave.len() < 32 || db.len() < 32 {
        return None;
    }
    let ventana = db.len().min(512);
    let mut nonces: Vec<OrigenNonce> = vec![OrigenNonce::Ceros];
    for o in 0..=clave.len() - 12 {
        nonces.push(OrigenNonce::Clave(o));
    }
    for o in 0..=ventana.saturating_sub(12) {
        nonces.push(OrigenNonce::Fichero(o));
    }
    for ko in 0..=clave.len() - 32 {
        let mut k = [0u8; 32];
        k.copy_from_slice(&clave[ko..ko + 32]);
        let aes = Aes256::new(&k);
        for nonce in &nonces {
            let Some(n) = nonce_de(
                &Layout {
                    clave: ko,
                    nonce: *nonce,
                    cabecera: 0,
                    contador: 2,
                },
                clave,
                db,
            ) else {
                continue;
            };
            for contador in [2u32, 1u32] {
                let ks = bloque_keystream(&aes, &n, contador);
                for h in 0..=ventana - 16 {
                    let mut ok = true;
                    for i in 0..16 {
                        if db[h + i] ^ ks[i] != SQLITE_MAGIC[i] {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        return Some(Layout {
                            clave: ko,
                            nonce: *nonce,
                            cabecera: h,
                            contador,
                        });
                    }
                }
            }
        }
    }
    None
}

// ─────────────────────────────────────────────────────────────────────────────
// The device: what is there and where.
// ─────────────────────────────────────────────────────────────────────────────

/// The directory of the work files (0600, under the state directory).
fn dir_trabajo() -> PathBuf {
    let d = PathBuf::from(format!("{}/whatsapp", crate::cockpit_server::state_dir()));
    let _ = std::fs::create_dir_all(&d);
    d
}

/// The cursor of the last import (the newest message read).
fn cursor_path() -> PathBuf {
    dir_trabajo().join("cursor.json")
}

fn leer_cursor() -> i64 {
    std::fs::read_to_string(cursor_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["ts"].as_i64())
        .unwrap_or(0)
}

fn guardar_cursor(ts: i64, chats: usize) {
    let v = json!({"ts": ts, "chats": chats, "modo": "recientes"});
    let _ = std::fs::write(cursor_path(), v.to_string());
}

/// Whether the cursor was written by the current mode (the newest messages of
/// every chat).  A cursor of the old mode makes the next run a first run.
fn cursor_es_reciente() -> bool {
    std::fs::read_to_string(cursor_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["modo"].as_str().map(|m| m == "recientes"))
        .unwrap_or(false)
}

/// The mark of the source of the last import: `(mtime, bytes)`.
fn leer_marca() -> (u64, u64) {
    let v = std::fs::read_to_string(cursor_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or(Value::Null);
    (
        v["src_mtime"].as_u64().unwrap_or(0),
        v["src_bytes"].as_u64().unwrap_or(0),
    )
}

fn guardar_marca(mtime: u64, bytes: u64) {
    let mut v = std::fs::read_to_string(cursor_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or_else(|| json!({}));
    v["src_mtime"] = json!(mtime);
    v["src_bytes"] = json!(bytes);
    let _ = std::fs::write(cursor_path(), v.to_string());
}

/// `(mtime, bytes)` of a file.
fn marca_de(path: &Path) -> (u64, u64) {
    match std::fs::metadata(path) {
        Ok(m) => (
            m.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0),
            m.len(),
        ),
        Err(_) => (0, 0),
    }
}

/// What the device has of one app.
fn app_estado(servicio: &str, paquete: &str) -> Value {
    let base = format!("/data/data/{}", paquete);
    let db = format!("{}/databases/msgstore.db", base);
    let key = format!("{}/files/key", base);
    let mut v = json!({
        "service": servicio,
        "package": paquete,
        "installed": Path::new(&base).is_dir(),
        "db": db,
        "db_exists": Path::new(&db).is_file(),
        "db_bytes": std::fs::metadata(&db).map(|m| m.len()).unwrap_or(0),
        "key": key,
        "key_exists": Path::new(&key).is_file(),
        "key_bytes": std::fs::metadata(&key).map(|m| m.len()).unwrap_or(0),
        "crypt": [],
    });
    if let Ok(mut f) = std::fs::File::open(&db) {
        let mut head = [0u8; 16];
        if f.read_exact(&mut head).is_ok() {
            v["db_is_sqlite"] = json!(head == *SQLITE_MAGIC);
        }
    }
    // The encrypted copies (the local backups of the media directory).
    let dir_media = format!(
        "/storage/emulated/0/Android/media/{}/WhatsApp/Databases",
        paquete
    );
    let mut crypt: Vec<Value> = Vec::new();
    if let Ok(entradas) = std::fs::read_dir(&dir_media) {
        for e in entradas.flatten() {
            let nombre = e.file_name().to_string_lossy().to_string();
            if nombre.contains(".crypt") {
                crypt.push(json!({
                    "path": e.path().to_string_lossy(),
                    "bytes": e.metadata().map(|m| m.len()).unwrap_or(0),
                }));
            }
        }
    }
    v["crypt"] = json!(crypt);
    v
}

/// What the device has: the state of the extraction (no secrets).
pub fn estado() -> Value {
    let apps: Vec<Value> = APPS.iter().map(|(s, p)| app_estado(s, p)).collect();
    let cursor = leer_cursor();
    json!({
        "ok": true,
        "apps": apps,
        "cursor_ts": cursor,
        "work_dir": dir_trabajo().to_string_lossy(),
    })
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

/// Decrypts an encrypted copy into `destino` (streaming: the file can be
/// hundreds of megabytes).
pub fn descifrar_fichero(
    clave: &[u8],
    origen: &Path,
    destino: &Path,
    layout: &Layout,
) -> Result<u64, String> {
    let mut entrada =
        std::fs::File::open(origen).map_err(|e| format!("{}: {}", origen.display(), e))?;
    let mut salida =
        std::fs::File::create(destino).map_err(|e| format!("{}: {}", destino.display(), e))?;
    let mut head = vec![0u8; layout.cabecera + 4096];
    let leido = entrada
        .read(&mut head)
        .map_err(|e| format!("{}: {}", origen.display(), e))?;
    head.truncate(leido);
    let k = clave_de(layout, clave).ok_or("the layout does not fit the key file")?;
    let aes = Aes256::new(&k);
    let n = nonce_de(layout, clave, &head).ok_or("the layout does not fit the file")?;
    let mut contador = layout.contador;
    let mut total = 0u64;
    let mut resto: Vec<u8> = Vec::new();
    let mut bloque = vec![0u8; 1 << 20];
    loop {
        let leidos = entrada
            .read(&mut bloque)
            .map_err(|e| format!("{}: {}", origen.display(), e))?;
        if leidos == 0 {
            break;
        }
        resto.extend_from_slice(&bloque[..leidos]);
        let completos = resto.len() / 16 * 16;
        if completos > 0 {
            let claro = ctr_descifrar(&aes, &n, &resto[..completos], contador);
            salida
                .write_all(&claro)
                .map_err(|e| format!("{}: {}", destino.display(), e))?;
            total += claro.len() as u64;
            contador = contador.wrapping_add((completos / 16) as u32);
            resto.drain(..completos);
        }
    }
    if !resto.is_empty() {
        let claro = ctr_descifrar(&aes, &n, &resto, contador);
        salida
            .write_all(&claro)
            .map_err(|e| format!("{}: {}", destino.display(), e))?;
        total += claro.len() as u64;
    }
    let _ = salida.flush();
    Ok(total)
}

// ─────────────────────────────────────────────────────────────────────────────
// The SQLite of WhatsApp.
// ─────────────────────────────────────────────────────────────────────────────

/// The columns of the table of messages that this version uses.
#[derive(Clone, Debug)]
pub struct Esquema {
    /// The table of the messages.
    pub tabla: String,
    /// The identifier of the message.
    pub id: String,
    /// The chat the message belongs to.
    pub chat: String,
    /// Whether it was sent by this device.
    pub from_me: String,
    /// The timestamp (milliseconds).
    pub ts: String,
    /// The text.
    pub texto: String,
    /// The table of the chats (empty when there is none).
    pub tabla_chat: String,
    /// The column of the chat that points at the JID (empty when there is none).
    pub chat_jid: String,
    /// The table of the JIDs (empty when there is none).
    pub tabla_jid: String,
    /// The column of the JID with its raw value.
    pub jid_raw: String,
}

fn columnas(conn: &rusqlite::Connection, tabla: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info({})", tabla)) else {
        return out;
    };
    if let Ok(filas) = stmt.query_map([], |row| row.get::<_, String>(1)) {
        for f in filas.flatten() {
            out.push(f);
        }
    }
    out
}

fn primera(cols: &[String], candidatas: &[&str]) -> Option<String> {
    candidatas
        .iter()
        .find(|c| cols.iter().any(|x| x == *c))
        .map(|c| c.to_string())
}

/// DISCOVERS the schema of this version of WhatsApp.
pub fn descubrir_esquema(conn: &rusqlite::Connection) -> Result<Esquema, String> {
    let mut tablas: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .map_err(|e| e.to_string())?;
        let filas = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        for f in filas.flatten() {
            tablas.push(f);
        }
    }
    let tabla = ["messages", "message"]
        .iter()
        .find(|t| tablas.iter().any(|x| x == *t))
        .ok_or("there is no table of messages in this database")?
        .to_string();
    let cols = columnas(conn, &tabla);
    let id = primera(&cols, &["_id", "id", "rowid"])
        .ok_or("the table of messages has no identifier column")?;
    let chat = primera(&cols, &["chat_row_id", "key_remote_jid", "chat_id"])
        .ok_or("the table of messages has no chat column")?;
    let from_me =
        primera(&cols, &["from_me", "key_from_me"]).unwrap_or_else(|| "from_me".to_string());
    let ts = primera(
        &cols,
        &["timestamp", "message_timestamp", "received_timestamp"],
    )
    .ok_or("the table of messages has no timestamp column")?;
    let texto = primera(&cols, &["text_data", "text", "body"])
        .ok_or("the table of messages has no text column")?;
    let tabla_chat = ["chat", "chats"]
        .iter()
        .find(|t| tablas.iter().any(|x| x == *t))
        .map(|t| t.to_string())
        .unwrap_or_default();
    let mut chat_jid = String::new();
    if !tabla_chat.is_empty() {
        let cc = columnas(conn, &tabla_chat);
        chat_jid = primera(&cc, &["jid_row_id", "jid_id"]).unwrap_or_default();
    }
    let tabla_jid = ["jid", "jids"]
        .iter()
        .find(|t| tablas.iter().any(|x| x == *t))
        .map(|t| t.to_string())
        .unwrap_or_default();
    let mut jid_raw = String::new();
    if !tabla_jid.is_empty() {
        let jc = columnas(conn, &tabla_jid);
        jid_raw = primera(&jc, &["raw_string", "user", "jid"]).unwrap_or_default();
    }
    Ok(Esquema {
        tabla,
        id,
        chat,
        from_me,
        ts,
        texto,
        tabla_chat,
        chat_jid,
        tabla_jid,
        jid_raw,
    })
}

/// The phone of a JID of WhatsApp (`34600000000@s.whatsapp.net`).
///
/// It is empty for the groups, the newsletters and the internal ids
/// (`...@lid`): those are not phones.  The hub resolves the NAME of the
/// contact of the phone with it.
fn telefono_de_jid(jid: &str) -> String {
    let Some((user, server)) = jid.split_once('@') else {
        return String::new();
    };
    if server != "s.whatsapp.net" && server != "c.us" {
        return String::new();
    }
    let d: String = user.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.len() >= 6 {
        d
    } else {
        String::new()
    }
}

/// The account of the device for WhatsApp (its own JID).
///
/// MEASURED (2026-12-04, the phone): the store of this version of WhatsApp
/// has NO `settings` table and the `jid` table has NO row 0 (the messages
/// the owner sent point to the row 0, which is not there): the own JID
/// cannot be read.  The account is then recorded as "not read" and the
/// source says where it was looked for.  Nothing is invented.
fn cuenta_propia(conn: &rusqlite::Connection) -> crate::accounts::Ref {
    if let Some(valor) = crate::device_accounts::valor_de(
        conn,
        "SELECT value FROM settings WHERE key = 'jid' LIMIT 1",
    ) {
        return crate::accounts::register(
            "whatsapp",
            crate::accounts::Kind::Phone,
            &valor,
            "whatsapp/msgstore.db:settings.jid",
        );
    }
    crate::accounts::unread(
        "whatsapp",
        crate::accounts::Kind::Phone,
        "whatsapp/msgstore.db (the own JID is not in the store of this version)",
    )
}

/// Reads the conversations of an open database.
pub fn leer_conversaciones(
    conn: &rusqlite::Connection,
    esquema: &Esquema,
    desde_ts: i64,
    max_mensajes: usize,
) -> Result<(Vec<Value>, i64), String> {
    // MEASURED (2026-12-04, the boss): every conversation carries its
    // account: the account of the device for WhatsApp.
    let cuenta = cuenta_propia(conn);
    // The chats: identifier, title and JID.
    let mut chats: BTreeMap<String, (String, String)> = BTreeMap::new();
    if !esquema.tabla_chat.is_empty() {
        let jid_sel = if esquema.chat_jid.is_empty() {
            "NULL".to_string()
        } else {
            esquema.chat_jid.clone()
        };
        let sql = format!(
            "SELECT _id, COALESCE(subject, ''), {} FROM {}",
            jid_sel, esquema.tabla_chat
        );
        if let Ok(mut stmt) = conn.prepare(&sql) {
            if let Ok(filas) = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                ))
            }) {
                for f in filas.flatten() {
                    chats.insert(
                        f.0.to_string(),
                        (f.1, f.2.map(|x| x.to_string()).unwrap_or_default()),
                    );
                }
            }
        }
    }
    let mut jids: BTreeMap<String, String> = BTreeMap::new();
    if !esquema.tabla_jid.is_empty() && !esquema.jid_raw.is_empty() {
        let sql = format!("SELECT _id, {} FROM {}", esquema.jid_raw, esquema.tabla_jid);
        if let Ok(mut stmt) = conn.prepare(&sql) {
            if let Ok(filas) = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
            }) {
                for f in filas.flatten() {
                    jids.insert(f.0.to_string(), f.1.unwrap_or_default());
                }
            }
        }
    }
    // The LIDs of WhatsApp: the phone behind them (`jid_map`) and the name the
    // app shows when the phone is hidden (`lid_display_name`).
    //
    // MEASURED (2026-12-04, the phone): a chat can be identified by a LID
    // (`174143911788640@lid`), which is NOT a phone; `jid_map` (`lid_row_id`,
    // `jid_row_id`) maps it to its phone JID, so the contacts can name it.
    let mut lid_telefonos: BTreeMap<String, String> = BTreeMap::new();
    let mut lid_nombres: BTreeMap<String, String> = BTreeMap::new();
    if !esquema.tabla_jid.is_empty() {
        if let Ok(mut stmt) = conn.prepare("SELECT lid_row_id, jid_row_id FROM jid_map") {
            if let Ok(filas) =
                stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
            {
                for (lid_id, jid_id) in filas.flatten() {
                    let lid = jids.get(&lid_id.to_string()).cloned().unwrap_or_default();
                    let tel = jids.get(&jid_id.to_string()).cloned().unwrap_or_default();
                    if !lid.is_empty() && !tel.is_empty() {
                        lid_telefonos.insert(lid, tel);
                    }
                }
            }
        }
        if let Ok(mut stmt) = conn.prepare("SELECT lid_row_id, display_name FROM lid_display_name")
        {
            if let Ok(filas) = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
            }) {
                for (lid_id, nombre) in filas.flatten() {
                    let lid = jids.get(&lid_id.to_string()).cloned().unwrap_or_default();
                    let nombre = nombre.unwrap_or_default();
                    if !lid.is_empty() && !nombre.trim().is_empty() {
                        lid_nombres.insert(lid, nombre);
                    }
                }
            }
        }
        // The username of the contact (`jazztel`), when the app has no
        // name for the LID.
        //
        // MEASURED (2026-12-04, the phone): of the 1,773 chats of a LID,
        // 740 have a masked phone as the name of the app (`+34∙∙∙∙∙∙∙22`),
        // 37 have a username and 1,033 have NOTHING: the app does not know
        // the name of those contacts and NOTHING is invented for them.
        if columnas(conn, "lid_display_name")
            .iter()
            .any(|c| c == "username")
        {
            if let Ok(mut stmt) = conn.prepare("SELECT lid_row_id, username FROM lid_display_name")
            {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
                }) {
                    for (lid_id, username) in rows.flatten() {
                        let lid = jids.get(&lid_id.to_string()).cloned().unwrap_or_default();
                        let username = username.unwrap_or_default();
                        if !lid.is_empty() && !username.trim().is_empty() {
                            // The name of the app wins over the username.
                            lid_nombres.entry(lid).or_insert(username);
                        }
                    }
                }
            }
        }
    }
    // The messages.
    //
    // MEASURED (2026-12-04, the phone): the first import read the OLDEST
    // messages of the whole database (5,000 of them, spread over 117
    // chats): a conversation with its messages of 2024 is useless.  The
    // first run reads now the NEWEST `max_mensajes` of EVERY chat; the
    // next ones read only what is newer than the cursor.
    let (sql, params): (String, Vec<i64>) = if desde_ts <= 0 {
        (
            format!(
                "SELECT id, chat, from_me, ts, texto FROM (SELECT {} AS id, {} AS chat, {} AS from_me, {} AS ts, {} AS texto, ROW_NUMBER() OVER (PARTITION BY {} ORDER BY {} DESC) AS rn FROM {} WHERE {} IS NOT NULL AND {} != '') WHERE rn <= ?1 ORDER BY ts ASC",
                esquema.id,
                esquema.chat,
                esquema.from_me,
                esquema.ts,
                esquema.texto,
                esquema.chat,
                esquema.ts,
                esquema.tabla,
                esquema.texto,
                esquema.texto
            ),
            vec![max_mensajes as i64],
        )
    } else {
        (
            format!(
                "SELECT {}, {}, {}, {}, {} FROM {} WHERE {} IS NOT NULL AND {} != '' AND {} > ?1 ORDER BY {} ASC LIMIT ?2",
                esquema.id,
                esquema.chat,
                esquema.from_me,
                esquema.ts,
                esquema.texto,
                esquema.tabla,
                esquema.texto,
                esquema.texto,
                esquema.ts,
                esquema.ts
            ),
            vec![desde_ts, max_mensajes as i64],
        )
    };
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let filas = stmt
        .query_map(rusqlite::params_from_iter(params.iter()), |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, rusqlite::types::Value>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    // Per chat: the messages and the newest timestamp.
    let mut por_chat: BTreeMap<String, (String, Vec<Value>, i64, String)> = BTreeMap::new();
    let mut max_ts = desde_ts;
    for f in filas.flatten() {
        let (id, chat_v, from_me, ts, texto) = f;
        let chat_id = match chat_v {
            rusqlite::types::Value::Integer(n) => n.to_string(),
            rusqlite::types::Value::Text(t) => t,
            otro => format!("{:?}", otro),
        };
        let (titulo, jid) = chats.get(&chat_id).cloned().unwrap_or_default();
        let jid = jids.get(&jid).cloned().unwrap_or(jid);
        // A LID is not a phone: the phone is the one `jid_map` points at.
        let telefono = match telefono_de_jid(&jid) {
            t if !t.is_empty() => t,
            _ => lid_telefonos
                .get(&jid)
                .map(|t| telefono_de_jid(t))
                .unwrap_or_default(),
        };
        let conv_id = if jid.is_empty() { chat_id.clone() } else { jid };
        let titulo = if titulo.trim().is_empty() {
            // The name the app shows for a LID whose phone is hidden.
            lid_nombres
                .get(&conv_id)
                .cloned()
                .unwrap_or_else(|| conv_id.clone())
        } else {
            titulo
        };
        let entrada = por_chat
            .entry(conv_id.clone())
            .or_insert_with(|| (titulo, Vec::new(), 0, telefono));
        let rol = if from_me != 0 { "me" } else { "them" };
        entrada.1.push(json!({
            "id": format!("{}:{}", conv_id, id),
            "role": rol,
            "content": texto,
            "ts": (ts / 1000) as f64,
            "kind": "text",
            "verified": false,
        }));
        if ts > entrada.2 {
            entrada.2 = ts;
        }
        if ts > max_ts {
            max_ts = ts;
        }
    }
    let mut out: Vec<Value> = Vec::new();
    for (conv_id, (titulo, mensajes, ts, telefono)) in por_chat {
        out.push(json!({
            "service": "whatsapp",
            "id": conv_id,
            "account": cuenta.to_json(),
            "title": titulo,
            "updated_at": (ts / 1000) as f64,
            "model": "",
            "messages": mensajes,
            "source": "whatsapp/msgstore.db",
            "origin": "device",
            "access": "root",
            "hub_source": "whatsapp",
            "note": "",
            "peer_phone": telefono,
        }));
    }
    Ok((out, max_ts))
}

/// Merges the conversations read now with the ones already in the store
/// (by the identifier of the message) and writes them.
fn fusionar(nuevas: Vec<Value>) -> usize {
    let existentes = crate::sync::stored_conversations();
    let mut por_clave: BTreeMap<String, Value> = BTreeMap::new();
    for c in existentes {
        let svc = c["service"].as_str().unwrap_or("").to_string();
        let id = c["id"].as_str().unwrap_or("").to_string();
        if svc == "whatsapp" {
            por_clave.insert(format!("{}|{}", svc, id), c);
        }
    }
    let mut salida: Vec<Value> = Vec::new();
    for mut c in nuevas {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let clave = format!("whatsapp|{}", id);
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

/// Attaches the media of the messages to THEIR message and copies it into
/// the vault of the attachments.
///
/// MEASURED (2026-12-04, the phone): the media of this version of WhatsApp
/// is in the table "message_media", it is addressed by the row of the
/// message ("message_row_id") and its file is in the media directory of
/// the app ("file_path", relative to it).  The file of this version is IN
/// CLEAR, so it is copied as it is; when a file has no magic it is
/// DECRYPTED with the key file of the app (the layout is discovered).
///
/// The copy has a budget (the media of the newest 200 messages of every
/// chat is 1.6 GB and the phone has 31 GB free): the attachments that do
/// not fit are still attached to their message and the route serves them
/// from the device.
fn adjunta_media(conn: &rusqlite::Connection, paquete: &str, convs: &mut [Value]) -> Value {
    let Some(esquema_media) = crate::whatsapp_media::descubrir_esquema_media(conn) else {
        return json!({
            "ok": false,
            "error": "this version of WhatsApp has no table of media",
        });
    };
    // The rows of the messages that were read.
    let mut ids: Vec<i64> = Vec::new();
    for c in convs.iter() {
        let Some(msgs) = c["messages"].as_array() else {
            continue;
        };
        for m in msgs {
            if let Some(id) =
                crate::whatsapp_media::row_id_de_mensaje(m["id"].as_str().unwrap_or(""))
            {
                ids.push(id);
            }
        }
    }
    let media = crate::whatsapp_media::media_de_mensajes(conn, &esquema_media, &ids);
    if media.is_empty() {
        return json!({"ok": true, "messages_with_media": 0});
    }
    // The key of the app: it is only read when there is a file to decrypt.
    let clave = std::fs::read(crate::whatsapp_media::ruta_clave(paquete)).ok();
    let mut presupuesto = crate::attachments_vault::MAX_BYTES_POR_IMPORT;
    let mut copias = 0usize;
    let mut en_el_dispositivo = 0usize;
    let mut errores = 0usize;
    for c in convs.iter_mut() {
        let conv_id = c["id"].as_str().unwrap_or("").to_string();
        let Some(msgs) = c["messages"].as_array_mut() else {
            continue;
        };
        for m in msgs.iter_mut() {
            let mid = m["id"].as_str().unwrap_or("").to_string();
            let Some(fila) = crate::whatsapp_media::row_id_de_mensaje(&mid) else {
                continue;
            };
            let Some(lista) = media.get(&fila) else {
                continue;
            };
            let mut adjuntos: Vec<Value> = Vec::new();
            for md in lista {
                if presupuesto == 0 || copias >= crate::attachments_vault::MAX_POR_IMPORT {
                    // The budget is spent: the file is served from the device.
                    adjuntos.push(crate::whatsapp_media::adjunto_de_dispositivo(paquete, md));
                    en_el_dispositivo += 1;
                    continue;
                }
                match crate::whatsapp_media::al_vault(
                    paquete,
                    clave.as_deref(),
                    md,
                    "whatsapp",
                    &conv_id,
                    &mid,
                ) {
                    Ok(v) => {
                        presupuesto = presupuesto.saturating_sub(v["bytes"].as_u64().unwrap_or(0));
                        copias += 1;
                        adjuntos.push(v);
                    }
                    Err(_) => {
                        errores += 1;
                        adjuntos.push(crate::whatsapp_media::adjunto_de_dispositivo(paquete, md));
                    }
                }
            }
            if !adjuntos.is_empty() {
                m["attachments"] = json!(adjuntos);
            }
        }
    }
    json!({
        "ok": true,
        "table": esquema_media.tabla,
        "messages_with_media": media.len(),
        "copied_to_vault": copias,
        "served_from_device": en_el_dispositivo,
        "errors": errores,
        "budget_bytes": crate::attachments_vault::MAX_BYTES_POR_IMPORT,
    })
}

/// Extracts the conversations of every app installed: in clear when the
/// database is SQLite, decrypting the newest encrypted copy when it is not.
pub fn extraer(max_mensajes: usize) -> Value {
    let max = max_mensajes.max(1);
    let dir = dir_trabajo();
    // The temporaries of a run that died are removed (they are ours).
    let _ = crate::attachments_vault::limpia_temporales();
    let mut informe: Vec<Value> = Vec::new();
    let mut total_chats = 0usize;
    let mut total_mensajes = 0usize;
    for (servicio, paquete) in APPS {
        let base = format!("/data/data/{}", paquete);
        if !Path::new(&base).is_dir() {
            continue;
        }
        let db = PathBuf::from(format!("{}/databases/msgstore.db", base));
        let mut ruta = PathBuf::new();
        let mut origen = String::new();
        let mut layout: Option<Layout> = None;
        if db.is_file() {
            let mut head = [0u8; 16];
            let claro = std::fs::File::open(&db)
                .and_then(|mut f| f.read_exact(&mut head))
                .map(|_| head == *SQLITE_MAGIC)
                .unwrap_or(false);
            if claro {
                // Nothing new since the last import: the database is not
                // copied (178 MB) and not read.
                let (mtime, bytes) = marca_de(&db);
                if (mtime, bytes) == leer_marca() && leer_cursor() > 0 && cursor_es_reciente() {
                    informe.push(json!({
                        "service": servicio,
                        "ok": true,
                        "unchanged": true,
                        "source": "msgstore.db (clear)",
                    }));
                    continue;
                }
                // The database in clear: it is copied with its WAL (the newest
                // messages live there) and read.
                let destino = dir.join("msgstore.db");
                match copiar(&db, &destino) {
                    Ok(_) => {
                        for sufijo in ["-wal", "-shm"] {
                            let o = PathBuf::from(format!("{}{}", db.display(), sufijo));
                            if o.is_file() {
                                let _ = copiar(
                                    &o,
                                    &PathBuf::from(format!("{}{}", destino.display(), sufijo)),
                                );
                            }
                        }
                        ruta = destino;
                        origen = "msgstore.db (clear)".to_string();
                    }
                    Err(e) => {
                        informe.push(json!({"service": servicio, "ok": false, "error": e}));
                        continue;
                    }
                }
            }
        }
        if ruta.as_os_str().is_empty() {
            // The encrypted copy: the newest one of the media directory.
            let dir_media = format!(
                "/storage/emulated/0/Android/media/{}/WhatsApp/Databases",
                paquete
            );
            let mut candidatas: Vec<(u64, PathBuf)> = Vec::new();
            if let Ok(entradas) = std::fs::read_dir(&dir_media) {
                for e in entradas.flatten() {
                    let nombre = e.file_name().to_string_lossy().to_string();
                    if nombre.ends_with(".crypt14") || nombre.ends_with(".crypt15") {
                        let bytes = e.metadata().map(|m| m.len()).unwrap_or(0);
                        candidatas.push((bytes, e.path()));
                    }
                }
            }
            candidatas.sort_by(|a, b| b.0.cmp(&a.0));
            let Some((_, cifrada)) = candidatas.first().cloned() else {
                informe.push(json!({
                    "service": servicio,
                    "ok": false,
                    "error": "there is no database in clear and no encrypted copy",
                }));
                continue;
            };
            let clave = match std::fs::read(format!("{}/files/key", base)) {
                Ok(k) => k,
                Err(e) => {
                    informe.push(
                        json!({"service": servicio, "ok": false, "error": format!("key: {}", e)}),
                    );
                    continue;
                }
            };
            let mut head = vec![0u8; 4096];
            let leido = std::fs::File::open(&cifrada)
                .and_then(|mut f| f.read(&mut head))
                .unwrap_or(0);
            head.truncate(leido);
            let Some(l) = descubrir_layout(&clave, &head) else {
                informe.push(json!({
                    "service": servicio,
                    "ok": false,
                    "error": "the layout of the encrypted copy was not found",
                }));
                continue;
            };
            let destino = dir.join("msgstore.db");
            match descifrar_fichero(&clave, &cifrada, &destino, &l) {
                Ok(bytes) => {
                    ruta = destino;
                    origen = format!("{} (decrypted)", cifrada.display());
                    layout = Some(l);
                    informe.push(json!({
                        "service": servicio,
                        "decrypted": true,
                        "bytes": bytes,
                        "layout": {
                            "key_offset": l.clave,
                            "nonce": format!("{:?}", l.nonce),
                            "header": l.cabecera,
                            "counter": l.contador,
                        },
                    }));
                }
                Err(e) => {
                    informe.push(json!({"service": servicio, "ok": false, "error": e}));
                    continue;
                }
            }
        }
        let conn = match rusqlite::Connection::open_with_flags(
            &ruta,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        ) {
            Ok(c) => c,
            Err(e) => {
                informe.push(
                    json!({"service": servicio, "ok": false, "error": format!("open: {}", e)}),
                );
                continue;
            }
        };
        let esquema = match descubrir_esquema(&conn) {
            Ok(e) => e,
            Err(e) => {
                informe.push(json!({"service": servicio, "ok": false, "error": e}));
                continue;
            }
        };
        let desde = if cursor_es_reciente() {
            leer_cursor()
        } else {
            0
        };
        match leer_conversaciones(&conn, &esquema, desde, max) {
            Ok((mut convs, max_ts)) => {
                let chats = convs.len();
                let mensajes: usize = convs
                    .iter()
                    .map(|c| c["messages"].as_array().map(|a| a.len()).unwrap_or(0))
                    .sum();
                // The media of the messages: it is attached to ITS message
                // and it is copied into the vault (content addressed).
                let media = adjunta_media(&conn, paquete, &mut convs);
                let total = fusionar(convs);
                if max_ts > desde {
                    guardar_cursor(max_ts, chats);
                }
                if origen.starts_with("msgstore.db (clear)") {
                    let (mtime, bytes) = marca_de(&db);
                    guardar_marca(mtime, bytes);
                }
                total_chats += chats;
                total_mensajes += mensajes;
                informe.push(json!({
                    "service": servicio,
                    "ok": true,
                    "source": origen,
                    "schema": {
                        "table": esquema.tabla,
                        "chat": esquema.chat,
                        "text": esquema.texto,
                        "ts": esquema.ts,
                    },
                    "chats_read": chats,
                    "messages_read": mensajes,
                    "media": media,
                    "cursor_ts": max_ts,
                    "store_total": total,
                    "layout": layout.map(|l| json!({"header": l.cabecera, "counter": l.contador})),
                }));
            }
            Err(e) => informe.push(json!({"service": servicio, "ok": false, "error": e})),
        }
    }
    // The work files are removed: the copy of the database is not kept.
    for nombre in ["msgstore.db", "msgstore.db-wal", "msgstore.db-shm"] {
        let _ = std::fs::remove_file(dir.join(nombre));
    }
    json!({
        "ok": true,
        "apps": informe,
        "chats_read": total_chats,
        "messages_read": total_mensajes,
        "cursor_ts": leer_cursor(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_block_of_aes256_is_the_one_of_fips_197() {
        let key: [u8; 32] = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b,
            0x1c, 0x1d, 0x1e, 0x1f,
        ];
        let plain: [u8; 16] = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let cipher = aes256_bloque(&key, &plain);
        let esperado: [u8; 16] = [
            0x8e, 0xa2, 0xb7, 0xca, 0x51, 0x67, 0x45, 0xbf, 0xea, 0xfc, 0x49, 0x90, 0x4b, 0x49,
            0x60, 0x89,
        ];
        assert_eq!(
            cipher, esperado,
            "AES-256 does not match the vector of FIPS-197"
        );
    }

    #[test]
    fn the_sbox_is_the_one_of_the_aes() {
        let s = sbox();
        assert_eq!(s[0x00], 0x63);
        assert_eq!(s[0x01], 0x7c);
        assert_eq!(s[0x53], 0xed);
        assert_eq!(s[0xff], 0x16);
    }

    #[test]
    fn the_layout_is_discovered_and_the_copy_is_decrypted() {
        // A fake encrypted copy: 67 bytes of header, the key at 126 of the
        // `key` file and the nonce at 110 (the layout of crypt14).
        let mut clave = vec![0u8; 158];
        for (i, b) in clave.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(7).wrapping_add(3);
        }
        let key: [u8; 32] = clave[126..158].try_into().unwrap();
        let nonce: [u8; 12] = clave[110..122].try_into().unwrap();
        let mut claro = b"SQLite format 3\0".to_vec();
        claro.extend_from_slice(&[0u8; 64]);
        let cifrado = ctr_descifrar(&Aes256::new(&key), &nonce, &claro, 2);
        let mut db = vec![0xAB; 67];
        db.extend_from_slice(&cifrado);
        let l = descubrir_layout(&clave, &db).expect("the layout has to be found");
        assert_eq!(l.clave, 126);
        assert_eq!(l.cabecera, 67);
        assert_eq!(l.contador, 2);
        assert_eq!(l.nonce, OrigenNonce::Clave(110));
        let k = clave_de(&l, &clave).unwrap();
        let n = nonce_de(&l, &clave, &db).unwrap();
        assert_eq!(
            ctr_descifrar(&Aes256::new(&k), &n, &db[l.cabecera..], l.contador),
            claro
        );
    }

    #[test]
    fn the_lid_of_whatsapp_resolves_its_phone_and_its_masked_name() {
        let dir = std::env::temp_dir().join(format!("md-wa-lid-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ruta = dir.join("msgstore.db");
        {
            let conn = rusqlite::Connection::open(&ruta).unwrap();
            conn.execute_batch(
                "CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
                 CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
                 CREATE TABLE messages (_id INTEGER PRIMARY KEY, chat_row_id INTEGER, from_me INTEGER, timestamp INTEGER, text_data TEXT);
                 CREATE TABLE jid_map (lid_row_id INTEGER, jid_row_id INTEGER, sort_id INTEGER);
                 CREATE TABLE lid_display_name (lid_row_id INTEGER, display_name TEXT, username TEXT);
                 INSERT INTO jid VALUES (1, '34600111222@s.whatsapp.net');
                 INSERT INTO jid VALUES (2, '174143911788640@lid');
                 INSERT INTO jid VALUES (3, '194931838697483@lid');
                 INSERT INTO jid_map VALUES (2, 1, 1);
                 INSERT INTO lid_display_name VALUES (3, '+34∙∙∙∙∙∙∙22', NULL);
                 INSERT INTO chat VALUES (1, 2, NULL);
                 INSERT INTO chat VALUES (2, 3, NULL);
                 INSERT INTO messages VALUES (1, 1, 0, 1700000000000, 'hola');
                 INSERT INTO messages VALUES (2, 2, 0, 1700000060000, 'buenas');",
            )
            .unwrap();
        }
        let conn = rusqlite::Connection::open_with_flags(
            &ruta,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let esquema = descubrir_esquema(&conn).unwrap();
        let (convs, _) = leer_conversaciones(&conn, &esquema, 0, 100).unwrap();
        assert_eq!(convs.len(), 2);
        let con_telefono = convs
            .iter()
            .find(|c| c["id"] == json!("174143911788640@lid"))
            .expect("the LID with a phone");
        assert_eq!(con_telefono["peer_phone"], json!("34600111222"));
        let sin_telefono = convs
            .iter()
            .find(|c| c["id"] == json!("194931838697483@lid"))
            .expect("the LID without a phone");
        assert_eq!(sin_telefono["peer_phone"], json!(""));
        assert_eq!(
            sin_telefono["title"],
            json!("+34∙∙∙∙∙∙∙22"),
            "the name the app shows"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_conversations_are_read_from_the_schema_of_whatsapp() {
        let dir = std::env::temp_dir().join(format!("md-wa-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ruta = dir.join("msgstore.db");
        {
            let conn = rusqlite::Connection::open(&ruta).unwrap();
            conn.execute_batch(
                "CREATE TABLE jid (_id INTEGER PRIMARY KEY, raw_string TEXT);
                 CREATE TABLE chat (_id INTEGER PRIMARY KEY, jid_row_id INTEGER, subject TEXT);
                 CREATE TABLE messages (_id INTEGER PRIMARY KEY, chat_row_id INTEGER, from_me INTEGER, timestamp INTEGER, text_data TEXT);
                 INSERT INTO jid VALUES (1, '34600111222@s.whatsapp.net');
                 INSERT INTO chat VALUES (1, 1, 'Juan');
                 INSERT INTO messages VALUES (1, 1, 0, 1700000000000, 'hola');
                 INSERT INTO messages VALUES (2, 1, 1, 1700000060000, 'buenas');
                 INSERT INTO messages VALUES (3, 1, 0, 1700000120000, '¿qué tal?');
                 INSERT INTO messages VALUES (4, 1, 1, 1700000180000, NULL);",
            )
            .unwrap();
        }
        let conn = rusqlite::Connection::open_with_flags(
            &ruta,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let esquema = descubrir_esquema(&conn).unwrap();
        assert_eq!(esquema.tabla, "messages");
        assert_eq!(esquema.chat, "chat_row_id");
        assert_eq!(esquema.texto, "text_data");
        let (convs, max_ts) = leer_conversaciones(&conn, &esquema, 0, 100).unwrap();
        assert_eq!(convs.len(), 1);
        assert_eq!(convs[0]["id"], json!("34600111222@s.whatsapp.net"));
        assert_eq!(convs[0]["title"], json!("Juan"));
        let msgs = convs[0]["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3, "the message without text is not imported");
        assert_eq!(msgs[0]["role"], json!("them"));
        assert_eq!(msgs[1]["role"], json!("me"));
        // The text is stored AS IT IS: nothing is translated.
        assert_eq!(msgs[2]["content"], json!("¿qué tal?"));
        assert_eq!(max_ts, 1700000120000);
        // The first run keeps the NEWEST of every chat: with a cap of two,
        // the two newest of the chat (the third one is left for later).
        let (pocas, _) = leer_conversaciones(&conn, &esquema, 0, 2).unwrap();
        let msgs = pocas[0]["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1]["content"], json!("¿qué tal?"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
