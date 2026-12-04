//! The media of the messages of WhatsApp: the file of a message, its
//! decryption and its copy into the vault.
//!
//! MEASURED (2026-12-04, the phone)
//! --------------------------------
//! The tables of this version of WhatsApp that point at the file of a
//! message are "message_media" (14,164 rows), "addon_message_media",
//! "message_quoted_media", "message_view_once_media",
//! "media_processed_video", "extended_media_data" and
//! "message_thumbnail".  The one that holds the media of the messages is
//! "message_media", and its columns that matter are:
//!
//!   message_row_id : the row of "message" the media belongs to
//!   chat_row_id    : the row of "chat" of the message
//!   file_path      : the file, RELATIVE to the media of the app
//!   file_size      : the size in bytes (0 when it is not here)
//!   mime_type      : the mime (NULL in 2,725 rows)
//!   media_name     : the name of the file
//!   media_key      : the 32-byte key of the media (a BLOB)
//!
//! The "file_path" is relative to
//! "/storage/emulated/0/Android/media/<package>/WhatsApp/" (for example
//! "Media/WhatsApp Voice Notes/202649/PTT-20261204-WA0000.opus").
//!
//! THE MEDIA IS IN CLEAR
//! ---------------------
//! MEASURED (2026-12-04, the phone): the files of the media directory of
//! this version of WhatsApp are NOT encrypted: a JPEG starts with
//! "ff d8 ff e1", an Opus with "OggS" and an MP4 with "ftyp".  The only
//! encrypted files of the tree are the temporaries ".enc.tmp" of the
//! directory ".Shared" (the uploads in flight).
//!
//! The decryptor is here anyway, because the media of an older version (or
//! of a phone with the encrypted storage turned on) IS encrypted with the
//! key file of the app, and because the extractor must not guess: it reads
//! the head of the file, and it only decrypts when the file has no magic.
//! The layout of the encrypted file is DISCOVERED (the key inside the "key"
//! file, the nonce and the length of the header), exactly as the layout of
//! the encrypted database is.

use crate::whatsapp_extract::{bloque_keystream, Layout, OrigenNonce};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The root of the media of a package.
pub fn raiz_media(paquete: &str) -> PathBuf {
    PathBuf::from(format!(
        "/storage/emulated/0/Android/media/{}/WhatsApp",
        paquete
    ))
}

/// The file of the key of a package (0600, inside the app).
pub fn ruta_clave(paquete: &str) -> PathBuf {
    PathBuf::from(format!("/data/data/{}/files/key", paquete))
}

/// The absolute path of the file of a media.
///
/// The "file_path" of the database is relative to the media of the app,
/// but eight rows of the database have an absolute one: both are honoured.
pub fn ruta_absoluta(paquete: &str, ruta: &str) -> PathBuf {
    let p = Path::new(ruta);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        raiz_media(paquete).join(p)
    }
}

