// ! Where the binary of the gates is.
//!
// ! The gates are invoked as the CI invokes them today: the same binary
//! (`md-gates`), the same subcommands, the same arguments.  They are NOT
// ! a dependency of this crate and they are NOT copied here: one
// ! implementation, one set of checks, no second version to keep in sync.
//!
// ! The search (the first one that exists wins):
//!
//! 1. `MEGADAEMON_GATES_BIN` (the environment says where it is);
// ! 2. next to THIS binary (the two built together);
//! 3. `crates/gates/target/release/md-gates` (where the CI builds it);
//! 4. `crates/gates/target/debug/md-gates`;
//! 5. `md-gates` in the PATH.

use std::path::{Path, PathBuf};

// / The binary of the gates, if it can be found.
pub fn buscar(raiz: &Path) -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("MEGADAEMON_GATES_BIN") {
        let p = PathBuf::from(dir);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(este) = std::env::current_exe() {
        if let Some(dir) = este.parent() {
            let p = dir.join(nombre_binario());
            if p.is_file() {
                return Some(p);
            }
        }
    }
    for perfil in ["release", "debug"] {
        let p = raiz
            .join("crates")
            .join("gates")
            .join("target")
            .join(perfil)
            .join(nombre_binario());
        if p.is_file() {
            return Some(p);
        }
    }
    en_el_path()
}

// / The name of the binary of the gates.
fn nombre_binario() -> &'static str {
    if cfg!(windows) {
        "md-gates.exe"
    } else {
        "md-gates"
    }
}

// / The binary of the gates in the PATH.
fn en_el_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let p = dir.join(nombre_binario());
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

// / The command that builds the gates (for the error message).
pub fn comando_de_construccion(raiz: &Path) -> String {
    format!(
        "cargo build --release --offline --manifest-path {}",
        raiz.join("crates")
            .join("gates")
            .join("Cargo.toml")
            .display()
    )
}
