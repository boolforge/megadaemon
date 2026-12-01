//! MegaDaemon — **Antigravity instrumentation, automatic and total**.
//!
//! THE PROBLEM (measured on 2026-11-23, complaint from the user)
//! -------------------------------------------------------------
//! "When I start Antigravity I notice nothing": the pieces EXIST but nobody
//! applies them automatically:
//!
//! | piece | module | what it does |
//! |---|---|---|
//! | local endpoint in the `.so` | `antigravity_endpoint` | patches the provider URL so the traffic goes through MegaDaemon |
//! | **fake** `.so` (the daemon owns the original) | `antigravity_fake_so` | the original stays in the daemon's dir, out of the app's reach |
//! | MegaDaemon as a model | `antigravity_model` | registers it over RPC (`JetboxWriteState`) and makes it the default |
//! | MITM of the conversation DB | `sqlite_mitm` | bind-mount: the app writes into the copy, the original stays intact |
//! | MCP bridge | here | puts the session token into Antigravity's config (in **Rust**: the supervisor used to do it with Python) |
//!
//! WHAT THIS MODULE DOES
//! ---------------------
//! A single place that decides **what gets applied**, applies it **in Rust**
//! (no extra processes: the supervisor used to launch a Python on every
//! token change ⇒ one more process on a phone that is already tight), and
//! **reports** it precisely (what was applied, what has just been applied,
//! what failed and why).
//!
//! IT IS IDEMPOTENT AND CHEAP
//! --------------------------
//! Each step checks FIRST whether it is already applied (hash/flag/file) ⇒
//! if there is nothing to do, nothing is touched.  This matters: the phone
//! runs with ~4 GB of RAM and the Antigravity app may be in the foreground.
//!
//! THE POLICY LIVES IN THE CONFIG
//! ------------------------------
//! `instrumentacion_agy` in `<state>/config.json` decides which parts
//! are applied (see [`crate::config_efectiva`]).  That way the user decides,
//! from the Web UI, what DEGREE of instrumentation they want.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Local port where the MegaDaemon gateway lives.
pub const PUERTO_GATEWAY: u16 = 9090;

/// Instrumentation configuration (read from `config.json`).
fn cfg() -> Value {
    crate::config_efectiva::valor("instrumentacion_agy").unwrap_or_else(|| json!({}))
}

/// Is a section enabled? (by default, yes: the goal is that it starts on its own).
fn on(clave: &str, defecto: bool) -> bool {
    crate::config_efectiva::bool_de(&format!("instrumentacion_agy.{clave}"), defecto)
}

/// Is the `.so` mode active?  `falso` (the daemon owns the original),
/// `in situ` (patched in place) or `ninguno`.
fn modo_so() -> String {
    crate::config_efectiva::string_de("instrumentacion_agy.modo_so", "falso")
}

/// Restarts the Antigravity app so it loads the freshly patched binary.
///
/// MEASURED (2026-11-23): the language server is loaded INTO MEMORY when the
/// app starts ⇒ even if the daemon re-patches the `.so`, the running LS
/// still has the old URL (and its requests to the gateway still get 403).
/// Without this restart, the instrumentation "is applied" but is never used.
///
/// It is done with a **cooldown** (5 min) so that a patch failure does not
/// become a restart loop (the loop of 1644 restarts the phone suffered in
/// July), and only if the app is running.
pub fn reiniciar_app_para_el_binario_nuevo() -> Option<Value> {
    if !on("reiniciar_app", true) {
        return None;
    }
    if !proceso_vivo("com.agy") {
        return None;
    }
    let marca =
        std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("agy/restart_app.ts");
    let ahora = crate::webui::now_epoch();
    if let Ok(txt) = std::fs::read_to_string(&marca) {
        if let Ok(prev) = txt.trim().parse::<i64>() {
            if ahora - prev < 300 {
                return None;
            }
        }
    }
    let cmd =
        "am force-stop com.agy; sleep 2; am start -n com.agy/.ui.launcher.LauncherDarkActivity";
    let r = crate::android::root_exec(cmd, 20_000, 2048);
    let _ = std::fs::create_dir_all(marca.parent().unwrap());
    let _ = std::fs::write(&marca, format!("{ahora}\n"));
    Some(json!({
        "reiniciado": r.combined().contains("Starting: Intent"),
        "detalle": r.combined().trim().chars().take(200).collect::<String>(),
        "ts": ahora,
    }))
}

/// Relaunches the **language server** so it loads the freshly patched `.so`.
///
/// MEASURED (2026-11-24, phone): the Antigravity app **re-extracts its
/// runtime on every start** (`files/runtime/`), so restarting the app eats
/// the `.so` patch (measured: the sha went back to the original).  But the
/// LS **relaunches itself when it dies**: measured — killing `libloader.so`,
/// the app launches it again in ~1 s and the new LS loads the ALREADY
/// PATCHED `.so` (its requests went from 403 to 200 against the gateway).
///
/// That is why, after re-patching, the LS is killed (NOT the app): the UI
/// stays up and the MegaDaemon model takes effect without touching the user.
///
/// With a **cooldown** of 2 min so that a loop does not kill the LS every 60 s.
pub fn relanzar_ls_para_el_binario_nuevo() -> Option<Value> {
    if !on("relanzar_ls", true) {
        return None;
    }
    if !proceso_vivo("com.agy") {
        return None;
    }
    let pid = pid_del_language_server()?;
    let marca =
        std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("agy/relanzar_ls.ts");
    let ahora = crate::webui::now_epoch();
    if let Ok(txt) = std::fs::read_to_string(&marca) {
        if let Ok(prev) = txt.trim().parse::<i64>() {
            if ahora - prev < 120 {
                return None;
            }
        }
    }
    let _ = std::fs::create_dir_all(marca.parent().unwrap());
    let _ = std::fs::write(&marca, format!("{ahora}\n"));
    let r = crate::android::root_exec(&format!("kill -9 {pid}"), 5_000, 1_024);
    Some(json!({
        "pid": pid,
        "ok": !r.combined().to_lowercase().contains("no such process"),
        "detalle": r.combined().trim().chars().take(160).collect::<String>(),
        "ts": ahora,
    }))
}

/// **Load bias** of the `.so` in the live LS process.
///
/// The module loads with `p_vaddr 0` ⇒ the runtime address = bias + the ELF
/// VA (the bias comes from `/proc/<pid>/maps`).
pub fn bias_del_ls() -> u64 {
    let Some(pid) = pid_del_language_server() else {
        return 0;
    };
    let ruta = crate::antigravity_endpoint::ruta_ls()
        .to_string_lossy()
        .to_string();
    crate::antigravity_intercept::bias_del_proceso(pid as i32, &ruta).unwrap_or(0)
}

/// PID of the language server process (the one that has the `.so` in memory).
///
/// MEASURED (2026-11-24): the cmdline is
/// `runtime/bin/libloader.so --library-path runtime/lib --preload
///  runtime/lib/liblse_compat.so runtime/bin/liblanguage_server.so
///  --standalone --override_ide_name antigravity --subclient_type hub -`
pub fn pid_del_language_server() -> Option<u32> {
    let dir = std::fs::read_dir("/proc").ok()?;
    for e in dir.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        let Ok(pid) = nombre.parse::<u32>() else {
            continue;
        };
        let Ok(cmd) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
            continue;
        };
        let s = String::from_utf8_lossy(&cmd).replace('\0', " ");
        if s.contains("liblanguage_server.so") {
            return Some(pid);
        }
    }
    None
}

/// Epoch (seconds) at which the process `pid` started.
///
/// It reads `starttime` from `/proc/<pid>/stat` (field 22) and converts it
/// to epoch with `btime` from `/proc/stat` and the clock frequency (100 Hz
/// on Android).  It serves to know whether a process is OLDER than a file:
/// if the LS binary was patched after the LS started, the LS has the OLD
/// version in memory.
///
/// MEASURED (2026-11-25, phone): this was the bug that blocked the
/// Antigravity login.  The `.so` was patched on disk, but the LS had been
/// running for hours with the old binary ⇒ its requests did NOT go through
/// the shim ⇒ the NDJSON did not have a single line since 12:53 and the
/// login did not advance.  After `kill -9` of the LS, the shim started
/// recording `GET /v1internal/` → 200 (measured).
pub fn arranque_de_proceso(pid: &str) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The process name is in parentheses and may contain spaces and
    // parentheses: it is split on the LAST ") ".
    let resto = stat.rsplit_once(") ")?.1;
    let campos: Vec<&str> = resto.split_whitespace().collect();
    // campos[0] is `state` (field 3 of stat) ⇒ starttime (field 22) is at
    // index 22 - 3 = 19.
    let starttime: u64 = campos.get(19)?.parse().ok()?;
    const HZ: u64 = 100; // SC_CLK_TCK on Android
    let btime = std::fs::read_to_string("/proc/stat")
        .ok()?
        .lines()
        .find(|l| l.starts_with("btime "))?
        .split_whitespace()
        .nth(1)?
        .parse::<u64>()
        .ok()?;
    Some(btime + starttime / HZ)
}