/// DISCOVERS the layout of an ENCRYPTED media file.
///
/// It tries every window of the "key" file as the AES key, every nonce
/// (of the key file, of the header of the file or zeros) and every length
/// of header until the first decrypted block is the head of a known media.
/// The layout of the encrypted database is discovered the same way.
pub fn descubrir_layout_media(clave: &[u8], head: &[u8], extension: &str) -> Option<Layout> {
    if clave.len() < 32 || head.len() < 32 {
        return None;
    }
    // The media that is looked for: the extension of the file says which
    // one it is (a JPEG is not a PNG).
    let fuertes = crate::attachments_vault::magico_de_extension(extension);
    let magics: &[(usize, &[u8])] = if fuertes.is_empty() {
        &crate::attachments_vault::MAGICOS_FUERTES
    } else {
        fuertes
    };
    let ventana = head.len().min(512);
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
        let aes = crate::whatsapp_extract::Aes256::new(&k);
        for nonce in &nonces {
            let Some(n) = nonce_de(
                &Layout {
                    clave: ko,
                    nonce: *nonce,
                    cabecera: 0,
                    contador: 2,
                },
                clave,
                head,
            ) else {
                continue;
            };
            for contador in [2u32, 1u32] {
                let ks = bloque_keystream(&aes, &n, contador);
                for h in 0..=ventana - 16 {
                    // The FIRST byte of the magic rejects almost every
                    // offset: it is what makes the discovery fast.
                    let b0 = head[h] ^ ks[0];
                    if !crate::attachments_vault::TABLA_PRIMEROS[b0 as usize]
                        && head[h + 4] ^ ks[4] != b'f'
                    {
                        continue;
                    }
                    let mut claro = [0u8; 16];
                    for i in 0..16 {
                        claro[i] = head[h + i] ^ ks[i];
                    }
                    if crate::attachments_vault::cabeza_conocida_con(&claro, magics) {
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

/// The layouts of the encrypted media that were already discovered.
///
/// The key file and the header of an app do not change: the discovery is
/// done ONCE per app and it is reused for every file (it costs millions of
/// tries).
static LAYOUTS: OnceLock<Mutex<BTreeMap<String, Layout>>> = OnceLock::new();

fn layouts() -> &'static Mutex<BTreeMap<String, Layout>> {
    LAYOUTS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// The layout of the encrypted media of a package (the cached one, or the
/// discovery).
pub fn layout_de(paquete: &str, clave: &[u8], head: &[u8], extension: &str) -> Option<Layout> {
    if let Ok(map) = layouts().lock() {
        if let Some(l) = map.get(paquete) {
            return Some(*l);
        }
    }
    let l = descubrir_layout_media(clave, head, extension)?;
    if let Ok(mut map) = layouts().lock() {
        map.insert(paquete.to_string(), l);
    }
    Some(l)
}

/// The nonce of a layout (the same rule as the database).
fn nonce_de(layout: &Layout, clave: &[u8], head: &[u8]) -> Option<[u8; 12]> {
    let mut n = [0u8; 12];
    match layout.nonce {
        OrigenNonce::Clave(o) => {
            if o + 12 > clave.len() {
                return None;
            }
            n.copy_from_slice(&clave[o..o + 12]);
        }
        OrigenNonce::Fichero(o) => {
            if o + 12 > head.len() {
                return None;
            }
            n.copy_from_slice(&head[o..o + 12]);
        }
        OrigenNonce::Ceros => {}
    }
    Some(n)
}

/// The columns of the table of the media that this version uses.
#[derive(Clone, Debug, Default)]
pub struct EsquemaMedia {
    /// The table of the media.
    pub tabla: String,
    /// The column that points at the message.
    pub mensaje: String,
    /// The column that points at the chat.
    pub chat: String,
    /// The column of the file.
    pub ruta: String,
    /// The column of the mime.
    pub mime: String,
    /// The column of the name.
    pub nombre: String,
    /// The column of the size.
    pub tamano: String,
    /// The column of the length of the ORIGINAL media (before the encryption).
    pub longitud: String,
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

/// DISCOVERS the table of the media of this version of WhatsApp.
///
/// It is never assumed: the candidates are checked and the one that has a
/// column of a message AND a column of a file wins.
pub fn descubrir_esquema_media(conn: &rusqlite::Connection) -> Option<EsquemaMedia> {
    let mut tablas: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .ok()?;
        let filas = stmt.query_map([], |row| row.get::<_, String>(0)).ok()?;
        for f in filas.flatten() {
            tablas.push(f);
        }
    }
    let candidatas = [
        "message_media",
        "addon_message_media",
        "message_quoted_media",
        "extended_media_data",
        "media",
    ];
    let mut mejor: Option<(usize, EsquemaMedia)> = None;
    for t in candidatas {
        if !tablas.iter().any(|x| x == t) {
            continue;
        }
        let cols = columnas(conn, t);
        let Some(mensaje) = primera(&cols, &["message_row_id", "msg_row_id", "message_id"]) else {
            continue;
        };
        let Some(ruta) = primera(
            &cols,
            &["file_path", "local_path", "media_path", "path", "file_name"],
        ) else {
            continue;
        };
        let esquema = EsquemaMedia {
            tabla: t.to_string(),
            mensaje,
            chat: primera(&cols, &["chat_row_id", "chat_id"]).unwrap_or_default(),
            ruta,
            mime: primera(&cols, &["mime_type", "mime", "media_mime_type"]).unwrap_or_default(),
            nombre: primera(&cols, &["media_name", "file_name", "name"]).unwrap_or_default(),
            tamano: primera(&cols, &["file_size", "file_length", "size"]).unwrap_or_default(),
            longitud: primera(&cols, &["file_length", "length"]).unwrap_or_default(),
        };
        let puntos = cols.len();
        if mejor.as_ref().map(|(p, _)| puntos < *p).unwrap_or(true) {
            mejor = Some((puntos, esquema));
        }
    }
    mejor.map(|(_, e)| e)
}

/// One media of one message.
#[derive(Clone, Debug, Default)]
pub struct Media {
    /// The path of the file (relative to the media of the app).
    pub ruta: String,
    /// The mime of the file.
    pub mime: String,
    /// The name of the file.
    pub nombre: String,
    /// The size of the file.
    pub bytes: u64,
    /// The length of the original media (before the encryption), when the
    /// device knows it: it is what verifies a decryption.
    pub longitud: u64,
}

/// The media of a list of messages (by the row of the message).
///
/// The list of rows is asked in blocks of 400: SQLite has a limit of the
/// variables of a query and a chat can have thousands of messages.
pub fn media_de_mensajes(
    conn: &rusqlite::Connection,
    esquema: &EsquemaMedia,
    ids: &[i64],
) -> BTreeMap<i64, Vec<Media>> {
    let mut out: BTreeMap<i64, Vec<Media>> = BTreeMap::new();
    if ids.is_empty() {
        return out;
    }
    let sel_mime = if esquema.mime.is_empty() {
        "''".to_string()
    } else {
        esquema.mime.clone()
    };
    let sel_nombre = if esquema.nombre.is_empty() {
        "''".to_string()
    } else {
        esquema.nombre.clone()
    };
    let sel_tamano = if esquema.tamano.is_empty() {
        "0".to_string()
    } else {
        esquema.tamano.clone()
    };
    let sel_longitud = if esquema.longitud.is_empty() {
        "0".to_string()
    } else {
        esquema.longitud.clone()
    };
    for bloque in ids.chunks(400) {
        let marcas = vec!["?"; bloque.len()].join(",");
        let sql = format!(
            "SELECT {}, {}, {}, {}, {}, {} FROM {} WHERE {} IN ({})",
            esquema.mensaje,
            esquema.ruta,
            sel_mime,
            sel_nombre,
            sel_tamano,
            sel_longitud,
            esquema.tabla,
            esquema.mensaje,
            marcas
        );
        let Ok(mut stmt) = conn.prepare(&sql) else {
            continue;
        };
        let params: Vec<&dyn rusqlite::ToSql> =
            bloque.iter().map(|i| i as &dyn rusqlite::ToSql).collect();
        let Ok(filas) = stmt.query_map(params.as_slice(), |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<i64>>(4)?,
                row.get::<_, Option<i64>>(5)?,
            ))
        }) else {
            continue;
        };
        for f in filas.flatten() {
            let (id, ruta, mime, nombre, tamano, longitud) = f;
            if ruta.clone().unwrap_or_default().trim().is_empty() {
                continue;
            }
            let lista = out.entry(id).or_default();
            lista.push(Media {
                ruta: ruta.unwrap_or_default(),
                mime: mime.unwrap_or_default(),
                nombre: nombre.unwrap_or_default(),
                bytes: tamano.unwrap_or(0).max(0) as u64,
                longitud: longitud.unwrap_or(0).max(0) as u64,
            });
        }
    }
    out
}

/// Decrypts an ENCRYPTED media file into `destino` (streaming).
///
/// The layout says where the ciphertext starts (`cabecera`) and the first
/// counter of the keystream.  The bytes are decrypted AND VERIFIED: the head
/// of the result has to be the head of a known media, or the file is
/// discarded (a wrong key gives garbage, and garbage is never stored).
///
/// MEASURED (2026-12-04): the media of this phone is in clear, so this
/// path is the one of an older version (or of a phone with the encrypted
/// storage turned on).
pub fn descifrar_media(
    clave: &[u8],
    origen: &Path,
    destino: &Path,
    layout: &Layout,
    esperado: Option<u64>,
) -> Result<u64, String> {
    let mut entrada =
        std::fs::File::open(origen).map_err(|e| format!("{}: {}", origen.display(), e))?;
    let mut salida =
        std::fs::File::create(destino).map_err(|e| format!("{}: {}", destino.display(), e))?;
    // The head of the file: the nonce can be inside the header and the
    // header is NOT part of the ciphertext.
    let mut head = vec![0u8; layout.cabecera.max(512)];
    let leido = entrada
        .read(&mut head)
        .map_err(|e| format!("{}: {}", origen.display(), e))?;
    head.truncate(leido);
    if (head.len() as u64) < layout.cabecera as u64 {
        return Err(format!("{}: the header is not complete", origen.display()));
    }
    let k = crate::whatsapp_extract::clave_de(layout, clave)
        .ok_or("the layout does not fit the key file")?;
    let aes = crate::whatsapp_extract::Aes256::new(&k);
    let n = nonce_de(layout, clave, &head).ok_or("the layout does not fit the file")?;
    // The ciphertext starts at the header.
    entrada
        .seek(std::io::SeekFrom::Start(layout.cabecera as u64))
        .map_err(|e| format!("{}: {}", origen.display(), e))?;
    let mut contador = layout.contador;
    let mut total = 0u64;
    let mut resto: Vec<u8> = Vec::new();
    let mut bloque = vec![0u8; 1 << 20];
    let mut cabeza: Vec<u8> = Vec::new();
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
            let claro =
                crate::whatsapp_extract::ctr_descifrar(&aes, &n, &resto[..completos], contador);
            if cabeza.len() < 16 {
                let faltan = (16 - cabeza.len()).min(claro.len());
                cabeza.extend_from_slice(&claro[..faltan]);
            }
            salida
                .write_all(&claro)
                .map_err(|e| format!("{}: {}", destino.display(), e))?;
            total += claro.len() as u64;
            contador = contador.wrapping_add((completos / 16) as u32);
            resto.drain(..completos);
        }
    }
    if !resto.is_empty() {
        let claro = crate::whatsapp_extract::ctr_descifrar(&aes, &n, &resto, contador);
        if cabeza.len() < 16 {
            let faltan = (16 - cabeza.len()).min(claro.len());
            cabeza.extend_from_slice(&claro[..faltan]);
        }
        salida
            .write_all(&claro)
            .map_err(|e| format!("{}: {}", destino.display(), e))?;
        total += claro.len() as u64;
    }
    let _ = salida.flush();
    if !crate::attachments_vault::cabeza_conocida(&cabeza) {
        return Err(format!(
            "{}: the decrypted file is not a known media",
            origen.display()
        ));
    }
    // The size is verified too: the device knows the length of the original
    // media and a wrong key does not give the right one.
    if let Some(esperado) = esperado {
        if esperado > 0 && total.abs_diff(esperado) > 16 {
            return Err(format!(
                "{}: the decrypted file has {} bytes and the device says {}",
                origen.display(),
                total,
                esperado
            ));
        }
    }
    Ok(total)
}

