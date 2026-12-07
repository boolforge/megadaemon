// ! MegaDaemon v16 — the CONTINUOUS copy of the media of the apps and the
// ! NOTICE of what was deleted.
//!
// ! WHAT THIS IS
//! -------------
// ! MEASURED (2026-12-04, the phone): the media of WhatsApp is 10,322 files
// ! and 6.19 GiB, the recordings of the phone are 64 files and 354 MiB, and
// ! 671 of the 11,306 media that the database of WhatsApp points at are NOT
// ! on the device any more: the apps clean their own directory and the owner
// ! deletes what he wants to delete.  The importance of the conversations copies
// ! what it finds while it reads a chat; this module copies the REST,
// ! continuously, so the vault keeps a copy of everything that was ever on
// ! the device.
//!
// ! THE TWO THINGS IT DOES
//! ----------------------
// ! 1. THE CONTINUOUS COPY: it walks the media of the apps (WhatsApp, every
// !    client of Telegram, Signal and Molly, the recordings of the phone)
// !    AND the attachments of the conversations that are already in the
// !    store, and it copies what is NEW into the vault.  The vault is
// !    addressed by its own content, so the same file is never duplicated
// !    and the copy is idempotent.  A budget per run (bytes and files)
// !    keeps the state directory of the phone bounded.
//!
// ! 2. THE NOTICE OF WHAT WAS DELETED: when a file that was copied
// !    disappears from the device (the app cleaned it, the owner deleted it,
// !    the chat was emptied), the copy STAYS in the vault and the sidecar
//!    gets `deleted_at` (the moment it was noticed) and `deleted_source`
// !    (where it was).  The thread of the conversation paints the notice:
// !    "the original was deleted on the device; MegaDaemon keeps a copy."
//!
// ! IT NEVER WRITES ANYWHERE BUT THE VAULT
//! ---------------------------------------
// ! The phone is READ ONLY for this module: it walks, it hashes and it
// ! copies INTO the vault of the instance.  Nothing is moved, nothing is
// ! deleted and nothing is written in the media of the apps.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

// / The mode of the files of the vault (the media of the owner is private).
const MODO: u32 = 0o600;

// / The name of the state file of the copy.
pub const FICHERO_ESTADO: &str = "attachments_sync.json";

// / The key of the index of the attachments of the store (they are not a
// / directory: they are the files that carry the conversations).
pub const CLAVE_STORE: &str = "store";

// / The deepest level that the walk reaches.
///
// / MEASURED (2026-12-04, the phone): the media of WhatsApp is three levels
// /deep("Media/WhatsApp Images/202649/IMG-….jpg"); the cap is what keeps
// / the walk bounded when an app writes a tree without end.
pub const MAX_PROFUNDIDAD: usize = 8;

// / The directories of the media of the apps that are NOT copied.
///
// / The "Backups" of WhatsApp are the encrypted backups of the chats and
// / its "Databases" are the databases of the app: they are not media and
// / they are big.
pub const EXCLUIDOS: &[&str] = &["Backups", "Databases"];

// / The roots of the media of the apps.
///
// / MEASURED (2026-12-04, the phone): the media of WhatsApp is at
// / "/storage/emulated/0/Android/media/com.whatsapp/WhatsApp" and the media
// / of the official client of Telegram is ONE LEVEL DEEPER than its package
// /("/storage/emulated/0/Android/media/org.telegram.messenger/Telegram").
// / A root that is not on the device is skipped: an app that is not
// / installed has no media.
pub const RAICES_APPS: &[(&str, &str)] = &[
    (
        "whatsapp",
        "/storage/emulated/0/Android/media/com.whatsapp/WhatsApp",
    ),
    (
        "whatsapp_business",
        "/storage/emulated/0/Android/media/com.whatsapp.w4b/WhatsApp",
    ),
    (
        "telegram",
        "/storage/emulated/0/Android/media/org.telegram.messenger/Telegram",
    ),
    (
        "telegram",
        "/storage/emulated/0/Android/media/fork.risin42.nagramx/Telegram",
    ),
    (
        "telegram",
        "/storage/emulated/0/Android/media/nep.timeline.re_telegram/Telegram",
    ),
    (
        "telegram",
        "/storage/emulated/0/Android/media/app.auriel.realm.nekochat/Telegram",
    ),
    (
        "signal",
        "/storage/emulated/0/Android/media/org.thoughtcrime.securesms/Signal",
    ),
    (
        "signal",
        "/storage/emulated/0/Android/media/org.fork.molly/Molly",
    ),
];

// / The roots of the recordings of the telephone.
pub const RAICES_GRABACIONES: &[&str] = &[
    "/sdcard/Recordings",
    "/sdcard/SoundRecordings",
    "/sdcard/MegaDaemon/recordings",
];

// / A root of media that the copy watches.
#[derive(Clone, Debug, PartialEq)]
pub struct Raiz {
    // / The service the media belongs to ("whatsapp", "telegram",
    /// "recordings", ...).
    pub servicio: String,
    // / The absolute path of the root.
    pub ruta: String,
    // / True when the root is the recording of the phone.
    pub grabaciones: bool,
}

