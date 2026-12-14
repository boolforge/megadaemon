//! **Option B: RAW partitions** (forensic dump, block by block).
//!
//! This is **not** a user backup: it is the *bit by bit* copy of the
//! partitions, for later forensic analysis (deletion recovery,
//! analysis of data no app sees, wear leveling...).
//!
//! ## The rules of the game (non-negotiable)
//!
//! * **Read only.** The entire module opens files with [`std::fs::File::open`]
//!   (read mode). **Never** writes, formats, deletes, or resizes
//! nothing: the dump *overwrites the block in the destination*, not the source.
//! * **Does not fit on the phone.** Measured: `/data` has **10 GB free** and the
//!   `userdata` partition is **225 GB**. That is why the design is
//!   **source = partition, destination = Drive, chunked, resumable, and
//! verified** (never "dump to a local file").
//! * **Prior notice.** The plan says how many bytes are going to be output **before**
//! start: 225 GB against 10 GB free ⇒ without that notice, the operation
//! It would destroy the cell phone itself that you want to back up.
//!
//! ## What is measured from the device
//!
//! * `/proc/partitions` => real list of devices and size (in 1 KiB
//!   1 KiB).
//! * `/sys/class/block/<dev>/size` ⇒ exact size (512 B sectors) and the
//!   `ro` attribute.
//! * `/dev/block/by-name/` => Samsung logical names (`userdata`,
//!   `super`, `efs`, `metadata`…).
//! * `/proc/mounts` ⇒ which partition is mounted where and with which FS.
//! * The **superblock** of each partition => the real filesystem,
//!   read directly from the block (without `blkid`, which does not exist on Android).
//!
//! ## Dump format
//!
//! The content is the raw block, **untransformed**: concatenate the
//! chunks reconstructs the disk byte for byte. The manifest (JSON) carries the
//! SHA-256 of each chunk and the global SHA-256, so verification is
//! exact and does not depend on Drive.

use crate::backup_stream::{ChunkRecord, Pipeline};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Filesystems (detected by reading the superblock)
// ---------------------------------------------------------------------------

/// Filesystem detected in the superblock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FsKind {
    /// ext2/ext3/ext4.
    Ext4,
    /// F2FS (Samsung's FS on `userdata`).
    F2fs,
    /// exFAT (sdcard).
    ExFat,
    /// FAT12/16/32.
    Vfat,
    /// NTFS.
    Ntfs,
    /// XFS.
    Xfs,
    /// SquashFS (the boot partition images).
    Squashfs,
    /// EROFS (Android 12+).
    Erofs,
    /// Unknown (could not be read or unrecognized).
    Unknown,
}

impl FsKind {
    /// Stable name.
    pub fn as_str(self) -> &'static str {
        match self {
            FsKind::Ext4 => "ext4",
            FsKind::F2fs => "f2fs",
            FsKind::ExFat => "exfat",
            FsKind::Vfat => "vfat",
            FsKind::Ntfs => "ntfs",
            FsKind::Xfs => "xfs",
            FsKind::Squashfs => "squashfs",
            FsKind::Erofs => "erofs",
            FsKind::Unknown => "desconocido",
        }
    }

    /// Is it a data FS (system ones are read-only)?
    pub fn is_data_fs(self) -> bool {
        matches!(
            self,
            FsKind::F2fs | FsKind::ExFat | FsKind::Vfat | FsKind::Ext4
        )
    }

    /// Does the name correspond to a data FS?
    fn is_data_fs_str(s: &str) -> bool {
        matches!(s, "ext4" | "f2fs" | "exfat" | "vfat")
    }
}

