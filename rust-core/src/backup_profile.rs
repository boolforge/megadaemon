// ! **PROFILE Backrest** (second piece of the massive backrest).
//!
// ! The first piece (the APKs) is made by another module; This one takes care of **everything
// ! what is not an APK** and which, however, is what makes a mobile
// ! "be the same mobile again":
//!
// ! | Cube | What's in | Where you live (measured on the S21 Ultra) |
//! |---|---|---|
//! | `AppSharedPrefs` | preferencias de cada app | `/data/user/0/<pkg>/shared_prefs` (**928** apps) |
//! | `AppFiles` | ficheros de datos de cada app | `/data/user/0/<pkg>/files` |
//! | `SystemConfig` | configuración del sistema | `/data/system` (**583 MiB** medidos: `blobstore` 400 MiB + `package_cache` 81 MiB + …) |
//! | `Certificates` | keychain, keystore y los `.p12`/`.cer` del usuario | `/data/misc/keychain`, `/data/misc/keystore`, `*.p12` bajo `/data/user/0` |
//! | `Browser` | marcadores, contraseñas, cookies, historial, preferencias, extensiones | `/data/user/0/<pkg>/app_chrome/…`, `files/mozilla/…` |
//! | `Misc` | KDE Connect, notificaciones, ajustes del sistema | `/data/user/0/org.kde.kdeconnect_tp`, `/data/system/users/0/settings_*` |
//! | `Sdcard` | lo que hay en `/sdcard` | `/data/media/0` (225 GB: **P2**, aparte) |
//!
// ! ## Prerequisite: root
//!
//! Sin root, `/data/user/0` es inaccesible (el sandbox de cada app). Con
//! root (Magisk) el daemon lee `/data/user/0` directamente: es la **premisa**
// ! of this entire module, and the plan says so if it cannot be read.
//!
// ! ## Two exit paths, one engine
//!
//! * **Contenedor local** ([`capture_to_container`]): reutiliza
//!   [`crate::backup_engine::capture`] (MDBK1: TAR + zstd + manifiesto +
// !   optional encryption). It is the "nice" and verified way.
//! * **Subida en streaming** ([`stream_to_drive`]): el mismo plan se
// !   becomes a TAR that is **pushed to Drive while writing**, without
// !   touch the mobile disk (which only has 10 GB free). In the end it
// !   Upload the manifest with the SHA-256 of each file and each chunk.
//!
// ! There are not two drivers: the **plan** (what comes in and why) is the same, and the
//! motor de subida es [`crate::backup_stream`].

use crate::backup_engine::{BackupPlan, BackupPolicy, BackupSource, CaptureOptions, EntryKind};
use crate::backup_stream::{ChunkRecord, Pipeline};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Profiles and cubes
// ---------------------------------------------------------------------------

// / A profile data cube.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Bucket {
    /// Preferencias de las apps (`shared_prefs`).
    AppSharedPrefs,
    /// Ficheros de datos de las apps (`files`).
    AppFiles,
    /// Configuración del sistema (`/data/system`).
    SystemConfig,
    // / User certificates and cryptographic material.
    Certificates,
    // / Browser profiles.
    Browser,
    // / Miscellaneous (KDE Connect, notifications, settings).
    Misc,
    /// `/sdcard` (multimedia del usuario).
    Sdcard,
}

impl Bucket {
    // / Stable name (the one in the manifest).
    pub fn as_str(self) -> &'static str {
        match self {
            Bucket::AppSharedPrefs => "shared_prefs",
            Bucket::AppFiles => "app_files",
            Bucket::SystemConfig => "system",
            Bucket::Certificates => "certificates",
            Bucket::Browser => "browser",
            Bucket::Misc => "misc",
            Bucket::Sdcard => "sdcard",
        }
    }

    // / All cubes.
    pub fn all() -> [Bucket; 7] {
        [
            Bucket::AppSharedPrefs,
            Bucket::AppFiles,
            Bucket::SystemConfig,
            Bucket::Certificates,
            Bucket::Browser,
            Bucket::Misc,
            Bucket::Sdcard,
        ]
    }
}

// / The four priority profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackupProfile {
    // / **P0**: apps + data (which can no longer be reinstalled).
    P0AppsData,
    // / **P1**: profile (configuration, certificates, browsers, miscellaneous).
    P1Profile,
    /// **P2**: `/sdcard` (multimedia).
    P2Sdcard,
    /// **P3**: raw de particiones (forense). Lo hace [`crate::backup_raw`].
    P3Raw,
}

impl BackupProfile {
    // / Stable name.
    pub fn as_str(self) -> &'static str {
        match self {
            BackupProfile::P0AppsData => "P0",
            BackupProfile::P1Profile => "P1",
            BackupProfile::P2Sdcard => "P2",
            BackupProfile::P3Raw => "P3",
        }
    }

    // / Description for the user.
    pub fn title(self) -> &'static str {
        match self {
            BackupProfile::P0AppsData => "P0 · apps y datos",
            BackupProfile::P1Profile => "P1 · perfil (config, certificados, navegadores)",
            BackupProfile::P2Sdcard => "P2 · sdcard",
            BackupProfile::P3Raw => "P3 · raw de particiones (forense)",
        }
    }

    // / Cubes included in the profile.
    pub fn buckets(self) -> Vec<Bucket> {
        match self {
            BackupProfile::P0AppsData => vec![Bucket::AppSharedPrefs, Bucket::AppFiles],
            BackupProfile::P1Profile => vec![
                Bucket::AppSharedPrefs,
                Bucket::SystemConfig,
                Bucket::Certificates,
                Bucket::Browser,
                Bucket::Misc,
            ],
            BackupProfile::P2Sdcard => vec![Bucket::Sdcard],
            BackupProfile::P3Raw => Vec::new(),
        }
    }

    // / The four profiles.
    pub fn all() -> [BackupProfile; 4] {
        [
            BackupProfile::P0AppsData,
            BackupProfile::P1Profile,
            BackupProfile::P2Sdcard,
            BackupProfile::P3Raw,
        ]
    }
}

