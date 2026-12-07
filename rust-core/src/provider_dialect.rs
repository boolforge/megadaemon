//! Provider dialect: the gateway speaks several "languages" and the same
//! message has to travel from one to another without breaking along the way.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3): `roviix/nexus`,
//! `crates/nexus-gateway/src/provider/wire.rs` — `dialect_of`,
//! `is_passthrough` y `sanitize_anthropic_thinking_blocks`.
//! DESTINO: `rust-core/src/llm_gateway.rs`.
//!
//! WHY IT MATTERS:
//!
//! 1. **Passthrough**: if the incoming request already speaks the dialect of the
//! destination provider, is forwarded AS IS. Translating it is work and
//! risk without benefit, and it is the way that the boss's request least touches.
//! 2. **`thinking` signatures**: when the conversation history comes
//! from another provider (a SHA-256 placeholder or the packaged signature of
//!    Google), Anthropic contesta `400 Invalid signature in thinking block`.
//! Here they are cleaned: blocks with invalid signatures are removed and, if not
//! no more blocks remain, the thought is preserved as plain text
//!    (`<thinking>...</thinking>`) en vez de perderlo en silencio.
//!
//! ESTE MODULO NO EDITA `llm_gateway.rs`: es una pieza propia que el gateway
//! llama (`provider_dialect::sanear_bloques_thinking(&mut cuerpo)`), tal y
//! As the directive states: shared modules are not edited raw.

use serde_json::{json, Value};

/// The dialects that the gateway understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialecto {
    /// API de mensajes de Anthropic (`/v1/messages`).
    AnthropicMessages,
    /// API de chat de OpenAI (`/v1/chat/completions`).
    OpenAiChat,
    /// API de respuestas de OpenAI (`/v1/responses`).
    OpenAiResponses,
}

/// Target provider API format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formato {
    /// Anthropic Messages.
    Anthropic,
    /// OpenAI Chat Completions.
    OpenaiChat,
    /// OpenAI Responses.
    OpenaiResponses,
}

/// The dialect spoken by a provider format.
pub fn dialecto_de(formato: Formato) -> Dialecto {
    match formato {
        Formato::Anthropic => Dialecto::AnthropicMessages,
        Formato::OpenaiChat => Dialecto::OpenAiChat,
        Formato::OpenaiResponses => Dialecto::OpenAiResponses,
    }
}

/// Can the request be forwarded WITHOUT translating it?
///
/// It is `true` only if the incoming request already speaks the dialect of the
/// destination provider and also brings the body that that dialect expects
/// (`messages` en Anthropic y OpenAI Chat, `input` en Responses).
pub fn es_passthrough(entrada: Option<Dialecto>, destino: Formato, cuerpo: &Value) -> bool {
    let Some(entrada) = entrada else {
        return false;
    };
    if entrada != dialecto_de(destino) {
        return false;
    }
    let objeto = match cuerpo.as_object() {
        Some(objeto) => objeto,
        None => return false,
    };
    objeto.contains_key("messages") || objeto.contains_key("input")
}

/// Will the signature of a `thinking` block be accepted by the provider?
///
/// A real signature is opaque and long. What comes from another supplier is
/// or a 64 hex placeholder (a SHA-256 of the text) or a short signature:
/// They both reject each other. Empty text is also an invalid signature.
pub fn firma_thinking_valida(firma: &str) -> bool {
    let firma = firma.trim();
    if firma.is_empty() {
        return false;
    }
    // MEASURED (2026-12-04): the length of the placeholder and the
    // minimum length of a real signature were constants.  Now they are
    // knobs (`modelos.firma_thinking_hex_chars` and
    // `modelos.firma_thinking_min_chars`).
    let hex_chars =
        crate::effective_config::u64_de("modelos.firma_thinking_hex_chars", 64) as usize;
    if firma.len() == hex_chars && firma.chars().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    let minimo = crate::effective_config::u64_de("modelos.firma_thinking_min_chars", 20) as usize;
    firma.len() >= minimo
}

/// Is this block a `thinking` with an invalid signature?
fn bloque_thinking_invalido(bloque: &Value) -> bool {
    if bloque.get("type").and_then(Value::as_str) != Some("thinking") {
        return false;
    }
    let firma = bloque
        .get("signature")
        .and_then(Value::as_str)
        .unwrap_or("");
    !firma_thinking_valida(firma)
}

/// Does the block provide real content (and cannot be lost)?
fn bloque_sustantivo(bloque: &Value) -> bool {
    if bloque_thinking_invalido(bloque) {
        return false;
    }
    match bloque.get("type").and_then(Value::as_str) {
        Some("text") => bloque
            .get("text")
            .and_then(Value::as_str)
            .is_some_and(|t| !t.trim().is_empty()),
        Some("thinking") | Some("redacted_thinking") => true,
        Some(_) => true,
        None => false,
    }
}

