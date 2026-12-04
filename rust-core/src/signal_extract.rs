//! The conversations of Signal and of its forks (Molly): taken from the
//! device when their database can be read, and reported honestly when it
//! cannot.
//!
//! MEASURED (2026-12-04, the boss): the names of the other party have to
//! show up in Signal and Molly too, not only in WhatsApp and Telegram.
//!
//! WHICH CLIENTS
//! -------------
//! The clients are NOT a fixed list: every package of the device that has a
//! `databases/signal.db` is discovered, so a fork that nobody knew is read
//! like the official one (`org.thoughtcrime.securesms`, `im.molly.app`,
//! `org.mollyim.molly`, `org.mollyim.mollytester`, ...).
//!
//! THE ENCRYPTED DATABASE
//! ----------------------
//! MEASURED (2026-12-04, the phone): Molly (`im.molly.app`) keeps
//! `signal.db` ENCRYPTED with SQLCipher (its first 16 bytes are not the
//! magic of SQLite) and the passphrase is `pref_database_encrypted_secret`
//! of `shared_prefs/im.molly.app.xml`, wrapped by a key of the
//! AndroidKeyStore (`shared_prefs/MasterKeys.xml` holds `master_secret` and
//! `encryption_iv`).  A key of the TEE cannot be exported, so the daemon
//! does NOT decrypt it and does NOT invent anything: the report says
//! `encrypted` with the reason.  The owner has the switch that makes it
//! readable: Molly has the setting **Data at rest > Database encryption**;
//! with it off the database is plain SQLite and this extractor reads it.
//!
//! WHAT IS READ
//! ------------
//! The schema is introspected (the versions of Signal and of its forks do
//! not have the same tables): the messages (`message`, `sms` or `mms`), the
//! threads (`thread`) and the recipients (`recipient`).  The phone of the
//! peer is stored in `peer_phone`, so the hub resolves the NAME with the
//! contacts of the phone.  The text of every message is stored as it is:
//! nothing is translated.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The magic of a SQLite file.
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

/// The messages the first import reads of EVERY thread (the newest ones).
pub const NEWEST_PER_CHAT: usize = 200;

/// One client of the family of Signal that the daemon knows about.
///
/// The list is only a HINT: the device can have more forks and they are
/// discovered by their database.
#[derive(Clone, Copy, Debug)]
pub struct Cliente {
    /// The service in the store.
    pub servicio: &'static str,
    /// The package of the app.
    pub paquete: &'static str,
}

/// The clients the daemon knows about.
pub const CLIENTES: &[Cliente] = &[
    Cliente {
        servicio: "signal",
        paquete: "org.thoughtcrime.securesms",
    },
    Cliente {
        servicio: "signal",
        paquete: "im.molly.app",
    },
    Cliente {
        servicio: "signal",
        paquete: "org.mollyim.molly",
    },
    Cliente {
        servicio: "signal",
        paquete: "org.mollyim.mollytester",
    },
];

/// The root of the data of the apps of the device.
///
/// The environment variable exists so the tests can point the extractor at a
/// temporary tree instead of the real device.
fn raiz_datos() -> String {
    std::env::var("MD_SIGNAL_DATA_ROOT").unwrap_or_else(|_| "/data/data".to_string())
}

/// The directory of the extractor of the instance.
fn dir_trabajo() -> PathBuf {
    let d = PathBuf::from(crate::cockpit_server::state_dir()).join("signal");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// The cursors of the last import (`package|thread` -> the newest date).
fn ruta_cursores() -> PathBuf {
    dir_trabajo().join("cursors.json")
}

/// The cursors of the last import.
fn leer_cursores() -> BTreeMap<String, i64> {
    let Ok(text) = std::fs::read_to_string(ruta_cursores()) else {
        return BTreeMap::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    if let Some(obj) = v.as_object() {
        for (k, x) in obj {
            if let Some(n) = x.as_i64() {
                out.insert(k.clone(), n);
            }
        }
    }
    out
}

/// Saves the cursors of the import.
fn guardar_cursores(cursores: &BTreeMap<String, i64>) {
    let mut obj = serde_json::Map::new();
    for (k, v) in cursores {
        obj.insert(k.clone(), json!(v));
    }
    let _ = crate::util_fs::write_atomic(
        &ruta_cursores(),
        Value::Object(obj).to_string().as_bytes(),
        0o600,
    );
}

/// An identifier of SQL, quoted.
fn ident(nombre: &str) -> String {
    format!("\"{}\"", nombre.replace('"', "\"\""))
}

/// The tables of a database.
fn tablas(conn: &rusqlite::Connection) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(mut stmt) = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'") else {
        return out;
    };
    if let Ok(filas) = stmt.query_map([], |row| row.get::<_, String>(0)) {
        for t in filas.flatten() {
            out.push(t);
        }
    }
    out
}

