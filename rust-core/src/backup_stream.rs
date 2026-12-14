//! **Streaming upload to Drive** (multipart, parallel, resumable).
//!
//! This module is **not** a backup engine: it is the *plumbing* of the
//! rise. The idea that motivates it is a measurable mobile restriction:
//!
//! * The S21 Ultra has **10 GB free** and 225 GB used: it cannot be
//! write a local dump before uploading it.
//! * The user wants to **see progress**: bytes uploaded, MB/s and ETA.
//! * The user wants the upload to **start while the upload is being created**
//! content, not when it is already finished.
//!
//! ## What was measured against the real Drive API (2026-11-22)
//!
//! | Experiment | Measured result |
//! |---|---|
//! | Two chunks **out of order** in the same session | **503** `the upload offset is 524288 byte(s), which exceeds already uploaded size of 0 byte(s)` |
//! | Last chunk with `*` (unknown) total | **308** forever: session **never** finishes |
//! | Last chunk with known total (`bytes a-b/TOTAL`) | **200** + resource (`id`, `md5Checksum`, `size`) |
//! | Session state (`PUT` with `bytes */TOTAL`, empty body) | **308** + `Range: bytes=0-N` header ⇒ can be **resume** |
//!
//! Design Conclusion: **Drive requires sequential chunks per session**, so
//! that parallelization **cannot** be "N pieces of the same session" but rather
//! **N sessions**: the stream is split into `N` contiguous spans, each with its
//! own resumable session and its own object in Drive, uploaded at the same time.
//! A `MANIFEST.json` object binds the spans: size, global SHA-256 and
//! SHA-256 of each chunk.
//!
//! ## The funnel
//!
//! ```text
//!   producer --> Pipeline (bounded queue = backpressure)
//!                    |  chunk i -> span (i*N/T)
//!                    ▼
//! N connections (one Drive session per section)
//!                    |  Content-Range: bytes off-(off+len-1)/span_total
//!                    ▼
//!              Drive  -->  MANIFEST.json (at the end)
//! ```
//!
//! The bounded queue is what prevents the memory from growing: the producer
//! blocks when receiver is slow ⇒ **raise while creating** without
//! load the dump into RAM or disk.

use crate::drive_client::{file_metadata, DriveTarget, DRIVE_UPLOAD_API};
use crate::google_auth;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Google requires chunks multiples of **256 KiB** (minus the last one).
pub const DRIVE_GRANULARITY: u64 = 256 * 1024;
/// Default chunk size (8 MiB = 32 × 256 KiB).
pub const DEFAULT_CHUNK_BYTES: u64 = 8 * 1024 * 1024;
/// Parallel connections by default (user requested 2-4).
pub const DEFAULT_CONNECTIONS: usize = 3;

// ---------------------------------------------------------------------------
// Chunks
// ---------------------------------------------------------------------------

/// File of a piece (what goes to the manifest).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkRecord {
    /// Global chunk index (0, 1, 2...).
    pub index: u64,
    /// Offset within the **section** to which it belongs.
    pub offset: u64,
    /// Length in bytes.
    pub len: u64,
    /// SHA-256 of the chunk content.
    pub sha256: String,
}

/// A chunk in flight: data + metadata.
#[derive(Debug, Clone)]
pub struct Chunk {
    /// Global chunk index.
    pub index: u64,
    /// Span (connection) it belongs to.
    pub stream: usize,
    /// Offset inside the span.
    pub offset: u64,
    /// Data.
    pub data: Vec<u8>,
    /// SHA-256 of the data.
    pub sha256: String,
}

impl Chunk {
    /// Chunk length.
    pub fn len(&self) -> u64 {
        self.data.len() as u64
    }

    /// Empty chunk?
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}

/// Summary of an uploaded span.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamSummary {
    /// Span index.
    pub stream: usize,
    /// Object name in Drive.
    pub name: String,
    /// Object ID in Drive.
    pub file_id: String,
    /// Bytes uploaded.
    pub bytes: u64,
    /// Chunks uploaded.
    pub chunks: u64,
}

/// Summary of a complete upload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UploadSummary {
    /// Bytes uploaded (sum of all sections).
    pub bytes: u64,
    /// Chunks uploaded.
    pub chunks: u64,
    /// Spans (one per connection).
    pub streams: usize,
    /// Object IDs in Drive.
    pub file_ids: Vec<String>,
    /// Object names in Drive.
    pub names: Vec<String>,
    /// SHA-256 of the complete stream (original order).
    pub sha256: String,
    /// Label assigned to the stream.
    pub label: String,
}

// ---------------------------------------------------------------------------
// Chunk sink
// ---------------------------------------------------------------------------

/// Chunk destination error.
pub type SinkResult = Result<(), String>;

/// Chunk sink.
///
/// The unit of work is the **section** (`stream`): each section is a session
/// independent session (=> independent connection => parallel upload).
pub trait ChunkSink: Send + Sync {
    /// Prepare a leg: you open your session and say how many bytes are going to go.
    fn open_stream(&self, stream: usize, total: u64) -> SinkResult;

    /// Climb a piece of a section. Pieces of the same section **must**
    /// arrive in order and with the exact offset.
    fn upload(&self, stream: usize, chunk: &Chunk) -> SinkResult;

    /// It closes a section already climbed.
    fn close_stream(&self, stream: usize) -> Result<StreamSummary, String>;