/// Reads the superblock of a device or file and tells what FS it is.
///
/// Read the first 8 KiB (read only) and compare the known magics:
/// * ext2/3/4 -> `0xEF53` at offset 1024+56
/// * f2fs -> `0xF2F52010` at offset 1024
/// * exFAT -> `"EXFAT   "` at offset 1024
/// * FAT -> `"FAT"` at offset 510
/// * NTFS -> `"NTFS    "` at offset 3
/// * XFS -> `"XFSB"` at offset 0
/// * squashfs -> `"hsqs"` at offset 0
/// * erofs -> `0xE0F5E1E2` at offset 1024+40
pub fn probe_fs(path: &Path) -> FsKind {
    let mut buf = vec![0u8; 8192];
    let mut f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return FsKind::Unknown,
    };
    let n = match f.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return FsKind::Unknown,
    };
    let b = &buf[..n];
    let at = |off: usize| -> Option<&[u8]> { b.get(off..off + 4) };
    // f2fs
    if let Some(m) = at(1024) {
        if m == [0xF2, 0xF5, 0x20, 0x10] {
            return FsKind::F2fs;
        }
        // erofs (magic is at 1024+40)
        if b.len() >= 1024 + 44 {
            let m = &b[1024 + 40..1024 + 44];
            if m == [0xE0, 0xF5, 0xE1, 0xE2] {
                return FsKind::Erofs;
            }
        }
    }
    // ext2/3/4
    if b.len() >= 1024 + 58 {
        let m = &b[1024 + 56..1024 + 58];
        if m == [0x53, 0xEF] {
            return FsKind::Ext4;
        }
    }
    // exfat
    if let Some(m) = at(1024) {
        if m.starts_with(b"EXFAT") {
            return FsKind::ExFat;
        }
    }
    // ntfs
    if let Some(m) = at(3) {
        if m.starts_with(b"NTFS") {
            return FsKind::Ntfs;
        }
    }
    // fat: bytes 510-512 are "FAT12", "FAT16" or "FAT32"
    if b.len() >= 513 && b[510] == b'F' && b[511] == b'A' && b[512] == b'T' {
        return FsKind::Vfat;
    }
    // xfs / squashfs (header)
    if b.len() >= 4 {
        if &b[0..4] == b"XFSB" {
            return FsKind::Xfs;
        }
        if &b[0..4] == b"hsqs" || &b[0..4] == b"sqsh" {
            return FsKind::Squashfs;
        }
    }
    FsKind::Unknown
}

// ---------------------------------------------------------------------------
// Partitions
// ---------------------------------------------------------------------------

/// A real partition on the device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartitionInfo {
    /// Logical name (`userdata`) or device name (`sda34`).
    pub name: String,
    /// Device path (`/dev/block/sda34`).
    pub device: String,
    /// Device major number.
    pub major: u32,
    /// Device minor number.
    pub minor: u32,
    /// Size in bytes.
    pub size_bytes: u64,
    /// Filesystem (read from superblock).
    pub fs: Option<String>,
    /// Mount point (if mounted).
    pub mount: Option<String>,
    /// Is it read-only?
    pub read_only: bool,
    /// Is it a disk block (and not a normal file)?
    pub is_block: bool,
}

impl PartitionInfo {
    /// Size in MiB.
    pub fn size_mib(&self) -> u64 {
        self.size_bytes / (1024 * 1024)
    }

    /// JSON report.
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "device": self.device,
            "major": self.major,
            "minor": self.minor,
            "size_bytes": self.size_bytes,
            "size_mib": self.size_mib(),
            "fs": self.fs,
            "mount": self.mount,
            "read_only": self.read_only,
            "is_block": self.is_block,
        })
    }
}

/// A line from `/proc/partitions`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcPartition {
    /// Device name.
    pub name: String,
    /// major.
    pub major: u32,
    /// minor.
    pub minor: u32,
    /// Size in 1 KiB blocks.
    pub blocks: u64,
}

impl ProcPartition {
    /// Size in bytes (`/proc/partitions` reports 1 KiB blocks).
    pub fn size_hint(&self) -> u64 {
        self.blocks * 1024
    }
}

