# REPORT — the lane A19 (every attachment of every conversation, extracted and saved)

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the attachment-extraction lane report.
> **Who should read it:** someone looking for what was true on 2026-12-04 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-04; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [CONVERSACIONES.md](../CONVERSACIONES.md).
> **Nothing was deleted:** the full text is below, unchanged.

**Date: 2026-12-04.**  Base of the work: `4dd0038d` (branch `integracion/nativa-v2`).
The phone is a **Samsung SM-G998B, Android 14 (SDK 34), rooted (Magisk)** and the
daemon runs as root.  The phone was reached through the tunnel of the instance
(`POST /api/v2/tools/root_exec`).  **Nothing was written on the phone** except
what the lane is allowed to write (nothing, in the end: the vault was NOT
written on the phone, see §6).

---

## 1. What the lane builds

| Piece | Where | What |
|---|---|---|
| The vault of the attachments | `rust-core/src/attachments_vault.rs` (NEW) | one file per CONTENT, named with its SHA-256 (`<state>/attachments/<sha256>`), with a sidecar (`<sha256>.json`) that holds the name, the mime, the size, the conversations and the messages it belongs to and the moment it was copied.  The same content is stored ONCE (756 paths of WhatsApp are shared by more than one message). |
| The media of WhatsApp | `rust-core/src/whatsapp_media.rs` (NEW) | the table of the media of this version (`message_media`) is DISCOVERED, the file of every message is resolved, the file is copied into the vault and it is DECRYPTED with the key file of the app when it is encrypted (the layout is discovered, never assumed). |
| The extractor of WhatsApp | `rust-core/src/whatsapp_extract.rs` | every message that has a media gets an `attachments` array (the same shape as Telegram) with the file of the vault. |
| The extractor of Telegram | `rust-core/src/telegram_extract.rs` | the media that the extractor already linked to its message is copied into the same vault (content addressed) and the attachment points at the vault. |
| The list and the route | `rust-core/src/attachments.rs` | `attachments::lista` (the attachments of a conversation and of a message, with the signed url of each one) and `attachments::boveda` (the state of the vault).  The route of the download is NOT new: it is `/api/attachments` (`/api/v2/attachments` is the canonical one), it serves the bytes with the ranges and it reads the `path` of the attachment. |
| The tools | `rust-core/src/sync.rs` | `attachments_list` and `attachments_vault` in the catalog and in the dispatcher. |

**The text is never translated** and the **names and the mimes are the ones of
the device**: the sidecar keeps `media_name` and `mime_type` exactly as
WhatsApp wrote them.

---

## 2. MEASURED on the phone (the real columns)

### 2.1 The database of WhatsApp

* `/data/data/com.whatsapp/databases/msgstore.db` is **plain SQLite** (the head
  is `SQLite format 3`) on this phone: the encrypted copy is NOT used (the
  extractor already covers both).
* **333 tables.**  There is **no `wa_contacts` table** in this version (as the
  lane said): the contacts live in the provider of Android (lane A22).
* The table of the messages is `message` (NOT `messages`): `_id`,
  `chat_row_id`, `from_me`, `key_id`, `sender_jid_row_id`, `status`,
  `broadcast`, `recipient_count`, `participant_hash`, `origination_flags`,
  `origin`, `timestamp`, `received_timestamp`,
  `receipt_server_timestamp`, `message_type`, `text_data`, `starred`,
  `lookup_tables`, `message_add_on_flags`, `view_mode`, `sort_id`,
  `translated_text`, `view_replies_thread_id`, `server_sts`.
  (The extractor already discovers it: `descubrir_esquema` tries `messages`
  and then `message`.)

### 2.2 The tables of the media (THE COLUMNS THAT POINT AT THE FILE AND ITS MESSAGE)

28 tables have a name that looks like media.  The ones that hold the media of
the messages are:

| Table | Rows | What it is |
|---|---|---|
| **`message_media`** | **14,164** | **the media of the messages** — the one the lane uses |
| `message_thumbnail` | 14,785 | the thumbnail (a BLOB) of every message |
| `mms_thumbnail_metadata` | 989 | the metadata of the thumbnails |
| `message_quoted_media` | 784 | the media of a QUOTED message (the original) |
| `media_refs` | 767 | the paths of the media and how many messages use them |
| `media_processed_video` | 200 | the processed video |
| `message_view_once_media` | 24 | the state of the media seen once |
| `extended_media_data` | 2 | the media of the messages of the other clients |
| `addon_message_media` | 20 | the media of the add-on messages |
| `sticker_audio_media`, `composition_media`, `newsletter_media_clear` | 0 | empty in this phone |

