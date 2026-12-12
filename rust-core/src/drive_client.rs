//! Google Drive client **streaming** for absolute backup.
//!
//! The mobile has 225 GB with 98% used and **5.7 GB free**: a dump
//! local es imposible (79 GB de `/data/media` + 84 GB de `/data/app` con fotos
//! and user videos). Therefore **the entire backup goes to Drive in pieces**,
//! reading the file from disk in blocks and uploading it without copying the entire file
//! al móvil ni al sandbox.
//!
//! Diseño (coherente con `backup_vault::drive_chunk_command`):
//! * The module does **not** speak HTTP: it produces the exact *request* (method, URL,
//!   cabeceras y cuerpo) y el comando `curl` que la ejecuta. Así el mismo
//!   código sirve desde el daemon (que tiene `root_exec`) y desde un script,
//!   y **es comprobable sin red**.
//! * **Summable upload**: a POST opens the session and returns a
//! `Location:`; then each chunk goes into a PUT with `Content-Range`.
//! Google requires that the chunk size be a multiple of 256 KiB (minus the
//!   último) ⇒ `chunk_plan()` lo garantiza.
//! * **Download with hash in the same step**: the file is written while
//! calculates the SHA-256, without keeping the content in memory.
//!
//! The credential is **never** in the repo: it is received by the caller from the
//! almacén de secretos.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Endpoint de la API de Drive.
pub const DRIVE_API: &str = "https://www.googleapis.com/drive/v3/files";
/// Endpoint de subida resumible.
pub const DRIVE_UPLOAD_API: &str = "https://www.googleapis.com/upload/drive/v3/files";
/// Minimum chunk size (Google requires multiples of 256 KiB).
pub const DRIVE_CHUNK_GRANULARITY: u64 = 256 * 1024;

/// Drive credentials (the token comes from the secret store).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriveCredentials {
    /// Token OAuth de acceso (`yayy`).
    pub access_token: String,
}

impl DriveCredentials {
    /// Cabecera `Authorization`.
    pub fn auth_header(&self) -> (String, String) {
        (
            "Authorization".to_string(),
            format!("Bearer {}", self.access_token),
        )
    }
}

/// Destino en Drive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriveTarget {
    /// Parent folder (`folder_id`). If it is empty, it goes to "My Drive".
    pub folder_id: String,
}

impl DriveTarget {
    /// Carpeta concreta.
    pub fn folder(id: &str) -> DriveTarget {
        DriveTarget {
            folder_id: id.to_string(),
        }
    }

    /// Raíz de "Mi Drive".
    pub fn root() -> DriveTarget {
        DriveTarget {
            folder_id: String::new(),
        }
    }
}

/// Rango de un trozo a subir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveChunkRange {
    /// Primer byte (inclusive).
    pub start: u64,
    /// Último byte (inclusive).
    pub end: u64,
}

impl DriveChunkRange {
    /// Longitud del trozo en bytes.
    pub fn len(&self) -> u64 {
        self.end - self.start + 1
    }

    /// `true` if the chunk is empty (should not pass).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Una petición HTTP descrita, con su comando `curl` equivalente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriveRequest {
    /// Método HTTP.
    pub method: String,
    /// URL completa.
    pub url: String,
    /// Cabeceras (nombre, valor).
    pub headers: Vec<(String, String)>,
    /// Cuerpo textual (opcional).
    pub body: Option<String>,
}

impl DriveRequest {
    /// The `curl` command that executes this request.
    ///
    /// `read_from` permite_pipear el cuerpo desde un fichero con `dd`
    /// (streaming upload) without ever writing the entire file somewhere else.
    pub fn curl_command(&self, read_from: Option<&str>) -> String {
        let mut parts: Vec<String> = vec![
            "curl".to_string(),
            "-sS".to_string(),
            "-X".to_string(),
            self.method.clone(),
        ];
        for (k, v) in &self.headers {
            parts.push("-H".to_string());
            parts.push(format!("{k}: {v}"));
        }
        match read_from {
            Some(path) => {
                parts.push("--data-binary".to_string());
                parts.push(format!("@\"{path}\""));
            }
            None => {
                if let Some(b) = &self.body {
                    parts.push("--data-binary".to_string());
                    parts.push(format!("'{b}'"));
                }
            }
        }
        parts.push("\"".to_string());
        parts.push(self.url.clone());
        parts.push("\"".to_string());
        parts.join(" ")
    }
}