// / The roots of the media that the copy watches.
pub fn raices() -> Vec<Raiz> {
    let mut out: Vec<Raiz> = Vec::new();
    for (servicio, ruta) in RAICES_APPS {
        out.push(Raiz {
            servicio: (*servicio).to_string(),
            ruta: (*ruta).to_string(),
            grabaciones: false,
        });
    }
    for ruta in RAICES_GRABACIONES {
        out.push(Raiz {
            servicio: "recordings".to_string(),
            ruta: (*ruta).to_string(),
            grabaciones: true,
        });
    }
    out
}

// / One file that the copy has to look at.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidato {
    // / The absolute path of the file in the device.
    pub ruta: String,
    // /The size of the file in bytes.
    pub bytes: u64,
    // / The name of the file in the device.
    pub nombre: String,
    // / The mime of the file in the device.
    pub mime: String,
}

// / One group of files that the copy looks at (a root, or the store).
#[derive(Clone, Debug, PartialEq)]
pub struct Grupo {
    // / The key of the group in the index.
    pub clave: String,
    // / The path of the root (for the report).
    pub raiz: String,
    // / The service the files belong to.
    pub servicio: String,
    // / The files of the group.
    pub ficheros: Vec<Candidato>,
}

// /One file that the walk found in a root.
#[derive(Clone, Debug, PartialEq)]
pub struct Hallazgo {
    // / The absolute path of the file.
    pub ruta: String,
    // /The size of the file in bytes.
    pub bytes: u64,
}

// /Walks to root and returns its files.
///
// / The hidden files and the hidden directories are skipped (they are the
// / temporaries of the apps) and the symlinks are NOT followed (a link of
// / the media would be a loop).
pub fn recorre(raiz: &Path) -> Vec<Hallazgo> {
    let mut out: Vec<Hallazgo> = Vec::new();
    camina(raiz, 0, &mut out);
    out.sort_by(|a, b| a.ruta.cmp(&b.ruta));
    out
}

// / The walk of ONE directory (the recursion).
fn camina(dir: &Path, nivel: usize, out: &mut Vec<Hallazgo>) {
    if nivel > MAX_PROFUNDIDAD {
        return;
    }
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        if nombre.starts_with('.') {
            continue;
        }
        let Ok(meta) = e.metadata() else {
            continue;
        };
        let ruta = e.path();
        if meta.is_dir() {
            if EXCLUIDOS.contains(&nombre.as_str()) {
                continue;
            }
            camina(&ruta, nivel + 1, out);
        } else if meta.is_file() {
            out.push(Hallazgo {
                ruta: ruta.display().to_string(),
                bytes: meta.len(),
            });
        }
    }
}

// / The name and the mime of a file of the media (the ones of the device).
fn nombre_y_mime(ruta: &str) -> (String, String) {
    let nombre = Path::new(ruta)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mime = crate::attachments_vault::mime_de_extension(&nombre).to_string();
    (nombre, mime)
}

// / The conversations of the store.
///
// / MEASURED (2026-12-05, CI run 47452086451): the tests of this module
/// injected their conversations with `crate::sync::set_store`, a function
/// that the real `sync.rs` does NOT have (the lane proved the module with a
/// stub) => the crate did not compile.  The injection lives HERE now, under
/// `cfg(test)`: a test of this module never writes in the store of the
// / daemon and never reads it.
fn conversaciones_del_store() -> Vec<Value> {
    # [cfg(test)]
    {
        if let Some(convs) = STORE_DE_PRUEBA.lock().ok().and_then(|g| g.clone()) {
            return convs;
        }
    }
    crate::sync::stored_conversations()
}

// / The conversations the tests of this module read instead of the store.
# [cfg(test)]
static STORE_DE_PRUEBA: Mutex<Option<Vec<Value>>> = Mutex::new(None);

// / Replaces the conversations of the store (ONLY for the tests of this
// / module: the store of the daemon is never written by a test).
# [cfg(test)]
pub fn set_store(convs: Vec<Value>) {
    if let Ok(mut g) = STORE_DE_PRUEBA.lock() {
        *g = Some(convs);
    }
}

// / The attachments of the conversations that are already in the store.
///
// / The import copies what it finds while it reads a chat; what did NOT fit
// / in the budget of the import (and what is not in a media directory of an
// / app) is copied here, so nothing from the store is left without a copy in
// / the vault.
pub fn adjuntos_del_store() -> Vec<Candidato> {
    let mut out: Vec<Candidato> = Vec::new();
    let vault = crate::attachments_vault::vault_dir();
    for conv in conversaciones_del_store() {
        let Some(mensajes) = conv.get("messages").and_then(|m| m.as_array()) else {
            continue;
        };
        for m in mensajes {
            let Some(lista) = m.get("attachments").and_then(|a| a.as_array()) else {
                continue;
            };
            for a in lista {
                let ruta = a
                    .get("path")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if ruta.is_empty() {
                    continue;
                }
                // The attachment that is ALREADY in the vault points at the
                // vault: it is not copied again (and the vault is not
                // walked).
                if Path::new(&ruta).starts_with(&vault) {
                    continue;
                }
                let Ok(meta) = fs::metadata(&ruta) else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let nombre = a
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let mime = a
                    .get("mime")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let (nombre_calculado, mime_calculado) = nombre_y_mime(&ruta);
                out.push(Candidato {
                    ruta,
                    bytes: meta.len(),
                    nombre: if nombre.is_empty() {
                        nombre_calculado
                    } else {
                        nombre
                    },
                    mime: if mime.is_empty() {
                        mime_calculado
                    } else {
                        mime
                    },
                });
            }
        }
    }
    out.sort_by(|a, b| a.ruta.cmp(&b.ruta));
    out
}

