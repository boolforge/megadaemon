//! MegaDaemon — **instrumentación de Antigravity, automática y total**.
//!
//! EL PROBLEMA (medido el 2026-11-23, queja del usuario)
//! -------------------------------------------------------
//! "Cuando arranco Antigravity no noto nada": las piezas EXISTEN pero nadie
//! las aplica de forma automática:
//!
//! | pieza | módulo | qué hace |
//! |---|---|---|
//! | endpoint local en el `.so` | `antigravity_endpoint` | parchea la URL del proveedor para que el tráfico pase por MegaDaemon |
//! | `.so` **falso** (el daemon posee el original) | `antigravity_fake_so` | el original queda en el dir del daemon, fuera del alcance de la app |
//! | MegaDaemon como modelo | `antigravity_model` | lo registra por RPC (`JetboxWriteState`) y lo pone por defecto |
//! | MITM de la DB de conversaciones | `sqlite_mitm` | bind-mount: la app escribe en la copia, la original queda intacta |
//! | puente MCP | aquí | mete el token de sesión en la config de Antigravity (en **Rust**: el supervisor lo hacía con Python) |
//!
//! QUÉ HACE ESTE MÓDULO
//! ---------------------
//! Un único sitio que decide **qué se aplica**, lo aplica **en Rust** (sin
//! procesos extra: el supervisor lanzaba un Python por cada cambio de token ⇒
//! un proceso de más en un móvil que va justo), y lo **reporta** con
//! precisión (qué estaba aplicado, qué se ha aplicado ahora, qué ha fallado
//! y por qué).
//!
//! ES IDEMPOTENTE Y BARATO
//! -----------------------
//! Cada paso comprueba PRIMERO si ya está aplicado (hash/flag/fichero) ⇒ si
//! no hay nada que hacer no se toca nada.  Esto importa: el móvil va con
//! ~4 GB de RAM y la app de Antigravity puede estar en primer plano.
//!
//! LA POLÍTICA ESTÁ EN LA CONFIG
//! ------------------------------
//! `instrumentacion_agy` en `<state>/config.json` decide qué partes se
//! aplican (ver [`crate::config_efectiva`]).  Así el usuario decide, desde
//! la Web UI, quéDegree de instrumentación quiere.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Puerto local donde vive el gateway de MegaDaemon.
pub const PUERTO_GATEWAY: u16 = 9090;

/// Configuración de la instrumentación (leída de `config.json`).
fn cfg() -> Value {
    crate::config_efectiva::valor("instrumentacion_agy").unwrap_or_else(|| json!({}))
}

/// ¿Está activado un apartado? (por defecto, sí: el objetivo es que arranque solo).
fn on(clave: &str, defecto: bool) -> bool {
    crate::config_efectiva::bool_de(&format!("instrumentacion_agy.{clave}"), defecto)
}

/// ¿Está activo el modo del `.so`?  `falso` (el daemon posee el original),
/// `in situ` (parche en el sitio) o `ninguno`.
fn modo_so() -> String {
    crate::config_efectiva::string_de("instrumentacion_agy.modo_so", "falso")
}

/// Reinicia la app de Antigravity para que cargue el binario recién parcheado.
///
/// MEDIDO (2026-11-23): el language server se carga EN MEMORIA al arrancar
/// la app ⇒ aunque el daemon re-parche el `.so`, el LS que está corriendo
/// sigue con la URL vieja (y sus peticiones al gateway siguen con 403).
/// Sin este reinicio, la instrumentación «se aplica» pero no se usa.
///
/// Se hace con **cooldown** (5 min) para que un fallo del parche no se
/// convierta en un bucle de reinicios (el bucle de 1644 reinicios que
/// sufferse el movil en julio), y sólo si la app está en marcha.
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

/// Relanza el **language server** para que cargue el `.so` recién parcheado.
///
/// MEDIDO (2026-11-24, móvil): la app de Antigravity **re-extrae su
/// runtime en cada arranque** (`files/runtime/`), así que reiniciar la app
/// se come el parche del `.so` (medido: el sha volvió al original).  Pero el
/// LS **se relanza solo cuando muere**: medido — matando `libloader.so`, la
/// app lo vuelve a lanzar en ~1 s y el LS nuevo carga el `.so` YA PARCHEADO
/// (sus peticiones pasaron de 403 a 200 al gateway).
///
/// Por eso, tras re-parchear, se mata el LS (NO la app): la UI no se cae y
/// el modelo de MegaDaemon entra en vigor sin tocar al usuario.
///
/// Con **cooldown** de 2 min para que un bucle no mate el LS cada 60 s.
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

