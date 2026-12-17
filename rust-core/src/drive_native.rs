//! Google Drive **native** (pure Rust): upload and download files with the API
//! Drive v3 y su subida resumible, **sin `curl`, sin `dd`, sin shell**.
//!
//! Sustituye a `drive_client::drive_chunk_command` (que construía una tubería
//! `dd | curl`): here the upload is done by the daemon itself, with `ureq`, and the
//! token sale de [`crate::google_auth`] (OAuth2 en Rust, sin scripts).
//!
//! The file is uploaded in chunks of 256 KiB (the granularity required
//! Google) and **the entire thing is never copied to another site**: it is read from the disk in
//! blocks and is sent through the socket.

use crate::drive_client::{
    chunk_plan, file_metadata, DriveTarget, DRIVE_CHUNK_GRANULARITY, DRIVE_UPLOAD_API,
};
use crate::google_auth;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Resultado de una subida.
#[derive(Debug, Clone)]
pub struct Uploaded {
    /// Id of the file in Drive.
    pub file_id: String,
    /// Name with which it was left in Drive.
    pub name: String,
    /// Bytes subidos.
    pub bytes: u64,
    /// SHA-256 of the content (verified locally before uploading).
    pub sha256: String,
}

/// SHA-256 of a file (streaming, without loading the entire file into memory).
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("abrir {}: {}", path.display(), e))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("leer {}: {}", path.display(), e))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let out = h.finalize();
    let mut hex = String::with_capacity(64);
    for b in out.as_slice() {
        hex.push_str(&format!("{:02x}", b));
    }
    Ok(hex)
}

/// Agente HTTP compartido con pool TLS y tiempos acotados.
pub(crate) fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        let cfg = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(crate::effective_config::u64_de(
                "drive.timeout_global_s",
                900,
            ))))
            .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
                "drive.timeout_connect_s",
                20,
            ))))
            .http_status_as_error(false)
            .build();
        ureq::Agent::new_with_config(cfg)
    })
}

/// Agente HTTP **específico de las sesiones de subida** de Drive.
///
/// BUG REAL (medido el 2026-11-22 en el móvil): con el agente normal, `ureq`
/// interprets **308 Resume Incomplete** (the normal upload response
/// by pieces of Drive) as if it were a **redirect** ⇒ try to follow it
/// ⇒ el 308 **no trae cabecera `Location`** ⇒ `ureq` aborta con
/// `protocol: missing a location header` ⇒ **no se subía NI UN TROZO**.
///
/// Con `max_redirects(0)` el 308 vuelve como una respuesta normal y el
/// chunk-plan can continue. (This bug also broke the tool
/// `drive_backup` del daemon, que usa el mismo `upload_file`.)
pub(crate) fn upload_agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        let cfg = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(crate::effective_config::u64_de(
                "drive.timeout_global_s",
                900,
            ))))
            .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
                "drive.timeout_connect_s",
                20,
            ))))
            .http_status_as_error(false)
            // Without following redirects: 308 of "Resume Incomplete" is a
            // Legitimate response, not a redirect.
            .max_redirects(0)
            .build();
        ureq::Agent::new_with_config(cfg)
    })
}

/// The HTTP answers that are transient.
///
/// There is ONE list in the crate: `crate::verificacion::es_transitorio`
/// (the read-back of the publications needs the same one).
pub(crate) fn is_transient_status(st: u16) -> bool {
    crate::verificacion::es_transitorio(st)
}

pub(crate) fn backoff_with_jitter(attempt: u32) {
    let base_ms = crate::effective_config::u64_de("drive.backoff_base_ms", 500)
        .saturating_mul(
            1u64 << attempt
                .min(crate::effective_config::u64_de("drive.backoff_shift_max", 5) as u32),
        )
        .min(crate::effective_config::u64_de(
            "drive.backoff_max_ms",
            16_000,
        ));
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let jitter_ms = nanos % crate::effective_config::u64_de("drive.backoff_jitter_ms", 450).max(1);
    std::thread::sleep(Duration::from_millis(base_ms + jitter_ms));
}

use std::time::Duration;

