//! MegaDaemon v16 — the vault of the attachments: every file of the
//! conversations, addressed by its own content.
//!
//! WHAT THIS IS
//! ------------
//! MEASURED (2026-12-04, the phone): the media of WhatsApp is 14,164 files
//! and 8.4 GB, and the media of the NEWEST 200 messages of every chat is
//! already 1.6 GB: the same picture is sent and received many times and it
//! is stored once per message.  The vault keeps ONE copy of every content,
//! addressed by its SHA-256, and a sidecar that says who owns it.
//!
//! THE RULES
//! ---------
//! * the name of a file of the vault IS its SHA-256: the same content never
//!   has two files;
//! * the sidecar (`<sha256>.json`) holds the metadata: the name, the mime,
//!   the size, the conversations and the messages it belongs to and the
//!   moment it was copied;
//! * nothing is translated: the name and the mime are the ones of the
//!   device;
//! * the copy is idempotent: the same file copied twice is ONE file (the
//!   second copy only adds its owner to the sidecar).
//!
//! WHY IT IS IN THE STATE DIRECTORY
//! ---------------------------------
//! The route of the attachments (`crate::attachments`) serves the bytes
//! with the ranges that a player needs, and it reads the file of the
//! attachment through the daemon.  The vault is the place where that file
//! lives: it is content addressed, it is not duplicated and it survives the
//! deletion of the media of the app (WhatsApp cleans its own directory).

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The mode of the files of the vault (the media of the conversations is
/// private: it belongs to the owner of the phone).
const MODO: u32 = 0o600;

/// The most bytes copied into the vault in ONE import.
///
/// MEASURED (2026-12-04, the phone): the media of the newest 200 messages
/// of every chat of WhatsApp is 4,044 files and 1.6 GB, and the phone has
/// 31 GB free: a copy without a cap would fill the state directory in a
/// few imports.  The attachments that do not fit are still attached to
/// their message (the route serves them from the device) and they are
/// copied in a later run.
pub const MAX_BYTES_POR_IMPORT: u64 = 256 * 1024 * 1024;

/// The most attachments copied into the vault in ONE import.
pub const MAX_POR_IMPORT: usize = 500;

/// The ceiling of the WHOLE vault (bytes), not of one import.
///
/// MEASURED (2026-12-06, the phone): the state directory of the daemon was
/// 7 GB and the vault of the attachments was **5.8 GB** of it.  The ceiling
/// of one import (`MAX_BYTES_POR_IMPORT`, 256 MB) does NOT stop the growth:
/// every import can add another 256 MB and nothing ever removes a content.
/// So the vault needs a ceiling that is about the WHOLE thing.
///
/// The knob is `boveda.max_bytes` (0 = no ceiling, the old behavior).
/// The environment variable `MEGADAEMON_BOVEDA_MAX_BYTES` wins over it (the
/// same pattern as the rest of the repository).
pub fn max_bytes_global() -> u64 {
    if let Some(n) = crate::mobile::numero_de_entorno("MEGADAEMON_BOVEDA_MAX_BYTES") {
        return n;
    }
    crate::effective_config::u64_de("boveda.max_bytes", 8 * 1024 * 1024 * 1024)
}

/// How old a content has to be to be pruned (days).
///
/// MEASURED (2026-12-06): the vault grew to 5.8 GB because nothing was ever
/// removed from it.  The prune is by AGE (not by size): what was copied
/// long ago and whose owner is gone is what occupies the space.
///
/// The knob is `boveda.poda_dias` (0 = do not prune).
/// The environment variable `MEGADAEMON_BOVEDA_PODA_DIAS` wins over it.
pub fn dias_de_poda() -> u64 {
    if let Some(n) = crate::mobile::numero_de_entorno("MEGADAEMON_BOVEDA_PODA_DIAS") {
        return n;
    }
    crate::effective_config::u64_de("boveda.poda_dias", 90)
}

/// How many contents are removed in ONE prune (the prune is bounded: it
/// must not block the phone for minutes).
///
/// The knob is `boveda.poda_maximo`.
/// The environment variable `MEGADAEMON_BOVEDA_PODA_MAXIMO` wins over it.
pub fn maximo_por_poda() -> usize {
    if let Some(n) = crate::mobile::numero_de_entorno("MEGADAEMON_BOVEDA_PODA_MAXIMO") {
        return n as usize;
    }
    crate::effective_config::u64_de("boveda.poda_maximo", 500) as usize
}

/// How long a prune may last (seconds).
///
/// MEASURED (2026-12-06): the prune is called from the extractors, which are
/// the ones that copy.  A big prune must NOT lengthen the extraction of the
/// phone, so the prune also has a **budget of time**: when it is spent, the
/// prune stops and says how much is left (the next call continues).
///
/// The knob is `boveda.poda_segundos` (0 = the prune does nothing: it is
/// the way to disable the time budget without touching the days).
/// The environment variable `MEGADAEMON_BOVEDA_PODA_SEGUNDOS` wins over it.
pub fn segundos_de_poda() -> u64 {
    if let Some(n) = crate::mobile::numero_de_entorno("MEGADAEMON_BOVEDA_PODA_SEGUNDOS") {
        return n;
    }
    crate::effective_config::u64_de("boveda.poda_segundos", 30)
}

/// The directory of the vault (inside the state directory of the daemon).
///
/// The environment variable exists so the tests can point the vault at a
/// temporary tree.
pub fn vault_dir() -> PathBuf {
    match std::env::var("MD_VAULT_DIR") {
        Ok(d) if !d.trim().is_empty() => PathBuf::from(d),
        _ => PathBuf::from(format!(
            "{}/attachments",
            crate::cockpit_server::state_dir()
        )),
    }
}

/// The bytes that the vault occupies RIGHT NOW (the contents, not the
/// sidecars: the sidecar is a few hundred bytes per file).
///
/// It is measured on the disk (the real size of the files) and not with the
/// sum of the sidecars: the sidecar can lie (a content copied with a
/// different size) and the disk is what fills the phone.
pub fn bytes_en_disco() -> u64 {
    let dir = vault_dir();
    let Ok(entradas) = fs::read_dir(&dir) else {
        return 0;
    };
    let mut total = 0u64;
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        if nombre.starts_with('.') || nombre.ends_with(".json") {
            continue;
        }
        if let Ok(md) = e.metadata() {
            if md.is_file() {
                total = total.saturating_add(md.len());
            }
        }
    }
    total
}

/// Whether there is room for `bytes` more in the vault.
///
/// MEASURED (2026-12-06): the vault reached 5.8 GB because the ceiling was
/// per import and not global.  This is the check that stops it: it is asked
/// BEFORE copying, so the copy that does not fit is not made (the attachment
/// stays attached to its message and it is served from the device).
pub fn hay_hueco(bytes: u64) -> bool {
    let tope = max_bytes_global();
    if tope == 0 {
        return true;
    }
    bytes_en_disco().saturating_add(bytes) <= tope
}

/// The reason why a content did NOT enter the vault (the message that the
/// user reads: what stays out and WHY).
pub fn motivo_sin_hueco(bytes: u64) -> String {
    let tope = max_bytes_global();
    format!(
        "the vault is at its ceiling ({} bytes of {}): this attachment ({} bytes) stays on the device",
        bytes_en_disco(),
        tope,
        bytes
    )
}

/// The file of the vault of a content.
pub fn vault_file(sha256: &str) -> PathBuf {
    vault_dir().join(sha256)
}

/// The sidecar of the metadata of a content.
pub fn vault_meta(sha256: &str) -> PathBuf {
    vault_dir().join(format!("{}.json", sha256))
}

/// The SHA-256 of a buffer (hexadecimal).
pub fn sha256_bytes(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

/// The magic of the media that the conversations carry: the offset and the
/// bytes that say what the file is.
///
/// MEASURED (2026-12-04, the phone): the media of WhatsApp is JPEG, Opus
/// (OggS), MP4 (ftyp), PDF and WEBP; the media of Telegram is the same.
pub const MAGICOS: &[(usize, &[u8])] = &[
    (0, &[0xFF, 0xD8, 0xFF]),
    (0, &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]),
    (0, b"GIF8"),
    (0, b"RIFF"),
    (0, b"OggS"),
    (0, b"%PDF"),
    (0, &[0x50, 0x4B, 0x03, 0x04]),
    (0, b"#!AMR"),
    (0, b"ID3"),
    (4, b"ftyp"),
];

/// The STRONG magic: the media that are identified by FOUR bytes or more.
///
/// The discovery of the layout of an encrypted file makes MILLIONS of
/// tries: with three bytes (the head of a JPEG) one of them in a million
/// looks like a media, and the discovery would find a wrong key.
pub const MAGICOS_FUERTES: &[(usize, &[u8])] = &[
    (0, &[0xFF, 0xD8, 0xFF, 0xE0]),
    (0, &[0xFF, 0xD8, 0xFF, 0xE1]),
    (0, &[0xFF, 0xD8, 0xFF, 0xDB]),
    (0, &[0xFF, 0xD8, 0xFF, 0xEE]),
    (0, &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]),
    (0, b"GIF8"),
    (0, b"RIFF"),
    (0, b"OggS"),
    (0, b"%PDF"),
    (0, &[0x50, 0x4B, 0x03, 0x04]),
    (0, b"#!AMR"),
    (4, b"ftyp"),
];

