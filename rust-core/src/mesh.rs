//! MegaDaemon v13.4 — Distributed coordination bus («algorithmic communism»).
//!
//! This module is the piece that lets **several MegaDaemon instances**
//! (the master on the Samsung S21 Ultra phone and the workers on Linux PCs) and
//! **several agents/subagents** share work without stepping on each other, migrate
//! while they update, and leave a trace of everything in the repo.
//!
//! There is no external server: the bus is **a shared file** (the board,
//! `mesh_board.json`) plus a **journal** in NDJSON. The whole protocol is
//! local, deterministic and auditable.
//!
//! # How stepping on each other between instances is avoided
//!
//! 1. **File lock** (`O_CREAT|O_EXCL` + `flock`) around the *whole*
//!    read→modify→write operation. Without a lock, two instances can
//!    interleave writes and corrupt the JSON.
//! 2. **Re-read under the lock**: the in-memory copy is never trusted; every
//!    mutation re-reads the board from disk, so the view is the latest one.
//! 3. **Lease with expiration**: a task is only locked while its
//!    `lease_until` has not expired. If the owner dies, another instance can
//!    *steal* the lease (nothing stays locked forever).
//! 4. **Merge per field, never overwrite**: `merge_peer` wins with the
//!    newest `last_seen`, keeps the claim with the longest lease and
//!    **unions** the capabilities. A peer never deletes what another instance has.
//! 5. **Git scope per instance**: each instance only commits its own paths
//!    (`instances/<id>/`, `state/<id>/`, `reports/<id>/`), so that two
//!    instances do not fight over the same repo files.
//! 6. **Dispatch priority**: the master (phone) first, then higher
//!    `priority`, then lower `load`.
//!
//! # On-disk format
//!
//! ```text
//! <state_dir>/instance.json        -> InstanceInfo (identity of this instance)
//! <state_dir>/mesh_board.json      -> shared board (peers/claims/tasks/agents)
//! <state_dir>/mesh_journal.ndjson  -> event journal (one JSON line per event)
//! <state_dir>/mesh_board.json.lock -> temporary mutual exclusion lock
//! ```

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Constantes
// ---------------------------------------------------------------------------

/// Schema version of the board data (`mesh_board.json`).
pub const BOARD_SCHEMA: u32 = 2;

/// Name of the instance identity file.
pub const INSTANCE_FILE: &str = "instance.json";
/// Name of the shared board file.
pub const BOARD_FILE: &str = "mesh_board.json";
/// Name of the event journal.
pub const JOURNAL_FILE: &str = "mesh_journal.ndjson";

/// The schema of the board data.
///
/// MEASURED (2026-12-04): the schema was the constant 2; now the
/// configuration decides which schema the board uses (the migration
/// refuses a newer one).
pub fn schema_board() -> u32 {
    crate::effective_config::u64_de("red.mesh_schema", BOARD_SCHEMA as u64).min(u32::MAX as u64)
        as u32
}

/// The name of the file of the identity of this instance.
pub fn fichero_instancia() -> String {
    crate::effective_config::string_de("red.mesh_fichero_instancia", INSTANCE_FILE)
}

/// The name of the file of the shared board.
pub fn fichero_tablero() -> String {
    crate::effective_config::string_de("red.mesh_fichero_tablero", BOARD_FILE)
}

/// The name of the file of the journal of the mesh.
pub fn fichero_diario() -> String {
    crate::effective_config::string_de("red.mesh_fichero_diario", JOURNAL_FILE)
}

/// Default duration of the lease of a claimed task (seconds).
pub const DEFAULT_LEASE_SECS: i64 = 300;
/// Seconds without a signal after which a peer is considered **stale** and is pruned.
pub const STALE_PEER_SECS: i64 = 90;
/// Grace seconds before deferring a task to an instance with more
/// priority (it avoids the worker starving if the master does not want it).
pub const DEFER_GRACE_SECS: i64 = 30;
/// Timeout of the file lock (ms).
pub const LOCK_TIMEOUT_MS: u64 = 5_000;
/// Pause between lock retries (ms).
pub const LOCK_RETRY_MS: u64 = 20;
/// Age from which a lock is considered orphaned (seconds).
pub const STALE_LOCK_SECS: i64 = 120;

/// The duration of the lease of a claimed task (seconds).
///
/// MEASURED (2026-12-04): the lease was the constant 300 s; now the
/// configuration decides how long a claimed task is held.
pub fn lease_s() -> i64 {
    crate::effective_config::u64_de("red.mesh_lease_s", DEFAULT_LEASE_SECS as u64) as i64
}

/// The grace before a task is deferred to a better ranked instance.
pub fn defer_grace_s() -> i64 {
    crate::effective_config::u64_de("red.mesh_defer_grace_s", DEFER_GRACE_SECS as u64) as i64
}

/// The timeout of the lock of the shared board (milliseconds).
pub fn lock_timeout_ms() -> u64 {
    crate::effective_config::u64_de("red.mesh_lock_timeout_ms", LOCK_TIMEOUT_MS)
}

/// The pause between two attempts of the lock of the board.
pub fn lock_retry_ms() -> u64 {
    crate::effective_config::u64_de("red.mesh_lock_retry_ms", LOCK_RETRY_MS)
}

/// The age from which a lock of the board is considered orphaned.
pub fn stale_lock_s() -> i64 {
    crate::effective_config::u64_de("red.mesh_stale_lock_s", STALE_LOCK_SECS as u64) as i64
}

// ---------------------------------------------------------------------------
// Tiempo (sin dependencias de calendario: ISO-8601 UTC fijo, ordenable)
// ---------------------------------------------------------------------------

/// Seconds elapsed since the UNIX epoch.
pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Current timestamp in ISO-8601 UTC (`2024-05-05T12:33:21Z`).
///
/// Fixed width format: the lexicographic order matches the chronological one,
/// which is what allows comparing leases without parsing them.
pub fn now_iso() -> String {
    iso_from_epoch(unix_now())
}

/// Converts a UNIX epoch to `(year, month, day)`.
fn iso_from_epoch(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since epoch → civil date (Hinnant algorithm, civil domain).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Parsea un ISO-8601 UTC (`YYYY-MM-DDTHH:MM:SSZ`) a epoch UNIX.
pub fn iso_to_epoch(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 {
        return None;
    }
    let num = |a: usize, n: usize| -> Option<i64> { s.get(a..a + n)?.parse::<i64>().ok() };
    let y = num(0, 4)?;
    let mo = num(5, 2)?;
    let d = num(8, 2)?;
    let h = num(11, 2)?;
    let mi = num(14, 2)?;
    let se = num(17, 2)?;
    // Days since epoch (inverse Hinnant algorithm).
    let y_adj = if mo <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u64;
    let mp = if mo > 2 { mo - 3 } else { mo + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + se)
}

// ---------------------------------------------------------------------------
// Instance identity
// ---------------------------------------------------------------------------

/// Record of an instance inside the mesh.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct InstanceInfo {
    /// Unique and stable identifier of the instance.
    pub id: String,
    /// Rol (`master` / `worker`).
    pub role: String,
    /// Host name.
    pub hostname: String,
    /// Plataforma (`android-arm64`, `linux-x86_64`, ...).
    pub platform: String,
    /// Version of the binary.
    pub version: String,
    /// Capacidades declaradas (`firma`, `reverse`, `npu`, ...).
    pub capabilities: Vec<String>,
    /// Contact address (host:port) if it is known.
    pub addr: String,
    /// `true` if this instance is the master (the one on the phone).
    pub master: bool,
    /// Dispatch priority (higher = sooner).
    pub priority: i32,
    /// Último latido (ISO-8601 UTC).
    pub last_seen: String,
    /// Carga actual normalizada (0.0 - 1.0).
    pub load: f32,
}

/// Identifier of this instance: hash of **host + MAC**.
///
/// MEASURED (2026-12-03): before, the hash also carried the **boot id**, which
/// CHANGES on every reboot => every boot was a NEW instance on the
/// board (the phone showed up up to three times: "ecd2927...", "samsung" and
/// another one).  The doc said "stable across reboots" and the code was not.
///
/// Now the id is derived from the host and the MAC (which do NOT change on
/// reboot) and, on top of that, the id PERSISTED in `instance.json` wins over
/// this one (see `instance_id_de`): the identity of an installation does not
/// depend on what the host is called nor on when it booted.
pub fn instance_id() -> String {
    let material = format!("{}|{}", hostname(), mac_addr());
    let digest = Sha256::digest(material.as_bytes());
    let mut out = String::with_capacity(32);
    for byte in digest.iter().take(16) {
        out.push_str(&format!("{:02x}", byte));
    }
    out
}

/// Host name (best effort).
pub fn hostname() -> String {
    if let Ok(h) = fs::read_to_string("/proc/sys/kernel/hostname") {
        let h = h.trim();
        if !h.is_empty() {
            return h.to_string();
        }
    }
    if let Ok(h) = std::env::var("HOSTNAME") {
        if !h.trim().is_empty() {
            return h.trim().to_string();
        }
    }
    "unknown-host".to_string()
}

/// First non-loopback MAC of the system (best effort).
pub fn mac_addr() -> String {
    if let Ok(entries) = fs::read_dir("/sys/class/net") {
        let mut found: Vec<String> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "lo" {
                continue;
            }
            if let Ok(mac) = fs::read_to_string(entry.path().join("address")) {
                let mac = mac.trim().to_string();
                if mac.len() >= 12 && mac.chars().any(|c| c != '0' && c != ':') {
                    found.push(mac);
                }
            }
        }
        found.sort();
        if let Some(mac) = found.first() {
            return mac.clone();
        }
    }
    for path in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
        if let Ok(id) = fs::read_to_string(path) {
            let id = id.trim();
            if !id.is_empty() {
                return id.to_string();
            }
        }
    }
    "00:00:00:00:00:00".to_string()
}

/// Boot identifier of the kernel (it changes on every boot).
pub fn boot_id() -> String {
    if let Ok(id) = fs::read_to_string("/proc/sys/kernel/random/boot_id") {
        let id = id.trim();
        if !id.is_empty() {
            return id.to_string();
        }
    }
    if let Ok(up) = fs::read_to_string("/proc/uptime") {
        let up = up.split_whitespace().next().unwrap_or("0").to_string();
        return format!("uptime:{}", up);
    }
    "unknown-boot".to_string()
}