/// The columns of a table.
fn columnas(conn: &rusqlite::Connection, tabla: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info({})", ident(tabla))) else {
        return out;
    };
    if let Ok(filas) = stmt.query_map([], |row| row.get::<_, String>(1)) {
        for c in filas.flatten() {
            out.push(c);
        }
    }
    out
}

/// The first column of `candidatas` that the table has.
fn primera(cols: &[String], candidatas: &[&str]) -> Option<String> {
    candidatas
        .iter()
        .find(|c| cols.iter().any(|x| x == *c))
        .map(|c| c.to_string())
}

/// A value of SQLite as text (empty when it is not text or a number).
fn a_texto(v: &rusqlite::types::Value) -> String {
    match v {
        rusqlite::types::Value::Text(t) => t.clone(),
        rusqlite::types::Value::Integer(n) => n.to_string(),
        rusqlite::types::Value::Real(f) => f.to_string(),
        _ => String::new(),
    }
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

/// The schema of this version of the client.
#[derive(Clone, Debug, Default)]
pub struct Esquema {
    /// The table of the messages.
    pub tabla_mensajes: String,
    /// The column of the identifier of the message.
    pub col_id: String,
    /// The column of the thread the message belongs to.
    pub col_hilo: String,
    /// The column of the date (milliseconds in Signal).
    pub col_fecha: String,
    /// The column of the text.
    pub col_texto: String,
    /// The column that says who sent it (`type`, `msg_box`, `is_outgoing`).
    pub col_salida: Option<String>,
    /// The column of the sender (a recipient).
    pub col_remitente: Option<String>,
    /// The table of the threads.
    pub tabla_hilos: Option<String>,
    /// The column of the thread that points at its recipient.
    pub col_hilo_receptor: Option<String>,
    /// The table of the recipients.
    pub tabla_receptores: Option<String>,
}

/// DISCOVERS the schema of this version of the client.
pub fn descubrir_esquema(conn: &rusqlite::Connection) -> Result<Esquema, String> {
    let tablas = tablas(conn);
    let tabla = ["message", "messages", "sms", "mms"]
        .iter()
        .find(|t| tablas.iter().any(|x| x == *t))
        .ok_or_else(|| "there is no table of messages (message, sms, mms) in this database".to_string())?
        .to_string();
    let cols = columnas(conn, &tabla);
    let col_id = primera(&cols, &["_id", "id", "rowid"])
        .ok_or_else(|| "the table of messages has no identifier column".to_string())?;
    let col_hilo = primera(&cols, &["thread_id", "thread", "dialog_id"])
        .ok_or_else(|| "the table of messages has no thread column".to_string())?;
    let col_fecha = primera(&cols, &["date_received", "date_sent", "date", "timestamp", "time"])
        .ok_or_else(|| "the table of messages has no date column".to_string())?;
    let col_texto = primera(&cols, &["body", "text", "message", "content"])
        .ok_or_else(|| "the table of messages has no text column".to_string())?;
    let col_salida = primera(&cols, &["type", "msg_box", "is_outgoing", "out", "outgoing"]);
    let col_remitente = primera(
        &cols,
        &["from_recipient_id", "recipient_id", "from_id", "address", "from"],
    );
    let tabla_hilos = ["thread", "threads"]
        .iter()
        .find(|t| tablas.iter().any(|x| x == *t))
        .map(|t| t.to_string());
    let col_hilo_receptor = tabla_hilos.as_ref().and_then(|t| {
        primera(
            &columnas(conn, t),
            &["recipient_id", "recipient", "address", "peer_id"],
        )
    });
    let tabla_receptores = ["recipient", "recipients"]
        .iter()
        .find(|t| tablas.iter().any(|x| x == *t))
        .map(|t| t.to_string());
    Ok(Esquema {
        tabla_mensajes: tabla,
        col_id,
        col_hilo,
        col_fecha,
        col_texto,
        col_salida,
        col_remitente,
        tabla_hilos,
        col_hilo_receptor,
        tabla_receptores,
    })
}

/// One recipient of the client (a person or a group).
#[derive(Clone, Debug, Default)]
pub struct Receptor {
    /// The phone, as the client stores it (`+34600000001`).
    pub telefono: String,
    /// The name the owner sees in the app.
    pub nombre: String,
}

/// The recipients of the client.
fn receptores(conn: &rusqlite::Connection, esquema: &Esquema) -> BTreeMap<i64, Receptor> {
    let mut out: BTreeMap<i64, Receptor> = BTreeMap::new();
    let Some(tabla) = &esquema.tabla_receptores else {
        return out;
    };
    let cols = columnas(conn, tabla);
    let Some(id_col) = primera(&cols, &["_id", "id", "rowid"]) else {
        return out;
    };
    let phone_col = primera(&cols, &["phone", "e164", "number", "phone_number"]);
    let display_col = primera(&cols, &["system_display_name", "display_name"]);
    let joined_col = primera(&cols, &["profile_joined_name", "joined_name"]);
    let given_col = primera(&cols, &["profile_given_name", "given_name", "first_name"]);
    let family_col = primera(&cols, &["profile_family_name", "family_name", "last_name"]);
    let nick_col = primera(&cols, &["nickname", "nick_name"]);
    let email_col = primera(&cols, &["email"]);
    let expr = |c: &Option<String>| c.as_ref().map(|x| ident(x)).unwrap_or_else(|| "NULL".to_string());
    let sql = format!(
        "SELECT {id}, {phone}, {display}, {joined}, {given}, {family}, {nick}, {email} FROM {t}",
        id = ident(&id_col),
        phone = expr(&phone_col),
        display = expr(&display_col),
        joined = expr(&joined_col),
        given = expr(&given_col),
        family = expr(&family_col),
        nick = expr(&nick_col),
        email = expr(&email_col),
        t = ident(tabla)
    );
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return out;
    };
    let Ok(filas) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, rusqlite::types::Value>(1)?,
            row.get::<_, rusqlite::types::Value>(2)?,
            row.get::<_, rusqlite::types::Value>(3)?,
            row.get::<_, rusqlite::types::Value>(4)?,
            row.get::<_, rusqlite::types::Value>(5)?,
            row.get::<_, rusqlite::types::Value>(6)?,
            row.get::<_, rusqlite::types::Value>(7)?,
        ))
    }) else {
        return out;
    };
    for (id, phone, display, joined, given, family, nick, email) in filas.flatten() {
        let mut nombre = a_texto(&display);
        if nombre.trim().is_empty() {
            nombre = a_texto(&joined);
        }
        if nombre.trim().is_empty() {
            nombre = format!("{} {}", a_texto(&given), a_texto(&family));
        }
        if nombre.trim().is_empty() {
            nombre = a_texto(&nick);
        }
        let nombre = nombre.trim().to_string();
        let mut telefono = a_texto(&phone);
        if telefono.trim().is_empty() {
            telefono = a_texto(&email);
        }
        out.insert(
            id,
            Receptor {
                telefono: telefono.trim().to_string(),
                nombre,
            },
        );
    }
    out
}

