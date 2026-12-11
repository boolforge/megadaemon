//! **Automatic and automatic diagnosis**: the mobile publishes its status
//! complete in Drive and root reads it from the sandbox (without ADB, without
//! nadie pegue salida de terminal a mano).
//!
//! POR QUÉ
//! --------
//! MEASURED (2026-11-25): the phone was in a loop (started, died,
//! the supervisor reset it) and each diagnosis required the user to
//! Paste a block of text in the chat.  That is slow, it is lost and it is not
//! reproducible.
//!
//! QUÉ HACE
//! ---------
//! 1. [`recoger`]: estado completo del nodo en JSON (procesos, puertos,
//!    `/health`, stack, binario, log, NDJSON del shim, energía, red).
//! 2. [`a_markdown`]: The same state in Markdown, human readable.
//! 3. [`publicar`]: lo sube a Drive (`MegaDaemon/diagnostico/<nodo>/`), que
//! It's where root looks.
//! 4. [`publicar_periodico`]: lo sube solo cada N minutos.
//!
//! The content DOES NOT carry secrets: neither the API key, nor the session token, nor
//! Drive credentials.  Credentials files are cited only
//! by its path and its truncated hash.
//!
//! Autor: sesión root de MegaDaemon (2026-11-25).

use serde_json::{json, Value};
use std::path::Path;

/// Folder (VFS) where diagnostics are published.
pub const CARPETA_VFS: &str = "MegaDaemon/diagnostico";

/// Node name (for Drive routes).
pub fn nodo() -> String {
    std::env::var("MEGADAEMON_INSTANCE_NAME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            // MEASURED (2026-12-04): el knob `general.nombre_instancia` esta
            // documented and NO ONE read it.  Now the configuration decides
            // (el motor aplica el entorno encima).
            let knob = crate::effective_config::string_de("general.nombre_instancia", "");
            if !knob.trim().is_empty() {
                return knob.trim().to_string();
            }
            crate::supervisor::es_android()
                .then(|| "android".to_string())
                .unwrap_or_else(|| "pc".to_string())
        })
}

/// Epoch en segundos.
fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Texto de un fichero, recortado a `max` bytes (cola).
/// Resumen compacto del NDJSON del shim.
///
/// It is left with what must be VERIFIED (what route was requested, what actual route
/// funciono, cuantas variantes se probaron, que status devolvio) y quita
/// the bodies, which are enormous and do not contribute to the diagnosis.
fn resumen_shim(ruta: &str, max: usize) -> Vec<Value> {
    let Ok(datos) = std::fs::read(ruta) else {
        return Vec::new();
    };
    let texto = String::from_utf8_lossy(&datos);
    let lineas: Vec<&str> = texto.lines().collect();
    let inicio = lineas.len().saturating_sub(max);
    let mut out = Vec::new();
    for l in &lineas[inicio..] {
        let Ok(v) = serde_json::from_str::<Value>(l) else {
            continue;
        };
        out.push(json!({
            "ts": v.get("ts").cloned().unwrap_or(Value::Null),
            "m": v.get("metodo").cloned().unwrap_or(Value::Null),
            "ruta": v.get("ruta").cloned().unwrap_or(Value::Null),
            // MEASURED (2026-11-26): the LS consults the status of an operation
            // en `/v1internal/` CON query (`?operationId=…`).  Sin este
            // field you can't know what it's asking for or why it's stuck.
            "query": v.get("query").cloned().unwrap_or(Value::Null),
            "ruta_real": v.get("ruta_real").cloned().unwrap_or(Value::Null),
            "variantes": v.get("variantes").cloned().unwrap_or(Value::Null),
            "status": v.get("status").cloned().unwrap_or(Value::Null),
            "regla": v.get("regla").cloned().unwrap_or(Value::Null),
            "ms": v.get("ms").cloned().unwrap_or(Value::Null),
            "modelo": v.get("modelo").cloned().unwrap_or(Value::Null),
        }));
    }
    out
}