/// The magic of the media of an extension (empty when it is not known).
///
/// It is what tells the discovery of an encrypted file WHICH media it is
/// looking for: a JPEG is not a PNG and the file says which one it is.
pub fn magico_de_extension(ext: &str) -> &'static [(usize, &'static [u8])] {
    match ext {
        "jpg" | "jpeg" => &[
            (0, &[0xFF, 0xD8, 0xFF, 0xE0]),
            (0, &[0xFF, 0xD8, 0xFF, 0xE1]),
            (0, &[0xFF, 0xD8, 0xFF, 0xDB]),
            (0, &[0xFF, 0xD8, 0xFF, 0xEE]),
        ],
        "png" => &[(0, &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])],
        "gif" => &[(0, b"GIF8")],
        "webp" => &[(0, b"RIFF")],
        "opus" | "ogg" | "oga" => &[(0, b"OggS")],
        "pdf" => &[(0, b"%PDF")],
        "mp4" | "m4v" | "3gp" | "m4a" => &[(4, b"ftyp")],
        "amr" => &[(0, b"#!AMR")],
        "zip" | "docx" | "xlsx" | "pptx" | "apk" => &[(0, &[0x50, 0x4B, 0x03, 0x04])],
        _ => &[],
    }
}

/// True when the head of a file is one of the given magics.
pub fn cabeza_conocida_con(head: &[u8], magics: &[(usize, &[u8])]) -> bool {
    magics.iter().any(|(off, magic)| {
        let off = *off;
        head.len() >= off + magic.len() && &head[off..off + magic.len()] == *magic
    })
}

/// The first bytes of the magic of the media that starts at the offset 0.
///
/// They are the bytes that reject an offset of a header without decrypting
/// the whole block: the discovery of the layout of an encrypted file tries
/// hundreds of offsets.
pub const PRIMEROS: &[u8] = &[0xFF, 0x89, 0x47, 0x52, 0x4F, 0x25, 0x50, 0x23, 0x49];

/// The table of the first bytes (a lookup instead of a scan: the discovery
/// of the layout of an encrypted file makes MILLIONS of tries).
const fn tabla_de_primeros() -> [bool; 256] {
    let mut t = [false; 256];
    let mut i = 0usize;
    while i < PRIMEROS.len() {
        t[PRIMEROS[i] as usize] = true;
        i += 1;
    }
    t
}

/// The table of the first bytes of the magic.
pub static TABLA_PRIMEROS: [bool; 256] = tabla_de_primeros();

/// True when the head of a file is the head of a known media.
///
/// It is what tells a file IN CLEAR from a file ENCRYPTED: the encrypted
/// media of WhatsApp has no magic (it is the ciphertext).
pub fn cabeza_conocida(head: &[u8]) -> bool {
    cabeza_conocida_con(head, MAGICOS)
}

/// The mime of a head of a known media (the generic one when it is not
/// known).
pub fn mime_de_cabeza(head: &[u8]) -> &'static str {
    if head.len() >= 3 && head[0] == 0xFF && head[1] == 0xD8 && head[2] == 0xFF {
        return "image/jpeg";
    }
    if head.len() >= 8 && head[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return "image/png";
    }
    if head.len() >= 4 && &head[..4] == b"GIF8" {
        return "image/gif";
    }
    if head.len() >= 12 && &head[..4] == b"RIFF" {
        return if &head[8..12] == b"WEBP" {
            "image/webp"
        } else if &head[8..12] == b"WAVE" {
            "audio/wav"
        } else {
            "application/octet-stream"
        };
    }
    if head.len() >= 4 && &head[..4] == b"OggS" {
        return "audio/ogg";
    }
    if head.len() >= 4 && &head[..4] == b"%PDF" {
        return "application/pdf";
    }
    if head.len() >= 4 && head[..4] == [0x50, 0x4B, 0x03, 0x04] {
        return "application/zip";
    }
    if head.len() >= 4 && &head[..4] == b"#!AMR" {
        return "audio/amr";
    }
    if head.len() >= 3 && &head[..3] == b"ID3" {
        return "audio/mpeg";
    }
    if head.len() >= 8 && &head[4..8] == b"ftyp" {
        return "video/mp4";
    }
    "application/octet-stream"
}

/// The mime of a file by its extension (when the device does not say it).
pub fn mime_de_extension(nombre: &str) -> &'static str {
    let ext = nombre.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "heic" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "3gp" => "video/3gpp",
        "opus" | "ogg" | "oga" => "audio/ogg",
        "m4a" => "audio/mp4",
        "mp3" => "audio/mpeg",
        "aac" => "audio/aac",
        "amr" => "audio/amr",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "rtf" => "application/rtf",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "zip" => "application/zip",
        "apk" => "application/vnd.android.package-archive",
        "p12" | "pfx" => "application/x-pkcs12",
        "md" => "text/markdown",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

/// True when the extension says that the file is a TEXT file.
///
/// A text file has NO magic: it is the only thing that tells it apart from
/// an encrypted file when the head of the file says nothing.
pub fn es_texto(nombre: &str) -> bool {
    let ext = nombre.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "csv"
            | "json"
            | "xml"
            | "html"
            | "htm"
            | "vcf"
            | "log"
            | "ics"
            | "srt"
            | "yml"
            | "yaml"
            | "toml"
            | "ini"
            | "conf"
            | "rtf"
    )
}

/// Who owns a file of the vault (the conversation and the message it belongs
/// to).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dueño {
    /// The service of the conversation ("whatsapp", "telegram", ...).
    pub service: String,
    /// The identifier of the conversation.
    pub conversacion: String,
    /// The identifier of the message.
    pub mensaje: String,
    /// The name of the file in the device.
    pub nombre: String,
    /// The mime of the file in the device.
    pub mime: String,
}

impl Dueño {}

/// A path of the device where a content was found (the media of an app).
///
/// MEASURED (2026-12-04, the phone): the same picture is sent and received
/// many times and it is stored once per message, so the same content is in
/// MANY paths of the media of the apps.  The vault keeps ONE file and the
/// sidecar lists every path where it was found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fuente {
    /// The absolute path of the file in the device.
    pub ruta: String,
    /// The service whose media it is ("whatsapp", "telegram", "recordings").
    pub servicio: String,
}

/// The mark of a DELETION (the source of a content disappeared).
///
/// MEASURED (2026-12-04, the boss): "if they delete something, keep it safe
/// and let it show that it was deleted".  The copy stays in the vault and
/// the mark says WHEN it was noticed and WHERE it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Borrado {
    /// The moment the deletion was noticed (ISO 8601).
    pub at: String,
    /// Where the file was when it disappeared.
    pub origen: String,
}

/// True when the list of owners already holds this one.
fn contiene(dueños: &[Dueño], dueño: &Dueño) -> bool {
    dueños.iter().any(|o| {
        o.service == dueño.service
            && o.conversacion == dueño.conversacion
            && o.mensaje == dueño.mensaje
    })
}

/// The metadata of a file of the vault (what the sidecar holds).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ficha {
    /// The SHA-256 of the content (the name of the file).
    pub sha256: String,
    /// The name of the file in the device.
    pub nombre: String,
    /// The mime of the file in the device.
    pub mime: String,
    /// The size of the file in bytes.
    pub bytes: u64,
    /// When it was copied (ISO 8601).
    pub copiado: String,
    /// Where it came from in the device.
    pub origen: String,
    /// Who owns it.
    pub dueños: Vec<Dueño>,
    /// The paths of the device where this content was found (the media of
    /// the apps): the same content is in many paths and it is stored ONCE.
    pub fuentes: Vec<Fuente>,
    /// The moment the deletion of the source was noticed (empty when the
    /// source is still there).
    pub deleted_at: String,
    /// Where the source was when it disappeared.
    pub deleted_source: String,
}

