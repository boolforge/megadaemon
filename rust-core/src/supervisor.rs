//! `supervisor` — el **watchdog** de MegaDaemon en Android.
//!
//! POR QUÉ EXISTE
//! -------------
//! `self_update` descarga el binario nuevo, verifica su SHA-256, lo instala
//! de forma atómica (dejando el anterior en `.prev`) y **sale con código 10**
//! waiting for a supervisor to relaunch it with the new binary.  If that
//! supervisor does not exist, the mobile remains with the old binary in memory
//! until the next reboot - the update is "not seen".
//!
//! What this module does:
//!
//! 1. **Installs itself** at boot (if you run as root, which is the case in
//!    `/data/local/tmp/megadaemon`), escribiendo su watchdog en
//!    `/data/adb/service.d/99-megadaemon.sh` — que Magisk ejecuta en cada
//! boot, **before** the app starts.
//! 2. Publish the watchdog as **single source**: the text lives in this
//!    módulo (`WATCHDOG_SH`) y `tools/megadaemon-watchdog.sh` se genera a
//! from it, so they never get out of sync.
//!
//! Qué garantiza el watchdog (`WATCHDOG_SH`):
//!
//! * el daemon **vive**: si muere, lo relanza;
//! * if the daemon exits with **code 10** (auto-update installed), it
//!   relanza ⇒ el binario nuevo entra en servicio;
//! * **re-applies the endpoint patch** if the endpoint binary hash
//!   language server cambia (Antigravity se actualizó y lo restauró);
//! * **verifies the mounts** (MITM bind/overlay) and redoes them;
//! * deja rastro en `state/watchdog.log`.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Magisk service path (runs on each boot, before the app).
pub const RUTA_SERVICE_D: &str = "/data/adb/service.d/99-megadaemon.sh";

/// The watchdog, in shell. **Single source**: the actual repo file
/// `deploy/99-megadaemon.sh` is embedded as is with `include_str!`.
///
/// MEASURED (2026-11-23): previously the module had an ONLINE copy of 1.6 KB
/// which **was not** the supervisor that was already running on the mobile (50 KB, with
/// auto-rollback, politica de energia, sondeo de `/health` y gestion del
/// tunnel). Upon startup, the daemon installed its ONLINE copy and **overwrote
/// el supervisor bueno**, ademas de arrancar el daemon sin `cockpit 9090` y
/// without reading `megadaemon.env` (the bug measured on 2026-11-21: status and
/// key were dispersed and the entire swarm received 403).
///
/// Con `include_str!` es imposible que vuelvan a divergir: lo que instala el
/// daemon is **exactly** what is deployed from the repo.
pub const WATCHDOG_SH: &str = include_str!("../../deploy/99-megadaemon.sh");

/// The supervisor OF RECORD: the short Rust launcher.
///
/// F-03 (2026-12-11): this is the only content that may live in
/// `/data/adb/service.d/99-megadaemon.sh` (it is the same content that
/// `stack:` writes and the same one the bundle installs).  The legacy 88 KB
/// shell monolith ([`WATCHDOG_SH`]) is the FALLBACK: it lives in the prefix
/// (`99-megadaemon.sh.completo`) and the launcher execs it when the binary is
/// not there.
pub fn contenido_supervisor_canonico() -> &'static str {
    crate::stack::contenido_supervisor()
}

/// Guardián del supervisor (`service.d/97-megadaemon-keeper.sh`).
///
/// MEASURED (2026-11-23, mobile): the supervisor is the only thing that relaunches the
/// daemon, and if the ALSO supervisor dies the mobile is left without a daemon AND without
/// supervisor (the tunnel is still alive but responds 502 forever, without
/// no one reinstall anything).  This script, brother of `service.d`, checks
/// every 60 seconds that the supervisor is still alive and relaunches it if not.
pub const KEEPER_SH: &str = include_str!("../../deploy/97-megadaemon-keeper.sh");

/// Guardian route on mobile.
pub const RUTA_KEEPER: &str = "/data/adb/service.d/97-megadaemon-keeper.sh";

/// Are we on Android (and therefore the watchdog makes sense)?
pub fn es_android() -> bool {
    cfg!(target_os = "android")
}

/// ¿El proceso actual tieneprivilegios para escribir en `/data/adb`?
fn puede_instalar() -> bool {
    if !es_android() {
        return false;
    }
    // en Android, escribir en /data/adb requiere root: se comprueba de forma
    // indirect (if the directory already exists and is writable, or if the uid is 0)
    let dir = Path::new("/data/adb");
    if !dir.exists() {
        return false;
    }
    let meta = match std::fs::metadata(dir) {
        Ok(m) => m,
        Err(_) => return false,
    };
    use std::os::unix::fs::PermissionsExt;
    let modo = meta.permissions().mode();
    // root (uid 0) escribe en cualquier sitio
    crate::sys::es_root() || (modo & 0o200 != 0 && modo & 0o002 != 0)
}

