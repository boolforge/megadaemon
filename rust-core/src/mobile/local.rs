//! `mobile::local` — el INVENTARIO local del móvil: la "foto" de un árbol.
//!
//! POR QUÉ EXISTE
//! ---------------
//! When the mobile daemon goes bad, the first question is NOT "what
//! happens?" but **"what is really installed?"**. This module responds to
//! that without launching **any** process: it only reads the file system and
//! calculates the SHA-256 of each file ⇒ works even if the daemon is
//! broken, which is just when it's needed.
//!
//! LA REGLA DE ORO (la misma que en `mobile::supervisor`)
//! ------------------------------------------------------
//! **Cero `Command::new`**: este módulo sólo *mira*.  Escribir es cosa de
//! [`crate::mobile::restaurar`] y [`crate::mobile::repair_environment`].
//!
//! WHY THE ORDER IS PART OF THE CONTRACT
//! --------------------------------------
//! La foto es un [`BTreeMap`] (no un `HashMap`): dos fotos del mismo árbol
//! They have to be **identical byte by byte** ⇒ so they are comparable between
//! executions and between mobiles (the inventory hash serves as a "fingerprint"
//! installation").

use crate::self_update::sha256_hex;
use crate::util_fs::walk_files;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The **PERSISTENT** prefix of the installation on Android.
///
/// MEASURED (2026-11-23): `/data/local/tmp` es **VOLÁTIL** (al reiniciar el
/// mobile disappears) ⇒ the supervisor kept relaunching and failing with
/// "no existe megadaemon-core".  Todo vive en `/data/adb/megadaemon`.
pub const PREFIJO_MOVIL: &str = "/data/adb/megadaemon";

/// An inventory entry (a regular file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entrada {
    /// The **RELATIVE** path to the root of the inventory.
    pub ruta: String,
    /// The size in bytes.
    pub tamano: u64,
    /// El modo (`0o7777`).
    pub modo: u32,
    /// El SHA-256 en hexadecimal (minúsculas).
    pub sha256: String,
}

/// El inventario de un árbol: ruta relativa → [`Entrada`].
pub type Foto = BTreeMap<String, Entrada>;

/// Take a photo of a file tree.
///
/// Files that cannot be read are **skipped** (they do not drop the
/// inventario): un `EACCES` en un fichero no significa que el resto esté mal.
/// Empty files **are** listed (with their empty sha).
pub fn foto(raiz: &Path) -> Foto {
    let mut ficheros: Vec<PathBuf> = Vec::new();
    walk_files(raiz, &mut ficheros);
    let mut out = Foto::new();
    for f in ficheros {
        let rel = match f.strip_prefix(raiz) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let ruta = rel.to_string_lossy().to_string();
        let tamano = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
        let modo = modo_de(&f);
        let sha256 = sha256_de(&f).unwrap_or_default();
        out.insert(
            ruta.clone(),
            Entrada {
                ruta,
                tamano,
                modo,
                sha256,
            },
        );
    }
    out
}

/// The SHA-256 in the photo, indexed by path (to compare with a
/// manifiesto).
pub fn shas(foto: &Foto) -> BTreeMap<String, String> {
    foto.iter()
        .map(|(k, v)| (k.clone(), v.sha256.clone()))
        .collect()
}

/// El SHA-256 de un fichero (`None` si no se puede leer).
pub fn sha256_de(ruta: &Path) -> Option<String> {
    let datos = std::fs::read(ruta).ok()?;
    Some(sha256_hex(&datos))
}

/// El modo de un fichero (`0o7777`); `0` si no se puede leer.
#[cfg(unix)]
pub fn modo_de(ruta: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(ruta)
        .map(|m| m.permissions().mode() & 0o7777)
        .unwrap_or(0)
}

/// El modo de un fichero (`0o7777`); `0` si no se puede leer.
#[cfg(not(unix))]
pub fn modo_de(_ruta: &Path) -> u32 {
    0
}

/// ¿Existe la ruta?
pub fn existe(ruta: &Path) -> bool {
    std::fs::metadata(ruta).is_ok()
}

/// Escribe un fichero de forma **ATÓMICA** (temporal + `rename`).
///
/// The destination appears **complete or never appears** ⇒ no one reads a file
/// half written (important with the status of the channel and with the
/// credenciales, que se escribe con `0600`).
pub fn escribir_atomico(ruta: &Path, contenido: &[u8], modo: u32) -> Result<(), String> {
    crate::util_fs::write_atomic(ruta, contenido, modo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("md-movil-local-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("temp");
        d
    }

    #[test]
    fn la_foto_lista_los_ficheros_con_su_sha() {
        let d = temporal("foto");
        std::fs::write(d.join("a.txt"), b"hola").expect("a");
        std::fs::create_dir_all(d.join("sub")).expect("sub");
        std::fs::write(d.join("sub/b.txt"), b"mundo").expect("b");

        let f = foto(&d);
        assert_eq!(f.len(), 2);
        assert_eq!(f.get("a.txt").expect("a.txt").sha256, sha256_hex(b"hola"));
        assert_eq!(f.get("a.txt").expect("a.txt").tamano, 4);
        assert!(f.contains_key("sub/b.txt"));

        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn la_foto_es_estable_entre_ejecuciones() {
        let d = temporal("estable");
        std::fs::write(d.join("a.txt"), b"hola").expect("a");
        let una = foto(&d);
        let otra = foto(&d);
        assert_eq!(una, otra);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sha_de_un_fichero_inexistente_es_none() {
        assert!(sha256_de(Path::new("/no/existe/jamas")).is_none());
    }

    #[test]
    fn escribir_atomico_deja_el_fichero_completo() {
        let d = temporal("atomic");
        let p = d.join("estado.json");
        escribir_atomico(&p, b"{}", 0o600).expect("escribir");
        assert_eq!(std::fs::read_to_string(&p).expect("leer"), "{}");
        assert!(existe(&p));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn modo_de_lee_el_modo_real() {
        use std::os::unix::fs::PermissionsExt;
        let d = temporal("modo");
        let p = d.join("x.sh");
        std::fs::write(&p, b"#!/bin/sh\n").expect("x");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(modo_de(&p), 0o755);
        let _ = std::fs::remove_dir_all(&d);
    }
}