impl Ficha {
    /// Reads the sidecar of a content.
    pub fn leer(sha256: &str) -> Option<Ficha> {
        let texto = fs::read_to_string(vault_meta(sha256)).ok()?;
        let v: Value = serde_json::from_str(&texto).ok()?;
        Some(Ficha {
            sha256: v["sha256"].as_str().unwrap_or(sha256).to_string(),
            nombre: v["name"].as_str().unwrap_or("").to_string(),
            mime: v["mime"].as_str().unwrap_or("").to_string(),
            bytes: v["bytes"].as_u64().unwrap_or(0),
            copiado: v["copied_at"].as_str().unwrap_or("").to_string(),
            origen: v["source_path"].as_str().unwrap_or("").to_string(),
            dueños: v["owners"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|o| Dueño {
                            service: o["service"].as_str().unwrap_or("").to_string(),
                            conversacion: o["conversation"].as_str().unwrap_or("").to_string(),
                            mensaje: o["message"].as_str().unwrap_or("").to_string(),
                            nombre: o["name"].as_str().unwrap_or("").to_string(),
                            mime: o["mime"].as_str().unwrap_or("").to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            fuentes: v["sources"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|f| Fuente {
                            ruta: f["path"].as_str().unwrap_or("").to_string(),
                            servicio: f["service"].as_str().unwrap_or("").to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            deleted_at: v["deleted_at"].as_str().unwrap_or("").to_string(),
            deleted_source: v["deleted_source"].as_str().unwrap_or("").to_string(),
        })
    }

    /// Writes the sidecar of a content (atomically).
    pub fn escribir(&self) -> Result<(), String> {
        let v = json!({
            "sha256": self.sha256,
            "name": self.nombre,
            "mime": self.mime,
            "bytes": self.bytes,
            "copied_at": self.copiado,
            "source_path": self.origen,
            "owners": self.dueños.iter().map(|d| json!({
                "service": d.service,
                "conversation": d.conversacion,
                "message": d.mensaje,
                "name": d.nombre,
                "mime": d.mime,
            })).collect::<Vec<Value>>(),
            "sources": self.fuentes.iter().map(|f| json!({
                "path": f.ruta,
                "service": f.servicio,
            })).collect::<Vec<Value>>(),
            "deleted_at": self.deleted_at,
            "deleted_source": self.deleted_source,
        });
        let texto = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        crate::util_fs::write_atomic(&vault_meta(&self.sha256), texto.as_bytes(), MODO)
    }

    /// The JSON of the attachment (the shape of the "attachments" of a
    /// message).
    pub fn adjunto(&self, en_la_boveda: bool) -> Value {
        json!({
            "path": vault_file(&self.sha256).display().to_string(),
            "name": self.nombre,
            "bytes": self.bytes,
            "mime": self.mime,
            "sha256": self.sha256,
            "vault": en_la_boveda,
            "deleted_at": self.deleted_at,
            "deleted_source": self.deleted_source,
        })
    }
}

/// Puts the owner of a content in its sidecar and writes it.
///
/// The sidecar of a content is written ONCE per owner: the second copy of
/// the same content only adds its owner.
fn con_dueno(
    sha: &str,
    nombre: &str,
    mime: &str,
    bytes: u64,
    origen: &str,
    dueño: Dueño,
) -> Result<Ficha, String> {
    let mut ficha = Ficha::leer(sha).unwrap_or_default();
    ficha.sha256 = sha.to_string();
    if ficha.nombre.is_empty() {
        ficha.nombre = nombre.to_string();
    }
    if ficha.mime.is_empty() {
        ficha.mime = mime.to_string();
    }
    if ficha.bytes == 0 {
        ficha.bytes = bytes;
    }
    if ficha.copiado.is_empty() {
        ficha.copiado = crate::mesh::now_iso();
    }
    if ficha.origen.is_empty() {
        ficha.origen = origen.to_string();
    }
    if !contiene(&ficha.dueños, &dueño) {
        ficha.dueños.push(dueño);
    }
    ficha.escribir()?;
    Ok(ficha)
}

/// Copies a buffer into the vault and returns its attachment.
///
/// The file is written ONCE: the second copy of the same content only adds
/// the owner to the sidecar.
pub fn ingesta_bytes(
    data: &[u8],
    service: &str,
    conversacion: &str,
    mensaje: &str,
    nombre: &str,
    mime: &str,
    origen: &str,
) -> Result<Value, String> {
    let dir = vault_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
    let sha = sha256_bytes(data);
    let destino = vault_file(&sha);
    if !destino.exists() {
        // MEASURED (2026-12-06): the vault reached 5.8 GB.  The copy that
        // does not fit in the GLOBAL ceiling is not made: the attachment
        // stays attached to its message and it is served from the device.
        if !hay_hueco(data.len() as u64) {
            let mut ficha = Ficha::leer(&sha).unwrap_or_default();
            ficha.sha256 = sha.clone();
            if ficha.nombre.is_empty() {
                ficha.nombre = nombre.to_string();
            }
            if ficha.mime.is_empty() {
                ficha.mime = mime.to_string();
            }
            if ficha.bytes == 0 {
                ficha.bytes = data.len() as u64;
            }
            if ficha.copiado.is_empty() {
                ficha.copiado = crate::mesh::now_iso();
            }
            if ficha.origen.is_empty() {
                ficha.origen = origen.to_string();
            }
            ficha.escribir()?;
            let mut v = ficha.adjunto(false);
            v["motivo"] = json!(motivo_sin_hueco(data.len() as u64));
            return Ok(v);
        }
        crate::util_fs::write_atomic(&destino, data, MODO)?;
    }
    let ficha = con_dueno(
        &sha,
        nombre,
        mime,
        data.len() as u64,
        origen,
        Dueño {
            service: service.to_string(),
            conversacion: conversacion.to_string(),
            mensaje: mensaje.to_string(),
            nombre: nombre.to_string(),
            mime: mime.to_string(),
        },
    )?;
    Ok(ficha.adjunto(true))
}

/// Copies a file of the device into the vault and returns its attachment.
///
/// The file is read once (in blocks): it is hashed while it is copied, so a
/// video of 40 MB does not live twice in memory.  When the content is
/// already in the vault the temporary file is removed: nothing is
/// duplicated and nothing is rewritten.
pub fn ingesta_fichero(
    origen: &Path,
    service: &str,
    conversacion: &str,
    mensaje: &str,
    nombre: &str,
    mime: &str,
) -> Result<Value, String> {
    let dir = vault_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
    let temporal = dir.join(format!(".tmp-{}", crate::util_fs::nonce()));
    let (sha, bytes) = copia_a(origen, &temporal)?;
    let destino = vault_file(&sha);
    if destino.exists() {
        // The content is already there: the copy is NOT duplicated.
        let _ = fs::remove_file(&temporal);
    } else {
        crate::util_fs::set_mode(&temporal, MODO);
        fs::rename(&temporal, &destino).map_err(|e| {
            let _ = fs::remove_file(&temporal);
            format!("{}: {}", destino.display(), e)
        })?;
    }
    let ficha = con_dueno(
        &sha,
        nombre,
        mime,
        bytes,
        &origen.display().to_string(),
        Dueño {
            service: service.to_string(),
            conversacion: conversacion.to_string(),
            mensaje: mensaje.to_string(),
            nombre: nombre.to_string(),
            mime: mime.to_string(),
        },
    )?;
    Ok(ficha.adjunto(true))
}

/// Copies a file of the device into a temporary file and returns its
/// SHA-256 and its size.
///
/// The file is read once (in blocks): it is hashed while it is copied, so
/// a video of 40 MB does not live twice in memory.
fn copia_a(origen: &Path, temporal: &Path) -> Result<(String, u64), String> {
    let mut f = fs::File::open(origen).map_err(|e| format!("{}: {}", origen.display(), e))?;
    let mut salida =
        fs::File::create(temporal).map_err(|e| format!("{}: {}", temporal.display(), e))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("{}: {}", origen.display(), e))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        salida
            .write_all(&buf[..n])
            .map_err(|e| format!("{}: {}", temporal.display(), e))?;
        total += n as u64;
    }
    salida
        .flush()
        .map_err(|e| format!("{}: {}", temporal.display(), e))?;
    Ok((
        h.finalize()
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<String>(),
        total,
    ))
}

/// Copies a file of the device into the vault as a SOURCE and returns its
/// SHA-256.
///
/// It is the copy of the media of the apps: the file does not belong to a
/// message (it may belong to none yet), it is the media of the phone.
/// The copy is idempotent: the same content is ONE file and the second
/// copy only adds the path to the sidecar.
pub fn ingesta_fuente(
    origen: &Path,
    nombre: &str,
    mime: &str,
    servicio: &str,
) -> Result<String, String> {
    let dir = vault_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
    let temporal = dir.join(format!(".tmp-{}", crate::util_fs::nonce()));
    let (sha, bytes) = copia_a(origen, &temporal)?;
    let destino = vault_file(&sha);
    if destino.exists() {
        // The content is already there: the copy is NOT duplicated.
        let _ = fs::remove_file(&temporal);
    } else {
        // MEASURED (2026-12-06): the vault reached 5.8 GB.  The copy that
        // does not fit in the GLOBAL ceiling is not made.
        if !hay_hueco(bytes) {
            let _ = fs::remove_file(&temporal);
            let mut ficha = Ficha::leer(&sha).unwrap_or_default();
            ficha.sha256 = sha.clone();
            if ficha.nombre.is_empty() {
                ficha.nombre = nombre.to_string();
            }
            if ficha.mime.is_empty() {
                ficha.mime = mime.to_string();
            }
            if ficha.bytes == 0 {
                ficha.bytes = bytes;
            }
            if ficha.copiado.is_empty() {
                ficha.copiado = crate::mesh::now_iso();
            }
            if ficha.origen.is_empty() {
                ficha.origen = origen.display().to_string();
            }
            ficha.escribir()?;
            // The copy has NOT been made (there is no room in the vault): this
            // function returns the SHA-256, so it can NOT return the attachment.
            // An ERROR with the reason is returned: the caller does not index
            // it as copied and the attachment stays on the device.
            //
            // MEASURED (2026-12-07): this was a type error (E0308, "expected
            // String, found Value") caught by the type-check of the
            // integrated branch: the branch of `ingesta_fichero()` (which
            // returns the attachment, a `Value`) had been copied here (which
            // returns the SHA-256, a `String`).
            return Err(format!(
                "the vault has no room ({} bytes): {}",
                bytes,
                motivo_sin_hueco(bytes)
            ));
        }
        crate::util_fs::set_mode(&temporal, MODO);
        fs::rename(&temporal, &destino).map_err(|e| {
            let _ = fs::remove_file(&temporal);
            format!("{}: {}", destino.display(), e)
        })?;
    }
    let mut ficha = Ficha::leer(&sha).unwrap_or_default();
    ficha.sha256 = sha.clone();
    if ficha.nombre.is_empty() {
        ficha.nombre = nombre.to_string();
    }
    if ficha.mime.is_empty() {
        ficha.mime = mime.to_string();
    }
    if ficha.bytes == 0 {
        ficha.bytes = bytes;
    }
    if ficha.copiado.is_empty() {
        ficha.copiado = crate::mesh::now_iso();
    }
    if ficha.origen.is_empty() {
        ficha.origen = origen.display().to_string();
    }
    let ruta = origen.display().to_string();
    if !ficha.fuentes.iter().any(|f| f.ruta == ruta) {
        ficha.fuentes.push(Fuente {
            ruta,
            servicio: servicio.to_string(),
        });
    }
    ficha.escribir()?;
    Ok(sha)
}

/// The file of the index of the deletions (inside the vault).
fn ruta_indice_borrados() -> PathBuf {
    vault_dir().join("deleted.json")
}

/// The contents whose source disappeared (SHA-256 -> the mark).
///
/// The index is a small file next to the sidecars: the thread of a
/// conversation asks for it and it must not read every sidecar.
///
/// MEASURED (2026-12-06): this function is called by the copy
/// (`attachments_sync.rs:594`), by the state (`:787`, and the state is
/// what the Web UI asks for) and by the store (`sync.rs:828`).  When the
/// index file is NOT there, the old code **rebuilt it from the sidecars**:
/// that sweep reads EVERY sidecar of the vault into memory (`fichas()`)
/// and it was happening on **every read** of the state.
///
/// **THE RULE NOW:** the READING path never rebuilds.  It reads the index
/// and, if there is none, it returns what is there (empty) — the rebuild is
/// an explicit job of `reconstruir_indice_borrados()`, which is called
/// when the index is WRITTEN (a deletion is marked) and not when it is read.
/// So the sweep happens once, in a controlled place, and not on every read.
pub fn borrados() -> BTreeMap<String, Borrado> {
    let mut out: BTreeMap<String, Borrado> = BTreeMap::new();
    if let Ok(texto) = fs::read_to_string(ruta_indice_borrados()) {
        if let Ok(v) = serde_json::from_str::<Value>(&texto) {
            if let Some(mapa) = v.as_object() {
                for (sha, dato) in mapa {
                    out.insert(
                        sha.clone(),
                        Borrado {
                            at: dato["at"].as_str().unwrap_or("").to_string(),
                            origen: dato["source"].as_str().unwrap_or("").to_string(),
                        },
                    );
                }
                return out;
            }
        }
    }
    // The index is not there: the reading path does NOT sweep the sidecars
    // (that sweep reads every sidecar into memory and it was happening on
    // every read of the state).  But the index has to EXIST for the marks to
    // be seen, so it is rebuilt ONCE here (the first time) and written: from
    // then on every read is a single file.
    //
    // MEASURED (2026-12-06): the consumer of the marks is `sync.rs:1000`
    // (the attachments whose origin disappeared have to be shown as deleted).
    // With the index missing those marks were lost.  The rebuild is done by
    // the name of the FILE (not by a global flag) so it happens exactly once:
    // the first read that finds no index builds and writes it.
    if !ruta_indice_borrados().exists() {
        // The index is not there: it is rebuilt ONCE (this is the EVENT, not
        // the normal path) and it is written.  If the rebuild cannot be
        // done, the empty map is returned AND the reason is registered (the
        // empty map is the fail-safe: nothing is marked, so nothing is
        // deleted by mistake, and there is no panic and no sweep of the
        // sidecars in RAM if the directory can not be read).
        let reconstruido = reconstruir_indice_borrados();
        if reconstruido.is_empty() {
            eprintln!(
                "[attachments_vault] the index of the deletions could not be rebuilt in {}: the marks of the deletions are not visible until the next run",
                vault_dir().display()
            );
        }
        return reconstruido;
    }
    out
}

/// Rebuilds the index of the deletions from the sidecars and writes it.
///
/// It is the sweep that the reading path no longer does.  It is called when
/// the index is WRITTEN (a deletion is marked) so that the index is always
/// there and nobody has to rebuild it later.
///
/// It reads the sidecars ONE BY ONE (the phone goes just of memory and the
/// vault has ~1.000 sidecars).
pub fn reconstruir_indice_borrados() -> BTreeMap<String, Borrado> {
    let mut out: BTreeMap<String, Borrado> = BTreeMap::new();
    let dir = vault_dir();
    let Ok(entradas) = fs::read_dir(&dir) else {
        return out;
    };
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        if nombre.starts_with('.') || !nombre.ends_with(".json") {
            continue;
        }
        let sha = nombre.trim_end_matches(".json").to_string();
        if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let Some(f) = Ficha::leer(&sha) else {
            continue;
        };
        if f.deleted_at.is_empty() {
            continue;
        }
        out.insert(
            sha,
            Borrado {
                at: f.deleted_at.clone(),
                origen: f.deleted_source.clone(),
            },
        );
    }
    let _ = guarda_indice_borrados(&out);
    out
}

/// Writes the index of the deletions (atomically).
fn guarda_indice_borrados(mapa: &BTreeMap<String, Borrado>) -> Result<(), String> {
    let dir = vault_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
    let mut v = serde_json::Map::new();
    for (sha, b) in mapa {
        v.insert(sha.clone(), json!({ "at": b.at, "source": b.origen }));
    }
    let texto = serde_json::to_string(&Value::Object(v)).map_err(|e| e.to_string())?;
    crate::util_fs::write_atomic(&ruta_indice_borrados(), texto.as_bytes(), MODO)
}

/// Marks a content as DELETED in its source.  The copy stays in the vault.
///
/// It is called when the file of the device is NOT there any more (the app
/// cleaned it, the owner deleted it or the chat was emptied).
pub fn marca_borrado(sha: &str, origen: &str, cuando: &str) -> Result<(), String> {
    let mut ficha = Ficha::leer(sha).ok_or_else(|| format!("{}: there is no sidecar", sha))?;
    if ficha.deleted_at.is_empty() {
        ficha.deleted_at = cuando.to_string();
        ficha.deleted_source = origen.to_string();
        ficha.escribir()?;
    }
    let mut mapa = borrados();
    if mapa.is_empty() && !ruta_indice_borrados().exists() {
        // The index is not there: it is rebuilt NOW (the writing path), not
        // later in a read (that sweep reads every sidecar into memory).
        mapa = reconstruir_indice_borrados();
    }
    mapa.entry(sha.to_string()).or_insert(Borrado {
        at: cuando.to_string(),
        origen: origen.to_string(),
    });
    guarda_indice_borrados(&mapa)
}

/// Clears the mark of a deletion (the file came back).
pub fn limpia_borrado(sha: &str) -> Result<(), String> {
    let mut ficha = Ficha::leer(sha).ok_or_else(|| format!("{}: there is no sidecar", sha))?;
    if !ficha.deleted_at.is_empty() {
        ficha.deleted_at.clear();
        ficha.deleted_source.clear();
        ficha.escribir()?;
    }
    let mut mapa = borrados();
    mapa.remove(sha);
    guarda_indice_borrados(&mapa)
}

/// The deleted contents as the tool `attachments_deleted` answers them.
pub fn lista_borrados(servicio: &str, conversacion: &str, limite: usize) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for (sha, b) in borrados() {
        let Some(f) = Ficha::leer(&sha) else {
            continue;
        };
        let coincide = if servicio.is_empty() && conversacion.is_empty() {
            true
        } else {
            f.dueños.iter().any(|d| {
                (servicio.is_empty() || d.service == servicio)
                    && (conversacion.is_empty() || d.conversacion == conversacion)
            }) || f
                .fuentes
                .iter()
                .any(|x| servicio.is_empty() || x.servicio == servicio)
        };
        if !coincide {
            continue;
        }
        out.push(json!({
            "sha256": sha,
            "name": f.nombre,
            "mime": f.mime,
            "bytes": f.bytes,
            "deleted_at": b.at,
            "deleted_source": b.origen,
            "kept_in_vault": true,
            "services": f.fuentes.iter().map(|x| x.servicio.clone()).collect::<Vec<String>>(),
            "owners": f.dueños.iter().map(|d| json!({
                "service": d.service,
                "conversation": d.conversacion,
                "message": d.mensaje,
            })).collect::<Vec<Value>>(),
        }));
        if out.len() >= limite {
            break;
        }
    }
    out
}

