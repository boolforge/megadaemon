// ! MegaDaemon v13.4 — Full chat backup inventory.
//!
//! Recorre el state dir (y su subdirectorio `backup/`) y produce un
// ! inventory per file with: origin, size, SHA-256, if encrypted, its
// ! status and **why**.
//!
// ! STATES (they are the important part of the module):
//!
//! * `exportable`        — se puede extraer el contenido útil ahora mismo.
//! * `encrypted_keystore`— el dato está cifrado con una clave que vive en el
// !   Android Keystore (hardware-backed). You can copy the ciphertext,
// !   **not** the content: without the key there is no usable backup.
//! * `needs_hook`        — hace falta interceptar el proceso de la app
// !   (Frida/Xposed) to get to the content.
//! * `not_present`       — la fuente no está en el dispositivo.
//!
// ! What is NOT done here (and cannot be done without hook):
//!
//! * WhatsApp: `msgstore.db` está cifrado con clave del keystore → sólo
//!   metadata (interlocutor, timestamps, tamaño) y ficheros multimedia.
//! * Telegram: `tdata/` está cifrado con AES-IGE y clave derivada del
//!   keystore → los `.db` de sesión sí son texto plano, pero sin el `auth_key`
// !   They cannot be reimported.
//! * Signal: la base local está cifrada con clave del keystore; el `.backup`
// !   uses the user's backup password (which can be used).

use crate::util_fs::walk_files;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

// / Status: the content can be extracted without further ado.
pub const STATUS_EXPORTABLE: &str = "exportable";
// / Status: encrypted with keystore key → useless without the key.
pub const STATUS_ENCRYPTED_KEYSTORE: &str = "encrypted_keystore";
// / Status: hook is required in process.
pub const STATUS_NEEDS_HOOK: &str = "needs_hook";
// / Status: The font does not exist on the device.
pub const STATUS_NOT_PRESENT: &str = "not_present";

// / Backup subdirectory within the state dir.
pub const BACKUP_SUBDIR: &str = "backup";

// / A backup inventory item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupItem {
    // / Stable identifier (origin + relative path hash).
    pub id: String,
    /// Origen lógico (`whatsapp`, `telegram`, `signal`, `discord`, `nostr`,
    /// `sms`, `generic`).
    pub source: String,
    // / Absolute path on the device (or expected path if not present).
    pub path: String,
    /// Tamaño en bytes.
    pub bytes: u64,
    // / SHA-256 in hexadecimal of the file (empty if it does not exist).
    pub sha256: String,
    // / Whether the content is encrypted.
    pub encrypted: bool,
    /// Uno de `exportable|encrypted_keystore|needs_hook|not_present`.
    pub status: String,
    // / Honest explanation of what can and cannot be removed.
    pub notes: String,
}

// / Sources that are always searched, to be able to report those that are missing.
const EXPECTED: [(&str, &str, bool, &str); 7] = [
    (
        "whatsapp",
        "/data/data/com.whatsapp/databases/msgstore.db",
        true,
        "Contenido cifrado con clave del keystore: sólo metadata (interlocutor, timestamps, \
         tamaño) y adjuntos en /sdcard/WhatsApp/Media. El texto de los mensajes exigiría \
         hook en proceso sobre com.whatsapp.",
    ),
    (
        "telegram",
        "/data/data/org.telegram.messenger/files/tdata",
        true,
        "tdata está cifrado (AES-IGE, clave derivada del keystore). Los .db de sesión local \
         son texto plano pero están atados al auth_key de la cuenta.",
    ),
    (
        "telegram_ngram",
        "/data/data/org.ngram/files/tdata",
        true,
        "Cliente Ngram (protocolo Telegram). Mismo análisis que Telegram: tdata cifrado, \
         .db de sesión en texto plano.",
    ),
    (
        "signal",
        "/data/data/org.thoughtcrime.securesms",
        true,
        "Base local cifrada con clave del keystore. El fichero .backup usa la contraseña de \
         backup (40 caracteres) del usuario, que sí permite restaurar.",
    ),
    (
        "discord",
        "/data/data/com.discord/app_localstorage/leveldb",
        false,
        "LevelDB legible con root: se copia y se parsea sin hook. Los tokens de sesión están \
         aparte (~/.dat) y no se incluyen en el backup.",
    ),
    (
        "nostr",
        "/sdcard/MegaDaemon/nostr",
        false,
        "Lista de relays y claves Nostr. Si hay nsec/secret, es la clave privada en claro: \
         sólo debe viajar dentro de la bóveda cifrada.",
    ),
    (
        "sms",
        "/sdcard/MegaDaemon/sms_export.json",
        false,
        "Export de content://sms (SMS+MMS). Requiere READ_SMS o root; el proveedor de \
         Android expone el historial en texto plano.",
    ),
];

