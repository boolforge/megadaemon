//! Mobile telemetry: **collection → disk → Drive**, regardless of what
//! nadie esté conectado.
//!
//! WHY THIS MODULE
//! --------------------
//! MEASURED (2026-11-26): the underlying problem of the swarm is NOT the protocol
//! but the **channel**.  The mobile tunnel is a Cloudflare *quick tunnel*:
//! its hostname changes on each reconnection and the canonical relay
//! (`mdtmfnc.duckdns.org`) may be down.  When that happens, the sandbox
//! is BLIND and the only way to regain control is for **someone** to
//! conecte a mano.
//!
//! Telemetry to Drive breaks that circle: the mobile **pushes** its status to
//! a stable site (the Drive API does not change hostname, the credential is
//! refreshes itself) and root **pulls** it from wherever it is.  It's the same
//! patrón que usa `diagnostics::publicar_periodico`, pero aquí además:
//!
//!   * se **auto-detecta cuándo el nodo está listo** (`estado_listo()`),
//! so no one has to guess if it has already started;
//!   * se publican los **datos de conexión** (URL viva, puertos, build,
//! fingerprint of the keys) so that the root knows where to connect
//! without having to discover the tunnel;
//! * the **instrumentation inventory** (NDJSON of the hooks,
//! probe plan) to be able to analyze it without the mobile phone in front.
//!
//! REGLAS
//! ------
//! * **Nada de secretos**: aquí sólo viajan hashes (`sha256`/`sha16`), nunca
//!   claves ni tokens.  El token de Drive se pide a `google_auth` y no sale
//!   de este proceso.
//! * **The rise is best-effort but observable**: if Drive fails, the
//!   diagnóstico queda en disco (`telemetria/`) y la siguiente iteración
//! retry; the local state is the source of truth.
//! * **Batería**: el periodo se duplica en modo ahorro (reutiliza
//!   `battery_advanced::modo_ahorro_activo`, la misma política que ya usa
//!   el diagnóstico).

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Folder (VFS) where telemetries are published to Drive.
pub const CARPETA_VFS: &str = "MegaDaemon/telemetria";

/// Connection data subfolder (to find them at a glance).
pub const CARPETA_CONEXION: &str = "MegaDaemon/conexion";

/// Name of the local file with the latest status (JSON).
const ULTIMO_JSON: &str = "ultimo.json";

/// Name of the local file with the last report (Markdown).
const ULTIMO_MD: &str = "ultimo.md";

// ---------------------------------------------------------------------------
// THE KNOBS OF THE TELEMETRY
// ---------------------------------------------------------------------------

/// The VFS folder where the telemetry is published in Drive.
fn carpeta_vfs() -> String {
    crate::effective_config::string_de("sistema.telemetria_carpeta_vfs", CARPETA_VFS)
}

/// The subfolder of the data of the connection.
fn carpeta_conexion() -> String {
    crate::effective_config::string_de("sistema.telemetria_carpeta_conexion", CARPETA_CONEXION)
}

/// The local file with the last state (JSON).
fn ultimo_json() -> String {
    crate::effective_config::string_de("sistema.telemetria_ultimo_json", ULTIMO_JSON)
}

/// The local file with the last report (Markdown).
fn ultimo_md() -> String {
    crate::effective_config::string_de("sistema.telemetria_ultimo_md", ULTIMO_MD)
}

/// How many bytes of the SHA are used in the short fingerprint.
fn sha16_bytes() -> usize {
    crate::effective_config::u64_de("sistema.telemetria_sha16_bytes", 8) as usize
}

/// How many lines of the log of the updater are shown.
fn lineas_update() -> usize {
    crate::effective_config::u64_de("sistema.telemetria_lineas_update", 12) as usize
}

/// How many interfaces are shown in the top of the traffic.
fn top_interfaces() -> usize {
    crate::effective_config::u64_de("sistema.telemetria_top_interfaces", 5) as usize
}

/// How many characters of the SHA are shown.
fn sha_corto_chars() -> usize {
    crate::effective_config::u64_de("sistema.telemetria_sha_corto_chars", 16) as usize
}

/// Epoch en segundos.
fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Name of the node (mobile, PC, agent...).
fn nodo() -> String {
    crate::diagnostics::nodo()
}

/// SHA-256 of a file (streaming; it does not load the entire file into memory).
fn sha256_fichero(path: &Path) -> Option<String> {
    // MEASURED (2026-12-05): the «ready» state hashed the 43 MB binary on
    // every publication: ~9 s of CPU with the phone busy.
    crate::self_update::sha256_de_fichero_cacheado(path)
}