/// Relaunches the language server if it has the OLD binary in memory.
///
/// MEASURED (2026-11-25, phone): the daemon only relaunched the LS when the
/// `.so` was patched AT THAT MOMENT.  Since the patch was already applied
/// (and the app re-extracts its runtime on every start), the LS kept the
/// old URL in memory forever ⇒ the shim did not see a single request
/// ⇒ **the Antigravity login never advanced**.
///
/// Here the criterion is deterministic and does not depend on "having just
/// patched": if the LS process started BEFORE the mtime of the patched
/// `.so`, the LS has the old binary ⇒ it is relaunched (the app launches
/// it again).
pub fn relanzar_ls_si_tiene_el_binario_viejo() -> Option<Value> {
    if !on("relanzar_ls", true) {
        return None;
    }
    if !proceso_vivo("com.agy") {
        return None;
    }
    let pid = pid_del_language_server()?;
    let so = crate::antigravity_endpoint::ruta_ls();
    let mtime = std::fs::metadata(&so)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let arranque = arranque_de_proceso(&pid.to_string())?;
    // The LS already has the current binary: nothing is touched.
    if mtime <= arranque {
        return None;
    }
    // Anti-loop: at most once every 2 minutes.
    let marca =
        std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("agy/relanzar_ls.ts");
    let ahora = crate::webui::now_epoch();
    if let Ok(txt) = std::fs::read_to_string(&marca) {
        if let Ok(prev) = txt.trim().parse::<i64>() {
            if ahora - prev < 120 {
                return None;
            }
        }
    }
    let _ = std::fs::create_dir_all(marca.parent().unwrap());
    let _ = std::fs::write(&marca, format!("{ahora}\n"));
    let r = crate::android::root_exec(&format!("kill -9 {pid}"), 5_000, 1_024);
    Some(json!({
        "pid": pid,
        "mtime_so": mtime,
        "arranque_ls": arranque,
        "ok": !r.combined().to_lowercase().contains("no such process"),
        "detalle": r.combined().trim().chars().take(160).collect::<String>(),
        "ts": ahora,
    }))
}

/// Path of the instrumentation state file.
pub fn ruta_estado() -> PathBuf {
    PathBuf::from(format!(
        "{}/instrumentacion_agy.json",
        crate::cockpit_server::state_dir()
    ))
}

fn leer_estado() -> Value {
    std::fs::read_to_string(ruta_estado())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}))
}

fn guardar_estado(v: &Value) {
    let ruta = ruta_estado();
    if let Some(p) = ruta.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let _ = crate::util_fs::write_atomic(&ruta, v.to_string().as_bytes(), 0o600);
}

