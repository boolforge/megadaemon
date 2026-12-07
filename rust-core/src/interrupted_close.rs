// ! MegaDaemon v13.4 — Closing of what was left in flight and spendable balance.
//!
// ! What it brings: two rules of a server that boots.
//!
// ! 1. **What a previous process left in flight is closed, it is not billed.** After
// !    a crash or a kill, there are half-finished requests whose consumption is
// !    **unknown**. Closing them with an error (500) and **without charging anything** is
// !    preferable to pretending they have not happened: the cost is declared unknown.
// ! 2. **The spendable balance is the credit that has not expired minus the debt.**
// !    It can be negative: the debt is real and you can see it.
//!
//! De donde sale (puerto): `reseller-rs/reseller`, `src/db.rs`
//! (`close_interrupted_requests`, `balance`). El upstream lo hace en SQL; aqui
// ! **the pure part** is carried (which rows are closed and how the balance is calculated)
// ! so that the planner can use it on their journal.
//!
//! Donde se usa en el daemon: `crate::task_scheduler` (cerrar las tareas que
//! quedaron en vuelo al arrancar) y `crate::quota_guard` (el saldo gastable).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; los
// ! Identifiers are in English and the doc comments are in Spanish.

use crate::lotes_credito::Lot;

// / State with which an interrupted request is closed.
pub const INTERRUPTED_STATUS: u16 = 500;

// / Reason for closing an interrupted request.
pub const INTERRUPTED_ERROR: &str = "interrupted by server restart";

// / A request (or task) from the journal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestRow {
    /// Identificador de la peticion.
    pub id: String,
    // / Is it finished?
    pub finished: bool,
    // / Status code.
    pub status: u16,
    // / Reason for the error, if any.
    pub error: Option<String>,
    // / Has your consumption been accounted for? If consumption is unknown, **no**.
    pub billed: bool,
}

// / Closes requests that a previous process left in flight.
///
// / Returns how many have been closed. Those that were already finished are not touched.
// / What is closed is marked as failed and **is not billed**: the consumption is
// / unknown and not invented.
///
// / The call goes **before** accepting work: if not, the closure can step on a
// / live request of this same process.
pub fn close_interrupted(rows: &mut [RequestRow]) -> u64 {
    let mut closed = 0u64;
    for row in rows.iter_mut() {
        if row.finished {
            continue;
        }
        row.finished = true;
        row.status = INTERRUPTED_STATUS;
        row.error = Some(INTERRUPTED_ERROR.to_string());
        // The consumption of an interrupted request is unknown: it is not charged.
        row.billed = false;
        closed += 1;
    }
    closed
}

// / Spendable balance in micro-units: the credit that has not expired minus the
// / outstanding debt. It can be negative (the debt is real).
# [must_use]
pub fn spendable_balance(lots: &[Lot], debt_micro: i64, now: i64) -> i64 {
    let credit: i64 = lots
        .iter()
        .filter(|lot| lot.remaining_micro > 0)
        .filter(|lot| lot.expires_at.is_none_or(|expires| expires > now))
        .map(|lot| lot.remaining_micro)
        .sum();
    credit - debt_micro
}

# [cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, finished: bool, billed: bool) -> RequestRow {
        RequestRow {
            id: id.to_string(),
            finished,
            status: 200,
            error: None,
            billed,
        }
    }

    # [test]
    fn only_the_unfinished_rows_are_closed() {
        let mut rows = vec![
            row("a", false, false),
            row("b", true, true),
            row("c", false, false),
        ];
        let closed = close_interrupted(&mut rows);
        assert_eq!(closed, 2);
        assert!(rows[0].finished);
        assert!(rows[2].finished);
        assert!(
            rows[1].finished,
            "la que ya estaba terminada se queda como estaba"
        );
        assert_eq!(rows[1].status, 200, "no se toca una peticion ya terminada");
    }

    # [test]
    fn an_interrupted_row_is_closed_as_failed_and_is_not_billed() {
        let mut rows = vec![row("a", false, true)];
        close_interrupted(&mut rows);
        assert_eq!(rows[0].status, INTERRUPTED_STATUS);
        assert_eq!(rows[0].error.as_deref(), Some(INTERRUPTED_ERROR));
        assert!(
            !rows[0].billed,
            "el consumo de una peticion interrumpida se desconoce: no se cobra"
        );
    }

    # [test]
    fn the_balance_counts_only_the_credit_that_has_not_expired() {
        let lots = vec![
            Lot {
                id: "good".to_string(),
                remaining_micro: 1000,
                expires_at: Some(500),
                created_at: 1,
            },
            Lot {
                id: "expired".to_string(),
                remaining_micro: 900,
                expires_at: Some(40),
                created_at: 1,
            },
            Lot {
                id: "never".to_string(),
                remaining_micro: 300,
                expires_at: None,
                created_at: 1,
            },
        ];
        assert_eq!(spendable_balance(&lots, 0, 50), 1300);
        assert_eq!(spendable_balance(&lots, 1500, 50), -200);
    }
}