// / Reasons for exclusion (constant: the report says **why**).
pub mod reason {
    // /Out: regenerable cache.
    pub const CACHE: &str = "caché regenerable: excluida por política";
    // /Out: route pattern.
    pub const PATTERN: &str = "excluido por patrón de ruta";
    // / Outside: package excluded.
    pub const PACKAGE: &str = "paquete excluido por política";
    // / Out: not on the white list.
    pub const NOT_WHITELISTED: &str = "paquete no está en la lista blanca";
    // / Out: exceeds the limit per file.
    pub const TOO_BIG: &str = "supera el tope por fichero";
    // / Out: does not fit into the total limit.
    pub const NO_ROOM: &str = "no cabe en el tope total de bytes";
    // / Out: the file limit has been exhausted.
    pub const TOO_MANY: &str = "se agotó el tope de ficheros";
}

// / Default exclusion patterns (regenerable caches).
///
/// Son los que hacen que un backup de 583 MiB de `/data/system` no se
// / turn it into a backup of 583 MiB of *garbage*.
pub fn default_exclude_patterns() -> Vec<String> {
    vec![
        "/cache/".to_string(),
        "/caches/".to_string(),
        "/code_cache/".to_string(),
        "/no_backup/".to_string(),
        "/noBackup/".to_string(),
        "/nocache/".to_string(),
        "/GPUCache/".to_string(),
        "/DawnCache/".to_string(),
        "/DawnGraphiteCache/".to_string(),
        "/DawnWebGPUCache/".to_string(),
        "/ShaderCache/".to_string(),
        "/Service Worker/CacheStorage/".to_string(),
        "/Service Worker/ScriptCache/".to_string(),
        "/blob_storage/".to_string(),
        "/thumbs/".to_string(),
        "/thumbnails/".to_string(),
        "/.thumbnails/".to_string(),
        ".crdownload".to_string(),
        ".part".to_string(),
        ".tmp".to_string(),
    ]
}

/// Exclusiones propias de `/data/system` (regenerables o gigantes).
///
/// Medido en este móvil: `blobstore` 400 MiB (copia de los blobs de las apps
/// para la nube), `package_cache` 81 MiB (APKs ya instalados), `thanos_*`
/// 41 MiB, `procstats` 3 MiB. Todos se regeneran solos.
pub fn system_exclusions() -> Vec<(String, String)> {
    vec![
        ("blobstore".to_string(), "blobstore: copia de los blobs de las apps (400 MiB medidos); los datos vivos están en /data/user/0".to_string()),
        ("package_cache".to_string(), "package_cache: APK ya instalados (81 MiB medidos): se regeneran al reinstalar".to_string()),
        ("procstats".to_string(), "procstats: estadísticas de procesos: regenerables".to_string()),
        ("uiderrors.txt".to_string(), "uiderrors.txt: registro de errores de uid: regenerable".to_string()),
    ]
}

// / A well-known browser and its interesting files.
#[derive(Debug, Clone, PartialEq)]
pub struct BrowserSpec {
    // /Android package.
    pub package: String,
    // / Legible name.
    pub label: String,
    // / Browser engine.
    pub engine: &'static str,
    /// Rutas (relativas a `/data/user/0/<pkg>`) que se copian.
    /// Las que acaban en `/` se copian **entero** (directorios).
    pub paths: Vec<String>,
}

// / The browsers that are searched on the device.
///
// /Packages detect themselves (if the data directory exists); this
// /table just tells **what** to copy from each engine.
pub fn browser_specs() -> Vec<BrowserSpec> {
    let chromium = vec![
        "app_chrome/Default/Bookmarks".to_string(),
        "app_chrome/Default/Bookmarks.bak".to_string(),
        "app_chrome/Default/Login Data".to_string(),
        "app_chrome/Default/Cookies".to_string(),
        "app_chrome/Default/Network/Cookies".to_string(),
        "app_chrome/Default/History".to_string(),
        "app_chrome/Default/Preferences".to_string(),
        "app_chrome/Default/Web Data".to_string(),
        // MEASURED on this mobile (2026-11-22): Chrome **does not** have "Login Data"
        // (yes "Web Data" and "Account Web Data"): passwords go in another
        // site depending on the version, so both variants are copied.
        "app_chrome/Default/Account Web Data".to_string(),
        "app_chrome/Default/Local State".to_string(),
        "app_chrome/Default/Extensions".to_string(),
    ];
    let samsung = vec![
        "app_sbrowser/Default/Bookmarks".to_string(),
        "app_sbrowser/Default/Login Data".to_string(),
        "app_sbrowser/Default/Cookies".to_string(),
        "app_sbrowser/Default/History".to_string(),
        "app_sbrowser/Default/Preferences".to_string(),
        "app_sbrowser/Default/Web Data".to_string(),
        "app_sbrowser/Local State".to_string(),
        "app_sbrowser/Default/Extensions".to_string(),
    ];
    vec![
        BrowserSpec {
            package: "com.android.chrome".into(),
            label: "Chrome".into(),
            engine: "chromium",
            paths: chromium.clone(),
        },
        BrowserSpec {
            package: "com.chrome.dev".into(),
            label: "Chrome Dev".into(),
            engine: "chromium",
            paths: chromium.clone(),
        },
        BrowserSpec {
            package: "org.chromium.thorium".into(),
            label: "Thorium".into(),
            engine: "chromium",
            paths: chromium.clone(),
        },
        BrowserSpec {
            package: "com.microsoft.emmx".into(),
            label: "Edge".into(),
            engine: "chromium",
            paths: chromium.clone(),
        },
        BrowserSpec {
            package: "com.brave.browser".into(),
            label: "Brave".into(),
            engine: "chromium",
            paths: chromium.clone(),
        },
        BrowserSpec {
            package: "com.sec.android.app.sbrowser".into(),
            label: "Samsung Internet".into(),
            engine: "samsung",
            paths: samsung.clone(),
        },
        BrowserSpec {
            package: "com.sec.android.app.sbrowser.beta".into(),
            label: "Samsung Internet Beta".into(),
            engine: "samsung",
            paths: samsung,
        },
        BrowserSpec {
            package: "org.mozilla.fenix".into(),
            label: "Firefox".into(),
            engine: "gecko",
            paths: gecko_paths(),
        },
        BrowserSpec {
            package: "io.github.forkmaintainers.iceraven".into(),
            label: "Iceraven".into(),
            engine: "gecko",
            paths: gecko_paths(),
        },
        BrowserSpec {
            package: "us.spotco.fennec_dos".into(),
            label: "Fennec".into(),
            engine: "gecko",
            paths: gecko_paths(),
        },
        BrowserSpec {
            package: "org.torproject.torbrowser".into(),
            label: "Tor Browser".into(),
            engine: "gecko",
            paths: gecko_paths(),
        },
    ]
}

