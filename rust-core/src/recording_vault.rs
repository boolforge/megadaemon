//! Call recording manager (BCR-GUI style) in Rust.
//!
//! **Legal scope (important):** this module **does not record**. Recording
//! is done by the **native Samsung** recorder, which in Europe **notifies the
//! other party** (mandatory: Art. 197 CP + GDPR in Spain). Silently recording
//! a third party without their consent is a crime. What we do is
//! **manage** what is already recorded:
//!
//! 1. **Inventory**: list recordings with size, date, and SHA-256.
//! 2. **Package**: prepare the encrypted *pack* for the vault (AES-256-GCM).
//! 3. **Transcribe**: leave the *hook* toward an ASR (the audio is sent to a
//!    configurable external service; the module does not have an ASR engine).
//! 4. **Upload**: chunked Drive upload plan (resumable, without local
//!    copies) by reusing the streaming client.
//!
//! Interoperability note: it does **not** integrate with BCR (open-source recorder)
//! because they are separate systems and collide with each other (BCR itself warns about this):
//! either the native Samsung recorder or BCR, never both.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::drive_client::{chunk_plan, DriveChunkRange, DriveTarget};

/// Metadata for a recording.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordingMeta {
    /// Absolute path on mobile.
    pub path: String,
    /// File name.
    pub name: String,
    /// Size in bytes.
    pub size: u64,
    /// SHA-256 of the content (MANIFEST key).
    pub sha256: String,
    /// Modification timestamp (epoch, seconds).
    pub modified: Option<i64>,
    /// Transcript if there is a `.txt`/`srt`/`vtt` alongside it.
    pub transcript: Option<String>,
}

/// Transcript extensions looked for alongside the audio.
pub const TRANSCRIPT_EXTENSIONS: [&str; 3] = ["txt", "srt", "vtt"];

/// Audio extensions considered recordings.
pub const AUDIO_EXTENSIONS: [&str; 6] = ["m4a", "mp4", "aac", "amr", "3gp", "ogg"];

/// Is it a recording audio file?
pub fn is_recording_file(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    AUDIO_EXTENSIONS.contains(&ext.as_str())
}

/// Is it a transcription file?
pub fn is_transcript_file(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    TRANSCRIPT_EXTENSIONS.contains(&ext.as_str())
}

/// SHA-256 of a file (streaming, without loading it into memory).
pub fn sha256_file(path: &str) -> Result<String, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("no se puede abrir {path}: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("error leyendo {path}: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Inventories the recordings in a directory (recursive, read-only).
///
/// Also looks for transcripts alongside the audio and associates them.
pub fn scan_recordings(dir: &str) -> Result<Vec<RecordingMeta>, String> {
    let mut out: Vec<RecordingMeta> = Vec::new();
    scan_dir(dir, dir, &mut out, 0)?;
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn scan_dir(
    root: &str,
    dir: &str,
    out: &mut Vec<RecordingMeta>,
    depth: usize,
) -> Result<(), String> {
    if depth > 8 {
        return Err("árbol demasiado profundo".to_string());
    }
    let rd = std::fs::read_dir(dir).map_err(|e| format!("no se puede leer {dir}: {e}"))?;
    for entry in rd {
        let entry = entry.map_err(|e| format!("no se puede leer {dir}: {e}"))?;
        let path = entry.path();
        if path.is_dir() {
            scan_dir(root, &path.to_string_lossy(), out, depth + 1)?;
            continue;
        }
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if !is_recording_file(&name) {
            continue;
        }
        let meta = entry
            .metadata()
            .map_err(|e| format!("no se puede ver {}: {e}", path.display()))?;
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        let p = path.to_string_lossy().to_string();
        // transcription next: same name, text extension
        let transcript = path
            .parent()
            .map(|d| {
                let base = name.rsplit_once('.').map(|(b, _)| b).unwrap_or(&name);
                for ext in TRANSCRIPT_EXTENSIONS {
                    let cand = d.join(format!("{base}.{ext}"));
                    if cand.is_file() {
                        return std::fs::read_to_string(&cand).ok();
                    }
                }
                None
            })
            .flatten();
        out.push(RecordingMeta {
            sha256: sha256_file(&p)?,
            path: p,
            name,
            size: meta.len(),
            modified,
            transcript,
        });
    }
    Ok(())
}

/// An entry from the vault *pack*.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VaultEntry {
    /// Source file.
    pub source: String,
    /// Path inside the encrypted pack.
    pub dest: String,
    /// SHA-256 (MANIFEST key).
    pub sha256: String,
    /// Size in bytes.
    pub size: u64,
}

/// Prepares the vault *pack* for recordings.
///
/// Layout: `grabaciones/<YYYYMMDD>/<name>.m4a` + `grabaciones/<YYYYMMDD>/<name>.txt`
/// (the transcript if it exists). **The pack is encrypted** with AES-256-GCM
/// (`backup_vault::seal_dir_streaming`), so content leaves the mobile device
/// only in encrypted form.
pub fn vault_pack(recordings: &[RecordingMeta]) -> Vec<VaultEntry> {
    let mut out = Vec::new();
    for r in recordings {
        let day = r
            .modified
            .map(day_stamp)
            .unwrap_or_else(|| "sin-fecha".to_string());
        out.push(VaultEntry {
            source: r.path.clone(),
            dest: format!("grabaciones/{day}/{}.m4a", stem(&r.name)),
            sha256: r.sha256.clone(),
            size: r.size,
        });
        if let Some(t) = &r.transcript {
            out.push(VaultEntry {
                source: r.path.clone(),
                dest: format!("grabaciones/{day}/{}.txt", stem(&r.name)),
                sha256: sha256_text(t),
                size: t.len() as u64,
            });
        }
    }
    out
}

fn stem(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(b, _)| b.to_string())
        .unwrap_or_else(|| name.to_string())
}

