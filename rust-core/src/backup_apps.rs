// ! Native **app backup** engine (pure Rust) with **pipelined upload**.
//!
// ! What it solves (all measured, not assumed):
//!
// ! * The phone has **little free space** ⇒ local staging is impossible.  That's why
// !   the container is written **in segments** and each segment is **deleted as
// !   soon as Drive confirms it**: the disk peak is one segment, not the whole backup.
// ! * The **upload** is the bottleneck (297.6 KiB/s measured) ⇒ the producer
// !   (the one that collects) and the consumer (the one that uploads) go **decoupled**:
// !   as soon as a segment is **closed** (encrypted and sealed) it is handed to the
// !   consumer, which uploads it while the producer keeps collecting.
//! * The phone **must not become sluggish** ⇒ the whole process runs with `nice` +
//!   `ionice` of the lowest class, sleeps between batches and **rests if the
// !   system load spikes** (the phone reaches load 20 with a runaway
//!   Chrome process).
//!
// ! The container is a **directory** (not a file) so that it can be
//! resumed without staging:
//!
//! ```text
//! <container>/
// !   container.json header: encryption, KDF, key-check, segment list
// !   manifest.json manifest: sha256 per file
// !   journal.ndjson summarizes journal (one line per segment/batch)
//!   segments/
// !     seg-00000.mds encrypted segment (AEGIS-256 per chunk)
// !     sec-00000.plain segment in progress (deleted once sealed)
//! ```
//!
//! **Reuses** (it is not a parallel engine): `backup_crypto` (AEGIS-256 per
//! chunk, Argon2id, key-check, manifest), `backup_formats` (`TarStream`,
//! `safe_relative_path`), `backup_glob` (`glob_match`),
//! `backup_inventory` (`apply_io_limits`, `loadavg_tuple`),
//! `drive_client`/`drive_native`/`google_auth` (native resumable upload).

use crate::backup_crypto::{self, ChunkCipher, KdfParams, ManifestEntry, AEGIS_KEY_LEN};
// The manifest is part of the public API of the engine (the CLI, the MCP
// and the tests use it) ⇒ it is re-exported.
pub use crate::backup_crypto::Manifest;
use crate::backup_formats::{safe_relative_path, TarStream};
use crate::backup_glob::glob_match;
use crate::backup_io::{apply_io_limits, loadavg_tuple};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ========================================================================= //
// 1. Format constants
// ========================================================================= //

/// Magic of the container (a directory with `container.json`).
pub const CONTAINER_MAGIC: &str = "MDAPP1";
// / Version of the container format.
pub const CONTAINER_VERSION: u32 = 1;
// / Name of the header inside the container.
pub const CONTAINER_FILE: &str = "container.json";
// / Name of the manifest inside the container.
pub const MANIFEST_FILE: &str = "manifest.json";
// / Name of the resume journal.
pub const JOURNAL_FILE: &str = "journal.ndjson";
// / Subdirectory of the segments.
pub const SEGMENTS_DIR: &str = "segments";
// / Magic of the segment file.
pub const SEGMENT_MAGIC: &[u8; 8] = b"MDSEG001";
// / Version of the segment format.
pub const SEGMENT_VERSION: u8 = 1;
// / Nonce label (AEGIS-256 per chunk, the apps container domain).
pub const LABEL_SEGMENT_NONCE: &str = "MDAPP1-aegis256-nonce-v1";
// / AAD label (binds the chunk to its index and to its length).
pub const LABEL_SEGMENT_AAD: &str = "MDAPP1-aegis256-aad-v1";
// / Default segment size: 16 MiB (measured as the best balance
// / between staging, parallelism and per-file overhead in Drive).
pub const DEFAULT_SEGMENT_BYTES: u64 = 16 * 1024 * 1024;
// / Cap on the size of a segment: 32 MiB.
///
// / MEASURED (2026-11-22): the phone has just enough RAM and sealing a
/// segment works with **three** copies in memory (the `.plain` read, the
// / AEAD frame and the final file) ⇒ with 32 MiB the peak is ~96 MiB. With
// / 1 GiB (the previous cap) the peak would be ~3 GiB: the OOM killer
// / takes the daemon down and the tunnel drops. **Never read 2 GiB at once.**
pub const MAX_SEGMENT_BYTES: u64 = 32 * 1024 * 1024;
// / Minimum granularity that Drive requires in the resumable uploads.
pub const DRIVE_CHUNK_MIN: u64 = 256 * 1024;
/// Upload chunk size: **1 MiB**.
///
// / MEASURED 2026-11-22: the upload to Drive goes at ~297.6 KiB/s ⇒ the chunk **is not**
// /the bottleneck; the real cost is the number of requests. 1 MiB
// / is the balance: a 16 MiB segment is 16 chunks (16 resumable
// / requests) and Drive accepts 1 MiB without trouble (the minimum is 256 KiB and
// / the granularity is adjusted to multiples of 256 KiB).
pub const UPLOAD_CHUNK_BYTES: u64 = 1024 * 1024;
// / Size of the header of a segment (bytes).
pub const SEGMENT_HEADER_LEN: usize = 32;

// / Cap on the segments **in flight** (bounded queue of the pipelining).
///
// / The producer (collection) and the consumer (upload) are decoupled by
// / a **bounded** queue: if Drive is slow (measured: 297.6 KiB/s), the
// / producer **slows down** (backpressure) instead of filling the phone memory
// / with closed segments. 4–8 is the requested range: enough for the upload
// / not to stall between collections, little enough for the RAM not to blow up.
pub const MAX_INFLIGHT_SEGMENTS: usize = 8;

// / The size of a segment (the knob decides it).
fn segment_bytes() -> u64 {
    crate::effective_config::u64_de("backups.segment_bytes", DEFAULT_SEGMENT_BYTES)
}
// / Minimum of the in-flight queue (with 1 worker, 4 segments are enough to keep
// / the network busy).
pub const MIN_INFLIGHT_SEGMENTS: usize = 4;

// / **Regenerable** directories inside the data of an app.
///
/// MEASURED 2026-11-22 on the S21 Ultra: `caches 2.61 GiB + oat 7.28 GiB +
/// *.dm 0.41 GiB + dalvik-cache 0.26 GiB + iLovePDF 0.77 GiB = 11.32 GiB` of
/// regenerable junk. `oat/`, `*.dm` and `dalvik-cache/` are **not** inside
/// `/data/user/0/<pkg>` (they live in `/data/app` and `/data/dalvik-cache`), so
/// the design itself excludes them (here only the `.apk` is copied, not the tree of
/// `/data/app`). What is inside the app data directory are
/// `cache/`, `code_cache/` and `no_backup/`: that is what is excluded here.
pub const REGENERABLE_DIRS: &[&str] = &["cache", "code_cache", "no_backup"];
// / Regenerable suffixes inside the data of an app.
pub const REGENERABLE_SUFFIXES: &[&str] = &[".dm"];

// / Paths that the engine **never** copies, even if asked to.
///
/// MEASURED 2026-11-22 on the S21 Ultra (`root_exec`):
///
/// * `/sdcard/Android/media` — that is where WhatsApp lives (6.71 GiB measured) and the
// / framework uses it while the apps are running: copying it in the middle of
///   a write gives inconsistent files.
/// * `/sdcard/Android/data` — same reason (the framework moves files out of
///   `Android/data` when an app is installed/uninstalled).
/// * `/data/misc/keystore`, `/data/misc/keychain`, `/data/misc/credstore`,
///   `/data/misc/knoxcore`, `/data/misc/fabric_crypto` — the Samsung CSC
// / (KeyStore, Keychain, credentials, Knox). Copying it with the framework in
// / use can leave the credential store inconsistent **and** exposes
// / cryptographic material in a container that goes to Drive.
///
/// Prefixes that are only touched with the explicit door `allow_live_framework`
// / (the framework **stopped**: for example in airplane mode with the screen
// /off). With the framework in use ⇒ **never**.
pub const LIVE_ONLY_PREFIXES: &[&str] = &["/sdcard/Android/media", "/sdcard/Android/data"];

/// The engine marks them as `forbidden` and counts them apart: they are not copied and
// / they are not hidden in the "regenerable" count.
pub const FORBIDDEN_PREFIXES: &[&str] = &[
    "/data/misc/keystore",
    "/data/misc/keychain",
    "/data/misc/credstore",
    "/data/misc/knoxcore",
    "/data/misc/fabric_crypto",
    "/data/misc/encryption",
    "/data/system_ce",
];

/// Normaliza una ruta a `/…`.
fn abs_rel(rel: &str) -> String {
    let rel = rel.replace('\\', "/");
    if rel.starts_with('/') {
        rel
    } else {
        format!("/{rel}")
    }
}

// / Is the path to CSC one (never copied, under no circumstance)?
pub fn is_forbidden_path(rel: &str) -> bool {
    let rel = abs_rel(rel);
    FORBIDDEN_PREFIXES
        .iter()
        .any(|p| rel == *p || rel.starts_with(&format!("{p}/")))
}

// / Is the path an Android/media or Android/data one (only with the framework stopped)?
pub fn is_live_only_path(rel: &str) -> bool {
    let rel = abs_rel(rel);
    LIVE_ONLY_PREFIXES
        .iter()
        .any(|p| rel == *p || rel.starts_with(&format!("{p}/")))
}

// ========================================================================= //
// 2. App inventory
// ========================================================================= //

// / An installed app, seen from the phone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppEntry {
    // / Package name.
    pub package: String,
    /// Is it a system app?
    pub system: bool,
    /// Is it disabled?
    pub disabled: bool,
    // / uid of the package (0 if it could not be read).
    pub uid: u32,
    /// Main APK (the one that `pm list packages -f` returns).
    pub apk_path: String,
    /// All the APKs of the package (`pm path <pkg>`), if it could be read.
    pub apk_paths: Vec<String>,
    // / Path of the private data.
    pub data_dir: String,
    /// Bytes measured in the private data (without the regenerable ones) and `None` if it
    // / was not measured (the quick inventory does not walk the directories).
    pub data_bytes: Option<u64>,
    // / Files measured in the private data.
    pub file_count: Option<u64>,
    // / Bytes of the main APK (measured, if it could be).
    pub apk_bytes: Option<u64>,
    /// Path of the external data (`/sdcard/Android/data/<pkg>`).
    pub external_dir: String,
    /// Path of the media data (`/sdcard/Android/media/<pkg>`).
    ///
    /// MEASURED: **WhatsApp is NOT in `/sdcard/WhatsApp`** but in
    /// `Android/media/com.whatsapp` (6.71 GiB).
    pub media_dir: String,
}

/// Inventory options.
#[derive(Debug, Clone, PartialEq)]
pub struct InventoryOptions {
    /// Root of the device (`/` on the phone).
    pub root: PathBuf,
    // / Concrete packages (empty = all of them).
    pub packages: Vec<String>,
    // / Does it measure the private data (walks the directories)?
    pub measure: bool,
    // / Maximum depth when measuring.
    pub max_depth: usize,
    // / Cap on the apps returned (0 = all of them).
    pub limit: usize,
    // / Does it include the disabled apps?
    pub include_disabled: bool,
}

impl Default for InventoryOptions {
    fn default() -> Self {
        InventoryOptions {
            root: PathBuf::from("/"),
            packages: Vec::new(),
            measure: false,
            max_depth: crate::effective_config::u64_de("backups.max_depth", 8) as usize,
            limit: 0,
            include_disabled: true,
        }
    }
}

// / Runs a command and returns its stdout (empty if it fails).
fn run_capture(root: &Path, cmd: &[&str]) -> Option<String> {
    // With a root other than "/" (the phone double of the tests, or a
    // rooted device where the tool is not in the PATH) the
    // binary is looked up INSIDE the root: `<root>/bin/<cmd>`.
    // MEASURED (2026-11-23): without this the engine did not find the 'pm' of the double
    // => the inventory came out empty => the container was created WITHOUT files.
    let mut c = {
        let local = root.join("bin").join(cmd[0]);
        if root != Path::new("/") && local.is_file() {
            std::process::Command::new(local)
        } else {
            std::process::Command::new(cmd[0])
        }
    };
    for a in &cmd[1..] {
        c.arg(a);
    }
    if root != Path::new("/") {
        c.current_dir(root);
    }
    let out = c.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Parses `pm list packages -f -U`.
///
// / Format measured on the S21 Ultra:
/// `package:/data/app/~~abc==/com.x-y==/base.apk=com.x uid:10342`
///
/// CAREFUL: the APK path **ends in `==`** ⇒ the separator is the **last** `=`.
pub fn parse_pm_packages_f_u(text: &str) -> Vec<(String, String, u32)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("package:") else {
            continue;
        };
        let (path, tail) = match rest.rsplit_once('=') {
            Some((p, t)) => (p, t),
            None => (rest, ""),
        };
        let (pkg, uid) = match tail.split_once(' ') {
            Some((p, u)) => (
                p.trim().to_string(),
                u.trim()
                    .strip_prefix("uid:")
                    .and_then(|n| n.parse::<u32>().ok())
                    .unwrap_or(0),
            ),
            None => (tail.trim().to_string(), 0),
        };
        if pkg.is_empty() {
            continue;
        }
        out.push((pkg, path.to_string(), uid));
    }
    out
}

/// Parsea `pm list packages -U` → `(paquete, uid)`.
pub fn parse_pm_packages_u(text: &str) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("package:") else {
            continue;
        };
        let (pkg, uid) = match rest.split_once(' ') {
            Some((p, u)) => (
                p.trim().to_string(),
                u.trim()
                    .strip_prefix("uid:")
                    .and_then(|n| n.parse::<u32>().ok())
                    .unwrap_or(0),
            ),
            None => (rest.trim().to_string(), 0),
        };
        if !pkg.is_empty() {
            out.push((pkg, uid));
        }
    }
    out
}