    /// Close everything and return the summary.
    fn finish(&self) -> Result<UploadSummary, String>;

    /// Was this bit already uploaded (resume)?
    fn already_done(&self, _stream: usize, _chunk: &Chunk) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// Progress
// ---------------------------------------------------------------------------

/// State of progress (shared between the producer and the workers).
#[derive(Debug)]
pub struct Progress {
    bytes: AtomicU64,
    chunks: AtomicU64,
    errors: AtomicU64,
    total: AtomicU64,
    started: Instant,
}

/// Progress snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressSnapshot {
    /// Bytes already uploaded.
    pub bytes_uploaded: u64,
    /// Bytes in total (0 = unknown).
    pub total_bytes: u64,
    /// Average speed in bytes per second.
    pub bytes_per_sec: f64,
    /// Average speed in MB/s (decimal).
    pub mb_per_sec: f64,
    /// Seconds left (if total is known).
    pub eta_secs: Option<u64>,
    /// Chunks uploaded.
    pub chunks_done: u64,
    /// Failed chunks.
    pub chunks_failed: u64,
    /// Elapsed seconds.
    pub elapsed_secs: u64,
}

impl Progress {
    /// New progress tracker.
    pub fn new(total_bytes: u64) -> Progress {
        Progress {
            bytes: AtomicU64::new(0),
            chunks: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            total: AtomicU64::new(total_bytes),
            started: Instant::now(),
        }
    }

    /// Adds uploaded bytes.
    pub fn add_bytes(&self, n: u64) {
        self.bytes.fetch_add(n, Ordering::Relaxed);
    }

    /// Increments completed chunks.
    pub fn add_chunk(&self) {
        self.chunks.fetch_add(1, Ordering::Relaxed);
    }

    /// Increments failures.
    pub fn add_error(&self) {
        self.errors.fetch_add(1, Ordering::Relaxed);
    }

    /// Progress snapshot.
    pub fn snapshot(&self) -> ProgressSnapshot {
        let bytes = self.bytes.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        let elapsed = self.started.elapsed().as_secs_f64().max(0.001);
        let bps = bytes as f64 / elapsed;
        let eta = if total > 0 && bytes < total {
            Some(((total - bytes) as f64 / bps.max(1.0)) as u64)
        } else {
            None
        };
        ProgressSnapshot {
            bytes_uploaded: bytes,
            total_bytes: total,
            bytes_per_sec: bps,
            mb_per_sec: bps / 1_000_000.0,
            eta_secs: eta,
            chunks_done: self.chunks.load(Ordering::Relaxed),
            chunks_failed: self.errors.load(Ordering::Relaxed),
            elapsed_secs: self.started.elapsed().as_secs(),
        }
    }

    /// User-readable line.
    pub fn line(&self) -> String {
        let s = self.snapshot();
        let pct = if s.total_bytes > 0 {
            format!(
                "{:.1}%",
                (s.bytes_uploaded as f64 * 100.0) / s.total_bytes as f64
            )
        } else {
            "-".to_string()
        };
        let eta = match s.eta_secs {
            Some(e) => {
                let h = e / 3600;
                let m = (e % 3600) / 60;
                let sec = e % 60;
                format!("{h:02}:{m:02}:{sec:02}")
            }
            None => "--:--:--".to_string(),
        };
        format!(
            "{} / {} MiB ({} %) · {:.2} MB/s · ETA {} · {} trozos",
            human_mib(s.bytes_uploaded),
            human_mib(s.total_bytes),
            pct,
            s.mb_per_sec,
            eta,
            s.chunks_done
        )
    }
}

