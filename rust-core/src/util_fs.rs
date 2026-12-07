//! Utilidades de sistema de ficheros compartidas por varios modulos.
//!
//! `walk_files` estaba triplicado (backup_full, backup_vault, call_recorder) con
//! cuerpo byte a byte identico. Aqui vive la version canonica.
//!
//! `write_atomic` is the **only** canonical way to write a file.
//! estado: varios modulos lo tenian reimplementado (y `cert_vault` lo tenia
//! good, but private).  Write with `fs::write` **truncates** the destination: yes
//! the process dies halfway, the file is corrupted and the previous state
//! se pierde sin dejar rastro.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The unique suffix of a temporal: the process and the nanosecond clock.
///
/// MEASURED (2026-12-04, la flota de la campana de RE): 65 ficheros de
/// `rust-core/src` construian temporales con `temp_dir()` SIN nada que los
/// make them unique.  With only the PID, two tasks of the SAME process (two
/// synchronizations, two uploads) the file is stepped on; with only the seconds,
/// two tasks of the same second too.
///
/// The pattern that is applied throughout the crate: PID + nanoseconds.  He
/// Monotone system clock cannot be repeated within it
/// process, so two calls in a row never share a name.
pub fn nonce() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    /// The counter of the process: with the clock alone, two calls in the
    /// same nanosecond (or on a clock with coarse resolution) could repeat
    /// the name.  The counter makes it IMPOSSIBLE inside the process.
    static CONTADOR: AtomicU64 = AtomicU64::new(0);
    let n = CONTADOR.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{}-{}", std::process::id(), nanos, n)
}

/// Escribe `data` en `path` de forma **atomica**.
///
/// * is written to `<path>.tmp-<pid>` (never to the final destination).  He
/// suffix with the PID prevents two processes (the daemon and the CLI) from stepping on each other
/// the same storm;
/// * el temporal se crea **con el modo pedido** (`0600` para secretos): no
/// it exists not even for a moment with the default umask mode;
/// * `fsync` before renaming (content is on disk before being
/// visible under your final name);
/// * `rename` ⇒ the final destination appears **complete or never appears**.
///
/// `mode` se ignora en plataformas que no son Unix.
pub fn write_atomic(path: &Path, data: &[u8], mode: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {}", parent.display(), e))?;
        }
    }
    let tmp = path.with_extension(format!(
        "{}.tmp-{}",
        path.extension().and_then(|e| e.to_str()).unwrap_or("tmp"),
        std::process::id()
    ));
    {
        let mut f =
            crear_con_modo(&tmp, mode).map_err(|e| format!("crear {}: {}", tmp.display(), e))?;
        // In case the temporary one already existed from a previous execution: `mode` in
        // `OpenOptions` sólo se aplica al CREAR el fichero.
        set_mode(&tmp, mode);
        if let Err(e) = f.write_all(data).and_then(|_| f.sync_all()) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("escribir {}: {}", tmp.display(), e));
        }
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "renombrar {} -> {}: {}",
            tmp.display(),
            path.display(),
            e
        ));
    }
    set_mode(path, mode);
    Ok(())
}

/// Creates (or truncates) a file with the requested mode **at the time of creation**.
#[cfg(unix)]
fn crear_con_modo(path: &Path, mode: u32) -> std::io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(mode)
        .open(path)
}

#[cfg(not(unix))]
fn crear_con_modo(path: &Path, _mode: u32) -> std::io::Result<fs::File> {
    fs::File::create(path)
}

/// Sets the mode of a file (Unix).  On other platforms it doesn't do anything.
#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::metadata(path) {
        let mut perm = meta.permissions();
        perm.set_mode(mode);
        let _ = fs::set_permissions(path, perm);
    }
}

#[cfg(not(unix))]
pub fn set_mode(_path: &Path, _mode: u32) {}

/// Recorre `root` en profundidad y apila en `out` los ficheros regulares.
/// It does not follow symbolic links (avoids cycles) and orders by name so that the
/// resultado sea reproducible.
pub fn walk_files(root: &Path, out: &mut Vec<PathBuf>) {
    let rd = match fs::read_dir(root) {
        Ok(r) => r,
        Err(_) => return,
    };
    let mut entries: Vec<fs::DirEntry> = rd.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let md = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if md.file_type().is_symlink() {
            continue;
        }
        if md.is_dir() {
            walk_files(&p, out);
        } else if md.is_file() {
            out.push(p);
        }
    }
}

#[cfg(test)]
mod tests_walk {
    use super::*;

    #[test]
    fn walk_files_recorre_en_profundidad_y_ordena() {
        let dir = std::env::temp_dir().join("md_util_fs_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("b.txt"), b"b").unwrap();
        std::fs::write(dir.join("a.txt"), b"a").unwrap();
        std::fs::write(dir.join("sub/c.txt"), b"c").unwrap();
        let mut out = Vec::new();
        walk_files(&dir, &mut out);
        let names: Vec<String> = out
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["a.txt", "b.txt", "c.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn walk_files_no_peta_con_una_ruta_inexistente() {
        let mut out = Vec::new();
        walk_files(Path::new("/no/existe/esto"), &mut out);
        assert!(out.is_empty());
    }

    /// MEASURED (2026-12-04): two temporaries of the SAME process must never
    /// share a name.
    #[test]
    fn el_nonce_de_un_temporal_no_se_repite() {
        let a = super::nonce();
        let b = super::nonce();
        assert!(a.starts_with(&std::process::id().to_string()));
        assert_ne!(a, b, "two temporaries of the same process must differ");
    }
}