/// Upload a file to Drive (summarizable upload, in 16 MiB chunks with retry per chunk).
pub fn upload_file(
    path: &Path,
    name: &str,
    target: &DriveTarget,
    state_dir: Option<&str>,
) -> Result<Uploaded, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {}", path.display(), e))?;
    if !meta.is_file() {
        return Err(format!("{} no es un fichero", path.display()));
    }
    let size = meta.len();
    let sha = sha256_file(path)?;

    // 1) Resumable upload session with retries at 401/429/5xx/timeouts.
    let url = format!(
        "{}?uploadType=resumable&supportsAllDrives=true",
        DRIVE_UPLOAD_API
    );
    let meta_json = file_metadata(name, size, target);
    let mut session = String::new();
    let mut last_err = String::new();
    for attempt in 0..5u32 {
        let (ak, av) = google_auth::auth_header(state_dir)?;
        match upload_agent()
            .post(&url)
            .header(ak, av)
            .header("Content-Type", "application/json; charset=UTF-8")
            .header("X-Upload-Content-Length", size.to_string())
            .send(meta_json.as_bytes())
        {
            Ok(resp) => {
                let status = resp.status().as_u16();
                if status == 200 || status == 201 {
                    session = resp
                        .headers()
                        .get("location")
                        .and_then(|v| v.to_str().ok())
                        .ok_or("la sesión de subida no trae la cabecera Location")?
                        .to_string();
                    break;
                }
                let b = resp.into_body().read_to_vec().unwrap_or_default();
                let txt: String = String::from_utf8_lossy(&b).chars().take(200).collect();
                if status == 401 {
                    google_auth::invalidate();
                    last_err = format!("401 al abrir sesión: {}", txt);
                    backoff_with_jitter(attempt);
                    continue;
                }
                if is_transient_status(status) && attempt < 4 {
                    last_err = format!("{} al abrir sesión: {}", status, txt);
                    backoff_with_jitter(attempt);
                    continue;
                }
                return Err(format!("abrir sesión devolvió {}: {}", status, txt));
            }
            Err(e) if attempt < 4 => {
                last_err = format!("abrir sesión de subida: {}", e);
                backoff_with_jitter(attempt);
            }
            Err(e) => return Err(format!("abrir sesión de subida: {}", e)),
        }
    }
    if session.is_empty() {
        return Err(last_err);
    }

    // 2) Trozos de 16 MiB (64 × 256 KiB, múltiplo exacto de la granularidad de Google Drive)
    // with retry/backoff per chunk to avoid losing progress in 503/429/timeouts.
    // MEASURED (2026-12-12, the audit): the product was unchecked (it wraps)
    // and the cast to usize truncates on a 32-bit target, so the buffer could
    // be SMALLER than the plan and the slice of the read panicked.  The
    // arithmetic is checked and the size is capped.
    const CHUNK_MAX: u64 = 32 * 1024 * 1024;
    let upload_chunk = crate::effective_config::u64_de(
        "drive.chunk_granularity",
        DRIVE_CHUNK_GRANULARITY,
    )
    .max(1)
    .checked_mul(crate::effective_config::u64_de("drive.upload_chunk_multiplier", 64).max(1))
    .unwrap_or(CHUNK_MAX)
    .min(CHUNK_MAX);
    let upload_chunk = usize::try_from(upload_chunk).unwrap_or(32 * 1024 * 1024);
    let plan = chunk_plan(size, upload_chunk as u64);
    let mut file = File::open(path).map_err(|e| format!("abrir {}: {}", path.display(), e))?;
    let mut buf = vec![0u8; upload_chunk];
    let mut offset: u64 = 0;
    let mut file_id = String::new();

    for range in plan {
        let want = range.len() as usize;
        let mut got = 0usize;
        while got < want {
            let n = file
                .read(&mut buf[got..want])
                .map_err(|e| format!("leer {}: {}", path.display(), e))?;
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

        let mut chunk_done = false;
        let mut chunk_err = String::new();
        for attempt in 0..5u32 {
            let (ak2, av2) = google_auth::auth_header(state_dir)?;
            match upload_agent()
                .put(&session)
                .header(ak2, av2)
                .header(
                    "Content-Range",
                    format!("bytes {}-{}/{}", offset, end, size),
                )
                .header("Content-Length", got.to_string())
                .send(&buf[..got])
            {
                Ok(resp) => {
                    let st = resp.status().as_u16();
                    let body = resp.into_body().read_to_vec().unwrap_or_default();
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
                        chunk_done = true;
                        break;
                    }
                    let txt: String = String::from_utf8_lossy(&body).chars().take(200).collect();
                    if st == 401 {
                        google_auth::invalidate();
                        chunk_err = format!("401 trozo {}: {}", offset, txt);
                        backoff_with_jitter(attempt);
                        continue;
                    }
                    if is_transient_status(st) && attempt < 4 {
                        chunk_err = format!("{} trozo {}: {}", st, offset, txt);
                        backoff_with_jitter(attempt);
                        continue;
                    }
                    return Err(format!(
                        "subir trozo en {} devolvió {}: {}",
                        offset, st, txt
                    ));
                }
                Err(e) if attempt < 4 => {
                    chunk_err = format!("subir trozo en {}: {}", offset, e);
                    backoff_with_jitter(attempt);
                }
                Err(e) => return Err(format!("subir trozo en {}: {}", offset, e)),
            }
        }
        if !chunk_done {
            return Err(chunk_err);
        }
        offset += got as u64;
    }

    if file_id.is_empty() {
        // Google returns the id in the body of the last chunk; if he didn't come,
        // It asks for the newly uploaded file by name.
        file_id = find_by_name(name, target, state_dir)?;
    }
    Ok(Uploaded {
        file_id,
        name: name.to_string(),
        bytes: size,
        sha256: sha,
    })
}

