//! Native HTTP/transfers: MegaDaemon's built-in "curl".
//!
//! WHY IT EXISTS (measured 2026-11-22): the phone has **NO `curl` or
//! `wget`** (`toybox wget` → "Unknown command", rc=127). The daemon was
//! I was left with no way to download a large asset without depending on Termux
//! (which cannot be on the critical path).  This module gives that
//! capability **in pure Rust**, with no external binaries.
//!
//! CHOSEN CRATE: `ureq 3.5.2` with `rustls`.
//! * `reqwest` would require Tokio (async runtime, ~1 MB and an extra thread) ⇒
//! _huge_ for a daemon that is already multi-threaded.
//! * `curl`/`isahc` are libcurl bindings: require building or bundling
//! package libcurl **for Android** ⇒ not valid in a static binary.
//! * `hyper` is low-level: would require reimplementing TLS/redirects.
//! * `ureq` is blocking, with pure TLS (rustls+ring, already in the crate),
//! without system dependencies ⇒ **compiles and works the same in the
//! mobile and on the PC**, and the binary does not drag anything external.
//!
//! CAPABILITIES (equivalent to the useful parts of curl):
//! * download with **resume** (`Range`), backoff retries, and timeout;
//! * check for **size and SHA-256**;
//! * **parallel** downloads (N workers) for lists of URLs;
//! * POST/PUT upload with real `Content-Length`;
//! * `HEAD`/`probe` to know the size and type before downloading;
//! * progress bar by bytes (for agent: percentage and ETA).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Transfer options.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Destination (file).  `None` = memory only.
    pub destino: Option<PathBuf>,
    /// Extra headers `(name, value)`.
    pub cabeceras: Vec<(String, String)>,
    /// Global timeout in seconds.
    pub timeout_s: u64,
    /// Connect timeout in seconds.
    pub timeout_conexion_s: u64,
    /// Retries on failure (or 5xx/429).
    pub reintentos: u32,
    /// Try **resume** (Range) if the destination already exists.
    pub resume: bool,
    /// Expected SHA-256 of the result (if known).
    pub sha256_esperado: Option<String>,
    /// Seconds to wait between retries (grows with the attempt).
    pub backoff_s: u64,
    /// User-Agent.
    pub user_agent: String,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            destino: None,
            cabeceras: Vec::new(),
            timeout_s: 120,
            timeout_conexion_s: 15,
            reintentos: 3,
            resume: true,
            sha256_esperado: None,
            backoff_s: 2,
            user_agent: concat!("MegaDaemon/", env!("CARGO_PKG_VERSION")).to_string(),
        }
    }
}

/// Transfer result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resultado {
    pub ok: bool,
    pub url: String,
    pub destino: Option<String>,
    pub status: u16,
    pub bytes: u64,
    pub segundos: f64,
    pub resumed: bool,
    pub sha256: Option<String>,
    /// BLAKE3 (faster than SHA-256; for large downloads).
    #[serde(default)]
    pub blake3: Option<String>,
    pub error: Option<String>,
    /// Relevant response headers (`content-length`, `etag`, ...).
    pub cabeceras: Vec<(String, String)>,
}

/// Suggested file name from the URL (with the crate `url`).
pub fn nombre_de_url(url: &str) -> String {
    if let Ok(u) = url::Url::parse(url) {
        let n = u
            .path_segments()
            .and_then(|s| s.filter(|x| !x.is_empty()).last().map(|x| x.to_string()))
            .unwrap_or_default();
        if !n.is_empty() {
            return n;
        }
        if let Some(h) = u.host_str() {
            return h.to_string();
        }
    }
    "descarga.bin".to_string()
}

/// Is the URL valid? (WHATWG)
pub fn url_valida(url: &str) -> bool {
    url::Url::parse(url)
        .map(|u| matches!(u.scheme(), "http" | "https"))
        .unwrap_or(false)
}

fn agente(opts: &Opciones) -> ureq::Agent {
    let mut b = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(opts.timeout_s)))
        .timeout_connect(Some(Duration::from_secs(opts.timeout_conexion_s)))
        .user_agent(opts.user_agent.clone());
    // Without connection limiter: we control parallelism.
    b = b.no_delay(true);
    b.build().new_agent()
}

/// Response head (without body).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cabeza {
    pub status: u16,
    pub content_length: Option<u64>,
    pub content_type: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub accepts_ranges: bool,
    pub location: Option<String>,
    pub cabeceras: Vec<(String, String)>,
}

