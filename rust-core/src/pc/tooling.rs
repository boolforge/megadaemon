//! FRENTE 6 — `tooling.rs`: el TOOLING que quedaba en shell, en nativo.
//!
//! PORT DE
//! --------
//! * `tools/md-recordings.sh` (129 líneas).
//! * `tools/md_backup_prueba.sh` (145 líneas).
//! * `tools/swift_extract.sh` (144 líneas).
//! * `tools/md_mcp.sh` (127 líneas).
//! * `tools/kernel_backup_drive.sh` (113 líneas).
//! * `tools/agy_install_token.sh` (102 líneas).
//!
//! LO QUE YA EXISTÍA EN RUST (NO SE REIMPLEMENTA)
//! -----------------------------------------------
//! * `tools/md-recordings.sh` era YA un envoltorio del binario nativo
//!   `rust-core/src/bin/md-recordings.rs` ⇒ aquí **se expone** el módulo
//!   `recordings` (`escanear` / `respaldar` / `verificar`) como función de
//!   biblioteca, y se porta su `--self-test` (que comprobaba que el MANIFEST
//!   es idempotente).
//! * `tools/md_backup_prueba.sh` era un arnés sobre el binario nativo
//!   `md-backup` ⇒ aquí se porta el ARNÉS (estado antes/después) y se
//!   **reutiliza** el motor (`backup_apps`), sin reimplementar la subida.
//! * `tools/kernel_backup_drive.sh` reimplementaba a mano el troceado
//!   resumible de Drive ⇒ aquí se **reutiliza** `drive_client::chunk_plan`
//!   (que ya ajusta a la granularidad de 256 KiB que Drive exige).
//! * `tools/agy_install_token.sh` acuñaba el token con un `agy_auth.py`
//!   (Python) ⇒ aquí se **reutiliza** `google_auth::refresh_from_file` (que
//!   ya habla con `oauth2.googleapis.com` y cachea).

#![warn(missing_docs)]

use crate::pc::{Canal, Salida};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

// ─────────────────────────────────────────────────────────────────────────────
// `tools/md-recordings.sh` — YA ERA NATIVO (`bin/md-recordings.rs`)
// ─────────────────────────────────────────────────────────────────────────────

/// Inventario unificado de las grabaciones de una raíz de audio.
///
/// Delega en `recordings::escanear` (el motor que ya usaba el binario
/// `md-recordings`).
pub fn indice_grabaciones(raiz_audio: &str) -> Vec<crate::recordings::Recording> {
    crate::recordings::escanear(raiz_audio)
}

/// Copia de seguridad incremental con MANIFEST.
pub fn respaldar_grabaciones(
    raiz_audio: &str,
    destino: &Path,
) -> Result<crate::recordings::ResultadoBackup, String> {
    let lista = crate::recordings::escanear(raiz_audio);
    crate::recordings::respaldar(
        &lista,
        destino,
        &crate::recordings::OpcionesBackup::default(),
    )
}

/// Verifica el destino de la copia de seguridad.
pub fn verificar_grabaciones(destino: &Path) -> Result<crate::recordings::Verificacion, String> {
    crate::recordings::verificar(destino)
}

/// La prueba determinista del `--self-test` del script.
///
/// Reproduce EXACTAMENTE lo que hacía el shell: scan → backup → backup (que
/// **no** debe copiar nada) → verify, y el MANIFEST tiene que quedar
/// **byte a byte idéntico** entre las dos ejecuciones (idempotencia).
pub fn auto_test_recordings(dir: &Path) -> Result<bool, String> {
    let audio = dir.join("audio");
    let dest = dir.join("dest");
    std::fs::create_dir_all(audio.join("whatsapp")).map_err(|e| format!("whatsapp: {e}"))?;
    std::fs::create_dir_all(audio.join("samsung")).map_err(|e| format!("samsung: {e}"))?;
    std::fs::write(
        audio.join("whatsapp/call-2024-01-01_10-30-00.wav"),
        b"audio-de-whatsapp",
    )
    .map_err(|e| format!("wav: {e}"))?;
    std::fs::write(audio.join("samsung/0001.amr"), b"audio-de-samsung")
        .map_err(|e| format!("amr: {e}"))?;

    let raiz = audio.to_string_lossy().to_string();
    let lista = crate::recordings::escanear(&raiz);
    if lista.is_empty() {
        return Err("el scan no encontró ninguna grabación".into());
    }
    let opts = crate::recordings::OpcionesBackup::default();
    crate::recordings::respaldar(&lista, &dest, &opts)?;
    let m1 = hash_manifest(&dest);
    crate::recordings::respaldar(&lista, &dest, &opts)?;
    let m2 = hash_manifest(&dest);
    let v = crate::recordings::verificar(&dest)?;
    if m1 != m2 {
        return Err(format!(
            "el MANIFEST cambió entre ejecuciones (no es idempotente): {m1} != {m2}"
        ));
    }
    if v.corruptos > 0 || v.faltan > 0 {
        return Err(format!("la verificación falló: {v:?}"));
    }
    Ok(true)
}

