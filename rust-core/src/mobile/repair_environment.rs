//! `mobile::repair_environment` — los **ESLABONES** del entorno en el MÓVIL.
//!
//! POR QUÉ EXISTE
//! ---------------
//! El daemon del móvil vive en `/data/adb/megadaemon` (prefijo **persistente**;
//! `/data/local/tmp` es VOLÁTIL y desaparece al reiniciar).  Para que el
//! stack levante hacen falta **cuatro cosas**, y cada una se rompe por su
//! cuenta:
//!
//! | eslabón    | qué es                                        |
//! |------------|-----------------------------------------------|
//! | `prefijo`  | el directorio persistente de la instalación     |
//! | `binario`  | el `megadaemon-core` en servicio y ejecutable   |
//! | `linker`   | el linker de Android (ARM64)                    |
//! | `service.d`| los scripts de arranque (supervisor y keeper)   |
//!
//! QUÉ ES Y QUÉ NO ES
//! ------------------
//! Este módulo **comprueba** (leer) y **repara lo que se puede reparar sin
//! riesgo** (crear el prefijo, poner el bit de ejecución).  NO sube ficheros
//! ni descarga nada: eso es cosa del instalador.
//!
//! LA REGLA DE ORO
//! ---------------
//! **Cero `Command::new`**: todo es sistema de ficheros.  Un diagnóstico que
//! lanza procesos es un diagnóstico que falla cuando el móvil va justo mal.

use std::path::{Path, PathBuf};

/// El estado de un eslabón.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    /// Está bien.
    Ok,
    /// Falta algo, pero el daemon puede seguir trabajando.
    Aviso,
    /// Falta algo imprescindible (y aquí no se puede arreglar).
    Roto,
}

/// Un eslabón del entorno del móvil.
#[derive(Debug, Clone)]
pub struct Eslabon {
    /// El nombre del eslabón.
    pub nombre: &'static str,
    /// Su estado.
    pub estado: Estado,
    /// El detalle: qué pasa y dónde.
    pub detalle: String,
}

/// La configuración de las comprobaciones del entorno del móvil.
#[derive(Debug, Clone)]
pub struct Config {
    /// El prefijo persistente de la instalación.
    pub prefijo: PathBuf,
    /// El binario en servicio.
    pub binario: PathBuf,
    /// Los linkers de Android (basta con que exista uno).
    pub linkers: Vec<PathBuf>,
    /// El script del supervisor (`service.d`).
    pub supervisor: PathBuf,
    /// El script del keeper (`service.d`).
    pub keeper: PathBuf,
}

impl Config {
    /// La configuración autodetectada.
    ///
    /// El prefijo sale de `MEGADAEMON_PREFIJO` y, si no está, del
    /// [`crate::mobile::local::PREFIJO_MOVIL`].
    pub fn del_entorno() -> Config {
        let prefijo = match std::env::var("MEGADAEMON_PREFIJO") {
            Ok(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
            _ => PathBuf::from(crate::mobile::local::PREFIJO_MOVIL),
        };
        Config::con_prefijo(&prefijo)
    }

    /// La configuración con un prefijo concreto (para los tests y para una
    /// instalación que viva en otro sitio).
    pub fn con_prefijo(prefijo: &Path) -> Config {
        Config {
            prefijo: prefijo.to_path_buf(),
            // MEASURED (2026-12-04, móvil): el binario vive en el PREFIJO
            // (`<prefijo>/megadaemon-core`), que es la ruta que usan el
            // instalador y el supervisor; este check miraba `<prefijo>/bin/`
            // ⇒ el panel decía «NO está instalado» con el binario ahí
            // delante.  Se comprueban las dos y se informa de la que hay.
            binario: if prefijo.join("megadaemon-core").is_file() {
                prefijo.join("megadaemon-core")
            } else {
                prefijo.join("bin").join("megadaemon-core")
            },
            linkers: vec![
                PathBuf::from("/system/bin/linker64"),
                PathBuf::from("/system/bin/linker"),
                PathBuf::from("/system/xbin/linker64"),
            ],
            supervisor: PathBuf::from("/data/adb/service.d/99-megadaemon.sh"),
            keeper: PathBuf::from("/data/adb/service.d/97-megadaemon-keeper.sh"),
        }
    }
}

/// Comprueba los eslabones del entorno del móvil.
pub fn eslabones(cfg: &Config) -> Vec<Eslabon> {
    let mut out = Vec::new();

    let prefijo_ok = cfg.prefijo.is_dir();
    out.push(Eslabon {
        nombre: "prefijo",
        estado: if prefijo_ok { Estado::Ok } else { Estado::Roto },
        detalle: format!("{}", cfg.prefijo.display()),
    });

    let (estado_bin, detalle_bin) = if !cfg.binario.is_file() {
        (
            Estado::Aviso,
            format!("{} NO está instalado", cfg.binario.display()),
        )
    } else if !ejecutable(&cfg.binario) {
        (
            Estado::Aviso,
            format!("{} no es ejecutable", cfg.binario.display()),
        )
    } else {
        (Estado::Ok, format!("{} en servicio", cfg.binario.display()))
    };
    out.push(Eslabon {
        nombre: "binario",
        estado: estado_bin,
        detalle: detalle_bin,
    });

    let hay_linker = cfg.linkers.iter().any(|l| l.exists());
    out.push(Eslabon {
        nombre: "linker",
        estado: if hay_linker { Estado::Ok } else { Estado::Roto },
        detalle: if hay_linker {
            "linker64 presente".to_string()
        } else {
            "sin linker64 los binarios ARM64 no arrancan".to_string()
        },
    });

    for (nombre, ruta) in [("supervisor", &cfg.supervisor), ("keeper", &cfg.keeper)] {
        let ok = ruta.is_file();
        out.push(Eslabon {
            nombre,
            estado: if ok { Estado::Ok } else { Estado::Aviso },
            detalle: format!("{}", ruta.display()),
        });
    }

    out
}

/// Repara lo que se puede reparar **sin riesgo**: crear el prefijo y poner
/// el bit de ejecución al binario.
///
/// Devuelve las líneas de lo que ha hecho (o de por qué no ha hecho nada).
/// Es **idempotente**: la segunda vez dice "nada que reparar".
pub fn reparar(cfg: &Config) -> Vec<String> {
    let mut out = Vec::new();
    if !cfg.prefijo.is_dir() {
        match std::fs::create_dir_all(&cfg.prefijo) {
            Ok(()) => out.push(format!("creado {}", cfg.prefijo.display())),
            Err(e) => out.push(format!("NO se pudo crear {}: {e}", cfg.prefijo.display())),
        }
    }
    if cfg.binario.is_file() && !ejecutable(&cfg.binario) {
        chmod_ejecutable(&cfg.binario);
        out.push(format!("hecho ejecutable {}", cfg.binario.display()));
    }
    if out.is_empty() {
        out.push("nada que reparar".to_string());
    }
    out
}

/// El informe de los eslabones (una línea por eslabón).
pub fn informe(cfg: &Config) -> Vec<String> {
    eslabones(cfg)
        .iter()
        .map(|e| format!("{:<6} {:10} {}", marca(e.estado), e.nombre, e.detalle))
        .collect()
}

/// La marca de un estado (para el informe).
fn marca(e: Estado) -> &'static str {
    match e {
        Estado::Ok => "ok",
        Estado::Aviso => "aviso",
        Estado::Roto => "ROTO",
    }
}