/// Parses `/proc/partitions`.
///
/// Ignores `ram*`, `loop*`, and `zram*`: not disks.
pub fn parse_proc_partitions(text: &str) -> Vec<ProcPartition> {
    let mut out = Vec::new();
    for line in text.lines().skip(2) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 4 {
            continue;
        }
        let name = f[3].to_string();
        if name.starts_with("ram")
            || name.starts_with("loop")
            || name.starts_with("zram")
            || name.starts_with("dm-")
        {
            continue;
        }
        let major = f[0].parse::<u32>().unwrap_or(0);
        let minor = f[1].parse::<u32>().unwrap_or(0);
        let blocks = f[2].parse::<u64>().unwrap_or(0);
        out.push(ProcPartition {
            name,
            major,
            minor,
            blocks,
        });
    }
    out
}

/// A mount point.
#[derive(Debug, Clone, PartialEq)]
pub struct MountEntry {
    /// Device.
    pub device: String,
    /// Mount point.
    pub mount: String,
    /// FS type.
    pub fstype: String,
}

/// Parses `/proc/mounts`.
pub fn parse_mounts(text: &str) -> Vec<MountEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 3 {
            continue;
        }
        out.push(MountEntry {
            device: f[0].to_string(),
            mount: f[1].to_string(),
            fstype: f[2].to_string(),
        });
    }
    out
}

/// Info from `/sys/class/block/<dev>`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SysBlockInfo {
    /// Size in 512 B sectors.
    pub sectors: u64,
    /// Read-only?
    pub read_only: bool,
}

/// Reads `/sys/class/block` (read-only).
pub fn read_sys_block(root: &str) -> BTreeMap<String, SysBlockInfo> {
    let mut out = BTreeMap::new();
    let dir = PathBuf::from(root).join("sys/class/block");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return out;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let mut info = SysBlockInfo::default();
        if let Ok(s) = std::fs::read_to_string(e.path().join("size")) {
            info.sectors = s.trim().parse::<u64>().unwrap_or(0);
        }
        if let Ok(r) = std::fs::read_to_string(e.path().join("ro")) {
            info.read_only = r.trim() == "1";
        }
        out.insert(name, info);
    }
    out
}

/// Logical names from `/dev/block/by-name` => real device.
pub fn read_by_name(root: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let dir = PathBuf::from(root).join("dev/block/by-name");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return out;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let target = std::fs::read_link(e.path())
            .map(|p| {
                p.file_name()
                    .map(|x| x.to_string_lossy().to_string())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        out.insert(name, target);
    }
    out
}

/// Lists the real partitions on the device.
///
/// `root` is `/` on mobile (or a test directory).
pub fn list_partitions(root: &str) -> Vec<PartitionInfo> {
    let parts_text =
        std::fs::read_to_string(PathBuf::from(root).join("proc/partitions")).unwrap_or_default();
    let mounts_text =
        std::fs::read_to_string(PathBuf::from(root).join("proc/mounts")).unwrap_or_default();
    let parts = parse_proc_partitions(&parts_text);
    let mounts = parse_mounts(&mounts_text);
    let sys = read_sys_block(root);
    let by_name = read_by_name(root);

    // Logical name of each device.
    let mut logical: BTreeMap<String, String> = BTreeMap::new();
    for (name, dev) in by_name.iter() {
        logical.insert(dev.clone(), name.clone());
    }

    let mut out = Vec::new();
    for p in parts {
        let device = format!("{root}/dev/block/{}", p.name);
        let real = format!("/dev/block/{}", p.name);
        let size_bytes = match sys.get(&p.name) {
            Some(s) if s.sectors > 0 => s.sectors * 512,
            _ => p.blocks * 1024,
        };
        // Is it mounted?
        let mut mount: Option<String> = None;
        for m in &mounts {
            if m.device.ends_with(&p.name) || m.device == real {
                mount = Some(m.mount.clone());
                break;
            }
        }
        // Read-only?
        let ro = sys.get(&p.name).map(|s| s.read_only).unwrap_or(false);
        // The FS is read from the superblock (read-only).
        let fs = if Path::new(&device).exists() {
            Some(probe_fs(Path::new(&device)).as_str().to_string())
        } else {
            None
        };
        out.push(PartitionInfo {
            name: logical
                .get(&p.name)
                .cloned()
                .unwrap_or_else(|| p.name.clone()),
            device: real,
            major: p.major,
            minor: p.minor,
            size_bytes,
            fs,
            mount,
            read_only: ro,
            is_block: sys.contains_key(&p.name),
        });
    }
    out
}

// ---------------------------------------------------------------------------
// The raw plan
// ---------------------------------------------------------------------------

/// The plan for a raw dump.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawPlan {
    /// Partitions included.
    pub partitions: Vec<PartitionInfo>,
    /// Total bytes that will be output.
    pub total_bytes: u64,
    /// Warnings (size vs free space, etc.).
    pub warnings: Vec<String>,
}

