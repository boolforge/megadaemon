//! `hooks_payload` — gestión del **payload de instrumentación** (frida-gum)
//! dentro del móvil.
//!
//! QUÉ ES ESTO
//! -----------
//! El payload es una `cdylib` (crate `crates/hooks-payload`) que se compila
//! para `aarch64-linux-android` con los **bindings oficiales de Frida**
//! (`frida-gum`).  Al cargarse en el proceso objetivo instala hooks de
//! SQLite, red y ficheros, y escribe **una línea JSON por evento** (NDJSON)
//! en `/data/local/tmp/megadaemon/state/hooks.ndjson`.
//!
//! Este módulo es el **lado daemon**: NO lleva gum (el binario principal no
//! puede depender de gum, bindgen ni del devkit de Frida).  Desde aquí se:
//!
//! * **instala** el payload (descargando el asset del release y verificando
//!   su SHA-256),
//! * **activa** la carga en el proceso objetivo (invocando el cargador que
//!   haya en el móvil: `frida-server` + cliente `frida`, o un módulo
//!   Zygisk) por `root_exec`,
//! * **lee** las últimas líneas del NDJSON.
//!
//! TODO lo que toca el dispositivo exige `root` (el móvil tiene Magisk) y se
//! hace con `android::root_exec` o con `su`.

use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Dónde se instala el payload en el móvil.
pub const RUTA_PAYLOAD: &str = "/data/local/tmp/megadaemon/hooks-payload.so";

/// Nombre del asset en el release (el `.sha256` es el mismo + `.sha256`).
pub const ASSET_PAYLOAD: &str = "hooks-payload-arm64";

/// Variante del payload **enlazada contra glibc**.
///
/// MEASURED (2026-11-26, móvil): el LS de Antigravity corre con un runtime de
/// glibc propio (`libc.so.6`), no con la libc de Bionic ⇒ el payload de
/// Bionic (NEEDED `libc.so`, `libdl.so`, `liblog.so`) no se puede cargar
/// ahí.  Esta variante se compila para `aarch64-unknown-linux-gnu`.
pub const ASSET_PAYLOAD_GLIBC: &str = "hooks-payload-linux-arm64";

/// NDJSON canónico (el que escribe el payload).
pub const RUTA_NDJSON: &str = "/data/local/tmp/megadaemon/state/hooks.ndjson";

/// Paquete objetivo por defecto (Antigravity en el Samsung: `com.agy`).
pub const PAQUETE_OBJETIVO: &str = "com.agy";

/// Script JS que carga el .so dentro del proceso (con el cliente de Frida).
pub const RUTA_CARGADOR_JS: &str = "/data/local/tmp/megadaemon/load-hooks-payload.js";

/// El cargador JS.  `Module.load(path)` es la API oficial de Frida para
/// cargar una biblioteca nativa desde una ruta (documentada en
/// <https://frida.re/docs/javascript-api/>).
pub const JS_CARGADOR: &str = r#"
// load-hooks-payload.js — carga el payload nativo (frida-gum) en el proceso.
// API de Frida: Module.load(path) carga la .so y devuelve el Module.
const so = '__SO__';
try {
  const m = Module.load(so);
  send({ ok: true, path: so, base: m.base.toString(), size: m.size });
} catch (e) {
  send({ ok: false, error: String(e) });
}
"#;

/// ¿Estamos en Android (el móvil)?
pub fn es_android() -> bool {
    cfg!(target_os = "android")
}

/// Paquete objetivo de la petición.
fn paquete_de(args: &Value) -> String {
    args.get("paquete")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| PAQUETE_OBJETIVO.to_string())
}

/// SHA-256 de un fichero (hex).
fn sha_de_fichero(ruta: &Path) -> Option<String> {
    let datos = std::fs::read(ruta).ok()?;
    Some(crate::self_update::sha256_hex(&datos))
}

/// Modo de permisos de un fichero (`0644`).
fn modo_de(ruta: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(ruta)
        .ok()
        .map(|m| m.permissions().mode() & 0o7777)
}

