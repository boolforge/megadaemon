//! User dictionaries with byte limits: foreign configuration does not crash the daemon.
//!
//! ORIGEN (puerto directo): shuhei0866/koe, src/dictionary.rs, tipo Dictionary
//! (load con max_file_bytes, apply_terms y format_for_prompt).
//! Upstream license: MIT (LICENSE file in the root of the repo).
//! Modulo destino declarado: rust-core/src/context.rs.
//!
//! The idea being carried: a user configuration file is a
//! UNRELIABLE input. The upstream reads it with a limit of bytes and therefore a
//! huge file does not take the process ahead. Here they carry the limit,
//! the fusion of several dictionaries and the format for the prompt; the format of
//! each line is flat "bad = good" (the upstream uses TOML and so there is no need
//! anadir dependencias).
//!
//! Daemon conventions: names and documentation in Spanish, without panics,
//! y con test unitario.

use std::collections::BTreeMap;
use std::path::Path;

/// Error loading a dictionary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorDiccionario {
    /// The file does not exist.
    NoEncontrado(String),
    /// The file exceeds the byte limit.
    DemasiadoGrande {
        /// File path.
        ruta: String,
        /// Actual file size.
        bytes: u64,
        /// Tope que se le-imposed.
        limite: u64,
    },
    /// The file could not be read.
    Lectura {
        /// File path.
        ruta: String,
        /// Motivo del error.
        motivo: String,
    },
}

/// Un diccionario de correcciones y pistas de contexto.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diccionario {
    /// Correcciones: termino mal reconocido -> termino correcto.
    pub terminos: BTreeMap<String, String>,
    /// Dominios donde aplica.
    pub dominios: Vec<String>,
    /// Free notes for the prompt.
    pub notas: Vec<String>,
}

/// Reads a text file with a byte limit.
///
/// If the file exceeds the limit, the error is returned WITHOUT reading the body:
/// That is the guarantee that prevents a hostile file from exhausting memory.
pub fn lee_limitado(ruta: &Path, limite_bytes: u64) -> Result<String, ErrorDiccionario> {
    let meta = std::fs::metadata(ruta).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ErrorDiccionario::NoEncontrado(ruta.display().to_string()),
        _ => ErrorDiccionario::Lectura {
            ruta: ruta.display().to_string(),
            motivo: e.to_string(),
        },
    })?;
    if meta.len() > limite_bytes {
        return Err(ErrorDiccionario::DemasiadoGrande {
            ruta: ruta.display().to_string(),
            bytes: meta.len(),
            limite: limite_bytes,
        });
    }
    std::fs::read_to_string(ruta).map_err(|e| ErrorDiccionario::Lectura {
        ruta: ruta.display().to_string(),
        motivo: e.to_string(),
    })
}

/// Interprets the flat content of a dictionary.
///
/// Format: one correction per line "bad = good"; the lines that begin with
/// "#" are comments and the keys "domain:" and "note:" hold hints.
pub fn interpreta(contenido: &str) -> Diccionario {
    let mut diccionario = Diccionario::default();
    for linea in contenido.lines() {
        let linea = linea.trim();
        if linea.is_empty() || linea.starts_with('#') {
            continue;
        }
        if let Some((clave, valor)) = linea.split_once('=') {
            let clave = clave.trim();
            let valor = valor.trim();
            if !clave.is_empty() && !valor.is_empty() {
                diccionario
                    .terminos
                    .insert(clave.to_string(), valor.to_string());
            }
        } else if let Some(valor) = linea.strip_prefix("dominio:") {
            let valor = valor.trim();
            if !valor.is_empty() {
                diccionario.dominios.push(valor.to_string());
            }
        } else if let Some(valor) = linea.strip_prefix("nota:") {
            let valor = valor.trim();
            if !valor.is_empty() {
                diccionario.notas.push(valor.to_string());
            }
        }
    }
    diccionario
}

