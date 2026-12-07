//! Tool MCP `doctor`: el diagnóstico y la recuperación del móvil en UN comando.
//!
// ! WHY THIS MODULE
//! --------------------
//! El binario `mddoctor` (C, 48 KB, sin dependencias) es el que sabe
// ! diagnose the mobile **when the daemon is broken**, which is just when
// ! is needed: it does not depend on the MegaDaemon library, it is compiled where it does not
//! hay RAM y se sube al móvil con un `cat`.
//!
// ! But the binary only works if someone calls it. This tool calls you to
// ! via the MegaDaemon API, so root (or any agent)
// ! you can diagnose the node from the same place you use for everything
// ! others, without ssh or ADB.
//!
// ! WHAT IT ADDS REGARDING THE SCRIPTS IT REIMPLEMENTS
//! ------------------------------------------------------
//! `tools/estado-movil.sh` y `tools/verificar-movil.sh` hacen lo mismo a
// ! hair, with one difference: the Android shell **does not have curl or wget**
//! (MEASURED), así que el chequeo de `/health` o no se hacía o dependía de
//! `toybox`.  Aquí el chequeo va dentro del binario en C, con sockets POSIX.
//!
// ! And there is a SECURITY difference: the binary calculates the SHA-256 of the
// ! binary **in service**, so you can check that the mobile
// ! It is serving the build it claims to serve (and not an old or manipulated one).
//!
//! CAÍDA
//! ------
// ! If the binary is not installed, this tool does NOT fail: it returns the
//! diagnóstico nativo (`diagnostics::recoger()`), que es menos bueno pero
// ! enough.  A diagnosis that does not work when the system is broken
// ! It is worse than one that degrades.

use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

/// Prefijo de instalación del daemon (el bundle instala `mddoctor` ahí).
fn prefijo() -> PathBuf {
    PathBuf::from(
        std::env::var("MEGADAEMON_PREFIX").unwrap_or_else(|_| "/data/adb/megadaemon".to_string()),
    )
}

// / Where the binary can be.  The first one to exist wins.
fn candidatos() -> Vec<PathBuf> {
    vec![
        prefijo().join("mddoctor"),
        prefijo().join("bin").join("mddoctor"),
        PathBuf::from("/data/local/tmp/megadaemon/mddoctor"),
        PathBuf::from("./tools/mddoctor"),
    ]
}

fn buscar() -> Option<PathBuf> {
    candidatos().into_iter().find(|p| p.is_file())
}

/// Ejecuta `mddoctor` con la acción pedida.  `None` si no hay binario.
fn ejecutar(accion: &str, aplicar: bool, espera: u64) -> Option<String> {
    let bin = buscar()?;
    let mut cmd = Command::new(&bin);
    match accion {
        "recover" => {
            cmd.arg("recover");
            if aplicar {
                cmd.arg("--apply");
            }
        }
        "salud" => {
            cmd.arg("salud");
            if espera > 0 {
                cmd.arg("--espera").arg(espera.to_string());
            }
        }
        "entorno" => {
            cmd.arg("entorno");
        }
        "repair" => {
            cmd.arg("repair");
            if aplicar {
                cmd.arg("--apply");
            }
        }
        "reconectar" => {
            cmd.arg("reconectar");
            if aplicar {
                cmd.arg("--apply");
            }
            if espera > 0 {
                cmd.arg("--espera").arg(espera.to_string());
            }
        }
        "todo" => {
            cmd.arg("todo");
            if espera > 0 {
                cmd.arg("--espera").arg(espera.to_string());
            }
        }
        "scan" => {
            cmd.arg("scan");
        }
        "selftest" => {
            cmd.arg("selftest");
        }
        _ => {
            cmd.arg("doctor");
        }
    }
    let salida = cmd.output().ok()?;
    let mut txt = String::from_utf8_lossy(&salida.stdout).to_string();
    if txt.trim().is_empty() {
        txt = String::from_utf8_lossy(&salida.stderr).to_string();
    }
    Some(txt)
}

/// Dispatch de la tool MCP `doctor`.
pub fn dispatch(args: &Value) -> Value {
    // Se aceptan "accion" y "action" (como en `telemetria`): una tool
    // call with the key in English should not fall into the default case.
    let accion = args
        .get("accion")
        .or_else(|| args.get("action"))
        .and_then(|v| v.as_str())
        .unwrap_or("doctor")
        .trim()
        .to_string();
    let aplicar = args
        .get("aplicar")
        .or_else(|| args.get("apply"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let espera = args.get("espera").and_then(|v| v.as_u64()).unwrap_or(0);

    // `recover --apply` BORRA ficheros viejos del directorio de estado: es
    // destructive, so it requires explicit confirmation (same convention
    // que `root_stealth.apply` y `battery_saver.apply`).
    // `repair --apply` también toca el sistema (mkdir, chmod, mata procesos
    // and relaunches the supervisor): same requirement.
    if (accion == "recover" || accion == "repair" || accion == "reconectar") && aplicar {
        let confirmar = args
            .get("confirmar")
            .or_else(|| args.get("confirm"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !confirmar {
            return json!({
                "ok": false,
                "accion": accion,
                "error": "this action with apply=true touches the system: confirm=true is required",
                "pista": "primero pide el plan con accion=recover y sin aplicar"
            });
        }
    }

    match ejecutar(&accion, aplicar, espera) {
        Some(salida) => json!({
            "ok": true,
            "accion": accion,
            "fuente": "mddoctor",
            "salida": salida
        }),
        None => json!({
            "ok": true,
            "accion": accion,
            "fuente": "nativo",
            "aviso": "mddoctor no esta instalado: se devuelve el diagnostico nativo (menos completo)",
            "diagnostico": crate::diagnostics::recoger()
        }),
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn la_accion_por_defecto_es_doctor() {
        let v = dispatch(&json!({}));
        assert_eq!(v.get("accion").and_then(|x| x.as_str()), Some("doctor"));
    }

    # [test]
    fn se_aceptan_accion_y_action() {
        let v = dispatch(&json!({ "accion": "salud" }));
        assert_eq!(v.get("accion").and_then(|x| x.as_str()), Some("salud"));
        let v2 = dispatch(&json!({ "action": "scan" }));
        assert_eq!(v2.get("accion").and_then(|x| x.as_str()), Some("scan"));
    }

    # [test]
    fn si_no_hay_binario_devuelve_el_diagnostico_nativo() {
        // The binary may or may not be in this test environment: what is NOT
        // What can happen is that the tool returns an error.
        let v = dispatch(&json!({ "accion": "doctor" }));
        assert_eq!(v.get("ok").and_then(|x| x.as_bool()), Some(true));
        let fuente = v.get("fuente").and_then(|x| x.as_str()).unwrap_or("");
        assert!(
            fuente == "mddoctor" || fuente == "nativo",
            "fuente inesperada: {fuente}"
        );
    }

    # [test]
    fn recover_aplicar_exige_confirmacion() {
        // Without binary it doesn't matter: the verification is BEFORE executing it.
        let v = dispatch(&json!({ "accion": "recover", "aplicar": true }));
        assert_eq!(v.get("ok").and_then(|x| x.as_bool()), Some(false));
        assert!(v.get("error").and_then(|x| x.as_str()).is_some());
    }
}
