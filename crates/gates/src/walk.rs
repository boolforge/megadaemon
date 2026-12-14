//! Unified git-tracked and ignore-aware repository file discovery.
//!
//! When scanning a git worktree, files are enumerated via `git ls-files -z` so
//! untracked local scratch files, build outputs (`target-test/`, `uploads/`,
//! `dist/`), and `.gitignore`d directories never leak into local gate runs and
//! results match clean CI checkouts.
//!
//! When `.git` is absent (tarball exports, synthetic `/tmp` test fixtures, or
//! freshly initialized repos without staged files), discovery falls back to a
//! bounded, symlink-safe filesystem walk that honors `.gitignore` directory
//! rules and caller exclusions.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// Standard build and third-party directories excluded by default in fallback
/// filesystem walks.
pub const DEFAULT_EXCLUDED_DIRS: &[&str] = &[
    ".git",
    "target",
    "target-test",
    "node_modules",
    "artifacts",
    "vendor",
    "uploads",
    "extracted",
    "dist",
];

/// Options controlling repository file discovery.
#[derive(Clone, Debug)]
pub struct WalkOptions<'a> {
    /// Allowed file extensions (without leading dot). Empty means all files.
    pub extensions: &'a [&'a str],
    /// Directory component names excluded at any depth.
    pub excluded_dirs: &'a [&'a str],
    /// Relative path prefixes (using `/` separators) excluded from results.
    pub excluded_prefixes: &'a [&'a str],
    /// Whether `.github/workflows` should be traversed even though `.github`
    /// starts with a dot.
    pub include_hidden_workflows: bool,
    /// Whether `.gitignore` itself should be included when matching config
    /// scans.
    pub include_gitignore_file: bool,
    /// Prefer `git ls-files -z` when inside a tracked git worktree.
    pub respect_git: bool,
}

impl Default for WalkOptions<'_> {
    fn default() -> Self {
        Self {
            extensions: &[],
            excluded_dirs: DEFAULT_EXCLUDED_DIRS,
            excluded_prefixes: &[],
            include_hidden_workflows: false,
            include_gitignore_file: false,
            respect_git: true,
        }
    }
}

/// Discovers files under `dir` according to `opts`, returning sorted full paths.
pub fn discover_files(dir: &Path, opts: &WalkOptions<'_>) -> Vec<PathBuf> {
    if !dir.exists() {
        return Vec::new();
    }
    if dir.is_file() {
        return if matches_file_filters(dir, Path::new(""), opts) {
            vec![dir.to_path_buf()]
        } else {
            Vec::new()
        };
    }

    if opts.respect_git {
        if let Some(tracked) = git_tracked_files(dir) {
            let mut out = Vec::new();
            for rel in tracked {
                let rel_path = Path::new(&rel);
                if is_excluded_rel(rel_path, &rel, opts) {
                    continue;
                }
                let full = dir.join(rel_path);
                if !full.is_file() {
                    continue;
                }
                if matches_file_filters(&full, rel_path, opts) {
                    out.push(full);
                }
            }
            out.sort();
            return out;
        }
    }

    filesystem_walk(dir, opts)
}

/// Returns git-tracked relative paths under `dir` when `dir` belongs to a git
/// worktree and actually has tracked files under it.
///
/// Returns `None` if `git` is unavailable, `dir` is outside any git worktree,
/// or `dir` has zero tracked files (e.g. a freshly `git init`ed temp fixture
/// or an untracked scratch directory), triggering the filesystem fallback.
pub fn git_tracked_files(dir: &Path) -> Option<Vec<String>> {
    let top = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    if !top.status.success() {
        return None;
    }
    let top_str = String::from_utf8_lossy(&top.stdout).trim().to_string();
    if top_str.is_empty() {
        return None;
    }
    let canon_top = fs::canonicalize(&top_str).ok()?;
    let canon_dir = fs::canonicalize(dir).ok()?;
    if !canon_dir.starts_with(&canon_top) {
        return None;
    }

    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["ls-files", "-z", "--", "."])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }

    let files: Vec<String> = out
        .stdout
        .split(|&b| b == 0)
        .filter(|slice| !slice.is_empty())
        .map(|slice| String::from_utf8_lossy(slice).replace('\\', "/"))
        .collect();

    if files.is_empty() {
        None
    } else {
        Some(files)
    }
}

