//! `rescate` — lanzar el comando de rescate **desde la web**.
//!
//! POR QUÉ (petición del jefe, 2026-12-01)
//! ----------------------------------------
//! *"Que todo esto se pueda hacer por web ui"*: el rescate era un comando
//! que había que copiar al móvil a mano y pegar.  Desde aquí se lanza y se
//! ve la salida EN VIVO (que es lo que faltaba: el script ahora vuelca la
//! salida paso a paso).
//!
//! CÓMO
//! ----
//! * El **portón** (`deploy/md-rescate.sh`) es shell por naturaleza: es lo
//!   PRIMERO que corre en un móvil averiado, cuando todavía no hay binario
//!   que instalar.  Aquí no se reimplementa: se invoca.
//! * La salida va a un fichero y la UI la va leyendo: así se ve EN VIVO,
//!   igual que en el terminal.
//! * MEASURED (2026-12-01): el portón se deja instalado en `<prefijo>/md-rescate.sh`
//!   (persistente), no en el temporal: `/data/local/tmp` lo borra Android
//!   al reiniciar y `$HOME` es temporal en Android.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn state_dir() -> String {
    crate::cockpit_server::state_dir()
}

fn prefijo() -> PathBuf {
    PathBuf::from(crate::movil::instalador::Config::del_entorno().prefijo)
}

/// El log de la última pasada (para leerlo mientras corre).
fn log_path() -> PathBuf {
    PathBuf::from(state_dir()).join("rescate.log")
}

/// El portón instalado (persistente).
fn script_path() -> PathBuf {
    prefijo().join("md-rescate.sh")
}

/// El fichero con el PID del rescate en curso (para no lanzar dos).
fn pid_path() -> PathBuf {
    PathBuf::from(state_dir()).join("rescate.pid")
}

/// Lanza el rescate en segundo plano.  Devuelve el pid y el log.
pub fn lanzar() -> Value {
    // Si ya hay uno en curso, NO se lanza otro (dos rescates se pelean por
    // el túnel y por el binario: MEASURED en el banco, el segundo falla).
    if let Some(pid) = rescate_en_curso() {
        return json!({
            "ok": false,
            "error": "ya_esta_corriendo",
            "pid": pid,
            "motivo": format!("a rescue is already running (pid {}): another one is not launched", pid),
        });
    }
    let script = script_path();
    if !script.exists() {
        return json!({
            "ok": false,
            "error": "no_hay_rescate",
            "motivo": format!(
                "{} is not installed (run the rescue command once on the phone; the gate stays there and from then on it can be launched from here)",
                script.display()
            ),
        });
    }
    let log = log_path();
    if let Some(dir) = log.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let salida = match std::fs::File::create(&log) {
        Ok(f) => f,
        Err(e) => {
            return json!({"ok": false, "error": "no_se_puede_crear_el_log", "motivo": e.to_string()})
        }
    };
    let salida2 = match salida.try_clone() {
        Ok(f) => f,
        Err(e) => {
            return json!({"ok": false, "error": "no_se_puede_crear_el_log", "motivo": e.to_string()})
        }
    };
    // `--auto`: nunca pregunta (esto es una tubería, no un terminal).
    let hijo = std::process::Command::new("sh")
        .arg(script.as_os_str())
        .arg("--auto")
        .stdout(std::process::Stdio::from(salida))
        .stderr(std::process::Stdio::from(salida2))
        .spawn();
    match hijo {
        Ok(h) => {
            let _ = escribir_pid(h.id());
            json!({
                "ok": true,
                "pid": h.id(),
                "log": log.to_string_lossy().to_string(),
                "aviso": "launched; the output shows up live in the log",
            })
        }
        Err(e) => json!({"ok": false, "error": "no_se_puede_lanzar", "motivo": e.to_string()}),
    }
}

/// El estado de la última pasada: si corre y las últimas líneas.
pub fn estado(lineas: usize) -> Value {
    let log = log_path();
    let texto = std::fs::read_to_string(&log).unwrap_or_default();
    let todas: Vec<&str> = texto.lines().collect();
    let n = if lineas == 0 { 200 } else { lineas };
    let desde = todas.len().saturating_sub(n);
    let trozo: Vec<&str> = todas[desde..].to_vec();
    json!({
        "ok": true,
        "log": log.to_string_lossy().to_string(),
        "lineas": trozo,
        "total": todas.len(),
        "script": script_path().to_string_lossy().to_string(),
        "instalado": script_path().exists(),
        "en_curso": rescate_en_curso(),
    })
}

/// El PID del rescate en curso (si el proceso sigue vivo).
fn rescate_en_curso() -> Option<u32> {
    let texto = std::fs::read_to_string(pid_path()).ok()?;
    let pid: u32 = texto.trim().parse().ok()?;
    if proceso_vivo(pid) {
        Some(pid)
    } else {
        // El proceso ya no está: el fichero es basura.
        let _ = std::fs::remove_file(pid_path());
        None
    }
}

/// ¿Sigue vivo el proceso?  (`/proc/<pid>` es lo único fiable en Android).
fn proceso_vivo(pid: u32) -> bool {
    Path::new(&format!("/proc/{}", pid)).exists()
}

/// Guarda el PID del rescate en curso.
fn escribir_pid(pid: u32) -> std::io::Result<()> {
    std::fs::write(pid_path(), pid.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_estado_no_falla_si_no_hay_log() {
        let v = estado(10);
        assert_eq!(v.get("ok").and_then(|x| x.as_bool()), Some(true));
        assert!(v.get("lineas").map(|x| x.is_array()).unwrap_or(false));
    }
}