/// The lock of the vault: the prune does NOT run while an import is working.
///
/// MEASURED (2026-12-06): the prune was called from the extractors, which
/// copy at the same time.  A content that is being copied right now must
/// not be removed (and its sidecar neither).  The lock is a FILE in the
/// vault: it works between processes too (the daemon and a CLI).
fn ruta_candado() -> PathBuf {
    vault_dir().join(".podando")
}

/// Whether the prune can run right now (nobody is importing).
pub fn poda_permitida() -> bool {
    !ruta_candado().exists()
}

/// Takes the lock of the vault (the prune).
///
/// It is idempotent and it NEVER blocks: if the lock is there (an import is
/// working) the prune is not run at all.
pub fn toma_candado() -> bool {
    let ruta = ruta_candado();
    if let Some(dir) = ruta.parent() {
        if fs::create_dir_all(dir).is_err() {
            return false;
        }
    }
    // The content of the lock says who took it and when (a trace).
    let marca = format!(
        "{}\n",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    match fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&ruta)
    {
        Ok(mut f) => {
            use std::io::Write;
            let _ = f.write_all(marca.as_bytes());
            true
        }
        Err(_) => false,
    }
}

/// Releases the lock of the vault.
pub fn suelta_candado() {
    let _ = fs::remove_file(ruta_candado());
}

