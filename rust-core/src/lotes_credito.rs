//! MegaDaemon v13.4 — Reparto del credito por lotes: que se consume primero.
//!
//! Qué trae: la regla de gasto de un credito que caduca. El credito no es un
//! numero suelto sino un conjunto de LOTES, cada uno con su caducidad (o sin
//! ella). Cada gasto consume **primero el lote que caduca antes**; los lotes sin
//! caducidad se gastan los ultimos, y lo que no alcanza se convierte en DEUDA
//! de la cuenta, que se saldara con el credito siguiente.
//!
//! De donde sale (puerto): `reseller-rs/reseller`, `src/billing.rs`
//! (`Lot`, `credit_lot`, `debit`). El upstream lo hace en SQL (`ORDER BY
//! expires_at IS NULL, expires_at, created_at, id`); aqui se porta **la parte
//! pura**: el plan de reparto, sin base de datos, para que el modulo de
//! delegacion pueda decidir de donde saca el presupuesto antes de gastarlo.
//!
//! Donde se usa en el daemon: `crate::delegate` (el motor de delegacion
//! reparte el presupuesto por lotes) y `crate::quota_guard` (la deuda se
//! declara, no se esconde).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; la API
//! publica es tolerante (`ok:false` + motivo) y devuelve `serde_json::Value`.

use serde_json::{json, Value};

/// Un lote de credito.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lot {
    /// Identificador del lote.
    pub id: String,
    /// Micro-unidades que quedan en el lote.
    pub remaining_micro: i64,
    /// Instante de caducidad (`None` = el lote no caduca).
    pub expires_at: Option<i64>,
    /// Instante de creacion; desempata los lotes con la misma caducidad.
    pub created_at: i64,
}

/// Cuanto se toma de un lote concreto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allocation {
    pub lot_id: String,
    pub micro: i64,
}

/// Plan de gasto: que lotes se tocan y que deuda queda.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebitPlan {
    /// Reparto por lote, en el orden en que se consume.
    pub allocations: Vec<Allocation>,
    /// Micro-unidades efectivamente consumidas.
    pub consumed_micro: i64,
    /// Micro-unidades que no se pudieron cubrir: deuda de la cuenta.
    pub debt_micro: i64,
}

/// Plan de ingreso: primero se salda la deuda, lo que sobra es gastable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreditPlan {
    /// Micro-unidades que se han usado para saldar deuda.
    pub debt_repaid_micro: i64,
    /// Micro-unidades que quedan gastables.
    pub spendable_micro: i64,
}

/// Motivo por el que no se puede calcular un plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// La cantidad es cero o negativa.
    NonPositiveAmount,
    /// Los lotes no se pueden leer desde el JSON.
    MalformedLots,
}

impl PlanError {
    /// Motivo legible, en español, para la API JSON.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NonPositiveAmount => "la cantidad debe ser mayor que cero",
            Self::MalformedLots => "la lista de lotes no se puede leer",
        }
    }
}

/// Un lote sirve si le queda saldo y no ha caducado (`now`).
fn is_usable(lot: &Lot, now: i64) -> bool {
    lot.remaining_micro > 0 && lot.expires_at.is_none_or(|expires| expires > now)
}