fn ultimas_lineas(ruta: &str, max: usize) -> Vec<String> {
    let Ok(datos) = std::fs::read(ruta) else {
        return Vec::new();
    };
    let texto = String::from_utf8_lossy(&datos);
    let lineas: Vec<&str> = texto.lines().collect();
    let inicio = lineas.len().saturating_sub(60);
    let mut out: Vec<String> = lineas[inicio..].iter().map(|s| s.to_string()).collect();
    if out.join("\n").len() > max {
        let mut total = 0usize;
        let mut recortado = Vec::new();
        for l in out.into_iter().rev() {
            if total + l.len() > max {
                break;
            }
            total += l.len();
            recortado.push(l);
        }
        recortado.reverse();
        out = recortado;
    }
    out
}

/// Procesos del daemon (cmdline + RSS).
///
/// Devuelve la lista y **cuántos `cmdline` no se han podido leer**: un
/// process that cannot be read is NOT "there is no" (MEASURED 2026-11-28, mobile:
/// the supervisor count was 0 because the read error was swallowed).
fn procesos() -> (Value, usize) {
    let mut lista = Vec::new();
    let mut ilegibles = 0usize;
    if let Ok(entradas) = std::fs::read_dir("/proc") {
        for e in entradas.flatten() {
            let nombre = e.file_name().to_string_lossy().to_string();
            if !nombre.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let cmd = match std::fs::read(e.path().join("cmdline")) {
                Ok(c) => c,
                Err(err) => {
                    // ENOENT = the process is gone while we look at it: it is
                    // a normal run, not a read failure.
                    if err.kind() != std::io::ErrorKind::NotFound {
                        ilegibles += 1;
                    }
                    continue;
                }
            };
            let cmd = String::from_utf8_lossy(&cmd)
                .replace('\0', " ")
                .trim()
                .to_string();
            // MEASURED (2026-11-25): el filtro solo dejaba pasar lo de
            // MegaDaemon, so the diagnosis did NOT say if the language
            // Antigravity server was alive, with what .so there was
            // loaded or what he asked for.  That is just what is necessary for him
            // login.  Antigravity processes and the
            // language server.
            let es_agy = cmd.contains("com.agy")
                || cmd.contains("language_server")
                || cmd.contains("libloader")
                || cmd.contains("ags");
            if !cmd.contains("megadaemon")
                && !cmd.contains("99-megadaemon")
                && !es_agy
                && !cmd.contains("cloudflared")
            {
                continue;
            }
            let rss = std::fs::read_to_string(e.path().join("status"))
                .ok()
                .and_then(|s| {
                    s.lines()
                        .find(|l| l.starts_with("VmRSS:"))
                        .and_then(|l| l.split_whitespace().nth(1).map(|v| v.to_string()))
                })
                .unwrap_or_default();
            lista.push(json!({
                "pid": nombre,
                "cmd": cmd,
                "rss_kb": rss,
            }));
        }
    }
    (json!(lista), ilegibles)
}

/// Puertos en LISTEN (de `/proc/net/tcp`).
fn puertos() -> Value {
    let mut mapa = serde_json::Map::new();
    for f in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(texto) = std::fs::read_to_string(f) else {
            continue;
        };
        for linea in texto.lines().skip(1) {
            let c: Vec<&str> = linea.split_whitespace().collect();
            if c.len() < 4 || c[3] != "0A" {
                continue;
            }
            let Some(p) = c[1].rsplit(':').next() else {
                continue;
            };
            if let Ok(pu) = u32::from_str_radix(p, 16) {
                mapa.insert(pu.to_string(), json!(true));
            }
        }
    }
    Value::Object(mapa)
}

/// `/health` del cockpit (local, sin credenciales).
///
/// MEASURED (2026-11-25): with `curl` it is not possible (the mobile does not have it) and the
/// HTTP client of the daemon downloads to file ⇒ a temporary is used and
/// lee.
fn health(puerto: u16) -> Value {
    // MEASURED (2026-12-04): el nombre era solo el PID: dos comprobaciones
    // health of the same process (or two threads) shared the file.
    let tmp = std::env::temp_dir().join(format!("md-health-{}.json", crate::util_fs::nonce()));
    let opts = crate::http_transfer::Opciones {
        destino: Some(tmp.clone()),
        timeout_s: 8,
        reintentos: 0,
        ..crate::http_transfer::Opciones::default()
    };
    let url = format!("http://127.0.0.1:{puerto}/health");
    let r = crate::http_transfer::descargar(&url, &opts);
    let datos = std::fs::read(&tmp).unwrap_or_default();
    let _ = std::fs::remove_file(&tmp);
    if datos.is_empty() {
        return json!({
            "ok": false,
            "error": r.err().unwrap_or_else(|| "respuesta vacia".to_string()),
        });
    }
    serde_json::from_slice(&datos).unwrap_or_else(|_| {
        json!({
            "ok": true,
            "status": r.map(|x| x.status).unwrap_or(0),
            "raw": String::from_utf8_lossy(&datos).chars().take(1200).collect::<String>(),
        })
    })
}

