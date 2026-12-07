// ! The diagnosis of the phone: it reads, it never writes.
//!
// ! WHAT IS LOOKED AT
//! -----------------
// !   * the state directory (does it exist, can it be written),
// !   * the temporary directory of the rescue,
// !   * the installation directory (can the new binary be written?),
// !   * the binary in service (does it exist, what is its SHA-256),
//!   * the previous binary (the `.prev`),
//!   * the daemon (does `/health` answer 200 and what does it publish),
//!   * the tunnel (the URL of the state directory and its `/health`),
// !   * the free space of the installation directory.
//!
// ! NOT ONE BYTE IS WRITTEN HERE: the diagnosis is the step that tells what
// ! the rescue is going to find.

use std::path::Path;

use crate::checksum;
use crate::config::Config;
use crate::health;
use crate::probe::Probe;

// / One fact of the diagnosis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagEntry {
    // / What was looked at.
    pub name: String,
    // / Whether it is in good shape.
    pub ok: bool,
    // / Whether the rescue cannot go on without it.
    pub critical: bool,
    // / The detail, for the human.
    pub detail: String,
}

// / The whole diagnosis.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diagnostics {
    // / The facts, in order.
    pub entries: Vec<DiagEntry>,
}

impl Diagnostics {
    // / The facts.
    pub fn entries(&self) -> &[DiagEntry] {
        &self.entries
    }

    // / The facts that block the rescue.
    pub fn critical_failures(&self) -> usize {
        self.entries.iter().filter(|e| e.critical && !e.ok).count()
    }

    // / Whether the diagnosis found nothing that blocks the rescue.
    pub fn ok(&self) -> bool {
        self.critical_failures() == 0
    }

    // / The facts that are not perfect but do NOT block the rescue (the
    // / daemon is down, the tunnel does not answer...).  They are warnings.
    pub fn warnings(&self) -> usize {
        self.entries.iter().filter(|e| !e.critical && !e.ok).count()
    }

    // / One line per fact (for the terminal and for the JSON).
    pub fn summary(&self) -> String {
        self.entries
            .iter()
            .map(|e| format!("{}: {}", e.name, e.detail))
            .collect::<Vec<String>>()
            .join("; ")
    }
}

// / Whether a path can be written, even when it does not exist yet.
///
// / The nearest existing ancestor is the one that decides: a directory that
// / does not exist yet will be created inside a writable parent.
pub fn can_be_written(path: &Path) -> bool {
    let mut candidate = path;
    while !candidate.exists() {
        match candidate.parent() {
            Some(parent) => candidate = parent,
            None => return false,
        }
    }
    crate::config::is_writable_dir(candidate)
}

// / The free space of a directory, in bytes.
///
/// The space is asked to `df` (the one of the system, toybox on the phone):
// / a rescue that downloads 43 MB needs the room.  When the tool is not
// / there, the space is reported as unknown (and the rescue goes on: it is a
// /fact, not a rule).
pub fn free_bytes(path: &Path) -> Option<u64> {
    let output = std::process::Command::new("df")
        .arg("-Pk")
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().filter(|l| !l.trim().is_empty()).last()?;
    let fields: Vec<&str> = line.split_whitespace().collect();
    if fields.len() < 4 {
        return None;
    }
    let available_kib: u64 = fields[3].parse().ok()?;
    Some(available_kib.saturating_mul(1024))
}

// / A size written in a readable way.
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