/// Carga y fusiona varios diccionarios.
pub fn carga(rutas: &[&Path], limite_bytes: u64) -> Result<Diccionario, ErrorDiccionario> {
    let mut fusion = Diccionario::default();
    for ruta in rutas {
        let contenido = lee_limitado(ruta, limite_bytes)?;
        let parcial = interpreta(&contenido);
        fusion.terminos.extend(parcial.terminos);
        fusion.dominios.extend(parcial.dominios);
        fusion.notas.extend(parcial.notas);
    }
    Ok(fusion)
}

/// Applies dictionary corrections to a text.
pub fn aplica_terminos(diccionario: &Diccionario, texto: &str) -> String {
    let mut resultado = texto.to_string();
    for (de, a) in &diccionario.terminos {
        resultado = resultado.replace(de.as_str(), a.as_str());
    }
    resultado
}

/// Format the dictionary to put it in a prompt.
pub fn para_prompt(diccionario: &Diccionario) -> String {
    let mut partes: Vec<String> = Vec::new();
    if !diccionario.dominios.is_empty() {
        partes.push(format!("Dominio: {}", diccionario.dominios.join(", ")));
    }
    if !diccionario.notas.is_empty() {
        partes.push(format!("Notas: {}", diccionario.notas.join("; ")));
    }
    if !diccionario.terminos.is_empty() {
        let correcciones: Vec<String> = diccionario
            .terminos
            .iter()
            .map(|(de, a)| format!("{} -> {}", de, a))
            .collect();
        partes.push(format!("Correcciones: {}", correcciones.join(" | ")));
    }
    partes.join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn ruta_temporal(nombre: &str) -> PathBuf {
        let mut ruta = std::env::current_dir().expect("directorio actual");
        ruta.push(format!("test_diccionario_{}", nombre));
        ruta
    }

    #[test]
    fn un_fichero_que_supera_el_tope_no_se_lee() {
        let ruta = ruta_temporal("grande");
        std::fs::write(&ruta, "x".repeat(4096)).expect("fichero de prueba");
        let error = lee_limitado(&ruta, 1024).expect_err("debe fallar por el tope");
        match error {
            ErrorDiccionario::DemasiadoGrande { bytes, limite, .. } => {
                assert_eq!(bytes, 4096);
                assert_eq!(limite, 1024);
            }
            otra => panic!("otro error: {:?}", otra),
        }
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn un_fichero_inexistente_dice_que_no_existe() {
        let ruta = ruta_temporal("inexistente");
        let _ = std::fs::remove_file(&ruta);
        let error = lee_limitado(&ruta, 1024).expect_err("debe fallar");
        assert!(matches!(error, ErrorDiccionario::NoEncontrado(_)));
    }

    #[test]
    fn las_correcciones_se_interpretan() {
        let diccionario =
            interpreta("# comentario\nraonst = Rust\ndominio:DAEMON\nnota:hablar claro");
        assert_eq!(diccionario.terminos.len(), 1);
        assert_eq!(
            diccionario.terminos.get("raonst").map(String::as_str),
            Some("Rust")
        );
        assert_eq!(diccionario.dominios, vec!["DAEMON".to_string()]);
        assert_eq!(diccionario.notas, vec!["hablar claro".to_string()]);
    }

    #[test]
    fn las_correcciones_se_aplican_al_texto() {
        let diccionario = interpreta("raonst = Rust");
        let texto = aplica_terminos(&diccionario, "he escrito raonst en el fichero");
        assert_eq!(texto, "he escrito Rust en el fichero");
    }

    #[test]
    fn el_diccionario_se_funde_y_se_prepara_para_el_prompt() {
        let ruta_a = ruta_temporal("a");
        let ruta_b = ruta_temporal("b");
        std::fs::write(&ruta_a, "raonst = Rust").expect("fichero a");
        std::fs::write(&ruta_b, "klaude = Claude").expect("fichero b");
        let fusion = carga(&[ruta_a.as_path(), ruta_b.as_path()], 4096).expect("carga");
        assert_eq!(fusion.terminos.len(), 2);
        let prompt = para_prompt(&fusion);
        assert!(prompt.contains("raonst -> Rust"));
        assert!(prompt.contains("klaude -> Claude"));
        let _ = std::fs::remove_file(&ruta_a);
        let _ = std::fs::remove_file(&ruta_b);
    }
}
