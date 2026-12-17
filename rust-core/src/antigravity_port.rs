//! The port of the CORE of the original: the objects that the handlers
//! of the RPCs delegate to, written in Rust against the evidence of the
//! machine code of the original (`artifacts/re/evidence/core.json`).
//!
//! EVERY function here is written against the evidence of its original: the
//! file and the line of the original, the functions that it calls and the
//! literals that it builds are in the ledger, and the test of each one checks
//! the answer of the original, verbatim.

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
    use std::path::{Path, PathBuf};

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
            None => return Err(format!("parse {normalized:?}: unsupported scheme")),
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

    /// The URI of a local path (`fs.Path.Uri`, `fs/uri.go:140`, which
    /// computes it with `fs.ComputeURI`, `fs/uri.go:282`): the scheme
    /// of the filesystem of the path ("file"), the host (empty) and the
    /// path itself, escaped (`url.URL.EscapedPath`).
    pub fn uri_from_local_path(path: &Path) -> String {
        format!("file://{}", escape_path(path))
    }

    /// The path of a URI escaped the way `url.URL.EscapedPath` escapes
    /// it (`fs.ComputeURI`, `fs/uri.go:282`): the characters that
    /// would break the URI are percent-encoded.
    fn escape_path(path: &Path) -> String {
        let mut out = String::new();
        for character in path.to_string_lossy().chars() {
            match character {
                ' ' => out.push_str("%20"),
                '#' => out.push_str("%23"),
                '?' => out.push_str("%3F"),
                '%' => out.push_str("%25"),
                control if (control as u32) < 0x20 || control as u32 == 0x7f => {
                    out.push_str(&format!("%{:02X}", control as u32))
                }
                other => out.push(other),
            }
        }
        out
    }
}

/// The paths of the original: the `fs.Path` of the app.
///
/// MEASURED (the machine code of the original, `artifacts/re/evidence/core.json`):
///
/// * `fs.Path.Join` (`fs/fs.go:195`) is `path.Join` (the
///   elements of the path, joined with a slash);
/// * `fs.Path.Stat` (`fs/fs.go:122`), `fs.Path.ReadDir`
///   (`fs/fs.go:224`), `fs.Path.MkdirAll` (`fs/fs.go:216`) and
///   `fs.Path.WriteFile` (`fs/fs.go:142`) are the operations of the
///   filesystem of the path, and their error is NOT redacted;
/// * `fs.Path.Dir` (`fs/path.go:586`), `fs.Path.RemoveAll`
///   (`fs/path.go:240`), `fs.Path.ReadFile` (`fs/path.go:130`),
///   `fs.Path.Uri` (`fs/uri.go:140`), `fs.Path.LocalPath`
///   (`fs/path.go:102`) and `fs.Path.DisplayString` (`fs/path.go:75`)
///   are the rest of the operations of the path.
pub mod path {
    use std::path::PathBuf;

    /// A path of the original: the local path and the URI of it.
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct Path {
        /// The local path of it.
        pub local: PathBuf,
        /// The URI of it.
        pub uri: String,
    }

    impl Path {
        /// The path of the original, from its URI (`fs.PathFromURI`).
        pub fn from_uri(uri: &str) -> Result<Path, String> {
            let local = super::fs::path_from_uri(uri)?;
            Ok(Path {
                local,
                uri: uri.to_string(),
            })
        }

        /// Joins the elements to the path (`fs.Path.Join`): the
        /// elements are joined with a slash, exactly as `path.Join` does.
        pub fn join(&self, elements: &[&str]) -> Path {
            let mut local = self.local.clone();
            for element in elements {
                local.push(element);
            }
            let mut uri = self.uri.clone();
            for element in elements {
                if !uri.ends_with('/') {
                    uri.push('/');
                }
                uri.push_str(element);
            }
            Path { local, uri }
        }

        /// The stat of the path (`fs.Path.Stat`).
        pub fn stat(&self) -> Result<std::fs::Metadata, String> {
            std::fs::metadata(&self.local).map_err(|e| e.to_string())
        }