/// Searches for the id of a file by name (backup if the API did not return it).
fn find_by_name(
    name: &str,
    target: &DriveTarget,
    state_dir: Option<&str>,
) -> Result<String, String> {
    // ONE q parameter (the old code appended a second q= that the API
    // ignored, so the folder filter never applied) and a deterministic
    // order: the NEWEST file with that name is the one that was just
    // uploaded.  MEASURED (2026-12-12, the audit): without orderBy the
    // lookup could return a file of a previous run and report its id as the
    // result of the current upload.
    let nombre_q = name.replace('\\', "\\\\").replace('\'', "\\'");
    let mut q = format!("name = '{}' and trashed = false", nombre_q);
    if !target.folder_id.is_empty() {
        q.push_str(&format!(" and '{}' in parents", target.folder_id));
    }
    let url = format!(
        "{}?supportsAllDrives=true&fields=files(id,name,size,createdTime)&orderBy=createdTime%20desc&q={}",
        crate::drive_client::DRIVE_API,
        q_encode(&q)
    );
    let (ak, av) = google_auth::auth_header(state_dir)?;
    let resp = agent()
        .get(&url)
        .header(ak, av)
        .call()
        .map_err(|e| format!("buscar en Drive: {}", e))?;
    let st = resp.status().as_u16();
    let body = resp.into_body().read_to_vec().unwrap_or_default();
    if st != 200 {
        return Err(format!("buscar en Drive devolvió {}", st));
    }
    let j: Value = serde_json::from_slice(&body).map_err(|e| format!("json de Drive: {}", e))?;
    j.get("files")
        .and_then(|f| f.as_array())
        .and_then(|a| a.first())
        .and_then(|f| f.get("id"))
        .and_then(|i| i.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("no se encontró el fichero '{}' en Drive", name))
}

/// What Drive reports about an object, read back from the API.
///
/// MEASURED (2026-12-12, the audit): the upload paths compared LOCAL values
/// (up.sha256 == sha_local, up.bytes == expected_size) and called that
/// "verified" before deleting the local copy, so the only copy of the data
/// could be destroyed by an upload that never arrived.  The read-back of the
/// remote object is the ONLY proof that the data is in Drive.
#[derive(Debug, Clone)]
pub struct Remoto {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    pub sha256: Option<String>,
    pub md5: Option<String>,
}

/// Percent-encoding of the value of a query parameter (RFC 3986 unreserved).
fn q_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Reads the metadata of a file in Drive (files.get).
pub fn leer_remoto(file_id: &str, state_dir: Option<&str>) -> Result<Remoto, String> {
    if file_id.is_empty() {
        return Err("Drive no devolvió el id del fichero subido".to_string());
    }
    let url = format!(
        "{}/{}?fields=id,name,size,md5Checksum,sha256Checksum&supportsAllDrives=true",
        crate::drive_client::DRIVE_API,
        file_id
    );
    let mut last = String::new();
    for intento in 0..3u32 {
        let (ak, av) = google_auth::auth_header(state_dir)?;
        match agent().get(&url).header(ak, av).call() {
            Ok(resp) => {
                let st = resp.status().as_u16();
                let body = resp.into_body().read_to_vec().unwrap_or_default();
                if st == 200 {
                    let j: Value = serde_json::from_slice(&body)
                        .map_err(|e| format!("json de Drive: {}", e))?;
                    // Drive returns size as a string (int64) in v3.
                    let bytes = j
                        .get("size")
                        .and_then(|v| {
                            v.as_str()
                                .and_then(|s| s.parse::<u64>().ok())
                                .or_else(|| v.as_u64())
                        })
                        .unwrap_or(0);
                    return Ok(Remoto {
                        id: j
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        name: j
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        bytes,
                        sha256: j
                            .get("sha256Checksum")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                        md5: j
                            .get("md5Checksum")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                    });
                }
                if st == 401 {
                    google_auth::invalidate();
                }
                last = format!("leer de Drive devolvió {}", st);
                if !is_transient_status(st) && st != 401 {
                    return Err(last);
                }
            }
            Err(e) => {
                last = format!("leer de Drive: {}", e);
            }
        }
        if intento < 2 {
            std::thread::sleep(std::time::Duration::from_millis(300 * (1u64 << intento)));
        }
    }
    Err(last)
}

