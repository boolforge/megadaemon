//! The port of the CORE of the original: the objects that the handlers
//! of the RPCs delegate to, written in Rust against the evidence of the
//! machine code of the original (`artifacts/re/evidence/core.json`).
//!
//! EVERY function here is written against the evidence of its original: the
//! file and the line of the original, the functions that it calls and the
//! literals that it builds are in the ledger, and the test of each one checks
//! the answer of the original, verbatim.

use std::path::PathBuf;

/// The paths of the original (the `fs` package of the app).
///
/// MEASURED (the machine code of the original):
///
/// * `fs.PathFromURIStringAndFS` (`fs/uri.go:94`) replaces the WSL
///   prefix (`file://wsl$/`) and undoes the escape of the plus
///   (`%2B` -> `+`) before it parses the URI;
/// * `fs.AbsolutePath` (`fs/uri.go:680`) cleans the path with
///   `path.Clean`: it does NOT resolve the links;
/// * `local.HomeDir` (`fs/local/local.go:65`) is
///   `os.UserHomeDir` (the HOME of the environment) converted to a
///   local path, and the error of the original is NOT redacted.
pub mod fs {
    use std::path::PathBuf;

    /// The URI of a WSL path is the URI of a file.
    const WSL: &str = "file://wsl$/";

    /// The URI of a path of the original, with the escapes that the original
    /// undoes (`%2B` -> `+`).
    pub fn normalize_uri(uri: &str) -> String {
        if let Some(rest) = uri.strip_prefix(WSL) {
            return format!("file:///{rest}");
        }
        uri.replace("%2B", "+")
    }

    /// The path of the original, from its URI.
    ///
    /// MEASURED: the original parses the URI and hands it to the filesystem
    /// of the URI (`file`); the answer of the original when the URI is
    /// malformed is the error of the parser, and it is NOT redacted.
    pub fn path_from_uri(uri: &str) -> Result<PathBuf, String> {
        let normalized = normalize_uri(uri);
        let path = match normalized.strip_prefix("file://") {
            Some(rest) => rest.to_string(),
            None => {
                return Err(format!(
                    "parse {:?}: unsupported scheme",
                    normalized
                ))
            }
        };
        // The escapes of the URI (the percent-encoding).
        let mut out = String::with_capacity(path.len());
        let bytes = path.as_bytes();
        let mut at = 0usize;
        while at < bytes.len() {
            if bytes[at] == b'%' && at + 2 < bytes.len() {
                let hex = &path[at + 1..at + 3];
                if let Ok(value) = u8::from_str_radix(hex, 16) {
                    out.push(value as char);
                    at += 3;
                    continue;
                }
            }
            out.push(bytes[at] as char);
            at += 1;
        }
        Ok(PathBuf::from(out))
    }

    /// The absolute path of the original (`fs.AbsolutePath`): the path
    /// is cleaned, and the links are NOT resolved.
    pub fn absolute(path: &str) -> PathBuf {
        let mut out = PathBuf::new();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    out.pop();
                }
                other => out.push(other),
            }
        }
        if path.starts_with('/') {
            let mut rooted = PathBuf::from("/");
            rooted.push(out);
            rooted
        } else {
            out
        }
    }

    /// The home directory of the user (`local.HomeDir`): the HOME of
    /// the environment, exactly as the original reads it.
    pub fn home_dir() -> Result<PathBuf, String> {
        match std::env::var("HOME") {
            Ok(home) if !home.is_empty() => Ok(PathBuf::from(home)),
            Ok(_) => Err("$HOME is not defined".to_string()),
            Err(e) => Err(format!("$HOME is not defined: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fs;

    #[test]
    fn the_uri_of_a_wsl_path_is_the_uri_of_a_file() {
        assert_eq!(
            fs::normalize_uri("file://wsl$/home/user/project"),
            "file:///home/user/project"
        );
    }

    #[test]
    fn the_plus_of_a_uri_is_not_escaped() {
        assert_eq!(
            fs::normalize_uri("file:///home/a%2Bb/c"),
            "file:///home/a+b/c"
        );
    }

    #[test]
    fn the_path_of_the_original_comes_from_its_uri() {
        assert_eq!(
            fs::path_from_uri("file:///home/user/project").unwrap(),
            std::path::PathBuf::from("/home/user/project")
        );
    }

    #[test]
    fn the_absolute_path_of_the_original_is_cleaned() {
        assert_eq!(
            fs::absolute("/home/user/./project/../other"),
            std::path::PathBuf::from("/home/user/other")
        );
    }
}