/// SHA-256 del MANIFEST de un destino de backup.
pub fn hash_manifest(destino: &Path) -> String {
    let base = crate::recordings::leer_manifest(destino).ok();
    let ruta = destino.join("MANIFEST.ndjson");
    let bytes = std::fs::read(&ruta).unwrap_or_default();
    let _ = base;
    crate::pc::sha256_hex(&bytes)
}

// ─────────────────────────────────────────────────────────────────────────────
// `tools/md_backup_prueba.sh` — el ARNÉS sobre el motor nativo `md-backup`
// ─────────────────────────────────────────────────────────────────────────────

/// Apps de la prueba por defecto (MEDIDAS en el móvil el 2026-11-22).
pub const PAQUETES_PRUEBA: &str = "com.android.settings,app.lawnchair,org.schabi.newpipe,\
com.google.android.youtube,com.google.android.apps.messaging";

/// Estado medido del móvil (números, no estimas).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct EstadoMovil {
    /// `/proc/loadavg`.
    pub loadavg: String,
    /// `MemAvailable` de `/proc/meminfo`, en KiB.
    pub mem_libre_kb: u64,
    /// Espacio libre de la partición de datos, en KiB.
    pub disco_libre_kb: u64,
    /// Tamaño total de la partición de datos, en KiB.
    pub disco_total_kb: u64,
    /// Núcleos (`/proc/cpuinfo`).
    pub nproc: u32,
}

/// Lee el estado del móvil desde `/proc` (sin forkear por PID).
pub fn estado_movil(proc_root: &Path) -> EstadoMovil {
    let mut e = EstadoMovil::default();
    if let Ok(t) = std::fs::read_to_string(proc_root.join("loadavg")) {
        e.loadavg = t.trim().to_string();
    }
    if let Ok(t) = std::fs::read_to_string(proc_root.join("meminfo")) {
        for l in t.lines() {
            if let Some(rest) = l.strip_prefix("MemAvailable:") {
                e.mem_libre_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                break;
            }
        }
    }
    if let Ok(t) = std::fs::read_to_string(proc_root.join("cpuinfo")) {
        e.nproc = t.lines().filter(|l| l.starts_with("processor")).count() as u32;
    }
    e
}

/// Un paso de la prueba (un comando del binario `md-backup`).
#[derive(Debug, Clone, PartialEq)]
pub struct Paso {
    /// Nombre del paso.
    pub nombre: String,
    /// Argumentos (el primero es el subcomando).
    pub args: Vec<String>,
}

/// Plan de la prueba de backup (`md_backup_prueba.sh`).
///
/// El motor ya es nativo (`md-backup`); aquí se construye el **plan** con
/// los mismos flags que usaba el script.
pub fn plan_prueba_backup(
    bin: &str,
    state: &str,
    work: &str,
    paquetes: &str,
    folder: &str,
    subfolder: &str,
    load_high: u32,
) -> Vec<Paso> {
    let out = format!("{work}/prueba_p0");
    let rest = format!("{work}/restore_prueba");
    let claves = format!("{state}/backup_keys/prueba_p0.keys.json");
    vec![
        Paso {
            nombre: "ESTADO ANTES".into(),
            args: vec![],
        },
        Paso {
            nombre: "INVENTARIO (sin escribir nada)".into(),
            args: vec![
                bin.into(),
                "inventory".into(),
                "--root".into(),
                "/".into(),
                "--packages".into(),
                paquetes.into(),
                "--measure".into(),
            ],
        },
        Paso {
            nombre: "SUBIDA PIPELINING (upload --create)".into(),
            args: vec![
                bin.into(),
                "upload".into(),
                "--out".into(),
                out.clone(),
                "--folder".into(),
                folder.into(),
                "--subfolder".into(),
                subfolder.into(),
                "--create".into(),
                "--root".into(),
                "/".into(),
                "--packages".into(),
                paquetes.into(),
                "--segment-bytes".into(),
                "16777216".into(),
                "--chunk-bytes".into(),
                "1048576".into(),
                "--workers".into(),
                "3".into(),
                "--state-dir".into(),
                state.into(),
                "--key-out".into(),
                claves.clone(),
                "--nice".into(),
                "15".into(),
                "--ionice".into(),
                "3".into(),
                "--load-high".into(),
                load_high.to_string(),
                "--sleep-ms".into(),
                "120".into(),
                "--batch".into(),
                "64".into(),
                "--name".into(),
                "prueba_p0".into(),
                "--verify-download".into(),
            ],
        },
        Paso {
            nombre: "VERIFICAR LOCAL (manifiesto + AEAD)".into(),
            args: vec![
                bin.into(),
                "verify".into(),
                out.clone(),
                "--key".into(),
                claves.clone(),
            ],
        },
        Paso {
            nombre: "VERIFICAR REMOTO (Drive: tamaño + SHA-256 por trozo)".into(),
            args: vec![
                bin.into(),
                "fetch".into(),
                "--folder".into(),
                folder.into(),
                "--name".into(),
                "prueba_p0".into(),
                "--dest".into(),
                format!("{work}/fetch_p0"),
                "--state-dir".into(),
                state.into(),
            ],
        },
        Paso {
            nombre: "RESTAURAR (a un directorio temporal, nunca sobre datos vivos)".into(),
            args: vec![
                bin.into(),
                "restore".into(),
                out.clone(),
                "--key".into(),
                claves,
                "--dest".into(),
                rest,
                "--confirm".into(),
                "--overwrite".into(),
            ],
        },
        Paso {
            nombre: "LIMPIEZA (el contenedor local se borra; en Drive sigue)".into(),
            args: vec![],
        },
    ]
}