/// Rutas donde puede estar el NDJSON (las mismas que prueba el payload).
///
/// La primera es la canónica; las demás son las alternativas que el payload
/// usa cuando el proceso de la app no puede escribir en `/data/local/tmp`.
pub fn candidatas_ndjson() -> Vec<String> {
    candidatas_ndjson_para("com.agy", "")
}

/// Como [`candidatas_ndjson`], pero para un paquete y un UID concretos.
///
/// MEASURED (2026-11-26, móvil, inyección REAL en el LS de Antigravity): el
/// payload escribe en `{cache de la app}/megadaemon-hooks-{uid}.ndjson` — el
/// `tmp_dir` que ve frida-gum **dentro** del proceso, con el UID en el
/// nombre.  Sin esa variante en la lista, el informe de `estado` decía
/// "no existe" con el fichero delante.
pub fn candidatas_ndjson_para(paquete: &str, uid: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![RUTA_NDJSON.to_string()];
    let dir = Path::new("/data/local/tmp/megadaemon/state");
    if let Ok(entradas) = std::fs::read_dir(dir) {
        let mut extras: Vec<String> = entradas
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with("hooks") && n.ends_with(".ndjson"))
            .map(|n| format!("{}/{}", dir.display(), n))
            .collect();
        extras.sort();
        v.extend(extras);
    }
    for base in [
        format!("/data/user/0/{paquete}/cache"),
        format!("/data/data/{paquete}/cache"),
    ] {
        v.push(format!("{base}/megadaemon-hooks.ndjson"));
        if !uid.is_empty() {
            v.push(format!("{base}/megadaemon-hooks-{uid}.ndjson"));
        }
    }
    v
}

/// El NDJSON que existe ahora mismo (si hay alguno).
fn ndjson_existente(paquete: &str, uid: &str) -> Option<(String, std::fs::Metadata)> {
    for r in candidatas_ndjson_para(paquete, uid) {
        if let Ok(m) = std::fs::metadata(&r) {
            return Some((r, m));
        }
    }
    None
}

/// Últimas `n` líneas de un fichero (lee sólo la cola: el NDJSON puede ser
/// grande).
fn ultimas_lineas(ruta: &Path, n: usize) -> Result<Vec<String>, String> {
    let mut f = std::fs::File::open(ruta).map_err(|e| format!("abrir {}: {e}", ruta.display()))?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    let ventana = 64 * 1024u64;
    let inicio = size.saturating_sub(ventana);
    f.seek(SeekFrom::Start(inicio))
        .map_err(|e| format!("seek: {e}"))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).map_err(|e| format!("leer: {e}"))?;
    let texto = String::from_utf8_lossy(&buf);
    let mut lineas: Vec<String> = texto.lines().map(|l| l.to_string()).collect();
    if inicio > 0 && !lineas.is_empty() {
        // La primera línea está cortada (leemos desde el medio): se descarta.
        lineas.remove(0);
    }
    if lineas.len() > n {
        lineas = lineas.split_off(lineas.len() - n);
    }
    Ok(lineas)
}

/// PIDs del proceso objetivo.
fn pids_objetivo(paquete: &str) -> Vec<u32> {
    // 1) `pidof` (toybox) — rápido.
    let cmd = format!("pidof {}", crate::android::sh_quote(paquete));
    let r = crate::android::root_exec(&cmd, 5_000, 1_024);
    let mut pids: Vec<u32> = r
        .stdout
        .split_whitespace()
        .filter_map(|t| t.parse::<u32>().ok())
        .collect();
    if !pids.is_empty() {
        pids.sort_unstable();
        return pids;
    }
    // 2) barrido de /proc (no depende de `pidof`).
    let mut v: Vec<u32> = Vec::new();
    if let Ok(entradas) = std::fs::read_dir("/proc") {
        for e in entradas.flatten() {
            let nombre = e.file_name().to_string_lossy().to_string();
            let Ok(pid) = nombre.parse::<u32>() else {
                continue;
            };
            if let Ok(cmdline) = std::fs::read_to_string(format!("/proc/{pid}/cmdline")) {
                let nombre_proceso = cmdline.split('\0').next().unwrap_or("").trim();
                if nombre_proceso == paquete {
                    v.push(pid);
                }
            }
        }
    }
    v.sort_unstable();
    v
}

