//! **The operations of the token vault**: where the backups live, how they are
//! verified and how they are restored.
//!
//! This is the layer that touches the device (it writes files and it talks to
//! Drive). The format and the crypto live in [`crate::tokens_vault`].
//!
//! THE RULES
//! ---------
//! * **A backup never overwrites the only good copy**: every backup is
//!   written with a timestamped name, published atomically (tmp + rename) and
//!   the old ones are rotated (the last `tokens.copias` are kept).
//! * **A backup is redundant**: it is written to the local directory *and* to
//!   a second local directory (a sibling of the state directory, so losing
//!   the state directory does not lose the backup) *and* to Drive (if the
//!   owner asks for it and the Drive credential is there).
//! * **The passphrase only lives in the owner's head**: it is never stored,
//!   never logged and never echoed by a report. It is read from a file
//!   (`passphrase_file`), from an environment variable (`passphrase_env`) or
//!   given inline (`passphrase`, the least recommended way).
//! * **A recovery needs a confirmation**: without `confirm: true` the tool
//!   returns the **plan** (what would be written, where, and what would be
//!   overwritten) and it touches nothing.
//! * **A recovery writes into a directory, not into the live state** unless
//!   `sobrescribir: true` is given *and* the destination is the state
//!   directory itself.

use crate::tokens_vault as tv;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The directory (inside the state directory) that holds the local copies.
pub const BACKUP_DIR: &str = "tokens_backup";
/// The prefix of the name of a backup.
pub const BACKUP_PREFIX: &str = "tokens-";
/// The suffix of the name of a backup.
pub const BACKUP_SUFFIX: &str = ".mdtk";
/// The name of the copy that points at the newest backup.
pub const LATEST_NAME: &str = "latest.mdtk";
/// The knob that says how many local copies are kept (`tokens.copias`).
pub const KNOB_COPIAS: &str = "tokens.copias";
/// The knob that says where the redundant copy goes (`tokens.carpeta_redundante`,
/// empty = a sibling of the state directory).
pub const KNOB_REDUNDANTE: &str = "tokens.carpeta_redundante";
/// The knob that says the folder of Drive where the backups are published
/// (`tokens.drive_folder_id`).
pub const KNOB_DRIVE_FOLDER: &str = "tokens.drive_folder_id";

/// The local directory that holds the copies.
pub fn backup_dir(state_dir: &Path) -> PathBuf {
    state_dir.join(BACKUP_DIR)
}

/// The directory that holds the **redundant** copy.
///
/// By default it is a **sibling** of the state directory: a wiped state
/// directory does not take the backup with it.
pub fn redundant_dir(state_dir: &Path) -> PathBuf {
    let cfg = crate::effective_config::tokens::carpeta_redundante();
    if !cfg.trim().is_empty() {
        return PathBuf::from(cfg);
    }
    let parent = state_dir
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| state_dir.to_path_buf());
    parent.join("tokens_respaldo")
}

/// The name of a backup (it carries the epoch, so it never overwrites one).
pub fn backup_name(created_at: u64) -> String {
    format!("{BACKUP_PREFIX}{created_at}{BACKUP_SUFFIX}")
}

/// The knob of the number of copies that are kept (at least 2).
fn copias_a_conservar() -> usize {
    let n = crate::effective_config::tokens::copias() as usize;
    n.max(2)
}

/// Writes a file atomically with the given permissions.
fn write_atomic(path: &Path, data: &[u8], mode: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "the directory {} could not be created: {e}",
                    parent.display()
                )
            })?;
        }
    }
    let tmp = path.with_extension("tmp-nuevo");
    fs::write(&tmp, data)
        .map_err(|e| format!("the file {} could not be written: {e}", tmp.display()))?;
    set_mode(&tmp, mode);
    fs::rename(&tmp, path)
        .map_err(|e| format!("the file {} could not be published: {e}", path.display()))?;
    Ok(())
}

/// Sets the POSIX permissions of a file.
fn set_mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
}