/// Checks whether a relative path violates hidden-file, directory, or prefix
/// exclusions.
fn is_excluded_rel(rel_path: &Path, rel_slash: &str, opts: &WalkOptions<'_>) -> bool {
    for prefix in opts.excluded_prefixes {
        let norm = prefix.trim_start_matches('/');
        if rel_slash.starts_with(norm) {
            return true;
        }
    }

    let components: Vec<&str> = rel_path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect();

    if components.is_empty() {
        return true;
    }

    // Check every parent directory component.
    let dir_count = components.len().saturating_sub(1);
    for (idx, comp) in components[..dir_count].iter().enumerate() {
        if opts.excluded_dirs.contains(comp) {
            return true;
        }
        if comp.starts_with('.') {
            let allowed_workflows = opts.include_hidden_workflows
                && idx == 0
                && *comp == ".github"
                && components.get(1) == Some(&"workflows");
            if !allowed_workflows {
                return true;
            }
        }
    }

    // Check hidden file name at leaf.
    if let Some(leaf) = components.last() {
        if leaf.starts_with('.') {
            let allowed_gitignore = opts.include_gitignore_file && *leaf == ".gitignore";
            if !allowed_gitignore {
                return true;
            }
        }
    }

    false
}

/// Checks file extension filters.
fn matches_file_filters(full: &Path, rel: &Path, opts: &WalkOptions<'_>) -> bool {
    if opts.include_gitignore_file
        && full.file_name().and_then(|n| n.to_str()) == Some(".gitignore")
    {
        return true;
    }
    if opts.extensions.is_empty() {
        return true;
    }
    let ext = full
        .extension()
        .or_else(|| rel.extension())
        .and_then(|e| e.to_str())
        .unwrap_or("");
    opts.extensions.contains(&ext)
}

/// Parses simple directory ignore rules from `<root>/.gitignore` for fallback
/// walks when `.git` is unavailable.
fn load_gitignore_dirs(root: &Path) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut dir_names = BTreeSet::new();
    let mut rel_prefixes = BTreeSet::new();
    let Ok(text) = fs::read_to_string(root.join(".gitignore")) else {
        return (dir_names, rel_prefixes);
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        if line.contains('*') || line.contains('?') || line.contains('[') {
            continue;
        }
        let cleaned = line.trim_start_matches('/').trim_end_matches('/');
        if cleaned.is_empty() {
            continue;
        }
        if line.ends_with('/') {
            if cleaned.contains('/') {
                rel_prefixes.insert(format!("{cleaned}/"));
            } else {
                dir_names.insert(cleaned.to_string());
            }
        }
    }
    (dir_names, rel_prefixes)
}