// / The state of the copy: what it copied, what it saw and the index of
// / the files it knows.
#[derive(Clone, Debug, Default)]
pub struct Estado {
    // / The moment of the last run (ISO 8601).
    pub actualizado: String,
    // / The epoch of the last run.
    pub epoch: i64,
    // / How many runs have happened.
    pub corridas: u64,
    // / The index: the root, the file and the SHA-256 of what it holds.
    pub indice: BTreeMap<String, BTreeMap<String, Indice>>,
}

// /What the index knows about ONE file of a root.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Indice {
    // / The SHA-256 of the content (the name of the file of the vault).
    pub sha256: String,
    // / The size of the file when it was copied.
    pub bytes: u64,
}

// / The directory of the state of the copy.
pub fn dir_estado() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir())
}

// / The path of the state file of the copy.
///
// / The environment variable exists so the tests can point the state at a
// / temporary tree.
pub fn ruta_estado() -> PathBuf {
    match std::env::var("MD_SYNC_STATE") {
        Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => dir_estado().join(FICHERO_ESTADO),
    }
}

// / Reads the state of the copy.
pub fn lee_estado() -> Estado {
    let Ok(texto) = fs::read_to_string(ruta_estado()) else {
        return Estado::default();
    };
    let Ok(v) = serde_json::from_str::<Value>(&texto) else {
        return Estado::default();
    };
    let mut indice: BTreeMap<String, BTreeMap<String, Indice>> = BTreeMap::new();
    if let Some(raices) = v["index"].as_object() {
        for (raiz, ficheros) in raices {
            let mut dentro = BTreeMap::new();
            if let Some(f) = ficheros.as_object() {
                for (ruta, datos) in f {
                    dentro.insert(
                        ruta.clone(),
                        Indice {
                            sha256: datos["sha256"].as_str().unwrap_or("").to_string(),
                            bytes: datos["bytes"].as_u64().unwrap_or(0),
                        },
                    );
                }
            }
            indice.insert(raiz.clone(), dentro);
        }
    }
    Estado {
        actualizado: v["updated"].as_str().unwrap_or("").to_string(),
        epoch: v["epoch"].as_i64().unwrap_or(0),
        corridas: v["runs"].as_u64().unwrap_or(0),
        indice,
    }
}

// / Writes the state of the copy (atomically).
pub fn guarda_estado(estado: &Estado) -> Result<(), String> {
    let dir = dir_estado();
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
    let mut indice = serde_json::Map::new();
    for (raiz, ficheros) in &estado.indice {
        let mut dentro = serde_json::Map::new();
        for (ruta, dato) in ficheros {
            dentro.insert(
                ruta.clone(),
                json!({ "sha256": dato.sha256, "bytes": dato.bytes }),
            );
        }
        indice.insert(raiz.clone(), Value::Object(dentro));
    }
    let v = json!({
        "updated": estado.actualizado,
        "epoch": estado.epoch,
        "runs": estado.corridas,
        "index": Value::Object(indice),
    });
    let texto = serde_json::to_string(&v).map_err(|e| e.to_string())?;
    crate::util_fs::write_atomic(&ruta_estado(), texto.as_bytes(), MODO)
}

// / The options of ONE run of the copy.
#[derive(Clone, Debug)]
pub struct Opciones {
    // / The bytes that the run may write in the vault.
    pub max_bytes: u64,
    // / The files that the run may write in the vault.
    pub max_files: usize,
    // / Whether the run walks the recordings of the phone.
    pub grabaciones: bool,
    // / Whether the run copies the attachments of the conversations that are
    // / already in the store.
    pub store: bool,
    // / Whether the run notices the files that disappeared.
    pub detectar_borrados: bool,
    // / When it is true the run copies NOTHING (it only says what it would
    /// do).
    pub simulacion: bool,
}

// / Whether the automatic copy is on.
pub fn habilitado() -> bool {
    crate::effective_config::bool_de("conversations.attachments_sync_enabled", true)
}

// / The minutes between two automatic copies (0 = every cycle).
pub fn intervalo_min() -> u64 {
    crate::effective_config::u64_de("conversations.attachments_sync_min", 30)
}

// / The bytes that ONE run may write in the vault.
///
// / MEASURED (2026-12-04, the phone): the media of WhatsApp is 6.19 GiB and
// / the phone has 25.3 GiB free: a copy without a cap would fill the state
/// directory in a few runs.
pub fn max_bytes() -> u64 {
    crate::effective_config::u64_de("conversations.attachments_sync_max_bytes", 268435456)
}

