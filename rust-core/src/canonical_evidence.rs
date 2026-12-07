// ! Canonical JSON and SHA-256 fingerprint for daemon evidence.
//!
// ! SOURCE (direct port): goldrusher9009-sketch/PickAxe,
// ! crates/evidence/src/canonical.rs, canonical_json and sha256_hex functions.
// ! Upstream license: MIT (LICENSE file in the root of the repo).
// ! Declared target module: rust-core/src/board.rs.
//!
// ! The idea being carried: the evidence that enters the board has to be
// ! COMPARABLE byte by byte. If two agents signed the same fact with the
// ! keys in different order, deduplication would not see them as equal. The JSON
// ! canonical (keys ordered by UTF-16 units, without spaces) plus the
// ! SHA-256 fingerprint give a stable identity of the evidence.
//!
// ! Daemon conventions: names and documentation in Spanish, without panics,
// ! and with unit testing.

use ring::digest;
use serde_json::Value;

// / Maximum depth: below null is written so that a document
// /hostile does not drain the battery.
const PROFUNDIDAD_MAXIMA: usize = 64;

// / canonical JSON of the value: keys ordered by UTF-16 units and without
// / insignificant spaces.
pub fn json_canonico(valor: &Value) -> String {
    let mut salida = String::new();
    escribe_valor(&mut salida, valor, 0);
    salida
}

// / SHA-256 fingerprint in lowercase hexadecimal.
pub fn huella_sha256(bytes: &[u8]) -> String {
    let resumen = digest::digest(&digest::SHA256, bytes);
    let mut hex = String::with_capacity(resumen.as_ref().len() * 2);
    for byte in resumen.as_ref() {
        hex.push_str(&format!("{:02x}", byte));
    }
    hex
}

// / SHA-256 fingerprint of the canonical JSON of a value: the identity of the evidence.
pub fn huella_de_evidencia(valor: &Value) -> String {
    huella_sha256(json_canonico(valor).as_bytes())
}

fn escribe_valor(salida: &mut String, valor: &Value, profundidad: usize) {
    if profundidad > PROFUNDIDAD_MAXIMA {
        salida.push_str("null");
        return;
    }
    match valor {
        Value::Null => salida.push_str("null"),
        Value::Bool(b) => salida.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => salida.push_str(&n.to_string()),
        Value::String(s) => {
            // serde_json escapes the minimum: quote, slash and controls.
            if let Ok(texto) = serde_json::to_string(s) {
                salida.push_str(&texto);
            } else {
                salida.push_str("\"\"");
            }
        }
        Value::Array(items) => {
            salida.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    salida.push(',');
                }
                escribe_valor(salida, item, profundidad + 1);
            }
            salida.push(']');
        }
        Value::Object(mapa) => {
            let mut claves: Vec<&String> = mapa.keys().collect();
            claves.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            salida.push('{');
            for (i, clave) in claves.iter().enumerate() {
                if i > 0 {
                    salida.push(',');
                }
                if let Ok(texto) = serde_json::to_string(clave.as_str()) {
                    salida.push_str(&texto);
                }
                salida.push(':');
                if let Some(hijo) = mapa.get(*clave) {
                    escribe_valor(salida, hijo, profundidad + 1);
                }
            }
            salida.push('}');
        }
    }
}

# [cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    # [test]
    fn ordena_claves_y_quita_espacios() {
        let v = json!({"b": [1, {"z": null, "a": true}], "a": "x\ny"});
        assert_eq!(
            json_canonico(&v),
            r#"{"a":"x\ny","b":[1,{"a":true,"z":null}]}"#
        );
    }

    # [test]
    fn ordena_por_utf16_y_no_por_utf8() {
        let v = json!({"\u{1F600}": 1, "\u{FB01}": 2});
        assert_eq!(json_canonico(&v), "{\"\u{1F600}\":1,\"\u{FB01}\":2}");
    }

    # [test]
    fn la_profundidad_esta_acotada() {
        let mut v = json!(0);
        for _ in 0..200 {
            v = json!([v]);
        }
        let s = json_canonico(&v);
        assert!(s.contains("null"));
    }

    # [test]
    fn la_huella_sha256_es_la_conocida() {
        assert_eq!(
            huella_sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    # [test]
    fn dos_evidencias_con_las_claves_en_otro_orden_tienen_la_misma_huella() {
        let a = json!({"a": 1, "b": 2});
        let b = json!({"b": 2, "a": 1});
        assert_eq!(huella_de_evidencia(&a), huella_de_evidencia(&b));
    }
}
