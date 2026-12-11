# Audit of the Rust port of the credential vault and its guard


> **What this is:** The audit of the Rust port of the credential vault and its guard: what the code guarantees and what it does not.
> **Who should read it:** anyone who exposes the daemon to a network, or who handles a credential.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** English

**Date:** 2026-12-07 · **Status:** audit only (nothing implemented yet)
**Proposed format decision:** the vault reuses the repo's own **MDBK1** container; **no** new `MDV1` format is invented.

## 0. The question: does any crate already support `.mdv`?

**No.** Measured, no guessing:

| Check | Result |
|---|---|
| `grep -rn 'mdv' crates --include=*.rs --include=*.toml` | **0 hits** (outside the freshly created crate `Cargo.toml`) |
| `grep -rn 'mdv' rust-core/src --include=*.rs` | **12 lines, all in `rust-core/src/backup_vault.rs` and all inside tests**: they are **temporary file names** (`format!("{}/vault.mdv", dst)`), not a format implementation |
| `git ls-files '*.mdv'` | **0** versioned files |
| `git log --all --diff-filter=A --name-only -- '*.mdv'` | **0** files added in the **whole** history |
| `git log --all --oneline -- tools/drive_vault.py tools/drive_guard.py` | **1 commit**: `f5f30280` (the resilience lane), **never merged into `main`**, never run in production |

**Consequence:** the `MDV1` format (magic + JSON header + ChaCha20-Poly1305 + scrypt) exists nowhere else. **There is nothing to migrate, nothing to stay compatible with, no vault to recover.** The format is defined now, in Rust, and the Python is not even committed (the Python ratchet forbids growth anyway).

## 1. What has to be ported (measured)

| File | Lines | Role |
|---|---|---|
| `tools/drive_vault.py` | 391 | `list` / `export` / `import` / `selftest` |
| `tools/drive_guard.py` | 147 | read-only guard (folders at the root, vault present and fresh, `/health` of the channel) |
| **total** | **538** | |

Of the 391 lines of the vault, **52 lines are hand-written cryptography** (`_bloque_chacha` 30, `poly1305` 12, `aead_seal`/`aead_open` 10). **They die**: the cipher is AEGIS-256, which the repo already has **with the RFC vectors**.

The Python talks to Drive through `tools/drive_api.py` (9,006 bytes, repo Python): one more Python file the port replaces.

## 2. The boss's rule applied: minimal crypto written, maximal reuse

| Need | What the repo ALREADY has | Measured | What the port costs |
|---|---|---|---|
| AEAD | `rust-core/src/aegis.rs` — `encrypt`/`decrypt`/`ct_eq`/`hex`, `KEY_LEN 32`, `NONCE_LEN 32`, `TAG_LEN 16` | 277 lines | copy verbatim + the AES-256 core of `rust-core/src/backup_vault.rs` (`SBOX` 609, `RCON` 629, `aes_round` 643, `Aes256` 657, `shift_rows` 719, `mix_columns` 729 → ~130 lines) |
| AEAD vectors | `rust-core/tests/aegis_smoke.rs` — RFC 10032: AESRound, vector 1, vector 2 (empty message), vector 3 (associated data), roundtrip and tampered tag | 118 lines | copy the file into the isolated crate |
| KDF | crate `argon2` 0.5.3 (**already in `rust-core/Cargo.lock`**) + `backup_crypto::KdfParams::derive_key` (`Algorithm::Argon2id`, `Version::V0x13`) | `KdfParams` at `backup_crypto.rs:221-330` | ~40 lines of glue · **0 new crates** |
| KDF vector | `docs/argon2id_vectors.json` (RFC 9106, 3 iterations, 16 B salt) | 1 file | copy the vector into the test |
| Container | `backup_crypto.rs`: `ContainerHeader` (fixed 512 B header), `encode`/`decode_container_header`, `ChunkCipher::seal_chunk`/`open_chunk`, `Manifest`, `key_check`/`verify_key_check`, `build_tar_from_dir`/`tar_header` | 1,656 lines (the Swift Backup interoperability half, lines ~733-1,284, is **not** needed) | copy half of the container (~650 lines) |
| HTTPS transport | `crates/drive-oauth`: `HttpTransport` (ureq + TLS from `ring`, `http_status_as_error(false)`, timeouts), `check_drive_access` | `lib.rs` 2,689 lines; the transport ~60 | copy the slice |
| Drive requests | `rust-core/src/drive_client.rs`: `open_upload_session`, `upload_chunk_request`, `download_request`, `create_folder_request`, `download_to_file`, `verify_file_sha256` | 449 lines | copy the builders (~120) |
| Secret hygiene | `sha16_hex`, `mask_secret` (drive-oauth), `credential_fingerprint.rs` | — | copy (~30) |
| Isolated crate model | `crates/drive-oauth/` (`Cargo.toml`, `Cargo.lock`, `src/lib.rs`, `src/main.rs`, `tests/banco.rs`) | 3,486 lines | copy the **structure**, not the code |

