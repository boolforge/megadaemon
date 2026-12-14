//! MegaDaemon v13.4 — **Integrated package management** (`pkgmgr`).
//!
//! # Problem Statement
//!
//! Previously, package management and self-updates were fragmented across
//! **four incompatible manifest formats** and **three update paths**:
//!
//! | Location | Format | Purpose | Includes SHA-256? |
//! |---|---|---|---|
//! | `.github/workflows/build.yml` → `dist/state/latest.json` | `{"version","short","assets":{…},"assets_versioned":{…}}` | release state | **No** (stored in separate `.sha256` files) |
//! | `rust-core/src/channel.rs` → `state/channel.json` | `{"quick","duckdns","canonical","ts"}` | channel state | No |
//! | `rust-core/src/repo_updates.rs` | F-Droid / Obtainium index | apps with `versionCode` | Yes |
//! | `deploy/99-megadaemon.sh` + `deploy/install-phone.sh` | shell | binary update | Yes, but **outside the manifest** |
//!
//! Worse, the legacy install path (`install-phone.sh` and
//! `repo_updates::deploy_binary()`) ran `cp -f` **over a running binary**,
//! triggering `ETXTBSY` ("Text file busy") or leaving a truncated daemon binary
//! if interrupted mid-copy.
//!
//! # Solution: One Schema, One Flow
//!
//! This module provides:
//!
//! * [`Manifest`] — the **single** manifest format covering GitHub releases,
//!   daemon channels, git repositories, and direct URLs across APKs, binaries,
//!   repos, fonts, and dictionaries.
//! * [`Fuente`] — all **four** package sources behind one uniform API
//!   ([`Fuente::listar_disponibles`]) producing [`Manifest`] values.
//! * [`comprobar_actualizacion`] — decides updates by **comparing SHA-256**
//!   rather than version strings: identical content downloads **zero bytes**.
//! * [`descargar_resumible`] — HTTP range-resumable download
//!   (`Range: bytes=N-`), verifies SHA-256 **before** installation, and swaps
//!   files **atomically** via `rename` (never `cp`).
//! * [`instalar_con_rollback`] — preserves the previous binary as `.prev` and
//!   returns a [`Rollback`] record on failure.
//! * [`IndicePaquetes`] — the **unified view**: installed artifacts (APKs,
//!   binaries, repos) × available manifests × **what is outdated and why**.
//!
//! # Efficiency Guarantees
//!
//! * **Zero downloads** when the destination already matches the target SHA-256.
//! * **Resumable**: interrupted transfers continue via `Range: bytes=N-`.
//! * **Per-provider cursors** (`ETag` / `Last-Modified`) avoid re-reading
//!   unchanged manifests.
//! * **Failure quarantine** backs off broken providers instead of hammering them.
//! * **Atomic replacement** never corrupts a running binary.
//!
//! Constraints: pure Rust, zero new dependencies (`serde`, `serde_json`,
//! `sha2`, `ureq` are already in `Cargo.toml`), and **no secrets** in
//! manifests (credentials live exclusively in the secret store).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ========================================================================= //
// Constants
// ========================================================================= //

/// Manifest **schema** version; increment on breaking schema changes.
pub const SCHEMA_VERSION: u32 = 1;

/// Canonical manifest filename inside a git repository.
pub const MANIFEST_FILE: &str = "pkg-manifest.json";

/// Legacy fallback manifest filename accepted for older repositories.
pub const MANIFEST_FILE_ALT: &str = "manifest.json";

/// Subdirectory under `state_dir` holding `pkgmgr` state.
pub const ESTADO_DIR: &str = "pkgmgr";

/// Filename storing per-provider HTTP cursors (`ETag` / `Last-Modified`).
pub const CURSORES_FILE: &str = "cursors.json";

/// Filename storing per-provider failure quarantine records.
pub const FALLOS_FILE: &str = "fallos.json";

/// Filename storing user-configured package sources.
pub const FUENTES_FILE: &str = "fuentes.json";

/// Maximum accepted manifest download size (32 MiB).
pub const MAX_MANIFEST_BYTES: u64 = 32 * 1024 * 1024;

/// Maximum accepted artifact download size (2 GiB).
pub const MAX_ARTIFACT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// HTTP `User-Agent` header sent by `pkgmgr`.
pub const USER_AGENT: &str = "MegaDaemon-pkgmgr/13.4 (+https://github.com/boolforge/megadaemon)";

/// Default timeout for manifest HTTP requests (seconds).
pub const TIMEOUT_MANIFESTO_SECS: u64 = 20;
/// Default timeout for large artifact downloads (seconds).
pub const TIMEOUT_DESCARGA_SECS: u64 = 600;

/// Base backoff duration for provider failure quarantine (seconds).
pub const BACKOFF_BASE_SECS: u64 = 300;
/// Maximum backoff duration for provider failure quarantine (seconds).
pub const BACKOFF_MAX_SECS: u64 = 6 * 3600;

// ========================================================================= //
// Schema Types
// ========================================================================= //

/// Kind of artifact carried inside a [`Manifest`].
///
/// **One format for all providers**: `kind` describes *what* the file is, not
/// *where* it comes from (that belongs to [`Fuente`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoAsset {
    /// Android APK package.
    Apk,
    /// Native executable binary (daemon, helpers, etc.).
    Binary,
    /// Git repository snapshot.
    Repo,
    /// Font file (`.ttf`, `.otf`).
    Font,
    /// Dictionary file (hunspell, word lists, etc.).
    Dict,
}

impl TipoAsset {
    /// Stable lowercase identifier used in JSON and tables.
    pub fn as_str(&self) -> &'static str {
        match self {
            TipoAsset::Apk => "apk",
            TipoAsset::Binary => "binary",
            TipoAsset::Repo => "repo",
            TipoAsset::Font => "font",
            TipoAsset::Dict => "dict",
        }
    }

    /// Parses an asset kind from text (`"apk"`, `"binary"`, etc.), accepting
    /// common singular, plural, and localized aliases.
    pub fn from_str(s: &str) -> Option<TipoAsset> {
        match s.trim().to_ascii_lowercase().as_str() {
            "apk" | "apks" | "android" => Some(TipoAsset::Apk),
            "binary" | "bin" | "binarios" | "exe" => Some(TipoAsset::Binary),
            "repo" | "repos" | "git" => Some(TipoAsset::Repo),
            "font" | "fonts" | "fuente" | "fuentes" => Some(TipoAsset::Font),
            "dict" | "dicts" | "diccionario" | "diccionarios" => Some(TipoAsset::Dict),
            _ => None,
        }
    }
}

impl std::fmt::Display for TipoAsset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An artifact entry inside a [`Manifest`].
///
/// Shared uniformly across F-Droid APKs, CI-published daemon binaries, git
/// repositories, fonts, and dictionaries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    /// Stable artifact name (for an APK, the Android package ID).
    ///
    /// Strict rule: **no path separators** (`/` or `\`), no `..`, and no
    /// control characters.
    pub name: String,
    /// Artifact category.
    pub kind: TipoAsset,
    /// Target operating system (`android`, `linux`, `any`).
    pub os: String,
    /// Target CPU architecture (`arm64`, `x86_64`, `any`).
    pub arch: String,
    /// Download URL (must use `https://`).
    pub url: String,
    /// Expected SHA-256 hex digest (64 hex characters).
    pub sha256: String,
    /// Artifact size in bytes (must be > 0).
    pub size: u64,
    /// Optional signature or reference commit.
    ///
    /// * APK: signing certificate fingerprint.
    /// * Repo: git **commit** hash (repo identity is the commit, not a file hash).
    /// * Binary: release signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// Returns `true` if `s` is a valid 64-character ASCII hexadecimal SHA-256 digest.
fn is_valid_sha256(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

impl Asset {
    /// Constructs an [`Asset`] with all required fields and no signature.
    pub fn nuevo(
        name: &str,
        kind: TipoAsset,
        os: &str,
        arch: &str,
        url: &str,
        sha256: &str,
        size: u64,
    ) -> Asset {
        Asset {
            name: name.to_string(),
            kind,
            os: os.to_string(),
            arch: arch.to_string(),
            url: url.to_string(),
            sha256: sha256.to_string(),
            size,
            signature: None,
        }
    }

    /// Performs **strict** validation of all artifact fields.
    pub fn validar(&self) -> Result<(), String> {
        // --- name ---------------------------------------------------------
        if self.name.trim().is_empty() {
            return Err("el asset no tiene nombre".to_string());
        }
        if self.name.len() > 128 {
            return Err(format!(
                "el nombre del asset es demasiado largo ({} > 128): {}",
                self.name.len(),
                self.name
            ));
        }
        if self.name.contains('/') || self.name.contains('\\') {
            return Err(format!(
                "el nombre del asset lleva separadores de ruta: {}",
                self.name
            ));
        }
        if self.name.contains("..") {
            return Err(format!(
                "el nombre del asset lleva '..' (podría escapar del directorio): {}",
                self.name
            ));
        }
        if self.name == "." {
            return Err("el nombre del asset no puede ser '.'".to_string());
        }
        if let Some(c) = self.name.chars().find(|c| c.is_control()) {
            return Err(format!(
                "el nombre del asset tiene un carácter de control (0x{:02x})",
                c as u32
            ));
        }

        // --- os / arch ----------------------------------------------------
        for (field, value) in [("os", &self.os), ("arch", &self.arch)] {
            if value.trim().is_empty() {
                return Err(format!("el asset {} no declara '{field}'", self.name));
            }
            if value.len() > 16 {
                return Err(format!(
                    "el {field} del asset {} es demasiado largo: {value}",
                    self.name
                ));
            }
            if !value
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
            {
                return Err(format!(
                    "el {field} del asset {} sólo admite [a-z0-9_-]: {value}",
                    self.name
                ));
            }
        }

        // --- url ----------------------------------------------------------
        if !self.url.starts_with("https://") {
            return Err(format!(
                "la url del asset {} no es https: {}",
                self.name, self.url
            ));
        }
        if self.url.len() <= "https://".len() {
            return Err(format!("la url del asset {} no tiene host", self.name));
        }
        if self
            .url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(format!(
                "la url del asset {} tiene espacios o caracteres de control",
                self.name
            ));
        }

        // --- sha256 -------------------------------------------------------
        if !is_valid_sha256(&self.sha256) {
            return Err(format!(
                "el sha256 del asset {} no son 64 hexadecimales: {}",
                self.name, self.sha256
            ));
        }

        // --- size ---------------------------------------------------------
        if self.size == 0 {
            return Err(format!("el asset {} declara tamaño 0", self.name));
        }

        Ok(())
    }
}

/// The **unified manifest** schema shared by all package sources.
///
/// ```json
/// {
///   "schema_version": 1,
///   "version": "13.4.0",
///   "released_at": "2026-11-21T00:00:00Z",
///   "assets": [
///     {
///       "name": "megadaemon-core",
///       "kind": "binary",
///       "os": "android",
///       "arch": "arm64",
///       "url": "https://example.org/megadaemon-core-android-arm64",
///       "sha256": "…64 hex…",
///       "size": 12345678
///     }
///   ]
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// Schema format version (currently `1`).
    pub schema_version: u32,
    /// Release version string in semver-like format (`13.4.0`, `1.2.3-rc1`).
    pub version: String,
    /// Publication timestamp in ISO-8601 format (`2026-11-21T00:00:00Z`).
    pub released_at: String,
    /// Published artifacts in this release.
    pub assets: Vec<Asset>,
}

impl Manifest {
    /// Creates an empty manifest scaffold (useful for tests or builders).
    pub fn vacio() -> Manifest {
        Manifest {
            schema_version: SCHEMA_VERSION,
            version: "0.0.0".to_string(),
            released_at: "1970-01-01T00:00:00Z".to_string(),
            assets: Vec::new(),
        }
    }

    /// Performs **strict** validation of the entire manifest.
    ///
    /// Rules:
    /// * `schema_version` must equal [`SCHEMA_VERSION`].
    /// * `version` must pass [`version_valida`].
    /// * `released_at` must pass [`fecha_iso_valida`].
    /// * At least one asset must be declared (an empty manifest typically
    ///   signals a truncated response).
    /// * Every asset must pass [`Asset::validar`].
    pub fn validar(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "schema_version {} no soportada (esta versión entiende la {})",
                self.schema_version, SCHEMA_VERSION
            ));
        }
        if !version_valida(&self.version) {
            return Err(format!(
                "la versión '{}' no es semver (se espera MAJOR.MINOR[.PATCH][-pre][+build])",
                self.version
            ));
        }
        if !fecha_iso_valida(&self.released_at) {
            return Err(format!(
                "released_at '{}' no es una fecha ISO-8601 (AAAA-MM-DDThh:mm:ssZ)",
                self.released_at
            ));
        }
        if self.assets.is_empty() {
            return Err("el manifiesto no declara ningún asset".to_string());
        }
        for asset in &self.assets {
            asset.validar()?;
        }
        Ok(())
    }

    /// Parses and validates a manifest from a JSON string.
    pub fn de_json(text: &str) -> Result<Manifest, String> {
        let manifest: Manifest = serde_json::from_str(text)
            .map_err(|e| format!("el manifiesto no es un JSON válido de este esquema: {e}"))?;
        manifest.validar()?;
        Ok(manifest)
    }

    /// Serializes the manifest to pretty-printed JSON with a trailing newline.
    pub fn a_json_texto(&self) -> String {
        let mut out = serde_json::to_string_pretty(self).unwrap_or_default();
        out.push('\n');
        out
    }

    /// Converts the manifest to a [`serde_json::Value`].
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// Finds the best matching asset for `(kind, name, os, arch)`.
    ///
    /// Exact `(os, arch)` matches win, followed by `("any", "any")`, then
    /// single-dimension matches, then the first remaining candidate.
    pub fn asset_para(&self, kind: TipoAsset, name: &str, os: &str, arch: &str) -> Option<&Asset> {
        let mut best: Option<(&Asset, u8)> = None;
        for candidate in self
            .assets
            .iter()
            .filter(|a| a.kind == kind && a.name == name)
        {
            let prio = platform_priority(candidate, os, arch);
            if best.map_or(true, |(_, best_prio)| prio < best_prio) {
                best = Some((candidate, prio));
            }
        }
        best.map(|(asset, _)| asset)
    }

    /// Returns all assets matching `kind`.
    pub fn assets_de(&self, kind: TipoAsset) -> Vec<&Asset> {
        self.assets.iter().filter(|a| a.kind == kind).collect()
    }
}

