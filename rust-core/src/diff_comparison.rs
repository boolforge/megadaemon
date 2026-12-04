//! MegaDaemon v13.4 — Comparacion diferencial: dos implementaciones, un mismo caso.
//!
//! Qué trae: la pieza que hace un gate de EQUIVALENCIA y no un gate de
//! "compila y ya". Se construye el mismo caso para dos implementaciones (la del
//! daemon y la de referencia), se ejecuta en las dos y se comparan los
//! resultados **campo a campo**, listando cada diferencia con su ruta en vez de
//! quedarse con la primera.
//!
//! De donde sale (puerto): `romaine-life/codexguidance`, `rust/src/compare.rs`
//! (`hex`, `set_readonly`, `run_case`). El upstream monta un caso en disco
//! (ficheros + ficheros de solo lectura + argumentos), lo ejecuta en la
//! implementacion de Rust y en la de Go, y **imprime todas las diferencias**.
//! Ese repo **no tiene LICENSE en la raiz**: no hay cesion de derechos y no hay
//! permiso de copiar, asi que esto es una **reimplementacion** de la idea, no
//! una copia.
//!
//! Donde se usa en el daemon: `crates/gates` (un gate que compara la salida
//! del daemon con la de la referencia) y `rust-core/src/gates.rs`.
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; la API
//! publica es tolerante (`ok:false` + motivo) y devuelve `serde_json::Value`.

use serde_json::{json, Value};

/// Una diferencia entre dos resultados.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// Ruta del campo que difiere (`plan.steps[0].kind`).
    pub path: String,
    /// Valor en la implementacion de referencia.
    pub left: String,
    /// Valor en la implementacion del daemon.
    pub right: String,
}

/// Resultado de un caso ejecutado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseResult {
    /// Identificador del caso.
    pub id: String,
    /// Salida normalizada del caso.
    pub output: String,
}

/// Compara dos resultados JSON y devuelve las diferencias.
///
/// La recursion es por estructura: si los dos son objetos, se comparan campo a
/// campo; si son listas, elemento a elemento. Una lista mas larga que la otra
/// deja los sobrantes como diferencias, no se truncan en silencio.
#[must_use]
pub fn diff_json(left: &Value, right: &Value) -> Vec<Difference> {
    let mut diffs = Vec::new();
    diff_json_at("", left, right, &mut diffs);
    diffs
}