// / Reads the whole diagnosis.
pub fn diagnose(config: &Config, probe: &dyn Probe) -> Diagnostics {
    let mut diagnostics = Diagnostics::default();

    // 1. The state directory.
    let state = &config.state_dir;
    let state_ok = state.exists() && crate::config::is_writable_dir(state);
    diagnostics.entries.push(DiagEntry {
        name: "state directory".to_string(),
        ok: state_ok || can_be_written(state),
        critical: false,
        detail: format!(
            "{} ({})",
            state.display(),
            if state_ok {
                "it can be written"
            } else if state.exists() {
                "it cannot be written"
            } else {
                "it does not exist yet (it will be created)"
            }
        ),
    });

    // 2. The temporary directory of the rescue.
    let tmp = config.tmp_dir();
    diagnostics.entries.push(DiagEntry {
        name: "temporary directory".to_string(),
        ok: can_be_written(&tmp),
        critical: false,
        detail: format!(
            "{} ({})",
            tmp.display(),
            if tmp.exists() {
                "it exists"
            } else {
                "it does not exist yet (it will be created)"
            }
        ),
    });

    // 3. The installation directory (here the new binary has to land).
    let install = &config.install_dir;
    let install_ok = install.exists() && crate::config::is_writable_dir(install);
    diagnostics.entries.push(DiagEntry {
        name: "installation directory".to_string(),
        ok: install_ok || can_be_written(install),
        critical: true,
        detail: format!(
            "{} ({})",
            install.display(),
            if install_ok {
                "it can be written"
            } else if install.exists() {
                "it cannot be written"
            } else {
                "it does not exist yet (it will be created)"
            }
        ),
    });

    // 4. The binary in service.
    let binary = config.binary_path();
    match std::fs::metadata(&binary) {
        Ok(meta) => {
            let sha = checksum::sha256_file(&binary).unwrap_or_else(|e| format!("? ({e})"));
            diagnostics.entries.push(DiagEntry {
                name: "binary in service".to_string(),
                ok: true,
                critical: false,
                detail: format!(
                    "{} ({} bytes, sha256 {})",
                    binary.display(),
                    meta.len(),
                    &sha.chars().take(16).collect::<String>()
                ),
            });
        }
        Err(_) => diagnostics.entries.push(DiagEntry {
            name: "binary in service".to_string(),
            ok: false,
            critical: false,
            detail: format!("{} does not exist", binary.display()),
        }),
    }

    // 5. The previous binary (the way back).
    let prev = config.prev_path();
    diagnostics.entries.push(DiagEntry {
        name: "previous binary".to_string(),
        ok: true,
        critical: false,
        detail: match checksum::sha256_file(&prev) {
            Ok(sha) => format!(
                "{} (sha256 {})",
                prev.display(),
                &sha.chars().take(16).collect::<String>()
            ),
            Err(_) => format!("{} (there is none)", prev.display()),
        },
    });

    // 6. The daemon in service.
    let health_url = config.health_url();
    match probe.get(&health_url, std::time::Duration::from_secs(5)) {
        Ok(reply) if reply.status == 200 => {
            let published = health::parse_health(&reply.body)
                .ok()
                .and_then(|info| info.build_sha256);
            diagnostics.entries.push(DiagEntry {
                name: "daemon".to_string(),
                ok: true,
                critical: false,
                detail: format!(
                    "{health_url} answered 200 (sha256 {})",
                    published
                        .as_ref()
                        .map(|s| s.chars().take(16).collect::<String>())
                        .unwrap_or_else(|| "not published".to_string())
                ),
            });
        }
        Ok(reply) => diagnostics.entries.push(DiagEntry {
            name: "daemon".to_string(),
            ok: false,
            critical: false,
            detail: format!("{health_url} answered {}", reply.status),
        }),
        Err(e) => diagnostics.entries.push(DiagEntry {
            name: "daemon".to_string(),
            ok: false,
            critical: false,
            detail: format!("{health_url} does not answer ({e})"),
        }),
    }

    // 7. The tunnel.
    let tunnel_path = config.tunnel_url_path();
    match std::fs::read_to_string(&tunnel_path) {
        Ok(text) => {
            let tunnel = text.trim().to_string();
            if tunnel.is_empty() {
                diagnostics.entries.push(DiagEntry {
                    name: "tunnel".to_string(),
                    ok: false,
                    critical: false,
                    detail: format!("{} is empty", tunnel_path.display()),
                });
            } else {
                let url = config.tunnel_health_url(&tunnel);
                match probe.get(&url, std::time::Duration::from_secs(5)) {
                    Ok(reply) => diagnostics.entries.push(DiagEntry {
                        name: "tunnel".to_string(),
                        ok: reply.status == 200,
                        critical: false,
                        detail: format!("{url} answered {}", reply.status),
                    }),
                    Err(e) => diagnostics.entries.push(DiagEntry {
                        name: "tunnel".to_string(),
                        ok: false,
                        critical: false,
                        detail: format!("{url} does not answer ({e})"),
                    }),
                }
            }
        }
        Err(_) => diagnostics.entries.push(DiagEntry {
            name: "tunnel".to_string(),
            ok: false,
            critical: false,
            detail: format!("{} does not exist", tunnel_path.display()),
        }),
    }

    // 8. The free space.
    diagnostics.entries.push(DiagEntry {
        name: "free space".to_string(),
        ok: true,
        critical: false,
        detail: match free_bytes(install) {
            Some(bytes) => format!("{} free in {}", human_bytes(bytes), install.display()),
            None => format!("unknown (df is not available)"),
        },
    });

    diagnostics
}
