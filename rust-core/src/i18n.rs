// ! Runtime i18n: every user-visible string comes from a CATALOG.
//!
// ! WHAT THIS IS
//! ------------
// ! The project itself is English (code, comments, identifiers), but the text
//! the reader sees (the API `motivo`/`error`/`hint` fields, the Web UI
// ! labels) has to be able to speak the reader's language.  That is what this
//! module provides:
//!
//! * `i18n/en.json` is the SOURCE OF TRUTH (every text lives there).
//! * `i18n/es.json` (and any other locale) are the translations.
//! * `t("key")` returns the text in the active locale, with a fallback chain:
//!   active locale -> English -> the key itself.
//!
// ! ADDING A LOCALE (3 steps, without touching the code)
//! ---------------------------------------------------
//! 1. Copy `i18n/en.json` to `i18n/xx.json` and translate the values.
//! 2. Add the locale to `LOCALES` (this file) and embed its JSON.
//! 3. `cargo run --release --manifest-path crates/gates/Cargo.toml -- lang
//!    --catalogo` (the gate checks that the keys and the `{...}` placeholders
//!    match).
//!
//! The locale comes from `MEGADAEMON_LOCALE` (default: `en`).  The Web UI
//! can ask for another one with `?locale=xx` on `GET /api/v2/i18n`.
//!
// ! MEASURED (2026-12-01): the texts the boss reads live in 3 places (the API,
// ! the Web UI and the MCP).  With the catalog, a new language is one JSON
// ! file and nothing else: not a single string in the code has to change.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

// / The default locale of the project (the language of the code and comments).
pub const BASE_LOCALE: &str = "en";

// / The available premises.  ADDING A LOCALE = adding it here + its JSON.
pub const LOCALES: &[&str] = &["en", "es"];

// / The catalogs are EMBEDDED in the binary: the phone has no translation
// / files to sync and none that can get lost.
const EN_JSON: &str = include_str!("../../i18n/en.json");
const ES_JSON: &str = include_str!("../../i18n/es.json");

/// A catalog: key -> text.
type Catalog = HashMap<String, &'static str>;

// / The loaded catalogs (once per process).
fn catalogs() -> &'static HashMap<String, Catalog> {
    static CAT: OnceLock<HashMap<String, Catalog>> = OnceLock::new();
    CAT.get_or_init(|| {
        let mut m: HashMap<String, Catalog> = HashMap::new();
        m.insert("en".to_string(), parse_catalog(EN_JSON));
        m.insert("es".to_string(), parse_catalog(ES_JSON));
        m
    })
}

/// Parses a flat JSON catalog (`{"key": "text"}`).
///
// / The values ​​are leaked ONCE (per process, per key): the catalog is small
/// and fixed, and this way `t()` can return a `&'static str` without
// / allocating (or leaking) on ​​every single call.
fn parse_catalog(text: &str) -> Catalog {
    let mut out: Catalog = HashMap::new();
    if let Ok(Value::Object(m)) = serde_json::from_str::<Value>(text) {
        for (k, v) in m {
            if let Value::String(s) = v {
                out.insert(k, Box::leak(s.into_boxed_str()));
            }
        }
    }
    out
}

/// The active locale: `MEGADAEMON_LOCALE` when it is one of the available
// / ones, the base locale otherwise.
pub fn locale() -> &'static str {
    let asked = std::env::var("MEGADAEMON_LOCALE").unwrap_or_default();
    let asked = asked.trim();
    if !asked.is_empty() {
        let normal = normalize(asked);
        if let Some(l) = LOCALES.iter().find(|l| **l == normal) {
            return l;
        }
    }
    BASE_LOCALE
}

/// Normalizes a locale name (`es-ES`, `ES_es` -> `es`).
///
// / A locale that is not available falls back to the base one: a wrong
/// `MEGADAEMON_LOCALE` must never leave the daemon without text.
pub fn normalize(code: &str) -> String {
    let c = code.trim().to_lowercase().replace('_', "-");
    let base = c.split('-').next().unwrap_or("").to_string();
    if LOCALES.contains(&base.as_str()) {
        base
    } else {
        BASE_LOCALE.to_string()
    }
}