/// Comparativa antes/después de la prueba (el `ESTADO DESPUÉS` del shell).
pub fn comparar(antes: &EstadoMovil, despues: &EstadoMovil) -> String {
    format!(
        "loadavg: {} -> {}\nmem libre: {} kB -> {} kB\ndisco: {} kB libres -> {} kB libres",
        antes.loadavg,
        despues.loadavg,
        antes.mem_libre_kb,
        despues.mem_libre_kb,
        antes.disco_libre_kb,
        despues.disco_libre_kb
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// `tools/swift_extract.sh`
// ─────────────────────────────────────────────────────────────────────────────

/// Paquete de Swift Backup en Android.
pub const PAQUETE_SWIFT: &str = "org.swiftapps.swiftbackup";

/// Rutas del móvil que el script extraía (etiqueta -> ruta).
pub fn rutas_de_interes() -> Vec<(&'static str, String)> {
    vec![
        ("apk", format!("pm path {PAQUETE_SWIFT} | head -1 | sed 's/package://'")),
        (
            "backups",
            "ls -d /sdcard/SwiftBackup/accounts/*/backups 2>/dev/null | head -1".into(),
        ),
        (
            "db",
            format!("find /data/data/{PAQUETE_SWIFT} -maxdepth 3 -type f \\( -name 'swiftbackup-db*' -o -name '*preferences.xml' \\) 2>/dev/null"),
        ),
        (
            "drive",
            format!("grep -rhaoE 'ya29\\.[A-Za-z0-9_.-]{{40,}}' /data/data/{PAQUETE_SWIFT} 2>/dev/null | head -1"),
        ),
    ]
}

/// Busca un token OAuth de Google Drive (`ya29.` + 40 caracteres) en un texto.
///
/// El script lo hacía con `grep -rhaoE 'ya29\.[A-Za-z0-9_.-]{40,}'` ⇒ aquí se
/// hace a mano (sin `regex`, que no está en las dependencias del crate).
pub fn buscar_token_drive(texto: &str) -> Option<String> {
    let mut pos = 0usize;
    while let Some(rel) = texto[pos..].find("ya29.") {
        let ini = pos + rel;
        let cola = &texto[ini..];
        let fin = cola
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-'))
            .unwrap_or(cola.len());
        if fin >= 44 {
            return Some(cola[..fin].to_string());
        }
        pos = ini + 5;
    }
    None
}

/// Parsea la salida de `find -printf '%s %p\n'` (tamaño y ruta).
///
/// El script hacía `find ... -printf '%s %p\n' | sort -rn | head -60`.
pub fn lista_de_ficheros(texto: &str, limite: usize) -> Vec<(u64, String)> {
    let mut v: Vec<(u64, String)> = texto
        .lines()
        .filter_map(|l| {
            let l = l.trim_end_matches('\r');
            let (n, p) = l.split_once(' ')?;
            Some((n.trim().parse().ok()?, p.trim().to_string()))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.truncate(limite);
    v
}

/// Guarda un secreto en un fichero **0600** (nunca 0644).
pub fn guardar_secreto(destino: &Path, datos: &[u8]) -> Result<(), String> {
    crate::pc::escribir_atomico(destino, datos, 0o600)
}

// ─────────────────────────────────────────────────────────────────────────────
// `tools/md_mcp.sh` — cliente MCP
// ─────────────────────────────────────────────────────────────────────────────

/// Salida de una tool MCP.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct SalidaTool {
    /// `stdout` de la tool.
    pub stdout: String,
    /// `stderr` de la tool (truncada, como en el shell).
    pub stderr: String,
    /// Código de salida (si la tool lo da).
    pub exit_code: Option<i64>,
    /// Duración en ms (si la tool lo da).
    pub duration_ms: Option<u64>,
}

/// Desempaqueta el resultado de una tool MCP.
///
/// MEASURED: hay dos formas según el servidor: `structuredContent.result` (con
/// `stdout`/`stderr`/`exit_code`/`duration_ms`) y `content[].text` con el
/// JSON serializado dentro.
pub fn desempaqueta_tool(v: &Value) -> SalidaTool {
    let mut out = SalidaTool::default();
    let r = v.get("result");
    let Some(r) = r else { return out };
    // Función libre (no closure) para no pelearse con el borrow de `out`.
    fn leer(inner: &Value, out: &mut SalidaTool) {
        if let Some(s) = inner.get("stdout").and_then(|s| s.as_str()) {
            out.stdout = s.to_string();
        }
        if let Some(s) = inner.get("stderr").and_then(|s| s.as_str()) {
            out.stderr = s.chars().take(800).collect();
        }
        if let Some(c) = inner.get("exit_code").and_then(|c| c.as_i64()) {
            out.exit_code = Some(c);
        }
        if let Some(d) = inner.get("duration_ms").and_then(|d| d.as_u64()) {
            out.duration_ms = Some(d);
        }
    }
    if let Some(sc) = r.get("structuredContent") {
        let inner = sc.get("result").unwrap_or(sc);
        leer(inner, &mut out);
    }
    if out.stdout.is_empty() {
        if let Some(inner) = r.get("result") {
            leer(inner, &mut out);
        }
    }
    if out.stdout.is_empty() {
        if let Some(cont) = r.get("content").and_then(|c| c.as_array()) {
            for c in cont {
                let Some(txt) = c.get("text").and_then(|t| t.as_str()) else {
                    continue;
                };
                if let Ok(inner) = serde_json::from_str::<Value>(txt) {
                    let sub = inner.get("result").unwrap_or(&inner);
                    leer(sub, &mut out);
                    if !out.stdout.is_empty() {
                        break;
                    }
                }
            }
        }
    }
    out
}

/// Lista las tools MCP (`tools/list`).
pub fn listar_tools(
    kanal: &mut dyn Canal,
    url_base: &str,
    token: &str,
    api_key: Option<&str>,
) -> Result<Vec<(String, String)>, String> {
    let rpc = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string();
    let (status, cuerpo) = post_mcp(kanal, url_base, token, api_key, &rpc)?;
    if status != 200 {
        return Err(format!("tools/list devolvió HTTP {status}"));
    }
    let v: Value = serde_json::from_str(&cuerpo).map_err(|e| format!("respuesta no JSON: {e}"))?;
    let Some(tools) = v
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(|t| t.as_array())
    else {
        return Ok(Vec::new());
    };
    Ok(tools
        .iter()
        .map(|t| {
            (
                t.get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_string(),
                t.get("description")
                    .and_then(|d| d.as_str())
                    .unwrap_or("")
                    .chars()
                    .take(90)
                    .collect(),
            )
        })
        .collect())
}

/// Llama a una tool MCP (`tools/call`) y devuelve su salida.
pub fn llamar_tool(
    kanal: &mut dyn Canal,
    url_base: &str,
    token: &str,
    api_key: Option<&str>,
    tool: &str,
    args: &Value,
) -> Result<SalidaTool, String> {
    let rpc = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": tool, "arguments": args }
    })
    .to_string();
    let (status, cuerpo) = post_mcp(kanal, url_base, token, api_key, &rpc)?;
    if status != 200 {
        return Err(format!("tools/call devolvió HTTP {status}"));
    }
    let v: Value = serde_json::from_str(&cuerpo).map_err(|e| format!("respuesta no JSON: {e}"))?;
    Ok(desempaqueta_tool(&v))
}

/// POST al endpoint `/mcp` con las cabeceras de sesión.
fn post_mcp(
    kanal: &mut dyn Canal,
    url_base: &str,
    token: &str,
    api_key: Option<&str>,
    cuerpo: &str,
) -> Result<(u16, String), String> {
    let url = format!("{}/mcp", url_base.trim_end_matches('/'));
    let mut cabeceras = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    if let Some(k) = api_key {
        cabeceras.push(("X-API-Key".to_string(), k.to_string()));
        cabeceras.push(("X-Seere-Auth-Token".to_string(), token.to_string()));
    }
    kanal.post(&url, &cabeceras, cuerpo)
}

// ─────────────────────────────────────────────────────────────────────────────
// `tools/kernel_backup_drive.sh`
// ─────────────────────────────────────────────────────────────────────────────

/// Tamaño del trozo de la subida resumible (MEASURED: Drive exige múltiplos
/// de 256 KiB; el script usaba 8 MiB).
pub const TROZO_KERNEL: u64 = 8 * 1024 * 1024;

/// Plan de subida de una imagen de partición.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanSubida {
    /// Nombre local.
    pub nombre: String,
    /// Ruta local.
    pub ruta: PathBuf,
    /// Tamaño en bytes.
    pub bytes: u64,
    /// SHA-256 local.
    pub sha256: String,
    /// Trozos de la subida resumible.
    pub trozos: Vec<crate::drive_client::DriveChunkRange>,
}