// / Lists the installed apps. **Writes nothing** to disk.
pub fn inventory(opts: &InventoryOptions) -> Result<Vec<AppEntry>, String> {
    let root = &opts.root;
    let sys = run_capture(root, &["pm", "list", "packages", "-s"]).unwrap_or_default();
    let dis = run_capture(root, &["pm", "list", "packages", "-d"]).unwrap_or_default();
    let sys_set: Vec<String> = sys
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:").map(|s| s.to_string()))
        .collect();
    let dis_set: Vec<String> = dis
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:").map(|s| s.to_string()))
        .collect();

    let mut entries: Vec<AppEntry> = Vec::new();
    // With `-f -U` the APK and the uid come in a single call.
    let with_apk = run_capture(root, &["pm", "list", "packages", "-f", "-U"]);
    let mut seen: Vec<String> = Vec::new();
    if let Some(text) = with_apk {
        for (pkg, path, uid) in parse_pm_packages_f_u(&text) {
            seen.push(pkg.clone());
            // The package is moved to the `AppEntry`: the flags are computed before.
            let is_sys = sys_set.contains(&pkg);
            let is_dis = dis_set.contains(&pkg);
            // Derived paths: they are computed **before** moving `pkg`.
            let data_dir = format!("/data/user/0/{}", pkg);
            let external_dir = format!("/sdcard/Android/data/{}", pkg);
            let media_dir = format!("/sdcard/Android/media/{}", pkg);
            entries.push(AppEntry {
                package: pkg,
                system: is_sys,
                disabled: is_dis,
                uid,
                apk_path: path,
                apk_paths: Vec::new(),
                data_dir,
                data_bytes: None,
                file_count: None,
                apk_bytes: None,
                external_dir,
                media_dir,
            });
        }
    }
    if entries.is_empty() {
        // Plan B: `pm list packages -U` + `pm path` por paquete.
        let text = run_capture(root, &["pm", "list", "packages", "-u"]).unwrap_or_default();
        for (pkg, uid) in parse_pm_packages_u(&text) {
            seen.push(pkg.clone());
            let apks = apk_paths_of(root, &pkg);
            entries.push(AppEntry {
                package: pkg.clone(),
                system: sys_set.contains(&pkg),
                disabled: dis_set.contains(&pkg),
                uid,
                apk_path: apks.first().cloned().unwrap_or_default(),
                apk_paths: apks,
                data_dir: format!("/data/user/0/{}", pkg),
                data_bytes: None,
                file_count: None,
                apk_bytes: None,
                external_dir: format!("/sdcard/Android/data/{}", pkg),
                media_dir: format!("/sdcard/Android/media/{}", pkg),
            });
        }
    }

    // Filter by package.
    if !opts.packages.is_empty() {
        entries.retain(|e| opts.packages.iter().any(|p| p == &e.package));
    }
    // Disabled filter.
    if !opts.include_disabled {
        entries.retain(|e| !e.disabled);
    }
    // Full APKs only for the requested packages (`pm path` is expensive).
    if !opts.packages.is_empty() {
        for e in entries.iter_mut() {
            e.apk_paths = apk_paths_of(root, &e.package);
            if e.apk_path.is_empty() {
                e.apk_path = e.apk_paths.first().cloned().unwrap_or_default();
            }
        }
    }
    // APK size: measured with `stat` (cheap: one `stat` per APK).
    for e in entries.iter_mut() {
        let mut total = 0u64;
        let mut any = false;
        let paths = if e.apk_paths.is_empty() {
            vec![e.apk_path.clone()]
        } else {
            e.apk_paths.clone()
        };
        for p in paths.iter().filter(|p| !p.is_empty()) {
            let full = join_root(root, Path::new(p));
            if let Ok(md) = fs::metadata(&full) {
                if md.is_file() {
                    total += md.len();
                    any = true;
                }
            }
        }
        if any {
            e.apk_bytes = Some(total);
        }
    }
    // Measurement of the private data.
    if opts.measure {
        for e in entries.iter_mut() {
            let (bytes, files) = measure_dir(root, &e.data_dir, opts.max_depth);
            e.data_bytes = Some(bytes);
            e.file_count = Some(files);
        }
    }
    // Stop.
    if opts.limit > 0 && entries.len() > opts.limit {
        entries.truncate(opts.limit);
    }
    Ok(entries)
}

/// `pm path <pkg>` → lista de APK.
fn apk_paths_of(root: &Path, pkg: &str) -> Vec<String> {
    run_capture(root, &["pm", "path", pkg])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:").map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
        .collect()
}

// / Measures bytes and files of a directory (without writing anything).
fn measure_dir(root: &Path, dir: &str, max_depth: usize) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;
    let mut stack = vec![(PathBuf::from(dir), 0usize)];
    while let Some((path, depth)) = stack.pop() {
        if depth > max_depth {
            continue;
        }
        let full = join_root(root, &path);
        let Ok(rd) = fs::read_dir(&full) else {
            continue;
        };
        for e in rd.flatten() {
            let _p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let rel = format!("{}/{}", path.to_string_lossy(), name);
            if is_dir {
                if REGENERABLE_DIRS.contains(&name.as_str()) {
                    continue;
                }
                stack.push((PathBuf::from(&rel), depth + 1));
            } else {
                if is_regenerable_file(&rel) {
                    continue;
                }
                if let Ok(md) = e.metadata() {
                    bytes += md.len();
                }
                files += 1;
            }
        }
    }
    (bytes, files)
}

// / Joins the device root with an absolute path of the phone.
/// Path of `p` **relative to the `root`** (with `/` as the separator).
///
/// The engine works with a `root` that may not be `/` (tests, and in the
// /future to subtree). The path that is saved in the manifest has to be
// / **relative to the root**, because that is the one that is composed again with
/// `join_root` when writing the file.
pub fn relative_to_root(root: &Path, p: &Path) -> String {
    let rel = p.strip_prefix(root).unwrap_or(p);
    let s = rel.to_string_lossy().trim_start_matches('/').to_string();
    if s.is_empty() {
        p.to_string_lossy().to_string()
    } else {
        s
    }
}

/// Joins `path` (relative to the device) with `root`.
///
/// REAL BUG (measured on 2026-11-22 with the tests): `join_root` with an
/// **absolute** path and a `root` other than `/` produced `root + absolute_path`
// / ⇒ the file was not found ⇒ the engine backed up **0 files** with
/// any root other than `/` (the tests detected it; on the phone, with
/// `root = /`, it worked by luck).
///
/// Now the path **must be relative to the `root`** and the result is checked:
/// if the join goes outside the `root`, the root itself is returned (and the caller
// / drops it because the file does not exist) ⇒ there is no way out of the root.
pub fn join_root(root: &Path, path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    let rel = raw.trim_start_matches('/');
    // Any `..` is rejected (it should not happen: the paths are built by
    // walking the tree, but better check).
    if rel.split('/').any(|c| c == "..") {
        return root.to_path_buf();
    }
    let joined = if root == Path::new("/") {
        Path::new("/").join(rel)
    } else {
        root.join(rel)
    };
    // Containment check: `joined` must start with `root`.
    if root == Path::new("/") {
        joined
    } else {
        match joined.strip_prefix(root) {
            Ok(_) => joined,
            Err(_) => root.to_path_buf(),
        }
    }
}

// ========================================================================= //
// 3. Exclusiones
// ========================================================================= //

// / Is the path regenerable junk (not backed up)?
pub fn is_regenerable(rel: &str) -> bool {
    let rel = rel.replace('\\', "/");
    for part in rel.split('/') {
        if REGENERABLE_DIRS.contains(&part) {
            return true;
        }
    }
    is_regenerable_file(&rel)
}

// / Is the file name regenerable junk?
pub fn is_regenerable_file(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    REGENERABLE_SUFFIXES.iter().any(|s| name.ends_with(s))
}

// / Is the path excluded by the user patterns?
pub fn matches_exclude(rel: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| glob_match(p, rel))
}

// ========================================================================= //
// 4. Anti-freeze (the "government" of the process)
// ========================================================================= //

// / System load read from the device.
pub fn read_loadavg(root: &Path) -> String {
    let p = join_root(root, Path::new("/proc/loadavg"));
    fs::read_to_string(p)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

// / The anti-freeze government of the backup process.
///
// / Rules (all measurable):
///
/// * `nice` + `ionice`: the process **never** competes with the daemon (which runs at
///   `nice 0`). The minimum is 10 ⇒ always below.
/// * `sleep` between batches: the phone disk has time to serve the UI.
/// * **rest if the load spikes**: with `loadavg > load_high` the process
///   waits for it to drop to `load_resume` (with a cap: `max_pause_s`).
#[derive(Debug, Clone, PartialEq)]
pub struct Governor {
    // / Does it apply the limits?
    pub enabled: bool,
    /// `nice` (0-19). The engine **forces** a minimum of 10.
    pub nice: i32,
    /// Clase de `ionice` (1 realtime, 2 best-effort, 3 idle).
    pub ionice_class: u8,
    // / Batch files.
    pub batch_size: usize,
    /// `sleep` between batches (ms).
    pub sleep_ms: u64,
    // / 1-min load from which it remains.
    pub load_high: f64,
    // / 1-min load at which it goes back to work.
    pub load_resume: f64,
    // / Cap of the wait (s) per pause.
    pub max_pause_s: u64,
}

impl Default for Governor {
    fn default() -> Self {
        Governor {
            enabled: true,
            nice: crate::effective_config::u64_de("backups.nice", 15) as i32,
            ionice_class: crate::effective_config::u64_de("backups.ionice_class", 3) as u8,
            batch_size: crate::effective_config::u64_de("backups.batch_size", 64) as usize,
            sleep_ms: crate::effective_config::u64_de("backups.sleep_ms", 120),
            load_high: crate::effective_config::f64_de("backups.load_high", 8.0),
            load_resume: crate::effective_config::f64_de("backups.load_resume", 4.0),
            max_pause_s: crate::effective_config::u64_de("backups.max_pause_s", 300),
        }
    }
}

/// Result of a `tick` of the government.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TickInfo {
    // / Was there a rest because of the load?
    pub paused: bool,
    // / Milliseconds waiting time per load.
    pub pause_ms: u64,
    /// Milliseconds of `sleep` between batches.
    pub sleep_ms: u64,
    // / 1-min load at the moment of the tick.
    pub load1: f64,
    /// Reason of the pause (`carga` or empty).
    pub reason: String,
}

impl Governor {
    /// Applies `nice` + `ionice` to the current process.
    ///
    /// The effective `nice` is `max(nice, 10)`: the backup **never** competes with
    /// the daemon (which runs at `nice 0`).
    pub fn apply(&self) -> String {
        if !self.enabled {
            return "gobierno desactivado (nice/ionice sin tocar)".to_string();
        }
        let nice = self.nice.clamp(0, 19).max(10);
        apply_io_limits(nice, self.ionice_class)
    }

    // / One batch: it sleeps and, if the load is high, it **rests**.
    pub fn tick(&self, loadavg: &str) -> TickInfo {
        self.tick_with(loadavg, || read_loadavg(Path::new("/")))
    }

    // / One batch with an **injected load source** (for the tests).
    pub fn tick_with<F: Fn() -> String>(&self, loadavg: &str, source: F) -> TickInfo {
        let (l1, _l5, _l15) = loadavg_tuple(loadavg);
        let mut info = TickInfo {
            paused: false,
            pause_ms: 0,
            sleep_ms: 0,
            load1: l1,
            reason: String::new(),
        };
        if !self.enabled {
            return info;
        }
        if l1 > self.load_high {
            // Rest: it waits for the load to drop, with a hard cap.
            let mut waited = 0u64;
            let mut cur = l1;
            while cur > self.load_resume && waited < self.max_pause_s * 1000 {
                std::thread::sleep(Duration::from_millis(1000));
                waited += 1000;
                let (c, _, _) = loadavg_tuple(&source());
                cur = c;
            }
            info.paused = true;
            info.pause_ms = waited;
            info.reason = format!(
                "carga {l1:.2} > {} (espera {} s, carga final {cur:.2})",
                self.load_high,
                waited / 1000
            );
        }
        if self.sleep_ms > 0 {
            std::thread::sleep(Duration::from_millis(self.sleep_ms));
            info.sleep_ms = self.sleep_ms;
        }
        info
    }
}

// ========================================================================= //
// 5. Manifest and header
// ========================================================================= //

/// Header of the container (the `container.json` file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContainerHeader {
    /// Magic (`MDAPP1`).
    pub magic: String,
    // / Version of the format.
    pub version: u32,
    // / When it was created (epoch).
    pub created_at: u64,
    // / What produced it.
    pub tool: String,
    /// Cifrador (`aegis256-chunk-v1`).
    pub cipher: String,
    /// Where the key comes from (`passphrase` or `random`).
    pub key_source: String,
    /// KDF parameters.
    pub kdf: KdfParams,
    // / Key-check (hex): it allows verifying the key without decrypting.
    pub key_check: String,
    /// Segment size in bytes.
    pub segment_bytes: u64,
    // / SHA-256 of the canonical manifest.
    pub manifest_sha256: String,
    // / Packages included.
    pub packages: Vec<String>,
    // / Segments of the container.
    pub segments: Vec<SegmentInfo>,
    // / Plaintext bytes (the sum of the segments).
    pub plain_bytes: u64,
    /// Ficheros respaldados.
    pub files: usize,
    /// **Validated** plan that was applied (`None` if there was no plan).
    ///
    // / MEASURED: the LLM proposes and the code validates ⇒ what is saved here is
    // / the **decision**, with the raw proposal inside (audit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Value>,
    // / SHA-256 of the applied plan (it binds it to the header).
    #[serde(default)]
    pub plan_sha256: String,
}

// / A segment that is already closed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SegmentInfo {
    // / Index of the segment (0, 1, 2, …).
    pub index: u32,
    /// Name of the file inside `segments/`.
    pub name: String,
    /// Plaintext bytes.
    pub plain_len: u64,
    // / SHA-256 of the plaintext.
    pub plain_sha256: String,
    // /SHA-256 of the encrypted file.
    pub cipher_sha256: String,
    // /Bytes of the encrypted file on disk.
    pub bytes: u64,
}

// / A closed segment ready to go up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SealedSegment {
    /// Índice.
    pub index: u32,
    // / Local path of the encrypted file.
    pub path: PathBuf,
    /// Metadatos.
    pub info: SegmentInfo,
}

// / Reads the header of a container.
pub fn read_header(dir: &Path) -> Result<ContainerHeader, String> {
    let p = dir.join(CONTAINER_FILE);
    let data =
        fs::read_to_string(&p).map_err(|e| format!("no se puede leer {}: {e}", p.display()))?;
    let h: ContainerHeader = serde_json::from_str(&data)
        .map_err(|e| format!("cabecera inválida en {}: {e}", p.display()))?;
    if h.magic != CONTAINER_MAGIC {
        return Err(format!(
            "no es un contenedor de apps: magic {:?} (se esperaba {:?})",
            h.magic, CONTAINER_MAGIC
        ));
    }
    Ok(h)
}