/// Computes platform match priority for an asset (lower is better).
fn platform_priority(asset: &Asset, os: &str, arch: &str) -> u8 {
    let os_match = asset.os == os;
    let arch_match = asset.arch == arch;
    if os_match && arch_match {
        0
    } else if asset.os == "any" && asset.arch == "any" {
        1
    } else if os_match || arch_match {
        2
    } else {
        3
    }
}

/// Returns `true` if `v` is a valid semver-like version string.
///
/// Accepts an optional leading `v`, 1 to 3 numeric dot-separated components,
/// an optional `-pre` suffix, and optional `+build` metadata.
pub fn version_valida(v: &str) -> bool {
    let s = v.trim();
    if s.is_empty() {
        return false;
    }
    let s = s.strip_prefix('v').unwrap_or(s);
    // Optional +build metadata
    let s = match s.split_once('+') {
        Some((base, build)) => {
            if build.is_empty()
                || !build
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            {
                return false;
            }
            base
        }
        None => s,
    };
    // Optional -pre suffix
    let s = match s.split_once('-') {
        Some((base, pre)) => {
            if pre.is_empty()
                || !pre
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            {
                return false;
            }
            base
        }
        None => s,
    };
    let parts: Vec<&str> = s.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return false;
    }
    parts
        .iter()
        .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// Returns `true` if `s` starts with an ISO-8601 timestamp (`YYYY-MM-DDThh:mm:ss...`).
pub fn fecha_iso_valida(s: &str) -> bool {
    let s = s.trim();
    if s.len() < 20 {
        return false;
    }
    let bytes = s.as_bytes();
    let is_digits = |r: std::ops::Range<usize>| r.into_iter().all(|i| bytes[i].is_ascii_digit());
    is_digits(0..4)
        && bytes[4] == b'-'
        && is_digits(5..7)
        && bytes[7] == b'-'
        && is_digits(8..10)
        && (bytes[10] == b'T' || bytes[10] == b' ')
        && is_digits(11..13)
        && bytes[13] == b':'
        && is_digits(14..16)
        && bytes[16] == b':'
        && is_digits(17..19)
}

// ========================================================================= //
// Local State: Installed Artifacts
// ========================================================================= //

/// An artifact currently **installed** on this device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instalado {
    /// Artifact kind.
    pub kind: TipoAsset,
    /// Stable artifact name (package ID, binary name, repo name, etc.).
    pub name: String,
    /// Installed version string (or branch name for a git repo).
    pub version: String,
    /// SHA-256 of the installed content (empty if unavailable).
    pub sha256: String,
    /// Installed file size in bytes (`0` if unknown).
    pub size: u64,
    /// Local filesystem path.
    pub path: String,
    /// Signature or git commit hash (for repos, the HEAD commit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// Discovery source (`inventario`, `directorio`, `git`, etc.).
    #[serde(default)]
    pub source: String,
}

impl Instalado {
    /// Constructs an [`Instalado`] record with required fields and empty metadata.
    pub fn nuevo(kind: TipoAsset, name: &str, path: &str) -> Instalado {
        Instalado {
            kind,
            name: name.to_string(),
            version: String::new(),
            sha256: String::new(),
            size: 0,
            path: path.to_string(),
            signature: None,
            source: String::new(),
        }
    }
}

/// Recommended action for an artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accion {
    /// A newer/different artifact is available and should be installed.
    Actualizar,
    /// Already up to date (matching SHA-256 or commit).
    YaAlDia,
    /// Available in a manifest but not currently installed.
    NoInstalado,
    /// Cannot determine status (missing local hash or missing source).
    Desconocido,
}

impl Accion {
    /// Stable string label used in tables and JSON summaries.
    pub fn as_str(&self) -> &'static str {
        match self {
            Accion::Actualizar => "Actualizar",
            Accion::YaAlDia => "YaAlDia",
            Accion::NoInstalado => "NoInstalado",
            Accion::Desconocido => "Desconocido",
        }
    }
}

/// Reason explaining why a given [`Accion`] was selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motivo {
    /// Installed SHA-256 (or commit) matches the available artifact.
    MismoSha,
    /// Installed SHA-256 (or commit) differs ⇒ download required.
    ShaDistinto,
    /// No local hash available, but the version string differs.
    VersionDistinta,
    /// No local hash and version matches: cannot prove equality, so skip download.
    SinHash,
    /// No available manifest source covers this artifact.
    SinFuente,
    /// Artifact is available remotely but not installed locally.
    NoInstalado,
}

impl Motivo {
    /// Stable snake_case identifier.
    pub fn as_str(&self) -> &'static str {
        match self {
            Motivo::MismoSha => "mismo_sha",
            Motivo::ShaDistinto => "sha_distinto",
            Motivo::VersionDistinta => "version_distinta",
            Motivo::SinHash => "sin_hash",
            Motivo::SinFuente => "sin_fuente",
            Motivo::NoInstalado => "no_instalado",
        }
    }
}

/// A pending update ready to be downloaded and installed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Actualizacion {
    /// Target asset from the manifest.
    pub asset: Asset,
    /// Decision reason.
    pub motivo: Motivo,
    /// Action (always [`Accion::Actualizar`] here).
    pub accion: Accion,
    /// Human-readable explanation.
    pub detalle: String,
    /// Bytes to download (`0` if already cached locally).
    pub bytes_a_descargar: u64,
}

/// Returns `true` if two git commit hashes refer to the same commit.
///
/// Local repos often report a short SHA (`git log --oneline`) while manifests
/// store the full SHA, so a prefix match counts as equal.
pub fn mismo_commit(a: &str, b: &str) -> bool {
    let a = a.trim().to_ascii_lowercase();
    let b = b.trim().to_ascii_lowercase();
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a == b || a.starts_with(&b) || b.starts_with(&a)
}

/// Evaluates an `(installed, available)` pair into `(Accion, Motivo)`.
///
/// **SHA-256 takes precedence**: identical content requires no update even if
/// version labels differ (a rebuild with identical bytes is not an update).
pub fn evaluar(
    installed: Option<&Instalado>,
    asset: Option<&Asset>,
    manifest_version: &str,
) -> (Accion, Motivo) {
    match (installed, asset) {
        (None, None) | (Some(_), None) => (Accion::Desconocido, Motivo::SinFuente),
        (None, Some(_)) => (Accion::NoInstalado, Motivo::NoInstalado),
        (Some(inst), Some(avail)) => {
            // Repositories are identified by commit hash in `signature`, not file SHA-256.
            if avail.kind == TipoAsset::Repo {
                let avail_commit = avail.signature.as_deref().unwrap_or("");
                let inst_commit = inst.signature.as_deref().unwrap_or("");
                if !avail_commit.is_empty() && !inst_commit.is_empty() {
                    return if mismo_commit(avail_commit, inst_commit) {
                        (Accion::YaAlDia, Motivo::MismoSha)
                    } else {
                        (Accion::Actualizar, Motivo::ShaDistinto)
                    };
                }
                // Without commits we cannot compare (repo `version` is a branch name).
                return (Accion::Desconocido, Motivo::SinHash);
            }
            // General case: compare by SHA-256.
            if !inst.sha256.is_empty() && !avail.sha256.is_empty() {
                return if inst.sha256.eq_ignore_ascii_case(&avail.sha256) {
                    (Accion::YaAlDia, Motivo::MismoSha)
                } else {
                    (Accion::Actualizar, Motivo::ShaDistinto)
                };
            }
            // Fallback when no hash is present: compare version strings.
            if !inst.version.is_empty()
                && !manifest_version.is_empty()
                && inst.version != manifest_version
            {
                return (Accion::Actualizar, Motivo::VersionDistinta);
            }
            (Accion::Desconocido, Motivo::SinHash)
        }
    }
}

/// Checks whether `installed` needs an update from `available` by comparing
/// **SHA-256** (or commit hash for repos).
///
/// Returns `None` when no download is needed:
/// * the asset is absent from the manifest;
/// * the installed SHA-256 matches the manifest asset (zero bytes downloaded);
/// * hashes are unavailable and version strings match.
pub fn comprobar_actualizacion(
    installed: &Instalado,
    available: &Manifest,
) -> Option<Actualizacion> {
    let asset = available.asset_para(installed.kind, &installed.name, "any", "any")?;
    let (action, reason) = evaluar(Some(installed), Some(asset), &available.version);
    if action != Accion::Actualizar {
        return None;
    }
    let detail = match reason {
        Motivo::ShaDistinto => format!(
            "sha-256 distinto: instalado {}…, disponible {}…",
            short_hash(&installed.sha256),
            short_hash(&asset.sha256)
        ),
        Motivo::VersionDistinta => format!(
            "versión distinta: instalada {}, disponible {}",
            installed.version, available.version
        ),
        _ => "hay que actualizar".to_string(),
    };
    Some(Actualizacion {
        asset: asset.clone(),
        motivo: reason,
        accion: action,
        detalle: detail,
        bytes_a_descargar: asset.size,
    })
}

/// Truncates a hash to 12 characters with an ellipsis for display.
fn short_hash(hash: &str) -> String {
    if hash.len() <= 12 {
        hash.to_string()
    } else {
        format!("{}…", &hash[..12])
    }
}

// ========================================================================= //
// HTTP Transport (injectable for offline testing)
// ========================================================================= //

/// HTTP response for a **text** request (manifests).
#[derive(Debug, Clone, Default)]
pub struct RespuestaHttp {
    /// HTTP status code.
    pub status: u16,
    /// Raw response body bytes.
    pub cuerpo: Vec<u8>,
    /// `ETag` header (for provider cursors).
    pub etag: Option<String>,
    /// `Last-Modified` header (for provider cursors).
    pub last_modified: Option<String>,
    /// Declared `Content-Length`, if present.
    pub content_length: Option<u64>,
}

impl RespuestaHttp {
    /// Decodes the body as lossy UTF-8 text.
    pub fn texto(&self) -> String {
        String::from_utf8_lossy(&self.cuerpo).to_string()
    }

    /// Returns `true` when the server replied `304 Not Modified`.
    pub fn no_modificado(&self) -> bool {
        self.status == 304
    }
}

/// Streaming **binary** download response whose body implements [`Read`].
///
/// Enables downloading large binaries (e.g., 200 MiB) on memory-constrained
/// mobile devices while computing SHA-256 in a single streaming pass.
pub struct DescargaBinaria {
    /// HTTP status code (`206` = resumed partial content, `200` = full body).
    pub status: u16,
    /// `ETag` header of the resource.
    pub etag: Option<String>,
    /// `Last-Modified` header of the resource.
    pub last_modified: Option<String>,
    /// Total resource length reported by the server, if any.
    pub content_length: Option<u64>,
    /// Streaming response body reader.
    pub reader: Box<dyn Read>,
}

/// Injectable HTTP transport trait enabling deterministic offline tests.
pub trait Transportador {
    /// Fetches a text payload (subject to [`MAX_MANIFEST_BYTES`]).
    fn get_texto(&self, url: &str, headers: &[(&str, &str)]) -> Result<RespuestaHttp, String>;

    /// Opens a streaming binary download with an optional byte `offset`.
    fn get_binario(
        &self,
        url: &str,
        offset: u64,
        headers: &[(&str, &str)],
    ) -> Result<DescargaBinaria, String>;
}

/// Production HTTP transport backed by `ureq`.
pub struct TransporteUreq {
    /// Short-timeout agent for small manifest fetches.
    text_agent: ureq::Agent,
    /// Long-timeout agent for large binary/APK downloads.
    binary_agent: ureq::Agent,
}

impl TransporteUreq {
    /// Creates a transport with the default manifest and download timeouts.
    pub fn nuevo() -> TransporteUreq {
        TransporteUreq::con_timeouts(
            Duration::from_secs(TIMEOUT_MANIFESTO_SECS),
            Duration::from_secs(TIMEOUT_DESCARGA_SECS),
        )
    }

    /// Creates a transport with custom timeouts for manifest and binary requests.
    pub fn con_timeouts(manifest_timeout: Duration, download_timeout: Duration) -> TransporteUreq {
        // Two separate agents: manifests must fail fast, while large APKs need
        // generous transfer time.
        TransporteUreq {
            text_agent: Self::build_agent(manifest_timeout),
            binary_agent: Self::build_agent(download_timeout),
        }
    }

    /// Builds a `ureq::Agent` configured to surface 4xx/5xx status codes directly.
    fn build_agent(global_timeout: Duration) -> ureq::Agent {
        ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .timeout_global(Some(global_timeout))
                .timeout_connect(Some(Duration::from_secs(6)))
                // Keep 4xx/5xx responses intact so callers can distinguish 404 from 500.
                .http_status_as_error(false)
                .build(),
        )
    }

    /// Prepends the default `User-Agent` header to any caller-supplied headers.
    fn default_headers<'a>(extra: &'a [(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
        let mut headers = Vec::with_capacity(1 + extra.len());
        headers.push(("User-Agent", USER_AGENT));
        headers.extend_from_slice(extra);
        headers
    }
}

impl Default for TransporteUreq {
    fn default() -> Self {
        TransporteUreq::nuevo()
    }
}

/// Extracts `ETag`, `Last-Modified`, and `Content-Length` from response headers.
fn response_headers(
    headers: &ureq::http::HeaderMap,
) -> (Option<String>, Option<String>, Option<u64>) {
    let etag = headers
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let last_modified = headers
        .get("last-modified")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let content_length = headers
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    (etag, last_modified, content_length)
}

impl Transportador for TransporteUreq {
    fn get_texto(&self, url: &str, headers: &[(&str, &str)]) -> Result<RespuestaHttp, String> {
        let mut req = self.text_agent.get(url);
        for (k, v) in Self::default_headers(headers) {
            req = req.header(k, v);
        }
        let resp = req
            .call()
            .map_err(|e| format!("fallo HTTP al pedir {url}: {e}"))?;
        let status = resp.status().as_u16();
        let (etag, last_modified, content_length) = response_headers(resp.headers());
        let mut body = resp.into_body();
        let bytes = body
            .with_config()
            .limit(MAX_MANIFEST_BYTES)
            .read_to_vec()
            .map_err(|e| format!("no se pudo leer el cuerpo de {url}: {e}"))?;
        Ok(RespuestaHttp {
            status,
            cuerpo: bytes,
            etag,
            last_modified,
            content_length,
        })
    }

