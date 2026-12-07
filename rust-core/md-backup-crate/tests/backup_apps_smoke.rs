// ! The backup engine tests are **NOT duplicated**: the
//! MISMOS fichero del crate principal (`rust-core/tests/backup_apps_smoke.rs`).
//!
// ! BECAUSE? MEASURED 2026-11-22: in a 3 GB container the large crate
//! (`megadaemon-core`) no llega a compilar para los tests (el rustc pide
//! ~2,2 GB ⇒ OOM killer). El crate delgado (`md-backup-core`) compila los
// ! SAME sources ⇒ tests can be run here, and on the IC (with 7 GB)
// ! They are also executed from the main crate.

# [path="../../tests/backup_apps_smoke.rs"]
mod smoke;