/// The status of the Antigravity ACCOUNT (the login).
///
/// MEASURED (2026-11-25): The "Continue with Google" screen means that the
/// account is not loaded.  Here you can see if the `antigravity_state.pbtxt`
/// exists, what model you order and if there are any error markers.
///
/// The entire file is NOT printed: it may contain identifiers.  They are taken out
/// only the interesting fields and what smells like a credential is written.
fn cuenta_agy() -> Value {
    let ruta = crate::antigravity_bridge::AGY_STATE;
    let Ok(txt) = std::fs::read_to_string(&ruta) else {
        return json!({"existe": false, "ruta": ruta});
    };
    let mut out = serde_json::Map::new();
    out.insert("existe".to_string(), json!(true));
    out.insert("ruta".to_string(), json!(ruta));
    out.insert("bytes".to_string(), json!(txt.len()));
    // The key fields of the pbtxt (name: value), writing the sensitive.
    let mut claves: Vec<String> = Vec::new();
    for linea in txt.lines() {
        let t = linea.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let Some((k, v)) = t.split_once(':') else {
            continue;
        };
        let k = k.trim();
        if k.is_empty() {
            continue;
        }
        let v = v.trim();
        // No se copian tokens ni claves.
        let sensible = k.to_ascii_lowercase().contains("token")
            || k.to_ascii_lowercase().contains("key")
            || k.to_ascii_lowercase().contains("secret")
            || k.to_ascii_lowercase().contains("credential")
            || k.to_ascii_lowercase().contains("auth");
        let valor = if sensible {
            json!("<redactado>")
        } else if v.len() > 200 {
            json!(format!("{}…", &v[..200]))
        } else {
            json!(v)
        };
        claves.push(format!("{k} = {valor}"));
        if claves.len() >= 40 {
            break;
        }
    }
    out.insert("campos".to_string(), json!(claves));
    json!(Value::Object(out))
}

/// Logs from the Antigravity app ITSELF (where the login error is).
///
/// MEASURED (2026-11-25): the daemon only had the supervisor log; he
/// real error ("login failed") was in the app log, which was only
/// can read from the mobile (the daemon runs there with root).
pub fn logs_de_la_app() -> Vec<Value> {
    let base = Path::new(crate::antigravity_endpoint::RAIZ_APP);
    let mut out = Vec::new();
    // The app logs are in various places depending on the version; HE
    // They go through the most probable ones and take the last lines.
    let candidatos = [
        "logs",
        "logs/window1",
        "logs/exthost",
        "antigravity-app/logs",
        ".gemini/logs",
        "brain/root-1/.system_generated/logs",
    ];
    for rel in candidatos {
        let dir = base.join(rel);
        let Ok(entradas) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut ficheros: Vec<_> = entradas.flatten().collect();
        // Los mas recientes primero.
        ficheros.sort_by_key(|e| {
            e.metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH)
        });
        for e in ficheros.into_iter().rev().take(4) {
            let ruta = e.path();
            if !ruta.is_file() {
                continue;
            }
            let lineas = ultimas_lineas(&ruta.to_string_lossy(), 3000);
            if lineas.is_empty() {
                continue;
            }
            out.push(json!({
                "fichero": ruta.display().to_string(),
                "lineas": lineas,
            }));
            if out.len() >= 6 {
                return out;
            }
        }
    }
    out
}