/// The threads of the client with their recipient.
fn hilos(conn: &rusqlite::Connection, esquema: &Esquema) -> BTreeMap<i64, Option<i64>> {
    let mut out: BTreeMap<i64, Option<i64>> = BTreeMap::new();
    if let (Some(tabla), Some(col)) = (&esquema.tabla_hilos, &esquema.col_hilo_receptor) {
        let cols = columnas(conn, tabla);
        if let Some(id_col) = primera(&cols, &["_id", "id", "rowid"]) {
            let sql = format!(
                "SELECT {}, {} FROM {}",
                ident(&id_col),
                ident(col),
                ident(tabla)
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(filas) = stmt.query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, rusqlite::types::Value>(1)?,
                    ))
                }) {
                    for (id, receptor) in filas.flatten() {
                        out.insert(id, a_i64(&receptor));
                    }
                }
            }
        }
    }
    if out.is_empty() {
        // Without a table of threads the threads are the distinct ones of
        // the messages.
        let sql = format!(
            "SELECT DISTINCT {} FROM {}",
            ident(&esquema.col_hilo),
            ident(&esquema.tabla_mensajes)
        );
        if let Ok(mut stmt) = conn.prepare(&sql) {
            if let Ok(filas) = stmt.query_map([], |row| row.get::<_, rusqlite::types::Value>(0)) {
                for v in filas.flatten() {
                    if let Some(id) = a_i64(&v) {
                        out.insert(id, None);
                    }
                }
            }
        }
    }
    out
}