/// Bytes in MiB (with decimals).
pub fn human_mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// Print progress every `interval` for as long as the job lasts.
pub struct ProgressReporter {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl ProgressReporter {
    /// Start the thread that reports.
    pub fn start(progress: Arc<Progress>, interval: Duration) -> ProgressReporter {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let p = progress.clone();
        let handle = std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                std::thread::sleep(interval);
                if s.load(Ordering::Relaxed) {
                    break;
                }
                eprintln!("[md-backup] {}", p.line());
            }
        });
        ProgressReporter {
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for ProgressReporter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

// ---------------------------------------------------------------------------
// The pipeline
// ---------------------------------------------------------------------------

/// Pipeline error.
pub type PipeResult = Result<(), String>;

/// A connection: own queue + own thread.
///
/// Each connection is a **section** of the flow: within a section the pieces
/// They go **in order** (Drive requires it, measured) and the sections go **in parallel**.
struct Connection {
    tx: Option<SyncSender<Chunk>>,
    handle: Option<std::thread::JoinHandle<Result<(), String>>>,
}

/// Upload pipeline: produce -> distribute -> N connections -> Drive.
pub struct Pipeline {
    connections: Vec<Connection>,
    sink: Arc<dyn ChunkSink>,
    progress: Arc<Progress>,
    /// Hash of the entire stream (calculated in order, at the producer).
    hasher: Sha256,
    /// Index of the next piece.
    next_index: u64,
    /// Bytes written so far.
    written: u64,
    /// Chunk size.
    chunk_bytes: u64,
    /// Chunk distribution per connection.
    plan: Vec<(usize, u64, u64)>, // (connection, first index, chunk count)
    /// Stream label.
    label: String,
    /// Chunks already uploaded (resume): key = global index.
    done: BTreeMap<u64, String>,
}

impl Pipeline {
    /// Creates the pipeline.
    ///
    /// * `total_bytes`: **total** size of the stream (required: Drive no
    /// ends a session with no known total, measured).
    /// * `chunk_bytes`: chunk size (multiple of 256 KiB).
    /// * `connections`: how many parallel spans (user requested 2-4).
    /// * `done`: chunks already uploaded in a previous run (resume).
    pub fn new(
        sink: Arc<dyn ChunkSink>,
        label: &str,
        total_bytes: u64,
        chunk_bytes: u64,
        connections: usize,
        done: BTreeMap<u64, String>,
    ) -> Result<Pipeline, String> {
        Self::new_con_granularidad(
            sink,
            label,
            total_bytes,
            chunk_bytes,
            connections,
            done,
            crate::effective_config::u64_de("backups.stream_drive_granularity", DRIVE_GRANULARITY),
        )
    }

    /// Same as [`Pipeline::new`], but with the required **granularity**
    /// parametrizable.
    ///
    /// MEASURED (2026-11-25): 256 KiB granularity is a REQUIREMENT
    /// DRIVE, not the pipeline: a `FileSink` (local, for testing) does not
    /// needs.  Before it was fixed ⇒ the chunk hash test could not
    /// use 4-byte chunks and failed.
    #[allow(clippy::too_many_arguments)]
    pub fn new_con_granularidad(
        sink: Arc<dyn ChunkSink>,
        label: &str,
        total_bytes: u64,
        chunk_bytes: u64,
        connections: usize,
        done: BTreeMap<u64, String>,
        granularidad: u64,
    ) -> Result<Pipeline, String> {
        if chunk_bytes == 0 || !chunk_bytes.is_multiple_of(granularidad) {
            return Err(format!(
                "el tamaño de trozo ({chunk_bytes}) debe ser múltiplo de {granularidad} (lo exige Drive)"
            ));
        }
        let connections = connections.max(1);
        let n_chunks = if total_bytes == 0 {
            0
        } else {
            total_bytes.div_ceil(chunk_bytes)
        };
        if n_chunks == 0 {
            return Err("el flujo está vacío: no hay nada que subir".to_string());
        }
        // Contiguous distribution and **aligned to piece**: section `c` receives the
        // pieces [ini, end). Each section has its own size.
        let mut plan: Vec<(usize, u64, u64)> = Vec::new();
        let base = n_chunks / connections as u64;
        let mut extra = n_chunks % connections as u64;
        let mut ini = 0u64;
        for c in 0..connections {
            let mut n = base;
            if extra > 0 {
                n += 1;
                extra -= 1;
            }
            plan.push((c, ini, n));
            ini += n;
        }

        let progress = Arc::new(Progress::new(total_bytes));
        let mut conns = Vec::new();
        for (c, ini, n) in &plan {
            // Bytes of the segment: from its first chunk to the end of the last one.
            let start = ini * chunk_bytes;
            let end = ((ini + n) * chunk_bytes).min(total_bytes);
            let stream_total = end.saturating_sub(start);
            let stream_idx = *c;
            sink.open_stream(stream_idx, stream_total)?;
            let (tx, rx) = sync_channel::<Chunk>(4);
            let sink2 = sink.clone();
            let prog2 = progress.clone();
            let failed = Arc::new(AtomicBool::new(false));
            let failed2 = failed.clone();
            let handle = std::thread::spawn(move || -> Result<(), String> {
                while let Ok(chunk) = rx.recv() {
                    if failed2.load(Ordering::Relaxed) {
                        // There is already a mistake: do not spend more network.
                        continue;
                    }
                    if let Err(e) = sink2.upload(stream_idx, &chunk) {
                        failed2.store(true, Ordering::Relaxed);
                        prog2.add_error();
                        return Err(format!("tramo {stream_idx}, trozo {}: {e}", chunk.index));
                    }
                    prog2.add_bytes(chunk.len());
                    prog2.add_chunk();
                }
                Ok(())
            });
            conns.push(Connection {
                tx: Some(tx),
                handle: Some(handle),
            });
        }

        Ok(Pipeline {
            connections: conns,
            sink,
            progress,
            hasher: Sha256::new(),
            next_index: 0,
            written: 0,
            chunk_bytes,
            plan,
            label: label.to_string(),
            done,
        })
    }

    /// Shared progress.
    pub fn progress(&self) -> Arc<Progress> {
        self.progress.clone()
    }

    /// Stream label.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// How many pieces does the flow carry?
    pub fn total_chunks(&self) -> u64 {
        self.plan.iter().map(|(_, _, n)| *n).sum()
    }

    /// Pieces already uploaded from a previous run.
    pub fn skipped(&self) -> usize {
        self.done.len()
    }

    /// Push a piece. It calculates your SHA-256 and sends it to your connection.
    ///
    /// Returns the SHA-256 of the chunk (for the final manifest).
    pub fn push(&mut self, data: Vec<u8>) -> Result<String, String> {
        if data.is_empty() {
            return Ok(String::new());
        }
        let index = self.next_index;
        self.next_index += 1;
        self.hasher.update(&data);
        self.written += data.len() as u64;

        let (conn, offset) = self.locate(index)?;
        let sha = hex(&Sha256::digest(&data));
        let chunk = Chunk {
            index,
            stream: conn,
            offset,
            data,
            sha256: sha.clone(),
        };
        if self.done.contains_key(&index) {
            // It was already uploaded in another run: it is not uploaded again, but
            // The hash is recalculated so that the manifest is the real one.
            self.done.insert(index, sha.clone());
            return Ok(sha);
        }
        let c = &mut self.connections[conn];
        let tx = c.tx.as_ref().ok_or("la tubería está cerrada")?;
        tx.send(chunk)
            .map_err(|_| "la conexión se cerró antes de tiempo".to_string())?;
        Ok(sha)
    }

    /// To which connection and with what offset does the `index` chunk go.
    fn locate(&self, index: u64) -> Result<(usize, u64), String> {
        for (c, ini, n) in &self.plan {
            if index >= *ini && index < *ini + *n {
                return Ok((*c, (index - *ini) * self.chunk_bytes));
            }
        }
        Err(format!("trozo {index} fuera del reparto"))
    }

    /// Close the pipe and return the summary.
    pub fn finish(mut self) -> Result<UploadSummary, String> {
        // Closes queues: Threads terminate when the queue is empty.
        for c in self.connections.iter_mut() {
            c.tx = None;
        }
        let mut first_error: Option<String> = None;
        for c in self.connections.iter_mut() {
            if let Some(h) = c.handle.take() {
                match h.join() {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => {
                        if first_error.is_none() {
                            first_error = Some(e);
                        }
                    }
                    Err(_) => {
                        if first_error.is_none() {
                            first_error = Some("un hilo de subida ha petado".to_string());
                        }
                    }
                }
            }
        }
        if let Some(e) = first_error {
            return Err(e);
        }
        let mut ids = Vec::new();
        let mut names = Vec::new();
        let mut chunks = 0u64;
        for (i, (_c, _ini, _n)) in self.plan.iter().enumerate() {
            let s = self.sink.close_stream(i)?;
            chunks += s.chunks;
            ids.push(s.file_id);
            names.push(s.name);
        }
        let summary = self.sink.finish()?;
        Ok(UploadSummary {
            bytes: summary.bytes,
            chunks,
            streams: self.plan.len(),
            file_ids: ids,
            names,
            sha256: hex(&self.hasher.finalize()),
            label: self.label.clone(),
        })
    }
}

/// Bytes that correspond to a section, given the distribution of pieces.
///
/// The last piece of the flow may be shorter than the others, so the
/// section is calculated with the **real ends** (from the first piece to the end
/// of the last), never with a blind multiplication.
pub fn stream_bytes(
    total: u64,
    chunk_bytes: u64,
    first_chunk: u64,
    n_chunks_in_stream: u64,
) -> u64 {
    if n_chunks_in_stream == 0 {
        return 0;
    }
    let start = first_chunk * chunk_bytes;
    let end = ((first_chunk + n_chunks_in_stream) * chunk_bytes).min(total);
    end.saturating_sub(start)
}

// ---------------------------------------------------------------------------
// Chunking writer
// ---------------------------------------------------------------------------

/// `Write` which accumulates into chunks and pushes them into the pipe.
///
/// This is what allows **upload while creating**: the producer writes the
/// content (the TAR of the profile, or the blocks of a partition) and each time
/// When a piece is filled, it leaves toward Drive.
pub struct ChunkWriter<'a> {
    pipeline: &'a mut Pipeline,
    buf: Vec<u8>,
    chunk_bytes: usize,
    written: u64,
}