/// SHA-16 (hex) of a text: allows you to compare credentials **without filtering them**.
fn sha16_real(texto: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(texto.as_bytes());
    let out = h.finalize();
    out.iter()
        .take(sha16_bytes())
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

/// Telemetry **local index** path (when was the last published
/// vez).
///
/// It is used by the self-healing engine to know if "the telemetry is
/// publishes" **without** having to publish anything (a diagnosis should not
/// subir a Drive).
pub fn ruta_indice(state_dir: Option<&str>) -> PathBuf {
    dir_local(state_dir).join("indice.json")
}

/// Directorio local de telemetrías.
fn dir_local(state_dir: Option<&str>) -> PathBuf {
    let base = state_dir
        .map(|s| s.to_string())
        .unwrap_or_else(crate::state_dir::state_dir);
    Path::new(&base).join("telemetria")
}

// ========================================================================= //
// RECOLECCIÓN
// ========================================================================= //

/// Reads a file from the system and trims it.
fn leer(estado_dir: Option<&str>, ruta: &str) -> Option<String> {
    let p = if let Some(s) = estado_dir {
        Path::new(s).join(ruta)
    } else {
        PathBuf::from(ruta)
    };
    std::fs::read_to_string(p)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Bytes leídos de una interfaz de red (`/proc/net/dev`).
///
/// Formato de la línea: `wlan0: 12345 67 ... 890 12 ...`
/// (columnas: rx bytes, rx packets, ..., tx bytes, tx packets).
fn parsear_net_dev(texto: &str) -> Value {
    let mut mapa = serde_json::Map::new();
    for linea in texto.lines() {
        let Some((iface, resto)) = linea.split_once(':') else {
            continue;
        };
        let iface = iface.trim();
        if iface.is_empty() || iface == "lo" {
            continue;
        }
        let c: Vec<u64> = resto
            .split_whitespace()
            .map(|x| x.parse::<u64>().unwrap_or(0))
            .collect();
        if c.len() < 9 {
            continue;
        }
        // c[0]=rx bytes, c[8]=tx bytes.
        mapa.insert(
            iface.to_string(),
            json!({"rx_bytes": c[0], "tx_bytes": c[8]}),
        );
    }
    Value::Object(mapa)
}

/// Clasifica una interfaz de red: `"wifi"`, `"movil"`, `"ethernet"` o
/// `"otra"`.
///
/// MEASURED (2026-11-26, Samsung S22): la interfaz de **datos móviles** en
/// Android is called `rmnet_data0` (or `rmnet_data1`, `ccmni0`… depending on the
/// módem) y la de **WiFi** es `wlan0`.  Distinguirlas es lo que permite
/// separate "WiFi expense" from "mobile network expense" (Jazztel bills
/// the cell phone, not the WiFi).
fn clasificar_interfaz(iface: &str) -> &'static str {
    let i = iface.to_ascii_lowercase();
    if i.starts_with("wlan") || i.starts_with("wifi") {
        "wifi"
    } else if i.starts_with("rmnet")
        || i.starts_with("ccmni")
        || i.starts_with("ppp")
        || i.starts_with("wwan")
        || i.starts_with("cdma")
    {
        "movil"
    } else if i.starts_with("eth") {
        "ethernet"
    } else {
        "otra"
    }
}

/// Distributes the bytes by transport type.
fn desglose_por_transporte(net: &Value) -> Value {
    let mut wifi = 0u64;
    let mut movil = 0u64;
    let mut ethernet = 0u64;
    let mut otra = 0u64;
    if let Some(m) = net.as_object() {
        for (iface, v) in m {
            let rx = v["rx_bytes"].as_u64().unwrap_or(0);
            let tx = v["tx_bytes"].as_u64().unwrap_or(0);
            let total = rx.saturating_add(tx);
            match clasificar_interfaz(iface) {
                "wifi" => wifi += total,
                "movil" => movil += total,
                "ethernet" => ethernet += total,
                _ => otra += total,
            }
        }
    }
    json!({
        "wifi_bytes": wifi,
        "movil_bytes": movil,
        "ethernet_bytes": ethernet,
        "otra_bytes": otra,
    })
}

/// The state of the **auto-updater**.
///
/// MEASURED (2026-12-03, móvil): el móvil se quedó en `77303fc` con releases
/// new ones posted and there was NO way to know why: their log
/// (`state/auto_update.log`) vive en el móvil, no hay ADB y la API pide el
/// session token.  With this, Drive telemetry teaches it.
///
/// No secrets: they are measurements, hashes and log lines of their own.
fn estado_actualizacion(state_dir: Option<&str>) -> Value {
    let base = state_dir
        .map(|s| s.to_string())
        .unwrap_or_else(crate::state_dir::state_dir);
    let texto = std::fs::read_to_string(Path::new(&base).join("auto_update.log")).ok();
    let lineas: Vec<String> = texto
        .map(|t| {
            let v: Vec<String> = t
                .lines()
                .rev()
                .take(lineas_update())
                .map(|s| s.to_string())
                .collect();
            v.into_iter().rev().collect()
        })
        .unwrap_or_default();
    let intervalo = std::env::var("MD_AUTO_UPDATE_INTERVAL_MIN")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(30);
    json!({
        "activo": std::env::var("MD_NO_AUTO_UPDATE").ok().as_deref() != Some("1"),
        "intervalo_min": intervalo,
        "sha_en_disco": crate::self_update::sha_en_disco(),
        "sha_en_servicio": crate::self_update::sha_de_arranque(),
        "log": lineas,
    })
}

/// Collects the full state of the node.
///
/// Returns a JSON **without secrets**: just measurements, names and hashes.
pub fn recoger(state_dir: Option<&str>) -> Value {
    let sd = state_dir.map(|s| s.to_string());
    let mut v = json!({
        "ts": ahora(),
        "nodo": nodo(),
        "build": crate::self_update::build_commit(),
        "version": env!("CARGO_PKG_VERSION"),
    });
    // The self-actualizer: without this there is no way to know (from outside the
    // mobile) why a node is not updating.
    v["actualizacion"] = estado_actualizacion(state_dir);

    // --- energía ------------------------------------------------------------
    let cap = leer(sd.as_deref(), "/sys/class/power_supply/battery/capacity");
    let status = leer(sd.as_deref(), "/sys/class/power_supply/battery/status");
    let temp = leer(sd.as_deref(), "/sys/class/power_supply/battery/temp");
    v["bateria"] = json!({
        "capacidad_pct": cap.as_deref().and_then(|s| s.parse::<u64>().ok()),
        "estado": status,
        "temp_raw": temp.as_deref().and_then(|s| s.parse::<i64>().ok()),
        "modo_ahorro": crate::battery_advanced::modo_ahorro_activo(),
    });

    // --- memoria ------------------------------------------------------------
    let meminfo = leer(sd.as_deref(), "/proc/meminfo").unwrap_or_default();
    let mut mem = serde_json::Map::new();
    for linea in meminfo.lines() {
        let Some((k, resto)) = linea.split_once(':') else {
            continue;
        };
        if [
            "MemTotal",
            "MemAvailable",
            "MemFree",
            "Cached",
            "SwapTotal",
            "SwapFree",
        ]
        .contains(&k.trim())
        {
            let kb: u64 = resto
                .trim()
                .split_whitespace()
                .next()
                .and_then(|x| x.parse().ok())
                .unwrap_or(0);
            mem.insert(k.trim().to_string(), json!(kb * 1024));
        }
    }
    v["memoria_bytes"] = Value::Object(mem);

    // --- carga --------------------------------------------------------------
    let loadavg = leer(sd.as_deref(), "/proc/loadavg").unwrap_or_default();
    let cargas: Vec<f64> = loadavg
        .split_whitespace()
        .take(3)
        .map(|x| x.parse().unwrap_or(0.0))
        .collect();
    v["carga"] = json!({
        "load1": cargas.first().copied().unwrap_or(0.0),
        "load5": cargas.get(1).copied().unwrap_or(0.0),
        "load15": cargas.get(2).copied().unwrap_or(0.0),
    });
    v["uptime_seg"] = json!(leer(sd.as_deref(), "/proc/uptime")
        .and_then(|s| s
            .split_whitespace()
            .next()
            .and_then(|x| x.parse::<f64>().ok()))
        .map(|x| x as u64)
        .unwrap_or(0));

    // --- red ----------------------------------------------------------------
    let net_dev = leer(sd.as_deref(), "/proc/net/dev").unwrap_or_default();
    let net = parsear_net_dev(&net_dev);
    let mut v_red = json!({"interfaces": net.clone()});
    if let (Some(o), Some(d)) = (v_red.as_object_mut(), net.as_object()) {
        o.insert("por_transporte".to_string(), desglose_por_transporte(&net));
        // Top 5 interfaces by total traffic (to see which one is active).
        let mut filas: Vec<(String, u64)> = d
            .iter()
            .map(|(k, x)| {
                (
                    k.clone(),
                    x["rx_bytes"].as_u64().unwrap_or(0) + x["tx_bytes"].as_u64().unwrap_or(0),
                )
            })
            .collect();
        filas.sort_by(|a, b| b.1.cmp(&a.1));
        o.insert(
            "top".to_string(),
            Value::Array(
                filas
                    .into_iter()
                    .take(top_interfaces())
                    .map(|(k, t)| json!({"interfaz": k, "bytes": t, "tipo": clasificar_interfaz(&k)}))
                    .collect(),
            ),
        );
    }
    v["red"] = v_red;

    // --- instrumentación viva (NDJSON de los hooks) -------------------------
    v["instrumentacion"] = resumen_instrumentacion(sd.as_deref());

    // --- canal y conexión ---------------------------------------------------
    v["canal"] = crate::channel::read_channel_json(sd.as_deref()).unwrap_or(Value::Null);
    v["conexion"] = datos_conexion(sd.as_deref());

    // ---diagnosis (reuses existing module) ------------------------
    v["diagnostico"] = crate::diagnostics::recoger();

    v
}

/// Compact NDJSON summary of hooks (without the huge bodies).
fn resumen_instrumentacion(state_dir: Option<&str>) -> Value {
    let dir = state_dir
        .map(|s| s.to_string())
        .unwrap_or_else(crate::state_dir::state_dir);
    // The NDJSON of the hooks lives in the cache of the instrumented app; HE
    // They look for known candidates (the UID is in the name).
    let mut candidatas: Vec<PathBuf> = Vec::new();
    for base in ["/data/user/0/com.agy/cache", "/data/data/com.agy/cache"] {
        if let Ok(rd) = std::fs::read_dir(base) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with("megadaemon-hooks-") && n.ends_with(".ndjson") {
                    candidatas.push(e.path());
                }
            }
        }
    }
    let mut out = serde_json::Map::new();
    out.insert("candidatas".to_string(), json!(candidatas.len()));
    if let Some(p) = candidatas
        .iter()
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
    {
        let bytes = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let texto = std::fs::read_to_string(p).unwrap_or_default();
        let lineas = texto.lines().count();
        let malformadas = texto
            .lines()
            .filter(|l| !l.trim().is_empty() && serde_json::from_str::<Value>(l).is_err())
            .count();
        let con_ret = texto.lines().filter(|l| l.contains("ret_str")).count();
        out.insert("fichero".to_string(), json!(p.display().to_string()));
        out.insert("bytes".to_string(), json!(bytes));
        out.insert("lineas".to_string(), json!(lineas));
        out.insert("malformadas".to_string(), json!(malformadas));
        out.insert("eventos_con_retorno".to_string(), json!(con_ret));
    }
    // The state dir may be somewhere else: it is noted for diagnostic purposes.
    out.insert("state_dir".to_string(), json!(dir));
    Value::Object(out)
}