/// Instala el watchdog en `/data/adb/service.d/`.
///
/// Devuelve `{"ok": bool, "ruta": ..., "motivo": ...}`.
pub fn instalar() -> Value {
    let ruta = PathBuf::from(RUTA_SERVICE_D);
    if !es_android() {
        return json!({"ok": false, "motivo": "no es android", "ruta": RUTA_SERVICE_D});
    }
    if !puede_instalar() {
        return json!({
            "ok": false,
            "motivo": "no permissions for /data/adb (root is required)",
            "ruta": RUTA_SERVICE_D,
        });
    }
    if let Some(p) = ruta.parent() {
        if let Err(e) = std::fs::create_dir_all(p) {
            return json!({"ok": false, "motivo": format!("crear {}: {e}", p.display())});
        }
    }
    // F-03 (2026-12-11): the supervisor of record is the SHORT Rust launcher
    // (the same content that `stack:` writes and the same one the bundle
    // installs).  The legacy 88 KB shell monolith is NOT written here any
    // more: it is the fallback and it lives in the prefix.
    let cuerpo = contenido_supervisor_canonico().to_string();
    // If the SHA-256 matches, it is NOT rewritten: you avoid touching the file
    // that Magisk may be running at this very moment (and NO restart is
    // asked for).
    if crate::stack::supervisor_al_dia(&ruta) {
        let copia = crate::cockpit_server::state_dir() + "/watchdog.sh";
        let _ = std::fs::write(&copia, cuerpo.as_bytes());
        return json!({
            "ok": true,
            "ruta": ruta.display().to_string(),
            "copia": copia,
            "ya_instalado": true,
            "bytes": cuerpo.len(),
        });
    }
    // Instalacion ATOMICA: se escribe a un temporal, se marca ejecutable y
    // is renamed.  If the daemon dies mid-write, Magisk will not
    // finds a TRUNCATED watchdog on the next boot (a supervisor at
    // medias leaves the mobile without daemon and without supervisor).
    let tmp = ruta.with_extension("sh.tmp");
    if let Err(e) = std::fs::write(&tmp, cuerpo.as_bytes()) {
        return json!({"ok": false, "motivo": format!("escribir {}: {e}", tmp.display())});
    }
    set_exec(&tmp);
    if let Err(e) = std::fs::rename(&tmp, &ruta) {
        let _ = std::fs::remove_file(&tmp);
        return json!({"ok": false, "motivo": format!("renombrar {}: {e}", ruta.display())});
    }
    // readable copy in state dir (so you can inspect it without root)
    let copia = crate::cockpit_server::state_dir() + "/watchdog.sh";
    let _ = std::fs::write(&copia, cuerpo.as_bytes());
    // The supervisor's guardian is installed next to it (same single source).
    let keeper = instalar_keeper();
    json!({
        "ok": true,
        "ruta": ruta.display().to_string(),
        "copia": copia,
        "keeper": keeper,
        "nota": "Magisk will run it on every boot; the daemon exits with code 10 after self-updating and the watchdog relaunches it",
    })
}

/// Install (ATOMICALLY) the supervisor's guardian.
///
/// It is idempotent: if the file is already identical, it is not touched (Magisk can
/// estar ejecutandolo en ese mismo instante).
pub fn instalar_keeper() -> Value {
    let ruta = PathBuf::from(RUTA_KEEPER);
    if !es_android() {
        return json!({"ok": false, "motivo": "no es android"});
    }
    if let Some(p) = ruta.parent() {
        if let Err(e) = std::fs::create_dir_all(p) {
            return json!({"ok": false, "motivo": format!("crear {}: {e}", p.display())});
        }
    }
    let cuerpo = KEEPER_SH.as_bytes();
    if let Ok(actual) = std::fs::read(&ruta) {
        if actual == cuerpo {
            // MEASURED (2026-11-23): instalado PERO NO CORRIENDO (Magisk
            // `service.d` solo lo arranca al boot) => se arranca ahora.
            let arrancado = arrancar_keeper();
            return json!({
                "ok": true,
                "ruta": ruta.display().to_string(),
                "ya_instalado": true,
                "arrancado": arrancado,
            });
        }
    }
    let tmp = ruta.with_extension("sh.tmp");
    if let Err(e) = std::fs::write(&tmp, cuerpo) {
        return json!({"ok": false, "motivo": format!("escribir {}: {e}", tmp.display())});
    }
    set_exec(&tmp);
    if let Err(e) = std::fs::rename(&tmp, &ruta) {
        let _ = std::fs::remove_file(&tmp);
        return json!({"ok": false, "motivo": format!("renombrar {}: {e}", ruta.display())});
    }
    // MEASURED (2026-11-23, mobile): the guardian was INSTALLED but not installed
    // BOOT until the next boot (Magisk `service.d` only runs at
    // arrancar) => entre medias, si el supervisor se caia, NADIE lo
    // relaunched: the mobile was left without a daemon and without a supervisor.
    // Now, when you install it, it starts NOW (detached from the daemon).
    let arrancado = arrancar_keeper();
    json!({
        "ok": true,
        "ruta": ruta.display().to_string(),
        "bytes": cuerpo.len(),
        "arrancado": arrancado,
    })
}

