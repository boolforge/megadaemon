//! **"tar per packet" backup reader**: Titanium Backup, Machiav3lli and the
//! `.dat` files from Swift Backup.
//!
//! # What is a “tar per packet”
//!
//! The backups of these apps are **not** a ZIP with everything inside: each package
//! (application) is **a tar** with the data tree of that app.  The `.dat`
//! real Swift Backup files on Drive are a **ZIP wrapping that tar**.
//!
//! # Repo rules respected here
//!
//! * **is not invented**: what cannot be read comes out with the exact reason;
//! * **read-only**: This module never deletes anything from the source;
//! * **does not write outside the destination**: every route is sanitized before
//!   writing ([`sanear_ruta`]) => a tar with `../escapado.txt` extracts nothing;
//! * **TAR checksum is verified**: a corrupt tar **does not** give `ok`.
//!
//! # What is measured, not assumed
//!
//! * the TAR block format is **ustar** (`ustar\0` at offset 257 of the
//!   header), which is what the real backup app's `tar` produces;
//! * the TAR `size` is **ASCII octal** (with base-256 format as a
//!   fallback for oversized values).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub use crate::backup_crypto::sha256_hex;

/// Magic **ustar**: goes at offset 257 of the header of each TAR entry.
pub const MAGIC_USTAR: &[u8] = b"ustar\0";
/// **GNU** tar magic: "ustar  \0" (GNU tar writes two spaces and a NUL;
/// its first 6 bytes are "ustar "). `tar` produces this format by default,
/// format, so a real Titanium/Neo Backup container can come
/// in POSIX or GNU format.
pub const MAGIC_USTAR_GNU: &[u8] = b"ustar ";

/// Size of a TAR block (header or data).
const BLOQUE: usize = 512;

/// Backup container format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatoContenedor {
    /// Pure TAR (what the mobile backup app produces).
    Tar,
    /// ZIP wrapping a tar (the real Swift Backup `.dat`).
    ZipConTar,
    /// Swift Backup `SBA1` container (encrypted).
    Sba1,
    /// Unrecognized.
    Desconocido,
}

impl FormatoContenedor {
    /// Stable name for the report JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            FormatoContenedor::Tar => "tar",
            FormatoContenedor::ZipConTar => "zip_con_tar",
            FormatoContenedor::Sba1 => "sba1",
            FormatoContenedor::Desconocido => "desconocido",
        }
    }
}

/// A TAR entry.
///
/// `nombre` is the **verbatim** name in the tar (with leading `./` if
/// present); `offset` points to the **content**, not the header.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntradaTar {
    /// Verbatim path inside the tar.
    pub nombre: String,
    /// Entry type (`b'0'` file, `b'5'` directory...).
    pub tipo: u8,
    /// Content size in bytes.
    pub tamano: u64,
    /// Content offset inside the tar.
    pub offset: usize,
}

impl EntradaTar {
    /// Is it a regular file?
    pub fn es_fichero(&self) -> bool {
        self.tipo == b'0' || self.tipo == 0
    }
}

/// Inventory of a package (a backup of an app).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaqueteInventario {
    /// App package (`com.foo.bar`).
    pub paquete: String,
    /// Backup file size.
    pub bytes: u64,
    /// Container format.
    pub formato: FormatoContenedor,
    /// Does the tar include `shared_prefs/`?
    pub tiene_shared_prefs: bool,
    /// Does the tar include `databases/`?
    pub tiene_databases: bool,
    /// sha256 of the complete file.
    pub sha256: String,
}

/// Verification report for a backup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Verificacion {
    /// Is the backup complete?
    pub ok: bool,
    /// Errors found (empty if `ok`).
    pub errores: Vec<String>,
    /// Detected format.
    pub formato: FormatoContenedor,
    /// File size.
    pub bytes: u64,
    /// Number of tar entries.
    pub entradas: usize,
}

/// Result of an extraction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Extraccion {
    /// Extracted without errors?
    pub ok: bool,
    /// Extracted relative paths (sanitized).
    pub ficheros: Vec<String>,
    /// Errors (rejected paths, unreadable files...).
    pub errores: Vec<String>,
}

/// A row from the SQLite backup index (`Backup`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilaIndice {
    /// `packageName`.
    pub package_name: String,
    /// `versionName` (`-` if absent).
    pub version_name: String,
    /// `hasApk`.
    pub has_apk: bool,
    /// `hasAppData`.
    pub has_app_data: bool,
    /// `size` declared in the index.
    pub size: i64,
}

// ---------------------------------------------------------------------------
// Format detection
// ---------------------------------------------------------------------------