    fn get_binario(
        &self,
        url: &str,
        _offset: u64,
        headers: &[(&str, &str)],
    ) -> Result<DescargaBinaria, String> {
        let mut req = self.binary_agent.get(url);
        for (k, v) in Self::default_headers(headers) {
            req = req.header(k, v);
        }
        let resp = req
            .call()
            .map_err(|e| format!("fallo HTTP al descargar {url}: {e}"))?;
        let status = resp.status().as_u16();
        let (etag, last_modified, content_length) = response_headers(resp.headers());
        let reader = resp.into_body().into_reader();
        Ok(DescargaBinaria {
            status,
            etag,
            last_modified,
            content_length,
            reader: Box::new(reader),
        })
    }
}

// ========================================================================= //
// Sources: All Four Providers Behind One Uniform API
// ========================================================================= //

/// GitHub Release package source (CI publishes one per commit tagged `v<sha>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitHubRelease {
    /// Repository owner (e.g., `boolforge`).
    pub owner: String,
    /// Repository name (e.g., `megadaemon`).
    pub repo: String,
    /// Specific release tag or `"latest"`.
    pub tag: String,
}

impl GitHubRelease {
    /// Builds the GitHub REST API URL for this release.
    pub fn url_api(&self) -> String {
        if self.tag.is_empty() || self.tag == "latest" {
            format!(
                "https://api.github.com/repos/{}/{}/releases/latest",
                self.owner, self.repo
            )
        } else {
            format!(
                "https://api.github.com/repos/{}/{}/releases/tags/{}",
                self.owner, self.repo, self.tag
            )
        }
    }

    /// Converts a GitHub Releases API JSON response into a validated [`Manifest`].
    ///
    /// Uses each asset's `digest` (`"sha256:abcd…"`) when present, falling back
    /// to `digests` (e.g., sibling `.sha256` files published by CI).
    pub fn manifest_desde_json(
        doc: &Value,
        digests: &BTreeMap<String, String>,
    ) -> Result<Manifest, String> {
        let tag = doc
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let published = doc
            .get("published_at")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let list = doc
            .get("assets")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "la release de GitHub no trae la lista 'assets'".to_string())?;

        let mut assets = Vec::new();
        for item in list {
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            let url = item
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            let mut sha = item
                .get("digest")
                .and_then(|v| v.as_str())
                .map(|d| d.trim_start_matches("sha256:").to_string())
                .unwrap_or_default();
            if sha.is_empty() {
                if let Some(d) = digests.get(&name) {
                    sha = d.trim().to_string();
                }
            }
            let (os, arch) = infer_platform(&name);
            assets.push(Asset {
                name: asset_name_from_file(&name),
                kind: infer_asset_kind(&name),
                os,
                arch,
                url,
                sha256: sha.to_ascii_lowercase(),
                size,
                signature: None,
            });
        }
        if assets.is_empty() {
            return Err("la release no tiene assets utilizables".to_string());
        }
        let version = if tag.is_empty() {
            "0.0.0".to_string()
        } else {
            normalizar_version_tag(&tag)
        };
        let manifest = Manifest {
            schema_version: SCHEMA_VERSION,
            version,
            released_at: if published.is_empty() {
                ahora_iso()
            } else {
                published
            },
            assets,
        };
        manifest.validar()?;
        Ok(manifest)
    }
}

/// Normalizes a release tag (e.g., `v1.2.3`, `v13.4.0-rc1`, or a commit SHA)
/// into a valid semver string.
pub fn normalizar_version_tag(tag: &str) -> String {
    let trimmed = tag.trim();
    let stripped = trimmed.strip_prefix('v').unwrap_or(trimmed);
    if version_valida(stripped) {
        return stripped.to_string();
    }
    // Non-semver tags (such as raw commit SHAs) are encoded as build metadata:
    // `0.0.0+<sanitized>`, keeping semver compliance.
    let clean: String = stripped
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("0.0.0+{}", clean.trim_matches('-'))
}

/// Daemon `channel.json` package source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelJson {
    /// URL pointing to `channel.json`.
    pub url: String,
}

impl ChannelJson {
    /// Extracts a validated [`Manifest`] from a channel JSON document.
    ///
    /// Supports both formats:
    /// * `{"manifest": {…}}` — preferred nested manifest object;
    /// * `{"assets": [...], "version": "...", "released_at": "..."}` — inline
    ///   top-level manifest fields.
    pub fn manifest_desde_doc(doc: &Value) -> Result<Manifest, String> {
        if let Some(m) = doc.get("manifest") {
            if m.is_object() {
                let parsed: Manifest = serde_json::from_value(m.clone())
                    .map_err(|e| format!("el 'manifest' del canal no es válido: {e}"))?;
                parsed.validar()?;
                return Ok(parsed);
            }
        }
        if let Some(arr) = doc.get("assets").and_then(|v| v.as_array()) {
            let version = doc
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or("0.0.0")
                .to_string();
            let released_at = doc
                .get("released_at")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let assets: Vec<Asset> = arr
                .iter()
                .filter_map(|v| serde_json::from_value::<Asset>(v.clone()).ok())
                .collect();
            let manifest = Manifest {
                schema_version: SCHEMA_VERSION,
                version,
                released_at: if released_at.is_empty() {
                    ahora_iso()
                } else {
                    released_at
                },
                assets,
            };
            manifest.validar()?;
            return Ok(manifest);
        }
        Err("el channel.json no trae manifiesto (ni 'manifest' ni 'assets')".to_string())
    }
}

/// A package **source** unifying all four provider types behind one API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Fuente {
    /// GitHub Release published by CI.
    Release(GitHubRelease),
    /// Daemon `channel.json` endpoint.
    Canal(ChannelJson),
    /// Git repository serving a manifest file from a specific branch/ref.
    RepoGit {
        /// Repository URL (`https://github.com/owner/repo`).
        url: String,
        /// Branch or git ref.
        rama: String,
    },
    /// Direct URL serving a JSON manifest.
    Directo {
        /// Manifest URL.
        url: String,
    },
}

/// Manifest listing paired with HTTP caching metadata (`ETag`/`Last-Modified`).
///
/// Powers per-provider cursors so unchanged manifests are never re-parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListadoConMeta {
    /// Parsed manifests returned by the provider.
    pub manifiestos: Vec<Manifest>,
    /// Response `ETag` header.
    pub etag: Option<String>,
    /// Response `Last-Modified` header.
    pub last_modified: Option<String>,
    /// `true` if the server replied `304 Not Modified`.
    pub not_modified: bool,
}

impl Fuente {
    /// Returns a stable provider identifier used as cursor and cache key.
    pub fn id(&self) -> String {
        match self {
            Fuente::Release(r) => format!("release:{}/{}@{}", r.owner, r.repo, r.tag),
            Fuente::Canal(c) => format!("canal:{}", c.url),
            Fuente::RepoGit { url, rama } => format!("git:{}@{}", url, rama),
            Fuente::Directo { url } => format!("directo:{}", url),
        }
    }

    /// Returns a human-readable source description (for CLI/UI display).
    pub fn descripcion(&self) -> String {
        match self {
            Fuente::Release(r) => format!("release {}@{}", r.repo, r.tag),
            Fuente::Canal(c) => format!("canal {}", c.url),
            Fuente::RepoGit { url, rama } => format!("repo {} ({})", url, rama),
            Fuente::Directo { url } => format!("directo {}", url),
        }
    }

    /// Fetches all available manifests from this source via the default HTTP
    /// transport.
    pub fn listar_disponibles(&self) -> Result<Vec<Manifest>, String> {
        self.listar_disponibles_con(&TransporteUreq::nuevo())
    }

    /// Fetches all available manifests using an injected [`Transportador`]
    /// (for offline testing).
    pub fn listar_disponibles_con<T: Transportador>(&self, t: &T) -> Result<Vec<Manifest>, String> {
        Ok(self.listar_con_meta(t, &[])?.manifiestos)
    }

    /// Fetches manifests along with HTTP caching metadata (`ETag`,
    /// `Last-Modified`, and `304 Not Modified` detection) for cursor updates.
    pub fn listar_con_meta<T: Transportador>(
        &self,
        t: &T,
        headers: &[(&str, &str)],
    ) -> Result<ListadoConMeta, String> {
        match self {
            Fuente::Release(r) => {
                let resp = t.get_texto(&r.url_api(), headers)?;
                if resp.no_modificado() {
                    return Ok(ListadoConMeta {
                        not_modified: true,
                        ..Default::default()
                    });
                }
                if resp.status == 404 {
                    return Err(format!("no hay ninguna release en {}", r.url_api()));
                }
                if resp.status >= 400 {
                    return Err(format!(
                        "la API de GitHub devolvió {} al pedir {}",
                        resp.status,
                        r.url_api()
                    ));
                }
                let doc: Value = serde_json::from_str(&resp.texto())
                    .map_err(|e| format!("la release de GitHub no es JSON: {e}"))?;
                let digests = release_digests(&doc);
                let manifest = GitHubRelease::manifest_desde_json(&doc, &digests)?;
                Ok(ListadoConMeta {
                    manifiestos: vec![manifest],
                    etag: resp.etag,
                    last_modified: resp.last_modified,
                    not_modified: false,
                })
            }
            Fuente::Canal(c) => {
                let resp = t.get_texto(&c.url, headers)?;
                if resp.no_modificado() {
                    return Ok(ListadoConMeta {
                        not_modified: true,
                        ..Default::default()
                    });
                }
                if resp.status >= 400 {
                    return Err(format!("el canal devolvió {} en {}", resp.status, c.url));
                }
                let doc: Value = serde_json::from_str(&resp.texto())
                    .map_err(|e| format!("el channel.json no es JSON: {e}"))?;
                let manifest = ChannelJson::manifest_desde_doc(&doc)?;
                Ok(ListadoConMeta {
                    manifiestos: vec![manifest],
                    etag: resp.etag,
                    last_modified: resp.last_modified,
                    not_modified: false,
                })
            }
            Fuente::RepoGit { url, rama } => {
                let base = url_raw_de_repo(url, rama)?;
                let mut out = Vec::new();
                let mut meta = ListadoConMeta::default();
                let mut last_error = String::new();
                for filename in [MANIFEST_FILE, MANIFEST_FILE_ALT] {
                    let target = format!("{base}{filename}");
                    let resp = match t.get_texto(&target, headers) {
                        Ok(r) => r,
                        Err(e) => {
                            last_error = e;
                            continue;
                        }
                    };
                    if resp.no_modificado() {
                        return Ok(ListadoConMeta {
                            not_modified: true,
                            ..Default::default()
                        });
                    }
                    if resp.status == 404 {
                        last_error = format!("{target} no existe");
                        continue;
                    }
                    if resp.status >= 400 {
                        last_error = format!("{target} devolvió {}", resp.status);
                        continue;
                    }
                    let doc: Value = match serde_json::from_str(&resp.texto()) {
                        Ok(v) => v,
                        Err(e) => {
                            last_error = format!("{target} no es JSON: {e}");
                            continue;
                        }
                    };
                    out.extend(manifests_from_doc(&doc)?);
                    meta.etag = resp.etag;
                    meta.last_modified = resp.last_modified;
                    if !out.is_empty() {
                        break;
                    }
                }
                if out.is_empty() {
                    return Err(if last_error.is_empty() {
                        format!("el repo {url} no trae manifiesto")
                    } else {
                        last_error
                    });
                }
                meta.manifiestos = out;
                Ok(meta)
            }
            Fuente::Directo { url } => {
                let resp = t.get_texto(url, headers)?;
                if resp.no_modificado() {
                    return Ok(ListadoConMeta {
                        not_modified: true,
                        ..Default::default()
                    });
                }
                if resp.status >= 400 {
                    return Err(format!("la URL devolvió {} en {}", resp.status, url));
                }
                let doc: Value = serde_json::from_str(&resp.texto())
                    .map_err(|e| format!("el manifiesto no es JSON: {e}"))?;
                let manifests = manifests_from_doc(&doc)?;
                Ok(ListadoConMeta {
                    manifiestos: manifests,
                    etag: resp.etag,
                    last_modified: resp.last_modified,
                    not_modified: false,
                })
            }
        }
    }
}

/// Extracts per-asset SHA-256 digests published in a GitHub release JSON payload.
fn release_digests(doc: &Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(list) = doc.get("assets").and_then(|v| v.as_array()) else {
        return out;
    };
    for item in list {
        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
        if name.is_empty() {
            continue;
        }
        if let Some(raw) = item.get("digest").and_then(|v| v.as_str()) {
            let digest = raw.trim_start_matches("sha256:").trim().to_string();
            if digest.len() == 64 {
                out.insert(name.to_string(), digest);
            }
        }
    }
    out
}

/// Parses and validates a non-empty JSON array of manifests.
fn parse_manifest_list(list: &[Value], empty_err: &str) -> Result<Vec<Manifest>, String> {
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let parsed: Manifest = serde_json::from_value(item.clone())
            .map_err(|e| format!("manifiesto inválido en la lista: {e}"))?;
        parsed.validar()?;
        out.push(parsed);
    }
    if out.is_empty() {
        return Err(empty_err.to_string());
    }
    Ok(out)
}

/// Accepts a single manifest object, a JSON array of manifests, or
/// `{"manifests": […]}`.
fn manifests_from_doc(doc: &Value) -> Result<Vec<Manifest>, String> {
    if let Some(list) = doc.get("manifests").and_then(|v| v.as_array()) {
        return parse_manifest_list(list, "la lista 'manifests' está vacía");
    }
    if let Some(list) = doc.as_array() {
        return parse_manifest_list(list, "la lista de manifiestos está vacía");
    }
    let manifest: Manifest = serde_json::from_value(doc.clone())
        .map_err(|e| format!("no es un manifiesto válido: {e}"))?;
    manifest.validar()?;
    Ok(vec![manifest])
}