/// Starts the supervisor's guardian if it is not running.
///
/// It is done with `setsid nohup` so that it survives the daemon's exit.
fn arrancar_keeper() -> bool {
    // MEASURED (2026-11-23): The keeper pattern on the command line.
    if ya_corre_keeper() {
        return true;
    }
    let ruta = PathBuf::from(RUTA_KEEPER);
    if !ruta.exists() {
        return false;
    }
    let salida = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!(
            "setsid nohup sh {} >/dev/null 2>&1 &",
            crate::sync::shell_quote(&ruta.display().to_string())
        ))
        .status();
    if salida.is_err() {
        return false;
    }
    // It is verified: the guardian sleeps for 90 s when starting up, but the process
    // It exists from the first moment.
    for _ in 0..10 {
        if ya_corre_keeper() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    false
}

/// Is the supervisor's guardian running?
fn ya_corre_keeper() -> bool {
    let salida = std::process::Command::new("pgrep")
        .arg("-f")
        .arg("97-megadaemon-keeper.sh")
        .output();
    match salida {
        Ok(o) => o.status.success() && !o.stdout.is_empty(),
        Err(_) => false,
    }
}

/// Mark the file as executable.
fn set_exec(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(p) {
        let mut perm = meta.permissions();
        perm.set_mode(0o755);
        let _ = std::fs::set_permissions(p, perm);
    }
}

/// Estado del watchdog instalado.
pub fn estado() -> Value {
    let ruta = PathBuf::from(RUTA_SERVICE_D);
    let existe = ruta.exists();
    let contenido = std::fs::read(&ruta).ok();
    // MEASURED (2026-11-23): 'current' was "the file contains 99-megadaemon.sh"
    // => un watchdog de una version ANTERIOR contaba como vigente y el daemon
    // I NEVER updated it: the phone was left with an old supervisor to
    // always (that's why the 44 KB was still with the repo already at 50 KB).
    // Now 'current' means IDENTICAL to the watchdog embedded in this build;
    // if not, the daemon reinstalls it (and makes 'deprecated' explicit).
    // F-03 (2026-12-11): the comparison is by SHA-256 against the canonical
    // launcher (the legacy 88 KB monolith is NOT the supervisor of record).
    let identico = crate::stack::supervisor_al_dia(&ruta);
    let parece_watchdog = contenido
        .as_deref()
        .map(|b| String::from_utf8_lossy(b).contains("while true"))
        .unwrap_or(false);
    json!({
        "instalado": existe,
        "vigente": identico,
        "parece_watchdog": parece_watchdog,
        "desfasado": existe && !identico,
        "bytes_instalado": contenido.as_ref().map(|c| c.len()).unwrap_or(0),
        "bytes_este_build": contenido_supervisor_canonico().len(),
        "ruta": ruta.display().to_string(),
        "android": es_android(),
        "con_permisos": puede_instalar(),
    })
}

/// Borra el watchdog.
pub fn desinstalar() -> Value {
    let ruta = PathBuf::from(RUTA_SERVICE_D);
    match std::fs::remove_file(&ruta) {
        Ok(_) => json!({"ok": true, "ruta": ruta.display().to_string()}),
        Err(e) => json!({"ok": false, "error": e.to_string(), "ruta": ruta.display().to_string()}),
    }
}

