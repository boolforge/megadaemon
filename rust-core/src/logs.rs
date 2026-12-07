//! MegaDaemon — **log reader**.
//!
//! THE PROBLEM
//! -----------
//! The daemon wrote to 4 different places (`/sdcard/megadaemon.log`,
//! `state/auto_update.log`, `prefix/tunnel.log`, NDJSON journals) and
//! **none of them was visible** from the Web UI.  When something failed on
//! the phone, the only way to find out was a hand written `root_exec`.
//!
//! WHAT IT DOES
//! ------------
//! A **single** catalog of log sources, with:
//!
//! * `listar()` => what is there, how much it weighs, when it was written.
//! * `tail()` => the last N lines, with a text and a level filter.
//! * NDJSON support (every line is parsed as an event => the UI can paint
//!   structured events, not only text).
//!
//! CHEAP
//! -----
//! It reads **only the end** of the file (it looks for the last line break
//! backwards), so it does not matter if the phone's log weighs 50 MB: it is
//! never loaded into memory.

use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

/// A log source.
pub struct Fuente {
    pub id: &'static str,
    pub nombre: &'static str,
    pub tipo: &'static str, // "texto" | "ndjson"
    pub ruta: PathBuf,
}

fn prefijo() -> String {
    std::env::var("MEGADAEMON_PREFIX").unwrap_or_else(|_| "/data/adb/megadaemon".to_string())
}

fn sdcard() -> PathBuf {
    PathBuf::from("/sdcard")
}

/// Catalog of sources: one single list, the UI paints it whole.
pub fn fuentes() -> Vec<Fuente> {
    let estado = crate::cockpit_server::state_dir();
    let p = prefijo();
    vec![
        Fuente {
            id: "daemon",
            nombre: "Daemon (stdout del supervisor)",
            tipo: "texto",
            ruta: PathBuf::from(format!("{}/megadaemon.log", sdcard().display())),
        },
        Fuente {
            id: "auto_update",
            nombre: "Auto-actualización",
            tipo: "texto",
            ruta: PathBuf::from(format!("{estado}/auto_update.log")),
        },
        Fuente {
            id: "tunnel",
            nombre: "Túnel web (Cloudflare)",
            tipo: "texto",
            ruta: PathBuf::from(format!("{p}/tunnel.log")),
        },
        Fuente {
            id: "mcp_tunnel",
            nombre: "Túnel MCP",
            tipo: "texto",
            ruta: PathBuf::from(format!("{p}/mcp_tunnel.log")),
        },
        Fuente {
            id: "bridge",
            nombre: "Bridge web (Python legacy)",
            tipo: "texto",
            ruta: PathBuf::from(format!("{p}/bridge.log")),
        },
        Fuente {
            id: "mitm",
            nombre: "MITM de la DB de Antigravity",
            tipo: "texto",
            ruta: PathBuf::from(format!("{p}/mitm_sqlite.log")),
        },
        Fuente {
            // MEASURED (2026-12-05, the boss): this source pointed at the log
            // of the SHELL supervisor (`99-megadaemon.sh`), which does not
            // run any more (the supervisor is the native binary): the source
            // could never have a file.  The native supervisor writes the
            // journal of the restarts in the prefix.
            id: "supervisor",
            nombre: "Supervisor (reinicios)",
            tipo: "texto",
            ruta: PathBuf::from(format!("{p}/reinicios.log")),
        },
        Fuente {
            id: "automation",
            nombre: "Automatizaciones (journal)",
            tipo: "ndjson",
            ruta: PathBuf::from(format!("{estado}/automation_journal.ndjson")),
        },
        Fuente {
            id: "comms",
            nombre: "Comunicaciones (journal)",
            tipo: "ndjson",
            ruta: PathBuf::from(format!("{estado}/comms_journal.ndjson")),
        },
        Fuente {
            id: "ssh",
            nombre: "SSH (auditoría)",
            tipo: "ndjson",
            ruta: PathBuf::from(format!("{estado}/ssh_audit.ndjson")),
        },
        Fuente {
            id: "mesh",
            nombre: "Mesh (journal)",
            tipo: "ndjson",
            ruta: PathBuf::from(format!("{estado}/mesh_journal.ndjson")),
        },
        Fuente {
            id: "fallos",
            nombre: "Fallos del agente",
            tipo: "ndjson",
            ruta: PathBuf::from(format!("{estado}/failures.ndjson")),
        },
        Fuente {
            id: "agyshim",
            nombre: "Shim de Antigravity (traces)",
            tipo: "ndjson",
            ruta: PathBuf::from(format!("{estado}/agyshim.ndjson")),
        },
        Fuente {
            id: "instrumentacion",
            nombre: "Instrumentación AGY (estado)",
            tipo: "texto",
            ruta: crate::agy_instrumentation::ruta_estado(),
        },
        // MEASURED (2026-11-25): the Antigravity login failed and the real
        // error is NEITHER in the supervisor log NOR in the shim's NDJSON:
        // it is in the app's OWN log.  Its sources are added here.
        Fuente {
            id: "agy_app",
            nombre: "Antigravity (log de la app)",
            tipo: "texto",
            ruta: PathBuf::from("/data/user/0/com.agy/files/logs/main.log"),
        },
        Fuente {
            id: "agy_app_window",
            nombre: "Antigravity (log de la ventana)",
            tipo: "texto",
            ruta: PathBuf::from("/data/user/0/com.agy/files/logs/window1/main.log"),
        },
    ]
}