## 3. Format decision: **MDBK1**, not a new `MDV1`

The repo already has an encrypted backup container, and it is **exactly** what the vault needs:

- `rust-core/src/backup_engine.rs`: `MDBK1` header + **TAR(zstd)** payload + AEGIS-256 per chunk + manifest.
- `rust-core/src/backup_crypto.rs`: half of the container (KDF, key-check, `ChunkCipher`, `ContainerHeader`, manifest, TAR writer).

**Option A (recommended) — the vault IS an MDBK1 container:** the file `vault-<ts>.mdv` carries an MDBK1 header, a TAR payload with the credential files, and AEGIS-256 encryption per chunk with an Argon2id derived key.

- New format code written: **0 lines**.
- The `key_check` allows **verifying the passphrase without decrypting** (the guard does not need the passphrase to know whether a vault is its own).
- The manifest holds `path`, `sha16`, `size`, `mtime`, `mode` — **no content** (same as the Python).
- Cost: the file name says `.mdv` and the magic says `MDBK1`. Accepted and documented: **`.mdv` is the product (the vault), `MDBK1` are the bytes (the house container)**. If the boss wants its own magic, `CONTAINER_MAGIC` becomes a parameter (~6 lines) and the reader accepts both.

**Option B — a new `MDV1` (the Python's one):** ~150-200 new lines of header, AAD and framing, **no reader**, **no possible cross-check**, and crypto that would have to be re-validated. **Rejected.**

**Option C — do nothing:** the Python stays uncommitted and is not ported. Rejected because the bug that motivated it (the daemon uploads to the **root** of Drive, `drive_tube.rs:55` → `ensure_folder` with an empty parent) is still alive, and the Python is not maintainable.

## 4. Numbers

| | Lines |
|---|---|
| Python replaced | **538** (391 + 147) — measured |
| — of which hand-written crypto that **disappears** | **52** — measured |
| Copied **literally** into the crate (crypto + container + transport + requests) | **~1,270** (277 aegis + ~130 AES + ~650 container + ~120 Drive + ~60 transport + ~30 secrets) — *estimated from measured blocks* |
| **New** code (CLI, scanner, sealing, Drive folders, guard) | **~600** — *estimated; measured when it lands* |
| New tests (vault bench + copy of the vectors) | **~500** — *estimated* |
| **Cryptography written from scratch** | **0** — the repo's, copied |

The new-over-copied ratio comes out around 0.5, but the expensive part (the crypto) is **100 % copy**: not one line of AEAD, Argon2 or AEAD written by hand.

## 5. Tests (dense)

1. **RFC 10032 vector** for AEGIS-256: `rust-core/tests/aegis_smoke.rs` (118 lines, 5 vectors) is copied into the isolated crate ⇒ a drifted copy fails.
2. **RFC 9106 vector** for Argon2id: `docs/argon2id_vectors.json` (3 iterations, 16 B salt).
3. **Roundtrip**: `export` → `import` → files identical byte for byte, mode 0600.
4. **Wrong passphrase** → clean error; and the `key_check` rejects it **without decrypting**.
5. **Tampered tag** → error (constant time compare, `ct_eq`).
6. **Tampered header or manifest** → error (manifest hash and payload hash).
7. **Cross-check with `rust-core`**: the same key/nonce/msg/ad produce **identical bytes** with the daemon's `aegis::encrypt` ⇒ drift guard between the two copies of the crypto. This replaces the "cross-check with the Python": the Python uses other primitives, so it **cannot** open a Rust vault nor the other way around; the Python disappears.
8. **Guard**: no MegaDaemon folder at the **root** of Drive; the vault exists; it is fresh; the channel answers `/health`.
9. **Hard rules**: no secret is ever printed (sha16 only) and the vault is **never** uploaded unencrypted.

## 6. Risks

| # | Risk | Mitigation |
|---|---|---|
| R1 | The crypto ends up **duplicated** in two crates (daemon and vault) ⇒ drift | the cross-check (7) and the diff keep it visible |
| R2 | `zstd` (`zstd-sys`, C) inside an isolated tool ⇒ heavier build on the NDK | decision D3: plain TAR if the boss does not want C |
| R3 | Argon2id wants 16-64 MiB of RAM on the phone | the parameters are **read from the file itself** (the repo's doctrine) and must be measured on the device |
| R4 | Drive is untrusted storage | upload only to `MegaDaemon/Credenciales/`, manifest without content, never deleted automatically |
| R5 | The `key_check` is an oracle for "right passphrase" | it is the same trick as Swift Backup that the repo already accepts (`MDBK1-aegis256-key-check-v1`) |
| R6 | The vault is no longer readable with `cat` | it is an encrypted container: it is opened with `md-drive-vault import` |

## 7. NOT MEASURED (and how to measure it)

| What | Why it is not measured | How to measure it |
|---|---|---|
| Argon2id RAM and time cost on the phone | the sandbox is not the phone | `md-drive-vault selftest` on the phone and read `/proc/<pid>/status` |
| ARM64 build of the isolated crate | no job builds it | new job in `.github/workflows/` |
| Swift Backup interoperability | the Swift layout is "NOT confirmed" in the repo itself | `docs/BACKUP_FORMATS_CATALOG.md` `Swift |
| The guard really finding the root folders | the sandbox credential is revoked (`invalid_grant`); the good one is on the phone | run the guard on the phone |
| Daemon RAM cost with the reaper in place | it has to be measured on the phone | `zombis_propios()` before and after 10 h |

## 8. Decisions (one line each; "go ahead" executes them)

- **D1 — Cipher: AEGIS-256 + Argon2id from the repo.** No hand-written ChaCha20-Poly1305, no hand-written scrypt.
- **D2 — Format: reuse the `MDBK1` container** instead of inventing `MDV1`. Alternative: `MDV1` with its own magic (+6 lines and no house reader).
- **D3 — Payload: TAR + zstd** (same as the backup engine ⇒ total interop with the existing reader) **or** plain TAR (no C ⇒ simpler build, but the house reader cannot open it). *Recommended: TAR+zstd while the CI already compiles zstd for ARM64.*
- **D4 — One new isolated crate: `crates/drive-vault`** (its own workspace, like `crates/drive-oauth`), with two binaries: `md-drive-vault` and `md-drive-guard`. Dependencies: the ones of `drive-oauth` **plus `argon2 0.5.3`** (already in `rust-core/Cargo.lock` ⇒ **0 new crates**) and `zstd 0.13.5` if D3 takes zstd.

## 9. What this port does NOT do

- No Python is committed (the Python ratchet forbids growth).
- The daemon's 242 modules are not touched: the crate is isolated on purpose (it starts in milliseconds even when the daemon is broken).
- The daemon's KDF is not rewritten: the vault's copy is independent (same pattern as `drive-oauth`).
- The `drive_tube.rs:55` bug (upload to the root) is not fixed here: the new tool only reads and writes under `MegaDaemon/Credenciales/`; the daemon fix is another piece.
