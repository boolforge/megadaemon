//! `mobile::restaurar` — restaurar ficheros desde un backup y **verificarlos**.
//!
//! POR QUÉ EXISTE
//! ---------------
//! MEASURED (2026-11-30, mobile SM-G998B): the daemon uploaded files to the mobile and
//! The uploader **did not check** that what had been left on the disk was what
//! that you wanted to upload (an interrupted upload left the file halfway and
//! nadie se enteraba).
//!
//! LAS TRES REGLAS
//! ---------------
//! 1. **A backup that doesn't match is NEVER restored**: if the SHA-256 of the
//!    origen no es el esperado, se devuelve [`Resultado::Fallo`] y **no se
//! touches** the destiny (a corrupt backup cannot step on the good).
//! 2. **IDEMPOTENT**: if the destination already has that content, it is not written
//!    nada ([`Resultado::SinCambio`]) ⇒ se puede llamar cada minuto.
//! 3. **Escritura ATÓMICA**: el destino aparece completo o no aparece
//! never (no one reads a half-written file).

use crate::mobile::local::sha256_de;
use crate::mobile::verificar::ruta_segura;
use crate::self_update::sha256_hex;
use std::collections::BTreeMap;
use std::path::Path;

/// The result of restoring a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resultado {
    /// It was fine: nothing was touched.
    SinCambio,
    /// It has been restored (the content is now as expected).
    Restaurado,
    /// No se ha podido restaurar (y por qué).
    Fallo(String),
}

impl Resultado {
    /// Has everything turned out well (restored or unchanged)?
    pub fn es_exito(&self) -> bool {
        matches!(self, Resultado::SinCambio | Resultado::Restaurado)
    }

    /// The report line.
    pub fn linea(&self, ruta: &str) -> String {
        match self {
            Resultado::SinCambio => format!("ok        {ruta}"),
            Resultado::Restaurado => format!("restaurado {ruta}"),
            Resultado::Fallo(m) => format!("fallo     {ruta}: {m}"),
        }
    }
}

/// Restore **a** file from backup.
///
/// * `origen`: el fichero del backup.
/// * `destino`: donde debe quedar.
/// * `sha_esperado`: el SHA-256 que debe tener el fichero restaurado.  Si el
/// origin does not have it, **it is not restored** (see rule 1 above).
/// * `modo`: el modo del fichero restaurado (`0o755` para los binarios,
///   `0o644` para el resto).
pub fn restaurar(
    origen: &Path,
    destino: &Path,
    sha_esperado: Option<&str>,
    modo: u32,
) -> Resultado {
    let datos = match std::fs::read(origen) {
        Ok(d) => d,
        Err(e) => return Resultado::Fallo(format!("leer {}: {e}", origen.display())),
    };
    let sha_origen = sha256_hex(&datos);
    if let Some(esperado) = sha_esperado {
        if sha_origen != esperado {
            return Resultado::Fallo(format!(
                "sha del origen {sha_origen} != esperado {esperado}"
            ));
        }
    }
    if let Some(sha_destino) = sha256_de(destino) {
        if sha_destino == sha_origen {
            return Resultado::SinCambio;
        }
    }
    match crate::util_fs::write_atomic(destino, &datos, modo) {
        Ok(()) => Resultado::Restaurado,
        Err(e) => Resultado::Fallo(e),
    }
}