/// Copies the media of a message into the vault and returns the attachment.
///
/// The file is copied as it is when it is IN CLEAR (the measured case of
/// this phone) and it is DECRYPTED with the key file when it is encrypted
/// (the layout is discovered, it is never assumed).
pub fn al_vault(
    paquete: &str,
    clave: Option<&[u8]>,
    media: &Media,
    service: &str,
    conversacion: &str,
    mensaje: &str,
) -> Result<Value, String> {
    let origen = ruta_absoluta(paquete, &media.ruta);
    if !origen.is_file() {
        return Err(format!(
            "{}: the file is not in the device",
            origen.display()
        ));
    }
    let nombre = if media.nombre.trim().is_empty() {
        origen
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    } else {
        media.nombre.clone()
    };
    let mime = if media.mime.trim().is_empty() {
        crate::attachments_vault::mime_de_extension(&nombre).to_string()
    } else {
        media.mime.clone()
    };
    let extension = nombre.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let mut head = [0u8; 512];
    let leido = std::fs::File::open(&origen)
        .and_then(|mut f| f.read(&mut head))
        .unwrap_or(0);
    let head = &head[..leido];
    if crate::attachments_vault::cabeza_conocida(head)
        || crate::attachments_vault::es_texto(&nombre)
    {
        // IN CLEAR: the copy is the file itself.  A text file has no magic,
        // so its extension is what tells it apart from an encrypted file.
        return crate::attachments_vault::ingesta_fichero(
            &origen,
            service,
            conversacion,
            mensaje,
            &nombre,
            &mime,
        );
    }
    // ENCRYPTED: the layout is discovered with the key file.
    let Some(clave) = clave else {
        return Err(format!(
            "{}: the media is encrypted and there is no key file",
            origen.display()
        ));
    };
    let Some(layout) = layout_de(paquete, clave, head, &extension) else {
        return Err(format!(
            "{}: the layout of the encrypted media was not found",
            origen.display()
        ));
    };
    let dir = crate::attachments_vault::vault_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
    let temporal = dir.join(format!(".dec-{}", crate::util_fs::nonce()));
    let resultado = descifrar_media(
        clave,
        &origen,
        &temporal,
        &layout,
        if media.longitud > 0 {
            Some(media.longitud)
        } else {
            None
        },
    );
    let bytes = match resultado {
        Ok(b) => b,
        Err(e) => {
            let _ = std::fs::remove_file(&temporal);
            return Err(e);
        }
    };
    let adjunto = crate::attachments_vault::ingesta_fichero(
        &temporal,
        service,
        conversacion,
        mensaje,
        &nombre,
        &mime,
    );
    let _ = std::fs::remove_file(&temporal);
    let mut v = adjunto?;
    v["bytes"] = Value::from(bytes);
    v["decrypted"] = Value::Bool(true);
    Ok(v)
}

