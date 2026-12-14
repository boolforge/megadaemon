//! **`SBA1` container of Swift Backup** (`.dat`): header, sections and
//! passphrase verification.
//!
//! # Layout MEASURED (not assumed)
//!
//! The layout was measured on a real **`.dat`** of 944 B downloaded from the
//! public Swift Backup folder on Google Drive
//! (`com.letsappbuilder.dat`, `id-20261120-043914-ES`):
//!
//! ```text
//! 0x000  SBA1   cabecera de 144 B (formato 2)
//! 0x000  SBA1   144 B header (format 2)
//! 0x090  SAE1   entry:  u32 headerSize(24) | ... | name | payload
//! 0x1E6  SAI1   metadata: u16 headerSize(16) | u32 lenJson | JSON
//! 0x390  SAF1   footer:   u16 headerSize(32) | u64 offsetSAI | u64 offset | 8 B
//!
//! The header (extended variant, `formato == 2`) carries, **measured**:
//! `compression=3` (zstd), `campo3=4` (AEGIS-256), `campo4=1` (encrypted),
//! `chunkSize=1048576`, `argon2MemoryKib=16384`, `campo14=1` (Argon2id),
//! `keyLength=32` and the 8 reserved B set to zero.
//!
//! # What is NOT done here
//!
//! * **It is not decrypted blindly**: without the correct passphrase the key-check
//! **can't** fit and the reader says so (`ok: false` + reason), instead
//!     instead of returning garbage.
//! * **The passphrase is not printed** nor is the derived key: the passphrase is
//! reads from the environment or from a file 0600 **outside the repo**.
//! * The **piecewise AEAD** (AEGIS-256) **is not replicated** in the repo (its
//!     nonce/AAD derivation is native) ⇒ the `descifrado` step says so.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

use crate::swift_archive::{self, KdfParams};

/// Magic of the container.
pub const MAGIC: &[u8; 4] = b"SBA1";

/// Magic of the entries section.
pub const MAGIC_ENTRADA: &[u8; 4] = b"SAE1";

/// Magic of the metadata section.
pub const MAGIC_METADATOS: &[u8; 4] = b"SAI1";

/// Magic of the footer.
pub const MAGIC_PIE: &[u8; 4] = b"SAF1";

/// Lowercase hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------------------
// Header
// ---------------------------------------------------------------------------

/// The `SBA1` header (extended 144 B variant).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cabecera {
    /// `formato` (2 ⇒ extended 144 B variant).
    pub formato: u16,
    /// `headerSize` (96 or 144).
    pub header_size: u16,
    /// `compression` (3 ⇒ zstd).
    pub compression: u8,
    /// `campo3`: encryption method (4 ⇒ AEGIS-256).
    pub encryption_method_id: u8,
    /// `campo4`: 1 ⇒ the payload is encrypted.
    pub encryption: u8,
    /// `chunkSize`: AEAD chunk size (1048576 = 1 MiB).
    pub payload_chunk_size: u32,
    /// `argon2MemoryKib`: KDF memory (16384).
    pub argon2_memory_kib: u32,
    /// `campo14`: KDF method (1 ⇒ Argon2id).
    pub kdf_method_id: u32,
    /// `keyLength`: length of the derived key (32).
    pub key_length: u32,
    /// `reservado8`: the 8 reserved B (always 0 in the measured files).
    pub reservado8: [u8; 8],
    /// `createdAtEpochMs`.
    pub created_at_epoch_ms: u64,
}