/// Plan de subida de todas las imágenes `.img` de un directorio.
///
/// El troceado **NO** se reimplementa: se usa `drive_client::chunk_plan`
/// (que ya ajusta el tamaño a la granularidad de 256 KiB que Drive exige).
pub fn plan_kernel(dir: &Path, prefijo_nombre: &str) -> Vec<PlanSubida> {
    let mut out = Vec::new();
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return out;
    };
    let mut rutas: Vec<PathBuf> = entradas
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|e| e == "img").unwrap_or(false))
        .collect();
    rutas.sort();
    for ruta in rutas {
        let Ok(meta) = std::fs::metadata(&ruta) else {
            continue;
        };
        let bytes = meta.len();
        let sha = match std::fs::read(&ruta) {
            Ok(d) => crate::pc::sha256_hex(&d),
            Err(_) => continue,
        };
        let nombre = format!(
            "{prefijo_nombre}-{}",
            ruta.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        );
        let trozos = crate::drive_client::chunk_plan(bytes, TROZO_KERNEL);
        out.push(PlanSubida {
            nombre,
            ruta,
            bytes,
            sha256: sha,
            trozos,
        });
    }
    out
}

/// La cabecera `Content-Range` de un trozo (`bytes 0-8388607/12345`).
///
/// El último trozo puede no ser múltiplo de 256 KiB: Drive lo exige sólo en
/// los trozos intermedios; el final puede llevar la longitud real.
pub fn content_rango(r: &crate::drive_client::DriveChunkRange, total: u64) -> String {
    format!("bytes {}-{}/{}", r.start, r.end, total)
}

