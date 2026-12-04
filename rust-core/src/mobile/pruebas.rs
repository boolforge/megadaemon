//! Utilidades **de prueba** compartidas por los frontalitos del frente 3.
//!
//! No forman parte del binario: sólo se compilan con `cfg(test)`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Un temporal **único por hilo** (los tests corren en paralelo dentro del
/// mismo proceso ⇒ si compartieran directorio se pisarían).
pub fn temporal(nombre: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "md-movil-{}-{}-{:?}",
        nombre,
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp");
    d
}

/// La **foto** de un árbol: ruta relativa → (sha256, modo).
///
/// Es la herramienta de la idempotencia: instalar dos veces tiene que dejar
/// EXACTAMENTE la misma foto.
pub fn foto(raiz: &Path) -> BTreeMap<String, (String, u32)> {
    let mut out = BTreeMap::new();
    let mut ficheros = Vec::new();
    crate::util_fs::walk_files(raiz, &mut ficheros);
    for f in ficheros {
        let hash = crate::stack::hash_de(&f).unwrap_or_default();
        let modo = {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(&f)
                .map(|m| m.permissions().mode() & 0o7777)
                .unwrap_or(0)
        };
        out.insert(
            f.strip_prefix(raiz).unwrap_or(&f).display().to_string(),
            (hash, modo),
        );
    }
    out
}

/// Los nombres de fichero de un directorio (ordenados).
pub fn nombres(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|e| {
            e.flatten()
                .map(|x| x.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}