// / Reads the manifest of a container.
pub fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let p = dir.join(MANIFEST_FILE);
    let data =
        fs::read_to_string(&p).map_err(|e| format!("no se puede leer {}: {e}", p.display()))?;
    serde_json::from_str(&data).map_err(|e| format!("manifiesto inválido en {}: {e}", p.display()))
}

// ========================================================================= //
// 6. Segments: sealing (AEAD) and reading
// ========================================================================= //

// / Seals a chunk of plaintext into an encrypted segment.
///
// / Format of the segment file (32 B header + frame + hash):
///
/// ```text
// /0 8 magic "MDSEG001"
/// 8   1  version (1)
/// 9   1  cipher (1 = aegis256-chunk-v1, 0 = unencrypted)
/// 10  2  flags (u16 LE, reserved)
/// 12  4  segment index (u32 LE)
/// 16  8  plaintext length (u64 LE)
/// 24  4  frame length (u32 LE)
/// 28  4  reserved (u32 LE)
// / 32 .. AEAD frame: [u32 len][nonce 32][ciphertext][tag 32]
// / .. 32 SHA-256 of the plaintext
/// ```
pub fn seal_segment(
    plain: &[u8],
    index: u32,
    cipher: Option<&ChunkCipher>,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(SEGMENT_HEADER_LEN + plain.len() + 128);
    out.extend_from_slice(SEGMENT_MAGIC);
    out.push(SEGMENT_VERSION);
    let (cid, frame) = match cipher {
        Some(c) => (1u8, c.seal_chunk("segment", index as u64, plain)),
        None => (0u8, plain.to_vec()),
    };
    out.push(cid);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&index.to_le_bytes());
    out.extend_from_slice(&(plain.len() as u64).to_le_bytes());
    out.extend_from_slice(&(frame.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&frame);
    out.extend_from_slice(&sha256_raw(plain));
    Ok(out)
}

// / Opens a segment: returns the plaintext and its metadata.
pub fn open_segment(bytes: &[u8], key: Option<&[u8]>) -> Result<(Vec<u8>, SegmentMeta), String> {
    if bytes.len() < SEGMENT_HEADER_LEN {
        return Err("segmento demasiado corto".to_string());
    }
    if &bytes[0..8] != SEGMENT_MAGIC {
        return Err(format!(
            "magic de segmento inválido: {:?}",
            String::from_utf8_lossy(&bytes[0..8])
        ));
    }
    if bytes[8] != SEGMENT_VERSION {
        return Err(format!("versión de segmento no soportada: {}", bytes[8]));
    }
    let cipher_id = bytes[9];
    let index = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let plain_len = u64::from_le_bytes([
        bytes[16], bytes[17], bytes[18], bytes[19], bytes[20], bytes[21], bytes[22], bytes[23],
    ]);
    let frame_len = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]) as usize;
    let frame_start = SEGMENT_HEADER_LEN;
    let frame_end = frame_start
        .checked_add(frame_len)
        .ok_or("longitud de marco desbordada")?;
    if bytes.len() < frame_end + 32 {
        return Err("segmento truncado".to_string());
    }
    let frame = &bytes[frame_start..frame_end];
    let plain_hash = &bytes[frame_end..frame_end + 32];
    let plain = match cipher_id {
        0 => frame.to_vec(),
        1 => {
            let key = key.ok_or("el segmento está cifrado y no se ha dado la clave")?;
            let c = ChunkCipher::new(key, LABEL_SEGMENT_NONCE, LABEL_SEGMENT_AAD)?;
            c.open_chunk("segment", index as u64, frame)?
        }
        other => return Err(format!("cifrador desconocido en el segmento: {other}")),
    };
    if plain.len() as u64 != plain_len {
        return Err(format!(
            "el segmento declara {plain_len} B y entrega {} B",
            plain.len()
        ));
    }
    if sha256_raw(&plain) != plain_hash {
        return Err("el SHA-256 del texto plano no cuadra".to_string());
    }
    Ok((
        plain,
        SegmentMeta {
            index,
            plain_len,
            cipher_id,
            bytes: bytes.len() as u64,
        },
    ))
}

// / Metadata of an open segment.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SegmentMeta {
    /// Índice.
    pub index: u32,
    // / Length of the plaintext.
    pub plain_len: u64,
    // /Encryptor (0 = unencrypted, 1 = AEGIS-256).
    pub cipher_id: u8,
    // /Bytes of the file on disk.
    pub bytes: u64,
}

// / SHA-256 of a buffer (lowercase hex).
pub fn sha256_bytes(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// / SHA-256 buffer (raw bytes, 32 B).
pub fn sha256_raw(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    let out = h.finalize();
    let mut buf = [0u8; 32];
    buf.copy_from_slice(&out);
    buf
}

// ========================================================================= //
// 7. Streaming read of the container (for verify and restore)
// ========================================================================= //

// / Reader that decrypts the segments **one by one** and serves them as a continuous
// /stream (the tar). The peak memory is one segment, not the whole backup.
pub struct SegmentReader {
    segs: Vec<PathBuf>,
    key: Option<Vec<u8>>,
    pos: usize,
    cur: std::io::Cursor<Vec<u8>>,
    bytes_read: u64,
}

impl SegmentReader {
    // / Creates the reader over the list of segments (in order).
    pub fn new(segs: Vec<PathBuf>, key: Option<Vec<u8>>) -> SegmentReader {
        SegmentReader {
            segs,
            key,
            pos: 0,
            cur: std::io::Cursor::new(Vec::new()),
            bytes_read: 0,
        }
    }

    // /Loads the next segment.
    fn next_segment(&mut self) -> Result<bool, String> {
        if self.pos >= self.segs.len() {
            return Ok(false);
        }
        let p = &self.segs[self.pos];
        let raw = fs::read(p).map_err(|e| format!("no se puede leer {}: {e}", p.display()))?;
        let (plain, _meta) = open_segment(&raw, self.key.as_deref())?;
        self.cur = std::io::Cursor::new(plain);
        self.pos += 1;
        Ok(true)
    }
}

impl Read for SegmentReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let n = self.cur.read(buf)?;
            if n > 0 {
                self.bytes_read += n as u64;
                return Ok(n);
            }
            if !self.next_segment().map_err(std::io::Error::other)? {
                return Ok(0);
            }
        }
    }
}

// ========================================================================= //
// 8. Writing the tar (with long names)
// ========================================================================= //

/// Tar header **with long name** (the `prefix` field of ustar).
///
// / MEASURED: the app data has paths of more than 100 bytes ⇒ the
/// `tar_header` of the repo (which truncates at 100) truncates them. Here the
/// `prefix` field (155 B) of the USTAR format is used, which is what the readers read.
pub fn tar_header_long(name: &str, size: u64, mode: u32, mtime: u64) -> [u8; 512] {
    let mut h = [0u8; 512];
    let bytes = name.as_bytes();
    let (prefix, base) = if bytes.len() <= 100 {
        ("", name)
    } else {
        // It is split on a '/' so that `prefix` + '/' + `name` rebuilds the path.
        let mut split = None;
        for (i, b) in bytes.iter().enumerate().rev() {
            if *b == b'/' && i <= 155 && bytes.len() - i - 1 <= 100 {
                split = Some(i);
                break;
            }
        }
        match split {
            Some(i) => (&name[..i], &name[i + 1..]),
            None => ("", &name[bytes.len().saturating_sub(100)..]),
        }
    };
    let nb = base.as_bytes();
    let n = nb.len().min(100);
    h[..n].copy_from_slice(&nb[..n]);
    let pb = prefix.as_bytes();
    let pn = pb.len().min(155);
    h[345..345 + pn].copy_from_slice(&pb[..pn]);
    write_octal(&mut h[100..108], mode as u64, 8);
    write_octal(&mut h[108..116], 0, 8); // uid
    write_octal(&mut h[116..124], 0, 8); // gid
    write_octal(&mut h[124..136], size, 12);
    write_octal(&mut h[136..148], mtime, 12);
    h[148..156].copy_from_slice(b"        ");
    h[156] = b'0'; // regular file
    h[257..262].copy_from_slice(b"ustar");
    h[263..265].copy_from_slice(b"00");
    let mut sum: u32 = 0;
    for b in h.iter() {
        sum += *b as u32;
    }
    let chk = format!("{sum:06o}\0 ");
    h[148..156].copy_from_slice(chk.as_bytes());
    h
}

fn write_octal(buf: &mut [u8], value: u64, width: usize) {
    let s = format!("{value:0width$o}", width = width - 1);
    let bytes = s.as_bytes();
    let n = bytes.len().min(width - 1);
    buf[..n].copy_from_slice(&bytes[bytes.len() - n..]);
    buf[width - 1] = 0;
}

// / Fill bytes of a tar entry.
pub fn tar_pad(size: u64) -> usize {
    ((512 - (size % 512)) % 512) as usize
}

// ========================================================================= //
// 9. The producer: `create`
// ========================================================================= //

/// Opciones de `create`.
#[derive(Debug, Clone, PartialEq)]
pub struct CreateOptions {
    // /Root of the device.
    pub root: PathBuf,
    // / Directory of the container to create.
    pub out: PathBuf,
    // / Packages to back up (empty = all of them).
    pub packages: Vec<String>,
    /// Segment size.
    pub segment_bytes: u64,
    // / Password (optional): the master key is derived from it.
    pub passphrase: Option<String>,
    /// Where to write the `0600` key file.
    pub key_out: Option<PathBuf>,
    // / Does it include the APK?
    pub include_apk: bool,
    // / Does it include the private data?
    pub include_data: bool,
    /// Does it include `/sdcard/Android/data/<pkg>`?
    pub include_external: bool,
    /// Does it include `/sdcard/Android/media/<pkg>`?
    pub include_media: bool,
    /// **Explicit door**: it authorizes touching `Android/media` and
    /// `Android/data`. Without it (the default) they are **not touched**, because the
    // / framework is using them while the apps are running.
    ///
    /// The CSC (`/data/misc/keystore`, `keychain`, `credstore`, `knoxcore`,
    /// `fabric_crypto`) is forbidden **always**: there is no door.
    pub allow_live_framework: bool,
    // / Extra patterns to exclude (globs).
    pub exclude_patterns: Vec<String>,
    // / **Validated** plan (proposed by the LLM, validated by the code).
    ///
    // / If it comes, **the plan rules**: its packages, its exclusions and its
    // /flags. The model is never applied without being validated.
    pub plan: Option<crate::backup_plan::PlanDecision>,
    // / Simulation (writes nothing)?
    pub dry_run: bool,
    // / Anti-freeze government.
    pub gov: Governor,
}

impl Default for CreateOptions {
    fn default() -> Self {
        CreateOptions {
            root: PathBuf::from("/"),
            out: PathBuf::from("/data/local/tmp/megadaemon/backup"),
            packages: Vec::new(),
            segment_bytes: segment_bytes(),
            passphrase: None,
            key_out: None,
            include_apk: true,
            include_data: true,
            include_external: false,
            include_media: false,
            allow_live_framework: false,
            exclude_patterns: Vec::new(),
            plan: None,
            dry_run: false,
            gov: Governor::default(),
        }
    }
}

/// Informe de `create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateReport {
    // / Path of the container.
    pub container: String,
    // / Packages included.
    pub packages: Vec<String>,
    /// Ficheros respaldados.
    pub files: usize,
    /// Plaintext bytes.
    pub bytes: u64,
    /// Segmentos producidos.
    pub segments: usize,
    // / SHA-256 of the manifest.
    pub manifest_sha256: String,
    // / Excluded files (regenerable or patterns).
    pub excluded_files: u64,
    /// Bytes excluidos.
    pub excluded_bytes: u64,
    /// Is it a simulation?
    pub dry_run: bool,
    // / System load before.
    pub loadavg_before: String,
    // / System load after.
    pub loadavg_after: String,
    // / Milliseconds of wait due to the system load.
    pub paused_ms: u64,
    /// Milliseconds of `sleep` between batches.
    pub slept_ms: u64,
    /// Milisegundos totales.
    pub elapsed_ms: u64,
    // / Notes of the I/O limits.
    pub io_limits: String,
    // / Segments delivered to the consumer (pipelining).
    pub handed_off: usize,
    // /Bytes read from the device.
    pub read_bytes: u64,
    // / Useful MiB/s of reading (not counting the load pauses nor the
    /// `sleep` between batches): it is the real speed of the phone disk.
    pub read_mib_per_s: f64,
    // / Files **forbidden** by policy (CSC, Android/media, Android/data).
    pub forbidden_files: u64,
    /// Bytes forbidden by policy.
    pub forbidden_bytes: u64,
    /// **Validated** plan that was applied (`None` if there was no plan).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Value>,
    // / SHA-256 of the applied plan.
    #[serde(default)]
    pub plan_sha256: String,
}

// / The consumer of the segments (the other half of the pipelining).
///
/// `create` **hands over** each segment as soon as it is closed; the consumer
// / you decide what to do with it (upload it to Drive, store it, …).
pub trait SegmentSink: Send {
    // / Receives a segment that is already closed (encrypted and sealed).
    fn submit(&mut self, seg: &SealedSegment) -> Result<(), String>;
    // / Called upon completion (to upload manifest and header).
    fn finish(&mut self, header: &ContainerHeader, manifest: &Manifest) -> Result<(), String>;
}

/// Null consumer (only for `create` without upload).
pub struct NullSink;

impl SegmentSink for NullSink {
    fn submit(&mut self, _seg: &SealedSegment) -> Result<(), String> {
        Ok(())
    }
    fn finish(&mut self, _header: &ContainerHeader, _manifest: &Manifest) -> Result<(), String> {
        Ok(())
    }
}

// / A source of files to backup.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceFile {
    // / Path on the device.
    pub device_path: String,
    /// Path inside the container (relative, with `/`).
    pub inside: String,
    // / Package to which it belongs.
    pub package: String,
    /// Origen (`apk`, `data`, `external`, `media`).
    pub source: String,
}