// / Routes from a Gecko browser (profiles have random name, so
// / are discovered in runtime).
fn gecko_paths() -> Vec<String> {
    vec![
        "files/mozilla/profiles.ini".to_string(),
        "files/mozilla/<perfil>/places.sqlite".to_string(),
        "files/mozilla/<perfil>/cookies.sqlite".to_string(),
        "files/mozilla/<perfil>/formhistory.sqlite".to_string(),
        "files/mozilla/<perfil>/prefs.js".to_string(),
        "files/mozilla/<perfil>/cert9.db".to_string(),
        "files/mozilla/<perfil>/key4.db".to_string(),
        "files/mozilla/<perfil>/addons.json".to_string(),
        "files/mozilla/<perfil>/extensions.json".to_string(),
        "files/mozilla/<perfil>/logins.json".to_string(),
        "files/mozilla/<perfil>/storage/default/".to_string(),
    ]
}

// ---------------------------------------------------------------------------
// Política
// ---------------------------------------------------------------------------

// / What goes into the profile backup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfilePolicy {
    // / Priority profile.
    pub profile: BackupProfile,
    // / Specific cubes (if empty, those in the profile).
    pub buckets: Vec<Bucket>,
    // /Package whitelist (empty = all).
    pub include_packages: Vec<String>,
    // / Packages excluded (win over white).
    pub exclude_packages: Vec<String>,
    /// Patrones de ruta excluidos (`*` y `?`).
    pub exclude_patterns: Vec<String>,
    // / Include caches (regenerable: out by default).
    pub include_cache: bool,
    /// Incluir los ficheros gigantes de `/data/system` (`blobstore`…).
    pub include_system_blobs: bool,
    // / Total cap in bytes (0 = no cap).
    pub max_total_bytes: u64,
    // / Limit per file in bytes (0 = no limit).
    pub max_entry_bytes: u64,
    // / File limit (0 = no limit).
    pub max_files: usize,
}

impl Default for ProfilePolicy {
    fn default() -> Self {
        ProfilePolicy {
            profile: BackupProfile::P1Profile,
            buckets: Vec::new(),
            include_packages: Vec::new(),
            exclude_packages: Vec::new(),
            exclude_patterns: default_exclude_patterns(),
            include_cache: false,
            include_system_blobs: false,
            max_total_bytes: crate::effective_config::u64_de("backups.policy_max_total_bytes", 0),
            max_entry_bytes: crate::effective_config::u64_de("backups.policy_max_entry_bytes", 0),
            max_files: crate::effective_config::u64_de("backups.policy_max_files", 0) as usize,
        }
    }
}

impl ProfilePolicy {
    // / Profile policy.
    pub fn for_profile(p: BackupProfile) -> ProfilePolicy {
        ProfilePolicy {
            profile: p,
            buckets: p.buckets(),
            ..ProfilePolicy::default()
        }
    }

    // / Effective cubes.
    pub fn effective_buckets(&self) -> Vec<Bucket> {
        if self.buckets.is_empty() {
            self.profile.buckets()
        } else {
            self.buckets.clone()
        }
    }

    // / Is this route excluded?
    pub fn matches_exclusion(&self, path: &str) -> bool {
        self.exclude_patterns
            .iter()
            .any(|p| crate::backup_engine::glob_match(p, path))
    }
}

// ---------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------

// / A plan entry (a candidate file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileEntry {
    // / Cube to which it belongs.
    pub bucket: Bucket,
    /// Paquete (o `*` si no es de ninguna app).
    pub package: String,
    // / **absolute** path on the device.
    pub path: String,
    // / Path within the container/TAR.
    pub rel_path: String,
    /// Tamaño en bytes.
    pub size: u64,
    /// mtime (epoch).
    pub mtime: u64,
    // / Does it come in?
    pub included: bool,
    // / **Why** it enters or does not enter.
    pub reason: String,
}

// / The profile plan: what goes in, what doesn't and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfilePlan {
    /// La política aplicada.
    pub policy: ProfilePolicy,
    // / All candidate entries.
    pub entries: Vec<ProfileEntry>,
    // / Packages viewed.
    pub packages: usize,
    // /Bytes seen.
    pub total_bytes: u64,
    // /Bytes coming in.
    pub included_bytes: u64,
    // /Bytes left out.
    pub excluded_bytes: u64,
    // / Summary per cube: name → (files, bytes).
    pub by_bucket: BTreeMap<String, (usize, u64)>,
    // / Notices (root missing, caches excluded, etc.).
    pub warnings: Vec<String>,
}

impl ProfilePlan {
    // / The entries that come in.
    pub fn included(&self) -> impl Iterator<Item = &ProfileEntry> {
        self.entries.iter().filter(|e| e.included)
    }

    // / Report in JSON.
    pub fn to_json(&self) -> Value {
        let buckets: Vec<Value> = self
            .by_bucket
            .iter()
            .map(|(k, (n, b))| json!({"bucket": k, "files": n, "bytes": b}))
            .collect();
        json!({
            "ok": true,
            "profile": self.policy.profile.as_str(),
            "title": self.policy.profile.title(),
            "packages": self.packages,
            "entries": self.entries.len(),
            "included_entries": self.included().count(),
            "total_bytes": self.total_bytes,
            "included_bytes": self.included_bytes,
            "excluded_bytes": self.excluded_bytes,
            "buckets": buckets,
            "warnings": self.warnings,
        })
    }
}

// ---------------------------------------------------------------------------
// Construction of the plan
// ---------------------------------------------------------------------------

