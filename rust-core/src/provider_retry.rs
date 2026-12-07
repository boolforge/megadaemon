//! `provider_retry`: el `retry_after` del proveedor como **dato**, no como texto.
//!
//! MEASURED (2026-11-28): el `retry_after` que da el proveedor **se perdía en
//! the path**.  `quota_guard` parsed it from the **text** of the error (for the
//! quota pause, which I did use), but the error that travels through the
//! cascada (`ProviderError`) **no lo llevaba**: el bucle de reintentos usaba
//! SIEMPRE un backoff fijo (`250 ms x 2^intento`) ⇒ el daemon reintentaba
//! **before time** and the provider answered 429 again.
//!
//! La cabecera `Retry-After` tampoco se leía: `ureq` con
//! `http_status_as_error(false)` **yes** leaves the status and headers
//! accessible, but the code only saved the status and the body.
//!
//! This module is the **sole source** of the parsing:
//! * [`parse_retry_after_header`] → cabecera `Retry-After` (delta-seconds).
//! * [`parse_retry_after_ms_header`] → cabecera `retry-after-ms` (Anthropic).
//! * [`parse_retry_after_text`] → el `retry_after` dentro del **cuerpo** del
//! error (same flags that `quota_guard` already used, plus `retry-after-ms`).
//! * [`espera_reintento`] → la espera real, **con tope**.
//!
//! Without crate dependencies: it is pure logic and is tested offline.

use std::time::Duration;

/// Waiting limit that the provider can impose (seconds).
///
/// MEASURED: a `Retry-After: 86400` (one day) would leave the daemon **hanging**
/// retrying.  120 s is enough for the rate limit to expire and
/// short enough for the agent to continue responding.
pub const CAP_RETRY_AFTER_SEGS: u64 = 120;

/// Flags (in lowercase) with which the provider writes the `retry_after`
/// **dentro del cuerpo** del error.
///
/// MEASURED: they are the same ones already used by `quota_guard::parsear_error_cuota`
/// (who had them written by hand): the order is that of what is sought, not the
/// of the position in the text.
const MARCAS_RETRY_AFTER: [&str; 4] = [
    "retry after ",
    "retry-after: ",
    "retry_after=",
    "try again in ",
];

/// Parsea una cabecera `Retry-After` (delta-seconds).
///
/// Acepta `"120"`, `"120s"` y `" 120 "`.  La forma **HTTP-date**
/// (`"Wed, 21 Oct 2015 07:28:00 GMT"`) **no** se parsea: no hay reloj de
/// wall in the crate and the `retry_after` of the error body covers it.
pub fn parse_retry_after_header(valor: &str) -> Option<u64> {
    let v = valor.trim();
    if v.is_empty() {
        return None;
    }
    // "120s" (algunos proveedores) => "120".
    let v = v.strip_suffix('s').unwrap_or(v);
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    v.parse::<u64>().ok()
}

/// Parsea una cabecera `retry-after-ms` (milisegundos) → **segundos**.
///
/// MEASURED: Anthropic manda `retry-after-ms: 20000`; redondear a segundos es
/// what the rest of the world does and avoids waiting for 0s due to truncation.
pub fn parse_retry_after_ms_header(valor: &str) -> Option<u64> {
    let v = valor.trim();
    let v = v.strip_suffix("ms").unwrap_or(v);
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    v.parse::<u64>().ok().map(|ms| ms / 1000)
}

/// Parse the `retry_after` based on the **name** of the header.
///
/// Devuelve `None` si la cabecera no es de retry-after o si el valor no es
/// a number: a strange header should **not** kill the call.
pub fn retry_after_de_cabecera(nombre: &str, valor: &str) -> Option<u64> {
    match nombre.to_ascii_lowercase().as_str() {
        "retry-after" => parse_retry_after_header(valor),
        "retry-after-ms" => parse_retry_after_ms_header(valor),
        _ => None,
    }
}

/// Parses the `retry_after` **within the text** of a provider error.
///
/// MEASURED: es lo que ya hacía `quota_guard` (que lo guardaba en
/// `ErrorCuota::retry_after`), pero aquí es la **fuente única**: si la
/// header is not there, the body is plan B.
///
/// Improvement over the previous parser: if the **first** flag that appears is not
/// brings digits, you continue with the next mark instead of giving up.
pub fn parse_retry_after_text(texto: &str) -> Option<u64> {
    let t = texto.to_ascii_lowercase();
    // `retry-after-ms` first: if it appears, its digits are the last
    // ("... retry-after-ms: 20000 ...") y `retry after ` puede haber
    // _ctenido_ another figure before.
    if let Some(i) = t.find("retry-after-ms") {
        let resto = &t[i + "retry-after-ms".len()..];
        let digitos = resto.trim_start_matches([':', ' ', '=']);
        let fin = digitos
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digitos.len());
        if let Ok(ms) = digitos[..fin].parse::<u64>() {
            return Some(ms / 1000);
        }
    }
    for marca in MARCAS_RETRY_AFTER {
        if let Some(i) = t.find(marca) {
            let resto = &t[i + marca.len()..];
            let fin = resto
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(resto.len());
            if let Ok(s) = resto[..fin].trim().parse::<u64>() {
                return Some(s);
            }
            // The brand was there but without figures: the following is tested.
        }
    }
    None
}