/// Reads the `SBA1` header.
///
/// It relies on [`swift_archive`] (the **source of truth** of the format in the
/// repo): if the repo parser and this module do not match, the repo
/// lies and has to be fixed there, not here.
pub fn leer_cabecera(bytes: &[u8]) -> Result<Cabecera, String> {
    let layout = swift_archive::sba1_detectar(bytes)
        .ok_or_else(|| "no es un contenedor Swift Backup (sin magic SBA1)".to_string())?;
    let informe = swift_archive::parse_header(bytes, &layout)?;
    let get =
        |n: &str| -> Option<u64> { informe.fields.iter().find(|f| f.name == n).map(|f| f.value) };
    let need = |n: &str| -> Result<u64, String> {
        get(n).ok_or_else(|| format!("la cabecera no tiene el campo {n}"))
    };
    let inicio = layout.header_size.unwrap_or(144) as usize;
    let mut reservado8 = [0u8; 8];
    if inicio >= 144 && bytes.len() >= inicio {
        let fin = (inicio).min(bytes.len());
        let trozo = &bytes[fin - 8..fin];
        reservado8.copy_from_slice(trozo);
    }
    Ok(Cabecera {
        formato: need("formato")? as u16,
        header_size: need("headerSize")? as u16,
        compression: need("compression")? as u8,
        encryption_method_id: need("campo3")? as u8,
        encryption: need("campo4")? as u8,
        payload_chunk_size: need("chunkSize")? as u32,
        argon2_memory_kib: need("argon2MemoryKib")? as u32,
        kdf_method_id: need("campo14")? as u32,
        key_length: need("keyLength")? as u32,
        reservado8,
        created_at_epoch_ms: need("createdAtEpochMs")?,
    })
}

// ---------------------------------------------------------------------------
// Sections
// ---------------------------------------------------------------------------

/// An entry of the container (`SAE1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entrada {
    /// Name of the entry (`data`, `app.apk`…).
    pub nombre: String,
    /// Entry header size (24 in measured files).
    pub header_size: u32,
    /// Payload offset (encryption) within the file.
    pub payload_offset: u64,
}

/// The clear-text metadata (`SAI1`): a JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metadatos {
    /// The metadata JSON.
    pub json: Value,
    /// Offset of the `SAI1` section in the file.
    pub offset: u64,
}

/// The footer (`SAF1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pie {
    /// Footer header size (32 in measured files).
    pub header_size: u32,
    /// Offset of the `SAI1` section (the foot points to the actual UPS1).
    pub offset_sai: u64,
}

/// The opened container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contenedor {
    /// Entries (`SAE1`).
    pub entradas: Vec<Entrada>,
    /// Metadata (`SAI1`).
    pub metadatos: Option<Metadatos>,
    /// Footer (`SAF1`).
    pub pie: Option<Pie>,
    /// Warnings: file oddities (a healthy container **does not** warn).
    pub avisos: Vec<String>,
}

/// Opens the container: entries, metadata and footer.
///
/// You don't need the passphrase (this is all **clear**); what is encrypted
/// is checked separately with [`round_trip`].
pub fn abrir(bytes: &[u8]) -> Result<Contenedor, String> {
    let cab = leer_cabecera(bytes)?;
    let mut avisos: Vec<String> = Vec::new();
    let mut entradas: Vec<Entrada> = Vec::new();
    let mut metadatos: Option<Metadatos> = None;
    let mut pie: Option<Pie> = None;

    // The sections are located by their magic: the index is **not** measured.
    for pos in markers(bytes, MAGIC_ENTRADA) {
        match leer_entrada(bytes, pos) {
            Ok(e) => entradas.push(e),
            Err(e) => avisos.push(format!("entrada en {pos}: {e}")),
        }
    }
    for pos in markers(bytes, MAGIC_METADATOS) {
        match leer_metadatos(bytes, pos) {
            Ok(m) => {
                if metadatos.is_some() {
                    avisos.push(format!("hay más de un SAI1 (en {pos})"));
                }
                metadatos = Some(m);
            }
            Err(e) => avisos.push(format!("metadatos en {pos}: {e}")),
        }
    }
    for pos in markers(bytes, MAGIC_PIE) {
        match leer_pie(bytes, pos) {
            Ok(p) => {
                if pie.is_some() {
                    avisos.push(format!("hay más de un SAF1 (en {pos})"));
                }
                pie = Some(p);
            }
            Err(e) => avisos.push(format!("pie en {pos}: {e}")),
        }
    }

    // Measured invariant: the foot points to the real SAI1.
    if let (Some(p), Some(m)) = (pie, metadatos.as_ref()) {
        if p.offset_sai != m.offset {
            avisos.push(format!(
                "el pie apunta al SAI1 en {} pero el SAI1 real está en {}",
                p.offset_sai, m.offset
            ));
        }
    }
    if entradas.is_empty() {
        avisos.push("el contenedor no tiene entradas (SAE1)".to_string());
    }
    if cab.header_size as usize != 144 && cab.header_size as usize != 96 {
        avisos.push(format!(
            "headerSize raro: {} (medidos: 96 o 144)",
            cab.header_size
        ));
    }
    Ok(Contenedor {
        entradas,
        metadatos,
        pie,
        avisos,
    })
}

