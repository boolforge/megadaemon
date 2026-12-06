//! El INFORME para el otro agente: el log completo, las credenciales
//! parseadas y el diagnostico, en UN fichero con la FECHA y la HORA.
//!
//! EL NOMBRE
//! ---------
//! `diagconn4agent-<YYYYMMDD-HHMMSS>-formateado.txt`: el fichero lleva la
//! fecha y la hora EN EL NOMBRE para que dos recuperaciones no se pisen y
//! para que se sepa de un vistazo cuando se hizo cada una.
//!
//! La politica de las formas de credencial es la del gate de los secretos
//! (`crates/gates/src/secretos.rs`): la misma para el gate y para el
//! informe, porque si no uno dejaria pasar lo que el otro prohibe.

use crate::plan::Opciones;
use megadaemon_herramientas::para;
use std::path::{Path, PathBuf};

/// The name of the report (with the date and the hour in it).
pub fn nombre() -> String {
    para::nombre_fichero()
}

/// Writes the report and returns (path, files, credentials).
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