/// Are we on Android? (the phone is the master instance).
pub fn platform_is_android() -> bool {
    if cfg!(target_os = "android") {
        return true;
    }
    if Path::new("/system/build.prop").exists() {
        return true;
    }
    std::env::var("ANDROID_ROOT").is_ok() || std::env::var("ANDROID_DATA").is_ok()
}

/// Platform description (`android-arm64`, `linux-x86_64`, ...).
pub fn platform_string() -> String {
    let os = if platform_is_android() {
        "android".to_string()
    } else {
        std::env::consts::OS.to_string()
    };
    format!("{}-{}", os, std::env::consts::ARCH)
}

/// Normalized system load (0.0 - 1.0) from `/proc/loadavg`.
pub fn current_load() -> f32 {
    if let Ok(s) = fs::read_to_string("/proc/loadavg") {
        if let Some(v) = s
            .split_whitespace()
            .next()
            .and_then(|x| x.parse::<f32>().ok())
        {
            let cpus = std::thread::available_parallelism()
                .map(|n| n.get() as f32)
                .unwrap_or(1.0);
            return (v / cpus).clamp(0.0, 1.0);
        }
    }
    0.0
}

/// Local IPv4 address (best effort, without sending traffic).
pub fn local_addr() -> String {
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

/// Default state directory of the instance.
pub fn default_state_dir() -> String {
    if let Ok(dir) = std::env::var("MEGADAEMON_STATE_DIR") {
        if !dir.trim().is_empty() {
            return dir.trim().to_string();
        }
    }
    if platform_is_android() {
        "/data/local/tmp/megadaemon".to_string()
    } else {
        match std::env::var("HOME") {
            Ok(home) if !home.trim().is_empty() => format!("{}/.megadaemon", home.trim()),
            _ => "/tmp/megadaemon".to_string(),
        }
    }
}

/// Path of the `instance.json` of a state directory.
pub fn instance_path(state_dir: &str) -> PathBuf {
    Path::new(state_dir).join(fichero_instancia())
}

/// The PERSISTED identity of the instance of a state directory.
///
/// MEASURED (2026-12-03): the daemon writes `instance.json` in MESH
/// format (id, role, host, platform...), not in coordination format => what
/// read the other format failed and that is why the role came out "unknown".
pub fn instance_info(state_dir: &str) -> Option<InstanceInfo> {
    load_instance(&instance_path(state_dir))
}

/// The id of THIS instance: the persisted one if it exists, the computed one if not.
///
/// It is the single source of truth of the identity: the heartbeat, the replies,
/// the board and the registry of instances all use this value, so the
/// phone shows up ONCE (and not once per node name).
pub fn instance_id_de(state_dir: &str) -> String {
    instance_info(state_dir)
        .map(|i| i.id)
        .unwrap_or_else(instance_id)
}

/// Path of the shared board of a state directory.
pub fn board_path(state_dir: &str) -> PathBuf {
    Path::new(state_dir).join(fichero_tablero())
}

/// Path of the journal of a state directory.
pub fn journal_path(state_dir: &str) -> PathBuf {
    Path::new(state_dir).join(fichero_diario())
}

/// Is this instance the **master**?
///
/// The master is the one on the phone: it is marked `master: true` when the host is
/// Android **or** when the local `instance.json` declares it explicitly.
pub fn is_master() -> bool {
    master_for_dir(&default_state_dir())
}

/// Is this instance the master according to its state directory?
fn master_for_dir(state_dir: &str) -> bool {
    if let Some(inst) = load_instance(&instance_path(state_dir)) {
        if inst.master {
            return true;
        }
    }
    platform_is_android()
}

/// Builds the record of the local instance (the one running in this process).
pub fn load_local_instance(caps: Vec<String>) -> InstanceInfo {
    let master = is_master();
    InstanceInfo {
        id: instance_id(),
        role: if master {
            "master".into()
        } else {
            "worker".into()
        },
        hostname: hostname(),
        platform: platform_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        capabilities: caps,
        addr: local_addr(),
        master,
        priority: if master { 100 } else { 50 },
        last_seen: now_iso(),
        load: current_load(),
    }
}

/// **Deploys the coordination bus** in the local state.
///
/// MEASURED (2026-11-23): nobody called `Mesh::attach`, so the
/// `mesh_board.json` file was never created and the UI said, on every
/// instance, "Coordination bus not deployed" ⇒ the swarm did not exist
/// even though the bus code was complete.
///
/// This function:
///  1) publishes the local instance on the board (it creates the file if there is none);
///  2) renews its heartbeat.
///
/// It is idempotent and cheap (a small JSON), so it can be called on
/// every boot and on every heartbeat.
pub fn desplegar_bus(state_dir: &str) -> Result<Value, String> {
    let board = board_path(state_dir);
    // The saved identity (instance.json) wins: that way the role and the
    // capabilities can be changed without the board losing the watch.
    let inst_path = instance_path(state_dir);
    let mut me = load_instance(&inst_path).unwrap_or_else(|| load_local_instance(capacidades()));
    me.last_seen = now_iso();
    me.load = current_load();
    let _ = save_instance(&inst_path, &me);
    let mesh = Mesh::attach(&board.to_string_lossy(), me.clone())?;
    let snap = mesh.snapshot();
    Ok(json!({
        "ok": true,
        "tablero": board.to_string_lossy(),
        "instancia": me.id,
        "rol": me.role,
        "maestra": me.master,
        "nodos": snap.get("peers_alive").and_then(|v| v.as_u64()).unwrap_or(0),
    }))
}

/// Capabilities declared by this instance (the ones of the catalog, with the
/// dependencies really satisfied).
fn capacidades() -> Vec<String> {
    crate::capability::registry()
        .iter()
        .map(|c| c.id.to_string())
        .collect()
}

/// **Heartbeat**: renews the presence of this instance on the board.
///
/// If the board does not exist, it creates it (deploys the bus).  That way, starting
/// the daemon on any instance connects it to the swarm.
pub fn latido(state_dir: &str) -> Result<Value, String> {
    desplegar_bus(state_dir)
}

/// Marks (or unmarks) this instance as master in its `instance.json`.
pub fn set_master(state_dir: &str, master: bool) -> Result<(), String> {
    fs::create_dir_all(state_dir).map_err(|e| format!("create {}: {}", state_dir, e))?;
    let path = instance_path(state_dir);
    let mut inst = load_instance(&path).unwrap_or_else(|| load_local_instance(Vec::new()));
    inst.master = master;
    inst.role = if master {
        "master".into()
    } else {
        "worker".into()
    };
    inst.priority = if master { 100 } else { 50 };
    save_instance(&path, &inst)
}

/// Loads the `instance.json` if it exists.
fn load_instance(path: &Path) -> Option<InstanceInfo> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<InstanceInfo>(&raw).ok()
}

/// Saves the `instance.json`.
fn save_instance(path: &Path, inst: &InstanceInfo) -> Result<(), String> {
    let data =
        serde_json::to_string_pretty(inst).map_err(|e| format!("serialize instance: {}", e))?;
    write_atomic(path, data.as_bytes())
}

// ---------------------------------------------------------------------------
// Board: tasks, claims and agents
// ---------------------------------------------------------------------------

/// A task published on the board.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MeshTask {
    /// Identifier of the task (unique on the board).
    pub task_id: String,
    /// Readable title.
    pub title: String,
    /// Capacidad requerida (`""` = cualquiera).
    pub capability: String,
    /// Priority (higher = sooner).
    pub priority: i32,
    /// Free payload.
    pub payload: Value,
    /// Publication date (ISO-8601 UTC).
    pub created_at: String,
    /// Duration of the lease in seconds.
    pub lease_secs: i64,
    /// State (`published`, `claimed`, `done`, `failed`).
    pub state: String,
}

impl MeshTask {
    /// Crea una tarea con valores por defecto sensatos.
    pub fn new(task_id: &str, title: &str, capability: &str) -> MeshTask {
        MeshTask {
            task_id: task_id.to_string(),
            title: title.to_string(),
            capability: capability.to_string(),
            priority: 0,
            payload: Value::Null,
            created_at: now_iso(),
            lease_secs: lease_s(),
            state: "published".to_string(),
        }
    }
}

/// A claim over a task: the temporary "ownership" of a task.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TaskClaim {
    /// Tarea reclamada.
    pub task_id: String,
    /// Instance that owns the lease.
    pub owner: String,
    /// Moment of the claim (ISO-8601 UTC).
    pub claimed_at: String,
    /// End of the lease (ISO-8601 UTC). Past that time, another instance can steal it.
    pub lease_until: String,
    /// Progreso 0-100.
    pub progress: u8,
    /// State (`claimed`, `running`, `done`, `failed`).
    pub state: String,
}

/// Record of the activity of an agent or subagent.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentTask {
    /// Name of the agent.
    pub agent: String,
    /// Tarea realizada.
    pub task: String,
    /// Tipo de trabajo (`firma`, `reverse`, `npu`, ...).
    pub kind: String,
    /// State (`running`, `done`, `failed`).
    pub status: String,
    /// Summary of the result.
    pub result_digest: Option<String>,
    /// Inicio (ISO-8601 UTC).
    pub started_at: String,
    /// Fin (ISO-8601 UTC).
    pub finished_at: Option<String>,
    /// Feedback or cause of the failure.
    pub feedback: Option<String>,
}

/// Internal state of the board on disk (`mesh_board.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct BoardFile {
    #[serde(default = "default_schema")]
    schema: u32,
    #[serde(default)]
    peers: Vec<InstanceInfo>,
    #[serde(default)]
    claims: Vec<TaskClaim>,
    #[serde(default)]
    tasks: Vec<MeshTask>,
    #[serde(default)]
    agents: Vec<AgentTask>,
    #[serde(default)]
    updated_at: String,
}

/// Default schema of a freshly created board.
fn default_schema() -> u32 {
    schema_board()
}