// / Builds the list of files to back up for a set of packages.
#[allow(clippy::too_many_arguments)]
pub fn collect_sources(
    root: &Path,
    packages: &[String],
    include_apk: bool,
    include_data: bool,
    include_external: bool,
    include_media: bool,
    allow_live_framework: bool,
    exclude_patterns: &[String],
) -> Result<(Vec<SourceFile>, u64, u64, u64, u64), String> {
    let inv = InventoryOptions {
        root: root.to_path_buf(),
        packages: packages.to_vec(),
        measure: false,
        ..Default::default()
    };
    let apps = inventory(&inv)?;
    let mut out: Vec<SourceFile> = Vec::new();
    let mut excl_files = 0u64;
    let mut excl_bytes = 0u64;
    // Forbidden by policy (CSC) and skipped by door (media/data).
    let mut forbid_files = 0u64;
    let mut forbid_bytes = 0u64;
    for app in &apps {
        let mut roots: Vec<(String, String)> = Vec::new();
        if include_data {
            roots.push((app.data_dir.clone(), "data".to_string()));
        }
        // `Android/data` and `Android/media` are **not** touched without the explicit
        // door: with the framework in use it is a race against the app
        // that is using them.
        if include_external && allow_live_framework {
            roots.push((app.external_dir.clone(), "external".to_string()));
        }
        if include_media && allow_live_framework {
            roots.push((app.media_dir.clone(), "media".to_string()));
        }
        for (base, source) in roots {
            let full = join_root(root, Path::new(&base));
            if !full.is_dir() {
                continue;
            }
            let mut stack = vec![(full, base.clone(), 0usize)];
            while let Some((dir, rel_base, depth)) = stack.pop() {
                if depth > 24 {
                    continue;
                }
                let Ok(rd) = fs::read_dir(&dir) else {
                    continue;
                };
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    let p = e.path();
                    let rel = format!("{rel_base}/{name}");
                    let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    if is_dir {
                        if is_regenerable(&rel) {
                            continue;
                        }
                        // CSC: forbidden always. media/data: only with the door.
                        if is_forbidden_path(&rel)
                            || (is_live_only_path(&rel) && !allow_live_framework)
                        {
                            forbid_files += 1;
                            continue;
                        }
                        stack.push((p, rel, depth + 1));
                    } else {
                        if is_forbidden_path(&rel)
                            || (is_live_only_path(&rel) && !allow_live_framework)
                        {
                            // Forbidden: it is counted apart (neither regenerable nor
                            // excluded by pattern: it is a policy decision).
                            forbid_files += 1;
                            if let Ok(md) = e.metadata() {
                                forbid_bytes += md.len();
                            }
                            continue;
                        }
                        if is_regenerable(&rel) || matches_exclude(&rel, exclude_patterns) {
                            excl_files += 1;
                            if let Ok(md) = e.metadata() {
                                excl_bytes += md.len();
                            }
                            continue;
                        }
                        out.push(SourceFile {
                            // Path **relative to the root** (not absolute): it is what
                            // `join_root` expects (see the note about
                            // `join_root`: with an absolute path and a root
                            // other than `/` the engine found nothing).
                            device_path: relative_to_root(root, &p),
                            // The path INSIDE the container is **relative**
                            // (like the one of the APK): without the leading `/`.
                            //
                            // REAL BUG (measured on 2026-11-22 on the phone): before,
                            // the data was saved with the ABSOLUTE path of the
                            // device (`/data/user/0/<pkg>/...`) and the APKs
                            // with the relative one (`data/app/...`) ⇒ the `restore`
                            // (which validates with `safe_relative_path`) rejected
                            // the data with "absolute path not allowed" and the
                            // backup could not be restored.
                            inside: rel.trim_start_matches('/').to_string(),
                            package: app.package.clone(),
                            source: source.clone(),
                        });
                    }
                }
            }
        }
        if include_apk {
            let apks = if app.apk_paths.is_empty() {
                vec![app.apk_path.clone()]
            } else {
                app.apk_paths.clone()
            };
            for apk in apks {
                if apk.is_empty() {
                    continue;
                }
                let full = join_root(root, Path::new(&apk));
                if !full.is_file() {
                    continue;
                }
                // The path inside the container is device style:
                // `data/app/...` ⇒ the restore knows where it goes.
                let inside = apk.trim_start_matches('/').to_string();
                if is_forbidden_path(&inside)
                    || (is_live_only_path(&inside) && !allow_live_framework)
                {
                    forbid_files += 1;
                    continue;
                }
                if matches_exclude(&inside, exclude_patterns) {
                    excl_files += 1;
                    continue;
                }
                out.push(SourceFile {
                    // Relative to the root (same as the data): if it were
                    // absolute, `join_root` would compose it badly with a root
                    // other than `/` ⇒ the APK would not be backed up.
                    device_path: relative_to_root(root, &full),
                    inside,
                    package: app.package.clone(),
                    source: "apk".to_string(),
                });
            }
        }
    }
    // Stable order: per package and per route ⇒ reproducible manifest.
    out.sort_by(|a, b| a.package.cmp(&b.package).then(a.inside.cmp(&b.inside)));
    Ok((out, excl_files, excl_bytes, forbid_files, forbid_bytes))
}

// / State of the resume journal.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Journal {
    /// Segments already sealed: (index, lengths, manifest entries).
    segments: Vec<JournalSegment>,
    // / Progress of the segment in progress.
    partial: Option<JournalPartial>,
}

// / Registration of a sealed segment.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct JournalSegment {
    index: u32,
    name: String,
    plain_len: u64,
    plain_sha256: String,
    cipher_sha256: String,
    bytes: u64,
    entries: Vec<ManifestEntry>,
}

// / Progress inside the segment in progress.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct JournalPartial {
    index: u32,
    plain_len: u64,
    entries: Vec<ManifestEntry>,
}

// / Reads the journal (drops the half-written lines).
fn read_journal(dir: &Path) -> Journal {
    let mut j = Journal::default();
    let p = dir.join(JOURNAL_FILE);
    let Ok(text) = fs::read_to_string(&p) else {
        return j;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue; // half-written line: it is dropped
        };
        match v.get("kind").and_then(|k| k.as_str()) {
            Some("seg") => {
                if let Ok(s) = serde_json::from_value::<JournalSegment>(v.clone()) {
                    j.segments.push(s);
                    j.partial = None;
                }
            }
            Some("part") => {
                if let Ok(p) = serde_json::from_value::<JournalPartial>(v.clone()) {
                    j.partial = Some(p);
                }
            }
            _ => {}
        }
    }
    j
}

// / Appends a line to the journal (and flushes it to disk: it is a journal, not a log).
fn append_journal(dir: &Path, value: &Value) -> Result<(), String> {
    use std::io::Write as _;
    let p = dir.join(JOURNAL_FILE);
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&p)
        .map_err(|e| format!("no se puede abrir {}: {e}", p.display()))?;
    let mut line = serde_json::to_string(value).unwrap_or_default();
    line.push('\n');
    f.write_all(line.as_bytes())
        .map_err(|e| format!("no se puede escribir {}: {e}", p.display()))?;
    f.sync_data().ok();
    Ok(())
}

// /Creates the container. **Resumable**: if the journal exists, it continues.
pub fn create(opts: &CreateOptions, sink: &mut dyn SegmentSink) -> Result<CreateReport, String> {
    let t0 = Instant::now();
    let load_before = read_loadavg(&opts.root);
    let io_limits = opts.gov.apply();

    let seg_bytes = opts.segment_bytes.clamp(
        crate::effective_config::u64_de("backups.min_segment_bytes", DRIVE_CHUNK_MIN),
        crate::effective_config::u64_de("backups.max_segment_bytes", MAX_SEGMENT_BYTES),
    );
    let segs_dir = opts.out.join(SEGMENTS_DIR);
    if !opts.dry_run {
        fs::create_dir_all(&segs_dir)
            .map_err(|e| format!("no se puede crear {}: {e}", segs_dir.display()))?;
    }

    // 1) Keys.
    let (master, kdf, key_check, key_source) = build_master_key(opts)?;
    // The key is written BEFORE sealing any segment: if the creation
    // fails halfway (a network cut), the key file has to be
    // already on disk so that the RESUMPTION reuses the SAME key and the
    // previous segments can be opened.
    // MEASURED (2026-11-23): the key was written at the end => after a cut there
    // was no file => the resumption generated another key => the resumed
    // container came out corrupted.
    if let Some(p) = opts.key_out.as_ref() {
        write_key_file(p, &master, &kdf, &key_check, &key_source)?;
    }
    let cipher = Some(ChunkCipher::new(
        &master,
        LABEL_SEGMENT_NONCE,
        LABEL_SEGMENT_AAD,
    )?);

    // 2) Sources.
    //
    // If there is a **validated** plan, the plan rules: its packages, its
    // exclusions and its flags (which already passed the code filter).
    // The LLM does not decide: it only proposes.
    let (eff_packages, eff_excludes, eff_media, eff_external) = match &opts.plan {
        Some(p) => {
            let pkgs = if opts.packages.is_empty() {
                p.packages.clone()
            } else {
                opts.packages.clone()
            };
            let mut ex = p.exclude_patterns.clone();
            for e in opts.exclude_patterns.iter() {
                if !ex.contains(e) {
                    ex.push(e.clone());
                }
            }
            (
                pkgs,
                ex,
                p.include_media && opts.include_media,
                p.include_external && opts.include_external,
            )
        }
        None => (
            opts.packages.clone(),
            opts.exclude_patterns.clone(),
            opts.include_media,
            opts.include_external,
        ),
    };
    let (sources, excl_files, excl_bytes, forbid_files, forbid_bytes) = collect_sources(
        &opts.root,
        &eff_packages,
        opts.include_apk,
        opts.include_data,
        eff_external,
        eff_media,
        opts.allow_live_framework,
        &eff_excludes,
    )?;

    // 3) Resumption.
    let journal = read_journal(&opts.out);
    let mut entries: Vec<ManifestEntry> = Vec::new();
    let mut seg_infos: Vec<SegmentInfo> = Vec::new();
    let mut skipped: BTreeMap<String, ()> = BTreeMap::new();
    for s in &journal.segments {
        // If the segment is no longer on disk (e.g. it was deleted after being
        // uploaded), it is **not** taken for good: its files are collected again.
        let sp = opts.out.join(SEGMENTS_DIR).join(&s.name);
        if !sp.exists() {
            continue;
        }
        for e in &s.entries {
            skipped.insert(e.path.clone(), ());
            entries.push(e.clone());
        }
        seg_infos.push(SegmentInfo {
            index: s.index,
            name: s.name.clone(),
            plain_len: s.plain_len,
            plain_sha256: s.plain_sha256.clone(),
            cipher_sha256: s.cipher_sha256.clone(),
            bytes: s.bytes,
        });
    }
    // Next index to write: the one after the last sealed segment, or
    // the one of the half-written segment (if there is one).
    let mut resumed_from = seg_infos.len();
    let mut resumed_partial: Option<(u32, u64, Vec<ManifestEntry>)> = None;
    if let Some(p) = &journal.partial {
        let pp = opts
            .out
            .join(SEGMENTS_DIR)
            .join(format!("seg-{:05}.plain", p.index));
        if pp.exists() {
            for e in &p.entries {
                skipped.insert(e.path.clone(), ());
                entries.push(e.clone());
            }
            resumed_from = p.index as usize;
            resumed_partial = Some((p.index, p.plain_len, p.entries.clone()));
        }
    }

    // 4) Writing the tar in segments.
    let mut writer = SegmentWriter::new(
        &opts.out,
        seg_bytes,
        cipher.as_ref(),
        resumed_from,
        resumed_partial,
        opts.dry_run,
        &mut seg_infos,
        sink,
    )?;

    let mut paused_ms = 0u64;
    let mut slept_ms = 0u64;
    let mut batch = 0usize;
    let mut packages: Vec<String> = Vec::new();
    for src in &sources {
        if !packages.contains(&src.package) {
            packages.push(src.package.clone());
        }
        if skipped.contains_key(&src.inside) {
            continue;
        }
        // `device_path` is the path RELATIVE to the root (MEASURED 2026-11-30: it is
        // built by `collect_sources` with `relative_to_root`), so it has to be
        // recomposed with `join_root`.
        //
        // MEASURED (2026-11-23, the bug that this fixes): the previous version
        // prefixed the root to a path that was already absolute => DOUBLE path
        // ('<root>/<root>/data/...') => the file did not exist => the
        // container was created EMPTY ('files backed up: 0' in all the
        // backup tests and in the real Drive containers, 0 B).
        // MEASURED (2026-11-30, the LATENT bug that this fixes): with a root
        // other than '/', `join_root` composed it badly => 0 files backed up.
        let full = join_root(&opts.root, Path::new(&src.device_path));
        let md = match fs::symlink_metadata(&full) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if !md.is_file() {
            continue;
        }
        let (size, mtime, mode) = (
            md.len(),
            md.modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0),
            backup_crypto::unix_mode(&md),
        );
        let sha = match writer.add_file(
            &src.inside,
            &src.package,
            &src.source,
            &full,
            size,
            mtime,
            mode,
        ) {
            Ok(sha) => sha,
            Err(e) => {
                // A file that disappears or changes while it is copied is skipped
                // (and noted): it does not bring the whole backup down.
                eprintln!("[md-backup] se salta {}: {e}", src.inside);
                continue;
            }
        };
        entries.push(ManifestEntry {
            path: src.inside.clone(),
            package: src.package.clone(),
            source: src.source.clone(),
            size,
            sha256: sha,
            mtime,
            mode,
        });
        batch += 1;
        if batch.is_multiple_of(opts.gov.batch_size.max(1)) {
            let tick = opts.gov.tick(&read_loadavg(&opts.root));
            paused_ms += tick.pause_ms;
            slept_ms += tick.sleep_ms;
        }
    }
    // End of the tar: two null blocks.
    writer.finish()?;

    // 5) Manifest and header.
    let mut manifest = Manifest {
        version: 1,
        tool: format!("md-backup/{}", env!("CARGO_PKG_VERSION")),
        created_at: now_epoch(),
        entries: entries.clone(),
        total_bytes: entries.iter().map(|e| e.size).sum(),
    };
    manifest.sort();
    let manifest_sha = manifest.hash();
    // The validated plan (if there is one) is **recorded**: the raw proposal
    // of the LLM and the decision of the code, with its rejections.
    let plan_value = opts.plan.as_ref().map(|p| {
        json!({
            "summary": p.summary(),
            "decision": p,
            "proposal_raw": p.proposal.raw,
        })
    });
    let plan_sha = opts.plan.as_ref().map(|p| p.hash()).unwrap_or_default();
    let header = ContainerHeader {
        magic: CONTAINER_MAGIC.to_string(),
        version: CONTAINER_VERSION,
        created_at: now_epoch(),
        tool: format!("md-backup/{}", env!("CARGO_PKG_VERSION")),
        cipher: "aegis256-chunk-v1".to_string(),
        key_source: key_source.clone(),
        kdf: kdf.clone(),
        key_check: key_check.clone(),
        segment_bytes: seg_bytes,
        manifest_sha256: manifest_sha.clone(),
        packages: packages.clone(),
        segments: seg_infos.clone(),
        plain_bytes: seg_infos.iter().map(|s| s.plain_len).sum(),
        files: manifest.entries.len(),
        plan: plan_value.clone(),
        plan_sha256: plan_sha.clone(),
    };

    if !opts.dry_run {
        fs::write(
            opts.out.join(MANIFEST_FILE),
            serde_json::to_vec_pretty(&manifest).unwrap_or_default(),
        )
        .map_err(|e| format!("no se puede escribir el manifiesto: {e}"))?;
        fs::write(
            opts.out.join(CONTAINER_FILE),
            serde_json::to_vec_pretty(&header).unwrap_or_default(),
        )
        .map_err(|e| format!("no se puede escribir la cabecera: {e}"))?;
        // The applied plan ends up **in the container**: what the AI ​​proposed, what
        // was accepted and what was rejected.
        if let (Some(pv), Some(p)) = (plan_value.as_ref(), opts.plan.as_ref()) {
            fs::write(
                opts.out.join(crate::backup_plan::PLAN_FILE),
                serde_json::to_vec_pretty(&pv).unwrap_or_default(),
            )
            .map_err(|e| format!("no se puede escribir el plan: {e}"))?;
            let _ = p;
        }
    }
    sink.finish(&header, &manifest)?;

    Ok(CreateReport {
        container: opts.out.to_string_lossy().to_string(),
        packages,
        files: manifest.entries.len(),
        bytes: manifest.total_bytes,
        segments: seg_infos.len(),
        manifest_sha256: manifest_sha,
        excluded_files: excl_files,
        excluded_bytes: excl_bytes,
        dry_run: opts.dry_run,
        loadavg_before: load_before,
        loadavg_after: read_loadavg(&opts.root),
        paused_ms,
        slept_ms,
        elapsed_ms: t0.elapsed().as_millis() as u64,
        io_limits,
        handed_off: seg_infos.len(),
        read_bytes: manifest.total_bytes,
        read_mib_per_s: {
            let busy = (t0.elapsed().as_millis() as u64)
                .saturating_sub(paused_ms)
                .saturating_sub(slept_ms)
                .max(1);
            mib_per_s(manifest.total_bytes, busy)
        },
        forbidden_files: forbid_files,
        forbidden_bytes: forbid_bytes,
        plan: plan_value,
        plan_sha256: plan_sha,
    })
}