fn day_stamp(epoch: i64) -> String {
    // Simple UTC (days since epoch) => YYYY-MM-DD
    let days = epoch.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn sha256_text(t: &str) -> String {
    let mut h = Sha256::new();
    h.update(t.as_bytes());
    hex(&h.finalize())
}

/// Transcription backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TranscriptionBackend {
    /// No transcription (only the encrypted audio is kept in the vault).
    None,
    /// OpenAI API-compatible service (`/v1/audio/transcriptions`).
    OpenAiCompat {
        /// Service base URL.
        endpoint: String,
        /// Model name.
        model: String,
    },
}

/// Transcription plan: what to send and where.
///
/// The module does **not** have an ASR engine: it prepares the request and returns what
/// must be sent (file + endpoint + model). The network call is made by the
/// executor (the daemon), with the credential in the secret store.
pub fn transcription_plan(rec: &RecordingMeta, backend: &TranscriptionBackend) -> Vec<String> {
    match backend {
        TranscriptionBackend::None => vec![format!(
            "Sin transcripción: se guarda sólo el audio cifrado ({})",
            rec.path
        )],
        TranscriptionBackend::OpenAiCompat { endpoint, model } => vec![
            format!("POST {endpoint}/v1/audio/transcriptions"),
            format!("modelo: {model}"),
            format!("fichero: {}", rec.path),
            format!("sha256 del audio: {}", rec.sha256),
            "cabecera Authorization: Bearer <clave del almacén de secretos>".to_string(),
        ],
    }
}

/// Plan for uploading recordings to Drive (in chunks, without local copies).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriveUploadItem {
    /// Local file.
    pub source: String,
    /// Name in Drive.
    pub name: String,
    /// Total size.
    pub size: u64,
    /// Chunks to upload.
    pub chunks: Vec<DriveChunkRange>,
}

/// Prepares to upload the recordings to Drive.
///
/// Reuses the streaming client's chunk plan (256 KiB multiples), so
/// the **resumable** upload and SHA-256 verification are the same.
pub fn drive_upload_plan(
    recordings: &[RecordingMeta],
    folder_id: &str,
    chunk_size: u64,
) -> Vec<DriveUploadItem> {
    let _ = DriveTarget::folder(folder_id);
    recordings
        .iter()
        .map(|r| DriveUploadItem {
            source: r.path.clone(),
            name: r.name.clone(),
            size: r.size,
            chunks: chunk_plan(r.size, chunk_size),
        })
        .collect()
}

/// Summary for the block report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VaultReport {
    /// Number of recordings.
    pub count: usize,
    /// Total bytes.
    pub total_bytes: u64,
    /// Recordings with a transcript.
    pub with_transcript: usize,
    /// MANIFEST SHA-256 (hash of the hashes, in order).
    pub manifest_sha256: String,
}

/// Build the vault report from the inventory.
pub fn vault_report(recordings: &[RecordingMeta]) -> VaultReport {
    let mut h = Sha256::new();
    for r in recordings {
        h.update(r.sha256.as_bytes());
    }
    VaultReport {
        count: recordings.len(),
        total_bytes: recordings.iter().map(|r| r.size).sum(),
        with_transcript: recordings.iter().filter(|r| r.transcript.is_some()).count(),
        manifest_sha256: hex(&h.finalize()),
    }
}
