//! Path jail: no path that comes from an agent leaves the root it was given.
//!
//! The daemon lets a model write files and run commands. If the model asks for
//! "write in ../../etc/passwd" or "/etc/shadow", or pastes a symlink that points
//! outside the workspace, the daemon ends up writing where it must not. This
//! module is the gate: it resolves the path the agent asks for and checks it
//! against the authorized root BEFORE touching the disk.
//!
//! Three rules, in this order:
//!
//! 1. The input is normalized before looking at it: the "@" prefix (the
//!    "attach" convention) is removed, "~" is expanded, and a "file://" URL is
//!    accepted (decoding the percent escapes, which would otherwise be an
//!    escape route).
//! 2. The path is cleaned LEXICALLY ("." and ".." are resolved without touching
//!    the disk) and it is checked that it is still inside the root. A ".." that
//!    leaves the root is a rejection, not a trim.
//! 3. The path is canonicalized (which follows the symlinks) and checked again.
//!    So a symlink inside the root that points outside does not slip through,
//!    neither to read nor to write.
//!
//! It is pure file logic: it touches neither the network, nor the environment,
//! nor the time, and it only depends on the standard library. The module that
//! consumes it decides what to do with the verdict; "rust-core/src/tool_policy.rs"
//! is the natural place to hook it into the tool audit.
//!
//! Provenance of the idea: XRSec/Aura, file "src-tauri/src/security.rs"
//! (symbols "canonical_root", "ensure_inside", "resolve_existing_path",
//! "resolve_write_path"). That repository publishes NO license, so there is no
//! copyright grant: this is NOT a copy, it is a reimplementation of the idea
//! with another structure, another vocabulary and without external dependencies.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Why a path is rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathJailError {
    /// The authorized root does not exist.
    RootMissing,
    /// The authorized root is not an absolute path.
    RootNotAbsolute,
    /// The authorized root is not a directory.
    RootNotDirectory,
    /// The input path cannot be interpreted (invalid URL, root that escapes).
    InvalidInput,
    /// The path resolves outside the authorized root.
    OutsideRoot,
    /// The path exists but its real version (symlinks) leaves the root.
    SymlinkEscape,
    /// The path does not exist and it had to exist.
    NotFound,
    /// File system error.
    Io(io::ErrorKind),
}

impl std::fmt::Display for PathJailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RootMissing => write!(f, "the authorized root does not exist"),
            Self::RootNotAbsolute => write!(f, "the authorized root is not an absolute path"),
            Self::RootNotDirectory => write!(f, "the authorized root is not a directory"),
            Self::InvalidInput => write!(f, "the input path cannot be interpreted"),
            Self::OutsideRoot => write!(f, "the path is outside the authorized root"),
            Self::SymlinkEscape => write!(f, "the real path is outside the authorized root"),
            Self::NotFound => write!(f, "the path does not exist"),
            Self::Io(kind) => write!(f, "file system error: {kind:?}"),
        }
    }
}

impl std::error::Error for PathJailError {}

/// Turns a file system error into the verdict of the jail.
fn io_err(error: &io::Error) -> PathJailError {
    match error.kind() {
        io::ErrorKind::NotFound => PathJailError::NotFound,
        _ => PathJailError::Io(error.kind()),
    }
}

/// Returns the home directory of the user, if the system publishes it.
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}

/// Decodes the percent escapes of a "file://" URL.
///
/// Without this, "%2e%2e" would pass as a normal file name and the later
/// cleaning would not see the ".." it hides.
fn percent_decode(text: &str) -> Result<String, PathJailError> {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(PathJailError::InvalidInput);
            }
            let high = (bytes[index + 1] as char)
                .to_digit(16)
                .ok_or(PathJailError::InvalidInput)?;
            let low = (bytes[index + 2] as char)
                .to_digit(16)
                .ok_or(PathJailError::InvalidInput)?;
            out.push(((high << 4) | low) as u8);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| PathJailError::InvalidInput)
}

/// Turns a "file://" URL into a local path.
///
/// Only an empty host or "localhost" is accepted: a URL with a host is a remote
/// resource, not a local file, and it must not become a path.
fn file_url_to_path(text: &str) -> Result<PathBuf, PathJailError> {
    let rest = &text[7..];
    let (authority, path) = match rest.find('/') {
        Some(position) => (&rest[..position], &rest[position..]),
        None => (rest, ""),
    };
    if !authority.is_empty() && !authority.eq_ignore_ascii_case("localhost") {
        return Err(PathJailError::InvalidInput);
    }
    let decoded = percent_decode(path)?;
    if decoded.is_empty() {
        return Err(PathJailError::InvalidInput);
    }
    Ok(PathBuf::from(decoded))
}