/// The read-back that decides whether the local copy may be deleted: the
/// remote size AND the remote SHA-256 have to match the local file.  Drive
/// not publishing the checksum is NOT a verification: the caller must keep the
/// local copy.
pub fn verificar_subida(
    file_id: &str,
    bytes: u64,
    sha256_local: &str,
    state_dir: Option<&str>,
) -> Result<Remoto, String> {
    let r = leer_remoto(file_id, state_dir)?;
    if r.bytes != bytes {
        return Err(format!(
            "el fichero en Drive mide {} B y el local {} B",
            r.bytes, bytes
        ));
    }
    match r.sha256.as_deref() {
        Some(remoto) if remoto.eq_ignore_ascii_case(sha256_local) => Ok(r),
        Some(remoto) => Err(format!(
            "el sha256 en Drive ({}) no es el local ({})",
            remoto, sha256_local
        )),
        None => Err("Drive no publica el sha256 del fichero: no se da por verificado".to_string()),
    }
}

/// Package a **directory** into a ZIP (to upload as a drive).
pub fn zip_directory(dir: &Path, zip_path: &Path) -> Result<u64, String> {
    let out = File::create(zip_path).map_err(|e| format!("crear {}: {}", zip_path.display(), e))?;
    let mut zw = zip::ZipWriter::new(out);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut count = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = std::fs::read_dir(&current)
            .map_err(|e| format!("leer {}: {}", current.display(), e))?;
        for e in entries {
            let e = e.map_err(|x| format!("leer entrada: {}", x))?;
            let p = e.path();
            let rel = p
                .strip_prefix(dir)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            if p.is_dir() {
                zw.add_directory(format!("{}/", rel), opts)
                    .map_err(|x| format!("zip dir {}: {}", rel, x))?;
                stack.push(p);
            } else {
                let data = std::fs::read(&p).map_err(|x| format!("leer {}: {}", p.display(), x))?;
                zw.start_file(rel.clone(), opts)
                    .map_err(|x| format!("zip {}: {}", rel, x))?;
                zw.write_all(&data)
                    .map_err(|x| format!("zip write {}: {}", rel, x))?;
                count += data.len() as u64;
            }
        }
    }
    zw.finish().map_err(|e| format!("cerrar zip: {}", e))?;
    Ok(count)
}

/// The files of Drive whose name contains the pattern, with their id, their
/// name, their size and the day they were created.
///
/// WHY: the backups of the phone rotate EVERY DAY (the file of yesterday is
/// deleted), so an id written in a script is dead the next morning: the
/// artifact has to be looked up by its name.
pub fn buscar_por_nombre(
    patron: &str,
    state_dir: Option<&str>,
) -> Result<Vec<(String, String, u64, String)>, String> {
    let (ak, av) = crate::google_auth::auth_header(state_dir)?;
    let mut encoded = String::new();
    for b in format!("name contains '{}' and trashed=false", patron).bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(b as char)
            }
            _ => encoded.push_str(&format!("%{b:02X}")),
        }
    }
    let url = format!(
        "https://www.googleapis.com/drive/v3/files?q={encoded}&pageSize=50&fields=files(id,name,size,createdTime)&includeItemsFromAllDrives=true&supportsAllDrives=true"
    );
    let resp = ureq::get(&url)
        .header(ak.as_str(), av.as_str())
        .call()
        .map_err(|e| format!("Drive did not answer: {e}"))?;
    let status = resp.status().as_u16();
    let body = resp.into_body().read_to_vec().unwrap_or_default();
    if status != 200 {
        let txt: String = String::from_utf8_lossy(&body).chars().take(200).collect();
        return Err(format!("Drive answered {status}: {txt}"));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("the answer of Drive is not JSON: {e}"))?;
    let mut out = Vec::new();
    if let Some(files) = v.get("files").and_then(|x| x.as_array()) {
        for f in files {
            out.push((
                f.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                f.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                f.get("size").and_then(|x| x.as_u64()).unwrap_or(0),
                f.get("createdTime").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            ));
        }
    }
    Ok(out)
}

/// Upload a **path** (file or directory) to Drive. A directory is
/// compressed into ZIP and uploaded as a unit.
pub fn upload_path(
    path: &Path,
    name: &str,
    folder_id: &str,
    state_dir: Option<&str>,
) -> Result<Uploaded, String> {
    let target = DriveTarget::folder(folder_id);
    if path.is_dir() {
        // MEASURED (2026-12-04): el nombre era segundos + PID: dos subidas
        // In the SAME second of the same process they shared the zip.
        let zip_path = std::env::temp_dir().join(format!(
            "md_drive_{}_{}.zip",
            google_auth::now_secs(),
            crate::util_fs::nonce()
        ));
        zip_directory(path, &zip_path)?;
        let up = upload_file(&zip_path, name, &target, state_dir);
        let _ = std::fs::remove_file(&zip_path);
        let mut up = up?;
        up.name = name.to_string();
        Ok(up)
    } else {
        upload_file(path, name, &target, state_dir)
    }
}