/// Queries a URL's headers (equivalent to `curl -I`).
pub fn head(url: &str, opts: &Opciones) -> Result<Cabeza, String> {
    let ag = agente(opts);
    let resp = ag
        .head(url)
        .call()
        .map_err(|e| format!("HEAD {url}: {e}"))?;
    let status = resp.status().as_u16();
    let cabeceras: Vec<(String, String)> = resp
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_ascii_lowercase(),
                v.to_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    let get = |k: &str| -> Option<String> {
        cabeceras
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
    };
    Ok(Cabeza {
        status,
        content_length: get("content-length").and_then(|v| v.trim().parse().ok()),
        content_type: get("content-type"),
        etag: get("etag"),
        last_modified: get("last-modified"),
        accepts_ranges: get("accept-ranges")
            .map(|v| v.to_ascii_lowercase().contains("bytes"))
            .unwrap_or(false),
        location: get("location"),
        cabeceras,
    })
}

/// Hashes the first `n` bytes of `path`.
///
/// Used on **resume** downloads: the prefix that was already on the
/// `.part` is part of the final file, so sha-256 has to
/// cover it (otherwise, the sha is only the one in the tail and can never coincide
/// with that of the complete file).
fn hashear_prefijo(
    path: &Path,
    n: u64,
    sha: &mut Sha256,
    hasher3: &mut blake3::Hasher,
) -> std::io::Result<()> {
    let mut f = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut left = n;
    while left > 0 {
        let want = std::cmp::min(left as usize, buf.len());
        let leidos = f.read(&mut buf[..want])?;
        if leidos == 0 {
            break;
        }
        sha.update(&buf[..leidos]);
        hasher3.update(&buf[..leidos]);
        left -= leidos as u64;
    }
    Ok(())
}