/// **Bias de carga** del `.so` en el proceso vivo del LS.
///
/// El módulo carga con `p_vaddr 0` ⇒ la dirección en runtime = bias + VA del
/// ELF (el bias sale de `/proc/<pid>/maps`).
pub fn bias_del_ls() -> u64 {
    let Some(pid) = pid_del_language_server() else {
        return 0;
    };
    let ruta = crate::antigravity_endpoint::ruta_ls()
        .to_string_lossy()
        .to_string();
    crate::antigravity_intercept::bias_del_proceso(pid as i32, &ruta).unwrap_or(0)
}

/// PID del proceso del language server (el que tiene el `.so` en memoria).
///
/// MEDIDO (2026-11-24): la cmdline es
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

/// Epoch (segundos) en que arrancó el proceso `pid`.
///
/// Se lee `starttime` de `/proc/<pid>/stat` (campo 22) y se convierte a
/// epoch con `btime` de `/proc/stat` y la frecuencia de reloj (100 Hz en
/// Android).  Sirve para saber si un proceso es más ANTIGUO que un
/// fichero: si el binario del LS se parcheó después de que el LS
/// arrancara, el LS tiene la versión VIEJA en memoria.
///
/// MEDIDO (2026-11-25, móvil): esto era el bug que bloqueaba el login de
/// Antigravity.  El `.so` estaba parcheado en disco, pero el LS llevaba
/// horas en marcha con el binario viejo ⇒ sus peticiones NO pasaban por el
/// shim ⇒ el NDJSON no tenía ni una línea desde las 12:53 y el login no
/// avanzaba.  Tras `kill -9` del LS, el shim empezó a registrar
/// `GET /v1internal/` → 200 (medido).
pub fn arranque_de_proceso(pid: &str) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // El nombre del proceso va entre paréntesis y puede contener espacios
    // y paréntesis: se parte por el ÚLTIMO ") ".
    let resto = stat.rsplit_once(") ")?.1;
    let campos: Vec<&str> = resto.split_whitespace().collect();
    // campos[0] es `state` (campo 3 del stat) ⇒ starttime (campo 22) es el
    // índice 22 - 3 = 19.
    let starttime: u64 = campos.get(19)?.parse().ok()?;
    const HZ: u64 = 100; // SC_CLK_TCK en Android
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

/// Relanza el language server si tiene el binario VIEJO en memoria.
///
/// MEDIDO (2026-11-25, móvil): el daemon sólo relanzaba el LS cuando el
/// `.so` se parcheaba EN ESE MOMENTO.  Como el parche ya estaba aplicado
/// (y la app re-extrae su runtime en cada arranque), el LS se quedaba con
/// la URL vieja en memoria para siempre ⇒ el shim no veía ni una petición
/// ⇒ **el login de Antigravity nunca avanzaba**.
///
/// Aquí el criterio es determinista y no depende de "acabar de parchar":
/// si el proceso del LS arrancó ANTES que el mtime del `.so` parcheado,
/// el LS tiene el binario viejo ⇒ se relanza (la app lo vuelve a
/// levantar).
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
    // El LS ya tiene el binario actual: no se toca nada.
    if mtime <= arranque {
        return None;
    }
    // Anti-bucle: como mucho una vez cada 2 minutos.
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

/// Ruta del fichero de estado de la instrumentación.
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

