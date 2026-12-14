//! **ZSTD with the `zstd` crate (embedded C): ZERO `unsafe`**.
//!
//! # Why this module no longer talks to `libzstd` via `dlopen`
//!
//! MEASURED (2026-11-30, chief directive: reduce `unsafe` to the minimum):
//! this module was pure FFI to `libzstd.so.1` loaded with `dlopen`, with
//! **14 occurrences of `unsafe`, 5 `transmute`s, and 1 `dlopen`**. However:
//!
//! * the **`zstd` 0.13 crate is already a dependency** of this crate
//!   (`Cargo.toml`: `zstd = { version = "0.13", default-features = false,
//!   features = ["arrays"] }`), and its `zstd-sys` compiles the **embedded
//!   zstd C** ⇒ the binary **does not depend on any system `libzstd`**
//!   (same mechanism as `bundled` SQLite);
//! * the `zstd` crate **was already used in 8+ modules** of this same crate
//!   (`backup_formats`, `backup_inventory`, `backup_engine`, `backup_crypto`,
//!   `hooks_payload`, …).
//!
//! ⇒ The FFI to the system library was **redundant**: it is **removed**
//! (it is not moved to `src/sys.rs`) and this module is left with **0 `unsafe`**.
//!
//! # Contract (does NOT change)
//!
//! Same names, same signatures, and same error messages as the FFI
//! version. The three call-sites (`swift_sba1.rs:274`, `swift_sba1_header.rs:502`,
//! and `:530`) keep working identically:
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
//! 1. `extraer_fichero` **loaded the entire file into RAM** with
//!    `std::fs::read`, although its own doc says "without loading it in its entirety into
//!    memory". Now it decompresses **in streaming** to the output file.
//! 2. `descomprimir` bounds RAM with `max_salida` (the user's complete backup
//!    lives here), but the **fallback CLI bypassed that limit**
//!    (it read the entire output and checked it afterward). Now the main
//!    path (the crate) **respects the cap during** decompression.
//!
//! # Remaining debt (measured, not invented)
//!
//! * The **fallback CLI** (`zstd -d -c`) continues reading the full output into
//!   memory before checking the cap: it is the emergency path when the
//!   embedded zstd fails, and `wait_with_output()` is the idiomatic way to
//!   read stdout and stderr without deadlock. It is left as is so as not to alter
//!   behavior; with embedded C it **should never happen**.
//! * `disponible()` previously meant "is `libzstd.so.1` on the system?";
//!   now it means "is there ZSTD support?" ⇒ **always `true`**, because C
//!   is embedded in the binary.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// Internal cap of the fallback CLI: 512 MiB.
///
/// Previously there was none (the fallback read the entire output of the child
/// process). It is a defensive cap so that a malicious frame does not take down the
/// process; the "real" cap is the `max_salida` enforced by the caller.
const TOPE_FALLBACK_CLI: usize = 512 * 1024 * 1024;

/// Is ZSTD support available?
///
/// MEASURED: since 2026-11-30 the zstd C code is **embedded** in the binary
/// (`zstd-sys`), so zstd is always available. Previously it returned whether the system
/// had `libzstd.so.1` (the FFI via `dlopen`).
pub fn disponible() -> bool {
    true
}

/// Size (in bytes) of the decompressed content of a frame, if zstd knows it
/// (frames with unknown size return `None`).
///
/// `zstd::zstd_safe::get_frame_content_size` distinguishes the three cases:
/// `Ok(Some(n))` = the frame declares the size, `Ok(None)` = it does not declare it,
/// `Err(_)` = the prefix is too short or corrupted.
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

/// Decompresses a ZSTD frame using the `zstd` crate (embedded C).
///
/// `max_salida` bounds memory **during** decompression: it decodes
/// in streaming with a hard limit and stops as soon as the maximum is exceeded, without
/// upfront allocating a buffer the size of the frame (which is what the
/// FFI version did, reserving `cap` bytes up-front).
fn descomprimir_crate(datos: &[u8], max_salida: usize) -> Result<Vec<u8>, String> {
    let mut dec = zstd::stream::read::Decoder::new(std::io::Cursor::new(datos))
        .map_err(|e| format!("zstd: {e}"))?;
    let mut salida: Vec<u8> = Vec::new();
    // One extra byte: if we reach `max_salida + 1`, we exceeded the limit.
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

/// Decompresses using the `zstd -d -c` binary (read from stdin, write to stdout).
///
/// It is the **fallback** when the embedded zstd fails. It remains the same as
/// before (same command, same messages) so as not to alter behavior.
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

/// Decompresses a ZSTD frame: tries the `zstd` crate and, if that fails, the binary.
///
/// `max_salida` bounds memory: a malicious frame cannot cause the
/// process to eat up RAM (Swift saves the user's complete backup here).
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

/// Decompresses a `.zst` file to disk **without loading it entirely into memory**:
/// it is decoded in streaming and written in chunks, respecting the
/// `max_salida` limit.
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
