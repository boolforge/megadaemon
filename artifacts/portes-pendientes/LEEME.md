# Pending ports: pieces that are validated but NOT wired yet

**Rule of the root (2026-12-04):** first the CI green, then more modules.  The
root changed his mind afterwards ("integrate every module, but carefully, do
not saturate") and then the language criterion of the repo itself
(`crates/gates/src/lang.rs`: `IDIOMA_PROYECTO = "en"`) was made explicit:
code, comments and FILE NAMES in English, and the renaming ONE PER PUSH, with
the CI verified between push and push.

The files here are NOT compiled (they are outside the crate) and they are NOT
a problem for the `higiene` gate, which BLOCKS when a `.rs` lives in
`rust-core/src` without its `pub mod`.

## State

Already integrated (with their `pub mod` in the SAME commit):

- `rust-core/src/transactional_delete.rs` (before `borrado_transaccional.rs`),
  destination `rust-core/src/subagentes.rs`. 6 tests.
- `rust-core/src/quota_retry.rs` (before `cuota_reintento.rs`), destination
  `rust-core/src/delegate.rs`. 6 tests.
- `rust-core/src/citation_digest.rs` (before `citas_digest.rs`), destination
  `rust-core/src/agent_mejora.rs`. 8 tests.  **Landed on 2026-12-16**: the
  file that was waiting here is the one that was recovered from the archive of
  the 99 worktrees (`agent/wt-cleanup-2026-12-11`), and the version that the
  tree carried was its machine translation (with sentences like "Dating with
  digest"); the recovered one is the original and it is the one that is now
  in the crate.

Translated to English and PARKED (ready to enter the crate when the CI is
green, one per push):

- `account_regime.rs` (before `regimen_cuenta.rs`), destination
  `rust-core/src/quota_guard.rs`. 7 tests.

## How to wire a parked piece

Move the file to `rust-core/src/<module>.rs` and add `pub mod <module>;` in
`rust-core/src/lib.rs` IN THE SAME COMMIT, with the temporal index (its own
line on top of HEAD, never the lib.rs of the working tree) and the renaming IN
PLACE (the new line takes the place of the old one) so as not to fight with
the rest of the fleet.