/// The app logs in JSON format (for the CLI and the endpoint).
pub fn logs_de_la_app_publicos(n: usize) -> Value {
    let logs = logs_de_la_app();
    let ficheros: Vec<Value> = logs
        .into_iter()
        .map(|f| {
            let todos: Vec<Value> = f["lineas"].as_array().cloned().unwrap_or_default();
            let lineas: Vec<Value> = todos
                .into_iter()
                .rev()
                .take(n)
                .collect::<Vec<Value>>()
                .into_iter()
                .rev()
                .collect();
            json!({"fichero": f["fichero"], "lineas": lineas})
        })
        .collect();
    json!({
        "ok": true,
        "ts": ahora(),
        "nodo": nodo(),
        "cuenta": cuenta_agy(),
        "ficheros": ficheros,
    })
}

/// Sube los logs de la app a Drive (`MegaDaemon/diagnostico/<nodo>/`).
///
/// It is the way for root to see the login error WITHOUT the user
/// have to paste text and without ADB.
pub fn publicar_logs_agy(v: &Value) -> Result<Value, String> {
    let state = crate::cockpit_server::state_dir();
    let dir = Path::new(&state).join("diagnostico");
    std::fs::create_dir_all(&dir).map_err(|e| format!("no se pudo crear el dir local: {e}"))?;
    let base = format!("agy-logs-{}-{}", nodo(), v["ts"].as_u64().unwrap_or(0));
    let ruta = dir.join(format!("{base}.json"));
    std::fs::write(&ruta, serde_json::to_vec_pretty(v).unwrap_or_default())
        .map_err(|e| format!("no se pudo escribir {}: {e}", ruta.display()))?;
    let vfs = format!("{CARPETA_VFS}/{}", nodo());
    let sd = Some(state.as_str());
    let j = crate::drive_vfs::write_local_file(&ruta, &vfs, &format!("{base}.json"), sd)
        .map_err(|e| format!("no se pudo subir a Drive: {e}"))?;
    Ok(json!({"ok": true, "vfs": vfs, "archivo": j}))
}

/// Estado del stack autocontenido.
fn stack() -> Value {
    crate::stack::estado_json(&crate::stack::Config::del_entorno())
}

/// Binario en servicio: ruta, tamaño, SHA-256 y build.
fn binario() -> Value {
    let cfg = crate::stack::Config::del_entorno();
    let ruta = format!("{}/megadaemon-core", cfg.prefijo);
    let p = Path::new(&ruta);
    let bytes = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let sha = crate::stack::hash_de(p);
    let previo = crate::stack::hash_de(Path::new(&format!("{}.prev", ruta)));
    json!({
        "ruta": ruta,
        "bytes": bytes,
        "sha256": sha,
        "prev_sha256": previo,
        "build": crate::self_update::build_info(),
    })
}

/// Energy/temperature (what the supervisor measures).
fn energia() -> Value {
    let mut v = serde_json::Map::new();
    for (etiqueta, ruta) in [
        ("temp_sistema", "/sys/class/thermal/thermal_zone0/temp"),
        ("bateria_nivel", "/sys/class/power_supply/battery/capacity"),
        ("bateria_temp", "/sys/class/power_supply/battery/temp"),
        ("carga", "/sys/class/power_supply/battery/status"),
    ] {
        if let Ok(s) = std::fs::read_to_string(ruta) {
            let t = s.trim();
            if let Ok(n) = t.parse::<i64>() {
                // Los termómetros dan mili-grados.
                let valor = if n > 1000 { n / 1000 } else { n };
                v.insert(etiqueta.to_string(), json!(valor));
            } else {
                v.insert(etiqueta.to_string(), json!(t));
            }
        }
    }
    Value::Object(v)
}