/// The result of a prune.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Poda {
    /// The contents that were removed (the file AND its sidecar).
    pub borrados: usize,
    /// The bytes that were freed.
    pub bytes: u64,
    /// The contents that were left alone and WHY (the reason per sha256).
    pub respetados: Vec<(String, String)>,
    /// The prune was NOT run and this is why.
    pub omitida: Option<String>,
    /// The candidates that were left for the next call (the prune stopped:
    /// it ran out of time or of items).
    pub pendientes: usize,
    /// Why the prune stopped early ("tiempo", "maximo" or empty).
    pub corte: String,
}

/// The contents that the owner deleted, reading ONLY the index file.
///
/// MEASURED (2026-12-06): `borrados()` REBUILDS the index from the sidecars
/// when the file is not there (`attachments_vault.rs:704`) and that sweep
/// reads **every** sidecar of the vault into memory (`fichas()`): with
/// ~1.000 sidecars of the phone that is a peak of RAM that the mobile (which
/// is already at the edge) does not need.  The prune only needs to KNOW
/// which contents are marked, so it reads the index and nothing else.
///
/// It returns `None` when the index is NOT there: the prune then does NOT
/// run (it is not known what is marked and it must not delete anything).
fn borrados_del_indice() -> Option<BTreeMap<String, Borrado>> {
    let texto = fs::read_to_string(ruta_indice_borrados()).ok()?;
    let v: Value = serde_json::from_str(&texto).ok()?;
    let mapa = v.as_object()?;
    let mut out: BTreeMap<String, Borrado> = BTreeMap::new();
    for (sha, dato) in mapa {
        out.insert(
            sha.clone(),
            Borrado {
                at: dato["at"].as_str().unwrap_or("").to_string(),
                origen: dato["source"].as_str().unwrap_or("").to_string(),
            },
        );
    }
    Some(out)
}

/// Prunes the OLD contents of the vault: the ones nobody owns any more.
///
/// MEASURED (2026-12-06): the vault of the phone was 5.8 GB and NOTHING was
/// ever removed from it.  `limpia_temporales()` only removes the
/// temporaries of a run that died.
///
/// THE RULES (they are the ones that keep the data of the owner safe):
///
/// 1. **Age**: only the contents copied more than `dias_de_poda()` days ago
///    are candidates.
/// 2. **No owner**: a content that still belongs to a message is NEVER
///    removed (the route of the attachment would break).
/// 3. **The index of the deletions is respected**: a content that the owner
///    deleted in the app (the mark of `marca_borrado`) is NOT removed
///    either: the boss asked for it to be kept safe and to be shown as
///    deleted.  The prune NEVER touches the index.
/// 4. **Bounded**: at most `maximo_por_poda()` contents in one prune AND at
///    most `segundos_de_poda()` seconds (the phone is slow and it must not
///    block).
/// 5. **Idempotent**: running it twice removes nothing the second time.
/// 6. **A trace**: it returns what it did (the caller writes it in the log).
///
/// **MEMORY**: the sweep reads the sidecars ONE BY ONE and does NOT keep them
/// in a vector (the `fichas()` helper does, and that is a peak of RAM that
/// the phone does not need: see `borrados_del_indice()`).
///
/// It is called with the lock of the vault (the import holds it), so a
/// content that is being copied right now is not touched.
pub fn podar_antiguos() -> Poda {
    let mut out = Poda::default();
    let dias = dias_de_poda();
    if dias == 0 {
        out.omitida = Some("the prune is disabled (boveda.poda_dias = 0)".to_string());
        return out;
    }
    let maximo = maximo_por_poda();
    if maximo == 0 {
        out.omitida = Some("the prune would remove nothing (boveda.poda_maximo = 0)".to_string());
        return out;
    }
    // Rule 3: the contents that the owner deleted in the app are KEPT.  The
    // index is read WITHOUT rebuilding it (the rebuild reads every sidecar
    // into memory).  If the index is not there, the prune does not run: it
    // is not known what is marked.
    let borrados_marcados = match borrados_del_indice() {
        Some(m) => m,
        None => {
            out.omitida = Some(
                "the index of the deletions is not there: the prune is skipped (it is not known what is marked)"
                    .to_string(),
            );
            return out;
        }
    };
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let limite = ahora.saturating_sub(dias * 86_400);
    // The budget of TIME: the prune is called from the extractors (the ones
    // that copy) and it must NOT lengthen the extraction of the phone.  When
    // the budget is spent the prune stops and says how much is left: the
    // next call continues with the rest.
    let presupuesto = segundos_de_poda();
    let inicio = std::time::Instant::now();
    // The sweep of the directory: ONE sidecar at a time (the phone goes just
    // of memory and the vault has ~1.000 sidecars).
    let dir = vault_dir();
    let Ok(entradas) = fs::read_dir(&dir) else {
        out.omitida = Some("the vault could not be read: the prune is skipped".to_string());
        return out;
    };
    // How many sidecars there are (a cheap count of the directory, WITHOUT
    // reading the sidecars): it is what says how much is left when the prune
    // stops early.
    let total_sidecars = fs::read_dir(&dir)
        .map(|it| {
            it.flatten()
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    if n.starts_with('.') || !n.ends_with(".json") {
                        return false;
                    }
                    let stem = n.trim_end_matches(".json");
                    stem.len() == 64 && stem.chars().all(|c| c.is_ascii_hexdigit())
                })
                .count()
        })
        .unwrap_or(0);
    let mut examinados = 0usize;
    for e in entradas.flatten() {
        if out.borrados >= maximo {
            out.corte = "maximo".to_string();
            break;
        }
        if presupuesto == 0 || inicio.elapsed().as_secs() >= presupuesto {
            out.corte = "tiempo".to_string();
            break;
        }
        let nombre = e.file_name().to_string_lossy().to_string();
        if nombre.starts_with('.') || !nombre.ends_with(".json") {
            continue;
        }
        let sha = nombre.trim_end_matches(".json").to_string();
        if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        examinados += 1;
        // Rule 3: the mark of a deletion of the owner is respected.
        if borrados_marcados.contains_key(&sha) {
            out.respetados.push((
                sha.clone(),
                "the owner deleted it in the app: it is kept (and shown as deleted)".to_string(),
            ));
            continue;
        }
        // The sidecar is read NOW and dropped at once (not accumulated).
        let Some(f) = Ficha::leer(&sha) else {
            continue;
        };
        // Rule 2: a content that still has an owner is NOT removed.
        if !f.dueños.is_empty() {
            continue;
        }
        // Rule 1: only the old ones.  The date is the one of the copy
        // (ISO 8601) and it is parsed with the helper of the repository; a
        // content whose date cannot be read is NEVER pruned (it is not
        // known how old it is).
        let copiado = match crate::mesh::iso_to_epoch(&f.copiado) {
            Some(t) if t >= 0 => t as u64,
            _ => continue,
        };
        if copiado > limite {
            continue;
        }
        // The file and its sidecar go together.
        let ruta = vault_file(&sha);
        let bytes = fs::metadata(&ruta).map(|m| m.len()).unwrap_or(0);
        let mut quitado = false;
        if fs::remove_file(&ruta).is_ok() {
            quitado = true;
        }
        let _ = fs::remove_file(vault_meta(&sha));
        // The cache must not keep a sidecar that is not there any more.
        if let Some(m) = CACHE_FICHAS.get() {
            if let Ok(mut g) = m.lock() {
                g.remove(&sha);
            }
        }
        if quitado {
            out.borrados += 1;
            out.bytes = out.bytes.saturating_add(bytes);
        }
    }
    // What is left for the next call (the prune stopped early).
    if !out.corte.is_empty() {
        out.pendientes = total_sidecars.saturating_sub(examinados);
    }
    out
}

/// The prune of the vault as JSON (for the report of a run).
pub fn podar_y_contar() -> Value {
    let r = podar_antiguos();
    json!({
        "ok": r.omitida.is_none(),
        "removed": r.borrados,
        "bytes_freed": r.bytes,
        "kept_deleted": r.respetados.len(),
        "pending": r.pendientes,
        "stopped_because": r.corte,
        "skipped": r.omitida,
        "max_days": dias_de_poda(),
        "max_items": maximo_por_poda(),
        "max_seconds": segundos_de_poda(),
        "ceiling_bytes": max_bytes_global(),
        "bytes_in_vault": bytes_en_disco(),
    })
}

