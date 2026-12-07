//! Bitácora de desarrollo del daemon (`devlog.json`).
//!
//! MEASURED (2026-11-23): la ruta `/api/devlog` existía desde hacía tiempo pero
//! **siempre devolvía `[]`**:
//!
//! 1. `read_json_file_fallback()` acepta **sólo objetos** (por un pánico
//!    antiguo de serde al indexar un array) ⇒ un `devlog.json` que es un
//!    array se rechazaba siempre.
//! 2. **Nothing** was writing the file ⇒ even if the array was accepted, it was
//!    vacío.
//!
//! Aquí se arregla las dos cosas: un escritor (`append`) y un lector
//! (`leer`) que aceptan el formato array, con rotación para que no crezca
//! without limit.  It is a log of **events** (what changed and when), not
//! telemetría: la telemetría vive en `/api/v2/system` y en los logs.
//!
//! The file lives in the **state dir** of the daemon (volatile on Android
//! `/data/local/tmp` ⇒ en el móvil se pierde al reiniciar; en el estado
//! persistente se conserva).

use serde_json::{json, Value};
use std::path::PathBuf;

/// Maximum entries that are saved (rotation per header).
pub const MAX_ENTRADAS: usize = 200;

/// Log file path.
pub fn ruta() -> PathBuf {
    PathBuf::from(crate::state_dir::state_dir()).join("devlog.json")
}

/// Add an event to the log.
///
/// `evento` es una etiqueta corta y estable (`auto_update`,
/// `instrumentacion`, `respaldo`…); `detalle` es un objeto libre.
/// It never fails loudly: if it cannot be written, it is ignored (a
/// missing event cannot take down the daemon).
pub fn append(evento: &str, detalle: Value) {
    let p = ruta();
    let mut entradas = leer_entries();
    entradas.insert(
        0,
        json!({
            "ts": crate::webui::now_epoch(),
            "iso": crate::webui::now_iso(),
            "evento": evento,
            "detalle": detalle,
        }),
    );
    if entradas.len() > MAX_ENTRADAS {
        entradas.truncate(MAX_ENTRADAS);
    }
    if let Some(dir) = p.parent() {
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
    }
    let txt = match serde_json::to_string_pretty(&Value::Array(entradas)) {
        Ok(t) => t,
        Err(_) => return,
    };
    // Atomic write: A midcut does not leave a corrupted devlog.json.
    let tmp = p.with_extension("json.tmp");
    if std::fs::write(&tmp, txt).is_err() {
        return;
    }
    if std::fs::rename(&tmp, &p).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    set_0600(&p);
}

/// Read the entries (array). If the file does not exist or is corrupt: empty.
pub fn leer_entries() -> Vec<Value> {
    let txt = match std::fs::read_to_string(ruta()) {
        Ok(t) => t,
        Err(_) => return vec![],
    };
    match serde_json::from_str::<Value>(&txt) {
        Ok(Value::Array(a)) => a,
        Ok(Value::Object(o)) => o
            .get("entradas")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default(),
        _ => vec![],
    }
}

/// Log view for the API.
pub fn leer() -> Value {
    let p = ruta();
    let entradas = leer_entries();
    json!({
        "ok": true,
        "ruta": p.to_string_lossy(),
        "existe": p.exists(),
        "total": entradas.len(),
        "entradas": entradas,
        "nota": "event log of the daemon (not telemetry). It rotates at {} entries.".replace("{}", &MAX_ENTRADAS.to_string()),
    })
}

fn set_0600(p: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test uses its own state dir so as not to touch that of the daemon.
    ///
    /// MEASURED 2026-11-25 (CI rojo): el directorio era
    /// `md-devlog-test-{pid}` ⇒ **todos los tests de este binario lo
    /// share** (the PID is that of the process) and, since the tests run in
    /// PARALLEL, they stepped on each other: one read the entry that the
    /// otro (`left: String("masa")`, `right: "prueba"`).  Ahora cada
    /// call has its own directory (atomic counter).
    ///
    /// MEASURED 2026-11-25 (CI rojo, 2ª vez): este helper FIJABA
    /// `MEGADAEMON_STATE_DIR`, que es una variable de ENTORNO GLOBAL del
    /// process ⇒ in parallel, another test read (or deleted) the directory
    /// this.  No environment variables are touched anymore: the state of each
    /// test es su temporal por hilo (`state_dir::state_dir_de_test()`), y
    /// here it is only cleaned when finished.
    fn con_state_dir_tmp<T>(f: impl FnOnce() -> T) -> T {
        let dir = crate::cockpit_server::state_dir();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir de test");
        let r = f();
        let _ = std::fs::remove_dir_all(&dir);
        r
    }

    #[test]
    fn append_escribe_un_array_y_se_lee() {
        con_state_dir_tmp(|| {
            append("prueba", json!({"n": 1}));
            let v = leer();
            assert_eq!(v["total"], 1);
            assert_eq!(v["entradas"][0]["evento"], "prueba");
            assert_eq!(v["entradas"][0]["detalle"]["n"], 1);
            // the file is an ARRAY (not an object): reader v1 rejected it
            let txt = std::fs::read_to_string(ruta()).expect("fichero");
            let parsed: Value = serde_json::from_str(&txt).expect("json");
            assert!(parsed.is_array(), "devlog.json debe ser un array");
        });
    }

    #[test]
    fn la_rotacion_deja_el_maximo() {
        con_state_dir_tmp(|| {
            for i in 0..(MAX_ENTRADAS + 10) {
                append("masa", json!({ "i": i }));
            }
            let v = leer();
            assert_eq!(v["total"], MAX_ENTRADAS);
            // the most recent goes first
            assert_eq!(v["entradas"][0]["detalle"]["i"], MAX_ENTRADAS + 9);
        });
    }
}