// /Classifies a path (relative or absolute) by returning
// / (origin, encryption, status, notes).
fn classify(path: &str) -> (&'static str, bool, &'static str, String) {
    let p = path.to_ascii_lowercase();

    // --- WhatsApp -----------------------------------------------------------
    if p.contains("whatsapp") {
        if p.contains("msgstore") || p.contains("databases") || p.contains("wa.db") {
            return (
                "whatsapp",
                true,
                STATUS_ENCRYPTED_KEYSTORE,
                "Cifrado con clave del Android Keystore (hardware-backed): se copia el \
                 texto cifrado, no el contenido. Lo único utilizable sin hook es la \
                 metadata (interlocutor, timestamps, tamaño) y los adjuntos de \
                 /sdcard/WhatsApp/Media. El texto de los mensajes requiere hooking \
                 en proceso (Frida/Xposed) sobre com.whatsapp."
                    .to_string(),
            );
        }
        if p.contains("media") || p.contains(".jpg") || p.contains(".mp4") || p.contains(".opus") {
            return (
                "whatsapp",
                false,
                STATUS_EXPORTABLE,
                "Multimedia de WhatsApp en almacenamiento compartido: NO está cifrada, se \
                 copia tal cual. Ojo: contiene material sensible de terceros."
                    .to_string(),
            );
        }
        return (
            "whatsapp",
            true,
            STATUS_ENCRYPTED_KEYSTORE,
            "PertenECE al dominio de WhatsApp: el contenido de la base está cifrado con \
             clave del keystore."
                .to_string(),
        );
    }

    // --- Telegram / Ngram ----------------------------------------------------
    if p.contains("telegram") || p.contains("tdata") || p.contains("ngram") {
        let src = if p.contains("ngram") {
            "telegram_ngram"
        } else {
            "telegram"
        };
        if p.contains("tdata") {
            return (
                src,
                true,
                STATUS_ENCRYPTED_KEYSTORE,
                "tdata de Telegram: AES-IGE con clave derivada del keystore (keystore-1). \
                 Copiar el fichero no sirve sin la clave; hace falta hookear el proceso \
                 para capturarla."
                    .to_string(),
            );
        }
        if p.contains(".db") || p.contains("sqlite") || p.contains("map") {
            return (
                src,
                false,
                STATUS_EXPORTABLE,
                "SQLite de sesión local de Telegram: texto plano, copiable con root y \
                 legible con sqlite3. Ojo: está atado al auth_key de la cuenta, así que \
                 no se puede reimportar en otro cliente sin esa clave."
                    .to_string(),
            );
        }
        return (
            src,
            false,
            STATUS_EXPORTABLE,
            "Recurso de Telegram copiable con root (telegram_photo, tdata_aux, etc.). \
             Si forma parte de tdata, el contenido real sigue cifrado."
                .to_string(),
        );
    }

    // --- Signal / Molly ------------------------------------------------------
    if p.contains("signal") || p.contains("securesms") || p.contains("molly") {
        if p.ends_with(".backup") {
            return (
                "signal",
                true,
                STATUS_EXPORTABLE,
                "Backup oficial de Signal: cifrado con la contraseña de backup del usuario \
                 (40 caracteres), NO con el keystore. Copiable con root y restaurable si \
                 se conoce esa contraseña."
                    .to_string(),
            );
        }
        return (
            "signal",
            true,
            STATUS_ENCRYPTED_KEYSTORE,
            "Base local de Signal cifrada con clave del Android Keystore: sin esa clave el \
             fichero no se puede abrir. Hook en proceso para capturar la clave o el \
             contenido en claro."
                .to_string(),
        );
    }

    // --- Discord -------------------------------------------------------------
    if p.contains("discord") {
        if p.contains("leveldb") || p.contains(".ldb") || p.contains(".log") {
            return (
                "discord",
                false,
                STATUS_EXPORTABLE,
                "LevelDB de Discord: se copia con root y se parsea (sin hook) con un lector \
                 de LevelDB. Los tokens de sesión están en ~/.dat y NO se incluyen."
                    .to_string(),
            );
        }
        return (
            "discord",
            false,
            STATUS_EXPORTABLE,
            "Recurso de Discord copiable con root. Las sesiones activas siguen siendo \
             sólo metadata: el texto cifrado del canal no está en estos ficheros."
                .to_string(),
        );
    }

    // --- Nostr ---------------------------------------------------------------
    if p.contains("nostr") || p.contains("nsec") {
        let sensitive = p.contains("nsec") || p.contains("secret") || p.contains("private");
        return (
            "nostr",
            sensitive,
            STATUS_EXPORTABLE,
            if sensitive {
                "Contiene material de clave privada Nostr en claro: exportable, pero sólo \
                 debe viajar dentro de la bóveda cifrada (backup_vault)."
                    .to_string()
            } else {
                "Configuración Nostr (relays, preferencias): exportable sin hook.".to_string()
            },
        );
    }

    // --- SMS/MMS -----------------------------------------------------------
    if p.contains("sms")
        || p.contains("mms")
        || p.contains("telephony")
        || p.contains("mmssms")
        || p.contains("content://sms")
    {
        return (
            "sms",
            false,
            STATUS_EXPORTABLE,
            "Export del historial SMS/MMS (content://sms). Requiere el permiso READ_SMS o \
             root; el proveedor de Android lo expone en texto plano, sin hook."
                .to_string(),
        );
    }

    // --- Genérico ------------------------------------------------------------
    (
        "generic",
        false,
        STATUS_EXPORTABLE,
        "Fichero genérico del state dir: se copia y se cifra en la bóveda tal cual.".to_string(),
    )
}

// / SHA-256 in hexadecimal from a buffer.
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut s = String::with_capacity(64);
    for b in digest.iter() {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

// / SHA-256 in hexadecimal of a file (streaming).
pub fn sha256_file(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match f.read(&mut buf) {
            Ok(n) => n,
            Err(_) => return None,
        };
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(sha256_hex(&hasher.finalize()))
}

// / Goes through a directory collecting regular files (without following symlinks).
/// Construye el inventario completo de backup del `state_dir`.
///
/// Recorre el state dir y su subdirectorio `backup/` (sin duplicar los
// / files that are already inside the first one) and adds an entry
/// `not_present` por cada fuente conocida que no se encuentre, para que el
// /report explicitly say what is missing and why.
pub fn inventory(state_dir: &str) -> Vec<BackupItem> {
    let mut items: Vec<BackupItem> = Vec::new();
    let root = Path::new(state_dir);

    if root.is_dir() {
        let mut files: Vec<PathBuf> = Vec::new();
        walk_files(root, &mut files);

        // Rutas relativas al state dir (para `backup/x` sale "backup/x").
        let mut seen: Vec<String> = Vec::new();
        for p in files {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .to_string();
            if seen.contains(&rel) {
                continue;
            }
            seen.push(rel.clone());

            let md = match fs::metadata(&p) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let (source, encrypted, status, notes) = classify(&rel);
            let sha = sha256_file(&p).unwrap_or_default();
            items.push(BackupItem {
                id: format!("{}-{}", source, &sha256_hex(rel.as_bytes())[..16]),
                source: source.to_string(),
                path: p.to_string_lossy().to_string(),
                bytes: md.len(),
                sha256: sha,
                encrypted,
                status: status.to_string(),
                notes,
            });
        }
    }

    // Absent sources.
    for (source, expected_path, encrypted, note) in EXPECTED.iter() {
        let found = items.iter().any(|i| &i.source == source);
        if found {
            continue;
        }
        items.push(BackupItem {
            id: format!("{}-missing", source),
            source: source.to_string(),
            path: expected_path.to_string(),
            bytes: 0,
            sha256: String::new(),
            encrypted: *encrypted,
            status: STATUS_NOT_PRESENT.to_string(),
            notes: format!("No encontrado en {}. {}.", state_dir, note),
        });
    }

    items.sort_by(|a, b| a.source.cmp(&b.source).then_with(|| a.path.cmp(&b.path)));
    items
}

// / Canonical state of an element.
///
// / If the element already brings a state of the four canonicals, it is respected.
/// Si no, se deriva de la ruta y del flag `encrypted`.
pub fn status_of(item: &BackupItem) -> &str {
    let explicit = item.status.as_str();
    if matches!(
        explicit,
        STATUS_EXPORTABLE | STATUS_ENCRYPTED_KEYSTORE | STATUS_NEEDS_HOOK | STATUS_NOT_PRESENT
    ) {
        return explicit;
    }
    let (_src, _enc, status, _notes) = classify(&item.path);
    status
}

// / Summary by state and by origin (for reports and cockpit).
pub fn summarize(items: &[BackupItem]) -> serde_json::Value {
    use serde_json::json;
    let mut by_status = serde_json::Map::new();
    let mut by_source = serde_json::Map::new();
    let mut total_bytes: u64 = 0;
    for it in items {
        let st = status_of(it).to_string();
        let e = by_status.entry(st.clone()).or_insert(json!(0));
        *e = json!(e.as_u64().unwrap_or(0) + 1);
        let s = by_source.entry(it.source.clone()).or_insert(json!(0));
        *s = json!(s.as_u64().unwrap_or(0) + 1);
        total_bytes += it.bytes;
    }
    json!({
        "items": items.len(),
        "total_bytes": total_bytes,
        "by_status": serde_json::Value::Object(by_status),
        "by_source": serde_json::Value::Object(by_source),
    })
}

// ---------------------------------------------------------------------------
// W3 · Ultra complete backup: levels, zones and pack plan
// ---------------------------------------------------------------------------

// / Backup level.
///
// / Separation matters: the volatile is regenerated, the ROM is material of
// /factory, user data is what the user notices if it is lost, and
// / credentials are the only thing that **can't** travel in the clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    // /L0 · volatile: state dir, board, journal, audit, UI config.
    L0Volatile,
    // / L1 · ROM: boot/init/etc, read-only partitions and secure world.
    L1Rom,
    // / L2 · user data: DCIM, Downloads, Documents, /sdcard, apps.
    L2UserData,
    // / L3 · credentials: only encrypted, with key linked to the hardware.
    L3Credentials,
}