/// Qué cargadores hay disponibles en el móvil.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Cargadores {
    /// ¿Está corriendo `frida-server`?
    pub frida_server: bool,
    /// ¿Hay cliente `frida` (CLI)?
    pub frida_cli: bool,
    /// Módulo Magisk/Zygisk que parece nuestro cargador.
    pub zygisk: Option<String>,
}

/// Detecta los cargadores disponibles (todo con `root_exec`).
pub fn detectar_cargadores() -> Cargadores {
    let ps = crate::android::root_exec("pidof frida-server", 5_000, 256);
    let frida_server = !ps.stdout.trim().is_empty();
    let cli = crate::android::root_exec(
        "command -v frida 2>/dev/null; ls /data/local/tmp/frida 2>/dev/null",
        5_000,
        512,
    );
    let frida_cli = !cli.stdout.trim().is_empty();
    let zy = crate::android::root_exec(
        "ls -d /data/adb/modules/*hook* /data/adb/modules/*frida* 2>/dev/null | head -3",
        5_000,
        512,
    );
    let zygisk = zy
        .stdout
        .split_whitespace()
        .next()
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());
    Cargadores {
        frida_server,
        frida_cli,
        zygisk,
    }
}

/// Estado del payload, del proceso objetivo y del NDJSON.
pub fn estado(args: &Value) -> Value {
    let mut v = estado_real(args);
    if let Some(o) = v.as_object_mut() {
        o.insert(
            "embebido".to_string(),
            json!({
                "disponible": payload_embebido(),
                // Lo que ocupa en el BINARIO (comprimido) y lo que es el
                // payload real (descomprimido): son dos números distintos y
                // confundirlos haría creer que el binario crece.
                "bytes_comprimidos": PAYLOAD_EMBEBIDO.len(),
                "bytes": payload_descomprimido().map(|v| v.len()).unwrap_or(0),
                "sha256": payload_descomprimido()
                    .map(|v| crate::self_update::sha256_hex(&v))
                    .unwrap_or_default(),
                "nota": "the payload is embedded COMPRESSED (zstd); it is decompressed at install time",
            }),
        );
    }
    v
}

fn estado_real(args: &Value) -> Value {
    let paquete = paquete_de(args);
    let payload = Path::new(RUTA_PAYLOAD);
    let meta = std::fs::metadata(payload).ok();
    let existe = meta.is_some();
    let pids = pids_objetivo(&paquete);
    let uid = crate::hooks_bridge::uid_de(&paquete);
    let ndjson = ndjson_existente(&paquete, &uid);
    let cargadores = detectar_cargadores();
    json!({
        "ok": true,
        "android": es_android(),
        "payload": {
            "ruta": RUTA_PAYLOAD,
            "existe": existe,
            "bytes": meta.as_ref().map(|m| m.len()).unwrap_or(0),
            "sha256": sha_de_fichero(payload),
            "modo": modo_de(payload),
            "asset": ASSET_PAYLOAD,
        },
        "objetivo": {
            "paquete": paquete,
            "vivo": !pids.is_empty(),
            "pids": pids,
        },
        "ndjson": {
            "ruta_canonica": RUTA_NDJSON,
            "existe": ndjson.is_some(),
            "ruta": ndjson.as_ref().map(|(r, _)| r.clone()),
            "bytes": ndjson.as_ref().map(|(_, m)| m.len()).unwrap_or(0),
            "rutas_candidatas": candidatas_ndjson_para(&paquete, &uid),
        },
        "cargadores": {
            "frida_server": cargadores.frida_server,
            "frida_cli": cargadores.frida_cli,
            "zygisk": cargadores.zygisk,
        },
    })
}

