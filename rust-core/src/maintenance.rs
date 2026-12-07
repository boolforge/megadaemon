//! `mantenimiento` — el **plano de control** de las operaciones del móvil.
//!
//! POR QUÉ EXISTE
//! ---------------
//! The boss asked (2026-11-30) that the **web** could be **updated,
//! recover, restore and repair** the system.  The shelling commands already
//! They exist and are **native** (they were delivered by fronts 1, 2 and 3), but
//! each one lives in its module and with its own type of entry.  This module
//! is the **only** dispatcher that:
//!
//! * traduce una **acción** (`"actualizar"`, `"reparar"`, …) a la llamada
//!   nativa que corresponde;
//! * returns **always JSON** (cockpit and MCP speak JSON);
//! * **does not let the daemon die**: each action goes within a
//! `catch_unwind`, so a panic over a problem does not knock down the cockpit
//! (which is the process on which the tunnel depends).
//!
//! REGLA DE ORO
//! ------------
//! * **Zero `Command::new`** in this module: everything is [`crate::mobile`].
//! * Secrets **are not printed**: only their `sha16`.
//! * Nada destructivo sin `accion` explícita: `"estado"` no toca el disco.
//!
//! LAS ACCIONES
//! ------------
//! | action | what does it do | native |
//! |--------------|---------------------------------------------|-----------------------|
//! | `estado`     | el parte consolidado (no toca nada)        | varios                |
//! | `comprobar`  | ¿hay versión nueva?                          | `auto_update::estado` |
//! | `actualizar` | instala la versión nueva y reinicia        | `auto_update`         |
//! | `verificar`  | comprueba el entorno y los ficheros         | `fix` + `verificar`   |
//! | `reparar`    | arregla lo que se pueda                      | `fix::arreglar`       |
//! | `restaurar`  | restaura un fichero o un árbol de un backup | `restaurar`           |
//! | `recuperar`  | levanta el túnel (lo tiró el watchdog)      | `canal::recuperar`    |
//! | `instalar`   | (re)instala el stack                         | `instalar`            |
//! | `selftest`   | la prueba de humo del instalador             | `instalar::selftest`  |

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use crate::mobile::instalador::{auto_update, canal, fix, instalar};

/// The actions that the dispatcher understands.
///
/// MEASURED (2026-11-30): it is the list that the cockpit publishes in
/// `/api/mantenimiento` para que el cliente (navegador o MCP) sepa qué
/// You can order without guessing.
pub const ACCIONES: &[&str] = &[
    "estado",
    "historial",
    "reiniciar",
    "comprobar",
    "actualizar",
    "verificar",
    "reparar",
    "restaurar",
    "restaurar_arbol",
    "recuperar",
    "instalar",
    "selftest",
];

// ---------------------------------------------------------------------------
// THE KNOBS OF THE MAINTENANCE
// ---------------------------------------------------------------------------

/// The actions that the dispatcher understands.
fn acciones() -> Vec<String> {
    let v = crate::effective_config::vector_de("sistema.mantenimiento_acciones");
    match v {
        Some(l) if !l.is_empty() => l,
        _ => ACCIONES
            .iter()
            .map(|x| x.to_string())
            .collect::<Vec<String>>(),
    }
}

/// The dispatcher: an action + its parameters → a JSON.
///
/// NEVER panic: a failure is returned as
/// `{"ok": false, "error": "..."}`.
pub fn dispatch(args: &Value) -> Value {
    let accion = args
        .get("accion")
        .and_then(|v| v.as_str())
        .unwrap_or("estado")
        .to_string();
    let cfg = crate::mobile::instalador::Config::del_entorno();
    let cuerpo = args.clone();

    let resultado = catch_unwind(AssertUnwindSafe(|| ejecutar(&accion, &cuerpo, &cfg)));
    match resultado {
        Ok(v) => v,
        Err(panico) => {
            // Panic is swallowed here YES (unlike the runtime of the
            // mobile): the process that serves the cockpit cannot die by
            // una operación de mantenimiento.
            let detalle = panico
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| panico.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".to_string());
            json!({
                "ok": false,
                "accion": accion,
                "error": format!("the operation failed: {detalle}"),
            })
        }
    }
}