impl Level {
    /// Nombre estable (`l0`, `l1`, `l2`, `l3`).
    pub fn as_str(&self) -> &'static str {
        match self {
            Level::L0Volatile => "l0",
            Level::L1Rom => "l1",
            Level::L2UserData => "l2",
            Level::L3Credentials => "l3",
        }
    }

    /// Título legible.
    pub fn title(&self) -> &'static str {
        match self {
            Level::L0Volatile => "L0 · volátil (estado del daemon)",
            Level::L1Rom => "L1 · ROM y mundo seguro",
            Level::L2UserData => "L2 · datos de usuario",
            Level::L3Credentials => "L3 · credenciales (sólo cifradas)",
        }
    }

    // / The four levels, in order.
    pub fn all() -> [Level; 4] {
        [
            Level::L0Volatile,
            Level::L1Rom,
            Level::L2UserData,
            Level::L3Credentials,
        ]
    }
}

// / Zone of a data.
///
/// * `Public`  — se replica a **todas** las instancias (con SHA-256 verificado
// / at destination): certificates, CMS, signed PDFs, public material
// /   signature.
/// * `Private` — **nunca sale del dispositivo**: claves privadas, tokens
// / PKCS#11, material linked to hardware.
///
/// Los nombres coinciden con los de `signing_vault::Zone` (`public`/`private`)
// / so that the manifests of the two modules are understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Zone {
    // / It is replicated to all instances.
    Public,
    // /Never leaves the device.
    Private,
}

impl Zone {
    /// Nombre estable (`public`/`private`).
    pub fn as_str(&self) -> &'static str {
        match self {
            Zone::Public => "public",
            Zone::Private => "private",
        }
    }
}

// / The **7 real partitions** of the world are safe in this firmware.
///
/// `init_boot`, `vbmeta_vendor` y `sec` **no existen** aquí (la cadena AVB
// / has 2 levels, not 3): inventing them would be promising an impossible backup.
pub const EFS_SAFE_WORLD: [&str; 7] = [
    "sec_efs",
    "keystorage",
    "keyrefuge",
    "uh",
    "uhcfg",
    "spu",
    "prism",
];

// / Partitions that would be appreciated in a dump but **do not exist** in this one
/// firmware.
pub const EFS_NON_EXISTENT: [&str; 3] = ["init_boot", "vbmeta_vendor", "sec"];

/// El motor de claves (`keystore2`) **no vive en las particiones del mundo
/// seguro**: está en `/system/bin`. Sin él, una copia de EFS está incompleta.
pub const KEYSTORE2_ENGINE: &str = "/system/bin/keystore2";

// / SHA-256 **measured** from the key engine on this S21 Ultra.
pub const KEYSTORE2_ENGINE_SHA256: &str =
    "3012205acc44a8c7d077fdeea398488f2c783802fd6679763b9120e8c8f6eac0";

// / Keystore data directory (Android's key system).
pub const KEYSTORE_DATA_DIR: &str = "/data/misc/keystore";

// / Plan what to back up from the key engine.
///
// / The **binary** of the engine is backed up (with its hash) because without it the keys
// /partitions are not usable; the **data** of the keys, in
// / change, they are a private area: they do not leave the device and are not portable
// / (they are tied to the TEE).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeystorePlan {
    // / Key engine path.
    pub engine_path: String,
    // / SHA-256 measured motor.
    pub engine_sha256: String,
    // / Key data path.
    pub data_dir: String,
    /// `false`: los datos de claves nunca salen del dispositivo.
    pub data_portable: bool,
    /// Explicación.
    pub note: String,
}

/// El plan del motor de claves (`keystore2`).
pub fn keystore2_plan() -> KeystorePlan {
    KeystorePlan {
        engine_path: KEYSTORE2_ENGINE.to_string(),
        engine_sha256: KEYSTORE2_ENGINE_SHA256.to_string(),
        data_dir: KEYSTORE_DATA_DIR.to_string(),
        data_portable: false,
        note: "El motor (binario) se respalda con su SHA-256: sin él, una copia de \
               EFS no permite usar las claves. Los DATOS de las claves no son \
               portables (viven en el TEE) y no salen del dispositivo: sólo su \
               inventario (alias y huellas)."
            .to_string(),
    }
}

// / Something that is **not** recoverable, with the reason.
///
// / A backup without this lies: it says "it is backed up" when in reality it only
// / A ciphertext has been copied that is useless without the key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotRecoverable {
    /// Qué es.
    pub what: String,
    // / Why it can't be recovered.
    pub reason: String,
    // / What can be gotten out of it.
    pub salvage: String,
}

// / What cannot be recovered from this mobile, explicitly stated.
pub fn not_recoverable() -> Vec<NotRecoverable> {
    vec![
        NotRecoverable {
            what: "WhatsApp · msgstore.db (texto de los mensajes)".into(),
            reason: "Cifrado con clave del Android Keystore (hardware-backed): la clave no \
                    sale del TEE sin credenciales de usuario."
                .into(),
            salvage: "metadata (interlocutor, timestamps, tamaño) y multimedia de \
                      /sdcard/WhatsApp/Media; el texto exigiría hook en proceso."
                .into(),
        },
        NotRecoverable {
            what: "Telegram · tdata/ (sesiones y claves de cuenta)".into(),
            reason: "AES-IGE con clave derivada del keystore; sin `auth_key` los `.db` de \
                    sesión no se pueden reimportar."
                .into(),
            salvage: "los `.db` de sesión local en texto plano y los adjuntos de /sdcard.".into(),
        },
        NotRecoverable {
            what: "Signal · base local cifrada".into(),
            reason: "Clave en el Android Keystore; el `.backup` oficial sí es recuperable \
                    porque usa la contraseña de backup del usuario."
                .into(),
            salvage: "el fichero `.backup` oficial (con su contraseña) y los adjuntos.".into(),
        },
        NotRecoverable {
            what: "keystore2 / AndroidKeyStore · material de clave del sistema".into(),
            reason: "Hardware-backed: no se puede extraer ni copiar. Es el límite duro del \
                    backup de credenciales."
                .into(),
            salvage: "el texto cifrado y su inventario (qué alias existen), nunca la clave.".into(),
        },
        NotRecoverable {
            what: "Tokens PKCS#11 y claves privadas de firma".into(),
            reason: "Por definición no salen del dispositivo: es la línea de la zona privada."
                .into(),
            salvage: "sólo el inventario (alias, huella, uso) y los hashes de la zona \
                      pública."
                .into(),
        },
    ]
}