/// The row of the message, from the identifier of the message in the store.
///
/// The identifier of a message of WhatsApp is "<conversation>:<row>" and
/// the row is the last part of it.
pub fn row_id_de_mensaje(id: &str) -> Option<i64> {
    let (_, row) = id.rsplit_once(':')?;
    row.parse::<i64>().ok()
}

/// The attachment of a media that stays in the device.
///
/// It is the shape of the attachment of a message, but the file is not in
/// the vault: it is the file of the app (the budget of the vault is spent
/// or the file could not be copied).  The route serves it the same way.
pub fn adjunto_de_dispositivo(paquete: &str, media: &Media) -> Value {
    let ruta = ruta_absoluta(paquete, &media.ruta);
    let nombre = if media.nombre.trim().is_empty() {
        ruta.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    } else {
        media.nombre.clone()
    };
    let mime = if media.mime.trim().is_empty() {
        crate::attachments_vault::mime_de_extension(&nombre).to_string()
    } else {
        media.mime.clone()
    };
    let bytes = std::fs::metadata(&ruta)
        .map(|m| m.len())
        .unwrap_or(media.bytes);
    json!({
        "path": ruta.display().to_string(),
        "name": nombre,
        "bytes": bytes,
        "mime": mime,
        "sha256": "",
        "vault": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::whatsapp_extract::{ctr_descifrar, Aes256};

    #[test]
    fn el_layout_del_criptado_se_descubre_y_el_fichero_se_descifra() {
        // A fake encrypted media: 40 bytes of header, the key at 126 of the
        // "key" file and the nonce at 110 (the layout of crypt14).
        let mut clave = vec![0u8; 158];
        for (i, b) in clave.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(7).wrapping_add(3);
        }
        let key: [u8; 32] = clave[126..158].try_into().unwrap();
        let nonce: [u8; 12] = clave[110..122].try_into().unwrap();
        let mut claro = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46];
        claro.extend_from_slice(&[0u8; 56]);
        let cifrado = ctr_descifrar(&Aes256::new(&key), &nonce, &claro, 2);
        let mut fichero = vec![0xAB; 40];
        fichero.extend_from_slice(&cifrado);
        let l =
            descubrir_layout_media(&clave, &fichero, "jpg").expect("the layout has to be found");
        assert_eq!(l.clave, 126);
        assert_eq!(l.cabecera, 40);
        assert_eq!(l.contador, 2);
        assert_eq!(l.nonce, OrigenNonce::Clave(110));
        let descifrado = ctr_descifrar(
            &Aes256::new(&key),
            &nonce,
            &fichero[l.cabecera..],
            l.contador,
        );
        assert!(crate::attachments_vault::cabeza_conocida(&descifrado));
        assert_eq!(&descifrado[..8], &claro[..8]);
    }

    #[test]
    fn el_criptado_se_descifra_a_un_fichero_y_se_verifica() {
        // The known vector: the key at 126 of the "key" file, the nonce at
        // 110, a header of 40 bytes and the counter 2.
        let mut clave = vec![0u8; 158];
        for (i, b) in clave.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(7).wrapping_add(3);
        }
        let key: [u8; 32] = clave[126..158].try_into().unwrap();
        let nonce: [u8; 12] = clave[110..122].try_into().unwrap();
        let mut claro = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46];
        claro.extend_from_slice(&(0..1000).map(|i| (i % 251) as u8).collect::<Vec<u8>>());
        let cifrado = ctr_descifrar(&Aes256::new(&key), &nonce, &claro, 2);
        let mut fichero = vec![0xAB; 40];
        fichero.extend_from_slice(&cifrado);

        let dir = std::env::temp_dir().join(format!("md-wa-dec-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let origen = dir.join("cifrado.enc");
        let destino = dir.join("claro.jpg");
        std::fs::write(&origen, &fichero).unwrap();
        let layout = descubrir_layout_media(&clave, &fichero, "jpg").expect("the layout");
        let bytes =
            descifrar_media(&clave, &origen, &destino, &layout, Some(claro.len() as u64)).unwrap();
        assert_eq!(bytes as usize, claro.len());
        let escrito = std::fs::read(&destino).unwrap();
        assert_eq!(escrito, claro, "the file is decrypted as it was");
        // A wrong key gives garbage: the file is NOT accepted.
        let mut clave_mala = clave.clone();
        clave_mala[126] ^= 0xFF;
        let destino_malo = dir.join("malo.jpg");
        assert!(
            descifrar_media(
                &clave_mala,
                &origen,
                &destino_malo,
                &layout,
                Some(claro.len() as u64)
            )
            .is_err(),
            "the garbage is never stored"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_fichero_en_claro_no_se_descifra() {
        // The head of a JPEG: it has a magic, so it is NOT encrypted.
        let head = [0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x6D];
        assert!(crate::attachments_vault::cabeza_conocida(&head));
        assert!(!crate::attachments_vault::cabeza_conocida(&[0xAB; 6]));
    }

    #[test]
    fn el_esquema_de_la_media_se_descubre() {
        let dir = std::env::temp_dir().join(format!("md-wa-media-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ruta = dir.join("msgstore.db");
        {
            let conn = rusqlite::Connection::open(&ruta).unwrap();
            conn.execute_batch(
                "CREATE TABLE message (_id INTEGER PRIMARY KEY, chat_row_id INTEGER, timestamp INTEGER, text_data TEXT);
                 CREATE TABLE message_media (message_row_id INTEGER, chat_row_id INTEGER, file_path TEXT, file_size INTEGER, mime_type TEXT, media_name TEXT);
                 INSERT INTO message VALUES (1, 7, 1700000000000, 'hola');
                 INSERT INTO message_media VALUES (1, 7, 'Media/WhatsApp Images/IMG-1.jpg', 1234, 'image/jpeg', 'IMG-1.jpg');",
            )
            .unwrap();
        }
        let conn = rusqlite::Connection::open_with_flags(
            &ruta,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let esquema = descubrir_esquema_media(&conn).expect("the schema has to be found");
        assert_eq!(esquema.tabla, "message_media");
        assert_eq!(esquema.mensaje, "message_row_id");
        assert_eq!(esquema.ruta, "file_path");
        assert_eq!(esquema.mime, "mime_type");
        let media = media_de_mensajes(&conn, &esquema, &[1]);
        let lista = media.get(&1).expect("the media of the message");
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].ruta, "Media/WhatsApp Images/IMG-1.jpg");
        assert_eq!(lista[0].mime, "image/jpeg");
        assert_eq!(lista[0].bytes, 1234);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