// / Random bytes from the CSPRNG (it reuses the one of the inventory module).
fn backup_inventory_random(n: usize) -> Result<Vec<u8>, String> {
    crate::backup_io::random_bytes(n)
}

// / Current epoch.
pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// / Builds the master key (and its key-check) according to the options.
///
// /* With a password: it is derived with **Argon2id** (the parameters of the repo).
// /*Without a password: **random** key from the CSPRNG (whatever it is, it is saved in
///   the `0600` key file; never in the repo nor in the container).
fn build_master_key(opts: &CreateOptions) -> Result<(Vec<u8>, KdfParams, String, String), String> {
    // RESUMPTION: if the key file already exists, it is REUSED (same salt,
    // same master key).  If a new one were generated, the segments already
    // sealed with the previous one could NOT be opened => the resumed
    // container would come out corrupted ("the tag does not match").
    // MEASURED (2026-11-23): the engine generated a new salt and key on every
    // pass, and the verify after summarizing failed.
    if let Some(path) = &opts.key_out {
        if path.exists() {
            if let Ok(data) = fs::read_to_string(path) {
                if let Ok(obj) = serde_json::from_str::<Value>(&data) {
                    let hexkey = obj.get("master_key_hex").and_then(|v| v.as_str());
                    let kdf_json = obj.get("kdf").cloned();
                    if let (Some(hexkey), Some(kdf_json)) = (hexkey, kdf_json) {
                        if let Ok(master) = backup_crypto::unhex(hexkey) {
                            if let Ok(kdf) = serde_json::from_value::<KdfParams>(kdf_json) {
                                let kc = obj
                                    .get("key_check")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let src = obj
                                    .get("key_source")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("reanudada")
                                    .to_string();
                                return Ok((master, kdf, kc, src));
                            }
                        }
                    }
                }
            }
        }
    }
    let mut kdf = KdfParams::default_params();
    kdf.salt = backup_inventory_random(kdf.salt.len().max(16))?;
    match &opts.passphrase {
        Some(pass) => {
            let key = kdf.derive_key(pass)?;
            let kc = backup_crypto::key_check(&key, LABEL_SEGMENT_NONCE, 1);
            Ok((key, kdf, backup_crypto::hex(&kc), "passphrase".to_string()))
        }
        None => {
            let key = backup_inventory_random(AEGIS_KEY_LEN)?;
            let kc = backup_crypto::key_check(&key, LABEL_SEGMENT_NONCE, 1);
            Ok((key, kdf, backup_crypto::hex(&kc), "random".to_string()))
        }
    }
}

/// Writes the key file with `0600` permissions.
///
// / It contains the **master key** in hexadecimal: it is as sensitive as the
// / password, hence it lives outside the repo and outside the container (the
// /container is uploaded to Drive; the key file is not).
fn write_key_file(
    path: &Path,
    master: &[u8],
    kdf: &KdfParams,
    key_check: &str,
    source: &str,
) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let obj = json!({
        "cipher": "aegis256-chunk-v1",
        "kdf": kdf,
        "key_check": key_check,
        "key_source": source,
        "master_key_hex": backup_crypto::hex(master),
    });
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("no se puede crear {}: {e}", parent.display()))?;
    }
    fs::write(path, serde_json::to_vec_pretty(&obj).unwrap_or_default())
        .map_err(|e| format!("no se puede escribir {}: {e}", path.display()))?;
    let mut perms = fs::metadata(path)
        .map_err(|e| format!("no se puede ver {}: {e}", path.display()))?
        .permissions();
    perms.set_mode(0o600);
    fs::set_permissions(path, perms)
        .map_err(|e| format!("no se puede poner 0600 a {}: {e}", path.display()))?;
    Ok(())
}

/// Reads the key file (`0600`) and returns the master key.
pub fn read_key_file(path: &Path) -> Result<Vec<u8>, String> {
    use std::os::unix::fs::PermissionsExt;
    let md = fs::metadata(path).map_err(|e| format!("no se puede ver {}: {e}", path.display()))?;
    let mode = md.permissions().mode() & 0o777;
    if mode & 0o077 != 0 {
        return Err(format!(
            "{} tiene permisos {mode:o}: el fichero de claves debe ser 0600",
            path.display()
        ));
    }
    let data = fs::read_to_string(path)
        .map_err(|e| format!("no se puede leer {}: {e}", path.display()))?;
    let v: Value =
        serde_json::from_str(&data).map_err(|e| format!("fichero de claves inválido: {e}"))?;
    let hexkey = v
        .get("master_key_hex")
        .and_then(|k| k.as_str())
        .ok_or("el fichero de claves no trae 'master_key_hex'")?;
    backup_crypto::unhex(hexkey)
}

// / The segment writer: it rotates the tar, seals and hands over.
struct SegmentWriter<'a> {
    out: PathBuf,
    seg_bytes: u64,
    cipher: Option<&'a ChunkCipher>,
    index: u32,
    plain: Option<File>,
    plain_len: u64,
    dry_run: bool,
    seg_infos: &'a mut Vec<SegmentInfo>,
    sink: &'a mut dyn SegmentSink,
    handed: usize,
    batch: usize,
    pending_entries: Vec<ManifestEntry>,
}

impl<'a> SegmentWriter<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        out: &Path,
        seg_bytes: u64,
        cipher: Option<&'a ChunkCipher>,
        resumed_from: usize,
        resumed_partial: Option<(u32, u64, Vec<ManifestEntry>)>,
        dry_run: bool,
        seg_infos: &'a mut Vec<SegmentInfo>,
        sink: &'a mut dyn SegmentSink,
    ) -> Result<SegmentWriter<'a>, String> {
        let mut w = SegmentWriter {
            out: out.to_path_buf(),
            seg_bytes,
            cipher,
            index: resumed_from as u32,
            plain: None,
            plain_len: 0,
            dry_run,
            seg_infos,
            sink,
            handed: 0,
            batch: 0,
            pending_entries: Vec::new(),
        };
        // Resumption: it picks up the half-written segment (truncating the .plain to
        // what the journal says is already written).
        if let Some((index, keep, entries)) = resumed_partial {
            let name = format!("seg-{:05}.plain", index);
            let p = w.out.join(SEGMENTS_DIR).join(&name);
            if p.exists() {
                let f = fs::OpenOptions::new()
                    .write(true)
                    .open(&p)
                    .map_err(|e| format!("no se puede abrir {}: {e}", p.display()))?;
                f.set_len(keep)
                    .map_err(|e| format!("no se puede truncar {}: {e}", p.display()))?;
                w.plain = Some(f);
                w.plain_len = keep;
                // The files already copied in this segment count as
                // copied: otherwise they would be duplicated on the second summary.
                w.pending_entries = entries;
            }
        }
        Ok(w)
    }

    fn plain_path(&self) -> PathBuf {
        self.out
            .join(SEGMENTS_DIR)
            .join(format!("seg-{:05}.plain", self.index))
    }

    // / Adds a file to the tar in progress; returns its SHA-256.
    fn add_file(
        &mut self,
        inside: &str,
        package: &str,
        source: &str,
        full: &Path,
        size: u64,
        mtime: u64,
        mode: u32,
    ) -> Result<String, String> {
        // Tar header (with long name).
        let header = tar_header_long(inside, size, mode | 0o400, mtime);
        let mut h = Sha256::new();
        let mut f =
            File::open(full).map_err(|e| format!("no se puede abrir {}: {e}", full.display()))?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut total = 0u64;
        if !self.dry_run {
            if self.plain.is_none() {
                let p = self.plain_path();
                let f = File::create(&p)
                    .map_err(|e| format!("no se puede crear {}: {e}", p.display()))?;
                self.plain = Some(f);
                self.plain_len = 0;
                self.pending_entries.clear();
            }
            let w = self.plain.as_mut().unwrap();
            w.write_all(&header)
                .map_err(|e| format!("no se puede escribir el tar: {e}"))?;
        }
        loop {
            let n = f
                .read(&mut buf)
                .map_err(|e| format!("no se puede leer {}: {e}", full.display()))?;
            if n == 0 {
                break;
            }
            if !self.dry_run {
                let w = self.plain.as_mut().unwrap();
                w.write_all(&buf[..n])
                    .map_err(|e| format!("no se puede escribir el tar: {e}"))?;
            }
            h.update(&buf[..n]);
            total += n as u64;
        }
        if total != size {
            return Err(format!(
                "el fichero cambió mientras se copiaba (se esperaban {size} B, se leyeron {total})"
            ));
        }
        let pad = tar_pad(size);
        if pad > 0 && !self.dry_run {
            let w = self.plain.as_mut().unwrap();
            w.write_all(&vec![0u8; pad])
                .map_err(|e| format!("no se puede escribir el relleno: {e}"))?;
        }
        self.plain_len += 512 + size + pad as u64;
        let sha = h
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        self.pending_entries.push(ManifestEntry {
            path: inside.to_string(),
            package: package.to_string(),
            source: source.to_string(),
            size,
            sha256: sha.clone(),
            mtime,
            mode,
        });
        // Is it time to rotate?
        if self.plain_len >= self.seg_bytes {
            self.rotate()?;
        }
        Ok(sha)
    }

    // / Seals the segment in progress and hands it to the consumer.
    fn rotate(&mut self) -> Result<(), String> {
        if self.dry_run {
            // Simulation: nothing is written, but it is counted as if the
            // segment existed (so that the plan can be measured).
            self.plain_len = 0;
            self.pending_entries.clear();
            self.index += 1;
            return Ok(());
        }
        let Some(_) = self.plain.take() else {
            return Ok(());
        };
        let plain_path = self.plain_path();
        let plain = fs::read(&plain_path)
            .map_err(|e| format!("no se puede leer {}: {e}", plain_path.display()))?;
        let sealed = seal_segment(&plain, self.index, self.cipher)?;
        let name = format!("seg-{:05}.mds", self.index);
        let final_path = self.out.join(SEGMENTS_DIR).join(&name);
        fs::write(&final_path, &sealed)
            .map_err(|e| format!("no se puede escribir {}: {e}", final_path.display()))?;
        let plain_sha = sha256_bytes(&plain);
        let cipher_sha = sha256_bytes(&sealed);
        let info = SegmentInfo {
            index: self.index,
            name: name.clone(),
            plain_len: plain.len() as u64,
            plain_sha256: plain_sha,
            cipher_sha256: cipher_sha.clone(),
            bytes: sealed.len() as u64,
        };
        // Journal: the segment is confirmed.
        let jseg = JournalSegment {
            index: self.index,
            name: name.clone(),
            plain_len: info.plain_len,
            plain_sha256: info.plain_sha256.clone(),
            cipher_sha256: cipher_sha,
            bytes: info.bytes,
            entries: self.pending_entries.clone(),
        };
        append_journal(
            &self.out,
            &json!({
                "kind": "seg",
                "index": jseg.index,
                "name": jseg.name,
                "plain_len": jseg.plain_len,
                "plain_sha256": jseg.plain_sha256,
                "cipher_sha256": jseg.cipher_sha256,
                "bytes": jseg.bytes,
                "entries": jseg.entries,
            }),
        )?;
        self.pending_entries.clear();
        // The .plain is no longer needed: space is the scarce resource.
        let _ = fs::remove_file(&plain_path);
        self.seg_infos.push(info.clone());
        // **Handover**: the consumer can upload it while we keep collecting.
        let seg = SealedSegment {
            index: self.index,
            path: final_path,
            info,
        };
        self.sink.submit(&seg)?;
        self.handed += 1;
        self.index += 1;
        Ok(())
    }

    // / Closes the tar (two null blocks) and signals the last segment.
    fn finish(&mut self) -> Result<(), String> {
        if self.plain.is_none() {
            // With no file in progress: the empty segment is created so that the
            // container is always valid.
            //
            // REAL BUG (measured on 2026-11-22 on the phone): the `File` was
            // created and **dropped** without being saved in `self.plain` ⇒ the
            // `unwrap()` below **panicked** when the last file had
            // just rotated the segment (the normal case: the panic brought down
            // the whole backup and the already uploaded segments were lost).
            let p = self.plain_path();
            let f =
                File::create(&p).map_err(|e| format!("no se puede crear {}: {e}", p.display()))?;
            self.plain = Some(f);
            self.plain_len = 0;
        }
        {
            let w = self
                .plain
                .as_mut()
                .ok_or("el segmento en curso se perdió")?;
            w.write_all(&[0u8; 1024])
                .map_err(|e| format!("no se puede escribir el fin del tar: {e}"))?;
            w.flush().ok();
        }
        self.plain_len += 1024;
        self.rotate()?;
        Ok(())
    }
}