/// Looks a source up by id.
pub fn buscar(id: &str) -> Option<Fuente> {
    fuentes().into_iter().find(|f| f.id == id)
}

/// The **signature** of a log: (bytes, mtime).  If it changes, the file
/// changed.
///
/// MEASURED (2026-12-01): the SSE stream checks this signature (a `stat`)
/// instead of re-reading the last lines every 2 s: on the phone, reading
/// 64 KB every two seconds is not free.
pub fn firma(id: &str) -> Option<(u64, u64)> {
    let f = buscar(id)?;
    let m = std::fs::metadata(&f.ruta).ok()?;
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some((m.len(), mtime))
}

/// **Download** of a whole log source: the FILE itself, not its tail.
///
/// MEASURED (2026-12-02, queja del jefe): "THE LOG VIEWER SUCKS, ITS MOSTLY
/// USELESS": the viewer shows the last N lines of a stdout that weighs 1.2 MB
/// and there was NO way to take the log away.  This reads the file (the last
/// 8 MiB if it is bigger: the interesting part is at the end) and returns it
/// with the name to save it as.
pub fn descargar(id: &str) -> Result<(String, Vec<u8>), String> {
    /// Limit: 8 MiB is plenty to read and does not drown the mobile.
    const TOPE: u64 = 8 * 1024 * 1024;
    let f = buscar(id).ok_or_else(|| format!("unknown log source: {id}"))?;
    // MEASURED (2026-12-05, the boss): a source without a file answered with
    // the RAW error of the OS ("No such file or directory (os error 2)") and
    // the UI saved that JSON as if it were the log (61 bytes).
    let meta = std::fs::metadata(&f.ruta).map_err(|_| {
        format!(
            "the source '{}' has no file yet: {}",
            f.id,
            f.ruta.display()
        )
    })?;
    let mut fichero = std::fs::File::open(&f.ruta).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    if meta.len() > TOPE {
        let inicio = meta.len() - TOPE;
        fichero
            .seek(SeekFrom::Start(inicio))
            .map_err(|e| e.to_string())?;
    }
    fichero.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok((format!("{}.log", f.id), buf))
}

/// **Listing** of the sources with their real state on disk.
pub fn listar() -> Value {
    let mut out = Vec::new();
    for f in fuentes() {
        let meta = std::fs::metadata(&f.ruta).ok();
        let (existe, tam, mtime) = match &meta {
            Some(m) => (
                true,
                m.len(),
                m.modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            ),
            None => (false, 0u64, 0u64),
        };
        out.push(json!({
            "id": f.id,
            "nombre": f.nombre,
            "tipo": f.tipo,
            "ruta": f.ruta.to_string_lossy(),
            "existe": existe,
            "bytes": tam,
            "mtime": mtime,
        }));
    }
    json!({ "ok": true, "fuentes": out })
}

/// Reads the last `lineas` lines of a file without loading it whole.
///
/// Strategy: the last 64 KB are read (or the whole file if it is smaller)
/// and split into lines.  If there are not enough lines, the block is
/// enlarged (up to 1 MB) and it is retried.
fn leer_final(ruta: &PathBuf, lineas: usize) -> Result<Vec<String>, String> {
    let mut f = std::fs::File::open(ruta).map_err(|e| e.to_string())?;
    let tam = f.metadata().map_err(|e| e.to_string())?.len();
    let mut bloque = 64 * 1024u64;
    loop {
        let inicio = tam.saturating_sub(bloque);
        f.seek(SeekFrom::Start(inicio)).map_err(|e| e.to_string())?;
        let mut buf = Vec::with_capacity(bloque as usize);
        f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        let texto = String::from_utf8_lossy(&buf);
        let mut l: Vec<&str> = texto.lines().collect();
        // If the block starts in the middle of a line, the first one is partial.
        if inicio > 0 && !l.is_empty() {
            l.remove(0);
        }
        if l.len() > lineas || bloque >= 1024 * 1024 {
            let ini = l.len().saturating_sub(lineas);
            return Ok(l[ini..].iter().map(|s| s.to_string()).collect());
        }
        bloque *= 4;
    }
}