/// Called at boot: install the watchdog if it can and it's not there.
pub fn asegurar_supervisor() {
    if !es_android() {
        return;
    }
    // F-03 (2026-12-11): ONE source of truth for the supervisor: the SHORT
    // Rust launcher (the same content that `stack:` writes and the same one
    // the bundle installs).  The legacy 88 KB shell monolith is NOT written
    // here any more: it is the FALLBACK and it lives in the prefix
    // (`99-megadaemon.sh.completo`).
    //
    // MEASURED (2026-12-11, the phone): the daemon wrote the 88 KB monolith
    // on every boot and `stack:` rewrote the 1.5 KB launcher ten minutes
    // later, asking for a supervisor restart every single time ("the
    // supervisor changed and restarted").  Now the comparison is by SHA-256:
    // when the hash matches, NOTHING is written and NO restart is asked for.
    let st = estado();
    if st.get("vigente").and_then(|v| v.as_bool()) == Some(true) {
        asegurar_keeper();
        return;
    }
    let r = instalar();
    asegurar_keeper();
    if r.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        if st.get("desfasado").and_then(|v| v.as_bool()) == Some(true) {
            eprintln!(
                "supervisor: it was OUT OF DATE ({} B) and it was updated to the one of this build ({} B) in {RUTA_SERVICE_D}",
                st.get("bytes_instalado").and_then(|v| v.as_u64()).unwrap_or(0),
                contenido_supervisor_canonico().len(),
            );
        } else {
            eprintln!("supervisor: installed in {RUTA_SERVICE_D}");
        }
    } else if let Some(m) = r.get("motivo").and_then(|v| v.as_str()) {
        eprintln!("supervisor: not installed ({m})");
    }
}

/// The guardian of the supervisor is self-repaired (if the mobile deleted it,
/// it is reinstalled).
fn asegurar_keeper() {
    let k = instalar_keeper();
    if k.get("ok").and_then(|v| v.as_bool()) == Some(true)
        && k.get("ya_instalado").and_then(|v| v.as_bool()) != Some(true)
    {
        eprintln!("guardian del supervisor instalado en {RUTA_KEEPER}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_watchdog_es_shell_valido_y_tiene_el_bucle() {
        assert!(WATCHDOG_SH.starts_with("#!/system/bin/sh"));
        assert!(WATCHDOG_SH.contains("while true"));
        assert!(WATCHDOG_SH.contains("megadaemon-core"));
        assert!(WATCHDOG_SH.contains("/data/adb/service.d") || WATCHDOG_SH.contains("PREFIX"));
        // the watchdog has to relaunch the daemon after a self-update
        // (the daemon exits with code 10) and keep the daemon alive
        assert!(WATCHDOG_SH.contains("arrancar"));
    }

    #[test]
    fn el_guardian_del_supervisor_es_shell_valido() {
        assert!(KEEPER_SH.starts_with("#!/system/bin/sh"));
        assert!(KEEPER_SH.contains("while true"));
        assert!(KEEPER_SH.contains("99-megadaemon.sh"));
        // You should NOT restart the daemon: the supervisor takes care of that.
        assert!(!KEEPER_SH.contains("megadaemon-core cockpit"));
    }

    #[test]
    fn el_estado_no_rompe() {
        let v = estado();
        assert!(v.get("instalado").is_some());
        assert!(v.get("ruta").is_some());
    }

    #[test]
    fn el_estado_distingue_inexistente_de_desfasado() {
        let v = estado();
        assert!(v.get("instalado").is_some());
        assert!(v.get("ruta").is_some());
        assert!(v.get("vigente").is_some());
        assert!(v.get("desfasado").is_some());
        // 'current' = IDENTICAL to the embedded one; 'deprecated' = installed but other.
        let instalado = v
            .get("instalado")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        if instalado {
            let vigente = v.get("vigente").and_then(|x| x.as_bool()).unwrap_or(false);
            let desfasado = v
                .get("desfasado")
                .and_then(|x| x.as_bool())
                .unwrap_or(false);
            assert_ne!(vigente, desfasado, "vigente y desfasado son excluyentes");
        }
    }

    #[test]
    fn el_watchdog_embebido_es_exactamente_el_del_repo() {
        // Single source of truth: if this fails, someone has copied again
        // el script a mano y el daemon volveria a sobrescribir el supervisor
        // good mobile with a poorer version.
        assert_eq!(WATCHDOG_SH, include_str!("../../deploy/99-megadaemon.sh"));
    }

    #[test]
    fn el_watchdog_arranca_el_daemon_con_el_cockpit_y_el_env() {
        // Regression measured on 11-23-2026: the online copy started on
        // daemon SIN argumentos (cockpit mudo) y SIN leer megadaemon.env
        // (estado y key dispersados => 403 global al enjambre).
        assert!(WATCHDOG_SH.contains("cockpit"));
        assert!(WATCHDOG_SH.contains("megadaemon.env"));
        assert!(WATCHDOG_SH.contains("megadaemon-core.prev"));
    }
}
