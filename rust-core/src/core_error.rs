//! `core_error` — the structured error type of the `core/` port.
//!
//! WHY A SHARED ERROR TYPE
//! -----------------------
//! The preserved Python prototype in `core/` reports failures in three
//! different ways, and all three are lossy:
//!
//! * `{"status": "error", "message": "..."}` — a string, not a code, so a
//!   caller cannot branch on it;
//! * `except Exception: pass` — the failure disappears (a lock that could
//!   not be written looks exactly like a lock that was written);
//! * a non-zero `returncode` with no explanation of WHICH step failed.
//!
//! The rule of this port is the opposite: **a failure may never look like a
//! success**. Every fallible function returns `Result`, every error carries
//! a stable machine-readable `code`, and every JSON answer of the CLI has
//! the same envelope (`ok` + `error.code` + `error.message`).
//!
//! The codes are stable API: a caller may match on them.
//!
//! | code | meaning |
//! |------|---------|
//! | `io` | the operating system refused the read/write |
//! | `not_found` | the path does not exist |
//! | `invalid` | the data or the argument is malformed |
//! | `unsupported` | the format or the platform is not handled |
//! | `denied` | the permissions are not there (Android, root) |
//! | `timeout` | the deadline expired |
//! | `protocol` | the peer answered something that is not the protocol |
//! | `internal` | a bug in this code (never expected) |

use serde_json::{json, Value};

/// A structured failure. It never carries a secret and it always carries a
/// stable code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    /// The operating system refused the operation.
    Io { path: String, message: String },
    /// The path does not exist.
    NotFound { path: String },
    /// The data or the argument is malformed.
    Invalid(String),
    /// The format or the platform is not handled by this port.
    Unsupported(String),
    /// The permissions are not there (Android without root).
    Denied(String),
    /// The deadline expired.
    Timeout(String),
    /// The peer answered something that is not the protocol.
    Protocol(String),
    /// A bug in this code. It must never happen; if it does, it is visible.
    Internal(String),
}

impl CoreError {
    /// The stable machine-readable code of the failure.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io { .. } => "io",
            Self::NotFound { .. } => "not_found",
            Self::Invalid(_) => "invalid",
            Self::Unsupported(_) => "unsupported",
            Self::Denied(_) => "denied",
            Self::Timeout(_) => "timeout",
            Self::Protocol(_) => "protocol",
            Self::Internal(_) => "internal",
        }
    }

    /// The human-readable message (no secrets, no stack).
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Io { path, message } => format!("{path}: {message}"),
            Self::NotFound { path } => format!("not found: {path}"),
            Self::Invalid(m) => m.clone(),
            Self::Unsupported(m) => m.clone(),
            Self::Denied(m) => m.clone(),
            Self::Timeout(m) => m.clone(),
            Self::Protocol(m) => m.clone(),
            Self::Internal(m) => m.clone(),
        }
    }

    /// The JSON envelope of the failure. The shape is the same everywhere:
    /// `{"ok": false, "error": {"code": ..., "message": ...}}`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "ok": false,
            "error": {
                "code": self.code(),
                "message": self.message(),
            }
        })
    }

    /// Builds an `io` error out of a path and a `std::io::Error`.
    pub fn io(path: impl Into<String>, e: &std::io::Error) -> Self {
        let p = path.into();
        // The "not found" case is its own code: it is the most common one and
        // the caller deserves to branch on it without parsing a message.
        if e.kind() == std::io::ErrorKind::NotFound {
            Self::NotFound { path: p }
        } else if e.kind() == std::io::ErrorKind::PermissionDenied {
            Self::Denied(format!("{p}: {e}"))
        } else {
            Self::Io {
                path: p,
                message: e.to_string(),
            }
        }
    }
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for CoreError {}

/// The result of the ported capabilities.
pub type CoreResult<T> = Result<T, CoreError>;

/// The JSON envelope of a success: `{"ok": true, ...}`.
#[must_use]
pub fn ok_envelope(extra: Value) -> Value {
    let mut v = json!({"ok": true});
    if let (Some(dst), Some(src)) = (v.as_object_mut(), extra.as_object()) {
        for (k, val) in src {
            dst.insert(k.clone(), val.clone());
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_codigo_es_estable() {
        assert_eq!(CoreError::NotFound { path: "x".into() }.code(), "not_found");
        assert_eq!(CoreError::Invalid("x".into()).code(), "invalid");
        assert_eq!(CoreError::Timeout("x".into()).code(), "timeout");
    }

    #[test]
    fn un_io_de_ausencia_es_not_found() {
        let e = std::io::Error::new(std::io::ErrorKind::NotFound, "nope");
        let err = CoreError::io("/tmp/x", &e);
        assert_eq!(err.code(), "not_found");
    }

    #[test]
    fn un_io_de_permiso_es_denied() {
        let e = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "nope");
        let err = CoreError::io("/tmp/x", &e);
        assert_eq!(err.code(), "denied");
    }

    #[test]
    fn el_envoltorio_de_error_lleva_ok_false() {
        let v = CoreError::Invalid("bad".into()).to_json();
        assert_eq!(v["ok"], json!(false));
        assert_eq!(v["error"]["code"], json!("invalid"));
        assert_eq!(v["error"]["message"], json!("bad"));
    }

    #[test]
    fn el_envoltorio_de_exito_mezcla_los_campos() {
        let v = ok_envelope(json!({"n": 7}));
        assert_eq!(v["ok"], json!(true));
        assert_eq!(v["n"], json!(7));
    }
}