/// Offsets in which a magic appears.
fn markers(bytes: &[u8], magic: &[u8; 4]) -> Vec<usize> {
    let mut out = Vec::new();
    if bytes.len() < 4 {
        return out;
    }
    let mut i = 0usize;
    while i + 4 <= bytes.len() {
        if &bytes[i..i + 4] == magic.as_slice() {
            out.push(i);
            i += 4;
        } else {
            i += 1;
        }
    }
    out
}

/// Reads an `SAE1` entry that starts at `pos`.
///
/// Layout **measured** over the actual `.dat` (`com.letsappbuilder.dat`, 944 B),
/// `SAE1` section at offset 144:
///
/// ```text
/// +0   "SAE1"      (4 B of magic)
/// +4   u16 headerSize (=24)   ┐ same as in SAI1 (u16, 16) and SAF1 (u16, 32)
/// +6   u16 ?                  ┘
/// +8   u32 ?   (=23)
/// +12  u16 name length (=4 in "data")
/// +14  u32 ?
/// +18  u32 ?      ┐
/// +22  u16 ?      ┘ padding
/// +24 name (without NUL) and, behind it, the payload
/// ```
///
/// MEASURED 2026-11-23 (test `el_contenedor_real_tiene_sae1_sai1_y_saf1`): the
/// `headerSize` of `SAE1` is a **u16 BE at +4**, same as in `SAI1` and
/// `SAF1`.  Reading it as u32 BE gave `0x00180000` (1638400) => the entry was
/// discarded => **EVERY real container came out with 0 entries** (the warning
/// "the container has no entries (SAE1)").  The length of the name is
/// at **+12** (not at +10).  If the name does not fit (non-printable bytes,
/// absurd length) falls to the alternative criterion (name to first
/// non-printable byte).
fn leer_entrada(bytes: &[u8], pos: usize) -> Result<Entrada, String> {
    if pos + 8 > bytes.len() {
        return Err("la cabecera de la entrada se sale del fichero".to_string());
    }
    // `headerSize`: **u16 BE at +4** (as measured).  The u32 BE is also accepted
    // in case another variant of the format appears.
    let header16 = u16::from_be_bytes([bytes[pos + 4], bytes[pos + 5]]) as u32;
    let header32 = u32::from_be_bytes([
        bytes[pos + 4],
        bytes[pos + 5],
        bytes[pos + 6],
        bytes[pos + 7],
    ]);
    let header_size = if (16..=4096).contains(&header16) {
        header16
    } else {
        header32
    };
    if !(16..=4096).contains(&header_size) {
        return Err(format!("headerSize inverosímil: {header_size}"));
    }
    let inicio = pos + header_size as usize;
    if inicio > bytes.len() {
        return Err("el nombre de la entrada se sale del fichero".to_string());
    }
    // Name length declared in the header (offset 12, MEASURED).
    let declarada = if pos + 14 <= bytes.len() {
        Some(u16::from_be_bytes([bytes[pos + 12], bytes[pos + 13]]) as usize)
    } else {
        None
    };
    let (nombre, fin) = match declarada {
        Some(n) if n > 0 && n <= 64 && inicio + n <= bytes.len() => {
            let trozo = &bytes[inicio..inicio + n];
            if trozo.iter().all(|b| b.is_ascii_graphic()) {
                (String::from_utf8_lossy(trozo).to_string(), inicio + n)
            } else {
                nombre_por_heuristica(bytes, inicio)?
            }
        }
        _ => nombre_por_heuristica(bytes, inicio)?,
    };
    Ok(Entrada {
        nombre,
        header_size,
        payload_offset: fin as u64,
    })
}