// ========================================================================= //
// 10. Verification
// ========================================================================= //

/// Informe de `verify`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifyReport {
    /// Does everything match?
    pub ok: bool,
    /// Segmentos verificados.
    pub segments: usize,
    // / Manifest entries that were checked.
    pub entries: usize,
    /// Bytes verificados.
    pub bytes: u64,
    // / Does the container manifest match its hash?
    pub manifest_ok: bool,
    // / Entries whose SHA-256 **does not** match.
    pub mismatches: Vec<String>,
    // / Entries that are in the manifest but not in the container.
    pub missing: Vec<String>,
    // / Entries that are in the container but not in the manifest.
    pub extra: Vec<String>,
    /// Milisegundos totales.
    pub elapsed_ms: u64,
}

// / Verifies the manifest **and** the AEAD of each segment.
pub fn verify(dir: &Path, key: Option<&[u8]>) -> Result<VerifyReport, String> {
    let t0 = Instant::now();
    let header = read_header(dir)?;
    let manifest = read_manifest(dir)?;
    let mut report = VerifyReport {
        ok: false,
        segments: header.segments.len(),
        entries: 0,
        bytes: 0,
        manifest_ok: manifest.hash() == header.manifest_sha256,
        mismatches: Vec::new(),
        missing: Vec::new(),
        extra: Vec::new(),
        elapsed_ms: 0,
    };

    // 1) Manifesto vs. head.
    let by_path: BTreeMap<&str, &ManifestEntry> = manifest
        .entries
        .iter()
        .map(|e| (e.path.as_str(), e))
        .collect();

    // 2) Walk of the decrypted tar (streaming).
    let mut segs: Vec<PathBuf> = Vec::new();
    for s in &header.segments {
        let p = dir.join(SEGMENTS_DIR).join(&s.name);
        if !p.exists() {
            report.missing.push(s.name.clone());
            continue;
        }
        segs.push(p);
    }
    let mut reader = SegmentReader::new(segs, key.map(|k| k.to_vec()));
    let mut tar = TarStream::new(&mut reader);
    let mut seen: BTreeMap<String, ()> = BTreeMap::new();
    let mut hasher = Sha256::new();
    let mut current_size = 0u64;
    let mut current_path = String::new();
    loop {
        let entry = match tar.next_entry() {
            Ok(Some(e)) => e,
            Ok(None) => break,
            Err(e) => {
                // A CORRUPT container is not a program failure: it is
                // reported with `ok = false` and the reason in `mismatches`.
                // MEASURED (2026-11-23): before it returned Err and the caller
                // (MCP, CLI) could not tell "broken container" from
                // "could not be read."
                report.mismatches.push(format!("tar ilegible: {e}"));
                break;
            }
        };
        hasher = Sha256::new();
        current_path = entry.name.clone();
        current_size = entry.size;
        {
            let mut sink = HashingWriter {
                inner: None,
                hasher: &mut hasher,
                written: 0,
            };
            if let Err(e) = tar.copy_data(&mut sink) {
                report.mismatches.push(format!(
                    "no se puede leer el contenido de {}: {e}",
                    entry.name
                ));
                break;
            }
        }
        let sha = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        seen.insert(entry.name.clone(), ());
        report.entries += 1;
        report.bytes += current_size;
        match by_path.get(entry.name.as_str()) {
            Some(m) => {
                if m.sha256 != sha {
                    report.mismatches.push(format!(
                        "{}: manifiesto {} ≠ calculado {sha}",
                        entry.name, m.sha256
                    ));
                }
                if m.size != current_size {
                    report.mismatches.push(format!(
                        "{}: tamaño del manifiesto {} ≠ {current_size}",
                        entry.name, m.size
                    ));
                }
            }
            None => report.extra.push(entry.name.clone()),
        }
    }
    for m in &manifest.entries {
        if !seen.contains_key(&m.path) {
            report.missing.push(m.path.clone());
        }
    }
    report.ok = report.manifest_ok
        && report.mismatches.is_empty()
        && report.missing.is_empty()
        && report.extra.is_empty();
    report.elapsed_ms = t0.elapsed().as_millis() as u64;
    Ok(report)
}

// / Writer in **tee** mode: it writes to the file AND computes the SHA-256.
///
// / MEASURED (2026-11-23): the previous writer only hashed and NEVER wrote
/// to the file => the restore created EMPTY files and, even so, it reported
// / the verification as good (the hash was of the copied stream, not of the file
/// on disk) => silent data loss on restore.
///
/// MEASURED (2026-11-30, unification of the root): that `TeeWriter` was a SECOND
/// writer for the same thing.  Now there is only **ONE**: with `inner: Some(f)`
/// it writes and hashes in the same pass, and with `inner: None` it only hashes
// / (which is what the verification uses).
struct HashingWriter<'a> {
    /// Destino de los bytes; `None` = sólo hashear (verificación).
    inner: Option<&'a mut File>,
    // / The **same bytes** that are written are hashed (a single pass).
    hasher: &'a mut Sha256,
    written: u64,
}

impl Write for HashingWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        // REAL BUG (measured on 2026-11-22 on the phone): before, the bytes were only
        // hashed and **never** written to the file ⇒ the `restore`
        // created 968 **EMPTY** files (580 kB in total) while
        // reporting "968 written, 0 mismatches" (the SHA-256 did match,
        // because it was computed over the stream, not over the file).
        let n = match self.inner.as_mut() {
            Some(f) => f.write(buf)?,
            None => buf.len(),
        };
        self.hasher.update(&buf[..n]);
        self.written += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self.inner.as_mut() {
            Some(f) => f.flush(),
            None => Ok(()),
        }
    }
}

// ========================================================================= //
// 11. Restoration
// ========================================================================= //

/// Opciones de `restore`.
#[derive(Debug, Clone, PartialEq)]
pub struct RestoreOptions {
    // / Container.
    pub dir: PathBuf,
    // / Where it is restored.
    pub dest: PathBuf,
    // / Packages to restore (empty = all of them).
    pub packages: Vec<String>,
    /// Explicit confirmation? Without it it is a **simulation**.
    pub confirm: bool,
    // / Does it overwrite what already exists?
    pub overwrite: bool,
    // /Key (if the container is encrypted).
    pub key: Option<Vec<u8>>,
}

/// Informe de `restore`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RestoreReport {
    // / Was it only a simulation?
    pub dry_run: bool,
    // / Viewed files.
    pub files: usize,
    // /Bytes seen.
    pub bytes: u64,
    // / Written files.
    pub written: usize,
    // / Files skipped (they already existed).
    pub skipped: usize,
    // / Entries whose SHA-256 does not match (**not** are written).
    pub mismatches: Vec<String>,
    /// Milisegundos totales.
    pub elapsed_ms: u64,
}

/// Restores a container.
///
/// **Without `confirm` nothing is written**: the default is the simulation.
pub fn restore(opts: &RestoreOptions) -> Result<RestoreReport, String> {
    let t0 = Instant::now();
    let dry_run = !opts.confirm;
    let header = read_header(&opts.dir)?;
    let manifest = read_manifest(&opts.dir)?;
    let mut report = RestoreReport {
        dry_run,
        files: 0,
        bytes: 0,
        written: 0,
        skipped: 0,
        mismatches: Vec::new(),
        elapsed_ms: 0,
    };
    let by_path: BTreeMap<&str, &ManifestEntry> = manifest
        .entries
        .iter()
        .map(|e| (e.path.as_str(), e))
        .collect();

    let mut segs: Vec<PathBuf> = Vec::new();
    for s in &header.segments {
        segs.push(opts.dir.join(SEGMENTS_DIR).join(&s.name));
    }
    let mut reader = SegmentReader::new(segs, opts.key.clone());
    let mut tar = TarStream::new(&mut reader);
    loop {
        let entry = match tar.next_entry() {
            Ok(Some(e)) => e,
            Ok(None) => break,
            Err(e) => return Err(format!("tar ilegible: {e}")),
        };
        // Does it touch this package?
        let m = match by_path.get(entry.name.as_str()) {
            Some(m) => m,
            None => {
                // It is not in the manifest: its content is dropped.
                let mut sink = std::io::sink();
                tar.copy_data(&mut sink).ok();
                continue;
            }
        };
        if !opts.packages.is_empty() && !opts.packages.iter().any(|p| p == &m.package) {
            let mut sink = std::io::sink();
            tar.copy_data(&mut sink).ok();
            continue;
        }
        report.files += 1;
        report.bytes += entry.size;
        // Safe destination: the manifest path can **never** escape.
        let rel = safe_relative_path(&entry.name)?;
        let dest = opts.dest.join(&rel);
        if dest.exists() && !opts.overwrite {
            let mut sink = std::io::sink();
            tar.copy_data(&mut sink).ok();
            report.skipped += 1;
            continue;
        }
        if dry_run {
            let mut sink = std::io::sink();
            tar.copy_data(&mut sink).ok();
            continue;
        }
        // It is written to a temporary file and the **SHA-256 is verified before**
        // putting it in place: a corrupt file never reaches the destination.
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("no se puede crear {}: {e}", parent.display()))?;
        }
        let tmp = dest.with_extension("mdbtmp");
        {
            let mut f = File::create(&tmp)
                .map_err(|e| format!("no se puede crear {}: {e}", tmp.display()))?;
            let mut hasher = Sha256::new();
            let mut hw = HashingWriter {
                inner: Some(&mut f),
                hasher: &mut hasher,
                written: 0,
            };
            tar.copy_data(&mut hw)
                .map_err(|e| format!("no se puede escribir {}: {e}", tmp.display()))?;
            let sha = hasher
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            if sha != m.sha256 {
                let _ = fs::remove_file(&tmp);
                report.mismatches.push(format!(
                    "{}: SHA-256 del contenido {sha} ≠ manifiesto {}",
                    entry.name, m.sha256
                ));
                continue;
            }
            f.flush().ok();
        }
        fs::rename(&tmp, &dest)
            .map_err(|e| format!("no se puede renombrar a {}: {e}", dest.display()))?;
        report.written += 1;
    }
    report.elapsed_ms = t0.elapsed().as_millis() as u64;
    Ok(report)
}

// ========================================================================= //
// 12. List
// ========================================================================= //

// / Summary of a container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContainerSummary {
    // / Path of the container.
    pub path: String,
    // / Packages.
    pub packages: Vec<String>,
    /// Ficheros.
    pub files: usize,
    /// Bytes.
    pub bytes: u64,
    /// Segmentos.
    pub segments: usize,
    // / Created (epoch).
    pub created_at: u64,
    // / SHA-256 of the manifest.
    pub manifest_sha256: String,
    // / Are all the segments on disk?
    pub complete: bool,
}

// / Lists the containers of a directory.
pub fn list(dir: &Path) -> Result<Vec<ContainerSummary>, String> {
    let mut out = Vec::new();
    if dir.join(CONTAINER_FILE).exists() {
        out.push(summary_of(dir)?);
        return Ok(out);
    }
    let rd = fs::read_dir(dir).map_err(|e| format!("no se puede leer {}: {e}", dir.display()))?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() && p.join(CONTAINER_FILE).exists() {
            out.push(summary_of(&p)?);
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

// / Summary of a specific container.
pub fn summary_of(dir: &Path) -> Result<ContainerSummary, String> {
    let h = read_header(dir)?;
    let complete = h
        .segments
        .iter()
        .all(|s| dir.join(SEGMENTS_DIR).join(&s.name).exists());
    Ok(ContainerSummary {
        path: dir.to_string_lossy().to_string(),
        packages: h.packages.clone(),
        files: h.files,
        bytes: h.plain_bytes,
        segments: h.segments.len(),
        created_at: h.created_at,
        manifest_sha256: h.manifest_sha256.clone(),
        complete,
    })
}

// ========================================================================= //
// 13. Native upload to Drive (pipelining)
// ========================================================================= //

// / Hash of an uploaded chunk (SHA-256 **per chunk**).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChunkHash {
    // / Index of the chunk (0-based).
    pub index: u32,
    // / Offset inside the file.
    pub offset: u64,
    // / Length of the chunk in bytes.
    pub len: u64,
    // / SHA-256 of the chunk (hex).
    pub sha256: String,
}

/// Record of the chunks of an uploaded file (`<name>.chunks.json`).
///
// / It is what allows **verifying on the other end**: when the file is
// / downloaded from Drive it is split the same way and the SHA-256 of each chunk
// / is compared. If a single chunk differs, it is known **exactly** where the corruption is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChunkManifest {
    // / Name of the file in Drive.
    pub name: String,
    // / Total size of the file.
    pub bytes: u64,
    // /SHA-256 of the whole file.
    pub sha256: String,
    // / Size of the chunk it was uploaded with.
    pub chunk_bytes: u64,
    // / SHA-256 of each chunk.
    pub chunks: Vec<ChunkHash>,
}

/// Upload statistics (instant, serializable).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UploadStats {
    /// Bytes subidos.
    pub bytes: u64,
    /// Segmentos subidos.
    pub segments: u64,
    /// Reintentos.
    pub retries: u64,
    // / Errors.
    pub errors: u64,
    // / First byte sent (epoch ms).
    pub started_ms: u64,
    // / Last byte sent (epoch ms).
    pub ended_ms: u64,
    // / Total encrypted (bytes) for the ETAs.
    pub total_bytes: u64,
}

