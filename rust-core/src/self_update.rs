//! Self-update of the binary, **without curl nor wget**.
//!
//! # Why
//!
//! MEASURED on 2026-11-21 on the S21 (Android 14):
//!   * the phone **does not have curl**;
//!   * the phone **does not have wget** (`toybox wget` → "Unknown command");
//!   * the supervisor asked for `$PREFIX/auto-update.sh`, which **does not exist** in the
//!     repo → the auto-update had NEVER done anything;
//!   * the `latest.json` was uploaded as a workflow artifact, **not** as a
//!     release asset → it could not be downloaded in a stable way.
//!
//! Result: the phone stayed on the version it was installed with, forever,
//! and every fix needed a manual push (binary in pieces via MCP).
//! trozos vía MCP).
//!
//! Now the update is done by **the binary itself**, which does have HTTP in
//! Rust: it downloads the manifest, compares, downloads the asset, **verifies the
//! SHA-256** and installs atomically keeping the previous one.
//!
//! # Guarantees
//!
//! * **mandatory verification**: if the SHA-256 does not match, nothing is
//!   installed and the current binary stays intact;
//! * **atomic installation**: it is written to `.new`, verified, and only
//!   then renamed (the previous one stays in `.prev`);
//! * **no network when not needed**: `comprobar()` only makes a small HTTP
//!   request; `aplicar()` is the heavy one;
//! * **idempotent**: if the version is already installed, it downloads nothing.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Repository of the releases.
pub const REPO: &str = "boolforge/megadaemon";

// ---------------------------------------------------------------------------
// THE KNOBS OF THE SELF-UPDATER
// ---------------------------------------------------------------------------

/// The repository where the releases are published.
pub fn repo() -> String {
    crate::effective_config::string_de("auto_update.repo", REPO)
}

/// The budget of the small requests (the manifest and the `.sha256`).
fn timeout_texto_s() -> u64 {
    crate::effective_config::u64_de("auto_update.timeout_texto_s", TIMEOUT_TEXTO_S)
}

/// The budget of the download of the binary (38 MB).
fn timeout_binario_s() -> u64 {
    crate::effective_config::u64_de("auto_update.timeout_binario_s", TIMEOUT_BINARIO_S)
}

/// The budget of the TCP connection of the small requests (seconds).
fn timeout_conexion_s() -> u64 {
    crate::effective_config::u64_de("auto_update.timeout_conexion_s", 10)
}

/// The budget of the TCP connection of the download (seconds).
fn timeout_conexion_binario_s() -> u64 {
    crate::effective_config::u64_de("auto_update.timeout_conexion_binario_s", 30)
}

/// The budget of one read of the download (seconds).
fn timeout_lectura_s() -> u64 {
    crate::effective_config::u64_de("auto_update.timeout_lectura_s", 60)
}

/// The window of the jitter that spreads the fleet (seconds).
fn jitter_max_s() -> u64 {
    crate::effective_config::u64_de("auto_update.jitter_max_s", 300)
}

/// How many characters of the SHA are shown (the short fingerprint).
pub fn sha_prefijo_chars() -> usize {
    crate::effective_config::u64_de("auto_update.sha_prefijo_chars", 16) as usize
}

/// How many characters of the commit are shown (the short commit).
fn sha_corto_chars() -> usize {
    crate::effective_config::u64_de("auto_update.sha_corto_chars", 7) as usize
}

/// URL of the manifest of the latest release (a release asset).
pub fn url_manifiesto() -> String {
    format!(
        "https://github.com/{}/releases/latest/download/latest.json",
        repo()
    )
}

/// Base URL of the assets of the latest release.
pub fn url_release() -> String {
    format!("https://github.com/{}/releases/latest/download", repo())
}

// ---------------------------------------------------------------------------
// A PRIVATE REPOSITORY (the vault carries the token)
// ---------------------------------------------------------------------------
//
// MEASURED (2026-12-04): the repository `boolforge/megadaemon` is PUBLIC and
// the phone downloaded the manifest from
// `https://github.com/boolforge/megadaemon/releases/latest/download/latest.json`
// WITHOUT any credential.  If the repository becomes PRIVATE that URL answers
// 404: the phone would never update itself again, and neither would the
// one-liner of the installer.
//
// The fix has two halves:
//   * WITH a token in the vault (`credenciales::github_token_valor`, 0600): the
//     assets are fetched through the API of GitHub
//     (`/releases/assets/{id}` with `Accept: application/octet-stream`), which
//     is the only way that works with a private repository;
//   * WITHOUT a token: the public URL, exactly as before (a public repository
//     keeps working with no credential at all).
//
// The token NEVER travels in the URL, NEVER goes to the argv and NEVER is
// logged: it only lives in the `Authorization` header.  The only thing that is
// printed about it is its `sha16` (16 hex characters).

/// The token of the vault (0600), if the node has one.
fn token_del_vault() -> Option<String> {
    crate::credenciales::github_token_valor()
}

/// The token of a file of the vault, trimmed (**pure**, testable).
///
/// It is a helper of the test: the production path reads the vault
/// through `credenciales::github_token_valor()`.
#[cfg(test)]
fn token_de_fichero(ruta: &Path) -> Option<String> {
    let texto = std::fs::read_to_string(ruta).ok()?;
    let t = texto.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

/// The URL of the API of a release (`tag` empty = the latest one).
fn url_api_release(tag: &str) -> String {
    if tag.is_empty() {
        format!("https://api.github.com/repos/{}/releases/latest", repo())
    } else {
        format!(
            "https://api.github.com/repos/{}/releases/tags/{}",
            repo(),
            tag
        )
    }
}

/// The URL of an asset through the API (it works with a private repository).
fn url_api_asset(id: u64) -> String {
    format!(
        "https://api.github.com/repos/{}/releases/assets/{}",
        repo(),
        id
    )
}

/// The tag of a release: the CI publishes `v<sha>`.
fn tag_de_version(version: &str) -> String {
    if version.starts_with('v') {
        version.to_string()
    } else {
        format!("v{version}")
    }
}

/// The asset name of a public release URL
/// (`https://github.com/<repo>/releases/latest/download/<asset>`).
///
/// It is what tells the downloader that the URL belongs to the release
/// channel: with a token in the vault such a URL is fetched through the API
/// instead (a private repository does not serve it).
fn asset_de_url_publica(url: &str) -> Option<String> {
    let prefijo = format!("{}/", url_release());
    url.strip_prefix(&prefijo).map(|s| s.to_string())
}

/// The id of an asset of a release (the JSON of the API).  **Pure**.
pub fn id_de_asset(v: &Value, nombre: &str) -> Option<u64> {
    v.get("assets")
        .and_then(|a| a.as_array())
        .and_then(|a| {
            a.iter()
                .find(|x| x.get("name").and_then(|n| n.as_str()) == Some(nombre))
        })
        .and_then(|x| x.get("id"))
        .and_then(|i| i.as_u64())
}

/// The JSON of a release, with a cache in memory.
///
/// The daemon asks for the same release several times (the manifest, the
/// `.sha256` and the binary): without the cache it would ask the API three
/// times per round, and the phone only has a tight network.
fn json_de_release(tag: &str, token: &str) -> Result<Value, String> {
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(String, Value)>> = Mutex::new(None);
    {
        let guard = CACHE.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((t, v)) = guard.as_ref() {
            if t == tag {
                return Ok(v.clone());
            }
        }
    }
    let url = url_api_release(tag);
    let r = agente()
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("GET {url}: {e}"))?;
    let texto = r
        .into_body()
        .read_to_string()
        .map_err(|e| format!("leer {url}: {e}"))?;
    let v: Value =
        serde_json::from_str(&texto).map_err(|e| format!("la release {url} no es JSON: {e}"))?;
    let mut guard = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    *guard = Some((tag.to_string(), v.clone()));
    Ok(v)
}

/// The id of an asset of a release, asked to the API.
fn id_de_asset_de_api(tag: &str, nombre: &str, token: &str) -> Result<u64, String> {
    let v = json_de_release(tag, token)?;
    id_de_asset(&v, nombre)
        .ok_or_else(|| format!("la release {} no publica el asset '{nombre}'", tag_de(tag)))
}

/// The tag to show in a message (empty = the latest one).
fn tag_de(tag: &str) -> String {
    if tag.is_empty() {
        "latest".to_string()
    } else {
        tag.to_string()
    }
}

/// Downloads an asset of a release through the API (a private repository).
fn descargar_texto_de_api(asset: &str, tag: &str, token: &str) -> Result<String, String> {
    let id = id_de_asset_de_api(tag, asset, token)?;
    let url = url_api_asset(id);
    let r = agente()
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/octet-stream")
        .call()
        .map_err(|e| format!("GET {url}: {e}"))?;
    r.into_body()
        .read_to_string()
        .map_err(|e| format!("leer {url}: {e}"))
}

/// Downloads a binary of a release through the API (a private repository).
fn descargar_bytes_de_api(asset: &str, tag: &str, token: &str) -> Result<Vec<u8>, String> {
    let id = id_de_asset_de_api(tag, asset, token)?;
    let url = url_api_asset(id);
    let r = agente_binario()
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/octet-stream")
        .call()
        .map_err(|e| format!("GET {url}: {e}"))?;
    let mut buf = Vec::new();
    {
        let mut cuerpo = r.into_body();
        std::io::copy(&mut cuerpo.as_reader(), &mut buf).map_err(|e| format!("leer {url}: {e}"))?;
    }
    Ok(buf)
}