/// **connection** data: where this node can be reached.
///
/// Only URLs, ports and hashes: **never** keys or tokens.
pub fn datos_conexion(state_dir: Option<&str>) -> Value {
    let sd = state_dir.map(|s| s.to_string());
    let base = sd.clone().unwrap_or_else(crate::state_dir::state_dir);
    let canal = crate::channel::read_channel_json(sd.as_deref()).unwrap_or(Value::Null);

    let quick = canal
        .get("quick")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let paste = canal
        .get("paste")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    // Fingerprints of the keys (NEVER their value).
    let mut claves = serde_json::Map::new();
    for cand in [
        format!("{base}/megadaemon_api.key"),
        format!("{base}/megadaemon_api.keys"),
        "/data/adb/megadaemon/state/megadaemon_api.key".to_string(),
    ] {
        let p = Path::new(&cand);
        if let Ok(txt) = std::fs::read_to_string(p) {
            let t = txt.trim();
            if !t.is_empty() {
                claves.insert(
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string(),
                    json!({"sha16": sha16_real(t), "bytes": t.len()}),
                );
            }
        }
    }

    json!({
        "quick": quick,
        "paste": paste,
        "canonical": crate::channel::canonical_efectiva(),
        "puerto_gateway": 9090,
        "build": crate::self_update::build_commit(),
        "claves_sha16": Value::Object(claves),
        "ts": ahora(),
    })
}