The columns of `message_media` that matter (the rest are `face_x`,
`sticker_flags`, `qr_url`, `dash_manifest_url`, …):

| Column | What it is | Measured |
|---|---|---|
| `message_row_id` | **the row of `message` the media belongs to** | 13,963 of 14,164 rows join to a message (and to a chat) |
| `chat_row_id` | the row of `chat` | the same 13,963 |
| `file_path` | **the file, RELATIVE to the media of the app** | 11,306 rows have one; 8 of them are absolute |
| `file_size` | the size in bytes | 0 when the file is not in the device |
| `mime_type` | the mime | NULL in **2,725** rows |
| `media_name` | the name of the file | NULL in most of the rows |
| `media_key` | **the key of the media: a BLOB of 32 bytes** | present in the rows that are transferred |
| `file_hash` / `enc_file_hash` | the hashes (base64) | — |

The mimes of the 14,164 rows: `audio/ogg; codecs=opus` (4,999),
`image/jpeg` (3,873), NULL (2,725), `application/pdf` (1,334),
`video/mp4` (702), `image/webp` (325), docx (50), apk (40), p12 (26),
markdown (15), zip (13), aac (9), …

**One message has at most ONE media row** (0 messages with two) and **756 paths
are shared by more than one message**: the same file belongs to two
conversations.  The vault stores it ONCE and the sidecar lists the two owners.

**The index**: `message_media` has an index on `file_hash`, one on
`chat_row_id` and one on `original_file_hash`, but **NONE on
`message_row_id`**: the query of the media of a block of 400 messages is a
full scan of the 14,164 rows.  MEASURED: **3 ms** per block of 400 (the first
import asks 2,172 blocks: about 7 seconds).

### 2.3 The media on the device: it is IN CLEAR (the `.enc` of the lane is NOT there)

The root is `/storage/emulated/0/Android/media/com.whatsapp/WhatsApp/` (6.1 GB)
and the `file_path` of the database is relative to it:

```
Media/WhatsApp Voice Notes/202649/PTT-20261204-WA0000.opus
Media/WhatsApp Images/IMG-20240810-WA0017.jpeg
Media/WhatsApp Documents/Sent/arrabal-vital.pdf
Media/WhatsApp Video/Sent/VID-20240810-WA0009.mp4
```

**MEASURED: the files of this version of WhatsApp are NOT encrypted.**

| File | The first bytes | What it is |
|---|---|---|
| `IMG-20240810-WA0017.jpeg` | `ff d8 ff e1 00 6d 45 78 69 66` | a JPEG **with its EXIF**: it is in clear |
| `PTT-20240808-WA0000.opus` | `4f 67 67 53 00 02 00 00` | `OggS`: an Opus **in clear** |
| `VID-20240810-WA0009.mp4` | `00 00 00 18 66 74 79 70 6d 70 34 32` | `ftyp`: an MP4 **in clear** |

* `find … -name '*.enc'` over the whole media tree returns **nothing** but the
  temporaries `…=.enc.tmp` of the directory `.Shared` (the uploads in flight)
  and `/data/data/com.whatsapp/files/GroupHistory/GROUP_HISTORY-*.enc`.
  **There is no encrypted media file on this phone.**
* The key file `/data/data/com.whatsapp/files/key` is **158 bytes** — the
  layout of crypt14 (the key at 126, the nonce at 110), the same one the
  existing `descubrir_layout` finds for the encrypted database.
* 370 of the 400 sampled `file_path` exist in the device; the 30 that do not
  were deleted by the app or were never downloaded.

**The extractor does not guess**: it reads the head of the file, and it only
decrypts when the file has NO magic.  With this phone every file has a magic,
so every file is copied as it is.

### 2.4 The volume (it decides the budget of the copy)

| What | How much |
|---|---|
| The chats of the database | 4,343 |
| The messages | 117,147 |
| The media of the newest **200** messages of every chat | **4,044 files, 1.65 GB** (4.09 GB of `file_length`) |
| The media of the newest **1** message of every chat | 117 files, 34 MB |
| All the media | 14,164 files, 8.4 GB |
| The free space of the phone | **31 GB** (`/data` and `/storage`) |
| The state directory | 621 MB |