/// Writes the container to every local destination.
///
/// Returns the paths that were written. The redundant copy is a **best
/// effort**: if its directory cannot be created the backup is still good,
/// and the report says so.
pub fn write_local_copies(
    state_dir: &Path,
    name: &str,
    bytes: &[u8],
) -> (Vec<PathBuf>, Option<String>) {
    let mut written = Vec::new();
    let mut error = None;
    let primary = backup_dir(state_dir);
    // Two backups in the same second must not overwrite each other.
    let name = unique_name(&primary, name);
    let targets = [primary, redundant_dir(state_dir)];
    for (i, dir) in targets.iter().enumerate() {
        let p = dir.join(&name);
        match write_atomic(&p, bytes, 0o600) {
            Ok(()) => written.push(p),
            Err(e) => {
                if i == 0 {
                    return (Vec::new(), Some(e));
                }
                error = Some(e);
            }
        }
    }
    // The pointer to the newest copy (in the primary directory).
    if !written.is_empty() {
        let latest = backup_dir(state_dir).join(LATEST_NAME);
        let _ = write_atomic(&latest, bytes, 0o600);
    }
    (written, error)
}

/// A name that does not exist yet in a directory.
///
/// Two backups in the same second would have the same name (the epoch is the
/// suffix): the second one gets a suffix of its own so the first one is never
/// overwritten.
fn unique_name(dir: &Path, name: &str) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let stem = name.trim_end_matches(BACKUP_SUFFIX);
    for i in 1..1000 {
        let cand = format!("{stem}-{i}{BACKUP_SUFFIX}");
        if !dir.join(&cand).exists() {
            return cand;
        }
    }
    name.to_string()
}

/// Removes the oldest copies and keeps the last `tokens.copias`.
pub fn rotate(state_dir: &Path) -> Result<Vec<String>, String> {
    let dir = backup_dir(state_dir);
    let mut backups: Vec<(u64, PathBuf)> = Vec::new();
    let entries = match fs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => return Ok(Vec::new()),
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if !name.starts_with(BACKUP_PREFIX) || !name.ends_with(BACKUP_SUFFIX) {
            continue;
        }
        // The epoch, with the suffix of a collision already removed.
        let crudo = name
            .trim_start_matches(BACKUP_PREFIX)
            .trim_end_matches(BACKUP_SUFFIX);
        let ts = crudo
            .split('-')
            .next()
            .unwrap_or("0")
            .parse::<u64>()
            .unwrap_or(0);
        backups.push((ts, p));
    }
    backups.sort_by(|a, b| b.0.cmp(&a.0));
    let keep = copias_a_conservar();
    let mut removed = Vec::new();
    for (_, p) in backups.into_iter().skip(keep) {
        if fs::remove_file(&p).is_ok() {
            removed.push(
                p.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
            );
        }
    }
    Ok(removed)
}

/// The list of the backups of the state directory.
pub fn list_backups(state_dir: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    for dir in [backup_dir(state_dir), redundant_dir(state_dir)] {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if !name.starts_with(BACKUP_PREFIX) || !name.ends_with(BACKUP_SUFFIX) {
                continue;
            }
            let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            let bytes = fs::read(&p).unwrap_or_default();
            let report = tv::verify(&bytes);
            out.push(json!({
                "path": p.display().to_string(),
                "name": name,
                "size": size,
                "version": report.version,
                "created_at": report.created_at,
                "entries": report.entries,
                "total_plain_bytes": report.total_plain_bytes,
                "intact": report.valid_container && !report.truncated && !report.tampered && report.payload_sha256_ok,
                "message": report.message,
            }));
        }
    }
    out.sort_by(|a, b| {
        let ta = a["created_at"].as_u64().unwrap_or(0);
        let tb = b["created_at"].as_u64().unwrap_or(0);
        tb.cmp(&ta)
    });
    out
}

/// Uploads a container to Drive and returns its id.
fn upload_to_drive(
    path: &Path,
    name: &str,
    folder_id: &str,
    state_dir: &str,
) -> Result<String, String> {
    let target = crate::drive_client::DriveTarget {
        folder_id: folder_id.to_string(),
    };
    let up = crate::drive_native::upload_file(path, name, &target, Some(state_dir))?;
    Ok(up.file_id)
}