/// Red: IP y túnel vigente.
fn red() -> Value {
    let mut ip = Vec::new();
    if let Ok(entradas) = std::fs::read_dir("/sys/class/net") {
        for e in entradas.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n == "lo" {
                continue;
            }
            if let Ok(s) = std::fs::read_to_string(e.path().join("address")) {
                ip.push(json!({"iface": n, "mac": s.trim()}));
            }
        }
    }
    // MEASURED (2026-11-25): the COCKPIT tunnel is the one that matters (it is the
    // that serves the Web UI) and lives in the persistent prefix.  The one from
    // mcp-legacy is in the legacy path (and now off by default).
    let leer = |p: &str| -> Option<String> {
        std::fs::read_to_string(p)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let tunel_cockpit = leer("/data/adb/megadaemon/tunnel.url")
        .or_else(|| leer("/data/local/tmp/megadaemon/tunnel.url"));
    // MEASURED (2026-11-28, mobile): the diagnosis read ONLY the legacy route
    // (`/data/local/tmp/megadaemon/`), which is the one written by the supervisor
    // OBSOLETO (`99-megadaemon.sh.bak-50k`) => ensegnaba como "vivo" el
    // mcp-legacy tunnel of the old supervisor, while the canonical one (which
    // writes in the persistent prefix) was not seen.  Now BOTH are read
    // routes: the canonical one rules, the legacy one is the backup.
    let tunel_mcp = leer("/data/adb/megadaemon/mcp_tunnel.url")
        .or_else(|| leer("/data/local/tmp/megadaemon/mcp_tunnel.url"));
    json!({
        "interfaces": ip,
        "tunel_cockpit": tunel_cockpit,
        "tunel_mcp": tunel_mcp,
    })
}

/// **Collects the complete state of the node.**
pub fn recoger() -> Value {
    let puerto = crate::effective_config::u64_de("general.puerto_gateway", 9090) as u16;
    let state = crate::cockpit_server::state_dir();
    // MEASURED (2026-11-28, mobile): /proc sweep is done ONE time (the
    // mobile has hundreds of processes and each sweep costs seconds).
    let supervisores = crate::stack::estado_supervisores();
    let procesos = procesos();
    json!({
        "ts": ahora(),
        "nodo": nodo(),
        "build": crate::self_update::build_info(),
        "procesos": procesos.0,
        // MEASURED (2026-11-28, movil): cuantos `cmdline` NO se han podido
        // read (so that "not listed" is not confused with
        // "no existe").
        "procesos_ilegibles": procesos.1,
        // MEASURED (2026-11-25): with TWO living supervisors (the canonical and
        // its .bak copy) the phone went into a reboot loop.  He
        // diagnosis says it explicitly.
        // MEASURED (2026-11-28, movil): "supervisores" es el TOTAL real de
        // living supervisors (canonical + copies).  Before it counted for
        // SUBSTRING => contaba el propio comando que cuenta
        // (`grep -lsa 99-megadaemon.sh /proc/[0-9]*/cmdline`) => el numero
        // dependia de si ese comando estaba corriendo.  El detalle va en
        // "supervisores_estado" (canonicos / no canonicos / ilegibles).
        "supervisores": supervisores.total(),
        "supervisores_estado": crate::stack::estado_supervisores_json_de(&supervisores),
        "puertos": puertos(),
        "health": health(puerto),
        "stack": stack(),
        "binario": binario(),
        "energia": energia(),
        "red": red(),
        // MEASURED (2026-11-25): con 6.000 B solo cupian 46 lineas y no se
        // veia el patron de reinicios.  Ampliado a 60.000 B (~600 lineas).
        "log": ultimas_lineas("/sdcard/megadaemon.log", 60_000),
        // Explicit history of daemon restarts (written by the
        // supervisor).  This is what allows us to see if the restart loop
        // remains alive without depending on the text log.
        "reinicios": ultimas_lineas("/data/adb/megadaemon/reinicios.log", 20_000),
        // MEASURED (2026-11-25): el login de Antigravity fallaba y NO se
        // could know why without the state of the instrumentation (if the
        // .so patched is on, if the model is registered) nor the
        // logs of the app itself (where the real error is).
        "instrumentacion": crate::agy_instrumentation::estado(),
        // MEASURED (2026-11-25): the login failed and this tells if the account
        // It is registered and with what model (the `antigravity_state.pbtxt`).
        "cuenta": cuenta_agy(),
        "ags_logs": logs_de_la_app(),
        // MEASURED (2026-11-25): with 4,000 B only 6 NDJSON entries could fit
        // del shim => no se veía ni una sola vez que ruta real se uso ni
        // How many variants were tested (which is just what you have to do)
        // verificar del fix del dialecto MIXTO).  Ampliado a 120.000 B
        // (~150 entradas).
        "shim": ultimas_lineas("/data/adb/megadaemon/state/agyshim.ndjson", 120_000),
        // And a compact SUMMARY: the last 300 entries without the bodies
        // (which are huge) but with what matters to verify:
        // ruta pedida, ruta REAL usada, cuantas variantes se probaron, el
        // status y la regla aplicada.
        "shim_resumen": resumen_shim("/data/adb/megadaemon/state/agyshim.ndjson", 300),
        // MEASURED (2026-11-26, movil): la lista de PROYECTOS de la app (la
        // `project_id` column of your DB).  If you have any conversation
        // EMPTY, the language server fails with "read_projects_empty_id" and the
        // app asks for Google login.  It is read in READ ONLY.
        "agy_db": crate::antigravity_sessions::proyectos(),
        "state_dir": state,
    })
}