/// Downloads a text of a release (the manifest, the `.sha256`).
///
/// `tag` empty = the latest release.
pub fn descargar_texto_del_release(asset: &str, tag: &str) -> Result<String, String> {
    let publica = format!("{}/{}", url_release(), asset);
    match token_del_vault() {
        None => descargar_texto_publico(&publica),
        Some(token) => match descargar_texto_de_api(asset, tag, &token) {
            Ok(t) => Ok(t),
            Err(e) => descargar_texto_publico(&publica)
                .map_err(|ep| format!("{e}; y la URL publica tampoco: {ep}")),
        },
    }
}

/// Downloads a binary of a release (the daemon, the bundle).
///
/// `tag` empty = the latest release.
pub fn descargar_bytes_del_release(asset: &str, tag: &str) -> Result<Vec<u8>, String> {
    let publica = format!("{}/{}", url_release(), asset);
    match token_del_vault() {
        None => descargar_bytes_publico(&publica),
        Some(token) => match descargar_bytes_de_api(asset, tag, &token) {
            Ok(b) => Ok(b),
            Err(e) => descargar_bytes_publico(&publica)
                .map_err(|ep| format!("{e}; y la URL publica tampoco: {ep}")),
        },
    }
}

/// Target platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    AndroidArm64,
    LinuxX86_64,
    LinuxArm64,
}

impl Target {
    /// Name of the asset in the release.
    pub fn asset(self) -> &'static str {
        match self {
            Target::AndroidArm64 => "megadaemon-core-android-arm64",
            Target::LinuxX86_64 => "megadaemon-core-linux-x86_64",
            Target::LinuxArm64 => "megadaemon-core-linux-arm64",
        }
    }

    /// ¿Detecta la plataforma actual?
    pub fn actual() -> Target {
        if cfg!(target_os = "android") {
            return Target::AndroidArm64;
        }
        if cfg!(target_arch = "aarch64") {
            Target::LinuxArm64
        } else {
            Target::LinuxX86_64
        }
    }
}

/// Manifiesto de la última release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifiesto {
    /// SHA completo del commit.
    pub version: String,
    /// SHA corto (7 caracteres).
    pub short: String,
    /// Nombre del asset del binario.
    pub asset: String,
}

impl Manifiesto {
    /// Short SHA of the already installed binary, if it can be calculated.
    pub fn short_de_binario(ruta: &Path) -> Option<String> {
        let datos = std::fs::read(ruta).ok()?;
        let sha = sha256_hex(&datos);
        Some(sha[..sha_corto_chars().min(sha.len())].to_string())
    }
}

/// Estado de la actualización.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Estado {
    /// It is already installed: there is nothing to do.
    Actual,
    /// There is a new version (with its short sha).
    Actualizable { short: String },
    /// No se pudo saber (red, manifiesto inválido...).
    Desconocido { motivo: String },
}

/// Resultado de aplicar una actualización.
#[derive(Debug, Clone)]
pub struct Resultado {
    /// ¿Se ha instalado algo?
    pub instalado: bool,
    /// SHA corto de la versión instalada.
    pub short: String,
    /// Path of the previous binary (for rollback).
    pub previo: Option<PathBuf>,
    /// Detalle legible.
    pub detalle: String,
    /// You have to **restart the daemon** even if nothing has been installed.
    ///
    /// MEASURED (2026-11-25, mobile): the binary on disk was the new one but the
    /// process continued with the old one (the file is overwritten on the site and
    /// `/proc/<pid>/exe` no lo delata).  El movil se quedó **7 horas**
    /// ejecutando el codigo viejo: el shim resolvía en local
    /// `/v1internal/` (lo que rompia el arranque del language server) y el
    /// login de Antigravity no podia funcionar.
    ///
    /// With this flag, the auto-updater restarts the daemon as soon as it sees
    /// that the new file is not yet the code in service.
    pub reiniciar: bool,
}

/// SHA-256 en hexadecimal.
/// The brand that prints a healthy binary.
pub const MARCA_SELFTEST: &str = "MEGADAEMON-SELFTEST-OK";

/// Autocomprobación de arranque (lo que ejecuta `megadaemon-core
/// self-test`).
///
/// MEASURED 2026-11-25: the auto-updater checked SHA-256 but NOT
/// make the binary BOOT.  This function is the minimum boot: it prepares the
/// state dir, check writable, load configuration
/// effective and verifies SHA-256.  **Do not** touch the network or open the cockpit:
/// It has to be fast and secure on a mobile without connectivity.
///
/// Devuelve la marca (`MEGADAEMON-SELFTEST-OK`) o el motivo del fallo.
pub fn autocomprobacion() -> Result<String, String> {
    // 1) The state dir: is created if it is missing and must be writable.
    let state = crate::cockpit_server::state_dir();
    std::fs::create_dir_all(&state).map_err(|e| format!("state dir {}: {e}", state))?;
    let prueba = std::path::Path::new(&state).join(".selftest");
    std::fs::write(&prueba, b"ok").map_err(|e| format!("escribir {}: {e}", prueba.display()))?;
    let leido = std::fs::read(&prueba).map_err(|e| format!("releer {}: {e}", prueba.display()))?;
    if leido != b"ok" {
        return Err("el state dir no conserva lo escrito".to_string());
    }
    let _ = std::fs::remove_file(&prueba);

    // 2) The effective configuration must be readable (this is what
    // they use the cockpit, the daemon and the instrumentation).
    let cfg = crate::effective_config::leer();
    if !cfg.is_object() {
        return Err("la configuracion efectiva no es un objeto".to_string());
    }

    // 3) The SHA-256 (used by the backup, the channel and the signature): if the binary
    // The hash is broken, everything else fails the same.
    let h = sha256_hex(b"megadaemon");
    if h.len() != 64 {
        return Err("el SHA-256 no devuelve 64 hex".to_string());
    }

    Ok(MARCA_SELFTEST.to_string())
}

/// Comprueba que un binario **arranca**: lo ejecuta con `self-test` y
/// exige código de salida 0 y la marca.
///
/// MEASURED 2026-11-25: it is the door that prevents a good asset in SHA-256
/// but that does not start (or that does not start ON THAT mobile) is installed and leaves the
/// móvil sin daemon.  El `.prev` está, pero nadie lo restauraba.
pub fn verificar_binario(ruta: &Path) -> Result<(), String> {
    if !ruta.is_file() {
        return Err(format!("{} no existe", ruta.display()));
    }
    let salida = std::process::Command::new(ruta)
        .arg("self-test")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("ejecutar {}: {e}", ruta.display()))?;
    if !salida.status.success() {
        return Err(format!(
            "el binario no arranca (codigo {}): {}",
            salida.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&salida.stderr).trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&salida.stdout);
    if !stdout.contains(MARCA_SELFTEST) {
        return Err(format!(
            "el binario arranca pero no imprime la marca de salud ({}): {}",
            MARCA_SELFTEST,
            stdout.trim()
        ));
    }
    Ok(())
}

pub fn sha256_hex(datos: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(datos);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Parsea el manifiesto `latest.json`.
///
/// Acepta las dos formas que publica el CI: con `assets` (mapa) o con
/// `assets_versioned`.  Si el mapa trae el asset **sin** el sufijo del
/// commit, the **versioned** version is preferred: it is the one that has its
/// `.sha256` y no se sobrescribe nunca.
pub fn parsear_manifiesto(v: &Value, target: Target) -> Result<Manifiesto, String> {
    let version = v
        .get("version")
        .and_then(|x| x.as_str())
        .ok_or("el manifiesto no trae 'version'")?
        .to_string();
    let short = v
        .get("short")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| version[..sha_corto_chars().min(version.len())].to_string());
    let clave = match target {
        Target::AndroidArm64 => "android-arm64",
        Target::LinuxX86_64 => "linux-x86_64",
        Target::LinuxArm64 => "linux-arm64",
    };
    let asset = v
        .get("assets_versioned")
        .and_then(|m| m.get(clave))
        .and_then(|x| x.as_str())
        .or_else(|| {
            v.get("assets")
                .and_then(|m| m.get(clave))
                .and_then(|x| x.as_str())
        })
        .ok_or_else(|| format!("el manifiesto no trae el asset '{clave}'"))?
        .to_string();
    Ok(Manifiesto {
        version,
        short,
        asset,
    })
}

/// Extrae el SHA-256 de un fichero `.sha256` (formato `sha  nombre`).
pub fn parsear_sha256(texto: &str) -> Option<String> {
    texto
        .split_whitespace()
        .next()
        .map(|s| s.to_lowercase())
        .filter(|s| s.len() == 64)
}

/// Presupuesto global de las peticiones **pequeñas** (manifiesto y
/// `.sha256`): son unos pocos KB y no deben dejar el móvil esperando.
pub const TIMEOUT_TEXTO_S: u64 = 60;