// ---------------------------------------------------------------------------
// The three operations
// ---------------------------------------------------------------------------

/// The plan of a backup: what would be sealed, and where.
pub fn plan_backup(state_dir: &Path, drive: bool) -> Value {
    let inv = tv::inventory(state_dir);
    let files: Vec<Value> = inv
        .iter()
        .filter(|e| e.present)
        .map(|e| {
            json!({
                "path": e.path,
                "size": e.size,
                "mode": format!("{:04o}", e.mode),
                "sha16": e.sha16,
            })
        })
        .collect();
    let absent: Vec<Value> = inv
        .iter()
        .filter(|e| !e.present)
        .map(|e| json!({ "path": e.path }))
        .collect();
    json!({
        "state_dir": state_dir.display().to_string(),
        "files": files,
        "absent": absent,
        "local_copies": [
            backup_dir(state_dir).display().to_string(),
            redundant_dir(state_dir).display().to_string(),
        ],
        "drive": drive,
        "drive_folder": crate::effective_config::tokens::drive_folder_id(),
    })
}

/// Creates a backup of the token vault.
///
/// It seals the vault, writes the local copies and (optionally) publishes it
/// to Drive.
pub fn crear(state_dir: &Path, passphrase: &str, drive: bool) -> Result<Value, String> {
    let files = tv::read_vault_files(state_dir);
    if files.is_empty() {
        return Err("there is no secret in the state directory to back up".to_string());
    }
    let created_at = tv::now_epoch();
    let name = backup_name(created_at);
    let (bytes, manifest) = tv::seal(&files, passphrase, &state_dir.display().to_string())?;
    let (written, redundant_error) = write_local_copies(state_dir, &name, &bytes);
    if written.is_empty() {
        return Err(
            redundant_error.unwrap_or_else(|| "the backup could not be written".to_string())
        );
    }
    let removed = rotate(state_dir).unwrap_or_default();
    let mut drive_info = json!({ "ok": false, "skipped": true });
    if drive {
        let folder = crate::effective_config::tokens::drive_folder_id();
        let state_str = state_dir.display().to_string();
        match upload_to_drive(&written[0], &name, &folder, &state_str) {
            Ok(id) => drive_info = json!({ "ok": true, "file_id": id, "name": name }),
            Err(e) => drive_info = json!({ "ok": false, "error": e }),
        }
    }
    Ok(json!({
        "ok": true,
        "created_at": created_at,
        "name": name,
        "size": bytes.len(),
        "sha16": tv::sha16(&bytes),
        "version": manifest.version,
        "entries": manifest.entries.len(),
        "total_plain_bytes": manifest.total_plain_bytes,
        "kdf": manifest.kdf.method,
        "kdf_memory_kib": manifest.kdf.memory_kib,
        "aead": manifest.aead,
        "copies": written.iter().map(|p| p.display().to_string()).collect::<Vec<String>>(),
        "redundant_error": redundant_error,
        "rotated_away": removed,
        "drive": drive_info,
        "note": "the passphrase is never stored, never logged and never echoed",
    }))
}

/// Verifies a backup file.
pub fn verificar(path: &Path, passphrase: Option<&str>) -> Value {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            return json!({
                "ok": false,
                "path": path.display().to_string(),
                "error": format!("the file could not be read: {e}"),
            })
        }
    };
    let report = match passphrase {
        Some(p) => tv::verify_with_passphrase(&bytes, p),
        None => tv::verify(&bytes),
    };
    json!({
        "ok": report.valid_container && !report.truncated && !report.tampered,
        "path": path.display().to_string(),
        "size": bytes.len(),
        "format": report.format,
        "version": report.version,
        "created_at": report.created_at,
        "entries": report.entries,
        "total_plain_bytes": report.total_plain_bytes,
        "payload_len": report.payload_len,
        "file_len": report.file_len,
        "payload_sha256_ok": report.payload_sha256_ok,
        "tag_ok": report.tag_ok,
        "key_check_ok": report.key_check_ok,
        "truncated": report.truncated,
        "tampered": report.tampered,
        "message": report.message,
    })
}

