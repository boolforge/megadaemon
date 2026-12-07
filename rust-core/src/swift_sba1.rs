//! **Contenedor `SBA1` de Swift Backup** (`.dat` / `.med`).
//!
//! What is **measured** (on the native ARM64 writer of
//! `libsba_archive.so`, and in the `.cls`/`.msg` of the mobile itself):
//! * magic `SBA1` (y `SBA_SWIFTTAR` para el payload);
//! * **cabecera BIG-ENDIAN** de 96 o 144 bytes ⇒ mismo orden de campos en
//!   x86_64 y ARM64 ⇒ un único lector;
//! * 12 campos, entre ellos `kdfMethodId` (`Argon2id` = 1, `Aegis256` = 4),
//!   `kdfIterations` y `payloadChunkSize`;
//! * payload = **TAR + ZSTD**;
//! * piecewise encryption **AEGIS-256** (key 32 B, nonce 32 B) with tags
//!   de dominio `SBA1-AEGIS256-entry-chunk-aad-v1` / `…-nonce-v1`.
//!
//! What is **NOT** closed (and that is why this module is honest): the width
//! exact location of each field and its offset within the header, the mapping to
//! Kotlin model names and **native** nonce/AAD derivation by
//! trozo. Sin un `.dat` real, la cabecera se **inspecciona**, no se congela:
//! `leer_cabecera` devuelve los bytes crudos y las candidatas de campo, para
//! that when a real file arrives the layout can be confirmed or refuted.
//!
//! What **is** resolved and usable today: the payload is TAR within
//! ZSTD, así que `leer_tar_zstd` extrae el inventario de ficheros de un
//! Swift backup without relying on encryption.

use super::zstd;
use std::path::Path;

/// A TAR entry inside the Swift container.
#[derive(Debug, Clone)]
pub struct EntradaTar {
    /// Path within the file (already sanitized: without `..` or absolutes).
    pub nombre: String,
    /// Tipo: `b'0'` fichero regular, `b'5'` directorio, etc.
    pub tipo: u8,
    /// Size declared in the header.
    pub tamano: usize,
    /// Contenido (vacío para directorios).
    pub datos: Vec<u8>,
}

/// Lector TAR mínimo (ustar + GNU longname) **autocontenido**.
///
/// You don't use `backup_formats` on purpose: this module must be compileable and
/// probarse en un arnés suelto (`rustc --test`), sin `serde` ni `flate2`.
/// The general TAR/ZIP reader is still in `backup_formats`.
pub fn leer_tar(bytes: &[u8]) -> Result<Vec<EntradaTar>, String> {
    let mut entradas = Vec::new();
    let mut off = 0usize;
    let mut nombre_largo: Option<String> = None;

    while off + 512 <= bytes.len() {
        let h = &bytes[off..off + 512];
        if h.iter().all(|b| *b == 0) {
            break; // block of zeros = end of file
        }
        let nombre = match nombre_largo.take() {
            Some(n) => n,
            None => {
                let bruto = String::from_utf8_lossy(&h[..100])
                    .trim_end_matches('\0')
                    .trim_end()
                    .to_string();
                if bruto.is_empty() {
                    break;
                }
                bruto
            }
        };
        let prefijo = String::from_utf8_lossy(&h[345..500])
            .trim_end_matches('\0')
            .trim_end()
            .to_string();
        let completo = if prefijo.is_empty() {
            nombre
        } else {
            format!("{prefijo}/{nombre}")
        };
        let tipo = h[156];
        let tamano = octal(&h[124..136]).unwrap_or(0);

        off += 512;
        let fin = (off + tamano).min(bytes.len());
        let datos = bytes[off..fin].to_vec();
        off += tamano.div_ceil(512) * 512;

        // GNU entry "L": the real name goes in the next block.
        if tipo == b'L' {
            nombre_largo = Some(
                String::from_utf8_lossy(&datos)
                    .trim_end_matches('\0')
                    .trim_end()
                    .to_string(),
            );
            continue;
        }
        // "x"/"g": cabeceras extendidas (pax); se ignoran.
        if tipo == b'x' || tipo == b'g' {
            continue;
        }

        let limpio = sanear_ruta(&completo)?;
        entradas.push(EntradaTar {
            nombre: limpio,
            tipo,
            tamano,
            datos,
        });
    }
    Ok(entradas)
}