/// The actual execution (outside of `catch_unwind`).
fn ejecutar(accion: &str, args: &Value, cfg: &crate::mobile::instalador::Config) -> Value {
    match accion {
        "estado" | "state" => estado(cfg),
        // MEASURED (2026-12-04, the boss): the panel says "play: restart the
        // daemon" and there was no way to do it without going through "update".
        "reiniciar" | "restart" => con_accion("reiniciar", fix::reiniciar(cfg)),
        // MEASURED (2026-12-04, el jefe): "en update y demas, deberia aparecer
        // version history". The panel gave three links and nothing more.
        // MEASURED (2026-12-05, the boss): the panel "Version history" said
        // "No versions on disk" with dozens of updates installed: the old
        // `auto_update::historial` only looked at `<prefix>/versions/*`.  The
        // real state is the active binary, the previous one, the versions of
        // the supervisor and the trace of the updater.
        "historial" | "history" => crate::webui::historial_de_versiones(),
        "comprobar" | "check" => con_accion("comprobar", auto_update::estado(cfg)),
        "actualizar" | "update" => {
            let mut opts = auto_update::Opciones::default();
            opts.aplicar = args
                .get("aplicar")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            opts.reiniciar = args
                .get("reiniciar")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            if let Some(n) = args.get("conservar").and_then(|v| v.as_u64()) {
                opts.conservar_versiones = n as usize;
            }
            con_accion("actualizar", auto_update::actualizar(cfg, &opts))
        }
        "verificar" | "verify" => verificar(cfg),
        "reparar" | "repair" => {
            let mut opts = fix::Opciones::default();
            opts.actualizar_binario = args
                .get("actualizar_binario")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            opts.reiniciar = args
                .get("reiniciar")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            con_accion("reparar", fix::arreglar(cfg, &opts))
        }
        "restaurar" | "restore" => restaurar(args),
        "restaurar_arbol" | "restore_tree" => restaurar_arbol(args),
        "recuperar" | "recover" => con_accion("recuperar", canal::recuperar(cfg)),
        "instalar" | "install" => {
            let mut opts = instalar::Opciones::default();
            // MEASURED (2026-11-30): `instalar::Modo` sólo tiene
            // {Diagnostico, Instalar, Selftest}; "movil" y "pc" son
            // `instalar::Destino` (DÓNDE se instala), no el modo.  Se
            // maintains the dispatcher's intent: "install" (and its two
            // target variants) actually install; by default, only
            // diagnóstico.
            let modo = args.get("modo").and_then(|v| v.as_str());
            opts.modo = match modo {
                Some("instalar") | Some("movil") | Some("pc") => instalar::Modo::Instalar,
                _ => instalar::Modo::Diagnostico,
            };
            opts.destino = match modo {
                Some("movil") => instalar::Destino::Movil,
                Some("pc") => instalar::Destino::Pc,
                _ => instalar::Destino::Auto,
            };
            opts.simular = args
                .get("simular")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            opts.actualizar_binario = args
                .get("actualizar_binario")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            opts.reiniciar = args
                .get("reiniciar")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            con_accion("instalar", instalar::instalar(cfg, &opts))
        }
        "selftest" => con_accion("selftest", instalar::selftest(cfg)),
        otra => json!({
            "ok": false,
            "error": format!("unknown action: {otra}"),
            "acciones": acciones(),
        }),
    }
}

/// Envuelve un [`crate::repair_environment::Veredicto`] en la respuesta web.
fn con_accion(accion: &str, v: crate::repair_environment::Veredicto) -> Value {
    let mut out = v.a_json();
    if let Some(o) = out.as_object_mut() {
        o.insert("accion".to_string(), json!(accion));
        if !o.contains_key("ok") {
            o.insert("ok".to_string(), json!(v.ok()));
        }
    }
    out
}