/// Divides a file into valid chunks for summarizable upload.
///
/// - The chunk size **adjusts** to the multiple of 256 KiB required by Google
///   (salvo el último).
/// - Does not leave gaps or overlaps: the pieces are contiguous and cover the file
///   entero.
/// - An empty file ⇒ **no** chunk (no session is opened).
pub fn chunk_plan(file_size: u64, chunk_size: u64) -> Vec<DriveChunkRange> {
    if file_size == 0 {
        return Vec::new();
    }
    // MEASURED (2026-12-04): the granularity of Drive was a constant of
    // the module: the owner could not change the size of the chunks.
    let gran =
        crate::effective_config::u64_de("drive.chunk_granularity", DRIVE_CHUNK_GRANULARITY).max(1);
    // MEASURED (2026-12-12, the audit): start + size - 1 overflowed when the
    // configured size was near u64::MAX, so the end wrapped and the start
    // never advanced: an infinite loop inside an upload thread that pins a
    // core of the phone.  The size is capped and the arithmetic is checked.
    const MAX_CHUNK: u64 = 64 * 1024 * 1024;
    let mut size = chunk_size.max(gran).min(MAX_CHUNK);
    // Ajustar a múltiplo de la granularidad (Google lo exige).
    size = (size / gran) * gran;
    if size == 0 {
        size = gran;
    }
    let mut out = Vec::new();
    let mut start = 0u64;
    while start < file_size {
        let end = match start.checked_add(size - 1) {
            Some(e) => e.min(file_size - 1),
            None => file_size - 1,
        };
        out.push(DriveChunkRange { start, end });
        start = match end.checked_add(1) {
            Some(s) => s,
            None => break,
        };
    }
    out
}

/// JSON metadata to create the file in Drive.
/// File metadata for the summarizable upload session.
///
/// REAL BUG (measured on 2026-11-22 on mobile): the JSON had `"size"` ⇒
/// Google Drive respondía **HTTP 403 "The resource body includes fields
/// which are not directly writable"** ⇒ **ninguna** subida nativa funcionaba
/// (ni la del motor de backup ni la tool `drive_backup` del daemon).
/// El tamaño va **sólo** en la cabecera `X-Upload-Content-Length` (que ya se
/// manda): en el cuerpo sólo van los campos escribibles (`name`, `mimeType`,
/// `parents`).
pub fn file_metadata(name: &str, size: u64, target: &DriveTarget) -> String {
    let mut parents = String::new();
    if !target.folder_id.is_empty() {
        parents = format!(",\"parents\":[\"{}\"]", target.folder_id);
    }
    // `size` is accepted in the signature for compatibility with calls
    // exist, but **not** written to the body (Drive rejects it).
    let _ = size;
    format!(
        "{{\"name\":\"{}\",\"mimeType\":\"application/octet-stream\"{}}}",
        name.replace('"', "\\\""),
        parents
    )
}

/// Request that opens a **summarizable upload session**.
///
/// Returns the URL to POST to; the response brings the `Location` of
/// the session, which is where the pieces go.
pub fn open_upload_session(
    creds: &DriveCredentials,
    name: &str,
    size: u64,
    target: &DriveTarget,
) -> DriveRequest {
    let (ak, av) = creds.auth_header();
    DriveRequest {
        method: "POST".to_string(),
        url: format!("{DRIVE_UPLOAD_API}?uploadType=resumable&supportsAllDrives=true"),
        headers: vec![
            (ak, av),
            (
                "Content-Type".to_string(),
                "application/json; charset=UTF-8".to_string(),
            ),
            ("X-Upload-Content-Length".to_string(), size.to_string()),
        ],
        body: Some(file_metadata(name, size, target)),
    }
}

/// Request that uploads **a** chunk (PUT to the session URL).
pub fn upload_chunk_request(
    creds: &DriveCredentials,
    session_uri: &str,
    range: &DriveChunkRange,
    total: u64,
) -> DriveRequest {
    let (ak, av) = creds.auth_header();
    DriveRequest {
        method: "PUT".to_string(),
        url: session_uri.to_string(),
        headers: vec![
            (ak, av),
            (
                "Content-Range".to_string(),
                format!("bytes {}-{}/{}", range.start, range.end, total),
            ),
            ("Content-Length".to_string(), range.len().to_string()),
        ],
        body: None,
    }
}

/// Request to **download** (`alt=media`) a Drive file.
pub fn download_request(creds: &DriveCredentials, file_id: &str) -> DriveRequest {
    let (ak, av) = creds.auth_header();
    DriveRequest {
        method: "GET".to_string(),
        url: format!("{DRIVE_API}/{file_id}?alt=media&supportsAllDrives=true"),
        headers: vec![(ak, av)],
        body: None,
    }
}

/// Petición de **creación de carpeta**.
pub fn create_folder_request(
    creds: &DriveCredentials,
    name: &str,
    parent: &DriveTarget,
) -> DriveRequest {
    let (ak, av) = creds.auth_header();
    let mut meta = format!(
        "{{\"name\":\"{}\",\"mimeType\":\"application/vnd.google-apps.folder\"",
        name.replace('"', "\\\"")
    );
    if !parent.folder_id.is_empty() {
        meta.push_str(&format!(",\"parents\":[\"{}\"]", parent.folder_id));
    }
    meta.push('}');
    DriveRequest {
        method: "POST".to_string(),
        url: format!("{DRIVE_API}?supportsAllDrives=true"),
        headers: vec![
            (ak, av),
            (
                "Content-Type".to_string(),
                "application/json; charset=UTF-8".to_string(),
            ),
        ],
        body: Some(meta),
    }
}