/// Entry name by alternative criteria: printable bytes.
fn nombre_por_heuristica(bytes: &[u8], inicio: usize) -> Result<(String, usize), String> {
    let mut fin = inicio;
    while fin < bytes.len() && bytes[fin].is_ascii_graphic() {
        fin += 1;
    }
    if fin == inicio {
        return Err("la entrada no tiene nombre".to_string());
    }
    Ok((
        String::from_utf8_lossy(&bytes[inicio..fin]).to_string(),
        fin,
    ))
}

/// Reads the `SAI1` metadata that starts at `pos`.
fn leer_metadatos(bytes: &[u8], pos: usize) -> Result<Metadatos, String> {
    if pos + 16 > bytes.len() {
        return Err("la cabecera de metadatos se sale del fichero".to_string());
    }
    let header_size = u16::from_be_bytes([bytes[pos + 4], bytes[pos + 5]]) as usize;
    let len_json = u32::from_be_bytes([
        bytes[pos + 12],
        bytes[pos + 13],
        bytes[pos + 14],
        bytes[pos + 15],
    ]) as usize;
    if header_size < 16 {
        return Err(format!(
            "headerSize de metadatos inverosímil: {header_size}"
        ));
    }
    let ini = pos + header_size;
    if ini + len_json > bytes.len() {
        return Err("el JSON de metadatos se sale del fichero".to_string());
    }
    let json: Value = serde_json::from_slice(&bytes[ini..ini + len_json])
        .map_err(|e| format!("el JSON de metadatos no se parsea: {e}"))?;
    Ok(Metadatos {
        json,
        offset: pos as u64,
    })
}

/// Reads the `SAF1` footer that starts at `pos`.
fn leer_pie(bytes: &[u8], pos: usize) -> Result<Pie, String> {
    if pos + 16 > bytes.len() {
        return Err("la cabecera del pie se sale del fichero".to_string());
    }
    let header_size = u16::from_be_bytes([bytes[pos + 4], bytes[pos + 5]]) as u32;
    let offset_sai = u64::from_be_bytes([
        bytes[pos + 8],
        bytes[pos + 9],
        bytes[pos + 10],
        bytes[pos + 11],
        bytes[pos + 12],
        bytes[pos + 13],
        bytes[pos + 14],
        bytes[pos + 15],
    ]);
    Ok(Pie {
        header_size,
        offset_sai,
    })
}

// ---------------------------------------------------------------------------
// Key and round-trip
// ---------------------------------------------------------------------------

/// The result of **confirming** a passphrase.
///
/// ⚠️ **Does not have the derived key**: the repo verifier
/// ([`swift_archive::verificar`]) uses it internally and does not expose it.  Here
/// only what remains verifiable (the KDF parameters, the arrangement of the
/// blocks that squared and the expected key-check), which is **not** a secret.
#[derive(Debug, Clone, PartialEq)]
pub struct Clave {
    /// KDF parameters with which it was derived.
    pub parametros: KdfParams,
    /// Arrangement of blocks that fit (`key-check=.., salt=.., nonce2=..`).
    pub disposicion: String,
    /// The expected key-check (hex): **not** a secret (it's in the
    /// header).
    pub key_check_hex: String,
}

/// A round-trip step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paso {
    /// Name of the step (`cabecera`, `metadatos`, `key_check`, …).
    pub paso: String,
    /// Did the step pass?
    pub ok: bool,
    /// The reason (or what was done), clear.
    pub detalle: String,
}

/// The round-trip verdict.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoundTrip {
    /// Did **all** the steps pass?
    pub ok: bool,
    /// The steps, in order.
    pub pasos: Vec<Paso>,
    /// The metadata is clear (read **without** the passphrase).
    pub metadatos: Option<Value>,
}