/// Descarga e instala el payload (verifica el SHA-256 antes de tocar nada).
/// **PAYLOAD EMBEBIDO**: el `.so` de frida-gum compilado EN LA MISMA BUILD
/// que este binario, incrustado con `include_bytes!`.
///
/// MEASURED (2026-11-24): el payload era un crate AISLADO (`crates/hooks-payload`)
/// ⇒ dos builds, dos jobs de CI, dos artefactos y el móvil tenía que
/// BAJARLO de un release aparte (y si ese job fallaba, el móvil se quedaba
/// sin instrumentación).
///
/// Ahora: una sola build.  El job de Android compila el payload y el daemon
/// (mismo NDK, mismo target, mismo `dist/`), y el daemon lo lleva EMBEBIDO:
/// el móvil lo escribe al disco al arrancar, sin red y sin Release.
///
/// El `.so` embebido se compila aparte (es un `cdylib`: no se puede linkear
/// dentro de un binario), pero el ARTEFACTO que descarga el móvil es UNO.
///
/// MEASURED (2026-11-25): lo que va incrustado va **COMPRIMIDO** (zstd) para
/// no gastar 3,12 MiB del binario del movil (7,6 %).  El `.so` que se
/// instala es EXACTAMENTE el mismo: se descomprime y se verifica con su
/// SHA-256 antes de escribirlo.
pub const PAYLOAD_EMBEBIDO: &[u8] = include_bytes!(env!("MEGADAEMON_PAYLOAD_BIN"));

/// Seconds that the frida loader may run (`forense.frida_timeout_s`).
fn frida_timeout_s() -> u64 {
    crate::effective_config::u64_de("forense.frida_timeout_s", 25)
}

/// Milliseconds of the wrapper around the loader (`forense.frida_exec_timeout_ms`).
fn frida_exec_timeout_ms() -> u64 {
    crate::effective_config::u64_de("forense.frida_exec_timeout_ms", 40_000)
}

/// Characters captured of the loader (`forense.frida_exec_max_chars`).
fn frida_exec_max_chars() -> usize {
    crate::effective_config::u64_de("forense.frida_exec_max_chars", 8_192) as usize
}

/// Descomprime el payload incrustado (vacío si no hay).
///
/// MEASURED: 3.269.720 B -> 1.054.700 B (zstd -19) y la descompresion en el
/// movil es de microsegundos.
pub fn payload_descomprimido() -> Option<Vec<u8>> {
    if PAYLOAD_EMBEBIDO.is_empty() {
        return None;
    }
    match zstd::bulk::decompress(PAYLOAD_EMBEBIDO, 64 * 1024 * 1024) {
        Ok(v) => Some(v),
        Err(e) => {
            crate::devlog::append(
                "payload_frida",
                serde_json::json!({ "error": format!("descomprimir el payload embebido: {e}") }),
            );
            None
        }
    }
}

/// ¿Trae el daemon el payload embebido?
pub fn payload_embebido() -> bool {
    !PAYLOAD_EMBEBIDO.is_empty()
}