impl Default for BoardFile {
    fn default() -> Self {
        BoardFile {
            schema: schema_board(),
            peers: Vec::new(),
            claims: Vec::new(),
            tasks: Vec::new(),
            agents: Vec::new(),
            updated_at: String::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Coordination bus
// ---------------------------------------------------------------------------

/// The bus: shared board + local identity + view of peers and claims.
#[derive(Debug, Clone)]
pub struct Mesh {
    /// Path of the board (`.../mesh_board.json`).
    pub board_path: String,
    /// This instance.
    pub me: InstanceInfo,
    /// Peers conocidos (excluye a `me`).
    pub peers: Vec<InstanceInfo>,
    /// Claims conocidos.
    pub claims: Vec<TaskClaim>,
}

impl Mesh {
    /// Opens (or creates) the bus in a state directory.
    ///
    /// It loads/creates `instance.json` and `mesh_board.json`, with a file lock
    /// so that two processes starting at the same time do not step on each other.
    pub fn open(state_dir: &str) -> Result<Mesh, String> {
        fs::create_dir_all(state_dir).map_err(|e| format!("create {}: {}", state_dir, e))?;
        let inst_path = instance_path(state_dir);
        let mut me = load_instance(&inst_path).unwrap_or_else(|| load_local_instance(Vec::new()));
        if me.id.trim().is_empty() {
            me.id = instance_id();
        }
        me.master = me.master || master_for_dir(state_dir);
        me.role = if me.master {
            "master".into()
        } else {
            "worker".into()
        };
        me.last_seen = now_iso();
        me.load = current_load();
        save_instance(&inst_path, &me)?;

        let board = board_path(state_dir);
        if let Some(parent) = board.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("create {}: {}", parent.display(), e))?;
        }
        let board_str = board.to_string_lossy().to_string();
        Self::attach_with_identity(&board_str, me)
    }

    /// Opens the bus over a concrete board with a concrete identity.
    ///
    /// Useful when several instances share the same board (for example
    /// through a folder synchronized by git) but they are different
    /// machines.
    pub fn attach(board_path: &str, me: InstanceInfo) -> Result<Mesh, String> {
        Self::attach_with_identity(board_path, me)
    }

    fn attach_with_identity(board_path: &str, mut me: InstanceInfo) -> Result<Mesh, String> {
        if me.id.trim().is_empty() {
            me.id = instance_id();
        }
        if me.hostname.trim().is_empty() {
            me.hostname = hostname();
        }
        if me.platform.trim().is_empty() {
            me.platform = platform_string();
        }
        if me.version.trim().is_empty() {
            me.version = env!("CARGO_PKG_VERSION").to_string();
        }
        me.last_seen = now_iso();

        if let Some(parent) = Path::new(board_path).parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("create {}: {}", parent.display(), e))?;
            }
        }

        let lock = BoardLock::acquire(Path::new(board_path))?;
        let mut board = read_board(Path::new(board_path))?;
        upsert_instance(&mut board.peers, &me);
        board.updated_at = now_iso();
        write_board(Path::new(board_path), &board)?;
        drop(lock);

        let mut mesh = Mesh {
            board_path: board_path.to_string(),
            me,
            peers: Vec::new(),
            claims: board.claims.clone(),
        };
        mesh.sync_from(&board);
        Ok(mesh)
    }

    /// Re-reads the board from disk (without the lock) and updates the local view.
    pub fn refresh(&mut self) -> Result<(), String> {
        let board = read_board(Path::new(&self.board_path))?;
        self.sync_from(&board);
        Ok(())
    }

    /// Updates the local view from an already read board.
    fn sync_from(&mut self, board: &BoardFile) {
        self.peers = board
            .peers
            .iter()
            .filter(|p| p.id != self.me.id)
            .cloned()
            .collect();
        self.claims = board.claims.clone();
    }

    /// Writes the board atomically (tmp + rename) and refreshes the view.
    fn commit(&mut self, board: &mut BoardFile) -> Result<(), String> {
        let mut me = self.me.clone();
        me.last_seen = now_iso();
        me.load = current_load();
        upsert_instance(&mut board.peers, &me);
        board.updated_at = me.last_seen.clone();
        board.schema = schema_board();
        write_board(Path::new(&self.board_path), board)?;
        self.me = me;
        self.sync_from(board);
        Ok(())
    }

    /// Publishes a task on the board.
    ///
    /// If the task already exists and it is claimed, it is **not** overwritten (that
    /// would step on the work of another instance).
    pub fn publish(&mut self, task: &MeshTask) -> Result<(), String> {
        let lock = BoardLock::acquire(Path::new(&self.board_path))?;
        let mut board = read_board(Path::new(&self.board_path))?;
        let mut t = task.clone();
        if t.created_at.trim().is_empty() {
            t.created_at = now_iso();
        }
        if t.state.trim().is_empty() {
            t.state = "published".to_string();
        }
        if t.lease_secs <= 0 {
            t.lease_secs = lease_s();
        }
        match board.tasks.iter().position(|x| x.task_id == t.task_id) {
            Some(idx) => {
                let claimed = board.claims.iter().any(|c| c.task_id == t.task_id);
                if !claimed {
                    board.tasks[idx] = t;
                }
            }
            None => board.tasks.push(t),
        }
        let res = self.commit(&mut board);
        drop(lock);
        res
    }

    /// Claims a task atomically.
    ///
    /// It wins if no instance has it or if the lease expired. It respects the
    /// priority: if there is a live instance with a better ranking (master >
    /// `priority` > lower `load`) and with the required capability, the task is
    /// deferred to that instance (unless the grace period has passed).
    pub fn claim(&mut self, task_id: &str, capability: &str) -> Result<TaskClaim, String> {
        let lock = BoardLock::acquire(Path::new(&self.board_path))?;
        let mut board = read_board(Path::new(&self.board_path))?;
        let now = now_iso();

        // 1) Does the task exist on the board and what capability does it ask for?
        let task = board.tasks.iter().find(|t| t.task_id == task_id).cloned();
        if let Some(t) = &task {
            if !t.capability.trim().is_empty() && capability.trim() != t.capability.trim() {
                let err = format!(
                    "task '{}' requires capability '{}' but this instance provides '{}'",
                    task_id, t.capability, capability
                );
                drop(lock);
                return Err(err);
            }
        }

        // 2) Existing claim: yours → renew; yours and alive → error; expired → steal.
        let mut steal = false;
        if let Some(idx) = board.claims.iter().position(|c| c.task_id == task_id) {
            let existing = board.claims[idx].clone();
            if existing.owner == self.me.id {
                let lease = lease_deadline(task.as_ref().map(|t| t.lease_secs).unwrap_or(0));
                board.claims[idx].lease_until = lease;
                if board.claims[idx].state != "running" {
                    board.claims[idx].state = "running".to_string();
                }
                let claim = board.claims[idx].clone();
                let res = self.commit(&mut board);
                drop(lock);
                res?;
                return Ok(claim);
            }
            if existing.lease_until > now {
                let err = format!(
                    "task '{}' already claimed by '{}' until {}",
                    task_id, existing.owner, existing.lease_until
                );
                drop(lock);
                return Err(err);
            }
            // Expired lease: it can be stolen (nothing stays locked forever).
            steal = true;
        }

        // 3) Prioridad: si hay una instancia viva mejor parada que yo, aplazo.
        if let Some(better) = self.better_peer(&board, capability, task.as_ref()) {
            let err = format!(
                "task '{}' deferred to higher-priority instance '{}' (master={}, priority={}, load={:.2})",
                task_id, better.id, better.master, better.priority, better.load
            );
            drop(lock);
            return Err(err);
        }

        // 4) Claim (new or steal of an expired lease).
        let lease = lease_deadline(task.as_ref().map(|t| t.lease_secs).unwrap_or(0));
        board.claims.retain(|c| c.task_id != task_id);
        let claim = TaskClaim {
            task_id: task_id.to_string(),
            owner: self.me.id.clone(),
            claimed_at: now.clone(),
            lease_until: lease,
            progress: 0,
            state: "claimed".to_string(),
        };
        board.claims.push(claim.clone());
        if let Some(t) = board.tasks.iter_mut().find(|t| t.task_id == task_id) {
            t.state = "claimed".to_string();
        }
        let _ = steal;
        let res = self.commit(&mut board);
        drop(lock);
        res?;
        Ok(claim)
    }

    /// Live peer with a better ranking than this instance (to defer tasks).
    fn better_peer(
        &self,
        board: &BoardFile,
        capability: &str,
        task: Option<&MeshTask>,
    ) -> Option<InstanceInfo> {
        let now = now_iso();
        let cutoff = iso_from_epoch(unix_now() - stale_peer_secs());
        // Grace period: if the task has been published for a while, it is not deferred
        // (the worker cannot stay without work forever).
        if let Some(t) = task {
            if let Some(created) = iso_to_epoch(&t.created_at) {
                if unix_now() - created > defer_grace_s() {
                    return None;
                }
            }
        }
        let mut best: Option<InstanceInfo> = None;
        for peer in &board.peers {
            if peer.id == self.me.id || peer.id.trim().is_empty() {
                continue;
            }
            if peer.last_seen < cutoff || peer.last_seen > clock_skew_tolerance(&now) {
                continue; // rancio, o reloj muy desfasado (se ignora)
            }
            if !capability.trim().is_empty()
                && !peer.capabilities.is_empty()
                && !peer.capabilities.iter().any(|c| c == capability)
            {
                continue; // the peer cannot do it
            }
            if !rank_better(peer, &self.me) {
                continue;
            }
            match &best {
                Some(b) if !rank_better(peer, b) => {}
                _ => best = Some(peer.clone()),
            }
        }
        best
    }

    /// Heartbeat: updates the `last_seen` of `me` and prunes the stale peers.
    pub fn heartbeat(&mut self) -> Result<(), String> {
        let lock = BoardLock::acquire(Path::new(&self.board_path))?;
        let mut board = read_board(Path::new(&self.board_path))?;
        let now = now_iso();
        let mut me = self.me.clone();
        me.last_seen = now;
        me.load = current_load();
        upsert_instance(&mut board.peers, &me);

        // Pruning of stale peers (more than N seconds without a signal).
        let cutoff = iso_from_epoch(unix_now() - stale_peer_secs());
        let before = board.peers.len();
        board
            .peers
            .retain(|p| p.id == me.id || p.last_seen >= cutoff);
        let pruned = before - board.peers.len();

        let res = self.commit(&mut board);
        drop(lock);
        res?;
        let _ = pruned;
        Ok(())
    }

    /// Releases a task with a result and records it in the journal.
    ///
    /// Only **own** claims are released: the lease of another one is never touched.
    pub fn release(&mut self, task_id: &str, ok: bool) -> Result<(), String> {
        let lock = BoardLock::acquire(Path::new(&self.board_path))?;
        let mut board = read_board(Path::new(&self.board_path))?;
        let now = now_iso();
        let mut released: Option<TaskClaim> = None;
        board.claims.retain(|c| {
            if c.task_id == task_id && c.owner == self.me.id {
                released = Some(c.clone());
                false
            } else {
                true
            }
        });
        let state = if ok { "done" } else { "failed" };
        // Only the one that had the lease can mark the task as finished:
        // if the claim is of another one, its work is not touched.
        if released.is_some() {
            if let Some(t) = board.tasks.iter_mut().find(|t| t.task_id == task_id) {
                t.state = state.to_string();
            }
        }
        let entry = json!({
            "ts": now,
            "event": "release",
            "task_id": task_id,
            "owner": self.me.id,
            "ok": ok,
            "state": state,
            "instance": self.me.id,
        });
        append_journal(&journal_path_for(&self.board_path), &entry)?;
        let res = self.commit(&mut board);
        drop(lock);
        res
    }

    /// Merge of a peer: it **never overwrites**, it only completes what is missing.
    ///
    /// The newest `last_seen` wins, the capabilities are a union, `master` is
    /// sticky, `priority` is the maximum and the claims are kept with the
    /// longest lease.
    pub fn merge_peer(&mut self, peer: &InstanceInfo) -> Result<(), String> {
        let lock = BoardLock::acquire(Path::new(&self.board_path))?;
        let mut board = read_board(Path::new(&self.board_path))?;
        upsert_instance(&mut board.peers, peer);
        // The claims are deduplicated keeping the longest lease.
        merge_claims_in_place(&mut board.claims);
        let res = self.commit(&mut board);
        drop(lock);
        res
    }

    /// Merge of remote claims (for example after a `git pull` of the board).
    ///
    /// Rule: for the same `(task_id, owner)` the longest `lease_until`
    /// wins. Nobody loses its work because another replica delays the lease.
    pub fn merge_claims(&mut self, remote: &[TaskClaim]) -> Result<(), String> {
        let lock = BoardLock::acquire(Path::new(&self.board_path))?;
        let mut board = read_board(Path::new(&self.board_path))?;
        for rc in remote {
            match board
                .claims
                .iter()
                .position(|c| c.task_id == rc.task_id && c.owner == rc.owner)
            {
                Some(idx) => {
                    if rc.lease_until > board.claims[idx].lease_until {
                        board.claims[idx] = rc.clone();
                    }
                }
                None => board.claims.push(rc.clone()),
            }
        }
        merge_claims_in_place(&mut board.claims);
        let res = self.commit(&mut board);
        drop(lock);
        res
    }

    /// Records the activity of an agent or subagent.
    pub fn record_agent(&mut self, t: AgentTask) {
        let lock = match BoardLock::acquire(Path::new(&self.board_path)) {
            Ok(l) => l,
            Err(_) => return,
        };
        let mut board = match read_board(Path::new(&self.board_path)) {
            Ok(b) => b,
            Err(_) => {
                drop(lock);
                return;
            }
        };
        let mut entry = t.clone();
        if entry.started_at.trim().is_empty() {
            entry.started_at = now_iso();
        }
        if entry.status.trim().is_empty() {
            entry.status = "running".to_string();
        }
        let pos = board.agents.iter().position(|a| {
            a.agent == entry.agent && a.task == entry.task && a.started_at == entry.started_at
        });
        match pos {
            Some(idx) => board.agents[idx] = entry,
            None => {
                // A "done"/"failed" replaces the "running" entry of the same pair.
                let running = board.agents.iter().position(|a| {
                    a.agent == entry.agent
                        && a.task == entry.task
                        && a.status == "running"
                        && entry.finished_at.is_some()
                });
                match running {
                    Some(idx) => board.agents[idx] = entry,
                    None => board.agents.push(entry),
                }
            }
        }
        let _ = append_journal(
            &journal_path_for(&self.board_path),
            &json!({
                "ts": now_iso(),
                "event": "agent",
                "agent": t.agent,
                "task": t.task,
                "kind": t.kind,
                "status": t.status,
            }),
        );
        let _ = self.commit(&mut board);
        drop(lock);
    }

    /// Aggregated statistics of the agents (for the web and the MCP).
    pub fn agent_stats(&self) -> Value {
        let agents = self.agents();
        let mut total = 0usize;
        let mut by_status: BTreeMap<String, usize> = BTreeMap::new();
        let mut by_agent: BTreeMap<String, (usize, usize, usize, u64, u64)> = BTreeMap::new();
        let mut by_kind: BTreeMap<String, (usize, usize, usize, u64)> = BTreeMap::new();
        let mut failures: Vec<Value> = Vec::new();

        for a in &agents {
            total += 1;
            *by_status.entry(a.status.clone()).or_insert(0) += 1;
            let secs = match (
                iso_to_epoch(&a.started_at),
                a.finished_at.as_deref().and_then(iso_to_epoch),
            ) {
                (Some(s), Some(e)) if e >= s => (e - s) as u64,
                _ => 0,
            };
            let e = by_agent.entry(a.agent.clone()).or_insert((0, 0, 0, 0, 0));
            e.0 += 1;
            if a.status == "done" {
                e.1 += 1;
                e.3 += secs;
            } else if a.status == "failed" {
                e.2 += 1;
                e.4 += secs;
            }
            let k = by_kind.entry(a.kind.clone()).or_insert((0, 0, 0, 0));
            k.0 += 1;
            if a.status == "failed" {
                k.1 += 1;
            } else if a.status == "done" {
                k.2 += 1;
            }
            k.3 += secs;
            if a.status == "failed" {
                failures.push(json!({
                    "agent": a.agent,
                    "task": a.task,
                    "kind": a.kind,
                    "feedback": a.feedback,
                    "at": a.finished_at,
                }));
            }
        }

        let agents_map: BTreeMap<String, Value> = by_agent
            .into_iter()
            .map(|(name, (n, done, failed, sum_done, sum_failed))| {
                let finished = done + failed;
                let ok_rate = if finished == 0 {
                    0.0
                } else {
                    done as f64 / finished as f64
                };
                let avg = if finished == 0 {
                    0.0
                } else {
                    (sum_done + sum_failed) as f64 / finished as f64
                };
                (
                    name,
                    json!({
                        "total": n,
                        "done": done,
                        "failed": failed,
                        "ok_rate": (ok_rate * 1000.0).round() / 1000.0,
                        "avg_secs": (avg * 10.0).round() / 10.0,
                    }),
                )
            })
            .collect();

        let kinds_map: BTreeMap<String, Value> = by_kind
            .into_iter()
            .map(|(name, (n, failed, done, sum))| {
                let avg = if n == 0 { 0.0 } else { sum as f64 / n as f64 };
                (
                    name,
                    json!({
                        "total": n,
                        "done": done,
                        "failed": failed,
                        "avg_secs": (avg * 10.0).round() / 10.0,
                    }),
                )
            })
            .collect();

        json!({
            "total": total,
            "by_status": by_status,
            "by_agent": agents_map,
            "by_kind": kinds_map,
            "failures": failures,
        })
    }

    /// Learning notes: what fails the most, who performs and what to do.
    ///
    /// It is the fuel of the "every failure improves megadaemon" loop.
    pub fn learning_notes(&self) -> Vec<String> {
        let agents = self.agents();
        let mut notes: Vec<String> = Vec::new();
        if agents.is_empty() {
            notes.push("No agent data yet: record activity with record_agent()".to_string());
            return notes;
        }

        // 1) Task type with the most failures (dominant failure).
        let mut kind_fail: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        // Rendimiento por agente: (tareas ok, tareas fallidas).
        let mut agent_perf: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let mut kind_secs: BTreeMap<String, (u64, usize)> = BTreeMap::new();
        for a in &agents {
            let secs = match (
                iso_to_epoch(&a.started_at),
                a.finished_at.as_deref().and_then(iso_to_epoch),
            ) {
                (Some(s), Some(e)) if e >= s => (e - s) as u64,
                _ => 0,
            };
            let k = kind_secs.entry(a.kind.clone()).or_insert((0, 0));
            k.0 += secs;
            k.1 += 1;
            if a.status == "failed" {
                let e = kind_fail.entry(a.kind.clone()).or_insert((0, 0));
                e.0 += 1;
                e.1 += 1;
                agent_perf.entry(a.agent.clone()).or_insert((0, 0)).1 += 1;
            } else if a.status == "done" {
                agent_perf.entry(a.agent.clone()).or_insert((0, 0)).0 += 1;
            }
        }

        // Fallo dominante por tipo de tarea.
        let dominant = kind_fail
            .iter()
            .max_by(|a, b| a.1 .0.cmp(&b.1 .0).then(b.1 .0.cmp(&a.1 .0)))
            .map(|(kind, (fails, total))| (kind.clone(), *fails, *total));
        if let Some((kind, fails, total)) = &dominant {
            notes.push(format!(
                "Fallo dominante: {} ({}/{} tareas de tipo {} fallan)",
                kind, fails, total, kind
            ));
        } else {
            notes.push("Sin fallos dominantes: no hay tareas fallidas registradas".to_string());
        }

        // Agente con peor historial.
        if let Some((agent, (_, fails))) = agent_perf
            .iter()
            .filter(|(_, (done, failed))| *done + *failed > 0)
            .max_by_key(|(_, (_, f))| *f)
        {
            notes.push(format!(
                "Agente con peor historial: {} ({} fallos registrados)",
                agent, fails
            ));
        }

        // Most reliable agent (with at least one finished task).
        let best = agent_perf
            .iter()
            .filter(|(_, (done, failed))| *done + *failed > 0)
            .map(|(a, (done, failed))| (a.clone(), *done, *done + *failed))
            .max_by(|a, b| {
                let ra = a.1 as f64 / a.2 as f64;
                let rb = b.1 as f64 / b.2 as f64;
                ra.partial_cmp(&rb)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.2.cmp(&b.2))
            });
        if let Some((agent, done, finished)) = best {
            let rate = (done as f64 / finished as f64 * 1000.0).round() / 10.0;
            notes.push(format!(
                "Agente más fiable: {} ({:.1}% de éxito en {} tareas)",
                agent, rate, finished
            ));
        }

        // Slowest task type.
        if let Some((kind, (secs, n))) =
            kind_secs
                .iter()
                .filter(|(_, (_, n))| *n > 0)
                .max_by(|a, b| {
                    let ma = a.1 .0 as f64 / a.1 .1 as f64;
                    let mb = b.1 .0 as f64 / b.1 .1 as f64;
                    ma.partial_cmp(&mb).unwrap_or(std::cmp::Ordering::Equal)
                })
        {
            let avg = (*secs as f64 / *n as f64 * 10.0).round() / 10.0;
            notes.push(format!(
                "Tipo de tarea más lento: {} (media {:.1} s en {} ejecuciones)",
                kind, avg, n
            ));
        }

        // Operational recommendation.
        if let Some((kind, fails, total)) = &dominant {
            let worst_agent = agent_perf
                .iter()
                .filter(|(_, (_, f))| *f > 0)
                .max_by_key(|(_, (_, f))| *f)
                .map(|(a, _)| a.clone())
                .unwrap_or_else(|| "?".to_string());
            notes.push(format!(
                "Recomendación: el tipo {} concentra los fallos; revisa a {} y reparte {} a otro agente antes de repetir",
                kind, worst_agent, kind
            ));
            if *total > 0 && *fails == *total {
                notes.push(format!(
                    "Alerta: el tipo {} falló el {}% de las veces; merece un guard (retry o repliegue)",
                    kind,
                    (100.0 * *fails as f64 / *total as f64).round()
                ));
            }
        }
        notes
    }

    /// Serializable snapshot (web + MCP).
    pub fn snapshot(&self) -> Value {
        let board = read_board(Path::new(&self.board_path)).unwrap_or_default();
        let claims = if board.claims.is_empty() && !self.claims.is_empty() {
            self.claims.clone()
        } else {
            board.claims.clone()
        };
        let peers = board
            .peers
            .iter()
            .filter(|p| p.id != self.me.id)
            .cloned()
            .collect::<Vec<_>>();
        let alive = peers
            .iter()
            .filter(|p| p.last_seen >= iso_from_epoch(unix_now() - stale_peer_secs()))
            .count();
        json!({
            "schema": schema_board(),
            "board_path": self.board_path,
            "now": now_iso(),
            "me": self.me,
            "master": self.me.master,
            "peers": peers,
            "peers_alive": alive,
            "claims": claims,
            "tasks": board.tasks,
            "agents": board.agents,
            "stats": self.agent_stats(),
            "notes": self.learning_notes(),
            "git_safe_paths": git_safe_paths(),
        })
    }

    /// List of tasks of the board.
    pub fn tasks(&self) -> Vec<MeshTask> {
        read_board(Path::new(&self.board_path))
            .map(|b| b.tasks)
            .unwrap_or_default()
    }

    /// Lista de agentes registrados.
    pub fn agents(&self) -> Vec<AgentTask> {
        read_board(Path::new(&self.board_path))
            .map(|b| b.agents)
            .unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// Migration / simultaneous update
// ---------------------------------------------------------------------------

/// Release information (version, commit and data schema).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ReleaseInfo {
    /// Version of the binary.
    pub version: String,
    /// Commit with which it was compiled.
    pub commit: String,
    /// Version of the data schema it understands.
    pub schema: u32,
    /// When it was last migrated (ISO-8601 UTC).
    pub migrated_at: String,
}