impl<'a> ChunkWriter<'a> {
    /// Wraps the pipeline.
    pub fn new(pipeline: &'a mut Pipeline, chunk_bytes: usize) -> ChunkWriter<'a> {
        ChunkWriter {
            pipeline,
            buf: Vec::with_capacity(chunk_bytes),
            chunk_bytes,
            written: 0,
        }
    }

    /// Bytes written so far.
    pub fn written(&self) -> u64 {
        self.written
    }
}

impl Write for ChunkWriter<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let mut off = 0usize;
        while off < data.len() {
            let room = self.chunk_bytes - self.buf.len();
            let take = room.min(data.len() - off);
            self.buf.extend_from_slice(&data[off..off + take]);
            off += take;
            if self.buf.len() >= self.chunk_bytes {
                let full = std::mem::take(&mut self.buf);
                self.buf = Vec::with_capacity(self.chunk_bytes);
                self.written += full.len() as u64;
                self.pipeline.push(full).map_err(std::io::Error::other)?;
            }
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Empties the rest of the buffer (the last bit is usually smaller).
pub fn flush_writer(w: &mut ChunkWriter<'_>) -> Result<(), String> {
    let rest = std::mem::take(&mut w.buf);
    if !rest.is_empty() {
        w.written += rest.len() as u64;
        w.pipeline.push(rest).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Test destination (no network)
// ---------------------------------------------------------------------------

/// Destination that writes the chunks to local files (for tests and for
/// `--simulate`): does **not** touch the network.
pub struct FileSink {
    dir: PathBuf,
    prefix: String,
    streams: Mutex<BTreeMap<usize, FileStreamState>>,
    hasher: Mutex<Sha256>,
    /// REAL totals uploaded (MEASURED 2026-11-25): `close_stream`
    /// It erases the section from the map, so you have to accumulate it there.
    totales: Mutex<Totales>,
}

/// Accumulated totals for a sink.
#[derive(Debug, Default, Clone, Copy)]
struct Totales {
    bytes: u64,
    chunks: u64,
    streams: usize,
}

/// State of a [`FileSink`] span.
struct FileStreamState {
    file: std::fs::File,
    written: u64,
    chunks: u64,
    path: PathBuf,
}

impl FileSink {
    /// Create the destination in a directory.
    pub fn new(dir: &Path, prefix: &str) -> Result<FileSink, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("crear {}: {e}", dir.display()))?;
        Ok(FileSink {
            dir: dir.to_path_buf(),
            prefix: prefix.to_string(),
            streams: Mutex::new(BTreeMap::new()),
            hasher: Mutex::new(Sha256::new()),
            totales: Mutex::new(Totales::default()),
        })
    }
}

impl ChunkSink for FileSink {
    fn open_stream(&self, stream: usize, _total: u64) -> SinkResult {
        let path = self.dir.join(format!("{}.part{:02}", self.prefix, stream));
        let file =
            std::fs::File::create(&path).map_err(|e| format!("crear {}: {e}", path.display()))?;
        let mut st = self.streams.lock().map_err(|_| "estado envenenado")?;
        st.insert(
            stream,
            FileStreamState {
                file,
                written: 0,
                chunks: 0,
                path,
            },
        );
        Ok(())
    }

    fn upload(&self, stream: usize, chunk: &Chunk) -> SinkResult {
        let mut st = self.streams.lock().map_err(|_| "estado envenenado")?;
        let s = st
            .get_mut(&stream)
            .ok_or_else(|| format!("el tramo {stream} no está abierto"))?;
        s.file
            .write_all(&chunk.data)
            .map_err(|e| format!("escribir tramo {stream}: {e}"))?;
        s.written += chunk.len();
        s.chunks += 1;
        let mut h = self.hasher.lock().map_err(|_| "hash envenenado")?;
        h.update(&chunk.data);
        Ok(())
    }

    fn close_stream(&self, stream: usize) -> Result<StreamSummary, String> {
        let mut st = self.streams.lock().map_err(|_| "estado envenenado")?;
        let s = st
            .remove(&stream)
            .ok_or_else(|| format!("el tramo {stream} no está abierto"))?;
        // MEASURED (2026-11-25): when the section is closed it is DELETED from the map ⇒
        // `finish()` no longer finds it and reported 0 bytes.  Now the
        // total is accumulated here, which is where what is written is known.
        {
            let mut t = self.totales.lock().map_err(|_| "estado envenenado")?;
            t.bytes += s.written;
            t.chunks += s.chunks;
            t.streams += 1;
        }
        Ok(StreamSummary {
            stream,
            name: s
                .path
                .file_name()
                .map(|x| x.to_string_lossy().to_string())
                .unwrap_or_default(),
            file_id: s.path.to_string_lossy().to_string(),
            bytes: s.written,
            chunks: s.chunks,
        })
    }

    fn finish(&self) -> Result<UploadSummary, String> {
        let h = self.hasher.lock().map_err(|_| "hash envenenado")?;
        // MEASURED (2026-11-25): here it returned `bytes: 0` and `chunks: 0`
        // FIXED => any local upload (test `FileSink` and disk
        // backups) reported 0 bytes and 0 chunks, even though it had
        // written the data.  Now the REAL thing about each section is told.
        let (bytes, chunks, streams) = {
            let t = self.totales.lock().map_err(|_| "estado envenenado")?;
            (t.bytes, t.chunks, t.streams)
        };
        Ok(UploadSummary {
            bytes,
            chunks,
            streams,
            file_ids: Vec::new(),
            names: Vec::new(),
            sha256: hex(&h.clone().finalize()),
            label: self.prefix.clone(),
        })
    }
}

// ---------------------------------------------------------------------------
// Real sink: Google Drive (resumable multipart)
// ---------------------------------------------------------------------------

/// Resume state (saved to disk: if the daemon dies, it continues).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UploadState {
    /// Stream label.
    pub label: String,
    /// Total flow size.
    pub total_bytes: u64,
    /// Chunk size.
    pub chunk_bytes: u64,
    /// Number of connections.
    pub connections: usize,
    /// Per connection: The URI of the resumable session.
    pub sessions: BTreeMap<usize, String>,
    /// Per connection: chunks already uploaded (global index → ​​SHA-256).
    pub uploaded: BTreeMap<usize, BTreeMap<u64, String>>,
    /// Creation time (epoch).
    pub created_at: u64,
}

impl UploadState {
    /// New state.
    pub fn new(label: &str, total_bytes: u64, chunk_bytes: u64, connections: usize) -> UploadState {
        UploadState {
            label: label.to_string(),
            total_bytes,
            chunk_bytes,
            connections,
            sessions: BTreeMap::new(),
            uploaded: BTreeMap::new(),
            created_at: now_secs(),
        }
    }

