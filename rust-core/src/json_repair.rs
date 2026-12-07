// ! Deterministic repair of a model's JSON output.
//!
// ! WHY THIS MODULE EXISTS:
//!
// ! A model returns "almost good" JSON too often: the payload
// ! comes inside a Markdown fence, carries JSONC comments, has a
// ! comma before the closing, or use single quotes. The usual answer is
// ! **repeat the call** to the model: that costs tokens, it is not deterministic and
// ! It can fail the same again.
//!
// ! The alternative—and the one that has been transplanted here—is to fix the text
// ! locally**, in microseconds, and **record what was
//! reparó** (`reparaciones`), de forma que el resto del daemon puede
// ! audit why a contract has changed form from what you asked for
// ! the model.
//!
//! ORIGEN: `mtj5576-tech/TRS`, `crates/trs-ir/src/sap.rs`
//! (Schema-Aligned Parsing). Licencia MIT (ver `docs/ACP_VENDOR_LICENSE.md`).
// ! The chain of five transformations and the repair record are
// ! have transplanted; The alias table has been adapted to the vocabulary of the
//! daemon (ver `alias_por_defecto`).
//!
// ! DAEMON CONVENTIONS: names and documentation in Spanish, without
//! `panic!` en la biblioteca (todo devuelve `Result` u `Option`), y test
// ! own in the file.

// / A repair applied to the input text.
///
// / The text is a readable description of the transformation (in the
// /upstream was in English; here it is written in Spanish because the logs of the
// / daemon are read in Spanish).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reparacion {
    // / Short and stable identifier of the applied transformation.
    pub id: &'static str,
    // / Readable detail of what exactly was changed.
    pub detalle: String,
}

// / Result of a repair: the text already cleaned and what was touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReparacionJson {
    // / The JSON repaired, ready to parse.
    pub limpio: String,
    // / The list of repairs applied, in order.
    pub reparaciones: Vec<Reparacion>,
}

// / Fix error: Input text could not be converted to JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorReparacion {
    // / The text did not contain any JSON objects, not even malformed ones.
    SinJson {
        // / Specific reason, without prompt data.
        detalle: String,
    },
    // / A JSON object was found but is still unbalanced.
    JsonInvalido {
        // / Specific reason.
        detalle: String,
    },
}

impl std::fmt::Display for ErrorReparacion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorReparacion::SinJson { detalle } => {
                write!(f, "la entrada no contiene ningun objeto JSON: {detalle}")
            }
            ErrorReparacion::JsonInvalido { detalle } => {
                write!(f, "el JSON sigue sin ser valido tras reparar: {detalle}")
            }
        }
    }
}

impl std::error::Error for ErrorReparacion {}

/// Alias por defecto del daemon: `(campo, alias)` → valor canónico.
///
// / Adaptation of the upstream table, which was specific to TRS
/// (`agency_level`, `crate_kind`, idiomas). Aqui el vocabulario es el
// / of the daemon: the severity of the gate, the execution mode and the mode of
/// delegacion.
///
// / The canonical value is the **first** of the alias list.
pub fn alias_por_defecto() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        ("severidad", &["alta", "high", "critica", "critical"]),
        ("modo", &["auto", "automatico", "automatic"]),
        ("permiso", &["concedido", "granted", "allow"]),
    ]
}

// / Fix JSON output of a model with the default alias table.
///
// / Returns the clean JSON and the list of applied fixes. If he
/// texto no tiene forma de JSON, devuelve `ErrorReparacion`.
pub fn reparar_json_de_ia(raw: &str) -> Result<ReparacionJson, ErrorReparacion> {
    let alias = alias_por_defecto();
    let tabla: Vec<(&str, &str)> = alias
        .iter()
        .flat_map(|(campo, valores)| valores.iter().map(move |v| (*campo, *v)))
        .collect();
    reparar_json_de_ia_con_alias(raw, &tabla)
}

// / Fixes the JSON output of a model by also normalizing the aliases.
///
/// `alias` es una lista de pares `(campo, valor)`: cuando el JSON
/// contiene `"campo": "valor"`, el valor se sustituye por el valor
/// canónico del campo, que es el primer alias del `campo` en la tabla
/// original. Aquí la tabla viene ya aplanada (`campo, valor`), que es la
// / way the gates use it.
pub fn reparar_json_de_ia_con_alias(
    raw: &str,
    alias: &[(&str, &str)],
) -> Result<ReparacionJson, ErrorReparacion> {
    let mut reparaciones: Vec<Reparacion> = Vec::new();

    let paso1 = extraer_bloque_json(raw, &mut reparaciones);
    let paso2 = quitar_comentarios_jsonc(&paso1, &mut reparaciones);
    let paso3 = quitar_comas_finales(&paso2, &mut reparaciones);
    let paso4 = arreglar_comillas_simples(&paso3, &mut reparaciones);
    let paso5 = normalizar_alias(&paso4, alias, &mut reparaciones);

    if paso5.trim().is_empty() {
        return Err(ErrorReparacion::SinJson {
            detalle: "la entrada queda vacia tras las reparaciones".to_owned(),
        });
    }
    if !contiene_json(&paso5) {
        return Err(ErrorReparacion::SinJson {
            detalle: "la entrada no contiene ningun objeto ni lista JSON".to_owned(),
        });
    }
    if !json_balanceado(&paso5) {
        return Err(ErrorReparacion::JsonInvalido {
            detalle: "las llaves o los corchetes no cierran".to_owned(),
        });
    }

    Ok(ReparacionJson {
        limpio: paso5,
        reparaciones,
    })
}