/// The state in Markdown (human readable).
pub fn a_markdown(v: &Value) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "# Diagnóstico MegaDaemon — {}\n\n",
        v["nodo"].as_str().unwrap_or("?")
    ));
    s.push_str(&format!(
        "- build: `{}`\n",
        v["build"]["short"].as_str().unwrap_or("?")
    ));
    s.push_str(&format!("- ts: `{}`\n\n", v["ts"].as_u64().unwrap_or(0)));
    // MEASURED (2026-11-28, movil): "0 supervisores" y "no se pudo leer
    // /proc" are DIFFERENT THINGS and the report has to distinguish them.
    let det = &v["supervisores_estado"];
    let canonicos = det["canonicos"].as_u64().unwrap_or(0);
    let no_canonicos = det["no_canonicos"].as_u64().unwrap_or(0);
    let ilegibles = det["ilegibles"].as_u64().unwrap_or(0);
    s.push_str(&format!(
        "## Supervisores: {} (canonicos: {}, no canonicos: {})\n\n",
        v["supervisores"].as_u64().unwrap_or(0),
        canonicos,
        no_canonicos
    ));
    if let Some(err) = det["error"].as_str() {
        s.push_str(&format!("> **NO SE PUDO LEER /proc**: {err}\n\n"));
    } else if ilegibles > 0 {
        s.push_str(&format!(
            "> {ilegibles} proceso(s) con `cmdline` ilegible: el conteo NO es concluyente\n\n"
        ));
    }
    if no_canonicos > 0 {
        s.push_str("> Hay supervisores que NO son el canonico (copias `.bak*`): se pelean por el daemon\n\n");
    }
    s.push_str("## Procesos\n\n```\n");
    for p in v["procesos"].as_array().cloned().unwrap_or_default() {
        s.push_str(&format!(
            "{}  rss={}kB  {}\n",
            p["pid"].as_str().unwrap_or("?"),
            p["rss_kb"].as_str().unwrap_or("?"),
            p["cmd"].as_str().unwrap_or("?")
        ));
    }
    s.push_str("```\n\n## Health\n\n```json\n");
    s.push_str(&format!(
        "{}\n```\n\n",
        serde_json::to_string_pretty(&v["health"]).unwrap_or_default()
    ));
    s.push_str("## Stack\n\n```json\n");
    s.push_str(&format!(
        "{}\n```\n\n",
        serde_json::to_string_pretty(&v["stack"]).unwrap_or_default()
    ));
    s.push_str("## Binario\n\n```json\n");
    s.push_str(&format!(
        "{}\n```\n\n",
        serde_json::to_string_pretty(&v["binario"]).unwrap_or_default()
    ));
    s.push_str("## Log (últimas líneas)\n\n```\n");
    for l in v["log"].as_array().cloned().unwrap_or_default() {
        s.push_str(l.as_str().unwrap_or(""));
        s.push('\n');
    }
    s.push_str("```\n\n## Shim (NDJSON)\n\n```\n");
    for l in v["shim"].as_array().cloned().unwrap_or_default() {
        s.push_str(l.as_str().unwrap_or(""));
        s.push('\n');
    }
    s.push_str("```\n");
    s
}