So the copy into the vault has a **budget of 256 MiB and 500 attachments per
import** (`attachments_vault::MAX_BYTES_POR_IMPORT` and
`MAX_POR_IMPORT`).  The attachments that do not fit are **still attached to
their message** and the route serves them **from the device** (`"vault":
false`): nothing is lost and nothing is invented.

### 2.5 Telegram: the media was NEVER attached (the index was empty)

MEASURED (2026-12-04, the phone): the media of the official client and of
Nagram X is **ONE LEVEL DEEPER** than the package:

```
/storage/emulated/0/Android/media/org.telegram.messenger/Telegram/Telegram Images/-5789761909996327161_121.jpg
/storage/emulated/0/Android/media/fork.risin42.nagramx/Telegram/...
/storage/emulated/0/Android/media/nep.timeline.re_telegram/          (empty)
/storage/emulated/0/Android/media/app.auriel.realm.nekochat/        (empty)
```

The index of the media (`telegram_extract::indice_media`) only listed the
files of the package (not its subdirectories), so it found NOTHING and **no
Telegram message had ever been attached to its media**: the live store has
63 Telegram conversations with 1,006 messages and **0 attachments**.  The
lane fixes the index (it walks the tree) and adds the copy into the vault, so
the two services share one vault.

---

## 3. The tools and the route

| Tool | What it answers |
|---|---|
| `attachments_list(service, id, [message])` | the attachments of a conversation (or of ONE message), flat, **in the order of the thread**, each one with its number `n` and its signed url.  The number is the one the route of the download takes. |
| `attachments_vault([service], [id])` | the state of the vault (the files, the bytes, the owners, the conversations) and the attachments of a conversation read from the sidecars. |

The **download with ranges is NOT a second server**: it is the route that
already exists, `/api/attachments` (the canonical one is
`/api/v2/attachments`, the v1 keeps working and says which one is).  It
looks the `path` of the attachment up in the store of the daemon (the client
never sends a path), it answers `200` for the whole file and `206` with the
`Content-Range` for a range, and it reads the file of the vault through the
daemon (the vault is in the state directory of the phone, so the root can read
it).

---

## 4. What works (verified)

1. **The decryptor with a known vector.**  `whatsapp_media::descubrir_layout_media`
   finds the layout of an encrypted media (the key window of the `key` file,
   the nonce of the key file or of the header, the length of the header, the
   counter) exactly like the existing `descubrir_layout` of the database, and
   `whatsapp_media::descifrar_media` decrypts it.  The test builds an
   encrypted JPEG with the AES-256-CTR of the crate (the key at 126, the nonce
   at 110, a header of 40 bytes, the counter 2) and the discovery finds
   **exactly those numbers**.  The decryption is **verified twice** before
   the file is stored: the head of the result has to be the head of a known
   media AND the size has to be the length that the device knows
   (`file_length`), so a wrong key gives garbage that is never stored.
   The discovery uses the STRONG magic (four bytes or more) and the extension
   of the file (a JPEG is not a PNG): with three bytes one of the millions
   of tries of the discovery would look like a media.
2. **The content addressing.**  The name of the file of the vault IS its
   SHA-256; the same content copied twice is ONE file and the second copy only
   adds its owner to the sidecar.
3. **The metadata.**  The sidecar holds the name, the mime, the size, the
   `copied_at`, the path of the origin and the list of the owners
   (`service`, `conversation`, `message`, `name`, `mime`).
4. **The idempotency.**  Importing the same message twice does not duplicate
   the file nor the owner.
5. **The route with the ranges.**  The test of the isolated crate puts a real
   file in the vault, puts its attachment in a message of the store and asks
   for the bytes: `200` for the whole file (300 bytes, the first one is
   `0xFF`), `206` with `Content-Range: bytes 0-99/300` for
   `Range: bytes=0-99` and `206` with `Content-Range: bytes 200-299/300`
   for `Range: bytes=200-`.
6. **The list.**  `attachments::lista` numbers the attachments in the order of
   the thread (the same number the route takes) and `get_conversation` keeps
   signing the url of each one (`local_url`), so the thread of the UI paints
   them without any change in the UI.

---

## 5. What could NOT be read, and why