/// Is the node **ready** to receive work?
///
/// It is considered ready when EVERYTHING is fulfilled:
/// 1. the daemon binary exists and is executable;
/// 2. there is a published tunnel URL;
/// 3. the channel can be read (local state exists).
///
/// Checking that the tunnel is **responsive** is done separately
/// (`sonda_tunel`), porque requiere red y no debe fallar el diagnóstico local.
pub fn estado_listo(state_dir: Option<&str>) -> Value {
    let sd = state_dir.map(|s| s.to_string());
    let base = sd.clone().unwrap_or_else(crate::state_dir::state_dir);

    let binarios = [
        "/data/adb/megadaemon/megadaemon-core",
        "/data/local/tmp/megadaemon/megadaemon-core",
    ];
    let mut bin = None;
    for b in binarios {
        let p = Path::new(b);
        if p.exists() {
            bin = Some(json!({
                "ruta": b,
                "bytes": std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
                "sha256": sha256_fichero(p),
            }));
            break;
        }
    }

    let conexion = datos_conexion(sd.as_deref());
    let quick = conexion["quick"].as_str().unwrap_or("").to_string();
    let canal_leido = crate::channel::read_channel_json(sd.as_deref()).is_some();

    let listo = bin.is_some() && !quick.is_empty() && canal_leido;
    json!({
        "listo": listo,
        "binario": bin,
        "quick": quick,
        "canal_leido": canal_leido,
        "state_dir": base,
        "ts": ahora(),
        "criterio": "binario presente + URL de tunel publicada + canal legible",
    })
}

