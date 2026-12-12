//! **The token vault** — an encrypted, versioned backup of the daemon's tokens.
//!
//! WHY
//! ---
//! The lane is "the tokens of MegaDaemon are never lost". The measurement
//! (see `REPORT.md`) says: **every** credential of the daemon lives in a
//! plain file of the state directory, and **nothing** in the tree backs those
//! files up. A rotation, a reinstall, a factory reset or a truncated write
//! takes the provider keys, the Drive credential and the API key of the
//! daemon with it, and the recovery is "type the key again".
//!
//! This module is the format and the crypto of that backup:
//!
//! * **KDF**: Argon2id (RFC 9106) — the same KDF and the same parameter
//!   ranges as the rest of the repo (`crate::backup_crypto`), so there is
//!   one KDF in the codebase, not two.
//! * **AEAD**: AEGIS-256 (RFC 10032) — `crate::aegis`, the AEAD the repo
//!   already has, validated against the official vectors.
//! * **Passphrase**: only the owner knows it. It is **never** stored, never
//!   logged and never written to a report: the container carries a *key-check*
//!   (SHA-256 tagged) so the passphrase can be verified without decrypting.
//!
//! THE FORMAT (`MDTK1`)
//! --------------------
//! ```
//! [0     .. 2048)  HEADER   magic "MDTK1" | version | flags | kdf id | aead id
//!                          | header json length | header json (space padded)
//! [2048  .. +N)     CIPHERTEXT  (N = payload_len, the plaintext length)
//! [.. +16)          TAG      AEGIS-256, 128 bits
//! [.. +36)          FOOTER  sha256(CIPHERTEXT) | u32 payload_len
//! ```
//!
//! * The **header is the AAD** of the AEAD ⇒ the manifest (the entries, their
//!   sizes and their hashes), the KDF parameters and the nonce are
//!   **authenticated**: nobody can change an entry without breaking the tag.
//! * The **footer** is not authenticated, but it is a hash of the ciphertext:
//!   a truncated or corrupted file is detected **without** the passphrase.
//! * The **length** is authenticated too (AEGIS finalizes with the message
//!   length) ⇒ a truncation cannot pass the tag either.
//!
//! The three levels of verification, from cheap to strong:
//!
//! | level | needs the passphrase | detects |
//! |---|---|---|
//! | `verify` | no | truncation, corruption, a broken header |
//! | `verify_with_passphrase` | yes | everything above + tampering + a wrong passphrase |
//! | `open` | yes | the above + the hash of every file |
//!
//! VERSIONS
//! --------
//! * **v1** (`MDTK1`) is the current format.
//! * **v0** (`MDTK0`) was the first iteration: a plain concatenation of the
//!   files, **without** encryption and without a manifest. It is still
//!   **readable** (and migratable) so that a backup taken by an older build
//!   is never lost: `migrate` turns it into a v1 container.
//!
//! LIMITS
//! ------
//! The whole vault is sealed in memory: the payload is capped at
//! [`MAX_PAYLOAD_BYTES`]. The token vault is a few kilobytes; this module
//! is **not** the backup of the user data (that one is `crate::backup_vault`).

use crate::aegis;
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// The contract of the format
// ---------------------------------------------------------------------------

/// Magic of the current container (`MDTK1`).
pub const VAULT_MAGIC: &[u8; 5] = b"MDTK1";
/// Magic of the legacy container (`MDTK0`, the pre-encryption format).
pub const LEGACY_MAGIC: &[u8; 5] = b"MDTK0";
/// The version this build writes.
pub const VAULT_VERSION: u8 = 1;
/// The version of the legacy (plain) container.
pub const LEGACY_VERSION: u8 = 0;
/// The name of the format (in the header and in the reports).
pub const FORMAT_NAME: &str = "MDTK1";
/// Fixed size of the header (the AAD of the AEAD).
pub const HEADER_SIZE: usize = 2048;
/// Size of the AEAD tag (128 bits).
pub const TAG_LEN: usize = 16;
/// Size of the AEAD key (256 bits).
pub const KEY_LEN: usize = 32;
/// Size of the AEAD nonce (256 bits, RFC 10032).
pub const NONCE_LEN: usize = 32;
/// Size of the KDF salt.
pub const SALT_LEN: usize = 16;
/// Size of the footer (sha256 of the ciphertext + the length).
pub const FOOTER_LEN: usize = 36;
/// Label of the key-check (it tags the derived key).
pub const LABEL_KEY_CHECK: &str = "MDTK1-aegis256-key-check-v1";
/// The cipher id in the header (4 = AEGIS-256, the same id as Swift Backup).
pub const CIPHER_AEGIS256: u8 = 4;
/// The KDF id in the header (1 = Argon2id, the same id as Swift Backup).
pub const KDF_ARGON2ID: u8 = 1;
/// Default number of Argon2id passes.
pub const DEFAULT_ITERATIONS: u32 = 3;
/// Default Argon2id memory (KiB): 16 MiB, cheap enough for the phone.
pub const DEFAULT_MEMORY_KIB: u32 = 16384;
/// Default Argon2id parallelism.
pub const DEFAULT_PARALLELISM: u32 = 4;
/// The payload is sealed in memory: this is the ceiling.
pub const MAX_PAYLOAD_BYTES: usize = 8 * 1024 * 1024;

