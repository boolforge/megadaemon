//! `mobile::restaurar` — restaurar ficheros desde un backup y **verificarlos**.
//!
//! POR QUÉ EXISTE
//! ---------------
//! MEASURED (2026-11-30, móvil SM-G998B): el daemon subía ficheros al móvil y
//! el que subía **no comprobaba** que lo que había quedado en disco fuera lo
//! que se quería subir (una subida interrumpida dejaba el fichero a medias y
//! nadie se enteraba).
//!
//! LAS TRES REGLAS
//! ---------------
//! 1. **NUNCA se restaura un backup que no cuadra**: si el SHA-256 del
//!    origen no es el esperado, se devuelve [`Resultado::Fallo`] y **no se
//!    toca** el destino (un backup corrupto no puede pisar lo bueno).
//! 2. **IDEMPOTENTE**: si el destino ya tiene ese contenido, no se escribe
//!    nada ([`Resultado::SinCambio`]) ⇒ se puede llamar cada minuto.
//! 3. **Escritura ATÓMICA**: el destino aparece completo o no aparece
//!    nunca (nadie lee un fichero a medio escribir).

use crate::mobile::local::sha256_de;
use crate::mobile::verificar::ruta_segura;
use crate::self_update::sha256_hex;
use std::collections::BTreeMap;
use std::path::Path;

/// El resultado de restaurar un fichero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resultado {
    /// Ya estaba bien: no se ha tocado nada.
    SinCambio,
    /// Se ha restaurado (el contenido ya es el esperado).
    Restaurado,
    /// No se ha podido restaurar (y por qué).
    Fallo(String),
}

impl Resultado {
    /// ¿Ha quedado todo bien (restaurado o sin cambios)?
    pub fn es_exito(&self) -> bool {
        matches!(self, Resultado::SinCambio | Resultado::Restaurado)
    }

    /// La línea del informe.
    pub fn linea(&self, ruta: &str) -> String {
        match self {
            Resultado::SinCambio => format!("ok        {ruta}"),
            Resultado::Restaurado => format!("restaurado {ruta}"),
            Resultado::Fallo(m) => format!("fallo     {ruta}: {m}"),
        }
    }
}

/// Restaura **un** fichero desde el backup.
///
/// * `origen`: el fichero del backup.
/// * `destino`: donde debe quedar.
/// * `sha_esperado`: el SHA-256 que debe tener el fichero restaurado.  Si el
///   origen no lo tiene, **no se restaura** (ver la regla 1 de arriba).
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

/// Restaura un **árbol** entero desde el backup, guiado por un manifiesto.
///
/// El manifiesto es ruta relativa → SHA-256 (el de
/// [`crate::mobile::verificar::leer_manifiesto`]).  Devuelve **una línea por
/// fichero** del manifiesto.
///
/// Las rutas **inseguras** (`..` o absolutas) se rechazan: un manifiesto
/// manipulado no puede escribir fuera del destino.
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
        // Lo que había sigue ahí.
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
        // salen ORDENADAS por ruta ("../fuera.txt" ANTES que "a.txt"), no en
        // el orden del manifiesto: el test pedía la posición equivocada.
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