/// Restore an entire **tree** from backup, guided by a manifest.
///
/// El manifiesto es ruta relativa → SHA-256 (el de
/// [`crate::mobile::verificar::leer_manifiesto`]).  Devuelve **una línea por
/// manifest file**.
///
/// Las rutas **inseguras** (`..` o absolutas) se rechazan: un manifiesto
/// manipulated cannot write outside the destination.
pub fn restaurar_arbol(
    backup: &Path,
    destino: &Path,
    manifiesto: &BTreeMap<String, String>,
    modo: u32,
) -> Vec<String> {
    let mut out = Vec::new();
    for (ruta, sha) in manifiesto {
        if !ruta_segura(ruta) {
            out.push(format!("fallo     {ruta}: ruta insegura"));
            continue;
        }
        let origen = backup.join(ruta);
        let final_ = destino.join(ruta);
        let r = restaurar(&origen, &final_, Some(sha), modo);
        out.push(r.linea(ruta));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temporal(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "md-movil-restaurar-{nombre}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("temp");
        d
    }

    #[test]
    fn restaura_el_fichero_que_falta() {
        let d = temporal("falta");
        let origen = d.join("bk/a.txt");
        let destino = d.join("dst/a.txt");
        std::fs::create_dir_all(origen.parent().expect("p")).expect("dir");
        std::fs::create_dir_all(destino.parent().expect("p")).expect("dir");
        std::fs::write(&origen, b"contenido").expect("origen");

        let r = restaurar(&origen, &destino, Some(&sha256_hex(b"contenido")), 0o644);
        assert_eq!(r, Resultado::Restaurado);
        assert_eq!(
            std::fs::read_to_string(&destino).expect("leer"),
            "contenido"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn la_segunda_restaura_no_toca_nada() {
        let d = temporal("idempotente");
        let origen = d.join("bk/a.txt");
        let destino = d.join("dst/a.txt");
        std::fs::create_dir_all(origen.parent().expect("p")).expect("dir");
        std::fs::create_dir_all(destino.parent().expect("p")).expect("dir");
        std::fs::write(&origen, b"contenido").expect("origen");

        assert_eq!(
            restaurar(&origen, &destino, Some(&sha256_hex(b"contenido")), 0o644),
            Resultado::Restaurado
        );
        assert_eq!(
            restaurar(&origen, &destino, Some(&sha256_hex(b"contenido")), 0o644),
            Resultado::SinCambio
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn un_backup_que_no_cuadra_no_pisa_nada() {
        let d = temporal("corrupto");
        let origen = d.join("bk/a.txt");
        let destino = d.join("dst/a.txt");
        std::fs::create_dir_all(origen.parent().expect("p")).expect("dir");
        std::fs::create_dir_all(destino.parent().expect("p")).expect("dir");
        std::fs::write(&origen, b"contenido").expect("origen");
        std::fs::write(&destino, b"bueno").expect("destino");

        let r = restaurar(&origen, &destino, Some("0000"), 0o644);
        assert!(matches!(r, Resultado::Fallo(_)));
        assert!(!r.es_exito());
        // What was there is still there.
        assert_eq!(std::fs::read_to_string(&destino).expect("leer"), "bueno");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn restaurar_arbol_rechaza_las_rutas_inseguras() {
        let d = temporal("arbol");
        let backup = d.join("bk");
        let destino = d.join("dst");
        std::fs::create_dir_all(&backup).expect("bk");
        std::fs::create_dir_all(&destino).expect("dst");
        std::fs::write(backup.join("a.txt"), b"ok").expect("a");

        let manifiesto: BTreeMap<String, String> = [
            ("a.txt".to_string(), sha256_hex(b"ok")),
            ("../fuera.txt".to_string(), sha256_hex(b"ok")),
        ]
        .into_iter()
        .collect();

        let lineas = restaurar_arbol(&backup, &destino, &manifiesto, 0o644);
        assert_eq!(lineas.len(), 2);
        // MEASURED (2026-12-01): el manifiesto es un `BTreeMap` => las líneas
        // they come out ORDERED by path (../fuera.txt" BEFORE "a.txt"), not in
        // the order of the manifesto: the test asked for the wrong position.
        assert!(
            lineas.iter().any(|l| l.starts_with("restaurado a.txt")),
            "{lineas:?}"
        );
        assert!(
            lineas.iter().any(|l| l.contains("ruta insegura")),
            "{lineas:?}"
        );
        assert!(!destino.parent().expect("p").join("fuera.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