fn diff_json_at(path: &str, left: &Value, right: &Value, diffs: &mut Vec<Difference>) {
    match (left, right) {
        (Value::Object(a), Value::Object(b)) => {
            for (key, value) in a {
                let child = join_path(path, key);
                match b.get(key) {
                    Some(other) => diff_json_at(&child, value, other, diffs),
                    None => diffs.push(Difference {
                        path: child,
                        left: render(value),
                        right: "<ausente>".to_string(),
                    }),
                }
            }
            for key in b.keys() {
                if !a.contains_key(key) {
                    let child = join_path(path, key);
                    diffs.push(Difference {
                        path: child,
                        left: "<ausente>".to_string(),
                        right: render(&b[key]),
                    });
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for (index, value) in a.iter().enumerate() {
                // En la raiz, la ruta de una lista se escribe $[i].
                let child = if path.is_empty() {
                    format!("$[{index}]")
                } else {
                    format!("{path}[{index}]")
                };
                match b.get(index) {
                    Some(other) => diff_json_at(&child, value, other, diffs),
                    None => diffs.push(Difference {
                        path: child,
                        left: render(value),
                        right: "<ausente>".to_string(),
                    }),
                }
            }
            for (index, value) in b.iter().enumerate().skip(a.len()) {
                let child = if path.is_empty() {
                    format!("$[{index}]")
                } else {
                    format!("{path}[{index}]")
                };
                diffs.push(Difference {
                    path: child,
                    left: "<ausente>".to_string(),
                    right: render(value),
                });
            }
        }
        _ => {
            if left != right {
                diffs.push(Difference {
                    path: if path.is_empty() {
                        "$".to_string()
                    } else {
                        path.to_string()
                    },
                    left: render(left),
                    right: render(right),
                });
            }
        }
    }
}

fn join_path(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

fn render(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Compara dos resultados TEXTUALES linea a linea.
///
/// La comparacion es por linea completa: una linea que cambia es una
/// diferencia, y se dice en que numero de linea esta.
#[must_use]
pub fn diff_lines(left: &str, right: &str) -> Vec<Difference> {
    let left_lines: Vec<&str> = left.lines().collect();
    let right_lines: Vec<&str> = right.lines().collect();
    let mut diffs = Vec::new();
    for index in 0..left_lines.len().max(right_lines.len()) {
        let a = left_lines.get(index).copied();
        let b = right_lines.get(index).copied();
        if a != b {
            diffs.push(Difference {
                path: format!("linea {}", index + 1),
                left: a.unwrap_or("<ausente>").to_string(),
                right: b.unwrap_or("<ausente>").to_string(),
            });
        }
    }
    diffs
}

/// Compara dos conjuntos de casos por identificador.
///
/// Un caso que solo existe en un lado es una diferencia (no se ignora): un caso
/// que se ejecuta en la referencia y no en el daemon es un fallo, no un detalle.
#[must_use]
pub fn compare_cases(left: &[CaseResult], right: &[CaseResult]) -> Vec<Difference> {
    let mut diffs = Vec::new();
    for case in left {
        match right.iter().find(|other| other.id == case.id) {
            Some(other) => {
                diffs.extend(diff_lines(&case.output, &other.output));
            }
            None => diffs.push(Difference {
                path: format!("caso {}", case.id),
                left: case.output.clone(),
                right: "<caso ausente>".to_string(),
            }),
        }
    }
    for case in right {
        if !left.iter().any(|other| other.id == case.id) {
            diffs.push(Difference {
                path: format!("caso {}", case.id),
                left: "<caso ausente>".to_string(),
                right: case.output.clone(),
            });
        }
    }
    diffs
}

/// API publica en JSON: las diferencias y si la comparacion pasa o no.
///
/// Pasa cuando no hay ninguna diferencia: el gate es fail-closed.
#[must_use]
pub fn comparison_json(differences: &[Difference]) -> Value {
    let items: Vec<Value> = differences
        .iter()
        .map(|difference| {
            json!({
                "path": difference.path,
                "left": difference.left,
                "right": difference.right,
            })
        })
        .collect();
    json!({
        "ok": differences.is_empty(),
        "count": differences.len(),
        "differences": items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_results_have_no_differences() {
        let left = json!({ "plan": { "steps": [1, 2] } });
        let right = json!({ "plan": { "steps": [1, 2] } });
        assert!(diff_json(&left, &right).is_empty());
        assert_eq!(comparison_json(&[])["ok"], json!(true));
    }

    #[test]
    fn a_changed_value_is_reported_with_its_path() {
        let left = json!({ "plan": { "steps": [ { "kind": "a" } ] } });
        let right = json!({ "plan": { "steps": [ { "kind": "b" } ] } });
        let diffs = diff_json(&left, &right);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].path, "plan.steps[0].kind");
        assert_eq!(diffs[0].left, "a");
        assert_eq!(diffs[0].right, "b");
        assert_eq!(comparison_json(&diffs)["ok"], json!(false));
    }

    #[test]
    fn a_missing_field_is_a_difference_and_not_a_silence() {
        let left = json!({ "a": 1, "b": 2 });
        let right = json!({ "a": 1 });
        let diffs = diff_json(&left, &right);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].path, "b");
        assert_eq!(diffs[0].right, "<ausente>");
    }

    #[test]
    fn a_longer_list_leaves_the_extra_items_visible() {
        let left = json!([1, 2]);
        let right = json!([1]);
        let diffs = diff_json(&left, &right);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].path, "$[1]");
    }

    #[test]
    fn the_line_comparison_says_which_line_changed() {
        let diffs = diff_lines("uno\ndos\ntres", "uno\nDOs\ntres");
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].path, "linea 2");
        assert_eq!(diffs[0].right, "DOs");
    }

    #[test]
    fn a_case_that_only_runs_on_one_side_is_a_difference() {
        let left = vec![CaseResult {
            id: "c1".to_string(),
            output: "ok".to_string(),
        }];
        let right = vec![
            CaseResult {
                id: "c1".to_string(),
                output: "ok".to_string(),
            },
            CaseResult {
                id: "c2".to_string(),
                output: "ok".to_string(),
            },
        ];
        let diffs = compare_cases(&left, &right);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].path, "caso c2");
        assert_eq!(diffs[0].left, "<caso ausente>");
    }
}
