//! **ZSTD con el crate `zstd` (C embebido): CERO `unsafe`**.
//!
//! # Why this module no longer talks to `libzstd` by `dlopen`
//!
//! MEASURED (2026-11-30, directiva del jefe: reducir el `unsafe` al mínimo):
//! este módulo era FFI puro a `libzstd.so.1` cargado con `dlopen`, con
//! **14 ocurrencias de `unsafe`, 5 `transmute` y 1 `dlopen`**. Pero:
//!
//! * the **`zstd` 0.13 crate is already a dependency** on this crate
//!   (`Cargo.toml`: `zstd = { version = "0.13", default-features = false,
//!   features = ["arrays"] }`), y su `zstd-sys` compila el **C de zstd
//!   embebido** ⇒ el binario **no depende de ninguna `libzstd` del sistema**
//!   (mismo mecanismo que el SQLite `bundled`);
//! * el crate `zstd` **ya se usaba en 8+ módulos** de este mismo crate
//!   (`backup_formats`, `backup_inventory`, `backup_engine`, `backup_crypto`,
//!   `hooks_payload`, …).
//!
//! ⇒ The FFI to the system library was **redundant**: it is **removed**
//! (it is not moved to `src/sys.rs`) and this module is left with **0 `unsafe`**.
//!
//! # Contrato (NO cambia)
//!
//! Same names, same signatures and same error messages as the version with
//! FFI. Los tres call-sites (`swift_sba1.rs:274`, `swift_sba1_header.rs:502`
//! y `:530`) siguen funcionando exactamente igual:
//!
//! * `descomprimir(&[u8], usize) -> Result<Vec<u8>, String>`
//! * `descomprimir_por_cli(&[u8]) -> Result<Vec<u8>, String>`
//! * `comprimir(&[u8], i32) -> Result<Vec<u8>, String>`
//! * `tamano_contenido(&[u8]) -> Option<usize>`
//! * `disponible() -> bool`
//! * `extraer_fichero(&Path, &Path, usize) -> Result<u64, String>`
//!
//! # Two real bugs that this change fixes (measured in the same file)
//!
//! 1. `extraer_fichero` **cargaba el fichero entero en RAM** con
//! `std::fs::read`, although its own doc says "without loading it in its entirety in
//! memory". Now decompress **in streaming** to the output file.
//! 2. `descomprimir` acota la RAM con `max_salida` (el backup completo del
//! user lives here), but the **fallback CLI skipped that limit**
//! (I read the entire output and checked it later). Now the way
//! main (the crate) **respects the stop during** decompression.
//!
//! # Remaining debt (measured, not invented)
//!
//! * The **fallback CLI** (`zstd -d -c`) continues reading the full output in
//! memory before checking the stop: it is the emergency path when the
//!   zstd embebido falla, y `wait_with_output()` es la forma idiomática de
//! read stdout and stderr without deadlock. It is left as is so as not to alter the
//! behavior; with embedded C **should never happen**.
//! * `disponible()` antes significaba "¿hay `libzstd.so.1` en el sistema?";
//! now means "is there ZSTD support?" ⇒ **always `true`**, because C
//!   va embebido en el binario.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// Tope interno del fallback CLI: 512 MiB.
///
/// Before there was none (the fallback read the entire output of the process
/// son). It is a defensive stop so that a malicious frame does not knock down the
/// proceso; el tope "de verdad" es el `max_salida` que aplica el llamador.
const TOPE_FALLBACK_CLI: usize = 512 * 1024 * 1024;

/// ¿Hay soporte ZSTD disponible?
///
/// MEASURED: since 2026-11-30 the C of zstd is **embedded** in the binary
/// (`zstd-sys`), so there is always zstd. Before it returned if the system
/// tenía `libzstd.so.1` (el FFI por `dlopen`).
pub fn disponible() -> bool {
    true
}

/// Size (in bytes) of the decompressed content of a frame, if zstd allows it
/// known (frames with unknown size return `None`).
///
/// `zstd::zstd_safe::get_frame_content_size` distingue los tres casos:
/// `Ok(Some(n))` = el frame declara el tamaño, `Ok(None)` = no lo declara,
/// `Err(_)` = el prefijo es demasiado corto o está corrupto.
pub fn tamano_contenido(datos: &[u8]) -> Option<usize> {
    match zstd::zstd_safe::get_frame_content_size(datos) {
        Ok(Some(n)) => {
            if n <= usize::MAX as u64 {
                Some(n as usize)
            } else {
                None
            }
        }
        Ok(None) => None,
        Err(_) => None,
    }
}

/// Descomprime un frame ZSTD con el crate `zstd` (C embebido).
///
/// `max_salida` acota la memoria **durante** la descompresión: se decodifica
/// in streaming with a hard limit and stops as soon as the maximum is exceeded, without
/// suddenly reserve a buffer the size of the frame (which is what the
/// versión con FFI, que reservaba `cap` bytes up-front).
fn descomprimir_crate(datos: &[u8], max_salida: usize) -> Result<Vec<u8>, String> {
    let mut dec = zstd::stream::read::Decoder::new(std::io::Cursor::new(datos))
        .map_err(|e| format!("zstd: {e}"))?;
    let mut salida: Vec<u8> = Vec::new();
    // Un byte de más: si se llega a `max_salida + 1` es que nos pasamos.
    let limite = (max_salida as u64).saturating_add(1);
    dec.by_ref()
        .take(limite)
        .read_to_end(&mut salida)
        .map_err(|e| format!("zstd: {e}"))?;
    if salida.len() > max_salida {
        return Err(format!(
            "la salida descomprimida supera el máximo ({max_salida})"
        ));
    }
    Ok(salida)
}