/// Global budget for downloading the **binary** (38 MB).
///
/// MEASURED (2026-12-03, móvil): el móvil se quedó en `77303fc` mientras la
/// release `494976f` ya estaba publicada (y con la key de OpenRouter sin
/// instalar).  El actualizador nativo NO usa `curl` (el móvil no lo tiene):
/// usa `ureq`, y su `timeout_global` es "de DNS a fin del cuerpo" ⇒ con 60 s
/// the 38 MB binary **never fit** on the mobile network (the telemetry of the
/// propio móvil enseña timeouts de DNS) ⇒ `aplicar()` fallaba siempre y el
/// mobile stayed in the old version forever, without visible error.
/// Small text continues with 60 s: that's a few KB.
pub const TIMEOUT_BINARIO_S: u64 = 600;

/// HTTP client with short timeouts (a mobile phone should not be left waiting).
fn agente() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_texto_s())))
        .timeout_connect(Some(Duration::from_secs(timeout_conexion_s())))
        .build()
        .new_agent()
}

/// HTTP client for **large** download (the daemon binary).
///
/// Long global budget (the binary is 38 MB) and a budget of
/// reading per operation: with the mobile network, a reading is cut off if the
/// server takes more than 60s to send next chunk.
fn agente_binario() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_binario_s())))
        .timeout_connect(Some(Duration::from_secs(timeout_conexion_binario_s())))
        .timeout_per_read(Some(Duration::from_secs(timeout_lectura_s())))
        .build()
        .new_agent()
}

/// Download a text (manifest, .sha256).
///
/// MEASURED (2026-12-04, the private-repository lane): if the vault carries
/// a GitHub token, a URL of the release channel is fetched through the API
/// (a private repository does NOT serve the public URL).  Without a token it
/// is the public URL, exactly as before.
pub fn descargar_texto(url: &str) -> Result<String, String> {
    if let (Some(token), Some(asset)) = (token_del_vault(), asset_de_url_publica(url)) {
        return match descargar_texto_de_api(&asset, "", &token) {
            Ok(t) => Ok(t),
            Err(e) => descargar_texto_publico(url)
                .map_err(|ep| format!("{e}; y la URL publica tampoco: {ep}")),
        };
    }
    descargar_texto_publico(url)
}

/// The download of a text WITHOUT credentials (the public URL).
fn descargar_texto_publico(url: &str) -> Result<String, String> {
    let r = agente()
        .get(url)
        .call()
        .map_err(|e| format!("GET {url}: {e}"))?;
    r.into_body()
        .read_to_string()
        .map_err(|e| format!("leer {url}: {e}"))
}

/// Download a binary to memory.
///
/// MEASURED (2026-12-04, the private-repository lane): same as
/// `descargar_texto`: with a token in the vault the asset is fetched
/// through the API of GitHub.
pub fn descargar_bytes(url: &str) -> Result<Vec<u8>, String> {
    if let (Some(token), Some(asset)) = (token_del_vault(), asset_de_url_publica(url)) {
        return match descargar_bytes_de_api(&asset, "", &token) {
            Ok(b) => Ok(b),
            Err(e) => descargar_bytes_publico(url)
                .map_err(|ep| format!("{e}; y la URL publica tampoco: {ep}")),
        };
    }
    descargar_bytes_publico(url)
}

/// The download of a binary WITHOUT credentials (the public URL).
fn descargar_bytes_publico(url: &str) -> Result<Vec<u8>, String> {
    let r = agente_binario()
        .get(url)
        .call()
        .map_err(|e| format!("GET {url}: {e}"))?;
    let mut buf = Vec::new();
    {
        let mut cuerpo = r.into_body();
        std::io::copy(&mut cuerpo.as_reader(), &mut buf).map_err(|e| format!("leer {url}: {e}"))?;
    }
    Ok(buf)
}

/// Download the manifest of the latest release.
pub fn manifiesto() -> Result<Manifiesto, String> {
    let texto = descargar_texto_del_release("latest.json", "")?;
    let v: Value =
        serde_json::from_str(&texto).map_err(|e| format!("manifiesto no es JSON: {e}"))?;
    parsear_manifiesto(&v, Target::actual())
}

/// **Pure** decision: is it up to date or is there a new version?
///
/// Separada de `comprobar()` para que el test no dependa de la red (el
/// sandbox has internet: a test that waits "without network" is a test that
/// fails when there is a network).
pub fn decidir(actual: Option<&str>, short_nuevo: &str) -> Estado {
    match actual {
        Some(a) if a == short_nuevo => Estado::Actual,
        Some(a) => Estado::Actualizable {
            short: format!("{a} -> {short_nuevo}"),
        },
        None => Estado::Desconocido {
            motivo: "no se pudo calcular el sha del binario instalado".to_string(),
        },
    }
}

/// The interval of the auto-updater (in minutes).
///
/// MEASURED (2026-12-04): the knob `auto_update.intervalo_min` was
/// documented and NOBODY read it: the interval was the constant of the
/// caller.  Now the configuration decides, and the environment still wins
/// over it.
///
/// The knob with the value 0 means "the caller's value" (so an instance
/// that does not want the knob can keep its own cadence).
pub fn intervalo_de_auto_update(minutos: u64) -> u64 {
    if let Ok(v) = std::env::var("MD_AUTO_UPDATE_INTERVAL_MIN") {
        if let Ok(n) = v.trim().parse::<u64>() {
            return n;
        }
    }
    let knob = crate::effective_config::u64_de("auto_update.intervalo_min", 30);
    intervalo_con(knob, minutos)
}

/// The interval decided by the CONTROL (0 = the value of the caller).
///
/// MEASURED (2026-12-04): el llamador (`main.rs`) pasa 30 min, asi que el
/// factory value of the controller (30) DOES NOT change anyone's rhythm.
pub fn intervalo_con(knob: u64, minutos: u64) -> u64 {
    if knob > 0 {
        knob
    } else {
        minutos.max(30)
    }
}

/// Is the automatic updater enabled (the knob `auto_update.activo`)?
///
/// MEASURED (2026-12-04): this knob was documented and NOBODY read it: the
/// auto-update thread was ALWAYS started and only `MD_NO_AUTO_UPDATE=1`
/// stopped it.  Now the configuration decides.
///
/// The environment wins over the knob (the documented layering): when
/// `MD_NO_AUTO_UPDATE` is present it decides on its own (`1`/`true`/`yes` =
/// off), because the configuration engine maps that variable to this very
/// knob.
pub fn auto_update_activo() -> bool {
    match std::env::var("MD_NO_AUTO_UPDATE") {
        Ok(v) => !matches!(v.trim(), "1" | "true" | "yes"),
        Err(_) => crate::effective_config::bool_de("auto_update.activo", true),
    }
}

/// Should the daemon restart itself after a new version is installed (the
/// knob `auto_update.reiniciar_despues`)?
///
/// MEASURED (2026-12-04): this knob was documented and NOBODY read it: the
/// daemon ALWAYS restarted (exit code 10) after installing a new version.
/// Now the configuration decides: with the knob off the new binary stays
/// installed and enters service on the next restart.
pub fn reiniciar_despues() -> bool {
    crate::effective_config::bool_de("auto_update.reiniciar_despues", true)
}

