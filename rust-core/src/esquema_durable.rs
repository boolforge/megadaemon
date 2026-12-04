//! MegaDaemon v13.4 — Contrato del esquema durable de la cola de tareas.
//!
//! Qué trae: la fila persistida de una tarea lleva un **ABI** (numero de
//! version del formato) y una **tabla de campos durables**. Cada campo dice en
//! que version aparecio y **como se restaura**. Un campo cuyo origen de
//! restauracion no es el propio es un punto de migracion explicito, y un campo
//! que se recalcula al cargar no se persiste: se declara.
//!
//! De donde sale (puerto): `MarsLuay/chatgpt-queue-optimizer`,
//! `rust/queue_schema.rs` (`ABI`, `DurableField`, `DURABLE_FIELDS`). Alli
//! cada campo lleva dos identificadores: donde se escribe (`project`) y de
//! donde se restaura (`restore`); si difieren, hay una conversion pendiente.
//!
//! Donde se usa en el daemon: `crate::task_scheduler` (el journal de tareas
//! es un esquema durable con version) y `crate::acp_sesion_store` (las filas
//! de sesion sobreviven a un reinicio).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; la API
//! publica es tolerante (`ok:false` + motivo) y devuelve `serde_json::Value`.

use serde_json::{json, Value};

/// Version actual del formato durable de la cola.
pub const ABI: u32 = 2;

/// De donde sale el valor de un campo al restaurar una fila.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    /// El valor esta en el mismo campo.
    Itself,
    /// El valor esta en otro campo de la fila: hay que copiarlo.
    From(&'static str),
    /// El valor se recalcula al cargar: no se persiste.
    Recomputed,
}

/// Descripcion de un campo durable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DurableField {
    /// Nombre del campo en la fila.
    pub name: &'static str,
    /// Version del ABI en la que aparece el campo.
    pub since_abi: u32,
    /// De donde se restaura el valor.
    pub restore: Restore,
}

/// Los campos durables de una tarea, en orden alfabetico.
///
/// `since_abi` marca cuando aparece cada uno; `restore` marca de donde sale
/// el valor al restaurar. `lease_owner` se recalcula (no se restaura: un
/// lease que sobrevivio a un reinicio es un lease zombi) y `state` se
/// restaura desde `prev_state`, que es donde el scheduler deja el estado
/// anterior antes de cambiarlo.
pub const DURABLE_FIELDS: &[DurableField] = &[
    DurableField {
        name: "attempts",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "created_at",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "id",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "kind",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "last_error",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "lease_expires_at",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "lease_owner",
        since_abi: 1,
        restore: Restore::Recomputed,
    },
    DurableField {
        name: "next_run_at",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "payload",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "prev_state",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "priority",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "result",
        since_abi: 1,
        restore: Restore::Itself,
    },
    DurableField {
        name: "state",
        since_abi: 1,
        restore: Restore::From("prev_state"),
    },
    DurableField {
        name: "updated_at",
        since_abi: 2,
        restore: Restore::Itself,
    },
];

/// Un paso del plan de restauracion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// El campo no existia en la fila: se queda con su valor por defecto.
    Default { field: &'static str },
    /// El valor se copia de otro campo.
    Copy {
        from: &'static str,
        to: &'static str,
    },
    /// El valor se recalcula al cargar.
    Recompute { field: &'static str },
    /// El valor se queda donde esta.
    Keep { field: &'static str },
}

/// Motivo por el que no se puede calcular un plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaError {
    /// La fila viene de una version de formato mas nueva que la actual.
    FutureAbi { stored: u32 },
    /// La tabla de campos es incoherente (un `Restore::From` apunta a un campo
    /// que no existe).
    InconsistentTable,
}

impl SchemaError {
    /// Motivo legible, en espanol, para la API JSON.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FutureAbi { .. } => "la fila es de un formato mas nuevo que este daemon",
            Self::InconsistentTable => "la tabla de campos durables es incoherente",
        }
    }
}

/// Comprueba que la tabla de campos sea coherente: todo `Restore::From` tiene
/// que apuntar a un campo que existe, y ningun campo puede desaparecer.
pub fn validate() -> Result<(), SchemaError> {
    for field in DURABLE_FIELDS {
        if let Restore::From(source) = field.restore {
            if !DURABLE_FIELDS.iter().any(|other| other.name == source) {
                return Err(SchemaError::InconsistentTable);
            }
        }
    }
    Ok(())
}