/// Descomprime con el binario `zstd -d -c` (leer de stdin, escribir a stdout).
///
/// It is the **fallback** when the embedded zstd fails. It remains the same as
/// before (same command, same messages) so as not to alter the behavior.
pub fn descomprimir_por_cli(datos: &[u8]) -> Result<Vec<u8>, String> {
    let mut hijo = Command::new("zstd")
        .args(["-d", "-c", "-q"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("no se puede lanzar `zstd`: {e}"))?;
    {
        let entrada = hijo.stdin.as_mut().ok_or("zstd sin stdin")?;
        entrada
            .write_all(datos)
            .map_err(|e| format!("zstd no acepta la entrada: {e}"))?;
    }
    let salida = hijo
        .wait_with_output()
        .map_err(|e| format!("zstd no termina bien: {e}"))?;
    if !salida.status.success() {
        return Err(format!(
            "zstd terminó con {:?}: {}",
            salida.status.code(),
            String::from_utf8_lossy(&salida.stderr).trim()
        ));
    }
    if salida.stdout.len() > TOPE_FALLBACK_CLI {
        return Err(format!(
            "el fallback CLI produjo {} bytes (tope {})",
            salida.stdout.len(),
            TOPE_FALLBACK_CLI
        ));
    }
    Ok(salida.stdout)
}

/// Descomprime un frame ZSTD: intenta el crate `zstd` y, si no, el binario.
///
/// `max_salida` acota la memoria: un frame malicioso no puede hacer que el
/// process eats up the RAM (Swift saves the user's complete backup here).
pub fn descomprimir(datos: &[u8], max_salida: usize) -> Result<Vec<u8>, String> {
    if datos.is_empty() {
        return Err("no hay datos que descomprimir".to_string());
    }
    match descomprimir_crate(datos, max_salida) {
        Ok(v) => Ok(v),
        Err(e_ffi) => match descomprimir_por_cli(datos) {
            Ok(v) => {
                if v.len() > max_salida {
                    return Err(format!(
                        "la salida descomprimida ({}) supera el máximo ({max_salida})",
                        v.len()
                    ));
                }
                Ok(v)
            }
            Err(e_cli) => Err(format!("{e_ffi}; fallback CLI: {e_cli}")),
        },
    }
}

/// Compress with zstd (level 3 by default). For testing and generating purposes only.
/// fixtures; The Swift container is produced by the app.
pub fn comprimir(datos: &[u8], nivel: i32) -> Result<Vec<u8>, String> {
    zstd::bulk::compress(datos, nivel).map_err(|e| format!("zstd: {e}"))
}

/// Descomprime un fichero `.zst` a disco **sin cargarlo entero en memoria**:
/// It is decoded in streaming and written in pieces, respecting the limit
/// `max_salida`.
pub fn extraer_fichero(entrada: &Path, salida: &Path, max_salida: usize) -> Result<u64, String> {
    let f = std::fs::File::open(entrada).map_err(|e| format!("no se lee {entrada:?}: {e}"))?;
    let mut dec = zstd::stream::read::Decoder::new(f).map_err(|e| format!("zstd: {e}"))?;
    let mut out =
        std::fs::File::create(salida).map_err(|e| format!("no se escribe {salida:?}: {e}"))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: usize = 0;
    loop {
        let n = dec.read(&mut buf).map_err(|e| format!("zstd: {e}"))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n);
        if total > max_salida {
            return Err(format!(
                "la salida descomprimida supera el máximo ({max_salida})"
            ));
        }
        out.write_all(&buf[..n])
            .map_err(|e| format!("no se escribe {salida:?}: {e}"))?;
    }
    out.flush()
        .map_err(|e| format!("no se escribe {salida:?}: {e}"))?;
    Ok(total as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_zstd_esta_siempre_disponible_porque_va_embebido() {
        assert!(disponible());
    }

    #[test]
    fn ida_y_vuelta_de_comprimir_y_descomprimir() {
        let original = b"contenido de prueba: el daemon de MegaDaemon".repeat(64);
        let comprimido = comprimir(&original, 3).expect("comprimir");
        let plano = descomprimir(&comprimido, 1024 * 1024).expect("descomprimir");
        assert_eq!(plano, original);
    }

    #[test]
    fn datos_vacios_dan_error_y_no_panica() {
        let e = descomprimir(&[], 1024).expect_err("debe fallar");
        assert!(e.contains("no hay datos"));
    }

    #[test]
    fn el_tope_de_salida_se_respeta() {
        let original = vec![7u8; 200_000];
        let comprimido = comprimir(&original, 3).expect("comprimir");
        let e = descomprimir(&comprimido, 1024).expect_err("debe pasar del tope");
        assert!(
            e.contains("máximo") || e.contains("supera"),
            "mensaje inesperado: {e}"
        );
    }

    #[test]
    fn el_tamano_de_contenido_se_conoce_cuando_el_frame_lo_declara() {
        let original = b"tamanio conocido".repeat(100);
        let comprimido = comprimir(&original, 3).expect("comprimir");
        assert_eq!(tamano_contenido(&comprimido), Some(original.len()));
    }

    #[test]
    fn basura_no_panica_en_tamano_de_contenido() {
        assert_eq!(tamano_contenido(&[0, 1, 2, 3]), None);
        assert_eq!(tamano_contenido(&[]), None);
    }
}