/// Calcula como se reparte un gasto entre los lotes.
///
/// Orden de consumo (el del upstream): primero los lotes **que caducan**, por
/// caducidad mas proxima; despues los lotes sin caducidad; a igualdad,
/// por creacion y luego por identificador. Asi el credito que se va a perder es
/// el primero que se gasta.
pub fn plan_debit(lots: &[Lot], amount_micro: i64, now: i64) -> Result<DebitPlan, PlanError> {
    if amount_micro <= 0 {
        return Err(PlanError::NonPositiveAmount);
    }

    let mut usable: Vec<&Lot> = lots.iter().filter(|lot| is_usable(lot, now)).collect();
    usable.sort_by(|a, b| {
        let a_never = a.expires_at.is_none();
        let b_never = b.expires_at.is_none();
        a_never
            .cmp(&b_never)
            .then_with(|| a.expires_at.cmp(&b.expires_at))
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut left = amount_micro;
    let mut allocations: Vec<Allocation> = Vec::new();
    for lot in usable {
        if left <= 0 {
            break;
        }
        let take = left.min(lot.remaining_micro);
        allocations.push(Allocation {
            lot_id: lot.id.clone(),
            micro: take,
        });
        left -= take;
    }

    Ok(DebitPlan {
        allocations,
        consumed_micro: amount_micro - left,
        debt_micro: left,
    })
}

/// Calcula como se reparte un ingreso.
///
/// La deuda se salda **primero**: de la cantidad ingressada, la parte que cubre
/// la deuda pendiente no queda gastable.
pub fn plan_credit(
    amount_micro: i64,
    outstanding_debt_micro: i64,
) -> Result<CreditPlan, PlanError> {
    if amount_micro <= 0 {
        return Err(PlanError::NonPositiveAmount);
    }
    let debt = outstanding_debt_micro.max(0);
    let repaid = amount_micro.min(debt);
    Ok(CreditPlan {
        debt_repaid_micro: repaid,
        spendable_micro: amount_micro - repaid,
    })
}

/// Lee los lotes desde un JSON: `[{"id","remaining_micro","expires_at","created_at"}]`.
///
/// Tolera `expires_at` ausente (lote sin caducidad) y campos que no son
/// numero (se consideran 0). Si la lista no es una lista de objetos, devuelve
/// error en vez de una lista vacia.
pub fn lots_from_value(value: &Value) -> Result<Vec<Lot>, PlanError> {
    let items = value.as_array().ok_or(PlanError::MalformedLots)?;
    let mut lots = Vec::with_capacity(items.len());
    for item in items {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .ok_or(PlanError::MalformedLots)?
            .to_string();
        let remaining_micro = item
            .get("remaining_micro")
            .and_then(Value::as_i64)
            .ok_or(PlanError::MalformedLots)?;
        let expires_at = item.get("expires_at").and_then(Value::as_i64);
        let created_at = item.get("created_at").and_then(Value::as_i64).unwrap_or(0);
        lots.push(Lot {
            id,
            remaining_micro,
            expires_at,
            created_at,
        });
    }
    Ok(lots)
}

/// API publica en JSON: calcula el plan de gasto y devuelve el motivo del fallo
/// si no se puede. Nunca lanza excepcion.
#[must_use]
pub fn debit_plan_json(lots: &Value, amount_micro: i64, now: i64) -> Value {
    let lots = match lots_from_value(lots) {
        Ok(lots) => lots,
        Err(err) => {
            return json!({ "ok": false, "motivo": err.as_str() });
        }
    };
    match plan_debit(&lots, amount_micro, now) {
        Ok(plan) => {
            let allocations: Vec<Value> = plan
                .allocations
                .iter()
                .map(|allocation| json!({ "lot_id": allocation.lot_id, "micro": allocation.micro }))
                .collect();
            json!({
                "ok": true,
                "allocations": allocations,
                "consumed_micro": plan.consumed_micro,
                "debt_micro": plan.debt_micro,
            })
        }
        Err(err) => json!({ "ok": false, "motivo": err.as_str() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lot(id: &str, remaining: i64, expires_at: Option<i64>, created_at: i64) -> Lot {
        Lot {
            id: id.to_string(),
            remaining_micro: remaining,
            expires_at,
            created_at,
        }
    }

    #[test]
    fn expiring_lots_are_consumed_first() {
        let lots = vec![
            lot("never", 500, None, 1),
            lot("late", 500, Some(200), 1),
            lot("soon", 500, Some(100), 1),
        ];
        let plan = plan_debit(&lots, 1000, 50).expect("cantidad valida");
        let ids: Vec<&str> = plan.allocations.iter().map(|a| a.lot_id.as_str()).collect();
        assert_eq!(ids, vec!["soon", "late"]);
        assert_eq!(plan.consumed_micro, 1000);
        assert_eq!(plan.debt_micro, 0);
    }

    #[test]
    fn expired_and_empty_lots_are_skipped() {
        let lots = vec![
            lot("expired", 500, Some(40), 1),
            lot("empty", 0, Some(500), 1),
            lot("good", 500, Some(500), 1),
        ];
        let plan = plan_debit(&lots, 100, 50).expect("cantidad valida");
        assert_eq!(plan.allocations.len(), 1);
        assert_eq!(plan.allocations[0].lot_id, "good");
    }

    #[test]
    fn ties_are_broken_by_creation_then_id() {
        let lots = vec![
            lot("b", 100, Some(500), 1),
            lot("a", 100, Some(500), 1),
            lot("older", 100, Some(500), 0),
        ];
        let plan = plan_debit(&lots, 250, 10).expect("cantidad valida");
        let ids: Vec<&str> = plan.allocations.iter().map(|a| a.lot_id.as_str()).collect();
        assert_eq!(ids, vec!["older", "a", "b"]);
    }

    #[test]
    fn shortfall_becomes_debt() {
        let lots = vec![lot("only", 300, None, 1)];
        let plan = plan_debit(&lots, 1000, 10).expect("cantidad valida");
        assert_eq!(plan.consumed_micro, 300);
        assert_eq!(plan.debt_micro, 700);
    }

    #[test]
    fn non_positive_amount_is_rejected() {
        let lots = vec![lot("only", 300, None, 1)];
        assert_eq!(plan_debit(&lots, 0, 10), Err(PlanError::NonPositiveAmount));
        assert_eq!(plan_debit(&lots, -5, 10), Err(PlanError::NonPositiveAmount));
        assert_eq!(plan_credit(0, 10), Err(PlanError::NonPositiveAmount));
    }

    #[test]
    fn credit_repays_debt_first() {
        let plan = plan_credit(1000, 400).expect("cantidad valida");
        assert_eq!(plan.debt_repaid_micro, 400);
        assert_eq!(plan.spendable_micro, 600);

        let no_debt = plan_credit(1000, 0).expect("cantidad valida");
        assert_eq!(no_debt.debt_repaid_micro, 0);
        assert_eq!(no_debt.spendable_micro, 1000);
    }

    #[test]
    fn json_api_reports_the_reason() {
        let lots = json!([
            { "id": "soon", "remaining_micro": 500, "expires_at": 100, "created_at": 1 },
            { "id": "never", "remaining_micro": 500, "created_at": 1 }
        ]);
        let ok = debit_plan_json(&lots, 600, 50);
        assert_eq!(ok["ok"], json!(true));
        assert_eq!(ok["allocations"][0]["lot_id"], json!("soon"));

        let ko = debit_plan_json(&json!("nope"), 600, 50);
        assert_eq!(ko["ok"], json!(false));
        assert!(ko["motivo"].as_str().is_some_and(|m| !m.is_empty()));

        let zero = debit_plan_json(&lots, 0, 50);
        assert_eq!(zero["ok"], json!(false));
    }
}