/// Ruta del temporal de una descarga (`<fichero>.part`).
///
/// The final destination only appears when the download is COMPLETE
/// (and with the size declared by the server).
fn ruta_parcial(dest: &Path) -> PathBuf {
    let mut p = dest.to_path_buf();
    let nombre = p
        .file_name()
        .map(|n| format!("{}.part", n.to_string_lossy()))
        .unwrap_or_else(|| "descarga.part".to_string());
    p.set_file_name(nombre);
    p
}

/// Download a file from Drive (`alt=media`) to disk.
///
/// MEASURED (2026-11-23, quality audit): previously wrote **directly
/// en el destino** con `File::create`, que TRUNCA el fichero que hubiera
/// there ⇒ an interrupted download (or one that failed halfway) destroyed the
/// good copy that was already there, and the function returned `Ok` with the bytes
/// partial: the caller could not distinguish a complete file from one to another
/// media (the segments of a backup container, the task queue
/// sincronizada...).
///
/// Now the download is ATOMIC:
/// * se escribe en `<dest>.part` y sólo se renombra al terminar;
/// * is compared to the `Content-Length` declared by the server: if not
/// stable, download is truncated ⇒ error and destination is not touched;
/// * the previous destination is preserved intact if something fails.
/// Delete a file from Drive by its ID.
///
/// El tablón del bus publica UNA foto por nodo (`estado-<nodo>.json`) y
/// delete the previous one: without this the folder grew without limit (MEASURED
/// 2026-12-03: 543 files and 1067 letters, of which 1066 were heartbeats).
pub fn delete_file(file_id: &str, state_dir: Option<&str>) -> Result<(), String> {
    if file_id.trim().is_empty() {
        return Err("file_id vacío".to_string());
    }
    let url = format!(
        "{}/{}?supportsAllDrives=true",
        crate::drive_client::DRIVE_API,
        file_id
    );
    let (ak, av) = google_auth::auth_header(state_dir)?;
    let resp = agent()
        .delete(&url)
        .header(ak, av)
        .call()
        .map_err(|e| format!("borrar {}: {}", file_id, e))?;
    let st = resp.status().as_u16();
    if st != 204 && st != 200 && st != 404 {
        let b = resp.into_body().read_to_vec().unwrap_or_default();
        let txt: String = String::from_utf8_lossy(&b).chars().take(160).collect();
        return Err(format!("borrar {} devolvió {}: {}", file_id, st, txt));
    }
    Ok(())
}
pub fn download_file(file_id: &str, dest: &Path, state_dir: Option<&str>) -> Result<u64, String> {
    let url = format!(
        "{}/{}?alt=media&supportsAllDrives=true",
        crate::drive_client::DRIVE_API,
        file_id
    );
    let (ak, av) = google_auth::auth_header(state_dir)?;
    let resp = agent()
        .get(&url)
        .header(ak, av)
        .call()
        .map_err(|e| format!("descargar {}: {}", file_id, e))?;
    let st = resp.status().as_u16();
    if st != 200 {
        let b = resp.into_body().read_to_vec().unwrap_or_default();
        let txt: String = String::from_utf8_lossy(&b).chars().take(160).collect();
        if st == 401 {
            google_auth::invalidate();
        }
        return Err(format!("descargar {} devolvió {}: {}", file_id, st, txt));
    }
    // Size declared by the server (to detect truncated downloads).
    let content_length: Option<u64> = resp
        .headers()
        .iter()
        .find(|(k, _)| k.as_str().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    let mut body = resp.into_body();
    let mut reader = body.as_reader();
    let parcial = ruta_parcial(dest);
    if let Some(dir) = parcial.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|e| format!("crear {}: {}", dir.display(), e))?;
        }
    }
    let mut out =
        File::create(&parcial).map_err(|e| format!("crear {}: {}", parcial.display(), e))?;
    let mut total = 0u64;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                let _ = std::fs::remove_file(&parcial);
                return Err(format!("leer cuerpo: {}", e));
            }
        };
        if n == 0 {
            break;
        }
        if let Err(e) = out.write_all(&buf[..n]) {
            let _ = std::fs::remove_file(&parcial);
            return Err(format!("escribir {}: {}", parcial.display(), e));
        }
        total += n as u64;
    }
    out.flush()
        .map_err(|e| format!("volcar {}: {}", parcial.display(), e))?;
    out.sync_all()
        .map_err(|e| format!("fsync {}: {}", parcial.display(), e))?;
    // Truncated download: the destination is NOT touched (preserves what was there).
    if let Some(esperado) = content_length {
        if total != esperado {
            let _ = std::fs::remove_file(&parcial);
            return Err(format!(
                "descarga incompleta de {file_id}: {total} B de {esperado} B"
            ));
        }
    }
    // Atomic publication: the destination becomes the COMPLETE file.
    std::fs::rename(&parcial, dest).map_err(|e| {
        format!(
            "renombrar {} -> {}: {}",
            parcial.display(),
            dest.display(),
            e
        )
    })?;
    Ok(total)
}