// ---------------------------------------------------------------------------
// The files that hold a token or a credential
// ---------------------------------------------------------------------------

/// The files of the state directory that hold a token or a credential.
///
/// The list is **explicit** (not a glob): a secret that appears in a file
/// nobody thought of is not backed up, and a file that is not a secret does
/// not get copied into a backup that leaves the device.
pub const SECRET_FILES: &[&str] = &[
    "providers.json",
    ".gh_token",
    "gdrive_credentials.json",
    "gdrive_credentials.json.bak",
    "drive_auth_pendiente.json",
    "megadaemon_api.key",
    "megadaemon_api.keys",
    "cockpit_token",
    "agy_proxy.secret",
    "credenciales.json",
];

/// The directories of the state directory that hold a secret.
pub const SECRET_DIRS: &[&str] = &["cert_vault"];

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

/// Bytes in lowercase hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Bytes from lowercase hexadecimal.
pub fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err("hexadecimal of odd length".to_string());
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let b = s.as_bytes();
    for i in (0..b.len()).step_by(2) {
        let hi = (b[i] as char)
            .to_digit(16)
            .ok_or_else(|| format!("invalid hexadecimal at the position {i}"))?;
        let lo = (b[i + 1] as char)
            .to_digit(16)
            .ok_or_else(|| format!("invalid hexadecimal at the position {}", i + 1))?;
        out.push((hi * 16 + lo) as u8);
    }
    Ok(out)
}

/// The SHA-256 of a buffer, in lowercase hexadecimal.
pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

/// The fingerprint that travels in the reports: 16 hex chars of the SHA-256.
///
/// It is enough to tell whether the installed key is the expected one and
/// useless to use it.
pub fn sha16(data: &[u8]) -> String {
    sha256_hex(data)[..16].to_string()
}

/// Cryptographically random bytes (`/dev/urandom`), with a **non**
/// cryptographic fallback if the device does not expose it.
fn random_bytes(n: usize) -> Vec<u8> {
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        let mut buf = vec![0u8; n];
        if f.read_exact(&mut buf).is_ok() {
            return buf;
        }
    }
    // Fallback: clock + pid + counter (NOT cryptographic).
    let mut seed = Vec::new();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    seed.extend_from_slice(&now.to_le_bytes());
    seed.extend_from_slice(&std::process::id().to_le_bytes());
    let mut out = Vec::with_capacity(n);
    let mut counter: u64 = 0;
    while out.len() < n {
        let mut h = Sha256::new();
        h.update(&seed);
        h.update(&counter.to_le_bytes());
        out.extend_from_slice(&h.finalize());
        counter += 1;
    }
    out.truncate(n);
    out
}

// ---------------------------------------------------------------------------
// The structures of the header
// ---------------------------------------------------------------------------

/// The parameters of the KDF (Argon2id, RFC 9106).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    /// The method (`argon2id`).
    pub method: String,
    /// The number of passes (`t`).
    pub iterations: u32,
    /// The memory in KiB (`m`).
    pub memory_kib: u32,
    /// The parallelism (`p`).
    pub parallelism: u32,
    /// The length of the derived key in bytes.
    pub output_len: usize,
    /// The salt, in hexadecimal.
    pub salt: String,
}

impl Default for KdfParams {
    fn default() -> Self {
        KdfParams {
            method: "argon2id".to_string(),
            iterations: DEFAULT_ITERATIONS,
            memory_kib: DEFAULT_MEMORY_KIB,
            parallelism: DEFAULT_PARALLELISM,
            output_len: KEY_LEN,
            salt: hex(&random_bytes(SALT_LEN)),
        }
    }
}