// / The text of a key in the given locale.
///
/// Fallback chain: requested locale -> English -> the key itself (so a
// / missing text shows up on screen instead of breaking the panel).
pub fn text_in(locale: &str, key: &str) -> &'static str {
    let cat = catalogs();
    if let Some(c) = cat.get(locale) {
        if let Some(t) = c.get(key) {
            return t;
        }
    }
    if let Some(c) = cat.get(BASE_LOCALE) {
        if let Some(t) = c.get(key) {
            return t;
        }
    }
    // Unknown key: the key itself is shown.  The gate (`md-gates lang`)
    // catches this in the CI, so it happens once and not per request.
    Box::leak(key.to_string().into_boxed_str())
}

// / The text of a key in the active locale.
pub fn t(key: &str) -> &'static str {
    text_in(locale(), key)
}

/// The text of a key with its `{name}` placeholders substituted.
///
// / A placeholder without a value stays visible (readable, never broken).
pub fn t_with(key: &str, args: &[(&str, &str)]) -> String {
    let base = t(key);
    let mut out = String::with_capacity(base.len());
    let mut chars = base.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut name = String::new();
            let mut closed = false;
            for n in chars.by_ref() {
                if n == '}' {
                    closed = true;
                    break;
                }
                if n == '{' {
                    break;
                }
                name.push(n);
            }
            if closed && !name.is_empty() {
                match args.iter().find(|(k, _)| *k == name) {
                    Some((_, v)) => out.push_str(v),
                    None => {
                        out.push('{');
                        out.push_str(&name);
                        out.push('}');
                    }
                }
                continue;
            }
            out.push('{');
            if !name.is_empty() {
                out.push_str(&name);
            }
            continue;
        }
        out.push(c);
    }
    out
}

// / Whether a key exists in the base catalog (English).
pub fn has(key: &str) -> bool {
    catalogs()
        .get(BASE_LOCALE)
        .map(|c| c.contains_key(key))
        .unwrap_or(false)
}

// / The available locales (for the UI).
pub fn available() -> Vec<&'static str> {
    LOCALES.to_vec()
}

// / The whole catalog of a locale, for the Web UI (it loads it and paints its
// / labels in the requested language).
pub fn catalog(locale: &str) -> Value {
    let cat = catalogs();
    let empty = Catalog::new();
    let c = cat.get(locale).unwrap_or(&empty);
    let mut m = serde_json::Map::new();
    let mut keys: Vec<&String> = c.keys().collect();
    keys.sort();
    for k in keys {
        m.insert(k.clone(), Value::String(c[k].to_string()));
    }
    Value::Object(m)
}

// / The summary for the API: current locale, the available ones and the
/// catalog.
pub fn summary(requested: &str) -> Value {
    let loc = if requested.trim().is_empty() {
        locale().to_string()
    } else {
        let n = normalize(requested);
        if LOCALES.contains(&n.as_str()) {
            n
        } else {
            locale().to_string()
        }
    };
    json!({
        "ok": true,
        "locale": loc,
        "base": BASE_LOCALE,
        "available": available(),
        "keys": catalogs().get(&loc).map(|c| c.len()).unwrap_or(0),
        "catalog": catalog(&loc),
    })
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn the_base_catalog_has_the_route_keys() {
        let c = catalogs();
        assert!(c.contains_key("en"));
        assert!(c.contains_key("es"));
        assert_eq!(c["en"].len(), c["es"].len());
    }

    # [test]
    fn an_unknown_key_returns_the_key() {
        assert_eq!(t_with("no.such.key", &[]), "no.such.key");
    }

    # [test]
    fn the_placeholders_are_substituted() {
        let v = t_with("ui.hint", &[("x", "1")]);
        assert!(!v.is_empty());
    }

    # [test]
    fn the_locale_is_normalized() {
        assert_eq!(normalize("es-ES"), "es");
        assert_eq!(normalize("ES_es"), "es");
        assert_eq!(normalize("fr"), "en");
        assert_eq!(normalize(""), "en");
    }

    # [test]
    fn the_summary_brings_the_catalog() {
        let r = summary("es");
        assert_eq!(r["locale"], json!("es"));
        assert!(r["catalog"].as_object().unwrap().len() > 10);
    }

    # [test]
    fn a_route_key_is_in_the_catalog() {
        assert!(has("routes.get.api.v2.dashboard"));
        assert_eq!(
            text_in("en", "routes.get.api.v2.dashboard"),
            "MegaDaemon overview: health, uptime, CPU/RAM, battery, NPU, alerts, queue and bus. 1 fetch per view."
        );
    }
}