/// The plan of a recovery: what would be written, where.
pub fn plan_recovery(vault: &Path, dest: &Path) -> Value {
    let bytes = match fs::read(vault) {
        Ok(b) => b,
        Err(e) => {
            return json!({
                "ok": false,
                "error": format!("the backup could not be read: {e}"),
            })
        }
    };
    let (manifest, _) = match tv::parse_header(&bytes) {
        Ok(v) => v,
        Err(e) => {
            return json!({
                "ok": false,
                "error": e,
                "note": "a legacy container (MDTK0) has to be migrated before it can be restored",
            })
        }
    };
    let entries: Vec<Value> = manifest
        .entries
        .iter()
        .map(|e| {
            let target = dest.join(&e.path);
            json!({
                "path": e.path,
                "size": e.size,
                "mode": format!("{:04o}", e.mode),
                "sha16": e.sha256[..16],
                "target": target.display().to_string(),
                "exists": target.exists(),
            })
        })
        .collect();
    json!({
        "ok": true,
        "vault": vault.display().to_string(),
        "destino": dest.display().to_string(),
        "version": manifest.version,
        "entries": entries,
    })
}

/// Restores a backup into a directory.
///
/// It never touches the live state unless the destination **is** the state
/// directory and `overwrite` is true. The file that is replaced is kept as
/// `<name>.pre-restauracion`.
pub fn recuperar(
    vault: &Path,
    passphrase: &str,
    dest: &Path,
    overwrite: bool,
) -> Result<Value, String> {
    let bytes = fs::read(vault).map_err(|e| format!("the backup could not be read: {e}"))?;
    let (files, manifest) = tv::open(&bytes, passphrase)?;
    fs::create_dir_all(dest).map_err(|e| format!("the destination could not be created: {e}"))?;
    let mut restored = Vec::new();
    let mut skipped = Vec::new();
    for f in &files {
        let target = dest.join(&f.path);
        if target.exists() && !overwrite {
            skipped.push(f.path.clone());
            continue;
        }
        if target.exists() {
            let old = target.with_extension("pre-restauracion");
            let _ = fs::copy(&target, &old);
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "the directory {} could not be created: {e}",
                    parent.display()
                )
            })?;
        }
        // The restored files are ALWAYS 0600: everything in the vault is a
        // secret of the owner, even if the backup was taken when the file
        // had a wider mode.
        write_atomic(&target, &f.data, 0o600)?;
        restored.push(json!({
            "path": f.path,
            "size": f.data.len(),
            "mode": "0600",
            "mode_in_the_backup": format!("{:04o}", f.mode),
            "sha16": tv::sha16(&f.data),
        }));
    }
    Ok(json!({
        "ok": true,
        "vault": vault.display().to_string(),
        "destino": dest.display().to_string(),
        "version": manifest.version,
        "restored": restored,
        "skipped": skipped,
        "note": "the restored files keep their permissions (0600)",
    }))
}

// ---------------------------------------------------------------------------
// The state of the vault
// ---------------------------------------------------------------------------

/// The state of the vault of a state directory (the audit, in one object).
pub fn estado(state_dir: &Path) -> Value {
    let inv = tv::inventory(state_dir);
    let secrets: Vec<Value> = inv
        .iter()
        .map(|e| {
            json!({
                "path": e.path,
                "present": e.present,
                "size": e.size,
                "mode": if e.present { json!(format!("{:04o}", e.mode)) } else { Value::Null },
                "sha16": if e.present { json!(e.sha16.clone()) } else { Value::Null },
            })
        })
        .collect();
    let backups = list_backups(state_dir);
    let newest = backups.first().cloned().unwrap_or(Value::Null);
    // The warning that matters: is the newest backup older than the vault?
    let mut older_than_vault = false;
    if let Some(b) = backups.first() {
        let created = b["created_at"].as_u64().unwrap_or(0);
        for e in inv.iter().filter(|e| e.present) {
            if let Ok(meta) = fs::metadata(state_dir.join(&e.path)) {
                if let Ok(t) = meta.modified() {
                    if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) {
                        if d.as_secs() > created {
                            older_than_vault = true;
                        }
                    }
                }
            }
        }
    }
    json!({
        "state_dir": state_dir.display().to_string(),
        "secrets": secrets,
        "backups": backups,
        "newest_backup": newest,
        "backup_older_than_vault": older_than_vault,
        "drive_credential": drive_credential_present(state_dir),
        "note": "the report never carries a secret: only its sha16",
    })
}