/// The consolidated part: the state of everything, without touching the disk.
pub fn estado(cfg: &crate::mobile::instalador::Config) -> Value {
    let auto = auto_update::estado(cfg);
    let entorno = crate::mobile::repair_environment::eslabones(
        &crate::mobile::repair_environment::Config::del_entorno(),
    );
    let verif = fix::verificar(cfg);

    json!({
        "ok": auto.ok() && verif.ok(),
        "prefijo": cfg.prefijo.clone(),
        "puerto": cfg.puerto,
        "actualizacion": auto.a_json(),
        "entorno": entorno.iter().map(eslabon_json).collect::<Vec<_>>(),
        "fix": verif.a_json(),
        "acciones": acciones(),
    })
}

/// A link in the mobile environment → JSON.
fn eslabon_json(e: &crate::mobile::repair_environment::Eslabon) -> Value {
    json!({
        "nombre": e.nombre,
        "estado": format!("{:?}", e.estado),
        "detalle": e.detalle,
    })
}

/// Verify: the environment (fix) **and** the stack files.
fn verificar(cfg: &crate::mobile::instalador::Config) -> Value {
    let fix_v = fix::verificar(cfg);
    let stack = crate::mobile::instalador::instalar::diagnostics(cfg);
    let mut out = con_accion("verificar", fix_v);
    if let Some(o) = out.as_object_mut() {
        o.insert("stack".to_string(), stack.a_json());
    }
    out
}

/// Restore **a file** from a backup.
///
/// Parámetros: `origen`, `destino`, `sha` (opcional) y `modo` (opcional,
/// 0644 by default).  If `sha` is passed, the origin is **only** restored if
/// its SHA-256 matches ⇒ a corrupt backup does not propagate.
fn restaurar(args: &Value) -> Value {
    let Some(origen) = args.get("origen").and_then(|v| v.as_str()) else {
        return json!({"ok": false, "error": "missing `origen`"});
    };
    let Some(destino) = args.get("destino").and_then(|v| v.as_str()) else {
        return json!({"ok": false, "error": "missing `destino`"});
    };
    let sha = args.get("sha").and_then(|v| v.as_str());
    let modo = args.get("modo").and_then(|v| v.as_u64()).unwrap_or(0o644) as u32;
    let r = crate::mobile::restaurar::restaurar(Path::new(origen), Path::new(destino), sha, modo);
    json!({
        "ok": matches!(r, crate::mobile::restaurar::Resultado::Restaurado | crate::mobile::restaurar::Resultado::SinCambio),
        "origen": origen,
        "destino": destino,
        "resultado": r.linea(destino),
    })
}

/// Restore a **tree** from a backup, guided by a manifest.
///
/// Parámetros: `backup`, `destino` y `manifiesto` (opcional: si no se pasa,
/// is calculated on the backup itself ⇒ whatever is there is restored, and each
/// file is verified against **your** SHA, which is the only one that makes sense).
///
/// Las rutas inseguras (`..` o absolutas) se rechazan
/// ([`crate::mobile::verificar::ruta_segura`]).
fn restaurar_arbol(args: &Value) -> Value {
    let Some(backup) = args.get("backup").and_then(|v| v.as_str()) else {
        return json!({"ok": false, "error": "missing `backup`"});
    };
    let Some(destino) = args.get("destino").and_then(|v| v.as_str()) else {
        return json!({"ok": false, "error": "missing `destino`"});
    };
    let backup = PathBuf::from(backup);
    let destino = PathBuf::from(destino);

    let manifiesto = match args.get("manifiesto").and_then(|v| v.as_str()) {
        Some(ruta) => match std::fs::read_to_string(ruta) {
            Ok(texto) => crate::mobile::verificar::leer_manifiesto(&texto),
            Err(e) => {
                return json!({"ok": false, "error": format!("read manifest {ruta}: {e}")});
            }
        },
        None => manifiesto_de_directorio(&backup),
    };

    if manifiesto.is_empty() {
        return json!({"ok": false, "error": "the manifest is empty: nothing to restore"});
    }
    let modo = args.get("modo").and_then(|v| v.as_u64()).unwrap_or(0o644) as u32;
    let lineas = crate::mobile::restaurar::restaurar_arbol(&backup, &destino, &manifiesto, modo);
    let fallos = lineas.iter().filter(|l| l.starts_with("fallo")).count();
    json!({
        "ok": fallos == 0,
        "ficheros": lineas.len(),
        "fallos": fallos,
        "lineas": lineas,
    })
}