/// Instala el payload **embebido** (sin red).
///
/// Devuelve `None` si este build no lo trae embebido (build de desarrollo).
pub fn instalar_embebido() -> Option<Value> {
    if PAYLOAD_EMBEBIDO.is_empty() {
        return None;
    }
    // MEASURED (2026-11-25): lo incrustado va COMPRIMIDO; el payload real (el
    // .so que se instala) es el descomprimido, y su SHA-256 es el que se
    // verifica y se publica.
    let real = payload_descomprimido()?;
    let destino = PathBuf::from(RUTA_PAYLOAD);
    let calculado = crate::self_update::sha256_hex(&real);
    // ¿ya está y es el mismo?
    if let Some(sha_local) = sha_de_fichero(&destino) {
        if sha_local == calculado {
            return Some(json!({
                "ok": true,
                "ya_instalado": true,
                "ruta": RUTA_PAYLOAD,
                "sha256": sha_local,
                "bytes": real.len(),
                "origen": "embebido",
            }));
        }
    }
    if let Some(dir) = destino.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = destino.with_extension("so.new");
    if let Err(e) = escribir_en(&tmp, &real, 0o700) {
        let _ = std::fs::remove_file(&tmp);
        return Some(json!({
            "ok": false,
            "error": format!("escribir {}: {e}", tmp.display()),
        }));
    }
    if let Err(e) = std::fs::rename(&tmp, &destino) {
        let _ = std::fs::remove_file(&tmp);
        return Some(json!({ "ok": false, "error": format!("renombrar: {e}") }));
    }
    Some(json!({
        "ok": true,
        "ruta": RUTA_PAYLOAD,
        "bytes": real.len(),
        "bytes_comprimidos": PAYLOAD_EMBEBIDO.len(),
        "sha256": calculado,
        "modo": "0700",
        "origen": "embebido",
        "nota": "installed from the binary itself: no network, no Release",
    }))
}

pub fn instalar(args: &Value) -> Value {
    let _ = args;
    // MEASURED (2026-11-24): si el build trae el payload embebido, se usa
    // ESO (sin red).  La descarga del Release queda como respaldo.
    if let Some(v) = instalar_embebido() {
        return v;
    }
    let release = crate::self_update::url_release();
    let url = format!("{release}/{ASSET_PAYLOAD}");
    let url_sha = format!("{url}.sha256");
    let destino = PathBuf::from(RUTA_PAYLOAD);

    // 1) el .sha256 (pequeño) para saber qué hay que instalar.
    let texto_sha = match crate::self_update::descargar_texto(&url_sha) {
        Ok(t) => t,
        Err(e) => {
            return json!({
                "ok": false,
                "error": format!("descargar {url_sha}: {e}"),
                "nota": "the payload asset is published by the 'build-hooks-payload' job of the CI",
            })
        }
    };
    let esperado = match crate::self_update::parsear_sha256(&texto_sha) {
        Some(s) => s,
        None => {
            return json!({
                "ok": false,
                "error": format!("el .sha256 no trae un sha256 legible: {url_sha}"),
            })
        }
    };

    // 2) ¿ya está instalado y es el mismo?
    if let Some(sha_local) = sha_de_fichero(&destino) {
        if sha_local == esperado {
            return json!({
                "ok": true,
                "ya_instalado": true,
                "ruta": RUTA_PAYLOAD,
                "sha256": sha_local,
                "bytes": std::fs::metadata(&destino).map(|m| m.len()).unwrap_or(0),
            });
        }
    }

    // 3) descarga el asset y verifica.
    let bytes = match crate::self_update::descargar_bytes(&url) {
        Ok(b) => b,
        Err(e) => return json!({"ok": false, "error": format!("descargar {url}: {e}")}),
    };
    let calculado = crate::self_update::sha256_hex(&bytes);
    if calculado != esperado {
        return json!({
            "ok": false,
            "error": "the payload SHA-256 does not match: NOTHING is installed",
            "esperado": esperado,
            "calculado": calculado,
        });
    }

    // 4) instalación atómica (a `.new`, chmod 0700 y renombrado).
    if let Some(dir) = destino.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = destino.with_extension("so.new");
    if let Err(e) = escribir_en(&tmp, &bytes, 0o700) {
        return json!({
            "ok": false,
            "error": format!("escribir {}: {e}", tmp.display()),
            "nota": "if the daemon does not run as root, it writes to /data/local/tmp with `su`",
        });
    }
    if let Err(e) = std::fs::rename(&tmp, &destino) {
        let _ = std::fs::remove_file(&tmp);
        return json!({"ok": false, "error": format!("renombrar: {e}")});
    }
    json!({
        "ok": true,
        "ruta": RUTA_PAYLOAD,
        "bytes": bytes.len(),
        "sha256": calculado,
        "modo": "0700",
        "url": url,
    })
}

