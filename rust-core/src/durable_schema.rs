// ! MegaDaemon v13.4 — Task Queue Durable Schema Contract.
//!
// ! What it brings: the persisted queue of a task carries an **ABI** (number of
// ! format version) and a **durable field table**. Each field says in
// ! What version appeared and **how to restore it**. A field whose origin
// ! restoration is not its own, it is an explicit migration point, and a field
// ! which is recalculated upon loading is not persisted: it is declared.
//!
//! De donde sale (puerto): `MarsLuay/chatgpt-queue-optimizer`,
//! `rust/queue_schema.rs` (`ABI`, `DurableField`, `DURABLE_FIELDS`). Alli
//! cada campo lleva dos identificadores: donde se escribe (`project`) y de
//! donde se restaura (`restore`); si difieren, hay una conversion pendiente.
//!
//! Donde se usa en el daemon: `crate::task_scheduler` (el journal de tareas
//! es un esquema durable con version) y `crate::acp_session_store` (las filas
// ! session survive a reboot).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; la API
//! publica es tolerante (`ok:false` + motivo) y devuelve `serde_json::Value`.

use serde_json::{json, Value};

// / Current version of the durable queue format.
pub const ABI: u32 = 2;

// / Where the value of a field comes from when restoring a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    // / The value is in the same field.
    Itself,
    // / The value is in another field of the row: it must be copied.
    From(&'static str),
    // /The value is recalculated on load: it is not persisted.
    Recomputed,
}

// / Description of a durable field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DurableField {
    // / Name of the field in the row.
    pub name: &'static str,
    // / Version of the ABI in which the field appears.
    pub since_abi: u32,
    // / From where the value is restored.
    pub restore: Restore,
}

// / The durable fields of a task, in alphabetical order.
///
/// `since_abi` marca cuando aparece cada uno; `restore` marca de donde sale
/// el valor al restaurar. `lease_owner` se recalcula (no se restaura: un
/// lease que sobrevivio a un reinicio es un lease zombi) y `state` se
/// restaura desde `prev_state`, que es donde el scheduler deja el estado
// /previous before changing it.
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

// / One step of the restoration plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    // / The field did not exist in the row: it remains with its default value.
    Default { field: &'static str },
    // /The value is copied from another field.
    Copy {
        from: &'static str,
        to: &'static str,
    },
    // /The value is recalculated upon loading.
    Recompute { field: &'static str },
    // / The value stays where it is.
    Keep { field: &'static str },
}

// / Reason why a plan cannot be calculated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaError {
    // / The row comes from a newer format version than the current one.
    FutureAbi { stored: u32 },
    /// La tabla de campos es incoherente (un `Restore::From` apunta a un campo
    // / which does not exist).
    InconsistentTable,
}

impl SchemaError {
    // / Readable reason, in English, for the JSON API.
    # [must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FutureAbi { .. } => "the row has a newer format than this daemon",
            Self::InconsistentTable => "the durable fields table is inconsistent",
        }
    }
}

/// Comprueba que la tabla de campos sea coherente: todo `Restore::From` tiene
// / must point to a field that exists, and no field can disappear.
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
// / If the row comes from a **newer** format than the current one, it is not touched: the
// / daemon declares that it does not know how to read it instead of guessing.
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

// / API publishes in JSON: the restore plan or the reason for the failure.
// / Never throws exception.
# [must_use]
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

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn table_is_consistent() {
        assert_eq!(validate(), Ok(()));
    }

    # [test]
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
        // The rest of the fields from version 1 are preserved.
        assert!(steps
            .iter()
            .any(|step| matches!(step, Step::Keep { field } if *field == "id")));
    }

    # [test]
    fn state_is_restored_from_the_previous_state() {
        let steps = restore_plan(ABI).expect("abi conocido");
        assert!(steps
            .iter()
            .any(|step| matches!(step, Step::Copy { from, to } if *from == "prev_state" && *to == "state")));
    }

    # [test]
    fn lease_owner_is_recomputed_not_restored() {
        let steps = restore_plan(ABI).expect("abi conocido");
        assert!(steps
            .iter()
            .any(|step| matches!(step, Step::Recompute { field } if *field == "lease_owner")));
    }

    # [test]
    fn a_future_row_is_not_touched() {
        let error = restore_plan(ABI + 1).expect_err("abi futuro");
        assert_eq!(error, SchemaError::FutureAbi { stored: ABI + 1 });
        assert!(restore_plan_json(ABI + 1)["ok"].eq(&json!(false)));
    }

    # [test]
    fn json_api_lists_the_steps() {
        let plan = restore_plan_json(1);
        assert_eq!(plan["ok"], json!(true));
        assert_eq!(plan["abi"], json!(ABI));
        assert!(plan["steps"].as_array().is_some_and(|s| !s.is_empty()));
    }
}