/// Levels recognized in the log lines.
fn nivel(linea: &str) -> Option<&'static str> {
    let l = linea.to_ascii_uppercase();
    for n in [
        "ERROR", "FATAL", "PANIC", "WARN", "WARNING", "INFO", "DEBUG", "TRACE",
    ] {
        if l.contains(n) {
            return Some(match n {
                "ERROR" | "FATAL" | "PANIC" => "error",
                "WARN" | "WARNING" => "warn",
                "INFO" => "info",
                _ => "debug",
            });
        }
    }
    None
}

/// **Tail** of a source.
///
/// * `lineas`: how many lines to return (100 by default, 2000 max).
/// * `filtro`: substring (case insensitive) — empty means all of them.
/// * `nivel`: level filter (`error`/`warn`/`info`/`debug`).
/// * `contiene_error`: error lines only (shortcut).
pub fn tail(id: &str, lineas: usize, filtro: &str, nivel_f: &str, desde: usize) -> Value {
    let Some(f) = buscar(id) else {
        return json!({"ok": false, "error": format!("fuente de log desconocida: {id}")});
    };
    if !f.ruta.exists() {
        return json!({
            "ok": true, "id": id, "ruta": f.ruta.to_string_lossy(),
            "existe": false, "lineas": [], "total": 0,
            "aviso": "el fichero no existe todavia",
        });
    }
    let n = lineas.clamp(1, 2000);
    let todas = match leer_final(&f.ruta, n * 4) {
        Ok(v) => v,
        Err(e) => {
            return json!({"ok": false, "id": id, "error": format!("leer {}: {e}", f.ruta.display())})
        }
    };
    let filtro_l = filtro.to_lowercase();
    let nivel_deseado = if nivel_f.is_empty() {
        None
    } else {
        Some(nivel_f)
    };
    let mut out = Vec::new();
    let mut total = 0usize;
    for (i, l) in todas.iter().enumerate() {
        if i < desde {
            continue;
        }
        let lvl = nivel(l);
        let pasa_texto = filtro_l.is_empty() || l.to_lowercase().contains(&filtro_l);
        let pasa_nivel = match nivel_deseado {
            None => true,
            Some(nd) => lvl.map(|x| x == nd).unwrap_or(false),
        };
        if !pasa_texto || !pasa_nivel {
            continue;
        }
        total += 1;
        let mut item = json!({"n": i, "texto": l, "nivel": lvl.unwrap_or("info")});
        if f.tipo == "ndjson" {
            if let Ok(v) = serde_json::from_str::<Value>(l) {
                item["evento"] = v;
            }
        }
        out.push(item);
        if out.len() >= n {
            break;
        }
    }
    json!({
        "ok": true, "id": id, "ruta": f.ruta.to_string_lossy(), "existe": true,
        "lineas": out, "total": total, "pedidas": n,
    })
}

/// Summary: how many error lines each source has (for the health view).
pub fn resumen() -> Value {
    let mut out = Vec::new();
    for f in fuentes() {
        if !f.ruta.exists() {
            continue;
        }
        let lineas = leer_final(&f.ruta, 400).unwrap_or_default();
        let err = lineas
            .iter()
            .filter(|l| matches!(nivel(l), Some("error")))
            .count();
        let warn = lineas
            .iter()
            .filter(|l| matches!(nivel(l), Some("warn")))
            .count();
        out.push(json!({
            "id": f.id, "nombre": f.nombre, "errores": err, "avisos": warn,
            "lineas_muestreadas": lineas.len(),
        }));
    }
    json!({ "ok": true, "resumen": out })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_catalogo_tiene_fuentes_conocidas() {
        let f = fuentes();
        assert!(f.len() >= 10);
        assert!(f.iter().any(|x| x.id == "daemon"));
        assert!(f.iter().any(|x| x.id == "auto_update"));
        assert!(f.iter().any(|x| x.id == "automation"));
    }

    #[test]
    fn listar_nunca_falla() {
        let v = listar();
        assert_eq!(v.get("ok").and_then(|x| x.as_bool()), Some(true));
        assert!(v.get("fuentes").and_then(|x| x.as_array()).is_some());
    }

    #[test]
    fn una_fuente_inexistente_no_es_un_error() {
        let v = tail("no-existe", 10, "", "", 0);
        assert_eq!(v.get("ok").and_then(|x| x.as_bool()), Some(false));
        let v2 = tail("daemon", 10, "", "", 0);
        // the daemon may not exist: it still has to return something valid
        assert!(v2.get("ok").is_some());
    }

    #[test]
    fn el_nivel_se_detecta() {
        assert_eq!(nivel("ERROR: fallo"), Some("error"));
        assert_eq!(nivel("WARN aviso"), Some("warn"));
        assert_eq!(nivel("todo bien"), None);
    }
}