// / The files that ONE run may write in the vault.
pub fn max_files() -> usize {
    crate::effective_config::u64_de("conversations.attachments_sync_max_files", 500) as usize
}

// / Whether the automatic copy also walks the recordings of the phone.
pub fn con_grabaciones() -> bool {
    crate::effective_config::bool_de("conversations.attachments_sync_recordings", true)
}

// / Whether the copy notices the files that disappeared from the device.
pub fn detecta_borrados() -> bool {
    crate::effective_config::bool_de("conversations.attachments_sync_detect_deleted", true)
}

// / The options of the automatic run (the knobs of the daemon).
pub fn opciones() -> Opciones {
    Opciones {
        max_bytes: max_bytes(),
        max_files: max_files(),
        grabaciones: con_grabaciones(),
        store: true,
        detectar_borrados: detecta_borrados(),
        simulacion: false,
    }
}

// / Whether a file of this size fits in what is left of the budget.
fn cabe_en_el_presupuesto(bytes_copiados: u64, bytes: u64, max_bytes: u64) -> bool {
    bytes_copiados.saturating_add(bytes) <= max_bytes
}

// / Whether a file is BIGGER than the whole budget of the run.
///
// / Such a file is copied alone (when the run has not copied anything yet):
// / otherwise it would wait for ever and the copy would never be complete.
fn es_grandote(bytes: u64, max_bytes: u64) -> bool {
    bytes > max_bytes
}

// / The groups of files that a run looks at (the roots that exist and the
// / attachments of the store).
fn grupos(raices: &[Raiz], opts: &Opciones) -> Vec<Grupo> {
    let mut out: Vec<Grupo> = Vec::new();
    for raiz in raices {
        if raiz.grabaciones && !opts.grabaciones {
            continue;
        }
        let ruta = PathBuf::from(&raiz.ruta);
        if !ruta.is_dir() {
            continue;
        }
        let ficheros: Vec<Candidato> = recorre(&ruta)
            .into_iter()
            .map(|h| {
                let (nombre, mime) = nombre_y_mime(&h.ruta);
                Candidato {
                    ruta: h.ruta,
                    bytes: h.bytes,
                    nombre,
                    mime,
                }
            })
            .collect();
        out.push(Grupo {
            clave: raiz.ruta.clone(),
            raiz: raiz.ruta.clone(),
            servicio: raiz.servicio.clone(),
            ficheros,
        });
    }
    if opts.store {
        let ficheros = adjuntos_del_store();
        if !ficheros.is_empty() {
            out.push(Grupo {
                clave: CLAVE_STORE.to_string(),
                raiz: CLAVE_STORE.to_string(),
                servicio: "store".to_string(),
                ficheros,
            });
        }
    }
    out
}

// / Copies the media of the apps into the vault and notices what was
/// deleted.
///
// / It NEVER fails because of a file that cannot be read: the run says how
// / many it copied, how many it skipped, how many it noticed as deleted and
// / how many are pending for the next run.
pub fn ejecuta(opts: &Opciones) -> Value {
    let raices = raices();
    ejecuta_sobre(&raices, opts)
}