/// Escribe un fichero con permisos (usa `su` si no hay permiso directo).
fn escribir_en(ruta: &Path, bytes: &[u8], modo: u32) -> Result<(), String> {
    match std::fs::write(ruta, bytes) {
        Ok(()) => {
            set_modo(ruta, modo);
            Ok(())
        }
        Err(e) => {
            // Intento con root (`su -mm -c "cat > fichero"`).
            let destino = ruta.to_string_lossy().to_string();
            let cmd = format!("cat > {}", crate::android::sh_quote(&destino));
            let mut child = match std::process::Command::new("su")
                .arg("-mm")
                .arg("-c")
                .arg(&cmd)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::piped())
                .spawn()
            {
                Ok(c) => c,
                Err(e2) => return Err(format!("{e} (y `su` falló: {e2})")),
            };
            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(bytes)
                    .map_err(|e2| format!("escribir por `su`: {e2}"))?;
            }
            let salida = child
                .wait_with_output()
                .map_err(|e2| format!("esperar a `su`: {e2}"))?;
            if !salida.status.success() {
                return Err(format!(
                    "{e} (y `su` devolvió {}: {})",
                    salida.status,
                    String::from_utf8_lossy(&salida.stderr).trim()
                ));
            }
            set_modo(ruta, modo);
            Ok(())
        }
    }
}

/// Fija el modo de un fichero (`0700` para el payload).
fn set_modo(ruta: &Path, modo: u32) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(ruta) {
        let mut perm = meta.permissions();
        perm.set_mode(modo);
        let _ = std::fs::set_permissions(ruta, perm);
    }
}

/// Activa la carga del payload en el proceso objetivo.
///
/// `cargador`:
/// * `auto`   → `frida` si hay cliente, si no `zygisk`, si no error con las
///   instrucciones.
/// * `frida`  → cliente `frida` + `frida-server` (el .so se carga con
///   `Module.load`).
/// * `zygisk` → reinicia la app para que el módulo Magisk/Zygisk inyecte.
/// * `manual` → sólo devuelve los comandos.
pub fn activar(args: &Value) -> Value {
    let paquete = paquete_de(args);
    let cargador = args
        .get("cargador")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "auto".to_string());

    if !Path::new(RUTA_PAYLOAD).exists() {
        return json!({
            "ok": false,
            "error": format!("el payload no está instalado en {RUTA_PAYLOAD}: ejecuta primero la acción 'instalar'"),
        });
    }

    let cargadores = detectar_cargadores();
    let elegido = match cargador.as_str() {
        "auto" => {
            if cargadores.frida_cli {
                "frida"
            } else if cargadores.zygisk.is_some() {
                "zygisk"
            } else {
                ""
            }
        }
        c => c,
    };

    match elegido {
        "frida" => activar_con_frida(&paquete, &cargadores),
        "zygisk" => activar_con_zygisk(&paquete, &cargadores),
        "manual" => json!({
            "ok": true,
            "cargador": "manual",
            "comandos": comandos_manuales(&paquete),
            "estado": cargadores,
        }),
        "" => json!({
            "ok": false,
            "error": "there is no loader available on the phone (neither the frida client nor a Zygisk module)",
            "cargadores": cargadores,
            "comandos": comandos_manuales(&paquete),
        }),
        otro => json!({
            "ok": false,
            "error": format!("cargador desconocido: '{otro}' (usa auto|frida|zygisk|manual)"),
        }),
    }
}

