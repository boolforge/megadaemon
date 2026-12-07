// ! The release of GitHub: the JSON, the assets and the choice of the pair.
//!
// ! THE RELEASE API
//! ---------------
//! `https://api.github.com/repos/{owner}/{name}/releases/latest` answers the
// ! tag and the list of the assets.  Every asset carries its id, its name and
// ! the URL where it can be downloaded.
//!
// ! WHY THE ASSETS ARE PAIRED
//! -------------------------
//! The release publishes BOTH the binary and its `.sha256`, and sometimes
// ! also a copy with the short commit in the name (for example
//! `megadaemon-core-android-arm64-8e0f891`).  The binary and its checksum
// ! MUST come from the same build: the checksum of one build is worthless for
// ! another one.  So the rule is: the binary is chosen first and the
// ! checksum is the one that carries ITS name.

use serde::Deserialize;

/// An asset of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    // /The name of the file.
    pub name: String,
    // / The id of the asset in the API (needed to download it with a token).
    pub id: u64,
    // / The public URL of the download.
    pub url: String,
    // / The size of the file, in bytes (zero when the API does not say it).
    pub size: u64,
}

// / A release and its assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The tag of the release (for example `v8e0f891`).
    pub tag: String,
    // / The assets of the release.
    pub assets: Vec<Asset>,
}

// / The pair of assets that the rescue needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    // / The binary of the daemon.
    pub binary: Asset,
    // / The published SHA-256 of that binary.
    pub checksum: Asset,
}

#[derive(Debug, Deserialize)]
struct RawRelease {
    #[serde(default)]
    tag_name: Option<String>,
    #[serde(default)]
    assets: Option<Vec<RawAsset>>,
}

#[derive(Debug, Deserialize)]
struct RawAsset {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    browser_download_url: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

// / Reads the JSON of a release.
pub fn parse_release(json: &str) -> Result<Release, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("the release is not a valid JSON: {e}"))?;
    if !value.is_object() {
        return Err("the release is not a JSON object".to_string());
    }
    let raw: RawRelease = serde_json::from_value(value)
        .map_err(|e| format!("the release is not a valid JSON: {e}"))?;
    let mut assets = Vec::new();
    for asset in raw.assets.unwrap_or_default() {
        let Some(name) = asset.name else { continue };
        let Some(url) = asset.browser_download_url else {
            continue;
        };
        assets.push(Asset {
            name,
            id: asset.id.unwrap_or(0),
            url,
            size: asset.size.unwrap_or(0),
        });
    }
    Ok(Release {
        tag: raw.tag_name.unwrap_or_default(),
        assets,
    })
}

// / Whether a name is the base name with a short commit appended
/// (`megadaemon-core-android-arm64-8e0f891`).
///
// / The short commit of this repo is SEVEN characters (the daemon publishes
// / the first seven of the commit) and the CI of other repositories uses
// /eight: both are accepted.
fn is_committed_variant(name: &str, base: &str) -> bool {
    let Some(suffix) = name.strip_prefix(&format!("{base}-")) else {
        return false;
    };
    matches!(suffix.len(), 7 | 8) && suffix.chars().all(|c| c.is_ascii_hexdigit())
}

// / Chooses the binary and its published checksum.
///
// / The exact name wins; a copy with the short commit in the name is the
// / fallback, and the checksum is ALWAYS the one that carries the name of the
// /chosen binary (so both files come from the same build).
pub fn choose_assets(release: &Release, base: &str) -> Result<Chosen, String> {
    let mut candidates: Vec<&Asset> = release.assets.iter().filter(|a| a.name == base).collect();
    if candidates.is_empty() {
        let mut variants: Vec<&Asset> = release
            .assets
            .iter()
            .filter(|a| is_committed_variant(&a.name, base))
            .collect();
        variants.sort_by(|a, b| a.name.cmp(&b.name));
        candidates = variants;
    }
    if candidates.is_empty() {
        return Err(format!(
            "the release {} does not publish '{base}'",
            if release.tag.is_empty() {
                "published"
            } else {
                &release.tag
            }
        ));
    }
    for binary in candidates {
        let wanted = format!("{}.sha256", binary.name);
        if let Some(checksum) = release.assets.iter().find(|a| a.name == wanted) {
            return Ok(Chosen {
                binary: binary.clone(),
                checksum: checksum.clone(),
            });
        }
    }
    Err(format!(
        "the release does not publish the '.sha256' of '{base}' (neither the exact name nor a committed variant)"
    ))
}

// /The URL of the latest release through the API.
pub fn api_latest_url(repo: &str) -> String {
    format!("https://api.github.com/repos/{repo}/releases/latest")
}

// / The URL of an asset through the API (it works with a private repository).
pub fn api_asset_url(repo: &str, id: u64) -> String {
    format!("https://api.github.com/repos/{repo}/releases/assets/{id}")
}

// / The public URL of an asset of the latest release.
pub fn public_asset_url(repo: &str, name: &str) -> String {
    format!("https://github.com/{repo}/releases/latest/download/{name}")
}