/// One file of the vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The path of the file, relative to the state directory.
    pub path: String,
    /// The size of the file in bytes.
    pub size: u64,
    /// The POSIX permissions (for example 384 = 0600).
    pub mode: u32,
    /// The SHA-256 of the contents, in hexadecimal.
    pub sha256: String,
}

/// The manifest of a container (the header).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The name of the format (`MDTK1`).
    pub format: String,
    /// The version of the format.
    pub version: u8,
    /// When it was created (epoch seconds).
    pub created_at: u64,
    /// The KDF parameters.
    pub kdf: KdfParams,
    /// The AEAD (`aegis-256`).
    pub aead: String,
    /// The key-check (hex): it verifies the passphrase without decrypting.
    pub key_check: String,
    /// The nonce of the AEAD (hex).
    pub nonce: String,
    /// The length of the payload in bytes.
    pub payload_len: u64,
    /// The SHA-256 of the **plaintext** payload (hex).
    pub payload_sha256: String,
    /// The length of the AEAD tag.
    pub tag_len: usize,
    /// The files of the vault.
    pub entries: Vec<Entry>,
    /// The sum of the sizes of the files.
    pub total_plain_bytes: u64,
    /// Where the vault came from (informative).
    pub source: String,
}

/// A file of the vault, in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultFile {
    /// The path of the file, relative to the state directory.
    pub path: String,
    /// The contents.
    pub data: Vec<u8>,
    /// The POSIX permissions (for example 384 = 0600).
    pub mode: u32,
}

impl VaultFile {
    /// A file with the default permissions (0600).
    pub fn new(path: &str, data: Vec<u8>) -> VaultFile {
        VaultFile {
            path: path.to_string(),
            data,
            mode: 0o600,
        }
    }
}

/// One secret of the state directory, measured (never its value).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventoryEntry {
    /// The path, relative to the state directory.
    pub path: String,
    /// The size in bytes (0 when it is absent).
    pub size: u64,
    /// The POSIX permissions (0 when it is absent).
    pub mode: u32,
    /// The SHA-256 of the contents (empty when it is absent).
    pub sha256: String,
    /// The fingerprint (16 hex chars) of the contents.
    pub sha16: String,
    /// Whether the file exists.
    pub present: bool,
}

/// The result of a verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyReport {
    /// The format of the container.
    pub format: String,
    /// The version of the container.
    pub version: u8,
    /// When it was created (epoch seconds).
    pub created_at: u64,
    /// The number of files in the vault.
    pub entries: usize,
    /// The sum of the sizes of the files.
    pub total_plain_bytes: u64,
    /// The length declared by the header.
    pub payload_len: u64,
    /// The real length of the file.
    pub file_len: u64,
    /// Whether the ciphertext matches the hash of the footer.
    pub payload_sha256_ok: bool,
    /// Whether the AEAD tag checks out (`None`: it was not checked).
    pub tag_ok: Option<bool>,
    /// Whether the key-check matches (`None`: it was not checked).
    pub key_check_ok: Option<bool>,
    /// Whether the file looks truncated.
    pub truncated: bool,
    /// Whether the file looks tampered with.
    pub tampered: bool,
    /// Whether the file is a container of this format.
    pub valid_container: bool,
    /// A one line summary for the report.
    pub message: String,
}

// ---------------------------------------------------------------------------
// The key: derivation, key-check
// ---------------------------------------------------------------------------

/// Derives the master key from the passphrase (Argon2id, RFC 9106).
pub fn derive_key(kdf: &KdfParams, passphrase: &str) -> Result<Vec<u8>, String> {
    if passphrase.is_empty() {
        return Err("the passphrase cannot be empty".to_string());
    }
    if kdf.method != "argon2id" {
        return Err(format!("KDF not supported: {}", kdf.method));
    }
    let salt = unhex(&kdf.salt)?;
    if salt.len() < 8 {
        return Err(format!("the salt is too short ({} bytes)", salt.len()));
    }
    if kdf.output_len < 16 {
        return Err(format!("the key is too short ({} bytes)", kdf.output_len));
    }
    if kdf.memory_kib < 8 * kdf.parallelism.max(1) {
        return Err("the memory of Argon2id must be at least 8 * parallelism".to_string());
    }
    let params = Params::new(
        kdf.memory_kib,
        kdf.iterations,
        kdf.parallelism,
        Some(kdf.output_len),
    )
    .map_err(|e| format!("invalid Argon2id parameters: {e}"))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = vec![0u8; kdf.output_len];
    argon
        .hash_password_into(passphrase.as_bytes(), &salt, &mut out)
        .map_err(|e| format!("the key could not be derived: {e}"))?;
    Ok(out)
}