/// Look for the key that makes the key-check square.
///
/// The **measured layouts** are tested (the 3 blocks of the header in
/// all permutations, because their real order is not closed) × the
/// KDF parameters that the app accepts.  The search is **limited and
/// deterministic**: the same input always gives the same result.
pub fn buscar_clave(bytes: &[u8], passphrase: &str) -> Result<Clave, String> {
    let cab = leer_cabecera(bytes)?;
    let mut layout = swift_archive::sba1_detectar(bytes)
        .ok_or_else(|| "no es un contenedor Swift Backup (sin magic SBA1)".to_string())?;
    // The key-check label depends on the encryption method.
    let metodo = match cab.encryption_method_id {
        4 => "aegis256",
        2 => "aes256_gcm",
        3 => "aes256_gcm_siv",
        1 => "sevenzip_aes",
        5 => "aegis128x2",
        otro => {
            return Err(format!(
                "método de cifrado {otro}: no hay etiqueta de key-check conocida"
            ))
        }
    };
    if let (Some(spec), Some(tag)) = (
        layout.key_check.as_mut(),
        swift_archive::key_check_tag(metodo),
    ) {
        spec.tag = tag.to_string();
    }
    // Block layouts: all 6 permutations (tested by the repo).
    let n_permutaciones = if layout
        .key_check
        .as_ref()
        .map(|s| s.probar_permutaciones)
        .unwrap_or(false)
    {
        6
    } else {
        1
    };
    let combinaciones = combinaciones_kdf(bytes, &cab);
    let total = n_permutaciones * combinaciones.len();
    let mut ultimo: Option<String> = None;
    for params in combinaciones {
        let informe = swift_archive::verificar(bytes, &layout, passphrase, params);
        match informe.status.as_str() {
            "ok" => {
                let disposicion = informe
                    .notes
                    .iter()
                    .find_map(|n| n.split("ORDEN DE BLOQUES: ").nth(1))
                    .unwrap_or("desconocida")
                    .to_string();
                let key_check_hex = informe
                    .key_check
                    .as_ref()
                    .map(|k| k.expected_hex.clone())
                    .unwrap_or_default();
                return Ok(Clave {
                    parametros: params,
                    disposicion,
                    key_check_hex,
                });
            }
            "kdf_error" => {
                ultimo = Some(
                    informe
                        .notes
                        .iter()
                        .find(|n| n.contains("KDF"))
                        .cloned()
                        .unwrap_or_else(|| "el KDF falló".to_string()),
                );
            }
            _ => {
                ultimo = Some(
                    informe
                        .notes
                        .iter()
                        .find(|n| n.contains("key-check NO coincide"))
                        .cloned()
                        .unwrap_or_else(|| "el key-check no coincide".to_string()),
                );
            }
        }
    }
    Err(format!(
        "no se pudo confirmar la passphrase: se probaron {total} candidatos \
         (disposiciones de los bloques × parámetros del KDF) y ninguno pasó el key-check{}",
        ultimo.map(|u| format!(" ({u})")).unwrap_or_default()
    ))
}

