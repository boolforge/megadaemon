//! The SHA-256 of the download and the format of the `.sha256` file.
//!
//! The published file has the format of `sha256sum`: `<sha>  <file>` (TWO
// ! spaces, and the name of the file may be a path).  The parser is tolerant
//! on purpose (one space, the `*` marker of the binary mode, CRLF and a file
// ! without a name are all accepted) but it NEVER accepts a checksum that is
// ! not 64 hexadecimal characters: a checksum that cannot be understood is a
// ! checksum that cannot be verified.

use sha2::{Digest, Sha256};
use std::path::Path;

// / The SHA-256 of a chunk of bytes, in lowercase hexadecimal.
pub fn sha256_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex(&hasher.finalize())
}

// / The SHA-256 of a file, in lowercase hexadecimal.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file =
        std::fs::File::open(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 128 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| format!("could not read {}: {e}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

// / The hexadecimal form of a digest.
fn hex(digest: &[u8]) -> String {
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push(char::from_digit((byte >> 4) as u32, 16).unwrap_or('0'));
        out.push(char::from_digit((byte & 0x0f) as u32, 16).unwrap_or('0'));
    }
    out
}

// / Whether a string is a SHA-256 (64 hexadecimal characters).
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit())
}

// / A published checksum: the hash and the name of the file it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checksum {
    // / The expected SHA-256, in lowercase hexadecimal.
    pub sha256: String,
    // / The name of the file (when the published line carries one).
    pub file_name: Option<String>,
}

/// Reads a `.sha256` file (the format of `sha256sum`).
///
// / The first line with content wins: a release may append a comment.  TO
// / line with only a hash is accepted (the name is then unknown).
pub fn parse_checksum(text: &str) -> Result<Checksum, String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let hash = parts.next().unwrap_or_default().to_lowercase();
        if !is_sha256(&hash) {
            return Err(format!(
                "'{hash}' is not a SHA-256 (64 hexadecimal characters)"
            ));
        }
        let file_name = parts.next().map(|name| {
            let name = name.strip_prefix('*').unwrap_or(name);
            name.rsplit('/').next().unwrap_or(name).to_string()
        });
        return Ok(Checksum {
            sha256: hash,
            file_name,
        });
    }
    Err("the checksum file is empty".to_string())
}

// / The result of comparing a file with the expected checksum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verification {
    // /The expected SHA-256.
    pub expected: String,
    // / The SHA-256 that was computed.
    pub actual: String,
    // / Whether both are the same.
    pub ok: bool,
}

impl Verification {
    // / A short description for the journal and for the terminal.
    pub fn summary(&self) -> String {
        let short = |s: &str| s.chars().take(16).collect::<String>();
        if self.ok {
            format!("sha256 {} (ok)", short(&self.actual))
        } else {
            format!(
                "sha256 mismatch: expected {} but got {}",
                short(&self.expected),
                short(&self.actual)
            )
        }
    }
}

// / Compares a chunk of bytes with the expected checksum.
pub fn verify_bytes(data: &[u8], expected: &str) -> Verification {
    let actual = sha256_bytes(data);
    let expected = expected.trim().to_lowercase();
    Verification {
        ok: expected == actual,
        expected,
        actual,
    }
}

// / Compares a file with the expected checksum.
pub fn verify_file(path: &Path, expected: &str) -> Result<Verification, String> {
    let actual = sha256_file(path)?;
    Ok(Verification {
        expected: expected.trim().to_lowercase(),
        ok: expected.trim().to_lowercase() == actual,
        actual,
    })
}