// / Specification of a level: what it includes and what it excludes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LevelSpec {
    // / The level.
    pub level: Level,
    // / Default zone of this level.
    pub zone: Zone,
    // / What is included.
    pub includes: Vec<String>,
    // / What always excludes.
    pub excludes: Vec<String>,
}

// / The specifications of the four levels.
pub fn level_specs() -> Vec<LevelSpec> {
    vec![
        LevelSpec {
            level: Level::L0Volatile,
            zone: Zone::Public,
            includes: vec![
                "state/ (tablón, journal, sync, audit)".into(),
                "board.sqlite".into(),
                "config de la UI y preferencias".into(),
            ],
            excludes: vec![
                "los secretos: viven en md-secrets/ (0600) o dentro de la bóveda \
                 cifrada, nunca en claro en el pack"
                    .into(),
            ],
        },
        LevelSpec {
            level: Level::L1Rom,
            zone: Zone::Public,
            includes: vec![
                "boot.img, init_boot de fábrica (pack de 35,72 GB del nodo RE)".into(),
                "particiones de sólo lectura (system, vendor, product, odm)".into(),
                "las 7 particiones del mundo seguro: sec_efs, keystorage, keyrefuge, uh, \
                 uhcfg, spu, prism"
                    .into(),
                "el motor de claves /system/bin/keystore2 con su SHA-256 (no está en \
                 las particiones: sin él la copia de EFS está incompleta)"
                    .into(),
            ],
            excludes: vec!["init_boot, vbmeta_vendor y sec: NO existen en este firmware".into()],
        },
        LevelSpec {
            level: Level::L2UserData,
            zone: Zone::Public,
            includes: vec![
                "DCIM, Downloads, Documents y /sdcard".into(),
                "datos recuperables de apps (WhatsApp Media, Discord leveldb, Telegram \
                 adjuntos, export de SMS)"
                    .into(),
            ],
            excludes: vec!["lo que AndroidKeyStore impide (ver not_recoverable())".into()],
        },
        LevelSpec {
            level: Level::L3Credentials,
            zone: Zone::Private,
            includes: vec!["tokens de sesión, material PKCS#11, claves de firma".into()],
            excludes: vec![
                "viaje en claro: a Drive o al repo, nunca".into(),
                "la réplica a otras instancias: la zona privada no se replica".into(),
            ],
        },
    ]
}

// / Words that reveal key material (always private area).
const PRIVATE_HINTS: [&str; 16] = [
    "private",
    "privkey",
    "priv_key",
    "secret",
    "nsec",
    "seed",
    "mnemonic",
    "keystore2",
    "pkcs11",
    "token",
    ".key",
    ".p12",
    ".pfx",
    ".jks",
    "auth_key",
    "master_key",
];

// / Words that reveal public material (certificates, CMS, signed PDFs).
const PUBLIC_HINTS: [&str; 10] = [
    "cert", ".cer", ".crt", ".pem", "cms", "signed", "firma", "public", "chain", ".pdf",
];

// / Decide the area of ​​a route.
///
// / **The order matters**: first the private (just in case), then the
/// prefijo `public/` y por último las pistas públicas. Ante la duda, lo
/// sensible va a `private`.
pub fn classify_zone(rel_path: &str) -> Zone {
    let p = rel_path.to_ascii_lowercase();
    if PRIVATE_HINTS.iter().any(|h| p.contains(h)) {
        return Zone::Private;
    }
    if p.starts_with("public/") {
        return Zone::Public;
    }
    if PUBLIC_HINTS.iter().any(|h| p.contains(h)) {
        return Zone::Public;
    }
    Zone::Public
}

// / A pack file with its hash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackItem {
    // / Route within the pack.
    pub rel_path: String,
    // / Level from which it comes.
    pub level: Level,
    // / Zone.
    pub zone: Zone,
    /// Tamaño en bytes.
    pub size_bytes: u64,
    // / SHA-256 of the entire file.
    pub sha256: String,
}

// / A pack plan: what is uploaded, at what level and from what area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackPlan {
    // / Pack level.
    pub level: Level,
    // / The included files (the private ones are already filtered).
    pub items: Vec<PackItem>,
    /// Bytes totales.
    pub total_bytes: u64,
    // / The private ones that have been **excluded** (constant: they are never uploaded).
    pub excluded_private: Vec<String>,
}

impl PackPlan {
    /// `true` si el plan no tiene nada que subir.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

// / Build the pack plan for a level.
///
// / **Hard rule**: private zone files **do not enter** the plan; HE
/// listan en `excluded_private` para que quede constancia. El nivel L3 es
// / private integer: your plan is for encryption, not for uploading in the clear.
pub fn build_pack(level: Level, items: Vec<PackItem>) -> PackPlan {
    let mut included: Vec<PackItem> = Vec::new();
    let mut excluded: Vec<String> = Vec::new();
    for mut it in items {
        // In L3 everything is private by definition.
        if level == Level::L3Credentials {
            it.zone = Zone::Private;
        }
        if it.zone == Zone::Private {
            excluded.push(it.rel_path.clone());
            continue;
        }
        included.push(it);
    }
    let total_bytes = included.iter().map(|i| i.size_bytes).sum();
    PackPlan {
        level,
        items: included,
        total_bytes,
        excluded_private: excluded,
    }
}

// / A piece of a file, with its hash: the unit uploaded to Drive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChunkRef {
    // / File path.
    pub rel_path: String,
    // / Chunk index (0 = first).
    pub index: u32,
    // / Movement within the file.
    pub offset: u64,
    // / Length of the piece.
    pub len: u64,
    // /SHA-256 stub.
    pub sha256: String,
}

// / Calculates the SHA-256 of a piece of the file without loading the entire file into memory.
pub fn chunk_sha256(path: &Path, offset: u64, len: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = fs::File::open(path).ok()?;
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut hasher = Sha256::new();
    let mut remaining = len;
    let mut buf = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let want = std::cmp::min(remaining as usize, buf.len());
        let n = f.read(&mut buf[..want]).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        remaining -= n as u64;
    }
    Some(sha256_hex(&hasher.finalize()))
}

// / Divide the pack into pieces to upload them **by streaming** to Drive.
///
// / Each chunk has its SHA-256 and its offset: none is necessary
// / intermediate local copy (the mobile has 5.9 GB free and the pack is
/// decenas de GB). `source_dir` es el directorio donde viven los ficheros; si
// / a file is missing, the chunk is marked with an empty hash instead of inventing one.
pub fn plan_chunks(plan: &PackPlan, source_dir: &Path, chunk_size: u64) -> Vec<ChunkRef> {
    let mut out: Vec<ChunkRef> = Vec::new();
    if chunk_size == 0 {
        return out;
    }
    for item in &plan.items {
        let full = source_dir.join(&item.rel_path);
        let mut offset: u64 = 0;
        let mut index: u32 = 0;
        loop {
            let len = std::cmp::min(chunk_size, item.size_bytes.saturating_sub(offset));
            if len == 0 {
                break;
            }
            let sha = chunk_sha256(&full, offset, len).unwrap_or_default();
            out.push(ChunkRef {
                rel_path: item.rel_path.clone(),
                index,
                offset,
                len,
                sha256: sha,
            });
            offset += len;
            index += 1;
            if offset >= item.size_bytes {
                break;
            }
        }
    }
    out
}