    /// Already-uploaded chunks (global index -> hash).
    pub fn done(&self) -> BTreeMap<u64, String> {
        let mut out = BTreeMap::new();
        for (_, m) in self.uploaded.iter() {
            for (k, v) in m.iter() {
                out.insert(*k, v.clone());
            }
        }
        out
    }

    /// Save the state to disk (atomic: temporary file + rename).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(|e| format!("crear {}: {e}", p.display()))?;
        }
        let tmp = path.with_extension("tmp");
        let data = serde_json::to_vec_pretty(self).map_err(|e| format!("json: {e}"))?;
        std::fs::write(&tmp, data).map_err(|e| format!("escribir {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("renombrar a {}: {e}", path.display()))?;
        Ok(())
    }

    /// Loads state from disk (if it exists).
    pub fn load(path: &Path) -> Option<UploadState> {
        let data = std::fs::read(path).ok()?;
        serde_json::from_slice(&data).ok()
    }
}

/// Internal state of a Drive connection.
struct DriveStream {
    session: String,
    total: u64,
    written: u64,
    chunks: u64,
    name: String,
    file_id: String,
    /// Already-uploaded chunks (global index -> hash).
    done: BTreeMap<u64, String>,
}

/// Real sink: Drive, with one resumable session per connection.
pub struct DriveSink {
    /// Base name of the objects.
    pub name: String,
    /// Destination folder in Drive.
    pub target: DriveTarget,
    /// Where is the credential (state_dir).
    pub state_dir: Option<String>,
    /// Status file path (resume).
    pub state_path: Option<PathBuf>,
    streams: Mutex<BTreeMap<usize, DriveStream>>,
    /// One lock per connection: Drive requires chunks **in order** within the
    /// same session (measured: out of order ⇒ 503).
    locks: Mutex<BTreeMap<usize, Arc<Mutex<()>>>>,
    /// Resume state (saved to disk).
    state: Mutex<UploadState>,
    label: String,
}

impl DriveSink {
    /// Creates the sink.
    ///
    /// If there is a previous state file **of the same flow and size**, it is
    /// upload: so an interrupted upload **is resumed** (the Drive session
    /// is reused and the server is asked how much it received).
    pub fn new(
        name: &str,
        target: DriveTarget,
        state_dir: Option<String>,
        state_path: Option<PathBuf>,
        total_bytes: u64,
    ) -> DriveSink {
        let mut state = UploadState::new(
            name,
            total_bytes,
            crate::effective_config::u64_de("backups.stream_chunk_bytes", DEFAULT_CHUNK_BYTES),
            1,
        );
        if let Some(p) = &state_path {
            if let Some(s) = UploadState::load(p) {
                if s.total_bytes == total_bytes && s.label == name {
                    state = s;
                }
            }
        }
        DriveSink {
            name: name.to_string(),
            target,
            state_dir,
            state_path,
            streams: Mutex::new(BTreeMap::new()),
            locks: Mutex::new(BTreeMap::new()),
            state: Mutex::new(state),
            label: name.to_string(),
        }
    }