// / Atomic counters shared by the upload threads.
#[derive(Debug, Default)]
struct Counters {
    bytes: AtomicU64,
    segments: AtomicU64,
    retries: AtomicU64,
    errors: AtomicU64,
    started_ms: AtomicU64,
    ended_ms: AtomicU64,
    total_bytes: AtomicU64,
}

impl Counters {
    fn snapshot(&self) -> UploadStats {
        UploadStats {
            bytes: self.bytes.load(Ordering::Relaxed),
            segments: self.segments.load(Ordering::Relaxed),
            retries: self.retries.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            started_ms: self.started_ms.load(Ordering::Relaxed),
            ended_ms: self.ended_ms.load(Ordering::Relaxed),
            total_bytes: self.total_bytes.load(Ordering::Relaxed),
        }
    }
}

/// Millisegundos epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// / MiB/s from bytes and milliseconds.
pub fn mib_per_s(bytes: u64, ms: u64) -> f64 {
    if ms == 0 {
        return 0.0;
    }
    (bytes as f64 / (1024.0 * 1024.0)) / (ms as f64 / 1000.0)
}

// /ETA(s) for the missing bytes.
pub fn eta_s(bytes_done: u64, bytes_total: u64, ms: u64) -> f64 {
    if bytes_done == 0 || bytes_total <= bytes_done {
        return 0.0;
    }
    let rate = mib_per_s(bytes_done, ms);
    if rate <= 0.0 {
        return 0.0;
    }
    ((bytes_total - bytes_done) as f64 / (1024.0 * 1024.0)) / rate
}

// / Upload context (shared by the threads).
struct UploadCtx {
    folder_id: String,
    name: String,
    state_dir: Option<String>,
    chunk_bytes: u64,
    max_retries: usize,
    delete_after_upload: bool,
    stats: Arc<Counters>,
    // / Directory of the container (for the chunk record).
    container_dir: Option<PathBuf>,
}

// / Uploads **one** file to Drive with a resumable upload and retries.
///
/// It reuses the **native** path of the daemon (`ureq` + `google_auth` +
/// `drive_client`): neither `curl`, nor `rclone`, nor the shell.
///
/// Simple variant: without the per-chunk hash (it is used by `bench-upload`).
pub fn upload_file_chunked(
    path: &Path,
    name: &str,
    folder_id: &str,
    state_dir: Option<&str>,
    chunk_bytes: u64,
    max_retries: usize,
) -> Result<crate::drive_native::Uploaded, String> {
    upload_file_chunked_hashed(path, name, folder_id, state_dir, chunk_bytes, max_retries)
        .map(|(up, _)| up)
}