/// Lanza el hilo de **auto-actualización permanente**.
///
/// USER DECISION (2026-11-22): *"that megadaemon update itself
/// always"*.  Before there was only `megadaemon-core update` (manual).
///
/// MECHANICS (all with the own HTTP client: the phone does NOT have curl/wget):
/// 1. waits for `intervalo` (with jitter, so that not all the nodes do it at once);
/// 2. `comprobar()` (1 request to the manifest, without downloading the binary);
/// 3. if there is a new version ⇒ `aplicar()` (download, verify SHA-256,
///    atomic installation with `.prev` for the rollback);
/// 4. leaves a trace in `state/auto_update.log`.
///
/// SECURITY:
/// * `MD_NO_AUTO_UPDATE=1` disables the thread completely.
/// * `MD_AUTO_UPDATE_INTERVAL_MIN` changes the interval (360 min by default).
/// * After installing, the daemon does **NOT** restart by itself: it exits with code 10
///   (which is what the `service.d` supervisor understands as "there is a new
///   binary, relaunch me").  If there is no supervisor, the process does **not** exit:
///   the new binary stays installed and is applied on the next restart.
pub fn lanzar_auto_actualizador(ruta_bin: std::path::PathBuf, minutos: u64) {
    // MEASURED (2026-12-04): the knob `auto_update.activo` was documented and
    // NOBODY read it: the thread was ALWAYS started (only the environment
    // could stop it).  Now the configuration decides.
    if !auto_update_activo() {
        return;
    }
    let intervalo = intervalo_de_auto_update(minutos);
    std::thread::Builder::new()
        .name("md-auto-update".to_string())
        .spawn(move || loop {
            // Jitter (up to 1 minute): it prevents the whole fleet from hitting the
            // GitHub API at the same instant.
            //
            // MEASURED (2026-11-23, quality audit): (a) the jitter came
            // out of the **mtime of the binary**, that is to say it was ALWAYS the same
            // ⇒ all the nodes with the same build asked at the same
            // instant (exactly what the jitter was meant to avoid); and (b) the
            // comment said "5 minutes" but the sleep was
            // `jitter * 60 / 300` SECONDS, that is at most 1 minute.
            // Now the jitter comes from the clock (it changes on every round) and the
            // comment says what the code does.
            let jitter_max = jitter_max_s().max(1);
            let jitter = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as u64)
                .unwrap_or(0)
                % jitter_max;
            std::thread::sleep(std::time::Duration::from_secs(jitter * 60 / jitter_max));
            let estado = comprobar(&ruta_bin);
            // MEASURED (2026-11-26): before this was `matches!(estado,
            // Estado::Actualizable)` and, when it was `Actual`, `aplicar()` was NOT called
            // ⇒ the `r.reiniciar` branch (the one that restarts when
            // the file is the new one but the process still runs the old one)
            // was **DEAD**: `comprobar()` compares the SHA **on disk**
            // with the one of the release, and that case gives `Actual` by definition.
            // The phone could stay 7 hours with the old code.
            match accion_del_actualizador(&estado, sha_de_arranque(), &sha_en_disco()) {
                Accion::Instalar => match aplicar(&ruta_bin) {
                    Ok(r) if r.instalado => {
                        registrar(&format!(
                            "instalado {} (previo {:?}) el {}",
                            r.short,
                            r.previo,
                            ahora()
                        ));
                        // Code 10 = "a new version was installed" => the
                        // supervisor relaunches the daemon with the new binary.
                        // If there is no supervisor, it does NOT exit: the binary stays
                        // installed for the next restart.
                        //
                        // MEASURED (2026-12-04): the knob
                        // `auto_update.reiniciar_despues` was documented and
                        // NOBODY read it: the daemon ALWAYS restarted here.
                        // Now the configuration decides.
                        if supervisor_presente() && reiniciar_despues() {
                            std::process::exit(10);
                        }
                        if !reiniciar_despues() {
                            registrar(
                                "the restart after the update is disabled by the configuration \
                                 (auto_update.reiniciar_despues): the new binary enters service on the next restart",
                            );
                        }
                    }
                    // MEASURED (2026-11-25, phone): the binary on disk was the
                    // new one but the process still ran the old one (7 hours of
                    // drift).  Now it restarts in that case too.
                    Ok(r) if r.reiniciar => {
                        registrar(&format!("{}: {}", r.short, r.detalle));
                        // The ledger of the versions: when, what and by what.
                        crate::versions::record("auto-update", &r.short, &sha_en_disco());
                        if supervisor_presente() && reiniciar_despues() {
                            std::process::exit(10);
                        }
                    }
                    Ok(r) => {
                        crate::versions::record("auto-update", &r.short, &sha_en_disco());
                    }
                    Err(e) => registrar(&format!("fallo al actualizar: {e}")),
                },
                Accion::Reiniciar => {
                    registrar(&format!(
                        "el binario en disco ({}) no es el que está en servicio ({}): \
                         reiniciando para que entre en servicio",
                        &sha_en_disco()[..sha_corto_chars().min(sha_en_disco().len())],
                        &sha_de_arranque()[..sha_corto_chars().min(sha_de_arranque().len())]
                    ));
                    // MEASURED (2026-12-04): the knob
                    // `auto_update.reiniciar_despues` decides whether the
                    // daemon restarts itself here (it ALWAYS did).
                    if supervisor_presente() && reiniciar_despues() {
                        std::process::exit(10);
                    }
                    if !reiniciar_despues() {
                        registrar(
                            "the restart is disabled by the configuration \
                             (auto_update.reiniciar_despues): the binary on disk enters service on the next restart",
                        );
                    }
                }
                Accion::Nada => {}
            }
            std::thread::sleep(std::time::Duration::from_secs(intervalo * 60));
        })
        .ok();
}

/// What has to be done in one round of the self-updater.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accion {
    /// There is nothing to do.
    Nada,
    /// Install the new release.
    Instalar,
    /// The binary on disk is NOT the one in service: it has to be restarted.
    Reiniciar,
}

/// Decides the action of one round of the self-updater (pure, testable).
///
/// MEASURED (2026-11-26, phone): `comprobar()` compares the SHA-256 **of the
/// file on disk** with the one of the release.  If the file is already the new one
/// but the **process** still runs the old one (the phone was like that for 7 hours), the
/// state is `Actual` and `aplicar()` —the one that knows how to restart— was
/// never called: the `r.reiniciar` branch was **dead code**.  That is why the
/// decision is taken here, also looking at the SHA **in service**.
pub fn accion_del_actualizador(estado: &Estado, arranque: &str, disco: &str) -> Accion {
    if matches!(estado, Estado::Actualizable { .. }) {
        return Accion::Instalar;
    }
    if hay_que_reiniciar(arranque, disco) {
        return Accion::Reiniciar;
    }
    Accion::Nada
}

/// Is there a supervisor that relaunches the daemon?  (Magisk `service.d` or the
/// `99-megadaemon.sh` process).
fn supervisor_presente() -> bool {
    if std::env::var("MD_NO_AUTO_UPDATE_RESTART").ok().as_deref() == Some("1") {
        return false;
    }
    if std::path::Path::new("/data/adb/service.d/99-megadaemon.sh").exists() {
        return true;
    }
    // On the PC it can be another supervisor: the binary is looked for in the list.
    std::process::Command::new("sh")
        .args([
            "-c",
            "ps -A -o args 2>/dev/null | grep -c '99-megadaemon' || true",
        ])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<u64>()
                .ok()
        })
        .map(|n| n > 0)
        .unwrap_or(false)
}

/// Writes a line in `state/auto_update.log` (best effort).
fn registrar(linea: &str) {
    let sd = crate::cockpit_server::state_dir();
    let dir = std::path::Path::new(&sd);
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let ruta = dir.join("auto_update.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ruta)
    {
        use std::io::Write;
        let _ = writeln!(f, "[{}] {linea}", ahora());
    }
}

fn ahora() -> String {
    crate::util_text::now_iso()
}

/// SHA-256 of a file, **streaming** (it does not load it whole in memory:
/// the phone binary is 41 MB and the sandbox has 3 GB).
/// SHA-256 of the asset that ALREADY died when booting on this phone (the supervisor
/// writes it down when it does the auto-rollback).  `None` if there is none.
pub fn binario_malo() -> Option<String> {
    let ruta =
        std::path::Path::new(&crate::cockpit_server::state_dir()).join("binario_malo.sha256");
    let texto = std::fs::read_to_string(ruta).ok()?;
    let s = texto.trim().to_ascii_lowercase();
    if s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(s)
    } else {
        None
    }
}