// / Extract the JSON payload: first from the Markdown fence, if not, from
/// primer `{` al último `}`.
fn extraer_bloque_json(input: &str, reparaciones: &mut Vec<Reparacion>) -> String {
    let trimmed = input.trim();

    if let Some(fence_start) = trimmed.find("```") {
        let after_open = &trimmed[fence_start + 3..];
        let body_start = after_open.find('\n').map_or(0, |idx| idx + 1);
        let body = &after_open[body_start..];
        if let Some(fence_end) = body.rfind("```") {
            reparaciones.push(Reparacion {
                id: "fence_markdown",
                detalle: "se extrajo el payload de un fence de Markdown".to_owned(),
            });
            return body[..fence_end].trim().to_owned();
        }
    }

    let first_brace = trimmed.find('{');
    let last_brace = trimmed.rfind('}');
    if let (Some(first), Some(last)) = (first_brace, last_brace) {
        if first < last {
            reparaciones.push(Reparacion {
                id: " prosa_exterior",
                detalle: "se recorto la prosa que rodeaba al objeto JSON".to_owned(),
            });
            return trimmed[first..=last].to_owned();
        }
    }

    trimmed.to_owned()
}

// / Checks that the text is in the form of a JSON object or list.
///
// / It is the distinction between "there is no JSON" (input error) and "there is JSON
// / but it's broken" (content error): a prose text without braces
/// es un `SinJson`, no un `JsonInvalido`.
fn contiene_json(input: &str) -> bool {
    let t = input.trim_start();
    t.starts_with('{') || t.starts_with('[')
}

/// Quita los comentarios `//` y `/* */`, respetando las cadenas.
fn quitar_comentarios_jsonc(input: &str, reparaciones: &mut Vec<Reparacion>) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut removed = false;

    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            removed = true;
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            removed = true;
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        out.push(c);
        i += 1;
    }

    if removed {
        reparaciones.push(Reparacion {
            id: "comentarios_jsonc",
            detalle: "se quitaron comentarios de linea y de bloque".to_owned(),
        });
    }
    out
}

/// Quita las comas que quedan justo antes de un cierre `}` o `]`.
fn quitar_comas_finales(input: &str, reparaciones: &mut Vec<Reparacion>) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut removed = false;

    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == ',' {
            let mut look = i + 1;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if look < chars.len() && (chars[look] == '}' || chars[look] == ']') {
                removed = true;
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }

    if removed {
        reparaciones.push(Reparacion {
            id: "comas_finales",
            detalle: "se quitaron comas antes de los cierres".to_owned(),
        });
    }
    out
}

// / Converts single-quoted strings to double quotes.
fn arreglar_comillas_simples(input: &str, reparaciones: &mut Vec<Reparacion>) -> String {
    if !input.contains('\'') {
        return input.to_owned();
    }

    let mut out = String::with_capacity(input.len());
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    let mut changed = false;

    for c in input.chars() {
        if in_double {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_double = false;
            }
        } else if in_single {
            if escaped {
                out.push(c);
                escaped = false;
            } else if c == '\\' {
                out.push(c);
                escaped = true;
            } else if c == '\'' {
                in_single = false;
                out.push('"');
            } else if c == '"' {
                out.push('\\');
                out.push('"');
            } else {
                out.push(c);
            }
        } else if c == '"' {
            in_double = true;
            out.push(c);
        } else if c == '\'' {
            in_single = true;
            changed = true;
            out.push('"');
        } else {
            out.push(c);
        }
    }

    if changed {
        reparaciones.push(Reparacion {
            id: "comillas_simples",
            detalle: "se convirtieron las comillas simples en dobles".to_owned(),
        });
    }
    out
}