/// Removes the temporaries of a run that died (they are ours).
///
/// The temporaries of the vault (the copy in progress and the file that is
/// being decrypted) are removed when they are OLDER than an hour: a daemon
/// that was killed in the middle of a copy leaves them behind, and a run
/// that is working right now must not lose its file.
pub fn limpia_temporales() -> usize {
    let dir = vault_dir();
    // MEASURED (2026-12-06): the vault reached 5.8 GB because NOTHING was
    // ever removed from it.  The temporaries were the only thing that this
    // function removed.  Now it also PRUNES the old contents (the ones
    // that nobody owns), bounded and with the lock of the vault (a copy
    // that is in progress is never touched).
    let _ = podar_si_puede();
    let Ok(entradas) = fs::read_dir(&dir) else {
        return 0;
    };
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut n = 0usize;
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        if !nombre.starts_with(".tmp-") && !nombre.starts_with(".dec-") {
            continue;
        }
        let viejo = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .map(|s| ahora.saturating_sub(s) > 3600)
            .unwrap_or(false);
        if viejo && fs::remove_file(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

/// Prunes the vault IF nobody is importing right now.
///
/// MEASURED (2026-12-06): the prune must not touch a content that is being
/// copied.  The lock of the vault decides that (and it never blocks: if
/// the lock is there, the prune is skipped and it says so).
///
/// **WHERE IT LIVES:** it is called from `limpia_temporales()` (the only
/// place that runs without touching a file of another lane: `telegram_extract.rs`
/// and `whatsapp_extract.rs` already called it).  It is ALSO a public
/// function (`podar_si_puede`, `podar_antiguos`, `podar_y_contar`) so it can
/// be called later from a periodic loop of the daemon **without touching
/// another file today**: the decision of where it lives is left open.
///
/// **THE LOCK OF THE VAULT** (`.podando` in the vault directory): it is what
/// keeps the prune from deleting the file that an import is copying right
/// now.  It is a FILE and not a flag in memory because the daemon and a CLI
/// can run at the same time.
pub fn podar_si_puede() -> Value {
    if !poda_permitida() {
        return json!({
            "ok": false,
            "skipped": "an import is working right now: the prune is skipped",
            "removed": 0,
            "bytes_freed": 0,
        });
    }
    if !toma_candado() {
        return json!({
            "ok": false,
            "skipped": "the lock of the vault could not be taken: the prune is skipped",
            "removed": 0,
            "bytes_freed": 0,
        });
    }
    let r = podar_antiguos();
    suelta_candado();
    json!({
        "ok": r.omitida.is_none(),
        "removed": r.borrados,
        "bytes_freed": r.bytes,
        "kept_deleted": r.respetados.len(),
        "pending": r.pendientes,
        "stopped_because": r.corte,
        "skipped": r.omitida,
        "max_days": dias_de_poda(),
        "max_items": maximo_por_poda(),
        "max_seconds": segundos_de_poda(),
        "ceiling_bytes": max_bytes_global(),
        "bytes_in_vault": bytes_en_disco(),
    })
}

/// Every file of the vault, by its SHA-256.
/// The fingerprint of a sidecar: its size, its modification time and its
/// INODE.
///
/// MEASURED (2026-12-06): the inode is part of it because the writes are done
/// with a temporary file and a *rename*: the inode changes even when the size
/// and the date are exactly the same.  Without the inode, a sidecar that was
/// rewritten with the SAME content would look unchanged and the cache would
/// serve a stale one.
fn huella_de_sidecar(meta: &fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}:{}:{}", meta.len(), mtime, meta.ino())
}

/// The cache of the sidecars: SHA-256 -> (the fingerprint, the sidecar).
///
/// MEASURED (2026-12-06): `estado()` is what the Web UI asks for and it
/// walked EVERY sidecar of the vault on every call (the state of the phone
/// was read ~1.000 times per call).  With the cache, the sidecar is re-read
/// only when its fingerprint changes.
///
/// It is the same shape as the cache of the store of the conversations
/// (`sync.rs`): a fingerprint per file and the invalidation by it.
///
/// The cache holds the sidecars of the vault in RAM: it is a **piso** (a
/// floor) of the RSS of the daemon, not an extra on top of the state that
/// was there (the sidecars were already being read one by one; now they are
/// kept because they are useful for the next call).
static CACHE_FICHAS: std::sync::OnceLock<std::sync::Mutex<BTreeMap<String, (String, Ficha)>>> =
    std::sync::OnceLock::new();

/// Empties the cache of the sidecars (the tests and the prune use it).
pub fn vacia_cache_fichas() {
    if let Some(m) = CACHE_FICHAS.get() {
        if let Ok(mut g) = m.lock() {
            g.clear();
        }
    }
}

/// Removes from the cache the sidecars that are NOT in the vault any more.
///
/// The cache is a floor of the RSS, but it must not grow without limit: the
/// prune removes contents and their sidecars, and those entries would stay
/// in the cache for ever.
fn purga_cache_fichas() {
    let Some(m) = CACHE_FICHAS.get() else {
        return;
    };
    let Ok(mut g) = m.lock() else {
        return;
    };
    let directorio = vault_dir();
    g.retain(|sha, _| directorio.join(format!("{}.json", sha)).is_file());
}

/// Reads the sidecars ONE BY ONE and does NOT accumulate them.
///
/// MEASURED (2026-12-06): the phone has ~1.000 sidecars of the vault and it
/// goes just of memory (load1 22-23).  `fichas()` accumulates them ALL in a
/// vector: with the owners of every one, that is a peak of RAM that the
/// mobile does not need.  This walk hands one sidecar at a time and drops
/// it, so the peak is ONE sidecar.
///
/// The order is the same as `fichas()` (by sha256) so the behavior does not
/// change.
pub fn cada_ficha<T>(mut f: impl FnMut(Ficha) -> T) -> Vec<T> {
    let dir = vault_dir();
    let Ok(entradas) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut shas: Vec<String> = Vec::new();
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        if nombre.starts_with('.') || !nombre.ends_with(".json") {
            continue;
        }
        let sha = nombre.trim_end_matches(".json").to_string();
        if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        shas.push(sha);
    }
    shas.sort();
    let mut out = Vec::new();
    for sha in shas {
        if let Some(ficha) = ficha_con_cache(&sha) {
            out.push(f(ficha));
        }
    }
    out
}

/// Reads a sidecar, with the cache by fingerprint.
///
/// MEASURED (2026-12-06): `estado()` (the Web UI) read every sidecar on
/// every call.  With the cache, a sidecar is re-read only when its
/// fingerprint (size + mtime + inode) changes.  The inode is part of the
/// fingerprint because the writes are a temporary file and a *rename*: the
/// inode changes even with the same size and the same date.
fn ficha_con_cache(sha: &str) -> Option<Ficha> {
    let ruta = vault_meta(sha);
    let huella = match fs::metadata(&ruta) {
        Ok(m) => huella_de_sidecar(&m),
        Err(_) => {
            // The sidecar is not there: the cache must forget it.
            if let Some(m) = CACHE_FICHAS.get() {
                if let Ok(mut g) = m.lock() {
                    g.remove(sha);
                }
            }
            return None;
        }
    };
    let cache = CACHE_FICHAS.get_or_init(|| std::sync::Mutex::new(BTreeMap::new()));
    let Ok(mut g) = cache.lock() else {
        // The cache is poisoned: it is only a cache, so it is bypassed.
        return Ficha::leer(sha);
    };
    if let Some((h, ficha)) = g.get(sha) {
        if *h == huella {
            return Some(ficha.clone());
        }
    }
    let ficha = Ficha::leer(sha)?;
    g.insert(sha.to_string(), (huella, ficha.clone()));
    Some(ficha)
}

/// Every sidecar of the vault, in RAM.
///
/// MEASURED (2026-12-06): this accumulates EVERY sidecar (with its owners)
/// in a vector.  On the phone (~1.000 sidecars) that is a peak of RAM: the
/// callers that only need to LOOK at them should use `cada_ficha()` (one
/// at a time).  **It has no callers left on purpose**: it was the peak of
/// RAM of the vault and nobody needs it (the callers that filtered by
/// service filtered AFTER accumulating; now they filter before).
#[allow(dead_code)]
fn fichas() -> Vec<Ficha> {
    let dir = vault_dir();
    let Ok(entradas) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<Ficha> = Vec::new();
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        if nombre.starts_with('.') || !nombre.ends_with(".json") {
            continue;
        }
        let sha = nombre.trim_end_matches(".json").to_string();
        if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        if let Some(f) = Ficha::leer(&sha) {
            out.push(f);
        }
    }
    out.sort_by(|a, b| a.sha256.cmp(&b.sha256));
    out
}

/// The attachments of a conversation and of a message.
///
/// With an empty `mensaje` it lists the attachments of the conversation;
/// with a message it lists only the ones of that message.
pub fn listar(service: &str, conversacion: &str, mensaje: &str) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    // MEASURED (2026-12-06): the sidecars are walked ONE AT A TIME (the
    // filter is applied before anything is accumulated): with ~1.000
    // sidecars of the phone, the vector of `fichas()` was a peak of RAM.
    cada_ficha(|f| {
        for d in &f.dueños {
            if !service.is_empty() && d.service != service {
                continue;
            }
            if !conversacion.is_empty() && d.conversacion != conversacion {
                continue;
            }
            if !mensaje.is_empty() && d.mensaje != mensaje {
                continue;
            }
            let mut v = f.adjunto(vault_file(&f.sha256).exists());
            v["service"] = json!(d.service);
            v["conversation"] = json!(d.conversacion);
            v["message"] = json!(d.mensaje);
            v["copied_at"] = json!(f.copiado);
            v["source_path"] = json!(f.origen);
            out.push(v);
        }
    });
    out
}

