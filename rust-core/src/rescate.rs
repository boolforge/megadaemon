//! `rescate` — lanzar el comando de rescate **desde la web**.
//!
//! WHY (boss request, 2026-12-01)
//! ----------------------------------------
//! *"That all this can be done through web ui"*: the rescue was a command
//! that had to be copied to the mobile by hand and pasted.  From here you launch and
//! sees the LIVE output (which is what was missing: the script now dumps the
//! salida paso a paso).
//!
//! CÓMO
//! ----
//! * El **portón** (`deploy/md-rescate.sh`) es shell por naturaleza: es lo
//! FIRST, it runs on a broken mobile phone, when there is still no binary
//! to install.  It is not reimplemented here: it is invoked.
//! * The output goes to a file and the UI reads it: this is how it looks LIVE,
//! same as in the terminal.
//! * MEASURED (2026-12-01): el portón se deja instalado en `<prefijo>/md-rescate.sh`
//!   (persistente), no en el temporal: `/data/local/tmp` lo borra Android
//!   al reiniciar y `$HOME` es temporal en Android.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn state_dir() -> String {
    crate::cockpit_server::state_dir()
}

fn prefijo() -> PathBuf {
    PathBuf::from(crate::mobile::instalador::Config::del_entorno().prefijo)
}

// ---------------------------------------------------------------------------
// THE KNOBS OF THE RESCUE
// ---------------------------------------------------------------------------

/// The file with the PID of the rescue that is running.
fn ruta_pid() -> String {
    crate::effective_config::string_de("sistema.rescate_pid", "rescate.pid")
}

/// The file with the live output of the rescue.
fn ruta_log() -> String {
    crate::effective_config::string_de("sistema.rescate_log", "rescate.log")
}

/// The name of the gate of the rescue inside the prefix.
fn nombre_script() -> String {
    crate::effective_config::string_de("sistema.rescate_script", "md-rescate.sh")
}

/// How many lines of the log are returned when the caller does not say.
fn lineas_por_defecto() -> usize {
    crate::effective_config::u64_de("sistema.rescate_lineas", 200) as usize
}

/// The log of the last pass (to read while running).
fn log_path() -> PathBuf {
    PathBuf::from(state_dir()).join(ruta_log())
}

/// El portón instalado (persistente).
fn script_path() -> PathBuf {
    prefijo().join(nombre_script())
}

/// The file with the PID of the rescue in progress (so as not to launch two).
fn pid_path() -> PathBuf {
    PathBuf::from(state_dir()).join(ruta_pid())
}

/// The gate that the daemon has INSIDE (to be able to install it with a
/// click, without copying anything by hand to the mobile).
///
/// MEASURED (2026-12-03): the boss: "the rescue gate is not installable."
/// MEDIDO: el porton solo vivia en el repo (`deploy/md-rescate.sh`): en el
/// mobile had to be installed by hand, and the UI could only say "no
/// instalado".  Ahora el daemon lo lleva dentro (`include_str!`) y lo
/// install where it belongs with one click.
const SCRIPT: &str = include_str!("../../deploy/md-rescate.sh");

/// Install the rescue gate in the prefix (to be able to launch it from
/// aqui).  Es idempotente y atomico.
pub fn instalar() -> Value {
    let destino = script_path();
    if let Some(parent) = destino.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return json!({
                "ok": false,
                "error": format!("mkdir {}: {}", parent.display(), e),
            });
        }
    }
    let tmp = destino.with_extension("sh.tmp");
    if let Err(e) = std::fs::write(&tmp, SCRIPT) {
        return json!({
            "ok": false,
            "error": format!("write {}: {}", tmp.display(), e),
        });
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)) {
            let _ = std::fs::remove_file(&tmp);
            return json!({ "ok": false, "error": format!("chmod: {}", e) });
        }
    }
    if let Err(e) = std::fs::rename(&tmp, &destino) {
        let _ = std::fs::remove_file(&tmp);
        return json!({
            "ok": false,
            "error": format!("rename {}: {}", destino.display(), e),
        });
    }
    json!({
        "ok": true,
        "installed": true,
        "path": destino.to_string_lossy(),
        "bytes": SCRIPT.len(),
        "note": "the rescue gate is installed in the prefix: it can be launched from here",
    })
}

/// Launch rescue in the background.  Returns the pid and the log.
pub fn lanzar() -> Value {
    // If there is already one in progress, another is NOT launched (two rescues fight over
    // the tunnel and through the binary: MEASURED in the bank, the second one fails).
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
        Ok(mut h) => {
            let pid = h.id();
            let _ = escribir_pid(pid);
            // MEASURED (2026-12-05): el `Child` se soltaba sin esperarle ⇒ un
            // zombie for every rescue.  A thread picks it up.
            std::thread::spawn(move || {
                let _ = h.wait();
            });
            json!({
                "ok": true,
                "pid": pid,
                "log": log.to_string_lossy().to_string(),
                "aviso": "launched; the output shows up live in the log",
            })
        }
        Err(e) => json!({"ok": false, "error": "no_se_puede_lanzar", "motivo": e.to_string()}),
    }
}

/// The status of the last pass: whether it runs and the last lines.
pub fn estado(lineas: usize) -> Value {
    // MEASURED (2026-12-04, el jefe: "Could not launch the rescue:
    // md-rescate.sh is not installed"): the gate was carried inside the
    // binary but it only installed with one click, so the UI said "no
    // is installed” and the button did nothing.  Now the state installs it
    // if it is missing (it is idempotent and atomic): the UI never runs out again
    // gate for a clean display.
    if !script_path().exists() {
        let _ = instalar();
    }
    let log = log_path();
    let texto = std::fs::read_to_string(&log).unwrap_or_default();
    let todas: Vec<&str> = texto.lines().collect();
    let n = if lineas == 0 {
        lineas_por_defecto()
    } else {
        lineas
    };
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

/// The PID of the rescue in progress (if the process is still alive).
fn rescate_en_curso() -> Option<u32> {
    let texto = std::fs::read_to_string(pid_path()).ok()?;
    let pid: u32 = texto.trim().parse().ok()?;
    if proceso_vivo(pid) {
        Some(pid)
    } else {
        // The process is no longer there: the file is garbage.
        let _ = std::fs::remove_file(pid_path());
        None
    }
}

/// ¿Sigue vivo el proceso?  (`/proc/<pid>` es lo único fiable en Android).
fn proceso_vivo(pid: u32) -> bool {
    Path::new(&format!("/proc/{}", pid)).exists()
}

/// Saves the PID of the rescue in progress.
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