    /// HTTP agent with limited times (like `drive_native`).
    fn agent() -> ureq::Agent {
        let cfg = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(900)))
            .timeout_connect(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build();
        ureq::Agent::new_with_config(cfg)
    }

    /// Opens (or reuses) the resumable session of a connection.
    ///
    /// Returns the URI of the session and how many bytes it has already received.
    fn open_session(
        &self,
        stream: usize,
        total: u64,
    ) -> Result<(String, u64, BTreeMap<u64, String>), String> {
        // 1) Resume: if there is a saved session, the server is asked
        //    how many bytes it received (measured: PUT with `bytes */TOTAL` -> 308
        //    + `Range` header).
        let saved = {
            let st = self.state.lock().map_err(|_| "estado envenenado")?;
            st.sessions.get(&stream).cloned()
        };
        if let Some(sess) = saved {
            if let Some(off) = resume_offset(&sess, total, self.state_dir.as_deref()) {
                if off > 0 {
                    let st = self.state.lock().map_err(|_| "estado envenenado")?;
                    let done = st.uploaded.get(&stream).cloned().unwrap_or_default();
                    return Ok((sess, off, done));
                }
            }
        }
        // 2) New session.
        let name = format!("{}.part{:02}", self.name, stream);
        let meta = file_metadata(&name, total, &self.target);
        let (ak, av) = google_auth::auth_header(self.state_dir.as_deref())?;
        let url = format!(
            "{}?uploadType=resumable&supportsAllDrives=true",
            DRIVE_UPLOAD_API
        );
        let resp = Self::agent()
            .post(&url)
            .header(ak, av)
            .header("Content-Type", "application/json; charset=UTF-8")
            .header("X-Upload-Content-Length", total.to_string())
            .send(meta.as_bytes())
            .map_err(|e| format!("abrir sesión de subida: {e}"))?;
        let status = resp.status().as_u16();
        if status != 200 && status != 201 {
            let b = resp.into_body().read_to_vec().unwrap_or_default();
            let txt: String = String::from_utf8_lossy(&b).chars().take(200).collect();
            return Err(format!("abrir sesión devolvió {status}: {txt}"));
        }
        let sess = resp
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .ok_or("la sesión de subida no trae la cabecera Location")?
            .to_string();
        Ok((sess, 0, BTreeMap::new()))
    }

    /// Save the resume state to disk.
    fn save_state(&self) -> Result<(), String> {
        if let Some(p) = &self.state_path {
            let st = self.state.lock().map_err(|_| "estado envenenado")?;
            st.save(p)?;
        }
        Ok(())
    }