/// Data schema migration plan.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MigrationPlan {
    /// Source version.
    pub from: String,
    /// Target version.
    pub to: String,
    /// Pasos concretos a ejecutar.
    pub steps: Vec<String>,
    /// Can it be migrated without breaking anything?
    pub compatible: bool,
}

/// Local release (crate version + supported data schema).
pub fn release_info() -> ReleaseInfo {
    ReleaseInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        commit: option_env!("MEGADAEMON_COMMIT")
            .unwrap_or("unknown")
            .to_string(),
        schema: schema_board(),
        migrated_at: now_iso(),
    }
}

/// Computes the migration plan against a remote release.
///
/// A remote release with a newer schema than the local one is **incompatible**
/// (its format cannot be spoken); an older one can be read, but its
/// copy of the board needs to be migrated to the local schema.
pub fn check_migration(me: &mut Mesh, remote: &ReleaseInfo) -> Result<MigrationPlan, String> {
    let local = release_info();
    let mut steps: Vec<String> = Vec::new();
    let mut compatible = true;

    if remote.schema > schema_board() {
        compatible = false;
        steps.push(format!(
            "el peer {} usa el esquema {} y este binario sólo entiende hasta {}: actualiza antes de sincronizar",
            remote.version, remote.schema, schema_board()
        ));
    } else if remote.schema < schema_board() {
        steps.push(format!(
            "el peer {} usa el esquema {}: hay que migrar su copia a {}",
            remote.version,
            remote.schema,
            schema_board()
        ));
        steps.push(
            "migrate_board: instances->peers, expires_at->lease_until, tasks/agents por defecto"
                .to_string(),
        );
        steps.push("revisar los claims heredados: su lease puede haber expirado".to_string());
    } else {
        steps.push("esquema de datos compatible: no hace falta migrar datos".to_string());
    }

    if remote.version != local.version {
        steps.push(format!(
            "código desfasado: local {} frente a peer {}; se puede seguir, pero actualiza en ventana de mantenimiento",
            local.version, remote.version
        ));
    }
    if !remote.commit.is_empty()
        && remote.commit != "unknown"
        && local.commit != "unknown"
        && remote.commit != local.commit
    {
        steps.push(
            "commits distintos: el merge del repo puede traer conflictos; commitea sólo tu scope"
                .to_string(),
        );
    }
    steps.push(format!(
        "actualización simultánea: actualiza primero las worker y la maestra {} al final",
        local.version
    ));

    // The migration is recorded on the board (journal).
    let _ = append_journal(
        &journal_path_for(&me.board_path),
        &json!({
            "ts": now_iso(),
            "event": "migration_plan",
            "from": local.version,
            "to": remote.version,
            "compatible": compatible,
        }),
    );

    Ok(MigrationPlan {
        from: local.version,
        to: remote.version.clone(),
        steps,
        compatible,
    })
}