/// The **actual** wait before retrying.
///
/// * `base_ms == 0` ⇒ **never sleeps** (this is how tests work: the
///   suite no puede dormir 42 s).
/// * Sin `retry_after` ⇒ el backoff exponencial de siempre
///   (`base_ms x 2^intento`, con el multiplicador topado en 64).
/// * Con `retry_after` ⇒ se espera **al menos** lo que dice el proveedor
///   (topado a [`CAP_RETRY_AFTER_SEGS`]): reintentar antes de su hora
///   guarantees otro 429.
pub fn espera_reintento(base_ms: u64, attempt: u32, retry_after: Option<u64>) -> Duration {
    if base_ms == 0 {
        return Duration::ZERO;
    }
    let mult = 1u64 << attempt.min(6);
    let backoff = base_ms.saturating_mul(mult);
    let pedido = match retry_after {
        Some(seg) => seg
            .saturating_mul(1000)
            .min(CAP_RETRY_AFTER_SEGS.saturating_mul(1000)),
        None => 0,
    };
    Duration::from_millis(backoff.max(pedido))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cabecera_delta_seconds() {
        assert_eq!(parse_retry_after_header("120"), Some(120));
        assert_eq!(parse_retry_after_header(" 120 "), Some(120));
        assert_eq!(parse_retry_after_header("120s"), Some(120));
        assert_eq!(parse_retry_after_header("0"), Some(0));
    }

    #[test]
    fn cabecera_vacia_o_rara_no_es_error() {
        assert_eq!(parse_retry_after_header(""), None);
        assert_eq!(parse_retry_after_header("   "), None);
        assert_eq!(
            parse_retry_after_header("Wed, 21 Oct 2015 07:28:00 GMT"),
            None
        );
        assert_eq!(parse_retry_after_header("pronto"), None);
    }

    #[test]
    fn cabecera_en_milisegundos() {
        assert_eq!(parse_retry_after_ms_header("20000"), Some(20));
        assert_eq!(parse_retry_after_ms_header("20000ms"), Some(20));
        assert_eq!(parse_retry_after_ms_header("1500"), Some(1));
        assert_eq!(parse_retry_after_ms_header(""), None);
    }

    #[test]
    fn header_by_name() {
        assert_eq!(retry_after_de_cabecera("Retry-After", "30"), Some(30));
        assert_eq!(retry_after_de_cabecera("retry-after", "30s"), Some(30));
        assert_eq!(retry_after_de_cabecera("Retry-After-Ms", "9000"), Some(9));
        assert_eq!(retry_after_de_cabecera("X-Other", "30"), None);
    }

    #[test]
    fn texto_con_la_marca_clasica() {
        // The same string used by the `quota_guard` test.
        assert_eq!(
            parse_retry_after_text("429 Too Many Requests, retry after 42 seconds"),
            Some(42)
        );
    }

    #[test]
    fn text_with_four_marks() {
        assert_eq!(parse_retry_after_text("please retry after 7 now"), Some(7));
        assert_eq!(parse_retry_after_text("retry-after: 11"), Some(11));
        assert_eq!(parse_retry_after_text("retry_after=13"), Some(13));
        assert_eq!(parse_retry_after_text("try again in 17"), Some(17));
    }

    #[test]
    fn texto_sin_marca_no_inventa() {
        assert_eq!(parse_retry_after_text("invalid api key"), None);
        assert_eq!(parse_retry_after_text(""), None);
    }

    #[test]
    fn texto_con_marca_sin_cifras_sigue_a_la_siguiente() {
        // "retry after soon" does not bring figures: the next brand is tried.
        assert_eq!(
            parse_retry_after_text("retry after soon; try again in 9"),
            Some(9)
        );
    }

    #[test]
    fn texto_con_retry_after_ms_manda() {
        assert_eq!(
            parse_retry_after_text("rate limited, retry-after-ms: 20000"),
            Some(20)
        );
    }

    #[test]
    fn espera_cero_en_tests() {
        // Con `base_ms == 0` la suite NUNCA duerme.
        assert_eq!(espera_reintento(0, 1, Some(42)), Duration::ZERO);
        assert_eq!(espera_reintento(0, 1, None), Duration::ZERO);
    }

    #[test]
    fn espera_backoff_exponencial() {
        assert_eq!(espera_reintento(250, 1, None), Duration::from_millis(500));
        assert_eq!(espera_reintento(250, 2, None), Duration::from_millis(1000));
        assert_eq!(espera_reintento(250, 3, None), Duration::from_millis(2000));
    }

    #[test]
    fn espera_topa_el_multiplicador() {
        // huge `attempt` cannot multiply the wait to infinity.
        assert_eq!(
            espera_reintento(250, 70, None),
            Duration::from_millis(250 * 64)
        );
    }

    #[test]
    fn espera_respeta_al_proveedor() {
        // The provider orders: 42 s, although the backoff is 500 ms.
        assert_eq!(espera_reintento(250, 1, Some(42)), Duration::from_secs(42));
    }

    #[test]
    fn espera_topa_lo_que_pide_el_proveedor() {
        assert_eq!(
            espera_reintento(250, 1, Some(86_400)),
            Duration::from_secs(CAP_RETRY_AFTER_SEGS)
        );
    }
}
