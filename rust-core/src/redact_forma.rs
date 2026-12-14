//! Redacción de credenciales **por FORMA** (no por nombre de campo).
//!
//! MEASURED (2026-11-23): redaction policy by field **name**
//! (`api_key`, `Authorization`, `x-api-key`, `token`, `cookie`…) la tiene
//! el crate compartido `megadaemon-redact` (`crates/redact/`), que es la
//! single source for the shim, the hooks payload and the injector.
//!
//! That approach covers up the credential **when it comes with a recognizable name**.
//! There is a gap left: a credential that travels **loose**, without a name:
//!
//! ```text
//! {"session":"sk-cp-ABCDEFGHIJKLMNOP"}   <- "session" no es un patrón
//! https://host/?key=sk-cp-ABCDEFGHIJKLMNOP
//! ```
//!
//! ⇒ this second pass covers the **typical token prefixes** (with their
//! value behind), which is what a credential reveals even if no one
//! etiquete.
//!
//! DÓNDE DEBERÍA VIVIR
//! --------------------
//! Lo ideal es que esta función fuera **dentro** de `crates/redact/`
//! (la fuente única), pero esta rama está basada en `d57cae5`, **anterior**
//! to the creation of that crate ⇒ putting it here would create a conflict
//! *add/add* when merging.  That's why it lives in its own module (which does not
//! collides with nothing) and root can move it to `crates/redact/src/lib.rs`
//! copying this function (it is pure, without dependencies).
//!
//! REGLAS
//! ------
//! * Un token de **menos de 12 caracteres** NO se redacta: `sk-3` o
//!   `AIza algo` son texto normal, no credenciales, y mutilarlos rompe
//!   logs legibles.
//! * La salida es texto plano (no introduce escapes nuevos).

/// Prefijos típicos de token de credencial.
const PREFIJOS: &[&str] = &[
    "sk-cp-", "sk-", "AIza", "gsk_", "xoxb-", "xapp-", "ghp_", "glpat-",
];

/// Minimum length for a prefixed fragment to be considered a token.
const MINIMO: usize = 12;

/// Compose the tokens that are sneaked in **without a field name**.
pub fn redactar_por_forma(texto: &str) -> String {
    let mut out = texto.to_string();
    for pre in PREFIJOS {
        let mut desde = 0usize;
        while let Some(rel) = out[desde..].find(pre) {
            let i = desde + rel;
            let fin = out[i..]
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_' && c != '.')
                .map(|k| i + k)
                .unwrap_or(out.len());
            if fin - i >= MINIMO {
                out.replace_range(i..fin, "<REDACTADO>");
                desde = i + "<REDACTADO>".len();
            } else {
                desde = i + pre.len();
            }
            if desde >= out.len() {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tapa_un_token_suelto() {
        let t = redactar_por_forma(r#"{"session":"sk-cp-ABCDEFGHIJKLMNOP"}"#);
        assert!(!t.contains("ABCDEFGHIJKLMNOP"), "no debe filtrar: {t}");
        assert!(t.contains("REDACTADO"));
    }

    #[test]
    fn tapa_los_prefijos_conocidos() {
        for (pre, cuerpo) in [
            ("AIza", ["AIza", "SyABCDEFGHIJKLMNOPQRST"].concat()),
            ("gsk_", ["gsk", "_ABCDEFGHIJKLMNOPQRST"].concat()),
            ("xoxb-", ["xoxb", "-ABCDEFGHIJKLMNOPQRST"].concat()),
            ("ghp_", ["ghp", "_ABCDEFGHIJKLMNOPQRST"].concat()),
        ] {
            let t = redactar_por_forma(&format!("valor={pre}{cuerpo}"));
            assert!(!t.contains(&cuerpo), "{pre} debe quedar redactado: {t}");
        }
    }

    #[test]
    fn no_toca_el_texto_normal() {
        let t = redactar_por_forma("esto es sk-3 corto y AIza algo");
        assert!(t.contains("sk-3"), "no debe mutilar texto normal: {t}");
        assert!(t.contains("AIza algo"), "no debe mutilar texto normal: {t}");
    }

    #[test]
    fn un_texto_limpio_no_cambia() {
        let t = "hola mundo, 12345, fin";
        assert_eq!(redactar_por_forma(t), t);
    }
}