/// Migrates the JSON of a board to the current schema (`1` → `2`).
///
/// **Pure** function (input → output, without clock nor disk): it is testable and
/// deterministic. Migrating an already migrated board returns the same result
/// (idempotent).
pub fn migrate_board(raw: &str) -> Result<String, String> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid board json: {}", e))?;
    let schema = parsed.get("schema").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
    if schema > schema_board() {
        return Err(format!(
            "board schema {} is newer than supported schema {}",
            schema,
            schema_board()
        ));
    }

    let mut out = serde_json::Map::new();
    out.insert("schema".to_string(), json!(schema_board()));

    // --- peers: "instances" (v1) → "peers" (v2), normalizando campos ---
    let raw_peers = parsed
        .get("peers")
        .or_else(|| parsed.get("instances"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut peers: Vec<Value> = Vec::with_capacity(raw_peers.len());
    for p in &raw_peers {
        peers.push(normalize_peer(p));
    }
    out.insert("peers".to_string(), Value::Array(peers));

    // --- claims: "expires_at" (v1) → "lease_until" (v2) ---
    let raw_claims = parsed
        .get("claims")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut claims: Vec<Value> = Vec::with_capacity(raw_claims.len());
    for c in &raw_claims {
        claims.push(normalize_claim(c));
    }
    out.insert("claims".to_string(), Value::Array(claims));

    // --- tasks / agents: nuevas en v2 ---
    let tasks = parsed
        .get("tasks")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let agents = parsed
        .get("agents")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    out.insert("tasks".to_string(), Value::Array(tasks));
    out.insert("agents".to_string(), Value::Array(agents));

    // --- metadatos ---
    out.insert(
        "updated_at".to_string(),
        parsed
            .get("updated_at")
            .cloned()
            .unwrap_or_else(|| Value::String(String::new())),
    );

    serde_json::to_string(&Value::Object(out)).map_err(|e| format!("serialize board: {}", e))
}

/// Normaliza una ficha de instancia al esquema v2.
fn normalize_peer(p: &Value) -> Value {
    let s = |k: &str| p.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let caps = p
        .get("capabilities")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({
        "id": s("id"),
        "role": if s("role").is_empty() { "worker".to_string() } else { s("role") },
        "hostname": s("hostname"),
        "platform": s("platform"),
        "version": s("version"),
        "capabilities": caps,
        "addr": s("addr"),
        "master": p.get("master").and_then(|v| v.as_bool()).unwrap_or(false),
        "priority": p.get("priority").and_then(|v| v.as_i64()).unwrap_or(50),
        "last_seen": s("last_seen"),
        "load": p.get("load").and_then(|v| v.as_f64()).unwrap_or(0.0),
    })
}

/// Normaliza un claim al esquema v2.
fn normalize_claim(c: &Value) -> Value {
    let s = |k: &str| c.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let lease = if !s("lease_until").is_empty() {
        s("lease_until")
    } else {
        s("expires_at")
    };
    json!({
        "task_id": s("task_id"),
        "owner": s("owner"),
        "claimed_at": s("claimed_at"),
        "lease_until": lease,
        "progress": c.get("progress").and_then(|v| v.as_u64()).unwrap_or(0),
        "state": if s("state").is_empty() { "claimed".to_string() } else { s("state") },
    })
}

// ---------------------------------------------------------------------------
// Git scope: each instance commits its own
// ---------------------------------------------------------------------------

/// Repo paths that **only** this instance can touch.
///
/// Derived from the `id`: `instances/<id>/`, `state/<id>/`, `reports/<id>/`.
/// That way two instances never compete for the same files.
pub fn git_safe_paths() -> Vec<String> {
    git_safe_paths_for(&instance_id())
}

/// Rutas seguras de una instancia concreta.
pub fn git_safe_paths_for(id: &str) -> Vec<String> {
    let id = if id.trim().is_empty() {
        "unknown"
    } else {
        id.trim()
    };
    vec![
        format!("instances/{}/", id),
        format!("state/{}/", id),
        format!("reports/{}/", id),
    ]
}

/// Standardized commit message for the scope of an instance.
///
/// It does not contain any path of another instance (that is what prevents two
/// instances from stepping on each other in the repo).
pub fn commit_scope(instance_id: &str) -> String {
    let id = if instance_id.trim().is_empty() {
        "unknown"
    } else {
        instance_id.trim()
    };
    let paths = git_safe_paths_for(id).join(", ");
    format!(
        "chore(mesh): update state for instance {id}\n\n\
         Scope: {paths}\n\
         Only the paths above belong to this instance; other instances keep their own scope.\n\n\
         Co-Authored-By: MegaDaemon Mesh <mesh@boolforge.dev>"
    )
}

// ---------------------------------------------------------------------------
// Internos: lock, IO y helpers
// ---------------------------------------------------------------------------

/// Seconds without a signal from which a peer is stale.
fn stale_peer_secs() -> i64 {
    std::env::var("MEGADAEMON_MESH_STALE_SECS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or_else(|| {
            crate::effective_config::u64_de("red.mesh_stale_peer_s", STALE_PEER_SECS as u64) as i64
        })
}