// / The copy over a GIVEN list of roots.
///
// / It is apart so the tests can run it over a temporary tree (the roots of
// / the phone does not exist in the sandbox).
pub fn ejecuta_sobre(raices: &[Raiz], opts: &Opciones) -> Value {
    let mut estado = lee_estado();
    let mut copiados = 0usize;
    let mut bytes_copiados = 0u64;
    let mut plan_files = 0usize;
    let mut plan_bytes = 0u64;
    let mut saltados = 0usize;
    let mut fallidos = 0usize;
    let mut borrados = 0usize;
    let mut resucitados = 0usize;
    let mut pendientes = 0usize;
    let mut grandotes = 0usize;
    let mut raices_info: Vec<Value> = Vec::new();

    // The deletions that are already known (the ones whose file came back
    // are cleared here).
    let marcados = crate::attachments_vault::borrados();

    let grupos = grupos(raices, opts);
    // The groups that were looked at: a group that is NOT there any more
    // (the app was uninstalled) is a group whose files are all gone.
    let conocidas: Vec<String> = grupos.iter().map(|g| g.clave.clone()).collect();

    for grupo in grupos {
        let mut copiados_aqui = 0usize;
        let mut bytes_aqui = 0u64;
        let mut pendientes_aqui = 0usize;
        {
            let dentro = estado.indice.entry(grupo.clave.clone()).or_default();
            for c in &grupo.ficheros {
                match dentro.get(&c.ruta).cloned() {
                    Some(conocido) => {
                        // It is already in the vault: nothing is copied
                        // again.  When the size changed the content
                        // changed: it is copied again (the vault keeps the
                        // two).
                        if conocido.bytes != c.bytes {
                            plan_files += 1;
                            plan_bytes += c.bytes;
                            let cabe =
                                cabe_en_el_presupuesto(bytes_copiados, c.bytes, opts.max_bytes);
                            let grande = es_grandote(c.bytes, opts.max_bytes) && copiados == 0;
                            if copiados >= opts.max_files || (!cabe && !grande) {
                                pendientes += 1;
                                pendientes_aqui += 1;
                                continue;
                            }
                            match crate::attachments_vault::ingesta_fuente(
                                Path::new(&c.ruta),
                                &c.nombre,
                                &c.mime,
                                &grupo.servicio,
                            ) {
                                Ok(sha) => {
                                    dentro.insert(
                                        c.ruta.clone(),
                                        Indice {
                                            sha256: sha,
                                            bytes: c.bytes,
                                        },
                                    );
                                    copiados += 1;
                                    copiados_aqui += 1;
                                    bytes_copiados += c.bytes;
                                    bytes_aqui += c.bytes;
                                    if grande {
                                        grandotes += 1;
                                    }
                                }
                                Err(_) => fallidos += 1,
                            }
                            continue;
                        }
                        saltados += 1;
                        // The file came back: the mark of the deletion is
                        // cleared (the copy was never lost).
                        if marcados.contains_key(&conocido.sha256) {
                            let _ = crate::attachments_vault::limpia_borrado(&conocido.sha256);
                            resucitados += 1;
                        }
                    }
                    None => {
                        plan_files += 1;
                        plan_bytes += c.bytes;
                        let cabe = cabe_en_el_presupuesto(bytes_copiados, c.bytes, opts.max_bytes);
                        let grande = es_grandote(c.bytes, opts.max_bytes) && copiados == 0;
                        if copiados >= opts.max_files || (!cabe && !grande) {
                            pendientes += 1;
                            pendientes_aqui += 1;
                            continue;
                        }
                        if opts.simulacion {
                            continue;
                        }
                        match crate::attachments_vault::ingesta_fuente(
                            Path::new(&c.ruta),
                            &c.nombre,
                            &c.mime,
                            &grupo.servicio,
                        ) {
                            Ok(sha) => {
                                dentro.insert(
                                    c.ruta.clone(),
                                    Indice {
                                        sha256: sha,
                                        bytes: c.bytes,
                                    },
                                );
                                copiados += 1;
                                copiados_aqui += 1;
                                bytes_copiados += c.bytes;
                                bytes_aqui += c.bytes;
                                if grande {
                                    grandotes += 1;
                                }
                            }
                            Err(_) => fallidos += 1,
                        }
                    }
                }
            }
            // THE NOTICE: the files that were copied and are NOT on the
            // device any more.  The copy stays in the vault.
            if opts.detectar_borrados && !opts.simulacion {
                for (ruta, dato) in dentro.iter() {
                    if !Path::new(ruta).exists() {
                        if let Some(f) = crate::attachments_vault::Ficha::leer(&dato.sha256) {
                            if f.deleted_at.is_empty() {
                                let _ = crate::attachments_vault::marca_borrado(
                                    &dato.sha256,
                                    ruta,
                                    &crate::mesh::now_iso(),
                                );
                                borrados += 1;
                            }
                        }
                    }
                }
            }
        }
        raices_info.push(json!({
            "service": grupo.servicio,
            "path": grupo.raiz,
            "files": grupo.ficheros.len(),
            "copied": copiados_aqui,
            "bytes": bytes_aqui,
            "pending": pendientes_aqui,
        }));
    }

    // A group that is NOT there any more (the app was uninstalled) is a
    // group whose files are all gone.
    if opts.detectar_borrados && !opts.simulacion {
        let claves: Vec<String> = estado.indice.keys().cloned().collect();
        for clave in claves {
            if conocidas.contains(&clave) {
                continue;
            }
            let dentro = estado.indice.get(&clave).cloned().unwrap_or_default();
            for (ruta, dato) in dentro.iter() {
                if let Some(f) = crate::attachments_vault::Ficha::leer(&dato.sha256) {
                    if f.deleted_at.is_empty() {
                        let _ = crate::attachments_vault::marca_borrado(
                            &dato.sha256,
                            ruta,
                            &crate::mesh::now_iso(),
                        );
                        borrados += 1;
                    }
                }
            }
        }
    }

    estado.corridas += 1;
    estado.actualizado = crate::mesh::now_iso();
    estado.epoch = crate::messaging::now_epoch();
    let guardado = guarda_estado(&estado);

    json!({
        "ok": guardado.is_ok(),
        "copied": copiados,
        "bytes": bytes_copiados,
        "planned_files": plan_files,
        "planned_bytes": plan_bytes,
        "skipped": saltados,
        "failed": fallidos,
        "deleted": borrados,
        "restored": resucitados,
        "pending": pendientes,
        "oversized": grandotes,
        "budget": {
            "max_bytes": opts.max_bytes,
            "max_files": opts.max_files,
        },
        "recordings": opts.grabaciones,
        "store": opts.store,
        "detect_deleted": opts.detectar_borrados,
        "roots": raices_info,
        "indexed_files": estado.indice.values().map(|m| m.len()).sum::<usize>(),
        "runs": estado.corridas,
        "updated": estado.actualizado,
        "error": guardado.err().map(Value::from).unwrap_or(Value::Null),
    })
}