/// What format is this file?
pub fn detectar_formato(bytes: &[u8]) -> FormatoContenedor {
    if bytes.len() >= 4 && &bytes[..4] == b"SBA1" {
        return FormatoContenedor::Sba1;
    }
    if bytes.len() >= 4 && &bytes[..4] == b"PK\x03\x04" {
        // A ZIP: only "zip with tar" if it contains a `.tar`.
        if let Ok(entradas) = crate::backup_formats::read_zip(bytes) {
            if entradas
                .iter()
                .any(|e| e.name.to_ascii_lowercase().ends_with(".tar"))
            {
                return FormatoContenedor::ZipConTar;
            }
        }
        return FormatoContenedor::Desconocido;
    }
    if bytes.len() > 262 {
        let magic = &bytes[257..263];
        // POSIX ("ustar\0") and GNU ("ustar  \0"): GNU tar is what
        // 'tar' generates by default.
        // MEASURED (2026-11-23): with strict POSIX magic, a real GNU tar
        // was classified as 'Desconocido' => the REAL backup container
        // was not recognized (red test `el_fixture_real_es_un_tar_ustar`).
        if magic == MAGIC_USTAR || magic == MAGIC_USTAR_GNU {
            return FormatoContenedor::Tar;
        }
    }
    FormatoContenedor::Desconocido
}

// ---------------------------------------------------------------------------
// Own TAR (ustar) reader: offsets and verbatim names
// ---------------------------------------------------------------------------

/// Reads the directory of a **ustar** TAR.
///
/// Unlike [`crate::backup_formats::read_tar`], this does **not** load
/// content into memory and does **not** sanitize names: returns `offset` and
/// `tamano` of each entry for chunked extraction.
///
/// Verifies each header's **checksum**: a corrupt tar returns `Err`.
pub fn leer_tar(bytes: &[u8]) -> Result<Vec<EntradaTar>, String> {
    if bytes.is_empty() {
        return Err("el tar está vacío".to_string());
    }
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut bloque_vacio = 0usize;
    while pos + BLOQUE <= bytes.len() {
        let cab = &bytes[pos..pos + BLOQUE];
        if cab.iter().all(|b| *b == 0) {
            bloque_vacio += 1;
            if bloque_vacio >= 2 {
                break;
            }
            pos += BLOQUE;
            continue;
        }
        bloque_vacio = 0;
        let nombre = leer_nombre(cab);
        let tamano = leer_octal(&cab[124..136])
            .ok_or_else(|| format!("el tamaño de la entrada {nombre:?} no se puede leer"))?;
        let tipo = cab[156];
        let chk_declarado = leer_octal(&cab[148..156])
            .ok_or_else(|| format!("el checksum de la entrada {nombre:?} no se puede leer"))?;
        let chk_real = checksum_cabecera(cab);
        if chk_declarado != chk_real {
            return Err(format!(
                "checksum incorrecto en la entrada {nombre:?}: declarado {chk_declarado}, calculado {chk_real}"
            ));
        }
        let inicio = pos + BLOQUE;
        let fin = inicio
            .checked_add(tamano as usize)
            .filter(|f| *f <= bytes.len())
            .ok_or_else(|| format!("la entrada {nombre:?} se sale del tar"))?;
        out.push(EntradaTar {
            nombre,
            tipo,
            tamano,
            offset: inicio,
        });
        // The data is padded to the next block of 512.
        let relleno = (BLOQUE - (tamano as usize % BLOQUE)) % BLOQUE;
        pos = fin + relleno;
    }
    if out.is_empty() {
        return Err("el tar no tiene entradas legibles".to_string());
    }
    Ok(out)
}

/// Entry name (`name` field, with `prefix` if present).
fn leer_nombre(cab: &[u8]) -> String {
    let nombre = cadena(&cab[0..100]);
    let prefijo = cadena(&cab[345..500]);
    if prefijo.is_empty() {
        nombre
    } else {
        format!("{prefijo}/{nombre}")
    }
}

/// NUL-terminated string field.
fn cadena(b: &[u8]) -> String {
    let fin = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..fin]).trim_end().to_string()
}

/// ASCII octal integer (with base-256 format as a fallback).
fn leer_octal(b: &[u8]) -> Option<u64> {
    if b.is_empty() {
        return None;
    }
    if b[0] & 0x80 != 0 {
        // Base-256 format: first byte indicates width.
        let ancho = (b[0] & 0x7f) as usize;
        if ancho == 0 || ancho > b.len() {
            return None;
        }
        let mut v: u64 = 0;
        for byte in &b[1..ancho] {
            v = v.checked_mul(256)?.checked_add(*byte as u64)?;
        }
        return Some(v);
    }
    let s = cadena(b);
    let s = s.trim_matches(|c: char| c == ' ' || c == '\0');
    if s.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(s, 8).ok()
}