/// Octal ASCII (soporta el espacio inicial y el byte nulo final).
fn octal(b: &[u8]) -> Option<usize> {
    let s: String = b
        .iter()
        .take_while(|c| **c != 0 && **c != b' ')
        .map(|c| *c as char)
        .collect();
    if s.is_empty() {
        return Some(0);
    }
    usize::from_str_radix(&s, 8).ok()
}

/// Sanitizes a file path: no absolutes, no `..`, no double slashes.
pub fn sanear_ruta(nombre: &str) -> Result<String, String> {
    if nombre.starts_with('/') || nombre.contains(':') {
        return Err(format!("ruta no permitida: {nombre}"));
    }
    let mut partes = Vec::new();
    for p in nombre.split('/') {
        match p {
            "" | "." => continue,
            ".." => return Err(format!("ruta con ..: {nombre}")),
            otro => partes.push(otro),
        }
    }
    if partes.is_empty() {
        return Err(format!("ruta vacía: {nombre}"));
    }
    Ok(partes.join("/"))
}

/// Magic del contenedor de Swift Backup.
pub const SBA1_MAGIC: &[u8; 4] = b"SBA1";
/// Magic del payload TAR dentro del contenedor.
pub const SBA_SWIFTTAR_MAGIC: &[u8; 12] = b"SBA_SWIFTTAR";
/// Tamaños de cabecera medidos en el escritor nativo.
pub const TAMANOS_CABECERA: &[usize] = &[96, 144];
/// Domain labels for the AAD and nonce of each chunk (measurements).
pub const ETIQUETA_AAD: &str = "SBA1-AEGIS256-entry-chunk-aad-v1";
pub const ETIQUETA_NONCE: &str = "SBA1-AEGIS256-entry-chunk-nonce-v1";
/// KDF method identifiers measured on the writer.
pub const KDF_ARGON2ID: u32 = 1;
pub const KDF_AEGIS256: u32 = 4;

/// Cabecera de un contenedor `SBA1`, **sin interpretar los campos**.
///
/// `campos` son las candidatas big-endian que el módulo extrae del bloque de
/// header (offset, value). They are there to be able to match them with a real file,
/// no como formato congelado.
#[derive(Debug, Clone)]
pub struct CabeceraSba1 {
    /// Magic detectado: `SBA1` o `SBA_SWIFTTAR`.
    pub magic: String,
    /// Deducted header size (96, 144 or as declared).
    pub tamano: usize,
    /// Bytes crudos de la cabecera.
    pub crudo: Vec<u8>,
    /// Candidatas big-endian: (desplazamiento, valor).
    pub campos: Vec<(usize, u64)>,
}

/// Does the file start with a Swift Backup magic?
pub fn es_sba1(bytes: &[u8]) -> bool {
    bytes.starts_with(SBA1_MAGIC) || bytes.starts_with(SBA_SWIFTTAR_MAGIC)
}

/// Lee la cabecera de un contenedor `SBA1`.
///
/// It does not interpret the fields: it **inspects** them. The header size is
/// deduced from the block itself (the value 96 or 144 appears as u16/u32
/// big-endian right after the magic) and, if it does not appear, 96 is assumed.
pub fn leer_cabecera(bytes: &[u8]) -> Result<CabeceraSba1, String> {
    // Magic is the main discriminant: you look before length
    // so that the error says *what* it is not, not just how much it measures.
    let magic = if bytes.starts_with(SBA1_MAGIC) {
        "SBA1".to_string()
    } else if bytes.starts_with(SBA_SWIFTTAR_MAGIC) {
        "SBA_SWIFTTAR".to_string()
    } else if bytes.len() < 4 {
        return Err(format!(
            "el fichero es demasiado corto ({} bytes)",
            bytes.len()
        ));
    } else {
        return Err(format!(
            "magic desconocido: {:02x?} (se esperaba SBA1 o SBA_SWIFTTAR)",
            &bytes[..4]
        ));
    };
    if bytes.len() < 16 {
        return Err(format!("cabecera truncada: sólo {} bytes", bytes.len()));
    }

    // Header size: looking for 96 or 144 as a big-endian integer in the
    // first 16 bytes (offsets 4, 6 and 8 are the writer's candidates).
    let mut tamano = TAMANOS_CABECERA[0];
    for off in [4usize, 6, 8] {
        if off + 2 <= bytes.len() {
            let v = u16::from_be_bytes([bytes[off], bytes[off + 1]]) as usize;
            if TAMANOS_CABECERA.contains(&v) {
                tamano = v;
                break;
            }
        }
    }
    if let Some(v) = off_declara96_o_144(bytes) {
        tamano = v;
    }

    let crudo = bytes[..tamano.min(bytes.len())].to_vec();
    let campos = candidatas_big_endian(&crudo);
    Ok(CabeceraSba1 {
        magic,
        tamano,
        crudo,
        campos,
    })
}