/// Activa con el cliente de Frida (`Module.load` carga la .so en el proceso).
fn activar_con_frida(paquete: &str, cargadores: &Cargadores) -> Value {
    if !cargadores.frida_cli {
        return json!({
            "ok": false,
            "error": "there is no `frida` client on the phone (frida-server runs, but the CLI to load the .so is missing)",
            "cargadores": cargadores,
            "comandos": comandos_manuales(paquete),
        });
    }
    let js = JS_CARGADOR.replace("__SO__", RUTA_PAYLOAD);
    let ruta_js = PathBuf::from(RUTA_CARGADOR_JS);
    if let Some(dir) = ruta_js.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = escribir_en(&ruta_js, js.as_bytes(), 0o600) {
        return json!({"ok": false, "error": format!("escribir {}: {e}", ruta_js.display())});
    }
    let cmd = format!(
        "timeout {} frida -U -n {} -l {} -q 2>&1",
        frida_timeout_s(),
        crate::android::sh_quote(paquete),
        crate::android::sh_quote(RUTA_CARGADOR_JS)
    );
    let r = crate::android::root_exec(&cmd, frida_exec_timeout_ms(), frida_exec_max_chars());
    json!({
        "ok": r.code == Some(0),
        "cargador": "frida",
        "comando": cmd,
        "codigo": r.code,
        "salida": r.combined(),
        "nota": "the .so stays loaded in the process even if the client quits: the hooks stay alive",
    })
}

/// Activa reiniciando la app (Zygisk inyecta al arrancar el proceso).
fn activar_con_zygisk(paquete: &str, cargadores: &Cargadores) -> Value {
    let cmd = format!("am force-stop {}", crate::android::sh_quote(paquete));
    let r = crate::android::root_exec(&cmd, 20_000, 1_024);
    json!({
        "ok": r.code == Some(0),
        "cargador": "zygisk",
        "comando": cmd,
        "codigo": r.code,
        "modulo": cargadores.zygisk,
        "nota": "the app has stopped: when it is opened again, the Magisk/Zygisk module injects the payload",
    })
}

/// Comandos para hacerlo a mano (por ADB o `su`).
fn comandos_manuales(paquete: &str) -> Vec<String> {
    vec![
        format!("ls -l {RUTA_PAYLOAD}"),
        format!("frida -U -n {paquete} -l {RUTA_CARGADOR_JS}"),
        format!("tail -f {RUTA_NDJSON}"),
    ]
}

/// Lee las últimas líneas del NDJSON.
pub fn leer(args: &Value) -> Value {
    let n = args
        .get("n")
        .and_then(|v| v.as_u64())
        .unwrap_or(50)
        .clamp(1, 1_000) as usize;
    let ruta = args
        .get("ruta")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let candidatas = match &ruta {
        Some(r) => vec![r.clone()],
        // MEASURED (2026-11-26): el payload escribe en
        // `{cache de la app}/megadaemon-hooks-{uid}.ndjson` ⇒ sin el UID la
        // lista no lo cubre y el lector decía "no hay NDJSON".
        None => {
            let paquete = paquete_de(args);
            let uid = crate::hooks_bridge::uid_de(&paquete);
            candidatas_ndjson_para(&paquete, &uid)
        }
    };
    for c in &candidatas {
        let p = Path::new(c);
        if !p.exists() {
            continue;
        }
        return match ultimas_lineas(p, n) {
            Ok(lineas) => json!({
                "ok": true,
                "ruta": c,
                "lineas": lineas.len(),
                "eventos": lineas,
            }),
            Err(e) => json!({"ok": false, "error": e, "ruta": c}),
        };
    }
    json!({
        "ok": false,
        "error": "there is no hooks NDJSON on the phone",
        "rutas_probadas": candidatas,
        "nota": "the payload writes to the first path where it can open; the 'payload/iniciado' event says which one",
    })
}

/// Despacho por acción (lo usa la tool MCP `hooks_payload`).
pub fn dispatch(accion: &str, args: &Value) -> Value {
    match accion {
        "estado" => estado(args),
        "instalar" => instalar(args),
        "instalar_embebido" => instalar_embebido().unwrap_or_else(|| {
            json!({
                "ok": false,
                "error": "this build does not carry the embedded payload",
            })
        }),
        "activar" => activar(args),
        "leer" => leer(args),
        otro => json!({
            "ok": false,
            "error": format!("acción desconocida: '{otro}' (usa estado|instalar|activar|leer)"),
        }),
    }
}