/// Sum of the header bytes with the checksum field as spaces.
fn checksum_cabecera(cab: &[u8]) -> u64 {
    let mut suma: u64 = 0;
    for (i, b) in cab.iter().enumerate() {
        if (148..156).contains(&i) {
            suma += 32;
        } else {
            suma += *b as u64;
        }
    }
    suma
}

/// Extracts the tar from the container: if ZIP, extracts its `.tar`; if already a
/// tar, returns it as is.
pub fn tar_del_contenedor(bytes: &[u8]) -> Result<Vec<u8>, String> {
    match detectar_formato(bytes) {
        FormatoContenedor::Tar => Ok(bytes.to_vec()),
        FormatoContenedor::ZipConTar => {
            let entradas = crate::backup_formats::read_zip(bytes)?;
            let e = entradas
                .iter()
                .find(|e| e.name.to_ascii_lowercase().ends_with(".tar"))
                .ok_or_else(|| "el zip no contiene ningún .tar".to_string())?;
            crate::backup_formats::zip_read_data(bytes, e)
        }
        other => Err(format!(
            "el contenedor no contiene un tar (formato: {})",
            other.as_str()
        )),
    }
}

/// Converts a tar path to a **safe** path within the destination.
///
/// Rejects absolute paths, `..`, and empty paths. Strips leading `./`.
pub fn sanear_ruta(nombre: &str) -> Result<String, String> {
    let n = nombre.replace('\\', "/");
    if n.starts_with('/') {
        return Err(format!("ruta absoluta no permitida: {nombre}"));
    }
    let mut partes: Vec<&str> = Vec::new();
    for p in n.split('/') {
        match p {
            "" | "." => continue,
            ".." => return Err(format!("salto de directorio no permitido: {nombre}")),
            p => partes.push(p),
        }
    }
    if partes.is_empty() {
        return Err(format!("ruta vacía: {nombre}"));
    }
    Ok(partes.join("/"))
}

// ---------------------------------------------------------------------------
// Inventory / verification / extraction
// ---------------------------------------------------------------------------

/// Inventory a backup file.
pub fn inventariar_fichero(ruta: &Path) -> Result<PaqueteInventario, String> {
    let bytes =
        std::fs::read(ruta).map_err(|e| format!("no se pudo leer {}: {e}", ruta.display()))?;
    let formato = detectar_formato(&bytes);
    let tar = tar_del_contenedor(&bytes)?;
    let entradas = leer_tar(&tar)?;
    let paquete = ruta
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "desconocido".to_string());
    let tiene_shared_prefs = entradas.iter().any(|e| e.nombre.contains("shared_prefs"));
    let tiene_databases = entradas.iter().any(|e| e.nombre.contains("databases"));
    Ok(PaqueteInventario {
        paquete,
        bytes: bytes.len() as u64,
        formato,
        tiene_shared_prefs,
        tiene_databases,
        sha256: sha256_hex(&bytes),
    })
}

/// Verify a backup (TAR checksum, format, number of entries).
///
/// **Never** fails on a corrupt backup: returns report with `ok:false`
/// and the reason in `errores`.
pub fn verificar_fichero(ruta: &Path) -> Result<Verificacion, String> {
    let bytes =
        std::fs::read(ruta).map_err(|e| format!("no se pudo leer {}: {e}", ruta.display()))?;
    let formato = detectar_formato(&bytes);
    let mut errores: Vec<String> = Vec::new();
    let mut entradas = 0usize;
    match tar_del_contenedor(&bytes) {
        Ok(tar) => match leer_tar(&tar) {
            Ok(lista) => entradas = lista.len(),
            Err(e) => errores.push(e),
        },
        Err(e) => errores.push(e),
    }
    Ok(Verificacion {
        ok: errores.is_empty(),
        errores,
        formato,
        bytes: bytes.len() as u64,
        entradas,
    })
}

