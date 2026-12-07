// ! The journal: one JSON line per operation.
//!
//! The file lives in the state directory (`<state>/rescate.log`) and grows
// ! by one line per operation, so the history of the rescues of the phone can
//! be read with `tail` or with any JSON tool.  A line carries the time, the
// ! step, whether it worked and a detail for the human.

use std::io::Write;
use std::path::Path;

// / One line of the journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    // / The time of the operation, in seconds since the epoch.
    pub ts: u64,
    // / The step (the same name that the terminal shows).
    pub step: String,
    // / Whether the step worked.
    pub ok: bool,
    // / The detail, for the human.
    pub detail: String,
}

impl JournalEntry {
    // / The line of the journal (one line of JSON, without the newline).
    pub fn to_json_line(&self) -> String {
        let value = serde_json::json!({
            "ts": self.ts,
            "step": self.step,
            "ok": self.ok,
            "detail": self.detail,
        });
        value.to_string()
    }
}

// / The current time, in seconds since the epoch.
pub fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// / Writes one line at the end of the journal.
///
// / The directory of the journal is created when it does not exist (the
// / journal is the only thing that this crate writes outside of the
/// installation directory).
pub fn append(path: &Path, entry: &JournalEntry) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("could not open {}: {e}", path.display()))?;
    writeln!(file, "{}", entry.to_json_line())
        .map_err(|e| format!("could not write {}: {e}", path.display()))?;
    file.flush()
        .map_err(|e| format!("could not flush {}: {e}", path.display()))?;
    Ok(())
}

// / Writes several lines at the end of the journal.
pub fn append_all(path: &Path, entries: &[JournalEntry]) -> Result<(), String> {
    for entry in entries {
        append(path, entry)?;
    }
    Ok(())
}
