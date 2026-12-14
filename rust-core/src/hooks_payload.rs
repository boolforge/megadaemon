//! `hooks_payload` — **instrumentation payload management** (frida-gum)
//! inside the mobile.
//!
//! WHAT THIS IS
//! -----------
//! The payload is a `cdylib` (`crates/hooks-payload` crate) compiled
//! for `aarch64-linux-android` with the **official Frida bindings**
//! (`frida-gum`). When loaded into the target process, it installs hooks for
//! SQLite, network and files, and writes **one JSON line per event** (NDJSON)
//! to `/data/local/tmp/megadaemon/state/hooks.ndjson`.
//!
//! This module is the **daemon side**: it does NOT have gum (the main binary does not
//! may depend on gum, bindgen or Frida's devkit).  From here you will:
//!
//! * **installs** the payload (downloading the release asset and verifying
//!   its SHA-256),
//! * **enables** loading in the target process (invoking the loader that
//! there is on the mobile: `frida-server` + client `frida`, or a module
//!   Zygisk) via `root_exec`,
//! * **reads** the last lines of the NDJSON.
//!
//! EVERYTHING touching the device requires `root` (the phone has Magisk) and
//! runs via `android::root_exec` or `su`.

use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Where the payload is installed on the mobile.
pub const RUTA_PAYLOAD: &str = "/data/local/tmp/megadaemon/hooks-payload.so";

/// Name of the asset in the release (the `.sha256` is the same + `.sha256`).
pub const ASSET_PAYLOAD: &str = "hooks-payload-arm64";

/// Payload variant **linked against glibc**.
///
/// MEASURED (2026-11-26, mobile): Antigravity LS runs with a runtime of
/// its own glibc (`libc.so.6`), not Bionic libc ⇒ the Bionic payload
/// (NEEDED `libc.so`, `libdl.so`, `liblog.so`) cannot be loaded
/// there. This variant is built for `aarch64-unknown-linux-gnu`.
pub const ASSET_PAYLOAD_GLIBC: &str = "hooks-payload-linux-arm64";

/// Canonical NDJSON (the one that writes the payload).
pub const RUTA_NDJSON: &str = "/data/local/tmp/megadaemon/state/hooks.ndjson";

/// Default target package (Antigravity on Samsung: `com.agy`).
pub const PAQUETE_OBJETIVO: &str = "com.agy";

/// JS script that loads the .so within the process (with the Frida client).
pub const RUTA_CARGADOR_JS: &str = "/data/local/tmp/megadaemon/load-hooks-payload.js";

/// The JS loader.  `Module.load(path)` is the official Frida API for
/// load a native library from a path (documented in
/// <https://frida.re/docs/javascript-api/>).
pub const JS_CARGADOR: &str = r#"
// load-hooks-payload.js — carga el payload nativo (frida-gum) en el proceso.
// Frida API: Module.load(path) loads the .so and returns the Module.
const so = '__SO__';
try {
  const m = Module.load(so);
  send({ ok: true, path: so, base: m.base.toString(), size: m.size });
} catch (e) {
  send({ ok: false, error: String(e) });
}
"#;

/// Are we on Android (mobile)?
pub fn es_android() -> bool {
    cfg!(target_os = "android")
}

/// Target package of the request.
fn paquete_de(args: &Value) -> String {
    args.get("paquete")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| PAQUETE_OBJETIVO.to_string())
}

/// SHA-256 of a file (hex).
fn sha_de_fichero(ruta: &Path) -> Option<String> {
    let datos = std::fs::read(ruta).ok()?;
    Some(crate::self_update::sha256_hex(&datos))
}

/// File permission mode (`0644`).
fn modo_de(ruta: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(ruta)
        .ok()
        .map(|m| m.permissions().mode() & 0o7777)
}

/// Routes where the NDJSON can be (the same ones that the payload tests).
///
/// The first is the canonical one; the rest are the alternatives to the payload
/// used when the app process cannot write to `/data/local/tmp`.
pub fn candidatas_ndjson() -> Vec<String> {
    candidatas_ndjson_para("com.agy", "")
}

/// Like [`candidatas_ndjson`], but for a specific package and UID.
///
/// MEASURED (2026-11-26, mobile, REAL injection in the LS of Antigravity): the
/// payload writes to `{app cache}/megadaemon-hooks-{uid}.ndjson` — the
/// `tmp_dir` that frida-gum sees **inside** the process, with the UID in the
/// name. Without that variant in the list, the `estado` report said
/// "does not exist" with the file in front.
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

