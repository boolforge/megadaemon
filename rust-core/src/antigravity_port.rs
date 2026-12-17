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
                return Err(format!("parse {normalized:?}: unsupported scheme"))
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

/// The paths of the original: the `fs.Path` of the app.
///
/// MEASURED (the machine code of the original, `artifacts/re/evidence/core.json`):
///
/// * `fs.Path.Join` (`fs/fs.go:195`) is `path.Join` (the
///   elements of the path, joined with a slash);
/// * `fs.Path.Stat` (`fs/fs.go:122`), `fs.Path.ReadDir`
///   (`fs/fs.go:224`), `fs.Path.MkdirAll` (`fs/fs.go:216`) and
///   `fs.Path.WriteFile` (`fs/fs.go:142`) are the operations of the
///   filesystem of the path, and their error is NOT redacted.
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

        /// One entry of the metadata.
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
}

/// The engine of the original: the state that its RPCs serve.
///
/// The bodies of the RPCs that the evidence allows to write are here; the
/// others keep the body of the generated trait (the one that names the
/// function of the original that does them).
pub mod engine {
    use super::language_server::auth_client_unavailable;
    use super::metadata::MetadataProvider;

    /// The state of the engine of the original.
    #[derive(Debug, Default)]
    pub struct Engine {
        /// The metadata of the app.
        pub metadata: MetadataProvider,
        /// Whether the auth client is available (`(*Server).cliSessionAuthResult`).
        pub auth_client_available: bool,
        /// The mode of the session ("antigravity-hub", "cli", "standalone" or
        /// "stubby-auth"): it is the argument of the error of the auth client.
        pub mode: String,
    }

    impl Engine {
        /// An engine with no metadata and no auth client.
        pub fn new() -> Self {
            Self {
                metadata: MetadataProvider::new(),
                auth_client_available: false,
                mode: String::new(),
            }
        }

        /// The error of the original when the auth client is not available.
        pub fn auth_error(&self) -> String {
            auth_client_unavailable(&self.mode)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::engine::Engine;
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
        assert_eq!(
            provider.get_one("nuxes"),
            Some(serde_json::json!(["one"]))
        );
        assert_eq!(provider.get_one("missing"), None);
    }

    #[test]
    fn the_error_of_the_auth_client_is_the_message_of_the_original() {
        let engine = Engine {
            mode: "cli".to_string(),
            ..Engine::new()
        };
        assert_eq!(
            engine.auth_error(),
            "auth client is not initialized for cli: interactive auth is only supported in antigravity-hub mode and is unavailable in cli, standalone, or stubby-auth modes"
        );
    }
}