/// **Estado real** de cada pieza de la instrumentación.
///
/// Se calcula preguntando a los módulos (no a un caché): lo que se ve es lo
/// que hay, no lo que el daemon cree que dejó.
pub fn estado() -> Value {
    let endpoint = crate::antigravity_endpoint::estado();
    let falso = crate::antigravity_fake_so::estado();
    let modelo = crate::antigravity_model::integracion_estado();
    let mitm =
        crate::sqlite_mitm::estado_mitm().unwrap_or_else(|e| json!({"ok": false, "error": e}));

    // ¿Está la app de Antigravity corriendo?  (si no, no tiene sentido
    // instrumentarla todavía, pero tampoco es un error).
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
            // MEDIDO (2026-11-23): se leía "aplicado" del estado del
            // endpoint, pero `antigravity_endpoint::estado()` NO devuelve
            // ese campo (devuelve "endpoint.parcheado") ⇒ la UI pintaba
            // «sin aplicar» aunque el binario estuviera parcheado (medido:
            // parcheado=true y sha256_coincide_manifesto=true).
            // Ahora se leen los dos: el campo explícito y el anidado.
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
            // MEDIDO (2026-11-23): aquí se leía "activo", pero
            // `antigravity_fake_so::estado()` devuelve el campo
            // "falso_instalado" ⇒ la UI pintaba «.so sin aplicar» SIEMPRE,
            // aunque el binario de la app fuera el falso (sha256 medido:
            // a25b406f… en ambos).  Se leen los dos nombres.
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

/// Estado del puente MCP dentro de la configuración de Antigravity.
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

/// ¿Está el proceso de Antigravity vivo?
fn proceso_vivo(paquete: &str) -> bool {
    // MEDIDO (2026-11-23): esto usaba `ps -A -o args`, y el `ps` de
    // toybox (Android) NO tiene la columna `args` ⇒ salía sin ella ⇒ la
    // comprobación siempre daba false ⇒ el registro del modelo se quedaba
    // «aplazado» para siempre («Antigravity no esta en marcha» con la app
    // delante).
    //
    // Ahora, en orden de fiabilidad:
    //   1) `pidof` (lo trae toybox);
    //   2) `/proc/<pid>/cmdline` (root lo lee; y el nombre del proceso de
    //      una app de Android es el paquete);
    //   3) `ps` como último recurso (cualquier columna).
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

/// **Sincroniza el puente MCP** dentro de la configuración de Antigravity.
///
/// En **Rust** (el supervisor lo hacía con un Python por cada cambio de
/// token: un proceso de más en un móvil que va justo, y además tardaba).
///
/// * No bloquea la app: escribe el fichero y conserva sus permisos.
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
    // Si no hay ningun servidor apuntando al gateway, se registra uno: asi el
    // MCP de MegaDaemon queda disponible para Antigravity sin tocar la GUI.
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
        // MEDIDO (2026-11-23): el daemon escribe como root ⇒ el fichero
        // queda root-owned ⇒ la app no lo puede reescribir.  Se devuelve al
        // dueño de la app (y a su contexto SELinux).
        crate::antigravity_clone::devolver_al_dueno_de_la_app(Path::new(ruta));
    }
    Ok(json!({
        "ok": true,
        "cambios": cambios,
        "ruta": ruta,
        "servidores": total_servidores,
    }))
}

/// ¿Está MegaDaemon registrado como modelo en Antigravity?
///
/// MEDIDO (2026-11-23): se leía `registrado`, pero la clave real del estado
/// es `modelo_registrado.ok` ⇒ el modelo se daba SIEMPRE por pendiente y el
/// ciclo automático lo reintentaba cada minuto (y fallaba, porque la app no
/// está en marcha).
///
/// Devuelve `(registrado, puente_caido)`: si el puente está caído, no se
/// puede ni comprobar ni registrar ⇒ no es un fallo, es un APLAZAMIENTO.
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

/// **Revisión BARATA**: qué piezas NO están en su sitio.
///
/// Sólo mira metadatos y ficheros pequeños: nunca hashea el `.so` de 181 MB.
/// Es lo que hace el ciclo automático (cada minuto) sin coste.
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
        // Si el puente está caído (la app no está en marcha) no se puede
        // comprobar el registro: NO es una pieza que falte.
        if !registrado && !puente_caido {
            faltan.push("modelo".to_string());
        }
    }
    faltan
}

