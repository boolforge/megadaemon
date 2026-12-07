// ! The REPORT for the other agent: the complete log, the parsed
// ! credentials and the diagnosis, in ONE file with the DATE and the TIME.
//!
// ! THE NAME
//! --------
//! `diagconn4agent-<YYYYMMDD-HHMMSS>-formateado.txt`: the file carries the
// ! date and the time IN ITS NAME so that two recoveries do not overwrite
// ! each other and so that it is obvious when each one happened.
//!
// ! The policy of the credential forms is the one of the gate of the
//! secrets (`crates/gates/src/secretos.rs`): the same for the gate and
// ! for the report, because if they differed one of them would let through
// ! what the others forbids.

use crate::plan::Opciones;
use megadaemon_herramientas::para;
use std::path::{Path, PathBuf};

// / The name of the report (with the date and the time in it).
pub fn nombre() -> String {
    para::nombre_fichero()
}

// / Writes the report and returns (path, files, credentials).
pub fn escribir(
    raiz: &Path,
    destino: Option<&Path>,
    copia: Option<&Path>,
    extras: &[(String, String)],
    opciones: &Opciones,
) -> std::io::Result<(PathBuf, usize, usize)> {
    let destino = match destino {
        Some(d) => d.to_path_buf(),
        None => raiz.join(nombre()),
    };
    para::escribir(
        raiz,
        &destino,
        copia,
        extras,
        opciones.con_contenido,
        opciones.max_bytes,
    )
}