/// The key-check: SHA-256 tagged with the derived key.
///
/// It is the same trick as Swift Backup: the passphrase is verified **without
/// decrypting** anything.
pub fn key_check(key: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(LABEL_KEY_CHECK.as_bytes());
    h.update(CIPHER_AEGIS256.to_le_bytes());
    h.update(key);
    hex(&h.finalize())
}

/// Compares two key-checks in **constant time**.
pub fn key_check_eq(a: &str, b: &str) -> bool {
    match (unhex(a), unhex(b)) {
        (Ok(a), Ok(b)) => aegis::ct_eq(&a, &b),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// The payload
// ---------------------------------------------------------------------------

/// Serializes the files of the vault into the payload.
///
/// Layout: `[u32 name length][name][u64 size][bytes]`, repeated.
fn pack_payload(files: &[VaultFile]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for f in files {
        let name = f.path.as_bytes();
        if name.len() > u16::MAX as usize {
            return Err(format!("the name of an entry is too long: {}", f.path));
        }
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(&(f.data.len() as u64).to_le_bytes());
        out.extend_from_slice(&f.data);
    }
    if out.len() > MAX_PAYLOAD_BYTES {
        return Err(format!(
            "the vault is too big to seal in memory ({} bytes, the ceiling is {})",
            out.len(),
            MAX_PAYLOAD_BYTES
        ));
    }
    Ok(out)
}

/// Reads the files of the vault out of the payload.
fn unpack_payload(payload: &[u8]) -> Result<Vec<VaultFile>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < payload.len() {
        if pos + 4 > payload.len() {
            return Err("the payload is truncated (name length)".to_string());
        }
        let name_len = u32::from_le_bytes(
            payload[pos..pos + 4]
                .try_into()
                .map_err(|_| "the payload is truncated (name length)")?,
        ) as usize;
        pos += 4;
        if pos + name_len + 8 > payload.len() {
            return Err("the payload is truncated (name)".to_string());
        }
        let path = String::from_utf8(payload[pos..pos + name_len].to_vec())
            .map_err(|_| "an entry of the payload has a name that is not UTF-8".to_string())?;
        pos += name_len;
        let size = u64::from_le_bytes(
            payload[pos..pos + 8]
                .try_into()
                .map_err(|_| "the payload is truncated (size)")?,
        ) as usize;
        pos += 8;
        if pos + size > payload.len() {
            return Err(format!("the payload is truncated (the data of {path})"));
        }
        out.push(VaultFile {
            path,
            data: payload[pos..pos + size].to_vec(),
            mode: 0o600,
        });
        pos += size;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// The header
// ---------------------------------------------------------------------------

/// Encodes the header: exactly `HEADER_SIZE` bytes.
fn encode_header(manifest: &Manifest) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(manifest)
        .map_err(|e| format!("the manifest does not serialize: {e}"))?;
    if json.len() + 12 > HEADER_SIZE {
        return Err("the manifest does not fit in the header".to_string());
    }
    let mut out = Vec::with_capacity(HEADER_SIZE);
    out.extend_from_slice(VAULT_MAGIC);
    out.push(manifest.version);
    out.push(0x01); // flags: the payload is encrypted
    out.push(KDF_ARGON2ID);
    out.push(CIPHER_AEGIS256);
    out.push(0); // reserved
    out.extend_from_slice(&(json.len() as u16).to_le_bytes());
    out.extend_from_slice(&json);
    // The padding is spaces: they are legal separators in JSON.
    while out.len() < HEADER_SIZE {
        out.push(b' ');
    }
    out.truncate(HEADER_SIZE);
    Ok(out)
}

/// Reads the header and returns the manifest and the offset of the payload.
pub fn parse_header(bytes: &[u8]) -> Result<(Manifest, usize), String> {
    if bytes.len() < VAULT_MAGIC.len() {
        return Err("the container is too short".to_string());
    }
    // The magic is checked BEFORE the length: a legacy container is short
    // and the owner has to know that it has to be **migrated**, not that it
    // is broken.
    if &bytes[0..5] == LEGACY_MAGIC {
        return Err("this is a legacy container (MDTK0): it has to be migrated".to_string());
    }
    if bytes.len() < HEADER_SIZE {
        return Err("the container is too short for a header".to_string());
    }
    if &bytes[0..5] != VAULT_MAGIC {
        return Err(format!(
            "invalid magic: {:?} (it was expected {:?})",
            String::from_utf8_lossy(&bytes[0..5]),
            String::from_utf8_lossy(VAULT_MAGIC)
        ));
    }
    let version = bytes[5];
    if version != VAULT_VERSION {
        return Err(format!("version of container not supported: {version}"));
    }
    let json_len = u16::from_le_bytes([bytes[10], bytes[11]]) as usize;
    let end = 12usize
        .checked_add(json_len)
        .ok_or_else(|| "the length of the header overflows".to_string())?;
    if end > HEADER_SIZE {
        return Err("the header declares more JSON than fits".to_string());
    }
    let manifest: Manifest = serde_json::from_slice(&bytes[12..end])
        .map_err(|e| format!("the header is not readable: {e}"))?;
    Ok((manifest, HEADER_SIZE))
}

/// The version of a container (`0` = legacy, `1` = current).
pub fn detect_version(bytes: &[u8]) -> Result<u8, String> {
    if bytes.len() < 6 {
        return Err("the container is too short".to_string());
    }
    if &bytes[0..5] == VAULT_MAGIC {
        return Ok(bytes[5]);
    }
    if &bytes[0..5] == LEGACY_MAGIC {
        return Ok(LEGACY_VERSION);
    }
    Err("it is not a token vault".to_string())
}

// ---------------------------------------------------------------------------
// Sealing (writing)
// ---------------------------------------------------------------------------

/// Seals the files of the vault into a container.
///
/// Returns the bytes of the container and its manifest.
pub fn seal(
    files: &[VaultFile],
    passphrase: &str,
    source: &str,
) -> Result<(Vec<u8>, Manifest), String> {
    let payload = pack_payload(files)?;
    let kdf = KdfParams::default();
    let key = derive_key(&kdf, passphrase)?;
    let nonce = random_bytes(NONCE_LEN);
    let mut entries = Vec::with_capacity(files.len());
    let mut total = 0u64;
    for f in files {
        entries.push(Entry {
            path: f.path.clone(),
            size: f.data.len() as u64,
            mode: f.mode,
            sha256: sha256_hex(&f.data),
        });
        total += f.data.len() as u64;
    }
    let manifest = Manifest {
        format: FORMAT_NAME.to_string(),
        version: VAULT_VERSION,
        created_at: now_epoch(),
        kdf: kdf.clone(),
        aead: "aegis-256".to_string(),
        key_check: key_check(&key),
        nonce: hex(&nonce),
        payload_len: payload.len() as u64,
        payload_sha256: sha256_hex(&payload),
        tag_len: TAG_LEN,
        entries,
        total_plain_bytes: total,
        source: source.to_string(),
    };
    let header = encode_header(&manifest)?;
    let (cipher, tag) = aegis::encrypt(&key, &nonce, &payload, &header, TAG_LEN)
        .map_err(|e| format!("the payload could not be sealed: {e}"))?;
    let mut out = Vec::with_capacity(HEADER_SIZE + cipher.len() + TAG_LEN + FOOTER_LEN);
    out.extend_from_slice(&header);
    out.extend_from_slice(&cipher);
    out.extend_from_slice(&tag);
    // The footer: the RAW sha256 of the ciphertext (32 B) + its length.
    out.extend_from_slice(&Sha256::digest(&cipher));
    out.extend_from_slice(&(cipher.len() as u32).to_le_bytes());
    Ok((out, manifest))
}

/// Seals the legacy (plain, v0) format.
///
/// It only exists to **migrate** a backup taken by an older build; nothing
/// writes it anymore.
pub fn seal_legacy_v0(files: &[VaultFile]) -> Vec<u8> {
    let payload = pack_payload(files).unwrap_or_default();
    let mut out = Vec::with_capacity(5 + 4 + payload.len());
    out.extend_from_slice(LEGACY_MAGIC);
    out.push(LEGACY_VERSION);
    out.push(0);
    out.push(0);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

/// Epoch now, in seconds.
pub fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Opening (reading) and verification
// ---------------------------------------------------------------------------

/// Opens a container: decrypts it and returns its files.
///
/// It verifies the key-check (⇒ a wrong passphrase is told apart from a
/// tampered file), the AEAD tag (⇒ tampering is detected) and the SHA-256 of
/// every file.
pub fn open(bytes: &[u8], passphrase: &str) -> Result<(Vec<VaultFile>, Manifest), String> {
    let (manifest, offset) = parse_header(bytes)?;
    // MEASURED (2026-12-12, the audit): the manifest is NOT authenticated at
    // this point, so a tampered payload_len near u64::MAX overflowed `need`
    // (wrapping in release), the guard passed and the slice panicked BEFORE the
    // AEAD check could say "wrong passphrase".  The arithmetic is checked.
    let payload_len = usize::try_from(manifest.payload_len)
        .map_err(|_| "the length of the payload does not fit in this platform".to_string())?;
    let need = HEADER_SIZE
        .checked_add(payload_len)
        .and_then(|n| n.checked_add(TAG_LEN))
        .and_then(|n| n.checked_add(FOOTER_LEN))
        .ok_or_else(|| "the length of the container overflows".to_string())?;
    if bytes.len() < need {
        return Err(format!(
            "the container is truncated ({} bytes, {} are needed)",
            bytes.len(),
            need
        ));
    }
    let fin_cifrado = offset
        .checked_add(payload_len)
        .ok_or_else(|| "the offset of the payload overflows".to_string())?;
    let fin_tag = fin_cifrado
        .checked_add(TAG_LEN)
        .ok_or_else(|| "the offset of the tag overflows".to_string())?;
    let cipher = &bytes[offset..fin_cifrado];
    let tag = &bytes[fin_cifrado..fin_tag];
    let footer = &bytes[fin_tag..need];
    // The footer (not authenticated) checks the ciphertext: it detects a
    // corrupted file without the passphrase.
    let footer_sha = hex(&footer[..32]);
    if footer_sha != sha256_hex(cipher) {
        return Err(
            "the ciphertext does not match the hash of the footer: the file is corrupted"
                .to_string(),
        );
    }
    let declared = u32::from_le_bytes(footer[32..36].try_into().unwrap()) as usize;
    if declared != payload_len {
        return Err("the footer and the header disagree about the length".to_string());
    }
    let key = derive_key(&manifest.kdf, passphrase)?;
    if !key_check_eq(&key_check(&key), &manifest.key_check) {
        return Err("the passphrase is wrong (the key-check does not match)".to_string());
    }
    let nonce = unhex(&manifest.nonce)?;
    let header = &bytes[..HEADER_SIZE];
    let payload = aegis::decrypt(&key, &nonce, cipher, header, tag)
        .map_err(|e| format!("the container could not be opened: {e}"))?;
    if sha256_hex(&payload) != manifest.payload_sha256 {
        return Err("the payload does not match the hash of the manifest".to_string());
    }
    let mut files = unpack_payload(&payload)?;
    // The hash of every file, one by one: a file that was damaged inside a
    // valid container is caught here.
    for (f, e) in files.iter_mut().zip(manifest.entries.iter()) {
        if f.path != e.path {
            return Err("the entries of the payload and the manifest do not match".to_string());
        }
        if sha256_hex(&f.data) != e.sha256 {
            return Err(format!("the file {} does not match its hash", f.path));
        }
        // The permissions travel in the manifest (they are part of the AAD).
        f.mode = e.mode;
    }
    Ok((files, manifest))
}

/// Verifies a container **without** the passphrase.
///
/// It detects a truncated file, a corrupted ciphertext and a broken header.
/// It cannot detect a deliberate tampering (that needs the tag), and it says
/// so in the report.
pub fn verify(bytes: &[u8]) -> VerifyReport {
    let mut report = VerifyReport {
        format: String::new(),
        version: 0,
        created_at: 0,
        entries: 0,
        total_plain_bytes: 0,
        payload_len: 0,
        file_len: bytes.len() as u64,
        payload_sha256_ok: false,
        tag_ok: None,
        key_check_ok: None,
        truncated: false,
        tampered: false,
        valid_container: false,
        message: String::new(),
    };
    let (manifest, offset) = match parse_header(bytes) {
        Ok(v) => v,
        Err(e) => {
            report.truncated = bytes.len() < HEADER_SIZE;
            // The magic is ours but the header does not parse: the file was
            // corrupted or it was tampered with (it is NOT "another format").
            if bytes.len() >= VAULT_MAGIC.len() && &bytes[0..5] == VAULT_MAGIC {
                report.tampered = true;
                report.message = format!("the header of the container is not readable: {e}");
            } else {
                report.message = e;
            }
            return report;
        }
    };
    report.format = manifest.format.clone();
    report.version = manifest.version;
    report.created_at = manifest.created_at;
    report.entries = manifest.entries.len();
    report.total_plain_bytes = manifest.total_plain_bytes;
    report.payload_len = manifest.payload_len;
    report.valid_container = true;
    // MEASURED (2026-12-12, the audit): same unchecked cast as in open(): a
    // tampered payload_len overflowed `need` and the slices panicked.
    let payload_len = match usize::try_from(manifest.payload_len) {
        Ok(n) => n,
        Err(_) => {
            report.tampered = true;
            report.message =
                "the length of the payload does not fit in this platform".to_string();
            return report;
        }
    };
    let need = match HEADER_SIZE
        .checked_add(payload_len)
        .and_then(|n| n.checked_add(TAG_LEN))
        .and_then(|n| n.checked_add(FOOTER_LEN))
    {
        Some(n) => n,
        None => {
            report.tampered = true;
            report.message = "the length of the container overflows".to_string();
            return report;
        }
    };
    if bytes.len() < need {
        report.truncated = true;
        report.message = format!(
            "the container is truncated: {} bytes, {} are needed",
            bytes.len(),
            need
        );
        return report;
    }
    if bytes.len() > need {
        report.message = format!(
            "the container has {} extra bytes at the end",
            bytes.len() - need
        );
        report.tampered = true;
        return report;
    }
    let fin_cifrado = match offset.checked_add(payload_len) {
        Some(n) => n,
        None => {
            report.tampered = true;
            report.message = "the offset of the payload overflows".to_string();
            return report;
        }
    };
    let fin_tag = match fin_cifrado.checked_add(TAG_LEN) {
        Some(n) => n,
        None => {
            report.tampered = true;
            report.message = "the offset of the tag overflows".to_string();
            return report;
        }
    };
    let cipher = &bytes[offset..fin_cifrado];
    let footer = &bytes[fin_tag..need];
    report.payload_sha256_ok = hex(&footer[..32]) == sha256_hex(cipher);
    if !report.payload_sha256_ok {
        report.tampered = true;
        report.message = "the ciphertext does not match the hash of the footer".to_string();
        return report;
    }
    report.message =
        "the container is complete; the AEAD tag was not checked (no passphrase)".to_string();
    report
}

/// Verifies a container **with** the passphrase.
///
/// It adds the two checks that need the key: the key-check (the passphrase)
/// and the AEAD tag (the tampering).
pub fn verify_with_passphrase(bytes: &[u8], passphrase: &str) -> VerifyReport {
    let mut report = verify(bytes);
    if !report.valid_container || report.truncated {
        return report;
    }
    let manifest = match parse_header(bytes) {
        Ok((m, _)) => m,
        Err(e) => {
            report.message = e;
            return report;
        }
    };
    let key = match derive_key(&manifest.kdf, passphrase) {
        Ok(k) => k,
        Err(e) => {
            report.message = e;
            return report;
        }
    };
    report.key_check_ok = Some(key_check_eq(&key_check(&key), &manifest.key_check));
    if report.key_check_ok != Some(true) {
        report.message = "the passphrase is wrong (the key-check does not match)".to_string();
        return report;
    }
    // MEASURED (2026-12-12, the audit): the length of the payload is not
    // authenticated yet, so the slices could panic on a tampered container.
    let payload_len = match usize::try_from(manifest.payload_len) {
        Ok(n) => n,
        Err(_) => {
            report.message =
                "the length of the payload does not fit in this platform".to_string();
            return report;
        }
    };
    let offset = HEADER_SIZE;
    let fin_cifrado = match offset.checked_add(payload_len) {
        Some(n) => n,
        None => {
            report.message = "the offset of the payload overflows".to_string();
            return report;
        }
    };
    let fin_tag = match fin_cifrado.checked_add(TAG_LEN) {
        Some(n) => n,
        None => {
            report.message = "the offset of the tag overflows".to_string();
            return report;
        }
    };
    if bytes.len() < fin_tag {
        report.truncated = true;
        report.message = format!(
            "the container is truncated: {} bytes, {} are needed",
            bytes.len(),
            fin_tag
        );
        return report;
    }
    let cipher = &bytes[offset..fin_cifrado];
    let tag = &bytes[fin_cifrado..fin_tag];
    let nonce = match unhex(&manifest.nonce) {
        Ok(n) => n,
        Err(e) => {
            report.message = e;
            return report;
        }
    };
    let header = &bytes[..HEADER_SIZE];
    match aegis::decrypt(&key, &nonce, cipher, header, tag) {
        Ok(payload) => {
            report.tag_ok = Some(sha256_hex(&payload) == manifest.payload_sha256);
            if report.tag_ok == Some(true) {
                report.message =
                    "the container is intact: the tag and the hashes check out".to_string();
            } else {
                report.tampered = true;
                report.message =
                    "the tag checks out but the payload does not match the manifest".to_string();
            }
        }
        Err(e) => {
            report.tag_ok = Some(false);
            report.tampered = true;
            report.message = format!("the AEAD tag does not check out: {e}");
        }
    }
    report
}

// ---------------------------------------------------------------------------
// The migration of a version
// ---------------------------------------------------------------------------

/// Migrates a container to the current version.
///
/// * a **v0** container (plain, without a manifest) is read and sealed again
///   as a **v1** container (encrypted, with a manifest);
/// * a **v1** container is returned untouched.
///
/// Returns the new container and its manifest.
pub fn migrate(bytes: &[u8], passphrase: &str) -> Result<(Vec<u8>, Manifest), String> {
    let version = detect_version(bytes)?;
    match version {
        VAULT_VERSION => {
            let (_, manifest) = open(bytes, passphrase)?;
            Ok((bytes.to_vec(), manifest))
        }
        LEGACY_VERSION => migrate_legacy_v0(bytes, passphrase),
        other => Err(format!("version of container not supported: {other}")),
    }
}

/// Reads a legacy (v0) container and seals it again as a v1 container.
fn migrate_legacy_v0(bytes: &[u8], passphrase: &str) -> Result<(Vec<u8>, Manifest), String> {
    // The layout of the legacy container:
    // [0..5] magic | [5] version | [6..8] reserved | [8..12] u32 length | payload
    if bytes.len() < 12 {
        return Err("the legacy container is too short".to_string());
    }
    if &bytes[0..5] != LEGACY_MAGIC {
        return Err("it is not a legacy container".to_string());
    }
    let payload_len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if bytes.len() < 12 + payload_len {
        return Err("the legacy container is truncated".to_string());
    }
    let payload = &bytes[12..12 + payload_len];
    let files = unpack_payload(payload)?;
    let (out, manifest) = seal(&files, passphrase, "migrated-v0")?;
    Ok((out, manifest))
}

// ---------------------------------------------------------------------------
// The inventory (the audit of the state directory)
// ---------------------------------------------------------------------------

/// Measures the secrets of a state directory.
///
/// It never returns a value: only the path, the size, the permissions and
/// the hashes.
pub fn inventory(state_dir: &Path) -> Vec<InventoryEntry> {
    let mut out = Vec::new();
    for rel in SECRET_FILES {
        let p = state_dir.join(rel);
        out.push(measure(&p, rel));
    }
    for dir in SECRET_DIRS {
        let root = state_dir.join(dir);
        if !root.is_dir() {
            out.push(InventoryEntry {
                path: dir.to_string(),
                size: 0,
                mode: 0,
                sha256: String::new(),
                sha16: String::new(),
                present: false,
            });
            continue;
        }
        let mut files = Vec::new();
        walk(&root, &mut files);
        files.sort();
        for f in files {
            let rel_path = f
                .strip_prefix(state_dir)
                .unwrap_or(&f)
                .to_string_lossy()
                .to_string();
            out.push(measure(&f, &rel_path));
        }
    }
    out
}

/// Measures one file.
fn measure(path: &Path, rel: &str) -> InventoryEntry {
    match fs::metadata(path) {
        Ok(meta) => {
            let data = fs::read(path).unwrap_or_default();
            let sha = sha256_hex(&data);
            InventoryEntry {
                path: rel.to_string(),
                size: meta.len(),
                mode: mode_of(&meta),
                sha16: sha[..16].to_string(),
                sha256: sha,
                present: true,
            }
        }
        Err(_) => InventoryEntry {
            path: rel.to_string(),
            size: 0,
            mode: 0,
            sha256: String::new(),
            sha16: String::new(),
            present: false,
        },
    }
}

/// The POSIX permissions of a file.
fn mode_of(meta: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o7777
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        0o600
    }
}

/// Walks a directory collecting the regular files (no symlinks).
fn walk(root: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(root) {
        Ok(e) => e,
        Err(_) => return,
    };
    for e in entries.flatten() {
        let p = e.path();
        let meta = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk(&p, out);
        } else if meta.is_file() {
            out.push(p);
        }
    }
}

/// Reads the files of the vault out of a state directory (the ones that
/// exist).
pub fn read_vault_files(state_dir: &Path) -> Vec<VaultFile> {
    let mut out = Vec::new();
    for e in inventory(state_dir) {
        if !e.present {
            continue;
        }
        let p = state_dir.join(&e.path);
        if let Ok(data) = fs::read(&p) {
            out.push(VaultFile {
                path: e.path.clone(),
                data,
                mode: e.mode,
            });
        }
    }
    out
}