/// Default destination path for a download.
pub fn default_download_path(file_id: &str) -> PathBuf {
    std::env::temp_dir().join(format!("md_drive_dl_{}", file_id))
}

fn urlencode_component(s: &str) -> String {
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

/// Finds or creates a folder in Google Drive under `parent_id` (empty = My Drive root).
pub fn ensure_folder(
    name: &str,
    parent_id: &str,
    state_dir: Option<&str>,
) -> Result<String, String> {
    let escaped = name.replace('\\', "\\\\").replace('\'', "\\'");
    let parent_clause = if parent_id.is_empty() {
        "'root' in parents".to_string()
    } else {
        format!("'{}' in parents", parent_id)
    };
    let q = format!(
        "mimeType = 'application/vnd.google-apps.folder' and name = '{}' and {} and trashed = false",
        escaped, parent_clause
    );
    let url = format!(
        "{}?q={}&fields=files(id,name)&supportsAllDrives=true&includeItemsFromAllDrives=true",
        crate::drive_client::DRIVE_API,
        urlencode_component(&q)
    );
    let ag = agent();
    let (ak, av) = google_auth::auth_header(state_dir)?;
    let resp = ag
        .get(&url)
        .header(ak, av)
        .call()
        .map_err(|e| format!("buscar carpeta '{}': {}", name, e))?;
    if resp.status().as_u16() == 200 {
        let body = resp.into_body().read_to_vec().unwrap_or_default();
        if let Ok(j) = serde_json::from_slice::<Value>(&body) {
            if let Some(id) = j["files"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|f| f["id"].as_str())
            {
                return Ok(id.to_string());
            }
        }
    }

    let mut meta = json!({
        "name": name,
        "mimeType": "application/vnd.google-apps.folder"
    });
    if !parent_id.is_empty() {
        meta["parents"] = json!([parent_id]);
    }
    let (ak2, av2) = google_auth::auth_header(state_dir)?;
    let create_url = format!(
        "{}?supportsAllDrives=true&fields=id",
        crate::drive_client::DRIVE_API
    );
    let resp2 = ag
        .post(&create_url)
        .header(ak2, av2)
        .header("Content-Type", "application/json; charset=UTF-8")
        .send(meta.to_string().as_bytes())
        .map_err(|e| format!("crear carpeta '{}': {}", name, e))?;
    let st = resp2.status().as_u16();
    let b2 = resp2.into_body().read_to_vec().unwrap_or_default();
    if st != 200 && st != 201 {
        let txt: String = String::from_utf8_lossy(&b2).chars().take(200).collect();
        return Err(format!("crear carpeta '{}' devolvió {}: {}", name, st, txt));
    }
    let j2: Value = serde_json::from_slice(&b2).map_err(|e| format!("JSON carpeta: {}", e))?;
    j2["id"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "Drive no devolvió id al crear carpeta".to_string())
}

/// Uploads a single file with exponential backoff retry on 429/5xx/transient network errors.
pub fn upload_file_retry(
    path: &Path,
    name: &str,
    target: &DriveTarget,
    state_dir: Option<&str>,
    max_retries: usize,
) -> Result<Uploaded, String> {
    let mut attempt = 0usize;
    loop {
        match upload_file(path, name, target, state_dir) {
            Ok(up) => return Ok(up),
            Err(e) if attempt < max_retries => {
                attempt += 1;
                let backoff_ms = (crate::effective_config::u64_de("drive.retry_base_ms", 250)
                    << attempt
                        .min(crate::effective_config::u64_de("drive.retry_shift_max", 5) as usize))
                .min(crate::effective_config::u64_de("drive.retry_max_ms", 8000));
                std::thread::sleep(std::time::Duration::from_millis(backoff_ms));
                let _ = e;
            }
            Err(e) => return Err(e),
        }
    }
}

/// High-speed concurrent directory sync to Google Drive (pure Rust, `ignore` + `std::thread::scope`).
/// Uploads largest files first with 16 MiB resumable chunks across `workers` threads and
/// verifies remote size before optionally deleting verified local files.
pub fn upload_dir_parallel(
    local_dir: &Path,
    remote_folder_name: &str,
    parent_id: &str,
    workers: usize,
    verify_delete: bool,
    state_dir: Option<&str>,
) -> Result<Value, String> {
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::Mutex;

    if !local_dir.is_dir() {
        return Err(format!("no existe directorio: {}", local_dir.display()));
    }
    let started = std::time::Instant::now();
    let root_folder_id = ensure_folder(remote_folder_name, parent_id, state_dir)?;

    let mut files: Vec<(PathBuf, PathBuf, u64)> = Vec::new();
    let walker = ignore::WalkBuilder::new(local_dir)
        .hidden(false)
        .git_ignore(false)
        .build();
    for entry in walker.flatten() {
        if !entry.file_type().map(|ft| ft.is_file()).unwrap_or(false) {
            continue;
        }
        let p = entry.path().to_path_buf();
        let rel = p.strip_prefix(local_dir).unwrap_or(&p).to_path_buf();
        let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
        files.push((p, rel, sz));
    }
    // Largest files first to free space and saturate 16 MiB chunk pipelines early.
    files.sort_by(|a, b| b.2.cmp(&a.2));

    let total_files = files.len();
    let total_bytes: u64 = files.iter().map(|f| f.2).sum();
    let folder_cache: Mutex<std::collections::HashMap<String, String>> =
        Mutex::new(std::collections::HashMap::new());
    let queue = Mutex::new(files);
    let uploaded_files = AtomicUsize::new(0);
    let uploaded_bytes = AtomicU64::new(0);
    let deleted_files = AtomicUsize::new(0);
    let last_report_ms = AtomicU64::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());
    // MEASURED (2026-12-12, the audit): 16 workers x 16 MiB of chunk buffers was
    // 256 MiB, the profile that lmkd kills on the phone (the repo records that
    // death in mobile/supervisor.rs).  The workers are capped so the buffers
    // stay under a budget of 64 MiB: with the default chunk that is 4 workers.
    let chunk = crate::effective_config::u64_de("drive.chunk_granularity", DRIVE_CHUNK_GRANULARITY)
        .max(1)
        .saturating_mul(crate::effective_config::u64_de("drive.upload_chunk_multiplier", 64).max(1))
        .min(32 * 1024 * 1024);
    let por_memoria = (64 * 1024 * 1024 / chunk.max(1)).max(1) as usize;
    let n_workers = workers.clamp(1, 16).min(por_memoria);

    let emit_progress = |force: bool| {
        let now_ms = started.elapsed().as_millis() as u64;
        let prev = last_report_ms.load(Ordering::Relaxed);
        if !force && now_ms.saturating_sub(prev) < 2000 {
            return;
        }
        if !force
            && last_report_ms
                .compare_exchange(prev, now_ms, Ordering::Relaxed, Ordering::Relaxed)
                .is_err()
        {
            return;
        }
        let f_done = uploaded_files.load(Ordering::Relaxed);
        let b_done = uploaded_bytes.load(Ordering::Relaxed);
        let elapsed_s = (now_ms as f64 / 1000.0).max(0.001);
        let mbps = (b_done as f64 / (1024.0 * 1024.0)) / elapsed_s;
        let pct = if total_bytes > 0 {
            (b_done as f64 / total_bytes as f64) * 100.0
        } else if total_files > 0 {
            (f_done as f64 / total_files as f64) * 100.0
        } else {
            100.0
        };
        let eta_s = if mbps > 0.001 && total_bytes > b_done {
            ((total_bytes - b_done) as f64 / (1024.0 * 1024.0)) / mbps
        } else {
            0.0
        };
        let err_count = errors.lock().map(|e| e.len()).unwrap_or(0);
        eprintln!(
            "[drive-sync] {}/{} files ({:.1}%) | {:.1}/{:.1} MiB | {:.2} MiB/s | ETA {:.0}s | errs {}",
            f_done,
            total_files,
            pct,
            b_done as f64 / (1024.0 * 1024.0),
            total_bytes as f64 / (1024.0 * 1024.0),
            mbps,
            eta_s,
            err_count
        );
        if let Some(sd) = state_dir {
            let p = Path::new(sd).join("drive_sync_progress.json");
            let tmp = Path::new(sd).join("drive_sync_progress.json.tmp");
            let payload = json!({
                "remote_folder": remote_folder_name,
                "uploaded_files": f_done,
                "total_files": total_files,
                "uploaded_bytes": b_done,
                "total_bytes": total_bytes,
                "percent": (pct * 10.0).round() / 10.0,
                "throughput_mib_s": (mbps * 100.0).round() / 100.0,
                "eta_secs": eta_s.round() as u64,
                "errors": err_count,
            });
            if std::fs::write(
                &tmp,
                serde_json::to_string_pretty(&payload).unwrap_or_default(),
            )
            .is_ok()
            {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
    };

    emit_progress(true);

    std::thread::scope(|s| {
        for _ in 0..n_workers {
            s.spawn(|| loop {
                let item = {
                    let mut q = queue.lock().unwrap_or_else(|p| p.into_inner());
                    q.pop()
                };
                let Some((abs_path, rel_path, expected_size)) = item else {
                    break;
                };
                // Resolve remote parent folder chain.
                let mut cur_parent = root_folder_id.clone();
                if let Some(parent_rel) = rel_path.parent() {
                    let mut acc = String::new();
                    for comp in parent_rel.components() {
                        let seg = comp.as_os_str().to_string_lossy().to_string();
                        if seg.is_empty() || seg == "." {
                            continue;
                        }
                        if !acc.is_empty() {
                            acc.push('/');
                        }
                        acc.push_str(&seg);
                        let cached = {
                            let c = folder_cache.lock().unwrap_or_else(|p| p.into_inner());
                            c.get(&acc).cloned()
                        };
                        if let Some(id) = cached {
                            cur_parent = id;
                        } else {
                            match ensure_folder(&seg, &cur_parent, state_dir) {
                                Ok(id) => {
                                    let mut c = folder_cache.lock().unwrap_or_else(|p| p.into_inner());
                                    c.insert(acc.clone(), id.clone());
                                    cur_parent = id;
                                }
                                Err(e) => {
                                    errors.lock().unwrap_or_else(|p| p.into_inner()).push(format!("{}: {}", acc, e));
                                    cur_parent.clear();
                                    break;
                                }
                            }
                        }
                    }
                }
                if cur_parent.is_empty() {
                    continue;
                }
                let fname = rel_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file.bin");
                let target = DriveTarget::folder(&cur_parent);
                match upload_file_retry(&abs_path, fname, &target, state_dir, 3) {
                    Ok(up) => {
                        uploaded_files.fetch_add(1, Ordering::Relaxed);
                        uploaded_bytes.fetch_add(up.bytes, Ordering::Relaxed);
                        if verify_delete && !up.file_id.is_empty() {
                            // MEASURED (2026-12-12, the audit): up.bytes == expected_size
                            // compared the local size with itself, so the local file
                            // was deleted without any proof that it is in Drive.  The
                            // read-back of the object decides; if it does not verify,
                            // the local copy STAYS (it is the only original).
                            let sha_local = sha256_file(&abs_path).unwrap_or_default();
                            match verificar_subida(&up.file_id, expected_size, &sha_local, state_dir) {
                                Ok(_) => {
                                    if std::fs::remove_file(&abs_path).is_ok() {
                                        deleted_files.fetch_add(1, Ordering::Relaxed);
                                    }
                                }
                                Err(e) => {
                                    errors.lock().unwrap_or_else(|p| p.into_inner()).push(format!(
                                        "{}: NO se borró (la lectura de Drive no verifica): {}",
                                        rel_path.display(),
                                        e
                                    ));
                                }
                            }
                        }
                    }
                    Err(e) => {
                        errors
                            .lock()
                            .unwrap()
                            .push(format!("{}: {}", rel_path.display(), e));
                    }
                }
                emit_progress(false);
            });
        }
    });

    emit_progress(true);

    let elapsed_s = started.elapsed().as_secs_f64().max(0.001);
    let bytes_done = uploaded_bytes.load(Ordering::Relaxed);
    let mbps = (bytes_done as f64 / (1024.0 * 1024.0)) / elapsed_s;
    let errs = errors.into_inner().unwrap_or_default();

    Ok(json!({
        "ok": errs.is_empty(),
        "root_folder_id": root_folder_id,
        "total_files": total_files,
        "uploaded_files": uploaded_files.load(Ordering::Relaxed),
        "deleted_files": deleted_files.load(Ordering::Relaxed),
        "uploaded_bytes": bytes_done,
        "elapsed_secs": (elapsed_s * 100.0).round() / 100.0,
        "throughput_mib_s": (mbps * 100.0).round() / 100.0,
        "workers": n_workers,
        "errors": errs,
    }))
}

/// Google Drive status report (no secrets).
pub fn status(state_dir: Option<&str>) -> Value {
    let mut st = google_auth::status(state_dir);
    st["api"] = json!({
        "upload": DRIVE_UPLOAD_API,
        "files": crate::drive_client::DRIVE_API,
        "chunk_bytes": crate::effective_config::u64_de("drive.chunk_granularity", DRIVE_CHUNK_GRANULARITY)
            .max(1)
            * crate::effective_config::u64_de("drive.upload_chunk_multiplier", 64).max(1),
        "transport": "nativo paralelo (ureq + ignore, Rust puro; 16 MiB chunks)",
    });
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("md_dn_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn sha256_de_un_fichero_conocido() {
        let d = tmp("sha");
        let f = d.join("a.txt");
        std::fs::write(&f, b"abc").unwrap();
        let h = sha256_file(&f).unwrap();
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn un_directorio_se_empaqueta_zip_con_su_contenido() {
        let d = tmp("zip");
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.txt"), b"uno").unwrap();
        std::fs::write(d.join("sub/b.txt"), b"dos").unwrap();
        let z = d.join("out.zip");
        zip_directory(&d, &z).unwrap();
        assert!(z.exists());
        let data = std::fs::read(&z).unwrap();
        // The PK\x03\x04 signature of the zip.
        assert_eq!(&data[..4], b"PK\x03\x04");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn subir_un_directorio_que_no_existe_falla_con_mensaje_util() {
        let e = upload_path(Path::new("/no/existe/esto"), "x.zip", "", None).unwrap_err();
        assert!(!e.is_empty());
    }
}