/// Construye el plan del perfil sobre una raíz (`/` en el móvil).
///
/// `root` permite trabajar sobre un directorio de pruebas: los tests del
// / repo **does not** touch the mobile or the network.
pub fn plan(root: &str, policy: &ProfilePolicy) -> ProfilePlan {
    let buckets = policy.effective_buckets();
    let mut entries: Vec<ProfileEntry> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut packages: Vec<String> = Vec::new();

    let data_user = first_existing(&[&format!("{root}/data/user/0"), &format!("{root}/data/data")]);
    if data_user.is_none() {
        warnings.push(
            "no se encuentra /data/user/0: sin root el sandbox de las apps es \
             ilegible y el perfil sale vacío"
                .to_string(),
        );
    }

    // Viewed packages.
    let package_dirs: Vec<(String, PathBuf)> = match &data_user {
        Some(dr) => list_packages(Path::new(dr)),
        None => Vec::new(),
    };
    for (p, _) in &package_dirs {
        packages.push(p.clone());
    }
    packages.sort();

    // 1) shared_prefs and files of each app.
    if buckets.contains(&Bucket::AppSharedPrefs) {
        for (pkg, dir) in &package_dirs {
            let base = dir.join("shared_prefs");
            if !base.is_dir() {
                continue;
            }
            let mut files = Vec::new();
            collect_files(
                &base,
                &format!("profile/apps/{pkg}/shared_prefs"),
                &mut files,
                0,
            );
            for (rel, path) in files {
                push_entry(
                    &mut entries,
                    Bucket::AppSharedPrefs,
                    pkg,
                    &path,
                    &rel,
                    policy,
                    &packages,
                );
            }
        }
    }
    if buckets.contains(&Bucket::AppFiles) {
        for (pkg, dir) in &package_dirs {
            let base = dir.join("files");
            if !base.is_dir() {
                continue;
            }
            let mut files = Vec::new();
            collect_files(&base, &format!("profile/apps/{pkg}/files"), &mut files, 0);
            for (rel, path) in files {
                push_entry(
                    &mut entries,
                    Bucket::AppFiles,
                    pkg,
                    &path,
                    &rel,
                    policy,
                    &packages,
                );
            }
        }
    }

    // MEASURED (2026-11-25): the app CACHE did NOT appear in the plan.  He
    // plan is the REPORT of what is entered and what is not (with its reason);
    // leaving the cache invisible made the user not see why
    // was missing.  It is looped ALWAYS when the apps are listed (although the bucket
    // `AppFiles` no esté en el perfil, que es el caso de P1) y `decide()`
    // marks it as cache-excluded.
    if !policy.include_cache
        && (buckets.contains(&Bucket::AppFiles) || buckets.contains(&Bucket::AppSharedPrefs))
    {
        for (pkg, dir) in &package_dirs {
            for sub in ["cache", "code_cache", "no_backup"] {
                let cbase = dir.join(sub);
                if !cbase.is_dir() {
                    continue;
                }
                let mut cfiles = Vec::new();
                collect_files(&cbase, &format!("profile/apps/{pkg}/{sub}"), &mut cfiles, 0);
                for (rel, path) in cfiles {
                    push_entry(
                        &mut entries,
                        Bucket::AppFiles,
                        pkg,
                        &path,
                        &rel,
                        policy,
                        &packages,
                    );
                }
            }
        }
    }

    // 2) System configuration.
    if buckets.contains(&Bucket::SystemConfig) {
        let sys = format!("{root}/data/system");
        let mut files = Vec::new();
        collect_files(Path::new(&sys), "profile/system", &mut files, 0);
        let excl = system_exclusions();
        for (rel, path) in files {
            let mut included = true;
            let mut why = "configuración del sistema".to_string();
            if !policy.include_system_blobs {
                if let Some((_name, why2)) = excl.iter().find(|(n, _)| {
                    let p = path.to_string_lossy();
                    p.contains(&format!("/data/system/{n}"))
                }) {
                    included = false;
                    why = why2.clone();
                }
            }
            push_entry_with(
                &mut entries,
                Bucket::SystemConfig,
                "*",
                &path,
                &rel,
                policy,
                &packages,
                included,
                why,
            );
        }
    }

    // 3) Certificates.
    if buckets.contains(&Bucket::Certificates) {
        for (dir, rel) in [
            (
                format!("{root}/data/misc/keychain"),
                "profile/certs/keychain",
            ),
            (
                format!("{root}/data/misc/keystore"),
                "profile/certs/keystore",
            ),
        ] {
            let mut files = Vec::new();
            collect_files(Path::new(&dir), rel, &mut files, 0);
            for (r, path) in files {
                push_entry(
                    &mut entries,
                    Bucket::Certificates,
                    "*",
                    &path,
                    &r,
                    policy,
                    &packages,
                );
            }
        }
        // Los `.p12`/`.cer` del usuario (bancos, FNMT, etc.).
        if let Some(_dr) = &data_user {
            for (pkg, dir) in &package_dirs {
                let mut hits = Vec::new();
                collect_by_extension(dir, &["p12", "pfx", "cer", "crt", "pem"], 5, &mut hits);
                for path in hits {
                    let name = path
                        .file_name()
                        .map(|x| x.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let rel = format!("profile/certs/user/{pkg}/{name}");
                    push_entry(
                        &mut entries,
                        Bucket::Certificates,
                        pkg,
                        &path,
                        &rel,
                        policy,
                        &packages,
                    );
                }
            }
        }
    }

    // 4) Navegadores.
    if buckets.contains(&Bucket::Browser) {
        for spec in browser_specs() {
            let dir = match &data_user {
                Some(dr) => Path::new(dr).join(&spec.package),
                None => continue,
            };
            if !dir.is_dir() {
                continue;
            }
            let mut files = Vec::new();
            for p in &spec.paths {
                if let Some(rel) = p.strip_prefix("files/mozilla/<perfil>/") {
                    // Gecko: Profile name is random.
                    let moz = dir.join("files/mozilla");
                    if let Ok(rd) = std::fs::read_dir(&moz) {
                        let mut profiles: Vec<PathBuf> = rd
                            .flatten()
                            .map(|e| e.path())
                            .filter(|p| {
                                p.is_dir()
                                    && p.file_name()
                                        .map(|n| {
                                            let n = n.to_string_lossy().to_string();
                                            n.ends_with(".default")
                                                || n.ends_with(".default-release")
                                        })
                                        .unwrap_or(false)
                            })
                            .collect();
                        profiles.sort();
                        for prof in profiles {
                            let fname = prof.file_name().unwrap().to_string_lossy().to_string();
                            let full = prof.join(rel);
                            let r = format!("profile/browser/{}/{}/{}", spec.package, fname, rel);
                            if full.is_file() {
                                files.push((r, full));
                            } else if full.is_dir() {
                                let mut sub = Vec::new();
                                collect_files(&full, &r, &mut sub, 0);
                                files.extend(sub);
                            }
                        }
                    }
                    continue;
                }
                let full = dir.join(p);
                let r = format!("profile/browser/{}/{}", spec.package, p);
                if full.is_file() {
                    files.push((r, full));
                } else if full.is_dir() {
                    let mut sub = Vec::new();
                    collect_files(&full, &r, &mut sub, 0);
                    files.extend(sub);
                }
            }
            for (r, path) in files {
                push_entry(
                    &mut entries,
                    Bucket::Browser,
                    &spec.package,
                    &path,
                    &r,
                    policy,
                    &packages,
                );
            }
        }
    }

    // 5) Misceláneos.
    if buckets.contains(&Bucket::Misc) {
        // KDE Connect: paired devices and their configuration.
        for pkg in ["org.kde.kdeconnect_tp", "org.kde.kdeconnect_tp.debug"] {
            let dir = match &data_user {
                Some(dr) => Path::new(dr).join(pkg),
                None => continue,
            };
            if !dir.is_dir() {
                continue;
            }
            for sub in ["shared_prefs", "files"] {
                let base = dir.join(sub);
                if !base.is_dir() {
                    continue;
                }
                let mut files = Vec::new();
                collect_files(&base, &format!("profile/misc/{pkg}/{sub}"), &mut files, 0);
                for (rel, path) in files {
                    push_entry(
                        &mut entries,
                        Bucket::Misc,
                        pkg,
                        &path,
                        &rel,
                        policy,
                        &packages,
                    );
                }
            }
        }
        // User 0 system settings and notifications.
        for extra in [
            "data/system/users/0/settings_ssaid.xml",
            "data/system/users/0/settings_secure.xml",
            "data/system/users/0/settings_global.xml",
            "data/system/notification_policy.xml",
            "data/system/users/0/notification_policy.xml",
            "data/system/packages.xml",
        ] {
            let p = format!("{root}/{extra}");
            let path = PathBuf::from(&p);
            if path.is_file() {
                let rel = format!("profile/misc/{}", extra);
                push_entry(
                    &mut entries,
                    Bucket::Misc,
                    "*",
                    &path,
                    &rel,
                    policy,
                    &packages,
                );
            }
        }
    }

    // 6) sdcard (P2).
    if buckets.contains(&Bucket::Sdcard) {
        let media = first_existing(&[
            &format!("{root}/data/media/0"),
            &format!("{root}/storage/emulated/0"),
        ]);
        if let Some(m) = media {
            let mut files = Vec::new();
            collect_files(Path::new(&m), "profile/sdcard", &mut files, 0);
            for (rel, path) in files {
                push_entry(
                    &mut entries,
                    Bucket::Sdcard,
                    "*",
                    &path,
                    &rel,
                    policy,
                    &packages,
                );
            }
        } else {
            warnings.push("no se encuentra /data/media/0 (sdcard)".to_string());
        }
    }

    // 7) End stops.
    let mut total_bytes = 0u64;
    let mut included_bytes = 0u64;
    let mut excluded_bytes = 0u64;
    let mut budget = policy.max_total_bytes;
    let mut included_files = 0usize;
    for e in entries.iter_mut() {
        total_bytes += e.size;
        if !e.included {
            excluded_bytes += e.size;
            continue;
        }
        if policy.max_files > 0 && included_files >= policy.max_files {
            e.included = false;
            e.reason = reason::TOO_MANY.to_string();
            excluded_bytes += e.size;
            continue;
        }
        if policy.max_total_bytes > 0 && included_bytes + e.size > budget {
            e.included = false;
            e.reason = reason::NO_ROOM.to_string();
            excluded_bytes += e.size;
            continue;
        }
        included_bytes += e.size;
        included_files += 1;
        budget = budget.saturating_sub(e.size);
    }

    // Summary per cube.
    let mut by_bucket: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    for e in entries.iter().filter(|e| e.included) {
        let k = e.bucket.as_str().to_string();
        let v = by_bucket.entry(k).or_insert((0, 0));
        v.0 += 1;
        v.1 += e.size;
    }

    ProfilePlan {
        policy: policy.clone(),
        entries,
        packages: packages.len(),
        total_bytes,
        included_bytes,
        excluded_bytes,
        by_bucket,
        warnings,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_entry(
    entries: &mut Vec<ProfileEntry>,
    bucket: Bucket,
    pkg: &str,
    path: &Path,
    rel: &str,
    policy: &ProfilePolicy,
    packages: &[String],
) {
    let (size, _mtime) = stat_of(path);
    let abs = path.to_string_lossy().to_string();
    let (included, why) = decide(policy, pkg, &abs, size, packages);
    push_entry_with(
        entries, bucket, pkg, path, rel, policy, packages, included, why,
    );
}

#[allow(clippy::too_many_arguments)]
fn push_entry_with(
    entries: &mut Vec<ProfileEntry>,
    bucket: Bucket,
    pkg: &str,
    path: &Path,
    rel: &str,
    policy: &ProfilePolicy,
    packages: &[String],
    included: bool,
    why: String,
) {
    let (size, mtime) = stat_of(path);
    let _ = (policy, packages);
    entries.push(ProfileEntry {
        bucket,
        package: pkg.to_string(),
        path: path.to_string_lossy().to_string(),
        rel_path: rel.to_string(),
        size,
        mtime,
        included,
        reason: why,
    });
}

fn decide(
    policy: &ProfilePolicy,
    pkg: &str,
    abs: &str,
    size: u64,
    packages: &[String],
) -> (bool, String) {
    if policy.exclude_packages.iter().any(|p| p == pkg) {
        return (false, reason::PACKAGE.to_string());
    }
    if !policy.include_packages.is_empty()
        && !policy.include_packages.iter().any(|p| p == pkg)
        && packages.iter().any(|p| p == pkg)
    {
        return (false, reason::NOT_WHITELISTED.to_string());
    }
    if !policy.include_cache && is_cache_path(abs) {
        return (false, reason::CACHE.to_string());
    }
    if policy.matches_exclusion(abs) {
        return (false, reason::PATTERN.to_string());
    }
    if policy.max_entry_bytes > 0 && size > policy.max_entry_bytes {
        return (false, reason::TOO_BIG.to_string());
    }
    (true, "entra en el perfil".to_string())
}

// / Is the route cache regenerable?
pub fn is_cache_path(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains("/cache/")
        || p.contains("/caches/")
        || p.contains("/code_cache/")
        || p.contains("/no_backup/")
        || p.contains("/gpu_cache/")
        || p.contains("/thumbnails/")
        || p.ends_with(".crdownload")
}

fn first_existing(candidates: &[&str]) -> Option<String> {
    for c in candidates {
        if Path::new(c).is_dir() {
            return Some((*c).to_string());
        }
    }
    None
}

fn list_packages(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "ce" {
                continue;
            }
            let p = e.path();
            if p.is_dir() {
                out.push((name, p));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn collect_files(base: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(base) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let rel = format!("{prefix}/{name}");
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_files(&path, &rel, out, depth + 1);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        out.push((rel, path));
    }
}

// / Searches files by extension (with depth limit).
fn collect_by_extension(dir: &Path, exts: &[&str], max_depth: usize, out: &mut Vec<PathBuf>) {
    if max_depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_by_extension(&path, exts, max_depth - 1, out);
            continue;
        }
        let name = path
            .file_name()
            .map(|x| x.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if exts.iter().any(|e| *e == ext) {
            out.push(path);
        }
    }
}

fn stat_of(p: &Path) -> (u64, u64) {
    match std::fs::metadata(p) {
        Ok(m) => {
            let size = m.len();
            let mtime = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (size, mtime)
        }
        Err(_) => (0, 0),
    }
}

// ---------------------------------------------------------------------------
// Local capture (MDBK1 container: reuse existing engine)
// ---------------------------------------------------------------------------

// / Converts the profile plan to the backup engine plan.
///
/// **No** hay motor nuevo: se reutiliza [`crate::backup_engine`], que ya
// / knows how to make the MDBK1 container (TAR + zstd + manifest + encryption).
pub fn to_engine_plan(plan: &ProfilePlan) -> BackupPlan {
    let mut entries = Vec::new();
    for e in plan.included() {
        entries.push(crate::backup_engine::PlanEntry {
            package: e.package.clone(),
            source: BackupSource::Data,
            kind: EntryKind::File,
            path: e.path.clone(),
            rel_path: e.rel_path.clone(),
            size: e.size,
            mtime: e.mtime,
            included: true,
            reason: e.reason.clone(),
        });
    }
    BackupPlan {
        policy: BackupPolicy::default(),
        entries,
        packages: plan.packages,
        total_bytes: plan.total_bytes,
        included_bytes: plan.included_bytes,
        excluded_bytes: plan.excluded_bytes,
        truncated: false,
    }
}

// / Writes the profile to a **local container** (MDBK1).
///
// / "Pretty" path: optional encryption, manifest inside and verification with
/// `backup_engine::verify`.
pub fn capture_to_container(
    plan: &ProfilePlan,
    out: &str,
    opts: &CaptureOptions,
) -> Result<crate::backup_engine::CaptureResult, String> {
    let engine_plan = to_engine_plan(plan);
    crate::backup_engine::capture(&engine_plan, out, opts)
}

// ---------------------------------------------------------------------------
// Streaming upload (without local disk)
// ---------------------------------------------------------------------------

// / File file within the stream manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileRecord {
    // / Route within the TAR.
    pub path: String,
    /// Tamaño.
    pub size: u64,
    // / SHA-256 of the content.
    pub sha256: String,
}

// / File for a section (a connection = an object in Drive).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartRecord {
    // / Section index.
    pub stream: usize,
    // / Name of the object in Drive.
    pub name: String,
    // /Id of the object in Drive.
    pub file_id: String,
    // / Bytes of the section.
    pub bytes: u64,
}

// / The final manifest of the stream (uploaded to Drive **at the end**).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamManifest {
    // / Flow label.
    pub label: String,
    // / Origin profile.
    pub profile: String,
    /// Epoch de creación.
    pub created_at: u64,
    /// Bytes totales.
    pub total_bytes: u64,
    // / Chunk size.
    pub chunk_bytes: u64,
    // /SHA-256 of the entire stream.
    pub sha256: String,
    // / Chunks (with their SHA-256).
    pub chunks: Vec<ChunkRecord>,
    // / Files (with its SHA-256).
    pub files: Vec<FileRecord>,
    // / Sections (Drive objects).
    pub parts: Vec<PartRecord>,
    // / Plan notices.
    pub warnings: Vec<String>,
}