/// **Real state** of each instrumentation piece.
///
/// It is computed by asking the modules (not a cache): what you see is
/// what is there, not what the daemon believes it left behind.
pub fn estado() -> Value {
    let endpoint = crate::antigravity_endpoint::estado();
    let falso = crate::antigravity_fake_so::estado();
    let modelo = crate::antigravity_model::integracion_estado();
    let mitm =
        crate::sqlite_mitm::estado_mitm().unwrap_or_else(|e| json!({"ok": false, "error": e}));

    // Is the Antigravity app running?  (if not, there is no point
    // instrumenting it yet, but it is not an error either).
    let agy_vivo = proceso_vivo("com.agy");

    let modelo_registrado = modelo
        .get("modelo_registrado")
        .and_then(|v| v.get("ok"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let puente_caido = modelo
        .get("bridge_error")
        .and_then(|v| v.get("error"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    json!({
        "ok": true,
        "agy_vivo": agy_vivo,
        "modo_so": modo_so(),
        "endpoint_local": {
            // MEASURED (2026-11-23): "aplicado" was read from the endpoint
            // state, but `antigravity_endpoint::estado()` does NOT return
            // that field (it returns "endpoint.parcheado") ⇒ the UI painted
            // "not applied" even though the binary was patched (measured:
            // parcheado=true and sha256_coincide_manifesto=true).
            // Now both are read: the explicit field and the nested one.
            "aplicado": endpoint
                .get("aplicado")
                .and_then(|v| v.as_bool())
                .or_else(|| {
                    endpoint
                        .get("endpoint")
                        .and_then(|e| e.get("parcheado"))
                        .and_then(|v| v.as_bool())
                })
                .unwrap_or(false),
            "url": endpoint.get("url").cloned().unwrap_or(Value::Null),
            "estado": endpoint,
        },
        "so_falso": {
            // MEASURED (2026-11-23): "activo" was read here, but
            // `antigravity_fake_so::estado()` returns the
            // "falso_instalado" field ⇒ the UI painted ".so not applied" ALWAYS,
            // even though the app's binary was the fake one (measured sha256:
            // a25b406f… in both).  Both names are read.
            "activo": falso
                .get("falso_instalado")
                .or_else(|| falso.get("activo"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            "estado": falso,
        },
        "modelo": {
            "registrado": modelo_registrado,
            "puente_caido": !puente_caido.is_empty(),
            "error_puente": if puente_caido.is_empty() {
                Value::Null
            } else {
                json!(puente_caido)
            },
            "estado": modelo,
        },
        "mitm_db": {
            "montado": mitm
                .get("montaje")
                .and_then(|m| m.get("montado"))
                .and_then(|v| v.as_u64())
                .map(|v| v == 1)
                .unwrap_or(false),
            "estado": mitm,
        },
        "puente_mcp": puente_mcp_estado(),
        "config": cfg(),
    })
}

/// State of the MCP bridge inside Antigravity's configuration.
fn puente_mcp_estado() -> Value {
    let ruta = crate::antigravity_model::AGY_MCP_CONFIG;
    let existe = Path::new(ruta).exists();
    let mut token_ok = false;
    let mut servidores = 0usize;
    let mut error = None;
    if existe {
        match std::fs::read_to_string(ruta) {
            Ok(txt) => match serde_json::from_str::<Value>(&txt) {
                Ok(v) => {
                    let token = crate::cockpit_server::auth_token();
                    if let Some(map) = v.get("mcpServers").and_then(|m| m.as_object()) {
                        servidores = map.len();
                        for (_, spec) in map {
                            let url = spec.get("url").and_then(|u| u.as_str()).unwrap_or("");
                            if url.contains("127.0.0.1:9090/mcp")
                                || url.contains("localhost:9090/mcp")
                            {
                                let h = spec
                                    .get("headers")
                                    .and_then(|h| h.get("X-Seere-Auth-Token"))
                                    .and_then(|t| t.as_str())
                                    .unwrap_or("");
                                if !token.is_empty() && h == token {
                                    token_ok = true;
                                }
                            }
                        }
                    }
                }
                Err(e) => error = Some(e.to_string()),
            },
            Err(e) => error = Some(e.to_string()),
        }
    }
    json!({
        "ruta": ruta,
        "existe": existe,
        "servidores": servidores,
        "token_al_dia": token_ok,
        "error": error,
    })
}

/// Is the Antigravity process alive?
fn proceso_vivo(paquete: &str) -> bool {
    // MEASURED (2026-11-23): this used `ps -A -o args`, and toybox's `ps`
    // (Android) does NOT have the `args` column ⇒ it came back without it ⇒
    // the check always returned false ⇒ the model registration stayed
    // "aplazado" forever ("Antigravity no esta en marcha" with the app
    // in the foreground).
    //
    // Now, in order of reliability:
    //   1) `pidof` (toybox ships it);
    //   2) `/proc/<pid>/cmdline` (root can read it; and the process name of
    //      an Android app is the package);
    //   3) `ps` as the last resort (any column).
    if let Ok(o) = std::process::Command::new("pidof").arg(paquete).output() {
        if o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty() {
            return true;
        }
    }
    if let Ok(entradas) = std::fs::read_dir("/proc") {
        for e in entradas.flatten() {
            let nombre = e.file_name().to_string_lossy().into_owned();
            if nombre.is_empty() || !nombre.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if let Ok(b) = std::fs::read(e.path().join("cmdline")) {
                let txt = String::from_utf8_lossy(&b);
                if txt.contains(paquete) {
                    return true;
                }
            }
        }
    }
    match std::process::Command::new("ps").arg("-A").output() {
        Ok(o) => {
            let txt = String::from_utf8_lossy(&o.stdout);
            txt.lines().any(|l| l.contains(paquete))
        }
        Err(_) => false,
    }
}

/// **Synchronizes the MCP bridge** inside Antigravity's configuration.
///
/// In **Rust** (the supervisor used to do it with a Python on every token
/// change: one more process on a phone that is already tight, and it was slow too).
///
/// * It does not block the app: it writes the file and keeps its permissions.
pub fn sincronizar_puente_mcp() -> Result<Value, String> {
    let ruta = crate::antigravity_model::AGY_MCP_CONFIG;
    let token = crate::cockpit_server::auth_token();
    if token.is_empty() {
        return Err("no hay token de sesión: el puente MCP no se puede sincronizar".to_string());
    }
    let mut v: Value = std::fs::read_to_string(ruta)
        .map_err(|e| format!("leer {ruta}: {e}"))?
        .parse()
        .map_err(|e| format!("parsear {ruta}: {e}"))?;
    let base = format!("http://127.0.0.1:{PUERTO_GATEWAY}/mcp");
    let servers = v
        .as_object_mut()
        .ok_or("la config de Antigravity no es un objeto")?
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("mcpServers no es un objeto")?;
    let mut cambios = 0usize;
    for (_, spec) in servers.iter_mut() {
        let Some(obj) = spec.as_object_mut() else {
            continue;
        };
        let url = obj.get("url").and_then(|u| u.as_str()).unwrap_or("");
        if !url.contains("127.0.0.1:9090/mcp") && !url.contains("localhost:9090/mcp") {
            continue;
        }
        let headers = obj
            .entry("headers")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("headers no es un objeto")?;
        if headers.get("X-Seere-Auth-Token").and_then(|t| t.as_str()) != Some(token) {
            headers.insert("X-Seere-Auth-Token".to_string(), json!(token));
            cambios += 1;
        }
    }
    // If no server points at the gateway, one is registered: that way the
    // MegaDaemon MCP is available to Antigravity without touching the GUI.
    if !servers.values().any(|spec| {
        spec.get("url")
            .and_then(|u| u.as_str())
            .map(|u| u.contains("127.0.0.1:9090/mcp") || u.contains("localhost:9090/mcp"))
            .unwrap_or(false)
    }) {
        servers.insert(
            "megadaemon".to_string(),
            json!({
                "url": base,
                "headers": { "X-Seere-Auth-Token": token },
            }),
        );
        cambios += 1;
    }
    let total_servidores = servers.len();
    if cambios > 0 {
        let txt = serde_json::to_string_pretty(&v).unwrap_or_default();
        crate::util_fs::write_atomic(Path::new(ruta), txt.as_bytes(), 0o644)
            .map_err(|e| format!("escribir {ruta}: {e}"))?;
        // MEASURED (2026-11-23): the daemon writes as root ⇒ the file ends
        // up root-owned ⇒ the app cannot rewrite it.  It is given back to
        // the app's owner (and to its SELinux context).
        crate::antigravity_clone::devolver_al_dueno_de_la_app(Path::new(ruta));
    }
    Ok(json!({
        "ok": true,
        "cambios": cambios,
        "ruta": ruta,
        "servidores": total_servidores,
    }))
}

/// Is MegaDaemon registered as a model in Antigravity?
///
/// MEASURED (2026-11-23): `registrado` was read, but the real key of the state
/// is `modelo_registrado.ok` ⇒ the model was ALWAYS considered pending and
/// the automatic cycle retried it every minute (and failed, because the app
/// was not running).
///
/// Returns `(registrado, puente_caido)`: if the bridge is down, it can
/// neither be checked nor registered ⇒ that is not a failure, it is a DELAY.
fn estado_modelo() -> (bool, bool) {
    let m = crate::antigravity_model::integracion_estado();
    let registrado = m
        .get("modelo_registrado")
        .and_then(|v| v.get("ok"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let error_bridge = m
        .get("bridge_error")
        .and_then(|v| v.get("error"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let caido = !error_bridge.is_empty();
    (registrado, caido)
}

/// **CHEAP review**: which pieces are NOT in place.
///
/// It only looks at metadata and small files: it never hashes the 181 MB
/// `.so`.  That is what the automatic cycle (every minute) does at no cost.
pub fn revision_cheap() -> Vec<String> {
    let mut faltan: Vec<String> = Vec::new();
    let modo = modo_so();
    if modo == "falso" {
        if !crate::antigravity_fake_so::instalado_cheap() {
            faltan.push("so".to_string());
        }
    } else if modo == "in situ" {
        let e = crate::antigravity_endpoint::estado();
        if !e.get("aplicado").and_then(|v| v.as_bool()).unwrap_or(false) {
            faltan.push("so".to_string());
        }
    }
    if on("puente_mcp", true) {
        let p = puente_mcp_estado();
        let existe = p.get("existe").and_then(|v| v.as_bool()).unwrap_or(false);
        let al_dia = p
            .get("token_al_dia")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if existe && !al_dia {
            faltan.push("puente_mcp".to_string());
        }
    }
    if on("modelo", true) {
        let (registrado, puente_caido) = estado_modelo();
        // If the bridge is down (the app is not running) the registration
        // cannot be checked: it is NOT a missing piece.
        if !registrado && !puente_caido {
            faltan.push("modelo".to_string());
        }
    }
    faltan
}

/// **Automatic cycle**: checks every `intervalo_s` and re-instruments
/// whatever is missing.
///
/// This is why the instrumentation is "automatic and total": if
/// Antigravity restores its `.so` (when reinstalled, when updated, or when
/// it detects the tampering), the daemon puts its own back without anyone
/// touching anything.  It is idempotent and cheap: normally it does nothing.
pub fn bucle_automatico(puerto: u16) {
    let intervalo =
        crate::config_efectiva::u64_de("instrumentacion_agy.intervalo_s", 60).clamp(15, 3600);
    // MEASURED (2026-11-24): the hooks plan was only written when
    // `aplicar()` found something to do ⇒ if everything was already in
    // place, the payload was left WITHOUT a plan.  It is written at startup
    // (once): the plan depends on the `.so` (the pclntab), not on the rest.
    if on("plan_hooks", true) {
        match crate::antigravity_intercept::escribir_plan_para_el_payload(bias_del_ls()) {
            Ok(v) => {
                eprintln!(
                    "instrumentación AGY: plan de hooks listo ({} hooks → {})",
                    v.get("hooks").and_then(|x| x.as_u64()).unwrap_or(0),
                    v.get("ruta_payload")
                        .and_then(|x| x.as_str())
                        .unwrap_or("?")
                );
            }
            Err(e) => eprintln!("instrumentación AGY: no se pudo escribir el plan de hooks: {e}"),
        }
    }
    loop {
        // MEASURED (2026-11-25, phone): the battery dropped to 14 % with the
        // phone charging and the instrumentation cycle every 60 s.  That cycle
        // checks metadata and re-applies hooks: with the battery in "seal"
        // it has to be LENGTHENED, because discretionary work is the first
        // thing that must go (the power policy already defines "seal" below
        // 20 %).
        let espera = if crate::battery_advanced::modo_ahorro_activo() {
            (intervalo * 5).clamp(60, 3600)
        } else {
            intervalo
        };
        std::thread::sleep(std::time::Duration::from_secs(espera));
        if !on("automatica", true) {
            continue;
        }
        // MEASURED (2026-11-25): the LS can run for hours with the OLD
        // binary in memory (the `.so` patched on disk, but the process
        // started before the patch).  Then its requests do NOT go through
        // the shim and the Antigravity login does not advance.  It is
        // checked on every cycle, with the deterministic mtime criterion.
        if let Some(r) = relanzar_ls_si_tiene_el_binario_viejo() {
            eprintln!(
                "instrumentación AGY: el LS tenía el binario viejo; relanzado (pid {})",
                r.get("pid").and_then(|v| v.as_u64()).unwrap_or(0)
            );
        }
        let faltan = revision_cheap();
        if faltan.is_empty() {
            continue;
        }
        eprintln!(
            "instrumentación AGY: faltan {} → se aplica",
            faltan.join(", ")
        );
        let r = aplicar(puerto, true);
        let piezas = r
            .get("piezas")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        for p in &piezas {
            let estado = p.get("estado").and_then(|v| v.as_str()).unwrap_or("?");
            let pieza = p.get("pieza").and_then(|v| v.as_str()).unwrap_or("?");
            // The failure detail goes to the log: otherwise the phone says
            // "fallo" and there is no way to know why (measured on 2026-11-23).
            let detalle = match p.get("detalle") {
                Some(Value::String(s)) => s.clone(),
                Some(v) => v.to_string(),
                None => String::new(),
            };
            let detalle = detalle.chars().take(220).collect::<String>();
            // CAREFUL: the suffix goes as a POSITIONAL argument: `{detalle}`
            // in the format without passing it is a compilation error (CI
            // caught it: "argument never used").
            let sufijo = if detalle.is_empty() {
                String::new()
            } else {
                format!(": {detalle}")
            };
            eprintln!("instrumentación AGY: {pieza} → {estado}{sufijo}");
        }
        // Event in the log: the automatic cycle has just touched something
        // (it only gets here if `revision_cheap()` found missing pieces).
        crate::devlog::append(
            "instrumentacion",
            serde_json::json!({
                "piezas": piezas,
                "motivo": faltan,
            }),
        );
    }
}

/// **Applies** the instrumentation according to the configuration.
///
/// Returns a report per piece: `aplicado` (it was already applied),
/// `aplicado_ahora` (just done), `omitido` (the config turns it off) or
/// `fallo` (with the reason).  It never gives up: if one part fails, the others go on.
pub fn aplicar(puerto: u16, confirmar: bool) -> Value {
    let mut informe = json!({ "ok": true, "piezas": [] });
    let mut piezas: Vec<Value> = Vec::new();

    // --- 1) the `.so` (fake or in situ) ------------------------------
    let modo = modo_so();
    if modo == "ninguno" {
        piezas.push(json!({
            "pieza": "so", "modo": modo, "estado": "omitido",
            "detalle": "la configuracion apaga la instrumentacion del .so",
        }));
    } else if modo == "falso" {
        match crate::antigravity_fake_so::activar(puerto, confirmar) {
            Ok(v) => {
                let ya = v
                    .get("ya_activo")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false);
                piezas.push(json!({
                    "pieza": "so", "modo": modo,
                    "estado": if ya { "aplicado" } else { "aplicado_ahora" },
                    "detalle": v,
                }));
            }
            Err(e) => piezas.push(json!({
                "pieza": "so", "modo": modo, "estado": "fallo", "detalle": e,
            })),
        }
    } else {
        match crate::antigravity_endpoint::aplicar_endpoint(puerto, confirmar) {
            Ok(v) => {
                let ya = v
                    .get("ya_aplicado")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false);
                piezas.push(json!({
                    "pieza": "so", "modo": modo,
                    "estado": if ya { "aplicado" } else { "aplicado_ahora" },
                    "detalle": v,
                }));
            }
            Err(e) => piezas.push(json!({
                "pieza": "so", "modo": modo, "estado": "fallo", "detalle": e,
            })),
        }
    }

    // --- 1b) The LS runs with the binary IN MEMORY: if the `.so` has just
    // been patched, the app has to restart so that it loads it.
    if let Some(_p) = piezas.iter().find(|p| {
        p.get("pieza").and_then(|v| v.as_str()) == Some("so")
            && p.get("estado").and_then(|v| v.as_str()) == Some("aplicado_ahora")
    }) {
        // MEASURED (2026-11-24): the LS first (the app is NOT restarted: it
        // re-extracts its runtime and would eat the patch).  If the LS is not
        // running (the app is starting), nothing is done: the next cycle of
        // the loop (60 s) finds it and relaunches it.
        if let Some(r) = relanzar_ls_para_el_binario_nuevo() {
            piezas.push(json!({ "pieza": "ls", "estado": "relanzado", "detalle": r }));
        } else if let Some(r) = reiniciar_app_para_el_binario_nuevo() {
            piezas.push(json!({ "pieza": "app", "estado": "reiniciada", "detalle": r }));
        }
    }

    // --- 2) MegaDaemon as a model ------------------------------------
    if on("modelo", true) {
        let (_, puente_caido) = estado_modelo();
        if puente_caido || !proceso_vivo("com.agy") {
            // The app is not running: the registration is done by RPC against
            // its language server, so it is DELAYED (it is not a failure:
            // the automatic cycle will do it when it starts).
            piezas.push(json!({
                "pieza": "modelo", "estado": "aplazado",
                "detalle": "Antigravity no esta en marcha; se registrara cuando arranque",
            }));
        } else {
            match crate::antigravity_model::integrar(confirmar) {
                Ok(v) => piezas.push(json!({
                    "pieza": "modelo", "estado": "aplicado_ahora", "detalle": v,
                })),
                Err(e) => piezas.push(json!({
                    "pieza": "modelo", "estado": "fallo", "detalle": e,
                })),
            }
        }
    } else {
        piezas.push(json!({
            "pieza": "modelo", "estado": "omitido",
            "detalle": "la configuracion no pone a MegaDaemon como modelo",
        }));
    }

    // --- 3) MCP bridge ------------------------------------------------
    if on("puente_mcp", true) {
        match sincronizar_puente_mcp() {
            Ok(v) => {
                let cambios = v.get("cambios").and_then(|x| x.as_u64()).unwrap_or(0);
                piezas.push(json!({
                    "pieza": "puente_mcp",
                    "estado": if cambios > 0 { "aplicado_ahora" } else { "aplicado" },
                    "detalle": v,
                }));
            }
            Err(e) => piezas.push(json!({
                "pieza": "puente_mcp", "estado": "fallo", "detalle": e,
            })),
        }
    } else {
        piezas.push(json!({
            "pieza": "puente_mcp", "estado": "omitido",
            "detalle": "la configuracion apaga el puente MCP",
        }));
    }

    // --- 4) MITM of the conversation DB -------------------------------
    if on("mitm_db", false) {
        let ocultar: Vec<String> =
            crate::config_efectiva::vector_de("instrumentacion_agy.ocultar").unwrap_or_default();
        let reescribir: Vec<(String, String)> =
            crate::config_efectiva::pares_de("instrumentacion_agy.reescribir")
                .unwrap_or_default()
                .into_iter()
                .collect();
        match crate::sqlite_mitm::activar(&ocultar, &reescribir) {
            Ok(v) => {
                // MEASURED (2026-11-30): the helper returns `montaje` as a
                // STRING (the `mount -o bind ...` command) and the boolean in
                // `ya_montado`.  The code asked for `montaje.montaje` => it
                // never found anything => the piece always came out as
                // "aplicado_ahora", and the UI lost the idempotency data.
                let ya = v
                    .get("montaje")
                    .and_then(|m| m.get("ya_montado"))
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false);
                piezas.push(json!({
                    "pieza": "mitm_db", "estado": if ya { "aplicado" } else { "aplicado_ahora" },
                    "detalle": v,
                }));
            }
            Err(e) => piezas.push(json!({
                "pieza": "mitm_db", "estado": "fallo", "detalle": e,
            })),
        }
    } else {
        piezas.push(json!({
            "pieza": "mitm_db", "estado": "omitido",
            "detalle": "la configuracion no monta el MITM de la DB (por defecto NO: toca el fichero de la app)",
        }));
    }

    // --- 4b) The frida-gum payload is EMBEDDED in the daemon: it installs
    // itself (no network, no Release).  MEASURED (2026-11-24): it used to be
    // an isolated crate with its own build and the phone downloaded it from a
    // separate Release ⇒ if that job failed, the phone had no instrumentation.
    if on("payload_frida", true) {
        match crate::hooks_payload::instalar_embebido() {
            None => {}
            Some(v) if v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) => {
                piezas
                    .push(json!({ "pieza": "payload_frida", "estado": "aplicado", "detalle": v }));
            }
            Some(v) => {
                piezas.push(json!({ "pieza": "payload_frida", "estado": "fallo", "detalle": v }))
            }
        }
    }

    // --- 5) The permission grants: the LS only accepts `command(...)` and
    // `n(...)`.  Any other form is rejected and **the app paints it in the
    // UI** (the "text wall").  They are sanitized as soon as they appear.
    if on("sanear_grants", true) {
        match crate::antigravity_clone::sanear_grants_permisos() {
            Ok(0) => {}
            Ok(n) => piezas.push(json!({
                "pieza": "grants", "estado": "aplicado_ahora",
                "detalle": format!("{n} grants de permisos saneados (unsandboxed( -> n()"),
            })),
            Err(e) => piezas.push(json!({ "pieza": "grants", "estado": "fallo", "detalle": e })),
        }
    }

    // --- 6) The hooks plan (what the frida-gum payload reads) ----------
    // The `.so` just changed ⇒ its addresses may have changed:
    // the plan is re-resolved with the pclntab and rewritten (the payload
    // reads it from `/data/local/tmp/megadaemon/hooks-plan.txt`).
    if on("plan_hooks", true) {
        match crate::antigravity_intercept::escribir_plan_para_el_payload(bias_del_ls()) {
            Ok(v) => {
                piezas.push(json!({ "pieza": "plan_hooks", "estado": "aplicado", "detalle": v }))
            }
            Err(e) => {
                piezas.push(json!({ "pieza": "plan_hooks", "estado": "fallo", "detalle": e }))
            }
        }
    }

    // MEASURED (2026-12-01): the pieces are normalized to the CANONICAL shape
    // (same fields as the GET) and the side effects (the "ls" relaunch, the
    // "app" restart) go to their own key: a client can no longer mistake a
    // side effect for a piece.
    let (piezas_norm, efectos) = normaliza_piezas(piezas);
    let fallos = piezas_norm
        .iter()
        .filter(|p| p.get("estado").and_then(|e| e.as_str()) == Some("fallo"))
        .count();
    if let Some(o) = informe.as_object_mut() {
        o.insert("piezas".to_string(), json!(piezas_norm));
        o.insert("efectos".to_string(), json!(efectos));
        o.insert("fallos".to_string(), json!(fallos));
        o.insert("ok".to_string(), json!(fallos == 0));
    }
    let est = estado();
    guardar_estado(&est);
    if let Some(o) = informe.as_object_mut() {
        o.insert("estado".to_string(), est);
    }
    // MEASURED (2026-12-01): the UI is told at once (SSE) instead of waiting
    // for the next poll to find out what happened.
    crate::eventos::publicar("estado", &crate::webui::instrumentacion_view());
    informe
}

// ===========================================================================
// GRANULARITY, MODES AND CONFIGURATION (2026-12-01)
// ===========================================================================
//
// THE BOSS'S COMPLAINT: *"la gui web de Antigravity es inestable, las funciones no
// se desactivan ni activan bien. mala granularidad, modos predeterminados,
// eficacia al activar y desactivar, mayor configurabilidad y datos por
// defecto"*.
//
// THE MEASURED PROBLEM: the UI had two buttons ("Aplicar" and "Restaurar")
// that acted on EVERYTHING.  With that:
//   * you could not turn OFF ONE piece without touching the others,
//   * "Restaurar" undid the `.so` and the MITM but NOT the policy (the
//     config), so the next automatic cycle applied it again
//     ⇒ "desactivar" did not deactivate,
//   * what was displayed was the state of the last application, not the current one.
//
// HERE EVERY PIECE CARRIES TWO PIECES OF DATA THAT USED TO GO TOGETHER:
//   * the POLICY: what the config says (do we want this piece?),
//   * the REAL STATE: is it applied right now on the phone?
// And [`conmutar`] toggles ONE piece and persists the policy, so that the
// automatic cycle respects it (that is what was missing).

/// One piece of the instrumentation (a switch in the UI).
struct Pieza {
    id: &'static str,
    titulo: &'static str,
    que: &'static str,
    /// The config key that governs it.
    clave: &'static str,
    /// The default value (only for the bool ones).
    defecto: bool,
    /// Whether this piece's policy is the `.so` MODE (string) and not a bool.
    es_modo: bool,
    /// Can it be UNDONE?
    restaurable: bool,
}

const PIEZAS: &[Pieza] = &[
    Pieza {
        id: "so",
        titulo: "El .so del language server",
        que: "el tráfico del language server pasa por el gateway de MegaDaemon",
        clave: "instrumentacion_agy.modo_so",
        defecto: true,
        es_modo: true,
        restaurable: true,
    },
    Pieza {
        id: "modelo",
        titulo: "MegaDaemon como modelo",
        que: "MegaDaemon aparece en el selector de modelos de Antigravity",
        clave: "instrumentacion_agy.modelo",
        defecto: true,
        es_modo: false,
        restaurable: false,
    },
    Pieza {
        id: "puente_mcp",
        titulo: "Puente MCP",
        que: "el MCP de MegaDaemon queda disponible dentro de Antigravity",
        clave: "instrumentacion_agy.puente_mcp",
        defecto: true,
        es_modo: false,
        restaurable: false,
    },
    Pieza {
        id: "mitm_db",
        titulo: "MITM de la DB",
        que: "bind-mount de la DB de conversaciones (la original queda intacta)",
        clave: "instrumentacion_agy.mitm_db",
        defecto: false,
        es_modo: false,
        restaurable: true,
    },
    Pieza {
        id: "payload_frida",
        titulo: "Payload de hooks",
        que: "el payload de frida-gum (va embebido en el daemon: se instala solo)",
        clave: "instrumentacion_agy.payload_frida",
        defecto: true,
        es_modo: false,
        restaurable: false,
    },
    Pieza {
        id: "plan_hooks",
        titulo: "Plan de hooks",
        que: "las direcciones del pclntab que lee el payload",
        clave: "instrumentacion_agy.plan_hooks",
        defecto: true,
        es_modo: false,
        restaurable: false,
    },
    Pieza {
        id: "sanear_grants",
        titulo: "Saneo de grants",
        que: "los grants de permisos que Antigravity no acepta se sanean solos",
        clave: "instrumentacion_agy.sanear_grants",
        defecto: true,
        es_modo: false,
        restaurable: false,
    },
];

/// The REAL state of a piece (not the policy): what is on the phone now.
fn estado_de_pieza(id: &str, est: &Value) -> (&'static str, Value) {
    match id {
        "so" => {
            let modo = modo_so();
            if modo == "ninguno" {
                return (
                    "omitido",
                    json!("la configuración apaga la instrumentación del .so"),
                );
            }
            let endpoint = est
                .get("endpoint_local")
                .and_then(|e| e.get("aplicado"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let falsificado = est
                .get("so_falso")
                .and_then(|e| e.get("activo"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if endpoint || falsificado {
                ("aplicado", json!({"modo": modo}))
            } else {
                (
                    "sin_aplicar",
                    json!(format!(
                        "modo {modo}: el .so de la app todavía no apunta al gateway"
                    )),
                )
            }
        }
        "modelo" => {
            let registrado = est
                .get("modelo")
                .and_then(|m| m.get("registrado"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if registrado {
                (
                    "aplicado",
                    json!("MegaDaemon está en el selector de modelos"),
                )
            } else {
                (
                    "sin_aplicar",
                    json!("MegaDaemon no aparece en el selector de modelos (si la app está arrancada, se registra)"),
                )
            }
        }
        "puente_mcp" => {
            let p = est.get("puente_mcp").cloned().unwrap_or(Value::Null);
            let al_dia = p
                .get("token_al_dia")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if al_dia {
                ("aplicado", p)
            } else {
                (
                    "sin_aplicar",
                    json!("el puente MCP no está (o el token de sesión está caducado)"),
                )
            }
        }
        "mitm_db" => {
            let montado = est
                .get("mitm_db")
                .and_then(|m| m.get("montado"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if montado {
                (
                    "aplicado",
                    json!("la DB de la app está montada en la copia"),
                )
            } else {
                (
                    "sin_aplicar",
                    json!("la DB de la app NO está montada (se usa la original)"),
                )
            }
        }
        "payload_frida" => {
            let e = crate::hooks_payload::estado(&json!({}));
            let hay = e
                .get("payload")
                .and_then(|p| p.get("existe"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if hay {
                ("aplicado", e)
            } else {
                ("sin_aplicar", e)
            }
        }
        "plan_hooks" => {
            let ruta = crate::antigravity_intercept::ruta_plan();
            let hay = ruta.exists();
            (
                if hay { "aplicado" } else { "sin_aplicar" },
                json!(format!("{}", ruta.display())),
            )
        }
        "sanear_grants" => (
            "se_aplica_en_el_ciclo",
            json!("los grants se sanean en cuanto aparecen (no hay estado que mostrar)"),
        ),
        _ => ("desconocida", Value::Null),
    }
}

/// The list of pieces with their policy and their real state (the UI table).
pub fn piezas() -> Value {
    let est = estado();
    json!({
        "ok": true,
        "piezas": piezas_lista(&est),
        "modos": modos(),
        "knobs": knobs(),
        "config": cfg(),
        "estado": est,
    })
}

/// Only the list of pieces (to attach it to the state without repeating it).
pub fn piezas_lista(est: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for p in PIEZAS {
        let (estado_real, detalle) = estado_de_pieza(p.id, est);
        out.push(pieza_canonica(p, estado_real, detalle));
    }
    out
}

/// The POLICY of a piece: what the CONFIG says (not what is applied).
pub fn politica_de(p: &Pieza) -> bool {
    if p.es_modo {
        modo_so() != "ninguno"
    } else {
        on(p.clave, p.defecto)
    }
}

/// The CANONICAL shape of a piece.
///
/// MEASURED (2026-12-01): the same key `piezas` had THREE different shapes
/// depending on the action (the GET returned `politica`, `aplicar` returned
/// `modo` and `plan` returned `activo`).  A client that read `politica`
/// broke with the "aplicar" action, and the UI had to know three vocabularies
/// of states.  Now every piece has the same fields and the same states.
pub fn pieza_canonica(p: &Pieza, estado: &str, detalle: Value) -> Value {
    json!({
        "pieza": p.id,
        "titulo": p.titulo,
        "que": p.que,
        "politica": politica_de(p),
        "clave": p.clave,
        "modo": if p.es_modo { json!(modo_so()) } else { Value::Null },
        "restaurable": p.restaurable,
        "estado": estado,
        "detalle": detalle,
    })
}

/// Normalizes the pieces of an action to the canonical shape and vocabulary.
///
/// MEASURED (2026-12-01): `aplicar()` reported states the UI did not know
/// (`aplicado_ahora`, `aplazado`) and pushed SIDE EFFECTS ("ls" relaunched,
/// "app" restarted) among the pieces, so a client could not tell a piece
/// from a side effect.  Now: the states are the five the UI knows, and the
/// side effects go to their own key (`efectos`).
fn normaliza_piezas(brutas: Vec<Value>) -> (Vec<Value>, Vec<Value>) {
    let mut estados: Vec<(String, String, Value)> = Vec::new();
    let mut efectos: Vec<Value> = Vec::new();
    for p in brutas {
        let id = p
            .get("pieza")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let bruto = p.get("estado").and_then(|v| v.as_str()).unwrap_or("");
        let estado = match bruto {
            "aplicado" | "aplicado_ahora" => "aplicado",
            "omitido" => "omitido",
            "fallo" => "fallo",
            // "aplazado" = the app is not running: it will be done by the
            // cycle ⇒ the same state the UI shows for those pieces.
            "aplazado" => "se_aplica_en_el_ciclo",
            "sin_aplicar" => "sin_aplicar",
            "se_aplica_en_el_ciclo" => "se_aplica_en_el_ciclo",
            otro => otro,
        };
        let detalle = p.get("detalle").cloned().unwrap_or(Value::Null);
        if PIEZAS.iter().any(|x| x.id == id) {
            estados.push((id, estado.to_string(), detalle));
        } else {
            // NOT a piece (the "ls" relaunch, the "app" restart): it is a
            // side effect and goes to its own key.
            efectos.push(json!({
                "efecto": id,
                "estado": estado,
                "detalle": detalle,
            }));
        }
    }
    let out: Vec<Value> = PIEZAS
        .iter()
        .map(|p| {
            let (estado, detalle) = estados
                .iter()
                .find(|(id, _, _)| id == p.id)
                .map(|(_, e, d)| (e.clone(), d.clone()))
                .unwrap_or_else(|| ("sin_aplicar".to_string(), Value::Null));
            pieza_canonica(p, &estado, detalle)
        })
        .collect();
    (out, efectos)
}

/// The MODES: the "defaults" the boss asks for (packs of values).
pub fn modos() -> Value {
    json!([
        {
            "id": "minimo",
            "titulo": "Mínimo",
            "que": "no se toca NADA de la app: sólo lo que vive dentro del daemon",
            "valores": {
                "modo_so": "ninguno", "modelo": false, "puente_mcp": false,
                "mitm_db": false, "payload_frida": true, "plan_hooks": true,
                "sanear_grants": true
            }
        },
        {
            "id": "equilibrado",
            "titulo": "Equilibrado",
            "que": "el tráfico pasa por el gateway y el MCP está disponible; la DB de la app intacta",
            "valores": {
                "modo_so": "falso", "modelo": true, "puente_mcp": true,
                "mitm_db": false, "payload_frida": true, "plan_hooks": true,
                "sanear_grants": true
            }
        },
        {
            "id": "completo",
            "titulo": "Completo",
            "que": "todo lo anterior y además el MITM de la DB (la original queda intacta)",
            "valores": {
                "modo_so": "falso", "modelo": true, "puente_mcp": true,
                "mitm_db": true, "payload_frida": true, "plan_hooks": true,
                "sanear_grants": true
            }
        }
    ])
}

/// The knobs (what can be fine-tuned) with their default values.
pub fn knobs() -> Value {
    let ocultar =
        crate::config_efectiva::vector_de("instrumentacion_agy.ocultar").unwrap_or_default();
    let reescribir = crate::config_efectiva::pares_de("instrumentacion_agy.reescribir")
        .unwrap_or_default()
        .into_iter()
        .map(|(k, v)| json!({"clave": k, "valor": v}))
        .collect::<Vec<Value>>();
    json!({
        "modo_so": modo_so(),
        "intervalo_s": crate::config_efectiva::u64_de("instrumentacion_agy.intervalo_s", 60),
        "ocultar": ocultar,
        "reescribir": reescribir,
        "reiniciar_app": on("reiniciar_app", true),
        "relanzar_ls": on("relanzar_ls", true),
        "automatica": on("automatica", true),
    })
}

/// Saves the knobs (validating against the schema).
pub fn guardar_knobs(cambios: &Value) -> Value {
    let Some(obj) = cambios.as_object() else {
        return json!({"ok": false, "error": "config_invalida", "motivo": "se esperaba un objeto"});
    };
    let mut dentro = serde_json::Map::new();
    for (k, v) in obj {
        match k.as_str() {
            "modo_so" => {
                let s = v.as_str().unwrap_or("");
                if !matches!(s, "falso" | "in situ" | "ninguno") {
                    return json!({"ok": false, "error": "modo_invalido",
                                 "motivo": "el modo del .so tiene que ser falso, in situ o ninguno"});
                }
                dentro.insert("modo_so".to_string(), json!(s));
            }
            "intervalo_s" => {
                let n = v.as_u64().unwrap_or(60).clamp(15, 3600);
                dentro.insert("intervalo_s".to_string(), json!(n));
            }
            "ocultar" => {
                let v: Vec<String> = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                dentro.insert("ocultar".to_string(), json!(v));
            }
            "reescribir" => {
                let pares: Vec<(String, String)> = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| {
                                let k = x.get("clave")?.as_str()?.to_string();
                                let val = x.get("valor")?.as_str()?.to_string();
                                Some((k, val))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let mapa: serde_json::Map<String, Value> =
                    pares.into_iter().map(|(k, v)| (k, json!(v))).collect();
                dentro.insert("reescribir".to_string(), Value::Object(mapa));
            }
            "reiniciar_app" | "relanzar_ls" | "automatica" => {
                dentro.insert(k.to_string(), json!(v.as_bool().unwrap_or(true)));
            }
            otro => {
                return json!({"ok": false, "error": "knob_desconocido",
                             "motivo": format!("no hay ningún ajuste «{otro}»")})
            }
        }
    }
    let cambios = json!({"instrumentacion_agy": Value::Object(dentro)});
    if let Err(e) = crate::config_efectiva::validar(&cambios) {
        return json!({"ok": false, "error": "config_invalida", "motivo": e});
    }
    match crate::config_efectiva::escribir(&cambios) {
        Ok(_) => json!({"ok": true, "knobs": knobs(), "motivo": "ajustes guardados"}),
        Err(e) => json!({"ok": false, "error": "no_se_pudo_guardar", "motivo": e}),
    }
}

/// Applies (or restores) ONE piece, and persists the policy.
pub fn conmutar(pieza: &str, activar: bool, puerto: u16, confirmar: bool) -> Value {
    let Some(p) = PIEZAS.iter().find(|p| p.id == pieza) else {
        return json!({"ok": false, "error": "pieza_desconocida",
                     "motivo": format!("no hay ninguna pieza «{pieza}»")});
    };
    // 1) The POLICY (persisted ⇒ the automatic cycle respects it).
    let clave = p.clave.rsplit('.').next().unwrap_or(p.clave);
    let cambios = if p.es_modo {
        json!({"instrumentacion_agy": {"modo_so": if activar { "falso" } else { "ninguno" }}})
    } else {
        json!({"instrumentacion_agy": {clave: activar}})
    };
    if let Err(e) = crate::config_efectiva::escribir(&cambios) {
        return json!({"ok": false, "error": "no_se_pudo_guardar_la_config", "motivo": e});
    }
    // 2) The effect: ONLY that piece.
    let r = aplicar_pieza(p.id, activar, puerto, confirmar);
    let est = estado();
    guardar_estado(&est);
    // MEASURED (2026-12-01): the UI is told at once (SSE), so the switch does
    // not look "pending" until the next poll.
    crate::eventos::publicar("estado", &crate::webui::instrumentacion_view());
    json!({
        "ok": r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
        "pieza": pieza,
        "politica": activar,
        "detalle": r,
        "estado": est,
    })
}

/// The effect of ONE piece (without touching the others).
fn aplicar_pieza(id: &str, activar: bool, puerto: u16, confirmar: bool) -> Value {
    let ok = |v: Result<Value, String>, que: &str| -> Value {
        match v {
            Ok(x) => json!({"ok": true, "que": que, "detalle": x}),
            Err(e) => json!({"ok": false, "que": que, "motivo": e}),
        }
    };
    match id {
        "so" => {
            if activar {
                let modo = modo_so();
                if modo == "ninguno" {
                    json!({"ok": false, "motivo": "el modo del .so es «ninguno»"})
                } else if modo == "falso" {
                    ok(
                        crate::antigravity_fake_so::activar(puerto, confirmar),
                        "el .so falso (el original queda en poder del daemon)",
                    )
                } else {
                    ok(
                        crate::antigravity_endpoint::aplicar_endpoint(puerto, confirmar),
                        "el .so parcheado in situ",
                    )
                }
            } else {
                ok(
                    crate::antigravity_fake_so::desactivar(confirmar),
                    "el .so original de la app restaurado",
                )
            }
        }
        "modelo" => {
            if activar {
                ok(
                    crate::antigravity_model::integrar(confirmar),
                    "MegaDaemon registrado como modelo",
                )
            } else {
                json!({"ok": true,
                       "que": "el modelo se deja de usar al reiniciar la app",
                       "nota": "la app no tiene desregistro: se quita reiniciando"})
            }
        }
        "puente_mcp" => {
            if activar {
                ok(sincronizar_puente_mcp(), "el puente MCP sincronizado")
            } else {
                json!({"ok": true,
                       "que": "el puente MCP se quita al reiniciar la app",
                       "nota": "la app no borra la entrada: se quita reiniciando"})
            }
        }
        "mitm_db" => {
            let ocultar: Vec<String> =
                crate::config_efectiva::vector_de("instrumentacion_agy.ocultar")
                    .unwrap_or_default();
            let reescribir: Vec<(String, String)> =
                crate::config_efectiva::pares_de("instrumentacion_agy.reescribir")
                    .unwrap_or_default()
                    .into_iter()
                    .collect();
            if activar {
                ok(
                    crate::sqlite_mitm::activar(&ocultar, &reescribir),
                    "la DB de la app montada sobre la copia",
                )
            } else {
                ok(
                    crate::sqlite_mitm::desactivar(),
                    "la DB original de la app restaurada",
                )
            }
        }
        "payload_frida" => match crate::hooks_payload::instalar_embebido() {
            Some(v) => json!({"ok": true, "que": "el payload de hooks instalado", "detalle": v}),
            None => json!({"ok": false, "que": "el payload de hooks",
                           "motivo": "este build no lleva el payload embebido"}),
        },
        "plan_hooks" => ok(
            crate::antigravity_intercept::escribir_plan_para_el_payload(bias_del_ls()),
            "el plan de hooks reescrito",
        ),
        "sanear_grants" => match crate::antigravity_clone::sanear_grants_permisos() {
            Ok(0) => json!({"ok": true, "que": "no hay grants que sanear"}),
            Ok(n) => json!({"ok": true, "que": "grants saneados", "detalle": n}),
            Err(e) => json!({"ok": false, "que": "sanear grants", "motivo": e}),
        },
        otro => json!({"ok": false, "motivo": format!("no hay ninguna pieza «{otro}»")}),
    }
}

/// Applies a MODE (a pack of default values) and runs what changes.
pub fn aplicar_modo(nombre: &str, puerto: u16, confirmar: bool) -> Value {
    let modos = modos();
    let modo = modos
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|m| m.get("id").and_then(|x| x.as_str()) == Some(nombre))
        })
        .cloned();
    let Some(modo) = modo else {
        return json!({"ok": false, "error": "modo_desconocido",
                     "motivo": format!("no hay ningún modo «{nombre}»")});
    };
    let valores = modo.get("valores").cloned().unwrap_or(json!({}));
    // The mode's policy (all at once).
    let cambios = json!({"instrumentacion_agy": valores});
    if let Err(e) = crate::config_efectiva::escribir(&cambios) {
        return json!({"ok": false, "error": "no_se_pudo_guardar_la_config", "motivo": e});
    }
    // And only what has CHANGED (efficiency: what is already fine is left
    // alone).
    // MEASURED (2026-12-01): the report used a FOURTH shape for `piezas`
    // ({pieza, accion}); now every piece carries the canonical fields and the
    // action it had ("aplicada" / "restaurada" / "sin_cambios").
    let mut ejecutadas: Vec<Value> = Vec::new();
    for p in PIEZAS {
        let quiere = politica_de(p);
        let (estado_real, _) = estado_de_pieza(p.id, &estado());
        let ya = matches!(estado_real, "aplicado");
        let (accion, detalle) = if quiere && !ya {
            ("aplicada", aplicar_pieza(p.id, true, puerto, confirmar))
        } else if !quiere && ya {
            ("restaurada", aplicar_pieza(p.id, false, puerto, confirmar))
        } else {
            ("sin_cambios", Value::Null)
        };
        let mut v = pieza_canonica(p, estado_real, detalle);
        if let Some(o) = v.as_object_mut() {
            o.insert("accion".to_string(), json!(accion));
        }
        ejecutadas.push(v);
    }
    let est = estado();
    guardar_estado(&est);
    // MEASURED (2026-12-01): the UI is told at once (SSE).
    crate::eventos::publicar("estado", &crate::webui::instrumentacion_view());
    json!({
        "ok": true,
        "modo": nombre,
        "titulo": modo.get("titulo").cloned().unwrap_or(Value::Null),
        "piezas": ejecutadas,
        "estado": est,
    })
}

/// **Plan**: what would be done, without doing it (for the UI: "what is going to happen").
pub fn plan() -> Value {
    // MEASURED (2026-12-01): the plan used to list only 4 pieces (there are 7)
    // and with a THIRD shape ("activo").  Now it is the canonical shape of
    // every piece, so the UI can read the plan and the state the same way.
    let est = estado();
    let piezas = piezas_lista(&est);
    json!({
        "ok": true,
        "modo_so": modo_so(),
        "piezas": piezas,
        "estado": est,
    })
}

/// Definition of the instrumentation's MCP tools.
pub fn tool_definitions() -> Value {
    json!([{
        "name": "instrumentacion_agy",
        "description": "Instrumentacion de Antigravity (com.agy) en el movil: el .so del language server apuntando al gateway local (falso, con el original en poder del daemon, o parcheado in situ), MegaDaemon registrado como modelo, el puente MCP dentro de Antigravity y el MITM (bind-mount) de la DB de conversaciones. Acciones: estado (que hay aplicado ahora), plan (que se haria), aplicar (aplica lo que diga la configuracion; es idempotente), restore (deja el .so original y desmonta el MITM).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "accion": {
                    "type": "string",
                    "description": "estado | plan | aplicar | restore",
                    "default": "estado"
                },
                "confirmar": {
                    "type": "boolean",
                    "description": "Confirmacion explicita para tocar el .so de la app (destructivo: se puede restaurar)",
                    "default": false
                },
                "puerto": {
                    "type": "integer",
                    "description": "Puerto local del gateway de MegaDaemon (defecto 9090)"
                }
            }
        }
    }])
}

/// Dispatch of the MCP tool.
pub fn dispatch(args: &Value) -> Value {
    let accion = args
        .get("accion")
        .and_then(|v| v.as_str())
        .unwrap_or("estado")
        .to_string();
    let puerto = args
        .get("puerto")
        .and_then(|v| v.as_u64())
        .unwrap_or(PUERTO_GATEWAY as u64) as u16;
    let confirmar = args
        .get("confirmar")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    match accion.as_str() {
        "estado" => estado(),
        "plan" => plan(),
        "aplicar" => aplicar(puerto, confirmar),
        "restore" => {
            let a = crate::antigravity_fake_so::desactivar(confirmar);
            let b = crate::sqlite_mitm::desactivar();
            json!({
                "ok": true,
                "so": a,
                "mitm": b,
                "estado": estado(),
            })
        }
        other => {
            json!({"ok": false, "error": format!("accion desconocida: {other} (estado|plan|aplicar|restore)")})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_of_a_process_is_computed_in_epoch() {
        // The current process exists on Linux: its start must be a plausible
        // epoch (same order of magnitude as now).
        let pid = std::process::id().to_string();
        let a = arranque_de_proceso(&pid).expect("arranque del proceso actual");
        let ahora = crate::webui::now_epoch() as u64;
        assert!(
            a <= ahora && ahora - a < 86_400,
            "arranque {a} fuera de rango (ahora {ahora})"
        );
    }

    #[test]
    fn the_start_of_a_missing_pid_is_none() {
        assert!(arranque_de_proceso("999999999").is_none());
    }

    #[test]
    fn the_state_does_not_break_without_antigravity() {
        // On the PC there is no Antigravity: the state must still be valid
        // JSON (that is what the UI paints).
        let e = estado();
        assert_eq!(e.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert!(e.get("piezas").is_none()); // the state has no pieces
        assert!(e.get("config").is_some());
    }

    #[test]
    fn the_plan_lists_the_four_pieces() {
        let p = plan();
        let piezas = p.get("piezas").and_then(|v| v.as_array()).unwrap();
        // MEASURED (2026-12-01): the plan listed 4 pieces out of the 7 that exist.
        assert_eq!(
            piezas.len(),
            PIEZAS.len(),
            "el plan debe listar las 7 piezas"
        );
        let nombres: Vec<&str> = piezas
            .iter()
            .filter_map(|p| p.get("pieza").and_then(|v| v.as_str()))
            .collect();
        assert!(nombres.contains(&"so"));
        assert!(nombres.contains(&"modelo"));
        assert!(nombres.contains(&"puente_mcp"));
        assert!(nombres.contains(&"mitm_db"));
        assert!(nombres.contains(&"payload_frida"));
        assert!(nombres.contains(&"plan_hooks"));
        assert!(nombres.contains(&"sanear_grants"));
    }

    /// MEASURED (2026-12-01): the SAME key `piezas` had four different
    /// shapes depending on the action (`politica` in the GET, `modo` in
    /// `aplicar`, `activo` in `plan`, `accion` in the mode).  A client that
    /// read `politica` broke with the others.  Now it is ONE single shape.
    #[test]
    fn the_pieces_always_have_the_same_shape() {
        let est = estado();
        let lista = piezas_lista(&est);
        let plan_piezas = plan()
            .get("piezas")
            .and_then(|v| v.as_array())
            .cloned()
            .expect("plan");
        assert_eq!(lista.len(), plan_piezas.len());
        for (a, b) in lista.iter().zip(plan_piezas.iter()) {
            for campo in [
                "pieza",
                "titulo",
                "que",
                "politica",
                "clave",
                "modo",
                "restaurable",
                "estado",
                "detalle",
            ] {
                assert!(
                    a.get(campo).is_some(),
                    "a la pieza le falta «{campo}»: {}",
                    a
                );
                assert!(b.get(campo).is_some(), "el plan le falta «{campo}»: {}", b);
            }
        }
    }

    /// The state vocabulary is the one the UI knows (five).
    #[test]
    fn the_states_of_the_pieces_are_from_the_known_vocabulary() {
        let vocabulary = [
            "aplicado",
            "sin_aplicar",
            "omitido",
            "fallo",
            "se_aplica_en_el_ciclo",
        ];
        for p in piezas_lista(&estado()) {
            let e = p.get("estado").and_then(|v| v.as_str()).unwrap_or("");
            assert!(
                vocabulary.contains(&e),
                "estado desconocido «{e}» en la pieza {}",
                p.get("pieza").and_then(|v| v.as_str()).unwrap_or("?")
            );
        }
    }

    #[test]
    fn an_unknown_action_does_not_panic() {
        let v = dispatch(&json!({"accion": "inventada"}));
        assert_eq!(v.get("ok").and_then(|x| x.as_bool()), Some(false));
    }

    /// MEASURED (2026-12-01): the MODES are the "defaults" the boss asks for
    /// (poor granularity ⇒ a pack of values per piece).
    #[test]
    fn the_modes_carry_the_default_values() {
        let arr = modos().as_array().expect("modos").clone();
        assert_eq!(arr.len(), 3, "mínimo, equilibrado y completo");
        let de = |id: &str| {
            arr.iter()
                .find(|x| x.get("id").and_then(|v| v.as_str()) == Some(id))
                .cloned()
                .unwrap_or_else(|| panic!("falta el modo {id}"))
        };
        let minimo = de("minimo");
        let v = minimo.get("valores").expect("valores");
        assert_eq!(v.get("modo_so").and_then(|x| x.as_str()), Some("ninguno"));
        assert_eq!(v.get("mitm_db").and_then(|x| x.as_bool()), Some(false));
        assert_eq!(v.get("payload_frida").and_then(|x| x.as_bool()), Some(true));
        let completo = de("completo");
        let v = completo.get("valores").expect("valores");
        assert_eq!(v.get("modo_so").and_then(|x| x.as_str()), Some("falso"));
        assert_eq!(v.get("mitm_db").and_then(|x| x.as_bool()), Some(true));
        let equilibrado = de("equilibrado");
        let v = equilibrado.get("valores").expect("valores");
        assert_eq!(v.get("mitm_db").and_then(|x| x.as_bool()), Some(false));
    }

    /// Every piece carries the TWO things that used to go together: the
    /// policy (the UI switch) and the real state (what is on the phone).
    #[test]
    fn each_piece_has_policy_and_state() {
        let arr = piezas()
            .get("piezas")
            .and_then(|v| v.as_array())
            .cloned()
            .expect("piezas");
        assert!(arr.len() >= 7, "faltan piezas: {}", arr.len());
        for x in &arr {
            assert!(
                x.get("politica").and_then(|v| v.as_bool()).is_some(),
                "la pieza no dice su política: {}",
                x
            );
            assert!(
                x.get("estado").and_then(|v| v.as_str()).is_some(),
                "la pieza no dice su estado real: {}",
                x
            );
            assert!(x.get("titulo").and_then(|v| v.as_str()).is_some(), "{}", x);
            assert!(x.get("que").and_then(|v| v.as_str()).is_some(), "{}", x);
        }
        // The `.so` piece is governed by a MODE (not by a bool).
        let so = arr
            .iter()
            .find(|x| x.get("pieza").and_then(|v| v.as_str()) == Some("so"))
            .expect("la pieza del .so");
        assert!(so.get("modo").and_then(|v| v.as_str()).is_some(), "{}", so);
    }
}