/// Derives the raw content base URL for a GitHub repository and branch.
pub fn url_raw_de_repo(url: &str, branch: &str) -> Result<String, String> {
    let trimmed_url = url.trim().trim_end_matches('/');
    let branch_ref = if branch.trim().is_empty() {
        "main"
    } else {
        branch.trim()
    };
    if let Some(rest) = trimmed_url.strip_prefix("https://github.com/") {
        let (owner, repo) = rest
            .split_once('/')
            .ok_or_else(|| format!("URL de repo incompleta: {url}"))?;
        let repo = repo.trim_end_matches(".git");
        return Ok(format!(
            "https://raw.githubusercontent.com/{owner}/{repo}/{branch_ref}/"
        ));
    }
    if let Some(rest) = trimmed_url.strip_prefix("https://raw.githubusercontent.com/") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() >= 2 {
            let owner = parts[0];
            let repo = parts[1].trim_end_matches(".git");
            return Ok(format!(
                "https://raw.githubusercontent.com/{owner}/{repo}/{branch_ref}/"
            ));
        }
        return Err(format!("URL cruda incompleta: {url}"));
    }
    Err(format!(
        "no se sabe derivar la URL cruda de '{url}' (sólo se admiten repos de GitHub)"
    ))
}

/// Derives a normalized asset name from a release filename.
///
/// Example: `megadaemon-core-android-arm64` → `megadaemon-core`.
fn asset_name_from_file(filename: &str) -> String {
    let base = filename.rsplit('/').next().unwrap_or(filename);
    for suffix in [
        "-android-arm64",
        "-android-x86_64",
        "-linux-x86_64",
        "-linux-arm64",
        "-linux-aarch64",
    ] {
        if let Some(stripped) = base.strip_suffix(suffix) {
            return stripped.to_string();
        }
    }
    match base.rsplit_once('.') {
        Some((stem, "apk")) => stem.to_string(),
        _ => base.to_string(),
    }
}

/// Infers target `(os, arch)` from a filename.
fn infer_platform(name: &str) -> (String, String) {
    let lower = name.to_ascii_lowercase();
    let os = if lower.contains("android") {
        "android"
    } else if lower.contains("linux") {
        "linux"
    } else if lower.contains("darwin") || lower.contains("macos") {
        "macos"
    } else if lower.contains("windows") {
        "windows"
    } else {
        "any"
    };
    let arch = if lower.contains("x86_64") || lower.contains("amd64") {
        "x86_64"
    } else if lower.contains("arm64") || lower.contains("aarch64") {
        "arm64"
    } else if lower.contains("armv7") || lower.contains("armhf") {
        "arm"
    } else {
        "any"
    };
    (os.to_string(), arch.to_string())
}

/// Infers [`TipoAsset`] from a filename's extension or naming pattern.
fn infer_asset_kind(name: &str) -> TipoAsset {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".apk") {
        TipoAsset::Apk
    } else if lower.ends_with(".ttf") || lower.ends_with(".otf") {
        TipoAsset::Font
    } else if lower.ends_with(".dic") || lower.ends_with(".dict") {
        TipoAsset::Dict
    } else if lower.contains("repo") || lower.ends_with(".tar.gz") {
        TipoAsset::Repo
    } else {
        TipoAsset::Binary
    }
}

// ========================================================================= //
// Legacy `latest.json` Adapter
// ========================================================================= //

/// Converts a legacy CI `latest.json` document into a validated [`Manifest`].
///
/// The legacy format (`{"version","assets":{…},"assets_versioned":{…}}`) omits
/// SHA-256 digests and sizes (stored in sibling `.sha256` files), so callers
/// supply them via `digests` and `sizes` to migrate incrementally without
/// breaking CI. Commit-SHA versions are normalized to `0.0.0+<sha>`.
pub fn adaptar_latest_json(
    doc: &Value,
    base_url: &str,
    digests: &BTreeMap<String, String>,
    sizes: &BTreeMap<String, u64>,
) -> Result<Manifest, String> {
    let raw_version = doc
        .get("version")
        .and_then(|v| v.as_str())
        .or_else(|| doc.get("short").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();
    let version = if raw_version.is_empty() {
        "0.0.0".to_string()
    } else {
        normalizar_version_tag(&raw_version)
    };
    let released_at = doc
        .get("released_at")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let released_at = if released_at.is_empty() {
        ahora_iso()
    } else {
        released_at
    };

    let mut assets = Vec::new();
    for key in ["assets_versioned", "assets"] {
        let Some(map) = doc.get(key).and_then(|v| v.as_object()) else {
            continue;
        };
        for (platform, file_val) in map {
            let Some(file) = file_val.as_str() else {
                continue;
            };
            let asset_name = asset_name_from_file(file);
            let sha = digests
                .get(file)
                .or_else(|| digests.get(&asset_name))
                .cloned()
                .unwrap_or_default();
            let size = sizes
                .get(file)
                .or_else(|| sizes.get(&asset_name))
                .copied()
                .unwrap_or(0);
            let url = format!("{}/{}", base_url.trim_end_matches('/'), file);
            let (os, arch) = match platform.split_once('-') {
                Some((o, a)) => (o.to_string(), a.to_string()),
                None => infer_platform(file),
            };
            assets.push(Asset {
                name: asset_name,
                kind: infer_asset_kind(file),
                os,
                arch,
                url,
                sha256: sha.to_ascii_lowercase(),
                size,
                signature: None,
            });
        }
        if !assets.is_empty() {
            break;
        }
    }
    if assets.is_empty() {
        return Err("el latest.json heredado no declara assets".to_string());
    }
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        version,
        released_at,
        assets,
    };
    manifest.validar()?;
    Ok(manifest)
}

// ========================================================================= //
// Resumable Download + Atomic Install + Rollback
// ========================================================================= //

/// Filename suffix for an in-progress (resumable) download.
pub const SUFIJO_PARCIAL: &str = ".new";
/// Filename suffix storing the previous version for rollback.
pub const SUFIJO_PREVIO: &str = ".prev";

/// Appends `suffix` directly to a path's `OsString` representation.
fn append_suffix(dest: &Path, suffix: &str) -> PathBuf {
    let mut s = dest.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// Returns the partial-download file path (`<dest>.new`) for `dest`.
pub fn ruta_parcial(dest: &Path) -> PathBuf {
    append_suffix(dest, SUFIJO_PARCIAL)
}

/// Returns the previous-version backup path (`<dest>.prev`) for `dest`.
pub fn ruta_previa(dest: &Path) -> PathBuf {
    append_suffix(dest, SUFIJO_PREVIO)
}

/// Computes `(byte_len, sha256_hex)` of a file in streaming mode (constant RAM).
pub fn sha256_de_fichero(path: &Path) -> Result<(u64, String), String> {
    let file =
        fs::File::open(path).map_err(|e| format!("no se puede abrir {}: {e}", path.display()))?;
    crate::drive_client::sha256_reader(file)
}

/// Incremental SHA-256 state for resuming partial downloads without re-reading.
struct PartialHasher {
    hasher: Sha256,
    bytes: u64,
}

impl PartialHasher {
    fn new() -> Self {
        PartialHasher {
            hasher: Sha256::new(),
            bytes: 0,
        }
    }
}

/// Hashes an existing partial file so a resumed download continues from it.
fn hasher_from_file(path: &Path) -> Result<PartialHasher, String> {
    let mut file =
        fs::File::open(path).map_err(|e| format!("no se puede abrir {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut bytes = 0u64;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("error leyendo {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        bytes += n as u64;
    }
    Ok(PartialHasher { hasher, bytes })
}

/// Builds an [`Instalado`] record for a freshly downloaded binary artifact.
fn downloaded_record(dest: &Path, sha256: String, size: u64) -> Instalado {
    Instalado {
        kind: TipoAsset::Binary,
        name: filename_of(dest),
        version: String::new(),
        sha256,
        size,
        path: dest.to_string_lossy().to_string(),
        signature: None,
        source: "descarga".to_string(),
    }
}

/// Downloads an artifact with HTTP range resumption, verifies SHA-256 before
/// installation, and replaces `dest` **atomically**.
///
/// * If `<dest>.new` already exists, sends `Range: bytes=N-` to resume from
///   where a dropped mobile connection stopped.
/// * Computes SHA-256 in the same streaming pass (seeding with any partial
///   bytes already on disk).
/// * Verifies the digest **before** swapping into place; on mismatch, removes
///   the partial file and leaves `dest` untouched.
/// * Installs via atomic `rename` (never `cp`), avoiding `ETXTBSY` on running
///   binaries.
pub fn descargar_resumible(
    url: &str,
    expected_sha256: &str,
    dest: &Path,
) -> Result<Instalado, String> {
    descargar_resumible_con(url, expected_sha256, dest, &TransporteUreq::nuevo())
}

/// Like [`descargar_resumible`], using an injected [`Transportador`].
pub fn descargar_resumible_con<T: Transportador>(
    url: &str,
    expected_sha256: &str,
    dest: &Path,
    t: &T,
) -> Result<Instalado, String> {
    if !is_valid_sha256(expected_sha256) {
        return Err(format!(
            "el sha256 esperado no es válido (64 hex): {expected_sha256}"
        ));
    }
    let partial = ruta_parcial(dest);
    if let Some(dir) = dest.parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir)
                .map_err(|e| format!("no se puede crear {}: {e}", dir.display()))?;
        }
    }

    // 1) Measure and hash any previously downloaded partial file.
    let mut state = hasher_from_file(&partial).unwrap_or_else(|_| PartialHasher::new());
    let mut offset = state.bytes;
    if offset > MAX_ARTIFACT_BYTES {
        let _ = fs::remove_file(&partial);
        return Err("el fichero parcial es demasiado grande; se descarta".to_string());
    }

    // 2) Start or resume the download.
    let range_hdr = format!("bytes={offset}-");
    let headers: Vec<(&str, &str)> = if offset > 0 {
        vec![("Range", range_hdr.as_str())]
    } else {
        Vec::new()
    };
    let mut download = t
        .get_binario(url, offset, &headers)
        .map_err(|e| format!("no se pudo descargar {url}: {e}"))?;

    // 3) Check whether the server honored the Range header.
    let (resumed, resume_offset) = match download.status {
        206 => (true, offset),
        // Server ignored `Range`; restart from byte 0.
        200 => (false, 0),
        416 => {
            // Range Not Satisfiable: partial file may already be complete or corrupt.
            // Verify its SHA-256 before deciding whether to install or discard.
            let computed = hasher_from_file(&partial)
                .map(|h| hex(&h.hasher.finalize()))
                .unwrap_or_default();
            if computed.eq_ignore_ascii_case(expected_sha256) {
                instalar_atomicamente(&partial, dest)?;
                let size = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                return Ok(downloaded_record(dest, computed, size));
            }
            let _ = fs::remove_file(&partial);
            state = PartialHasher::new();
            offset = 0;
            (false, 0)
        }
        status => return Err(format!("la descarga de {url} devolvió {status}")),
    };

    if !resumed && offset > 0 {
        // Restarting from scratch invalidates the partial hash state.
        state = PartialHasher::new();
        let _ = fs::remove_file(&partial);
    }

    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(resume_offset > 0)
        .write(true)
        .truncate(resume_offset == 0)
        .open(&partial)
        .map_err(|e| format!("no se puede abrir {}: {e}", partial.display()))?;

    let mut buf = vec![0u8; 1024 * 1024];
    let mut total = state.bytes;
    loop {
        let n = download
            .reader
            .read(&mut buf)
            .map_err(|e| format!("error de red leyendo {url}: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("error escribiendo {}: {e}", partial.display()))?;
        state.hasher.update(&buf[..n]);
        total += n as u64;
        if total > MAX_ARTIFACT_BYTES {
            return Err("el artefacto supera el tamaño máximo permitido".to_string());
        }
    }
    file.flush()
        .map_err(|e| format!("no se pudo volcar {}: {e}", partial.display()))?;
    drop(file);

    // 4) Verify SHA-256 before touching the destination.
    let computed = hex(&state.hasher.finalize());
    if !computed.eq_ignore_ascii_case(expected_sha256) {
        let _ = fs::remove_file(&partial);
        return Err(format!(
            "sha256 no cuadra: esperado {expected_sha256}, calculado {computed} (no se instala nada)"
        ));
    }

    // 5) Atomically install the verified file, keeping the old one as `.prev`.
    instalar_atomicamente(&partial, dest)?;

    Ok(downloaded_record(dest, computed, total))
}

/// Extracts the final filename component of a path.
fn filename_of(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Atomically replaces `dest` with `src`, preserving any existing file as
/// `<dest>.prev`.
///
/// **Why `rename` instead of `cp`**: overwriting a running executable via `cp`
/// fails with `ETXTBSY` ("Text file busy") and risks leaving a truncated binary
/// if interrupted. `rename` on the same filesystem atomically swaps directory
/// entries with no partial state.
///
/// Preserves the previous file via `hard_link` first (zero-copy and leaves no
/// gap where `dest` is missing), falling back to `copy`, and finally `rename`.
pub fn instalar_atomicamente(src: &Path, dest: &Path) -> Result<(), String> {
    let prev = ruta_previa(dest);
    let _ = fs::remove_file(&prev);
    let had_dest = dest.exists();
    if had_dest && fs::hard_link(dest, &prev).is_err() && fs::copy(dest, &prev).is_err() {
        // Last resort: move the old file aside (leaves a brief gap before rename).
        fs::rename(dest, &prev).map_err(|e| format!("no se pudo apartar {}: {e}", dest.display()))?;
    }
    if let Some(dir) = dest.parent() {
        if !dir.as_os_str().is_empty() {
            let _ = fs::create_dir_all(dir);
        }
    }
    // Same-filesystem `rename` atomically replaces `dest` without `ETXTBSY`.
    fs::rename(src, dest).map_err(|e| {
        // Best-effort restore if the atomic swap failed.
        if had_dest && prev.exists() {
            let _ = fs::rename(&prev, dest);
        }
        format!("no se pudo instalar {}: {e}", dest.display())
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(md) = fs::metadata(dest) {
            if md.is_file() {
                let mut perms = md.permissions();
                // Ensure the installed file has executable bits if none are set.
                if perms.mode() & 0o111 == 0 {
                    perms.set_mode(0o755);
                    let _ = fs::set_permissions(dest, perms);
                }
            }
        }
    }
    Ok(())
}

/// Record describing how an installation rollback was performed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rollback {
    /// Installed destination path.
    pub destino: String,
    /// Path to the preserved previous version (`.prev`).
    pub previo: String,
    /// `true` if the previous version was successfully restored.
    pub restaurado: bool,
    /// Reason triggering the rollback.
    pub motivo: String,
}

/// Structured installation failure carrying an optional [`Rollback`] report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorInstalacion {
    /// Human-readable error explanation.
    pub mensaje: String,
    /// Rollback details if the destination had already been modified.
    pub rollback: Option<Rollback>,
}

impl std::fmt::Display for ErrorInstalacion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.mensaje)?;
        if let Some(r) = &self.rollback {
            write!(
                f,
                " (rollback: {} ← {}, restaurado={})",
                r.destino, r.previo, r.restaurado
            )?;
        }
        Ok(())
    }
}