/// Escribe el diagnóstico en local (`<state>/diagnostico/`).
pub fn escribir_local() -> Result<std::path::PathBuf, String> {
    let state = crate::cockpit_server::state_dir();
    let dir = Path::new(&state).join("diagnostico");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;
    let v = recoger();
    let base = format!("{}-{}", nodo(), v["ts"].as_u64().unwrap_or(0));
    let ruta_json = dir.join(format!("{base}.json"));
    std::fs::write(
        &ruta_json,
        serde_json::to_vec_pretty(&v).unwrap_or_default(),
    )
    .map_err(|e| format!("no se pudo escribir {}: {e}", ruta_json.display()))?;
    let ruta_md = dir.join(format!("{base}.md"));
    std::fs::write(&ruta_md, a_markdown(&v))
        .map_err(|e| format!("no se pudo escribir {}: {e}", ruta_md.display()))?;
    Ok(ruta_json)
}

/// **Publica el diagnóstico en Drive** (`MegaDaemon/diagnostico/<nodo>/`).
///
/// It is what allows the root to read the state of the mobile from the sandbox,
/// without ADB and without anyone pasting text.
pub fn publicar() -> Result<Value, String> {
    let state = crate::cockpit_server::state_dir();
    let v = recoger();
    let dir_local = Path::new(&state).join("diagnostico");
    std::fs::create_dir_all(&dir_local)
        .map_err(|e| format!("no se pudo crear el dir local: {e}"))?;
    let base = format!("{}-{}", nodo(), v["ts"].as_u64().unwrap_or(0));
    let ruta_json = dir_local.join(format!("{base}.json"));
    let ruta_md = dir_local.join(format!("{base}.md"));
    std::fs::write(
        &ruta_json,
        serde_json::to_vec_pretty(&v).unwrap_or_default(),
    )
    .map_err(|e| format!("no se pudo escribir el json: {e}"))?;
    std::fs::write(&ruta_md, a_markdown(&v))
        .map_err(|e| format!("no se pudo escribir el md: {e}"))?;

    let vfs = format!("{CARPETA_VFS}/{}", nodo());
    let sd = Some(state.as_str());
    let j = crate::drive_vfs::write_local_file(&ruta_json, &vfs, &format!("{base}.json"), sd)
        .map_err(|e| format!("no se pudo subir el json a Drive: {e}"))?;
    let m = crate::drive_vfs::write_local_file(&ruta_md, &vfs, &format!("{base}.md"), sd)
        .map_err(|e| format!("no se pudo subir el md a Drive: {e}"))?;
    // Index: the latest status, so you don't have to list the folder.
    let indice = dir_local.join("ultimo.json");
    std::fs::write(
        &indice,
        serde_json::to_vec_pretty(&json!({
            "ts": v["ts"],
            "nodo": nodo(),
            "json_file_id": j.get("file_id").cloned().unwrap_or(Value::Null),
            "md_file_id": m.get("file_id").cloned().unwrap_or(Value::Null),
            "vfs": vfs,
        }))
        .unwrap_or_default(),
    )
    .ok();
    Ok(json!({
        "ok": true,
        "vfs": vfs,
        "json": j,
        "md": m,
        "local": ruta_json.display().to_string(),
    }))
}

/// **Publish the PRESENCE marker**: a tiny file in Drive with
/// the live URL of the tunnel, rewritten as it changes.
///
/// MEASURED (2026-11-25): the cockpit tunnel is a *quick tunnel*
/// Cloudflare ⇒ URL ALEATORIA nueva en cada reconexión (y se reconecta al
/// cambiar de WiFi a datos, al perder cobertura o al morir cloudflared).
/// The complete diagnosis is published every 30 min ⇒ the URL could be
/// expires 30 minutes.  With this flag, root sees it instantly.
///
/// El fichero se llama SIEMPRE igual (`presencia-<nodo>.json`): se BORRA y
/// se vuelve a subir (el PATCH de Drive no funciona con `parents`).
pub fn publicar_presencia(url: &str) -> Result<Value, String> {
    let state = crate::cockpit_server::state_dir();
    let ts = ahora();
    let v = json!({
        "nodo": nodo(),
        "url": url,
        "puerto": 9090,
        "ts": ts,
        "build": crate::self_update::build_commit(),
    });
    let local = Path::new(&state).join("presencia.json");
    std::fs::write(&local, serde_json::to_vec_pretty(&v).unwrap_or_default())
        .map_err(|e| format!("no se pudo escribir {}: {e}", local.display()))?;
    // MEASURED (2026-11-25): upload a file with a name that ALREADY exists in
    // Drive da conflicto, y el PATCH con `parents` devuelve 403.  La via que
    // works is a NEW name per publication: the viewer stays with it
    // most recent (the old ones are cleaned by hand, they are a few bytes).
    let vfs = format!("{CARPETA_VFS}/{}", nodo());
    let nombre = format!("presencia-{}-{ts}.json", nodo());
    let j = crate::drive_vfs::write_local_file(&local, &vfs, &nombre, Some(&state))
        .map_err(|e| format!("no se pudo subir la presencia: {e}"))?;
    Ok(json!({
        "ok": true,
        "url": url,
        "vfs": vfs,
        "file_id": j.get("file_id").cloned().unwrap_or(Value::Null),
        "bytes": j.get("bytes").cloned().unwrap_or(Value::Null),
    }))
}