/// Whether the Drive credential is there (never its value).
fn drive_credential_present(state_dir: &Path) -> bool {
    let p = crate::google_auth::credentials_path(Some(&state_dir.display().to_string()));
    p.exists()
}

// ---------------------------------------------------------------------------
// The MCP surface
// ---------------------------------------------------------------------------

/// The definitions of the MCP tools of this block.
pub fn tool_definitions_mcp() -> Value {
    json!([
        {
            "name": "tokens_estado",
            "description": "The state of the token vault of MegaDaemon: every file of the state directory that holds a token or a credential (the provider vault, the GitHub token, the Drive credential, the API key of the daemon, the certificates), with its size, its permissions and the first 16 hex chars of its SHA-256 (never the secret itself), plus the list of the backups and whether the newest one is older than the vault. Read-only: it writes nothing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "state_dir": { "type": "string", "description": "State directory (optional; default: the one of the daemon)" }
                }
            }
        },
        {
            "name": "tokens_backup",
            "description": "It backs up the whole token vault: Argon2id + AEGIS-256, a passphrase only the owner knows. It writes a redundant local copy (two directories) and, with drive=true, it publishes it to Google Drive. It never overwrites the only good copy (the copies are timestamped and rotated). Without confirm=true it returns the plan and writes nothing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "passphrase_file": { "type": "string", "description": "File (0600) whose first line is the passphrase (the recommended way: the passphrase never travels in the call)" },
                    "passphrase_env": { "type": "string", "description": "Name of the environment variable that holds the passphrase" },
                    "passphrase": { "type": "string", "description": "The passphrase inline (the least recommended way: it can end up in a log)" },
                    "drive": { "type": "boolean", "default": false, "description": "Also publish the backup to Google Drive" },
                    "confirm": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "tokens_verificar",
            "description": "It verifies a backup of the token vault: it detects a truncated file, a corrupted ciphertext and, with the passphrase, a tampered file and a wrong passphrase. Without the passphrase it says so (it cannot check the AEAD tag). Read-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path of the backup (.mdtk). Empty: the newest local one." },
                    "passphrase_file": { "type": "string", "description": "File (0600) whose first line is the passphrase" },
                    "passphrase_env": { "type": "string", "description": "Name of the environment variable that holds the passphrase" },
                    "passphrase": { "type": "string", "description": "The passphrase inline" }
                }
            }
        },
        {
            "name": "tokens_recuperar",
            "description": "It restores a backup of the token vault. It needs confirm=true (without it, it returns the plan and writes nothing) and the passphrase. It restores into a directory (the default is a new folder), NEVER into the live state unless sobrescribir=true is given and the destination is the state directory itself. The file it replaces is kept as <name>.pre-restauracion.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path of the backup (.mdtk). Empty: the newest local one." },
                    "destino": { "type": "string", "description": "Directory where the vault is restored (default: <state_dir>/restaurado-<epoch>)" },
                    "sobrescribir": { "type": "boolean", "default": false, "description": "Replace the files that already exist in the destination" },
                    "passphrase_file": { "type": "string", "description": "File (0600) whose first line is the passphrase" },
                    "passphrase_env": { "type": "string", "description": "Name of the environment variable that holds the passphrase" },
                    "passphrase": { "type": "string", "description": "The passphrase inline" },
                    "confirm": { "type": "boolean", "default": false }
                }
            }
        }
    ])
}