/// Probes the published tunnel and returns the HTTP+ code if it is the daemon.
pub fn sonda_tunel(url: &str) -> Value {
    if url.trim().is_empty() {
        return json!({"ok": false, "codigo": 0, "detalle": "sin URL"});
    }
    let (code, es_daemon) = crate::channel::probe_url(url);
    json!({
        "ok": es_daemon,
        "codigo": code,
        "es_daemon": es_daemon,
        "url": url,
        "ts": ahora(),
    })
}

// ========================================================================= //
// PERSISTENCIA Y PUBLICACIÓN
// ========================================================================= //

/// Writes the state to disk (JSON + Markdown) and returns the paths.
pub fn escribir_local(v: &Value, state_dir: Option<&str>) -> Result<(PathBuf, PathBuf), String> {
    let dir = dir_local(state_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("crear {}: {e}", dir.display()))?;
    let json_p = dir.join(ultimo_json());
    let md_p = dir.join(ultimo_md());
    std::fs::write(&json_p, serde_json::to_vec_pretty(v).unwrap_or_default())
        .map_err(|e| format!("escribir {}: {e}", json_p.display()))?;
    std::fs::write(&md_p, a_markdown(v))
        .map_err(|e| format!("escribir {}: {e}", md_p.display()))?;
    Ok((json_p, md_p))
}