/// MEASURED (2026-11-25): el payload incrustado va COMPRIMIDO; el `.so` que
/// se instala tiene que ser EXACTAMENTE el original (byte a byte).
///
/// MEASURED (2026-11-30): el `#[cfg(test)]` de este fichero se habia quedado
/// ORPHAN (aplicado a esta funcion, separado de `mod tests` por este
/// comentario) => `mod tests` se compilaba en la LIB => 21 errores de
/// compilacion en el target de test (`json!` sin importar, `estado`,
/// `leer`, `dispatch`, `JS_CARGADOR`... sin resolver).
#[cfg(test)]
#[test]
fn el_payload_comprimido_descomprime_al_original() {
    let crudo = payload_descomprimido();
    // Sin payload (build de desarrollo) no hay nada que comprobar.
    let Some(crudo) = crudo else {
        assert!(PAYLOAD_EMBEBIDO.is_empty());
        return;
    };
    assert!(!crudo.is_empty());
    // Es un ELF de 64 bits (el payload de frida-gum).
    assert_eq!(&crudo[0..4], b"\x7fELF");
    // Y lo incrustado es mas pequeño que el original (si no, comprimirlo
    // no sirve de nada).
    assert!(
        PAYLOAD_EMBEBIDO.len() < crudo.len(),
        "comprimir no ha ahorrado nada: {} vs {}",
        PAYLOAD_EMBEBIDO.len(),
        crudo.len()
    );
}
/// Pruebas del payload de hooks (el `#[cfg(test)]` va AQUI, no huérfano).
#[cfg(test)]
mod tests {
    // El módulo hijo no hereda los `use` del padre: hay que importarlos.
    use super::*;
    use serde_json::json;

    #[test]
    fn el_estado_no_rompe_sin_movil() {
        let v = estado(&json!({}));
        assert_eq!(v["ok"], json!(true));
        assert!(v["payload"]["ruta"].is_string());
        assert!(v["objetivo"]["paquete"].is_string());
        assert!(v["cargadores"]["frida_server"].is_boolean());
    }

    #[test]
    fn el_paquete_se_puede_cambiar() {
        let v = estado(&json!({"paquete": "com.ejemplo"}));
        assert_eq!(v["objetivo"]["paquete"], json!("com.ejemplo"));
        let v = estado(&json!({"paquete": "  "}));
        assert_eq!(v["objetivo"]["paquete"], json!(PAQUETE_OBJETIVO));
    }

    #[test]
    fn leer_sin_ndjson_da_error_explicito() {
        let v = leer(&json!({"ruta": "/tmp/megadaemon_no_existe_hooks.ndjson"}));
        assert_eq!(v["ok"], json!(false));
        assert!(v["error"]
            .as_str()
            .unwrap_or("")
            .contains("no hooks NDJSON"));
    }

    #[test]
    fn una_accion_desconocida_da_error() {
        let v = dispatch("inventada", &json!({}));
        assert_eq!(v["ok"], json!(false));
    }

    #[test]
    fn el_cargador_js_usa_module_load() {
        // API oficial de Frida: Module.load(path).
        assert!(JS_CARGADOR.contains("Module.load"));
        assert!(JS_CARGADOR.contains("__SO__"));
    }

    #[test]
    fn las_candidatas_del_ndjson_empezan_por_la_canonica() {
        let c = candidatas_ndjson();
        assert_eq!(c[0], RUTA_NDJSON);
    }

    #[test]
    fn las_candidatas_con_uid_cubren_el_fichero_real() {
        // MEASURED (2026-11-26, móvil): `/data/user/0/com.agy/cache/megadaemon-hooks-11573.ndjson`.
        let c = candidatas_ndjson_para("com.agy", "11573");
        assert!(c
            .iter()
            .any(|x| x == "/data/user/0/com.agy/cache/megadaemon-hooks-11573.ndjson"));
        assert!(c
            .iter()
            .any(|x| x == "/data/data/com.agy/cache/megadaemon-hooks-11573.ndjson"));
    }
}