/// Normalizes the path the agent asks for before checking it.
///
/// Removes the "@" prefix (attach), expands "~" against the home directory and
/// translates a "file://" URL into a local path. The rest is left as it was.
pub fn normalize_input(target: &Path) -> Result<PathBuf, PathJailError> {
    let raw = target.to_str().ok_or(PathJailError::InvalidInput)?;
    let stripped = raw.strip_prefix('@').unwrap_or(raw);

    if stripped == "~" {
        return home_dir().ok_or(PathJailError::InvalidInput);
    }
    if let Some(rest) = stripped.strip_prefix("~/") {
        let home = home_dir().ok_or(PathJailError::InvalidInput)?;
        return Ok(home.join(rest));
    }
    if stripped.len() >= 7 && stripped[..7].eq_ignore_ascii_case("file://") {
        return file_url_to_path(stripped);
    }
    Ok(PathBuf::from(stripped))
}

/// Cleans the path lexically: it resolves "." and ".." without touching the disk.
///
/// A ".." that goes past the root of the path is considered an escape and is
/// rejected instead of being trimmed: trimming it would let through paths that
/// do not belong to the root.
pub fn lexical_clean(path: &Path) -> Result<PathBuf, PathJailError> {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(Path::new("/")),
            Component::CurDir => {}
            Component::ParentDir => {
                let popped = out.pop();
                if !popped {
                    return Err(PathJailError::InvalidInput);
                }
                if out.as_os_str().is_empty() && !path.is_absolute() {
                    return Err(PathJailError::InvalidInput);
                }
            }
            Component::Normal(name) => out.push(name),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(PathJailError::InvalidInput);
    }
    Ok(out)
}

/// Checks that the canonical path of the authorized root exists and is a
/// directory.
pub fn canonical_root(root: &Path) -> Result<PathBuf, PathJailError> {
    if !root.is_absolute() {
        return Err(PathJailError::RootNotAbsolute);
    }
    let canonical = fs::canonicalize(root).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => PathJailError::RootMissing,
        _ => PathJailError::Io(error.kind()),
    })?;
    if !canonical.is_dir() {
        return Err(PathJailError::RootNotDirectory);
    }
    Ok(canonical)
}

/// Checks that the path is still inside the root.
///
/// The comparison is by components, not by text: "/root" cannot pass for
/// "/rootother".
pub fn ensure_inside(root: &Path, candidate: &Path) -> Result<(), PathJailError> {
    if candidate.starts_with(root) {
        Ok(())
    } else {
        Err(PathJailError::OutsideRoot)
    }
}

/// Prepares the candidate path: normalizes it, cleans it and checks that it
/// does not leave.
fn candidate_for(root: &Path, target: &Path) -> Result<PathBuf, PathJailError> {
    let normalized = normalize_input(target)?;
    let joined = if normalized.is_absolute() {
        normalized
    } else {
        root.join(normalized)
    };
    let cleaned = lexical_clean(&joined)?;
    ensure_inside(root, &cleaned)?;
    Ok(cleaned)
}

/// Resolves a path that must exist and returns its real path.
///
/// It returns the canonical path (with the symlinks resolved), not the literal
/// path the agent asked for, so that whoever uses it cannot skip the check
/// through an intermediate symlink.
pub fn resolve_existing_path(root: &Path, target: &Path) -> Result<PathBuf, PathJailError> {
    let canonical = canonical_root(root)?;
    let candidate = candidate_for(&canonical, target)?;
    let real = fs::canonicalize(&candidate).map_err(|error| io_err(&error))?;
    if !real.starts_with(&canonical) {
        return Err(PathJailError::SymlinkEscape);
    }
    Ok(real)
}

/// Resolves a path that can still be written (it may not exist).
///
/// If the path exists, its real version is checked. If it does not exist, it
/// climbs the directories up to the first one that exists, checks that one, and
/// returns the literal path: the file may appear in between, so the consumer
/// has to open it with the canonical path it is given, not with the one the
/// agent asked for.
pub fn resolve_write_path(root: &Path, target: &Path) -> Result<PathBuf, PathJailError> {
    let canonical = canonical_root(root)?;
    let candidate = candidate_for(&canonical, target)?;

    if fs::symlink_metadata(&candidate).is_ok() {
        let real = fs::canonicalize(&candidate).map_err(|error| io_err(&error))?;
        if !real.starts_with(&canonical) {
            return Err(PathJailError::SymlinkEscape);
        }
        return Ok(candidate);
    }

    let mut ancestor = candidate.parent().ok_or(PathJailError::InvalidInput)?;
    while fs::symlink_metadata(ancestor).is_err() {
        ancestor = ancestor.parent().ok_or(PathJailError::InvalidInput)?;
    }
    let real_ancestor = fs::canonicalize(ancestor).map_err(|error| io_err(&error))?;
    if !real_ancestor.starts_with(&canonical) {
        return Err(PathJailError::SymlinkEscape);
    }
    Ok(candidate)
}