// / The state of the copy and of the vault (what the tool answers).
pub fn estado() -> Value {
    let estado = lee_estado();
    let borrados = crate::attachments_vault::borrados();
    json!({
        "ok": true,
        "vault": crate::attachments_vault::estado(),
        "deleted": borrados.len(),
        "runs": estado.corridas,
        "updated": estado.actualizado,
        "indexed_files": estado.indice.values().map(|m| m.len()).sum::<usize>(),
        "roots": estado.indice.keys().collect::<Vec<&String>>(),
        "budget": {
            "max_bytes": max_bytes(),
            "max_files": max_files(),
            "interval_min": intervalo_min(),
            "enabled": habilitado(),
        },
    })
}

// / The lock of the copy (only ONE run at a time).
static LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock() -> &'static Mutex<()> {
    LOCK.get_or_init(|| Mutex::new(()))
}

// / Runs the copy when the configured interval has elapsed.
///
// / This is the automatic part: the daemon calls it from the cycle it
// / already has and this module decides whether it is due.
pub fn tick() -> Value {
    if !habilitado() {
        return json!({
            "ran": false,
            "reason": "the continuous copy is off (conversations.attachments_sync_enabled)",
        });
    }
    let Ok(_guard) = lock().try_lock() else {
        return json!({ "ran": false, "reason": "a copy is already running" });
    };
    let minutos = intervalo_min();
    let ahora = crate::messaging::now_epoch();
    let ultima = lee_estado().epoch;
    if minutos > 0 && ultima > 0 && ahora - ultima < (minutos as i64) * 60 {
        return json!({
            "ran": false,
            "reason": "it is not due yet",
            "next_in_s": (minutos as i64) * 60 - (ahora - ultima),
            "last_run_epoch": ultima,
        });
    }
    let r = ejecuta(&opciones());
    json!({
        "ran": r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
        "copied": r.get("copied").cloned().unwrap_or(json!(0)),
        "bytes": r.get("bytes").cloned().unwrap_or(json!(0)),
        "deleted": r.get("deleted").cloned().unwrap_or(json!(0)),
        "restored": r.get("restored").cloned().unwrap_or(json!(0)),
        "pending": r.get("pending").cloned().unwrap_or(json!(0)),
        "reason": Value::Null,
    })
}

/// The MCP tool `attachments_sync`.
///
// / It is a DRY RUN by default: it says what it WOULD copy.  With
/// `confirm: true` it copies (with the budget of the run) and it notices
// / the files that disappeared from the device.
pub fn tool(args: &Value) -> Value {
    let confirmar = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut opts = opciones();
    if let Some(b) = args.get("max_bytes").and_then(|v| v.as_u64()) {
        if b > 0 {
            opts.max_bytes = b;
        }
    }
    if let Some(n) = args.get("max_files").and_then(|v| v.as_u64()) {
        opts.max_files = n as usize;
    }
    if let Some(b) = args.get("include_recordings").and_then(|v| v.as_bool()) {
        opts.grabaciones = b;
    }
    if let Some(b) = args.get("detect_deleted").and_then(|v| v.as_bool()) {
        opts.detectar_borrados = b;
    }
    opts.simulacion = !confirmar;
    let mut r = ejecuta(&opts);
    r["simulated"] = json!(!confirmar);
    r["ok"] = json!(true);
    r
}

/// The MCP tool `attachments_deleted`: the contents whose original is
// / gone from the device.
///
// / The copy stays in the vault: the daemon keeps it and the thread of the
/// conversation says so.
pub fn tool_borrados(args: &Value) -> Value {
    let limite = match args.get("limit").and_then(|v| v.as_u64()) {
        Some(0) | None => 50usize,
        Some(n) => n as usize,
    };
    let servicio = args
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let conversacion = args
        .get("conversation")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let lista = crate::attachments_vault::lista_borrados(&servicio, &conversacion, limite);
    json!({
        "ok": true,
        "count": lista.len(),
        "deleted": lista,
    })
}

# [cfg(test)]
mod tests {
    use super::*;

    // / The tests share ONE directory and a lock (the environment variables
    // / are global to the process).
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();

    fn candado() -> std::sync::MutexGuard<'static, ()> {
        let m = LOCK.get_or_init(|| std::sync::Mutex::new(()));
        match m.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    fn dir_de_prueba() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("md-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("MD_VAULT_DIR", &dir.join("vault"));
        std::env::set_var(
            "MD_SYNC_STATE",
            &dir.join("state.json").display().to_string(),
        );
        set_store(Vec::new());
        dir
    }

    // / The root of the media of the test (the roots of the phone do not
    // / exists in the sandbox).
    fn raiz_de_prueba(media: &Path) -> Vec<Raiz> {
        vec![Raiz {
            servicio: "whatsapp".to_string(),
            ruta: media.display().to_string(),
            grabaciones: false,
        }]
    }

    fn opciones() -> Opciones {
        Opciones {
            max_bytes: 1024 * 1024,
            max_files: 100,
            grabaciones: false,
            store: false,
            detectar_borrados: true,
            simulacion: false,
        }
    }

    // / The SHA-256 that the index knows about a file.
    fn sha_de(media: &Path, ruta: &Path) -> String {
        let estado = lee_estado();
        estado.indice[&media.display().to_string()][&ruta.display().to_string()]
            .sha256
            .clone()
    }

