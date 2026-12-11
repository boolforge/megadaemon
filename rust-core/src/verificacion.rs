//! The VERIFICATION of the publications (Drive and GitHub) as pure logic.
//!
//! WHY THIS MODULE
//! --------------------
//! MEASURED (2026-12-08, the owner's phone):
//! * the installation report reached Drive and the phone said it did NOT
//!   (the script judged the result with a fragile pattern and the exit code
//!   was 0 even when the upload failed);
//! * the publication of the channel to the repo could answer 200/201 and the
//!   repo keep the PREVIOUS version => the sandbox chased a dead tunnel.
//!
//! A publication that cannot be READ BACK is a failure.  The two functions
//! of this module are that read-back:
//!
//! * `verificar_archivo_con`: the object uploaded to Drive is fetched with
//!   `files.get` and its size is compared with the local file;
//! * `verificar_publicacion_con`: the published `state/channel.json` is
//!   fetched from the **raw** URL and the URL of the tunnel is compared with
//!   the one that was published.
//!
//! Both take the HTTP GET as a CLOSURE (`FnMut(&str) -> Result<(u16, String),
//! String>`) => the production code injects `ureq` and the tests inject a
//! FAKE transport: the logic is proven WITHOUT a network, without a token and
//! without an account.
//!
//! The module has NO dependency of its own (only `serde_json` and the standard
//! library) on purpose: the same source file can be compiled and proven in
//! isolation, with the real modules of the crate as the production wrappers.
//!
//! The transient answers (408/429/5xx) and the network errors are retried
//! with an exponential backoff and a bounded number of attempts; the final
//! failure is LOUD and names the REAL cause (the HTTP status, the size that
//! was found, the URL that is in the repo), never a guess.

use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Truncates a body so the error messages stay readable.
fn recorte(body: &str) -> String {
    body.chars().take(200).collect()
}

/// Epoch in seconds (0 if the clock is broken).
fn ahora_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The HTTP answers that are TRANSIENT: the same list that the rest of the
/// Drive path uses (`drive_native::is_transient_status` delegates here so
/// there is ONE list and not two).
pub fn es_transitorio(st: u16) -> bool {
    matches!(st, 408 | 429 | 500 | 502 | 503 | 504)
}

/// The exponential backoff between two attempts.
fn esperar(intento: u32, base_ms: u64) {
    let ms = base_ms.saturating_mul(1u64 << intento.min(5));
    std::thread::sleep(Duration::from_millis(ms));
}

/// Reads the uploaded object back and confirms that it EXISTS and that its
/// size matches the local file.
///
/// * `api_base`: the base URL of the Drive API.
/// * `espera_ms`: the base of the backoff between attempts (0 in the tests).
/// * `intentos`: the bounded number of attempts.
///
/// MEASURED (2026-12-08): the upload answered "ok" and the object was not in
/// Drive (or it arrived truncated) => the root read a file that was not the
/// one the daemon sent.
pub fn verificar_archivo_con<F>(
    get: &mut F,
    api_base: &str,
    file_id: &str,
    bytes: u64,
    espera_ms: u64,
    intentos: u32,
) -> Result<(), String>
where
    F: FnMut(&str) -> Result<(u16, String), String>,
{
    if file_id.is_empty() {
        return Err("Drive no devolvió el id del fichero subido".to_string());
    }
    let url =
        format!("{api_base}/{file_id}?fields=id,name,size,md5Checksum&supportsAllDrives=true");
    let intentos = intentos.max(1);
    let mut last = String::new();
    for intento in 0..intentos {
        match get(&url) {
            Ok((st, body)) => {
                if st == 200 {
                    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                    match v.get("size").and_then(|x| x.as_u64()) {
                        Some(remoto) if remoto == bytes => return Ok(()),
                        Some(remoto) => {
                            // The metadata of Drive can lag a moment after
                            // the upload: it is retried before failing.
                            last =
                                format!("el fichero en Drive mide {remoto} B y el local {bytes} B");
                            if intento + 1 < intentos {
                                esperar(intento, espera_ms);
                                continue;
                            }
                        }
                        None => {
                            last =
                                format!("Drive no devolvió el tamaño del fichero (id {file_id})");
                        }
                    }
                    break;
                }
                if st == 401 {
                    last = "401 unauthorized al leer el fichero subido".to_string();
                    if intento + 1 < intentos {
                        esperar(intento, espera_ms);
                        continue;
                    }
                    break;
                }
                if es_transitorio(st) && intento + 1 < intentos {
                    last = format!("HTTP {st} al leer el fichero subido");
                    esperar(intento, espera_ms);
                    continue;
                }
                return Err(format!(
                    "verificar en Drive devolvió HTTP {st}: {}",
                    recorte(&body)
                ));
            }
            Err(e) => {
                last = e;
                if intento + 1 < intentos {
                    esperar(intento, espera_ms);
                    continue;
                }
            }
        }
    }
    Err(format!("no se pudo verificar el fichero en Drive: {last}"))
}

/// Reads the published channel back from the **raw** URL and confirms that it
/// carries the URL that was published.
///
/// MEASURED (2026-12-08): the PUT of the Contents API answered 200/201 and
/// the repo kept the PREVIOUS version => the sandbox chased a tunnel that was
/// dead.
///
/// The CDN of `raw.githubusercontent.com` can lag a few seconds behind the
/// commit, so the read is retried with an exponential backoff; the final
/// failure names the real cause (the HTTP status or the URL that was found).
pub fn verificar_publicacion_con<F>(
    get: &mut F,
    owner: &str,
    repo: &str,
    path: &str,
    quick_esperado: &str,
    espera_ms: u64,
    intentos: u32,
) -> Result<Value, String>
where
    F: FnMut(&str) -> Result<(u16, String), String>,
{
    let url = format!(
        "https://raw.githubusercontent.com/{owner}/{repo}/main/{path}?v={}",
        ahora_epoch()
    );
    let intentos = intentos.max(1);
    let mut last = String::new();
    for intento in 0..intentos {
        match get(&url) {
            Ok((st, body)) => {
                if st == 200 {
                    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                    let quick = v
                        .get("quick")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if quick == quick_esperado {
                        return Ok(v);
                    }
                    last = format!(
                        "el repo tiene quick={:?} y se publicó {:?}",
                        quick, quick_esperado
                    );
                } else if st == 429 || st >= 500 {
                    last = format!("HTTP {st} al leer el canal publicado");
                } else {
                    return Err(format!(
                        "leer el canal publicado devolvió HTTP {st}: {}",
                        recorte(&body)
                    ));
                }
            }
            Err(e) => {
                last = e;
            }
        }
        if intento + 1 < intentos {
            esperar(intento, espera_ms);
        }
    }
    Err(format!("no se pudo verificar el canal publicado: {last}"))
}