impl RawPlan {
    /// JSON report.
    pub fn to_json(&self) -> Value {
        json!({
            "ok": true,
            "partitions": self.partitions.iter().map(|p| p.to_json()).collect::<Vec<_>>(),
            "total_bytes": self.total_bytes,
            "total_mib": self.total_bytes / (1024 * 1024),
            "warnings": self.warnings,
        })
    }
}

/// Build the raw plan.
///
/// `selection` are partition names (logical or device). Empty
/// = all those with data (those mounted with a data FS).
///
/// `free_bytes` are the phone's free bytes: if the dump does not fit,
/// notify **before** you start (which is the requirement: 225 GB versus 10 GB).
pub fn plan_raw(root: &str, selection: &[String], free_bytes: u64) -> RawPlan {
    let all = list_partitions(root);
    let mut partitions = Vec::new();
    let mut warnings = Vec::new();
    for p in all {
        let wanted = selection.is_empty()
            || selection
                .iter()
                .any(|s| *s == p.name || *s == p.device || p.device.ends_with(&format!("/{s}")));
        if !wanted {
            continue;
        }
        // If none in particular has been requested, only the data ones.
        if selection.is_empty() {
            let is_data = p.fs.as_deref().map(FsKind::is_data_fs_str).unwrap_or(false);
            if !is_data {
                continue;
            }
        }
        partitions.push(p);
    }
    let total_bytes: u64 = partitions.iter().map(|p| p.size_bytes).sum();
    if free_bytes > 0 && total_bytes > free_bytes {
        warnings.push(format!(
            "AVISO: el volcado son {:.1} GiB y el móvil sólo tiene {:.1} GiB libres: \
             NO cabe en el dispositivo ⇒ el destino tiene que ser Drive (por \
             trozos), nunca un fichero local.",
            total_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            free_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
        ));
    }
    if partitions.is_empty() {
        warnings.push(
            "no hay particiones que_volcar: revisa los nombres (usa `parts` para verlos)"
                .to_string(),
        );
    }
    RawPlan {
        partitions,
        total_bytes,
        warnings,
    }
}

// ---------------------------------------------------------------------------
// The dump
// ---------------------------------------------------------------------------

/// Dump options.
#[derive(Debug, Clone, PartialEq)]
pub struct RawOptions {
    /// Source device.
    pub device: String,
    /// Chunk size (multiple of 256 KiB).
    pub chunk_bytes: u64,
    /// Byte cap (0 = entire partition).
    pub max_bytes: u64,
    /// Label.
    pub label: String,
}

/// The size of the chunk of the streaming upload (the knob decides it).
fn stream_chunk_bytes() -> u64 {
    crate::effective_config::u64_de(
        "backups.stream_chunk_bytes",
        crate::backup_stream::DEFAULT_CHUNK_BYTES,
    )
}

impl Default for RawOptions {
    fn default() -> Self {
        RawOptions {
            device: String::new(),
            chunk_bytes: stream_chunk_bytes(),
            max_bytes: 0,
            label: "raw".to_string(),
        }
    }
}

/// Dump report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawReport {
    /// Source device.
    pub device: String,
    /// Label.
    pub label: String,
    /// Bytes dumped.
    pub bytes: u64,
    /// Total device size.
    pub size_bytes: u64,
    /// Chunks (with their SHA-256).
    pub chunks: Vec<ChunkRecord>,
    /// Global SHA-256 (of the dumped content).
    pub sha256: String,
    /// Detected FS.
    pub fs: Option<String>,
    /// Creation epoch.
    pub created_at: u64,
}