/// **Ciclo automático**: comprueba cada `intervalo_s` y re-instrumenta lo que
/// falte.
///
/// Éste es el motivo de que la instrumentación sea "automática y total": si
/// Antigravity restaura su `.so` (al reinstalarse, al actualizarse o al
/// detectar la manipulación), el daemon vuelve a poner el suyo sin que nadie
/// toque nada.  Es idempotente y barato: en el caso normal no hace nada.
pub fn bucle_automatico(puerto: u16) {
    let intervalo =
        crate::config_efectiva::u64_de("instrumentacion_agy.intervalo_s", 60).clamp(15, 3600);
    // MEDIDO (2026-11-24): el plan de hooks sólo se escribía cuando
    // `aplicar()` encontraba algo que hacer ⇒ si todo estaba en su sitio, el
    // payload se quedaba SIN plan.  Se escribe al arrancar (una vez): el
    // plan depende del `.so` (el pclntab), no del estado del resto.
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
        // MEDIDO (2026-11-25, movil): la bateria bajo al 14 % con el movil
        // descargando y el ciclo de instrumentacion cada 60 s.  Ese ciclo
        // comprueba metadatos y reaplica hooks: con la bateria en "seal" hay
        // que ALARGARLO, porque el trabajo discrecional es lo primero que
        // debe caer (la politica de energia ya define "seal" por debajo del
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
        // MEDIDO (2026-11-25): el LS puede llevar horas en marcha con el
        // binario VIEJO en memoria (el `.so` parcheado en disco, pero el
        // proceso arrancó antes del parche).  Entonces sus peticiones NO
        // pasan por el shim y el login de Antigravity no avanza.  Se
        // comprueba en cada ciclo, con el criterio determinista del mtime.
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
            // El detalle del fallo va al log: si no, el móvil dice «fallo» y
            // no se sabe por qué (medido el 2026-11-23).
            let detalle = match p.get("detalle") {
                Some(Value::String(s)) => s.clone(),
                Some(v) => v.to_string(),
                None => String::new(),
            };
            let detalle = detalle.chars().take(220).collect::<String>();
            // OJO: el sufijo va como argumento POSICIONAL: `{detalle}` en el
            // formato sin pasarlo es un error de compilacion (el CI lo
            // detectó: «argument never used»).
            let sufijo = if detalle.is_empty() {
                String::new()
            } else {
                format!(": {detalle}")
            };
            eprintln!("instrumentación AGY: {pieza} → {estado}{sufijo}");
        }
        // Evento en la bitácora: el bucle automático acaba de tocar algo
        // (sólo entra aquí si `revision_cheap()` encontró piezas faltantes).
        crate::devlog::append(
            "instrumentacion",
            serde_json::json!({
                "piezas": piezas,
                "motivo": faltan,
            }),
        );
    }
}

