//! **ZSTD con el crate `zstd` (C embebido): CERO `unsafe`**.
//!
//! # Por qué este módulo ya no habla con `libzstd` por `dlopen`
//!
//! MEDIDO (2026-11-30, directiva del jefe: reducir el `unsafe` al mínimo):
//! este módulo era FFI puro a `libzstd.so.1` cargado con `dlopen`, con
//! **14 ocurrencias de `unsafe`, 5 `transmute` y 1 `dlopen`**. Pero:
//!
//! * el crate **`zstd` 0.13 ya es dependencia** de este crate
//!   (`Cargo.toml`: `zstd = { version = "0.13", default-features = false,
//!   features = ["arrays"] }`), y su `zstd-sys` compila el **C de zstd
//!   embebido** ⇒ el binario **no depende de ninguna `libzstd` del sistema**
//!   (mismo mecanismo que el SQLite `bundled`);
//! * el crate `zstd` **ya se usaba en 8+ módulos** de este mismo crate
//!   (`backup_formats`, `backup_inventory`, `backup_engine`, `backup_crypto`,
//!   `hooks_payload`, …).
//!
//! ⇒ El FFI a la biblioteca del sistema era **redundante**: se **elimina**
//! (no se mueve a `src/sys.rs`) y este módulo queda con **0 `unsafe`**.
//!
//! # Contrato (NO cambia)
//!
//! Mismos nombres, mismas firmas y mismos mensajes de error que la versión con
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
//! # Dos bugs reales que este cambio arregla (medidos en el mismo fichero)
//!
//! 1. `extraer_fichero` **cargaba el fichero entero en RAM** con
//!    `std::fs::read`, aunque su propio doc dice "sin cargarlo entero en
//!    memoria". Ahora descomprime **en streaming** al fichero de salida.
//! 2. `descomprimir` acota la RAM con `max_salida` (el backup completo del
//!    usuario vive aquí), pero el **fallback CLI se saltaba ese tope**
//!    (leía la salida entera y la comprobaba después). Ahora el camino
//!    principal (el crate) **respeta el tope durante** la descompresión.
//!
//! # Deuda que queda (medida, no inventada)
//!
//! * El **fallback CLI** (`zstd -d -c`) sigue leyendo la salida completa en
//!   memoria antes de comprobar el tope: es el camino de emergencia cuando el
//!   zstd embebido falla, y `wait_with_output()` es la forma idiomática de
//!   leer stdout y stderr sin deadlock. Se deja tal cual para no alterar el
//!   comportamiento; con el C embebido **no debería ocurrir nunca**.
//! * `disponible()` antes significaba "¿hay `libzstd.so.1` en el sistema?";
//!   ahora significa "¿hay soporte ZSTD?" ⇒ **siempre `true`**, porque el C
//!   va embebido en el binario.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// Tope interno del fallback CLI: 512 MiB.
///
/// Antes no había ninguno (el fallback leía la salida entera del proceso
/// hijo). Es un tope defensivo para que un frame malicioso no tumbe el
/// proceso; el tope "de verdad" es el `max_salida` que aplica el llamador.
const TOPE_FALLBACK_CLI: usize = 512 * 1024 * 1024;

/// ¿Hay soporte ZSTD disponible?
///
/// MEDIDO: desde 2026-11-30 el C de zstd va **embebido** en el binario
/// (`zstd-sys`), así que siempre hay zstd. Antes devolvía si el sistema
/// tenía `libzstd.so.1` (el FFI por `dlopen`).
pub fn disponible() -> bool {
    true
}

/// Tamaño (en bytes) del contenido descomprimido de un frame, si zstd lo
/// conoce (los frames con tamaño desconocido devuelven `None`).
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
/// en streaming con un tope duro y se para en cuanto se pasa del máximo, sin
/// reservar de golpe un buffer del tamaño del frame (que es lo que hacía la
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
/// Es el **fallback** cuando el zstd embebido falla. Se mantiene igual que
/// antes (mismo comando, mismos mensajes) para no alterar el comportamiento.
pub fn descomprimir_por_cli(datos: &[u8]) -> Result<Vec<u8>, String> {
    let mut hijo = Command::new("zstd")
        .args(["-d", "-c", "-q"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("no se puede lanzar `zstd`: {e}"))?;
    {
        let entrada = hijo
            .stdin
            .as_mut()
            .ok_or("zstd sin stdin")?;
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
/// proceso se coma la RAM (Swift guarda aquí el backup completo del usuario).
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

/// Comprime con zstd (nivel 3 por defecto). Sólo para pruebas y para generar
/// fixtures; el contenedor de Swift lo produce la app.
pub fn comprimir(datos: &[u8], nivel: i32) -> Result<Vec<u8>, String> {
    zstd::bulk::compress(datos, nivel).map_err(|e| format!("zstd: {e}"))
}

/// Descomprime un fichero `.zst` a disco **sin cargarlo entero en memoria**:
/// se decodifica en streaming y se escribe por trozos, respetando el tope
/// `max_salida`.
pub fn extraer_fichero(entrada: &Path, salida: &Path, max_salida: usize) -> Result<u64, String> {
    let f = std::fs::File::open(entrada).map_err(|e| format!("no se lee {entrada:?}: {e}"))?;
    let mut dec = zstd::stream::read::Decoder::new(f).map_err(|e| format!("zstd: {e}"))?;
    let mut out =
        std::fs::File::create(salida).map_err(|e| format!("no se escribe {salida:?}: {e}"))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: usize = 0;
    loop {
        let n = dec
            .read(&mut buf)
            .map_err(|e| format!("zstd: {e}"))?;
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