/// What one read produced.
#[derive(Clone, Debug, Default)]
pub struct Lectura {
    /// The conversations, in the schema of the store.
    pub conversaciones: Vec<Value>,
    /// The new cursor of every thread.
    pub cursores: BTreeMap<i64, i64>,
    /// How many messages were read.
    pub leidos: usize,
    /// How many messages had no text (a sticker, a media without caption).
    pub sin_texto: usize,
}

/// The date in Unix seconds (Signal keeps milliseconds).
fn segundos(fecha: i64) -> i64 {
    if fecha > 100_000_000_000 {
        fecha / 1000
    } else {
        fecha
    }
}

/// READS the conversations of an open database of a client.
///
/// `cursores` is the cursor of every thread of the last import: the threads
/// that are not in it are read from their newest messages.
pub fn leer_conversaciones(
    conn: &rusqlite::Connection,
    esquema: &Esquema,
    paquete: &str,
    cursores: &BTreeMap<i64, i64>,
    max_mensajes: usize,
) -> Result<Lectura, String> {
    // MEASURED (2026-12-04, the boss): every conversation carries its
    // account: the account of the device for Signal.
    let cuenta = cuenta_propia(conn, paquete);
    let mut lectura = Lectura::default();
    let receptores = receptores(conn, esquema);
    let hilos = hilos(conn, esquema);
    let t = ident(&esquema.tabla_mensajes);
    let id = ident(&esquema.col_id);
    let hilo = ident(&esquema.col_hilo);
    let fecha = ident(&esquema.col_fecha);
    let texto = ident(&esquema.col_texto);
    let salida = esquema
        .col_salida
        .as_ref()
        .map(|c| ident(c))
        .unwrap_or_else(|| "NULL".to_string());
    let remitente = esquema
        .col_remitente
        .as_ref()
        .map(|c| ident(c))
        .unwrap_or_else(|| "NULL".to_string());
    // `type`/`msg_box` of Signal: 1 is the inbox and 2, 4, 5 and 6 are the
    // messages this device sent; a boolean column (`is_outgoing`) is 1 when
    // this device sent it.
    let booleana = esquema
        .col_salida
        .as_deref()
        .map(|c| c == "is_outgoing" || c == "out" || c == "outgoing")
        .unwrap_or(false);

    for (chat, receptor) in hilos {
        let cursor = cursores.get(&chat).copied();
        let sql = match cursor {
            Some(_) => format!(
                "SELECT {id}, {fecha}, {salida}, {texto}, {remitente} FROM {t} \
                 WHERE {hilo} = ?1 AND {fecha} > ?2 ORDER BY {fecha} ASC LIMIT ?3"
            ),
            None => format!(
                "SELECT {id}, {fecha}, {salida}, {texto}, {remitente} FROM ( \
                 SELECT {id}, {fecha}, {salida}, {texto}, {remitente}, \
                 ROW_NUMBER() OVER (PARTITION BY {hilo} ORDER BY {fecha} DESC) AS rn \
                 FROM {t} WHERE {hilo} = ?1) WHERE rn <= ?2 ORDER BY {fecha} ASC"
            ),
        };
        let params: Vec<i64> = match cursor {
            Some(c) => vec![chat, c, max_mensajes as i64],
            None => vec![chat, max_mensajes as i64],
        };
        let Ok(mut stmt) = conn.prepare(&sql) else {
            continue;
        };
        let Ok(filas) = stmt.query_map(rusqlite::params_from_iter(params.iter()), |row| {
            Ok((
                row.get::<_, rusqlite::types::Value>(0)?,
                row.get::<_, rusqlite::types::Value>(1)?,
                row.get::<_, rusqlite::types::Value>(2)?,
                row.get::<_, rusqlite::types::Value>(3)?,
                row.get::<_, rusqlite::types::Value>(4)?,
            ))
        }) else {
            continue;
        };
        let mut mensajes: Vec<Value> = Vec::new();
        let mut ultimo = cursor.unwrap_or(0);
        for (id_v, fecha_v, salida_v, texto_v, remitente_v) in filas.flatten() {
            let Some(mid) = a_i64(&id_v) else {
                continue;
            };
            let Some(f) = a_i64(&fecha_v) else {
                continue;
            };
            let contenido = a_texto(&texto_v);
            if contenido.trim().is_empty() {
                lectura.sin_texto += 1;
                continue;
            }
            let mio = match a_i64(&salida_v) {
                Some(v) if booleana => v != 0,
                Some(v) => matches!(v, 2 | 4 | 5 | 6),
                None => false,
            };
            let mut msg = json!({
                "id": format!("{}:{}", chat, mid),
                "role": if mio { "me" } else { "them" },
                "content": contenido,
                "ts": segundos(f) as f64,
                "kind": "text",
                "verified": true,
            });
            // The sender of a message of a group, when the client keeps it.
            if !mio {
                if let Some(r) = a_i64(&remitente_v).and_then(|r| receptores.get(&r)) {
                    if !r.nombre.is_empty() {
                        msg["sender"] = json!(r.nombre);
                    }
                }
            }
            mensajes.push(msg);
            lectura.leidos += 1;
            if f > ultimo {
                ultimo = f;
            }
        }
        if mensajes.is_empty() {
            continue;
        }
        let r = receptor.and_then(|x| receptores.get(&x));
        let nombre = r.map(|x| x.nombre.clone()).unwrap_or_default();
        let telefono = r.map(|x| x.telefono.clone()).unwrap_or_default();
        let titulo = if nombre.trim().is_empty() {
            if telefono.trim().is_empty() {
                format!("thread {chat}")
            } else {
                telefono.clone()
            }
        } else {
            nombre
        };
        lectura.conversaciones.push(json!({
            "service": "signal",
            "id": format!("signal:{}:thread_{}", paquete, chat),
            "account": cuenta.to_json(),
            "title": titulo,
            "updated_at": segundos(ultimo) as f64,
            "model": "",
            "messages": mensajes,
            "source": format!("{}/databases/signal.db", paquete),
            "origin": "local_db",
            "access": "completo",
            "hub_source": "signal",
            "note": "",
            "peer_phone": telefono,
            "client": paquete,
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
        if svc == "signal" {
            por_clave.insert(format!("{svc}|{id}"), c);
        }
    }
    let mut salida: Vec<Value> = Vec::new();
    for mut c in nuevas {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let clave = format!("signal|{id}");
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

/// Copies a file (0600).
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
/// The WAL is not optional: the newest messages live there until the
/// checkpoint, so a copy without it loses them.
fn copiar_con_wal(origen: &Path, destino: &Path) -> Result<u64, String> {
    let bytes = match copiar(origen, destino) {
        Ok(b) => b,
        Err(e) => {
            // The daemon without permissions on the data of the app: the root
            // shell of the device copies it (only on the device: on a laptop
            // or in the CI there is no `su` and nothing to copy).
            if cfg!(target_os = "android") {
                let script = format!(
                    "cat {} > {} 2>/dev/null",
                    crate::android::sh_quote(&origen.display().to_string()),
                    crate::android::sh_quote(&destino.display().to_string())
                );
                let _ = crate::android::root_exec(&script, 300_000, 200_000);
            }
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

/// Whether the database is encrypted (its first bytes are not the magic of
/// SQLite).
fn cifrada(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 16];
    match f.read(&mut head) {
        Ok(n) if n == 16 => &head != SQLITE_MAGIC,
        _ => false,
    }
}

/// Every package of the device that has a `databases/signal.db` (the known
/// clients first, then the forks that nobody knew).
fn paquetes() -> Vec<String> {
    let mut out: Vec<String> = CLIENTES.iter().map(|c| c.paquete.to_string()).collect();
    let raiz = raiz_datos();
    if let Ok(entradas) = std::fs::read_dir(&raiz) {
        for e in entradas.flatten() {
            let nombre = e.file_name().to_string_lossy().to_string();
            if out.contains(&nombre) {
                continue;
            }
            if PathBuf::from(format!("{raiz}/{nombre}/databases/signal.db")).is_file() {
                out.push(nombre);
            }
        }
    }
    out
}

/// The account of the device for Signal (its own number).
///
/// MEASURED (2026-12-04, the phone): the database of Signal is encrypted
/// with SQLCipher and the key is in the keystore of the device: the number
/// of the account CANNOT be read and the cipher is not attacked.  The
/// account is recorded as "not read" and the source says so.
fn cuenta_propia(conn: &rusqlite::Connection, paquete: &str) -> crate::accounts::Ref {
    if let Ok(mut stmt) = conn.prepare("SELECT e164 FROM recipients LIMIT 1") {
        if let Ok(filas) = stmt.query_map([], |r| r.get::<_, Option<String>>(0)) {
            for valor in filas.flatten().flatten() {
                let valor = valor.trim().to_string();
                if !valor.is_empty() {
                    return crate::accounts::register(
                        "signal",
                        crate::accounts::Kind::Phone,
                        &valor,
                        &format!("{}/databases/signal.db:recipients.e164", paquete),
                    );
                }
            }
        }
    }
    crate::accounts::unread(
        "signal",
        crate::accounts::Kind::Phone,
        &format!(
            "{}/databases/signal.db (the database is encrypted: the account of the device could not be read)",
            paquete
        ),
    )
}

/// What the device has of one package (no secrets).
fn estado_paquete(paquete: &str) -> Value {
    let db = PathBuf::from(format!(
        "{}/{}/databases/signal.db",
        raiz_datos(),
        paquete
    ));
    json!({
        "package": paquete,
        "service": "signal",
        "installed": PathBuf::from(format!("{}/{}", raiz_datos(), paquete)).is_dir(),
        "database": db.display().to_string(),
        "bytes": std::fs::metadata(&db).map(|m| m.len()).unwrap_or(0),
        "wal": PathBuf::from(format!("{}-wal", db.display())).is_file(),
        "encrypted": cifrada(&db),
    })
}

/// The reason why an encrypted database is not read (the measured facts).
const MOTIVO_CIFRADA: &str = "the database is encrypted with SQLCipher: its first bytes are not the magic of SQLite. The passphrase is pref_database_encrypted_secret of shared_prefs/<package>.xml, wrapped by a key of the AndroidKeyStore (shared_prefs/MasterKeys.xml holds master_secret and encryption_iv), and a key of the TEE cannot be exported. Molly has the setting 'Data at rest > Database encryption': with it off the database is plain SQLite and MegaDaemon reads it.";

/// What the device has: the state of the extraction (no secrets).
pub fn estado() -> Value {
    let clientes: Vec<Value> = paquetes()
        .iter()
        .filter(|p| estado_paquete(p)["installed"].as_bool().unwrap_or(false))
        .map(|p| estado_paquete(p))
        .collect();
    json!({
        "ok": true,
        "clients": clientes,
        "cursors": leer_cursores().len(),
        "store": ruta_cursores().display().to_string(),
    })
}

/// EXTRACTS the conversations of every client of the family of Signal that
/// is installed and whose database can be read.
pub fn extraer(max_mensajes: usize) -> Value {
    let max = max_mensajes.max(1);
    let mut clientes: Vec<Value> = Vec::new();
    let mut chats_leidos = 0usize;
    let mut mensajes_leidos = 0usize;
    let mut sin_texto = 0usize;
    let errores: Vec<String> = Vec::new();
    let cursores = leer_cursores();
    let mut nuevos_cursores: BTreeMap<String, i64> = BTreeMap::new();

    for paquete in paquetes() {
        let mut info = estado_paquete(&paquete);
        if !info["installed"].as_bool().unwrap_or(false) {
            continue;
        }
        let db = PathBuf::from(format!(
            "{}/{}/databases/signal.db",
            raiz_datos(),
            paquete
        ));
        if !db.is_file() {
            info["ok"] = json!(false);
            info["error"] = json!("no_database");
            info["reason"] = json!("the package has no databases/signal.db");
            clientes.push(info);
            continue;
        }
        if cifrada(&db) {
            info["ok"] = json!(false);
            info["error"] = json!("encrypted");
            info["reason"] = json!(MOTIVO_CIFRADA);
            clientes.push(info);
            continue;
        }
        let copia = dir_trabajo().join(format!("{paquete}.db"));
        let bytes = match copiar_con_wal(&db, &copia) {
            Ok(b) => b,
            Err(e) => {
                info["ok"] = json!(false);
                info["error"] = json!("copy_failed");
                info["reason"] = json!(e);
                clientes.push(info);
                continue;
            }
        };
        let conn = match rusqlite::Connection::open_with_flags(
            &copia,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        ) {
            Ok(c) => c,
            Err(e) => {
                info["ok"] = json!(false);
                info["error"] = json!("open_failed");
                info["reason"] = json!(e.to_string());
                clientes.push(info);
                continue;
            }
        };
        let esquema = match descubrir_esquema(&conn) {
            Ok(e) => e,
            Err(e) => {
                info["ok"] = json!(false);
                info["error"] = json!("unknown_schema");
                info["reason"] = json!(e);
                clientes.push(info);
                continue;
            }
        };
        let previos: BTreeMap<i64, i64> = cursores
            .iter()
            .filter_map(|(k, v)| {
                k.strip_prefix(&format!("{paquete}|"))
                    .and_then(|x| x.parse::<i64>().ok())
                    .map(|hilo| (hilo, *v))
            })
            .collect();
        let lectura = match leer_conversaciones(&conn, &esquema, &paquete, &previos, max) {
            Ok(l) => l,
            Err(e) => {
                info["ok"] = json!(false);
                info["error"] = json!("read_failed");
                info["reason"] = json!(e);
                clientes.push(info);
                continue;
            }
        };
        drop(conn);
        for sufijo in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", copia.display(), sufijo));
        }
        let chats = lectura.conversaciones.len();
        let mensajes = lectura.leidos;
        chats_leidos += chats;
        mensajes_leidos += mensajes;
        sin_texto += lectura.sin_texto;
        for (hilo, fecha) in &lectura.cursores {
            nuevos_cursores.insert(format!("{paquete}|{hilo}"), *fecha);
        }
        let total = fusionar(lectura.conversaciones);
        info["ok"] = json!(true);
        info["copied_bytes"] = json!(bytes);
        info["chats_read"] = json!(chats);
        info["messages_read"] = json!(mensajes);
        info["messages_without_text"] = json!(lectura.sin_texto);
        info["conversations_in_store"] = json!(total);
        clientes.push(info);
    }

    // The cursors of the clients that were not read this time are kept.
    for (k, v) in cursores.iter() {
        nuevos_cursores.entry(k.clone()).or_insert(*v);
    }
    guardar_cursores(&nuevos_cursores);

    json!({
        "ok": true,
        "clients": clientes,
        "chats_read": chats_leidos,
        "messages_read": mensajes_leidos,
        "messages_without_text": sin_texto,
        "cursors": nuevos_cursores.len(),
        "errors": errores,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database with the schema of Signal (the unified table of messages).
    fn sample_db(path: &Path) -> rusqlite::Connection {
        let conn = rusqlite::Connection::open(path).expect("the database is created");
        conn.execute_batch(
            "CREATE TABLE recipient (_id INTEGER PRIMARY KEY, phone TEXT, system_display_name TEXT,
                profile_given_name TEXT, profile_family_name TEXT, nickname TEXT, email TEXT);
             INSERT INTO recipient VALUES (1, '+34600000001', 'Ada Lovelace', 'Ada', 'Lovelace', NULL, NULL);
             INSERT INTO recipient VALUES (2, NULL, 'The Group', NULL, NULL, NULL, NULL);
             INSERT INTO recipient VALUES (3, '+34600000002', NULL, 'Grace', 'Hopper', NULL, NULL);
             CREATE TABLE thread (_id INTEGER PRIMARY KEY, recipient_id INTEGER);
             INSERT INTO thread VALUES (10, 1);
             INSERT INTO thread VALUES (11, 2);
             INSERT INTO thread VALUES (12, 3);
             CREATE TABLE message (_id INTEGER PRIMARY KEY, thread_id INTEGER, date_received INTEGER,
                type INTEGER, body TEXT, from_recipient_id INTEGER);
             INSERT INTO message VALUES (1, 10, 1700000000000, 1, 'hello from Ada', 1);
             INSERT INTO message VALUES (2, 10, 1700000060000, 2, 'hi Ada', 1);
             INSERT INTO message VALUES (3, 11, 1700000120000, 1, 'a message of the group', 3);
             INSERT INTO message VALUES (4, 12, 1700000180000, 1, 'Grace says hello', 3);
             INSERT INTO message VALUES (5, 12, 1700000240000, 1, NULL, 3);",
        )
        .expect("the schema is written");
        conn
    }

    #[test]
    fn the_schema_of_signal_is_discovered() {
        let conn = rusqlite::Connection::open_in_memory().expect("in memory");
        conn.execute_batch(
            "CREATE TABLE message (_id INTEGER PRIMARY KEY, thread_id INTEGER, date_received INTEGER, type INTEGER, body TEXT, from_recipient_id INTEGER);
             CREATE TABLE thread (_id INTEGER PRIMARY KEY, recipient_id INTEGER);
             CREATE TABLE recipient (_id INTEGER PRIMARY KEY, phone TEXT, system_display_name TEXT);",
        )
        .expect("the schema");
        let e = descubrir_esquema(&conn).expect("the schema is discovered");
        assert_eq!(e.tabla_mensajes, "message");
        assert_eq!(e.col_hilo, "thread_id");
        assert_eq!(e.col_fecha, "date_received");
        assert_eq!(e.col_texto, "body");
        assert_eq!(e.col_salida.as_deref(), Some("type"));
        assert_eq!(e.tabla_hilos.as_deref(), Some("thread"));
        assert_eq!(e.tabla_receptores.as_deref(), Some("recipient"));
    }

    #[test]
    fn a_database_without_messages_is_an_error() {
        let conn = rusqlite::Connection::open_in_memory().expect("in memory");
        conn.execute_batch("CREATE TABLE something (id INTEGER);")
            .expect("the table");
        assert!(descubrir_esquema(&conn).is_err());
    }

    #[test]
    fn the_conversations_are_read_with_their_roles_and_phones() {
        let dir = std::env::temp_dir().join(format!("md-signal-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("signal.db");
        let conn = sample_db(&path);
        let esquema = descubrir_esquema(&conn).expect("the schema");
        let lectura =
            leer_conversaciones(&conn, &esquema, "im.molly.app", &BTreeMap::new(), 200)
                .expect("the conversations are read");
        assert_eq!(lectura.conversaciones.len(), 3, "one conversation per thread");
        assert_eq!(lectura.leidos, 4, "the message without text is not read");
        assert_eq!(lectura.sin_texto, 1);
        let ada = lectura
            .conversaciones
            .iter()
            .find(|c| c["title"] == json!("Ada Lovelace"))
            .expect("the conversation of Ada");
        assert_eq!(ada["service"], json!("signal"));
        assert_eq!(ada["id"], json!("signal:im.molly.app:thread_10"));
        assert_eq!(ada["peer_phone"], json!("+34600000001"));
        let msgs = ada["messages"].as_array().expect("the messages");
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["role"], json!("them"));
        assert_eq!(msgs[0]["content"], json!("hello from Ada"));
        assert_eq!(msgs[1]["role"], json!("me"));
        assert_eq!(msgs[0]["ts"], json!(1700000000.0));
        // The group keeps its name and has no phone.
        let grupo = lectura
            .conversaciones
            .iter()
            .find(|c| c["title"] == json!("The Group"))
            .expect("the group");
        assert_eq!(grupo["peer_phone"], json!(""));
        assert_eq!(grupo["messages"][0]["sender"], json!("Grace Hopper"));
        // A recipient without a display name falls back to the given and the
        // family name.
        let grace = lectura
            .conversaciones
            .iter()
            .find(|c| c["id"] == json!("signal:im.molly.app:thread_12"))
            .expect("the conversation of Grace");
        assert_eq!(grace["title"], json!("Grace Hopper"));
        assert_eq!(grace["peer_phone"], json!("+34600000002"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_read_keeps_the_newest_messages_of_every_thread() {
        let dir = std::env::temp_dir().join(format!("md-signal-newest-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("signal.db");
        let conn = sample_db(&path);
        let esquema = descubrir_esquema(&conn).expect("the schema");
        let lectura = leer_conversaciones(&conn, &esquema, "im.molly.app", &BTreeMap::new(), 1)
            .expect("the conversations are read");
        let ada = lectura
            .conversaciones
            .iter()
            .find(|c| c["id"] == json!("signal:im.molly.app:thread_10"))
            .expect("the conversation of Ada");
        let msgs = ada["messages"].as_array().expect("the messages");
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0]["content"], json!("hi Ada"), "the newest one");
        // The cursor is the newest date: the next read only brings what is
        // newer.
        assert_eq!(lectura.cursores.get(&10), Some(&1700000060000));
        let mut cursores = BTreeMap::new();
        cursores.insert(10, 1700000060000);
        let segunda = leer_conversaciones(&conn, &esquema, "im.molly.app", &cursores, 200)
            .expect("the second read");
        assert!(
            !segunda
                .conversaciones
                .iter()
                .any(|c| c["id"] == json!("signal:im.molly.app:thread_10")),
            "nothing of this thread is newer than its cursor"
        );
        // The threads without a cursor are read from their newest messages.
        assert!(
            segunda
                .conversaciones
                .iter()
                .any(|c| c["id"] == json!("signal:im.molly.app:thread_12")),
            "a thread without a cursor is read"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_encrypted_database_is_detected_by_its_first_bytes() {
        let dir = std::env::temp_dir().join(format!("md-signal-enc-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("signal.db");
        std::fs::write(&path, [0x60u8, 0xbf, 0xce, 0xc6, 0x09, 0x0d, 0xc6, 0xbe, 0, 0, 0, 0, 0, 0, 0, 0])
            .expect("the file");
        assert!(cifrada(&path), "the header of SQLCipher is not SQLite");
        let plain = dir.join("plain.db");
        let _conn = rusqlite::Connection::open(&plain).expect("the database");
        assert!(!cifrada(&plain), "a plain database is not encrypted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_dates_of_milliseconds_become_seconds() {
        assert_eq!(segundos(1700000060000), 1700000060);
        assert_eq!(segundos(1700000060), 1700000060);
    }
}