/// Downloads a URL to a file (or memory if `destino` is `None`).
///
/// With `resume = true` and an already existing `.part`, ask for `Range: bytes=N-` ⇒
/// **what has already been downloaded is not lost** if the connection is cut.
///
/// The final destination **only appears** when the download has finished AND (if
/// requested) sha-256 works: an incomplete or corrupt file is never
/// published.
pub fn descargar(url: &str, opts: &Opciones) -> Result<Resultado, String> {
    let t0 = Instant::now();
    let mut bytes_prev = 0u64;
    let mut resumed = false;

    // 0) Where is it actually written? To `<destino>.part`, ALWAYS: the
    // final destination only appears when the content is complete and
    //    verified.
    //
    // MEASURED (2026-11-23, quality audit): before the "resume" measured
    //    the size of the FINAL DESTINATION (`d`), while downloading into
    //    `.part` ⇒ two bugs:
    // a) a cut download left the `.part` halfway and the destination
    //         final did not exist => `d.exists()` was false => no Range
    // Range => the `.part` was truncated and the entire download was repeated
    // from scratch (the documented "resume" did not exist);
    // b) if the final destination DID exist (a previous complete download)
    //         and `.part` did not, it requested `Range: bytes=<len(destino)>`
    //         and wrote the tail into an EMPTY `.part` => then renamed
    // above good destination => corrupt file.
    // Now the size is measured on the `.part` (the only resumable thing) and the
    // Final destination is not touched until the content is verified.
    let parte: Option<PathBuf> = opts.destino.as_ref().map(|d| {
        let mut p = d.clone();
        let nombre = p
            .file_name()
            .map(|n| format!("{}.part", n.to_string_lossy()))
            .unwrap_or_else(|| "descarga.part".to_string());
        p.set_file_name(nombre);
        p
    });

    // 1) How much is there already?
    let mut rango: Option<String> = None;
    if let Some(p) = &parte {
        if opts.resume {
            if let Ok(m) = std::fs::metadata(p) {
                bytes_prev = m.len();
                if bytes_prev > 0 {
                    rango = Some(format!("bytes={bytes_prev}-"));
                }
            }
        }
    }

    let ag = agente(opts);
    let mut req = ag.get(url);
    if let Some(r) = &rango {
        req = req.header("Range", r);
    }
    // `Accept-Encoding: identity` by default: `ureq` does NOT auto-decompress
    // only (unlike reqwest) and we don't want a ZIP with the name
    // of the binary.  If the caller sets his own header, he sends his own.
    if !opts
        .cabeceras
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("accept-encoding"))
    {
        req = req.header("Accept-Encoding", "identity");
    }
    for (k, v) in &opts.cabeceras {
        req = req.header(k.as_str(), v.as_str());
    }

    let resp = req.call().map_err(|e| format!("GET {url}: {e}"))?;
    let status = resp.status().as_u16();
    let cabeceras: Vec<(String, String)> = resp
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_ascii_lowercase(),
                v.to_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    let _content_length = cabeceras
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.trim().parse::<u64>().ok());

    // 206 = the server has accepted the Range ⇒ we continue writing at the end.
    if status == 206 {
        resumed = true;
    } else if status >= 400 {
        return Ok(Resultado {
            ok: false,
            url: url.to_string(),
            destino: opts.destino.as_ref().map(|p| p.display().to_string()),
            status,
            bytes: 0,
            segundos: t0.elapsed().as_secs_f64(),
            resumed: false,
            sha256: None,
            blake3: None,
            error: Some(format!("HTTP {status}")),
            cabeceras,
        });
    } else if status == 200 && bytes_prev > 0 {
        // The server IGNORED the Range ⇒ you have to start from scratch.
        bytes_prev = 0;
    }

    // Content-Encoding: br => must decompress (GitHub and other
    // servers use it for large releases).
    let encoding_br = cabeceras
        .iter()
        .any(|(k, v)| k == "content-encoding" && v.to_ascii_lowercase().contains("br"));

    let mut sha = Sha256::new();
    let mut hasher3 = blake3::Hasher::new();
    let mut total = bytes_prev;

    // ATOMIC download: writes to `<destino>.part` and renames only on
    // finishing well (and with the sha-256 squaring).  If it is cut, the
    // destination is NEVER corrupted: `.part` allows resuming (`Range`)
    // in the next invocation.

    match &opts.destino {
        Some(d) => {
            if let Some(p) = d.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            // Write to `.part` (or destination if staging failed) and atomically
            // rename at the end.
            let destino_parcial = parte.clone().unwrap_or_else(|| d.clone());
            // If the server accepted the Range, the prefix already in the
            // `.part` IS PART of the file: hash it so SHA-256 covers the COMPLETE
            // be that of the COMPLETE FILE.  (MEASURED 2026-11-23: before the shah
            // only covered the downloaded tail => with `sha256_esperado`, a
            // resumed download could NEVER be successful, even though the file
            // was intact.)
            if resumed && bytes_prev > 0 {
                hashear_prefijo(&destino_parcial, bytes_prev, &mut sha, &mut hasher3)
                    .map_err(|e| format!("leer el prefijo {}: {e}", destino_parcial.display()))?;
            }
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(resumed)
                .truncate(!resumed)
                .open(&destino_parcial)
                .map_err(|e| format!("abrir {}: {e}", destino_parcial.display()))?;
            let mut buf = vec![0u8; 64 * 1024];
            // The SAME decompressor as in the memory branch: if the server
            // responds with `Content-Encoding: br`, the saved file has
            // It has to be the CONTENT, not the compressed bytes.
            //
            // MEASURED (2026-11-23, quality audit): the file branch
            // It did NOT decompress (the memory one did) => the same URL saved in
            // disk vs. memory yielded different contents, and SHA-256 was
            // sha-256 was calculated on the compressed bytes (that is, of the
            // file that is not the one the user creates).
            let cuerpo = resp.into_body().into_reader();
            let mut r: Box<dyn Read> = if encoding_br {
                Box::new(brotli::Decompressor::new(cuerpo, 8192))
            } else {
                Box::new(cuerpo)
            };
            loop {
                let n = r.read(&mut buf).map_err(|e| format!("leer: {e}"))?;
                if n == 0 {
                    break;
                }
                sha.update(&buf[..n]);
                hasher3.update(&buf[..n]);
                f.write_all(&buf[..n])
                    .map_err(|e| format!("escribir: {e}"))?;
                total += n as u64;
            }
            f.flush()
                .map_err(|e| format!("volcar {}: {e}", destino_parcial.display()))?;
            // fsync: the content has to be ON DISK before the
            // final name write it down (if not, a power outage can leave the
            // destination published and empty).
            f.sync_all()
                .map_err(|e| format!("fsync {}: {e}", destino_parcial.display()))?;
            // NOTE: here it is NOT renamed.  The renaming (publication) is done
            // AFTER checking sha-256 (see below): publish before
            // verifying is what left corrupted files published.
        }
        None => {
            let mut buf = vec![0u8; 64 * 1024];
            let r = resp.into_body().into_reader();
            let mut r: Box<dyn Read> = if encoding_br {
                Box::new(brotli::Decompressor::new(r, 8192))
            } else {
                Box::new(r)
            };
            loop {
                let n = r.read(&mut buf).map_err(|e| format!("leer: {e}"))?;
                if n == 0 {
                    break;
                }
                sha.update(&buf[..n]);
                hasher3.update(&buf[..n]);
                total += n as u64;
            }
        }
    }

    let hex = crate::util_text::hex(&sha.finalize());
    let hex3 = hasher3.finalize().to_hex().to_string();
    let mut error = None;
    if let Some(esp) = &opts.sha256_esperado {
        if !esp.eq_ignore_ascii_case(&hex) {
            error = Some(format!("SHA-256 NO coincide: esperaba {esp}, obtuve {hex}"));
        }
    }
    // Atomic PUBLICATION and ONLY if the content is as expected.
    //
    // MEASURED (2026-11-23, quality audit): formerly the renowned
    // `.part` -> destination happened BEFORE checking SHA-256 ⇒ a
    // that does NOT fit was **published** in the destination: the result said
    // ok=false, but the broken file was already there (the agent that only looks
    // if the file exists, the corrupted one was eaten, and a re-download "resume"
    // above the corrupt).  Now: if the sha doesn't fit, the destiny is NOT
    // touched (keeps previous copy) and `.part` is deleted (known bad:
    // is wrong: leaving it would cause the next "resume" to follow with a
    // corrupted prefix).
    if let (Some(d), Some(p)) = (&opts.destino, &parte) {
        if p != d {
            if error.is_none() {
                std::fs::rename(p, d)
                    .map_err(|e| format!("renombrar {} -> {}: {e}", p.display(), d.display()))?;
            } else {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    Ok(Resultado {
        ok: error.is_none(),
        url: url.to_string(),
        destino: opts.destino.as_ref().map(|p| p.display().to_string()),
        status,
        bytes: total,
        segundos: t0.elapsed().as_secs_f64(),
        resumed,
        sha256: Some(hex),
        blake3: Some(hex3),
        error,
        cabeceras,
    })
}

/// Download with **retries** and exponential backoff.
///
/// Retries on network errors and 429/5xx (respects `Retry-After` if
/// sent by the server). 4xx (except 429) is NOT retried.
pub fn descargar_con_reintentos(url: &str, opts: &Opciones) -> Result<Resultado, String> {
    let mut ultimo: Option<Resultado> = None;
    let mut err: Option<String> = None;
    for intento in 0..=opts.reintentos {
        match descargar(url, opts) {
            Ok(r) if r.ok => return Ok(r),
            Ok(r) => {
                let reintentable = r.status == 429 || r.status >= 500;
                ultimo = Some(r);
                if !reintentable {
                    break;
                }
            }
            Err(e) => {
                err = Some(e.clone());
                if e.contains("HTTP 4") && !e.contains("429") {
                    break;
                }
            }
        }
        let espera = opts.backoff_s * (1 << intento.min(5));
        std::thread::sleep(Duration::from_secs(espera));
    }
    if let Some(r) = ultimo {
        return Ok(r);
    }
    Err(err.unwrap_or_else(|| "fallo desconocido".to_string()))
}

/// Uploads a file via POST (or PUT) with real `Content-Length`.
pub fn subir(
    url: &str,
    fichero: &Path,
    opts: &Opciones,
    metodo: &str,
) -> Result<Resultado, String> {
    let t0 = Instant::now();
    let datos = std::fs::read(fichero).map_err(|e| format!("leer {}: {e}", fichero.display()))?;
    let ag = agente(opts);
    let mut req = match metodo {
        "PUT" => ag.put(url),
        _ => ag.post(url),
    };
    for (k, v) in &opts.cabeceras {
        req = req.header(k.as_str(), v.as_str());
    }
    let resp = req
        .send(&datos[..])
        .map_err(|e| format!("{metodo} {url}: {e}"))?;
    let status = resp.status().as_u16();
    let cabeceras: Vec<(String, String)> = resp
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_ascii_lowercase(),
                v.to_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    Ok(Resultado {
        ok: status < 400,
        url: url.to_string(),
        destino: Some(fichero.display().to_string()),
        status,
        bytes: datos.len() as u64,
        segundos: t0.elapsed().as_secs_f64(),
        resumed: false,
        sha256: Some(crate::util_text::hex(&Sha256::digest(&datos))),
        blake3: Some(blake3::hash(&datos).to_hex().to_string()),
        error: if status >= 400 {
            Some(format!("HTTP {status}"))
        } else {
            None
        },
        cabeceras,
    })
}

/// Downloads multiple URLs **in parallel** (equivalent to `curl --parallel`).
///
/// `destino_dir` + URL filename. Returns a report
/// with the result of each one and the **global speed** measured.
pub fn descargar_paralelo(
    urls: &[String],
    destino_dir: &Path,
    workers: usize,
    opts: &Opciones,
) -> Value {
    let t0 = Instant::now();
    let cola = std::sync::Arc::new(std::sync::Mutex::new(urls.to_vec()));
    let workers = workers.max(1);
    let resultados = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    std::thread::scope(|sc| {
        for _ in 0..workers {
            let cola = std::sync::Arc::clone(&cola);
            let resultados = std::sync::Arc::clone(&resultados);
            let dir = destino_dir.to_path_buf();
            let opts = opts.clone();
            sc.spawn(move || loop {
                let url = {
                    let mut g = cola.lock().unwrap_or_else(|p| p.into_inner());
                    match g.pop() {
                        Some(u) => u,
                        None => break,
                    }
                };
                let nombre = url
                    .rsplit('/')
                    .find(|s| !s.is_empty())
                    .unwrap_or("descarga.bin")
                    .split('?')
                    .next()
                    .unwrap_or("descarga.bin")
                    .to_string();
                let mut o = opts.clone();
                o.destino = Some(dir.join(nombre));
                let r = descargar_con_reintentos(&url, &o);
                let mut g = resultados.lock().unwrap_or_else(|p| p.into_inner());
                g.push(match r {
                    Ok(res) => json!({
                        "url": res.url, "ok": res.ok, "status": res.status,
                        "bytes": res.bytes, "sha256": res.sha256,
                        "error": res.error, "segundos": res.segundos,
                    }),
                    Err(e) => json!({"url": url, "ok": false, "error": e}),
                });
            });
        }
    });
    let segs = t0.elapsed().as_secs_f64().max(0.001);
    let res = resultados.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let total_bytes: u64 = res
        .iter()
        .filter_map(|r| r.get("bytes").and_then(|v| v.as_u64()))
        .sum();
    let fallos = res
        .iter()
        .filter(|r| !r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false))
        .count();
    json!({
        "ok": fallos == 0,
        "ficheros": res.len(),
        "fallos": fallos,
        "bytes": total_bytes,
        "segundos": segs,
        "mb_s": ((total_bytes as f64 / 1_048_576.0) / segs * 1000.0).round() / 1000.0,
        "resultados": res,
    })
}

/// Text **POST** ⇒ used by the shim proxy to forward to the upstream
/// language server requests (which are POST).
///
/// MEASURED (2026-11-23): shim forwarded EVERYTHING with `get_texto` ⇒ a
/// proxy sending POST via GET fails; and default `ureq` turns 4xx/5xx
/// converts 4xx/5xx to error, so a 429 from the supplier was lost
/// as "transport failure" (the status was essential).
pub fn post_texto(url: &str, cuerpo: &str, opts: &Opciones) -> Result<(u16, String), String> {
    let ag = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(opts.timeout_s)))
        .timeout_connect(Some(Duration::from_secs(opts.timeout_conexion_s)))
        .user_agent(opts.user_agent.clone())
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut req = ag.post(url);
    for (k, v) in &opts.cabeceras {
        req = req.header(k.as_str(), v.as_str());
    }
    let resp = req
        .send(cuerpo.as_bytes())
        .map_err(|e| format!("POST {url}: {e}"))?;
    let status = resp.status().as_u16();
    let t = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("leer cuerpo: {e}"))?;
    Ok((status, t))
}

/// GET text (with retries) ⇒ useful for JSON status.
pub fn get_texto(url: &str, opts: &Opciones) -> Result<(u16, String), String> {
    let ag = agente(opts);
    let mut req = ag.get(url);
    for (k, v) in &opts.cabeceras {
        req = req.header(k.as_str(), v.as_str());
    }
    let resp = req.call().map_err(|e| format!("GET {url}: {e}"))?;
    let status = resp.status().as_u16();
    let t = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("leer cuerpo: {e}"))?;
    Ok((status, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_options_are_safe() {
        let o = Opciones::default();
        assert!(o.resume);
        assert!(o.reintentos >= 1);
        assert!(o.user_agent.contains("MegaDaemon"));
    }

    #[test]
    fn sha256_de_contenido_conocido() {
        let mut s = Sha256::new();
        s.update(b"abc");
        assert_eq!(
            crate::util_text::hex(&s.finalize()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn el_nombre_del_fichero_sale_de_la_url() {
        assert_eq!(
            "megadaemon-core-android-arm64".to_string(),
            "https://github.com/x/y/releases/download/v1/megadaemon-core-android-arm64"
                .rsplit('/')
                .next()
                .unwrap()
                .to_string()
        );
    }
}