// / Result of verifying the pack at the destination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DestinationReport {
    // / How many files were combined.
    pub verified: usize,
    // / Those who did not marry: (path, expected, obtained).
    pub mismatched: Vec<(String, String, String)>,
    // / Those that could not be verified (were not at the destination).
    pub missing: Vec<String>,
}

impl DestinationReport {
    /// `true` si todo casó.
    pub fn ok(&self) -> bool {
        self.mismatched.is_empty() && self.missing.is_empty()
    }
}

// / Verify the pack **on the destination** (another instance, another disk, Drive).
///
/// `lookup` recibe la ruta relativa y devuelve el SHA-256 que tiene el
/// destino (o `None` si no está). Es la comprobación que hace falta para
// / to be able to say that the public area is truly replicated.
pub fn verify_at_destination(
    plan: &PackPlan,
    lookup: impl Fn(&str) -> Option<String>,
) -> DestinationReport {
    let mut verified = 0usize;
    let mut mismatched: Vec<(String, String, String)> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for it in &plan.items {
        match lookup(&it.rel_path) {
            None => missing.push(it.rel_path.clone()),
            Some(h) if h.eq_ignore_ascii_case(&it.sha256) => verified += 1,
            Some(h) => mismatched.push((it.rel_path.clone(), it.sha256.clone(), h)),
        }
    }
    DestinationReport {
        verified,
        mismatched,
        missing,
    }
}

// / Summary by level and by zone (for the backup report).
pub fn level_report(plan: &PackPlan) -> serde_json::Value {
    use serde_json::json;
    let public: usize = plan.items.iter().filter(|i| i.zone == Zone::Public).count();
    let private_excluded = plan.excluded_private.len();
    json!({
        "level": plan.level.as_str(),
        "title": plan.level.title(),
        "files": plan.items.len(),
        "bytes": plan.total_bytes,
        "public_files": public,
        "private_excluded": private_excluded,
        "replicable": plan.level != Level::L3Credentials,
        "excluded_private": plan.excluded_private,
    })
}

// ---------------------------------------------------------------------------
// W3 · Browsers: real inventory and copy and sync strategy
// ---------------------------------------------------------------------------

// / A browser engine: decides where the data is and what can be carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrowserEngine {
    /// Chromium (Chrome, Thorium, Edge, Brave…). Perfil en `app_chrome/Default`.
    Chromium,
    /// Gecko (Firefox, Fenix, Iceraven, Fennec, Tor). Perfil en `files/mozilla`.
    Gecko,
    /// Samsung Internet. Perfil en `app_sbrowser/Default`.
    SamsungInternet,
    // / App with WebView but without its own browser profile.
    WebViewOnly,
}

impl BrowserEngine {
    // / Stable name.
    pub fn as_str(&self) -> &'static str {
        match self {
            BrowserEngine::Chromium => "chromium",
            BrowserEngine::Gecko => "gecko",
            BrowserEngine::SamsungInternet => "samsung",
            BrowserEngine::WebViewOnly => "webview",
        }
    }

    /// Rutas dentro de `/data/user/0/<pkg>` donde vive el perfil del motor.
    pub fn profile_paths(&self) -> &'static [&'static str] {
        match self {
            BrowserEngine::Chromium => &[
                "app_chrome/Default/Bookmarks",
                "app_chrome/Default/History",
                "app_chrome/Default/Preferences",
                "app_chrome/Default/Web Data",
                "app_chrome/Local State",
            ],
            BrowserEngine::Gecko => &[
                "files/mozilla/profiles.ini",
                "files/mozilla/<perfil>.default/places.sqlite",
                "files/mozilla/<perfil>.default/cookies.sqlite",
                "files/mozilla/<perfil>.default/formhistory.sqlite",
                "files/mozilla/<perfil>.default/content-prefs.sqlite",
                "files/mozilla/<perfil>.default/cert9.db",
            ],
            BrowserEngine::SamsungInternet => &[
                "app_sbrowser/Default/Bookmarks",
                "app_sbrowser/Default/History",
                "app_sbrowser/Default/Preferences",
                "app_sbrowser/Local State",
            ],
            BrowserEngine::WebViewOnly => &["app_webview/Default/Preferences"],
        }
    }
}

// / What can be taken to another instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Portability {
    // / Bookmarks and history: Unencrypted SQLite/JSON, portable.
    BookmarksHistory,
    // / Profile almost complete, but passwords are tied to the keystore.
    ProfileWithBoundSecrets,
    // / Cache and regenerable data only: **not worth backing up**.
    CacheOnly,
}

impl Portability {
    // / Stable name.
    pub fn as_str(&self) -> &'static str {
        match self {
            Portability::BookmarksHistory => "bookmarks_history",
            Portability::ProfileWithBoundSecrets => "profile_with_bound_secrets",
            Portability::CacheOnly => "cache_only",
        }
    }
}

// / An installed browser and its strategy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserProfile {
    // /Android package.
    pub package: String,
    // / Legible name.
    pub label: String,
    // / Engine.
    pub engine: BrowserEngine,
    // / Native sync available (best way to replicate).
    pub native_sync: Option<String>,
    // / Bookmark export format.
    pub export: Option<String>,
    // / What can be taken to another instance.
    pub portability: Portability,
    // / Routes that are tied to the Android Keystore (not portable).
    pub keystore_bound: Vec<String>,
    // / Honest note about this browser on this device.
    pub note: String,
}

