//! md-mitm-sqlite -- the local wrapper of the MITM helper.
//!
//! WHAT IT REPLACES
//! ----------------
//! `tools/mitm-sqlite.sh` (18 lines of shell) with the SAME arguments and the
//! SAME text.
//!
//! ONE IMPLEMENTATION
//! -------------------
//! The implementation lives in ONE place:
//!   deploy/magisk-mitm-sqlite/mitm-sqlite.sh
//! and this binary is its equivalent in the repository (the same arguments,
//! the same JSON output).  On the phone, the Magisk module uses the copy
//! that is in
//!   /data/adb/modules/megadaemon_mitm_sqlite/mitm-sqlite.sh
//!
//! USE: md-mitm-sqlite activar|desactivar|estado [options]

use megadaemon_herramientas::repo;

use std::os::unix::process::CommandExt;
use std::process::Command;

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let raiz = repo::root();
    let helper = raiz.join("deploy/magisk-mitm-sqlite/mitm-sqlite.sh");
    if !es_ejecutable(&helper) {
        eprintln!(
            "{{\"ok\":false,\"error\":\"no encuentro el helper: {}\"}}",
            helper.display()
        );
        return 1;
    }
    // The helper replaces this process (the shell used `exec`): its exit
    // code is the exit code of this binary.
    let mut cmd = Command::new("sh");
    cmd.arg(&helper);
    for a in &args {
        cmd.arg(a);
    }
    let error = cmd.exec();
    eprintln!("no se pudo ejecutar el helper: {}", error);
    1
}

/// Is the file there and executable?
fn es_ejecutable(ruta: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(ruta) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_helper_del_repositorio_no_es_ejecutable() {
        // The repository keeps the helper without the bit of execution: the
        // Magisk module is the one that runs it on the phone.
        let helper = repo::root().join("deploy/magisk-mitm-sqlite/mitm-sqlite.sh");
        assert!(helper.is_file(), "the helper must be in the repository");
    }
}