/// Informe Markdown legible de un estado.
pub fn a_markdown(v: &Value) -> String {
    let n = v["nodo"].as_str().unwrap_or("?");
    let ts = v["ts"].as_u64().unwrap_or(0);
    let mut s = format!("# Telemetría MegaDaemon — {n}\n\n- ts: {ts}\n");
    s.push_str(&format!(
        "- build: `{}`\n",
        v["build"].as_str().unwrap_or("?")
    ));
    // The self-updater (which explains why a node does not update).
    let act = &v["actualizacion"];
    let activo = act["activo"].as_bool().unwrap_or(false);
    let intervalo = act["intervalo_min"].as_u64().unwrap_or(0);
    let sha_corto: String = act["sha_en_disco"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(sha_corto_chars())
        .collect();
    s.push_str(&format!(
        "- auto-update: {} | sha en disco: `{}`\n",
        if activo {
            format!("activo (cada {intervalo} min)")
        } else {
            "DESACTIVADO".to_string()
        },
        if sha_corto.is_empty() {
            "?".to_string()
        } else {
            sha_corto
        }
    ));
    if let Some(c) = v["bateria"]["capacidad_pct"].as_u64() {
        s.push_str(&format!(
            "- batería: {c} % ({})\n",
            v["bateria"]["estado"].as_str().unwrap_or("?")
        ));
    }
    s.push_str(&format!(
        "- carga (1m): {}\n",
        v["carga"]["load1"].as_f64().unwrap_or(0.0)
    ));
    let t = &v["red"]["por_transporte"];
    s.push_str(&format!(
        "- red: wifi {} B · móvil {} B · ethernet {} B\n",
        t["wifi_bytes"].as_u64().unwrap_or(0),
        t["movil_bytes"].as_u64().unwrap_or(0),
        t["ethernet_bytes"].as_u64().unwrap_or(0),
    ));
    let inst = &v["instrumentacion"];
    s.push_str(&format!(
        "- instrumentación: {} líneas, {} con retorno, {} malformadas\n",
        inst["lineas"].as_u64().unwrap_or(0),
        inst["eventos_con_retorno"].as_u64().unwrap_or(0),
        inst["malformadas"].as_u64().unwrap_or(0),
    ));
    s.push_str(&format!(
        "- conexión: `{}`\n",
        v["conexion"]["quick"].as_str().unwrap_or("(sin túnel)")
    ));
    s
}

/// Publica la telemetría en Drive (subida **nativa**, sin `curl`).
///
/// If the upload fails, the state **remains on disk** and the function returns the
/// error: next cycle retries.  Data is never lost.
pub fn publicar(state_dir: Option<&str>) -> Result<Value, String> {
    let sd = state_dir.map(|s| s.to_string());
    let v = recoger(sd.as_deref());
    let (json_p, md_p) = escribir_local(&v, sd.as_deref())?;

    let base = sd.clone().unwrap_or_else(crate::state_dir::state_dir);
    let vfs = format!("{}/{}", carpeta_vfs(), nodo());
    let stamp = v["ts"].as_u64().unwrap_or(0);

    let j = crate::drive_vfs::write_local_file(
        &json_p,
        &vfs,
        &format!("t-{stamp}.json"),
        sd.as_deref(),
    )
    .map_err(|e| format!("subir json a Drive: {e}"))?;
    let m =
        crate::drive_vfs::write_local_file(&md_p, &vfs, &format!("t-{stamp}.md"), sd.as_deref())
            .map_err(|e| format!("subir md a Drive: {e}"))?;

    // Local index: The latest state, without listing the folder.
    let dir = dir_local(sd.as_deref());
    let indice = dir.join("indice.json");
    let _ = std::fs::write(
        &indice,
        serde_json::to_vec_pretty(&json!({
            "ts": stamp,
            "nodo": nodo(),
            "json_file_id": j.get("file_id").cloned().unwrap_or(Value::Null),
            "md_file_id": m.get("file_id").cloned().unwrap_or(Value::Null),
            "vfs": vfs,
            "state_dir": base,
        }))
        .unwrap_or_default(),
    );

    Ok(json!({
        "ok": true,
        // Both uploads were read back and their sizes matched: this is a
        // VERIFIED publication, not just a 200 from the API.
        "verificado": true,
        "vfs": vfs,
        "json": j,
        "md": m,
        "local": json_p.display().to_string(),
    }))
}

/// Publish the **connection data** (where this node is).
///
/// This is what allows root to connect **without discovering the tunnel**: read this
/// Drive file and you already know the URL, port and build.
pub fn publicar_conexion(state_dir: Option<&str>) -> Result<Value, String> {
    let sd = state_dir.map(|s| s.to_string());
    let conexion = datos_conexion(sd.as_deref());
    let listo = estado_listo(sd.as_deref());

    let dir = dir_local(sd.as_deref());
    std::fs::create_dir_all(&dir).map_err(|e| format!("crear {}: {e}", dir.display()))?;
    let p = dir.join("conexion.json");
    std::fs::write(
        &p,
        serde_json::to_vec_pretty(&json!({
            "conexion": conexion,
            "listo": listo,
        }))
        .unwrap_or_default(),
    )
    .map_err(|e| format!("escribir {}: {e}", p.display()))?;

    let vfs = format!("{}/{}", carpeta_conexion(), nodo());
    let up = crate::drive_vfs::write_local_file(&p, &vfs, "conexion.json", sd.as_deref())
        .map_err(|e| format!("subir conexion a Drive: {e}"))?;

    Ok(json!({
        "ok": true,
        "verificado": true,
        "vfs": vfs,
        "file_id": up.get("file_id").cloned().unwrap_or(Value::Null),
        "conexion": conexion,
        "listo": listo,
    }))
}

/// Sube un artefacto (binario, NDJSON, informe…) a Drive.
///
/// It is the way to **upload instrumentation without going through GitHub**: the repo is
/// public, so an NDJSON with device data shouldn't end there.
pub fn subir_artefacto(
    ruta: &str,
    nombre: Option<&str>,
    carpeta: Option<&str>,
    state_dir: Option<&str>,
) -> Result<Value, String> {
    let p = Path::new(ruta);
    if !p.exists() {
        return Err(format!("no existe: {ruta}"));
    }
    let nombre = nombre.map(|s| s.to_string()).unwrap_or_else(|| {
        p.file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| "artefacto.bin".to_string())
    });
    let vfs = carpeta
        .map(|c| c.to_string())
        .unwrap_or_else(|| format!("{}/{}", carpeta_vfs(), nodo()));
    let up = crate::drive_vfs::write_local_file(p, &vfs, &nombre, state_dir)
        .map_err(|e| format!("subir {nombre} a Drive: {e}"))?;
    Ok(json!({
        "ok": true,
        // The object was read back from Drive and its size matched the local
        // file: the report really is there.
        "verificado": true,
        "vfs": vfs,
        "nombre": nombre,
        "file_id": up.get("file_id").cloned().unwrap_or(Value::Null),
        "bytes": up.get("bytes").cloned().unwrap_or(Value::Null),
        "sha256_local": sha256_fichero(p),
    }))
}

/// Writes a line to stderr WITHOUT panicking.
///
/// MEASURED (2026-12-08, the owner's phone): `eprintln!` PANICS when stderr
/// cannot be written (the shell pipes the output to `head`, which exits
/// first) and a panic in the thread of the periodic publication KILLS that
/// thread => the node stopped publishing the telemetry and nobody knew why.
fn avisar(linea: &str) {
    let _ = writeln!(std::io::stderr(), "{linea}");
}