/// Whether a concrete path falls inside the authorized root, without touching
/// the disk.
///
/// It is the cheap version: it only compares components. To decide whether the
/// path can be written, "resolve_write_path" has to be used.
pub fn is_inside(root: &Path, candidate: &Path) -> bool {
    candidate.starts_with(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    /// Creates a temporary tree with a root, a directory outside and a file
    /// inside.
    fn scenario() -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let base = std::env::temp_dir().join(format!(
            "md-path-jail-{}-{}-{}",
            std::process::id(),
            nanos,
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let root = base.join("root");
        let outside = base.join("outside");
        fs::create_dir_all(root.join("sub")).expect("root");
        fs::create_dir_all(&outside).expect("outside");
        fs::write(root.join("inside.txt"), "ok").expect("inside");
        fs::write(outside.join("secret.txt"), "secret").expect("secret");
        base
    }

    fn canon(path: &Path) -> PathBuf {
        fs::canonicalize(path).expect("canonical")
    }

    #[test]
    fn a_relative_path_inside_is_resolved() {
        let base = scenario();
        let root = base.join("root");
        let resolved = resolve_existing_path(&root, Path::new("inside.txt")).expect("resolves");
        assert_eq!(resolved, canon(&root.join("inside.txt")));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn parent_segments_that_leave_the_root_are_rejected() {
        let base = scenario();
        let root = base.join("root");
        assert_eq!(
            resolve_existing_path(&root, Path::new("../outside/secret.txt")),
            Err(PathJailError::OutsideRoot)
        );
        assert_eq!(
            resolve_existing_path(&root, Path::new("../../etc/passwd")),
            Err(PathJailError::OutsideRoot)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn parent_segments_that_stay_inside_are_resolved() {
        let base = scenario();
        let root = base.join("root");
        let resolved =
            resolve_existing_path(&root, Path::new("sub/../inside.txt")).expect("resolves");
        assert_eq!(resolved, canon(&root.join("inside.txt")));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn an_absolute_path_outside_is_rejected() {
        let base = scenario();
        let root = base.join("root");
        assert_eq!(
            resolve_existing_path(&root, Path::new("/etc/passwd")),
            Err(PathJailError::OutsideRoot)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_file_url_pointing_outside_is_rejected() {
        let base = scenario();
        let root = base.join("root");
        assert_eq!(
            resolve_existing_path(&root, Path::new("file:///etc/passwd")),
            Err(PathJailError::OutsideRoot)
        );
        assert_eq!(
            resolve_existing_path(&root, Path::new("@file:///etc/passwd")),
            Err(PathJailError::OutsideRoot)
        );
        assert_eq!(
            resolve_existing_path(&root, Path::new("file://evil.com/tmp/x")),
            Err(PathJailError::InvalidInput)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn percent_escapes_do_not_hide_an_escape() {
        let base = scenario();
        let root = base.join("root");
        let outside = canon(&base.join("outside/secret.txt"));
        let url = format!("file://{}", outside.to_string_lossy().replace("%2e", "%2e"));
        let escaped = url.replace("/outside/", "/%2e%2e/outside/");
        assert_eq!(
            resolve_existing_path(&root, Path::new(&escaped)),
            Err(PathJailError::OutsideRoot)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn the_at_sign_is_the_attach_prefix() {
        let base = scenario();
        let root = base.join("root");
        let resolved = resolve_existing_path(&root, Path::new("@inside.txt")).expect("resolves");
        assert_eq!(resolved, canon(&root.join("inside.txt")));
        let _ = fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_pointing_outside_is_rejected() {
        use std::os::unix::fs::symlink;

        let base = scenario();
        let root = base.join("root");
        symlink(base.join("outside/secret.txt"), root.join("link.txt")).expect("link");
        assert_eq!(
            resolve_existing_path(&root, Path::new("link.txt")),
            Err(PathJailError::SymlinkEscape)
        );
        assert_eq!(
            resolve_write_path(&root, Path::new("link.txt")),
            Err(PathJailError::SymlinkEscape)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn writing_inside_is_allowed_and_outside_is_not() {
        let base = scenario();
        let root = base.join("root");
        let new = resolve_write_path(&root, Path::new("new.txt")).expect("writes");
        assert!(new.starts_with(&canon(&root)));
        assert_eq!(
            resolve_write_path(&root, Path::new("../outside/new.txt")),
            Err(PathJailError::OutsideRoot)
        );
        assert_eq!(
            resolve_write_path(&root, Path::new("/tmp/anything.txt")),
            Err(PathJailError::OutsideRoot)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn writing_into_a_directory_that_does_not_exist_yet_is_allowed() {
        let base = scenario();
        let root = base.join("root");
        let new = resolve_write_path(&root, Path::new("not/yet/exists.txt")).expect("writes");
        assert!(new.starts_with(&canon(&root)));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_root_that_does_not_exist_or_is_not_a_directory_is_rejected() {
        let base = scenario();
        let root = base.join("root");
        assert_eq!(
            canonical_root(&base.join("does-not-exist")),
            Err(PathJailError::RootMissing)
        );
        assert_eq!(
            canonical_root(&root.join("inside.txt")),
            Err(PathJailError::RootNotDirectory)
        );
        assert_eq!(
            canonical_root(Path::new("relative")),
            Err(PathJailError::RootNotAbsolute)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_root_that_looks_alike_is_not_a_root() {
        let base = scenario();
        let root = canon(&base.join("root"));
        let lookalike = PathBuf::from(format!("{}-other", root.to_string_lossy()));
        assert!(!is_inside(&root, &lookalike));
        assert!(is_inside(&root, &root.join("sub")));
        let _ = fs::remove_dir_all(base);
    }
}
