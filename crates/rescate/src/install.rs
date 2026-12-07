// ! The installation of the new binary and the rollback.
//!
// ! THE ORDER (it is the whole safety of the rescue)
//! ------------------------------------------------
// !   1. The SHA-256 of the file that is going to be installed is checked
// !      against the published one.  If it does not match, NOTHING happens.
//!   2. The binary that is in service is copied to `megadaemon-core.prev`
// !      (it is NEVER deleted: it is the way back).
//!   3. The new binary is written to `megadaemon-core.new`, it gets the
//!      permissions 755 and it is renamed over `megadaemon-core`.  The
// !      rename is atomic: the file in service is either the old one or the
// !      new one, never a half written one.
// !   4. The SHA-256 of the installed file is checked again.

use std::path::Path;

use crate::checksum;

// / The result of an installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    // /Whether the binary was installed.
    pub installed: bool,
    // / The SHA-256 of the file that is in service now.
    pub sha256: String,
    /// The SHA-256 that was preserved in the `.prev`.
    pub previous_sha256: Option<String>,
    // / The detail, for the human.
    pub detail: String,
}

// / The SHA-256 of the binary in service (None when it does not exist).
pub fn binary_sha256(install_dir: &Path) -> Option<String> {
    let path = install_dir.join(crate::config::BINARY_NAME);
    checksum::sha256_file(&path).ok()
}

/// Whether a path exists.
fn exists(path: &Path) -> bool {
    path.exists()
}

/// Installs the new binary, keeping the old one in the `.prev`.
pub fn install_atomically(
    install_dir: &Path,
    source: &Path,
    expected_sha256: &str,
) -> Result<InstallReport, String> {
    let binary = install_dir.join(crate::config::BINARY_NAME);
    let prev = install_dir.join(format!(
        "{}{}",
        crate::config::BINARY_NAME,
        crate::config::PREV_SUFFIX
    ));
    let new = install_dir.join(format!(
        "{}{}",
        crate::config::BINARY_NAME,
        crate::config::NEW_SUFFIX
    ));

    // 1. The file that is going to be installed is verified BEFORE any write.
    let source_sha = checksum::sha256_file(source)?;
    if !source_sha.eq_ignore_ascii_case(expected_sha256.trim()) {
        return Err(format!(
            "the file to install has the sha256 {source_sha} and not the expected one: nothing was written"
        ));
    }

    std::fs::create_dir_all(install_dir)
        .map_err(|e| format!("could not create {}: {e}", install_dir.display()))?;

    // 2. The binary in service is preserved (never deleted).
    let previous_sha = if exists(&binary) {
        let sha = checksum::sha256_file(&binary)?;
        let prev_new = prev.with_extension("prev.new");
        std::fs::copy(&binary, &prev_new).map_err(|e| {
            format!(
                "could not copy {} to {}: {e}",
                binary.display(),
                prev_new.display()
            )
        })?;
        std::fs::rename(&prev_new, &prev).map_err(|e| {
            format!(
                "could not rename {} to {}: {e}",
                prev_new.display(),
                prev.display()
            )
        })?;
        make_executable(&prev)?;
        Some(sha)
    } else {
        None
    };

    // 3. The new binary is written and renamed over the one in service.
    std::fs::copy(source, &new).map_err(|e| {
        format!(
            "could not copy {} to {}: {e}",
            source.display(),
            new.display()
        )
    })?;
    make_executable(&new)?;
    std::fs::rename(&new, &binary).map_err(|e| {
        format!(
            "could not rename {} to {}: {e}",
            new.display(),
            binary.display()
        )
    })?;

    // 4. The file that is in service is verified again.
    let installed_sha = checksum::sha256_file(&binary)?;
    if !installed_sha.eq_ignore_ascii_case(expected_sha256.trim()) {
        return Err(format!(
            "the installed file has the sha256 {installed_sha} and not the expected one"
        ));
    }

    let detail = match &previous_sha {
        Some(sha) => format!(
            "installed (sha256 {}); the previous binary is in {} (sha256 {})",
            installed_sha.chars().take(16).collect::<String>(),
            prev.display(),
            sha.chars().take(16).collect::<String>()
        ),
        None => format!(
            "installed (sha256 {}); there was no binary in service",
            installed_sha.chars().take(16).collect::<String>()
        ),
    };
    Ok(InstallReport {
        installed: true,
        sha256: installed_sha,
        previous_sha256: previous_sha,
        detail,
    })
}

/// Goes back to the binary that was in service (the `.prev`).
///
/// The `.prev` is NOT deleted: it is the way back and it is kept.
pub fn rollback_to_prev(install_dir: &Path) -> Result<InstallReport, String> {
    let binary = install_dir.join(crate::config::BINARY_NAME);
    let prev = install_dir.join(format!(
        "{}{}",
        crate::config::BINARY_NAME,
        crate::config::PREV_SUFFIX
    ));
    let new = install_dir.join(format!(
        "{}{}",
        crate::config::BINARY_NAME,
        crate::config::NEW_SUFFIX
    ));
    if !exists(&prev) {
        return Err(format!(
            "there is no {} to go back to: nothing was touched",
            prev.display()
        ));
    }
    let prev_sha = checksum::sha256_file(&prev)?;
    std::fs::copy(&prev, &new).map_err(|e| {
        format!(
            "could not copy {} to {}: {e}",
            prev.display(),
            new.display()
        )
    })?;
    make_executable(&new)?;
    std::fs::rename(&new, &binary).map_err(|e| {
        format!(
            "could not rename {} to {}: {e}",
            new.display(),
            binary.display()
        )
    })?;
    let installed_sha = checksum::sha256_file(&binary)?;
    if installed_sha != prev_sha {
        return Err(format!(
            "the restored file has the sha256 {installed_sha} and not the one of the .prev ({prev_sha})"
        ));
    }
    let detail = format!(
        "the previous binary is in service again (sha256 {})",
        installed_sha.chars().take(16).collect::<String>()
    );
    Ok(InstallReport {
        installed: true,
        sha256: installed_sha,
        previous_sha256: None,
        detail,
    })
}

// / Gives the permissions 755 to a file.
///
// / The file that comes from the network has NO permissions: without this it
// / cannot even be started (and the test of the downloaded binary would fail
// / with a "Permission denied" that has nothing to do with the build).
pub fn make_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(path)
            .map_err(|e| format!("could not read the permissions of {}: {e}", path.display()))?
            .permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(path, permissions)
            .map_err(|e| format!("could not set the permissions of {}: {e}", path.display()))?;
    }
    # [cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}