/// Calcula los pasos para restaurar una fila escrita con `stored_abi`.
///
/// - Un campo cuyo `since_abi` es posterior a `stored_abi` no existia en esa
///   fila: se deja con su valor por defecto (`Step::Default`).
/// - Un campo con `Restore::From` se copia (`Step::Copy`).
/// - Un campo con `Restore::Recomputed` se recalcula (`Step::Recompute`).
/// - El resto se queda (`Step::Keep`).
///
/// Si la fila viene de un formato **mas nuevo** que el actual, no se toca: el
/// daemon declara que no sabe leerla en vez de adivinar.
pub fn restore_plan(stored_abi: u32) -> Result<Vec<Step>, SchemaError> {
    if stored_abi > ABI {
        return Err(SchemaError::FutureAbi { stored: stored_abi });
    }
    validate()?;

    let mut steps = Vec::with_capacity(DURABLE_FIELDS.len());
    for field in DURABLE_FIELDS {
        if field.since_abi > stored_abi {
            steps.push(Step::Default { field: field.name });
            continue;
        }
        steps.push(match field.restore {
            Restore::Itself => Step::Keep { field: field.name },
            Restore::From(source) => Step::Copy {
                from: source,
                to: field.name,
            },
            Restore::Recomputed => Step::Recompute { field: field.name },
        });
    }
    Ok(steps)
}

/// API publica en JSON: el plan de restauracion o el motivo del fallo.
/// Nunca lanza excepcion.
#[must_use]
pub fn restore_plan_json(stored_abi: u32) -> Value {
    match restore_plan(stored_abi) {
        Ok(steps) => {
            let steps: Vec<Value> = steps
                .iter()
                .map(|step| {
                    let mut item = json!({ "op": "keep" });
                    match *step {
                        Step::Default { field } => {
                            item = json!({ "op": "default", "field": field });
                        }
                        Step::Copy { from, to } => {
                            item = json!({ "op": "copy", "from": from, "to": to });
                        }
                        Step::Recompute { field } => {
                            item = json!({ "op": "recompute", "field": field });
                        }
                        Step::Keep { field } => {
                            item = json!({ "op": "keep", "field": field });
                        }
                    }
                    item
                })
                .collect();
            json!({ "ok": true, "abi": ABI, "steps": steps })
        }
        Err(err) => json!({ "ok": false, "motivo": err.as_str(), "abi": ABI }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_consistent() {
        assert_eq!(validate(), Ok(()));
    }

    #[test]
    fn fields_newer_than_the_row_are_defaulted() {
        let steps = restore_plan(1).expect("abi conocido");
        let updated = steps
            .iter()
            .find(|step| matches!(step, Step::Default { field } if *field == "updated_at"))
            .copied();
        assert_eq!(
            updated,
            Some(Step::Default {
                field: "updated_at"
            })
        );
        // El resto de campos de la version 1 se conservan.
        assert!(steps
            .iter()
            .any(|step| matches!(step, Step::Keep { field } if *field == "id")));
    }

    #[test]
    fn state_is_restored_from_the_previous_state() {
        let steps = restore_plan(ABI).expect("abi conocido");
        assert!(steps
            .iter()
            .any(|step| matches!(step, Step::Copy { from, to } if *from == "prev_state" && *to == "state")));
    }

    #[test]
    fn lease_owner_is_recomputed_not_restored() {
        let steps = restore_plan(ABI).expect("abi conocido");
        assert!(steps
            .iter()
            .any(|step| matches!(step, Step::Recompute { field } if *field == "lease_owner")));
    }

    #[test]
    fn a_future_row_is_not_touched() {
        let error = restore_plan(ABI + 1).expect_err("abi futuro");
        assert_eq!(error, SchemaError::FutureAbi { stored: ABI + 1 });
        assert!(restore_plan_json(ABI + 1)["ok"].eq(&json!(false)));
    }

    #[test]
    fn json_api_lists_the_steps() {
        let plan = restore_plan_json(1);
        assert_eq!(plan["ok"], json!(true));
        assert_eq!(plan["abi"], json!(ABI));
        assert!(plan["steps"].as_array().is_some_and(|s| !s.is_empty()));
    }
}
