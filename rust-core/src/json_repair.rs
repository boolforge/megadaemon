//! Reparación determinista de la salida JSON de un modelo.
//!
//! POR QUE EXISTE ESTE MODULO:
//!
//! Un modelo devuelve JSON "casi bueno" con mucha frecuencia: el payload
//! viene dentro de un fence de Markdown, lleva comentarios JSONC, tiene una
//! coma antes del cierre, o usa comillas simples. La respuesta habitual es
//! **repetir la llamada** al modelo: eso cuesta tokens, no es determinista y
//! puede fallar igual otra vez.
//!
//! La alternativa —y la que se ha trasplantado aquí— es **arreglar el texto
//! localmente**, en microsegundos, y **dejar constancia de lo que se
//! reparó** (`reparaciones`), de forma que el resto del daemon puede
//! auditar por qué un contrato ha cambiado de forma respecto a lo que pidió
//! el modelo.
//!
//! ORIGEN: `mtj5576-tech/TRS`, `crates/trs-ir/src/sap.rs`
//! (Schema-Aligned Parsing). Licencia MIT (ver `docs/ACP_VENDOR_LICENSE.md`).
//! La cadena de cinco transformaciones y el registro de reparaciones se
//! han trasplantado; la tabla de alias se ha adaptado al vocabulario del
//! daemon (ver `alias_por_defecto`).
//!
//! CONVENCIONES DEL DAEMON: nombres y documentación en español, sin
//! `panic!` en la biblioteca (todo devuelve `Result` u `Option`), y test
//! propio en el fichero.

/// Una reparación aplicada sobre el texto de entrada.
///
/// El texto es una descripción legible de la transformación (en el
/// upstream era en inglés; aquí se escribe en español porque los logs del
/// daemon se leen en español).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reparacion {
    /// Identificador corto y estable de la transformación aplicada.
    pub id: &'static str,
    /// Detalle legible de qué se cambió exactamente.
    pub detalle: String,
}

/// Resultado de una reparación: el texto ya limpio y lo que se tocó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReparacionJson {
    /// El JSON reparado, listo para parsear.
    pub limpio: String,
    /// La lista de reparaciones aplicadas, en orden.
    pub reparaciones: Vec<Reparacion>,
}

/// Error de la reparación: el texto de entrada no se pudo convertir en JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorReparacion {
    /// El texto no contenía ningún objeto JSON ni siquiera mal formado.
    SinJson {
        /// Motivo concreto, sin datos del prompt.
        detalle: String,
    },
    /// Se encontró un objeto JSON pero sigue sin estar balanceado.
    JsonInvalido {
        /// Motivo concreto.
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
/// Se ha adaptation de la tabla del upstream, que era especifica de TRS
/// (`agency_level`, `crate_kind`, idiomas). Aqui el vocabulario es el
/// del daemon: la severidad del gate, el modo de ejecucion y el modo de
/// delegacion.
///
/// El valor canonico es el **primero** de la lista de alias.
pub fn alias_por_defecto() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        ("severidad", &["alta", "high", "critica", "critical"]),
        ("modo", &["auto", "automatico", "automatic"]),
        ("permiso", &["concedido", "granted", "allow"]),
    ]
}

/// Repara la salida JSON de un modelo con la tabla de alias por defecto.
///
/// Devuelve el JSON limpio y la lista de reparaciones aplicadas. Si el
/// texto no tiene forma de JSON, devuelve `ErrorReparacion`.
pub fn reparar_json_de_ia(raw: &str) -> Result<ReparacionJson, ErrorReparacion> {
    let alias = alias_por_defecto();
    let tabla: Vec<(&str, &str)> = alias
        .iter()
        .flat_map(|(campo, valores)| valores.iter().map(move |v| (*campo, *v)))
        .collect();
    reparar_json_de_ia_con_alias(raw, &tabla)
}

/// Repara la salida JSON de un modelo normalizando además los alias.
///
/// `alias` es una lista de pares `(campo, valor)`: cuando el JSON
/// contiene `"campo": "valor"`, el valor se sustituye por el valor
/// canónico del campo, que es el primer alias del `campo` en la tabla
/// original. Aquí la tabla viene ya aplanada (`campo, valor`), que es la
/// forma en que la usan los gates.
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

/// Extrae el payload JSON: primero del fence de Markdown, si no, del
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

/// Comprueba que el texto tenga forma de objeto o lista JSON.
///
/// Es la distincion entre "no hay JSON" (error de entrada) y "hay JSON
/// pero esta roto" (error de contenido): un texto de prosa sin llaves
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

/// Convierte las cadenas entre comillas simples en comillas dobles.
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

/// Normaliza los valores de los campos que tienen alias.
///
/// Se hace de forma textual (sin parsear el JSON entero): se busca el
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
        // Se esta en una cadena: se busca si es una CLAVE (la sigue un ':')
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
        // Mirar el valor que sigue a la clave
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

/// Comprueba que las llaves y los corchetes del texto estén balanceados.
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
    // Balanceado = ninguna cadena abierta y ninguna llave sin cerrar.
    !in_string && pila.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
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

    #[test]
    fn la_comma_final_se_quita_y_queda_constancia() {
        let crudo = "{\"a\": 1,}";
        let r = reparar_json_de_ia(crudo).expect("la coma final se puede reparar");
        assert_eq!(r.limpio, "{\"a\": 1}");
        assert!(
            r.reparaciones.iter().any(|x| x.id == "comas_finales"),
            "la coma final tiene que quedar registrada"
        );
    }

    #[test]
    fn el_comentario_jsonc_no_toca_el_contenido_de_una_cadena() {
        let crudo = "{\"a\": \"http://x//y\"} // fuera";
        let r = reparar_json_de_ia(crudo).expect("el comentario se puede quitar");
        assert!(
            r.limpio.contains("http://x//y"),
            "la // dentro de la cadena es contenido, no un comentario: {}",
            r.limpio
        );
    }

    #[test]
    fn el_alias_se_normaliza_al_valor_canonico() {
        let crudo = "{\"severidad\": \"high\"}";
        let r = reparar_json_de_ia(crudo).expect("el alias se puede normalizar");
        assert_eq!(r.limpio, "{\"severidad\": \"alta\"}");
        assert!(
            r.reparaciones.iter().any(|x| x.id == "alias"),
            "la normalizacion de alias tiene que quedar registrada"
        );
    }

    #[test]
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

    #[test]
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