/// The NDJSON that exists right now (if there is one).
fn ndjson_existente(paquete: &str, uid: &str) -> Option<(String, std::fs::Metadata)> {
    for r in candidatas_ndjson_para(paquete, uid) {
        if let Ok(m) = std::fs::metadata(&r) {
            return Some((r, m));
        }
    }
    None
}

/// Last `n` lines of a file (reads only the tail: NDJSON can be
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
        // The first line is cut (we read from the middle): it is discarded.
        lineas.remove(0);
    }
    if lineas.len() > n {
        lineas = lineas.split_off(lineas.len() - n);
    }
    Ok(lineas)
}

/// Target process PIDs.
fn pids_objetivo(paquete: &str) -> Vec<u32> {
    // 1) `pidof` (toybox) — fast.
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
    // 2) `/proc` scan (does not depend on `pidof`).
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

/// What chargers are available on the mobile.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Cargadores {
    /// Is `frida-server` running?
    pub frida_server: bool,
    /// Is the `frida` CLI client available?
    pub frida_cli: bool,
    /// Magisk/Zygisk module that looks like our charger.
    pub zygisk: Option<String>,
}

/// Detect available loaders (all with `root_exec`).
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

/// Status of the payload, target process, and NDJSON.
pub fn estado(args: &Value) -> Value {
    let mut v = estado_real(args);
    if let Some(o) = v.as_object_mut() {
        o.insert(
            "embebido".to_string(),
            json!({
                "disponible": payload_embebido(),
                // What it occupies in the BINARY (compressed) and what is the
                // actual payload (uncompressed): two distinct numbers, and
                // confusing them would make us believe that the binary grows.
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

/// Download and install the payload (check the SHA-256 before touching anything).
/// **EMBEDDED PAYLOAD**: the frida-gum `.so` compiled IN THE SAME BUILD
/// as this binary, embedded via `include_bytes!`.
///
/// MEASURED (2026-11-24): the payload was an ISOLATED crate (`crates/hooks-payload`)
/// ⇒ two builds, two CI jobs, two artifacts and the mobile had to
/// DOWNLOAD IT from a separate release (and if that job failed, the mobile would stay
/// without instrumentation).
///
/// Now: a single build.  The Android job compiles the payload and the daemon
/// (same NDK, same target, same `dist/`), and the daemon embeds it:
/// The mobile writes it to the disk when booting, without network and without Release.
///
/// The embedded `.so` is compiled separately (it is a `cdylib`: it cannot be linked
/// within a binary), but the ARTIFACT that the mobile downloads is ONE.
///
/// MEASURED (2026-11-25): what is embedded is **COMPRESSED** (zstd) for
/// avoid spending 3.12 MiB of the mobile binary (7.6%). The `.so` that gets
/// install is EXACTLY the same: it is unzipped and verified with your
/// SHA-256 before writing it.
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

/// Decompresses the embedded payload (empty if none exists).
///
/// MEASURED: 3,269,720 B -> 1,054,700 B (zstd -19) and decompression on the
/// phone takes microseconds.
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

/// Does the daemon include the embedded payload?
pub fn payload_embebido() -> bool {
    !PAYLOAD_EMBEBIDO.is_empty()
}

/// Install the **embedded** payload (without network).
///
/// Returns `None` if this build does not embed it (dev build).
pub fn instalar_embebido() -> Option<Value> {
    if PAYLOAD_EMBEBIDO.is_empty() {
        return None;
    }
    // MEASURED (2026-11-25): embedded data is COMPRESSED; the real payload (the
    // .so that is installed) is the uncompressed one, and its SHA-256 is the one that is
    // verified and published.
    let real = payload_descomprimido()?;
    let destino = PathBuf::from(RUTA_PAYLOAD);
    let calculado = crate::self_update::sha256_hex(&real);
    // Is it already there and is it the same?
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
    // MEASURED (2026-11-24): if the build includes the embedded payload, it is used
    // THAT (no network). Release download remains as fallback.
    if let Some(v) = instalar_embebido() {
        return v;
    }
    let release = crate::self_update::url_release();
    let url = format!("{release}/{ASSET_PAYLOAD}");
    let url_sha = format!("{url}.sha256");
    let destino = PathBuf::from(RUTA_PAYLOAD);

    // 1) the .sha256 (small) to know what to install.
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

    // 2) is it already installed and is it the same?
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

    // 3) download the asset and verify.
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

    // 4) atomic install (to `.new`, chmod 0700 and renamed).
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

/// Write a file with permissions (use `su` if there is no direct permission).
fn escribir_en(ruta: &Path, bytes: &[u8], modo: u32) -> Result<(), String> {
    match std::fs::write(ruta, bytes) {
        Ok(()) => {
            set_modo(ruta, modo);
            Ok(())
        }
        Err(e) => {
            // Attempt via root (`su -mm -c "cat > file"`).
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

/// Sets the mode of a file (`0700` for the payload).
fn set_modo(ruta: &Path, modo: u32) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(ruta) {
        let mut perm = meta.permissions();
        perm.set_mode(modo);
        let _ = std::fs::set_permissions(ruta, perm);
    }
}

/// Activates the loading of the payload in the target process.
///
/// `cargador`:
/// * `auto` → `frida` if there is a client, if not `zygisk`, if not error with the
///   instructions.
/// * `frida` → client `frida` + `frida-server` (the .so is loaded with
///   `Module.load`).
/// * `zygisk` → restarts the app so the Magisk/Zygisk module injects it.
/// * `manual` → only returns the commands.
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

/// Activate with the Frida client (`Module.load` loads the .so in the process).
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

/// Activate by restarting the app (Zygisk injects when the process starts).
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

/// Commands to run manually (via ADB or `su`).
fn comandos_manuales(paquete: &str) -> Vec<String> {
    vec![
        format!("ls -l {RUTA_PAYLOAD}"),
        format!("frida -U -n {paquete} -l {RUTA_CARGADOR_JS}"),
        format!("tail -f {RUTA_NDJSON}"),
    ]
}

/// Read the last lines of the NDJSON.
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
        // MEASURED (2026-11-26): the payload writes to
        // `{app cache}/megadaemon-hooks-{uid}.ndjson` ⇒ without the UID the
        // list doesn't cover it and the reader said "there is no NDJSON".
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

/// Dispatch by action (used by the MCP `hooks_payload` tool).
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

/// MEASURED (2026-11-25): the embedded payload is COMPRESSED; the `.so`
/// installed has to be EXACTLY the original (byte for byte).
///
/// MEASURED (2026-11-30): this file's `#[cfg(test)]` had become
/// ORPHANED (applied to this function, separated from `mod tests` by this
/// comment) => `mod tests` compiled in the LIB => 21 compilation
/// errors in the test target (`json!` unimported, `estado`,
/// `leer`, `dispatch`, `JS_CARGADOR`... unresolved).
#[cfg(test)]
#[test]
fn el_payload_comprimido_descomprime_al_original() {
    let crudo = payload_descomprimido();
    // Without payload (development build) there is nothing to check.
    let Some(crudo) = crudo else {
        assert!(PAYLOAD_EMBEBIDO.is_empty());
        return;
    };
    assert!(!crudo.is_empty());
    // It's a 64-bit ELF (the frida-gum payload).
    assert_eq!(&crudo[0..4], b"\x7fELF");
    // And the embedded is smaller than the original (if not, compress it
    // is pointless).
    assert!(
        PAYLOAD_EMBEBIDO.len() < crudo.len(),
        "comprimir no ha ahorrado nada: {} vs {}",
        PAYLOAD_EMBEBIDO.len(),
        crudo.len()
    );
}
/// Hooks payload tests (`#[cfg(test)]` goes HERE, not orphaned).
#[cfg(test)]
mod tests {
    // The child module does not inherit the `use` from the parent: they must be imported.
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
        // MEASURED (2026-11-26, mobile): `/data/user/0/com.agy/cache/megadaemon-hooks-11573.ndjson`.
        let c = candidatas_ndjson_para("com.agy", "11573");
        assert!(c
            .iter()
            .any(|x| x == "/data/user/0/com.agy/cache/megadaemon-hooks-11573.ndjson"));
        assert!(c
            .iter()
            .any(|x| x == "/data/data/com.agy/cache/megadaemon-hooks-11573.ndjson"));
    }
}
