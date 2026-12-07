//! **Test** utilities shared by the frontalitos of front 3.
//!
//! They are not part of the binary: they are only compiled with `cfg(test)`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A temporary **unique per thread** (the tests run in parallel within the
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

/// The **photo** of a tree: relative path → (sha256, mode).
///
/// It is the tool of idempotence: installing twice has to leave
/// EXACTLY the same photo.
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

/// The file names of a directory (sorted).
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
