// ! The network: the HTTPS client, the retries and the downloads.
//!
// ! WHY THE DOWNLOADS ARE TRIED AGAIN
//! --------------------------------
// ! The phone has a tight network: a connection that dies in the middle of
// ! a 43 MB download is normal, not an exception.  A failure that may be
// ! transient (a timeout, a 5xx, a broken connection) is tried again with a
// ! growing pause; a failure that will never succeed (a 404) is NOT tried
// ! again (it only wastes the battery of the phone).
//!
// ! WHY THE TOKEN IS OPTIONAL
//! -------------------------
// ! The releases are PUBLIC: without a credential the assets are downloaded
// ! from the public URL of GitHub.  When the vault of the phone carries a
//! token (or the environment exports `GITHUB_TOKEN`), the assets are
// ! downloaded through the API, which is the only way that works with a
// ! private repository.  The token NEVER travels in the URL and is NEVER
// ! written to the journal.

use std::path::Path;
use std::time::Duration;

use crate::release::Asset;

// / How many times a transient failure is tried again.
pub const DEFAULT_RETRIES: u32 = 3;

// / The budget of the connection.
pub const CONNECT_TIMEOUT_S: u64 = 20;

// / An HTTP agent with the budgets of the rescue.
pub fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .timeout_connect(Some(Duration::from_secs(CONNECT_TIMEOUT_S).min(timeout)))
        .timeout_per_read(Some(timeout))
        .build()
        .new_agent()
}

// / Why a request failed and whether it is worth trying again.
enum FetchError {
    // / It will never work (the asset does not exist).
    NotFound(String),
    // / The network gave up: it may work the next time.
    Transient(String),
    // / It is not the network: the request itself is wrong.
    Fatal(String),
}

/// Reads the token of the phone (`<state>/.gh_token`).
///
// / The file is 0600 on the phone.  A missing or empty file means "no
// /credential": the releases are public.
pub fn read_token_file(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let token = text.trim().to_string();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

// / Classifies an error of the HTTP client.
fn classify(error: ureq::Error) -> FetchError {
    match error {
        ureq::Error::StatusCode(code) if code == 404 || code == 410 => {
            FetchError::NotFound(format!("HTTP {code}"))
        }
        ureq::Error::StatusCode(code) if (500..600).contains(&code) => {
            FetchError::Transient(format!("HTTP {code}"))
        }
        ureq::Error::Timeout(_) => FetchError::Transient("the request timed out".to_string()),
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => {
            FetchError::Transient(error.to_string())
        }
        other => FetchError::Fatal(other.to_string()),
    }
}

// / One request, without retries.
fn fetch_text_once(
    url: &str,
    token: Option<&str>,
    accept: &str,
    timeout: Duration,
) -> Result<String, FetchError> {
    let agent = agent(timeout);
    let mut request = agent.get(url).header("Accept", accept);
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let response = request.call().map_err(classify)?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(FetchError::Fatal(format!("HTTP {status}")));
    }
    let mut body = response.into_body();
    body.read_to_string().map_err(classify)
}

/// Downloads a text (the JSON of the release, the `.sha256`).
pub fn get_text(
    url: &str,
    token: Option<&str>,
    accept: &str,
    timeout: Duration,
    retries: u32,
) -> Result<String, String> {
    let mut attempt = 0u32;
    loop {
        match fetch_text_once(url, token, accept, timeout) {
            Ok(text) => return Ok(text),
            Err(FetchError::Fatal(message)) => return Err(format!("{url}: {message}")),
            Err(FetchError::NotFound(message)) => return Err(format!("{url}: {message}")),
            Err(FetchError::Transient(message)) => {
                if attempt >= retries {
                    return Err(format!(
                        "{url}: {message} (it failed {attempts} times)",
                        attempts = attempt + 1
                    ));
                }
                attempt += 1;
                std::thread::sleep(Duration::from_secs(2 * attempt as u64));
            }
        }
    }
}

// /The JSON of the latest release.
pub fn get_latest_release(
    repo: &str,
    token: Option<&str>,
    timeout: Duration,
    retries: u32,
) -> Result<String, String> {
    get_text(
        &crate::release::api_latest_url(repo),
        token,
        "application/vnd.github+json",
        timeout,
        retries,
    )
}

/// Downloads a file to `dest` (through `dest.part`, so a broken download
// / never leaves a half file where the real one is expected).
pub fn download_to_file(
    url: &str,
    dest: &Path,
    token: Option<&str>,
    timeout: Duration,
    retries: u32,
) -> Result<u64, String> {
    let mut attempt = 0u32;
    loop {
        match download_once(url, dest, token, timeout) {
            Ok(bytes) => return Ok(bytes),
            Err(FetchError::Fatal(message)) => return Err(format!("{url}: {message}")),
            Err(FetchError::NotFound(message)) => return Err(format!("{url}: {message}")),
            Err(FetchError::Transient(message)) => {
                if attempt >= retries {
                    return Err(format!(
                        "{url}: {message} (it failed {attempts} times)",
                        attempts = attempt + 1
                    ));
                }
                attempt += 1;
                std::thread::sleep(Duration::from_secs(2 * attempt as u64));
            }
        }
    }
}

// / One download, without retries.
fn download_once(
    url: &str,
    dest: &Path,
    token: Option<&str>,
    timeout: Duration,
) -> Result<u64, FetchError> {
    use std::io::Read;
    let agent = agent(timeout);
    let mut request = agent.get(url).header("Accept", "application/octet-stream");
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let response = request.call().map_err(classify)?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(if status == 404 || status == 410 {
            FetchError::NotFound(format!("HTTP {status}"))
        } else {
            FetchError::Fatal(format!("HTTP {status}"))
        });
    }
    let mut body = response.into_body();
    let mut reader = body.as_reader();
    let part = part_path(dest);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            FetchError::Fatal(format!("could not create {}: {e}", parent.display()))
        })?;
    }
    let mut file = std::fs::File::create(&part)
        .map_err(|e| FetchError::Fatal(format!("could not create {}: {e}", part.display())))?;
    let mut buffer = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|e| FetchError::Transient(format!("the download was cut: {e}")))?;
        if read == 0 {
            break;
        }
        std::io::Write::write_all(&mut file, &buffer[..read])
            .map_err(|e| FetchError::Fatal(format!("could not write {}: {e}", part.display())))?;
        total += read as u64;
    }
    file.sync_all()
        .map_err(|e| FetchError::Fatal(format!("could not sync {}: {e}", part.display())))?;
    std::fs::rename(&part, dest).map_err(|e| {
        FetchError::Fatal(format!(
            "could not rename {} to {}: {e}",
            part.display(),
            dest.display()
        ))
    })?;
    Ok(total)
}

// / The temporary name of a download.
fn part_path(dest: &Path) -> std::path::PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// Downloads an asset of a release.
///
// /Without a token the public URL is used; with a token the API is used
// / (the only way that works with a private repository).
pub fn download_asset(
    repo: &str,
    asset: &Asset,
    dest: &Path,
    token: Option<&str>,
    timeout: Duration,
    retries: u32,
) -> Result<u64, String> {
    let (url, asset_token) = match token {
        Some(_) if asset.id > 0 => (crate::release::api_asset_url(repo, asset.id), token),
        _ => (asset.url.clone(), None),
    };
    download_to_file(&url, dest, asset_token, timeout, retries)
}