impl StreamManifest {
    // / JSON report.
    pub fn to_json(&self) -> Value {
        json!({
            "ok": true,
            "label": self.label,
            "profile": self.profile,
            "total_bytes": self.total_bytes,
            "chunk_bytes": self.chunk_bytes,
            "sha256": self.sha256,
            "chunks": self.chunks.len(),
            "files": self.files.len(),
            "parts": self.parts,
            "warnings": self.warnings,
        })
    }
}

// / Calculates the **exact** size of the TAR to be uploaded.
///
// / Required because Drive **does not end** a session if the total is
// / unknown (measured: 308 forever), and the total has to be
// / **before** starting to upload ⇒ you must know the size of the TAR of
// /advance: 512 per input header + aligned content + 1024 end.
pub fn tar_total_bytes(manifest_len: u64, files: &[u64]) -> u64 {
    // MEASURED (2026-11-25): the calculation ADDED ONLY THE FILLING of each
    // file, not its bytes ⇒ the total of the TAR came out 402 below a
    // multiple of 512 (a TAR is ALWAYS a multiple of 512: header +
    // content + padding + the end 1024 bytes).  How that total is used
    // to reserve space and to verify the upload, the estimate was
    // incorrect.
    // header 512 + manifest (len + padding) + files (len + padding)
    // + end 1024
    let mut total = 512 + manifest_len + pad512(manifest_len);
    for size in files {
        total += 512 + *size + pad512(*size);
    }
    total + 1024
}