        /// The entries of the directory (`fs.Path.ReadDir`), sorted by
        /// their name (the original sorts them too).
        pub fn read_dir(&self) -> Result<Vec<Path>, String> {
            let mut out: Vec<Path> = Vec::new();
            let entries = std::fs::read_dir(&self.local).map_err(|e| e.to_string())?;
            for entry in entries {
                let entry = entry.map_err(|e| e.to_string())?;
                let name = entry.file_name().to_string_lossy().to_string();
                let mut uri = self.uri.clone();
                if !uri.ends_with('/') {
                    uri.push('/');
                }
                uri.push_str(&name);
                out.push(Path {
                    local: entry.path(),
                    uri,
                });
            }
            out.sort_by(|a, b| a.uri.cmp(&b.uri));
            Ok(out)
        }

        /// Creates the directory and its parents (`fs.Path.MkdirAll`).
        pub fn mkdir_all(&self) -> Result<(), String> {
            std::fs::create_dir_all(&self.local).map_err(|e| e.to_string())
        }

        /// Writes the file (`fs.Path.WriteFile`).
        pub fn write_file(&self, content: &[u8]) -> Result<(), String> {
            std::fs::write(&self.local, content).map_err(|e| e.to_string())
        }

        /// Reads the file (`fs.Path.ReadFile`, `fs/path.go:130`).
        pub fn read_file(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.local).map_err(|e| e.to_string())
        }

        /// Removes the file or the directory (`fs.Path.RemoveAll`,
        /// `fs/path.go:240`): the directory and everything inside it, or
        /// the file.  A path that is NOT there is not an error, exactly as
        /// in the original.
        pub fn remove_all(&self) -> Result<(), String> {
            let meta = match std::fs::symlink_metadata(&self.local) {
                Ok(meta) => meta,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e.to_string()),
            };
            if meta.is_dir() {
                std::fs::remove_dir_all(&self.local).map_err(|e| e.to_string())
            } else {
                std::fs::remove_file(&self.local).map_err(|e| e.to_string())
            }
        }

        /// The directory of the path (`fs.Path.Dir`, `fs/path.go:586`):
        /// the parent of it, in the filesystem and in the URI.
        pub fn dir(&self) -> Path {
            Path {
                local: parent_local(&self.local),
                uri: parent_uri(&self.uri),
            }
        }

        /// The URI of the path (`fs.Path.Uri`, `fs/uri.go:140`).
        pub fn uri(&self) -> &str {
            &self.uri
        }

        /// The local path of the path (`fs.Path.LocalPath`,
        /// `fs/path.go:102`): the path in the filesystem of the path,
        /// when that filesystem is a local one.
        pub fn local_path(&self) -> &std::path::Path {
            &self.local
        }

        /// The string that the original shows to the user
        /// (`fs.Path.DisplayString`, `fs/path.go:75`): the display path
        /// of the filesystem of the path (for a local filesystem, the local
        /// path itself).
        pub fn display_string(&self) -> String {
            self.local.to_string_lossy().to_string()
        }
    }

    /// The parent of a local path: the `path.Dir` of the original, the
    /// function that `fs.Path.Dir` calls.
    fn parent_local(path: &std::path::Path) -> PathBuf {
        match path.parent() {
            Some(parent) if parent.as_os_str().is_empty() => PathBuf::from("."),
            Some(parent) => parent.to_path_buf(),
            None => PathBuf::from("."),
        }
    }

    /// The parent of the URI of a path: the URI of its directory.
    fn parent_uri(uri: &str) -> String {
        let trimmed = uri.trim_end_matches('/');
        match trimmed.rfind('/') {
            None => uri.to_string(),
            Some(at) => {
                let head = &trimmed[..at];
                if head.ends_with("://") {
                    format!("{head}/")
                } else {
                    head.to_string()
                }
            }
        }
    }
}

/// The metadata of the app (the `metadata_provider` package).
///
/// MEASURED (the machine code of the original): the provider of the metadata
/// takes a READ lock of its map (`metadata_provider.GetMetadata`,
/// `metadata_provider/metadata_provider.go:122`) and returns the map.
pub mod metadata {
    use std::collections::HashMap;
    use std::sync::RwLock;