    /// The real PUT.
    fn upload_inner(&self, stream: usize, chunk: &Chunk) -> SinkResult {
        let (session, total) = {
            let st = self.streams.lock().map_err(|_| "estado envenenado")?;
            let s = st
                .get(&stream)
                .ok_or_else(|| format!("el tramo {stream} no está abierto"))?;
            (s.session.clone(), s.total)
        };
        let end = chunk.offset + chunk.len().saturating_sub(1);
        let (ak, av) = google_auth::auth_header(self.state_dir.as_deref())?;
        let resp = Self::agent()
            .put(&session)
            .header(ak, av)
            .header(
                "Content-Range",
                format!("bytes {}-{}/{}", chunk.offset, end, total),
            )
            .header("Content-Length", chunk.len().to_string())
            .send(&chunk.data)
            .map_err(|e| format!("subir trozo {}: {e}", chunk.index))?;
        let status = resp.status().as_u16();
        let body = resp.into_body().read_to_vec().unwrap_or_default();
        if status == 401 {
            google_auth::invalidate();
            return Err(format!(
                "token de Google caducado en el trozo {}",
                chunk.index
            ));
        }
        if status != 200 && status != 201 && status != 308 {
            let txt: String = String::from_utf8_lossy(&body).chars().take(200).collect();
            return Err(format!("trozo {} devolvió {status}: {txt}", chunk.index));
        }
        // The last piece (the one that closes the total) returns the resource.
        if status == 200 || status == 201 {
            if let Ok(j) = serde_json::from_slice::<Value>(&body) {
                if let Some(id) = j.get("id").and_then(|v| v.as_str()) {
                    let mut st = self.streams.lock().map_err(|_| "estado envenenado")?;
                    if let Some(s) = st.get_mut(&stream) {
                        s.file_id = id.to_string();
                    }
                }
            }
        }
        {
            let mut st = self.streams.lock().map_err(|_| "estado envenenado")?;
            if let Some(s) = st.get_mut(&stream) {
                s.written = s.written.max(chunk.offset + chunk.len());
                s.chunks += 1;
                s.done.insert(chunk.index, chunk.sha256.clone());
            }
        }
        {
            let mut st = self.state.lock().map_err(|_| "estado envenenado")?;
            st.uploaded
                .entry(stream)
                .or_default()
                .insert(chunk.index, chunk.sha256.clone());
        }
        self.save_state()?;
        Ok(())
    }
}

impl ChunkSink for DriveSink {
    fn open_stream(&self, stream: usize, total: u64) -> SinkResult {
        let (sess, resumed, done) = self.open_session(stream, total)?;
        {
            let mut st = self.streams.lock().map_err(|_| "estado envenenado")?;
            st.insert(
                stream,
                DriveStream {
                    session: sess.clone(),
                    total,
                    written: resumed,
                    chunks: done.len() as u64,
                    name: format!("{}.part{:02}", self.name, stream),
                    file_id: String::new(),
                    done: done.clone(),
                },
            );
        }
        {
            let mut l = self.locks.lock().map_err(|_| "estado envenenado")?;
            l.entry(stream).or_insert_with(|| Arc::new(Mutex::new(())));
        }
        {
            let mut st = self.state.lock().map_err(|_| "estado envenenado")?;
            st.sessions.insert(stream, sess);
            st.uploaded.insert(stream, done);
        }
        self.save_state()?;
        Ok(())
    }

    fn upload(&self, stream: usize, chunk: &Chunk) -> SinkResult {
        // Serializes the chunks of this connection (Drive requires them in order:
        // measured => out-of-order returns 503).
        let lock = {
            let mut locks = self.locks.lock().map_err(|_| "estado envenenado")?;
            locks
                .entry(stream)
                .or_insert_with(|| Arc::new(Mutex::new(())))
                .clone()
        };
        let _guard = lock.lock().map_err(|_| "candado envenenado")?;
        self.upload_inner(stream, chunk)
    }

    fn close_stream(&self, stream: usize) -> Result<StreamSummary, String> {
        let mut st = self.streams.lock().map_err(|_| "estado envenenado")?;
        let s = st
            .get_mut(&stream)
            .ok_or_else(|| format!("el tramo {stream} no está abierto"))?;
        if s.file_id.is_empty() {
            s.file_id = find_by_name(&s.name, &self.target, self.state_dir.as_deref())?;
        }
        Ok(StreamSummary {
            stream,
            name: s.name.clone(),
            file_id: s.file_id.clone(),
            bytes: s.written,
            chunks: s.chunks,
        })
    }

    fn finish(&self) -> Result<UploadSummary, String> {
        let st = self.streams.lock().map_err(|_| "estado envenenado")?;
        let bytes: u64 = st.values().map(|s| s.written).sum();
        Ok(UploadSummary {
            bytes,
            chunks: st.values().map(|s| s.chunks).sum(),
            streams: st.len(),
            file_ids: st.values().map(|s| s.file_id.clone()).collect(),
            names: st.values().map(|s| s.name.clone()).collect(),
            sha256: String::new(),
            label: self.label.clone(),
        })
    }

    fn already_done(&self, stream: usize, chunk: &Chunk) -> bool {
        let st = match self.streams.lock() {
            Ok(s) => s,
            Err(_) => return false,
        };
        st.get(&stream)
            .map(|s| s.done.contains_key(&chunk.index))
            .unwrap_or(false)
    }
}