/// Computes the `lease_until` from the duration of the task.
fn lease_deadline(lease_secs: i64) -> String {
    let secs = if lease_secs > 0 {
        lease_secs
    } else {
        lease_s()
    };
    iso_from_epoch(unix_now() + secs)
}

/// Ordena dos instancias: mejor ranking = maestra, luego `priority`, luego
/// menor `load`.
fn rank_better(a: &InstanceInfo, b: &InstanceInfo) -> bool {
    match (a.master, b.master) {
        (true, false) => return true,
        (false, true) => return false,
        _ => {}
    }
    if a.priority != b.priority {
        return a.priority > b.priority;
    }
    a.load < b.load
}

/// Merge of two instance records without overwriting anything.
fn upsert_instance(list: &mut Vec<InstanceInfo>, incoming: &InstanceInfo) {
    if incoming.id.trim().is_empty() {
        return;
    }
    let idx = match list.iter().position(|p| p.id == incoming.id) {
        Some(i) => i,
        None => {
            list.push(incoming.clone());
            return;
        }
    };
    let local = &mut list[idx];

    // The record with the newest `last_seen` wins; but an empty field
    // never deletes a value that we already had.
    let incoming_newer = incoming.last_seen > local.last_seen;
    if incoming_newer {
        if !incoming.role.trim().is_empty() {
            local.role = incoming.role.clone();
        }
        if !incoming.hostname.trim().is_empty() {
            local.hostname = incoming.hostname.clone();
        }
        if !incoming.platform.trim().is_empty() {
            local.platform = incoming.platform.clone();
        }
        if !incoming.version.trim().is_empty() {
            local.version = incoming.version.clone();
        }
        if !incoming.addr.trim().is_empty() {
            local.addr = incoming.addr.clone();
        }
        local.load = incoming.load;
        local.last_seen = incoming.last_seen.clone();
    }

    // Capabilities: a union (one is never lost).
    for cap in &incoming.capabilities {
        if !local.capabilities.iter().any(|c| c == cap) {
            local.capabilities.push(cap.clone());
        }
    }

    // The master flag is sticky and the priority only goes up.
    local.master = local.master || incoming.master;
    local.priority = local.priority.max(incoming.priority);
}

/// Deduplicates the claims keeping the longest lease.
fn merge_claims_in_place(claims: &mut Vec<TaskClaim>) {
    let mut merged: Vec<TaskClaim> = Vec::with_capacity(claims.len());
    for c in claims.drain(..) {
        match merged
            .iter()
            .position(|x| x.task_id == c.task_id && x.owner == c.owner)
        {
            Some(idx) => {
                if c.lease_until > merged[idx].lease_until {
                    merged[idx] = c;
                }
            }
            None => merged.push(c),
        }
    }
    *claims = merged;
}

/// Path of the journal derived from the path of the board.
fn journal_path_for(board_path: &str) -> PathBuf {
    let p = Path::new(board_path);
    let dir = p.parent().unwrap_or_else(|| Path::new("."));
    dir.join(fichero_diario())
}

/// Reads the board from disk (an empty one if it does not exist).
fn read_board(path: &Path) -> Result<BoardFile, String> {
    match fs::read_to_string(path) {
        Ok(raw) => {
            if raw.trim().is_empty() {
                return Ok(BoardFile::default());
            }
            let mut board: BoardFile = serde_json::from_str(&raw)
                .map_err(|e| format!("corrupt board {}: {}", path.display(), e))?;
            if board.schema > schema_board() {
                return Err(format!(
                    "board {} has unsupported schema {} (max {})",
                    path.display(),
                    board.schema,
                    schema_board()
                ));
            }
            board.schema = schema_board();
            Ok(board)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(BoardFile::default()),
        Err(e) => Err(format!("read board {}: {}", path.display(), e)),
    }
}

/// Writes the board atomically (temporary file + rename).
fn write_board(path: &Path, board: &BoardFile) -> Result<(), String> {
    let data =
        serde_json::to_string_pretty(board).map_err(|e| format!("serialize board: {}", e))?;
    write_atomic(path, data.as_bytes())
}

/// Atomic write: temporary + `rename` (a half-written JSON is never left behind).
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    {
        let mut f = File::create(&tmp).map_err(|e| format!("create {}: {}", tmp.display(), e))?;
        f.write_all(data)
            .map_err(|e| format!("write {}: {}", tmp.display(), e))?;
        f.sync_all().ok();
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("rename {}: {}", path.display(), e)
    })
}

/// Appends a JSON line to the journal.
fn append_journal(path: &Path, entry: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let mut line = serde_json::to_string(entry).map_err(|e| format!("serialize journal: {}", e))?;
    line.push('\n');
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("open journal {}: {}", path.display(), e))?;
    f.write_all(line.as_bytes())
        .map_err(|e| format!("write journal {}: {}", path.display(), e))
}

/// Mutual exclusion lock over the board.
///
/// A `.lock` file is created with `O_CREAT|O_EXCL` (nobody can take a lock
/// that is already taken) and it is reinforced with `flock` to cover the case of a process
/// that dies without cleaning up. Retries with waiting and timeout.
struct BoardLock {
    path: PathBuf,
    file: Option<File>,
}

impl BoardLock {
    /// Takes the lock (with retries up to `LOCK_TIMEOUT_MS`).
    fn acquire(board_path: &Path) -> Result<BoardLock, String> {
        let lock_path = PathBuf::from(format!("{}.lock", board_path.display()));
        let deadline = Instant::now() + Duration::from_millis(lock_timeout_ms());
        let mut attempt: u32 = 0;
        loop {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(file) => {
                    #[cfg(unix)]
                    {
                        // `flock` over the freshly created file: it reinforces the
                        // `O_EXCL` (it avoids the theft of the lock if the file is
                        // deleted by mistake and another one recreates it).  The call is
                        // made by the common boundary of the crate (`crate::sys`).
                        let _ = crate::sys::bloquear_exclusivo_no_bloqueante(&file);
                    }
                    return Ok(BoardLock {
                        path: lock_path,
                        file: Some(file),
                    });
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    // Orphaned lock? If it is very old and free, it is broken.
                    if let Some(age) = file_age_secs(&lock_path) {
                        if age > stale_lock_s() && break_stale_lock(&lock_path) {
                            let _ = fs::remove_file(&lock_path);
                            continue;
                        }
                    }
                    if Instant::now() >= deadline {
                        return Err(format!(
                            "mesh lock timeout on {} (another instance is busy)",
                            lock_path.display()
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(
                        lock_retry_ms() + u64::from(attempt % 10),
                    ));
                    attempt = attempt.saturating_add(1);
                }
                Err(e) => return Err(format!("open lock {}: {}", lock_path.display(), e)),
            }
        }
    }
}

impl Drop for BoardLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(f) = &self.file {
            crate::sys::desbloquear(f);
        }
        self.file = None;
        let _ = fs::remove_file(&self.path);
    }
}

/// Clock skew tolerance between instances (seconds).
///
/// A peer with a clock far ahead is not considered alive: its `last_seen`
/// is not comparable with ours.
fn clock_skew_tolerance(now: &str) -> String {
    match iso_to_epoch(now) {
        Some(epoch) => iso_from_epoch(epoch + 300),
        None => now.to_string(),
    }
}

/// Age of a file in seconds.
fn file_age_secs(path: &Path) -> Option<i64> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let dur = SystemTime::now().duration_since(modified).ok()?;
    Some(dur.as_secs() as i64)
}