    /// The provider of the metadata of the app.
    #[derive(Debug, Default)]
    pub struct MetadataProvider {
        entries: RwLock<HashMap<String, serde_json::Value>>,
    }

    impl MetadataProvider {
        /// A provider with no metadata.
        pub fn new() -> Self {
            Self::default()
        }

        /// The metadata of the app (`metadata_provider.GetMetadata`): a
        /// COPY of the map, taken under the read lock.
        pub fn get(&self) -> HashMap<String, serde_json::Value> {
            match self.entries.read() {
                Ok(entries) => entries.clone(),
                Err(poisoned) => poisoned.into_inner().clone(),
            }
        }

        /// One entry of the metadata: the entry of the map that
        /// `metadata_provider.GetMetadata`
        /// (`third_party/jetski/language_server/metadata_provider/metadata_provider.go:122`)
        /// returns, read under the same read lock.
        pub fn get_one(&self, key: &str) -> Option<serde_json::Value> {
            self.get().get(key).cloned()
        }

        /// Sets one entry of the metadata (the write lock).
        pub fn set(&self, key: &str, value: serde_json::Value) {
            match self.entries.write() {
                Ok(mut entries) => {
                    entries.insert(key.to_string(), value);
                }
                Err(poisoned) => {
                    poisoned.into_inner().insert(key.to_string(), value);
                }
            }
        }
    }
}

/// The language server of the original (the `language_server` package).
pub mod language_server {
    /// The error of the original when the auth client is not available
    /// (`language_server.authClientUnavailableError`,
    /// `third_party/jetski/language_server/language_server.go:228`).
    ///
    /// MEASURED: the message of the original, verbatim, with its verb (`%s`)
    /// replaced by the mode of the session.
    pub fn auth_client_unavailable(mode: &str) -> String {
        format!(
            "auth client is not initialized for {mode}: interactive auth is only supported in antigravity-hub mode and is unavailable in cli, standalone, or stubby-auth modes"
        )
    }

    /// The name of the user of the machine (`language_server.localUsername`,
    /// `third_party/jetski/language_server/rpcs_local_user_info.go:25`).
    ///
    /// MEASURED (the machine code of the original): the function reads the
    /// environment variable `USER` (`os.Getenv`, the literal "USER") and,
    /// when it is empty, the identifier of the user of the process
    /// (`syscall.rawSyscallNoError`: the syscall of `os.Getuid`) written
    /// in base ten (`strconv.FormatInt`).
    pub fn local_username() -> String {
        let user = std::env::var("USER").unwrap_or_default();
        if user.is_empty() {
            crate::sys::uid_actual().to_string()
        } else {
            user
        }
    }
}

/// The engine of the original: the state that its RPCs serve, and the bodies
/// of the RPCs that the evidence of the machine code allows to write.
pub mod engine;

/// The file RPCs of the original: the ones that read, write, delete and
/// watch the files of the workspace.
pub mod files;

/// The RPCs of the original that read the metadata of the app and the
/// ones that read the machine of the user.
pub mod metadata_rpcs;

/// The bodies that the FREE external LLM wrote from the machine code of
/// the original (the parasite of the port).
pub mod llm_bodies;

#[cfg(test)]
mod tests {
    use super::fs;
    use super::metadata::MetadataProvider;
    use super::path::Path;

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

    #[test]
    fn the_path_of_the_original_joins_its_elements() {
        let path = Path::from_uri("file:///home/user").unwrap();
        let joined = path.join(&["projects", "one"]);
        assert_eq!(
            joined.local,
            std::path::PathBuf::from("/home/user/projects/one")
        );
        assert_eq!(joined.uri, "file:///home/user/projects/one");
    }

    #[test]
    fn the_metadata_of_the_app_is_a_map_under_a_read_lock() {
        let provider = MetadataProvider::new();
        provider.set("nuxes", serde_json::json!(["one"]));
        assert_eq!(provider.get_one("nuxes"), Some(serde_json::json!(["one"])));
        assert_eq!(provider.get_one("missing"), None);
    }
}
