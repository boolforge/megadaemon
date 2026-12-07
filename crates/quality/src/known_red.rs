// ! The KNOWN REDS: the test binaries that are red on purpose.
//!
// ! WHY THEY EXIST
//! --------------
//! The suite of `rust-core` has a few tests that fail ON PURPOSE: they are
// ! adversarial audits that watch a defect and fail while the defect is
//! there.  They are listed in `tools/ci-known-red.txt` and they do NOT
// ! block the job; any OTHER network does.
//!
// ! MEASURED (2026-11-22): the known reds were a BLACK BOX: the gate only
// ! printed the unexpected ones, so nobody could see WHY they kept failing
// ! (nor check that their fix had made them green).  Here the output of
// ! every known red is printed too, so a "known red" stays VERIFIABLE.
//!
// ! The format of the file is one test binary per line.  The lines that are
// ! empty or a comment are ignored (the shell did it with
//! `grep -vE '^\s*(#|$)'`).

use std::fs;
use std::path::{Path, PathBuf};

// / The known networks of a file, in the order of the file.
pub fn leer(texto: &str) -> Vec<String> {
    let mut out = Vec::new();
    for linea in texto.split('\n') {
        let l = linea.replace('\r', "");
        if es_comentario_o_vacia(&l) {
            continue;
        }
        out.push(l);
    }
    out
}

// / A line that is empty or a comment.
fn es_comentario_o_vacia(linea: &str) -> bool {
    let t = linea.trim_start_matches(|c: char| c.is_ascii_whitespace());
    t.is_empty() || t.starts_with('#')
}

// / Is this binary one of the known networks?
///
/// The match is the WHOLE line (the shell did `grep -qx`):
/// `audit_scout_ui` is NOT `audit_scout_ui_extra`.
pub fn es_conocido(conocidos: &[String], binario: &str) -> bool {
    conocidos.iter().any(|c| c == binario)
}

// / The file with the known networks of the repository.
pub fn ruta(raiz: &Path) -> PathBuf {
    raiz.join("tools").join("ci-known-red.txt")
}

// / The file with the known reds: the environment can point at another one
/// (`CI_KNOWN_RED`, the variable the shell script used).
pub fn ruta_de_entorno(raiz: &Path) -> PathBuf {
    match std::env::var("CI_KNOWN_RED") {
        Ok(r) if !r.trim().is_empty() => PathBuf::from(r),
        _ => ruta(raiz),
    }
}

// / The known networks of the repository (empty if the file is not there).
pub fn del_repo(raiz: &Path) -> Vec<String> {
    match fs::read_to_string(ruta(raiz)) {
        Ok(texto) => leer(&texto),
        Err(_) => Vec::new(),
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn los_comentarios_y_las_lineas_vacias_no_son_rojos_conocidos() {
        let texto = "# a comment\n\n  # another comment\naudit_scout_ui\n   \nword_fusion_lint\n";
        let lista = leer(texto);
        assert_eq!(
            lista,
            vec!["audit_scout_ui".to_string(), "word_fusion_lint".to_string()]
        );
    }

    # [test]
    fn el_fin_de_linea_de_windows_no_toca_la_comparacion() {
        let lista = leer("audit_scout_hw\r\n");
        assert_eq!(lista, vec!["audit_scout_hw".to_string()]);
        assert!(es_conocido(&lista, "audit_scout_hw"));
    }

    # [test]
    fn la_comparacion_es_de_linea_entera() {
        let lista = leer("audit_scout_ui\n");
        assert!(es_conocido(&lista, "audit_scout_ui"));
        assert!(!es_conocido(&lista, "audit_scout_ui_extra"));
        assert!(!es_conocido(&lista, "audit"));
        assert!(!es_conocido(&lista, ""));
    }

    # [test]
    fn un_archivo_que_no_existe_no_es_un_rojo_conocido() {
        let vacio = del_repo(Path::new("/nonexistent/repo"));
        assert!(vacio.is_empty());
    }
}