/// Fallback filesystem walker when not inside a git worktree.
fn filesystem_walk(root: &Path, opts: &WalkOptions<'_>) -> Vec<PathBuf> {
    let (gi_dirs, gi_prefixes) = load_gitignore_dirs(root);
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    let mut visits = 0usize;

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visits += 1;
            if visits > 500_000 {
                out.sort();
                return out;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let rel_slash = rel.to_string_lossy().replace('\\', "/");

            if ft.is_dir() {
                if opts.excluded_dirs.contains(&name.as_str()) || gi_dirs.contains(&name) {
                    continue;
                }
                let dir_prefix = format!("{rel_slash}/");
                if opts
                    .excluded_prefixes
                    .iter()
                    .any(|p| dir_prefix.starts_with(p.trim_start_matches('/')))
                    || gi_prefixes.iter().any(|p| dir_prefix.starts_with(p))
                {
                    continue;
                }
                if name.starts_with('.') {
                    let allow_github = opts.include_hidden_workflows && rel_slash == ".github";
                    if !allow_github {
                        continue;
                    }
                }
                // Inside `.github`, only descend into `workflows`.
                if rel_slash.starts_with(".github/") && !rel_slash.starts_with(".github/workflows")
                {
                    continue;
                }
                stack.push(path);
                continue;
            }

            if !ft.is_file() {
                continue;
            }
            if is_excluded_rel(rel, &rel_slash, opts) {
                continue;
            }
            if matches_file_filters(&path, rel, opts) {
                out.push(path);
            }
        }
    }

    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "md-gates-walk-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn fallback_walk_skips_excluded_and_gitignored_dirs() {
        let root = temp_dir("fallback");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("uploads")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        fs::create_dir_all(root.join("scratch_ignored")).unwrap();
        fs::create_dir_all(root.join(".github/workflows")).unwrap();
        fs::create_dir_all(root.join(".agents/teamwork")).unwrap();

        fs::write(root.join(".gitignore"), "scratch_ignored/\n").unwrap();
        fs::write(root.join("src/lib.rs"), "pub fn ok() {}\n").unwrap();
        fs::write(root.join("uploads/leak.rs"), "// deberia ser ignorado\n").unwrap();
        fs::write(root.join("target/gen.rs"), "// generado\n").unwrap();
        fs::write(root.join("scratch_ignored/x.rs"), "// ignorado\n").unwrap();
        fs::write(root.join(".agents/teamwork/note.md"), "# hidden\n").unwrap();
        fs::write(root.join(".github/workflows/ci.yml"), "name: ci\n").unwrap();

        let opts = WalkOptions {
            extensions: &["rs", "md", "yml"],
            excluded_dirs: DEFAULT_EXCLUDED_DIRS,
            excluded_prefixes: &[],
            include_hidden_workflows: true,
            include_gitignore_file: false,
            respect_git: true,
        };
        let found: Vec<String> = discover_files(&root, &opts)
            .into_iter()
            .map(|p| p.strip_prefix(&root).unwrap().to_string_lossy().to_string())
            .collect();

        assert!(found.contains(&"src/lib.rs".to_string()), "{found:?}");
        assert!(
            found.contains(&".github/workflows/ci.yml".to_string()),
            "{found:?}"
        );
        assert!(!found.iter().any(|p| p.contains("uploads")), "{found:?}");
        assert!(!found.iter().any(|p| p.contains("target")), "{found:?}");
        assert!(
            !found.iter().any(|p| p.contains("scratch_ignored")),
            "{found:?}"
        );
        assert!(!found.iter().any(|p| p.contains(".agents")), "{found:?}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn git_tracked_walk_excludes_untracked_files() {
        let root = temp_dir("git");
        let init = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&root)
            .status();
        let Ok(st) = init else {
            let _ = fs::remove_dir_all(&root);
            return;
        };
        if !st.success() {
            let _ = fs::remove_dir_all(&root);
            return;
        }
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/tracked.rs"), "pub fn tracked() {}\n").unwrap();
        fs::write(root.join("PROJECT.md"), "# Untracked local file\n").unwrap();
        fs::write(root.join("src/untracked.rs"), "// untracked\n").unwrap();

        let add = Command::new("git")
            .args(["add", "src/tracked.rs"])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(add.success());

        let opts = WalkOptions {
            extensions: &["rs", "md"],
            excluded_dirs: DEFAULT_EXCLUDED_DIRS,
            excluded_prefixes: &[],
            include_hidden_workflows: false,
            include_gitignore_file: false,
            respect_git: true,
        };
        let found: Vec<String> = discover_files(&root, &opts)
            .into_iter()
            .map(|p| p.strip_prefix(&root).unwrap().to_string_lossy().to_string())
            .collect();

        assert_eq!(found, vec!["src/tracked.rs".to_string()]);
        let _ = fs::remove_dir_all(&root);
    }
}