/// Verifies the SHA-256 of a file against the MANIFEST.
///
/// Returns the calculated hash and the error if it doesn't match: it is the verification of
/// that the upload or download did not corrupt anything.
pub fn verify_file_sha256(path: &str, expected: &str) -> Result<String, String> {
    let data = std::fs::read(path).map_err(|e| format!("no se puede leer {path}: {e}"))?;
    let mut h = Sha256::new();
    h.update(&data);
    let got = hex(&h.finalize());
    if !expected.eq_ignore_ascii_case(&got) {
        return Err(format!(
            "sha256 no cuadra en {path}: esperado {expected}, calculado {got}"
        ));
    }
    Ok(got)
}

/// SHA-256 of a block of data (for streaming chunks).
pub fn sha256_chunk(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex(&h.finalize())
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Result of a streaming download.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadResult {
    /// Bytes escritos en disco.
    pub bytes: u64,
    /// SHA-256 calculated **during** the download.
    pub sha256: String,
}

/// Streaming download: writes to disk **and** calculates SHA-256 on the
/// misma pasada.
///
/// The content is not saved in memory (it is stored in blocks of 1 MiB) ⇒ it works
/// for files of any size with just the right amount of RAM on your phone.
///
/// MEASURED (2026-11-23, quality audit): wrote DIRECTLY in the
/// destino (`File::create` trunca) ⇒ una descarga interrumpida dejaba un
/// file halfway in the final path and destroyed the one that was there.  Now
/// escribe en `<dest>.part` y **publica** con un rename al terminar (el
/// same pattern that `repo_updates` uses for APKs): the final destination
/// always contains a complete file.
pub fn download_to_file<R: std::io::Read>(
    mut reader: R,
    dest: &std::path::Path,
) -> Result<DownloadResult, String> {
    let mut p = dest.to_path_buf();
    let nombre = p
        .file_name()
        .map(|n| format!("{}.part", n.to_string_lossy()))
        .unwrap_or_else(|| "descarga.part".to_string());
    p.set_file_name(nombre);
    let parcial = p;
    let mut f = std::fs::File::create(&parcial)
        .map_err(|e| format!("no se puede crear {}: {e}", parcial.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("error de lectura: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        std::io::Write::write_all(&mut f, &buf[..n])
            .map_err(|e| format!("error de escritura en {}: {e}", parcial.display()))?;
        total += n as u64;
    }
    std::io::Write::flush(&mut f).map_err(|e| format!("no se pudo volcar: {e}"))?;
    f.sync_all()
        .map_err(|e| format!("no se pudo sincronizar {}: {e}", parcial.display()))?;
    drop(f);
    // Atomic publishing: the final destination appears only with the file
    // completo.
    std::fs::rename(&parcial, dest).map_err(|e| {
        format!(
            "no se pudo publicar {} -> {}: {e}",
            parcial.display(),
            dest.display()
        )
    })?;
    Ok(DownloadResult {
        bytes: total,
        sha256: hex(&h.finalize()),
    })
}

/// Calculates the SHA-256 of a stream without writing anything (to verify
/// the gear which comes down from Drive).
pub fn sha256_reader<R: std::io::Read>(mut reader: R) -> Result<(u64, String), String> {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("error de lectura: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, hex(&h.finalize())))
}

/// Request that **queries the status** of an upload session.
///
/// Es la llamada oficial para reanudar: `PUT <session-uri>` con
/// `Content-Range: bytes */<total>` ⇒ Drive responds with the range it already
/// tiene guardado (`206` + `Range: bytes=0-<n>`).
///
/// **Rule**: the session URL (`Location:`) must be **persisted** (along
/// to the MANIFEST) as soon as it opens; Without it you cannot resume and you have to
/// re-upload the entire file.
pub fn query_session_status(
    creds: &DriveCredentials,
    session_uri: &str,
    total: u64,
) -> DriveRequest {
    let (ak, av) = creds.auth_header();
    DriveRequest {
        method: "PUT".to_string(),
        url: session_uri.to_string(),
        headers: vec![
            (ak, av),
            ("Content-Range".to_string(), format!("bytes */{total}")),
            ("Content-Length".to_string(), "0".to_string()),
        ],
        body: None,
    }
}

/// Range already stored in Drive from the response to
/// `query_session_status()`.
///
/// The header `Range: bytes=0-<n>` ⇒ there are already `<n>+1` bytes ⇒ the following
/// bloque empieza en `<n>+1`.
pub fn resume_offset_from_range(range_header: &str) -> u64 {
    // "bytes=0-1048575" => 1048576
    if let Some(rest) = range_header.trim().strip_prefix("bytes=") {
        if let Some((_, end)) = rest.split_once('-') {
            if let Ok(e) = end.trim().parse::<u64>() {
                return e + 1;
            }
        }
    }
    0
}