/// Resolves the passphrase from the arguments of a call.
///
/// The passphrase is **never** echoed, logged or stored.
pub fn resolve_passphrase(args: &Value) -> Result<String, String> {
    let s = |k: &str| -> String {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let file = s("passphrase_file");
    if !file.trim().is_empty() {
        let raw = fs::read_to_string(&file)
            .map_err(|e| format!("the passphrase file {} could not be read: {e}", file))?;
        let p = raw.lines().next().unwrap_or("").trim().to_string();
        if p.is_empty() {
            return Err("the passphrase file is empty".to_string());
        }
        return Ok(p);
    }
    let env = s("passphrase_env");
    if !env.trim().is_empty() {
        let p = std::env::var(&env)
            .map_err(|_| format!("the environment variable {env} is not set"))?;
        let p = p.trim().to_string();
        if p.is_empty() {
            return Err("the environment variable {env} is empty".to_string());
        }
        return Ok(p);
    }
    let inline = s("passphrase");
    if !inline.is_empty() {
        return Ok(inline);
    }
    Err("the passphrase is required (passphrase_file, passphrase_env or passphrase)".to_string())
}

/// The newest local backup of a state directory.
fn newest_backup(state_dir: &Path) -> Option<PathBuf> {
    let backups = list_backups(state_dir);
    let b = backups.first()?;
    let p = b["path"].as_str()?.to_string();
    Some(PathBuf::from(p))
}

/// Dispatches the MCP tools of this block.
pub fn dispatch_mcp(name: &str, args: &Value) -> Option<Value> {
    let s = |k: &str| -> String {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let b = |k: &str| -> bool { args.get(k).and_then(|v| v.as_bool()).unwrap_or(false) };
    let state_dir = {
        let d = s("state_dir");
        if d.trim().is_empty() {
            PathBuf::from(crate::cockpit_server::state_dir())
        } else {
            PathBuf::from(d)
        }
    };
    let out = match name {
        "tokens_estado" => estado(&state_dir),
        "tokens_backup" => {
            let drive = b("drive");
            if !b("confirm") {
                json!({
                    "ok": false,
                    "error": "confirmation_required",
                    "plan": plan_backup(&state_dir, drive),
                    "note": "nothing was written: call it again with confirm=true",
                })
            } else {
                match resolve_passphrase(args) {
                    Ok(p) => match crear(&state_dir, &p, drive) {
                        Ok(v) => v,
                        Err(e) => json!({ "ok": false, "error": e }),
                    },
                    Err(e) => json!({ "ok": false, "error": e }),
                }
            }
        }
        "tokens_verificar" => {
            let path = {
                let p = s("path");
                if p.trim().is_empty() {
                    match newest_backup(&state_dir) {
                        Some(p) => p,
                        None => {
                            return Some(wrap(json!({
                                "ok": false,
                                "error": "there is no local backup of the token vault",
                            })))
                        }
                    }
                } else {
                    PathBuf::from(p)
                }
            };
            let passphrase = match resolve_passphrase(args) {
                Ok(p) => Some(p),
                Err(_) => None,
            };
            verificar(&path, passphrase.as_deref())
        }
        "tokens_recuperar" => {
            let path = {
                let p = s("path");
                if p.trim().is_empty() {
                    match newest_backup(&state_dir) {
                        Some(p) => p,
                        None => {
                            return Some(wrap(json!({
                                "ok": false,
                                "error": "there is no local backup of the token vault",
                            })))
                        }
                    }
                } else {
                    PathBuf::from(p)
                }
            };
            let dest = {
                let d = s("destino");
                if d.trim().is_empty() {
                    state_dir.join(format!("restaurado-{}", tv::now_epoch()))
                } else {
                    PathBuf::from(d)
                }
            };
            if !b("confirm") {
                json!({
                    "ok": false,
                    "error": "confirmation_required",
                    "plan": plan_recovery(&path, &dest),
                    "note": "nothing was written: call it again with confirm=true",
                })
            } else {
                match resolve_passphrase(args) {
                    Ok(p) => match recuperar(&path, &p, &dest, b("sobrescribir")) {
                        Ok(v) => v,
                        Err(e) => json!({ "ok": false, "error": e }),
                    },
                    Err(e) => json!({ "ok": false, "error": e }),
                }
            }
        }
        _ => return None,
    };
    Some(wrap(out))
}

/// Wraps the result of a tool in the MCP envelope.
fn wrap(v: Value) -> Value {
    let ok = v.get("ok").and_then(|x| x.as_bool()).unwrap_or(true);
    json!({
        "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }],
        "isError": !ok,
    })
}