/// The KDF combinations being tested (deterministic).
///
/// * iterations: those of the header (`campo5`, offset 28) and 1;
/// * parallelism: that of the header (`campo15`, offset 98) and 4;
/// * memory: that of the header (`argon2MemoryKib`);
/// * length: that of the header (`keyLength`).
fn combinaciones_kdf(bytes: &[u8], cab: &Cabecera) -> Vec<KdfParams> {
    let iteraciones = vec![campo_u16_be(bytes, 28).unwrap_or(3) as u32, 1];
    let paralelismos = vec![campo_u16_be(bytes, 98).unwrap_or(1) as u32, 4];
    let mut out = Vec::new();
    for it in iteraciones {
        for &par in &paralelismos {
            let p = KdfParams {
                iterations: it,
                memory_kib: cab.argon2_memory_kib,
                parallelism: par,
                out_len: cab.key_length as usize,
            };
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// Reads a big-endian `u16` field of the header by its offset.
fn campo_u16_be(bytes: &[u8], offset: usize) -> Option<u16> {
    if offset + 2 > bytes.len() {
        return None;
    }
    Some(u16::from_be_bytes([bytes[offset], bytes[offset + 1]]))
}

/// The complete round-trip: header, metadata, key-check and decryption.
///
/// With the **wrong** passphrase the verdict is `ok: false` and the
/// `key_check` step says **why** (decrypted garbage is never returned).
pub fn round_trip(bytes: &[u8], passphrase: &str) -> Result<RoundTrip, String> {
    let mut pasos: Vec<Paso> = Vec::new();

    // 1) Header.
    let _cab = match leer_cabecera(bytes) {
        Ok(c) => {
            pasos.push(Paso {
                paso: "cabecera".into(),
                ok: true,
                detalle: format!(
                    "formato {} ({} B), {} cifrado, compresión {} (método {})",
                    c.formato,
                    c.header_size,
                    if c.encryption == 1 { "con" } else { "sin" },
                    match c.compression {
                        3 => "zstd".to_string(),
                        o => o.to_string(),
                    },
                    c.encryption_method_id
                ),
            });
            c
        }
        Err(e) => {
            pasos.push(Paso {
                paso: "cabecera".into(),
                ok: false,
                detalle: e,
            });
            return Ok(RoundTrip {
                ok: false,
                pasos,
                metadatos: None,
            });
        }
    };

    // 2) Container and metadata (in the clear: they do not depend on the key).
    let cont = match abrir(bytes) {
        Ok(c) => c,
        Err(e) => {
            pasos.push(Paso {
                paso: "metadatos".into(),
                ok: false,
                detalle: e,
            });
            return Ok(RoundTrip {
                ok: false,
                pasos,
                metadatos: None,
            });
        }
    };
    let metadatos = cont.metadatos.as_ref().map(|m| m.json.clone());
    pasos.push(Paso {
        paso: "metadatos".into(),
        ok: cont.metadatos.is_some(),
        detalle: match cont.metadatos.as_ref() {
            Some(m) => format!(
                "SAI1 en {}: {} ({} entradas)",
                m.offset,
                m.json
                    .get("packageName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("paquete desconocido"),
                cont.entradas.len()
            ),
            None => "no hay sección SAI1".to_string(),
        },
    });

    // 3) Key-check: the passphrase oracle.
    let clave = match buscar_clave(bytes, passphrase) {
        Ok(c) => {
            pasos.push(Paso {
                paso: "key_check".into(),
                ok: true,
                detalle: format!(
                    "el key-check coincide => la passphrase es correcta ({})",
                    c.disposicion
                ),
            });
            Some(c)
        }
        Err(e) => {
            pasos.push(Paso {
                paso: "key_check".into(),
                ok: false,
                detalle: e,
            });
            None
        }
    };

    // 4) Payload decryption: piecewise AEAD **is not replicated**
    // (its nonce/AAD derivation is native) ⇒ it is said, not invented.
    if clave.is_some() {
        pasos.push(Paso {
            paso: "descifrado".into(),
            ok: false,
            detalle:
                "el AEAD por trozos de Swift Backup (AEGIS-256) no está replicado en el repo: \
                      la derivación de nonce/AAD es nativa => el payload no se puede abrir todavía"
                    .into(),
        });
    } else {
        pasos.push(Paso {
            paso: "descifrado".into(),
            ok: false,
            detalle: "no se puede descifrar sin la passphrase correcta".into(),
        });
    }

    let ok = pasos.iter().all(|p| p.ok);
    Ok(RoundTrip {
        ok,
        pasos,
        metadatos,
    })
}

// ---------------------------------------------------------------------------
// Passphrase
// ---------------------------------------------------------------------------

/// Read the passphrase **without** ever printing it.
///
/// Sources (in this order):
/// 1. the environment variable `SWIFT_BACKUP_PASSPHRASE`;
/// 2. the file `SWIFT_BACKUP_PASSPHRASE_FILE` (it must be **outside** the
///       repo and with 0600 permissions).
pub fn leer_passphrase() -> Result<String, String> {
    if let Ok(p) = std::env::var("SWIFT_BACKUP_PASSPHRASE") {
        let p = p.trim_end_matches(['\r', '\n']).to_string();
        if !p.is_empty() {
            return Ok(p);
        }
    }
    if let Ok(ruta) = std::env::var("SWIFT_BACKUP_PASSPHRASE_FILE") {
        return leer_passphrase_de(Path::new(&ruta));
    }
    Err("no hay passphrase: exporta SWIFT_BACKUP_PASSPHRASE o \
         SWIFT_BACKUP_PASSPHRASE_FILE (fichero 0600 fuera del repo)"
        .to_string())
}

/// Read the passphrase of a file (0600, outside the repo).
pub fn leer_passphrase_de(ruta: &Path) -> Result<String, String> {
    let meta =
        std::fs::metadata(ruta).map_err(|e| format!("no se pudo leer {}: {e}", ruta.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let modo = meta.permissions().mode() & 0o777;
        if modo & 0o077 != 0 {
            return Err(format!(
                "{} tiene permisos {modo:o}: la passphrase debe estar en 0600",
                ruta.display()
            ));
        }
    }
    let texto = std::fs::read_to_string(ruta)
        .map_err(|e| format!("no se pudo leer {}: {e}", ruta.display()))?;
    let p = texto.trim_end_matches(['\r', '\n']).to_string();
    if p.is_empty() {
        return Err(format!("{} está vacío", ruta.display()));
    }
    Ok(p)
}

// ---------------------------------------------------------------------------
// MCP surface
// ---------------------------------------------------------------------------

/// Definitions of the MCP tools in this block.
pub fn tool_definitions_mcp() -> Value {
    json!([
        {
            "name": "swift_backup",
            "description": "Swift Backup container (.dat, measured SBA1 layout): it reads the header and the clear text metadata, and checks the passphrase with the key-check (Argon2id derivation + SHA-256 key-check). The encrypted payload is NOT decrypted yet.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["info", "metadata", "roundtrip"] },
                    "file": { "type": "string", "description": "path of the .dat" },
                    "passphrase_file": { "type": "string", "description": "0600 file with the passphrase (outside the repo)" }
                },
                "required": ["action", "file"]
            }
        }
    ])
}

/// Dispatches the MCP tools from this block.
pub fn dispatch_mcp(name: &str, args: &Value) -> Option<Value> {
    if name != "swift_backup" {
        return None;
    }
    let s = |k: &str| -> String {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let accion = s("action");
    let fichero = s("file");
    let bytes = match std::fs::read(&fichero) {
        Ok(b) => b,
        Err(e) => {
            return Some(json!({"ok": false, "error": format!("no se pudo leer {fichero}: {e}")}));
        }
    };
    let salida = match accion.as_str() {
        "info" => match leer_cabecera(&bytes) {
            Ok(c) => json!({"ok": true, "cabecera": c}),
            Err(e) => json!({"ok": false, "error": e}),
        },
        "metadata" => match abrir(&bytes) {
            Ok(c) => json!({
                "ok": true,
                "metadatos": c.metadatos.map(|m| m.json),
                "entradas": c.entradas,
                "avisos": c.avisos,
            }),
            Err(e) => json!({"ok": false, "error": e}),
        },
        "roundtrip" => {
            let pass = match s("passphrase_file") {
                f if !f.is_empty() => leer_passphrase_de(Path::new(&f)),
                _ => leer_passphrase(),
            };
            match pass {
                Ok(p) => match round_trip(&bytes, &p) {
                    Ok(r) => json!({"ok": r.ok, "pasos": r.pasos, "metadatos": r.metadatos}),
                    Err(e) => json!({"ok": false, "error": e}),
                },
                Err(e) => json!({"ok": false, "error": e}),
            }
        }
        "" => json!({"ok": false, "error": "'action' is missing"}),
        otra => json!({"ok": false, "error": format!("acción desconocida: {otra}")}),
    };
    Some(salida)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_hex_es_de_minusculas() {
        assert_eq!(hex(&[0x00, 0x0f, 0xff]), "000fff");
    }

    #[test]
    fn un_fichero_que_no_es_sba1_no_se_abre() {
        assert!(leer_cabecera(b"nada de nada").is_err());
        assert!(abrir(b"nada de nada").is_err());
    }
}