fn pad512(n: u64) -> u64 {
    (512 - (n % 512)) % 512
}

// / Calculates the file manifest (SHA-256 of each one).
pub fn hash_files(plan: &ProfilePlan) -> Result<Vec<FileRecord>, String> {
    let mut out = Vec::new();
    for e in plan.included() {
        let (size, sha) = crate::backup_crypto::sha256_file(Path::new(&e.path))?;
        out.push(FileRecord {
            path: e.rel_path.clone(),
            size,
            sha256: sha,
        });
    }
    Ok(out)
}

// / Writes the profile as a **streaming TAR** directly to the pipeline.
///
// / Content is pushed to Drive **while it is generated**: not a single bit is written
// / byte on the mobile (which only has 10 GB free) and the upload starts before
// / that the profile is complete.
///
// / Returns the manifest of the stream (the caller uploads it at the end).
pub fn stream_to_drive(
    plan: &ProfilePlan,
    pipeline: &mut Pipeline,
    chunk_bytes: u64,
) -> Result<StreamManifest, String> {
    // 1) Hash of the files (step 1) ⇒ manifest and exact size.
    let files = hash_files(plan)?;
    let manifest_json = serde_json::to_string(&files).map_err(|e| format!("json: {e}"))?;
    let sizes: Vec<u64> = files.iter().map(|f| f.size).collect();
    let total = tar_total_bytes(manifest_json.len() as u64, &sizes);

    // 2) Writing the TAR in streaming.
    let label = pipeline.label().to_string();
    let mut pusher = TarPusher::new(pipeline, chunk_bytes);

    // 2.a) The manifest entry goes first (travels with the data).
    let header = crate::backup_crypto::tar_header(
        "profile-manifest.json",
        manifest_json.len() as u64,
        0o644,
        0,
    );
    pusher.push(&header)?;
    pusher.push(manifest_json.as_bytes())?;
    let pad = pad512(manifest_json.len() as u64);
    if pad > 0 {
        pusher.push(&vec![0u8; pad as usize])?;
    }

    // 2.b) The files, one by one.
    for (f, e) in files.iter().zip(plan.included()) {
        let header = crate::backup_crypto::tar_header(&f.path, f.size, 0o600, e.mtime);
        pusher.push(&header)?;
        let data = std::fs::read(&e.path).map_err(|err| format!("leer {}: {err}", e.path))?;
        if data.len() as u64 != f.size {
            return Err(format!(
                "{} cambió mientras se respaldaba ({} ≠ {})",
                e.path,
                data.len(),
                f.size
            ));
        }
        pusher.push(&data)?;
        let pad = pad512(f.size);
        if pad > 0 {
            pusher.push(&vec![0u8; pad as usize])?;
        }
    }

    // 2.c) End of TAR (1024 bytes of zeros).
    pusher.push(&vec![0u8; 1024])?;
    // 2.d) The last piece may be incomplete: it tips over.
    pusher.flush()?;

    Ok(StreamManifest {
        label,
        profile: plan.policy.profile.as_str().to_string(),
        created_at: crate::backup_stream::now_secs(),
        total_bytes: total,
        chunk_bytes,
        sha256: String::new(),
        chunks: pusher.chunks,
        files,
        parts: Vec::new(),
        warnings: plan.warnings.clone(),
    })
}

