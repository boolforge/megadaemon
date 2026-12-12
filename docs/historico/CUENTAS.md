# REPORT — the lane A17/A18 (the accounts of the services)

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the accounts lane report.
> **Who should read it:** someone looking for what was true on 2026-12-04 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-04; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [CONVERSACIONES.md](../CONVERSACIONES.md).
> **Nothing was deleted:** the full text is below, unchanged.

**Date: 2026-12-04.**  Base of the work: `4dd0038d` (branch `integracion/nativa-v2`).
The phone is a **Samsung SM-G998B, Android 14 (SDK 34), rooted (Magisk)**, and the
daemon runs as root.  The phone was reached through the tunnel of the instance
(`POST /api/v2/tools/root_exec`).

---

## 0. The snapshot that was merged before the gates ran (READ THIS)

The commit `218fe6fd` of `/workspace/md-root` ("feat(conversations): every synced
account is distinguished and the owner selects by provider and account") is a
**snapshot** of this lane (`35fc563e` of the branch `lane/a17a18`).  **That
snapshot does NOT compile**: it has five defects that the gates and the
isolated crate caught afterwards.

| # | File | Defect | Fixed in |
|---|---|---|---|
| 1 | `rust-core/src/sync_chats.rs` | the field `account` landed in the middle of the expression of `conversation_id` of the conversation of Grok: the file does **not parse** (the gate `md-gates sintaxis`) | `fc8f1056` |
| 2 | `rust-core/src/whatsapp_extract.rs` | the query that reads the own JID yields `Option<String>` and the code treated it as a `String`: it does **not type-check** | `910988e5` |
| 3 | `rust-core/src/telegram_extract.rs` | the same (the own phone of Telegram) | `910988e5` |
| 4 | `rust-core/src/signal_extract.rs` | the same (the own number of Signal) | `910988e5` |
| 5 | `rust-core/src/sync/accounts.rs` | the test of the mask expected `2391***8278` for `239135356887278`; the last four digits are `7278` (the code was right, the expectation was wrong) | `fc8f1056` |

**The integrator has to take `80565b9b` (the tip of the branch
`lane/a17a18`), not the snapshot.**  The whole content of the tip is in
`files/` and the diff against the base (`4dd0038d`) is `lane.patch`.

---

## 1. What the lane builds

| Piece | Where | What |
|---|---|---|
| The accounts of the store | `rust-core/src/sync/accounts.rs` (NEW) | one entry per `(service, account)`: the kind of the identifier (`user`, `phone`, `google_id`, `email`), the **SHA-16 hash** of the identifier (16 hex chars of its sha256), a **masked label**, the source and the date of the last time it was seen.  The raw identifier is never written to the disk. |
| The accounts of the device | `rust-core/src/sync/device_accounts.rs` (NEW) | reads the table `accounts` of the provider of the contacts (the Google accounts of the phone and the accounts of the apps) into that store. |
| The conversations carry their account | `rust-core/src/sync.rs`, `rust-core/src/sync/conversation_hub.rs`, `rust-core/src/sync_chats.rs` | every document carries `account` (`id`, `kind`, `label`) and the key of the store is `service::account::conversation_id`.  The hub **never loses** the account in a merge. |
| The tools | `rust-core/src/sync.rs` | `list_accounts` (NEW), `list_conversations(account)`, `search_conversations(account)`, `get_conversation` (it returns the account of the conversation) and `sync_accounts` (NEW: it reads the accounts of the device). |
| The UI | `web/cockpit_v2.html`, `web/webui_v2.css` | a second row of chips under the chips of the services: the accounts of the selected provider ("All the accounts" and one per account).  The list and the search are filtered by the one that is chosen. |

---

## 2. MEASURED on the phone

### 2.1 The accounts of the device (the provider of the contacts)

The provider is the Samsung one, `com.samsung.android.providers.contacts`, and the
database is `/data/data/com.samsung.android.providers.contacts/databases/contacts2.db`
(11.7 MB + a 1.8 MB WAL).  Its table `accounts` has **30 rows**:

| `account_type` | Rows | What it is |
|---|---|---|
| `com.google` | **7** | the **Google accounts of the phone** (the row holds the email of the account) |
| `vnd.sec.contact.phone` | 1 | the phone itself (the name is a placeholder) |
| `vnd.sec.contact.sim` / `sim2` | 2 | the two SIMs (the names are placeholders) |
| `vnd.sec.contact.agg.account_type` | 1 | the aggregate account of the device |
| `com.whatsapp` | 1 | the account of WhatsApp in the address book |
| 22 other packages | 20 | the accounts of the apps that are installed: `ai.x.grok`, `app.revanced` (x2), `com.github.android`, `com.adobe.creativesdk…`, `com.microsoft.msa.ltw`, `com.microsoft.appmanager`, `com.meetup.auth`, `com.google.android.apps.tachyon`, `com.tripadvisor.android`, `com.a3.sgt.a3playeracount`, `com.osp.app.signin`, `com.samsung.android.mobileservice`, `com.simejikeyboard.sync.account`, … |

### 2.2 Which services have MORE THAN ONE account on the phone

| Service | Accounts | Measured where |
|---|---|---|
| **Google** | **7** | the table `accounts` of the provider of the contacts (the emails are masked here: `be***@***.com`, `da***@***.com`, `in***@***.com`, `jf***@***.com`, `jo***@***.com`, `ju***@***.com`, `ti***@***.com`$) |
| **Grok** | 1 | `ai.x.grok` in the same table |
| WhatsApp | 1 | `com.whatsapp` in the same table **and** `databases/account_switcher.db` has NO row of accounts (only `android_metadata` and `notifications`) |
| GitHub, Adobe, Microsoft (x2), Meetup, Revanced (x2), TripAdvisor, Tachyon, the SIMs, the phone | 1 each | the same table |
| Telegram (the official client and Nagram X) | 1 | there is only one `cache4.db` per client and no account table |
| Signal (Molly) | 1 | only one `signal.db` |

**The answer: only Google has more than one account on this phone (7 of them).**
Every other service has exactly ONE, which is why the "chaos" of the store
was NOT the number of accounts: it was that the store had **no account at
all**, so the conversations of the phone, of the apps and of the exports were
mixed in one key space with nothing to tell them apart.

### 2.3 WhatsApp (`com.whatsapp`)

* **MEASURED: `databases/msgstore.db` is PLAIN SQLite** (the first 16 bytes
  are `SQLite format 3\0`), **not SQLCipher**.  The catalog of
  `sync_chats.rs` and `docs/CONVERSACIONES.md` say the opposite
  ("`msgstore.db` es SQLCipher"): that entry is WRONG for this phone and
  this version, and the extractor reads the file directly.
* 333 tables, **3,964 chats** and **83,915 messages**.
* **MEASURED: the own JID of the account CANNOT be read.**  There is no
  `settings` table (the older versions had one with the key `jid`),
  the `jid` table has 117,912 rows with `_id` from 1 to 117,977 and
  **no row 0**, and the 40,281 messages that the owner sent carry
  `sender_jid_row_id = 0`: the sentinel of "self" points to a row that
  does not exist.  The `props` table (75 rows) and the `wa_props`
  table of `wa.db` (83 rows) have no key with the JID either.
* `axolotl.db` has exactly ONE row of `identities` with
  `recipient_id = -1` (the identity of the owner): the account exists, but
  its number is not in the store.

### 2.4 Telegram (`org.telegram.messenger` and `fork.risin42.nagramx`)

* Installed: the official client and Nagram X.  `nu.gpu.nagram`,
  `tw.nekomimi.nekogram`, `com.radolyn.ayugram` and `org.telegram.x`
  are **not** installed.
* `files/cache4.db` is plain SQLite (33.5 MB and 37.8 MB).
* **MEASURED: the own phone CANNOT be read.**  The shared preferences have
  only `phone_country_iso2 = ES` (the country, not the number) and the
  cache has no self marker: the `users` table (7,727 rows) has no
  `is_self`, the `dialogs` are keyed by the peer id, `keyvalue`
  is empty and `params` has one row with the update state.

### 2.5 Signal / Molly (`im.molly.app`)

* **MEASURED: EVERY database is SQLCipher-encrypted** (`signal.db`,
  `signal-key-value.db`, `signal-jobmanager.db`,
  `signal-local-metrics.db`, `signal-logs.db`,
  `signal-megaphone.db`): the first 16 bytes are not the magic of SQLite.
  The own number **cannot be read** and the cipher is not attacked (by
  design).

### 2.6 The device

* The Android ID is `b108936b7035dc56` (`settings get secure android_id`).
  It is a **device** identifier, not an account: it is NOT used as one.
* **The phone's own number could NOT be read**: `cmd phone` has no
  command for it, `dumpsys telephony.registry` does not show it and the
  telephony provider has no database with it.

---

## 3. What the code does with a service whose account cannot be read

Nothing is invented.  The account is recorded with:

* the kind that the service uses (`phone` for WhatsApp, Telegram and
  Signal, `user` for Antigravity),
* the hash of the word `unread` (a constant, not a secret),
* the label `not read`,
* the source that says **where it was looked for** ("`whatsapp/msgstore.db
  (the own JID is not in the store of this version)`").

So the chips of the UI show that the account exists and that its identifier
was not read: the owner sees the truth instead of a number that was made up.

---

## 4. What works and what does not

| What | State |
|---|---|
| The store keys every conversation by `service::account::id` | **done** (a conversation imported before the accounts existed keeps its old key: it is replaced, not duplicated, when it is imported with an account) |
| Every document carries its account | **done** (the extractors fill it, the hub fills it and the hub never loses it in a merge) |
| `list_accounts`, the filters and `get_conversation` | **done** (the tool is in the MCP catalog: it comes from `sync::tool_definitions()`) |
| The UI with the second row of chips | **done** (`md-gates ui` and `jscheck.py` pass) |
| The accounts of the device in the store | **done** (`device_accounts.rs`; the hub reads them once per cycle and there is the tool `sync_accounts`) |
| The own account of WhatsApp, Telegram and Signal | **NOT READABLE** (2.3, 2.4, 2.5): the account is recorded as "not read" |
| The accounts of the AI apps (ChatGPT, Claude, DeepSeek, …) | **the extractor of the apps is not in this lane** (it is the Python asset `rust-core/assets/sync_extract.py`, which the lane `ceros` is rewriting).  The documents it produces are accepted as they come: `accounts::Ref::from_json` reads **both** the object (`id`/`kind`/`label`) and the plain string (the id), so the two lanes do not collide.  If the extractor does not fill the field, the conversation has no account and its key is the old one. |
| The Google accounts of the phone as the accounts of a conversation | **they are the accounts of the device, not of a service of conversations**: they are in the store (service `google`) so the owner can see them, but no conversation of Google is imported by this lane. |
| The compile of the big crate | **NOT VERIFIED HERE** (`cargo check` of `rust-core` dies with OOM in this sandbox: the CI is the only compiler).  The two new modules and the hub are compiled in the isolated crate (see `TESTS.md`) and the rest of the changes are the signatures of three functions, whose callers are all in the patch. |

---

## 5. The writes on the phone (read-only otherwise)

The daemon of the phone was **NOT** restarted and nothing was installed.  The
only thing written on the device was a **temporary copy of the databases that
were read**, in `/data/local/tmp`, and they were **deleted afterwards**
(the listing of `/data/local/tmp` shows 0 files of the database kind).
The exact commands:

````sh
# the copies (read the db, copy it, read the copy)
cp /data/data/com.samsung.android.providers.contacts/databases/contacts2.db        /data/local/tmp/c2.db
cp /data/data/com.samsung.android.providers.contacts/databases/contacts2.db-wal    /data/local/tmp/c2.db-wal
cp /data/data/com.samsung.android.providers.contacts/databases/contacts2.db-shm    /data/local/tmp/c2.db-shm
cp /data/data/com.whatsapp/databases/wa.db                /data/local/tmp/wa.db
cp /data/data/com.whatsapp/databases/account_switcher.db   /data/local/tmp/asw.db
cp /data/data/com.whatsapp/databases/axolotl.db            /data/local/tmp/ax.db
cp /data/data/com.whatsapp/databases/msgstore.db           /data/local/tmp/ms.db
cp /data/data/com.whatsapp/databases/msgstore.db-wal       /data/local/tmp/ms.db-wal
cp /data/data/com.whatsapp/databases/msgstore.db-shm       /data/local/tmp/ms.db-shm
cp /data/data/com.whatsapp/databases/chatsettings.db       /data/local/tmp/cs.db
cp /data/local/tmp/t.db                                     (the probe of the schema)

# the cleanup (what was left is zero)
rm -f /data/local/tmp/c2.db /data/local/tmp/c2.db-wal /data/local/tmp/c2.db-shm \
      /data/local/tmp/wa.db /data/local/tmp/asw.db /data/local/tmp/ax.db \
      /data/local/tmp/ms.db /data/local/tmp/ms.db-wal /data/local/tmp/ms.db-shm \
      /data/local/tmp/cs.db /data/local/tmp/t.db \
      /data/local/tmp/c2-wal /data/local/tmp/c2-shm /data/local/tmp/cs.db-wal \
      /data/local/tmp/cs.db-shm /data/local/tmp/asw.db-wal /data/local/tmp/asw.db-shm \
      /data/local/tmp/ax.db-wal /data/local/tmp/ax.db-shm /data/local/tmp/t.db-wal \
      /data/local/tmp/t.db-shm /data/local/tmp/wa.db-wal /data/local/tmp/wa.db-shm
````

---

## 6. How to reproduce the measurements

````sh
# the tunnel of the instance (the file with the key is /workspace/scratch/movil/curl.cfg)
curl -s -m 90 -K /workspace/scratch/movil/curl.cfg -H 'Content-Type: application/json' \
  --data-binary @cmd.json https://convert-figure-fate-sara.trycloudflare.com/api/v2/tools/root_exec
# cmd.json: {"command": "<the shell command>"}

# the accounts of the device (the same script of this lane:
# /workspace/scratch/a17a18/m32.py, sent through phone_py.py)
python3 /workspace/scratch/a17a18/phone_py.py /workspace/scratch/a17a18/m32.py

# the header of the databases (SQLite or SQLCipher)
python3 /workspace/scratch/a17a18/phone_py.py /workspace/scratch/a17a18/m24.py
````

The scripts of the measurements are in `/workspace/scratch/a17a18/` (`m1.py` …
`m32.py`, `phone.py`, `phone_py.py`).