/// ¿El fichero tiene el bit de ejecución?
fn ejecutable(ruta: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(ruta)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        ruta.is_file()
    }
}

/// Pone el bit de ejecución (Unix).  En otras plataformas no hace nada.
#[cfg(unix)]
fn chmod_ejecutable(ruta: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(ruta) {
        let mut p = meta.permissions();
        let modo = p.mode() | 0o111;
        p.set_mode(modo);
        let _ = std::fs::set_permissions(ruta, p);
    }
}

/// Pone el bit de ejecución (Unix).  En otras plataformas no hace nada.
#[cfg(not(unix))]
fn chmod_ejecutable(_ruta: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("md-movil-entorno-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("temp");
        d
    }

    #[test]
    fn un_prefijo_que_no_existe_es_roto() {
        let d = temporal("roto");
        let cfg = Config::con_prefijo(&d.join("no-existe"));
        let es = eslabones(&cfg);
        let prefijo = es.iter().find(|e| e.nombre == "prefijo").expect("prefijo");
        assert_eq!(prefijo.estado, Estado::Roto);
        // Los 4 eslabones están siempre.
        assert_eq!(es.len(), 5);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reparar_crea_el_prefijo_y_es_idempotente() {
        let d = temporal("reparar");
        let prefijo = d.join("megadaemon");
        let cfg = Config::con_prefijo(&prefijo);
        let lineas = reparar(&cfg);
        assert!(lineas[0].starts_with("creado"));
        assert!(prefijo.is_dir());

        let otra = reparar(&cfg);
        assert_eq!(otra[0], "nada que reparar");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn el_binario_sin_bit_de_ejecucion_es_aviso() {
        let d = temporal("binario");
        let prefijo = d.join("megadaemon");
        std::fs::create_dir_all(prefijo.join("bin")).expect("bin");
        std::fs::write(prefijo.join("bin/megadaemon-core"), b"ELF").expect("core");
        let cfg = Config::con_prefijo(&prefijo);
        let es = eslabones(&cfg);
        let bin = es.iter().find(|e| e.nombre == "binario").expect("binario");
        assert_eq!(bin.estado, Estado::Aviso);

        let lineas = reparar(&cfg);
        assert!(lineas.iter().any(|l| l.contains("hecho ejecutable")));
        let es = eslabones(&cfg);
        let bin = es.iter().find(|e| e.nombre == "binario").expect("binario");
        assert_eq!(bin.estado, Estado::Ok);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn el_informe_tiene_una_linea_por_eslabon() {
        let d = temporal("informe");
        let cfg = Config::con_prefijo(&d.join("megadaemon"));
        let lineas = informe(&cfg);
        assert_eq!(lineas.len(), 5);
        assert!(lineas[0].contains("prefijo"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
