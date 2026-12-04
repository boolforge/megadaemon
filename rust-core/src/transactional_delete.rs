//! Transactional delete: a destructive operation only commits if, at the moment
//! of confirmation, the row is still the one that was asked to be deleted.
//!
//! ORIGIN (reverse-engineering campaign, band 3):
//! `agent-of-empires/agent-of-empires`, `src/session/deletion.rs` —
//! `PurgeTransaction`, `CommittedPurge`, `CompletionGate`, `reserve`.
//! DESTINATION: `rust-core/src/subagentes.rs`.
//!
//! THE IDEA (what is transplanted): before deleting, the daemon RESERVES the
//! row with a generation. When it confirms, a COMPLETION GATE looks at the
//! stored row again and decides:
//!
//! * `Proceed`: the row is the same one that was asked for -> it is deleted;
//! * `Gone`: the row no longer exists -> there is nothing to do;
//! * `Restored`: the row was restored (it was in the trash and no longer is)
//!   -> the restoration is RESPECTED, it is not deleted;
//! * `Superseded`: the row changed shape, or its trash cycle changed, or the
//!   reservation is no longer ours -> it is not touched.
//!
//! If the gate is not `Proceed`, the reservation is released (so somebody
//! else can try) and NOTHING is deleted.
//!
//! Why it matters: the daemon deletes sessions, artefacts and subagent work.
//! Without this gate a delete can race with a row that somebody else just
//! restored, and the user's work disappears.
//!
//! THIS MODULE DOES NOT EDIT `subagentes.rs`: it is a piece of its own; the
//! shared module calls it.

/// Outcome of the completion gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// The row is the same one that was asked for: the delete may proceed.
    Proceed,
    /// The row is gone: there is nothing to delete.
    Gone,
    /// The row was restored: the restoration is respected.
    Restored,
    /// The row changed, or the reservation is no longer ours: it is not touched.
    Superseded,
}

/// The row as it is stored right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRow {
    /// Identifier of the row.
    pub id: String,
    /// Generation the operation was reserved with.
    pub generation: u64,
    /// Whether the row is in the trash.
    pub in_trash: bool,
    /// Whether the row has structure (a tree) that the delete respects.
    pub has_structure: bool,
    /// Trash cycle: if it changes, the row is a different one.
    pub trash_cycle: u64,
    /// The generation of the reservation over the row, if any.
    pub reservation: Option<u64>,
    /// Profile (account) the row belongs to.
    pub profile: String,
}

/// What is asked to be deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteRequest {
    /// Identifier of the row to delete.
    pub id: String,
    /// Generation the reservation is using.
    pub generation: u64,
    /// Profile (account) the delete is issued from.
    pub profile: String,
    /// Whether the whole trash is to be emptied.
    pub empty_trash: bool,
    /// Whether the row is considered to have structure.
    pub has_structure: bool,
    /// Trash cycle that is expected to be found.
    pub trash_cycle: u64,
}

/// Why the delete did not happen (or that it did).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The row is gone: nothing to do.
    Gone,
    /// The row was restored: the restoration is respected.
    Restored,
    /// The row changed or the reservation is not ours: it is not touched.
    Superseded,
}

/// The completion gate: decides whether the delete may go ahead.
///
/// If the gate is NOT `Proceed` and the reservation is ours, it releases it:
/// the row is free for another attempt.
pub fn gate(row: &mut StoredRow, request: &DeleteRequest) -> Gate {
    if row.id != request.id {
        return Gate::Superseded;
    }
    let outcome = if request.empty_trash && !row.in_trash {
        Gate::Restored
    } else if row.has_structure != request.has_structure
        || (request.empty_trash && row.trash_cycle != request.trash_cycle)
        || row.reservation != Some(request.generation)
        || row.profile != request.profile
    {
        Gate::Superseded
    } else {
        Gate::Proceed
    };
    if outcome != Gate::Proceed && row.reservation == Some(request.generation) {
        row.reservation = None;
    }
    outcome
}

/// Confirms the delete: only if the gate allows it.
///
/// Returns `Ok(())` when the delete may proceed. If the gate does not allow
/// it, the reason is returned and NOTHING is deleted.
pub fn confirm(row: &mut StoredRow, request: &DeleteRequest) -> Result<(), Reason> {
    match gate(row, request) {
        Gate::Proceed => Ok(()),
        Gate::Gone => Err(Reason::Gone),
        Gate::Restored => Err(Reason::Restored),
        Gate::Superseded => Err(Reason::Superseded),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> StoredRow {
        StoredRow {
            id: "row-1".to_string(),
            generation: 7,
            in_trash: true,
            has_structure: true,
            trash_cycle: 3,
            reservation: Some(7),
            profile: "account-a".to_string(),
        }
    }

    fn request() -> DeleteRequest {
        DeleteRequest {
            id: "row-1".to_string(),
            generation: 7,
            profile: "account-a".to_string(),
            empty_trash: true,
            has_structure: true,
            trash_cycle: 3,
        }
    }

    #[test]
    fn the_same_row_is_deleted() {
        let mut row = row();
        assert_eq!(gate(&mut row, &request()), Gate::Proceed);
        assert_eq!(confirm(&mut row, &request()), Ok(()));
    }

    #[test]
    fn a_restored_row_is_not_deleted() {
        let mut row = row();
        row.in_trash = false;
        assert_eq!(gate(&mut row, &request()), Gate::Restored);
        assert_eq!(confirm(&mut row, &request()), Err(Reason::Restored));
    }

    #[test]
    fn a_foreign_reservation_cannot_delete() {
        let mut row = row();
        row.reservation = Some(9);
        assert_eq!(gate(&mut row, &request()), Gate::Superseded);
        assert_eq!(
            row.reservation,
            Some(9),
            "a foreign reservation is not released"
        );
    }

    #[test]
    fn if_it_does_not_proceed_our_own_reservation_is_released() {
        let mut row = row();
        row.trash_cycle = 4;
        assert_eq!(gate(&mut row, &request()), Gate::Superseded);
        assert_eq!(row.reservation, None);
    }

    #[test]
    fn another_account_does_not_touch_the_row() {
        let mut row = row();
        let mut other = request();
        other.profile = "account-b".to_string();
        assert_eq!(gate(&mut row, &other), Gate::Superseded);
    }

    #[test]
    fn if_the_structure_changed_it_is_not_touched() {
        let mut row = row();
        row.has_structure = false;
        assert_eq!(gate(&mut row, &request()), Gate::Superseded);
    }
}