| What | Why |
|---|---|
| **An encrypted media file of WhatsApp** | **there is none on this phone** (§2.3): the media is in clear.  The decryptor is exercised with a synthetic vector (the same algorithm the repo uses for the encrypted database), NOT with a file of the device.  When a file arrives without a magic, the layout is discovered with the `key` file and the file is decrypted; when the layout is not found the error says so and the attachment stays in the device. |
| The `media_key` of the database (the 32-byte BLOB) | it is the key of the media that travels E2EE.  The files of the device are in clear, so there is nothing to decrypt with it and it is never read.  Its length (32 bytes) and its type (BLOB) are measured. |
| **The live route with a real attachment** | the store of the daemon that is running **has 0 attachments** (the Telegram conversations are not imported in this instance yet), so there was no attachment to ask for.  The route was verified with the local double of the sandbox (the same `attachments.rs` code, the shell of the sandbox instead of the root of the phone). |
| `cargo check` / `cargo test` of `rust-core` | **it dies with OOM in this sandbox** (the crate has 300+ modules).  The CI is the only compiler of the big crate: the verification of this lane is the isolated crate (§ TESTS.md) and the unit tests of the modules live in the repo, so the CI runs them too. |
| The UI | the thread already paints the attachments of a message (the `local_url` of `get_conversation`): the WhatsApp attachments use the SAME shape, so they are painted without touching `web/cockpit_v2.html`.  No UI file was changed by this lane. |

### 5.1 A BUG FOUND next door (not fixed by this lane)

`whatsapp_extract::descifrar_fichero` (the decryptor of the encrypted DATABASE)
reads `layout.cabecera + 4096` bytes and **discards** them, so the output
starts 4,096 bytes late in the ciphertext.  The layout that
`descubrir_layout` returns says that the ciphertext starts at
`layout.cabecera` (the discovery looks for the magic of SQLite in the first
512 bytes and the unit test of the repo asserts exactly that: the ciphertext
starts at 67).  The two are inconsistent: with the crypt14 layout the
decrypted database would lose its first 4,096 bytes (and its SQLite header).

It is not visible on this phone because `msgstore.db` is IN CLEAR, so the
encrypted path is never taken here.

**The lane does NOT touch that function** (it is shared and the lane is not
about the database).  The decryptor of the MEDIA is its own function,
`whatsapp_media::descifrar_media`, which skips EXACTLY `cabecera` bytes and
**verifies** the result: the head of the decrypted file has to be the head of
a known media, or the file is discarded (a wrong key gives garbage, and
garbage is never stored in the vault).  The unit test of the lane covers the
file-to-file decryption AND the wrong key.

---

## 6. The phone: what was written

**Nothing.**  Every command of this lane was a read (`ls`, `head`, `od`,
`stat`, `df`, `du`, `find`, and the SQLite reads through the python of
Termux).  The vault of the phone (`/data/adb/megadaemon/state/attachments`)
was **not** created: the daemon that will write it is not deployed yet (the
binary of the phone is `/data/adb/megadaemon/megadaemon-core` and it was not
rebuilt nor restarted, as the lane says).

Two commands needed `confirm_destructive: true` in the tool of the tunnel
(the heuristic of the tool does not know that a heredoc that only reads is
harmless): the one that counts the attachments of the store and the one that
asked the live route for a range.  Both are read-only.

---

## 7. How to reproduce the measurements

The probe is `/workspace/scratch/a19/probe.py` (it builds the JSON of the
tool and runs it).  From the sandbox:

```bash
cd /workspace/scratch/a19
python3 probe.py wa_media_tables <<'PEOF'
PY=/data/data/com.termux/files/usr/bin/python3; $PY - <<'PYEOF'
import sqlite3
c = sqlite3.connect('file:/data/data/com.whatsapp/databases/msgstore.db?mode=ro', uri=True)
names = [r[0] for r in c.execute("select name from sqlite_master where type='table'").fetchall()]
print('NTABLES', len(names))
for t in [n for n in names if 'media' in n.lower()]:
    cc = [r[1] for r in c.execute('pragma table_info(%s)' % t).fetchall()]
    print('TBL', t, c.execute('select count(*) from %s' % t).fetchone()[0], cc)
PYEOF
PEOF
```

The other probes: `wa_media_sample` (the rows of `message_media`, without
the value of `media_key`), `wa_media_dir` (the media directory),
`wa_media_enc` (the first bytes of the files: in clear), `wa_volume` (the
volume of the media of the newest messages), `wa_space` (the free space).

The verification of the code:

```bash
cd /workspace/scratch/a19/verify
CARGO_TARGET_DIR=/workspace/scratch/a19/verify/target cargo test --offline
```