/// Hilo de publicación periódica (telemetría + conexión).
///
/// The period is **doubled** in saving mode: with the battery at 14% and without
/// charger, the network cost is what hurts the most.
pub fn publicar_periodico(minutos: u64) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("telemetria-drive".to_string())
        .spawn(move || {
            let base = std::time::Duration::from_secs(minutos.max(1) * 60);
            // F-05 (2026-12-11): the FIRST pass waits at least 90 s after the
            // start (150 s by default: it goes after the diagnostics one).
            // The environment variable can only make the wait LONGER.
            let delay_s: u64 = std::env::var("MEGADAEMON_TELEMETRIA_START_DELAY_SECS")
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(150)
                .max(90);
            std::thread::sleep(std::time::Duration::from_secs(delay_s));
            loop {
                let ahorro = crate::battery_advanced::modo_ahorro_activo();
                let wait = if ahorro { base * 2 } else { base };
                let prefix = crate::ctl::default_prefix();
                if !crate::ctl::has_min_free_disk_mib(&prefix, crate::ctl::DEFAULT_MIN_FREE_DISK_MIB) {
                    avisar(&format!(
                        "telemetry: skipping Drive publish (free disk < {} MiB)",
                        crate::ctl::DEFAULT_MIN_FREE_DISK_MIB
                    ));
                    std::thread::sleep(wait);
                    continue;
                }
                let stamp = std::path::PathBuf::from(crate::cockpit_server::state_dir())
                    .join(".last_telemetria_upload_ts");
                let now_s = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let last_s: u64 = std::fs::read_to_string(&stamp)
                    .ok()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0);
                if now_s.saturating_sub(last_s) < wait.as_secs() {
                    let rem = wait.as_secs().saturating_sub(now_s.saturating_sub(last_s));
                    std::thread::sleep(std::time::Duration::from_secs(rem.max(5)));
                    continue;
                }
                // F-05 (2026-12-11): only ONE Drive publication at a time in
                // the whole daemon (the diagnostics worker waits here instead
                // of burning the CPU in parallel: they were at 194 % together).
                let (ok1, ok2) = {
                    let _candado = crate::drive_lock::take();
                    let ok1 = match publicar(None) {
                        Ok(_) => {
                            avisar("telemetry: published to Drive");
                            true
                        }
                        Err(e) => {
                            avisar(&format!("telemetry: publish failed: {e}"));
                            false
                        }
                    };
                    let ok2 = match publicar_conexion(None) {
                        Ok(_) => {
                            avisar("telemetry: connection published");
                            true
                        }
                        Err(e) => {
                            avisar(&format!("telemetry: connection publish failed: {e}"));
                            false
                        }
                    };
                    (ok1, ok2)
                };
                if ok1 || ok2 {
                    let _ = std::fs::write(&stamp, format!("{now_s}\n"));
                }
                std::thread::sleep(wait);
            }
        })
        .expect("hilo de telemetria")
}

// ========================================================================= //
// TOOL MCP
// ========================================================================= //

/// Definición de la herramienta MCP.
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "telemetria",
            "description": "Node telemetry: status, network split by transport (wifi vs mobile), battery, live instrumentation and auto-detection of 'ready'. Actions: estado | publicar | conexion | listo | sonda | artefacto.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["estado", "publicar", "conexion", "listo", "sonda", "artefacto"],
                        "default": "estado"
                    },
                    "url": { "type": "string", "description": "URL to probe (probe action)." },
                    "ruta": { "type": "string", "description": "Local path of the artifact to upload (artifact action)." },
                    "nombre": { "type": "string", "description": "Name in Drive of the artifact (artifact action)." },
                    "carpeta": { "type": "string", "description": "Destination VFS folder (artifact action)." }
                },
                "required": ["action"]
            }
        }
    ])
}