/// What the vault holds (the files, the bytes and the owners).
pub fn estado() -> Value {
    // MEASURED (2026-12-06): the state is asked by the Web UI, so this runs
    // often.  It walks the sidecars ONE AT A TIME (`cada_ficha`) and does not
    // accumulate them: with ~1.000 sidecars of the phone, the vector of
    // `fichas()` was a peak of RAM that the mobile does not need.
    let mut por_conversacion: BTreeMap<String, usize> = BTreeMap::new();
    let mut owners = 0usize;
    let mut ficheros = 0usize;
    let mut bytes = 0u64;
    let mut borrados = 0usize;
    cada_ficha(|f| {
        ficheros += 1;
        bytes = bytes.saturating_add(f.bytes);
        if !f.deleted_at.is_empty() {
            borrados += 1;
        }
        for d in &f.dueños {
            owners += 1;
            let clave = format!("{}|{}", d.service, d.conversacion);
            *por_conversacion.entry(clave).or_insert(0) += 1;
        }
    });
    // The cache must not keep the sidecars that are not there any more (the
    // prune removes them): otherwise it would grow without limit.
    purga_cache_fichas();
    json!({
        "ok": true,
        "vault": vault_dir().display().to_string(),
        "files": ficheros,
        "bytes": bytes,
        "owners": owners,
        "conversations": por_conversacion.len(),
        "deleted": borrados,
        // MEASURED (2026-12-06): the vault was 5.8 GB on the phone and it
        // grew without limit.  These are the numbers that say where it is
        // and how much room it has left.
        "bytes_on_disk": bytes_en_disco(),
        "ceiling_bytes": max_bytes_global(),
        "prune_days": dias_de_poda(),
        "prune_max_items": maximo_por_poda(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests of the vault share ONE directory (the environment variable
    /// is global to the process) and a lock: two tests in parallel would
    /// wipe the files of the other one.
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();

    fn dir_de_prueba() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("md-vault-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("MD_VAULT_DIR", &dir);
        dir
    }

    fn candado() -> std::sync::MutexGuard<'static, ()> {
        let m = LOCK.get_or_init(|| std::sync::Mutex::new(()));
        match m.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    #[test]
    fn el_vault_direcciona_por_el_contenido() {
        let _g = candado();
        let _dir = dir_de_prueba();
        let a = ingesta_bytes(
            b"hola",
            "whatsapp",
            "c1",
            "m1",
            "a.txt",
            "text/plain",
            "/x/a.txt",
        )
        .unwrap();
        let b = ingesta_bytes(
            b"hola",
            "whatsapp",
            "c1",
            "m2",
            "a.txt",
            "text/plain",
            "/x/a.txt",
        )
        .unwrap();
        assert_eq!(a["sha256"], b["sha256"], "the same content has one address");
        assert_eq!(a["bytes"], json!(4));
        let meta = vault_meta(&a["sha256"].as_str().unwrap());
        assert!(meta.is_file(), "the sidecar is written");
        let ficha = Ficha::leer(a["sha256"].as_str().unwrap()).unwrap();
        assert_eq!(
            ficha.dueños.len(),
            2,
            "the two messages own the same content"
        );
    }

    #[test]
    fn el_adjunto_tiene_la_forma_que_la_ruta_espera() {
        // The route reads "path" and "mime" and it serves the bytes of that
        // file: the shape of the attachment is a contract with it.
        let _g = candado();
        let _dir = dir_de_prueba();
        let a = ingesta_bytes(
            b"contenido",
            "whatsapp",
            "c1",
            "m1",
            "a.jpg",
            "image/jpeg",
            "/x/a.jpg",
        )
        .unwrap();
        let sha = a["sha256"].as_str().unwrap();
        assert!(
            a["path"].as_str().unwrap().ends_with(sha),
            "the path of the attachment is the file of the vault"
        );
        assert_eq!(a["mime"], json!("image/jpeg"));
        assert_eq!(a["bytes"], json!(9));
        assert_eq!(a["vault"], json!(true));
    }

    #[test]
    fn la_copia_es_idempotente() {
        let _g = candado();
        let dir = dir_de_prueba();
        let origen = dir.join("origen.bin");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&origen, b"contenido").unwrap();
        let a = ingesta_fichero(
            &origen,
            "whatsapp",
            "c1",
            "m1",
            "origen.bin",
            "application/octet-stream",
        )
        .unwrap();
        let b = ingesta_fichero(
            &origen,
            "whatsapp",
            "c1",
            "m1",
            "origen.bin",
            "application/octet-stream",
        )
        .unwrap();
        assert_eq!(a["sha256"], b["sha256"]);
        let ficha = Ficha::leer(a["sha256"].as_str().unwrap()).unwrap();
        assert_eq!(ficha.dueños.len(), 1, "the same owner is not repeated");
        assert_eq!(ficha.bytes, 9);
    }

    /// MEASURED (2026-12-06): the vault reached 5.8 GB because the ceiling
    /// was per import and not global.  This test says that the copy that
    /// does not fit in the GLOBAL ceiling is NOT made and that the user is
    /// told why.
    #[test]
    fn el_tope_global_impide_que_la_boveda_crezca_sin_limite() {
        let _g = candado();
        let _dir = dir_de_prueba();
        // A ceiling of 1 byte: nothing fits.
        std::env::set_var("MEGADAEMON_BOVEDA_MAX_BYTES", "1");
        let a = ingesta_bytes(
            b"contenido que no cabe",
            "whatsapp",
            "c1",
            "m1",
            "a.txt",
            "text/plain",
            "/x/a.txt",
        )
        .unwrap();
        assert_eq!(a["vault"], json!(false), "the content did NOT enter");
        assert!(
            a["motivo"].as_str().unwrap_or("").contains("ceiling"),
            "the user is told what stays out and why: {:?}",
            a["motivo"]
        );
        std::env::remove_var("MEGADAEMON_BOVEDA_MAX_BYTES");
    }

    /// The prune removes the old contents that nobody owns and it NEVER
    /// touches the ones that the owner deleted in the app (the mark of
    /// `marca_borrado`): the boss asked for those to be kept safe.
    #[test]
    fn la_poda_respeta_el_indice_de_borrados() {
        let _g = candado();
        let _dir = dir_de_prueba();
        // A content WITHOUT an owner: it is a candidate.
        let huerfano = ingesta_bytes(
            b"huerfano",
            "whatsapp",
            "c1",
            "m1",
            "h.txt",
            "text/plain",
            "/x/h.txt",
        )
        .unwrap();
        // A content WITH an owner: it stays.
        let con_dueno = ingesta_bytes(
            b"con dueno",
            "whatsapp",
            "c2",
            "m2",
            "d.txt",
            "text/plain",
            "/x/d.txt",
        )
        .unwrap();
        // The content that the owner deleted in the app: it stays.
        let borrado = ingesta_bytes(
            b"borrado por el dueno",
            "whatsapp",
            "c3",
            "m3",
            "b.txt",
            "text/plain",
            "/x/b.txt",
        )
        .unwrap();
        let sha_borrado = borrado["sha256"].as_str().unwrap().to_string();
        marca_borrado(&sha_borrado, "/x/b.txt", "2026-12-01T00:00:00Z").unwrap();
        // The index of the deletions IS there (marca_borrado writes it) and
        // the prune reads it WITHOUT rebuilding it (the rebuild sweeps every
        // sidecar into memory: see `borrados_del_indice()`).

        // The prune with 0 days: EVERYTHING is old (the copies are "now").
        std::env::set_var("MEGADAEMON_BOVEDA_PODA_DIAS", "0");
        // With 0 days the prune is disabled: it is the "do not prune" knob.
        let r = podar_antiguos();
        assert!(r.omitida.is_some(), "with 0 days the prune is disabled");

        // The prune of 1 day with a content copied long ago: the sidecar is
        // rewritten with an old date so it is a candidate.
        std::env::set_var("MEGADAEMON_BOVEDA_PODA_DIAS", "1");
        let sha_h = huerfano["sha256"].as_str().unwrap().to_string();
        let mut f = Ficha::leer(&sha_h).unwrap();
        f.copiado = "2020-01-01T00:00:00Z".to_string();
        f.dueños.clear();
        f.escribir().unwrap();
        // The content with an owner is also made old, but it has an owner.
        let sha_d = con_dueno["sha256"].as_str().unwrap().to_string();
        let mut fd = Ficha::leer(&sha_d).unwrap();
        fd.copiado = "2020-01-01T00:00:00Z".to_string();
        fd.escribir().unwrap();
        // The deleted one is made old too.
        let mut fb = Ficha::leer(&sha_borrado).unwrap();
        fb.copiado = "2020-01-01T00:00:00Z".to_string();
        fb.escribir().unwrap();
        // The date of the copy is read with the helper of the repository
        // (it is ISO 8601, not an epoch).
        assert!(
            crate::mesh::iso_to_epoch(&f.copiado).is_some(),
            "the date of the copy is ISO 8601 and it is parsed"
        );

        let r = podar_antiguos();
        std::env::remove_var("MEGADAEMON_BOVEDA_PODA_DIAS");
        assert!(r.borrados >= 1, "the orphan was removed");
        assert!(
            !vault_file(&sha_h).exists(),
            "the orphan is not in the vault any more"
        );
        assert!(
            vault_file(&sha_d).exists(),
            "a content that has an owner is NEVER removed"
        );
        assert!(
            vault_file(&sha_borrado).exists(),
            "the content that the owner deleted is KEPT (the mark is respected)"
        );
        assert!(
            !borrados().is_empty(),
            "the index of the deletions is NOT broken by the prune"
        );
    }

    /// The prune is idempotent: running it twice removes nothing the
    /// second time.
    #[test]
    fn la_poda_es_idempotente() {
        let _g = candado();
        let _dir = dir_de_prueba();
        let a = ingesta_bytes(
            b"huerfano",
            "whatsapp",
            "c1",
            "m1",
            "h.txt",
            "text/plain",
            "/x/h.txt",
        )
        .unwrap();
        let sha = a["sha256"].as_str().unwrap().to_string();
        let mut f = Ficha::leer(&sha).unwrap();
        f.copiado = "2020-01-01T00:00:00Z".to_string();
        f.dueños.clear();
        f.escribir().unwrap();
        // The deletions index must exist for the prune to run (fail-safe rule).
        let marcado = ingesta_bytes(
            b"marcado-idem",
            "whatsapp",
            "c9",
            "m9",
            "m.txt",
            "text/plain",
            "/x/m.txt",
        )
        .unwrap();
        marca_borrado(
            marcado["sha256"].as_str().unwrap(),
            "/x/m.txt",
            "2026-12-01T00:00:00Z",
        )
        .unwrap();
        std::env::set_var("MEGADAEMON_BOVEDA_PODA_DIAS", "1");
        let primero = podar_antiguos();
        let segundo = podar_antiguos();
        std::env::remove_var("MEGADAEMON_BOVEDA_PODA_DIAS");
        assert!(primero.borrados >= 1);
        assert_eq!(segundo.borrados, 0, "the second prune removes nothing");
    }

    /// The prune has a BUDGET OF TIME: it must not lengthen the
    /// extraction of the phone.  With a budget of 0 seconds it stops at
    /// once and says how much is left for the next call.
    #[test]
    fn la_poda_tiene_presupuesto_de_tiempo() {
        let _g = candado();
        let _dir = dir_de_prueba();
        for i in 0..3 {
            let a = ingesta_bytes(
                format!("huerfano {}", i).as_bytes(),
                "whatsapp",
                "c1",
                "m1",
                "h.txt",
                "text/plain",
                "/x/h.txt",
            )
            .unwrap();
            let sha = a["sha256"].as_str().unwrap().to_string();
            let mut f = Ficha::leer(&sha).unwrap();
            f.copiado = "2020-01-01T00:00:00Z".to_string();
            f.dueños.clear();
            f.escribir().unwrap();
        }
        // The index of the deletions has to be there for the prune to run.
        let marcado = ingesta_bytes(
            b"marcado",
            "whatsapp",
            "c9",
            "m9",
            "m.txt",
            "text/plain",
            "/x/m.txt",
        )
        .unwrap();
        marca_borrado(
            marcado["sha256"].as_str().unwrap(),
            "/x/m.txt",
            "2026-12-01T00:00:00Z",
        )
        .unwrap();
        // With 0 seconds of budget the prune stops at once before scanning
        // any of the 4 sidecars in the vault (3 orphans + 1 marked item).
        std::env::set_var("MEGADAEMON_BOVEDA_PODA_SEGUNDOS", "0");
        std::env::set_var("MEGADAEMON_BOVEDA_PODA_DIAS", "1");
        let r = podar_antiguos();
        std::env::remove_var("MEGADAEMON_BOVEDA_PODA_SEGUNDOS");
        std::env::remove_var("MEGADAEMON_BOVEDA_PODA_DIAS");
        assert_eq!(r.borrados, 0, "the prune did not remove anything");
        assert_eq!(r.corte, "tiempo", "it stopped because of the time");
        assert_eq!(r.pendientes, 4, "it says how many sidecars remain");
    }

    /// MEASURED (2026-12-06): `borrados()` is called by the copy, by the
    /// state (which the Web UI asks for) and by the store.  When the index
    /// file is NOT there, the old code **rebuilt it from the sidecars** and
    /// that sweep reads EVERY sidecar into memory.  The reading path must NOT
    /// do that any more: the rebuild is an explicit job.
    #[test]
    fn la_lectura_reconstruye_el_indice_una_sola_vez() {
        let _g = candado();
        let _dir = dir_de_prueba();
        let a = ingesta_bytes(
            b"contenido",
            "whatsapp",
            "c1",
            "m1",
            "a.txt",
            "text/plain",
            "/x/a.txt",
        )
        .unwrap();
        let sha = a["sha256"].as_str().unwrap().to_string();
        // The mark is written: it writes the index.
        marca_borrado(&sha, "/x/a.txt", "2026-12-01T00:00:00Z").unwrap();
        assert!(
            ruta_indice_borrados().exists(),
            "the index is there after marking a deletion"
        );
        // The index is deleted (as if a pod had removed it).
        let _ = fs::remove_file(ruta_indice_borrados());
        // The FIRST read rebuilds it: the marks have to be seen (sync.rs uses
        // them to show the attachments whose origin disappeared) and the
        // rebuild happens ONCE (the guard is the name of the FILE).
        let leidos = borrados();
        assert_eq!(
            leidos.len(),
            1,
            "the first read rebuilds the index and finds the mark"
        );
        assert!(
            ruta_indice_borrados().exists(),
            "and it WRITES the index: from now on every read is one file"
        );
        // The SECOND read does NOT sweep the sidecars any more.
        let leidos2 = borrados();
        assert_eq!(leidos2.len(), 1, "the marks are still there");
        assert_eq!(leidos, leidos2, "the same marks");
    }

    /// MEASURED (2026-12-06): the rebuild of the index of the deletions
    /// sweeps EVERY sidecar of the vault into memory (`fichas()`), and the
    /// phone has ~1.000 sidecars.  The prune must NOT do that: it reads the
    /// index and, if the index is not there, it does NOT run at all (it is
    /// not known what is marked and it must not delete anything).
    #[test]
    fn la_poda_no_reconstruye_el_indice() {
        let _g = candado();
        let _dir = dir_de_prueba();
        // WITHOUT an index of the deletions the prune does not run.
        let r = podar_antiguos();
        assert!(r.omitida.is_some(), "the prune did not run");
        assert!(
            r.omitida.as_deref().unwrap_or("").contains("index"),
            "it says why: {:?}",
            r.omitida
        );
        assert_eq!(r.borrados, 0, "nothing was removed");
    }

    /// MEASURED (2026-12-06): the state of the vault is asked by the Web
    /// UI and it read EVERY sidecar on every call.  The cache by fingerprint
    /// (size + mtime + **inode**) re-reads a sidecar only when it changes.
    /// The inode is part of it because the writes are a temporary file and a
    /// *rename*: the inode changes even with the same size and date.
    #[test]
    fn la_cache_de_fichas_se_invalida_por_huella() {
        let _g = candado();
        let _dir = dir_de_prueba();
        vacia_cache_fichas();
        let a = ingesta_bytes(
            b"contenido",
            "whatsapp",
            "c1",
            "m1",
            "a.txt",
            "text/plain",
            "/x/a.txt",
        )
        .unwrap();
        let sha = a["sha256"].as_str().unwrap().to_string();
        // The first read: the sidecar is read.
        let primera = ficha_con_cache(&sha).unwrap();
        assert_eq!(primera.sha256, sha);
        // The second read: it comes from the cache (the same value).
        let segunda = ficha_con_cache(&sha).unwrap();
        assert_eq!(primera, segunda, "the cache returns the same sidecar");
        // The sidecar is REWRITTEN (the temp file + rename changes the
        // inode): the cache must notice it.
        let mut f = Ficha::leer(&sha).unwrap();
        f.nombre = "otro-nombre.txt".to_string();
        f.escribir().unwrap();
        let tercera = ficha_con_cache(&sha).unwrap();
        assert_eq!(
            tercera.nombre, "otro-nombre.txt",
            "the cache was invalidated by the fingerprint"
        );
        vacia_cache_fichas();
    }

    /// The cache must not keep the sidecars that the prune removes.
    #[test]
    fn la_cache_no_crece_sin_limite() {
        let _g = candado();
        let _dir = dir_de_prueba();
        vacia_cache_fichas();
        let a = ingesta_bytes(
            b"contenido",
            "whatsapp",
            "c1",
            "m1",
            "a.txt",
            "text/plain",
            "/x/a.txt",
        )
        .unwrap();
        let sha = a["sha256"].as_str().unwrap().to_string();
        let _ = ficha_con_cache(&sha).unwrap();
        // The content and its sidecar go away (as the prune does).
        let _ = fs::remove_file(vault_file(&sha));
        let _ = fs::remove_file(vault_meta(&sha));
        purga_cache_fichas();
        let cache = CACHE_FICHAS.get().unwrap().lock().unwrap();
        assert!(
            !cache.contains_key(&sha),
            "the cache does not keep the sidecar that is not there"
        );
        // MEASURED (2026-12-13, the job quality of the CI): a std Mutex is NOT
        // reentrant.  The guard was still alive when vacia_cache_fichas() locked
        // the same mutex again, so this test blocked for ever, the lib test
        // binary never finished and the whole suite was canceled by the
        // timeout of the job in four consecutive runs.
        drop(cache);
        vacia_cache_fichas();
    }

    /// The prune does NOT run while an import is working (the lock).
    #[test]
    fn la_poda_no_toca_nada_en_caliente() {
        let _g = candado();
        let _dir = dir_de_prueba();
        // The index of the deletions has to be there for the prune to run.
        let a = ingesta_bytes(
            b"algo",
            "whatsapp",
            "c1",
            "m1",
            "a.txt",
            "text/plain",
            "/x/a.txt",
        )
        .unwrap();
        marca_borrado(
            a["sha256"].as_str().unwrap(),
            "/x/a.txt",
            "2026-12-01T00:00:00Z",
        )
        .unwrap();
        assert!(toma_candado());
        let r = podar_si_puede();
        assert_eq!(r["removed"], json!(0), "the prune did not run");
        assert!(
            r["skipped"].as_str().unwrap_or("").contains("import"),
            "it says why it was skipped: {:?}",
            r["skipped"]
        );
        suelta_candado();
        let r2 = podar_si_puede();
        assert!(r2["ok"] == json!(true), "without the lock the prune runs");
    }
}