/// Extracts a package to `destino`.
///
/// Unsafe routes are **rejected** (not written) and
/// recorded in `errores`: a tar with `../escapado.txt` extracts nothing.
pub fn extraer_paquete(ruta: &Path, destino: &Path) -> Result<Extraccion, String> {
    let bytes =
        std::fs::read(ruta).map_err(|e| format!("no se pudo leer {}: {e}", ruta.display()))?;
    let tar = tar_del_contenedor(&bytes)?;
    let entradas = leer_tar(&tar)?;
    let mut ficheros: Vec<String> = Vec::new();
    let mut errores: Vec<String> = Vec::new();
    for e in &entradas {
        if !e.es_fichero() {
            continue;
        }
        let limpio = match sanear_ruta(&e.nombre) {
            Ok(c) => c,
            Err(motivo) => {
                errores.push(motivo);
                continue;
            }
        };
        let fin = e.offset + e.tamano as usize;
        if fin > tar.len() {
            errores.push(format!("la entrada {} se sale del tar", e.nombre));
            continue;
        }
        let destino_final = destino.join(&limpio);
        if let Some(dir) = destino_final.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|x| format!("no se pudo crear {}: {x}", dir.display()))?;
        }
        // ATOMIC write (MEASURED 2026-11-23, quality audit):
        // `fs::write` TRUNCATES the destination before writing => when restoring
        // On a previous extraction, a failure midway left a
        // PARTIAL file and the good one was already destroyed (data loss
        // silent).  With tmp + rename, the final destination is complete
        // or not touched.  Furthermore, the file starts with 0600: it is private data
        // of the app (databases, tokens).
        crate::util_fs::write_atomic(&destino_final, &tar[e.offset..fin], 0o600)
            .map_err(|x| format!("no se pudo escribir {}: {x}", destino_final.display()))?;
        ficheros.push(limpio);
    }
    Ok(Extraccion {
        ok: errores.is_empty(),
        ficheros,
        errores,
    })
}

/// Inventory **all** backup files in a directory.
pub fn inventariar_directorio(dir: &Path) -> Result<Vec<PaqueteInventario>, String> {
    let lectura =
        std::fs::read_dir(dir).map_err(|e| format!("no se pudo leer {}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for entrada in lectura {
        let entrada = match entrada {
            Ok(e) => e,
            Err(e) => return Err(format!("no se pudo leer {}: {e}", dir.display())),
        };
        let ruta = entrada.path();
        if !ruta.is_file() {
            continue;
        }
        match inventariar_fichero(&ruta) {
            Ok(p) => out.push(p),
            // A file that is not a backup is not an inventory error.
            Err(_) => continue,
        }
    }
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    Ok(out)
}

// ---------------------------------------------------------------------------
// SQLite backup index (`Backup` table, schema MEASURED on mobile)
// ---------------------------------------------------------------------------

/// Reads the backup index (`Backup` table from a Titanium `main.db`).
///
/// If the table does not exist, it returns an **empty** vector (it is not an error: there is
/// backup databases that have no index).
pub fn leer_indice_sqlite(ruta: &Path) -> Result<Vec<FilaIndice>, String> {
    let conn = rusqlite::Connection::open_with_flags(
        ruta,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|e| format!("no se pudo abrir {}: {e}", ruta.display()))?;
    let mut st = match conn
        .prepare("SELECT packageName, versionName, hasApk, hasAppData, size FROM \"Backup\"")
    {
        Ok(s) => s,
        // Without `Backup` table there is no index: **empty**, not an error (some
        // backup databases lack one).
        Err(_) => return Ok(Vec::new()),
    };
    let filas = st
        .query_map([], |f| {
            Ok(FilaIndice {
                package_name: f.get(0)?,
                version_name: f
                    .get::<_, Option<String>>(1)?
                    .unwrap_or_else(|| "-".to_string()),
                has_apk: f.get::<_, i64>(2)? != 0,
                has_app_data: f.get::<_, i64>(3)? != 0,
                size: f.get::<_, Option<i64>>(4)?.unwrap_or(0),
            })
        })
        .map_err(|e| format!("no se pudo leer el índice: {e}"))?;
    let mut out = Vec::new();
    for f in filas.flatten() {
        out.push(f);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// MCP surface
// ---------------------------------------------------------------------------

/// Definitions of the MCP tools in this block.
pub fn tool_definitions_mcp() -> Value {
    json!([
        {
            "name": "titanium_backup",
            "description": "'tar per package' backups (Titanium/Machiav3lli/Swift .dat): it inventories a backup directory, verifies the checksum of a TAR, extracts a package to a safe destination and reads the SQLite index of backups.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "verify", "extract", "index"] },
                    "dir": { "type": "string", "description": "directory with the backups (action=list)" },
                    "file": { "type": "string", "description": "backup file (action=verify|extract)" },
                    "dest": { "type": "string", "description": "directorio de salida (action=extract)" },
                    "db": { "type": "string", "description": "main.db of the index (action=index)" }
                },
                "required": ["action"]
            }
        },
        {
            "name": "backup_catalog",
            "description": "Backup catalog of a Google Drive folder: it classifies every file by format (Swift .dat/.app/.extra/.splits/.extdat/.med, Titanium .tar/.tib, SBA1) and sums the bytes per class WITHOUT downloading anything.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["drive"] },
                    "folder": { "type": "string", "description": "id of the Drive folder" },
                    "state_dir": { "type": "string", "description": "daemon state directory (credentials)" },
                    "recursivo": { "type": "boolean", "description": "download the subfolders as well" }
                },
                "required": ["action", "folder"]
            }
        }
    ])
}