// / Normalizes the values ​​of fields that have aliases.
///
// / It is done textually (without parsing the entire JSON): the
/// patron `"campo"` seguido de `:` y un valor entre comillas, y se
/// sustituye el valor si la pareja `(campo, valor)` esta en la tabla.
fn normalizar_alias(
    input: &str,
    alias: &[(&str, &str)],
    reparaciones: &mut Vec<Reparacion>,
) -> String {
    if alias.is_empty() {
        return input.to_owned();
    }

    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    let mut changed_any = false;

    while i < chars.len() {
        if chars[i] != '"' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        // If it is in a string: it is searched if it is a KEY (it is followed by a ':')
        let start = i;
        let mut j = i + 1;
        let mut key = String::new();
        let mut closed = false;
        while j < chars.len() {
            if chars[j] == '\\' {
                j += 2;
                continue;
            }
            if chars[j] == '"' {
                closed = true;
                j += 1;
                break;
            }
            key.push(chars[j]);
            j += 1;
        }
        if !closed {
            out.extend(&chars[start..]);
            break;
        }
        // Look at the value that follows the key
        let mut k = j;
        while k < chars.len() && chars[k].is_whitespace() {
            k += 1;
        }
        if k >= chars.len() || chars[k] != ':' {
            out.extend(&chars[start..j]);
            i = j;
            continue;
        }
        let mut v = k + 1;
        while v < chars.len() && chars[v].is_whitespace() {
            v += 1;
        }
        if v >= chars.len() || chars[v] != '"' {
            out.extend(&chars[start..j]);
            i = j;
            continue;
        }
        let value_start = v + 1;
        let mut value = String::new();
        let mut w = value_start;
        let mut value_closed = false;
        while w < chars.len() {
            if chars[w] == '\\' {
                value.push(chars[w]);
                w += 1;
                if w < chars.len() {
                    value.push(chars[w]);
                    w += 1;
                }
                continue;
            }
            if chars[w] == '"' {
                value_closed = true;
                w += 1;
                break;
            }
            value.push(chars[w]);
            w += 1;
        }
        if !value_closed {
            out.extend(&chars[start..j]);
            i = j;
            continue;
        }

        let canonico = alias
            .iter()
            .find(|(campo, val)| *campo == key.as_str() && *val == value.as_str())
            .and_then(|(_, _)| alias.iter().find(|(campo, _)| *campo == key.as_str()))
            .map(|(_, val)| (*val).to_owned());

        match canonico {
            Some(nuevo) if nuevo != value => {
                out.extend(&chars[start..j]);
                out.push_str(": \"");
                out.push_str(&nuevo);
                out.push('"');
                reparaciones.push(Reparacion {
                    id: "alias",
                    detalle: format!("'{key}': '{value}' -> '{nuevo}'"),
                });
                changed_any = true;
                i = w;
            }
            _ => {
                out.extend(&chars[start..w]);
                i = w;
            }
        }
    }
    let _ = changed_any;
    out
}

// / Check that the braces and brackets in the text are balanced.
fn json_balanceado(input: &str) -> bool {
    let mut pila: Vec<char> = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    for c in input.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => pila.push('}'),
            '[' => pila.push(']'),
            '}' | ']' => match pila.pop() {
                Some(esperado) if esperado == c => {}
                _ => return false,
            },
            _ => {}
        }
    }
    // Balanced = no open chain and no open key.
    !in_string && pila.is_empty()
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_fence_de_markdown_se_extrae_y_se_anota() {
        let crudo = "```json\n{\"a\": 1}\n```";
        let r = reparar_json_de_ia(crudo).expect("el fence se puede reparar");
        assert_eq!(r.limpio, "{\"a\": 1}");
        assert!(
            r.reparaciones.iter().any(|x| x.id == "fence_markdown"),
            "la reparacion del fence tiene que quedar registrada: {:?}",
            r.reparaciones
        );
    }

    # [test]
    fn la_comma_final_se_quita_y_queda_constancia() {
        let crudo = "{\"a\": 1,}";
        let r = reparar_json_de_ia(crudo).expect("la coma final se puede reparar");
        assert_eq!(r.limpio, "{\"a\": 1}");
        assert!(
            r.reparaciones.iter().any(|x| x.id == "comas_finales"),
            "la coma final tiene que quedar registrada"
        );
    }

    # [test]
    fn el_comentario_jsonc_no_toca_el_contenido_de_una_cadena() {
        let crudo = "{\"a\": \"http://x//y\"} // fuera";
        let r = reparar_json_de_ia(crudo).expect("el comentario se puede quitar");
        assert!(
            r.limpio.contains("http://x//y"),
            "la // dentro de la cadena es contenido, no un comentario: {}",
            r.limpio
        );
    }

    # [test]
    fn el_alias_se_normaliza_al_valor_canonico() {
        let crudo = "{\"severidad\": \"high\"}";
        let r = reparar_json_de_ia(crudo).expect("el alias se puede normalizar");
        assert_eq!(r.limpio, "{\"severidad\": \"alta\"}");
        assert!(
            r.reparaciones.iter().any(|x| x.id == "alias"),
            "la normalizacion de alias tiene que quedar registrada"
        );
    }

    # [test]
    fn un_texto_sin_json_falla_con_motivo_y_no_con_panic() {
        let err = match reparar_json_de_ia("no hay json aqui") {
            Ok(_) => panic!("un texto sin json no puede reparar"),
            Err(e) => e,
        };
        assert!(
            matches!(err, ErrorReparacion::SinJson { .. }),
            "el error tiene que ser SinJson: {err:?}"
        );
    }

    # [test]
    fn las_llaves_desbalanceadas_fallan_con_motivo() {
        let err = match reparar_json_de_ia("{\"a\": 1") {
            Ok(_) => panic!("un json sin cerrar no puede reparar"),
            Err(e) => e,
        };
        assert!(
            matches!(err, ErrorReparacion::JsonInvalido { .. }),
            "el error tiene que ser JsonInvalido: {err:?}"
        );
    }
}
