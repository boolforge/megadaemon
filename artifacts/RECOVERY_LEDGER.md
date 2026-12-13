# Recovery ledger — `agent/wt-cleanup-2026-12-11`

**What this is:** what of the 99 removed worktrees was recovered, what is
superseded, what is quarantined and what is still pending. One line of truth
per decision, with the number that justifies it.

**Status:** OPEN — the recovery is a process, not an event.
**Language:** English.

## The source

`agent/wt-cleanup-2026-12-11` carries 2,722 files (1,293 MiB) under
`artifacts/preserved/worktrees/`. It is NOT merged into `main`: 1.29 GiB would
quadruple the pack (407 MiB), it adds 240 `.rs` + 313 `.py` + 44 `.sh` that the
syntax/python/nativo gates would have to parse, and at least 7 files carry
credential-shaped literals in a PUBLIC repository (the secrets gate has a
ceiling of 0). The branch stays as the archive; this ledger is what is pulled
out of it.

## Composition (measured with `git ls-tree -r --long`)

| extension | files | what it is |
|---|---|---|
| `.so` | 258 | build noise of the worktrees (never recovered) |
| `.json` | 714 | inventories, manifests, campaign data |
| `.md` | 540 | reports and notes (487 not in `main`) |
| `.py` | 305 | tools of the old worktrees (302 not in `main`) |
| `.txt` | 265 | captured output |
| `.rs` | 240 | **the interesting part** |
| `.patch` | 117 | `staged`/`unmerged` patches (up to 3.2 M lines each) |
| `.tsv` | 69 | tables |
| `.sh` | 44 | shell of the worktrees |
| `.go` | 18 | the go-retool experiments |
| `.o` | 16 | object files (build noise) |

## The 240 .rs, classified by BLOB identity against `main`

Comparing blob SHAs (not paths) against `git ls-tree -r origin/main`:

* **2 already in `main`** — nothing to do.
* **238 not in `main`**: 171 are **third-party copies** recovered for research
  (`CoolLoong_9router-rs__…`, `DigitalPals_Fusebox__…`, `Kwinzz_Neuron__…` and
  the `ANTIGRAVITY_*` dumps). They are NOT landed: the `propietario` gate
  forbids copying third-party code into the tree (document, do not copy).
* **67 are the project's own** source. That is the recovery surface.

## Recovered and integrated

### `crates/energia` — the canonical energy policy (584 lines + 118-line bank)

Was in `wt-n4/untracked/crates/energia/`. **It had never landed.**

MEASURED (2026-12-07, its own header): the policy lived in TWO copies with no
test that covered both — the shell of the Magisk service
(`deploy/99-megadaemon.sh`) and the daemon (`rust-core/src/mobile/supervisor.rs`)
— and the shell bank (`tools/test-energia.sh`) proved ONLY the shell copy, so
the daemon could drift and nobody would know. The crate is the canonical copy
and its bank proves that the THREE agree.

The recovered worktree declared `[[bin]] md-energia` and the file was NOT in
it: written here (`check` / `classify` / `comprobar`), with the rule of the
bank — a failure NEVER exits 0.

Verificado: `cargo test --offline` in `crates/energia` → 9 unit tests + 7 bank
tests passed, among them `la_copia_del_shell_tiene_los_mismos_umbrales` and
`la_copia_del_daemon_tiene_los_mismos_umbrales`: the three copies agree TODAY.
It has its own CI job (`energia`, zero dependencies).

## Superseded — documented, NOT landed

| recovered | why it is not landed |
|---|---|
| `crates/movil/**` (9 files, 47 KB) | `rust-core/src/mobile/` is the same work, already in `main` as a module. |
| `rust-core/src/brightness.rs` (117 KB) | `main` has it with **153 KB**: the recovered copy is an OLDER snapshot. |
| `fragmento_modulos_vivos.rs` (18 KB) | `rust-core/src/modulos_vivos.rs` is in `main`. |
| `tools/drive_vault.py` + `tools/drive_guard.py` | `main` already has **`crates/drive-vault`**, whose manifest says it replaces exactly those two scripts (MDV1). |

## Pending integration (the project's own, no equivalent in `main`)

| recovered | lines | note |
|---|---|---|
| `rust-core/src/agy_catalog.rs` + `rust-core/tests/agy_catalog.rs` | 28 KB + 7 KB | 0 mentions in `main`. |
| `rust-core/src/dex_rewrite.rs` | 19 KB | 0 mentions in `main`. |
| `rust-core/tests/banco_drive_telemetria.rs` | 10 KB | 0 mentions in `main`. |
| `artifacts/portes-pendientes/citation_digest.rs` | 8.5 KB | 0 mentions in `main`. |

## Quarantine

Files of the archive with credential-shaped literals (`AIza…`, `sk-…`, `ghp_…`):
`md-mitm/staged.patch`, `md-unsafe-zstd/staged.patch`, `megadaemon/unmerged.patch`,
`md-re-productos/superseded/unmerged.patch`, and three `ANTIGRAVITY_*` notes.
**They are never merged.** If a file is needed, it is copied and scrubbed first.

## Second pass (2026-12-13, measured)

| recovered | result |
|---|---|
| `rust-core/src/agy_catalog.rs` + `rust-core/tests/agy_catalog.rs` (788 + 173 lines) | **INTEGRATED**: the module is declared in `lib.rs`, the bank compiles and the tree type-checks (`Finished dev profile in 2m 15s`). It is the catalog of the Antigravity models, extracted from the binary (0 mentions in `main` before). |
| `rust-core/src/dex_rewrite.rs` (536 lines) | **NOT integrable as it is**: it needs 16 fields of `DexFile` / `DexProto` / `DexFieldDef` / `DexMethodDef` that `main`'s `apk_deobfuscator` does not have.  It stays in the archive until someone adapts it to the current structures. |
| `rust-core/tests/banco_drive_telemetria.rs` (270 lines) | **NOT integrable as it is**: it imports seven items of `drive_native`, `fijar_token` and `recoger_compacto` that `main` no longer has.  It stays in the archive. |
