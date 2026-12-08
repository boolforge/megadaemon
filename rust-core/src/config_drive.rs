//! `config-drive` — the configuration of the daemon can ARRIVE through
//! Google Drive.
//!
//! WHY
//! ---
//! MEASURED (2026-12-05, the phone of the boss): the tunnel was down for
//! hours and the daemon answered 502.  The only way into the phone was the
//! tunnel, so nothing could be fixed from the outside: the fleet was blind.
//! Drive is the one channel that does NOT go through the tunnel: the phone
//! already has its credential and it talks to Drive every day (the backup
//! goes there).
//!
//! So a small file in Drive carries the configuration of the daemon.  The
//! daemon polls it, checks every knob against the REGISTRY of the real
//! knobs (a knob that does not exist is refused), checks the range, writes
//! it and leaves the trace in the journal of the changes.
//!
//! THE RULES (they are the point)
//! -------------------------------
//!   * Only knobs that REALLY EXIST and are READ can be set: the registry
//!     (`crate::knobs::todas`) is the source of truth.
//!   * The range of the knob is respected (the minimum and the maximum of
//!     its declaration).
//!   * The configuration is validated before it is written
//!     (`effective_config::validar`).
//!   * Every change is written down in the journal, with the source
//!     (`drive`), so the boss sees who changed what.
//!   * The same content is NOT applied twice (the sha256 of the last
//!     applied file is remembered).
//!   * With the knob `auto_mejora.drive_config` off, nothing is read at
//!     all: no network, no file.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::Duration;

/// The name of the file in Drive.
pub const FICHERO: &str = "megadaemon-config.json";

/// The HTTP client (the same timeouts as the rest of the daemon).
fn agente() -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(crate::effective_config::u64_de(
            "drive.timeout_global_s",
            900,
        ))))
        .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
            "drive.timeout_connect_s",
            20,
        ))))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

