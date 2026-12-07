//! MegaDaemon v13.4 — Cierre de lo que quedo en vuelo y saldo gastable.
//!
//! Qué trae: dos reglas de un servidor que arranca.
//!
//! 1. **Lo que un proceso anterior dejo en vuelo se cierra, no se factura.** Tras
//!    un crash o un kill quedan peticiones a medio hacer cuyo consumo se
//!    **desconoce**. Cerrarlas con error (500) y **sin cobrar nada** es
//!    preferible a fingir que no han pasado: el coste se declara desconocido.
//! 2. **El saldo gastable es el credito que no ha caducado menos la deuda.**
//!    Puede ser negativo: la deuda es real y se ve.
//!
//! De donde sale (puerto): `reseller-rs/reseller`, `src/db.rs`
//! (`close_interrupted_requests`, `balance`). El upstream lo hace en SQL; aqui
//! se porta **la parte pura** (que filas se cierran y como se calcula el saldo)
//! para que el planificador la pueda usar sobre su journal.
//!
//! Donde se usa en el daemon: `crate::task_scheduler` (cerrar las tareas que
//! quedaron en vuelo al arrancar) y `crate::quota_guard` (el saldo gastable).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; los
//! identificadores van en ingles y los doc comments en espanol.

use crate::lotes_credito::Lot;

/// Estado con el que se cierra una peticion interrumpida.
pub const INTERRUPTED_STATUS: u16 = 500;

/// Motivo con el que se cierra una peticion interrumpida.
pub const INTERRUPTED_ERROR: &str = "interrupted by server restart";

/// Una peticion (o tarea) del journal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestRow {
    /// Identificador de la peticion.
    pub id: String,
    /// ¿Esta terminada?
    pub finished: bool,
    /// Codigo de estado.
    pub status: u16,
    /// Motivo del error, si lo hubo.
    pub error: Option<String>,
    /// ¿Se ha contabilizado su consumo? Si el consumo se desconoce, **no**.
    pub billed: bool,
}

/// Cierra las peticiones que un proceso anterior dejo en vuelo.
///
/// Devuelve cuantas se han cerrado. Las que ya estaban terminadas no se tocan.
/// Lo que se cierra se marca como fallida y **no se factura**: el consumo se
/// desconoce y no se inventa.
///
/// La llamada va **antes** de aceptar trabajo: si no, el cierre puede pisar una
/// peticion viva de este mismo proceso.
pub fn close_interrupted(rows: &mut [RequestRow]) -> u64 {
    let mut closed = 0u64;
    for row in rows.iter_mut() {
        if row.finished {
            continue;
        }
        row.finished = true;
        row.status = INTERRUPTED_STATUS;
        row.error = Some(INTERRUPTED_ERROR.to_string());
        // El consumo de una peticion interrumpida es desconocido: no se cobra.
        row.billed = false;
        closed += 1;
    }
    closed
}

/// Saldo gastable en micro-unidades: el credito que no ha caducado menos la
/// deuda pendiente. Puede ser negativo (la deuda es real).
#[must_use]
pub fn spendable_balance(lots: &[Lot], debt_micro: i64, now: i64) -> i64 {
    let credit: i64 = lots
        .iter()
        .filter(|lot| lot.remaining_micro > 0)
        .filter(|lot| lot.expires_at.is_none_or(|expires| expires > now))
        .map(|lot| lot.remaining_micro)
        .sum();
    credit - debt_micro
}

#[cfg(test)]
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

    #[test]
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

    #[test]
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

    #[test]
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