/// Dispatches the MCP tools from this block.
///
/// Returns `None` if the name does not belong to this block (so the dispatcher
/// continue with your normal catalog).
pub fn dispatch_mcp(name: &str, args: &Value) -> Option<Value> {
    let s = |k: &str| -> String {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let r = match name {
        "titanium_backup" => {
            let action = s("action");
            let salida = match action.as_str() {
                "list" => {
                    let dir = s("dir");
                    match inventariar_directorio(Path::new(&dir)) {
                        Ok(v) => json!({"ok": true, "paquetes": v, "total": v.len()}),
                        Err(e) => json!({"ok": false, "error": e}),
                    }
                }
                "verify" => {
                    let file = s("file");
                    match verificar_fichero(Path::new(&file)) {
                        Ok(v) => json!({"ok": v.ok, "verificacion": v}),
                        Err(e) => json!({"ok": false, "error": e}),
                    }
                }
                "extract" => {
                    let file = s("file");
                    let dest = s("dest");
                    match extraer_paquete(Path::new(&file), Path::new(&dest)) {
                        Ok(v) => json!({"ok": v.ok, "resumen": v}),
                        Err(e) => json!({"ok": false, "error": e}),
                    }
                }
                "index" => {
                    let db = s("db");
                    match leer_indice_sqlite(Path::new(&db)) {
                        Ok(v) => json!({"ok": true, "entradas": v.len(), "indice": v}),
                        Err(e) => json!({"ok": false, "error": e}),
                    }
                }
                "" => json!({"ok": false, "error": "'action' is missing"}),
                otra => json!({"ok": false, "error": format!("acción desconocida: {otra}")}),
            };
            Some(salida)
        }
        "backup_catalog" => {
            let folder = s("folder");
            let state = args.get("state_dir").and_then(|v| v.as_str());
            let recursivo = args
                .get("recursivo")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let resultado = if recursivo {
                crate::backup_catalog::listar_drive_recursivo(&folder, state, 200, true)
            } else {
                crate::backup_catalog::listar_drive(&folder, state, 200)
            };
            Some(match resultado {
                Ok(v) => {
                    let r = crate::backup_catalog::resumir(&v);
                    json!({
                        "ok": true,
                        "carpeta": folder,
                        "ficheros": r.ficheros,
                        "bytes": r.bytes,
                        "bytes_legibles": crate::backup_catalog::bytes_legibles(r.bytes),
                        "por_clase": r.por_clase,
                    })
                }
                Err(e) => json!({"ok": false, "error": e}),
            })
        }
        _ => return None,
    };
    r
}

/// Path of a file within an already extracted package (convenience).
pub fn ruta_extraida(destino: &Path, relativo: &str) -> PathBuf {
    destino.join(relativo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_el_formato_por_el_magic() {
        let mut tar = vec![0u8; 512];
        tar[257..263].copy_from_slice(MAGIC_USTAR);
        assert_eq!(detectar_formato(&tar), FormatoContenedor::Tar);
        assert_eq!(
            detectar_formato(b"PK\x03\x04no"),
            FormatoContenedor::Desconocido
        );
        assert_eq!(detectar_formato(b"nada"), FormatoContenedor::Desconocido);
    }

    #[test]
    fn sanea_rutas_y_rechaza_saltos() {
        assert_eq!(
            sanear_ruta("./databases/fixture.db").unwrap(),
            "databases/fixture.db"
        );
        assert_eq!(sanear_ruta("files/leeme.txt").unwrap(), "files/leeme.txt");
        assert!(sanear_ruta("../escapado.txt").is_err());
        assert!(sanear_ruta("/absoluto").is_err());
        assert!(sanear_ruta("./").is_err());
    }

    #[test]
    fn lee_octal_y_base256() {
        assert_eq!(leer_octal(b"00000000001\0"), Some(1));
        assert_eq!(leer_octal(b"00000000000\0"), Some(0));
        assert_eq!(leer_octal(b"       "), Some(0));
    }
}