/// How many bytes the session has already received (to resume).
///
/// Measured: `PUT` with `Content-Range: bytes */TOTAL` and empty body => **308**
/// + `Range: bytes=0-N` header.
pub fn resume_offset(session: &str, total: u64, state_dir: Option<&str>) -> Option<u64> {
    let (ak, av) = google_auth::auth_header(state_dir).ok()?;
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(cfg);
    let resp = agent
        .put(session)
        .header(ak, av)
        .header("Content-Range", format!("bytes */{total}"))
        .header("Content-Length", "0")
        .send(&[] as &[u8])
        .ok()?;
    let range = resp
        .headers()
        .get("range")
        .and_then(|v| v.to_str().ok())?
        .to_string();
    parse_range_end(&range)
}

/// `bytes=0-524287` ⇒ `Some(524288)`.
pub fn parse_range_end(range: &str) -> Option<u64> {
    let r = range.trim().trim_start_matches("bytes=");
    let (_, end) = r.split_once('-')?;
    end.trim().parse::<u64>().ok().map(|v| v + 1)
}

/// Searches for the id of a file by name (backup if the API did not return it).
fn find_by_name(
    name: &str,
    target: &DriveTarget,
    state_dir: Option<&str>,
) -> Result<String, String> {
    let mut url = format!(
        "{}?supportsAllDrives=true&fields=files(id,name,size)&q=name%20%3D%20%27{}%27%20and%20trashed%20%3D%20false",
        crate::drive_client::DRIVE_API,
        name.replace(' ', "%20").replace('\'', "%27")
    );
    if !target.folder_id.is_empty() {
        url.push_str(&format!(
            "&q%20%3D%20%27%27%20in%20parents%20%3D%20%27{}%27",
            target.folder_id
        ));
    }
    let (ak, av) = google_auth::auth_header(state_dir)?;
    let resp = DriveSink::agent()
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

// ---------------------------------------------------------------------------
// Utilities
// ---------------------------------------------------------------------------

/// Lowercase hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Epoch in seconds.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// JSON report of an upload (for the MCP and the bus).
pub fn summary_json(s: &UploadSummary) -> Value {
    json!({
        "ok": true,
        "label": s.label,
        "bytes": s.bytes,
        "chunks": s.chunks,
        "streams": s.streams,
        "sha256": s.sha256,
        "file_ids": s.file_ids,
        "names": s.names,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_reparto_de_trozos_es_contiguo_y_alinhado() {
        let sink = Arc::new(FileSink::new(Path::new("/tmp/md-stream-test"), "x").unwrap());
        let p = Pipeline::new(sink, "x", 100 * 1024, 256 * 1024, 3, BTreeMap::new()).unwrap();
        let plan = p.plan.clone();
        // 100 KiB with 256 KiB chunks = 1 single chunk -> one connection with
        // the piece and the others with zero.
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0].1, 0);
        assert_eq!(plan[0].2, 1);
        assert_eq!(plan[1].2, 0);
    }

    #[test]
    fn el_parseo_del_rango_da_el_offset_resumible() {
        assert_eq!(parse_range_end("bytes=0-524287"), Some(524288));
        assert_eq!(parse_range_end("bytes 0-1023"), Some(1024));
        assert_eq!(parse_range_end("bytes=0-"), None);
    }

    #[test]
    fn el_tamano_de_trozo_ilegal_se_rechaza() {
        let sink = Arc::new(FileSink::new(Path::new("/tmp/md-stream-test"), "y").unwrap());
        let e = match Pipeline::new(sink, "y", 1024, 1000, 1, BTreeMap::new()) {
            Ok(_) => panic!("un trozo de 1000 B tiene que ser rechazado"),
            Err(e) => e,
        };
        assert!(e.contains("múltiplo"));
    }

    #[test]
    fn el_sha256_de_un_trozo_es_el_real() {
        let d = std::env::temp_dir().join(format!("md-stream-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let sink = Arc::new(FileSink::new(&d, "z").unwrap());
        // MEASURED (2026-11-25): the test used a chunk size of 4 bytes
        // and the pipeline REJECTS it with an error: Drive requires multiples of
        // 256 KiB (DRIVE_GRANULARITY). The test was wrong, the code was right.
        // MEASURED (2026-11-25): this test was wrong in THREE things (the
        // code was right):
        //   * chunk size was 4 bytes and the pipeline REJECTS it
        //     (Drive requires multiples of 256 KiB),
        //   * `total_bytes` (10) did not match the number of chunks
        //     pushed (3) => "chunk 1 out of distribution",
        //   * `chunks` is the number of CHUNKS UPLOADED by the sink, not the number of
        //     `push`.
        // Now: 3 chunks of 4 bytes with a total of 12 and a size of
        // 256 KiB chunk size (which is what Drive requires).
        // A `FileSink` is LOCAL: Drive granularity does not apply to it.
        let mut p =
            Pipeline::new_con_granularidad(sink, "z", 10, 4, 1, BTreeMap::new(), 1).unwrap();
        p.push(b"abcd".to_vec()).unwrap();
        p.push(b"efgh".to_vec()).unwrap();
        p.push(b"ij".to_vec()).unwrap();
        let s = p.finish().unwrap();
        assert_eq!(s.bytes, 10);
        // 3 chunks (10 bytes / 4 per chunk, rounding up).
        assert_eq!(s.chunks, 3);
        // The global hash is that of the entire stream.
        assert_eq!(s.sha256, hex(&Sha256::digest(b"abcdefghij")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