/// Look for a u32/u64 big-endian worth 96 or 144 near the beginning.
fn off_declara96_o_144(bytes: &[u8]) -> Option<usize> {
    for off in 0..bytes.len().min(16).saturating_sub(3) {
        let v = u32::from_be_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        if v == 96 || v == 144 {
            return Some(v as usize);
        }
    }
    None
}

/// Candidatas de campo big-endian: u32 en cada offset par y u64 en cada
/// offset multiple of 8. Used to match a real file.
fn candidatas_big_endian(crudo: &[u8]) -> Vec<(usize, u64)> {
    let mut out = Vec::new();
    for off in (0..crudo.len().saturating_sub(3)).step_by(2) {
        let v = u32::from_be_bytes([crudo[off], crudo[off + 1], crudo[off + 2], crudo[off + 3]]);
        out.push((off, v as u64));
    }
    for off in (0..crudo.len().saturating_sub(7)).step_by(8) {
        let mut b = [0u8; 8];
        b.copy_from_slice(&crudo[off..off + 8]);
        out.push((off, u64::from_be_bytes(b)));
    }
    out
}

/// Locates the payload (compressed TAR) from the header size.
pub fn localizar_payload<'a>(bytes: &'a [u8], tamano_cabecera: usize) -> Option<&'a [u8]> {
    if bytes.len() <= tamano_cabecera {
        return None;
    }
    Some(&bytes[tamano_cabecera..])
}

/// Descomprime el payload (ZSTD) y devuelve el TAR plano.
pub fn descomprimir_payload(bytes: &[u8], max_salida: usize) -> Result<Vec<u8>, String> {
    let cab = leer_cabecera(bytes)?;
    let payload = localizar_payload(bytes, cab.tamano)
        .ok_or_else(|| "el fichero no tiene payload tras la cabecera".to_string())?;
    zstd::descomprimir(payload, max_salida)
}

/// Read the file inventory of a Swift backup: ZSTD → TAR → entries.
pub fn leer_tar_zstd(bytes: &[u8], max_salida: usize) -> Result<Vec<EntradaTar>, String> {
    let tar = descomprimir_payload(bytes, max_salida)?;
    leer_tar(&tar)
}

/// Extracts the contents of a Swift backup to disk (ZSTD → TAR → files).
pub fn extraer_tar_zstd(
    bytes: &[u8],
    dest: &Path,
    max_salida: usize,
) -> Result<Vec<String>, String> {
    let tar = descomprimir_payload(bytes, max_salida)?;
    let mut escritos = Vec::new();
    for e in leer_tar(&tar)? {
        if e.tipo != b'0' {
            continue; // sólo ficheros regulares
        }
        let rel = std::path::PathBuf::from(&e.nombre);
        let destino = dest.join(&rel);
        if let Some(dir) = destino.parent() {
            std::fs::create_dir_all(dir).map_err(|er| format!("mkdir {:?}: {er}", dir))?;
        }
        std::fs::write(&destino, &e.datos).map_err(|er| format!("write {:?}: {er}", destino))?;
        escritos.push(rel.to_string_lossy().to_string());
    }
    Ok(escritos)
}

/// Readable report of a container: what magic, what header size and what
/// field candidates. Intended to be pasted into a report when a
/// `.dat` real.
pub fn informe_contenedor(bytes: &[u8]) -> Result<String, String> {
    let cab = leer_cabecera(bytes)?;
    let mut s = String::new();
    s.push_str(&format!("magic: {}\n", cab.magic));
    s.push_str(&format!("tamaño de cabecera: {}\n", cab.tamano));
    s.push_str(&format!("bytes crudos: {}\n", hex(&cab.crudo)));
    s.push_str("candidatas big-endian (offset: valor):\n");
    for (off, v) in &cab.campos {
        // Only those that "look like" fields: no 0 or absurd values.
        if *v != 0 && *v < 1 << 32 {
            s.push_str(&format!("  {off:3}: {v}\n"));
        }
    }
    Ok(s)
}

/// Hexadecimal en minúsculas.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