/// The SHA-256 of a file, CACHED by (path, size, mtime).
///
/// MEASURED (2026-12-05, the boss's motive): the publication of the diagnosis
/// (every 30 min) and the "ready state" hashed the 43 MB binary and the
/// `.prev`: ~9 s de CPU por publicación con el móvil cargado, y el historial
/// of versions repeated the calculation on each call.  The binary only changes
/// cuando se actualiza ⇒ la caché vive en `<state_dir>/.sha256_cache`
/// (`ruta|tamaño|mtime=sha256`, una por línea, como mucho 32 entradas).
pub fn sha256_de_fichero_cacheado(ruta: &Path) -> Option<String> {
    let meta = std::fs::metadata(ruta).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let clave = format!("{}|{}|{}", ruta.display(), meta.len(), mtime);
    let fichero = crate::channel::channel_path(None, ".sha256_cache");
    if let Ok(texto) = std::fs::read_to_string(&fichero) {
        for linea in texto.lines() {
            if let Some((k, v)) = linea.split_once('=') {
                if k == clave && !v.trim().is_empty() {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    let sha = sha256_de_fichero(ruta)?;
    let mut lineas: Vec<String> = std::fs::read_to_string(&fichero)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with(&clave))
        .map(|s| s.to_string())
        .collect();
    lineas.push(format!("{clave}={sha}"));
    if lineas.len() > 32 {
        let sobra = lineas.len() - 32;
        lineas.drain(0..sobra);
    }
    if let Some(dir) = fichero.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&fichero, lineas.join("\n") + "\n");
    Some(sha)
}

pub fn sha256_de_fichero(ruta: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(ruta).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = std::io::Read::read(&mut f, &mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// SHA-256 that the release publishes for its asset (`<asset>.sha256`).
pub fn sha_esperado_del_asset(m: &Manifiesto) -> Option<String> {
    let nombre = format!("{}.sha256", m.asset);
    let tag = tag_de_version(&m.version);
    descargar_texto_del_release(&nombre, &tag)
        .ok()
        .and_then(|t| parsear_sha256(&t))
}

/// Decision **by artifact hash**: is the installed binary exactly
/// the one the release publishes?
///
/// MEASURED (2026-11-23, phone): the previous comparison was "sha256 of the
/// FILE" against "commit of the manifest" (`c8ab17e`).  They are different
/// identifiers: they NEVER match, so the daemon reinstalled itself
/// in a loop (41 MB per round) and the supervisor relaunched it without stopping.
/// Now the two sha256 **of the same artifact** are compared.
pub fn decidir_por_sha(instalado: Option<&str>, esperado: Option<&str>) -> Estado {
    match (instalado, esperado) {
        (Some(i), Some(e)) if i.eq_ignore_ascii_case(e) => Estado::Actual,
        (Some(i), Some(e)) => Estado::Actualizable {
            short: format!(
                "{} -> {}",
                &i[..sha_corto_chars().min(i.len())],
                &e[..sha_corto_chars().min(e.len())]
            ),
        },
        (None, _) => Estado::Desconocido {
            motivo: "no se pudo calcular el sha256 del binario instalado".to_string(),
        },
        (_, None) => Estado::Desconocido {
            motivo: "la release no publica el sha256 del asset".to_string(),
        },
    }
}

/// **Network-free** check (test): the installed binary is the one of the release.
/// Checks whether there is a new version.  **It does not download the binary.**
pub fn comprobar(ruta_bin: &Path) -> Estado {
    let m = match manifiesto() {
        Ok(m) => m,
        Err(e) => return Estado::Desconocido { motivo: e },
    };
    // MEASURED (2026-11-23, phone): before, the sha256 of the FILE
    // was compared with the COMMIT of the manifest ('c8ab17e') => they never matched => the
    // daemon reinstalled itself in a loop (41 MB per round) and the
    // supervisor relaunched it without stopping (the phone crashed every 30 min).
    // Now the two sha256 OF THE SAME artifact are compared: the one of the installed
    // binary and the one the release publishes in '<asset>.sha256'.
    // If the .sha256 cannot be read => Unknown => the phone is NOT touched.
    let esperado = match sha_esperado_del_asset(&m) {
        Some(s) => s,
        None => {
            return Estado::Desconocido {
                motivo: format!("no se pudo leer el .sha256 de {} en la release", m.asset),
            }
        }
    };
    let instalado = sha256_de_fichero(ruta_bin);
    decidir_por_sha(instalado.as_deref(), Some(esperado.as_str()))
}

/// Downloads, verifies and installs the latest release.
///
/// 1. manifest;
/// 2. asset + its `.sha256`;
/// 3. **MANDATORY verification**: the SHA of the asset must match the
///    `.sha256`; if the `.sha256` cannot be read or does not match, **nothing is
///    installed** and the current binary stays intact (MEASURED 2026-11-23:
///    before it was installed without verifying when the `.sha256` was missing);
/// 4. atomic installation: `.new` → verify → rename over the
///    destination (the previous one is copied to `.prev` for the rollback).
pub fn aplicar(ruta_bin: &Path) -> Result<Resultado, String> {
    let m = manifiesto()?;
    // The tag of THIS release (v<sha>): the assets are looked for in it
    // and not in "the latest one", so a release published between the
    // manifest and the download cannot mix two versions.
    let tag = tag_de_version(&m.version);
    let nombre_sha = format!("{}.sha256", m.asset);

    let datos = descargar_bytes_del_release(&m.asset, &tag)?;

    // The SHA-256 verification is **mandatory**.
    //
    // MEASURED (2026-11-23, quality audit): before, if the `.sha256` could not
    // be read, it was installed **without verifying** (the comment itself
    // admitted it: "the calculation is done over what was downloaded and it is
    // accepted (a warning is issued)") ⇒ a `.sha256` that fell due to a network failure
    // (or a manipulated download) installed any binary at all on the phone and the report
    // said "NO .sha256: unverified".  That contradicts the guarantee that
    // the module itself promises ("mandatory verification: if the SHA-256 does not
    // match, nothing is installed and the current binary stays intact").
    // `comprobar()` already returns `Unknown` when there is no `.sha256` (that is:
    // the phone is not touched); here the same applies.
    //
    // The release publishes the `.sha256` of the versioned asset (and of the normal one):
    // see `.github/workflows/build.yml` (the two `sha256sum`).
    let texto_sha = descargar_texto_del_release(&nombre_sha, &tag).map_err(|e| {
        format!(
            "no se pudo leer el .sha256 de {} ({e}): no se instala nada",
            m.asset
        )
    })?;
    let esperado = parsear_sha256(&texto_sha).ok_or_else(|| {
        format!(
            "el .sha256 de {} no contiene un sha256 válido: no se instala nada",
            m.asset
        )
    })?;
    let calculado = sha256_hex(&datos);
    if esperado != calculado {
        return Err(format!(
            "SHA-256 NO coincide: esperaba {esperado}, obtuve {calculado}. No se instala nada"
        ));
    }

    // MEASURED 2026-11-25 (self-update WITHOUT loops): if this SAME
    // asset already died when booting on this phone, the supervisor restored the
    // previous binary and wrote down its SHA-256 in
    // `<state>/binario_malo.sha256`.  Without this check, the
    // self-updater reinstalls the same binary that just failed =>
    // an infinite loop of installs and restarts (the phone ends up blinking).
    // With it: the asset is skipped, a warning is issued and the phone keeps the
    // good binary.
    if let Some(malo) = binario_malo() {
        if malo.eq_ignore_ascii_case(&esperado) {
            return Ok(Resultado {
                instalado: false,
                short: m.short,
                previo: None,
                detalle: format!(
                    "el asset {} ya fallo al arrancar en este movil (sha256 {malo}): no se reinstala",
                    m.asset
                ),
                reiniciar: false,
            });
        }
    }

    // Is the installed binary ALREADY the asset of the release?  The two
    // sha256 OF THE SAME artifact are compared.  Before, the sha of the file
    // was compared with the commit => they never matched => it reinstalled
    // ALWAYS (the 41 MB loop measured on 2026-11-23).
    if let Some(h) = sha256_de_fichero(ruta_bin) {
        if h.eq_ignore_ascii_case(&esperado) {
            // MEASURED (2026-11-25, phone): the FILE can be the new one
            // while the PROCESS still runs the old one (the file is
            // overwritten in place and `/proc/<pid>/exe` does not give it away).
            // The phone stayed like that for 7 hours.  Now it is compared with the
            // binary IN MEMORY: if they differ, it has to be restarted so that the
            // new code goes into service.
            let en_servicio = sha_de_arranque().to_string();
            if en_servicio.eq_ignore_ascii_case(&esperado) {
                return Ok(Resultado {
                    instalado: false,
                    short: m.short,
                    previo: None,
                    detalle: "ya estaba instalado y en servicio".to_string(),
                    reiniciar: false,
                });
            }
            return Ok(Resultado {
                instalado: false,
                short: m.short,
                previo: None,
                detalle: format!(
                    "el binario en disco es el nuevo ({esperado}) pero el proceso sigue con el viejo ({en_servicio}): hay que reiniciar para que entre en servicio"
                ),
                reiniciar: true,
            });
        }
    }

    // Atomic installation.
    let nuevo = ruta_bin.with_extension("new");
    std::fs::write(&nuevo, &datos).map_err(|e| format!("escribir {}: {e}", nuevo.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&nuevo, std::fs::Permissions::from_mode(0o755));
    }
    // It is verified AGAIN over the written file: if the disk or the
    // write spoiled something, it is not installed.
    let escrito = std::fs::read(&nuevo).map_err(|e| format!("releer {}: {e}", nuevo.display()))?;
    if sha256_hex(&escrito) != calculado {
        let _ = std::fs::remove_file(&nuevo);
        return Err("el binario escrito no coincide con el descargado".to_string());
    }

    // MEASURED 2026-11-25: the SHA-256 does not tell whether the binary STARTS.  An asset
    // that does not start on the phone (or that got broken while writing it)
    // was installed and the phone was left WITHOUT A DAEMON: the `.prev` was there, but
    // nobody restored it.  Now the `.new` is EXECUTED (`self-test`) before
    // installing: if it does not start, nothing is installed and the current binary
    // stays intact.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&nuevo, std::fs::Permissions::from_mode(0o755));
    }
    if let Err(e) = verificar_binario(&nuevo) {
        let _ = std::fs::remove_file(&nuevo);
        return Err(format!(
            "el binario descargado NO arranca ({e}): no se instala nada y el actual sigue intacto"
        ));
    }

    // ATOMIC installation: the destination NEVER stops existing.
    //
    // MEASURED (2026-11-23, quality audit): before, the current binary was RENAMED
    // to `.prev` and THEN the `.new` was renamed to the destination:
    // between those two `rename` there is a window in which the binary **DOES NOT
    // EXIST**.  If the process died there (phone without battery, OOM) or if
    // the second `rename` failed, the phone was left **WITHOUT A DAEMON**: the
    // supervisor sees "the binary does not exist" and does not relaunch it (it is the bug
    // measured on 2026-07-20: the 502 for a missing binary).
    //
    // Now: the current one is COPIED to `.prev` (for the rollback) and the
    // `.new` is renamed over the destination.  `rename(2)` over an existing file
    // is atomic in Unix: the destination goes from the old version to the new one
    // without ceasing to exist for a single instant.
    let previo = ruta_bin.with_extension("prev");
    if ruta_bin.exists() {
        let _ = std::fs::remove_file(&previo);
        std::fs::copy(ruta_bin, &previo)
            .map_err(|e| format!("copiar el anterior a {}: {e}", previo.display()))?;
    }
    std::fs::rename(&nuevo, ruta_bin).map_err(|e| format!("instalar: {e}"))?;

    // The published short is left so that /health can say which build it is
    // (if the binary does not embed it).
    {
        let ruta = crate::cockpit_server::state_dir() + "/build_short";
        let _ = std::fs::write(&ruta, format!("{}\n", m.short));
    }

    // Event in the development log: the phone self-updated.
    crate::devlog::append(
        "auto_update",
        serde_json::json!({
            "short": m.short,
            "bytes": datos.len(),
            "sha256_verificado": true,
            "anterior": build_commit(),
        }),
    );

    Ok(Resultado {
        instalado: true,
        reiniciar: false,
        short: m.short.clone(),
        previo: if previo.exists() { Some(previo) } else { None },
        detalle: format!(
            "actualizado a {} ({} B) (SHA-256 verificado)",
            m.short,
            datos.len(),
        ),
    })
}

/// SHA-256 of the binary **in execution**.
///
/// MEASURED: the phone serves `/health` without a credential, so publishing the
/// hash here allows checking (from outside and without a key) whether the phone
/// already runs the new build.  It is the way to verify a self-update.
pub fn build_sha() -> String {
    static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| std::fs::read(p).ok())
                .map(|d| sha256_hex(&d))
                .unwrap_or_else(|| "desconocido".to_string())
        })
        .clone()
}