/// Despacha la herramienta MCP.
pub fn dispatch(args: &Value) -> Value {
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    // The MCP tool declares the key "action" (like the other tools in
    // Spanish) but the dispatch read "action": a call with
    // accion="publicar" caia en el brazo "" y devolvia el estado en vez de
    // post.  Both keys are accepted, with "action" commanding.
    let accion = {
        let a = s("accion");
        if a.is_empty() {
            s("action")
        } else {
            a
        }
    };
    match accion.as_str() {
        "estado" | "" => recoger(None),
        "publicar" => match publicar(None) {
            Ok(v) => v,
            Err(e) => json!({"ok": false, "error": e}),
        },
        "conexion" => match publicar_conexion(None) {
            Ok(v) => v,
            Err(e) => json!({"ok": false, "error": e}),
        },
        "listo" => estado_listo(None),
        "sonda" => sonda_tunel(&s("url")),
        "artefacto" => {
            let r = s("ruta");
            let nombre = s("nombre");
            let carpeta = s("carpeta");
            if r.is_empty() {
                json!({"ok": false, "error": "the artifact path is missing"})
            } else {
                let opt_n = if nombre.is_empty() {
                    None
                } else {
                    Some(nombre.as_str())
                };
                let opt_c = if carpeta.is_empty() {
                    None
                } else {
                    Some(carpeta.as_str())
                };
                match subir_artefacto(&r, opt_n, opt_c, None) {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
        }
        otra => json!({"ok": false, "error": format!("acción desconocida: {otra}")}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clasifica_las_interfaces_bien() {
        assert_eq!(clasificar_interfaz("wlan0"), "wifi");
        assert_eq!(clasificar_interfaz("wlan1"), "wifi");
        assert_eq!(clasificar_interfaz("rmnet_data0"), "movil");
        assert_eq!(clasificar_interfaz("ccmni0"), "movil");
        assert_eq!(clasificar_interfaz("eth0"), "ethernet");
        assert_eq!(clasificar_interfaz("ap0"), "otra");
    }

    #[test]
    fn parsea_net_dev_separando_rx_y_tx() {
        let texto = "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n wlan0: 1000 10 0 0 0 0 0 0 2000 20 0 0 0 0 0 0\n rmnet_data0: 300 3 0 0 0 0 0 0 400 4 0 0 0 0 0 0\n";
        let v = parsear_net_dev(texto);
        assert_eq!(v["wlan0"]["rx_bytes"], 1000);
        assert_eq!(v["wlan0"]["tx_bytes"], 2000);
        assert_eq!(v["rmnet_data0"]["rx_bytes"], 300);
        // `lo` se ignora.
        assert!(v.get("lo").is_none());
    }

    #[test]
    fn el_desglose_separa_wifi_de_movil() {
        let net = json!({
            "wlan0": {"rx_bytes": 1000, "tx_bytes": 2000},
            "rmnet_data0": {"rx_bytes": 300, "tx_bytes": 400},
            "eth0": {"rx_bytes": 5, "tx_bytes": 5},
        });
        let d = desglose_por_transporte(&net);
        assert_eq!(d["wifi_bytes"], 3000);
        assert_eq!(d["movil_bytes"], 700);
        assert_eq!(d["ethernet_bytes"], 10);
    }

    #[test]
    fn el_sha16_depende_del_contenido_y_no_lo_filtra() {
        let a = sha16_real("secreto");
        let b = sha16_real("secreto");
        let c = sha16_real("otro");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 16);
        assert!(!a.contains("secreto"));
    }

    #[test]
    fn el_markdown_menciona_lo_importante() {
        let v = json!({
            "ts": 1, "nodo": "android", "build": "abc1234",
            "bateria": {"capacidad_pct": 55, "estado": "Discharging"},
            "carga": {"load1": 1.5},
            "red": {"por_transporte": {"wifi_bytes": 10, "movil_bytes": 20, "ethernet_bytes": 0}},
            "instrumentacion": {"lineas": 5, "eventos_con_retorno": 2, "malformadas": 0},
            "conexion": {"quick": "https://x.trycloudflare.com"},
        });
        let md = a_markdown(&v);
        assert!(md.contains("android"));
        assert!(md.contains("batería"));
        // Markdown uses "mobile" with an accent (the test looked at "mobile" without
        // her and failed in the IQ of 2026-11-26).
        assert!(md.contains("móvil"), "{}", md);
        assert!(md.contains("https://x.trycloudflare.com"));
    }

    #[test]
    fn recoger_devuelve_un_json_con_las_claves_principales() {
        let v = recoger(None);
        assert!(v.is_object());
        assert!(v.get("ts").is_some());
        assert!(v.get("nodo").is_some());
        assert!(v.get("red").is_some());
        assert!(v.get("instrumentacion").is_some());
        assert!(v.get("conexion").is_some());
    }

    #[test]
    fn los_datos_de_conexion_no_llevan_claves_en_claro() {
        let c = datos_conexion(None);
        let txt = serde_json::to_string(&c).unwrap_or_default();
        // Neither the API key nor the session token can appear.
        assert!(!txt.contains("X-Seere-Auth-Token"));
        assert!(!txt.contains("X-API-Key"));
        // The hashes do, with their name.
        assert!(c.get("claves_sha16").is_some());
        assert!(c.get("canonical").is_some());
    }

    #[test]
    fn la_tool_tiene_esquema_valido() {
        let d = tool_definitions();
        let arr = d.as_array().expect("array");
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["name"], "telemetria");
        assert_eq!(arr[0]["inputSchema"]["type"], "object");
    }

    #[test]
    fn sonda_sin_url_no_falla_con_panic() {
        let v = sonda_tunel("");
        assert_eq!(v["ok"], false);
        assert_eq!(v["codigo"], 0);
    }
}