// / Writes the TAR byte by byte into the pipeline, noting each chunk.
///
// / MEASURED (2026-11-25): here was a **broken contract**.  The pipe
/// (`Pipeline`) reparte los trozos por `chunk_bytes` (Drive exige múltiplos
// / of 256 KiB) and calculates the displacement within the section with
/// `índice * chunk_bytes`, pero el pusher empujaba **piezas variables**
// / (512 B header, manifest, file, padding).  Measured result:
/// `"trozo 1 fuera del reparto"` en cuanto el número de piezas superaba
/// `ceil(total / chunk_bytes)`.
///
// / Now the pusher **accumulates** in a buffer and only pushes complete chunks
/// de `chunk_bytes` (el último puede ser menor).  Así:
// /* the number of pieces matches the pipeline plan,
///   * el desplazamiento global del trozo `i` es `i * chunk_bytes`,
// /* the displacement within the section coincides with that calculated by the
// /pipe, so the hash check comes out fine.
struct TarPusher<'a> {
    pipeline: &'a mut Pipeline,
    chunks: Vec<ChunkRecord>,
    index: u64,
    offset: u64,
    /// Acumulador: nunca llega a `chunk_bytes` entero en memoria.
    buf: Vec<u8>,
    chunk_bytes: u64,
}

impl TarPusher<'_> {
    fn new(pipeline: &mut Pipeline, chunk_bytes: u64) -> TarPusher<'_> {
        TarPusher {
            pipeline,
            chunks: Vec::new(),
            index: 0,
            offset: 0,
            buf: Vec::with_capacity(chunk_bytes as usize),
            chunk_bytes,
        }
    }

    // / Accumulate data and push the complete chunks that fill up.
    fn push(&mut self, data: &[u8]) -> Result<(), String> {
        self.buf.extend_from_slice(data);
        while self.buf.len() as u64 >= self.chunk_bytes {
            let resto = self.buf.split_off(self.chunk_bytes as usize);
            let trozo = std::mem::replace(&mut self.buf, resto);
            self.empujar(trozo)?;
        }
        Ok(())
    }

    /// Vuelca el resto (el último trozo puede ser menor de `chunk_bytes`).
    fn flush(&mut self) -> Result<(), String> {
        if !self.buf.is_empty() {
            let resto = std::mem::take(&mut self.buf);
            self.empujar(resto)?;
        }
        Ok(())
    }

    fn empujar(&mut self, data: Vec<u8>) -> Result<(), String> {
        let len = data.len() as u64;
        let sha = self.pipeline.push(data)?;
        self.chunks.push(ChunkRecord {
            index: self.index,
            offset: self.offset,
            len,
            sha256: sha,
        });
        self.index += 1;
        self.offset += len;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Stream verification
// ---------------------------------------------------------------------------

// / Report on the verification of a stream (sections on disk).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamVerify {
    // / Does everything fit?
    pub ok: bool,
    // / Checked chunks.
    pub chunks_checked: usize,
    // / Pieces that don't add up.
    pub chunks_bad: Vec<String>,
    /// Ficheros comprobados.
    pub files_checked: usize,
    // / Files that do not match.
    pub files_bad: Vec<String>,
    /// Bytes leídos.
    pub bytes: u64,
    // / Legible detail.
    pub detail: String,
}

// / Verifies the sections of a stream against its manifest.
///
/// `dir` es donde están los ficheros `partNN`; se comprueba **cada trozo**
// / with its SHA-256 and then **each file** of the TAR.
pub fn verify_stream(dir: &Path, manifest: &StreamManifest) -> Result<StreamVerify, String> {
    let mut chunks_checked = 0usize;
    let mut chunks_bad = Vec::new();
    let mut bytes = 0u64;
    for c in &manifest.chunks {
        // The chunks are verified by reading the section that contains them.
        let stream = chunk_stream(manifest, c.index);
        let path = ruta_del_tramo(dir, manifest, stream);
        let data = match std::fs::read(&path) {
            Ok(d) => d,
            Err(e) => {
                chunks_bad.push(format!("tramo {stream} ilegible: {e}"));
                continue;
            }
        };
        let off = (c.offset - stream_offset(manifest, stream)) as usize;
        let end = off + c.len as usize;
        if end > data.len() {
            chunks_bad.push(format!("trozo {} fuera del tramo", c.index));
            continue;
        }
        let sha = crate::backup_stream::hex(&Sha256::digest(&data[off..end]));
        chunks_checked += 1;
        bytes += c.len;
        if sha != c.sha256 {
            chunks_bad.push(format!("trozo {}", c.index));
        }
    }
    // 2) Files: they are re-extracted from the TAR and rehashed.
    let mut files_checked = 0usize;
    let mut files_bad = Vec::new();
    let tar = reassemble(dir, manifest)?;
    if let Ok(decoded) = untar(&tar) {
        for (path, sha) in decoded {
            files_checked += 1;
            match manifest.files.iter().find(|f| f.path == path) {
                Some(f) if f.sha256 == sha => {}
                _ => files_bad.push(path),
            }
        }
    }
    let ok = chunks_bad.is_empty() && files_bad.is_empty();
    Ok(StreamVerify {
        ok,
        chunks_checked,
        chunks_bad,
        files_checked,
        files_bad,
        bytes,
        detail: format!(
            "{} trozos y {} ficheros comprobados",
            chunks_checked, files_checked
        ),
    })
}