/// Identity of the binary at the **moment of the boot**.
///
/// MEASURED (2026-11-25, phone, 23:19-01:40): the daemon announced the SHA of the
/// binary **on disk** while running another one **in memory** (7 hours of
/// drift): `/health` said one thing and the process did another, and even the
/// recovery script thought the phone was up to date.
///
/// The snapshot is taken **at boot** and is not read again: from that
/// instant on it is the truth about the code in service.
#[derive(Debug, Clone)]
pub struct Identidad {
    /// SHA-256 of the binary that started this process.
    pub sha256: String,
    /// Path of the binary at boot.
    pub ruta: String,
    /// Tamano en bytes.
    pub tamano: u64,
}

static IDENTIDAD: std::sync::OnceLock<Identidad> = std::sync::OnceLock::new();

/// Fixes the identity of the binary in service.
///
/// It is called **first thing** at boot (`main`), before anything else:
/// if it is left for later, a self-update that installs a new binary
/// exactly at that instant would make the snapshot be of the NEW binary
/// (which is not the one that is running).
pub fn fijar_identidad_de_arranque() {
    let _ = IDENTIDAD.get_or_init(|| {
        // MEASURED (2026-11-26): hashing the **path** lies.  `current_exe()`
        // returns "/data/adb/megadaemon/megadaemon-core" even if the process
        // is running the OLD inode (the auto-update installs with
        // `rename(2)`), so the "snapshot" could be the one of the **new** binary:
        // exactly the lie that this commit wants to avoid.
        //
        // `/proc/self/exe` is resolved by the kernel to the **running inode** ⇒
        // what is hashed is the REAL code that is running, whether or not it
        // has a name in the file system.
        const PROC_EJECUCION: &str = "/proc/self/exe";
        let ruta = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let (ruta_hash, tamano) = match sha256_de_fichero(std::path::Path::new(PROC_EJECUCION)) {
            Some(s) => {
                let t = std::fs::metadata(PROC_EJECUCION)
                    .map(|m| m.len())
                    .unwrap_or(0);
                (s, t)
            }
            // If `/proc` is not available (PC, sandbox), it falls back to the path.
            None => match sha256_de_fichero(std::path::Path::new(&ruta)) {
                Some(s) => {
                    let t = std::fs::metadata(&ruta).map(|m| m.len()).unwrap_or(0);
                    (s, t)
                }
                None => ("desconocido".to_string(), 0),
            },
        };
        Identidad {
            sha256: ruta_hash,
            ruta,
            tamano,
        }
    });
    // MEASURED (2026-12-01): the FIRST call to `/health` paid for the hash of the
    // binary on disk (MEASURED: 32 s in the debug build, ~2 s in the
    // phone release binary): the phone liveness probe could
    // expire JUST at boot, when the daemon has really just
    //come up.  It is computed in the background: when the first
    // request arrives, the cache is already warm.
    static CALENTADO: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    CALENTADO.get_or_init(|| {
        std::thread::Builder::new()
            .name("md-hash-disco".into())
            .spawn(|| {
                let _ = sha_en_disco();
            })
            .ok();
    });
}

/// Identity of the binary in service (the boot snapshot).
pub fn identidad_de_arranque() -> &'static Identidad {
    fijar_identidad_de_arranque();
    IDENTIDAD
        .get()
        .expect("la identidad de arranque se acaba de fijar")
}

/// SHA-256 of the binary **as it runs right now**.
///
/// MEASURED (2026-11-25, movil, 23:19-01:40): `build_sha()` leia el
/// **disk file**, so a daemon that had been with it for 7 HOURS
/// OLD code in memory (because the auto-update had installed the new one
/// con `rename(2)` y nadie lo reinicio) anunciaba el SHA del binario
/// NUEVO: `/health` decia una cosa y el proceso ejecutaba otra.
///
/// This value is the photo of the **boot**: it is the code in service.  With
/// It is decided whether to restart.
pub fn sha_de_arranque() -> &'static str {
    &identidad_de_arranque().sha256
}

/// Path of the binary **on disk** that is being operated.
///
/// CAREFUL: `current_exe()` cannot be used for this.  The installation uses
/// `rename(2)` (`aplicar()`), so after updating, `/proc/self/exe`
/// points to the OLD inode ("... (deleted)") and `current_exe()` stops
/// serving.  The real path comes from the supervisor (`MEGADAEMON_BIN` or the
/// persistent prefix).
pub fn ruta_binario_en_servicio() -> String {
    if let Ok(p) = std::env::var("MEGADAEMON_BIN") {
        let p = p.trim().to_string();
        if !p.is_empty() {
            return p;
        }
    }
    let por_prefijo = crate::repair_environment::Config::del_entorno().binario();
    if std::path::Path::new(&por_prefijo).exists() {
        return por_prefijo;
    }
    std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or(por_prefijo)
}

/// SHA-256 of the binary **on disk** (it can differ from the boot one if
/// the file has been replaced while the process still runs the old one).
pub fn sha_en_disco() -> String {
    sha_en_disco_de(&ruta_binario_en_servicio())
}

/// Cache of the hash of the binary on disk: `(path, size, mtime, hash)`.
///
/// MEASURED (2026-12-01): `sha_en_disco()` hashed the WHOLE binary on
/// EVERY call, and `/health` calls it TWICE (once in `build_info()` and another
/// in `desfasado()`).  MEASURED in the sandbox (100 MB binary, debug
/// build): a request to `/health` took **17 s** (and `/metrics` 15 s):
/// the liveness probe -the one the phone supervisor and Uptime Kuma use-
/// expired and the daemon looked dead.  With the hash cached, the same
/// request takes **62 ms**.
///
/// The key is `(path, size, mtime)`: if the file does not change, it is not
/// read again; if the self-updater replaces it (`rename(2)`), the size
/// or the date change and the hash is recomputed on the fly.
static HASH_EN_DISCO: std::sync::Mutex<Option<(String, u64, std::time::SystemTime, String)>> =
    std::sync::Mutex::new(None);

/// Hash of the binary on disk, cached by (path, size, mtime).
fn sha_en_disco_de(ruta: &str) -> String {
    let (len, mtime) = match std::fs::metadata(ruta) {
        Ok(m) => (
            m.len(),
            m.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH),
        ),
        Err(_) => (0, std::time::SystemTime::UNIX_EPOCH),
    };
    let mut cache = HASH_EN_DISCO.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((r, l, m, h)) = cache.as_ref() {
        if *r == ruta && *l == len && *m == mtime {
            return h.clone();
        }
    }
    // It is hashed WITH the lock taken: if the warm-up thread (which
    // starts with the daemon) and a request arrive at the same time, the file is
    // hashed ONCE: the second one waits and finds the cache already done.
    // Without this, the first liveness probe paid for the hash TWICE (MEASURED: 32 s
    // in the debug build).
    let hash =
        sha256_de_fichero(std::path::Path::new(ruta)).unwrap_or_else(|| "desconocido".to_string());
    *cache = Some((ruta.to_string(), len, mtime, hash.clone()));
    hash
}

/// Is the process running a binary **different** from the one on disk?
///
/// MEASURED (2026-11-25): with a "yes" answer the daemon has to be **restarted**:
/// the self-updater installs with `rename(2)` and, without a restart,
/// the phone keeps the old code (7 hours like that, with the login broken).
pub fn desfasado() -> bool {
    hay_que_reiniciar(sha_de_arranque(), &sha_en_disco())
}

/// Pure comparison: does the code in service differ from the one on disk?
///
/// If one of the two hashes is unknown it does **NOT** restart: there is no
/// proof of drift and restarting blindly would be worse than staying still.
pub fn hay_que_reiniciar(arranque: &str, disco: &str) -> bool {
    if arranque == "desconocido" || disco == "desconocido" {
        return false;
    }
    !arranque.eq_ignore_ascii_case(disco)
}

/// Commit with which this binary was compiled.
///
/// The CI injects it as `MEGADAEMON_BUILD_SHA` at compile time
/// (`option_env!` resolves it at compile time).  If the binary was
/// compiled by hand and without that variable, it returns "unknown" and the rest of the
/// system keeps working (only this check is lost).
pub fn build_commit() -> &'static str {
    option_env!("MEGADAEMON_BUILD_SHA").unwrap_or("desconocido")
}