// / Uploads a file to Drive **returning the SHA-256 of each chunk**.
///
// / The hash is computed **over the same bytes that are sent** (not in a
// / second pass): the chunk is hashed right before it goes out ⇒ what is
// / verified in Drive is exactly what was read from the phone.
pub fn upload_file_chunked_hashed(
    path: &Path,
    name: &str,
    folder_id: &str,
    state_dir: Option<&str>,
    chunk_bytes: u64,
    max_retries: usize,
) -> Result<(crate::drive_native::Uploaded, Vec<ChunkHash>), String> {
    let meta = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let size = meta.len();
    let sha = crate::drive_native::sha256_file(path)?;
    let target = crate::drive_client::DriveTarget::folder(folder_id);

    // 1) Resumable upload session.
    let url = format!(
        "{}?uploadType=resumable&supportsAllDrives=true",
        crate::drive_client::DRIVE_UPLOAD_API
    );
    let (ak, av) = crate::google_auth::auth_header(state_dir)?;
    let resp = crate::drive_native::upload_agent()
        .post(&url)
        .header(ak, av)
        .header("Content-Type", "application/json; charset=UTF-8")
        .header("X-Upload-Content-Length", size.to_string())
        .send(crate::drive_client::file_metadata(name, size, &target).as_bytes())
        .map_err(|e| format!("abrir sesión de subida: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 && status != 201 {
        let b = resp.into_body().read_to_vec().unwrap_or_default();
        let txt: String = String::from_utf8_lossy(&b).chars().take(200).collect();
        return Err(format!("abrir sesión devolvió {status}: {txt}"));
    }
    let session = resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .ok_or("la sesión de subida no trae la cabecera Location")?
        .to_string();

    // 2) Pieces.
    let plan = crate::drive_client::chunk_plan(size, chunk_bytes);
    let mut file = File::open(path).map_err(|e| format!("abrir {}: {e}", path.display()))?;
    let mut buf = vec![
        0u8;
        chunk_bytes.max(crate::effective_config::u64_de(
            "backups.min_segment_bytes",
            DRIVE_CHUNK_MIN
        )) as usize
    ];
    let mut offset: u64 = 0;
    let mut file_id = String::new();
    let mut chunks: Vec<ChunkHash> = Vec::new();
    for (chunk_index, range) in plan.into_iter().enumerate() {
        // The retry counter is **per chunk**: if a chunk fails and is
        // retried, the next ones start from zero (otherwise a single failure
        // poisoned the rest of the upload).
        let mut attempt = 0usize;
        let want = range.len() as usize;
        let mut got = 0usize;
        while got < want {
            let n = file
                .read(&mut buf[got..want])
                .map_err(|e| format!("leer {}: {e}", path.display()))?;
            if n == 0 {
                break;
            }
            got += n;
        }
        if got == 0 {
            return Err("lectura corta: el fichero cambió mientras se subía".to_string());
        }
        let end = offset + got as u64 - 1;
        let last = end + 1 >= size;
        let mut ok = false;
        let mut last_err = String::new();
        while attempt <= max_retries {
            let (ak2, av2) = crate::google_auth::auth_header(state_dir)?;
            // Upload agent: it does NOT follow redirects (the 308 "Resume
            // Incomplete" of Drive is a normal response, not a
            // redirect) ⇒ see `drive_native::upload_agent`.
            let r = crate::drive_native::upload_agent()
                .put(&session)
                .header(ak2, av2)
                .header(
                    "Content-Range",
                    format!("bytes {}-{}/{}", offset, end, size),
                )
                .header("Content-Length", got.to_string())
                .send(&buf[..got]);
            match r {
                Ok(resp) => {
                    let st = resp.status().as_u16();
                    let body = resp.into_body().read_to_vec().unwrap_or_default();
                    // 308 = "Resume Incomplete": the chunk has been saved
                    // but the file is not complete yet ⇒ it is NOT an error.
                    let chunk_ok = if last {
                        st == 200 || st == 201
                    } else {
                        st == 308 || st == 200 || st == 201
                    };
                    if chunk_ok {
                        if last {
                            if let Ok(j) = serde_json::from_slice::<Value>(&body) {
                                if let Some(id) = j.get("id").and_then(|v| v.as_str()) {
                                    file_id = id.to_string();
                                }
                            }
                        }
                        ok = true;
                        break;
                    }
                    if st == 401 {
                        crate::google_auth::invalidate();
                    }
                    let txt: String = String::from_utf8_lossy(&body).chars().take(160).collect();
                    last_err = format!("HTTP {st}: {txt}");
                    if !crate::drive_native::is_transient_status(st) {
                        break;
                    }
                }
                Err(e) => {
                    last_err = e.to_string();
                }
            }
            attempt += 1;
            if attempt > max_retries {
                break;
            }
            crate::drive_native::backoff_with_jitter(attempt as u32);
        }
        if !ok {
            return Err(format!(
                "subir el trozo en {offset} falló tras {max_retries} reintentos: {last_err}"
            ));
        }
        // Hash of the chunk **before** sending it: those are the exact bytes that
        // go out to the network.
        let mut ch = Sha256::new();
        ch.update(&buf[..got]);
        let chunk_sha = ch
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        chunks.push(ChunkHash {
            index: chunk_index as u32,
            offset,
            len: got as u64,
            sha256: chunk_sha,
        });
        offset += got as u64;
    }
    if file_id.is_empty() {
        file_id = find_drive_file_by_name(name, folder_id, state_dir)?;
    }
    Ok((
        crate::drive_native::Uploaded {
            file_id,
            name: name.to_string(),
            bytes: size,
            sha256: sha,
        },
        chunks,
    ))
}

// / Looks up the id of a Drive file by name (fallback).
fn find_drive_file_by_name(
    name: &str,
    folder_id: &str,
    state_dir: Option<&str>,
) -> Result<String, String> {
    let q = format!(
        "name = '{}' and trashed = false{}",
        name.replace('\'', "\\'"),
        if folder_id.is_empty() {
            String::new()
        } else {
            format!(" and '{}' in parents", folder_id)
        }
    );
    let url = format!(
        "{}?supportsAllDrives=true&includeItemsFromAllDrives=true&fields=files(id,name,size)&q={}",
        crate::drive_client::DRIVE_API,
        urlencode(&q)
    );
    let (ak, av) = crate::google_auth::auth_header(state_dir)?;
    let resp = crate::drive_native::agent()
        .get(&url)
        .header(ak, av)
        .call()
        .map_err(|e| format!("buscar en Drive: {e}"))?;
    let st = resp.status().as_u16();
    let body = resp.into_body().read_to_vec().unwrap_or_default();
    if st != 200 {
        return Err(format!("buscar en Drive devolvió {st}"));
    }
    let j: Value = serde_json::from_slice(&body).map_err(|e| format!("json de Drive: {e}"))?;
    j.get("files")
        .and_then(|f| f.as_array())
        .and_then(|a| a.first())
        .and_then(|f| f.get("id"))
        .and_then(|i| i.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("no se encontró el fichero '{name}' en Drive"))
}

// / Lists the files of a Drive folder whose name starts with
/// `prefix`: `(id, name, size)`.
pub fn list_drive_files(
    folder_id: &str,
    prefix: &str,
    state_dir: Option<&str>,
) -> Result<Vec<(String, String, u64)>, String> {
    let q = format!(
        "'{folder_id}' in parents and trashed = false and name contains '{}'",
        prefix.replace('\'', "\\'")
    );
    let url = format!(
        "{}?supportsAllDrives=true&includeItemsFromAllDrives=true&fields=files(id,name,size)&pageSize=1000&q={}",
        crate::drive_client::DRIVE_API,
        urlencode(&q)
    );
    let (ak, av) = crate::google_auth::auth_header(state_dir)?;
    let resp = crate::drive_native::agent()
        .get(&url)
        .header(ak, av)
        .call()
        .map_err(|e| format!("listar en Drive: {e}"))?;
    let st = resp.status().as_u16();
    let body = resp.into_body().read_to_vec().unwrap_or_default();
    if st != 200 {
        return Err(format!("listar en Drive devolvió {st}"));
    }
    let j: Value = serde_json::from_slice(&body).map_err(|e| format!("json de Drive: {e}"))?;
    let mut out = Vec::new();
    if let Some(files) = j.get("files").and_then(|f| f.as_array()) {
        for f in files {
            let id = f
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let nm = f
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let sz = f
                .get("size")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            if !id.is_empty() && !nm.is_empty() {
                out.push((id, nm, sz));
            }
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(out)
}

/// Informe de `fetch`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchReport {
    // / Drive folder it was downloaded from.
    pub folder_id: String,
    // / Name of the backup in Drive.
    pub name: String,
    // / Where the container was left.
    pub dest: String,
    /// Segmentos bajados.
    pub segments: usize,
    /// Bytes bajados.
    pub bytes: u64,
    // / Chunks verified by SHA-256.
    pub chunks_verified: usize,
    // / Does the manifest match the header?
    pub manifest_ok: bool,
    // / Mismatches (SHA-256).
    pub mismatches: Vec<String>,
    /// Ficheros de Drive usados: `{name, id, bytes, ok}`.
    pub files: Vec<Value>,
    /// Milisegundos totales.
    pub elapsed_ms: u64,
}

/// Downloads a container from Drive and leaves it ready for `restore`.
///
// / **It verifies by SHA-256**: the whole file and **each chunk** (the
/// `.chunks.json` record is downloaded too). A chunk that does not match is reported
// / with its index ⇒ it is known where the corruption is.
pub fn fetch_from_drive(
    folder_id: &str,
    name: &str,
    dest: &Path,
    state_dir: Option<&str>,
) -> Result<FetchReport, String> {
    let t0 = Instant::now();
    let files = list_drive_files(folder_id, name, state_dir)?;
    if files.is_empty() {
        return Err(format!(
            "no hay ningún fichero '{name}' en la carpeta {folder_id}"
        ));
    }
    let segs_dir = dest.join(SEGMENTS_DIR);
    fs::create_dir_all(&segs_dir)
        .map_err(|e| format!("no se puede crear {}: {e}", segs_dir.display()))?;

    let mut report = FetchReport {
        folder_id: folder_id.to_string(),
        name: name.to_string(),
        dest: dest.to_string_lossy().to_string(),
        segments: 0,
        bytes: 0,
        chunks_verified: 0,
        manifest_ok: false,
        mismatches: Vec::new(),
        files: Vec::new(),
        elapsed_ms: 0,
    };

    // 1) Segments (+ your chunks sheet).
    for (id, fname, _size) in &files {
        let Some(rest) = fname.strip_prefix(&format!("{name}.seg")) else {
            continue;
        };
        let Some(digits) = rest.strip_suffix(".mds") else {
            continue;
        };
        if !digits.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let local = segs_dir.join(format!("seg-{digits}.mds"));
        crate::drive_native::download_file(id, &local, state_dir)?;
        let sha = crate::drive_native::sha256_file(&local)?;
        let mut ok = true;
        // Chunk record (if it is there).
        let side_name = format!("{fname}.chunks.json");
        if let Some((sid, _, _)) = files.iter().find(|(_, n, _)| *n == side_name) {
            // MEASURED (2026-12-04): the name was the PID + the digits of the
            // size: two downloads of the same size in the same process
            // shared the temporary file.
            let tmp = std::env::temp_dir().join(format!(
                "md-fetch-{}-{digits}-{}",
                std::process::id(),
                crate::util_fs::nonce()
            ));
            if crate::drive_native::download_file(sid, &tmp, state_dir).is_ok() {
                if let Ok(text) = fs::read_to_string(&tmp) {
                    if let Ok(cm) = serde_json::from_str::<ChunkManifest>(&text) {
                        if cm.sha256 != sha {
                            ok = false;
                            report.mismatches.push(format!(
                                "{fname}: SHA-256 del fichero {sha} ≠ ficha {}",
                                cm.sha256
                            ));
                        }
                        // Piece by piece.
                        if let Some(res) = verify_chunks(&local, &cm.chunks) {
                            report.chunks_verified += cm.chunks.len();
                            for m in res {
                                ok = false;
                                report.mismatches.push(m);
                            }
                        } else {
                            ok = false;
                            report
                                .mismatches
                                .push(format!("{fname}: no se pudo trocear el fichero descargado"));
                        }
                    }
                }
                let _ = fs::remove_file(&tmp);
            }
        }
        report.segments += 1;
        report.bytes += fs::metadata(&local).map(|m| m.len()).unwrap_or(0);
        report.files.push(json!({
            "name": fname,
            "id": id,
            "sha256": sha,
            "ok": ok,
        }));
    }

    // 2) Manifest and header.
    let manifest_name = format!("{name}.manifest.json");
    let header_name = format!("{name}.container.json");
    for (target, want) in [
        (dest.join(MANIFEST_FILE), manifest_name),
        (dest.join(CONTAINER_FILE), header_name),
    ] {
        if let Some((id, _, _)) = files.iter().find(|(_, n, _)| *n == want) {
            crate::drive_native::download_file(id, &target, state_dir)?;
            report.files.push(json!({
                "name": want,
                "id": id,
                "ok": true,
            }));
        } else {
            return Err(format!(
                "falta '{want}' en Drive: el backup no es restaurable"
            ));
        }
    }

    // 3) The manifest has to match the header.
    if let (Ok(h), Ok(m)) = (read_header(dest), read_manifest(dest)) {
        report.manifest_ok = m.hash() == h.manifest_sha256;
        if !report.manifest_ok {
            report
                .mismatches
                .push("el manifiesto no cuadra con la cabecera".to_string());
        }
    } else {
        report
            .mismatches
            .push("cabecera o manifiesto ilegibles".to_string());
    }
    report.elapsed_ms = t0.elapsed().as_millis() as u64;
    Ok(report)
}

// / Recomputes the SHA-256 of the given chunks and returns the ones that do
// / not match (empty = everything is fine).
pub fn verify_chunks(path: &Path, chunks: &[ChunkHash]) -> Option<Vec<String>> {
    let mut f = File::open(path).ok()?;
    let mut bad = Vec::new();
    for c in chunks {
        let mut h = Sha256::new();
        let mut left = c.len;
        let mut buf = vec![0u8; 64 * 1024];
        let mut off = c.offset;
        while left > 0 {
            let want = left.min(buf.len() as u64) as usize;
            let n = f.read(&mut buf[..want]).ok()?;
            if n == 0 {
                bad.push(format!(
                    "trozo {}: el fichero se acaba antes de tiempo",
                    c.index
                ));
                break;
            }
            h.update(&buf[..n]);
            off += n as u64;
            left -= n as u64;
        }
        let sha = h
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if sha != c.sha256 {
            bad.push(format!(
                "trozo {} (offset {off}): SHA-256 {sha} ≠ ficha {}",
                c.index, c.sha256
            ));
        }
    }
    Some(bad)
}

/// Minimal percent-encoding.
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

// / The **pipelining** consumer: it uploads each segment as soon as it is closed.
///
// / N threads ⇒ N parallel connections to Drive. The producer does not wait: as
// / soon as the segment is sealed, it is queued and the thread uploads it.
pub struct DriveUploader {
    // / Destination folder in Drive.
    pub folder_id: String,
    // / Prefix of the file names in Drive.
    pub name: String,
    // / Directory of the container (to upload the manifest and the header at the end).
    pub container_dir: Option<PathBuf>,
    /// Number of parallel connections.
    pub workers: usize,
    // / Cap on the segments in flight (bounded queue ⇒ backpressure).
    pub queue_capacity: usize,
    // / Chunk size of the resumable upload.
    pub chunk_bytes: u64,
    // /State directory (Google token).
    pub state_dir: Option<String>,
    // / Does it delete the local segment after uploading it?
    pub delete_after_upload: bool,
    // / Retries per chunk.
    pub max_retries: usize,
    // / Simulation (uploads nothing)?
    pub dry_run: bool,
    tx: Option<SyncSender<Job>>,
    rx: Option<Arc<Mutex<Receiver<Job>>>>,
    workers_handles: Vec<std::thread::JoinHandle<()>>,
    stats: Arc<Counters>,
    errors: Arc<Mutex<Vec<String>>>,
    uploaded_ids: Arc<Mutex<Vec<(u32, String)>>>,
    /// Drive ids of the chunk records (`<seg>.chunks.json`).
    sidecar_ids: Arc<Mutex<Vec<(u32, String)>>>,
}

// / A job for the thread uploads.
struct Job {
    seg: SealedSegment,
}

impl DriveUploader {
    // / Creates the consumer (it does not start the threads yet).
    pub fn new(folder_id: &str, name: &str, workers: usize) -> DriveUploader {
        DriveUploader {
            folder_id: folder_id.to_string(),
            name: name.to_string(),
            container_dir: None,
            workers: workers.clamp(1, 16),
            queue_capacity: (workers.clamp(1, 16) * 2).clamp(
                crate::effective_config::u64_de(
                    "backups.min_inflight_segments",
                    MIN_INFLIGHT_SEGMENTS as u64,
                ) as usize,
                crate::effective_config::u64_de(
                    "backups.max_inflight_segments",
                    MAX_INFLIGHT_SEGMENTS as u64,
                ) as usize,
            ),
            chunk_bytes: crate::effective_config::u64_de(
                "backups.min_segment_bytes",
                DRIVE_CHUNK_MIN,
            ),
            state_dir: None,
            delete_after_upload: false,
            max_retries: crate::effective_config::u64_de("backups.max_retries", 4) as usize,
            dry_run: false,
            tx: None,
            rx: None,
            workers_handles: Vec::new(),
            stats: Arc::new(Counters::default()),
            errors: Arc::new(Mutex::new(Vec::new())),
            uploaded_ids: Arc::new(Mutex::new(Vec::new())),
            sidecar_ids: Arc::new(Mutex::new(Vec::new())),
        }
    }

    // / Starts the upload threads.
    pub fn start(&mut self) -> Result<(), String> {
        // BOUNDED queue: `sync_channel` blocks the producer when there are
        // `queue_capacity` segments waiting ⇒ real backpressure (the phone
        // does not fill the RAM with closed segments).
        let (tx, rx) = sync_channel::<Job>(self.queue_capacity);
        let rx = Arc::new(Mutex::new(rx));
        self.tx = Some(tx);
        self.rx = Some(rx.clone());
        for _ in 0..self.workers {
            let rx = rx.clone();
            let ctx = UploadCtx {
                folder_id: self.folder_id.clone(),
                name: self.name.clone(),
                state_dir: self.state_dir.clone(),
                chunk_bytes: self.chunk_bytes,
                max_retries: self.max_retries,
                delete_after_upload: self.delete_after_upload,
                stats: self.stats.clone(),
                container_dir: self.container_dir.clone(),
            };
            let errors = self.errors.clone();
            let ids = self.uploaded_ids.clone();
            let sidecars = self.sidecar_ids.clone();
            let h = std::thread::spawn(move || loop {
                // `try_recv` (and not a blocking `recv` with the mutex taken):
                // this way a thread **does not** hold the lock while it waits, and
                // the N workers can really upload in parallel.
                let job = {
                    let g = match rx.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    match g.try_recv() {
                        Ok(j) => Some(j),
                        // Empty queue: the lock is released and it returns
                        // (20 ms: it is not heavy busy waiting).
                        Err(std::sync::mpsc::TryRecvError::Empty) => None,
                        // Closed and empty channel: there is nothing left to upload.
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    }
                };
                let Some(job) = job else {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                };
                let seg_name = format!("{}.seg{:05}", ctx.name, job.seg.index);
                let _ = ctx.stats.started_ms.compare_exchange(
                    0,
                    now_ms(),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                );
                match upload_file_chunked_hashed(
                    &job.seg.path,
                    &seg_name,
                    &ctx.folder_id,
                    ctx.state_dir.as_deref(),
                    ctx.chunk_bytes,
                    ctx.max_retries,
                ) {
                    Ok((up, chunks)) => {
                        ctx.stats.bytes.fetch_add(up.bytes, Ordering::Relaxed);
                        ctx.stats.segments.fetch_add(1, Ordering::Relaxed);
                        ctx.stats.ended_ms.store(now_ms(), Ordering::Relaxed);
                        if let Ok(mut v) = ids.lock() {
                            v.push((job.seg.index, up.file_id.clone()));
                        }
                        // Chunk record: SHA-256 per chunk, uploaded **together**
                        // with the segment ⇒ on the other end it is possible to know
                        // exactly which chunk got corrupted.
                        let manifest = ChunkManifest {
                            name: seg_name.clone(),
                            bytes: up.bytes,
                            sha256: up.sha256.clone(),
                            chunk_bytes: ctx.chunk_bytes,
                            chunks,
                        };
                        if let Some(dir) = ctx.container_dir.as_ref() {
                            let cdir = dir.join("chunks");
                            let _ = fs::create_dir_all(&cdir);
                            let side = cdir.join(format!("{seg_name}.chunks.json"));
                            if let Ok(bytes) = serde_json::to_vec_pretty(&manifest) {
                                if fs::write(&side, &bytes).is_ok() {
                                    if let Ok(up2) = upload_file_chunked(
                                        &side,
                                        &format!("{seg_name}.chunks.json"),
                                        &ctx.folder_id,
                                        ctx.state_dir.as_deref(),
                                        ctx.chunk_bytes,
                                        ctx.max_retries,
                                    ) {
                                        ctx.stats.bytes.fetch_add(up2.bytes, Ordering::Relaxed);
                                        if let Ok(mut v) = sidecars.lock() {
                                            v.push((job.seg.index, up2.file_id.clone()));
                                        }
                                    }
                                }
                            }
                        }
                        if ctx.delete_after_upload {
                            let _ = fs::remove_file(&job.seg.path);
                        }
                    }
                    Err(e) => {
                        ctx.stats.errors.fetch_add(1, Ordering::Relaxed);
                        if let Ok(mut v) = errors.lock() {
                            v.push(format!("{}: {e}", seg_name));
                        }
                    }
                }
            });
            self.workers_handles.push(h);
        }
        Ok(())
    }

    /// Shared statistics.
    pub fn stats(&self) -> UploadStats {
        self.stats.snapshot()
    }

    /// Upload errors.
    pub fn errors(&self) -> Vec<String> {
        self.errors.lock().map(|e| e.clone()).unwrap_or_default()
    }

    /// Drive ids of the chunk records: `(index, file_id)`.
    pub fn uploaded_sidecars(&self) -> Vec<(u32, String)> {
        let mut v = self
            .sidecar_ids
            .lock()
            .map(|x| x.clone())
            .unwrap_or_default();
        v.sort_by_key(|(i, _)| *i);
        v
    }

    /// Drive ids of the uploaded segments: `(index, file_id)`.
    pub fn uploaded_segments(&self) -> Vec<(u32, String)> {
        let mut v = self
            .uploaded_ids
            .lock()
            .map(|x| x.clone())
            .unwrap_or_default();
        v.sort_by_key(|(i, _)| *i);
        v
    }
}

impl SegmentSink for DriveUploader {
    fn submit(&mut self, seg: &SealedSegment) -> Result<(), String> {
        self.stats
            .total_bytes
            .fetch_add(seg.info.bytes, Ordering::Relaxed);
        if self.dry_run {
            self.stats
                .bytes
                .fetch_add(seg.info.bytes, Ordering::Relaxed);
            self.stats.segments.fetch_add(1, Ordering::Relaxed);
            let _ = self.stats.started_ms.compare_exchange(
                0,
                now_ms(),
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
            self.stats.ended_ms.store(now_ms(), Ordering::Relaxed);
            return Ok(());
        }
        let tx = self
            .tx
            .as_ref()
            .ok_or("el consumidor de subida no está arrancado")?;
        tx.send(Job { seg: seg.clone() })
            .map_err(|e| format!("no se puede encolar el segmento {}: {e}", seg.index))
    }

    fn finish(&mut self, header: &ContainerHeader, manifest: &Manifest) -> Result<(), String> {
        // Closes the channel and waits for the threads.
        self.tx = None;
        for h in self.workers_handles.drain(..) {
            h.join()
                .map_err(|_| "un hilo de subida ha muerto".to_string())?;
        }
        if self.dry_run {
            return Ok(());
        }
        // The manifest and the header are uploaded **at the end**: they are the index of
        // the backup (without them the segments are not restorable).
        let dir = match &self.container_dir {
            Some(d) => d.clone(),
            None => return Ok(()),
        };
        let manifest_path = dir.join(MANIFEST_FILE);
        if manifest_path.exists() {
            let up = upload_file_chunked(
                &manifest_path,
                &format!("{}.manifest.json", self.name),
                &self.folder_id,
                self.state_dir.as_deref(),
                self.chunk_bytes,
                self.max_retries,
            )?;
            self.stats.bytes.fetch_add(up.bytes, Ordering::Relaxed);
        }
        let header_path = dir.join(CONTAINER_FILE);
        if header_path.exists() {
            let up = upload_file_chunked(
                &header_path,
                &format!("{}.container.json", self.name),
                &self.folder_id,
                self.state_dir.as_deref(),
                self.chunk_bytes,
                self.max_retries,
            )?;
            self.stats.bytes.fetch_add(up.bytes, Ordering::Relaxed);
        }
        // Upload journal: which segment is in Drive with which id.
        let ids = self
            .uploaded_ids
            .lock()
            .map(|v| v.clone())
            .unwrap_or_default();
        let mut ids_sorted = ids;
        ids_sorted.sort_by_key(|(i, _)| *i);
        let journal: Vec<Value> = ids_sorted
            .iter()
            .map(|(i, id)| json!({"index": i, "drive_file_id": id}))
            .collect();
        let _ = fs::write(
            dir.join("upload_journal.json"),
            serde_json::to_vec_pretty(&json!({
                "name": self.name,
                "folder_id": self.folder_id,
                "segments": journal,
                "stats": self.stats(),
            }))
            .unwrap_or_default(),
        );
        let _ = manifest;
        let _ = header;
        Ok(())
    }
}