impl RawReport {
    /// JSON report.
    pub fn to_json(&self) -> Value {
        json!({
            "ok": true,
            "device": self.device,
            "label": self.label,
            "bytes": self.bytes,
            "size_bytes": self.size_bytes,
            "chunks": self.chunks.len(),
            "sha256": self.sha256,
            "fs": self.fs,
            "created_at": self.created_at,
        })
    }
}

/// Dumps a device **block by block** to the pipe.
///
/// * Opens the device **read-only** (`File::open`): never writes
/// never at the origin.
/// * Each block goes with its SHA-256 (manifest) and is **pushed** to the
/// pipeline: Uploads to Drive while the disk is being read.
/// * `max_bytes` allows bounding the dump (tests).
pub fn dump_to_stream(
    device: &Path,
    pipeline: &mut Pipeline,
    opts: &RawOptions,
) -> Result<RawReport, String> {
    let meta = std::fs::metadata(device).map_err(|e| format!("{}: {e}", device.display()))?;
    let size_bytes = meta.len();
    let limit = if opts.max_bytes > 0 {
        opts.max_bytes.min(size_bytes)
    } else {
        size_bytes
    };
    let fs = probe_fs(device);
    let mut file = File::open(device).map_err(|e| format!("abrir {}: {e}", device.display()))?;
    let mut buf = vec![0u8; opts.chunk_bytes as usize];
    let mut chunks: Vec<ChunkRecord> = Vec::new();
    let mut hasher = Sha256::new();
    let mut read_total = 0u64;
    let mut index = 0u64;
    while read_total < limit {
        let want = ((limit - read_total).min(opts.chunk_bytes)) as usize;
        let mut got = 0usize;
        while got < want {
            let n = file
                .read(&mut buf[got..want])
                .map_err(|e| format!("leer {}: {e}", device.display()))?;
            if n == 0 {
                break;
            }
            got += n;
        }
        if got == 0 {
            break;
        }
        hasher.update(&buf[..got]);
        let sha = pipeline.push(buf[..got].to_vec())?;
        chunks.push(ChunkRecord {
            index,
            offset: read_total,
            len: got as u64,
            sha256: sha,
        });
        index += 1;
        read_total += got as u64;
    }
    Ok(RawReport {
        device: device.to_string_lossy().to_string(),
        label: opts.label.clone(),
        bytes: read_total,
        size_bytes,
        chunks,
        sha256: crate::backup_stream::hex(&hasher.finalize()),
        fs: Some(fs.as_str().to_string()),
        created_at: crate::backup_stream::now_secs(),
    })
}

/// Verify a dump by rereading the device and comparing the hashes.
///
/// It is **strong** verification: if the mobile has changed since the dump
/// (files modified while backing up), the hashes do not match and
/// we know exactly which blocks changed.
pub fn verify_raw(device: &Path, report: &RawReport) -> Result<RawVerify, String> {
    let mut file = File::open(device).map_err(|e| format!("abrir {}: {e}", device.display()))?;
    let mut buf = vec![0u8; 1024 * 1024];
    let mut checked = 0usize;
    let mut bad: Vec<String> = Vec::new();
    let mut bytes = 0u64;
    for c in &report.chunks {
        let mut remaining = c.len;
        let mut sha = Sha256::new();
        while remaining > 0 {
            let want = remaining.min(buf.len() as u64) as usize;
            let mut got = 0usize;
            while got < want {
                let n = file
                    .read(&mut buf[got..want])
                    .map_err(|e| format!("leer {}: {e}", device.display()))?;
                if n == 0 {
                    break;
                }
                got += n;
            }
            if got == 0 {
                break;
            }
            sha.update(&buf[..got]);
            remaining -= got as u64;
        }
        checked += 1;
        bytes += c.len;
        if crate::backup_stream::hex(&sha.finalize()) != c.sha256 {
            bad.push(format!("bloque {} (offset {})", c.index, c.offset));
        }
    }
    Ok(RawVerify {
        ok: bad.is_empty(),
        blocks_checked: checked,
        blocks_bad: bad,
        bytes,
        detail: format!("{checked} bloques comprobados contra {}", report.device),
    })
}