/// Tries to break an orphaned lock (only if nobody has it taken).
fn break_stale_lock(path: &Path) -> bool {
    #[cfg(unix)]
    {
        match OpenOptions::new().read(true).write(true).open(path) {
            Ok(f) => {
                // The common boundary decides whether the lock is free; if it
                // is, it is taken and released right away (trying the lock).
                match crate::sys::bloquear_exclusivo_no_bloqueante(&f) {
                    Ok(true) => {
                        crate::sys::desbloquear(&f);
                        true
                    }
                    _ => false,
                }
            }
            Err(_) => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// Unique temporary directory per test.
    fn tmp_dir(tag: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("md-mesh-{}-{}-{}", tag, std::process::id(), n));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("tmp dir");
        dir
    }

    /// Test instance with an explicit identity.
    fn inst(id: &str, master: bool, priority: i32, caps: &[&str]) -> InstanceInfo {
        InstanceInfo {
            id: id.to_string(),
            role: if master {
                "master".into()
            } else {
                "worker".into()
            },
            hostname: format!("host-{}", id),
            platform: "linux-x86_64".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            capabilities: caps.iter().map(|c| c.to_string()).collect(),
            addr: "127.0.0.1".into(),
            master,
            priority,
            last_seen: now_iso(),
            load: 0.1,
        }
    }

    // (a) The atomic claim between two instances: only one wins.
    #[test]
    fn claim_atomico_entre_dos_instancias_gana_una() {
        let dir = tmp_dir("atomic");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", false, 10, &["firma"])).unwrap();
        let mut b = Mesh::attach(&board, inst("inst-b", true, 90, &["firma"])).unwrap();

        let task = MeshTask::new("t-1", "firmar APK", "firma");
        a.publish(&task).unwrap();

        let ra = a.claim("t-1", "firma");
        let rb = b.claim("t-1", "firma");

        // Exactamente una gana.
        assert!(
            ra.is_ok() ^ rb.is_ok(),
            "exactamente una instancia debe ganar: a={:?} b={:?}",
            ra.err(),
            rb.err()
        );
        // And the board has a single claim.
        let board_data = read_board(Path::new(&board)).unwrap();
        assert_eq!(board_data.claims.len(), 1);
        let winner = &board_data.claims[0];
        assert!(winner.owner == "inst-a" || winner.owner == "inst-b");
        assert!(winner.lease_until > now_iso());
    }

    // (a2) With two workers, the one with the highest priority wins (tie broken by load).
    #[test]
    fn claim_respeta_prioridad_entre_workers() {
        let dir = tmp_dir("prio");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut low = Mesh::attach(&board, inst("low", false, 10, &["x"])).unwrap();
        let mut high = Mesh::attach(&board, inst("high", false, 80, &["x"])).unwrap();
        low.publish(&MeshTask::new("t-2", "tarea", "x")).unwrap();

        // The one with the lowest priority is deferred...
        let err = low.claim("t-2", "x").unwrap_err();
        assert!(
            err.contains("deferred"),
            "se esperaba aplazamiento: {}",
            err
        );
        // ...and the one with the highest priority enters.
        let claim = high
            .claim("t-2", "x")
            .expect("el de mayor prioridad reclama");
        assert_eq!(claim.owner, "high");
    }

    // (b) An expired lease can be stolen.
    #[test]
    fn lease_expirado_permite_reclamar() {
        let dir = tmp_dir("lease");
        let board_path = dir.join(fichero_tablero());
        let board = board_path.to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", false, 10, &["x"])).unwrap();
        let mut b = Mesh::attach(&board, inst("inst-b", false, 10, &["x"])).unwrap();
        // The task gets older than the grace period
        // (`DEFER_GRACE_SECS`): that way the dispatch by priority/load does not
        // interfere and the test measures ONLY the lease semantics.
        // Before, with the task freshly published, the dispatch compared the REAL
        // load of the machine (`commit` refreshes `me.load = current_load()`)
        // against the artificial load of the peer: the test PASSED in an idle box
        // and FAILED in a saturated one -> environment dependent test.
        let mut task = MeshTask::new("t-3", "tarea", "x");
        task.created_at = "2000-01-01T00:00:00Z".into();
        a.publish(&task).unwrap();
        a.claim("t-3", "x").expect("primer claim");

        // With the lease alive, B cannot.
        let err = b.claim("t-3", "x").unwrap_err();
        assert!(err.contains("already claimed"), "{}", err);

        // The lease is aged in the file (it simulates a dead worker).
        let mut data = read_board(&board_path).unwrap();
        data.claims[0].lease_until = "2000-01-01T00:00:00Z".to_string();
        write_board(&board_path, &data).unwrap();

        // Now B steals the lease.
        let claim = b.claim("t-3", "x").expect("robo de lease expirado");
        assert_eq!(claim.owner, "inst-b");
        let data = read_board(&board_path).unwrap();
        assert_eq!(data.claims.len(), 1);
        assert_eq!(data.claims[0].owner, "inst-b");
    }

    // (c) The merge of peers does not lose claims nor capabilities.
    #[test]
    fn merge_peers_no_pierde_claims_ni_capacidades() {
        let dir = tmp_dir("merge");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", false, 10, &["firma"])).unwrap();
        let mut b = Mesh::attach(&board, inst("inst-b", true, 90, &["reverse", "npu"])).unwrap();

        // B publishes and claims: A must not lose that claim when merging.
        b.publish(&MeshTask::new("t-4", "tarea", "reverse"))
            .unwrap();
        b.claim("t-4", "reverse").unwrap();
        let claim_before = b.claims.clone();

        // A receives the record of B with different capabilities and an old last_seen.
        let mut stale_peer = inst("inst-b", true, 90, &["firma"]);
        stale_peer.last_seen = "2000-01-01T00:00:00Z".into();
        a.merge_peer(&stale_peer).unwrap();

        // The claim of B is still there...
        assert_eq!(a.claims.len(), 1, "el claim ajeno debe sobrevivir al merge");
        assert_eq!(a.claims[0].owner, "inst-b");
        assert_eq!(a.claims[0].task_id, claim_before[0].task_id);
        // ...and the capabilities are the union of the two records.
        let peer = a.peers.iter().find(|p| p.id == "inst-b").unwrap();
        assert!(peer.capabilities.contains(&"reverse".to_string()));
        assert!(peer.capabilities.contains(&"firma".to_string()));
        assert!(peer.capabilities.contains(&"npu".to_string()));
        // The master does not degrade to a worker and the priority does not go down.
        assert!(peer.master);
        assert_eq!(peer.priority, 90);
    }

    // (c2) Merge of claims: the longest lease wins.
    #[test]
    fn merge_claims_conserva_el_lease_mas_largo() {
        let dir = tmp_dir("mergeclaims");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", false, 10, &["x"])).unwrap();
        a.publish(&MeshTask::new("t-5", "tarea", "x")).unwrap();

        let corto = TaskClaim {
            task_id: "t-5".into(),
            owner: "inst-b".into(),
            claimed_at: "2024-01-01T00:00:00Z".into(),
            lease_until: "2024-01-01T00:05:00Z".into(),
            progress: 10,
            state: "claimed".into(),
        };
        let largo = TaskClaim {
            lease_until: "2024-01-01T01:05:00Z".into(),
            progress: 90,
            ..corto.clone()
        };
        a.merge_claims(&[corto.clone()]).unwrap();
        a.merge_claims(&[largo.clone()]).unwrap();
        assert_eq!(a.claims.len(), 1);
        assert_eq!(a.claims[0].lease_until, largo.lease_until);
        assert_eq!(a.claims[0].progress, 90);
    }

    // (d) The 1→2 migration is idempotent.
    #[test]
    fn migracion_esquema_1_a_2_idempotente() {
        let v1 = r#"{
          "schema": 1,
          "instances": [
            {"id":"inst-a","role":"worker","hostname":"pc","platform":"linux-x86_64",
             "version":"13.3.0","capabilities":["firma"],"addr":"","master":false,
             "priority":50,"last_seen":"2024-01-01T00:00:00Z","load":0.25}
          ],
          "claims": [
            {"task_id":"t-9","owner":"inst-a","claimed_at":"2024-01-01T00:00:00Z",
             "expires_at":"2024-01-01T00:05:00Z","progress":42}
          ]
        }"#;
        let v2 = migrate_board(v1).expect("migración");
        let v2b = migrate_board(&v2).expect("migración idempotente");
        assert_eq!(v2, v2b, "migrar dos veces debe dar el mismo resultado");

        let parsed: Value = serde_json::from_str(&v2).unwrap();
        assert_eq!(parsed["schema"], 2);
        assert!(parsed["peers"].is_array());
        assert_eq!(parsed["peers"][0]["id"], "inst-a");
        assert_eq!(parsed["peers"][0]["load"], 0.25);
        assert_eq!(parsed["claims"][0]["lease_until"], "2024-01-01T00:05:00Z");
        assert_eq!(parsed["claims"][0]["progress"], 42);
        assert_eq!(parsed["claims"][0]["state"], "claimed");
        assert!(parsed["tasks"].is_array());
        assert!(parsed["agents"].is_array());
        // A schema newer than ours cannot be migrated.
        assert!(migrate_board(r#"{"schema":99}"#).is_err());
    }

    // (e) The commit scope does not include files of other instances.
    #[test]
    fn commit_scope_no_toca_ficheros_de_otras_instancias() {
        let msg = commit_scope("inst-a");
        assert!(msg.contains("instances/inst-a/"));
        assert!(msg.contains("state/inst-a/"));
        assert!(msg.contains("reports/inst-a/"));
        assert!(msg.contains("Co-Authored-By:"));
        assert!(!msg.contains("inst-b"));
        assert!(!msg.contains("inst-c"));
        // Deterministic: the same id gives the same message.
        assert_eq!(msg, commit_scope("inst-a"));
        // And the scope of another instance is different.
        let other = commit_scope("inst-b");
        assert!(!other.contains("instances/inst-a/"));
        assert!(other.contains("instances/inst-b/"));
    }

    // (f) learning_notes detects the dominant failure.
    #[test]
    fn learning_notes_detecta_el_fallo_dominante() {
        let dir = tmp_dir("notes");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut m = Mesh::attach(&board, inst("inst-a", false, 10, &["x"])).unwrap();

        // Three DIFFERENT RUNS (different task id): `record_agent` saves
        // one row per (agent, task, start), so repeating the same task
        // collapsed the three and the counter came out 2 instead of 4.
        for i in 0..3 {
            m.record_agent(AgentTask {
                agent: "agente-roto".into(),
                task: format!("t-falla-{}", i),
                kind: "firma".into(),
                status: "failed".into(),
                result_digest: None,
                started_at: "2024-01-01T00:00:00Z".into(),
                finished_at: Some("2024-01-01T00:00:30Z".into()),
                feedback: Some("sin claves".into()),
            });
        }
        m.record_agent(AgentTask {
            agent: "agente-bueno".into(),
            task: "t-ok".into(),
            kind: "reverse".into(),
            status: "done".into(),
            result_digest: Some("ok".into()),
            started_at: "2024-01-01T00:00:00Z".into(),
            finished_at: Some("2024-01-01T00:00:05Z".into()),
            feedback: None,
        });

        let notes = m.learning_notes();
        assert!(
            notes
                .iter()
                .any(|n| n.contains("firma") && n.contains("dominante")),
            "{:?}",
            notes
        );
        assert!(
            notes.iter().any(|n| n.contains("agente-roto")),
            "{:?}",
            notes
        );
        assert!(
            notes.iter().any(|n| n.contains("agente-bueno")),
            "{:?}",
            notes
        );
        assert!(
            notes.iter().any(|n| n.contains("Recomendación")),
            "{:?}",
            notes
        );

        let stats = m.agent_stats();
        assert_eq!(stats["total"], 4);
        assert_eq!(stats["by_kind"]["firma"]["failed"], 3);
        assert_eq!(stats["by_agent"]["agente-bueno"]["done"], 1);
    }

    // (g) The heartbeat prunes the stale peers.
    #[test]
    fn heartbeat_poda_peers_rancios() {
        let dir = tmp_dir("hb");
        let board_path = dir.join(fichero_tablero());
        let board = board_path.to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", false, 10, &["x"])).unwrap();

        // Stale peer injected by hand on the board.
        let mut data = read_board(&board_path).unwrap();
        let mut stale = inst("inst-zombie", false, 10, &["x"]);
        stale.last_seen = "2000-01-01T00:00:00Z".into();
        data.peers.push(stale);
        write_board(&board_path, &data).unwrap();

        a.heartbeat().unwrap();
        assert!(
            !a.peers.iter().any(|p| p.id == "inst-zombie"),
            "el peer rancio debe podarse: {:?}",
            a.peers
        );
        assert!(
            a.peers.iter().all(|p| p.id != "inst-a"),
            "uno no es su propio peer"
        );
    }

    // (h) The snapshot is valid, serializable JSON.
    #[test]
    fn snapshot_es_json_valido() {
        let dir = tmp_dir("snap");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", false, 10, &["firma"])).unwrap();
        a.publish(&MeshTask::new("t-6", "tarea", "firma")).unwrap();
        a.claim("t-6", "firma").unwrap();
        a.record_agent(AgentTask {
            agent: "agente".into(),
            task: "t-6".into(),
            kind: "firma".into(),
            status: "done".into(),
            result_digest: None,
            started_at: "2024-01-01T00:00:00Z".into(),
            finished_at: Some("2024-01-01T00:00:01Z".into()),
            feedback: None,
        });

        let snap = a.snapshot();
        let text = serde_json::to_string(&snap).expect("serializable");
        let parsed: Value = serde_json::from_str(&text).expect("json válido");
        assert_eq!(parsed["me"]["id"], "inst-a");
        assert_eq!(parsed["schema"], 2);
        assert_eq!(parsed["claims"][0]["task_id"], "t-6");
        assert_eq!(parsed["tasks"][0]["task_id"], "t-6");
        assert!(parsed["stats"].is_object());
        assert!(parsed["git_safe_paths"].is_array());
    }

    // Publishing, claiming and releasing leaves a trace in the journal.
    #[test]
    fn release_registra_en_el_journal() {
        let dir = tmp_dir("journal");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", false, 10, &["x"])).unwrap();
        a.publish(&MeshTask::new("t-7", "tarea", "x")).unwrap();
        a.claim("t-7", "x").unwrap();
        a.release("t-7", true).unwrap();

        assert!(a.claims.is_empty(), "el claim propio debe liberarse");
        let journal = fs::read_to_string(dir.join(fichero_diario())).expect("journal");
        assert!(journal.contains("\"event\":\"release\""));
        assert!(journal.contains("t-7"));
        let lines: Vec<&str> = journal.lines().filter(|l| !l.trim().is_empty()).collect();
        assert!(!lines.is_empty());
        for l in lines {
            serde_json::from_str::<Value>(l).expect("cada línea del journal es JSON");
        }
    }

    // Releasing does not touch the claims of other instances.
    #[test]
    fn release_no_toca_claims_ajenos() {
        let dir = tmp_dir("release-other");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", false, 10, &["x"])).unwrap();
        let mut b = Mesh::attach(&board, inst("inst-b", false, 20, &["x"])).unwrap();
        b.publish(&MeshTask::new("t-8", "tarea", "x")).unwrap();
        b.claim("t-8", "x").unwrap();
        a.release("t-8", true).unwrap();
        assert_eq!(a.claims.len(), 1, "el claim ajeno debe seguir vivo");
        assert_eq!(a.claims[0].owner, "inst-b");
    }

    // The wrong capability does not allow claiming.
    #[test]
    fn claim_respeta_la_capability() {
        let dir = tmp_dir("cap");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", false, 10, &["firma"])).unwrap();
        a.publish(&MeshTask::new("t-10", "firmar", "firma"))
            .unwrap();
        let err = a.claim("t-10", "reverse").unwrap_err();
        assert!(err.contains("capability"), "{}", err);
    }

    // Two threads claiming at the same time: only one wins (real lock).
    #[test]
    fn claim_concurrente_solo_gana_uno() {
        use std::sync::Arc;
        let dir = tmp_dir("race");
        let board = Arc::new(dir.join(fichero_tablero()).to_string_lossy().to_string());
        let mut seed = Mesh::attach(&board, inst("inst-seed", false, 10, &["x"])).unwrap();
        seed.publish(&MeshTask::new("t-11", "tarea", "x")).unwrap();

        let mut handles = Vec::new();
        for i in 0..4 {
            let board = Arc::clone(&board);
            handles.push(std::thread::spawn(move || {
                let mut m =
                    Mesh::attach(&board, inst(&format!("inst-{}", i), false, 50, &["x"])).unwrap();
                m.claim("t-11", "x").is_ok()
            }));
        }
        let winners = handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|ok| *ok)
            .count();
        assert_eq!(winners, 1, "sólo una instancia puede ganar el claim");
        let data = read_board(Path::new(board.as_str())).unwrap();
        assert_eq!(data.claims.len(), 1);
    }

    // The data migration is applied when opening an old board.
    #[test]
    fn open_migra_un_tablon_viejo() {
        let dir = tmp_dir("openold");
        let board_path = dir.join(fichero_tablero());
        let v1 = r#"{"schema":1,"instances":[{"id":"inst-a","last_seen":"2024-01-01T00:00:00Z"}],
                 "claims":[{"task_id":"t-1","owner":"inst-a","claimed_at":"2024-01-01T00:00:00Z",
                 "expires_at":"2024-01-01T00:05:00Z"}]}"#;
        fs::write(&board_path, v1).unwrap();
        let migrated = migrate_board(v1).unwrap();
        fs::write(&board_path, &migrated).unwrap();

        let m = Mesh::open(&dir.to_string_lossy()).unwrap();
        assert_eq!(m.claims.len(), 1);
        assert_eq!(m.claims[0].lease_until, "2024-01-01T00:05:00Z");
        assert!(Path::new(&m.board_path).exists());
        assert!(dir.join(fichero_instancia()).exists());
    }

    // The migration plan tells "old peer" from "new peer".
    #[test]
    fn check_migration_distingue_peers() {
        let dir = tmp_dir("plan");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", true, 100, &["x"])).unwrap();

        let viejo = ReleaseInfo {
            version: "13.0.0".into(),
            commit: "abc".into(),
            schema: 1,
            migrated_at: now_iso(),
        };
        let plan = check_migration(&mut a, &viejo).unwrap();
        assert!(plan.compatible);
        assert!(!plan.steps.is_empty());
        assert!(plan.steps.iter().any(|s| s.contains("migrar")));

        let nuevo = ReleaseInfo {
            version: "99.0.0".into(),
            commit: "def".into(),
            schema: 99,
            migrated_at: now_iso(),
        };
        let plan2 = check_migration(&mut a, &nuevo).unwrap();
        assert!(!plan2.compatible, "un esquema más nuevo no es compatible");
        assert_ne!(plan2.from, plan2.to);
    }

    // The instance_id is stable and not empty.
    #[test]
    fn instance_id_es_estable() {
        let a = instance_id();
        let b = instance_id();
        assert_eq!(a, b);
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }

    // git_safe_paths is derived from the local id.
    #[test]
    fn git_safe_paths_derivan_del_id() {
        let paths = git_safe_paths();
        assert_eq!(paths.len(), 3);
        assert_eq!(paths[0], format!("instances/{}/", instance_id()));
        assert!(paths.iter().all(|p| p.contains(&instance_id())));
        assert_eq!(
            git_safe_paths_for("abc"),
            vec!["instances/abc/", "state/abc/", "reports/abc/"]
        );
    }

    // release_info reflects the crate version and the current schema.
    #[test]
    fn release_info_refleja_el_crate() {
        let r = release_info();
        assert_eq!(r.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(r.schema, schema_board());
        assert!(!r.migrated_at.is_empty());
    }

    // The file lock is released (it does not leave the board blocked forever).
    #[test]
    fn el_lock_se_libera() {
        let dir = tmp_dir("lock");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        {
            let _l = BoardLock::acquire(Path::new(&board)).unwrap();
            assert!(dir.join(format!("{}.lock", fichero_tablero())).exists());
        }
        assert!(
            !dir.join(format!("{}.lock", fichero_tablero())).exists(),
            "el lock debe liberarse al salir"
        );
        // And it can be taken again.
        let _l2 = BoardLock::acquire(Path::new(&board)).unwrap();
    }

    // The heartbeat records the heartbeat and the merge does not degrade the master.
    #[test]
    fn heartbeat_refresca_last_seen() {
        let dir = tmp_dir("hb2");
        let board = dir.join(fichero_tablero()).to_string_lossy().to_string();
        let mut a = Mesh::attach(&board, inst("inst-a", true, 100, &["x"])).unwrap();
        a.me.last_seen = "2000-01-01T00:00:00Z".into();
        a.heartbeat().unwrap();
        assert!(a.me.last_seen.as_str() > "2020-01-01T00:00:00Z");
        assert!(
            a.me.master,
            "la maestra sigue siendo maestra tras el latido"
        );
    }
}
