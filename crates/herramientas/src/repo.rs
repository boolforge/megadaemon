//! The root of the repository: the tools of the flow live in it.
//!
//! WHY
//! ---
//! The scripts of the flow found the repository with the directory of the
//! script and its parent (`dirname $0/..`).  A binary has no such place: it
//! walks up from its own path until it finds the directory that holds
//! `tools` and `deploy` (the two directories that every tool of the flow
//! uses), and it falls back to the manifest of the crate that built it.

use std::path::{Path, PathBuf};

/// The root of the repository.
pub fn root() -> PathBuf {
    // The LOGICAL path of the shell (PWD): it is the one the user sees and the
    // one the scripts printed (the physical one is the same directory with
    // the symlinks resolved).
    if let Ok(pwd) = std::env::var("PWD") {
        let mut dir = Some(PathBuf::from(pwd));
        while let Some(d) = dir {
            if d.join("tools").is_dir() && d.join("deploy").is_dir() {
                return d;
            }
            dir = d.parent().map(|p| p.to_path_buf());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(|p| p.to_path_buf());
        while let Some(d) = dir {
            if d.join("tools").is_dir() && d.join("deploy").is_dir() {
                return d;
            }
            dir = d.parent().map(|p| p.to_path_buf());
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_raiz_tiene_las_herramientas_y_el_despliegue() {
        let r = root();
        assert!(r.join("tools").is_dir(), "tools in {}", r.display());
        assert!(r.join("deploy").is_dir(), "deploy in {}", r.display());
    }
}