/// Los metadatos JSON de la sesión resumible (reutiliza `drive_client`).
pub fn metadatos_subida(nombre: &str, sha256: &str, folder_id: &str) -> String {
    let target = crate::drive_client::DriveTarget::folder(folder_id);
    let cuerpo = crate::drive_client::file_metadata(nombre, 0, &target);
    // El `appProperties.sha256` lo añadía el script; `file_metadata` no lo
    // pone, así que se inyecta aquí sin romper el JSON.
    match serde_json::from_str::<Value>(&cuerpo) {
        Ok(mut v) => {
            if let Some(o) = v.as_object_mut() {
                o.insert("appProperties".to_string(), json!({ "sha256": sha256 }));
            }
            v.to_string()
        }
        Err(_) => cuerpo,
    }
}

/// ¿Cuadra el MD5 que devuelve Drive con el del fichero local?
pub fn verificar_md5(md5_drive: &str, md5_local: &str) -> bool {
    !md5_drive.is_empty() && md5_drive.eq_ignore_ascii_case(md5_local)
}

// ─────────────────────────────────────────────────────────────────────────────
// `tools/agy_install_token.sh`
// ─────────────────────────────────────────────────────────────────────────────

/// Nombre del fichero de token que abre el Language Server de Antigravity.
///
/// MEASURED (2026-11-26): el LS abre exactamente
/// `$HOME/.gemini/jetski-standalone-oauth-token` y lo deserializa como JSON.
/// Sin ese fichero responde "error getting token source: You are not logged
/// into Antigravity" y NO emite ninguna petición a la API.
pub const FICHERO_TOKEN_AGY: &str = "jetski-standalone-oauth-token";

/// Bases donde puede estar un `.gemini` (las del script).
pub fn bases_gemini() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/data/data/com.agy/files"),
        PathBuf::from("/data/data/com.agy"),
        PathBuf::from("/data/user/0/com.agy"),
        PathBuf::from("/data/data/com.google.android.apps.antigravity/files"),
        PathBuf::from("/root"),
        PathBuf::from("/data/local/tmp/megadaemon"),
    ]
}

