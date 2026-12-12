# REPORT — The tokens of MegaDaemon are never lost

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the token-economy lane report.
> **Who should read it:** someone looking for what was true on 2026-12-05 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-05; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [AGENTE.md](../AGENTE.md).
> **Nothing was deleted:** the full text is below, unchanged.

> Lane: **TOKENS** · date: 2026-12-04 · base: `4dd0038d` (`integracion/nativa-v2`)
> Everything below is MEASURED or it says so. No secret is ever printed: only
> names, sizes, permissions and the first 16 hex chars of a SHA-256.

## 0. The audit (measured on the phone)

The phone is a Samsung SM-G998B, Android 14, rooted. The state of the
instance is `/data/adb/megadaemon/state` (375 entries). The secrets were
measured with `stat` + `sha256sum` and, for the provider vault, with the
Termux python of the phone (only ids, lengths and fingerprints).

> The numbers of this table are the **same fields** that the tool
> `tokens_estado` returns (path, size, mode, sha16, present): the allowlist
> of the module (`SECRET_FILES` + `SECRET_DIRS`) is the same one that was
> measured on the phone, and the Rust implementation of that inventory is
> proved by the test `the_inventory_measures_the_secrets_without_their_values`
> (the phone could not run the binary: the lane is read-only there and the
> ARM64 build is the CI's).

### 0.1 Where a token or a credential lives

| # | Where | What it is | Size | Mode | sha256[0:16] | How it can be LOST | How it is recovered TODAY |
|---|---|---|---|---|---|---|---|
| 1 | `state/providers.json` | the vault of the sessions: 15 providers, **6 of them with a live API key** (5 distinct keys: minimax-m3 and minimax-m3.1-flash share one) (`minimax-m3.1-flash`, `minimax-m3`, `hybrid-minimax-re`, `google-ai-studio`, `zai-glm-free`, `openrouter`) | 7181 B | 0600 | `29541b68227b9006` | rotation of the key, a write that empties it (changing the endpoint empties the stored key), a truncated write, a reinstall that wipes the state dir | **only** the `megadaemon-secretos.json` document in Drive (`secretos::aplicar_desde_drive`) or re-typing the key: the file itself is never backed up |
| 2 | `state/.gh_token` | the GitHub token | 40 B | 0600 | `145c99938ee89116` | rotation, wipe of the state dir | re-authorize GitHub (a browser flow) |
| 3 | `state/gdrive_credentials.json` (+ `.bak`) | the Drive credential: `client_id`, `client_secret`, `refresh_token` | 313 B | 0600 | `6d8fa27e57186a57` | rotation of the OAuth grant, wipe of the state dir | re-run the OAuth flow (`rclone authorize` / the cockpit) — **the Drive backup cannot run without it** |
| 4 | `state/drive_auth_pendiente.json` | the half-finished OAuth (PKCE verifier + CSRF) | 145 B | 0600 | `e87ead5b2bdf1bab` | an interrupted flow | start the flow again (it is transient by nature) |
| 5 | `state/megadaemon_api.key` | the API key of the daemon itself | 41 B | 0600 | `e9e4abfcfacc8722` | wipe of the state dir, a rotation | the bootstrap regenerates it, but then the PC must be re-synced (`tools/sincronizar-key.sh`) or the tunnel breaks |
| 6 | `state/megadaemon_api.keys` | the multi-key registry of the daemon | 192 B | 0600 | `3cdc93daf88c8f03` | same as above | same as above |
| 7 | `state/cockpit_token` | the cockpit session token | 64 B | 0600 | `af382b8453c529d4` | it **rotates on every restart** (by design) | a restart of the daemon (it is not a secret to preserve) |
| 8 | `state/agy_proxy.secret` | the secret of the Antigravity bridge | 16 B | 0600 | `5946576a9d8cbac6` | wipe of the state dir | the bridge regenerates it |
| 9 | `state/credenciales.json` | the **state** of the verification (ok / sha16), not a secret | 316 B | 0600 | `eebae8e4edc600e6` | a wipe | it is rebuilt by the verification |
| 10 | `state/cert_vault/` | the certificates and their encrypted private keys | — | — | — (absent on this instance) | a wipe of the state dir | **nothing**: the master key of the vault is derived from the passphrase of the owner, and the private keys are encrypted with it |
| 11 | the environment of the daemon (`/proc/<pid>/environ`) | 19 variables, **no credential in any of them** (only `MEGADAEMON_STATE_DIR`, `MEGADAEMON_LISTEN`, `MEGADAEMON_NODE`, ...) | — | — | — | — | — |
| 12 | the logs (`daemon.log`, `audit.ndjson`, `agyshim.ndjson`) | **no secret pattern in them** (measured: 0 matches of `sk-…`, `ghp_…`, `AIza…`, `ya29.…`, `1//…`, `mdaemon_sk_…`) | — | — | — | — | — |

### 0.2 The recovery that exists today — and the hole it leaves

The **only** automated recovery of the provider vault is the secrets
document of Drive (`megadaemon-secretos.json`, installed by
`secretos::aplicar_desde_drive`). It was measured **on the phone**, with the
Drive credential of the instance (a read of the file list and of the
document):

| what | measured |
|---|---|
| the document | `megadaemon-secretos.json`, 595 B, sha16 `4412c0204504b86c`, modified `2026-12-03T15:48:25Z` |
| the keys it holds | **1**: `openrouter` (sha16 `dc14a36ade1f7328`) + the GitHub token (sha16 `145c99938ee89116`) |
| the keys that are **live** in the vault | **5** (measured in `providers.json`) |

| live key (sha16) | in the Drive document? |
|---|---|
| `dc14a36ade1f7328` (openrouter, 73 B) | ✅ |
| `2df6ae56ffb9c5f8` (minimax-m3 / minimax-m3.1-flash, 126 B) | ❌ |
| `213c056052c2383d` (hybrid-minimax-re, 125 B) | ❌ |
| `a4ad3fd03dd57308` (google-ai-studio, 39 B — a Google API key) | ❌ |
| `a5697e9507037c99` (zai-glm-free, 49 B) | ❌ |

⇒ **Today, a wipe of the state directory loses 4 of the 5 live provider
keys**, and the Drive document cannot bring them back: the only recovery is
to ask the owner for the key again. This is the hole the lane closes.

### 0.3 The second copy of the secrets: the conversation logs

The whole state directory was swept with the **high confidence** patterns
(`mdaemon_sk_live_…`, `ghp_…`, `AIza…`, `ya29.…`, `1//…`) — every
file under 8 MiB. The 5 bigger ones were checked apart: the two 181 MB `.so`
are binaries (skipped), `agyshim.ndjson` (32.8 MB) has **0** matches and the
two `deepseek.ndjson` (11 MB) have 2 each (see the table below).

| file | size | mode | what it carries |
|---|---|---|---|
| `state/sync/claude.ndjson` | 3.430.426 B | **0666** | 3 distinct **GitHub tokens** (`ghp_`, 40 B each), 142 occurrences |
| `state/sync/antigravity.ndjson` | 7.806.227 B | **0666** | 2 `ghp_` tokens, 2 **Google access tokens** (`ya29.`, one of 254 B) and 1 **refresh token** (`1//`, 127 B) |
| `state/sync/whatsapp.ndjson` | 5.973.141 B | **0666** | 1 `ghp_` token |
| `state/sync/deepseek.ndjson` | 11.311.424 B | **0666** | the **LIVE** GitHub token (18x), a **LIVE** provider key (5x), 2 daemon keys and another `ghp_` token |
| `state/sync_chats/*.ndjson` | — | **0666** | the same four files (a second copy) |

The first three hold **rotated** credentials (the live `.gh_token` is
sha16 `145c99938ee89116`; the ones of these logs are `7a8632bf…`,
`8eca4527…`, `9d47d88d…`, `b4b37002…` and `0f06ae4e…`, and the refresh token
of Drive is `1c15b59cdc31f4b3` while the log holds `7b5fbfdb513cfc5a`). The
**deepseek** logs are worse: they carry the **live** token (see the table
below). They are nevertheless:

* **in clear text**, in a file that is **world readable and world writable**
  (0666) and in a directory that is 0755/0777;
* **copied to the PC and to the cloud** (that is what `sync/` and
  `sync_chats/` are for);
* **not covered by any backup** (they are conversations, not the vault).
* **two of them are the LIVE credentials of the instance** (the GitHub token
  and one provider key), not old ones.

**The byte-exact search of the 12 live secrets of the instance** (every
file of the state directory; the value is searched literally and only its
fingerprint and the place where it appears are reported):

| live secret | where its value appears |
|---|---|
| `api_key_daemon` (the API key of the daemon) | only in `megadaemon_api.key` :white_check_mark: |
| `api_keys[0]`, `api_keys[1]` (the two keys of the registry) | only in `megadaemon_api.keys` :white_check_mark: |
| `drive_refresh_token` | only in `gdrive_credentials.json` :white_check_mark: |
| `drive_client_secret` | `gdrive_credentials.json` + its own `.bak` :white_check_mark: |
| **`gh_token`** (the **live** GitHub token) | `.gh_token` **+ `sync/deepseek.ndjson` (18x) + `sync_chats/deepseek.ndjson` (18x)** :x: |
| **`provider:hybrid-minimax-re`** (a **live** provider key) | `providers.json` **+ `sync/antigravity.ndjson` (3x) + `sync/deepseek.ndjson` (5x) + `sync_chats/antigravity.ndjson` (3x)** :x: |
| the other 4 provider keys | only in `providers.json` :white_check_mark: |

⇒ **2 of the 12 live secrets are duplicated in the conversation logs**
(mode 0666, copied to the PC and to the cloud). The other 10 live only in
their canonical file, with 0600.

⇒ the audit has a second, bigger hole than the vault itself: the tokens
travel in the conversations. The vault backup of this lane does **not**
(and must not) copy the conversations; the recommendation for the integrator
is a **redaction** of the credential patterns in `sync*/**.ndjson` (the repo
already has `crates/redact`) and a mode 0600 on those files.

### 0.4 The false positives (measured, so nobody panics)

- `mesh_board.json` and `tablon-sync-estado-pc.json` match `sk-[A-Za-z0-9_-]{16,}`:
  the walk of the JSON shows they are `tasks[].task_id` and `cartas[].idem_key`
  (**ids**, 22 chars), **not** API keys.
- `autorreparacion.json`, `daemon.log`, `audit.ndjson`, `agyshim.ndjson` match the
  word `api_key` in a **key name**, not in a value.

## 1. What was implemented

Two new modules and four MCP tools. **No new dependency**: the KDF is the
`argon2` crate (already a dependency, used by `backup_crypto.rs`) and the
AEAD is `crate::aegis` (AEGIS-256, RFC 10032, validated with the official
vectors).

### 1.1 The format (`MDTK1`)

```
[0     .. 2048)  HEADER   magic "MDTK1" | version | flags | kdf id | aead id
                          | header json length | header json (space padded)
[2048  .. +N)    CIPHERTEXT  (N = payload_len)
[.. +16)         TAG      AEGIS-256, 128 bits
[.. +36)         FOOTER  sha256(CIPHERTEXT) | u32 payload_len
```

* **Argon2id** (RFC 9106): t = 3, m = 16 MiB, p = 4, a **random salt of 16 B**
  per backup, a 32-byte key.
* **AEGIS-256** (RFC 10032) with a random 32-byte nonce per backup.
* **The header is the AAD**: the manifest (the entries, their sizes, their
  hashes), the KDF parameters and the nonce are authenticated ⇒ nobody can
  change an entry without breaking the tag.
* **The footer is the hash of the ciphertext**: a truncated or corrupted file
  is detected **without** the passphrase.
* **The length is authenticated** (AEGIS finalizes with the message length)
  ⇒ a truncation cannot pass the tag either.
* **The key-check** (SHA-256 tagged, compared in constant time) verifies the
  passphrase **without decrypting** (the trick of Swift Backup).

Three levels of verification, from cheap to strong:

| level | needs the passphrase | detects |
|---|---|---|
| `verify` | no | truncation, corruption, a broken header |
| `verify_with_passphrase` | yes | the above + tampering + a wrong passphrase |
| `open` | yes | the above + the hash of every file |

### 1.2 The redundancy

Every backup is written to **two** local directories and (optionally) to
Drive:

1. `<state_dir>/tokens_backup/` — the primary copy + the pointer
   `latest.mdtk`;
2. `<state_dir>/../tokens_respaldo/` — a **sibling** of the state directory
   (the knob `tokens.carpeta_redundante` moves it): losing the state
   directory does not lose the backup;
3. **Drive** (`drive_native::upload_file`, the resumable upload that the
   repo already uses) when the owner asks for it.

And a backup **never overwrites the only good copy**: the name carries the
epoch (`tokens-<epoch>.mdtk`), the write is atomic (tmp + rename), the
previous ones are rotated (`tokens.copias`, 5 by default) and the file that
is replaced is kept as `<name>.pre-restauracion`.

### 1.3 The four tools

| tool | what it does | writes? |
|---|---|---|
| `tokens_estado` | the audit: every secret of the state directory with its size, its mode and its sha16; the backups; whether the newest backup is **older than the vault** | no |
| `tokens_backup` | seals the vault, writes the local copies, (optionally) publishes to Drive | yes (`confirm: true`) |
| `tokens_verificar` | verifies a backup: truncation, corruption, tampering, wrong passphrase | no |
| `tokens_recuperar` | restores a backup into a **directory** (never into the live state unless `sobrescribir: true` **and** the destination is the state directory itself) | yes (`confirm: true`) |

* **The confirmation gate**: without `confirm: true` the tool returns
  `{"error": "confirmation_required", "plan": {...}}` and **writes nothing**
  (the plan says which files would be written where and which would be
  overwritten).
* **The passphrase only lives in the owner's head**: it is read from a file
  (`passphrase_file`, 0600), from an environment variable (`passphrase_env`)
  or given inline (`passphrase`, the least recommended way). It is never
  stored, never logged and never echoed by a report.

### 1.4 The version

* **v1** (`MDTK1`) is the current format.
* **v0** (`MDTK0`) was the first iteration (a plain concatenation, without
  encryption and without a manifest). It is still **readable** and
  **migratable**: `migrate` turns it into a v1 container (encrypted, with a
  manifest) without losing a byte.

## 2. What was tested

See [`TESTS.md`](TESTS.md) for the full list. In short:

* **20 tests** in the isolated crate: the round trip, the wrong passphrase,
  the truncated file, the corrupted file, the tampered header, the migration
  of a version (v0 → v1 and the no-op of v1 → v1), the redundancy, the
  rotation, the recovery on a **copy**, the confirmation gate and the
  redaction of the reports.
* **4 gates** of the repository pass on the clone of the lane
  (`/workspace/scratch/tokens/clone2`, branch `lane/tokens`, base
  `4dd0038d`): `modulos` (428 files, 0 unresolvable declarations),
  `higiene` (nothing declared twice, nothing undeclared),
  `knobs --medir` (1003 knobs declared, 1003 read, 0 unread, 0 with a
  different type or default, 0 unregistered sections) and `sintaxis`
  (611 files, 0 syntax errors).
* **The measurement on the phone** was **read-only**: no backup was written
  on the live state and the daemon was **not** restarted.

### 2.1 What was NOT tested (and why)

| what | why |
|---|---|
| the upload to the **real** Drive | it would publish a copy of the vault of the owner in his Drive: that needs his explicit `confirm: true` (the rule of the repo). The code path is the repo's own `drive_native::upload_file`; the test uses a fake Drive that writes the file in a temporary directory |
| the recovery against the **live** state of the phone | the lane is **read-only** on the phone. The recovery was tested against a **copy** of a state directory with the same layout (`providers.json`, `.gh_token`, …) |
| the compilation of the whole `rust-core` | it **OOMs** in this sandbox (the CI is the only compiler of the big crate). The module is compiled and tested in the isolated crate; the wiring is checked by the gates (`modulos`, `higiene`, `sintaxis`) |

## 3. The recommendations (for the integrator)

1. **Redact the credentials of the conversation logs** (`sync*/\*.ndjson`,
   mode 0666) with `crates/redact`: they carry GitHub and Google tokens in
   clear text and they are copied to the PC and to the cloud.
2. Put the backup of the vault on a **schedule** (a day) and **after every
   rotation** of a key: the tool is there, the trigger is missing.
3. Add the **cert vault** to the backup (it is already in the allowlist:
   `cert_vault/**`) and check that the passphrase of the certificates is the
   same one (or document that it is a different one).
4. The KDF of the certificates uses `crate::argon2::derive_key`, whose
   module states that the filling is **not yet verified** against the RFC
   (the `argon2` crate, used here, is).