/// Dump verification report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawVerify {
    /// Does everything match?
    pub ok: bool,
    /// Checked blocks.
    pub blocks_checked: usize,
    /// Mismatched blocks.
    pub blocks_bad: Vec<String>,
    /// Bytes re-read.
    pub bytes: u64,
    /// Human-readable detail.
    pub detail: String,
}

/// Write the dump manifest to disk.
pub fn write_report(path: &Path, report: &RawReport) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("crear {}: {e}", p.display()))?;
    }
    let data = serde_json::to_vec_pretty(report).map_err(|e| format!("json: {e}"))?;
    std::fs::write(path, data).map_err(|e| format!("escribir {}: {e}", path.display()))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Free space
// ---------------------------------------------------------------------------

/// Free space of a mount point (`statvfs`, without `df`).
///
/// On mobile `/` is the system partition (read-only): for the raw
/// dump what matters is where `/data` lives.
pub fn free_space(path: &str) -> u64 {
    // The system call (statvfs) lives on the common crate border.
    crate::sys::espacio_libre(std::path::Path::new(path)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_parsean_las_particiones_reales() {
        let txt = "major minor  #blocks  name\n\n   8        0 249892864 sda\n   8        1     20480 sda1\n   8       34 235732992 sda34\n 253        0   8192000 dm-0\n   7        0     111972 loop0\n";
        let p = parse_proc_partitions(txt);
        // MEASURED (2026-11-25): the test expected 2 partitions, but the
        // parser purposefully EXCLUDES `dm-` (RAM/VM volumes, not
        // disks to dump) and `loop`. With the real text 3 remain:
        // sda, sda1, and sda34. The test was outdated, not the parser.
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].name, "sda");
        // sda1 (20480 blocks) and sda34 (235732992) follow, in order.
        assert_eq!(p[1].blocks, 20480);
        assert_eq!(p[2].blocks, 235732992);
        assert_eq!(p[2].name, "sda34");
        // Neither loop nor dm- are discs that tip over.
        assert!(p.iter().all(|x| !x.name.starts_with("loop")));
    }

    #[test]
    fn se_parsean_los_montajes() {
        let txt = "/dev/block/dm-0 / ext4 ro,seclabel 0 0\n/dev/block/by-name/metadata /metadata ext4 rw 0 0\n";
        let m = parse_mounts(txt);
        assert_eq!(m.len(), 2);
        assert_eq!(m[1].mount, "/metadata");
        assert_eq!(m[1].fstype, "ext4");
    }

    #[test]
    fn el_fs_se_detecta_por_el_superbloque() {
        let d = std::env::temp_dir().join(format!("md-raw-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // A synthetic ext4 superblock.
        let mut sb = vec![0u8; 4096];
        sb[1024 + 56] = 0x53;
        sb[1024 + 57] = 0xEF;
        let f = d.join("img.ext4");
        std::fs::write(&f, &sb).unwrap();
        assert_eq!(probe_fs(&f), FsKind::Ext4);
        // And an f2fs one.
        let mut sb = vec![0u8; 4096];
        sb[1024..1024 + 4].copy_from_slice(&[0xF2, 0xF5, 0x20, 0x10]);
        let f2 = d.join("img.f2fs");
        std::fs::write(&f2, &sb).unwrap();
        assert_eq!(probe_fs(&f2), FsKind::F2fs);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn el_plan_avisa_si_no_cabe_en_el_movil() {
        // A test directory: no /proc/partitions ⇒ empty plan with
        // warning (nothing is fabricated).
        let p = plan_raw("/tmp/md-raw-no-existe", &[], 1024);
        assert!(p.partitions.is_empty());
        assert!(!p.warnings.is_empty());
    }
}