/// Clean up `thinking` blocks with invalid signature from a body
/// peticion a Anthropic.
///
/// Devuelve `true` si ha cambiado algo. NO hace panic: un cuerpo que no
/// tenga `messages` se deja como estaba.
pub fn sanear_bloques_thinking(cuerpo: &mut Value) -> bool {
    let Some(mensajes) = cuerpo.get_mut("messages").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut cambiado = false;
    for mensaje in mensajes.iter_mut() {
        if mensaje.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let Some(bloques) = mensaje.get_mut("content").and_then(Value::as_array_mut) else {
            continue;
        };
        if !bloques.iter().any(bloque_thinking_invalido) {
            continue;
        }
        let hay_otros = bloques.iter().any(bloque_sustantivo);
        if hay_otros {
            bloques.retain(|bloque| !bloque_thinking_invalido(bloque));
        } else {
            let unido: Vec<&str> = bloques
                .iter()
                .filter(|bloque| bloque_thinking_invalido(bloque))
                .filter_map(|bloque| bloque.get("thinking").and_then(Value::as_str))
                .map(str::trim)
                .filter(|texto| !texto.is_empty())
                .collect();
            let texto = if unido.is_empty() {
                " ".to_string()
            } else {
                format!("<thinking>\n{}\n</thinking>", unido.join("\n\n"))
            };
            *bloques = vec![json!({ "type": "text", "text": texto })];
        }
        cambiado = true;
    }
    cambiado
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_formato_habla_su_dialecto() {
        assert_eq!(dialecto_de(Formato::Anthropic), Dialecto::AnthropicMessages);
        assert_eq!(dialecto_de(Formato::OpenaiChat), Dialecto::OpenAiChat);
        assert_eq!(
            dialecto_de(Formato::OpenaiResponses),
            Dialecto::OpenAiResponses
        );
    }

    #[test]
    fn la_peticion_del_mismo_dialecto_se_reenvia_sin_traducir() {
        let cuerpo = json!({ "messages": [{ "role": "user", "content": "hola" }] });
        assert!(es_passthrough(
            Some(Dialecto::AnthropicMessages),
            Formato::Anthropic,
            &cuerpo
        ));
        assert!(!es_passthrough(
            Some(Dialecto::OpenAiChat),
            Formato::Anthropic,
            &cuerpo
        ));
    }

    #[test]
    fn sin_cuerpo_del_dialecto_no_hay_passthrough() {
        let cuerpo = json!({ "model": "x" });
        assert!(!es_passthrough(
            Some(Dialecto::AnthropicMessages),
            Formato::Anthropic,
            &cuerpo
        ));
        assert!(!es_passthrough(None, Formato::Anthropic, &cuerpo));
    }

    #[test]
    fn el_placeholder_de_sha256_no_es_una_firma() {
        let placeholder = "a".repeat(64);
        assert!(!firma_thinking_valida(&placeholder));
        assert!(!firma_thinking_valida(""));
        assert!(!firma_thinking_valida("corta"));
        assert!(firma_thinking_valida("ErUBCkYIBxgCK0m4xZbJx8Hn1yQ0abcdef"));
    }

    #[test]
    fn se_quita_el_thinking_invalido_y_se_conserva_el_texto() {
        let mut cuerpo = json!({
            "messages": [{
                "role": "assistant",
                "content": [
                    { "type": "thinking", "thinking": "razonamiento", "signature": "a".repeat(64) },
                    { "type": "text", "text": "respuesta" }
                ]
            }]
        });
        assert!(sanear_bloques_thinking(&mut cuerpo));
        let bloques = &cuerpo["messages"][0]["content"];
        assert_eq!(bloques.as_array().map(|b| b.len()), Some(1));
        assert_eq!(bloques[0]["type"].as_str(), Some("text"));
        assert_eq!(bloques[0]["text"].as_str(), Some("respuesta"));
    }

    #[test]
    fn si_solo_hay_thinking_invalido_el_pensamiento_pasa_a_texto() {
        let mut cuerpo = json!({
            "messages": [{
                "role": "assistant",
                "content": [
                    { "type": "thinking", "thinking": "razonamiento", "signature": "a".repeat(64) }
                ]
            }]
        });
        assert!(sanear_bloques_thinking(&mut cuerpo));
        let bloque = &cuerpo["messages"][0]["content"][0];
        assert_eq!(bloque["type"].as_str(), Some("text"));
        assert_eq!(
            bloque["text"].as_str(),
            Some("<thinking>\nrazonamiento\n</thinking>")
        );
    }

    #[test]
    fn un_thinking_con_firma_buena_no_se_toca() {
        let mut cuerpo = json!({
            "messages": [{
                "role": "assistant",
                "content": [
                    { "type": "thinking", "thinking": "razonamiento", "signature": "ErUBCkYIBxgCK0m4xZbJx8Hn1yQ0abcdef" }
                ]
            }]
        });
        assert!(!sanear_bloques_thinking(&mut cuerpo));
    }

    #[test]
    fn un_cuerpo_sin_mensajes_no_se_toca() {
        let mut cuerpo = json!({ "model": "x" });
        assert!(!sanear_bloques_thinking(&mut cuerpo));
        assert_eq!(cuerpo["model"].as_str(), Some("x"));
    }
}
