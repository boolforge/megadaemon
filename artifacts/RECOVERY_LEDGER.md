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
| `rust-core/src/dex_rewrite.rs` | 19 KB | **INTEGRATED** (2026-12-15, commit `1d1020ae`): the raw fields it needs were added to the structures of `apk_deobfuscator` (DexFile, DexProto, DexFieldDef/MethodDef, DexClassDef, map_items) and the existing parser fills them. |
| `rust-core/tests/banco_drive_telemetria.rs` | 10 KB | **PENDING (measured 2026-12-16):** it needs seven items that `drive_native` does not have (`DriveTransport`, `DriveReply`, `error_de_drive`, `es_reintentable`, `upload_file_con`, `upload_file_retry_con`, `verificar_lectura_con`): the client of Drive has no transport to fake, so the bank cannot be landed as it is.  The work is the transport itself, not the test. |
| `artifacts/portes-pendientes/citation_digest.rs` | 8.5 KB | **INTEGRATED** (2026-12-16): the tree carried a machine translation of it (`rust-core/src/citas_digest.rs`, with sentences like "Dating with digest"); the recovered file is the original and it is now `rust-core/src/citation_digest.rs`, in English, with its 8 tests. |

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
## Third pass (2026-12-16, measured): why the branch refused to push

**The push of `agent/merge-flota-pendiente` was DECLINED by the server** and the
reason was never captured.  It is now MEASURED (the verbatim output of the push,
2026-12-16):

```
remote: error: GH013: Repository rule violations found for
refs/heads/agent/merge-flota-pendiente.
remote:    - GITHUB PUSH PROTECTION
remote:      - Push cannot contain secrets
remote:      - Highnote SK Live Key
remote:        locations:
remote:          - commit: 93e05037653c7144f303f1b9182141e3b9d89771
remote:            path: docs/CONNECT_PRIMARY_SAMSUNG.md:20
remote:          - commit: 93e05037653c7144f303f1b9182141e3b9d89771
remote:            path: docs/CONNECT_PRIMARY_SAMSUNG.md:59
remote:          - commit: 93e05037653c7144f303f1b9182141e3b9d89771
remote:            path: docs/CONNECT_PRIMARY_SAMSUNG.md:183
```

**What the literal is:** a session token of the daemon itself, 80 characters,
with the shape `mdaemon_sk_live_…`.  GitHub matched it against the pattern of
the live keys of a payment provider (a false positive about the provider: it
is not a payment key), but a push protection is a push protection: **any**
object that carries that shape blocks the push, forever.

**Two facts that matter:**

* the commit `93e05037` is **NOT** an ancestor of `main`
  (`git merge-base --is-ancestor 93e05037 origin/main` → NO): the token was
  never published through that commit.
* `main` does **not** carry the literal: the file there holds the prefix
  built at run time (the secrets sweep of 2026-12-07 rewrote it), and the
  secrets gate is green with a ceiling of zero.

**So:** the token lives in the local history of the branch and of the archive.
It is not copied anywhere by this pass (not to the tree, not to the manifest,
not to this document), and the owner should rotate it if it is still valid.

**What landed from `agent/merge-flota-pendiente`** (the branch is still local
and is also on Drive: `agent-merge-flota-pendiente.tar.gz`, file
`1BslDrQsYWgfErmTXBFCd2HUkh36Ov5IC`):

| what | where | lines |
|---|---|---|
| `core/megadaemon.py` (the orchestrator of the research cycle) | `artifacts/preserved/core/megadaemon.py` | 671 |
| `deploy/auto-update.sh` | `artifacts/preserved/deploy/auto-update.sh` | 147 |
| `deploy/megadaemon-connect.sh` | `artifacts/preserved/deploy/megadaemon-connect.sh` | 92 |
| `deploy/phone_push_arm64.sh` | `artifacts/preserved/deploy/phone_push_arm64.sh` | 101 |
| `deploy/relay-pc.sh` (the relay of the channel, no native equivalent yet) | `artifacts/preserved/deploy/relay-pc.sh` | 304 |
| the readme of the compatibility layer | `docs/CORE_COMPATIBILITY.md` | 96 |

They are **preserved, not executed**: the shell is outside the allowlist (the
nativo gate has zero slack) and the Python would raise the ceiling of the
Python ratchet.  Each one has its line in `artifacts/MANIFEST.ndjson`.

**How to verify:** `git push origin agent/merge-flota-pendiente:refs/heads/agent/merge-flota-pendiente`
prints the same GH013 with the three locations.