// / **Actual** browsers on this device, measured.
///
// / Inventory of the S21 Ultra (Samsung SM-G998B, Android 14) obtained from
/// resolver table de `dumpsys package` y de las firmas de perfil en
/// `/data/user/0/<pkg>`: los que tienen `app_chrome/Default/Bookmarks`
/// (Chromium), `files/mozilla/` (Gecko) o `app_sbrowser/` (Samsung).
///
/// Los ~500 `app_webview/` que hay en el móvil **no** son navegadores: son
// / the WebView profile of apps that open links. Its mass is almost all cache
// / regenerable and does not enter the plan.
pub fn browser_profiles() -> Vec<BrowserProfile> {
    let chromium_bound = vec![
        "app_chrome/Local State (os_crypt.encrypted_key)".to_string(),
        "app_chrome/Default/Login Data (valores cifrados con la clave del keystore)".to_string(),
        "Cookies (cifrados con la clave del keystore)".to_string(),
    ];
    let gecko_bound = vec![
        "files/mozilla/<perfil>.default/key4.db (clave maestra NSS atada al keystore)".to_string(),
        "files/mozilla/<perfil>.default/logins.json (cifrado NSS)".to_string(),
    ];
    vec![
        BrowserProfile {
            package: "com.android.chrome".into(),
            label: "Chrome".into(),
            engine: BrowserEngine::Chromium,
            native_sync: Some("Google Sync (cuenta de Google)".into()),
            export: Some("HTML".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: chromium_bound.clone(),
            note: "1,2 GB. Los marcadores y el historial son SQLite/JSON planos y \
                   portables; las cookies y las contraseñas están cifradas con la \
                   clave del keystore y no sobreviven a otro dispositivo. La vía \
                   que sí replica es Google Sync."
                .into(),
        },
        BrowserProfile {
            package: "com.chrome.dev".into(),
            label: "Chrome Dev".into(),
            engine: BrowserEngine::Chromium,
            native_sync: Some("Google Sync (perfil de desarrollador)".into()),
            export: Some("HTML".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: chromium_bound.clone(),
            note: "Compilación para desarrolladores, 160 MB.".into(),
        },
        BrowserProfile {
            package: "org.chromium.thorium".into(),
            label: "Thorium".into(),
            engine: BrowserEngine::Chromium,
            native_sync: None,
            export: Some("HTML".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: chromium_bound.clone(),
            note: "274 MB. Sin sincronización nativa: se replica con copia root \
                   del perfil + exportación de marcadores a HTML."
                .into(),
        },
        BrowserProfile {
            package: "com.microsoft.emmx".into(),
            label: "Edge".into(),
            engine: BrowserEngine::Chromium,
            native_sync: Some("Microsoft Edge Sync".into()),
            export: Some("HTML".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: chromium_bound.clone(),
            note: "95 MB. Chromium con su propio perfil en app_chrome/.".into(),
        },
        BrowserProfile {
            package: "org.mozilla.fenix".into(),
            label: "Firefox".into(),
            engine: BrowserEngine::Gecko,
            native_sync: Some(
                "Firefox Sync (cuenta Firefox, cifrado de extremo a \
                               extremo)"
                    .into(),
            ),
            export: Some("HTML / JSON".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: gecko_bound.clone(),
            note: "1,1 GB, el mayor perfil Gecko. **La mejor vía de réplica**: \
                   Firefox Sync cifra de extremo a extremo con la contraseña de la \
                   cuenta, que no es la del keystore, así que los marcadores, \
                   contraseñas e historial SÍ son portables entre dispositivos."
                .into(),
        },
        BrowserProfile {
            package: "io.github.forkmaintainers.iceraven".into(),
            label: "Iceraven".into(),
            engine: BrowserEngine::Gecko,
            native_sync: Some("Firefox Sync (fork de Fenix: comprobar)".into()),
            export: Some("HTML / JSON".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: gecko_bound.clone(),
            note: "2,3 GB: **el mayor bloque de datos de navegador del móvil**. \
                   Fork de Fenix: el perfil es Gecko estándar, así que la copia \
                   root del perfil sirve tal cual."
                .into(),
        },
        BrowserProfile {
            package: "us.spotco.fennec_dos".into(),
            label: "Fennec".into(),
            engine: BrowserEngine::Gecko,
            native_sync: Some("Firefox Sync".into()),
            export: Some("HTML / JSON".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: gecko_bound.clone(),
            note: "24 MB, perfil Gecko clásico.".into(),
        },
        BrowserProfile {
            package: "org.torproject.torbrowser".into(),
            label: "Tor Browser".into(),
            engine: BrowserEngine::Gecko,
            native_sync: None,
            export: Some("HTML".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: gecko_bound.clone(),
            note: "58 MB. **Sin sincronización por diseño** (el estado de Tor es \
                   efímero a propósito): sólo exportación de marcadores a HTML."
                .into(),
        },
        BrowserProfile {
            package: "org.torproject.torbrowser_alpha".into(),
            label: "Tor Browser Alpha".into(),
            engine: BrowserEngine::Gecko,
            native_sync: None,
            export: Some("HTML".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: gecko_bound.clone(),
            note: "88 MB. Canal alpha de Tor, mismo criterio.".into(),
        },
        BrowserProfile {
            package: "com.sec.android.app.sbrowser".into(),
            label: "Samsung Internet".into(),
            engine: BrowserEngine::SamsungInternet,
            native_sync: Some("Samsung Pass / cuenta Samsung".into()),
            export: Some("HTML".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: vec![
                "app_sbrowser/Local State".to_string(),
                "app_sbrowser/Default/Cookies".to_string(),
            ],
            note: "545 MB. El navegador por defecto del móvil.".into(),
        },
        BrowserProfile {
            package: "com.sec.android.app.sbrowser.beta".into(),
            label: "Samsung Internet Beta".into(),
            engine: BrowserEngine::SamsungInternet,
            native_sync: Some("Samsung Pass / cuenta Samsung".into()),
            export: Some("HTML".into()),
            portability: Portability::ProfileWithBoundSecrets,
            keystore_bound: vec![
                "app_sbrowser/Local State".to_string(),
                "app_sbrowser/Default/Cookies".to_string(),
            ],
            note: "214 MB. Canal beta: el perfil es independiente del estable.".into(),
        },
        BrowserProfile {
            package: "com.fixupxer".into(),
            label: "FixupXer".into(),
            engine: BrowserEngine::WebViewOnly,
            native_sync: None,
            export: None,
            portability: Portability::CacheOnly,
            keystore_bound: vec!["app_webview/Default/Cookies".to_string()],
            note: "533 KB. Navegador sobre WebView con bloqueador de anuncios: su \
                   sesión vive en el perfil WebView."
                .into(),
        },
        BrowserProfile {
            package: "com.myAllVideoBrowser".into(),
            label: "MyAllVideoBrowser".into(),
            engine: BrowserEngine::WebViewOnly,
            native_sync: None,
            export: None,
            portability: Portability::CacheOnly,
            keystore_bound: vec!["app_webview/Default/Cookies".to_string()],
            note: "144 MB. App WebView sin sincronización.".into(),
        },
    ]
}

// / Routes that **do not** need to be backed up: they are regenerable cache.
///
// / With 5.9 GB free and more than 20 GB of browser data, copying the cache is
// / the difference between a backup that fits and one that doesn't.
pub fn browser_exclude_paths() -> Vec<&'static str> {
    vec![
        "cache",
        "code_cache",
        "GPUCache",
        "DawnCache",
        "DawnGraphiteCache",
        "DawnWebGPUCache",
        "Service Worker/CacheStorage",
        "Service Worker/ScriptCache",
        "blob_storage",
        "files/mozilla/<perfil>.default/cache2",
        "files/mozilla/<perfil>.default/startupCache",
        "media",
        "Shared Memory",
        "app_webview/Default/Cache",
        "app_webview/Default/Code Cache",
        "app_webview/Default/GPUCache",
    ]
}

// / Copy and synchronization strategy per browser.
///
// / Prioritizes the **native** path (which truly replicates between instances) and only
// / falls into the root copy when there is none.
pub fn browser_sync_strategy(profile: &BrowserProfile) -> Vec<String> {
    let mut steps: Vec<String> = Vec::new();
    match &profile.native_sync {
        Some(sync) => {
            steps.push(format!(
                "1º Sincronización nativa ({}): es la única vía que replica \
                 contraseñas, que están atadas al keystore de este dispositivo.",
                sync
            ));
        }
        None => steps.push(
            "1º No hay sincronización nativa: la réplica tiene que hacerse con \
             copia root del perfil (root ya está en este móvil)."
                .to_string(),
        ),
    }
    steps.push(format!(
        "2º Copia root del perfil ({}) con SHA-256 por fichero: sólo lo portable \
         (marcadores, historial, preferencias), nunca la caché.",
        profile.engine.as_str()
    ));
    if let Some(export) = &profile.export {
        steps.push(format!(
            "3º Export de marcadores a {} como red de seguridad: es portable \
             entre cualquier navegador.",
            export
        ));
    } else {
        steps.push("3º Sin exportación: el perfil WebView no expone marcadores.".to_string());
    }
    steps.push(
        "4º En destino: se comprueba el SHA-256 de cada fichero antes de dar \
         el backup por bueno (sin copia local intermedia)."
            .to_string(),
    );
    if !profile.keystore_bound.is_empty() {
        steps.push(format!(
            "5º NO portable (atado al keystore): {} — se documenta, no se copia.",
            profile.keystore_bound.join(", ")
        ));
    }
    steps
}

// / Browsers that **should not** be supported (cache only) and why.
pub fn browser_backup_exclusions() -> Vec<(String, String)> {
    vec![
        (
            "los ~500 perfiles app_webview/ del móvil".into(),
            "perfil WebView compartido de apps que abren enlaces: casi todo es \
             caché regenerable. Respalden lo que importa (ficheros del usuario), \
             no el perfil WebView completo"
                .into(),
        ),
        (
            "cache/, code_cache/, GPUCache/, Service Worker/CacheStorage".into(),
            "regenerable: son bytes que la app vuelve a descargar".into(),
        ),
        (
            "cookies y contraseñas cifradas con clave del keystore".into(),
            "no son portables: el keystore no sale del dispositivo. Se copian \
             dentro de la zona privada cifrada, o no se copian"
                .into(),
        ),
    ]
}

# [cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmpdir(tag: &str) -> String {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "md_backupfull_{}_{}_{}",
            tag,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&p).unwrap();
        p.to_string_lossy().to_string()
    }

    # [test]
    fn inventory_detecta_whatsapp_y_marca_keystore() {
        let dir = tmpdir("wa");
        let dbdir = format!("{}/com.whatsapp/databases", dir);
        fs::create_dir_all(&dbdir).unwrap();
        fs::write(format!("{}/msgstore.db", dbdir), b"SQLite format 3\0fake").unwrap();

        let items = inventory(&dir);
        let wa = items
            .iter()
            .find(|i| i.source == "whatsapp")
            .expect("whatsapp");
        assert_eq!(wa.status, STATUS_ENCRYPTED_KEYSTORE);
        assert!(wa.encrypted);
        assert!(wa.notes.contains("Keystore"));
        assert_eq!(wa.bytes, b"SQLite format 3\0fake".len() as u64);
        assert_eq!(wa.sha256.len(), 64);
        let _ = fs::remove_dir_all(&dir);
    }

    # [test]
    fn inventory_marca_como_ausentes_las_fuentes_no_encontradas() {
        let dir = tmpdir("vacio");
        let items = inventory(&dir);
        assert!(items
            .iter()
            .any(|i| i.source == "signal" && i.status == STATUS_NOT_PRESENT));
        assert!(items
            .iter()
            .any(|i| i.source == "nostr" && i.status == STATUS_NOT_PRESENT));
        // All states must be within the canonical set.
        for it in &items {
            assert!(matches!(
                it.status.as_str(),
                STATUS_EXPORTABLE
                    | STATUS_ENCRYPTED_KEYSTORE
                    | STATUS_NEEDS_HOOK
                    | STATUS_NOT_PRESENT
            ));
        }
        let _ = fs::remove_dir_all(&dir);
    }

    # [test]
    fn inventory_incluye_el_subdirectorio_backup() {
        let dir = tmpdir("bdir");
        let bdir = format!("{}/{}", dir, BACKUP_SUBDIR);
        fs::create_dir_all(&bdir).unwrap();
        fs::write(format!("{}/sms_export.json", bdir), b"[]").unwrap();
        let items = inventory(&dir);
        let sms = items.iter().find(|i| i.source == "sms").expect("sms");
        assert_eq!(sms.status, STATUS_EXPORTABLE);
        assert!(sms.path.contains(BACKUP_SUBDIR));
        // The file must not appear duplicated.
        assert_eq!(items.iter().filter(|i| i.source == "sms").count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    # [test]
    fn status_of_deriva_cuando_el_estado_no_es_canonico() {
        let mut item = BackupItem {
            id: "x".into(),
            source: "whatsapp".into(),
            path: "/data/data/com.whatsapp/databases/msgstore.db".into(),
            bytes: 10,
            sha256: String::new(),
            encrypted: true,
            status: "inventado".into(),
            notes: String::new(),
        };
        assert_eq!(status_of(&item), STATUS_ENCRYPTED_KEYSTORE);
        // If the state is canonical, the explicit one is sent.
        item.status = STATUS_NOT_PRESENT.to_string();
        assert_eq!(status_of(&item), STATUS_NOT_PRESENT);
    }

    # [test]
    fn classify_distingue_tdata_de_los_db_planos() {
        let (_s, enc, st, _n) = classify("/data/data/org.telegram.messenger/files/tdata/D877");
        assert!(enc);
        assert_eq!(st, STATUS_ENCRYPTED_KEYSTORE);

        let (_s, enc, st, _n) = classify("/data/data/org.telegram.messenger/cache/db.sqlite");
        assert!(!enc);
        assert_eq!(st, STATUS_EXPORTABLE);
    }

    // --- W3 · levels, zones and pack plan ---------------------------------

    fn item(rel: &str, bytes: u64) -> PackItem {
        PackItem {
            rel_path: rel.to_string(),
            level: Level::L2UserData,
            zone: classify_zone(rel),
            size_bytes: bytes,
            sha256: sha256_hex(rel.as_bytes()),
        }
    }

    # [test]
    fn la_zona_privada_manda_sobre_la_publica() {
        // A key inside a "public/" path is still private.
        assert_eq!(classify_zone("public/privkey.pem"), Zone::Private);
        assert_eq!(classify_zone("keys/pkcs11.token"), Zone::Private);
        assert_eq!(classify_zone("public/cert-chain.pem"), Zone::Public);
        assert_eq!(classify_zone("public/firma.pdf"), Zone::Public);
        assert_eq!(classify_zone("dcim/IMG_0001.jpg"), Zone::Public);
    }

    # [test]
    fn el_plan_excluye_lo_privado_y_lo_deja_constancia() {
        let plan = build_pack(
            Level::L2UserData,
            vec![
                item("dcim/foto.jpg", 100),
                item("keys/maestro.key", 10),
                item("public/cert.pem", 20),
            ],
        );
        assert_eq!(plan.items.len(), 2);
        assert!(plan.items.iter().all(|i| i.zone == Zone::Public));
        assert_eq!(plan.excluded_private, vec!["keys/maestro.key".to_string()]);
        assert_eq!(plan.total_bytes, 120);
    }

    # [test]
    fn el_nivel_l3_es_privado_entero() {
        let plan = build_pack(
            Level::L3Credentials,
            vec![item("token.json", 5), item("public/cert.pem", 5)],
        );
        assert!(plan.items.is_empty());
        assert_eq!(plan.excluded_private.len(), 2);
        assert!(!level_report(&plan)["replicable"].as_bool().unwrap());
    }

    # [test]
    fn los_cuatro_niveles_declaran_incluye_y_excluye() {
        let specs = level_specs();
        assert_eq!(specs.len(), 4);
        assert_eq!(specs[0].level, Level::L0Volatile);
        assert_eq!(specs[3].level, Level::L3Credentials);
        assert_eq!(specs[3].zone, Zone::Private);
        // L1 has to declare the 7 partitions of the world safe and that
        // those in the dump do not exist.
        let l1 = specs.iter().find(|s| s.level == Level::L1Rom).unwrap();
        let txt = l1.includes.join(" ");
        for p in EFS_SAFE_WORLD.iter() {
            assert!(txt.contains(p), "falta {}", p);
        }
        assert!(l1.excludes.join(" ").contains("vbmeta_vendor"));
    }

    # [test]
    fn las_particiones_inexistentes_no_se_inventan() {
        for p in EFS_NON_EXISTENT.iter() {
            assert!(
                !EFS_SAFE_WORLD.contains(p),
                "{} no existe en este firmware",
                p
            );
        }
        assert_eq!(EFS_SAFE_WORLD.len(), 7);
    }

    # [test]
    fn lo_no_recuperable_se_declara_con_motivo_y_rescate() {
        let nr = not_recoverable();
        assert!(nr.len() >= 4);
        assert!(nr
            .iter()
            .all(|n| !n.what.is_empty() && !n.reason.is_empty()));
        assert!(nr
            .iter()
            .any(|n| n.what.contains("keystore2") || n.what.contains("Keystore")));
        // The irrecoverable must explain what is saved.
        assert!(nr.iter().all(|n| !n.salvage.is_empty()));
    }

    # [test]
    fn el_plan_de_chunks_divide_sin_copia_local() {
        let dir = tmpdir("chunks");
        // NON-uniform data: with a uniform file the first two pieces
        // they would have the same hash and the check would not distinguish anything.
        let datos: Vec<u8> = (0..2500).map(|i| (i % 251) as u8).collect();
        fs::write(format!("{}/datos.bin", dir), &datos).unwrap();
        let plan = build_pack(
            Level::L2UserData,
            vec![PackItem {
                rel_path: "datos.bin".into(),
                level: Level::L2UserData,
                zone: Zone::Public,
                size_bytes: 2500,
                sha256: sha256_file(Path::new(&format!("{}/datos.bin", dir))).unwrap(),
            }],
        );
        let chunks = plan_chunks(&plan, Path::new(&dir), 1000);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].offset, 0);
        assert_eq!(chunks[0].len, 1000);
        assert_eq!(chunks[2].len, 500);
        // Each piece has its hash and are different.
        assert_eq!(chunks[0].sha256.len(), 64);
        assert_ne!(chunks[0].sha256, chunks[1].sha256);
        // The last piece must match the end of the file.
        assert_eq!(
            chunk_sha256(Path::new(&format!("{}/datos.bin", dir)), 2000, 500).unwrap(),
            chunks[2].sha256
        );
        let _ = fs::remove_dir_all(&dir);
    }

    # [test]
    fn verificar_en_el_destino_detecta_que_no_casa() {
        let plan = build_pack(
            Level::L2UserData,
            vec![item("a.txt", 1), item("b.txt", 1), item("c.txt", 1)],
        );
        let lookup = |rel: &str| -> Option<String> {
            match rel {
                "a.txt" => Some(plan.items[0].sha256.clone()),
                "b.txt" => Some("0".repeat(64)),
                _ => None,
            }
        };
        let rep = verify_at_destination(&plan, &lookup);
        assert_eq!(rep.verified, 1);
        assert_eq!(rep.mismatched.len(), 1);
        assert_eq!(rep.missing, vec!["c.txt".to_string()]);
        assert!(!rep.ok());
    }

    // --- W3 · navegadores ----------------------------------------------------

    # [test]
    fn el_inventario_de_navegadores_cubre_los_cuatro_motores() {
        let b = browser_profiles();
        assert!(b.len() >= 12, "el móvil tiene más de 12 navegadores reales");
        let motores: Vec<&str> = b.iter().map(|x| x.engine.as_str()).collect();
        assert!(motores.contains(&"chromium"));
        assert!(motores.contains(&"gecko"));
        assert!(motores.contains(&"samsung"));
        assert!(motores.contains(&"webview"));
        // Those that the user really has.
        for p in [
            "com.android.chrome",
            "org.chromium.thorium",
            "org.mozilla.fenix",
            "io.github.forkmaintainers.iceraven",
            "org.torproject.torbrowser",
            "com.sec.android.app.sbrowser",
        ] {
            assert!(b.iter().any(|x| x.package == p), "falta el navegador {}", p);
        }
    }

    # [test]
    fn la_sincronizacion_nativa_tiene_prioridad_sobre_la_copia_root() {
        let b = browser_profiles();
        let firefox = b.iter().find(|x| x.package == "org.mozilla.fenix").unwrap();
        let pasos = browser_sync_strategy(firefox);
        assert!(pasos.len() >= 4);
        assert!(pasos[0].contains("Firefox Sync"));

        // Thorium and Tor do not have it: the strategy says that you have to copy.
        for pkg in ["org.chromium.thorium", "org.torproject.torbrowser"] {
            let p = b.iter().find(|x| x.package == pkg).unwrap();
            let pasos = browser_sync_strategy(p);
            assert!(
                pasos[0].contains("copia root"),
                "{} debería indicar la copia root: {:?}",
                pkg,
                pasos[0]
            );
        }
    }

    # [test]
    fn la_cache_y_lo_atado_al_keystore_quedan_fuera_del_plan() {
        let exc = browser_exclude_paths();
        assert!(exc.iter().any(|p| p.contains("cache")));
        assert!(exc.iter().any(|p| p.contains("GPUCache")));
        assert!(exc.iter().any(|p| p.contains("CacheStorage")));

        let exclusiones = browser_backup_exclusions();
        assert!(exclusiones.iter().any(|(q, _)| q.contains("app_webview")));
        assert!(exclusiones.iter().any(|(_, r)| r.contains("keystore")));
    }

    # [test]
    fn el_motor_de_claves_entra_en_el_plan_pero_sus_datos_no() {
        let p = keystore2_plan();
        assert_eq!(p.engine_path, "/system/bin/keystore2");
        assert_eq!(p.engine_sha256.len(), 64);
        assert!(!p.data_portable, "los datos de claves nunca salen");
        assert!(p.note.contains("TEE"));
        // And it has to be declared at the L1 level.
        let l1 = level_specs()
            .into_iter()
            .find(|s| s.level == Level::L1Rom)
            .unwrap();
        assert!(l1.includes.join(" ").contains("keystore2"));
    }

    # [test]
    fn el_perfil_de_cada_motor_apunta_a_sus_rutas_reales() {
        let chromium = BrowserEngine::Chromium.profile_paths();
        assert!(chromium.contains(&"app_chrome/Default/Bookmarks"));
        let gecko = BrowserEngine::Gecko.profile_paths();
        assert!(gecko.iter().any(|p| p.contains("places.sqlite")));
        let samsung = BrowserEngine::SamsungInternet.profile_paths();
        assert!(samsung.iter().any(|p| p.contains("app_sbrowser")));
    }
}