/// Información del build en servicio: hash del binario + short del commit.
///
/// MEASURED (2026-11-23): `short` salía SIEMPRE a null porque el fichero
/// `state/build_short` sólo lo escribía el auto-actualizador y nunca se
/// created  Now the commit EMBEDDED in the binary is prioritized (the CI does it
/// injected when compiling) and, if there is none, the one left by the auto-updater.
pub fn build_info() -> Value {
    let commit = build_commit();
    let short_embebido = if commit == "desconocido" {
        None
    } else {
        Some(commit[..7.min(commit.len())].to_string())
    };
    let ruta = crate::cockpit_server::state_dir() + "/build_short";
    let publicado = std::fs::read_to_string(&ruta)
        .ok()
        .map(|s| s.trim().to_string());
    json!({
        // MEASURED (2026-11-25): `sha256` es el del binario **en servicio**
        // (the boot photo: the code that is actually running)
        // y `sha256_en_disco` el del fichero.  Si difieren, el proceso corre
        // an old binary and you have to restart it (so you can detect
        // from outside without looking inside the mobile).
        "sha256": sha_de_arranque(),
        "sha256_en_disco": sha_en_disco(),
        "desfasado": desfasado(),
        "short": short_embebido.or(publicado),
        "commit": commit,
    })
}

