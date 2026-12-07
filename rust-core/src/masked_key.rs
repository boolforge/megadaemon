//! MegaDaemon v13.4 — Masked key: how to show a credential without showing it.
//!
//! What it brings: the rule for how an API key or account ID is displayed
//! when you have to put it in a log, in a receipt or in the UI. The key **is not known
//! never teaches**: a clue is taught (the first four and the four
//! ultimos) y, si es corta, nada en absoluto (`****`). Una clave de menos de
//! 12 characters cannot be distinguished from your clue, so none is given.
//!
//! De donde sale (puerto): `Jacksunwei/agy-companion`,
//! `crates/companion-core/src/redaction.rs` (`RedactedConfig`, `mask_api_key`,
//! `api_key_hint`). Alli el hint tambien descarta las claves de ejemplo
//! (`validation::is_placeholder_api_key`); aqui el descarte de placeholders es
//! own, because that file did not come in the quote.
//!
//! Donde se usa en el daemon: `crate::api_key` (lo que se escribe en el
//! estado cifrado o en los recibos), `crate::secretos` y `crate::cockpit_server`.
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; la API
//! publica es tolerante (`ok:false` + motivo) y devuelve `serde_json::Value`.

use serde_json::{json, Value};

/// What is written when the key is too short to give a clue.
pub const MASK_SHORT: &str = "****";

/// Minimum number of characters to be able to give a clue without giving away the password.
pub const MIN_HINT_LEN: usize = 12;

/// Number of characters taught per side.
const HINT_EDGE: usize = 4;

/// Enmascara una clave de API.
///
/// Con 12 caracteres o mas devuelve `primeros4...ultimos4`; con menos, `****`;
/// if it is empty (or it is just spaces), empty string: there is nothing to
/// mask and there is nothing to say.
#[must_use]
pub fn mask_api_key(key: &str) -> String {
    let chars: Vec<char> = key.trim().chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    if chars.len() >= MIN_HINT_LEN {
        let prefix: String = chars[..HINT_EDGE].iter().collect();
        let suffix: String = chars[chars.len() - HINT_EDGE..].iter().collect();
        format!("{prefix}...{suffix}")
    } else {
        MASK_SHORT.to_string()
    }
}

/// Pista de una clave: `None` si no hay clave, si esta vacia o si es un valor
/// for example (a placeholder), because a placeholder does not identify anything.
#[must_use]
pub fn api_key_hint(key: Option<&str>) -> Option<String> {
    let trimmed = key.map(str::trim)?;
    if trimmed.is_empty() || is_placeholder_key(trimmed) {
        return None;
    }
    Some(mask_api_key(trimmed))
}

/// Masks an account identifier: with 8 characters or more, only the
/// cuatro ultimos (`...wxyz`); si no, `****`.
#[must_use]
pub fn mask_account_id(account_id: &str) -> String {
    let chars: Vec<char> = account_id.trim().chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    if chars.len() >= 8 {
        let suffix: String = chars[chars.len() - HINT_EDGE..].iter().collect();
        format!("...{suffix}")
    } else {
        MASK_SHORT.to_string()
    }
}

/// Is the value a textbook example and not a real credential?
///
/// It is a short and conservative list: if a case has to be reviewed by hand, it is
/// preferable to hiding a real credential.
#[must_use]
pub fn is_placeholder_key(key: &str) -> bool {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lowered = trimmed.to_lowercase();
    const PLACEHOLDERS: [&str; 10] = [
        "your-api-key",
        "your_api_key",
        "yourapikey",
        "changeme",
        "change-me",
        "placeholder",
        "example",
        "dummy",
        "sk-xxx",
        "todo",
    ];
    if PLACEHOLDERS.iter().any(|p| lowered.contains(p)) {
        return true;
    }
    // Solo simbolos de relleno: "xxx", "****", "---", "...".
    trimmed
        .chars()
        .all(|c| matches!(c, 'x' | 'X' | '*' | '-' | '.' | '_' | ' '))
}

/// API publishes in JSON: the clue to a credential, or the reason why it is not
/// There is a clue. It never throws an exception.
#[must_use]
pub fn redacted_key_json(key: Option<&str>) -> Value {
    match api_key_hint(key) {
        Some(hint) => json!({ "ok": true, "hint": hint, "has_key": true }),
        None => json!({
            "ok": false,
            "hint": Value::Null,
            "has_key": false,
            "motivo": "no usable credential to show",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_key_shows_both_edges() {
        assert_eq!(mask_api_key("sk-abcdefghijklmnop"), "sk-a...mnop");
        assert_eq!(mask_api_key("  sk-abcdefghijklmnop  "), "sk-a...mnop");
    }

    #[test]
    fn a_short_key_is_hidden_completely() {
        assert_eq!(mask_api_key("short"), MASK_SHORT);
        assert_eq!(mask_api_key("12345678901"), MASK_SHORT);
        assert_eq!(mask_api_key(""), "");
        assert_eq!(mask_api_key("   "), "");
    }

    #[test]
    fn the_hint_drops_missing_empty_and_placeholder_keys() {
        assert_eq!(api_key_hint(None), None);
        assert_eq!(api_key_hint(Some("")), None);
        assert_eq!(api_key_hint(Some("   ")), None);
        assert_eq!(api_key_hint(Some("your-api-key")), None);
        assert_eq!(api_key_hint(Some("CHANGEME")), None);
        assert_eq!(api_key_hint(Some("xxxx")), None);
        assert_eq!(
            api_key_hint(Some("sk-abcdefghijklmnop")),
            Some("sk-a...mnop".to_string())
        );
    }

    #[test]
    fn the_account_id_keeps_only_its_tail() {
        assert_eq!(mask_account_id("acct-12345678"), "...5678");
        assert_eq!(mask_account_id("acct"), MASK_SHORT);
        assert_eq!(mask_account_id(""), "");
    }

    #[test]
    fn json_api_reports_the_reason() {
        let ok = redacted_key_json(Some("sk-abcdefghijklmnop"));
        assert_eq!(ok["ok"], json!(true));
        assert_eq!(ok["hint"], json!("sk-a...mnop"));

        let ko = redacted_key_json(None);
        assert_eq!(ko["ok"], json!(false));
        assert_eq!(ko["has_key"], json!(false));
        assert!(ko["motivo"].as_str().is_some_and(|m| !m.is_empty()));
    }
}
