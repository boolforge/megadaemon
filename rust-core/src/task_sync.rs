//! Task queue synchronization between nodes (via Drive).
//!
//! PROBLEM (2026-11-22): the mobile phone, the PC and each agent worked with their
//! local queue ⇒ duplicate or lost work.  Here the queue is **synchronized**
//! for the private Drive folder:
//!
//! 1. cada nodo sube su cola como `tasks-<nodo>-<ts>.json`;
//! 2. lista los ficheros `tasks-*.json` de los demás nodos;
//! 3. downloads them and **merges by id** (idempotent: import twice
//! the same task does not duplicate it);
//! 4. devuelve el resumen (subidos, importados, conflictos).
//!
//! The fusion is by id and the most advanced state wins
//! (**done > running > paused > pending**, el orden real de
//! `task_scheduler::rango_estado`), de modo que un nodo que acaba de
//! finishing a task does not reverse it.

use serde_json::{json, Value};
use std::path::PathBuf;

/// Private folder where the synchronized queue lives.
///
/// MEASURED (2026-12-04): the folder was a constant, so the queue could
/// not be synchronized anywhere else; now the knob
/// `cola.drive_carpeta` decides and this is its factory default.
const CARPETA_BACKUP: &str = "15FRlRwDQdAicoZcfKFOTzeWqJQMjXIC0";
/// Subcarpeta de la cola dentro de la carpeta privada.
///
/// MEASURED (2026-12-04): the same for the subfolder (the knob
/// `cola.drive_subcarpeta`).
const SUBCARPETA: &str = "cola-tareas";

fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn nodo_actual() -> String {
    std::env::var("MEGADAEMON_NODE")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            std::env::var("HOSTNAME")
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "pc".to_string())
        })
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Upload the local queue and bring in the queue of the other nodes.
///
/// Returns a JSON with what happened (for the agent and the log).
pub fn sincronizar_drive() -> Result<Value, String> {
    // MEASURED (2026-12-04): the knobs `drive.sincronizar` and
    // `cola.sincronizar_drive` were documented and NOBODY read them: the
    // queue ALWAYS went to Drive.  Now the configuration decides: with a
    // knob off the queue stays local and nothing is uploaded nor downloaded
    // (the report says why, so the caller does not think it was synced).
    if !crate::effective_config::bool_de("drive.sincronizar", true) {
        return Ok(json!({
            "ok": true,
            "sincronizado": false,
            "motivo": "drive.sincronizar is off",
        }));
    }
    if !crate::task_scheduler::drive_sync_enabled() {
        return Ok(json!({
            "ok": true,
            "sincronizado": false,
            "motivo": "cola.sincronizar_drive is off",
        }));
    }
    let state = crate::cockpit_server::state_dir();
    let nodo = nodo_actual();

    // 1) Carpeta de la cola (creada si no existe).
    // MEASURED (2026-12-04): the folder and the subfolder of the
    // synchronized queue were constants; now the knobs decide.
    let subcarpeta = crate::effective_config::string_de("cola.drive_subcarpeta", SUBCARPETA);
    let carpeta_id = crate::effective_config::string_de("cola.drive_carpeta", CARPETA_BACKUP);
    let carpeta = crate::drive_native::ensure_folder(&subcarpeta, &carpeta_id, Some(&state))?;

    // 2) Exportar y subir la cola local.
    let export = crate::task_scheduler::export_all_tasks(&nodo);
    let total = export["tasks"].as_array().map(|a| a.len()).unwrap_or(0);
    // Un único sello temporal: antes se llamaba `ahora()` DOS veces (fichero
    // local y nombre en Drive) y podían caer en segundos distintos ⇒ el
    // local file was left with a name that was not the one uploaded (and
    // there was a local copy left in the state dir).
    let sello = ahora();
    let nombre = format!("tasks-{nodo}-{sello}.json");
    let fichero = PathBuf::from(&state).join(&nombre);
    let txt = serde_json::to_string_pretty(&export).unwrap_or_default();
    std::fs::write(&fichero, txt.as_bytes()).map_err(|e| format!("escribir local: {e}"))?;
    let up = crate::drive_native::upload_file(
        &fichero,
        &nombre,
        &crate::drive_client::DriveTarget::folder(&carpeta),
        Some(&state),
    );
    let subido = match up {
        Ok(u) => json!({"ok": true, "id": u.file_id, "bytes": u.bytes, "sha256": u.sha256}),
        Err(e) => json!({"ok": false, "error": e}),
    };

    // 3) Listar los `tasks-*.json` de los demás nodos.
    let q = format!("'{carpeta}' in parents and name contains 'tasks-' and trashed = false");
    // MEASURED (2026-12-04): the number of files that the listing asks
    // for was a constant; now the knob decides.
    let max_ficheros = crate::effective_config::u64_de("cola.drive_lista_max", 200).max(1);
    let url = format!(
        "{}?q={}&fields=files(id,name)&pageSize={}&supportsAllDrives=true&includeItemsFromAllDrives=true",
        crate::drive_client::DRIVE_API,
        urlencode(&q),
        max_ficheros
    );
    let (ak, av) = crate::google_auth::auth_header(Some(&state))?;
    let (st, cuerpo) = crate::http_transfer::get_texto(&url, &{
        let mut o = crate::http_transfer::Opciones::default();
        o.cabeceras.push((ak, av));
        o
    })
    .map_err(|e| format!("listar cola en Drive: {e}"))?;
    // MEASURED (2026-11-23, auditoría de calidad): el status HTTP se
    // IGNORABA (`resp.1` y nada más).  Un 401/403/500 de Drive devolvía un
    // JSON de error ⇒ `lista["files"]` era `None` ⇒ el bucle no importaba
    // NADA y la función devolvía `{"ok": true, "importadas": 0}`: el
    // The caller believed the queue was synchronized when it had not been
    // synchronized nothing (silent failure).  Now the status is checked and
    // el motivo viaja en el error.
    if st >= 400 {
        // MEASURED (2026-12-04): the detail of the error was cut at
        // 160 characters; now the knob decides.
        let max_caracteres =
            crate::effective_config::u64_de("cola.drive_error_caracteres", 160) as usize;
        let detalle: String = cuerpo.chars().take(max_caracteres).collect();
        return Err(format!("listar cola en Drive: HTTP {st}: {detalle}"));
    }
    let lista: Value = serde_json::from_str(&cuerpo)
        .map_err(|e| format!("la lista de la cola en Drive no es JSON: {e}"))?;

    // 4) Descargar e importar (fusión por id).
    let mut importadas = 0usize;
    let mut actualizadas = 0usize;
    let mut descargas = Vec::new();
    for f in lista["files"].as_array().cloned().unwrap_or_default() {
        let id = f["id"].as_str().unwrap_or("").to_string();
        let name = f["name"].as_str().unwrap_or("").to_string();
        if id.is_empty() || name.starts_with(&format!("tasks-{nodo}-")) {
            continue;
        }
        let dest = PathBuf::from(&state).join(format!("sync-{name}"));
        match crate::drive_native::download_file(&id, &dest, Some(&state)) {
            Ok(b) => {
                // MEASURED (2026-11-23, auditoría de calidad): el `if let Ok`
                // was swallowing the error ⇒ a corrupt (or unreadable) remote queue
                // se saltaba en silencio y el informe decía "descargada".
                match std::fs::read_to_string(&dest) {
                    Ok(txt) => match serde_json::from_str::<Value>(&txt) {
                        Ok(v) => {
                            let (i, u) = crate::task_scheduler::merge_tasks(&v);
                            importadas += i;
                            actualizadas += u;
                            descargas.push(json!({"nombre": name, "bytes": b}));
                        }
                        Err(e) => descargas.push(json!({
                            "nombre": name, "bytes": b,
                            "error": format!("JSON inválido: {e}"),
                        })),
                    },
                    Err(e) => descargas.push(json!({
                        "nombre": name, "bytes": b,
                        "error": format!("no se pudo leer: {e}"),
                    })),
                }
            }
            Err(e) => descargas.push(json!({"nombre": name, "error": e})),
        }
    }

    Ok(json!({
        "ok": true,
        "nodo": nodo,
        "carpeta": carpeta,
        "tareas_locales": total,
        "subida": subido,
        "descargadas": descargas.len(),
        "importadas": importadas,
        "actualizadas": actualizadas,
        "cola_total": crate::task_scheduler::list().len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::urlencode;

    #[test]
    fn urlencode_escapa_lo_que_hace_falta() {
        assert_eq!(urlencode("a b"), "a%20b");
        assert_eq!(urlencode("tasks-1.json"), "tasks-1.json");
    }
}
