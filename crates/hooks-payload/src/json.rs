//! Minimal JSON for the payload's NDJSON.
//!
//! The payload does **not** pull in `serde`/`serde_json`, on purpose: it is loaded into
//! the process of a third-party app and every dependency is weight and attack surface.
//! Here you only need to escape strings and assemble `"key":"value"` pairs.

/// Escapes a string to JSON and returns it **without** quotes.
///
/// Rules (RFC 8259): `"` → `\"`, `\` → `\\`, control (< 0x20) → `\u00XX`.
/// Invalid UTF-8 bytes are lost (hooks text is ASCII or
/// valid UTF-8; if it is not, it is degraded to plain text instead of breaking the
/// line).
pub fn escapa(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

/// Returns the `"key":"value"` pair (escaped) ready for a JSON object.
pub fn campo(clave: &str, valor: &str) -> String {
    format!("\"{}\":\"{}\"", escapa(clave), escapa(valor))
}

/// Returns the `"key":<number>` pair ready for a JSON object.
pub fn campo_num(clave: &str, valor: u64) -> String {
    format!("\"{}\":{}", escapa(clave), valor)
}

/// Joins the fields of a JSON object (without curly braces) with commas.
pub fn une(campos: &[String]) -> String {
    campos.join(",")
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapa_las_comillas_y_el_salto_de_linea() {
        assert_eq!(escapa("a\"b"), "a\\\"b");
        assert_eq!(escapa("a\\b"), "a\\\\b");
        assert_eq!(escapa("a\nb"), "a\\nb");
        assert_eq!(escapa("a\u{1}b"), "a\\u0001b");
    }

    #[test]
    fn el_campo_queda_escapado() {
        assert_eq!(campo("sql", "SELECT 'x'"), "\"sql\":\"SELECT 'x'\"");
        assert_eq!(campo_num("puerto", 443), "\"puerto\":443");
    }
}