/// Restores `<dest>.prev` after a post-install failure and builds an
/// [`ErrorInstalacion`].
fn rollback_error(dest: &Path, message: String, reason: &str) -> ErrorInstalacion {
    let restored = restaurar_previo(dest);
    ErrorInstalacion {
        mensaje: message,
        rollback: Some(Rollback {
            destino: dest.to_string_lossy().to_string(),
            previo: ruta_previa(dest).to_string_lossy().to_string(),
            restaurado: restored,
            motivo: reason.to_string(),
        }),
    }
}

/// Installs an artifact from `manifest` to `dest_path` with automatic rollback.
///
/// * Looks up the matching asset by `(kind, name)`.
/// * **Zero-download fast path**: if `dest_path` already has the target SHA-256,
///   returns `Ok(())` without touching the network or disk.
/// * Downloads with range resumption, verifies SHA-256, saves `.prev`, and
///   atomically installs.
/// * On post-install verification failure, restores `.prev` automatically.
///
/// Returns `Result<(), String>`; use [`instalar_con_rollback_detallado`] to
/// inspect the full [`Rollback`] payload.
pub fn instalar_con_rollback(
    installed: &Instalado,
    manifest: &Manifest,
    dest_path: &Path,
) -> Result<(), String> {
    instalar_con_rollback_detallado(installed, manifest, dest_path).map_err(|e| e.mensaje)
}

/// Like [`instalar_con_rollback`], returning structured [`ErrorInstalacion`]
/// details including [`Rollback`].
pub fn instalar_con_rollback_detallado(
    installed: &Instalado,
    manifest: &Manifest,
    dest_path: &Path,
) -> Result<(), ErrorInstalacion> {
    instalar_con_rollback_con(installed, manifest, dest_path, &TransporteUreq::nuevo())
}

/// Like [`instalar_con_rollback_detallado`], using an injected [`Transportador`].
pub fn instalar_con_rollback_con<T: Transportador>(
    installed: &Instalado,
    manifest: &Manifest,
    dest_path: &Path,
    t: &T,
) -> Result<(), ErrorInstalacion> {
    let asset = match manifest.asset_para(installed.kind, &installed.name, "any", "any") {
        Some(a) => a.clone(),
        None => {
            return Err(ErrorInstalacion {
                mensaje: format!(
                    "el manifiesto no declara el asset '{}' ({})",
                    installed.name, installed.kind
                ),
                rollback: None,
            })
        }
    };

    // Fast path: destination already has the exact expected SHA-256.
    if dest_path.exists() {
        if let Ok((_, sha)) = sha256_de_fichero(dest_path) {
            if sha.eq_ignore_ascii_case(&asset.sha256) {
                return Ok(());
            }
        }
    }

    // Resumable download + hash check + atomic swap.
    let partial = ruta_parcial(dest_path);
    if let Err(e) = descargar_resumible_con(&asset.url, &asset.sha256, dest_path, t) {
        return Err(ErrorInstalacion {
            mensaje: e,
            rollback: None,
        });
    }

    // Post-install verification: ensure the file on disk matches the manifest.
    let result = match sha256_de_fichero(dest_path) {
        Ok((_, sha)) if sha.eq_ignore_ascii_case(&asset.sha256) => Ok(()),
        Ok((_, sha)) => Err(rollback_error(
            dest_path,
            format!(
                "la comprobación posterior falló (sha instalado {sha}, esperado {})",
                asset.sha256
            ),
            "el contenido instalado no coincide con el manifiesto",
        )),
        Err(e) => Err(rollback_error(
            dest_path,
            format!("no se pudo comprobar lo instalado: {e}"),
            "no se pudo leer el fichero instalado",
        )),
    };
    if result.is_ok() {
        // Clean up any leftover partial file (normally already renamed away).
        let _ = fs::remove_file(&partial);
    }
    result
}

/// Restores `<dest>.prev` back over `dest`. Returns `true` on success.
pub fn restaurar_previo(dest: &Path) -> bool {
    let prev = ruta_previa(dest);
    if !prev.exists() {
        return false;
    }
    fs::rename(&prev, dest).is_ok()
}

// ========================================================================= //
// Unified Package Index: Installed × Available × Outdated Status
// ========================================================================= //

/// A single row in the unified [`IndicePaquetes`] table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilaPaquete {
    /// Artifact kind (`apk`, `binary`, `repo`, `font`, `dict`).
    pub kind: String,
    /// Artifact name.
    pub nombre: String,
    /// Currently installed version.
    pub instalado_version: String,
    /// Installed SHA-256 (empty if unavailable).
    pub instalado_sha: String,
    /// Latest available version.
    pub disponible_version: String,
    /// Available SHA-256 (empty if unavailable).
    pub disponible_sha: String,
    /// Recommended action.
    pub accion: Accion,
    /// Reason behind the recommended action.
    pub motivo: Motivo,
    /// Human-readable status detail.
    pub detalle: String,
    /// Installed size in bytes.
    pub instalado_size: u64,
    /// Available size in bytes.
    pub disponible_size: u64,
    /// Local path of the installed artifact.
    pub ruta: String,
    /// Source provider identifier (empty if unknown).
    pub fuente: String,
}

impl FilaPaquete {
    /// Serializes this row to its JSON representation.
    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind,
            "nombre": self.nombre,
            "instalado_version": self.instalado_version,
            "instalado_sha": self.instalado_sha,
            "disponible_version": self.disponible_version,
            "disponible_sha": self.disponible_sha,
            "accion": self.accion.as_str(),
            "motivo": self.motivo.as_str(),
            "detalle": self.detalle,
            "instalado_size": self.instalado_size,
            "disponible_size": self.disponible_size,
            "ruta": self.ruta,
            "fuente": self.fuente,
        })
    }
}

/// Unified package index joining installed artifacts with available manifests
/// to show what is outdated and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndicePaquetes {
    /// Sorted index rows (one per artifact).
    pub filas: Vec<FilaPaquete>,
    /// Generation timestamp in ISO-8601 UTC format.
    pub generado_en: String,
}

impl IndicePaquetes {
    /// Builds an index from installed artifacts and anonymous manifests.
    pub fn construir(installed: &[Instalado], available: &[Manifest]) -> IndicePaquetes {
        let pairs: Vec<(String, Manifest)> = available
            .iter()
            .map(|m| (String::new(), m.clone()))
            .collect();
        IndicePaquetes::construir_con_fuentes(installed, &pairs)
    }

    /// Builds an index while preserving the source provider label for each
    /// manifest.
    pub fn construir_con_fuentes(
        installed: &[Instalado],
        sources: &[(String, Manifest)],
    ) -> IndicePaquetes {
        // 1) Flatten available assets: `(kind, name) -> (asset, version, source)`.
        let mut available: BTreeMap<(String, String), (Asset, String, String)> = BTreeMap::new();
        for (source, manifest) in sources {
            for asset in &manifest.assets {
                let key = (asset.kind.as_str().to_string(), asset.name.clone());
                let replace = match available.get(&key) {
                    None => true,
                    Some((_, current_ver, _)) => {
                        comparar_version(&manifest.version, current_ver)
                            == std::cmp::Ordering::Greater
                    }
                };
                if replace {
                    available.insert(
                        key,
                        (asset.clone(), manifest.version.clone(), source.clone()),
                    );
                }
            }
        }

        // 2) Emit one row per installed artifact.
        let mut rows = Vec::new();
        let mut covered: BTreeSet<(String, String)> = BTreeSet::new();
        for inst in installed {
            let key = (inst.kind.as_str().to_string(), inst.name.clone());
            let matched = available.get(&key);
            let (action, reason) = match matched {
                Some((asset, version, _)) => evaluar(Some(inst), Some(asset), version),
                None => (Accion::Desconocido, Motivo::SinFuente),
            };
            let (avail_version, avail_sha, avail_size) = match matched {
                Some((asset, version, _)) => (version.clone(), asset.sha256.clone(), asset.size),
                None => (String::new(), String::new(), 0),
            };
            let detail = format_detail(&action, &reason, inst, matched);
            rows.push(FilaPaquete {
                kind: inst.kind.as_str().to_string(),
                nombre: inst.name.clone(),
                instalado_version: inst.version.clone(),
                instalado_sha: inst.sha256.clone(),
                disponible_version: avail_version,
                disponible_sha: avail_sha,
                accion: action,
                motivo: reason,
                detalle: detail,
                instalado_size: inst.size,
                disponible_size: avail_size,
                ruta: inst.path.clone(),
                fuente: matched.map(|(_, _, s)| s.clone()).unwrap_or_default(),
            });
            covered.insert(key);
        }

        // 3) Emit rows for available artifacts that are not yet installed.
        for (key, (asset, version, source)) in &available {
            if covered.contains(key) {
                continue;
            }
            let (kind, name) = key;
            rows.push(FilaPaquete {
                kind: kind.clone(),
                nombre: name.clone(),
                instalado_version: String::new(),
                instalado_sha: String::new(),
                disponible_version: version.clone(),
                disponible_sha: asset.sha256.clone(),
                accion: Accion::NoInstalado,
                motivo: Motivo::NoInstalado,
                detalle: format!("disponible pero no instalado ({} bytes)", asset.size),
                instalado_size: 0,
                disponible_size: asset.size,
                ruta: String::new(),
                fuente: source.clone(),
            });
        }

        // Stable sort: updates first, then by kind and name.
        rows.sort_by(|a, b| {
            action_priority(a.accion)
                .cmp(&action_priority(b.accion))
                .then_with(|| a.kind.cmp(&b.kind))
                .then_with(|| a.nombre.cmp(&b.nombre))
        });

        IndicePaquetes {
            filas: rows,
            generado_en: ahora_iso(),
        }
    }

    /// Returns only rows requiring installation or update.
    pub fn pendientes(&self) -> Vec<&FilaPaquete> {
        self.filas
            .iter()
            .filter(|f| f.accion == Accion::Actualizar || f.accion == Accion::NoInstalado)
            .collect()
    }

    /// Returns per-action row counts as JSON.
    pub fn resumen(&self) -> Value {
        let mut counts = [0usize; 4];
        for row in &self.filas {
            let idx = match row.accion {
                Accion::Actualizar => 0,
                Accion::YaAlDia => 1,
                Accion::NoInstalado => 2,
                Accion::Desconocido => 3,
            };
            counts[idx] += 1;
        }
        json!({
            "total": self.filas.len(),
            "actualizar": counts[0],
            "ya_al_dia": counts[1],
            "no_instalado": counts[2],
            "desconocido": counts[3],
        })
    }

    /// Serializes the entire index with its summary to JSON.
    pub fn to_json(&self) -> Value {
        json!({
            "ok": true,
            "count": self.filas.len(),
            "generado_en": self.generado_en,
            "resumen": self.resumen(),
            "filas": self.filas.iter().map(FilaPaquete::to_json).collect::<Vec<_>>(),
        })
    }

    /// Renders the index as an aligned plain-text table.
    pub fn tabla(&self) -> String {
        let headers = [
            "KIND",
            "NOMBRE",
            "INSTALADA",
            "DISPONIBLE",
            "ACCION",
            "MOTIVO",
        ];
        let mut cells: Vec<[String; 6]> = Vec::with_capacity(self.filas.len());
        for row in &self.filas {
            cells.push([
                row.kind.clone(),
                row.nombre.clone(),
                if row.instalado_version.is_empty() {
                    "-".to_string()
                } else {
                    row.instalado_version.clone()
                },
                if row.disponible_version.is_empty() {
                    "-".to_string()
                } else {
                    row.disponible_version.clone()
                },
                row.accion.as_str().to_string(),
                row.motivo.as_str().to_string(),
            ]);
        }
        let mut widths = [0usize; 6];
        for (i, h) in headers.iter().enumerate() {
            widths[i] = h.chars().count();
        }
        for row in &cells {
            for (i, cell) in row.iter().enumerate() {
                let len = cell.chars().count();
                if len > widths[i] {
                    widths[i] = len;
                }
            }
        }
        let mut out = String::new();
        let write_row = |out: &mut String, cols: &[String; 6], widths: &[usize; 6]| {
            for (i, cell) in cols.iter().enumerate() {
                out.push_str(cell);
                if i + 1 < cols.len() {
                    let len = cell.chars().count();
                    for _ in len..(widths[i] + 2) {
                        out.push(' ');
                    }
                }
            }
            out.push('\n');
        };
        write_row(&mut out, &headers.map(str::to_string), &widths);
        for row in &cells {
            write_row(&mut out, row, &widths);
        }
        out
    }
}

/// Sort priority for [`Accion`] values (actionable items first).
fn action_priority(action: Accion) -> u8 {
    match action {
        Accion::Actualizar => 0,
        Accion::NoInstalado => 1,
        Accion::Desconocido => 2,
        Accion::YaAlDia => 3,
    }
}

/// Formats a human-readable explanation of an index row's status.
fn format_detail(
    action: &Accion,
    reason: &Motivo,
    inst: &Instalado,
    matched: Option<&(Asset, String, String)>,
) -> String {
    match action {
        Accion::Actualizar => match reason {
            Motivo::ShaDistinto => {
                let avail_sha = matched.map(|e| e.0.sha256.as_str()).unwrap_or("");
                format!(
                    "sha-256 distinto: instalado {}…, disponible {}…",
                    short_hash(&inst.sha256),
                    short_hash(avail_sha)
                )
            }
            Motivo::VersionDistinta => {
                let avail_ver = matched.map(|e| e.1.as_str()).unwrap_or("");
                format!("versión distinta: {} → {}", inst.version, avail_ver)
            }
            _ => "hay que actualizar".to_string(),
        },
        Accion::YaAlDia => "el contenido instalado es idéntico al disponible".to_string(),
        Accion::NoInstalado => "disponible pero no instalado".to_string(),
        Accion::Desconocido => match reason {
            Motivo::SinFuente => "no hay ninguna fuente disponible para este artefacto".to_string(),
            Motivo::SinHash => format!(
                "no se puede verificar el contenido (sin sha-256 local); versión instalada {}",
                if inst.version.is_empty() {
                    "-"
                } else {
                    &inst.version
                }
            ),
            _ => "no se puede saber".to_string(),
        },
    }
}