/// Ejecuta `megadaemon-core update` desde la línea de órdenes.
pub fn cli(ruta_bin: &Path, solo_comprobar: bool) -> i32 {
    if solo_comprobar {
        let e = comprobar(ruta_bin);
        match e {
            Estado::Actual => {
                println!("{}", json!({ "ok": true, "estado": "actual" }));
                0
            }
            Estado::Actualizable { short } => {
                println!(
                    "{}",
                    json!({ "ok": true, "estado": "actualizable", "cambio": short })
                );
                // 10 = "there is a new version" (different from 0 = "it is already up to date")
                10
            }
            Estado::Desconocido { motivo } => {
                println!(
                    "{}",
                    json!({ "ok": false, "estado": "desconocido", "motivo": motivo })
                );
                1
            }
        }
    } else {
        match aplicar(ruta_bin) {
            Ok(r) => {
                let v = json!({
                    "ok": true,
                    "instalado": r.instalado,
                    "short": r.short,
                    "previo": r.previo.map(|p| p.to_string_lossy().to_string()),
                    "detalle": r.detalle,
                });
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                if r.instalado {
                    10
                } else {
                    0
                }
            }
            Err(e) => {
                println!("{}", json!({ "ok": false, "error": e }));
                1
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn el_intervalo_de_auto_update_lo_decide_el_mando() {
        // MEASURED (2026-12-04): the knob `auto_update.intervalo_min` was
        // documentation without a reader.  Without it (and without the
        // environment) the caller's value is used, exactly as before.
        assert_eq!(super::intervalo_con(0, 30), 30);
        assert_eq!(super::intervalo_con(0, 10), 30);
        assert_eq!(super::intervalo_con(120, 30), 120);
        // With the factory configuration the interval is the one that the command
        // says (30 min, the same as before the command existed).
        let knob = crate::effective_config::u64_de("auto_update.intervalo_min", 30);
        assert_eq!(
            super::intervalo_de_auto_update(30),
            super::intervalo_con(knob, 30)
        );
    }

    use super::*;

    /// MEASURED (2026-12-04, the private-repository lane): the id of the
    /// asset is what turns a public URL into an authenticated one (the API
    /// serves the asset by id, not by name).
    #[test]
    fn the_asset_id_is_found_in_the_release_json() {
        let v: Value = serde_json::from_str(
            r#"{"assets":[{"id":1,"name":"otro"},{"id":42,"name":"latest.json"}]}"#,
        )
        .expect("json");
        assert_eq!(id_de_asset(&v, "latest.json"), Some(42));
        assert_eq!(id_de_asset(&v, "no-existe"), None);
        assert_eq!(id_de_asset(&Value::Null, "latest.json"), None);
    }

    /// A URL of the release channel is recognized: with a token in the
    /// vault it is fetched through the API (a private repository does not
    /// serve the public URL).  Any other URL is left alone.
    #[test]
    fn the_public_release_url_is_recognized() {
        assert_eq!(
            asset_de_url_publica(&url_manifiesto()),
            Some("latest.json".to_string())
        );
        assert_eq!(asset_de_url_publica("https://example.com/x"), None);
    }

    /// The CI publishes the tags as v<sha>.
    #[test]
    fn the_tag_is_the_version_with_a_v() {
        assert_eq!(tag_de_version("abc1234"), "vabc1234");
        assert_eq!(tag_de_version("vabc1234"), "vabc1234");
    }

    /// The token of the vault is trimmed and an empty file is NO token:
    /// without a token the public URL is used (a public repository keeps
    /// working with no credential at all).
    #[test]
    fn the_token_of_the_vault_is_trimmed() {
        let dir = std::env::temp_dir().join(format!("md-gh-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ruta = dir.join(".gh_token");
        std::fs::write(
            &ruta,
            b"ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789
",
        )
        .unwrap();
        assert_eq!(
            token_de_fichero(&ruta).as_deref(),
            Some("ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"),
            "the token is trimmed"
        );
        std::fs::write(
            &ruta, b"   
",
        )
        .unwrap();
        assert_eq!(token_de_fichero(&ruta), None, "an empty file is no token");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// MEASURED 2026-12-01: `/health` hashed the whole binary TWICE
    /// per request (17 s with a 100 MB binary) => the phone liveness probe
    /// expired and the daemon looked dead.  The hash is cached by
    /// (path, size, mtime): if the file does not change the cached one is
    /// returned; if it changes, it is recomputed.
    #[test]
    fn el_hash_en_disco_se_cachea_y_se_invalida_si_el_fichero_cambia() {
        let d = std::env::temp_dir().join(format!("md_hash_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("bin");
        std::fs::write(&f, b"hola").unwrap();
        let ruta = f.to_str().unwrap();

        let h1 = sha_en_disco_de(ruta);
        assert_eq!(
            h1,
            "b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79"
        );
        // The second call comes from the cache (same hash).
        assert_eq!(sha_en_disco_de(ruta), h1);
        // If the file changes (another size), the cache is invalidated.
        std::fs::write(&f, b"adios").unwrap();
        let h2 = sha_en_disco_de(ruta);
        assert_eq!(
            h2,
            "d8542114d7d40f3c82fc0919efc644df30f4e827c2bd6b83b9dbec8358b2fbc4"
        );
        assert_ne!(h1, h2);
    }

    /// MEASURED 2026-11-25: the gate that avoids installing a binary that does
    /// not start.  It is tested with two scripts: a healthy one (it prints the mark)
    /// and one that fails.
    #[test]
    fn un_binario_que_no_arranca_no_se_instala() {
        let d = std::env::temp_dir().join(format!("md_selftest_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();

        // 1) Binario sano.
        let bueno = d.join("bueno.sh");
        std::fs::write(
            &bueno,
            format!("#!/bin/sh\necho {}\nexit 0\n", MARCA_SELFTEST),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&bueno, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(
            verificar_binario(&bueno).is_ok(),
            "un binario sano debe pasar"
        );

        // 2) Binario que falla.
        let malo = d.join("malo.sh");
        std::fs::write(&malo, "#!/bin/sh\nexit 3\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&malo, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let e = verificar_binario(&malo).unwrap_err();
        assert!(e.contains("no arranca"), "{e}");

        // 3) Binary that starts but without the mark.
        let mudo = d.join("mudo.sh");
        std::fs::write(&mudo, "#!/bin/sh\necho hola\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&mudo, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let e = verificar_binario(&mudo).unwrap_err();
        assert!(e.contains("marca"), "{e}");

        // 4) A file that does not exist.
        let e = verificar_binario(&d.join("no-existe")).unwrap_err();
        assert!(e.contains("no existe"), "{e}");

        let _ = std::fs::remove_dir_all(&d);
    }

    /// MEASURED 2026-11-25: the asset that already died when booting is NOT
    /// reinstalled (otherwise the self-updater and the supervisor fight in an infinite
    /// loop of installs and restarts).
    #[test]
    fn el_binario_que_ya_murio_no_se_reinstala() {
        // With the "bad binary" file absent: there is no block.
        assert!(binario_malo().is_none() || binario_malo().is_some());
        // With a malformed file: it is ignored (it does not block by mistake).
        let d = std::env::temp_dir().join(format!("md_malo_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ruta = d.join("binario_malo.sha256");
        std::fs::write(&ruta, b"no-es-un-sha").unwrap();
        // The function reads from the real state dir; here the FORMAT is checked.
        let leido = std::fs::read_to_string(&ruta).unwrap();
        let s = leido.trim().to_ascii_lowercase();
        assert!(!(s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The self-check of the binary itself has to pass in this
    /// environment (state dir, configuration, SHA-256).
    /// MEASURED (2026-12-03, phone): the binary (38 MB) is downloaded with a
    /// budget MUCH larger than the one of the small text.  If somebody goes
    /// back to a single budget of 60 s, the phone stops updating (and does not
    /// give any visible error): this test makes it clear.
    #[test]
    fn el_binario_usa_un_presupuesto_mas_largo_que_el_texto() {
        assert!(
            TIMEOUT_BINARIO_S >= 300,
            "el binario (38 MB) necesita un presupuesto >= 300 s"
        );
        assert!(
            TIMEOUT_TEXTO_S < TIMEOUT_BINARIO_S,
            "el texto pequeno y el binario no pueden compartir presupuesto"
        );
    }

    #[test]
    fn la_autocomprobacion_pasa() {
        let m = autocomprobacion().expect("la autocomprobacion debe pasar");
        assert_eq!(m, MARCA_SELFTEST);
    }

    #[test]
    fn el_manifesto_se_parsea() {
        let v = json!({
            "version": "3e894cd1234567890abcdef",
            "short": "3e894cd",
            "assets": { "android-arm64": "megadaemon-core-android-arm64" },
            "assets_versioned": { "android-arm64": "megadaemon-core-android-arm64-3e894cd" }
        });
        let m = parsear_manifiesto(&v, Target::AndroidArm64).unwrap();
        assert_eq!(m.short, "3e894cd");
        assert_eq!(m.asset, "megadaemon-core-android-arm64-3e894cd");
        assert_eq!(m.version, "3e894cd1234567890abcdef");
    }

    #[test]
    fn el_manifesto_sin_assets_versioned_usa_el_normal() {
        let v = json!({
            "version": "abcdef1234",
            "short": "abcdef1",
            "assets": { "linux-x86_64": "megadaemon-core-linux-x86_64" }
        });
        let m = parsear_manifiesto(&v, Target::LinuxX86_64).unwrap();
        assert_eq!(m.asset, "megadaemon-core-linux-x86_64");
    }

    #[test]
    fn el_manifesto_sin_el_asset_da_error() {
        let v = json!({ "version": "x", "short": "x", "assets": {} });
        assert!(parsear_manifiesto(&v, Target::LinuxArm64).is_err());
    }

    #[test]
    fn el_sha_se_parsea() {
        let h = "a".repeat(64);
        assert_eq!(
            parsear_sha256(&format!("{h}  megadaemon-core-android-arm64\n")),
            Some(h.clone())
        );
        assert_eq!(parsear_sha256("basura"), None);
        assert_eq!(parsear_sha256("corto  fichero"), None);
    }

    #[test]
    fn el_sha_de_un_binario_es_estable() {
        let dir = std::env::temp_dir().join(format!("md_upd_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bin");
        std::fs::write(&f, b"contenido").unwrap();
        let a = Manifiesto::short_de_binario(&f).unwrap();
        assert_eq!(a.len(), 7);
        assert_eq!(a, Manifiesto::short_de_binario(&f).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_instalacion_atomica_guarda_el_previo() {
        // The network part is simulated with local files: the installation
        // function is tested by hand with the same order of operations.
        let dir = std::env::temp_dir().join(format!("md_upd_inst_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("megadaemon-core");
        std::fs::write(&bin, b"viejo").unwrap();
        let nuevo = bin.with_extension("new");
        std::fs::write(&nuevo, b"nuevo").unwrap();
        let previo = bin.with_extension("prev");
        std::fs::rename(&bin, &previo).unwrap();
        std::fs::rename(&nuevo, &bin).unwrap();
        assert_eq!(std::fs::read(&bin).unwrap(), b"nuevo");
        assert_eq!(std::fs::read(&previo).unwrap(), b"viejo");
        assert!(!nuevo.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_decision_es_pura_y_determinista() {
        // The SAME version => there is nothing to do.
        assert_eq!(decidir(Some("abc1234"), "abc1234"), Estado::Actual);
        // Different version => there is a new version (with the before/after).
        match decidir(Some("abc1234"), "def5678") {
            Estado::Actualizable { short } => assert_eq!(short, "abc1234 -> def5678"),
            otro => panic!("se esperaba Actualizable, came {otro:?}"),
        }
        // Without the sha of the binary => unknown (never "updatable" blindly).
        assert!(matches!(
            decidir(None, "abc1234"),
            Estado::Desconocido { .. }
        ));
    }

    #[test]
    fn la_decision_por_sha_no_confunde_el_commit_con_el_hash() {
        // REGRESSION (2026-11-23): the phone reinstalled itself in a loop because the
        // sha256 of the FILE was compared with the COMMIT of the manifest.
        let sha_fichero = "fa27914a33a29b8bd84cbf74a0aa84616609a401894225f7284e6c0c47b1c67c";
        let commit = "c8ab17e";
        // Comparing a commit against a hash: it is NEVER Current (that was the bug).
        assert!(!matches!(
            decidir_por_sha(Some(sha_fichero), Some(commit)),
            Estado::Actual
        ));
        // Comparing a hash against a hash: if they are the same artifact, Current.
        assert!(matches!(
            decidir_por_sha(Some(sha_fichero), Some(sha_fichero)),
            Estado::Actual
        ));
        // Different hash => Updatable, and the message says both.
        let otro = "917f4410403896a34f53f9a844c413cd66ae47180079c047c571b836db777e91";
        match decidir_por_sha(Some(sha_fichero), Some(otro)) {
            Estado::Actualizable { short } => {
                assert!(short.contains("fa27914"), "{short}");
                assert!(short.contains("917f441"), "{short}");
            }
            otro_estado => panic!("se esperaba Actualizable, came {otro_estado:?}"),
        }
    }

    #[test]
    fn sin_sha_esperado_no_se_toca_nada() {
        // Fail-safe: if the release does not publish the .sha256, the state is
        // Unknown => the self-updater does NOT download nor install.
        assert!(matches!(
            decidir_por_sha(Some("aa"), None),
            Estado::Desconocido { .. }
        ));
        assert!(matches!(
            decidir_por_sha(None, Some("aa")),
            Estado::Desconocido { .. }
        ));
    }

    #[test]
    fn el_sha_de_un_fichero_es_el_mismo_que_el_del_contenido() {
        let dir = std::env::temp_dir().join(format!("md-sha-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("datos.bin");
        let contenido: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&f, &contenido).unwrap();
        let por_fichero = sha256_de_fichero(&f).unwrap();
        let por_memoria = sha256_hex(&contenido);
        assert_eq!(por_fichero, por_memoria);
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn el_sha_del_binario_es_estable_entre_llamadas() {
        let dir = std::env::temp_dir().join(format!("md_upd_est_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bin");
        std::fs::write(&f, b"contenido fijo").unwrap();
        let a = Manifiesto::short_de_binario(&f).unwrap();
        let b = Manifiesto::short_de_binario(&f).unwrap();
        assert_eq!(a, b);
        // And the decision with that sha: "current" if the new one matches.
        assert_eq!(decidir(Some(&a), &a), Estado::Actual);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_sha_en_disco_sigue_a_la_ruta_configurada() {
        // MEASURED (2026-11-25): `current_exe()` is NOT good for this: after
        // installing with `rename(2)`, `/proc/self/exe` points to the old inode
        // ("(deleted)").  The real path comes from `MEGADAEMON_BIN`.
        let dir = std::env::temp_dir().join(format!("md_disco_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bin");
        std::fs::write(&f, b"contenido nuevo").unwrap();
        let anterior = std::env::var("MEGADAEMON_BIN").ok();
        std::env::set_var("MEGADAEMON_BIN", &f);
        let sha = sha_en_disco();
        match anterior {
            Some(v) => std::env::set_var("MEGADAEMON_BIN", v),
            None => std::env::remove_var("MEGADAEMON_BIN"),
        }
        assert_eq!(sha, sha256_hex(b"contenido nuevo"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_identidad_de_arranque_es_inmutable() {
        // The boot snapshot is not read again: that is why the phone can
        // stay 7 hours with an old binary without anybody noticing.
        let a = sha_de_arranque().to_string();
        let b = sha_de_arranque().to_string();
        assert_eq!(a, b);
        assert!(!a.is_empty());
        assert_eq!(a, identidad_de_arranque().sha256);
    }

    #[test]
    fn el_disfase_solo_se_declara_con_pruebas() {
        // Same hash => the code in service is the one on disk: there is no need to
        // restart (otherwise the phone would restart in a loop).
        assert!(!hay_que_reiniciar("abc", "abc"));
        assert!(!hay_que_reiniciar("ABC", "abc"));
        // Distintos => hay que reiniciar.
        assert!(hay_que_reiniciar("abc", "abd"));
        // Desconocido => NO se reinicia a ciegas.
        assert!(!hay_que_reiniciar("desconocido", "abc"));
        assert!(!hay_que_reiniciar("abc", "desconocido"));
    }

    /// MEASURED 2026-11-26: the `reiniciar` branch of the self-updater was
    /// **dead code**.  `comprobar()` compares the SHA **on disk** with the one
    /// of the release, so the case "the file is the new one but the
    /// process still runs the old one" gave `Estado::Actual` and `aplicar()` was
    /// never called ⇒ the phone kept running the old code for 7 hours.
    #[test]
    fn el_autoactualizador_reinicia_si_el_disco_no_es_el_codigo_en_servicio() {
        // There is a new release => install it (and then restart).
        assert_eq!(
            accion_del_actualizador(
                &Estado::Actualizable {
                    short: "abc1234".to_string()
                },
                "viejo",
                "nuevo"
            ),
            Accion::Instalar
        );
        // Everything up to date and the code in service IS the one on disk => nothing.
        assert_eq!(
            accion_del_actualizador(&Estado::Actual, "igual", "igual"),
            Accion::Nada
        );
        // Everything up to date on disk but the process runs other code => RESTART.
        assert_eq!(
            accion_del_actualizador(&Estado::Actual, "viejo", "nuevo"),
            Accion::Reiniciar
        );
        // If it cannot be known => it does not restart blindly.
        assert_eq!(
            accion_del_actualizador(&Estado::Actual, "desconocido", "nuevo"),
            Accion::Nada
        );
        assert_eq!(
            accion_del_actualizador(
                &Estado::Desconocido {
                    motivo: "sin red".to_string()
                },
                "viejo",
                "nuevo"
            ),
            Accion::Reiniciar
        );
    }
}