/// The percent encoding of a query (ASCII, the safe set of the RFC).
fn porcentual(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || "-_.~".contains(c) {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The state directory (the knob wins, the environment is the usual).
fn dir_estado(state_dir: Option<&str>) -> Option<PathBuf> {
    if let Some(s) = state_dir {
        if !s.trim().is_empty() {
            return Some(PathBuf::from(s.trim()));
        }
    }
    std::env::var("MEGADAEMON_STATE_DIR")
        .ok()
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

/// The file that remembers the last applied content.
fn ruta_marca(state_dir: Option<&str>) -> Option<PathBuf> {
    dir_estado(state_dir).map(|p| p.join("drive-config.sha256"))
}

/// The SHA-256 of a text (the fingerprint of what was applied).
fn sha256_texto(texto: &str) -> String {
    let mut h = Sha256::new();
    h.update(texto.as_bytes());
    // sha2 0.11: the digest is an `Array` and it does not implement
    // `LowerHex`; `util_text::hex` builds the same string as before.
    crate::util_text::hex(&h.finalize())
}

/// The registry of the real knobs: the dotted path of every one of them.
fn rutas_reales() -> Vec<String> {
    crate::knobs::todas()
        .iter()
        .map(|k| format!("{}.{}", k.seccion, k.clave))
        .collect()
}

/// The bounds of a knob (its declaration).
fn limites_de(ruta: &str) -> Option<(Option<f64>, Option<f64>)> {
    crate::knobs::todas()
        .iter()
        .find(|k| format!("{}.{}", k.seccion, k.clave) == ruta)
        .map(|k| (k.min, k.max))
}

/// Nests a dotted path into an object (`a.b` -> `{"a": {"b": ...}}`).
fn anida(ruta: &str, valor: Value) -> Value {
    let partes: Vec<&str> = ruta.split('.').collect();
    let mut v = valor;
    for p in partes.iter().rev() {
        let mut m = serde_json::Map::new();
        m.insert(p.to_string(), v);
        v = Value::Object(m);
    }
    v
}

/// The files of Drive with that name (the newest first).
fn listar(state_dir: Option<&str>) -> Result<Vec<Value>, String> {
    let (ak, av) = crate::google_auth::auth_header(state_dir)?;
    let q = format!("name = '{FICHERO}' and trashed = false");
    let url = format!(
        "{}?q={}&orderBy=modifiedTime%20desc&fields=files(id,name,modifiedTime,size)&supportsAllDrives=true",
        crate::drive_client::DRIVE_API,
        porcentual(&q)
    );
    let resp = agente()
        .get(&url)
        .header(ak, av)
        .call()
        .map_err(|e| format!("listar Drive: {e}"))?;
    let st = resp.status().as_u16();
    if st != 200 {
        return Err(format!("listar Drive devolvió {st}"));
    }
    let texto = resp.into_body().read_to_string().unwrap_or_default();
    let v: Value = serde_json::from_str(&texto).map_err(|e| format!("listar Drive: {e}"))?;
    let files = v
        .get("files")
        .and_then(|f| f.as_array())
        .cloned()
        .unwrap_or_default();
    Ok(files)
}

/// Downloads the content of a file of Drive.
fn descargar(file_id: &str, state_dir: Option<&str>) -> Result<String, String> {
    let (ak, av) = crate::google_auth::auth_header(state_dir)?;
    let url = format!(
        "{}/{}?alt=media&supportsAllDrives=true",
        crate::drive_client::DRIVE_API,
        file_id
    );
    let resp = agente()
        .get(&url)
        .header(ak, av)
        .call()
        .map_err(|e| format!("descargar {file_id}: {e}"))?;
    let st = resp.status().as_u16();
    if st != 200 {
        return Err(format!("descargar {file_id} devolvió {st}"));
    }
    Ok(resp.into_body().read_to_string().unwrap_or_default())
}

/// Applies the configuration that arrives through Drive.
///
/// The file is a JSON with a `knobs` object: the dotted path of the knob
/// and its value.  Everything else is ignored.
pub fn aplicar_desde_drive(state_dir: Option<&str>) -> Value {
    if !crate::effective_config::bool_de("auto_mejora.drive_config", true) {
        return json!({
            "ok": true,
            "skipped": true,
            "reason": "the configuration from Drive is disabled (auto_mejora.drive_config)",
        });
    }
    let archivos = match listar(state_dir) {
        Ok(a) => a,
        Err(e) => {
            return json!({"ok": false, "error": e, "aplicados": 0});
        }
    };
    let Some(primero) = archivos.first() else {
        return json!({
            "ok": true,
            "skipped": true,
            "reason": format!("there is no {FICHERO} in Drive"),
        });
    };
    let Some(file_id) = primero.get("id").and_then(|i| i.as_str()) else {
        return json!({"ok": false, "error": "the file of Drive has no id"});
    };
    let texto = match descargar(file_id, state_dir) {
        Ok(t) => t,
        Err(e) => {
            return json!({"ok": false, "error": e, "aplicados": 0});
        }
    };

    // The same content is not applied twice.
    let marca = sha256_texto(&texto);
    if let Some(ruta) = ruta_marca(state_dir) {
        if let Ok(prev) = std::fs::read_to_string(&ruta) {
            if prev.trim() == marca {
                return json!({
                    "ok": true,
                    "skipped": true,
                    "reason": "the file of Drive did not change",
                    "file_id": file_id,
                });
            }
        }
    }

    let v: Value = match serde_json::from_str(&texto) {
        Ok(v) => v,
        Err(e) => {
            return json!({"ok": false, "error": format!("the file of Drive is not JSON: {e}")});
        }
    };
    let Some(knobs) = v.get("knobs").and_then(|k| k.as_object()) else {
        return json!({
            "ok": false,
            "error": "the file of Drive has no knobs object",
            "file_id": file_id,
        });
    };

    let reales = rutas_reales();
    let mut cambios = serde_json::Map::new();
    let mut aplicadas = Vec::new();
    let mut rechazados = Vec::new();
    for (ruta, valor) in knobs {
        if !reales.contains(ruta) {
            rechazados.push(json!({"knob": ruta, "motivo": "it is not a real knob"}));
            continue;
        }
        // The range of the declaration is respected.
        if let Some((Some(min), Some(max))) = limites_de(ruta) {
            if let Some(n) = valor.as_f64() {
                if n < min || n > max {
                    rechazados.push(json!({
                        "knob": ruta,
                        "motivo": format!("out of the range {min}..={max}"),
                    }));
                    continue;
                }
            }
        }
        let antes = crate::effective_config::valor(ruta).unwrap_or(Value::Null);
        if antes == *valor {
            continue;
        }
        let anidado = anida(ruta, valor.clone());
        if let Some(m) = anidado.as_object() {
            for (k, v) in m {
                cambios.insert(k.clone(), v.clone());
            }
        }
        aplicadas.push(json!({"knob": ruta, "from": antes, "to": valor}));
    }

    if cambios.is_empty() {
        return json!({
            "ok": true,
            "aplicados": 0,
            "file_id": file_id,
            "rechazados": rechazados,
            "nota": "there was nothing new to apply",
        });
    }

    // The configuration validates itself before it is written.
    let cambios_v = Value::Object(cambios);
    if let Err(e) = crate::effective_config::validar(&cambios_v) {
        return json!({
            "ok": false,
            "error": format!("the configuration rejects the changes: {e}"),
            "rechazados": rechazados,
        });
    }
    if let Err(e) = crate::effective_config::escribir(&cambios_v) {
        return json!({"ok": false, "error": e, "rechazados": rechazados});
    }
    for a in &aplicadas {
        let ruta = a.get("knob").and_then(|k| k.as_str()).unwrap_or("");
        let desde = a.get("from").map(|v| v.to_string()).unwrap_or_default();
        let hasta = a.get("to").map(|v| v.to_string()).unwrap_or_default();
        crate::webui::anotar_cambio(
            ruta,
            &format!("{desde} -> {hasta}"),
            "applied from Google Drive",
            "drive",
        );
    }
    // The mark of what was applied.
    if let Some(ruta) = ruta_marca(state_dir) {
        if let Some(dir) = ruta.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&ruta, &marca);
    }
    json!({
        "ok": true,
        "aplicados": aplicadas.len(),
        "cambios": aplicadas,
        "rechazados": rechazados,
        "file_id": file_id,
    })
}

/// The state of the channel (the UI reads it).
pub fn estado(state_dir: Option<&str>) -> Value {
    json!({
        "ok": true,
        "fichero": FICHERO,
        "activado": crate::effective_config::bool_de("auto_mejora.drive_config", true),
        "marca": ruta_marca(state_dir)
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| s.trim().to_string()),
        "knobs_reales": rutas_reales().len(),
    })
}

/// The thread that polls the configuration of Drive.
pub fn bucle(min: u64) -> Result<std::thread::JoinHandle<()>, String> {
    std::thread::Builder::new()
        .name("config-drive".to_string())
        .spawn(move || loop {
            let espera = if crate::battery_advanced::modo_ahorro_activo() {
                min.max(1) * 4
            } else {
                min.max(1)
            };
            std::thread::sleep(Duration::from_secs(espera * 60));
            let sd = std::env::var("MEGADAEMON_STATE_DIR").ok();
            let informe = aplicar_desde_drive(sd.as_deref());
            if let Some(n) = informe.get("aplicados").and_then(|n| n.as_u64()) {
                if n > 0 {
                    eprintln!("config-drive: {n} knob(s) applied from Drive");
                }
            }
        })
        .map_err(|e| format!("the thread of the configuration of Drive could not be started: {e}"))
}

/// The tool of the module.
pub fn tool_dispatch(args: &Value) -> Value {
    let accion = args
        .get("accion")
        .and_then(|a| a.as_str())
        .unwrap_or("aplicar")
        .to_string();
    let sd = std::env::var("MEGADAEMON_STATE_DIR").ok();
    match accion.as_str() {
        "aplicar" => aplicar_desde_drive(sd.as_deref()),
        "estado" => estado(sd.as_deref()),
        _ => json!({"ok": false, "error": format!("unknown action: {accion}")}),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_porcentual_no_rompe_nada() {
        assert_eq!(porcentual("a b"), "a%20b");
        assert_eq!(porcentual("a=b"), "a%3Db");
        assert_eq!(
            porcentual("megadaemon-config.json"),
            "megadaemon-config.json"
        );
    }

    #[test]
    fn el_anidado_es_el_camino_punteado() {
        let v = anida("a.b", json!(3));
        assert_eq!(
            v.get("a").and_then(|a| a.get("b")).and_then(|b| b.as_i64()),
            Some(3)
        );
    }

    #[test]
    fn un_knob_que_no_existe_no_se_aplica() {
        let reales = rutas_reales();
        assert!(reales.contains(&"auto_update.intervalo_min".to_string()));
        assert!(!reales.contains(&"no.existe".to_string()));
    }

    #[test]
    fn los_limites_vienen_de_la_declaracion() {
        let (min, max) = limites_de("auto_update.intervalo_min").unwrap();
        assert!(min.is_some());
        assert!(max.is_some());
    }

    #[test]
    fn la_sha_marca_el_contenido() {
        assert_eq!(sha256_texto("a"), sha256_texto("a"));
        assert_ne!(sha256_texto("a"), sha256_texto("b"));
    }
}