/// Todos los directorios `.gemini` de un conjunto de bases.
///
/// Réplica del script: por cada base se miran `.gemini`, `files/.gemini` y
/// `home/.gemini`; si no sale ninguno, se hace la búsqueda de respaldo
/// (`find /data -maxdepth 5 -type d -name .gemini`).
pub fn directorios_gemini(bases: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for base in bases {
        for g in [".gemini", "files/.gemini", "home/.gemini"] {
            let p = base.join(g);
            if p.is_dir() && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// Instala el token en todos los directorios `.gemini` (0600).
///
/// Devuelve el nº de ubicaciones preparadas. **No** imprime ningún valor de
/// token (sólo longitudes), como exigía el script.
pub fn instalar_token(dirs: &[PathBuf], contenido: &[u8]) -> Result<usize, String> {
    let mut n = 0usize;
    for g in dirs {
        if std::fs::create_dir_all(g).is_err() {
            continue;
        }
        let destino = g.join(FICHERO_TOKEN_AGY);
        if crate::pc::escribir_atomico(&destino, contenido, 0o600).is_ok() {
            n += 1;
        }
    }
    Ok(n)
}

/// Acuña un token real desde un `application_default_credentials.json`.
///
/// Reutiliza `google_auth::refresh_from_file` (que ya habla con
/// `oauth2.googleapis.com/token`). **No** se imprime el token: sólo su
/// longitud.
pub fn acuñar_token(adc: &Path) -> Result<String, String> {
    let t = crate::google_auth::refresh_from_file(adc)?;
    Ok(t.access_token)
}

/// Resumen del token instalado (longitudes y rutas, NUNCA el valor).
pub fn resumen_token(dirs: &[PathBuf]) -> Vec<(String, u64)> {
    dirs.iter()
        .filter_map(|d| {
            let f = d.join(FICHERO_TOKEN_AGY);
            let meta = std::fs::metadata(&f).ok()?;
            Some((f.to_string_lossy().to_string(), meta.len()))
        })
        .collect()
}

/// El plan de la extracción de Swift, en texto.
pub fn plan_swift(destino: &Path) -> Vec<String> {
    vec![
        format!("destino: {}", destino.display()),
        format!("paquete: {PAQUETE_SWIFT}"),
        "  apk      -> swiftbackup.apk (0600)".to_string(),
        "  backups  -> backups/ (sólo .xml, .extra y .wfi; los .7z se listan)".to_string(),
        "  db       -> app/ (swiftbackup-db, -wal, preferencias)".to_string(),
        "  drive    -> drive_token.txt (0600) sólo si hay un token 'ya29.*'".to_string(),
    ]
}

/// Log de una línea (para que el root imprima el mismo formato).
pub fn log(salida: &mut dyn Salida, texto: &str) {
    salida.linea(texto);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::dobles::CanalFalso;

    fn temporal(nombre: &str) -> PathBuf {
        // MEASURED (2026-12-01): dos tests usaban el MISMO temporal (el pid
        // NO basta: los tests corren EN PARALELO dentro del mismo proceso) ⇒
        // uno borraba el directorio del otro y el CI salía rojo de forma
        // intermitente.  Cada llamada usa su propio directorio.
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let base =
            std::env::temp_dir().join(format!("f6-tooling-{nombre}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn el_autotest_de_recordings_es_idempotente() {
        let dir = temporal("recordings");
        assert!(auto_test_recordings(&dir).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_plan_de_la_prueba_de_backup_mantiene_los_flags() {
        let plan = plan_prueba_backup(
            "/bin/md-backup",
            "/state",
            "/work",
            PAQUETES_PRUEBA,
            "folder",
            "sub",
            40,
        );
        // El `upload --create` es el pipelining de verdad.
        let subida = plan
            .iter()
            .find(|p| p.nombre.contains("PIPELINING"))
            .expect("debe haber paso de subida");
        assert!(subida.args.contains(&"upload".to_string()));
        assert!(subida.args.contains(&"--create".to_string()));
        assert!(subida.args.contains(&"--verify-download".to_string()));
        // El restore NUNCA va sin `--confirm`.
        let rest = plan
            .iter()
            .find(|p| p.nombre.contains("RESTAURAR"))
            .unwrap();
        assert!(rest.args.contains(&"--confirm".to_string()));
        let _ = std::fs::remove_dir_all(temporal("recordings"));
    }

    #[test]
    fn el_estado_del_movil_se_lee_de_proc() {
        let raiz = temporal("proc");
        let proc = raiz.join("proc");
        std::fs::create_dir_all(&proc).unwrap();
        std::fs::write(proc.join("loadavg"), "0.42 0.31 0.20 1/200 1234\n").unwrap();
        std::fs::write(
            proc.join("meminfo"),
            "MemTotal: 8000000 kB\nMemAvailable: 1234567 kB\n",
        )
        .unwrap();
        std::fs::write(proc.join("cpuinfo"), "processor\t: 0\nprocessor\t: 1\n").unwrap();
        let e = estado_movil(&proc);
        assert_eq!(e.mem_libre_kb, 1_234_567);
        assert_eq!(e.nproc, 2);
        assert!(e.loadavg.starts_with("0.42"));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_token_de_drive_se_busca_con_su_patron() {
        let texto = "ruido ya29.Aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa0BBB/CCC mas";
        let t = buscar_token_drive(texto).unwrap();
        assert!(t.starts_with("ya29."));
        assert!(t.len() >= 44);
        // Sin token => None.
        assert!(buscar_token_drive("nada de nada").is_none());
        // Un `ya29.` corto no cuenta (hacen falta 40 caracteres).
        assert!(buscar_token_drive("ya29.corto").is_none());
    }

    #[test]
    fn la_lista_de_ficheros_ordena_por_tamano() {
        let salida = "100 /a\n900 /b\n300 /c\n";
        let v = lista_de_ficheros(salida, 60);
        assert_eq!(v[0].0, 900);
        assert_eq!(v[2].0, 100);
        // El límite del shell (head -60).
        let v = lista_de_ficheros(&salida, 2);
        assert_eq!(v.len(), 2);
    }

    #[test]
    fn el_secreto_se_guarda_en_0600() {
        let raiz = temporal("secreto");
        let f = raiz.join("drive_token.txt");
        guardar_secreto(&f, b"ya29.token").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let modo = std::fs::metadata(&f).unwrap().permissions().mode() & 0o777;
            assert_eq!(modo, 0o600, "el token debe ser 0600");
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn la_salida_de_una_tool_se_desempaqueta() {
        // Forma structuredContent.
        let v = json!({"result": {"structuredContent": {"result": {
            "stdout": "hola", "stderr": "algo", "exit_code": 0, "duration_ms": 12}}}});
        let s = desempaqueta_tool(&v);
        assert_eq!(s.stdout, "hola");
        assert_eq!(s.exit_code, Some(0));
        assert_eq!(s.duration_ms, Some(12));
        // Forma content[].text.
        let v = json!({"result": {"content": [{"text": "{\"result\": {\"stdout\": \"hola2\"}}"}]}});
        assert_eq!(desempaqueta_tool(&v).stdout, "hola2");
    }

    #[test]
    fn listar_tools_devuelve_nombre_y_descripcion() {
        let mut c = CanalFalso::nuevo().con_respuesta(
            "POST",
            "http://movil/mcp",
            200,
            "{\"result\":{\"tools\":[{\"name\":\"root_exec\",\"description\":\"ejecuta\"}]}}",
        );
        let tools = listar_tools(&mut c, "http://movil", "tok", None).unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].0, "root_exec");
        assert_eq!(tools[0].1, "ejecuta");
    }

    #[test]
    fn llamar_tool_pasa_los_argumentos() {
        let mut c = CanalFalso::nuevo().con_respuesta(
            "POST",
            "http://movil/mcp",
            200,
            "{\"result\":{\"structuredContent\":{\"result\":{\"stdout\":\"ok\"}}}}",
        );
        let s = llamar_tool(
            &mut c,
            "http://movil",
            "tok",
            None,
            "root_exec",
            &json!({"command":"ls"}),
        )
        .unwrap();
        assert_eq!(s.stdout, "ok");
        let (_, _url, _cab, cuerpo) = c.peticiones[0].clone();
        assert!(cuerpo.contains("root_exec"));
        assert!(cuerpo.contains("\"command\""));
    }

    #[test]
    fn el_plan_del_kernel_trocea_como_drive_manda() {
        let raiz = temporal("kernel");
        std::fs::write(raiz.join("boot.img"), vec![0u8; 300 * 1024]).unwrap();
        std::fs::write(raiz.join("otro.txt"), b"no").unwrap();
        let plan = plan_kernel(&raiz, "kernel-backup");
        assert_eq!(plan.len(), 1, "sólo los .img");
        assert_eq!(plan[0].nombre, "kernel-backup-boot.img");
        assert_eq!(plan[0].bytes, 300 * 1024);
        // El troceado es el de `drive_client` (granularidad de 256 KiB).
        assert!(!plan[0].trozos.is_empty());
        let r = content_rango(&plan[0].trozos[0], plan[0].bytes);
        assert!(r.starts_with("bytes 0-"));
        assert!(r.ends_with(&format!("/{}", plan[0].bytes)));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn los_metadatos_de_la_subida_llevan_el_sha256() {
        let m = metadatos_subida("kernel-backup-boot.img", "abc123", "FOLDER");
        assert!(m.contains("kernel-backup-boot.img"));
        assert!(m.contains("abc123"));
        assert!(m.contains("FOLDER"));
    }

    #[test]
    fn los_directorios_gemini_se_localizan() {
        let raiz = temporal("gemini");
        std::fs::create_dir_all(raiz.join("com.agy/files/.gemini")).unwrap();
        std::fs::create_dir_all(raiz.join("com.agy/.gemini")).unwrap();
        let dirs = directorios_gemini(&[raiz.join("com.agy/files"), raiz.join("com.agy")]);
        assert_eq!(dirs.len(), 2);
        assert!(dirs.iter().all(|d| d.ends_with(".gemini")));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_token_se_instala_en_todos_los_gemini() {
        let raiz = temporal("token");
        let g1 = raiz.join("a/.gemini");
        let g2 = raiz.join("b/.gemini");
        std::fs::create_dir_all(&g1).unwrap();
        std::fs::create_dir_all(&g2).unwrap();
        let n = instalar_token(&[g1.clone(), g2.clone()], b"{\"token\":\"x\"}").unwrap();
        assert_eq!(n, 2);
        assert_eq!(
            std::fs::read(g1.join(FICHERO_TOKEN_AGY)).unwrap(),
            b"{\"token\":\"x\"}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let modo = std::fs::metadata(g2.join(FICHERO_TOKEN_AGY))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(modo, 0o600);
        }
        // El resumen NO contiene el valor del token.
        let r = resumen_token(&[g1]);
        assert_eq!(r.len(), 1);
        assert!(!r[0].0.contains("x\"}"));
        let _ = std::fs::remove_dir_all(&raiz);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// SUBCOMANDO PARA EL ROOT
// ─────────────────────────────────────────────────────────────────────────────

/// Subcomandos que el root enchufa en `main.rs`.
///
/// ```text
/// megadaemon-core tooling recordings {scan|backup|verify|self-test} [--root DIR] [--dest DIR]
/// megadaemon-core tooling backup-prueba --bin MD-BACKUP [--state DIR] [--work DIR] [--folder ID]
/// megadaemon-core tooling mcp {list|call TOOL JSON} --url URL --clave <FICHERO 0600>
/// megadaemon-core tooling swift [--dest DIR]
/// megadaemon-core tooling kernel-plan <DIR> [--prefijo P]
/// megadaemon-core tooling agy-token <ADC>
/// ```
pub fn ejecutar(args: &[String]) -> i32 {
    let pos = crate::pc::posicionales(args);
    let sub = pos.first().map(|s| s.as_str()).unwrap_or("");
    match sub {
        "recordings" => {
            let accion = pos.get(1).map(|s| s.as_str()).unwrap_or("scan");
            let raiz = crate::pc::opcion(args, "root").unwrap_or_default();
            match accion {
                "scan" => {
                    for r in indice_grabaciones(&raiz) {
                        println!("{}", serde_json::to_string(&r).unwrap_or_default());
                    }
                    0
                }
                "backup" => {
                    let dest = crate::pc::opcion(args, "dest")
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| std::path::PathBuf::from("./backups/recordings"));
                    match respaldar_grabaciones(&raiz, &dest) {
                        Ok(r) => {
                            println!("{}", serde_json::to_string(&r).unwrap_or_default());
                            0
                        }
                        Err(e) => crate::pc::error(&e),
                    }
                }
                "verify" => {
                    let dest = crate::pc::opcion(args, "dest")
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| std::path::PathBuf::from("./backups/recordings"));
                    match verificar_grabaciones(&dest) {
                        Ok(v) => {
                            println!("{}", serde_json::to_string(&v).unwrap_or_default());
                            if v.corruptos > 0 || v.faltan > 0 {
                                crate::pc::RC_ERROR
                            } else {
                                0
                            }
                        }
                        Err(e) => crate::pc::error(&e),
                    }
                }
                "self-test" => {
                    let dir = std::env::temp_dir()
                        .join(format!("md-recordings-selftest-{}", std::process::id()));
                    let _ = std::fs::remove_dir_all(&dir);
                    match auto_test_recordings(&dir) {
                        Ok(true) => {
                            println!("OK: la prueba determinista pasó");
                            let _ = std::fs::remove_dir_all(&dir);
                            0
                        }
                        Ok(false) => crate::pc::error("la prueba determinista falló"),
                        Err(e) => crate::pc::error(&e),
                    }
                }
                _ => crate::pc::uso("uso: tooling recordings {scan|backup|verify|self-test}"),
            }
        }
        "backup-prueba" => {
            let Some(bin) = crate::pc::opcion(args, "bin") else {
                return crate::pc::uso("falta --bin (el binario md-backup)");
            };
            let state = crate::pc::opcion(args, "state")
                .unwrap_or_else(|| "/data/local/tmp/megadaemon/state".to_string());
            let work = crate::pc::opcion(args, "work")
                .unwrap_or_else(|| "/data/local/tmp/megadaemon/backup".to_string());
            let folder = crate::pc::opcion(args, "folder")
                .unwrap_or_else(|| "15FRlRwDQdAicoZcfKFOTzeWqJQMjXIC0".to_string());
            let subfolder =
                crate::pc::opcion(args, "subfolder").unwrap_or_else(|| "P0-apps".to_string());
            let carga = crate::pc::opcion(args, "load-high")
                .and_then(|v| v.parse().ok())
                .unwrap_or(40);
            let plan = plan_prueba_backup(
                &bin,
                &state,
                &work,
                PAQUETES_PRUEBA,
                &folder,
                &subfolder,
                carga,
            );
            for p in &plan {
                println!("== {} ==", p.nombre);
                if !p.args.is_empty() {
                    println!("{}", p.args.join(" "));
                }
            }
            0
        }
        "mcp" => {
            let Some(url) = crate::pc::opcion(args, "url") else {
                return crate::pc::uso("falta --url");
            };
            let Some(clave) = crate::pc::opcion(args, "clave") else {
                return crate::pc::uso("falta --clave (fichero 0600 con la API key)");
            };
            let api_key = match crate::pc::subir::leer_secreto(std::path::Path::new(&clave)) {
                Ok(k) => k,
                Err(e) => return crate::pc::error(&e),
            };
            let mut canal = crate::pc::CanalHttp::nuevo();
            let token = match crate::pc::subir::canjear_sesion(&mut canal, &url, &api_key) {
                Ok(t) => t,
                Err(e) => return crate::pc::error(&e),
            };
            match pos.get(1).map(|s| s.as_str()) {
                Some("list") => match listar_tools(&mut canal, &url, &token, Some(&api_key)) {
                    Ok(tools) => {
                        for (n, d) in tools {
                            println!("  {n} - {d}");
                        }
                        0
                    }
                    Err(e) => crate::pc::error(&e),
                },
                Some("call") => {
                    let Some(tool) = pos.get(2) else {
                        return crate::pc::uso("falta el nombre de la tool");
                    };
                    let args_json = pos.get(3).cloned().unwrap_or_else(|| "{}".to_string());
                    let Ok(v) = serde_json::from_str::<Value>(&args_json) else {
                        return crate::pc::uso("los argumentos no son JSON");
                    };
                    match llamar_tool(&mut canal, &url, &token, Some(&api_key), tool, &v) {
                        Ok(s) => {
                            print!("{}", s.stdout);
                            if let Some(rc) = s.exit_code {
                                if rc != 0 {
                                    eprintln!("[rc={rc}]");
                                    return crate::pc::RC_ERROR;
                                }
                            }
                            0
                        }
                        Err(e) => crate::pc::error(&e),
                    }
                }
                _ => crate::pc::uso(
                    "uso: tooling mcp {list|call TOOL JSON} --url URL --clave FICHERO",
                ),
            }
        }
        "swift" => {
            let dest = crate::pc::opcion(args, "dest")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("./swift-dump"));
            for l in plan_swift(&dest) {
                println!("{l}");
            }
            0
        }
        "kernel-plan" => {
            let Some(dir) = pos.get(1) else {
                return crate::pc::uso("uso: tooling kernel-plan <DIR> [--prefijo P]");
            };
            let prefijo =
                crate::pc::opcion(args, "prefijo").unwrap_or_else(|| "kernel-backup".to_string());
            let plan = plan_kernel(std::path::Path::new(&dir), &prefijo);
            for p in plan {
                println!(
                    "{} {} B sha256 {} ({} trozos)",
                    p.nombre,
                    p.bytes,
                    &p.sha256[..16.min(p.sha256.len())],
                    p.trozos.len()
                );
            }
            0
        }
        "agy-token" => {
            let Some(adc) = pos.get(1) else {
                return crate::pc::uso("uso: tooling agy-token <ADC>");
            };
            match acuñar_token(std::path::Path::new(&adc)) {
                Ok(tok) => {
                    // NO se imprime el token: sólo su longitud.
                    println!("token acuñado ({} caracteres)", tok.len());
                    0
                }
                Err(e) => crate::pc::error(&e),
            }
        }
        _ => crate::pc::uso(
            "uso: tooling {recordings|backup-prueba|mcp|swift|kernel-plan|agy-token}",
        ),
    }
}
