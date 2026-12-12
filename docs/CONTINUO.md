# The CONTINUOUS copy of the media and the NOTICE of what was deleted


> **What this is:** The continuous copy of the media and the notice of what was deleted: what it does, the knobs and the rules.
> **Who should read it:** whoever has to install, update, recover or reach the Galaxy S21 Ultra.
> **Measured vs claimed:** MEASURED: every figure it carries was measured on the device or in the sandbox when it was written. It was not re-measured afterwards.
> **Status:** CURRENT · **Language:** English

**Date: 2026-12-04.**  The boss: *"tambien ir copiando archivos y si borran
algo, tenerlo a salvo y que aparezca algo que note que se borro etc"*.

---

## 1. What it does

| Piece | Where | What |
|---|---|---|
| The continuous copy | `rust-core/src/attachments_sync.rs` (NEW) | it walks the media of the apps (WhatsApp, every client of Telegram, Signal and Molly, the recordings of the phone) **AND the attachments of the conversations that are already in the store**, and it copies what is NEW into the vault.  The vault is addressed by its content, so the same file is never duplicated and the copy is idempotent.  A budget per run (bytes and files) keeps the state directory bounded. |
| The notice of what was deleted | `rust-core/src/attachments_vault.rs` | the sidecar of a content gets `deleted_at` (the moment the deletion was noticed) and `deleted_source` (where the file was).  **The copy stays in the vault.**  A file that comes back clears the mark. |
| The thread of the conversation | `rust-core/src/sync.rs` | `get_conversation` adds `deleted_at`, `deleted_source` and `kept_in_vault` to the attachment, and `web/cockpit_v2.html` paints the notice: *"the original was deleted on the device; MegaDaemon keeps a copy"*. |
| The tools | `rust-core/src/sync.rs` | `attachments_sync` (the copy; dry run by default) and `attachments_deleted` (the list of the deletions). |
| The automatic run | `rust-core/src/bus_ejecutor.rs` | the copy runs from the cycle the daemon already has (the same one that runs the import of the hub): it decides on its own if the interval has elapsed. |

**The phone is read only**: the module walks, hashes and copies INTO the vault
of the instance.  Nothing is moved, nothing is deleted and nothing is written
in the media of the apps.

---

## 2. MEASURED on the phone (2026-12-04)

| What | How much |
|---|---|
| The media of WhatsApp | **10,322 files, 6.19 GiB** |
| The media of the official client of Telegram | 4 files, 1 MiB |
| The media of Nagram X | the directory exists, 0 files |
| The recordings of the phone (`/sdcard/Recordings`) | 64 files, 354 MiB |
| The media that the database of WhatsApp points at | 11,306 rows: **10,635 are on the device and 671 are NOT** (the app cleaned them, the owner deleted them or they were never downloaded) |
| The vault of the instance | **83 files + 83 sidecars, 29.7 MiB** (copied at 22:59:54Z) |
| The files of the media that are **already in the vault** | **89** (by content: the same picture is in many paths) |
| The files of the vault whose original **disappeared** | **0** (the 83 are all still there) |
| The walk of the tree of WhatsApp | **5 s** for 10,322 files |
| The free space of `/data` (where the vault lives) | 25.3 GiB |
| The state directory | 690 MiB |

The first 500 files of the walk (the budget of one run) are **152 MiB**: a
complete copy of the media of WhatsApp takes **21 runs** (about 10 hours with
the interval of 30 minutes).

---

## 3. The knobs

| Knob | Default | What |
|---|---|---|
| `conversations.attachments_sync_enabled` | `true` | the automatic copy is on |
| `conversations.attachments_sync_min` | `30` | the minutes between two automatic copies (0 = every cycle) |
| `conversations.attachments_sync_max_bytes` | `268435456` | the bytes that ONE run may write in the vault |
| `conversations.attachments_sync_max_files` | `500` | the files that ONE run may write in the vault |
| `conversations.attachments_sync_recordings` | `true` | the automatic copy also walks the recordings |
| `conversations.attachments_sync_detect_deleted` | `true` | the copy notices the files that disappeared |

---

## 4. The rules

* the name of a file of the vault IS its SHA-256: the same content never has
  two files (the copy is idempotent);
* the sidecar holds the name, the mime, the size, the moment of the copy, the
  path of the origin, the **sources** (every path of the device where the
  content was found), the owners and, when the original is gone, the
  `deleted_at` and the `deleted_source`;
* the budget of a run is strict: a file that does not fit waits for the next
  run.  The only exception is a file that is BIGGER than the whole budget: it
  is copied alone (otherwise it would wait for ever);
* a root that is not there any more (the app was uninstalled) marks all its
  files as deleted;
* nothing is ever removed from the vault: the copy of a deleted original is
  the point of the whole thing.