/// The manifest (relative path → SHA-256) of a directory.
///
/// The SHA of the **content** of each file is used
/// ([`crate::mobile::supervisor::sha256_hex`]).  Los enlaces simbólicos **no**
/// se siguen (un backup con un symlink a `/data` podría escribir fuera).
fn manifiesto_de_directorio(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    let mut presupuesto = 20_000usize;
    while let Some((actual, prefijo)) = stack.pop() {
        if presupuesto == 0 {
            break;
        }
        presupuesto -= 1;
        let Ok(entradas) = std::fs::read_dir(&actual) else {
            continue;
        };
        for entrada in entradas.flatten() {
            let ruta = entrada.path();
            let nombre = entrada.file_name().to_string_lossy().to_string();
            let relativa = if prefijo.is_empty() {
                nombre.clone()
            } else {
                format!("{prefijo}/{nombre}")
            };
            let meta = match std::fs::symlink_metadata(&ruta) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.file_type().is_symlink() {
                // It is NOT followed: a symlink is a door out of the backup.
                continue;
            }
            if meta.is_dir() {
                stack.push((ruta, relativa));
            } else if meta.is_file() {
                if let Some(sha) = crate::mobile::supervisor::sha256_hex(&ruta) {
                    out.insert(relativa, sha);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("md-mto-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("temp");
        d
    }

    #[test]
    fn una_accion_desconocida_no_pela() {
        let v = dispatch(&json!({"accion": "inventada"}));
        assert_eq!(v["ok"], json!(false));
        assert!(v["error"].as_str().unwrap().contains("inventada"));
    }

    #[test]
    fn la_lista_de_acciones_es_estable() {
        assert!(ACCIONES.contains(&"estado"));
        assert!(ACCIONES.contains(&"actualizar"));
        assert!(ACCIONES.contains(&"reparar"));
        assert!(ACCIONES.contains(&"restaurar"));
        assert!(ACCIONES.contains(&"recuperar"));
    }

    #[test]
    fn restaurar_sin_origen_no_pela() {
        let v = dispatch(&json!({"accion": "restaurar", "destino": "/tmp/x"}));
        assert_eq!(v["ok"], json!(false));
    }

    #[test]
    fn el_manifiesto_de_un_directorio_lista_sus_ficheros() {
        let d = temporal("manifiesto");
        std::fs::write(d.join("a.txt"), b"hola").unwrap();
        std::fs::write(d.join("b.txt"), b"adios").unwrap();
        let m = manifiesto_de_directorio(&d);
        assert_eq!(m.len(), 2);
        assert!(m.contains_key("a.txt"));
        assert!(m.contains_key("b.txt"));
        // The SHA is that of the content, and the two files are different.
        assert_ne!(m["a.txt"], m["b.txt"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn el_manifiesto_no_sigue_enlaces_simbolicos() {
        let d = temporal("symlink");
        let fuera = temporal("fuera");
        std::fs::write(fuera.join("secreto.txt"), b"do not touch me").unwrap();
        std::fs::write(d.join("real.txt"), b"ok").unwrap();
        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink(&fuera, d.join("enlace"));
        }
        let m = manifiesto_de_directorio(&d);
        assert!(m.contains_key("real.txt"));
        assert!(!m.contains_key("enlace/secreto.txt"));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&fuera);
    }
}