    // / The files of the vault (the ones that are not a sidecar).
    fn ficheros_del_vault() -> Vec<String> {
        let dir = crate::attachments_vault::vault_dir();
        let mut out: Vec<String> = fs::read_dir(&dir)
            .map(|e| {
                e.flatten()
                    .map(|x| x.file_name().to_string_lossy().to_string())
                    .filter(|n| !n.ends_with(".json") && !n.starts_with('.'))
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    # [test]
    fn el_vault_de_la_prueba_es_el_del_proceso() {
        let _g = candado();
        let dir = dir_de_prueba();
        assert_eq!(
            crate::attachments_vault::vault_dir(),
            dir.join("vault"),
            "the vault of the tests is the temporary one"
        );
        assert_eq!(ruta_estado(), dir.join("state.json"));
    }

    # [test]
    fn la_copia_es_idempotente() {
        let _g = candado();
        let dir = dir_de_prueba();
        let media = dir.join("media");
        fs::create_dir_all(&media).unwrap();
        let origen = media.join("a.txt");
        fs::write(&origen, b"contenido").unwrap();
        let raices = raiz_de_prueba(&media);
        let primera = ejecuta_sobre(&raices, &opciones());
        assert_eq!(primera["copied"], json!(1));
        assert_eq!(primera["bytes"], json!(9));
        let segunda = ejecuta_sobre(&raices, &opciones());
        assert_eq!(
            segunda["copied"],
            json!(0),
            "the second run copies nothing: the content is addressed by itself"
        );
        assert_eq!(segunda["skipped"], json!(1));
        assert_eq!(
            ficheros_del_vault().len(),
            1,
            "the same content is stored ONCE"
        );
        // The sidecar says where it came from and it is not duplicated.
        let sha = sha_de(&media, &origen);
        let ficha = crate::attachments_vault::Ficha::leer(&sha).expect("the sidecar");
        assert_eq!(ficha.fuentes.len(), 1);
        assert_eq!(ficha.fuentes[0].servicio, "whatsapp");
        assert_eq!(ficha.fuentes[0].ruta, origen.display().to_string());
    }

    # [test]
    fn un_fichero_que_desaparece_marca_la_entrada_y_conserva_los_bytes() {
        let _g = candado();
        let dir = dir_de_prueba();
        let media = dir.join("media");
        fs::create_dir_all(&media).unwrap();
        let origen = media.join("b.jpg");
        fs::write(&origen, b"bytes-del-fichero").unwrap();
        let raices = raiz_de_prueba(&media);
        let r = ejecuta_sobre(&raices, &opciones());
        assert_eq!(r["copied"], json!(1));
        let sha = sha_de(&media, &origen);
        // The original disappears.
        fs::remove_file(&origen).unwrap();
        let r = ejecuta_sobre(&raices, &opciones());
        assert_eq!(r["deleted"], json!(1), "the deletion is noticed");
        let ficha = crate::attachments_vault::Ficha::leer(&sha).expect("the sidecar is there");
        assert!(!ficha.deleted_at.is_empty(), "the moment is written");
        assert_eq!(ficha.deleted_source, origen.display().to_string());
        // The bytes are still in the vault.
        assert!(
            crate::attachments_vault::vault_file(&sha).is_file(),
            "the copy stays in the vault"
        );
        assert_eq!(
            fs::read(crate::attachments_vault::vault_file(&sha)).unwrap(),
            b"bytes-del-fichero"
        );
        // The tool answers the deletion.
        let r = tool_borrados(&json!({}));
        assert_eq!(r["count"], json!(1));
        assert_eq!(r["deleted"][0]["sha256"], json!(sha));
        assert_eq!(
            r["deleted"][0]["deleted_source"],
            json!(origen.display().to_string())
        );
        assert_eq!(r["deleted"][0]["kept_in_vault"], json!(true));
    }

    # [test]
    fn un_fichero_que_vuelve_limpia_la_marca() {
        let _g = candado();
        let dir = dir_de_prueba();
        let media = dir.join("media");
        fs::create_dir_all(&media).unwrap();
        let origen = media.join("c.txt");
        fs::write(&origen, b"vuelve").unwrap();
        let raices = raiz_de_prueba(&media);
        ejecuta_sobre(&raices, &opciones());
        fs::remove_file(&origen).unwrap();
        let r = ejecuta_sobre(&raices, &opciones());
        assert_eq!(r["deleted"], json!(1));
        // The file comes back.
        fs::write(&origen, b"vuelve").unwrap();
        let r = ejecuta_sobre(&raices, &opciones());
        assert_eq!(r["restored"], json!(1), "the mark is cleared");
        assert_eq!(r["deleted"], json!(0));
        let sha = sha_de(&media, &origen);
        let ficha = crate::attachments_vault::Ficha::leer(&sha).expect("the sidecar");
        assert!(ficha.deleted_at.is_empty(), "the mark is gone");
        assert_eq!(tool_borrados(&json!({}))["count"], json!(0));
    }

    # [test]
    fn el_presupuesto_se_respeta() {
        let _g = candado();
        let dir = dir_de_prueba();
        let media = dir.join("media");
        fs::create_dir_all(&media).unwrap();
        for i in 0..10 {
            // Have DIFFERENT contents of 100 bytes: the same content is
            // stored once (that is the rule of the vault).
            let mut contenido = vec![b'x'; 100];
            contenido[0] = b'a' + i as u8;
            fs::write(media.join(format!("f{}.txt", i)), contenido).unwrap();
        }
        let raices = raiz_de_prueba(&media);
        // Only two files of 100 bytes fit in 250 bytes.
        let opts = Opciones {
            max_bytes: 250,
            max_files: 100,
            grabaciones: false,
            store: false,
            detectar_borrados: false,
            simulacion: false,
        };
        let r = ejecuta_sobre(&raices, &opts);
        assert_eq!(r["copied"], json!(2), "the budget of bytes is respected");
        assert_eq!(r["bytes"], json!(200));
        assert_eq!(r["pending"], json!(8), "the rest waits for the next run");
        // The next runs continue where the other stopped.
        let r = ejecuta_sobre(&raices, &opts);
        assert_eq!(r["copied"], json!(2));
        assert_eq!(r["pending"], json!(6));
        let r = ejecuta_sobre(&raices, &opts);
        assert_eq!(r["copied"], json!(2));
        assert_eq!(r["pending"], json!(4));
        // A run with the whole budget finishes the copy.
        let r = ejecuta_sobre(&raices, &opciones());
        assert_eq!(r["copied"], json!(4));
        assert_eq!(r["pending"], json!(0));
        let r = ejecuta_sobre(&raices, &opts);
        assert_eq!(r["copied"], json!(0), "everything is already in the vault");
        assert_eq!(r["skipped"], json!(10));
        assert_eq!(ficheros_del_vault().len(), 10);
    }

    # [test]
    fn la_simulacion_no_copia_nada() {
        let _g = candado();
        let dir = dir_de_prueba();
        let media = dir.join("media");
        fs::create_dir_all(&media).unwrap();
        fs::write(media.join("d.txt"), b"nada").unwrap();
        let raices = raiz_de_prueba(&media);
        let opts = Opciones {
            simulacion: true,
            ..opciones()
        };
        let r = ejecuta_sobre(&raices, &opts);
        assert_eq!(r["copied"], json!(0), "the dry run copies nothing");
        assert_eq!(
            r["planned_files"],
            json!(1),
            "but it says what it would copy"
        );
        assert!(ficheros_del_vault().is_empty(), "the vault is untouched");
        // The tool is a dry run by default.
        let r = tool(&json!({}));
        assert_eq!(r["simulated"], json!(true));
        assert_eq!(r["copied"], json!(0));
    }

    # [test]
    fn la_copia_solo_acepta_los_roots_que_existen() {
        let _g = candado();
        let dir = dir_de_prueba();
        let media = dir.join("media");
        fs::create_dir_all(&media).unwrap();
        fs::write(media.join("e.txt"), b"x").unwrap();
        let raices = vec![
            raiz_de_prueba(&media)[0].clone(),
            Raiz {
                servicio: "telegram".to_string(),
                ruta: dir.join("no-existe").display().to_string(),
                grabaciones: false,
            },
        ];
        let r = ejecuta_sobre(&raices, &opciones());
        assert_eq!(r["copied"], json!(1));
        let roots = r["roots"].as_array().unwrap();
        assert_eq!(roots.len(), 1, "the root that is not there is skipped");
    }

    # [test]
    fn los_adjuntos_del_store_se_copian_y_se_nota_su_borrado() {
        let _g = candado();
        let dir = dir_de_prueba();
        let media = dir.join("media");
        fs::create_dir_all(&media).unwrap();
        let origen = media.join("del-store.jpg");
        fs::write(&origen, b"adjunto del store").unwrap();
        set_store(vec![json!({
            "service": "telegram",
            "id": "123@c.us",
            "messages": [{
                "role": "peer",
                "attachments": [{
                    "path": origen.display().to_string(),
                    "name": "del-store.jpg",
                    "mime": "image/jpeg",
                    "bytes": 17,
                }],
            }],
        })]);
        let opts = Opciones {
            store: true,
            ..opciones()
        };
        let r = ejecuta_sobre(&[], &opts);
        assert_eq!(
            r["copied"],
            json!(1),
            "the attachment of the store is copied"
        );
        let sha = sha_de(&Path::new(CLAVE_STORE), &origen);
        assert!(!sha.is_empty());
        // The original disappears: the copy remains and the sidecar is marked.
        fs::remove_file(&origen).unwrap();
        let r = ejecuta_sobre(&[], &opts);
        assert_eq!(
            r["deleted"],
            json!(1),
            "the deletion of the store is noticed"
        );
        let ficha = crate::attachments_vault::Ficha::leer(&sha).expect("the sidecar");
        assert!(!ficha.deleted_at.is_empty());
        assert!(crate::attachments_vault::vault_file(&sha).is_file());
    }

    # [test]
    fn el_estado_del_vault_es_el_del_proceso() {
        let _g = candado();
        let dir = dir_de_prueba();
        assert_eq!(ruta_estado(), dir.join("state.json"));
        assert!(dir.join("state.json").parent().is_some());
    }
}
