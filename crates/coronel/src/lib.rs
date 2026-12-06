// ! The COMMANDER of MegaDaemon: the diagnosis, the total restoration and
// ! the report that the other agent reads.
//!
// ! WHAT IT IS
//! ----------
// ! A small binary that ORCHESTRATES what already exists:
//!
//!   * the diagnosis: `megadaemon-forense` (the Rust core that replaced
//!     the C `mddoctor`): the state of the system, the state of the daemon,
// !     the census of the processes and the classification of the findings;
// !   * the restoration: the phases in the ORDER the phone needs (stop the
// !     keeper first, because the keeper is the one that relaunches the
// !     supervisor: that was the bug of the "process pile", with 4
//!     supervisors, 5 cloudflared and `load1=58`);
//!   * the report: `diagconn4agent-<date><time>-formateado.txt`, with the
// !     COMPLETE LOG, the PARSED CREDENTIALS and the diagnosis.
//!
// ! WHY NOTHING IS REIMPLEMENTED
//! -----------------------------
//! The forensic core already knows how to read `/proc`, count the
// ! processes, kill them with SIGTERM and then SIGKILL, repair what can be
// ! repaired without risk, reconnect the stack and classify the findings.
// ! The gate of the secrets already knows what a credential is.  The
// ! commander only sets the ORDER and the VERDICT: one pass, one exit code.

pub mod informe;
pub mod plan;

pub use plan::{Fase, Opciones, Resultado};
