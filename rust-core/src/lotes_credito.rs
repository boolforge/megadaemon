//! MegaDaemon v13.4 — Credit distribution in batches: which is consumed first.
//!
//! What it brings: the spending rule for a credit that expires. Credit is not a
//! single number but a set of LOTS, each with its expiration date (or without
//! she). Each expense consumes **first the batch that expires first**; the lots without
//! expiration the last ones are spent, and what is not enough becomes DEBT
//! of the account, which will be settled with the following credit.
//!
//! De donde sale (puerto): `reseller-rs/reseller`, `src/billing.rs`
//! (`Lot`, `credit_lot`, `debit`). El upstream lo hace en SQL (`ORDER BY
//! expires_at IS NULL, expires_at, created_at, id`); aqui se porta **la parte
//! pure**: the distribution plan, without database, so that the distribution module
//! delegation can decide where it gets the budget from before spending it.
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
    /// Micro-units left in the lot.
    pub remaining_micro: i64,
    /// Instante de caducidad (`None` = el lote no caduca).
    pub expires_at: Option<i64>,
    /// Moment of creation; unties the lots with the same expiration date.
    pub created_at: i64,
}

/// Cuanto se toma de un lote concreto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allocation {
    pub lot_id: String,
    pub micro: i64,
}

/// Spending plan: what lots are touched and what debt remains.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebitPlan {
    /// Distribution per batch, in the order in which it is consumed.
    pub allocations: Vec<Allocation>,
    /// Micro-unidades efectivamente consumidas.
    pub consumed_micro: i64,
    /// Micro-units that could not be covered: account debt.
    pub debt_micro: i64,
}

/// Income plan: first the debt is paid off, what is left over is spendable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreditPlan {
    /// Micro-units that have been used to pay off debt.
    pub debt_repaid_micro: i64,
    /// Micro-unidades que quedan gastables.
    pub spendable_micro: i64,
}

/// Reason why a plan cannot be calculated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// La cantidad es cero o negativa.
    NonPositiveAmount,
    /// Batches cannot be read from JSON.
    MalformedLots,
}

impl PlanError {
    /// Readable reason, in English, for the JSON API.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NonPositiveAmount => "the amount must be greater than zero",
            Self::MalformedLots => "the list of lots cannot be read",
        }
    }
}

/// Un lote sirve si le queda saldo y no ha caducado (`now`).
fn is_usable(lot: &Lot, now: i64) -> bool {
    lot.remaining_micro > 0 && lot.expires_at.is_none_or(|expires| expires > now)
}

/// Calculate how an expense is distributed between the lots.
///
/// Order of consumption (that of the upstream): first the batches **that expire**, for
/// earliest expiration; then the batches without expiration; equal,
/// by creation and then by identifier. So the credit that is going to be lost is
/// the first to be spent.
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

/// Calculate how income is distributed.
///
/// The debt is settled **first**: of the amount deposited, the part that covers
/// The outstanding debt is not spendable.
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
/// number (0 are considered). If the list is not a list of objects, returns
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

/// API publishes in JSON: calculates spending plan and returns failure reason
/// if you can't. It never throws an exception.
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