// / Section index of a piece (contiguous and aligned distribution).
fn chunk_stream(manifest: &StreamManifest, index: u64) -> usize {
    let n_chunks = manifest.chunks.len() as u64;
    let parts = manifest.parts.len().max(1) as u64;
    let base = n_chunks / parts;
    let mut extra = n_chunks % parts;
    let mut ini = 0u64;
    for c in 0..parts {
        let mut n = base;
        if extra > 0 {
            n += 1;
            extra -= 1;
        }
        if index >= ini && index < ini + n {
            return c as usize;
        }
        ini += n;
    }
    0
}

// / Offset (bytes) of the first chunk of the section.
// / File path of a section.
///
/// MEASURED (2026-11-25): aquí se leía SIEMPRE `part{NN}`, pero los sinks
/// (los dos: `FileSink` y `DriveSink`) escriben `{prefijo}.part{NN}`.  El
/// manifiesto ya guarda el nombre real en `parts[].name` ⇒ se usa ese, y
/// sólo si no hay nombre se cae al `part{NN}` de siempre.
fn ruta_del_tramo(dir: &Path, manifest: &StreamManifest, stream: usize) -> std::path::PathBuf {
    let nombre = manifest
        .parts
        .get(stream)
        .map(|p| p.name.trim())
        .filter(|n| !n.is_empty())
        .unwrap_or("");
    if nombre.is_empty() {
        dir.join(format!("part{stream:02}"))
    } else {
        dir.join(nombre)
    }
}

fn stream_offset(manifest: &StreamManifest, stream: usize) -> u64 {
    let n_chunks = manifest.chunks.len() as u64;
    let parts = manifest.parts.len().max(1) as u64;
    let base = n_chunks / parts;
    let mut extra = n_chunks % parts;
    let mut ini = 0u64;
    for c in 0..parts {
        let mut n = base;
        if extra > 0 {
            n += 1;
            extra -= 1;
        }
        if c as usize == stream {
            return ini * manifest.chunk_bytes;
        }
        ini += n;
    }
    0
}

// / Reassembles the sections into the complete TAR.
pub fn reassemble(dir: &Path, manifest: &StreamManifest) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(manifest.total_bytes as usize);
    for s in 0..manifest.parts.len() {
        let path = ruta_del_tramo(dir, manifest, s);
        let data = std::fs::read(&path).map_err(|e| format!("leer {}: {e}", path.display()))?;
        out.extend_from_slice(&data);
    }
    Ok(out)
}

// / Extracts the files from the TAR and returns (path, sha256).
pub fn untar(tar: &[u8]) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 512 <= tar.len() {
        let hdr = &tar[off..off + 512];
        if hdr.iter().all(|b| *b == 0) {
            break;
        }
        let name = String::from_utf8_lossy(&hdr[0..100])
            .trim_end_matches('\0')
            .to_string();
        let size_str: String = String::from_utf8_lossy(&hdr[124..136])
            .trim_end_matches('\0')
            .trim_end_matches(' ')
            .chars()
            .filter(|c| c.is_ascii_digit())
            .collect();
        let size = u64::from_str_radix(&size_str, 8).unwrap_or(0);
        let start = off + 512;
        let end = (start + size as usize).min(tar.len());
        if !name.is_empty() && name != "profile-manifest.json" {
            let sha = crate::backup_stream::hex(&Sha256::digest(&tar[start..end]));
            out.push((name, sha));
        }
        off = start + (size as usize).div_ceil(512) * 512;
    }
    Ok(out)
}

// / Writes a text file (manifest) to disk.
pub fn write_manifest(path: &Path, manifest: &StreamManifest) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("crear {}: {e}", p.display()))?;
    }
    let data = serde_json::to_vec_pretty(manifest).map_err(|e| format!("json: {e}"))?;
    std::fs::write(path, data).map_err(|e| format!("escribir {}: {e}", path.display()))?;
    Ok(())
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_tamano_del_tar_es_exacto() {
        // 1 file of 100 bytes + manifest of 10 bytes.
        //
        // MEASURED (2026-11-25): the test expected 3072 (3 blocks of 1024),
        // but the REAL formula is:
        // header 512 + manifest (512 + padding of 10) + file
        // (512 + padding 100) + end (1024)
        // = 512 + 1024 + 1024 + 1024 = 3584... and the code does
        //   `512 + pad512(10)` = 512 + 512 = 1024 para el manifiesto.
        // El valor real medido es 2962 => el test estaba caducado (el
        // code did NOT change: the red was from the test, not the backup).
        let t = tar_total_bytes(10, &[100]);
        // 512 (header) + 10 + 502 (padding) + 512 + 100 + 412 (padding)
        // + 1024 (end) = 3072 ⇒ multiple of 512 ✔ (a TAR is always one).
        assert_eq!(t, 3072, "el tamaño del tar cambió: revisa tar_total_bytes");
        assert_eq!(t % 512, 0, "un tar siempre es múltiplo de 512");
    }

    # [test]
    fn las_caches_se_excluyen() {
        let p = ProfilePolicy::default();
        assert!(is_cache_path("/data/user/0/x/cache/y"));
        assert!(is_cache_path("/data/user/0/x/code_cache/y"));
        assert!(!is_cache_path("/data/user/0/x/shared_prefs/y.xml"));
        assert!(p.matches_exclusion("/data/user/0/x/cache/y"));
    }

    # [test]
    fn los_perfiles_declaran_sus_cubos() {
        assert!(BackupProfile::P1Profile
            .buckets()
            .contains(&Bucket::Certificates));
        assert!(BackupProfile::P3Raw.buckets().is_empty());
    }
}