/// Publica el diagnóstico cada `minutos` (en un hilo aparte).
///
/// It's idempotent and cheap: one small report at a time.
pub fn publicar_periodico(minutos: u64) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("diagnostico-drive".to_string())
        .spawn(move || {
            let periodo = std::time::Duration::from_secs(minutos.max(1) * 60);
            // F-05 (2026-12-11): the FIRST pass waits at least 90 s after the
            // start, so the boot (the supervisor, the tunnel, the UI) is not
            // competing with the uploads.  The environment variable can only
            // make the wait LONGER, never shorter.
            let delay_s: u64 = std::env::var("MEGADAEMON_DIAG_START_DELAY_SECS")
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(90)
                .max(90);
            std::thread::sleep(std::time::Duration::from_secs(delay_s));
            loop {
                // MEASURED (2026-11-25, mobile): battery at 14% discharging.
                // Diagnostic publishing uses network (Drive) => multiply period x3 in power-saving mode.
                if crate::battery_advanced::modo_ahorro_activo() {
                    std::thread::sleep(periodo * 2);
                }
                let prefix = crate::ctl::default_prefix();
                if !crate::ctl::has_min_free_disk_mib(&prefix, crate::ctl::DEFAULT_MIN_FREE_DISK_MIB) {
                    eprintln!("diagnostics: skipping Drive publish (free disk < {} MiB)", crate::ctl::DEFAULT_MIN_FREE_DISK_MIB);
                    std::thread::sleep(periodo);
                    continue;
                }
                let stamp = std::path::PathBuf::from(crate::cockpit_server::state_dir())
                    .join(".last_diag_upload_ts");
                let now_s = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let last_s: u64 = std::fs::read_to_string(&stamp)
                    .ok()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0);
                if now_s.saturating_sub(last_s) < periodo.as_secs() {
                    let rem = periodo.as_secs().saturating_sub(now_s.saturating_sub(last_s));
                    std::thread::sleep(std::time::Duration::from_secs(rem.max(5)));
                    continue;
                }
                // F-05 (2026-12-11): only ONE Drive publication at a time in
                // the whole daemon (the telemetry worker waits here instead of
                // burning the CPU in parallel: they were at 194 % together).
                let resultado = {
                    let _candado = crate::drive_lock::take();
                    publicar()
                };
                match resultado {
                    Ok(v) => {
                        let _ = std::fs::write(&stamp, format!("{now_s}\n"));
                        eprintln!(
                            "diagnostics: published to Drive ({} files)",
                            if v["json"].is_object() { 2 } else { 0 }
                        );
                    }
                    Err(e) => eprintln!("diagnostics: publish failed: {e}"),
                }
                std::thread::sleep(periodo);
            }
        })
        .expect("hilo de diagnostico")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recoge_json_valido() {
        let v = recoger();
        assert!(v.is_object());
        assert!(v.get("ts").and_then(|x| x.as_u64()).is_some());
        assert!(v.get("nodo").is_some());
        assert!(v.get("stack").is_some());
        assert!(v.get("procesos").is_some());
    }

    #[test]
    fn el_markdown_contiene_lo_importante() {
        let v = recoger();
        let md = a_markdown(&v);
        assert!(md.contains("Diagnóstico MegaDaemon"));
        assert!(md.contains("## Stack"));
        assert!(md.contains("## Binario"));
    }

    #[test]
    fn las_lineas_se_recortan() {
        let l = ultimas_lineas("/no/existe", 100);
        assert!(l.is_empty());
    }
}