/// **Aplica** la instrumentación según la configuración.
///
/// Devuelve un informe por pieza: `aplicado` (lo estaba), `aplicado_ahora`
/// (lo se acaba de hacer), `omitido` (la config lo apaga) o `fallo` (con el
/// motivo).  Nunca se lanza: si una parte falla, las demás siguen.
pub fn aplicar(puerto: u16, confirmar: bool) -> Value {
    let mut informe = json!({ "ok": true, "piezas": [] });
    let mut piezas: Vec<Value> = Vec::new();

    // --- 1) el `.so` (falso o in situ) -------------------------------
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

    // --- 1b) El LS corre con el binario EN MEMORIA: si el `.so` se acaba
    // de parchar, la app tiene que reiniciarse para que lo cargue.
    if let Some(_p) = piezas.iter().find(|p| {
        p.get("pieza").and_then(|v| v.as_str()) == Some("so")
            && p.get("estado").and_then(|v| v.as_str()) == Some("aplicado_ahora")
    }) {
        // MEDIDO (2026-11-24): primero el LS (la app NO se reinicia: reextrae
        // su runtime y se comería el parche).  Si el LS no está en marcha
        // (la app está arrancando), no se hace nada: el siguiente ciclo del
        // bucle (60 s) lo finds y lo relanza.
        if let Some(r) = relanzar_ls_para_el_binario_nuevo() {
            piezas.push(json!({ "pieza": "ls", "estado": "relanzado", "detalle": r }));
        } else if let Some(r) = reiniciar_app_para_el_binario_nuevo() {
            piezas.push(json!({ "pieza": "app", "estado": "reiniciada", "detalle": r }));
        }
    }

    // --- 2) MegaDaemon como modelo -----------------------------------
    if on("modelo", true) {
        let (_, puente_caido) = estado_modelo();
        if puente_caido || !proceso_vivo("com.agy") {
            // La app no esta en marcha: el registro se hace por RPC contra
            // su language server, asi que se APLAZA (no es un fallo: el
            // ciclo automatico lo hara cuando arranque).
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

    // --- 3) puente MCP ------------------------------------------------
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

    // --- 4) MITM de la DB de conversaciones ---------------------------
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
                // MEDIDO (2026-11-30): el helper devuelve `montaje` como
                // CADENA (el comando `mount -o bind ...`) y el booleano en
                // `ya_montado`.  El código pedía `montaje.montaje` => nunca
                // encontraba nada => la pieza salía SIEMPRE como
                // "aplicado_ahora", y la UI perdía el dato de idempotencia.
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

    // --- 4b) El payload de frida-gum va EMBEBIDO en el daemon: se instala
    // solo (sin red, sin Release).  MEDIDO (2026-11-24): antes era un
    // crate aislado con su propio build y el movil lo bajaba de un Release
    // aparte ⇒ si ese job fallaba, el movil se quedaba sin instrumentación.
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

    // --- 5) Los grants de permisos: el LS sólo acepta `command(...)` y
    // `n(...)`.  Cualquier otra forma la rechaza y **la app la pinta en la
    // UI** (el "muro de texto").  Se sanean en cuanto aparecen.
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

    // --- 6) El plan de hooks (lo que lee el payload de frida-gum) ------
    // El `.so` acaba de cambiar ⇒ sus direcciones pueden haber cambiado:
    // el plan se re-resuelve con el pclntab y se reescribe (el payload lo
    // lee de `/data/local/tmp/megadaemon/hooks-plan.txt`).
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

    // MEDIDO (2026-12-01): the pieces are normalized to the CANONICAL shape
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
    // MEDIDO (2026-12-01): the UI is told at once (SSE) instead of waiting
    // for the next poll to find out what happened.
    crate::eventos::publicar("estado", &crate::webui::instrumentacion_view());
    informe
}

// ===========================================================================
// GRANULARIDAD, MODOS Y CONFIGURACIÓN (2026-12-01)
// ===========================================================================
//
// QUEJA DEL JEFE: *"la gui web de Antigravity es inestable, las funciones no
// se desactivan ni activan bien. mala granularidad, modos predeterminados,
// eficacia al activar y desactivar, mayor configurabilidad y datos por
// defecto"*.
//
// EL PROBLEMA MEDIDO: la UI tenía dos botones ("Aplicar" y "Restaurar") que
// actuaban sobre TODO.  Con eso:
//   * no se podía apagar UNA pieza sin tocar las demás,
//   * "Restaurar" deshacía el `.so` y el MITM pero NO la política (la
//     config), así que el siguiente ciclo automático volvía a aplicarlo
//     ⇒ "desactivar" no desactivaba,
//   * lo que se veía era el estado de la última aplicación, no el de ahora.
//
// AQUÍ CADA PIEZA LLEVA DOS DATOS QUE ANTES IBAN JUNTOS:
//   * la POLÍTICA: lo que dice la config (¿se quiere esta pieza?),
//   * el ESTADO REAL: ¿está aplicada ahora en el móvil?
// Y [`conmutar`] cambia UNA pieza y persiste la política, de modo que el
// ciclo automático la respeta (eso es lo que faltaba).

/// Una pieza de la instrumentación (un interruptor en la UI).
struct Pieza {
    id: &'static str,
    titulo: &'static str,
    que: &'static str,
    /// La clave de la config que la gobierna.
    clave: &'static str,
    /// El valor por defecto (sólo para las de tipo bool).
    defecto: bool,
    /// Si la política de esta pieza es el MODO del `.so` (string) y no un bool.
    es_modo: bool,
    /// ¿Se puede DESHACER?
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

/// El estado REAL de una pieza (no la política): qué hay ahora en el móvil.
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

/// La lista de piezas con su política y su estado real (la tabla de la UI).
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

/// Sólo la lista de piezas (para pegarla al estado sin repetirlo).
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
/// MEDIDO (2026-12-01): the same key `piezas` had THREE different shapes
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
/// MEDIDO (2026-12-01): `aplicar()` reported states the UI did not know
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

/// Los MODOS: los "datos por defecto" que pide el jefe (paquetes de valores).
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

/// Los knobs (lo que se puede afinar) con sus valores por defecto.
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

/// Guarda los knobs (validando contra el esquema).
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

/// Aplica (o restaura) UNA pieza, y persiste la política.
pub fn conmutar(pieza: &str, activar: bool, puerto: u16, confirmar: bool) -> Value {
    let Some(p) = PIEZAS.iter().find(|p| p.id == pieza) else {
        return json!({"ok": false, "error": "pieza_desconocida",
                     "motivo": format!("no hay ninguna pieza «{pieza}»")});
    };
    // 1) La POLÍTICA (persiste ⇒ el ciclo automático la respeta).
    let clave = p.clave.rsplit('.').next().unwrap_or(p.clave);
    let cambios = if p.es_modo {
        json!({"instrumentacion_agy": {"modo_so": if activar { "falso" } else { "ninguno" }}})
    } else {
        json!({"instrumentacion_agy": {clave: activar}})
    };
    if let Err(e) = crate::config_efectiva::escribir(&cambios) {
        return json!({"ok": false, "error": "no_se_pudo_guardar_la_config", "motivo": e});
    }
    // 2) El efecto: SÓLO esa pieza.
    let r = aplicar_pieza(p.id, activar, puerto, confirmar);
    let est = estado();
    guardar_estado(&est);
    // MEDIDO (2026-12-01): the UI is told at once (SSE), so the switch does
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

/// El efecto de UNA pieza (sin tocar las demás).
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

/// Aplica un MODO (un paquete de valores por defecto) y ejecuta lo que cambia.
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
    // La política del modo (todo de golpe).
    let cambios = json!({"instrumentacion_agy": valores});
    if let Err(e) = crate::config_efectiva::escribir(&cambios) {
        return json!({"ok": false, "error": "no_se_pudo_guardar_la_config", "motivo": e});
    }
    // Y sólo lo que ha CAMBIADO (eficacia: no se toca lo que ya está bien).
    //
    // MEDIDO (2026-12-01): the report used a FOURTH shape for `piezas`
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
    // MEDIDO (2026-12-01): the UI is told at once (SSE).
    crate::eventos::publicar("estado", &crate::webui::instrumentacion_view());
    json!({
        "ok": true,
        "modo": nombre,
        "titulo": modo.get("titulo").cloned().unwrap_or(Value::Null),
        "piezas": ejecutadas,
        "estado": est,
    })
}

/// **Plan**: qué se haría, sin hacerlo (para la UI: "qué va a pasar").
pub fn plan() -> Value {
    // MEDIDO (2026-12-01): the plan used to list only 4 pieces (there are 7)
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

/// Definición de las tools MCP de la instrumentación.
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

/// Despacho de la tool MCP.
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
    fn el_arranque_de_un_proceso_se_calcula_en_epoch() {
        // El proceso actual existe en Linux: su arranque debe ser un epoch
        // plausible (mismo orden de magnitud que ahora).
        let pid = std::process::id().to_string();
        let a = arranque_de_proceso(&pid).expect("arranque del proceso actual");
        let ahora = crate::webui::now_epoch() as u64;
        assert!(
            a <= ahora && ahora - a < 86_400,
            "arranque {a} fuera de rango (ahora {ahora})"
        );
    }

    #[test]
    fn el_arranque_de_un_pid_inexistente_es_none() {
        assert!(arranque_de_proceso("999999999").is_none());
    }

    #[test]
    fn el_estado_no_rompe_sin_antigravity() {
        // En el PC no hay Antigravity: el estado debe seguir siendo JSON
        // valido (es lo que la UI pinta).
        let e = estado();
        assert_eq!(e.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert!(e.get("piezas").is_none()); // el estado no tiene piezas
        assert!(e.get("config").is_some());
    }

    #[test]
    fn el_plan_lista_las_cuatro_piezas() {
        let p = plan();
        let piezas = p.get("piezas").and_then(|v| v.as_array()).unwrap();
        // MEDIDO (2026-12-01): el plan listaba 4 piezas de las 7 que existen.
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

    /// MEDIDO (2026-12-01): la MISMA clave `piezas` tenía cuatro formas
    /// distintas según la acción (`politica` en el GET, `modo` en `aplicar`,
    /// `activo` en `plan`, `accion` en el modo).  Un cliente que leyera
    /// `politica` se rompía con las demás.  Ahora es UNA sola forma.
    #[test]
    fn las_piezas_tienen_siempre_la_misma_forma() {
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

    /// El vocabulario de estados es el que la UI conoce (cinco).
    #[test]
    fn los_estados_de_las_piezas_son_del_vocabulario_conocido() {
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
    fn una_accion_desconocida_no_panica() {
        let v = dispatch(&json!({"accion": "inventada"}));
        assert_eq!(v.get("ok").and_then(|x| x.as_bool()), Some(false));
    }

    /// MEDIDO (2026-12-01): los MODOS son los "datos por defecto" que pide el
    /// jefe (mala granularidad ⇒ un paquete de valores por pieza).
    #[test]
    fn los_modos_traen_los_valores_por_defecto() {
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

    /// Cada pieza lleva las DOS cosas que antes iban juntas: la política (el
    /// interruptor de la UI) y el estado real (lo que hay en el móvil).
    #[test]
    fn cada_pieza_tiene_politica_y_estado() {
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
        // La pieza del .so se gobierna con un MODO (no con un bool).
        let so = arr
            .iter()
            .find(|x| x.get("pieza").and_then(|v| v.as_str()) == Some("so"))
            .expect("la pieza del .so");
        assert!(so.get("modo").and_then(|v| v.as_str()).is_some(), "{}", so);
    }
}