/// Compares two semver-like version strings numerically by component, falling
/// back to lexicographic comparison on ties.
pub fn comparar_version(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let pa = version_parts(a);
    let pb = version_parts(b);
    for i in 0..pa.len().max(pb.len()) {
        let x = pa.get(i).copied().unwrap_or(0);
        let y = pb.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            Ordering::Equal => continue,
            ord => return ord,
        }
    }
    a.cmp(b)
}

/// Extracts numeric dot-separated components from a version string.
fn version_parts(v: &str) -> Vec<u64> {
    let s = v.trim();
    let s = s.strip_prefix('v').unwrap_or(s);
    let s = s.split(['-', '+']).next().unwrap_or(s);
    s.split('.')
        .map(|p| p.trim().parse::<u64>().unwrap_or(0))
        .collect()
}

// ========================================================================= //
// Per-Provider Cursors and Failure Quarantine
// ========================================================================= //

/// Per-provider HTTP caching cursor avoiding full manifest re-downloads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CursorProveedor {
    /// Stable provider identifier.
    pub id: String,
    /// `ETag` from the last successful response.
    pub etag: Option<String>,
    /// `Last-Modified` from the last successful response.
    pub last_modified: Option<String>,
    /// Combined SHA-256 of the fetched manifest documents.
    pub sha256_manifiesto: String,
    /// Total number of assets in the last fetched manifest set.
    pub assets: usize,
    /// Unix epoch timestamp of the last refresh.
    pub actualizado_en: u64,
    /// Human-readable description of the source.
    pub fuente: String,
}

/// Persisted registry of provider cursors keyed by provider ID.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RegistroCursores {
    /// Cursor map keyed by provider ID.
    pub cursores: BTreeMap<String, CursorProveedor>,
}

/// Quarantine record for a provider that recently failed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FalloProveedor {
    /// Stable provider identifier.
    pub id: String,
    /// Attempted source URL or description.
    pub url: String,
    /// Consecutive failure count.
    pub intentos: u32,
    /// Most recent error message.
    pub ultimo_error: String,
    /// Unix epoch timestamp of the last attempt.
    pub ultimo_intento: u64,
    /// Unix epoch timestamp before which retries are suppressed.
    pub reintentar_tras: u64,
}

/// Persisted registry of provider failure records.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RegistroFallos {
    /// Failure map keyed by provider ID.
    pub fallos: BTreeMap<String, FalloProveedor>,
}

impl RegistroFallos {
    /// Returns `true` if `id` is currently quarantined at timestamp `now`.
    pub fn en_cuarentena(&self, id: &str, now: u64) -> bool {
        self.fallos
            .get(id)
            .map_or(false, |f| now < f.reintentar_tras)
    }

    /// Records a provider failure and computes exponential quarantine backoff.
    pub fn registrar(&mut self, id: &str, url: &str, error: &str, now: u64) {
        let attempts = self.fallos.get(id).map(|f| f.intentos + 1).unwrap_or(1);
        let backoff = BACKOFF_BASE_SECS
            .saturating_mul(1u64 << (attempts.min(6) - 1))
            .min(BACKOFF_MAX_SECS);
        self.fallos.insert(
            id.to_string(),
            FalloProveedor {
                id: id.to_string(),
                url: url.to_string(),
                intentos: attempts,
                ultimo_error: error.to_string(),
                ultimo_intento: now,
                reintentar_tras: now + backoff,
            },
        );
    }

    /// Clears a provider's quarantine record once it succeeds again.
    pub fn limpiar(&mut self, id: &str) {
        self.fallos.remove(id);
    }
}

// ========================================================================= //
// On-Disk State (cursors, failures, cached manifests)
// ========================================================================= //

/// Returns the `pkgmgr` state directory under `state_dir`.
pub fn dir_estado(state_dir: &str) -> PathBuf {
    PathBuf::from(state_dir).join(ESTADO_DIR)
}

/// Returns the path to the provider cursors file.
pub fn ruta_cursores(state_dir: &str) -> PathBuf {
    dir_estado(state_dir).join(CURSORES_FILE)
}

/// Returns the path to the failure quarantine log file.
pub fn ruta_fallos(state_dir: &str) -> PathBuf {
    dir_estado(state_dir).join(FALLOS_FILE)
}

/// Returns the path to a provider's cached manifest JSON file.
pub fn ruta_manifiesto_cache(state_dir: &str, provider_id: &str) -> PathBuf {
    let safe_id = sanitize_id(provider_id);
    dir_estado(state_dir)
        .join("manifests")
        .join(format!("{safe_id}.json"))
}

/// Sanitizes an arbitrary provider ID into a safe filename stem (max 120 chars).
pub fn sanitize_id(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.len() > 120 {
        s[..120].to_string()
    } else {
        s
    }
}

/// Reads the cursor registry from disk (returns an empty registry if missing or corrupt).
pub fn leer_cursores(state_dir: &str) -> RegistroCursores {
    read_json(&ruta_cursores(state_dir)).unwrap_or_default()
}

/// Writes the cursor registry to disk.
pub fn guardar_cursores(state_dir: &str, reg: &RegistroCursores) -> Result<(), String> {
    write_json(&ruta_cursores(state_dir), reg)
}

/// Reads the failure registry from disk (returns an empty registry if missing or corrupt).
pub fn leer_fallos(state_dir: &str) -> RegistroFallos {
    read_json(&ruta_fallos(state_dir)).unwrap_or_default()
}

/// Writes the failure registry to disk.
pub fn guardar_fallos(state_dir: &str, reg: &RegistroFallos) -> Result<(), String> {
    write_json(&ruta_fallos(state_dir), reg)
}

/// Reads and deserializes a JSON file, returning `None` on I/O or parse errors.
fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Serializes `value` as pretty JSON (with trailing newline), creating parent
/// directories if needed.
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("no se puede crear {}: {e}", dir.display()))?;
    }
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    fs::write(path, text).map_err(|e| format!("no se puede escribir {}: {e}", path.display()))
}

/// Result of refreshing a provider with cursor and cache support.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifiestoCacheado {
    /// Manifests returned by the provider (fresh or cached).
    pub manifiestos: Vec<Manifest>,
    /// Updated provider cursor.
    pub cursor: CursorProveedor,
    /// `true` if served unchanged from cache (`304 Not Modified` or fallback).
    pub sin_cambios: bool,
    /// Non-fatal provider error when stale cached manifests were served.
    pub error: Option<String>,
}

/// Persists a provider's manifest list in the local cache.
pub fn guardar_manifiesto_cache(
    state_dir: &str,
    provider_id: &str,
    manifests: &[Manifest],
) -> Result<(), String> {
    write_json(
        &ruta_manifiesto_cache(state_dir, provider_id),
        &manifests,
    )
}

/// Reads a provider's cached manifest list from disk, if present.
pub fn leer_manifiesto_cache(state_dir: &str, provider_id: &str) -> Option<Vec<Manifest>> {
    read_json(&ruta_manifiesto_cache(state_dir, provider_id))
}

/// Refreshes a package source using its cached HTTP cursor (`ETag` /
/// `Last-Modified`) and failure quarantine.
///
/// * Sends `If-None-Match` / `If-Modified-Since` when cached headers exist.
/// * On `304 Not Modified`, serves manifests directly from disk cache without
///   re-downloading.
/// * Skips network calls while the provider is in failure quarantine.
pub fn refrescar_proveedor<T: Transportador>(
    source: &Fuente,
    state_dir: &str,
    t: &T,
) -> Result<ManifiestoCacheado, String> {
    let id = source.id();
    let now = ahora_epoch();
    let mut failures = leer_fallos(state_dir);
    if failures.en_cuarentena(&id, now) {
        let (retry_after, last_err) = match failures.fallos.get(&id) {
            Some(f) => (f.reintentar_tras, f.ultimo_error.clone()),
            None => (0, String::new()),
        };
        return Err(format!(
            "el proveedor '{}' está en cuarentena hasta {} (último error: {})",
            id, retry_after, last_err
        ));
    }

    let cursors = leer_cursores(state_dir);
    let prev_cursor = cursors.cursores.get(&id).cloned();

    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(c) = &prev_cursor {
        if let Some(e) = &c.etag {
            headers.push(("If-None-Match", e.as_str()));
        }
        if let Some(lm) = &c.last_modified {
            headers.push(("If-Modified-Since", lm.as_str()));
        }
    }

    let fallback_cursor = || CursorProveedor {
        id: id.clone(),
        etag: None,
        last_modified: None,
        sha256_manifiesto: String::new(),
        assets: 0,
        actualizado_en: now,
        fuente: source.descripcion(),
    };

    match source.listar_con_meta(t, &headers) {
        Ok(listing) => {
            // 304 Not Modified: serve cached manifests without re-parsing.
            if listing.not_modified {
                let cached = leer_manifiesto_cache(state_dir, &id).unwrap_or_default();
                return Ok(ManifiestoCacheado {
                    cursor: prev_cursor.unwrap_or_else(fallback_cursor),
                    manifiestos: cached,
                    sin_cambios: true,
                    error: None,
                });
            }
            let manifests = listing.manifiestos;
            failures.limpiar(&id);
            let _ = guardar_fallos(state_dir, &failures);
            let cursor = CursorProveedor {
                id: id.clone(),
                etag: listing.etag,
                last_modified: listing.last_modified,
                sha256_manifiesto: hash_manifests(&manifests),
                assets: manifests.iter().map(|m| m.assets.len()).sum(),
                actualizado_en: now,
                fuente: source.descripcion(),
            };
            // Save local cache for offline and 304 reuse.
            let _ = guardar_manifiesto_cache(state_dir, &id, &manifests);
            let mut reg = cursors;
            reg.cursores.insert(id, cursor.clone());
            let _ = guardar_cursores(state_dir, &reg);
            Ok(ManifiestoCacheado {
                manifiestos: manifests,
                cursor,
                sin_cambios: false,
                error: None,
            })
        }
        Err(e) => {
            // Transient failure: serve cached copy if available and attach error note.
            if let Some(cached) = leer_manifiesto_cache(state_dir, &id) {
                if !cached.is_empty() {
                    return Ok(ManifiestoCacheado {
                        cursor: prev_cursor.unwrap_or_else(fallback_cursor),
                        manifiestos: cached,
                        sin_cambios: true,
                        error: Some(e),
                    });
                }
            }
            failures.registrar(&id, &source.descripcion(), &e, now);
            let _ = guardar_fallos(state_dir, &failures);
            Err(e)
        }
    }
}

/// Computes a combined SHA-256 digest over a slice of manifests for cursor tracking.
fn hash_manifests(manifests: &[Manifest]) -> String {
    let mut hasher = Sha256::new();
    for m in manifests {
        hasher.update(m.a_json_texto().as_bytes());
    }
    hex(&hasher.finalize())
}

// ========================================================================= //
// Installed Artifact Discovery
// ========================================================================= //

