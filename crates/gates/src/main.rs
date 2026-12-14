//! `md-gates`: the gates of MegaDaemon.
//!
//! MEASURED (2026-12-03): the gates used to live ONLY in this binary: the
//! daemon could not check itself, and every consumer (the CI, a developer,
//! MegaDaemon itself) needed its own copy of the logic. Now the crate is a
//! LIBRARY (`megadaemon_gates`) plus this THIN binary: the same code,
//! two builds. MegaDaemon depends on the library and runs the same gates
//! in-process (`/api/v2/gates`).
//!
//! USAGE
//! -----
//!     md-gates lang [--catalogo] [--informa] [--lang en] [--fichero X]
//!                   [--idioma-bloquea]
//!     md-gates audit-en [--path X] [--kind ...] [--list] [--json]
//!     md-gates rename-plan <old> <new> [--path X] [--apply] [--verify]
//!     md-gates fix-docs [--path X] [--apply] [--json]
//!
//! The full list is in `megadaemon_gates::main_como_binario`.

fn main() -> std::process::ExitCode {
    megadaemon_gates::main_como_binario()
}