/// Lists installed Android APKs via `apk_inventory`.
///
/// On non-Android hosts, returns an empty list rather than fabricating entries.
pub fn instalados_desde_inventario(limit: usize) -> Vec<Instalado> {
    let inv = crate::apk_inventory::inventory(limit);
    let Some(list) = inv.get("packages").and_then(|p| p.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for pkg in list {
        let Some(name) = pkg.get("package").and_then(|v| v.as_str()) else {
            continue;
        };
        let mut inst = Instalado::nuevo(
            TipoAsset::Apk,
            name,
            pkg.get("apk_path").and_then(|v| v.as_str()).unwrap_or(""),
        );
        inst.version = pkg
            .get("version_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        inst.sha256 = pkg
            .get("sha256")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        inst.size = pkg.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        inst.source = "inventario".to_string();
        out.push(inst);
    }
    out
}

/// Lists non-hidden binary files installed in `dir` with computed SHA-256 digests.
pub fn instalados_desde_directorio(dir: &Path) -> Vec<Instalado> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = filename_of(&path);
        if name.starts_with('.') {
            continue;
        }
        let (size, sha) = sha256_de_fichero(&path).unwrap_or((0, String::new()));
        let mut inst = Instalado::nuevo(TipoAsset::Binary, &name, &path.to_string_lossy());
        inst.sha256 = sha;
        inst.size = size;
        inst.source = format!("directorio:{}", dir.display());
        out.push(inst);
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Lists installed git repositories discovered via `git_ops`.
///
/// Returns an empty list if no repository is present or `git` is unavailable.
pub fn instalados_desde_git() -> Vec<Instalado> {
    let st = crate::git_ops::status();
    let ok = st.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let path = st.get("repo").and_then(|v| v.as_str()).unwrap_or("");
    if !ok || path.is_empty() || !Path::new(path).exists() {
        return Vec::new();
    }
    let mut inst = Instalado::nuevo(TipoAsset::Repo, "megadaemon", path);
    inst.version = st
        .get("branch")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let head = st
        .get("recent_commits")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
        .and_then(|s| s.split_whitespace().next())
        .unwrap_or("")
        .to_string();
    inst.signature = if head.is_empty() { None } else { Some(head) };
    inst.source = "git".to_string();
    vec![inst]
}

/// Aggregates all installed artifacts from APKs, local binaries, and git repos.
pub fn instalados_completos(state_dir: &str, inventory_limit: usize) -> Vec<Instalado> {
    let mut out = instalados_desde_inventario(inventory_limit);
    out.extend(instalados_desde_directorio(
        &dir_estado(state_dir).join("bin"),
    ));
    out.extend(instalados_desde_git());
    out
}

// ========================================================================= //
// Sources: Default Catalog and User Configuration
// ========================================================================= //

/// User-configured package sources stored in `fuentes.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConfigFuentes {
    /// Configured package sources.
    pub fuentes: Vec<Fuente>,
}

/// Reads user source configuration from `<state_dir>/pkgmgr/fuentes.json`.
pub fn leer_fuentes(state_dir: &str) -> ConfigFuentes {
    read_json(&dir_estado(state_dir).join(FUENTES_FILE)).unwrap_or_default()
}

/// Writes user source configuration to `<state_dir>/pkgmgr/fuentes.json`.
pub fn guardar_fuentes(state_dir: &str, cfg: &ConfigFuentes) -> Result<(), String> {
    write_json(&dir_estado(state_dir).join(FUENTES_FILE), cfg)
}

/// Reads an environment variable, returning `None` if unset or blank.
fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Builds the default package source catalog from environment variables and
/// `<state_dir>/pkgmgr/fuentes.json`.
///
/// * CI GitHub release (`boolforge/megadaemon` unless overridden via
///   `MEGADAEMON_PKG_REPO` / `MEGADAEMON_PKG_TAG`).
/// * Optional channel URL (`MEGADAEMON_PKG_CHANNEL_URL`).
/// * Optional direct manifest URL (`MEGADAEMON_PKG_MANIFEST_URL`).
/// * Optional git manifest repository (`MEGADAEMON_PKG_GIT_URL` /
///   `MEGADAEMON_PKG_GIT_BRANCH`).
/// * User sources in `fuentes.json` override defaults with the same ID.
pub fn fuentes_por_defecto(state_dir: &str) -> Vec<Fuente> {
    let mut out = Vec::new();

    let owner_repo = env_non_empty("MEGADAEMON_PKG_REPO")
        .unwrap_or_else(|| "boolforge/megadaemon".to_string());
    if let Some((owner, repo)) = owner_repo.split_once('/') {
        let tag = env_non_empty("MEGADAEMON_PKG_TAG").unwrap_or_else(|| "latest".to_string());
        out.push(Fuente::Release(GitHubRelease {
            owner: owner.to_string(),
            repo: repo.to_string(),
            tag,
        }));
    }

    if let Some(url) = env_non_empty("MEGADAEMON_PKG_CHANNEL_URL") {
        out.push(Fuente::Canal(ChannelJson { url }));
    }

    if let Some(url) = env_non_empty("MEGADAEMON_PKG_MANIFEST_URL") {
        out.push(Fuente::Directo { url });
    }

    if let Some(url) = env_non_empty("MEGADAEMON_PKG_GIT_URL") {
        let branch = env_non_empty("MEGADAEMON_PKG_GIT_BRANCH")
            .unwrap_or_else(|| "main".to_string());
        out.push(Fuente::RepoGit { url, rama: branch });
    }

    // Note: local `<state_dir>/channel.json` is read from disk by callers, not fetched.
    // User-configured sources take priority over default sources with the same ID.
    let cfg = leer_fuentes(state_dir);
    for source in cfg.fuentes {
        if let Some(slot) = out.iter_mut().find(|existing| existing.id() == source.id()) {
            *slot = source;
        } else {
            out.push(source);
        }
    }
    out
}

/// Returns the default installation path for an artifact of `kind` and `name`.
pub fn destino_por_defecto(state_dir: &str, kind: TipoAsset, name: &str) -> PathBuf {
    let base = dir_estado(state_dir);
    match kind {
        TipoAsset::Apk => base.join("apks").join(format!("{name}.apk")),
        TipoAsset::Binary => base.join("bin").join(name),
        TipoAsset::Repo => base.join("repos").join(name),
        TipoAsset::Font => base.join("fonts").join(name),
        TipoAsset::Dict => base.join("dicts").join(name),
    }
}

// ========================================================================= //
// Utilities
// ========================================================================= //

/// Returns the current Unix epoch timestamp in seconds.
pub fn ahora_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Returns the current UTC timestamp formatted as ISO-8601 (`YYYY-MM-DDThh:mm:ssZ`).
pub fn ahora_iso() -> String {
    let secs = ahora_epoch();
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let (y, mo, d) = civil_from_days(days as i64);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

/// Converts days since Unix epoch to civil `(year, month, day)` (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Encodes `bytes` as lowercase hexadecimal.
fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

// ========================================================================= //
// Tests
// ========================================================================= //

#[cfg(test)]
mod tests {
    use super::*;

    // ── Test helpers ──────────────────────────────────────────────────────

    /// Computes SHA-256 hex digest of a test string.
    fn sha_of(s: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(s.as_bytes());
        hex(&hasher.finalize())
    }

    /// Builds a valid sample asset.
    fn sample_asset(name: &str) -> Asset {
        Asset::nuevo(
            name,
            TipoAsset::Binary,
            "any",
            "any",
            "https://example.org/download",
            &sha_of(name),
            1024,
        )
    }

    /// Builds a valid sample manifest.
    fn sample_manifest() -> Manifest {
        Manifest {
            schema_version: SCHEMA_VERSION,
            version: "1.2.3".to_string(),
            released_at: "2026-11-21T10:00:00Z".to_string(),
            assets: vec![sample_asset("megadaemon-core")],
        }
    }

    /// Creates a clean temporary directory unique to a test case.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("md_pkgmgr_{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("failed to create temp dir");
        dir
    }

    // ── (a) Manifest validation ───────────────────────────────────────────

    #[test]
    fn valid_manifest_passes_validation() {
        let m = sample_manifest();
        assert!(m.validar().is_ok(), "{:?}", m.validar());
    }

    #[test]
    fn invalid_sha256_length_fails_validation() {
        let mut m = sample_manifest();
        m.assets[0].sha256 = "abc123".to_string();
        let e = m.validar().unwrap_err();
        assert!(e.contains("sha256"), "{e}");
    }

    #[test]
    fn non_hex_sha256_fails_validation() {
        let mut m = sample_manifest();
        m.assets[0].sha256 = "z".repeat(64);
        assert!(m.validar().is_err());
    }

    #[test]
    fn non_https_url_fails_validation() {
        let mut m = sample_manifest();
        m.assets[0].url = "http://example.org/download".to_string();
        let e = m.validar().unwrap_err();
        assert!(e.contains("https"), "{e}");
    }

    #[test]
    fn zero_size_fails_validation() {
        let mut m = sample_manifest();
        m.assets[0].size = 0;
        let e = m.validar().unwrap_err();
        assert!(e.contains("tamaño 0"), "{e}");
    }

    #[test]
    fn asset_name_with_path_traversal_fails_validation() {
        let mut m = sample_manifest();
        m.assets[0].name = "../etc/passwd".to_string();
        let e = m.validar().unwrap_err();
        assert!(e.contains(".."), "{e}");

        let mut m2 = sample_manifest();
        m2.assets[0].name = "folder/file".to_string();
        assert!(m2.validar().is_err());
    }

    #[test]
    fn non_semver_version_fails_validation() {
        let mut m = sample_manifest();
        m.version = "not-a-version".to_string();
        assert!(m.validar().is_err());
        m.version = "1.2".to_string();
        assert!(m.validar().is_ok());
        m.version = "v13.4.0-rc1".to_string();
        assert!(m.validar().is_ok());
        m.version = "13.4.0+build.7".to_string();
        assert!(m.validar().is_ok());
    }

    #[test]
    fn non_iso_date_fails_validation() {
        let mut m = sample_manifest();
        m.released_at = "yesterday".to_string();
        assert!(m.validar().is_err());
    }

    #[test]
    fn unsupported_schema_version_fails_validation() {
        let mut m = sample_manifest();
        m.schema_version = 99;
        assert!(m.validar().is_err());
    }

    // ── (b) `comprobar_actualizacion` with matching SHA ⇒ None ────────────

    #[test]
    fn matching_sha256_skips_update_even_with_different_version() {
        let m = sample_manifest();
        let mut inst = Instalado::nuevo(TipoAsset::Binary, "megadaemon-core", "/tmp/x");
        inst.sha256 = m.assets[0].sha256.clone();
        inst.version = "0.0.1".to_string(); // intentionally different version
        let r = comprobar_actualizacion(&inst, &m);
        assert!(
            r.is_none(),
            "identical content must not trigger a download: {r:?}"
        );
    }

    #[test]
    fn different_sha256_requests_update() {
        let m = sample_manifest();
        let mut inst = Instalado::nuevo(TipoAsset::Binary, "megadaemon-core", "/tmp/x");
        inst.sha256 = sha_of("different content");
        let r = comprobar_actualizacion(&inst, &m).expect("expected an update");
        assert_eq!(r.accion, Accion::Actualizar);
        assert_eq!(r.motivo, Motivo::ShaDistinto);
        assert_eq!(r.bytes_a_descargar, m.assets[0].size);
    }

    #[test]
    fn missing_asset_returns_no_update() {
        let m = sample_manifest();
        let inst = Instalado::nuevo(TipoAsset::Binary, "other-binary", "/tmp/x");
        assert!(comprobar_actualizacion(&inst, &m).is_none());
    }

    #[test]
    fn missing_local_hash_falls_back_to_version_comparison() {
        let mut m = sample_manifest();
        m.version = "2.0.0".to_string();
        let mut inst = Instalado::nuevo(TipoAsset::Binary, "megadaemon-core", "/tmp/x");
        inst.version = "1.0.0".to_string();
        let r = comprobar_actualizacion(&inst, &m).expect("different version must trigger update");
        assert_eq!(r.motivo, Motivo::VersionDistinta);
    }

    // ── (c) Manifest JSON round-trip and legacy adapter ───────────────────

    #[test]
    fn manifest_survives_json_round_trip() {
        let m = sample_manifest();
        let text = m.a_json_texto();
        let parsed = Manifest::de_json(&text).expect("failed to re-parse manifest");
        assert_eq!(m, parsed);
        assert!(parsed.validar().is_ok());
    }

    #[test]
    fn legacy_latest_json_adapts_to_unified_manifest() {
        let doc = json!({
            "version": "c7575420000000000000000000000000000000",
            "short": "c757542",
            "released_at": "2026-11-21T00:00:00Z",
            "assets": { "android-arm64": "megadaemon-core-android-arm64" },
            "assets_versioned": {
                "android-arm64": "megadaemon-core-android-arm64-c757542"
            },
        });
        let mut digests = BTreeMap::new();
        digests.insert(
            "megadaemon-core-android-arm64-c757542".to_string(),
            sha_of("binary"),
        );
        let mut sizes = BTreeMap::new();
        sizes.insert("megadaemon-core-android-arm64-c757542".to_string(), 4242u64);
        let m = adaptar_latest_json(&doc, "https://example.org/releases/v1", &digests, &sizes)
            .expect("failed to adapt legacy manifest");
        assert!(m.validar().is_ok());
        assert_eq!(m.assets.len(), 1);
        assert_eq!(m.assets[0].os, "android");
        assert_eq!(m.assets[0].arch, "arm64");
        assert_eq!(m.assets[0].kind, TipoAsset::Binary);
        assert!(m.version.starts_with("0.0.0+"), "{}", m.version);
    }

    // ── (d) Resumable download, atomic install, and `.prev` backup ────────

    /// Mock transport serving a fixed byte slice with HTTP range support.
    struct MockTransport {
        body: Vec<u8>,
    }

    impl MockTransport {
        fn new(body: &[u8]) -> MockTransport {
            MockTransport {
                body: body.to_vec(),
            }
        }
    }

    impl Transportador for MockTransport {
        fn get_texto(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<RespuestaHttp, String> {
            Ok(RespuestaHttp {
                status: 200,
                cuerpo: self.body.clone(),
                ..Default::default()
            })
        }

        fn get_binario(
            &self,
            _url: &str,
            offset: u64,
            _headers: &[(&str, &str)],
        ) -> Result<DescargaBinaria, String> {
            let chunk = if offset > 0 {
                let start = (offset as usize).min(self.body.len());
                self.body[start..].to_vec()
            } else {
                self.body.clone()
            };
            Ok(DescargaBinaria {
                status: if offset > 0 { 206 } else { 200 },
                etag: None,
                last_modified: None,
                content_length: Some(self.body.len() as u64),
                reader: Box::new(std::io::Cursor::new(chunk)),
            })
        }
    }

    #[test]
    fn download_verifies_sha256_before_installing() {
        let dir = temp_dir("bad_sha");
        let dest = dir.join("binary");
        let body = b"new content".to_vec();
        let transport = MockTransport::new(&body);
        let result =
            descargar_resumible_con("https://example.org/x", &sha_of("other"), &dest, &transport);
        assert!(result.is_err(), "mismatched SHA-256 must abort install");
        assert!(!dest.exists(), "destination must not be created on mismatch");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resumable_download_continues_from_partial_file() {
        let dir = temp_dir("resume");
        let dest = dir.join("binary");
        let body = b"0123456789abcdef".to_vec();
        // Seed half of the file as an existing partial download.
        let partial = ruta_parcial(&dest);
        fs::write(&partial, &body[..8]).unwrap();
        let transport = MockTransport::new(&body);
        let inst = descargar_resumible_con(
            "https://example.org/x",
            &sha_of("0123456789abcdef"),
            &dest,
            &transport,
        )
        .expect("resumed download should succeed");
        assert_eq!(inst.size, 16);
        let contents = fs::read(&dest).unwrap();
        assert_eq!(contents, body, "resumed bytes must match original order");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_install_preserves_prev_backup() {
        let dir = temp_dir("prev");
        let dest = dir.join("megadaemon-core");
        fs::write(&dest, b"old version").unwrap();
        let body = b"new version".to_vec();
        let m = Manifest {
            schema_version: SCHEMA_VERSION,
            version: "2.0.0".to_string(),
            released_at: "2026-11-21T10:00:00Z".to_string(),
            assets: vec![Asset::nuevo(
                "megadaemon-core",
                TipoAsset::Binary,
                "any",
                "any",
                "https://example.org/megadaemon-core",
                &sha_of("new version"),
                11,
            )],
        };
        let inst = Instalado::nuevo(
            TipoAsset::Binary,
            "megadaemon-core",
            &dest.to_string_lossy(),
        );
        let transport = MockTransport::new(&body);
        instalar_con_rollback_con(&inst, &m, &dest, &transport).expect("install should succeed");

        assert_eq!(fs::read(&dest).unwrap(), body, "new binary must be in place");
        let prev = ruta_previa(&dest);
        assert!(prev.exists(), ".prev backup must exist");
        assert_eq!(fs::read(&prev).unwrap(), b"old version");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn matching_destination_sha_performs_zero_downloads() {
        let dir = temp_dir("up_to_date");
        let dest = dir.join("megadaemon-core");
        let body = b"content".to_vec();
        fs::write(&dest, &body).unwrap();
        let m = Manifest {
            schema_version: SCHEMA_VERSION,
            version: "2.0.0".to_string(),
            released_at: "2026-11-21T10:00:00Z".to_string(),
            assets: vec![Asset::nuevo(
                "megadaemon-core",
                TipoAsset::Binary,
                "any",
                "any",
                "https://example.org/megadaemon-core",
                &sha_of("content"),
                7,
            )],
        };
        let inst = Instalado::nuevo(
            TipoAsset::Binary,
            "megadaemon-core",
            &dest.to_string_lossy(),
        );
        // Failing transport guarantees zero HTTP requests are made.
        struct FailingTransport;
        impl Transportador for FailingTransport {
            fn get_texto(&self, _u: &str, _c: &[(&str, &str)]) -> Result<RespuestaHttp, String> {
                Err("must not be called".to_string())
            }
            fn get_binario(
                &self,
                _u: &str,
                _o: u64,
                _c: &[(&str, &str)],
            ) -> Result<DescargaBinaria, String> {
                Err("must not be called".to_string())
            }
        }
        instalar_con_rollback_con(&inst, &m, &dest, &FailingTransport)
            .expect("matching SHA must skip download");
        assert_eq!(fs::read(&dest).unwrap(), body);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_restores_prev_file() {
        let dir = temp_dir("rollback");
        let dest = dir.join("binary");
        fs::write(&dest, b"new").unwrap();
        let prev = ruta_previa(&dest);
        fs::write(&prev, b"old").unwrap();
        assert!(restaurar_previo(&dest));
        assert_eq!(fs::read(&dest).unwrap(), b"old");
        let _ = fs::remove_dir_all(&dir);
    }

    // ── (e) Unified table: APK + binary + repo ────────────────────────────

    #[test]
    fn unified_index_combines_apk_binary_and_repo() {
        // Installed APK with a newer version available.
        let mut apk = Instalado::nuevo(
            TipoAsset::Apk,
            "org.example.app",
            "/data/app/org.example.app/base.apk",
        );
        apk.version = "1.0.0".to_string();
        apk.sha256 = sha_of("old apk");
        apk.size = 100;

        // Binary already up to date (matching SHA).
        let mut bin = Instalado::nuevo(
            TipoAsset::Binary,
            "megadaemon-core",
            "/data/local/tmp/megadaemon/megadaemon-core",
        );
        bin.version = "13.4.0".to_string();
        bin.sha256 = sha_of("binary");
        bin.size = 200;

        // Git repo on a different commit.
        let mut repo = Instalado::nuevo(TipoAsset::Repo, "megadaemon", "/data/repos/megadaemon");
        repo.version = "main".to_string();
        repo.signature = Some("1111111".to_string());

        let m = Manifest {
            schema_version: SCHEMA_VERSION,
            version: "13.4.0".to_string(),
            released_at: "2026-11-21T10:00:00Z".to_string(),
            assets: vec![
                Asset::nuevo(
                    "org.example.app",
                    TipoAsset::Apk,
                    "android",
                    "arm64",
                    "https://example.org/app.apk",
                    &sha_of("new apk"),
                    150,
                ),
                Asset::nuevo(
                    "megadaemon-core",
                    TipoAsset::Binary,
                    "any",
                    "any",
                    "https://example.org/core",
                    &sha_of("binary"),
                    200,
                ),
                {
                    let mut a = Asset::nuevo(
                        "megadaemon",
                        TipoAsset::Repo,
                        "any",
                        "any",
                        "https://example.org/repo.tar.gz",
                        &sha_of("repo"),
                        300,
                    );
                    a.signature = Some("2222222".to_string());
                    a
                },
            ],
        };

        let idx = IndicePaquetes::construir(&[apk, bin, repo], &[m]);
        assert_eq!(idx.filas.len(), 3);

        let apk_row = idx
            .filas
            .iter()
            .find(|f| f.nombre == "org.example.app")
            .unwrap();
        assert_eq!(apk_row.accion, Accion::Actualizar);
        assert_eq!(apk_row.motivo, Motivo::ShaDistinto);
        assert_eq!(apk_row.instalado_version, "1.0.0");
        assert_eq!(apk_row.disponible_size, 150);
        assert_eq!(apk_row.instalado_size, 100);

        let bin_row = idx
            .filas
            .iter()
            .find(|f| f.nombre == "megadaemon-core")
            .unwrap();
        assert_eq!(bin_row.accion, Accion::YaAlDia);
        assert_eq!(bin_row.motivo, Motivo::MismoSha);

        let repo_row = idx.filas.iter().find(|f| f.nombre == "megadaemon").unwrap();
        assert_eq!(repo_row.accion, Accion::Actualizar);

        // Table renders expected columns and row states.
        let table = idx.tabla();
        assert!(table.contains("KIND"));
        assert!(table.contains("org.example.app"));
        assert!(table.contains("Actualizar"));
        assert!(table.contains("YaAlDia"));
    }

    #[test]
    fn available_uninstalled_asset_is_marked_not_installed() {
        let m = sample_manifest();
        let idx = IndicePaquetes::construir(&[], &[m]);
        assert_eq!(idx.filas.len(), 1);
        assert_eq!(idx.filas[0].accion, Accion::NoInstalado);
    }

    #[test]
    fn index_serializes_to_json_with_summary() {
        let idx = IndicePaquetes::construir(&[], &[sample_manifest()]);
        let v = idx.to_json();
        assert_eq!(v["count"], json!(1));
        assert_eq!(v["resumen"]["no_instalado"], json!(1));
        assert_eq!(v["filas"][0]["accion"], json!("NoInstalado"));
    }

    // ── Sources ───────────────────────────────────────────────────────────

    #[test]
    fn all_four_sources_produce_uniform_manifests() {
        let doc = serde_json::to_value(sample_manifest()).unwrap();
        let text = serde_json::to_string(&doc).unwrap();

        struct StaticTextTransport(String);
        impl Transportador for StaticTextTransport {
            fn get_texto(&self, _u: &str, _c: &[(&str, &str)]) -> Result<RespuestaHttp, String> {
                Ok(RespuestaHttp {
                    status: 200,
                    cuerpo: self.0.as_bytes().to_vec(),
                    ..Default::default()
                })
            }
            fn get_binario(
                &self,
                _u: &str,
                _o: u64,
                _c: &[(&str, &str)],
            ) -> Result<DescargaBinaria, String> {
                Err("no".to_string())
            }
        }

        let m1 = Fuente::Directo {
            url: "https://example.org/m.json".to_string(),
        }
        .listar_disponibles_con(&StaticTextTransport(text.clone()))
        .expect("direct source");
        assert_eq!(m1.len(), 1);
        assert!(m1[0].validar().is_ok());

        let m2 = Fuente::Canal(ChannelJson {
            url: "https://example.org/channel.json".to_string(),
        })
        .listar_disponibles_con(&StaticTextTransport(text))
        .expect("channel source");
        assert_eq!(m2.len(), 1);

        let repo_doc = json!({ "manifests": [sample_manifest()] }).to_string();
        let m3 = Fuente::RepoGit {
            url: "https://github.com/owner/repo".to_string(),
            rama: "main".to_string(),
        }
        .listar_disponibles_con(&StaticTextTransport(repo_doc))
        .expect("git repo source");
        assert_eq!(m3.len(), 1);

        let release_doc = json!({
            "tag_name": "v1.2.3",
            "published_at": "2026-11-21T10:00:00Z",
            "assets": [{
                "name": "megadaemon-core-linux-x86_64",
                "browser_download_url": "https://example.org/core",
                "size": 1234,
                "digest": format!("sha256:{}", sha_of("core")),
            }],
        })
        .to_string();
        let m4 = Fuente::Release(GitHubRelease {
            owner: "owner".to_string(),
            repo: "repo".to_string(),
            tag: "latest".to_string(),
        })
        .listar_disponibles_con(&StaticTextTransport(release_doc))
        .expect("github release source");
        assert_eq!(m4.len(), 1);
        assert_eq!(m4[0].version, "1.2.3");
        assert_eq!(m4[0].assets[0].os, "linux");
        assert_eq!(m4[0].assets[0].arch, "x86_64");
        assert_eq!(m4[0].assets[0].name, "megadaemon-core");
    }

    #[test]
    fn repo_raw_url_derivation_handles_github_urls() {
        assert_eq!(
            url_raw_de_repo("https://github.com/owner/repo", "main").unwrap(),
            "https://raw.githubusercontent.com/owner/repo/main/"
        );
        assert_eq!(
            url_raw_de_repo("https://github.com/owner/repo.git", "v2").unwrap(),
            "https://raw.githubusercontent.com/owner/repo/v2/"
        );
        assert!(url_raw_de_repo("https://example.local/repo", "main").is_err());
    }

    // ── Cursors and failure quarantine ────────────────────────────────────

    #[test]
    fn cursor_avoids_rereading_unchanged_manifest() {
        let dir = temp_dir("cursor");
        let state = dir.to_string_lossy().to_string();
        let source = Fuente::Directo {
            url: "https://example.org/m.json".to_string(),
        };
        let text = serde_json::to_string(&sample_manifest()).unwrap();

        /// Transport returning 200 on the first call and 304 afterward while
        /// recording received request headers.
        struct RecordingTransport {
            body: String,
            calls: std::cell::RefCell<Vec<Vec<(String, String)>>>,
        }
        impl Transportador for RecordingTransport {
            fn get_texto(
                &self,
                _u: &str,
                headers: &[(&str, &str)],
            ) -> Result<RespuestaHttp, String> {
                self.calls.borrow_mut().push(
                    headers
                        .iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                );
                let n = self.calls.borrow().len();
                if n == 1 {
                    Ok(RespuestaHttp {
                        status: 200,
                        cuerpo: self.body.as_bytes().to_vec(),
                        etag: Some("\"v1\"".to_string()),
                        last_modified: Some("Fri, 21 Nov 2026 10:00:00 GMT".to_string()),
                        ..Default::default()
                    })
                } else {
                    Ok(RespuestaHttp {
                        status: 304,
                        ..Default::default()
                    })
                }
            }
            fn get_binario(
                &self,
                _u: &str,
                _o: u64,
                _c: &[(&str, &str)],
            ) -> Result<DescargaBinaria, String> {
                Err("no".to_string())
            }
        }

        let transport = RecordingTransport {
            body: text,
            calls: std::cell::RefCell::new(Vec::new()),
        };

        let r1 = refrescar_proveedor(&source, &state, &transport).expect("first refresh");
        assert!(!r1.sin_cambios);
        assert_eq!(r1.cursor.etag.as_deref(), Some("\"v1\""));
        assert!(leer_cursores(&state).cursores.contains_key(&source.id()));
        assert!(leer_manifiesto_cache(&state, &source.id()).is_some());

        // Second refresh: 304 Not Modified serves directly from cache.
        let r2 = refrescar_proveedor(&source, &state, &transport).expect("second refresh");
        assert!(r2.sin_cambios, "cursor hit must skip manifest re-parsing");
        assert_eq!(r2.manifiestos.len(), 1);

        // Second request must carry the cached ETag via If-None-Match.
        let calls = transport.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert!(
            calls[1]
                .iter()
                .any(|(k, v)| k == "If-None-Match" && v == "\"v1\""),
            "second request must include ETag header: {:?}",
            calls[1]
        );
        drop(calls);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failing_provider_enters_quarantine_immediately() {
        let dir = temp_dir("quarantine");
        let state = dir.to_string_lossy().to_string();
        let source = Fuente::Directo {
            url: "https://example.org/m.json".to_string(),
        };
        struct ErrorTransport;
        impl Transportador for ErrorTransport {
            fn get_texto(&self, _u: &str, _c: &[(&str, &str)]) -> Result<RespuestaHttp, String> {
                Err("network down".to_string())
            }
            fn get_binario(
                &self,
                _u: &str,
                _o: u64,
                _c: &[(&str, &str)],
            ) -> Result<DescargaBinaria, String> {
                Err("no".to_string())
            }
        }
        let e1 = refrescar_proveedor(&source, &state, &ErrorTransport).unwrap_err();
        assert!(e1.contains("network down"), "{e1}");
        let failures = leer_fallos(&state);
        assert_eq!(
            failures.fallos.get(&source.id()).map(|f| f.intentos),
            Some(1)
        );
        // Second attempt is blocked by quarantine without touching the network.
        let e2 = refrescar_proveedor(&source, &state, &ErrorTransport).unwrap_err();
        assert!(e2.contains("cuarentena"), "{e2}");
        let _ = fs::remove_dir_all(&dir);
    }

    // ── Utilities ─────────────────────────────────────────────────────────

    #[test]
    fn file_sha256_matches_direct_sha256() {
        let dir = temp_dir("sha_file");
        let file = dir.join("data");
        fs::write(&file, b"hello world").unwrap();
        let (_, actual) = sha256_de_fichero(&file).unwrap();
        let mut hasher = Sha256::new();
        hasher.update(b"hello world");
        assert_eq!(actual, hex(&hasher.finalize()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn versions_compare_numerically() {
        use std::cmp::Ordering;
        assert_eq!(comparar_version("1.2.0", "1.10.0"), Ordering::Less);
        assert_eq!(comparar_version("2.0.0", "1.99.99"), Ordering::Greater);
        assert_eq!(comparar_version("1.2.3", "1.2.3"), Ordering::Equal);
    }

    #[test]
    fn asset_kind_parses_from_text() {
        assert_eq!(TipoAsset::from_str("apk"), Some(TipoAsset::Apk));
        assert_eq!(TipoAsset::from_str("BINARY"), Some(TipoAsset::Binary));
        assert_eq!(TipoAsset::from_str("repo"), Some(TipoAsset::Repo));
        assert_eq!(TipoAsset::from_str("font"), Some(TipoAsset::Font));
        assert_eq!(TipoAsset::from_str("dict"), Some(TipoAsset::Dict));
        assert_eq!(TipoAsset::from_str("unknown"), None);
    }
}
